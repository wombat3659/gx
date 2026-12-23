import type {
  DaemonInfo,
  DetectedRcloneConfig,
  DriveBrowseEntry,
  DuplicatePair,
  FormatActionType,
  FormatPreviewItem,
  GDriveLayoutInfo,
  GDriveQuota,
  GDriveStatus,
  PairingStatus,
  PortScanReport,
  PreferredDiscFormat,
  QuarantineItem,
  QuestAppEntry,
  QueueJob,
  SaveSnapshot,
  TargetOS,
} from '../types';

export interface GxAndroidBridge {
  isQuest?: () => boolean;
  hasAllFilesPermission?: () => boolean;
  hasStoragePermission?: () => boolean;
  requestStoragePermission?: () => void;
  canInstallPackages?: () => boolean;
  requestInstallPermission?: () => void;
  installApk?: (path: string) => string | void;
  uninstallPackage?: (pkg: string) => void;
  isPackageInstalled?: (pkg: string) => boolean;
  getInstalledPackageVersionCode?: (pkg: string) => number;
  openAppPackage?: (pkg: string) => boolean;
  openExternalUrl?: (url: string) => boolean;
  notifyJobProgress?: (title: string, detail: string, percent: number) => void;
  notifyJobsIdle?: () => void;
  copyText?: (text: string) => void;
  startVirtualLan?: (ip?: string) => boolean;
  stopVirtualLan?: () => boolean;
  isVirtualLanRunning?: () => boolean;
  getDeviceInfo?: () => string;
  getAvailableRamBytes?: () => number;
}

declare global {
  interface Window {
    GxAndroid?: GxAndroidBridge;
    gxHandleBack?: () => boolean;
    gxOnAppResume?: () => void;
  }
}

export function getAndroidBridge(): GxAndroidBridge | undefined {
  return typeof window !== 'undefined' ? window.GxAndroid : undefined;
}

async function apiJson<T>(url: string, init?: RequestInit): Promise<T | null> {
  try {
    const resp = await fetch(url, {
      ...init,
      headers: {
        'Content-Type': 'application/json',
        ...(init?.headers ?? {}),
      },
    });
    if (!resp.ok) return null;
    return (await resp.json()) as T;
  } catch {
    return null;
  }
}

export async function fetchDaemonInfo(): Promise<DaemonInfo | null> {
  return apiJson<DaemonInfo>('/api/info');
}

export interface GatewayCatalogPort {
  port_id: string;
  display_name: string;
  vr_mode: 'quest_vr' | 'pcvr' | 'flat_panel';
  supported_os?: string[];
  android_package?: string | null;
  github_repo?: string | null;
  downloaded?: boolean;
  local_apk_path?: string | null;
  local_port_dir?: string | null;
  local_size_bytes?: number;
  latest_version?: string | null;
  download_url?: string | null;
  download_asset_name?: string | null;
  download_size_bytes?: number;
  drive_file_id?: string | null;
  drive_filename?: string | null;
  drive_size_bytes?: number | null;
  can_download?: boolean;
}

export interface GatewayCatalogMod {
  id: string;
  game_id: string;
  title: string;
  filename?: string;
  category?: string;
  size_bytes: number;
  installed: boolean;
  rel_path: string;
  drive_file_id?: string | null;
}

export interface GatewayCatalogGame {
  id: string;
  disc_id?: string | null;
  title: string;
  console: string;
  rel_path?: string | null;
  size_bytes: number;
  vr_mode: 'quest_vr' | 'pcvr' | 'flat_panel';
  has_native_port_os: string[];
  linked_ports: GatewayCatalogPort[];
  mods?: GatewayCatalogMod[];
  has_game_file: boolean;
  has_port_for_os: boolean;
  pairing_status: PairingStatus;
  snapshot_count: number;
  mod_count: number;
  has_open_conflict: boolean;
  art_url: string;
  verify_status: string;
  blake3_hash?: string | null;
  installed: boolean;
  standalone_vr_port: boolean;
  drive_game_file_id?: string | null;
  drive_game_filename?: string | null;
  drive_game_size_bytes?: number | null;
  drive_profile_file_id?: string | null;
  drive_profile_filename?: string | null;
}

export async function fetchGatewayGames(opts?: {
  os?: TargetOS;
  includeVr?: boolean;
  vrMode?: string;
  pairing?: string;
  refreshDrive?: boolean;
}): Promise<GatewayCatalogGame[] | null> {
  const params = new URLSearchParams();
  if (opts?.os) params.set('os', opts.os);
  if (opts?.includeVr) params.set('include_vr', 'true');
  if (opts?.vrMode && opts.vrMode !== 'all') params.set('vr_mode', opts.vrMode);
  if (opts?.pairing && opts.pairing !== 'all') params.set('pairing', opts.pairing);
  if (opts?.refreshDrive) params.set('refresh_drive', 'true');
  const qs = params.toString() ? `?${params.toString()}` : '';
  const data = await apiJson<{ ok: boolean; games?: GatewayCatalogGame[] }>(`/api/games${qs}`);
  return data?.ok && Array.isArray(data.games) ? data.games : null;
}

export interface DownloadStartResult {
  ok: boolean;
  job_id?: string;
  coalesced?: boolean;
  source?: string;
  version?: string;
  filename?: string;
  size_bytes?: number;
  dest_path?: string;
  error?: string;
}

export async function downloadPortApi(payload: {
  game_id?: string;
  port_id?: string;
  os?: TargetOS;
  prefer_source?: 'github' | 'gdrive';
}): Promise<DownloadStartResult | null> {
  return apiJson<DownloadStartResult>('/api/download/port', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export async function downloadGameApi(payload: {
  game_id: string;
  drive_file_id?: string;
  filename?: string;
  size_bytes?: number;
  os?: TargetOS;
}): Promise<DownloadStartResult | null> {
  return apiJson<DownloadStartResult>('/api/download/game', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export async function downloadModApi(payload: {
  game_id: string;
  mod_id?: string;
  drive_file_id?: string;
  filename?: string;
  size_bytes?: number;
}): Promise<DownloadStartResult | null> {
  return apiJson<DownloadStartResult>('/api/download/mod', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export async function downloadProfileApi(payload: {
  game_id: string;
  os?: TargetOS;
  drive_file_id?: string;
  filename?: string;
}): Promise<DownloadStartResult | null> {
  return apiJson<DownloadStartResult>('/api/download/profile', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export async function refreshGameArt(gameId: string): Promise<{ ok: boolean; source?: string; error?: string } | null> {
  return apiJson(`/api/art/${encodeURIComponent(gameId)}/refresh`, { method: 'POST' });
}

export async function uploadGameArt(
  gameId: string,
  file: File
): Promise<{ ok: boolean; uploaded_to_drive?: boolean; error?: string } | null> {
  try {
    const resp = await fetch(`/api/art/${encodeURIComponent(gameId)}/upload`, {
      method: 'POST',
      headers: { 'Content-Type': file.type || 'application/octet-stream' },
      body: file,
    });
    if (!resp.ok) return null;
    return (await resp.json()) as { ok: boolean; uploaded_to_drive?: boolean; error?: string };
  } catch {
    return null;
  }
}

export async function fetchVaultLayoutPlan(): Promise<{
  unorganizedCount: number;
  bundledArchiveCount: number;
  totalBytesRequired: number;
  items: FormatPreviewItem[];
} | null> {
  interface RawPlanItem {
    source_rel_path: string;
    target_rel_path: string;
    action: FormatActionType;
    size_bytes: number;
    encrypted_output: boolean;
    reason: string;
    split_children?: { entry_name: string; target_rel_path: string; encrypted_output: boolean }[];
  }
  const data = await apiJson<{
    ok: boolean;
    plan?: {
      unorganized_count: number;
      bundled_archive_count: number;
      total_bytes_required: number;
      items: RawPlanItem[];
    };
  }>('/api/vault/layout/plan');
  if (!data?.ok || !data.plan) return null;
  return {
    unorganizedCount: data.plan.unorganized_count,
    bundledArchiveCount: data.plan.bundled_archive_count,
    totalBytesRequired: data.plan.total_bytes_required,
    items: data.plan.items.map((it, idx) => ({
      id: `plan-${idx}-${it.source_rel_path}`,
      sourcePath: it.source_rel_path,
      targetPath: it.target_rel_path,
      action: it.action,
      sizeBytes: it.size_bytes,
      encryptedOutput: it.encrypted_output,
      reason: it.reason,
      splitChildren: it.split_children?.map((c) => ({
        path: c.target_rel_path,
        tier: c.encrypted_output ? 'encrypted' : 'unencrypted',
      })),
    })),
  };
}

export async function fetchVaultDuplicates(): Promise<DuplicatePair[] | null> {
  interface RawDup {
    kind: string;
    game_id?: string | null;
    canonical_rel_path?: string;
    duplicate_rel_path?: string;
    other_rel_path?: string;
    rel_a?: string;
    rel_b?: string;
    size_bytes?: number;
    reclaimable_bytes?: number;
    blake3?: string;
    ignored?: boolean;
  }
  const data = await apiJson<{ ok: boolean; duplicates?: RawDup[] }>('/api/vault/duplicates');
  if (!data?.ok || !Array.isArray(data.duplicates)) return null;
  return data.duplicates.map((d, i) => {
    const pA = d.canonical_rel_path || d.rel_a || '';
    const pB = d.duplicate_rel_path || d.other_rel_path || d.rel_b || '';
    return {
      id: `dup-${i}-${pB}`,
      kind: d.kind === 'format_variant' ? 'format_variant' : 'exact_duplicate',
      gameId: d.game_id || 'vault',
      gameTitle: d.game_id || pA.split('/').pop() || 'Duplicate File',
      canonicalPath: pA,
      otherPath: pB,
      sizeBytes: d.size_bytes ?? 0,
      reclaimableBytes: d.reclaimable_bytes ?? d.size_bytes ?? 0,
      blake3A: d.blake3 || '',
      blake3B: d.blake3 || '',
      ignored: Boolean(d.ignored),
      resolved: false,
    };
  });
}

export async function resolveVaultDuplicate(removeRelPath: string, reason = 'exact_duplicate') {
  return apiJson<{ ok: boolean; error?: string }>('/api/vault/duplicates/resolve', {
    method: 'POST',
    body: JSON.stringify({ remove_rel_path: removeRelPath, reason }),
  });
}

export async function ignoreVaultDuplicate(relA: string, relB: string) {
  return apiJson<{ ok: boolean; error?: string }>('/api/vault/duplicates/ignore', {
    method: 'POST',
    body: JSON.stringify({ rel_a: relA, rel_b: relB }),
  });
}

export async function fetchVaultQuarantine(): Promise<QuarantineItem[] | null> {
  interface RawQuar {
    id: string;
    original_rel_path: string;
    quarantine_rel_path?: string;
    quarantined_rel_path?: string;
    size_bytes: number;
    blake3_hash?: string | null;
    quarantined_at: string;
    reason: string;
  }
  const data = await apiJson<{ ok: boolean; items?: RawQuar[] }>('/api/vault/quarantine');
  if (!data?.ok || !Array.isArray(data.items)) return null;
  return data.items.map((q) => ({
    id: q.id,
    originalRelPath: q.original_rel_path,
    quarantinePath: q.quarantine_rel_path || q.quarantined_rel_path || '',
    sizeBytes: q.size_bytes,
    blake3Hash: q.blake3_hash || '',
    quarantinedAt: q.quarantined_at,
    reason: q.reason,
  }));
}

export async function restoreVaultQuarantine(id: string) {
  return apiJson<{ ok: boolean; restored_path?: string; error?: string }>(
    `/api/vault/quarantine/${encodeURIComponent(id)}/restore`,
    { method: 'POST' }
  );
}

export async function purgeVaultQuarantine(id: string) {
  return apiJson<{ ok: boolean; error?: string }>(
    `/api/vault/quarantine/${encodeURIComponent(id)}/purge`,
    { method: 'POST', body: JSON.stringify({ confirm: true }) }
  );
}

export interface VaultUnlockResponse {
  ok: boolean;
  unlocked?: boolean;
  verified?: boolean;
  source?: string | null;
  indexed_games?: number;
  matched_packages?: number;
  total_drive_packages?: number;
  note?: string;
  error?: string;
}

export async function unlockVaultApi(passphrase: string): Promise<VaultUnlockResponse | null> {
  return apiJson<VaultUnlockResponse>('/api/vault/unlock', {
    method: 'POST',
    body: JSON.stringify({ passphrase, lock: false }),
  });
}

export async function lockVaultApi(): Promise<VaultUnlockResponse | null> {
  return apiJson<VaultUnlockResponse>('/api/vault/lock', {
    method: 'POST',
  });
}

export async function setVaultPassphraseApi(passphrase: string | null) {
  if (!passphrase) return lockVaultApi();
  return unlockVaultApi(passphrase);
}

export async function fetchVaultPassphraseStatus() {
  return apiJson<VaultUnlockResponse>('/api/vault/passphrase/status');
}

export async function reindexVaultApi(): Promise<VaultUnlockResponse | null> {
  return apiJson<VaultUnlockResponse>('/api/vault/reindex', {
    method: 'POST',
  });
}

export async function renameGameApi(
  gameId: string,
  title: string
): Promise<{ ok: boolean; game_id?: string; title?: string; art_refreshed?: boolean; error?: string } | null> {
  return apiJson(`/api/games/${encodeURIComponent(gameId)}/rename`, {
    method: 'POST',
    body: JSON.stringify({ title }),
  });
}

export async function cleanVaultStagingApi() {
  return apiJson<{ ok: boolean; removed_count?: number; freed_bytes?: number; error?: string }>(
    '/api/vault/clean-staging',
    { method: 'POST' }
  );
}

export interface ManagedFileEntry {
  name: string;
  path: string;
  is_dir: boolean;
  size_bytes: number;
  can_delete: boolean;
}

export async function fetchFilesList(path?: string): Promise<{ path: string; entries: ManagedFileEntry[] } | null> {
  const qs = path ? `?path=${encodeURIComponent(path)}` : '';
  const data = await apiJson<{ ok: boolean; path?: string; entries?: ManagedFileEntry[] }>(`/api/files${qs}`);
  if (!data?.ok || !Array.isArray(data.entries)) return null;
  return { path: data.path || '', entries: data.entries };
}

export async function deleteManagedFile(path: string) {
  return apiJson<{ ok: boolean; deleted?: string; error?: string }>('/api/files/delete', {
    method: 'POST',
    body: JSON.stringify({ path, confirm: true }),
  });
}

export interface RawDaemonJob {
  job_id: string;
  lane: string;
  kind: string;
  title?: string | null;
  game_id?: string | null;
  port_id?: string | null;
  stage?: string | null;
  status: string;
  bytes_done?: number;
  bytes_total?: number;
  percent?: number;
  speed_bps?: number;
  eta_sec?: number | null;
  output_path?: string | null;
  blake3_hash?: string | null;
  error?: string | null;
  updated_at?: string;
}

export function mapRawDaemonJob(j: RawDaemonJob): QueueJob {
  const total = j.bytes_total ?? 0;
  const done = j.bytes_done ?? 0;
  const computedPct =
    typeof j.percent === 'number' && j.percent > 0
      ? Math.min(100, j.percent)
      : total > 0
      ? Math.min(100, (done / total) * 100)
      : j.status === 'completed'
      ? 100
      : 0;
  const speedBps = j.speed_bps ?? 0;
  const speedMbps = speedBps / (1024 * 1024);
  const etaSec =
    typeof j.eta_sec === 'number'
      ? j.eta_sec
      : speedBps > 0 && total > done
      ? Math.ceil((total - done) / speedBps)
      : 0;
  return {
    id: j.job_id,
    lane: j.lane === 'disk_cpu' ? 'B' : 'A',
    kind: (j.kind as QueueJob['kind']) || 'download',
    title: j.title || j.game_id || j.kind,
    stage: j.error ? `Failed: ${j.error}` : j.stage || j.status,
    gameId: j.game_id || undefined,
    portId: j.port_id || undefined,
    bytesDone: done,
    bytesTotal: total,
    percent: computedPct,
    speedMbps,
    etaSec,
    status: (j.status as QueueJob['status']) || 'queued',
    outputPath: j.output_path || undefined,
    blake3Hash: j.blake3_hash || undefined,
    error: j.error || undefined,
    createdAt: j.updated_at ? Date.parse(j.updated_at) || Date.now() : Date.now(),
  };
}

export async function fetchDaemonJobs(): Promise<QueueJob[] | null> {
  const data = await apiJson<{ ok: boolean; jobs?: RawDaemonJob[] }>('/api/jobs');
  if (!data?.ok || !Array.isArray(data.jobs)) return null;
  return data.jobs.map(mapRawDaemonJob);
}

export async function fetchSaveSnapshots(gameId: string): Promise<SaveSnapshot[] | null> {
  interface RawSnap {
    snapshot_id?: string;
    filename: string;
    created_at?: string;
    device_name?: string;
    size_bytes: number;
    blake3_hash?: string;
  }
  const data = await apiJson<{ ok: boolean; snapshots?: RawSnap[] }>(
    `/api/saves/${encodeURIComponent(gameId)}/snapshots`
  );
  if (!data?.ok || !Array.isArray(data.snapshots)) return null;
  return data.snapshots.map((s) => ({
    id: s.snapshot_id || s.filename,
    timestamp: s.created_at || 'Saved',
    deviceId: s.device_name || 'This device',
    deviceOs: 'android',
    shortHash: (s.blake3_hash || s.filename).slice(0, 7),
    fullHash: s.blake3_hash || '',
    sizeBytes: s.size_bytes,
    filename: s.filename,
    note: 'Backup snapshot',
  }));
}

export async function restoreSaveSnapshotApi(gameId: string, snapshotId: string) {
  return apiJson<{ ok: boolean; error?: string }>(
    `/api/saves/${encodeURIComponent(gameId)}/restore`,
    { method: 'POST', body: JSON.stringify({ snapshot_id: snapshotId }) }
  );
}

export async function resolveSaveConflictApi(
  gameId: string,
  conflictId: string,
  keep: 'keep_local' | 'keep_remote' | 'keep_both'
) {
  return apiJson<{ ok: boolean; resolved_hash?: string; error?: string }>(
    `/api/saves/${encodeURIComponent(gameId)}/conflicts/resolve`,
    {
      method: 'POST',
      body: JSON.stringify({ conflict_id: conflictId, keep }),
    }
  );
}

export async function scanOnDevicePortSaves(
  gameId: string,
  os: TargetOS,
  portId?: string
): Promise<PortScanReport | null> {
  const params = new URLSearchParams({ os });
  if (portId) params.set('port_id', portId);
  interface RawFile {
    rel_path?: string;
    abs_path?: string;
  }
  interface RawScan {
    game_id: string;
    port_id?: string | null;
    target_os?: string;
    os?: string;
    detected_data_dir?: string | null;
    detected_dir?: string | null;
    scanned_paths: string[];
    assets: (string | RawFile)[];
    saves_and_configs: (string | RawFile)[];
    raw_rom_copies?: (string | RawFile)[];
    reclaimable_raw_roms?: (string | RawFile)[];
    total_asset_bytes?: number;
    total_save_bytes?: number;
    total_bytes?: number;
    custom_override_used?: boolean;
    is_custom_override?: boolean;
  }
  const data = await apiJson<{ ok: boolean; scan?: RawScan }>(
    `/api/saves/${encodeURIComponent(gameId)}/scan?${params.toString()}`
  );
  if (!data?.ok || !data.scan) return null;
  const s = data.scan;
  const toStr = (arr?: (string | RawFile)[]) =>
    (arr ?? []).map((x) => (typeof x === 'string' ? x : x.rel_path || x.abs_path || ''));
  return {
    game_id: s.game_id,
    port_id: s.port_id,
    os: s.target_os || s.os || os,
    detected_dir: s.detected_data_dir ?? s.detected_dir ?? null,
    scanned_paths: s.scanned_paths ?? [],
    assets: toStr(s.assets),
    saves_and_configs: toStr(s.saves_and_configs),
    reclaimable_raw_roms: toStr(s.raw_rom_copies ?? s.reclaimable_raw_roms),
    total_bytes: s.total_bytes ?? (s.total_asset_bytes ?? 0) + (s.total_save_bytes ?? 0),
    is_custom_override: Boolean(s.custom_override_used ?? s.is_custom_override),
  };
}

export async function savePortFolderOverride(
  portOrGameId: string,
  customDataDir: string
): Promise<{ ok: boolean; error?: string } | null> {
  return apiJson('/api/ports/override-folder', {
    method: 'POST',
    body: JSON.stringify({
      port_or_game_id: portOrGameId,
      custom_data_dir: customDataDir,
    }),
  });
}

export interface ProfileBackupResult {
  ok: boolean;
  error?: string;
  detected_data_dir?: string;
  assets_backed_up?: number;
  saves_backed_up?: number;
  total_bytes?: number;
  bundle_blake3?: string;
  vault_slot_rel_dir?: string;
  synced_to_drive?: boolean;
}

export async function backupPortProfile(
  gameId: string,
  os: TargetOS,
  portId?: string
): Promise<ProfileBackupResult | null> {
  return apiJson<ProfileBackupResult>('/api/profiles/backup', {
    method: 'POST',
    body: JSON.stringify({ game_id: gameId, os, port_id: portId }),
  });
}

export interface ProfileActivateResult {
  ok: boolean;
  skipped?: boolean;
  error?: string;
  restored_to?: string;
  restored_assets?: number;
  restored_saves?: number;
  total_bytes?: number;
}

export async function activatePortProfile(
  gameId: string,
  sourceOs: TargetOS,
  portId?: string,
  includeAssets = true,
  includeSaves = true,
  skipIfEmpty = false
): Promise<ProfileActivateResult | null> {
  return apiJson<ProfileActivateResult>('/api/profiles/activate', {
    method: 'POST',
    body: JSON.stringify({
      game_id: gameId,
      port_id: portId,
      source_os: sourceOs,
      include_assets: includeAssets,
      include_saves: includeSaves,
      skip_if_empty: skipIfEmpty,
    }),
  });
}

export interface CleanupRedundanciesResult {
  ok: boolean;
  error?: string;
  cleanup?: {
    removed_files?: string[];
    removed_installer_apk?: string[];
    removed_raw_rom_copies?: string[];
    freed_bytes: number;
    protected_assets?: string[];
  };
}

export async function cleanupPostSetupRedundancies(
  gameId: string,
  os: TargetOS,
  portId?: string
): Promise<CleanupRedundanciesResult | null> {
  const params = new URLSearchParams({ os });
  if (portId) params.set('port_id', portId);
  return apiJson<CleanupRedundanciesResult>(
    `/api/saves/${encodeURIComponent(gameId)}/cleanup-redundancies?${params.toString()}`,
    { method: 'POST' }
  );
}

export interface UninstallTracesResult {
  ok: boolean;
  error?: string;
  deleted_count?: number;
  freed_bytes?: number;
  backed_up_saves?: number;
  backed_up_assets?: number;
  package_name_to_uninstall?: string | null;
}

export async function uninstallDeleteAllTraces(
  gameId: string,
  os: TargetOS,
  portId?: string,
  backupSaves = true
): Promise<UninstallTracesResult | null> {
  return apiJson<UninstallTracesResult>('/api/uninstall', {
    method: 'POST',
    body: JSON.stringify({
      id: gameId,
      os,
      port_id: portId,
      backup_saves: backupSaves,
    }),
  });
}

export interface CheckedReleaseDto {
  port_id: string;
  github_repo: string;
  latest_tag: string;
  release_name: string;
  html_url: string;
  apk_asset_name?: string | null;
  apk_download_url?: string | null;
  apk_size_bytes?: number | null;
  assets?: { name: string; download_url: string; size_bytes: number; target_os?: string | null }[];
  checked_at: string;
  cached_304: boolean;
}

export async function checkUpstreamPorts(portId?: string) {
  return apiJson<{ ok: boolean; checked_count?: number; releases?: CheckedReleaseDto[] }>('/api/ports/check', {
    method: 'POST',
    body: JSON.stringify(portId ? { port_id: portId } : {}),
  });
}

export async function startDaemonRvzConvert(
  inputPath: string,
  gameId: string,
  deleteSource: boolean
) {
  return apiJson<{ ok: boolean; job_id?: string; lane?: string; coalesced?: boolean }>(
    '/api/convert/rvz',
    {
      method: 'POST',
      body: JSON.stringify({
        input_path: inputPath,
        game_id: gameId,
        delete_source: deleteSource,
      }),
    }
  );
}

export async function cancelDaemonJob(jobId: string) {
  return apiJson<{ ok: boolean; signalled?: boolean }>(
    `/api/jobs/${encodeURIComponent(jobId)}/cancel`,
    { method: 'POST' }
  );
}

export async function deleteDaemonJob(jobId: string) {
  return apiJson<{ ok: boolean; removed?: boolean }>(
    `/api/jobs/${encodeURIComponent(jobId)}/delete`,
    { method: 'POST' }
  );
}

export async function triggerVaultVerify(deep: boolean, gameId?: string) {
  return apiJson<{ ok: boolean; report?: unknown }>('/api/vault/verify', {
    method: 'POST',
    body: JSON.stringify({ deep, game_id: gameId }),
  });
}

export async function triggerVaultFormat(mode: 'copy' | 'move', destRoot: string, dryRun = false) {
  return apiJson<{ ok: boolean; error?: string }>('/api/vault/format', {
    method: 'POST',
    body: JSON.stringify({ mode, dest_root: destRoot, dry_run: dryRun }),
  });
}

export async function triggerVaultExport(
  destRoot: string,
  preferredDiscFormat: PreferredDiscFormat
) {
  return apiJson<{ ok: boolean; error?: string }>('/api/vault/export', {
    method: 'POST',
    body: JSON.stringify({
      dest_root: destRoot,
      preferred_disc_format: preferredDiscFormat,
    }),
  });
}

export async function fetchGDriveStatus(): Promise<GDriveStatus | null> {
  return apiJson<GDriveStatus>('/api/gdrive/status');
}

export async function fetchGDriveQuota(): Promise<GDriveQuota | null> {
  return apiJson<GDriveQuota>('/api/gdrive/quota');
}

export async function fetchGDriveLayout(): Promise<GDriveLayoutInfo | null> {
  return apiJson<GDriveLayoutInfo>('/api/gdrive/layout');
}

export async function migrateGDriveLayout(): Promise<{
  ok: boolean;
  folder_id?: string;
  path_label?: string;
  message?: string;
  error?: string;
} | null> {
  return apiJson('/api/gdrive/migrate', { method: 'POST' });
}

export async function detectRcloneConfigs(): Promise<DetectedRcloneConfig[]> {
  const data = await apiJson<{ ok: boolean; candidates?: DetectedRcloneConfig[] }>('/api/gdrive/rclone/detect');
  return data?.ok && Array.isArray(data.candidates) ? data.candidates : [];
}

export async function importRcloneConfig(payload: {
  rclone_conf?: string;
  path?: string;
  remote_name?: string;
  client_id?: string;
  client_secret?: string;
  root_folder_id?: string;
}): Promise<{
  ok: boolean;
  remote_name?: string;
  verified_online?: boolean;
  note?: string | null;
  status?: GDriveStatus;
  error?: string;
} | null> {
  return apiJson('/api/gdrive/rclone/import', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export async function fetchDriveBrowse(folderId?: string): Promise<{
  ok: boolean;
  connected: boolean;
  folder_id?: string;
  root_label?: string;
  is_legacy_fallback?: boolean;
  entries?: DriveBrowseEntry[];
  error?: string;
} | null> {
  const qs = folderId ? `?folder_id=${encodeURIComponent(folderId)}` : '';
  return apiJson(`/api/gdrive/browse${qs}`);
}

export async function refreshDriveCatalogApi() {
  return apiJson<{
    ok: boolean;
    connected?: boolean;
    root_label?: string;
    games_count?: number;
    ports_count?: number;
    mods_count?: number;
    profiles_count?: number;
    error?: string;
  }>('/api/gdrive/refresh', { method: 'POST' });
}

export async function downloadDriveFileApi(payload: {
  file_id: string;
  filename: string;
  size_bytes?: number;
  target_kind?: 'game' | 'port' | 'mod' | 'save' | 'inbox';
  game_id?: string;
  os?: TargetOS;
  auto_extract?: boolean;
}): Promise<DownloadStartResult | null> {
  return apiJson<DownloadStartResult>('/api/gdrive/download', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export async function saveGDriveOAuth(
  clientId: string,
  clientSecret: string,
  rootFolderId?: string
): Promise<{ ok: boolean; status?: GDriveStatus; error?: string } | null> {
  return apiJson('/api/gdrive/oauth/save', {
    method: 'POST',
    body: JSON.stringify({
      client_id: clientId,
      client_secret: clientSecret,
      root_folder_id: rootFolderId || null,
    }),
  });
}

export async function startGDriveOAuth(
  mode?: 'android_pkce' | 'loopback'
): Promise<{ ok: boolean; auth_url?: string; mode?: string; error?: string } | null> {
  const qs = mode ? `?mode=${encodeURIComponent(mode)}` : '';
  return apiJson(`/api/gdrive/oauth/start${qs}`);
}

export async function clearGDriveOAuth(): Promise<{ ok: boolean } | null> {
  return apiJson('/api/gdrive/oauth/clear', { method: 'POST' });
}

export async function connectQuestAdb(addr: string) {
  return apiJson<{ ok: boolean; reachable?: boolean; message?: string; stdout?: string; stderr?: string }>(
    '/api/quest/ctrl/connect',
    {
      method: 'POST',
      body: JSON.stringify({ addr }),
    }
  );
}

export async function applyQuestTuning(payload: {
  target_addr: string;
  refresh_hz: number;
  texture_res: number;
  cpu_level: number;
  gpu_level: number;
  ffr_level: number;
}) {
  return apiJson<{ ok: boolean; message?: string; stdout?: string; stderr?: string }>('/api/quest/ctrl/apply', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export async function runQuestShellApi(addr: string, command: string) {
  return apiJson<{ ok: boolean; stdout?: string; stderr?: string }>('/api/quest/ctrl/shell', {
    method: 'POST',
    body: JSON.stringify({ addr, command }),
  });
}

export async function fetchQuestAppsApi(addr: string) {
  const qs = addr ? `?addr=${encodeURIComponent(addr)}` : '';
  return apiJson<{ ok: boolean; apps?: QuestAppEntry[]; error?: string }>(`/api/quest/ctrl/apps${qs}`);
}

export async function installQuestApkAdbApi(addr: string, apkPath: string) {
  return apiJson<{ ok: boolean; stdout?: string; stderr?: string; error?: string }>('/api/quest/ctrl/install', {
    method: 'POST',
    body: JSON.stringify({ addr, apk_path: apkPath }),
  });
}

export function openJobsTelemetryWs(onMessage: (payload: unknown) => void): () => void {
  if (typeof window === 'undefined' || !window.location.host) {
    return () => {};
  }
  let closed = false;
  let ws: WebSocket | null = null;
  let retryTimer: number | null = null;

  function connect() {
    if (closed) return;
    try {
      const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
      ws = new WebSocket(`${proto}//${window.location.host}/ws`);
      ws.onmessage = (ev) => {
        try {
          onMessage(JSON.parse(ev.data));
        } catch {
          // ignore malformed telemetry frames
        }
      };
      ws.onclose = () => {
        if (!closed) {
          retryTimer = window.setTimeout(connect, 2000);
        }
      };
    } catch {
      if (!closed) {
        retryTimer = window.setTimeout(connect, 3000);
      }
    }
  }

  connect();
  return () => {
    closed = true;
    if (retryTimer) window.clearTimeout(retryTimer);
    try {
      ws?.close();
    } catch {
      // ignore close errors
    }
  };
}
