//! In-Process Android JNI Native Engine (`libgxmesh.so`).
//!
//! Runs the standalone `gx-gateway` Tokio + Axum local daemon directly inside the Android
//! application process via standard JNI (`System.loadLibrary("gxmesh")`) — completely
//! eliminating `ProcessBuilder` / `Runtime.exec()` subprocess execution that triggered
//! Google Play Protect and Samsung Device Care dropper heuristics!

use gx_gateway::{serve_with_shutdown, GatewayState};
use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jint, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use std::fs::OpenOptions;
use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use tokio::sync::oneshot;

struct RunningDaemon {
    shutdown_tx: Option<oneshot::Sender<()>>,
    join_handle: Option<std::thread::JoinHandle<()>>,
}

static DAEMON_HANDLE: OnceLock<Mutex<Option<RunningDaemon>>> = OnceLock::new();
static DAEMON_RUNNING: AtomicBool = AtomicBool::new(false);

fn daemon_slot() -> &'static Mutex<Option<RunningDaemon>> {
    DAEMON_HANDLE.get_or_init(|| Mutex::new(None))
}

fn append_daemon_log(data_dir: &Path, line: &str) {
    let _ = std::fs::create_dir_all(data_dir);
    let log_path = data_dir.join("daemon.log");
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path) {
        let _ = writeln!(f, "{line}");
    }
}

fn stop_inner() {
    let existing = {
        let mut guard = daemon_slot().lock().unwrap_or_else(|e| e.into_inner());
        guard.take()
    };
    if let Some(mut handle) = existing {
        if let Some(tx) = handle.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(jh) = handle.join_handle.take() {
            let _ = jh.join();
        }
    }
    DAEMON_RUNNING.store(false, Ordering::SeqCst);
}

pub fn start_daemon_in_process(
    data_dir: PathBuf,
    vault_root: PathBuf,
    port: u16,
    device_name: String,
) -> Result<(), String> {
    stop_inner();

    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    let log_dir = data_dir.clone();

    let jh = std::thread::Builder::new()
        .name("gx-inproc-daemon".into())
        .spawn(move || {
            append_daemon_log(
                &log_dir,
                &format!(
                    "[jni] starting in-process gx-gateway on 127.0.0.1:{port} vault={} device={device_name}",
                    vault_root.display()
                ),
            );
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(4)
                .enable_all()
                .build()
            {
                Ok(r) => r,
                Err(e) => {
                    let msg = format!("tokio runtime init failed: {e}");
                    append_daemon_log(&log_dir, &format!("[jni] {msg}"));
                    let _ = ready_tx.send(Err(msg));
                    return;
                }
            };

            rt.block_on(async move {
                let state = match GatewayState::new(
                    data_dir.clone(),
                    vault_root.clone(),
                    port,
                    device_name,
                    None,
                )
                .await
                {
                    Ok(s) => s,
                    Err(e) => {
                        append_daemon_log(&log_dir, &format!("[jni] GatewayState::new failed: {e}"));
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let bind = SocketAddr::from(([127, 0, 0, 1], port));
                DAEMON_RUNNING.store(true, Ordering::SeqCst);
                let _ = ready_tx.send(Ok(()));
                if let Err(e) = serve_with_shutdown(state, bind, shutdown_rx).await {
                    append_daemon_log(&log_dir, &format!("[jni] server exited with error: {e}"));
                } else {
                    append_daemon_log(&log_dir, "[jni] server shut down cleanly");
                }
                DAEMON_RUNNING.store(false, Ordering::SeqCst);
            });
        })
        .map_err(|e| format!("failed spawning daemon thread: {e}"))?;

    match ready_rx.recv_timeout(std::time::Duration::from_secs(10)) {
        Ok(Ok(())) => {
            let mut guard = daemon_slot().lock().unwrap_or_else(|e| e.into_inner());
            *guard = Some(RunningDaemon {
                shutdown_tx: Some(shutdown_tx),
                join_handle: Some(jh),
            });
            Ok(())
        }
        Ok(Err(e)) => {
            let _ = jh.join();
            Err(e)
        }
        Err(_) => {
            let _ = shutdown_tx.send(());
            Err("timed out waiting for in-process gateway initialization".into())
        }
    }
}

fn jstr_to_string(env: &mut JNIEnv, s: JString) -> String {
    env.get_string(&s)
        .map(|js| js.into())
        .unwrap_or_default()
}

#[no_mangle]
pub extern "system" fn Java_com_gxmesh_app_GxNativeBridge_startDaemon(
    mut env: JNIEnv,
    _class: JClass,
    data_dir: JString,
    vault_root: JString,
    port: jint,
    device_name: JString,
) -> jstring {
    let data = PathBuf::from(jstr_to_string(&mut env, data_dir));
    let vault = PathBuf::from(jstr_to_string(&mut env, vault_root));
    let dev = jstr_to_string(&mut env, device_name);
    let port_u16 = if port > 0 && port <= 65535 {
        port as u16
    } else {
        8780
    };

    let msg = match start_daemon_in_process(data, vault, port_u16, dev) {
        Ok(()) => "ok".to_string(),
        Err(e) => format!("error:{e}"),
    };
    env.new_string(msg)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_gxmesh_app_GxNativeBridge_stopDaemon(
    _env: JNIEnv,
    _class: JClass,
) {
    stop_inner();
}

#[no_mangle]
pub extern "system" fn Java_com_gxmesh_app_GxNativeBridge_isRunning(
    _env: JNIEnv,
    _class: JClass,
) -> jboolean {
    if DAEMON_RUNNING.load(Ordering::SeqCst) {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}
