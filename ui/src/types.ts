export type ViewportMode = 'desktop' | 'phone' | 'quest';

export type TargetOS = 'windows' | 'linux' | 'android' | 'quest';

export type PreferredDiscFormat = 'rvz' | 'iso' | 'on_demand';

export type RunnerKind = 'native_port' | 'emulator';

export type MainTab = 'games' | 'vault' | 'quest' | 'files' | 'nodes';

export type VrMode = 'quest_vr' | 'pcvr' | 'flat_panel';

export interface GxTheme {
  id: string;
  name: string;
  group: 'Default' | 'Zelda' | 'Classic';
  accent: string;
  accent2: string;
  bg: string;
  surface: string;
  glyph: string;
  emblemUri?: string;
}

export interface WikiPhotoMeta {
  url: string;
  title: string;
  author: string;
  license: string;
  descriptionUrl: string;
  fetchedAt: number;
}

export interface GamePort {
  os: TargetOS;
  portId: string;
  displayName: string;
  version: string;
  latestVersion: string;
  sizeBytes: number;
  installed: boolean;
  downloaded?: boolean;
  localApkPath?: string;
  localPortDir?: string;
  githubRepo?: string;
  downloadUrl?: string;
  downloadAssetName?: string;
  driveFileId?: string;
  driveFilename?: string;
  canDownload?: boolean;
  harbourPreferred?: boolean;
  relPath: string;
  androidPackage?: string;
  vrMode?: VrMode;
}

export interface GameMod {
  id: string;
  gameId: string;
  title: string;
  filename?: string;
  category: string;
  sizeBytes: number;
  description: string;
  installed: boolean;
  relPath: string;
  driveFileId?: string;
}

export interface SaveSnapshot {
  id: string;
  timestamp: string;
  deviceId: string;
  deviceOs: TargetOS;
  shortHash: string;
  fullHash: string;
  sizeBytes: number;
  filename: string;
  note: string;
}

export interface SaveConflict {
  id?: string;
  active: boolean;
  localHash: string;
  remoteHash: string;
  lastSyncedHash: string;
  localDevice: string;
  remoteDevice: string;
  localModifiedAt: string;
  remoteModifiedAt: string;
  conflictDir: string;
}

export interface PortScanReport {
  game_id: string;
  port_id?: string | null;
  os: string;
  detected_dir?: string | null;
  scanned_paths: string[];
  assets: string[];
  saves_and_configs: string[];
  reclaimable_raw_roms: string[];
  total_bytes: number;
  is_custom_override: boolean;
}

export type PairingStatus = 'ready' | 'game_only' | 'port_only';

export interface GDriveStatus {
  configured: boolean;
  signed_in?: boolean;
  authorized?: boolean;
  has_write_scope: boolean;
  scope: string;
  client_id?: string | null;
  has_client_secret?: boolean;
  root_folder_id?: string | null;
  remote_name?: string | null;
  auth_source?: string | null;
  release_sha1?: string | null;
  has_embedded_android_client?: boolean;
  canonical_root_path?: string;
  legacy_fallback_path?: string;
  ignored_dev_path?: string;
  expires_at_unix?: number | null;
}

export interface DetectedRcloneConfig {
  path: string;
  remotes: string[];
}

export interface DriveBrowseEntry {
  id: string;
  name: string;
  is_dir: boolean;
  mime_type: string;
  size_bytes: number;
  modified_time?: string | null;
}

export interface GDriveQuota {
  ok: boolean;
  connected: boolean;
  limit_bytes?: number | null;
  usage_bytes?: number | null;
  usage_in_drive_bytes?: number | null;
  free_bytes?: number | null;
  error?: string;
}

export interface GDriveLayoutInfo {
  ok: boolean;
  connected: boolean;
  active_root_id?: string | null;
  active_root_path?: string | null;
  is_legacy_fallback?: boolean;
  needs_init?: boolean;
  canonical_root?: string;
  ignored_dev_path?: string;
  error?: string;
}

export interface DaemonInfo {
  ok: boolean;
  version: string;
  user_agent: string;
  device_name: string;
  host_os: string;
  vault_root: string;
  storage_fallback?: boolean;
  disk_total_bytes?: number;
  disk_free_bytes?: number;
  has_prod_keys?: boolean;
  ram_available_bytes?: number | null;
  drive_canonical_root?: string;
  drive_ignored_prefix?: string;
  standalone_on_device: boolean;
  shadow_required: boolean;
  default_source: string;
  preferred_disc_format: PreferredDiscFormat;
  ai_enabled: boolean;
  nod_engine_enabled: boolean;
  port: number;
}

export interface GameEntry {
  id: string; // canonical slug e.g. zelda-ww, zelda-mm, doom3
  discId?: string; // e.g. GZLE01, GMSE01 (shown only in Technical Details)
  title: string;
  console: string;
  format: 'rvz' | 'iso' | 'n64' | 'z64' | 'apk' | 'o2r';
  hasIsoCompanion?: boolean;
  hasFormatVariant?: boolean;
  sizeBytes: number;
  uncompressedIsoBytes: number;
  relPath: string;
  isoRelPath?: string;
  blake3Hash: string;
  verifyStatus: 'Ok' | 'Corrupted' | 'BaselineRecorded' | 'Missing';
  actualHashIfCorrupted?: string;
  lastVerifiedAt: string;
  encrypted: boolean;
  wikiQuery: string;
  artUrl?: string;
  fallbackGradient: [string, string, string];
  fallbackMotif: 'ocean' | 'castle' | 'island' | 'forest' | 'origami' | 'nebula';
  ports: GamePort[];
  mods: GameMod[];
  runner: RunnerKind;
  snapshots: SaveSnapshot[];
  snapshotCount?: number;
  modCount?: number;
  saveConflict?: SaveConflict;
  hasGameFile?: boolean;
  hasPortForOs?: boolean;
  pairingStatus?: PairingStatus;
  installedOnTarget: boolean;
  questCompatible: boolean;
  vrMode?: VrMode;
  standaloneVrPort?: boolean;
  androidPackage?: string;
  driveGameFileId?: string;
  driveGameFilename?: string;
  driveGameSizeBytes?: number;
  driveProfileFileId?: string;
  driveProfileFilename?: string;
  note: string;
}

export type FormatActionType =
  | 'passthrough'
  | 'unbundle_reencrypt'
  | 'plain_copy'
  | 'route_inbox';

export interface FormatPreviewItem {
  id: string;
  sourcePath: string;
  targetPath: string;
  action: FormatActionType;
  sizeBytes: number;
  encryptedOutput: boolean;
  reason: string;
  splitChildren?: { path: string; tier: 'encrypted' | 'unencrypted' }[];
}

export type JobLane = 'A' | 'B';

export type JobStatus = 'queued' | 'running' | 'completed' | 'cancelled' | 'interrupted' | 'failed';

export interface QueueJob {
  id: string;
  lane: JobLane;
  kind:
    | 'download'
    | 'peer_transfer'
    | 'quest_adb_push'
    | 'apk_install'
    | 'mod_install'
    | 'save_sync'
    | 'rvz_convert'
    | 'archive_extract'
    | 'hash_verify'
    | 'vault_verify'
    | 'vault_format'
    | 'vault_export';
  title: string;
  stage: string;
  gameId?: string;
  portId?: string;
  dependsOnJobId?: string;
  bytesDone: number;
  bytesTotal: number;
  percent: number;
  speedMbps: number;
  etaSec: number;
  status: JobStatus;
  outputPath?: string;
  blake3Hash?: string;
  error?: string;
  tempPartPath?: string;
  deleteSourceRvz?: boolean;
  createdAt: number;
}

export interface DuplicatePair {
  id: string;
  kind: 'exact_duplicate' | 'format_variant';
  gameId: string;
  gameTitle: string;
  canonicalPath: string;
  otherPath: string;
  sizeBytes: number;
  reclaimableBytes: number;
  blake3A: string;
  blake3B: string;
  ignored: boolean;
  resolved: boolean;
}

export interface QuarantineItem {
  id: string;
  originalRelPath: string;
  quarantinePath: string;
  sizeBytes: number;
  blake3Hash: string;
  quarantinedAt: string;
  reason: string;
}

export interface PeerNode {
  id: string;
  name: string;
  os: TargetOS;
  status: 'online' | 'sleeping';
  lastSeenLabel: string;
  virtualIp: string;
  endpointId: string;
  ticket: string;
  isSelf?: boolean;
  roles: string[];
  gpu?: string;
  ramLabel?: string;
  diskFreeGb: number;
  batteryPct?: number;
  tempC?: number;
  rttMs?: number;
  directLink?: boolean;
  aiModel?: string;
  aiStatus?: 'awake' | 'sleeping' | 'none';
}

export interface QuestAppEntry {
  packageName: string;
  label: string;
  version: string;
  sizeBytes: number;
  launchable: boolean;
  profile?: {
    refreshRate: number;
    textureRes: number;
    cpuLevel: number;
    gpuLevel: number;
    ffrLevel: number;
  };
}

export type AiPresetMode = 'off' | 'local_abliterated' | 'agy_copilot';

export interface AbliteratedModelSpec {
  tag: string;
  label: string;
  vramGb: number;
  contextK: number;
  toolProtocol: 'Native + <gx_tool>' | '<gx_tool> Structured';
}

export interface AiToolToggle {
  id: string;
  name: string;
  category: 'vault' | 'games' | 'saves' | 'device' | 'mesh';
  description: string;
  enabled: boolean;
}

export interface AiChatMessage {
  id: string;
  role: 'user' | 'assistant' | 'peer';
  senderLabel: string;
  text: string;
  toolCalls?: { tool: string; summary: string; ok: boolean }[];
  timestamp: string;
}
