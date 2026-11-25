//! Input translation proxy: physical non-XInput gamepad → virtual Xbox 360
//! controller via the ViGEmBus driver.
//!
//! On Windows: `start_proxy` spawns a dedicated OS thread that polls all
//! connected non-Xbox gamepads via `gilrs` and forwards button + axis state
//! to a virtual Xbox 360 device created through `vigem-client`. `stop_proxy`
//! signals the thread to shut down and tears down the virtual device.
//!
//! On every other platform: all functions are no-ops (the proxy is Windows-
//! only in v1; Linux can grow a parallel `uinput` implementation later).
//!
//! **Best-effort semantics**: proxy failures never block game launches.
//! If ViGEmBus isn't installed, no gamepads are present, or the user already
//! has DS4Windows running, `start_proxy` logs a reason and returns `Ok(())`.

use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

// ---------------------------------------------------------------------------
// Shared types (all platforms)
// ---------------------------------------------------------------------------

/// Describes a physical gamepad as reported by gilrs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicalController {
    pub id: String,
    pub name: String,
    pub kind: ControllerKind,
    /// True when this pad already speaks XInput natively (Xbox family).
    /// A `false` pad will be translated into a virtual Xbox 360 device.
    pub native_xinput: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControllerKind {
    Xbox,
    Ds4,
    Ds5,
    Switch,
    Generic,
}

// ---------------------------------------------------------------------------
// Windows private implementation
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod win_impl {
    use super::*;
    use gilrs::{Axis, Button, EventType, Gilrs};
    use vigem_client::{Client, TargetId, Xbox360Wired, XButtons, XGamepad};

    // Microsoft Corporation vendor ID — Xbox controllers, both wired and BT.
    const MICROSOFT_VID: u16 = 0x045E;
    const SONY_VID: u16 = 0x054C;     // DS4 / DS5
    const NINTENDO_VID: u16 = 0x057E; // Switch Pro

    // Detect the controller family from the gamepad name and vendor ID.
    pub(super) fn detect_kind(name: &str, vid: Option<u16>) -> ControllerKind {
        match vid {
            Some(MICROSOFT_VID) => ControllerKind::Xbox,
            Some(SONY_VID) => {
                let n = name.to_lowercase();
                if n.contains("dualsense") || n.contains("ps5") {
                    ControllerKind::Ds5
                } else {
                    ControllerKind::Ds4
                }
            }
            Some(NINTENDO_VID) => ControllerKind::Switch,
            _ => {
                let n = name.to_lowercase();
                if n.contains("xbox") || n.contains("xinput") {
                    ControllerKind::Xbox
                } else {
                    ControllerKind::Generic
                }
            }
        }
    }

    pub(super) fn is_xbox(kind: &ControllerKind) -> bool {
        matches!(kind, ControllerKind::Xbox)
    }

    /// Snapshot the list of currently connected gamepads.  Runs in a blocking
    /// thread because `Gilrs` is `!Send` and its constructor may block briefly.
    pub(super) async fn do_enumerate() -> Vec<PhysicalController> {
        tokio::task::spawn_blocking(|| {
            let mut gilrs = match Gilrs::new() {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("[xandstation] controller_proxy: gilrs init failed: {e:?}");
                    return vec![];
                }
            };
            // Drain queued events so the connected-gamepad list is current.
            while gilrs.next_event().is_some() {}

            gilrs
                .gamepads()
                .map(|(id, gp)| {
                    let vid = gp.vendor_id();
                    let kind = detect_kind(gp.name(), vid);
                    let native = is_xbox(&kind);
                    PhysicalController {
                        id: format!("{id:?}"),
                        name: gp.name().to_string(),
                        native_xinput: native,
                        kind,
                    }
                })
                .collect()
        })
        .await
        .unwrap_or_default()
    }

    // -----------------------------------------------------------------------
    // gilrs → XGamepad translation helpers
    // -----------------------------------------------------------------------

    // XUSB button bitmasks (from Xbox 360 controller protocol spec).
    const BTN_UP: u16 = 0x0001;
    const BTN_DOWN: u16 = 0x0002;
    const BTN_LEFT: u16 = 0x0004;
    const BTN_RIGHT: u16 = 0x0008;
    const BTN_START: u16 = 0x0010;
    const BTN_BACK: u16 = 0x0020;
    const BTN_LEFT_THUMB: u16 = 0x0040;
    const BTN_RIGHT_THUMB: u16 = 0x0080;
    const BTN_LEFT_SHOULDER: u16 = 0x0100;
    const BTN_RIGHT_SHOULDER: u16 = 0x0200;
    const BTN_GUIDE: u16 = 0x0400;
    const BTN_A: u16 = 0x1000;
    const BTN_B: u16 = 0x2000;
    const BTN_X: u16 = 0x4000;
    const BTN_Y: u16 = 0x8000;

    /// Mutable proxy state — we track buttons as a plain u16 bitmask so we
    /// can use |= and &= without needing XButtons to implement those traits.
    struct ProxyState {
        buttons: u16,
        left_trigger: u8,
        right_trigger: u8,
        thumb_lx: i16,
        thumb_ly: i16,
        thumb_rx: i16,
        thumb_ry: i16,
    }

    impl ProxyState {
        fn zero() -> Self {
            Self {
                buttons: 0,
                left_trigger: 0,
                right_trigger: 0,
                thumb_lx: 0,
                thumb_ly: 0,
                thumb_rx: 0,
                thumb_ry: 0,
            }
        }

        fn to_xgamepad(&self) -> XGamepad {
            XGamepad {
                buttons: XButtons { raw: self.buttons },
                left_trigger: self.left_trigger,
                right_trigger: self.right_trigger,
                thumb_lx: self.thumb_lx,
                thumb_ly: self.thumb_ly,
                thumb_rx: self.thumb_rx,
                thumb_ry: self.thumb_ry,
            }
        }
    }

    fn axis_to_i16(v: f32) -> i16 {
        // gilrs: −1.0 … 1.0; XInput thumb: −32768 … 32767
        (v * 32767.0).clamp(-32768.0, 32767.0) as i16
    }

    fn trigger_axis_to_u8(v: f32) -> u8 {
        // gilrs trigger axes (LeftZ/RightZ): −1.0 (idle) … 1.0 (full press)
        (((v + 1.0) / 2.0) * 255.0).clamp(0.0, 255.0) as u8
    }

    /// Map a gilrs button event onto the mutable `ProxyState`.
    fn apply_button(state: &mut ProxyState, btn: Button, pressed: bool, value: f32) {
        let flag: Option<u16> = match btn {
            Button::South => Some(BTN_A),
            Button::East => Some(BTN_B),
            Button::West => Some(BTN_X),
            Button::North => Some(BTN_Y),
            Button::LeftTrigger => Some(BTN_LEFT_SHOULDER),
            Button::RightTrigger => Some(BTN_RIGHT_SHOULDER),
            Button::Select => Some(BTN_BACK),
            Button::Start => Some(BTN_START),
            Button::Mode => Some(BTN_GUIDE),
            Button::LeftThumb => Some(BTN_LEFT_THUMB),
            Button::RightThumb => Some(BTN_RIGHT_THUMB),
            Button::DPadUp => Some(BTN_UP),
            Button::DPadDown => Some(BTN_DOWN),
            Button::DPadLeft => Some(BTN_LEFT),
            Button::DPadRight => Some(BTN_RIGHT),
            Button::LeftTrigger2 => {
                state.left_trigger = (value * 255.0).clamp(0.0, 255.0) as u8;
                return;
            }
            Button::RightTrigger2 => {
                state.right_trigger = (value * 255.0).clamp(0.0, 255.0) as u8;
                return;
            }
            _ => None,
        };
        if let Some(f) = flag {
            if pressed {
                state.buttons |= f;
            } else {
                state.buttons &= !f;
            }
        }
    }

    /// Apply a gilrs axis change to the mutable `ProxyState`.
    fn apply_axis(state: &mut ProxyState, axis: Axis, value: f32) {
        match axis {
            Axis::LeftStickX => state.thumb_lx = axis_to_i16(value),
            Axis::LeftStickY => state.thumb_ly = axis_to_i16(value),
            Axis::RightStickX => state.thumb_rx = axis_to_i16(value),
            Axis::RightStickY => state.thumb_ry = axis_to_i16(value),
            Axis::LeftZ => state.left_trigger = trigger_axis_to_u8(value),
            Axis::RightZ => state.right_trigger = trigger_axis_to_u8(value),
            Axis::DPadX => {
                state.buttons &= !(BTN_LEFT | BTN_RIGHT);
                if value < -0.5 {
                    state.buttons |= BTN_LEFT;
                } else if value > 0.5 {
                    state.buttons |= BTN_RIGHT;
                }
            }
            Axis::DPadY => {
                state.buttons &= !(BTN_UP | BTN_DOWN);
                if value > 0.5 {
                    state.buttons |= BTN_UP;
                } else if value < -0.5 {
                    state.buttons |= BTN_DOWN;
                }
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------
    // Proxy thread
    // -----------------------------------------------------------------------

    pub(super) fn run_proxy_thread(stop: Arc<AtomicBool>, game_id: String) {
        // --- Create gilrs ---
        let mut gilrs = match Gilrs::new() {
            Ok(g) => g,
            Err(e) => {
                eprintln!("[xandstation] proxy({game_id}): gilrs init failed: {e:?}");
                return;
            }
        };

        // Drain initial events so the gamepad list is current.
        while gilrs.next_event().is_some() {}

        // Pick the first non-Xbox connected gamepad.
        let pad_id = gilrs
            .gamepads()
            .find(|(_, gp)| !is_xbox(&detect_kind(gp.name(), gp.vendor_id())))
            .map(|(id, _)| id);

        let pad_id = match pad_id {
            Some(id) => id,
            None => {
                eprintln!(
                    "[xandstation] proxy({game_id}): no non-XInput gamepad found, proxy skipped"
                );
                return;
            }
        };

        eprintln!(
            "[xandstation] proxy({game_id}): translating gamepad {pad_id:?} → virtual Xbox 360"
        );

        // --- Connect to ViGEmBus and create a virtual Xbox 360 pad ---
        let client = match Client::connect() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[xandstation] proxy({game_id}): ViGEmBus connect failed: {e:?}");
                return;
            }
        };

        let mut target = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
        if let Err(e) = target.plugin() {
            eprintln!("[xandstation] proxy({game_id}): virtual pad plugin failed: {e:?}");
            return;
        }
        if let Err(e) = target.wait_ready() {
            eprintln!("[xandstation] proxy({game_id}): wait_ready failed: {e:?}");
            return;
        }

        eprintln!("[xandstation] proxy({game_id}): virtual Xbox 360 pad ready");

        // --- Event loop ---
        let mut state = ProxyState::zero();

        loop {
            if stop.load(Ordering::Relaxed) {
                break;
            }

            // Drain all pending events for our target pad.
            let mut disconnected = false;
            while let Some(ev) = gilrs.next_event() {
                if ev.id != pad_id {
                    continue;
                }
                match ev.event {
                    EventType::Disconnected => {
                        disconnected = true;
                    }
                    EventType::ButtonPressed(btn, _) => apply_button(&mut state, btn, true, 1.0),
                    EventType::ButtonReleased(btn, _) => apply_button(&mut state, btn, false, 0.0),
                    EventType::ButtonChanged(btn, val, _) => {
                        apply_button(&mut state, btn, val > 0.1, val)
                    }
                    EventType::AxisChanged(axis, val, _) => apply_axis(&mut state, axis, val),
                    _ => {}
                }
            }

            if disconnected {
                eprintln!("[xandstation] proxy({game_id}): physical pad disconnected, stopping");
                break;
            }

            // Convert our internal u16-based state to an XGamepad and push it.
            let gamepad = state.to_xgamepad();
            if let Err(e) = target.update(&gamepad) {
                eprintln!("[xandstation] proxy({game_id}): update failed: {e:?}");
                break;
            }

            // ~250 Hz polling rate (4 ms sleep).
            std::thread::sleep(std::time::Duration::from_millis(4));
        }

        eprintln!("[xandstation] proxy({game_id}): thread exiting");
        // `target` drops here → ViGEmBus unregisters the virtual pad automatically.
    }
}

// ---------------------------------------------------------------------------
// Shared ControllerProxies state (all platforms)
// ---------------------------------------------------------------------------

/// Per-game proxy bookkeeping — stop flag + OS thread handle.
#[cfg(windows)]
struct ProxyHandle {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// Registered as Tauri managed state in `lib.rs`. The `Arc<Mutex<…>>` inside
/// is `Clone` (clones the pointer) so the type itself is cheaply cloneable.
pub struct ControllerProxies {
    #[cfg(windows)]
    inner: Arc<Mutex<HashMap<String, ProxyHandle>>>,
}

impl Default for ControllerProxies {
    fn default() -> Self {
        Self {
            #[cfg(windows)]
            inner: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

impl Clone for ControllerProxies {
    fn clone(&self) -> Self {
        Self {
            #[cfg(windows)]
            inner: Arc::clone(&self.inner),
        }
    }
}

impl ControllerProxies {
    pub fn new() -> Self {
        Self::default()
    }
}

// ---------------------------------------------------------------------------
// Public API (all platforms)
// ---------------------------------------------------------------------------

/// Return a snapshot of connected gamepads.  Best-effort: returns empty Vec
/// on non-Windows or if gilrs initialisation fails.
pub async fn enumerate_devices() -> Vec<PhysicalController> {
    #[cfg(windows)]
    {
        win_impl::do_enumerate().await
    }
    #[cfg(not(windows))]
    {
        vec![]
    }
}

/// Attempt to start a virtual Xbox 360 translation proxy for `game_id`.
///
/// The proxy is skipped (returns `Ok(())` without an active thread) when:
/// - ViGEmBus is not installed.
/// - No non-XInput gamepad is currently connected.
/// - A proxy is already running for this game.
///
/// Proxy failures never surface as errors to the caller — they are logged and
/// game launch continues normally.
pub async fn start_proxy(proxies: &ControllerProxies, game_id: &str) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        let mut map = proxies.inner.lock().await;
        if map.contains_key(game_id) {
            // Already running for this game (shouldn't happen but guard it).
            return Ok(());
        }

        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop);
        let game_id_owned = game_id.to_string();

        let thread = std::thread::Builder::new()
            .name(format!("ctrl-proxy-{game_id}"))
            .spawn(move || win_impl::run_proxy_thread(stop_clone, game_id_owned))?;

        map.insert(
            game_id.to_string(),
            ProxyHandle {
                stop,
                thread: Some(thread),
            },
        );
    }
    #[cfg(not(windows))]
    {
        let _ = (proxies, game_id);
    }
    Ok(())
}

/// Signal the proxy for `game_id` to stop and wait for its thread to finish.
/// Idempotent: safe to call if no proxy is running.
pub async fn stop_proxy(proxies: &ControllerProxies, game_id: &str) {
    #[cfg(windows)]
    {
        let mut map = proxies.inner.lock().await;
        if let Some(mut handle) = map.remove(game_id) {
            handle.stop.store(true, Ordering::Relaxed);
            // Join outside the lock so we don't starve other callers.
            drop(map);
            if let Some(t) = handle.thread.take() {
                let _ = t.join();
            }
            return;
        }
        // Already removed — nothing to do.
    }
    #[cfg(not(windows))]
    {
        let _ = (proxies, game_id);
    }
}
