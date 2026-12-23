//! `gx-core` — Standalone, deterministic core library for `gx` v0.9.7.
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

pub const GX_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GX_USER_AGENT: &str = concat!("gxmesh/", env!("CARGO_PKG_VERSION"));
pub const DAEMON_DEFAULT_PORT: u16 = 8780;
pub const VIRTUAL_LAN_SUBNET: &str = "10.77.0.0/16";
pub const DEFAULT_QUEST_ADB: &str = "10.77.0.2:5555";
pub const CANONICAL_ANDROID_ROOT: &str = "/storage/emulated/0/GxMesh/";
pub const WAKELOCK_TAG: &str = "gxmesh:anchor_wakelock";

/// Read real available physical RAM in bytes from `/proc/meminfo` (`MemAvailable:`),
/// excluding swap and virtual RAM Plus. Returns `None` on non-Linux hosts or if unreadable.
pub fn read_available_ram_bytes() -> Option<u64> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemAvailable:") {
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return kb.checked_mul(1024);
        }
    }
    None
}
