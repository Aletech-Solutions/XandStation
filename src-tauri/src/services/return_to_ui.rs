//! System-wide "return to UI" hotkey service.
//!
//! Monitors for **Ctrl + F12** (keyboard) and **Select + Start held
//! together** (gamepad) while a game is running. When triggered, emits
//! a `return-to-ui` Tauri event so the frontend can show a dialog
//! (Close / Minimize / Cancel).
//!
//! **D-pad Down + Cross/A held for 1.5 s** closes every running game
//! (PC games and emulators alike) straight from the pad, no dialog.
//!
//! Both listeners run on dedicated OS threads because:
//! - `RegisterHotKey` requires a Win32 message pump (`GetMessageW` loop).
//! - `gilrs` is `!Send`, so it must live on the thread that created it.

use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter};

/// Shared flag that gates hotkey emission — only fires when a game is
/// actually running. Toggled by `launch_game` / `game-exited` flow.
static GAME_RUNNING: AtomicBool = AtomicBool::new(false);

/// Cooldown between successive emissions so the user doesn't accidentally
/// spam the overlay by holding down the combo.
const COOLDOWN_MS: u128 = 1500;

/// Cooldown for the quit-app combo to avoid accidental double-fires.
const QUIT_COOLDOWN_MS: u128 = 2000;

/// How long D-pad Down + Cross/A must be held before the game is closed.
const CLOSE_GAME_HOLD_MS: u128 = 1500;

/// Pure state machine for the hold-to-close combo, kept separate from the
/// pad polling so it can be tested without a controller.
#[derive(Default)]
pub struct HoldCombo {
    since: Option<std::time::Instant>,
    fired: bool,
}

impl HoldCombo {
    /// Feed one poll. Returns true exactly once per hold, when the combo
    /// has been held for `hold_ms`. Releasing it re-arms the combo.
    pub fn update(&mut self, held: bool, now: std::time::Instant, hold_ms: u128) -> bool {
        if !held {
            self.since = None;
            self.fired = false;
            return false;
        }
        let since = *self.since.get_or_insert(now);
        if !self.fired && now.duration_since(since).as_millis() >= hold_ms {
            self.fired = true;
            return true;
        }
        false
    }
}

/// D-pad Down + A (Xbox) / Cross (PlayStation) held on any XInput pad.
/// XInput keeps reporting while the game has focus, which also covers the
/// virtual pads made by DS4Windows and the controller proxy.
#[cfg(windows)]
fn xinput_close_combo_held() -> bool {
    use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
    const DPAD_DOWN: u16 = 0x0002;
    const BUTTON_A: u16 = 0x1000;
    (0..4u32).any(|i| {
        let mut st = XINPUT_STATE::default();
        let ok = unsafe { XInputGetState(i, &mut st) == 0 };
        let b = st.Gamepad.wButtons.0;
        ok && b & DPAD_DOWN != 0 && b & BUTTON_A != 0
    })
}

#[cfg(not(windows))]
fn xinput_close_combo_held() -> bool {
    false
}

/// Force-stop every game XandStation is tracking (PC exe or emulator).
fn close_running_games(app: &AppHandle) {
    use tauri::Manager;
    let running = app.state::<super::launcher::RunningProcesses>().inner().clone();
    tauri::async_runtime::spawn(async move {
        for id in running.game_ids().await {
            match super::launcher::force_stop_game(&running, &id).await {
                Ok(()) => eprintln!("[xandstation] close-game combo: stopped {id}"),
                Err(e) => eprintln!("[xandstation] close-game combo: failed to stop {id}: {e:#}"),
            }
        }
    });
}

pub fn set_game_running(running: bool) {
    GAME_RUNNING.store(running, Ordering::SeqCst);
}

pub fn is_game_running() -> bool {
    GAME_RUNNING.load(Ordering::SeqCst)
}

// ───────────────────────────────────────────────────────────────────────
// Public entry point — called once from lib.rs setup
// ───────────────────────────────────────────────────────────────────────

pub fn spawn_listeners(app: AppHandle) {
    let app2 = app.clone();
    #[cfg(windows)]
    std::thread::spawn(move || keyboard_listener(app));

    std::thread::spawn(move || gamepad_listener(app2));
}

// ───────────────────────────────────────────────────────────────────────
// Keyboard: Win32 RegisterHotKey  (Ctrl + F12)
// ───────────────────────────────────────────────────────────────────────

#[cfg(windows)]
fn keyboard_listener(app: AppHandle) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, MOD_CONTROL, MOD_NOREPEAT, HOT_KEY_MODIFIERS,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

    const HOTKEY_RETURN: i32 = 0xA1;
    const HOTKEY_QUIT: i32 = 0xA2;
    const VK_F12: u32 = 0x7B;
    const VK_F11: u32 = 0x7A;

    unsafe {
        let mods = HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_NOREPEAT.0);

        let ok = RegisterHotKey(None, HOTKEY_RETURN, mods, VK_F12);
        if ok.is_err() {
            eprintln!("[xandstation] return_to_ui: failed to register Ctrl+F12 global hotkey");
        } else {
            eprintln!("[xandstation] return_to_ui: Ctrl+F12 hotkey registered");
        }

        let ok = RegisterHotKey(None, HOTKEY_QUIT, mods, VK_F11);
        if ok.is_err() {
            eprintln!("[xandstation] quit-app: failed to register Ctrl+F11 global hotkey");
        } else {
            eprintln!("[xandstation] quit-app: Ctrl+F11 hotkey registered");
        }

        let mut last_return_fire = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(10))
            .unwrap_or_else(std::time::Instant::now);
        let mut last_quit_fire = last_return_fire;

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message != WM_HOTKEY {
                continue;
            }

            if msg.wParam.0 == HOTKEY_RETURN as usize {
                if !GAME_RUNNING.load(Ordering::SeqCst) {
                    continue;
                }
                let now = std::time::Instant::now();
                if now.duration_since(last_return_fire).as_millis() < COOLDOWN_MS {
                    continue;
                }
                last_return_fire = now;
                eprintln!("[xandstation] return_to_ui: Ctrl+F12 fired");
                let _ = app.emit("return-to-ui", ());
            } else if msg.wParam.0 == HOTKEY_QUIT as usize {
                let now = std::time::Instant::now();
                if now.duration_since(last_quit_fire).as_millis() < QUIT_COOLDOWN_MS {
                    continue;
                }
                last_quit_fire = now;
                eprintln!("[xandstation] quit-app: Ctrl+F11 fired");
                let _ = app.emit("quit-app", ());
            }
        }
    }
}

// ───────────────────────────────────────────────────────────────────────
// Gamepad: gilrs poll for Select + Start held simultaneously
// ───────────────────────────────────────────────────────────────────────

fn gamepad_listener(app: AppHandle) {
    use gilrs::{Button, Gilrs};

    let mut gilrs = match Gilrs::new() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("[xandstation] return_to_ui: failed to init gilrs for gamepad listener: {e}");
            return;
        }
    };
    eprintln!("[xandstation] gamepad listener started (Select+Start → return, Start+Circle → quit, hold Down+Cross → close game)");

    let epoch = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(10))
        .unwrap_or_else(std::time::Instant::now);
    let mut last_return_fire = epoch;
    let mut last_quit_fire = epoch;
    let mut close_combo = HoldCombo::default();

    loop {
        while gilrs.next_event().is_some() {}

        // Hold D-pad Down + Cross/A → close the running game (only while
        // one is running). Checked on every pad gilrs sees plus XInput.
        let close_held = GAME_RUNNING.load(Ordering::SeqCst)
            && (gilrs.gamepads().any(|(_id, pad)| {
                pad.is_pressed(Button::DPadDown) && pad.is_pressed(Button::South)
            }) || xinput_close_combo_held());
        if close_combo.update(close_held, std::time::Instant::now(), CLOSE_GAME_HOLD_MS) {
            eprintln!("[xandstation] close-game: D-pad Down + Cross held, closing the game");
            super::diag::log(
                "launch",
                super::diag::Level::Info,
                "Closed the game with D-pad Down + Cross",
                None,
                serde_json::json!({ "combo": "dpad_down+south", "hold_ms": CLOSE_GAME_HOLD_MS as u64 }),
            );
            close_running_games(&app);
        }

        for (_id, pad) in gilrs.gamepads() {
            let select = pad.is_pressed(Button::Select);
            let start = pad.is_pressed(Button::Start);
            let circle = pad.is_pressed(Button::East); // Circle (PS) / B (Xbox)

            // Start + Circle → graceful quit (works anytime, game or no game)
            if start && circle {
                let now = std::time::Instant::now();
                if now.duration_since(last_quit_fire).as_millis() >= QUIT_COOLDOWN_MS {
                    last_quit_fire = now;
                    eprintln!("[xandstation] quit-app: Start+Circle fired");
                    let _ = app.emit("quit-app", ());
                }
                break;
            }

            // Select + Start → return to UI (only while a game is running)
            if select && start && GAME_RUNNING.load(Ordering::SeqCst) {
                let now = std::time::Instant::now();
                if now.duration_since(last_return_fire).as_millis() >= COOLDOWN_MS {
                    last_return_fire = now;
                    eprintln!("[xandstation] return_to_ui: Select+Start fired");
                    let _ = app.emit("return-to-ui", ());
                }
                break;
            }
        }

        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::HoldCombo;
    use std::time::{Duration, Instant};

    #[test]
    fn fires_once_after_hold_and_rearms_on_release() {
        let t0 = Instant::now();
        let mut c = HoldCombo::default();
        assert!(!c.update(true, t0, 1500));
        assert!(!c.update(true, t0 + Duration::from_millis(1499), 1500));
        assert!(c.update(true, t0 + Duration::from_millis(1500), 1500));
        assert!(!c.update(true, t0 + Duration::from_millis(4000), 1500), "only once per hold");
        assert!(!c.update(false, t0 + Duration::from_millis(4100), 1500));
        assert!(!c.update(true, t0 + Duration::from_millis(4200), 1500));
        assert!(c.update(true, t0 + Duration::from_millis(5700), 1500));
    }

    #[test]
    fn short_tap_never_fires() {
        let t0 = Instant::now();
        let mut c = HoldCombo::default();
        for ms in (0..1400).step_by(50) {
            assert!(!c.update(true, t0 + Duration::from_millis(ms), 1500));
        }
        assert!(!c.update(false, t0 + Duration::from_millis(1450), 1500));
        assert!(!c.update(true, t0 + Duration::from_millis(1500), 1500));
    }
}
