import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent


class Section5ContractTests(unittest.TestCase):
    def test_ui_has_zero_shadow_pc_or_hardcoded_d_drive_defaults(self):
        ui_src = ROOT / "ui" / "src"
        self.assertTrue(ui_src.is_dir(), "ui/src directory missing")
        forbidden = [
            re.compile(r"Shadow PC", re.IGNORECASE),
            re.compile(r'value="shadow"'),
            re.compile(r"D:\\\\"),
            re.compile(r"10\.77\.0\.1(?![0-9])"),
        ]
        for path in ui_src.rglob("*"):
            if not path.is_file():
                continue
            txt = path.read_text(encoding="utf-8", errors="ignore")
            for rx in forbidden:
                self.assertIsNone(
                    rx.search(txt),
                    f"Forbidden Shadow PC / legacy pattern {rx.pattern} found in {path.relative_to(ROOT)}",
                )

    def test_ui_has_zero_hardcoded_mock_storage_or_fake_vault_fixtures(self):
        ui_src = ROOT / "ui" / "src"
        forbidden_mocks = [
            re.compile(r"186_400_000_000"),
            re.compile(r"186\.4"),
            re.compile(r"173\.60"),
            re.compile(r"14 unorganized files"),
            re.compile(r"Corrupted on exFAT"),
            re.compile(r"legal-risk", re.IGNORECASE),
            re.compile(r"Local Abliterated"),
            re.compile(r"Dual-Lane Activity Queue"),
        ]
        for path in ui_src.rglob("*"):
            if not path.is_file() or path.name.endswith(".test.ts"):
                continue
            txt = path.read_text(encoding="utf-8", errors="ignore")
            for rx in forbidden_mocks:
                self.assertIsNone(
                    rx.search(txt),
                    f"Forbidden mock/jargon pattern {rx.pattern} found in {path.relative_to(ROOT)}",
                )

    def test_single_file_ui_is_embedded_in_gateway_without_external_cdn(self):
        embedded = ROOT / "crates" / "gx-gateway" / "assets" / "index.html"
        self.assertTrue(embedded.is_file(), "Embedded single-file UI missing")
        html = embedded.read_text(encoding="utf-8")
        self.assertGreater(len(html), 100_000, "Embedded single-file UI appears truncated")
        import re
        cargo_toml = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
        m = re.search(r'^version\s*=\s*"([^"]+)"', cargo_toml, re.MULTILINE)
        self.assertIsNotNone(m, "version missing from Cargo.toml")
        ui_index = (ROOT / "ui" / "index.html").read_text(encoding="utf-8")
        self.assertIn(f"gx v{m.group(1)}", ui_index)
        self.assertIn("<script", html)
        self.assertNotIn("fonts.googleapis.com", html)
        self.assertNotIn("cdn.tailwindcss.com", html)

        gw = (ROOT / "crates" / "gx-gateway" / "src" / "lib.rs").read_text(encoding="utf-8")
        self.assertIn('include_str!("../assets/index.html")', gw)

    def test_ui_wires_on_device_o2r_saves_vr_filter_drive_rw_and_android_bridge(self):
        api_ts = (ROOT / "ui" / "src" / "utils" / "gxApi.ts").read_text(encoding="utf-8")
        for endpoint in [
            "/api/info",
            "/api/games",
            "/api/art/",
            "/api/ports/override-folder",
            "/api/profiles/backup",
            "/api/profiles/activate",
            "/api/uninstall",
            "/api/gdrive/status",
            "/api/gdrive/quota",
            "/api/gdrive/layout",
            "/api/gdrive/migrate",
            "/api/gdrive/oauth/save",
            "/api/gdrive/oauth/start",
            "/api/vault/layout/plan",
            "/api/files",
            "/api/ports/check",
            "window.GxAndroid",
            "gxHandleBack",
        ]:
            self.assertIn(endpoint, api_ts, f"Missing UI API binding: {endpoint}")

        drawer = (ROOT / "ui" / "src" / "components" / "GameDetailDrawer.tsx").read_text(encoding="utf-8")
        self.assertIn("Backup Saves &amp; .o2r", drawer)
        self.assertIn("Activate (.o2r + Saves)", drawer)
        self.assertIn("Save Folder Override", drawer)
        self.assertIn("Delete All Traces", drawer)
        self.assertIn("Refresh Art", drawer)
        self.assertIn("Pick Image", drawer)
        self.assertIn("Technical Details", drawer)

        lib_view = (ROOT / "ui" / "src" / "components" / "LibraryView.tsx").read_text(encoding="utf-8")
        self.assertIn("Local Vault (On-Device)", lib_view)
        self.assertIn("Google Drive (Direct R/W)", lib_view)
        self.assertIn("Quest VR", lib_view)
        self.assertIn("Ready (Game + Port)", lib_view)

    def test_backend_enforces_canonical_drive_layout_art_api_and_alias_pairing(self):
        gdrive_rs = (ROOT / "crates" / "gx-gateway" / "src" / "gdrive.rs").read_text(encoding="utf-8")
        self.assertIn("gx/development", gdrive_rs)
        self.assertIn("is_ignored_drive_path", gdrive_rs)
        self.assertIn("query_drive_storage_quota", gdrive_rs)
        self.assertIn("quest-vr", gdrive_rs)

        gw_rs = (ROOT / "crates" / "gx-gateway" / "src" / "lib.rs").read_text(encoding="utf-8")
        self.assertIn("/api/art/{game_id}", gw_rs)
        self.assertIn("/api/gdrive/quota", gw_rs)
        self.assertIn("disk_free_bytes", gw_rs)

        reg_rs = (ROOT / "crates" / "gx-core" / "src" / "port_registry.rs").read_text(encoding="utf-8")
        for alias in ['"GZLE01"', '"CZLE01"', '"NZSE"', '"GMSE01"', '"GZ2E01"']:
            self.assertIn(alias, reg_rs)

    def test_build_21_real_streaming_downloads_rclone_import_and_android_fixes(self):
        # Zero fake hardware or hardcoded APK placeholders anywhere in UI
        ui_src = ROOT / "ui" / "src"
        for path in ui_src.rglob("*"):
            if not path.is_file() or path.name.endswith(".test.ts"):
                continue
            txt = path.read_text(encoding="utf-8", errors="ignore")
            self.assertNotIn("NVIDIA RTX A4500", txt, f"Fake GPU string in {path}")
            self.assertNotIn("ShipOfHarkinian-v8.0.6-Quest.apk", txt, f"Hardcoded APK stub in {path}")

        # UI binds all real Build 21 download, Drive browse, rclone import, and external OAuth endpoints
        api_ts = (ROOT / "ui" / "src" / "utils" / "gxApi.ts").read_text(encoding="utf-8")
        for needle in [
            "/api/download/port",
            "/api/download/game",
            "/api/download/mod",
            "/api/download/profile",
            "/api/gdrive/browse",
            "/api/gdrive/download",
            "/api/gdrive/rclone/detect",
            "/api/gdrive/rclone/import",
            "/api/vault/passphrase",
            "/api/vault/clean-staging",
            "/api/quest/ctrl/shell",
            "/api/quest/ctrl/apps",
            "openExternalUrl",
        ]:
            self.assertIn(needle, api_ts, f"Missing Build 21 UI API binding: {needle}")

        # Real zero-RAM streaming downloader (no fake progress)
        dl_rs = (ROOT / "crates" / "gx-gateway" / "src" / "downloader.rs").read_text(encoding="utf-8")
        self.assertIn("bytes_stream", dl_rs)
        self.assertIn("blake3::Hasher", dl_rs)
        self.assertIn("extract_7z_volumes", dl_rs)

        # Android WebView file chooser, safe OAuth external browser, and fallback vault FileProvider
        main_java = (ROOT / "android/app/src/main/java/com/gxmesh/app/MainActivity.java").read_text(encoding="utf-8")
        self.assertIn("onShowFileChooser", main_java)
        self.assertIn("openExternalUrl", main_java)
        self.assertIn("gxOnAppResume", main_java)

        apk_prov = (ROOT / "android/app/src/main/java/com/gxmesh/app/GxApkProvider.java").read_text(encoding="utf-8")
        self.assertIn("getExternalFilesDir", apk_prov)

        pkg_inst = (ROOT / "android/app/src/main/java/com/gxmesh/app/GxPackageInstaller.java").read_text(encoding="utf-8")
        self.assertIn("canRequestPackageInstalls", pkg_inst)

    def test_build_22_vault_unlock_cover_art_pkce_and_play_protect_hardening(self):
        # 1. Real index.7z decryption + multi-volume 7z reader + /api/vault/unlock
        vi_rs = (ROOT / "crates/gx-gateway/src/vault_index.rs").read_text(encoding="utf-8")
        self.assertIn("decrypt_index_7z_bytes", vi_rs)
        self.assertIn("MultiVolumeFileReader", vi_rs)
        self.assertIn("extract_7z_volumes", vi_rs)

        gw_rs = (ROOT / "crates/gx-gateway/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn("/api/vault/unlock", gw_rs)
        self.assertIn("/api/gdrive/oauth/exchange-pkce", gw_rs)
        self.assertIn("serve_with_shutdown", gw_rs)

        # 2. Live fast GitHub raw Libretro cover art CDN (replaces 404 thumbnails.libretro.com)
        art_rs = (ROOT / "crates/gx-gateway/src/artwork.rs").read_text(encoding="utf-8")
        self.assertIn("raw.githubusercontent.com/libretro-thumbnails", art_rs)
        self.assertNotIn("thumbnails.libretro.com", art_rs)

        # 3. Play Protect hardening: JNI in-process libgxmesh.so, zero ProcessBuilder,
        #    zero QUERY_ALL_PACKAGES, zero unused BIND_VPN_SERVICE, release debuggable=false
        jni_rs = (ROOT / "crates/gx-android-jni/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn("Java_com_gxmesh_app_GxNativeBridge_startDaemon", jni_rs)
        svc_java = (ROOT / "android/app/src/main/java/com/gxmesh/app/GxDaemonService.java").read_text(encoding="utf-8")
        self.assertNotIn("ProcessBuilder", svc_java)
        self.assertIn("GxNativeBridge", svc_java)

        for flavor in ["phone", "quest"]:
            mf = (ROOT / f"android/app/src/{flavor}/AndroidManifest.xml").read_text(encoding="utf-8")
            self.assertNotIn("QUERY_ALL_PACKAGES", mf, f"Remove QUERY_ALL_PACKAGES from {flavor} manifest")
            self.assertNotIn("BIND_VPN_SERVICE", mf, f"Remove unused VpnService from {flavor} manifest")
            self.assertIn('android:debuggable="false"', mf)
            self.assertIn('android:testOnly="false"', mf)
            self.assertIn('android:usesCleartextTraffic="false"', mf)


if __name__ == "__main__":
    unittest.main()
