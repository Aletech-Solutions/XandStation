//! HidHide integration (optional).
//!
//! When XandStation turns a physical pad into a virtual one, some games see
//! *both* and read double input or bind the wrong one. HidHide
//! (https://github.com/nefarius/HidHide) can hide the physical HID device
//! from every process except an allow-list. For the length of a game session
//! we:
//! 1. add XandStation itself to the allow-list (so the proxy still reads the pad),
//! 2. hide the physical pad's HID instance(s),
//! 3. turn cloaking on,
//! and undo exactly what we changed when the game exits (devices or apps the
//! user had already configured in HidHide are left alone).
//!
//! The HidHide CLI needs administrator rights. If XandStation isn't elevated
//! the session is skipped with a clear message and the game still launches.

#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HidHideStatus {
    pub installed: bool,
    pub cli_path: Option<String>,
}

/// What we changed, so `restore` can undo only that.
#[derive(Debug, Clone, Default)]
pub struct HideSession {
    pub hidden_devices: Vec<String>,
    pub registered_apps: Vec<String>,
    pub turned_cloak_on: bool,
}

impl HideSession {
    pub fn is_empty(&self) -> bool {
        self.hidden_devices.is_empty() && self.registered_apps.is_empty() && !self.turned_cloak_on
    }
}

/// Pull every `deviceInstancePath` out of `--dev-gaming` JSON whose path
/// contains one of `vid_tags` (e.g. "VID_054C"). Lenient about the shape.
pub fn gaming_device_paths(json: &str, vid_tags: &[&str]) -> Vec<String> {
    fn walk(v: &serde_json::Value, out: &mut Vec<String>) {
        match v {
            serde_json::Value::Object(map) => {
                let present = map.get("present").and_then(|p| p.as_bool()).unwrap_or(true);
                if let Some(p) = map.get("deviceInstancePath").and_then(|p| p.as_str()) {
                    if present {
                        out.push(p.to_string());
                    }
                }
                for child in map.values() {
                    walk(child, out);
                }
            }
            serde_json::Value::Array(a) => a.iter().for_each(|c| walk(c, out)),
            _ => {}
        }
    }
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return vec![];
    };
    let mut all = vec![];
    walk(&v, &mut all);
    let mut out: Vec<String> = all
        .into_iter()
        .filter(|p| {
            let up = p.to_uppercase();
            up.starts_with("HID\\") && vid_tags.iter().any(|t| up.contains(&t.to_uppercase()))
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// True when `listing` (output of `--dev-list` / `--app-list`) already
/// contains `item`, case-insensitively.
pub fn listing_contains(listing: &str, item: &str) -> bool {
    listing.to_lowercase().contains(&item.to_lowercase())
}

// ---------------------------------------------------------------------------
// Windows implementation
// ---------------------------------------------------------------------------

#[cfg(windows)]
fn cli_path() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = vec![];
    for var in ["ProgramFiles", "ProgramW6432"] {
        if let Ok(pf) = std::env::var(var) {
            candidates.push(
                PathBuf::from(pf).join("Nefarius Software Solutions\\HidHide\\x64\\HidHideCLI.exe"),
            );
        }
    }
    candidates.push(PathBuf::from(
        "C:\\Program Files\\Nefarius Software Solutions\\HidHide\\x64\\HidHideCLI.exe",
    ));
    candidates.into_iter().find(|p| p.exists())
}

#[cfg(not(windows))]
fn cli_path() -> Option<PathBuf> {
    None
}

pub fn status() -> HidHideStatus {
    let p = cli_path();
    HidHideStatus {
        installed: p.is_some(),
        cli_path: p.map(|p| p.to_string_lossy().to_string()),
    }
}

#[cfg(windows)]
async fn run(cli: &PathBuf, args: &[&str]) -> Result<String> {
    use std::os::windows::process::CommandExt;
    let mut cmd = tokio::process::Command::new(cli);
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    cmd.as_std_mut().creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let out = cmd.output().await.map_err(|e| {
        if e.raw_os_error() == Some(740) {
            anyhow!("HidHide needs XandStation to run as administrator")
        } else {
            anyhow!("couldn't run HidHideCLI: {e}")
        }
    })?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    if !out.status.success() {
        let msg = format!("{stdout} {stderr}").to_lowercase();
        if msg.contains("access") || msg.contains("denied") || msg.contains("elevat") {
            return Err(anyhow!("HidHide needs XandStation to run as administrator"));
        }
        return Err(anyhow!(
            "HidHideCLI {} failed: {}",
            args.first().unwrap_or(&""),
            stderr.trim()
        ));
    }
    Ok(stdout)
}

/// Hide physical pads whose HID path contains one of `vid_tags`, allowing
/// XandStation itself to keep reading them.
#[cfg(windows)]
pub async fn hide_for_session(vid_tags: &[&str]) -> Result<HideSession> {
    let cli = cli_path().ok_or_else(|| anyhow!("HidHide is not installed"))?;
    let mut session = HideSession::default();

    // 1. Allow-list XandStation.
    let me = std::env::current_exe()?.to_string_lossy().to_string();
    let apps = run(&cli, &["--app-list"]).await?;
    if !listing_contains(&apps, &me) {
        run(&cli, &["--app-reg", &me]).await?;
        session.registered_apps.push(me);
    }

    // 2. Hide the physical device(s).
    let gaming = run(&cli, &["--dev-gaming"]).await?;
    let hidden = run(&cli, &["--dev-list"]).await.unwrap_or_default();
    for path in gaming_device_paths(&gaming, vid_tags) {
        if listing_contains(&hidden, &path) {
            continue;
        }
        match run(&cli, &["--dev-hide", &path]).await {
            Ok(_) => session.hidden_devices.push(path),
            Err(e) => eprintln!("[xandstation] hidhide: couldn't hide {path}: {e}"),
        }
    }

    // 3. Cloak on.
    let state = run(&cli, &["--cloak-state"]).await.unwrap_or_default();
    if !state.to_lowercase().contains("cloak-on") {
        run(&cli, &["--cloak-on"]).await?;
        session.turned_cloak_on = true;
    }

    eprintln!(
        "[xandstation] hidhide: hid {} device(s), allow-listed {} app(s), cloak turned on: {}",
        session.hidden_devices.len(),
        session.registered_apps.len(),
        session.turned_cloak_on
    );
    Ok(session)
}

/// Undo a session. Best-effort.
#[cfg(windows)]
pub async fn restore(session: HideSession) {
    let Some(cli) = cli_path() else { return };
    for path in &session.hidden_devices {
        if let Err(e) = run(&cli, &["--dev-unhide", path]).await {
            eprintln!("[xandstation] hidhide: unhide {path} failed: {e}");
        }
    }
    if session.turned_cloak_on {
        let _ = run(&cli, &["--cloak-off"]).await;
    }
    for app in &session.registered_apps {
        let _ = run(&cli, &["--app-unreg", app]).await;
    }
    eprintln!("[xandstation] hidhide: session restored");
}

#[cfg(not(windows))]
pub async fn hide_for_session(_vid_tags: &[&str]) -> Result<HideSession> {
    Err(anyhow!("HidHide is only available on Windows"))
}

#[cfg(not(windows))]
pub async fn restore(_session: HideSession) {}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[{"friendlyName":"Wireless Controller","devices":[
        {"present":true,"gamingDevice":true,"deviceInstancePath":"HID\\VID_054C&PID_09CC&MI_03\\7&1A2B&0&0000"},
        {"present":false,"gamingDevice":true,"deviceInstancePath":"HID\\VID_054C&PID_05C4\\OLD"}]},
      {"friendlyName":"Xbox Controller","devices":[
        {"present":true,"gamingDevice":true,"deviceInstancePath":"HID\\VID_045E&PID_02FF&IG_00\\8&AB&0&0000"}]}]"#;

    #[test]
    fn picks_present_devices_by_vid() {
        assert_eq!(
            gaming_device_paths(SAMPLE, &["VID_054C"]),
            vec!["HID\\VID_054C&PID_09CC&MI_03\\7&1A2B&0&0000".to_string()]
        );
        assert_eq!(gaming_device_paths(SAMPLE, &["vid_045e"]).len(), 1);
        assert!(gaming_device_paths("not json", &["VID_054C"]).is_empty());
    }

    #[test]
    fn listing_match_is_case_insensitive() {
        assert!(listing_contains("--dev-hide \"hid\\vid_054c&pid_09cc\"", "HID\\VID_054C&PID_09CC"));
        assert!(!listing_contains("", "x"));
    }
}
