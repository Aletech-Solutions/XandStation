//! DS4Windows launcher helper.
//!
//! When a game has the per-game "DS4Windows" override set, XandStation
//! starts DS4Windows before the game launches so its gamepad-to-keyboard /
//! virtual-DS4 profile is active. DS4Windows is stopped again when the game
//! exits so it does not create virtual controller noise in the XandStation UI.

use anyhow::{Context, Result};
use std::path::Path;

// ---------------------------------------------------------------------------
// Windows implementation
// ---------------------------------------------------------------------------

/// True when a process whose image name is `DS4Windows.exe` is currently
/// running.  Never returns `Err` — a failed scan is treated as "not running".
#[cfg(windows)]
pub async fn is_running() -> bool {
    use std::process::Stdio;
    use tokio::process::Command;

    let mut cmd = Command::new("tasklist");
    cmd.args([
        "/FI",
        "IMAGENAME eq DS4Windows.exe",
        "/NH",
        "/FO",
        "CSV",
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .stdin(Stdio::null());

    // Hide the brief console flash.
    use std::os::windows::process::CommandExt;
    cmd.as_std_mut().creation_flags(0x0800_0000); // CREATE_NO_WINDOW

    let output = match cmd.output().await {
        Ok(o) => o,
        Err(_) => return false,
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    // If the result contains "DS4Windows.exe" there is a matching process.
    stdout.to_lowercase().contains("ds4windows.exe")
}

/// Start DS4Windows from `exe_path` if it is not already running.
///
/// Returns `Ok(())` whether DS4Windows was already running or was just
/// launched.  Best-effort: errors are logged but never propagated to the
/// caller so a missing / mis-configured path never blocks game launch.
#[cfg(windows)]
pub async fn start(exe_path: &str) -> Result<()> {
    let path = exe_path.trim();
    if path.is_empty() {
        return Ok(());
    }

    if !Path::new(path).exists() {
        anyhow::bail!(
            "DS4Windows executable not found at '{}'. \
             Check the path in Settings → Controller Compatibility.",
            path
        );
    }

    if is_running().await {
        eprintln!("[xandstation] ds4windows: already running, skipping start");
        return Ok(());
    }

    let working_dir = Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().to_string());

    let mut cmd = tokio::process::Command::new(path);
    if let Some(ref cwd) = working_dir {
        cmd.current_dir(cwd);
    }
    // Only null stdin — let stdout/stderr inherit so the .NET runtime
    // can initialize properly (same pattern as the Ryujinx fix).
    cmd.stdin(std::process::Stdio::null());

    // CREATE_NEW_PROCESS_GROUP instead of DETACHED_PROCESS: DS4Windows is
    // a .NET WPF app that needs proper process initialization to enumerate
    // HID/USB devices. DETACHED_PROCESS strips I/O handles and can prevent
    // the device-detection subsystem from starting.
    use std::os::windows::process::CommandExt;
    cmd.as_std_mut().creation_flags(0x0000_0200); // CREATE_NEW_PROCESS_GROUP

    cmd.spawn()
        .with_context(|| format!("Failed to start DS4Windows at '{path}'"))?;

    eprintln!("[xandstation] ds4windows: started '{path}' (background) — waiting for it to be ready");

    // Poll until DS4Windows is confirmed running, up to 10 seconds.
    let deadline = tokio::time::Instant::now() + tokio::time::Duration::from_secs(10);
    loop {
        tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
        if is_running().await {
            eprintln!("[xandstation] ds4windows: process confirmed running");
            break;
        }
        if tokio::time::Instant::now() >= deadline {
            eprintln!("[xandstation] ds4windows: timed out waiting for process — continuing anyway");
            break;
        }
    }

    // Explicitly tell DS4Windows to connect all controllers. The background
    // process may have started its service but not auto-connected gamepads
    // in every scenario — `-command Start` forces a full HID scan.
    eprintln!("[xandstation] ds4windows: sending -command Start to attach controllers");
    let mut start_cmd = tokio::process::Command::new(path);
    start_cmd.args(["-command", "Start"]);
    if let Some(ref cwd) = working_dir {
        start_cmd.current_dir(cwd);
    }
    start_cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    start_cmd.as_std_mut().creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let _ = start_cmd.status().await;

    // Buffer so the virtual Xbox 360 controller has time to fully
    // register with Windows before the game enumerates input devices.
    eprintln!("[xandstation] ds4windows: waiting 3s for virtual controller registration");
    tokio::time::sleep(tokio::time::Duration::from_secs(3)).await;
    eprintln!("[xandstation] ds4windows: ready");
    Ok(())
}

/// Launch DS4Windows with its full configuration UI visible.
/// Used when the user clicks "Open DS4Windows" in Settings to map inputs.
#[cfg(windows)]
pub async fn open_ui(exe_path: &str) -> Result<()> {
    let path = exe_path.trim();
    if path.is_empty() {
        anyhow::bail!("DS4Windows path is not configured.");
    }

    if !Path::new(path).exists() {
        anyhow::bail!(
            "DS4Windows executable not found at '{}'. \
             Check the path in Settings → Controller Compatibility.",
            path
        );
    }

    let working_dir = Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().to_string());

    let mut cmd = tokio::process::Command::new(path);
    if let Some(ref cwd) = working_dir {
        cmd.current_dir(cwd);
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());

    // No special creation flags — let the OS show the window normally
    // so the user gets the full DS4Windows configuration UI.

    cmd.spawn()
        .with_context(|| format!("Failed to open DS4Windows at '{path}'"))?;

    eprintln!("[xandstation] ds4windows: opened UI '{path}'");
    Ok(())
}

/// Stop DS4Windows by killing the process by image name.
/// Best-effort: errors are logged but never propagated so a failed kill
/// never blocks the rest of the game-exit flow.
#[cfg(windows)]
pub async fn stop() {
    use std::process::Stdio;
    use tokio::process::Command;

    let mut cmd = Command::new("taskkill");
    cmd.args(["/IM", "DS4Windows.exe", "/F"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .stdin(Stdio::null());

    use std::os::windows::process::CommandExt;
    cmd.as_std_mut().creation_flags(0x0800_0000); // CREATE_NO_WINDOW

    match cmd.status().await {
        Ok(s) if s.success() => {
            eprintln!("[xandstation] ds4windows: stopped");
        }
        Ok(s) => {
            // Exit code 128 means "no matching process" — that's fine.
            eprintln!("[xandstation] ds4windows: taskkill exited with {s} (may already be stopped)");
        }
        Err(e) => {
            eprintln!("[xandstation] ds4windows: failed to run taskkill: {e}");
        }
    }
}

// ---------------------------------------------------------------------------
// Non-Windows stubs
// ---------------------------------------------------------------------------

#[cfg(not(windows))]
pub async fn is_running() -> bool {
    false
}

#[cfg(not(windows))]
pub async fn start(_exe_path: &str) -> Result<()> {
    anyhow::bail!("DS4Windows is only available on Windows.")
}

#[cfg(not(windows))]
pub async fn open_ui(_exe_path: &str) -> Result<()> {
    anyhow::bail!("DS4Windows is only available on Windows.")
}

#[cfg(not(windows))]
pub async fn stop() {}

// ---------------------------------------------------------------------------
// Finding DS4Windows (the saved path can go stale: another Windows user's
// Downloads folder, a moved portable copy, …)
// ---------------------------------------------------------------------------

/// Places DS4Windows is usually installed or unzipped, most likely first.
pub fn candidate_paths(env: &dyn Fn(&str) -> Option<String>) -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;
    let mut out: Vec<PathBuf> = vec![];
    for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)", "LOCALAPPDATA", "APPDATA"] {
        if let Some(base) = env(var) {
            out.push(PathBuf::from(base).join("DS4Windows").join("DS4Windows.exe"));
        }
    }
    // Unzipped release in Downloads / Desktop / Documents, up to two folders deep
    // (e.g. Downloads\DS4Windows_3.9.9_x64\DS4Windows\DS4Windows.exe).
    if let Some(home) = env("USERPROFILE") {
        for sub in ["Downloads", "Desktop", "Documents"] {
            let root = PathBuf::from(&home).join(sub);
            let Ok(rd) = std::fs::read_dir(&root) else { continue };
            for e in rd.flatten().filter(|e| e.path().is_dir()) {
                let name = e.file_name().to_string_lossy().to_lowercase();
                if !name.contains("ds4") {
                    continue;
                }
                out.push(e.path().join("DS4Windows.exe"));
                out.push(e.path().join("DS4Windows").join("DS4Windows.exe"));
            }
        }
    }
    out
}

/// The saved path when it exists, otherwise the first DS4Windows.exe found.
pub fn resolve_path(saved: Option<&str>, env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    if let Some(p) = saved.filter(|p| Path::new(p).is_file()) {
        return Some(p.to_string());
    }
    candidate_paths(env)
        .into_iter()
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string())
}

pub fn system_env(var: &str) -> Option<String> {
    std::env::var(var).ok().filter(|v| !v.is_empty())
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn stale_saved_path_falls_back_to_an_installed_copy() {
        let root = std::env::temp_dir().join(format!("xs-ds4w-{}", std::process::id()));
        let pf = root.join("Program Files");
        let home = root.join("Users").join("me");
        std::fs::create_dir_all(pf.join("DS4Windows")).unwrap();
        std::fs::create_dir_all(home.join("Downloads").join("DS4Windows_3.9.9_x64").join("DS4Windows")).unwrap();
        let env = |v: &str| match v {
            "ProgramFiles" => Some(pf.to_string_lossy().to_string()),
            "USERPROFILE" => Some(home.to_string_lossy().to_string()),
            _ => None,
        };
        let stale = "C:\\Users\\someone-else\\Downloads\\DS4Windows.exe";

        // Nothing installed yet → None.
        assert_eq!(resolve_path(Some(stale), &env), None);

        // Unzipped in Downloads → found.
        let dl = home.join("Downloads").join("DS4Windows_3.9.9_x64").join("DS4Windows").join("DS4Windows.exe");
        std::fs::write(&dl, b"").unwrap();
        assert_eq!(resolve_path(Some(stale), &env).as_deref(), Some(dl.to_string_lossy().as_ref()));

        // Installed in Program Files → preferred.
        let inst = pf.join("DS4Windows").join("DS4Windows.exe");
        std::fs::write(&inst, b"").unwrap();
        assert_eq!(resolve_path(Some(stale), &env).as_deref(), Some(inst.to_string_lossy().as_ref()));

        // A saved path that exists always wins.
        assert_eq!(resolve_path(Some(dl.to_str().unwrap()), &env).as_deref(), Some(dl.to_string_lossy().as_ref()));
        let _ = std::fs::remove_dir_all(root);
    }
}
