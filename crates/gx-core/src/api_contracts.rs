//! Daemon HTTP/WS API payload contracts for `gx` v0.9.5.
//!
//! Preserves existing `/deck`, `/quest`, `/hud`, and wireless Quest ADB routes
//! while defaulting strictly to standalone on-device operation (zero Shadow PC dependency).

use crate::mandates::{PreferredDiscFormat, TargetOs, VaultSourceKind};
use crate::{GX_USER_AGENT, GX_VERSION};
use serde::{Deserialize, Serialize};

/// `POST /api/convert/rvz` request body.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ConvertRvzRequest {
    pub input_path: String,
    pub output_path: Option<String>,
    pub game_id: Option<String>,
    /// Defaults to `false` so original `.rvz` stays intact.
    #[serde(default)]
    pub delete_source: bool,
}

/// `POST /api/convert/rvz` response body.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConvertRvzResponse {
    pub ok: bool,
    pub job_id: String,
    pub lane: String,
    pub coalesced: bool,
}

/// `POST /api/jobs/:job_id/cancel` response body.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CancelJobResponse {
    pub ok: bool,
    pub job_id: String,
    pub signalled: bool,
}

/// `GET /api/info` daemon metadata for `v0.9.5`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonVersionInfo {
    pub ok: bool,
    pub version: String,
    pub user_agent: String,
    pub host_os: TargetOs,
    pub standalone_on_device: bool,
    pub default_source: VaultSourceKind,
    pub preferred_disc_format: PreferredDiscFormat,
    pub ai_enabled: bool,
    pub nod_engine_enabled: bool,
}

impl Default for DaemonVersionInfo {
    fn default() -> Self {
        let host_os = TargetOs::current_host();
        Self {
            ok: true,
            version: GX_VERSION.to_string(),
            user_agent: GX_USER_AGENT.to_string(),
            host_os,
            standalone_on_device: true,
            default_source: VaultSourceKind::LocalVault,
            preferred_disc_format: PreferredDiscFormat::default_for_os(host_os),
            ai_enabled: false, // Standalone deterministic core by default
            nod_engine_enabled: cfg!(feature = "nod-engine"),
        }
    }
}
