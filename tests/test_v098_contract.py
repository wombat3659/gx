import json
import pathlib
import re
import unittest
import xml.etree.ElementTree as ET

ROOT = pathlib.Path(__file__).resolve().parent.parent


class V098ContractTests(unittest.TestCase):
    def test_version_bump_consistent_098(self):
        cargo = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
        self.assertIn('version = "0.9.8"', cargo)
        pkg = json.loads((ROOT / "ui/package.json").read_text(encoding="utf-8"))
        self.assertEqual(pkg["version"], "0.9.8")
        index_html = (ROOT / "ui/index.html").read_text(encoding="utf-8")
        self.assertIn("gx v0.9.8", index_html)
        main_java = (ROOT / "android/app/src/main/java/com/gxmesh/app/MainActivity.java").read_text(encoding="utf-8")
        self.assertIn('APP_VERSION = "0.9.8"', main_java)
        svc_java = (ROOT / "android/app/src/main/java/com/gxmesh/app/GxDaemonService.java").read_text(encoding="utf-8")
        self.assertIn("gx Mesh v0.9.8", svc_java)
        for flavor in ("phone", "quest"):
            mf = ROOT / f"android/app/src/{flavor}/AndroidManifest.xml"
            tree = ET.parse(mf)
            root = tree.getroot()
            ns = "{http://schemas.android.com/apk/res/android}"
            self.assertEqual(root.attrib[f"{ns}versionCode"], "26")
            self.assertEqual(root.attrib[f"{ns}versionName"], "0.9.8")

    def test_guardrails_preserved(self):
        ci = (ROOT / ".github/workflows/pass-a-ci.yml").read_text(encoding="utf-8")
        self.assertIn("--legacy-peer-deps", ci)
        self.assertEqual(ci.count("Build & embed web UI"), 3)
        gdrive = (ROOT / "crates/gx-gateway/src/gdrive.rs").read_text(encoding="utf-8")
        self.assertIn("parse_rclone_conf", gdrive)
        self.assertIn("detect_rclone_conf_candidates", gdrive)
        for flavor in ("phone", "quest"):
            mf = (ROOT / f"android/app/src/{flavor}/AndroidManifest.xml").read_text(encoding="utf-8")
            self.assertIn("com.lichii.emulator", mf)

    def test_save_restore_path_safety(self):
        ss = (ROOT / "crates/gx-core/src/save_sync.rs").read_text(encoding="utf-8")
        self.assertIn("pub fn validate_single_path_component(", ss)
        self.assertIn('validate_single_path_component(game_id, "game_id")?;', ss)
        self.assertIn('validate_single_path_component(snapshot_id, "snapshot_id")?;', ss)
        self.assertIn('rel_norm.starts_with("saves/")', ss)

        gw = (ROOT / "crates/gx-gateway/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn("normalize_path_for_safety", gw)
        self.assertIn("norm_target == norm_vault", gw)
        self.assertIn("norm_vault_saves", gw)
        self.assertIn("norm_vault_games", gw)
        self.assertIn("norm_vault_ports", gw)
        self.assertIn("norm_vault_system", gw)
        self.assertIn("norm_vault_gx", gw)
        self.assertIn("approved_restore_roots", gw)

    def test_os_specific_discovery_and_collision_safety(self):
        pr = (ROOT / "crates/gx-core/src/port_registry.rs").read_text(encoding="utf-8")
        self.assertIn("pub fn resolve_platform_storage_roots(", pr)
        self.assertIn("pub fn resolve_candidate_data_dirs_for_os(", pr)
        self.assertIn("pub fn match_port_manifest_entry(", pr)
        self.assertIn("LOCALAPPDATA", pr)
        self.assertIn("XDG_DATA_HOME", pr)
        self.assertIn("paperboat-pm64", pr)
        self.assertIn("paperboat-pm64-vr", pr)

    def test_windows_ram_detection(self):
        core = (ROOT / "crates/gx-core/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn("#[cfg(windows)]", core)
        self.assertIn("GlobalMemoryStatusEx", core)
        self.assertIn("/proc/meminfo", core)

    def test_drive_entry_roles_and_console_buckets(self):
        gd = (ROOT / "crates/gx-gateway/src/gdrive.rs").read_text(encoding="utf-8")
        self.assertIn("pub enum DriveEntryRole", gd)
        self.assertIn("pub fn classify_drive_entry_role(", gd)
        self.assertIn("pub fn console_bucket_label(", gd)
        self.assertIn("seen_ports", gd)
        gw = (ROOT / "crates/gx-gateway/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn("DriveEntryRole::Base", gw)

    def test_cli_defaults_help_and_api_ports(self):
        cli = (ROOT / "crates/gx-cli/src/main.rs").read_text(encoding="utf-8")
        self.assertIn("default_platform_data_dir", cli)
        self.assertIn("default_platform_vault_root", cli)
        self.assertIn("print_daemon_usage", cli)
        self.assertNotIn('current_dir()\n            .unwrap_or_else(|_| PathBuf::from("."))\n            .join("GxVault")', cli)
        gw = (ROOT / "crates/gx-gateway/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn('.route("/api/ports", get(api_ports_summary))', gw)
        self.assertIn('"drive_canonical_root": cfg.drive_canonical_root', gw)
        vdb = (ROOT / "crates/gx-core/src/vault_db.rs").read_text(encoding="utf-8")
        self.assertIn("pub drive_canonical_root: String", vdb)
        self.assertIn("pub fn list_port_folder_overrides(", vdb)

    def test_ui_os_hints_no_android_leak_on_desktop(self):
        drawer = (ROOT / "ui/src/components/GameDetailDrawer.tsx").read_text(encoding="utf-8")
        self.assertIn("targetOs === 'windows'", drawer)
        self.assertIn("targetOs === 'linux'", drawer)
        lib = (ROOT / "ui/src/components/LibraryView.tsx").read_text(encoding="utf-8")
        self.assertIn("targetOs === 'windows'", lib)
        self.assertIn("targetOs === 'linux'", lib)


    def test_r2_windows_sys_no_handrolled_ffi(self):
        core_toml = (ROOT / "crates/gx-core/Cargo.toml").read_text(encoding="utf-8")
        self.assertIn('windows-sys = { version = "0.52"', core_toml)
        self.assertIn('"Win32_System_SystemInformation"', core_toml)
        core_lib = (ROOT / "crates/gx-core/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn("windows_sys::Win32::System::SystemInformation", core_lib)
        self.assertIn("GlobalMemoryStatusEx", core_lib)
        self.assertIn("MEMORYSTATUSEX", core_lib)
        self.assertIn("status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32", core_lib)
        self.assertIn("status.ullAvailPhys", core_lib)
        self.assertNotIn("extern \"system\"", core_lib)
        self.assertNotIn("struct MemoryStatusEx", core_lib)

    def test_r2_normalize_path_cross_platform_safety(self):
        gw = (ROOT / "crates/gx-gateway/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn(r'strip_prefix(r"\\?\")', gw)
        self.assertIn("/sdcard/", gw)
        self.assertIn("/storage/emulated/0/", gw)
        self.assertIn("while !existing.exists()", gw)
        self.assertIn("to_ascii_lowercase()", gw)

    def test_r2_device_config_serde_default(self):
        vdb = (ROOT / "crates/gx-core/src/vault_db.rs").read_text(encoding="utf-8")
        self.assertIn('#[serde(default = "default_drive_canonical_root")]', vdb)
        self.assertIn("device_config_deserializes_pre_v098_without_drive_canonical_root", vdb)

    def test_r2_classify_drive_entry_role_precision(self):
        gd = (ROOT / "crates/gx-gateway/src/gdrive.rs").read_text(encoding="utf-8")
        self.assertIn("fn contains_word_boundary(", gd)
        self.assertIn("fn has_nonzero_switch_patch_tag(", gd)
        self.assertIn("fn has_update_semver_tag(", gd)
        self.assertNotIn('lower.contains(" v1.")', gd)
        self.assertNotIn('lower.contains("_v1.")', gd)
        self.assertNotIn('lower.contains("-v1.")', gd)
        self.assertNotIn('lower.contains("[v1.")', gd)
        self.assertIn("01007EF00011E800][v786432]", gd)
        self.assertIn("01007EF00011F001][v196608]", gd)
        self.assertIn("Mareshine Tropical Freeze v1.3 patch", gd)
        self.assertIn("ModNation Racers.iso", gd)

    def test_r2_ci_triggers_and_no_stale_v095_refs(self):
        ci = (ROOT / ".github/workflows/pass-a-ci.yml").read_text(encoding="utf-8")
        self.assertIn("branches: [main]", ci)
        self.assertIn("workflow_dispatch:", ci)
        self.assertIn('tags: ["v0.9.8*"]', ci)
        for rel in ("README.md", "scripts/pass_a_preflight.sh", "scripts/package_handoff.sh"):
            txt = (ROOT / rel).read_text(encoding="utf-8")
            self.assertNotIn("v0.9.5", txt, f"stale v0.9.5 found in {rel}")


    def test_r3_restore_strict_subdir_and_vault_exclusions(self):
        gw = (ROOT / "crates/gx-gateway/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn("norm_target != *root && norm_target.starts_with(root)", gw)
        self.assertIn("std::path::Component::ParentDir", gw)
        for sub in ("norm_vault_games", "norm_vault_ports", "norm_vault_saves", "norm_vault_system", "norm_vault_gx"):
            self.assertIn(sub, gw)

    def test_r3_normalize_path_edge_cases(self):
        gw = (ROOT / "crates/gx-gateway/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn(r'strip_prefix(r"\\?\UNC\")', gw)
        self.assertIn(r'format!(r"\\{rest}")', gw)
        self.assertIn("stripped.to_ascii_lowercase()", gw)
        self.assertIn('"/storage/self/primary/"', gw)
        self.assertIn('"/storage/self/primary"', gw)
        self.assertIn("owned_tail_is_parent", gw)

    def test_r3_memorystatusex_zeroed_init(self):
        core_lib = (ROOT / "crates/gx-core/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn("let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };", core_lib)
        self.assertIn("status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;", core_lib)
        self.assertIn("GlobalMemoryStatusEx(&mut status)", core_lib)

    def test_r3_classify_switch_context_and_download_fallback(self):
        gd = (ROOT / "crates/gx-gateway/src/gdrive.rs").read_text(encoding="utf-8")
        self.assertIn("fn find_switch_title_id(", gd)
        self.assertIn("fn is_switch_context(", gd)
        self.assertIn("switch_ctx && (has_nonzero_switch_patch_tag", gd)
        for sample in ("(v1.1).z64", "(v1.2).n64", "[GM4E01]", "[RMGE01]", "[A1B2C3D4]", "01007EF00011E800][v786432]", "01007EF00011F001][v196608]"):
            self.assertIn(sample, gd)
        gw = (ROOT / "crates/gx-gateway/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn("DriveEntryRole::Update", gw)
        self.assertIn(".or_else(||", gw)

    def test_r3_targeted_checks_ports_apk_config_cli(self):
        pr = (ROOT / "crates/gx-core/src/port_registry.rs").read_text(encoding="utf-8")
        p_flat = pr[pr.index('port_id: "paperboat-pm64"'):pr.index('port_id: "paperboat-pm64-vr"')]
        p_vr = pr[pr.index('port_id: "paperboat-pm64-vr"'):pr.index('port_id: "banjo-recomp"')]
        self.assertIn("VrMode::FlatPanel", p_flat)
        self.assertNotIn("VrMode::QuestVr", p_flat)
        self.assertIn("VrMode::QuestVr", p_vr)
        self.assertIn("to_ascii_lowercase()", pr)
        apk_sh = (ROOT / "scripts/build_android_apks.sh").read_text(encoding="utf-8")
        self.assertNotIn("--version-code", apk_sh)
        gw = (ROOT / "crates/gx-gateway/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn("c.drive_canonical_root", gw)
        cli = (ROOT / "crates/gx-cli/src/main.rs").read_text(encoding="utf-8")
        self.assertIn('PathBuf::from(".gx_data")', cli)
        self.assertIn('not(any(target_os = "windows", target_os = "android"))', cli)

if __name__ == "__main__":
    unittest.main()
