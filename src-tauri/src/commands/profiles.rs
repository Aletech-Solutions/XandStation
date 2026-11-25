use std::path::Path;
use std::str::FromStr;

use tauri::{AppHandle, Manager, State};

use crate::domain::profile::{
    CreateEngineProfileRequest, CreateUserProfileRequest, EngineProfile, EngineProfileSelection,
    UpdateEngineProfileRequest, UpdateUserProfileRequest, UserProfileEntry,
};
use crate::services::active_profile::ActiveProfile;
use crate::services::db;

// ---------------------------------------------------------------------------
// Engine profiles
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn list_engine_profiles(
    active: State<'_, ActiveProfile>,
) -> Result<Vec<EngineProfile>, String> {
    db::list_engine_profiles(active.master())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_engine_profile(
    active: State<'_, ActiveProfile>,
    request: CreateEngineProfileRequest,
) -> Result<EngineProfile, String> {
    let slug = slug_from_name(&request.name);
    let db_filename = format!("{slug}.db");

    let existing = db::list_engine_profiles(active.master())
        .await
        .map_err(|e| e.to_string())?;
    let final_filename = if existing.iter().any(|p| p.db_filename == db_filename) {
        let ts = chrono::Utc::now().timestamp();
        format!("{slug}-{ts}.db")
    } else {
        db_filename
    };

    let ep = db::create_engine_profile(active.master(), request, &final_filename)
        .await
        .map_err(|e| e.to_string())?;

    // Pre-create the per-profile database so it's ready when selected.
    let db_path = active.app_data_dir().join(&final_filename);
    let db_url = format!("sqlite:{}", db_path.display());
    let opts = sqlx::sqlite::SqliteConnectOptions::from_str(&db_url)
        .map_err(|e| e.to_string())?
        .create_if_missing(true);
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(2)
        .connect_with(opts)
        .await
        .map_err(|e| e.to_string())?;
    db::run_migrations(&pool).await.map_err(|e| e.to_string())?;

    let _ = db::create_user_profile(
        active.master(),
        CreateUserProfileRequest {
            engine_profile_id: ep.id.clone(),
            name: "Player".to_string(),
        },
    )
    .await;

    Ok(ep)
}

#[tauri::command]
pub async fn update_engine_profile(
    active: State<'_, ActiveProfile>,
    id: String,
    request: UpdateEngineProfileRequest,
) -> Result<Option<EngineProfile>, String> {
    db::update_engine_profile(active.master(), &id, request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_engine_profile(
    active: State<'_, ActiveProfile>,
    id: String,
) -> Result<(), String> {
    let all = db::list_engine_profiles(active.master())
        .await
        .map_err(|e| e.to_string())?;
    if all.len() <= 1 {
        return Err("Cannot delete the last engine profile.".to_string());
    }

    if active.active_engine_profile_id().await.as_deref() == Some(&*id) {
        return Err(
            "Cannot delete the currently active engine profile. Switch to another profile first."
                .to_string(),
        );
    }

    let db_filename = db::delete_engine_profile(active.master(), &id)
        .await
        .map_err(|e| e.to_string())?;

    if !db_filename.is_empty() {
        let db_path = active.app_data_dir().join(&db_filename);
        let _ = std::fs::remove_file(db_path);
    }

    Ok(())
}

#[tauri::command]
pub async fn select_engine_profile(
    active: State<'_, ActiveProfile>,
    engine_profile_id: String,
) -> Result<EngineProfileSelection, String> {
    let ep = db::get_engine_profile(active.master(), &engine_profile_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Engine profile not found: {engine_profile_id}"))?;

    active
        .select_engine_profile(&engine_profile_id, &ep.db_filename)
        .await
        .map_err(|e| e.to_string())?;

    let users = db::list_user_profiles(active.master(), &engine_profile_id)
        .await
        .map_err(|e| e.to_string())?;

    if let Some(default_user) = users.iter().find(|u| u.is_default) {
        active
            .set_user_profile_id(Some(default_user.id.clone()))
            .await;
    } else if let Some(first) = users.first() {
        active
            .set_user_profile_id(Some(first.id.clone()))
            .await;
    }

    Ok(EngineProfileSelection {
        engine_profile: ep,
        user_profiles: users,
    })
}

// ---------------------------------------------------------------------------
// User profiles
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn list_user_profiles(
    active: State<'_, ActiveProfile>,
    engine_profile_id: String,
) -> Result<Vec<UserProfileEntry>, String> {
    db::list_user_profiles(active.master(), &engine_profile_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_user_profile(
    active: State<'_, ActiveProfile>,
    request: CreateUserProfileRequest,
) -> Result<UserProfileEntry, String> {
    db::create_user_profile(active.master(), request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_user_profile(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
    id: String,
    request: UpdateUserProfileRequest,
) -> Result<Option<UserProfileEntry>, String> {
    let mut avatar_db_path: Option<String> = None;

    if let Some(ref src) = request.avatar_source_path {
        let trimmed = src.trim();
        if trimmed.is_empty() {
            avatar_db_path = Some(String::new());
        } else {
            let dest = persist_user_avatar(&app, &id, trimmed).map_err(|e| e.to_string())?;
            avatar_db_path = Some(dest);
        }
    }

    db::update_user_profile(
        active.master(),
        &id,
        request.name,
        avatar_db_path,
        request.is_default,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_user_profile(
    active: State<'_, ActiveProfile>,
    id: String,
) -> Result<(), String> {
    db::delete_user_profile(active.master(), &id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn select_user_profile(
    active: State<'_, ActiveProfile>,
    user_profile_id: String,
) -> Result<(), String> {
    active.set_user_profile_id(Some(user_profile_id)).await;
    Ok(())
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn slug_from_name(name: &str) -> String {
    let slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() {
        "profile".to_string()
    } else {
        slug
    }
}

fn persist_user_avatar(
    app: &AppHandle,
    user_id: &str,
    source_path: &str,
) -> Result<String, String> {
    let src = Path::new(source_path);
    if !src.exists() {
        return Err(format!("Avatar source file does not exist: {source_path}"));
    }

    let app_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let profile_dir = app_dir.join("profile");
    std::fs::create_dir_all(&profile_dir).map_err(|e| e.to_string())?;

    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let dest = profile_dir.join(format!("avatar-{user_id}-{stamp}.{ext}"));

    std::fs::copy(src, &dest).map_err(|e| format!("Failed to copy avatar: {e}"))?;
    Ok(dest.to_string_lossy().to_string())
}
