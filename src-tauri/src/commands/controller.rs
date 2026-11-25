use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tauri::{AppHandle, State};

use crate::domain::key_mapping::{KeyMapping, KeyMappingInput};
use crate::services::active_profile::ActiveProfile;
use crate::services::{controller_proxy, db, ds4windows, vigem};
use crate::services::controller_proxy::PhysicalController;
use crate::services::vigem::VigemStatus;

const SETTING_CTRL_ENABLED: &str = "controller.translation_enabled";
const SETTING_CTRL_MODE: &str = "controller.global_mode";
const SETTING_DS4W_PATH: &str = "controller.ds4windows_path";

// ---------------------------------------------------------------------------
// Response types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControllerSettings {
    pub global_enabled: bool,
    pub global_mode: String,
    pub ds4windows_path: Option<String>,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

async fn read_global_mode(pool: &SqlitePool) -> String {
    if let Ok(Some(m)) = db::get_setting(pool, SETTING_CTRL_MODE).await {
        let m = m.trim().to_string();
        match m.as_str() {
            "proxy" | "none" => return m,
            "ds4windows" => return "proxy".to_string(),
            _ => {}
        }
    }
    let enabled = db::get_setting(pool, SETTING_CTRL_ENABLED)
        .await
        .ok()
        .flatten()
        .map(|v| v.trim() != "0")
        .unwrap_or(true);
    if enabled {
        "proxy".to_string()
    } else {
        "none".to_string()
    }
}

async fn read_settings(pool: &SqlitePool) -> ControllerSettings {
    let mode = read_global_mode(pool).await;
    let ds4windows_path = db::get_setting(pool, SETTING_DS4W_PATH)
        .await
        .ok()
        .flatten()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    ControllerSettings {
        global_enabled: mode != "none",
        global_mode: mode,
        ds4windows_path,
    }
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn vigem_status() -> Result<VigemStatus, String> {
    Ok(vigem::status().await)
}

#[tauri::command]
pub async fn vigem_install(app: AppHandle) -> Result<VigemStatus, String> {
    vigem::install_latest(&app)
        .await
        .map_err(|e| e.to_string())?;
    Ok(vigem::status().await)
}

#[tauri::command]
pub async fn controller_list_devices() -> Result<Vec<PhysicalController>, String> {
    Ok(controller_proxy::enumerate_devices().await)
}

#[tauri::command]
pub async fn controller_get_settings(
    active: State<'_, ActiveProfile>,
) -> Result<ControllerSettings, String> {
    let pool = active.profile_pool().await;
    Ok(read_settings(&pool).await)
}

#[tauri::command]
pub async fn controller_set_global_enabled(
    active: State<'_, ActiveProfile>,
    enabled: bool,
) -> Result<ControllerSettings, String> {
    let pool = active.profile_pool().await;
    let mode = if enabled { "proxy" } else { "none" };
    db::set_setting(&pool, SETTING_CTRL_MODE, mode)
        .await
        .map_err(|e| e.to_string())?;
    db::set_setting(
        &pool,
        SETTING_CTRL_ENABLED,
        if enabled { "1" } else { "0" },
    )
    .await
    .map_err(|e| e.to_string())?;
    Ok(read_settings(&pool).await)
}

#[tauri::command]
pub async fn controller_set_global_mode(
    active: State<'_, ActiveProfile>,
    mode: String,
) -> Result<ControllerSettings, String> {
    let pool = active.profile_pool().await;
    if !matches!(mode.as_str(), "proxy" | "none") {
        return Err(format!(
            "Invalid controller mode '{}'. Expected proxy or none.",
            mode
        ));
    }
    db::set_setting(&pool, SETTING_CTRL_MODE, &mode)
        .await
        .map_err(|e| e.to_string())?;
    let enabled_str = if mode != "none" { "1" } else { "0" };
    db::set_setting(&pool, SETTING_CTRL_ENABLED, enabled_str)
        .await
        .map_err(|e| e.to_string())?;
    Ok(read_settings(&pool).await)
}

#[tauri::command]
pub async fn controller_set_ds4windows_path(
    active: State<'_, ActiveProfile>,
    path: Option<String>,
) -> Result<ControllerSettings, String> {
    let pool = active.profile_pool().await;
    let value = path.as_deref().unwrap_or("").trim().to_string();
    db::set_setting(&pool, SETTING_DS4W_PATH, &value)
        .await
        .map_err(|e| e.to_string())?;
    Ok(read_settings(&pool).await)
}

#[tauri::command]
pub async fn controller_set_game_override(
    active: State<'_, ActiveProfile>,
    game_id: String,
    override_value: String,
) -> Result<(), String> {
    let pool = active.profile_pool().await;
    let col_value: Option<String> = match override_value.as_str() {
        "always" => Some("always".to_string()),
        "never" => Some("never".to_string()),
        "ds4windows" => Some("ds4windows".to_string()),
        _ => None,
    };

    let req = crate::domain::game::UpdateGameRequest {
        title: None,
        description: None,
        description_html: None,
        cover_image_path: None,
        hero_image_path: None,
        icon_path: None,
        install_directory: None,
        executable_path: None,
        launch_arguments: None,
        working_directory: None,
        platform: None,
        genres: None,
        developers: None,
        publishers: None,
        release_year: None,
        is_favorite: None,
        sort_title: None,
        notes: None,
        screenshots: None,
        emulator_profile_id: None,
        rom_path: None,
        controller_translation: col_value,
        controller_friendly: None,
    };

    db::update_game(&pool, &game_id, req)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn controller_launch_ds4windows(
    active: State<'_, ActiveProfile>,
) -> Result<(), String> {
    let pool = active.profile_pool().await;
    let path = db::get_setting(&pool, SETTING_DS4W_PATH)
        .await
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let path = path.trim().to_string();
    if path.is_empty() {
        return Err(
            "DS4Windows path is not configured. Set it in Settings → Controller Compatibility."
                .to_string(),
        );
    }
    ds4windows::open_ui(&path)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Whether `DS4Windows.exe` is currently running. Polled by the Settings UI
/// (desktop and Big Picture alike) to keep the on/off toggle in sync with
/// reality — e.g. if the user closes it manually or a game session already
/// started/stopped it via the per-game "always run DS4Windows" override.
#[tauri::command]
pub async fn controller_ds4windows_running() -> Result<bool, String> {
    Ok(ds4windows::is_running().await)
}

/// Start DS4Windows silently in the background — used by the Settings
/// on/off toggle so the user can have it running for gameplay without going
/// through the per-game override, e.g. while browsing Big Picture with a
/// DualShock/DualSense pad plugged in.
#[tauri::command]
pub async fn controller_start_ds4windows(
    active: State<'_, ActiveProfile>,
) -> Result<(), String> {
    let pool = active.profile_pool().await;
    let path = db::get_setting(&pool, SETTING_DS4W_PATH)
        .await
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let path = path.trim().to_string();
    if path.is_empty() {
        return Err(
            "DS4Windows path is not configured. Set it in Settings → Controller Compatibility."
                .to_string(),
        );
    }
    ds4windows::start(&path).await.map_err(|e| e.to_string())
}

/// Kill DS4Windows.exe — the "off" side of the Settings toggle.
#[tauri::command]
pub async fn controller_stop_ds4windows() -> Result<(), String> {
    ds4windows::stop().await;
    Ok(())
}

// ---------------------------------------------------------------------------
// Key mapping commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn key_mapping_list(
    active: State<'_, ActiveProfile>,
    game_id: String,
) -> Result<Vec<KeyMapping>, String> {
    let pool = active.profile_pool().await;
    db::list_key_mappings(&pool, &game_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn key_mapping_save(
    active: State<'_, ActiveProfile>,
    game_id: String,
    mappings: Vec<KeyMappingInput>,
) -> Result<Vec<KeyMapping>, String> {
    let pool = active.profile_pool().await;
    db::upsert_key_mappings(&pool, &game_id, &mappings)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn key_mapping_delete(
    active: State<'_, ActiveProfile>,
    game_id: String,
) -> Result<(), String> {
    let pool = active.profile_pool().await;
    db::delete_key_mappings(&pool, &game_id)
        .await
        .map_err(|e| e.to_string())
}
