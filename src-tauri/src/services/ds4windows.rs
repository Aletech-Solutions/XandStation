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
/// Returns `Ok(())` once DS4Windows is running (already, or just started and
/// still alive). Returns `Err` when it can't start or exits straight away, so
/// the launch log never says "started" for a copy that crashed. Never waits
/// on a dialog: .NET error popups are switched off and every wait is bounded
/// (about 10 s in the worst case).
#[cfg(windows)]
pub async fn start(exe_path: &str) -> Result<()> {
    use std::os::windows::process::CommandExt;
    use tokio::time::{sleep, timeout, Duration, Instant};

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

    if let Some(problem) = launch_problem(Path::new(path), &system_env) {
        anyhow::bail!("{problem}");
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
    // A .NET startup failure becomes an exit code instead of a modal dialog
    // that would hold the launch until someone clicks OK.
    cmd.env("DOTNET_DISABLE_GUI_ERRORS", "1");
    // CREATE_NEW_PROCESS_GROUP instead of DETACHED_PROCESS: DS4Windows is
    // a .NET WPF app that needs proper process initialization to enumerate
    // HID/USB devices. DETACHED_PROCESS strips I/O handles and can prevent
    // the device-detection subsystem from starting.
    cmd.as_std_mut().creation_flags(0x0000_0200); // CREATE_NEW_PROCESS_GROUP

    let mut child = cmd
        .spawn()
        .with_context(|| format!("Failed to start DS4Windows at '{path}'"))?;

    eprintln!("[xandstation] ds4windows: started '{path}' — checking it stays up");

    // A broken copy dies within a second or two. Watch it for 3 s.
    let watch_until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < watch_until {
        sleep(Duration::from_millis(250)).await;
        match child.try_wait() {
            Ok(Some(status)) => {
                // DS4Windows hands off to an instance that is already up and
                // exits; that's fine.
                if is_running().await {
                    break;
                }
                anyhow::bail!(
                    "DS4Windows exited right after starting ({status}). Open it by hand once to see why, or pick another copy in Settings → Controllers."
                );
            }
            Ok(None) => {}
            Err(e) => {
                eprintln!("[xandstation] ds4windows: can't poll the process: {e}");
                break;
            }
        }
    }
    // The child handle is dropped without killing: DS4Windows keeps running.
    drop(child);

    // Tell DS4Windows to connect all controllers. The background process may
    // have started its service but not auto-connected gamepads in every
    // scenario — `-command Start` forces a full HID scan. Bounded, because a
    // stuck second instance must not hold the game back.
    eprintln!("[xandstation] ds4windows: sending -command Start to attach controllers");
    let mut start_cmd = tokio::process::Command::new(path);
    start_cmd.args(["-command", "Start"]);
    if let Some(ref cwd) = working_dir {
        start_cmd.current_dir(cwd);
    }
    start_cmd
        .env("DOTNET_DISABLE_GUI_ERRORS", "1")
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    start_cmd.as_std_mut().creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    match timeout(Duration::from_secs(5), start_cmd.status()).await {
        Ok(_) => {}
        Err(_) => eprintln!("[xandstation] ds4windows: -command Start took over 5 s, moving on"),
    }

    if !is_running().await {
        anyhow::bail!("DS4Windows stopped before the game could start. Open it by hand once to see why.");
    }

    // Buffer so the virtual controller has time to fully register with
    // Windows before the game enumerates input devices.
    eprintln!("[xandstation] ds4windows: waiting 2s for virtual controller registration");
    sleep(Duration::from_secs(2)).await;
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

/// Why the DS4Windows at `exe` can't start, or `None` when it looks runnable.
///
/// DS4Windows 3.x is a .NET app. A self-contained build ships `hostpolicy.dll`
/// next to the exe; a framework-dependent build ships
/// `DS4Windows.runtimeconfig.json` and needs that .NET runtime installed. A
/// folder with neither (a half-removed install) makes .NET pop up an error
/// dialog that waits for a click, so we never try to start one.
pub fn launch_problem(exe: &Path, env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    if !exe.is_file() {
        return Some(format!("{} doesn't exist", exe.display()));
    }
    let dir = exe.parent().unwrap_or(Path::new("."));
    if dir.join("hostpolicy.dll").is_file() {
        return None; // self-contained
    }
    let stem = exe.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let rc = dir.join(format!("{stem}.runtimeconfig.json"));
    let Ok(text) = std::fs::read_to_string(&rc) else {
        if dir.join(format!("{stem}.dll")).is_file() {
            return Some(format!(
                "the DS4Windows copy in {} is broken (its .NET startup file {stem}.runtimeconfig.json is missing); reinstall it or pick another copy",
                dir.display()
            ));
        }
        return None; // old single-file / .NET Framework build: nothing to check
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Some(format!("{} can't be read", rc.display()));
    };
    let opts = &json["runtimeOptions"];
    let mut frameworks: Vec<&serde_json::Value> = vec![];
    if opts["framework"].is_object() {
        frameworks.push(&opts["framework"]);
    }
    if let Some(list) = opts["frameworks"].as_array() {
        frameworks.extend(list.iter());
    }
    let dotnet_roots: Vec<std::path::PathBuf> = ["DOTNET_ROOT", "ProgramFiles", "ProgramW6432"]
        .iter()
        .filter_map(|v| env(v))
        .map(|b| {
            let b = std::path::PathBuf::from(b);
            if b.join("shared").is_dir() { b } else { b.join("dotnet") }
        })
        .collect();
    for fw in frameworks {
        let (Some(name), Some(version)) = (fw["name"].as_str(), fw["version"].as_str()) else { continue };
        let major = version.split('.').next().unwrap_or("");
        let installed = dotnet_roots.iter().any(|root| {
            std::fs::read_dir(root.join("shared").join(name))
                .map(|rd| {
                    rd.flatten().any(|e| {
                        let v = e.file_name().to_string_lossy().to_string();
                        v.split('.').next() == Some(major)
                    })
                })
                .unwrap_or(false)
        });
        if !installed {
            return Some(format!(
                "DS4Windows needs {name} {major}.x, which isn't installed (get the .NET {major} Desktop Runtime x64)"
            ));
        }
    }
    None
}

/// The same path moved to the current user's profile, for a saved path that
/// points into another Windows account (C:\Users\other\Downloads\... →
/// C:\Users\me\Downloads\...).
fn in_current_profile(saved: &str, env: &dyn Fn(&str) -> Option<String>) -> Option<std::path::PathBuf> {
    let home = env("USERPROFILE")?;
    let norm = saved.replace('/', "\\");
    let lower = norm.to_lowercase();
    let i = lower.find("\\users\\")?;
    let rest = &norm[i + "\\users\\".len()..];
    let after_user = rest.find('\\').map(|j| &rest[j + 1..])?;
    let mut p = std::path::PathBuf::from(home);
    for part in after_user.split('\\').filter(|s| !s.is_empty()) {
        p.push(part);
    }
    Some(p)
}

/// The DS4Windows to use: the saved path when it can start, then the same
/// folder in the current account, then the usual install spots. Copies that
/// can't start are skipped; if none can, the first one that exists is
/// returned so starting it reports why.
pub fn resolve_path(saved: Option<&str>, env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let mut candidates: Vec<std::path::PathBuf> = vec![];
    if let Some(s) = saved.map(str::trim).filter(|s| !s.is_empty()) {
        candidates.push(std::path::PathBuf::from(s));
        if let Some(p) = in_current_profile(s, env) {
            candidates.push(p);
        }
    }
    candidates.extend(candidate_paths(env));
    candidates
        .iter()
        .find(|p| launch_problem(p, env).is_none())
        .or_else(|| candidates.iter().find(|p| p.is_file()))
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

    struct Box5 {
        root: std::path::PathBuf,
        pf: std::path::PathBuf,
        home: std::path::PathBuf,
    }

    impl Box5 {
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!("xs-ds4w-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let pf = root.join("Program Files");
            let home = root.join("Users").join("me");
            std::fs::create_dir_all(&pf).unwrap();
            std::fs::create_dir_all(home.join("Downloads")).unwrap();
            Box5 { root, pf, home }
        }
        fn env(&self) -> impl Fn(&str) -> Option<String> + '_ {
            move |v: &str| match v {
                "ProgramFiles" => Some(self.pf.to_string_lossy().to_string()),
                "USERPROFILE" => Some(self.home.to_string_lossy().to_string()),
                _ => None,
            }
        }
        fn put(&self, dir: &std::path::Path, files: &[(&str, &str)]) -> std::path::PathBuf {
            std::fs::create_dir_all(dir).unwrap();
            for (name, body) in files {
                std::fs::write(dir.join(name), body).unwrap();
            }
            dir.join("DS4Windows.exe")
        }
        fn install_dotnet(&self, name: &str, version: &str) {
            std::fs::create_dir_all(self.pf.join("dotnet").join("shared").join(name).join(version)).unwrap();
        }
    }

    impl Drop for Box5 {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    const RC_NET8: &str = r#"{"runtimeOptions":{"tfm":"net8.0","frameworks":[
        {"name":"Microsoft.NETCore.App","version":"8.0.0"},
        {"name":"Microsoft.WindowsDesktop.App","version":"8.0.0"}]}}"#;

    /// The gaming box on 2026-11-26: a half-removed 3.3.3 in Program Files
    /// (exe + dll, no runtimeconfig) and a good 3.9.9 in Downloads. The
    /// broken copy popped a .NET dialog and held the launch for a minute.
    #[test]
    fn broken_program_files_copy_is_skipped_for_a_working_one() {
        let b = Box5::new("broken");
        b.install_dotnet("Microsoft.NETCore.App", "8.0.20");
        b.install_dotnet("Microsoft.WindowsDesktop.App", "8.0.20");
        let broken = b.put(&b.pf.join("DS4Windows"), &[("DS4Windows.exe", ""), ("DS4Windows.dll", "")]);
        let good = b.put(
            &b.home.join("Downloads").join("DS4Windows_3.9.9_x64").join("DS4Windows"),
            &[("DS4Windows.exe", ""), ("DS4Windows.dll", ""), ("DS4Windows.runtimeconfig.json", RC_NET8)],
        );
        let env = b.env();

        let why = launch_problem(&broken, &env).expect("broken copy must be flagged");
        assert!(why.contains("runtimeconfig.json is missing"), "{why}");
        assert_eq!(launch_problem(&good, &env), None);

        let stale = r"C:\Users\avsou\Downloads\DS4Windows_3.9.9_x64\DS4Windows\DS4Windows.exe";
        assert_eq!(resolve_path(Some(stale), &env).as_deref(), Some(good.to_string_lossy().as_ref()));
        // Even a saved path pointing at the broken copy moves to the good one.
        assert_eq!(
            resolve_path(Some(broken.to_str().unwrap()), &env).as_deref(),
            Some(good.to_string_lossy().as_ref())
        );
    }

    #[test]
    fn missing_dotnet_runtime_is_reported() {
        let b = Box5::new("nodotnet");
        b.install_dotnet("Microsoft.NETCore.App", "8.0.20"); // no WindowsDesktop
        let exe = b.put(
            &b.pf.join("DS4Windows"),
            &[("DS4Windows.exe", ""), ("DS4Windows.dll", ""), ("DS4Windows.runtimeconfig.json", RC_NET8)],
        );
        let why = launch_problem(&exe, &b.env()).expect("missing runtime must be flagged");
        assert!(why.contains("Microsoft.WindowsDesktop.App 8.x"), "{why}");

        // Wrong major version doesn't count either.
        b.install_dotnet("Microsoft.WindowsDesktop.App", "6.0.36");
        assert!(launch_problem(&exe, &b.env()).is_some());
        b.install_dotnet("Microsoft.WindowsDesktop.App", "8.0.20");
        assert_eq!(launch_problem(&exe, &b.env()), None);
    }

    #[test]
    fn self_contained_copy_needs_no_runtime() {
        let b = Box5::new("selfcontained");
        let exe = b.put(&b.pf.join("DS4Windows"), &[("DS4Windows.exe", ""), ("DS4Windows.dll", ""), ("hostpolicy.dll", "")]);
        assert_eq!(launch_problem(&exe, &b.env()), None);
    }

    #[test]
    fn same_folder_in_this_account_beats_program_files() {
        let b = Box5::new("remap");
        let pf_copy = b.put(&b.pf.join("DS4Windows"), &[("DS4Windows.exe", "")]);
        // Not a "ds4*" folder, so only the remap of the saved path finds it.
        let mine = b.put(&b.home.join("Downloads").join("tools").join("pad"), &[("DS4Windows.exe", "")]);
        let env = b.env();
        let stale = r"C:\Users\someone-else\Downloads\tools\pad\DS4Windows.exe";
        assert_eq!(resolve_path(Some(stale), &env).as_deref(), Some(mine.to_string_lossy().as_ref()));
        // Without a saved path, Program Files is the first usual spot.
        assert_eq!(resolve_path(None, &env).as_deref(), Some(pf_copy.to_string_lossy().as_ref()));
    }

    #[test]
    fn when_nothing_can_start_the_first_existing_copy_is_returned() {
        let b = Box5::new("nonestart");
        let broken = b.put(&b.pf.join("DS4Windows"), &[("DS4Windows.exe", ""), ("DS4Windows.dll", "")]);
        assert_eq!(resolve_path(None, &b.env()).as_deref(), Some(broken.to_string_lossy().as_ref()));
        assert!(launch_problem(std::path::Path::new("/nope/DS4Windows.exe"), &b.env()).is_some());
    }
}
