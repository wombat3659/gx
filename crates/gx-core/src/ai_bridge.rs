//! Step B4 — Strictly Optional Open AI Interface Core + Selectable `agy` Preset.
//!
//! Global Guardrail:
//! * `AiMode::Disabled` is the default. The entire `gx` core (vault, layout, dedup,
//!   RVZ->ISO, save backup/sync, integrity verify, Drive sync, Quest ADB) boots and
//!   operates 100% deterministically with zero AI dependency.
//! * Provider-agnostic OpenAI-compatible HTTP endpoint (works with local Ollama,
//!   LM Studio, llama.cpp, vLLM, or remote providers — zero Shadow PC assumption).
//! * Dual-protocol tool parser: supports both native JSON `tool_calls` AND universal
//!   `<gx_tool>{"name":"...","arguments":{...}}</gx_tool>` fallback for text-only /
//!   abliterated models.

use crate::mandates::AiMode;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiConfig {
    pub mode: AiMode,
    pub endpoint_url: String,
    pub model_tag: String,
    pub keep_alive_sec: u64,
    pub persona: String,
    pub custom_system_prompt: Option<String>,
    pub enabled_tools: Vec<String>,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            mode: AiMode::Disabled,
            endpoint_url: "http://127.0.0.1:11434/v1".into(),
            model_tag: String::new(),
            keep_alive_sec: 300,
            persona: "clean".into(),
            custom_system_prompt: None,
            enabled_tools: default_tool_names(),
        }
    }
}

impl AiConfig {
    pub fn is_enabled(&self) -> bool {
        self.mode != AiMode::Disabled
    }

    pub fn agy_preset(endpoint_url: impl Into<String>) -> Self {
        Self {
            mode: AiMode::AgyPreset,
            endpoint_url: endpoint_url.into(),
            model_tag: "agy-copilot".into(),
            ..Self::default()
        }
    }
}

pub fn default_tool_names() -> Vec<String> {
    vec![
        "get_status",
        "list_games",
        "pull_game",
        "check_ports",
        "update_ports",
        "convert_rvz",
        "verify_vault",
        "list_installed",
        "uninstall_game",
        "list_saves",
        "backup_saves",
        "restore_saves",
        "quest_control",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedToolCall {
    pub name: String,
    #[serde(default)]
    pub arguments: Value,
}

/// Extracts `<gx_tool>{"name":"...","arguments":{...}}</gx_tool>` blocks from model text
/// for text-only or abliterated local models that do not emit structured JSON `tool_calls`.
pub fn parse_gx_tool_tags(response_text: &str) -> Vec<ParsedToolCall> {
    const OPEN: &str = "<gx_tool>";
    const CLOSE: &str = "</gx_tool>";

    let mut calls = Vec::new();
    let mut rest = response_text;
    while let Some(start) = rest.find(OPEN) {
        let after_open = &rest[start + OPEN.len()..];
        let Some(end) = after_open.find(CLOSE) else {
            break;
        };
        let raw_json = after_open[..end].trim();
        if let Ok(parsed) = serde_json::from_str::<ParsedToolCall>(raw_json) {
            calls.push(parsed);
        }
        rest = &after_open[end + CLOSE.len()..];
    }
    calls
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_ai_is_default_and_gx_tool_tag_parses_cleanly() {
        let cfg = AiConfig::default();
        assert!(!cfg.is_enabled());
        assert_eq!(cfg.mode, AiMode::Disabled);

        let agy = AiConfig::agy_preset("http://127.0.0.1:8780/mcp");
        assert!(agy.is_enabled());
        assert_eq!(agy.mode, AiMode::AgyPreset);

        let sample = r#"Checking your saves now.
<gx_tool>{"name":"backup_saves","arguments":{"game_id":"zelda-mm","os":"android"}}</gx_tool>
Done!"#;
        let parsed = parse_gx_tool_tags(sample);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].name, "backup_saves");
        assert_eq!(parsed[0].arguments["game_id"], "zelda-mm");
    }
}
