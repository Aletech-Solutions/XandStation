//! System-wide "return to UI" hotkey service.
//!
//! Monitors for **Ctrl + F12** (keyboard) and **Select + Start held
//! together** (gamepad) while a game is running. When triggered, emits
//! a `return-to-ui` Tauri event so the frontend can show a dialog
//! (Close / Minimize / Cancel).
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
    eprintln!("[xandstation] gamepad listener started (Select+Start → return, Start+Circle → quit)");

    let epoch = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(10))
        .unwrap_or_else(std::time::Instant::now);
    let mut last_return_fire = epoch;
    let mut last_quit_fire = epoch;

    loop {
        while gilrs.next_event().is_some() {}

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
