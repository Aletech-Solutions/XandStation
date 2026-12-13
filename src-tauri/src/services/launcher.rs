use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use tokio::process::Command;
use tokio::sync::Mutex;
use tokio::time::{timeout, Duration};
use uuid::Uuid;

use crate::domain::game::{Game, LaunchHistory, LaunchScript, ScriptType};
use crate::services::foreground;
use crate::services::template;

/// Resolved emulator launch info. Built in commands/launch.rs before calling
/// `spawn_game` when the game has an `emulator_profile_id`.
#[derive(Debug, Clone)]
pub struct EmulatorContext {
    /// Absolute path to the emulator executable.
    pub emulator_exe: String,
    /// Fully-expanded, properly-split argument vector ready for `cmd.args(...)`.
    pub args: Vec<String>,
    /// Optional working directory override (from the emulator profile).
    pub working_dir: Option<String>,
}

/// Returned immediately after a successful process spawn.
#[derive(Debug, Clone)]
pub struct SpawnedGame {
    pub history_id: String,
}

/// Per-game tracking info so the UI can kill the game even when the
/// originally-spawned PID is the wrapper / `cmd /C start` stub that has
/// long since exited. We always remember the executable basename so a
/// `taskkill /IM` fallback can target the *current* game process.
#[derive(Clone)]
pub struct RunningProcessInfo {
    pub pid: Option<u32>,
    pub exe_name: Option<String>,
}

/// Shared registry of currently-running games. Keyed by `game_id`.
/// Registered as Tauri state in `lib.rs`.
#[derive(Default, Clone)]
pub struct RunningProcesses {
    inner: Arc<Mutex<HashMap<String, RunningProcessInfo>>>,
}

impl RunningProcesses {
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert or update both PID and exe name. Either may be `None` —
    /// the watcher updates `pid` over time as wrappers hand off, while
    /// `exe_name` is set once at spawn and never changes.
    pub async fn upsert(&self, game_id: &str, pid: Option<u32>, exe_name: Option<String>) {
        let mut map = self.inner.lock().await;
        let entry = map
            .entry(game_id.to_string())
            .or_insert(RunningProcessInfo {
                pid: None,
                exe_name: None,
            });
        if pid.is_some() {
            entry.pid = pid;
        }
        if exe_name.is_some() {
            entry.exe_name = exe_name;
        }
    }

    /// Refresh just the PID for an already-tracked game. Used by the
    /// watcher to follow the real game across wrapper hand-offs.
    pub async fn set_pid(&self, game_id: &str, pid: u32) {
        let mut map = self.inner.lock().await;
        if let Some(entry) = map.get_mut(game_id) {
            entry.pid = Some(pid);
        }
    }

    pub async fn unregister(&self, game_id: &str) {
        let mut map = self.inner.lock().await;
        map.remove(game_id);
    }

    /// Ids of every game currently registered as running.
    pub async fn game_ids(&self) -> Vec<String> {
        let map = self.inner.lock().await;
        map.keys().cloned().collect()
    }

    pub async fn info_of(&self, game_id: &str) -> Option<RunningProcessInfo> {
        let map = self.inner.lock().await;
        map.get(game_id).cloned()
    }
}

/// Wait until the game's executable is no longer present in the OS
/// process list. Used after the direct `Child` exits to detect when
/// wrappers / UAC stubs have finally handed off and the real game is
/// also gone. While the real game is alive we keep its PID registered
/// in `running` so the Stop button kills the right process.
///
/// Strategy:
/// 1. Wait briefly so the real game has time to spawn after the
///    wrapper / `cmd /C start` exits.
/// 2. Look for a process matching `exe_name`. If we never see one
///    within the warmup window, give up — the game probably failed to
///    start or genuinely was a fast-exiting tool.
/// 3. Once seen, keep polling until two consecutive checks find
///    nothing, which debounces transient gaps (e.g. a level change
///    that respawns the same exe).
async fn watch_for_exe_exit(running: RunningProcesses, game_id: &str, exe_name: &str) {
    // Short initial delay so wrappers have time to fork the real game.
    tokio::time::sleep(Duration::from_secs(1)).await;

    // Up to ~10s of "never seen" before we bail. Without this a game
    // that legitimately ran-and-exited in under a second would hang the
    // Now Playing screen forever.
    let mut warmup_attempts = 10;
    let game_pid = loop {
        if let Some(pid) = find_pid_by_exe(exe_name).await {
            log_warn(format!(
                "watcher: locked onto {exe_name} pid={pid} (game_id={game_id})"
            ));
            break Some(pid);
        }
        warmup_attempts -= 1;
        if warmup_attempts == 0 {
            log_warn(format!(
                "watcher: never saw {exe_name} after warmup (game_id={game_id})"
            ));
            break None;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    };

    let Some(initial_pid) = game_pid else { return };
    running.set_pid(game_id, initial_pid).await;

    let mut consecutive_empty = 0u8;
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        match find_pid_by_exe(exe_name).await {
            Some(pid) => {
                consecutive_empty = 0;
                running.set_pid(game_id, pid).await;
            }
            None => {
                consecutive_empty += 1;
                // Two empty checks in a row (~4s of nothing) is enough
                // confidence that the game has truly closed.
                if consecutive_empty >= 2 {
                    log_warn(format!(
                        "watcher: {exe_name} gone for 2 checks, declaring exit (game_id={game_id})"
                    ));
                    return;
                }
            }
        }
    }
}

/// Best-effort PID lookup for the first process matching `exe_name`.
/// Uses `tasklist` on Windows and `pgrep` on Unix; returns None if the
/// query fails for any reason rather than blowing up the watcher loop.
async fn find_pid_by_exe(exe_name: &str) -> Option<u32> {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("tasklist");
        cmd.args([
            "/FI",
            &format!("IMAGENAME eq {exe_name}"),
            "/NH",
            "/FO",
            "CSV",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null());
        hide_window(&mut cmd);
        let output = cmd.output().await.ok()?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with("INFO:") {
                continue;
            }
            // CSV row: "Mara.exe","12345","Console","1","12,345 K"
            let fields: Vec<&str> = line.split(',').collect();
            if fields.len() >= 2 {
                let pid_str = fields[1].trim().trim_matches('"');
                if let Ok(pid) = pid_str.parse::<u32>() {
                    return Some(pid);
                }
            }
        }
        None
    }
    #[cfg(unix)]
    {
        let output = Command::new("pgrep")
            .args(["-x", exe_name])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .stdin(Stdio::null())
            .output()
            .await
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        stdout.lines().next()?.trim().parse::<u32>().ok()
    }
}

/// Force-terminate the game associated with `game_id`. Cascades through
/// kill strategies and returns success on the first one that takes:
///
/// 1. **Non-elevated PID kill** (with `/T` so the process tree dies
///    too). Works for direct .exe launches whose children are attached
///    to our spawned process.
/// 2. **Non-elevated image-name kill** (`taskkill /F /IM Mara.exe`).
///    Catches the wrapper-spawns-sibling case where our PID is long
///    gone but the real game lives under the same exe name.
/// 3. **Elevated image-name kill** (Windows-only). When the previous
///    steps fail with `Access denied`, the game itself is running with
///    higher privilege than XandStation (UAC-elevated, anti-cheat /
///    DRM protected, etc.). We retry the kill via `powershell
///    Start-Process -Verb RunAs`, which triggers a single UAC prompt
///    the user can accept to authorise the stop.
///
/// Idempotent: succeeds if there's nothing tracked or if every attempt
/// finds nothing to kill. Returns an error only when every kill path
/// failed for real reasons (e.g. user cancelled the UAC prompt).
pub async fn force_stop_game(running: &RunningProcesses, game_id: &str) -> Result<()> {
    let Some(info) = running.info_of(game_id).await else {
        return Ok(());
    };

    let mut last_error: Option<String> = None;
    let mut any_attempt = false;
    let mut access_denied_seen = false;

    if let Some(pid) = info.pid {
        any_attempt = true;
        match kill_by_pid(pid).await {
            Ok(KillOutcome::Killed) => {
                running.unregister(game_id).await;
                return Ok(());
            }
            Ok(KillOutcome::AlreadyGone) => {
                // PID was stale — fall through to image-name kill.
            }
            Err(e) => {
                let msg = e.to_string();
                if is_access_denied(&msg) {
                    access_denied_seen = true;
                }
                last_error = Some(format!("kill_by_pid({pid}): {msg}"));
            }
        }
    }

    if let Some(ref exe) = info.exe_name {
        any_attempt = true;
        match kill_by_image_name(exe).await {
            Ok(KillOutcome::Killed) => {
                running.unregister(game_id).await;
                return Ok(());
            }
            Ok(KillOutcome::AlreadyGone) => {
                // Both PID and image-name attempts found nothing to
                // kill — game has already exited naturally. Treat as
                // success so the UI can return to the dash.
                running.unregister(game_id).await;
                return Ok(());
            }
            Err(e) => {
                let msg = e.to_string();
                if is_access_denied(&msg) {
                    access_denied_seen = true;
                }
                last_error = Some(format!("kill_by_image_name({exe}): {msg}"));
            }
        }

        // Last-ditch: elevate via UAC. This is the only thing that
        // works when the game runs at a higher integrity level than
        // XandStation (admin-manifested games, anti-cheat, etc.).
        #[cfg(windows)]
        if access_denied_seen {
            match elevated_kill_by_image_name(exe).await {
                Ok(KillOutcome::Killed) | Ok(KillOutcome::AlreadyGone) => {
                    running.unregister(game_id).await;
                    return Ok(());
                }
                Err(e) => {
                    last_error =
                        Some(format!("elevated_kill_by_image_name({exe}): {e}"));
                }
            }
        }
    }

    #[cfg(not(windows))]
    let _ = access_denied_seen;

    if !any_attempt {
        // No PID, no exe name — we have no way to kill this. Treat as
        // already-stopped rather than erroring.
        running.unregister(game_id).await;
        return Ok(());
    }

    // Every attempt produced real errors (e.g. user cancelled the UAC
    // prompt). Bubble up so the UI can surface a clear message.
    Err(anyhow!(
        "Failed to stop game: {}",
        last_error.unwrap_or_else(|| "unknown error".to_string())
    ))
}

#[cfg(windows)]
fn is_access_denied(message: &str) -> bool {
    let m = message.to_lowercase();
    // English Windows: "Access is denied."
    // Portuguese:      "Acesso negado."
    // Spanish:         "Acceso denegado."
    // French:          "Accès refusé."
    // German:          "Zugriff verweigert."
    m.contains("access is denied")
        || m.contains("access denied")
        || m.contains("acesso negado")
        || m.contains("acceso denegado")
        || m.contains("accès refusé")
        || m.contains("acces refuse")
        || m.contains("zugriff verweigert")
        || m.contains("(exit some(128))") // taskkill access-denied exit code
        || m.contains("exit some(5)")     // raw windows error 5
}

#[cfg(not(windows))]
fn is_access_denied(_message: &str) -> bool {
    false
}

#[derive(Debug)]
enum KillOutcome {
    /// `taskkill` / `kill` reported success — the process was killed.
    Killed,
    /// The target process didn't exist (PID gone, no matching image).
    /// Treat as success at the caller level only when we've already
    /// exhausted all kill strategies.
    AlreadyGone,
}

/// Kill the given PID and its child tree. Returns `AlreadyGone` if the
/// PID was no longer present in the OS process table; returns Err only
/// for unexpected failures (e.g. access denied, taskkill missing).
async fn kill_by_pid(pid: u32) -> Result<KillOutcome> {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/F", "/T", "/PID", &pid.to_string()])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(Stdio::null());
        hide_window(&mut cmd);
        let output = cmd
            .output()
            .await
            .with_context(|| format!("Failed to invoke taskkill for PID {pid}"))?;

        if output.status.success() {
            return Ok(KillOutcome::Killed);
        }

        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let combined = format!("{stdout}{stderr}").trim().to_string();

        // Windows taskkill reports "process not found" / 128 when PID
        // is gone. Distinguish that from real errors like access denied.
        if is_not_found_error(&combined) {
            return Ok(KillOutcome::AlreadyGone);
        }

        log_warn(format!(
            "taskkill /PID {pid} failed: {} (exit {:?})",
            combined,
            output.status.code()
        ));
        return Err(anyhow!(
            "taskkill /PID {pid} failed: {} (exit {:?})",
            combined,
            output.status.code()
        ));
    }
    #[cfg(unix)]
    {
        let status = Command::new("kill")
            .arg("-TERM")
            .arg(pid.to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .stdin(Stdio::null())
            .status()
            .await
            .with_context(|| format!("Failed to invoke kill for PID {pid}"))?;
        if status.success() {
            Ok(KillOutcome::Killed)
        } else {
            // `kill` returns 1 when the process is gone — we can't
            // distinguish that from other errors without parsing stderr,
            // so treat any non-zero as "already gone" on Unix and rely
            // on the image-name fallback for real failures.
            Ok(KillOutcome::AlreadyGone)
        }
    }
}

/// Kill every process matching `exe_name`. Used as a fallback when the
/// originally-spawned PID is stale (wrappers, UAC stubs).
async fn kill_by_image_name(exe_name: &str) -> Result<KillOutcome> {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/F", "/T", "/IM", exe_name])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(Stdio::null());
        hide_window(&mut cmd);
        let output = cmd
            .output()
            .await
            .with_context(|| format!("Failed to invoke taskkill /IM {exe_name}"))?;

        if output.status.success() {
            return Ok(KillOutcome::Killed);
        }

        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let combined = format!("{stdout}{stderr}").trim().to_string();

        if is_not_found_error(&combined) {
            return Ok(KillOutcome::AlreadyGone);
        }

        log_warn(format!(
            "taskkill /IM {exe_name} failed: {} (exit {:?})",
            combined,
            output.status.code()
        ));
        Err(anyhow!(
            "taskkill /IM {exe_name} failed: {} (exit {:?})",
            combined,
            output.status.code()
        ))
    }
    #[cfg(unix)]
    {
        let status = Command::new("pkill")
            .arg("-TERM")
            .arg("-x")
            .arg(exe_name)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .stdin(Stdio::null())
            .status()
            .await
            .with_context(|| format!("Failed to invoke pkill for {exe_name}"))?;
        // pkill exits 1 when no process matched; treat that as
        // "already gone".
        match status.code() {
            Some(0) => Ok(KillOutcome::Killed),
            Some(1) => Ok(KillOutcome::AlreadyGone),
            other => Err(anyhow!("pkill {exe_name} failed (exit {:?})", other)),
        }
    }
}

/// Last-resort kill that runs `taskkill /F /T /IM <exe>` via an
/// **elevated** PowerShell shim. Triggers a UAC prompt the user must
/// accept; once they do, the elevated taskkill can stop processes
/// running at higher integrity than XandStation itself.
///
/// We use `Start-Process -Verb RunAs -Wait -PassThru` so PowerShell:
///   - shows the consent dialog (`-Verb RunAs`),
///   - waits for the elevated taskkill to finish (`-Wait`),
///   - lets us read its exit code (`-PassThru` → `$p.ExitCode`).
///
/// Exit codes:
///   - 0    → success
///   - 1223 → user cancelled the UAC prompt
///   - 128  → no matching process (treat as already-gone)
///   - else → propagate as error
#[cfg(windows)]
async fn elevated_kill_by_image_name(exe_name: &str) -> Result<KillOutcome> {
    // Sanitize: only allow image names made of safe filename chars to
    // avoid PowerShell argument injection if a malicious metadata
    // provider somehow got an exe name into our DB. Game exe names in
    // practice are always plain ASCII filenames.
    if !exe_name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+' | '~' | ' '))
    {
        return Err(anyhow!(
            "Refusing to elevate-kill exe name with unusual characters: {exe_name}"
        ));
    }

    let script = format!(
        "$p = Start-Process -FilePath taskkill -ArgumentList '/F','/T','/IM','{exe_name}' \
         -Verb RunAs -Wait -PassThru -WindowStyle Hidden; exit $p.ExitCode"
    );

    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    hide_window(&mut cmd);
    let output = cmd
        .output()
        .await
        .with_context(|| format!("Failed to invoke elevated taskkill for {exe_name}"))?;

    match output.status.code() {
        Some(0) => Ok(KillOutcome::Killed),
        Some(128) => Ok(KillOutcome::AlreadyGone),
        Some(1223) => Err(anyhow!(
            "Stop game cancelled — administrator permission was not granted"
        )),
        other => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            let combined = format!("{stdout}{stderr}").trim().to_string();
            log_warn(format!(
                "elevated taskkill /IM {exe_name} failed: {combined} (exit {:?})",
                other
            ));
            Err(anyhow!(
                "Elevated taskkill failed: {combined} (exit {:?})",
                other
            ))
        }
    }
}

#[cfg(windows)]
fn is_not_found_error(message: &str) -> bool {
    let m = message.to_lowercase();
    m.contains("not found")
        || m.contains("no running")
        || m.contains("not running")
        || m.contains("not match")
}

#[inline]
fn log_warn(msg: String) {
    // Lightweight stderr logging; we don't pull in `tracing` just for this.
    eprintln!("[xandstation] {msg}");
}

/// Full result assembled after the game exits (used in background task).
#[derive(Debug, Clone)]
pub struct LaunchResult {
    pub history: LaunchHistory,
    pub success: bool,
}

/// Spawn the game process (with pre-scripts), return right away.
/// A background tokio task waits for the game to exit, runs post-scripts,
/// and calls `on_exit` with the completed `LaunchResult`.
///
/// The spawned child's PID is registered in `running` so the UI can
/// later request a force-stop via [`force_stop_game`].
///
/// **Wrapper / UAC handling**: many real-world game executables are
/// wrappers (Steam shims, anti-cheat bootstrappers, the Windows UAC
/// `cmd /C start` fallback we use ourselves) that fork the actual game
/// and immediately exit. If we just trust `Child::wait()`, the UI sees
/// "exited" within milliseconds even though the game is still loading.
/// To handle that, after the direct child exits we keep polling the OS
/// process table for the original executable's basename and only call
/// `on_exit` once the real game is gone for several seconds in a row.
/// While polling we also keep `running` updated with the real game's
/// PID so the Stop button still works.
pub async fn spawn_game<F, Fut>(
    game: &Game,
    scripts: &[LaunchScript],
    running: RunningProcesses,
    emulator_ctx: Option<EmulatorContext>,
    on_exit: F,
) -> Result<SpawnedGame>
where
    F: FnOnce(LaunchResult) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send,
{
    let history_id = Uuid::new_v4().to_string();
    let started_at = Utc::now();
    let mut pre_log = String::new();

    // Run pre-launch scripts synchronously before handing off
    let pre_scripts: Vec<&LaunchScript> = scripts
        .iter()
        .filter(|s| s.script_type == ScriptType::PreLaunch)
        .collect();

    for script in &pre_scripts {
        match run_script(script).await {
            Ok(output) => pre_log.push_str(&format!("[{}] OK\n{}\n", script.name, output)),
            Err(e) => pre_log.push_str(&format!("[{}] ERROR: {}\n", script.name, e)),
        }
    }

    // Resolve the actual executable path. For emulated games this is the
    // emulator binary; for native games it is game.executable_path.
    let (resolved_exe, exe_basename, child) = if let Some(ref ctx) = emulator_ctx {
        let exe = ctx.emulator_exe.trim();
        if exe.is_empty() {
            return Err(anyhow!(
                "Emulator executable could not be resolved for '{}'. \
                 Check the emulator profile configuration.",
                game.title
            ));
        }
        if !Path::new(exe).exists() {
            return Err(anyhow!(
                "Emulator executable not found at '{}'. \
                 Verify the emulator is installed at the configured path.",
                exe
            ));
        }
        let basename = Path::new(exe)
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_string());

        let mut cmd = build_emulated_game_command(ctx);
        let c = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                return Err(anyhow::Error::new(e).context(format!(
                    "Failed to launch '{}' via emulator '{}'",
                    game.title, exe
                )));
            }
        };
        (exe.to_string(), basename, c)
    } else {
        // Native PC game path
        let exe_trimmed = game.executable_path.trim();
        if exe_trimmed.is_empty() {
            return Err(anyhow!(
                "No executable path is configured for '{}'. Edit the game to set its executable.",
                game.title
            ));
        }
        if !Path::new(exe_trimmed).exists() {
            return Err(anyhow!(
                "Executable not found at '{}'. Check the path in the game's configuration.",
                exe_trimmed
            ));
        }

        // Script files (.bat, .cmd, .sh) are interpreted by a shell and are
        // never visible in the OS process table under their own name. Using
        // the script filename as the watched exe would cause the watcher to
        // exhaust its warmup immediately and unregister the game far too
        // early, making the already-running guard ineffective.  We set
        // basename to None so no exe-name watcher is spawned; lifetime is
        // tracked purely by child.wait() (the shell that runs the script).
        let basename = if is_script_file(exe_trimmed) {
            None
        } else {
            Path::new(exe_trimmed)
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.to_string())
        };

        let mut cmd = build_game_command(game);
        let c = match cmd.spawn() {
            Ok(c) => c,
            Err(e) if needs_elevation_fallback(&e) => {
                let mut shell = build_shell_launch_command(game);
                shell.spawn().with_context(|| {
                    format!(
                        "Failed to launch '{}' at '{}' even via shell fallback",
                        game.title, exe_trimmed
                    )
                })?
            }
            Err(e) => {
                return Err(anyhow::Error::new(e).context(format!(
                    "Failed to launch '{}' at '{}'",
                    game.title, exe_trimmed
                )));
            }
        };
        (exe_trimmed.to_string(), basename, c)
    };
    let _ = resolved_exe; // used for error messages above

    // Collect post-exit scripts info we'll need inside the task
    let post_scripts: Vec<LaunchScript> = scripts
        .iter()
        .filter(|s| s.script_type == ScriptType::PostExit)
        .cloned()
        .collect();

    let history_id_clone = history_id.clone();
    let game_id = game.id.clone();
    let pre_log_owned = if pre_log.is_empty() { None } else { Some(pre_log) };

    // Register both the child's PID and the executable's basename so
    // the UI can later request a force-stop. The exe name is used as a
    // fallback when the PID is stale (wrappers / UAC `cmd /C start`
    // stubs that exit before the real game). We always register at
    // least the exe name so Stop has something to work with.
    let initial_pid = child.id();
    running
        .upsert(&game_id, initial_pid, exe_basename.clone())
        .await;
    super::return_to_ui::set_game_running(true);

    // Start the three-phase monitor: foreground the game, hide launcher
    // consoles, and auto-dismiss post-exit dialogs (e.g. "Revert changes").
    if let Some(pid) = initial_pid {
        foreground::monitor_descendants(pid, emulator_ctx.is_some());
    }

    let running_for_task = running.clone();
    let game_id_for_unregister = game_id.clone();

    // Background task: wait for game exit then invoke the callback.
    //
    // We run two checks in parallel:
    //  - `child.wait()` to capture an exit code for history.
    //  - `watch_for_exe_exit` polling the OS process table by exe name,
    //    which keeps the registered PID fresh even while a wrapper is
    //    still alive *and* detects the case where the wrapper exits
    //    early but spawns the real game as a sibling. The watcher's
    //    "exe is gone" signal is the source of truth for "the user is
    //    done playing".
    let is_script = is_script_file(&game.executable_path);
    let script_dir = if is_script {
        Path::new(&game.executable_path)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
    } else {
        None
    };

    tokio::spawn(async move {
        let watcher_running = running_for_task.clone();
        let watcher_game_id = game_id_for_unregister.clone();
        let watcher_exe = exe_basename.clone();
        let is_script_game = is_script;
        let script_game_dir = script_dir;
        let watcher_handle = tokio::spawn(async move {
            if let Some(name) = watcher_exe {
                watch_for_exe_exit(watcher_running, &watcher_game_id, &name).await;
            }
        });

        let mut child = child;
        let (exit_code, error_message) = match child.wait().await {
            Ok(status) => (Some(status.code().unwrap_or(-1) as i64), None),
            Err(e) => (None, Some(e.to_string())),
        };

        // For script games (.bat/.sh), the shell exits almost instantly
        // after launching the real game. Discover the actual game process
        // by scanning the script's directory for newly-running executables
        // and watch that process until it exits.
        if is_script_game {
            if let Some(ref dir) = script_game_dir {
                if let Some(discovered) =
                    discover_game_process_from_dir(dir).await
                {
                    log_warn(format!(
                        "script-watcher: discovered '{}' pid={} in {} (game_id={})",
                        discovered.exe_name, discovered.pid,
                        dir, game_id_for_unregister
                    ));
                    running_for_task
                        .upsert(
                            &game_id_for_unregister,
                            Some(discovered.pid),
                            Some(discovered.exe_name.clone()),
                        )
                        .await;
                    watch_for_exe_exit(
                        running_for_task.clone(),
                        &game_id_for_unregister,
                        &discovered.exe_name,
                    )
                    .await;
                }
            }
        }

        // Wait for the watcher to confirm the real game executable is
        // gone (or to give up if it never appeared). For direct .exe
        // launches the watcher has usually already finished by now;
        // for wrappers this is what keeps the Now Playing screen up.
        let _ = watcher_handle.await;

        // Always drop the PID registration once the process exits, even
        // if it was killed externally — keeps the running-games map in
        // sync with reality.
        running_for_task.unregister(&game_id_for_unregister).await;
        super::return_to_ui::set_game_running(false);

        let ended_at = Utc::now();
        let elapsed_secs = (ended_at - started_at).num_seconds();
        let mut post_log = String::new();

        let had_error = error_message.is_some();
        for script in &post_scripts {
            if had_error && !script.run_on_error {
                continue;
            }
            match run_script(script).await {
                Ok(out) => post_log.push_str(&format!("[{}] OK\n{}\n", script.name, out)),
                Err(e) => post_log.push_str(&format!("[{}] ERROR: {}\n", script.name, e)),
            }
        }

        let success = error_message.is_none() && exit_code.unwrap_or(0) == 0;
        let history = LaunchHistory {
            id: history_id_clone,
            game_id,
            started_at,
            ended_at: Some(ended_at),
            exit_code,
            pre_script_log: pre_log_owned,
            post_script_log: if post_log.is_empty() { None } else { Some(post_log) },
            error_message,
        };

        let result = LaunchResult {
            history,
            success,
        };

        // Notify the caller (saves to DB and emits Tauri event)
        on_exit(result).await;
        let _ = elapsed_secs; // used above via started_at
    });

    Ok(SpawnedGame { history_id })
}

fn build_emulated_game_command(ctx: &EmulatorContext) -> Command {
    let mut cmd = Command::new(&ctx.emulator_exe);
    cmd.args(&ctx.args);
    if let Some(ref cwd) = ctx.working_dir {
        cmd.current_dir(cwd);
    }

    let is_dotnet_emu = is_dotnet_emulator(&ctx.emulator_exe);

    if is_dotnet_emu {
        // .NET/Avalonia emulators (Ryujinx, Yuzu) crash when spawned with
        // DETACHED_PROCESS because the .NET runtime host expects valid
        // standard handles during startup. Use CREATE_NEW_PROCESS_GROUP
        // only and let stdout/stderr inherit so the runtime stays healthy.
        cmd.stdin(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.as_std_mut().creation_flags(0x0000_0200);
        }
    } else {
        cmd.stdout(Stdio::null())
            .stderr(Stdio::null())
            .stdin(Stdio::null());
        // DETACHED_PROCESS = 0x00000008 — the emulator gets its own
        // process group. Prevents some emulators that re-launch themselves
        // from making child.wait() + the watcher declare the game "exited"
        // far too early.
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.as_std_mut().creation_flags(0x0000_0008);
        }
    }

    cmd
}

/// Returns true if the emulator executable looks like a .NET/Avalonia app
/// that needs relaxed process creation flags.
fn is_dotnet_emulator(exe_path: &str) -> bool {
    let name = std::path::Path::new(exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    matches!(name.as_str(), "ryujinx" | "ryujinx.ava" | "yuzu")
}

/// Build the game's launch command so it behaves as close as possible
/// to a Windows Explorer double-click on the .exe icon.
///
/// Three things matter here for cracked / DRM-protected / Unity / UE
/// games (any title that loads sibling DLLs or assets relative to cwd):
///
/// 1. **Working directory defaults to the executable's parent.** Explorer
///    sets cwd to the .exe's folder when you double-click; if we leave
///    cwd inherited from XandStation, crack loaders fail with
///    `ERROR_FILE_NOT_FOUND` (Win32 code 2) because `steam_api.dll` /
///    crack DLL / config files aren't found.
/// 2. **Quote-aware argument tokenisation** so paths with spaces in
///    `launch_arguments` survive intact instead of being broken up by
///    `split_whitespace`.
/// 3. **Detached stdio + DETACHED_PROCESS** on Windows so the game gets
///    a fresh, console-less environment instead of inheriting any
///    handles from XandStation. Mirrors how Explorer launches a GUI app.
fn build_game_command(game: &Game) -> Command {
    let mut cmd = Command::new(&game.executable_path);

    if let Some(args) = &game.launch_arguments {
        if !args.trim().is_empty() {
            for arg in template::tokenize(args) {
                cmd.arg(arg);
            }
        }
    }

    let cwd = resolve_working_directory(game);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }

    cmd.stdout(Stdio::null())
        .stderr(Stdio::null())
        .stdin(Stdio::null());

    // DETACHED_PROCESS = 0x00000008 → no inherited console, matching
    // how Explorer spawns a double-clicked GUI executable. Console
    // games (rare) get their own console allocated by the OS as needed.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.as_std_mut().creation_flags(0x0000_0008);
    }

    cmd
}

/// Working-directory resolution that mirrors Windows Explorer's
/// behaviour for a double-clicked icon.  Order of precedence:
///   1. Explicit `working_directory` configured on the game.
///   2. `install_directory` configured on the game.
///   3. The .exe's own parent directory.  This is the critical
///      fallback that makes cracked / DRM-stripped builds work — they
///      almost always look for sibling DLLs / config files relative
///      to cwd and would otherwise see XandStation's cwd instead.
fn resolve_working_directory(game: &Game) -> Option<String> {
    if let Some(wd) = game.working_directory.as_deref() {
        let trimmed = wd.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Some(id) = game.install_directory.as_deref() {
        let trimmed = id.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    Path::new(&game.executable_path)
        .parent()
        .map(|p| p.to_string_lossy().to_string())
}

/// True when a spawn error indicates the OS refused to launch the binary
/// because elevation (UAC) is required. Currently Windows-only; on other
/// platforms this always returns false.
fn needs_elevation_fallback(err: &std::io::Error) -> bool {
    if !cfg!(windows) {
        return false;
    }
    // ERROR_ELEVATION_REQUIRED == 740
    err.raw_os_error() == Some(740)
}

/// Build a `cmd /C start` command that uses ShellExecute under the hood
/// so Windows can show a UAC prompt for elevated games. Note: because the
/// outer `cmd.exe` exits as soon as the game has been handed off, we cannot
/// accurately track the game's lifetime; play time will be ~0s for these.
fn build_shell_launch_command(game: &Game) -> Command {
    let mut cmd = Command::new("cmd");
    cmd.arg("/C").arg("start").arg(""); // empty window title is required when path has spaces

    // Working directory hint via /D so `start` doesn't change global cwd.
    // Same precedence as direct CreateProcess: explicit cwd → install dir
    // → exe's parent. Critical for cracked games that look for sibling
    // DLLs relative to cwd.
    if let Some(cwd) = resolve_working_directory(game) {
        cmd.arg("/D").arg(cwd);
    }

    cmd.arg(&game.executable_path);

    if let Some(args) = &game.launch_arguments {
        if !args.trim().is_empty() {
            for arg in template::tokenize(args) {
                cmd.arg(arg);
            }
        }
    }

    cmd.stdout(Stdio::null())
        .stderr(Stdio::null())
        .stdin(Stdio::null());
    // The wrapper cmd.exe itself shouldn't flash a console window.
    hide_window(&mut cmd);
    cmd
}

/// Suppress the brief console-window flash that Windows shows when a
/// child process (tasklist, taskkill, powershell) is spawned without an
/// explicit creation flag. `CREATE_NO_WINDOW = 0x0800_0000` tells the
/// kernel not to allocate a console for the new process at all.
#[cfg(windows)]
fn hide_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    cmd.as_std_mut().creation_flags(0x0800_0000);
}

/// No-op on non-Windows platforms.
#[cfg(not(windows))]
#[allow(dead_code)]
fn hide_window(_cmd: &mut Command) {}

/// Info about a process discovered after a launcher script exits.
struct DiscoveredProcess {
    pid: u32,
    exe_name: String,
}

/// After a launcher script (.bat/.sh) exits, scan the OS process table for an
/// executable running from `dir`. Typical pattern: the .bat does `start Game.exe`
/// and immediately exits; we need to find `Game.exe` so we can watch it.
///
/// Strategy: poll up to ~15 s (games need a moment to appear in the process table).
/// Look for any .exe whose full path lives inside `dir`. Return the first match
/// that isn't a known shell process (cmd.exe, powershell.exe, conhost.exe).
async fn discover_game_process_from_dir(dir: &str) -> Option<DiscoveredProcess> {
    let dir_lower = dir.to_lowercase().replace('/', "\\");

    for attempt in 0..15 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }

        if let Some(found) = scan_processes_in_dir(&dir_lower).await {
            return Some(found);
        }
    }

    log_warn(format!(
        "script-watcher: no game process found in '{}' after 15 s",
        dir
    ));
    None
}

/// Single scan of the process table looking for an executable whose path
/// starts with `dir_lower` (already lowercased with backslash separators).
/// The directory must end with a separator to avoid partial-name matches.
async fn scan_processes_in_dir(dir_lower: &str) -> Option<DiscoveredProcess> {
    // Ensure the directory ends with a separator so "C:\Games\Foo" doesn't
    // accidentally match "C:\Games\FooDeluxe\bar.exe".
    let dir_prefix = if dir_lower.ends_with('\\') || dir_lower.ends_with('/') {
        dir_lower.to_string()
    } else {
        format!("{dir_lower}\\")
    };

    #[cfg(windows)]
    {
        // Use PowerShell's Get-CimInstance (modern replacement for WMIC) to
        // get PID + full executable path. Tab-separated output avoids issues
        // with commas in file paths.
        let ps_script = r#"Get-CimInstance Win32_Process -Property ProcessId,ExecutablePath | Where-Object { $_.ExecutablePath } | ForEach-Object { "$($_.ProcessId)`t$($_.ExecutablePath)" }"#;
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", ps_script])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .stdin(Stdio::null());
        hide_window(&mut cmd);

        let output = cmd.output().await.ok()?;
        let stdout = String::from_utf8_lossy(&output.stdout);

        let shell_names: &[&str] = &[
            "cmd.exe",
            "powershell.exe",
            "pwsh.exe",
            "conhost.exe",
            "explorer.exe",
            "rundll32.exe",
        ];

        for line in stdout.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            // Tab-separated: PID\tExecutablePath
            let mut parts = line.splitn(2, '\t');
            let pid_str = parts.next()?.trim();
            let exe_path = parts.next()?.trim();

            let exe_path_lower = exe_path.to_lowercase().replace('/', "\\");
            if !exe_path_lower.starts_with(&dir_prefix) {
                continue;
            }

            let exe_name = Path::new(exe_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");

            if exe_name.is_empty() {
                continue;
            }
            if shell_names
                .iter()
                .any(|s| s.eq_ignore_ascii_case(exe_name))
            {
                continue;
            }

            if let Ok(pid) = pid_str.parse::<u32>() {
                return Some(DiscoveredProcess {
                    pid,
                    exe_name: exe_name.to_string(),
                });
            }
        }
        None
    }

    #[cfg(unix)]
    {
        let output = Command::new("ps")
            .args(["-eo", "pid,args"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .stdin(Stdio::null())
            .output()
            .await
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let dir_prefix_unix = dir_lower.replace('\\', "/");
        for line in stdout.lines().skip(1) {
            let parts: Vec<&str> = line.trim().splitn(2, char::is_whitespace).collect();
            if parts.len() < 2 {
                continue;
            }
            let comm_lower = parts[1].trim().to_lowercase();
            if comm_lower.starts_with(&dir_prefix_unix) {
                let pid: u32 = parts[0].trim().parse().ok()?;
                let exe_name = Path::new(parts[1].trim().split_whitespace().next().unwrap_or(""))
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();
                if !exe_name.is_empty() {
                    return Some(DiscoveredProcess { pid, exe_name });
                }
            }
        }
        None
    }
}

/// Returns true for file extensions that are interpreted by a shell rather
/// than being a standalone executable image. Such files are never visible in
/// the OS process table under their own basename, so we must not try to watch
/// them by name — the watcher would give up immediately and falsely unregister
/// the game as "stopped".
fn is_script_file(path: &str) -> bool {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(ext.as_str(), "bat" | "cmd" | "sh" | "ps1")
}

async fn run_script(script: &LaunchScript) -> Result<String> {
    let mut args: Vec<String> = vec![];
    if let Some(script_args) = &script.arguments {
        args.extend(script_args.split_whitespace().map(String::from));
    }

    let mut cmd = Command::new(&script.command);
    cmd.args(&args);
    if let Some(cwd) = &script.working_directory {
        cmd.current_dir(cwd);
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let output = timeout(Duration::from_secs(60), async {
        cmd.output().await.context("Script execution failed")
    })
    .await
    .context("Script timed out after 60 seconds")??;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    let combined = format!("{}{}", stdout, stderr).trim().to_string();

    if !output.status.success() {
        return Err(anyhow::anyhow!(
            "Script exited with code {:?}: {}",
            output.status.code(),
            combined
        ));
    }
    Ok(combined)
}
