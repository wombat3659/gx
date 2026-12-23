import { useState } from 'react';
import {
  Check,
  Copy,
  Edit3,
  Globe,
  Monitor,
  Plus,
  Radio,
  Server,
  Smartphone,
  Terminal,
  Trash2,
} from 'lucide-react';
import type { PeerNode } from '../types';

interface PeersAndNodesViewProps {
  peers: PeerNode[];
  virtualLanEnabled: boolean;
  onToggleVirtualLan: () => void;
  onAddPeer: (name: string, ticketOrEndpoint: string) => void;
  onRenamePeer: (id: string, newName: string) => void;
  onDeletePeer: (id: string) => void;
  onOpenPty: (nodeName: string) => void;
  onToast: (msg: string) => void;
}

export function PeersAndNodesView({
  peers,
  virtualLanEnabled,
  onToggleVirtualLan,
  onAddPeer,
  onRenamePeer,
  onDeletePeer,
  onOpenPty,
  onToast,
}: PeersAndNodesViewProps) {
  const [newName, setNewName] = useState('');
  const [newTicket, setNewTicket] = useState('');
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameVal, setRenameVal] = useState('');
  const [execTarget, setExecTarget] = useState('local-pc');
  const [execCmd, setExecCmd] = useState('gx status');
  const [execOut, setExecOut] = useState<string | null>(null);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [hudLayout, setHudLayout] = useState<'single' | 'split' | 'grid'>('split');

  function handleAdd(e: React.FormEvent) {
    e.preventDefault();
    if (!newName.trim() || !newTicket.trim()) {
      onToast('Enter both device name and EndpointId or gx1: ticket');
      return;
    }
    onAddPeer(newName.trim(), newTicket.trim());
    setNewName('');
    setNewTicket('');
  }

  function handleCopy(id: string, label: string, text: string) {
    if (navigator.clipboard) {
      navigator.clipboard.writeText(text).catch(() => {});
    }
    setCopiedId(id);
    onToast(`Copied ${label}`);
    window.setTimeout(() => setCopiedId(null), 1500);
  }

  async function runQuickExec(customCmd?: string) {
    const cmd = (customCmd ?? execCmd).trim();
    if (!cmd) return;
    if (customCmd) setExecCmd(customCmd);
    const selfPeer = peers.find((p) => p.isSelf);
    if (!execTarget || execTarget === selfPeer?.name || execTarget === 'local') {
      try {
        const resp = await fetch('/api/info');
        if (resp.ok) {
          const info = (await resp.json()) as {
            version?: string;
            device_name?: string;
            host_os?: string;
            vault_root?: string;
            disk_free_bytes?: number;
          };
          setExecOut(
            `[local engine · gx v${info.version ?? '0.9.6'}]\n` +
              `device=${info.device_name ?? 'local'} os=${info.host_os ?? 'unknown'}\n` +
              `vault=${info.vault_root ?? 'n/a'}\n` +
              `free_bytes=${info.disk_free_bytes ?? 0}`
          );
          return;
        }
      } catch {
        // fall through
      }
      setExecOut('Local daemon (:8780) did not respond.');
      return;
    }
    setExecOut(
      `Remote execution on "${execTarget}" requires an active paired peer tunnel. Enable Private Device Network and verify the peer is reachable.`
    );
  }

  return (
    <div className="flex flex-col gap-5">
      {/* Virtual LAN Card (Tailscale-Free VR 10.77.0.0/16) */}
      <div className="rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="min-w-0 flex-1">
            <h2 className="font-display text-base sm:text-lg font-bold text-white flex flex-wrap items-center gap-2 break-words">
              <Globe className="h-5 w-5 shrink-0 text-[var(--gx-accent)]" />
              <span>Private Device Network</span>
            </h2>
            <p className="mt-0.5 text-xs text-slate-400 break-words">
              Connects your phone, Quest 3S, and PC privately for file transfers and wireless setup without affecting normal internet.
            </p>
          </div>

          <button
            type="button"
            onClick={onToggleVirtualLan}
            className={`rounded-xl px-4 py-2.5 text-xs font-semibold transition-colors whitespace-nowrap ${
              virtualLanEnabled
                ? 'border border-rose-400/45 bg-rose-500/15 text-rose-200 hover:bg-rose-500/25'
                : 'bg-[var(--gx-accent)] text-slate-950 hover:opacity-90'
            }`}
          >
            {virtualLanEnabled ? 'Turn Off Network' : 'Turn On Network'}
          </button>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3">
          {peers.map((p) => (
            <div key={p.id} className="rounded-xl border border-white/10 bg-black/30 p-3 flex flex-col gap-1">
              <div className="flex items-center justify-between text-xs font-semibold">
                <span className="text-white">{p.name}</span>
                <span className={virtualLanEnabled && p.status === 'online' ? 'text-emerald-300 font-mono' : 'text-slate-500 font-mono'}>
                  {virtualLanEnabled ? (p.directLink ? `Direct ${p.rttMs}ms` : 'Relay') : 'LAN Off'}
                </span>
              </div>
              <div className="font-mono text-xs text-[var(--gx-accent2)]">{p.virtualIp}</div>
              <div className="text-[11px] text-slate-400">{p.lastSeenLabel}</div>
            </div>
          ))}
        </div>
      </div>

      {/* Paired Devices & Peers + Add Peer Form */}
      <div className="grid grid-cols-1 lg:grid-cols-12 gap-5">
        <div className="lg:col-span-7 rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-4">
          <div className="flex items-center justify-between">
            <h3 className="font-display text-base font-bold text-white flex flex-wrap items-center gap-2 min-w-0 break-words">
              <Radio className="h-4 w-4 shrink-0 text-[var(--gx-accent)]" />
              <span>Paired Devices</span>
            </h3>
            <span className="font-mono text-xs text-slate-400">{peers.length} paired</span>
          </div>

          <div className="flex flex-col gap-3">
            {peers.map((peer) => (
              <div
                key={peer.id}
                className="rounded-xl border border-white/10 bg-black/30 p-4 flex flex-col gap-2.5"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2.5 min-w-0">
                    {peer.os === 'windows' || peer.os === 'linux' ? (
                      <Monitor className="h-4 w-4 text-[var(--gx-accent)] shrink-0" />
                    ) : (
                      <Smartphone className="h-4 w-4 text-[var(--gx-accent)] shrink-0" />
                    )}

                    {renamingId === peer.id ? (
                      <form
                        onSubmit={(e) => {
                          e.preventDefault();
                          if (renameVal.trim()) onRenamePeer(peer.id, renameVal.trim());
                          setRenamingId(null);
                        }}
                        className="flex items-center gap-1.5"
                      >
                        <input
                          type="text"
                          value={renameVal}
                          onChange={(e) => setRenameVal(e.target.value)}
                          aria-label="New device name"
                          className="rounded-lg border border-[var(--gx-accent)] bg-[#060a12] px-2 py-1 text-xs text-white outline-none"
                        />
                        <button type="submit" className="rounded-lg bg-[var(--gx-accent)] px-2 py-1 text-xs font-semibold text-slate-950">
                          Save
                        </button>
                      </form>
                    ) : (
                      <div className="flex flex-wrap items-center gap-2">
                        <strong className="text-sm text-white">{peer.name}</strong>
                        {peer.isSelf && <span className="font-mono text-[11px] text-emerald-300">This Device</span>}
                        <span className="font-mono text-[11px] text-slate-400">[{peer.roles.join(', ')}]</span>
                      </div>
                    )}
                  </div>

                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => onOpenPty(peer.name)}
                      className="rounded-lg border border-[var(--gx-accent)]/45 bg-[var(--gx-accent-soft)] px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-[var(--gx-accent)] hover:text-slate-950 transition-colors"
                    >
                      +PTY
                    </button>
                    {!peer.isSelf && (
                      <>
                        <button
                          type="button"
                          onClick={() => {
                            setRenamingId(peer.id);
                            setRenameVal(peer.name);
                          }}
                          aria-label={`Rename ${peer.name}`}
                          className="inline-flex h-7 w-7 items-center justify-center rounded-lg border border-white/12 text-slate-300 hover:text-white"
                        >
                          <Edit3 className="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => onDeletePeer(peer.id)}
                          aria-label={`Remove ${peer.name}`}
                          className="inline-flex h-7 w-7 items-center justify-center rounded-lg border border-rose-400/35 bg-rose-500/10 text-rose-200 hover:bg-rose-500/20"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </>
                    )}
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-slate-400">
                  <span className={peer.status === 'online' ? 'text-emerald-300 font-medium' : 'text-slate-400'}>
                    {peer.lastSeenLabel}
                  </span>
                  <span className="font-mono">{peer.virtualIp}</span>
                  <span>Disk {peer.diskFreeGb} GB free</span>
                  {peer.gpu && <span>GPU: {peer.gpu}</span>}
                  {peer.batteryPct !== undefined && <span>Battery {peer.batteryPct}%</span>}
                  {peer.tempC !== undefined && <span>{peer.tempC}°C</span>}
                </div>

                <div className="flex flex-wrap items-center gap-2 pt-1">
                  <code className="flex-1 min-w-[180px] truncate rounded-lg bg-black/40 px-2.5 py-1.5 text-[11px] text-slate-300">
                    {peer.ticket}
                  </code>
                  <button
                    type="button"
                    onClick={() => handleCopy(peer.id, `${peer.name} gx1: ticket`, peer.ticket)}
                    className="inline-flex items-center gap-1 rounded-lg border border-white/12 bg-white/5 px-2.5 py-1.5 text-[11px] font-medium text-slate-200 hover:border-[var(--gx-accent)]"
                  >
                    {copiedId === peer.id ? <Check className="h-3 w-3 text-emerald-300" /> : <Copy className="h-3 w-3" />}
                    <span>Copy Ticket</span>
                  </button>
                </div>
              </div>
            ))}
          </div>
        </div>

        {/* Right Column: Add Peer + Quick Exec + HUD Layout */}
        <div className="lg:col-span-5 flex flex-col gap-5">
          {/* Add Peer Form */}
          <form
            onSubmit={handleAdd}
            className="rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-3"
          >
            <h3 className="font-display text-base font-bold text-white flex items-center gap-2">
              <Plus className="h-4 w-4 text-[var(--gx-accent)]" /> Pair New Device
            </h3>
            <p className="text-xs text-slate-400">
              Paste another device’s pairing code to link it to your private network.
            </p>
            <input
              type="text"
              value={newName}
              onChange={(e) => setNewName(e.target.value)}
              placeholder="Device name (e.g. steamdeck, nas-box)"
              aria-label="New peer name"
              className="rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 text-xs text-white outline-none focus:border-[var(--gx-accent)]"
            />
            <input
              type="text"
              value={newTicket}
              onChange={(e) => setNewTicket(e.target.value)}
              placeholder="EndpointId or gx1: ticket"
              aria-label="Peer EndpointId or ticket"
              className="rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 font-mono text-xs text-white outline-none focus:border-[var(--gx-accent)]"
            />
            <button
              type="submit"
              className="rounded-xl bg-[var(--gx-accent)] px-4 py-2.5 text-xs font-semibold text-slate-950 hover:opacity-90"
            >
              Add Device
            </button>
          </form>

          {/* Quick Exec (mesh.exec) */}
          <div className="rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-3">
            <h3 className="font-display text-base font-bold text-white flex flex-wrap items-center gap-2 min-w-0 break-words">
              <Terminal className="h-4 w-4 shrink-0 text-[var(--gx-accent)]" />
              <span>Quick Command</span>
            </h3>
            <div className="flex flex-wrap items-center gap-2">
              <select
                aria-label="Exec target node"
                value={execTarget}
                onChange={(e) => setExecTarget(e.target.value)}
                className="rounded-xl border border-white/12 bg-[#060a12] px-3 py-1.5 text-xs text-white outline-none"
              >
                {peers.map((p) => (
                  <option key={p.id} value={p.name}>
                    {p.name} ({p.status})
                  </option>
                ))}
              </select>
              <button
                type="button"
                onClick={() => runQuickExec('nvidia-smi --query-gpu=name,memory.used,memory.total --format=csv,noheader')}
                className="rounded-lg border border-white/12 bg-white/5 px-2.5 py-1.5 text-xs text-slate-200 hover:border-[var(--gx-accent)]"
              >
                GPU
              </button>
              <button
                type="button"
                onClick={() => runQuickExec('whoami')}
                className="rounded-lg border border-white/12 bg-white/5 px-2.5 py-1.5 text-xs text-slate-200 hover:border-[var(--gx-accent)]"
              >
                whoami
              </button>
            </div>
            <div className="flex gap-2">
              <input
                type="text"
                value={execCmd}
                onChange={(e) => setExecCmd(e.target.value)}
                aria-label="Command to execute on peer"
                className="flex-1 rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 font-mono text-xs text-white outline-none focus:border-[var(--gx-accent)]"
              />
              <button
                type="button"
                onClick={() => runQuickExec()}
                className="rounded-xl border border-[var(--gx-accent)]/50 bg-[var(--gx-accent-soft)] px-3.5 py-2 text-xs font-semibold text-white"
              >
                Run
              </button>
            </div>
            {execOut && (
              <pre className="rounded-xl border border-white/10 bg-black/50 p-3 font-mono text-[11px] text-slate-200 whitespace-pre-wrap">
                {execOut}
              </pre>
            )}
          </div>

          {/* Spatial HUD Layout Control */}
          <div className="rounded-2xl border border-white/10 bg-[#0c121e]/85 p-5 backdrop-blur-xl flex flex-col gap-3">
            <h3 className="font-display text-sm font-bold text-white flex flex-wrap items-center gap-2 min-w-0 break-words">
              <Server className="h-4 w-4 shrink-0 text-[var(--gx-accent)]" />
              <span>Screen Layout</span>
            </h3>
            <div className="grid grid-cols-3 gap-2">
              {(
                [
                  { id: 'single', label: '1-Pane' },
                  { id: 'split', label: '2-Split' },
                  { id: 'grid', label: 'Grid' },
                ] as const
              ).map((lay) => (
                <button
                  key={lay.id}
                  type="button"
                  onClick={() => {
                    setHudLayout(lay.id);
                    onToast(`Spatial HUD layout set to ${lay.label}`);
                  }}
                  className={`rounded-xl border py-2 text-xs font-semibold transition-colors ${
                    hudLayout === lay.id
                      ? 'border-[var(--gx-accent)] bg-[var(--gx-accent-soft)] text-white'
                      : 'border-white/10 bg-black/25 text-slate-400 hover:text-white'
                  }`}
                >
                  {lay.label}
                </button>
              ))}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
