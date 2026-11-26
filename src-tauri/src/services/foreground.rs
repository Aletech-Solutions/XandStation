//! Descendant-process window monitor.
//!
//! After a game (or its `.bat` / script launcher) is spawned, this
//! module runs a background tokio task that manages every window owned
//! by the spawned process and all of its descendants through three
//! phases:
//!
//! **Phase A – Foreground (warmup)**
//!   Poll until the first titled, owner-less, visible window appears in
//!   the descendant tree. Force it to the foreground (AttachThreadInput
//!   trick) and record its owning PID as `game_pid`.  While searching,
//!   hide any `ConsoleWindowClass` windows so the `.bat` terminal never
//!   flashes on screen.
//!
//! **Phase B – In-game**
//!   Poll every 500 ms while `game_pid` is alive. Each poll hides any
//!   `ConsoleWindowClass` window owned by a descendant *other than*
//!   `game_pid` (keeps hiding the launcher console even if it respawns).
//!
//! **Phase C – Post-exit cleanup (up to 60 s)**
//!   Once `game_pid` is gone, poll for remaining top-level descendant
//!   windows whose class is `#32770` (dialog box) or `ConsoleWindowClass`
//!   and post `WM_CLOSE` to them.  This silently dismisses the
//!   "Revert changes" VBS popup (and similar) without user interaction.
//!   Stops when the whole descendant tree is empty or 60 s elapsed.
//!
//! **UIPI caveat**: Windows UIPI blocks `ShowWindow` / `PostMessage`
//! from low-integrity callers to elevated targets. If the `.bat` runs
//! an elevated `cmd.exe` (the "Administrador" terminal), the hide /
//! close calls will silently no-op for that window.  The fix works fully
//! when XandStation and the scripts share the same integrity level.

use std::time::{Duration, Instant};

#[cfg(windows)]
use std::collections::{HashMap, HashSet};

/// Duration of the launch splash (kept in sync with the frontend store value
/// of 15 000 ms in `launchGame`). When the splash ends the frontend also calls
/// `focus_running_game`, so this only has to be roughly right. Phase-A retries for emulated games keep going past this
/// mark so the emulator window "wins" the moment alwaysOnTop drops.
#[cfg(windows)]
const SPLASH_DURATION_MS: u64 = 15_000;

#[cfg(windows)]
use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, RECT, TRUE, WPARAM};
#[cfg(windows)]
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
    TH32CS_SNAPPROCESS,
};
#[cfg(windows)]
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId,
};
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::SetActiveWindow;
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetClassNameW, GetForegroundWindow, GetWindow, GetWindowRect,
    GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
    SetForegroundWindow, ShowWindow, GW_OWNER, SW_HIDE, SW_MINIMIZE, SW_RESTORE,
    SW_SHOW, WM_CLOSE,
};

// ---------------------------------------------------------------------------
// Public entry point
// ---------------------------------------------------------------------------

/// Spawn the three-phase background monitor for `root_pid` and all of
/// its descendants. Safe to call on any OS; a no-op outside Windows.
///
/// `is_emulated` adjusts Phase A behaviour: emulators open their main
/// window immediately (no native-game "windowed flash"), so we skip the
/// 6 s pre-delay and instead start polling right away while retrying
/// `force_foreground` until the emulator window actually owns the
/// foreground — including through the period where the launch splash holds
/// `alwaysOnTop`.
pub fn monitor_descendants(root_pid: u32, is_emulated: bool) {
    #[cfg(windows)]
    {
        tokio::spawn(async move {
            phase_a_foreground(root_pid, is_emulated).await;
        });
    }
    #[cfg(not(windows))]
    let _ = (root_pid, is_emulated);
}

// ---------------------------------------------------------------------------
// Phase A
// ---------------------------------------------------------------------------

#[cfg(windows)]
async fn phase_a_foreground(root_pid: u32, is_emulated: bool) {
    if is_emulated {
        // Emulators open their own main window immediately — we don't
        // need to hide a "windowed flash". Start polling after a brief
        // grace period (300 ms) so the emulator process has time to
        // create its first window.
        //
        // We keep retrying `force_foreground` on every poll because the
        // XandStation splash holds `alwaysOnTop` for 7 s and will
        // silently win any `SetForegroundWindow` race while it is up.
        // By polling continuously we guarantee we take the foreground
        // the instant alwaysOnTop drops (~7 s wallclock).
        //
        // Total polling budget: up to ~20 s (40 × 500 ms) after the
        // grace period, past the 15 s splash.
        tokio::time::sleep(Duration::from_millis(300)).await;

        let start = Instant::now();
        let mut game_pid_opt: Option<u32> = None;

        for _ in 0..40 {
            let pids = descendant_pids(root_pid);
            if pids.is_empty() {
                return;
            }

            hide_console_windows(&pids, None);

            // Check for the game window in a dedicated block so HWND (non-Send)
        // is dropped before the .await below.
        let (found_pid, should_advance) = {
            if let Some((hwnd, game_pid)) = find_game_window(&pids) {
                force_foreground(hwnd);
                game_pid_opt = Some(game_pid);

                let elapsed = start.elapsed().as_millis() as u64;
                let is_foreground = unsafe { GetForegroundWindow() == hwnd };
                let advance = elapsed >= SPLASH_DURATION_MS && is_foreground;
                (Some(game_pid), advance)
            } else {
                (None, false)
            }
        };
        // HWND is dropped here — safe to .await below.

        if should_advance {
            if let Some(gp) = found_pid {
                phase_b_in_game(root_pid, gp, true).await;
            }
            return;
        }
        let _ = found_pid;

            tokio::time::sleep(Duration::from_millis(500)).await;
        }

        // Ran out of retries — enter phase_b with whatever PID we found.
        if let Some(gp) = game_pid_opt {
            phase_b_in_game(root_pid, gp, true).await;
        } else {
            phase_c_post_exit(root_pid).await;
        }
    } else {
        // Native-game path (original behaviour).
        //
        // The frontend shows a 7-second branded splash with the XandStation
        // window pinned alwaysOnTop while a game launches.  We deliberately
        // hold off on foregrounding the game until just before that splash
        // dismisses so that:
        //   1. The brief "windowed mode flash" most games go through during
        //      startup is hidden behind the splash, not yanked to the top.
        //   2. The moment alwaysOnTop releases, the game is already the
        //      foreground window so the cut-over is instantaneous.
        // 6000 ms gives the SetForegroundWindow / ShowWindow calls ~1 s to
        // settle before the splash fades out at 7000 ms.
        tokio::time::sleep(Duration::from_millis(6000)).await;

        // Up to ~20 s of polling for the main game window.
        for _ in 0..40 {
            let pids = descendant_pids(root_pid);
            if pids.is_empty() {
                return; // whole tree already gone
            }

            // Hide console windows opportunistically while we wait.
            hide_console_windows(&pids, None);

            if let Some((hwnd, game_pid)) = find_game_window(&pids) {
                force_foreground(hwnd);
                phase_b_in_game(root_pid, game_pid, false).await;
                return;
            }

            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        // Never found a game window — still run post-exit cleanup in case
        // the script spawned popups without a visible game window.
        phase_c_post_exit(root_pid).await;
    }
}

// ---------------------------------------------------------------------------
// Phase B
// ---------------------------------------------------------------------------

#[cfg(windows)]
async fn phase_b_in_game(root_pid: u32, game_pid: u32, is_emulated: bool) {
    // For emulated games: keep re-asserting the foreground for the first
    // 3 s after Phase B starts. This covers the brief window between when
    // we enter Phase B (after the splash guard passes) and when the OS
    // fully hands over focus after alwaysOnTop drops.
    let phase_b_start = Instant::now();
    const EMULATED_REFOCUS_BUDGET: u64 = 3_000;

    loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if !pid_is_alive(game_pid) {
            break;
        }
        let pids = descendant_pids(root_pid);
        // Hide any console windows that are NOT the game's own process.
        hide_console_windows(&pids, Some(game_pid));

        // For emulated games, keep trying to foreground during the initial
        // settle period. We scope the HWND look-up tightly so the non-Send
        // HWND is dropped before we .await at the top of the loop.
        if is_emulated && (phase_b_start.elapsed().as_millis() as u64) < EMULATED_REFOCUS_BUDGET {
            let needs_focus = {
                if let Some((hwnd, _)) = find_game_window(&pids) {
                    let is_fg = unsafe { GetForegroundWindow() == hwnd };
                    if !is_fg {
                        force_foreground(hwnd);
                    }
                    false // force_foreground called; nothing else to do
                } else {
                    false
                }
            };
            let _ = needs_focus;
        }
    }
    phase_c_post_exit(root_pid).await;
}

// ---------------------------------------------------------------------------
// Phase C
// ---------------------------------------------------------------------------

#[cfg(windows)]
async fn phase_c_post_exit(root_pid: u32) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if Instant::now() >= deadline {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        let pids = descendant_pids(root_pid);
        if pids.len() <= 1 && pids.contains(&root_pid) {
            // Only the root (already-dead shell) remains — nothing left
            // to close.
            break;
        }
        if pids.is_empty() {
            break;
        }
        close_dialog_windows(&pids);
    }
}

// ---------------------------------------------------------------------------
// Window actions
// ---------------------------------------------------------------------------

/// Enumerate all top-level windows; for each one whose owning PID is in
/// `pids` (excluding `skip_pid` if given) and whose window class is
/// `ConsoleWindowClass`, call `ShowWindow(SW_HIDE)`.
#[cfg(windows)]
fn hide_console_windows(pids: &HashSet<u32>, skip_pid: Option<u32>) {
    struct Ctx<'a> {
        pids: &'a HashSet<u32>,
        skip_pid: Option<u32>,
    }

    let mut ctx = Ctx { pids, skip_pid };

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &*(lparam.0 as *const Ctx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return TRUE;
        }
        if let Some(sp) = ctx.skip_pid {
            if pid == sp {
                return TRUE;
            }
        }
        if ctx.pids.contains(&pid) && is_console_window(hwnd) {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        TRUE
    }

    unsafe {
        let _ = EnumWindows(
            Some(enum_proc),
            LPARAM(&mut ctx as *mut _ as isize),
        );
    }
}

/// Post `WM_CLOSE` to every visible top-level window whose owning PID is
/// in `pids` and whose class is a dialog (`#32770`) or console.
#[cfg(windows)]
fn close_dialog_windows(pids: &HashSet<u32>) {
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let pids = &*(lparam.0 as *const HashSet<u32>);
        if !IsWindowVisible(hwnd).as_bool() {
            return TRUE;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || !pids.contains(&pid) {
            return TRUE;
        }
        if is_console_window(hwnd) || is_dialog_window(hwnd) {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        TRUE
    }

    unsafe {
        let _ = EnumWindows(
            Some(enum_proc),
            LPARAM(pids as *const _ as isize),
        );
    }
}

// ---------------------------------------------------------------------------
// Window finders / classifiers
// ---------------------------------------------------------------------------

/// Find the "main" game window in the descendant set: visible, owner-less,
/// has a non-empty title, not owned by XandStation itself.  Returns the
/// `HWND` and its owning `PID`.
#[cfg(windows)]
fn find_game_window(pids: &HashSet<u32>) -> Option<(HWND, u32)> {
    struct Ctx<'a> {
        pids: &'a HashSet<u32>,
        self_pid: u32,
        found: Option<(HWND, u32)>,
        best_area: i64,
    }

    let mut ctx = Ctx {
        pids,
        self_pid: unsafe { GetCurrentProcessId() },
        found: None,
        best_area: -1,
    };

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);

        if !IsWindowVisible(hwnd).as_bool() {
            return TRUE;
        }
        // Skip owned windows (owned = has an owner HWND != null).
        if let Ok(owner) = GetWindow(hwnd, GW_OWNER) {
            if !owner.is_invalid() {
                return TRUE;
            }
        }
        // Must have a title bar text.
        if GetWindowTextLengthW(hwnd) == 0 {
            return TRUE;
        }
        // Skip console windows — they belong to the launcher, not the game.
        if is_console_window(hwnd) {
            return TRUE;
        }

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == ctx.self_pid {
            return TRUE;
        }
        if ctx.pids.contains(&pid) {
            // Emulators can have several titled windows (main menu, log,
            // game screen). The game screen is the biggest one, so keep the
            // largest instead of the first in z-order.
            let mut r = RECT::default();
            let area = if GetWindowRect(hwnd, &mut r).is_ok() {
                ((r.right - r.left) as i64).max(0) * ((r.bottom - r.top) as i64).max(0)
            } else {
                0
            };
            if area > ctx.best_area {
                ctx.best_area = area;
                ctx.found = Some((hwnd, pid));
            }
        }
        TRUE
    }

    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.found
}

#[cfg(windows)]
fn window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len > 0 {
        String::from_utf16_lossy(&buf[..len as usize])
    } else {
        String::new()
    }
}

#[cfg(windows)]
fn is_console_window(hwnd: HWND) -> bool {
    window_class(hwnd) == "ConsoleWindowClass"
}

#[cfg(windows)]
fn is_dialog_window(hwnd: HWND) -> bool {
    window_class(hwnd) == "#32770"
}

// ---------------------------------------------------------------------------
// Process helpers
// ---------------------------------------------------------------------------

/// Walk a `TH32CS_SNAPPROCESS` snapshot to collect the PID of every
/// process that is a descendant (direct or transitive) of `root_pid`.
/// The root itself is included so callers can use a single set for both
/// "is this process in our tree?" and "is the root still alive?" checks.
#[cfg(windows)]
fn descendant_pids(root_pid: u32) -> HashSet<u32> {
    let mut by_parent: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut all: HashSet<u32> = HashSet::new();
    all.insert(root_pid);

    unsafe {
        let snap = match CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            Ok(h) => h,
            Err(_) => return all,
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                by_parent
                    .entry(entry.th32ParentProcessID)
                    .or_default()
                    .push(entry.th32ProcessID);
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }

    let mut queue = vec![root_pid];
    while let Some(pid) = queue.pop() {
        if let Some(children) = by_parent.get(&pid) {
            for &c in children {
                if all.insert(c) {
                    queue.push(c);
                }
            }
        }
    }
    all
}

/// Check whether a PID still appears in the system process list.
/// Uses a fresh snapshot so the answer reflects actual OS state rather
/// than a potentially stale open-handle check.
#[cfg(windows)]
fn pid_is_alive(pid: u32) -> bool {
    unsafe {
        let snap = match CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            Ok(h) => h,
            Err(_) => return true, // assume alive on error
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = false;
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                if entry.th32ProcessID == pid {
                    found = true;
                    break;
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

// ---------------------------------------------------------------------------
// Foreground helper (unchanged from original)
// ---------------------------------------------------------------------------

#[cfg(windows)]
fn force_foreground(hwnd: HWND) {
    unsafe {
        let target_thread = GetWindowThreadProcessId(hwnd, None);
        let our_thread = GetCurrentThreadId();
        let attached = if target_thread != 0 && target_thread != our_thread {
            AttachThreadInput(our_thread, target_thread, true).as_bool()
        } else {
            false
        };

        let _ = ShowWindow(hwnd, SW_RESTORE);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetActiveWindow(hwnd);

        if attached {
            let _ = AttachThreadInput(our_thread, target_thread, false);
        }
    }
}

// ---------------------------------------------------------------------------
// Public: bring a running game's window to the front
// ---------------------------------------------------------------------------

/// Bring the game's main window (the largest titled window in its process
/// tree) to the foreground. Returns whether a window was found and is now
/// the foreground window. Called by the frontend when the launch splash
/// ends: XandStation owns the foreground at that moment, so Windows lets it
/// hand focus over.
#[cfg(windows)]
pub fn focus_game(pid: u32) -> bool {
    let pids = descendant_pids(pid);
    match find_game_window(&pids) {
        Some((hwnd, _)) => {
            force_foreground(hwnd);
            unsafe { GetForegroundWindow() == hwnd }
        }
        None => false,
    }
}

#[cfg(not(windows))]
pub fn focus_game(_pid: u32) -> bool {
    false
}

// ---------------------------------------------------------------------------
// Public: minimize all windows belonging to a game process tree
// ---------------------------------------------------------------------------

/// Minimize every visible, titled window belonging to `pid` or any of its
/// descendants. Used by the "return to UI" flow so the game stays alive
/// in the background while XandStation regains the foreground.
#[cfg(windows)]
pub fn minimize_game_windows(pid: u32) {
    let pids = descendant_pids(pid);
    let self_pid = unsafe { GetCurrentProcessId() };

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &*(lparam.0 as *const MinCtx);
        if !IsWindowVisible(hwnd).as_bool() {
            return TRUE;
        }
        let mut wnd_pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut wnd_pid));
        if wnd_pid == 0 || wnd_pid == ctx.self_pid {
            return TRUE;
        }
        if ctx.pids.contains(&wnd_pid) {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
        }
        TRUE
    }

    struct MinCtx {
        pids: HashSet<u32>,
        self_pid: u32,
    }

    let ctx = MinCtx { pids, self_pid };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&ctx as *const _ as isize));
    }
}

#[cfg(not(windows))]
pub fn minimize_game_windows(_pid: u32) {}
