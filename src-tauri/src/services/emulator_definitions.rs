use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};

use crate::domain::emulator::{EmulatorDefinition, Platform};

// ---------------------------------------------------------------------------
// Bundled YAML content (compiled into the binary via include_str!)
// ---------------------------------------------------------------------------

const PLATFORMS_YAML: &str = include_str!("../../resources/platforms.yaml");

const BUNDLED_EMULATORS: &[(&str, &str)] = &[
    ("pcsx2",      include_str!("../../resources/emulators/pcsx2/emulator.yaml")),
    ("rpcs3",      include_str!("../../resources/emulators/rpcs3/emulator.yaml")),
    ("xemu",       include_str!("../../resources/emulators/xemu/emulator.yaml")),
    ("duckstation",include_str!("../../resources/emulators/duckstation/emulator.yaml")),
    ("dolphin",    include_str!("../../resources/emulators/dolphin/emulator.yaml")),
    ("project64",  include_str!("../../resources/emulators/project64/emulator.yaml")),
    ("retroarch",  include_str!("../../resources/emulators/retroarch/emulator.yaml")),
    ("cemu",       include_str!("../../resources/emulators/cemu/emulator.yaml")),
    ("xenia",      include_str!("../../resources/emulators/xenia/emulator.yaml")),
    ("ryujinx",    include_str!("../../resources/emulators/ryujinx/emulator.yaml")),
    ("yuzu",       include_str!("../../resources/emulators/yuzu/emulator.yaml")),
];

// ---------------------------------------------------------------------------
// Registry
// ---------------------------------------------------------------------------

/// Immutable in-memory registry built at startup.
/// Shared across Tauri commands via `Arc<Registry>` managed state.
#[derive(Debug, Clone)]
pub struct Registry {
    platforms: Vec<Platform>,
    emulator_defs: HashMap<String, EmulatorDefinition>,
}

impl Registry {
    /// Parse the bundled YAML data and merge any user overrides found in
    /// `override_dir` (typically `<app_data>/emulators/*.yaml`).
    pub fn load(override_dir: Option<&Path>) -> Result<Arc<Self>> {
        let platforms: Vec<Platform> = serde_yaml::from_str(PLATFORMS_YAML)
            .context("Failed to parse bundled platforms.yaml")?;

        let mut emulator_defs: HashMap<String, EmulatorDefinition> = HashMap::new();

        // Load bundled definitions first.
        for (id, yaml) in BUNDLED_EMULATORS {
            match serde_yaml::from_str::<EmulatorDefinition>(yaml) {
                Ok(def) => { emulator_defs.insert(id.to_string(), def); }
                Err(e) => {
                    eprintln!("[xandstation] Failed to parse bundled emulator '{id}': {e}");
                }
            }
        }

        // Merge user overrides — any emulator.yaml in override_dir wins.
        if let Some(dir) = override_dir {
            if dir.is_dir() {
                for entry in std::fs::read_dir(dir).unwrap_or_else(|_| std::fs::read_dir(".").unwrap()) {
                    let Ok(entry) = entry else { continue };
                    let path: PathBuf = entry.path();
                    if path.extension().and_then(|e| e.to_str()) != Some("yaml") {
                        continue;
                    }
                    match std::fs::read_to_string(&path)
                        .ok()
                        .and_then(|s| serde_yaml::from_str::<EmulatorDefinition>(&s).ok())
                    {
                        Some(def) => {
                            eprintln!("[xandstation] Loaded user emulator override: {}", path.display());
                            emulator_defs.insert(def.id.clone(), def);
                        }
                        None => {
                            eprintln!("[xandstation] Skipping invalid user override: {}", path.display());
                        }
                    }
                }
            }
        }

        Ok(Arc::new(Registry { platforms, emulator_defs }))
    }

    pub fn platforms(&self) -> &[Platform] {
        &self.platforms
    }

    pub fn platform(&self, id: &str) -> Option<&Platform> {
        self.platforms.iter().find(|p| p.id == id)
    }

    pub fn all_definitions(&self) -> impl Iterator<Item = &EmulatorDefinition> {
        self.emulator_defs.values()
    }

    pub fn definition(&self, id: &str) -> Option<&EmulatorDefinition> {
        self.emulator_defs.get(id)
    }

    /// Find the profile definition inside an emulator definition.
    pub fn definition_profile(
        &self,
        def_id: &str,
        profile_id: &str,
    ) -> Option<&crate::domain::emulator::EmulatorDefinitionProfile> {
        self.emulator_defs
            .get(def_id)
            .and_then(|def| def.profiles.iter().find(|p| p.id == profile_id))
    }

    /// Scan `install_dir` for a file matching the executable_pattern regex of
    /// the given definition profile. Returns the first full path found.
    pub fn resolve_exe(
        &self,
        def_id: &str,
        profile_id: &str,
        install_dir: &Path,
    ) -> Option<PathBuf> {
        let profile = self.definition_profile(def_id, profile_id)?;
        let pattern = if cfg!(windows) && !profile.executable_pattern.starts_with("(?i)") {
            format!("(?i){}", profile.executable_pattern)
        } else {
            profile.executable_pattern.clone()
        };
        let re = regex::Regex::new(&pattern).ok()?;

        // Shallow scan of install_dir (emulator EXEs are rarely nested).
        let read = std::fs::read_dir(install_dir).ok()?;
        for entry in read.flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if re.is_match(&name_str) {
                // For builtin profiles validate profile_files are also present.
                let all_present = profile.profile_files.iter().all(|f| {
                    install_dir.join(f).exists()
                });
                if all_present {
                    return Some(entry.path());
                }
            }
        }
        None
    }
}
