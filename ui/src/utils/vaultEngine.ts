import type { TargetOS } from '../types';

export const PREFLIGHT_BUFFER_BYTES = 512 * 1024 * 1024; // 512 MiB
export const MIN_DEDUP_SIZE_BYTES = 1024 * 1024; // 1 MiB

export interface PreflightSpaceResult {
  ok: boolean;
  requiredBytes: number;
  requiredWithBufferBytes: number;
  availableBytes: number;
  shortfallBytes: number;
}

export function checkPreflightSpace(
  requiredBytes: number,
  availableBytes: number,
  bufferBytes: number = PREFLIGHT_BUFFER_BYTES
): PreflightSpaceResult {
  const requiredWithBufferBytes = requiredBytes + bufferBytes;
  const ok = availableBytes >= requiredWithBufferBytes;
  return {
    ok,
    requiredBytes,
    requiredWithBufferBytes,
    availableBytes,
    shortfallBytes: ok ? 0 : requiredWithBufferBytes - availableBytes,
  };
}

export type ThreeWaySyncOutcome = 'UpToDate' | 'PullRemote' | 'PushLocal' | 'SaveConflict';

export function evaluateThreeWaySaveSync(
  localHash: string,
  remoteHash: string,
  lastSyncedHash: string
): ThreeWaySyncOutcome {
  if (localHash === remoteHash) return 'UpToDate';
  if (localHash === lastSyncedHash && remoteHash !== localHash) return 'PullRemote';
  if (remoteHash === lastSyncedHash && localHash !== remoteHash) return 'PushLocal';
  return 'SaveConflict';
}

export interface FingerprintedEntry {
  relPath: string;
  gameId: string;
  sizeBytes: number;
  partialHash: string;
  blake3Hash: string;
  format: string;
}

export type DuplicateClassification = 'Ignore' | 'ExactDuplicate' | 'FormatVariant' | 'Distinct';

export function classifyDuplicatePair(
  a: FingerprintedEntry,
  b: FingerprintedEntry
): DuplicateClassification {
  // Never watch loose files inside ports/ or files under 1 MiB
  if (
    a.relPath.startsWith('ports/') ||
    b.relPath.startsWith('ports/') ||
    a.sizeBytes < MIN_DEDUP_SIZE_BYTES ||
    b.sizeBytes < MIN_DEDUP_SIZE_BYTES
  ) {
    return 'Ignore';
  }
  if (a.blake3Hash === b.blake3Hash && a.sizeBytes === b.sizeBytes && a.partialHash === b.partialHash) {
    return 'ExactDuplicate';
  }
  if (a.gameId === b.gameId && a.format.toLowerCase() !== b.format.toLowerCase()) {
    return 'FormatVariant';
  }
  return 'Distinct';
}

export type VaultAssetKind = 'game' | 'system' | 'port' | 'mod' | 'save' | 'inbox' | 'meta';

export interface CanonicalPathResolution {
  relPath: string;
  encrypted: boolean;
  hiddenFromGamesList: boolean;
}

export function resolveCanonicalPath(
  kind: VaultAssetKind,
  filename: string,
  gameId?: string,
  os?: TargetOS
): CanonicalPathResolution {
  const cleanName = filename.replace(/^[/\\]+/, '');
  switch (kind) {
    case 'game':
      return {
        relPath: `games/${gameId ?? 'UNKNOWN'}/${cleanName}`,
        encrypted: true,
        hiddenFromGamesList: false,
      };
    case 'system':
      return {
        relPath: `system/${cleanName}`,
        encrypted: true,
        hiddenFromGamesList: true,
      };
    case 'port':
      return {
        relPath: `ports/${os ?? 'windows'}/${gameId ?? 'UNKNOWN'}/${cleanName}`,
        encrypted: false,
        hiddenFromGamesList: false,
      };
    case 'mod':
      return {
        relPath: `mods/${gameId ?? 'UNKNOWN'}/${cleanName}`,
        encrypted: false,
        hiddenFromGamesList: false,
      };
    case 'save':
      return {
        relPath: `saves/${gameId ?? 'UNKNOWN'}/${cleanName}`,
        encrypted: false,
        hiddenFromGamesList: false,
      };
    case 'meta':
      return {
        relPath: `.gx/${cleanName}`,
        encrypted: false,
        hiddenFromGamesList: true,
      };
    case 'inbox':
    default:
      return {
        relPath: `inbox/${cleanName}`,
        encrypted: false,
        hiddenFromGamesList: true,
      };
  }
}

export function isAllowedFreeLicense(licenseShort: string): boolean {
  const norm = licenseShort.trim().toLowerCase();
  return (
    norm.includes('public domain') ||
    norm === 'pd' ||
    norm.startsWith('pd-') ||
    norm.includes('cc0') ||
    norm.includes('cc-by') ||
    norm.includes('cc by')
  );
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${Math.round(bytes)} B`;
}
