# Canonical Google Drive Layout & App Contract (`gdrive:gx/`) — MANDATORY SPEC

**Date:** 2026-12-21
**Status:** Authoritative — the `gx` app (`GxMesh`, `GxQuest`, `gx.exe`, `gx-linux-x86_64`) MUST read and write this exact Google Drive structure with **zero hardcoded/mock data**.

---

## 1. Exact Google Drive Folder Tree

Everything lives under ONE clean root folder on Google Drive: **`gdrive:gx/`**.

```text
gdrive:gx/
├── archive/                          # THE ONLY FOLDER THE gx APP READS/WRITES AT RUNTIME
│   ├── index.7z                      # Master catalog index (encrypted)
│   ├── art/                          # Unencrypted cover art (<game_id>.webp), shared by all devices
│   ├── games/                        # Encrypted games (ROMs, ISOs, NSPs, PC archives)
│   ├── ports/                        # Unencrypted ports/emulators — STRICTLY SPLIT BY OS
│   │   ├── ports_manifest.json       # Unencrypted manifest (read ports_manifest.7z only as legacy fallback)
│   │   ├── windows/                  # Windows PC builds
│   │   ├── linux/                    # Linux / Chromebook builds
│   │   ├── android/                  # Android Phone (flat 2D) APKs ONLY
│   │   └── quest-vr/                 # Meta Quest 3/3S standalone VR (6DOF) APKs ONLY — SEPARATE from android/
│   ├── saves/                        # Unencrypted saves & generated assets (.o2r, etc.) — SPLIT BY OS
│   │   ├── profiles_manifest.json
│   │   ├── windows/
│   │   ├── linux/
│   │   ├── android/
│   │   └── quest-vr/
│   ├── mods/                         # Unencrypted mods & texture packs — SPLIT BY OS (+ shared)
│   │   ├── shared/                   # Cross-platform mods (HD textures, universal patches)
│   │   ├── windows/
│   │   ├── linux/
│   │   ├── android/
│   │   └── quest-vr/
│   └── system/                       # Encrypted firmware & keys (hidden from Games catalog)
│
└── development/                      # ALL DEV STUFF — COMPLETELY IGNORED BY THE gx APP
    ├── builds/                       # Compiled APKs, gx.exe, gx-linux-x86_64, SHA256SUMS
    ├── source/                       # Source code zips, UI zips, blueprints
    ├── docs/                         # Specs, master plans, release notes, handoff docs
    └── screenshots/                  # Test screenshots & bug reports
```

---

## 2. Non-Negotiable Rules for the `gx` App

1. **Drive Root Resolution:**
   - Default Google Drive vault root = **`gx/archive/`** (with legacy read fallback to `Archive_01/` only if `gx/archive/` does not exist yet, plus a 1-click real migration option).
   - **NEVER** read, scan, or display anything inside **`gx/development/`**.
2. **Strict OS & VR Separation:**
   - Auto-detect the device the app is running on:
     - Android Phone → `android` (pulls from `ports/android/`, `saves/android/`, `mods/android/` + `mods/shared/`)
     - Meta Quest 3/3S → `quest-vr` (pulls from `ports/quest-vr/`, `saves/quest-vr/`, `mods/quest-vr/` + `mods/shared/`; flat Android APKs from `ports/android/` must NEVER be mixed into VR ports without an explicit separate badge/toggle)
     - Windows PC → `windows`
     - Linux / Chromebook → `linux`
   - Never default an Android phone to `Quest 3S`.
3. **100% Real Data — ZERO Placeholders or Mock Fixtures:**
   - Delete ALL static/demo game arrays, fake `173.60 GB` storage numbers, fake `14 unorganized files`, fake `Save Conflict` / `Corrupted on exFAT` warnings, and fake completed Activity Queue jobs.
   - Every number, game card, port, save, mod, and free-space meter MUST come from real local disk (`statvfs` / real folder scan) or real Google Drive v3 API queries against `gx/archive/`.
   - If a folder is empty or already organized, display a clean honest empty state.
4. **Dynamic Game Card Artwork (No Pre-Baked Box Art in APK/Repo):**
   - Lookup order per game card:
     1. Local cache (`/GxMesh/art/<game_id>.webp`)
     2. Drive archive (`gx/archive/art/<game_id>.webp`, unencrypted)
     3. Automatic online fetch (**GameTDB** by Disc ID / **Libretro Thumbnails** / Steam CDN for PC & VR titles) → save to local cache AND upload to `gx/archive/art/<game_id>.webp` so all devices share it automatically.
   - Include a **Refresh Art / Pick Image** button on the Game Detail sheet.
5. **Plain-English Consumer UI:**
   - Keep all complexity under the hood (see `UX_PLAIN_ENGLISH_FEEDBACK_v0.9.5.md`).
   - Show game titles, simple status badges (`Verified`, `Ready`, `Needs Sorting`), and hide raw Disc IDs, file paths, encryption mechanics, FIFO/WakeLock/BLAKE3 jargon inside a collapsed **`Technical Details ▸`** section.
6. **Clean Mobile Layout (See `UI_BUG_REPORT_v0.9.5.md`):**
   - Cold-start loading splash + retry loop (never show raw `ERR_CONNECTION_REFUSED`).
   - 1-column cards on narrow phones (or non-clipping cards where titles, badges, and buttons never overlap or get cut off).
   - Persistent `⚙` Settings button visible on every screen.
