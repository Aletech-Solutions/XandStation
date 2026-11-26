//! Input plan: decides, *before* a game launches, which controller
//! compatibility layer runs for it.
//!
//! The user picks what they are holding in Settings (or next to the Play
//! button): keyboard & mouse, an Xbox controller, a PlayStation controller,
//! or "auto" (detect from whatever is plugged in). A game can still carry a
//! per-game override (key mapping, force virtual Xbox 360, force virtual
//! DualShock 4, DS4Windows, raw). This module combines those into one
//! [`InputPlan`] that both the launcher and the UI preview use, so what the
//! UI says will happen is exactly what the launcher does.
//!
//! Everything here is pure (no I/O) so it is unit-tested on every platform.

use serde::{Deserialize, Serialize};

use crate::services::controller_proxy::ControllerKind;

// ---------------------------------------------------------------------------
// Inputs
// ---------------------------------------------------------------------------

/// What the user says they are playing with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputDevice {
    Auto,
    Keyboard,
    Xbox,
    Playstation,
}

impl InputDevice {
    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "keyboard" => Self::Keyboard,
            "xbox" => Self::Xbox,
            "playstation" | "ds4" | "ps4" => Self::Playstation,
            _ => Self::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Keyboard => "keyboard",
            Self::Xbox => "xbox",
            Self::Playstation => "playstation",
        }
    }
}

/// How a PlayStation pad is turned into an Xbox pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ds4Backend {
    /// XandStation's own ViGEm layer (no extra app).
    Builtin,
    /// The external DS4Windows app.
    Ds4windows,
}

impl Ds4Backend {
    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "ds4windows" => Self::Ds4windows,
            _ => Self::Builtin,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::Ds4windows => "ds4windows",
        }
    }
}

/// Which physical pad a translation thread reads from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceFamily {
    /// Any non-Xbox pad, Sony pads first (DS4, DualSense, then Switch/generic).
    NonXbox,
    /// Xbox-family pads only.
    Xbox,
}

/// The layer that runs while the game is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    /// No translation. The pad (if any) reaches the game as-is.
    Native,
    /// Built-in ViGEm proxy → virtual Xbox 360 (XInput).
    VirtualXbox,
    /// Built-in ViGEm proxy → virtual DualShock 4 (DirectInput/HID).
    VirtualDs4,
    /// External DS4Windows app.
    Ds4Windows,
    /// Gamepad buttons → keyboard keys.
    Keymap,
}

/// Everything the resolver needs. Gathered by `commands::controller`.
#[derive(Debug, Clone)]
pub struct PlanInputs<'a> {
    pub device: InputDevice,
    pub ds4_backend: Ds4Backend,
    /// The game's `controller_translation` column (None = follow device).
    pub game_override: Option<&'a str>,
    /// Kinds of the physical pads connected right now.
    pub connected: &'a [ControllerKind],
    /// ViGEmBus is installed and usable.
    pub vigem_ok: bool,
    /// A DS4Windows.exe path is configured.
    pub ds4windows_configured: bool,
    /// The game has at least one key-mapping row.
    pub has_key_mappings: bool,
    /// User wants the physical pad hidden from games while translating.
    pub hide_physical_pref: bool,
    /// HidHide is installed.
    pub hidhide_installed: bool,
    /// Set when the game runs in an emulator XandStation configures itself
    /// (PCSX2, RPCS3, Xenia, …): its display name. Such emulators read Xbox
    /// and PlayStation pads natively, so no virtual pad is needed.
    pub emulator: Option<&'a str>,
}

// ---------------------------------------------------------------------------
// Output
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InputPlan {
    /// Device actually used (never `Auto`).
    pub device: InputDevice,
    /// True when `device` came from auto-detection.
    pub auto_detected: bool,
    pub layer: Layer,
    pub source: SourceFamily,
    /// Hide the physical pad with HidHide for the session.
    pub hide_physical: bool,
    /// Close a running DS4Windows before launch so it can't add stray
    /// virtual pads (they steal the "player 1" slot in older games).
    pub stop_ds4windows: bool,
    /// Short label, e.g. "PlayStation → virtual Xbox 360".
    pub title: String,
    /// One sentence on what happens.
    pub detail: String,
    /// Things the user should fix (missing driver, no mapping, …).
    pub warnings: Vec<String>,
}

// ---------------------------------------------------------------------------
// Resolver
// ---------------------------------------------------------------------------

fn detect_device(connected: &[ControllerKind]) -> InputDevice {
    let has = |k: fn(&ControllerKind) -> bool| connected.iter().any(k);
    if has(|k| matches!(k, ControllerKind::Ds4 | ControllerKind::Ds5)) {
        InputDevice::Playstation
    } else if has(|k| matches!(k, ControllerKind::Xbox)) {
        InputDevice::Xbox
    } else if has(|k| matches!(k, ControllerKind::Switch | ControllerKind::Generic)) {
        // Any other non-XInput pad needs the same treatment as a DS4.
        InputDevice::Playstation
    } else {
        InputDevice::Keyboard
    }
}

fn device_label(d: InputDevice) -> &'static str {
    match d {
        InputDevice::Keyboard => "Keyboard & mouse",
        InputDevice::Xbox => "Xbox controller",
        InputDevice::Playstation => "PlayStation controller",
        InputDevice::Auto => "Auto",
    }
}

struct Draft {
    layer: Layer,
    title: String,
    detail: String,
    warnings: Vec<String>,
}

fn native(device: InputDevice) -> Draft {
    let (title, detail) = match device {
        InputDevice::Keyboard => (
            "Keyboard & mouse".to_string(),
            "No controller translation. DS4Windows is closed so no virtual pad sends stray input."
                .to_string(),
        ),
        InputDevice::Xbox => (
            "Xbox controller · native XInput".to_string(),
            "Your Xbox pad goes straight to the game. DS4Windows is closed so your pad stays player 1."
                .to_string(),
        ),
        _ => (
            "PlayStation controller · raw input".to_string(),
            "No translation: the game sees the DualShock/DualSense directly (DirectInput)."
                .to_string(),
        ),
    };
    Draft { layer: Layer::Native, title, detail, warnings: vec![] }
}

fn virtual_xbox(source_label: &str) -> Draft {
    Draft {
        layer: Layer::VirtualXbox,
        title: format!("{source_label} → virtual Xbox 360"),
        detail: "Built-in layer: a virtual Xbox 360 pad is plugged in before the game starts \
                 and stays connected if the controller drops, so XInput games like GTA IV keep it as player 1."
            .to_string(),
        warnings: vec![],
    }
}

fn virtual_ds4() -> Draft {
    Draft {
        layer: Layer::VirtualDs4,
        title: "Xbox → virtual DualShock 4".to_string(),
        detail: "For older DirectInput-only games: a virtual DualShock 4 gives separate triggers \
                 and a standard button layout instead of the Xbox pad's shared trigger axis."
            .to_string(),
        warnings: vec![],
    }
}

fn ds4windows_draft() -> Draft {
    Draft {
        layer: Layer::Ds4Windows,
        title: "PlayStation → DS4Windows".to_string(),
        detail: "DS4Windows starts before the game with your DS4Windows profile and closes when the game exits."
            .to_string(),
        warnings: vec![],
    }
}

/// An emulator XandStation configures: it reads the pad itself, we only
/// point its player 1 at the chosen device before launch.
fn emulator_native(device: InputDevice, emu: &str) -> Draft {
    let (title, detail) = match device {
        InputDevice::Keyboard => (
            format!("Keyboard & mouse · {emu} keyboard controls"),
            format!("{emu}'s player 1 is switched to keyboard controls before the game starts."),
        ),
        InputDevice::Xbox => (
            format!("Xbox controller · {emu} set up for it"),
            format!("{emu}'s player 1 is pointed at your Xbox pad before the game starts. DS4Windows is closed so the pad isn't seen twice."),
        ),
        _ => (
            format!("PlayStation controller · {emu} reads it directly"),
            format!("{emu} talks to the DualShock/DualSense itself (buttons, rumble, PlayStation layout); its player 1 is pointed at it before the game starts. DS4Windows is closed so the pad isn't seen twice."),
        ),
    };
    Draft { layer: Layer::Native, title, detail, warnings: vec![] }
}

/// The built-in PlayStation path, falling back gracefully when ViGEmBus is
/// missing.
fn playstation_builtin(i: &PlanInputs) -> Draft {
    if i.vigem_ok {
        return virtual_xbox("PlayStation");
    }
    if i.ds4windows_configured {
        let mut d = ds4windows_draft();
        d.warnings.push(
            "ViGEmBus isn't installed, so DS4Windows is used instead. Install ViGEmBus in Settings to use the built-in layer."
                .to_string(),
        );
        return d;
    }
    let mut d = native(InputDevice::Playstation);
    d.warnings.push(
        "ViGEmBus isn't installed, so the controller can't be turned into an Xbox pad. Install it in Settings → Controllers."
            .to_string(),
    );
    d
}

fn playstation_ds4windows(i: &PlanInputs) -> Draft {
    if i.ds4windows_configured {
        return ds4windows_draft();
    }
    let mut d = playstation_builtin(i);
    d.warnings.insert(
        0,
        "DS4Windows path isn't set, so the built-in layer is used. Set it in Settings → Controllers."
            .to_string(),
    );
    d
}

pub fn resolve(i: &PlanInputs) -> InputPlan {
    let auto_detected = i.device == InputDevice::Auto;
    let device = if auto_detected { detect_device(i.connected) } else { i.device };

    let source = match device {
        InputDevice::Xbox => SourceFamily::Xbox,
        _ => SourceFamily::NonXbox,
    };

    let ov = i.game_override.map(str::trim).filter(|s| !s.is_empty() && *s != "default");

    let mut draft = match (ov, device) {
        // Keyboard wins over every override: there is no pad to translate.
        (_, InputDevice::Keyboard) => {
            let mut d = match i.emulator {
                Some(emu) => emulator_native(InputDevice::Keyboard, emu),
                None => native(InputDevice::Keyboard),
            };
            if matches!(ov, Some("keymap")) {
                d.detail = "Keyboard selected, so this game's controller→key mapping is not started."
                    .to_string();
            }
            d
        }

        (Some("never"), dev) => {
            let mut d = native(dev);
            d.title = format!("{} · raw input (per-game)", device_label(dev));
            d.detail = "This game is set to never translate (e.g. for anti-cheat). The pad reaches the game untouched."
                .to_string();
            d
        }

        (Some("keymap"), dev) => {
            if i.has_key_mappings {
                Draft {
                    layer: Layer::Keymap,
                    title: format!("{} → keyboard keys", device_label(dev)),
                    detail: "Controller buttons are sent as the keys set in this game's key mapping."
                        .to_string(),
                    warnings: vec![],
                }
            } else {
                let mut d = native(dev);
                d.warnings.push(
                    "This game is set to key mapping but has no keys configured. Open Edit Game → Controller to add them."
                        .to_string(),
                );
                d
            }
        }

        (Some("always"), InputDevice::Xbox) => {
            let mut d = native(InputDevice::Xbox);
            d.detail = "An Xbox pad already speaks XInput, so no virtual Xbox 360 is needed.".to_string();
            d
        }
        (Some("always"), _) => {
            if i.vigem_ok {
                virtual_xbox("PlayStation")
            } else {
                playstation_builtin(i)
            }
        }

        (Some("dinput"), InputDevice::Xbox) => {
            if i.vigem_ok {
                virtual_ds4()
            } else {
                let mut d = native(InputDevice::Xbox);
                d.warnings.push(
                    "ViGEmBus isn't installed, so the virtual DualShock 4 can't be created. Install it in Settings → Controllers."
                        .to_string(),
                );
                d
            }
        }
        (Some("dinput"), _) => {
            let mut d = native(InputDevice::Playstation);
            d.detail = "This game wants DirectInput, which a PlayStation pad already is, so it is passed through raw."
                .to_string();
            d
        }

        (Some("ds4windows"), InputDevice::Playstation) => playstation_ds4windows(i),
        (Some("ds4windows"), dev) => {
            let mut d = native(dev);
            d.detail = format!(
                "{} — DS4Windows is only for PlayStation pads, so it isn't started.",
                d.detail.trim_end_matches('.')
            );
            d
        }

        // Emulators we set up read every pad natively: no translation layer.
        (_, dev) if i.emulator.is_some() => emulator_native(dev, i.emulator.unwrap_or_default()),

        // Default: follow the device.
        (_, InputDevice::Xbox) => native(InputDevice::Xbox),
        (_, _) => match i.ds4_backend {
            Ds4Backend::Builtin => playstation_builtin(i),
            Ds4Backend::Ds4windows => playstation_ds4windows(i),
        },
    };

    // A pad was chosen but none of that family is connected: say so, but
    // still prepare the layer (a virtual pad survives a late connect).
    let family_connected = match device {
        InputDevice::Keyboard | InputDevice::Auto => true,
        InputDevice::Xbox => i.connected.iter().any(|k| matches!(k, ControllerKind::Xbox)),
        InputDevice::Playstation => i.connected.iter().any(|k| !matches!(k, ControllerKind::Xbox)),
    };
    if !family_connected {
        draft.warnings.push(format!(
            "No {} is connected right now. Connect it before the game finishes loading.",
            device_label(device).to_lowercase()
        ));
    }

    let translating = matches!(draft.layer, Layer::VirtualXbox | Layer::VirtualDs4);
    let hide_physical = translating && i.hide_physical_pref && i.hidhide_installed;
    if translating && i.hide_physical_pref && !i.hidhide_installed {
        draft.warnings.push(
            "\"Hide the real controller\" is on but HidHide isn't installed, so the game may see both pads."
                .to_string(),
        );
    }

    if auto_detected {
        draft.title = format!("Auto · {}", draft.title);
    }

    InputPlan {
        device,
        auto_detected,
        layer: draft.layer,
        source,
        hide_physical,
        stop_ds4windows: draft.layer != Layer::Ds4Windows,
        title: draft.title,
        detail: draft.detail,
        warnings: draft.warnings,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use ControllerKind as K;

    fn inputs<'a>(device: InputDevice, connected: &'a [ControllerKind]) -> PlanInputs<'a> {
        PlanInputs {
            device,
            ds4_backend: Ds4Backend::Builtin,
            game_override: None,
            connected,
            vigem_ok: true,
            ds4windows_configured: true,
            has_key_mappings: false,
            hide_physical_pref: false,
            hidhide_installed: false,
            emulator: None,
        }
    }

    fn emu<'a>(device: InputDevice, connected: &'a [ControllerKind]) -> PlanInputs<'a> {
        PlanInputs { emulator: Some("PCSX2"), ..inputs(device, connected) }
    }

    // --- emulated games, with mocked pads ------------------------------------

    #[test]
    fn emulator_playstation_pad_needs_no_virtual_xbox() {
        for pads in [&[K::Ds4][..], &[K::Ds5], &[K::Ds4, K::Xbox]] {
            let p = resolve(&emu(InputDevice::Playstation, pads));
            assert_eq!(p.layer, Layer::Native, "{pads:?}");
            assert!(p.stop_ds4windows, "DS4Windows would add a second pad");
            assert!(!p.hide_physical);
            assert!(p.title.contains("PCSX2"), "{}", p.title);
            assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        }
    }

    #[test]
    fn emulator_playstation_ignores_ds4windows_backend() {
        let mut i = emu(InputDevice::Playstation, &[K::Ds4]);
        i.ds4_backend = Ds4Backend::Ds4windows;
        assert_eq!(resolve(&i).layer, Layer::Native);
    }

    #[test]
    fn emulator_xbox_and_keyboard_are_native() {
        let x = resolve(&emu(InputDevice::Xbox, &[K::Xbox]));
        assert_eq!((x.layer, x.source), (Layer::Native, SourceFamily::Xbox));
        assert!(x.title.starts_with("Xbox controller · PCSX2"));
        let k = resolve(&emu(InputDevice::Keyboard, &[K::Ds4, K::Xbox]));
        assert_eq!(k.layer, Layer::Native);
        assert!(k.title.contains("keyboard controls"));
    }

    #[test]
    fn emulator_auto_detects_from_mocked_pads() {
        let cases: [(&[ControllerKind], InputDevice); 5] = [
            (&[K::Xbox], InputDevice::Xbox),
            (&[K::Ds4], InputDevice::Playstation),
            (&[K::Xbox, K::Ds5], InputDevice::Playstation),
            (&[K::Switch], InputDevice::Playstation),
            (&[], InputDevice::Keyboard),
        ];
        for (pads, want) in cases {
            let p = resolve(&emu(InputDevice::Auto, pads));
            assert_eq!(p.device, want, "{pads:?}");
            assert_eq!(p.layer, Layer::Native, "{pads:?}");
            assert!(p.auto_detected && p.title.starts_with("Auto · "));
        }
    }

    #[test]
    fn emulator_warns_when_the_chosen_pad_is_missing() {
        let p = resolve(&emu(InputDevice::Xbox, &[K::Ds4]));
        assert_eq!(p.warnings.len(), 1);
        assert!(p.warnings[0].contains("xbox controller"));
    }

    #[test]
    fn emulator_per_game_override_still_wins() {
        let mut i = emu(InputDevice::Playstation, &[K::Ds4]);
        i.game_override = Some("always");
        assert_eq!(resolve(&i).layer, Layer::VirtualXbox);
        i.game_override = Some("never");
        assert_eq!(resolve(&i).layer, Layer::Native);
        i.game_override = Some("default");
        assert!(resolve(&i).title.contains("PCSX2"));
    }

    #[test]
    fn keyboard_is_native_and_closes_ds4windows() {
        let p = resolve(&inputs(InputDevice::Keyboard, &[K::Ds4]));
        assert_eq!(p.layer, Layer::Native);
        assert!(p.stop_ds4windows);
        assert!(p.warnings.is_empty());
    }

    #[test]
    fn keyboard_ignores_per_game_overrides() {
        for ov in ["always", "dinput", "ds4windows", "keymap", "never"] {
            let mut i = inputs(InputDevice::Keyboard, &[]);
            i.game_override = Some(ov);
            i.has_key_mappings = true;
            assert_eq!(resolve(&i).layer, Layer::Native, "override {ov}");
        }
    }

    #[test]
    fn xbox_default_is_native_passthrough() {
        let p = resolve(&inputs(InputDevice::Xbox, &[K::Xbox]));
        assert_eq!(p.layer, Layer::Native);
        assert_eq!(p.source, SourceFamily::Xbox);
        assert!(p.stop_ds4windows);
    }

    #[test]
    fn playstation_builtin_uses_virtual_xbox() {
        let p = resolve(&inputs(InputDevice::Playstation, &[K::Ds4]));
        assert_eq!(p.layer, Layer::VirtualXbox);
        assert_eq!(p.source, SourceFamily::NonXbox);
        assert!(p.warnings.is_empty());
    }

    #[test]
    fn playstation_ds4windows_backend() {
        let mut i = inputs(InputDevice::Playstation, &[K::Ds4]);
        i.ds4_backend = Ds4Backend::Ds4windows;
        let p = resolve(&i);
        assert_eq!(p.layer, Layer::Ds4Windows);
        assert!(!p.stop_ds4windows);
    }

    #[test]
    fn ds4windows_backend_without_path_falls_back_to_builtin() {
        let mut i = inputs(InputDevice::Playstation, &[K::Ds4]);
        i.ds4_backend = Ds4Backend::Ds4windows;
        i.ds4windows_configured = false;
        let p = resolve(&i);
        assert_eq!(p.layer, Layer::VirtualXbox);
        assert_eq!(p.warnings.len(), 1);
    }

    #[test]
    fn no_vigem_falls_back_to_ds4windows_then_native() {
        let mut i = inputs(InputDevice::Playstation, &[K::Ds4]);
        i.vigem_ok = false;
        assert_eq!(resolve(&i).layer, Layer::Ds4Windows);
        i.ds4windows_configured = false;
        let p = resolve(&i);
        assert_eq!(p.layer, Layer::Native);
        assert!(!p.warnings.is_empty());
    }

    #[test]
    fn dinput_override_makes_xbox_a_virtual_ds4() {
        let mut i = inputs(InputDevice::Xbox, &[K::Xbox]);
        i.game_override = Some("dinput");
        let p = resolve(&i);
        assert_eq!(p.layer, Layer::VirtualDs4);
        assert_eq!(p.source, SourceFamily::Xbox);
    }

    #[test]
    fn dinput_override_passes_playstation_through() {
        let mut i = inputs(InputDevice::Playstation, &[K::Ds4]);
        i.game_override = Some("dinput");
        assert_eq!(resolve(&i).layer, Layer::Native);
    }

    #[test]
    fn always_override_is_noop_for_xbox() {
        let mut i = inputs(InputDevice::Xbox, &[K::Xbox]);
        i.game_override = Some("always");
        assert_eq!(resolve(&i).layer, Layer::Native);
    }

    #[test]
    fn keymap_needs_mappings() {
        let mut i = inputs(InputDevice::Xbox, &[K::Xbox]);
        i.game_override = Some("keymap");
        let p = resolve(&i);
        assert_eq!(p.layer, Layer::Native);
        assert_eq!(p.warnings.len(), 1);
        i.has_key_mappings = true;
        let p = resolve(&i);
        assert_eq!(p.layer, Layer::Keymap);
        assert_eq!(p.source, SourceFamily::Xbox);
    }

    #[test]
    fn never_override_is_native() {
        let mut i = inputs(InputDevice::Playstation, &[K::Ds4]);
        i.game_override = Some("never");
        assert_eq!(resolve(&i).layer, Layer::Native);
    }

    #[test]
    fn ds4windows_override_ignored_for_xbox() {
        let mut i = inputs(InputDevice::Xbox, &[K::Xbox]);
        i.game_override = Some("ds4windows");
        let p = resolve(&i);
        assert_eq!(p.layer, Layer::Native);
        assert!(p.stop_ds4windows);
    }

    #[test]
    fn auto_detection_prefers_playstation_then_xbox() {
        let p = resolve(&inputs(InputDevice::Auto, &[K::Xbox, K::Ds5]));
        assert_eq!(p.device, InputDevice::Playstation);
        assert!(p.auto_detected);
        assert!(p.title.starts_with("Auto · "));
        assert_eq!(resolve(&inputs(InputDevice::Auto, &[K::Xbox])).device, InputDevice::Xbox);
        assert_eq!(resolve(&inputs(InputDevice::Auto, &[])).device, InputDevice::Keyboard);
        assert_eq!(
            resolve(&inputs(InputDevice::Auto, &[K::Switch])).device,
            InputDevice::Playstation
        );
    }

    #[test]
    fn warns_when_selected_pad_is_missing() {
        let p = resolve(&inputs(InputDevice::Playstation, &[K::Xbox]));
        assert_eq!(p.layer, Layer::VirtualXbox);
        assert!(p.warnings.iter().any(|w| w.contains("connected")));
        let p = resolve(&inputs(InputDevice::Xbox, &[]));
        assert!(p.warnings.iter().any(|w| w.contains("connected")));
    }

    #[test]
    fn hide_physical_only_when_translating_and_installed() {
        let mut i = inputs(InputDevice::Playstation, &[K::Ds4]);
        i.hide_physical_pref = true;
        let p = resolve(&i);
        assert!(!p.hide_physical);
        assert!(p.warnings.iter().any(|w| w.contains("HidHide")));
        i.hidhide_installed = true;
        assert!(resolve(&i).hide_physical);
        let mut x = inputs(InputDevice::Xbox, &[K::Xbox]);
        x.hide_physical_pref = true;
        x.hidhide_installed = true;
        assert!(!resolve(&x).hide_physical);
    }

    #[test]
    fn parse_round_trips() {
        for d in [InputDevice::Auto, InputDevice::Keyboard, InputDevice::Xbox, InputDevice::Playstation] {
            assert_eq!(InputDevice::parse(d.as_str()), d);
        }
        assert_eq!(InputDevice::parse("ds4"), InputDevice::Playstation);
        assert_eq!(InputDevice::parse(""), InputDevice::Auto);
        assert_eq!(Ds4Backend::parse("ds4windows"), Ds4Backend::Ds4windows);
        assert_eq!(Ds4Backend::parse("x"), Ds4Backend::Builtin);
    }
}
