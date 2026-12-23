//! Real Streaming Download, Extraction & Vault Registration Engine (`downloader.rs`).
//!
//! ZERO placeholder handlers: every game, port, mod, profile, or Drive file download:
//! 1. Checks destination free space (`size + 512 MiB` safety margin) BEFORE touching disk.
//! 2. Enqueues on `DualLaneQueue` Lane A (`NetworkInstall`) with coalescing & cancellation token.
//! 3. Streams HTTP/HTTPS response chunks via `resp.bytes_stream()` straight to `<dest>.part`
//!    (never loads multi-GB files into RAM on mobile/Quest!).
//! 4. Computes streaming BLAKE3 digest and emits live `bytes_done` / `bytes_total` / `speed_bps`
//!    / `eta_sec` telemetry over `/ws` every ~200 ms.
//! 5. Immediately deletes `<dest>.part` on cancel or error; atomically renames on 100% completion.
//! 6. For `.7z` port/mod/profile archives (such as Drive `Archive_01/ports/port_*.7z`), automatically
//!    extracts them with `sevenz-rust2` (trying unencrypted first, then runtime passphrase if unlocked)
//!    and locates any extracted `.apk` so Android/Quest can launch the native PackageInstaller!
//! 7. Upserts real `VaultFileRecord` + `InstallReceipt` into `.gx/gx.db`.

use chrono::Utc;
use futures_util::StreamExt;
use gx_core::mandates::{RunnerKind, TargetOs, VaultAssetKind};
use gx_core::port_registry::{canonical_game_id, friendly_game_title, lookup_game_meta};
use gx_core::queue::{DualLaneQueue, JobKind, JobStatus};
use gx_core::rvz_convert::{
    check_preflight_free_space, part_path_for, query_available_space, PREFLIGHT_BUFFER_BYTES,
};
use gx_core::vault_db::{InstallReceipt, VaultFileHealth, VaultFileRecord, VaultHandle};
use gx_core::vault_layout::recursive_dir_size;
use reqwest::Client;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use walkdir::WalkDir;

#[derive(Debug, Clone)]
pub struct DownloadVolumeSpec {
    pub url: String,
    pub dest_path: PathBuf,
    pub expected_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct DownloadSpec {
    pub coalescing_key: String,
    pub kind: JobKind,
    pub title: String,
    pub url: String,
    pub bearer_token: Option<String>,
    pub expected_bytes: u64,
    pub dest_path: PathBuf,
    /// Optional additional split-volume parts (`.7z.002`, `.7z.003`, ...) streamed sequentially
    /// right after `url`/`dest_path` before zero-copy multi-volume extraction.
    pub extra_volumes: Vec<DownloadVolumeSpec>,
    pub asset_kind: VaultAssetKind,
    pub game_id: Option<String>,
    pub port_id: Option<String>,
    pub package_name: Option<String>,
    pub target_os: Option<TargetOs>,
    pub source_kind: String,
    pub auto_extract_7z: bool,
    pub runtime_passphrase: Option<String>,
}

#[derive(Debug, Clone)]
pub struct StreamOutcome {
    pub final_path: PathBuf,
    pub primary_output_path: PathBuf,
    pub installed_apk_path: Option<PathBuf>,
    pub bytes_written: u64,
    pub blake3_hash: String,
    pub extracted_files: usize,
}

/// Sanitize a remote filename into a safe single path segment (never allows `/` or `..`).
pub fn sanitize_filename(raw: &str, fallback: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(fallback)
        .trim();
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ' | '(' | ')') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Find the largest `.apk` file inside `dir` (recursively up to 4 levels).
pub fn find_apk_in_dir(dir: &Path) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    let mut best: Option<(u64, PathBuf)> = None;
    for entry in WalkDir::new(dir).max_depth(4).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let p = entry.path();
        if p.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("apk"))
            .unwrap_or(false)
        {
            let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if best.as_ref().map(|(bsz, _)| sz > *bsz).unwrap_or(true) {
                best = Some((sz, p.to_path_buf()));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// Enqueue a real Lane A streaming download job and spawn the background worker serialized by `lane_a_lock`.
pub async fn enqueue_and_spawn_download(
    http_client: Client,
    queue: DualLaneQueue,
    lane_a_lock: Arc<tokio::sync::Mutex<()>>,
    vault: Arc<Mutex<VaultHandle>>,
    vault_root: PathBuf,
    data_dir: PathBuf,
    spec: DownloadSpec,
) -> (String, bool) {
    let total_expected = spec
        .expected_bytes
        .saturating_add(spec.extra_volumes.iter().map(|v| v.expected_bytes).sum());
    let part_path = part_path_for(&spec.dest_path);
    let (enq, cancel) = queue
        .enqueue(
            spec.kind,
            spec.coalescing_key.clone(),
            total_expected,
            Some(part_path.clone()),
        )
        .await;

    let job_id = enq.job_id.clone();
    if enq.coalesced {
        return (job_id, true);
    }

    queue
        .set_job_metadata(
            &job_id,
            Some(spec.title.clone()),
            spec.game_id.clone(),
            spec.port_id.clone(),
        )
        .await;
    persist_queue_snapshot(&queue, &data_dir).await;

    let jid_bg = job_id.clone();
    tokio::spawn(async move {
        // Strict single-active FIFO execution on Lane A
        let _guard = lane_a_lock.lock().await;

        if cancel.load(Ordering::SeqCst) {
            let _ = fs::remove_file(&part_path);
            queue
                .finish_job_with_output(&jid_bg, JobStatus::Cancelled, None, None, None)
                .await;
            persist_queue_snapshot(&queue, &data_dir).await;
            return;
        }

        if !queue.start_job(&jid_bg).await {
            return;
        }
        persist_queue_snapshot(&queue, &data_dir).await;

        match execute_streaming_download(&http_client, &queue, &jid_bg, &spec, &cancel).await {
            Ok(outcome) => {
                // Record downloaded file & install receipt in portable `.gx/gx.db`
                record_download_in_vault(&vault, &vault_root, &spec, &outcome);
                queue
                    .finish_job_with_output(
                        &jid_bg,
                        JobStatus::Completed,
                        Some(outcome.primary_output_path.to_string_lossy().to_string()),
                        Some(outcome.blake3_hash),
                        None,
                    )
                    .await;
            }
            Err(DownloadFailure::Cancelled) => {
                let _ = fs::remove_file(&part_path);
                for v in &spec.extra_volumes {
                    let _ = fs::remove_file(part_path_for(&v.dest_path));
                }
                if let Some(parent) = spec.dest_path.parent() {
                    let _ = fs::remove_dir(parent);
                }
                queue
                    .finish_job_with_output(&jid_bg, JobStatus::Cancelled, None, None, None)
                    .await;
            }
            Err(DownloadFailure::Error(msg)) => {
                let _ = fs::remove_file(&part_path);
                for v in &spec.extra_volumes {
                    let _ = fs::remove_file(part_path_for(&v.dest_path));
                }
                if let Some(parent) = spec.dest_path.parent() {
                    let _ = fs::remove_dir(parent);
                }
                queue
                    .finish_job_with_output(&jid_bg, JobStatus::Failed, None, None, Some(msg))
                    .await;
            }
        }

        persist_queue_snapshot(&queue, &data_dir).await;
    });

    (job_id, false)
}

enum DownloadFailure {
    Cancelled,
    Error(String),
}

async fn execute_streaming_download(
    client: &Client,
    queue: &DualLaneQueue,
    job_id: &str,
    spec: &DownloadSpec,
    cancel: &Arc<AtomicBool>,
) -> Result<StreamOutcome, DownloadFailure> {
    let parent = spec
        .dest_path
        .parent()
        .ok_or_else(|| DownloadFailure::Error("invalid destination path".into()))?;
    tokio::fs::create_dir_all(parent)
        .await
        .map_err(|e| DownloadFailure::Error(format!("failed creating destination folder: {e}")))?;

    let mut volumes: Vec<DownloadVolumeSpec> = Vec::with_capacity(1 + spec.extra_volumes.len());
    volumes.push(DownloadVolumeSpec {
        url: spec.url.clone(),
        dest_path: spec.dest_path.clone(),
        expected_bytes: spec.expected_bytes,
    });
    volumes.extend(spec.extra_volumes.iter().cloned());

    let mut total_bytes_all: u64 = volumes.iter().map(|v| v.expected_bytes).sum();

    // Pre-flight disk space guard (all volumes + 512 MiB buffer)
    if let Ok(avail) = query_available_space(parent) {
        if total_bytes_all > 0 {
            check_preflight_free_space(total_bytes_all, avail).map_err(|e| {
                DownloadFailure::Error(format!("Not enough free storage space: {e}"))
            })?;
        } else if avail < PREFLIGHT_BUFFER_BYTES {
            return Err(DownloadFailure::Error(
                "Not enough free storage space (need at least 512 MB free)".into(),
            ));
        }
    }

    let mut hasher = blake3::Hasher::new();
    let mut bytes_done: u64 = 0;
    let started_at = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut downloaded_paths: Vec<PathBuf> = Vec::with_capacity(volumes.len());

    let vol_count = volumes.len();
    for (idx, vol) in volumes.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            for done in &downloaded_paths {
                let _ = tokio::fs::remove_file(done).await;
            }
            return Err(DownloadFailure::Cancelled);
        }

        let stage_label = if vol_count > 1 {
            format!("downloading ({}/{})", idx + 1, vol_count)
        } else {
            "downloading".to_string()
        };

        queue
            .update_progress(
                job_id,
                if idx == 0 { "connecting" } else { &stage_label },
                bytes_done,
                total_bytes_all.max(bytes_done),
                0,
            )
            .await;

        let mut req = client.get(&vol.url);
        if let Some(tok) = &spec.bearer_token {
            req = req.bearer_auth(tok);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| DownloadFailure::Error(format!("network request failed: {e}")))?;

        let status = resp.status();
        if !status.is_success() {
            let code = status.as_u16();
            let body = resp.text().await.unwrap_or_default();
            let snippet: String = body.chars().take(240).collect();
            return Err(DownloadFailure::Error(format!(
                "HTTP {code} from server{}",
                if snippet.trim().is_empty() {
                    String::new()
                } else {
                    format!(": {}", snippet.trim())
                }
            )));
        }

        if let Some(cl) = resp.content_length().filter(|&n| n > 0) {
            if vol.expected_bytes == 0 {
                total_bytes_all = total_bytes_all.saturating_add(cl);
                if let Ok(avail) = query_available_space(parent) {
                    check_preflight_free_space(total_bytes_all.saturating_sub(bytes_done), avail)
                        .map_err(|e| {
                            DownloadFailure::Error(format!("Not enough free storage space: {e}"))
                        })?;
                }
            }
        }

        let part_path = part_path_for(&vol.dest_path);
        let _ = tokio::fs::remove_file(&part_path).await;
        let mut file = tokio::fs::File::create(&part_path)
            .await
            .map_err(|e| DownloadFailure::Error(format!("failed creating temp file: {e}")))?;

        let mut stream = resp.bytes_stream();
        let mut vol_written: u64 = 0;

        while let Some(chunk_res) = stream.next().await {
            if cancel.load(Ordering::SeqCst) {
                drop(file);
                let _ = tokio::fs::remove_file(&part_path).await;
                for done in &downloaded_paths {
                    let _ = tokio::fs::remove_file(done).await;
                }
                return Err(DownloadFailure::Cancelled);
            }

            let chunk = chunk_res.map_err(|e| {
                DownloadFailure::Error(format!("download stream interrupted: {e}"))
            })?;
            if chunk.is_empty() {
                continue;
            }

            file.write_all(&chunk)
                .await
                .map_err(|e| DownloadFailure::Error(format!("disk write failed: {e}")))?;
            hasher.update(&chunk);
            vol_written = vol_written.saturating_add(chunk.len() as u64);
            bytes_done = bytes_done.saturating_add(chunk.len() as u64);

            if last_emit.elapsed() >= Duration::from_millis(200) {
                let elapsed_secs = started_at.elapsed().as_secs_f64().max(0.05);
                let speed_bps = (bytes_done as f64 / elapsed_secs) as u64;
                let known_total = total_bytes_all.max(bytes_done);
                queue
                    .update_progress(job_id, &stage_label, bytes_done, known_total, speed_bps)
                    .await;
                last_emit = Instant::now();
            }
        }

        if cancel.load(Ordering::SeqCst) {
            drop(file);
            let _ = tokio::fs::remove_file(&part_path).await;
            for done in &downloaded_paths {
                let _ = tokio::fs::remove_file(done).await;
            }
            return Err(DownloadFailure::Cancelled);
        }

        if vol_written == 0 {
            drop(file);
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(DownloadFailure::Error(format!(
                "Server returned an empty file (0 bytes) for {}",
                vol.dest_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("download")
            )));
        }

        file.flush()
            .await
            .map_err(|e| DownloadFailure::Error(format!("flush failed: {e}")))?;
        file.sync_data()
            .await
            .map_err(|e| DownloadFailure::Error(format!("sync failed: {e}")))?;
        drop(file);

        // Atomic rename `.part` -> final volume path
        if vol.dest_path.exists() {
            let _ = tokio::fs::remove_file(&vol.dest_path).await;
        }
        tokio::fs::rename(&part_path, &vol.dest_path)
            .await
            .map_err(|e| DownloadFailure::Error(format!("failed finalizing file: {e}")))?;

        downloaded_paths.push(vol.dest_path.clone());
    }

    if bytes_done == 0 {
        return Err(DownloadFailure::Error(
            "Download completed with 0 bytes written.".into(),
        ));
    }

    let mut blake3_hash = hasher.finalize().to_hex().to_string();
    let mut recorded_bytes = bytes_done;
    let final_total = total_bytes_all.max(bytes_done);
    let elapsed_secs = started_at.elapsed().as_secs_f64().max(0.05);
    let avg_speed = (bytes_done as f64 / elapsed_secs) as u64;
    queue
        .update_progress(job_id, "finalizing", bytes_done, final_total, avg_speed)
        .await;

    let mut extracted_files = 0usize;
    let mut extracted_primary: Option<PathBuf> = None;
    let mut installed_apk_path = if spec
        .dest_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("apk"))
        .unwrap_or(false)
    {
        Some(spec.dest_path.clone())
    } else {
        None
    };

    // Detect single `.7z` OR split multi-volume `.7z.001` archives
    let lower_dest = spec
        .dest_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_7z = lower_dest.ends_with(".7z") || lower_dest.ends_with(".7z.001");

    if spec.auto_extract_7z && is_7z {
        queue
            .update_progress(job_id, "decrypting & extracting", bytes_done, final_total, avg_speed)
            .await;

        let vol_paths = downloaded_paths.clone();
        let extract_dir = parent.to_path_buf();
        let passphrase = spec.runtime_passphrase.clone();

        let extract_res = tokio::task::spawn_blocking(move || {
            crate::vault_index::extract_7z_volumes(&vol_paths, &extract_dir, passphrase.as_deref())
        })
        .await
        .map_err(|e| DownloadFailure::Error(format!("extraction task failed: {e}")))?;

        match extract_res {
            Ok(paths) if !paths.is_empty() => {
                extracted_files = paths.len();
                if installed_apk_path.is_none() {
                    installed_apk_path = find_apk_in_dir(parent);
                }
                // Pick primary extracted file: prefer `.apk` for Port assets, otherwise largest extracted file
                extracted_primary = if spec.asset_kind == VaultAssetKind::Port {
                    installed_apk_path.clone().or_else(|| {
                        paths
                            .iter()
                            .max_by_key(|p| fs::metadata(p).map(|m| m.len()).unwrap_or(0))
                            .cloned()
                    })
                } else {
                    paths
                        .iter()
                        .max_by_key(|p| fs::metadata(p).map(|m| m.len()).unwrap_or(0))
                        .cloned()
                };

                // Bug #1 fix: delete staging `.7z` / `.7z.001+` archive volumes after extraction succeeds!
                for vol_path in &downloaded_paths {
                    if !paths.iter().any(|p| p == vol_path) {
                        let _ = fs::remove_file(vol_path);
                    }
                }

                // Bug #2 fix: compute real `size_bytes` and streaming `blake3_hash` on the ACTUAL
                // extracted file (NEVER store the deleted `.7z` archive's size/hash in `.gx/gx.db`!).
                if let Some(ref primary) = extracted_primary {
                    queue
                        .update_progress(
                            job_id,
                            "verifying extracted file",
                            bytes_done,
                            final_total,
                            avg_speed,
                        )
                        .await;
                    let primary_clone = primary.clone();
                    if let Ok(Ok((actual_sz, actual_hash))) = tokio::task::spawn_blocking(move || {
                        compute_file_size_and_blake3(&primary_clone)
                    })
                    .await
                    {
                        recorded_bytes = actual_sz;
                        blake3_hash = actual_hash;
                    }
                }
            }
            Ok(_) => {
                return Err(DownloadFailure::Error(format!(
                    "Downloaded to {}, but archive extracted zero files.",
                    spec.dest_path.display()
                )));
            }
            Err(err) => {
                // Keep staging `.7z` volumes on disk ONLY when extraction fails so user can retry.
                return Err(DownloadFailure::Error(format!(
                    "Downloaded to {}, but decryption/extraction failed: {err}",
                    spec.dest_path.display()
                )));
            }
        }
    }

    let final_path = extracted_primary
        .clone()
        .unwrap_or_else(|| spec.dest_path.clone());
    let primary_output_path = installed_apk_path
        .clone()
        .or(extracted_primary)
        .unwrap_or_else(|| spec.dest_path.clone());

    Ok(StreamOutcome {
        final_path,
        primary_output_path,
        installed_apk_path,
        bytes_written: recorded_bytes,
        blake3_hash,
        extracted_files,
    })
}

fn compute_file_size_and_blake3(path: &Path) -> std::io::Result<(u64, String)> {
    use std::io::Read;
    let mut f = fs::File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    Ok((total, hasher.finalize().to_hex().to_string()))
}

#[allow(dead_code)]
fn extract_7z_archive(
    archive_path: &Path,
    dest_dir: &Path,
    passphrase: Option<&str>,
) -> Result<usize, String> {
    let paths = crate::vault_index::extract_7z_volumes(
        &[archive_path.to_path_buf()],
        dest_dir,
        passphrase,
    )?;
    Ok(paths.len())
}

#[allow(dead_code)]
fn count_files_in_dir(dir: &Path) -> usize {
    WalkDir::new(dir)
        .max_depth(6)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .count()
}

fn record_download_in_vault(
    vault: &Arc<Mutex<VaultHandle>>,
    vault_root: &Path,
    spec: &DownloadSpec,
    outcome: &StreamOutcome,
) {
    let Ok(rel_final) = outcome.final_path.strip_prefix(vault_root) else {
        return;
    };
    let rel_str = rel_final.to_string_lossy().replace('\\', "/");
    let now_unix = Utc::now().timestamp();
    let now_iso = Utc::now().to_rfc3339();
    let canon_gid = spec.game_id.as_deref().map(canonical_game_id);

    let file_rec = VaultFileRecord {
        rel_path: rel_str.clone(),
        asset_kind: spec.asset_kind,
        game_id: canon_gid.clone(),
        target_os: spec.target_os,
        runner_kind: RunnerKind::NativePort,
        encrypted: spec.asset_kind.requires_encryption(),
        size_bytes: outcome.bytes_written,
        mtime_unix: now_unix,
        partial_hash: None,
        blake3_hash: Some(outcome.blake3_hash.clone()),
        verify_status: VaultFileHealth::Ok,
        last_verified_at: Some(now_iso.clone()),
    };

    let apk_rel = outcome
        .installed_apk_path
        .as_ref()
        .and_then(|p| p.strip_prefix(vault_root).ok())
        .map(|p| p.to_string_lossy().replace('\\', "/"));

    let mut installed_paths = vec![rel_str.clone()];
    if let Some(ar) = &apk_rel {
        if !installed_paths.contains(ar) {
            installed_paths.push(ar.clone());
        }
    }

    let gid = canon_gid.unwrap_or_else(|| "vault".to_string());
    let receipt_id = match (&spec.port_id, spec.target_os) {
        (Some(pid), Some(os)) => format!("{gid}:{pid}:{}", os.as_str()),
        (Some(pid), None) => format!("{gid}:{pid}"),
        (None, Some(os)) => format!("{gid}:game:{}", os.as_str()),
        (None, None) => format!("{gid}:file"),
    };
    let title = lookup_game_meta(&gid)
        .map(|m| m.title.to_string())
        .unwrap_or_else(|| friendly_game_title(&gid));

    let total_bytes = outcome
        .final_path
        .parent()
        .map(recursive_dir_size)
        .unwrap_or(outcome.bytes_written)
        .max(outcome.bytes_written);

    let receipt = InstallReceipt {
        id: receipt_id,
        game_id: gid,
        title,
        port_id: spec.port_id.clone(),
        package_name: spec.package_name.clone(),
        package_version_code: None,
        target_os: spec.target_os.unwrap_or_else(TargetOs::current_host),
        source_kind: spec.source_kind.clone(),
        installed_rel_paths: installed_paths,
        port_data_dir: None,
        installer_apk_rel_path: apk_rel,
        blake3_hash: Some(outcome.blake3_hash.clone()),
        total_bytes,
        installed_at: now_iso,
    };

    if let Ok(v) = vault.lock() {
        let _ = v.upsert_file(&file_rec);
        let _ = v.upsert_install_receipt(&receipt);
    }
}

async fn persist_queue_snapshot(queue: &DualLaneQueue, data_dir: &Path) {
    let q_state_path = data_dir.join("queue_state.json");
    let _ = queue.snapshot_state().await.save_atomic(&q_state_path);
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::get;
    use axum::Router;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn streams_real_http_file_with_blake3_and_vault_receipt() {
        let base = std::env::temp_dir().join(format!("gx_dl_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let data_dir = base.join("data");
        let vault_root = base.join("vault");
        fs::create_dir_all(&data_dir).unwrap();
        let vault = Arc::new(Mutex::new(VaultHandle::open_or_init(&vault_root).unwrap()));

        // Spin up a real local HTTP server serving a 1.5 MB test APK payload
        let payload = vec![0x50u8; 1_500_000];
        let expected_hash = blake3::hash(&payload).to_hex().to_string();
        let payload_clone = payload.clone();

        let mock_app = Router::new().route(
            "/release/TestPort.apk",
            get(move || {
                let body = payload_clone.clone();
                async move { body }
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, mock_app).await;
        });

        let queue = DualLaneQueue::new(64);
        let lane_a_lock = Arc::new(tokio::sync::Mutex::new(()));
        let client = crate::gdrive::build_pure_rust_http_client().unwrap();
        let dest = vault_root.join("ports/android/zelda-mm/TestPort.apk");

        let (job_id, coalesced) = enqueue_and_spawn_download(
            client,
            queue.clone(),
            lane_a_lock,
            vault.clone(),
            vault_root.clone(),
            data_dir,
            DownloadSpec {
                coalescing_key: "port:2ship2harkinian:android".into(),
                kind: JobKind::ApkInstall,
                title: "2 Ship 2 Harkinian (android)".into(),
                url: format!("http://{addr}/release/TestPort.apk"),
                bearer_token: None,
                expected_bytes: payload.len() as u64,
                dest_path: dest.clone(),
                extra_volumes: Vec::new(),
                asset_kind: VaultAssetKind::Port,
                game_id: Some("zelda-mm".into()),
                port_id: Some("2ship2harkinian".into()),
                package_name: Some("com.harbourmasters.twoship".into()),
                target_os: Some(TargetOs::Android),
                source_kind: "github_release".into(),
                auto_extract_7z: false,
                runtime_passphrase: None,
            },
        )
        .await;

        assert!(!coalesced);

        // Wait for completion (up to 5s)
        let mut final_job = None;
        for _ in 0..100 {
            if let Some(j) = queue.get_job(&job_id).await {
                if matches!(j.status, JobStatus::Completed | JobStatus::Failed) {
                    final_job = Some(j);
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let j = final_job.expect("download job should finish");
        assert_eq!(j.status, JobStatus::Completed, "err={:?}", j.error);
        assert_eq!(j.bytes_done, payload.len() as u64);
        assert_eq!(j.blake3_hash.as_deref(), Some(expected_hash.as_str()));
        assert_eq!(j.output_path.as_deref(), Some(dest.to_string_lossy().as_ref()));
        assert!(dest.is_file());
        assert!(!part_path_for(&dest).exists());
        assert_eq!(fs::metadata(&dest).unwrap().len(), payload.len() as u64);

        // Verify install receipt recorded in `.gx/gx.db`
        let receipts = vault.lock().unwrap().list_install_receipts().unwrap();
        assert_eq!(receipts.len(), 1);
        assert_eq!(receipts[0].game_id, "zelda-mm");
        assert_eq!(
            receipts[0].installer_apk_rel_path.as_deref(),
            Some("ports/android/zelda-mm/TestPort.apk")
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn extracts_7z_deletes_staging_archive_and_records_extracted_blake3() {
        let base = std::env::temp_dir().join(format!("gx_dl_7z_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let data_dir = base.join("data");
        let vault_root = base.join("vault");
        fs::create_dir_all(&data_dir).unwrap();
        let vault = Arc::new(Mutex::new(VaultHandle::open_or_init(&vault_root).unwrap()));

        let rom_payload = b"REAL-N64-ROM-PAYLOAD-BYTES-FOR-BLAKE3-CHECK-1234567890".repeat(512);
        let expected_rom_hash = blake3::hash(&rom_payload).to_hex().to_string();

        // Build real encrypted .7z archive containing Banjo.z64
        let mut out_buf = std::io::Cursor::new(Vec::new());
        {
            let mut writer = sevenz_rust2::ArchiveWriter::new(&mut out_buf).unwrap();
            writer.set_content_methods(vec![
                sevenz_rust2::encoder_options::AesEncoderOptions::new(
                    sevenz_rust2::Password::from("secret-pw"),
                )
                .into(),
                sevenz_rust2::EncoderMethod::LZMA2.into(),
            ]);
            writer.set_encrypt_header(true);
            writer
                .push_archive_entry(
                    sevenz_rust2::ArchiveEntry::new_file("Banjo-Kazooie_USA.z64"),
                    Some(std::io::Cursor::new(rom_payload.clone())),
                )
                .unwrap();
            writer.finish().unwrap();
        }
        let archive_bytes = out_buf.into_inner();
        let archive_clone = archive_bytes.clone();

        let mock_app = Router::new().route(
            "/pkg_022.7z",
            get(move || {
                let body = archive_clone.clone();
                async move { body }
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, mock_app).await;
        });

        let queue = DualLaneQueue::new(64);
        let lane_a_lock = Arc::new(tokio::sync::Mutex::new(()));
        let client = crate::gdrive::build_pure_rust_http_client().unwrap();
        let staging_dest = vault_root.join("games/banjo-kazooie/pkg_022.7z");

        let (job_id, _) = enqueue_and_spawn_download(
            client,
            queue.clone(),
            lane_a_lock,
            vault.clone(),
            vault_root.clone(),
            data_dir,
            DownloadSpec {
                coalescing_key: "game:banjo-kazooie:pkg_022.7z".into(),
                kind: JobKind::Download,
                title: "Banjo-Kazooie".into(),
                url: format!("http://{addr}/pkg_022.7z"),
                bearer_token: None,
                expected_bytes: archive_bytes.len() as u64,
                dest_path: staging_dest.clone(),
                extra_volumes: Vec::new(),
                asset_kind: VaultAssetKind::Game,
                game_id: Some("banjo-kazooie".into()),
                port_id: None,
                package_name: None,
                target_os: Some(TargetOs::Android),
                source_kind: "gdrive".into(),
                auto_extract_7z: true,
                runtime_passphrase: Some("secret-pw".into()),
            },
        )
        .await;

        let mut final_job = None;
        for _ in 0..100 {
            if let Some(j) = queue.get_job(&job_id).await {
                if matches!(j.status, JobStatus::Completed | JobStatus::Failed) {
                    final_job = Some(j);
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let j = final_job.expect("job should finish");
        assert_eq!(j.status, JobStatus::Completed, "err={:?}", j.error);

        // Bug #1: staging .7z MUST be deleted after extraction
        assert!(!staging_dest.exists(), "staging .7z archive must be deleted after extraction");

        // Extracted .z64 MUST exist and vault_files MUST hold the .z64's REAL size and BLAKE3!
        let extracted = vault_root.join("games/banjo-kazooie/Banjo-Kazooie_USA.z64");
        assert!(extracted.is_file());
        let rec = vault
            .lock()
            .unwrap()
            .get_file("games/banjo-kazooie/Banjo-Kazooie_USA.z64")
            .unwrap()
            .expect("extracted record in gx.db");
        assert_eq!(rec.size_bytes, rom_payload.len() as u64);
        assert_eq!(rec.blake3_hash.as_deref(), Some(expected_rom_hash.as_str()));

        // Running vault_verify MUST pass with zero corrupted alerts!
        let cancel = Arc::new(AtomicBool::new(false));
        let vrep = gx_core::vault_verify::verify_vault(&vault.lock().unwrap(), None, true, &cancel).unwrap();
        assert_eq!(vrep.corrupted_count, 0, "extracted file must verify cleanly without false Corrupted alert");

        let _ = fs::remove_dir_all(&base);
    }
}
