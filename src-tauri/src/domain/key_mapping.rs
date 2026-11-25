use serde::{Deserialize, Serialize};

/// A single gamepad-input → keyboard-key mapping row persisted in the DB.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyMapping {
    pub id: String,
    pub game_id: String,
    /// Canonical gilrs input name, e.g. "South", "DPadUp", "LeftStickUp".
    pub gamepad_input: String,
    /// Keyboard key name used to derive the Win32 virtual-key code,
    /// e.g. "Z", "Space", "Enter", "ArrowUp", "F1".
    pub keyboard_key: String,
    pub created_at: String,
}

/// Input DTO used when saving a mapping profile — id and created_at are
/// generated server-side, so they are not required from the caller.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyMappingInput {
    pub gamepad_input: String,
    pub keyboard_key: String,
}
