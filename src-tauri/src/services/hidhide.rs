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

/// What HidHide is doing right now, as far as XandStation can tell.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct HidHideState {
    pub installed: bool,
    /// False when the CLI couldn't be queried (usually: not running as admin).
    pub readable: bool,
    pub cloak_on: Option<bool>,
    pub hidden_devices: Vec<String>,
    pub allowed_apps: Vec<String>,
    /// Is this XandStation exe on HidHide's allow-list? None = unknown.
    pub xandstation_allowed: Option<bool>,
    /// "xbox" / "playstation" / "nintendo" / "other" for each hidden device.
    pub hidden_families: Vec<String>,
    /// Why `readable` is false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl HidHideState {
    /// HidHide is hiding a pad of `family` from XandStation.
    pub fn hides_from_us(&self, family: &str) -> bool {
        self.cloak_on == Some(true)
            && self.xandstation_allowed == Some(false)
            && self.hidden_families.iter().any(|f| f == family)
    }
}

/// Values of `--dev-hide "…"` / `--app-reg "…"` lines in CLI output.
pub fn parse_listing(text: &str, flag: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix(flag))
        .map(|v| v.trim().trim_matches('"').to_string())
        .filter(|v| !v.is_empty())
        .collect()
}

pub fn family_of_instance(path: &str) -> &'static str {
    let up = path.to_uppercase();
    if up.contains("VID_045E") || up.contains("&IG_") {
        "xbox"
    } else if up.contains("VID_054C") {
        "playstation"
    } else if up.contains("VID_057E") {
        "nintendo"
    } else {
        "other"
    }
}

/// Build the state from the three CLI outputs (pure; unit-tested).
pub fn state_from_cli(cloak: &str, devs: &str, apps: &str, me: &str) -> HidHideState {
    let hidden_devices = parse_listing(devs, "--dev-hide");
    let allowed_apps = parse_listing(apps, "--app-reg");
    let mut hidden_families: Vec<String> =
        hidden_devices.iter().map(|d| family_of_instance(d).to_string()).collect();
    hidden_families.sort();
    hidden_families.dedup();
    HidHideState {
        installed: true,
        readable: true,
        cloak_on: Some(cloak.to_lowercase().contains("cloak-on")),
        xandstation_allowed: Some(allowed_apps.iter().any(|a| a.eq_ignore_ascii_case(me))),
        hidden_devices,
        allowed_apps,
        hidden_families,
        error: None,
    }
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

/// Query HidHide (cached for 10 s — plan previews call this often).
#[cfg(windows)]
static STATE_CACHE: std::sync::Mutex<Option<(std::time::Instant, HidHideState)>> = std::sync::Mutex::new(None);

#[cfg(windows)]
pub async fn state() -> HidHideState {
    if let Ok(c) = STATE_CACHE.lock() {
        if let Some((at, s)) = c.as_ref() {
            if at.elapsed() < std::time::Duration::from_secs(10) {
                return s.clone();
            }
        }
    }
    let st = read_state_now().await;
    if let Ok(mut c) = STATE_CACHE.lock() {
        *c = Some((std::time::Instant::now(), st.clone()));
    }
    st
}

#[cfg(windows)]
async fn read_state_now() -> HidHideState {
    let Some(cli) = cli_path() else { return HidHideState::default() };
    let me = std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let cloak = run(&cli, &["--cloak-state"]).await;
    let devs = run(&cli, &["--dev-list"]).await;
    let apps = run(&cli, &["--app-list"]).await;
    match (cloak, devs, apps) {
        (Ok(c), Ok(d), Ok(a)) => state_from_cli(&c, &d, &a, &me),
        (c, d, a) => HidHideState {
            installed: true,
            readable: false,
            error: [c.err(), d.err(), a.err()].into_iter().flatten().next().map(|e| e.to_string()),
            ..Default::default()
        },
    }
}

/// Put `apps` on HidHide's allow-list. Tries directly first, then asks for
/// administrator rights (Windows shows a UAC prompt).
#[cfg(windows)]
pub async fn allow_apps(apps: &[String]) -> Result<()> {
    use std::os::windows::process::CommandExt;
    let cli = cli_path().ok_or_else(|| anyhow!("HidHide is not installed"))?;
    let mut direct_ok = true;
    for a in apps {
        if run(&cli, &["--app-reg", a]).await.is_err() {
            direct_ok = false;
            break;
        }
    }
    if let Ok(mut c) = STATE_CACHE.lock() {
        *c = None;
    }
    if direct_ok {
        return Ok(());
    }
    // Elevated: one UAC prompt per app (the CLI takes one command per run).
    let ps_quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let script = apps
        .iter()
        .map(|a| {
            format!(
                "Start-Process -FilePath {} -ArgumentList '--app-reg',{} -Verb RunAs -Wait -WindowStyle Hidden",
                ps_quote(&cli.to_string_lossy()),
                ps_quote(&format!("\"{a}\""))
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    let mut cmd = tokio::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    cmd.as_std_mut().creation_flags(0x0800_0000);
    let out = cmd.output().await.map_err(|e| anyhow!("couldn't ask for administrator rights: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).to_lowercase();
        if err.contains("canceled") || err.contains("cancelad") {
            return Err(anyhow!("the administrator prompt was cancelled"));
        }
        return Err(anyhow!("HidHide didn't accept the change: {}", err.trim()));
    }
    Ok(())
}

#[cfg(not(windows))]
pub async fn state() -> HidHideState {
    HidHideState::default()
}

#[cfg(not(windows))]
pub async fn allow_apps(_apps: &[String]) -> Result<()> {
    Err(anyhow!("HidHide is only available on Windows"))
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
    fn state_from_the_gaming_box_cli_output() {
        // Captured from the gaming box (2026-11-26).
        let cloak = "--cloak-on\r\n";
        let devs = "--dev-hide \"HID\\VID_045E&PID_028E&IG_00\\3&25b860ad&0&0000\"\r\n";
        let apps = "--app-reg \"C:\\Users\\avsou\\Downloads\\DS4Windows_3.9.9_x64\\DS4Windows\\DS4Windows.exe\"\r\n";
        let me = "G:\\Xandstation\\xandstation.exe";
        let s = state_from_cli(cloak, devs, apps, me);
        assert_eq!(s.cloak_on, Some(true));
        assert_eq!(s.hidden_devices, ["HID\\VID_045E&PID_028E&IG_00\\3&25b860ad&0&0000"]);
        assert_eq!(s.hidden_families, ["xbox"]);
        assert_eq!(s.xandstation_allowed, Some(false));
        assert!(s.hides_from_us("xbox"), "the Xbox pad is hidden from XandStation");
        assert!(!s.hides_from_us("playstation"));

        let apps2 = format!("{apps}--app-reg \"g:\\xandstation\\XANDSTATION.exe\"\r\n");
        let s2 = state_from_cli(cloak, devs, &apps2, me);
        assert_eq!(s2.xandstation_allowed, Some(true));
        assert!(!s2.hides_from_us("xbox"));
        let off = state_from_cli("--cloak-off", devs, apps, me);
        assert!(!off.hides_from_us("xbox"), "cloak off hides nothing");
    }

    #[test]
    fn families_from_instance_paths() {
        assert_eq!(family_of_instance("HID\\VID_045E&PID_0B13\\x"), "xbox");
        assert_eq!(family_of_instance("HID\\VID_054C&PID_09CC&MI_03\\x"), "playstation");
        assert_eq!(family_of_instance("HID\\VID_057E&PID_2009\\x"), "nintendo");
        assert_eq!(family_of_instance("HID\\VID_2DC8&PID_6001\\x"), "other");
    }

    #[test]
    fn listing_match_is_case_insensitive() {
        assert!(listing_contains("--dev-hide \"hid\\vid_054c&pid_09cc\"", "HID\\VID_054C&PID_09CC"));
        assert!(!listing_contains("", "x"));
    }
}
