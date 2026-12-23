import { Activity, ChevronDown, ChevronRight, Download, HardDrive, Package, ShieldCheck, Trash2, X } from 'lucide-react';
import { useState } from 'react';
import type { QueueJob } from '../types';
import { formatBytes } from '../utils/vaultEngine';

interface DualLaneQueueDrawerProps {
  open: boolean;
  jobs: QueueJob[];
  onClose: () => void;
  onCancelJob: (jobId: string) => void;
  onDeleteJob?: (jobId: string) => void;
  onInstallApk?: (absPath: string) => void;
  onClearCompleted: () => void;
}

export function DualLaneQueueDrawer({
  open,
  jobs,
  onClose,
  onCancelJob,
  onDeleteJob,
  onInstallApk,
  onClearCompleted,
}: DualLaneQueueDrawerProps) {
  const [showTech, setShowTech] = useState(false);

  if (!open) return null;

  const downloads = jobs.filter((j) => j.lane === 'A');
  const diskTasks = jobs.filter((j) => j.lane === 'B');
  const hasAny = jobs.length > 0;

  function renderJob(job: QueueJob) {
    const active = job.status === 'running' || job.status === 'queued';
    const isCompleted = job.status === 'completed';
    const isCancelled = job.status === 'cancelled';
    const isFailed = job.status === 'failed';
    const canInstallApk = Boolean(
      isCompleted &&
        job.outputPath &&
        job.outputPath.toLowerCase().endsWith('.apk') &&
        onInstallApk
    );

    return (
      <div
        key={job.id}
        className={`rounded-xl border p-3.5 flex flex-col gap-2 ${
          active
            ? 'border-[var(--gx-accent)]/45 bg-[var(--gx-accent-soft)]'
            : isFailed
            ? 'border-amber-400/35 bg-amber-500/[0.07]'
            : isCancelled
            ? 'border-rose-400/25 bg-rose-500/[0.05]'
            : 'border-white/10 bg-white/[0.025]'
        }`}
      >
        <div className="flex items-start justify-between gap-2">
          <div className="min-w-0">
            <div className="text-xs font-semibold text-white truncate">{job.title}</div>
            <div className={`mt-0.5 text-[11px] break-words ${isFailed ? 'text-amber-200' : 'text-slate-400'}`}>
              {job.error || job.stage}
            </div>
          </div>
          <span
            className={`font-mono text-[11px] font-semibold shrink-0 tabular-nums ${
              active
                ? 'text-[var(--gx-accent2)]'
                : isCompleted
                ? 'text-emerald-300'
                : isFailed
                ? 'text-amber-300'
                : isCancelled
                ? 'text-rose-300'
                : 'text-slate-400'
            }`}
          >
            {active
              ? `${job.percent.toFixed(0)}%`
              : isCompleted
              ? 'Done'
              : isFailed
              ? 'Failed'
              : isCancelled
              ? 'Cancelled'
              : job.status}
          </span>
        </div>

        <div className="h-2 w-full overflow-hidden rounded-full bg-black/50 border border-white/[0.06]">
          <div
            className={`h-full rounded-full transition-all duration-200 ${
              isCancelled || isFailed
                ? 'bg-rose-400/60'
                : isCompleted
                ? 'bg-emerald-400'
                : 'bg-gradient-to-r from-[var(--gx-accent)] to-emerald-400'
            }`}
            style={{ width: `${job.percent}%` }}
          />
        </div>

        <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 font-mono text-[10.5px] text-slate-400 tabular-nums">
          <span>
            {job.bytesTotal > 0
              ? `${formatBytes(job.bytesDone)} / ${formatBytes(job.bytesTotal)}`
              : job.bytesDone > 0
              ? `${formatBytes(job.bytesDone)} downloaded`
              : job.stage}
            {active && job.speedMbps > 0 ? ` · ${job.speedMbps.toFixed(1)} MB/s` : ''}
            {active && job.etaSec > 0 ? ` · ${job.etaSec}s left` : ''}
          </span>
          <div className="flex items-center gap-2">
            {canInstallApk && job.outputPath && (
              <button
                type="button"
                onClick={() => onInstallApk?.(job.outputPath!)}
                className="inline-flex items-center gap-1 rounded-lg bg-emerald-400 px-3 py-1 font-sans text-[11px] font-semibold text-slate-950 hover:bg-emerald-300"
              >
                <Package className="h-3 w-3" /> Install APK
              </button>
            )}
            {active ? (
              <button
                type="button"
                onClick={() => onCancelJob(job.id)}
                className="inline-flex items-center gap-1 rounded-lg border border-rose-400/45 bg-rose-500/15 px-2.5 py-1 font-sans text-[11px] font-semibold text-rose-200 hover:bg-rose-500/25"
              >
                <Trash2 className="h-3 w-3" /> Cancel
              </button>
            ) : onDeleteJob ? (
              <button
                type="button"
                onClick={() => onDeleteJob(job.id)}
                aria-label={`Delete ${job.title}`}
                className="inline-flex items-center gap-1 rounded-lg border border-white/15 bg-white/5 px-2.5 py-1 font-sans text-[11px] font-semibold text-slate-300 hover:border-rose-400/45 hover:bg-rose-500/15 hover:text-rose-200"
              >
                <Trash2 className="h-3 w-3" /> Delete
              </button>
            ) : null}
          </div>
        </div>
      </div>
    );
  }

  return (
    <div
      className="fixed inset-0 z-50 flex justify-end bg-black/65 backdrop-blur-sm"
      role="dialog"
      aria-modal="true"
      aria-label="Activity"
      onClick={onClose}
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="gx-drawer-enter flex h-full w-full max-w-xl flex-col border-l border-white/12 bg-[#080d17] shadow-2xl"
      >
        <div className="flex items-center justify-between border-b border-white/10 px-5 py-4">
          <div>
            <h2 className="font-display text-lg font-bold text-white flex items-center gap-2">
              <Activity className="h-5 w-5 text-[var(--gx-accent)]" />
              Activity
            </h2>
            <p className="text-xs text-slate-400">
              Downloads and disk tasks run side-by-side without slowing each other down.
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close activity drawer"
            className="inline-flex h-9 w-9 items-center justify-center rounded-xl border border-white/12 text-slate-300 hover:bg-white/10 hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-5 flex flex-col gap-6">
          {!hasAny && (
            <div className="rounded-2xl border border-dashed border-white/15 bg-white/[0.02] p-8 text-center">
              <p className="font-display text-sm font-semibold text-slate-200">No active tasks</p>
              <p className="mt-1 text-xs text-slate-400">
                Downloads, Drive transfers, disc conversions, and vault health checks appear here while running.
              </p>
            </div>
          )}

          {/* Downloads */}
          <section className="flex flex-col gap-3">
            <div className="flex items-center justify-between gap-2">
              <h3 className="font-display text-sm font-bold text-white flex items-center gap-2">
                <Download className="h-4 w-4 text-sky-300" />
                Downloads
              </h3>
              <span className="text-[11px] text-slate-400">Games, ports &amp; updates</span>
            </div>
            {downloads.length === 0 ? (
              <div className="rounded-xl border border-dashed border-white/12 p-4 text-xs text-slate-500">
                No active downloads.
              </div>
            ) : (
              downloads.map(renderJob)
            )}
          </section>

          {/* Disk Tasks */}
          <section className="flex flex-col gap-3">
            <div className="flex items-center justify-between gap-2">
              <h3 className="font-display text-sm font-bold text-white flex items-center gap-2">
                <HardDrive className="h-4 w-4 text-[var(--gx-accent)]" />
                Disk Tasks
              </h3>
              <span className="text-[11px] text-slate-400">Convert, organize &amp; verify</span>
            </div>
            {diskTasks.length === 0 ? (
              <div className="rounded-xl border border-dashed border-white/12 p-4 text-xs text-slate-500">
                No active disk tasks.
              </div>
            ) : (
              diskTasks.map(renderJob)
            )}
          </section>

          {/* Collapsed Technical Details */}
          <div className="rounded-xl border border-white/10 bg-white/[0.02] text-xs text-slate-400">
            <button
              type="button"
              onClick={() => setShowTech((v) => !v)}
              className="flex w-full items-center justify-between px-3.5 py-2.5 text-left font-semibold text-slate-300 hover:text-white"
            >
              <span className="inline-flex items-center gap-1.5">
                <ShieldCheck className="h-4 w-4 text-emerald-300" />
                Safe Background Handling
              </span>
              <span className="inline-flex items-center gap-1 text-[11px] text-slate-400">
                Technical details
                {showTech ? <ChevronDown className="h-3.5 w-3.5" /> : <ChevronRight className="h-3.5 w-3.5" />}
              </span>
            </button>
            {showTech && (
              <div className="border-t border-white/10 px-3.5 py-3 text-[11px] leading-relaxed text-slate-400">
                Incomplete temporary <code>.part</code> files are cleaned up automatically if a task is cancelled or interrupted. Your device stays awake only while an active transfer or conversion is in progress.
              </div>
            )}
          </div>
        </div>

        <div className="flex items-center justify-between border-t border-white/10 px-5 py-3.5 bg-black/25">
          <span className="text-[11px] text-slate-400">
            {jobs.filter((j) => j.status === 'running' || j.status === 'queued').length} active
          </span>
          <button
            type="button"
            onClick={onClearCompleted}
            className="rounded-xl border border-white/12 bg-white/5 px-3.5 py-1.5 text-xs font-semibold text-slate-200 hover:bg-white/10"
          >
            Clear Finished
          </button>
        </div>
      </div>
    </div>
  );
}
