#!/usr/bin/env python3
"""Section 2 (Pass B) contract & architectural guardrail checks for gx v0.9.5."""

import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent


class Section2ContractTests(unittest.TestCase):
    def test_portable_db_enforces_relative_paths_and_vacuum_into(self):
        src = (ROOT / "crates/gx-core/src/vault_db.rs").read_text()
        self.assertIn("normalize_rel_path", src)
        self.assertIn("VACUUM INTO", src)
        self.assertIn("PRAGMA integrity_check", src)
        self.assertIn("VaultMountState::Disconnected", src)
        self.assertIn("install_receipts", src)
        self.assertIn("port_folder_overrides", src)

    def test_vault_layout_enforces_tiered_encryption_and_copy_default(self):
        src = (ROOT / "crates/gx-core/src/vault_layout.rs").read_text()
        self.assertIn("resolve_target_path", src)
        self.assertIn("mode: LayoutFormatMode::Copy", src)
        self.assertIn("dry_run: true", src)
        self.assertIn("FormatAction::Passthrough", src)
        self.assertIn("FormatAction::UnbundleReencrypt", src)
        self.assertIn("FormatAction::PlainCopy", src)
        self.assertIn("FormatAction::RouteInbox", src)
        self.assertIn("recursive_dir_size", src)

    def test_dedup_enforces_three_point_hash_and_quarantine_first(self):
        src = (ROOT / "crates/gx-core/src/dedup.rs").read_text()
        self.assertIn("compute_three_point_partial_hash", src)
        self.assertIn("MIN_DEDUP_SIZE_BYTES", src)
        self.assertIn("PurgeConfirmationRequired", src)
        self.assertIn("dedup_ignore.json", src)
        self.assertIn("IngestGuardOutcome::AlreadyPresent", src)

    def test_ai_bridge_defaults_disabled(self):
        src = (ROOT / "crates/gx-core/src/ai_bridge.rs").read_text()
        self.assertIn("mode: AiMode::Disabled", src)
        self.assertIn("parse_gx_tool_tags", src)
        self.assertIn("<gx_tool>", src)


if __name__ == "__main__":
    unittest.main()
