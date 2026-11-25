use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Platform (parsed from bundled platforms.yaml)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Platform {
    pub id: String,
    pub name: String,
    pub igdb_id: Option<i64>,
    #[serde(default)]
    pub extensions: Vec<String>,
}

// ---------------------------------------------------------------------------
// EmulatorDefinition (parsed from bundled emulators/<id>/emulator.yaml)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmulatorDefinitionProfile {
    pub id: String,
    pub name: String,
    /// Regex matched against filenames in install_dir to locate the EXE.
    pub executable_pattern: String,
    pub startup_arguments: String,
    #[serde(default)]
    pub platforms: Vec<String>,
    #[serde(default)]
    pub image_extensions: Vec<String>,
    /// Extra files that must exist in install_dir to confirm this profile
    /// (e.g. "Qt5Core.dll" for Qt RPCS3 vs Qt6Core.dll for Qt6).
    #[serde(default)]
    pub profile_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmulatorDefinition {
    pub id: String,
    pub name: String,
    pub website: String,
    pub profiles: Vec<EmulatorDefinitionProfile>,
}

// ---------------------------------------------------------------------------
// Emulator (installed instance in the DB)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Emulator {
    pub id: String,
    /// References `EmulatorDefinition.id` in the registry.
    pub definition_id: String,
    pub name: String,
    pub install_dir: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateEmulatorRequest {
    pub definition_id: String,
    pub name: String,
    pub install_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateEmulatorRequest {
    pub name: Option<String>,
    pub install_dir: Option<String>,
}

// ---------------------------------------------------------------------------
// EmulatorProfile (launchable config in the DB)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum EmulatorProfileKind {
    Builtin,
    Custom,
}

impl EmulatorProfileKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            EmulatorProfileKind::Builtin => "builtin",
            EmulatorProfileKind::Custom => "custom",
        }
    }
}

impl TryFrom<String> for EmulatorProfileKind {
    type Error = String;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        match s.as_str() {
            "builtin" => Ok(EmulatorProfileKind::Builtin),
            "custom" => Ok(EmulatorProfileKind::Custom),
            other => Err(format!("Unknown emulator profile kind: {other}")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmulatorProfile {
    pub id: String,
    pub emulator_id: String,
    pub kind: EmulatorProfileKind,
    /// For builtin profiles: which YAML profile this maps to.
    pub built_in_profile_id: Option<String>,
    pub name: String,
    /// For builtin profiles this is None; the EXE is found via regex
    /// in the emulator's install_dir at launch time.
    pub executable_path: Option<String>,
    pub arguments_template: String,
    pub working_directory: Option<String>,
    pub platforms: Vec<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateEmulatorProfileRequest {
    pub emulator_id: String,
    pub kind: EmulatorProfileKind,
    pub built_in_profile_id: Option<String>,
    pub name: String,
    pub executable_path: Option<String>,
    pub arguments_template: String,
    pub working_directory: Option<String>,
    pub platforms: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateEmulatorProfileRequest {
    pub name: Option<String>,
    pub executable_path: Option<String>,
    pub arguments_template: Option<String>,
    pub working_directory: Option<String>,
    pub platforms: Option<Vec<String>>,
}

// ---------------------------------------------------------------------------
// Scanner result types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RomScanResult {
    pub path: String,
    pub title: String,
    pub platform_id: String,
    pub extension: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmulatorScanResult {
    pub definition_id: String,
    pub profile_id: String,
    pub install_dir: String,
    pub executable_path: String,
    pub emulator_name: String,
    pub profile_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutableScanResult {
    pub path: String,
    pub title: String,
}

// ---------------------------------------------------------------------------
// Bulk-import requests (user confirms selections in the UI)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportRomRequest {
    pub title: String,
    pub rom_path: String,
    pub platform_id: String,
    pub emulator_profile_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportExecutableRequest {
    pub title: String,
    pub executable_path: String,
    pub platform: Option<String>,
}
