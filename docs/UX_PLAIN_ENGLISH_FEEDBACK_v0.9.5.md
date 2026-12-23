# GxMesh v0.9.5 — Urgent Fix Spec: Real Data Only, Dynamic Art, & Plain-English UX (2026-12-21)

Reviewed the 6 new screenshots (`Screenshot_20261221_132211.jpg`–`Screenshot_20261221_132615.jpg`) alongside the earlier 13 screenshots.
Safe-area system bar padding is now fixed, **but the app is still rendering hardcoded fake placeholder data everywhere, lacks real dynamic game artwork, and exposes heavy backend jargon.**

---

## 1. CRITICAL: Strip ALL Hardcoded / Placeholder / Mock Data (Make the App 100% Functional & Real)

User directive:
> *"There's just fake placeholder info here — make sure it's accurate, I'm trying to have a functional app."*

**Remove every static demo fixture from both the Rust backend and the frontend UI:**
- **Real Storage & Free Space Only:** Never hardcode `Available: 173.60 GB` (this phone only has `105 GB` total / `47 GB` free). Query real OS `statvfs` for local vaults and real Google Drive `about.storageQuota` for Drive vaults.
- **Real Vault Organizer Scan Only:** Never show fake items (`legacy_archive/GZLE01_Wi...`, `legacy_archive/Zelda_GC_...`, `legacy_archive/Switch_Sy...`, `firmware_18.1.7z`, `Download/ShipOfHarkinian...`, `Download/Mareshine_Delfi...`, `Download/mystery_texture...`, `"14 unorganized files & 2 clumped multi-game bundles"`). Scan the actual local vault directory + actual connected Drive folders. If nothing needs organizing, show a clean empty state (*"Everything is already organized"*).
- **Real Catalog Only:** Never inject fake games, fake `Save Conflict` badges, fake `Corrupted on exFAT (GM8E01)` warnings, or fake `5 saves` / `2 mods` counts. Every card, badge, save count, mod count, and port link MUST come from real live local files + real Google Drive `Archive_01/` manifests (`index.7z`, `ports_manifest.7z`, `profiles_manifest.7z`).
- **Real Activity Queue Only:** Never pre-populate fake completed jobs (`Push Wind Waker VR Port -> quest3s 50.9 MB`, `Baseline Vault Verify (6 entries)`). Show only real jobs from the live SQLite queue (or *"No active tasks"* when idle).
- **Real Device Detection:** Auto-select **Phone (Android)** on phones and **Quest 3S** only on Quest headsets (`Build.MANUFACTURER` / `oculus` / `meta`), never hardcoded to `Quest 3S` on a phone.

---

## 2. CRITICAL: Dynamic Game Card Artwork (Archive-First + Automatic Online Fetch — Zero Pre-Baked Art)

User directive:
> *"I want it to have actual game assets for the game card. Write code so instead of it all being pre-placed, it pulls the image itself — whether from online or from the archive (honestly the archive should hold it)."*

**Architecture (keeps the APK & public GitHub repo 100% free of copyrighted box art while giving every game card real cover art):**
1. **Tier 1 — Local Cache (`/GxMesh/art/<game_id>.webp`):** Load immediately if cached on-device (0 latency, works 100% offline).
2. **Tier 2 — User's Own Archive (`gdrive:Archive_01/art/<game_id>.webp`, unencrypted):**
   - Store cover/banner artwork unencrypted inside `Archive_01/art/` so Phone, Quest 3S, PC, and Chromebook all pull the exact same real artwork directly from the user's archive without re-scraping and without slow decryption.
   - Include an `art_file` / `art_hash` pointer (or convention `art/<game_id>.webp`) so the app checks the archive automatically.
3. **Tier 3 — Automatic Online Fallback + Auto-Save to Archive:**
   - If a game has no image in local cache or `Archive_01/art/` yet, have the `gx` backend automatically resolve and download real cover art on demand:
     - **GameTDB (free, zero API key, exact Disc ID match for GC/Wii/Wii U/Switch/3DS/NDS):** e.g. `https://art.gametdb.com/wii/coverHQ/US/<DiscID>.png` (and `/switch/`, `/wiiu/`, `/ds/`, `/3ds/`).
     - **Libretro Thumbnails CDN (free, zero API key, exact system + title match for N64/SNES/GC/PS1/PS2/etc.):** `https://thumbnails.libretro.com/<System>/Named_Boxarts/<Title>.png`.
     - **PC / VR / Port Fallback:** Steam Store CDN / PCGamingWiki (or optional user-supplied free SteamGridDB API key in Settings) for PC/Quest VR titles (Doom 3, Quake 1–3, Half-Life, Jedi Academy, RTCW, Prey, etc.).
   - Once downloaded, convert/resize cleanly (e.g. `.webp` or `.jpg`), save to local `/GxMesh/art/<game_id>.webp`, **and upload it to `Archive_01/art/<game_id>.webp`** so the user's archive permanently owns that artwork for all their devices.
   - Add a **"Refresh Art / Choose Image"** button on the Game Detail sheet in case an auto-match misses or the user wants custom art.
   - While fetching (or if completely offline with no cached art), render a clean styled fallback card — never hardcoded fake screenshots.

---

## 3. Plain-English Consumer UI (Hide Backend Jargon Under the Hood)

User directive:
> *"Note the jargon — idk what I'm looking at. This should be made easier to understand. I get my app is complicated, but that's only under the hood."*

Replace developer copy across the UI and tuck paths / Disc IDs / encryption internals inside a collapsed **`Show technical details ▸`** dropdown:

| Current Jargon | Plain-English Replacement |
| --- | --- |
| `"Single-game encrypted archive detected via header inspection — copied untouched without decrypting."` | `"Already protected & ready — copies straight over."` |
| `"Clumped multi-game bundle (2 proprietary games + ports/mods/saves). Splits and re-encrypts legal-risk games/system only; writes ports, mods, saves unencrypted."` | `"Pack with 2 games + extras — splits into clean folders (games protected, mods & saves ready to use)."` *(Never display `"legal-risk"` or `"proprietary"` in the UI!)* |
| `"Clumped bundle mixing prod.keys/firmware with Ship of Harkinian Quest APK. Routes keys/firmware encrypted into hidden system/; APK unencrypted into ports/quest/CZLE01/."` | `"Mixed pack — separates Switch system files (hidden) from the Ship of Harkinian Quest app."` |
| `"Open-source native port — copied plain (unencrypted) as an indivisible bundle."` | `"Game port app — copies straight over."` |
| `"Game-scoped community mod — copied plain (unencrypted) into mods/GMSE01/."` | `"Mod for Super Mario Sunshine."` |
| `"Ambiguous loose archive (no Disc ID / manifest match) — routed safely to inbox/ for manual game assignment."` | `"Unknown file — sent to Inbox so you can pick its game later."` |
| Raw Disc IDs & paths (`GZLE01`, `GZ2E01`, `GMSE01`, `CZLE01`) as primary labels | Show **Game Name** (`Wind Waker`, `Twilight Princess`, `Super Mario Sunshine`, `Ocarina of Time`); move Disc IDs & paths into `Details ▸`. |
| `BLAKE3 OK` | `Verified` |
| `Dual-Lane Activity Queue` / `FIFO lanes` / `WakeLock Guard` / `Job Coalescing` / `nod RVZ→ISO` | `Activity` (`Downloads` / `Disk Tasks`) |
| `AI Brain & Swappable Toolkit` / `Deterministic Core` / `Local Abliterated` | `Assistant` (`Off` / `Local AI` / `Connected Agent`) |

---

## 4. Minor Layout Bug Caught in `132211`
- `Needed: 4.66 GBAvailable: 173.60 GB` has no space between `GB` and `Available` — add proper flex gap/spacing.
