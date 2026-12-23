//! Architectural mandates & canonical mirrored vault invariants enforced by `gx` itself.
//!
//! All layout rules, tiered encryption rules, standalone device-first defaults,
//! and runner/VR classifications live here so Sections 1–5 share a single source
//! of truth with zero Shadow PC coupling.

use serde::{Deserialize, Serialize};

/// Canonical relative directory roots inside every mirrored vault (Local / Drive / SD / exFAT USB).
/// Only relative paths are ever stored in `.gx/vault.json` and `.gx/gx.db`.
pub const DIR_GAMES: &str = "games";
pub const DIR_SAVES: &str = "saves";
pub const DIR_PORTS: &str = "ports";
pub const DIR_MODS: &str = "mods";
pub const DIR_ART: &str = "art";
pub const DIR_SYSTEM: &str = "system";
pub const DIR_INBOX: &str = "inbox";
pub const DIR_META: &str = ".gx";
pub const DIR_QUARANTINE: &str = ".gx_quarantine";

/// Canonical Google Drive runtime archive root (`gdrive:gx/archive/`).
pub const GDRIVE_CANONICAL_ROOT: &str = "gx/archive";
/// Read-only legacy Google Drive fallback when `gx/archive/` does not exist yet.
pub const GDRIVE_LEGACY_ROOT: &str = "Archive_01";
/// Development folder on Google Drive that MUST ALWAYS be ignored by the runtime app.
pub const GDRIVE_IGNORED_DEV_DIR: &str = "gx/development";

/// All canonical top-level folders created via `create_dir_all` on vault mount.
pub const CANONICAL_DIRS: &[&str] = &[
    DIR_GAMES,
    DIR_SAVES,
    DIR_PORTS,
    DIR_MODS,
    DIR_ART,
    DIR_SYSTEM,
    DIR_INBOX,
    DIR_META,
    DIR_QUARANTINE,
];

/// Primary vault source selection.
/// Always defaults to on-device standalone storage (`LocalVault`) or direct `GoogleDrive` —
/// NEVER relies on or hardcodes a remote Shadow PC host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultSourceKind {
    LocalVault,
    GoogleDrive,
    UsbExternal,
    /// Optional generic P2P peer added explicitly by the user.
    Peer(String),
}

impl Default for VaultSourceKind {
    fn default() -> Self {
        Self::LocalVault
    }
}

/// Target-aware disc format rule stored in Device Config & runner profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreferredDiscFormat {
    /// Compact compressed archive format (default for desktop / USB / SD / Drive archive).
    Rvz,
    /// Uncompressed raw disc image.
    Iso,
    /// Keep compact `.rvz` at rest and unpack `.iso` on-device only when a native port requires raw ISO.
    OnDemand,
}

impl PreferredDiscFormat {
    pub fn default_for_os(os: TargetOs) -> Self {
        match os {
            TargetOs::Android | TargetOs::Quest => Self::OnDemand,
            TargetOs::Windows | TargetOs::Linux => Self::Rvz,
        }
    }
}

impl Default for PreferredDiscFormat {
    fn default() -> Self {
        Self::Rvz
    }
}

/// Extensible runner model: native ports are implemented now; `Emulator` is reserved
/// for future archiving phases without relying on external emulators today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunnerKind {
    NativePort,
    Emulator,
}

impl Default for RunnerKind {
    fn default() -> Self {
        Self::NativePort
    }
}

/// Explicit VR classification so standalone Quest 6DOF VR ports are cleanly
/// separated from 2D-panel Android APKs sideloaded onto Quest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VrMode {
    QuestVr,
    PcVr,
    FlatPanel,
}

impl Default for VrMode {
    fn default() -> Self {
        Self::FlatPanel
    }
}

/// Target operating system partition for OS-separated `ports/<os>/<game_id>/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetOs {
    Windows,
    Linux,
    Android,
    Quest,
}

impl TargetOs {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Android => "android",
            Self::Quest => "quest",
        }
    }

    /// Canonical folder name inside `gdrive:gx/archive/{ports,saves,mods}/<os>/`.
    pub fn drive_folder(&self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Android => "android",
            Self::Quest => "quest-vr",
        }
    }

    pub fn from_str_loose(input: &str) -> Option<Self> {
        match input.trim().to_ascii_lowercase().as_str() {
            "windows" | "win" | "win64" => Some(Self::Windows),
            "linux" | "chromebook" => Some(Self::Linux),
            "android" | "phone" => Some(Self::Android),
            "quest" | "quest-vr" | "quest_vr" | "quest3s" | "vr" => Some(Self::Quest),
            _ => None,
        }
    }

    pub fn current_host() -> Self {
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(target_os = "android")]
        {
            Self::Android
        }
        #[cfg(not(any(target_os = "windows", target_os = "android")))]
        {
            Self::Linux
        }
    }
}

/// Tiered encryption policy: games and system files only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultAssetKind {
    Game,
    System,
    Port,
    Mod,
    Save,
    Art,
    Inbox,
    Meta,
}

impl VaultAssetKind {
    /// Only `games/` and `system/` are encrypted at rest / in cloud archives.
    /// `ports/`, `mods/`, `saves/`, `art/`, `inbox/`, and `.gx/` remain plain/unencrypted.
    pub fn requires_encryption(&self) -> bool {
        matches!(self, Self::Game | Self::System)
    }

    /// Firmware, BIOS, NAND, keys, artwork, and system files MUST be excluded from the Games list.
    pub fn hidden_from_games_list(&self) -> bool {
        matches!(self, Self::System | Self::Inbox | Self::Meta) || matches!(self, Self::Art)
    }
}

/// Safe defaults for vault layout formatting (`gx layout format`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutFormatMode {
    Copy,
    Move,
}

impl Default for LayoutFormatMode {
    fn default() -> Self {
        Self::Copy
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayoutFormatDefaults {
    pub dry_run: bool,
    pub mode: LayoutFormatMode,
    pub split_clumped_archives: bool,
}

impl Default for LayoutFormatDefaults {
    fn default() -> Self {
        Self {
            dry_run: true,
            mode: LayoutFormatMode::Copy,
            split_clumped_archives: true,
        }
    }
}

/// Optional open AI provider mode (zero mandatory AI dependency).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiMode {
    Disabled,
    OpenAiCompatible,
    AgyPreset,
}

impl Default for AiMode {
    fn default() -> Self {
        Self::Disabled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiered_encryption_covers_only_games_and_system() {
        assert!(VaultAssetKind::Game.requires_encryption());
        assert!(VaultAssetKind::System.requires_encryption());

        assert!(!VaultAssetKind::Port.requires_encryption());
        assert!(!VaultAssetKind::Mod.requires_encryption());
        assert!(!VaultAssetKind::Save.requires_encryption());
        assert!(!VaultAssetKind::Inbox.requires_encryption());
        assert!(!VaultAssetKind::Meta.requires_encryption());
    }

    #[test]
    fn system_inbox_and_meta_are_hidden_from_games_list() {
        assert!(VaultAssetKind::System.hidden_from_games_list());
        assert!(VaultAssetKind::Inbox.hidden_from_games_list());
        assert!(VaultAssetKind::Meta.hidden_from_games_list());
        assert!(!VaultAssetKind::Game.hidden_from_games_list());
        assert!(!VaultAssetKind::Port.hidden_from_games_list());
    }

    #[test]
    fn standalone_safe_defaults() {
        assert_eq!(AiMode::default(), AiMode::Disabled);
        assert_eq!(RunnerKind::default(), RunnerKind::NativePort);
        assert_eq!(VaultSourceKind::default(), VaultSourceKind::LocalVault);
        assert_eq!(
            PreferredDiscFormat::default_for_os(TargetOs::Android),
            PreferredDiscFormat::OnDemand
        );
        assert_eq!(
            PreferredDiscFormat::default_for_os(TargetOs::Quest),
            PreferredDiscFormat::OnDemand
        );
        assert_eq!(
            PreferredDiscFormat::default_for_os(TargetOs::Linux),
            PreferredDiscFormat::Rvz
        );
        let layout = LayoutFormatDefaults::default();
        assert!(layout.dry_run);
        assert_eq!(layout.mode, LayoutFormatMode::Copy);
        assert!(layout.split_clumped_archives);
    }
}
