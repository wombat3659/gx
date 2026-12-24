//! `gx` CLI — Standalone deterministic vault, conversion, layout, dedup, save backup/sync,
//! and integrity verification CLI (zero Shadow PC / zero mandatory AI dependency).

use gx_core::dedup::{
    list_quarantine, purge_quarantine_item, restore_from_quarantine, scan_duplicates,
    MIN_DEDUP_SIZE_BYTES,
};
use gx_core::mandates::{LayoutFormatMode, PreferredDiscFormat, TargetOs};
use gx_core::port_registry::scan_port_data_folders;
use gx_core::rvz_convert::{convert_rvz_to_iso, inspect_disc_header, RvzConvertOptions};
use gx_core::save_sync::{
    activate_profile_to_device, backup_port_saves_and_assets_on_device, list_open_conflicts,
    list_snapshots, resolve_save_conflict, restore_snapshot, ConflictResolution,
    DEFAULT_SNAPSHOT_KEEP,
};
use gx_core::vault_db::VaultHandle;
use gx_core::vault_layout::{
    apply_format_vault_layout, plan_format_vault_layout, FormatVaultOptions,
};
use gx_core::vault_verify::verify_vault;
use gx_core::{GX_USER_AGENT, GX_VERSION};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        print_usage();
        return;
    }

    let res: Result<(), String> = match args[0].as_str() {
        "version" | "--version" | "-V" => {
            println!("gx {GX_VERSION} ({GX_USER_AGENT})");
            Ok(())
        }
        "daemon" => run_daemon(&args[1..]).await,
        "inspect" => run_inspect(&args[1..]),
        "convert" => run_convert(&args[1..]).await,
        "vault" => run_vault(&args[1..]),
        "layout" => run_layout(&args[1..]),
        "dupes" => run_dupes(&args[1..]),
        "quarantine" => run_quarantine(&args[1..]),
        "saves" => run_saves(&args[1..]),
        _ => {
            print_usage();
            std::process::exit(2);
        }
    };

    if let Err(err) = res {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

fn default_platform_data_dir() -> PathBuf {
    if let Ok(env_dir) = std::env::var("GX_DATA_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
            let trimmed = local_app.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed).join("gx");
            }
        }
        if let Ok(user_profile) = std::env::var("USERPROFILE") {
            return PathBuf::from(user_profile).join("AppData").join("Local").join("gx");
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    {
        if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME") {
            let trimmed = xdg_data.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed).join("gx");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(".local").join("share").join("gx");
        }
    }
    PathBuf::from(".gx_data")
}

fn default_platform_vault_root(data_dir: &std::path::Path) -> PathBuf {
    if cfg!(target_os = "android") {
        return PathBuf::from(gx_core::CANONICAL_ANDROID_ROOT);
    }
    data_dir.join("GxVault")
}

fn print_daemon_usage() {
    eprintln!("Usage: gx daemon [OPTIONS]");
    eprintln!("Options:");
    eprintln!("  --vault-root <path>   Set vault root directory (alias: --recv-dir)");
    eprintln!("  --data-dir <path>     Set device config/state directory (env: GX_DATA_DIR)");
    eprintln!("  --http-bind <addr>    Bind address (default: 127.0.0.1:8780)");
    eprintln!("  --name <device_name>  Display name for this device (default: gx-device)");
    eprintln!("  --role <role>         Accepted for Android wrapper compatibility");
    eprintln!("  -h, --help            Show this help message");
}

async fn run_daemon(args: &[String]) -> Result<(), String> {
    let mut data_dir = default_platform_data_dir();
    let mut explicit_vault_root: Option<PathBuf> = None;
    let mut http_bind = format!("127.0.0.1:{}", gx_core::DAEMON_DEFAULT_PORT);
    let mut name = "gx-device".to_string();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_daemon_usage();
                return Ok(());
            }
            "--data-dir" => {
                i += 1;
                data_dir = PathBuf::from(args.get(i).ok_or("missing --data-dir")?);
            }
            "--recv-dir" | "--vault-root" => {
                i += 1;
                explicit_vault_root = Some(PathBuf::from(args.get(i).ok_or("missing --vault-root")?));
            }
            "--http-bind" => {
                i += 1;
                http_bind = args.get(i).ok_or("missing --http-bind")?.clone();
            }
            "--name" => {
                i += 1;
                name = args.get(i).ok_or("missing --name")?.clone();
            }
            "--role" => {
                i += 1; // Accepted for v0.9.4 Android wrapper compatibility
            }
            "--anchor" | "--messaging-only" => {}
            other => return Err(format!("unknown daemon flag: {other}")),
        }
        i += 1;
    }

    let recv_dir = if let Some(explicit) = explicit_vault_root {
        explicit
    } else {
        let cfg_path = data_dir.join("device_config.json");
        gx_core::vault_db::DeviceConfig::load_from_file(&cfg_path)
            .ok()
            .map(|c| c.active_vault_root)
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| default_platform_vault_root(&data_dir))
    };

    let addr: std::net::SocketAddr = http_bind
        .parse()
        .map_err(|e| format!("invalid --http-bind {http_bind}: {e}"))?;
    eprintln!("gx v{GX_VERSION} starting daemon:");
    eprintln!("  data_dir:   {}", data_dir.display());
    eprintln!("  vault_root: {}", recv_dir.display());
    let state =
        gx_gateway::GatewayState::new(data_dir, recv_dir, addr.port(), name, None).await?;
    eprintln!("gx v{GX_VERSION} standalone daemon listening on http://{addr}");
    gx_gateway::serve(addr, state).await
}

fn run_inspect(args: &[String]) -> Result<(), String> {
    let input = args.first().ok_or("missing <disc_image>")?;
    let info = inspect_disc_header(&PathBuf::from(input)).map_err(|e| e.to_string())?;
    println!("{}", serde_json::to_string_pretty(&info).unwrap_or_default());
    Ok(())
}

async fn run_convert(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        return Err("missing <input.rvz>".into());
    }
    let input_path = PathBuf::from(&args[0]);
    let mut output_path: Option<PathBuf> = None;
    let mut game_id: Option<String> = None;
    let mut delete_source = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                output_path = Some(PathBuf::from(args.get(i).ok_or("missing --out")?));
            }
            "--game" => {
                i += 1;
                game_id = Some(args.get(i).ok_or("missing --game")?.clone());
            }
            "--delete-source" => delete_source = true,
            other => return Err(format!("unknown flag: {other}")),
        }
        i += 1;
    }

    let out = output_path.unwrap_or_else(|| input_path.with_extension("iso"));
    let opts = RvzConvertOptions {
        input_path,
        output_path: out,
        game_id,
        delete_source,
        preloader_threads: None,
        available_bytes_override: None,
    };

    let cancel = Arc::new(AtomicBool::new(false));
    let outcome = convert_rvz_to_iso(opts, cancel, |p| {
        eprintln!(
            "progress: {}/{} bytes ({:.1} MiB/s)",
            p.bytes_done,
            p.bytes_total,
            p.speed_bps as f64 / (1024.0 * 1024.0)
        );
    })
    .await
    .map_err(|e| e.to_string())?;

    println!(
        "{}",
        serde_json::to_string_pretty(&outcome).unwrap_or_default()
    );
    Ok(())
}

fn run_vault(args: &[String]) -> Result<(), String> {
    let sub = args.first().map(String::as_str).unwrap_or("");
    match sub {
        "init" => {
            let root = args.get(1).ok_or("usage: gx vault init <vault_root>")?;
            let vault = VaultHandle::open_or_init(root).map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::to_string_pretty(vault.marker()).unwrap_or_default()
            );
            Ok(())
        }
        "export" | "move" => {
            let src = args
                .get(1)
                .ok_or("usage: gx vault export <src> <dest> [--format rvz|iso|on_demand]")?;
            let dest = args
                .get(2)
                .ok_or("usage: gx vault export <src> <dest> [--format rvz|iso|on_demand]")?;
            let mut fmt = PreferredDiscFormat::Rvz;
            let mut i = 3;
            while i < args.len() {
                if args[i] == "--format" {
                    i += 1;
                    let v = args.get(i).ok_or("missing --format value")?;
                    fmt = match v.as_str() {
                        "rvz" => PreferredDiscFormat::Rvz,
                        "iso" => PreferredDiscFormat::Iso,
                        "on_demand" => PreferredDiscFormat::OnDemand,
                        _ => return Err(format!("invalid format: {v}")),
                    };
                }
                i += 1;
            }
            let vault = VaultHandle::open_or_init(src).map_err(|e| e.to_string())?;
            let report = vault
                .export_vault_vacuum_into(dest, fmt)
                .map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::to_string_pretty(&report).unwrap_or_default()
            );
            Ok(())
        }
        "verify" => {
            let root = args
                .get(1)
                .ok_or("usage: gx vault verify <vault_root> [--game <game_id>] [--deep]")?;
            let mut game_filter: Option<String> = None;
            let mut deep = false;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--game" => {
                        i += 1;
                        game_filter = Some(args.get(i).ok_or("missing --game")?.clone());
                    }
                    "--deep" => deep = true,
                    other => return Err(format!("unknown flag: {other}")),
                }
                i += 1;
            }
            let vault = VaultHandle::open_or_init(root).map_err(|e| e.to_string())?;
            let cancel = Arc::new(AtomicBool::new(false));
            let report = verify_vault(&vault, game_filter.as_deref(), deep, &cancel)
                .map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::to_string_pretty(&report).unwrap_or_default()
            );
            Ok(())
        }
        _ => Err("usage: gx vault [init|export|verify]".into()),
    }
}

fn run_layout(args: &[String]) -> Result<(), String> {
    if args.first().map(String::as_str) != Some("format") {
        return Err(
            "usage: gx layout format <src> [--dest <dest>] [--dry-run|--apply] [--mode copy|move]"
                .into(),
        );
    }
    let src = args.get(1).map(PathBuf::from).ok_or("missing <src>")?;
    let mut dest = src.clone();
    let mut opts = FormatVaultOptions::default();

    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--dest" => {
                i += 1;
                dest = PathBuf::from(args.get(i).ok_or("missing --dest")?);
            }
            "--dry-run" => opts.dry_run = true,
            "--apply" => opts.dry_run = false,
            "--mode" => {
                i += 1;
                let m = args.get(i).ok_or("missing --mode")?;
                opts.mode = match m.as_str() {
                    "copy" => LayoutFormatMode::Copy,
                    "move" => LayoutFormatMode::Move,
                    _ => return Err(format!("invalid --mode: {m}")),
                };
            }
            other => return Err(format!("unknown flag: {other}")),
        }
        i += 1;
    }

    let plan = plan_format_vault_layout(&src, &dest, &opts).map_err(|e| e.to_string())?;
    if opts.dry_run {
        println!("{}", serde_json::to_string_pretty(&plan).unwrap_or_default());
    } else {
        let report = apply_format_vault_layout(&plan, &opts).map_err(|e| e.to_string())?;
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
    }
    Ok(())
}

fn run_dupes(args: &[String]) -> Result<(), String> {
    if args.first().map(String::as_str) != Some("scan") {
        return Err("usage: gx dupes scan <vault_root>".into());
    }
    let root = args.get(1).ok_or("missing <vault_root>")?;
    let vault = VaultHandle::open_or_init(root).map_err(|e| e.to_string())?;
    let pairs = scan_duplicates(&vault, &[], MIN_DEDUP_SIZE_BYTES).map_err(|e| e.to_string())?;
    println!(
        "{}",
        serde_json::to_string_pretty(&pairs).unwrap_or_default()
    );
    Ok(())
}

fn run_quarantine(args: &[String]) -> Result<(), String> {
    let sub = args.first().map(String::as_str).unwrap_or("");
    match sub {
        "list" => {
            let root = args.get(1).ok_or("usage: gx quarantine list <vault_root>")?;
            let items = list_quarantine(&PathBuf::from(root)).map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::to_string_pretty(&items).unwrap_or_default()
            );
            Ok(())
        }
        "restore" => {
            let root = args
                .get(1)
                .ok_or("usage: gx quarantine restore <vault_root> <id>")?;
            let id = args
                .get(2)
                .ok_or("usage: gx quarantine restore <vault_root> <id>")?;
            let vault = VaultHandle::open_or_init(root).map_err(|e| e.to_string())?;
            let restored = restore_from_quarantine(&vault, id).map_err(|e| e.to_string())?;
            println!("restored: {}", restored.display());
            Ok(())
        }
        "purge" => {
            let root = args
                .get(1)
                .ok_or("usage: gx quarantine purge <vault_root> <id> --confirm")?;
            let id = args
                .get(2)
                .ok_or("usage: gx quarantine purge <vault_root> <id> --confirm")?;
            let confirm = args.iter().any(|a| a == "--confirm");
            purge_quarantine_item(&PathBuf::from(root), id, confirm).map_err(|e| e.to_string())?;
            println!("purged: {id}");
            Ok(())
        }
        _ => Err("usage: gx quarantine [list|restore|purge]".into()),
    }
}

fn run_saves(args: &[String]) -> Result<(), String> {
    let sub = args.first().map(String::as_str).unwrap_or("");
    match sub {
        "scan" => {
            let root = args
                .get(1)
                .ok_or("usage: gx saves scan <vault_root> <game_id> [port_id]")?;
            let game_id = args
                .get(2)
                .ok_or("usage: gx saves scan <vault_root> <game_id> [port_id]")?;
            let port_id = args.get(3).map(String::as_str);
            let vault = VaultHandle::open_or_init(root).map_err(|e| e.to_string())?;
            let rep = scan_port_data_folders(&vault, game_id, port_id, TargetOs::current_host(), None);
            println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
            Ok(())
        }
        "backup" => {
            let root = args
                .get(1)
                .ok_or("usage: gx saves backup <vault_root> <game_id> [port_id]")?;
            let game_id = args
                .get(2)
                .ok_or("usage: gx saves backup <vault_root> <game_id> [port_id]")?;
            let port_id = args.get(3).map(String::as_str);
            let vault = VaultHandle::open_or_init(root).map_err(|e| e.to_string())?;
            let rep = backup_port_saves_and_assets_on_device(
                &vault,
                game_id,
                port_id,
                TargetOs::current_host(),
                "local",
                None,
            )
            .map_err(|e| e.to_string())?;
            println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
            Ok(())
        }
        "activate" => {
            let root = args
                .get(1)
                .ok_or("usage: gx saves activate <vault_root> <game_id> [port_id]")?;
            let game_id = args
                .get(2)
                .ok_or("usage: gx saves activate <vault_root> <game_id> [port_id]")?;
            let port_id = args.get(3).map(String::as_str);
            let vault = VaultHandle::open_or_init(root).map_err(|e| e.to_string())?;
            let rep = activate_profile_to_device(
                &vault,
                game_id,
                port_id,
                TargetOs::current_host(),
                true,
                true,
                "local",
                None,
            )
            .map_err(|e| e.to_string())?;
            println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
            Ok(())
        }
        "snapshots" => {
            let root = args
                .get(1)
                .ok_or("usage: gx saves snapshots <vault_root> <game_id>")?;
            let game_id = args
                .get(2)
                .ok_or("usage: gx saves snapshots <vault_root> <game_id>")?;
            let list = list_snapshots(&PathBuf::from(root), game_id).map_err(|e| e.to_string())?;
            println!("{}", serde_json::to_string_pretty(&list).unwrap_or_default());
            Ok(())
        }
        "restore" => {
            let root = args
                .get(1)
                .ok_or("usage: gx saves restore <vault_root> <game_id> <snapshot_id> <target_dir>")?;
            let game_id = args.get(2).ok_or("missing <game_id>")?;
            let snap_id = args.get(3).ok_or("missing <snapshot_id>")?;
            let target_dir = args.get(4).ok_or("missing <target_dir>")?;
            let vault = VaultHandle::open_or_init(root).map_err(|e| e.to_string())?;
            let pre = restore_snapshot(
                &vault,
                game_id,
                snap_id,
                &PathBuf::from(target_dir),
                "local",
                DEFAULT_SNAPSHOT_KEEP,
            )
            .map_err(|e| e.to_string())?;
            println!("{}", serde_json::to_string_pretty(&pre).unwrap_or_default());
            Ok(())
        }
        "conflicts" => {
            let root = args.get(1).ok_or("usage: gx saves conflicts <vault_root>")?;
            let vault = VaultHandle::open_or_init(root).map_err(|e| e.to_string())?;
            let list = list_open_conflicts(&vault).map_err(|e| e.to_string())?;
            println!("{}", serde_json::to_string_pretty(&list).unwrap_or_default());
            Ok(())
        }
        "resolve" => {
            let root = args.get(1).ok_or("usage: gx saves resolve <vault_root> <conflict_id> --keep local|remote|both <local_dir> <remote_dir>")?;
            let conflict_id = args.get(2).ok_or("missing <conflict_id>")?;
            let mut keep = None;
            let mut dirs = Vec::new();
            let mut i = 3;
            while i < args.len() {
                if args[i] == "--keep" {
                    i += 1;
                    let v = args.get(i).ok_or("missing --keep value")?;
                    keep = Some(match v.as_str() {
                        "local" => ConflictResolution::KeepLocal,
                        "remote" => ConflictResolution::KeepRemote,
                        "both" => ConflictResolution::KeepBoth,
                        _ => return Err(format!("invalid --keep: {v}")),
                    });
                } else {
                    dirs.push(PathBuf::from(&args[i]));
                }
                i += 1;
            }
            let res_mode = keep.ok_or("missing --keep local|remote|both")?;
            if dirs.len() < 2 {
                return Err("missing <local_dir> <remote_dir>".into());
            }
            let vault = VaultHandle::open_or_init(root).map_err(|e| e.to_string())?;
            let hash =
                resolve_save_conflict(&vault, conflict_id, res_mode, &dirs[0], &dirs[1], "local")
                    .map_err(|e| e.to_string())?;
            println!("resolved: {hash}");
            Ok(())
        }
        _ => Err("usage: gx saves [scan|backup|activate|snapshots|restore|conflicts|resolve]".into()),
    }
}

fn print_usage() {
    eprintln!("gx {GX_VERSION} — standalone deterministic vault CLI (zero Shadow PC / AI dependency)");
    eprintln!("Usage:");
    eprintln!("  gx version");
    eprintln!("  gx daemon [--vault-root <path>] [--data-dir <path>] [--http-bind <addr>] [--name <name>]");
    eprintln!("  gx inspect <disc_image>");
    eprintln!("  gx convert <input.rvz> [--out <path>] [--game <game_id>] [--delete-source]");
    eprintln!("  gx vault [init <root> | export <src> <dest> [--format rvz|iso|on_demand] | verify <root> [--game <id>] [--deep]]");
    eprintln!("  gx layout format <src> [--dest <dest>] [--dry-run|--apply] [--mode copy|move]");
    eprintln!("  gx dupes scan <vault_root>");
    eprintln!("  gx quarantine [list <root> | restore <root> <id> | purge <root> <id> --confirm]");
    eprintln!("  gx saves [scan|backup|activate|snapshots|restore|conflicts|resolve] ...");
}
