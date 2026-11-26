//! Gamepad-to-keyboard mapping proxy.
//!
//! When a game has the per-game "keymap" override set, XandStation starts a
//! background thread that reads physical gamepad events via `gilrs` and
//! synthesises Windows keyboard events via `SendInput`. This lets keyboard-
//! only games (RPG Maker, classic DOS, etc.) be played with a controller
//! without any external dependency.
//!
//! The proxy thread lifecycle mirrors `controller_proxy.rs`:
//! - `start_keymap_proxy` spawns a thread and stores a stop flag + handle.
//! - `stop_keymap_proxy` sets the flag and joins the thread.
//! - The thread exits when: the stop flag is set, the physical pad disconnects,
//!   or any unrecoverable error occurs.

use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tokio::sync::Mutex;

use crate::domain::key_mapping::KeyMapping;
#[cfg(windows)]
use crate::services::controller_proxy;
use crate::services::input_plan::SourceFamily;

// ---------------------------------------------------------------------------
// Windows implementation
// ---------------------------------------------------------------------------

#[cfg(windows)]
pub mod win_impl {
    use super::*;
    use gilrs::{Axis, Button, EventType, Gilrs};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE,
        VIRTUAL_KEY,
    };

    /// Map a keyboard key name (as stored in the DB / configured in the UI)
    /// to a Win32 Virtual Key code.
    fn key_name_to_vk(key: &str) -> Option<u16> {
        // Single letter / digit — VK code is the ASCII upper-case value.
        if key.len() == 1 {
            let c = key.chars().next().unwrap().to_ascii_uppercase();
            if c.is_ascii_alphanumeric() {
                return Some(c as u16);
            }
        }
        // Well-known named keys.
        let vk: u16 = match key {
            "Space"       => 0x20,
            "Enter"       => 0x0D,
            "Escape"      => 0x1B,
            "Tab"         => 0x09,
            "Backspace"   => 0x08,
            "Delete"      => 0x2E,
            "Insert"      => 0x2D,
            "Home"        => 0x24,
            "End"         => 0x23,
            "PageUp"      => 0x21,
            "PageDown"    => 0x22,
            "ArrowUp"     => 0x26,
            "ArrowDown"   => 0x28,
            "ArrowLeft"   => 0x25,
            "ArrowRight"  => 0x27,
            "ShiftLeft"   => 0xA0,
            "ShiftRight"  => 0xA1,
            "ControlLeft" => 0xA2,
            "ControlRight"=> 0xA3,
            "AltLeft"     => 0xA4,
            "AltRight"    => 0xA5,
            "F1"  => 0x70, "F2"  => 0x71, "F3"  => 0x72, "F4"  => 0x73,
            "F5"  => 0x74, "F6"  => 0x75, "F7"  => 0x76, "F8"  => 0x77,
            "F9"  => 0x78, "F10" => 0x79, "F11" => 0x7A, "F12" => 0x7B,
            "Numpad0" => 0x60, "Numpad1" => 0x61, "Numpad2" => 0x62,
            "Numpad3" => 0x63, "Numpad4" => 0x64, "Numpad5" => 0x65,
            "Numpad6" => 0x66, "Numpad7" => 0x67, "Numpad8" => 0x68,
            "Numpad9" => 0x69,
            _ => return None,
        };
        Some(vk)
    }

    /// Send a single keyboard event (key-down or key-up) for the given VK code.
    fn send_key(vk: u16, key_up: bool) {
        use windows::Win32::UI::Input::KeyboardAndMouse::MapVirtualKeyW;
        use windows::Win32::UI::Input::KeyboardAndMouse::MAPVK_VK_TO_VSC;

        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
        let flags = if key_up {
            KEYEVENTF_KEYUP | KEYEVENTF_SCANCODE
        } else {
            KEYEVENTF_SCANCODE
        };

        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: windows::Win32::UI::Input::KeyboardAndMouse::INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        unsafe {
            SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
        }
    }

    /// Axis dead-zone threshold. An axis above this value counts as "pressed",
    /// below (after subtracting hysteresis) counts as "released".
    const AXIS_THRESHOLD: f32 = 0.5;
    const AXIS_RELEASE: f32 = 0.3;

    /// Tracks which axis-derived "virtual buttons" are currently pressed so
    /// we can send key-up events at the right time.
    #[derive(Default)]
    struct AxisKeyState {
        /// Maps a unique axis-direction id (e.g. "LeftStickUp") to whether it
        /// is currently pressed.
        pressed: HashMap<String, bool>,
    }

    impl AxisKeyState {
        /// Update axis state and return (key_down_ids, key_up_ids).
        fn update(
            &mut self,
            direction_id: &str,
            active: bool,
        ) -> (bool, bool) {
            let was = *self.pressed.get(direction_id).unwrap_or(&false);
            let now = active;
            self.pressed.insert(direction_id.to_string(), now);
            let pressed = !was && now;
            let released = was && !now;
            (pressed, released)
        }
    }

    /// Build a lookup: gilrs button/axis-direction name → VK code.
    fn build_lookup(mappings: &[KeyMapping]) -> HashMap<String, u16> {
        mappings
            .iter()
            .filter_map(|m| key_name_to_vk(&m.keyboard_key).map(|vk| (m.gamepad_input.clone(), vk)))
            .collect()
    }

    pub fn run_keymap_thread(
        stop: Arc<AtomicBool>,
        game_id: String,
        mappings: Vec<KeyMapping>,
        source: SourceFamily,
    ) {
        let lookup = build_lookup(&mappings);
        if lookup.is_empty() {
            eprintln!("[xandstation] keymap({game_id}): no valid mappings, thread exiting");
            return;
        }

        let mut gilrs = match Gilrs::new() {
            Ok(g) => g,
            Err(e) => {
                eprintln!("[xandstation] keymap({game_id}): gilrs init failed: {e:?}");
                return;
            }
        };

        // Drain queued events so the connected-gamepad list is current.
        while gilrs.next_event().is_some() {}

        // Read the pad family the user selected (Xbox pads included).
        let pad_id = gilrs
            .gamepads()
            .filter_map(|(id, gp)| {
                let kind = controller_proxy::detect_kind(gp.name(), gp.vendor_id());
                controller_proxy::source_rank(source, kind).map(|r| (r, id))
            })
            .min_by_key(|(r, _)| *r)
            .map(|(_, id)| id);

        let pad_id = match pad_id {
            Some(id) => id,
            None => {
                eprintln!("[xandstation] keymap({game_id}): no {source:?} gamepad connected, thread exiting");
                return;
            }
        };

        eprintln!("[xandstation] keymap({game_id}): started, {count} mappings active",
            count = lookup.len());

        // Track per-axis pressed state for synthesised directional keys.
        let mut axis_state = AxisKeyState::default();
        // Track which VKs are currently held down so we can release all of
        // them when the thread stops (avoid stuck keys).
        let mut held_vks: HashMap<String, u16> = HashMap::new();

        loop {
            if stop.load(Ordering::Relaxed) {
                break;
            }

            let mut disconnected = false;
            while let Some(ev) = gilrs.next_event() {
                if ev.id != pad_id {
                    continue;
                }

                match ev.event {
                    EventType::Disconnected => {
                        disconnected = true;
                    }

                    EventType::ButtonPressed(btn, _) => {
                        let name = button_name(btn);
                        if let Some(&vk) = lookup.get(name) {
                            send_key(vk, false);
                            held_vks.insert(name.to_string(), vk);
                        }
                    }

                    EventType::ButtonReleased(btn, _) => {
                        let name = button_name(btn);
                        if let Some(&vk) = lookup.get(name) {
                            send_key(vk, true);
                            held_vks.remove(name);
                        }
                    }

                    EventType::AxisChanged(axis, val, _) => {
                        handle_axis(axis, val, &lookup, &mut axis_state, &mut held_vks);
                    }

                    _ => {}
                }
            }

            if disconnected {
                eprintln!("[xandstation] keymap({game_id}): pad disconnected, stopping");
                break;
            }

            std::thread::sleep(std::time::Duration::from_millis(1));
        }

        // Release any keys that may still be held down.
        for (_, vk) in held_vks.drain() {
            send_key(vk, true);
        }

        eprintln!("[xandstation] keymap({game_id}): thread exiting");
    }

    fn handle_axis(
        axis: Axis,
        val: f32,
        lookup: &HashMap<String, u16>,
        axis_state: &mut AxisKeyState,
        held_vks: &mut HashMap<String, u16>,
    ) {
        // Each axis covers two directional virtual-button names.
        let (neg_name, pos_name): (&str, &str) = match axis {
            Axis::LeftStickX  => ("LeftStickLeft",  "LeftStickRight"),
            Axis::LeftStickY  => ("LeftStickDown",  "LeftStickUp"),
            Axis::RightStickX => ("RightStickLeft", "RightStickRight"),
            Axis::RightStickY => ("RightStickDown", "RightStickUp"),
            Axis::DPadX       => ("DPadLeft",       "DPadRight"),
            Axis::DPadY       => ("DPadDown",       "DPadUp"),
            _ => return,
        };

        // Negative half.
        let neg_active = val < -AXIS_THRESHOLD;
        let neg_inactive = val > -AXIS_RELEASE;
        update_axis_key(neg_name, neg_active, neg_inactive, lookup, axis_state, held_vks);

        // Positive half.
        let pos_active = val > AXIS_THRESHOLD;
        let pos_inactive = val < AXIS_RELEASE;
        update_axis_key(pos_name, pos_active, pos_inactive, lookup, axis_state, held_vks);
    }

    fn update_axis_key(
        name: &str,
        active: bool,
        inactive: bool,
        lookup: &HashMap<String, u16>,
        axis_state: &mut AxisKeyState,
        held_vks: &mut HashMap<String, u16>,
    ) {
        if active {
            let (pressed, _) = axis_state.update(name, true);
            if pressed {
                if let Some(&vk) = lookup.get(name) {
                    send_key(vk, false);
                    held_vks.insert(name.to_string(), vk);
                }
            }
        } else if inactive {
            let (_, released) = axis_state.update(name, false);
            if released {
                if let Some(&vk) = lookup.get(name) {
                    send_key(vk, true);
                    held_vks.remove(name);
                }
            }
        }
    }

    fn button_name(btn: Button) -> &'static str {
        match btn {
            Button::South         => "South",
            Button::East          => "East",
            Button::West          => "West",
            Button::North         => "North",
            Button::LeftTrigger   => "LeftTrigger",
            Button::RightTrigger  => "RightTrigger",
            Button::LeftTrigger2  => "LeftTrigger2",
            Button::RightTrigger2 => "RightTrigger2",
            Button::Select        => "Select",
            Button::Start         => "Start",
            Button::LeftThumb     => "LeftThumb",
            Button::RightThumb    => "RightThumb",
            Button::DPadUp        => "DPadUp",
            Button::DPadDown      => "DPadDown",
            Button::DPadLeft      => "DPadLeft",
            Button::DPadRight     => "DPadRight",
            Button::Mode          => "Mode",
            _                     => "Unknown",
        }
    }
}

// ---------------------------------------------------------------------------
// Proxy handle bookkeeping (Windows)
// ---------------------------------------------------------------------------

#[cfg(windows)]
struct KeymapHandle {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// Registered as part of `ControllerProxies` managed state.
pub struct KeymapProxies {
    #[cfg(windows)]
    pub inner: Arc<Mutex<HashMap<String, KeymapHandle>>>,
}

impl Default for KeymapProxies {
    fn default() -> Self {
        Self {
            #[cfg(windows)]
            inner: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

impl Clone for KeymapProxies {
    fn clone(&self) -> Self {
        Self {
            #[cfg(windows)]
            inner: Arc::clone(&self.inner),
        }
    }
}

impl KeymapProxies {
    pub fn new() -> Self {
        Self::default()
    }
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

pub async fn start_keymap_proxy(
    proxies: &KeymapProxies,
    game_id: &str,
    mappings: Vec<KeyMapping>,
    source: SourceFamily,
) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        let mut map = proxies.inner.lock().await;
        if map.contains_key(game_id) {
            return Ok(());
        }

        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop);
        let game_id_owned = game_id.to_string();

        let thread = std::thread::Builder::new()
            .name(format!("keymap-proxy-{game_id}"))
            .spawn(move || win_impl::run_keymap_thread(stop_clone, game_id_owned, mappings, source))?;

        map.insert(
            game_id.to_string(),
            KeymapHandle {
                stop,
                thread: Some(thread),
            },
        );
    }
    #[cfg(not(windows))]
    {
        let _ = (proxies, game_id, mappings, source);
    }
    Ok(())
}

pub async fn stop_keymap_proxy(proxies: &KeymapProxies, game_id: &str) {
    #[cfg(windows)]
    {
        let mut map = proxies.inner.lock().await;
        if let Some(mut handle) = map.remove(game_id) {
            handle.stop.store(true, Ordering::Relaxed);
            drop(map);
            if let Some(t) = handle.thread.take() {
                let _ = t.join();
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (proxies, game_id);
    }
}
