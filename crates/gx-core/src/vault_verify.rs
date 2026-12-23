//! Step C1 — Cold-Storage & exFAT Vault Integrity Verification (`vault_verify`).
//!
//! Protects unjournaled exFAT USB drives, SD cards, and incoming P2P/Drive transfers
//! from silent bit-rot or bad ejects:
//! * Incoming transfer guard (`verify_part_and_commit`): verifies full streaming BLAKE3
//!   against the sender's advertised hash BEFORE renaming `.part` to final path; rejects
//!   and cleans `.part` on mismatch.
//! * On-demand verification (`verify_vault`): runs strictly on Lane B with cancellation
//!   support, records baseline BLAKE3 if missing (`BaselineRecorded`), detects bit-rot
//!   (`Corrupted`) with expected vs. actual hash WITHOUT ever deleting or overwriting the
//!   corrupted file, and performs deep in-memory `nod` disc validation on GC/Wii images
//!   WITHOUT writing any temporary `.iso` to disk!

use crate::dedup::compute_full_blake3;
use crate::rvz_convert::is_supported_disc_extension;
use crate::vault_db::{VaultDbError, VaultFileHealth, VaultHandle};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum VerifyError {
    #[error("verification cancelled")]
    Cancelled,
    #[error("incoming transfer BLAKE3 mismatch: expected {expected}, got {actual}")]
    TransferHashMismatch { expected: String, actual: String },
    #[error("vault DB error: {0}")]
    Db(#[from] VaultDbError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileVerifyEntry {
    pub rel_path: String,
    pub game_id: Option<String>,
    pub status: VaultFileHealth,
    pub expected_blake3: Option<String>,
    pub actual_blake3: Option<String>,
    pub deep_nod_checked: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultVerifyReport {
    pub checked_count: usize,
    pub ok_count: usize,
    pub baseline_recorded_count: usize,
    pub corrupted_count: usize,
    pub missing_count: usize,
    pub entries: Vec<FileVerifyEntry>,
}

/// Incoming peer/Drive transfer guard: verifies `.part` BLAKE3 against sender's advertised
/// hash BEFORE atomic rename; on mismatch deletes `.part` and returns `TransferHashMismatch`.
pub fn verify_part_and_commit(
    part_path: &Path,
    final_path: &Path,
    expected_blake3: &str,
) -> Result<String, VerifyError> {
    let actual = compute_full_blake3(part_path)?;
    if !actual.eq_ignore_ascii_case(expected_blake3) {
        let _ = fs::remove_file(part_path);
        return Err(VerifyError::TransferHashMismatch {
            expected: expected_blake3.to_string(),
            actual,
        });
    }
    if let Some(parent) = final_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(part_path, final_path)?;
    Ok(actual)
}

/// Deep in-memory `nod` disc stream validation: decompresses and streams the entire disc image
/// through `nod::read::DiscReader` in RAM (1 MiB buffer) WITHOUT unpacking any temporary `.iso`
/// file to disk!
pub fn stream_validate_disc_in_memory(
    path: &Path,
    cancel: &Arc<AtomicBool>,
) -> Result<(u64, String), String> {
    #[cfg(not(feature = "nod-engine"))]
    {
        let _ = (path, cancel);
        Err("nod-engine disabled".into())
    }

    #[cfg(feature = "nod-engine")]
    {
        let disc_opts = nod::read::DiscOptions {
            partition_encryption: nod::read::PartitionEncryption::Original,
            preloader_threads: crate::rvz_convert::recommended_preloader_threads(),
        };
        let mut disc =
            nod::read::DiscReader::new(path, &disc_opts).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 1024 * 1024];
        let mut hasher = blake3::Hasher::new();
        let mut total = 0u64;
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err("cancelled".into());
            }
            let n = disc.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            total = total.saturating_add(n as u64);
        }
        Ok((total, hasher.finalize().to_hex().to_string()))
    }
}

/// Verify tracked vault files against stored BLAKE3 checksums in `.gx/gx.db`, optionally
/// performing deep in-memory `nod` validation on GC/Wii disc images (`.rvz`/`.wia`/`.gcz`/`.wbfs`/`.ciso`).
/// NEVER deletes or overwrites corrupted files!
pub fn verify_vault(
    vault: &VaultHandle,
    game_id_filter: Option<&str>,
    deep_nod: bool,
    cancel: &Arc<AtomicBool>,
) -> Result<VaultVerifyReport, VerifyError> {
    let records = vault.list_files()?;
    let mut report = VaultVerifyReport {
        checked_count: 0,
        ok_count: 0,
        baseline_recorded_count: 0,
        corrupted_count: 0,
        missing_count: 0,
        entries: Vec::new(),
    };

    for mut rec in records {
        if cancel.load(Ordering::SeqCst) {
            return Err(VerifyError::Cancelled);
        }
        if let Some(filter) = game_id_filter {
            if rec.game_id.as_deref() != Some(filter) {
                continue;
            }
        }

        report.checked_count += 1;
        let abs = vault.root().join(&rec.rel_path);
        let now = Utc::now().to_rfc3339();

        if !abs.is_file() {
            rec.verify_status = VaultFileHealth::Missing;
            rec.last_verified_at = Some(now);
            vault.upsert_file(&rec)?;
            report.missing_count += 1;
            report.entries.push(FileVerifyEntry {
                rel_path: rec.rel_path,
                game_id: rec.game_id,
                status: VaultFileHealth::Missing,
                expected_blake3: rec.blake3_hash,
                actual_blake3: None,
                deep_nod_checked: false,
                detail: "File missing on disk".into(),
            });
            continue;
        }

        let actual_hash = compute_full_blake3(&abs)?;
        let mut deep_checked = false;
        let mut deep_error: Option<String> = None;

        if deep_nod && is_supported_disc_extension(&abs) {
            deep_checked = true;
            if let Err(err) = stream_validate_disc_in_memory(&abs, cancel) {
                if cancel.load(Ordering::SeqCst) {
                    return Err(VerifyError::Cancelled);
                }
                deep_error = Some(err);
            }
        }

        let (status, detail) = if let Some(err) = deep_error {
            report.corrupted_count += 1;
            (
                VaultFileHealth::Corrupted,
                format!("Corrupted on disk (deep nod stream error: {err}) — kept untouched"),
            )
        } else {
            match &rec.blake3_hash {
                None => {
                    rec.blake3_hash = Some(actual_hash.clone());
                    report.baseline_recorded_count += 1;
                    (
                        VaultFileHealth::BaselineRecorded,
                        "Baseline BLAKE3 checksum recorded".into(),
                    )
                }
                Some(expected) if expected.eq_ignore_ascii_case(&actual_hash) => {
                    report.ok_count += 1;
                    (VaultFileHealth::Ok, "Verified intact".into())
                }
                Some(expected) => {
                    report.corrupted_count += 1;
                    (
                        VaultFileHealth::Corrupted,
                        format!(
                            "Corrupted on disk: expected {} != actual {} (kept untouched — re-pull clean copy)",
                            &expected[..12.min(expected.len())],
                            &actual_hash[..12.min(actual_hash.len())]
                        ),
                    )
                }
            }
        };

        rec.verify_status = status.clone();
        rec.last_verified_at = Some(now);
        vault.upsert_file(&rec)?;

        report.entries.push(FileVerifyEntry {
            rel_path: rec.rel_path,
            game_id: rec.game_id,
            status,
            expected_blake3: rec.blake3_hash,
            actual_blake3: Some(actual_hash),
            deep_nod_checked: deep_checked,
            detail,
        });
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mandates::{RunnerKind, VaultAssetKind};
    use crate::vault_db::VaultFileRecord;

    #[test]
    fn verify_detects_one_byte_bit_flip_without_deleting_and_validates_rvz_in_memory() {
        let base = std::env::temp_dir().join(format!("gx_verify_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let vault = VaultHandle::open_or_init(&base).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));

        // 1. Transfer guard rejects mismatched hash and deletes .part!
        let part = base.join("incoming.part");
        let final_p = base.join("games/TEST/incoming.bin");
        fs::write(&part, b"good-bytes").unwrap();
        assert!(matches!(
            verify_part_and_commit(&part, &final_p, "00000000").unwrap_err(),
            VerifyError::TransferHashMismatch { .. }
        ));
        assert!(!part.exists());
        assert!(!final_p.exists());

        // 2. Build a real valid Zstd `.rvz` image to verify deep in-memory nod validation creates ZERO temp .iso files!
        let rvz_rel = "games/GZLE01/WindWaker.rvz";
        let rvz_abs = base.join(rvz_rel);
        fs::create_dir_all(rvz_abs.parent().unwrap()).unwrap();
        {
            use nod::{
                common::{Compression, Format},
                read::{DiscOptions, DiscReader, PartitionEncryption},
                write::{DiscWriter, FormatOptions, ProcessOptions, ScrubLevel},
            };
            use std::io::{Seek, Write};

            let mut raw_iso = vec![0u8; 256 * 1024];
            raw_iso[0..6].copy_from_slice(b"GZLE01");
            raw_iso[0x1C..0x20].copy_from_slice(&0xC233_9F3Du32.to_be_bytes());
            let tmp_iso = base.join("tmp_src_for_test.iso");
            fs::write(&tmp_iso, &raw_iso).unwrap();

            let disc = DiscReader::new(
                &tmp_iso,
                &DiscOptions {
                    partition_encryption: PartitionEncryption::Original,
                    preloader_threads: 1,
                },
            )
            .unwrap();
            let mut out = fs::File::create(&rvz_abs).unwrap();
            let writer = DiscWriter::new(
                disc,
                &FormatOptions {
                    format: Format::Rvz,
                    compression: Compression::Zstandard(3),
                    block_size: Format::Rvz.default_block_size(),
                },
            )
            .unwrap();
            let fin = writer
                .process(
                    |d, _, _| {
                        out.write_all(d.as_ref())?;
                        Ok(())
                    },
                    &ProcessOptions {
                        processor_threads: 1,
                        digest_crc32: true,
                        digest_md5: false,
                        digest_sha1: false,
                        digest_xxh64: false,
                        scrub: ScrubLevel::None,
                    },
                )
                .unwrap();
            if !fin.header.is_empty() {
                out.rewind().unwrap();
                out.write_all(fin.header.as_ref()).unwrap();
            }
            fs::remove_file(&tmp_iso).unwrap();
        }

        vault
            .upsert_file(&VaultFileRecord {
                rel_path: rvz_rel.into(),
                asset_kind: VaultAssetKind::Game,
                game_id: Some("GZLE01".into()),
                target_os: None,
                runner_kind: RunnerKind::NativePort,
                encrypted: true,
                size_bytes: fs::metadata(&rvz_abs).unwrap().len(),
                mtime_unix: 1,
                partial_hash: None,
                blake3_hash: None,
                verify_status: VaultFileHealth::Unverified,
                last_verified_at: None,
            })
            .unwrap();

        // First verify: records baseline + passes deep in-memory nod validation with ZERO temp .iso created!
        let r1 = verify_vault(&vault, Some("GZLE01"), true, &cancel).unwrap();
        assert_eq!(r1.baseline_recorded_count, 1);
        assert_eq!(r1.corrupted_count, 0);
        assert!(r1.entries[0].deep_nod_checked);
        let iso_leftovers: Vec<_> = walkdir::WalkDir::new(&base)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.path()
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|s| s.eq_ignore_ascii_case("iso"))
                    .unwrap_or(false)
            })
            .collect();
        assert!(iso_leftovers.is_empty(), "Deep nod check must NOT write temp .iso files");

        // Second verify -> Ok.
        let r2 = verify_vault(&vault, Some("GZLE01"), true, &cancel).unwrap();
        assert_eq!(r2.ok_count, 1);

        // Flip 1 single byte in the RVZ -> MUST trigger Corrupted WITHOUT deleting the file!
        let mut bytes = fs::read(&rvz_abs).unwrap();
        let mid = bytes.len() / 2;
        bytes[mid] ^= 0x01;
        fs::write(&rvz_abs, &bytes).unwrap();

        let r3 = verify_vault(&vault, Some("GZLE01"), false, &cancel).unwrap();
        assert_eq!(r3.corrupted_count, 1);
        assert!(rvz_abs.exists(), "Corrupted file MUST NOT be silently deleted");
        assert_eq!(
            vault.get_file(rvz_rel).unwrap().unwrap().verify_status,
            VaultFileHealth::Corrupted
        );

        let _ = fs::remove_dir_all(&base);
    }
}
