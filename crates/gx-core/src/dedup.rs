//! Step B3 — Scoped Duplicate Watcher + Quarantine-First Trash (`dedup`).
//!
//! Guarantees:
//! * Watches ONLY `games/`, `mods/`, `inbox/`, and explicit legacy scan folders.
//! * Skips loose files inside `ports/` and files `< 1 MiB` (prevents false positives on DLLs/READMEs).
//! * Fast 3-point partial hash (first 64 KiB + middle 64 KiB + last 64 KiB) so same-size
//!   GameCube (1,459,978,240 B) and Wii (4,699,979,776 B) ISOs NEVER false-collide.
//! * Computes full streaming BLAKE3 ONLY when `(size, partial_hash)` collides (or when missing from cache),
//!   caching `(rel_path, size, mtime, partial_hash, blake3_hash)` in `.gx/gx.db`.
//! * Distinguishes Exact Duplicates from Format Variants (`.rvz` + `.iso` sharing the same `game_id`).
//! * Quarantine-First Resolution (ZERO hard-deletes during dedup): moves resolved duplicates into
//!   `.gx_quarantine/<timestamp>_<id>/` with `manifest.json` for 1-click restore.
//! * Supports persistent `ignore_pair` in `.gx/dedup_ignore.json`.

use crate::mandates::{RunnerKind, VaultAssetKind, DIR_META, DIR_QUARANTINE};
use crate::vault_db::{normalize_rel_path, VaultDbError, VaultFileHealth, VaultFileRecord, VaultHandle};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use thiserror::Error;
use uuid::Uuid;
use walkdir::WalkDir;

pub const MIN_DEDUP_SIZE_BYTES: u64 = 1024 * 1024; // 1 MiB
pub const PARTIAL_SLICE_BYTES: usize = 64 * 1024; // 64 KiB
pub const DEDUP_IGNORE_REL: &str = ".gx/dedup_ignore.json";

#[derive(Debug, Error)]
pub enum DedupError {
    #[error("quarantine item not found: {0}")]
    QuarantineNotFound(String),
    #[error("refusing to purge quarantine item without explicit confirm=true")]
    PurgeConfirmationRequired,
    #[error("destination already exists while restoring from quarantine: {0}")]
    RestoreCollision(String),
    #[error("vault DB error: {0}")]
    Db(#[from] VaultDbError),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DuplicateKind {
    ExactDuplicate,
    FormatVariant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicatePair {
    pub id: String,
    pub kind: DuplicateKind,
    pub game_id: Option<String>,
    pub canonical_rel_path: String,
    pub other_rel_path: String,
    pub size_bytes: u64,
    pub blake3_a: Option<String>,
    pub blake3_b: Option<String>,
    pub ignored: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuarantineManifest {
    pub id: String,
    pub original_rel_path: String,
    pub quarantined_rel_path: String,
    pub blake3_hash: String,
    pub size_bytes: u64,
    pub quarantined_at: DateTime<Utc>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IngestGuardOutcome {
    Allow,
    AlreadyPresent { existing_rel_path: String },
    PathConflict { existing_rel_path: String },
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct IgnoreFile {
    pairs: Vec<(String, String)>,
}

/// Computes the 3-point partial BLAKE3 fingerprint: first 64 KiB + middle 64 KiB + last 64 KiB.
/// Ensures identical-size GC/Wii ISOs with differing middle data do not false-collide.
pub fn compute_three_point_partial_hash(path: &Path) -> Result<String, std::io::Error> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let mut hasher = blake3::Hasher::new();
    hasher.update(&len.to_le_bytes());

    if len <= (PARTIAL_SLICE_BYTES as u64) * 3 {
        let mut all = Vec::with_capacity(len as usize);
        file.read_to_end(&mut all)?;
        hasher.update(&all);
        return Ok(hasher.finalize().to_hex().to_string());
    }

    let mut buf = vec![0u8; PARTIAL_SLICE_BYTES];

    // 1. First 64 KiB
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut buf)?;
    hasher.update(&buf);

    // 2. Middle 64 KiB
    let mid_offset = (len / 2).saturating_sub((PARTIAL_SLICE_BYTES / 2) as u64);
    file.seek(SeekFrom::Start(mid_offset))?;
    file.read_exact(&mut buf)?;
    hasher.update(&buf);

    // 3. Last 64 KiB
    let end_offset = len.saturating_sub(PARTIAL_SLICE_BYTES as u64);
    file.seek(SeekFrom::Start(end_offset))?;
    file.read_exact(&mut buf)?;
    hasher.update(&buf);

    Ok(hasher.finalize().to_hex().to_string())
}

/// Full streaming BLAKE3 hash (1 MiB buffer — never loads multi-GB discs into RAM).
pub fn compute_full_blake3(path: &Path) -> Result<String, std::io::Error> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Check ingest/conversion guard before download, peer transfer, or RVZ->ISO conversion:
/// skips if exact hash is `AlreadyPresent`; halts with `PathConflict` if a different file
/// already occupies `target_rel_path`.
pub fn check_ingest_guard(
    vault: &VaultHandle,
    target_rel_path: &str,
    incoming_blake3: Option<&str>,
) -> Result<IngestGuardOutcome, DedupError> {
    let norm_target = normalize_rel_path(target_rel_path)?;
    if let Some(hash) = incoming_blake3 {
        if let Some(existing) = vault.find_by_blake3(hash)? {
            return Ok(IngestGuardOutcome::AlreadyPresent {
                existing_rel_path: existing.rel_path,
            });
        }
    }
    let abs_target = vault.root().join(&norm_target);
    if abs_target.exists() {
        return Ok(IngestGuardOutcome::PathConflict {
            existing_rel_path: norm_target,
        });
    }
    Ok(IngestGuardOutcome::Allow)
}

/// Scan the scoped vault folders (`games/`, `mods/`, `inbox/`, plus any explicitly supplied
/// legacy relative folders) for Exact Duplicates and Format Variants.
/// Skips `ports/` and files smaller than `min_size_bytes` (`MIN_DEDUP_SIZE_BYTES = 1 MiB`).
pub fn scan_duplicates(
    vault: &VaultHandle,
    extra_legacy_rel_dirs: &[&str],
    min_size_bytes: u64,
) -> Result<Vec<DuplicatePair>, DedupError> {
    let mut scan_dirs: Vec<String> = vec!["games".into(), "mods".into(), "inbox".into()];
    for d in extra_legacy_rel_dirs {
        if let Ok(norm) = normalize_rel_path(d) {
            if !norm.starts_with("ports") && !scan_dirs.contains(&norm) {
                scan_dirs.push(norm);
            }
        }
    }

    let ignored_pairs = load_ignored_pairs(vault.root());

    // Step 1: Collect scoped files >= min_size_bytes and compute/reuse 3-point partial hash.
    struct ScannedFile {
        rel_path: String,
        game_id: Option<String>,
        ext: String,
        size: u64,
        partial_hash: String,
        blake3_hash: Option<String>,
    }

    let mut scanned = Vec::new();

    for rel_dir in &scan_dirs {
        let abs_dir = vault.root().join(rel_dir);
        if !abs_dir.exists() {
            continue;
        }
        for entry in WalkDir::new(&abs_dir)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let meta = match fs::metadata(path) {
                Ok(m) => m,
                Err(_) => continue,
            };
            let size = meta.len();
            if size < min_size_bytes {
                continue;
            }
            let Ok(rel_os) = path.strip_prefix(vault.root()) else {
                continue;
            };
            let rel_path = rel_os.to_string_lossy().replace('\\', "/");
            // Never watch loose files inside ports/, .gx/, or .gx_quarantine/.
            if rel_path.starts_with("ports/")
                || rel_path.starts_with(".gx/")
                || rel_path.starts_with(".gx_quarantine/")
            {
                continue;
            }

            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);

            let cached = vault.get_file(&rel_path)?;
            let (partial_hash, cached_blake3) = match &cached {
                Some(c)
                    if c.size_bytes == size
                        && c.mtime_unix == mtime
                        && c.partial_hash.is_some() =>
                {
                    (c.partial_hash.clone().unwrap(), c.blake3_hash.clone())
                }
                _ => (compute_three_point_partial_hash(path)?, None),
            };

            let game_id = infer_game_id_from_rel(&rel_path);
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();

            // Cache fingerprint in .gx/gx.db so large drives don't re-hash unchanged files.
            let asset_kind = if rel_path.starts_with("games/") {
                VaultAssetKind::Game
            } else if rel_path.starts_with("mods/") {
                VaultAssetKind::Mod
            } else {
                VaultAssetKind::Inbox
            };
            vault.upsert_file(&VaultFileRecord {
                rel_path: rel_path.clone(),
                asset_kind,
                game_id: game_id.clone(),
                target_os: None,
                runner_kind: RunnerKind::NativePort,
                encrypted: asset_kind.requires_encryption(),
                size_bytes: size,
                mtime_unix: mtime,
                partial_hash: Some(partial_hash.clone()),
                blake3_hash: cached_blake3.clone(),
                verify_status: cached
                    .as_ref()
                    .map(|c| c.verify_status.clone())
                    .unwrap_or(VaultFileHealth::Unverified),
                last_verified_at: cached.and_then(|c| c.last_verified_at),
            })?;

            scanned.push(ScannedFile {
                rel_path,
                game_id,
                ext,
                size,
                partial_hash,
                blake3_hash: cached_blake3,
            });
        }
    }

    // Step 2: Group by (size, partial_hash); compute full streaming BLAKE3 ONLY on collisions!
    let mut by_partial: BTreeMap<(u64, String), Vec<usize>> = BTreeMap::new();
    for (idx, item) in scanned.iter().enumerate() {
        by_partial
            .entry((item.size, item.partial_hash.clone()))
            .or_default()
            .push(idx);
    }

    let mut pairs = Vec::new();
    let mut seen_exact: BTreeSet<(String, String)> = BTreeSet::new();

    for indices in by_partial.values() {
        if indices.len() < 2 {
            continue;
        }
        // Compute full streaming BLAKE3 for colliding candidates only.
        for &idx in indices {
            if scanned[idx].blake3_hash.is_none() {
                let abs = vault.root().join(&scanned[idx].rel_path);
                let full = compute_full_blake3(&abs)?;
                scanned[idx].blake3_hash = Some(full.clone());
                if let Some(mut rec) = vault.get_file(&scanned[idx].rel_path)? {
                    rec.blake3_hash = Some(full);
                    vault.upsert_file(&rec)?;
                }
            }
        }

        // Group colliding candidates by exact full BLAKE3 hash.
        let mut by_full: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for &idx in indices {
            if let Some(h) = &scanned[idx].blake3_hash {
                by_full.entry(h.clone()).or_default().push(idx);
            }
        }

        for (hash, group) in by_full {
            if group.len() < 2 {
                continue;
            }
            // Prefer canonical `games/` path first.
            let mut sorted_group = group.clone();
            sorted_group.sort_by_key(|&i| (!scanned[i].rel_path.starts_with("games/"), scanned[i].rel_path.clone()));
            let canonical_idx = sorted_group[0];
            for &other_idx in &sorted_group[1..] {
                let a = &scanned[canonical_idx];
                let b = &scanned[other_idx];
                let pair_key = canonical_pair_key(&a.rel_path, &b.rel_path);
                seen_exact.insert(pair_key.clone());
                pairs.push(DuplicatePair {
                    id: format!("dup-{}", &hash[..12]),
                    kind: DuplicateKind::ExactDuplicate,
                    game_id: a.game_id.clone().or_else(|| b.game_id.clone()),
                    canonical_rel_path: a.rel_path.clone(),
                    other_rel_path: b.rel_path.clone(),
                    size_bytes: a.size,
                    blake3_a: Some(hash.clone()),
                    blake3_b: Some(hash.clone()),
                    ignored: ignored_pairs.contains(&pair_key),
                });
            }
        }
    }

    // Step 3: Detect Format Variants (e.g., GZLE01.rvz + GZLE01.iso sharing the same game_id).
    let mut by_game: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (idx, item) in scanned.iter().enumerate() {
        if let Some(gid) = &item.game_id {
            by_game.entry(gid.clone()).or_default().push(idx);
        }
    }
    for (gid, group) in by_game {
        if group.len() < 2 {
            continue;
        }
        for i in 0..group.len() {
            for j in (i + 1)..group.len() {
                let a = &scanned[group[i]];
                let b = &scanned[group[j]];
                if a.ext == b.ext || a.ext.is_empty() || b.ext.is_empty() {
                    continue;
                }
                let pair_key = canonical_pair_key(&a.rel_path, &b.rel_path);
                if seen_exact.contains(&pair_key) {
                    continue;
                }
                pairs.push(DuplicatePair {
                    id: format!("var-{}-{}", gid, i * 31 + j),
                    kind: DuplicateKind::FormatVariant,
                    game_id: Some(gid.clone()),
                    canonical_rel_path: a.rel_path.clone(),
                    other_rel_path: b.rel_path.clone(),
                    size_bytes: a.size.max(b.size),
                    blake3_a: a.blake3_hash.clone(),
                    blake3_b: b.blake3_hash.clone(),
                    ignored: ignored_pairs.contains(&pair_key),
                });
            }
        }
    }

    Ok(pairs)
}

/// Persist an ignored pair (such as an intentional `.rvz` + `.iso` format variant) in
/// `.gx/dedup_ignore.json`.
pub fn ignore_pair(vault_root: &Path, rel_a: &str, rel_b: &str) -> Result<(), DedupError> {
    let a = normalize_rel_path(rel_a)?;
    let b = normalize_rel_path(rel_b)?;
    let key = canonical_pair_key(&a, &b);

    let path = vault_root.join(DEDUP_IGNORE_REL);
    let mut file_data: IgnoreFile = if path.exists() {
        serde_json::from_str(&fs::read_to_string(&path)?)?
    } else {
        IgnoreFile::default()
    };
    if !file_data.pairs.contains(&key) {
        file_data.pairs.push(key);
    }
    fs::create_dir_all(vault_root.join(DIR_META))?;
    fs::write(path, serde_json::to_string_pretty(&file_data)?)?;
    Ok(())
}

/// Quarantine-First Duplicate Resolution: NEVER hard-deletes!
/// Moves `remove_rel_path` into `.gx_quarantine/<timestamp>_<id>/` alongside `manifest.json`.
pub fn move_to_quarantine(
    vault: &VaultHandle,
    remove_rel_path: &str,
    reason: impl Into<String>,
) -> Result<QuarantineManifest, DedupError> {
    let orig_rel = normalize_rel_path(remove_rel_path)?;
    let src_abs = vault.root().join(&orig_rel);
    if !src_abs.is_file() {
        return Err(DedupError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("file not found: {orig_rel}"),
        )));
    }

    let size_bytes = fs::metadata(&src_abs)?.len();
    let blake3_hash = match vault.get_file(&orig_rel)?.and_then(|r| r.blake3_hash) {
        Some(h) => h,
        None => compute_full_blake3(&src_abs)?,
    };

    let now = Utc::now();
    let short_id = &Uuid::new_v4().to_string()[..8];
    let folder_name = format!("{}_{}", now.format("%Y%m%dT%H%M%SZ"), short_id);
    let q_dir_rel = format!("{DIR_QUARANTINE}/{folder_name}");
    let q_dir_abs = vault.root().join(&q_dir_rel);
    fs::create_dir_all(&q_dir_abs)?;

    let fname = src_abs
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("payload.bin");
    let dst_abs = q_dir_abs.join(fname);
    let quarantined_rel_path = format!("{q_dir_rel}/{fname}");

    // Move atomically if same filesystem, fallback to copy+remove across mounts.
    if fs::rename(&src_abs, &dst_abs).is_err() {
        fs::copy(&src_abs, &dst_abs)?;
        fs::remove_file(&src_abs)?;
    }

    let manifest = QuarantineManifest {
        id: folder_name,
        original_rel_path: orig_rel.clone(),
        quarantined_rel_path,
        blake3_hash,
        size_bytes,
        quarantined_at: now,
        reason: reason.into(),
    };
    fs::write(
        q_dir_abs.join("manifest.json"),
        serde_json::to_string_pretty(&manifest)?,
    )?;

    let _ = vault.delete_file_record(&orig_rel);
    Ok(manifest)
}

/// List all quarantined items in `.gx_quarantine/`.
pub fn list_quarantine(vault_root: &Path) -> Result<Vec<QuarantineManifest>, DedupError> {
    let q_root = vault_root.join(DIR_QUARANTINE);
    if !q_root.exists() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for entry in fs::read_dir(&q_root)?.flatten() {
        let m_path = entry.path().join("manifest.json");
        if m_path.is_file() {
            if let Ok(raw) = fs::read_to_string(&m_path) {
                if let Ok(m) = serde_json::from_str::<QuarantineManifest>(&raw) {
                    items.push(m);
                }
            }
        }
    }
    items.sort_by(|a, b| b.quarantined_at.cmp(&a.quarantined_at));
    Ok(items)
}

/// Restore a quarantined item cleanly back to its original relative path (never clobbers).
pub fn restore_from_quarantine(vault: &VaultHandle, quarantine_id: &str) -> Result<PathBuf, DedupError> {
    let q_dir = vault.root().join(DIR_QUARANTINE).join(quarantine_id);
    let m_path = q_dir.join("manifest.json");
    if !m_path.is_file() {
        return Err(DedupError::QuarantineNotFound(quarantine_id.into()));
    }
    let manifest: QuarantineManifest = serde_json::from_str(&fs::read_to_string(&m_path)?)?;
    let src_abs = vault.root().join(&manifest.quarantined_rel_path);
    let dst_abs = vault.resolve_abs(&manifest.original_rel_path)?;

    if dst_abs.exists() {
        return Err(DedupError::RestoreCollision(manifest.original_rel_path));
    }
    if let Some(parent) = dst_abs.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::rename(&src_abs, &dst_abs).is_err() {
        fs::copy(&src_abs, &dst_abs)?;
        fs::remove_file(&src_abs)?;
    }
    let _ = fs::remove_dir_all(&q_dir);
    Ok(dst_abs)
}

/// Permanently purge a quarantine item ONLY when `confirm == true`.
pub fn purge_quarantine_item(
    vault_root: &Path,
    quarantine_id: &str,
    confirm: bool,
) -> Result<(), DedupError> {
    if !confirm {
        return Err(DedupError::PurgeConfirmationRequired);
    }
    let q_dir = vault_root.join(DIR_QUARANTINE).join(quarantine_id);
    if !q_dir.exists() {
        return Err(DedupError::QuarantineNotFound(quarantine_id.into()));
    }
    fs::remove_dir_all(&q_dir)?;
    Ok(())
}

fn load_ignored_pairs(vault_root: &Path) -> BTreeSet<(String, String)> {
    let path = vault_root.join(DEDUP_IGNORE_REL);
    let Ok(raw) = fs::read_to_string(path) else {
        return BTreeSet::new();
    };
    let Ok(data) = serde_json::from_str::<IgnoreFile>(&raw) else {
        return BTreeSet::new();
    };
    data.pairs.into_iter().collect()
}

fn canonical_pair_key(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

fn infer_game_id_from_rel(rel_path: &str) -> Option<String> {
    let parts: Vec<&str> = rel_path.split('/').collect();
    if parts.len() >= 3 && (parts[0] == "games" || parts[0] == "mods" || parts[0] == "saves") {
        return Some(parts[1].to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedup_three_point_hash_avoids_same_size_iso_false_collision_and_quarantines_cleanly() {
        let base = std::env::temp_dir().join(format!("gx_dedup_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let vault = VaultHandle::open_or_init(&base).unwrap();

        // 1. Two identical-size 1.2 MiB dummy ISOs with IDENTICAL first 64 KiB and last 64 KiB
        //    but DIFFERENT middle bytes -> MUST NOT false-collide!
        let sz = 1_200_000usize;
        let iso_a = vec![0x11u8; sz];
        let mut iso_b = vec![0x11u8; sz];
        iso_b[sz / 2] = 0xEE; // middle byte differs!

        fs::create_dir_all(base.join("games/GZLE01")).unwrap();
        fs::create_dir_all(base.join("games/GZ2E01")).unwrap();
        fs::create_dir_all(base.join("inbox")).unwrap();
        fs::create_dir_all(base.join("ports/windows/soh")).unwrap();

        fs::write(base.join("games/GZLE01/WindWaker.iso"), &iso_a).unwrap();
        fs::write(base.join("games/GZ2E01/Twilight.iso"), &iso_b).unwrap();

        // 2. Exact duplicate of iso_a sitting in inbox/ -> MUST be detected as ExactDuplicate.
        fs::write(base.join("inbox/WindWaker_copy.iso"), &iso_a).unwrap();

        // 3. Format variant (.rvz alongside .iso for GZLE01) -> MUST be FormatVariant, NOT ExactDuplicate!
        fs::write(base.join("games/GZLE01/WindWaker.rvz"), vec![0x22u8; sz]).unwrap();

        // 4. Duplicate files inside ports/ and files < 1 MiB -> MUST BE IGNORED!
        fs::write(base.join("ports/windows/soh/SDL2.dll"), &iso_a).unwrap();
        fs::write(base.join("inbox/tiny_readme.txt"), b"tiny-dup").unwrap();
        fs::write(base.join("mods/tiny_readme.txt"), b"tiny-dup").unwrap();

        let pairs = scan_duplicates(&vault, &[], MIN_DEDUP_SIZE_BYTES).unwrap();

        let exact: Vec<&DuplicatePair> = pairs
            .iter()
            .filter(|p| p.kind == DuplicateKind::ExactDuplicate)
            .collect();
        let variants: Vec<&DuplicatePair> = pairs
            .iter()
            .filter(|p| p.kind == DuplicateKind::FormatVariant)
            .collect();

        assert_eq!(exact.len(), 1, "Only the true exact duplicate should match");
        assert_eq!(exact[0].canonical_rel_path, "games/GZLE01/WindWaker.iso");
        assert_eq!(exact[0].other_rel_path, "inbox/WindWaker_copy.iso");

        assert_eq!(variants.len(), 1, "GZLE01 .iso + .rvz should be FormatVariant");
        assert!(!variants[0].ignored);

        // Ignore format variant pair and verify persisted `.gx/dedup_ignore.json`.
        ignore_pair(
            &base,
            &variants[0].canonical_rel_path,
            &variants[0].other_rel_path,
        )
        .unwrap();
        let pairs_after_ignore = scan_duplicates(&vault, &[], MIN_DEDUP_SIZE_BYTES).unwrap();
        assert!(pairs_after_ignore
            .iter()
            .find(|p| p.kind == DuplicateKind::FormatVariant)
            .unwrap()
            .ignored);

        // Quarantine-first resolution (ZERO hard delete!).
        let q = move_to_quarantine(&vault, "inbox/WindWaker_copy.iso", "exact_duplicate").unwrap();
        assert!(!base.join("inbox/WindWaker_copy.iso").exists());
        assert!(base.join(&q.quarantined_rel_path).exists());
        assert_eq!(list_quarantine(&base).unwrap().len(), 1);

        // Refuses purge without confirm=true.
        assert!(matches!(
            purge_quarantine_item(&base, &q.id, false).unwrap_err(),
            DedupError::PurgeConfirmationRequired
        ));

        // Restore cleanly back to original path!
        let restored = restore_from_quarantine(&vault, &q.id).unwrap();
        assert_eq!(restored, base.join("inbox/WindWaker_copy.iso"));
        assert!(restored.exists());
        assert_eq!(list_quarantine(&base).unwrap().len(), 0);

        // Ingest guard: detects AlreadyPresent by BLAKE3 and PathConflict by path.
        let known_hash = exact[0].blake3_a.as_deref();
        assert!(matches!(
            check_ingest_guard(&vault, "games/NEW/file.iso", known_hash).unwrap(),
            IngestGuardOutcome::AlreadyPresent { .. }
        ));
        assert!(matches!(
            check_ingest_guard(&vault, "games/GZLE01/WindWaker.iso", Some("different-hash")).unwrap(),
            IngestGuardOutcome::PathConflict { .. }
        ));

        let _ = fs::remove_dir_all(&base);
    }
}
