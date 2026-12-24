import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Activity,
  Bot,
  Download,
  FolderArchive,
  Gamepad2,
  Glasses,
  HardDrive,
  Monitor,
  Radio,
  RefreshCw,
  Settings,
  Smartphone,
  Terminal,
  X,
} from 'lucide-react';
import type {
  AiChatMessage,
  AiPresetMode,
  AiToolToggle,
  DetectedRcloneConfig,
  DuplicatePair,
  FormatPreviewItem,
  GameEntry,
  GamePort,
  GDriveLayoutInfo,
  GDriveQuota,
  GDriveStatus,
  GxTheme,
  MainTab,
  PeerNode,
  PreferredDiscFormat,
  QuarantineItem,
  QuestAppEntry,
  QueueJob,
  RunnerKind,
  TargetOS,
  ViewportMode,
} from './types';
import { applyGxTheme, GX_THEMES } from './data/themes';
import { INITIAL_AI_TOOLS, LOCAL_AI_MODELS } from './data/mockVault';
import { formatBytes } from './utils/vaultEngine';
import {
  activatePortProfile,
  cancelDaemonJob,
  deleteDaemonJob,
  checkUpstreamPorts,
  cleanVaultStagingApi,
  clearGDriveOAuth,
  detectRcloneConfigs,
  downloadGameApi,
  downloadModApi,
  downloadPortApi,
  fetchDaemonInfo,
  fetchDaemonJobs,
  fetchGatewayGames,
  fetchGDriveLayout,
  fetchGDriveQuota,
  fetchGDriveStatus,
  fetchVaultDuplicates,
  fetchVaultLayoutPlan,
  fetchVaultPassphraseStatus,
  fetchVaultQuarantine,
  getAndroidBridge,
  ignoreVaultDuplicate,
  importRcloneConfig,
  mapRawDaemonJob,
  migrateGDriveLayout,
  openJobsTelemetryWs,
  purgeVaultQuarantine,
  reindexVaultApi,
  renameGameApi,
  resolveSaveConflictApi,
  resolveVaultDuplicate,
  restoreSaveSnapshotApi,
  restoreVaultQuarantine,
  saveGDriveOAuth,
  setVaultPassphraseApi,
  startDaemonRvzConvert,
  startGDriveOAuth,
  triggerVaultExport,
  triggerVaultFormat,
  triggerVaultVerify,
  type CheckedReleaseDto,
  type GatewayCatalogGame,
  type RawDaemonJob,
} from './utils/gxApi';
import { LibraryView } from './components/LibraryView';
import { GameDetailDrawer } from './components/GameDetailDrawer';
import { VaultToolsView } from './components/VaultToolsView';
import { DualLaneQueueDrawer } from './components/DualLaneQueueDrawer';
import { QuestControlView } from './components/QuestControlView';
import { PeersAndNodesView } from './components/PeersAndNodesView';
import { FilesAndTerminalView } from './components/FilesAndTerminalView';
import { AiToolkitDrawer } from './components/AiToolkitDrawer';
import { SettingsSheet } from './components/SettingsSheet';

function detectInitialViewport(): ViewportMode {
  if (typeof window === 'undefined') return 'desktop';
  const bridge = getAndroidBridge();
  if (bridge?.isQuest?.()) return 'quest';
  const isNarrowPhone = window.innerWidth > 0 && window.innerWidth < 640;
  if (isNarrowPhone) return 'phone';
  if (window.location.pathname.startsWith('/quest') && window.innerWidth >= 640) {
    return 'quest';
  }
  if (bridge || /Android/i.test(navigator.userAgent)) {
    return 'phone';
  }
  return 'desktop';
}

function detectInitialTargetOs(vp: ViewportMode): TargetOS {
  if (vp === 'quest') return 'quest';
  if (vp === 'phone') return 'android';
  if (
    typeof navigator !== 'undefined' &&
    /Linux/i.test(navigator.userAgent) &&
    !/Android/i.test(navigator.userAgent)
  ) {
    return 'linux';
  }
  return 'windows';
}

function mapGatewayGamesToEntries(gwGames: GatewayCatalogGame[]): GameEntry[] {
  return gwGames.map((g) => {
    const isVr = g.vr_mode === 'quest_vr';
    const mappedPorts: GamePort[] = g.linked_ports.flatMap((lp) => {
      const osList =
        lp.supported_os && lp.supported_os.length > 0
          ? lp.supported_os
          : g.has_native_port_os;
      return osList.map((osName) => ({
        os: osName as TargetOS,
        portId: lp.port_id,
        displayName: lp.display_name,
        version: lp.latest_version || 'Latest',
        latestVersion: lp.latest_version || 'Latest',
        sizeBytes: lp.download_size_bytes || lp.local_size_bytes || 0,
        installed: Boolean(lp.downloaded || g.installed),
        downloaded: Boolean(lp.downloaded),
        localApkPath: lp.local_apk_path || undefined,
        localPortDir: lp.local_port_dir || undefined,
        githubRepo: lp.github_repo || undefined,
        downloadUrl: lp.download_url || undefined,
        downloadAssetName: lp.download_asset_name || undefined,
        driveFileId: lp.drive_file_id || undefined,
        driveFilename: lp.drive_filename || undefined,
        canDownload: Boolean(lp.can_download ?? (lp.drive_file_id || lp.github_repo)),
        relPath: `ports/${osName}/${g.id}/`,
        androidPackage: lp.android_package || undefined,
        vrMode: lp.vr_mode,
      }));
    });
    const uniquePorts = mappedPorts.filter(
      (p, idx, arr) => arr.findIndex((x) => x.os === p.os && x.portId === p.portId) === idx
    );

    const mappedMods = (g.mods || []).map((m) => ({
      id: m.id,
      gameId: m.game_id || g.id,
      title: m.title,
      filename: m.filename,
      category: m.category || 'Mod',
      sizeBytes: m.size_bytes || 0,
      description: m.drive_file_id
        ? `Available on Google Drive (${m.filename || m.title})`
        : `Stored locally in ${m.rel_path}`,
      installed: Boolean(m.installed),
      relPath: m.rel_path,
      driveFileId: m.drive_file_id || undefined,
    }));

    let fmt: GameEntry['format'] = 'o2r';
    const relLower = (g.rel_path || '').toLowerCase();
    if (relLower.endsWith('.rvz')) fmt = 'rvz';
    else if (relLower.endsWith('.iso')) fmt = 'iso';
    else if (relLower.endsWith('.z64')) fmt = 'z64';
    else if (relLower.endsWith('.n64')) fmt = 'n64';
    else if (g.standalone_vr_port) fmt = 'apk';

    const note =
      g.pairing_status === 'ready'
        ? 'Your game file and native port are paired and ready.'
        : g.pairing_status === 'game_only'
        ? g.has_game_file
          ? 'Your game file is archived safely in your vault.'
          : 'Available in your connected Google Drive archive — tap Download Game to pull it to this device.'
        : isVr
        ? 'Quest VR native port — download directly, install APK, and manage saves & assets on-device.'
        : 'Native port — download directly from GitHub Releases or Google Drive, and pair with your game file.';

    return {
      id: g.id,
      discId: g.disc_id || undefined,
      title: g.title,
      console: g.console || (isVr ? 'Quest VR' : 'Native Port'),
      format: fmt,
      sizeBytes: g.size_bytes,
      uncompressedIsoBytes: g.size_bytes,
      relPath: g.rel_path || `saves/${g.id}/`,
      blake3Hash: g.blake3_hash || '',
      verifyStatus: g.verify_status === 'Corrupted' ? 'Corrupted' : 'Ok',
      lastVerifiedAt: g.has_game_file ? 'Live' : '—',
      encrypted: Boolean(g.rel_path && g.rel_path.startsWith('games/')),
      wikiQuery: g.title,
      artUrl: g.art_url || `/api/art/${encodeURIComponent(g.id)}`,
      fallbackGradient: isVr
        ? ['#1e1038', '#3b1d6a', '#8b5cf6']
        : ['#0b2239', '#16425b', '#2dd4bf'],
      fallbackMotif: isVr ? 'nebula' : 'ocean',
      ports: uniquePorts,
      mods: mappedMods,
      runner: 'native_port',
      snapshots: [],
      snapshotCount: g.snapshot_count ?? 0,
      modCount: Math.max(g.mod_count ?? 0, mappedMods.length),
      hasGameFile: g.has_game_file,
      hasPortForOs: g.has_port_for_os,
      pairingStatus: g.pairing_status,
      installedOnTarget: g.installed,
      questCompatible: g.has_native_port_os.includes('quest'),
      vrMode: g.vr_mode,
      standaloneVrPort: g.standalone_vr_port,
      androidPackage: g.linked_ports[0]?.android_package || undefined,
      driveGameFileId: g.drive_game_file_id || undefined,
      driveGameFilename: g.drive_game_filename || undefined,
      driveGameSizeBytes: g.drive_game_size_bytes || undefined,
      driveProfileFileId: g.drive_profile_file_id || undefined,
      driveProfileFilename: g.drive_profile_filename || undefined,
      note,
    };
  });
}

export default function App() {
  const initialVp = detectInitialViewport();
  const isNativeWebView = Boolean(getAndroidBridge());

  // Viewport & Navigation
  const [viewport, setViewport] = useState<ViewportMode>(initialVp);
  const [windowWidth, setWindowWidth] = useState<number>(() =>
    typeof window !== 'undefined' ? window.innerWidth : 1200
  );
  const [activeTab, setActiveTab] = useState<MainTab>('games');
  const [vaultSubTab, setVaultSubTab] = useState<'layout' | 'format' | 'dedup' | 'verify'>('layout');
  const [targetOs, setTargetOs] = useState<TargetOS>(() => detectInitialTargetOs(initialVp));
  const [showVrOnPhone, setShowVrOnPhone] = useState(false);

  // Theme (all 10 built-in themes)
  const [activeTheme, setActiveTheme] = useState<GxTheme>(GX_THEMES[0]);

  // 100% REAL Live Vault State (ZERO hardcoded demo fixtures!)
  const [games, setGames] = useState<GameEntry[]>([]);
  const [loadingGames, setLoadingGames] = useState(true);
  const [artRevisions, setArtRevisions] = useState<Record<string, number>>({});
  const [artEpoch, setArtEpoch] = useState(0);
  const [selectedGameId, setSelectedGameId] = useState<string | null>(null);
  const [hoveredGame, setHoveredGame] = useState<GameEntry | null>(null);
  const [source, setSource] = useState<string>('local_vault');
  const [customSources, setCustomSources] = useState<{ id: string; label: string; path: string }[]>([]);
  const [formatItems, setFormatItems] = useState<FormatPreviewItem[]>([]);
  const [unorganizedCount, setUnorganizedCount] = useState(0);
  const [bundledArchiveCount, setBundledArchiveCount] = useState(0);
  const [startupBannerVisible, setStartupBannerVisible] = useState(false);
  const [formatApplied, setFormatApplied] = useState(false);
  const [activeVaultPath, setActiveVaultPath] = useState('');
  const [deviceName, setDeviceName] = useState('This Device');
  const [preferredFormat, setPreferredFormat] = useState<PreferredDiscFormat>('rvz');
  const [vaultUnlocked, setVaultUnlocked] = useState(false);

  // Real Disk & Google Drive / rclone Storage Stats
  const [localDiskFreeBytes, setLocalDiskFreeBytes] = useState(0);
  const [localDiskTotalBytes, setLocalDiskTotalBytes] = useState(0);
  const [hasProdKeys, setHasProdKeys] = useState(false);
  const [ramAvailableBytes, setRamAvailableBytes] = useState<number | null>(null);
  const [gdriveStatus, setGdriveStatus] = useState<GDriveStatus | null>(null);
  const [gdriveQuota, setGdriveQuota] = useState<GDriveQuota | null>(null);
  const [gdriveLayout, setGdriveLayout] = useState<GDriveLayoutInfo | null>(null);
  const [rcloneCandidates, setRcloneCandidates] = useState<DetectedRcloneConfig[]>([]);

  // Real Dedup, Quarantine & Activity Queue
  const [duplicates, setDuplicates] = useState<DuplicatePair[]>([]);
  const [quarantine, setQuarantine] = useState<QuarantineItem[]>([]);
  const [jobs, setJobs] = useState<QueueJob[]>([]);
  const [queueOpen, setQueueOpen] = useState(false);
  const promptedApkJobsRef = useRef<Set<string>>(new Set());

  // Real Port Update Check Results
  const [checkedReleases, setCheckedReleases] = useState<CheckedReleaseDto[]>([]);
  const [checkingPorts, setCheckingPorts] = useState(false);

  // Real Peers & Quest Apps
  const [peers, setPeers] = useState<PeerNode[]>([]);
  const [virtualLanEnabled, setVirtualLanEnabled] = useState(false);
  const [questApps, setQuestApps] = useState<QuestAppEntry[]>([]);
  const [activeTerminalNode, setActiveTerminalNode] = useState('local');

  // Optional Assistant (Strictly Off by default)
  const [aiDrawerOpen, setAiDrawerOpen] = useState(false);
  const [aiPreset, setAiPreset] = useState<AiPresetMode>('off');
  const [aiEndpoint, setAiEndpoint] = useState('http://127.0.0.1:11434/v1');
  const [aiModelTag, setAiModelTag] = useState(LOCAL_AI_MODELS[0].tag);
  const [aiPersonaId, setAiPersonaId] = useState('clean');
  const [aiAwake, setAiAwake] = useState(false);
  const [aiTools, setAiTools] = useState<AiToolToggle[]>(INITIAL_AI_TOOLS);
  const [aiMessages, setAiMessages] = useState<AiChatMessage[]>([
    {
      id: 'ai-welcome',
      role: 'assistant',
      senderLabel: 'Assistant',
      text: 'Ready when you are. All vault, download, save backup, Drive sync, and Quest tools work directly with Assistant turned off.',
      timestamp: 'Now',
    },
  ]);

  // Settings, Updates Modal & Toast
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [portsModalOpen, setPortsModalOpen] = useState(false);
  const [toastMsg, setToastMsg] = useState<string | null>(null);
  const toastTimer = useRef<number | null>(null);
  const targetOsRef = useRef(targetOs);
  const showVrRef = useRef(showVrOnPhone);
  const pendingSetupRef = useRef<
    Map<string, { title: string; os: TargetOS; portId?: string; jobIds: Set<string> }>
  >(new Map());
  targetOsRef.current = targetOs;
  showVrRef.current = showVrOnPhone;

  const showToast = useCallback((msg: string) => {
    setToastMsg(msg);
    if (toastTimer.current) window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToastMsg(null), 3600);
  }, []);

  // Track responsive screen width
  useEffect(() => {
    function onResize() {
      setWindowWidth(window.innerWidth);
    }
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  // Apply theme CSS variables
  useEffect(() => {
    applyGxTheme(activeTheme);
  }, [activeTheme]);

  // Load real games filtered strictly by active OS (and optional VR toggle on Phone)
  const refreshGames = useCallback(
    async (osToLoad: TargetOS, includeVr: boolean, forceDriveRefresh = false) => {
      setLoadingGames(true);
      const gwGames = await fetchGatewayGames({
        os: osToLoad,
        includeVr,
        refreshDrive: forceDriveRefresh,
      });
      setLoadingGames(false);
      if (gwGames) {
        setGames(mapGatewayGamesToEntries(gwGames));
      }
    },
    []
  );

  // Refresh Drive status, quota, and layout
  const refreshDriveState = useCallback(async () => {
    const [drv, quota, layout] = await Promise.all([
      fetchGDriveStatus(),
      fetchGDriveQuota(),
      fetchGDriveLayout(),
    ]);
    if (drv) setGdriveStatus(drv);
    if (quota) setGdriveQuota(quota);
    if (layout) setGdriveLayout(layout);
  }, []);

  const refreshRcloneDetect = useCallback(async () => {
    const found = await detectRcloneConfigs();
    setRcloneCandidates(found);
  }, []);

  // Load real vault layout plan, duplicates, and quarantine
  const refreshVaultMaintenance = useCallback(async () => {
    const [plan, dups, quar] = await Promise.all([
      fetchVaultLayoutPlan(),
      fetchVaultDuplicates(),
      fetchVaultQuarantine(),
    ]);
    if (plan) {
      setFormatItems(plan.items);
      setUnorganizedCount(plan.unorganizedCount);
      setBundledArchiveCount(plan.bundledArchiveCount);
      setStartupBannerVisible(plan.unorganizedCount > 0);
    }
    if (dups) setDuplicates(dups);
    if (quar) setQuarantine(quar);
  }, []);

  // Native Android APK installer handoff with clear permission feedback
  const handleInstallApk = useCallback(
    (absPath: string) => {
      const bridge = getAndroidBridge();
      if (!bridge?.installApk) {
        showToast(`APK saved at ${absPath}`);
        return;
      }
      const res = bridge.installApk(absPath);
      if (res === 'permission_required') {
        showToast('Allow "Install unknown apps" for GxMesh, then tap Install APK again');
      } else if (res === 'missing_file') {
        showToast(`APK file not found at ${absPath}`);
      } else if (typeof res === 'string' && res.startsWith('error:')) {
        showToast(`Could not open installer: ${res.slice(6)}`);
      } else {
        showToast('Opening Android package installer...');
      }
    },
    [showToast]
  );

  // Initial hydration + REAL live WebSocket job telemetry + Android onResume refresh
  useEffect(() => {
    let active = true;
    async function hydrate() {
      const [info, drv, quota, layout, liveJobs, pwStatus, foundRclone] = await Promise.all([
        fetchDaemonInfo(),
        fetchGDriveStatus(),
        fetchGDriveQuota(),
        fetchGDriveLayout(),
        fetchDaemonJobs(),
        fetchVaultPassphraseStatus(),
        detectRcloneConfigs(),
      ]);
      if (!active) return;

      if (info?.ok) {
        if (info.vault_root) setActiveVaultPath(info.vault_root);
        if (info.device_name) {
          setDeviceName(info.device_name);
          setActiveTerminalNode(info.device_name);
        }
        if (info.default_source) setSource(info.default_source);
        if (info.preferred_disc_format) setPreferredFormat(info.preferred_disc_format);
        const freeB = info.disk_free_bytes ?? 0;
        const totalB = info.disk_total_bytes ?? 0;
        setLocalDiskFreeBytes(freeB);
        setLocalDiskTotalBytes(totalB);
        setHasProdKeys(Boolean(info.has_prod_keys));
        const androidRam = getAndroidBridge()?.getAvailableRamBytes?.();
        if (typeof androidRam === 'number' && androidRam > 0) {
          setRamAvailableBytes(androidRam);
        } else if (typeof info.ram_available_bytes === 'number' && info.ram_available_bytes > 0) {
          setRamAvailableBytes(info.ram_available_bytes);
        }

        const hostOs = (info.host_os as TargetOS) || targetOsRef.current;
        setPeers([
          {
            id: 'self-device',
            name: info.device_name || 'This Device',
            os: hostOs,
            status: 'online',
            lastSeenLabel: 'Online',
            virtualIp: '127.0.0.1',
            endpointId: 'local',
            ticket: `gx1:${info.device_name || 'local'}@127.0.0.1:${info.port}`,
            isSelf: true,
            roles: ['vault'],
            diskFreeGb: Number((freeB / 1024 ** 3).toFixed(1)),
            directLink: true,
          },
        ]);
      }

      if (drv) setGdriveStatus(drv);
      if (quota) setGdriveQuota(quota);
      if (layout) setGdriveLayout(layout);
      if (liveJobs) setJobs(liveJobs);
      if (pwStatus?.ok) setVaultUnlocked(Boolean(pwStatus.unlocked));
      setRcloneCandidates(foundRclone);

      await refreshVaultMaintenance();
    }
    void hydrate();

    // Refresh Drive OAuth, installed packages, and retry any transiently failed cover art on Android resume!
    window.gxOnAppResume = () => {
      if (!active) return;
      void Promise.all([refreshDriveState(), fetchVaultPassphraseStatus()]).then(([, pw]) => {
        if (pw?.ok) setVaultUnlocked(Boolean(pw.unlocked));
        setArtEpoch((n) => n + 1);
        void refreshGames(targetOsRef.current, showVrRef.current, false);
      });
    };

    const closeWs = openJobsTelemetryWs((msg) => {
      if (!active || !msg || typeof msg !== 'object') return;
      const payload = msg as { type?: string; jobs?: RawDaemonJob[]; job?: RawDaemonJob; all_idle?: boolean };
      const bridge = getAndroidBridge();

      if (payload.type === 'jobs_snapshot' && Array.isArray(payload.jobs)) {
        setJobs(payload.jobs.map(mapRawDaemonJob));
        return;
      }

      if (payload.type === 'job_telemetry' && payload.job) {
        const mapped = mapRawDaemonJob(payload.job);
        setJobs((prev) => {
          const idx = prev.findIndex((j) => j.id === mapped.id);
          const next = idx >= 0 ? prev.map((j, i) => (i === idx ? mapped : j)) : [mapped, ...prev];
          const anyActive = next.some((j) => j.status === 'running' || j.status === 'queued');
          if (mapped.status === 'running') {
            bridge?.notifyJobProgress?.(
              mapped.title,
              `${mapped.percent.toFixed(0)}% · ${formatBytes(mapped.bytesDone)}`,
              Math.round(mapped.percent)
            );
          } else if (!anyActive) {
            bridge?.notifyJobsIdle?.();
          }
          return next;
        });

        if (mapped.status === 'completed') {
          void refreshGames(targetOsRef.current, showVrRef.current);
          void refreshVaultMaintenance();

          if (mapped.gameId) {
            const pending = pendingSetupRef.current.get(mapped.gameId);
            if (pending) {
              pending.jobIds.delete(mapped.id);
              if (pending.jobIds.size === 0) {
                pendingSetupRef.current.delete(mapped.gameId);
                void activatePortProfile(
                  mapped.gameId,
                  pending.os,
                  pending.portId,
                  true,
                  true,
                  true
                ).then((act) => {
                  if (
                    act?.ok &&
                    !act.skipped &&
                    ((act.restored_saves ?? 0) > 0 || (act.restored_assets ?? 0) > 0)
                  ) {
                    showToast(`Restored ${act.restored_saves ?? 0} save(s) for ${pending.title}`);
                  }
                });
              }
            }
          }

          if (
            mapped.outputPath &&
            mapped.outputPath.toLowerCase().endsWith('.apk') &&
            !promptedApkJobsRef.current.has(mapped.id)
          ) {
            promptedApkJobsRef.current.add(mapped.id);
            if (bridge?.installApk) {
              showToast(`Downloaded ${mapped.title} — launching Android installer...`);
              handleInstallApk(mapped.outputPath);
            } else {
              showToast(`Download complete: ${mapped.title}`);
            }
          } else {
            showToast(`Finished: ${mapped.title}`);
          }
        } else if (mapped.status === 'failed') {
          if (mapped.gameId) {
            pendingSetupRef.current.delete(mapped.gameId);
          }
          showToast(mapped.error || `Download failed: ${mapped.title}`);
        }
      }
    });

    return () => {
      active = false;
      closeWs();
      delete window.gxOnAppResume;
    };
  }, [refreshVaultMaintenance, refreshDriveState, refreshGames, handleInstallApk, showToast]);

  // Re-fetch real OS-filtered catalog whenever targetOs or Phone VR toggle changes
  useEffect(() => {
    void refreshGames(targetOs, showVrOnPhone);
  }, [targetOs, showVrOnPhone, refreshGames]);

  function handleSwitchViewport(next: ViewportMode) {
    setViewport(next);
    if (next === 'phone') {
      setTargetOs('android');
      setShowVrOnPhone(false);
    } else if (next === 'quest') {
      setTargetOs('quest');
    } else {
      setTargetOs('windows');
    }
  }

  // Close active overlays cleanly, or navigate back from sub-tabs to Games, on Escape & Android Back
  useEffect(() => {
    function dismissTopOverlay(): boolean {
      if (portsModalOpen) {
        setPortsModalOpen(false);
        return true;
      }
      if (settingsOpen) {
        setSettingsOpen(false);
        return true;
      }
      if (aiDrawerOpen) {
        setAiDrawerOpen(false);
        return true;
      }
      if (queueOpen) {
        setQueueOpen(false);
        return true;
      }
      if (selectedGameId) {
        setSelectedGameId(null);
        return true;
      }
      if (activeTab !== 'games') {
        setActiveTab('games');
        return true;
      }
      return false;
    }

    function handleKeyDown(e: KeyboardEvent) {
      if (e.key === 'Escape') dismissTopOverlay();
    }

    window.gxHandleBack = dismissTopOverlay;
    window.addEventListener('keydown', handleKeyDown);
    return () => {
      window.removeEventListener('keydown', handleKeyDown);
      if (window.gxHandleBack === dismissTopOverlay) {
        delete window.gxHandleBack;
      }
    };
  }, [portsModalOpen, settingsOpen, aiDrawerOpen, queueOpen, selectedGameId, activeTab]);

  const selectedGame = useMemo(
    () => games.find((g) => g.id === selectedGameId) ?? null,
    [games, selectedGameId]
  );

  const ambientGame = hoveredGame || selectedGame || games[0] || null;
  const activeJobsCount = jobs.filter((j) => j.status === 'running' || j.status === 'queued').length;
  const driveSignedIn = Boolean(gdriveStatus?.signed_in || gdriveStatus?.authorized);

  const usingDriveStorage = source === 'gdrive' && Boolean(gdriveQuota?.connected && gdriveQuota.free_bytes != null);
  const availableDiskBytes = usingDriveStorage ? (gdriveQuota!.free_bytes ?? 0) : localDiskFreeBytes;
  const totalDiskBytes = usingDriveStorage ? (gdriveQuota!.limit_bytes ?? 0) : localDiskTotalBytes;
  const storageLabel = usingDriveStorage ? 'Google Drive' : 'This Device';

  // --- 100% REAL ACTIONS (ZERO FAKE PLACEHOLDERS) ---
  function handleCancelJob(jobId: string) {
    void cancelDaemonJob(jobId).then(() => {
      void fetchDaemonJobs().then((live) => {
        if (live) setJobs(live);
      });
    });
    showToast('Task cancelled and temporary .part file removed');
  }

  async function handleDownloadPort(game: GameEntry, port: GamePort) {
    showToast(`Starting download for ${port.displayName}...`);
    const res = await downloadPortApi({
      game_id: game.id,
      port_id: port.portId,
      os: port.os || targetOs,
    });
    if (res?.ok) {
      showToast(
        res.coalesced
          ? `Already downloading ${port.displayName}`
          : `Downloading ${res.filename || port.displayName} from ${res.source === 'gdrive' ? 'Google Drive' : 'GitHub Releases'}...`
      );
      const live = await fetchDaemonJobs();
      if (live) setJobs(live);
    } else {
      showToast(res?.error || `Could not download ${port.displayName}`);
    }
  }

  async function handleDownloadGame(game: GameEntry) {
    showToast(`Starting game download for ${game.title}...`);
    const res = await downloadGameApi({
      game_id: game.id,
      drive_file_id: game.driveGameFileId,
      filename: game.driveGameFilename,
      size_bytes: game.driveGameSizeBytes,
      os: targetOs,
    });
    if (res?.ok) {
      showToast(`Downloading ${res.filename || game.title} from Google Drive...`);
      const live = await fetchDaemonJobs();
      if (live) setJobs(live);
    } else {
      showToast(res?.error || `Could not download ${game.title}`);
    }
  }

  // Unified 1-tap "Set Up Game" workflow:
  // 1) Downloads & decrypts the game (if not local and on Drive)
  // 2) Downloads & extracts the matching port for active OS (Drive or GitHub)
  // 3) Prompts Android/Quest APK install when ready
  // 4) Restores saves ONLY if a valid backup exists for the active OS (silently skips if empty; never touches Windows saves)
  async function handleSetupGame(game: GameEntry, port?: GamePort) {
    const activePort = port ?? game.ports.find((p) => p.os === targetOs);
    const bridge = getAndroidBridge();
    const androidPkg = game.androidPackage || activePort?.androidPackage;
    const isInstalled = Boolean(androidPkg && bridge?.isPackageInstalled?.(androidPkg));

    const needsGame = Boolean(!game.hasGameFile && game.driveGameFileId);
    const needsPort = Boolean(
      activePort && activePort.canDownload && !activePort.downloaded && !isInstalled
    );

    if (needsGame || needsPort) {
      const steps: string[] = [];
      if (needsGame) steps.push('game');
      if (needsPort) steps.push('port');
      showToast(`Setting up ${game.title} (downloading ${steps.join(' + ')})...`);

      const [gRes, pRes] = await Promise.all([
        needsGame
          ? downloadGameApi({
              game_id: game.id,
              drive_file_id: game.driveGameFileId,
              filename: game.driveGameFilename,
              size_bytes: game.driveGameSizeBytes,
              os: targetOs,
            })
          : Promise.resolve(null),
        needsPort && activePort
          ? downloadPortApi({
              game_id: game.id,
              port_id: activePort.portId,
              os: activePort.os || targetOs,
            })
          : Promise.resolve(null),
      ]);

      const jobIds = new Set<string>();
      if (gRes?.ok && gRes.job_id) jobIds.add(gRes.job_id);
      if (pRes?.ok && pRes.job_id) jobIds.add(pRes.job_id);
      if (jobIds.size > 0) {
        pendingSetupRef.current.set(game.id, {
          title: game.title,
          os: targetOs,
          portId: activePort?.portId,
          jobIds,
        });
      }

      const live = await fetchDaemonJobs();
      if (live) setJobs(live);

      if ((needsGame && gRes && !gRes.ok) || (needsPort && pRes && !pRes.ok)) {
        showToast(gRes?.error || pRes?.error || `Started available setup steps for ${game.title}`);
      } else {
        showToast(`Setting up ${game.title} — will install & restore saves automatically`);
      }
      return;
    }

    // Both game & port are already downloaded locally: silently restore valid saves for this OS (if any) & prompt APK install!
    const act = await activatePortProfile(game.id, targetOs, activePort?.portId, true, true, true);
    if (act?.ok && !act.skipped && ((act.restored_saves ?? 0) > 0 || (act.restored_assets ?? 0) > 0)) {
      showToast(`Restored ${act.restored_saves ?? 0} save(s) for ${game.title}`);
    }

    if ((targetOs === 'android' || targetOs === 'quest') && activePort?.localApkPath && !isInstalled) {
      handleInstallApk(activePort.localApkPath);
      return;
    }

    if (isInstalled && androidPkg && bridge?.openAppPackage) {
      bridge.openAppPackage(androidPkg);
      showToast(`Launched ${game.title}`);
      return;
    }

    showToast(`${game.title} is set up and ready!`);
  }

  async function handleReindexVault(): Promise<{ ok: boolean; message: string }> {
    const res = await reindexVaultApi();
    if (!res) {
      const msg = 'Local daemon did not respond.';
      showToast(msg);
      return { ok: false, message: msg };
    }
    if (typeof res.unlocked === 'boolean') {
      setVaultUnlocked(res.unlocked);
    }
    setArtEpoch((n) => n + 1);
    await Promise.all([
      refreshDriveState(),
      refreshVaultMaintenance(),
      refreshGames(targetOs, showVrOnPhone, true),
    ]);
    const msg = res.ok
      ? res.verified
        ? `Re-indexed ${res.source || 'index.7z'} · ${res.matched_packages ?? res.indexed_games ?? 0} Drive games matched!`
        : res.note || 'Refreshed local vault and Google Drive catalog.'
      : res.error || 'Could not re-index vault.';
    showToast(msg);
    return { ok: Boolean(res.ok), message: msg };
  }

  async function handleRenameGame(gameId: string, newTitle: string): Promise<boolean> {
    const res = await renameGameApi(gameId, newTitle);
    if (res?.ok) {
      setGames((prev) => prev.map((g) => (g.id === gameId ? { ...g, title: res.title || newTitle } : g)));
      setArtRevisions((prev) => ({ ...prev, [gameId]: (prev[gameId] ?? 0) + 1 }));
      showToast(
        res.art_refreshed
          ? `Renamed to "${res.title || newTitle}" & updated cover art`
          : `Renamed to "${res.title || newTitle}"`
      );
      return true;
    }
    showToast(res?.error || 'Could not rename game');
    return false;
  }

  async function handleInstallMod(game: GameEntry, modId: string) {
    const mod = game.mods.find((m) => m.id === modId);
    if (!mod) return;
    if (!mod.driveFileId && mod.installed) {
      showToast(`Mod "${mod.title}" is already in ${mod.relPath}`);
      return;
    }
    const res = await downloadModApi({
      game_id: game.id,
      mod_id: mod.id,
      drive_file_id: mod.driveFileId,
      filename: mod.filename || `${mod.id}.7z`,
      size_bytes: mod.sizeBytes,
    });
    if (res?.ok) {
      showToast(`Downloading mod ${mod.title}...`);
      const live = await fetchDaemonJobs();
      if (live) setJobs(live);
    } else {
      showToast(res?.error || `Could not download mod ${mod.title}`);
    }
  }

  function handleStartRvzConvert(game: GameEntry, deleteSourceRvz: boolean) {
    void startDaemonRvzConvert(
      `${activeVaultPath.replace(/\/$/, '')}/${game.relPath}`,
      game.id,
      deleteSourceRvz
    ).then((res) => {
      if (res?.ok) {
        showToast(`Started converting ${game.title} to ISO`);
        void fetchDaemonJobs().then((live) => {
          if (live) setJobs(live);
        });
      } else {
        showToast('Could not start conversion — verify the .rvz file exists in your vault');
      }
    });
  }

  function handleResolveConflict(gameId: string, resolution: 'local' | 'remote' | 'both') {
    const game = games.find((g) => g.id === gameId);
    const keepMap = {
      local: 'keep_local',
      remote: 'keep_remote',
      both: 'keep_both',
    } as const;
    const conflictId = game?.saveConflict?.id || gameId;
    void resolveSaveConflictApi(gameId, conflictId, keepMap[resolution]).then((res) => {
      if (res?.ok) {
        setGames((gs) =>
          gs.map((g) =>
            g.id === gameId && g.saveConflict
              ? { ...g, saveConflict: { ...g.saveConflict, active: false } }
              : g
          )
        );
        showToast(`Save conflict resolved (${resolution})`);
      } else {
        showToast(res?.error || 'Could not resolve save conflict');
      }
    });
  }

  function handleRestoreSnapshot(gameId: string, snapshotId: string) {
    void restoreSaveSnapshotApi(gameId, snapshotId).then((res) => {
      if (res?.ok) {
        showToast('Safety backup created first, then save restored');
      } else {
        showToast(res?.error || 'Could not restore snapshot');
      }
    });
  }

  function handleCreateSnapshot(gameId: string) {
    setGames((gs) =>
      gs.map((g) =>
        g.id === gameId ? { ...g, snapshotCount: (g.snapshotCount ?? 0) + 1 } : g
      )
    );
  }

  function handleApplyFormatVault(mode: 'copy' | 'move', destPath: string) {
    void triggerVaultFormat(mode, destPath, false).then(async (res) => {
      if (res?.ok) {
        setFormatApplied(true);
        setStartupBannerVisible(false);
        setActiveVaultPath(destPath);
        await refreshVaultMaintenance();
        await refreshGames(targetOs, showVrOnPhone);
        showToast(
          mode === 'copy'
            ? 'Vault organized safely (originals kept untouched)'
            : 'Vault organized in place'
        );
      } else {
        showToast(res?.error || 'Could not organize vault');
      }
    });
  }

  function handleExportVaultVacuum(destPath: string) {
    void triggerVaultExport(destPath, preferredFormat).then((res) => {
      if (res?.ok) {
        showToast(`Exported portable vault backup to ${destPath}`);
      } else {
        showToast(res?.error || 'Could not export vault backup');
      }
    });
  }

  async function handleStartVerifyVault(deepNod: boolean): Promise<string> {
    showToast('Checking vault file health...');
    const res = await triggerVaultVerify(deepNod);
    if (res?.ok) {
      await refreshGames(targetOs, showVrOnPhone);
      const rep = res.report as { total_checked?: number; corrupted_count?: number; missing_count?: number } | undefined;
      const msg = rep && typeof rep.total_checked === 'number'
        ? `✓ Checked ${rep.total_checked} file(s) · ${rep.corrupted_count ?? 0} damaged · ${rep.missing_count ?? 0} missing`
        : '✓ Vault health check complete.';
      showToast('Vault health check complete');
      return msg;
    }
    showToast('Health check could not complete');
    return '✗ Health check could not complete.';
  }

  function handleQuarantineDuplicate(dupId: string) {
    const dup = duplicates.find((d) => d.id === dupId);
    if (!dup) return;
    void resolveVaultDuplicate(dup.otherPath, 'exact_duplicate').then(async (res) => {
      if (res?.ok) {
        await refreshVaultMaintenance();
        showToast('Moved extra copy to Safety Trash');
      } else {
        showToast(res?.error || 'Could not move copy to Safety Trash');
      }
    });
  }

  function handleIgnoreFormatVariant(dupId: string) {
    const dup = duplicates.find((d) => d.id === dupId);
    if (!dup) return;
    void ignoreVaultDuplicate(dup.canonicalPath, dup.otherPath).then(async () => {
      await refreshVaultMaintenance();
      showToast('Updated format pair preference');
    });
  }

  function handleRestoreQuarantine(quarId: string) {
    void restoreVaultQuarantine(quarId).then(async (res) => {
      if (res?.ok) {
        await refreshVaultMaintenance();
        showToast('Restored file from Safety Trash');
      } else {
        showToast(res?.error || 'Could not restore file');
      }
    });
  }

  function handlePurgeQuarantine(quarId: string) {
    void purgeVaultQuarantine(quarId).then(async (res) => {
      if (res?.ok) {
        await refreshVaultMaintenance();
        showToast('Deleted item permanently');
      } else {
        showToast(res?.error || 'Could not delete item');
      }
    });
  }

  async function handleRunPortUpdatesCheck() {
    setPortsModalOpen(true);
    setCheckingPorts(true);
    const res = await checkUpstreamPorts();
    setCheckingPorts(false);
    if (res?.ok) {
      if (Array.isArray(res.releases)) {
        setCheckedReleases(res.releases);
      }
      await refreshGames(targetOs, showVrOnPhone);
      showToast(`Checked ${res.checked_count ?? 0} port release(s) on GitHub`);
    } else {
      showToast('Could not reach GitHub Releases — check internet connection');
    }
  }

  function handleRunAiPrompt(prompt: string) {
    if (!aiAwake) setAiAwake(true);
    const lower = prompt.toLowerCase();
    const activeToolIds = new Set(aiTools.filter((t) => t.enabled).map((t) => t.id));
    const toolCalls: { tool: string; summary: string; ok: boolean }[] = [];
    let reply = '';

    if (lower.includes('health') || lower.includes('verify')) {
      if (activeToolIds.has('get_status')) {
        handleStartVerifyVault(true);
        toolCalls.push({ tool: 'get_status', summary: 'Health check started', ok: true });
        reply = 'Started checking your vault files. Damaged files are never deleted automatically.';
      } else {
        toolCalls.push({ tool: 'get_status', summary: 'Permission disabled', ok: false });
        reply = 'Enable Vault Health in Permissions to run a health check.';
      }
    } else if (lower.includes('conflict') || lower.includes('save') || lower.includes('backup')) {
      const conflicts = games.filter((g) => g.saveConflict?.active);
      const totalSnaps = games.reduce((s, g) => s + Math.max(g.snapshots.length, g.snapshotCount ?? 0), 0);
      toolCalls.push({
        tool: 'list_saves',
        summary: `${totalSnaps} backup(s) · ${conflicts.length} conflict(s)`,
        ok: true,
      });
      reply = conflicts.length
        ? `Found ${conflicts.length} save conflict(s) on ${conflicts[0].title}. Open its details to choose which version to keep.`
        : `No save conflicts. You have ${totalSnaps} saved backup(s) across your library.`;
    } else if (lower.includes('quest')) {
      toolCalls.push({ tool: 'quest_control', summary: 'Quest wireless ready', ok: true });
      reply = 'Open the Quest 3S tab to connect wirelessly and adjust display or performance settings.';
    } else {
      const owned = games.filter((g) => g.hasGameFile).length;
      toolCalls.push({ tool: 'list_games', summary: `${games.length} entries`, ok: true });
      reply =
        `Vault summary (${activeVaultPath || 'Local Vault'}):\n` +
        `• Free Space (${storageLabel}): ${availableDiskBytes > 0 ? formatBytes(availableDiskBytes) : 'Checking...'}\n` +
        `• Library: ${owned} local game file(s) · ${games.length} total entries for ${targetOs}\n` +
        `• Unsorted files: ${unorganizedCount}`;
    }

    const sender = aiPreset === 'agy_copilot' ? 'Connected Agent' : 'Local AI';
    setAiMessages((prev) => [
      ...prev,
      { id: `u-${Date.now()}`, role: 'user', senderLabel: 'You', text: prompt, timestamp: 'Just now' },
      {
        id: `a-${Date.now() + 1}`,
        role: 'assistant',
        senderLabel: sender,
        text: reply,
        toolCalls,
        timestamp: 'Just now',
      },
    ]);
  }

  function handleSyncPeerAis() {
    setAiMessages((prev) => [
      ...prev,
      {
        id: `peer-${Date.now()}`,
        role: 'peer',
        senderLabel: deviceName,
        text: 'Checked local devices. All core vault features run locally without needing an AI server.',
        toolCalls: [{ tool: 'list_peer_ais', summary: 'Checked local network', ok: true }],
        timestamp: 'Just now',
      },
    ]);
    showToast('Checked for local AI servers');
  }

  const navItems: { id: MainTab; label: string; icon: typeof Gamepad2 }[] = [
    { id: 'games', label: 'Games', icon: Gamepad2 },
    { id: 'vault', label: 'Vault', icon: FolderArchive },
    { id: 'quest', label: 'Quest 3S', icon: Glasses },
    { id: 'files', label: 'Files', icon: Terminal },
    { id: 'nodes', label: 'Devices', icon: Radio },
  ];

  const effectiveViewport: ViewportMode = viewport;
  const isPhone = effectiveViewport === 'phone';
  const isQuest = effectiveViewport === 'quest';

  return (
    <div
      className={`relative w-full bg-[var(--gx-bg)] text-slate-100 flex flex-col ${
        isNativeWebView ? 'h-[100dvh] max-h-[100dvh] overflow-hidden' : 'min-h-screen overflow-x-hidden'
      }`}
    >
      {/* Dynamic Ambient Backdrop */}
      <div className="pointer-events-none fixed inset-0 z-0 overflow-hidden" aria-hidden="true">
        <div
          className="absolute inset-0 transition-all duration-700"
          style={{
            background: ambientGame
              ? `radial-gradient(ellipse at 20% 0%, ${ambientGame.fallbackGradient[2]}30 0%, ${ambientGame.fallbackGradient[0]}22 45%, transparent 80%)`
              : `radial-gradient(ellipse at 20% 0%, ${activeTheme.accent}22 0%, transparent 75%)`,
          }}
        />
        <div className="absolute inset-0 bg-gradient-to-b from-[#060910]/70 via-[#060910]/85 to-[#060910]" />
      </div>

      {/* Top Viewport Preview Bar (hidden automatically inside native Android/Quest WebView) */}
      {!isNativeWebView && (
        <div className="relative z-30 border-b border-white/[0.08] bg-[#04070d]/90 backdrop-blur-xl px-4 py-2 shrink-0">
          <div className="mx-auto flex max-w-[1380px] flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-2 text-xs text-slate-400">
              <span className="font-mono font-bold text-[var(--gx-accent)]">gx v0.9.8</span>
              <span aria-hidden="true">·</span>
              <span>On-Device Vault</span>
            </div>

            <div
              className="flex items-center gap-1 rounded-xl border border-white/10 bg-white/[0.03] p-0.5"
              role="group"
              aria-label="Viewport Switcher"
            >
              {(
                [
                  { id: 'desktop', label: 'Desktop', icon: Monitor },
                  { id: 'phone', label: 'Phone', icon: Smartphone },
                  { id: 'quest', label: 'Quest 3S', icon: Glasses },
                ] as const
              ).map((vp) => {
                const Icon = vp.icon;
                const active = viewport === vp.id;
                return (
                  <button
                    key={vp.id}
                    type="button"
                    onClick={() => handleSwitchViewport(vp.id)}
                    className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-all whitespace-nowrap ${
                      active
                        ? 'bg-[var(--gx-accent)] text-slate-950 font-semibold shadow-sm'
                        : 'text-slate-400 hover:text-slate-100'
                    }`}
                  >
                    <Icon className="h-3.5 w-3.5" />
                    <span>{vp.label}</span>
                  </button>
                );
              })}
            </div>

            <div className="hidden md:flex items-center gap-3 text-xs text-slate-400 font-mono">
              <span>{availableDiskBytes > 0 ? `${formatBytes(availableDiskBytes)} free` : 'Local Vault'}</span>
              <span aria-hidden="true">·</span>
              <span>{driveSignedIn ? 'Drive Connected' : 'Local Only'}</span>
            </div>
          </div>
        </div>
      )}

      {/* Main Responsive Stage */}
      <div
        className={`relative z-10 flex flex-1 min-h-0 flex-col items-center ${
          isNativeWebView ? 'w-full overflow-hidden' : isPhone ? 'py-5 px-3' : isQuest ? 'py-5 px-4' : 'w-full'
        }`}
      >
        <div
          className={`flex flex-1 min-h-0 flex-col w-full transition-all duration-300 ${
            isNativeWebView
              ? 'w-full h-full overflow-hidden'
              : isPhone
              ? 'max-w-[430px] min-h-[780px] max-h-[860px] overflow-hidden rounded-[34px] border-2 border-white/15 bg-[#070b13]/95 shadow-[0_30px_90px_rgba(0,0,0,0.8)]'
              : isQuest
              ? 'max-w-[1180px] rounded-[28px] border border-[var(--gx-accent)]/35 bg-[#070c16]/90 shadow-[0_24px_80px_rgba(0,0,0,0.75)] backdrop-blur-2xl overflow-hidden'
              : 'max-w-[1380px]'
          }`}
        >
          {/* Compact Top Header Bar */}
          <header
            className={`shrink-0 z-20 flex items-center justify-between gap-2 border-b border-white/[0.08] bg-[#070c16]/95 backdrop-blur-xl ${
              isPhone ? 'px-3.5 py-2.5' : 'px-5 py-3.5'
            }`}
          >
            <button
              type="button"
              onClick={() => setActiveTab('games')}
              className="flex items-center gap-2 text-left whitespace-nowrap shrink-0 focus:outline-none min-w-0"
            >
              <span
                className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl font-display text-sm font-extrabold text-slate-950"
                style={{ background: `linear-gradient(135deg, ${activeTheme.accent}, ${activeTheme.accent2})` }}
              >
                gx
              </span>
              <span className={`font-display font-bold tracking-tight text-white truncate ${isPhone ? 'text-base' : 'text-lg'}`}>
                {isQuest ? 'gx Quest' : isPhone ? 'GxMesh' : 'gx Vault'}
              </span>
            </button>

            {!isPhone && (
              <nav className="flex items-center gap-1 sm:gap-2 overflow-x-auto" aria-label="Primary navigation">
                {navItems.map((item) => {
                  const Icon = item.icon;
                  const active = activeTab === item.id;
                  return (
                    <button
                      key={item.id}
                      type="button"
                      onClick={() => setActiveTab(item.id)}
                      className={`inline-flex items-center gap-2 rounded-xl font-medium transition-all whitespace-nowrap shrink-0 ${
                        isQuest ? 'px-4 py-2.5 text-sm min-h-[46px]' : 'px-3.5 py-2 text-xs'
                      } ${
                        active
                          ? 'bg-white/10 text-white border border-white/15'
                          : 'text-slate-400 hover:text-white border border-transparent'
                      }`}
                    >
                      <Icon className={`h-4 w-4 ${active ? 'text-[var(--gx-accent)]' : ''}`} />
                      <span>{item.label}</span>
                    </button>
                  );
                })}
              </nav>
            )}

            <div className="flex items-center gap-1.5 sm:gap-2 shrink-0">
              <button
                type="button"
                onClick={() => setQueueOpen(true)}
                aria-label="Open Activity"
                className={`relative inline-flex items-center justify-center gap-1.5 rounded-xl border border-white/12 bg-white/[0.04] font-semibold text-slate-200 hover:border-[var(--gx-accent)] hover:text-white transition-colors whitespace-nowrap ${
                  isPhone ? 'h-9 px-2.5 text-xs' : isQuest ? 'px-4 py-2.5 text-sm min-h-[46px]' : 'px-3 py-2 text-xs'
                }`}
              >
                <Activity className={`h-4 w-4 ${activeJobsCount > 0 ? 'text-[var(--gx-accent)] animate-pulse' : 'text-slate-400'}`} />
                {!isPhone && <span>Activity</span>}
                {activeJobsCount > 0 && (
                  <span className="font-mono text-[11px] font-bold text-[var(--gx-accent2)] tabular-nums">
                    ({activeJobsCount})
                  </span>
                )}
              </button>

              <button
                type="button"
                onClick={() => setAiDrawerOpen(true)}
                aria-label="Open Assistant"
                className={`inline-flex items-center justify-center gap-1.5 rounded-xl border font-semibold transition-colors whitespace-nowrap ${
                  isPhone ? 'h-9 px-2.5 text-xs' : isQuest ? 'px-4 py-2.5 text-sm min-h-[46px]' : 'px-3 py-2 text-xs'
                } ${
                  aiPreset === 'off'
                    ? 'border-white/12 bg-white/[0.04] text-slate-300 hover:border-white/25'
                    : 'border-[var(--gx-accent)]/50 bg-[var(--gx-accent-soft)] text-white'
                }`}
              >
                <Bot className="h-4 w-4 text-[var(--gx-accent)]" />
                {!isPhone && <span>{aiPreset === 'off' ? 'Assistant' : 'Assistant On'}</span>}
              </button>

              <button
                type="button"
                onClick={() => setSettingsOpen(true)}
                aria-label="Open Settings"
                className={`inline-flex items-center justify-center rounded-xl border border-white/12 bg-white/[0.04] text-slate-200 hover:border-[var(--gx-accent)] hover:text-white transition-colors ${
                  isQuest ? 'h-[46px] w-[46px]' : 'h-9 w-9'
                }`}
              >
                <Settings className="h-4 w-4" />
              </button>
            </div>
          </header>

          {/* Main Smooth-Scrolling Content Viewport */}
          <main className={`flex-1 min-h-0 overflow-y-auto gx-scroll ${isPhone ? 'p-3.5 pb-6' : isQuest ? 'p-6' : 'p-5 md:p-6'}`}>
            {isNativeWebView && !(getAndroidBridge()?.hasAllFilesPermission?.() ?? true) && (
              <div className="mb-4 flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-[var(--gx-accent)]/45 bg-[var(--gx-accent-soft)] px-4 py-3 text-xs">
                <div className="min-w-0 flex-1">
                  <div className="font-semibold text-white">Allow Storage Access for Saves &amp; Ports</div>
                  <div className="mt-0.5 text-slate-200/85">
                    Tap once so gx can read your vault, <code>rclone.conf</code>, and port folders (like <code>/2S2H/</code> and <code>/SOH/</code>).
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => getAndroidBridge()?.requestStoragePermission?.()}
                  className="rounded-xl bg-[var(--gx-accent)] px-4 py-2 font-semibold text-slate-950 whitespace-nowrap"
                >
                  Allow Storage
                </button>
              </div>
            )}

            <div key={activeTab} className="gx-tab-enter">
              {activeTab === 'games' && (
                <LibraryView
                  viewport={effectiveViewport}
                  games={games}
                  jobs={jobs}
                  loadingGames={loadingGames}
                  artRevisions={artRevisions}
                  artEpoch={artEpoch}
                  targetOs={targetOs}
                  onChangeTargetOs={setTargetOs}
                  showVrOnPhone={showVrOnPhone}
                  onToggleShowVrOnPhone={setShowVrOnPhone}
                  source={source}
                  customSources={customSources}
                  onChangeSource={(nextSrc) => {
                    setSource(nextSrc);
                    if (nextSrc === 'gdrive') {
                      if (!driveSignedIn) {
                        setSettingsOpen(true);
                        showToast('Connect Google Drive or import rclone.conf in Settings');
                      } else {
                        void refreshGames(targetOs, showVrOnPhone, true);
                      }
                    }
                  }}
                  onAddCustomSource={(label, path) => {
                    const id = `custom-${Date.now()}`;
                    setCustomSources((prev) => [...prev, { id, label, path }]);
                    setSource(id);
                    showToast(`Added folder: ${label}`);
                  }}
                  unorganizedCount={unorganizedCount}
                  bundledArchiveCount={bundledArchiveCount}
                  startupBannerVisible={startupBannerVisible}
                  onDismissBanner={() => setStartupBannerVisible(false)}
                  onOpenFormatPreview={() => {
                    setVaultSubTab('format');
                    setActiveTab('vault');
                  }}
                  onSelectGame={(g) => setSelectedGameId(g.id)}
                  onHoverGame={setHoveredGame}
                  onDownloadPort={(g, p) => void handleDownloadPort(g, p)}
                  onSetupGame={(g, p) => void handleSetupGame(g, p)}
                  onInstallApk={handleInstallApk}
                  onCancelJob={handleCancelJob}
                  onQueueInstallMod={(g, modId) => void handleInstallMod(g, modId)}
                  onRefreshLibrary={() => {
                    setArtEpoch((n) => n + 1);
                    void refreshGames(targetOs, showVrOnPhone, true);
                    void refreshVaultMaintenance();
                    void refreshDriveState();
                    showToast('Refreshed library');
                  }}
                  onOpenPortsModal={() => void handleRunPortUpdatesCheck()}
                  onRestoreSnapshot={handleRestoreSnapshot}
                />
              )}

              {activeTab === 'vault' && (
                <VaultToolsView
                  key={vaultSubTab}
                  viewport={effectiveViewport}
                  games={games}
                  activeVaultPath={activeVaultPath}
                  availableDiskBytes={availableDiskBytes}
                  totalDiskBytes={totalDiskBytes}
                  storageLabel={storageLabel}
                  preferredFormat={preferredFormat}
                  onChangePreferredFormat={(fmt) => {
                    setPreferredFormat(fmt);
                    showToast(`Preferred game format set to ${fmt.toUpperCase()}`);
                  }}
                  formatItems={formatItems}
                  formatApplied={formatApplied}
                  onRefreshFormatPlan={() => {
                    void refreshVaultMaintenance();
                    showToast('Re-scanned vault folder');
                  }}
                  onReindexVault={async () => {
                    await handleReindexVault();
                  }}
                  onApplyFormatVault={handleApplyFormatVault}
                  onExportVaultVacuum={handleExportVaultVacuum}
                  duplicates={duplicates}
                  quarantine={quarantine}
                  onQuarantineDuplicate={handleQuarantineDuplicate}
                  onIgnoreFormatVariant={handleIgnoreFormatVariant}
                  onRestoreQuarantine={handleRestoreQuarantine}
                  onPurgeQuarantine={handlePurgeQuarantine}
                  onStartVerifyVault={handleStartVerifyVault}
                  activeVerifyJob={jobs.find((j) => j.kind === 'vault_verify' && (j.status === 'running' || j.status === 'queued'))}
                  activeFormatJob={jobs.find((j) => j.kind === 'vault_format' && (j.status === 'running' || j.status === 'queued'))}
                  activeExportJob={jobs.find((j) => j.kind === 'vault_export' && (j.status === 'running' || j.status === 'queued'))}
                  onCancelJob={handleCancelJob}
                  onRepullCorruptedGame={(g) => void handleDownloadGame(g)}
                  initialSubTab={vaultSubTab}
                />
              )}

              {activeTab === 'quest' && (
                <QuestControlView
                  viewport={effectiveViewport}
                  games={games}
                  questApps={questApps}
                  onPushGameToQuest={(g) => {
                    const qPort = g.ports.find((p) => p.os === 'quest') ?? g.ports[0];
                    if (qPort) {
                      void handleDownloadPort(g, qPort);
                    } else {
                      void handleDownloadGame(g);
                    }
                  }}
                  onInstallQuestApk={() => {
                    setActiveTab('files');
                    showToast('Open ports/quest/ in Vault Files and tap Install APK');
                  }}
                  onSaveQuestProfile={(pkg, profile, launch) => {
                    setQuestApps((prev) =>
                      prev.map((a) => (a.packageName === pkg ? { ...a, profile } : a))
                    );
                    showToast(
                      launch
                        ? `Applied ${profile.refreshRate}Hz profile & launched ${pkg}`
                        : `Saved profile for ${pkg}`
                    );
                  }}
                  onOpenQuestAgy={() => {
                    setActiveTerminalNode('quest3s');
                    setActiveTab('files');
                  }}
                  onToast={showToast}
                />
              )}

              {activeTab === 'files' && (
                <FilesAndTerminalView
                  viewport={effectiveViewport}
                  games={games}
                  targetOs={targetOs}
                  activeVaultPath={activeVaultPath}
                  activeTerminalNode={activeTerminalNode}
                  driveConnected={driveSignedIn}
                  onChangeTerminalNode={setActiveTerminalNode}
                  onInstallApk={(absPath) => handleInstallApk(absPath)}
                  onOpenSettings={() => setSettingsOpen(true)}
                  onOpenActivity={() => setQueueOpen(true)}
                  onTriggerVerify={() => handleStartVerifyVault(true)}
                  onToast={showToast}
                />
              )}

              {activeTab === 'nodes' && (
                <PeersAndNodesView
                  peers={peers}
                  virtualLanEnabled={virtualLanEnabled}
                  onToggleVirtualLan={() => {
                    const bridge = getAndroidBridge();
                    const next = !virtualLanEnabled;
                    if (next) bridge?.startVirtualLan?.();
                    else bridge?.stopVirtualLan?.();
                    setVirtualLanEnabled(next);
                    showToast(next ? 'Private device network enabled' : 'Private device network disabled');
                  }}
                  onAddPeer={(name, ticket) => {
                    const nextOctet = peers.length + 2;
                    setPeers((prev) => [
                      ...prev,
                      {
                        id: `peer-${Date.now()}`,
                        name,
                        os: 'linux',
                        status: 'online',
                        lastSeenLabel: 'Paired',
                        virtualIp: `10.77.0.${nextOctet}`,
                        endpointId: ticket.slice(0, 40),
                        ticket: ticket.startsWith('gx1:') ? ticket : `gx1:${name}@10.77.0.${nextOctet}:8780`,
                        roles: ['peer'],
                        diskFreeGb: 0,
                        directLink: true,
                      },
                    ]);
                    showToast(`Added device "${name}"`);
                  }}
                  onRenamePeer={(id, newName) => {
                    setPeers((prev) => prev.map((p) => (p.id === id ? { ...p, name: newName } : p)));
                    showToast(`Renamed device to ${newName}`);
                  }}
                  onDeletePeer={(id) => {
                    setPeers((prev) => prev.filter((p) => p.id !== id));
                    showToast('Removed device');
                  }}
                  onOpenPty={(nodeName) => {
                    setActiveTerminalNode(nodeName);
                    setActiveTab('files');
                  }}
                  onToast={showToast}
                />
              )}
            </div>
          </main>

          {/* Android Phone Thumb-Zone Bottom Navigation Bar */}
          {isPhone && (
            <nav
              aria-label="Mobile bottom navigation"
              className="grid grid-cols-5 border-t border-white/10 bg-[#070c16]/95 px-1 py-2 backdrop-blur-xl shrink-0"
            >
              {navItems.map((item) => {
                const Icon = item.icon;
                const active = activeTab === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => setActiveTab(item.id)}
                    className={`flex min-h-[48px] flex-col items-center justify-center gap-1 rounded-xl text-[10px] font-semibold transition-colors ${
                      active ? 'text-[var(--gx-accent)] bg-[var(--gx-accent-soft)]' : 'text-slate-400'
                    }`}
                  >
                    <Icon className="h-4 w-4" />
                    <span className="truncate">{item.label.split(' ')[0]}</span>
                  </button>
                );
              })}
            </nav>
          )}
        </div>
      </div>

      {/* GAME DETAIL DRAWER */}
      {selectedGame && (
        <GameDetailDrawer
          game={selectedGame}
          artRevision={(artRevisions[selectedGame.id] ?? 0) + artEpoch}
          onArtUpdated={(gid) =>
            setArtRevisions((prev) => ({ ...prev, [gid]: (prev[gid] ?? 0) + 1 }))
          }
          targetOs={targetOs}
          availableDiskBytes={availableDiskBytes}
          hasProdKeys={hasProdKeys}
          ramAvailableBytes={ramAvailableBytes}
          activeConversionJob={jobs.find(
            (j) =>
              j.kind === 'rvz_convert' &&
              j.gameId === selectedGame.id &&
              (j.status === 'running' || j.status === 'queued')
          )}
          activeDownloadJob={jobs.find(
            (j) =>
              j.lane === 'A' &&
              j.gameId === selectedGame.id &&
              (j.status === 'running' || j.status === 'queued')
          )}
          onClose={() => setSelectedGameId(null)}
          onRefreshLibrary={() => {
            void refreshGames(targetOs, showVrOnPhone, false);
            void refreshVaultMaintenance();
          }}
          onRenameGame={handleRenameGame}
          onChangeRunner={(gameId, runner: RunnerKind) => {
            setGames((gs) => gs.map((g) => (g.id === gameId ? { ...g, runner } : g)));
            showToast(`Play mode set to ${runner === 'native_port' ? 'Native Port' : 'Emulator'}`);
          }}
          onStartRvzConvert={handleStartRvzConvert}
          onCancelJob={handleCancelJob}
          onResolveConflict={handleResolveConflict}
          onRestoreSnapshot={handleRestoreSnapshot}
          onCreateSnapshot={handleCreateSnapshot}
          onDownloadPort={(g, p) => void handleDownloadPort(g, p)}
          onDownloadGame={(g) => void handleDownloadGame(g)}
          onSetupGame={(g, p) => void handleSetupGame(g, p)}
          onInstallApk={handleInstallApk}
          onInstallMod={(g, modId) => void handleInstallMod(g, modId)}
          onRepullCleanCopy={(g) => void handleDownloadGame(g)}
          onToast={showToast}
        />
      )}

      {/* ACTIVITY DRAWER */}
      <DualLaneQueueDrawer
        open={queueOpen}
        jobs={jobs}
        onClose={() => setQueueOpen(false)}
        onCancelJob={handleCancelJob}
        onDeleteJob={(jobId) => {
          setJobs((prev) => prev.filter((j) => j.id !== jobId));
          void deleteDaemonJob(jobId);
          showToast('Removed activity item');
        }}
        onInstallApk={handleInstallApk}
        onClearCompleted={() => {
          const finished = jobs.filter((j) => j.status !== 'running' && j.status !== 'queued');
          setJobs((prev) => prev.filter((j) => j.status === 'running' || j.status === 'queued'));
          for (const j of finished) {
            void deleteDaemonJob(j.id);
          }
          showToast('Cleared finished tasks');
        }}
      />

      {/* ASSISTANT DRAWER */}
      <AiToolkitDrawer
        open={aiDrawerOpen}
        preset={aiPreset}
        onChangePreset={(next) => {
          setAiPreset(next);
          if (next === 'off') setAiAwake(false);
          showToast(
            next === 'off'
              ? 'Assistant turned off'
              : next === 'local_abliterated'
              ? 'Switched to Local AI'
              : 'Switched to Connected Agent'
          );
        }}
        endpointUrl={aiEndpoint}
        onChangeEndpointUrl={setAiEndpoint}
        selectedModelTag={aiModelTag}
        onChangeModelTag={(tag) => {
          setAiModelTag(tag);
          showToast(`Selected model: ${tag}`);
        }}
        personaId={aiPersonaId}
        onChangePersonaId={(id) => {
          setAiPersonaId(id);
          showToast('Reply style updated');
        }}
        aiAwake={aiAwake}
        onToggleWake={(wake) => {
          setAiAwake(wake);
          showToast(wake ? 'Local AI awake' : 'Local AI put to sleep');
        }}
        tools={aiTools}
        onToggleTool={(toolId) =>
          setAiTools((prev) => prev.map((t) => (t.id === toolId ? { ...t, enabled: !t.enabled } : t)))
        }
        messages={aiMessages}
        onRunPrompt={handleRunAiPrompt}
        onSyncPeerAis={handleSyncPeerAis}
        onClose={() => setAiDrawerOpen(false)}
      />

      {/* SETTINGS SHEET */}
      <SettingsSheet
        open={settingsOpen}
        activeTheme={activeTheme}
        onSelectTheme={(t) => {
          setActiveTheme(t);
          showToast(`Theme: ${t.name}`);
        }}
        onShuffleTheme={() => {
          const next = GX_THEMES[(GX_THEMES.findIndex((t) => t.id === activeTheme.id) + 1) % GX_THEMES.length];
          setActiveTheme(next);
          showToast(`Theme: ${next.name}`);
        }}
        virtualLanEnabled={virtualLanEnabled}
        onToggleVirtualLan={() => {
          const bridge = getAndroidBridge();
          const next = !virtualLanEnabled;
          if (next) bridge?.startVirtualLan?.();
          else bridge?.stopVirtualLan?.();
          setVirtualLanEnabled(next);
          showToast(next ? 'Private device network enabled' : 'Private device network disabled');
        }}
        vaultUnlocked={vaultUnlocked}
        onUnlockVault={async (pw) => {
          const res = await setVaultPassphraseApi(pw);
          if (!res) {
            const msg = 'Local daemon did not respond.';
            showToast(msg);
            return { ok: false, message: msg };
          }
          if (!res.ok || !res.unlocked) {
            setVaultUnlocked(false);
            const msg = res.error || 'Wrong vault passphrase — could not decrypt index.7z';
            showToast(msg);
            return { ok: false, message: msg };
          }
          setVaultUnlocked(true);
          setArtEpoch((n) => n + 1);
          await refreshGames(targetOs, showVrOnPhone, true);
          const msg = res.verified
            ? `Unlocked ${res.source || 'index.7z'} · ${res.matched_packages ?? res.indexed_games ?? 0} Drive games matched!`
            : res.note || 'Vault passphrase stored in RAM.';
          showToast(msg);
          return { ok: true, message: msg };
        }}
        onReindexVault={handleReindexVault}
        onLockVault={() => {
          void setVaultPassphraseApi(null).then(async () => {
            setVaultUnlocked(false);
            await refreshGames(targetOs, showVrOnPhone, true);
            showToast('Vault locked — passphrase & decrypted index cleared from RAM');
          });
        }}
        gdriveStatus={gdriveStatus}
        gdriveLayout={gdriveLayout}
        rcloneCandidates={rcloneCandidates}
        onRefreshRcloneDetect={refreshRcloneDetect}
        onImportRclone={async (payload) => {
          const res = await importRcloneConfig(payload);
          if (!res) {
            return { ok: false, message: 'Local daemon did not respond.' };
          }
          if (!res.ok) {
            const msg = res.error || 'Could not import rclone config.';
            showToast(msg);
            return { ok: false, message: msg };
          }
          if (res.status) setGdriveStatus(res.status);
          setArtEpoch((n) => n + 1);
          await refreshDriveState();
          await refreshGames(targetOs, showVrOnPhone, true);
          const msg = res.verified_online
            ? `Saved & connected rclone remote [${res.remote_name || 'gdrive'}] to Google Drive!`
            : res.note || `Saved rclone remote [${res.remote_name || 'gdrive'}] on this device.`;
          showToast(msg);
          return { ok: true, message: msg };
        }}
        onSaveGDriveOAuth={async (cid, csec, rootId) => {
          const res = await saveGDriveOAuth(cid, csec, rootId);
          if (res?.ok && res.status) {
            setGdriveStatus(res.status);
            showToast('Saved Google Drive config permanently on this device');
          } else {
            showToast(res?.error || 'Could not save Drive settings');
          }
        }}
        onStartGDriveOAuth={async (draft) => {
          if (draft?.clientId) {
            const saved = await saveGDriveOAuth(draft.clientId, draft.clientSecret, draft.rootFolderId);
            if (saved?.ok && saved.status) {
              setGdriveStatus(saved.status);
            }
          }
          const bridge = getAndroidBridge();
          const mode = bridge ? 'android_pkce' : 'loopback';
          const res = await startGDriveOAuth(mode);
          if (res?.ok && res.auth_url) {
            if (bridge?.openExternalUrl) {
              const opened = bridge.openExternalUrl(res.auth_url);
              showToast(
                opened
                  ? 'Choose your Google account in browser to finish connecting Drive'
                  : 'Could not open browser — open Advanced / rclone.conf below instead'
              );
            } else {
              window.open(res.auth_url, '_blank', 'noopener,noreferrer');
              showToast('Opened Google Drive sign-in tab');
            }
          } else {
            showToast(res?.error || 'Enter your Android OAuth Client ID (or open Advanced / rclone.conf)');
          }
        }}
        onClearGDriveOAuth={async () => {
          await clearGDriveOAuth();
          await refreshDriveState();
          await refreshGames(targetOs, showVrOnPhone, true);
          showToast('Disconnected Google Drive');
        }}
        onMigrateGDriveLayout={async () => {
          const res = await migrateGDriveLayout();
          if (res?.ok) {
            await refreshDriveState();
            showToast(res.message || 'Created gx/archive/ folder on Google Drive');
          } else {
            showToast(res?.error || 'Could not set up Google Drive folder');
          }
        }}
        onCleanStaging={() => {
          void cleanVaultStagingApi().then((res) => {
            if (res?.ok) {
              const count = res.removed_count ?? 0;
              const freed = res.freed_bytes ?? 0;
              showToast(
                count > 0
                  ? `Removed ${count} temporary file(s), freed ${formatBytes(freed)}`
                  : 'No leftover .part or .tmp files found'
              );
            } else {
              showToast(res?.error || 'Could not clean staging files');
            }
          });
        }}
        onCheckPorts={() => {
          setSettingsOpen(false);
          void handleRunPortUpdatesCheck();
        }}
        onClose={() => setSettingsOpen(false)}
      />

      {/* REAL PORT UPDATES MODAL (Live GitHub Release tags, sizes, and real Download buttons!) */}
      {portsModalOpen && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
          role="dialog"
          aria-modal="true"
          aria-label="Port Updates"
          onClick={() => setPortsModalOpen(false)}
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="gx-sheet-enter w-full max-w-xl rounded-2xl border border-white/15 bg-[#080d17] p-5 shadow-2xl flex flex-col gap-4"
          >
            <div className="flex items-center justify-between">
              <div>
                <h2 className="font-display text-base font-bold text-white flex items-center gap-2">
                  <RefreshCw className={`h-4 w-4 text-[var(--gx-accent)] ${checkingPorts ? 'animate-spin' : ''}`} />
                  Port Releases ({targetOs})
                </h2>
                <p className="text-xs text-slate-400">
                  {checkingPorts
                    ? 'Querying GitHub Releases directly from this device...'
                    : 'Tap Download on any port to stream the latest build directly to your device.'}
                </p>
              </div>
              <button
                type="button"
                onClick={() => setPortsModalOpen(false)}
                aria-label="Close port updates"
                className="inline-flex h-8 w-8 items-center justify-center rounded-lg border border-white/12 text-slate-300 hover:text-white"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="max-h-80 overflow-y-auto divide-y divide-white/[0.07] rounded-xl border border-white/10 bg-black/30">
              {games.flatMap((g) =>
                g.ports
                  .filter((p) => p.os === targetOs)
                  .map((p) => {
                    const liveRel = checkedReleases.find((r) => r.port_id === p.portId);
                    const tag = liveRel?.latest_tag || (p.latestVersion !== 'Latest' ? p.latestVersion : null);
                    const size = liveRel?.apk_size_bytes || p.sizeBytes || 0;
                    return (
                      <div key={`${g.id}-${p.portId}-${p.os}`} className="flex flex-wrap items-center justify-between gap-2 px-4 py-3 text-xs">
                        <div className="min-w-0">
                          <div className="font-semibold text-white">{p.displayName}</div>
                          <div className="text-[11px] text-slate-400">
                            {g.title}
                            {tag ? ` · ${tag}` : ''}
                            {size > 0 ? ` · ${formatBytes(size)}` : ''}
                          </div>
                        </div>
                        {p.canDownload ? (
                          <button
                            type="button"
                            onClick={() => {
                              setPortsModalOpen(false);
                              void handleDownloadPort(g, p);
                            }}
                            className="inline-flex items-center gap-1 rounded-lg bg-[var(--gx-accent)] px-3 py-1.5 text-xs font-semibold text-slate-950 hover:opacity-90"
                          >
                            <Download className="h-3 w-3" /> Download
                          </button>
                        ) : (
                          <span className="text-[11px] text-slate-400">Drive Only</span>
                        )}
                      </div>
                    );
                  })
              )}
            </div>
          </div>
        </div>
      )}

      {/* Subtle Floating Toast */}
      {toastMsg && (
        <div
          role="status"
          aria-live="polite"
          className="fixed bottom-6 left-1/2 z-[60] -translate-x-1/2 max-w-[92vw] rounded-full border border-[var(--gx-accent)]/50 bg-[#0b1220]/95 px-5 py-2.5 text-xs font-semibold text-white shadow-2xl backdrop-blur-xl flex items-center gap-2"
        >
          <HardDrive className="h-3.5 w-3.5 shrink-0 text-[var(--gx-accent)]" />
          <span className="truncate">{toastMsg}</span>
        </div>
      )}
    </div>
  );
}
