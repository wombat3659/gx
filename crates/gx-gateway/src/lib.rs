//! `gx-gateway` — Standalone Shadow-Free Local Daemon (`http://127.0.0.1:8780` + `/ws`).
//!
//! Serves:
//! * `/deck`, `/quest`, `/hud` (embedded web UI, upgraded cleanly in Section 5)
//! * `/api/info` (v0.9.8 standalone metadata, zero Shadow PC reliance, AI disabled by default)
//! * `/api/games` (local vault + Quest VR port catalog merge with `vr_mode` & multi-port badges)
//! * `/api/installed` & `/api/uninstall` (real `.gx/gx.db` install receipts + `delete_all_traces`)
//! * `/api/ports/*` (direct on-device GitHub Releases ETag checker + 27-port registry + custom folder override)
//! * `/api/saves/*` & `/api/profiles/*` (on-device `/2S2H/`/`/SOH/`/VR `.o2r` & save scan, backup, activate, rolling 5 snapshots, 3-way conflicts, post-setup cleanup)
//! * `/api/convert/rvz`, `/api/jobs`, `/api/jobs/:job_id/cancel` + `/ws` live telemetry
//! * `/api/vault/*` (layout plan/format, `VACUUM INTO` export, dedup, quarantine, `vault_verify`)
//! * `/api/files`, `/api/files/delete`, `/api/received` (recursive dir sizes + safe port-folder cleanup)
//! * `/api/gdrive/*` (full read/write loopback OAuth2 + direct on-device Drive v3)
//! * `/api/quest/ctrl/*` (standalone wireless Quest 3S ADB control)
//! * `/api/ai/*` (strictly optional OpenAI-compatible / `agy` preset, default Disabled)

pub mod artwork;
pub mod downloader;
pub mod gdrive;
pub mod github_ports;
pub mod quest_adb;
pub mod vault_index;

use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path as AxPath, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Json, Response};
use axum::routing::{get, post};
use axum::Router;
use futures_util::{SinkExt, StreamExt};
use gx_core::ai_bridge::AiConfig;
use gx_core::api_contracts::{
    CancelJobResponse, ConvertRvzRequest, ConvertRvzResponse, DaemonVersionInfo,
};
use gx_core::dedup::{
    ignore_pair, list_quarantine, move_to_quarantine, purge_quarantine_item,
    restore_from_quarantine, scan_duplicates, MIN_DEDUP_SIZE_BYTES,
};
use gx_core::mandates::{LayoutFormatMode, PreferredDiscFormat, TargetOs, VaultAssetKind, VrMode};
use gx_core::port_registry::{
    canonical_game_id, find_all_for_game, find_by_port_id, friendly_game_title, lookup_game_meta,
    scan_port_data_folders, PORT_REGISTRY,
};
use gx_core::queue::{DualLaneQueue, JobKind, PersistedQueueState};
use gx_core::rvz_convert::{
    part_path_for, query_disk_space, run_queued_rvz_convert, RvzConvertOptions,
};
use gx_core::save_sync::{
    activate_profile_to_device, backup_port_saves_and_assets_on_device,
    cleanup_post_setup_redundancies, delete_all_traces, list_open_conflicts, list_snapshots,
    resolve_save_conflict, restore_snapshot, ConflictResolution, DEFAULT_SNAPSHOT_KEEP,
};
use gx_core::vault_db::{DeviceConfig, VaultHandle};
use gx_core::vault_layout::{
    apply_format_vault_layout, plan_format_vault_layout, recursive_dir_size, resolve_target_path,
    FormatVaultOptions,
};
use gx_core::vault_verify::verify_vault;
use gx_core::{DAEMON_DEFAULT_PORT, GX_VERSION};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use tokio::sync::RwLock;
use tower_http::cors::{Any, CorsLayer};

/// Full compiled single-file React 19 UI embedded directly inside the Rust binary
/// (100% offline-capable, zero external CDN dependencies, served on `/`, `/deck`, `/quest`, `/hud`).
const DEFAULT_UI_HTML: &str = include_str!("../assets/index.html");

#[derive(Clone)]
pub struct GatewayState {
    pub data_dir: PathBuf,
    pub vault_root: PathBuf,
    pub storage_fallback: bool,
    pub http_port: u16,
    pub device_name: String,
    pub storage_root_override: Option<PathBuf>,
    pub queue: DualLaneQueue,
    pub lane_a_lock: Arc<tokio::sync::Mutex<()>>,
    pub lane_b_lock: Arc<tokio::sync::Mutex<()>>,
    pub runtime_passphrase: Arc<RwLock<Option<String>>>,
    pub decrypted_drive_index: Arc<RwLock<Option<vault_index::DecryptedDriveIndex>>>,
    pub decrypted_ports_manifest: Arc<RwLock<Option<vault_index::DecryptedPortsManifest>>>,
    pub pending_pkce: Arc<RwLock<HashMap<String, gdrive::PkceOAuthSession>>>,
    pub drive_catalog_cache: Arc<RwLock<Option<gdrive::DriveArchiveCatalog>>>,
    pub vault: Arc<Mutex<VaultHandle>>,
    pub device_cfg: Arc<RwLock<DeviceConfig>>,
    pub ai_cfg: Arc<RwLock<AiConfig>>,
    pub http_client: reqwest::Client,
    pub ui_html: Arc<String>,
}

impl GatewayState {
    pub async fn new(
        data_dir: PathBuf,
        vault_root: PathBuf,
        http_port: u16,
        device_name: String,
        storage_root_override: Option<PathBuf>,
    ) -> Result<Self, String> {
        fs::create_dir_all(&data_dir).map_err(|e| e.to_string())?;
        let (effective_vault_root, vault, storage_fallback) = match VaultHandle::open_or_init(&vault_root) {
            Ok(v) => (vault_root, v, false),
            Err(primary_err) => {
                let fallback = data_dir.join("vault");
                eprintln!(
                    "warn: could not open vault at {} ({primary_err}); falling back to writable app storage {}",
                    vault_root.display(),
                    fallback.display()
                );
                let v = VaultHandle::open_or_init(&fallback).map_err(|e| e.to_string())?;
                (fallback, v, true)
            }
        };

        // Load or create device-local config (strictly outside the portable vault).
        let cfg_path = data_dir.join("device_config.json");
        let mut device_cfg = if cfg_path.exists() {
            DeviceConfig::load_from_file(&cfg_path).unwrap_or_else(|_| {
                DeviceConfig::standalone_default(&device_name, effective_vault_root.clone())
            })
        } else {
            let c = DeviceConfig::standalone_default(&device_name, effective_vault_root.clone());
            let _ = c.save_atomic(&cfg_path);
            c
        };
        if !device_name.trim().is_empty() && device_cfg.device_name != device_name {
            device_cfg.device_name = device_name.clone();
            let _ = device_cfg.save_atomic(&cfg_path);
        }

        // Boot crash-recovery sweep on Dual-Lane Queue.
        let queue = DualLaneQueue::new(256);
        let q_state_path = data_dir.join("queue_state.json");
        if let Ok(persisted) = PersistedQueueState::load_from_file(&q_state_path) {
            let scan_dirs = vec![
                effective_vault_root.join("games"),
                effective_vault_root.join("ports"),
                effective_vault_root.join("mods"),
                effective_vault_root.join("saves"),
                effective_vault_root.join("inbox"),
            ];
            let _ = queue.crash_recovery_sweep(persisted, &scan_dirs).await;
            let _ = queue.snapshot_state().await.save_atomic(&q_state_path);
        }

        let http_client = gdrive::build_pure_rust_http_client().map_err(|e| e.to_string())?;

        Ok(Self {
            data_dir,
            vault_root: effective_vault_root,
            storage_fallback,
            http_port,
            device_name,
            storage_root_override,
            queue,
            lane_a_lock: Arc::new(tokio::sync::Mutex::new(())),
            lane_b_lock: Arc::new(tokio::sync::Mutex::new(())),
            runtime_passphrase: Arc::new(RwLock::new(None)),
            decrypted_drive_index: Arc::new(RwLock::new(None)),
            decrypted_ports_manifest: Arc::new(RwLock::new(None)),
            pending_pkce: Arc::new(RwLock::new(HashMap::new())),
            drive_catalog_cache: Arc::new(RwLock::new(None)),
            vault: Arc::new(Mutex::new(vault)),
            device_cfg: Arc::new(RwLock::new(device_cfg)),
            ai_cfg: Arc::new(RwLock::new(AiConfig::default())),
            http_client,
            ui_html: Arc::new(DEFAULT_UI_HTML.to_string()),
        })
    }

    pub fn with_ui_html(mut self, html: String) -> Self {
        self.ui_html = Arc::new(html);
        self
    }
}

pub fn build_router(state: GatewayState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        // Embedded Web UIs
        .route("/", get(serve_ui))
        .route("/deck", get(serve_ui))
        .route("/quest", get(serve_ui))
        .route("/hud", get(serve_ui))
        // Live Dual-Lane Queue Telemetry WebSocket
        .route("/ws", get(ws_handler))
        // Core Info & Catalog (Shadow-Free + Strict OS/VR Separation + Alias Pairing + Live Drive Merge)
        .route("/health", get(api_health))
        .route("/api/info", get(api_info))
        .route("/api/games", get(api_games))
        .route("/api/games/{game_id}/rename", post(api_games_rename))
        .route("/api/installed", get(api_installed))
        .route("/api/uninstall", post(api_uninstall))
        // REAL Streaming Downloads (GitHub Releases + Direct Google Drive + Split 7z Decrypt/Extract)
        .route("/api/download/port", post(api_download_port))
        .route("/api/download/game", post(api_download_game))
        .route("/api/download/mod", post(api_download_mod))
        .route("/api/download/profile", post(api_download_profile))
        // 3-Tier Dynamic Game Artwork (Local Cache -> Drive gx/archive/art/ -> Online Auto-Fetch)
        .route("/api/art/{game_id}", get(api_art_get))
        .route("/api/art/{game_id}/refresh", post(api_art_refresh))
        .route("/api/art/{game_id}/upload", post(api_art_upload))
        // Direct On-Device Ports & Verified Registry
        .route("/api/ports", get(api_ports_summary))
        .route("/api/ports/list", get(api_ports_list))
        .route("/api/ports/registry", get(api_ports_registry))
        .route("/api/ports/check", post(api_ports_check))
        .route("/api/ports/override-folder", post(api_ports_override_folder))
        // On-Device Saves & .o2r/.otr Backup, Activate, Snapshots, Conflicts, Cleanup
        .route("/api/profiles", get(api_profiles_list))
        .route("/api/profiles/backup", post(api_profiles_backup))
        .route("/api/profiles/activate", post(api_profiles_activate))
        .route("/api/saves/{game_id}/scan", get(api_saves_scan))
        .route("/api/saves/{game_id}/snapshots", get(api_saves_snapshots))
        .route("/api/saves/{game_id}/restore", post(api_saves_restore))
        .route("/api/saves/{game_id}/cleanup-redundancies", post(api_saves_cleanup))
        .route("/api/saves/conflicts", get(api_saves_conflicts))
        .route("/api/saves/{game_id}/conflicts/resolve", post(api_saves_conflict_resolve))
        // Lane B RVZ->ISO & Dual-Lane Queue Control
        .route("/api/convert/rvz", post(api_convert_rvz))
        .route("/api/jobs", get(api_jobs_list))
        .route("/api/jobs/{job_id}/cancel", post(api_jobs_cancel))
        .route("/api/jobs/{job_id}/delete", post(api_jobs_delete))
        // Vault Layout, Export (VACUUM INTO), Dedup, Quarantine, Verify, Real Unlock/index.7z, Re-Index, Staging Cleanup
        .route("/api/vault/layout/plan", get(api_vault_layout_plan))
        .route("/api/vault/format", post(api_vault_format))
        .route("/api/vault/export", post(api_vault_export))
        .route("/api/vault/duplicates", get(api_vault_duplicates))
        .route("/api/vault/duplicates/resolve", post(api_vault_duplicates_resolve))
        .route("/api/vault/duplicates/ignore", post(api_vault_duplicates_ignore))
        .route("/api/vault/quarantine", get(api_vault_quarantine_list))
        .route("/api/vault/quarantine/{id}/restore", post(api_vault_quarantine_restore))
        .route("/api/vault/quarantine/{id}/purge", post(api_vault_quarantine_purge))
        .route("/api/vault/verify", post(api_vault_verify))
        .route("/api/vault/unlock", post(api_vault_unlock))
        .route("/api/vault/reindex", post(api_vault_reindex))
        .route("/api/vault/lock", post(api_vault_lock))
        .route("/api/vault/passphrase", post(api_vault_passphrase))
        .route("/api/vault/passphrase/status", get(api_vault_passphrase_status))
        .route("/api/vault/clean-staging", post(api_vault_clean_staging))
        // Files & Recursive Received Sizing
        .route("/api/files", get(api_files_list))
        .route("/api/files/delete", post(api_files_delete))
        .route("/api/received", get(api_received))
        // Direct On-Device Google Drive OAuth (PKCE + 1-Tap Android), Browse, Catalog Refresh & Streaming Download
        .route("/api/gdrive/status", get(api_gdrive_status))
        .route("/api/gdrive/quota", get(api_gdrive_quota))
        .route("/api/gdrive/layout", get(api_gdrive_layout))
        .route("/api/gdrive/migrate", post(api_gdrive_migrate))
        .route("/api/gdrive/browse", get(api_gdrive_browse))
        .route("/api/gdrive/refresh", post(api_gdrive_refresh))
        .route("/api/gdrive/download", post(api_gdrive_download))
        .route("/api/gdrive/rclone/detect", get(api_gdrive_rclone_detect))
        .route("/api/gdrive/rclone/import", post(api_gdrive_rclone_import))
        .route("/api/gdrive/oauth/save", post(api_gdrive_oauth_save))
        .route("/api/gdrive/oauth/start", get(api_gdrive_oauth_start))
        .route("/api/gdrive/oauth/callback", get(api_gdrive_oauth_callback))
        .route("/api/gdrive/oauth/exchange-pkce", post(api_gdrive_oauth_exchange_pkce))
        .route("/api/gdrive/oauth/clear", post(api_gdrive_oauth_clear))
        // Standalone Wireless Quest 3S ADB
        .route("/api/quest/ctrl/status", get(api_quest_status))
        .route("/api/quest/ctrl/connect", post(api_quest_connect))
        .route("/api/quest/ctrl/apply", post(api_quest_apply))
        .route("/api/quest/ctrl/shell", post(api_quest_shell))
        .route("/api/quest/ctrl/apps", get(api_quest_apps))
        .route("/api/quest/ctrl/install", post(api_quest_install))
        // Strictly Optional AI Config (Disabled by default)
        .route("/api/ai/status", get(api_ai_status))
        .route("/api/ai/config", post(api_ai_config))
        .layer(cors)
        .with_state(state)
}

pub async fn serve(bind_addr: SocketAddr, state: GatewayState) -> Result<(), String> {
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(bind_addr)
        .await
        .map_err(|e| format!("failed to bind {bind_addr}: {e}"))?;
    axum::serve(listener, app)
        .await
        .map_err(|e| format!("server error: {e}"))
}

async fn serve_ui(State(state): State<GatewayState>) -> Html<String> {
    Html((*state.ui_html).clone())
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<GatewayState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws(socket, state))
}

async fn handle_ws(socket: WebSocket, state: GatewayState) {
    let (mut sender, mut receiver) = socket.split();
    let mut rx = state.queue.subscribe();

    // Send initial job snapshot immediately on connect.
    let initial = json!({
        "type": "jobs_snapshot",
        "jobs": state.queue.list_jobs().await,
        "all_idle": state.queue.is_all_idle().await,
    });
    let _ = sender.send(Message::Text(initial.to_string().into())).await;

    loop {
        tokio::select! {
            ev = rx.recv() => {
                match ev {
                    Ok(telemetry) => {
                        let msg = json!({ "type": "job_telemetry", "job": telemetry });
                        if sender.send(Message::Text(msg.to_string().into())).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            incoming = receiver.next() => {
                match incoming {
                    Some(Ok(Message::Ping(p))) => {
                        let _ = sender.send(Message::Pong(p)).await;
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
}

async fn api_health() -> Json<Value> {
    Json(json!({ "ok": true, "version": gx_core::GX_VERSION }))
}

async fn api_info(State(state): State<GatewayState>) -> Json<Value> {
    let cfg = state.device_cfg.read().await;
    let ai = state.ai_cfg.read().await;
    let mut info = DaemonVersionInfo::default();
    info.host_os = cfg.device_os;
    info.default_source = cfg.default_source.clone();
    info.preferred_disc_format = cfg.preferred_disc_format;
    info.ai_enabled = ai.is_enabled();
    let (disk_total_bytes, disk_free_bytes) = query_disk_space(&state.vault_root).unwrap_or((0, 0));
    let has_prod_keys = state.vault_root.join("system").join("prod.keys").is_file();
    let ram_available_bytes = gx_core::read_available_ram_bytes();
    Json(json!({
        "ok": info.ok,
        "version": info.version,
        "user_agent": info.user_agent,
        "device_name": state.device_name,
        "host_os": info.host_os,
        "vault_root": state.vault_root,
        "storage_fallback": state.storage_fallback,
        "disk_total_bytes": disk_total_bytes,
        "disk_free_bytes": disk_free_bytes,
        "has_prod_keys": has_prod_keys,
        "ram_available_bytes": ram_available_bytes,
        "drive_canonical_root": cfg.drive_canonical_root,
        "drive_ignored_prefix": gdrive::DRIVE_IGNORED_DEV_PATH,
        "standalone_on_device": true,
        "shadow_required": false,
        "default_source": info.default_source,
        "preferred_disc_format": info.preferred_disc_format,
        "ai_enabled": info.ai_enabled,
        "nod_engine_enabled": info.nod_engine_enabled,
        "port": state.http_port,
    }))
}

#[derive(Debug, Deserialize)]
struct GamesQuery {
    vr_mode: Option<String>,
    os: Option<String>,
    include_vr: Option<bool>,
    pairing: Option<String>,
    search: Option<String>,
    refresh_drive: Option<bool>,
}

#[derive(Debug, Serialize)]
struct CatalogGameDto {
    id: String,
    disc_id: Option<String>,
    title: String,
    console: String,
    rel_path: Option<String>,
    size_bytes: u64,
    vr_mode: VrMode,
    has_native_port_os: Vec<String>,
    linked_ports: Vec<Value>,
    mods: Vec<Value>,
    has_game_file: bool,
    has_port_for_os: bool,
    pairing_status: String,
    snapshot_count: usize,
    mod_count: usize,
    has_open_conflict: bool,
    art_url: String,
    verify_status: String,
    blake3_hash: Option<String>,
    installed: bool,
    standalone_vr_port: bool,
    drive_game_file_id: Option<String>,
    drive_game_filename: Option<String>,
    drive_game_size_bytes: Option<u64>,
    drive_profile_file_id: Option<String>,
    drive_profile_filename: Option<String>,
}

fn collect_local_mods_for_game(vault_root: &Path, canon_id: &str, disc_id: Option<&str>) -> Vec<Value> {
    let mut out = Vec::new();
    let mods_root = vault_root.join("mods");
    for candidate in std::iter::once(canon_id).chain(disc_id.into_iter()) {
        let dir = mods_root.join(candidate);
        if dir.is_dir() {
            for entry in walkdir::WalkDir::new(&dir)
                .max_depth(2)
                .into_iter()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_file())
            {
                let p = entry.path();
                let name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("mod")
                    .to_string();
                let rel = p
                    .strip_prefix(vault_root)
                    .map(|r| r.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| format!("mods/{candidate}/{name}"));
                let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
                out.push(json!({
                    "id": format!("local:{name}"),
                    "game_id": canon_id,
                    "title": name,
                    "filename": name,
                    "category": "Local Mod",
                    "size_bytes": sz,
                    "installed": true,
                    "rel_path": rel,
                    "drive_file_id": Value::Null,
                }));
            }
        }
    }
    out
}

fn is_staging_or_metadata_file(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    name.ends_with(".7z")
        || name.contains(".7z.")
        || name.ends_with(".part")
        || name.ends_with(".tmp")
        || name == "release.json"
}

fn dir_has_real_extracted_files(dir: &Path) -> bool {
    walkdir::WalkDir::new(dir)
        .max_depth(4)
        .into_iter()
        .filter_map(|e| e.ok())
        .any(|e| {
            e.file_type().is_file()
                && e.metadata().map(|m| m.len()).unwrap_or(0) > 0
                && !is_staging_or_metadata_file(e.path())
        })
}

/// Detect whether a port already has valid downloaded/extracted files or an `.apk` inside
/// `<vault_root>/ports/<os>/`.
/// Bug #4 fix: for Android/Quest, ONLY report `downloaded = true` when an extracted `.apk`
/// actually exists (never when only a leftover `.7z` or `release.json` sits in the folder!).
fn inspect_local_port_files(
    vault_root: &Path,
    os: TargetOs,
    game_id: &str,
    port_id: &str,
) -> (bool, Option<String>, Option<String>, u64) {
    let os_dirs: &[&str] = match os {
        TargetOs::Quest => &["quest", "quest-vr"],
        other => &[other.as_str()],
    };
    let mut candidate_dirs = Vec::new();
    for od in os_dirs {
        candidate_dirs.push(vault_root.join("ports").join(od).join(game_id));
        if port_id != game_id {
            candidate_dirs.push(vault_root.join("ports").join(od).join(port_id));
        }
    }
    for dir in candidate_dirs {
        if dir.is_dir() {
            let apk = downloader::find_apk_in_dir(&dir);
            if matches!(os, TargetOs::Android | TargetOs::Quest) {
                if let Some(apk_path) = apk {
                    let sz = fs::metadata(&apk_path)
                        .map(|m| m.len())
                        .unwrap_or_else(|_| recursive_dir_size(&dir));
                    return (
                        true,
                        Some(apk_path.to_string_lossy().to_string()),
                        Some(dir.to_string_lossy().to_string()),
                        sz,
                    );
                }
            } else if dir_has_real_extracted_files(&dir) {
                let sz = recursive_dir_size(&dir);
                return (
                    true,
                    apk.map(|p| p.to_string_lossy().to_string()),
                    Some(dir.to_string_lossy().to_string()),
                    sz,
                );
            }
        }
    }
    (false, None, None, 0)
}

fn receipt_exists_on_disk(vault_root: &Path, r: &gx_core::vault_db::InstallReceipt) -> bool {
    if r.installed_rel_paths.iter().any(|rel| {
        let p = vault_root.join(rel);
        p.is_file() && !is_staging_or_metadata_file(&p)
    }) {
        return true;
    }
    if let Some(apk) = &r.installer_apk_rel_path {
        if vault_root.join(apk).is_file() {
            return true;
        }
    }
    if let Some(pdir) = &r.port_data_dir {
        if Path::new(pdir).exists() {
            return true;
        }
    }
    false
}

async fn get_or_refresh_drive_catalog(
    state: &GatewayState,
    force_refresh: bool,
) -> Option<gdrive::DriveArchiveCatalog> {
    let oauth = gdrive::load_oauth_state(&state.data_dir);
    if oauth.access_token.is_none() && oauth.refresh_token.is_none() {
        return None;
    }

    if !force_refresh {
        let guard = state.drive_catalog_cache.read().await;
        if let Some(cached) = guard.as_ref() {
            let fresh = cached
                .scanned_at
                .map(|t| (chrono::Utc::now() - t).num_seconds() < 90)
                .unwrap_or(false);
            if fresh {
                return Some(cached.clone());
            }
        }
    }

    let token = gdrive::ensure_access_token(&state.http_client, &state.data_dir)
        .await
        .ok()?;
    let root = gdrive::resolve_canonical_archive_root(
        &state.http_client,
        &token,
        oauth.root_folder_id.as_deref(),
    )
    .await
    .ok()??;

    match gdrive::scan_drive_archive_catalog(&state.http_client, &token, &root).await {
        Ok(mut cat) => {
            if let Some(idx) = state.decrypted_drive_index.read().await.as_ref() {
                vault_index::apply_decrypted_index_to_catalog(&mut cat, idx);
            }
            if let Some(pm) = state.decrypted_ports_manifest.read().await.as_ref() {
                vault_index::apply_decrypted_ports_manifest_to_catalog(&mut cat, pm);
            }
            let mut guard = state.drive_catalog_cache.write().await;
            *guard = Some(cat.clone());
            Some(cat)
        }
        Err(_) => state.drive_catalog_cache.read().await.clone(),
    }
}

/// `GET /api/games` — merges real local vault games (excluding `system/`/`inbox/`/`art/`/`.gx/`),
/// verified native ports from `PORT_REGISTRY`, dynamic Google Drive `ports/`, cached GitHub Release
/// asset info, local downloaded port APKs, AND connected Google Drive archive entries.
/// Enforces strict OS & VR separation, prunes missing local rows, hides firmware/keys/emulators,
/// and applies custom user game renames persisted in `.gx/gx.db`.
async fn api_games(
    State(state): State<GatewayState>,
    Query(q): Query<GamesQuery>,
) -> Json<Value> {
    let (visible_files, receipts, open_conflicts, title_overrides) = {
        let vault = state.vault.lock().unwrap();
        let _ = vault.prune_missing_files();
        (
            vault.list_visible_games().unwrap_or_default(),
            vault.list_install_receipts().unwrap_or_default(),
            list_open_conflicts(&vault).unwrap_or_default(),
            vault.list_game_title_overrides().unwrap_or_default(),
        )
    };

    let live_receipts: Vec<_> = receipts
        .into_iter()
        .filter(|r| receipt_exists_on_disk(&state.vault_root, r))
        .collect();

    let release_cache = github_ports::load_release_cache(&state.data_dir);
    let drive_catalog = get_or_refresh_drive_catalog(&state, q.refresh_drive.unwrap_or(false)).await;

    let requested_os = q.os.as_deref().and_then(TargetOs::from_str_loose);
    let effective_os = requested_os.unwrap_or_else(TargetOs::current_host);
    let vr_filter = q.vr_mode.as_deref().unwrap_or("").trim().to_ascii_lowercase();
    let show_vr = q.include_vr.unwrap_or(false)
        || vr_filter == "quest_vr"
        || requested_os == Some(TargetOs::Quest);

    let mut by_game: BTreeMap<String, CatalogGameDto> = BTreeMap::new();

    // 1. Real indexed games from `.gx/gx.db` (verified on disk, excluding missing/staging/firmware)
    for f in visible_files {
        if f.verify_status == gx_core::vault_db::VaultFileHealth::Missing {
            continue;
        }
        let abs = state.vault_root.join(&f.rel_path);
        if !abs.is_file() || is_staging_or_metadata_file(&abs) {
            continue;
        }
        let raw_gid = f.game_id.clone().unwrap_or_else(|| f.rel_path.clone());
        if vault_index::is_system_or_emulator_entry(&f.rel_path)
            || vault_index::is_system_or_emulator_entry(&raw_gid)
        {
            continue;
        }
        let canon = canonical_game_id(&raw_gid);
        let meta = lookup_game_meta(&canon);
        let disc_id = meta
            .and_then(|m| m.disc_id.map(String::from))
            .or_else(|| if raw_gid != canon { Some(raw_gid.clone()) } else { None });

        let installed = live_receipts.iter().any(|r| {
            canonical_game_id(&r.game_id).eq_ignore_ascii_case(&canon)
        });
        let snap_count = list_snapshots(&state.vault_root, &canon)
            .map(|s| s.len())
            .unwrap_or(0)
            + disc_id
                .as_deref()
                .filter(|d| !d.eq_ignore_ascii_case(&canon))
                .and_then(|d| list_snapshots(&state.vault_root, d).ok())
                .map(|s| s.len())
                .unwrap_or(0);
        let local_mods = collect_local_mods_for_game(&state.vault_root, &canon, disc_id.as_deref());
        let mod_count = local_mods.len();
        let has_open_conflict = open_conflicts.iter().any(|c| {
            canonical_game_id(&c.game_id).eq_ignore_ascii_case(&canon)
        });

        by_game.insert(
            canon.clone(),
            CatalogGameDto {
                id: canon.clone(),
                disc_id,
                title: friendly_game_title(&canon),
                console: meta.map(|m| m.console.to_string()).unwrap_or_else(|| "Vault Game".into()),
                rel_path: Some(f.rel_path),
                size_bytes: f.size_bytes,
                vr_mode: VrMode::FlatPanel,
                has_native_port_os: Vec::new(),
                linked_ports: Vec::new(),
                mods: local_mods,
                has_game_file: true,
                has_port_for_os: false,
                pairing_status: "game_only".to_string(),
                snapshot_count: snap_count,
                mod_count,
                has_open_conflict,
                art_url: format!("/api/art/{canon}"),
                verify_status: f.verify_status.as_str().to_string(),
                blake3_hash: f.blake3_hash,
                installed,
                standalone_vr_port: false,
                drive_game_file_id: None,
                drive_game_filename: None,
                drive_game_size_bytes: None,
                drive_profile_file_id: None,
                drive_profile_filename: None,
            },
        );
    }

    // 2. Real game files dropped directly in `<vault_root>/games/<id>/` on disk
    let games_dir = state.vault_root.join("games");
    if let Ok(rd) = fs::read_dir(&games_dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            let raw_name = entry.file_name().to_string_lossy().to_string();
            if raw_name.starts_with('.') || vault_index::is_system_or_emulator_entry(&raw_name) {
                continue;
            }
            if path.is_file() && is_staging_or_metadata_file(&path) {
                continue;
            }
            if path.is_dir() && !dir_has_real_extracted_files(&path) {
                continue;
            }
            let canon = canonical_game_id(&raw_name);
            if by_game.contains_key(&canon) {
                continue;
            }
            let sz = recursive_dir_size(&path);
            if sz == 0 {
                continue;
            }
            let meta = lookup_game_meta(&canon);
            let disc_id = meta
                .and_then(|m| m.disc_id.map(String::from))
                .or_else(|| if raw_name != canon { Some(raw_name.clone()) } else { None });
            let first_file_rel = if path.is_dir() {
                walkdir::WalkDir::new(&path)
                    .max_depth(2)
                    .into_iter()
                    .filter_map(|e| e.ok())
                    .find(|e| e.file_type().is_file() && !is_staging_or_metadata_file(e.path()))
                    .and_then(|e| {
                        e.path()
                            .strip_prefix(&state.vault_root)
                            .ok()
                            .map(|p| p.to_string_lossy().replace('\\', "/"))
                    })
                    .unwrap_or_else(|| format!("games/{raw_name}/"))
            } else {
                format!("games/{raw_name}")
            };
            let snap_count = list_snapshots(&state.vault_root, &canon).map(|s| s.len()).unwrap_or(0);
            let local_mods = collect_local_mods_for_game(&state.vault_root, &canon, disc_id.as_deref());
            let mod_count = local_mods.len();
            let has_open_conflict = open_conflicts.iter().any(|c| {
                canonical_game_id(&c.game_id).eq_ignore_ascii_case(&canon)
            });
            let installed = live_receipts.iter().any(|r| {
                canonical_game_id(&r.game_id).eq_ignore_ascii_case(&canon)
            });

            by_game.insert(
                canon.clone(),
                CatalogGameDto {
                    id: canon.clone(),
                    disc_id,
                    title: friendly_game_title(&canon),
                    console: meta.map(|m| m.console.to_string()).unwrap_or_else(|| "Vault Game".into()),
                    rel_path: Some(first_file_rel),
                    size_bytes: sz,
                    vr_mode: VrMode::FlatPanel,
                    has_native_port_os: Vec::new(),
                    linked_ports: Vec::new(),
                    mods: local_mods,
                    has_game_file: true,
                    has_port_for_os: false,
                    pairing_status: "game_only".to_string(),
                    snapshot_count: snap_count,
                    mod_count,
                    has_open_conflict,
                    art_url: format!("/api/art/{canon}"),
                    verify_status: "Ok".to_string(),
                    blake3_hash: None,
                    installed,
                    standalone_vr_port: false,
                    drive_game_file_id: None,
                    drive_game_filename: None,
                    drive_game_size_bytes: None,
                    drive_profile_file_id: None,
                    drive_profile_filename: None,
                },
            );
        }
    }

    // Pre-collect EVERY known OS per canonical game across PORT_REGISTRY and Drive ports
    // BEFORE per-OS view filtering so Phone (`os=android`) cleanly hides Quest-VR-only & PC-only titles!
    let mut all_known_port_os: HashMap<String, HashSet<TargetOs>> = HashMap::new();
    for reg in PORT_REGISTRY {
        let canon = canonical_game_id(reg.game_id);
        let entry = all_known_port_os.entry(canon).or_default();
        for os in reg.supported_os_list() {
            entry.insert(os);
        }
    }
    if let Some(cat) = &drive_catalog {
        for dp in &cat.ports {
            if vault_index::is_system_or_emulator_entry(&dp.filename)
                || vault_index::is_system_or_emulator_entry(&dp.port_id)
            {
                continue;
            }
            let canon = canonical_game_id(&dp.game_id);
            all_known_port_os.entry(canon).or_default().insert(dp.target_os);
        }
    }

    // 3. Merge verified native ports from `PORT_REGISTRY` deduplicated by canonical game_id,
    // attaching real local APK/port paths, GitHub Releases download URLs, and Drive port file IDs!
    for reg in PORT_REGISTRY {
        if requested_os == Some(TargetOs::Android) && !show_vr && reg.vr_mode == VrMode::QuestVr {
            continue;
        }
        let canon = canonical_game_id(reg.game_id);
        let meta = lookup_game_meta(&canon);
        let disc_id = meta.and_then(|m| m.disc_id.map(String::from));
        let supported_os: Vec<String> = reg
            .supported_os_list()
            .into_iter()
            .map(|o| o.as_str().to_string())
            .collect();

        let inspect_os = if reg.supports_os(effective_os) {
            effective_os
        } else {
            reg.supported_os_list().into_iter().next().unwrap_or(effective_os)
        };
        let (local_downloaded, local_apk_path, local_port_dir, local_size_bytes) =
            inspect_local_port_files(&state.vault_root, inspect_os, &canon, reg.port_id);

        let cached_rel = release_cache.get(reg.port_id);
        let picked_gh = cached_rel.and_then(|c| github_ports::pick_asset_for_os(c, inspect_os));

        let drive_port = drive_catalog.as_ref().and_then(|cat| {
            cat.ports.iter().find(|dp| {
                (dp.port_id.eq_ignore_ascii_case(reg.port_id)
                    || dp.game_id.eq_ignore_ascii_case(&canon))
                    && dp.target_os == inspect_os
            })
        });

        let can_download = drive_port.is_some() || reg.github_repo.is_some();

        let installed = local_downloaded
            || live_receipts.iter().any(|r| {
                canonical_game_id(&r.game_id).eq_ignore_ascii_case(&canon)
                    || r.port_id.as_deref() == Some(reg.port_id)
            });

        let port_obj = json!({
            "port_id": reg.port_id,
            "display_name": reg.display_name,
            "vr_mode": reg.vr_mode,
            "supported_os": supported_os,
            "android_package": reg.android_package,
            "github_repo": reg.github_repo,
            "downloaded": local_downloaded,
            "local_apk_path": local_apk_path,
            "local_port_dir": local_port_dir,
            "local_size_bytes": local_size_bytes,
            "latest_version": cached_rel.map(|c| c.latest_tag.clone()),
            "download_url": picked_gh.map(|a| a.download_url.clone()).or_else(|| cached_rel.and_then(|c| c.apk_download_url.clone())),
            "download_asset_name": picked_gh.map(|a| a.name.clone()).or_else(|| cached_rel.and_then(|c| c.apk_asset_name.clone())),
            "download_size_bytes": drive_port.map(|d| d.size_bytes).or_else(|| picked_gh.map(|a| a.size_bytes)).or_else(|| cached_rel.and_then(|c| c.apk_size_bytes)).unwrap_or(0),
            "drive_file_id": drive_port.map(|d| d.file_id.clone()),
            "drive_filename": drive_port.map(|d| d.filename.clone()),
            "drive_size_bytes": drive_port.map(|d| d.size_bytes),
            "can_download": can_download,
        });

        let snap_count = list_snapshots(&state.vault_root, &canon).map(|s| s.len()).unwrap_or(0);
        let local_mods = collect_local_mods_for_game(&state.vault_root, &canon, disc_id.as_deref());
        let mod_count = local_mods.len();
        let has_open_conflict = open_conflicts.iter().any(|c| {
            canonical_game_id(&c.game_id).eq_ignore_ascii_case(&canon)
        });

        by_game
            .entry(canon.clone())
            .and_modify(|existing| {
                if reg.vr_mode == VrMode::QuestVr && (show_vr || requested_os.is_none()) {
                    existing.vr_mode = VrMode::QuestVr;
                }
                for o in &supported_os {
                    if !existing.has_native_port_os.iter().any(|x| x == o) {
                        existing.has_native_port_os.push(o.clone());
                    }
                }
                let already = existing
                    .linked_ports
                    .iter()
                    .any(|p| p.get("port_id").and_then(|v| v.as_str()) == Some(reg.port_id));
                if !already {
                    existing.linked_ports.push(port_obj.clone());
                }
                if installed {
                    existing.installed = true;
                }
            })
            .or_insert_with(|| CatalogGameDto {
                id: canon.clone(),
                disc_id,
                title: friendly_game_title(&canon),
                console: meta
                    .map(|m| m.console.to_string())
                    .unwrap_or_else(|| {
                        if reg.vr_mode == VrMode::QuestVr {
                            "Quest VR".into()
                        } else {
                            "Native Port".into()
                        }
                    }),
                rel_path: None,
                size_bytes: 0,
                vr_mode: reg.vr_mode,
                has_native_port_os: supported_os,
                linked_ports: vec![port_obj],
                mods: local_mods,
                has_game_file: false,
                has_port_for_os: false,
                pairing_status: "port_only".to_string(),
                snapshot_count: snap_count,
                mod_count,
                has_open_conflict,
                art_url: format!("/api/art/{canon}"),
                verify_status: "Ok".to_string(),
                blake3_hash: None,
                installed,
                standalone_vr_port: reg.vr_mode == VrMode::QuestVr,
                drive_game_file_id: None,
                drive_game_filename: None,
                drive_game_size_bytes: None,
                drive_profile_file_id: None,
                drive_profile_filename: None,
            });
    }

    // 4. Merge connected Google Drive games, dynamic Drive ports (including all 44 from ports_manifest.7z), mods, and save profiles!
    if let Some(cat) = &drive_catalog {
        // 4a. Attach ANY Drive ports (covering all 44 ports on Drive even if not hardcoded in PORT_REGISTRY)
        for dp in &cat.ports {
            if vault_index::is_system_or_emulator_entry(&dp.filename)
                || vault_index::is_system_or_emulator_entry(&dp.port_id)
            {
                continue;
            }
            let is_vr_port = dp.vr_mode == Some(VrMode::QuestVr)
                || (dp.target_os == TargetOs::Quest
                    && (dp.port_id.contains("vr")
                        || dp.port_id.starts_with("quest-")
                        || dp.port_id.contains("dusklight")));
            if requested_os == Some(TargetOs::Android)
                && !show_vr
                && (is_vr_port || dp.target_os == TargetOs::Quest)
            {
                continue;
            }
            let canon = canonical_game_id(&dp.game_id);
            let meta = lookup_game_meta(&canon);
            let disc_id = meta.and_then(|m| m.disc_id.map(String::from));
            let effective_dp_os = gdrive::parse_legacy_port_filename(&dp.filename)
                .map(|(_, parsed_os)| parsed_os)
                .unwrap_or(dp.target_os);
            let os_str = effective_dp_os.as_str().to_string();
            let (local_downloaded, local_apk_path, local_port_dir, local_size_bytes) =
                inspect_local_port_files(&state.vault_root, effective_dp_os, &canon, &dp.port_id);
            let vr_mode = dp.vr_mode.unwrap_or(if is_vr_port {
                VrMode::QuestVr
            } else {
                VrMode::FlatPanel
            });
            let reg_opt = find_by_port_id(&dp.port_id);
            let display_name = dp
                .display_name
                .clone()
                .or_else(|| reg_opt.map(|r| r.display_name.to_string()))
                .unwrap_or_else(|| friendly_game_title(&dp.port_id));
            let android_pkg = dp
                .android_package
                .clone()
                .or_else(|| reg_opt.and_then(|r| r.android_package.map(String::from)));
            let github_repo = dp
                .github_repo
                .clone()
                .or_else(|| reg_opt.and_then(|r| r.github_repo.map(String::from)));
            let port_obj = json!({
                "port_id": dp.port_id,
                "display_name": display_name,
                "vr_mode": vr_mode,
                "supported_os": vec![os_str.clone()],
                "android_package": android_pkg,
                "github_repo": github_repo,
                "downloaded": local_downloaded,
                "local_apk_path": local_apk_path,
                "local_port_dir": local_port_dir,
                "local_size_bytes": local_size_bytes,
                "latest_version": Value::Null,
                "download_url": Value::Null,
                "download_asset_name": dp.filename,
                "download_size_bytes": dp.size_bytes,
                "drive_file_id": dp.file_id,
                "drive_filename": dp.filename,
                "drive_size_bytes": dp.size_bytes,
                "can_download": true,
            });

            by_game
                .entry(canon.clone())
                .and_modify(|existing| {
                    if !existing.has_native_port_os.iter().any(|x| x == &os_str) {
                        existing.has_native_port_os.push(os_str.clone());
                    }
                    let mut updated_existing = false;
                    for p in &mut existing.linked_ports {
                        let same_port = p.get("port_id").and_then(|v| v.as_str()) == Some(dp.port_id.as_str());
                        let supports_this_os = p
                            .get("supported_os")
                            .and_then(|v| v.as_array())
                            .map(|arr| arr.iter().any(|s| s.as_str() == Some(os_str.as_str())))
                            .unwrap_or(false);
                        if same_port && supports_this_os {
                            if let Some(obj) = p.as_object_mut() {
                                if obj.get("drive_file_id").and_then(|v| v.as_str()).is_none() {
                                    obj.insert("drive_file_id".into(), json!(dp.file_id));
                                    obj.insert("drive_filename".into(), json!(dp.filename));
                                    obj.insert("drive_size_bytes".into(), json!(dp.size_bytes));
                                    obj.insert("download_size_bytes".into(), json!(dp.size_bytes));
                                    obj.insert("can_download".into(), json!(true));
                                }
                            }
                            updated_existing = true;
                            break;
                        }
                    }
                    if !updated_existing {
                        existing.linked_ports.push(port_obj.clone());
                    }
                    if local_downloaded {
                        existing.installed = true;
                    }
                })
                .or_insert_with(|| CatalogGameDto {
                    id: canon.clone(),
                    disc_id,
                    title: friendly_game_title(&canon),
                    console: meta.map(|m| m.console.to_string()).unwrap_or_else(|| {
                        if is_vr_port { "Quest VR".into() } else { "Native Port".into() }
                    }),
                    rel_path: None,
                    size_bytes: 0,
                    vr_mode,
                    has_native_port_os: vec![os_str],
                    linked_ports: vec![port_obj],
                    mods: Vec::new(),
                    has_game_file: false,
                    has_port_for_os: false,
                    pairing_status: "port_only".to_string(),
                    snapshot_count: 0,
                    mod_count: 0,
                    has_open_conflict: false,
                    art_url: format!("/api/art/{canon}"),
                    verify_status: "Ok".to_string(),
                    blake3_hash: None,
                    installed: local_downloaded,
                    standalone_vr_port: is_vr_port,
                    drive_game_file_id: None,
                    drive_game_filename: None,
                    drive_game_size_bytes: None,
                    drive_profile_file_id: None,
                    drive_profile_filename: None,
                });
        }

        // 4b. Drive Games (filtering out firmware/keys/emulators and cleaning display titles)
        for dg in &cat.games {
            if vault_index::is_system_or_emulator_entry(&dg.filename)
                || vault_index::is_system_or_emulator_entry(&dg.game_id)
                || dg
                    .title
                    .as_deref()
                    .map(vault_index::is_system_or_emulator_entry)
                    .unwrap_or(false)
            {
                continue;
            }
            let canon = canonical_game_id(&dg.game_id);
            let meta = lookup_game_meta(&canon);
            let disc_id = meta.and_then(|m| m.disc_id.map(String::from));
            let clean_title = meta
                .map(|m| m.title.to_string())
                .or_else(|| {
                    dg.title
                        .as_deref()
                        .map(vault_index::clean_display_title)
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or_else(|| friendly_game_title(&canon));
            let is_base_role = dg.role == gdrive::DriveEntryRole::Base;
            by_game
                .entry(canon.clone())
                .and_modify(|existing| {
                    if is_base_role {
                        let existing_is_smaller = existing
                            .drive_game_size_bytes
                            .map(|s| dg.size_bytes > s)
                            .unwrap_or(true);
                        if existing.drive_game_file_id.is_none() || existing_is_smaller {
                            existing.drive_game_file_id = Some(dg.file_id.clone());
                            existing.drive_game_filename = Some(dg.filename.clone());
                            existing.drive_game_size_bytes = Some(dg.size_bytes);
                            if existing.size_bytes == 0 || existing_is_smaller {
                                existing.size_bytes = dg.size_bytes;
                            }
                        }
                    }
                    if existing.console == "Vault Game" || existing.console == "Google Drive" {
                        if let Some(c) = &dg.console {
                            existing.console = c.clone();
                        }
                    }
                })
                .or_insert_with(|| CatalogGameDto {
                    id: canon.clone(),
                    disc_id,
                    title: clean_title,
                    console: dg
                        .console
                        .clone()
                        .or_else(|| meta.map(|m| m.console.to_string()))
                        .unwrap_or_else(|| "Google Drive".into()),
                    rel_path: None,
                    size_bytes: dg.size_bytes,
                    vr_mode: VrMode::FlatPanel,
                    has_native_port_os: Vec::new(),
                    linked_ports: Vec::new(),
                    mods: Vec::new(),
                    has_game_file: false,
                    has_port_for_os: false,
                    pairing_status: "game_only".to_string(),
                    snapshot_count: 0,
                    mod_count: 0,
                    has_open_conflict: false,
                    art_url: format!("/api/art/{canon}"),
                    verify_status: "Ok".to_string(),
                    blake3_hash: None,
                    installed: false,
                    standalone_vr_port: false,
                    drive_game_file_id: Some(dg.file_id.clone()),
                    drive_game_filename: Some(dg.filename.clone()),
                    drive_game_size_bytes: Some(dg.size_bytes),
                    drive_profile_file_id: None,
                    drive_profile_filename: None,
                });
        }

        for dm in &cat.mods {
            let canon = canonical_game_id(&dm.game_id);
            if let Some(existing) = by_game.get_mut(&canon) {
                let dup = existing.mods.iter().any(|m| {
                    m.get("filename").and_then(|v| v.as_str()) == Some(dm.filename.as_str())
                });
                if !dup {
                    existing.mods.push(json!({
                        "id": dm.mod_id,
                        "game_id": canon,
                        "title": dm.title,
                        "filename": dm.filename,
                        "category": "Google Drive Mod",
                        "size_bytes": dm.size_bytes,
                        "installed": false,
                        "rel_path": format!("mods/{}/{}", canon, dm.filename),
                        "drive_file_id": dm.file_id,
                    }));
                    existing.mod_count = existing.mods.len();
                }
            }
        }

        for dp in &cat.profiles {
            if dp.target_os == effective_os || requested_os.is_none() {
                let canon = canonical_game_id(&dp.game_id);
                if let Some(existing) = by_game.get_mut(&canon) {
                    if existing.drive_profile_file_id.is_none() {
                        existing.drive_profile_file_id = Some(dp.file_id.clone());
                        existing.drive_profile_filename = Some(dp.filename.clone());
                    }
                }
            }
        }
    }

    // 5. Apply custom user title overrides & finalize `has_port_for_os` + `pairing_status`
    for g in by_game.values_mut() {
        if let Some(custom) = title_overrides.get(&g.id.to_ascii_lowercase()) {
            g.title = custom.clone();
        }
        let has_port = if let Some(os) = requested_os {
            g.has_native_port_os.iter().any(|o| o == os.as_str())
        } else {
            !g.linked_ports.is_empty()
        };
        g.has_port_for_os = has_port;
        let effective_game_size = g.drive_game_size_bytes.filter(|&s| s > 0).unwrap_or(g.size_bytes);
        let is_tiny_switch_port_only = g.console.to_ascii_lowercase().contains("switch")
            && effective_game_size > 0
            && effective_game_size < 100 * 1024 * 1024;
        let has_any_game = (g.has_game_file || g.drive_game_file_id.is_some()) && !is_tiny_switch_port_only;
        g.pairing_status = match (has_any_game, has_port) {
            (true, true) => "ready".to_string(),
            (true, false) => "game_only".to_string(),
            (false, true) => "port_only".to_string(),
            (false, false) => "game_only".to_string(),
        };
    }

    let search_q = q.search.as_deref().unwrap_or("").trim().to_ascii_lowercase();
    let pairing_filter = q.pairing.as_deref().unwrap_or("").trim().to_ascii_lowercase();

    let games: Vec<CatalogGameDto> = by_game
        .into_values()
        .filter(|g| {
            if !search_q.is_empty()
                && !g.title.to_ascii_lowercase().contains(&search_q)
                && !g.id.to_ascii_lowercase().contains(&search_q)
                && !g.disc_id.as_deref().unwrap_or("").to_ascii_lowercase().contains(&search_q)
                && !g.console.to_ascii_lowercase().contains(&search_q)
            {
                return false;
            }
            if !vr_filter.is_empty() && vr_filter != "all" {
                let g_vr = match g.vr_mode {
                    VrMode::QuestVr => "quest_vr",
                    VrMode::PcVr => "pcvr",
                    VrMode::FlatPanel => "flat_panel",
                };
                if g_vr != vr_filter {
                    return false;
                }
            }
            if !pairing_filter.is_empty() && pairing_filter != "all" && g.pairing_status != pairing_filter {
                return false;
            }
            if let Some(os) = requested_os {
                let known_os = all_known_port_os.get(&g.id);
                if os == TargetOs::Android && !show_vr {
                    // Strict Phone OS filtering: hide Quest-VR-only & PC-only titles even if the
                    // game archive exists on Drive (show them only under Quest 3S or Windows/Linux)!
                    if g.vr_mode == VrMode::QuestVr || g.standalone_vr_port {
                        return false;
                    }
                    let has_android_port = g.has_native_port_os.iter().any(|o| o == "android")
                        || known_os.map(|s| s.contains(&TargetOs::Android)).unwrap_or(false);
                    if let Some(os_set) = known_os {
                        if !os_set.is_empty() && !has_android_port {
                            return false;
                        }
                    }
                    if matches!(g.console.as_str(), "PC" | "PC / VR" | "Quest VR") && !has_android_port {
                        return false;
                    }
                    if !g.has_game_file && g.drive_game_file_id.is_none() && !has_android_port {
                        return false;
                    }
                } else if !g.has_game_file && g.drive_game_file_id.is_none() {
                    if os == TargetOs::Quest {
                        if !g.has_native_port_os.iter().any(|o| o == "quest") {
                            return false;
                        }
                    } else if !g.has_native_port_os.iter().any(|o| o == os.as_str()) {
                        return false;
                    }
                }
            }
            true
        })
        .collect();

    Json(json!({
        "ok": true,
        "direct_on_device": true,
        "source": if drive_catalog.is_some() { "local_vault+gdrive" } else { "local_vault" },
        "drive_connected": drive_catalog.is_some(),
        "os": requested_os.map(|o| o.as_str()),
        "include_vr": show_vr,
        "count": games.len(),
        "games": games,
    }))
}

#[derive(Debug, Deserialize)]
struct DownloadPortReq {
    game_id: Option<String>,
    port_id: Option<String>,
    os: Option<TargetOs>,
    /// Optional explicit override: `"github"` or `"gdrive"`.
    prefer_source: Option<String>,
    /// Optional explicit direct URL (e.g. from test harness or custom mirror).
    direct_url: Option<String>,
    filename: Option<String>,
}

/// `POST /api/download/port` — REAL streaming download of a native port APK/build directly from
/// Google Drive (`gx/archive/ports/` or `Archive_01/ports/`) OR GitHub Releases into
/// `<vault_root>/ports/<os>/<game_id>/` with live Lane A `/ws` progress, BLAKE3, `.7z` extraction,
/// and `.apk` install path output!
async fn api_download_port(
    State(state): State<GatewayState>,
    Json(req): Json<DownloadPortReq>,
) -> Json<Value> {
    let target_os = req.os.unwrap_or_else(TargetOs::current_host);

    // Resolve port registry entry
    let reg = req
        .port_id
        .as_deref()
        .and_then(find_by_port_id)
        .or_else(|| {
            req.game_id.as_deref().and_then(|gid| {
                let candidates = find_all_for_game(gid);
                candidates
                    .iter()
                    .copied()
                    .find(|p| p.supports_os(target_os))
                    .or_else(|| candidates.into_iter().next())
            })
        });

    let canon_gid = req
        .game_id
        .as_deref()
        .map(canonical_game_id)
        .or_else(|| reg.map(|r| canonical_game_id(r.game_id)))
        .unwrap_or_default();
    if canon_gid.is_empty() && req.port_id.is_none() {
        return Json(json!({ "ok": false, "error": "Provide game_id or port_id to download" }));
    }
    let port_id = req
        .port_id
        .clone()
        .or_else(|| reg.map(|r| r.port_id.to_string()))
        .unwrap_or_else(|| canon_gid.clone());
    let display_name = reg
        .map(|r| r.display_name.to_string())
        .unwrap_or_else(|| friendly_game_title(&canon_gid));
    let android_pkg = reg.and_then(|r| r.android_package.map(String::from));
    let runtime_passphrase = state.runtime_passphrase.read().await.clone();

    // 1. Explicit direct URL (used by custom mirrors and integration tests)
    if let Some(url) = req.direct_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let raw_name = req
            .filename
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| url.rsplit('/').next())
            .unwrap_or("port.apk");
        let safe_name = downloader::sanitize_filename(raw_name, "port.apk");
        let resolved = match resolve_target_path(
            VaultAssetKind::Port,
            &safe_name,
            Some(&canon_gid),
            Some(target_os),
        ) {
            Ok(r) => r,
            Err(e) => return Json(json!({ "ok": false, "error": e.to_string() })),
        };
        let dest_path = state.vault_root.join(&resolved.rel_path);
        let auto_extract = safe_name.to_ascii_lowercase().ends_with(".7z");
        let (job_id, coalesced) = downloader::enqueue_and_spawn_download(
            state.http_client.clone(),
            state.queue.clone(),
            state.lane_a_lock.clone(),
            state.vault.clone(),
            state.vault_root.clone(),
            state.data_dir.clone(),
            downloader::DownloadSpec {
                coalescing_key: format!("port:{port_id}:{}", target_os.as_str()),
                kind: JobKind::ApkInstall,
                title: format!("{display_name} ({})", target_os.as_str()),
                url: url.to_string(),
                bearer_token: None,
                expected_bytes: 0,
                dest_path: dest_path.clone(),
                extra_volumes: Vec::new(),
                asset_kind: VaultAssetKind::Port,
                game_id: Some(canon_gid),
                port_id: Some(port_id),
                package_name: android_pkg,
                target_os: Some(target_os),
                source_kind: "direct_url".into(),
                auto_extract_7z: auto_extract,
                runtime_passphrase,
            },
        )
        .await;
        return Json(json!({
            "ok": true,
            "job_id": job_id,
            "coalesced": coalesced,
            "source": "direct_url",
            "filename": safe_name,
            "dest_path": dest_path,
        }));
    }

    // 2. Check connected Google Drive archive first (unless user explicitly requested GitHub)
    if req.prefer_source.as_deref() != Some("github") {
        if let Some(cat) = get_or_refresh_drive_catalog(&state, false).await {
            if let Some(dp) = cat.ports.iter().find(|p| {
                (p.port_id.eq_ignore_ascii_case(&port_id)
                    || p.game_id.eq_ignore_ascii_case(&canon_gid))
                    && p.target_os == target_os
            }) {
                if let Ok(token) =
                    gdrive::ensure_access_token(&state.http_client, &state.data_dir).await
                {
                    let safe_name = downloader::sanitize_filename(&dp.filename, "port.7z");
                    let resolved = match resolve_target_path(
                        VaultAssetKind::Port,
                        &safe_name,
                        Some(&canon_gid),
                        Some(target_os),
                    ) {
                        Ok(r) => r,
                        Err(e) => return Json(json!({ "ok": false, "error": e.to_string() })),
                    };
                    let dest_path = state.vault_root.join(&resolved.rel_path);
                    let auto_extract = safe_name.to_ascii_lowercase().ends_with(".7z");
                    let (job_id, coalesced) = downloader::enqueue_and_spawn_download(
                        state.http_client.clone(),
                        state.queue.clone(),
                        state.lane_a_lock.clone(),
                        state.vault.clone(),
                        state.vault_root.clone(),
                        state.data_dir.clone(),
                        downloader::DownloadSpec {
                            coalescing_key: format!("port:{port_id}:{}", target_os.as_str()),
                            kind: JobKind::ApkInstall,
                            title: format!("{display_name} ({})", target_os.as_str()),
                            url: gdrive::drive_media_url(&dp.file_id),
                            bearer_token: Some(token),
                            expected_bytes: dp.size_bytes,
                            dest_path: dest_path.clone(),
                            extra_volumes: Vec::new(),
                            asset_kind: VaultAssetKind::Port,
                            game_id: Some(canon_gid),
                            port_id: Some(port_id),
                            package_name: android_pkg,
                            target_os: Some(target_os),
                            source_kind: "gdrive".into(),
                            auto_extract_7z: auto_extract,
                            runtime_passphrase,
                        },
                    )
                    .await;
                    return Json(json!({
                        "ok": true,
                        "job_id": job_id,
                        "coalesced": coalesced,
                        "source": "gdrive",
                        "filename": safe_name,
                        "size_bytes": dp.size_bytes,
                        "dest_path": dest_path,
                    }));
                }
            }
        }
    }

    // 3. Direct On-Device GitHub Releases download (works with ZERO Google Drive or PC!)
    match github_ports::resolve_port_download_asset(
        &state.http_client,
        &state.data_dir,
        &port_id,
        target_os,
    )
    .await
    {
        Ok((rel_info, asset)) => {
            let safe_name = downloader::sanitize_filename(&asset.name, "port.apk");
            let resolved = match resolve_target_path(
                VaultAssetKind::Port,
                &safe_name,
                Some(&canon_gid),
                Some(target_os),
            ) {
                Ok(r) => r,
                Err(e) => return Json(json!({ "ok": false, "error": e.to_string() })),
            };
            let dest_path = state.vault_root.join(&resolved.rel_path);
            let auto_extract = safe_name.to_ascii_lowercase().ends_with(".7z");
            let (job_id, coalesced) = downloader::enqueue_and_spawn_download(
                state.http_client.clone(),
                state.queue.clone(),
                state.lane_a_lock.clone(),
                state.vault.clone(),
                state.vault_root.clone(),
                state.data_dir.clone(),
                downloader::DownloadSpec {
                    coalescing_key: format!("port:{port_id}:{}", target_os.as_str()),
                    kind: JobKind::ApkInstall,
                    title: format!("{display_name} {} ({})", rel_info.latest_tag, target_os.as_str()),
                    url: asset.download_url.clone(),
                    bearer_token: None,
                    expected_bytes: asset.size_bytes,
                    dest_path: dest_path.clone(),
                    extra_volumes: Vec::new(),
                    asset_kind: VaultAssetKind::Port,
                    game_id: Some(canon_gid),
                    port_id: Some(port_id),
                    package_name: android_pkg,
                    target_os: Some(target_os),
                    source_kind: "github_release".into(),
                    auto_extract_7z: auto_extract,
                    runtime_passphrase,
                },
            )
            .await;
            Json(json!({
                "ok": true,
                "job_id": job_id,
                "coalesced": coalesced,
                "source": "github_release",
                "version": rel_info.latest_tag,
                "filename": safe_name,
                "size_bytes": asset.size_bytes,
                "dest_path": dest_path,
            }))
        }
        Err(err) => Json(json!({ "ok": false, "error": err })),
    }
}

#[derive(Debug, Deserialize)]
struct DownloadGameReq {
    game_id: String,
    drive_file_id: Option<String>,
    filename: Option<String>,
    size_bytes: Option<u64>,
    os: Option<TargetOs>,
}

/// `POST /api/download/game` — streams a real game file (including multi-volume encrypted
/// `pkg_XXX.7z.001+` split packs unlocked via `index.7z`) directly from Google Drive into
/// `<vault_root>/games/<canon_id>/` with live Lane A progress, BLAKE3 verification, and
/// zero-copy in-RAM-passphrase decryption/extraction.
async fn api_download_game(
    State(state): State<GatewayState>,
    Json(req): Json<DownloadGameReq>,
) -> Json<Value> {
    let canon = canonical_game_id(&req.game_id);
    let token = match gdrive::ensure_access_token(&state.http_client, &state.data_dir).await {
        Ok(t) => t,
        Err(_) => {
            return Json(json!({
                "ok": false,
                "error": "Google Drive is not connected yet. Open Settings -> Sign in with Google Drive to download games from your Drive archive."
            }));
        }
    };

    let cat_opt = get_or_refresh_drive_catalog(&state, false).await;
    let matched_entry = cat_opt.as_ref().and_then(|cat| {
        if let Some(explicit_fid) = req.drive_file_id.as_deref().filter(|s| !s.trim().is_empty()) {
            return cat.games.iter().find(|g| g.file_id == explicit_fid);
        }
        // Prefer `Base` role entries when downloading a base game by game_id, picking
        // the largest base file so an update/DLC/mod archive never replaces it.
        // For merged Switch base+update dumps where zero `Base` entries exist for the game,
        // fall back explicitly to the largest `Update`-tagged entry.
        cat.games
            .iter()
            .filter(|g| g.game_id.eq_ignore_ascii_case(&canon) && g.role == gdrive::DriveEntryRole::Base)
            .max_by_key(|g| g.size_bytes)
            .or_else(|| {
                cat.games
                    .iter()
                    .filter(|g| g.game_id.eq_ignore_ascii_case(&canon) && g.role == gdrive::DriveEntryRole::Update)
                    .max_by_key(|g| g.size_bytes)
            })
    });

    let (file_id, filename, primary_size, extra_vols_raw) = if let Some(found) = matched_entry {
        let first_sz = found
            .volumes
            .first()
            .map(|v| v.size_bytes)
            .unwrap_or(found.size_bytes);
        let extras = if found.volumes.len() > 1 {
            found.volumes[1..].to_vec()
        } else {
            Vec::new()
        };
        (found.file_id.clone(), found.filename.clone(), first_sz, extras)
    } else if let Some(fid) = req.drive_file_id.filter(|s| !s.trim().is_empty()) {
        (
            fid,
            req.filename.unwrap_or_else(|| format!("{canon}.rvz")),
            req.size_bytes.unwrap_or(0),
            Vec::new(),
        )
    } else {
        let unlocked = state.runtime_passphrase.read().await.is_some();
        let hint = if !unlocked {
            "Unlock your Vault Passphrase in Settings to decrypt index.7z and map your Archive_01 packages first."
        } else {
            "Browse Files -> Google Drive to pick an archive directly."
        };
        return Json(json!({
            "ok": false,
            "error": format!("No game file for '{}' matched in your Google Drive archive yet. {hint}", friendly_game_title(&canon))
        }));
    };

    let safe_name = downloader::sanitize_filename(&filename, "game.bin");
    let resolved = match resolve_target_path(VaultAssetKind::Game, &safe_name, Some(&canon), req.os) {
        Ok(r) => r,
        Err(e) => return Json(json!({ "ok": false, "error": e.to_string() })),
    };
    let dest_path = state.vault_root.join(&resolved.rel_path);
    let dest_dir = dest_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| state.vault_root.join("games").join(&canon));

    let extra_volumes: Vec<downloader::DownloadVolumeSpec> = extra_vols_raw
        .iter()
        .map(|v| {
            let vname = downloader::sanitize_filename(&v.filename, "vol.7z");
            downloader::DownloadVolumeSpec {
                url: gdrive::drive_media_url(&v.file_id),
                dest_path: dest_dir.join(vname),
                expected_bytes: v.size_bytes,
            }
        })
        .collect();
    let total_size_bytes = primary_size
        .saturating_add(extra_volumes.iter().map(|v| v.expected_bytes).sum());

    let lower_name = safe_name.to_ascii_lowercase();
    let is_7z_pack = lower_name.ends_with(".7z") || lower_name.ends_with(".7z.001");
    let runtime_passphrase = state.runtime_passphrase.read().await.clone();

    let (job_id, coalesced) = downloader::enqueue_and_spawn_download(
        state.http_client.clone(),
        state.queue.clone(),
        state.lane_a_lock.clone(),
        state.vault.clone(),
        state.vault_root.clone(),
        state.data_dir.clone(),
        downloader::DownloadSpec {
            coalescing_key: format!("game:{canon}:{safe_name}"),
            kind: JobKind::Download,
            title: if extra_volumes.is_empty() {
                format!("{} ({safe_name})", friendly_game_title(&canon))
            } else {
                format!(
                    "{} ({} parts)",
                    friendly_game_title(&canon),
                    1 + extra_volumes.len()
                )
            },
            url: gdrive::drive_media_url(&file_id),
            bearer_token: Some(token),
            expected_bytes: primary_size,
            dest_path: dest_path.clone(),
            extra_volumes,
            asset_kind: VaultAssetKind::Game,
            game_id: Some(canon),
            port_id: None,
            package_name: None,
            target_os: req.os,
            source_kind: "gdrive".into(),
            auto_extract_7z: is_7z_pack,
            runtime_passphrase,
        },
    )
    .await;

    Json(json!({
        "ok": true,
        "job_id": job_id,
        "coalesced": coalesced,
        "source": "gdrive",
        "filename": safe_name,
        "size_bytes": total_size_bytes,
        "dest_path": dest_path,
    }))
}

#[derive(Debug, Deserialize)]
struct DownloadModReq {
    game_id: String,
    mod_id: Option<String>,
    drive_file_id: Option<String>,
    filename: Option<String>,
    size_bytes: Option<u64>,
    #[serde(default = "default_true")]
    auto_extract: bool,
}

/// `POST /api/download/mod` — streams a real mod/texture pack from Google Drive into `<vault_root>/mods/<game_id>/`.
async fn api_download_mod(
    State(state): State<GatewayState>,
    Json(req): Json<DownloadModReq>,
) -> Json<Value> {
    let canon = canonical_game_id(&req.game_id);
    let token = match gdrive::ensure_access_token(&state.http_client, &state.data_dir).await {
        Ok(t) => t,
        Err(_) => {
            return Json(json!({
                "ok": false,
                "error": "Connect Google Drive in Settings to download mods from your Drive archive."
            }));
        }
    };

    let (file_id, filename, size_bytes, title) = if let Some(fid) = req.drive_file_id.filter(|s| !s.trim().is_empty()) {
        let fname = req.filename.unwrap_or_else(|| "mod.7z".to_string());
        (fid, fname.clone(), req.size_bytes.unwrap_or(0), fname)
    } else {
        let Some(cat) = get_or_refresh_drive_catalog(&state, false).await else {
            return Json(json!({ "ok": false, "error": "Could not load Google Drive catalog." }));
        };
        let found = cat.mods.iter().find(|m| {
            m.game_id.eq_ignore_ascii_case(&canon)
                && req
                    .mod_id
                    .as_deref()
                    .map(|mid| m.mod_id.eq_ignore_ascii_case(mid) || m.filename.eq_ignore_ascii_case(mid))
                    .unwrap_or(true)
        });
        let Some(m) = found else {
            return Json(json!({ "ok": false, "error": "Mod not found in Google Drive archive." }));
        };
        (m.file_id.clone(), m.filename.clone(), m.size_bytes, m.title.clone())
    };

    let safe_name = downloader::sanitize_filename(&filename, "mod.7z");
    let resolved = match resolve_target_path(VaultAssetKind::Mod, &safe_name, Some(&canon), None) {
        Ok(r) => r,
        Err(e) => return Json(json!({ "ok": false, "error": e.to_string() })),
    };
    let dest_path = state.vault_root.join(&resolved.rel_path);
    let runtime_passphrase = state.runtime_passphrase.read().await.clone();

    let (job_id, coalesced) = downloader::enqueue_and_spawn_download(
        state.http_client.clone(),
        state.queue.clone(),
        state.lane_a_lock.clone(),
        state.vault.clone(),
        state.vault_root.clone(),
        state.data_dir.clone(),
        downloader::DownloadSpec {
            coalescing_key: format!("mod:{canon}:{safe_name}"),
            kind: JobKind::ModInstall,
            title: format!("Mod: {title}"),
            url: gdrive::drive_media_url(&file_id),
            bearer_token: Some(token),
            expected_bytes: size_bytes,
            dest_path: dest_path.clone(),
            extra_volumes: Vec::new(),
            asset_kind: VaultAssetKind::Mod,
            game_id: Some(canon),
            port_id: None,
            package_name: None,
            target_os: None,
            source_kind: "gdrive".into(),
            auto_extract_7z: req.auto_extract && safe_name.to_ascii_lowercase().ends_with(".7z"),
            runtime_passphrase,
        },
    )
    .await;

    Json(json!({
        "ok": true,
        "job_id": job_id,
        "coalesced": coalesced,
        "filename": safe_name,
        "size_bytes": size_bytes,
        "dest_path": dest_path,
    }))
}

#[derive(Debug, Deserialize)]
struct DownloadProfileReq {
    game_id: String,
    os: Option<TargetOs>,
    drive_file_id: Option<String>,
    filename: Option<String>,
}

/// `POST /api/download/profile` — streams a real save/.o2r profile from Google Drive into `<vault_root>/saves/<game_id>/<os>/`.
async fn api_download_profile(
    State(state): State<GatewayState>,
    Json(req): Json<DownloadProfileReq>,
) -> Json<Value> {
    let canon = canonical_game_id(&req.game_id);
    let os = req.os.unwrap_or_else(TargetOs::current_host);
    let token = match gdrive::ensure_access_token(&state.http_client, &state.data_dir).await {
        Ok(t) => t,
        Err(_) => {
            return Json(json!({
                "ok": false,
                "error": "Connect Google Drive in Settings to pull cloud save profiles."
            }));
        }
    };

    let (file_id, filename, size_bytes) = if let Some(fid) = req.drive_file_id.filter(|s| !s.trim().is_empty()) {
        (fid, req.filename.unwrap_or_else(|| format!("prof_{canon}_{}.7z", os.as_str())), 0)
    } else {
        let Some(cat) = get_or_refresh_drive_catalog(&state, false).await else {
            return Json(json!({ "ok": false, "error": "Could not load Google Drive catalog." }));
        };
        let found = cat
            .profiles
            .iter()
            .find(|p| p.game_id.eq_ignore_ascii_case(&canon) && p.target_os == os)
            .or_else(|| cat.profiles.iter().find(|p| p.game_id.eq_ignore_ascii_case(&canon)));
        let Some(p) = found else {
            return Json(json!({ "ok": false, "error": "No cloud save profile found on Google Drive for this game." }));
        };
        (p.file_id.clone(), p.filename.clone(), p.size_bytes)
    };

    let safe_name = downloader::sanitize_filename(&filename, "profile.7z");
    let dest_path = state
        .vault_root
        .join("saves")
        .join(&canon)
        .join(os.as_str())
        .join(&safe_name);
    let runtime_passphrase = state.runtime_passphrase.read().await.clone();

    let (job_id, coalesced) = downloader::enqueue_and_spawn_download(
        state.http_client.clone(),
        state.queue.clone(),
        state.lane_a_lock.clone(),
        state.vault.clone(),
        state.vault_root.clone(),
        state.data_dir.clone(),
        downloader::DownloadSpec {
            coalescing_key: format!("profile:{canon}:{}", os.as_str()),
            kind: JobKind::SaveSync,
            title: format!("Saves & .o2r: {}", friendly_game_title(&canon)),
            url: gdrive::drive_media_url(&file_id),
            bearer_token: Some(token),
            expected_bytes: size_bytes,
            dest_path: dest_path.clone(),
            extra_volumes: Vec::new(),
            asset_kind: VaultAssetKind::Save,
            game_id: Some(canon),
            port_id: None,
            package_name: None,
            target_os: Some(os),
            source_kind: "gdrive".into(),
            auto_extract_7z: safe_name.to_ascii_lowercase().ends_with(".7z"),
            runtime_passphrase,
        },
    )
    .await;

    Json(json!({
        "ok": true,
        "job_id": job_id,
        "coalesced": coalesced,
        "filename": safe_name,
        "size_bytes": size_bytes,
        "dest_path": dest_path,
    }))
}

#[derive(Debug, Deserialize)]
struct RenameGameReq {
    title: String,
}

/// `POST /api/games/{game_id}/rename` — persists a custom display title for `game_id` in `.gx/gx.db`,
/// clears stale cached artwork, and attempts a fresh metadata-driven cover art lookup.
async fn api_games_rename(
    State(state): State<GatewayState>,
    AxPath(game_id): AxPath<String>,
    Json(req): Json<RenameGameReq>,
) -> Json<Value> {
    let canon = canonical_game_id(&game_id);
    let new_title = req.title.trim().to_string();
    if new_title.is_empty() {
        return Json(json!({ "ok": false, "error": "Enter a game name first." }));
    }
    {
        let vault = state.vault.lock().unwrap();
        if let Err(e) = vault.set_game_title_override(&canon, &new_title) {
            return Json(json!({ "ok": false, "error": e.to_string() }));
        }
    }
    artwork::clear_local_art(&state.vault_root, &canon);
    let hints = build_artwork_hints(&state, &canon).await;
    let art_refreshed = artwork::resolve_game_artwork_with_hints(
        &state.http_client,
        &state.data_dir,
        &state.vault_root,
        &canon,
        true,
        Some(&hints),
    )
    .await
    .is_some();

    Json(json!({
        "ok": true,
        "game_id": canon,
        "title": new_title,
        "art_refreshed": art_refreshed,
    }))
}

async fn build_artwork_hints(state: &GatewayState, raw_game_id: &str) -> artwork::ArtworkHints {
    let canon = canonical_game_id(raw_game_id);
    let mut hints = artwork::ArtworkHints {
        display_title: None,
        console: None,
        raw_filename: None,
        local_game_dir: Some(state.vault_root.join("games").join(&canon)),
    };

    if let Ok(vault) = state.vault.lock() {
        if let Ok(Some(custom)) = vault.get_game_title_override(&canon) {
            hints.display_title = Some(custom);
        }
    }

    if let Some(idx) = state.decrypted_drive_index.read().await.as_ref() {
        if let Some(rec) = idx
            .records
            .iter()
            .find(|r| canonical_game_id(&r.game_id).eq_ignore_ascii_case(&canon))
        {
            if hints.display_title.is_none() {
                hints.display_title = Some(rec.title.clone());
            }
            if hints.console.is_none() {
                hints.console = rec.console.clone();
            }
            if hints.raw_filename.is_none() {
                hints.raw_filename = rec.raw_filenames.first().cloned();
            }
        }
    }

    if let Some(cat) = state.drive_catalog_cache.read().await.as_ref() {
        if let Some(dg) = cat
            .games
            .iter()
            .find(|g| canonical_game_id(&g.game_id).eq_ignore_ascii_case(&canon))
        {
            if hints.display_title.is_none() {
                hints.display_title = dg.title.clone();
            }
            if hints.console.is_none() {
                hints.console = dg.console.clone();
            }
            if hints.raw_filename.is_none() {
                hints.raw_filename = Some(dg.filename.clone());
            }
        }
    }

    hints
}

#[derive(Debug, Deserialize)]
struct ArtQuery {
    #[serde(default)]
    refresh: bool,
}

/// `GET /api/art/{game_id}` — 3-Tier Dynamic Cover Artwork:
/// Tier 1 Local Cache -> Tier 1.5 Local Game Folder -> Tier 2 Drive `gx/archive/art/` -> Tier 3 Metadata Online Fetch.
async fn api_art_get(
    State(state): State<GatewayState>,
    AxPath(game_id): AxPath<String>,
    Query(q): Query<ArtQuery>,
) -> Response {
    let hints = build_artwork_hints(&state, &game_id).await;
    match artwork::resolve_game_artwork_with_hints(
        &state.http_client,
        &state.data_dir,
        &state.vault_root,
        &game_id,
        q.refresh,
        Some(&hints),
    )
    .await
    {
        Some(art) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, art.content_type),
                (header::CACHE_CONTROL, "public, max-age=86400"),
                (header::HeaderName::from_static("x-gx-art-source"), art.source),
            ],
            art.bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `POST /api/art/{game_id}/refresh` — clears local cache and re-fetches cover art from online/Drive.
async fn api_art_refresh(
    State(state): State<GatewayState>,
    AxPath(game_id): AxPath<String>,
) -> Json<Value> {
    artwork::clear_local_art(&state.vault_root, &game_id);
    let hints = build_artwork_hints(&state, &game_id).await;
    match artwork::resolve_game_artwork_with_hints(
        &state.http_client,
        &state.data_dir,
        &state.vault_root,
        &game_id,
        true,
        Some(&hints),
    )
    .await
    {
        Some(art) => Json(json!({
            "ok": true,
            "game_id": canonical_game_id(&game_id),
            "source": art.source,
            "content_type": art.content_type,
            "bytes": art.bytes.len(),
        })),
        None => Json(json!({
            "ok": false,
            "error": "No cover art found online or in Drive archive — use Pick Image to choose custom art.",
        })),
    }
}

/// `POST /api/art/{game_id}/upload` — saves user-picked custom cover art locally & uploads to Drive `gx/archive/art/`.
async fn api_art_upload(
    State(state): State<GatewayState>,
    AxPath(game_id): AxPath<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Json<Value> {
    if body.len() < 512 || body.len() > 8 * 1024 * 1024 {
        return Json(json!({ "ok": false, "error": "Image must be between 512 B and 8 MB" }));
    }
    let ct_hint = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok());
    let Some((ext, mime)) = artwork::sniff_image_format(&body, ct_hint) else {
        return Json(json!({ "ok": false, "error": "Unsupported image format (use WebP, PNG, or JPEG)" }));
    };
    let stem = artwork::safe_art_stem(&game_id);
    if stem.is_empty() {
        return Json(json!({ "ok": false, "error": "Invalid game_id" }));
    }
    if let Err(e) = artwork::save_local_art(&state.vault_root, &stem, ext, &body) {
        return Json(json!({ "ok": false, "error": e.to_string() }));
    }
    let uploaded_to_drive = artwork::try_upload_art_to_drive(
        &state.http_client,
        &state.data_dir,
        &stem,
        ext,
        body.to_vec(),
    )
    .await
    .unwrap_or(false);
    Json(json!({
        "ok": true,
        "game_id": stem,
        "content_type": mime,
        "uploaded_to_drive": uploaded_to_drive,
    }))
}

async fn api_installed(State(state): State<GatewayState>) -> Json<Value> {
    let receipts = {
        let vault = state.vault.lock().unwrap();
        vault.list_install_receipts().unwrap_or_default()
    };
    Json(json!({
        "ok": true,
        "count": receipts.len(),
        "installed": receipts,
    }))
}

#[derive(Debug, Deserialize)]
struct UninstallReq {
    id: String,
    port_id: Option<String>,
    os: Option<TargetOs>,
    #[serde(default = "default_true")]
    backup_saves: bool,
}

fn default_true() -> bool {
    true
}

async fn api_uninstall(
    State(state): State<GatewayState>,
    Json(req): Json<UninstallReq>,
) -> Json<Value> {
    let os = req.os.unwrap_or_else(TargetOs::current_host);
    let vault = state.vault.lock().unwrap();
    match delete_all_traces(
        &vault,
        &req.id,
        req.port_id.as_deref(),
        os,
        req.backup_saves,
        &state.device_name,
        state.storage_root_override.as_deref(),
    ) {
        Ok(rep) => Json(json!({
            "ok": true,
            "deleted_count": rep.deleted_count,
            "freed_bytes": rep.freed_bytes,
            "backed_up_saves": rep.backed_up_saves,
            "backed_up_assets": rep.backed_up_assets,
            "package_name_to_uninstall": rep.package_name_to_uninstall,
            "removed_paths": rep.removed_paths,
        })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

async fn api_ports_summary() -> Json<Value> {
    let ports: Vec<Value> = PORT_REGISTRY
        .iter()
        .map(|p| {
            let supported_os: Vec<&'static str> = p
                .supported_os_list()
                .into_iter()
                .map(|o| o.as_str())
                .collect();
            json!({
                "port_id": p.port_id,
                "game_id": p.game_id,
                "display_name": p.display_name,
                "supported_os": supported_os,
                "vr_mode": p.vr_mode,
            })
        })
        .collect();
    Json(json!({
        "ok": true,
        "count": ports.len(),
        "ports": ports,
    }))
}

async fn api_ports_list(State(state): State<GatewayState>) -> Json<Value> {
    let cache = github_ports::load_release_cache(&state.data_dir);
    let ports: Vec<Value> = PORT_REGISTRY
        .iter()
        .map(|p| {
            let cached = cache.get(p.port_id);
            json!({
                "port_id": p.port_id,
                "game_id": p.game_id,
                "display_name": p.display_name,
                "vr_mode": p.vr_mode,
                "android_package": p.android_package,
                "android_folders": p.android_folders,
                "github_repo": p.github_repo,
                "latest_release": cached,
            })
        })
        .collect();
    Json(json!({
        "ok": true,
        "direct_on_device": true,
        "count": ports.len(),
        "ports": ports,
    }))
}

async fn api_ports_registry() -> Json<Value> {
    Json(json!({
        "ok": true,
        "count": PORT_REGISTRY.len(),
        "registry": PORT_REGISTRY,
    }))
}

#[derive(Debug, Default, Deserialize)]
struct CheckPortsReq {
    port_id: Option<String>,
}

async fn api_ports_check(
    State(state): State<GatewayState>,
    body: Option<Json<CheckPortsReq>>,
) -> Json<Value> {
    let filter = body.and_then(|b| b.0.port_id);
    let updates = github_ports::check_port_updates_on_device(
        &state.http_client,
        &state.data_dir,
        filter.as_deref(),
    )
    .await;
    Json(json!({
        "ok": true,
        "direct_on_device": true,
        "checked_count": updates.len(),
        "releases": updates,
    }))
}

#[derive(Debug, Deserialize)]
struct OverrideFolderReq {
    port_or_game_id: String,
    custom_data_dir: String,
}

async fn api_ports_override_folder(
    State(state): State<GatewayState>,
    Json(req): Json<OverrideFolderReq>,
) -> Json<Value> {
    let vault = state.vault.lock().unwrap();
    match vault.set_port_folder_override(&req.port_or_game_id, &req.custom_data_dir) {
        Ok(()) => Json(json!({
            "ok": true,
            "port_or_game_id": req.port_or_game_id,
            "custom_data_dir": req.custom_data_dir,
        })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[derive(Debug, Deserialize)]
struct ProfilesQuery {
    art_key: Option<String>,
    os: Option<String>,
}

async fn api_profiles_list(
    State(state): State<GatewayState>,
    Query(q): Query<ProfilesQuery>,
) -> Json<Value> {
    let saves_root = state.vault_root.join("saves");
    if let Some(game_id) = q.art_key {
        let mut by_os = serde_json::Map::new();
        for os in ["android", "quest", "windows", "linux"] {
            let slot = saves_root.join(&game_id).join(os);
            if slot.is_dir() {
                let mut assets = Vec::new();
                let mut saves = Vec::new();
                for entry in walkdir::WalkDir::new(&slot).into_iter().filter_map(|e| e.ok()) {
                    if !entry.file_type().is_file() {
                        continue;
                    }
                    let rel = entry
                        .path()
                        .strip_prefix(&slot)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    let ext = entry
                        .path()
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if matches!(ext.as_str(), "o2r" | "otr" | "pk3" | "pk4" | "wad" | "pak") {
                        assets.push(rel);
                    } else {
                        saves.push(rel);
                    }
                }
                by_os.insert(
                    os.to_string(),
                    json!({
                        "os": os,
                        "assets": assets,
                        "saves": saves,
                        "total_bytes": recursive_dir_size(&slot),
                        "encrypted": false,
                    }),
                );
            }
        }
        let chosen = q.os.as_deref().unwrap_or("android");
        let active = by_os.get(chosen).cloned();
        return Json(json!({
            "ok": true,
            "art_key": game_id,
            "profile": active,
            "by_os": by_os,
        }));
    }

    let mut profiles = Vec::new();
    if let Ok(rd) = fs::read_dir(&saves_root) {
        for entry in rd.flatten() {
            if entry.path().is_dir() {
                let gid = entry.file_name().to_string_lossy().to_string();
                profiles.push(json!({
                    "game_id": gid,
                    "size_bytes": recursive_dir_size(&entry.path()),
                    "snapshots": list_snapshots(&state.vault_root, &gid).unwrap_or_default().len(),
                }));
            }
        }
    }
    Json(json!({ "ok": true, "profiles": profiles }))
}

#[derive(Debug, Deserialize)]
struct BackupProfileReq {
    art_key: Option<String>,
    game_id: Option<String>,
    port_id: Option<String>,
    os: Option<TargetOs>,
}

async fn api_profiles_backup(
    State(state): State<GatewayState>,
    Json(req): Json<BackupProfileReq>,
) -> Json<Value> {
    let gid = req.game_id.or(req.art_key).unwrap_or_default();
    if gid.is_empty() {
        return Json(json!({ "ok": false, "error": "missing game_id or art_key" }));
    }
    let os = req.os.unwrap_or_else(TargetOs::current_host);
    let backup_res = {
        let vault = state.vault.lock().unwrap();
        backup_port_saves_and_assets_on_device(
            &vault,
            &gid,
            req.port_id.as_deref(),
            os,
            &state.device_name,
            state.storage_root_override.as_deref(),
        )
    };
    match backup_res {
        Ok(rep) => {
            let local_slot_dir = state.vault_root.join(&rep.vault_slot_rel_dir);
            let synced_to_drive = gdrive::upload_save_bundle_to_canonical_drive(
                &state.http_client,
                &state.data_dir,
                &rep.game_id,
                rep.os,
                &local_slot_dir,
            )
            .await
            .unwrap_or(false);
            Json(json!({
                "ok": true,
                "game_id": rep.game_id,
                "os": rep.os.as_str(),
                "detected_data_dir": rep.detected_data_dir,
                "scanned_paths": rep.scanned_paths,
                "vault_slot_rel_dir": rep.vault_slot_rel_dir,
                "assets_backed_up": rep.assets_backed_up,
                "saves_backed_up": rep.saves_backed_up,
                "total_bytes": rep.total_bytes,
                "bundle_blake3": rep.bundle_blake3,
                "synced_to_drive": synced_to_drive,
            }))
        }
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[derive(Debug, Deserialize)]
struct ActivateProfileReq {
    art_key: Option<String>,
    game_id: Option<String>,
    port_id: Option<String>,
    source_os: Option<TargetOs>,
    #[serde(default = "default_true")]
    include_assets: bool,
    #[serde(default = "default_true")]
    include_saves: bool,
    #[serde(default)]
    skip_if_empty: bool,
}

async fn api_profiles_activate(
    State(state): State<GatewayState>,
    Json(req): Json<ActivateProfileReq>,
) -> Json<Value> {
    let gid = req.game_id.or(req.art_key).unwrap_or_default();
    if gid.is_empty() {
        return Json(json!({ "ok": false, "error": "missing game_id or art_key" }));
    }
    let source_os = req.source_os.unwrap_or_else(TargetOs::current_host);
    let vault = state.vault.lock().unwrap();
    match activate_profile_to_device(
        &vault,
        &gid,
        req.port_id.as_deref(),
        source_os,
        req.include_assets,
        req.include_saves,
        &state.device_name,
        state.storage_root_override.as_deref(),
    ) {
        Ok(rep) => Json(json!({
            "ok": true,
            "skipped": false,
            "restored_to": rep.target_dir,
            "restored_assets": rep.restored_assets,
            "restored_saves": rep.restored_saves,
            "total_bytes": rep.total_bytes,
            "safety_snapshot": rep.safety_snapshot,
        })),
        Err(gx_core::save_sync::SaveSyncError::ProfileSlotEmpty { .. }) => {
            if req.skip_if_empty {
                Json(json!({
                    "ok": true,
                    "skipped": true,
                    "restored_assets": 0,
                    "restored_saves": 0,
                    "total_bytes": 0,
                }))
            } else {
                Json(json!({
                    "ok": false,
                    "error": format!(
                        "No saved backup found yet for this device ({}). Play once and tap Back Up Saves first.",
                        source_os.as_str()
                    )
                }))
            }
        }
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[derive(Debug, Deserialize)]
struct ScanQuery {
    port_id: Option<String>,
    os: Option<TargetOs>,
}

async fn api_saves_scan(
    State(state): State<GatewayState>,
    AxPath(game_id): AxPath<String>,
    Query(q): Query<ScanQuery>,
) -> Json<Value> {
    let os = q.os.unwrap_or_else(TargetOs::current_host);
    let vault = state.vault.lock().unwrap();
    let rep = scan_port_data_folders(
        &vault,
        &game_id,
        q.port_id.as_deref(),
        os,
        state.storage_root_override.as_deref(),
    );
    Json(json!({ "ok": true, "scan": rep }))
}

async fn api_saves_snapshots(
    State(state): State<GatewayState>,
    AxPath(game_id): AxPath<String>,
) -> Json<Value> {
    match list_snapshots(&state.vault_root, &game_id) {
        Ok(snaps) => Json(json!({ "ok": true, "game_id": game_id, "snapshots": snaps })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[derive(Debug, Deserialize)]
struct RestoreSnapReq {
    snapshot_id: String,
    target_dir: Option<String>,
}

fn normalize_path_for_safety(path: &Path) -> PathBuf {
    use std::path::Component;

    // On Android/Quest, normalize `/sdcard` and `/storage/self/primary` symlink prefixes
    // to `/storage/emulated/0` consistently for both target paths and approved roots.
    let mut candidate = path.to_path_buf();
    #[cfg(target_os = "android")]
    {
        let raw = candidate.to_string_lossy().into_owned();
        if raw == "/sdcard" || raw == "/storage/self/primary" {
            candidate = PathBuf::from("/storage/emulated/0");
        } else if let Some(rest) = raw.strip_prefix("/sdcard/") {
            candidate = PathBuf::from("/storage/emulated/0").join(rest);
        } else if let Some(rest) = raw.strip_prefix("/storage/self/primary/") {
            candidate = PathBuf::from("/storage/emulated/0").join(rest);
        }
    }

    // Walk up to the nearest existing ancestor so missing destination save folders never
    // fail with NotFound during canonicalization. Inspect `Component`s directly so `..`
    // (`Component::ParentDir`) in a non-existent tail is never silently dropped.
    let mut existing = candidate;
    let mut owned_tail: Vec<std::ffi::OsString> = Vec::new();
    let mut owned_tail_is_parent: Vec<bool> = Vec::new();
    while !existing.exists() {
        let Some(last) = existing.components().next_back() else {
            break;
        };
        match last {
            Component::CurDir => {}
            Component::ParentDir => {
                owned_tail.push(std::ffi::OsString::from(".."));
                owned_tail_is_parent.push(true);
            }
            Component::Normal(name) => {
                owned_tail.push(name.to_os_string());
                owned_tail_is_parent.push(false);
            }
            Component::RootDir | Component::Prefix(_) => break,
        }
        if !existing.pop() {
            break;
        }
    }

    let mut base = if existing.exists() {
        fs::canonicalize(&existing).unwrap_or(existing)
    } else {
        existing
    };
    for (part, is_parent) in owned_tail
        .into_iter()
        .zip(owned_tail_is_parent.into_iter())
        .rev()
    {
        if is_parent {
            base.pop();
        } else {
            base.push(part);
        }
    }

    // Lexical cleanup across the entire combined path for any remaining `.` or `..` segments.
    let mut cleaned = PathBuf::new();
    for comp in base.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                cleaned.pop();
            }
            other => cleaned.push(other.as_os_str()),
        }
    }

    // Strip Windows verbatim `\\?\` prefix consistently on both target and approved roots,
    // restoring leading `\\` for `\\?\UNC\server\share\...` so it never becomes relative.
    let s = cleaned.to_string_lossy();
    let stripped = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\unc\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s.into_owned()
    };

    // Under Windows, lowercase the ENTIRE normalized path for case-insensitive comparison
    // against approved and blocked roots.
    #[cfg(windows)]
    let normalized = stripped.to_ascii_lowercase();
    #[cfg(not(windows))]
    let normalized = stripped;

    PathBuf::from(normalized)
}

fn approved_restore_roots(state: &GatewayState, vault: &VaultHandle) -> Vec<PathBuf> {
    let mut roots = gx_core::port_registry::resolve_platform_storage_roots(
        TargetOs::current_host(),
        &state.vault_root,
        state.storage_root_override.as_deref(),
    );
    // Exclude active vault root itself from approved restore destinations.
    let norm_vault = normalize_path_for_safety(&state.vault_root);
    roots.retain(|r| normalize_path_for_safety(r) != norm_vault);

    // Include explicitly configured user port-folder overrides.
    if let Ok(overrides) = vault.list_port_folder_overrides() {
        for (_, custom_dir) in overrides {
            roots.push(PathBuf::from(custom_dir));
        }
    }
    roots.push(std::env::temp_dir());
    roots.into_iter().map(|r| normalize_path_for_safety(&r)).collect()
}

async fn api_saves_restore(
    State(state): State<GatewayState>,
    AxPath(game_id): AxPath<String>,
    Json(req): Json<RestoreSnapReq>,
) -> Json<Value> {
    if let Err(e) = gx_core::save_sync::validate_single_path_component(&game_id, "game_id") {
        return Json(json!({ "ok": false, "error": e.to_string() }));
    }
    if let Err(e) = gx_core::save_sync::validate_single_path_component(&req.snapshot_id, "snapshot_id") {
        return Json(json!({ "ok": false, "error": e.to_string() }));
    }
    let target = match req.target_dir {
        Some(dir) if !dir.trim().is_empty() => PathBuf::from(dir.trim()),
        _ => {
            return Json(json!({
                "ok": false,
                "error": "target_dir is required to restore a save snapshot safely"
            }));
        }
    };

    // Reject any `..` traversal component in `target_dir` outright before normalization.
    if target
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Json(json!({
            "ok": false,
            "error": "target_dir must not contain parent-directory traversal (..)"
        }));
    }

    let norm_target = normalize_path_for_safety(&target);
    let norm_vault = normalize_path_for_safety(&state.vault_root);
    let norm_vault_games = normalize_path_for_safety(&state.vault_root.join("games"));
    let norm_vault_ports = normalize_path_for_safety(&state.vault_root.join("ports"));
    let norm_vault_saves = normalize_path_for_safety(&state.vault_root.join("saves"));
    let norm_vault_system = normalize_path_for_safety(&state.vault_root.join("system"));
    let norm_vault_gx = normalize_path_for_safety(&state.vault_root.join(".gx"));

    // Block `vault_root` itself and all protected vault trees (games, ports, saves, system, .gx).
    // Deliberate user-initiated save deletion remains a separate explicit action.
    // Allowing explicit non-vault game/port save subdirectories avoids an Android/Quest deadlock
    // when `vault_root` lives at `/storage/emulated/0/GxMesh`.
    let blocked_subtrees = [
        &norm_vault_games,
        &norm_vault_ports,
        &norm_vault_saves,
        &norm_vault_system,
        &norm_vault_gx,
    ];
    if norm_target == norm_vault
        || blocked_subtrees
            .iter()
            .any(|b| norm_target == **b || norm_target.starts_with(*b))
    {
        return Json(json!({
            "ok": false,
            "error": "refusing to restore into vault root or a protected vault directory (games, ports, saves, system, .gx)"
        }));
    }

    let vault = state.vault.lock().unwrap();
    let approved = approved_restore_roots(&state, &vault);
    // Require `target` to be a strict named subdirectory beneath an approved root
    // (never `target == approved_root`, so passing `%APPDATA%`, `~/.config`,
    // `/storage/emulated/0`, or temp root itself is rejected).
    let is_approved = approved
        .iter()
        .any(|root| norm_target != *root && norm_target.starts_with(root));
    if !is_approved {
        return Json(json!({
            "ok": false,
            "error": "target_dir must be a named subdirectory inside an approved restore root"
        }));
    }

    match restore_snapshot(
        &vault,
        &game_id,
        &req.snapshot_id,
        &norm_target,
        &state.device_name,
        DEFAULT_SNAPSHOT_KEEP,
    ) {
        Ok(pre_snap) => Json(json!({ "ok": true, "pre_restore_snapshot": pre_snap })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

async fn api_saves_cleanup(
    State(state): State<GatewayState>,
    AxPath(game_id): AxPath<String>,
    Query(q): Query<ScanQuery>,
) -> Json<Value> {
    let os = q.os.unwrap_or_else(TargetOs::current_host);
    let vault = state.vault.lock().unwrap();
    match cleanup_post_setup_redundancies(
        &vault,
        &game_id,
        q.port_id.as_deref(),
        os,
        state.storage_root_override.as_deref(),
    ) {
        Ok(rep) => Json(json!({ "ok": true, "cleanup": rep })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

async fn api_saves_conflicts(State(state): State<GatewayState>) -> Json<Value> {
    let vault = state.vault.lock().unwrap();
    match list_open_conflicts(&vault) {
        Ok(list) => Json(json!({ "ok": true, "conflicts": list })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[derive(Debug, Deserialize)]
struct ResolveConflictReq {
    conflict_id: String,
    keep: ConflictResolution,
    local_dir: Option<String>,
    remote_dir: Option<String>,
}

async fn api_saves_conflict_resolve(
    State(state): State<GatewayState>,
    AxPath(game_id): AxPath<String>,
    Json(req): Json<ResolveConflictReq>,
) -> Json<Value> {
    let local_dir = req
        .local_dir
        .map(PathBuf::from)
        .unwrap_or_else(|| state.vault_root.join("saves").join(&game_id));
    let remote_dir = req
        .remote_dir
        .map(PathBuf::from)
        .unwrap_or_else(|| state.vault_root.join("saves").join(&game_id).join("remote"));
    let vault = state.vault.lock().unwrap();
    match resolve_save_conflict(
        &vault,
        &req.conflict_id,
        req.keep,
        &local_dir,
        &remote_dir,
        &state.device_name,
    ) {
        Ok(hash) => Json(json!({ "ok": true, "resolved_hash": hash })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

async fn api_convert_rvz(
    State(state): State<GatewayState>,
    Json(req): Json<ConvertRvzRequest>,
) -> Json<ConvertRvzResponse> {
    let input_path = PathBuf::from(&req.input_path);
    let output_path = req
        .output_path
        .map(PathBuf::from)
        .unwrap_or_else(|| input_path.with_extension("iso"));
    let part = part_path_for(&output_path);
    let key = format!("rvz:{}", input_path.display());

    let (enq, cancel) = state
        .queue
        .enqueue(JobKind::RvzConvert, key, 0, Some(part))
        .await;

    if !enq.coalesced {
        let queue = state.queue.clone();
        let lane_b_lock = state.lane_b_lock.clone();
        let jid = enq.job_id.clone();
        let title = format!(
            "Convert {} to ISO",
            req.game_id
                .as_deref()
                .map(friendly_game_title)
                .unwrap_or_else(|| input_path.file_name().and_then(|n| n.to_str()).unwrap_or("disc").to_string())
        );
        queue
            .set_job_metadata(&jid, Some(title), req.game_id.clone(), None)
            .await;
        let opts = RvzConvertOptions {
            input_path,
            output_path,
            game_id: req.game_id,
            delete_source: req.delete_source,
            preloader_threads: None,
            available_bytes_override: None,
        };
        tokio::spawn(async move {
            let _guard = lane_b_lock.lock().await;
            if queue.start_job(&jid).await {
                let _ = run_queued_rvz_convert(&queue, jid, opts, cancel).await;
            }
        });
    }

    Json(ConvertRvzResponse {
        ok: true,
        job_id: enq.job_id,
        lane: enq.lane.as_str().to_string(),
        coalesced: enq.coalesced,
    })
}

async fn api_jobs_list(State(state): State<GatewayState>) -> Json<Value> {
    Json(json!({
        "ok": true,
        "all_idle": state.queue.is_all_idle().await,
        "jobs": state.queue.list_jobs().await,
    }))
}

async fn api_jobs_cancel(
    State(state): State<GatewayState>,
    AxPath(job_id): AxPath<String>,
) -> Json<CancelJobResponse> {
    let signalled = state.queue.cancel_job(&job_id).await;
    Json(CancelJobResponse {
        ok: true,
        job_id,
        signalled,
    })
}

async fn api_jobs_delete(
    State(state): State<GatewayState>,
    AxPath(job_id): AxPath<String>,
) -> Json<Value> {
    let removed = state.queue.remove_job(&job_id).await;
    if removed {
        let q_state_path = state.data_dir.join("queue_state.json");
        let _ = state.queue.snapshot_state().await.save_atomic(&q_state_path);
    }
    Json(json!({
        "ok": removed,
        "job_id": job_id,
        "removed": removed,
    }))
}

async fn api_vault_layout_plan(State(state): State<GatewayState>) -> Json<Value> {
    let pw = state.runtime_passphrase.read().await.clone();
    let opts = FormatVaultOptions {
        runtime_passphrase: pw,
        ..FormatVaultOptions::default()
    };
    match plan_format_vault_layout(&state.vault_root, &state.vault_root, &opts) {
        Ok(plan) => Json(json!({ "ok": true, "plan": plan })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[derive(Debug, Deserialize)]
struct FormatReq {
    source_root: Option<String>,
    dest_root: Option<String>,
    #[serde(default = "default_true")]
    dry_run: bool,
    #[serde(default)]
    mode: LayoutFormatMode,
    runtime_passphrase: Option<String>,
}

async fn api_vault_format(
    State(state): State<GatewayState>,
    Json(req): Json<FormatReq>,
) -> Json<Value> {
    let src = req
        .source_root
        .map(PathBuf::from)
        .unwrap_or_else(|| state.vault_root.clone());
    let dst = req
        .dest_root
        .map(PathBuf::from)
        .unwrap_or_else(|| state.vault_root.clone());
    let pw = match req.runtime_passphrase {
        Some(p) if !p.is_empty() => Some(p),
        _ => state.runtime_passphrase.read().await.clone(),
    };
    let opts = FormatVaultOptions {
        dry_run: req.dry_run,
        mode: req.mode,
        split_clumped_archives: true,
        runtime_passphrase: pw,
        available_bytes_override: None,
    };
    let plan = match plan_format_vault_layout(&src, &dst, &opts) {
        Ok(p) => p,
        Err(e) => return Json(json!({ "ok": false, "error": e.to_string() })),
    };
    if opts.dry_run {
        return Json(json!({ "ok": true, "dry_run": true, "plan": plan }));
    }
    match apply_format_vault_layout(&plan, &opts) {
        Ok(report) => Json(json!({ "ok": true, "dry_run": false, "report": report })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[derive(Debug, Deserialize)]
struct ExportVaultReq {
    dest_root: String,
    #[serde(default)]
    preferred_disc_format: PreferredDiscFormat,
}

async fn api_vault_export(
    State(state): State<GatewayState>,
    Json(req): Json<ExportVaultReq>,
) -> Json<Value> {
    let vault = state.vault.lock().unwrap();
    match vault.export_vault_vacuum_into(&req.dest_root, req.preferred_disc_format) {
        Ok(rep) => Json(json!({ "ok": true, "report": rep })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

async fn api_vault_duplicates(State(state): State<GatewayState>) -> Json<Value> {
    let vault = state.vault.lock().unwrap();
    match scan_duplicates(&vault, &[], MIN_DEDUP_SIZE_BYTES) {
        Ok(pairs) => Json(json!({ "ok": true, "duplicates": pairs })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[derive(Debug, Deserialize)]
struct ResolveDupReq {
    remove_rel_path: String,
    reason: Option<String>,
}

async fn api_vault_duplicates_resolve(
    State(state): State<GatewayState>,
    Json(req): Json<ResolveDupReq>,
) -> Json<Value> {
    let vault = state.vault.lock().unwrap();
    match move_to_quarantine(
        &vault,
        &req.remove_rel_path,
        req.reason.unwrap_or_else(|| "exact_duplicate".into()),
    ) {
        Ok(manifest) => Json(json!({ "ok": true, "quarantined": manifest })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[derive(Debug, Deserialize)]
struct IgnoreDupReq {
    rel_a: String,
    rel_b: String,
}

async fn api_vault_duplicates_ignore(
    State(state): State<GatewayState>,
    Json(req): Json<IgnoreDupReq>,
) -> Json<Value> {
    match ignore_pair(&state.vault_root, &req.rel_a, &req.rel_b) {
        Ok(()) => Json(json!({ "ok": true })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

async fn api_vault_quarantine_list(State(state): State<GatewayState>) -> Json<Value> {
    match list_quarantine(&state.vault_root) {
        Ok(items) => Json(json!({ "ok": true, "items": items })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

async fn api_vault_quarantine_restore(
    State(state): State<GatewayState>,
    AxPath(id): AxPath<String>,
) -> Json<Value> {
    let vault = state.vault.lock().unwrap();
    match restore_from_quarantine(&vault, &id) {
        Ok(restored) => Json(json!({ "ok": true, "restored_path": restored })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[derive(Debug, Deserialize)]
struct PurgeReq {
    #[serde(default)]
    confirm: bool,
}

async fn api_vault_quarantine_purge(
    State(state): State<GatewayState>,
    AxPath(id): AxPath<String>,
    Json(req): Json<PurgeReq>,
) -> Json<Value> {
    match purge_quarantine_item(&state.vault_root, &id, req.confirm) {
        Ok(()) => Json(json!({ "ok": true, "purged": id })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[derive(Debug, Default, Deserialize)]
struct VerifyReq {
    game_id: Option<String>,
    #[serde(default = "default_true")]
    deep: bool,
}

async fn api_vault_verify(
    State(state): State<GatewayState>,
    body: Option<Json<VerifyReq>>,
) -> Json<Value> {
    let req = body.map(|b| b.0).unwrap_or_default();
    let cancel = Arc::new(AtomicBool::new(false));
    let vault = state.vault.lock().unwrap();
    match verify_vault(&vault, req.game_id.as_deref(), req.deep, &cancel) {
        Ok(rep) => Json(json!({ "ok": true, "report": rep })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[derive(Debug, Deserialize)]
struct VaultPassphraseReq {
    passphrase: Option<String>,
    #[serde(default)]
    lock: bool,
}

/// `POST /api/vault/lock` — clears runtime passphrase and decrypted manifests strictly from RAM.
async fn api_vault_lock(State(state): State<GatewayState>) -> Json<Value> {
    *state.runtime_passphrase.write().await = None;
    *state.decrypted_drive_index.write().await = None;
    *state.decrypted_ports_manifest.write().await = None;
    *state.drive_catalog_cache.write().await = None;
    Json(json!({ "ok": true, "unlocked": false, "indexed_games": 0 }))
}

/// Shared real vault unlock & re-index logic used by `/api/vault/unlock`, `/api/vault/reindex`,
/// AND automatically whenever Google Drive connects while a passphrase is already held in RAM!
async fn run_vault_unlock_with_passphrase(state: &GatewayState, pw: String) -> Value {
    // 1. Try downloading encrypted `index.7z` AND `ports_manifest.7z` from connected Google Drive archive
    let mut index_bytes_and_label: Option<(Vec<u8>, String)> = None;
    let mut ports_manifest_bytes_and_label: Option<(Vec<u8>, String)> = None;
    let mut drive_cat_opt: Option<gdrive::DriveArchiveCatalog> = None;

    if let Ok(token) = gdrive::ensure_access_token(&state.http_client, &state.data_dir).await {
        let oauth = gdrive::load_oauth_state(&state.data_dir);
        if let Ok(Some(root)) = gdrive::resolve_canonical_archive_root(
            &state.http_client,
            &token,
            oauth.root_folder_id.as_deref(),
        )
        .await
        {
            if let Ok(cat) = gdrive::scan_drive_archive_catalog(&state.http_client, &token, &root).await {
                if let Some(fid) = &cat.index_file_id {
                    match gdrive::download_file_bytes(&state.http_client, &token, fid).await {
                        Ok(bytes) => {
                            index_bytes_and_label =
                                Some((bytes, format!("{}/index.7z", cat.root_label)));
                        }
                        Err(e) => {
                            return json!({
                                "ok": false,
                                "unlocked": false,
                                "error": format!("Could not download index.7z from Google Drive: {e}")
                            });
                        }
                    }
                }
                if let Some(pfid) = &cat.ports_manifest_file_id {
                    if let Ok(pbytes) = gdrive::download_file_bytes(&state.http_client, &token, pfid).await {
                        ports_manifest_bytes_and_label =
                            Some((pbytes, format!("{}/ports/ports_manifest.7z", cat.root_label)));
                    }
                }
                drive_cat_opt = Some(cat);
            }
        }
    }

    // 2. Fallbacks: local `<vault_root>/index.7z` and `<vault_root>/ports/ports_manifest.7z` if present
    if index_bytes_and_label.is_none() {
        let local_idx = state.vault_root.join("index.7z");
        if local_idx.is_file() {
            if let Ok(bytes) = fs::read(&local_idx) {
                index_bytes_and_label = Some((bytes, "local/index.7z".into()));
            }
        }
    }
    if ports_manifest_bytes_and_label.is_none() {
        for cand in [
            state.vault_root.join("ports").join("ports_manifest.7z"),
            state.vault_root.join("ports_manifest.7z"),
        ] {
            if cand.is_file() {
                if let Ok(bytes) = fs::read(&cand) {
                    ports_manifest_bytes_and_label = Some((bytes, "local/ports_manifest.7z".into()));
                    break;
                }
            }
        }
    }

    // Helper: parse ports_manifest.7z purely in RAM whenever present
    let decrypted_ports_manifest = if let Some((pbytes, plabel)) = ports_manifest_bytes_and_label {
        let pw_for_ports = pw.clone();
        let res = tokio::task::spawn_blocking(move || {
            vault_index::decrypt_manifest_bytes_flexible(&pbytes, &pw_for_ports)
        })
        .await
        .unwrap_or_else(|e| Err(format!("ports_manifest worker error: {e}")));
        match res {
            Ok(pfiles) => {
                let records = vault_index::parse_decrypted_ports_manifest_files(&pfiles);
                if records.is_empty() {
                    None
                } else {
                    Some(vault_index::DecryptedPortsManifest {
                        source_label: plabel,
                        records,
                    })
                }
            }
            Err(_) => None,
        }
    } else {
        None
    };

    if let Some((bytes, source_label)) = index_bytes_and_label {
        let pw_clone = pw.clone();
        let dec_res = tokio::task::spawn_blocking(move || {
            vault_index::decrypt_index_7z_bytes(&bytes, &pw_clone)
        })
        .await
        .unwrap_or_else(|e| Err(format!("decryption worker error: {e}")));

        match dec_res {
            Ok(extracted_files) => {
                let entry_files: Vec<String> =
                    extracted_files.iter().map(|(n, _)| n.clone()).collect();
                let records = vault_index::parse_decrypted_index_files(&extracted_files);
                let indexed_count = records.len();
                let idx_obj = vault_index::DecryptedDriveIndex {
                    source_label: source_label.clone(),
                    entry_files: entry_files.clone(),
                    records,
                };

                let mut matched_packages = 0usize;
                let mut total_drive_packages = 0usize;
                let mut matched_ports = 0usize;
                if let Some(mut cat) = drive_cat_opt {
                    total_drive_packages = cat.raw_packages.len();
                    matched_packages =
                        vault_index::apply_decrypted_index_to_catalog(&mut cat, &idx_obj);
                    if let Some(pm) = &decrypted_ports_manifest {
                        matched_ports =
                            vault_index::apply_decrypted_ports_manifest_to_catalog(&mut cat, pm);
                    }
                    *state.drive_catalog_cache.write().await = Some(cat);
                } else {
                    *state.drive_catalog_cache.write().await = None;
                }

                let indexed_ports = decrypted_ports_manifest
                    .as_ref()
                    .map(|m| m.records.len())
                    .unwrap_or(0);
                *state.runtime_passphrase.write().await = Some(pw);
                *state.decrypted_drive_index.write().await = Some(idx_obj);
                *state.decrypted_ports_manifest.write().await = decrypted_ports_manifest;

                return json!({
                    "ok": true,
                    "unlocked": true,
                    "verified": true,
                    "source": source_label,
                    "entry_files": entry_files,
                    "indexed_games": indexed_count,
                    "indexed_ports": indexed_ports,
                    "matched_ports": matched_ports,
                    "matched_packages": matched_packages,
                    "total_drive_packages": total_drive_packages,
                });
            }
            Err(err) => {
                *state.runtime_passphrase.write().await = None;
                *state.decrypted_drive_index.write().await = None;
                *state.decrypted_ports_manifest.write().await = None;
                return json!({
                    "ok": false,
                    "unlocked": false,
                    "verified": false,
                    "error": err,
                });
            }
        }
    }

    // Even if `index.7z` wasn't present, apply `ports_manifest.7z` if found
    if let Some(pm) = decrypted_ports_manifest {
        if let Some(mut cat) = drive_cat_opt {
            vault_index::apply_decrypted_ports_manifest_to_catalog(&mut cat, &pm);
            *state.drive_catalog_cache.write().await = Some(cat);
        }
        *state.decrypted_ports_manifest.write().await = Some(pm);
    }

    // No `index.7z` present yet (e.g. Drive not connected yet or brand-new empty vault):
    // store passphrase in RAM for local encrypted extraction and tell the user honestly.
    *state.runtime_passphrase.write().await = Some(pw);
    json!({
        "ok": true,
        "unlocked": true,
        "verified": false,
        "indexed_games": 0,
        "matched_packages": 0,
        "note": "Vault passphrase stored in RAM. Connect Google Drive (Archive_01 or gx/archive) containing index.7z to unlock Drive game listings."
    })
}

/// `POST /api/vault/unlock` — REAL vault unlock:
/// 1. Holds passphrase strictly in RAM (NEVER written to disk or logs).
/// 2. Downloads `index.7z` from connected Google Drive (`gx/archive/` or `Archive_01/`) OR reads
///    local `<vault_root>/index.7z` and decrypts it via `sevenz-rust2` AES-256.
/// 3. Fails loudly with a clear error if the passphrase is wrong (NEVER fakes an unlocked state!).
/// 4. Maps every decrypted `pkg_XXX.7z` (including split `.001+` volumes) onto `drive_game_file_id`
///    and refreshes the Drive catalog immediately!
async fn api_vault_unlock(
    State(state): State<GatewayState>,
    Json(req): Json<VaultPassphraseReq>,
) -> Json<Value> {
    if req.lock {
        return api_vault_lock(State(state)).await;
    }
    let Some(pw) = req
        .passphrase
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    else {
        return Json(json!({
            "ok": false,
            "unlocked": false,
            "error": "Enter your vault passphrase first."
        }));
    };
    Json(run_vault_unlock_with_passphrase(&state, pw).await)
}

/// `POST /api/vault/reindex` — re-runs the in-RAM passphrase against `index.7z`, prunes missing
/// local `vault_files` rows, and forces a fresh scan of Google Drive & local files on demand.
async fn api_vault_reindex(State(state): State<GatewayState>) -> Json<Value> {
    let pruned = {
        let vault = state.vault.lock().unwrap();
        vault.prune_missing_files().unwrap_or(0)
    };
    *state.drive_catalog_cache.write().await = None;

    if let Some(pw) = state.runtime_passphrase.read().await.clone() {
        let mut val = run_vault_unlock_with_passphrase(&state, pw).await;
        if let Some(obj) = val.as_object_mut() {
            obj.insert("pruned_missing_files".into(), json!(pruned));
        }
        return Json(val);
    }

    let drive_cat = get_or_refresh_drive_catalog(&state, true).await;
    Json(json!({
        "ok": true,
        "unlocked": false,
        "verified": false,
        "indexed_games": drive_cat.as_ref().map(|c| c.games.len()).unwrap_or(0),
        "pruned_missing_files": pruned,
        "note": if drive_cat.is_some() {
            "Re-scanned local vault and Google Drive. Enter your Vault Passphrase to decrypt index.7z."
        } else {
            "Re-scanned local vault."
        }
    }))
}

/// `POST /api/vault/passphrase` — alias delegating to real `api_vault_unlock` / `api_vault_lock`.
async fn api_vault_passphrase(
    State(state): State<GatewayState>,
    Json(req): Json<VaultPassphraseReq>,
) -> Json<Value> {
    if req.lock || req.passphrase.as_deref().map(str::trim).unwrap_or("").is_empty() {
        api_vault_lock(State(state)).await
    } else {
        api_vault_unlock(State(state), Json(req)).await
    }
}

async fn api_vault_passphrase_status(State(state): State<GatewayState>) -> Json<Value> {
    let unlocked = state.runtime_passphrase.read().await.is_some();
    let idx = state.decrypted_drive_index.read().await;
    let indexed_games = idx.as_ref().map(|i| i.records.len()).unwrap_or(0);
    let source = idx.as_ref().map(|i| i.source_label.clone());
    Json(json!({
        "ok": true,
        "unlocked": unlocked,
        "verified": idx.is_some(),
        "indexed_games": indexed_games,
        "source": source,
    }))
}

/// `POST /api/vault/clean-staging` — sweeps orphaned `*.part` and `*.tmp` files inside the vault,
/// skipping any `.part` file currently owned by a queued/running job.
async fn api_vault_clean_staging(State(state): State<GatewayState>) -> Json<Value> {
    let active_parts: HashSet<PathBuf> = state.queue.active_part_paths().await.into_iter().collect();
    let mut removed_paths = Vec::new();
    let mut freed_bytes = 0u64;

    for entry in walkdir::WalkDir::new(&state.vault_root)
        .max_depth(6)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
    {
        let path = entry.path();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext != "part" && ext != "tmp" {
            continue;
        }
        if active_parts.contains(path) {
            continue;
        }
        let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if fs::remove_file(path).is_ok() {
            freed_bytes = freed_bytes.saturating_add(sz);
            removed_paths.push(path.to_string_lossy().to_string());
        }
    }

    Json(json!({
        "ok": true,
        "removed_count": removed_paths.len(),
        "freed_bytes": freed_bytes,
        "removed_paths": removed_paths,
    }))
}

#[derive(Debug, Deserialize)]
struct FilesQuery {
    path: Option<String>,
}

/// Checks whether a path is safely deletable in the Files tab:
/// allows BOTH `<vault_root>` AND verified on-device port data folders (`/2S2H/`, `/SOH/`, etc.)
/// fixing Bug #3 from `SHADOW_HANDOFF_NOTES.md`!
fn is_safe_user_managed_path(state: &GatewayState, target: &Path) -> bool {
    if target.starts_with(&state.vault_root) {
        return true;
    }
    let storage_root = state
        .storage_root_override
        .clone()
        .unwrap_or_else(|| PathBuf::from(gx_core::port_registry::DEFAULT_ANDROID_STORAGE_ROOT));
    for reg in PORT_REGISTRY {
        for folder in reg.android_folders {
            let p = storage_root.join(folder);
            if target.starts_with(&p) {
                return true;
            }
        }
    }
    false
}

async fn api_files_list(
    State(state): State<GatewayState>,
    Query(q): Query<FilesQuery>,
) -> Json<Value> {
    let dir = q
        .path
        .map(PathBuf::from)
        .unwrap_or_else(|| state.vault_root.clone());
    let mut entries = Vec::new();
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            let is_dir = p.is_dir();
            let size = if is_dir {
                recursive_dir_size(&p)
            } else {
                fs::metadata(&p).map(|m| m.len()).unwrap_or(0)
            };
            entries.push(json!({
                "name": e.file_name().to_string_lossy(),
                "path": p,
                "is_dir": is_dir,
                "size_bytes": size,
                "can_delete": is_safe_user_managed_path(&state, &p),
            }));
        }
    }
    Json(json!({
        "ok": true,
        "path": dir,
        "entries": entries,
    }))
}

#[derive(Debug, Deserialize)]
struct DeleteFileReq {
    path: String,
    #[serde(default)]
    confirm: bool,
}

async fn api_files_delete(
    State(state): State<GatewayState>,
    Json(req): Json<DeleteFileReq>,
) -> Json<Value> {
    if !req.confirm {
        return Json(json!({ "ok": false, "error": "confirmation required" }));
    }
    let target = PathBuf::from(&req.path);
    if !is_safe_user_managed_path(&state, &target) {
        return Json(json!({ "ok": false, "error": "path outside vault and registered port folders" }));
    }
    if target == state.vault_root {
        return Json(json!({ "ok": false, "error": "refusing to delete vault root" }));
    }
    let res = if target.is_dir() {
        fs::remove_dir_all(&target)
    } else {
        fs::remove_file(&target)
    };
    match res {
        Ok(()) => Json(json!({ "ok": true, "deleted": req.path })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

/// `GET /api/received` — uses true `recursive_dir_size` (fixes v0.9.4 1-level-deep sizing bug).
async fn api_received(State(state): State<GatewayState>) -> Json<Value> {
    let mut folders = Vec::new();
    let mut total_bytes = 0u64;
    if let Ok(rd) = fs::read_dir(&state.vault_root) {
        for e in rd.flatten() {
            let p = e.path();
            let sz = recursive_dir_size(&p);
            total_bytes = total_bytes.saturating_add(sz);
            folders.push(json!({
                "name": e.file_name().to_string_lossy(),
                "is_dir": p.is_dir(),
                "size_bytes": sz,
            }));
        }
    }
    Json(json!({
        "ok": true,
        "vault_root": state.vault_root,
        "total_bytes": total_bytes,
        "items": folders,
    }))
}

async fn api_gdrive_status(State(state): State<GatewayState>) -> Json<Value> {
    let oauth = gdrive::load_oauth_state(&state.data_dir);
    let mut val = json!(gdrive::status_for(&oauth));
    if let Some(obj) = val.as_object_mut() {
        obj.insert("release_sha1".into(), json!(gdrive::embedded_release_sha1()));
        obj.insert(
            "has_embedded_android_client".into(),
            json!(gdrive::embedded_android_oauth_client_id().is_some()),
        );
    }
    Json(val)
}

async fn api_gdrive_quota(State(state): State<GatewayState>) -> Json<Value> {
    match gdrive::ensure_access_token(&state.http_client, &state.data_dir).await {
        Ok(token) => match gdrive::query_drive_storage_quota(&state.http_client, &token).await {
            Ok(quota) => Json(json!({
                "ok": true,
                "connected": true,
                "limit_bytes": quota.limit_bytes,
                "usage_bytes": quota.usage_bytes,
                "usage_in_drive_bytes": quota.usage_in_drive_bytes,
                "free_bytes": quota.free_bytes,
            })),
            Err(e) => Json(json!({
                "ok": false,
                "connected": true,
                "error": e.to_string(),
            })),
        },
        Err(_) => Json(json!({
            "ok": true,
            "connected": false,
            "limit_bytes": null,
            "usage_bytes": null,
            "free_bytes": null,
        })),
    }
}

async fn api_gdrive_layout(State(state): State<GatewayState>) -> Json<Value> {
    let canonical_root = DeviceConfig::load_from_file(&state.data_dir.join("device_config.json"))
        .ok()
        .map(|c| c.drive_canonical_root.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| gdrive::DRIVE_CANONICAL_ROOT_PATH.to_string());
    let oauth = gdrive::load_oauth_state(&state.data_dir);
    match gdrive::ensure_access_token(&state.http_client, &state.data_dir).await {
        Ok(token) => match gdrive::resolve_canonical_archive_root(
            &state.http_client,
            &token,
            oauth.root_folder_id.as_deref(),
        )
        .await
        {
            Ok(Some(resolved)) => Json(json!({
                "ok": true,
                "connected": true,
                "active_root_id": resolved.folder_id,
                "active_root_path": resolved.path_label,
                "is_legacy_fallback": resolved.is_legacy_fallback,
                "canonical_root": canonical_root,
                "ignored_dev_path": gdrive::DRIVE_IGNORED_DEV_PATH,
            })),
            Ok(None) => Json(json!({
                "ok": true,
                "connected": true,
                "active_root_id": null,
                "active_root_path": null,
                "is_legacy_fallback": false,
                "needs_init": true,
                "canonical_root": canonical_root,
                "ignored_dev_path": gdrive::DRIVE_IGNORED_DEV_PATH,
            })),
            Err(e) => Json(json!({ "ok": false, "connected": true, "error": e.to_string() })),
        },
        Err(_) => Json(json!({
            "ok": true,
            "connected": false,
            "canonical_root": canonical_root,
            "legacy_fallback": gdrive::DRIVE_LEGACY_ROOT_PATH,
            "ignored_dev_path": gdrive::DRIVE_IGNORED_DEV_PATH,
        })),
    }
}

async fn api_gdrive_migrate(State(state): State<GatewayState>) -> Json<Value> {
    match gdrive::ensure_access_token(&state.http_client, &state.data_dir).await {
        Ok(token) => match gdrive::ensure_canonical_archive_tree(&state.http_client, &token).await {
            Ok(resolved) => {
                let mut oauth = gdrive::load_oauth_state(&state.data_dir);
                oauth.root_folder_id = Some(resolved.folder_id.clone());
                let _ = gdrive::save_oauth_state(&state.data_dir, &oauth);
                *state.drive_catalog_cache.write().await = None;
                Json(json!({
                    "ok": true,
                    "folder_id": resolved.folder_id,
                    "path_label": resolved.path_label,
                    "message": "Created canonical gx/archive/ folder layout on Google Drive (gx/development/ untouched).",
                }))
            }
            Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
        },
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[derive(Debug, Deserialize)]
struct DriveBrowseQuery {
    folder_id: Option<String>,
}

/// `GET /api/gdrive/browse` — live on-device Google Drive folder browser scoped to the archive root
/// (`gx/archive/` or `Archive_01/` fallback) with hard `gx/development/` exclusion.
async fn api_gdrive_browse(
    State(state): State<GatewayState>,
    Query(q): Query<DriveBrowseQuery>,
) -> Json<Value> {
    let oauth = gdrive::load_oauth_state(&state.data_dir);
    let token = match gdrive::ensure_access_token(&state.http_client, &state.data_dir).await {
        Ok(t) => t,
        Err(_) => {
            return Json(json!({
                "ok": false,
                "connected": false,
                "error": "Connect Google Drive in Settings first to browse your Drive archive."
            }));
        }
    };

    let (folder_id, root_label, is_legacy) = match q.folder_id.filter(|s| !s.trim().is_empty()) {
        Some(fid) => (fid, "Google Drive".to_string(), false),
        None => {
            match gdrive::resolve_canonical_archive_root(
                &state.http_client,
                &token,
                oauth.root_folder_id.as_deref(),
            )
            .await
            {
                Ok(Some(res)) => (res.folder_id, res.path_label, res.is_legacy_fallback),
                Ok(None) => ("root".to_string(), "My Drive".to_string(), false),
                Err(e) => return Json(json!({ "ok": false, "connected": true, "error": e.to_string() })),
            }
        }
    };

    match gdrive::list_folder_all(&state.http_client, &token, &folder_id).await {
        Ok(items) => {
            let entries: Vec<Value> = items
                .into_iter()
                .map(|it| {
                    let is_dir = it.mime_type == "application/vnd.google-apps.folder";
                    let sz = it
                        .size
                        .as_deref()
                        .and_then(|s| s.parse::<u64>().ok())
                        .unwrap_or(0);
                    json!({
                        "id": it.id,
                        "name": it.name,
                        "is_dir": is_dir,
                        "mime_type": it.mime_type,
                        "size_bytes": sz,
                        "modified_time": it.modified_time,
                    })
                })
                .collect();
            Json(json!({
                "ok": true,
                "connected": true,
                "folder_id": folder_id,
                "root_label": root_label,
                "is_legacy_fallback": is_legacy,
                "entries": entries,
            }))
        }
        Err(e) => Json(json!({ "ok": false, "connected": true, "error": e.to_string() })),
    }
}

/// `POST /api/gdrive/refresh` — forces a fresh scan of the user's Google Drive archive catalog.
async fn api_gdrive_refresh(State(state): State<GatewayState>) -> Json<Value> {
    match get_or_refresh_drive_catalog(&state, true).await {
        Some(cat) => Json(json!({
            "ok": true,
            "connected": true,
            "root_label": cat.root_label,
            "is_legacy_fallback": cat.is_legacy_fallback,
            "games_count": cat.games.len(),
            "ports_count": cat.ports.len(),
            "mods_count": cat.mods.len(),
            "profiles_count": cat.profiles.len(),
        })),
        None => Json(json!({
            "ok": false,
            "connected": false,
            "error": "Google Drive is not connected or no archive folder was found."
        })),
    }
}

#[derive(Debug, Deserialize)]
struct DriveDownloadFileReq {
    file_id: String,
    filename: String,
    size_bytes: Option<u64>,
    /// Optional target category: `"game"` | `"port"` | `"mod"` | `"save"` | `"inbox"` (auto-inferred if omitted)
    target_kind: Option<String>,
    game_id: Option<String>,
    os: Option<TargetOs>,
    #[serde(default)]
    auto_extract: bool,
}

/// `POST /api/gdrive/download` — streams ANY file from Google Drive directly into the local vault
/// on Lane A with live progress, preflight free-space guard, BLAKE3 hash, and optional `.7z` extract!
async fn api_gdrive_download(
    State(state): State<GatewayState>,
    Json(req): Json<DriveDownloadFileReq>,
) -> Json<Value> {
    if req.file_id.trim().is_empty() || req.filename.trim().is_empty() {
        return Json(json!({ "ok": false, "error": "file_id and filename are required" }));
    }
    let token = match gdrive::ensure_access_token(&state.http_client, &state.data_dir).await {
        Ok(t) => t,
        Err(_) => {
            return Json(json!({
                "ok": false,
                "error": "Connect Google Drive in Settings first to download files."
            }));
        }
    };

    let safe_name = downloader::sanitize_filename(&req.filename, "drive_file.bin");
    let lower = safe_name.to_ascii_lowercase();
    let inferred_os = req.os.unwrap_or_else(|| {
        if lower.contains("quest") || lower.contains("-vr") {
            TargetOs::Quest
        } else if lower.contains("android") || lower.ends_with(".apk") {
            TargetOs::Android
        } else if lower.contains("win") {
            TargetOs::Windows
        } else if lower.contains("linux") {
            TargetOs::Linux
        } else {
            TargetOs::current_host()
        }
    });

    let (asset_kind, job_kind, canon_gid, port_id_opt, should_extract) =
        if let Some((pid, pos)) = gdrive::parse_legacy_port_filename(&safe_name) {
            let gid = find_by_port_id(&pid)
                .map(|r| canonical_game_id(r.game_id))
                .unwrap_or_else(|| canonical_game_id(&pid));
            (VaultAssetKind::Port, JobKind::ApkInstall, gid, Some(pid), lower.ends_with(".7z") && pos == inferred_os || req.auto_extract || lower.ends_with(".7z"))
        } else if let Some((gid, _, _)) = gdrive::parse_legacy_mod_filename(&safe_name) {
            (VaultAssetKind::Mod, JobKind::ModInstall, gid, None, req.auto_extract || lower.ends_with(".7z"))
        } else if let Some((gid, _)) = gdrive::parse_legacy_profile_filename(&safe_name) {
            (VaultAssetKind::Save, JobKind::SaveSync, gid, None, req.auto_extract || lower.ends_with(".7z"))
        } else {
            let stem = Path::new(&safe_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("file");
            let gid = req
                .game_id
                .as_deref()
                .map(canonical_game_id)
                .unwrap_or_else(|| canonical_game_id(stem));
            match req.target_kind.as_deref() {
                Some("port") => (VaultAssetKind::Port, JobKind::ApkInstall, gid, None, req.auto_extract || lower.ends_with(".7z")),
                Some("mod") => (VaultAssetKind::Mod, JobKind::ModInstall, gid, None, req.auto_extract || lower.ends_with(".7z")),
                Some("save") => (VaultAssetKind::Save, JobKind::SaveSync, gid, None, req.auto_extract || lower.ends_with(".7z")),
                Some("game") => (VaultAssetKind::Game, JobKind::Download, gid, None, false),
                _ if lower.ends_with(".apk") => (VaultAssetKind::Port, JobKind::ApkInstall, gid, None, false),
                _ if matches!(
                    Path::new(&lower).extension().and_then(|e| e.to_str()).unwrap_or(""),
                    "rvz" | "iso" | "z64" | "n64" | "v64" | "gcm" | "wbfs" | "nsp" | "xci"
                ) => (VaultAssetKind::Game, JobKind::Download, gid, None, false),
                _ => (VaultAssetKind::Inbox, JobKind::Download, gid, None, req.auto_extract),
            }
        };

    let resolved = match resolve_target_path(asset_kind, &safe_name, Some(&canon_gid), Some(inferred_os)) {
        Ok(r) => r,
        Err(e) => return Json(json!({ "ok": false, "error": e.to_string() })),
    };
    let dest_path = state.vault_root.join(&resolved.rel_path);
    let runtime_passphrase = state.runtime_passphrase.read().await.clone();

    let (job_id, coalesced) = downloader::enqueue_and_spawn_download(
        state.http_client.clone(),
        state.queue.clone(),
        state.lane_a_lock.clone(),
        state.vault.clone(),
        state.vault_root.clone(),
        state.data_dir.clone(),
        downloader::DownloadSpec {
            coalescing_key: format!("gdrive:{}", req.file_id),
            kind: job_kind,
            title: format!("Drive: {safe_name}"),
            url: gdrive::drive_media_url(&req.file_id),
            bearer_token: Some(token),
            expected_bytes: req.size_bytes.unwrap_or(0),
            dest_path: dest_path.clone(),
            extra_volumes: Vec::new(),
            asset_kind,
            game_id: Some(canon_gid),
            port_id: port_id_opt,
            package_name: None,
            target_os: Some(inferred_os),
            source_kind: "gdrive".into(),
            auto_extract_7z: should_extract && lower.ends_with(".7z"),
            runtime_passphrase,
        },
    )
    .await;

    Json(json!({
        "ok": true,
        "job_id": job_id,
        "coalesced": coalesced,
        "filename": safe_name,
        "dest_path": dest_path,
    }))
}

async fn api_gdrive_rclone_detect(State(state): State<GatewayState>) -> Json<Value> {
    let found = gdrive::detect_rclone_conf_candidates(
        &state.vault_root,
        state.storage_root_override.as_deref(),
    );
    Json(json!({
        "ok": true,
        "count": found.len(),
        "candidates": found,
    }))
}

#[derive(Debug, Deserialize)]
struct ImportRcloneReq {
    /// Raw contents of `rclone.conf`, a `[gdrive]` block, or a raw `{"access_token":...}` JSON token.
    rclone_conf: Option<String>,
    /// Optional local file path to an `rclone.conf` file on this device (from `/api/gdrive/rclone/detect`).
    path: Option<String>,
    remote_name: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
    root_folder_id: Option<String>,
}

/// `POST /api/gdrive/rclone/import` — imports & persists an `rclone.conf` (or rclone OAuth token JSON)
/// directly on-device into `<data_dir>/gdrive_oauth.json` with fsync, never crashing and preserving
/// credentials cleanly across app restarts.
async fn api_gdrive_rclone_import(
    State(state): State<GatewayState>,
    Json(req): Json<ImportRcloneReq>,
) -> Json<Value> {
    let raw_text = if let Some(txt) = req.rclone_conf.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        txt.to_string()
    } else if let Some(p) = req.path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        match fs::read_to_string(p) {
            Ok(s) => s,
            Err(e) => return Json(json!({ "ok": false, "error": format!("Could not read {p}: {e}") })),
        }
    } else {
        return Json(json!({ "ok": false, "error": "Paste your rclone.conf text (or pick an rclone.conf file) first." }));
    };

    let parsed = match gdrive::parse_rclone_conf(&raw_text, req.remote_name.as_deref()) {
        Ok(p) => p,
        Err(e) => return Json(json!({ "ok": false, "error": e })),
    };

    let mut oauth = gdrive::load_oauth_state(&state.data_dir);
    if let Some(cid) = req.client_id.filter(|s| !s.trim().is_empty()).or(parsed.client_id) {
        oauth.client_id = cid.trim().to_string();
    }
    if let Some(csec) = req.client_secret.filter(|s| !s.trim().is_empty()).or(parsed.client_secret) {
        oauth.client_secret = csec.trim().to_string();
    }
    if let Some(root_id) = req.root_folder_id.filter(|s| !s.trim().is_empty()).or(parsed.root_folder_id) {
        oauth.root_folder_id = Some(root_id.trim().to_string());
    }
    if let Some(at) = parsed.access_token {
        oauth.access_token = Some(at);
    }
    if let Some(rt) = parsed.refresh_token {
        oauth.refresh_token = Some(rt);
    }
    if let Some(exp) = parsed.expires_at {
        oauth.expires_at = Some(exp);
    }
    oauth.scope = parsed
        .scope
        .unwrap_or_else(|| gdrive::GDRIVE_FULL_RW_SCOPE.to_string());
    oauth.remote_name = Some(parsed.remote_name.clone());
    oauth.auth_source = Some("rclone_conf".to_string());

    if let Err(e) = gdrive::save_oauth_state(&state.data_dir, &oauth) {
        return Json(json!({ "ok": false, "error": format!("Failed saving rclone credentials: {e}") }));
    }
    *state.drive_catalog_cache.write().await = None;

    // Immediately verify token / refresh if needed so user gets honest feedback right away
    let mut verified_online = false;
    let mut verify_note: Option<String> = None;
    if oauth.access_token.is_some() || oauth.refresh_token.is_some() {
        match gdrive::ensure_access_token(&state.http_client, &state.data_dir).await {
            Ok(tok) => match gdrive::query_drive_storage_quota(&state.http_client, &tok).await {
                Ok(_) => verified_online = true,
                Err(e) => verify_note = Some(format!("Saved rclone config, but Google Drive API check returned: {e}")),
            },
            Err(e) => verify_note = Some(format!("Saved rclone config, but token refresh returned: {e}")),
        }
    }

    // Bug #10 fix: if user already unlocked their vault passphrase before connecting Drive,
    // automatically decrypt `index.7z` and match all Drive packages right away!
    let mut auto_reindexed = false;
    if verified_online {
        if let Some(pw) = state.runtime_passphrase.read().await.clone() {
            let reidx = run_vault_unlock_with_passphrase(&state, pw).await;
            auto_reindexed = reidx.get("verified").and_then(|v| v.as_bool()).unwrap_or(false);
        }
    }

    let final_state = gdrive::load_oauth_state(&state.data_dir);
    Json(json!({
        "ok": true,
        "remote_name": parsed.remote_name,
        "verified_online": verified_online,
        "auto_reindexed": auto_reindexed,
        "note": verify_note,
        "status": gdrive::status_for(&final_state),
    }))
}

#[derive(Debug, Deserialize)]
struct SaveOAuthReq {
    client_id: String,
    #[serde(default)]
    client_secret: String,
    root_folder_id: Option<String>,
}

async fn api_gdrive_oauth_save(
    State(state): State<GatewayState>,
    Json(req): Json<SaveOAuthReq>,
) -> Json<Value> {
    let mut oauth = gdrive::load_oauth_state(&state.data_dir);
    let cid = req.client_id.trim().to_string();
    if !cid.is_empty() {
        oauth.client_id = cid;
    }
    // Preserve existing secret when user leaves password field blank on re-save
    if !req.client_secret.trim().is_empty() {
        oauth.client_secret = req.client_secret.trim().to_string();
    }
    if let Some(rid) = req.root_folder_id {
        let trimmed = rid.trim().to_string();
        oauth.root_folder_id = if trimmed.is_empty() { None } else { Some(trimmed) };
    }
    oauth.scope = gdrive::GDRIVE_FULL_RW_SCOPE.to_string();
    if oauth.auth_source.is_none() {
        oauth.auth_source = Some("oauth".to_string());
    }
    match gdrive::save_oauth_state(&state.data_dir, &oauth) {
        Ok(()) => Json(json!({ "ok": true, "status": gdrive::status_for(&oauth) })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[derive(Debug, Default, Deserialize)]
struct OAuthStartQuery {
    mode: Option<String>,
}

async fn api_gdrive_oauth_start(
    State(state): State<GatewayState>,
    Query(q): Query<OAuthStartQuery>,
) -> Json<Value> {
    let oauth = gdrive::load_oauth_state(&state.data_dir);
    let prefer_android = q
        .mode
        .as_deref()
        .map(|m| m.eq_ignore_ascii_case("android") || m.eq_ignore_ascii_case("android_pkce"))
        .unwrap_or(false);
    match gdrive::build_pkce_oauth_start(&oauth, state.http_port, prefer_android) {
        Ok((url, sess)) => {
            let redirect_uri = sess.redirect_uri.clone();
            let is_android = sess.is_android_native;
            let nonce = sess.state_nonce.clone();
            state.pending_pkce.write().await.insert(nonce, sess);
            Json(json!({
                "ok": true,
                "auth_url": url,
                "redirect_uri": redirect_uri,
                "mode": if is_android { "android_pkce" } else { "loopback_pkce" },
                "scope": gdrive::GDRIVE_FULL_RW_SCOPE,
            }))
        }
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

#[derive(Debug, Deserialize)]
struct OAuthCallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

async fn api_gdrive_oauth_callback(
    State(state): State<GatewayState>,
    Query(q): Query<OAuthCallbackQuery>,
) -> (StatusCode, Html<String>) {
    if let Some(err) = q.error {
        return (
            StatusCode::BAD_REQUEST,
            Html(format!("<h2>Google Drive sign-in cancelled: {err}</h2>")),
        );
    }
    let Some(code) = q.code else {
        return (
            StatusCode::BAD_REQUEST,
            Html("<h2>Missing OAuth authorization code</h2>".into()),
        );
    };
    let pkce = if let Some(st) = q.state.as_deref() {
        state.pending_pkce.write().await.remove(st)
    } else {
        None
    };
    match gdrive::exchange_oauth_code_with_pkce(
        &state.http_client,
        &state.data_dir,
        &code,
        state.http_port,
        pkce.as_ref(),
    )
    .await
    {
        Ok(_) => {
            *state.drive_catalog_cache.write().await = None;
            if let Some(pw) = state.runtime_passphrase.read().await.clone() {
                let _ = run_vault_unlock_with_passphrase(&state, pw).await;
            }
            (
                StatusCode::OK,
                Html(format!(
                    "<!doctype html><html><body style='background:#060910;color:#e2e8f0;font-family:system-ui,sans-serif;padding:32px;text-align:center;'><h2>gx v{GX_VERSION}: Google Drive connected!</h2><p>Full Read/Write access is saved and your archive folder was discovered automatically. Return to the gx app now.</p></body></html>"
                )),
            )
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Html(format!("<h2>OAuth token exchange failed</h2><pre>{e}</pre>")),
        ),
    }
}

#[derive(Debug, Deserialize)]
struct ExchangePkceReq {
    code: String,
    state: Option<String>,
}

/// `POST /api/gdrive/oauth/exchange-pkce` — called by Android `MainActivity.onNewIntent` after
/// native Chrome Custom Tab redirects back with `?code=...&state=...` (ZERO `client_secret`!).
async fn api_gdrive_oauth_exchange_pkce(
    State(state): State<GatewayState>,
    Json(req): Json<ExchangePkceReq>,
) -> Json<Value> {
    if req.code.trim().is_empty() {
        return Json(json!({ "ok": false, "error": "missing authorization code" }));
    }
    let pkce = if let Some(st) = req.state.as_deref() {
        state.pending_pkce.write().await.remove(st)
    } else {
        // Fallback: use the single active PKCE session if only one is pending
        let mut map = state.pending_pkce.write().await;
        if map.len() == 1 {
            let k = map.keys().next().cloned().unwrap();
            map.remove(&k)
        } else {
            None
        }
    };
    match gdrive::exchange_oauth_code_with_pkce(
        &state.http_client,
        &state.data_dir,
        req.code.trim(),
        state.http_port,
        pkce.as_ref(),
    )
    .await
    {
        Ok(oauth) => {
            *state.drive_catalog_cache.write().await = None;
            let mut auto_reindexed = false;
            if let Some(pw) = state.runtime_passphrase.read().await.clone() {
                let reidx = run_vault_unlock_with_passphrase(&state, pw).await;
                auto_reindexed = reidx.get("verified").and_then(|v| v.as_bool()).unwrap_or(false);
            }
            Json(json!({
                "ok": true,
                "auto_reindexed": auto_reindexed,
                "status": gdrive::status_for(&oauth),
            }))
        }
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

async fn api_gdrive_oauth_clear(State(state): State<GatewayState>) -> Json<Value> {
    *state.drive_catalog_cache.write().await = None;
    match gdrive::clear_oauth_tokens(&state.data_dir) {
        Ok(()) => Json(json!({ "ok": true })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

async fn api_quest_status() -> Json<Value> {
    Json(json!({
        "ok": true,
        "default_addr": gx_core::DEFAULT_QUEST_ADB,
        "direct_on_device": true,
    }))
}

#[derive(Debug, Deserialize)]
struct QuestConnectReq {
    addr: Option<String>,
}

async fn api_quest_connect(Json(req): Json<QuestConnectReq>) -> Json<Value> {
    let res = quest_adb::connect_and_probe(req.addr.as_deref().unwrap_or("")).await;
    Json(json!({
        "ok": res.ok,
        "reachable": res.ok,
        "target_addr": res.target_addr,
        "stdout": res.stdout,
        "stderr": res.stderr,
        "message": if res.ok {
            format!("Connected to Quest 3S at {}", res.target_addr)
        } else if !res.stderr.trim().is_empty() {
            res.stderr.trim().to_string()
        } else {
            format!("Quest 3S not reachable at {}", res.target_addr)
        },
    }))
}

async fn api_quest_apply(Json(req): Json<quest_adb::QuestTuningApplyRequest>) -> Json<Value> {
    let res = quest_adb::apply_tuning(&req).await;
    Json(json!({
        "ok": res.ok,
        "target_addr": res.target_addr,
        "commands_run": res.commands_run,
        "stdout": res.stdout,
        "stderr": res.stderr,
        "message": if res.ok {
            format!("Applied {} Quest 3S setting(s) to {}", res.commands_run.len(), res.target_addr)
        } else if !res.stderr.trim().is_empty() {
            res.stderr.trim().to_string()
        } else {
            "Could not apply Quest 3S settings — connect your headset first.".to_string()
        },
    }))
}

#[derive(Debug, Deserialize)]
struct QuestShellReq {
    addr: Option<String>,
    command: String,
}

async fn api_quest_shell(Json(req): Json<QuestShellReq>) -> Json<Value> {
    let res = quest_adb::run_shell(req.addr.as_deref().unwrap_or(""), &req.command).await;
    Json(json!(res))
}

#[derive(Debug, Deserialize)]
struct QuestAppsQuery {
    addr: Option<String>,
}

async fn api_quest_apps(Query(q): Query<QuestAppsQuery>) -> Json<Value> {
    match quest_adb::list_installed_packages(q.addr.as_deref().unwrap_or("")).await {
        Ok(pkgs) => {
            let apps: Vec<Value> = pkgs
                .into_iter()
                .map(|pkg| {
                    let label = PORT_REGISTRY
                        .iter()
                        .find(|r| r.android_package == Some(pkg.as_str()))
                        .map(|r| r.display_name.to_string())
                        .unwrap_or_else(|| pkg.rsplit('.').next().unwrap_or(&pkg).to_string());
                    json!({
                        "packageName": pkg,
                        "label": label,
                        "version": "",
                        "sizeBytes": 0,
                        "launchable": true,
                    })
                })
                .collect();
            Json(json!({ "ok": true, "apps": apps }))
        }
        Err(e) => Json(json!({ "ok": false, "apps": [], "error": e })),
    }
}

#[derive(Debug, Deserialize)]
struct QuestInstallReq {
    addr: Option<String>,
    apk_path: String,
}

async fn api_quest_install(Json(req): Json<QuestInstallReq>) -> Json<Value> {
    let p = Path::new(&req.apk_path);
    if !p.is_file() {
        return Json(json!({ "ok": false, "error": format!("APK file not found: {}", req.apk_path) }));
    }
    let res = quest_adb::install_apk_over_adb(req.addr.as_deref().unwrap_or(""), &req.apk_path).await;
    Json(json!(res))
}

async fn api_ai_status(State(state): State<GatewayState>) -> Json<Value> {
    let ai = state.ai_cfg.read().await;
    Json(json!({
        "ok": true,
        "enabled": ai.is_enabled(),
        "config": *ai,
    }))
}

async fn api_ai_config(
    State(state): State<GatewayState>,
    Json(cfg): Json<AiConfig>,
) -> Json<Value> {
    let mut guard = state.ai_cfg.write().await;
    *guard = cfg.clone();
    Json(json!({
        "ok": true,
        "enabled": guard.is_enabled(),
        "config": *guard,
    }))
}

pub fn default_bind_addr(port: Option<u16>) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port.unwrap_or(DAEMON_DEFAULT_PORT)))
}

/// Serve the Axum gateway until `shutdown_rx` signals (used by in-process Android JNI `libgxmesh.so`
/// so storage-root restarts cleanly close & rebind `127.0.0.1:8780` without spawning subprocesses).
pub async fn serve_with_shutdown(
    state: GatewayState,
    bind: SocketAddr,
    shutdown_rx: tokio::sync::oneshot::Receiver<()>,
) -> Result<(), String> {
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .map_err(|e| format!("failed binding {bind}: {e}"))?;
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = shutdown_rx.await;
        })
        .await
        .map_err(|e| format!("gateway serve error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    async fn json_get(app: &Router, uri: &str) -> Value {
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&bytes).unwrap()
    }

    async fn json_post(app: &Router, uri: &str, payload: Value) -> Value {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(uri)
                    .header("content-type", "application/json")
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn standalone_gateway_zero_shadow_zero_ai_quest_vr_and_2s2h_backup_flow() {
        let base = std::env::temp_dir().join(format!("gx_gw_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let data_dir = base.join("data");
        let vault_root = base.join("vault");
        let sdcard = base.join("sdcard");

        // Simulate real /2S2H/ port data folder with .o2r + save!
        let dir_2s2h = sdcard.join("2S2H");
        fs::create_dir_all(dir_2s2h.join("saves")).unwrap();
        fs::write(dir_2s2h.join("saves/file1.json"), b"{\"day\":1}").unwrap();
        fs::write(dir_2s2h.join("mm.o2r"), b"o2r-bytes").unwrap();

        // Drop a real local GameCube file under games/GMSE01/ to test Disc-ID <-> port-slug pairing!
        fs::create_dir_all(vault_root.join("games/GMSE01")).unwrap();
        fs::write(vault_root.join("games/GMSE01/SuperMarioSunshine.rvz"), b"rvz-sample-data").unwrap();

        let state = GatewayState::new(
            data_dir,
            vault_root.clone(),
            8780,
            "test-phone".into(),
            Some(sdcard.clone()),
        )
        .await
        .unwrap();
        let app = build_router(state);

        // 1. /api/info -> v0.9.5, standalone, zero Shadow, AI disabled, REAL OS disk space!
        let info = json_get(&app, "/api/info").await;
        assert_eq!(info["version"], gx_core::GX_VERSION);
        assert_eq!(info["standalone_on_device"], true);
        assert_eq!(info["shadow_required"], false);
        assert_eq!(info["ai_enabled"], false);
        assert!(info["disk_total_bytes"].as_u64().unwrap() > 0);
        assert!(info["disk_free_bytes"].as_u64().unwrap() > 0);
        assert_eq!(info["drive_canonical_root"], "gx/archive");
        assert_eq!(info["drive_ignored_prefix"], "gx/development");

        // 2. Strict Android vs Quest VR separation:
        //    - /api/games?os=android MUST exclude Quest VR-only titles (e.g. doom3, jedi-academy)
        //    - GMSE01 pairs with mario-sunshine -> pairing_status == "ready" with friendly title!
        let android_games = json_get(&app, "/api/games?os=android").await;
        let android_arr = android_games["games"].as_array().unwrap();
        assert!(!android_arr.iter().any(|g| g["id"] == "doom3" || g["id"] == "jedi-academy"));
        let sms = android_arr
            .iter()
            .find(|g| g["id"] == "mario-sunshine")
            .expect("GMSE01 should pair with mario-sunshine");
        assert_eq!(sms["title"], "Super Mario Sunshine");
        assert_eq!(sms["pairing_status"], "ready");
        assert_eq!(sms["has_game_file"], true);

        //    - /api/games?vr_mode=quest_vr -> returns all 15+ standalone Quest VR ports!
        let vr_games = json_get(&app, "/api/games?vr_mode=quest_vr").await;
        assert!(vr_games["count"].as_u64().unwrap() >= 14);

        // 2b. Custom cover art upload + Tier 1 local cache serve via /api/art/:game_id
        let mut fake_png = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        fake_png.extend_from_slice(&vec![7u8; 600]);
        let upload_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/art/GMSE01/upload")
                    .header("content-type", "image/png")
                    .body(Body::from(fake_png.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(upload_resp.status(), StatusCode::OK);
        let art_resp = app
            .clone()
            .oneshot(Request::builder().uri("/api/art/mario-sunshine").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(art_resp.status(), StatusCode::OK);
        assert_eq!(art_resp.headers().get(header::CONTENT_TYPE).unwrap(), "image/png");
        assert_eq!(art_resp.into_body().collect().await.unwrap().to_bytes().len(), fake_png.len());

        // 3. /api/saves/zelda-mm/scan -> finds real /2S2H/ folder with 1 .o2r + 1 save!
        let scan = json_get(&app, "/api/saves/zelda-mm/scan?port_id=2ship2harkinian&os=android").await;
        assert_eq!(scan["ok"], true);
        assert_eq!(scan["scan"]["assets"].as_array().unwrap().len(), 1);
        assert_eq!(scan["scan"]["saves_and_configs"].as_array().unwrap().len(), 1);

        // 4. POST /api/profiles/backup -> backs up unencrypted into saves/zelda-mm/android/
        let bak = json_post(
            &app,
            "/api/profiles/backup",
            json!({ "game_id": "zelda-mm", "port_id": "2ship2harkinian", "os": "android" }),
        )
        .await;
        assert_eq!(bak["ok"], true);
        assert_eq!(bak["assets_backed_up"], 1);
        assert_eq!(bak["saves_backed_up"], 1);

        // 5. Files tab allows safe delete on /2S2H/ (`can_delete: true`)!
        let files = json_get(
            &app,
            &format!("/api/files?path={}", dir_2s2h.display()),
        )
        .await;
        assert_eq!(files["ok"], true);
        assert!(files["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["can_delete"] == true));

        // 6. /api/received reports true recursive size including nested saves/!
        let recv = json_get(&app, "/api/received").await;
        assert!(recv["total_bytes"].as_u64().unwrap() > 0);

        // 7. /deck and /quest serve the full compiled single-file React 19 UI (>100 KB, offline-safe)!
        for route in ["/deck", "/quest"] {
            let resp = app
                .clone()
                .oneshot(Request::builder().uri(route).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
            let html = String::from_utf8(
                resp.into_body().collect().await.unwrap().to_bytes().to_vec(),
            )
            .unwrap();
            assert!(html.len() > 100_000, "embedded UI too small on {route}");
            assert!(html.contains(&format!("gx v{}", gx_core::GX_VERSION)), "missing version title on {route}");
        }

        let _ = fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn gateway_falls_back_to_writable_data_dir_when_vault_root_unwritable() {
        let base = std::env::temp_dir().join(format!("gx_gw_fallback_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        // A regular file path cannot be opened as a vault directory, simulating EACCES/ENOTDIR on Android before MANAGE_EXTERNAL_STORAGE.
        let blocked_vault = base.join("blocked_vault_target");
        fs::write(&blocked_vault, b"not-a-dir").unwrap();
        let data_dir = base.join("data");

        let state = GatewayState::new(
            data_dir.clone(),
            blocked_vault,
            8780,
            "phone".into(),
            None,
        )
        .await
        .expect("gateway must fall back instead of failing to bind :8780");
        assert!(state.storage_fallback);
        assert_eq!(state.vault_root, data_dir.join("vault"));

        let _ = fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn build_21_real_streaming_download_rclone_import_and_staging_cleanup() {
        let base = std::env::temp_dir().join(format!("gx_gw_b21_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let data_dir = base.join("data");
        let vault_root = base.join("vault");

        let state = GatewayState::new(
            data_dir.clone(),
            vault_root.clone(),
            8780,
            "b21-phone".into(),
            None,
        )
        .await
        .unwrap();
        let app = build_router(state.clone());

        // 1. Start a real local mock HTTP server serving a 512 KiB APK payload
        let payload = Arc::new(vec![0x50u8; 512 * 1024]); // 'PK...' style bytes
        let expected_hash = blake3::hash(&payload).to_hex().to_string();
        let p_clone = payload.clone();
        let mock_app = Router::new().route(
            "/2s2h-test.apk",
            get(move || {
                let body = (*p_clone).clone();
                async move {
                    (
                        [
                            (header::CONTENT_TYPE, "application/vnd.android.package-archive"),
                            (header::CONTENT_LENGTH, "524288"),
                        ],
                        body,
                    )
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, mock_app).await;
        });

        // 2. Trigger POST /api/download/port with direct_url -> streams real bytes to disk!
        let dl = json_post(
            &app,
            "/api/download/port",
            json!({
                "port_id": "2ship2harkinian",
                "game_id": "zelda-mm",
                "os": "android",
                "direct_url": format!("http://{addr}/2s2h-test.apk"),
                "filename": "2s2h-test.apk"
            }),
        )
        .await;
        assert_eq!(dl["ok"], true, "download start failed: {dl}");
        let job_id = dl["job_id"].as_str().unwrap().to_string();

        // Poll /api/jobs until completed (should finish in <1s locally)
        let mut completed_job: Option<Value> = None;
        for _ in 0..80 {
            let jobs = json_get(&app, "/api/jobs").await;
            if let Some(j) = jobs["jobs"]
                .as_array()
                .and_then(|arr| arr.iter().find(|x| x["job_id"] == job_id))
            {
                if j["status"] == "completed" {
                    completed_job = Some(j.clone());
                    break;
                }
                assert_ne!(j["status"], "failed", "download failed: {j}");
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let job = completed_job.expect("streaming download job did not complete in time");
        assert_eq!(job["blake3_hash"], expected_hash);
        let out_path = PathBuf::from(job["output_path"].as_str().unwrap());
        assert!(out_path.is_file(), "downloaded APK missing at {}", out_path.display());
        assert_eq!(fs::metadata(&out_path).unwrap().len(), 524_288);

        // /api/games should now recognize the local port APK!
        let games = json_get(&app, "/api/games?os=android").await;
        let mm = games["games"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["id"] == "zelda-mm")
            .unwrap();
        let port0 = mm["linked_ports"]
            .as_array()
            .and_then(|arr| arr.iter().find(|p| p["port_id"] == "2ship2harkinian"))
            .expect("2ship2harkinian port entry missing");
        assert_eq!(port0["downloaded"], true);
        assert!(port0["local_apk_path"].as_str().unwrap().ends_with("2s2h-test.apk"));

        srv_handle.abort();

        // 3. POST /api/gdrive/rclone/import -> parses INI rclone.conf and persists on disk with fsync!
        let rclone_sample = r#"
[gdrive]
type = drive
scope = drive
client_id = test-client-123.apps.googleusercontent.com
root_folder_id = 1TestArchiveFolderId
token = {"access_token":"sample-tok-a","token_type":"Bearer","refresh_token":"sample-ref-b","expiry":"2099-01-01T00:00:00Z"}
"#;
        let imp = json_post(
            &app,
            "/api/gdrive/rclone/import",
            json!({ "rclone_conf": rclone_sample }),
        )
        .await;
        assert_eq!(imp["ok"], true, "rclone import failed: {imp}");
        assert_eq!(imp["remote_name"], "gdrive");

        // Reload state from disk and verify status reflects saved rclone import across restarts
        let reloaded = gdrive::load_oauth_state(&data_dir);
        assert_eq!(reloaded.remote_name.as_deref(), Some("gdrive"));
        assert_eq!(reloaded.auth_source.as_deref(), Some("rclone_conf"));
        assert_eq!(reloaded.root_folder_id.as_deref(), Some("1TestArchiveFolderId"));
        assert_eq!(reloaded.refresh_token.as_deref(), Some("sample-ref-b"));

        let st = json_get(&app, "/api/gdrive/status").await;
        assert_eq!(st["signed_in"], true);
        assert_eq!(st["remote_name"], "gdrive");
        assert_eq!(st["client_id"], "test-client-123.apps.googleusercontent.com");

        // 4. Runtime vault passphrase stays in RAM only + clean-staging removes orphaned .part files
        let pp = json_post(&app, "/api/vault/passphrase", json!({ "passphrase": "unit-test-pw" })).await;
        assert_eq!(pp["unlocked"], true);
        let pp_st = json_get(&app, "/api/vault/passphrase/status").await;
        assert_eq!(pp_st["unlocked"], true);

        let orphan_part = vault_root.join("games/orphaned.rvz.part");
        fs::create_dir_all(orphan_part.parent().unwrap()).unwrap();
        fs::write(&orphan_part, vec![1u8; 4096]).unwrap();
        let cleaned = json_post(&app, "/api/vault/clean-staging", json!({})).await;
        assert_eq!(cleaned["ok"], true);
        assert_eq!(cleaned["removed_count"], 1);
        assert_eq!(cleaned["freed_bytes"], 4096);
        assert!(!orphan_part.exists());

        let _ = fs::remove_dir_all(&base);
    }
}
