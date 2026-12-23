import { useEffect, useState } from 'react';
import {
  ArrowLeft,
  Cloud,
  Download,
  FileArchive,
  Folder,
  Package,
  RefreshCw,
  Terminal,
  Trash2,
} from 'lucide-react';
import type { DriveBrowseEntry, GameEntry, TargetOS, ViewportMode } from '../types';
import {
  deleteManagedFile,
  downloadDriveFileApi,
  fetchDriveBrowse,
  fetchFilesList,
  type ManagedFileEntry,
} from '../utils/gxApi';
import { formatBytes } from '../utils/vaultEngine';

interface FilesAndTerminalViewProps {
  viewport: ViewportMode;
  games: GameEntry[];
  targetOs: TargetOS;
  activeVaultPath: string;
  activeTerminalNode: string;
  driveConnected: boolean;
  onChangeTerminalNode: (node: string) => void;
  onInstallApk: (absPath: string, sizeBytes: number) => void;
  onOpenSettings: () => void;
  onOpenActivity: () => void;
  onTriggerVerify: () => Promise<string | void>;
  onToast: (msg: string) => void;
}

export function FilesAndTerminalView({
  games,
  targetOs,
  activeVaultPath,
  activeTerminalNode,
  driveConnected,
  onInstallApk,
  onOpenSettings,
  onOpenActivity,
  onTriggerVerify,
  onToast,
}: FilesAndTerminalViewProps) {
  const [subMode, setSubMode] = useState<'files' | 'drive' | 'terminal'>('files');
  const [currentPath, setCurrentPath] = useState<string>(activeVaultPath);
  const [entries, setEntries] = useState<ManagedFileEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [confirmDeletePath, setConfirmDeletePath] = useState<string | null>(null);

  // Live Google Drive Archive Browser state
  const [driveStack, setDriveStack] = useState<{ id?: string; label: string }[]>([]);
  const [currentDriveFolderId, setCurrentDriveFolderId] = useState<string | undefined>(undefined);
  const [driveLabel, setDriveLabel] = useState('Google Drive Archive');
  const [driveEntries, setDriveEntries] = useState<DriveBrowseEntry[]>([]);
  const [driveLoading, setDriveLoading] = useState(false);
  const [driveError, setDriveError] = useState<string | null>(null);

  const [termInput, setTermInput] = useState('');
  const [termLines, setTermLines] = useState<string[]>([
    `gx v0.9.6 connected to ${activeTerminalNode}`,
    'Type "help", "status", "verify", or "clear".',
  ]);

  async function loadDir(targetPath?: string) {
    setLoading(true);
    const res = await fetchFilesList(targetPath);
    setLoading(false);
    if (res) {
      setCurrentPath(res.path);
      const sorted = [...res.entries].sort((a, b) => {
        if (a.is_dir !== b.is_dir) return a.is_dir ? -1 : 1;
        return a.name.localeCompare(b.name);
      });
      setEntries(sorted);
    } else {
      setEntries([]);
    }
  }

  async function loadDriveFolder(folderId?: string, label?: string, pushParent?: { id?: string; label: string }) {
    setDriveLoading(true);
    setDriveError(null);
    const res = await fetchDriveBrowse(folderId);
    setDriveLoading(false);
    if (!res) {
      setDriveError('Local daemon did not respond.');
      setDriveEntries([]);
      return;
    }
    if (!res.ok) {
      setDriveError(res.error || 'Connect Google Drive in Settings first.');
      setDriveEntries([]);
      return;
    }
    if (pushParent) {
      setDriveStack((prev) => [...prev, pushParent]);
    }
    setCurrentDriveFolderId(folderId);
    setDriveLabel(label || res.root_label || 'Google Drive');
    const sorted = [...(res.entries || [])].sort((a, b) => {
      if (a.is_dir !== b.is_dir) return a.is_dir ? -1 : 1;
      return a.name.localeCompare(b.name);
    });
    setDriveEntries(sorted);
  }

  useEffect(() => {
    void loadDir(activeVaultPath || undefined);
  }, [activeVaultPath]);

  useEffect(() => {
    if (subMode === 'drive') {
      setDriveStack([]);
      setCurrentDriveFolderId(undefined);
      void loadDriveFolder(undefined);
    }
  }, [subMode, driveConnected]);

  const canGoUp = Boolean(
    currentPath &&
      activeVaultPath &&
      currentPath.replace(/\/+$/, '') !== activeVaultPath.replace(/\/+$/, '') &&
      currentPath.includes('/')
  );

  function goParentDir() {
    const clean = currentPath.replace(/\/+$/, '');
    const idx = clean.lastIndexOf('/');
    if (idx > 0) {
      void loadDir(clean.slice(0, idx));
    } else {
      void loadDir(activeVaultPath);
    }
  }

  function goParentDrive() {
    if (driveStack.length === 0) return;
    const prev = driveStack[driveStack.length - 1];
    setDriveStack((s) => s.slice(0, -1));
    void loadDriveFolder(prev.id, prev.label);
  }

  async function handleDelete(entry: ManagedFileEntry) {
    const res = await deleteManagedFile(entry.path);
    setConfirmDeletePath(null);
    if (res?.ok) {
      onToast(`Deleted ${entry.name}`);
      await loadDir(currentPath);
    } else {
      onToast(res?.error || 'Could not delete item');
    }
  }

  async function handleDownloadFromDrive(entry: DriveBrowseEntry) {
    const res = await downloadDriveFileApi({
      file_id: entry.id,
      filename: entry.name,
      size_bytes: entry.size_bytes,
      os: targetOs,
      auto_extract: entry.name.toLowerCase().endsWith('.7z'),
    });
    if (res?.ok) {
      onToast(`Downloading ${entry.name} (${formatBytes(entry.size_bytes)})...`);
      onOpenActivity();
    } else {
      onToast(res?.error || `Could not start download for ${entry.name}`);
    }
  }

  function runCommand(raw: string) {
    const cmd = raw.trim();
    if (!cmd) return;
    const next = [...termLines, `$ ${cmd}`];
    if (cmd === 'help') {
      next.push('Commands: status | verify | clear');
    } else if (cmd === 'clear') {
      setTermLines([`Cleared (${activeTerminalNode}).`]);
      setTermInput('');
      return;
    } else if (cmd === 'status' || cmd.startsWith('gx status')) {
      next.push(`Device: ${activeTerminalNode} · Vault: ${activeVaultPath}`);
      next.push(`Library entries: ${games.length} (${games.filter((g) => g.hasGameFile).length} with local game files)`);
    } else if (cmd === 'verify' || cmd.startsWith('gx vault verify')) {
      next.push('Started vault health check...');
      setTermLines(next);
      setTermInput('');
      void onTriggerVerify().then((summary) => {
        setTermLines((prev) => [
          ...prev,
          summary || '✓ Vault health check complete.',
        ]);
      });
      return;
    } else {
      next.push(`Unknown command "${cmd}". Type "help" for available commands.`);
    }
    setTermLines(next);
    setTermInput('');
  }

  return (
    <div className="flex flex-col gap-5">
      {/* Sub-mode Toggle */}
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-white/10 bg-[#0c121e]/80 p-3 backdrop-blur-xl">
        <div className="flex items-center gap-1" role="tablist">
          <button
            type="button"
            role="tab"
            aria-selected={subMode === 'files'}
            onClick={() => setSubMode('files')}
            className={`rounded-xl px-4 py-2 text-xs font-semibold transition-colors ${
              subMode === 'files'
                ? 'bg-[var(--gx-accent-soft)] text-[var(--gx-accent)] border border-[var(--gx-accent)]/45'
                : 'text-slate-400 hover:text-white border border-transparent'
            }`}
          >
            Vault Files
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={subMode === 'drive'}
            onClick={() => setSubMode('drive')}
            className={`inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold transition-colors ${
              subMode === 'drive'
                ? 'bg-[var(--gx-accent-soft)] text-[var(--gx-accent)] border border-[var(--gx-accent)]/45'
                : 'text-slate-400 hover:text-white border border-transparent'
            }`}
          >
            <Cloud className="h-3.5 w-3.5" />
            <span>Google Drive</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={subMode === 'terminal'}
            onClick={() => setSubMode('terminal')}
            className={`rounded-xl px-4 py-2 text-xs font-semibold transition-colors ${
              subMode === 'terminal'
                ? 'bg-[var(--gx-accent-soft)] text-[var(--gx-accent)] border border-[var(--gx-accent)]/45'
                : 'text-slate-400 hover:text-white border border-transparent'
            }`}
          >
            Console
          </button>
        </div>

        <code className="text-[11px] text-slate-400 px-2 truncate max-w-full">
          {subMode === 'drive' ? driveLabel : currentPath || activeVaultPath}
        </code>
      </div>

      {/* LIVE LOCAL FILE BROWSER (100% real /api/files) */}
      {subMode === 'files' && (
        <div className="rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-xs min-w-0">
              {canGoUp && (
                <button
                  type="button"
                  onClick={goParentDir}
                  className="inline-flex items-center gap-1 rounded-lg border border-white/15 bg-white/5 px-2.5 py-1.5 font-semibold text-slate-200 hover:border-[var(--gx-accent)] shrink-0"
                >
                  <ArrowLeft className="h-3.5 w-3.5" /> Back
                </button>
              )}
              <span className="font-mono text-slate-300 truncate">{currentPath || activeVaultPath}</span>
            </div>
            <button
              type="button"
              onClick={() => void loadDir(currentPath || activeVaultPath)}
              className="inline-flex items-center gap-1.5 rounded-lg border border-white/15 bg-white/5 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:border-[var(--gx-accent)]"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} /> Refresh
            </button>
          </div>

          {entries.length === 0 ? (
            <div className="rounded-xl border border-dashed border-white/15 p-8 text-center text-xs text-slate-400">
              {loading ? 'Loading folder...' : 'This folder is empty.'}
            </div>
          ) : (
            <div className="divide-y divide-white/[0.06] rounded-xl border border-white/10 bg-black/25">
              {entries.map((entry) => {
                const isApk = !entry.is_dir && entry.name.toLowerCase().endsWith('.apk');
                return (
                  <div
                    key={entry.path}
                    className="flex flex-wrap items-center justify-between gap-3 px-4 py-3 hover:bg-white/[0.03] transition-colors"
                  >
                    <div className="flex items-center gap-3 min-w-0 flex-1">
                      {entry.is_dir ? (
                        <Folder className="h-4 w-4 text-[var(--gx-accent)] shrink-0" />
                      ) : isApk ? (
                        <Package className="h-4 w-4 text-emerald-300 shrink-0" />
                      ) : (
                        <FileArchive className="h-4 w-4 text-slate-400 shrink-0" />
                      )}
                      <div className="min-w-0">
                        {entry.is_dir ? (
                          <button
                            type="button"
                            onClick={() => void loadDir(entry.path)}
                            className="font-mono text-xs font-semibold text-white hover:text-[var(--gx-accent)] text-left"
                          >
                            {entry.name}/
                          </button>
                        ) : (
                          <div className="font-mono text-xs font-medium text-slate-200 truncate">{entry.name}</div>
                        )}
                      </div>
                    </div>

                    <div className="flex items-center gap-2 shrink-0">
                      <span className="font-mono text-[11px] text-slate-400 tabular-nums">
                        {formatBytes(entry.size_bytes)}
                      </span>
                      {isApk && (
                        <button
                          type="button"
                          onClick={() => onInstallApk(entry.path, entry.size_bytes)}
                          className="rounded-lg bg-emerald-500/20 border border-emerald-400/40 px-2.5 py-1 text-[11px] font-semibold text-emerald-200 hover:bg-emerald-500/30"
                        >
                          Install APK
                        </button>
                      )}
                      {entry.can_delete &&
                        (confirmDeletePath === entry.path ? (
                          <div className="flex items-center gap-1">
                            <button
                              type="button"
                              onClick={() => void handleDelete(entry)}
                              className="rounded-lg bg-rose-500 px-2 py-1 text-[11px] font-semibold text-white"
                            >
                              Confirm
                            </button>
                            <button
                              type="button"
                              onClick={() => setConfirmDeletePath(null)}
                              className="rounded-lg border border-white/15 px-2 py-1 text-[11px] text-slate-300"
                            >
                              Cancel
                            </button>
                          </div>
                        ) : (
                          <button
                            type="button"
                            onClick={() => setConfirmDeletePath(entry.path)}
                            aria-label={`Delete ${entry.name}`}
                            className="inline-flex h-7 w-7 items-center justify-center rounded-lg border border-rose-400/30 bg-rose-500/10 text-rose-200 hover:bg-rose-500/20"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        ))}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}

      {/* LIVE GOOGLE DRIVE ARCHIVE BROWSER (100% real /api/gdrive/browse + /api/gdrive/download) */}
      {subMode === 'drive' && (
        <div className="rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-xs min-w-0">
              {driveStack.length > 0 && (
                <button
                  type="button"
                  onClick={goParentDrive}
                  className="inline-flex items-center gap-1 rounded-lg border border-white/15 bg-white/5 px-2.5 py-1.5 font-semibold text-slate-200 hover:border-[var(--gx-accent)] shrink-0"
                >
                  <ArrowLeft className="h-3.5 w-3.5" /> Back
                </button>
              )}
              <span className="font-mono text-slate-300 truncate">{driveLabel}</span>
            </div>
            <button
              type="button"
              onClick={() => void loadDriveFolder(currentDriveFolderId, driveLabel)}
              className="inline-flex items-center gap-1.5 rounded-lg border border-white/15 bg-white/5 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:border-[var(--gx-accent)]"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${driveLoading ? 'animate-spin' : ''}`} /> Refresh
            </button>
          </div>

          {driveError ? (
            <div className="rounded-xl border border-amber-400/30 bg-amber-500/[0.07] p-6 text-center flex flex-col items-center gap-3">
              <p className="text-xs text-amber-100">{driveError}</p>
              <button
                type="button"
                onClick={onOpenSettings}
                className="rounded-xl bg-[var(--gx-accent)] px-4 py-2 text-xs font-semibold text-slate-950"
              >
                Open Google Drive &amp; rclone Settings
              </button>
            </div>
          ) : driveEntries.length === 0 ? (
            <div className="rounded-xl border border-dashed border-white/15 p-8 text-center text-xs text-slate-400">
              {driveLoading ? 'Loading Google Drive folder...' : 'This Drive folder is empty.'}
            </div>
          ) : (
            <div className="divide-y divide-white/[0.06] rounded-xl border border-white/10 bg-black/25">
              {driveEntries.map((entry) => (
                <div
                  key={entry.id}
                  className="flex flex-wrap items-center justify-between gap-3 px-4 py-3 hover:bg-white/[0.03] transition-colors"
                >
                  <div className="flex items-center gap-3 min-w-0 flex-1">
                    {entry.is_dir ? (
                      <Folder className="h-4 w-4 text-[var(--gx-accent)] shrink-0" />
                    ) : (
                      <FileArchive className="h-4 w-4 text-sky-300 shrink-0" />
                    )}
                    <div className="min-w-0">
                      {entry.is_dir ? (
                        <button
                          type="button"
                          onClick={() =>
                            void loadDriveFolder(entry.id, `${driveLabel}/${entry.name}`, {
                              id: currentDriveFolderId,
                              label: driveLabel,
                            })
                          }
                          className="font-mono text-xs font-semibold text-white hover:text-[var(--gx-accent)] text-left"
                        >
                          {entry.name}/
                        </button>
                      ) : (
                        <div className="font-mono text-xs font-medium text-slate-200 truncate">{entry.name}</div>
                      )}
                    </div>
                  </div>

                  <div className="flex items-center gap-2 shrink-0">
                    {!entry.is_dir && (
                      <>
                        <span className="font-mono text-[11px] text-slate-400 tabular-nums">
                          {formatBytes(entry.size_bytes)}
                        </span>
                        <button
                          type="button"
                          onClick={() => void handleDownloadFromDrive(entry)}
                          className="inline-flex items-center gap-1 rounded-lg bg-[var(--gx-accent)] px-3 py-1 text-[11px] font-semibold text-slate-950 hover:opacity-90"
                        >
                          <Download className="h-3 w-3" /> Download
                        </button>
                      </>
                    )}
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {/* SIMPLE COMMAND CONSOLE */}
      {subMode === 'terminal' && (
        <div className="rounded-2xl border border-white/10 bg-[#05080f] p-4 flex flex-col gap-3">
          <div className="h-64 overflow-y-auto rounded-xl border border-white/[0.07] bg-black/55 p-4 font-mono text-xs text-slate-200 flex flex-col gap-1.5">
            <div className="mb-1 text-[10.5px] text-slate-500">
              Basic command console — full Termux-style PTY terminal (xterm.js) is planned for a future update.
            </div>
            {termLines.map((ln, i) => (
              <div key={i} className={ln.startsWith('$') ? 'text-[var(--gx-accent2)]' : 'text-slate-300'}>
                {ln}
              </div>
            ))}
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            {['status', 'verify', 'clear'].map((quick) => (
              <button
                key={quick}
                type="button"
                onClick={() => runCommand(quick)}
                className="rounded-lg border border-white/12 bg-white/[0.04] px-2.5 py-1 font-mono text-[11px] text-slate-300 hover:border-[var(--gx-accent)] hover:text-white"
              >
                {quick}
              </button>
            ))}
          </div>

          <form
            onSubmit={(e) => {
              e.preventDefault();
              runCommand(termInput);
            }}
            className="flex gap-2"
          >
            <div className="relative flex-1">
              <Terminal className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-500" />
              <input
                type="text"
                value={termInput}
                onChange={(e) => setTermInput(e.target.value)}
                placeholder="Type a command..."
                aria-label="Console command input"
                className="w-full rounded-xl border border-white/12 bg-[#0a101c] pl-9 pr-3 py-2.5 font-mono text-xs text-white outline-none focus:border-[var(--gx-accent)]"
              />
            </div>
            <button
              type="submit"
              className="rounded-xl bg-[var(--gx-accent)] px-4 py-2.5 text-xs font-semibold text-slate-950"
            >
              Run
            </button>
          </form>
        </div>
      )}
    </div>
  );
}
