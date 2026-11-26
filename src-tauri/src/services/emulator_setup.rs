//! Automatic emulator setup, run right before an emulated game launches.
//!
//! Two jobs:
//! 1. **Controllers.** Point the emulator's player 1 at whatever the user
//!    picked next to Play (keyboard, Xbox pad, PlayStation pad). Modern
//!    emulators read Xbox *and* PlayStation pads natively (SDL / XInput), so
//!    no virtual pad is needed. We only rewrite the player 1 binding block.
//! 2. **Fullscreen.** Turn on the emulator's own "start fullscreen" setting
//!    and add its fullscreen command-line flag when the profile lacks it.
//!
//! The user's own tuning is kept. When we switch an emulator from one
//! controller type to another, the block we replace is saved as a
//! *snapshot* for the type it belonged to, and restored the next time that
//! type is picked. So configuring a pad once by hand inside the emulator is
//! remembered. A template is only used when no snapshot exists yet. Every
//! file also gets a one-time `.xandstation-backup` copy before the first
//! edit.
//!
//! All the config editing is plain text-in/text-out so it is unit-tested
//! with mocked pads on every platform; [`prepare`] is the only part that
//! touches the disk, and its tests run against a fake install in a temp dir
//! built from real config files (see `fixtures/emulators`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Inputs
// ---------------------------------------------------------------------------

/// The controller type the emulator should be set up for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PadFamily {
    Keyboard,
    Xbox,
    Playstation,
}

impl PadFamily {
    pub fn label(self) -> &'static str {
        match self {
            Self::Keyboard => "keyboard",
            Self::Xbox => "Xbox controller",
            Self::Playstation => "PlayStation controller",
        }
    }
    fn slot(self) -> &'static str {
        match self {
            Self::Keyboard => "keyboard",
            Self::Xbox => "xbox",
            Self::Playstation => "playstation",
        }
    }
}

/// The pad to set up for (vid/pid when we know them, used to build the SDL
/// GUIDs that Cemu and Ryujinx bind to).
#[derive(Debug, Clone, PartialEq)]
pub struct PadInfo {
    pub family: PadFamily,
    pub vendor_id: Option<u16>,
    pub product_id: Option<u16>,
}

impl PadInfo {
    pub fn keyboard() -> Self {
        Self { family: PadFamily::Keyboard, vendor_id: None, product_id: None }
    }
    pub fn new(family: PadFamily, vendor_id: Option<u16>, product_id: Option<u16>) -> Self {
        Self { family, vendor_id, product_id }
    }
    fn is_dualsense(&self) -> bool {
        matches!(self.product_id, Some(0x0CE6) | Some(0x0DF2))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SetupOptions {
    pub controllers: bool,
    pub fullscreen: bool,
    /// Lowest-input-lag display settings (PCSX2: "Optimal Frame Pacing",
    /// i.e. no queued frames between the emulator and the screen).
    pub low_latency: bool,
}

/// What happened, for the launch toast.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SetupReport {
    /// e.g. "PCSX2: player 1 → PlayStation controller".
    pub done: Vec<String>,
    /// Problems (the game still launches).
    pub notes: Vec<String>,
}

/// Emulators this module knows how to configure.
pub fn supports(def_id: &str) -> bool {
    matches!(def_id, "pcsx2" | "duckstation" | "rpcs3" | "xenia" | "cemu" | "ryujinx")
}

pub fn display_name(def_id: &str) -> &str {
    match def_id {
        "pcsx2" => "PCSX2",
        "duckstation" => "DuckStation",
        "rpcs3" => "RPCS3",
        "xenia" => "Xenia",
        "cemu" => "Cemu",
        "ryujinx" => "Ryujinx",
        "dolphin" => "Dolphin",
        "xemu" => "xemu",
        "retroarch" => "RetroArch",
        "yuzu" => "Yuzu",
        "project64" => "Project64",
        other => other,
    }
}

// ---------------------------------------------------------------------------
// Fullscreen command-line flags
// ---------------------------------------------------------------------------

/// The fullscreen flag(s) for an emulator, inserted before the game path.
fn fullscreen_flag(def_id: &str) -> Option<&'static [&'static str]> {
    Some(match def_id {
        "pcsx2" | "duckstation" => &["-fullscreen"],
        "cemu" | "yuzu" => &["-f"],
        "ryujinx" | "retroarch" => &["--fullscreen"],
        "xenia" => &["--fullscreen=true"],
        "xemu" => &["-full-screen"],
        "dolphin" => &["-C", "Dolphin.Display.Fullscreen=True"],
        // RPCS3 only honours its config file (set by `prepare`).
        _ => return None,
    })
}

fn has_fullscreen_arg(def_id: &str, args: &[String]) -> bool {
    args.iter().any(|a| {
        let a = a.to_ascii_lowercase();
        match def_id {
            "dolphin" => a.contains("display.fullscreen"),
            "xenia" => a.starts_with("--fullscreen"),
            "cemu" | "yuzu" => a == "-f" || a == "--fullscreen",
            "xemu" => a == "-full-screen",
            _ => a == "-fullscreen" || a == "--fullscreen",
        }
    })
}

/// Add the emulator's fullscreen flag at the front when it's missing.
/// Returns true when something was added.
pub fn ensure_fullscreen_args(def_id: &str, args: &mut Vec<String>) -> bool {
    let Some(flag) = fullscreen_flag(def_id) else { return false };
    if has_fullscreen_arg(def_id, args) {
        return false;
    }
    for (i, f) in flag.iter().enumerate() {
        args.insert(i, f.to_string());
    }
    true
}

// ---------------------------------------------------------------------------
// Small text helpers (line endings are preserved)
// ---------------------------------------------------------------------------

fn eol_of(text: &str) -> &'static str {
    if text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

fn lines(text: &str) -> Vec<String> {
    text.lines().map(|l| l.to_string()).collect()
}

fn join(lines: &[String], eol: &str, trailing: bool) -> String {
    let mut s = lines.join(eol);
    if trailing {
        s.push_str(eol);
    }
    s
}

/// `[Section]` line index range of its body: (header_idx, body_end_exclusive).
fn ini_section(ls: &[String], section: &str) -> Option<(usize, usize)> {
    let header = format!("[{section}]");
    let start = ls.iter().position(|l| l.trim() == header)?;
    let end = ls[start + 1..]
        .iter()
        .position(|l| l.trim_start().starts_with('['))
        .map(|p| start + 1 + p)
        .unwrap_or(ls.len());
    Some((start, end))
}

fn ini_key_of(line: &str) -> Option<&str> {
    let t = line.trim_start();
    if t.starts_with(';') || t.starts_with('#') {
        return None;
    }
    t.split_once('=').map(|(k, _)| k.trim())
}

pub fn ini_get(text: &str, section: &str, key: &str) -> Option<String> {
    let ls = lines(text);
    let (s, e) = ini_section(&ls, section)?;
    ls[s + 1..e]
        .iter()
        .find(|l| ini_key_of(l) == Some(key))
        .and_then(|l| l.split_once('=').map(|(_, v)| v.trim().to_string()))
}

/// Set `key = value` in `[section]` (creating either as needed).
pub fn ini_set(text: &str, section: &str, key: &str, value: &str) -> String {
    let eol = eol_of(text);
    let trailing = text.ends_with('\n') || text.is_empty();
    let mut ls = lines(text);
    let new_line = format!("{key} = {value}");
    match ini_section(&ls, section) {
        Some((s, e)) => {
            if let Some(i) = (s + 1..e).find(|&i| ini_key_of(&ls[i]) == Some(key)) {
                ls[i] = new_line;
            } else {
                // Insert after the last non-blank line of the section.
                let mut at = e;
                while at > s + 1 && ls[at - 1].trim().is_empty() {
                    at -= 1;
                }
                ls.insert(at, new_line);
            }
        }
        None => {
            if ls.last().is_some_and(|l| !l.trim().is_empty()) {
                ls.push(String::new());
            }
            ls.push(format!("[{section}]"));
            ls.push(new_line);
        }
    }
    join(&ls, eol, trailing)
}

pub fn ini_remove(text: &str, section: &str, key: &str) -> String {
    let eol = eol_of(text);
    let trailing = text.ends_with('\n');
    let mut ls = lines(text);
    if let Some((s, e)) = ini_section(&ls, section) {
        if let Some(i) = (s + 1..e).find(|&i| ini_key_of(&ls[i]) == Some(key)) {
            ls.remove(i);
        }
    }
    join(&ls, eol, trailing)
}

/// The body lines of an ini section (without header), trimmed of blank tail.
fn ini_section_body(text: &str, section: &str) -> Option<String> {
    let ls = lines(text);
    let (s, mut e) = ini_section(&ls, section)?;
    while e > s + 1 && ls[e - 1].trim().is_empty() {
        e -= 1;
    }
    Some(ls[s + 1..e].join("\n"))
}

/// Replace a section's body with `body` (lines separated by `\n`).
fn ini_replace_body(text: &str, section: &str, body: &str) -> String {
    let eol = eol_of(text);
    let trailing = text.ends_with('\n') || text.is_empty();
    let mut ls = lines(text);
    let new_body: Vec<String> = body.lines().map(|l| l.to_string()).collect();
    match ini_section(&ls, section) {
        Some((s, mut e)) => {
            while e > s + 1 && ls[e - 1].trim().is_empty() {
                e -= 1;
            }
            ls.splice(s + 1..e, new_body);
        }
        None => {
            ls.push(format!("[{section}]"));
            ls.extend(new_body);
        }
    }
    join(&ls, eol, trailing)
}

/// Xenia-style TOML: `key = value   # comment`, keeping the comment and
/// column alignment. Adds the key under `[section]` when missing.
pub fn toml_set(text: &str, section: &str, key: &str, value: &str) -> String {
    let eol = eol_of(text);
    let trailing = text.ends_with('\n') || text.is_empty();
    let mut ls = lines(text);
    if let Some((s, e)) = ini_section(&ls, section) {
        for i in s + 1..e {
            if ini_key_of(&ls[i]) != Some(key) {
                continue;
            }
            let line = &ls[i];
            let comment_at = find_toml_comment(line);
            let (code, comment) = match comment_at {
                Some(c) => (&line[..c], &line[c..]),
                None => (line.as_str(), ""),
            };
            let mut new_code = format!("{key} = {value}");
            if !comment.is_empty() {
                // Keep the comment column: pad with spaces to the old value's
                // width, then reuse the original gap (Xenia uses a tab).
                let spaced = code.trim_end_matches('\t');
                let tabs = &code[spaced.len()..];
                let width = spaced.len().max(new_code.len() + 1);
                new_code = format!("{new_code:<width$}{tabs}");
            }
            ls[i] = format!("{new_code}{comment}");
            return join(&ls, eol, trailing);
        }
        ls.insert(s + 1, format!("{key} = {value}"));
        return join(&ls, eol, trailing);
    }
    ls.push(String::new());
    ls.push(format!("[{section}]"));
    ls.push(format!("{key} = {value}"));
    join(&ls, eol, trailing)
}

/// Byte index of a `#` comment outside a quoted string.
fn find_toml_comment(line: &str) -> Option<usize> {
    let mut in_str = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_str = !in_str,
            '#' if !in_str => return Some(i),
            _ => {}
        }
    }
    None
}

pub fn toml_get(text: &str, section: &str, key: &str) -> Option<String> {
    let ls = lines(text);
    let (s, e) = ini_section(&ls, section)?;
    ls[s + 1..e].iter().find(|l| ini_key_of(l) == Some(key)).map(|l| {
        let code = match find_toml_comment(l) {
            Some(c) => &l[..c],
            None => l.as_str(),
        };
        code.split_once('=').map(|(_, v)| v.trim().to_string()).unwrap_or_default()
    })
}

/// Set `  Key: value` (any indent) inside a YAML top-level section
/// (`Section:` at column 0). Only the first match is changed.
pub fn yaml_set_in_section(text: &str, section: &str, key: &str, value: &str) -> String {
    let eol = eol_of(text);
    let trailing = text.ends_with('\n');
    let mut ls = lines(text);
    let header = format!("{section}:");
    let Some(start) = ls.iter().position(|l| l.trim_end() == header) else {
        return text.to_string();
    };
    let end = ls[start + 1..]
        .iter()
        .position(|l| !l.is_empty() && !l.starts_with(' '))
        .map(|p| start + 1 + p)
        .unwrap_or(ls.len());
    for l in ls.iter_mut().take(end).skip(start + 1) {
        let indent = l.len() - l.trim_start().len();
        if l.trim_start().starts_with(&format!("{key}:")) {
            *l = format!("{}{key}: {value}", " ".repeat(indent));
            return join(&ls, eol, trailing);
        }
    }
    text.to_string()
}

fn xml_set(text: &str, tag: &str, value: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    if let Some(a) = text.find(&open) {
        if let Some(b) = text[a..].find(&close) {
            let mut out = String::with_capacity(text.len());
            out.push_str(&text[..a + open.len()]);
            out.push_str(value);
            out.push_str(&text[a + b..]);
            return out;
        }
    }
    text.to_string()
}

fn xml_get<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let a = text.find(&open)? + open.len();
    let b = text[a..].find(&close)? + a;
    Some(text[a..b].trim())
}

// ---------------------------------------------------------------------------
// SDL GUIDs (what Cemu and Ryujinx bind a pad by)
// ---------------------------------------------------------------------------

/// SDL's CRC-16 (poly 0xA001, init 0) over the controller name.
pub fn sdl_crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &b in data {
        let mut x = (crc ^ b as u16) & 0xFF;
        for _ in 0..8 {
            x = if x & 1 != 0 { (x >> 1) ^ 0xA001 } else { x >> 1 };
        }
        crc = x ^ (crc >> 8);
    }
    crc
}

/// 16-byte SDL joystick GUID for a pad on USB.
fn sdl_guid(vid: u16, pid: u16, version: u16, name: &str, driver: u8, data: u8) -> [u8; 16] {
    let crc = sdl_crc16(name.as_bytes());
    let mut g = [0u8; 16];
    g[0..2].copy_from_slice(&0x0003u16.to_le_bytes());
    g[2..4].copy_from_slice(&crc.to_le_bytes());
    g[4..6].copy_from_slice(&vid.to_le_bytes());
    g[8..10].copy_from_slice(&pid.to_le_bytes());
    g[12..14].copy_from_slice(&version.to_le_bytes());
    g[14] = driver;
    g[15] = data;
    g
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Ryujinx formats the GUID (CRC zeroed) as a .NET `Guid`, prefixed by the
/// index among identical pads: `0-00000003-054c-0000-c405-000000016800`.
fn ryujinx_id(mut g: [u8; 16]) -> String {
    g[2] = 0;
    g[3] = 0;
    let d1 = u32::from_le_bytes([g[0], g[1], g[2], g[3]]);
    let d2 = u16::from_le_bytes([g[4], g[5]]);
    let d3 = u16::from_le_bytes([g[6], g[7]]);
    format!("0-{d1:08x}-{d2:04x}-{d3:04x}-{}-{}", hex(&g[8..10]), hex(&g[10..16]))
}

/// Best-guess SDL GUID of the pad `p` (HIDAPI for PlayStation, XInput for Xbox).
fn guess_guid(p: &PadInfo) -> [u8; 16] {
    match p.family {
        PadFamily::Playstation => {
            let pid = p.product_id.unwrap_or(0x05C4);
            let name = if p.is_dualsense() { "PS5 Controller" } else { "PS4 Controller" };
            sdl_guid(0x054C, pid, 0x0100, name, b'h', 0)
        }
        _ => {
            let pid = p.product_id.unwrap_or(0x028E);
            sdl_guid(0x045E, pid, 0, "Xbox Controller", b'x', 1)
        }
    }
}

// ---------------------------------------------------------------------------
// Snapshots (the user's per-controller-type tuning)
// ---------------------------------------------------------------------------

/// Where per-type blocks are remembered. `None` = don't remember (tests of
/// the pure editors).
pub struct Snapshots<'a> {
    pub dir: Option<&'a Path>,
}

impl Snapshots<'_> {
    fn path(&self, emu: &str, slot: &str) -> Option<PathBuf> {
        self.dir.map(|d| d.join(format!("{emu}-{slot}.snapshot")))
    }
    fn load(&self, emu: &str, slot: &str) -> Option<String> {
        std::fs::read_to_string(self.path(emu, slot)?).ok().filter(|s| !s.trim().is_empty())
    }
    fn save(&self, emu: &str, slot: &str, body: &str) {
        if let Some(p) = self.path(emu, slot) {
            if let Some(parent) = p.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(p, body);
        }
    }
}

// ---------------------------------------------------------------------------
// PCSX2 / DuckStation  (INI, [Pad1], SDL-0/... or Keyboard/...)
// ---------------------------------------------------------------------------

const PS_PAD_SDL: &[(&str, &str)] = &[
    ("Up", "SDL-0/DPadUp"), ("Right", "SDL-0/DPadRight"), ("Down", "SDL-0/DPadDown"),
    ("Left", "SDL-0/DPadLeft"), ("Triangle", "SDL-0/FaceNorth"), ("Circle", "SDL-0/FaceEast"),
    ("Cross", "SDL-0/FaceSouth"), ("Square", "SDL-0/FaceWest"), ("Select", "SDL-0/Back"),
    ("Start", "SDL-0/Start"), ("L1", "SDL-0/LeftShoulder"), ("L2", "SDL-0/+LeftTrigger"),
    ("R1", "SDL-0/RightShoulder"), ("R2", "SDL-0/+RightTrigger"), ("L3", "SDL-0/LeftStick"),
    ("R3", "SDL-0/RightStick"), ("LUp", "SDL-0/-LeftY"), ("LRight", "SDL-0/+LeftX"),
    ("LDown", "SDL-0/+LeftY"), ("LLeft", "SDL-0/-LeftX"), ("RUp", "SDL-0/-RightY"),
    ("RRight", "SDL-0/+RightX"), ("RDown", "SDL-0/+RightY"), ("RLeft", "SDL-0/-RightX"),
    ("Analog", "SDL-0/Guide"), ("LargeMotor", "SDL-0/LargeMotor"), ("SmallMotor", "SDL-0/SmallMotor"),
];

/// PCSX2's own default keyboard layout.
const PS_PAD_KEYBOARD: &[(&str, &str)] = &[
    ("Up", "Keyboard/Up"), ("Right", "Keyboard/Right"), ("Down", "Keyboard/Down"),
    ("Left", "Keyboard/Left"), ("Triangle", "Keyboard/I"), ("Circle", "Keyboard/L"),
    ("Cross", "Keyboard/K"), ("Square", "Keyboard/J"), ("Select", "Keyboard/Backspace"),
    ("Start", "Keyboard/Return"), ("L1", "Keyboard/Q"), ("L2", "Keyboard/1"),
    ("R1", "Keyboard/E"), ("R2", "Keyboard/3"), ("L3", "Keyboard/2"), ("R3", "Keyboard/4"),
    ("LUp", "Keyboard/W"), ("LRight", "Keyboard/D"), ("LDown", "Keyboard/S"),
    ("LLeft", "Keyboard/A"), ("RUp", "Keyboard/T"), ("RRight", "Keyboard/H"),
    ("RDown", "Keyboard/G"), ("RLeft", "Keyboard/F"),
];

/// "pad" (SDL), "xinput", "keyboard" or "other", from `[Pad1] Cross`.
/// PCSX2 "Optimal Frame Pacing": `VsyncQueueSize = 0` in `[EmuCore/GS]`, so
/// a frame is shown as soon as it's ready instead of waiting behind up to two
/// queued frames (the default, 2, adds up to ~33 ms at 60 fps). Returns the
/// new text and whether it changed.
pub fn pcsx2_low_latency(ini: &str) -> (String, bool) {
    if ini_get(ini, "EmuCore/GS", "VsyncQueueSize").as_deref() == Some("0") {
        return (ini.to_string(), false);
    }
    (ini_set(ini, "EmuCore/GS", "VsyncQueueSize", "0"), true)
}

pub fn pcsx2_slot(ini: &str) -> &'static str {
    match ini_get(ini, "Pad1", "Cross") {
        Some(v) if v.starts_with("SDL-") => "pad",
        Some(v) if v.starts_with("XInput-") => "xinput",
        Some(v) if v.starts_with("Keyboard/") => "keyboard",
        _ => "other",
    }
}

/// Set PCSX2/DuckStation player 1 for `pad`. Both pad types use SDL-0, so a
/// user's SDL tuning is never touched when switching Xbox ↔ PlayStation.
pub fn pcsx2_apply(ini: &str, pad: &PadInfo, emu: &str, snaps: &Snapshots) -> (String, bool) {
    let want = if pad.family == PadFamily::Keyboard { "keyboard" } else { "pad" };
    let current = pcsx2_slot(ini);
    let mut out = ini.to_string();
    let mut changed = false;

    if current != want {
        if current == "pad" || current == "keyboard" {
            if let Some(body) = ini_section_body(ini, "Pad1") {
                snaps.save(emu, current, &body);
            }
        }
        if let Some(body) = snaps.load(emu, want) {
            out = ini_replace_body(&out, "Pad1", &body);
        } else {
            let (binds, drop): (&[(&str, &str)], &[&str]) = if want == "keyboard" {
                (PS_PAD_KEYBOARD, &["Analog", "LargeMotor", "SmallMotor"])
            } else {
                (PS_PAD_SDL, &[])
            };
            if ini_get(&out, "Pad1", "Type").is_none() {
                let ty = if emu == "duckstation" { "AnalogController" } else { "DualShock2" };
                out = ini_set(&out, "Pad1", "Type", ty);
            }
            for (k, v) in binds {
                out = ini_set(&out, "Pad1", k, v);
            }
            for k in drop {
                out = ini_remove(&out, "Pad1", k);
            }
        }
        changed = true;
    }

    // The source the bindings use must be on; XInput/DInput off so an Xbox
    // pad isn't seen twice.
    let sources: &[(&str, &str)] = if want == "keyboard" {
        &[("Keyboard", "true")]
    } else {
        &[("SDL", "true"), ("XInput", "false"), ("DInput", "false")]
    };
    for (k, v) in sources {
        if ini_get(&out, "InputSources", k).as_deref() != Some(*v) {
            out = ini_set(&out, "InputSources", k, v);
            changed = true;
        }
    }
    (out, changed)
}

// ---------------------------------------------------------------------------
// RPCS3  (YAML, "Player 1 Input:" block)
// ---------------------------------------------------------------------------

const RPCS3_KEYS: &[&str] = &[
    "Left Stick Left", "Left Stick Down", "Left Stick Right", "Left Stick Up",
    "Right Stick Left", "Right Stick Down", "Right Stick Right", "Right Stick Up",
    "Start", "Select", "PS Button", "Square", "Cross", "Circle", "Triangle",
    "Left", "Down", "Right", "Up", "R1", "R2", "R3", "L1", "L2", "L3",
];

fn rpcs3_values(handler: &str) -> [&'static str; 25] {
    match handler {
        "XInput" => [
            "LS X-", "LS Y-", "LS X+", "LS Y+", "RS X-", "RS Y-", "RS X+", "RS Y+",
            "Start", "Back", "Guide", "X", "A", "B", "Y",
            "Left", "Down", "Right", "Up", "RB", "RT", "RS", "LB", "LT", "LS",
        ],
        "Keyboard" => [
            "A", "S", "D", "W", "J", "K", "L", "I",
            "Return", "Space", "Backspace", "Z", "X", "C", "V",
            "Left", "Down", "Right", "Up", "E", "T", "G", "Q", "R", "F",
        ],
        // SDL: same names for every pad type.
        _ => [
            "LS X-", "LS Y-", "LS X+", "LS Y+", "RS X-", "RS Y-", "RS X+", "RS Y+",
            "Start", "Back", "Guide", "West", "South", "East", "North",
            "Left", "Down", "Right", "Up", "RB", "RT", "RS", "LB", "LT", "LS",
        ],
    }
}

/// Line range of the `Player 1 Input:` block.
fn rpcs3_block(ls: &[String]) -> Option<(usize, usize)> {
    let start = ls.iter().position(|l| l.trim_end() == "Player 1 Input:")?;
    let end = ls[start + 1..]
        .iter()
        .position(|l| !l.is_empty() && !l.starts_with(' '))
        .map(|p| start + 1 + p)
        .unwrap_or(ls.len());
    Some((start, end))
}

fn rpcs3_field(ls: &[String], range: (usize, usize), indent: usize, key: &str) -> Option<usize> {
    let prefix = format!("{}{key}:", " ".repeat(indent));
    (range.0 + 1..range.1).find(|&i| ls[i].starts_with(&prefix) && ls[i][indent..].starts_with(key))
}

pub fn rpcs3_slot(yml: &str) -> &'static str {
    let ls = lines(yml);
    let Some(r) = rpcs3_block(&ls) else { return "other" };
    let get = |k: &str| {
        rpcs3_field(&ls, r, 2, k)
            .map(|i| ls[i].split_once(':').map(|(_, v)| v.trim().to_string()).unwrap_or_default())
            .unwrap_or_default()
    };
    let handler = get("Handler");
    let device = get("Device").to_lowercase();
    match handler.as_str() {
        "XInput" => "xbox",
        "DualShock 4" | "DualSense" => "playstation",
        "Keyboard" => "keyboard",
        "SDL" if device.contains("ps4") || device.contains("ps5") || device.contains("dualsense") || device.contains("dualshock") => "playstation",
        "SDL" if device.contains("xbox") || device.contains("xinput") => "xbox",
        _ => "other",
    }
}

pub fn rpcs3_apply(yml: &str, pad: &PadInfo, snaps: &Snapshots) -> (String, bool) {
    let want = pad.family.slot();
    let current = rpcs3_slot(yml);
    if current == want {
        return (yml.to_string(), false);
    }
    let eol = eol_of(yml);
    let trailing = yml.ends_with('\n');
    let mut ls = lines(yml);
    let Some(r) = rpcs3_block(&ls) else { return (yml.to_string(), false) };

    if current != "other" {
        snaps.save("rpcs3", current, &ls[r.0 + 1..r.1].join("\n"));
    }
    if let Some(body) = snaps.load("rpcs3", want) {
        ls.splice(r.0 + 1..r.1, body.lines().map(|l| l.to_string()));
        return (join(&ls, eol, trailing), true);
    }

    let (handler, device) = match pad.family {
        PadFamily::Keyboard => ("Keyboard", "Keyboard".to_string()),
        PadFamily::Xbox => ("XInput", "XInput Pad #1".to_string()),
        PadFamily::Playstation => (
            "SDL",
            if pad.is_dualsense() { "PS5 Controller 1" } else { "PS4 Controller 1" }.to_string(),
        ),
    };
    if let Some(i) = rpcs3_field(&ls, r, 2, "Handler") {
        ls[i] = format!("  Handler: {handler}");
    }
    if let Some(i) = rpcs3_field(&ls, r, 2, "Device") {
        ls[i] = format!("  Device: {device}");
    }
    for (k, v) in RPCS3_KEYS.iter().zip(rpcs3_values(handler)) {
        if let Some(i) = rpcs3_field(&ls, r, 4, k) {
            ls[i] = format!("    {k}: {v}");
        }
    }
    (join(&ls, eol, trailing), true)
}

// ---------------------------------------------------------------------------
// Xenia  (TOML, [HID] hid = ...)
// ---------------------------------------------------------------------------

pub fn xenia_hid_for(pad: &PadInfo) -> &'static str {
    match pad.family {
        PadFamily::Keyboard => "\"winkey\"",
        PadFamily::Xbox => "\"xinput\"",
        // Xenia Canary reads DualShock/DualSense pads through SDL.
        PadFamily::Playstation => "\"sdl\"",
    }
}

pub fn xenia_apply(toml: &str, pad: &PadInfo, fullscreen: bool, controllers: bool) -> (String, bool) {
    let mut out = toml.to_string();
    if controllers {
        let want = xenia_hid_for(pad);
        if toml_get(&out, "HID", "hid").as_deref() != Some(want) {
            out = toml_set(&out, "HID", "hid", want);
        }
        if pad.family == PadFamily::Keyboard && toml_get(&out, "HID", "keyboard_mode").as_deref() == Some("0") {
            out = toml_set(&out, "HID", "keyboard_mode", "1");
        }
    }
    if fullscreen && toml_get(&out, "Display", "fullscreen").as_deref() != Some("true") {
        out = toml_set(&out, "Display", "fullscreen", "true");
    }
    let changed = out != toml;
    (out, changed)
}

// ---------------------------------------------------------------------------
// Cemu  (controllerProfiles/controller0.xml)
// ---------------------------------------------------------------------------

/// Wii U GamePad mapping id → SDL button/axis id (Cemu numbering).
const CEMU_SDL_MAP: &[(u8, u8)] = &[
    (1, 1), (2, 0), (3, 3), (4, 2), (5, 9), (6, 10), (7, 42), (8, 43), (9, 6), (10, 4),
    (11, 11), (12, 12), (13, 13), (14, 14), (15, 7), (16, 8),
    (17, 45), (18, 39), (19, 44), (20, 38), (21, 47), (22, 41), (23, 46), (24, 40),
];
/// Same for Cemu's XInput API (wButtons bit index; axes shared).
const CEMU_XINPUT_MAP: &[(u8, u8)] = &[
    (1, 13), (2, 12), (3, 15), (4, 14), (5, 8), (6, 9), (7, 42), (8, 43), (9, 4), (10, 5),
    (11, 0), (12, 1), (13, 2), (14, 3), (15, 6), (16, 7),
    (17, 45), (18, 39), (19, 44), (20, 38), (21, 47), (22, 41), (23, 46), (24, 40),
];
/// Keyboard (Windows virtual-key codes): face IJKL, stick WASD, d-pad arrows.
const CEMU_KEYBOARD_MAP: &[(u8, u8)] = &[
    (1, 0x4C), (2, 0x4B), (3, 0x49), (4, 0x4A), (5, 0x51), (6, 0x45), (7, 0x31), (8, 0x33),
    (9, 0x0D), (10, 0x08), (11, 0x26), (12, 0x28), (13, 0x25), (14, 0x27), (15, 0x46), (16, 0x48),
    (17, 0x57), (18, 0x53), (19, 0x41), (20, 0x44), (21, 0x68), (22, 0x65), (23, 0x64), (24, 0x66),
];

pub fn cemu_slot(xml: &str) -> &'static str {
    match xml_get(xml, "api") {
        Some("XInput") => "xbox",
        Some("Keyboard") => "keyboard",
        Some("SDLController") => {
            let uuid = xml_get(xml, "uuid").unwrap_or("").to_lowercase();
            if uuid.contains("4c05") {
                "playstation"
            } else if uuid.contains("5e04") {
                "xbox"
            } else {
                "other"
            }
        }
        _ => "other",
    }
}

pub fn cemu_controller_xml(pad: &PadInfo) -> String {
    let (api, uuid, name, map): (&str, String, &str, &[(u8, u8)]) = match pad.family {
        PadFamily::Keyboard => ("Keyboard", "keyboard".into(), "Keyboard", CEMU_KEYBOARD_MAP),
        PadFamily::Xbox => ("XInput", "0".into(), "Controller 1", CEMU_XINPUT_MAP),
        PadFamily::Playstation => (
            "SDLController",
            format!("0_{}", hex(&guess_guid(pad))),
            if pad.is_dualsense() { "PS5 Controller" } else { "PS4 Controller" },
            CEMU_SDL_MAP,
        ),
    };
    let mut s = String::new();
    s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<emulated_controller>\n");
    s.push_str("\t<type>Wii U GamePad</type>\n\t<toggle_display>0</toggle_display>\n\t<controller>\n");
    s.push_str(&format!("\t\t<api>{api}</api>\n\t\t<uuid>{uuid}</uuid>\n\t\t<display_name>{name}</display_name>\n"));
    s.push_str("\t\t<motion>false</motion>\n\t\t<rumble>0</rumble>\n");
    for tag in ["axis", "rotation", "trigger"] {
        s.push_str(&format!("\t\t<{tag}>\n\t\t\t<deadzone>0.25</deadzone>\n\t\t\t<range>1</range>\n\t\t</{tag}>\n"));
    }
    s.push_str("\t\t<mappings>\n");
    for (m, b) in map {
        s.push_str(&format!(
            "\t\t\t<entry>\n\t\t\t\t<mapping>{m}</mapping>\n\t\t\t\t<button>{b}</button>\n\t\t\t</entry>\n"
        ));
    }
    s.push_str("\t\t</mappings>\n\t</controller>\n</emulated_controller>\n");
    s
}

/// `xml` is the current controller0.xml (None when Cemu has none yet).
pub fn cemu_apply(xml: Option<&str>, pad: &PadInfo, snaps: &Snapshots) -> (String, bool) {
    let want = pad.family.slot();
    if let Some(x) = xml {
        let current = cemu_slot(x);
        if current == want {
            return (x.to_string(), false);
        }
        if current != "other" {
            snaps.save("cemu", current, x);
        }
    }
    let out = snaps.load("cemu", want).unwrap_or_else(|| cemu_controller_xml(pad));
    (out, true)
}

// ---------------------------------------------------------------------------
// Ryujinx  (Config.json input_config[Player1])
// ---------------------------------------------------------------------------

pub fn ryujinx_slot(entry: &serde_json::Value) -> &'static str {
    let backend = entry.get("backend").and_then(|v| v.as_str()).unwrap_or("");
    let id = entry.get("id").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
    match backend {
        "WindowKeyboard" => "keyboard",
        "GamepadSDL2" if id.contains("-054c-") => "playstation",
        "GamepadSDL2" if id.contains("-045e-") => "xbox",
        _ => "other",
    }
}

fn ryujinx_keyboard_entry() -> serde_json::Value {
    serde_json::json!({
        "left_joycon_stick": { "stick_up": "W", "stick_down": "S", "stick_left": "A", "stick_right": "D", "stick_button": "F" },
        "right_joycon_stick": { "stick_up": "I", "stick_down": "K", "stick_left": "J", "stick_right": "L", "stick_button": "H" },
        "left_joycon": { "button_minus": "Minus", "button_l": "E", "button_zl": "Q", "button_sl": "Unbound", "button_sr": "Unbound",
                         "dpad_up": "Up", "dpad_down": "Down", "dpad_left": "Left", "dpad_right": "Right" },
        "right_joycon": { "button_plus": "Plus", "button_r": "U", "button_zr": "O", "button_sl": "Unbound", "button_sr": "Unbound",
                          "button_x": "C", "button_b": "X", "button_y": "V", "button_a": "Z" },
        "version": 1,
        "backend": "WindowKeyboard",
        "id": "0",
        "name": null,
        "controller_type": "ProController",
        "player_index": "Player1"
    })
}

fn ryujinx_gamepad_entry(base: Option<&serde_json::Value>, pad: &PadInfo) -> serde_json::Value {
    // Reuse an existing gamepad entry's tuning when there is one.
    let mut e = match base {
        Some(b) if b.get("backend").and_then(|v| v.as_str()) == Some("GamepadSDL2") => b.clone(),
        _ => serde_json::json!({
            "left_joycon_stick": { "joystick": "Left", "invert_stick_x": false, "invert_stick_y": false, "rotate90_cw": false, "stick_button": "LeftStick" },
            "right_joycon_stick": { "joystick": "Right", "invert_stick_x": false, "invert_stick_y": false, "rotate90_cw": false, "stick_button": "RightStick" },
            "deadzone_left": 0.1, "deadzone_right": 0.1, "range_left": 1.0, "range_right": 1.0, "trigger_threshold": 0.5,
            "motion": { "motion_backend": "GamepadDriver", "sensitivity": 100, "gyro_deadzone": 1, "enable_motion": true },
            "rumble": { "strong_rumble": 1, "weak_rumble": 1, "enable_rumble": true },
            "left_joycon": { "button_minus": "Back", "button_l": "LeftShoulder", "button_zl": "LeftTrigger", "button_sl": "Unbound", "button_sr": "Unbound",
                             "dpad_up": "DpadUp", "dpad_down": "DpadDown", "dpad_left": "DpadLeft", "dpad_right": "DpadRight" },
            "right_joycon": { "button_plus": "Start", "button_r": "RightShoulder", "button_zr": "RightTrigger", "button_sl": "Unbound", "button_sr": "Unbound",
                              "button_x": "Y", "button_b": "A", "button_y": "X", "button_a": "B" },
            "version": 1, "backend": "GamepadSDL2", "name": null, "controller_type": "ProController", "player_index": "Player1"
        }),
    };
    e["id"] = serde_json::Value::String(ryujinx_id(guess_guid(pad)));
    e["player_index"] = serde_json::Value::String("Player1".into());
    e
}

/// Returns (new json, changed). Also turns `start_fullscreen` on when asked.
pub fn ryujinx_apply(
    json: &str,
    pad: &PadInfo,
    controllers: bool,
    fullscreen: bool,
    snaps: &Snapshots,
) -> anyhow::Result<(String, bool)> {
    let body = json.trim_start_matches('\u{feff}');
    let mut cfg: serde_json::Value = serde_json::from_str(body)?;
    let mut changed = false;

    if fullscreen && cfg.get("start_fullscreen") != Some(&serde_json::Value::Bool(true)) {
        cfg["start_fullscreen"] = serde_json::Value::Bool(true);
        changed = true;
    }

    if controllers {
        if !cfg.get("input_config").is_some_and(|v| v.is_array()) {
            cfg["input_config"] = serde_json::json!([]);
        }
        let list = cfg["input_config"].as_array_mut().expect("array");
        let idx = list
            .iter()
            .position(|e| e.get("player_index").and_then(|v| v.as_str()) == Some("Player1"));
        let current_entry = idx.map(|i| list[i].clone());
        let current = current_entry.as_ref().map(ryujinx_slot).unwrap_or("other");
        let want = pad.family.slot();

        if current != want {
            if let (Some(e), true) = (&current_entry, current != "other") {
                snaps.save("ryujinx", current, &serde_json::to_string_pretty(e)?);
            }
            let new_entry = snaps
                .load("ryujinx", want)
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                .unwrap_or_else(|| match pad.family {
                    PadFamily::Keyboard => ryujinx_keyboard_entry(),
                    _ => ryujinx_gamepad_entry(current_entry.as_ref(), pad),
                });
            match idx {
                Some(i) => list[i] = new_entry,
                None => list.insert(0, new_entry),
            }
            changed = true;
        }
    }

    if !changed {
        return Ok((json.to_string(), false));
    }
    let mut out = serde_json::to_string_pretty(&cfg)?;
    out.push('\n');
    Ok((out, true))
}

// ---------------------------------------------------------------------------
// Finding the config files
// ---------------------------------------------------------------------------

/// The user's Documents folders, most recently modified match wins
/// (OneDrive may redirect Documents, and the locale may name it "Documentos").
fn documents_candidates() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) else {
        return vec![];
    };
    let home = PathBuf::from(home);
    ["Documents", "OneDrive\\Documents", "OneDrive\\Documentos", "Documentos", "OneDrive/Documents"]
        .iter()
        .map(|d| home.join(d))
        .collect()
}

fn newest_existing(paths: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    paths
        .into_iter()
        .filter(|p| p.is_file())
        .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
}

fn appdata() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

/// Where each emulator keeps its settings. `docs`/`appdata` are injectable
/// so tests can point them at a temp dir.
pub struct Locations {
    pub docs: Vec<PathBuf>,
    pub appdata: Option<PathBuf>,
}

impl Locations {
    pub fn system() -> Self {
        Self { docs: documents_candidates(), appdata: appdata() }
    }

    fn pcsx2_ini(&self, install: &Path) -> Option<PathBuf> {
        if install.join("portable.ini").exists() || install.join("portable.txt").exists() {
            return Some(install.join("inis").join("PCSX2.ini"));
        }
        newest_existing(self.docs.iter().map(|d| d.join("PCSX2").join("inis").join("PCSX2.ini")))
    }

    fn duckstation_ini(&self, install: &Path) -> Option<PathBuf> {
        if install.join("portable.txt").exists() || install.join("settings.ini").exists() {
            return Some(install.join("settings.ini"));
        }
        newest_existing(self.docs.iter().map(|d| d.join("DuckStation").join("settings.ini")))
    }

    fn xenia_toml(&self, install: &Path, exe: &Path) -> Option<PathBuf> {
        let stem = exe.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        let names: &[&str] = if stem.contains("canary") {
            &["xenia-canary.config.toml", "xenia_canary.config.toml"]
        } else {
            &["xenia.config.toml"]
        };
        for n in names {
            let p = install.join(n);
            if p.is_file() {
                return Some(p);
            }
        }
        newest_existing(
            self.docs.iter().flat_map(|d| names.iter().map(move |n| d.join("Xenia").join(n))),
        )
    }

    fn cemu_dir(&self, install: &Path) -> Option<PathBuf> {
        if install.join("portable").is_dir() {
            return Some(install.join("portable"));
        }
        if install.join("settings.xml").is_file() {
            return Some(install.to_path_buf());
        }
        self.appdata.as_ref().map(|a| a.join("Cemu")).filter(|p| p.is_dir())
    }

    fn ryujinx_json(&self, install: &Path) -> Option<PathBuf> {
        let portable = install.join("portable").join("Config.json");
        if portable.is_file() {
            return Some(portable);
        }
        self.appdata.as_ref().map(|a| a.join("Ryujinx").join("Config.json")).filter(|p| p.is_file())
    }

    fn rpcs3_dir(&self, install: &Path) -> PathBuf {
        install.join("config")
    }
}

// ---------------------------------------------------------------------------
// Disk side
// ---------------------------------------------------------------------------

fn backup_once(path: &Path) {
    let mut name = path.as_os_str().to_owned();
    name.push(".xandstation-backup");
    let backup = PathBuf::from(name);
    if path.is_file() && !backup.exists() {
        let _ = std::fs::copy(path, backup);
    }
}

fn write_if_changed(path: &Path, text: &str, changed: bool) -> std::io::Result<bool> {
    if !changed {
        return Ok(false);
    }
    backup_once(path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, text)?;
    Ok(true)
}

fn read(path: &Path) -> std::io::Result<String> {
    std::fs::read_to_string(path)
}

/// Set up `def_id` installed at `install` (exe `exe`) for `pad`.
/// `snap_dir` is where per-controller-type blocks are remembered.
pub fn prepare(
    def_id: &str,
    install: &Path,
    exe: &Path,
    pad: &PadInfo,
    opts: SetupOptions,
    locs: &Locations,
    snap_dir: &Path,
) -> SetupReport {
    let mut rep = SetupReport::default();
    let name = display_name(def_id).to_string();
    let snaps = Snapshots { dir: Some(snap_dir) };
    let player = |rep: &mut SetupReport| rep.done.push(format!("{name}: player 1 → {}", pad.family.label()));
    let full = |rep: &mut SetupReport| rep.done.push(format!("{name}: starts fullscreen"));
    let fail = |rep: &mut SetupReport, what: &str, e: &dyn std::fmt::Display| {
        rep.notes.push(format!("{name}: couldn't update {what} ({e})."))
    };

    match def_id {
        "pcsx2" | "duckstation" => {
            let path = if def_id == "pcsx2" { locs.pcsx2_ini(install) } else { locs.duckstation_ini(install) };
            let Some(path) = path else {
                rep.notes.push(format!("{name}: settings file not found. Start {name} once so it creates it."));
                return rep;
            };
            let ini = match read(&path) {
                Ok(s) => s,
                Err(e) => {
                    fail(&mut rep, "its settings", &e);
                    return rep;
                }
            };
            let mut out = ini.clone();
            let mut pad_changed = false;
            if opts.controllers {
                let (o, c) = pcsx2_apply(&out, pad, def_id, &snaps);
                out = o;
                pad_changed = c;
            }
            let mut full_changed = false;
            if opts.fullscreen {
                let section = if def_id == "pcsx2" { "UI" } else { "Main" };
                if ini_get(&out, section, "StartFullscreen").as_deref() != Some("true") {
                    out = ini_set(&out, section, "StartFullscreen", "true");
                    full_changed = true;
                }
            }
            let mut latency_changed = false;
            if opts.low_latency && def_id == "pcsx2" {
                let (o, c) = pcsx2_low_latency(&out);
                out = o;
                latency_changed = c;
            }
            match write_if_changed(&path, &out, out != ini) {
                Ok(_) => {
                    if pad_changed {
                        player(&mut rep);
                    }
                    if full_changed {
                        full(&mut rep);
                    }
                    if latency_changed {
                        rep.done.push(format!("{name}: low input lag (optimal frame pacing)"));
                    }
                }
                Err(e) => fail(&mut rep, "its settings", &e),
            }
        }

        "rpcs3" => {
            let dir = locs.rpcs3_dir(install);
            if opts.controllers {
                let active = read(&dir.join("input_configs").join("active_input_configurations.yml")).unwrap_or_default();
                let profile = active
                    .lines()
                    .find_map(|l| l.trim().strip_prefix("global:").map(|v| v.trim().to_string()))
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| "Default".to_string());
                let path = dir.join("input_configs").join("global").join(format!("{profile}.yml"));
                match read(&path) {
                    Ok(yml) => {
                        let (out, c) = rpcs3_apply(&yml, pad, &snaps);
                        match write_if_changed(&path, &out, c) {
                            Ok(true) => player(&mut rep),
                            Ok(false) => {}
                            Err(e) => fail(&mut rep, "its input config", &e),
                        }
                    }
                    Err(_) => rep.notes.push(format!(
                        "{name}: no input config yet. Open RPCS3 → Pads once so it creates one."
                    )),
                }
            }
            if opts.fullscreen {
                let path = dir.join("config.yml");
                if let Ok(yml) = read(&path) {
                    let out = yaml_set_in_section(&yml, "Miscellaneous", "Start games in fullscreen mode", "true");
                    match write_if_changed(&path, &out, out != yml) {
                        Ok(true) => full(&mut rep),
                        Ok(false) => {}
                        Err(e) => fail(&mut rep, "config.yml", &e),
                    }
                }
            }
        }

        "xenia" => {
            let Some(path) = locs.xenia_toml(install, exe) else {
                rep.notes.push(format!("{name}: config file not found. Start Xenia once so it creates it."));
                return rep;
            };
            match read(&path) {
                Ok(toml) => {
                    let had_full = toml_get(&toml, "Display", "fullscreen").as_deref() == Some("true");
                    let had_hid = toml_get(&toml, "HID", "hid");
                    let (out, c) = xenia_apply(&toml, pad, opts.fullscreen, opts.controllers);
                    match write_if_changed(&path, &out, c) {
                        Ok(_) => {
                            if opts.controllers && had_hid.as_deref() != Some(xenia_hid_for(pad)) {
                                player(&mut rep);
                            }
                            if opts.fullscreen && !had_full {
                                full(&mut rep);
                            }
                        }
                        Err(e) => fail(&mut rep, "its config", &e),
                    }
                }
                Err(e) => fail(&mut rep, "its config", &e),
            }
        }

        "cemu" => {
            let Some(dir) = locs.cemu_dir(install) else {
                rep.notes.push(format!("{name}: settings not found. Start Cemu once so it creates them."));
                return rep;
            };
            if opts.controllers {
                let path = dir.join("controllerProfiles").join("controller0.xml");
                let current = read(&path).ok();
                let (out, c) = cemu_apply(current.as_deref(), pad, &snaps);
                match write_if_changed(&path, &out, c) {
                    Ok(true) => player(&mut rep),
                    Ok(false) => {}
                    Err(e) => fail(&mut rep, "controller0.xml", &e),
                }
            }
            if opts.fullscreen {
                let path = dir.join("settings.xml");
                if let Ok(xml) = read(&path) {
                    let out = xml_set(&xml, "fullscreen", "true");
                    match write_if_changed(&path, &out, out != xml) {
                        Ok(true) => full(&mut rep),
                        Ok(false) => {}
                        Err(e) => fail(&mut rep, "settings.xml", &e),
                    }
                }
            }
        }

        "ryujinx" => {
            let Some(path) = locs.ryujinx_json(install) else {
                rep.notes.push(format!("{name}: Config.json not found. Start Ryujinx once so it creates it."));
                return rep;
            };
            match read(&path) {
                Ok(json) => {
                    let before_full = json.contains("\"start_fullscreen\": true");
                    match ryujinx_apply(&json, pad, opts.controllers, opts.fullscreen, &snaps) {
                        Ok((out, c)) => {
                            let before = serde_json::from_str::<serde_json::Value>(json.trim_start_matches('\u{feff}')).ok();
                            let after = serde_json::from_str::<serde_json::Value>(&out).ok();
                            match write_if_changed(&path, &out, c) {
                                Ok(_) => {
                                    let p1 = |v: &Option<serde_json::Value>| {
                                        v.as_ref().and_then(|v| v.get("input_config").cloned())
                                    };
                                    if opts.controllers && p1(&before) != p1(&after) {
                                        player(&mut rep);
                                    }
                                    if opts.fullscreen && !before_full {
                                        full(&mut rep);
                                    }
                                }
                                Err(e) => fail(&mut rep, "Config.json", &e),
                            }
                        }
                        Err(e) => fail(&mut rep, "Config.json", &e),
                    }
                }
                Err(e) => fail(&mut rep, "Config.json", &e),
            }
        }

        _ => {}
    }
    rep
}

// ---------------------------------------------------------------------------
// Tests — mocked pads against real config files from the gaming box
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const PCSX2_INI: &str = include_str!("fixtures/emulators/pcsx2-PCSX2.ini");
    const RPCS3_DEFAULT: &str = include_str!("fixtures/emulators/rpcs3-Default.yml");
    const RPCS3_CONFIG: &str = include_str!("fixtures/emulators/rpcs3-config.yml");
    const RPCS3_ACTIVE: &str = include_str!("fixtures/emulators/rpcs3-active_input_configurations.yml");
    const XENIA_TOML: &str = include_str!("fixtures/emulators/xenia-canary.config.toml");
    const CEMU_SETTINGS: &str = include_str!("fixtures/emulators/cemu-settings.xml");
    const CEMU_CTRL0: &str = include_str!("fixtures/emulators/cemu-controller0.xml");
    const RYUJINX_JSON: &str = include_str!("fixtures/emulators/ryujinx-Config.json");

    // --- mocked controllers -------------------------------------------------
    fn ds4_v1() -> PadInfo {
        PadInfo::new(PadFamily::Playstation, Some(0x054C), Some(0x05C4))
    }
    fn ds4_v2() -> PadInfo {
        PadInfo::new(PadFamily::Playstation, Some(0x054C), Some(0x09CC))
    }
    fn dualsense() -> PadInfo {
        PadInfo::new(PadFamily::Playstation, Some(0x054C), Some(0x0CE6))
    }
    fn xbox_one() -> PadInfo {
        PadInfo::new(PadFamily::Xbox, Some(0x045E), Some(0x02FF))
    }
    fn keyboard() -> PadInfo {
        PadInfo::keyboard()
    }
    fn no_snaps() -> Snapshots<'static> {
        Snapshots { dir: None }
    }

    /// A unique temp dir, removed on drop.
    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!("xs-emu-test-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    fn get(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }
    const BOTH: SetupOptions = SetupOptions { controllers: true, fullscreen: true, low_latency: false };

    // --- helpers -------------------------------------------------------------

    #[test]
    fn ini_set_replaces_adds_and_keeps_crlf() {
        let t = "[A]\r\nx = 1\r\n\r\n[B]\r\ny = 2\r\n";
        let o = ini_set(t, "A", "x", "9");
        assert_eq!(o, "[A]\r\nx = 9\r\n\r\n[B]\r\ny = 2\r\n");
        let o = ini_set(t, "A", "z", "3");
        assert_eq!(o, "[A]\r\nx = 1\r\nz = 3\r\n\r\n[B]\r\ny = 2\r\n");
        let o = ini_set(t, "C", "k", "v");
        assert!(o.ends_with("[C]\r\nk = v\r\n"));
        assert_eq!(ini_get(&o, "B", "y").as_deref(), Some("2"));
    }

    #[test]
    fn toml_set_keeps_comment_column() {
        let line = "hid = \"sdl\"                                       \t# Input system.";
        let t = format!("[HID]\n{line}\n");
        let o = toml_set(&t, "HID", "hid", "\"xinput\"");
        let new_line = o.lines().nth(1).unwrap();
        assert!(new_line.starts_with("hid = \"xinput\""));
        assert!(new_line.ends_with("\t# Input system."));
        assert_eq!(new_line.find('#'), line.find('#'), "comment column moved");
    }

    #[test]
    fn sdl_guid_matches_the_real_ds4_uuid_cemu_saved() {
        // From the gaming box's Cemu controller0.xml ("1_" is the index).
        let g = sdl_guid(0x054C, 0x05C4, 0x0100, "PS4 Controller", b'h', 0);
        assert_eq!(hex(&g), "03008fe54c050000c405000000016800");
    }

    #[test]
    fn ryujinx_id_matches_the_real_ds4_id() {
        // From the gaming box's Ryujinx Config.json.
        assert_eq!(ryujinx_id(guess_guid(&ds4_v1())), "0-00000003-054c-0000-c405-000000016800");
        assert_eq!(ryujinx_id(guess_guid(&ds4_v2())), "0-00000003-054c-0000-cc09-000000016800");
        assert!(ryujinx_id(guess_guid(&xbox_one())).contains("-045e-"));
    }

    #[test]
    fn fullscreen_flag_is_added_once_and_before_the_game() {
        let mut a = vec!["-batch".to_string(), "C:\\g.iso".to_string()];
        assert!(ensure_fullscreen_args("pcsx2", &mut a));
        assert_eq!(a, ["-fullscreen", "-batch", "C:\\g.iso"]);
        assert!(!ensure_fullscreen_args("pcsx2", &mut a), "added twice");

        let mut x = vec!["g.iso".to_string(), "--fullscreen=true".to_string()];
        assert!(!ensure_fullscreen_args("xenia", &mut x));
        let mut c = vec!["-g".to_string(), "g.wud".to_string()];
        assert!(ensure_fullscreen_args("cemu", &mut c));
        assert_eq!(c[0], "-f");
        let mut d = vec!["-b".to_string(), "-e".to_string(), "g.rvz".to_string()];
        assert!(ensure_fullscreen_args("dolphin", &mut d));
        assert_eq!(&d[..2], ["-C", "Dolphin.Display.Fullscreen=True"]);
        let mut r = vec!["g.iso".to_string()];
        assert!(!ensure_fullscreen_args("rpcs3", &mut r), "rpcs3 uses its config");
    }

    // --- PCSX2 -------------------------------------------------------------------

    #[test]
    fn pcsx2_real_config_is_left_alone_for_either_pad() {
        assert_eq!(pcsx2_slot(PCSX2_INI), "pad");
        for pad in [ds4_v1(), dualsense(), xbox_one()] {
            let (out, changed) = pcsx2_apply(PCSX2_INI, &pad, "pcsx2", &no_snaps());
            // SDL already on, XInput/DInput already off in the real file.
            assert!(!changed, "{pad:?}");
            assert_eq!(out, PCSX2_INI);
        }
    }

    #[test]
    fn pcsx2_keyboard_then_back_restores_the_users_pad_tuning() {
        let tmp = TempDir::new();
        let snaps = Snapshots { dir: Some(&tmp.0) };
        // User tuned their pad.
        let tuned = ini_set(PCSX2_INI, "Pad1", "Deadzone", "0.15");

        let (kb, c) = pcsx2_apply(&tuned, &keyboard(), "pcsx2", &snaps);
        assert!(c);
        assert_eq!(pcsx2_slot(&kb), "keyboard");
        assert_eq!(ini_get(&kb, "Pad1", "Cross").as_deref(), Some("Keyboard/K"));
        assert_eq!(ini_get(&kb, "Pad1", "Analog"), None, "pad-only binding left behind");
        assert_eq!(ini_get(&kb, "InputSources", "Keyboard").as_deref(), Some("true"));
        // Pad 2 untouched.
        assert_eq!(ini_get(&kb, "Pad2", "Cross"), ini_get(PCSX2_INI, "Pad2", "Cross"));

        let (back, c) = pcsx2_apply(&kb, &ds4_v1(), "pcsx2", &snaps);
        assert!(c);
        assert_eq!(pcsx2_slot(&back), "pad");
        assert_eq!(ini_get(&back, "Pad1", "Deadzone").as_deref(), Some("0.15"), "tuning lost");
        assert_eq!(ini_section_body(&back, "Pad1"), ini_section_body(&tuned, "Pad1"));
    }

    #[test]
    fn pcsx2_xinput_bindings_are_switched_to_sdl_for_a_playstation_pad() {
        let x = PCSX2_INI.replace("SDL-0/", "XInput-0/");
        let x = ini_set(&x, "InputSources", "XInput", "true");
        let (out, c) = pcsx2_apply(&x, &ds4_v2(), "pcsx2", &no_snaps());
        assert!(c);
        assert_eq!(ini_get(&out, "Pad1", "Cross").as_deref(), Some("SDL-0/FaceSouth"));
        assert_eq!(ini_get(&out, "InputSources", "XInput").as_deref(), Some("false"));
        assert_eq!(ini_get(&out, "InputSources", "SDL").as_deref(), Some("true"));
    }

    #[test]
    fn duckstation_fresh_ini_gets_a_full_pad() {
        let (out, c) = pcsx2_apply("[Main]\nStartFullscreen = false\n", &xbox_one(), "duckstation", &no_snaps());
        assert!(c);
        assert_eq!(ini_get(&out, "Pad1", "Type").as_deref(), Some("AnalogController"));
        assert_eq!(ini_get(&out, "Pad1", "R2").as_deref(), Some("SDL-0/+RightTrigger"));
    }

    // --- RPCS3 -------------------------------------------------------------------

    #[test]
    fn rpcs3_real_ds4_config_detected_and_kept() {
        assert_eq!(rpcs3_slot(RPCS3_DEFAULT), "playstation");
        let (out, c) = rpcs3_apply(RPCS3_DEFAULT, &ds4_v2(), &no_snaps());
        assert!(!c);
        assert_eq!(out, RPCS3_DEFAULT);
    }

    #[test]
    fn rpcs3_xbox_uses_xinput_handler_and_only_touches_player_1() {
        let (out, c) = rpcs3_apply(RPCS3_DEFAULT, &xbox_one(), &no_snaps());
        assert!(c);
        assert_eq!(rpcs3_slot(&out), "xbox");
        let p1: Vec<&str> = out.lines().take_while(|l| *l != "Player 2 Input:").collect();
        assert!(p1.contains(&"  Handler: XInput"));
        assert!(p1.contains(&"  Device: XInput Pad #1"));
        assert!(p1.contains(&"    Cross: A"));
        assert!(p1.contains(&"    Circle: B"));
        assert!(p1.contains(&"    L2: LT"));
        // Everything from Player 2 on is byte-identical.
        let tail = |s: &str| s[s.find("Player 2 Input:").unwrap()..].to_string();
        assert_eq!(tail(&out), tail(RPCS3_DEFAULT));
        assert_eq!(out.lines().count(), RPCS3_DEFAULT.lines().count());
    }

    #[test]
    fn rpcs3_round_trip_restores_the_original_block() {
        let tmp = TempDir::new();
        let snaps = Snapshots { dir: Some(&tmp.0) };
        let (x, _) = rpcs3_apply(RPCS3_DEFAULT, &xbox_one(), &snaps);
        let (k, _) = rpcs3_apply(&x, &keyboard(), &snaps);
        assert_eq!(rpcs3_slot(&k), "keyboard");
        assert!(k.contains("    Start: Return"));
        let (p, _) = rpcs3_apply(&k, &ds4_v1(), &snaps);
        assert_eq!(p, RPCS3_DEFAULT, "PlayStation block not restored exactly");
        let (x2, _) = rpcs3_apply(&p, &xbox_one(), &snaps);
        assert_eq!(x2, x, "Xbox block not restored exactly");
    }

    #[test]
    fn rpcs3_dualsense_template_names_ps5() {
        let k = RPCS3_DEFAULT.replacen("Handler: SDL", "Handler: Keyboard", 1);
        let (out, _) = rpcs3_apply(&k, &dualsense(), &no_snaps());
        assert!(out.contains("  Device: PS5 Controller 1"));
    }

    #[test]
    fn rpcs3_fullscreen_setting() {
        let out = yaml_set_in_section(RPCS3_CONFIG, "Miscellaneous", "Start games in fullscreen mode", "true");
        assert!(out.contains("  Start games in fullscreen mode: true"));
        assert_eq!(out.lines().count(), RPCS3_CONFIG.lines().count());
        assert_eq!(out.replace("fullscreen mode: true", "fullscreen mode: false"), RPCS3_CONFIG);
    }

    // --- Xenia -------------------------------------------------------------------

    #[test]
    fn xenia_hid_follows_the_pad() {
        for (pad, want) in [(ds4_v1(), "\"sdl\""), (xbox_one(), "\"xinput\""), (keyboard(), "\"winkey\"")] {
            let (out, _) = xenia_apply(XENIA_TOML, &pad, true, true);
            assert_eq!(toml_get(&out, "HID", "hid").as_deref(), Some(want));
            assert_eq!(toml_get(&out, "Display", "fullscreen").as_deref(), Some("true"));
            assert_eq!(out.lines().count(), XENIA_TOML.lines().count());
        }
        // Real file is already sdl + fullscreen → untouched for a DS4.
        let (_, c) = xenia_apply(XENIA_TOML, &ds4_v1(), true, true);
        assert!(!c);
    }

    // --- Cemu --------------------------------------------------------------------

    #[test]
    fn cemu_real_ds4_profile_detected_and_kept() {
        assert_eq!(cemu_slot(CEMU_CTRL0), "playstation");
        let (out, c) = cemu_apply(Some(CEMU_CTRL0), &ds4_v2(), &no_snaps());
        assert!(!c);
        assert_eq!(out, CEMU_CTRL0);
    }

    #[test]
    fn cemu_templates_by_pad() {
        let (x, c) = cemu_apply(Some(CEMU_CTRL0), &xbox_one(), &no_snaps());
        assert!(c);
        assert_eq!(cemu_slot(&x), "xbox");
        assert_eq!(xml_get(&x, "uuid"), Some("0"));
        assert_eq!(x.matches("<entry>").count(), 24);

        let (k, _) = cemu_apply(None, &keyboard(), &no_snaps());
        assert_eq!(cemu_slot(&k), "keyboard");

        // A fresh DS4 template binds to the same GUID Cemu itself saved.
        let (p, _) = cemu_apply(None, &ds4_v1(), &no_snaps());
        assert_eq!(xml_get(&p, "uuid"), Some("0_03008fe54c050000c405000000016800"));
        // Same button layout as the user's own DS4 profile.
        let entries = |s: &str| s[s.find("<mappings>").unwrap()..].replace(['\t', '\r', '\n'], "");
        assert_eq!(entries(&p), entries(CEMU_CTRL0));
    }

    #[test]
    fn cemu_fullscreen() {
        let out = xml_set(CEMU_SETTINGS, "fullscreen", "true");
        assert!(out.contains("<fullscreen>true</fullscreen>"));
        assert!(out.contains("<fullscreen_menubar>false</fullscreen_menubar>"), "wrong tag edited");
    }

    // --- Ryujinx -----------------------------------------------------------------

    fn p1(json: &str) -> serde_json::Value {
        let v: serde_json::Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).unwrap();
        v["input_config"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["player_index"] == "Player1")
            .unwrap()
            .clone()
    }

    #[test]
    fn ryujinx_real_ds4_kept() {
        assert_eq!(ryujinx_slot(&p1(RYUJINX_JSON)), "playstation");
        let (_, c) = ryujinx_apply(RYUJINX_JSON, &ds4_v1(), true, true, &no_snaps()).unwrap();
        assert!(!c, "already DS4 + start_fullscreen");
    }

    #[test]
    fn ryujinx_switches_and_restores() {
        let tmp = TempDir::new();
        let snaps = Snapshots { dir: Some(&tmp.0) };
        let (x, c) = ryujinx_apply(RYUJINX_JSON, &xbox_one(), true, true, &snaps).unwrap();
        assert!(c);
        let e = p1(&x);
        assert_eq!(ryujinx_slot(&e), "xbox");
        // The user's DS4 tuning (deadzones etc.) is carried over.
        assert_eq!(e["deadzone_left"], p1(RYUJINX_JSON)["deadzone_left"]);
        // Other players and settings untouched.
        let before: serde_json::Value = serde_json::from_str(RYUJINX_JSON.trim_start_matches('\u{feff}')).unwrap();
        let after: serde_json::Value = serde_json::from_str(&x).unwrap();
        assert_eq!(before["input_config"].as_array().unwrap().len(), after["input_config"].as_array().unwrap().len());
        assert_eq!(before["res_scale"], after["res_scale"]);

        let (k, _) = ryujinx_apply(&x, &keyboard(), true, true, &snaps).unwrap();
        assert_eq!(p1(&k)["backend"], "WindowKeyboard");
        let (back, _) = ryujinx_apply(&k, &ds4_v1(), true, true, &snaps).unwrap();
        assert_eq!(p1(&back), p1(RYUJINX_JSON), "DS4 entry not restored");
    }

    // --- prepare(): whole fake installs ------------------------------------------

    fn fake_locs(root: &Path) -> Locations {
        Locations { docs: vec![root.join("Documents")], appdata: Some(root.join("AppData")) }
    }

    #[test]
    fn pcsx2_low_latency_sets_optimal_frame_pacing_once() {
        let ini = "[EmuCore/GS]\r\nVsyncEnable = false\r\nVsyncQueueSize = 2\r\n[UI]\r\nStartFullscreen = true\r\n";
        let (out, changed) = pcsx2_low_latency(ini);
        assert!(changed);
        assert_eq!(ini_get(&out, "EmuCore/GS", "VsyncQueueSize").as_deref(), Some("0"));
        assert_eq!(ini_get(&out, "EmuCore/GS", "VsyncEnable").as_deref(), Some("false"));
        assert_eq!(ini_get(&out, "UI", "StartFullscreen").as_deref(), Some("true"));
        assert!(out.contains("\r\n"), "keeps CRLF");
        let (again, changed2) = pcsx2_low_latency(&out);
        assert!(!changed2);
        assert_eq!(again, out);
        // Missing key or section is added.
        let (added, c3) = pcsx2_low_latency("[UI]\nStartFullscreen = true\n");
        assert!(c3);
        assert_eq!(ini_get(&added, "EmuCore/GS", "VsyncQueueSize").as_deref(), Some("0"));
    }

    #[test]
    fn prepare_pcsx2_from_documents_with_backup() {
        let tmp = TempDir::new();
        let ini = tmp.0.join("Documents/PCSX2/inis/PCSX2.ini");
        put(&ini, PCSX2_INI);
        let install = tmp.0.join("Emu/Ps2");
        std::fs::create_dir_all(&install).unwrap();
        let rep = prepare("pcsx2", &install, &install.join("pcsx2-qt.exe"), &keyboard(), BOTH, &fake_locs(&tmp.0), &tmp.0.join("snaps"));
        assert!(rep.notes.is_empty(), "{:?}", rep.notes);
        assert_eq!(rep.done, ["PCSX2: player 1 → keyboard", "PCSX2: starts fullscreen"]);
        let out = get(&ini);
        assert_eq!(ini_get(&out, "UI", "StartFullscreen").as_deref(), Some("true"));
        assert_eq!(get(&tmp.0.join("Documents/PCSX2/inis/PCSX2.ini.xandstation-backup")), PCSX2_INI);

        // Second launch with the same pad: nothing to do.
        let rep = prepare("pcsx2", &install, &install.join("pcsx2-qt.exe"), &keyboard(), BOTH, &fake_locs(&tmp.0), &tmp.0.join("snaps"));
        assert!(rep.done.is_empty() && rep.notes.is_empty(), "{rep:?}");
    }

    #[test]
    fn prepare_pcsx2_portable_wins_over_documents() {
        let tmp = TempDir::new();
        put(&tmp.0.join("Documents/PCSX2/inis/PCSX2.ini"), PCSX2_INI);
        let install = tmp.0.join("Emu/Ps2");
        put(&install.join("portable.ini"), "");
        put(&install.join("inis/PCSX2.ini"), PCSX2_INI);
        prepare("pcsx2", &install, &install.join("pcsx2-qt.exe"), &keyboard(), BOTH, &fake_locs(&tmp.0), &tmp.0.join("snaps"));
        assert_eq!(pcsx2_slot(&get(&install.join("inis/PCSX2.ini"))), "keyboard");
        assert_eq!(get(&tmp.0.join("Documents/PCSX2/inis/PCSX2.ini")), PCSX2_INI);
    }

    #[test]
    fn prepare_rpcs3_install_tree() {
        let tmp = TempDir::new();
        let install = tmp.0.join("Emu/Ps3");
        put(&install.join("config/config.yml"), RPCS3_CONFIG);
        put(&install.join("config/input_configs/active_input_configurations.yml"), RPCS3_ACTIVE);
        put(&install.join("config/input_configs/global/Default.yml"), RPCS3_DEFAULT);
        let rep = prepare("rpcs3", &install, &install.join("rpcs3.exe"), &xbox_one(), BOTH, &fake_locs(&tmp.0), &tmp.0.join("snaps"));
        assert_eq!(rep.done, ["RPCS3: player 1 → Xbox controller", "RPCS3: starts fullscreen"]);
        assert_eq!(rpcs3_slot(&get(&install.join("config/input_configs/global/Default.yml"))), "xbox");
        assert!(get(&install.join("config/config.yml")).contains("Start games in fullscreen mode: true"));
    }

    #[test]
    fn prepare_rpcs3_without_input_config_says_so() {
        let tmp = TempDir::new();
        let install = tmp.0.join("Emu/Ps3");
        put(&install.join("config/config.yml"), RPCS3_CONFIG);
        let rep = prepare("rpcs3", &install, &install.join("rpcs3.exe"), &ds4_v1(), BOTH, &fake_locs(&tmp.0), &tmp.0.join("snaps"));
        assert_eq!(rep.notes.len(), 1);
        assert!(rep.notes[0].contains("Pads"));
    }

    #[test]
    fn prepare_xenia_canary_next_to_exe() {
        let tmp = TempDir::new();
        let install = tmp.0.join("Emu/X360");
        put(&install.join("xenia-canary.config.toml"), XENIA_TOML);
        // A stale stable config in Documents must not be picked.
        put(&tmp.0.join("Documents/Xenia/xenia.config.toml"), XENIA_TOML);
        let rep = prepare("xenia", &install, &install.join("xenia_canary.exe"), &xbox_one(), BOTH, &fake_locs(&tmp.0), &tmp.0.join("snaps"));
        assert_eq!(rep.done, ["Xenia: player 1 → Xbox controller"]);
        assert_eq!(toml_get(&get(&install.join("xenia-canary.config.toml")), "HID", "hid").as_deref(), Some("\"xinput\""));
        assert_eq!(get(&tmp.0.join("Documents/Xenia/xenia.config.toml")), XENIA_TOML);
    }

    #[test]
    fn prepare_cemu_in_appdata() {
        let tmp = TempDir::new();
        let base = tmp.0.join("AppData/Cemu");
        put(&base.join("settings.xml"), CEMU_SETTINGS);
        put(&base.join("controllerProfiles/controller0.xml"), CEMU_CTRL0);
        let install = tmp.0.join("Emu/WiiU");
        put(&install.join("Cemu.exe"), "");
        let rep = prepare("cemu", &install, &install.join("Cemu.exe"), &keyboard(), BOTH, &fake_locs(&tmp.0), &tmp.0.join("snaps"));
        assert_eq!(rep.done, ["Cemu: player 1 → keyboard", "Cemu: starts fullscreen"]);
        assert_eq!(cemu_slot(&get(&base.join("controllerProfiles/controller0.xml"))), "keyboard");
        // Back to the DS4: the user's original file comes back byte for byte.
        prepare("cemu", &install, &install.join("Cemu.exe"), &ds4_v1(), BOTH, &fake_locs(&tmp.0), &tmp.0.join("snaps"));
        assert_eq!(get(&base.join("controllerProfiles/controller0.xml")), CEMU_CTRL0);
    }

    #[test]
    fn prepare_ryujinx_in_appdata() {
        let tmp = TempDir::new();
        let cfg = tmp.0.join("AppData/Ryujinx/Config.json");
        put(&cfg, RYUJINX_JSON);
        let install = tmp.0.join("Emu/Switch");
        std::fs::create_dir_all(&install).unwrap();
        let rep = prepare("ryujinx", &install, &install.join("Ryujinx.exe"), &ds4_v1(), BOTH, &fake_locs(&tmp.0), &tmp.0.join("snaps"));
        assert!(rep.done.is_empty() && rep.notes.is_empty(), "{rep:?}");
        let rep = prepare("ryujinx", &install, &install.join("Ryujinx.exe"), &xbox_one(), BOTH, &fake_locs(&tmp.0), &tmp.0.join("snaps"));
        assert_eq!(rep.done, ["Ryujinx: player 1 → Xbox controller"]);
    }

    #[test]
    fn prepare_missing_config_is_a_note_not_an_error() {
        let tmp = TempDir::new();
        let install = tmp.0.join("Emu");
        std::fs::create_dir_all(&install).unwrap();
        for def in ["pcsx2", "duckstation", "xenia", "cemu", "ryujinx"] {
            let rep = prepare(def, &install, &install.join("x.exe"), &ds4_v1(), BOTH, &fake_locs(&tmp.0), &tmp.0.join("snaps"));
            assert!(rep.done.is_empty(), "{def}");
            assert_eq!(rep.notes.len(), 1, "{def}: {:?}", rep.notes);
        }
    }

    #[test]
    fn prepare_respects_disabled_options() {
        let tmp = TempDir::new();
        let ini = tmp.0.join("Documents/PCSX2/inis/PCSX2.ini");
        put(&ini, PCSX2_INI);
        let off = SetupOptions { controllers: false, fullscreen: false, low_latency: false };
        let rep = prepare("pcsx2", &tmp.0, &tmp.0.join("pcsx2-qt.exe"), &keyboard(), off, &fake_locs(&tmp.0), &tmp.0.join("snaps"));
        assert!(rep.done.is_empty());
        assert_eq!(get(&ini), PCSX2_INI);
    }
}
