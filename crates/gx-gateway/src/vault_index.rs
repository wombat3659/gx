//! Real Vault Unlock, `index.7z` Decryption, Split `pkg_XXX.7z.001+` Mapping,
//! and Zero-Copy Multi-Volume 7z Reader.
//!
//! Security boundary:
//! - The user's vault passphrase lives strictly in process RAM (`GatewayState.runtime_passphrase`)
//!   and is NEVER persisted to disk, SQLite, or logs.
//! - Decryption of `index.7z` verifies the passphrase using `sevenz-rust2` (AES-256 + header
//!   encryption) and fails loudly on wrong passphrases instead of faking an unlocked state.

use crate::gdrive::{DriveArchiveCatalog, DriveGameEntry};
use gx_core::port_registry::{canonical_game_id, friendly_game_title, lookup_game_meta};
use serde::{Deserialize, Serialize};
use sevenz_rust2::{ArchiveReader, Password};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// One game/package mapping parsed from the decrypted `index.7z` manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecryptedIndexRecord {
    /// Normalized lowercase package key such as `pkg_004` or `pkg_011`.
    pub pkg_id: String,
    /// Canonical `game_id` (`zelda-mm`, `mario-sunshine`, `banjo-kazooie`, or clean slug).
    pub game_id: String,
    pub disc_id: Option<String>,
    pub title: String,
    pub console: Option<String>,
    pub size_bytes: Option<u64>,
    pub raw_filenames: Vec<String>,
}

/// Decrypted in-memory vault index returned by `POST /api/vault/unlock`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DecryptedDriveIndex {
    pub source_label: String,
    pub entry_files: Vec<String>,
    pub records: Vec<DecryptedIndexRecord>,
}

/// Split a top-level Drive filename such as `pkg_004.7z.002` or `pkg_011.7z` into
/// `(normalized_pkg_id, volume_number)`.
/// Returns `None` for non-`pkg_*` files or manifest/ports/saves helper bundles unless named `pkg_*`.
pub fn parse_pkg_volume_filename(name: &str) -> Option<(String, u32)> {
    let lower = name.trim().to_ascii_lowercase();
    if !lower.starts_with("pkg_") {
        return None;
    }
    if let Some((base, vol_str)) = lower.rsplit_once(".7z.") {
        if let Ok(vol) = vol_str.parse::<u32>() {
            return Some((base.to_string(), vol));
        }
    }
    if let Some(base) = lower.strip_suffix(".7z") {
        return Some((base.to_string(), 1));
    }
    if let Some(base) = lower.strip_suffix(".zip") {
        return Some((base.to_string(), 1));
    }
    None
}

/// Decrypt `index.7z` bytes purely in RAM with `sevenz-rust2` and return `(entry_name, utf8_text)` pairs.
/// Returns a clear user-facing error if the passphrase is wrong or the archive is unreadable.
pub fn decrypt_index_7z_bytes(
    archive_bytes: &[u8],
    passphrase: &str,
) -> Result<Vec<(String, String)>, String> {
    if archive_bytes.len() < 32 {
        return Err("index.7z appears truncated or empty.".into());
    }
    let pw = passphrase.trim();
    if pw.is_empty() {
        return Err("Enter your vault passphrase first.".into());
    }

    let mut reader = ArchiveReader::new(Cursor::new(archive_bytes), Password::from(pw)).map_err(
        |e| {
            format!(
                "Wrong vault passphrase — could not decrypt index.7z ({e})"
            )
        },
    )?;

    let mut extracted: Vec<(String, String)> = Vec::new();
    let extract_res = reader.for_each_entries(|entry, r| {
        if entry.is_directory() {
            return Ok(true);
        }
        let mut buf = Vec::new();
        r.read_to_end(&mut buf)?;
        let text = String::from_utf8_lossy(&buf).into_owned();
        if !text.trim().is_empty() {
            extracted.push((entry.name().to_string(), text));
        }
        Ok(true)
    });

    if let Err(e) = extract_res {
        return Err(format!(
            "Wrong vault passphrase or corrupted index.7z ({e})"
        ));
    }

    if extracted.is_empty() {
        return Err("index.7z decrypted with zero readable entries.".into());
    }

    Ok(extracted)
}

/// Parse any JSON, CSV/TSV, INI, or line-delimited manifest extracted from `index.7z`
/// into normalized `DecryptedIndexRecord` entries mapped to canonical `game_id`s.
pub fn parse_decrypted_index_files(files: &[(String, String)]) -> Vec<DecryptedIndexRecord> {
    let mut records = Vec::new();

    for (fname, content) in files {
        let trimmed = content.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                parse_json_index_value(&val, &mut records);
                if !records.is_empty() {
                    continue;
                }
            }
        }
        // Fallback: CSV / TSV / pipe-delimited / key=value / human-readable manifest lines
        parse_text_or_csv_index(fname, trimmed, &mut records);
    }

    // Deduplicate by (pkg_id, game_id) while preserving richest title/size metadata
    let mut dedup: Vec<DecryptedIndexRecord> = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for rec in records {
        let key = (rec.pkg_id.to_ascii_lowercase(), rec.game_id.to_ascii_lowercase());
        if seen.insert(key) {
            dedup.push(rec);
        }
    }
    dedup
}

fn parse_json_index_value(val: &serde_json::Value, out: &mut Vec<DecryptedIndexRecord>) {
    match val {
        serde_json::Value::Array(arr) => {
            for item in arr {
                if let Some(rec) = json_item_to_record(None, item) {
                    out.push(rec);
                }
            }
        }
        serde_json::Value::Object(map) => {
            // Check well-known wrapper array keys first
            for container_key in [
                "games",
                "packages",
                "pkgs",
                "entries",
                "items",
                "catalog",
                "archives",
                "files",
                "index",
            ] {
                if let Some(child) = map.get(container_key) {
                    if child.is_array() || child.is_object() {
                        parse_json_index_value(child, out);
                    }
                }
            }
            if !out.is_empty() {
                return;
            }
            // Otherwise treat the object itself as a map of `{ "pkg_001": { ... } }` or `{ "GMSE01": "pkg_004" }`
            for (k, v) in map {
                if matches!(
                    k.as_str(),
                    "version" | "schema" | "updated_at" | "created_at" | "notes" | "metadata"
                ) {
                    continue;
                }
                if let Some(rec) = json_item_to_record(Some(k.as_str()), v) {
                    out.push(rec);
                }
            }
        }
        _ => {}
    }
}

fn first_str<'a>(obj: &'a serde_json::Map<String, serde_json::Value>, keys: &[&str]) -> Option<&'a str> {
    for k in keys {
        if let Some(s) = obj.get(*k).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
            return Some(s);
        }
    }
    None
}

fn first_u64(obj: &serde_json::Map<String, serde_json::Value>, keys: &[&str]) -> Option<u64> {
    for k in keys {
        if let Some(v) = obj.get(*k) {
            if let Some(n) = v.as_u64() {
                return Some(n);
            }
            if let Some(s) = v.as_str() {
                if let Ok(n) = s.trim().parse::<u64>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn normalize_pkg_token(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'');
    if let Some((base, _)) = parse_pkg_volume_filename(trimmed) {
        return Some(base);
    }
    let low = trimmed.to_ascii_lowercase();
    if low.starts_with("pkg_") {
        let base = low
            .split('/')
            .next_back()
            .unwrap_or(&low)
            .split('.')
            .next()
            .unwrap_or(&low);
        if base.starts_with("pkg_") && base.len() > 4 {
            return Some(base.to_string());
        }
    }
    // Extract embedded `pkg_XXX` inside a path or description
    extract_pkg_id_from_text(trimmed)
}

fn extract_pkg_id_from_text(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let lower = text.to_ascii_lowercase();
    let idx = lower.find("pkg_")?;
    let mut end = idx + 4;
    while end < bytes.len() {
        let c = bytes[end] as char;
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            end += 1;
        } else {
            break;
        }
    }
    if end > idx + 4 {
        Some(lower[idx..end].to_string())
    } else {
        None
    }
}

fn json_item_to_record(
    map_key: Option<&str>,
    val: &serde_json::Value,
) -> Option<DecryptedIndexRecord> {
    if let Some(s) = val.as_str() {
        // Simple map entry: `"pkg_004": "Super Mario Sunshine (GMSE01)"` OR `"GMSE01": "pkg_004.7z.001"`
        let pkg = map_key
            .and_then(normalize_pkg_token)
            .or_else(|| normalize_pkg_token(s))?;
        let hint = if map_key.and_then(normalize_pkg_token).is_some() {
            s
        } else {
            map_key.unwrap_or(s)
        };
        return build_record(pkg, Some(hint), None, Some(hint), None, None, Vec::new());
    }

    let obj = val.as_object()?;
    let mut raw_filenames = Vec::new();
    for arr_key in ["files", "volumes", "parts", "contents", "entries", "roms"] {
        if let Some(arr) = obj.get(arr_key).and_then(|v| v.as_array()) {
            for elem in arr {
                if let Some(s) = elem.as_str() {
                    raw_filenames.push(s.to_string());
                } else if let Some(name) = elem
                    .as_object()
                    .and_then(|o| first_str(o, &["name", "filename", "path", "file"]))
                {
                    raw_filenames.push(name.to_string());
                }
            }
        }
    }

    let pkg_id = first_str(
        obj,
        &[
            "pkg",
            "pkg_id",
            "package",
            "package_id",
            "archive",
            "archive_name",
            "archive_file",
            "drive_file",
            "filename",
            "file",
            "path",
            "id",
        ],
    )
    .and_then(normalize_pkg_token)
    .or_else(|| map_key.and_then(normalize_pkg_token))
    .or_else(|| raw_filenames.iter().find_map(|f| normalize_pkg_token(f)))?;

    let raw_gid = first_str(obj, &["game_id", "slug", "canonical_id", "id"])
        .filter(|s| normalize_pkg_token(s).is_none());
    let disc_id = first_str(obj, &["disc_id", "game_code", "title_id", "code"]);
    let title = first_str(obj, &["title", "name", "game", "display_name", "label"]);
    let console = first_str(obj, &["console", "platform", "system"]);
    let size_bytes = first_u64(
        obj,
        &["size_bytes", "size", "archive_size", "total_bytes", "uncompressed_size"],
    );

    // If this package holds a list of multiple games/files (e.g. a multi-ROM pkg),
    // use the primary title/game_id if present, otherwise infer from the first file.
    let hint_from_files = raw_filenames.first().cloned();
    build_record(
        pkg_id,
        raw_gid.or(map_key.filter(|k| normalize_pkg_token(k).is_none())),
        disc_id,
        title.or(hint_from_files.as_deref()),
        console,
        size_bytes,
        raw_filenames,
    )
}

/// Split a manifest line by top-level delimiters (`|`, `\t`, `,`, `=`, `;`) while NEVER splitting
/// inside parentheses `(...)`, brackets `[...]`, or quotes `"..."` (prevents `Jak 3 (USA) (En,Fr,De)`
/// from truncating into `Jak 3 (USA) (En`!).
fn split_respecting_parens_and_quotes(input: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut in_quotes = false;

    for (idx, ch) in input.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            '(' if !in_quotes => paren_depth += 1,
            ')' if !in_quotes => paren_depth = paren_depth.saturating_sub(1),
            '[' if !in_quotes => bracket_depth += 1,
            ']' if !in_quotes => bracket_depth = bracket_depth.saturating_sub(1),
            '|' | '\t' | ',' | '=' | ';'
                if !in_quotes && paren_depth == 0 && bracket_depth == 0 =>
            {
                parts.push(&input[start..idx]);
                start = idx + ch.len_utf8();
            }
            _ => {}
        }
    }
    if start <= input.len() {
        parts.push(&input[start..]);
    }
    parts
}

/// Returns `true` for firmware archives, decryption keys (`prod.keys`/`title.keys`), BIOS files,
/// and standalone emulator packages (`lichii`, `yuzu`, `ryujinx`, `eden`, etc.) that MUST stay
/// hidden from the Games list.
pub fn is_system_or_emulator_entry(text: &str) -> bool {
    let low = text.trim().to_ascii_lowercase();
    if low.is_empty() {
        return false;
    }
    if low.ends_with(".txt") || low.contains("botw-title.txt") || low.contains("wii u (botw-title") {
        return true;
    }
    const SYSTEM_MARKERS: &[&str] = &[
        "firmware",
        "extra firmware",
        "prod.keys",
        "title.keys",
        "prodkeys",
        "titlekeys",
        "keys-",
        "keys_",
        "aes_keys",
        "lichii",
        "yuzu",
        "ryujinx",
        "suyu",
        "citron",
        "sudachi",
        "eden-emu",
        "eden_",
        "bios",
        "scph-",
        "scph1",
        "scph3",
        "scph5",
        "scph7",
        "scph9",
        "dc_boot",
        "dc_flash",
        "ps3updat",
        "nand.bin",
        "ipl.bin",
    ];
    SYSTEM_MARKERS.iter().any(|m| low.contains(m))
}

fn parse_text_or_csv_index(_fname: &str, text: &str, out: &mut Vec<DecryptedIndexRecord>) {
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("---") {
            continue;
        }
        let Some(pkg_id) = extract_pkg_id_from_text(line) else {
            continue;
        };
        // Strip the pkg token and split remaining fields while preserving `(En,Fr,De,Es,It)`!
        let cleaned = line
            .replace(&pkg_id, " ")
            .replace(&pkg_id.to_ascii_uppercase(), " ");
        let cols: Vec<&str> = split_respecting_parens_and_quotes(&cleaned)
            .into_iter()
            .map(|c| {
                c.trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .trim_start_matches(".7z.001")
                    .trim_start_matches(".7z")
                    .trim()
            })
            .filter(|c| !c.is_empty() && !c.starts_with(".7z"))
            .collect();

        let title_hint = cols
            .iter()
            .copied()
            .find(|c| c.chars().any(|ch| ch.is_ascii_alphabetic()) && c.len() >= 3)
            .or(Some(line));
        let size_bytes = cols
            .iter()
            .find_map(|c| c.parse::<u64>().ok().filter(|&n| n > 1024));

        if let Some(rec) = build_record(pkg_id, None, None, title_hint, None, size_bytes, Vec::new()) {
            out.push(rec);
        }
    }
}

fn infer_console_from_text(text: &str) -> Option<String> {
    let low = text.to_ascii_lowercase();
    if low.contains("wiiu") || low.contains("wii u") || low.contains("00050000") {
        Some("Wii U".into())
    } else if low.contains("switch") || low.contains(".nsp") || low.contains(".xci") || low.contains("0100") {
        Some("Switch".into())
    } else if low.contains("ps2") || low.contains("scus-") || low.contains("slus-") {
        Some("PS2".into())
    } else if low.contains(".rvz") || low.contains(".gcm") || low.contains("gamecube") {
        Some("GameCube".into())
    } else if low.contains(".z64") || low.contains(".n64") || low.contains(".v64") {
        Some("N64".into())
    } else if low.contains(".wbfs") {
        Some("Wii".into())
    } else if low.contains(".sfc") || low.contains(".smc") || low.contains("snes") {
        Some("SNES".into())
    } else if low.contains(".gba") {
        Some("GBA".into())
    } else if low.contains(".nds") {
        Some("NDS".into())
    } else if low.contains(".3ds") || low.contains(".cia") {
        Some("3DS".into())
    } else {
        None
    }
}

fn build_record(
    pkg_id: String,
    raw_gid: Option<&str>,
    disc_id: Option<&str>,
    title_hint: Option<&str>,
    console: Option<&str>,
    size_bytes: Option<u64>,
    raw_filenames: Vec<String>,
) -> Option<DecryptedIndexRecord> {
    // Skip non-game archive bundles (`pkg_ports`, `pkg_saves_*`) unless explicitly named as a game
    if (pkg_id.starts_with("pkg_ports") || pkg_id.starts_with("pkg_saves"))
        && raw_gid.is_none()
        && disc_id.is_none()
    {
        return None;
    }

    // Bug #13 fix: strictly exclude firmware, keys, BIOS, and standalone emulators from Games!
    if title_hint.map(is_system_or_emulator_entry).unwrap_or(false)
        || raw_gid.map(is_system_or_emulator_entry).unwrap_or(false)
        || (!raw_filenames.is_empty() && raw_filenames.iter().all(|f| is_system_or_emulator_entry(f)))
    {
        return None;
    }

    // 1. Try canonical alias match on disc_id, raw_gid, title_hint, or embedded file names
    let matched_canon = disc_id
        .and_then(|d| lookup_game_meta(d).map(|m| m.canonical_id.to_string()))
        .or_else(|| raw_gid.and_then(|g| lookup_game_meta(g).map(|m| m.canonical_id.to_string())))
        .or_else(|| title_hint.and_then(match_game_id_from_text))
        .or_else(|| raw_filenames.iter().find_map(|f| match_game_id_from_text(f)));

    let game_id = if let Some(c) = matched_canon {
        c
    } else if let Some(g) = raw_gid.filter(|s| !s.trim().is_empty()) {
        canonical_game_id(g)
    } else if let Some(t) = title_hint.filter(|s| !s.trim().is_empty()) {
        slugify_title(t)
    } else {
        pkg_id.clone()
    };

    if game_id.is_empty() || is_system_or_emulator_entry(&game_id) {
        return None;
    }

    let meta = lookup_game_meta(&game_id);
    let final_title = meta
        .map(|m| m.title.to_string())
        .or_else(|| {
            title_hint
                .map(clean_display_title)
                .filter(|t| !t.is_empty())
        })
        .unwrap_or_else(|| friendly_game_title(&game_id));
    let final_disc = disc_id
        .map(|s| s.to_ascii_uppercase())
        .or_else(|| meta.and_then(|m| m.disc_id.map(String::from)));
    let final_console = console
        .map(String::from)
        .or_else(|| title_hint.and_then(infer_console_from_text))
        .or_else(|| raw_filenames.iter().find_map(|f| infer_console_from_text(f)))
        .or_else(|| meta.map(|m| m.console.to_string()));

    let mut preserved_files = raw_filenames;
    if preserved_files.is_empty() {
        if let Some(t) = title_hint.map(str::trim).filter(|s| !s.is_empty()) {
            preserved_files.push(t.to_string());
        }
    }

    Some(DecryptedIndexRecord {
        pkg_id,
        game_id,
        disc_id: final_disc,
        title: final_title,
        console: final_console,
        size_bytes,
        raw_filenames: preserved_files,
    })
}

/// Match a human title, filename, or Disc ID inside freeform text to our canonical `GAME_ALIASES`.
pub fn match_game_id_from_text(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if let Some(m) = lookup_game_meta(trimmed) {
        return Some(m.canonical_id.to_string());
    }

    // Check 4-to-16-char Disc IDs / Wii U / Switch Title IDs embedded inside tokens
    for token in trimmed.split(|c: char| !c.is_ascii_alphanumeric()) {
        if (4..=6).contains(&token.len()) || token.len() == 16 {
            if let Some(m) = lookup_game_meta(token) {
                return Some(m.canonical_id.to_string());
            }
        }
    }

    let low = trimmed.to_ascii_lowercase();

    // Platform-specific disambiguations first so Wii U vs Switch / HD vs GC NEVER collide!
    if low.contains("breath of the wild") || low.contains("botw") {
        if low.contains("switch") || low.contains(".nsp") || low.contains(".xci") || low.contains("01007ef00011e000") {
            return Some("zelda-botw-switch".to_string());
        }
        return Some("zelda-botw-wiiu".to_string());
    }
    if low.contains("wind waker hd")
        || low.contains("windwaker hd")
        || low.contains("wind-waker-hd")
        || low.contains("wwhd")
    {
        return Some("zelda-wwhd".to_string());
    }
    if low.contains("link's awakening") || low.contains("links awakening") || low.contains("links-awakening") {
        if low.contains("dx") || low.contains("gbc") || low.contains("game boy") || low.contains("ladx") {
            return Some("zelda-ladx".to_string());
        }
        return Some("zelda-las".to_string());
    }

    let keyword_map: &[(&[&str], &str)] = &[
        // Bug #5 fix: match Longshot PC remake BEFORE `"ocarina"` so 25.6 GB pkg_005 NEVER collides with N64 `zelda-oot`!
        (&["longshot", "oot remake", "ocarina remake"], "longshot-oot-remake"),
        (&["majora", "2s2h", "2ship", "zelda64-recomp"], "zelda-mm"),
        (&["ocarina", "shipwright"], "zelda-oot"),
        (&["wind waker", "windwaker"], "zelda-ww"),
        (&["twilight princess"], "zelda-tp"),
        (&["tears of the kingdom", "totk"], "zelda-totk"),
        (&["echoes of wisdom", "eow-recomp", "eow_recomp"], "zelda-eow"),
        (&["link to the past", "a-link-to-the-past", "alttp", "zelda3", "moonpearl"], "zelda-alttp"),
        (&["ladx"], "zelda-ladx"),
        (&["las-recomp"], "zelda-las"),
        (&["phantom hourglass", "phantom-hourglass"], "zelda-ph"),
        (&["spirit tracks", "spirit-tracks"], "zelda-st"),
        (&["skyward sword", "skyward-sword"], "zelda-ss"),
        (&["minish cap", "minish-cap"], "zelda-mc"),
        (&["jak 3", "jak-3", "jak3"], "jak-3"),
        (&["jak ii", "jak-ii", "jak 2", "jak-2", "jak2"], "jak-2"),
        (&["jak and daxter", "jak-and-daxter", "jak 1", "jak-1", "jak1", "precursor legacy"], "jak-1"),
        (&["mario sunshine"], "mario-sunshine"),
        (&["mario 64", "sm64"], "mario-64"),
        (&["mario kart 64", "mk64", "spaghettikart"], "mario-kart-64"),
        (&["star fox 64", "starfox 64", "lylat wars"], "star-fox-64"),
        (&["paper mario", "paperboat"], "paper-mario"),
        (&["banjo-kazooie", "banjo kazooie"], "banjo-kazooie"),
        (&["banjo-tooie", "banjo tooie"], "banjo-tooie"),
        (&["simpsons", "hit & run", "hit and run"], "simpsons-hit-run"),
        (&["jedi academy", "jedi outcast", "jkxr"], "jedi-academy"),
        (&["castle wolfenstein", "rtcw"], "rtcw"),
        (&["doom 3", "doom3"], "doom3"),
        (&["half-life", "half life", "lambda1"], "half-life"),
        (&["prey"], "prey-2006"),
        (&["quake iii", "quake 3", "quake3"], "quake3"),
        (&["quake ii", "quake 2", "quake2"], "quake2"),
        (&["quake"], "quake1"),
        (&["doom"], "doom-classic"),
        (&["metroid prime"], "metroid-prime"),
        (&["smash bros", "melee"], "smash-melee"),
        (&["mario galaxy"], "mario-galaxy"),
    ];
    for (patterns, canon) in keyword_map {
        if patterns.iter().any(|p| low.contains(p)) {
            return Some((*canon).to_string());
        }
    }
    None
}

/// Auto-clean raw archive/ROM filenames into readable display titles (strip `.rar`/`.tar`/`.nsp`/
/// `.xci`/`.7z`/`.rvz`/`.z64`, replace `_` with spaces, remove region/language tags & Title IDs).
pub fn clean_display_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    // Strip path prefix if any
    if let Some(base) = s.rsplit(['/', '\\']).next() {
        s = base.to_string();
    }
    // Iteratively strip common archive / ROM extensions
    loop {
        let low = s.to_ascii_lowercase();
        let mut stripped = false;
        for suffix in [
            ".7z.001", ".tar.gz", ".tar.zst", ".rvz", ".iso", ".z64", ".n64", ".v64", ".nsp",
            ".xci", ".7z", ".zip", ".rar", ".tar", ".gcm", ".wbfs", ".chd", ".cia", ".3ds",
            ".nds", ".gba", ".sfc", ".smc", ".bin", ".cue",
        ] {
            if low.ends_with(suffix) && s.len() > suffix.len() {
                s.truncate(s.len() - suffix.len());
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }

    s = s.replace('_', " ");

    // Remove parenthetical / bracketed region, language, revision, or hex Title ID tags
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '(' || chars[i] == '[' {
            let close = if chars[i] == '(' { ')' } else { ']' };
            let mut j = i + 1;
            while j < chars.len() && chars[j] != close {
                j += 1;
            }
            let inner: String = chars[i + 1..j.min(chars.len())].iter().collect();
            let ilow = inner.trim().to_ascii_lowercase();
            let is_tag = ilow.is_empty()
                || matches!(
                    ilow.as_str(),
                    "usa"
                        | "us"
                        | "u"
                        | "europe"
                        | "eu"
                        | "e"
                        | "japan"
                        | "jp"
                        | "j"
                        | "world"
                        | "usa, europe"
                        | "en"
                        | "nsp"
                        | "xci"
                        | "base"
                        | "base game"
                        | "update"
                        | "dlc"
                )
                || ilow.starts_with("en,")
                || ilow.starts_with("rev ")
                || ilow.starts_with("v1.")
                || ilow.starts_with("v0.")
                || (ilow.len() == 16 && ilow.chars().all(|c| c.is_ascii_hexdigit()))
                || j == chars.len(); // unmatched truncated paren like "(En"
            if !is_tag {
                out.push(chars[i]);
                out.push_str(&inner);
                if j < chars.len() {
                    out.push(close);
                }
            }
            i = if j < chars.len() { j + 1 } else { chars.len() };
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }

    // Strip common release noise phrases and trailing 16-hex Title IDs
    let mut cleaned = out;
    for noise in [
        "Switch NSP Base Game",
        "Switch XCI Base Game",
        "NSP Base Game",
        "XCI Base Game",
        "Base Game",
    ] {
        if let Some(pos) = cleaned.to_ascii_lowercase().find(&noise.to_ascii_lowercase()) {
            cleaned.replace_range(pos..pos + noise.len(), " ");
        }
    }

    let tokens: Vec<&str> = cleaned
        .split_whitespace()
        .filter(|tok| !(tok.len() == 16 && tok.chars().all(|c| c.is_ascii_hexdigit())))
        .collect();
    tokens
        .join(" ")
        .trim_matches(|c: char| matches!(c, '-' | '_' | ' ' | '.'))
        .to_string()
}

fn slugify_title(raw: &str) -> String {
    let cleaned = clean_display_title(raw);
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in cleaned.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').chars().take(48).collect()
}

fn is_compact_classic_rom_id(canon_id: &str) -> bool {
    matches!(
        canon_id,
        "zelda-oot"
            | "zelda-mm"
            | "mario-64"
            | "mario-kart-64"
            | "star-fox-64"
            | "paper-mario"
            | "banjo-kazooie"
            | "banjo-tooie"
            | "zelda-alttp"
            | "zelda-ladx"
            | "zelda-mc"
    )
}

/// Merge decrypted `index.7z` records with Drive's scanned `raw_packages` (`pkg_XXX.7z` / `.7z.001+`)
/// so every indexed game receives real `drive_game_file_id`, `drive_game_filename`, `size_bytes`,
/// and full ordered split `volumes`!
pub fn apply_decrypted_index_to_catalog(
    catalog: &mut DriveArchiveCatalog,
    index: &DecryptedDriveIndex,
) -> usize {
    let mut matched = 0usize;
    let mut existing_by_game: HashMap<String, usize> = catalog
        .games
        .iter()
        .enumerate()
        .map(|(i, g)| (canonical_game_id(&g.game_id).to_ascii_lowercase(), i))
        .collect();

    for rec in &index.records {
        let pkg_key = rec.pkg_id.to_ascii_lowercase();
        let Some(vols) = catalog.raw_packages.get(&pkg_key) else {
            continue;
        };
        if vols.is_empty() {
            continue;
        }
        let total_size: u64 = vols.iter().map(|v| v.size_bytes).sum();
        let first = &vols[0];
        let canon = canonical_game_id(&rec.game_id);
        let eff_size = if total_size > 0 {
            total_size
        } else {
            rec.size_bytes.unwrap_or(0)
        };
        let entry = DriveGameEntry {
            file_id: first.file_id.clone(),
            filename: first.filename.clone(),
            size_bytes: eff_size,
            game_id: canon.clone(),
            folder_name: catalog.root_label.clone(),
            title: Some(rec.title.clone()),
            console: rec.console.clone(),
            pkg_id: Some(pkg_key),
            volumes: vols.clone(),
            encrypted: true,
            role: crate::gdrive::classify_drive_entry_role(&first.filename, &catalog.root_label),
        };

        let key = canon.to_ascii_lowercase();
        if let Some(&idx) = existing_by_game.get(&key) {
            // Bug #5 guard: if multiple packages map to a classic N64/SNES ROM (e.g. `zelda-oot`),
            // keep the smaller ROM archive (`pkg_033.7z`, ~33 MB) instead of letting a multi-GB
            // PC remake overwrite it!
            let cur_size = catalog.games[idx].size_bytes;
            let keep_existing = is_compact_classic_rom_id(&key)
                && cur_size > 0
                && eff_size > 0
                && cur_size < eff_size
                && eff_size > 512 * 1024 * 1024;
            if !keep_existing {
                catalog.games[idx] = entry;
            }
        } else {
            let new_idx = catalog.games.len();
            catalog.games.push(entry);
            existing_by_game.insert(key, new_idx);
        }
        matched += 1;
    }

    matched
}

/// One port record parsed from `Archive_01/ports/ports_manifest.7z`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecryptedPortRecord {
    pub port_id: String,
    pub game_id: String,
    pub display_name: Option<String>,
    pub target_os: gx_core::mandates::TargetOs,
    pub vr_mode: Option<gx_core::mandates::VrMode>,
    pub filename: Option<String>,
    pub android_package: Option<String>,
    pub github_repo: Option<String>,
    pub size_bytes: Option<u64>,
}

/// Decrypted in-memory `ports_manifest.7z` returned on vault unlock.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DecryptedPortsManifest {
    pub source_label: String,
    pub records: Vec<DecryptedPortRecord>,
}

/// Decrypt an encrypted `.7z` manifest (falling back to empty password or plain UTF-8 JSON/CSV
/// if `ports_manifest` is unencrypted) purely in RAM.
pub fn decrypt_manifest_bytes_flexible(
    bytes: &[u8],
    passphrase: &str,
) -> Result<Vec<(String, String)>, String> {
    if bytes.starts_with(b"7z\xBC\xAF\x27\x1C") {
        if let Ok(files) = decrypt_index_7z_bytes(bytes, passphrase) {
            return Ok(files);
        }
        // Fallback: unencrypted 7z archive
        let mut reader = ArchiveReader::new(Cursor::new(bytes), Password::empty())
            .map_err(|e| format!("could not decrypt ports_manifest.7z ({e})"))?;
        let mut extracted = Vec::new();
        reader
            .for_each_entries(|entry, r| {
                if entry.is_directory() {
                    return Ok(true);
                }
                let mut buf = Vec::new();
                r.read_to_end(&mut buf)?;
                let text = String::from_utf8_lossy(&buf).into_owned();
                if !text.trim().is_empty() {
                    extracted.push((entry.name().to_string(), text));
                }
                Ok(true)
            })
            .map_err(|e| format!("could not read ports_manifest.7z entries ({e})"))?;
        return Ok(extracted);
    }
    let text = String::from_utf8_lossy(bytes).into_owned();
    if text.trim().is_empty() {
        return Err("ports_manifest is empty".into());
    }
    Ok(vec![("ports_manifest.json".into(), text)])
}

fn parse_port_os_loose(raw: &str) -> Option<gx_core::mandates::TargetOs> {
    let low = raw.trim().to_ascii_lowercase();
    if low.is_empty() {
        return None;
    }
    if low.contains("quest") || low == "vr" || low == "quest_vr" || low == "quest-vr" {
        Some(gx_core::mandates::TargetOs::Quest)
    } else if low.contains("android") || low.contains("apk") || low == "phone" {
        Some(gx_core::mandates::TargetOs::Android)
    } else if low.contains("win") || low == "pc" {
        Some(gx_core::mandates::TargetOs::Windows)
    } else if low.contains("linux") || low.contains("steamdeck") || low.contains("chromebook") {
        Some(gx_core::mandates::TargetOs::Linux)
    } else {
        gx_core::mandates::TargetOs::from_str_loose(&low)
    }
}

fn parse_port_vr_mode(raw: Option<&str>, port_id: &str, os: gx_core::mandates::TargetOs) -> Option<gx_core::mandates::VrMode> {
    if let Some(v) = raw.map(|s| s.trim().to_ascii_lowercase()) {
        if v.contains("quest_vr") || v.contains("quest-vr") || v == "vr" || v == "6dof" {
            return Some(gx_core::mandates::VrMode::QuestVr);
        }
        if v.contains("pcvr") {
            return Some(gx_core::mandates::VrMode::PcVr);
        }
        if v.contains("flat") {
            return Some(gx_core::mandates::VrMode::FlatPanel);
        }
    }
    if let Some(reg) = gx_core::port_registry::find_by_port_id(port_id) {
        return Some(reg.vr_mode);
    }
    let low = port_id.to_ascii_lowercase();
    if os == gx_core::mandates::TargetOs::Quest
        && (low.contains("vr") || low.starts_with("quest-") || low.contains("dusklight"))
    {
        Some(gx_core::mandates::VrMode::QuestVr)
    } else {
        Some(gx_core::mandates::VrMode::FlatPanel)
    }
}

/// Parse JSON, CSV/TSV, or line-delimited port entries extracted from `ports_manifest.7z`.
pub fn parse_decrypted_ports_manifest_files(files: &[(String, String)]) -> Vec<DecryptedPortRecord> {
    let mut out = Vec::new();
    for (_fname, content) in files {
        let trimmed = content.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                parse_ports_json_value(&val, &mut out);
                if !out.is_empty() {
                    continue;
                }
            }
        }
        // Fallback: line / CSV / pipe manifest entries
        for raw_line in trimmed.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with("---") {
                continue;
            }
            let cols: Vec<&str> = split_respecting_parens_and_quotes(line)
                .into_iter()
                .map(|c| c.trim().trim_matches('"').trim_matches('\''))
                .filter(|c| !c.is_empty())
                .collect();
            if cols.is_empty() {
                continue;
            }
            let filename = cols
                .iter()
                .copied()
                .find(|c| {
                    let l = c.to_ascii_lowercase();
                    l.ends_with(".7z") || l.ends_with(".apk") || l.ends_with(".zip")
                })
                .map(String::from);
            let parsed_from_file = filename
                .as_deref()
                .and_then(crate::gdrive::parse_legacy_port_filename);
            let port_id = parsed_from_file
                .as_ref()
                .map(|(p, _)| p.clone())
                .unwrap_or_else(|| cols[0].to_string());
            if is_system_or_emulator_entry(&port_id) {
                continue;
            }
            let target_os = cols
                .iter()
                .find_map(|c| parse_port_os_loose(c))
                .or_else(|| parsed_from_file.as_ref().map(|(_, os)| *os))
                .unwrap_or(gx_core::mandates::TargetOs::Android);
            let game_id = cols
                .iter()
                .skip(1)
                .find_map(|c| match_game_id_from_text(c))
                .unwrap_or_else(|| crate::gdrive::resolve_drive_port_game_id(&port_id));
            let vr_mode = parse_port_vr_mode(None, &port_id, target_os);
            out.push(DecryptedPortRecord {
                port_id,
                game_id,
                display_name: None,
                target_os,
                vr_mode,
                filename,
                android_package: None,
                github_repo: None,
                size_bytes: cols.iter().find_map(|c| c.parse::<u64>().ok().filter(|&n| n > 1024)),
            });
        }
    }
    out
}

fn parse_ports_json_value(val: &serde_json::Value, out: &mut Vec<DecryptedPortRecord>) {
    match val {
        serde_json::Value::Array(arr) => {
            for item in arr {
                ports_json_item_to_records(None, item, out);
            }
        }
        serde_json::Value::Object(map) => {
            for container_key in ["ports", "entries", "items", "builds", "packages", "files"] {
                if let Some(child) = map.get(container_key) {
                    if child.is_array() || child.is_object() {
                        parse_ports_json_value(child, out);
                    }
                }
            }
            if !out.is_empty() {
                return;
            }
            for (k, v) in map {
                if matches!(
                    k.as_str(),
                    "version" | "schema" | "updated_at" | "created_at" | "notes" | "metadata"
                ) {
                    continue;
                }
                ports_json_item_to_records(Some(k.as_str()), v, out);
            }
        }
        _ => {}
    }
}

fn ports_json_item_to_records(
    map_key: Option<&str>,
    val: &serde_json::Value,
    out: &mut Vec<DecryptedPortRecord>,
) {
    let Some(obj) = val.as_object() else {
        return;
    };
    let filename = first_str(
        obj,
        &[
            "filename",
            "archive",
            "archive_name",
            "archive_file",
            "drive_file",
            "file",
            "path",
            "apk",
        ],
    )
    .map(String::from)
    .or_else(|| {
        map_key
            .filter(|k| {
                let l = k.to_ascii_lowercase();
                l.ends_with(".7z") || l.ends_with(".apk") || l.ends_with(".zip")
            })
            .map(String::from)
    });
    let parsed_legacy = filename
        .as_deref()
        .and_then(crate::gdrive::parse_legacy_port_filename);

    let port_id = first_str(obj, &["port_id", "port", "slug", "id", "name"])
        .map(String::from)
        .or_else(|| parsed_legacy.as_ref().map(|(p, _)| p.clone()))
        .or_else(|| map_key.map(|k| k.trim_end_matches(".7z").trim_end_matches(".apk").to_string()))
        .unwrap_or_default();
    if port_id.is_empty() || is_system_or_emulator_entry(&port_id) {
        return;
    }
    if filename.as_deref().map(is_system_or_emulator_entry).unwrap_or(false) {
        return;
    }

    let raw_game = first_str(obj, &["game_id", "game", "canonical_game_id", "target_game", "title"]);
    let game_id = raw_game
        .and_then(|g| {
            lookup_game_meta(g)
                .map(|m| m.canonical_id.to_string())
                .or_else(|| match_game_id_from_text(g))
        })
        .unwrap_or_else(|| crate::gdrive::resolve_drive_port_game_id(&port_id));

    let display_name = first_str(obj, &["display_name", "label", "name", "title"]).map(String::from);
    let android_package = first_str(obj, &["android_package", "package_name", "package", "apk_package"])
        .map(String::from);
    let github_repo = first_str(obj, &["github_repo", "repo", "upstream", "github"])
        .map(|s| {
            s.trim()
                .trim_start_matches("https://github.com/")
                .trim_start_matches("http://github.com/")
                .trim_end_matches('/')
                .to_string()
        })
        .filter(|s| s.contains('/'));
    let size_bytes = first_u64(obj, &["size_bytes", "size", "archive_size", "bytes"]);
    let raw_vr = first_str(obj, &["vr_mode", "mode", "category"]);

    // Support either single `os`/`platform`/`target_os` OR array `platforms`/`supported_os` OR nested `builds`
    let mut os_list: Vec<gx_core::mandates::TargetOs> = Vec::new();
    if let Some(os_s) = first_str(obj, &["target_os", "os", "platform", "arch", "device"]) {
        if let Some(os) = parse_port_os_loose(os_s) {
            os_list.push(os);
        }
    }
    for arr_key in ["supported_os", "platforms", "targets", "os_list"] {
        if let Some(arr) = obj.get(arr_key).and_then(|v| v.as_array()) {
            for elem in arr {
                if let Some(os) = elem.as_str().and_then(parse_port_os_loose) {
                    if !os_list.contains(&os) {
                        os_list.push(os);
                    }
                }
            }
        }
    }
    if os_list.is_empty() {
        if let Some((_, os)) = parsed_legacy {
            os_list.push(os);
        } else if let Some(fname) = &filename {
            if let Some(os) = parse_port_os_loose(fname) {
                os_list.push(os);
            }
        }
    }
    if os_list.is_empty() {
        if let Some(reg) = gx_core::port_registry::find_by_port_id(&port_id) {
            os_list = reg.supported_os_list();
        } else {
            os_list.push(gx_core::mandates::TargetOs::Android);
        }
    }

    for target_os in os_list {
        let vr_mode = parse_port_vr_mode(raw_vr, &port_id, target_os);
        out.push(DecryptedPortRecord {
            port_id: port_id.clone(),
            game_id: game_id.clone(),
            display_name: display_name.clone(),
            target_os,
            vr_mode,
            filename: filename.clone(),
            android_package: android_package.clone(),
            github_repo: github_repo.clone(),
            size_bytes,
        });
    }
}

/// Merge decrypted `ports_manifest.7z` records with Drive's scanned `ports/` files so ALL 44 ports
/// receive accurate canonical `game_id`, `target_os`, `vr_mode`, `display_name`, `github_repo`,
/// `android_package`, and real downloadable `file_id`s!
pub fn apply_decrypted_ports_manifest_to_catalog(
    catalog: &mut DriveArchiveCatalog,
    manifest: &DecryptedPortsManifest,
) -> usize {
    let mut matched = 0usize;
    for rec in &manifest.records {
        let canon_gid = canonical_game_id(&rec.game_id);

        // Try matching an existing parsed DrivePortEntry first
        let existing_idx = catalog.ports.iter().position(|dp| {
            let file_match = rec
                .filename
                .as_deref()
                .map(|f| {
                    let base = f.rsplit('/').next().unwrap_or(f);
                    dp.filename.eq_ignore_ascii_case(base)
                })
                .unwrap_or(false);
            file_match
                || (dp.port_id.eq_ignore_ascii_case(&rec.port_id) && dp.target_os == rec.target_os)
        });

        if let Some(idx) = existing_idx {
            let dp = &mut catalog.ports[idx];
            dp.port_id = rec.port_id.clone();
            dp.game_id = canon_gid;
            dp.target_os = rec.target_os;
            if rec.display_name.is_some() {
                dp.display_name = rec.display_name.clone();
            }
            if rec.vr_mode.is_some() {
                dp.vr_mode = rec.vr_mode;
            }
            if rec.android_package.is_some() {
                dp.android_package = rec.android_package.clone();
            }
            if rec.github_repo.is_some() {
                dp.github_repo = rec.github_repo.clone();
            }
            matched += 1;
            continue;
        }

        // Otherwise match against raw scanned files in `ports/` (handles obfuscated / custom filenames!)
        let raw_match = catalog.raw_port_files.iter().find(|rf| {
            if let Some(expected) = rec.filename.as_deref() {
                let base = expected.rsplit('/').next().unwrap_or(expected);
                if rf.filename.eq_ignore_ascii_case(base) {
                    return true;
                }
            }
            let rlow = rf.filename.to_ascii_lowercase();
            let plow = rec.port_id.to_ascii_lowercase();
            rlow.contains(&plow)
                && parse_port_os_loose(&rlow).map(|o| o == rec.target_os).unwrap_or(false)
        });

        if let Some(rf) = raw_match {
            catalog.ports.push(crate::gdrive::DrivePortEntry {
                file_id: rf.file_id.clone(),
                filename: rf.filename.clone(),
                size_bytes: if rf.size_bytes > 0 {
                    rf.size_bytes
                } else {
                    rec.size_bytes.unwrap_or(0)
                },
                port_id: rec.port_id.clone(),
                game_id: canon_gid,
                target_os: rec.target_os,
                display_name: rec.display_name.clone(),
                vr_mode: rec.vr_mode,
                android_package: rec.android_package.clone(),
                github_repo: rec.github_repo.clone(),
            });
            matched += 1;
        }
    }
    matched
}

/// Zero-copy `Read + Seek` view over ordered 7-Zip split volumes (`.7z.001`, `.7z.002`, ...)
/// so `sevenz-rust2` can decrypt and extract multi-gigabyte split archives without needing
/// double disk space to concatenate them first!
pub struct MultiVolumeFileReader {
    files: Vec<File>,
    offsets: Vec<u64>,
    total_len: u64,
    pos: u64,
}

impl MultiVolumeFileReader {
    pub fn open(paths: &[PathBuf]) -> io::Result<Self> {
        if paths.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "no volume paths"));
        }
        let mut files = Vec::with_capacity(paths.len());
        let mut offsets = Vec::with_capacity(paths.len());
        let mut total_len = 0u64;
        for p in paths {
            let f = File::open(p)?;
            let len = f.metadata()?.len();
            offsets.push(total_len);
            total_len = total_len.saturating_add(len);
            files.push(f);
        }
        Ok(Self {
            files,
            offsets,
            total_len,
            pos: 0,
        })
    }

    fn volume_index_for(&self, pos: u64) -> Option<(usize, u64)> {
        if pos >= self.total_len {
            return None;
        }
        let idx = match self.offsets.binary_search(&pos) {
            Ok(i) => i,
            Err(ins) => ins.saturating_sub(1),
        };
        Some((idx, pos - self.offsets[idx]))
    }
}

impl Read for MultiVolumeFileReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.pos >= self.total_len {
            return Ok(0);
        }
        let mut written = 0usize;
        while written < buf.len() && self.pos < self.total_len {
            let Some((idx, rel)) = self.volume_index_for(self.pos) else {
                break;
            };
            self.files[idx].seek(SeekFrom::Start(rel))?;
            let n = self.files[idx].read(&mut buf[written..])?;
            if n == 0 {
                break;
            }
            written += n;
            self.pos += n as u64;
        }
        Ok(written)
    }
}

impl Seek for MultiVolumeFileReader {
    fn seek(&mut self, style: SeekFrom) -> io::Result<u64> {
        let next: i128 = match style {
            SeekFrom::Start(o) => o as i128,
            SeekFrom::End(d) => (self.total_len as i128) + (d as i128),
            SeekFrom::Current(d) => (self.pos as i128) + (d as i128),
        };
        if next < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid negative seek position",
            ));
        }
        self.pos = next as u64;
        Ok(self.pos)
    }
}

/// Extract a single OR multi-volume `.7z` archive (`[vol1, vol2, ...]`) into `dest_dir`,
/// trying unencrypted first and then the in-RAM passphrase.
pub fn extract_7z_volumes(
    volume_paths: &[PathBuf],
    dest_dir: &Path,
    passphrase: Option<&str>,
) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;

    let try_once = |pw: Password| -> Result<Vec<PathBuf>, String> {
        let reader_io = MultiVolumeFileReader::open(volume_paths)
            .map_err(|e| format!("failed opening archive volumes: {e}"))?;
        let mut archive = ArchiveReader::new(reader_io, pw).map_err(|e| e.to_string())?;
        let mut extracted_paths = Vec::new();
        archive
            .for_each_entries(|entry, r| {
                let raw_name = entry.name().replace('\\', "/");
                // Guard against zip-slip path traversal
                let mut rel = PathBuf::new();
                for comp in Path::new(&raw_name).components() {
                    if let std::path::Component::Normal(seg) = comp {
                        rel.push(seg);
                    }
                }
                if rel.as_os_str().is_empty() {
                    return Ok(true);
                }
                let out_path = dest_dir.join(&rel);
                if entry.is_directory() {
                    std::fs::create_dir_all(&out_path)?;
                    return Ok(true);
                }
                if let Some(parent) = out_path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let mut out_f = File::create(&out_path)?;
                io::copy(r, &mut out_f)?;
                extracted_paths.push(out_path);
                Ok(true)
            })
            .map_err(|e| e.to_string())?;
        Ok(extracted_paths)
    };

    // If caller supplied a passphrase, try it first for encrypted games; otherwise try empty first.
    if let Some(pw) = passphrase.filter(|s| !s.trim().is_empty()) {
        match try_once(Password::from(pw.trim())) {
            Ok(files) if !files.is_empty() => return Ok(files),
            Ok(_) => {}
            Err(pw_err) => {
                // Fall back to empty password in case this particular `.7z` is unencrypted (e.g. port/mod)
                if let Ok(files) = try_once(Password::empty()) {
                    if !files.is_empty() {
                        return Ok(files);
                    }
                }
                return Err(format!(
                    "Could not decrypt archive with current vault passphrase ({pw_err})"
                ));
            }
        }
    }

    match try_once(Password::empty()) {
        Ok(files) if !files.is_empty() => Ok(files),
        Ok(_) => Err("Archive extracted zero files.".into()),
        Err(e) => Err(format!(
            "Archive is encrypted — unlock Vault Passphrase in Settings and retry ({e})"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gdrive::DriveVolumeFile;
    use sevenz_rust2::encoder_options::AesEncoderOptions;
    use sevenz_rust2::{ArchiveEntry, ArchiveWriter};

    fn make_encrypted_7z_bytes(filename: &str, payload: &[u8], password: &str) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        let mut writer = ArchiveWriter::new(&mut out).unwrap();
        writer.set_content_methods(vec![
            AesEncoderOptions::new(Password::from(password)).into(),
            sevenz_rust2::EncoderMethod::LZMA2.into(),
        ]);
        writer.set_encrypt_header(true);
        let entry = ArchiveEntry::new_file(filename);
        writer
            .push_archive_entry(entry, Some(Cursor::new(payload)))
            .unwrap();
        writer.finish().unwrap();
        out.into_inner()
    }

    #[test]
    fn decrypts_real_encrypted_index_7z_rejects_wrong_password_and_maps_split_volumes() {
        let index_json = r#"{
            "games": [
                { "pkg": "pkg_004", "disc_id": "GMSE01", "title": "Super Mario Sunshine", "console": "GameCube" },
                { "pkg": "pkg_011", "game_id": "banjo-kazooie", "title": "Banjo-Kazooie", "console": "N64" },
                { "pkg": "pkg_022", "title": "Legend of Zelda: Majora's Mask (USA).z64" }
            ]
        }"#;
        let encrypted = make_encrypted_7z_bytes("index.json", index_json.as_bytes(), "vault-secret-99");

        // 1. Wrong passphrase MUST fail loudly
        let bad = decrypt_index_7z_bytes(&encrypted, "wrong-password");
        assert!(bad.is_err(), "wrong passphrase must fail decryption");

        // 2. Correct passphrase decrypts & maps all 3 games
        let files = decrypt_index_7z_bytes(&encrypted, "vault-secret-99").unwrap();
        let records = parse_decrypted_index_files(&files);
        assert_eq!(records.len(), 3);
        assert!(records.iter().any(|r| r.pkg_id == "pkg_004" && r.game_id == "mario-sunshine"));
        assert!(records.iter().any(|r| r.pkg_id == "pkg_011" && r.game_id == "banjo-kazooie"));
        assert!(records.iter().any(|r| r.pkg_id == "pkg_022" && r.game_id == "zelda-mm"));

        // 3. Applying decrypted index to a Drive catalog with split `.001`/`.002` volumes sums sizes
        let mut catalog = DriveArchiveCatalog::default();
        catalog.root_label = "Archive_01".into();
        catalog.raw_packages.insert(
            "pkg_004".into(),
            vec![
                DriveVolumeFile {
                    file_id: "f-004-1".into(),
                    filename: "pkg_004.7z.001".into(),
                    size_bytes: 4_000_000_000,
                    volume_index: 1,
                },
                DriveVolumeFile {
                    file_id: "f-004-2".into(),
                    filename: "pkg_004.7z.002".into(),
                    size_bytes: 3_400_000_000,
                    volume_index: 2,
                },
            ],
        );
        catalog.raw_packages.insert(
            "pkg_011".into(),
            vec![DriveVolumeFile {
                file_id: "f-011".into(),
                filename: "pkg_011.7z".into(),
                size_bytes: 823_400_000,
                volume_index: 1,
            }],
        );
        let idx = DecryptedDriveIndex {
            source_label: "Archive_01/index.7z".into(),
            entry_files: vec!["index.json".into()],
            records,
        };
        let matched = apply_decrypted_index_to_catalog(&mut catalog, &idx);
        assert_eq!(matched, 2);
        let sms = catalog
            .games
            .iter()
            .find(|g| g.game_id == "mario-sunshine")
            .unwrap();
        assert_eq!(sms.file_id, "f-004-1");
        assert_eq!(sms.size_bytes, 7_400_000_000);
        assert_eq!(sms.volumes.len(), 2);
    }

    #[test]
    fn extracts_split_encrypted_multi_volume_7z_without_concatenation_copy() {
        let base = std::env::temp_dir().join(format!("gx_split7z_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        let rom_bytes: Vec<u8> = (0..128_000).map(|i| ((i * 17) & 0xFF) as u8).collect();
        let full_7z = make_encrypted_7z_bytes("SuperMarioSunshine.rvz", &rom_bytes, "split-pw-42");

        // Split into 2 real 7z volumes (.7z.001 + .7z.002)
        let mid = full_7z.len() / 2;
        let v1 = base.join("pkg_004.7z.001");
        let v2 = base.join("pkg_004.7z.002");
        std::fs::write(&v1, &full_7z[..mid]).unwrap();
        std::fs::write(&v2, &full_7z[mid..]).unwrap();

        let out_dir = base.join("extracted");
        let extracted = extract_7z_volumes(&[v1, v2], &out_dir, Some("split-pw-42")).unwrap();
        assert_eq!(extracted.len(), 1);
        assert_eq!(std::fs::read(&extracted[0]).unwrap(), rom_bytes);

        let _ = std::fs::remove_dir_all(&base);
    }
}
