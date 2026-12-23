import { useState } from 'react';
import {
  Bot,
  CheckCircle2,
  Cpu,
  Moon,
  Power,
  Send,
  ShieldCheck,
  Sliders,
  Sparkles,
  Wrench,
  X,
  Zap,
} from 'lucide-react';
import type { AiChatMessage, AiPresetMode, AiToolToggle } from '../types';
import { AI_PERSONAS, LOCAL_AI_MODELS } from '../data/mockVault';

interface AiToolkitDrawerProps {
  open: boolean;
  preset: AiPresetMode;
  onChangePreset: (preset: AiPresetMode) => void;
  endpointUrl: string;
  onChangeEndpointUrl: (url: string) => void;
  selectedModelTag: string;
  onChangeModelTag: (tag: string) => void;
  personaId: string;
  onChangePersonaId: (id: string) => void;
  aiAwake: boolean;
  onToggleWake: (wake: boolean) => void;
  tools: AiToolToggle[];
  onToggleTool: (toolId: string) => void;
  messages: AiChatMessage[];
  onRunPrompt: (prompt: string) => void;
  onSyncPeerAis: () => void;
  onClose: () => void;
}

export function AiToolkitDrawer({
  open,
  preset,
  onChangePreset,
  endpointUrl,
  onChangeEndpointUrl,
  selectedModelTag,
  onChangeModelTag,
  personaId,
  onChangePersonaId,
  aiAwake,
  onToggleWake,
  tools,
  onToggleTool,
  messages,
  onRunPrompt,
  onSyncPeerAis,
  onClose,
}: AiToolkitDrawerProps) {
  const [drawerTab, setDrawerTab] = useState<'assistant' | 'config' | 'toolkit'>('assistant');
  const [customTagInput, setCustomTagInput] = useState('');
  const [chatInput, setChatInput] = useState('');
  const [keepAlive, setKeepAlive] = useState('5m');

  if (!open) return null;

  const matchedModel = LOCAL_AI_MODELS.find((m) => m.tag === selectedModelTag);
  const vramEstimate = matchedModel ? `${matchedModel.vramGb.toFixed(1)} GB VRAM` : 'Custom model';
  const enabledToolsCount = tools.filter((t) => t.enabled).length;

  function handleSend(e: React.FormEvent) {
    e.preventDefault();
    if (!chatInput.trim()) return;
    onRunPrompt(chatInput.trim());
    setChatInput('');
  }

  return (
    <div
      className="fixed inset-0 z-50 flex justify-end bg-black/70 backdrop-blur-sm"
      role="dialog"
      aria-modal="true"
      aria-label="Assistant"
      onClick={onClose}
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="gx-drawer-enter flex h-full w-full max-w-2xl flex-col border-l border-white/12 bg-[#080d17] shadow-2xl"
      >
        {/* Header */}
        <div className="flex items-center justify-between gap-3 border-b border-white/10 px-5 py-4 bg-[#0b111d]">
          <div className="min-w-0">
            <h2 className="font-display text-lg font-bold text-white flex items-center gap-2">
              <Bot className="h-5 w-5 text-[var(--gx-accent)]" />
              Assistant
            </h2>
            <p className="text-xs text-slate-400">
              {preset === 'off'
                ? 'Off — everything works directly without AI'
                : preset === 'local_abliterated'
                ? `Local AI · ${matchedModel?.label || selectedModelTag} · ${aiAwake ? vramEstimate : 'Sleeping'}`
                : 'Connected Agent — optional helper'}
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close assistant drawer"
            className="inline-flex h-9 w-9 items-center justify-center rounded-xl border border-white/12 text-slate-300 hover:bg-white/10 hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Mode Switcher Strip */}
        <div className="grid grid-cols-3 gap-2 border-b border-white/10 bg-black/25 px-5 py-3" role="group" aria-label="Assistant mode">
          {(
            [
              { id: 'off', title: 'Off', sub: 'Default' },
              { id: 'local_abliterated', title: 'Local AI', sub: 'On your PC' },
              { id: 'agy_copilot', title: 'Connected Agent', sub: 'Optional helper' },
            ] as const
          ).map((p) => {
            const active = preset === p.id;
            return (
              <button
                key={p.id}
                type="button"
                onClick={() => onChangePreset(p.id)}
                className={`rounded-xl border px-3 py-2 text-left transition-all ${
                  active
                    ? 'border-[var(--gx-accent)] bg-[var(--gx-accent-soft)] text-white'
                    : 'border-white/10 bg-white/[0.02] text-slate-400 hover:border-white/25 hover:text-slate-200'
                }`}
              >
                <div className="text-xs font-bold">{p.title}</div>
                <div className="text-[10.5px] opacity-75">{p.sub}</div>
              </button>
            );
          })}
        </div>

        {/* Sub-Tabs */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-white/10 px-4 py-2.5 bg-[#0b111d]">
          <div className="flex flex-wrap items-center gap-1" role="tablist">
            {(
              [
                { id: 'assistant', label: 'Chat', icon: Sparkles },
                { id: 'config', label: 'Connection', icon: Sliders },
                { id: 'toolkit', label: `Permissions (${enabledToolsCount}/${tools.length})`, icon: Wrench },
              ] as const
            ).map((t) => {
              const Icon = t.icon;
              return (
                <button
                  key={t.id}
                  type="button"
                  role="tab"
                  aria-selected={drawerTab === t.id}
                  onClick={() => setDrawerTab(t.id)}
                  className={`inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-xs font-semibold transition-colors whitespace-nowrap ${
                    drawerTab === t.id
                      ? 'bg-white/12 text-white'
                      : 'text-slate-400 hover:text-slate-200'
                  }`}
                >
                  <Icon className="h-3.5 w-3.5" />
                  <span>{t.label}</span>
                </button>
              );
            })}
          </div>

          {preset !== 'off' && (
            <button
              type="button"
              onClick={() => onToggleWake(!aiAwake)}
              className={`inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 text-[11px] font-semibold ${
                aiAwake
                  ? 'border-emerald-400/40 bg-emerald-500/15 text-emerald-200'
                  : 'border-white/15 bg-white/5 text-slate-300'
              }`}
            >
              {aiAwake ? <Moon className="h-3 w-3" /> : <Zap className="h-3 w-3" />}
              <span>{aiAwake ? 'Put to Sleep' : 'Wake AI'}</span>
            </button>
          )}
        </div>

        {/* BODY */}
        <div className="flex-1 overflow-y-auto p-5 flex flex-col gap-4">
          {preset === 'off' && drawerTab === 'assistant' && (
            <div className="rounded-2xl border border-emerald-400/35 bg-emerald-500/[0.07] p-5 flex flex-col gap-3">
              <div className="flex items-center gap-2 text-emerald-200 font-display text-base font-bold">
                <Power className="h-5 w-5" />
                Assistant is Off
              </div>
              <p className="text-xs text-slate-300 leading-relaxed">
                AI is completely optional and off by default. Everything in gx — your games, saves, Drive sync, disc conversion, health checks, and Quest tools — works directly with zero cloud keys and zero extra memory.
              </p>
              <div className="flex flex-wrap gap-2 pt-1">
                <button
                  type="button"
                  onClick={() => onChangePreset('local_abliterated')}
                  className="rounded-xl bg-[var(--gx-accent)] px-4 py-2 text-xs font-semibold text-slate-950 hover:opacity-90"
                >
                  Use Local AI
                </button>
                <button
                  type="button"
                  onClick={() => onChangePreset('agy_copilot')}
                  className="rounded-xl border border-white/15 bg-white/5 px-4 py-2 text-xs font-semibold text-white hover:border-[var(--gx-accent)]"
                >
                  Use Connected Agent
                </button>
              </div>
            </div>
          )}

          {preset !== 'off' && drawerTab === 'assistant' && (
            <>
              <div className="rounded-xl border border-white/10 bg-white/[0.03] p-3.5 flex items-center justify-between gap-3 text-xs">
                <div className="min-w-0 flex flex-col gap-1">
                  {preset === 'local_abliterated' ? (
                    <>
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="inline-flex items-center gap-1 rounded-md border border-emerald-400/40 bg-emerald-500/15 px-2 py-0.5 text-[11px] font-semibold text-emerald-200">
                          <ShieldCheck className="h-3 w-3" /> Local AI
                        </span>
                        <span className="text-white truncate font-medium">{matchedModel?.label || selectedModelTag}</span>
                      </div>
                      <span className="text-[11px] text-slate-400">{vramEstimate}</span>
                    </>
                  ) : (
                    <>
                      <div className="flex items-center gap-2">
                        <span className="inline-flex items-center gap-1 rounded-md border border-purple-400/45 bg-purple-500/15 px-2 py-0.5 text-[11px] font-semibold text-purple-200">
                          Connected Agent
                        </span>
                      </div>
                      <span className="text-[11px] text-slate-300">Helps check status while gx keeps full control of your files</span>
                    </>
                  )}
                </div>
                <button
                  type="button"
                  onClick={onSyncPeerAis}
                  className="shrink-0 rounded-lg border border-white/12 bg-white/5 px-2.5 py-1.5 text-[11px] font-semibold text-slate-200 hover:border-[var(--gx-accent)] whitespace-nowrap"
                >
                  Find Local AI
                </button>
              </div>

              <div className="flex flex-wrap gap-1.5">
                {[
                  'Show my vault summary',
                  'Check for save conflicts and backups',
                  'Run a vault health check',
                  'Check Quest 3S connection',
                ].map((quick) => (
                  <button
                    key={quick}
                    type="button"
                    onClick={() => onRunPrompt(quick)}
                    className="rounded-xl border border-white/10 bg-white/[0.03] px-3 py-1.5 text-[11.5px] text-slate-300 hover:border-[var(--gx-accent)] hover:text-white transition-colors text-left"
                  >
                    {quick}
                  </button>
                ))}
              </div>

              <div className="flex flex-col gap-3 flex-1">
                {messages.map((m) => (
                  <div
                    key={m.id}
                    className={`rounded-xl border p-3.5 flex flex-col gap-2 ${
                      m.role === 'user'
                        ? 'border-[var(--gx-accent)]/40 bg-[var(--gx-accent-soft)]'
                        : m.role === 'peer'
                        ? 'border-purple-400/40 bg-purple-500/10'
                        : 'border-white/10 bg-white/[0.025]'
                    }`}
                  >
                    <div className="flex items-center justify-between text-[11px]">
                      <span className="font-semibold text-[var(--gx-accent2)]">{m.senderLabel}</span>
                      <span className="text-slate-500">{m.timestamp}</span>
                    </div>

                    {m.toolCalls && m.toolCalls.length > 0 && (
                      <div className="flex flex-wrap gap-1.5">
                        {m.toolCalls.map((tc, idx) => (
                          <span
                            key={idx}
                            className={`inline-flex items-center gap-1 rounded-md border px-2 py-0.5 text-[10.5px] ${
                              tc.ok
                                ? 'border-emerald-400/35 bg-emerald-500/15 text-emerald-200'
                                : 'border-amber-400/35 bg-amber-500/15 text-amber-200'
                            }`}
                          >
                            <Wrench className="h-2.5 w-2.5" /> {tc.summary}
                          </span>
                        ))}
                      </div>
                    )}

                    <p className="text-xs text-slate-200 leading-relaxed whitespace-pre-wrap">{m.text}</p>
                  </div>
                ))}
              </div>
            </>
          )}

          {drawerTab === 'config' && (
            <div className="flex flex-col gap-4">
              <div className="rounded-2xl border border-white/10 bg-white/[0.025] p-4 flex flex-col gap-3">
                <div className="flex items-center justify-between">
                  <h3 className="font-display text-sm font-bold text-white">Local AI Server</h3>
                  <span className="text-[11px] text-emerald-300">No Cloud Account Needed</span>
                </div>
                <div className="flex flex-wrap gap-2">
                  <button
                    type="button"
                    onClick={() => onChangeEndpointUrl('http://127.0.0.1:11434/v1')}
                    className={`rounded-lg border px-3 py-1.5 text-xs ${
                      endpointUrl.includes('11434')
                        ? 'border-[var(--gx-accent)] bg-[var(--gx-accent-soft)] text-white'
                        : 'border-white/12 bg-black/30 text-slate-300'
                    }`}
                  >
                    Ollama
                  </button>
                  <button
                    type="button"
                    onClick={() => onChangeEndpointUrl('http://127.0.0.1:1234/v1')}
                    className={`rounded-lg border px-3 py-1.5 text-xs ${
                      endpointUrl.includes('1234')
                        ? 'border-[var(--gx-accent)] bg-[var(--gx-accent-soft)] text-white'
                        : 'border-white/12 bg-black/30 text-slate-300'
                    }`}
                  >
                    LM Studio
                  </button>
                </div>
                <input
                  type="text"
                  value={endpointUrl}
                  onChange={(e) => onChangeEndpointUrl(e.target.value)}
                  aria-label="Local AI server address"
                  className="w-full rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 font-mono text-xs text-white outline-none focus:border-[var(--gx-accent)]"
                />
                <div className="flex items-center justify-between text-xs text-slate-400">
                  <span>Auto-sleep when idle</span>
                  <select
                    aria-label="Idle sleep timer"
                    value={keepAlive}
                    onChange={(e) => setKeepAlive(e.target.value)}
                    className="rounded-lg border border-white/12 bg-[#060a12] px-2.5 py-1 text-xs text-white"
                  >
                    <option value="2m">2 minutes</option>
                    <option value="5m">5 minutes</option>
                    <option value="10m">10 minutes</option>
                    <option value="30m">30 minutes</option>
                  </select>
                </div>
              </div>

              <div className="rounded-2xl border border-white/10 bg-white/[0.025] p-4 flex flex-col gap-3">
                <div className="flex items-center justify-between">
                  <h3 className="font-display text-sm font-bold text-white flex items-center gap-2">
                    <Cpu className="h-4 w-4 text-[var(--gx-accent)]" /> Local AI Models
                  </h3>
                </div>

                <div className="flex flex-col gap-2">
                  {LOCAL_AI_MODELS.map((m) => {
                    const active = selectedModelTag === m.tag;
                    return (
                      <button
                        key={m.tag}
                        type="button"
                        onClick={() => {
                          onChangeModelTag(m.tag);
                          if (preset === 'off') onChangePreset('local_abliterated');
                        }}
                        className={`rounded-xl border p-3 text-left transition-all flex flex-wrap items-center justify-between gap-2 ${
                          active
                            ? 'border-[var(--gx-accent)] bg-[var(--gx-accent-soft)]'
                            : 'border-white/10 bg-black/30 hover:border-white/25'
                        }`}
                      >
                        <div>
                          <div className="text-xs font-semibold text-white">{m.label}</div>
                          <div className="mt-0.5 font-mono text-[11px] text-slate-400">{m.tag}</div>
                        </div>
                        <span className="font-mono text-xs font-semibold text-[var(--gx-accent2)] tabular-nums">
                          ~{m.vramGb.toFixed(1)} GB
                        </span>
                      </button>
                    );
                  })}
                </div>

                <form
                  onSubmit={(e) => {
                    e.preventDefault();
                    if (!customTagInput.trim()) return;
                    onChangeModelTag(customTagInput.trim());
                    if (preset === 'off') onChangePreset('local_abliterated');
                    setCustomTagInput('');
                  }}
                  className="flex gap-2 pt-1"
                >
                  <input
                    type="text"
                    value={customTagInput}
                    onChange={(e) => setCustomTagInput(e.target.value)}
                    placeholder="Custom model name..."
                    aria-label="Custom model name"
                    className="flex-1 rounded-xl border border-white/12 bg-[#060a12] px-3 py-2 font-mono text-xs text-white outline-none focus:border-[var(--gx-accent)]"
                  />
                  <button
                    type="submit"
                    className="rounded-xl border border-[var(--gx-accent)]/50 bg-[var(--gx-accent-soft)] px-3.5 py-2 text-xs font-semibold text-white"
                  >
                    Use
                  </button>
                </form>
              </div>

              <div className="rounded-2xl border border-white/10 bg-white/[0.025] p-4 flex flex-col gap-2.5">
                <h3 className="font-display text-sm font-bold text-white">Reply Style</h3>
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                  {AI_PERSONAS.map((per) => (
                    <button
                      key={per.id}
                      type="button"
                      onClick={() => onChangePersonaId(per.id)}
                      className={`rounded-xl border p-3 text-left transition-all ${
                        personaId === per.id
                          ? 'border-[var(--gx-accent)] bg-[var(--gx-accent-soft)]'
                          : 'border-white/10 bg-black/25 hover:border-white/25'
                      }`}
                    >
                      <div className="text-xs font-semibold text-white">{per.name}</div>
                      <div className="mt-0.5 text-[11px] text-slate-400">{per.summary}</div>
                    </button>
                  ))}
                </div>
              </div>
            </div>
          )}

          {drawerTab === 'toolkit' && (
            <div className="flex flex-col gap-3">
              <div className="flex items-center justify-between text-xs text-slate-400">
                <span>Choose which actions the optional assistant is allowed to run.</span>
                <span className="font-mono text-[var(--gx-accent2)]">{enabledToolsCount} active</span>
              </div>
              <div className="flex flex-col gap-2">
                {tools.map((tool) => (
                  <label
                    key={tool.id}
                    className="flex items-center justify-between gap-3 rounded-xl border border-white/10 bg-white/[0.025] px-3.5 py-2.5 cursor-pointer hover:border-white/20"
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="text-xs font-semibold text-white">{tool.name}</span>
                        <span className="text-[10.5px] uppercase tracking-wider text-slate-500">{tool.category}</span>
                      </div>
                      <div className="text-[11px] text-slate-400">{tool.description}</div>
                    </div>
                    <input
                      type="checkbox"
                      checked={tool.enabled}
                      onChange={() => onToggleTool(tool.id)}
                      className="h-4 w-4 accent-[var(--gx-accent)] shrink-0"
                    />
                  </label>
                ))}
              </div>
            </div>
          )}
        </div>

        {preset !== 'off' && drawerTab === 'assistant' && (
          <form onSubmit={handleSend} className="flex items-center gap-2 border-t border-white/10 bg-[#0b111d] p-4">
            <input
              type="text"
              value={chatInput}
              onChange={(e) => setChatInput(e.target.value)}
              placeholder="Ask about your games, saves, or Quest..."
              aria-label="Assistant prompt input"
              className="flex-1 rounded-xl border border-white/12 bg-[#060a12] px-3.5 py-2.5 text-xs text-white outline-none focus:border-[var(--gx-accent)]"
            />
            <button
              type="submit"
              className="inline-flex items-center gap-1.5 rounded-xl bg-[var(--gx-accent)] px-4 py-2.5 text-xs font-semibold text-slate-950 hover:opacity-90"
            >
              <Send className="h-3.5 w-3.5" /> Send
            </button>
          </form>
        )}

        {preset === 'off' && (
          <div className="flex items-center justify-between border-t border-white/10 bg-[#0b111d] px-5 py-3 text-xs text-slate-400">
            <span className="inline-flex items-center gap-1.5 text-emerald-300">
              <CheckCircle2 className="h-4 w-4" /> Runs directly without AI
            </span>
            <span className="text-[11px]">Off</span>
          </div>
        )}
      </div>
    </div>
  );
}
