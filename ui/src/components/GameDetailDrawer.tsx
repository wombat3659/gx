import { useEffect, useRef, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Cloud,
  Cpu,
  Disc,
  Download,
  FolderSearch,
  HardDrive,
  History,
  ImagePlus,
  Layers,
  Lock,
  Package,
  Pencil,
  Play,
  RefreshCw,
  RotateCcw,
  ShieldAlert,
  Sparkles,
  Trash2,
  Upload,
  X,
} from 'lucide-react';
import type {
  GameEntry,
  GamePort,
  PortScanReport,
  QueueJob,
  RunnerKind,
  SaveSnapshot,
  TargetOS,
} from '../types';
import { checkPreflightSpace, formatBytes, PREFLIGHT_BUFFER_BYTES } from '../utils/vaultEngine';
import {
  activatePortProfile,
  backupPortProfile,
  cleanupPostSetupRedundancies,
  downloadProfileApi,
  fetchSaveSnapshots,
  getAndroidBridge,
  refreshGameArt,
  savePortFolderOverride,
  scanOnDevicePortSaves,
  uninstallDeleteAllTraces,
  uploadGameArt,
} from '../utils/gxApi';
import { GameCoverArt } from './GameCoverArt';

interface GameDetailDrawerProps {
  game: GameEntry;
  artRevision: number;
  onArtUpdated: (gameId: string) => void;
  targetOs: TargetOS;
  availableDiskBytes: number;
  hasProdKeys?: boolean;
  ramAvailableBytes?: number | null;
  activeConversionJob?: QueueJob;
  activeDownloadJob?: QueueJob;
  onClose: () => void;
  onRefreshLibrary: () => void;
  onRenameGame: (gameId: string, newTitle: string) => Promise<boolean>;
  onChangeRunner: (gameId: string, runner: RunnerKind) => void;
  onStartRvzConvert: (game: GameEntry, deleteSourceRvz: boolean) => void;
  onCancelJob: (jobId: string) => void;
  onResolveConflict: (gameId: string, resolution: 'local' | 'remote' | 'both') => void;
  onRestoreSnapshot: (gameId: string, snapshotId: string) => void;
  onCreateSnapshot: (gameId: string) => void;
  onDownloadPort: (game: GameEntry, port: GamePort) => void;
  onDownloadGame: (game: GameEntry) => void;
  onSetupGame: (game: GameEntry, port?: GamePort) => void;
  onInstallApk: (absPath: string) => void;
  onInstallMod: (game: GameEntry, modId: string) => void;
  onRepullCleanCopy: (game: GameEntry) => void;
  onToast: (msg: string) => void;
}

export function GameDetailDrawer({
  game,
  artRevision,
  onArtUpdated,
  targetOs,
  availableDiskBytes,
  hasProdKeys: vaultHasProdKeys,
  ramAvailableBytes,
  activeConversionJob,
  activeDownloadJob,
  onClose,
  onRefreshLibrary,
  onRenameGame,
  onChangeRunner,
  onStartRvzConvert,
  onCancelJob,
  onResolveConflict,
  onRestoreSnapshot,
  onCreateSnapshot,
  onDownloadPort,
  onDownloadGame,
  onSetupGame,
  onInstallApk,
  onInstallMod,
  onRepullCleanCopy,
  onToast,
}: GameDetailDrawerProps) {
  const [tab, setTab] = useState<'overview' | 'convert' | 'saves' | 'mods'>('overview');
  const [deleteSourceRvz, setDeleteSourceRvz] = useState(false);
  const [showTechDetails, setShowTechDetails] = useState(false);
  const [showAdvancedSetup, setShowAdvancedSetup] = useState(false);

  // Inline Rename state
  const [renaming, setRenaming] = useState(false);
  const [renameDraft, setRenameDraft] = useState(game.title);
  const [renameBusy, setRenameBusy] = useState(false);

  // Dynamic Artwork controls (Refresh Art / Pick Image)
  const [artBusy, setArtBusy] = useState(false);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  // Live On-device Saves & .o2r/.otr Scanner + Real Snapshots
  const [scanReport, setScanReport] = useState<PortScanReport | null>(null);
  const [liveSnapshots, setLiveSnapshots] = useState<SaveSnapshot[]>(game.snapshots);
  const [scanBusy, setScanBusy] = useState(false);
  const [scanStatusMsg, setScanStatusMsg] = useState<string | null>(null);
  const [customFolderInput, setCustomFolderInput] = useState('');
  const [deleteConfirm, setDeleteConfirm] = useState(false);

  const portForOs = game.ports.find((p) => p.os === targetOs);
  const hasRealNativePort = Boolean(game.hasPortForOs && portForOs);
  const preflight = checkPreflightSpace(game.uncompressedIsoBytes, availableDiskBytes, PREFLIGHT_BUFFER_BYTES);
  const isRvz = game.format === 'rvz' && Boolean(game.hasGameFile);
  const androidBridge = getAndroidBridge();
  const androidPkg = game.androidPackage || portForOs?.androidPackage;
  const isPkgInstalled = Boolean(androidPkg && androidBridge?.isPackageInstalled?.(androidPkg));
  const isReadyToLaunch = Boolean(
    isPkgInstalled && androidPkg && androidBridge?.openAppPackage && (!game.driveGameFileId || game.hasGameFile)
  );
  const canSetUpGame = Boolean(
    (!game.hasGameFile && game.driveGameFileId) ||
      (portForOs && (portForOs.canDownload || portForOs.localApkPath)) ||
      game.hasGameFile
  );
  const saveBadgeCount = Math.max(
    liveSnapshots.length,
    game.snapshotCount ?? 0,
    scanReport?.saves_and_configs.length ?? 0
  );
  const neededBytes = Math.max(
    game.driveGameSizeBytes ?? 0,
    game.sizeBytes ?? 0,
    portForOs?.sizeBytes ?? 0
  );
  const hasEnoughSpace = availableDiskBytes <= 0 || neededBytes <= 0 || availableDiskBytes >= neededBytes + PREFLIGHT_BUFFER_BYTES;
  const hasProdKeys = Boolean(vaultHasProdKeys || (game as unknown as { hasProdKeys?: boolean }).hasProdKeys);
  const requiresProdKeys =
    !hasProdKeys &&
    (game.console.toLowerCase().includes('switch') ||
      game.id.toLowerCase().includes('las') ||
      game.id.toLowerCase().includes('links-awakening') ||
      game.ports.some((p) => p.portId.toLowerCase().includes('las-recomp')));

  async function loadLiveSnapshots() {
    const snaps = await fetchSaveSnapshots(game.id);
    if (snaps) setLiveSnapshots(snaps);
  }

  async function runOnDeviceScan() {
    setScanBusy(true);
    setScanStatusMsg(null);
    const [rep] = await Promise.all([
      scanOnDevicePortSaves(game.id, targetOs, portForOs?.portId),
      loadLiveSnapshots(),
    ]);
    setScanBusy(false);
    if (rep) {
      setScanReport(rep);
      if (rep.detected_dir) {
        setCustomFolderInput(rep.detected_dir);
        setScanStatusMsg(
          `Found ${rep.assets.length} game asset(s) and ${rep.saves_and_configs.length} save/config file(s) in ${rep.detected_dir}`
        );
      } else {
        setScanStatusMsg(
          `Checked ${rep.scanned_paths.length} folder(s) — no port folder found yet. Set a custom folder below if stored elsewhere.`
        );
      }
    } else {
      setScanStatusMsg('Local service is not responding yet.');
    }
  }

  useEffect(() => {
    setScanReport(null);
    setLiveSnapshots(game.snapshots);
    setRenaming(false);
    setRenameDraft(game.title);
    void loadLiveSnapshots();
  }, [game.id, game.title]);

  useEffect(() => {
    if (tab === 'saves' && !scanReport) {
      void runOnDeviceScan();
    }
  }, [tab, game.id]);

  async function handleSaveRename() {
    const next = renameDraft.trim();
    if (!next || renameBusy) return;
    setRenameBusy(true);
    const ok = await onRenameGame(game.id, next);
    setRenameBusy(false);
    if (ok) {
      setRenaming(false);
    }
  }

  async function handleRefreshArt() {
    setArtBusy(true);
    const res = await refreshGameArt(game.id);
    setArtBusy(false);
    if (res?.ok) {
      onArtUpdated(game.id);
      onToast(`Updated cover art for ${game.title}`);
    } else {
      onToast(res?.error || 'Could not find cover art online — try Pick Image');
    }
  }

  async function handlePickImageFile(file: File | null) {
    if (!file) return;
    setArtBusy(true);
    const res = await uploadGameArt(game.id, file);
    setArtBusy(false);
    if (res?.ok) {
      onArtUpdated(game.id);
      onToast(
        res.uploaded_to_drive
          ? `Saved cover art & synced to Google Drive`
          : `Saved cover art for ${game.title}`
      );
    } else {
      onToast(res?.error || 'Could not save image');
    }
  }

  async function handleSaveFolderOverride() {
    const trimmed = customFolderInput.trim();
    if (!trimmed) return;
    const res = await savePortFolderOverride(portForOs?.portId || game.id, trimmed);
    if (res?.ok) {
      onToast(`Saved custom folder -> ${trimmed}`);
      await runOnDeviceScan();
    } else {
      onToast(res?.error || 'Could not save custom folder');
    }
  }

  async function handleBackupOnDevice() {
    setScanBusy(true);
    const res = await backupPortProfile(game.id, targetOs, portForOs?.portId);
    setScanBusy(false);
    if (res?.ok) {
      setScanStatusMsg(
        `Backed up ${res.assets_backed_up ?? 0} asset(s) + ${res.saves_backed_up ?? 0} save(s) (${formatBytes(res.total_bytes ?? 0)})${res.synced_to_drive ? ' and synced to Google Drive.' : ' to your local vault.'}`
      );
      await loadLiveSnapshots();
      onCreateSnapshot(game.id);
      onToast(
        res.synced_to_drive
          ? `Backed up saves & synced to Google Drive`
          : `Backed up saves & .o2r for ${game.title}`
      );
    } else if (res?.error) {
      setScanStatusMsg(`Backup failed: ${res.error}`);
      onToast(res.error);
    }
  }

  async function handleActivateOnDevice() {
    setScanBusy(true);
    const res = await activatePortProfile(game.id, targetOs, portForOs?.portId, true, true);
    setScanBusy(false);
    if (res?.ok) {
      setScanStatusMsg(
        `Restored ${res.restored_assets ?? 0} asset(s) + ${res.restored_saves ?? 0} save(s) to ${res.restored_to}`
      );
      onToast(`Activated .o2r + saves on this device (${game.title})`);
    } else if (res?.error) {
      setScanStatusMsg(res.error);
      onToast(res.error);
    }
  }

  async function handlePullCloudProfile() {
    setScanBusy(true);
    const res = await downloadProfileApi({
      game_id: game.id,
      os: targetOs,
      drive_file_id: game.driveProfileFileId,
      filename: game.driveProfileFilename,
    });
    setScanBusy(false);
    if (res?.ok) {
      onToast(`Downloading cloud saves & .o2r for ${game.title}...`);
    } else {
      onToast(res?.error || 'Could not pull cloud saves from Google Drive');
    }
  }

  async function handleCleanupRedundancies() {
    setScanBusy(true);
    const res = await cleanupPostSetupRedundancies(game.id, targetOs, portForOs?.portId);
    setScanBusy(false);
    if (res?.ok && res.cleanup) {
      const removedCount =
        res.cleanup.removed_files?.length ??
        (res.cleanup.removed_installer_apk?.length ?? 0) +
          (res.cleanup.removed_raw_rom_copies?.length ?? 0);
      const protectedCount = res.cleanup.protected_assets?.length ?? 0;
      setScanStatusMsg(
        `Removed ${removedCount} extra file(s), freed ${formatBytes(res.cleanup.freed_bytes)}${protectedCount > 0 ? ` (kept ${protectedCount} extracted asset(s))` : ''}.`
      );
      onToast(`Freed ${formatBytes(res.cleanup.freed_bytes)} safely`);
      await runOnDeviceScan();
    } else {
      onToast(res?.error || 'No extra ROM copies found to clean');
    }
  }

  async function handleDeleteAllTraces() {
    const res = await uninstallDeleteAllTraces(game.id, targetOs, portForOs?.portId, true);
    if (res?.ok) {
      const pkgToRemove = res.package_name_to_uninstall || androidPkg;
      if (pkgToRemove && androidBridge?.uninstallPackage) {
        androidBridge.uninstallPackage(pkgToRemove);
      }
      onToast(
        `Backed up saves & removed ${res.deleted_count ?? 0} item(s) (${formatBytes(res.freed_bytes ?? 0)} freed)`
      );
      setDeleteConfirm(false);
      // Bug #3 fix: immediately refresh the live catalog so UI badges update right away
      onRefreshLibrary();
    } else if (res?.error) {
      onToast(`Uninstall failed: ${res.error}`);
    }
  }

  return (
    <div
      className="fixed inset-0 z-50 flex justify-end bg-black/70 backdrop-blur-sm"
      role="dialog"
      aria-modal="true"
      aria-label={`${game.title} details`}
      onClick={onClose}
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="gx-drawer-enter relative flex h-full w-full max-w-2xl flex-col overflow-hidden border-l border-white/12 bg-[#080d17] shadow-2xl"
      >
        {/* Dynamic Cover Art Hero Header */}
        <div className="relative h-56 shrink-0 overflow-hidden">
          <GameCoverArt game={game} artRevision={artRevision} heroZoom className="h-full w-full" />

          <button
            type="button"
            onClick={onClose}
            aria-label="Close game detail drawer"
            className="absolute right-4 top-4 z-20 inline-flex h-10 w-10 items-center justify-center rounded-xl border border-white/15 bg-black/60 text-white backdrop-blur-md hover:bg-black/80 transition-colors"
          >
            <X className="h-5 w-5" />
          </button>

          {/* Refresh Art / Pick Image / Rename Controls */}
          <div className="absolute left-4 top-4 z-20 flex flex-wrap items-center gap-2 pr-14">
            <button
              type="button"
              disabled={artBusy}
              onClick={() => void handleRefreshArt()}
              className="inline-flex items-center gap-1.5 rounded-xl border border-white/15 bg-black/60 px-3 py-1.5 text-xs font-semibold text-white backdrop-blur-md hover:border-[var(--gx-accent)] disabled:opacity-50"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${artBusy ? 'animate-spin' : ''}`} />
              <span>Refresh Art</span>
            </button>
            <button
              type="button"
              disabled={artBusy}
              onClick={() => fileInputRef.current?.click()}
              className="inline-flex items-center gap-1.5 rounded-xl border border-white/15 bg-black/60 px-3 py-1.5 text-xs font-semibold text-white backdrop-blur-md hover:border-[var(--gx-accent)] disabled:opacity-50"
            >
              <ImagePlus className="h-3.5 w-3.5" />
              <span>Pick Image</span>
            </button>
            <button
              type="button"
              onClick={() => {
                setRenameDraft(game.title);
                setRenaming((v) => !v);
              }}
              className="inline-flex items-center gap-1.5 rounded-xl border border-white/15 bg-black/60 px-3 py-1.5 text-xs font-semibold text-white backdrop-blur-md hover:border-[var(--gx-accent)]"
            >
              <Pencil className="h-3.5 w-3.5" />
              <span>Rename</span>
            </button>
            <input
              ref={fileInputRef}
              type="file"
              accept="image/webp,image/png,image/jpeg,image/*"
              className="hidden"
              onChange={(e) => {
                void handlePickImageFile(e.target.files?.[0] ?? null);
                e.target.value = '';
              }}
            />
          </div>

          <div className="absolute inset-x-0 bottom-0 z-10 p-5">
            <div className="flex flex-wrap items-center gap-2 text-xs text-slate-300">
              <span>{game.console}</span>
              <span aria-hidden="true">·</span>
              {game.hasGameFile ? (
                <span className="inline-flex items-center gap-1 text-emerald-300">
                  {game.encrypted && <Lock className="h-3 w-3 text-amber-200" />}
                  {hasRealNativePort ? 'Game & Port Ready' : 'Stored on This Device'}
                </span>
              ) : game.driveGameFileId ? (
                <span className="inline-flex items-center gap-1 text-sky-300">
                  <Cloud className="h-3 w-3" /> Available on Google Drive
                </span>
              ) : (
                <span className="inline-flex items-center gap-1 text-amber-200">
                  Port Ready (Needs Your Game File)
                </span>
              )}
            </div>
            <h2 className="mt-1 font-display text-2xl font-bold text-white break-words">{game.title}</h2>
          </div>
        </div>

        {/* Inline Rename Form */}
        {renaming && (
          <div className="flex flex-wrap items-center gap-2 border-b border-white/10 bg-[#0b1220] px-5 py-3 shrink-0">
            <input
              type="text"
              value={renameDraft}
              onChange={(e) => setRenameDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void handleSaveRename();
                if (e.key === 'Escape') setRenaming(false);
              }}
              placeholder="Enter display title..."
              aria-label="Rename game title"
              className="flex-1 min-w-[180px] rounded-xl border border-white/15 bg-[#060a12] px-3 py-2 text-xs text-white outline-none focus:border-[var(--gx-accent)]"
            />
            <button
              type="button"
              disabled={renameBusy || !renameDraft.trim()}
              onClick={() => void handleSaveRename()}
              className="rounded-xl bg-[var(--gx-accent)] px-3.5 py-2 text-xs font-semibold text-slate-950 disabled:opacity-45"
            >
              {renameBusy ? 'Saving...' : 'Save Name'}
            </button>
            <button
              type="button"
              onClick={() => setRenaming(false)}
              className="rounded-xl border border-white/12 px-3 py-2 text-xs text-slate-300 hover:bg-white/5"
            >
              Cancel
            </button>
          </div>
        )}

        {/* Drawer Sub-Tabs */}
        <div className="flex items-center gap-1 border-b border-white/10 bg-[#0b111d] px-5 py-2.5 overflow-x-auto shrink-0" role="tablist">
          {(
            [
              { id: 'overview', label: 'Overview' },
              { id: 'convert', label: 'Convert to ISO' },
              { id: 'saves', label: `Saves & .o2r (${saveBadgeCount})`, alert: Boolean(game.saveConflict?.active) },
              { id: 'mods', label: `Mods (${game.mods.length})` },
            ] as const
          ).map((t) => (
            <button
              key={t.id}
              type="button"
              role="tab"
              aria-selected={tab === t.id}
              onClick={() => setTab(t.id)}
              className={`inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-semibold transition-colors whitespace-nowrap ${
                tab === t.id
                  ? 'bg-[var(--gx-accent-soft)] text-[var(--gx-accent)] border border-[var(--gx-accent)]/40'
                  : 'text-slate-400 hover:text-slate-100 border border-transparent'
              }`}
            >
              <span>{t.label}</span>
              {'alert' in t && t.alert && (
                <span className="rounded bg-rose-500/25 px-1.5 py-0.5 text-[10px] text-rose-200">Conflict</span>
              )}
            </button>
          ))}
        </div>

        {/* Scrollable Drawer Body */}
        <div className="flex-1 overflow-y-auto p-5 flex flex-col gap-5">
          {/* Active Download Progress Banner */}
          {activeDownloadJob && (activeDownloadJob.status === 'running' || activeDownloadJob.status === 'queued') && (
            <div className="rounded-2xl border border-[var(--gx-accent)]/50 bg-[var(--gx-accent-soft)] p-4 flex flex-col gap-2.5">
              <div className="flex items-center justify-between gap-2 text-xs font-semibold">
                <span className="text-white truncate">{activeDownloadJob.title}</span>
                <span className="font-mono text-[var(--gx-accent2)] tabular-nums shrink-0">
                  {activeDownloadJob.percent.toFixed(0)}%
                  {activeDownloadJob.speedMbps > 0 ? ` · ${activeDownloadJob.speedMbps.toFixed(1)} MB/s` : ''}
                </span>
              </div>
              <div className="h-2.5 w-full overflow-hidden rounded-full bg-black/50 border border-white/10">
                <div
                  className="h-full rounded-full bg-gradient-to-r from-[var(--gx-accent)] to-emerald-400 transition-all duration-200"
                  style={{ width: `${Math.max(4, activeDownloadJob.percent)}%` }}
                />
              </div>
              <div className="flex items-center justify-between text-[11px] font-mono text-slate-300 tabular-nums">
                <span>
                  {activeDownloadJob.bytesTotal > 0
                    ? `${formatBytes(activeDownloadJob.bytesDone)} / ${formatBytes(activeDownloadJob.bytesTotal)}`
                    : activeDownloadJob.stage}
                </span>
                <button
                  type="button"
                  onClick={() => onCancelJob(activeDownloadJob.id)}
                  className="font-sans rounded-lg border border-rose-400/50 bg-rose-500/20 px-3 py-1 text-xs font-semibold text-rose-200 hover:bg-rose-500/30"
                >
                  Cancel
                </button>
              </div>
            </div>
          )}

          {/* Active Save Conflict Banner */}
          {game.saveConflict?.active && (
            <div className="rounded-2xl border border-rose-400/45 bg-rose-500/[0.09] p-4 flex flex-col gap-3">
              <div className="flex items-start gap-3">
                <AlertTriangle className="mt-0.5 h-5 w-5 shrink-0 text-rose-300" />
                <div className="min-w-0 flex-1">
                  <h3 className="font-display text-sm font-bold text-rose-100">
                    Save Conflict — Changed on Two Devices
                  </h3>
                  <p className="mt-1 text-xs text-rose-200/80">
                    Both devices edited this save since your last sync. Nothing was overwritten—choose which version to keep.
                  </p>
                </div>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={() => onResolveConflict(game.id, 'local')}
                  className="rounded-xl border border-white/15 bg-white/10 px-3.5 py-2 text-xs font-semibold text-white hover:bg-white/15"
                >
                  Keep Local
                </button>
                <button
                  type="button"
                  onClick={() => onResolveConflict(game.id, 'remote')}
                  className="rounded-xl border border-amber-300/40 bg-amber-400/15 px-3.5 py-2 text-xs font-semibold text-amber-100 hover:bg-amber-400/25"
                >
                  Keep Remote
                </button>
                <button
                  type="button"
                  onClick={() => onResolveConflict(game.id, 'both')}
                  className="rounded-xl bg-[var(--gx-accent)] px-3.5 py-2 text-xs font-semibold text-slate-950 hover:opacity-90"
                >
                  Keep Both
                </button>
              </div>
            </div>
          )}

          {/* Damaged File Alert */}
          {game.verifyStatus === 'Corrupted' && (
            <div className="rounded-2xl border border-amber-400/45 bg-amber-500/[0.09] p-4 flex flex-col gap-3">
              <div className="flex items-start gap-3">
                <ShieldAlert className="mt-0.5 h-5 w-5 shrink-0 text-amber-300" />
                <div>
                  <h3 className="font-display text-sm font-bold text-amber-100">
                    Damaged File Detected (Kept Safe on Disk)
                  </h3>
                  <p className="mt-1 text-xs text-amber-200/80">
                    This file failed its health check. It was not deleted—download a clean copy from your backup to replace it.
                  </p>
                </div>
              </div>
              <div>
                <button
                  type="button"
                  onClick={() => onRepullCleanCopy(game)}
                  className="inline-flex items-center gap-2 rounded-xl bg-amber-400 px-4 py-2 text-xs font-semibold text-slate-950 hover:bg-amber-300"
                >
                  <Download className="h-3.5 w-3.5" /> Download Clean Copy
                </button>
              </div>
            </div>
          )}

          {/* TAB 1: OVERVIEW */}
          {tab === 'overview' && (
            <>
              <p className="text-sm text-slate-300 leading-relaxed">{game.note}</p>

              {/* Bug #14 fix: Honest Cloud / Port status banner (never contradictory!) */}
              {!game.hasGameFile && game.driveGameFileId && (
                <div className="rounded-2xl border border-sky-400/35 bg-sky-500/[0.08] p-4 flex items-start gap-3">
                  <Cloud className="mt-0.5 h-4 w-4 shrink-0 text-sky-300" />
                  <div className="text-xs text-sky-100/90 leading-relaxed break-words">
                    <strong>Available on Google Drive:</strong>{' '}
                    Found <code>{game.driveGameFilename}</code>
                    {game.driveGameSizeBytes ? ` (${formatBytes(game.driveGameSizeBytes)})` : ''} in your Drive archive — tap{' '}
                    <strong>Set Up Game</strong> below to download, extract, and install automatically.
                  </div>
                </div>
              )}

              {!game.hasGameFile && !game.driveGameFileId && (
                <div className="rounded-2xl border border-amber-400/35 bg-amber-500/[0.07] p-4 flex items-start gap-3">
                  <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-300" />
                  <div className="text-xs text-amber-100/90 leading-relaxed">
                    <strong>Port Only — Needs Your Game File:</strong>{' '}
                    Add your own game dump into your vault (or connect &amp; unlock Google Drive in Settings) to pair it automatically with this port.
                  </div>
                </div>
              )}

              {game.hasGameFile && !hasRealNativePort && (
                <div className="rounded-2xl border border-sky-400/35 bg-sky-500/[0.07] p-4 flex items-start gap-3">
                  <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0 text-sky-300" />
                  <div className="text-xs text-sky-100/90 leading-relaxed">
                    <strong>Stored in Vault ({game.console}):</strong> No {targetOs} native port linked yet — your game stays archived safely for emulator or future port support.
                  </div>
                </div>
              )}

              {/* #7 Available vs. Needed Space Card */}
              {(neededBytes > 0 || availableDiskBytes > 0) && (
                <div
                  className={`rounded-2xl border p-3.5 flex flex-wrap items-center justify-between gap-2 text-xs ${
                    hasEnoughSpace
                      ? 'border-emerald-400/25 bg-emerald-500/[0.06]'
                      : 'border-rose-400/40 bg-rose-500/[0.08]'
                  }`}
                >
                  <div className="flex items-center gap-2 text-slate-200">
                    <HardDrive className={`h-4 w-4 shrink-0 ${hasEnoughSpace ? 'text-emerald-300' : 'text-rose-300'}`} />
                    <span>
                      <strong>Storage:</strong>{' '}
                      {neededBytes > 0 ? `Needs ~${formatBytes(neededBytes)}` : 'Size unknown'}
                      {availableDiskBytes > 0 ? ` · ${formatBytes(availableDiskBytes)} free` : ''}
                      {typeof ramAvailableBytes === 'number' && ramAvailableBytes > 0 ? ` · RAM ${formatBytes(ramAvailableBytes)} free` : ''}
                    </span>
                  </div>
                  <span className={`font-semibold ${hasEnoughSpace ? 'text-emerald-300' : 'text-rose-300'}`}>
                    {hasEnoughSpace ? 'Enough space' : 'Low space'}
                  </span>
                </div>
              )}

              {/* #8 Switch prod.keys requirement prompt */}
              {requiresProdKeys && (
                <div className="rounded-2xl border border-amber-400/35 bg-amber-500/[0.08] p-3.5 flex items-start gap-2.5 text-xs text-amber-100/90">
                  <Lock className="mt-0.5 h-4 w-4 shrink-0 text-amber-300" />
                  <p className="leading-relaxed">
                    <strong>Requires <code>prod.keys</code>:</strong> Dump <code>prod.keys</code> from your own Switch console and place it in your vault or port folder before running this title. Keys are never bundled with gx.
                  </p>
                </div>
              )}

              {/* Single Dedicated Primary CTA: Set Up Game (or Launch when ready!) */}
              <div className="flex flex-col gap-2.5">
                <div className="flex flex-wrap items-center gap-2.5">
                  {isReadyToLaunch ? (
                    <button
                      type="button"
                      onClick={() => {
                        const launched = androidBridge?.openAppPackage?.(androidPkg!);
                        onToast(launched ? `Launched ${game.title}` : `Could not launch ${game.title}`);
                      }}
                      className="flex-1 inline-flex items-center justify-center gap-2 rounded-xl bg-emerald-400 px-5 py-3.5 text-sm font-bold text-slate-950 hover:bg-emerald-300 transition-colors"
                    >
                      <Play className="h-4 w-4" />
                      <span>Launch Game</span>
                    </button>
                  ) : canSetUpGame ? (
                    <button
                      type="button"
                      disabled={Boolean(activeDownloadJob)}
                      onClick={() => onSetupGame(game, portForOs)}
                      className="flex-1 inline-flex items-center justify-center gap-2 rounded-xl bg-gradient-to-r from-[var(--gx-accent)] to-emerald-400 px-5 py-3.5 text-sm font-bold text-slate-950 hover:opacity-90 disabled:opacity-50 transition-opacity"
                    >
                      <Sparkles className="h-4 w-4" />
                      <span>
                        {activeDownloadJob
                          ? 'Setting Up Game...'
                          : portForOs?.localApkPath &&
                              (targetOs === 'android' || targetOs === 'quest') &&
                              !isPkgInstalled &&
                              (game.hasGameFile || !game.driveGameFileId)
                            ? 'Set Up Game (Install APK)'
                            : 'Set Up Game'}
                      </span>
                    </button>
                  ) : null}

                  {isRvz && (
                    <button
                      type="button"
                      onClick={() => setTab('convert')}
                      className="inline-flex items-center justify-center gap-2 rounded-xl border border-white/15 bg-white/5 px-4 py-3.5 text-sm font-semibold text-white hover:border-[var(--gx-accent)]"
                    >
                      <Disc className="h-4 w-4 text-[var(--gx-accent)]" />
                      <span>Convert to ISO</span>
                    </button>
                  )}
                </div>

                {/* Collapsed Advanced Manual Actions (hidden by default to keep setup 1-tap simple!) */}
                <div className="rounded-xl border border-white/10 bg-white/[0.02] text-xs">
                  <button
                    type="button"
                    onClick={() => setShowAdvancedSetup((v) => !v)}
                    className="flex w-full items-center justify-between px-3.5 py-2.5 text-left font-medium text-slate-400 hover:text-slate-200"
                  >
                    <span>Individual Setup Steps (Advanced)</span>
                    {showAdvancedSetup ? <ChevronDown className="h-4 w-4" /> : <ChevronRight className="h-4 w-4" />}
                  </button>
                  {showAdvancedSetup && (
                    <div className="flex flex-wrap items-center gap-2 border-t border-white/10 px-3.5 py-3">
                      {game.driveGameFileId && (
                        <button
                          type="button"
                          disabled={Boolean(activeDownloadJob)}
                          onClick={() => onDownloadGame(game)}
                          className="inline-flex items-center gap-1.5 rounded-lg border border-white/15 bg-white/5 px-3 py-1.5 text-xs font-semibold text-white hover:border-[var(--gx-accent)] disabled:opacity-45"
                        >
                          <Cloud className="h-3.5 w-3.5" />
                          <span>{game.hasGameFile ? 'Re-Download Game' : 'Download Game Only'}</span>
                        </button>
                      )}
                      {portForOs && portForOs.canDownload && (
                        <button
                          type="button"
                          disabled={Boolean(activeDownloadJob)}
                          onClick={() => onDownloadPort(game, portForOs)}
                          className="inline-flex items-center gap-1.5 rounded-lg border border-white/15 bg-white/5 px-3 py-1.5 text-xs font-semibold text-white hover:border-[var(--gx-accent)] disabled:opacity-45"
                        >
                          <Download className="h-3.5 w-3.5" />
                          <span>{portForOs.downloaded ? 'Re-Download Port' : 'Download Port Only'}</span>
                        </button>
                      )}
                      {portForOs?.localApkPath && (targetOs === 'android' || targetOs === 'quest') && (
                        <button
                          type="button"
                          onClick={() => onInstallApk(portForOs.localApkPath!)}
                          className="inline-flex items-center gap-1.5 rounded-lg border border-emerald-400/40 bg-emerald-500/15 px-3 py-1.5 text-xs font-semibold text-emerald-200 hover:bg-emerald-500/25"
                        >
                          <Package className="h-3.5 w-3.5" />
                          <span>Install APK</span>
                        </button>
                      )}
                      {game.driveProfileFileId && (
                        <button
                          type="button"
                          disabled={scanBusy}
                          onClick={() => void handlePullCloudProfile()}
                          className="inline-flex items-center gap-1.5 rounded-lg border border-sky-400/40 bg-sky-500/15 px-3 py-1.5 text-xs font-semibold text-sky-200 hover:bg-sky-500/25 disabled:opacity-45"
                        >
                          <Cloud className="h-3.5 w-3.5" />
                          <span>Pull Cloud Saves</span>
                        </button>
                      )}
                    </div>
                  )}
                </div>
              </div>

              {/* Launch Method Selector — only displays Native Port when a real native port exists for this OS */}
              <div className="rounded-2xl border border-white/10 bg-white/[0.025] p-4 flex flex-col gap-3">
                <h3 className="font-display text-sm font-bold text-white flex items-center gap-2">
                  <Cpu className="h-4 w-4 text-[var(--gx-accent)]" /> How to Play
                </h3>
                {hasRealNativePort ? (
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                    <button
                      type="button"
                      onClick={() => onChangeRunner(game.id, 'native_port')}
                      className={`rounded-xl border p-3 text-left transition-all ${
                        game.runner === 'native_port'
                          ? 'border-[var(--gx-accent)] bg-[var(--gx-accent-soft)]'
                          : 'border-white/10 bg-black/25 hover:border-white/25'
                      }`}
                    >
                      <div className="flex items-center justify-between text-xs font-semibold text-white">
                        <span>Native Port</span>
                        <span className="text-[11px] text-emerald-300">Active</span>
                      </div>
                      <p className="mt-1 text-[11.5px] text-slate-400">
                        Runs directly on {targetOs} without an external emulator.
                      </p>
                    </button>
                    <button
                      type="button"
                      onClick={() => onChangeRunner(game.id, 'emulator')}
                      className={`rounded-xl border p-3 text-left transition-all ${
                        game.runner === 'emulator'
                          ? 'border-sky-400 bg-sky-500/15'
                          : 'border-white/10 bg-black/25 hover:border-white/25'
                      }`}
                    >
                      <div className="flex items-center justify-between text-xs font-semibold text-white">
                        <span>Emulator ({game.console})</span>
                        <span className="text-[11px] text-sky-300">Optional</span>
                      </div>
                      <p className="mt-1 text-[11.5px] text-slate-400">
                        Keep the original ROM/ISO archived for emulator play.
                      </p>
                    </button>
                  </div>
                ) : (
                  <div className="rounded-xl border border-sky-400/35 bg-sky-500/10 p-3 text-left">
                    <div className="flex items-center justify-between text-xs font-semibold text-white">
                      <span>{game.console} Game Archive</span>
                      <span className="text-[11px] text-sky-300">No {targetOs} Native Port</span>
                    </div>
                    <p className="mt-1 text-[11.5px] text-slate-300">
                      Stored as a {game.console} game archive. Play using your preferred {game.console} emulator or compatible device.
                    </p>
                  </div>
                )}
              </div>

              {/* Ports List — with real per-port Download & Install APK buttons */}
              <div className="rounded-2xl border border-white/10 bg-white/[0.025] p-4 flex flex-col gap-3">
                <div className="flex items-center justify-between">
                  <h3 className="font-display text-sm font-bold text-white flex items-center gap-2">
                    <Layers className="h-4 w-4 text-[var(--gx-accent)]" /> Matching Ports
                  </h3>
                  <span className="text-xs text-slate-400">{game.ports.length} build{game.ports.length === 1 ? '' : 's'}</span>
                </div>
                {game.ports.length > 0 ? (
                  <div className="divide-y divide-white/[0.07]">
                    {game.ports.map((p) => (
                      <div key={`${p.portId}-${p.os}`} className="flex flex-wrap items-center justify-between gap-2 py-2.5 first:pt-0 last:pb-0">
                        <div className="min-w-0">
                          <div className="flex flex-wrap items-center gap-2 text-xs font-semibold text-white">
                            <span>{p.displayName}</span>
                            <span className="font-mono text-[11px] uppercase text-[var(--gx-accent)]">{p.os}</span>
                            {p.vrMode === 'quest_vr' && (
                              <span className="rounded bg-purple-500/20 px-1.5 py-0.5 text-[10px] text-purple-200">Quest VR</span>
                            )}
                          </div>
                          <div className="mt-0.5 text-[11px] text-slate-400">
                            {p.driveFileId
                              ? `Google Drive: ${p.driveFilename}`
                              : p.githubRepo
                              ? `GitHub: ${p.githubRepo}`
                              : 'Connect Google Drive to download'}
                            {p.sizeBytes > 0 ? ` · ${formatBytes(p.sizeBytes)}` : ''}
                          </div>
                        </div>
                        <div className="flex items-center gap-1.5">
                          {p.localApkPath && (
                            <button
                              type="button"
                              onClick={() => onInstallApk(p.localApkPath!)}
                              className="rounded-lg bg-emerald-400 px-2.5 py-1 text-[11px] font-semibold text-slate-950 hover:bg-emerald-300"
                            >
                              Install APK
                            </button>
                          )}
                          {p.canDownload && (
                            <button
                              type="button"
                              disabled={Boolean(activeDownloadJob)}
                              onClick={() => onDownloadPort(game, p)}
                              className="inline-flex items-center gap-1 rounded-lg border border-[var(--gx-accent)]/50 bg-[var(--gx-accent-soft)] px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-[var(--gx-accent)] hover:text-slate-950 disabled:opacity-45"
                            >
                              <Download className="h-3 w-3" /> {p.downloaded ? 'Re-Download' : 'Download'}
                            </button>
                          )}
                        </div>
                      </div>
                    ))}
                  </div>
                ) : (
                  <p className="text-xs text-slate-400">No native port available yet for {game.title}.</p>
                )}
              </div>

              {/* Collapsed Technical Details (Disc ID, paths, hashes hidden cleanly by default!) */}
              <div className="rounded-2xl border border-white/10 bg-white/[0.02] text-xs">
                <button
                  type="button"
                  onClick={() => setShowTechDetails((v) => !v)}
                  className="flex w-full items-center justify-between px-4 py-3 text-left font-semibold text-slate-300 hover:text-white"
                >
                  <span>Technical Details</span>
                  <span className="inline-flex items-center gap-1 text-[11px] text-slate-400">
                    {showTechDetails ? 'Hide' : 'Show'}
                    {showTechDetails ? <ChevronDown className="h-3.5 w-3.5" /> : <ChevronRight className="h-3.5 w-3.5" />}
                  </span>
                </button>
                {showTechDetails && (
                  <div className="border-t border-white/10 p-4 flex flex-col gap-2">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="text-slate-400">Game ID</span>
                      <code className="text-slate-200">{game.id}</code>
                    </div>
                    {game.discId && (
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="text-slate-400">Disc ID</span>
                        <code className="text-[var(--gx-accent2)]">{game.discId}</code>
                      </div>
                    )}
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="text-slate-400">Vault Path</span>
                      <code className="text-slate-200 break-all">{game.relPath}</code>
                    </div>
                    {portForOs?.localApkPath && (
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="text-slate-400">Downloaded APK</span>
                        <code className="text-emerald-300 break-all">{portForOs.localApkPath}</code>
                      </div>
                    )}
                    {androidPkg && (
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="text-slate-400">Android Package</span>
                        <code className="text-slate-200">{androidPkg}</code>
                      </div>
                    )}
                    {game.blake3Hash && (
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="text-slate-400">Checksum</span>
                        <code className="text-slate-300">{game.blake3Hash.slice(0, 24)}…</code>
                      </div>
                    )}
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="text-slate-400">File Health</span>
                      <span className={game.verifyStatus === 'Ok' ? 'text-emerald-300 font-semibold' : 'text-amber-300 font-semibold'}>
                        {game.verifyStatus === 'Ok' ? 'Verified' : 'Damaged'}
                      </span>
                    </div>
                  </div>
                )}
              </div>

              {/* Safe Uninstall: Delete All Traces (backs up saves & .o2r first!) */}
              <div className="rounded-2xl border border-rose-400/25 bg-rose-950/20 p-4 flex flex-wrap items-center justify-between gap-3">
                <div className="min-w-0 flex-1">
                  <div className="text-xs font-bold text-rose-100">Delete All Traces on This Device</div>
                  <p className="mt-0.5 text-[11px] text-rose-200/75">
                    Backs up your saves &amp; extracted assets first, then cleans up port data and cached installers.
                  </p>
                </div>
                {!deleteConfirm ? (
                  <button
                    type="button"
                    onClick={() => setDeleteConfirm(true)}
                    className="inline-flex items-center gap-1.5 rounded-xl border border-rose-400/45 bg-rose-500/15 px-3.5 py-2 text-xs font-semibold text-rose-200 hover:bg-rose-500/25"
                  >
                    <Trash2 className="h-3.5 w-3.5" /> Delete All Traces
                  </button>
                ) : (
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => void handleDeleteAllTraces()}
                      className="rounded-xl bg-rose-500 px-3.5 py-2 text-xs font-semibold text-white hover:bg-rose-400"
                    >
                      Confirm (Backup First)
                    </button>
                    <button
                      type="button"
                      onClick={() => setDeleteConfirm(false)}
                      className="rounded-xl border border-white/15 px-3 py-2 text-xs text-slate-300"
                    >
                      Cancel
                    </button>
                  </div>
                )}
              </div>
            </>
          )}

          {/* TAB 2: ON-DEVICE RVZ -> ISO */}
          {tab === 'convert' && (
            <div className="flex flex-col gap-4">
              <div className="rounded-2xl border border-white/10 bg-white/[0.025] p-4 flex flex-col gap-3">
                <div className="flex items-center justify-between gap-2">
                  <h3 className="font-display text-sm font-bold text-white flex items-center gap-2">
                    <Disc className="h-4 w-4 text-[var(--gx-accent)]" /> Convert RVZ to ISO
                  </h3>
                  <span className="text-[11px] text-slate-400">Runs on this device</span>
                </div>
                <p className="text-xs text-slate-400 leading-relaxed">
                  Unpacks a compressed <code>.rvz</code> file into a playable <code>.iso</code> right on this device. Safe to cancel anytime.
                </p>

                {!isRvz ? (
                  <div className="rounded-xl border border-white/10 bg-black/30 p-3 text-xs text-slate-300">
                    {game.hasGameFile
                      ? `This game is already in .${game.format} format and does not need conversion.`
                      : 'Add your .rvz game file to the vault first to convert it to .iso.'}
                  </div>
                ) : (
                  <>
                    {/* Real Storage Space Check */}
                    <div
                      className={`rounded-xl border p-3.5 flex flex-col gap-2 ${
                        preflight.ok
                          ? 'border-emerald-400/30 bg-emerald-500/[0.07]'
                          : 'border-rose-400/45 bg-rose-500/[0.09]'
                      }`}
                    >
                      <div className="text-xs font-semibold">
                        <span className={preflight.ok ? 'text-emerald-200' : 'text-rose-200'}>
                          {preflight.ok
                            ? 'Enough Free Space'
                            : 'Not Enough Free Space — Conversion Blocked'}
                        </span>
                      </div>
                      <div className="grid grid-cols-3 gap-2 font-mono text-[11px] tabular-nums">
                        <div>
                          <div className="text-slate-400">Output Size</div>
                          <div className="text-white">{formatBytes(preflight.requiredBytes)}</div>
                        </div>
                        <div>
                          <div className="text-slate-400">Needed (+512 MB)</div>
                          <div className="text-white">{formatBytes(preflight.requiredWithBufferBytes)}</div>
                        </div>
                        <div>
                          <div className="text-slate-400">Free Space</div>
                          <div className={preflight.ok ? 'text-emerald-300' : 'text-rose-300'}>
                            {formatBytes(preflight.availableBytes)}
                          </div>
                        </div>
                      </div>
                    </div>

                    <label className="flex items-center justify-between gap-3 rounded-xl border border-white/10 bg-black/25 p-3.5 cursor-pointer">
                      <div>
                        <div className="text-xs font-semibold text-white">Delete original .rvz when finished</div>
                        <div className="text-[11px] text-slate-400">
                          Off by default so your compact backup stays intact.
                        </div>
                      </div>
                      <input
                        type="checkbox"
                        checked={deleteSourceRvz}
                        onChange={(e) => setDeleteSourceRvz(e.target.checked)}
                        className="h-4 w-4 accent-[var(--gx-accent)]"
                      />
                    </label>

                    {activeConversionJob && (activeConversionJob.status === 'running' || activeConversionJob.status === 'queued') ? (
                      <div className="rounded-xl border border-[var(--gx-accent)]/45 bg-[var(--gx-accent-soft)] p-4 flex flex-col gap-2.5">
                        <div className="flex items-center justify-between text-xs font-semibold">
                          <span className="text-white">Converting disc image...</span>
                          <span className="font-mono text-[var(--gx-accent2)] tabular-nums">
                            {activeConversionJob.percent.toFixed(0)}%
                          </span>
                        </div>
                        <div className="h-2.5 w-full overflow-hidden rounded-full bg-black/50 border border-white/10">
                          <div
                            className="h-full rounded-full bg-gradient-to-r from-[var(--gx-accent)] to-emerald-400 transition-all duration-200"
                            style={{ width: `${activeConversionJob.percent}%` }}
                          />
                        </div>
                        <div className="flex items-center justify-between text-[11px] text-slate-300">
                          <span>Canceling removes temporary files automatically.</span>
                          <button
                            type="button"
                            onClick={() => onCancelJob(activeConversionJob.id)}
                            className="inline-flex items-center gap-1 rounded-lg border border-rose-400/50 bg-rose-500/20 px-3 py-1.5 text-xs font-semibold text-rose-200 hover:bg-rose-500/30"
                          >
                            <Trash2 className="h-3.5 w-3.5" /> Cancel
                          </button>
                        </div>
                      </div>
                    ) : (
                      <button
                        type="button"
                        disabled={!preflight.ok}
                        onClick={() => onStartRvzConvert(game, deleteSourceRvz)}
                        className={`inline-flex items-center justify-center gap-2 rounded-xl px-4 py-3 text-sm font-semibold transition-all ${
                          preflight.ok
                            ? 'bg-[var(--gx-accent)] text-slate-950 hover:opacity-90'
                            : 'cursor-not-allowed border border-white/10 bg-white/5 text-slate-500'
                        }`}
                      >
                        <Play className="h-4 w-4" />
                        <span>Convert to ISO</span>
                      </button>
                    )}

                    {game.hasIsoCompanion && (
                      <div className="flex items-center gap-2 rounded-xl border border-emerald-400/30 bg-emerald-500/[0.08] px-3.5 py-2.5 text-xs text-emerald-200">
                        <CheckCircle2 className="h-4 w-4 shrink-0" />
                        <span>ISO copy is ready alongside your .rvz backup.</span>
                      </div>
                    )}
                  </>
                )}
              </div>
            </div>
          )}

          {/* TAB 3: ON-DEVICE SAVES & .o2r/.otr SCANNER + REAL SNAPSHOT HISTORY */}
          {tab === 'saves' && (
            <div className="flex flex-col gap-4">
              <div className="rounded-2xl border border-[var(--gx-accent)]/35 bg-[var(--gx-accent-soft)]/30 p-4 flex flex-col gap-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <h3 className="font-display text-sm font-bold text-white flex items-center gap-2">
                      <FolderSearch className="h-4 w-4 text-[var(--gx-accent)]" />
                      On-Device Saves &amp; Extracted Assets
                    </h3>
                    <p className="mt-0.5 text-xs text-slate-300">
                      {targetOs === 'windows'
                        ? 'Finds your Windows port folder (under %LOCALAPPDATA%\\gx or %APPDATA%) and backs up your saves and .o2r/.otr files.'
                        : targetOs === 'linux'
                          ? 'Finds your Linux port folder (under ~/.local/share/gx or $XDG_CONFIG_HOME) and backs up your saves and .o2r/.otr files.'
                          : 'Finds your port folder (/2S2H/, /SOH/, etc.) and backs up your saves and .o2r/.otr files ready to restore on any device.'}
                    </p>
                  </div>
                  <button
                    type="button"
                    disabled={scanBusy}
                    onClick={() => void runOnDeviceScan()}
                    className="rounded-xl border border-white/15 bg-black/40 px-3 py-1.5 text-xs font-semibold text-white hover:border-[var(--gx-accent)] disabled:opacity-50"
                  >
                    {scanBusy ? 'Scanning...' : 'Re-Scan Device'}
                  </button>
                </div>

                {scanStatusMsg && (
                  <div className="rounded-xl border border-white/10 bg-black/40 px-3 py-2 text-xs text-slate-200">
                    {scanStatusMsg}
                  </div>
                )}

                {scanReport && (
                  <div className="grid grid-cols-3 gap-2 font-mono text-[11px] tabular-nums">
                    <div className="rounded-xl border border-white/10 bg-black/35 p-2.5">
                      <div className="text-slate-400">Assets (.o2r/.otr)</div>
                      <div className="mt-0.5 text-sm font-bold text-emerald-300">{scanReport.assets.length}</div>
                    </div>
                    <div className="rounded-xl border border-white/10 bg-black/35 p-2.5">
                      <div className="text-slate-400">Saves &amp; Configs</div>
                      <div className="mt-0.5 text-sm font-bold text-white">{scanReport.saves_and_configs.length}</div>
                    </div>
                    <div className="rounded-xl border border-white/10 bg-black/35 p-2.5">
                      <div className="text-slate-400">Extra ROM Copies</div>
                      <div className="mt-0.5 text-sm font-bold text-amber-300">{scanReport.reclaimable_raw_roms.length}</div>
                    </div>
                  </div>
                )}

                <div className="flex flex-wrap gap-2">
                  <button
                    type="button"
                    disabled={scanBusy}
                    onClick={() => void handleBackupOnDevice()}
                    className="inline-flex items-center gap-1.5 rounded-xl bg-[var(--gx-accent)] px-3.5 py-2 text-xs font-semibold text-slate-950 hover:opacity-90 disabled:opacity-50"
                  >
                    <Upload className="h-3.5 w-3.5" /> Backup Saves &amp; .o2r
                  </button>
                  <button
                    type="button"
                    disabled={scanBusy}
                    onClick={() => void handleActivateOnDevice()}
                    className="inline-flex items-center gap-1.5 rounded-xl border border-emerald-400/40 bg-emerald-500/15 px-3.5 py-2 text-xs font-semibold text-emerald-200 hover:bg-emerald-500/25 disabled:opacity-50"
                  >
                    <Download className="h-3.5 w-3.5" /> Activate (.o2r + Saves)
                  </button>
                  <button
                    type="button"
                    disabled={scanBusy}
                    onClick={() => void handleCleanupRedundancies()}
                    className="inline-flex items-center gap-1.5 rounded-xl border border-amber-400/40 bg-amber-500/15 px-3.5 py-2 text-xs font-semibold text-amber-200 hover:bg-amber-500/25 disabled:opacity-50"
                  >
                    <Trash2 className="h-3.5 w-3.5" /> Clean Extra ROM Copies
                  </button>
                </div>

                {/* Per-Game Custom Folder Override */}
                <div className="flex flex-wrap items-center gap-2 pt-1">
                  <input
                    type="text"
                    value={customFolderInput}
                    onChange={(e) => setCustomFolderInput(e.target.value)}
                    placeholder={
                      targetOs === 'windows'
                        ? 'Custom port folder (e.g. %LOCALAPPDATA%\\gx\\2S2H)'
                        : targetOs === 'linux'
                          ? 'Custom port folder (e.g. ~/.local/share/gx/2S2H)'
                          : 'Custom port folder (e.g. /storage/emulated/0/2S2H)'
                    }
                    aria-label="Custom port data folder override"
                    className="flex-1 min-w-[200px] rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 font-mono text-xs text-white outline-none focus:border-[var(--gx-accent)]"
                  />
                  <button
                    type="button"
                    onClick={() => void handleSaveFolderOverride()}
                    className="rounded-xl border border-white/15 bg-white/10 px-3 py-2 text-xs font-semibold text-white hover:border-[var(--gx-accent)]"
                  >
                    Save Folder Override
                  </button>
                </div>
              </div>

              <div className="flex items-center justify-between gap-2">
                <div>
                  <h3 className="font-display text-sm font-bold text-white flex items-center gap-2">
                    <History className="h-4 w-4 text-[var(--gx-accent)]" /> Save Backups (Last 5)
                  </h3>
                  <p className="text-xs text-slate-400">
                    Restoring always backs up your current save first.
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => void handleBackupOnDevice()}
                  className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--gx-accent)]/50 bg-[var(--gx-accent-soft)] px-3 py-2 text-xs font-semibold text-white hover:bg-[var(--gx-accent)] hover:text-slate-950 transition-colors whitespace-nowrap"
                >
                  <HardDrive className="h-3.5 w-3.5" /> Backup Now
                </button>
              </div>

              {liveSnapshots.length === 0 ? (
                <div className="rounded-2xl border border-dashed border-white/15 p-6 text-center text-xs text-slate-400">
                  No backups yet for this game. Tap <strong>Backup Saves &amp; .o2r</strong> above to create one.
                </div>
              ) : (
                <div className="flex flex-col gap-2.5">
                  {liveSnapshots.map((snap, idx) => (
                    <div
                      key={snap.id}
                      className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-white/10 bg-white/[0.025] p-3.5"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2 text-xs">
                          <span className="font-semibold text-white">{snap.note}</span>
                          {idx === 0 && <span className="text-[11px] font-medium text-emerald-300">Latest</span>}
                        </div>
                        <div className="mt-1 flex flex-wrap items-center gap-2 text-[11px] text-slate-400">
                          <span>{snap.deviceId}</span>
                          <span>·</span>
                          <span>{snap.timestamp}</span>
                          <span>·</span>
                          <span>{formatBytes(snap.sizeBytes)}</span>
                        </div>
                      </div>
                      <button
                        type="button"
                        onClick={() => onRestoreSnapshot(game.id, snap.id)}
                        className="inline-flex items-center gap-1.5 rounded-xl border border-white/15 bg-white/5 px-3 py-2 text-xs font-semibold text-white hover:border-[var(--gx-accent)] transition-colors whitespace-nowrap"
                      >
                        <RotateCcw className="h-3.5 w-3.5" /> Restore
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          {/* TAB 4: MODS */}
          {tab === 'mods' && (
            <div className="flex flex-col gap-3">
              <div>
                <h3 className="font-display text-sm font-bold text-white flex items-center gap-2">
                  <Sparkles className="h-4 w-4 text-[var(--gx-accent)]" /> Mods for {game.title}
                </h3>
                <p className="text-xs text-slate-400">
                  Only applies to this game so your other titles stay untouched.
                </p>
              </div>
              {game.mods.length === 0 ? (
                <div className="rounded-2xl border border-dashed border-white/15 p-6 text-center text-xs text-slate-400">
                  No mods added for this game yet.
                </div>
              ) : (
                game.mods.map((mod) => (
                  <div
                    key={mod.id}
                    className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-white/10 bg-white/[0.025] p-4"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2 text-sm font-semibold text-white">
                        <span>{mod.title}</span>
                        <span className="text-xs font-normal text-slate-400">· {mod.category}</span>
                      </div>
                      <p className="mt-1 text-xs text-slate-400">{mod.description}</p>
                      <p className="mt-1 text-[11px] text-slate-500">{formatBytes(mod.sizeBytes)}</p>
                    </div>
                    <button
                      type="button"
                      onClick={() => onInstallMod(game, mod.id)}
                      className={`rounded-xl px-3.5 py-2 text-xs font-semibold transition-colors whitespace-nowrap ${
                        mod.installed
                          ? 'border border-emerald-400/35 bg-emerald-500/15 text-emerald-200 hover:bg-emerald-500/25'
                          : 'bg-[var(--gx-accent)] text-slate-950 hover:opacity-90'
                      }`}
                    >
                      {mod.installed ? 'Re-sync' : 'Install Mod'}
                    </button>
                  </div>
                ))
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
