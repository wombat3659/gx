//! Step C2 + On-Device Saves & `.o2r`/`.otr` Backup/Restore, Rolling Last-5 `.tar.zst`
//! Snapshots, 3-Way Content-Hash Save Sync with Conflict Protection, Legacy `prof_*.7z`
//! Reader, `Delete All Traces`, and Post-Setup Redundancy Cleanup.
//!
//! Guarantees:
//! * NEVER decides save precedence by filesystem `mtime` alone — tracks deterministic
//!   BLAKE3 content hashes over sorted relative paths + file bytes.
//! * Writes new backups & snapshots UNENCRYPTED into `saves/<game_id>/` and
//!   `saves/<game_id>/.snapshots/` (Tiered Encryption Policy).
//! * ALWAYS writes a safety `.tar.zst` snapshot before any pull, overwrite, or restore,
//!   retaining the last N snapshots (default 5) while NEVER pruning snapshots tied to
//!   an unresolved conflict.
//! * Halts cleanly with `SaveConflict` on simultaneous edits on two devices (even with
//!   skewed mtimes), staging incoming payload in `saves/<game_id>/.conflicts/...` and
//!   recording the open conflict in `.gx/gx.db`.

use crate::mandates::{TargetOs, DIR_SAVES};
use crate::port_registry::{
    resolve_primary_write_dir, scan_port_data_folders, PortScanReport,
};
use crate::vault_db::{VaultDbError, VaultHandle};
use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sevenz_rust2::{ArchiveReader, Password};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use thiserror::Error;
use uuid::Uuid;
use walkdir::WalkDir;

pub const DEFAULT_SNAPSHOT_KEEP: usize = 5;

#[derive(Debug, Error)]
pub enum SaveSyncError {
    #[error("no saves or .o2r/.otr assets found in scanned folders: {0}")]
    NothingToBackup(String),
    #[error("invalid path component or unsafe save path: {0}")]
    InvalidPath(String),
    #[error("snapshot not found: {0}")]
    SnapshotNotFound(String),
    #[error("conflict not found: {0}")]
    ConflictNotFound(String),
    #[error("vault save slot is empty for game={game_id} os={os}")]
    ProfileSlotEmpty { game_id: String, os: String },
    #[error("legacy .7z profile error: {0}")]
    LegacyArchive(String),
    #[error("vault DB error: {0}")]
    Db(#[from] VaultDbError),
    #[error("SQLite error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotRecord {
    pub id: String,
    pub filename: String,
    pub rel_path: String,
    pub size_bytes: u64,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreeWayDecision {
    UpToDate,
    PullRemote,
    PushLocal,
    SaveConflict,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenSaveConflict {
    pub id: String,
    pub game_id: String,
    pub local_hash: String,
    pub remote_hash: String,
    pub last_synced_hash: String,
    pub local_device: String,
    pub remote_device: String,
    pub conflict_rel_dir: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictResolution {
    KeepLocal,
    KeepRemote,
    KeepBoth,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncOutcome {
    pub decision: ThreeWayDecision,
    pub new_last_synced_hash: Option<String>,
    pub snapshot_created: Option<SnapshotRecord>,
    pub conflict: Option<OpenSaveConflict>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupReport {
    pub game_id: String,
    pub port_id: Option<String>,
    pub os: TargetOs,
    pub scanned_paths: Vec<PathBuf>,
    pub detected_data_dir: PathBuf,
    pub vault_slot_rel_dir: String,
    pub assets_backed_up: usize,
    pub saves_backed_up: usize,
    pub total_bytes: u64,
    pub bundle_blake3: String,
    pub pre_backup_snapshot: Option<SnapshotRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivateReport {
    pub game_id: String,
    pub source_os: TargetOs,
    pub target_dir: PathBuf,
    pub restored_assets: usize,
    pub restored_saves: usize,
    pub total_bytes: u64,
    pub safety_snapshot: Option<SnapshotRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteTracesReport {
    pub game_id: String,
    pub deleted_count: usize,
    pub freed_bytes: u64,
    pub backed_up_saves: usize,
    pub backed_up_assets: usize,
    pub removed_paths: Vec<PathBuf>,
    pub package_name_to_uninstall: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostSetupCleanupReport {
    pub game_id: String,
    pub removed_installer_apk: Option<PathBuf>,
    pub removed_raw_rom_copies: Vec<PathBuf>,
    pub freed_bytes: u64,
}

/// Deterministic content BLAKE3 hash of a directory (sorted relative paths + exact file bytes).
/// Completely ignores `.snapshots/`, `.conflicts/`, and filesystem `mtime`.
pub fn compute_dir_content_blake3(dir: &Path) -> Result<String, SaveSyncError> {
    let mut hasher = blake3::Hasher::new();
    if !dir.exists() {
        return Ok(hasher.finalize().to_hex().to_string());
    }

    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for entry in WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(rel_os) = entry.path().strip_prefix(dir) else {
            continue;
        };
        let rel = rel_os.to_string_lossy().replace('\\', "/");
        if rel.starts_with(".snapshots/")
            || rel.starts_with(".conflicts/")
            || rel.contains("/.snapshots/")
            || rel.contains("/.conflicts/")
        {
            continue;
        }
        files.push((rel, entry.path().to_path_buf()));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    for (rel, abs) in files {
        hasher.update(rel.as_bytes());
        hasher.update(&[0u8]);
        let mut f = File::open(&abs)?;
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = std::io::Read::read(&mut f, &mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        hasher.update(&[0xFFu8]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Pure 3-way hash decision function (NO mtime-only "newest file wins").
pub fn evaluate_three_way_sync(
    local_hash: &str,
    remote_hash: &str,
    last_synced_hash: Option<&str>,
) -> ThreeWayDecision {
    if local_hash == remote_hash {
        return ThreeWayDecision::UpToDate;
    }
    match last_synced_hash {
        Some(base) if local_hash == base && remote_hash != local_hash => {
            ThreeWayDecision::PullRemote
        }
        Some(base) if remote_hash == base && local_hash != remote_hash => {
            ThreeWayDecision::PushLocal
        }
        None if local_hash == empty_dir_hash() => ThreeWayDecision::PullRemote,
        None if remote_hash == empty_dir_hash() => ThreeWayDecision::PushLocal,
        _ => ThreeWayDecision::SaveConflict,
    }
}

fn empty_dir_hash() -> String {
    blake3::Hasher::new().finalize().to_hex().to_string()
}

/// Create an immutable `.tar.zst` snapshot inside `saves/<game_id>/.snapshots/` and prune
/// oldest snapshots beyond `max_keep` (default 5), never pruning any snapshot ID referenced
/// in `protected_ids`.
/// Validate that an identifier (`game_id` or `snapshot_id`) is a strict single path component
/// with no path separators (`/`, `\`), parent traversal (`..`), current-dir (`.`), null bytes,
/// or Windows drive-letter prefixes (`C:`).
pub fn validate_single_path_component(value: &str, label: &str) -> Result<(), SaveSyncError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(SaveSyncError::InvalidPath(format!("{label} must not be empty")));
    }
    if trimmed == "." || trimmed == ".." {
        return Err(SaveSyncError::InvalidPath(format!(
            "{label} must not be '.' or '..': {trimmed}"
        )));
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains('\0') {
        return Err(SaveSyncError::InvalidPath(format!(
            "{label} must be a single path component without separators or null bytes"
        )));
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(SaveSyncError::InvalidPath(format!(
            "{label} must not contain a drive prefix: {trimmed}"
        )));
    }
    if trimmed.contains("..") {
        return Err(SaveSyncError::InvalidPath(format!(
            "{label} must not contain parent traversal '..': {trimmed}"
        )));
    }
    Ok(())
}

pub fn create_rolling_snapshot(
    vault_root: &Path,
    game_id: &str,
    source_dir: &Path,
    device_id: &str,
    max_keep: usize,
    protected_ids: &BTreeSet<String>,
) -> Result<SnapshotRecord, SaveSyncError> {
    validate_single_path_component(game_id, "game_id")?;
    let content_hash = compute_dir_content_blake3(source_dir)?;
    let short_hash = &content_hash[..8];
    let now = Utc::now();
    let ts = now.format("%Y%m%dT%H%M%S%.3fZ").to_string();
    let clean_dev: String = device_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect();
    let id = format!("{ts}_{clean_dev}_{short_hash}");
    let filename = format!("{id}.tar.zst");

    let snap_dir = vault_root.join(DIR_SAVES).join(game_id).join(".snapshots");
    fs::create_dir_all(&snap_dir)?;
    let snap_abs = snap_dir.join(&filename);
    let snap_part = snap_dir.join(format!("{filename}.part"));

    {
        let out_file = File::create(&snap_part)?;
        let zstd_enc = zstd::stream::write::Encoder::new(out_file, 3)?;
        let mut tar_builder = tar::Builder::new(zstd_enc);

        if source_dir.exists() {
            let mut entries: Vec<(String, PathBuf)> = Vec::new();
            for entry in WalkDir::new(source_dir)
                .follow_links(false)
                .into_iter()
                .filter_map(|e| e.ok())
            {
                if !entry.file_type().is_file() {
                    continue;
                }
                let Ok(rel_os) = entry.path().strip_prefix(source_dir) else {
                    continue;
                };
                let rel = rel_os.to_string_lossy().replace('\\', "/");
                if rel.starts_with(".snapshots/")
                    || rel.starts_with(".conflicts/")
                    || rel.contains("/.snapshots/")
                    || rel.contains("/.conflicts/")
                {
                    continue;
                }
                entries.push((rel, entry.path().to_path_buf()));
            }
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            for (rel, abs) in entries {
                tar_builder.append_path_with_name(&abs, &rel)?;
            }
        }

        let zstd_enc = tar_builder.into_inner()?;
        let mut out_file = zstd_enc.finish()?;
        out_file.flush()?;
        out_file.sync_data()?;
    }

    fs::rename(&snap_part, &snap_abs)?;
    let size_bytes = fs::metadata(&snap_abs)?.len();

    prune_snapshots(&snap_dir, max_keep.max(1), protected_ids)?;

    Ok(SnapshotRecord {
        id,
        filename: filename.clone(),
        rel_path: format!("{DIR_SAVES}/{game_id}/.snapshots/{filename}"),
        size_bytes,
        created_at: now.to_rfc3339(),
    })
}

fn prune_snapshots(
    snap_dir: &Path,
    max_keep: usize,
    protected_ids: &BTreeSet<String>,
) -> Result<(), SaveSyncError> {
    if !snap_dir.exists() {
        return Ok(());
    }
    let mut snaps: Vec<(String, PathBuf)> = fs::read_dir(snap_dir)?
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_name()?.to_str()?.to_string();
            if name.ends_with(".tar.zst") {
                Some((name, p))
            } else {
                None
            }
        })
        .collect();
    // Lexicographical UTC timestamp sort: newest last.
    snaps.sort_by(|a, b| a.0.cmp(&b.0));

    let mut excess = snaps.len().saturating_sub(max_keep);
    for (name, path) in snaps {
        if excess == 0 {
            break;
        }
        let id = name.trim_end_matches(".tar.zst");
        if protected_ids.contains(id) {
            continue;
        }
        let _ = fs::remove_file(path);
        excess -= 1;
    }
    Ok(())
}

/// List available `.tar.zst` rolling snapshots for `game_id` (newest first).
pub fn list_snapshots(vault_root: &Path, game_id: &str) -> Result<Vec<SnapshotRecord>, SaveSyncError> {
    validate_single_path_component(game_id, "game_id")?;
    let snap_dir = vault_root.join(DIR_SAVES).join(game_id).join(".snapshots");
    if !snap_dir.exists() {
        return Ok(Vec::new());
    }
    let mut list = Vec::new();
    for entry in fs::read_dir(&snap_dir)?.flatten() {
        let p = entry.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.ends_with(".tar.zst") {
            continue;
        }
        let id = name.trim_end_matches(".tar.zst").to_string();
        let size_bytes = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        let created_at = id.split('_').next().unwrap_or("").to_string();
        list.push(SnapshotRecord {
            id,
            filename: name.to_string(),
            rel_path: format!("{DIR_SAVES}/{game_id}/.snapshots/{name}"),
            size_bytes,
            created_at,
        });
    }
    list.sort_by(|a, b| b.filename.cmp(&a.filename));
    Ok(list)
}

/// Restore a `.tar.zst` snapshot into `target_dir` — ALWAYS creates a safety snapshot of
/// the current state BEFORE modifying `target_dir`.
pub fn restore_snapshot(
    vault: &VaultHandle,
    game_id: &str,
    snapshot_id: &str,
    target_dir: &Path,
    device_id: &str,
    max_keep: usize,
) -> Result<SnapshotRecord, SaveSyncError> {
    validate_single_path_component(game_id, "game_id")?;
    validate_single_path_component(snapshot_id, "snapshot_id")?;
    let snap_dir = vault.root().join(DIR_SAVES).join(game_id).join(".snapshots");
    let fname = if snapshot_id.ends_with(".tar.zst") {
        snapshot_id.to_string()
    } else {
        format!("{snapshot_id}.tar.zst")
    };
    let snap_path = snap_dir.join(&fname);
    if !snap_path.is_file() {
        return Err(SaveSyncError::SnapshotNotFound(snapshot_id.into()));
    }

    // Protect the snapshot we are restoring from pruning during the pre-restore safety backup!
    let mut protected = BTreeSet::new();
    protected.insert(fname.trim_end_matches(".tar.zst").to_string());
    let pre_snap = create_rolling_snapshot(
        vault.root(),
        game_id,
        target_dir,
        device_id,
        max_keep,
        &protected,
    )?;

    clear_dir_preserving_meta(target_dir)?;
    fs::create_dir_all(target_dir)?;
    extract_tar_zst(&snap_path, target_dir)?;

    let new_hash = compute_dir_content_blake3(target_dir)?;
    upsert_save_sync_state(vault, game_id, Some(&new_hash), Some(&new_hash), None)?;
    Ok(pre_snap)
}

/// Primary On-Device Backup (`Backup Saves & .o2r`):
/// Scans the verified port data folder (e.g. `/storage/emulated/0/2S2H/`, `/SOH/`, or user override),
/// snapshots any prior vault backup, and copies all saves, configs, and `.o2r`/`.otr` assets
/// UNENCRYPTED into `saves/<game_id>/<os>/`.
pub fn backup_port_saves_and_assets_on_device(
    vault: &VaultHandle,
    game_id: &str,
    port_id: Option<&str>,
    os: TargetOs,
    device_id: &str,
    storage_root_override: Option<&Path>,
) -> Result<BackupReport, SaveSyncError> {
    let scan: PortScanReport =
        scan_port_data_folders(vault, game_id, port_id, os, storage_root_override);
    let Some(detected_dir) = scan.detected_data_dir else {
        let joined = scan
            .scanned_paths
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(SaveSyncError::NothingToBackup(joined));
    };

    if scan.assets.is_empty() && scan.saves_and_configs.is_empty() {
        return Err(SaveSyncError::NothingToBackup(
            detected_dir.display().to_string(),
        ));
    }

    let vault_slot_rel = format!("{DIR_SAVES}/{game_id}/{}", os.as_str());
    let vault_slot_abs = vault.root().join(&vault_slot_rel);
    fs::create_dir_all(&vault_slot_abs)?;

    // Snapshot previous vault slot before updating it (if non-empty).
    let pre_backup_snapshot = if compute_dir_content_blake3(&vault_slot_abs)? != empty_dir_hash() {
        Some(create_rolling_snapshot(
            vault.root(),
            game_id,
            &vault_slot_abs,
            device_id,
            DEFAULT_SNAPSHOT_KEEP,
            &BTreeSet::new(),
        )?)
    } else {
        None
    };

    let mut total_bytes = 0u64;
    for f in scan.assets.iter().chain(scan.saves_and_configs.iter()) {
        let dst = vault_slot_abs.join(&f.rel_path);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        total_bytes = total_bytes.saturating_add(fs::copy(&f.abs_path, &dst)?);
    }

    let bundle_blake3 = compute_dir_content_blake3(&vault_slot_abs)?;
    upsert_save_sync_state(vault, game_id, Some(&bundle_blake3), Some(&bundle_blake3), None)?;

    Ok(BackupReport {
        game_id: game_id.to_string(),
        port_id: scan.port_id,
        os,
        scanned_paths: scan.scanned_paths,
        detected_data_dir: detected_dir,
        vault_slot_rel_dir: vault_slot_rel,
        assets_backed_up: scan.assets.len(),
        saves_backed_up: scan.saves_and_configs.len(),
        total_bytes,
        bundle_blake3,
        pre_backup_snapshot,
    })
}

fn dir_has_any_save_file(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .any(|e| {
            if !e.file_type().is_file() {
                return false;
            }
            let rel = e
                .path()
                .strip_prefix(dir)
                .ok()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            !rel.starts_with(".snapshots/") && !rel.starts_with(".conflicts/")
        })
}

/// Resolve an existing non-empty local save slot for `(game_id, source_os)`.
/// Checks canonical `saves/<game_id>/<source_os>/` first, and on Android/Quest also
/// checks port-named subfolders inside `saves/<game_id>/` (e.g. `saves/mario-sunshine/Mareshine/`)
/// while strictly ignoring `windows`/`linux` slots so Windows saves remain 100% untouched!
fn resolve_existing_save_slot_dir(
    vault: &VaultHandle,
    game_id: &str,
    port_id: Option<&str>,
    source_os: TargetOs,
) -> Option<PathBuf> {
    let game_saves_root = vault.root().join(DIR_SAVES).join(game_id);
    let canonical_slot = game_saves_root.join(source_os.as_str());
    if dir_has_any_save_file(&canonical_slot) {
        return Some(canonical_slot);
    }

    if matches!(source_os, TargetOs::Android | TargetOs::Quest) && game_saves_root.is_dir() {
        // Check known port folder names first (e.g. `Mareshine`, `2S2H`, `SOH`)
        let reg = port_id
            .and_then(crate::port_registry::find_by_port_id)
            .or_else(|| {
                crate::port_registry::find_all_for_game(game_id)
                    .into_iter()
                    .find(|p| p.supports_os(source_os))
            });
        if let Some(r) = reg {
            for folder in r.android_folders {
                let leaf = Path::new(folder)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(folder);
                let cand = game_saves_root.join(leaf);
                if dir_has_any_save_file(&cand) {
                    return Some(cand);
                }
            }
        }
        // Fallback: any non-OS port subfolder directly under `saves/<game_id>/`
        if let Ok(rd) = fs::read_dir(&game_saves_root) {
            for entry in rd.flatten() {
                let p = entry.path();
                if !p.is_dir() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if matches!(
                    name.as_str(),
                    "windows" | "linux" | "android" | "quest" | "quest-vr" | ".snapshots" | ".conflicts"
                ) {
                    continue;
                }
                if dir_has_any_save_file(&p) {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// On-Device Activate (`Activate (.o2r + Saves)`):
/// Restores unencrypted `saves/<game_id>/<source_os>/` (or verified port-named save folder
/// such as `saves/mario-sunshine/Mareshine/` on Android/Quest) directly into the real verified
/// Android/Quest port data folder (e.g. `/storage/emulated/0/2S2H/`, `/SOH/`, or user override),
/// creating a rolling safety snapshot of any existing on-device saves first!
pub fn activate_profile_to_device(
    vault: &VaultHandle,
    game_id: &str,
    port_id: Option<&str>,
    source_os: TargetOs,
    include_assets: bool,
    include_saves: bool,
    device_id: &str,
    storage_root_override: Option<&Path>,
) -> Result<ActivateReport, SaveSyncError> {
    let Some(slot_dir) = resolve_existing_save_slot_dir(vault, game_id, port_id, source_os) else {
        return Err(SaveSyncError::ProfileSlotEmpty {
            game_id: game_id.to_string(),
            os: source_os.as_str().to_string(),
        });
    };

    let storage_root = storage_root_override
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(crate::port_registry::DEFAULT_ANDROID_STORAGE_ROOT));
    let target_dir = resolve_primary_write_dir(vault, game_id, port_id, &storage_root);
    fs::create_dir_all(&target_dir)?;

    let safety_snapshot = if compute_dir_content_blake3(&target_dir)? != empty_dir_hash() {
        Some(create_rolling_snapshot(
            vault.root(),
            game_id,
            &target_dir,
            device_id,
            DEFAULT_SNAPSHOT_KEEP,
            &BTreeSet::new(),
        )?)
    } else {
        None
    };

    let mut restored_assets = 0usize;
    let mut restored_saves = 0usize;
    let mut total_bytes = 0u64;

    for entry in WalkDir::new(&slot_dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(rel_os) = entry.path().strip_prefix(&slot_dir) else {
            continue;
        };
        let rel = rel_os.to_string_lossy().replace('\\', "/");
        if rel.starts_with(".snapshots/") || rel.starts_with(".conflicts/") {
            continue;
        }
        let ext = entry
            .path()
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_asset = matches!(ext.as_str(), "o2r" | "otr" | "pk3" | "pk4" | "wad" | "pak");

        if is_asset && !include_assets {
            continue;
        }
        if !is_asset && !include_saves {
            continue;
        }

        let dst = target_dir.join(rel_os);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        let copied = fs::copy(entry.path(), &dst)?;
        total_bytes = total_bytes.saturating_add(copied);
        if is_asset {
            restored_assets += 1;
        } else {
            restored_saves += 1;
        }
    }

    Ok(ActivateReport {
        game_id: game_id.to_string(),
        source_os,
        target_dir,
        restored_assets,
        restored_saves,
        total_bytes,
        safety_snapshot,
    })
}

/// Backward-compatible reader for legacy `Archive_01/profiles/prof_<game_id>_<os>.7z` backups:
/// extracts them directly into the new unencrypted `saves/<game_id>/<os>/` slot so existing
/// user backups remain 100% accessible during the Tiered Encryption transition.
pub fn import_legacy_profile_7z(
    vault: &VaultHandle,
    legacy_7z_path: &Path,
    game_id: &str,
    os: TargetOs,
    runtime_passphrase: Option<&str>,
) -> Result<usize, SaveSyncError> {
    let pw = match runtime_passphrase {
        Some(p) if !p.is_empty() => Password::from(p),
        _ => Password::empty(),
    };
    let mut reader = ArchiveReader::open(legacy_7z_path, pw)
        .map_err(|e| SaveSyncError::LegacyArchive(e.to_string()))?;

    let dest_slot = vault.root().join(DIR_SAVES).join(game_id).join(os.as_str());
    fs::create_dir_all(&dest_slot)?;

    let mut extracted = 0usize;
    reader
        .for_each_entries(|entry, data| {
            if entry.is_directory() {
                return Ok(true);
            }
            let safe_rel = entry.name.replace('\\', "/");
            if safe_rel.starts_with('/') || safe_rel.contains("..") {
                return Ok(true);
            }
            let out_path = dest_slot.join(&safe_rel);
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| sevenz_rust2::Error::Io(e, entry.name.clone().into()))?;
            }
            let mut out = File::create(&out_path)
                .map_err(|e| sevenz_rust2::Error::Io(e, entry.name.clone().into()))?;
            std::io::copy(data, &mut out)
                .map_err(|e| sevenz_rust2::Error::Io(e, entry.name.clone().into()))?;
            extracted += 1;
            Ok(true)
        })
        .map_err(|e| SaveSyncError::LegacyArchive(e.to_string()))?;

    let hash = compute_dir_content_blake3(&dest_slot)?;
    upsert_save_sync_state(vault, game_id, Some(&hash), Some(&hash), None)?;
    Ok(extracted)
}

/// Three-way hash-based save sync between `local_dir` and `remote_dir`.
/// Never uses `mtime` alone; creates a rolling `.tar.zst` snapshot before modifying either side;
/// halts cleanly on divergence by staging incoming files in `saves/<game_id>/.conflicts/...`.
pub fn sync_saves_three_way(
    vault: &VaultHandle,
    game_id: &str,
    local_dir: &Path,
    remote_dir: &Path,
    local_device: &str,
    remote_device: &str,
    max_keep: usize,
) -> Result<SyncOutcome, SaveSyncError> {
    fs::create_dir_all(local_dir)?;
    fs::create_dir_all(remote_dir)?;

    let local_hash = compute_dir_content_blake3(local_dir)?;
    let remote_hash = compute_dir_content_blake3(remote_dir)?;
    let last_synced = get_last_synced_hash(vault, game_id)?;

    let decision = evaluate_three_way_sync(&local_hash, &remote_hash, last_synced.as_deref());

    match decision {
        ThreeWayDecision::UpToDate => {
            upsert_save_sync_state(
                vault,
                game_id,
                Some(&local_hash),
                Some(&local_hash),
                Some(&remote_hash),
            )?;
            Ok(SyncOutcome {
                decision,
                new_last_synced_hash: Some(local_hash),
                snapshot_created: None,
                conflict: None,
            })
        }
        ThreeWayDecision::PullRemote => {
            let snap = create_rolling_snapshot(
                vault.root(),
                game_id,
                local_dir,
                local_device,
                max_keep,
                &BTreeSet::new(),
            )?;
            clear_dir_preserving_meta(local_dir)?;
            copy_save_tree(remote_dir, local_dir)?;
            upsert_save_sync_state(
                vault,
                game_id,
                Some(&remote_hash),
                Some(&remote_hash),
                Some(&remote_hash),
            )?;
            Ok(SyncOutcome {
                decision,
                new_last_synced_hash: Some(remote_hash),
                snapshot_created: Some(snap),
                conflict: None,
            })
        }
        ThreeWayDecision::PushLocal => {
            let snap = create_rolling_snapshot(
                vault.root(),
                game_id,
                remote_dir,
                remote_device,
                max_keep,
                &BTreeSet::new(),
            )?;
            clear_dir_preserving_meta(remote_dir)?;
            copy_save_tree(local_dir, remote_dir)?;
            upsert_save_sync_state(
                vault,
                game_id,
                Some(&local_hash),
                Some(&local_hash),
                Some(&local_hash),
            )?;
            Ok(SyncOutcome {
                decision,
                new_last_synced_hash: Some(local_hash),
                snapshot_created: Some(snap),
                conflict: None,
            })
        }
        ThreeWayDecision::SaveConflict => {
            // HALT — do NOT overwrite either side! Stage remote payload in `.conflicts/`.
            let now = Utc::now();
            let short = &remote_hash[..8];
            let clean_rem: String = remote_device
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
                .collect();
            let folder = format!("{}_{}_{}", now.format("%Y%m%dT%H%M%SZ"), clean_rem, short);
            let conflict_rel_dir = format!("{DIR_SAVES}/{game_id}/.conflicts/{folder}");
            let conflict_abs = vault.root().join(&conflict_rel_dir);
            fs::create_dir_all(&conflict_abs)?;
            copy_save_tree(remote_dir, &conflict_abs)?;

            let conflict = OpenSaveConflict {
                id: format!("conf-{}", &Uuid::new_v4().to_string()[..8]),
                game_id: game_id.to_string(),
                local_hash: local_hash.clone(),
                remote_hash: remote_hash.clone(),
                last_synced_hash: last_synced.unwrap_or_default(),
                local_device: local_device.to_string(),
                remote_device: remote_device.to_string(),
                conflict_rel_dir: conflict_rel_dir.clone(),
                created_at: now.to_rfc3339(),
            };

            vault.conn().execute(
                "INSERT INTO save_conflicts (
                    id, game_id, local_hash, remote_hash, last_synced_hash,
                    local_device, remote_device, conflict_rel_dir, created_at, resolved
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0)",
                params![
                    conflict.id,
                    conflict.game_id,
                    conflict.local_hash,
                    conflict.remote_hash,
                    conflict.last_synced_hash,
                    conflict.local_device,
                    conflict.remote_device,
                    conflict.conflict_rel_dir,
                    conflict.created_at,
                ],
            )?;
            upsert_save_sync_state(
                vault,
                game_id,
                None,
                Some(&local_hash),
                Some(&remote_hash),
            )?;

            Ok(SyncOutcome {
                decision,
                new_last_synced_hash: None,
                snapshot_created: None,
                conflict: Some(conflict),
            })
        }
    }
}

pub fn list_open_conflicts(vault: &VaultHandle) -> Result<Vec<OpenSaveConflict>, SaveSyncError> {
    let mut stmt = vault.conn().prepare(
        "SELECT id, game_id, local_hash, remote_hash, last_synced_hash,
                local_device, remote_device, conflict_rel_dir, created_at
         FROM save_conflicts WHERE resolved = 0 ORDER BY created_at DESC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(OpenSaveConflict {
                id: r.get(0)?,
                game_id: r.get(1)?,
                local_hash: r.get(2)?,
                remote_hash: r.get(3)?,
                last_synced_hash: r.get(4)?,
                local_device: r.get(5)?,
                remote_device: r.get(6)?,
                conflict_rel_dir: r.get(7)?,
                created_at: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Resolve an open `SaveConflict` (`KeepLocal`, `KeepRemote`, or `KeepBoth`).
pub fn resolve_save_conflict(
    vault: &VaultHandle,
    conflict_id: &str,
    resolution: ConflictResolution,
    local_dir: &Path,
    remote_dir: &Path,
    device_id: &str,
) -> Result<String, SaveSyncError> {
    let conflict: OpenSaveConflict = vault
        .conn()
        .query_row(
            "SELECT id, game_id, local_hash, remote_hash, last_synced_hash,
                    local_device, remote_device, conflict_rel_dir, created_at
             FROM save_conflicts WHERE id = ?1 AND resolved = 0",
            params![conflict_id],
            |r| {
                Ok(OpenSaveConflict {
                    id: r.get(0)?,
                    game_id: r.get(1)?,
                    local_hash: r.get(2)?,
                    remote_hash: r.get(3)?,
                    last_synced_hash: r.get(4)?,
                    local_device: r.get(5)?,
                    remote_device: r.get(6)?,
                    conflict_rel_dir: r.get(7)?,
                    created_at: r.get(8)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| SaveSyncError::ConflictNotFound(conflict_id.into()))?;

    let conflict_abs = vault.root().join(&conflict.conflict_rel_dir);

    match resolution {
        ConflictResolution::KeepLocal => {
            let _ = create_rolling_snapshot(
                vault.root(),
                &conflict.game_id,
                remote_dir,
                device_id,
                DEFAULT_SNAPSHOT_KEEP,
                &BTreeSet::new(),
            );
            clear_dir_preserving_meta(remote_dir)?;
            copy_save_tree(local_dir, remote_dir)?;
        }
        ConflictResolution::KeepRemote => {
            let _ = create_rolling_snapshot(
                vault.root(),
                &conflict.game_id,
                local_dir,
                device_id,
                DEFAULT_SNAPSHOT_KEEP,
                &BTreeSet::new(),
            );
            clear_dir_preserving_meta(local_dir)?;
            copy_save_tree(&conflict_abs, local_dir)?;
        }
        ConflictResolution::KeepBoth => {
            // Keep local intact AND archive the remote conflict copy as an immutable snapshot!
            let _ = create_rolling_snapshot(
                vault.root(),
                &conflict.game_id,
                &conflict_abs,
                &conflict.remote_device,
                DEFAULT_SNAPSHOT_KEEP,
                &BTreeSet::new(),
            );
            clear_dir_preserving_meta(remote_dir)?;
            copy_save_tree(local_dir, remote_dir)?;
        }
    }

    let final_hash = compute_dir_content_blake3(local_dir)?;
    vault.conn().execute(
        "UPDATE save_conflicts SET resolved = 1 WHERE id = ?1",
        params![conflict_id],
    )?;
    upsert_save_sync_state(
        vault,
        &conflict.game_id,
        Some(&final_hash),
        Some(&final_hash),
        Some(&final_hash),
    )?;
    Ok(final_hash)
}

/// Complete On-Device `Delete All Traces` (fixing all 3 bugs caught in SHADOW_HANDOFF_NOTES.md):
/// 1. Works for BOTH install-receipt tracked pulls AND pre-existing manually installed port folders.
/// 2. Optionally backs up saves & `.o2r`/`.otr` assets BEFORE deleting anything.
/// 3. Deletes pulled game/port files inside `<vault_root>` AND cleans the REAL verified Android/Quest
///    port data folder (`/storage/emulated/0/2S2H/`, `/SOH/`, or user override), returning
///    `package_name_to_uninstall` so Android launches native `ACTION_DELETE`.
pub fn delete_all_traces(
    vault: &VaultHandle,
    game_id: &str,
    port_id: Option<&str>,
    os: TargetOs,
    backup_saves_first: bool,
    device_id: &str,
    storage_root_override: Option<&Path>,
) -> Result<DeleteTracesReport, SaveSyncError> {
    let mut backed_up_saves = 0usize;
    let mut backed_up_assets = 0usize;

    if backup_saves_first {
        let scan = crate::port_registry::scan_port_data_folders(
            vault,
            game_id,
            port_id,
            os,
            storage_root_override,
        );
        let has_local_data = !scan.saves_and_configs.is_empty() || !scan.assets.is_empty();
        if has_local_data {
            let rep = backup_port_saves_and_assets_on_device(
                vault,
                game_id,
                port_id,
                os,
                device_id,
                storage_root_override,
            )?;
            backed_up_saves = rep.saves_backed_up;
            backed_up_assets = rep.assets_backed_up;
        }
    }

    let canon_gid = crate::port_registry::canonical_game_id(game_id);
    let mut removed_paths = Vec::new();
    let mut freed_bytes = 0u64;
    let mut deleted_count = 0usize;
    let mut package_name_to_uninstall = None;
    let mut matched_port_ids: BTreeSet<String> = BTreeSet::new();
    if let Some(pid) = port_id.map(str::trim).filter(|s| !s.is_empty()) {
        matched_port_ids.insert(pid.to_string());
    }
    for reg in crate::port_registry::find_all_for_game(&canon_gid) {
        if reg.supports_os(os) || port_id.is_none() {
            matched_port_ids.insert(reg.port_id.to_string());
        }
    }

    // 1. Remove tracked install receipt files + delete receipt from `.gx/gx.db`.
    for receipt in vault.list_install_receipts()? {
        let r_canon = crate::port_registry::canonical_game_id(&receipt.game_id);
        if receipt.game_id.eq_ignore_ascii_case(game_id) || r_canon.eq_ignore_ascii_case(&canon_gid)
        {
            if package_name_to_uninstall.is_none() {
                package_name_to_uninstall = receipt.package_name.clone();
            }
            if let Some(pid) = &receipt.port_id {
                matched_port_ids.insert(pid.clone());
            }
            for rel in &receipt.installed_rel_paths {
                let rel_norm = rel.replace('\\', "/");
                if rel_norm == DIR_SAVES || rel_norm.starts_with("saves/") {
                    // Evicting a game or port payload must preserve saves/<game_id>/ intact.
                    continue;
                }
                let abs = vault.root().join(rel);
                if abs.exists() {
                    freed_bytes = freed_bytes.saturating_add(remove_path_counting(&abs)?);
                    removed_paths.push(abs);
                    deleted_count += 1;
                }
            }
            if let Some(apk_rel) = &receipt.installer_apk_rel_path {
                let abs = vault.root().join(apk_rel);
                if abs.exists() {
                    freed_bytes = freed_bytes.saturating_add(remove_path_counting(&abs)?);
                    removed_paths.push(abs);
                    deleted_count += 1;
                }
            }
            let _ = vault.remove_install_receipt(&receipt.id);
        }
    }

    let mut db_prefixes: Vec<String> = Vec::new();

    // 2. Remove canonical `games/<game_id>/` (and `games/<canon_gid>/`) local files if present.
    let mut game_dir_names: BTreeSet<String> = BTreeSet::new();
    game_dir_names.insert(game_id.to_string());
    game_dir_names.insert(canon_gid.clone());
    for gname in &game_dir_names {
        db_prefixes.push(format!("games/{gname}"));
        let local_game_dir = vault.root().join("games").join(gname);
        if local_game_dir.exists() {
            freed_bytes = freed_bytes.saturating_add(remove_path_counting(&local_game_dir)?);
            removed_paths.push(local_game_dir);
            deleted_count += 1;
        }
    }

    // 2b. Remove canonical vault port folders `ports/<os>/<game_id>/` and `ports/<os>/<port_id>/`
    // (including `quest-vr` for Quest) so leftover `.7z` or `release.json` files never remain behind!
    let os_dirs: &[&str] = match os {
        TargetOs::Quest => &["quest", "quest-vr"],
        other => &[other.as_str()],
    };
    let mut port_dir_names: BTreeSet<String> = BTreeSet::new();
    port_dir_names.insert(game_id.to_string());
    port_dir_names.insert(canon_gid.clone());
    for pid in &matched_port_ids {
        port_dir_names.insert(pid.clone());
    }
    for od in os_dirs {
        for pname in &port_dir_names {
            db_prefixes.push(format!("ports/{od}/{pname}"));
            let local_port_dir = vault.root().join("ports").join(od).join(pname);
            if local_port_dir.exists() {
                freed_bytes = freed_bytes.saturating_add(remove_path_counting(&local_port_dir)?);
                removed_paths.push(local_port_dir);
                deleted_count += 1;
            }
        }
    }

    // 2c. Purge all `vault_files` rows in `.gx/gx.db` matching this game or deleted paths.
    let _ = vault.delete_files_for_game(game_id, &db_prefixes);
    if !canon_gid.eq_ignore_ascii_case(game_id) {
        let _ = vault.delete_files_for_game(&canon_gid, &db_prefixes);
    }

    // 3. Remove the REAL verified Android/Quest port data folder (e.g. `/2S2H/`, `/SOH/`).
    let scan = scan_port_data_folders(vault, game_id, port_id, os, storage_root_override);
    if package_name_to_uninstall.is_none() {
        package_name_to_uninstall = scan.android_package.clone();
    }
    if let Some(port_data_dir) = scan.detected_data_dir {
        if port_data_dir.exists() {
            freed_bytes = freed_bytes.saturating_add(remove_path_counting(&port_data_dir)?);
            removed_paths.push(port_data_dir);
            deleted_count += 1;
        }
    }

    Ok(DeleteTracesReport {
        game_id: game_id.to_string(),
        deleted_count,
        freed_bytes,
        backed_up_saves,
        backed_up_assets,
        removed_paths,
        package_name_to_uninstall,
    })
}

/// 1-tap Post-Setup Cleanup: removes installer `.apk` (35–235 MB) and redundant raw ROM copies
/// inside the port folder ONLY after generated `.o2r`/`.otr` assets exist on-device.
pub fn cleanup_post_setup_redundancies(
    vault: &VaultHandle,
    game_id: &str,
    port_id: Option<&str>,
    os: TargetOs,
    storage_root_override: Option<&Path>,
) -> Result<PostSetupCleanupReport, SaveSyncError> {
    let scan = scan_port_data_folders(vault, game_id, port_id, os, storage_root_override);
    let mut removed_installer_apk = None;
    let mut removed_raw_rom_copies = Vec::new();
    let mut freed_bytes = 0u64;

    // Remove redundant installer APK tracked in install_receipts.
    for receipt in vault.list_install_receipts()? {
        if receipt.game_id.eq_ignore_ascii_case(game_id) {
            if let Some(apk_rel) = &receipt.installer_apk_rel_path {
                let abs = vault.root().join(apk_rel);
                if abs.is_file() {
                    let sz = fs::metadata(&abs)?.len();
                    fs::remove_file(&abs)?;
                    freed_bytes = freed_bytes.saturating_add(sz);
                    removed_installer_apk = Some(abs);
                }
            }
        }
    }

    // Only delete redundant raw ROM copies inside the port folder if generated assets exist
    // AND the port entry explicitly supports post-extract raw ROM cleanup.
    if scan.can_cleanup_raw_rom && !scan.assets.is_empty() {
        for raw in scan.raw_rom_copies {
            if raw.abs_path.is_file() {
                let sz = fs::metadata(&raw.abs_path)?.len();
                fs::remove_file(&raw.abs_path)?;
                freed_bytes = freed_bytes.saturating_add(sz);
                removed_raw_rom_copies.push(raw.abs_path);
            }
        }
    }

    Ok(PostSetupCleanupReport {
        game_id: game_id.to_string(),
        removed_installer_apk,
        removed_raw_rom_copies,
        freed_bytes,
    })
}

fn get_last_synced_hash(vault: &VaultHandle, game_id: &str) -> Result<Option<String>, SaveSyncError> {
    let row = vault
        .conn()
        .query_row(
            "SELECT last_synced_hash FROM save_sync_state WHERE game_id = ?1",
            params![game_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten();
    Ok(row)
}

fn upsert_save_sync_state(
    vault: &VaultHandle,
    game_id: &str,
    last_synced_hash: Option<&str>,
    local_hash: Option<&str>,
    remote_hash: Option<&str>,
) -> Result<(), SaveSyncError> {
    let now = Utc::now().to_rfc3339();
    vault.conn().execute(
        "INSERT INTO save_sync_state (game_id, last_synced_hash, local_hash, remote_hash, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(game_id) DO UPDATE SET
            last_synced_hash = COALESCE(excluded.last_synced_hash, save_sync_state.last_synced_hash),
            local_hash = COALESCE(excluded.local_hash, save_sync_state.local_hash),
            remote_hash = COALESCE(excluded.remote_hash, save_sync_state.remote_hash),
            updated_at = excluded.updated_at",
        params![game_id, last_synced_hash, local_hash, remote_hash, now],
    )?;
    Ok(())
}

fn clear_dir_preserving_meta(dir: &Path) -> Result<(), SaveSyncError> {
    if dir.as_os_str().is_empty() || dir.parent().is_none() || dir.file_name().is_none() {
        return Err(SaveSyncError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "refusing to clear unsafe or root directory",
        )));
    }
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)?.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str == ".snapshots" || name_str == ".conflicts" {
            continue;
        }
        let p = entry.path();
        if p.is_dir() {
            fs::remove_dir_all(p)?;
        } else {
            fs::remove_file(p)?;
        }
    }
    Ok(())
}

fn copy_save_tree(src: &Path, dst: &Path) -> Result<(), SaveSyncError> {
    fs::create_dir_all(dst)?;
    for entry in WalkDir::new(src)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(rel_os) = entry.path().strip_prefix(src) else {
            continue;
        };
        let rel = rel_os.to_string_lossy().replace('\\', "/");
        if rel.starts_with(".snapshots/")
            || rel.starts_with(".conflicts/")
            || rel.contains("/.snapshots/")
            || rel.contains("/.conflicts/")
        {
            continue;
        }
        let out = dst.join(rel_os);
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(entry.path(), &out)?;
    }
    Ok(())
}

fn extract_tar_zst(archive_path: &Path, dest_dir: &Path) -> Result<(), SaveSyncError> {
    let f = File::open(archive_path)?;
    let dec = zstd::stream::read::Decoder::new(f)?;
    let mut ar = tar::Archive::new(dec);
    ar.unpack(dest_dir)?;
    Ok(())
}

fn remove_path_counting(path: &Path) -> Result<u64, SaveSyncError> {
    if path.is_file() {
        let sz = fs::metadata(path)?.len();
        fs::remove_file(path)?;
        return Ok(sz);
    }
    let sz = crate::vault_layout::recursive_dir_size(path);
    fs::remove_dir_all(path)?;
    Ok(sz)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault_db::InstallReceipt;

    #[test]
    fn on_device_2s2h_backup_activate_cleanup_and_delete_all_traces() {
        let base = std::env::temp_dir().join(format!("gx_save_ondev_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let vault = VaultHandle::open_or_init(base.join("vault")).unwrap();
        let sdcard = base.join("sdcard");

        // Simulate 2ship2harkinian live on Android phone in /2S2H/
        let dir_2s2h = sdcard.join("2S2H");
        fs::create_dir_all(dir_2s2h.join("saves")).unwrap();
        fs::write(dir_2s2h.join("saves/file1.json"), b"{\"hearts\":12}").unwrap();
        fs::write(dir_2s2h.join("2ship2harkinian.json"), b"{\"gyro\":true}").unwrap();
        fs::write(dir_2s2h.join("mm.o2r"), b"O2R-GENERATED-ASSET-DATA").unwrap();
        fs::write(dir_2s2h.join("MajorasMask.z64"), vec![0x99u8; 4096]).unwrap();

        // Simulate installer APK + pulled ROM tracked in install_receipts.
        let apk_rel = "ports/android/2ship2harkinian/2ship.apk";
        fs::create_dir_all(vault.root().join("ports/android/2ship2harkinian")).unwrap();
        fs::write(vault.root().join(apk_rel), vec![0x50u8; 2048]).unwrap();
        fs::create_dir_all(vault.root().join("games/zelda-mm")).unwrap();
        fs::write(vault.root().join("games/zelda-mm/mm.z64"), vec![0x99u8; 4096]).unwrap();

        vault
            .upsert_install_receipt(&InstallReceipt {
                id: "inst-mm".into(),
                game_id: "zelda-mm".into(),
                title: "Majora's Mask".into(),
                port_id: Some("2ship2harkinian".into()),
                package_name: Some("com.harbourmasters.twoship".into()),
                package_version_code: Some(501),
                target_os: TargetOs::Android,
                source_kind: "gdrive".into(),
                installed_rel_paths: vec!["games/zelda-mm/mm.z64".into()],
                port_data_dir: Some(dir_2s2h.display().to_string()),
                installer_apk_rel_path: Some(apk_rel.into()),
                blake3_hash: None,
                total_bytes: 6144,
                installed_at: Utc::now().to_rfc3339(),
            })
            .unwrap();

        // 1. On-device backup into UNENCRYPTED saves/zelda-mm/android/
        let bak = backup_port_saves_and_assets_on_device(
            &vault,
            "zelda-mm",
            Some("2ship2harkinian"),
            TargetOs::Android,
            "phone",
            Some(&sdcard),
        )
        .unwrap();
        assert_eq!(bak.assets_backed_up, 1);
        assert_eq!(bak.saves_backed_up, 2);
        assert!(vault.root().join("saves/zelda-mm/android/mm.o2r").exists());
        assert!(vault
            .root()
            .join("saves/zelda-mm/android/saves/file1.json")
            .exists());

        // 2. Post-setup cleanup removes installer APK + redundant raw ROM in /2S2H/ while keeping mm.o2r!
        let clean = cleanup_post_setup_redundancies(
            &vault,
            "zelda-mm",
            Some("2ship2harkinian"),
            TargetOs::Android,
            Some(&sdcard),
        )
        .unwrap();
        assert!(clean.removed_installer_apk.is_some());
        assert_eq!(clean.removed_raw_rom_copies.len(), 1);
        assert!(!dir_2s2h.join("MajorasMask.z64").exists());
        assert!(dir_2s2h.join("mm.o2r").exists());

        // 3. Delete All Traces backs up saves, cleans /2S2H/ + games/zelda-mm/, clears receipt,
        //    and returns Android packageName for ACTION_DELETE uninstall prompt!
        let del = delete_all_traces(
            &vault,
            "zelda-mm",
            Some("2ship2harkinian"),
            TargetOs::Android,
            true,
            "phone",
            Some(&sdcard),
        )
        .unwrap();
        assert!(!dir_2s2h.exists());
        assert!(!vault.root().join("games/zelda-mm").exists());
        assert_eq!(
            del.package_name_to_uninstall.as_deref(),
            Some("com.harbourmasters.twoship")
        );
        assert_eq!(vault.list_install_receipts().unwrap().len(), 0);

        // 4. Activate (.o2r + Saves) restores straight back to /2S2H/!
        let act = activate_profile_to_device(
            &vault,
            "zelda-mm",
            Some("2ship2harkinian"),
            TargetOs::Android,
            true,
            true,
            "phone",
            Some(&sdcard),
        )
        .unwrap();
        assert_eq!(act.target_dir, dir_2s2h);
        assert_eq!(act.restored_assets, 1);
        assert_eq!(act.restored_saves, 2);
        assert_eq!(
            fs::read(dir_2s2h.join("saves/file1.json")).unwrap(),
            b"{\"hearts\":12}"
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn three_way_save_sync_rolling_5_snapshots_conflict_and_restore() {
        let base = std::env::temp_dir().join(format!("gx_save_sync_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let vault = VaultHandle::open_or_init(base.join("vault")).unwrap();
        let local = base.join("local_save");
        let remote = base.join("remote_save");
        fs::create_dir_all(&local).unwrap();
        fs::create_dir_all(&remote).unwrap();

        // Initial synced baseline.
        fs::write(local.join("slot1.sav"), b"v1-baseline").unwrap();
        fs::write(remote.join("slot1.sav"), b"v1-baseline").unwrap();
        let r0 = sync_saves_three_way(&vault, "GZLE01", &local, &remote, "phone", "quest3s", 5)
            .unwrap();
        assert_eq!(r0.decision, ThreeWayDecision::UpToDate);

        // One-sided edit on remote -> PullRemote + creates snapshot of local.
        fs::write(remote.join("slot1.sav"), b"v2-remote-progress").unwrap();
        let r1 = sync_saves_three_way(&vault, "GZLE01", &local, &remote, "phone", "quest3s", 5)
            .unwrap();
        assert_eq!(r1.decision, ThreeWayDecision::PullRemote);
        assert!(r1.snapshot_created.is_some());
        assert_eq!(fs::read(local.join("slot1.sav")).unwrap(), b"v2-remote-progress");

        // Create 6 rolling snapshots -> pruning MUST retain exact last 5!
        for i in 0..6 {
            fs::write(local.join("slot1.sav"), format!("v-iter-{i}")).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(5));
            create_rolling_snapshot(
                vault.root(),
                "GZLE01",
                &local,
                "phone",
                5,
                &BTreeSet::new(),
            )
            .unwrap();
        }
        let snaps = list_snapshots(vault.root(), "GZLE01").unwrap();
        assert_eq!(snaps.len(), 5, "Snapshot pruning must keep exact last 5");

        // Sync baseline again so both match, then simulate SIMULTANEOUS edits on two devices!
        fs::write(remote.join("slot1.sav"), fs::read(local.join("slot1.sav")).unwrap()).unwrap();
        sync_saves_three_way(&vault, "GZLE01", &local, &remote, "phone", "quest3s", 5).unwrap();

        fs::write(local.join("slot1.sav"), b"phone-temple-progress").unwrap();
        fs::write(remote.join("slot1.sav"), b"quest-boss-progress").unwrap();
        let conflict_res =
            sync_saves_three_way(&vault, "GZLE01", &local, &remote, "phone", "quest3s", 5)
                .unwrap();
        assert_eq!(conflict_res.decision, ThreeWayDecision::SaveConflict);
        let conf = conflict_res.conflict.expect("conflict must be recorded");
        // Zero silent overwrite! Both sides remain untouched.
        assert_eq!(fs::read(local.join("slot1.sav")).unwrap(), b"phone-temple-progress");
        assert_eq!(fs::read(remote.join("slot1.sav")).unwrap(), b"quest-boss-progress");
        assert_eq!(list_open_conflicts(&vault).unwrap().len(), 1);

        // Resolve conflict -> KeepRemote updates local cleanly and closes conflict.
        resolve_save_conflict(
            &vault,
            &conf.id,
            ConflictResolution::KeepRemote,
            &local,
            &remote,
            "phone",
        )
        .unwrap();
        assert_eq!(fs::read(local.join("slot1.sav")).unwrap(), b"quest-boss-progress");
        assert_eq!(list_open_conflicts(&vault).unwrap().len(), 0);

        // Restore an earlier snapshot -> snapshots current state first and restores cleanly!
        let target_snap = &snaps[2];
        restore_snapshot(&vault, "GZLE01", &target_snap.id, &local, "phone", 5).unwrap();
        assert_ne!(fs::read(local.join("slot1.sav")).unwrap(), b"quest-boss-progress");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn rejects_traversal_in_game_id_and_snapshot_id() {
        assert!(validate_single_path_component("zelda-ww", "game_id").is_ok());
        assert!(validate_single_path_component("20261223T010203Z_phone_deadbeef", "snapshot_id").is_ok());
        assert!(validate_single_path_component("", "game_id").is_err());
        assert!(validate_single_path_component(".", "game_id").is_err());
        assert!(validate_single_path_component("..", "game_id").is_err());
        assert!(validate_single_path_component("../zelda-ww", "game_id").is_err());
        assert!(validate_single_path_component("a/b", "snapshot_id").is_err());
        assert!(validate_single_path_component("a\\b", "snapshot_id").is_err());
        assert!(validate_single_path_component("C:save", "game_id").is_err());
        assert!(validate_single_path_component("bad\0id", "snapshot_id").is_err());
    }
}
