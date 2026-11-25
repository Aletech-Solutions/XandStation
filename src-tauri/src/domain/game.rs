use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Game {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    /// Rich HTML description (e.g. Steam's "About This Game"), already
    /// passed through a strict sanitizer. Renderable directly with
    /// dangerouslySetInnerHTML.
    pub description_html: Option<String>,
    pub cover_image_path: Option<String>,
    pub hero_image_path: Option<String>,
    pub icon_path: Option<String>,
    pub install_directory: Option<String>,
    pub executable_path: String,
    pub launch_arguments: Option<String>,
    pub working_directory: Option<String>,
    pub platform: String,
    pub genres: Vec<String>,
    pub developers: Vec<String>,
    pub publishers: Vec<String>,
    pub release_year: Option<i64>,
    pub play_time_seconds: i64,
    pub last_played_at: Option<DateTime<Utc>>,
    pub is_favorite: bool,
    pub sort_title: Option<String>,
    pub notes: Option<String>,
    /// Local filesystem paths for in-game screenshots (Steam screenshots
    /// gallery, IGDB screenshots, etc.). Used as backgrounds, as a strip in
    /// the details page, and as a fallback source when the cover/hero is
    /// missing.
    pub screenshots: Vec<String>,
    /// If set, this game is launched through an emulator profile instead of
    /// its own executable. The emulator resolves the actual binary at launch.
    pub emulator_profile_id: Option<String>,
    /// Path to the ROM / disc image file used when launching via an emulator.
    pub rom_path: Option<String>,
    /// Per-game controller-translation override.
    ///   None      = use the global default from Settings
    ///   "always"  = always create a virtual XInput pad for this game
    ///   "never"   = skip translation (useful for anti-cheat titles)
    pub controller_translation: Option<String>,
    /// User-set "controller friendly" flag (manual, tri-state):
    ///   None        = unknown / not yet flagged
    ///   Some(true)  = plays well with a controller
    ///   Some(false) = keyboard/mouse only (not controller friendly)
    pub controller_friendly: Option<bool>,
    /// XandVault storage state: "local" (files present) | "archived" (moved to
    /// a vault peer) | "transferring" (archive/restore in flight).
    pub storage_status: String,
    /// Shared game id in the vault node catalog (equals this game's vault entry).
    pub vault_game_id: Option<String>,
    /// Vault peer id holding the files when archived.
    pub vault_peer_id: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateGameRequest {
    pub title: String,
    pub description: Option<String>,
    /// For emulated games this is an empty string sentinel; the real launch
    /// path is resolved from the emulator profile at launch time.
    pub executable_path: String,
    pub launch_arguments: Option<String>,
    pub working_directory: Option<String>,
    pub install_directory: Option<String>,
    pub platform: Option<String>,
    pub genres: Option<Vec<String>>,
    pub notes: Option<String>,
    pub emulator_profile_id: Option<String>,
    pub rom_path: Option<String>,
    pub controller_translation: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateGameRequest {
    pub title: Option<String>,
    pub description: Option<String>,
    pub description_html: Option<String>,
    pub cover_image_path: Option<String>,
    pub hero_image_path: Option<String>,
    pub icon_path: Option<String>,
    pub install_directory: Option<String>,
    pub executable_path: Option<String>,
    pub launch_arguments: Option<String>,
    pub working_directory: Option<String>,
    pub platform: Option<String>,
    pub genres: Option<Vec<String>>,
    pub developers: Option<Vec<String>>,
    pub publishers: Option<Vec<String>>,
    pub release_year: Option<i64>,
    pub is_favorite: Option<bool>,
    pub sort_title: Option<String>,
    pub notes: Option<String>,
    pub screenshots: Option<Vec<String>>,
    pub emulator_profile_id: Option<String>,
    pub rom_path: Option<String>,
    pub controller_translation: Option<String>,
    /// Tri-state update for the manual "controller friendly" flag. The outer
    /// option distinguishes "field absent → leave unchanged" (`None`) from
    /// "field present → set it" (`Some(_)`), while the inner option carries the
    /// value, where `Some(None)` clears it back to unknown (SQL NULL).
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub controller_friendly: Option<Option<bool>>,
}

/// Deserialize a JSON field into a nested `Option<Option<T>>` so we can tell an
/// absent key (`None`) apart from an explicit `null` (`Some(None)`). Pair with
/// `#[serde(default)]` so a missing key stays `None`.
fn deserialize_double_option<'de, D, T>(de: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::deserialize(de)?))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchScript {
    pub id: String,
    pub game_id: String,
    pub script_type: ScriptType,
    pub name: String,
    pub command: String,
    pub arguments: Option<String>,
    pub working_directory: Option<String>,
    pub run_on_error: bool,
    pub sort_order: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ScriptType {
    PreLaunch,
    PostExit,
}

impl ScriptType {
    pub fn as_str(&self) -> &'static str {
        match self {
            ScriptType::PreLaunch => "pre_launch",
            ScriptType::PostExit => "post_exit",
        }
    }
}

impl TryFrom<String> for ScriptType {
    type Error = String;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        match s.as_str() {
            "pre_launch" => Ok(ScriptType::PreLaunch),
            "post_exit" => Ok(ScriptType::PostExit),
            other => Err(format!("Unknown script type: {other}")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateScriptRequest {
    pub game_id: String,
    pub script_type: ScriptType,
    pub name: String,
    pub command: String,
    pub arguments: Option<String>,
    pub working_directory: Option<String>,
    pub run_on_error: Option<bool>,
    pub sort_order: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchHistory {
    pub id: String,
    pub game_id: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub exit_code: Option<i64>,
    pub pre_script_log: Option<String>,
    pub post_script_log: Option<String>,
    pub error_message: Option<String>,
}
