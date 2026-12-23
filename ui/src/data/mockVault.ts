import type { AbliteratedModelSpec, AiToolToggle } from '../types';

/**
 * Static configuration catalogs ONLY (no fake games, fake storage numbers, fake jobs,
 * fake conflicts, fake duplicates, or fake peers!). All live vault state is loaded directly
 * from the on-device `:8780` daemon.
 */

export const LOCAL_AI_MODELS: AbliteratedModelSpec[] = [
  {
    tag: 'huihui_ai/qwen2.5-abliterated:14b',
    label: 'Qwen 2.5 14B (Local)',
    vramGb: 10.4,
    contextK: 32,
    toolProtocol: 'Native + <gx_tool>',
  },
  {
    tag: 'huihui_ai/qwen3-abliterated:14b',
    label: 'Qwen 3 14B (Local)',
    vramGb: 10.8,
    contextK: 40,
    toolProtocol: 'Native + <gx_tool>',
  },
  {
    tag: 'huihui_ai/dolphin-llama3.1:8b',
    label: 'Dolphin Llama 3.1 8B (Fast)',
    vramGb: 6.2,
    contextK: 32,
    toolProtocol: 'Native + <gx_tool>',
  },
  {
    tag: 'hf.co/mlabonne/gemma-3-12b-it-abliterated-GGUF',
    label: 'Gemma 3 12B (GGUF)',
    vramGb: 8.8,
    contextK: 32,
    toolProtocol: '<gx_tool> Structured',
  },
];

export const AI_PERSONAS = [
  { id: 'clean', name: 'Clean & Direct', summary: 'Short, helpful answers in plain English.' },
  { id: 'casual', name: 'Friendly Guide', summary: 'Relaxed, step-by-step explanations.' },
  { id: 'minimal', name: 'Ultra-Brief', summary: 'One-line answers and quick actions.' },
];

export const INITIAL_AI_TOOLS: AiToolToggle[] = [
  { id: 'get_status', name: 'Vault Health', category: 'vault', description: 'Check vault storage and file health', enabled: true },
  { id: 'list_vault_folders', name: 'Vault Folders', category: 'vault', description: 'Inspect your organized vault folders', enabled: true },
  { id: 'list_games', name: 'Game Library', category: 'games', description: 'List games and paired ports for this device', enabled: true },
  { id: 'list_saves', name: 'Saves & Backups', category: 'saves', description: 'Check save snapshots and open conflicts', enabled: true },
  { id: 'quest_control', name: 'Quest Wireless', category: 'device', description: 'Connect to Quest 3S and adjust display settings', enabled: true },
  { id: 'list_peer_ais', name: 'Local Devices', category: 'mesh', description: 'Find other paired devices on your network', enabled: true },
];
