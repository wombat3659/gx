import { useMemo, useState } from 'react';
import {
  AlertTriangle,
  Archive,
  CheckCircle2,
  Copy,
  Database,
  FolderTree,
  HardDrive,
  Lock,
  Play,
  RotateCcw,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  Unlock,
} from 'lucide-react';
import type {
  DuplicatePair,
  FormatActionType,
  FormatPreviewItem,
  GameEntry,
  PreferredDiscFormat,
  QuarantineItem,
  QueueJob,
  ViewportMode,
} from '../types';
import { checkPreflightSpace, formatBytes } from '../utils/vaultEngine';

interface VaultToolsViewProps {
  viewport: ViewportMode;
  games: GameEntry[];
  activeVaultPath: string;
  availableDiskBytes: number;
  totalDiskBytes: number;
  storageLabel: string;
  preferredFormat: PreferredDiscFormat;
  onChangePreferredFormat: (fmt: PreferredDiscFormat) => void;
  formatItems: FormatPreviewItem[];
  formatApplied: boolean;
  onRefreshFormatPlan: () => void;
  onReindexVault: () => Promise<void>;
  onApplyFormatVault: (mode: 'copy' | 'move', destPath: string) => void;
  onExportVaultVacuum: (destPath: string) => void;
  duplicates: DuplicatePair[];
  quarantine: QuarantineItem[];
  onQuarantineDuplicate: (dupId: string) => void;
  onIgnoreFormatVariant: (dupId: string) => void;
  onRestoreQuarantine: (quarId: string) => void;
  onPurgeQuarantine: (quarId: string) => void;
  onStartVerifyVault: (deepNod: boolean) => void;
  activeVerifyJob?: QueueJob;
  activeFormatJob?: QueueJob;
  activeExportJob?: QueueJob;
  onCancelJob: (jobId: string) => void;
  onRepullCorruptedGame: (game: GameEntry) => void;
  initialSubTab?: 'layout' | 'format' | 'dedup' | 'verify';
}

const ACTION_STYLE: Record<
  FormatActionType,
  { label: string; classes: string; shortNote: string }
> = {
  passthrough: {
    label: 'Copy Protected',
    classes: 'border-sky-400/40 bg-sky-500/15 text-sky-200',
    shortNote: 'Already protected & ready — copies straight over.',
  },
  unbundle_reencrypt: {
    label: 'Split Pack',
    classes: 'border-amber-400/45 bg-amber-500/15 text-amber-200',
    shortNote: 'Splits into clean folders (games protected, mods & saves ready to use).',
  },
  plain_copy: {
    label: 'Copy Ready',
    classes: 'border-emerald-400/40 bg-emerald-500/15 text-emerald-200',
    shortNote: 'Game port apps, mods, and saves copy ready to use.',
  },
  route_inbox: {
    label: 'Send to Inbox',
    classes: 'border-slate-400/35 bg-slate-500/15 text-slate-200',
    shortNote: 'Unknown file — sent to Inbox so you can pick its game later.',
  },
};

export function VaultToolsView({
  viewport,
  games,
  activeVaultPath,
  availableDiskBytes,
  totalDiskBytes,
  storageLabel,
  preferredFormat,
  onChangePreferredFormat,
  formatItems,
  formatApplied,
  onRefreshFormatPlan,
  onReindexVault,
  onApplyFormatVault,
  onExportVaultVacuum,
  duplicates,
  quarantine,
  onQuarantineDuplicate,
  onIgnoreFormatVariant,
  onRestoreQuarantine,
  onPurgeQuarantine,
  onStartVerifyVault,
  activeVerifyJob,
  activeFormatJob,
  activeExportJob,
  onCancelJob,
  onRepullCorruptedGame,
  initialSubTab = 'layout',
}: VaultToolsViewProps) {
  const [subTab, setSubTab] = useState<'layout' | 'format' | 'dedup' | 'verify'>(initialSubTab);
  const [formatMode, setFormatMode] = useState<'copy' | 'move'>('copy');
  const [destPath, setDestPath] = useState(
    activeVaultPath || '/storage/emulated/0/GxMesh/'
  );
  const [confirmApply, setConfirmApply] = useState(false);
  const [exportDest, setExportDest] = useState('/mnt/usb_exfat/GxVault_Portable/');
  const [deepNodCheck, setDeepNodCheck] = useState(true);
  const [purgeConfirmId, setPurgeConfirmId] = useState<string | null>(null);
  const [reindexing, setReindexing] = useState(false);

  const totalFormatBytes = useMemo(
    () => formatItems.reduce((acc, it) => acc + it.sizeBytes, 0),
    [formatItems]
  );
  const formatSpaceGuard = checkPreflightSpace(totalFormatBytes, availableDiskBytes);

  const exactDups = duplicates.filter((d) => d.kind === 'exact_duplicate' && !d.resolved);
  const variantDups = duplicates.filter((d) => d.kind === 'format_variant' && !d.resolved);
  const reclaimableBytes = exactDups.reduce((acc, d) => acc + d.reclaimableBytes, 0);

  const canonicalRootDisplay = activeVaultPath || (viewport === 'desktop' ? '~/GxVault' : '/storage/emulated/0/GxMesh/');

  return (
    <div className="flex flex-col gap-5">
      {/* Sub-navigation bar */}
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-white/10 bg-[#0c121e]/80 p-3 backdrop-blur-xl">
        <div className="flex flex-wrap items-center gap-1" role="tablist" aria-label="Vault sections">
          {(
            [
              { id: 'layout', label: 'Folders & Storage' },
              { id: 'format', label: 'Organize Vault' },
              { id: 'dedup', label: `Duplicates (${exactDups.length + quarantine.length})` },
              { id: 'verify', label: 'Health Check' },
            ] as const
          ).map((t) => (
            <button
              key={t.id}
              type="button"
              role="tab"
              aria-selected={subTab === t.id}
              onClick={() => setSubTab(t.id)}
              className={`rounded-xl px-3.5 py-2 text-xs font-semibold transition-all whitespace-nowrap ${
                subTab === t.id
                  ? 'bg-[var(--gx-accent-soft)] text-[var(--gx-accent)] border border-[var(--gx-accent)]/45'
                  : 'text-slate-400 hover:text-slate-200 border border-transparent'
              }`}
            >
              {t.label}
            </button>
          ))}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={reindexing}
            onClick={async () => {
              setReindexing(true);
              await onReindexVault();
              setReindexing(false);
            }}
            className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--gx-accent)]/45 bg-[var(--gx-accent-soft)] px-3 py-1.5 text-xs font-semibold text-white hover:bg-[var(--gx-accent)] hover:text-slate-950 disabled:opacity-50"
          >
            <RotateCcw className={`h-3.5 w-3.5 ${reindexing ? 'animate-spin' : ''}`} />
            <span>{reindexing ? 'Re-Indexing...' : 'Re-Index Vault'}</span>
          </button>
          <span className="text-[11px] text-slate-400 px-2 tabular-nums">
            {availableDiskBytes > 0
              ? `${storageLabel}: ${formatBytes(availableDiskBytes)} free${totalDiskBytes > 0 ? ` of ${formatBytes(totalDiskBytes)}` : ''}`
              : 'Portable Vault · Ready for USB & Cloud'}
          </span>
        </div>
      </div>

      {/* SECTION 1: FOLDERS & PORTABLE STORAGE */}
      {subTab === 'layout' && (
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-5">
          {/* Vault Folders & Encryption */}
          <div className="lg:col-span-7 rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <h2 className="font-display text-lg font-bold text-white flex items-center gap-2">
                  <FolderTree className="h-5 w-5 text-[var(--gx-accent)]" />
                  Vault Folders &amp; Privacy
                </h2>
                <p className="mt-0.5 text-xs text-slate-400">
                  Same clean folder structure on this device and Google Drive (<code>gx/archive/</code>). Location:{' '}
                  <code className="text-[var(--gx-accent2)]">{canonicalRootDisplay}</code>
                </p>
              </div>
            </div>

            {/* Protected Folders */}
            <div className="rounded-xl border border-amber-400/30 bg-amber-500/[0.06] p-4 flex flex-col gap-2.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="inline-flex items-center gap-1.5 text-xs font-bold text-amber-200">
                  <Lock className="h-3.5 w-3.5" /> Protected Folders (Games &amp; System Files)
                </span>
                <span className="text-[11px] text-amber-300/80">Protected by your passphrase</span>
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5 text-xs">
                <div className="rounded-lg border border-white/10 bg-black/30 p-3">
                  <code className="font-semibold text-amber-100">games/</code>
                  <p className="mt-1 text-[11.5px] text-slate-400">
                    Your game files ({games.filter((g) => g.hasGameFile).length} stored on this device).
                  </p>
                </div>
                <div className="rounded-lg border border-white/10 bg-black/30 p-3">
                  <code className="font-semibold text-amber-100">system/</code>
                  <p className="mt-1 text-[11.5px] text-slate-400">
                    Firmware, BIOS, and keys — kept hidden from your game list.
                  </p>
                </div>
              </div>
            </div>

            {/* Ready-to-Use Folders */}
            <div className="rounded-xl border border-emerald-400/25 bg-emerald-500/[0.05] p-4 flex flex-col gap-2.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="inline-flex items-center gap-1.5 text-xs font-bold text-emerald-200">
                  <Unlock className="h-3.5 w-3.5" /> Ready-to-Use Folders (Fast Access)
                </span>
                <span className="text-[11px] text-emerald-300/80">Unencrypted for instant launch &amp; sync</span>
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5 text-xs">
                <div className="rounded-lg border border-white/10 bg-black/30 p-3">
                  <code className="font-semibold text-emerald-100">ports/</code>
                  <p className="mt-1 text-[11.5px] text-slate-400">
                    Native ports split strictly by device (windows, linux, android, quest-vr).
                  </p>
                </div>
                <div className="rounded-lg border border-white/10 bg-black/30 p-3">
                  <code className="font-semibold text-emerald-100">mods/</code>
                  <p className="mt-1 text-[11.5px] text-slate-400">
                    Shared and per-device texture packs and patches kept separate by game.
                  </p>
                </div>
                <div className="rounded-lg border border-white/10 bg-black/30 p-3">
                  <code className="font-semibold text-emerald-100">saves/</code>
                  <p className="mt-1 text-[11.5px] text-slate-400">
                    Game saves, extracted assets, and your last 5 automatic backup snapshots.
                  </p>
                </div>
                <div className="rounded-lg border border-white/10 bg-black/30 p-3">
                  <code className="font-semibold text-emerald-100">art/</code>
                  <p className="mt-1 text-[11.5px] text-slate-400">
                    Shared cover artwork synced between Phone, Quest 3S, PC, and Chromebook.
                  </p>
                </div>
              </div>
            </div>

            {/* Inbox & Trash */}
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5 text-xs">
              <div className="rounded-xl border border-white/10 bg-white/[0.02] p-3">
                <code className="font-semibold text-slate-200">inbox/</code>
                <p className="mt-1 text-[11.5px] text-slate-400">
                  Holds unknown files until you pick their game.
                </p>
              </div>
              <div className="rounded-xl border border-white/10 bg-white/[0.02] p-3">
                <code className="font-semibold text-slate-200">.gx_quarantine/</code>
                <p className="mt-1 text-[11.5px] text-slate-400">
                  Safety trash with one-tap restore so nothing is deleted by accident.
                </p>
              </div>
            </div>
          </div>

          {/* Portable Storage Card */}
          <div className="lg:col-span-5 flex flex-col gap-5">
            <div className="rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-4">
              <div className="flex items-center justify-between">
                <h2 className="font-display text-lg font-bold text-white flex items-center gap-2">
                  <Database className="h-5 w-5 text-[var(--gx-accent)]" />
                  Storage &amp; Backups
                </h2>
                <span className="text-xs text-emerald-300 font-medium">Plug &amp; Play</span>
              </div>

              <div className="rounded-xl border border-white/10 bg-black/30 p-3.5 text-xs flex flex-col gap-2">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="text-slate-400">Vault Folder</span>
                  <code className="text-white break-all">{canonicalRootDisplay}</code>
                </div>
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="text-slate-400">Free Space ({storageLabel})</span>
                  <span className="font-mono text-emerald-300 font-semibold tabular-nums">
                    {availableDiskBytes > 0
                      ? `${formatBytes(availableDiskBytes)}${totalDiskBytes > 0 ? ` / ${formatBytes(totalDiskBytes)}` : ''}`
                      : 'Checking...'}
                  </span>
                </div>
              </div>

              {/* Preferred Disc Format Selector */}
              <div className="flex flex-col gap-2">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-semibold text-slate-200">Preferred Game Format</span>
                </div>
                <div className="grid grid-cols-3 gap-2" role="group" aria-label="Preferred disc format">
                  {(
                    [
                      { id: 'rvz', title: 'RVZ', desc: 'Smallest size' },
                      { id: 'iso', title: 'ISO', desc: 'Uncompressed' },
                      { id: 'on_demand', title: 'Auto', desc: 'Unpack if needed' },
                    ] as const
                  ).map((opt) => (
                    <button
                      key={opt.id}
                      type="button"
                      onClick={() => onChangePreferredFormat(opt.id)}
                      className={`rounded-xl border p-2.5 text-left transition-all ${
                        preferredFormat === opt.id
                          ? 'border-[var(--gx-accent)] bg-[var(--gx-accent-soft)] text-white'
                          : 'border-white/10 bg-black/25 text-slate-400 hover:border-white/25'
                      }`}
                    >
                      <div className="text-xs font-bold">{opt.title}</div>
                      <div className="mt-0.5 text-[10.5px] opacity-75">{opt.desc}</div>
                    </button>
                  ))}
                </div>
              </div>

              {/* Export / Move Vault */}
              <div className="border-t border-white/10 pt-4 flex flex-col gap-3">
                <div>
                  <h3 className="text-xs font-bold text-white flex items-center gap-1.5">
                    <HardDrive className="h-3.5 w-3.5 text-[var(--gx-accent)]" />
                    Back Up or Move Vault
                  </h3>
                  <p className="mt-1 text-[11.5px] text-slate-400">
                    Safely copies your vault and database to another drive while keeping your original intact.
                  </p>
                </div>

                <input
                  type="text"
                  value={exportDest}
                  onChange={(e) => setExportDest(e.target.value)}
                  aria-label="Export destination path"
                  className="w-full rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 font-mono text-xs text-slate-100 outline-none focus:border-[var(--gx-accent)]"
                />

                {activeExportJob && (activeExportJob.status === 'running' || activeExportJob.status === 'queued') ? (
                  <div className="rounded-xl border border-[var(--gx-accent)]/40 bg-[var(--gx-accent-soft)] p-3 flex flex-col gap-2">
                    <div className="flex items-center justify-between text-xs font-semibold text-white">
                      <span>Exporting vault backup...</span>
                      <span className="font-mono tabular-nums">{activeExportJob.percent.toFixed(0)}%</span>
                    </div>
                    <div className="h-2 w-full overflow-hidden rounded-full bg-black/40">
                      <div
                        className="h-full bg-[var(--gx-accent)] transition-all duration-200"
                        style={{ width: `${activeExportJob.percent}%` }}
                      />
                    </div>
                  </div>
                ) : (
                  <button
                    type="button"
                    onClick={() => onExportVaultVacuum(exportDest)}
                    className="inline-flex items-center justify-center gap-2 rounded-xl border border-[var(--gx-accent)]/50 bg-[var(--gx-accent-soft)] px-4 py-2.5 text-xs font-semibold text-white hover:bg-[var(--gx-accent)] hover:text-slate-950 transition-colors"
                  >
                    <Copy className="h-3.5 w-3.5" /> Export Safe Backup
                  </button>
                )}
              </div>
            </div>
          </div>
        </div>
      )}

      {/* SECTION 2: ORGANIZE VAULT (REAL LIVE SCAN -> APPLY) */}
      {subTab === 'format' && (
        <div className="rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-5">
          <div className="flex flex-wrap items-start justify-between gap-4">
            <div>
              <h2 className="font-display text-lg font-bold text-white flex items-center gap-2">
                <Archive className="h-5 w-5 text-[var(--gx-accent)]" />
                Organize Vault
              </h2>
              <p className="mt-1 text-xs text-slate-400 max-w-2xl">
                Scans your real vault folder for loose or unsorted files. Safe Copy leaves your originals untouched until you verify everything.
              </p>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={onRefreshFormatPlan}
                className="rounded-xl border border-white/12 bg-white/5 px-3 py-2 text-xs font-semibold text-slate-200 hover:border-[var(--gx-accent)]"
              >
                Re-Scan Folder
              </button>
              <div className="flex items-center gap-1.5 rounded-xl border border-white/12 bg-black/35 p-1">
                <button
                  type="button"
                  onClick={() => setFormatMode('copy')}
                  className={`rounded-lg px-3 py-1.5 text-xs font-semibold transition-colors ${
                    formatMode === 'copy'
                      ? 'bg-[var(--gx-accent)] text-slate-950'
                      : 'text-slate-300 hover:text-white'
                  }`}
                >
                  Safe Copy
                </button>
                <button
                  type="button"
                  onClick={() => setFormatMode('move')}
                  className={`rounded-lg px-3 py-1.5 text-xs font-semibold transition-colors ${
                    formatMode === 'move'
                      ? 'bg-amber-400 text-slate-950'
                      : 'text-slate-300 hover:text-white'
                  }`}
                >
                  Move
                </button>
              </div>
            </div>
          </div>

          {/* Destination + Real Free Space Check (proper gap so labels never collide!) */}
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            <div className="rounded-xl border border-white/10 bg-black/30 p-3.5 flex flex-col gap-1.5">
              <label htmlFor="format-dest-path" className="text-xs font-semibold text-slate-300">
                Destination Folder
              </label>
              <input
                id="format-dest-path"
                type="text"
                value={destPath}
                onChange={(e) => setDestPath(e.target.value)}
                className="w-full rounded-lg border border-white/12 bg-[#060a12] px-3 py-2 font-mono text-xs text-white outline-none focus:border-[var(--gx-accent)]"
              />
            </div>

            <div
              className={`rounded-xl border p-3.5 flex flex-col justify-between gap-2 ${
                formatSpaceGuard.ok || formatItems.length === 0
                  ? 'border-emerald-400/30 bg-emerald-500/[0.06]'
                  : 'border-rose-400/45 bg-rose-500/[0.08]'
              }`}
            >
              <div className="flex flex-wrap items-center justify-between gap-2 text-xs font-semibold text-emerald-200">
                <span className="inline-flex items-center gap-1.5">
                  <ShieldCheck className="h-4 w-4" />
                  {formatItems.length === 0
                    ? 'Storage Ready'
                    : formatSpaceGuard.ok
                    ? 'Enough Free Space'
                    : 'Not Enough Free Space'}
                </span>
                <span className="text-[11px]">{formatMode === 'copy' ? 'Originals Kept Safe' : 'Moves Originals'}</span>
              </div>
              <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 font-mono text-xs tabular-nums text-slate-300">
                <span>
                  Needed:{' '}
                  <strong className="text-white">
                    {formatItems.length === 0 ? '0 B' : formatBytes(totalFormatBytes)}
                  </strong>
                  {!formatSpaceGuard.ok && formatItems.length > 0 && (
                    <span className="ml-1 text-[10px] text-rose-300">(+512 MB safety buffer)</span>
                  )}
                </span>
                <span>
                  Available ({storageLabel}):{' '}
                  <strong className={formatSpaceGuard.ok || formatItems.length === 0 ? 'text-emerald-300' : 'text-rose-300'}>
                    {availableDiskBytes > 0 ? formatBytes(availableDiskBytes) : 'Unknown'}
                  </strong>
                </span>
              </div>
            </div>
          </div>

          {/* Live Scan Items or Honest Empty State */}
          {formatItems.length === 0 ? (
            <div className="rounded-2xl border border-emerald-400/25 bg-emerald-500/[0.06] p-8 text-center flex flex-col items-center gap-2">
              <CheckCircle2 className="h-8 w-8 text-emerald-300" />
              <p className="font-display text-base font-bold text-white">Everything is already organized</p>
              <p className="text-xs text-slate-300 max-w-md">
                No loose or unsorted files were found in <code>{canonicalRootDisplay}</code>. Drop new games, ports, or archives into your vault folder and tap Re-Scan Folder anytime.
              </p>
            </div>
          ) : (
            <div className="flex flex-col gap-3">
              {formatItems.map((item) => {
                const badge = ACTION_STYLE[item.action];
                return (
                  <div
                    key={item.id}
                    className="rounded-xl border border-white/10 bg-white/[0.02] p-4 flex flex-col gap-2.5"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className={`inline-flex items-center rounded-lg border px-2.5 py-1 text-[11px] font-semibold ${badge.classes}`}>
                        {badge.label}
                      </span>
                      <span className="font-mono text-xs text-slate-400 tabular-nums">{formatBytes(item.sizeBytes)}</span>
                    </div>

                    <div className="grid grid-cols-1 md:grid-cols-2 gap-2 font-mono text-xs">
                      <div className="rounded-lg bg-black/30 px-3 py-2 text-slate-400 truncate" title={item.sourcePath}>
                        From: <span className="text-slate-200">{item.sourcePath}</span>
                      </div>
                      <div className="rounded-lg bg-black/30 px-3 py-2 text-slate-400 truncate" title={item.targetPath}>
                        To: <span className="text-[var(--gx-accent2)]">{item.targetPath}</span>
                      </div>
                    </div>

                    <p className="text-xs text-slate-300">{item.reason}</p>

                    {item.splitChildren && item.splitChildren.length > 0 && (
                      <div className="flex flex-wrap gap-2 pt-1">
                        {item.splitChildren.map((child) => (
                          <span
                            key={child.path}
                            className={`inline-flex items-center gap-1 rounded-md border px-2 py-0.5 font-mono text-[11px] ${
                              child.tier === 'encrypted'
                                ? 'border-amber-400/35 bg-amber-500/10 text-amber-200'
                                : 'border-emerald-400/35 bg-emerald-500/10 text-emerald-200'
                            }`}
                          >
                            {child.tier === 'encrypted' ? <Lock className="h-2.5 w-2.5" /> : <Unlock className="h-2.5 w-2.5" />}
                            {child.path}
                          </span>
                        ))}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}

          {/* Explicit Confirmation & Apply Bar (only shown when files need organizing) */}
          {formatItems.length > 0 && (
            activeFormatJob && (activeFormatJob.status === 'running' || activeFormatJob.status === 'queued') ? (
              <div className="rounded-xl border border-[var(--gx-accent)]/45 bg-[var(--gx-accent-soft)] p-4 flex flex-col gap-2">
                <div className="flex items-center justify-between text-xs font-semibold text-white">
                  <span>{activeFormatJob.stage}</span>
                  <span className="font-mono tabular-nums">
                    {activeFormatJob.percent.toFixed(0)}%
                  </span>
                </div>
                <div className="h-2.5 w-full overflow-hidden rounded-full bg-black/45">
                  <div
                    className="h-full bg-gradient-to-r from-[var(--gx-accent)] to-emerald-400 transition-all duration-200"
                    style={{ width: `${activeFormatJob.percent}%` }}
                  />
                </div>
                <div className="flex justify-end">
                  <button
                    type="button"
                    onClick={() => onCancelJob(activeFormatJob.id)}
                    className="rounded-lg border border-rose-400/45 bg-rose-500/15 px-3 py-1.5 text-xs font-semibold text-rose-200"
                  >
                    Cancel
                  </button>
                </div>
              </div>
            ) : (
              <div className="flex flex-wrap items-center justify-between gap-4 border-t border-white/10 pt-4">
                <label className="flex items-center gap-2.5 text-xs text-slate-300 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={confirmApply}
                    onChange={(e) => setConfirmApply(e.target.checked)}
                    className="h-4 w-4 accent-[var(--gx-accent)]"
                  />
                  <span>
                    I reviewed this plan ({formatMode === 'copy' ? 'originals stay untouched as backup' : 'files will be moved in place'}).
                  </span>
                </label>

                <button
                  type="button"
                  disabled={!confirmApply || formatApplied || !formatSpaceGuard.ok}
                  onClick={() => onApplyFormatVault(formatMode, destPath)}
                  className={`inline-flex items-center gap-2 rounded-xl px-5 py-2.5 text-xs font-semibold transition-all whitespace-nowrap ${
                    formatApplied
                      ? 'border border-emerald-400/40 bg-emerald-500/15 text-emerald-200 cursor-default'
                      : confirmApply && formatSpaceGuard.ok
                      ? 'bg-[var(--gx-accent)] text-slate-950 hover:opacity-90'
                      : 'cursor-not-allowed border border-white/10 bg-white/5 text-slate-500'
                  }`}
                >
                  <Play className="h-3.5 w-3.5" />
                  <span>{formatApplied ? 'Vault Organized' : formatMode === 'copy' ? 'Copy & Organize Vault' : 'Move & Organize Vault'}</span>
                </button>
              </div>
            )
          )}
        </div>
      )}

      {/* SECTION 3: DUPLICATES + SAFETY TRASH */}
      {subTab === 'dedup' && (
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-5">
          {/* Exact Duplicates & Format Variants */}
          <div className="lg:col-span-7 flex flex-col gap-5">
            {/* Exact Duplicates */}
            <div className="rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-3.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <h2 className="font-display text-base font-bold text-white">Exact Duplicates</h2>
                  <p className="text-xs text-slate-400">
                    Identical copies found in your vault. Removed copies go to Safety Trash—never permanently deleted automatically.
                  </p>
                </div>
                <span className="font-mono text-xs font-semibold text-amber-300 tabular-nums">
                  {formatBytes(reclaimableBytes)} can be freed
                </span>
              </div>

              {exactDups.length === 0 ? (
                <div className="rounded-xl border border-emerald-400/25 bg-emerald-500/[0.06] p-4 text-xs text-emerald-200">
                  No duplicate files found.
                </div>
              ) : (
                exactDups.map((d) => (
                  <div key={d.id} className="rounded-xl border border-white/10 bg-white/[0.025] p-3.5 flex flex-col gap-2">
                    <div className="flex items-center justify-between gap-2">
                      <strong className="text-sm text-white">{d.gameTitle}</strong>
                      <span className="font-mono text-xs text-amber-300 tabular-nums">{formatBytes(d.reclaimableBytes)}</span>
                    </div>
                    <div className="font-mono text-[11px] text-slate-400 flex flex-col gap-1">
                      <div>Keep: <span className="text-emerald-300">{d.canonicalPath}</span></div>
                      <div>Extra Copy: <span className="text-rose-300">{d.otherPath}</span></div>
                    </div>
                    <div className="flex justify-end pt-1">
                      <button
                        type="button"
                        onClick={() => onQuarantineDuplicate(d.id)}
                        className="rounded-xl border border-amber-400/45 bg-amber-500/15 px-3.5 py-2 text-xs font-semibold text-amber-100 hover:bg-amber-500/25"
                      >
                        Move Copy to Trash
                      </button>
                    </div>
                  </div>
                ))
              )}
            </div>

            {/* Different Formats (Not Duplicates) */}
            <div className="rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-3.5">
              <div>
                <h2 className="font-display text-base font-bold text-white">Different Formats (Kept Safe)</h2>
                <p className="text-xs text-slate-400">
                  Same game stored in two formats (like .rvz + .iso). Never treated as duplicates.
                </p>
              </div>

              {variantDups.length === 0 ? (
                <div className="rounded-xl border border-white/10 bg-black/25 p-4 text-xs text-slate-400">
                  No multi-format pairs found.
                </div>
              ) : (
                variantDups.map((v) => (
                  <div key={v.id} className="rounded-xl border border-sky-400/25 bg-sky-500/[0.05] p-3.5 flex flex-col gap-2">
                    <div className="flex items-center justify-between gap-2">
                      <strong className="text-sm text-white">{v.gameTitle}</strong>
                      <span className="text-xs font-semibold text-sky-300">
                        {v.ignored ? 'Marked Intentional' : 'RVZ + ISO Pair'}
                      </span>
                    </div>
                    <div className="font-mono text-[11px] text-slate-300 flex flex-col gap-1">
                      <div>Compressed: {v.canonicalPath}</div>
                      <div>Unpacked: {v.otherPath}</div>
                    </div>
                    <div className="flex justify-end pt-1">
                      <button
                        type="button"
                        onClick={() => onIgnoreFormatVariant(v.id)}
                        className="rounded-xl border border-sky-400/40 bg-sky-500/15 px-3.5 py-1.5 text-xs font-semibold text-sky-100 hover:bg-sky-500/25"
                      >
                        {v.ignored ? 'Show Notice Again' : 'Keep Both Quietly'}
                      </button>
                    </div>
                  </div>
                ))
              )}
            </div>
          </div>

          {/* Safety Trash Panel */}
          <div className="lg:col-span-5 rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-3.5 h-fit">
            <div className="flex items-center justify-between">
              <div>
                <h2 className="font-display text-base font-bold text-white">Safety Trash</h2>
                <p className="text-xs text-slate-400">One-tap restore puts any file right back where it came from.</p>
              </div>
              <span className="font-mono text-xs text-slate-300">{quarantine.length} item{quarantine.length === 1 ? '' : 's'}</span>
            </div>

            {quarantine.length === 0 ? (
              <div className="rounded-xl border border-dashed border-white/15 p-6 text-center text-xs text-slate-400">
                Safety Trash is empty.
              </div>
            ) : (
              quarantine.map((q) => (
                <div key={q.id} className="rounded-xl border border-white/10 bg-black/30 p-3.5 flex flex-col gap-2">
                  <div className="font-mono text-xs text-white break-all">{q.originalRelPath}</div>
                  <div className="text-[11px] text-slate-400">{q.reason}</div>
                  <div className="text-[11px] text-slate-500">
                    {formatBytes(q.sizeBytes)} · {q.quarantinedAt}
                  </div>
                  <div className="flex items-center justify-between gap-2 pt-1">
                    <button
                      type="button"
                      onClick={() => onRestoreQuarantine(q.id)}
                      className="inline-flex items-center gap-1.5 rounded-xl bg-[var(--gx-accent)] px-3 py-1.5 text-xs font-semibold text-slate-950 hover:opacity-90"
                    >
                      <RotateCcw className="h-3.5 w-3.5" /> Restore
                    </button>

                    {purgeConfirmId === q.id ? (
                      <div className="flex items-center gap-1.5">
                        <button
                          type="button"
                          onClick={() => {
                            onPurgeQuarantine(q.id);
                            setPurgeConfirmId(null);
                          }}
                          className="rounded-lg bg-rose-500 px-2.5 py-1 text-[11px] font-semibold text-white"
                        >
                          Delete Forever
                        </button>
                        <button
                          type="button"
                          onClick={() => setPurgeConfirmId(null)}
                          className="rounded-lg border border-white/15 px-2 py-1 text-[11px] text-slate-300"
                        >
                          Cancel
                        </button>
                      </div>
                    ) : (
                      <button
                        type="button"
                        onClick={() => setPurgeConfirmId(q.id)}
                        className="inline-flex items-center gap-1 rounded-xl border border-rose-400/35 bg-rose-500/10 px-3 py-1.5 text-xs font-semibold text-rose-200 hover:bg-rose-500/20"
                      >
                        <Trash2 className="h-3.5 w-3.5" /> Delete
                      </button>
                    )}
                  </div>
                </div>
              ))
            )}
          </div>
        </div>
      )}

      {/* SECTION 4: VAULT HEALTH CHECK */}
      {subTab === 'verify' && (
        <div className="rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-5">
          <div className="flex flex-wrap items-center justify-between gap-4">
            <div>
              <h2 className="font-display text-lg font-bold text-white flex items-center gap-2">
                <ShieldCheck className="h-5 w-5 text-[var(--gx-accent)]" />
                Vault Health Check
              </h2>
              <p className="mt-1 text-xs text-slate-400">
                Scans your stored game files for corruption without creating temporary files or deleting damaged items.
              </p>
            </div>

            <div className="flex flex-wrap items-center gap-3">
              <label className="flex items-center gap-2 text-xs text-slate-300 cursor-pointer">
                <input
                  type="checkbox"
                  checked={deepNodCheck}
                  onChange={(e) => setDeepNodCheck(e.target.checked)}
                  className="h-4 w-4 accent-[var(--gx-accent)]"
                />
                <span>Deep disc check</span>
              </label>

              {activeVerifyJob && (activeVerifyJob.status === 'running' || activeVerifyJob.status === 'queued') ? (
                <button
                  type="button"
                  onClick={() => onCancelJob(activeVerifyJob.id)}
                  className="rounded-xl border border-rose-400/45 bg-rose-500/15 px-4 py-2 text-xs font-semibold text-rose-200"
                >
                  Cancel Scan ({activeVerifyJob.percent.toFixed(0)}%)
                </button>
              ) : (
                <button
                  type="button"
                  onClick={() => onStartVerifyVault(deepNodCheck)}
                  className="inline-flex items-center gap-2 rounded-xl bg-[var(--gx-accent)] px-4 py-2.5 text-xs font-semibold text-slate-950 hover:opacity-90"
                >
                  <ShieldCheck className="h-4 w-4" /> Scan Vault
                </button>
              )}
            </div>
          </div>

          {activeVerifyJob && (activeVerifyJob.status === 'running' || activeVerifyJob.status === 'queued') && (
            <div className="rounded-xl border border-[var(--gx-accent)]/40 bg-[var(--gx-accent-soft)] p-4 flex flex-col gap-2">
              <div className="flex items-center justify-between text-xs font-semibold text-white">
                <span>Checking vault files...</span>
                <span className="font-mono tabular-nums">{activeVerifyJob.percent.toFixed(0)}%</span>
              </div>
              <div className="h-2.5 w-full overflow-hidden rounded-full bg-black/45">
                <div
                  className="h-full bg-gradient-to-r from-[var(--gx-accent)] to-emerald-400 transition-all duration-200"
                  style={{ width: `${activeVerifyJob.percent}%` }}
                />
              </div>
            </div>
          )}

          {/* Per-file Health Results (real stored game files only) */}
          {games.filter((g) => g.hasGameFile).length === 0 ? (
            <div className="rounded-xl border border-dashed border-white/15 p-8 text-center text-xs text-slate-400">
              No local game files stored in this vault yet. Add game dumps to your vault to run health checks on them.
            </div>
          ) : (
            <div className="divide-y divide-white/[0.07] rounded-xl border border-white/10 bg-black/25">
              {games
                .filter((g) => g.hasGameFile)
                .map((g) => {
                  const corrupted = g.verifyStatus === 'Corrupted';
                  return (
                    <div key={g.id} className="p-4 flex flex-col gap-2">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex items-center gap-2.5">
                          {corrupted ? (
                            <ShieldAlert className="h-4 w-4 text-amber-300 shrink-0" />
                          ) : (
                            <CheckCircle2 className="h-4 w-4 text-emerald-300 shrink-0" />
                          )}
                          <div>
                            <div className="text-sm font-semibold text-white">{g.title}</div>
                            <div className="text-[11px] text-slate-500">
                              {formatBytes(g.sizeBytes)} · {g.lastVerifiedAt}
                            </div>
                          </div>
                        </div>

                        <div className="flex items-center gap-2">
                          {corrupted ? (
                            <>
                              <span className="inline-flex items-center gap-1 rounded-lg border border-amber-400/45 bg-amber-500/15 px-2.5 py-1 text-xs font-semibold text-amber-200">
                                <AlertTriangle className="h-3.5 w-3.5" /> File Damaged
                              </span>
                              <button
                                type="button"
                                onClick={() => onRepullCorruptedGame(g)}
                                className="rounded-lg bg-amber-400 px-3 py-1.5 text-xs font-semibold text-slate-950 hover:bg-amber-300"
                              >
                                Download Clean Copy
                              </button>
                            </>
                          ) : (
                            <span className="inline-flex items-center gap-1 rounded-lg border border-emerald-400/35 bg-emerald-500/15 px-2.5 py-1 text-xs font-semibold text-emerald-200">
                              Verified
                            </span>
                          )}
                        </div>
                      </div>
                    </div>
                  );
                })}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
