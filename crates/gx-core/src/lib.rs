//! `gx-core` — Standalone, deterministic core library for `gx` v0.9.5.
//!
//! Global architectural invariants:
//! * Zero mandatory AI dependency: core vault, queue, conversion, layout, dedup,
//!   saves, and verification run 100% deterministically with AI disabled.
//! * Zero reliance on Shadow PC or any hardcoded desktop host: every device
//!   operates standalone against its local vault and direct Google Drive.

pub mod ai_bridge;
pub mod api_contracts;
pub mod dedup;
pub mod mandates;
pub mod port_registry;
pub mod queue;
pub mod rvz_convert;
pub mod save_sync;
pub mod vault_db;
pub mod vault_layout;
pub mod vault_verify;

pub const GX_VERSION: &str = "0.9.5";
pub const GX_USER_AGENT: &str = "gxmesh/0.9.5";
pub const DAEMON_DEFAULT_PORT: u16 = 8780;
pub const VIRTUAL_LAN_SUBNET: &str = "10.77.0.0/16";
pub const DEFAULT_QUEST_ADB: &str = "10.77.0.2:5555";
pub const CANONICAL_ANDROID_ROOT: &str = "/storage/emulated/0/GxMesh/";
pub const WAKELOCK_TAG: &str = "gxmesh:anchor_wakelock";
