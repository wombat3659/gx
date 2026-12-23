//! Standalone Wireless Quest 3S ADB Control (`/api/quest/ctrl/*`).
//!
//! Preserves SideQuest-style wireless ADB controls (refresh rate, texture resolution,
//! CPU/GPU boost, FFR, installed packages, custom shell commands) running directly
//! from this device with ZERO Shadow PC relay requirement.

use gx_core::DEFAULT_QUEST_ADB;
use serde::{Deserialize, Serialize};
use tokio::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuestControlConfig {
    pub target_addr: String,
    pub connected: bool,
    pub last_probe_output: Option<String>,
}

impl Default for QuestControlConfig {
    fn default() -> Self {
        Self {
            target_addr: DEFAULT_QUEST_ADB.to_string(),
            connected: false,
            last_probe_output: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct QuestTuningApplyRequest {
    pub target_addr: Option<String>,
    pub refresh_hz: Option<u32>,
    pub texture_res: Option<u32>,
    pub cpu_level: Option<i32>,
    pub gpu_level: Option<i32>,
    pub ffr_level: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuestAdbResult {
    pub ok: bool,
    pub target_addr: String,
    pub commands_run: Vec<String>,
    pub stdout: String,
    pub stderr: String,
}

/// Build the exact safe `setprop` commands for Quest 3S tuning overrides.
pub fn build_tuning_commands(req: &QuestTuningApplyRequest) -> Vec<String> {
    let mut cmds = Vec::new();
    if let Some(hz) = req.refresh_hz {
        if matches!(hz, 72 | 80 | 90 | 120) {
            cmds.push(format!("setprop debug.oculus.refreshRate {hz}"));
        }
    }
    if let Some(res) = req.texture_res {
        if matches!(res, 0 | 1536 | 2048 | 2560 | 3072) {
            cmds.push(format!("setprop debug.oculus.textureWidth {res}"));
            cmds.push(format!("setprop debug.oculus.textureHeight {res}"));
        }
    }
    if let Some(cpu) = req.cpu_level {
        if (-1..=5).contains(&cpu) {
            cmds.push(format!("setprop debug.oculus.cpuLevel {cpu}"));
        }
    }
    if let Some(gpu) = req.gpu_level {
        if (-1..=5).contains(&gpu) {
            cmds.push(format!("setprop debug.oculus.gpuLevel {gpu}"));
        }
    }
    if let Some(ffr) = req.ffr_level {
        if ffr <= 4 {
            cmds.push(format!("setprop debug.oculus.foveation.level {ffr}"));
        }
    }
    cmds
}

pub async fn run_adb_command(args: &[&str]) -> Result<(String, String), String> {
    let out = Command::new("adb")
        .args(args)
        .output()
        .await
        .map_err(|e| format!("adb not available on host PATH ({e})"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    if out.status.success() {
        Ok((stdout, stderr))
    } else {
        Err(if stderr.trim().is_empty() {
            stdout
        } else {
            stderr
        })
    }
}

pub async fn connect_and_probe(target_addr: &str) -> QuestAdbResult {
    let addr = if target_addr.trim().is_empty() {
        DEFAULT_QUEST_ADB
    } else {
        target_addr.trim()
    };
    match run_adb_command(&["connect", addr]).await {
        Ok((stdout, stderr)) => {
            let ok = stdout.contains("connected") || stdout.contains("already connected");
            QuestAdbResult {
                ok,
                target_addr: addr.to_string(),
                commands_run: vec![format!("adb connect {addr}")],
                stdout,
                stderr,
            }
        }
        Err(err) => QuestAdbResult {
            ok: false,
            target_addr: addr.to_string(),
            commands_run: vec![format!("adb connect {addr}")],
            stdout: String::new(),
            stderr: err,
        },
    }
}

pub async fn apply_tuning(req: &QuestTuningApplyRequest) -> QuestAdbResult {
    let addr = req
        .target_addr
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(DEFAULT_QUEST_ADB);
    let cmds = build_tuning_commands(req);
    let mut outs = Vec::new();
    let mut errs = Vec::new();
    let mut all_ok = true;

    for cmd in &cmds {
        match run_adb_command(&["-s", addr, "shell", cmd]).await {
            Ok((o, e)) => {
                if !o.trim().is_empty() {
                    outs.push(o.trim().to_string());
                }
                if !e.trim().is_empty() {
                    errs.push(e.trim().to_string());
                }
            }
            Err(e) => {
                all_ok = false;
                errs.push(e);
            }
        }
    }

    QuestAdbResult {
        ok: all_ok,
        target_addr: addr.to_string(),
        commands_run: cmds,
        stdout: outs.join("\n"),
        stderr: errs.join("\n"),
    }
}

pub async fn run_shell(target_addr: &str, command: &str) -> QuestAdbResult {
    let addr = if target_addr.trim().is_empty() {
        DEFAULT_QUEST_ADB
    } else {
        target_addr.trim()
    };
    let cmd = command.trim();
    if cmd.is_empty() {
        return QuestAdbResult {
            ok: false,
            target_addr: addr.to_string(),
            commands_run: Vec::new(),
            stdout: String::new(),
            stderr: "empty shell command".into(),
        };
    }
    match run_adb_command(&["-s", addr, "shell", cmd]).await {
        Ok((stdout, stderr)) => QuestAdbResult {
            ok: true,
            target_addr: addr.to_string(),
            commands_run: vec![format!("adb -s {addr} shell {cmd}")],
            stdout,
            stderr,
        },
        Err(err) => QuestAdbResult {
            ok: false,
            target_addr: addr.to_string(),
            commands_run: vec![format!("adb -s {addr} shell {cmd}")],
            stdout: String::new(),
            stderr: err,
        },
    }
}

pub async fn list_installed_packages(target_addr: &str) -> Result<Vec<String>, String> {
    let addr = if target_addr.trim().is_empty() {
        DEFAULT_QUEST_ADB
    } else {
        target_addr.trim()
    };
    let (stdout, _) = run_adb_command(&["-s", addr, "shell", "pm", "list", "packages", "-3"]).await?;
    let mut pkgs: Vec<String> = stdout
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:").map(str::trim))
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    pkgs.sort();
    Ok(pkgs)
}

pub async fn install_apk_over_adb(target_addr: &str, apk_path: &str) -> QuestAdbResult {
    let addr = if target_addr.trim().is_empty() {
        DEFAULT_QUEST_ADB
    } else {
        target_addr.trim()
    };
    match run_adb_command(&["-s", addr, "install", "-r", apk_path]).await {
        Ok((stdout, stderr)) => QuestAdbResult {
            ok: true,
            target_addr: addr.to_string(),
            commands_run: vec![format!("adb -s {addr} install -r {apk_path}")],
            stdout,
            stderr,
        },
        Err(err) => QuestAdbResult {
            ok: false,
            target_addr: addr.to_string(),
            commands_run: vec![format!("adb -s {addr} install -r {apk_path}")],
            stdout: String::new(),
            stderr: err,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_quest_setprop_commands() {
        let cmds = build_tuning_commands(&QuestTuningApplyRequest {
            target_addr: None,
            refresh_hz: Some(90),
            texture_res: Some(2048),
            cpu_level: Some(4),
            gpu_level: Some(4),
            ffr_level: Some(2),
        });
        assert_eq!(cmds.len(), 6);
        assert!(cmds.contains(&"setprop debug.oculus.refreshRate 90".to_string()));
        assert!(cmds.contains(&"setprop debug.oculus.textureWidth 2048".to_string()));
        assert!(cmds.contains(&"setprop debug.oculus.gpuLevel 4".to_string()));
    }
}
