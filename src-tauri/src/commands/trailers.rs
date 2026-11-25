use tauri::{AppHandle, State};

use crate::services::active_profile::ActiveProfile;
use crate::services::{db, trailers};
use crate::services::trailers::TrailerSearchResult;

#[tauri::command]
pub async fn get_trailer_path(
    app: AppHandle,
    game_id: String,
) -> Result<Option<String>, String> {
    let opt = trailers::trailer_path_if_exists(&app, &game_id).map_err(|e| e.to_string())?;
    Ok(opt.map(|p| trailers::path_to_string(&p)))
}

#[tauri::command]
pub async fn download_trailer_for_game(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
    game_id: String,
    custom_query: Option<String>,
) -> Result<String, String> {
    let pool = active.profile_pool().await;
    let game = db::get_game(&pool, &game_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Game not found: {game_id}"))?;

    let query = match custom_query {
        Some(q) if !q.trim().is_empty() => q.trim().to_string(),
        _ => trailers::default_query_for(&game.title),
    };

    let path = trailers::download_trailer(&app, &game_id, &query)
        .await
        .map_err(|e| e.to_string())?;
    Ok(trailers::path_to_string(&path))
}

#[tauri::command]
pub async fn delete_trailer_for_game(
    app: AppHandle,
    game_id: String,
) -> Result<(), String> {
    trailers::delete_trailer(&app, &game_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn search_trailers_for_game(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
    game_id: String,
    custom_query: Option<String>,
) -> Result<Vec<TrailerSearchResult>, String> {
    let pool = active.profile_pool().await;
    let game = db::get_game(&pool, &game_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Game not found: {game_id}"))?;

    let query = match custom_query {
        Some(q) if !q.trim().is_empty() => q.trim().to_string(),
        _ => trailers::default_query_for(&game.title),
    };

    trailers::search_trailers(&app, &query)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn download_trailer_for_game_by_url(
    app: AppHandle,
    game_id: String,
    video_url: String,
) -> Result<String, String> {
    let path = trailers::download_trailer_by_url(&app, &game_id, &video_url)
        .await
        .map_err(|e| e.to_string())?;
    Ok(trailers::path_to_string(&path))
}
