//! 3-Tier Dynamic Game Cover Artwork Engine (Zero Pre-Baked Box Art in APK/Repo).
//!
//! Resolution priority for `GET /api/art/:game_id`:
//! 1. Tier 1 — Local Cache (`<vault_root>/art/<canonical_id>.{webp,jpg,png}` — 0 latency, 100% offline)
//! 2. Tier 2 — User's Own Google Drive Archive (`gdrive:gx/archive/art/<canonical_id>.{webp,jpg,png}`, unencrypted)
//! 3. Tier 3 — Automatic Online Fallback (zero API key):
//!    - GameTDB by Disc ID (GC/Wii/Wii U/Switch/3DS/NDS)
//!    - Libretro Thumbnails CDN by System + Title (N64/GC/SNES/PS1/etc.)
//!    - Steam Store CDN for PC / Quest VR titles (Doom 3, Quake 1-3, Half-Life, Jedi Academy, RTCW, Prey)
//!    Downloaded artwork is saved to Tier 1 local cache AND uploaded asynchronously to Tier 2
//!    `gx/archive/art/` so Phone, Quest 3S, PC, and Chromebook share the exact same cover art.

use crate::gdrive;
use gx_core::port_registry::{canonical_game_id, lookup_game_meta};
use reqwest::Client;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const MAX_ART_BYTES: usize = 8 * 1024 * 1024;
const MIN_ART_BYTES: usize = 512;

#[derive(Debug, Clone)]
pub struct ResolvedArtwork {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
    pub source: &'static str,
    pub ext: &'static str,
}

/// Sanitize a game_id into a safe single-segment filename stem.
pub fn safe_art_stem(raw_game_id: &str) -> String {
    let canon = canonical_game_id(raw_game_id);
    canon
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_matches('_')
        .to_string()
}

pub fn local_art_dir(vault_root: &Path) -> PathBuf {
    vault_root.join("art")
}

/// Tier 1: Read cached cover art from `<vault_root>/art/<id>.{webp,jpg,png}`.
pub fn load_local_art(vault_root: &Path, raw_game_id: &str) -> Option<ResolvedArtwork> {
    let stem = safe_art_stem(raw_game_id);
    if stem.is_empty() {
        return None;
    }
    let dir = local_art_dir(vault_root);
    for (ext, mime) in [
        ("webp", "image/webp"),
        ("jpg", "image/jpeg"),
        ("jpeg", "image/jpeg"),
        ("png", "image/png"),
    ] {
        let p = dir.join(format!("{stem}.{ext}"));
        if let Ok(bytes) = fs::read(&p) {
            if bytes.len() >= MIN_ART_BYTES {
                return Some(ResolvedArtwork {
                    bytes,
                    content_type: mime,
                    source: "local_cache",
                    ext,
                });
            }
        }
    }
    None
}

/// Delete any locally cached artwork for `game_id` (used by "Refresh Art").
pub fn clear_local_art(vault_root: &Path, raw_game_id: &str) {
    let stem = safe_art_stem(raw_game_id);
    if stem.is_empty() {
        return;
    }
    let dir = local_art_dir(vault_root);
    for ext in ["webp", "jpg", "jpeg", "png"] {
        let _ = fs::remove_file(dir.join(format!("{stem}.{ext}")));
    }
}

/// Save artwork bytes to Tier 1 local cache (`<vault_root>/art/<id>.<ext>`).
pub fn save_local_art(
    vault_root: &Path,
    raw_game_id: &str,
    ext: &str,
    bytes: &[u8],
) -> Result<PathBuf, std::io::Error> {
    let stem = safe_art_stem(raw_game_id);
    let dir = local_art_dir(vault_root);
    fs::create_dir_all(&dir)?;
    // Remove alternate extensions so lookups stay unambiguous.
    clear_local_art(vault_root, raw_game_id);
    let target = dir.join(format!("{stem}.{ext}"));
    let tmp = dir.join(format!("{stem}.{ext}.tmp"));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, &target)?;
    Ok(target)
}

/// Detect image extension and MIME type from magic bytes or provided Content-Type.
pub fn sniff_image_format(bytes: &[u8], content_type_hint: Option<&str>) -> Option<(&'static str, &'static str)> {
    if bytes.len() < 12 {
        return None;
    }
    // WebP: RIFF....WEBP
    if &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("webp", "image/webp"));
    }
    // PNG
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some(("png", "image/png"));
    }
    // JPEG
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(("jpg", "image/jpeg"));
    }
    if let Some(ct) = content_type_hint {
        let low = ct.to_ascii_lowercase();
        if low.contains("webp") {
            return Some(("webp", "image/webp"));
        }
        if low.contains("png") {
            return Some(("png", "image/png"));
        }
        if low.contains("jpeg") || low.contains("jpg") {
            return Some(("jpg", "image/jpeg"));
        }
    }
    None
}

/// Convert a Libretro system name (e.g. `"Nintendo - Nintendo 64"`) into its official
/// `github.com/libretro-thumbnails/<repo>` repository name (`"Nintendo_-_Nintendo_64"`).
fn libretro_repo_name(system: &str) -> String {
    system.replace(' ', "_")
}

/// Sanitize a Libretro thumbnail filename according to Libretro's official rules:
/// `& * / : ` < > ? \ |` become `_`.
fn libretro_sanitize_title(title: &str) -> String {
    title
        .chars()
        .map(|c| match c {
            '&' | '*' | '/' | ':' | '`' | '<' | '>' | '?' | '\\' | '|' => '_',
            other => other,
        })
        .collect()
}

#[derive(Debug, Clone, Default)]
pub struct ArtworkHints {
    pub display_title: Option<String>,
    pub console: Option<String>,
    pub raw_filename: Option<String>,
    pub local_game_dir: Option<PathBuf>,
}

/// Convert a display title (e.g. `"The Legend of Zelda: Breath of the Wild"`) into Libretro
/// Named_Boxarts stems (`["Legend of Zelda, The - Breath of the Wild (USA)", ...]`).
fn build_libretro_title_variants(raw_title: &str) -> Vec<String> {
    let cleaned = crate::vault_index::clean_display_title(raw_title);
    if cleaned.len() < 2 {
        return Vec::new();
    }
    let base = cleaned.replace(": ", " - ").replace(':', " - ");
    let mut bases = vec![base.clone()];
    if let Some(rest) = base.strip_prefix("The ").or_else(|| base.strip_prefix("the ")) {
        if let Some((main, sub)) = rest.split_once(" - ") {
            bases.push(format!("{main}, The - {sub}"));
        } else {
            bases.push(format!("{rest}, The"));
        }
    }

    let mut out = Vec::new();
    for b in bases {
        let san = libretro_sanitize_title(&b);
        for region in ["(USA)", "(USA, Europe)", "(World)"] {
            let cand = format!("{san} {region}");
            if !out.contains(&cand) {
                out.push(cand);
            }
        }
    }
    out
}

fn libretro_repos_for_console(console_hint: Option<&str>, text_hint: &str) -> Vec<&'static str> {
    let combined = format!(
        "{} {}",
        console_hint.unwrap_or(""),
        text_hint
    )
    .to_ascii_lowercase();

    if combined.contains("wii u") || combined.contains("wiiu") || combined.contains("00050000") {
        return vec!["Nintendo - Wii U"];
    }
    if combined.contains("gamecube") || combined.contains(".rvz") || combined.contains(".gcm") {
        return vec!["Nintendo - GameCube"];
    }
    if combined.contains("n64") || combined.contains("nintendo 64") || combined.contains(".z64") {
        return vec!["Nintendo - Nintendo 64"];
    }
    if combined.contains("ps2") || combined.contains("playstation 2") || combined.contains("scus-") {
        return vec!["Sony - PlayStation 2"];
    }
    if combined.contains("snes") || combined.contains("super nintendo") {
        return vec!["Nintendo - Super Nintendo Entertainment System"];
    }
    if combined.contains("gba") || combined.contains("game boy advance") {
        return vec!["Nintendo - Game Boy Advance"];
    }
    if combined.contains("gbc") || combined.contains("game boy color") {
        return vec!["Nintendo - Game Boy Color"];
    }
    if combined.contains("3ds") {
        return vec!["Nintendo - Nintendo 3DS"];
    }
    if combined.contains("nds") || combined.contains("nintendo ds") {
        return vec!["Nintendo - Nintendo DS"];
    }
    if combined.contains("wii") {
        return vec!["Nintendo - Wii", "Nintendo - GameCube"];
    }
    if combined.contains("psp") {
        return vec!["Sony - PlayStation Portable"];
    }
    if combined.contains("ps1") || combined.contains("psx") {
        return vec!["Sony - PlayStation"];
    }
    // Generic fallback ordered by most common console libraries in user vaults
    vec![
        "Nintendo - Nintendo 64",
        "Nintendo - GameCube",
        "Nintendo - Wii U",
        "Sony - PlayStation 2",
        "Nintendo - Wii",
        "Nintendo - Super Nintendo Entertainment System",
    ]
}

/// Build the ordered list of zero-API-key online cover art URLs for a game:
/// 1. Libretro Thumbnails GitHub Raw CDN (fast Fastly CDN)
/// 2. Steam Store CDN (fast Cloudflare CDN for PC / Quest VR titles)
/// 3. GameTDB (by Disc ID)
pub fn build_online_art_candidates(raw_game_id: &str) -> Vec<String> {
    build_online_art_candidates_with_hints(raw_game_id, None)
}

pub fn build_online_art_candidates_with_hints(
    raw_game_id: &str,
    hints: Option<&ArtworkHints>,
) -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    let mut push_unique = |u: String| {
        if !urls.contains(&u) {
            urls.push(u);
        }
    };

    let trimmed = raw_game_id.trim();
    let hint_title = hints.and_then(|h| h.display_title.as_deref());
    let hint_console = hints.and_then(|h| h.console.as_deref());
    let hint_raw = hints.and_then(|h| h.raw_filename.as_deref());

    // Resolve alias metadata from game_id, renamed title, or raw filename
    let meta = lookup_game_meta(trimmed)
        .or_else(|| {
            hint_title
                .and_then(crate::vault_index::match_game_id_from_text)
                .and_then(|id| lookup_game_meta(&id))
        })
        .or_else(|| {
            hint_raw
                .and_then(crate::vault_index::match_game_id_from_text)
                .and_then(|id| lookup_game_meta(&id))
        });

    if let Some(m) = meta {
        if let (Some(sys), Some(title)) = (m.libretro_system, m.libretro_title) {
            if sys != "Nintendo - Nintendo Switch" {
            let repo = libretro_repo_name(sys);
            let clean_title = libretro_sanitize_title(title);
            let encoded_title = url_path_encode(&clean_title);
            push_unique(format!(
                "https://raw.githubusercontent.com/libretro-thumbnails/{repo}/master/Named_Boxarts/{encoded_title}.png",
            ));
            push_unique(format!(
                "https://raw.githubusercontent.com/libretro-thumbnails/{repo}/master/Named_Titles/{encoded_title}.png",
            ));
            }
        }
        if let Some(app_id) = m.steam_app_id {
            push_unique(format!(
                "https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/header.jpg"
            ));
            push_unique(format!(
                "https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/library_600x900_2x.jpg"
            ));
        }
        if let (Some(sys), Some(disc)) = (m.gametdb_system, m.disc_id) {
            push_unique(format!("https://art.gametdb.com/{sys}/coverHQ/US/{disc}.jpg"));
            if sys == "switch" {
                push_unique(format!("https://art.gametdb.com/{sys}/cover/US/{disc}.jpg"));
            } else {
                push_unique(format!("https://art.gametdb.com/{sys}/cover/US/{disc}.png"));
            }
        }
    }

    // Dynamic Libretro candidates from renamed/cleaned title + console hint (for any non-hardcoded game!)
    let title_source = hint_title
        .or(hint_raw)
        .unwrap_or(trimmed);
    let variants = build_libretro_title_variants(title_source);
    let repos = libretro_repos_for_console(hint_console, hint_raw.unwrap_or(title_source));
    for repo_sys in repos.iter().take(4) {
        let repo = libretro_repo_name(repo_sys);
        for v in variants.iter().take(3) {
            let enc = url_path_encode(v);
            push_unique(format!(
                "https://raw.githubusercontent.com/libretro-thumbnails/{repo}/master/Named_Boxarts/{enc}.png"
            ));
        }
    }

    // Extract any 6-char GameCube/Wii Disc ID from raw_game_id / raw_filename / title
    for source_txt in [Some(trimmed), hint_raw, hint_title].into_iter().flatten() {
        for tok in source_txt.split(|c: char| !c.is_ascii_alphanumeric()) {
            if is_disc_id_like(tok) {
                let upper = tok.to_ascii_uppercase();
                push_unique(format!("https://art.gametdb.com/wii/coverHQ/US/{upper}.jpg"));
                push_unique(format!("https://art.gametdb.com/wii/cover/US/{upper}.png"));
            }
        }
    }

    urls.truncate(16);
    urls
}

/// Inspect a locally extracted game folder for embedded artwork (`cover.png`, `icon.png`,
/// `banner.png`, `meta/iconTex.png`, etc.).
fn load_embedded_art_from_game_dir(vault_root: &Path, raw_game_id: &str, hints: Option<&ArtworkHints>) -> Option<ResolvedArtwork> {
    let mut dirs = Vec::new();
    if let Some(d) = hints.and_then(|h| h.local_game_dir.clone()) {
        dirs.push(d);
    }
    let stem = safe_art_stem(raw_game_id);
    if !stem.is_empty() {
        dirs.push(vault_root.join("games").join(&stem));
    }
    const CANDIDATE_NAMES: &[&str] = &[
        "cover.webp",
        "cover.jpg",
        "cover.png",
        "boxart.jpg",
        "boxart.png",
        "icon.png",
        "icon.jpg",
        "banner.png",
        "banner.jpg",
        "meta/iconTex.png",
        "meta/bootTvTex.png",
    ];
    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        for rel in CANDIDATE_NAMES {
            let p = dir.join(rel);
            if let Ok(bytes) = fs::read(&p) {
                if bytes.len() >= MIN_ART_BYTES && bytes.len() <= MAX_ART_BYTES {
                    if let Some((ext, mime)) = sniff_image_format(&bytes, None) {
                        return Some(ResolvedArtwork {
                            bytes,
                            content_type: mime,
                            source: "game_file_embedded",
                            ext,
                        });
                    }
                }
            }
        }
    }
    None
}

/// Full 3-Tier artwork resolver:
/// Tier 1 (Local Cache) -> Tier 1.5 (Local Game Folder Art) -> Tier 2 (Drive `gx/archive/art/`)
/// -> Tier 3 (Online Metadata Fetch + Local Cache + Drive Upload).
pub async fn resolve_game_artwork(
    client: &Client,
    data_dir: &Path,
    vault_root: &Path,
    raw_game_id: &str,
    force_refresh: bool,
) -> Option<ResolvedArtwork> {
    resolve_game_artwork_with_hints(client, data_dir, vault_root, raw_game_id, force_refresh, None)
        .await
}

pub async fn resolve_game_artwork_with_hints(
    client: &Client,
    data_dir: &Path,
    vault_root: &Path,
    raw_game_id: &str,
    force_refresh: bool,
    hints: Option<&ArtworkHints>,
) -> Option<ResolvedArtwork> {
    let stem = safe_art_stem(raw_game_id);
    if stem.is_empty() {
        return None;
    }

    // Tier 1: Local Cache
    if !force_refresh {
        if let Some(cached) = load_local_art(vault_root, &stem) {
            return Some(cached);
        }
    }

    // Tier 1.5: Embedded cover/icon inside extracted local `games/<id>/` folder
    if let Some(embedded) = load_embedded_art_from_game_dir(vault_root, raw_game_id, hints) {
        let _ = save_local_art(vault_root, &stem, embedded.ext, &embedded.bytes);
        return Some(embedded);
    }

    // Tier 2: User's Google Drive Archive (`gx/archive/art/`, unencrypted)
    if !force_refresh {
        if let Some(from_drive) = try_fetch_from_drive_archive(client, data_dir, &stem).await {
            let _ = save_local_art(vault_root, &stem, from_drive.ext, &from_drive.bytes);
            return Some(from_drive);
        }
    }

    // Tier 3: Automatic Online Fallback (Libretro GitHub Raw -> Steam CDN -> GameTDB)
    for url in build_online_art_candidates_with_hints(raw_game_id, hints) {
        let timeout_secs = if url.contains("gametdb.com") { 3 } else { 5 };
        let Ok(resp) = client
            .get(&url)
            .header("User-Agent", gx_core::GX_USER_AGENT)
            .timeout(Duration::from_secs(timeout_secs))
            .send()
            .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let ct_hint = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let Ok(body) = resp.bytes().await else {
            continue;
        };
        if body.len() < MIN_ART_BYTES || body.len() > MAX_ART_BYTES {
            continue;
        }
        let Some((ext, mime)) = sniff_image_format(&body, ct_hint.as_deref()) else {
            continue;
        };

        let bytes = body.to_vec();
        let _ = save_local_art(vault_root, &stem, ext, &bytes);

        // Auto-upload to Drive `gx/archive/art/<id>.<ext>` in the background if Drive R/W is signed in.
        let bg_client = client.clone();
        let bg_data_dir = data_dir.to_path_buf();
        let bg_stem = stem.clone();
        let bg_bytes = bytes.clone();
        tokio::spawn(async move {
            let _ = try_upload_art_to_drive(&bg_client, &bg_data_dir, &bg_stem, ext, bg_bytes).await;
        });

        return Some(ResolvedArtwork {
            bytes,
            content_type: mime,
            source: "online_fetched",
            ext,
        });
    }

    None
}

async fn try_fetch_from_drive_archive(
    client: &Client,
    data_dir: &Path,
    stem: &str,
) -> Option<ResolvedArtwork> {
    let oauth = gdrive::load_oauth_state(data_dir);
    let token = gdrive::ensure_access_token(client, data_dir).await.ok()?;
    let root = gdrive::resolve_canonical_archive_root(
        client,
        &token,
        oauth.root_folder_id.as_deref(),
    )
    .await
    .ok()??;
    let art_folder_id = gdrive::find_child_folder(client, &token, &root.folder_id, "art")
        .await
        .ok()??;

    for ext in ["webp", "jpg", "png"] {
        let filename = format!("{stem}.{ext}");
        let Ok(Some(item)) = gdrive::find_file_in_folder(client, &token, &art_folder_id, &filename).await else {
            continue;
        };
        let Ok(bytes) = gdrive::download_file_bytes(client, &token, &item.id).await else {
            continue;
        };
        if bytes.len() < MIN_ART_BYTES || bytes.len() > MAX_ART_BYTES {
            continue;
        }
        if let Some((real_ext, mime)) = sniff_image_format(&bytes, Some(&item.mime_type)) {
            return Some(ResolvedArtwork {
                bytes,
                content_type: mime,
                source: "drive_archive",
                ext: real_ext,
            });
        }
    }
    None
}

/// Upload custom or fetched cover art to `gdrive:gx/archive/art/<stem>.<ext>` (unencrypted).
pub async fn try_upload_art_to_drive(
    client: &Client,
    data_dir: &Path,
    stem: &str,
    ext: &str,
    bytes: Vec<u8>,
) -> Result<bool, gdrive::GDriveError> {
    let oauth = gdrive::load_oauth_state(data_dir);
    if !gdrive::status_for(&oauth).has_write_scope {
        return Ok(false);
    }
    let token = gdrive::ensure_access_token(client, data_dir).await?;
    let root = match gdrive::resolve_canonical_archive_root(
        client,
        &token,
        oauth.root_folder_id.as_deref(),
    )
    .await?
    {
        Some(r) => r,
        None => gdrive::ensure_canonical_archive_tree(client, &token).await?,
    };
    let art_folder_id = gdrive::ensure_child_folder(client, &token, &root.folder_id, "art").await?;
    let filename = format!("{stem}.{ext}");
    let existing = gdrive::find_file_in_folder(client, &token, &art_folder_id, &filename).await?;
    gdrive::upload_or_update_bytes(
        client,
        &token,
        &art_folder_id,
        existing.as_ref().map(|f| f.id.as_str()),
        &filename,
        bytes,
    )
    .await?;
    Ok(true)
}

fn is_disc_id_like(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 6
        && b.iter().all(|c| c.is_ascii_alphanumeric())
        && matches!(b[0].to_ascii_uppercase(), b'G' | b'R' | b'S' | b'D' | b'P' | b'W')
}

fn url_path_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric()
            || matches!(b, b'-' | b'_' | b'.' | b'~' | b'(' | b')' | b',' | b'\'')
        {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_gametdb_libretro_and_steam_candidates_without_prebaked_art() {
        let ww = build_online_art_candidates("GZLE01");
        assert!(ww.iter().any(|u| u.contains("raw.githubusercontent.com/libretro-thumbnails/Nintendo_-_GameCube/master/Named_Boxarts/")));
        assert!(ww.iter().any(|u| u.contains("art.gametdb.com/wii/coverHQ/US/GZLE01.jpg")));

        let doom = build_online_art_candidates("doom3");
        assert!(doom.iter().any(|u| u.contains("cdn.cloudflare.steamstatic.com/steam/apps/9050/")));

        let simpsons = build_online_art_candidates("simpsons-hit-run");
        assert!(simpsons.iter().any(|u| u.contains("Hit%20_%20Run")));
    }

    #[test]
    fn saves_and_loads_local_art_cache_tier_1() {
        let base = std::env::temp_dir().join(format!("gx_art_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        // Minimal valid PNG header + padding (>512 bytes)
        let mut fake_png = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        fake_png.extend_from_slice(&vec![0u8; 600]);
        save_local_art(&base, "GZLE01", "png", &fake_png).unwrap();
        let loaded = load_local_art(&base, "zelda-ww").expect("alias GZLE01 -> zelda-ww cache hit");
        assert_eq!(loaded.content_type, "image/png");
        assert_eq!(loaded.source, "local_cache");
        assert_eq!(loaded.bytes.len(), fake_png.len());
        let _ = fs::remove_dir_all(&base);
    }
}
