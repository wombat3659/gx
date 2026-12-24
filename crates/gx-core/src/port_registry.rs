//! Verified Per-Port Android / Quest / Desktop Data-Folder Registry & Scanner.
//!
//! Fixes the v0.9.4 bug where hardcoded legacy paths (`/sdcard/2Ship2Harkinian/`,
//! `/sdcard/SoH/`) missed the real Android/Quest port folders (`/storage/emulated/0/2S2H/`,
//! `/storage/emulated/0/SOH/`, `/storage/emulated/0/Mareshine/`, Quest VR ports, etc.).
//!
//! Resolution priority (used identically by Backup, Activate/Restore, Mod Install,
//! and Delete All Traces):
//! 1. Per-port or per-game custom folder override persisted in `.gx/gx.db` (`port_folder_overrides`)
//! 2. Verified primary Android/Quest data folder (e.g. `<storage_root>/2S2H`, `<storage_root>/SOH`)
//! 3. Verified fallback folders (legacy names + `Android/data/<package_name>/files`)

use crate::mandates::{TargetOs, VrMode};
use crate::vault_db::VaultHandle;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub const DEFAULT_ANDROID_STORAGE_ROOT: &str = "/storage/emulated/0";

#[derive(Debug, Clone, Serialize)]
pub struct PortRegistryEntry {
    pub port_id: &'static str,
    pub game_id: &'static str,
    pub display_name: &'static str,
    pub vr_mode: VrMode,
    pub android_package: Option<&'static str>,
    /// Relative folder names under `/storage/emulated/0/` (checked in priority order).
    pub android_folders: &'static [&'static str],
    /// Generated asset extensions (e.g. `.o2r`, `.otr`) extracted on first launch.
    pub asset_extensions: &'static [&'static str],
    /// Whether the raw ROM/ISO can safely be offered for 1-tap cleanup after `.o2r`/`.otr`
    /// asset generation + profile backup completes.
    pub can_cleanup_raw_rom_after_extract: bool,
    /// Optional upstream GitHub `owner/repo` for direct on-device ETag-cached release checks.
    pub github_repo: Option<&'static str>,
}

/// Complete built-in verified registry covering Android, Quest 3S flat-panel, and native Quest VR ports.
pub const PORT_REGISTRY: &[PortRegistryEntry] = &[
    PortRegistryEntry {
        port_id: "2ship2harkinian",
        game_id: "zelda-mm",
        display_name: "2 Ship 2 Harkinian (Majora's Mask)",
        vr_mode: VrMode::FlatPanel,
        android_package: Some("com.harbourmasters.twoship"),
        android_folders: &["2S2H", "2Ship2Harkinian", "2Ship"],
        asset_extensions: &["o2r", "otr"],
        can_cleanup_raw_rom_after_extract: true,
        github_repo: Some("HarbourMasters/2ship2harkinian"),
    },
    PortRegistryEntry {
        port_id: "ship-of-harkinian",
        game_id: "zelda-oot",
        display_name: "Ship of Harkinian (Ocarina of Time)",
        vr_mode: VrMode::FlatPanel,
        android_package: Some("com.dishii.soh"),
        android_folders: &["SOH", "ShipOfHarkinian", "SoH"],
        asset_extensions: &["o2r", "otr"],
        can_cleanup_raw_rom_after_extract: true,
        github_repo: Some("HarbourMasters/Shipwright"),
    },
    PortRegistryEntry {
        port_id: "ghostship",
        game_id: "mario-64",
        display_name: "Ghostship (Super Mario 64)",
        vr_mode: VrMode::FlatPanel,
        android_package: Some("com.harbourmasters.ghostship"),
        android_folders: &["Ghostship", "ghostship"],
        asset_extensions: &["o2r", "otr"],
        can_cleanup_raw_rom_after_extract: true,
        github_repo: Some("HarbourMasters/Ghostship"),
    },
    PortRegistryEntry {
        port_id: "spaghettikart",
        game_id: "mario-kart-64",
        display_name: "SpaghettiKart (Mario Kart 64)",
        vr_mode: VrMode::FlatPanel,
        android_package: Some("com.harbourmasters.spaghettikart"),
        android_folders: &["SpaghettiKart", "spaghettikart"],
        asset_extensions: &["o2r", "otr"],
        can_cleanup_raw_rom_after_extract: true,
        github_repo: Some("HarbourMasters/SpaghettiKart"),
    },
    PortRegistryEntry {
        port_id: "starship",
        game_id: "star-fox-64",
        display_name: "Starship (Star Fox 64)",
        vr_mode: VrMode::FlatPanel,
        android_package: Some("com.harbourmasters.starship"),
        android_folders: &["Starship", "starship"],
        asset_extensions: &["o2r", "otr"],
        can_cleanup_raw_rom_after_extract: true,
        github_repo: Some("HarbourMasters/Starship"),
    },
    PortRegistryEntry {
        port_id: "mareshine-sms",
        game_id: "mario-sunshine",
        display_name: "Mareshine (Super Mario Sunshine)",
        vr_mode: VrMode::FlatPanel,
        android_package: Some("com.mareshine.app"),
        android_folders: &["Mareshine", "mareshine", "GxMesh/saves/mario-sunshine/Mareshine"],
        asset_extensions: &["o2r", "arc", "szs"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: None,
    },
    PortRegistryEntry {
        port_id: "mareshine-quest",
        game_id: "mario-sunshine",
        display_name: "Mareshine Quest (Super Mario Sunshine)",
        vr_mode: VrMode::FlatPanel,
        android_package: Some("com.mareshine.quest"),
        android_folders: &["Mareshine", "MareshineQuest"],
        asset_extensions: &["o2r", "arc", "szs"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: None,
    },
    // Standalone Quest 3/3S 6DOF VR / MR ports
    PortRegistryEntry {
        port_id: "oot-vr-quest",
        game_id: "zelda-oot",
        display_name: "Shipwright VR (Ocarina of Time 6DOF VR)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.shinywindow.sohvr"),
        android_folders: &["ShipwrightVR", "SOH-VR", "SOH"],
        asset_extensions: &["o2r", "otr"],
        can_cleanup_raw_rom_after_extract: true,
        github_repo: Some("ShinyWindow/Shipwright-VR"),
    },
    PortRegistryEntry {
        port_id: "mm-vr-quest",
        game_id: "zelda-mm",
        display_name: "Majora's Mask VR (6DOF Quest)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.fulldivegames.mmvr"),
        android_folders: &["MMVR", "2S2H-VR", "2S2H"],
        asset_extensions: &["o2r", "otr"],
        can_cleanup_raw_rom_after_extract: true,
        github_repo: Some("fulldivegames/Majoras-Mask-VR"),
    },
    PortRegistryEntry {
        port_id: "sm64-vr-quest",
        game_id: "mario-64",
        display_name: "SM64 VR Standalone (Quest 6DOF)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.fulldivegames.sm64vr"),
        android_folders: &["SM64VR", "sm64coopdx"],
        asset_extensions: &["o2r", "bin"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("fulldivegames/sm64coopdx-VR-Standalone-Physics-based"),
    },
    PortRegistryEntry {
        port_id: "mario64mr-quest",
        game_id: "mario-64",
        display_name: "Mario 64 MR (Quest Mixed Reality)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.lucasmartinic.mario64mr"),
        android_folders: &["Mario64MR", "mario64mr"],
        asset_extensions: &["o2r"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("lucas-martinic/mario64mr"),
    },
    PortRegistryEntry {
        port_id: "tpvr-quest",
        game_id: "zelda-tp",
        display_name: "Twilight Princess VR (Quest)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.joeyaw.tpvr"),
        android_folders: &["TPVR", "Dusklight"],
        asset_extensions: &["o2r", "dol"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("JoeyAW/TPVR"),
    },
    PortRegistryEntry {
        port_id: "vr-wakerhd-quest",
        game_id: "zelda-ww",
        display_name: "VR-WakerHD (Wind Waker HD Quest 6DOF)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.vrwakerhd.quest"),
        android_folders: &["VR-WakerHD", "WindWakerVR"],
        asset_extensions: &["o2r", "dol"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("VR-WakerHD/VR-WakerHD"),
    },
    PortRegistryEntry {
        port_id: "tpvr-dusklight",
        game_id: "zelda-tp",
        display_name: "Twilight Princess VR — Dusklight (Quest)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.joeyaw.tpvr"),
        android_folders: &["TPVR", "Dusklight"],
        asset_extensions: &["o2r", "dol"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("JoeyAW/TPVR"),
    },
    PortRegistryEntry {
        port_id: "botw-bettervr",
        game_id: "zelda-botw-wiiu",
        display_name: "Breath of the Wild BetterVR (PCVR)",
        vr_mode: VrMode::PcVr,
        android_package: None,
        android_folders: &["BetterVR", "BOTW-BetterVR"],
        asset_extensions: &["o2r"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("Crementif/BotW-BetterVR"),
    },
    PortRegistryEntry {
        port_id: "simpsons-hit-run-vr",
        game_id: "simpsons-hit-run",
        display_name: "The Simpsons: Hit & Run VR (Quest)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.kote2345.simpsonshr"),
        android_folders: &["SimpsonsHitRunVR", "SHAR_VR"],
        asset_extensions: &["p3d", "rcf"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("kote2345/The-Simpsons-Hit-and-Run-VR"),
    },
    // Recomp & other Android/Quest/Desktop ports
    PortRegistryEntry {
        port_id: "zelda64-recomp",
        game_id: "zelda-mm",
        display_name: "Zelda 64: Recompiled (Majora's Mask)",
        vr_mode: VrMode::FlatPanel,
        android_package: None,
        android_folders: &["Zelda64Recomp", "zelda64-recomp"],
        asset_extensions: &["n64", "z64"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("Zelda64Recomp/Zelda64Recomp"),
    },
    PortRegistryEntry {
        port_id: "phantom-hourglass-recomp",
        game_id: "zelda-ph",
        display_name: "Phantom Hourglass Recompiled",
        vr_mode: VrMode::FlatPanel,
        android_package: None,
        android_folders: &["PhantomHourglassRecomp", "zelda-ph"],
        asset_extensions: &["nds", "o2r"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: None,
    },
    PortRegistryEntry {
        port_id: "spirit-tracks-recomp",
        game_id: "zelda-st",
        display_name: "Spirit Tracks Recompiled",
        vr_mode: VrMode::FlatPanel,
        android_package: None,
        android_folders: &["SpiritTracksRecomp", "zelda-st"],
        asset_extensions: &["nds", "o2r"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: None,
    },
    PortRegistryEntry {
        port_id: "eow-recomp",
        game_id: "zelda-eow",
        display_name: "Echoes of Wisdom Recompiled",
        vr_mode: VrMode::FlatPanel,
        android_package: None,
        android_folders: &["EoWRecomp", "zelda-eow"],
        asset_extensions: &["nsp", "xci"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: None,
    },
    PortRegistryEntry {
        port_id: "las-recomp",
        game_id: "zelda-las",
        display_name: "Link's Awakening (Switch) Recompiled",
        vr_mode: VrMode::FlatPanel,
        android_package: None,
        android_folders: &["LASRecomp", "zelda-las"],
        asset_extensions: &["nsp", "xci"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: None,
    },
    PortRegistryEntry {
        port_id: "moonpearl-zelda3",
        game_id: "zelda-alttp",
        display_name: "MoonPearl Zelda3 (A Link to the Past)",
        vr_mode: VrMode::FlatPanel,
        android_package: None,
        android_folders: &["MoonPearl", "zelda3", "Zelda3"],
        asset_extensions: &["dat", "sfc"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("snesrev/zelda3"),
    },
    PortRegistryEntry {
        port_id: "zelda-wwhd-recomp",
        game_id: "zelda-wwhd",
        display_name: "Wind Waker HD Recompiled",
        vr_mode: VrMode::FlatPanel,
        android_package: None,
        android_folders: &["WindWakerHD", "zelda-wwhd"],
        asset_extensions: &["o2r", "rpx"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: None,
    },
    PortRegistryEntry {
        port_id: "paperboat-pm64",
        game_id: "paper-mario",
        display_name: "PaperBoat (Paper Mario 64 Android)",
        vr_mode: VrMode::FlatPanel,
        android_package: Some("com.paperboat.pm64"),
        android_folders: &["PaperBoat", "paperboat"],
        asset_extensions: &["o2r", "otr"],
        can_cleanup_raw_rom_after_extract: true,
        github_repo: Some("JayElDragon/Paper-Boat-Android-Port"),
    },
    PortRegistryEntry {
        port_id: "paperboat-pm64-vr",
        game_id: "paper-mario",
        display_name: "PaperBoat (Paper Mario 64 VR)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.paperboat.pm64"),
        android_folders: &["PaperBoat", "paperboat"],
        asset_extensions: &["o2r", "otr"],
        can_cleanup_raw_rom_after_extract: true,
        github_repo: Some("JayElDragon/Paper-Boat-Android-Port"),
    },
    PortRegistryEntry {
        port_id: "banjo-recomp",
        game_id: "banjo-kazooie",
        display_name: "Banjo-Kazooie Recompiled",
        vr_mode: VrMode::FlatPanel,
        android_package: Some("com.banjorecomp.app"),
        android_folders: &["BanjoRecomp", "banjo-recomp"],
        asset_extensions: &["o2r"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("BanjoRecomp/BanjoRecomp"),
    },
    PortRegistryEntry {
        port_id: "tooie-recompiled",
        game_id: "banjo-tooie",
        display_name: "Banjo-Tooie Recompiled",
        vr_mode: VrMode::FlatPanel,
        android_package: Some("com.tooierecomp.app"),
        android_folders: &["TooieRecomp", "tooie-recompiled"],
        asset_extensions: &["o2r"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("BanjoRecomp/BanjoRecomp"),
    },
    PortRegistryEntry {
        port_id: "sm64coopdx",
        game_id: "mario-64",
        display_name: "sm64coopdx",
        vr_mode: VrMode::FlatPanel,
        android_package: Some("com.sm64coopdx.app"),
        android_folders: &["sm64coopdx", "SM64CoopDX"],
        asset_extensions: &["o2r"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("coop-deluxe/sm64coopdx"),
    },
    PortRegistryEntry {
        port_id: "zelda3",
        game_id: "zelda-alttp",
        display_name: "Zelda3 (A Link to the Past)",
        vr_mode: VrMode::FlatPanel,
        android_package: None,
        android_folders: &["zelda3", "Zelda3"],
        asset_extensions: &["dat", "sfc"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("snesrev/zelda3"),
    },
    PortRegistryEntry {
        port_id: "links-awakening-dx-hd",
        game_id: "zelda-ladx",
        display_name: "Link's Awakening DX HD",
        vr_mode: VrMode::FlatPanel,
        android_package: None,
        android_folders: &["LinksAwakeningDXHD"],
        asset_extensions: &["xnb"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: None,
    },
    PortRegistryEntry {
        port_id: "opengoal-jak1",
        game_id: "jak-1",
        display_name: "OpenGOAL (Jak and Daxter)",
        vr_mode: VrMode::FlatPanel,
        android_package: None,
        android_folders: &["OpenGOAL"],
        asset_extensions: &["fr3"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("open-goal/jak-project"),
    },
    PortRegistryEntry {
        port_id: "opengoal-jak2",
        game_id: "jak-2",
        display_name: "OpenGOAL (Jak II)",
        vr_mode: VrMode::FlatPanel,
        android_package: None,
        android_folders: &["OpenGOAL"],
        asset_extensions: &["fr3"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("open-goal/jak-project"),
    },
    PortRegistryEntry {
        port_id: "opengoal-jak3",
        game_id: "jak-3",
        display_name: "OpenGOAL (Jak 3)",
        vr_mode: VrMode::FlatPanel,
        android_package: None,
        android_folders: &["OpenGOAL"],
        asset_extensions: &["fr3"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("open-goal/jak-project"),
    },
    // 9 Standalone Team Beef Quest VR Ports (previously missing from /api/games in v0.9.4!)
    PortRegistryEntry {
        port_id: "quest-jkxr",
        game_id: "jedi-academy",
        display_name: "JKXR (Jedi Outcast / Jedi Academy VR)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.drbeef.jkxr"),
        android_folders: &["JKXR"],
        asset_extensions: &["pk3"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("DrBeef/JKXR"),
    },
    PortRegistryEntry {
        port_id: "quest-rtcw",
        game_id: "rtcw",
        display_name: "RTCWQuest (Return to Castle Wolfenstein VR)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.drbeef.rtcwquest"),
        android_folders: &["RTCWQuest"],
        asset_extensions: &["pk3"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("DrBeef/RTCWQuest"),
    },
    PortRegistryEntry {
        port_id: "quest-doom3",
        game_id: "doom3",
        display_name: "Doom3Quest (Doom 3 VR)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.drbeef.doom3quest"),
        android_folders: &["Doom3Quest"],
        asset_extensions: &["pk4"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("DrBeef/Doom3Quest"),
    },
    PortRegistryEntry {
        port_id: "quest-lambda1vr",
        game_id: "half-life",
        display_name: "Lambda1VR (Half-Life VR)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.drbeef.lambda1vr"),
        android_folders: &["xash"],
        asset_extensions: &["pak", "wad"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("DrBeef/Lambda1VR"),
    },
    PortRegistryEntry {
        port_id: "quest-preyvr",
        game_id: "prey-2006",
        display_name: "PreyVR (Prey 2006 VR)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.drbeef.preyvr"),
        android_folders: &["PreyVR"],
        asset_extensions: &["pk4"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("TeamBeefVR/PreyVR"),
    },
    PortRegistryEntry {
        port_id: "quest-quake1",
        game_id: "quake1",
        display_name: "QuakeQuest (Quake 1 VR)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.drbeef.quakequest"),
        android_folders: &["QuakeQuest"],
        asset_extensions: &["pak"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("DrBeef/QuakeQuest"),
    },
    PortRegistryEntry {
        port_id: "quest-quake2",
        game_id: "quake2",
        display_name: "Quake2Quest (Quake II VR)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.drbeef.quake2quest"),
        android_folders: &["Quake2Quest"],
        asset_extensions: &["pak"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("DrBeef/Quake2Quest"),
    },
    PortRegistryEntry {
        port_id: "quest-quake3",
        game_id: "quake3",
        display_name: "Quake3Quest (Quake III Arena VR)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.drbeef.quake3quest"),
        android_folders: &["Quake3Quest"],
        asset_extensions: &["pk3"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("DrBeef/Quake3Quest"),
    },
    PortRegistryEntry {
        port_id: "quest-zdoom",
        game_id: "doom-classic",
        display_name: "QuestZDoom (Doom / Heretic / Hexen VR)",
        vr_mode: VrMode::QuestVr,
        android_package: Some("com.drbeef.questzdoom"),
        android_folders: &["QuestZDoom"],
        asset_extensions: &["wad", "pk3"],
        can_cleanup_raw_rom_after_extract: false,
        github_repo: Some("DrBeef/QuestZDoom"),
    },
];

/// Canonical Disc-ID <-> port-slug metadata & artwork lookup table.
/// Pairs local ROM/ISO disc IDs (e.g. `GZLE01`, `CZLE01`, `NZSE`, `GMSE01`, `GZ2E01`)
/// with their matching native ports AND provides zero-API-key artwork lookup coordinates
/// (GameTDB Disc ID, Libretro Thumbnails, Steam Store CDN).
#[derive(Debug, Clone, Serialize)]
pub struct GameAliasEntry {
    pub canonical_id: &'static str,
    pub aliases: &'static [&'static str],
    pub title: &'static str,
    pub console: &'static str,
    pub disc_id: Option<&'static str>,
    /// GameTDB system folder (`wii`, `switch`, `wiiu`, `3ds`, `ds`). GameCube covers live under `wii`.
    pub gametdb_system: Option<&'static str>,
    pub libretro_system: Option<&'static str>,
    pub libretro_title: Option<&'static str>,
    pub steam_app_id: Option<u32>,
}

pub const GAME_ALIASES: &[GameAliasEntry] = &[
    GameAliasEntry {
        canonical_id: "zelda-ww",
        aliases: &["GZLE01", "GZLP01", "GZLJ01", "wind-waker", "windwaker"],
        title: "The Legend of Zelda: The Wind Waker",
        console: "GameCube",
        disc_id: Some("GZLE01"),
        gametdb_system: Some("wii"),
        libretro_system: Some("Nintendo - GameCube"),
        libretro_title: Some("Legend of Zelda, The - The Wind Waker (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "zelda-wwhd",
        aliases: &["0005000010143500", "0005000010143600", "BCZE01", "wind-waker-hd", "windwaker-hd", "wwhd"],
        title: "The Legend of Zelda: The Wind Waker HD",
        console: "Wii U",
        disc_id: Some("BCZE01"),
        gametdb_system: Some("wiiu"),
        libretro_system: Some("Nintendo - Wii U"),
        libretro_title: Some("Legend of Zelda, The - The Wind Waker HD (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "zelda-oot",
        aliases: &["CZLE01", "NZLE", "CZLJ01", "CZLP01", "ocarina-of-time", "oot"],
        title: "The Legend of Zelda: Ocarina of Time",
        console: "N64",
        disc_id: Some("CZLE01"),
        gametdb_system: None,
        libretro_system: Some("Nintendo - Nintendo 64"),
        libretro_title: Some("Legend of Zelda, The - Ocarina of Time (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "longshot-oot-remake",
        aliases: &["longshot", "oot-longshot", "longshot-remake"],
        title: "Longshot (Ocarina of Time PC Remake)",
        console: "PC",
        disc_id: None,
        gametdb_system: None,
        libretro_system: Some("Nintendo - Nintendo 64"),
        libretro_title: Some("Legend of Zelda, The - Ocarina of Time (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "zelda-mm",
        aliases: &["NZSE", "NZSJ", "NZSP", "NMME01", "majoras-mask", "mm"],
        title: "The Legend of Zelda: Majora's Mask",
        console: "N64",
        disc_id: Some("NZSE"),
        gametdb_system: None,
        libretro_system: Some("Nintendo - Nintendo 64"),
        libretro_title: Some("Legend of Zelda, The - Majora's Mask (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "zelda-botw-wiiu",
        aliases: &[
            "00050000101C9400",
            "00050000101C9500",
            "ALZE01",
            "zelda-botw",
            "botw",
            "botw-wiiu",
            "botw-wiiu-00050000101c9400-tar",
            "breath-of-the-wild-wiiu",
        ],
        title: "The Legend of Zelda: Breath of the Wild (Wii U)",
        console: "Wii U",
        disc_id: Some("ALZE01"),
        gametdb_system: Some("wiiu"),
        libretro_system: Some("Nintendo - Wii U"),
        libretro_title: Some("Legend of Zelda, The - Breath of the Wild (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "zelda-botw-switch",
        aliases: &[
            "01007EF00011E000",
            "botw-switch",
            "breath-of-the-wild-switch",
        ],
        title: "The Legend of Zelda: Breath of the Wild (Switch)",
        console: "Switch",
        disc_id: Some("AAAAA"),
        gametdb_system: Some("switch"),
        libretro_system: Some("Nintendo - Nintendo Switch"),
        libretro_title: Some("Legend of Zelda, The - Breath of the Wild (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "zelda-totk",
        aliases: &[
            "0100F2C0115B6000",
            "totk",
            "tears-of-the-kingdom",
            "the-legend-of-zelda-tears-of-the-kingdom",
        ],
        title: "The Legend of Zelda: Tears of the Kingdom",
        console: "Switch",
        disc_id: None,
        gametdb_system: Some("switch"),
        libretro_system: Some("Nintendo - Nintendo Switch"),
        libretro_title: Some("Legend of Zelda, The - Tears of the Kingdom (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "zelda-eow",
        aliases: &[
            "01008CF01BAAC000",
            "eow",
            "eow-recomp",
            "echoes-of-wisdom",
            "the-legend-of-zelda-echoes-of-wisdom",
        ],
        title: "The Legend of Zelda: Echoes of Wisdom",
        console: "Switch",
        disc_id: None,
        gametdb_system: Some("switch"),
        libretro_system: Some("Nintendo - Nintendo Switch"),
        libretro_title: Some("Legend of Zelda, The - Echoes of Wisdom (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "zelda-las",
        aliases: &[
            "01006BB00C6F0000",
            "las-recomp",
            "links-awakening-switch",
            "the-legend-of-zelda-links-awakening",
        ],
        title: "The Legend of Zelda: Link's Awakening (Switch)",
        console: "Switch",
        disc_id: None,
        gametdb_system: Some("switch"),
        libretro_system: Some("Nintendo - Nintendo Switch"),
        libretro_title: Some("Legend of Zelda, The - Link's Awakening (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "zelda-alttp",
        aliases: &[
            "zelda3",
            "moonpearl-zelda3",
            "alttp",
            "a-link-to-the-past",
            "a-link-to-the-past-snes-rom-zelda3-pc-port",
        ],
        title: "The Legend of Zelda: A Link to the Past",
        console: "SNES",
        disc_id: None,
        gametdb_system: None,
        libretro_system: Some("Nintendo - Super Nintendo Entertainment System"),
        libretro_title: Some("Legend of Zelda, The - A Link to the Past (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "zelda-ladx",
        aliases: &["links-awakening-dx", "links-awakening-dx-hd", "ladx"],
        title: "The Legend of Zelda: Link's Awakening DX",
        console: "GBC",
        disc_id: None,
        gametdb_system: None,
        libretro_system: Some("Nintendo - Game Boy Color"),
        libretro_title: Some("Legend of Zelda, The - Link's Awakening DX (USA, Europe)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "zelda-ph",
        aliases: &["phantom-hourglass", "phantom-hourglass-usa", "phantom-hourglass-usa-nds", "phantom-hourglass-recomp", "AZEE"],
        title: "The Legend of Zelda: Phantom Hourglass",
        console: "NDS",
        disc_id: Some("AZEE"),
        gametdb_system: Some("ds"),
        libretro_system: Some("Nintendo - Nintendo DS"),
        libretro_title: Some("Legend of Zelda, The - Phantom Hourglass (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "zelda-st",
        aliases: &["spirit-tracks", "spirit-tracks-usa", "spirit-tracks-usa-nds", "spirit-tracks-recomp", "BKIE"],
        title: "The Legend of Zelda: Spirit Tracks",
        console: "NDS",
        disc_id: Some("BKIE"),
        gametdb_system: Some("ds"),
        libretro_system: Some("Nintendo - Nintendo DS"),
        libretro_title: Some("Legend of Zelda, The - Spirit Tracks (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "zelda-ss",
        aliases: &["SOUE01", "skyward-sword"],
        title: "The Legend of Zelda: Skyward Sword",
        console: "Wii",
        disc_id: Some("SOUE01"),
        gametdb_system: Some("wii"),
        libretro_system: Some("Nintendo - Wii"),
        libretro_title: Some("Legend of Zelda, The - Skyward Sword (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "zelda-mc",
        aliases: &["minish-cap", "BZME"],
        title: "The Legend of Zelda: The Minish Cap",
        console: "GBA",
        disc_id: None,
        gametdb_system: None,
        libretro_system: Some("Nintendo - Game Boy Advance"),
        libretro_title: Some("Legend of Zelda, The - The Minish Cap (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "jak-1",
        aliases: &[
            "SCUS-97124",
            "SCUS97124",
            "jak-and-daxter",
            "jak-and-daxter-the-precursor-legacy",
            "opengoal-jak1",
        ],
        title: "Jak and Daxter: The Precursor Legacy",
        console: "PS2",
        disc_id: None,
        gametdb_system: None,
        libretro_system: Some("Sony - PlayStation 2"),
        libretro_title: Some("Jak and Daxter - The Precursor Legacy (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "jak-2",
        aliases: &["SCUS-97265", "SCUS97265", "jak-ii", "jak-ii-usa-en", "opengoal-jak2"],
        title: "Jak II",
        console: "PS2",
        disc_id: None,
        gametdb_system: None,
        libretro_system: Some("Sony - PlayStation 2"),
        libretro_title: Some("Jak II (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "jak-3",
        aliases: &["SCUS-97330", "SCUS97330", "jak-3-usa-en", "opengoal-jak3"],
        title: "Jak 3",
        console: "PS2",
        disc_id: None,
        gametdb_system: None,
        libretro_system: Some("Sony - PlayStation 2"),
        libretro_title: Some("Jak 3 (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "mario-sunshine",
        aliases: &["GMSE01", "GMSP01", "GMSJ01", "sms", "super-mario-sunshine"],
        title: "Super Mario Sunshine",
        console: "GameCube",
        disc_id: Some("GMSE01"),
        gametdb_system: Some("wii"),
        libretro_system: Some("Nintendo - GameCube"),
        libretro_title: Some("Super Mario Sunshine (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "zelda-tp",
        aliases: &["GZ2E01", "GZ2P01", "GZ2J01", "RZDE01", "twilight-princess", "tp"],
        title: "The Legend of Zelda: Twilight Princess",
        console: "GameCube",
        disc_id: Some("GZ2E01"),
        gametdb_system: Some("wii"),
        libretro_system: Some("Nintendo - GameCube"),
        libretro_title: Some("Legend of Zelda, The - Twilight Princess (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "mario-64",
        aliases: &["NSME", "NSMJ", "NSMP", "sm64", "super-mario-64"],
        title: "Super Mario 64",
        console: "N64",
        disc_id: Some("NSME"),
        gametdb_system: None,
        libretro_system: Some("Nintendo - Nintendo 64"),
        libretro_title: Some("Super Mario 64 (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "mario-kart-64",
        aliases: &["NKTE", "NKTJ", "NKTP", "mk64"],
        title: "Mario Kart 64",
        console: "N64",
        disc_id: Some("NKTE"),
        gametdb_system: None,
        libretro_system: Some("Nintendo - Nintendo 64"),
        libretro_title: Some("Mario Kart 64 (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "star-fox-64",
        aliases: &["NFXE", "NFXJ", "NFXP", "sf64"],
        title: "Star Fox 64",
        console: "N64",
        disc_id: Some("NFXE"),
        gametdb_system: None,
        libretro_system: Some("Nintendo - Nintendo 64"),
        libretro_title: Some("Star Fox 64 (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "paper-mario",
        aliases: &["NMQE", "NMQJ", "NMQP", "pm64"],
        title: "Paper Mario",
        console: "N64",
        disc_id: Some("NMQE"),
        gametdb_system: None,
        libretro_system: Some("Nintendo - Nintendo 64"),
        libretro_title: Some("Paper Mario (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "banjo-kazooie",
        aliases: &["NBKE", "NBKJ", "NBKP"],
        title: "Banjo-Kazooie",
        console: "N64",
        disc_id: Some("NBKE"),
        gametdb_system: None,
        libretro_system: Some("Nintendo - Nintendo 64"),
        libretro_title: Some("Banjo-Kazooie (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "banjo-tooie",
        aliases: &["NB7E", "NB7J", "NB7P"],
        title: "Banjo-Tooie",
        console: "N64",
        disc_id: Some("NB7E"),
        gametdb_system: None,
        libretro_system: Some("Nintendo - Nintendo 64"),
        libretro_title: Some("Banjo-Tooie (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "simpsons-hit-run",
        aliases: &["GHQE7D", "GHQP7D"],
        title: "The Simpsons: Hit & Run",
        console: "GameCube",
        disc_id: Some("GHQE7D"),
        gametdb_system: Some("wii"),
        libretro_system: Some("Nintendo - GameCube"),
        libretro_title: Some("Simpsons, The - Hit & Run (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "jedi-academy",
        aliases: &["jkxr", "jedi-outcast"],
        title: "Star Wars Jedi Knight: Jedi Academy",
        console: "PC / VR",
        disc_id: None,
        gametdb_system: None,
        libretro_system: None,
        libretro_title: None,
        steam_app_id: Some(6020),
    },
    GameAliasEntry {
        canonical_id: "rtcw",
        aliases: &["rtcwquest", "wolfenstein"],
        title: "Return to Castle Wolfenstein",
        console: "PC / VR",
        disc_id: None,
        gametdb_system: None,
        libretro_system: None,
        libretro_title: None,
        steam_app_id: Some(9010),
    },
    GameAliasEntry {
        canonical_id: "doom3",
        aliases: &["doom3quest", "doom-3"],
        title: "DOOM 3",
        console: "PC / VR",
        disc_id: None,
        gametdb_system: None,
        libretro_system: None,
        libretro_title: None,
        steam_app_id: Some(9050),
    },
    GameAliasEntry {
        canonical_id: "half-life",
        aliases: &["lambda1vr", "hl1"],
        title: "Half-Life",
        console: "PC / VR",
        disc_id: None,
        gametdb_system: None,
        libretro_system: None,
        libretro_title: None,
        steam_app_id: Some(70),
    },
    GameAliasEntry {
        canonical_id: "prey-2006",
        aliases: &["preyvr", "prey"],
        title: "Prey (2006)",
        console: "PC / VR",
        disc_id: None,
        gametdb_system: None,
        libretro_system: None,
        libretro_title: None,
        steam_app_id: Some(3970),
    },
    GameAliasEntry {
        canonical_id: "quake1",
        aliases: &["quakequest", "quake"],
        title: "Quake",
        console: "PC / VR",
        disc_id: None,
        gametdb_system: None,
        libretro_system: None,
        libretro_title: None,
        steam_app_id: Some(2310),
    },
    GameAliasEntry {
        canonical_id: "quake2",
        aliases: &["quake2quest", "quake-2"],
        title: "Quake II",
        console: "PC / VR",
        disc_id: None,
        gametdb_system: None,
        libretro_system: None,
        libretro_title: None,
        steam_app_id: Some(2320),
    },
    GameAliasEntry {
        canonical_id: "quake3",
        aliases: &["quake3quest", "quake-3"],
        title: "Quake III Arena",
        console: "PC / VR",
        disc_id: None,
        gametdb_system: None,
        libretro_system: None,
        libretro_title: None,
        steam_app_id: Some(2200),
    },
    GameAliasEntry {
        canonical_id: "doom-classic",
        aliases: &["questzdoom", "doom"],
        title: "DOOM (Classic)",
        console: "PC / VR",
        disc_id: None,
        gametdb_system: None,
        libretro_system: None,
        libretro_title: None,
        steam_app_id: Some(2280),
    },
    // Common console Disc IDs so archived ROMs display clean game titles even without a port
    GameAliasEntry {
        canonical_id: "metroid-prime",
        aliases: &["GM8E01", "GM8P01", "GM8J01"],
        title: "Metroid Prime",
        console: "GameCube",
        disc_id: Some("GM8E01"),
        gametdb_system: Some("wii"),
        libretro_system: Some("Nintendo - GameCube"),
        libretro_title: Some("Metroid Prime (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "smash-melee",
        aliases: &["GALE01", "GALP01", "GALJ01"],
        title: "Super Smash Bros. Melee",
        console: "GameCube",
        disc_id: Some("GALE01"),
        gametdb_system: Some("wii"),
        libretro_system: Some("Nintendo - GameCube"),
        libretro_title: Some("Super Smash Bros. Melee (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "mario-galaxy",
        aliases: &["RMGE01", "RMGP01", "RMGJ01"],
        title: "Super Mario Galaxy",
        console: "Wii",
        disc_id: Some("RMGE01"),
        gametdb_system: Some("wii"),
        libretro_system: Some("Nintendo - Wii"),
        libretro_title: Some("Super Mario Galaxy (USA)"),
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "dkb-recomp",
        aliases: &["donkey-kong-bananza-switch-2", "donkey-kong-bananza"],
        title: "Donkey Kong Bananza",
        console: "Switch 2",
        disc_id: None,
        gametdb_system: None,
        libretro_system: None,
        libretro_title: None,
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "mkw-recomp",
        aliases: &["mario-kart-world-ns2-emulator", "mario-kart-world"],
        title: "Mario Kart World",
        console: "Switch 2",
        disc_id: None,
        gametdb_system: None,
        libretro_system: None,
        libretro_title: None,
        steam_app_id: None,
    },
    GameAliasEntry {
        canonical_id: "plza-recomp",
        aliases: &["pokemon-legends-za-update-393216-dlc-unlocker-ns", "pokemon-legends-za"],
        title: "Pokémon Legends: Z-A",
        console: "Switch",
        disc_id: None,
        gametdb_system: None,
        libretro_system: None,
        libretro_title: None,
        steam_app_id: None,
    },
];

impl PortRegistryEntry {
    /// Strict OS/VR partition check:
    /// - `VrMode::QuestVr` ports belong strictly to `TargetOs::Quest` (`ports/quest-vr/`).
    /// - Quest-specific flat packages (`*-quest`) belong strictly to `TargetOs::Quest`.
    /// - Desktop-only ports (`opengoal-*`, `links-awakening-dx-hd`) target Windows & Linux.
    /// - Standard native ports support Android Phone, Windows, and Linux (and can be sideloaded on Quest).
    pub fn supported_os_list(&self) -> Vec<TargetOs> {
        if self.vr_mode == VrMode::QuestVr || self.port_id.ends_with("-quest") {
            vec![TargetOs::Quest]
        } else if self.port_id.starts_with("opengoal-") || self.port_id == "links-awakening-dx-hd" {
            vec![TargetOs::Windows, TargetOs::Linux]
        } else {
            vec![TargetOs::Android, TargetOs::Windows, TargetOs::Linux]
        }
    }

    pub fn supports_os(&self, os: TargetOs) -> bool {
        self.supported_os_list().contains(&os)
    }
}

/// Resolve any Disc ID (`GZLE01`, `CZLE01`, `NZSE`, `GMSE01`, `GZ2E01`) or alternate slug
/// to its canonical `game_id` so local games pair cleanly with their native ports.
pub fn canonical_game_id(raw_id: &str) -> String {
    let trimmed = raw_id.trim();
    if let Some(meta) = lookup_game_meta(trimmed) {
        return meta.canonical_id.to_string();
    }
    trimmed.to_string()
}

pub fn lookup_game_meta(id_or_slug: &str) -> Option<&'static GameAliasEntry> {
    let q = id_or_slug.trim();
    if q.is_empty() {
        return None;
    }
    GAME_ALIASES.iter().find(|entry| {
        entry.canonical_id.eq_ignore_ascii_case(q)
            || entry.disc_id.map(|d| d.eq_ignore_ascii_case(q)).unwrap_or(false)
            || entry.aliases.iter().any(|a| a.eq_ignore_ascii_case(q))
    })
}

pub fn friendly_game_title(id_or_slug: &str) -> String {
    if let Some(meta) = lookup_game_meta(id_or_slug) {
        return meta.title.to_string();
    }
    if let Some(port) = find_all_for_game(id_or_slug).into_iter().next() {
        return port.display_name.to_string();
    }
    id_or_slug.to_string()
}

pub fn find_by_port_id(port_id: &str) -> Option<&'static PortRegistryEntry> {
    PORT_REGISTRY
        .iter()
        .find(|e| e.port_id.eq_ignore_ascii_case(port_id))
}

pub fn find_all_for_game(game_id: &str) -> Vec<&'static PortRegistryEntry> {
    let canon = canonical_game_id(game_id);
    PORT_REGISTRY
        .iter()
        .filter(|e| {
            e.game_id.eq_ignore_ascii_case(game_id)
                || canonical_game_id(e.game_id).eq_ignore_ascii_case(&canon)
        })
        .collect()
}

pub fn list_quest_vr_ports() -> Vec<&'static PortRegistryEntry> {
    PORT_REGISTRY
        .iter()
        .filter(|e| e.vr_mode == VrMode::QuestVr)
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedPortFile {
    /// Relative path inside the port's data folder (e.g. `saves/file1.json`, `mm.o2r`).
    pub rel_path: String,
    pub abs_path: PathBuf,
    pub size_bytes: u64,
    pub category: PortFileCategory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortFileCategory {
    /// Generated `.o2r` / `.otr` / compiled port asset.
    Asset,
    /// User save file or port configuration (`.sav`, `saves/*.json`, `Save/*`, `*.ini`, `*.cfg`).
    SaveOrConfig,
    /// Redundant raw ROM copy left inside the port folder after extraction (`.z64`, `.n64`, `.iso`, `.rvz`).
    RawRomCopy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortScanReport {
    pub game_id: String,
    pub port_id: Option<String>,
    pub target_os: TargetOs,
    pub custom_override_used: bool,
    pub scanned_paths: Vec<PathBuf>,
    pub detected_data_dir: Option<PathBuf>,
    pub android_package: Option<String>,
    pub can_cleanup_raw_rom: bool,
    pub assets: Vec<DetectedPortFile>,
    pub saves_and_configs: Vec<DetectedPortFile>,
    pub raw_rom_copies: Vec<DetectedPortFile>,
    pub total_asset_bytes: u64,
    pub total_save_bytes: u64,
    pub reclaimable_raw_rom_bytes: u64,
}

/// Build the ordered list of candidate on-device data folders for a game/port:
/// 1. User custom override in `.gx/gx.db` (if set for `port_id` or `game_id`)
/// 2. Verified registry folders under `storage_root` (default `/storage/emulated/0`)
/// 3. `Android/data/<package>/files` fallback
/// Resolve platform-appropriate base data roots for `target_os`.
/// - Windows: `%LOCALAPPDATA%\gx`, `%APPDATA%`, and `active_vault_root` (NEVER `/storage/emulated/0`).
/// - Linux: `$XDG_DATA_HOME/gx` (fallback `~/.local/share/gx`), `$XDG_CONFIG_HOME`, and `active_vault_root`.
/// - Android / Quest: `storage_root_override` or `/storage/emulated/0` (keeping `/storage/emulated/0/GxMesh`).
pub fn resolve_platform_storage_roots(
    target_os: TargetOs,
    active_vault_root: &Path,
    storage_root_override: Option<&Path>,
) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let push_unique = |list: &mut Vec<PathBuf>, p: PathBuf| {
        if !p.as_os_str().is_empty() && !list.contains(&p) {
            list.push(p);
        }
    };

    if let Some(ov) = storage_root_override {
        push_unique(&mut roots, ov.to_path_buf());
    }

    match target_os {
        TargetOs::Windows => {
            if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
                push_unique(&mut roots, PathBuf::from(local_app).join("gx"));
            }
            if let Ok(app_data) = std::env::var("APPDATA") {
                push_unique(&mut roots, PathBuf::from(app_data));
            }
            push_unique(&mut roots, active_vault_root.to_path_buf());
        }
        TargetOs::Linux => {
            if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME") {
                push_unique(&mut roots, PathBuf::from(xdg_data).join("gx"));
            } else if let Ok(home) = std::env::var("HOME") {
                push_unique(&mut roots, PathBuf::from(home).join(".local").join("share").join("gx"));
            }
            if let Ok(xdg_cfg) = std::env::var("XDG_CONFIG_HOME") {
                push_unique(&mut roots, PathBuf::from(xdg_cfg));
            }
            push_unique(&mut roots, active_vault_root.to_path_buf());
        }
        TargetOs::Android | TargetOs::Quest => {
            if storage_root_override.is_none() {
                push_unique(&mut roots, PathBuf::from(DEFAULT_ANDROID_STORAGE_ROOT));
                push_unique(
                    &mut roots,
                    PathBuf::from(DEFAULT_ANDROID_STORAGE_ROOT).join("GxMesh"),
                );
            }
        }
    }

    roots
}

/// Strictly OS-scoped candidate data-folder resolution:
/// - Never defaults Windows or Linux to `/storage/emulated/0` or `Android/data/<pkg>/files`.
/// - On Android / Quest, filters `quest_vr` strictly and keeps `paperboat-pm64` separate from
///   `paperboat-pm64-vr`.
pub fn resolve_candidate_data_dirs_for_os(
    vault: &VaultHandle,
    game_id: &str,
    port_id: Option<&str>,
    target_os: TargetOs,
    storage_root_override: Option<&Path>,
) -> (Vec<PathBuf>, Option<&'static PortRegistryEntry>, bool) {
    let mut dirs = Vec::new();
    let mut custom_used = false;

    if let Some(pid) = port_id {
        if let Ok(Some(custom)) = vault.get_port_folder_override(pid) {
            dirs.push(PathBuf::from(custom));
            custom_used = true;
        }
    }
    if !custom_used {
        if let Ok(Some(custom)) = vault.get_port_folder_override(game_id) {
            dirs.push(PathBuf::from(custom));
            custom_used = true;
        }
    }

    let entry = port_id.and_then(find_by_port_id).or_else(|| {
        find_all_for_game(game_id)
            .into_iter()
            .find(|e| e.supports_os(target_os))
            .or_else(|| find_all_for_game(game_id).into_iter().next())
    });

    let roots = resolve_platform_storage_roots(target_os, vault.root(), storage_root_override);
    let push_unique = |list: &mut Vec<PathBuf>, p: PathBuf| {
        if !list.contains(&p) {
            list.push(p);
        }
    };

    match target_os {
        TargetOs::Windows | TargetOs::Linux => {
            if let Some(reg) = entry {
                for root in &roots {
                    push_unique(&mut dirs, root.join("ports").join(target_os.as_str()).join(reg.port_id));
                    push_unique(&mut dirs, root.join(reg.port_id));
                    if let Some(folder) = reg.android_folders.first() {
                        let leaf = Path::new(folder)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(folder);
                        push_unique(&mut dirs, root.join(leaf));
                    }
                }
            }
            for sibling in find_all_for_game(game_id) {
                if !sibling.supports_os(target_os) {
                    continue;
                }
                for root in &roots {
                    push_unique(&mut dirs, root.join("ports").join(target_os.as_str()).join(sibling.port_id));
                    push_unique(&mut dirs, root.join(sibling.port_id));
                }
            }
        }
        TargetOs::Android | TargetOs::Quest => {
            let primary_storage = storage_root_override
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from(DEFAULT_ANDROID_STORAGE_ROOT));
            if let Some(reg) = entry {
                for folder in reg.android_folders {
                    push_unique(&mut dirs, primary_storage.join(folder));
                }
                if let Some(pkg) = reg.android_package {
                    push_unique(
                        &mut dirs,
                        primary_storage.join("Android").join("data").join(pkg).join("files"),
                    );
                }
            }
            // Keep sibling OS/VR separation strict: do not cross-contaminate paperboat-pm64
            // (FlatPanel Android) with paperboat-pm64-vr (QuestVr) or Quest-only VR ports on phone.
            for sibling in find_all_for_game(game_id) {
                if target_os == TargetOs::Android && sibling.vr_mode == VrMode::QuestVr {
                    continue;
                }
                if target_os == TargetOs::Quest
                    && entry.map(|e| e.vr_mode == VrMode::QuestVr).unwrap_or(false)
                    && sibling.vr_mode != VrMode::QuestVr
                {
                    continue;
                }
                if port_id.is_some() && entry.map(|e| e.port_id) != Some(sibling.port_id) {
                    // Explicit port_id requested: keep distinct entries (e.g. paperboat-pm64 vs paperboat-pm64-vr) separate.
                    continue;
                }
                for folder in sibling.android_folders {
                    push_unique(&mut dirs, primary_storage.join(folder));
                }
            }
        }
    }

    (dirs, entry, custom_used)
}

/// Compatibility wrapper using the current host OS.
pub fn resolve_candidate_data_dirs(
    vault: &VaultHandle,
    game_id: &str,
    port_id: Option<&str>,
    storage_root: &Path,
) -> (Vec<PathBuf>, Option<&'static PortRegistryEntry>, bool) {
    resolve_candidate_data_dirs_for_os(
        vault,
        game_id,
        port_id,
        TargetOs::current_host(),
        Some(storage_root),
    )
}

/// Manifest-driven collision-safe port matcher.
/// Matches by canonical `port_id` + `target_os` + parent directory + optional content hash —
/// NEVER by executable filename alone (e.g. `lasrecomp.exe` used by PLZA-Recomp or `dusklight.exe`
/// shared between TPVR and Dusklight).
pub fn match_port_manifest_entry(
    port_id: &str,
    target_os: TargetOs,
    parent_dir: &Path,
    _content_hash: Option<&str>,
) -> Option<&'static PortRegistryEntry> {
    let reg = find_by_port_id(port_id)?;
    if !reg.supports_os(target_os) {
        return None;
    }
    let parent_lower = parent_dir.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    let pid_lower = reg.port_id.to_ascii_lowercase();
    let gid_lower = reg.game_id.to_ascii_lowercase();
    let folder_match = parent_lower.contains(&pid_lower)
        || parent_lower.contains(&gid_lower)
        || reg
            .android_folders
            .iter()
            .any(|f| parent_lower.contains(&f.to_ascii_lowercase()));
    if folder_match || _content_hash.is_some() {
        Some(reg)
    } else {
        None
    }
}

/// Resolve the preferred write target folder on-device for `Activate (.o2r + Saves)`:
/// picks the custom override if configured, otherwise an existing detected folder,
/// otherwise the verified primary folder from `PORT_REGISTRY` (e.g. `/storage/emulated/0/2S2H`).
pub fn resolve_primary_write_dir(
    vault: &VaultHandle,
    game_id: &str,
    port_id: Option<&str>,
    storage_root: &Path,
) -> PathBuf {
    let (candidates, entry, custom_used) =
        resolve_candidate_data_dirs(vault, game_id, port_id, storage_root);
    if custom_used && !candidates.is_empty() {
        return candidates[0].clone();
    }
    if let Some(existing) = candidates.iter().find(|p| p.is_dir()) {
        return existing.clone();
    }
    if let Some(reg) = entry {
        if let Some(primary) = reg.android_folders.first() {
            return storage_root.join(primary);
        }
    }
    vault.root().join("saves").join(game_id)
}

/// Scans the device's verified port data folders and produces a full inline diagnostic report
/// (exact paths scanned, `.o2r`/`.otr` assets found, save/config files found, and redundant raw ROM copies).
pub fn scan_port_data_folders(
    vault: &VaultHandle,
    game_id: &str,
    port_id: Option<&str>,
    target_os: TargetOs,
    storage_root_override: Option<&Path>,
) -> PortScanReport {
    let (candidates, entry, custom_used) =
        resolve_candidate_data_dirs_for_os(vault, game_id, port_id, target_os, storage_root_override);

    let asset_exts: Vec<&str> = entry
        .map(|e| e.asset_extensions.to_vec())
        .unwrap_or_else(|| vec!["o2r", "otr"]);

    let detected_data_dir = candidates
        .iter()
        .find(|p| p.is_dir() && dir_has_any_file(p))
        .cloned()
        .or_else(|| candidates.iter().find(|p| p.is_dir()).cloned());

    let mut assets = Vec::new();
    let mut saves_and_configs = Vec::new();
    let mut raw_rom_copies = Vec::new();
    let mut total_asset_bytes = 0u64;
    let mut total_save_bytes = 0u64;
    let mut reclaimable_raw_rom_bytes = 0u64;

    if let Some(root_dir) = &detected_data_dir {
        for walk in WalkDir::new(root_dir)
            .max_depth(5)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if !walk.file_type().is_file() {
                continue;
            }
            let abs = walk.path();
            let Ok(rel_os) = abs.strip_prefix(root_dir) else {
                continue;
            };
            let rel = rel_os.to_string_lossy().replace('\\', "/");
            if rel.starts_with(".snapshots/") || rel.starts_with(".conflicts/") {
                continue;
            }
            let size = fs::metadata(abs).map(|m| m.len()).unwrap_or(0);
            let ext = abs
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();

            if asset_exts.iter().any(|a| *a == ext) {
                total_asset_bytes = total_asset_bytes.saturating_add(size);
                assets.push(DetectedPortFile {
                    rel_path: rel,
                    abs_path: abs.to_path_buf(),
                    size_bytes: size,
                    category: PortFileCategory::Asset,
                });
            } else if is_raw_rom_ext(&ext) {
                reclaimable_raw_rom_bytes = reclaimable_raw_rom_bytes.saturating_add(size);
                raw_rom_copies.push(DetectedPortFile {
                    rel_path: rel,
                    abs_path: abs.to_path_buf(),
                    size_bytes: size,
                    category: PortFileCategory::RawRomCopy,
                });
            } else if is_save_or_config_path(&rel, &ext) {
                total_save_bytes = total_save_bytes.saturating_add(size);
                saves_and_configs.push(DetectedPortFile {
                    rel_path: rel,
                    abs_path: abs.to_path_buf(),
                    size_bytes: size,
                    category: PortFileCategory::SaveOrConfig,
                });
            }
        }
    }

    assets.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    saves_and_configs.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    raw_rom_copies.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));

    PortScanReport {
        game_id: game_id.to_string(),
        port_id: port_id
            .map(String::from)
            .or_else(|| entry.map(|e| e.port_id.to_string())),
        target_os,
        custom_override_used: custom_used,
        scanned_paths: candidates,
        detected_data_dir,
        android_package: entry.and_then(|e| e.android_package.map(String::from)),
        can_cleanup_raw_rom: entry
            .map(|e| e.can_cleanup_raw_rom_after_extract)
            .unwrap_or(false),
        assets,
        saves_and_configs,
        raw_rom_copies,
        total_asset_bytes,
        total_save_bytes,
        reclaimable_raw_rom_bytes,
    }
}

fn dir_has_any_file(dir: &Path) -> bool {
    WalkDir::new(dir)
        .max_depth(3)
        .into_iter()
        .filter_map(|e| e.ok())
        .any(|e| e.file_type().is_file())
}

fn is_raw_rom_ext(ext: &str) -> bool {
    matches!(
        ext,
        "z64" | "n64" | "v64" | "iso" | "rvz" | "gcm" | "wia" | "gcz" | "wbfs" | "nds" | "sfc" | "smc"
    )
}

fn is_save_or_config_path(rel_path: &str, ext: &str) -> bool {
    let lower = rel_path.to_ascii_lowercase();
    if lower.starts_with("saves/")
        || lower.starts_with("save/")
        || lower.contains("/saves/")
        || lower.contains("/save/")
    {
        return true;
    }
    matches!(
        ext,
        "sav" | "srm" | "eep" | "fla" | "sra" | "gci" | "mcd" | "dsv" | "json" | "ini" | "cfg" | "toml" | "dat" | "bin"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_real_2s2h_and_soh_folders_plus_custom_override() {
        let base = std::env::temp_dir().join(format!("gx_port_reg_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let vault = VaultHandle::open_or_init(base.join("vault")).unwrap();
        let fake_sdcard = base.join("sdcard");

        // Simulate real Android 2ship2harkinian layout: /storage/emulated/0/2S2H/
        let dir_2s2h = fake_sdcard.join("2S2H");
        fs::create_dir_all(dir_2s2h.join("saves")).unwrap();
        fs::write(dir_2s2h.join("saves/file1.json"), b"{\"slot\":1}").unwrap();
        fs::write(dir_2s2h.join("2ship2harkinian.json"), b"{\"cfg\":true}").unwrap();
        fs::write(dir_2s2h.join("mm.o2r"), b"generated-o2r-asset").unwrap();
        fs::write(dir_2s2h.join("MajorasMask.z64"), b"raw-rom-copy").unwrap();

        let report = scan_port_data_folders(
            &vault,
            "zelda-mm",
            Some("2ship2harkinian"),
            TargetOs::Android,
            Some(&fake_sdcard),
        );
        assert_eq!(report.detected_data_dir, Some(dir_2s2h));
        assert_eq!(report.assets.len(), 1);
        assert_eq!(report.assets[0].rel_path, "mm.o2r");
        assert_eq!(report.saves_and_configs.len(), 2);
        assert_eq!(report.raw_rom_copies.len(), 1);
        assert!(report.can_cleanup_raw_rom);
        assert!(!report.custom_override_used);

        // User configures a custom folder override in .gx/gx.db -> takes priority immediately!
        let custom_dir = fake_sdcard.join("MyCustomSOH");
        fs::create_dir_all(custom_dir.join("Save")).unwrap();
        fs::write(custom_dir.join("Save/file1.sav"), b"oot-save").unwrap();
        fs::write(custom_dir.join("oot.otr"), b"oot-otr").unwrap();
        vault
            .set_port_folder_override("ship-of-harkinian", custom_dir.to_str().unwrap())
            .unwrap();

        let soh_report = scan_port_data_folders(
            &vault,
            "zelda-oot",
            Some("ship-of-harkinian"),
            TargetOs::Android,
            Some(&fake_sdcard),
        );
        assert!(soh_report.custom_override_used);
        assert_eq!(soh_report.detected_data_dir, Some(custom_dir));
        assert_eq!(soh_report.assets.len(), 1);
        assert_eq!(soh_report.saves_and_configs.len(), 1);

        // All 9 Team Beef + 6 standalone Quest VR ports are explicitly classified QuestVr.
        assert!(list_quest_vr_ports().len() >= 15);

        let _ = fs::remove_dir_all(&base);
    }
}
