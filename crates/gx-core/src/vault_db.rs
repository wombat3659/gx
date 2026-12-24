//! Step B1 — Portable Vault Marker, Relocatable SQLite Database (`.gx/gx.db`),
//! Split Device Config, Target Format Rules, Safe `VACUUM INTO` Export, and
//! On-Device Install Receipts.
//!
//! Invariants:
//! * Device Config lives strictly on local internal device storage, NEVER inside the vault.
//! * If the active vault/SD card is detached, `VaultHandle::open_or_disconnected` returns
//!   `VaultMountState::Disconnected` cleanly without wiping Device Config.
//! * `.gx/gx.db` stores strictly RELATIVE paths only (any absolute OS path or `..` traversal
//!   is rejected at the boundary).
//! * Live WAL SQLite databases are NEVER plain-copied; `export_vault_vacuum_into` uses
//!   SQLite `VACUUM INTO` followed by `PRAGMA integrity_check`.

use crate::mandates::{
    AiMode, PreferredDiscFormat, RunnerKind, TargetOs, VaultAssetKind, VaultSourceKind,
    CANONICAL_DIRS, DIR_META,
};
use crate::GX_VERSION;
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};
use thiserror::Error;
use uuid::Uuid;

pub const VAULT_SCHEMA_VERSION: u32 = 2;
pub const VAULT_MARKER_REL: &str = ".gx/vault.json";
pub const VAULT_DB_REL: &str = ".gx/gx.db";

#[derive(Debug, Error)]
pub enum VaultDbError {
    #[error("absolute or unsafe path rejected in portable vault DB: {0}")]
    UnsafePath(String),
    #[error("vault root does not exist or is disconnected: {0}")]
    Disconnected(String),
    #[error("SQLite integrity check failed: {0}")]
    IntegrityFailed(String),
    #[error("SQLite error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Validates and normalizes a strictly relative POSIX-style vault path
/// (e.g. `games/GZLE01/WindWaker.rvz`). Rejects absolute paths (`C:\...`, `/storage/...`)
/// and parent traversal (`..`).
pub fn normalize_rel_path(raw: &str) -> Result<String, VaultDbError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(VaultDbError::UnsafePath("empty path".into()));
    }
    // Reject Windows drive-letter paths (e.g., drive-letter + colon prefixes) on ANY OS.
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(VaultDbError::UnsafePath(trimmed.into()));
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(VaultDbError::UnsafePath(trimmed.into()));
    }

    let unified = trimmed.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for comp in Path::new(&unified).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg
                    .to_str()
                    .ok_or_else(|| VaultDbError::UnsafePath(trimmed.into()))?;
                if !s.is_empty() {
                    parts.push(s);
                }
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(VaultDbError::UnsafePath(trimmed.into()));
            }
        }
    }

    if parts.is_empty() {
        return Err(VaultDbError::UnsafePath(trimmed.into()));
    }
    Ok(parts.join("/"))
}

/// Device-local configuration persisted on internal device storage (separate from the vault).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceConfig {
    pub device_id: String,
    pub device_name: String,
    pub device_os: TargetOs,
    pub active_vault_root: PathBuf,
    pub preferred_disc_format: PreferredDiscFormat,
    /// Defaults to standalone LocalVault / direct Google Drive — never Shadow PC.
    pub default_source: VaultSourceKind,
    pub wireless_adb_host: Option<String>,
    pub ai_mode: AiMode,
    pub ai_endpoint: Option<String>,
    pub ai_model: Option<String>,
    pub save_snapshot_keep: usize,
    #[serde(default = "default_drive_canonical_root")]
    pub drive_canonical_root: String,
}

fn default_drive_canonical_root() -> String {
    crate::mandates::GDRIVE_CANONICAL_ROOT.to_string()
}

impl DeviceConfig {
    pub fn standalone_default(device_name: impl Into<String>, vault_root: PathBuf) -> Self {
        let os = TargetOs::current_host();
        Self {
            device_id: format!("dev-{}", &Uuid::new_v4().to_string()[..8]),
            device_name: device_name.into(),
            device_os: os,
            active_vault_root: vault_root,
            preferred_disc_format: PreferredDiscFormat::default_for_os(os),
            default_source: VaultSourceKind::LocalVault,
            wireless_adb_host: None,
            ai_mode: AiMode::Disabled,
            ai_endpoint: None,
            ai_model: None,
            save_snapshot_keep: 5,
            drive_canonical_root: default_drive_canonical_root(),
        }
    }

    pub fn load_from_file(path: &Path) -> Result<Self, VaultDbError> {
        let raw = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn save_atomic(&self, path: &Path) -> Result<(), VaultDbError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        fs::rename(tmp, path)?;
        Ok(())
    }
}

/// Portable marker stored at `<vault_root>/.gx/vault.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultMarker {
    pub vault_uuid: String,
    pub schema_version: u32,
    pub gx_version: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultFileHealth {
    Ok,
    Corrupted,
    Missing,
    BaselineRecorded,
    Unverified,
}

impl VaultFileHealth {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ok => "Ok",
            Self::Corrupted => "Corrupted",
            Self::Missing => "Missing",
            Self::BaselineRecorded => "BaselineRecorded",
            Self::Unverified => "Unverified",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "Ok" => Self::Ok,
            "Corrupted" => Self::Corrupted,
            "Missing" => Self::Missing,
            "BaselineRecorded" => Self::BaselineRecorded,
            _ => Self::Unverified,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultFileRecord {
    pub rel_path: String,
    pub asset_kind: VaultAssetKind,
    pub game_id: Option<String>,
    pub target_os: Option<TargetOs>,
    pub runner_kind: RunnerKind,
    pub encrypted: bool,
    pub size_bytes: u64,
    pub mtime_unix: i64,
    pub partial_hash: Option<String>,
    pub blake3_hash: Option<String>,
    pub verify_status: VaultFileHealth,
    pub last_verified_at: Option<String>,
}

/// On-device install receipt recorded in `.gx/gx.db` whenever a game/port/mod is pulled
/// directly from Google Drive, USB, or a peer — ensures `/api/installed` and
/// `Delete All Traces` always track standalone on-device pulls accurately.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallReceipt {
    pub id: String,
    pub game_id: String,
    pub title: String,
    pub port_id: Option<String>,
    pub package_name: Option<String>,
    pub package_version_code: Option<i64>,
    pub target_os: TargetOs,
    pub source_kind: String,
    /// Strictly relative paths inside the vault (e.g. `games/zelda-mm/mm.z64`, `ports/android/2ship2harkinian/2ship.apk`).
    pub installed_rel_paths: Vec<String>,
    /// Verified on-device Android/Quest port data folder (e.g. `/storage/emulated/0/2S2H/`), if applicable.
    pub port_data_dir: Option<String>,
    pub installer_apk_rel_path: Option<String>,
    pub blake3_hash: Option<String>,
    pub total_bytes: u64,
    pub installed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportVaultReport {
    pub dest_root: PathBuf,
    pub copied_files: usize,
    pub skipped_iso_for_rvz_rule: usize,
    pub bytes_copied: u64,
    pub db_integrity: String,
}

pub enum VaultMountState {
    Mounted(VaultHandle),
    Disconnected { expected_root: PathBuf },
}

/// Live handle to a portable vault root + `.gx/gx.db`.
pub struct VaultHandle {
    root: PathBuf,
    marker: VaultMarker,
    conn: Connection,
}

impl VaultHandle {
    /// Opens an existing vault or initializes `.gx/vault.json` + `.gx/gx.db` + empty canonical
    /// directories via `create_dir_all` without altering any existing user files.
    pub fn open_or_init(root: impl AsRef<Path>) -> Result<Self, VaultDbError> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root)?;
        for dir in CANONICAL_DIRS {
            fs::create_dir_all(root.join(dir))?;
        }
        for os in ["windows", "linux", "android", "quest"] {
            fs::create_dir_all(root.join("ports").join(os))?;
        }

        let marker_path = root.join(VAULT_MARKER_REL);
        let marker = if marker_path.exists() {
            let raw = fs::read_to_string(&marker_path)?;
            serde_json::from_str(&raw)?
        } else {
            let m = VaultMarker {
                vault_uuid: Uuid::new_v4().to_string(),
                schema_version: VAULT_SCHEMA_VERSION,
                gx_version: GX_VERSION.to_string(),
                created_at: Utc::now(),
            };
            fs::write(&marker_path, serde_json::to_string_pretty(&m)?)?;
            m
        };

        let db_path = root.join(VAULT_DB_REL);
        let conn = Connection::open(&db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )?;
        init_schema(&conn)?;

        Ok(Self { root, marker, conn })
    }

    /// Opens an existing vault ONLY if the mount point exists; otherwise returns
    /// `VaultMountState::Disconnected` cleanly without creating directories or wiping `DeviceConfig`.
    pub fn open_or_disconnected(cfg: &DeviceConfig) -> Result<VaultMountState, VaultDbError> {
        if !cfg.active_vault_root.exists() {
            return Ok(VaultMountState::Disconnected {
                expected_root: cfg.active_vault_root.clone(),
            });
        }
        Ok(VaultMountState::Mounted(Self::open_or_init(
            &cfg.active_vault_root,
        )?))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn marker(&self) -> &VaultMarker {
        &self.marker
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// Resolve a relative vault path stored in `.gx/gx.db` against the current mounted vault root.
    pub fn resolve_abs(&self, rel_path: &str) -> Result<PathBuf, VaultDbError> {
        let norm = normalize_rel_path(rel_path)?;
        Ok(self.root.join(norm))
    }

    /// Upsert a tracked vault file record (rejects absolute paths).
    pub fn upsert_file(&self, rec: &VaultFileRecord) -> Result<(), VaultDbError> {
        let rel = normalize_rel_path(&rec.rel_path)?;
        let kind_str = serde_json::to_string(&rec.asset_kind)?;
        let os_str = rec.target_os.map(|o| o.as_str().to_string());
        let runner_str = serde_json::to_string(&rec.runner_kind)?;
        let now = Utc::now().to_rfc3339();

        self.conn.execute(
            "INSERT INTO vault_files (
                rel_path, asset_kind, game_id, target_os, runner_kind, encrypted,
                size_bytes, mtime_unix, partial_hash, blake3_hash, verify_status,
                last_verified_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT(rel_path) DO UPDATE SET
                asset_kind = excluded.asset_kind,
                game_id = excluded.game_id,
                target_os = excluded.target_os,
                runner_kind = excluded.runner_kind,
                encrypted = excluded.encrypted,
                size_bytes = excluded.size_bytes,
                mtime_unix = excluded.mtime_unix,
                partial_hash = COALESCE(excluded.partial_hash, vault_files.partial_hash),
                blake3_hash = COALESCE(excluded.blake3_hash, vault_files.blake3_hash),
                verify_status = excluded.verify_status,
                last_verified_at = COALESCE(excluded.last_verified_at, vault_files.last_verified_at),
                updated_at = excluded.updated_at",
            params![
                rel,
                kind_str,
                rec.game_id,
                os_str,
                runner_str,
                if rec.encrypted { 1i64 } else { 0i64 },
                rec.size_bytes as i64,
                rec.mtime_unix,
                rec.partial_hash,
                rec.blake3_hash,
                rec.verify_status.as_str(),
                rec.last_verified_at,
                now
            ],
        )?;
        Ok(())
    }

    pub fn get_file(&self, rel_path: &str) -> Result<Option<VaultFileRecord>, VaultDbError> {
        let rel = normalize_rel_path(rel_path)?;
        let row = self
            .conn
            .query_row(
                "SELECT rel_path, asset_kind, game_id, target_os, runner_kind, encrypted,
                        size_bytes, mtime_unix, partial_hash, blake3_hash, verify_status, last_verified_at
                 FROM vault_files WHERE rel_path = ?1",
                params![rel],
                row_to_vault_file,
            )
            .optional()?;
        Ok(row)
    }

    pub fn find_by_blake3(&self, blake3_hash: &str) -> Result<Option<VaultFileRecord>, VaultDbError> {
        let row = self
            .conn
            .query_row(
                "SELECT rel_path, asset_kind, game_id, target_os, runner_kind, encrypted,
                        size_bytes, mtime_unix, partial_hash, blake3_hash, verify_status, last_verified_at
                 FROM vault_files WHERE blake3_hash = ?1 LIMIT 1",
                params![blake3_hash],
                row_to_vault_file,
            )
            .optional()?;
        Ok(row)
    }

    pub fn list_files(&self) -> Result<Vec<VaultFileRecord>, VaultDbError> {
        let mut stmt = self.conn.prepare(
            "SELECT rel_path, asset_kind, game_id, target_os, runner_kind, encrypted,
                    size_bytes, mtime_unix, partial_hash, blake3_hash, verify_status, last_verified_at
             FROM vault_files ORDER BY rel_path ASC",
        )?;
        let rows = stmt
            .query_map([], row_to_vault_file)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Lists ONLY game-visible entries (enforces firmware/`system/`/`inbox/`/`.gx/` exclusion!).
    pub fn list_visible_games(&self) -> Result<Vec<VaultFileRecord>, VaultDbError> {
        Ok(self
            .list_files()?
            .into_iter()
            .filter(|f| !f.asset_kind.hidden_from_games_list() && f.asset_kind == VaultAssetKind::Game)
            .collect())
    }

    pub fn delete_file_record(&self, rel_path: &str) -> Result<bool, VaultDbError> {
        let rel = normalize_rel_path(rel_path)?;
        let affected = self
            .conn
            .execute("DELETE FROM vault_files WHERE rel_path = ?1", params![rel])?;
        Ok(affected > 0)
    }

    /// Delete all `vault_files` rows belonging to `game_id` (case-insensitive) OR located under
    /// any of the given relative vault path prefixes (e.g. `games/zelda-mm/`, `ports/android/zelda-mm/`).
    pub fn delete_files_for_game(
        &self,
        game_id: &str,
        path_prefixes: &[String],
    ) -> Result<usize, VaultDbError> {
        let mut deleted = self.conn.execute(
            "DELETE FROM vault_files WHERE LOWER(COALESCE(game_id, '')) = LOWER(?1)",
            params![game_id],
        )?;
        for raw_prefix in path_prefixes {
            let trimmed = raw_prefix.trim().trim_matches('/');
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(norm) = normalize_rel_path(trimmed) {
                let like_pat = format!("{norm}/%");
                deleted += self.conn.execute(
                    "DELETE FROM vault_files WHERE LOWER(rel_path) = LOWER(?1) OR LOWER(rel_path) LIKE LOWER(?2)",
                    params![norm, like_pat],
                )?;
            }
        }
        Ok(deleted)
    }

    /// Prune any `vault_files` rows whose files no longer exist on disk under `self.root`.
    pub fn prune_missing_files(&self) -> Result<usize, VaultDbError> {
        let all = self.list_files()?;
        let mut pruned = 0usize;
        for rec in all {
            if !self.root.join(&rec.rel_path).exists() {
                if self.delete_file_record(&rec.rel_path)? {
                    pruned += 1;
                }
            }
        }
        Ok(pruned)
    }

    /// Persist (or clear if blank) a user-defined display title override for `game_id`.
    pub fn set_game_title_override(
        &self,
        game_id: &str,
        custom_title: &str,
    ) -> Result<(), VaultDbError> {
        let key = game_id.trim().to_ascii_lowercase();
        let trimmed = custom_title.trim();
        if key.is_empty() {
            return Ok(());
        }
        if trimmed.is_empty() {
            self.conn.execute(
                "DELETE FROM game_title_overrides WHERE LOWER(game_id) = ?1",
                params![key],
            )?;
            return Ok(());
        }
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO game_title_overrides (game_id, custom_title, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(game_id) DO UPDATE SET
                custom_title = excluded.custom_title,
                updated_at = excluded.updated_at",
            params![key, trimmed, now],
        )?;
        Ok(())
    }

    pub fn get_game_title_override(&self, game_id: &str) -> Result<Option<String>, VaultDbError> {
        let key = game_id.trim().to_ascii_lowercase();
        let row = self
            .conn
            .query_row(
                "SELECT custom_title FROM game_title_overrides WHERE LOWER(game_id) = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?;
        Ok(row)
    }

    pub fn list_game_title_overrides(
        &self,
    ) -> Result<std::collections::HashMap<String, String>, VaultDbError> {
        let mut stmt = self
            .conn
            .prepare("SELECT game_id, custom_title FROM game_title_overrides")?;
        let mut map = std::collections::HashMap::new();
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows.flatten() {
            map.insert(row.0.to_ascii_lowercase(), row.1);
        }
        Ok(map)
    }

    /// Record an on-device install receipt (direct Drive pull, USB pull, or P2P pull).
    pub fn upsert_install_receipt(&self, receipt: &InstallReceipt) -> Result<(), VaultDbError> {
        let mut norm_paths = Vec::with_capacity(receipt.installed_rel_paths.len());
        for p in &receipt.installed_rel_paths {
            norm_paths.push(normalize_rel_path(p)?);
        }
        let apk_rel = match &receipt.installer_apk_rel_path {
            Some(p) => Some(normalize_rel_path(p)?),
            None => None,
        };
        let paths_json = serde_json::to_string(&norm_paths)?;

        self.conn.execute(
            "INSERT INTO install_receipts (
                id, game_id, title, port_id, package_name, package_version_code, target_os,
                source_kind, installed_rel_paths_json, port_data_dir, installer_apk_rel_path,
                blake3_hash, total_bytes, installed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                port_id = excluded.port_id,
                package_name = excluded.package_name,
                package_version_code = excluded.package_version_code,
                source_kind = excluded.source_kind,
                installed_rel_paths_json = excluded.installed_rel_paths_json,
                port_data_dir = excluded.port_data_dir,
                installer_apk_rel_path = excluded.installer_apk_rel_path,
                blake3_hash = excluded.blake3_hash,
                total_bytes = excluded.total_bytes,
                installed_at = excluded.installed_at",
            params![
                receipt.id,
                receipt.game_id,
                receipt.title,
                receipt.port_id,
                receipt.package_name,
                receipt.package_version_code,
                receipt.target_os.as_str(),
                receipt.source_kind,
                paths_json,
                receipt.port_data_dir,
                apk_rel,
                receipt.blake3_hash,
                receipt.total_bytes as i64,
                receipt.installed_at,
            ],
        )?;
        Ok(())
    }

    pub fn list_install_receipts(&self) -> Result<Vec<InstallReceipt>, VaultDbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, game_id, title, port_id, package_name, package_version_code, target_os,
                    source_kind, installed_rel_paths_json, port_data_dir, installer_apk_rel_path,
                    blake3_hash, total_bytes, installed_at
             FROM install_receipts ORDER BY installed_at DESC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                let os_str: String = row.get(6)?;
                let target_os = match os_str.as_str() {
                    "windows" => TargetOs::Windows,
                    "linux" => TargetOs::Linux,
                    "quest" => TargetOs::Quest,
                    _ => TargetOs::Android,
                };
                let paths_json: String = row.get(8)?;
                let installed_rel_paths: Vec<String> =
                    serde_json::from_str(&paths_json).unwrap_or_default();
                Ok(InstallReceipt {
                    id: row.get(0)?,
                    game_id: row.get(1)?,
                    title: row.get(2)?,
                    port_id: row.get(3)?,
                    package_name: row.get(4)?,
                    package_version_code: row.get(5)?,
                    target_os,
                    source_kind: row.get(7)?,
                    installed_rel_paths,
                    port_data_dir: row.get(9)?,
                    installer_apk_rel_path: row.get(10)?,
                    blake3_hash: row.get(11)?,
                    total_bytes: row.get::<_, i64>(12)?.max(0) as u64,
                    installed_at: row.get(13)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn remove_install_receipt(&self, id: &str) -> Result<bool, VaultDbError> {
        let n = self
            .conn
            .execute("DELETE FROM install_receipts WHERE id = ?1", params![id])?;
        Ok(n > 0)
    }

    /// Save or retrieve a user-overridden per-port or per-game Android/Quest save/asset folder.
    pub fn set_port_folder_override(
        &self,
        port_or_game_id: &str,
        custom_data_dir: &str,
    ) -> Result<(), VaultDbError> {
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO port_folder_overrides (port_or_game_id, custom_data_dir, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(port_or_game_id) DO UPDATE SET
                custom_data_dir = excluded.custom_data_dir,
                updated_at = excluded.updated_at",
            params![port_or_game_id, custom_data_dir, now],
        )?;
        Ok(())
    }

    pub fn get_port_folder_override(
        &self,
        port_or_game_id: &str,
    ) -> Result<Option<String>, VaultDbError> {
        let row = self
            .conn
            .query_row(
                "SELECT custom_data_dir FROM port_folder_overrides WHERE port_or_game_id = ?1",
                params![port_or_game_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(row)
    }

    pub fn list_port_folder_overrides(&self) -> Result<Vec<(String, String)>, VaultDbError> {
        let mut stmt = self.conn.prepare(
            "SELECT port_or_game_id, custom_data_dir FROM port_folder_overrides ORDER BY port_or_game_id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Run `PRAGMA integrity_check` on this database.
    pub fn check_integrity(&self) -> Result<String, VaultDbError> {
        let res: String = self
            .conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if res != "ok" {
            return Err(VaultDbError::IntegrityFailed(res));
        }
        Ok(res)
    }

    /// Safe Vault Export / Move (`gx vault export` / `gx vault move`):
    /// * Respects `target_disc_format`: if `PreferredDiscFormat::Rvz`, skips redundant `.iso`
    ///   companions when a matching `.rvz` exists in the same game folder so archive/USB drives
    ///   stay compact instead of bloating with uncompressed 4.7–8.5 GB ISOs.
    /// * NEVER plain-copies live WAL SQLite files: runs `VACUUM INTO` to write a single
    ///   self-contained `.gx/gx.db` at the destination, then verifies `PRAGMA integrity_check`.
    /// * NEVER deletes the source vault automatically.
    pub fn export_vault_vacuum_into(
        &self,
        dest_root: impl AsRef<Path>,
        target_disc_format: PreferredDiscFormat,
    ) -> Result<ExportVaultReport, VaultDbError> {
        let dest_root = dest_root.as_ref().to_path_buf();
        fs::create_dir_all(&dest_root)?;
        for dir in CANONICAL_DIRS {
            fs::create_dir_all(dest_root.join(dir))?;
        }

        let mut copied_files = 0usize;
        let mut skipped_iso_for_rvz_rule = 0usize;
        let mut bytes_copied = 0u64;

        for entry in walkdir::WalkDir::new(&self.root)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Ok(rel_os) = path.strip_prefix(&self.root) else {
                continue;
            };
            let rel_str = rel_os.to_string_lossy().replace('\\', "/");

            // Never plain-copy live SQLite WAL/SHM/DB files — exported via VACUUM INTO below.
            if rel_str == VAULT_DB_REL
                || rel_str == ".gx/gx.db-wal"
                || rel_str == ".gx/gx.db-shm"
            {
                continue;
            }

            // Target format rule: if destination prefers compact `.rvz`, skip companion `.iso`
            // when a `.rvz` already exists in the same `games/<id>/` directory.
            if target_disc_format == PreferredDiscFormat::Rvz
                && rel_str.starts_with("games/")
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("iso"))
                    .unwrap_or(false)
            {
                if let Some(parent) = path.parent() {
                    let has_rvz_sibling = fs::read_dir(parent)
                        .ok()
                        .map(|rd| {
                            rd.flatten().any(|sib| {
                                sib.path()
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .map(|e| e.eq_ignore_ascii_case("rvz"))
                                    .unwrap_or(false)
                            })
                        })
                        .unwrap_or(false);
                    if has_rvz_sibling {
                        skipped_iso_for_rvz_rule += 1;
                        continue;
                    }
                }
            }

            let target_file = dest_root.join(rel_os);
            if let Some(parent) = target_file.parent() {
                fs::create_dir_all(parent)?;
            }
            let copied = fs::copy(path, &target_file)?;
            copied_files += 1;
            bytes_copied = bytes_copied.saturating_add(copied);
        }

        // Write clean self-contained SQLite database using VACUUM INTO.
        let dest_db = dest_root.join(VAULT_DB_REL);
        if dest_db.exists() {
            fs::remove_file(&dest_db)?;
        }
        fs::create_dir_all(dest_root.join(DIR_META))?;
        let escaped = dest_db.to_string_lossy().replace('\'', "''");
        self.conn
            .execute_batch(&format!("VACUUM INTO '{escaped}';"))?;

        // Verify destination DB integrity before declaring success.
        let dest_conn = Connection::open(&dest_db)?;
        let integrity: String =
            dest_conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if integrity != "ok" {
            return Err(VaultDbError::IntegrityFailed(integrity));
        }

        Ok(ExportVaultReport {
            dest_root,
            copied_files,
            skipped_iso_for_rvz_rule,
            bytes_copied,
            db_integrity: integrity,
        })
    }
}

fn init_schema(conn: &Connection) -> Result<(), rusqlite::Error> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS vault_files (
            rel_path TEXT PRIMARY KEY,
            asset_kind TEXT NOT NULL,
            game_id TEXT,
            target_os TEXT,
            runner_kind TEXT NOT NULL,
            encrypted INTEGER NOT NULL,
            size_bytes INTEGER NOT NULL,
            mtime_unix INTEGER NOT NULL,
            partial_hash TEXT,
            blake3_hash TEXT,
            verify_status TEXT NOT NULL,
            last_verified_at TEXT,
            updated_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_vault_files_game ON vault_files(game_id);
        CREATE INDEX IF NOT EXISTS idx_vault_files_blake3 ON vault_files(blake3_hash);

        CREATE TABLE IF NOT EXISTS install_receipts (
            id TEXT PRIMARY KEY,
            game_id TEXT NOT NULL,
            title TEXT NOT NULL,
            port_id TEXT,
            package_name TEXT,
            package_version_code INTEGER,
            target_os TEXT NOT NULL,
            source_kind TEXT NOT NULL,
            installed_rel_paths_json TEXT NOT NULL,
            port_data_dir TEXT,
            installer_apk_rel_path TEXT,
            blake3_hash TEXT,
            total_bytes INTEGER NOT NULL,
            installed_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS save_sync_state (
            game_id TEXT PRIMARY KEY,
            last_synced_hash TEXT,
            local_hash TEXT,
            remote_hash TEXT,
            updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS save_conflicts (
            id TEXT PRIMARY KEY,
            game_id TEXT NOT NULL,
            local_hash TEXT NOT NULL,
            remote_hash TEXT NOT NULL,
            last_synced_hash TEXT NOT NULL,
            local_device TEXT NOT NULL,
            remote_device TEXT NOT NULL,
            conflict_rel_dir TEXT NOT NULL,
            created_at TEXT NOT NULL,
            resolved INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS port_folder_overrides (
            port_or_game_id TEXT PRIMARY KEY,
            custom_data_dir TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS game_title_overrides (
            game_id TEXT PRIMARY KEY,
            custom_title TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );",
    )
}

fn row_to_vault_file(row: &rusqlite::Row<'_>) -> Result<VaultFileRecord, rusqlite::Error> {
    let kind_str: String = row.get(1)?;
    let asset_kind: VaultAssetKind =
        serde_json::from_str(&kind_str).unwrap_or(VaultAssetKind::Inbox);
    let os_opt: Option<String> = row.get(3)?;
    let target_os = os_opt.and_then(|s| match s.as_str() {
        "windows" => Some(TargetOs::Windows),
        "linux" => Some(TargetOs::Linux),
        "android" => Some(TargetOs::Android),
        "quest" => Some(TargetOs::Quest),
        _ => None,
    });
    let runner_str: String = row.get(4)?;
    let runner_kind: RunnerKind =
        serde_json::from_str(&runner_str).unwrap_or(RunnerKind::NativePort);
    let status_str: String = row.get(10)?;

    Ok(VaultFileRecord {
        rel_path: row.get(0)?,
        asset_kind,
        game_id: row.get(2)?,
        target_os,
        runner_kind,
        encrypted: row.get::<_, i64>(5)? != 0,
        size_bytes: row.get::<_, i64>(6)?.max(0) as u64,
        mtime_unix: row.get(7)?,
        partial_hash: row.get(8)?,
        blake3_hash: row.get(9)?,
        verify_status: VaultFileHealth::from_str_lossy(&status_str),
        last_verified_at: row.get(11)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_absolute_and_traversal_paths() {
        assert!(normalize_rel_path("/storage/emulated/0/GxMesh/games/a.rvz").is_err());
        assert!(normalize_rel_path("C:\\Games\\a.rvz").is_err());
        assert!(normalize_rel_path("games/../system/prod.keys").is_err());
        assert_eq!(
            normalize_rel_path("games\\GZLE01\\WindWaker.rvz").unwrap(),
            "games/GZLE01/WindWaker.rvz"
        );
    }

    #[test]
    fn portable_vault_relocation_and_vacuum_into_export() {
        let base = std::env::temp_dir().join(format!("gx_vault_db_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let src_root = base.join("vault_src");
        let relocated_root = base.join("vault_relocated");
        let cfg_path = base.join("device_config.json");

        // 1. DeviceConfig stays cleanly separate; disconnected vault does not wipe config.
        let cfg = DeviceConfig::standalone_default("test-phone", base.join("unmounted_sd"));
        cfg.save_atomic(&cfg_path).unwrap();
        assert!(matches!(
            VaultHandle::open_or_disconnected(&cfg).unwrap(),
            VaultMountState::Disconnected { .. }
        ));
        assert!(cfg_path.exists());

        // 2. Populate source vault with an .rvz + companion .iso + system key.
        let vault = VaultHandle::open_or_init(&src_root).unwrap();
        fs::create_dir_all(src_root.join("games/GZLE01")).unwrap();
        fs::write(src_root.join("games/GZLE01/WindWaker.rvz"), b"rvz-bytes").unwrap();
        fs::write(src_root.join("games/GZLE01/WindWaker.iso"), b"iso-bytes").unwrap();
        fs::write(src_root.join("system/prod.keys"), b"dummy-keys").unwrap();

        vault
            .upsert_file(&VaultFileRecord {
                rel_path: "games/GZLE01/WindWaker.rvz".into(),
                asset_kind: VaultAssetKind::Game,
                game_id: Some("GZLE01".into()),
                target_os: None,
                runner_kind: RunnerKind::NativePort,
                encrypted: true,
                size_bytes: 9,
                mtime_unix: 100,
                partial_hash: Some("p1".into()),
                blake3_hash: Some("b1".into()),
                verify_status: VaultFileHealth::Ok,
                last_verified_at: Some(Utc::now().to_rfc3339()),
            })
            .unwrap();
        vault
            .upsert_file(&VaultFileRecord {
                rel_path: "system/prod.keys".into(),
                asset_kind: VaultAssetKind::System,
                game_id: None,
                target_os: None,
                runner_kind: RunnerKind::Emulator,
                encrypted: true,
                size_bytes: 10,
                mtime_unix: 100,
                partial_hash: None,
                blake3_hash: None,
                verify_status: VaultFileHealth::Unverified,
                last_verified_at: None,
            })
            .unwrap();

        // System files are excluded from visible Games list.
        let visible = vault.list_visible_games().unwrap();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].rel_path, "games/GZLE01/WindWaker.rvz");

        // Record an on-device install receipt.
        vault
            .upsert_install_receipt(&InstallReceipt {
                id: "inst-zelda-mm-android".into(),
                game_id: "zelda-mm".into(),
                title: "Majora's Mask".into(),
                port_id: Some("2ship2harkinian".into()),
                package_name: Some("com.harbourmasters.twoship".into()),
                package_version_code: Some(501),
                target_os: TargetOs::Android,
                source_kind: "gdrive".into(),
                installed_rel_paths: vec!["games/zelda-mm/mm.z64".into()],
                port_data_dir: Some("/storage/emulated/0/2S2H".into()),
                installer_apk_rel_path: Some("ports/android/2ship2harkinian/2ship.apk".into()),
                blake3_hash: Some("abc123".into()),
                total_bytes: 33_554_432,
                installed_at: Utc::now().to_rfc3339(),
            })
            .unwrap();
        assert_eq!(vault.list_install_receipts().unwrap().len(), 1);

        // 3. Export via VACUUM INTO with PreferredDiscFormat::Rvz -> skips companion .iso!
        let report = vault
            .export_vault_vacuum_into(&relocated_root, PreferredDiscFormat::Rvz)
            .unwrap();
        assert_eq!(report.db_integrity, "ok");
        assert_eq!(report.skipped_iso_for_rvz_rule, 1);
        assert!(relocated_root.join("games/GZLE01/WindWaker.rvz").exists());
        assert!(!relocated_root.join("games/GZLE01/WindWaker.iso").exists());
        // Source vault left untouched!
        assert!(src_root.join("games/GZLE01/WindWaker.iso").exists());

        // 4. Reopen relocated vault from its brand-new path: all relative paths resolve cleanly.
        let reopened = VaultHandle::open_or_init(&relocated_root).unwrap();
        assert_eq!(reopened.marker().vault_uuid, vault.marker().vault_uuid);
        assert_eq!(reopened.check_integrity().unwrap(), "ok");
        let rec = reopened
            .get_file("games/GZLE01/WindWaker.rvz")
            .unwrap()
            .unwrap();
        assert!(reopened.resolve_abs(&rec.rel_path).unwrap().exists());
        assert_eq!(reopened.list_install_receipts().unwrap().len(), 1);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn device_config_deserializes_pre_v098_without_drive_canonical_root() {
        let legacy_json = r#"{
            "device_id": "dev-legacy",
            "device_name": "legacy-phone",
            "device_os": "android",
            "active_vault_root": "/storage/emulated/0/GxMesh",
            "preferred_disc_format": "rvz",
            "default_source": "local_vault",
            "wireless_adb_host": null,
            "ai_mode": "disabled",
            "ai_endpoint": null,
            "ai_model": null,
            "save_snapshot_keep": 5
        }"#;
        let cfg: DeviceConfig = serde_json::from_str(legacy_json)
            .expect("pre-v0.9.8 DeviceConfig must deserialize cleanly");
        assert_eq!(cfg.drive_canonical_root, crate::mandates::GDRIVE_CANONICAL_ROOT);
    }
}
