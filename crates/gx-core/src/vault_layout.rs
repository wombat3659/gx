//! Step B2 — Runtime Vault Layout Engine (`vault_layout`, Owned by `gx`).
//!
//! Enforces:
//! * Canonical 1:1 mirrored directory tree (`games/`, `saves/`, `ports/<os>/<game_id>/`,
//!   `mods/<game_id>/`, `system/`, `inbox/`, `.gx/`, `.gx_quarantine/`).
//! * Tiered Encryption Policy: ONLY proprietary/legal-risk assets (`games/` & `system/`)
//!   are encrypted; `ports/`, `mods/`, `saves/`, and `.gx/` stay plain/unencrypted.
//! * Non-intrusive startup scan (zero auto-moves on launch).
//! * Copy-Into-New-Subsystem formatter defaulting to `--dry-run` + `--mode copy` + destination
//!   free-space pre-flight guard (`required + 512 MiB`).
//! * Smart Archive Passthrough: single-game encrypted `.7z` archives copy straight through
//!   without decrypting; ONLY clumped multi-game or mixed bundles are extracted and split
//!   (re-encrypting split proprietary games/system while writing ports/mods/saves unencrypted).
//! * Installed port folders stay indivisible (NEVER shredded).
//! * Ambiguous loose files route safely to `inbox/`.
//! * Accurate recursive directory sizing (`recursive_dir_size`).

use crate::mandates::{
    LayoutFormatMode, TargetOs, VaultAssetKind, CANONICAL_DIRS, DIR_ART, DIR_GAMES, DIR_INBOX,
    DIR_META, DIR_MODS, DIR_PORTS, DIR_SAVES, DIR_SYSTEM,
};
use crate::rvz_convert::{check_preflight_free_space, query_available_space, RvzConvertError};
use crate::vault_db::normalize_rel_path;
use serde::{Deserialize, Serialize};
use sevenz_rust2::encoder_options::AesEncoderOptions;
use sevenz_rust2::{ArchiveEntry, ArchiveReader, ArchiveWriter, EncoderConfiguration, EncoderMethod, Password};
use std::collections::BTreeSet;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use thiserror::Error;
use walkdir::WalkDir;

#[derive(Debug, Error)]
pub enum VaultLayoutError {
    #[error("insufficient space at destination: required {required_bytes} bytes (+512 MiB), available {available_bytes} bytes")]
    InsufficientSpace {
        required_bytes: u64,
        available_bytes: u64,
    },
    #[error("passphrase required at runtime to unbundle encrypted archive: {0}")]
    PassphraseRequired(String),
    #[error("archive error: {0}")]
    Archive(String),
    #[error("invalid path: {0}")]
    InvalidPath(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl From<RvzConvertError> for VaultLayoutError {
    fn from(err: RvzConvertError) -> Self {
        match err {
            RvzConvertError::InsufficientSpace {
                required_bytes,
                available_bytes,
            } => Self::InsufficientSpace {
                required_bytes,
                available_bytes,
            },
            RvzConvertError::Io(e) => Self::Io(e),
            other => Self::InvalidPath(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedTargetPath {
    pub rel_path: String,
    pub asset_kind: VaultAssetKind,
    pub encrypted: bool,
    pub hidden_from_games_list: bool,
}

/// Canonical write-path resolver enforced for every download, peer transfer, extraction,
/// and RVZ->ISO conversion.
pub fn resolve_target_path(
    kind: VaultAssetKind,
    filename: &str,
    game_id: Option<&str>,
    os: Option<TargetOs>,
) -> Result<ResolvedTargetPath, VaultLayoutError> {
    let clean_name = filename.trim_start_matches(['/', '\\']);
    if clean_name.is_empty() || clean_name.contains("..") {
        return Err(VaultLayoutError::InvalidPath(filename.into()));
    }
    let gid = game_id
        .map(sanitize_slug)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "UNKNOWN".into());

    let raw_rel = match kind {
        VaultAssetKind::Game => format!("{DIR_GAMES}/{gid}/{clean_name}"),
        VaultAssetKind::System => format!("{DIR_SYSTEM}/{clean_name}"),
        VaultAssetKind::Port => {
            let os_part = os.unwrap_or(TargetOs::Android).as_str();
            format!("{DIR_PORTS}/{os_part}/{gid}/{clean_name}")
        }
        VaultAssetKind::Mod => format!("{DIR_MODS}/{gid}/{clean_name}"),
        VaultAssetKind::Save => format!("{DIR_SAVES}/{gid}/{clean_name}"),
        VaultAssetKind::Art => format!("{DIR_ART}/{clean_name}"),
        VaultAssetKind::Meta => format!("{DIR_META}/{clean_name}"),
        VaultAssetKind::Inbox => format!("{DIR_INBOX}/{clean_name}"),
    };

    let rel_path = normalize_rel_path(&raw_rel)
        .map_err(|e| VaultLayoutError::InvalidPath(e.to_string()))?;

    Ok(ResolvedTargetPath {
        rel_path,
        asset_kind: kind,
        encrypted: kind.requires_encryption(),
        hidden_from_games_list: kind.hidden_from_games_list(),
    })
}

/// Auto-scaffolds empty canonical directories via `create_dir_all` without modifying any existing files.
pub fn scaffold_canonical_dirs(vault_root: &Path) -> Result<(), VaultLayoutError> {
    fs::create_dir_all(vault_root)?;
    for dir in CANONICAL_DIRS {
        fs::create_dir_all(vault_root.join(dir))?;
    }
    for os in ["windows", "linux", "android", "quest", "quest-vr"] {
        fs::create_dir_all(vault_root.join(DIR_PORTS).join(os))?;
    }
    for os in ["windows", "linux", "android", "quest-vr"] {
        fs::create_dir_all(vault_root.join(DIR_SAVES).join(os))?;
        fs::create_dir_all(vault_root.join(DIR_MODS).join(os))?;
    }
    fs::create_dir_all(vault_root.join(DIR_MODS).join("shared"))?;
    Ok(())
}

/// Accurate recursive directory byte size (fixes v0.9.4 1-level-deep `/api/received` bug).
pub fn recursive_dir_size(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    if path.is_file() {
        return fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .map(|e| e.metadata().map(|m| m.len()).unwrap_or(0))
        .sum()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormatAction {
    /// Single cleanly identifiable encrypted game/system archive -> copy untouched (zero decrypt).
    Passthrough,
    /// Clumped multi-game or mixed proprietary+port/mod/save archive -> decrypt, split & re-encrypt legal-risk only.
    UnbundleReencrypt,
    /// Unencrypted port (indivisible folder or APK), mod, or save -> plain copy untouched.
    PlainCopy,
    /// Ambiguous loose file -> route safely to `inbox/` for user assignment.
    RouteInbox,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SplitChildPreview {
    pub entry_name: String,
    pub target_rel_path: String,
    pub asset_kind: VaultAssetKind,
    pub encrypted_output: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormatPlanItem {
    pub source_rel_path: String,
    pub target_rel_path: String,
    pub action: FormatAction,
    pub asset_kind: VaultAssetKind,
    pub is_directory_bundle: bool,
    pub size_bytes: u64,
    pub encrypted_output: bool,
    pub reason: String,
    pub split_children: Vec<SplitChildPreview>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormatVaultPlan {
    pub source_root: PathBuf,
    pub dest_root: PathBuf,
    pub mode: LayoutFormatMode,
    pub dry_run: bool,
    pub unorganized_count: usize,
    pub bundled_archive_count: usize,
    pub total_bytes_required: u64,
    pub items: Vec<FormatPlanItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormatApplyReport {
    pub applied_items: usize,
    pub skipped_collisions: Vec<String>,
    pub passthrough_count: usize,
    pub unbundled_count: usize,
    pub plain_copied_count: usize,
    pub inbox_routed_count: usize,
}

#[derive(Debug, Clone)]
pub struct FormatVaultOptions {
    pub dry_run: bool,
    pub mode: LayoutFormatMode,
    pub split_clumped_archives: bool,
    /// Runtime-only user passphrase (NEVER hardcoded in source/configs).
    pub runtime_passphrase: Option<String>,
    /// Test-only free-space override.
    pub available_bytes_override: Option<u64>,
}

impl Default for FormatVaultOptions {
    fn default() -> Self {
        Self {
            dry_run: true,
            mode: LayoutFormatMode::Copy,
            split_clumped_archives: true,
            runtime_passphrase: None,
            available_bytes_override: None,
        }
    }
}

/// Non-intrusive startup / dry-run layout scanner: inspects loose files, port bundles,
/// firmware/keys, and `.7z` headers WITHOUT modifying any files on disk.
pub fn plan_format_vault_layout(
    source_root: &Path,
    dest_root: &Path,
    opts: &FormatVaultOptions,
) -> Result<FormatVaultPlan, VaultLayoutError> {
    let mut items = Vec::new();
    let mut bundled_archive_count = 0usize;
    let mut total_bytes_required = 0u64;

    if !source_root.exists() {
        return Ok(FormatVaultPlan {
            source_root: source_root.to_path_buf(),
            dest_root: dest_root.to_path_buf(),
            mode: opts.mode,
            dry_run: opts.dry_run,
            unorganized_count: 0,
            bundled_archive_count: 0,
            total_bytes_required: 0,
            items,
        });
    }

    let canonical_set: BTreeSet<&str> = CANONICAL_DIRS.iter().copied().collect();

    let mut top_entries: Vec<PathBuf> = fs::read_dir(source_root)?
        .flatten()
        .map(|e| e.path())
        .collect();
    top_entries.sort();

    for path in top_entries {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if canonical_set.contains(name)
            || name.eq_ignore_ascii_case("development")
            || name.eq_ignore_ascii_case("docs")
            || name.eq_ignore_ascii_case("logs")
        {
            continue;
        }

        if path.is_dir() {
            let size_bytes = recursive_dir_size(&path);
            total_bytes_required = total_bytes_required.saturating_add(size_bytes);
            if looks_like_installed_port_bundle(&path) {
                let os = guess_port_os(&path, name);
                let gid = sanitize_slug(name);
                let target = resolve_target_path(VaultAssetKind::Port, name, Some(&gid), Some(os))?;
                items.push(FormatPlanItem {
                    source_rel_path: name.to_string(),
                    target_rel_path: target.rel_path,
                    action: FormatAction::PlainCopy,
                    asset_kind: VaultAssetKind::Port,
                    is_directory_bundle: true,
                    size_bytes,
                    encrypted_output: false,
                    reason: "Game port app folder — copies straight over.".into(),
                    split_children: Vec::new(),
                });
            } else {
                let target = resolve_target_path(VaultAssetKind::Inbox, name, None, None)?;
                items.push(FormatPlanItem {
                    source_rel_path: name.to_string(),
                    target_rel_path: target.rel_path,
                    action: FormatAction::RouteInbox,
                    asset_kind: VaultAssetKind::Inbox,
                    is_directory_bundle: true,
                    size_bytes,
                    encrypted_output: false,
                    reason: "Unknown folder — sent to Inbox so you can pick its game later.".into(),
                    split_children: Vec::new(),
                });
            }
            continue;
        }

        if !path.is_file() {
            continue;
        }

        let size_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        total_bytes_required = total_bytes_required.saturating_add(size_bytes);

        if is_system_firmware_or_key(name) {
            let target = resolve_target_path(VaultAssetKind::System, name, None, None)?;
            items.push(FormatPlanItem {
                source_rel_path: name.to_string(),
                target_rel_path: target.rel_path,
                action: FormatAction::Passthrough,
                asset_kind: VaultAssetKind::System,
                is_directory_bundle: false,
                size_bytes,
                encrypted_output: true,
                reason: "System firmware or keys — protected and kept hidden from your game list.".into(),
                split_children: Vec::new(),
            });
            continue;
        }

        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".7z") {
            let plan_item = inspect_7z_for_plan(&path, name, size_bytes, opts)?;
            if plan_item.action == FormatAction::UnbundleReencrypt {
                bundled_archive_count += 1;
            }
            items.push(plan_item);
            continue;
        }

        if lower.ends_with(".apk") {
            let os = if lower.contains("quest") || lower.contains("vr") {
                TargetOs::Quest
            } else {
                TargetOs::Android
            };
            let gid = sanitize_slug(Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or("port"));
            let target = resolve_target_path(VaultAssetKind::Port, name, Some(&gid), Some(os))?;
            items.push(FormatPlanItem {
                source_rel_path: name.to_string(),
                target_rel_path: target.rel_path,
                action: FormatAction::PlainCopy,
                asset_kind: VaultAssetKind::Port,
                is_directory_bundle: false,
                size_bytes,
                encrypted_output: false,
                reason: "Game port app — copies straight over.".into(),
                split_children: Vec::new(),
            });
            continue;
        }

        if is_save_file(name) {
            let gid = guess_game_id_from_filename(name).unwrap_or_else(|| "unsorted".into());
            let target = resolve_target_path(VaultAssetKind::Save, name, Some(&gid), None)?;
            items.push(FormatPlanItem {
                source_rel_path: name.to_string(),
                target_rel_path: target.rel_path,
                action: FormatAction::PlainCopy,
                asset_kind: VaultAssetKind::Save,
                is_directory_bundle: false,
                size_bytes,
                encrypted_output: false,
                reason: "Game save file — copies ready to use.".into(),
                split_children: Vec::new(),
            });
            continue;
        }

        if is_raw_game_image(name) {
            if let Some(gid) = guess_game_id_from_filename(name) {
                let target = resolve_target_path(VaultAssetKind::Game, name, Some(&gid), None)?;
                items.push(FormatPlanItem {
                    source_rel_path: name.to_string(),
                    target_rel_path: target.rel_path,
                    action: FormatAction::Passthrough,
                    asset_kind: VaultAssetKind::Game,
                    is_directory_bundle: false,
                    size_bytes,
                    encrypted_output: true,
                    reason: "Matched game file — ready to organize into your Games folder.".into(),
                    split_children: Vec::new(),
                });
            } else {
                let target = resolve_target_path(VaultAssetKind::Inbox, name, None, None)?;
                items.push(FormatPlanItem {
                    source_rel_path: name.to_string(),
                    target_rel_path: target.rel_path,
                    action: FormatAction::RouteInbox,
                    asset_kind: VaultAssetKind::Inbox,
                    is_directory_bundle: false,
                    size_bytes,
                    encrypted_output: false,
                    reason: "Unknown file — sent to Inbox so you can pick its game later.".into(),
                    split_children: Vec::new(),
                });
            }
            continue;
        }

        // Default: ambiguous loose files route safely to inbox/.
        let target = resolve_target_path(VaultAssetKind::Inbox, name, None, None)?;
        items.push(FormatPlanItem {
            source_rel_path: name.to_string(),
            target_rel_path: target.rel_path,
            action: FormatAction::RouteInbox,
            asset_kind: VaultAssetKind::Inbox,
            is_directory_bundle: false,
            size_bytes,
            encrypted_output: false,
            reason: "Unknown file — sent to Inbox so you can pick its game later.".into(),
            split_children: Vec::new(),
        });
    }

    Ok(FormatVaultPlan {
        source_root: source_root.to_path_buf(),
        dest_root: dest_root.to_path_buf(),
        mode: opts.mode,
        dry_run: opts.dry_run,
        unorganized_count: items.len(),
        bundled_archive_count,
        total_bytes_required,
        items,
    })
}

/// Apply a planned Copy-Into-New-Subsystem (default) or opt-in Move layout operation.
/// Enforces pre-flight destination free-space guard (`required + 512 MiB`) before touching disk,
/// never overwrites an existing destination file, and leaves legacy source files untouched in
/// `LayoutFormatMode::Copy`.
pub fn apply_format_vault_layout(
    plan: &FormatVaultPlan,
    opts: &FormatVaultOptions,
) -> Result<FormatApplyReport, VaultLayoutError> {
    if opts.dry_run {
        return Ok(FormatApplyReport {
            applied_items: 0,
            skipped_collisions: Vec::new(),
            passthrough_count: 0,
            unbundled_count: 0,
            plain_copied_count: 0,
            inbox_routed_count: 0,
        });
    }

    let available = match opts.available_bytes_override {
        Some(v) => v,
        None => query_available_space(&plan.dest_root)?,
    };
    check_preflight_free_space(plan.total_bytes_required, available)?;

    scaffold_canonical_dirs(&plan.dest_root)?;

    let mut report = FormatApplyReport {
        applied_items: 0,
        skipped_collisions: Vec::new(),
        passthrough_count: 0,
        unbundled_count: 0,
        plain_copied_count: 0,
        inbox_routed_count: 0,
    };

    for item in &plan.items {
        let src_path = plan.source_root.join(&item.source_rel_path);
        match item.action {
            FormatAction::Passthrough => {
                let dst_path = plan.dest_root.join(&item.target_rel_path);
                if dst_path.exists() {
                    report.skipped_collisions.push(item.target_rel_path.clone());
                    continue;
                }
                if let Some(parent) = dst_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                copy_or_move_file(&src_path, &dst_path, opts.mode)?;
                report.passthrough_count += 1;
                report.applied_items += 1;
            }
            FormatAction::PlainCopy => {
                let dst_path = plan.dest_root.join(&item.target_rel_path);
                if dst_path.exists() {
                    report.skipped_collisions.push(item.target_rel_path.clone());
                    continue;
                }
                if item.is_directory_bundle {
                    copy_dir_recursive(&src_path, &dst_path)?;
                    if opts.mode == LayoutFormatMode::Move {
                        let _ = fs::remove_dir_all(&src_path);
                    }
                } else {
                    if let Some(parent) = dst_path.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    copy_or_move_file(&src_path, &dst_path, opts.mode)?;
                }
                report.plain_copied_count += 1;
                report.applied_items += 1;
            }
            FormatAction::RouteInbox => {
                let dst_path = plan.dest_root.join(&item.target_rel_path);
                if dst_path.exists() {
                    report.skipped_collisions.push(item.target_rel_path.clone());
                    continue;
                }
                if item.is_directory_bundle {
                    copy_dir_recursive(&src_path, &dst_path)?;
                    if opts.mode == LayoutFormatMode::Move {
                        let _ = fs::remove_dir_all(&src_path);
                    }
                } else {
                    if let Some(parent) = dst_path.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    copy_or_move_file(&src_path, &dst_path, opts.mode)?;
                }
                report.inbox_routed_count += 1;
                report.applied_items += 1;
            }
            FormatAction::UnbundleReencrypt => {
                let pass_str = opts.runtime_passphrase.as_deref().unwrap_or("");
                let password = if pass_str.is_empty() {
                    Password::empty()
                } else {
                    Password::from(pass_str)
                };
                let mut reader = ArchiveReader::open(&src_path, password.clone())
                    .map_err(|e| VaultLayoutError::Archive(e.to_string()))?;

                let child_map: std::collections::HashMap<String, &SplitChildPreview> = item
                    .split_children
                    .iter()
                    .map(|c| (c.entry_name.clone(), c))
                    .collect();

                reader
                    .for_each_entries(|entry, data_reader| {
                        if entry.is_directory() {
                            return Ok(true);
                        }
                        let Some(child) = child_map.get(&entry.name) else {
                            return Ok(true);
                        };
                        let mut buf = Vec::new();
                        std::io::copy(data_reader, &mut buf)
                            .map_err(|e| sevenz_rust2::Error::Io(e, entry.name.clone().into()))?;

                        let dst_path = plan.dest_root.join(&child.target_rel_path);
                        if dst_path.exists() {
                            report.skipped_collisions.push(child.target_rel_path.clone());
                            return Ok(true);
                        }
                        if let Some(parent) = dst_path.parent() {
                            fs::create_dir_all(parent)
                                .map_err(|e| sevenz_rust2::Error::Io(e, entry.name.clone().into()))?;
                        }

                        if child.encrypted_output {
                            // Tiered Encryption Policy: proprietary games & system dumps are
                            // re-encrypted individually into standalone encrypted `.7z` archives.
                            if pass_str.is_empty() {
                                return Err(sevenz_rust2::Error::Other(
                                    "runtime passphrase required to re-encrypt proprietary split entry".into(),
                                ));
                            }
                            let inner_name = Path::new(&entry.name)
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or(&entry.name);
                            write_single_encrypted_7z(&dst_path, inner_name, &buf, pass_str)
                                .map_err(|e| sevenz_rust2::Error::Other(e.to_string().into()))?;
                        } else {
                            // Unencrypted Tier: ports, mods, and saves are written plain!
                            fs::write(&dst_path, &buf)
                                .map_err(|e| sevenz_rust2::Error::Io(e, entry.name.clone().into()))?;
                        }
                        Ok(true)
                    })
                    .map_err(|e| VaultLayoutError::Archive(e.to_string()))?;

                // Never delete original legacy bundle in default Copy mode.
                if opts.mode == LayoutFormatMode::Move {
                    let _ = fs::remove_file(&src_path);
                }
                report.unbundled_count += 1;
                report.applied_items += 1;
            }
        }
    }

    Ok(report)
}

/// Write a single file into a header-encrypted (`-mhe=on`) AES-256 `.7z` archive.
pub fn write_single_encrypted_7z(
    dest_7z: &Path,
    entry_name: &str,
    bytes: &[u8],
    passphrase: &str,
) -> Result<(), VaultLayoutError> {
    if passphrase.is_empty() {
        return Err(VaultLayoutError::PassphraseRequired(
            dest_7z.display().to_string(),
        ));
    }
    let mut writer = ArchiveWriter::create(dest_7z)
        .map_err(|e| VaultLayoutError::Archive(e.to_string()))?;
    let pw = Password::from(passphrase);
    writer.set_encrypt_header(true);
    writer.set_content_methods(vec![
        AesEncoderOptions::new(pw).into(),
        EncoderConfiguration::new(EncoderMethod::COPY),
    ]);
    let mut entry = ArchiveEntry::new_file(entry_name);
    entry.size = bytes.len() as u64;
    writer
        .push_archive_entry(entry, Some(Cursor::new(bytes)))
        .map_err(|e| VaultLayoutError::Archive(e.to_string()))?;
    writer
        .finish()
        .map_err(|e| VaultLayoutError::Archive(e.to_string()))?;
    Ok(())
}

fn inspect_7z_for_plan(
    path: &Path,
    filename: &str,
    size_bytes: u64,
    opts: &FormatVaultOptions,
) -> Result<FormatPlanItem, VaultLayoutError> {
    let pw = match &opts.runtime_passphrase {
        Some(p) if !p.is_empty() => Password::from(p.as_str()),
        _ => Password::empty(),
    };

    // Inspect archive header/file listings WITHOUT extracting any payload bytes.
    let archive_res = ArchiveReader::open(path, pw);
    let Ok(reader) = archive_res else {
        // Encrypted archive without runtime passphrase: pass through untouched if identifiable
        // as a single package (`pkg_XXX.7z`), otherwise route to inbox/.
        let stem = Path::new(filename)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(filename);
        if let Some(gid) = guess_game_id_from_filename(filename) {
            let target = resolve_target_path(VaultAssetKind::Game, filename, Some(&gid), None)?;
            return Ok(FormatPlanItem {
                source_rel_path: filename.to_string(),
                target_rel_path: target.rel_path,
                action: FormatAction::Passthrough,
                asset_kind: VaultAssetKind::Game,
                is_directory_bundle: false,
                size_bytes,
                encrypted_output: true,
                reason: "Already protected & ready — copies straight over.".into(),
                split_children: Vec::new(),
            });
        }
        let target = resolve_target_path(VaultAssetKind::Inbox, stem, None, None)?;
        return Ok(FormatPlanItem {
            source_rel_path: filename.to_string(),
            target_rel_path: target.rel_path,
            action: FormatAction::RouteInbox,
            asset_kind: VaultAssetKind::Inbox,
            is_directory_bundle: false,
            size_bytes,
            encrypted_output: false,
            reason: "Protected archive — enter your vault passphrase or pick its game in Inbox.".into(),
            split_children: Vec::new(),
        });
    };

    let file_entries: Vec<String> = reader
        .archive()
        .files
        .iter()
        .filter(|e| !e.is_directory())
        .map(|e| e.name.clone())
        .collect();

    if file_entries.is_empty() {
        let target = resolve_target_path(VaultAssetKind::Inbox, filename, None, None)?;
        return Ok(FormatPlanItem {
            source_rel_path: filename.to_string(),
            target_rel_path: target.rel_path,
            action: FormatAction::RouteInbox,
            asset_kind: VaultAssetKind::Inbox,
            is_directory_bundle: false,
            size_bytes,
            encrypted_output: false,
            reason: "Empty archive — sent to Inbox.".into(),
            split_children: Vec::new(),
        });
    }

    // Classify every entry inside the archive.
    let mut children = Vec::new();
    let mut game_ids = BTreeSet::new();
    let mut kinds = BTreeSet::new();

    for entry_name in &file_entries {
        let base = Path::new(entry_name)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(entry_name);
        let (kind, gid, os) = classify_inner_entry(entry_name, base);
        kinds.insert(kind as u8);
        if kind == VaultAssetKind::Game {
            game_ids.insert(gid.clone());
        }
        let out_filename = if kind.requires_encryption() {
            format!("{}.7z", sanitize_slug(base))
        } else {
            base.to_string()
        };
        let resolved = resolve_target_path(kind, &out_filename, Some(&gid), os)?;
        children.push(SplitChildPreview {
            entry_name: entry_name.clone(),
            target_rel_path: resolved.rel_path,
            asset_kind: kind,
            encrypted_output: kind.requires_encryption(),
        });
    }

    let is_clumped = opts.split_clumped_archives
        && (game_ids.len() > 1 || (kinds.len() > 1 && !game_ids.is_empty()));

    if is_clumped {
        return Ok(FormatPlanItem {
            source_rel_path: filename.to_string(),
            target_rel_path: format!("Splits {} files into clean folders", children.len()),
            action: FormatAction::UnbundleReencrypt,
            asset_kind: VaultAssetKind::Game,
            is_directory_bundle: false,
            size_bytes,
            encrypted_output: true,
            reason: format!(
                "Pack with {} item{} — splits into clean folders (games protected, mods & saves ready to use).",
                children.len(),
                if children.len() == 1 { "" } else { "s" }
            ),
            split_children: children,
        });
    }

    // Single-game or single-system encrypted archive -> SMART PASSTHROUGH (zero decryption!)
    if game_ids.len() == 1 && kinds.len() == 1 {
        let gid = game_ids.into_iter().next().unwrap();
        let target = resolve_target_path(VaultAssetKind::Game, filename, Some(&gid), None)?;
        return Ok(FormatPlanItem {
            source_rel_path: filename.to_string(),
            target_rel_path: target.rel_path,
            action: FormatAction::Passthrough,
            asset_kind: VaultAssetKind::Game,
            is_directory_bundle: false,
            size_bytes,
            encrypted_output: true,
            reason: "Already protected & ready — copies straight over.".into(),
            split_children: Vec::new(),
        });
    }

    if children.iter().all(|c| c.asset_kind == VaultAssetKind::System) {
        let target = resolve_target_path(VaultAssetKind::System, filename, None, None)?;
        return Ok(FormatPlanItem {
            source_rel_path: filename.to_string(),
            target_rel_path: target.rel_path,
            action: FormatAction::Passthrough,
            asset_kind: VaultAssetKind::System,
            is_directory_bundle: false,
            size_bytes,
            encrypted_output: true,
            reason: "System firmware or keys — protected and kept hidden from your game list.".into(),
            split_children: Vec::new(),
        });
    }

    let target = resolve_target_path(VaultAssetKind::Inbox, filename, None, None)?;
    Ok(FormatPlanItem {
        source_rel_path: filename.to_string(),
        target_rel_path: target.rel_path,
        action: FormatAction::RouteInbox,
        asset_kind: VaultAssetKind::Inbox,
        is_directory_bundle: false,
        size_bytes,
        encrypted_output: false,
        reason: "Unknown file — sent to Inbox so you can pick its game later.".into(),
        split_children: Vec::new(),
    })
}

fn classify_inner_entry(entry_path: &str, base: &str) -> (VaultAssetKind, String, Option<TargetOs>) {
    let lower_path = entry_path.to_ascii_lowercase();
    let lower = base.to_ascii_lowercase();

    if is_system_firmware_or_key(base) {
        return (VaultAssetKind::System, "system".into(), None);
    }
    if lower.ends_with(".apk") || lower_path.contains("ports/") {
        let os = if lower_path.contains("quest") || lower.contains("quest") || lower.contains("vr") {
            TargetOs::Quest
        } else if lower.ends_with(".apk") || lower_path.contains("android") {
            TargetOs::Android
        } else if lower_path.contains("linux") {
            TargetOs::Linux
        } else {
            TargetOs::Windows
        };
        let gid = guess_game_id_from_filename(base).unwrap_or_else(|| sanitize_slug(base));
        return (VaultAssetKind::Port, gid, Some(os));
    }
    if lower_path.contains("mods/") || lower.ends_with(".otr") || lower.ends_with(".o2r") || lower.ends_with(".bps") {
        let gid = guess_game_id_from_filename(base).unwrap_or_else(|| "shared".into());
        return (VaultAssetKind::Mod, gid, None);
    }
    if lower_path.contains("saves/") || is_save_file(base) {
        let gid = guess_game_id_from_filename(base).unwrap_or_else(|| "shared".into());
        return (VaultAssetKind::Save, gid, None);
    }
    if is_raw_game_image(base) {
        let gid = guess_game_id_from_filename(base).unwrap_or_else(|| {
            sanitize_slug(Path::new(base).file_stem().and_then(|s| s.to_str()).unwrap_or("game"))
        });
        return (VaultAssetKind::Game, gid, None);
    }
    (VaultAssetKind::Inbox, "inbox".into(), None)
}

fn is_system_firmware_or_key(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "prod.keys"
        || lower == "title.keys"
        || lower.ends_with(".keys")
        || lower.contains("firmware")
        || lower.contains("bios")
        || lower.contains("nand")
}

fn is_raw_game_image(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".rvz", ".iso", ".wia", ".gcz", ".wbfs", ".ciso", ".z64", ".n64", ".v64", ".sfc", ".smc", ".nds", ".nsp", ".xci"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn is_save_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".sav", ".srm", ".eep", ".fla", ".sra", ".gci", ".mcd", ".dsv"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn looks_like_installed_port_bundle(dir: &Path) -> bool {
    let Ok(rd) = fs::read_dir(dir) else {
        return false;
    };
    let mut has_binary = false;
    let mut file_count = 0usize;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_file() {
            file_count += 1;
            let n = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if n == "port.json"
                || n.ends_with(".exe")
                || n.ends_with(".dll")
                || n.ends_with(".so")
                || n.ends_with(".appimage")
                || n.ends_with(".apk")
            {
                has_binary = true;
            }
        }
    }
    has_binary && file_count >= 1
}

fn guess_port_os(dir: &Path, dir_name: &str) -> TargetOs {
    let lower = dir_name.to_ascii_lowercase();
    if lower.contains("quest") {
        return TargetOs::Quest;
    }
    if lower.contains("android") {
        return TargetOs::Android;
    }
    if lower.contains("linux") {
        return TargetOs::Linux;
    }
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            if n.ends_with(".apk") {
                return TargetOs::Android;
            }
            if n.ends_with(".exe") || n.ends_with(".dll") {
                return TargetOs::Windows;
            }
            if n.ends_with(".appimage") {
                return TargetOs::Linux;
            }
        }
    }
    TargetOs::Windows
}

/// Conservative game ID detector — ONLY matches explicit Disc IDs (`GZLE01`, `GZ2E01`, `GMSE01`)
/// or explicit `pkg_XXX` IDs; never guesses ambiguous loose filenames with brittle regexes.
fn guess_game_id_from_filename(name: &str) -> Option<String> {
    let stem = Path::new(name).file_stem()?.to_str()?;
    let upper = stem.to_ascii_uppercase();
    // Exact 6-char GameCube/Wii Disc ID prefix (e.g. GZLE01, GZ2E01, GMSE01, RMGE01)
    let first_tok = upper
        .split(['_', '-', '.', ' '])
        .next()
        .unwrap_or("");
    if first_tok.len() == 6
        && first_tok.bytes().all(|b| b.is_ascii_alphanumeric())
        && matches!(first_tok.as_bytes()[0], b'G' | b'R' | b'S' | b'D' | b'P' | b'W')
        && first_tok.as_bytes()[4..6].iter().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
    {
        return Some(first_tok.to_string());
    }
    if stem.to_ascii_lowercase().starts_with("pkg_") {
        return Some(sanitize_slug(stem));
    }
    None
}

fn sanitize_slug(input: &str) -> String {
    input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_matches('_')
        .to_string()
}

fn copy_or_move_file(src: &Path, dst: &Path, mode: LayoutFormatMode) -> Result<(), VaultLayoutError> {
    fs::copy(src, dst)?;
    if mode == LayoutFormatMode::Move {
        fs::remove_file(src)?;
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), VaultLayoutError> {
    for entry in WalkDir::new(src).follow_links(false).into_iter().filter_map(|e| e.ok()) {
        let rel = entry.path().strip_prefix(src).unwrap();
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target)?;
        } else if entry.file_type().is_file() {
            if let Some(p) = target.parent() {
                fs::create_dir_all(p)?;
            }
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rvz_convert::PREFLIGHT_BUFFER_BYTES;

    #[test]
    fn vault_layout_tiered_encryption_passthrough_unbundle_and_copy_mode() {
        let base = std::env::temp_dir().join(format!("gx_layout_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let legacy = base.join("legacy_vault");
        let clean = base.join("canonical_vault");
        fs::create_dir_all(&legacy).unwrap();

        let runtime_pw = "test-runtime-passphrase-never-hardcoded";

        // 1. Single-game encrypted `.7z` -> MUST pass through untouched (zero decrypt/re-encrypt).
        let single_pkg = legacy.join("GZLE01_single.7z");
        write_single_encrypted_7z(&single_pkg, "GZLE01.rvz", b"wind-waker-rvz-bytes", runtime_pw)
            .unwrap();
        let single_orig_hash = blake3::hash(&fs::read(&single_pkg).unwrap());

        // 2. Clumped multi-game + port + save encrypted `.7z` -> MUST unbundle, re-encrypt games
        //    and write extracted port APK & save UNENCRYPTED!
        let clumped_pkg = legacy.join("clumped_pack.7z");
        {
            let mut w = ArchiveWriter::create(&clumped_pkg).unwrap();
            w.set_encrypt_header(true);
            w.set_content_methods(vec![
                AesEncoderOptions::new(Password::from(runtime_pw)).into(),
                EncoderConfiguration::new(EncoderMethod::COPY),
            ]);
            for (name, data) in [
                ("GZ2E01.rvz", b"twilight-princess-bytes".as_slice()),
                ("GMSE01.rvz", b"sunshine-bytes".as_slice()),
                ("ports/android/mareshine.apk", b"plain-apk-bytes".as_slice()),
                ("saves/GMSE01_slot1.sav", b"plain-save-bytes".as_slice()),
            ] {
                let mut e = ArchiveEntry::new_file(name);
                e.size = data.len() as u64;
                w.push_archive_entry(e, Some(Cursor::new(data))).unwrap();
            }
            w.finish().unwrap();
        }

        // 3. Installed port directory -> MUST stay indivisible & unencrypted!
        let port_dir = legacy.join("ShipOfHarkinian_Windows");
        fs::create_dir_all(&port_dir).unwrap();
        fs::write(port_dir.join("soh.exe"), b"exe").unwrap();
        fs::write(port_dir.join("SDL2.dll"), b"dll").unwrap();
        fs::write(port_dir.join("README.txt"), b"readme").unwrap();

        // 4. Firmware / keys -> MUST route to encrypted system/ (hidden from Games).
        fs::write(legacy.join("prod.keys"), b"key-data").unwrap();

        // 5. Ambiguous loose file -> MUST route to inbox/.
        fs::write(legacy.join("random_notes_maybe_mod.zip"), b"mystery").unwrap();

        // Dry-run plan (default Copy mode) MUST NOT alter legacy or create destination files.
        let dry_opts = FormatVaultOptions {
            dry_run: true,
            mode: LayoutFormatMode::Copy,
            split_clumped_archives: true,
            runtime_passphrase: Some(runtime_pw.into()),
            available_bytes_override: Some(PREFLIGHT_BUFFER_BYTES + 50_000_000),
        };
        let plan = plan_format_vault_layout(&legacy, &clean, &dry_opts).unwrap();
        assert_eq!(plan.bundled_archive_count, 1);
        assert_eq!(plan.unorganized_count, 5);
        assert!(!clean.exists());

        // Low-space guard MUST abort before touching destination.
        let low_space_opts = FormatVaultOptions {
            dry_run: false,
            available_bytes_override: Some(1024),
            ..dry_opts.clone()
        };
        assert!(matches!(
            apply_format_vault_layout(&plan, &low_space_opts).unwrap_err(),
            VaultLayoutError::InsufficientSpace { .. }
        ));
        assert!(!clean.exists());

        // Apply with default Copy mode: populates canonical subsystem & leaves legacy untouched!
        let apply_opts = FormatVaultOptions {
            dry_run: false,
            ..dry_opts
        };
        let report = apply_format_vault_layout(&plan, &apply_opts).unwrap();
        assert_eq!(report.passthrough_count, 2); // single_pkg + prod.keys
        assert_eq!(report.unbundled_count, 1);
        assert_eq!(report.plain_copied_count, 1); // ShipOfHarkinian_Windows indivisible
        assert_eq!(report.inbox_routed_count, 1);

        // Legacy source files MUST remain completely untouched!
        assert!(single_pkg.exists());
        assert!(clumped_pkg.exists());
        assert!(port_dir.join("soh.exe").exists());
        assert!(legacy.join("prod.keys").exists());

        // Single-game archive passed through byte-for-byte without decrypting!
        let copied_single = clean.join("games/GZLE01/GZLE01_single.7z");
        assert!(copied_single.exists());
        assert_eq!(blake3::hash(&fs::read(&copied_single).unwrap()), single_orig_hash);

        // Clumped games were split & individually re-encrypted (unreadable without password!).
        let split_tp = clean.join("games/GZ2E01/GZ2E01_rvz.7z");
        let split_sms = clean.join("games/GMSE01/GMSE01_rvz.7z");
        assert!(split_tp.exists());
        assert!(split_sms.exists());
        assert!(
            ArchiveReader::open(&split_tp, Password::empty()).is_err(),
            "Split proprietary game MUST be encrypted"
        );
        let mut dec = ArchiveReader::open(&split_tp, Password::from(runtime_pw)).unwrap();
        assert_eq!(dec.read_file("GZ2E01.rvz").unwrap(), b"twilight-princess-bytes");

        // Extracted port APK & save MUST be written plain / UNENCRYPTED!
        let plain_apk = clean.join("ports/android/mareshine_apk/mareshine.apk");
        let plain_save = clean.join("saves/GMSE01/GMSE01_slot1.sav");
        assert_eq!(fs::read(&plain_apk).unwrap(), b"plain-apk-bytes");
        assert_eq!(fs::read(&plain_save).unwrap(), b"plain-save-bytes");

        // Installed port folder stayed indivisible with all relative files intact!
        let copied_port = clean.join("ports/windows/ShipOfHarkinian_Windows/ShipOfHarkinian_Windows");
        assert!(copied_port.join("soh.exe").exists());
        assert!(copied_port.join("SDL2.dll").exists());
        assert!(copied_port.join("README.txt").exists());

        // Firmware/keys routed to system/; ambiguous zip routed to inbox/.
        assert!(clean.join("system/prod.keys").exists());
        assert!(clean.join("inbox/random_notes_maybe_mod.zip").exists());

        let _ = fs::remove_dir_all(&base);
    }
}
