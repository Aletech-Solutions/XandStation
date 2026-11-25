use tauri::State;

use crate::domain::game::{
    CreateGameRequest, CreateScriptRequest, Game, LaunchScript, UpdateGameRequest,
};
use crate::services::active_profile::ActiveProfile;
use crate::services::db;

#[tauri::command]
pub async fn create_game(
    active: State<'_, ActiveProfile>,
    request: CreateGameRequest,
) -> Result<Game, String> {
    let pool = active.profile_pool().await;
    db::create_game(&pool, request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_game(active: State<'_, ActiveProfile>, id: String) -> Result<Option<Game>, String> {
    let pool = active.profile_pool().await;
    db::get_game(&pool, &id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_games(active: State<'_, ActiveProfile>) -> Result<Vec<Game>, String> {
    let pool = active.profile_pool().await;
    db::list_games(&pool).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_game(
    active: State<'_, ActiveProfile>,
    id: String,
    request: UpdateGameRequest,
) -> Result<Option<Game>, String> {
    let pool = active.profile_pool().await;
    db::update_game(&pool, &id, request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_game(active: State<'_, ActiveProfile>, id: String) -> Result<(), String> {
    let pool = active.profile_pool().await;
    db::delete_game(&pool, &id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_script(
    active: State<'_, ActiveProfile>,
    request: CreateScriptRequest,
) -> Result<LaunchScript, String> {
    let pool = active.profile_pool().await;
    db::create_script(&pool, request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_scripts(
    active: State<'_, ActiveProfile>,
    game_id: String,
) -> Result<Vec<LaunchScript>, String> {
    let pool = active.profile_pool().await;
    db::list_scripts(&pool, &game_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_script(active: State<'_, ActiveProfile>, id: String) -> Result<(), String> {
    let pool = active.profile_pool().await;
    db::delete_script(&pool, &id)
        .await
        .map_err(|e| e.to_string())
}
