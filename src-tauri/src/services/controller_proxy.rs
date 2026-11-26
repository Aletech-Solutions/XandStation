//! Input translation proxy: physical gamepad → virtual controller via the
//! ViGEmBus driver.
//!
//! Two directions:
//! - **PlayStation / generic → virtual Xbox 360** (XInput). For XInput-only
//!   games (GTA IV, most 2007+ PC ports).
//! - **Xbox → virtual DualShock 4** (DirectInput/HID). For older
//!   DirectInput-only games, where an Xbox pad shows up with both triggers
//!   on one shared axis.
//!
//! What makes it reliable for older games:
//! - The virtual pad is plugged in and confirmed *before* `start_proxy`
//!   returns, so a game that enumerates controllers once at startup (GTA IV
//!   / GFWL titles) always finds it.
//! - The virtual pad stays plugged in when the physical pad drops (Bluetooth
//!   sleep, cable wiggle). The proxy sends a neutral state and re-binds the
//!   pad when it comes back, so the game never loses "player 1".
//! - A radial deadzone stops worn sticks from drifting the camera.
//!
//! On non-Windows platforms the public API is a no-op.
//!
//! **Best-effort semantics**: proxy failures never block game launches.

#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::services::input_plan::SourceFamily;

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
    pub native_xinput: bool,
    /// USB vendor / product id when the OS reports them.
    #[serde(default)]
    pub vendor_id: Option<u16>,
    #[serde(default)]
    pub product_id: Option<u16>,
    /// How it was seen: "wgi" (Windows.Gaming.Input, full access) or
    /// "xinput" (only the XInput API sees it — XandStation can't read its
    /// buttons, usually because HidHide hides it from XandStation).
    #[serde(default = "default_via")]
    pub via: String,
}

fn default_via() -> String {
    "wgi".to_string()
}

/// Add XInput-only Xbox pads (seen by XInput but not by gilrs/WGI) to `wgi`
/// so the plan and the UI still know an Xbox pad is plugged in. Pure.
pub fn merge_xinput(mut wgi: Vec<PhysicalController>, xinput_slots: &[u32]) -> Vec<PhysicalController> {
    let wgi_xbox = wgi.iter().filter(|p| p.kind == ControllerKind::Xbox).count();
    for slot in xinput_slots.iter().skip(wgi_xbox) {
        wgi.push(PhysicalController {
            id: format!("xinput-{slot}"),
            name: format!("Xbox controller (XInput slot {})", slot + 1),
            kind: ControllerKind::Xbox,
            native_xinput: true,
            vendor_id: None,
            product_id: None,
            via: "xinput".to_string(),
        });
    }
    wgi
}

/// XInput user slots (0–3) with a controller connected.
pub fn xinput_slots() -> Vec<u32> {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
        (0..4u32)
            .filter(|&i| {
                let mut st = XINPUT_STATE::default();
                unsafe { XInputGetState(i, &mut st) == 0 }
            })
            .collect()
    }
    #[cfg(not(windows))]
    {
        vec![]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControllerKind {
    Xbox,
    Ds4,
    Ds5,
    Switch,
    Generic,
}

/// Which virtual device the proxy creates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VirtualTarget {
    Xbox360,
    DualShock4,
}

#[derive(Debug, Clone, Copy)]
pub struct ProxyOptions {
    pub target: VirtualTarget,
    pub source: SourceFamily,
    /// Radial stick deadzone, 0.0 – 0.5.
    pub deadzone: f32,
}

/// What `start_proxy` reports back to the launcher.
#[derive(Debug, Clone)]
pub struct ProxyStartReport {
    /// The virtual pad is plugged in and ready.
    pub ready: bool,
    /// Physical pad bound at start, if any.
    pub source_name: Option<String>,
    /// Human-readable reason when `ready` is false.
    pub error: Option<String>,
}

// Microsoft Corporation vendor ID — Xbox controllers, wired and BT.
const MICROSOFT_VID: u16 = 0x045E;
const SONY_VID: u16 = 0x054C; // DS4 / DS5
const NINTENDO_VID: u16 = 0x057E; // Switch Pro

/// Detect the controller family from the gamepad name and vendor ID.
pub fn detect_kind(name: &str, vid: Option<u16>) -> ControllerKind {
    let n = name.to_lowercase();
    match vid {
        Some(MICROSOFT_VID) => ControllerKind::Xbox,
        Some(SONY_VID) => {
            if n.contains("dualsense") || n.contains("ps5") {
                ControllerKind::Ds5
            } else {
                ControllerKind::Ds4
            }
        }
        Some(NINTENDO_VID) => ControllerKind::Switch,
        _ => {
            if n.contains("xbox") || n.contains("xinput") {
                ControllerKind::Xbox
            } else if n.contains("dualsense") {
                ControllerKind::Ds5
            } else if n.contains("dualshock") || n.contains("wireless controller") {
                ControllerKind::Ds4
            } else {
                ControllerKind::Generic
            }
        }
    }
}

/// Selection rank of a pad for a source family: `None` = never pick it,
/// lower = better.
pub fn source_rank(source: SourceFamily, kind: ControllerKind) -> Option<u8> {
    match (source, kind) {
        (SourceFamily::Xbox, ControllerKind::Xbox) => Some(0),
        (SourceFamily::Xbox, _) => None,
        (SourceFamily::NonXbox, ControllerKind::Xbox) => None,
        (SourceFamily::NonXbox, ControllerKind::Ds4 | ControllerKind::Ds5) => Some(0),
        (SourceFamily::NonXbox, ControllerKind::Switch) => Some(1),
        (SourceFamily::NonXbox, ControllerKind::Generic) => Some(2),
    }
}

/// Map a stick vector through a radial deadzone, rescaling the remainder so
/// the output still reaches full deflection. Inputs/outputs are −1.0 … 1.0.
pub fn radial_deadzone(x: f32, y: f32, dz: f32) -> (f32, f32) {
    let dz = dz.clamp(0.0, 0.5);
    let mag = (x * x + y * y).sqrt();
    if mag <= dz || mag == 0.0 {
        return (0.0, 0.0);
    }
    // No magnitude cap: square-ish corners (DS4) keep full diagonal speed.
    let scaled = (mag - dz) / (1.0 - dz);
    let k = scaled / mag;
    ((x * k).clamp(-1.0, 1.0), (y * k).clamp(-1.0, 1.0))
}

// ---------------------------------------------------------------------------
// Controller state + report builders (pure, unit-tested)
// ---------------------------------------------------------------------------

// XUSB button bitmasks (Xbox 360 protocol).
pub const BTN_UP: u16 = 0x0001;
pub const BTN_DOWN: u16 = 0x0002;
pub const BTN_LEFT: u16 = 0x0004;
pub const BTN_RIGHT: u16 = 0x0008;
pub const BTN_START: u16 = 0x0010;
pub const BTN_BACK: u16 = 0x0020;
pub const BTN_LEFT_THUMB: u16 = 0x0040;
pub const BTN_RIGHT_THUMB: u16 = 0x0080;
pub const BTN_LEFT_SHOULDER: u16 = 0x0100;
pub const BTN_RIGHT_SHOULDER: u16 = 0x0200;
pub const BTN_GUIDE: u16 = 0x0400;
pub const BTN_A: u16 = 0x1000;
pub const BTN_B: u16 = 0x2000;
pub const BTN_X: u16 = 0x4000;
pub const BTN_Y: u16 = 0x8000;

/// Pad state in a neutral format (XUSB button bits + float axes, +Y = up).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PadState {
    pub buttons: u16,
    /// 0.0 – 1.0
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub lx: f32,
    pub ly: f32,
    pub rx: f32,
    pub ry: f32,
}

/// Fields of an XInput report (mirrors `vigem_client::XGamepad`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XReport {
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub thumb_lx: i16,
    pub thumb_ly: i16,
    pub thumb_rx: i16,
    pub thumb_ry: i16,
}

/// Fields of a DS4 HID report (mirrors `vigem_client::DS4Report`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ds4Report {
    pub thumb_lx: u8,
    pub thumb_ly: u8,
    pub thumb_rx: u8,
    pub thumb_ry: u8,
    pub buttons: u16,
    pub special: u8,
    pub trigger_l: u8,
    pub trigger_r: u8,
}

fn to_i16(v: f32) -> i16 {
    (v * 32767.0).round().clamp(-32768.0, 32767.0) as i16
}

fn to_u8_trigger(v: f32) -> u8 {
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

/// −1 … 1 → 0 … 255 with 128 at rest. `invert` flips the axis (DS4 Y grows downward).
fn to_ds4_axis(v: f32, invert: bool) -> u8 {
    let v = if invert { -v } else { v };
    (((v + 1.0) / 2.0) * 255.0).round().clamp(0.0, 255.0) as u8
}

impl PadState {
    fn sticks(&self, dz: f32) -> (f32, f32, f32, f32) {
        let (lx, ly) = radial_deadzone(self.lx, self.ly, dz);
        let (rx, ry) = radial_deadzone(self.rx, self.ry, dz);
        (lx, ly, rx, ry)
    }

    pub fn to_xreport(&self, dz: f32) -> XReport {
        let (lx, ly, rx, ry) = self.sticks(dz);
        XReport {
            buttons: self.buttons,
            left_trigger: to_u8_trigger(self.left_trigger),
            right_trigger: to_u8_trigger(self.right_trigger),
            thumb_lx: to_i16(lx),
            thumb_ly: to_i16(ly),
            thumb_rx: to_i16(rx),
            thumb_ry: to_i16(ry),
        }
    }

    pub fn to_ds4report(&self, dz: f32) -> Ds4Report {
        // DS4 button bits (ViGEm DS4_BUTTONS). Low nibble = D-pad hat.
        const SQUARE: u16 = 1 << 4;
        const CROSS: u16 = 1 << 5;
        const CIRCLE: u16 = 1 << 6;
        const TRIANGLE: u16 = 1 << 7;
        const L1: u16 = 1 << 8;
        const R1: u16 = 1 << 9;
        const L2: u16 = 1 << 10;
        const R2: u16 = 1 << 11;
        const SHARE: u16 = 1 << 12;
        const OPTIONS: u16 = 1 << 13;
        const L3: u16 = 1 << 14;
        const R3: u16 = 1 << 15;

        let b = self.buttons;
        let has = |m: u16| b & m != 0;

        let (up, down, left, right) = (has(BTN_UP), has(BTN_DOWN), has(BTN_LEFT), has(BTN_RIGHT));
        // Hat: 0=N 1=NE 2=E 3=SE 4=S 5=SW 6=W 7=NW 8=none
        let hat: u16 = match (up && !down, down && !up, left && !right, right && !left) {
            (true, false, false, true) => 1,
            (false, true, false, true) => 3,
            (false, true, true, false) => 5,
            (true, false, true, false) => 7,
            (true, false, _, _) => 0,
            (_, _, false, true) => 2,
            (false, true, _, _) => 4,
            (_, _, true, false) => 6,
            _ => 8,
        };

        let mut out = hat;
        let pairs = [
            (BTN_A, CROSS),
            (BTN_B, CIRCLE),
            (BTN_X, SQUARE),
            (BTN_Y, TRIANGLE),
            (BTN_LEFT_SHOULDER, L1),
            (BTN_RIGHT_SHOULDER, R1),
            (BTN_BACK, SHARE),
            (BTN_START, OPTIONS),
            (BTN_LEFT_THUMB, L3),
            (BTN_RIGHT_THUMB, R3),
        ];
        for (x, d) in pairs {
            if has(x) {
                out |= d;
            }
        }
        let tl = to_u8_trigger(self.left_trigger);
        let tr = to_u8_trigger(self.right_trigger);
        if tl > 30 {
            out |= L2;
        }
        if tr > 30 {
            out |= R2;
        }

        let (lx, ly, rx, ry) = self.sticks(dz);
        Ds4Report {
            thumb_lx: to_ds4_axis(lx, false),
            thumb_ly: to_ds4_axis(ly, true),
            thumb_rx: to_ds4_axis(rx, false),
            thumb_ry: to_ds4_axis(ry, true),
            buttons: out,
            special: if has(BTN_GUIDE) { 1 } else { 0 },
            trigger_l: tl,
            trigger_r: tr,
        }
    }
}

// ---------------------------------------------------------------------------
// Windows private implementation
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod win_impl {
    use super::*;
    use gilrs::{Axis, Button, EventType, GamepadId, Gilrs};
    use vigem_client::{
        Client, DS4Report, DualShock4Wired, TargetId, Xbox360Wired, XButtons, XGamepad,
    };

    /// Everything worth knowing about a pad, for diagnostics.
    pub(super) fn pad_json(gilrs: &Gilrs, id: GamepadId) -> serde_json::Value {
        let gp = gilrs.gamepad(id);
        let kind = detect_kind(gp.name(), gp.vendor_id());
        serde_json::json!({
            "gilrs_id": format!("{id:?}"),
            "name": gp.name(),
            "os_name": gp.os_name(),
            "kind": kind,
            "vendor_id": gp.vendor_id().map(|v| format!("{v:04X}")),
            "product_id": gp.product_id().map(|v| format!("{v:04X}")),
            "uuid": gp.uuid().iter().map(|b| format!("{b:02x}")).collect::<String>(),
            "connected": gp.is_connected(),
            "power": format!("{:?}", gp.power_info()),
            "mapping": format!("{:?}", gp.mapping_source()),
            "force_feedback": gp.is_ff_supported(),
        })
    }

    /// Background watcher: logs every pad that appears or disappears, and —
    /// while the Diagnostics input monitor is on — buttons and stick moves.
    pub(super) fn run_pad_watcher() {
        use crate::services::diag;
        use std::collections::HashMap;
        let mut gilrs = match Gilrs::new() {
            Ok(g) => g,
            Err(e) => {
                diag::error("pads", format!("gamepad input (gilrs/WGI) failed to start: {e:?}"), None, serde_json::Value::Null);
                return;
            }
        };
        while gilrs.next_event().is_some() {}
        let pads: Vec<serde_json::Value> = gilrs.gamepads().map(|(id, _)| pad_json(&gilrs, id)).collect();
        diag::info("pads", format!("{} controller(s) at startup", pads.len()), None, serde_json::json!({ "pads": pads }));

        let mut buckets: HashMap<(GamepadId, Axis), i8> = HashMap::new();
        let mut last_slots: Vec<u32> = xinput_slots();
        let mut tick: u32 = 0;
        diag::info("pads", format!("XInput slots in use at startup: {last_slots:?}"), None, serde_json::Value::Null);
        loop {
            tick = tick.wrapping_add(1);
            if tick % 120 == 0 {
                // ~2 s: compare what XInput sees with what WGI/gilrs sees.
                let slots = xinput_slots();
                if slots != last_slots {
                    let wgi_xbox = gilrs
                        .gamepads()
                        .filter(|(_, g)| detect_kind(g.name(), g.vendor_id()) == ControllerKind::Xbox)
                        .count();
                    let data = serde_json::json!({ "xinput_slots": slots, "xbox_pads_visible_to_xandstation": wgi_xbox });
                    if slots.len() > wgi_xbox {
                        diag::warn(
                            "pads",
                            format!(
                                "Windows reports {} Xbox/XInput controller(s) but XandStation can only read {} — HidHide is probably hiding it from XandStation",
                                slots.len(),
                                wgi_xbox
                            ),
                            None,
                            data,
                        );
                    } else {
                        diag::info("pads", format!("XInput slots in use: {slots:?}"), None, data);
                    }
                    last_slots = slots;
                }
            }
            while let Some(ev) = gilrs.next_event() {
                let name = gilrs.gamepad(ev.id).name().to_string();
                match ev.event {
                    EventType::Connected => {
                        diag::info("pads", format!("connected: {name}"), None, pad_json(&gilrs, ev.id));
                    }
                    EventType::Disconnected => {
                        buckets.retain(|(id, _), _| *id != ev.id);
                        diag::warn("pads", format!("disconnected: {name}"), None, serde_json::json!({ "gilrs_id": format!("{:?}", ev.id) }));
                    }
                    _ if !diag::input_monitor() => {}
                    EventType::ButtonPressed(b, _) => {
                        diag::log("input", diag::Level::Debug, format!("{name}: {b:?} pressed"), None, serde_json::Value::Null);
                    }
                    EventType::ButtonReleased(b, _) => {
                        diag::log("input", diag::Level::Debug, format!("{name}: {b:?} released"), None, serde_json::Value::Null);
                    }
                    EventType::ButtonChanged(b, v, _) if matches!(b, Button::LeftTrigger2 | Button::RightTrigger2) => {
                        let key = (ev.id, if b == Button::LeftTrigger2 { Axis::LeftZ } else { Axis::RightZ });
                        let bucket = diag::axis_bucket(v);
                        if buckets.insert(key, bucket) != Some(bucket) {
                            diag::log("input", diag::Level::Debug, format!("{name}: {b:?} {v:.2}"), None, serde_json::Value::Null);
                        }
                    }
                    EventType::AxisChanged(a, v, _) => {
                        let bucket = diag::axis_bucket(v);
                        if buckets.insert((ev.id, a), bucket) != Some(bucket) {
                            diag::log("input", diag::Level::Debug, format!("{name}: {a:?} {v:+.2}"), None, serde_json::Value::Null);
                        }
                    }
                    _ => {}
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
    }

    /// Snapshot the list of currently connected gamepads.
    pub(super) async fn do_enumerate() -> Vec<PhysicalController> {
        let wgi = tokio::task::spawn_blocking(|| {
            let mut gilrs = match Gilrs::new() {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("[xandstation] controller_proxy: gilrs init failed: {e:?}");
                    return vec![];
                }
            };
            while gilrs.next_event().is_some() {}

            gilrs
                .gamepads()
                .map(|(id, gp)| {
                    let kind = detect_kind(gp.name(), gp.vendor_id());
                    PhysicalController {
                        id: format!("{id:?}"),
                        name: gp.name().to_string(),
                        native_xinput: kind == ControllerKind::Xbox,
                        kind,
                        vendor_id: gp.vendor_id(),
                        product_id: gp.product_id(),
                        via: "wgi".to_string(),
                    }
                })
                .collect()
        })
        .await
        .unwrap_or_default();
        // Xbox pads only XInput can see (e.g. hidden from us by HidHide).
        merge_xinput(wgi, &xinput_slots())
    }

    /// Best connected pad for `source`, by rank then by gilrs order.
    pub(super) fn pick_pad(gilrs: &Gilrs, source: SourceFamily) -> Option<(GamepadId, String)> {
        gilrs
            .gamepads()
            .filter(|(_, gp)| gp.is_connected())
            .filter_map(|(id, gp)| {
                let kind = detect_kind(gp.name(), gp.vendor_id());
                source_rank(source, kind).map(|r| (r, id, gp.name().to_string()))
            })
            .min_by_key(|(r, _, _)| *r)
            .map(|(_, id, name)| (id, name))
    }

    fn apply_button(state: &mut PadState, btn: Button, pressed: bool, value: f32) {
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
                state.left_trigger = value.clamp(0.0, 1.0);
                return;
            }
            Button::RightTrigger2 => {
                state.right_trigger = value.clamp(0.0, 1.0);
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

    fn apply_axis(state: &mut PadState, axis: Axis, value: f32) {
        match axis {
            Axis::LeftStickX => state.lx = value,
            Axis::LeftStickY => state.ly = value,
            Axis::RightStickX => state.rx = value,
            Axis::RightStickY => state.ry = value,
            // gilrs trigger axes: −1.0 (idle) … 1.0 (full)
            Axis::LeftZ => state.left_trigger = ((value + 1.0) / 2.0).clamp(0.0, 1.0),
            Axis::RightZ => state.right_trigger = ((value + 1.0) / 2.0).clamp(0.0, 1.0),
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

    enum Target {
        X360(Xbox360Wired<Client>),
        Ds4(DualShock4Wired<Client>),
    }

    impl Target {
        fn create(kind: VirtualTarget) -> Result<Self, String> {
            let client = Client::connect().map_err(|e| {
                format!("ViGEmBus isn't reachable ({e:?}). Install it in Settings → Controllers.")
            })?;
            let mut t = match kind {
                VirtualTarget::Xbox360 => {
                    Target::X360(Xbox360Wired::new(client, TargetId::XBOX360_WIRED))
                }
                VirtualTarget::DualShock4 => {
                    Target::Ds4(DualShock4Wired::new(client, TargetId::DUALSHOCK4_WIRED))
                }
            };
            let r = match &mut t {
                Target::X360(x) => x.plugin().and_then(|_| x.wait_ready()),
                Target::Ds4(d) => d.plugin().and_then(|_| d.wait_ready()),
            };
            r.map_err(|e| format!("Couldn't plug in the virtual controller: {e:?}"))?;
            Ok(t)
        }

        fn push(&mut self, state: &PadState, dz: f32) -> Result<(), vigem_client::Error> {
            match self {
                Target::X360(x) => {
                    let r = state.to_xreport(dz);
                    x.update(&XGamepad {
                        buttons: XButtons { raw: r.buttons },
                        left_trigger: r.left_trigger,
                        right_trigger: r.right_trigger,
                        thumb_lx: r.thumb_lx,
                        thumb_ly: r.thumb_ly,
                        thumb_rx: r.thumb_rx,
                        thumb_ry: r.thumb_ry,
                    })
                }
                Target::Ds4(d) => {
                    let r = state.to_ds4report(dz);
                    d.update(&DS4Report {
                        thumb_lx: r.thumb_lx,
                        thumb_ly: r.thumb_ly,
                        thumb_rx: r.thumb_rx,
                        thumb_ry: r.thumb_ry,
                        buttons: r.buttons,
                        special: r.special,
                        trigger_l: r.trigger_l,
                        trigger_r: r.trigger_r,
                    })
                }
            }
        }
    }

    pub(super) fn run_proxy_thread(
        stop: Arc<AtomicBool>,
        game_id: String,
        opts: ProxyOptions,
        ready: std::sync::mpsc::Sender<ProxyStartReport>,
    ) {
        use crate::services::diag;
        use serde_json::json;
        let gid = Some(game_id.as_str());
        let started = std::time::Instant::now();
        let fail = |msg: String| {
            diag::error("layer", format!("virtual pad failed: {msg}"), gid, json!({ "target": format!("{:?}", opts.target) }));
            let _ = ready.send(ProxyStartReport { ready: false, source_name: None, error: Some(msg) });
        };

        let mut gilrs = match Gilrs::new() {
            Ok(g) => g,
            Err(e) => return fail(format!("gamepad input init failed: {e:?}")),
        };
        while gilrs.next_event().is_some() {}

        let mut target = match Target::create(opts.target) {
            Ok(t) => t,
            Err(e) => return fail(e),
        };

        let mut state = PadState::default();
        let _ = target.push(&state, opts.deadzone);

        let mut bound = pick_pad(&gilrs, opts.source);
        diag::info(
            "layer",
            format!(
                "virtual {:?} plugged in; reading from {}",
                opts.target,
                bound.as_ref().map(|(_, n)| format!("'{n}'")).unwrap_or_else(|| "no pad yet (waiting)".into())
            ),
            gid,
            json!({
                "target": format!("{:?}", opts.target),
                "source_family": opts.source,
                "deadzone": opts.deadzone,
                "source_pad": bound.as_ref().map(|(id, _)| pad_json(&gilrs, *id)),
                "ready_ms": started.elapsed().as_millis() as u64,
            }),
        );
        let _ = ready.send(ProxyStartReport {
            ready: true,
            source_name: bound.as_ref().map(|(_, n)| n.clone()),
            error: None,
        });

        let mut ticks: u32 = 0;
        let mut last_pushed = state;
        // Session stats, logged when the thread exits.
        let (mut input_events, mut disconnects, mut rebinds, mut pushes) = (0u64, 0u32, 0u32, 0u64);
        let mut push_error: Option<String> = None;
        let mut worst_gap_ms: u128 = 0;
        let mut last_loop = std::time::Instant::now();
        loop {
            let gap = last_loop.elapsed().as_millis();
            worst_gap_ms = worst_gap_ms.max(gap);
            last_loop = std::time::Instant::now();
            if stop.load(Ordering::Relaxed) {
                break;
            }

            while let Some(ev) = gilrs.next_event() {
                let bound_id = bound.as_ref().map(|(id, _)| *id);
                match bound_id {
                    Some(id) if ev.id == id => match ev.event {
                        EventType::Disconnected => {
                            disconnects += 1;
                            diag::warn(
                                "layer",
                                "source pad disconnected; virtual pad stays plugged in, waiting for it to come back",
                                gid,
                                json!({ "pad": bound.as_ref().map(|(_, n)| n.clone()), "after_s": started.elapsed().as_secs() }),
                            );
                            state = PadState::default();
                            bound = None;
                        }
                        EventType::ButtonPressed(b, _) => { input_events += 1; apply_button(&mut state, b, true, 1.0) }
                        EventType::ButtonReleased(b, _) => { input_events += 1; apply_button(&mut state, b, false, 0.0) }
                        EventType::ButtonChanged(b, v, _) => { input_events += 1; apply_button(&mut state, b, v > 0.1, v) }
                        EventType::AxisChanged(a, v, _) => { input_events += 1; apply_axis(&mut state, a, v) }
                        _ => {}
                    },
                    None if matches!(ev.event, EventType::Connected) => {
                        bound = pick_pad(&gilrs, opts.source);
                        if let Some((id, n)) = &bound {
                            rebinds += 1;
                            diag::info("layer", format!("source pad back: '{n}'"), gid, json!({ "pad": pad_json(&gilrs, *id) }));
                            state = PadState::default();
                        }
                    }
                    _ => {}
                }
            }

            // Belt and braces: re-scan every ~1 s while unbound in case a
            // Connected event was missed.
            ticks = ticks.wrapping_add(1);
            if bound.is_none() && ticks % 250 == 0 {
                bound = pick_pad(&gilrs, opts.source);
                if let Some((id, n)) = &bound {
                    rebinds += 1;
                    diag::info("layer", format!("source pad found by rescan: '{n}'"), gid, json!({ "pad": pad_json(&gilrs, *id) }));
                }
            }

            // Push on change, and at least every ~100 ms as a keep-alive.
            if state != last_pushed || ticks % 25 == 0 {
                if let Err(e) = target.push(&state, opts.deadzone) {
                    diag::error("layer", format!("virtual pad update failed: {e:?}"), gid, serde_json::Value::Null);
                    push_error = Some(format!("{e:?}"));
                    break;
                }
                pushes += 1;
                last_pushed = state;
            }

            std::thread::sleep(std::time::Duration::from_millis(4));
        }

        diag::info(
            "session",
            format!(
                "virtual pad unplugged after {}s ({} input events, {} disconnects, {} reconnects)",
                started.elapsed().as_secs(),
                input_events,
                disconnects,
                rebinds
            ),
            gid,
            json!({
                "duration_s": started.elapsed().as_secs(),
                "input_events": input_events,
                "disconnects": disconnects,
                "reconnects": rebinds,
                "reports_sent": pushes,
                "worst_loop_gap_ms": worst_gap_ms as u64,
                "push_error": push_error,
                "target": format!("{:?}", opts.target),
            }),
        );
        // `target` drops here → ViGEmBus unplugs the virtual pad.
    }
}

// ---------------------------------------------------------------------------
// Shared ControllerProxies state (all platforms)
// ---------------------------------------------------------------------------

#[cfg(windows)]
struct ProxyHandle {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// Registered as Tauri managed state in `lib.rs`.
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

/// Snapshot of connected gamepads. Empty on non-Windows.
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

/// Start the background pad watcher (logs connects/disconnects to the
/// diagnostics log). Call once at startup.
pub fn start_pad_watcher() {
    #[cfg(windows)]
    {
        let _ = std::thread::Builder::new()
            .name("pad-watcher".into())
            .spawn(win_impl::run_pad_watcher);
    }
}

/// Start a translation proxy for `game_id` and wait (up to 5 s) until the
/// virtual pad is plugged in, plus a short settle so Windows finishes
/// registering it before the game enumerates input devices.
pub async fn start_proxy(
    proxies: &ControllerProxies,
    game_id: &str,
    opts: ProxyOptions,
) -> anyhow::Result<ProxyStartReport> {
    #[cfg(windows)]
    {
        // A stale proxy for this game (e.g. after a crash) is replaced.
        stop_proxy(proxies, game_id).await;

        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop);
        let game_id_owned = game_id.to_string();
        let (tx, rx) = std::sync::mpsc::channel::<ProxyStartReport>();

        let thread = std::thread::Builder::new()
            .name(format!("ctrl-proxy-{game_id}"))
            .spawn(move || win_impl::run_proxy_thread(stop_clone, game_id_owned, opts, tx))?;

        proxies.inner.lock().await.insert(
            game_id.to_string(),
            ProxyHandle { stop, thread: Some(thread) },
        );

        let report = tokio::task::spawn_blocking(move || {
            rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap_or(ProxyStartReport {
                ready: false,
                source_name: None,
                error: Some("Timed out waiting for the virtual controller.".to_string()),
            })
        })
        .await
        .unwrap_or(ProxyStartReport {
            ready: false,
            source_name: None,
            error: Some("Proxy start task failed.".to_string()),
        });

        if report.ready {
            tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
            crate::services::diag::info(
                "layer",
                "virtual pad settled (1.2 s) — game can start",
                Some(game_id),
                serde_json::Value::Null,
            );
        } else {
            stop_proxy(proxies, game_id).await;
        }
        Ok(report)
    }
    #[cfg(not(windows))]
    {
        let _ = (proxies, game_id, opts);
        Ok(ProxyStartReport {
            ready: false,
            source_name: None,
            error: Some("Controller translation is only available on Windows.".to_string()),
        })
    }
}

/// Signal the proxy for `game_id` to stop and wait for its thread to finish.
/// Idempotent.
pub async fn stop_proxy(proxies: &ControllerProxies, game_id: &str) {
    #[cfg(windows)]
    {
        let handle = proxies.inner.lock().await.remove(game_id);
        if let Some(mut handle) = handle {
            handle.stop.store(true, Ordering::Relaxed);
            if let Some(t) = handle.thread.take() {
                let _ = tokio::task::spawn_blocking(move || t.join()).await;
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (proxies, game_id);
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_detection() {
        assert_eq!(detect_kind("Xbox Controller", Some(0x045E)), ControllerKind::Xbox);
        assert_eq!(detect_kind("Wireless Controller", Some(0x054C)), ControllerKind::Ds4);
        assert_eq!(detect_kind("DualSense Wireless Controller", Some(0x054C)), ControllerKind::Ds5);
        assert_eq!(detect_kind("Pro Controller", Some(0x057E)), ControllerKind::Switch);
        assert_eq!(detect_kind("Wireless Controller", None), ControllerKind::Ds4);
        assert_eq!(detect_kind("XInput Controller #1", None), ControllerKind::Xbox);
        assert_eq!(detect_kind("8BitDo", Some(0x2DC8)), ControllerKind::Generic);
    }

    fn pad(kind: ControllerKind, via: &str) -> PhysicalController {
        PhysicalController {
            id: format!("{kind:?}"),
            name: format!("{kind:?}"),
            kind,
            native_xinput: kind == ControllerKind::Xbox,
            vendor_id: None,
            product_id: None,
            via: via.into(),
        }
    }

    #[test]
    fn xinput_only_pads_are_added_once() {
        use ControllerKind::*;
        // DS4 via WGI, an Xbox pad hidden from WGI but on XInput slot 0.
        let m = merge_xinput(vec![pad(Ds4, "wgi")], &[0]);
        assert_eq!(m.len(), 2);
        assert_eq!((m[1].kind, m[1].via.as_str(), m[1].id.as_str()), (Xbox, "xinput", "xinput-0"));
        // Xbox pad visible to WGI too → not duplicated.
        let m = merge_xinput(vec![pad(Xbox, "wgi")], &[0]);
        assert_eq!(m.len(), 1);
        // Two XInput pads, one visible → one extra.
        let m = merge_xinput(vec![pad(Xbox, "wgi")], &[0, 2]);
        assert_eq!(m.len(), 2);
        assert_eq!(m[1].id, "xinput-2");
        assert!(merge_xinput(vec![], &[]).is_empty());
    }

    #[test]
    fn source_ranking() {
        use ControllerKind::*;
        assert_eq!(source_rank(SourceFamily::Xbox, Xbox), Some(0));
        assert_eq!(source_rank(SourceFamily::Xbox, Ds4), None);
        assert_eq!(source_rank(SourceFamily::NonXbox, Xbox), None);
        assert!(source_rank(SourceFamily::NonXbox, Ds4) < source_rank(SourceFamily::NonXbox, Generic));
    }

    #[test]
    fn deadzone_zeroes_drift_and_keeps_full_range() {
        assert_eq!(radial_deadzone(0.05, -0.04, 0.08), (0.0, 0.0));
        let (x, y) = radial_deadzone(1.0, 0.0, 0.08);
        assert!((x - 1.0).abs() < 1e-6 && y == 0.0);
        let (x, _) = radial_deadzone(0.54, 0.0, 0.08);
        assert!((x - 0.5).abs() < 1e-3);
        assert_eq!(radial_deadzone(0.3, 0.3, 0.0), (0.3, 0.3));
    }

    #[test]
    fn xreport_mapping() {
        let s = PadState {
            buttons: BTN_A | BTN_UP,
            left_trigger: 1.0,
            right_trigger: 0.0,
            lx: -1.0,
            ly: 1.0,
            rx: 0.0,
            ry: 0.0,
        };
        let r = s.to_xreport(0.0);
        assert_eq!(r.buttons, BTN_A | BTN_UP);
        assert_eq!(r.left_trigger, 255);
        assert_eq!(r.right_trigger, 0);
        assert_eq!(r.thumb_lx, -32767);
        assert_eq!(r.thumb_ly, 32767);
    }

    #[test]
    fn ds4_neutral_report() {
        let r = PadState::default().to_ds4report(0.1);
        assert_eq!(r.buttons, 8, "hat must be 'none' (8) at rest");
        assert_eq!((r.thumb_lx, r.thumb_ly, r.thumb_rx, r.thumb_ry), (128, 128, 128, 128));
        assert_eq!((r.trigger_l, r.trigger_r, r.special), (0, 0, 0));
    }

    #[test]
    fn ds4_buttons_hat_and_axes() {
        let s = PadState {
            buttons: BTN_A | BTN_Y | BTN_START | BTN_UP | BTN_RIGHT | BTN_GUIDE,
            left_trigger: 0.0,
            right_trigger: 1.0,
            lx: 0.0,
            ly: 1.0, // stick up
            rx: 0.0,
            ry: 0.0,
        };
        let r = s.to_ds4report(0.0);
        assert_eq!(r.buttons & 0xF, 1, "up+right = NE");
        assert_ne!(r.buttons & (1 << 5), 0, "cross");
        assert_ne!(r.buttons & (1 << 7), 0, "triangle");
        assert_ne!(r.buttons & (1 << 13), 0, "options");
        assert_ne!(r.buttons & (1 << 11), 0, "R2 digital");
        assert_eq!(r.buttons & (1 << 10), 0, "L2 not pressed");
        assert_eq!(r.trigger_r, 255);
        assert_eq!(r.thumb_ly, 0, "DS4 Y axis: up = 0");
        assert_eq!(r.special, 1);
    }

    #[test]
    fn ds4_hat_all_directions() {
        let dir = |b: u16| PadState { buttons: b, ..Default::default() }.to_ds4report(0.0).buttons & 0xF;
        assert_eq!(dir(BTN_UP), 0);
        assert_eq!(dir(BTN_UP | BTN_RIGHT), 1);
        assert_eq!(dir(BTN_RIGHT), 2);
        assert_eq!(dir(BTN_DOWN | BTN_RIGHT), 3);
        assert_eq!(dir(BTN_DOWN), 4);
        assert_eq!(dir(BTN_DOWN | BTN_LEFT), 5);
        assert_eq!(dir(BTN_LEFT), 6);
        assert_eq!(dir(BTN_UP | BTN_LEFT), 7);
        assert_eq!(dir(BTN_UP | BTN_DOWN), 8);
    }
}
