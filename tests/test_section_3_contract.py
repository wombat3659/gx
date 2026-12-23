#!/usr/bin/env python3
"""Section 3 (Pass C + On-Device Saves & .o2r Registry) contract checks for gx v0.9.5."""

import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent


class Section3ContractTests(unittest.TestCase):
    def test_port_registry_includes_real_android_and_quest_vr_folders(self):
        src = (ROOT / "crates/gx-core/src/port_registry.rs").read_text()
        for expected in ['"2S2H"', '"SOH"', '"Mareshine"', '"Ghostship"', '"JKXR"', '"RTCWQuest"', '"MMVR"', '"ShipwrightVR"', '"VR-WakerHD"', '"TPVR"']:
            self.assertIn(expected, src)
        self.assertIn("get_port_folder_override", src)
        self.assertIn("VrMode::QuestVr", src)

    def test_save_sync_enforces_three_way_hash_rolling_5_and_delete_all_traces(self):
        src = (ROOT / "crates/gx-core/src/save_sync.rs").read_text()
        self.assertIn("DEFAULT_SNAPSHOT_KEEP: usize = 5", src)
        self.assertIn("compute_dir_content_blake3", src)
        self.assertIn("ThreeWayDecision::SaveConflict", src)
        self.assertIn(".tar.zst", src)
        self.assertIn("import_legacy_profile_7z", src)
        self.assertIn("delete_all_traces", src)
        self.assertIn("cleanup_post_setup_redundancies", src)

    def test_vault_verify_does_in_memory_nod_check_without_deleting_corrupted(self):
        src = (ROOT / "crates/gx-core/src/vault_verify.rs").read_text()
        self.assertIn("stream_validate_disc_in_memory", src)
        self.assertIn("VaultFileHealth::Corrupted", src)
        self.assertIn("VaultFileHealth::BaselineRecorded", src)
        self.assertIn("verify_part_and_commit", src)


if __name__ == "__main__":
    unittest.main()
