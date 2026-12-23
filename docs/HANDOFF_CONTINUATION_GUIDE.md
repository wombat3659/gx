# `gx` v0.9.5 — Self-Contained Build & Continuation Handoff Guide

This document contains everything required to resume, verify, and finish building **`gx v0.9.5`** on any Linux/Codespaces/GitHub Actions/Termux/Desktop host **with zero reliance on Shadow PC**.

---

## 1. Environment & Verified Toolchain

| Tool / Crate | Verified Version & Exact Configuration |
|--------------|----------------------------------------|
| Rust / Cargo | Rust 1.85+ (verified on `rustc 1.100.0`, targets: `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-gnu`, `aarch64-linux-android`) |
| `nod` | `2.0.0-alpha.9` (`default-features = false`, features: `compress-zstd-static`, `compress-bzip2-static`, `compress-lzma-static`, `compress-zlib-static`, `threading`) |
| `rusqlite` | `0.44.0` (`default-features = false`, features: `bundled`) |
| `sevenz-rust2` | `0.29.0` (`default-features = false`, features: `aes256`, `bzip2`, `compress`, `util`) |
| `tar` / `zstd` | `tar 0.4` + `zstd 0.14` (`default-features = false`, reuses static `zstd-sys` from `nod`) |
| `axum` / `reqwest` | `axum 0.8` (`ws`, `json`) + `reqwest 0.13` (`rustls-no-provider`, `json`, `form`, `stream`, `http2`) + `rustls 0.23` (`ring`) + `webpki-roots 1.0` |
| `windows-sys` | `0.52` (`features = ["Win32_Foundation", "Win32_Storage_FileSystem"]` — `Win32_Foundation` is mandatory for `GetDiskFreeSpaceExW`) |
| Windows cross-build | `cargo-zigbuild` + `zig` (`pip3 install ziglang`) |
| Android ARM64 build | `cargo-ndk` + Android NDK 28 (`sdkmanager "ndk;28.2.13676358"`), `LIBZ_SYS_STATIC=1` |
| Android APK signing | Android SDK 35 (`aapt2`, `javac --release 11`, `d8`, `zipalign`, `apksigner`) via `scripts/build_android_apks.sh` (auto-falls back to debug keystore if `GX_RELEASE_KEYSTORE` is unset) |

### One-Command Full Build & Test
```bash
cargo test --workspace
python3 -m unittest discover -s tests -v
python3 scripts/audit_secrets.py .
bash scripts/build_matrix.sh
```

---

## 2. User Priorities & Non-Negotiable Guardrails (`v0.9.5`)

1. **Zero Reliance on Shadow PC (100% Standalone On-Device):**
   - Default vault source is **Local Vault + Direct Google Drive** (never hardcoded `shadow`, `10.77.0.1`, or `D:\...`).
   - Direct on-device Google Drive loopback OAuth (`127.0.0.1`) MUST request full Drive read/write scope (`https://www.googleapis.com/auth/drive`), NOT read-only scope.
   - Port update checks (`/api/ports/check`, `/api/ports/update`) run **directly on-device against GitHub Releases (ETag-cached)** with zero `/gx/2` Shadow RPC dependency.
   - Box art cached locally under `.gx/artwork/` with legal Wikimedia/SVG fallback offline.
   - Desktop/PC peers are strictly optional generic P2P nodes.
2. **Proper On-Device Save & `.o2r` / `.otr` / Asset Backup & Restore:**
   - Maintain a **Verified Per-Port Android/Quest/Desktop Data-Folder Registry** + **user-overridable custom folder path** stored in `.gx/gx.db` (`port_folder_overrides` table):
     - `2ship2harkinian` → `/storage/emulated/0/2S2H/` (plus legacy fallback `/storage/emulated/0/2Ship2Harkinian/`, `/storage/emulated/0/2Ship/`)
     - `ship-of-harkinian` → `/storage/emulated/0/SOH/` (plus legacy fallback `/storage/emulated/0/ShipOfHarkinian/`, `/storage/emulated/0/SoH/`)
     - `ghostship` → `/storage/emulated/0/Ghostship/`
     - `spaghettikart` → `/storage/emulated/0/SpaghettiKart/`
     - `starship` → `/storage/emulated/0/Starship/`
     - `mareshine-sms` / `mareshine-quest` → `/storage/emulated/0/Mareshine/`
     - `oot-vr-quest` → `/storage/emulated/0/ShipwrightVR/` & `/storage/emulated/0/SOH/`
     - `mm-vr-quest` → `/storage/emulated/0/MMVR/` & `/storage/emulated/0/2S2H/`
     - `tpvr-quest` / `tpvr-dusklight` → `/storage/emulated/0/TPVR/`
     - `vr-wakerhd-quest` → `/storage/emulated/0/VR-WakerHD/`
     - `sm64coopdx` / `sm64-vr-quest` / `mario64mr-quest` → `/storage/emulated/0/sm64coopdx/`, `/storage/emulated/0/SM64VR/`
     - `simpsons-hit-run-vr` → `/storage/emulated/0/SimpsonsHitRunVR/`
     - `paperboat-pm64` → `/storage/emulated/0/PaperBoat/`
     - `banjo-recomp` / `tooie-recompiled` → `/storage/emulated/0/BanjoRecomp/`, `/storage/emulated/0/TooieRecomp/`
     - Team Beef Quest VR ports: `/storage/emulated/0/JKXR/`, `/storage/emulated/0/RTCWQuest/`, `/storage/emulated/0/Doom3Quest/`, `/storage/emulated/0/QuakeQuest/`, `/storage/emulated/0/Quake2Quest/`, `/storage/emulated/0/Quake3Quest/`, `/storage/emulated/0/xash/`, `/storage/emulated/0/PreyVR/`, `/storage/emulated/0/QuestZDoom/`
     - Plus `Android/data/<package_name>/files/` fallback for any Android port.
   - Store new backups **unencrypted** in `saves/<game_id>/` (and `.tar.zst` rolling snapshots in `saves/<game_id>/.snapshots/`, keeping last 5), while keeping backward-compatible read support for legacy `Archive_01/profiles/prof_<game_id>_<os>.7z`.
   - Use 3-way BLAKE3 content-hash save sync (NEVER mtime-only) with explicit `SaveConflict` (`Keep Local` / `Keep Remote` / `Keep Both`).
   - Show inline scan diagnostics (scanned paths, `.o2r`/`.otr`/save counts) right inside the Saves card.
   - Use the exact same registry for `Activate (.o2r + Saves)` and `Delete All Traces` (backed by `.gx/gx.db` `install_receipts` + optional pre-delete save backup + Android `ACTION_DELETE` uninstall prompt + post-setup installer APK cleanup).
3. **Tiered Encryption Policy:**
   - **Encrypted ONLY:** `games/<game_id>/` and `system/` (hidden from Games list).
   - **Unencrypted (plain):** `ports/<os>/<game_id>/`, `mods/<game_id>/`, `saves/<game_id>/`, `.gx/`.
4. **Zero Hardcoded Secrets / Zero Mandatory AI / Zero Silent Data Loss:**
   - `AiMode::Disabled` default; `scripts/audit_secrets.py` must always report `0 hits`.
   - Dedup always routes to `.gx_quarantine/` (no hard delete without explicit `--confirm`).

---

## 3. Section-by-Section Roadmap & Continuation Map

- **Section 1 (DONE — `v0.9.5-section-1`):**
  - `crates/gx-core/src/{lib.rs, mandates.rs, api_contracts.rs, queue.rs, rvz_convert.rs}`
  - `android/app/src/{main,phone,quest}/...` (zero-bloat SDK 35 wrapper, `versionCode 17`, `gxmesh:anchor_wakelock`, `FOREGROUND_SERVICE_TYPE_DATA_SYNC`, `PackageManager` JS bridge)
  - `scripts/{build_matrix.sh, build_android_apks.sh, pass_a_preflight.sh, audit_secrets.py}`
- **Section 2 (DONE — `v0.9.5-section-2`):**
  - `crates/gx-core/src/vault_db.rs` (DeviceConfig split, `.gx/vault.json` + `.gx/gx.db` relative-only paths, `VACUUM INTO` + `PRAGMA integrity_check`, `PreferredDiscFormat`, `install_receipts`, `port_folder_overrides`)
  - `crates/gx-core/src/vault_layout.rs` (canonical scaffold, Tiered Encryption, Copy-Into-New-Subsystem formatter, single-game passthrough, clumped multi-game unbundle & re-encrypt, indivisible port bundles, `recursive_dir_size`)
  - `crates/gx-core/src/dedup.rs` (3-point 64 KiB partial hash + streaming BLAKE3 cache, `ports/` & `<1 MiB` exclusion, Exact Duplicate vs Format Variant, `.gx/dedup_ignore.json`, ingest guard, `.gx_quarantine/` restore/purge)
  - `crates/gx-core/src/ai_bridge.rs` (strictly optional OpenAI-compatible + `agy` preset + `<gx_tool>` parser)
- **Section 3 (DONE — `v0.9.5-section-3`):**
  - `crates/gx-core/src/port_registry.rs`: Verified per-port Android/Quest/Desktop folder & package registry (27 entries incl. `/2S2H/`, `/SOH/`, `Mareshine`, `Ghostship`, 6 Quest VR alt ports + 9 Team Beef Quest VR ports) + custom `.gx/gx.db` overrides + inline folder scanner (`.o2r`, `.otr`, saves, configs, reclaimable raw ROM copies).
  - `crates/gx-core/src/save_sync.rs`: Deterministic BLAKE3 bundle hashing (never mtime-only), rolling last 5 `.tar.zst` snapshots in `saves/<game_id>/.snapshots/`, 3-way sync (`UpToDate` / `PullRemote` / `PushLocal` / `SaveConflict`), `.conflicts/` staging, legacy `prof_*.7z` importer, on-device `backup_port_saves_and_assets_on_device` + `activate_profile_to_device`, `delete_all_traces`, and 1-tap `cleanup_post_setup_redundancies`.
  - `crates/gx-core/src/vault_verify.rs`: Lane B `gx vault verify [--game <id>] [--deep]` streaming BLAKE3 + in-memory `nod` disc validation (zero temp `.iso` on disk), incoming `.part` BLAKE3 guard, persists `Ok`/`Corrupted`/`Missing`/`BaselineRecorded` without deleting corrupted files.
- **Section 4 (DONE — `v0.9.5-section-4`):**
  - `crates/gx-gateway/`: Standalone Shadow-free `:8780` Axum HTTP + `/ws` server (`lib.rs`, `gdrive.rs`, `github_ports.rs`, `quest_adb.rs`), full read/write loopback Google Drive OAuth (`https://www.googleapis.com/auth/drive`), ETag-cached direct GitHub Releases port checker (zero `/gx/2` Shadow RPC), Quest VR catalog merge (`vr_mode`), on-device `/api/saves/*` + `/api/profiles/*` + `/api/uninstall` + `/api/vault/*` + `/api/files/delete` (safe port-folder cleanup) + recursive `/api/received`, and wireless Quest ADB.
  - `crates/gx-cli`: Added `gx daemon --data-dir ... --recv-dir ... --http-bind 127.0.0.1:8780 --name ...`.
  - `android/`: `GxDaemonService.java` spawns/supervises `nativeLibraryDir/libgx.so daemon` alongside `gxmesh:anchor_wakelock`; `MainActivity.java` starts the daemon and polls `/api/info` before loading WebView.
- **Section 5 (DONE — `v0.9.5` Final Release):**
  - `ui/`: Full React 19 + Tailwind 4 + Lucide UI compiled via `vite-plugin-singlefile` into a single 100% offline-capable HTML file (`crates/gx-gateway/assets/index.html`, ~510 KB, zero external CDN/font dependencies) embedded directly into `gx-gateway` via `include_str!("../assets/index.html")`.
  - Stripped ALL Shadow PC defaults & labels (`Local Vault (On-Device)` + `Google Drive (Direct R/W)` default pull sources, auto-detects `/quest` or `window.GxAndroid.isQuest()` and renders full-bleed inside Android/Quest WebView, registers `window.gxHandleBack` for hardware Back button).
  - Added dedicated **Quest VR** filter chip + `Quest VR Native` card badges, inline **On-Device Saves & `.o2r`/`.otr` Scanner + Custom Folder Override + Backup + Activate + 1-Tap Post-Setup Raw ROM Cleanup + Delete All Traces** inside `GameDetailDrawer`, and **Direct Google Drive Full R/W OAuth** controls inside `SettingsSheet`.
  - All 5 targets (`gx.exe`, `gx-linux-x86_64`, `gx-android-aarch64`, `GxMesh-v0.9.5.apk`, `GxQuest-v0.9.5.apk`) built, static-link verified, signed, live-smoke-tested, checksummed (`SHA256SUMS.txt`), and delivered to `gdrive:GxDrop/v0.9.5-build/`.

### Rebuilding the Embedded UI Before Compiling Rust
```bash
cd ui && npm install --legacy-peer-deps && npm run lint && npm run build
cp ui/dist/index.html crates/gx-gateway/assets/index.html
cd .. && bash scripts/build_matrix.sh
```

### Running Standalone Locally (Desktop / Linux / Windows)
```bash
./dist/v0.9.5/gx-linux-x86_64 daemon \
  --data-dir ~/.local/share/gx \
  --recv-dir ~/GxVault \
  --http-bind 127.0.0.1:8780
# Then open http://127.0.0.1:8780/deck (or /quest)
```

---

## 4. Build 20 Completed (`versionCode 20`, 2026-12-21)

Implemented every item from `UX_PLAIN_ENGLISH_FEEDBACK_v0.9.5.md`, `GDRIVE_CANONICAL_LAYOUT_SPEC.md`, and live Samsung S21 FE testing:

1. **100% Real Data Only (Zero Mock/Placeholder Fixtures Anywhere):**
   - **Real Free Space & Storage:** `/api/info` now queries real OS `statvfs` / `GetDiskFreeSpaceExW` (`disk_free_bytes`, `disk_total_bytes`), and `/api/gdrive/quota` queries live Google Drive `about.storageQuota`. Hardcoded `186.4 GB` / `173.60 GB` removed from the entire UI.
   - **Real Vault Organizer Plan:** `Organize Vault` fetches live `GET /api/vault/layout/plan` and displays a clean *"Everything is already organized"* empty state when 0 items need sorting.
   - **Real Catalog, Queue, Dedup, Files & Peers:** Stripped all static demo arrays (`INITIAL_GAMES`, `INITIAL_JOBS`, `INITIAL_DUPLICATES`, `INITIAL_QUARANTINE`, `INITIAL_PEERS`, `INITIAL_QUEST_APPS`, `INITIAL_FORMAT_PREVIEW`, fake folders in `FilesAndTerminalView`). Files tab browses live `/api/files` with safe delete.
2. **Authoritative Google Drive Layout (`gdrive:gx/`):**
   - Default Google Drive runtime root = **`gx/archive/`** (with automatic read fallback to `Archive_01/` + 1-click **"Create gx/archive/ Layout"** in Settings).
   - Hard guard (`is_ignored_drive_path`) ensures **`gx/development/`** is NEVER read, scanned, or displayed.
   - Canonical subfolders scaffolded: `art/`, `games/`, `system/`, `ports/{windows,linux,android,quest-vr}/`, `saves/{windows,linux,android,quest-vr}/`, `mods/{shared,windows,linux,android,quest-vr}/`.
3. **Strict OS & VR Separation + Clean Game ↔ Port Pairing:**
   - Android Phone (`os=android`) hides Quest VR ports by default unless the user explicitly taps the **Quest VR** filter chip.
   - Canonical disc-ID ↔ port-slug alias table (`GZLE01` ↔ `zelda-ww`, `CZLE01` ↔ `zelda-oot`, `NZSE` ↔ `zelda-mm`, `GMSE01` ↔ `mario-sunshine`, `GZ2E01` ↔ `zelda-tp`, plus N64/GC/PC/VR catalog) pairs local dumps with matching native ports automatically.
   - Filter chips & badges cleanly separate **Ready (Game + Port)**, **Game Only**, and **Port Only (Needs Your Game File)**.
4. **Dynamic 3-Tier Game Artwork (`crates/gx-gateway/src/artwork.rs`, Zero Pre-Baked Art):**
   - `GET /api/art/:game_id`: Tier 1 Local cache (`<vault_root>/art/<id>.{webp,jpg,png}`) → Tier 2 Drive `gx/archive/art/` → Tier 3 Automatic online fetch (**GameTDB** by Disc ID, **Libretro Thumbnails**, **Steam Store CDN** for PC/VR) saved locally and uploaded asynchronously to Drive `gx/archive/art/`.
   - Added **Refresh Art** (`POST /api/art/:game_id/refresh`) and **Pick Image** (`POST /api/art/:game_id/upload`) directly on the Game Detail sheet.
5. **Plain-English Consumer UI + Layout Polish:**
   - Replaced developer jargon across all views (**Activity** → `Downloads` / `Disk Tasks`, **Assistant** → `Off` / `Local AI` / `Connected Agent`, `Verified`, game titles first, Disc IDs/paths/hashes tucked inside collapsed **Technical Details ▸**).
   - Fixed missing gap on `Needed: ... Available: ...` row in `VaultToolsView.tsx`.
   - Enforced zero mock/jargon regressions in `tests/test_section_5_contract.py` and bumped Android `versionCode` to `20`.





---

## 5. Build 21 Completed (`versionCode 21`, 2026-12-21)

Replaced every remaining Build 20 UI toast stub and Android WebView OAuth/rclone bug with **100% real end-to-end streaming I/O**:

1. **Real Zero-RAM Streaming Downloader (`crates/gx-gateway/src/downloader.rs`):**
   - `POST /api/download/port`, `POST /api/download/game`, `POST /api/download/mod`, `POST /api/download/profile`, and `POST /api/gdrive/download` stream real HTTP/HTTPS chunks (`resp.bytes_stream()`) directly to `<dest>.part` with preflight free-space guards (`+512 MiB` buffer), live streaming BLAKE3 verification, Lane A FIFO serialization, `/ws` progress telemetry (bytes, MB/s, ETA, final 100% flush), mid-stream cancel + `.part` cleanup, atomic rename, automatic `.7z` extraction (`sevenz-rust2`, unencrypted or runtime passphrase), `.apk` discovery inside extracted port archives, and SQLite `vault_files` + `install_receipts` tracking.
   - Multi-OS GitHub Release resolver (`crates/gx-gateway/src/github_ports.rs`) filters out checksum/metadata assets (`.json`, `.txt`, `.sha256`, `.sig`), falls back to `/releases?per_page=5` for prerelease-only repos, and resolves dedicated Android APK repos (`Waterdish/Shipwright-Android`, `Waterdish/2ship2harkinian-Android`, `DrBeef/JKXR`) when upstream desktop repos ship no `.apk`.
   - Google Drive archive scanner (`crates/gx-gateway/src/gdrive.rs`) indexes BOTH canonical `gx/archive/` AND legacy `Archive_01/` (`ports/port_*`, `mods/mod_*`, `profiles/prof_*`, `games/`) while always ignoring `gx/development/`, and exposes live browsing via `GET /api/gdrive/browse`.
2. **Real `rclone.conf` Import, Auto-Detection & Crash-Free Android OAuth Persistence:**
   - Pure-Rust `parse_rclone_conf` + `GET /api/gdrive/rclone/detect` + `POST /api/gdrive/rclone/import` let users 1-tap import an existing `rclone.conf` (auto-detected from `/storage/emulated/0/{,Download/,Documents/,GxMesh/}rclone.conf`, `<vault>/rclone.conf`, or `~/.config/rclone/rclone.conf`), pick a file via native Android file chooser, or paste `rclone.conf` / token JSON directly.
   - `save_oauth_state` calls `sync_all()` (`fsync`) before atomic rename; `/api/gdrive/status` returns saved `client_id`, `remote_name`, and `root_folder_id` so Settings never clears credentials on reopen; **Connect Google Drive** auto-saves entered credentials first and opens OAuth via `GxAndroid.openExternalUrl()` (system browser with `FLAG_ACTIVITY_NEW_TASK`) instead of crashing inside Android WebView `window.open`.
3. **Android Native Bridge Fixes (`MainActivity.java`, `GxApkProvider.java`, `GxPackageInstaller.java`):**
   - Added `WebChromeClient.onShowFileChooser` + `onActivityResult` so `<input type="file">` works on Android/Quest for both `rclone.conf` import and Cover Art selection.
   - Fixed `GxApkProvider` to permit `getExternalFilesDir(null)` fallback vault storage (not only `/storage/emulated/0/GxMesh/`), and updated `GxPackageInstaller` to check `canRequestPackageInstalls()` and guide the user cleanly to Android's Unknown App Sources toggle if missing.
   - Wired `onResume` → `window.gxOnAppResume()` to auto-refresh Google Drive & installed APK state when returning from browser OAuth or Android's installer, plus `notifyJobProgress` / `notifyJobsIdle` to update the foreground notification & WakeLock.
4. **Zero Remaining Placeholders Across All Views:**
   - Removed fake `NVIDIA RTX A4500` hardware card in `PeersAndNodesView.tsx`, fixed `QuestControlView.tsx` payload keys (`target_addr`, `refresh_hz`) and wired real `/api/quest/ctrl/shell` + `/api/quest/ctrl/apps`, fixed `FilesAndTerminalView.tsx` to pass full paths to `Install APK` and added a live **Google Drive** browser tab, wired `/api/vault/passphrase` + `/api/vault/clean-staging`, and fixed `mapRawDaemonJob` in `gxApi.ts` to read Rust's exact `JobTelemetry` schema.
   - Bumped `android:versionCode` to `21` for both `GxMesh` and `GxQuest`.

---

## 6. Build 22 Completed (`versionCode 22`, 2026-12-21)

Addressed every critical live issue reported in `READ_THIS_FIRST_v0.9.5_FIXES.md` and `API_BUGS_AFTER_GDRIVE_CONNECT_v0.9.5.md`:

1. **Real Vault Passphrase Unlock + `index.7z` Decryption + Split `pkg_XXX.7z.001+` Downloads (`crates/gx-gateway/src/vault_index.rs`):**
   - Implemented real `POST /api/vault/unlock` and `POST /api/vault/lock`: downloads `index.7z` from active Drive archive (`gx/archive/` or `Archive_01/`), decrypts strictly in RAM with `sevenz-rust2` AES-256, rejects wrong passphrases loudly (never fakes unlocked!), parses JSON/CSV/TSV/text manifests, maps every `pkg_XXX.7z` (including split `.001+` volumes with summed total sizes) onto `drive_game_file_id`, and flips matched games to `pairing_status: "ready"`.
   - Upgraded `downloader.rs` + `POST /api/download/game` to stream multi-volume `.7z.001+` packs sequentially with continuous byte progress and decrypt/extract directly via zero-copy `MultiVolumeFileReader` (no double disk copy).
2. **100% Live 3-Tier Dynamic Cover Art (`crates/gx-gateway/src/artwork.rs`):**
   - Fixed the 404 root cause (`thumbnails.libretro.com` 404 + GameTDB TLS timeout) by switching Tier 3 online lookup to the fast `raw.githubusercontent.com/libretro-thumbnails/.../Named_Boxarts/...png` CDN + Steam Store CDN (with short-timeout GameTDB fallback). Live-verified **24/24 catalog games return HTTP 200** box art, auto-cached to `/GxMesh/art/` and synced to Drive `art/`.
3. **One-Tap Google Drive PKCE Sign-In (`gdrive.rs`, `MainActivity.java`, `SettingsSheet.tsx`):**
   - Added RFC 8252 PKCE `S256` OAuth2 (`POST /api/gdrive/oauth/exchange-pkce`), native Chrome Custom Tabs launch + `onNewIntent` redirect handler (zero Client Secret needed for Android OAuth Client IDs!), automatic `gx/archive` / `Archive_01` folder discovery, Release SHA-1 helper display, and tucked `rclone.conf` / manual OAuth under a clean collapsed **`Advanced / rclone.conf ▸`** toggle.
4. **Play Protect & Samsung Malware-Flag Elimination (`crates/gx-android-jni/`, `build_android_apks.sh`, `AndroidManifest.xml`):**
   - Replaced `ProcessBuilder`/`exec(libgx.so)` completely with a real in-process Rust JNI library (`crates/gx-android-jni` → `lib/arm64-v8a/libgxmesh.so` + `GxNativeBridge.java`).
   - Switched APK signing from `debug.keystore` to ONE permanent private Release Keystore (`~/.config/gx-signing/gx-release.jks`, RSA-4096, APK Signature Scheme v2 + v3, `android:debuggable="false"`, `android:testOnly="false"`).
   - Removed `QUERY_ALL_PACKAGES` (replaced with explicit `<queries>` for open-source port packages + HTTPS/Custom Tabs) and removed unused `GxVpnService` (`BIND_VPN_SERVICE`).
   - Bumped `android:versionCode` to `22` on both `GxMesh-v0.9.5.apk` and `GxQuest-v0.9.5.apk`.
