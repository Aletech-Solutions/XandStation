use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use tauri::State;

use crate::domain::emulator::{
    CreateEmulatorProfileRequest, CreateEmulatorRequest, Emulator, EmulatorDefinition,
    EmulatorProfile, UpdateEmulatorProfileRequest, UpdateEmulatorRequest,
};
use crate::domain::emulator::Platform;
use crate::services::active_profile::ActiveProfile;
use crate::services::{db, emulator_definitions::Registry};

// ---------------------------------------------------------------------------
// Platforms
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn list_platforms(registry: State<'_, Arc<Registry>>) -> Vec<Platform> {
    registry.platforms().to_vec()
}

// ---------------------------------------------------------------------------
// Emulator definitions (bundled + user overrides)
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn list_emulator_definitions(registry: State<'_, Arc<Registry>>) -> Vec<EmulatorDefinition> {
    registry.all_definitions().cloned().collect()
}

// ---------------------------------------------------------------------------
// Installed emulators (master pool)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn list_emulators(active: State<'_, ActiveProfile>) -> Result<Vec<Emulator>, String> {
    db::list_emulators(active.master())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_emulator(
    active: State<'_, ActiveProfile>,
    request: CreateEmulatorRequest,
) -> Result<Emulator, String> {
    db::create_emulator(active.master(), request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_emulator(
    active: State<'_, ActiveProfile>,
    id: String,
    request: UpdateEmulatorRequest,
) -> Result<Option<Emulator>, String> {
    db::update_emulator(active.master(), &id, request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_emulator(active: State<'_, ActiveProfile>, id: String) -> Result<(), String> {
    db::delete_emulator(active.master(), &id)
        .await
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Emulator profiles (master pool)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn list_emulator_profiles(
    active: State<'_, ActiveProfile>,
    emulator_id: String,
) -> Result<Vec<EmulatorProfile>, String> {
    db::list_emulator_profiles(active.master(), &emulator_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_emulator_profile(
    active: State<'_, ActiveProfile>,
    request: CreateEmulatorProfileRequest,
) -> Result<EmulatorProfile, String> {
    db::create_emulator_profile(active.master(), request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_emulator_profile(
    active: State<'_, ActiveProfile>,
    id: String,
    request: UpdateEmulatorProfileRequest,
) -> Result<Option<EmulatorProfile>, String> {
    db::update_emulator_profile(active.master(), &id, request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_emulator_profile(
    active: State<'_, ActiveProfile>,
    id: String,
) -> Result<(), String> {
    db::delete_emulator_profile(active.master(), &id)
        .await
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Standalone emulator launch (for configuration / input mapping)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn launch_emulator_standalone(
    active: State<'_, ActiveProfile>,
    registry: State<'_, Arc<Registry>>,
    id: String,
) -> Result<(), String> {
    let master = active.master();
    let emulator = db::get_emulator(master, &id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Emulator not found: {id}"))?;

    let install_dir = Path::new(&emulator.install_dir);

    let profiles = db::list_emulator_profiles(master, &id)
        .await
        .map_err(|e| e.to_string())?;

    let exe_path: String = {
        let mut found: Option<String> = None;

        for profile in &profiles {
            if profile.kind == crate::domain::emulator::EmulatorProfileKind::Builtin {
                let built_in_id = profile.built_in_profile_id.as_deref().unwrap_or("");
                if let Some(p) =
                    registry.resolve_exe(&emulator.definition_id, built_in_id, install_dir)
                {
                    found = Some(p.to_string_lossy().to_string());
                    break;
                }
            }
        }

        if found.is_none() {
            for profile in &profiles {
                if let Some(ref p) = profile.executable_path {
                    let p = p.trim();
                    if !p.is_empty() {
                        found = Some(p.to_string());
                        break;
                    }
                }
            }
        }

        found.ok_or_else(|| {
            format!(
                "Could not find an executable for '{}' in '{}'. \
                 Verify the installation directory.",
                emulator.name, emulator.install_dir
            )
        })?
    };

    if !Path::new(&exe_path).exists() {
        return Err(format!(
            "Emulator executable not found at '{exe_path}'. \
             Verify the installation directory."
        ));
    }

    let working_dir = Path::new(&exe_path)
        .parent()
        .map(|p| p.to_string_lossy().to_string());

    let mut cmd = tokio::process::Command::new(&exe_path);
    if let Some(ref cwd) = working_dir {
        cmd.current_dir(cwd);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.as_std_mut().creation_flags(0x0000_0008);
    }

    cmd.spawn()
        .map_err(|e| format!("Failed to launch emulator '{}': {e}", emulator.name))?;

    eprintln!("[xandstation] launch_emulator_standalone: launched '{exe_path}'");
    Ok(())
}
