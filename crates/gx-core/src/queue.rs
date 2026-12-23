//! Step A1 — Dual-Lane FIFO Job Queue with Coalescing, Crash Recovery & Live Telemetry.
//!
//! * Lane A (`NetworkInstall`): downloads, peer transfers, APK downloads/pushes/installs,
//!   on-device save/profile sync. Base game/port jobs finish before dependent mod jobs.
//! * Lane B (`DiskCpu`): RVZ-to-ISO conversions, archive extractions, hashing,
//!   vault export/move, and integrity verification jobs.
//!
//! Each lane is strictly single-active FIFO so multi-GB disk conversions never freeze
//! mesh transfers, Google Drive pulls, or wireless Quest ADB pushes.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lane {
    /// Network & Install: downloads, QUIC transfers, APK installs, wireless Quest ADB, save sync.
    NetworkInstall,
    /// Heavy Disk & CPU: RVZ->ISO conversion, extraction, hashing, vault copy/verify.
    DiskCpu,
}

impl Lane {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NetworkInstall => "network_install",
            Self::DiskCpu => "disk_cpu",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Download,
    PeerTransfer,
    ApkInstall,
    ModInstall,
    SaveSync,
    RvzConvert,
    ArchiveExtract,
    HashVerify,
    VaultMoveExport,
    VaultFormat,
}

impl JobKind {
    pub fn lane(&self) -> Lane {
        match self {
            Self::Download
            | Self::PeerTransfer
            | Self::ApkInstall
            | Self::ModInstall
            | Self::SaveSync => Lane::NetworkInstall,
            Self::RvzConvert
            | Self::ArchiveExtract
            | Self::HashVerify
            | Self::VaultMoveExport
            | Self::VaultFormat => Lane::DiskCpu,
        }
    }

    /// Base game/port jobs take priority over dependent mod jobs within Lane A.
    pub fn priority_rank(&self) -> u8 {
        match self {
            Self::ModInstall => 1,
            _ => 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Running,
    Completed,
    Cancelled,
    Interrupted,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobTelemetry {
    pub job_id: String,
    pub lane: Lane,
    pub kind: JobKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port_id: Option<String>,
    pub stage: String,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub percent: f32,
    pub speed_bps: u64,
    pub eta_sec: Option<u64>,
    pub status: JobStatus,
    pub updated_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blake3_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl JobTelemetry {
    pub fn new(job_id: String, kind: JobKind, bytes_total: u64) -> Self {
        Self {
            job_id,
            lane: kind.lane(),
            kind,
            title: None,
            game_id: None,
            port_id: None,
            stage: "queued".into(),
            bytes_done: 0,
            bytes_total,
            percent: 0.0,
            speed_bps: 0,
            eta_sec: None,
            status: JobStatus::Queued,
            updated_at: Utc::now(),
            output_path: None,
            blake3_hash: None,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedJobRecord {
    pub job_id: String,
    pub coalescing_key: String,
    pub telemetry: JobTelemetry,
    /// Temporary `.part` file created by this job, cleaned during crash recovery or cancel.
    pub temp_part_path: Option<PathBuf>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct PersistedQueueState {
    pub jobs: Vec<PersistedJobRecord>,
}

impl PersistedQueueState {
    pub fn load_from_file(path: &Path) -> std::io::Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(path)?;
        serde_json::from_str(&raw)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }

    pub fn save_atomic(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        let data = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(&tmp, data)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct EnqueueResult {
    pub job_id: String,
    pub coalesced: bool,
    pub lane: Lane,
}

#[derive(Debug, Clone)]
pub struct CrashRecoveryReport {
    pub reset_to_interrupted: Vec<String>,
    pub removed_part_files: Vec<PathBuf>,
}

struct QueueInner {
    records: HashMap<String, PersistedJobRecord>,
    active_keys: HashMap<String, String>,
    lane_a_fifo: VecDeque<String>,
    lane_b_fifo: VecDeque<String>,
    lane_a_running: Option<String>,
    lane_b_running: Option<String>,
    cancel_tokens: HashMap<String, Arc<AtomicBool>>,
    next_seq: u64,
}

/// Dual-lane FIFO coordinator with coalescing, cancel tokens, persistence, and telemetry broadcast.
#[derive(Clone)]
pub struct DualLaneQueue {
    inner: Arc<Mutex<QueueInner>>,
    telemetry_tx: broadcast::Sender<JobTelemetry>,
}

impl DualLaneQueue {
    pub fn new(broadcast_capacity: usize) -> Self {
        let (telemetry_tx, _) = broadcast::channel(broadcast_capacity.max(32));
        Self {
            inner: Arc::new(Mutex::new(QueueInner {
                records: HashMap::new(),
                active_keys: HashMap::new(),
                lane_a_fifo: VecDeque::new(),
                lane_b_fifo: VecDeque::new(),
                lane_a_running: None,
                lane_b_running: None,
                cancel_tokens: HashMap::new(),
                next_seq: 1,
            })),
            telemetry_tx,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<JobTelemetry> {
        self.telemetry_tx.subscribe()
    }

    /// Snapshot current queue records for crash-safe persistence.
    pub async fn snapshot_state(&self) -> PersistedQueueState {
        let inner = self.inner.lock().await;
        let mut jobs: Vec<PersistedJobRecord> = inner.records.values().cloned().collect();
        jobs.sort_by(|a, b| a.job_id.cmp(&b.job_id));
        PersistedQueueState { jobs }
    }

    /// Look up the latest telemetry record for a job.
    pub async fn get_job(&self, job_id: &str) -> Option<JobTelemetry> {
        let inner = self.inner.lock().await;
        inner.records.get(job_id).map(|r| r.telemetry.clone())
    }

    /// Remove a finished, failed, cancelled, or interrupted job from history.
    /// Returns `false` if the job does not exist or is still running/queued.
    pub async fn remove_job(&self, job_id: &str) -> bool {
        let mut inner = self.inner.lock().await;
        let can_remove = inner
            .records
            .get(job_id)
            .map(|r| !matches!(r.telemetry.status, JobStatus::Queued | JobStatus::Running))
            .unwrap_or(false);
        if !can_remove {
            return false;
        }
        if let Some(rec) = inner.records.remove(job_id) {
            inner.active_keys.remove(&rec.coalescing_key);
            inner.cancel_tokens.remove(job_id);
            return true;
        }
        false
    }

    /// List all known job telemetry snapshots sorted by job_id.
    pub async fn list_jobs(&self) -> Vec<JobTelemetry> {
        let inner = self.inner.lock().await;
        let mut list: Vec<JobTelemetry> =
            inner.records.values().map(|r| r.telemetry.clone()).collect();
        list.sort_by(|a, b| a.job_id.cmp(&b.job_id));
        list
    }

    /// Boot-time crash-recovery sweep:
    /// * resets any stale `Running` jobs back to `Interrupted`
    /// * deletes orphaned `.part` temp files left behind by interrupted jobs
    /// * unlocks both lanes so neither lane can deadlock after crash/reboot
    pub async fn crash_recovery_sweep(
        &self,
        mut persisted: PersistedQueueState,
        extra_scan_dirs: &[PathBuf],
    ) -> CrashRecoveryReport {
        let mut report = CrashRecoveryReport {
            reset_to_interrupted: Vec::new(),
            removed_part_files: Vec::new(),
        };

        let mut inner = self.inner.lock().await;
        inner.lane_a_running = None;
        inner.lane_b_running = None;

        for rec in &mut persisted.jobs {
            if let Some(num_str) = rec.job_id.strip_prefix("job-") {
                if let Ok(seq) = num_str.parse::<u64>() {
                    if seq >= inner.next_seq {
                        inner.next_seq = seq + 1;
                    }
                }
            }

            if rec.telemetry.status == JobStatus::Running {
                rec.telemetry.status = JobStatus::Interrupted;
                rec.telemetry.stage = "interrupted_on_boot".into();
                rec.telemetry.updated_at = Utc::now();
                report.reset_to_interrupted.push(rec.job_id.clone());

                if let Some(part) = &rec.temp_part_path {
                    if part.exists() && std::fs::remove_file(part).is_ok() {
                        report.removed_part_files.push(part.clone());
                    }
                }
            }
            inner.records.insert(rec.job_id.clone(), rec.clone());
        }

        // Also sweep any orphaned `*.part` files inside designated staging directories.
        for dir in extra_scan_dirs {
            sweep_orphaned_part_files(dir, &mut report.removed_part_files);
        }

        report
    }

    /// Submit a job. If an identical active/queued job exists (`coalescing_key`),
    /// returns the existing `job_id` instead of duplicating work.
    pub async fn enqueue(
        &self,
        kind: JobKind,
        coalescing_key: String,
        bytes_total: u64,
        temp_part_path: Option<PathBuf>,
    ) -> (EnqueueResult, Arc<AtomicBool>) {
        let mut inner = self.inner.lock().await;

        if let Some(existing_id) = inner.active_keys.get(&coalescing_key).cloned() {
            let token = inner
                .cancel_tokens
                .entry(existing_id.clone())
                .or_insert_with(|| Arc::new(AtomicBool::new(false)))
                .clone();
            return (
                EnqueueResult {
                    job_id: existing_id,
                    coalesced: true,
                    lane: kind.lane(),
                },
                token,
            );
        }

        let job_id = format!("job-{:06}", inner.next_seq);
        inner.next_seq += 1;

        let telemetry = JobTelemetry::new(job_id.clone(), kind, bytes_total);
        let record = PersistedJobRecord {
            job_id: job_id.clone(),
            coalescing_key: coalescing_key.clone(),
            telemetry: telemetry.clone(),
            temp_part_path,
        };

        let token = Arc::new(AtomicBool::new(false));
        inner.records.insert(job_id.clone(), record);
        inner.active_keys.insert(coalescing_key, job_id.clone());
        inner.cancel_tokens.insert(job_id.clone(), token.clone());

        match kind.lane() {
            Lane::NetworkInstall => {
                // Ensure base game/port jobs always precede dependent mod jobs.
                if kind.priority_rank() == 0 {
                    let insert_idx = inner
                        .lane_a_fifo
                        .iter()
                        .position(|id| {
                            inner
                                .records
                                .get(id)
                                .map(|r| r.telemetry.kind.priority_rank() > 0)
                                .unwrap_or(false)
                        })
                        .unwrap_or(inner.lane_a_fifo.len());
                    inner.lane_a_fifo.insert(insert_idx, job_id.clone());
                } else {
                    inner.lane_a_fifo.push_back(job_id.clone());
                }
            }
            Lane::DiskCpu => {
                inner.lane_b_fifo.push_back(job_id.clone());
            }
        }

        let _ = self.telemetry_tx.send(telemetry);
        (
            EnqueueResult {
                job_id,
                coalesced: false,
                lane: kind.lane(),
            },
            token,
        )
    }

    /// Pop the next runnable job on `lane` if that lane is currently idle.
    pub async fn try_start_next(&self, lane: Lane) -> Option<String> {
        let mut inner = self.inner.lock().await;
        let running_slot = match lane {
            Lane::NetworkInstall => &inner.lane_a_running,
            Lane::DiskCpu => &inner.lane_b_running,
        };
        if running_slot.is_some() {
            return None;
        }

        let next_id = match lane {
            Lane::NetworkInstall => inner.lane_a_fifo.pop_front(),
            Lane::DiskCpu => inner.lane_b_fifo.pop_front(),
        }?;

        match lane {
            Lane::NetworkInstall => inner.lane_a_running = Some(next_id.clone()),
            Lane::DiskCpu => inner.lane_b_running = Some(next_id.clone()),
        }

        if let Some(rec) = inner.records.get_mut(&next_id) {
            rec.telemetry.status = JobStatus::Running;
            rec.telemetry.stage = "running".into();
            rec.telemetry.updated_at = Utc::now();
            let _ = self.telemetry_tx.send(rec.telemetry.clone());
        }

        Some(next_id)
    }

    /// Emit live telemetry for an active job.
    pub async fn update_progress(
        &self,
        job_id: &str,
        stage: impl Into<String>,
        bytes_done: u64,
        bytes_total: u64,
        speed_bps: u64,
    ) {
        let mut inner = self.inner.lock().await;
        if let Some(rec) = inner.records.get_mut(job_id) {
            rec.telemetry.stage = stage.into();
            rec.telemetry.bytes_done = bytes_done;
            rec.telemetry.bytes_total = bytes_total;
            rec.telemetry.percent = if bytes_total > 0 {
                ((bytes_done as f64 / bytes_total as f64) * 100.0).min(100.0) as f32
            } else {
                0.0
            };
            rec.telemetry.speed_bps = speed_bps;
            rec.telemetry.eta_sec = if speed_bps > 0 && bytes_total > bytes_done {
                Some((bytes_total - bytes_done) / speed_bps)
            } else {
                None
            };
            rec.telemetry.updated_at = Utc::now();
            let _ = self.telemetry_tx.send(rec.telemetry.clone());
        }
    }

    /// Attach human-readable title and optional game/port IDs to a job record.
    pub async fn set_job_metadata(
        &self,
        job_id: &str,
        title: Option<String>,
        game_id: Option<String>,
        port_id: Option<String>,
    ) {
        let mut inner = self.inner.lock().await;
        if let Some(rec) = inner.records.get_mut(job_id) {
            rec.telemetry.title = title;
            rec.telemetry.game_id = game_id;
            rec.telemetry.port_id = port_id;
            rec.telemetry.updated_at = Utc::now();
            let _ = self.telemetry_tx.send(rec.telemetry.clone());
        }
    }

    /// Mark a specific queued job as running on its lane (removes it from the lane FIFO if present).
    pub async fn start_job(&self, job_id: &str) -> bool {
        let mut inner = self.inner.lock().await;
        let Some(rec) = inner.records.get_mut(job_id) else {
            return false;
        };
        if rec.telemetry.status != JobStatus::Queued {
            return false;
        }
        let lane = rec.telemetry.lane;
        rec.telemetry.status = JobStatus::Running;
        rec.telemetry.stage = "starting".into();
        rec.telemetry.updated_at = Utc::now();
        let snap = rec.telemetry.clone();

        match lane {
            Lane::NetworkInstall => {
                if let Some(pos) = inner.lane_a_fifo.iter().position(|id| id == job_id) {
                    inner.lane_a_fifo.remove(pos);
                }
                inner.lane_a_running = Some(job_id.to_string());
            }
            Lane::DiskCpu => {
                if let Some(pos) = inner.lane_b_fifo.iter().position(|id| id == job_id) {
                    inner.lane_b_fifo.remove(pos);
                }
                inner.lane_b_running = Some(job_id.to_string());
            }
        }
        let _ = self.telemetry_tx.send(snap);
        true
    }

    /// Mark a job finished and release its lane.
    pub async fn finish_job(&self, job_id: &str, status: JobStatus, error: Option<String>) {
        self.finish_job_with_output(job_id, status, None, None, error)
            .await;
    }

    /// Mark a job finished with optional final `output_path` and `blake3_hash`, releasing its lane.
    pub async fn finish_job_with_output(
        &self,
        job_id: &str,
        status: JobStatus,
        output_path: Option<String>,
        blake3_hash: Option<String>,
        error: Option<String>,
    ) {
        let mut inner = self.inner.lock().await;
        let (lane, key) = match inner.records.get_mut(job_id) {
            Some(rec) => {
                rec.telemetry.status = status;
                rec.telemetry.stage = match status {
                    JobStatus::Completed => "completed".into(),
                    JobStatus::Cancelled => "cancelled".into(),
                    JobStatus::Failed => "failed".into(),
                    other => format!("{other:?}").to_lowercase(),
                };
                if status == JobStatus::Completed {
                    rec.telemetry.percent = 100.0;
                    if rec.telemetry.bytes_total == 0 && rec.telemetry.bytes_done > 0 {
                        rec.telemetry.bytes_total = rec.telemetry.bytes_done;
                    } else if rec.telemetry.bytes_total > 0
                        && rec.telemetry.bytes_done < rec.telemetry.bytes_total
                    {
                        rec.telemetry.bytes_done = rec.telemetry.bytes_total;
                    }
                    rec.telemetry.eta_sec = Some(0);
                    rec.telemetry.speed_bps = 0;
                }
                if output_path.is_some() {
                    rec.telemetry.output_path = output_path;
                }
                if blake3_hash.is_some() {
                    rec.telemetry.blake3_hash = blake3_hash;
                }
                rec.telemetry.error = error;
                rec.telemetry.updated_at = Utc::now();
                let _ = self.telemetry_tx.send(rec.telemetry.clone());
                (rec.telemetry.lane, rec.coalescing_key.clone())
            }
            None => return,
        };

        inner.active_keys.remove(&key);
        inner.cancel_tokens.remove(job_id);
        match lane {
            Lane::NetworkInstall if inner.lane_a_running.as_deref() == Some(job_id) => {
                inner.lane_a_running = None;
            }
            Lane::DiskCpu if inner.lane_b_running.as_deref() == Some(job_id) => {
                inner.lane_b_running = None;
            }
            _ => {}
        }
    }

    /// Collect temp `.part` paths belonging to currently queued/running jobs so manual staging cleanup
    /// never deletes a file actively being written.
    pub async fn active_part_paths(&self) -> Vec<PathBuf> {
        let inner = self.inner.lock().await;
        inner
            .records
            .values()
            .filter(|r| matches!(r.telemetry.status, JobStatus::Queued | JobStatus::Running))
            .filter_map(|r| r.temp_part_path.clone())
            .collect()
    }

    /// Signal cancellation for a queued or running job and remove its `.part` file if queued.
    pub async fn cancel_job(&self, job_id: &str) -> bool {
        let mut inner = self.inner.lock().await;
        let Some(token) = inner.cancel_tokens.get(job_id).cloned() else {
            return false;
        };
        token.store(true, Ordering::SeqCst);

        // If still queued (not actively running), remove from FIFO immediately.
        let mut removed_queued = false;
        if let Some(pos) = inner.lane_a_fifo.iter().position(|id| id == job_id) {
            inner.lane_a_fifo.remove(pos);
            removed_queued = true;
        } else if let Some(pos) = inner.lane_b_fifo.iter().position(|id| id == job_id) {
            inner.lane_b_fifo.remove(pos);
            removed_queued = true;
        }

        if removed_queued {
            if let Some(rec) = inner.records.get_mut(job_id) {
                if let Some(part) = &rec.temp_part_path {
                    let _ = std::fs::remove_file(part);
                }
                let key = rec.coalescing_key.clone();
                rec.telemetry.status = JobStatus::Cancelled;
                rec.telemetry.stage = "cancelled".into();
                rec.telemetry.updated_at = Utc::now();
                let _ = self.telemetry_tx.send(rec.telemetry.clone());
                inner.active_keys.remove(&key);
            }
            inner.cancel_tokens.remove(job_id);
        } else if let Some(rec) = inner.records.get_mut(job_id) {
            if matches!(rec.telemetry.status, JobStatus::Running) {
                rec.telemetry.stage = "cancelling".into();
                rec.telemetry.updated_at = Utc::now();
                let _ = self.telemetry_tx.send(rec.telemetry.clone());
            }
        }
        true
    }

    /// Returns true when both lanes are completely idle (drives Android WakeLock release).
    pub async fn is_all_idle(&self) -> bool {
        let inner = self.inner.lock().await;
        inner.lane_a_running.is_none()
            && inner.lane_b_running.is_none()
            && inner.lane_a_fifo.is_empty()
            && inner.lane_b_fifo.is_empty()
    }
}

fn sweep_orphaned_part_files(dir: &Path, removed: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("part"))
                .unwrap_or(false)
            && std::fs::remove_file(&path).is_ok()
        {
            removed.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn dual_lane_concurrency_and_base_before_mod_priority() {
        let q = DualLaneQueue::new(64);
        let mut rx = q.subscribe();

        let (rvz, _) = q
            .enqueue(JobKind::RvzConvert, "rvz:GZLE01".into(), 1000, None)
            .await;
        let (mod_job, _) = q
            .enqueue(JobKind::ModInstall, "mod:GZLE01:hd".into(), 500, None)
            .await;
        let (base_job, _) = q
            .enqueue(JobKind::Download, "game:GZLE01".into(), 2000, None)
            .await;

        assert_eq!(rvz.lane, Lane::DiskCpu);
        assert_eq!(mod_job.lane, Lane::NetworkInstall);
        assert_eq!(base_job.lane, Lane::NetworkInstall);

        // Both lanes run independently at the same time.
        let started_b = q.try_start_next(Lane::DiskCpu).await;
        let started_a = q.try_start_next(Lane::NetworkInstall).await;
        assert_eq!(started_b.as_deref(), Some(rvz.job_id.as_str()));
        // Base game download jumps ahead of dependent ModInstall on Lane A.
        assert_eq!(started_a.as_deref(), Some(base_job.job_id.as_str()));

        // Single-active FIFO: second start on Lane A returns None while base_job runs.
        assert!(q.try_start_next(Lane::NetworkInstall).await.is_none());
        assert!(!q.is_all_idle().await);

        // Finish base_job -> mod_job runs next while rvz is still active on Lane B.
        q.finish_job(&base_job.job_id, JobStatus::Completed, None)
            .await;
        let next_a = q.try_start_next(Lane::NetworkInstall).await;
        assert_eq!(next_a.as_deref(), Some(mod_job.job_id.as_str()));

        q.finish_job(&mod_job.job_id, JobStatus::Completed, None)
            .await;
        assert!(!q.is_all_idle().await);

        q.finish_job(&rvz.job_id, JobStatus::Completed, None).await;
        assert!(q.is_all_idle().await);

        // Confirm telemetry streamed over broadcast channel.
        let mut events = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            events.push(ev);
        }
        assert!(events.len() >= 6);
    }

    #[tokio::test]
    async fn job_coalescing_returns_existing_id_until_finished() {
        let q = DualLaneQueue::new(32);
        let (first, _) = q
            .enqueue(JobKind::RvzConvert, "rvz:RMGE01".into(), 4096, None)
            .await;
        let (second, _) = q
            .enqueue(JobKind::RvzConvert, "rvz:RMGE01".into(), 4096, None)
            .await;

        assert!(!first.coalesced);
        assert!(second.coalesced);
        assert_eq!(first.job_id, second.job_id);

        q.try_start_next(Lane::DiskCpu).await;
        q.finish_job(&first.job_id, JobStatus::Completed, None)
            .await;

        // After completion, same key gets a fresh job_id.
        let (third, _) = q
            .enqueue(JobKind::RvzConvert, "rvz:RMGE01".into(), 4096, None)
            .await;
        assert!(!third.coalesced);
        assert_ne!(third.job_id, first.job_id);
    }

    #[tokio::test]
    async fn boot_crash_recovery_resets_running_jobs_and_cleans_parts() {
        let dir = std::env::temp_dir().join(format!(
            "gx_queue_recovery_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let tracked_part = dir.join("GZLE01.iso.part");
        let orphan_part = dir.join("stray_download.part");
        let keep_file = dir.join("valid_game.rvz");
        std::fs::write(&tracked_part, b"partial-iso").unwrap();
        std::fs::write(&orphan_part, b"orphan").unwrap();
        std::fs::write(&keep_file, b"keep-me").unwrap();

        // Simulate daemon crashing while a Lane B job is Running.
        let q1 = DualLaneQueue::new(32);
        let (job, _) = q1
            .enqueue(
                JobKind::RvzConvert,
                "rvz:GZLE01".into(),
                10_000,
                Some(tracked_part.clone()),
            )
            .await;
        assert_eq!(q1.try_start_next(Lane::DiskCpu).await, Some(job.job_id.clone()));

        let state_path = dir.join("queue_state.json");
        q1.snapshot_state().await.save_atomic(&state_path).unwrap();

        // Reboot into fresh queue instance and run boot sweep.
        let persisted = PersistedQueueState::load_from_file(&state_path).unwrap();
        let q2 = DualLaneQueue::new(32);
        let report = q2
            .crash_recovery_sweep(persisted, std::slice::from_ref(&dir))
            .await;

        assert_eq!(report.reset_to_interrupted, vec![job.job_id.clone()]);
        assert!(!tracked_part.exists());
        assert!(!orphan_part.exists());
        assert!(keep_file.exists());
        assert_eq!(
            q2.get_job(&job.job_id).await.unwrap().status,
            JobStatus::Interrupted
        );
        assert!(q2.is_all_idle().await);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn cancelling_queued_job_removes_part_and_signals_token() {
        let dir = std::env::temp_dir().join(format!(
            "gx_queue_cancel_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("queued.iso.part");
        std::fs::write(&part, b"tmp").unwrap();

        let q = DualLaneQueue::new(32);
        let (job, token) = q
            .enqueue(
                JobKind::RvzConvert,
                "rvz:queued".into(),
                1024,
                Some(part.clone()),
            )
            .await;
        assert!(q.cancel_job(&job.job_id).await);
        assert!(token.load(Ordering::SeqCst));
        assert!(!part.exists());
        assert_eq!(
            q.get_job(&job.job_id).await.unwrap().status,
            JobStatus::Cancelled
        );
        assert!(q.is_all_idle().await);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
