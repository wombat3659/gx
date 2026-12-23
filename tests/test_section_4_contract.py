#!/usr/bin/env python3
"""Section 4 (Shadow-Free Standalone :8780 Daemon + Direct Drive/GitHub/VR) contract checks."""

import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent


class Section4ContractTests(unittest.TestCase):
    def test_gdrive_requests_full_read_write_scope(self):
        src = (ROOT / "crates/gx-gateway/src/gdrive.rs").read_text()
        self.assertIn('GDRIVE_FULL_RW_SCOPE: &str = "https://www.googleapis.com/auth/drive"', src)
        self.assertIn("127.0.0.1", src)
        self.assertIn("webpki_roots::TLS_SERVER_ROOTS", src)

    def test_github_port_checker_uses_etag_without_shadow_rpc(self):
        src = (ROOT / "crates/gx-gateway/src/github_ports.rs").read_text()
        self.assertIn("If-None-Match", src)
        self.assertIn("api.github.com/repos/", src)
        self.assertNotIn("/gx/2", src)

    def test_gateway_merges_quest_vr_ports_and_exposes_on_device_routes(self):
        src = (ROOT / "crates/gx-gateway/src/lib.rs").read_text()
        for route in [
            "/api/info",
            "/api/games",
            "/api/installed",
            "/api/uninstall",
            "/api/ports/check",
            "/api/ports/override-folder",
            "/api/profiles/backup",
            "/api/profiles/activate",
            "/api/saves/{game_id}/scan",
            "/api/convert/rvz",
            "/api/vault/format",
            "/api/vault/verify",
            "/api/gdrive/oauth/start",
            "/api/quest/ctrl/apply",
            "/ws",
        ]:
            self.assertIn(route, src, f"Missing route {route}")
        self.assertIn("PORT_REGISTRY", src)
        self.assertIn("shadow_required", src)

    def test_android_service_spawns_native_libgx_daemon(self):
        svc = (ROOT / "android/app/src/main/java/com/gxmesh/app/GxDaemonService.java").read_text()
        self.assertIn("GxNativeBridge", svc)
        self.assertIn("libgxmesh.so", svc)
        self.assertIn("127.0.0.1:8780", svc)
        self.assertNotIn("ProcessBuilder", svc)


if __name__ == "__main__":
    unittest.main()
