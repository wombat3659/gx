//! Direct On-Device GitHub Release Checker & Multi-OS Asset Resolver for Open-Source Native Ports.
//!
//! Queries `api.github.com` directly from the phone, Quest 3S, or desktop with persistent
//! ETag caching (`If-None-Match` -> HTTP 304) and picks the real downloadable binary/APK
//! asset for Android, Quest VR, Windows, or Linux (falling back to `/releases?per_page=5`
//! when a repo publishes prereleases/nightlies instead of `/releases/latest`).

use chrono::Utc;
use gx_core::mandates::TargetOs;
use gx_core::port_registry::{find_by_port_id, PORT_REGISTRY};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseAssetInfo {
    pub name: String,
    pub download_url: String,
    pub size_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_os: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedReleaseInfo {
    pub port_id: String,
    pub github_repo: String,
    pub latest_tag: String,
    pub release_name: String,
    pub html_url: String,
    pub apk_asset_name: Option<String>,
    pub apk_download_url: Option<String>,
    pub apk_size_bytes: Option<u64>,
    #[serde(default)]
    pub assets: Vec<ReleaseAssetInfo>,
    pub etag: Option<String>,
    pub checked_at: String,
    pub cached_304: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct ETagCacheFile {
    entries: BTreeMap<String, CachedReleaseInfo>,
}

pub fn load_release_cache(data_dir: &Path) -> BTreeMap<String, CachedReleaseInfo> {
    let p = cache_path(data_dir);
    fs::read_to_string(p)
        .ok()
        .and_then(|raw| serde_json::from_str::<ETagCacheFile>(&raw).ok())
        .map(|f| f.entries)
        .unwrap_or_default()
}

fn save_release_cache(data_dir: &Path, map: &BTreeMap<String, CachedReleaseInfo>) {
    let _ = fs::create_dir_all(data_dir);
    let p = cache_path(data_dir);
    let file = ETagCacheFile {
        entries: map.clone(),
    };
    if let Ok(json) = serde_json::to_string_pretty(&file) {
        let _ = fs::write(p, json);
    }
}

fn cache_path(data_dir: &Path) -> PathBuf {
    data_dir.join("github_ports_etag_cache.json")
}

/// Filter out non-binary metadata/signature/checksum assets (prevents v0.9.4 436-byte `release.json` bug).
fn is_ignorable_asset(name_lower: &str) -> bool {
    name_lower.ends_with(".json")
        || name_lower.ends_with(".txt")
        || name_lower.ends_with(".sha256")
        || name_lower.ends_with(".sha512")
        || name_lower.ends_with(".md5")
        || name_lower.ends_with(".sig")
        || name_lower.ends_with(".asc")
        || name_lower.ends_with(".pdb")
        || name_lower.ends_with(".blockmap")
        || name_lower.ends_with(".zsync")
        || name_lower.contains("symbols")
        || name_lower.contains("debug")
        || name_lower.contains("source")
}

fn classify_asset_os(name_lower: &str) -> Option<String> {
    if name_lower.ends_with(".apk") {
        if name_lower.contains("quest") || name_lower.contains("vr") || name_lower.contains("oculus") {
            return Some("quest".to_string());
        }
        return Some("android".to_string());
    }
    if name_lower.contains("android") && (name_lower.ends_with(".zip") || name_lower.ends_with(".7z")) {
        return Some("android".to_string());
    }
    if name_lower.contains("quest") && (name_lower.ends_with(".zip") || name_lower.ends_with(".7z")) {
        return Some("quest".to_string());
    }
    if name_lower.ends_with(".appimage")
        || name_lower.contains("linux")
        || name_lower.ends_with(".tar.gz")
        || name_lower.ends_with(".tar.xz")
    {
        return Some("linux".to_string());
    }
    if name_lower.ends_with(".exe")
        || name_lower.ends_with(".msi")
        || name_lower.contains("win64")
        || name_lower.contains("win32")
        || name_lower.contains("windows")
        || name_lower.contains("-win-")
        || name_lower.contains("_win_")
        || name_lower.contains("win-x64")
    {
        return Some("windows".to_string());
    }
    None
}

/// Choose the best downloadable asset from a GitHub release for a target OS.
pub fn pick_asset_for_os<'a>(
    info: &'a CachedReleaseInfo,
    target_os: TargetOs,
) -> Option<&'a ReleaseAssetInfo> {
    let assets = &info.assets;
    match target_os {
        TargetOs::Android => {
            // 1. Direct `.apk` not labeled exclusively for Quest/VR
            assets
                .iter()
                .find(|a| {
                    let l = a.name.to_ascii_lowercase();
                    l.ends_with(".apk") && !l.contains("quest") && !l.contains("-vr")
                })
                // 2. Any `.apk`
                .or_else(|| assets.iter().find(|a| a.name.to_ascii_lowercase().ends_with(".apk")))
                // 3. Android archive (`.zip` / `.7z`)
                .or_else(|| {
                    assets.iter().find(|a| {
                        let l = a.name.to_ascii_lowercase();
                        l.contains("android") && (l.ends_with(".zip") || l.ends_with(".7z"))
                    })
                })
        }
        TargetOs::Quest => {
            // 1. Direct Quest/VR `.apk`
            assets
                .iter()
                .find(|a| {
                    let l = a.name.to_ascii_lowercase();
                    l.ends_with(".apk")
                        && (l.contains("quest") || l.contains("vr") || l.contains("arm64"))
                })
                // 2. Any `.apk` (Android ARM64 APKs run natively on Quest)
                .or_else(|| assets.iter().find(|a| a.name.to_ascii_lowercase().ends_with(".apk")))
                // 3. Quest archive
                .or_else(|| {
                    assets.iter().find(|a| {
                        let l = a.name.to_ascii_lowercase();
                        (l.contains("quest") || l.contains("android"))
                            && (l.ends_with(".zip") || l.ends_with(".7z"))
                    })
                })
        }
        TargetOs::Windows => {
            assets
                .iter()
                .find(|a| {
                    let l = a.name.to_ascii_lowercase();
                    (l.contains("win64") || l.contains("windows") || l.contains("win-x64") || l.contains("-win"))
                        && (l.ends_with(".zip") || l.ends_with(".7z") || l.ends_with(".exe"))
                })
                .or_else(|| {
                    assets.iter().find(|a| {
                        let l = a.name.to_ascii_lowercase();
                        l.ends_with(".exe") || (l.ends_with(".zip") && !l.contains("mac") && !l.contains("linux") && !l.contains("switch") && !l.contains("wiiu"))
                    })
                })
        }
        TargetOs::Linux => {
            assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".appimage"))
                .or_else(|| {
                    assets.iter().find(|a| {
                        let l = a.name.to_ascii_lowercase();
                        l.contains("linux")
                            && (l.ends_with(".appimage")
                                || l.ends_with(".zip")
                                || l.ends_with(".tar.gz")
                                || l.ends_with(".tar.xz")
                                || l.ends_with(".7z"))
                    })
                })
        }
    }
}

/// Check latest GitHub release directly on-device for a specific `port_id` (or all tracked ports
/// when `port_id_filter` is `None`), using `If-None-Match` ETag caching.
pub async fn check_port_updates_on_device(
    client: &Client,
    data_dir: &Path,
    port_id_filter: Option<&str>,
) -> Vec<CachedReleaseInfo> {
    let mut cache = load_release_cache(data_dir);
    let targets: Vec<_> = match port_id_filter {
        Some(pid) if !pid.is_empty() && pid != "all" => {
            find_by_port_id(pid).into_iter().collect()
        }
        _ => PORT_REGISTRY
            .iter()
            .filter(|e| e.github_repo.is_some())
            .collect(),
    };

    let mut results = Vec::new();
    for entry in targets {
        let Some(repo) = entry.github_repo else {
            continue;
        };
        let prev = cache.get(entry.port_id).cloned();
        match fetch_latest_with_etag(client, entry.port_id, repo, prev.as_ref()).await {
            Ok(info) => {
                cache.insert(entry.port_id.to_string(), info.clone());
                results.push(info);
            }
            Err(_) => {
                if let Some(old) = prev {
                    results.push(old);
                }
            }
        }
    }

    save_release_cache(data_dir, &cache);
    results
}

/// Resolve a live downloadable GitHub Release asset for `(port_id, target_os)`,
/// refreshing via ETag if not already cached (or if cache lacks assets).
pub async fn resolve_port_download_asset(
    client: &Client,
    data_dir: &Path,
    port_id: &str,
    target_os: TargetOs,
) -> Result<(CachedReleaseInfo, ReleaseAssetInfo), String> {
    let entry = find_by_port_id(port_id)
        .ok_or_else(|| format!("Unknown port '{port_id}'"))?;
    let repo = entry.github_repo.ok_or_else(|| {
        format!(
            "{} has no public GitHub Releases repo configured. Connect Google Drive in Settings to download it from your Drive archive.",
            entry.display_name
        )
    })?;

    let mut cache = load_release_cache(data_dir);
    let prev = cache.get(port_id).cloned();

    // Always try a fast ETag-validated fetch (returns HTTP 304 immediately if unchanged),
    // falling back cleanly to cached data if offline.
    let info = match fetch_latest_with_etag(client, port_id, repo, prev.as_ref()).await {
        Ok(fresh) => {
            cache.insert(port_id.to_string(), fresh.clone());
            save_release_cache(data_dir, &cache);
            fresh
        }
        Err(err) => {
            if let Some(cached) = prev {
                cached
            } else {
                return Err(format!(
                    "Could not reach GitHub Releases for {repo}: {err}"
                ));
            }
        }
    };

    if let Some(asset) = pick_asset_for_os(&info, target_os) {
        return Ok((info.clone(), asset.clone()));
    }

    // Dedicated Android APK GitHub repos for ports whose upstream repo only ships desktop builds.
    if matches!(target_os, TargetOs::Android | TargetOs::Quest) {
        if let Some(android_repo) = android_apk_repo_fallback(port_id) {
            let cache_key = format!("{port_id}::android");
            let prev_android = cache.get(&cache_key).cloned();
            let android_info = match fetch_latest_with_etag(
                client,
                port_id,
                android_repo,
                prev_android.as_ref(),
            )
            .await
            {
                Ok(fresh) => {
                    cache.insert(cache_key, fresh.clone());
                    save_release_cache(data_dir, &cache);
                    Some(fresh)
                }
                Err(_) => prev_android,
            };
            if let Some(ai) = android_info {
                if let Some(asset) = pick_asset_for_os(&ai, target_os) {
                    return Ok((ai.clone(), asset.clone()));
                }
            }
        }
    }

    // Legacy fallback if cache had apk_download_url before `assets` vec existed
    if matches!(target_os, TargetOs::Android | TargetOs::Quest) {
        if let (Some(name), Some(url)) = (&info.apk_asset_name, &info.apk_download_url) {
            let asset = ReleaseAssetInfo {
                name: name.clone(),
                download_url: url.clone(),
                size_bytes: info.apk_size_bytes.unwrap_or(0),
                target_os: Some(target_os.as_str().to_string()),
            };
            return Ok((info, asset));
        }
    }

    Err(format!(
        "Latest GitHub release {} ({}) has no downloadable {} build yet. Connect Google Drive if you have a prebuilt build in your Drive archive.",
        info.latest_tag,
        repo,
        target_os.as_str()
    ))
}

fn android_apk_repo_fallback(port_id: &str) -> Option<&'static str> {
    match port_id {
        "ship-of-harkinian" => Some("Waterdish/Shipwright-Android"),
        "2ship2harkinian" => Some("Waterdish/2ship2harkinian-Android"),
        _ => None,
    }
}

fn parse_release_json(
    port_id: &str,
    repo: &str,
    json: &serde_json::Value,
    etag: Option<String>,
) -> CachedReleaseInfo {
    let latest_tag = json["tag_name"].as_str().unwrap_or("unknown").to_string();
    let release_name = json["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(&latest_tag)
        .to_string();
    let html_url = json["html_url"].as_str().unwrap_or("").to_string();

    let mut assets = Vec::new();
    let mut apk_asset_name = None;
    let mut apk_download_url = None;
    let mut apk_size_bytes = None;

    if let Some(arr) = json["assets"].as_array() {
        for a in arr {
            let name = a["name"].as_str().unwrap_or("");
            let url = a["browser_download_url"].as_str().unwrap_or("");
            let size = a["size"].as_u64().unwrap_or(0);
            if name.is_empty() || url.is_empty() {
                continue;
            }
            let lower = name.to_ascii_lowercase();
            if is_ignorable_asset(&lower) {
                continue;
            }
            let os = classify_asset_os(&lower);
            if lower.ends_with(".apk") && apk_asset_name.is_none() {
                apk_asset_name = Some(name.to_string());
                apk_download_url = Some(url.to_string());
                apk_size_bytes = Some(size);
            }
            assets.push(ReleaseAssetInfo {
                name: name.to_string(),
                download_url: url.to_string(),
                size_bytes: size,
                target_os: os,
            });
        }
    }

    CachedReleaseInfo {
        port_id: port_id.to_string(),
        github_repo: repo.to_string(),
        latest_tag,
        release_name,
        html_url,
        apk_asset_name,
        apk_download_url,
        apk_size_bytes,
        assets,
        etag,
        checked_at: Utc::now().to_rfc3339(),
        cached_304: false,
    }
}

async fn fetch_latest_with_etag(
    client: &Client,
    port_id: &str,
    repo: &str,
    prev: Option<&CachedReleaseInfo>,
) -> Result<CachedReleaseInfo, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let mut req = client
        .get(&url)
        .header("Accept", "application/vnd.github+json");
    // Only reuse ETag if previous entry already captured full `assets` list
    if let Some(etag) = prev.filter(|p| !p.assets.is_empty()).and_then(|p| p.etag.as_deref()) {
        req = req.header("If-None-Match", etag);
    }

    let resp = req
        .timeout(std::time::Duration::from_secs(12))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if resp.status().as_u16() == 304 {
        if let Some(mut old) = prev.cloned() {
            old.checked_at = Utc::now().to_rfc3339();
            old.cached_304 = true;
            return Ok(old);
        }
    }

    if resp.status().is_success() {
        let etag = resp
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
        let parsed = parse_release_json(port_id, repo, &json, etag);
        if !parsed.assets.is_empty() {
            return Ok(parsed);
        }
        // If `/releases/latest` has zero usable assets, fall through to `/releases?per_page=5`
    }

    // Fallback: query recent releases (covers repos with prereleases or Android APK in recent tag)
    let list_url = format!("https://api.github.com/repos/{repo}/releases?per_page=5");
    let list_resp = client
        .get(&list_url)
        .header("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(12))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !list_resp.status().is_success() {
        return Err(format!("GitHub HTTP {}", list_resp.status()));
    }
    let releases: Vec<serde_json::Value> = list_resp.json().await.map_err(|e| e.to_string())?;
    let mut best: Option<CachedReleaseInfo> = None;
    for rel in &releases {
        if rel["draft"].as_bool().unwrap_or(false) {
            continue;
        }
        let candidate = parse_release_json(port_id, repo, rel, None);
        if candidate.apk_download_url.is_some() {
            return Ok(candidate);
        }
        if best.is_none() && !candidate.assets.is_empty() {
            best = Some(candidate);
        }
    }

    best.ok_or_else(|| format!("No downloadable release assets found in {repo}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_platform_specific_assets_and_ignores_metadata_json() {
        let sample = serde_json::json!({
            "tag_name": "v2.0.1",
            "name": "Release 2.0.1",
            "html_url": "https://github.com/example/port/releases/tag/v2.0.1",
            "assets": [
                { "name": "release.json", "browser_download_url": "https://example.invalid/release.json", "size": 436 },
                { "name": "Port-Android.apk", "browser_download_url": "https://example.invalid/Port-Android.apk", "size": 42_000_000 },
                { "name": "Port-QuestVR.apk", "browser_download_url": "https://example.invalid/Port-QuestVR.apk", "size": 48_000_000 },
                { "name": "Port-Windows-x64.zip", "browser_download_url": "https://example.invalid/Port-Windows-x64.zip", "size": 55_000_000 },
                { "name": "Port-Linux.AppImage", "browser_download_url": "https://example.invalid/Port-Linux.AppImage", "size": 60_000_000 }
            ]
        });

        let parsed = parse_release_json("sample-port", "example/port", &sample, None);
        assert_eq!(parsed.assets.len(), 4);
        assert_eq!(
            pick_asset_for_os(&parsed, TargetOs::Android).unwrap().name,
            "Port-Android.apk"
        );
        assert_eq!(
            pick_asset_for_os(&parsed, TargetOs::Quest).unwrap().name,
            "Port-QuestVR.apk"
        );
        assert_eq!(
            pick_asset_for_os(&parsed, TargetOs::Windows).unwrap().name,
            "Port-Windows-x64.zip"
        );
        assert_eq!(
            pick_asset_for_os(&parsed, TargetOs::Linux).unwrap().name,
            "Port-Linux.AppImage"
        );
    }
}
