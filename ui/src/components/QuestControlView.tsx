import { useState } from 'react';
import {
  CheckCircle2,
  Cpu,
  Download,
  Package,
  Play,
  RefreshCw,
  RotateCcw,
  Sliders,
  Terminal,
  Usb,
  Wifi,
  Zap,
} from 'lucide-react';
import type { GameEntry, QuestAppEntry, ViewportMode } from '../types';
import { formatBytes } from '../utils/vaultEngine';

interface QuestControlViewProps {
  viewport: ViewportMode;
  games: GameEntry[];
  questApps: QuestAppEntry[];
  onPushGameToQuest: (game: GameEntry) => void;
  onInstallQuestApk: (label: string, sizeBytes: number) => void;
  onSaveQuestProfile: (
    packageName: string,
    profile: { refreshRate: number; textureRes: number; cpuLevel: number; gpuLevel: number; ffrLevel: number },
    launch: boolean
  ) => void;
  onOpenQuestAgy: () => void;
  onToast: (msg: string) => void;
}

export function QuestControlView({
  viewport,
  games,
  questApps,
  onPushGameToQuest,
  onInstallQuestApk,
  onSaveQuestProfile,
  onOpenQuestAgy,
  onToast,
}: QuestControlViewProps) {
  const [adbAddr, setAdbAddr] = useState('127.0.0.1:5555');
  const [relayMode, setRelayMode] = useState<'direct' | 'phone' | 'penguin' | 'local-pc'>('direct');
  const [connected, setConnected] = useState(false);
  const [probing, setProbing] = useState(false);

  const [hz, setHz] = useState(90);
  const [res, setRes] = useState(2048);
  const [cpu, setCpu] = useState(4);
  const [gpu, setGpu] = useState(4);
  const [ffr, setFfr] = useState(2);
  const [ffrDyn, setFfrDyn] = useState(true);
  const [capture1080, setCapture1080] = useState(false);

  const [shellCmd, setShellCmd] = useState('getprop debug.oculus.refreshRate');
  const [shellOut, setShellOut] = useState('Connect to a Quest headset to run wireless commands.');

  const isQuest = viewport === 'quest';
  const questGames = games.filter((g) => g.ports.some((p) => p.os === 'quest'));
  const nonQuestGames = games.filter((g) => !g.ports.some((p) => p.os === 'quest'));

  const [liveQuestApps, setLiveQuestApps] = useState<QuestAppEntry[]>(questApps);
  const allQuestApps = liveQuestApps.length > 0 ? liveQuestApps : questApps;

  async function refreshInstalledQuestApps(addr: string) {
    try {
      const resp = await fetch(`/api/quest/ctrl/apps?addr=${encodeURIComponent(addr)}`);
      if (resp.ok) {
        const data = (await resp.json()) as { ok?: boolean; apps?: QuestAppEntry[] };
        if (data.ok && Array.isArray(data.apps)) {
          setLiveQuestApps(data.apps);
        }
      }
    } catch {
      // ignore if adb unavailable
    }
  }

  async function handleProbe() {
    setProbing(true);
    try {
      const resp = await fetch('/api/quest/ctrl/connect', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ addr: adbAddr }),
      });
      if (resp.ok) {
        const data = (await resp.json()) as {
          ok?: boolean;
          reachable?: boolean;
          message?: string;
          stdout?: string;
          stderr?: string;
        };
        const isUp = Boolean(data.reachable ?? data.ok);
        setConnected(isUp);
        if (isUp) {
          setShellOut(data.stdout?.trim() || `Connected to Quest 3S at ${adbAddr}.`);
          void refreshInstalledQuestApps(adbAddr);
        } else {
          setShellOut(data.stderr?.trim() || data.message || `Quest 3S not reachable at ${adbAddr}`);
        }
        onToast(
          data.message ||
            (isUp ? `Connected to Quest 3S at ${adbAddr}` : `Quest 3S not reachable at ${adbAddr}`)
        );
        setProbing(false);
        return;
      }
    } catch {
      // network error
    }
    setProbing(false);
    setConnected(false);
    onToast(`Could not reach Quest 3S at ${adbAddr}`);
  }

  function handleEnableUsb() {
    setAdbAddr('192.168.1.50:5555');
    onToast('Enter your Quest Wi-Fi IP:5555 and tap Connect Quest');
  }

  async function handleApplyOverrides() {
    try {
      const resp = await fetch('/api/quest/ctrl/apply', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          target_addr: adbAddr,
          refresh_hz: hz,
          texture_res: res,
          cpu_level: cpu,
          gpu_level: gpu,
          ffr_level: ffr,
        }),
      });
      if (resp.ok) {
        const data = (await resp.json()) as { ok?: boolean; message?: string; stderr?: string };
        onToast(data.message || data.stderr || (data.ok ? 'Applied Quest 3S settings' : 'Could not apply settings'));
        return;
      }
    } catch {
      // ignore
    }
    onToast('Connect a Quest 3S headset first to apply display settings');
  }

  function handleResetDefaults() {
    setHz(72);
    setRes(0);
    setCpu(-1);
    setGpu(-1);
    setFfr(0);
    setFfrDyn(false);
    setCapture1080(false);
    onToast('Reset Quest 3S settings to defaults (tap Apply to send)');
  }

  async function handleRunShell(e: React.FormEvent) {
    e.preventDefault();
    const cmd = shellCmd.trim();
    if (!cmd) return;
    setShellOut(`$ ${cmd}\nRunning...`);
    try {
      const resp = await fetch('/api/quest/ctrl/shell', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ addr: adbAddr, command: cmd }),
      });
      if (resp.ok) {
        const data = (await resp.json()) as { ok?: boolean; stdout?: string; stderr?: string };
        const output = [data.stdout?.trim(), data.stderr?.trim()].filter(Boolean).join('\n');
        setShellOut(`$ ${cmd}\n${output || (data.ok ? '(no output)' : 'Command failed')}`);
        return;
      }
    } catch {
      // ignore
    }
    setShellOut(`$ ${cmd}\nFailed to reach local daemon (:8780).`);
  }

  return (
    <div className="flex flex-col gap-5">
      {/* Wireless Connection Header */}
      <div className="rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="font-display text-lg font-bold text-white flex items-center gap-2">
              <Wifi className="h-5 w-5 text-[var(--gx-accent)]" />
              Quest 3S Wireless Control
            </h2>
            <p className="mt-0.5 text-xs text-slate-400">
              Adjust refresh rate, resolution, performance, and install games wirelessly.
            </p>
          </div>
          <div className="flex items-center gap-3 text-xs font-mono">
            <span className={connected ? 'text-emerald-300 font-semibold' : 'text-slate-400'}>
              {connected ? 'Connected · Quest 3S' : 'Not Connected'}
            </span>
          </div>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-12 gap-2.5">
          <input
            type="text"
            value={adbAddr}
            onChange={(e) => setAdbAddr(e.target.value)}
            aria-label="Quest wireless address"
            placeholder="Quest Wi-Fi IP:5555 or 127.0.0.1:5555"
            className="md:col-span-5 rounded-xl border border-white/12 bg-[#060a12] px-3.5 py-2.5 font-mono text-xs text-white outline-none focus:border-[var(--gx-accent)]"
          />
          <select
            aria-label="Connection route"
            value={relayMode}
            onChange={(e) => setRelayMode(e.target.value as 'direct' | 'phone' | 'penguin' | 'local-pc')}
            className="md:col-span-4 rounded-xl border border-white/12 bg-[#060a12] px-3.5 py-2.5 text-xs text-slate-200 outline-none focus:border-[var(--gx-accent)]"
          >
            <option value="direct">Direct Wi-Fi (This Device)</option>
            <option value="phone">Via Phone</option>
            <option value="penguin">Via Chromebook</option>
            <option value="local-pc">Via Local PC</option>
          </select>
          <button
            type="button"
            onClick={handleProbe}
            className={`md:col-span-3 inline-flex items-center justify-center gap-1.5 rounded-xl bg-[var(--gx-accent)] font-semibold text-slate-950 hover:opacity-90 ${
              isQuest ? 'py-3 text-sm min-h-[48px]' : 'py-2.5 text-xs'
            }`}
          >
            <RefreshCw className={`h-3.5 w-3.5 ${probing ? 'animate-spin' : ''}`} />
            <span>Connect Quest</span>
          </button>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={handleEnableUsb}
            className="inline-flex items-center gap-1.5 rounded-xl border border-white/15 bg-white/5 px-3.5 py-2 text-xs font-semibold text-slate-200 hover:border-[var(--gx-accent)]"
          >
            <Usb className="h-3.5 w-3.5 text-[var(--gx-accent)]" /> Enable Wireless Mode
          </button>
          <button
            type="button"
            onClick={onOpenQuestAgy}
            className="inline-flex items-center gap-1.5 rounded-xl border border-purple-400/45 bg-purple-500/15 px-3.5 py-2 text-xs font-semibold text-purple-100 hover:bg-purple-500/25"
          >
            <Zap className="h-3.5 w-3.5" /> Open Quest Terminal
          </button>
          <span className="font-mono text-[11px] text-slate-400 ml-auto">
            Active: {hz}Hz · {res === 0 ? 'Auto' : `${res}×${res}`} · CPU {cpu} · GPU {gpu}
          </span>
        </div>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-5">
        {/* Performance & Visual Settings */}
        <div className="lg:col-span-6 rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-4">
          <div className="flex items-center justify-between">
            <h3 className="font-display text-base font-bold text-white flex items-center gap-2">
              <Sliders className="h-4 w-4 text-[var(--gx-accent)]" /> Performance Settings
            </h3>
            <button
              type="button"
              onClick={handleResetDefaults}
              className="inline-flex items-center gap-1 rounded-lg border border-rose-400/35 bg-rose-500/10 px-2.5 py-1 text-[11px] font-semibold text-rose-200 hover:bg-rose-500/20"
            >
              <RotateCcw className="h-3 w-3" /> Reset Defaults
            </button>
          </div>

          <div className="grid grid-cols-2 gap-3 text-xs">
            <label className="flex flex-col gap-1.5">
              <span className="text-slate-400">Refresh Rate (Hz)</span>
              <select
                value={hz}
                onChange={(e) => setHz(Number(e.target.value))}
                className="rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 text-white outline-none focus:border-[var(--gx-accent)]"
              >
                <option value={72}>72 Hz (Battery)</option>
                <option value={80}>80 Hz</option>
                <option value={90}>90 Hz (Smooth)</option>
                <option value={120}>120 Hz (Max)</option>
              </select>
            </label>

            <label className="flex flex-col gap-1.5">
              <span className="text-slate-400">Texture Resolution</span>
              <select
                value={res}
                onChange={(e) => setRes(Number(e.target.value))}
                className="rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 text-white outline-none focus:border-[var(--gx-accent)]"
              >
                <option value={0}>Default (Auto)</option>
                <option value={1536}>1536 × 1536</option>
                <option value={2048}>2048 × 2048 (Crisp)</option>
                <option value={2560}>2560 × 2560 (HD)</option>
                <option value={3072}>3072 × 3072 (Ultra)</option>
              </select>
            </label>

            <label className="flex flex-col gap-1.5">
              <span className="text-slate-400">CPU Level</span>
              <select
                value={cpu}
                onChange={(e) => setCpu(Number(e.target.value))}
                className="rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 text-white outline-none focus:border-[var(--gx-accent)]"
              >
                <option value={-1}>Auto (-1)</option>
                <option value={2}>Level 2</option>
                <option value={3}>Level 3</option>
                <option value={4}>Level 4 (Boost)</option>
                <option value={5}>Level 5 (Max)</option>
              </select>
            </label>

            <label className="flex flex-col gap-1.5">
              <span className="text-slate-400">GPU Level</span>
              <select
                value={gpu}
                onChange={(e) => setGpu(Number(e.target.value))}
                className="rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 text-white outline-none focus:border-[var(--gx-accent)]"
              >
                <option value={-1}>Auto (-1)</option>
                <option value={2}>Level 2</option>
                <option value={3}>Level 3</option>
                <option value={4}>Level 4 (Boost)</option>
                <option value={5}>Level 5 (Max)</option>
              </select>
            </label>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3 items-center text-xs">
            <label className="flex flex-col gap-1">
              <span className="text-slate-400">Edge Rendering (FFR)</span>
              <select
                value={ffr}
                onChange={(e) => setFfr(Number(e.target.value))}
                className="rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 text-white outline-none"
              >
                <option value={0}>0 · Off</option>
                <option value={1}>1 · Low</option>
                <option value={2}>2 · Medium</option>
                <option value={3}>3 · High</option>
                <option value={4}>4 · High Top</option>
              </select>
            </label>

            <label className="flex items-center gap-2 pt-4 cursor-pointer text-slate-300">
              <input
                type="checkbox"
                checked={ffrDyn}
                onChange={(e) => setFfrDyn(e.target.checked)}
                className="h-4 w-4 accent-[var(--gx-accent)]"
              />
              Auto Edge Detail
            </label>

            <label className="flex items-center gap-2 pt-4 cursor-pointer text-slate-300">
              <input
                type="checkbox"
                checked={capture1080}
                onChange={(e) => setCapture1080(e.target.checked)}
                className="h-4 w-4 accent-[var(--gx-accent)]"
              />
              1080p 60fps Capture
            </label>
          </div>

          <button
            type="button"
            onClick={handleApplyOverrides}
            className="inline-flex items-center justify-center gap-2 rounded-xl bg-[var(--gx-accent)] px-4 py-2.5 text-xs font-semibold text-slate-950 hover:opacity-90"
          >
            <CheckCircle2 className="h-4 w-4" /> Apply to Quest 3S
          </button>

          {/* Advanced Command */}
          <form onSubmit={handleRunShell} className="border-t border-white/10 pt-4 flex flex-col gap-2">
            <span className="text-xs font-semibold text-slate-300 flex items-center gap-1.5">
              <Terminal className="h-3.5 w-3.5 text-[var(--gx-accent)]" /> Advanced Command
            </span>
            <div className="flex gap-2">
              <input
                type="text"
                value={shellCmd}
                onChange={(e) => setShellCmd(e.target.value)}
                aria-label="ADB shell command"
                className="flex-1 rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 font-mono text-xs text-white outline-none focus:border-[var(--gx-accent)]"
              />
              <button
                type="submit"
                className="rounded-xl border border-[var(--gx-accent)]/50 bg-[var(--gx-accent-soft)] px-4 py-2 text-xs font-semibold text-white"
              >
                Run
              </button>
            </div>
            <pre className="rounded-xl border border-white/10 bg-black/50 p-3 font-mono text-[11px] text-slate-300 whitespace-pre-wrap">
              {shellOut}
            </pre>
          </form>
        </div>

        {/* Right Column: OS-Filtered Quest Push List + Installed Quest Apps */}
        <div className="lg:col-span-6 flex flex-col gap-5">
          {/* Send Games to Quest 3S */}
          <div className="rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-3.5">
            <div className="flex items-center justify-between">
              <div>
                <h3 className="font-display text-base font-bold text-white flex items-center gap-2">
                  <Package className="h-4 w-4 text-[var(--gx-accent)]" /> Send Games to Quest 3S
                </h3>
                <p className="text-xs text-slate-400">
                  Sends Quest-ready games and apps wirelessly in the background.
                </p>
              </div>
              <span className="font-mono text-xs text-emerald-300">{questGames.length} Ready</span>
            </div>

            <div className="flex flex-col gap-2">
              {questGames.map((g) => {
                const qPort = g.ports.find((p) => p.os === 'quest')!;
                return (
                  <div
                    key={g.id}
                    className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-white/10 bg-black/30 p-3"
                  >
                    <div className="min-w-0">
                      <div className="text-xs font-semibold text-white">{g.title}</div>
                      <div className="font-mono text-[11px] text-slate-400">
                        {qPort.displayName} · {qPort.version} · {formatBytes(qPort.sizeBytes)}
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={() => onPushGameToQuest(g)}
                      className="inline-flex items-center gap-1.5 rounded-xl bg-[var(--gx-accent)] px-3 py-1.5 text-xs font-semibold text-slate-950 hover:opacity-90 whitespace-nowrap"
                    >
                      <Download className="h-3.5 w-3.5" /> Send to Quest
                    </button>
                  </div>
                );
              })}

              {nonQuestGames.map((g) => (
                <div
                  key={g.id}
                  className="flex items-center justify-between gap-2 rounded-xl border border-amber-400/20 bg-amber-500/[0.04] px-3 py-2.5 text-xs"
                >
                  <span className="text-slate-300">{g.title}</span>
                  <span className="text-[11px] font-semibold text-amber-300">No Quest port yet</span>
                </div>
              ))}
            </div>
          </div>

          {/* Installed Quest Apps */}
          <div className="rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-3.5">
            <div className="flex items-center justify-between">
              <h3 className="font-display text-base font-bold text-white flex items-center gap-2">
                <Cpu className="h-4 w-4 text-[var(--gx-accent)]" /> Installed Quest Apps
              </h3>
              <button
                type="button"
                onClick={() => onInstallQuestApk('Pick APK from Vault Files', 0)}
                className="rounded-xl border border-emerald-400/40 bg-emerald-500/15 px-3 py-1.5 text-xs font-semibold text-emerald-200 hover:bg-emerald-500/25"
              >
                Browse Vault APKs
              </button>
            </div>

            <div className="flex flex-col gap-2">
              {allQuestApps.length === 0 ? (
                <div className="rounded-xl border border-dashed border-white/12 p-4 text-xs text-slate-400">
                  {connected
                    ? 'No third-party apps reported yet.'
                    : 'Connect to your Quest 3S headset above to list installed Quest apps.'}
                </div>
              ) : (
                allQuestApps.map((app) => (
                  <div
                    key={app.packageName}
                    className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-white/10 bg-black/30 p-3"
                  >
                    <div className="min-w-0">
                      <div className="text-xs font-semibold text-white">
                        {app.label} {app.version ? <span className="font-mono text-[11px] text-slate-400">v{app.version}</span> : null}
                      </div>
                      <div className="font-mono text-[10.5px] text-slate-500">{app.packageName}</div>
                      {app.profile && (
                        <div className="mt-1 font-mono text-[10.5px] text-[var(--gx-accent2)]">
                          Saved Profile: {app.profile.refreshRate}Hz · {app.profile.textureRes}px · CPU{app.profile.cpuLevel} · GPU{app.profile.gpuLevel}
                        </div>
                      )}
                    </div>
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        onClick={() =>
                          onSaveQuestProfile(
                            app.packageName,
                            { refreshRate: hz, textureRes: res || 2048, cpuLevel: cpu, gpuLevel: gpu, ffrLevel: ffr },
                            false
                          )
                        }
                        className="rounded-lg border border-white/15 bg-white/5 px-2.5 py-1.5 text-[11px] font-semibold text-slate-200 hover:border-[var(--gx-accent)]"
                      >
                        Save Profile
                      </button>
                      <button
                        type="button"
                        onClick={() =>
                          onSaveQuestProfile(
                            app.packageName,
                            { refreshRate: hz, textureRes: res || 2048, cpuLevel: cpu, gpuLevel: gpu, ffrLevel: ffr },
                            true
                          )
                        }
                        className="inline-flex items-center gap-1 rounded-lg bg-[var(--gx-accent)] px-2.5 py-1.5 text-[11px] font-semibold text-slate-950"
                      >
                        <Play className="h-3 w-3" /> Launch
                      </button>
                    </div>
                  </div>
                ))
              )}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
