use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;

use crate::domain::emulator::{
    EmulatorScanResult, ExecutableScanResult, ImportExecutableRequest, ImportRomRequest,
    RomScanResult,
};
use crate::domain::game::Game;
use crate::services::active_profile::ActiveProfile;
use crate::services::{db, emulator_definitions::Registry, scanner};

// ---------------------------------------------------------------------------
// ROM scan
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn scan_roms(
    folder: String,
    platform_id: String,
    registry: State<'_, Arc<Registry>>,
) -> Vec<RomScanResult> {
    scanner::scan_roms(&PathBuf::from(folder), &platform_id, &registry)
}

// ---------------------------------------------------------------------------
// Emulator auto-detection
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn scan_for_emulators(
    extra_roots: Vec<String>,
    registry: State<'_, Arc<Registry>>,
) -> Vec<EmulatorScanResult> {
    let roots: Vec<PathBuf> = extra_roots.into_iter().map(PathBuf::from).collect();
    scanner::scan_for_emulators(&roots, &registry)
}

// ---------------------------------------------------------------------------
// Plain-executable scan
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn scan_executables(folder: String, extensions: Option<Vec<String>>) -> Vec<ExecutableScanResult> {
    let ext_refs: Option<Vec<&str>> = extensions
        .as_ref()
        .map(|v| v.iter().map(|s| s.as_str()).collect());
    scanner::scan_executables(&PathBuf::from(folder), ext_refs.as_deref())
}

// ---------------------------------------------------------------------------
// Bulk import
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn import_scanned_roms(
    active: State<'_, ActiveProfile>,
    items: Vec<ImportRomRequest>,
) -> Result<Vec<Game>, String> {
    let pool = active.profile_pool().await;
    let mut created: Vec<Game> = Vec::with_capacity(items.len());
    for item in items {
        let req = crate::domain::game::CreateGameRequest {
            title: item.title,
            description: None,
            executable_path: String::new(),
            launch_arguments: None,
            working_directory: None,
            install_directory: None,
            platform: Some(item.platform_id),
            genres: None,
            notes: None,
            emulator_profile_id: Some(item.emulator_profile_id),
            rom_path: Some(item.rom_path),
            controller_translation: None,
        };
        let game = db::create_game(&pool, req)
            .await
            .map_err(|e| e.to_string())?;
        created.push(game);
    }
    Ok(created)
}

#[tauri::command]
pub async fn import_scanned_executables(
    active: State<'_, ActiveProfile>,
    items: Vec<ImportExecutableRequest>,
) -> Result<Vec<Game>, String> {
    let pool = active.profile_pool().await;
    let mut created: Vec<Game> = Vec::with_capacity(items.len());
    for item in items {
        let req = crate::domain::game::CreateGameRequest {
            title: item.title,
            description: None,
            executable_path: item.executable_path,
            launch_arguments: None,
            working_directory: None,
            install_directory: None,
            platform: item.platform,
            genres: None,
            notes: None,
            emulator_profile_id: None,
            rom_path: None,
            controller_translation: None,
        };
        let game = db::create_game(&pool, req)
            .await
            .map_err(|e| e.to_string())?;
        created.push(game);
    }
    Ok(created)
}
