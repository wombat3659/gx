//! Standalone On-Device Google Drive API v3 + Loopback OAuth2 (`127.0.0.1:8780`).
//!
//! * Requests FULL Google Drive read/write scope (`https://www.googleapis.com/auth/drive`)
//!   so phones, Quest 3S, and desktops can read, organize, upload save/o2r backups, and
//!   manage unencrypted `ports/` directly with ZERO Shadow PC proxy!
//! * Zero hardcoded credentials: user supplies their own OAuth client ID/secret at runtime
//!   and tokens are persisted strictly in device-local `<data_dir>/gdrive_oauth.json`.

use chrono::{DateTime, Duration, Utc};
use gx_core::GX_USER_AGENT;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use thiserror::Error;

/// Full Drive read/write scope (fixes v0.9.4 read-only `insufficientPermissions` error on mobile backups).
pub const GDRIVE_FULL_RW_SCOPE: &str = "https://www.googleapis.com/auth/drive";

/// Canonical Google Drive runtime archive path (`gdrive:gx/archive/`).
pub const DRIVE_CANONICAL_ROOT_PATH: &str = gx_core::mandates::GDRIVE_CANONICAL_ROOT;
/// Read-only legacy fallback root if `gx/archive/` does not exist yet.
pub const DRIVE_LEGACY_ROOT_PATH: &str = gx_core::mandates::GDRIVE_LEGACY_ROOT;
/// Development folder that MUST ALWAYS be ignored by the runtime `gx` app.
pub const DRIVE_IGNORED_DEV_PATH: &str = gx_core::mandates::GDRIVE_IGNORED_DEV_DIR;

const DRIVE_FOLDER_MIME: &str = "application/vnd.google-apps.folder";

/// Canonical subfolder tree under `gdrive:gx/archive/`.
pub const DRIVE_CANONICAL_SUBPATHS: &[&[&str]] = &[
    &["art"],
    &["games"],
    &["system"],
    &["ports", "windows"],
    &["ports", "linux"],
    &["ports", "android"],
    &["ports", "quest-vr"],
    &["saves", "windows"],
    &["saves", "linux"],
    &["saves", "android"],
    &["saves", "quest-vr"],
    &["mods", "shared"],
    &["mods", "windows"],
    &["mods", "linux"],
    &["mods", "android"],
    &["mods", "quest-vr"],
];

/// Hard boundary: `gx/development/` (builds, source zips, docs, screenshots) is NEVER read,
/// scanned, or displayed by the runtime app.
pub fn is_ignored_drive_path(path: &str) -> bool {
    let norm = path.trim().replace('\\', "/").to_ascii_lowercase();
    let trimmed = norm.trim_start_matches("gdrive:").trim_start_matches('/');
    trimmed == "gx/development"
        || trimmed.starts_with("gx/development/")
        || trimmed == "development"
        || trimmed.starts_with("development/")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveStorageQuota {
    pub limit_bytes: Option<u64>,
    pub usage_bytes: Option<u64>,
    pub usage_in_drive_bytes: Option<u64>,
    pub free_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedDriveArchiveRoot {
    pub folder_id: String,
    pub path_label: String,
    pub is_legacy_fallback: bool,
}

#[derive(Debug, Error)]
pub enum GDriveError {
    #[error("Google Drive OAuth is not configured (save client_id in Settings first)")]
    NotConfigured,
    #[error("Google Drive is not signed in (complete loopback OAuth sign-in)")]
    NotSignedIn,
    #[error("Refused to access ignored development folder: {0}")]
    IgnoredDevelopmentPath(String),
    #[error("Google Drive API error ({status}): {body}")]
    Api { status: u16, body: String },
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GDriveOAuthState {
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    pub redirect_uri: String,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
    pub scope: String,
    pub root_folder_id: Option<String>,
    #[serde(default)]
    pub remote_name: Option<String>,
    #[serde(default)]
    pub auth_source: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GDriveStatusResponse {
    pub ok: bool,
    pub configured: bool,
    pub signed_in: bool,
    pub has_write_scope: bool,
    pub scope: String,
    pub client_id: Option<String>,
    pub has_client_secret: bool,
    pub root_folder_id: Option<String>,
    pub remote_name: Option<String>,
    pub auth_source: Option<String>,
    pub canonical_root_path: String,
    pub legacy_fallback_path: String,
    pub ignored_dev_path: String,
    pub direct_on_device: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveFileItem {
    pub id: String,
    pub name: String,
    #[serde(rename = "mimeType")]
    pub mime_type: String,
    #[serde(default)]
    pub size: Option<String>,
    #[serde(rename = "modifiedTime", default)]
    pub modified_time: Option<String>,
}

/// Build a pure-Rust `reqwest::Client` using `rustls` (`ring`) + `webpki-roots`
/// so HTTPS works reliably across Linux, Windows (`zigbuild`), Android CLI, and Quest APKs.
pub fn build_pure_rust_http_client() -> Result<Client, GDriveError> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .expect("valid TLS protocol versions")
        .with_root_certificates(roots)
        .with_no_client_auth();

    let client = Client::builder()
        .user_agent(GX_USER_AGENT)
        .use_preconfigured_tls(tls)
        .build()?;
    Ok(client)
}

pub fn load_oauth_state(data_dir: &Path) -> GDriveOAuthState {
    let path = oauth_path(data_dir);
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_oauth_state(data_dir: &Path, state: &GDriveOAuthState) -> Result<(), GDriveError> {
    use std::io::Write;
    fs::create_dir_all(data_dir)?;
    let path = oauth_path(data_dir);
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_string_pretty(state)?;
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data.as_bytes())?;
        let _ = f.sync_all();
    }
    fs::rename(tmp, path)?;
    Ok(())
}

pub fn clear_oauth_tokens(data_dir: &Path) -> Result<(), GDriveError> {
    let mut state = load_oauth_state(data_dir);
    state.access_token = None;
    state.refresh_token = None;
    state.expires_at = None;
    save_oauth_state(data_dir, &state)
}

pub fn status_for(state: &GDriveOAuthState) -> GDriveStatusResponse {
    let configured = !state.client_id.trim().is_empty()
        || state.access_token.is_some()
        || state.refresh_token.is_some();
    let signed_in = state.access_token.is_some() || state.refresh_token.is_some();
    let effective_scope = if state.scope.is_empty() {
        GDRIVE_FULL_RW_SCOPE.to_string()
    } else {
        state.scope.clone()
    };
    let scope_tokens: Vec<&str> = effective_scope.split_whitespace().collect();
    let has_full_drive = scope_tokens
        .iter()
        .any(|s| *s == "https://www.googleapis.com/auth/drive" || *s == "https://www.googleapis.com/auth/drive.file");
    let has_write_scope = has_full_drive
        || (effective_scope.contains("auth/drive")
            && !scope_tokens.iter().any(|s| s.ends_with("drive.readonly") || s.ends_with("drive.metadata.readonly")));
    GDriveStatusResponse {
        ok: true,
        configured,
        signed_in,
        has_write_scope,
        scope: effective_scope,
        client_id: (!state.client_id.trim().is_empty()).then(|| state.client_id.clone()),
        has_client_secret: !state.client_secret.trim().is_empty(),
        root_folder_id: state.root_folder_id.clone(),
        remote_name: state.remote_name.clone(),
        auth_source: state.auth_source.clone(),
        canonical_root_path: DRIVE_CANONICAL_ROOT_PATH.to_string(),
        legacy_fallback_path: DRIVE_LEGACY_ROOT_PATH.to_string(),
        ignored_dev_path: DRIVE_IGNORED_DEV_PATH.to_string(),
        direct_on_device: true,
    }
}

/// Optional build-time public Android OAuth 2.0 Client ID (Android OAuth clients NEVER use a
/// client_secret; public repo leaves this unset so open-source builds stay 100% clean while
/// personal release APKs can set `GX_ANDROID_OAUTH_CLIENT_ID` at build time).
pub fn embedded_android_oauth_client_id() -> Option<&'static str> {
    option_env!("GX_ANDROID_OAUTH_CLIENT_ID")
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Optional build-time release keystore SHA-1 fingerprint displayed in Settings so the user can
/// register an Android OAuth 2.0 Client ID in Google Cloud Console without running keytool.
pub fn embedded_release_sha1() -> Option<&'static str> {
    option_env!("GX_ANDROID_RELEASE_SHA1")
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Compute Google's authorized reversed-client-ID redirect URI for an Android OAuth 2.0 Client ID:
/// `<PREFIX>.apps.googleusercontent.com` -> `com.googleusercontent.apps.<PREFIX>:/oauth2redirect`.
pub fn android_oauth_redirect_uri(client_id: &str) -> Option<String> {
    let trimmed = client_id.trim();
    let prefix = trimmed.strip_suffix(".apps.googleusercontent.com")?;
    if prefix.is_empty() {
        return None;
    }
    Some(format!("com.googleusercontent.apps.{prefix}:/oauth2redirect"))
}

#[derive(Debug, Clone)]
pub struct PkceOAuthSession {
    pub state_nonce: String,
    pub code_verifier: String,
    pub client_id: String,
    pub redirect_uri: String,
    pub is_android_native: bool,
}

/// Pure-Rust base64url encoder without padding (RFC 4648 §5) for PKCE `S256`.
fn base64url_nopad(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((input.len() * 4 + 2) / 3);
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i] as u32;
        let b1 = if i + 1 < input.len() { input[i + 1] as u32 } else { 0 };
        let b2 = if i + 2 < input.len() { input[i + 2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if i + 1 < input.len() {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        }
        if i + 2 < input.len() {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        }
        i += 3;
    }
    out
}

/// Pure-Rust FIPS 180-4 SHA-256 digest (used strictly for PKCE `S256` challenge).
fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn pkce_s256_challenge(verifier: &str) -> String {
    base64url_nopad(&sha256_bytes(verifier.as_bytes()))
}

/// Generate a PKCE `S256` OAuth2 start URL for either:
/// - Native Android / Quest OAuth 2.0 Client ID (zero `client_secret`, custom URI redirect)
/// - Loopback `127.0.0.1:<port>` OAuth (desktop / fallback)
pub fn build_pkce_oauth_start(
    state: &GDriveOAuthState,
    port: u16,
    prefer_android_custom_uri: bool,
) -> Result<(String, PkceOAuthSession), GDriveError> {
    let client_id = if !state.client_id.trim().is_empty() {
        state.client_id.trim().to_string()
    } else if let Some(embedded) = embedded_android_oauth_client_id() {
        embedded.to_string()
    } else {
        return Err(GDriveError::NotConfigured);
    };

    // Use custom reversed-client-id redirect ONLY when caller is Android native AND no desktop
    // client_secret is configured (Android OAuth clients never use a secret).
    let use_android_uri = prefer_android_custom_uri
        && state.client_secret.trim().is_empty()
        && android_oauth_redirect_uri(&client_id).is_some();

    let redirect_uri = if use_android_uri {
        android_oauth_redirect_uri(&client_id).unwrap()
    } else if !state.redirect_uri.trim().is_empty() {
        state.redirect_uri.clone()
    } else {
        format!("http://127.0.0.1:{port}/api/gdrive/oauth/callback")
    };

    // High-entropy PKCE code_verifier (two UUIDv4s = 256 bits -> 43+ base64url chars)
    let mut rand_bytes = [0u8; 32];
    rand_bytes[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    rand_bytes[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    let code_verifier = base64url_nopad(&rand_bytes);
    let challenge = pkce_s256_challenge(&code_verifier);
    let state_nonce = uuid::Uuid::new_v4().simple().to_string();

    let auth_url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&code_challenge={}&code_challenge_method=S256&state={}",
        pct_encode(&client_id),
        pct_encode(&redirect_uri),
        pct_encode(GDRIVE_FULL_RW_SCOPE),
        pct_encode(&challenge),
        pct_encode(&state_nonce),
    );

    Ok((
        auth_url,
        PkceOAuthSession {
            state_nonce,
            code_verifier,
            client_id,
            redirect_uri,
            is_android_native: use_android_uri,
        },
    ))
}

/// Generate loopback `127.0.0.1` OAuth2 consent URL requesting full Drive read/write scope.
pub fn build_oauth_start_url(state: &GDriveOAuthState, port: u16) -> Result<String, GDriveError> {
    if state.client_id.trim().is_empty() {
        return Err(GDriveError::NotConfigured);
    }
    let redirect = if state.redirect_uri.trim().is_empty() {
        format!("http://127.0.0.1:{port}/api/gdrive/oauth/callback")
    } else {
        state.redirect_uri.clone()
    };
    Ok(format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent",
        pct_encode(state.client_id.trim()),
        pct_encode(&redirect),
        pct_encode(GDRIVE_FULL_RW_SCOPE),
    ))
}

#[derive(Debug, Deserialize)]
struct TokenResp {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    scope: Option<String>,
}

/// Exchange loopback or Android PKCE authorization code for access + refresh tokens,
/// persist locally with fsync, and automatically discover `gx/archive` (or `Archive_01`)
/// so the user never has to paste a Folder ID.
pub async fn exchange_oauth_code_with_pkce(
    client: &Client,
    data_dir: &Path,
    code: &str,
    port: u16,
    pkce: Option<&PkceOAuthSession>,
) -> Result<GDriveOAuthState, GDriveError> {
    let mut state = load_oauth_state(data_dir);
    let client_id = pkce
        .map(|p| p.client_id.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| (!state.client_id.trim().is_empty()).then(|| state.client_id.clone()))
        .or_else(|| embedded_android_oauth_client_id().map(String::from))
        .ok_or(GDriveError::NotConfigured)?;

    let redirect = pkce
        .map(|p| p.redirect_uri.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if state.redirect_uri.trim().is_empty() {
                format!("http://127.0.0.1:{port}/api/gdrive/oauth/callback")
            } else {
                state.redirect_uri.clone()
            }
        });

    let mut form = vec![
        ("code", code.to_string()),
        ("client_id", client_id.clone()),
        ("redirect_uri", redirect.clone()),
        ("grant_type", "authorization_code".to_string()),
    ];
    if let Some(sess) = pkce {
        form.push(("code_verifier", sess.code_verifier.clone()));
    }
    if !state.client_secret.trim().is_empty() && !pkce.map(|p| p.is_android_native).unwrap_or(false) {
        form.push(("client_secret", state.client_secret.clone()));
    }

    let resp = client
        .post("https://oauth2.googleapis.com/token")
        .form(&form)
        .send()
        .await?;
    let status = resp.status().as_u16();
    if status >= 400 {
        return Err(GDriveError::Api {
            status,
            body: resp.text().await.unwrap_or_default(),
        });
    }
    let tok: TokenResp = resp.json().await?;
    state.client_id = client_id;
    state.redirect_uri = redirect;
    state.access_token = Some(tok.access_token.clone());
    if let Some(rt) = tok.refresh_token {
        state.refresh_token = Some(rt);
    }
    state.expires_at = tok
        .expires_in
        .map(|s| Utc::now() + Duration::seconds(s.saturating_sub(60)));
    state.scope = tok
        .scope
        .unwrap_or_else(|| GDRIVE_FULL_RW_SCOPE.to_string());
    state.auth_source = Some(if pkce.map(|p| p.is_android_native).unwrap_or(false) {
        "android_pkce".to_string()
    } else {
        "oauth_pkce".to_string()
    });

    // Auto-discover `gx/archive` (falling back to `Archive_01`) by name so user NEVER pastes Folder IDs!
    if state.root_folder_id.as_deref().map(str::trim).unwrap_or("").is_empty() {
        if let Ok(Some(found)) = resolve_canonical_archive_root(client, &tok.access_token, None).await {
            state.root_folder_id = Some(found.folder_id);
        }
    }

    save_oauth_state(data_dir, &state)?;
    Ok(state)
}

/// Exchange loopback authorization code for access + refresh tokens and persist locally.
pub async fn exchange_oauth_code(
    client: &Client,
    data_dir: &Path,
    code: &str,
    port: u16,
) -> Result<GDriveOAuthState, GDriveError> {
    exchange_oauth_code_with_pkce(client, data_dir, code, port, None).await
}

/// Ensure a fresh bearer token (auto-refreshing if expired).
pub async fn ensure_access_token(
    client: &Client,
    data_dir: &Path,
) -> Result<String, GDriveError> {
    let mut state = load_oauth_state(data_dir);
    let expired = state
        .expires_at
        .map(|exp| Utc::now() >= exp)
        .unwrap_or(false);

    if let Some(tok) = &state.access_token {
        if !expired {
            return Ok(tok.clone());
        }
    }

    let Some(rt) = state.refresh_token.clone() else {
        return Err(GDriveError::NotSignedIn);
    };
    if state.client_id.trim().is_empty() {
        return Err(GDriveError::Api {
            status: 401,
            body: "Access token expired and no OAuth Client ID is saved for automatic refresh. Re-import your rclone.conf (with client_id & client_secret) or reconnect Google Drive in Settings.".into(),
        });
    }

    let mut form = vec![
        ("client_id", state.client_id.clone()),
        ("refresh_token", rt),
        ("grant_type", "refresh_token".to_string()),
    ];
    if !state.client_secret.trim().is_empty() {
        form.push(("client_secret", state.client_secret.clone()));
    }

    let resp = client
        .post("https://oauth2.googleapis.com/token")
        .form(&form)
        .send()
        .await?;
    let status = resp.status().as_u16();
    if status >= 400 {
        return Err(GDriveError::Api {
            status,
            body: resp.text().await.unwrap_or_default(),
        });
    }
    let tok: TokenResp = resp.json().await?;
    state.access_token = Some(tok.access_token.clone());
    state.expires_at = tok
        .expires_in
        .map(|s| Utc::now() + Duration::seconds(s.saturating_sub(60)));
    save_oauth_state(data_dir, &state)?;
    Ok(tok.access_token)
}

/// Query real Google Drive `about.storageQuota` (never hardcoded storage numbers!).
pub async fn query_drive_storage_quota(
    client: &Client,
    token: &str,
) -> Result<DriveStorageQuota, GDriveError> {
    let resp = client
        .get("https://www.googleapis.com/drive/v3/about?fields=storageQuota")
        .bearer_auth(token)
        .send()
        .await?;
    let status = resp.status().as_u16();
    if status >= 400 {
        return Err(GDriveError::Api {
            status,
            body: resp.text().await.unwrap_or_default(),
        });
    }
    #[derive(Deserialize)]
    struct QuotaRaw {
        limit: Option<String>,
        usage: Option<String>,
        #[serde(rename = "usageInDrive")]
        usage_in_drive: Option<String>,
    }
    #[derive(Deserialize)]
    struct AboutResp {
        #[serde(rename = "storageQuota")]
        storage_quota: QuotaRaw,
    }
    let parsed: AboutResp = resp.json().await?;
    let limit_bytes = parsed.storage_quota.limit.and_then(|s| s.parse::<u64>().ok());
    let usage_bytes = parsed.storage_quota.usage.and_then(|s| s.parse::<u64>().ok());
    let usage_in_drive_bytes = parsed
        .storage_quota
        .usage_in_drive
        .and_then(|s| s.parse::<u64>().ok());
    let free_bytes = match (limit_bytes, usage_bytes) {
        (Some(lim), Some(used)) => Some(lim.saturating_sub(used)),
        _ => None,
    };
    Ok(DriveStorageQuota {
        limit_bytes,
        usage_bytes,
        usage_in_drive_bytes,
        free_bytes,
    })
}

/// List direct children of a Google Drive folder on-device, always filtering out `development`.
pub async fn list_folder(
    client: &Client,
    token: &str,
    folder_id: &str,
) -> Result<Vec<DriveFileItem>, GDriveError> {
    let q = format!("'{folder_id}' in parents and trashed = false");
    let url = format!(
        "https://www.googleapis.com/drive/v3/files?q={}&fields=files(id,name,mimeType,size,modifiedTime)&pageSize=200",
        pct_encode(&q)
    );
    let resp = client.get(url).bearer_auth(token).send().await?;
    let status = resp.status().as_u16();
    if status >= 400 {
        return Err(GDriveError::Api {
            status,
            body: resp.text().await.unwrap_or_default(),
        });
    }
    #[derive(Deserialize)]
    struct ListResp {
        files: Vec<DriveFileItem>,
    }
    let parsed: ListResp = resp.json().await?;
    Ok(parsed
        .files
        .into_iter()
        .filter(|f| !is_ignored_drive_path(&f.name))
        .collect())
}

/// Find a direct child folder by exact name under `parent_id` (`"root"` for My Drive).
pub async fn find_child_folder(
    client: &Client,
    token: &str,
    parent_id: &str,
    name: &str,
) -> Result<Option<String>, GDriveError> {
    if is_ignored_drive_path(name) {
        return Err(GDriveError::IgnoredDevelopmentPath(name.to_string()));
    }
    let escaped = name.replace('\'', "\\'");
    let q = format!(
        "'{parent_id}' in parents and name = '{escaped}' and mimeType = '{DRIVE_FOLDER_MIME}' and trashed = false"
    );
    let url = format!(
        "https://www.googleapis.com/drive/v3/files?q={}&fields=files(id,name)&pageSize=5",
        pct_encode(&q)
    );
    let resp = client.get(url).bearer_auth(token).send().await?;
    let status = resp.status().as_u16();
    if status >= 400 {
        return Err(GDriveError::Api {
            status,
            body: resp.text().await.unwrap_or_default(),
        });
    }
    #[derive(Deserialize)]
    struct IdItem {
        id: String,
    }
    #[derive(Deserialize)]
    struct ListResp {
        files: Vec<IdItem>,
    }
    let parsed: ListResp = resp.json().await?;
    Ok(parsed.files.into_iter().next().map(|f| f.id))
}

/// Find or create a direct child folder under `parent_id`.
pub async fn ensure_child_folder(
    client: &Client,
    token: &str,
    parent_id: &str,
    name: &str,
) -> Result<String, GDriveError> {
    if is_ignored_drive_path(name) {
        return Err(GDriveError::IgnoredDevelopmentPath(name.to_string()));
    }
    if let Some(existing) = find_child_folder(client, token, parent_id, name).await? {
        return Ok(existing);
    }
    let body = serde_json::json!({
        "name": name,
        "mimeType": DRIVE_FOLDER_MIME,
        "parents": [parent_id],
    });
    let resp = client
        .post("https://www.googleapis.com/drive/v3/files?fields=id")
        .bearer_auth(token)
        .json(&body)
        .send()
        .await?;
    let status = resp.status().as_u16();
    if status >= 400 {
        return Err(GDriveError::Api {
            status,
            body: resp.text().await.unwrap_or_default(),
        });
    }
    let val: serde_json::Value = resp.json().await?;
    Ok(val["id"].as_str().unwrap_or_default().to_string())
}

/// Resolve the runtime Google Drive archive root:
/// 1. Explicit `root_folder_id` saved by user (if set)
/// 2. Canonical `gdrive:gx/archive/`
/// 3. Read-only legacy fallback `gdrive:Archive_01/` if `gx/archive/` does not exist yet
/// NEVER reads or resolves `gx/development/`.
pub async fn resolve_canonical_archive_root(
    client: &Client,
    token: &str,
    explicit_root_id: Option<&str>,
) -> Result<Option<ResolvedDriveArchiveRoot>, GDriveError> {
    if let Some(id) = explicit_root_id.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(Some(ResolvedDriveArchiveRoot {
            folder_id: id.to_string(),
            path_label: DRIVE_CANONICAL_ROOT_PATH.to_string(),
            is_legacy_fallback: false,
        }));
    }

    if let Some(gx_id) = find_child_folder(client, token, "root", "gx").await? {
        if let Some(archive_id) = find_child_folder(client, token, &gx_id, "archive").await? {
            return Ok(Some(ResolvedDriveArchiveRoot {
                folder_id: archive_id,
                path_label: DRIVE_CANONICAL_ROOT_PATH.to_string(),
                is_legacy_fallback: false,
            }));
        }
    }

    if let Some(legacy_id) = find_child_folder(client, token, "root", DRIVE_LEGACY_ROOT_PATH).await? {
        return Ok(Some(ResolvedDriveArchiveRoot {
            folder_id: legacy_id,
            path_label: DRIVE_LEGACY_ROOT_PATH.to_string(),
            is_legacy_fallback: true,
        }));
    }

    Ok(None)
}

/// Create the canonical `gdrive:gx/archive/` tree (never touches `gx/development/` or deletes `Archive_01/`).
pub async fn ensure_canonical_archive_tree(
    client: &Client,
    token: &str,
) -> Result<ResolvedDriveArchiveRoot, GDriveError> {
    let gx_id = ensure_child_folder(client, token, "root", "gx").await?;
    let archive_id = ensure_child_folder(client, token, &gx_id, "archive").await?;
    for chain in DRIVE_CANONICAL_SUBPATHS {
        let mut parent = archive_id.clone();
        for seg in *chain {
            parent = ensure_child_folder(client, token, &parent, seg).await?;
        }
    }
    Ok(ResolvedDriveArchiveRoot {
        folder_id: archive_id,
        path_label: DRIVE_CANONICAL_ROOT_PATH.to_string(),
        is_legacy_fallback: false,
    })
}

/// Find a non-folder file by exact name inside `parent_folder_id`.
pub async fn find_file_in_folder(
    client: &Client,
    token: &str,
    parent_folder_id: &str,
    filename: &str,
) -> Result<Option<DriveFileItem>, GDriveError> {
    let escaped = filename.replace('\'', "\\'");
    let q = format!(
        "'{parent_folder_id}' in parents and name = '{escaped}' and mimeType != '{DRIVE_FOLDER_MIME}' and trashed = false"
    );
    let url = format!(
        "https://www.googleapis.com/drive/v3/files?q={}&fields=files(id,name,mimeType,size,modifiedTime)&pageSize=5",
        pct_encode(&q)
    );
    let resp = client.get(url).bearer_auth(token).send().await?;
    let status = resp.status().as_u16();
    if status >= 400 {
        return Err(GDriveError::Api {
            status,
            body: resp.text().await.unwrap_or_default(),
        });
    }
    #[derive(Deserialize)]
    struct ListResp {
        files: Vec<DriveFileItem>,
    }
    let parsed: ListResp = resp.json().await?;
    Ok(parsed.files.into_iter().next())
}

/// Download raw bytes of a Drive file by ID.
pub async fn download_file_bytes(
    client: &Client,
    token: &str,
    file_id: &str,
) -> Result<Vec<u8>, GDriveError> {
    let url = format!("https://www.googleapis.com/drive/v3/files/{file_id}?alt=media");
    let resp = client.get(url).bearer_auth(token).send().await?;
    let status = resp.status().as_u16();
    if status >= 400 {
        return Err(GDriveError::Api {
            status,
            body: resp.text().await.unwrap_or_default(),
        });
    }
    Ok(resp.bytes().await?.to_vec())
}

/// Direct on-device multipart upload (or in-place PATCH update) for unencrypted save backups,
/// `.o2r` profiles, cover art, and updated ports.
pub async fn upload_or_update_bytes(
    client: &Client,
    token: &str,
    parent_folder_id: &str,
    existing_file_id: Option<&str>,
    filename: &str,
    bytes: Vec<u8>,
) -> Result<String, GDriveError> {
    if let Some(fid) = existing_file_id {
        let url = format!(
            "https://www.googleapis.com/upload/drive/v3/files/{fid}?uploadType=media&fields=id"
        );
        let resp = client
            .patch(url)
            .bearer_auth(token)
            .header("Content-Type", "application/octet-stream")
            .body(bytes)
            .send()
            .await?;
        let status = resp.status().as_u16();
        if status >= 400 {
            return Err(GDriveError::Api {
                status,
                body: resp.text().await.unwrap_or_default(),
            });
        }
        let val: serde_json::Value = resp.json().await?;
        return Ok(val["id"].as_str().unwrap_or(fid).to_string());
    }

    let boundary = format!("gxmesh_boundary_{}", &uuid::Uuid::new_v4().to_string()[..8]);
    let meta = serde_json::json!({
        "name": filename,
        "parents": [parent_folder_id],
    });
    let mut body = Vec::with_capacity(bytes.len() + 512);
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n",
            meta
        )
        .as_bytes(),
    );
    body.extend_from_slice(&bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let resp = client
        .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart&fields=id")
        .bearer_auth(token)
        .header(
            "Content-Type",
            format!("multipart/related; boundary={boundary}"),
        )
        .body(body)
        .send()
        .await?;
    let status = resp.status().as_u16();
    if status >= 400 {
        return Err(GDriveError::Api {
            status,
            body: resp.text().await.unwrap_or_default(),
        });
    }
    let val: serde_json::Value = resp.json().await?;
    Ok(val["id"].as_str().unwrap_or_default().to_string())
}

/// Direct Drive media download URL used by `downloader.rs` for zero-RAM-buffer chunked streaming.
pub fn drive_media_url(file_id: &str) -> String {
    format!("https://www.googleapis.com/drive/v3/files/{file_id}?alt=media")
}

/// Paginated folder listing (handles folders with >200 files) while always blocking `gx/development/`.
pub async fn list_folder_all(
    client: &Client,
    token: &str,
    folder_id: &str,
) -> Result<Vec<DriveFileItem>, GDriveError> {
    let mut out = Vec::new();
    let mut page_token: Option<String> = None;
    let q = format!("'{folder_id}' in parents and trashed = false");

    loop {
        let mut url = format!(
            "https://www.googleapis.com/drive/v3/files?q={}&fields=nextPageToken,files(id,name,mimeType,size,modifiedTime)&pageSize=500",
            pct_encode(&q)
        );
        if let Some(pt) = &page_token {
            url.push_str(&format!("&pageToken={}", pct_encode(pt)));
        }
        let resp = client.get(url).bearer_auth(token).send().await?;
        let status = resp.status().as_u16();
        if status >= 400 {
            return Err(GDriveError::Api {
                status,
                body: resp.text().await.unwrap_or_default(),
            });
        }
        #[derive(Deserialize)]
        struct PagedListResp {
            #[serde(rename = "nextPageToken", default)]
            next_page_token: Option<String>,
            #[serde(default)]
            files: Vec<DriveFileItem>,
        }
        let parsed: PagedListResp = resp.json().await?;
        for f in parsed.files {
            if !is_ignored_drive_path(&f.name) {
                out.push(f);
            }
        }
        match parsed.next_page_token {
            Some(pt) if !pt.is_empty() => page_token = Some(pt),
            _ => break,
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrivePortEntry {
    pub file_id: String,
    pub filename: String,
    pub size_bytes: u64,
    pub port_id: String,
    pub game_id: String,
    pub target_os: gx_core::mandates::TargetOs,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub vr_mode: Option<gx_core::mandates::VrMode>,
    #[serde(default)]
    pub android_package: Option<String>,
    #[serde(default)]
    pub github_repo: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveVolumeFile {
    pub file_id: String,
    pub filename: String,
    pub size_bytes: u64,
    pub volume_index: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriveEntryRole {
    #[default]
    Base,
    Update,
    Dlc,
    Mod,
}

/// Detect whether a Drive folder name is a shared console bucket (e.g. `games/switch/`)
/// so loose ROM/NSP/XCI/NSZ files inside it derive their own `game_id` instead of collapsing
/// into a single entry titled `"switch"` with `console: "Vault Game"`.
pub fn console_bucket_label(folder_name: &str) -> Option<&'static str> {
    match folder_name.trim().to_ascii_lowercase().as_str() {
        "switch" | "nsw" | "ns" => Some("Switch"),
        "switch2" | "switch 2" | "switch-2" | "ns2" => Some("Switch 2"),
        "wiiu" | "wii u" | "wii-u" => Some("Wii U"),
        "wii" => Some("Wii"),
        "gamecube" | "gc" | "ngc" => Some("GameCube"),
        "n64" => Some("N64"),
        "snes" => Some("SNES"),
        "nds" | "ds" => Some("NDS"),
        "3ds" => Some("3DS"),
        "gba" => Some("GBA"),
        "gbc" => Some("GBC"),
        "ps2" => Some("PS2"),
        "pc" => Some("PC"),
        _ => None,
    }
}

/// True if `word` appears in `haystack` delimited by non-alphanumeric boundaries (or string ends).
fn contains_word_boundary(haystack: &str, word: &str) -> bool {
    let wb = word.as_bytes();
    let hb = haystack.as_bytes();
    if wb.is_empty() || wb.len() > hb.len() {
        return false;
    }
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(word) {
        let idx = start + rel;
        let end = idx + wb.len();
        let left_ok = idx == 0 || !hb[idx - 1].is_ascii_alphanumeric();
        let right_ok = end == hb.len() || !hb[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

/// True if `lower` contains a bracketed non-zero numeric Switch patch tag like `[v65536]` or `[v786432]`.
/// `[v0]` is a base dump and returns `false`.
fn has_nonzero_switch_patch_tag(lower: &str) -> bool {
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i + 3 < bytes.len() {
        if bytes[i] == b'[' && bytes[i + 1] == b'v' {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 2 && j < bytes.len() && bytes[j] == b']' {
                if let Ok(ver) = lower[i + 2..j].parse::<u64>() {
                    if ver > 0 {
                        return true;
                    }
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    false
}

/// True if `lower` contains an explicit update version tag like `v1.1`, `v1.2`, `v1.3`, `v2.0`+
/// bounded by non-alphanumeric delimiters. Base `v1.0` / `v1.0.0` tags return `false`.
fn has_update_semver_tag(lower: &str) -> bool {
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i + 3 < bytes.len() {
        if bytes[i] == b'v' && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 && j < bytes.len() && bytes[j] == b'.' {
                let major_str = &lower[i + 1..j];
                let k_start = j + 1;
                let mut k = k_start;
                while k < bytes.len() && bytes[k].is_ascii_digit() {
                    k += 1;
                }
                if k > k_start {
                    let minor_str = &lower[k_start..k];
                    let right_ok = k == bytes.len() || !bytes[k].is_ascii_alphanumeric();
                    if right_ok {
                        if let (Ok(major), Ok(minor)) =
                            (major_str.parse::<u32>(), minor_str.parse::<u32>())
                        {
                            if major >= 2 || (major == 1 && minor >= 1) {
                                return true;
                            }
                        }
                    }
                }
                i = k;
                continue;
            }
        }
        i += 1;
    }
    false
}

/// Return a bracketed 16-hex-character Switch title ID (`0100[0-9a-f]{12}`) if present.
/// GameCube/Wii IDs like `[GM4E01]`, `[RMGE01]` and CRC tags like `[A1B2C3D4]` never match.
fn find_switch_title_id(lower: &str) -> Option<&str> {
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i + 18 <= bytes.len() {
        if bytes[i] == b'[' && bytes[i + 17] == b']' {
            let tid = &lower[i + 1..i + 17];
            if tid.starts_with("0100") && tid.chars().all(|c| c.is_ascii_hexdigit()) {
                return Some(tid);
            }
        }
        i += 1;
    }
    None
}

/// True when the entry clearly belongs to Nintendo Switch context (extension, folder, or title ID).
fn is_switch_context(lower: &str, folder_low: &str) -> bool {
    lower.ends_with(".nsp")
        || lower.ends_with(".xci")
        || lower.ends_with(".nsz")
        || folder_low == "switch"
        || folder_low.starts_with("switch/")
        || folder_low.ends_with("/switch")
        || folder_low.contains("/switch/")
        || find_switch_title_id(lower).is_some()
}

/// Classify a Drive game/file entry as `Base`, `Update`, `Dlc`, or `Mod`.
/// Uses strict rules so legitimate `v1.0` / `[v0]` base dumps, N64 `(v1.1)`/`(v1.2)` revisions,
/// GameCube/Wii `[GM4E01]`/`[RMGE01]` IDs, CRC tags `[A1B2C3D4]`, and titles containing
/// substrings like "Modern" or "ModNation" remain `Base`.
pub fn classify_drive_entry_role(filename: &str, folder_name: &str) -> DriveEntryRole {
    let lower = filename.trim().to_ascii_lowercase();
    let folder_low = folder_name.trim().to_ascii_lowercase();

    if folder_low == "mods" || folder_low.starts_with("mods/") {
        return DriveEntryRole::Mod;
    }

    // Check explicit bracketed 16-hex Switch title IDs: [0100...000] = base, ...800 = update, other = DLC.
    let switch_tid = find_switch_title_id(&lower);
    if let Some(tid) = switch_tid {
        if tid.ends_with("800") {
            return DriveEntryRole::Update;
        }
        if !tid.ends_with("000") {
            return DriveEntryRole::Dlc;
        }
    }

    // Mod / patch / readme detection (word-boundary safe).
    if lower.contains("mareshine")
        || contains_word_boundary(&lower, "readme")
        || contains_word_boundary(&lower, "patch")
        || contains_word_boundary(&lower, "mod")
        || lower.contains("hd-pack")
        || lower.contains("hd_pack")
        || contains_word_boundary(&lower, "retex")
        || contains_word_boundary(&lower, "texture")
    {
        return DriveEntryRole::Mod;
    }

    // DLC detection (word-boundary safe).
    if contains_word_boundary(&lower, "dlc")
        || contains_word_boundary(&lower, "unlocker")
        || contains_word_boundary(&lower, "expansion")
    {
        return DriveEntryRole::Dlc;
    }

    // Explicit update markers only; require Switch context before applying `v1.1+` or `[v65536]+`
    // update rules so N64 `(v1.1)` / `(v1.2)` ROM revisions stay `Base`.
    let switch_ctx = is_switch_context(&lower, &folder_low);
    if contains_word_boundary(&lower, "update")
        || contains_word_boundary(&lower, "upd")
        || (switch_ctx && (has_nonzero_switch_patch_tag(&lower) || has_update_semver_tag(&lower)))
    {
        return DriveEntryRole::Update;
    }

    DriveEntryRole::Base
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveGameEntry {
    pub file_id: String,
    pub filename: String,
    pub size_bytes: u64,
    pub game_id: String,
    pub folder_name: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub console: Option<String>,
    #[serde(default)]
    pub pkg_id: Option<String>,
    #[serde(default)]
    pub volumes: Vec<DriveVolumeFile>,
    #[serde(default)]
    pub encrypted: bool,
    #[serde(default)]
    pub role: DriveEntryRole,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveModEntry {
    pub file_id: String,
    pub filename: String,
    pub size_bytes: u64,
    pub game_id: String,
    pub mod_id: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveProfileEntry {
    pub file_id: String,
    pub filename: String,
    pub size_bytes: u64,
    pub game_id: String,
    pub target_os: gx_core::mandates::TargetOs,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DriveArchiveCatalog {
    pub root_folder_id: String,
    pub root_label: String,
    pub is_legacy_fallback: bool,
    pub scanned_at: Option<DateTime<Utc>>,
    pub index_file_id: Option<String>,
    #[serde(default)]
    pub ports_manifest_file_id: Option<String>,
    pub raw_packages: std::collections::HashMap<String, Vec<DriveVolumeFile>>,
    #[serde(default)]
    pub raw_port_files: Vec<DriveVolumeFile>,
    pub ports: Vec<DrivePortEntry>,
    pub games: Vec<DriveGameEntry>,
    pub mods: Vec<DriveModEntry>,
    pub profiles: Vec<DriveProfileEntry>,
}

fn parse_drive_size(item: &DriveFileItem) -> u64 {
    item.size
        .as_deref()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0)
}

fn is_folder(item: &DriveFileItem) -> bool {
    item.mime_type == DRIVE_FOLDER_MIME
}

fn is_ports_manifest_filename(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    low == "ports_manifest.7z"
        || low == "ports_manifest.json"
        || low == "ports_manifest.csv"
        || low == "ports_manifest.txt"
}

/// Parse legacy Drive port filename such as `port_mareshine-sms_android-arm64.7z`
/// or `port_quest-doom3_quest-arm64.7z` into `(port_id, TargetOs)`.
pub fn parse_legacy_port_filename(name: &str) -> Option<(String, gx_core::mandates::TargetOs)> {
    let lower = name.to_ascii_lowercase();
    if lower.contains("manifest") {
        return None;
    }
    let stem = lower
        .strip_prefix("port_")?
        .strip_suffix(".7z")
        .or_else(|| lower.strip_prefix("port_")?.strip_suffix(".apk"))
        .or_else(|| lower.strip_prefix("port_")?.strip_suffix(".zip"))?;
    let (pid, os_part) = stem.rsplit_once('_')?;
    let os = if os_part.starts_with("quest") {
        gx_core::mandates::TargetOs::Quest
    } else if os_part.starts_with("android") {
        gx_core::mandates::TargetOs::Android
    } else if os_part.starts_with("win") {
        gx_core::mandates::TargetOs::Windows
    } else if os_part.starts_with("linux") {
        gx_core::mandates::TargetOs::Linux
    } else {
        return None;
    };
    Some((pid.to_string(), os))
}

/// Resolve a Drive port slug (e.g. `tpvr-dusklight`, `botw-bettervr`, `opengoal-jak2`, `zelda3`,
/// `vr-wakerhd-quest`, `2ship2harkinian`, `phantom-hourglass-recomp`, `eow-recomp`, `las-recomp`)
/// to its canonical `game_id` so every port on Drive pairs automatically with its matching game!
pub fn resolve_drive_port_game_id(port_or_stem: &str) -> String {
    if let Some(reg) = gx_core::port_registry::find_by_port_id(port_or_stem) {
        return gx_core::port_registry::canonical_game_id(reg.game_id);
    }
    let low = port_or_stem.trim().to_ascii_lowercase();
    if low.contains("tpvr") || low.contains("dusklight") || low.contains("twilight") {
        return "zelda-tp".to_string();
    }
    if low == "vr-wakerhd-quest" {
        return "zelda-ww".to_string();
    }
    if low.contains("wwhd") || low.contains("waker-hd") || low.contains("wakerhd") {
        return "zelda-wwhd".to_string();
    }
    if low.contains("waker") {
        return "zelda-ww".to_string();
    }
    if low.contains("botw") || low.contains("bettervr") {
        if low.contains("switch") {
            return "zelda-botw-switch".to_string();
        }
        return "zelda-botw-wiiu".to_string();
    }
    if low.contains("totk") || low.contains("tears-of-the-kingdom") {
        return "zelda-totk".to_string();
    }
    if low.contains("eow") || low.contains("echoes-of-wisdom") {
        return "zelda-eow".to_string();
    }
    if low.contains("las-recomp") || low == "zelda-las" {
        return "zelda-las".to_string();
    }
    if low.contains("jak3") || low.contains("jak-3") {
        return "jak-3".to_string();
    }
    if low.contains("jak2") || low.contains("jak-2") || low.contains("jakii") {
        return "jak-2".to_string();
    }
    if low.contains("jak1") || low.contains("jak-1") || low.contains("opengoal") {
        return "jak-1".to_string();
    }
    if low.contains("zelda3") || low.contains("moonpearl") || low.contains("alttp") {
        return "zelda-alttp".to_string();
    }
    if low.contains("awakening-dx") || low.contains("ladx") {
        return "zelda-ladx".to_string();
    }
    if low.contains("awakening") {
        return "zelda-las".to_string();
    }
    if low.contains("phantom") || low.contains("hourglass") || low == "zelda-ph" {
        return "zelda-ph".to_string();
    }
    if low.contains("spirit-tracks") || low.contains("spirit_tracks") || low == "zelda-st" {
        return "zelda-st".to_string();
    }
    if low.contains("zelda64-recomp") || low.contains("zelda64recomp") {
        return "zelda-mm".to_string();
    }
    if low.contains("longshot") {
        return "longshot-oot-remake".to_string();
    }
    if let Some(matched) = crate::vault_index::match_game_id_from_text(&low) {
        return matched;
    }
    gx_core::port_registry::canonical_game_id(port_or_stem)
}

/// Parse legacy Drive mod filename such as `mod_sms-sunburn-v2.7z` or `mod_tp-dawnlight.7z`.
pub fn parse_legacy_mod_filename(name: &str) -> Option<(String, String, String)> {
    let lower = name.to_ascii_lowercase();
    if lower.contains("manifest") {
        return None;
    }
    let stem = lower
        .strip_prefix("mod_")?
        .strip_suffix(".7z")
        .or_else(|| lower.strip_prefix("mod_")?.strip_suffix(".zip"))?;
    let (prefix, rest) = stem.split_once('-')?;
    let game_id = match prefix {
        "sms" => "mario-sunshine",
        "tp" => "zelda-tp",
        "ww" => "zelda-ww",
        "wwhd" => "zelda-wwhd",
        "oot" => "zelda-oot",
        "mm" => "zelda-mm",
        "bk" => "banjo-kazooie",
        "bt" => "banjo-tooie",
        "sm64" => "mario-64",
        "mk64" => "mario-kart-64",
        "sf64" => "star-fox-64",
        "pm64" => "paper-mario",
        other => other,
    };
    let title = rest
        .split(['-', '_'])
        .filter(|s| !s.is_empty())
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), ch.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    Some((
        gx_core::port_registry::canonical_game_id(game_id),
        stem.to_string(),
        if title.is_empty() { stem.to_string() } else { title },
    ))
}

/// Parse legacy Drive profile filename such as `prof_zelda-mm_android.7z`.
pub fn parse_legacy_profile_filename(name: &str) -> Option<(String, gx_core::mandates::TargetOs)> {
    let lower = name.to_ascii_lowercase();
    if lower.contains("manifest") {
        return None;
    }
    let stem = lower
        .strip_prefix("prof_")?
        .strip_suffix(".7z")
        .or_else(|| lower.strip_prefix("prof_")?.strip_suffix(".zip"))?;
    let (gid, os_str) = stem.rsplit_once('_')?;
    let os = gx_core::mandates::TargetOs::from_str_loose(os_str)?;
    Some((gx_core::port_registry::canonical_game_id(gid), os))
}

/// Scan the connected Google Drive archive (`gx/archive/` OR legacy `Archive_01/` fallback)
/// for real downloadable games, ports, mods, and save profiles. NEVER scans `gx/development/`.
pub async fn scan_drive_archive_catalog(
    client: &Client,
    token: &str,
    root: &ResolvedDriveArchiveRoot,
) -> Result<DriveArchiveCatalog, GDriveError> {
    let mut catalog = DriveArchiveCatalog {
        root_folder_id: root.folder_id.clone(),
        root_label: root.path_label.clone(),
        is_legacy_fallback: root.is_legacy_fallback,
        scanned_at: Some(Utc::now()),
        ..Default::default()
    };

    let top = list_folder_all(client, token, &root.folder_id).await?;
    for entry in &top {
        if is_ignored_drive_path(&entry.name) {
            continue;
        }
        let lower_name = entry.name.to_ascii_lowercase();

        if is_folder(entry) {
            match lower_name.as_str() {
                "ports" => {
                    let children = list_folder_all(client, token, &entry.id).await.unwrap_or_default();
                    for ch in children {
                        if is_folder(&ch) {
                            // Canonical layout: ports/<os>/<game_or_port>/<file>
                            let Some(os) = gx_core::mandates::TargetOs::from_str_loose(&ch.name) else {
                                continue;
                            };
                            let os_items = list_folder_all(client, token, &ch.id).await.unwrap_or_default();
                            for item in os_items {
                                if is_folder(&item) {
                                    let sub_files = list_folder_all(client, token, &item.id).await.unwrap_or_default();
                                    let canon_gid = resolve_drive_port_game_id(&item.name);
                                    let port_id = gx_core::port_registry::find_by_port_id(&item.name)
                                        .map(|p| p.port_id.to_string())
                                        .or_else(|| {
                                            gx_core::port_registry::find_all_for_game(&canon_gid)
                                                .into_iter()
                                                .find(|p| p.supports_os(os))
                                                .map(|p| p.port_id.to_string())
                                        })
                                        .unwrap_or_else(|| item.name.clone());
                                    for sf in sub_files {
                                        if !is_folder(&sf) {
                                            let sz = parse_drive_size(&sf);
                                            catalog.raw_port_files.push(DriveVolumeFile {
                                                file_id: sf.id.clone(),
                                                filename: sf.name.clone(),
                                                size_bytes: sz,
                                                volume_index: 1,
                                            });
                                            catalog.ports.push(DrivePortEntry {
                                                file_id: sf.id.clone(),
                                                filename: sf.name.clone(),
                                                size_bytes: sz,
                                                port_id: port_id.clone(),
                                                game_id: canon_gid.clone(),
                                                target_os: os,
                                                display_name: None,
                                                vr_mode: None,
                                                android_package: None,
                                                github_repo: None,
                                            });
                                        }
                                    }
                                } else {
                                    if is_ports_manifest_filename(&item.name) {
                                        catalog.ports_manifest_file_id = Some(item.id.clone());
                                        continue;
                                    }
                                    let sz = parse_drive_size(&item);
                                    catalog.raw_port_files.push(DriveVolumeFile {
                                        file_id: item.id.clone(),
                                        filename: item.name.clone(),
                                        size_bytes: sz,
                                        volume_index: 1,
                                    });
                                    let stem = Path::new(&item.name)
                                        .file_stem()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or(&item.name);
                                    let (pid, gid) = if let Some((p, _)) = parse_legacy_port_filename(&item.name) {
                                        let g = resolve_drive_port_game_id(&p);
                                        (p, g)
                                    } else {
                                        let g = resolve_drive_port_game_id(stem);
                                        (stem.to_string(), g)
                                    };
                                    catalog.ports.push(DrivePortEntry {
                                        file_id: item.id.clone(),
                                        filename: item.name.clone(),
                                        size_bytes: sz,
                                        port_id: pid,
                                        game_id: gid,
                                        target_os: os,
                                        display_name: None,
                                        vr_mode: None,
                                        android_package: None,
                                        github_repo: None,
                                    });
                                }
                            }
                        } else if is_ports_manifest_filename(&ch.name) {
                            catalog.ports_manifest_file_id = Some(ch.id.clone());
                        } else {
                            let sz = parse_drive_size(&ch);
                            catalog.raw_port_files.push(DriveVolumeFile {
                                file_id: ch.id.clone(),
                                filename: ch.name.clone(),
                                size_bytes: sz,
                                volume_index: 1,
                            });
                            if let Some((pid, os)) = parse_legacy_port_filename(&ch.name) {
                                let gid = resolve_drive_port_game_id(&pid);
                                catalog.ports.push(DrivePortEntry {
                                    file_id: ch.id.clone(),
                                    filename: ch.name.clone(),
                                    size_bytes: sz,
                                    port_id: pid,
                                    game_id: gid,
                                    target_os: os,
                                    display_name: None,
                                    vr_mode: None,
                                    android_package: None,
                                    github_repo: None,
                                });
                            }
                        }
                    }
                }
                "games" => {
                    let children = list_folder_all(client, token, &entry.id).await.unwrap_or_default();
                    for ch in children {
                        if is_folder(&ch) {
                            let bucket_console = console_bucket_label(&ch.name);
                            let sub_files = list_folder_all(client, token, &ch.id).await.unwrap_or_default();
                            for sf in sub_files {
                                if !is_folder(&sf) {
                                    let sz = parse_drive_size(&sf);
                                    let role = classify_drive_entry_role(&sf.name, &ch.name);
                                    // Avoid collapsing loose ROM/NSP/XCI/NSZ files inside `games/switch/`
                                    // into a single entry titled `"switch"`.
                                    let (entry_gid, entry_title, entry_console) = if let Some(con) = bucket_console {
                                        let stem = Path::new(&sf.name)
                                            .file_stem()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or(&sf.name);
                                        let gid = gx_core::port_registry::canonical_game_id(stem);
                                        let cleaned = crate::vault_index::clean_display_title(stem);
                                        (
                                            gid,
                                            if cleaned.is_empty() { None } else { Some(cleaned) },
                                            Some(con.to_string()),
                                        )
                                    } else {
                                        (gx_core::port_registry::canonical_game_id(&ch.name), None, None)
                                    };
                                    catalog.games.push(DriveGameEntry {
                                        file_id: sf.id.clone(),
                                        filename: sf.name.clone(),
                                        size_bytes: sz,
                                        game_id: entry_gid,
                                        folder_name: ch.name.clone(),
                                        title: entry_title,
                                        console: entry_console,
                                        pkg_id: None,
                                        volumes: vec![DriveVolumeFile {
                                            file_id: sf.id.clone(),
                                            filename: sf.name.clone(),
                                            size_bytes: sz,
                                            volume_index: 1,
                                        }],
                                        encrypted: sf.name.to_ascii_lowercase().ends_with(".7z"),
                                        role,
                                    });
                                }
                            }
                        } else {
                            let stem = Path::new(&ch.name)
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or(&ch.name);
                            let canon_gid = gx_core::port_registry::canonical_game_id(stem);
                            let sz = parse_drive_size(&ch);
                            let role = classify_drive_entry_role(&ch.name, "games");
                            catalog.games.push(DriveGameEntry {
                                file_id: ch.id.clone(),
                                filename: ch.name.clone(),
                                size_bytes: sz,
                                game_id: canon_gid,
                                folder_name: "games".to_string(),
                                title: None,
                                console: None,
                                pkg_id: None,
                                volumes: vec![DriveVolumeFile {
                                    file_id: ch.id.clone(),
                                    filename: ch.name.clone(),
                                    size_bytes: sz,
                                    volume_index: 1,
                                }],
                                encrypted: ch.name.to_ascii_lowercase().ends_with(".7z"),
                                role,
                            });
                        }
                    }
                }
                "mods" => {
                    let children = list_folder_all(client, token, &entry.id).await.unwrap_or_default();
                    for ch in children {
                        if is_folder(&ch) {
                            let sub = list_folder_all(client, token, &ch.id).await.unwrap_or_default();
                            let canon_gid = gx_core::port_registry::canonical_game_id(&ch.name);
                            for sf in sub {
                                if !is_folder(&sf) {
                                    let mod_id = Path::new(&sf.name)
                                        .file_stem()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or(&sf.name)
                                        .to_string();
                                    catalog.mods.push(DriveModEntry {
                                        file_id: sf.id.clone(),
                                        filename: sf.name.clone(),
                                        size_bytes: parse_drive_size(&sf),
                                        game_id: canon_gid.clone(),
                                        mod_id: mod_id.clone(),
                                        title: sf.name.clone(),
                                    });
                                }
                            }
                        } else if let Some((gid, mod_id, title)) = parse_legacy_mod_filename(&ch.name) {
                            catalog.mods.push(DriveModEntry {
                                file_id: ch.id.clone(),
                                filename: ch.name.clone(),
                                size_bytes: parse_drive_size(&ch),
                                game_id: gid,
                                mod_id,
                                title,
                            });
                        }
                    }
                }
                "profiles" | "saves" => {
                    let children = list_folder_all(client, token, &entry.id).await.unwrap_or_default();
                    for ch in children {
                        if is_folder(&ch) {
                            // Canonical `saves/<os>/<game_id>/...`
                            if let Some(os) = gx_core::mandates::TargetOs::from_str_loose(&ch.name) {
                                let gfolders = list_folder_all(client, token, &ch.id).await.unwrap_or_default();
                                for gf in gfolders {
                                    if is_folder(&gf) {
                                        let canon_gid = gx_core::port_registry::canonical_game_id(&gf.name);
                                        let files = list_folder_all(client, token, &gf.id).await.unwrap_or_default();
                                        for sf in files {
                                            if !is_folder(&sf) {
                                                catalog.profiles.push(DriveProfileEntry {
                                                    file_id: sf.id.clone(),
                                                    filename: sf.name.clone(),
                                                    size_bytes: parse_drive_size(&sf),
                                                    game_id: canon_gid.clone(),
                                                    target_os: os,
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                        } else if let Some((gid, os)) = parse_legacy_profile_filename(&ch.name) {
                            catalog.profiles.push(DriveProfileEntry {
                                file_id: ch.id.clone(),
                                filename: ch.name.clone(),
                                size_bytes: parse_drive_size(&ch),
                                game_id: gid,
                                target_os: os,
                            });
                        }
                    }
                }
                _ => {}
            }
        } else {
            if lower_name == "index.7z" {
                catalog.index_file_id = Some(entry.id.clone());
                continue;
            }
            if is_ports_manifest_filename(&entry.name) {
                catalog.ports_manifest_file_id = Some(entry.id.clone());
                continue;
            }

            // Capture split & single-volume `pkg_XXX.7z` / `pkg_XXX.7z.001+` archives
            if let Some((pkg_key, vol_idx)) = crate::vault_index::parse_pkg_volume_filename(&entry.name) {
                catalog.raw_packages.entry(pkg_key).or_default().push(DriveVolumeFile {
                    file_id: entry.id.clone(),
                    filename: entry.name.clone(),
                    size_bytes: parse_drive_size(entry),
                    volume_index: vol_idx,
                });
                continue;
            }

            // Loose game files directly in archive root (e.g. `.rvz`, `.iso`, `.z64`)
            let ext = Path::new(&lower_name)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("");
            if matches!(ext, "rvz" | "iso" | "z64" | "n64" | "v64" | "gcm" | "wbfs" | "nsp" | "xci" | "nsz") {
                let stem = Path::new(&entry.name)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&entry.name);
                let canon_gid = gx_core::port_registry::canonical_game_id(stem);
                let sz = parse_drive_size(entry);
                let role = classify_drive_entry_role(&entry.name, &root.path_label);
                catalog.games.push(DriveGameEntry {
                    file_id: entry.id.clone(),
                    filename: entry.name.clone(),
                    size_bytes: sz,
                    game_id: canon_gid,
                    folder_name: root.path_label.clone(),
                    title: None,
                    console: None,
                    pkg_id: None,
                    volumes: vec![DriveVolumeFile {
                        file_id: entry.id.clone(),
                        filename: entry.name.clone(),
                        size_bytes: sz,
                        volume_index: 1,
                    }],
                    encrypted: false,
                    role,
                });
            }
        }
    }

    // Sort multi-volume split packages strictly in ascending `.001`, `.002`, ... order
    for vols in catalog.raw_packages.values_mut() {
        vols.sort_by_key(|v| (v.volume_index, v.filename.clone()));
    }

    // Deduplicate repeated APK / port entries by canonical key (port_id, target_os, filename, size_bytes)
    let mut seen_ports = std::collections::HashSet::new();
    catalog.ports.retain(|p| {
        let key = (
            p.port_id.to_ascii_lowercase(),
            p.target_os,
            p.filename.to_ascii_lowercase(),
            p.size_bytes,
        );
        seen_ports.insert(key)
    });

    Ok(catalog)
}

/// Upload an unencrypted save/asset folder (`saves/<gid>/<os>/`) as a compact `.tar.zst` bundle
/// to canonical `gx/archive/saves/<os>/<gid>/profile_latest.tar.zst` (NEVER mutates `Archive_01/`).
pub async fn upload_save_bundle_to_canonical_drive(
    client: &Client,
    data_dir: &Path,
    game_id: &str,
    os: gx_core::mandates::TargetOs,
    local_slot_dir: &Path,
) -> Result<bool, GDriveError> {
    let oauth = load_oauth_state(data_dir);
    let token = ensure_access_token(client, data_dir).await?;
    let Some(root) = resolve_canonical_archive_root(client, &token, oauth.root_folder_id.as_deref()).await? else {
        return Ok(false);
    };
    if root.is_legacy_fallback {
        return Ok(false);
    }

    let os_folder = match os {
        gx_core::mandates::TargetOs::Quest => "quest-vr",
        other => other.as_str(),
    };
    let saves_id = ensure_child_folder(client, &token, &root.folder_id, "saves").await?;
    let os_id = ensure_child_folder(client, &token, &saves_id, os_folder).await?;
    let game_dir_id = ensure_child_folder(client, &token, &os_id, game_id).await?;

    // Pack local unencrypted save slot into an in-memory tar.zst buffer (typically < 50 MB)
    let mut tar_buf = Vec::new();
    {
        let mut builder = tar::Builder::new(&mut tar_buf);
        for entry in walkdir::WalkDir::new(local_slot_dir).into_iter().filter_map(|e| e.ok()) {
            if !entry.file_type().is_file() {
                continue;
            }
            if let Ok(rel) = entry.path().strip_prefix(local_slot_dir) {
                let _ = builder.append_path_with_name(entry.path(), rel);
            }
        }
        let _ = builder.finish();
    }
    let compressed = zstd::stream::encode_all(std::io::Cursor::new(&tar_buf), 3)
        .map_err(|e| GDriveError::Io(std::io::Error::new(std::io::ErrorKind::Other, e)))?;

    let filename = format!("prof_{game_id}_{os_folder}.tar.zst");
    let existing = find_file_in_folder(client, &token, &game_dir_id, &filename).await?;
    upload_or_update_bytes(
        client,
        &token,
        &game_dir_id,
        existing.as_ref().map(|f| f.id.as_str()),
        &filename,
        compressed,
    )
    .await?;
    Ok(true)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedRcloneConfig {
    pub path: String,
    pub remotes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ParsedRcloneRemote {
    pub remote_name: String,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub root_folder_id: Option<String>,
    pub scope: Option<String>,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
}

/// Parse an `rclone.conf` file (INI sections with `type = drive`), a partial `key = value`
/// snippet, OR a bare rclone OAuth JSON token (`{"access_token":...,"refresh_token":...}`).
pub fn parse_rclone_conf(
    raw: &str,
    preferred_remote: Option<&str>,
) -> Result<ParsedRcloneRemote, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Empty rclone config or token".into());
    }

    // 1. Direct JSON token paste (`{"access_token":"...","refresh_token":"..."}`)
    if trimmed.starts_with('{') {
        let tok: serde_json::Value = serde_json::from_str(trimmed)
            .map_err(|e| format!("Invalid JSON token: {e}"))?;
        let access = tok["access_token"].as_str().map(String::from);
        let refresh = tok["refresh_token"].as_str().map(String::from);
        let expires_at = tok["expiry"]
            .as_str()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.with_timezone(&Utc));
        if access.is_none() && refresh.is_none() {
            return Err("JSON object does not contain access_token or refresh_token".into());
        }
        return Ok(ParsedRcloneRemote {
            remote_name: preferred_remote.unwrap_or("gdrive").to_string(),
            client_id: tok["client_id"].as_str().map(String::from),
            client_secret: tok["client_secret"].as_str().map(String::from),
            root_folder_id: tok["root_folder_id"].as_str().map(String::from),
            scope: Some(GDRIVE_FULL_RW_SCOPE.to_string()),
            access_token: access,
            refresh_token: refresh,
            expires_at,
        });
    }

    // 2. Standard INI `rclone.conf` (or headerless `key = value` snippet)
    let mut sections: Vec<(String, std::collections::BTreeMap<String, String>)> = Vec::new();
    let mut current_name = preferred_remote.unwrap_or("gdrive").to_string();
    let mut current_map: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    let mut saw_header = false;

    for line in trimmed.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') || l.starts_with(';') {
            continue;
        }
        if l.starts_with('[') && l.ends_with(']') && l.len() > 2 {
            if saw_header || !current_map.is_empty() {
                sections.push((current_name, std::mem::take(&mut current_map)));
            }
            current_name = l[1..l.len() - 1].trim().to_string();
            saw_header = true;
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if !key.is_empty() && !val.is_empty() {
                current_map.insert(key, val);
            }
        }
    }
    if saw_header || !current_map.is_empty() {
        sections.push((current_name, current_map));
    }

    if sections.is_empty() {
        return Err("No valid rclone.conf entries found".into());
    }

    // Select preferred remote, else first `type = drive` remote (preferring `gdrive`), else first with token/client_id
    let chosen = if let Some(pref) = preferred_remote.map(str::trim).filter(|s| !s.is_empty()) {
        sections
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(pref))
            .ok_or_else(|| format!("Remote '[{pref}]' not found in rclone.conf"))?
    } else {
        sections
            .iter()
            .find(|(n, m)| {
                n.eq_ignore_ascii_case("gdrive")
                    && m.get("type").map(|t| t.eq_ignore_ascii_case("drive")).unwrap_or(true)
            })
            .or_else(|| {
                sections.iter().find(|(_, m)| {
                    m.get("type").map(|t| t.eq_ignore_ascii_case("drive")).unwrap_or(false)
                })
            })
            .or_else(|| {
                sections
                    .iter()
                    .find(|(_, m)| m.contains_key("token") || m.contains_key("client_id"))
            })
            .ok_or_else(|| "No Google Drive remote (`type = drive`) found in rclone.conf".to_string())?
    };

    let (remote_name, map) = chosen;
    let mut access_token = map.get("access_token").cloned();
    let mut refresh_token = map.get("refresh_token").cloned();
    let mut expires_at = None;

    if let Some(tok_str) = map.get("token") {
        let tok: serde_json::Value = serde_json::from_str(tok_str)
            .map_err(|e| format!("Invalid rclone `token = ...` JSON in [{remote_name}]: {e}"))?;
        if let Some(at) = tok["access_token"].as_str() {
            access_token = Some(at.to_string());
        }
        if let Some(rt) = tok["refresh_token"].as_str() {
            refresh_token = Some(rt.to_string());
        }
        if let Some(exp) = tok["expiry"].as_str() {
            expires_at = DateTime::parse_from_rfc3339(exp)
                .ok()
                .map(|dt| dt.with_timezone(&Utc));
        }
    }

    let client_id = map.get("client_id").cloned();
    let client_secret = map.get("client_secret").cloned();
    let root_folder_id = map.get("root_folder_id").cloned();
    let raw_scope = map.get("scope").map(|s| s.to_ascii_lowercase());
    let scope = match raw_scope.as_deref() {
        Some("drive.readonly") => Some("https://www.googleapis.com/auth/drive.readonly".to_string()),
        Some("drive.file") => Some("https://www.googleapis.com/auth/drive.file".to_string()),
        Some("drive") | None => Some(GDRIVE_FULL_RW_SCOPE.to_string()),
        Some(other) if other.starts_with("http") => Some(other.to_string()),
        Some(_) => Some(GDRIVE_FULL_RW_SCOPE.to_string()),
    };

    if client_id.is_none() && access_token.is_none() && refresh_token.is_none() {
        return Err(format!(
            "Remote '[{remote_name}]' has neither client_id nor OAuth token"
        ));
    }

    Ok(ParsedRcloneRemote {
        remote_name: remote_name.clone(),
        client_id,
        client_secret,
        root_folder_id,
        scope,
        access_token,
        refresh_token,
        expires_at,
    })
}

/// Scan standard Android & Desktop paths (read-only) for an existing `rclone.conf` containing Drive remotes.
pub fn detect_rclone_conf_candidates(
    vault_root: &Path,
    storage_root_override: Option<&Path>,
) -> Vec<DetectedRcloneConfig> {
    let mut paths: Vec<PathBuf> = Vec::new();
    let storage = storage_root_override
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(gx_core::port_registry::DEFAULT_ANDROID_STORAGE_ROOT));

    paths.push(vault_root.join("rclone.conf"));
    paths.push(storage.join("rclone.conf"));
    paths.push(storage.join("Download").join("rclone.conf"));
    paths.push(storage.join("Documents").join("rclone.conf"));
    paths.push(storage.join("GxMesh").join("rclone.conf"));

    if let Ok(home) = std::env::var("HOME") {
        paths.push(PathBuf::from(&home).join(".config").join("rclone").join("rclone.conf"));
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        paths.push(PathBuf::from(&appdata).join("rclone").join("rclone.conf"));
    }

    let mut seen = std::collections::HashSet::new();
    let mut found = Vec::new();
    for p in paths {
        if !p.is_file() || !seen.insert(p.clone()) {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&p) else {
            continue;
        };
        let mut drive_remotes = Vec::new();
        let mut cur: Option<String> = None;
        let mut is_drive = false;
        for line in raw.lines() {
            let l = line.trim();
            if l.starts_with('[') && l.ends_with(']') && l.len() > 2 {
                if let Some(name) = cur.take() {
                    if is_drive {
                        drive_remotes.push(name);
                    }
                }
                cur = Some(l[1..l.len() - 1].trim().to_string());
                is_drive = false;
            } else if let Some((k, v)) = l.split_once('=') {
                if k.trim().eq_ignore_ascii_case("type") && v.trim().eq_ignore_ascii_case("drive") {
                    is_drive = true;
                }
            }
        }
        if let Some(name) = cur {
            if is_drive {
                drive_remotes.push(name);
            }
        }
        if !drive_remotes.is_empty() {
            found.push(DetectedRcloneConfig {
                path: p.to_string_lossy().to_string(),
                remotes: drive_remotes,
            });
        }
    }
    found
}

fn oauth_path(data_dir: &Path) -> PathBuf {
    data_dir.join("gdrive_oauth.json")
}

fn pct_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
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
    fn oauth_url_requests_full_read_write_drive_scope_and_loopback() {
        let state = GDriveOAuthState {
            client_id: "test-client-id.apps.googleusercontent.com".into(),
            ..Default::default()
        };
        let url = build_oauth_start_url(&state, 8780).unwrap();
        assert!(url.contains("127.0.0.1%3A8780%2Fapi%2Fgdrive%2Foauth%2Fcallback"));
        assert!(url.contains("https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fdrive"));
        assert!(!url.contains("drive.readonly"));
        let st = status_for(&state);
        assert!(st.has_write_scope);
        assert!(st.direct_on_device);
        assert_eq!(st.canonical_root_path, "gx/archive");
        assert_eq!(st.ignored_dev_path, "gx/development");
    }

    #[test]
    fn canonical_drive_guard_ignores_development_folder() {
        assert!(is_ignored_drive_path("gx/development"));
        assert!(is_ignored_drive_path("gx/development/builds/GxMesh.apk"));
        assert!(is_ignored_drive_path("gdrive:gx/development/docs"));
        assert!(is_ignored_drive_path("development"));
        assert!(!is_ignored_drive_path("gx/archive"));
        assert!(!is_ignored_drive_path("gx/archive/ports/quest-vr"));
        assert!(!is_ignored_drive_path("Archive_01/games"));
    }

    #[test]
    fn parses_rclone_conf_and_legacy_archive_filenames() {
        let sample_conf = r#"
[gdrive]
type = drive
client_id = sample-id.apps.googleusercontent.com
client_secret = sample-secret-value
scope = drive
token = {"access_token":"sample_at","token_type":"Bearer","refresh_token":"sample_rt","expiry":"2026-12-22T00:00:00Z"}
root_folder_id = 1abcFolderId
"#;
        let parsed = parse_rclone_conf(sample_conf, None).unwrap();
        assert_eq!(parsed.remote_name, "gdrive");
        assert_eq!(parsed.client_id.as_deref(), Some("sample-id.apps.googleusercontent.com"));
        assert_eq!(parsed.access_token.as_deref(), Some("sample_at"));
        assert_eq!(parsed.refresh_token.as_deref(), Some("sample_rt"));
        assert_eq!(parsed.root_folder_id.as_deref(), Some("1abcFolderId"));

        assert_eq!(
            parse_legacy_port_filename("port_mareshine-sms_android-arm64.7z"),
            Some(("mareshine-sms".to_string(), gx_core::mandates::TargetOs::Android))
        );
        assert_eq!(
            parse_legacy_port_filename("port_quest-doom3_quest-arm64.7z"),
            Some(("quest-doom3".to_string(), gx_core::mandates::TargetOs::Quest))
        );
        assert_eq!(
            parse_legacy_mod_filename("mod_sms-sunburn-v2.7z"),
            Some(("mario-sunshine".to_string(), "sms-sunburn-v2".to_string(), "Sunburn V2".to_string()))
        );
        assert_eq!(
            parse_legacy_profile_filename("prof_zelda-mm_android.7z"),
            Some(("zelda-mm".to_string(), gx_core::mandates::TargetOs::Android))
        );
    }

    #[test]
    fn classifies_base_update_dlc_mod_roles_and_console_buckets() {
        assert_eq!(
            classify_drive_entry_role("Pokemon Legends Z-A [0100F43008C44000][v0].xci", "switch"),
            DriveEntryRole::Base
        );
        assert_eq!(
            classify_drive_entry_role("Base Switch Game [0100F43008C44000][v1.0].nsp", "switch"),
            DriveEntryRole::Base
        );
        assert_eq!(
            classify_drive_entry_role("Base Switch Game v1.0.0 [v0].xci", "switch"),
            DriveEntryRole::Base
        );
        assert_eq!(
            classify_drive_entry_role("ModNation Racers.iso", "games"),
            DriveEntryRole::Base
        );
        assert_eq!(
            classify_drive_entry_role("Modern Warfare.iso", "games"),
            DriveEntryRole::Base
        );
        assert_eq!(
            classify_drive_entry_role("Legend of Zelda, The - Ocarina of Time (USA) (v1.1).z64", "n64"),
            DriveEntryRole::Base
        );
        assert_eq!(
            classify_drive_entry_role("Super Mario 64 (USA) (v1.2).n64", "n64"),
            DriveEntryRole::Base
        );
        assert_eq!(
            classify_drive_entry_role("Mario Kart Double Dash [GM4E01].rvz", "gamecube"),
            DriveEntryRole::Base
        );
        assert_eq!(
            classify_drive_entry_role("Super Mario Galaxy [RMGE01].rvz", "wii"),
            DriveEntryRole::Base
        );
        assert_eq!(
            classify_drive_entry_role("Some N64 Dump [A1B2C3D4].z64", "n64"),
            DriveEntryRole::Base
        );
        assert_eq!(
            classify_drive_entry_role("Zelda TOTK [01007EF00011E800][v786432].nsp", "switch"),
            DriveEntryRole::Update
        );
        assert_eq!(
            classify_drive_entry_role("Some Game [01007EF00011E000][v1.2].nsp", "switch"),
            DriveEntryRole::Update
        );
        assert_eq!(
            classify_drive_entry_role("Zelda TOTK [01007EF00011F001][v196608].nsp", "switch"),
            DriveEntryRole::Dlc
        );
        assert_eq!(
            classify_drive_entry_role("Mareshine Tropical Freeze v1.3 patch", "games"),
            DriveEntryRole::Mod
        );
        assert_eq!(
            classify_drive_entry_role("Mareshine-patch.zip", "games"),
            DriveEntryRole::Mod
        );
        assert_eq!(console_bucket_label("switch"), Some("Switch"));
        assert_eq!(console_bucket_label("GameCube"), Some("GameCube"));
        assert_eq!(console_bucket_label("zelda-ww"), None);
    }
}
