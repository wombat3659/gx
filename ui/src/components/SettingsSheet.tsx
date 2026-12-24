import { useEffect, useRef, useState } from 'react';
import {
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Cloud,
  ExternalLink,
  FileText,
  Globe,
  KeyRound,
  Palette,
  RefreshCw,
  Shuffle,
  Trash2,
  Upload,
  X,
} from 'lucide-react';
import type { DetectedRcloneConfig, GDriveLayoutInfo, GDriveStatus, GxTheme } from '../types';
import { GX_THEMES } from '../data/themes';

interface SettingsSheetProps {
  open: boolean;
  activeTheme: GxTheme;
  onSelectTheme: (theme: GxTheme) => void;
  onShuffleTheme: () => void;
  virtualLanEnabled: boolean;
  onToggleVirtualLan: () => void;
  vaultUnlocked: boolean;
  onUnlockVault: (passphrase: string) => Promise<{ ok: boolean; message: string }>;
  onReindexVault: () => Promise<{ ok: boolean; message: string }>;
  onLockVault: () => void;
  gdriveStatus: GDriveStatus | null;
  gdriveLayout: GDriveLayoutInfo | null;
  rcloneCandidates: DetectedRcloneConfig[];
  onRefreshRcloneDetect: () => Promise<void>;
  onImportRclone: (payload: {
    rclone_conf?: string;
    path?: string;
    remote_name?: string;
    client_id?: string;
    client_secret?: string;
    root_folder_id?: string;
  }) => Promise<{ ok: boolean; message: string }>;
  onSaveGDriveOAuth: (clientId: string, clientSecret: string, rootFolderId: string) => Promise<void>;
  onStartGDriveOAuth: (draft?: { clientId: string; clientSecret: string; rootFolderId: string }) => Promise<void>;
  onClearGDriveOAuth: () => Promise<void>;
  onMigrateGDriveLayout: () => Promise<void>;
  onCleanStaging: () => void;
  onCheckPorts: () => void;
  onClose: () => void;
}

export function SettingsSheet({
  open,
  activeTheme,
  onSelectTheme,
  onShuffleTheme,
  virtualLanEnabled,
  onToggleVirtualLan,
  vaultUnlocked,
  onUnlockVault,
  onReindexVault,
  onLockVault,
  gdriveStatus,
  gdriveLayout,
  rcloneCandidates,
  onRefreshRcloneDetect,
  onImportRclone,
  onSaveGDriveOAuth,
  onStartGDriveOAuth,
  onClearGDriveOAuth,
  onMigrateGDriveLayout,
  onCleanStaging,
  onCheckPorts,
  onClose,
}: SettingsSheetProps) {
  const [passphrase, setPassphrase] = useState('');
  const [unlocking, setUnlocking] = useState(false);
  const [reindexing, setReindexing] = useState(false);
  const [unlockFeedback, setUnlockFeedback] = useState<{ ok: boolean; message: string } | null>(null);
  const [clientId, setClientId] = useState('');
  const [clientSecret, setClientSecret] = useState('');
  const [rootFolderId, setRootFolderId] = useState('');
  const [rcloneText, setRcloneText] = useState('');
  const [rcloneRemoteName, setRcloneRemoteName] = useState('');
  const [rcloneStatusMsg, setRcloneStatusMsg] = useState<string | null>(null);
  const [importingRclone, setImportingRclone] = useState(false);
  const [savingDrive, setSavingDrive] = useState(false);
  const [migratingDrive, setMigratingDrive] = useState(false);
  const [showAdvancedDrive, setShowAdvancedDrive] = useState(false);
  const rcloneFileRef = useRef<HTMLInputElement | null>(null);

  // Hydrate saved OAuth values whenever Settings opens or status refreshes so saved config NEVER looks lost
  useEffect(() => {
    if (!open) return;
    if (gdriveStatus?.client_id && !clientId) {
      setClientId(gdriveStatus.client_id);
    }
    if (gdriveStatus?.root_folder_id && !rootFolderId) {
      setRootFolderId(gdriveStatus.root_folder_id);
    }
    if (gdriveStatus?.remote_name && !rcloneRemoteName) {
      setRcloneRemoteName(gdriveStatus.remote_name);
    }
    void onRefreshRcloneDetect();
  }, [open, gdriveStatus?.client_id, gdriveStatus?.root_folder_id, gdriveStatus?.remote_name]);

  if (!open) return null;

  const driveSignedIn = Boolean(gdriveStatus?.signed_in || gdriveStatus?.authorized);
  const needsClientIdInput = !driveSignedIn && !gdriveStatus?.has_embedded_android_client && !gdriveStatus?.client_id;

  async function handleImportRcloneText() {
    if (!rcloneText.trim()) return;
    setImportingRclone(true);
    setRcloneStatusMsg(null);
    const res = await onImportRclone({
      rclone_conf: rcloneText.trim(),
      remote_name: rcloneRemoteName.trim() || undefined,
      client_id: clientId.trim() || undefined,
      client_secret: clientSecret.trim() || undefined,
      root_folder_id: rootFolderId.trim() || undefined,
    });
    setImportingRclone(false);
    setRcloneStatusMsg(res.message);
    if (res.ok) {
      setRcloneText('');
    }
  }

  async function handlePickRcloneFile(file: File | null) {
    if (!file) return;
    setImportingRclone(true);
    setRcloneStatusMsg(null);
    try {
      const text = await file.text();
      const res = await onImportRclone({
        rclone_conf: text,
        remote_name: rcloneRemoteName.trim() || undefined,
        client_id: clientId.trim() || undefined,
        client_secret: clientSecret.trim() || undefined,
        root_folder_id: rootFolderId.trim() || undefined,
      });
      setRcloneStatusMsg(res.message);
    } catch {
      setRcloneStatusMsg('Could not read the selected rclone.conf file.');
    }
    setImportingRclone(false);
  }

  async function handleImportDetectedPath(path: string, remote: string) {
    setImportingRclone(true);
    setRcloneStatusMsg(null);
    const res = await onImportRclone({
      path,
      remote_name: remote,
    });
    setImportingRclone(false);
    setRcloneStatusMsg(res.message);
  }

  async function handleUnlockSubmit() {
    const pw = passphrase.trim();
    if (!pw || unlocking) return;
    setUnlocking(true);
    setUnlockFeedback(null);
    const res = await onUnlockVault(pw);
    setUnlocking(false);
    setUnlockFeedback(res);
    if (res.ok) {
      setPassphrase('');
    }
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-end justify-center bg-black/65 backdrop-blur-sm"
      role="dialog"
      aria-modal="true"
      aria-label="Settings"
      onClick={onClose}
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="gx-sheet-enter flex max-h-[88vh] w-full max-w-3xl flex-col overflow-hidden rounded-t-3xl border-t border-x border-[var(--gx-accent)]/40 bg-[#080d17] shadow-2xl"
      >
        <div className="flex flex-col items-center pt-3 pb-2">
          <div className="h-1.5 w-12 rounded-full bg-white/15" />
        </div>

        <div className="flex items-center justify-between border-b border-white/10 px-6 pb-3.5">
          <div>
            <h2 className="font-display text-lg font-bold text-white">Settings</h2>
            <p className="text-xs text-slate-400">
              gx v0.9.8 · Runs directly on this device
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close settings"
            className="inline-flex h-9 w-9 items-center justify-center rounded-xl border border-white/12 text-slate-300 hover:bg-white/10 hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-6 flex flex-col gap-5">
          {/* 1. One-Tap Google Drive Sign-In (Android PKCE / Chrome Custom Tabs + Auto Folder Discovery) */}
          <div className="rounded-2xl border border-white/10 bg-white/[0.025] p-4 flex flex-col gap-3.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="text-sm font-semibold text-white flex items-center gap-2">
                <Cloud className="h-4 w-4 text-[var(--gx-accent)]" />
                Google Drive Sync
              </div>
              <span
                className={`text-xs font-semibold ${
                  driveSignedIn && gdriveStatus?.has_write_scope
                    ? 'text-emerald-300'
                    : gdriveStatus?.configured
                    ? 'text-sky-300'
                    : 'text-slate-400'
                }`}
              >
                {driveSignedIn
                  ? `Connected${gdriveStatus?.remote_name ? ` (${gdriveStatus.remote_name})` : ''}`
                  : gdriveStatus?.configured
                  ? 'Ready to Sign In'
                  : 'Local Vault Mode'}
              </span>
            </div>

            <p className="text-xs text-slate-400">
              Automatically finds <code>gx/archive/</code> (or <code>Archive_01/</code>) on your Google Drive — no Folder ID or Client Secret needed. Your <code>gx/development/</code> folder is always ignored.
            </p>

            {driveSignedIn && gdriveLayout && (
              <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-emerald-400/25 bg-emerald-500/[0.07] px-3 py-2 text-xs">
                <span className="text-slate-200">
                  Active Drive Folder:{' '}
                  <code className="text-[var(--gx-accent2)]">
                    {gdriveLayout.active_root_path || 'Discovered automatically'}
                  </code>
                  {gdriveLayout.is_legacy_fallback && (
                    <span className="ml-1.5 text-amber-300">(Archive_01 fallback)</span>
                  )}
                </span>
                {(gdriveLayout.is_legacy_fallback || gdriveLayout.needs_init) && (
                  <button
                    type="button"
                    disabled={migratingDrive}
                    onClick={async () => {
                      setMigratingDrive(true);
                      await onMigrateGDriveLayout();
                      setMigratingDrive(false);
                    }}
                    className="rounded-lg bg-[var(--gx-accent)] px-3 py-1 text-[11px] font-semibold text-slate-950 disabled:opacity-50"
                  >
                    {migratingDrive ? 'Creating...' : 'Create gx/archive/ Layout'}
                  </button>
                )}
              </div>
            )}

            {/* Primary 1-Tap Sign-In Row */}
            <div className="flex flex-col gap-2.5">
              {needsClientIdInput && (
                <div className="flex flex-col gap-1.5">
                  <input
                    type="text"
                    value={clientId}
                    onChange={(e) => setClientId(e.target.value)}
                    placeholder="Android OAuth Client ID (no secret needed)"
                    aria-label="Android OAuth Client ID"
                    className="w-full rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 text-xs text-white outline-none focus:border-[var(--gx-accent)]"
                  />
                  {gdriveStatus?.release_sha1 && (
                    <div className="text-[11px] text-slate-400">
                      Release SHA-1: <code className="text-slate-200 select-all">{gdriveStatus.release_sha1}</code>
                    </div>
                  )}
                </div>
              )}

              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={() =>
                    void onStartGDriveOAuth({
                      clientId: clientId.trim() || gdriveStatus?.client_id || '',
                      clientSecret: clientSecret.trim(),
                      rootFolderId: rootFolderId.trim(),
                    })
                  }
                  className="inline-flex items-center gap-1.5 rounded-xl bg-[var(--gx-accent)] px-4 py-2 text-xs font-semibold text-slate-950 hover:opacity-90"
                >
                  <ExternalLink className="h-3.5 w-3.5" />
                  {driveSignedIn ? 'Reconnect Google Drive' : 'Sign in with Google Drive'}
                </button>
                {driveSignedIn && (
                  <button
                    type="button"
                    onClick={() => void onClearGDriveOAuth()}
                    className="rounded-xl border border-rose-400/40 bg-rose-500/15 px-3 py-2 text-xs font-semibold text-rose-200"
                  >
                    Disconnect
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => setShowAdvancedDrive((v) => !v)}
                  className="ml-auto inline-flex items-center gap-1 rounded-xl border border-white/12 bg-white/5 px-3 py-2 text-[11px] font-semibold text-slate-300 hover:text-white"
                >
                  <span>Advanced / rclone.conf</span>
                  {showAdvancedDrive ? <ChevronDown className="h-3.5 w-3.5" /> : <ChevronRight className="h-3.5 w-3.5" />}
                </button>
              </div>
            </div>

            {/* Auto-detected rclone.conf quick banner (even when Advanced is collapsed!) */}
            {!driveSignedIn && rcloneCandidates.length > 0 && !showAdvancedDrive && (
              <div className="flex flex-col gap-1.5">
                {rcloneCandidates.map((cand) => (
                  <div
                    key={cand.path}
                    className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-emerald-400/30 bg-emerald-500/10 px-2.5 py-1.5 text-[11px]"
                  >
                    <span className="font-mono text-emerald-200 truncate">
                      Detected {cand.path}
                    </span>
                    <div className="flex items-center gap-1.5">
                      {cand.remotes.map((rem) => (
                        <button
                          key={rem}
                          type="button"
                          disabled={importingRclone}
                          onClick={() => void handleImportDetectedPath(cand.path, rem)}
                          className="rounded-md bg-emerald-400 px-2.5 py-1 font-semibold text-slate-950 hover:bg-emerald-300 disabled:opacity-50"
                        >
                          Use [{rem}]
                        </button>
                      ))}
                    </div>
                  </div>
                ))}
              </div>
            )}

            {/* Collapsible Advanced / Manual OAuth / rclone.conf Import */}
            {showAdvancedDrive && (
              <div className="flex flex-col gap-3.5 border-t border-white/10 pt-3.5">
                {gdriveStatus?.release_sha1 && (
                  <div className="rounded-xl border border-white/10 bg-black/30 px-3 py-2 text-[11px] text-slate-300">
                    Android Release Keystore SHA-1:{' '}
                    <code className="font-mono text-[var(--gx-accent2)] select-all">{gdriveStatus.release_sha1}</code>
                  </div>
                )}

                {/* Import Existing rclone.conf */}
                <div className="rounded-xl border border-[var(--gx-accent)]/30 bg-black/30 p-3.5 flex flex-col gap-2.5">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="text-xs font-semibold text-white flex items-center gap-1.5">
                      <FileText className="h-3.5 w-3.5 text-[var(--gx-accent)]" />
                      Import Existing rclone.conf
                    </span>
                    <div className="flex items-center gap-2">
                      <button
                        type="button"
                        disabled={importingRclone}
                        onClick={() => rcloneFileRef.current?.click()}
                        className="inline-flex items-center gap-1 rounded-lg border border-white/15 bg-white/5 px-2.5 py-1 text-[11px] font-semibold text-slate-200 hover:border-[var(--gx-accent)] disabled:opacity-50"
                      >
                        <Upload className="h-3 w-3" /> Pick rclone.conf
                      </button>
                      <input
                        ref={rcloneFileRef}
                        type="file"
                        accept=".conf,.txt,.json,*/*"
                        className="hidden"
                        onChange={(e) => {
                          void handlePickRcloneFile(e.target.files?.[0] ?? null);
                          e.target.value = '';
                        }}
                      />
                    </div>
                  </div>

                  {rcloneCandidates.length > 0 && (
                    <div className="flex flex-col gap-1.5">
                      {rcloneCandidates.map((cand) => (
                        <div
                          key={cand.path}
                          className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-emerald-400/30 bg-emerald-500/10 px-2.5 py-1.5 text-[11px]"
                        >
                          <span className="font-mono text-emerald-200 truncate">
                            Found {cand.path} ({cand.remotes.join(', ')})
                          </span>
                          <div className="flex items-center gap-1.5">
                            {cand.remotes.map((rem) => (
                              <button
                                key={rem}
                                type="button"
                                disabled={importingRclone}
                                onClick={() => void handleImportDetectedPath(cand.path, rem)}
                                className="rounded-md bg-emerald-400 px-2.5 py-1 font-semibold text-slate-950 hover:bg-emerald-300 disabled:opacity-50"
                              >
                                Use [{rem}]
                              </button>
                            ))}
                          </div>
                        </div>
                      ))}
                    </div>
                  )}

                  <textarea
                    rows={3}
                    value={rcloneText}
                    onChange={(e) => setRcloneText(e.target.value)}
                    placeholder={'Paste your [gdrive] block from rclone.conf OR raw {"access_token":...} token JSON here...'}
                    aria-label="Paste rclone.conf or OAuth token JSON"
                    className="w-full rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 font-mono text-[11px] text-white outline-none focus:border-[var(--gx-accent)]"
                  />
                  <div className="flex flex-wrap items-center gap-2">
                    <input
                      type="text"
                      value={rcloneRemoteName}
                      onChange={(e) => setRcloneRemoteName(e.target.value)}
                      placeholder="Remote name (optional, default: gdrive)"
                      aria-label="rclone remote name"
                      className="flex-1 min-w-[160px] rounded-lg border border-white/12 bg-[#060a12] px-2.5 py-1.5 text-xs text-white outline-none focus:border-[var(--gx-accent)]"
                    />
                    <button
                      type="button"
                      disabled={importingRclone || !rcloneText.trim()}
                      onClick={() => void handleImportRcloneText()}
                      className="rounded-xl bg-[var(--gx-accent)] px-3.5 py-1.5 text-xs font-semibold text-slate-950 hover:opacity-90 disabled:opacity-45"
                    >
                      {importingRclone ? 'Saving...' : 'Save & Connect rclone'}
                    </button>
                  </div>
                  {rcloneStatusMsg && (
                    <div className="rounded-lg border border-white/10 bg-black/40 px-2.5 py-1.5 text-[11px] text-slate-200">
                      {rcloneStatusMsg}
                    </div>
                  )}
                </div>

                {/* Manual OAuth Override */}
                <div className="flex flex-col gap-2">
                  <div className="text-[11px] font-semibold text-slate-300">
                    Manual OAuth Client ID / Desktop Secret / Custom Folder ID:
                  </div>
                  <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                    <input
                      type="text"
                      value={clientId}
                      onChange={(e) => setClientId(e.target.value)}
                      placeholder="Google OAuth Client ID"
                      aria-label="Google OAuth Client ID"
                      className="rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 text-xs text-white outline-none focus:border-[var(--gx-accent)]"
                    />
                    <input
                      type="password"
                      value={clientSecret}
                      onChange={(e) => setClientSecret(e.target.value)}
                      placeholder={gdriveStatus?.has_client_secret ? 'Secret saved (leave blank to keep)' : 'Desktop Secret (not needed for Android)'}
                      aria-label="Google OAuth Client Secret"
                      className="rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 text-xs text-white outline-none focus:border-[var(--gx-accent)]"
                    />
                    <input
                      type="text"
                      value={rootFolderId}
                      onChange={(e) => setRootFolderId(e.target.value)}
                      placeholder="Auto-discovered (optional override)"
                      aria-label="Google Drive Root Folder ID"
                      className="rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 text-xs font-mono text-white outline-none focus:border-[var(--gx-accent)]"
                    />
                  </div>
                  <div>
                    <button
                      type="button"
                      disabled={savingDrive || (!clientId.trim() && !gdriveStatus?.client_id)}
                      onClick={async () => {
                        const effectiveCid = clientId.trim() || gdriveStatus?.client_id || '';
                        if (!effectiveCid) return;
                        setSavingDrive(true);
                        await onSaveGDriveOAuth(effectiveCid, clientSecret.trim(), rootFolderId.trim());
                        setSavingDrive(false);
                      }}
                      className="rounded-xl border border-[var(--gx-accent)]/50 bg-[var(--gx-accent-soft)] px-3.5 py-2 text-xs font-semibold text-white hover:bg-[var(--gx-accent)] hover:text-slate-950 disabled:opacity-45"
                    >
                      Save Config
                    </button>
                  </div>
                </div>
              </div>
            )}
          </div>

          {/* 2. Optional Private Device Network */}
          <div className="rounded-2xl border border-white/10 bg-white/[0.025] p-4 flex flex-wrap items-center justify-between gap-3">
            <div>
              <div className="text-sm font-semibold text-white flex items-center gap-2">
                <Globe className="h-4 w-4 text-[var(--gx-accent)]" />
                Private Device Network (Optional)
              </div>
              <p className="mt-0.5 text-xs text-slate-400">
                Directly links your Phone, Quest 3S, PC, and Chromebook when syncing without Google Drive.
              </p>
            </div>
            <button
              type="button"
              onClick={onToggleVirtualLan}
              className={`rounded-xl px-4 py-2 text-xs font-semibold ${
                virtualLanEnabled
                  ? 'border border-emerald-400/40 bg-emerald-500/15 text-emerald-200'
                  : 'bg-[var(--gx-accent)] text-slate-950'
              }`}
            >
              {virtualLanEnabled ? 'Active · Turn Off' : 'Turn On'}
            </button>
          </div>

          {/* 3. Real Vault Passphrase Unlock (Decrypts index.7z in RAM via sevenz-rust2) */}
          <div className="rounded-2xl border border-white/10 bg-white/[0.025] p-4 flex flex-col gap-3">
            <div className="flex items-center justify-between">
              <div className="text-sm font-semibold text-white flex items-center gap-2">
                <KeyRound className="h-4 w-4 text-[var(--gx-accent)]" />
                Vault Passphrase
              </div>
              <span className={`text-xs font-semibold ${vaultUnlocked ? 'text-emerald-300' : 'text-amber-300'}`}>
                {vaultUnlocked ? 'Unlocked (In Memory)' : 'Locked'}
              </span>
            </div>
            <p className="text-xs text-slate-400">
              Kept strictly in RAM to decrypt <code>index.7z</code> and encrypted game packs (<code>pkg_*.7z</code>). Saves, extracted assets, ports, mods, and cover art stay unencrypted.
            </p>
            <div className="flex flex-wrap gap-2">
              <input
                type="password"
                value={passphrase}
                onChange={(e) => setPassphrase(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') void handleUnlockSubmit();
                }}
                placeholder="Enter vault passphrase..."
                aria-label="Vault passphrase"
                className="flex-1 min-w-[200px] rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 text-xs text-white outline-none focus:border-[var(--gx-accent)]"
              />
              <button
                type="button"
                disabled={unlocking || !passphrase.trim()}
                onClick={() => void handleUnlockSubmit()}
                className="rounded-xl bg-[var(--gx-accent)] px-4 py-2 text-xs font-semibold text-slate-950 disabled:opacity-45"
              >
                {unlocking ? 'Decrypting index.7z...' : 'Unlock'}
              </button>
              <button
                type="button"
                disabled={reindexing}
                onClick={async () => {
                  setReindexing(true);
                  const res = await onReindexVault();
                  setReindexing(false);
                  setUnlockFeedback(res);
                }}
                className="inline-flex items-center gap-1.5 rounded-xl border border-[var(--gx-accent)]/45 bg-[var(--gx-accent-soft)] px-3.5 py-2 text-xs font-semibold text-white hover:bg-[var(--gx-accent)] hover:text-slate-950 disabled:opacity-45"
              >
                <RefreshCw className={`h-3.5 w-3.5 ${reindexing ? 'animate-spin' : ''}`} />
                <span>{reindexing ? 'Re-Indexing...' : 'Re-Index Vault'}</span>
              </button>
              {vaultUnlocked && (
                <button
                  type="button"
                  onClick={() => {
                    setUnlockFeedback(null);
                    onLockVault();
                  }}
                  className="rounded-xl border border-rose-400/40 bg-rose-500/15 px-3.5 py-2 text-xs font-semibold text-rose-200"
                >
                  Lock
                </button>
              )}
            </div>
            {unlockFeedback && (
              <div
                className={`rounded-xl border px-3 py-2 text-xs ${
                  unlockFeedback.ok
                    ? 'border-emerald-400/30 bg-emerald-500/10 text-emerald-200'
                    : 'border-rose-400/35 bg-rose-500/10 text-rose-200'
                }`}
              >
                {unlockFeedback.message}
              </div>
            )}
          </div>

          {/* 4. Direct On-Device Ports & Staging Maintenance */}
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <button
              type="button"
              onClick={onCheckPorts}
              className="flex items-center justify-between rounded-2xl border border-white/10 bg-white/[0.025] p-4 text-left hover:border-[var(--gx-accent)] transition-colors"
            >
              <div>
                <div className="text-xs font-bold text-white">Direct On-Device Port Checker</div>
                <div className="mt-0.5 text-[11px] text-slate-400">Checks GitHub Releases directly (no PC relay)</div>
              </div>
              <RefreshCw className="h-4 w-4 text-[var(--gx-accent)]" />
            </button>

            <button
              type="button"
              onClick={onCleanStaging}
              className="flex items-center justify-between rounded-2xl border border-white/10 bg-white/[0.025] p-4 text-left hover:border-[var(--gx-accent)] transition-colors"
            >
              <div>
                <div className="text-xs font-bold text-white">Clean Staging &amp; Temp .part</div>
                <div className="mt-0.5 text-[11px] text-slate-400">Deletes orphaned .part and .tmp files on disk</div>
              </div>
              <Trash2 className="h-4 w-4 text-slate-300" />
            </button>
          </div>

          {/* 5. 10 Built-in gx Themes */}
          <div className="rounded-2xl border border-white/10 bg-white/[0.025] p-4 flex flex-col gap-3">
            <div className="flex items-center justify-between">
              <div className="text-sm font-semibold text-white flex items-center gap-2">
                <Palette className="h-4 w-4 text-[var(--gx-accent)]" />
                Console Themes (10 Built-in)
              </div>
              <button
                type="button"
                onClick={onShuffleTheme}
                className="inline-flex items-center gap-1.5 rounded-lg border border-white/15 bg-white/5 px-3 py-1.5 text-xs font-semibold text-white hover:border-[var(--gx-accent)]"
              >
                <Shuffle className="h-3.5 w-3.5" /> Shuffle
              </button>
            </div>

            <div className="grid grid-cols-2 sm:grid-cols-3 gap-2.5">
              {GX_THEMES.map((theme) => {
                const selected = theme.id === activeTheme.id;
                return (
                  <button
                    key={theme.id}
                    type="button"
                    onClick={() => onSelectTheme(theme)}
                    className={`flex items-center gap-2.5 rounded-xl border p-2.5 text-left transition-all ${
                      selected
                        ? 'border-[var(--gx-accent)] bg-[var(--gx-accent-soft)]'
                        : 'border-white/10 bg-black/30 hover:border-white/25'
                    }`}
                  >
                    <span
                      className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg font-display text-xs font-bold text-slate-950"
                      style={
                        theme.emblemUri
                          ? { backgroundColor: theme.bg, border: `1px solid ${theme.accent}66` }
                          : { background: `linear-gradient(135deg, ${theme.accent}, ${theme.accent2})` }
                      }
                    >
                      {theme.emblemUri ? (
                        <img src={theme.emblemUri} alt={theme.name} className="h-6 w-6 object-contain" />
                      ) : (
                        theme.glyph
                      )}
                    </span>
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-xs font-semibold text-white">{theme.name}</div>
                      <div className="text-[10.5px] text-slate-400">{theme.group}</div>
                    </div>
                    {selected && <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-[var(--gx-accent)]" />}
                  </button>
                );
              })}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
