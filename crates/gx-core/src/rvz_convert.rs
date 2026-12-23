//! Step A3 — In-Process RVZ-to-ISO Conversion (`rvz_convert`).
//!
//! Converts `.rvz` (plus `.wia`, `.gcz`, `.wbfs`, `.ciso` supported by `nod`)
//! to raw `.iso` images directly in-process with zero external CLI shelling
//! (`nodtool` / Dolphin are NEVER invoked).
//!
//! Verified against `nod 2.0.0-alpha.9` (`DiscOptions`, `PartitionEncryption::Original`,
//! `DiscReader`, static codec features `compress-{zstd,bzip2,lzma,zlib}-static` + `threading`).
//!
//! Guarantees:
//! * Dynamic thread capping: Desktop = `min(num_cpus, 4)`; Mobile/VR (Android/Quest/Termux) = `2`
//! * Pre-flight free-space guard: aborts with `InsufficientSpace` if `available < required + 512 MiB`
//! * 1 MiB streaming buffer on `tokio::task::spawn_blocking` (never loads full discs into RAM)
//! * Atomic staging: writes `<output>.iso.part`, `flush()` + `sync_data()`, renames ONLY at 100%
//! * Mid-stream cancellation via `Arc<AtomicBool>` checked every chunk with `.iso.part` cleanup
//! * Progress callbacks throttled to ~250 ms
//! * Default `delete_source = false` (keeps original `.rvz` intact unless explicitly requested)

use crate::queue::{DualLaneQueue, JobStatus};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use thiserror::Error;

pub const PREFLIGHT_BUFFER_BYTES: u64 = 512 * 1024 * 1024; // 512 MiB
pub const STREAM_BUFFER_BYTES: usize = 1024 * 1024; // 1 MiB
pub const PROGRESS_THROTTLE: Duration = Duration::from_millis(250);

#[derive(Debug, Error)]
pub enum RvzConvertError {
    #[error(
        "insufficient disk space: required {required_bytes} bytes (+512 MiB buffer), available {available_bytes} bytes"
    )]
    InsufficientSpace {
        required_bytes: u64,
        available_bytes: u64,
    },
    #[error("conversion cancelled by user")]
    Cancelled,
    #[error("unsupported or missing input image: {0}")]
    InvalidInput(String),
    #[error("nod crate feature `nod-engine` is disabled in this build")]
    NodFeatureDisabled,
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("disc reader error: {0}")]
    DiscReader(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscHeaderInfo {
    /// 6-byte GameCube/Wii Disc ID (e.g. `GZLE01`, `RMGE01`).
    pub disc_id: String,
    pub title: String,
    pub expected_iso_bytes: u64,
    pub is_wii: bool,
    pub is_gamecube: bool,
    pub source_format: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RvzConvertOptions {
    pub input_path: PathBuf,
    pub output_path: PathBuf,
    pub game_id: Option<String>,
    /// Keep original `.rvz` intact by default.
    #[serde(default)]
    pub delete_source: bool,
    /// Override thread cap for testing; otherwise computed by `recommended_preloader_threads()`.
    pub preloader_threads: Option<usize>,
    /// Optional free-space override used only by unit tests.
    #[serde(skip)]
    pub available_bytes_override: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RvzConvertProgress {
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub speed_bps: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RvzConvertOutcome {
    pub disc: DiscHeaderInfo,
    pub output_path: PathBuf,
    pub bytes_written: u64,
    pub output_blake3: String,
    pub source_deleted: bool,
}

/// Dynamic preloader thread cap:
/// * Desktop (Windows / Linux / macOS): `min(num_cpus, 4)`
/// * Mobile / VR (Android Phone / Quest 3S / Termux): `2`
pub fn recommended_preloader_threads() -> usize {
    #[cfg(target_os = "android")]
    {
        2
    }
    #[cfg(not(target_os = "android"))]
    {
        let cpus = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2);
        cpus.clamp(1, 4)
    }
}

/// Returns `<output>.part` staging path (e.g. `game.iso` -> `game.iso.part`).
pub fn part_path_for(output_path: &Path) -> PathBuf {
    let mut os = output_path.as_os_str().to_os_string();
    os.push(".part");
    PathBuf::from(os)
}

/// Returns true if the extension is a `nod`-supported GC/Wii disc format.
pub fn is_supported_disc_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "rvz" | "wia" | "gcz" | "wbfs" | "ciso" | "iso" | "gcm"
    )
}

/// Enforce `available >= required_bytes + 512 MiB` before creating any `.part` file.
pub fn check_preflight_free_space(
    required_bytes: u64,
    available_bytes: u64,
) -> Result<(), RvzConvertError> {
    let needed = required_bytes.saturating_add(PREFLIGHT_BUFFER_BYTES);
    if available_bytes < needed {
        return Err(RvzConvertError::InsufficientSpace {
            required_bytes,
            available_bytes,
        });
    }
    Ok(())
}

/// Query `(total_bytes, available_bytes)` on the filesystem containing `target_dir`.
#[cfg(unix)]
pub fn query_disk_space(target_dir: &Path) -> Result<(u64, u64), RvzConvertError> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    // Walk upwards until an existing directory is found so non-existent nested targets still work.
    let mut probe = target_dir;
    while !probe.exists() {
        match probe.parent() {
            Some(p) if !p.as_os_str().is_empty() => probe = p,
            _ => {
                probe = Path::new("/");
                break;
            }
        }
    }

    let c_path = CString::new(probe.as_os_str().as_bytes())
        .map_err(|_| RvzConvertError::InvalidInput("invalid path encoding".into()))?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return Err(RvzConvertError::Io(std::io::Error::last_os_error()));
    }
    #[allow(clippy::unnecessary_cast)]
    let total = (stat.f_blocks as u64).saturating_mul(stat.f_frsize as u64);
    #[allow(clippy::unnecessary_cast)]
    let avail = (stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64);
    Ok((total, avail))
}

/// Query available free bytes on the filesystem containing `target_dir`.
#[cfg(unix)]
pub fn query_available_space(target_dir: &Path) -> Result<u64, RvzConvertError> {
    query_disk_space(target_dir).map(|(_, avail)| avail)
}

#[cfg(windows)]
pub fn query_disk_space(target_dir: &Path) -> Result<(u64, u64), RvzConvertError> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let mut probe = target_dir;
    while !probe.exists() {
        match probe.parent() {
            Some(p) if !p.as_os_str().is_empty() => probe = p,
            _ => {
                probe = Path::new("C:\\");
                break;
            }
        }
    }

    let wide: Vec<u16> = probe
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free_bytes_available: u64 = 0;
    let mut total_number_of_bytes: u64 = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_bytes_available,
            &mut total_number_of_bytes,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(RvzConvertError::Io(std::io::Error::last_os_error()));
    }
    Ok((total_number_of_bytes, free_bytes_available))
}

#[cfg(windows)]
pub fn query_available_space(target_dir: &Path) -> Result<u64, RvzConvertError> {
    query_disk_space(target_dir).map(|(_, avail)| avail)
}

/// Inspect a GameCube/Wii disc image header (`.rvz`, `.wia`, `.gcz`, `.wbfs`, `.ciso`, `.iso`)
/// directly in-process via `nod` without unpacking any data to disk.
pub fn inspect_disc_header(input_path: &Path) -> Result<DiscHeaderInfo, RvzConvertError> {
    if !input_path.exists() {
        return Err(RvzConvertError::InvalidInput(
            input_path.display().to_string(),
        ));
    }

    #[cfg(not(feature = "nod-engine"))]
    {
        Err(RvzConvertError::NodFeatureDisabled)
    }

    #[cfg(feature = "nod-engine")]
    {
        let disc_opts = nod::read::DiscOptions {
            partition_encryption: nod::read::PartitionEncryption::Original,
            preloader_threads: 0,
        };
        let disc = nod::read::DiscReader::new(input_path, &disc_opts)
            .map_err(|e| RvzConvertError::DiscReader(e.to_string()))?;
        Ok(extract_disc_header_info(&disc))
    }
}

#[cfg(feature = "nod-engine")]
fn extract_disc_header_info(disc: &nod::read::DiscReader) -> DiscHeaderInfo {
    let header = disc.header();
    let meta = disc.meta();
    DiscHeaderInfo {
        disc_id: header.game_id_str().trim_end_matches('\0').to_string(),
        title: header.game_title_str().trim_end_matches('\0').to_string(),
        expected_iso_bytes: disc.disc_size(),
        is_wii: header.is_wii(),
        is_gamecube: header.is_gamecube(),
        source_format: format!("{:?}", meta.format),
    }
}

/// Core streaming writer shared by both the `nod` disc reader and deterministic unit tests.
/// Writes strictly through `<output>.part`, computes streaming BLAKE3 in-flight, flushes + `sync_data()`,
/// checks `cancel` on every 1 MiB chunk, deletes `.part` on error/cancel, and atomically renames ONLY at 100%.
pub fn stream_reader_atomic<R, F>(
    mut reader: R,
    output_path: &Path,
    expected_bytes: u64,
    available_bytes_override: Option<u64>,
    cancel: &Arc<AtomicBool>,
    mut on_progress: F,
) -> Result<(u64, String), RvzConvertError>
where
    R: Read,
    F: FnMut(RvzConvertProgress),
{
    let dest_dir = output_path.parent().unwrap_or_else(|| Path::new("."));
    let available = match available_bytes_override {
        Some(v) => v,
        None => query_available_space(dest_dir)?,
    };
    check_preflight_free_space(expected_bytes, available)?;

    if cancel.load(Ordering::SeqCst) {
        return Err(RvzConvertError::Cancelled);
    }

    fs::create_dir_all(dest_dir)?;
    let part_path = part_path_for(output_path);

    let result: Result<(u64, String), RvzConvertError> = (|| {
        let file = File::create(&part_path)?;
        let mut writer = BufWriter::with_capacity(STREAM_BUFFER_BYTES, file);
        let mut buf = vec![0u8; STREAM_BUFFER_BYTES];
        let mut hasher = blake3::Hasher::new();
        let mut bytes_done: u64 = 0;
        let start = Instant::now();
        let mut last_emit = Instant::now();

        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err(RvzConvertError::Cancelled);
            }
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
            bytes_done = bytes_done.saturating_add(n as u64);

            if last_emit.elapsed() >= PROGRESS_THROTTLE {
                let elapsed = start.elapsed().as_secs_f64().max(0.001);
                on_progress(RvzConvertProgress {
                    bytes_done,
                    bytes_total: expected_bytes.max(bytes_done),
                    speed_bps: (bytes_done as f64 / elapsed) as u64,
                });
                last_emit = Instant::now();
            }
        }

        if cancel.load(Ordering::SeqCst) {
            return Err(RvzConvertError::Cancelled);
        }

        writer.flush()?;
        let inner_file = writer
            .into_inner()
            .map_err(|e| RvzConvertError::Io(e.into_error()))?;
        inner_file.sync_data()?;
        drop(inner_file);

        // Final 100% telemetry emission.
        let elapsed = start.elapsed().as_secs_f64().max(0.001);
        on_progress(RvzConvertProgress {
            bytes_done,
            bytes_total: expected_bytes.max(bytes_done),
            speed_bps: (bytes_done as f64 / elapsed) as u64,
        });

        fs::rename(&part_path, output_path)?;
        Ok((bytes_done, hasher.finalize().to_hex().to_string()))
    })();

    if result.is_err() {
        let _ = fs::remove_file(&part_path);
    }

    result
}

/// Convert an `.rvz` / `.wia` / `.gcz` / `.wbfs` / `.ciso` image to raw `.iso` on a
/// dedicated blocking thread using `nod` with Wii encryption rebuilding enabled
/// (`PartitionEncryption::Original`).
pub async fn convert_rvz_to_iso<F>(
    opts: RvzConvertOptions,
    cancel: Arc<AtomicBool>,
    mut on_progress: F,
) -> Result<RvzConvertOutcome, RvzConvertError>
where
    F: FnMut(RvzConvertProgress) + Send + 'static,
{
    if !opts.input_path.exists() {
        return Err(RvzConvertError::InvalidInput(
            opts.input_path.display().to_string(),
        ));
    }

    tokio::task::spawn_blocking(move || {
        #[cfg(not(feature = "nod-engine"))]
        {
            let _ = (&opts, &cancel, &mut on_progress);
            Err(RvzConvertError::NodFeatureDisabled)
        }

        #[cfg(feature = "nod-engine")]
        {
            let threads = opts
                .preloader_threads
                .unwrap_or_else(recommended_preloader_threads);

            let disc_opts = nod::read::DiscOptions {
                partition_encryption: nod::read::PartitionEncryption::Original,
                preloader_threads: threads,
            };
            let disc = nod::read::DiscReader::new(&opts.input_path, &disc_opts)
                .map_err(|e| RvzConvertError::DiscReader(e.to_string()))?;

            let info = extract_disc_header_info(&disc);

            let (bytes_written, output_blake3) = stream_reader_atomic(
                disc,
                &opts.output_path,
                info.expected_iso_bytes,
                opts.available_bytes_override,
                &cancel,
                &mut on_progress,
            )?;

            let mut source_deleted = false;
            if opts.delete_source && fs::remove_file(&opts.input_path).is_ok() {
                source_deleted = true;
            }

            Ok(RvzConvertOutcome {
                disc: info,
                output_path: opts.output_path,
                bytes_written,
                output_blake3,
                source_deleted,
            })
        }
    })
    .await
    .map_err(|e| RvzConvertError::DiscReader(format!("blocking worker panicked: {e}")))?
}

/// Execute an RVZ->ISO conversion through Lane B of `DualLaneQueue`, streaming live
/// telemetry updates and honoring cancellation tokens cleanly.
pub async fn run_queued_rvz_convert(
    queue: &DualLaneQueue,
    job_id: String,
    opts: RvzConvertOptions,
    cancel: Arc<AtomicBool>,
) -> Result<RvzConvertOutcome, RvzConvertError> {
    let q_prog = queue.clone();
    let jid_prog = job_id.clone();
    let rt_handle = tokio::runtime::Handle::current();

    let result = convert_rvz_to_iso(opts, cancel, move |p| {
        let q_inner = q_prog.clone();
        let jid_inner = jid_prog.clone();
        rt_handle.spawn(async move {
            q_inner
                .update_progress(
                    &jid_inner,
                    "converting_rvz_to_iso",
                    p.bytes_done,
                    p.bytes_total,
                    p.speed_bps,
                )
                .await;
        });
    })
    .await;

    match &result {
        Ok(_) => {
            queue.finish_job(&job_id, JobStatus::Completed, None).await;
        }
        Err(RvzConvertError::Cancelled) => {
            queue
                .finish_job(&job_id, JobStatus::Cancelled, Some("cancelled".into()))
                .await;
        }
        Err(err) => {
            queue
                .finish_job(&job_id, JobStatus::Failed, Some(err.to_string()))
                .await;
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct CancellingReader {
        remaining: usize,
        cancel_after: usize,
        read_so_far: usize,
        cancel: Arc<AtomicBool>,
    }

    impl Read for CancellingReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.remaining == 0 {
                return Ok(0);
            }
            let take = buf.len().min(self.remaining);
            for b in &mut buf[..take] {
                *b = 0x5A;
            }
            self.remaining -= take;
            self.read_so_far += take;
            if self.read_so_far >= self.cancel_after {
                self.cancel.store(true, Ordering::SeqCst);
            }
            Ok(take)
        }
    }

    #[test]
    fn low_space_guard_rejects_before_creating_part() {
        let dir = std::env::temp_dir().join(format!(
            "gx_pass_a_low_space_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let out = dir.join("game.iso");
        let cancel = Arc::new(AtomicBool::new(false));
        let data = vec![0xABu8; 4096];

        let err = stream_reader_atomic(
            Cursor::new(data),
            &out,
            1024 * 1024,
            Some(PREFLIGHT_BUFFER_BYTES), // Missing required bytes headroom
            &cancel,
            |_| {},
        )
        .unwrap_err();

        assert!(matches!(err, RvzConvertError::InsufficientSpace { .. }));
        assert!(!part_path_for(&out).exists());
        assert!(!out.exists());
    }

    #[test]
    fn atomic_stream_renames_and_leaves_no_part() {
        let dir = std::env::temp_dir().join(format!(
            "gx_pass_a_atomic_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let out = dir.join("test.iso");
        let cancel = Arc::new(AtomicBool::new(false));
        let payload = b"GZLE01-TEST-MAGIC-HEADER".to_vec();

        let (written, hash) = stream_reader_atomic(
            Cursor::new(payload.clone()),
            &out,
            payload.len() as u64,
            Some(PREFLIGHT_BUFFER_BYTES + 10_000_000),
            &cancel,
            |_| {},
        )
        .unwrap();

        assert_eq!(written, payload.len() as u64);
        assert_eq!(hash, blake3::hash(&payload).to_hex().to_string());
        assert!(out.exists());
        assert!(!part_path_for(&out).exists());
        assert_eq!(fs::read(&out).unwrap(), payload);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mid_stream_cancel_after_first_chunk_cleans_part_file() {
        let dir = std::env::temp_dir().join(format!(
            "gx_pass_a_mid_cancel_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let out = dir.join("cancelled.iso");
        let cancel = Arc::new(AtomicBool::new(false));

        // Stream 3 MiB, trigger cancellation after the first 1 MiB chunk has been written to .part.
        let total = 3 * STREAM_BUFFER_BYTES;
        let reader = CancellingReader {
            remaining: total,
            cancel_after: STREAM_BUFFER_BYTES,
            read_so_far: 0,
            cancel: cancel.clone(),
        };

        let err = stream_reader_atomic(
            reader,
            &out,
            total as u64,
            Some(PREFLIGHT_BUFFER_BYTES + (total as u64) + 10_000_000),
            &cancel,
            |_| {},
        )
        .unwrap_err();

        assert!(matches!(err, RvzConvertError::Cancelled));
        assert!(!part_path_for(&out).exists());
        assert!(!out.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "nod-engine")]
    #[tokio::test]
    async fn real_nod_rvz_to_iso_roundtrip_smoke_test() {
        use crate::queue::JobKind;
        use nod::{
            common::{Compression, Format},
            read::{DiscOptions, DiscReader, PartitionEncryption},
            write::{DiscWriter, FormatOptions, ProcessOptions, ScrubLevel},
        };
        use std::io::Seek;

        let dir = std::env::temp_dir().join(format!(
            "gx_pass_a_nod_rvz_smoke_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // Construct a minimal valid GameCube disc header (0x400 header + aligned disc payload).
        // GameCube magic bytes at offset 0x1C = 0xC2339F3D.
        let iso_len: usize = 256 * 1024; // 256 KiB synthetic GC test image
        let mut raw_iso = vec![0u8; iso_len];
        raw_iso[0..6].copy_from_slice(b"GZLE01");
        raw_iso[0x1C..0x20].copy_from_slice(&0xC233_9F3Du32.to_be_bytes());
        let title = b"GX Pass A Smoke Test";
        raw_iso[0x20..0x20 + title.len()].copy_from_slice(title);
        // Add deterministic non-zero payload blocks so compression & byte integrity are verified.
        for (idx, chunk) in raw_iso[0x400..].chunks_mut(4).enumerate() {
            let v = (idx as u32).wrapping_mul(2654435761);
            chunk.copy_from_slice(&v.to_le_bytes());
        }

        let source_iso_path = dir.join("synthetic_source.iso");
        fs::write(&source_iso_path, &raw_iso).unwrap();

        // Compress the synthetic GC ISO into a real Zstandard-compressed `.rvz` using `nod`.
        let rvz_path = dir.join("GZLE01.rvz");
        {
            let disc = DiscReader::new(
                &source_iso_path,
                &DiscOptions {
                    partition_encryption: PartitionEncryption::Original,
                    preloader_threads: 1,
                },
            )
            .expect("open synthetic GC ISO");

            let mut rvz_file = File::create(&rvz_path).unwrap();
            let fmt_opts = FormatOptions {
                format: Format::Rvz,
                compression: Compression::Zstandard(3),
                block_size: Format::Rvz.default_block_size(),
            };
            let writer = DiscWriter::new(disc, &fmt_opts).expect("create RVZ DiscWriter");
            let proc_opts = ProcessOptions {
                processor_threads: 1,
                digest_crc32: true,
                digest_md5: false,
                digest_sha1: false,
                digest_xxh64: false,
                scrub: ScrubLevel::None,
            };
            let finalization = writer
                .process(
                    |data, _, _| {
                        rvz_file.write_all(data.as_ref())?;
                        Ok(())
                    },
                    &proc_opts,
                )
                .expect("write RVZ");
            if !finalization.header.is_empty() {
                rvz_file.rewind().unwrap();
                rvz_file.write_all(finalization.header.as_ref()).unwrap();
            }
            rvz_file.flush().unwrap();
        }
        assert!(rvz_path.exists());
        assert_eq!(&fs::read(&rvz_path).unwrap()[0..4], b"RVZ\x01");

        // Now exercise our actual `inspect_disc_header` + Lane B `run_queued_rvz_convert` pipeline!
        let inspected = inspect_disc_header(&rvz_path).expect("inspect RVZ header");
        assert_eq!(inspected.disc_id, "GZLE01");
        assert_eq!(inspected.title, "GX Pass A Smoke Test");
        assert!(inspected.is_gamecube);
        assert!(!inspected.is_wii);
        assert_eq!(inspected.source_format, "Rvz");

        let out_iso = dir.join("out").join("GZLE01.iso");
        let queue = DualLaneQueue::new(32);
        let (enq, cancel) = queue
            .enqueue(
                JobKind::RvzConvert,
                "rvz:GZLE01".into(),
                inspected.expected_iso_bytes,
                Some(part_path_for(&out_iso)),
            )
            .await;
        assert_eq!(
            queue.try_start_next(crate::queue::Lane::DiskCpu).await,
            Some(enq.job_id.clone())
        );

        let outcome = run_queued_rvz_convert(
            &queue,
            enq.job_id.clone(),
            RvzConvertOptions {
                input_path: rvz_path.clone(),
                output_path: out_iso.clone(),
                game_id: Some("GZLE01".into()),
                delete_source: false,
                preloader_threads: Some(2),
                available_bytes_override: Some(PREFLIGHT_BUFFER_BYTES + 100_000_000),
            },
            cancel,
        )
        .await
        .expect("convert RVZ -> ISO via nod");

        assert_eq!(outcome.disc.disc_id, "GZLE01");
        assert_eq!(
            outcome.output_blake3,
            blake3::hash(&raw_iso).to_hex().to_string()
        );
        assert!(!outcome.source_deleted);
        assert!(rvz_path.exists(), "source RVZ must remain intact by default");
        assert!(out_iso.exists(), "output ISO must exist");
        assert!(
            !part_path_for(&out_iso).exists(),
            "zero .iso.part leftover after atomic rename"
        );
        assert_eq!(
            queue.get_job(&enq.job_id).await.unwrap().status,
            JobStatus::Completed
        );
        assert!(queue.is_all_idle().await);

        let converted_bytes = fs::read(&out_iso).unwrap();
        assert_eq!(&converted_bytes[0..6], b"GZLE01");
        assert_eq!(
            &converted_bytes[0x1C..0x20],
            &0xC233_9F3Du32.to_be_bytes(),
            "GameCube magic bytes must match"
        );
        assert_eq!(
            blake3::hash(&converted_bytes),
            blake3::hash(&raw_iso),
            "Converted ISO must be byte-for-byte identical to original ISO"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
