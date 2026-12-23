# `gx` — Consumer / Public Release Side Notes (Living Planning Doc)

> **Purpose:** Early planning notes kept alongside `v0.9.5` development so when you're ready to publish a clean public/consumer download (GitHub Releases / direct installer), every legal, UX, onboarding, and packaging decision is already mapped out.

---

## 1. Public Consumer Build vs. Personal Pack (Clean Separation)
- **Public Consumer Build (`$0` Open Source / GitHub-Safe):**
  - Ships with **zero** personal vault IDs, **zero** ROMs/ISOs/firmware/keys, **zero** copyrighted box art, **zero** OAuth client secrets, and **zero** hardcoded hostnames/IPs.
  - Defaults to **100% standalone deterministic mode** (`AiMode::Disabled`, Local Vault first, optional BYO Google Drive or USB drive).
  - Uses legal Public Domain / CC0 / CC-BY artwork + stylized SVG gradient fallback out of the box.
- **Personal / Local Overlay (Never Committed):**
  - Your personal Google Drive OAuth client ID, custom peer tickets, Archive passphrase (runtime-only), and optional personal AI preset stay strictly in device-local storage outside the public repo.

---

## 2. One-Download Consumer Packaging Ideas
- **Windows:** Single portable `gx.exe` (or optional Inno Setup / MSIX installer that adds a Start Menu shortcut and opens the local web app in a clean frameless app window).
- **Android Phone:** Signed `GxMesh-vX.Y.Z.apk` with a **consistent permanent release keystore** (so future updates upgrade in-place without uninstalling) + in-app **Update Available** banner checking GitHub Releases (`SHA256SUMS.txt` verified!).
- **Meta Quest 3S:** Signed `GxQuest-vX.Y.Z.apk` (Horizon OS friendly big touch targets, dedicated **VR** filter tab, built-in APK installer, zero PC required after first install).
- **Linux / Chromebook:** Single `gx-linux-x86_64` binary + 1-command `gx install-desktop` launcher icon.
- **GitHub Releases CI:** Tagging `v1.0.0` automatically builds all 5 targets, attaches `SHA256SUMS.txt`, and generates plain-English release notes.

---

## 3. Built-In First-Run Onboarding & Interactive Tutorial (Early Draft)
Instead of dumping a new user onto a complex dashboard, show an optional skippable **4-Step Welcome Guide** on first launch:
1. **Step 1 — Pick Your Vault Folder & Permissions (1 Tap):**
   - Android/Quest: Friendly guided card for *"Allow All-Files Storage"* (`/GxMesh/`) and *"Allow Installing Ports"* with live green checkmarks.
   - Desktop: Pick any internal folder, SD card, or exFAT USB drive (explaining: *"Move this folder anywhere—your library and saves travel with it"*).
2. **Step 2 — Choose Simple Mode vs. Power Mode:**
   - **Simple / Family Mode (Default for Consumer Build):** Shows only **Games**, **Saves**, and **Settings** (hides Terminal, raw ADB shell, Virtual LAN, and AI tabs so anyone can pick up a phone/Quest and play without seeing jargon).
   - **Power Tools Toggle:** One switch in Settings unlocks **Vault Tools**, **Quest Control (Wireless ADB)**, **Files/Terminal**, **Mesh Peers**, and **Optional Local AI**.
3. **Step 3 — Bring Your Own Games & Open-Source Ports:**
   - Clear 30-second visual walkthrough: *"Drop your own legally dumped `.rvz`/`.iso`/`.z64` into `GxMesh/inbox/` → gx organizes it into `games/` and fetches the matching open-source native port directly from GitHub Releases."*
   - Plain-English explanation of **Tiered Encryption** (*"Game dumps can stay encrypted; open-source ports, mods, and your saves stay plain & portable"*).
4. **Step 4 — Optional Cloud Sync (Google Drive) & Automatic Save Safety:**
   - One-click *"Connect Your Own Google Drive"* (loopback OAuth, restricted/private to the user's own Drive — never public links).
   - Quick tooltip explaining **Last-5 Save Snapshots** and **Conflict Protection** (*"gx never silently overwrites a save—if two devices play offline, it lets you pick which save to keep or keep both"*).

---

## 4. Ongoing Development Side Notes (Updated As Sections 1–5 Progress)
- **[From Section 1 — `nod` RVZ→ISO]:** Because `nod` is statically compiled inside `gx` across all 5 targets, consumer users NEVER need to install Dolphin, `nodtool`, or extra DLLs/packages—converting `.rvz` → `.iso` on a phone or Quest works out of the box with a built-in low-space warning (`+512 MiB` safety buffer).
- **[From Section 2 — Portable Vault + Quarantine]:** Consumer users can safely plug an exFAT USB stick between Windows, Chromebook, and Android because `.gx/gx.db` stores only relative paths and `VACUUM INTO` exports a single clean DB. Dedup never permanently deletes anything without an explicit **Purge** confirmation—great safety net for non-technical users.
- **[From Section 3 — Port Registry + Saves/`.o2r`]:** The built-in 27-port registry (`/2S2H/`, `/SOH/`, `Mareshine`, Quest VR ports, etc.) + per-game custom folder picker means users don't have to hunt for hidden Android folders to back up `.o2r` assets or saves, and 1-tap post-setup cleanup prevents phones/Quests from silently filling up with duplicate 35–235 MB installer APKs + raw ROM copies.
- **[From Section 4 — Standalone Daemon, Direct Drive & GitHub Ports]:**
  - **Google OAuth Consumer Choice:** Personal/power mode requests full `https://www.googleapis.com/auth/drive` so you can browse existing `Archive_01/` folders, while a future public consumer build should offer **`drive.file`** scope (Google's non-restricted scope that needs zero costly CASA security audit and lets anyone connect their own Drive to a `gx-vault` folder!).
  - **Zero-Rate-Limit Port Updates:** Direct on-device GitHub Releases checking uses persistent `If-None-Match` ETags (`304 Not Modified` costs 0 API quota), so consumer downloads never need a central server or proxy PC.
  - **Pure-Rust `ring` + `webpki-roots` TLS:** Eliminates Android JNI cert-store crashes and OpenSSL DLLs across all 5 targets—critical for a one-click consumer download.
- **[From Section 5 — Single-File Embedded Offline UI (`vite-plugin-singlefile`)]:**
  - The entire React 19 UI, CSS, icons, and 10 SVG console emblems compile into ONE ~510 KB offline HTML bundle (`crates/gx-gateway/assets/index.html`) embedded directly inside `gx.exe`, `gx-linux-x86_64`, `GxMesh-v0.9.5.apk`, and `GxQuest-v0.9.5.apk` with **zero external CDN or font requests**.
  - On real Android phones and Meta Quest 3S (`window.GxAndroid`), the desktop preview bar auto-hides for a full-bleed native console feel, and the hardware Back button dismisses open drawers/sheets via `window.gxHandleBack()`.
  - **Consumer Ready-to-Ship Checklist (Next Milestone `v1.0.0-consumer`):**
    1. Generate & safely back up ONE permanent Android release keystore (`GX_RELEASE_KEYSTORE`) so consumer APKs upgrade in-place forever.
    2. Add the optional 4-Step First-Run Welcome Guide modal (Vault folder & Android permissions -> Simple vs Power Mode toggle -> Bring-Your-Own-Games walkthrough -> Optional `drive.file` Google Drive connect).
    3. Add an optional `Simple Mode` default flag in `DeviceConfig` that hides Terminal/ADB/Virtual LAN/AI tabs until the user flips *Power Tools* in Settings.
    4. Publish tagged GitHub Releases (`gx.exe`, `gx-linux-x86_64`, `GxMesh-vX.Y.Z.apk`, `GxQuest-vX.Y.Z.apk`, `SHA256SUMS.txt`) via GitHub Actions so your landing page has 1-click download buttons per platform.
- **[Field-Test UX Note (Build 19 → Implemented in Build 20)]:**
  - Never mix Quest VR-only ports into an Android phone's default Games grid—filter automatically to the current device's native platform (with an explicit **Quest VR** toggle chip).
  - Clearly separate **Ready (Game + Port)** vs. **Game Only** vs. **Port Only (Needs Your Game File)** using a canonical disc-ID ↔ port-slug alias map so consumer users are never confused by unpaired ports or missing games.
  - **Dynamic 3-Tier Cover Art (`GET /api/art/:game_id`):** Zero copyrighted box art shipped in the APK or public GitHub repo; each user's device pulls real covers on demand (Local Cache → user's own Drive `gx/archive/art/` → GameTDB / Libretro / Steam CDN) and lets them customize art with **Refresh Art** or **Pick Image**.
  - **Plain-English First:** Technical internals (Disc IDs, file paths, BLAKE3 checksums, `.part` crash recovery) stay tucked inside collapsed **Technical Details ▸** accordions while primary labels stay simple (**Activity**, **Assistant**, **Verified**, **Everything is already organized**).
- **[Field-Test UX Note (Build 20 → Fixed in Build 21)]:**
  - **Zero Placeholder Actions:** Every Download / Install / Connect button executes real streaming I/O or explicitly tells the user the missing prerequisite (e.g., *"Connect Google Drive or choose a GitHub Release"*).
  - **1-Tap `rclone.conf` Migration for Existing Users:** Power users who already set up `rclone` on their phone or PC can drop `rclone.conf` in `Downloads` or `GxMesh/` and tap **Use [remote]** (or pick/paste it in Settings) without re-creating Google Cloud OAuth apps, and credentials are `fsync`-persisted across restarts.
  - **Smooth Android OAuth & APK Install Flow:** Opening Google sign-in launches the real system browser (never a cramped/crashing WebView popup), returning to the app automatically refreshes Drive status (`gxOnAppResume`), and tapping **Install APK** checks Android's *"Install unknown apps"* permission first so new consumer users never hit a silent install failure.




- **[Field-Test UX & Security Note (Build 21 → Fixed in Build 22)]:**
  - **Play Protect Clean Architecture:** Consumer Android/Quest APKs MUST run Rust in-process via JNI (`libgxmesh.so`), sign with ONE permanent Release Keystore (APK Signature Scheme v2+v3, `debuggable=false`, `testOnly=false`), keep cleartext restricted to `127.0.0.1`/`localhost`, and use scoped `<queries>` instead of `QUERY_ALL_PACKAGES` or unused `VpnService`.
  - **1-Tap Google Drive Sign-In:** Register one Android OAuth 2.0 Client ID (no Client Secret!) tied to the permanent Release SHA-1 and package name so consumer users just tap **Sign in with Google Drive → Pick Account → Done** with automatic `gx/archive` discovery.
  - **Real Vault Unlock & Live Cover Art:** Unlocking with the vault passphrase actually decrypts `index.7z` in RAM and pairs every multi-volume `pkg_XXX.7z.001+` game archive, while cover art streams live from Libretro's GitHub raw CDN + Steam CDN with 0 copyrighted assets shipped in the APK.
