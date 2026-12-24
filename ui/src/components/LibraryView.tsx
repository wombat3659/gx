import { useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  Cpu,
  Download,
  FolderArchive,
  Grid2x2,
  HardDrive,
  List,
  Play,
  Plus,
  RefreshCw,
  Search,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  X,
} from 'lucide-react';
import type { GameEntry, GamePort, QueueJob, TargetOS, ViewportMode } from '../types';
import { getAndroidBridge } from '../utils/gxApi';
import { formatBytes } from '../utils/vaultEngine';
import { GameCoverArt } from './GameCoverArt';

interface LibraryViewProps {
  viewport: ViewportMode;
  games: GameEntry[];
  jobs: QueueJob[];
  loadingGames: boolean;
  artRevisions: Record<string, number>;
  artEpoch?: number;
  targetOs: TargetOS;
  onChangeTargetOs: (os: TargetOS) => void;
  showVrOnPhone: boolean;
  onToggleShowVrOnPhone: (next: boolean) => void;
  source: string;
  customSources: { id: string; label: string; path: string }[];
  onChangeSource: (src: string) => void;
  onAddCustomSource: (label: string, path: string) => void;
  unorganizedCount: number;
  bundledArchiveCount: number;
  startupBannerVisible: boolean;
  onDismissBanner: () => void;
  onOpenFormatPreview: () => void;
  onSelectGame: (game: GameEntry) => void;
  onHoverGame: (game: GameEntry | null) => void;
  onDownloadPort: (game: GameEntry, port: GamePort) => void;
  onSetupGame: (game: GameEntry, port?: GamePort) => void;
  onInstallApk: (absPath: string) => void;
  onCancelJob: (jobId: string) => void;
  onQueueInstallMod: (game: GameEntry, modId: string) => void;
  onRefreshLibrary: () => void;
  onOpenPortsModal: () => void;
  onRestoreSnapshot: (gameId: string, snapshotId: string) => void;
}

const TARGET_DEVICES: { id: TargetOS; label: string; deviceLabel: string }[] = [
  { id: 'android', label: 'Phone', deviceLabel: 'Android' },
  { id: 'quest', label: 'Quest 3S', deviceLabel: 'VR' },
  { id: 'windows', label: 'Windows', deviceLabel: 'PC' },
  { id: 'linux', label: 'Linux', deviceLabel: 'Chromebook' },
];

export function LibraryView({
  viewport,
  games,
  jobs,
  loadingGames,
  artRevisions,
  artEpoch = 0,
  targetOs,
  onChangeTargetOs,
  showVrOnPhone,
  onToggleShowVrOnPhone,
  source,
  customSources,
  onChangeSource,
  onAddCustomSource,
  unorganizedCount,
  bundledArchiveCount,
  startupBannerVisible,
  onDismissBanner,
  onOpenFormatPreview,
  onSelectGame,
  onHoverGame,
  onDownloadPort,
  onSetupGame,
  onInstallApk,
  onCancelJob,
  onQueueInstallMod,
  onRefreshLibrary,
  onOpenPortsModal,
  onRestoreSnapshot,
}: LibraryViewProps) {
  const [vaultFolder, setVaultFolder] = useState<'games' | 'ports' | 'mods' | 'saves'>('games');
  const [statusFilter, setStatusFilter] = useState<'all' | 'ready' | 'game_only' | 'port_only' | 'vr'>('all');
  const [consoleFilter, setConsoleFilter] = useState<string>('ALL');
  const [search, setSearch] = useState('');
  const [sortBy, setSortBy] = useState<'ready_first' | 'name' | 'size'>('ready_first');
  const [viewMode, setViewMode] = useState<'grid' | 'list'>('grid');
  const [cardScale, setCardScale] = useState<number>(1);
  const pinchStartDistRef = useRef<number | null>(null);
  const pinchStartScaleRef = useRef<number>(1);

  function handlePinchStart(e: React.TouchEvent<HTMLDivElement>) {
    if (e.touches.length === 2) {
      const dx = e.touches[0].clientX - e.touches[1].clientX;
      const dy = e.touches[0].clientY - e.touches[1].clientY;
      pinchStartDistRef.current = Math.hypot(dx, dy);
      pinchStartScaleRef.current = cardScale;
    }
  }

  function handlePinchMove(e: React.TouchEvent<HTMLDivElement>) {
    if (e.touches.length === 2 && pinchStartDistRef.current) {
      const dx = e.touches[0].clientX - e.touches[1].clientX;
      const dy = e.touches[0].clientY - e.touches[1].clientY;
      const dist = Math.hypot(dx, dy);
      const next = Math.max(0.75, Math.min(1.5, pinchStartScaleRef.current * (dist / pinchStartDistRef.current)));
      setCardScale(Number(next.toFixed(2)));
    }
  }

  function handlePinchEnd() {
    pinchStartDistRef.current = null;
  }
  const [showAddSrc, setShowAddSrc] = useState(false);
  const [newSrcLabel, setNewSrcLabel] = useState('');
  const [newSrcPath, setNewSrcPath] = useState('');

  const isPhone = viewport === 'phone';
  const isQuest = viewport === 'quest';
  const androidBridge = getAndroidBridge();

  const availableConsoles = useMemo(() => {
    const set = new Set<string>();
    for (const g of games) {
      if (g.console) set.add(g.console);
    }
    return Array.from(set).sort();
  }, [games]);

  const filteredGames = useMemo(() => {
    const q = search.trim().toLowerCase();
    const list = games.filter((g) => {
      if (
        q &&
        !g.title.toLowerCase().includes(q) &&
        !g.id.toLowerCase().includes(q) &&
        !(g.discId || '').toLowerCase().includes(q) &&
        !g.console.toLowerCase().includes(q)
      ) {
        return false;
      }
      if (consoleFilter !== 'ALL' && g.console !== consoleFilter) return false;
      if (statusFilter === 'vr') return g.vrMode === 'quest_vr' || Boolean(g.standaloneVrPort);
      if (statusFilter === 'ready') return g.pairingStatus === 'ready';
      if (statusFilter === 'game_only') return g.pairingStatus === 'game_only';
      if (statusFilter === 'port_only') return g.pairingStatus === 'port_only';
      return true;
    });
    return [...list].sort((a, b) => {
      if (sortBy === 'size') return b.sizeBytes - a.sizeBytes;
      if (sortBy === 'ready_first') {
        const rank = (g: GameEntry) =>
          g.pairingStatus === 'ready' ? 0 : g.pairingStatus === 'game_only' ? 1 : 2;
        return rank(a) - rank(b) || a.title.localeCompare(b.title);
      }
      return a.title.localeCompare(b.title);
    });
  }, [games, search, consoleFilter, statusFilter, sortBy]);

  const allPorts = useMemo(
    () =>
      games.flatMap((g) =>
        g.ports
          .filter((p) => p.os === targetOs || (targetOs === 'android' && showVrOnPhone && p.vrMode === 'quest_vr'))
          .map((p) => ({ game: g, port: p }))
      ),
    [games, targetOs, showVrOnPhone]
  );

  const allMods = useMemo(
    () =>
      games.flatMap((g) =>
        g.mods.map((m) => ({
          game: g,
          mod: m,
        }))
      ),
    [games]
  );

  const allSaves = useMemo(
    () =>
      games.flatMap((g) =>
        g.snapshots.map((s) => ({
          game: g,
          snap: s,
        }))
      ),
    [games]
  );

  function handleSaveCustomSource(e: React.FormEvent) {
    e.preventDefault();
    if (!newSrcLabel.trim() || !newSrcPath.trim()) return;
    onAddCustomSource(newSrcLabel.trim(), newSrcPath.trim());
    setNewSrcLabel('');
    setNewSrcPath('');
    setShowAddSrc(false);
  }

  function handleSelectStatusFilter(next: 'all' | 'ready' | 'game_only' | 'port_only' | 'vr') {
    setStatusFilter(next);
    if (next === 'vr' && targetOs === 'android' && !showVrOnPhone) {
      onToggleShowVrOnPhone(true);
    } else if (next !== 'vr' && targetOs === 'android' && showVrOnPhone) {
      onToggleShowVrOnPhone(false);
    }
  }

  function activeJobForGame(gameId: string): QueueJob | undefined {
    return jobs.find(
      (j) =>
        j.gameId === gameId &&
        (j.status === 'running' || j.status === 'queued')
    );
  }

  return (
    <div className={`flex flex-col gap-5 ${isQuest ? 'gap-6' : ''}`}>
      {/* Real Unorganized Files Notice — ONLY shown when the live scan actually finds unsorted files */}
      {startupBannerVisible && unorganizedCount > 0 && (
        <div
          role="region"
          aria-label="Unsorted vault files notice"
          className="flex flex-wrap items-center justify-between gap-4 rounded-2xl border border-amber-400/30 bg-amber-500/[0.08] px-5 py-3.5 backdrop-blur-xl transition-all"
        >
          <div className="flex items-start gap-3 min-w-0">
            <FolderArchive className="mt-0.5 h-5 w-5 shrink-0 text-amber-300" />
            <div className="min-w-0">
              <p className="text-sm font-semibold text-amber-100">
                {unorganizedCount} file{unorganizedCount === 1 ? '' : 's'} ready to organize
                {bundledArchiveCount > 0
                  ? ` (${bundledArchiveCount} multi-item pack${bundledArchiveCount === 1 ? '' : 's'})`
                  : ''}
              </p>
              <p className="mt-0.5 text-xs text-amber-200/75">
                Nothing has been moved yet. Preview the plan before making any changes.
              </p>
            </div>
          </div>
          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={onOpenFormatPreview}
              className={`inline-flex items-center gap-2 rounded-xl border border-amber-300/45 bg-amber-400/15 font-semibold text-amber-100 hover:bg-amber-400/25 transition-colors whitespace-nowrap ${
                isQuest ? 'px-5 py-3 text-sm min-h-[48px]' : 'px-4 py-2 text-xs min-h-[38px]'
              }`}
            >
              <span>Review &amp; Organize</span>
              <ArrowRight className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={onDismissBanner}
              aria-label="Dismiss unsorted files notice"
              className="inline-flex h-9 w-9 items-center justify-center rounded-xl border border-white/10 text-slate-300 hover:bg-white/10 hover:text-white transition-colors"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>
      )}

      {/* Workspace Control Bar */}
      <div className="rounded-2xl border border-white/10 bg-[#0c121e]/80 p-4 backdrop-blur-xl flex flex-col gap-3.5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          {/* Target Device / OS Switcher */}
          <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="Target device">
            {TARGET_DEVICES.map((dev) => {
              const active = targetOs === dev.id;
              return (
                <button
                  key={dev.id}
                  type="button"
                  onClick={() => {
                    onChangeTargetOs(dev.id);
                    if (dev.id === 'android') {
                      onToggleShowVrOnPhone(false);
                      if (statusFilter === 'vr') setStatusFilter('all');
                    }
                  }}
                  className={`rounded-xl border transition-all whitespace-nowrap font-medium ${
                    isQuest ? 'px-4 py-2.5 text-sm min-h-[46px]' : 'px-3 py-1.5 text-xs min-h-[36px]'
                  } ${
                    active
                      ? 'border-[var(--gx-accent)] bg-[var(--gx-accent-soft)] text-white'
                      : 'border-white/10 bg-white/[0.03] text-slate-400 hover:text-slate-200 hover:border-white/20'
                  }`}
                >
                  {dev.label}
                  {!isPhone && <span className="ml-1.5 text-[11px] opacity-65">{dev.deviceLabel}</span>}
                </button>
              );
            })}
          </div>

          {/* Vault Source & Port Updates */}
          <div className="flex flex-wrap items-center gap-2">
            <label className="sr-only" htmlFor="vault-source-select">
              Vault source
            </label>
            <select
              id="vault-source-select"
              value={source}
              onChange={(e) => {
                if (e.target.value === '__add__') {
                  setShowAddSrc(true);
                } else {
                  onChangeSource(e.target.value);
                }
              }}
              className={`rounded-xl border border-white/12 bg-[#070b13] text-slate-200 outline-none focus:border-[var(--gx-accent)] ${
                isQuest ? 'px-4 py-2.5 text-sm min-h-[46px]' : 'px-3 py-1.5 text-xs min-h-[36px]'
              }`}
            >
              <option value="local_vault">Local Vault (On-Device)</option>
              <option value="gdrive">Google Drive (Direct R/W)</option>
              <option value="usb_exfat">USB / SD Drive</option>
              {customSources.map((cs) => (
                <option key={cs.id} value={cs.id}>
                  {cs.label} ({cs.path})
                </option>
              ))}
              <option value="__add__">+ Add Custom Folder...</option>
            </select>

            <button
              type="button"
              onClick={onOpenPortsModal}
              className={`inline-flex items-center gap-1.5 rounded-xl border border-white/12 bg-white/[0.04] font-medium text-slate-200 hover:border-white/25 hover:bg-white/[0.08] transition-colors whitespace-nowrap ${
                isQuest ? 'px-4 py-2.5 text-sm min-h-[46px]' : 'px-3 py-1.5 text-xs min-h-[36px]'
              }`}
            >
              <RefreshCw className="h-3.5 w-3.5 text-[var(--gx-accent)]" />
              <span>Check Updates</span>
            </button>

            <button
              type="button"
              onClick={onRefreshLibrary}
              aria-label="Refresh library"
              className={`inline-flex items-center justify-center rounded-xl border border-white/12 bg-white/[0.04] text-slate-200 hover:border-[var(--gx-accent)] hover:text-white transition-colors ${
                isQuest ? 'h-[46px] w-[46px]' : 'h-9 w-9'
              }`}
            >
              <RefreshCw className={`h-4 w-4 ${loadingGames ? 'animate-spin' : ''}`} />
            </button>
          </div>
        </div>

        {/* Custom Source Inline Form */}
        {showAddSrc && (
          <form
            onSubmit={handleSaveCustomSource}
            className="flex flex-wrap items-center gap-2 rounded-xl border border-white/12 bg-black/30 p-3"
          >
            <input
              type="text"
              value={newSrcLabel}
              onChange={(e) => setNewSrcLabel(e.target.value)}
              placeholder="Folder name (e.g. SD Card)"
              aria-label="Folder name"
              className="flex-1 min-w-[160px] rounded-lg border border-white/12 bg-[#070b13] px-3 py-2 text-xs text-white outline-none focus:border-[var(--gx-accent)]"
            />
            <input
              type="text"
              value={newSrcPath}
              onChange={(e) => setNewSrcPath(e.target.value)}
              placeholder={
                targetOs === 'windows'
                  ? 'Path (e.g. %LOCALAPPDATA%\\gx\\GxVault)'
                  : targetOs === 'linux'
                    ? 'Path (e.g. ~/.local/share/gx/GxVault)'
                    : 'Path (e.g. /storage/emulated/0/GxMesh)'
              }
              aria-label="Folder path"
              className="flex-1 min-w-[200px] rounded-lg border border-white/12 bg-[#070b13] px-3 py-2 text-xs font-mono text-white outline-none focus:border-[var(--gx-accent)]"
            />
            <button
              type="submit"
              className="inline-flex items-center gap-1 rounded-lg bg-[var(--gx-accent)] px-3.5 py-2 text-xs font-semibold text-slate-950 hover:opacity-90"
            >
              <Plus className="h-3.5 w-3.5" /> Add
            </button>
            <button
              type="button"
              onClick={() => setShowAddSrc(false)}
              className="rounded-lg border border-white/12 px-3 py-2 text-xs text-slate-300 hover:bg-white/5"
            >
              Cancel
            </button>
          </form>
        )}

        {/* Vault Folder Tabs + Search + Pairing / VR Filters */}
        <div className="flex flex-col gap-3 border-t border-white/[0.07] pt-3">
          <div className="flex flex-wrap items-center gap-1.5 rounded-xl bg-black/30 p-1.5 border border-white/[0.06]" role="tablist" aria-label="Library sections">
            {(
              [
                { id: 'games', label: 'Games', count: games.length },
                { id: 'ports', label: 'Ports', count: allPorts.length },
                { id: 'mods', label: 'Mods', count: allMods.length },
                { id: 'saves', label: 'Saves', count: allSaves.length },
              ] as const
            ).map((tab) => (
              <button
                key={tab.id}
                type="button"
                role="tab"
                aria-selected={vaultFolder === tab.id}
                onClick={() => setVaultFolder(tab.id)}
                className={`rounded-lg font-medium transition-all whitespace-nowrap ${
                  isQuest ? 'px-4 py-2 text-sm min-h-[42px]' : 'px-2.5 py-1.5 text-xs'
                } ${
                  vaultFolder === tab.id
                    ? 'bg-white/12 text-white shadow-sm'
                    : 'text-slate-400 hover:text-slate-200'
                }`}
              >
                {tab.label} <span className="ml-1 font-mono text-[11px] opacity-65 tabular-nums">{tab.count}</span>
              </button>
            ))}
          </div>

          <div className="flex flex-wrap items-center justify-start gap-2 w-full">
            <div className="relative flex-1 min-w-[180px] max-w-full sm:max-w-xs">
              <Search className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-500" />
              <input
                type="search"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                placeholder="Search games..."
                aria-label="Search library"
                className={`w-full rounded-xl border border-white/10 bg-[#070b13] pl-8 pr-3 text-slate-100 placeholder:text-slate-500 outline-none focus:border-[var(--gx-accent)] ${
                  isQuest ? 'py-2.5 text-sm min-h-[44px]' : 'py-2 text-xs min-h-[38px]'
                }`}
              />
            </div>

            {vaultFolder === 'games' && (
              <>
                <div className="flex flex-wrap items-center gap-1 rounded-xl border border-white/10 bg-[#070b13] p-1">
                  {(
                    [
                      { id: 'all', label: 'All' },
                      { id: 'ready', label: 'Ready' },
                      { id: 'game_only', label: 'Game Only' },
                      { id: 'port_only', label: 'Port Only' },
                      { id: 'vr', label: 'Quest VR' },
                    ] as const
                  ).map((m) => (
                    <button
                      key={m.id}
                      type="button"
                      onClick={() => handleSelectStatusFilter(m.id)}
                      className={`rounded-lg px-2.5 py-1 text-xs font-medium transition-colors whitespace-nowrap ${
                        statusFilter === m.id
                          ? 'bg-[var(--gx-accent-soft)] text-[var(--gx-accent)]'
                          : 'text-slate-400 hover:text-slate-200'
                      }`}
                    >
                      {m.label}
                    </button>
                  ))}
                </div>

                {!isPhone && availableConsoles.length > 1 && (
                  <select
                    aria-label="System filter"
                    value={consoleFilter}
                    onChange={(e) => setConsoleFilter(e.target.value)}
                    className="rounded-xl border border-white/10 bg-[#070b13] px-2.5 py-1.5 text-xs text-slate-300 outline-none focus:border-[var(--gx-accent)]"
                  >
                    <option value="ALL">All Systems</option>
                    {availableConsoles.map((c) => (
                      <option key={c} value={c}>
                        {c}
                      </option>
                    ))}
                  </select>
                )}

                {!isPhone && (
                  <select
                    aria-label="Sort games"
                    value={sortBy}
                    onChange={(e) => setSortBy(e.target.value as 'ready_first' | 'name' | 'size')}
                    className="rounded-xl border border-white/10 bg-[#070b13] px-2.5 py-1.5 text-xs text-slate-300 outline-none focus:border-[var(--gx-accent)]"
                  >
                    <option value="ready_first">Sort: Ready First</option>
                    <option value="name">Sort: A to Z</option>
                    <option value="size">Sort: Largest</option>
                  </select>
                )}

                <div className="inline-flex items-center gap-1 rounded-xl border border-white/10 bg-[#070b13] p-1" role="group" aria-label="View layout">
                  <button
                    type="button"
                    aria-label="Grid view"
                    aria-pressed={viewMode === 'grid'}
                    onClick={() => setViewMode('grid')}
                    className={`inline-flex h-7 w-7 items-center justify-center rounded-lg transition-colors ${
                      viewMode === 'grid'
                        ? 'bg-[var(--gx-accent-soft)] text-[var(--gx-accent)]'
                        : 'text-slate-400 hover:text-white'
                    }`}
                  >
                    <Grid2x2 className="h-3.5 w-3.5" />
                  </button>
                  <button
                    type="button"
                    aria-label="List view"
                    aria-pressed={viewMode === 'list'}
                    onClick={() => setViewMode('list')}
                    className={`inline-flex h-7 w-7 items-center justify-center rounded-lg transition-colors ${
                      viewMode === 'list'
                        ? 'bg-[var(--gx-accent-soft)] text-[var(--gx-accent)]'
                        : 'text-slate-400 hover:text-white'
                    }`}
                  >
                    <List className="h-3.5 w-3.5" />
                  </button>
                  {cardScale !== 1 && (
                    <button
                      type="button"
                      onClick={() => setCardScale(1)}
                      className="rounded-lg px-2 py-1 font-mono text-[10.5px] text-slate-300 hover:text-white"
                    >
                      {Math.round(cardScale * 100)}%
                    </button>
                  )}
                </div>
              </>
            )}
          </div>
        </div>
      </div>

      {/* GAMES GRID / LIST — supports pinch-to-zoom card sizing */}
      {vaultFolder === 'games' && (
        <div
          onTouchStart={handlePinchStart}
          onTouchMove={handlePinchMove}
          onTouchEnd={handlePinchEnd}
          style={
            viewMode === 'grid' && !isPhone
              ? {
                  gridTemplateColumns: `repeat(auto-fill, minmax(${Math.round(280 * cardScale)}px, 1fr))`,
                }
              : undefined
          }
          className={`grid gap-4 ${
            viewMode === 'list'
              ? 'grid-cols-1'
              : isPhone
              ? 'grid-cols-1'
              : isQuest
              ? 'grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-5'
              : 'grid-cols-1 sm:grid-cols-2 lg:grid-cols-3'
          }`}
        >
          {filteredGames.map((game) => {
            const portForOs =
              game.ports.find((p) => p.os === targetOs) ??
              (targetOs === 'quest' ? game.ports[0] : undefined);
            const hasNative = Boolean(game.hasPortForOs || portForOs);
            const hasConflict = Boolean(game.saveConflict?.active);
            const isCorrupted = game.verifyStatus === 'Corrupted';
            const pairing =
              game.pairingStatus ||
              (game.hasGameFile && hasNative ? 'ready' : game.hasGameFile ? 'game_only' : 'port_only');
            const snapTotal = Math.max(game.snapshots.length, game.snapshotCount ?? 0);
            const modTotal = Math.max(game.mods.length, game.modCount ?? 0);
            const activeJob = activeJobForGame(game.id);
            const pkgInstalled = Boolean(
              portForOs?.androidPackage && androidBridge?.isPackageInstalled?.(portForOs.androidPackage)
            );
            const localApk = portForOs?.localApkPath;

            return (
              <article
                key={game.id}
                onMouseEnter={() => onHoverGame(game)}
                onMouseLeave={() => onHoverGame(null)}
                className="group relative flex flex-col overflow-hidden rounded-2xl border border-white/10 bg-[#0c121e]/85 backdrop-blur-xl transition-all duration-200 hover:border-[var(--gx-accent)]/60"
              >
                <button
                  type="button"
                  onClick={() => onSelectGame(game)}
                  className="text-left focus:outline-none focus-visible:ring-2 focus-visible:ring-[var(--gx-accent)] flex flex-col flex-1"
                >
                  {/* Dynamic 3-Tier Cover Art Banner */}
                  <div className="relative h-36 sm:h-40 w-full overflow-hidden">
                    <GameCoverArt
                      game={game}
                      artRevision={(artRevisions[game.id] ?? 0) + artEpoch}
                      className="h-full w-full"
                    />
                  </div>

                  {/* Clean Game-Name-First Layout + Dedicated Status Strip */}
                  <div className="flex flex-1 flex-col justify-between gap-2.5 p-4">
                    <div className="flex flex-col gap-2">
                      <h3 className="font-display text-base sm:text-lg font-bold leading-snug text-white break-words">
                        {game.title}
                      </h3>

                      <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11.5px] font-medium text-slate-400">
                        <span>{game.console}</span>
                        {game.sizeBytes > 0 && (
                          <>
                            <span aria-hidden="true">·</span>
                            <span className="font-mono tabular-nums">{formatBytes(game.sizeBytes)}</span>
                          </>
                        )}
                      </div>

                      {/* Pairing & Status Badge Strip */}
                      <div className="flex flex-wrap items-center gap-1.5">
                        {pairing === 'ready' && (
                          <span className="inline-flex items-center gap-1 rounded-md border border-emerald-400/40 bg-emerald-500/15 px-2 py-0.5 text-[11px] font-semibold text-emerald-200">
                            <CheckCircle2 className="h-3 w-3" /> Ready (Game + Port)
                          </span>
                        )}
                        {pairing === 'game_only' && (
                          <span className="inline-flex items-center gap-1 rounded-md border border-sky-400/40 bg-sky-500/15 px-2 py-0.5 text-[11px] font-semibold text-sky-200">
                            {game.hasGameFile ? 'Game Only' : 'On Google Drive'}
                          </span>
                        )}
                        {pairing === 'port_only' && (
                          <span className="inline-flex items-center gap-1 rounded-md border border-amber-400/40 bg-amber-500/12 px-2 py-0.5 text-[11px] font-semibold text-amber-200">
                            Port Only · Needs Your Game File
                          </span>
                        )}
                        {pkgInstalled && (
                          <span className="inline-flex items-center gap-1 rounded-md border border-emerald-400/40 bg-emerald-500/20 px-2 py-0.5 text-[11px] font-semibold text-emerald-200">
                            Installed
                          </span>
                        )}
                        {!pkgInstalled && portForOs?.downloaded && (
                          <span className="inline-flex items-center gap-1 rounded-md border border-sky-400/40 bg-sky-500/15 px-2 py-0.5 text-[11px] font-semibold text-sky-200">
                            Downloaded
                          </span>
                        )}
                        {game.vrMode === 'quest_vr' && (
                          <span className="inline-flex items-center rounded-md border border-purple-400/40 bg-purple-500/15 px-2 py-0.5 text-[11px] font-semibold text-purple-200">
                            Quest VR
                          </span>
                        )}
                        {hasConflict && (
                          <span className="inline-flex items-center gap-1 rounded-md border border-rose-400/50 bg-rose-950/80 px-2 py-0.5 text-[11px] font-semibold text-rose-200">
                            <AlertTriangle className="h-3 w-3" /> Save Conflict
                          </span>
                        )}
                        {isCorrupted && (
                          <span className="inline-flex items-center gap-1 rounded-md border border-amber-400/50 bg-amber-950/80 px-2 py-0.5 text-[11px] font-semibold text-amber-200">
                            <ShieldAlert className="h-3 w-3" /> File Damaged
                          </span>
                        )}
                      </div>

                      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[11.5px] text-slate-400">
                        {game.hasGameFile && game.verifyStatus === 'Ok' && (
                          <span className="inline-flex items-center gap-1 text-emerald-300/90">
                            <ShieldCheck className="h-3 w-3" /> Verified
                          </span>
                        )}
                        {portForOs && <span className="truncate text-slate-300">{portForOs.displayName}</span>}
                        {modTotal > 0 && (
                          <span>{modTotal} mod{modTotal > 1 ? 's' : ''}</span>
                        )}
                        {snapTotal > 0 && (
                          <span>{snapTotal} backup{snapTotal > 1 ? 's' : ''}</span>
                        )}
                      </div>
                    </div>
                  </div>
                </button>

                {/* Live Inline Download Progress Bar (REAL bytes/sec from /ws telemetry!) */}
                {activeJob && (
                  <div className="border-t border-[var(--gx-accent)]/30 bg-[var(--gx-accent-soft)]/50 px-4 py-2.5 flex flex-col gap-1.5">
                    <div className="flex items-center justify-between text-[11px] font-semibold">
                      <span className="text-white truncate">{activeJob.stage}</span>
                      <span className="font-mono text-[var(--gx-accent2)] tabular-nums">
                        {activeJob.percent.toFixed(0)}%
                        {activeJob.speedMbps > 0 ? ` · ${activeJob.speedMbps.toFixed(1)} MB/s` : ''}
                      </span>
                    </div>
                    <div className="h-1.5 w-full overflow-hidden rounded-full bg-black/50">
                      <div
                        className="h-full rounded-full bg-gradient-to-r from-[var(--gx-accent)] to-emerald-400 transition-all duration-200"
                        style={{ width: `${Math.max(4, activeJob.percent)}%` }}
                      />
                    </div>
                    <div className="flex items-center justify-between font-mono text-[10px] text-slate-300 tabular-nums">
                      <span>
                        {activeJob.bytesTotal > 0
                          ? `${formatBytes(activeJob.bytesDone)} / ${formatBytes(activeJob.bytesTotal)}`
                          : activeJob.bytesDone > 0
                          ? formatBytes(activeJob.bytesDone)
                          : 'Connecting...'}
                      </span>
                      <button
                        type="button"
                        onClick={() => onCancelJob(activeJob.id)}
                        className="font-sans text-[11px] font-semibold text-rose-200 hover:underline"
                      >
                        Cancel
                      </button>
                    </div>
                  </div>
                )}

                {/* Card Footer Actions — 100% REAL actions, ZERO fake placeholders! */}
                <div className="flex items-center gap-2 border-t border-white/[0.07] px-4 py-3 bg-black/20">
                  <button
                    type="button"
                    onClick={() => onSelectGame(game)}
                    className={`flex-1 rounded-xl border border-white/12 bg-white/[0.05] font-semibold text-white hover:border-[var(--gx-accent)] hover:bg-[var(--gx-accent-soft)] transition-colors whitespace-nowrap ${
                      isQuest ? 'py-2.5 text-sm min-h-[44px]' : 'py-2 px-3 text-xs min-h-[38px]'
                    }`}
                  >
                    Saves &amp; Manage
                  </button>

                  {pkgInstalled &&
                  portForOs?.androidPackage &&
                  (!game.driveGameFileId || game.hasGameFile) ? (
                    <button
                      type="button"
                      onClick={() => androidBridge?.openAppPackage?.(portForOs.androidPackage!)}
                      className={`inline-flex shrink-0 items-center justify-center gap-1.5 rounded-xl bg-emerald-400 font-semibold text-slate-950 hover:bg-emerald-300 transition-colors whitespace-nowrap ${
                        isQuest ? 'px-4 py-2.5 text-sm min-h-[44px]' : 'px-3.5 py-2 text-xs min-h-[38px]'
                      }`}
                    >
                      <Play className="h-3.5 w-3.5" />
                      <span>Launch</span>
                    </button>
                  ) : (game.driveGameFileId && !game.hasGameFile) ||
                    (portForOs && (portForOs.canDownload || Boolean(localApk))) ? (
                    <button
                      type="button"
                      disabled={Boolean(activeJob)}
                      onClick={() => onSetupGame(game, portForOs)}
                      aria-label={`Set Up ${game.title}`}
                      className={`inline-flex shrink-0 items-center justify-center gap-1.5 rounded-xl bg-gradient-to-r from-[var(--gx-accent)] to-emerald-400 font-semibold text-slate-950 hover:opacity-90 disabled:opacity-50 transition-opacity whitespace-nowrap ${
                        isQuest ? 'px-4 py-2.5 text-sm min-h-[44px]' : 'px-3.5 py-2 text-xs min-h-[38px]'
                      }`}
                    >
                      <Sparkles className="h-3.5 w-3.5" />
                      <span>{activeJob ? 'Setting Up...' : 'Set Up Game'}</span>
                    </button>
                  ) : (
                    <button
                      type="button"
                      onClick={() => onSelectGame(game)}
                      className={`inline-flex shrink-0 items-center justify-center gap-1.5 rounded-xl border border-white/15 bg-white/[0.06] font-semibold text-slate-200 hover:border-[var(--gx-accent)] transition-colors whitespace-nowrap ${
                        isQuest ? 'px-4 py-2.5 text-sm min-h-[44px]' : 'px-3.5 py-2 text-xs min-h-[38px]'
                      }`}
                    >
                      <span>Open</span>
                    </button>
                  )}
                </div>
              </article>
            );
          })}

          {!loadingGames && filteredGames.length === 0 && (
            <div className="col-span-full rounded-2xl border border-dashed border-white/15 bg-white/[0.02] p-10 text-center">
              <p className="font-display text-base font-semibold text-slate-200">No games found for this filter</p>
              <p className="mt-1 text-xs text-slate-400">
                Try clearing your search or switching to All. On Phone, Quest VR titles stay hidden until you tap Quest VR.
              </p>
              <button
                type="button"
                onClick={() => {
                  setSearch('');
                  handleSelectStatusFilter('all');
                  setConsoleFilter('ALL');
                }}
                className="mt-4 rounded-xl border border-white/15 bg-white/5 px-4 py-2 text-xs font-semibold text-white hover:border-[var(--gx-accent)]"
              >
                Show All
              </button>
            </div>
          )}
        </div>
      )}

      {/* PORTS FOLDER VIEW */}
      {vaultFolder === 'ports' && (
        <div className="rounded-2xl border border-white/10 bg-[#0c121e]/80 backdrop-blur-xl divide-y divide-white/[0.07]">
          <div className="px-5 py-3.5 flex flex-wrap items-center justify-between gap-2">
            <div>
              <h3 className="font-display text-sm font-bold text-white">Native Ports ({targetOs})</h3>
              <p className="text-xs text-slate-400">
                Downloads real releases directly from Google Drive or GitHub Releases to your device.
              </p>
            </div>
            <span className="text-xs text-emerald-300">{allPorts.length} available</span>
          </div>
          {allPorts.length === 0 ? (
            <div className="p-8 text-center text-xs text-slate-400">No ports listed for this device yet.</div>
          ) : (
            allPorts.map(({ game, port }) => {
              const localApk = port.localApkPath;
              return (
                <div key={`${game.id}-${port.portId}-${port.os}`} className="flex flex-wrap items-center justify-between gap-3 px-5 py-3.5">
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-semibold text-sm text-white">{port.displayName}</span>
                      {port.vrMode === 'quest_vr' && (
                        <span className="rounded-md border border-purple-400/40 bg-purple-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-purple-200">
                          Quest VR
                        </span>
                      )}
                      {port.driveFileId && (
                        <span className="rounded-md border border-sky-400/35 bg-sky-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-sky-200">
                          Drive
                        </span>
                      )}
                      {port.githubRepo && (
                        <span className="rounded-md border border-white/15 bg-white/5 px-1.5 py-0.5 text-[10px] text-slate-300">
                          GitHub
                        </span>
                      )}
                    </div>
                    <p className="mt-0.5 text-xs text-slate-400">
                      {game.title}
                      {port.sizeBytes > 0 ? ` · ${formatBytes(port.sizeBytes)}` : ''}
                      {port.latestVersion && port.latestVersion !== 'v0.9.8' ? ` · ${port.latestVersion}` : ''}
                    </p>
                  </div>
                  <div className="flex items-center gap-2">
                    {localApk && (targetOs === 'android' || targetOs === 'quest') && (
                      <button
                        type="button"
                        onClick={() => onInstallApk(localApk)}
                        className="rounded-xl bg-emerald-400 px-3 py-1.5 text-xs font-semibold text-slate-950 hover:bg-emerald-300"
                      >
                        Install APK
                      </button>
                    )}
                    {port.canDownload ? (
                      <button
                        type="button"
                        onClick={() => onDownloadPort(game, port)}
                        className="inline-flex items-center gap-1 rounded-xl bg-[var(--gx-accent)] px-3 py-1.5 text-xs font-semibold text-slate-950 hover:opacity-90"
                      >
                        <Download className="h-3.5 w-3.5" /> Download
                      </button>
                    ) : (
                      <button
                        type="button"
                        onClick={() => onSelectGame(game)}
                        className="rounded-xl border border-white/12 bg-white/5 px-3 py-1.5 text-xs font-medium text-slate-200 hover:border-[var(--gx-accent)]"
                      >
                        Open
                      </button>
                    )}
                  </div>
                </div>
              );
            })
          )}
        </div>
      )}

      {/* MODS FOLDER VIEW */}
      {vaultFolder === 'mods' && (
        <div className="rounded-2xl border border-white/10 bg-[#0c121e]/80 backdrop-blur-xl divide-y divide-white/[0.07]">
          <div className="px-5 py-3.5 flex items-center justify-between">
            <div>
              <h3 className="font-display text-sm font-bold text-white">Mods &amp; Texture Packs</h3>
              <p className="text-xs text-slate-400">Kept separate per game so packs never mix across titles.</p>
            </div>
          </div>
          {allMods.length === 0 ? (
            <div className="p-8 text-center text-xs text-slate-400">
              No mods found in your vault yet. Place shared or per-game mods in <code>mods/</code>.
            </div>
          ) : (
            allMods.map(({ game, mod }) => (
              <div key={mod.id} className="flex flex-wrap items-center justify-between gap-3 px-5 py-3.5">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <Sparkles className="h-3.5 w-3.5 text-[var(--gx-accent)]" />
                    <span className="font-semibold text-sm text-white">{mod.title}</span>
                    <span className="text-xs text-slate-400">· {game.title}</span>
                  </div>
                  <p className="mt-0.5 text-xs text-slate-400">{mod.description}</p>
                </div>
                <button
                  type="button"
                  onClick={() => onQueueInstallMod(game, mod.id)}
                  className="rounded-xl border border-[var(--gx-accent)]/50 bg-[var(--gx-accent-soft)] px-3.5 py-2 text-xs font-semibold text-white hover:bg-[var(--gx-accent)] hover:text-slate-950 transition-colors whitespace-nowrap"
                >
                  {mod.installed ? 'Re-install' : 'Install'}
                </button>
              </div>
            ))
          )}
        </div>
      )}

      {/* SAVES FOLDER VIEW */}
      {vaultFolder === 'saves' && (
        <div className="rounded-2xl border border-white/10 bg-[#0c121e]/80 backdrop-blur-xl divide-y divide-white/[0.07]">
          <div className="px-5 py-3.5 flex items-center justify-between">
            <div>
              <h3 className="font-display text-sm font-bold text-white">Saved Backups</h3>
              <p className="text-xs text-slate-400">Keeps your last 5 automatic backup snapshots per game.</p>
            </div>
          </div>
          {allSaves.length === 0 ? (
            <div className="p-8 text-center text-xs text-slate-400">
              No save backups yet. Open any game and tap <strong>Backup Saves &amp; .o2r</strong> to back up your on-device saves.
            </div>
          ) : (
            allSaves.map(({ game, snap }) => (
              <div key={snap.id} className="flex flex-wrap items-center justify-between gap-3 px-5 py-3.5">
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2 text-sm">
                    <HardDrive className="h-3.5 w-3.5 text-[var(--gx-accent)]" />
                    <span className="font-semibold text-white">{game.title}</span>
                    <span className="text-xs text-slate-400">{snap.deviceId}</span>
                  </div>
                  <p className="mt-0.5 text-xs text-slate-400">
                    {snap.timestamp} · {formatBytes(snap.sizeBytes)}
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => onRestoreSnapshot(game.id, snap.id)}
                  className="rounded-xl border border-white/15 bg-white/5 px-3.5 py-2 text-xs font-semibold text-white hover:border-[var(--gx-accent)] transition-colors whitespace-nowrap"
                >
                  Restore
                </button>
              </div>
            ))
          )}
        </div>
      )}

      {/* Subtle Footer Note */}
      <div className="flex flex-wrap items-center justify-between gap-2 px-1 text-xs text-slate-500">
        <span className="inline-flex items-center gap-1.5">
          <Cpu className="h-3.5 w-3.5" />
          System firmware &amp; keys stay safely hidden from your game list.
        </span>
        <span className="font-mono tabular-nums">gx v0.9.8</span>
      </div>
    </div>
  );
}
