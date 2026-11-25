use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tauri::{AppHandle, Manager, State};

use crate::domain::profile::{CreateEngineProfileRequest, CreateUserProfileRequest};
use crate::services::active_profile::ActiveProfile;
use crate::services::db;

pub const SETTING_RAWG_API_KEY: &str = "rawg_api_key";
pub const SETTING_IGDB_CLIENT_ID: &str = "igdb_client_id";
pub const SETTING_IGDB_CLIENT_SECRET: &str = "igdb_client_secret";
pub const SETTING_SGDB_API_KEY: &str = "steamgriddb_api_key";

pub const SETTING_PROFILE_ONBOARDED: &str = "profile.onboarded";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfile {
    pub name: Option<String>,
    pub avatar_path: Option<String>,
    pub onboarded: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub rawg_api_key: Option<String>,
    pub igdb_client_id: Option<String>,
    pub igdb_client_secret: Option<String>,
    pub steamgriddb_api_key: Option<String>,
    pub profile: UserProfile,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateSettingsRequest {
    pub rawg_api_key: Option<String>,
    pub igdb_client_id: Option<String>,
    pub igdb_client_secret: Option<String>,
    pub steamgriddb_api_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateProfileRequest {
    pub name: Option<String>,
    pub avatar_source_path: Option<String>,
    pub mark_onboarded: Option<bool>,
}

/// Resolve a setting with precedence: DB setting > env var > None.
async fn resolve_setting(pool: &SqlitePool, db_key: &str, env_key: &str) -> Option<String> {
    if let Ok(Some(value)) = db::get_setting(pool, db_key).await {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    std::env::var(env_key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

pub async fn resolve_rawg_api_key(pool: &SqlitePool) -> Option<String> {
    resolve_setting(pool, SETTING_RAWG_API_KEY, "RAWG_API_KEY").await
}

pub async fn resolve_igdb_credentials(pool: &SqlitePool) -> Option<(String, String)> {
    let id = resolve_setting(pool, SETTING_IGDB_CLIENT_ID, "IGDB_CLIENT_ID").await?;
    let secret = resolve_setting(pool, SETTING_IGDB_CLIENT_SECRET, "IGDB_CLIENT_SECRET").await?;
    Some((id, secret))
}

pub async fn resolve_sgdb_api_key(pool: &SqlitePool) -> Option<String> {
    resolve_setting(pool, SETTING_SGDB_API_KEY, "STEAMGRIDDB_API_KEY").await
}

/// Build the UserProfile from the active user_profiles row in master.
async fn resolve_profile(master_pool: &SqlitePool, user_profile_id: Option<&str>) -> UserProfile {
    if let Some(up_id) = user_profile_id {
        if let Ok(Some(up)) = db::get_user_profile(master_pool, up_id).await {
            let onboarded = db::get_setting(master_pool, SETTING_PROFILE_ONBOARDED)
                .await
                .ok()
                .flatten()
                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                .unwrap_or(false);
            return UserProfile {
                name: Some(up.name),
                avatar_path: up.avatar_path,
                onboarded,
            };
        }
    }
    // Fallback when no user profile is active yet
    let onboarded = db::get_setting(master_pool, SETTING_PROFILE_ONBOARDED)
        .await
        .ok()
        .flatten()
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    UserProfile {
        name: None,
        avatar_path: None,
        onboarded,
    }
}

#[tauri::command]
pub async fn get_settings(active: State<'_, ActiveProfile>) -> Result<AppSettings, String> {
    let master = active.master();
    let up_id = active.active_user_profile_id().await;
    Ok(AppSettings {
        rawg_api_key: resolve_rawg_api_key(master).await,
        igdb_client_id: resolve_setting(master, SETTING_IGDB_CLIENT_ID, "IGDB_CLIENT_ID").await,
        igdb_client_secret: resolve_setting(
            master,
            SETTING_IGDB_CLIENT_SECRET,
            "IGDB_CLIENT_SECRET",
        )
        .await,
        steamgriddb_api_key: resolve_sgdb_api_key(master).await,
        profile: resolve_profile(master, up_id.as_deref()).await,
    })
}

#[tauri::command]
pub async fn update_settings(
    active: State<'_, ActiveProfile>,
    request: UpdateSettingsRequest,
) -> Result<AppSettings, String> {
    let master = active.master();
    if let Some(key) = &request.rawg_api_key {
        db::set_setting(master, SETTING_RAWG_API_KEY, key.trim())
            .await
            .map_err(|e| e.to_string())?;
    }
    if let Some(id) = &request.igdb_client_id {
        db::set_setting(master, SETTING_IGDB_CLIENT_ID, id.trim())
            .await
            .map_err(|e| e.to_string())?;
    }
    if let Some(secret) = &request.igdb_client_secret {
        db::set_setting(master, SETTING_IGDB_CLIENT_SECRET, secret.trim())
            .await
            .map_err(|e| e.to_string())?;
    }
    if let Some(key) = &request.steamgriddb_api_key {
        db::set_setting(master, SETTING_SGDB_API_KEY, key.trim())
            .await
            .map_err(|e| e.to_string())?;
    }

    get_settings(active).await
}

/// Update display name / avatar / onboarding flag via user_profiles (master).
#[tauri::command]
pub async fn update_profile(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
    request: UpdateProfileRequest,
) -> Result<UserProfile, String> {
    let master = active.master();

    // On first launch there are no profiles yet — bootstrap them so the
    // onboarding flow can persist its result without error.
    let user_id = match active.active_user_profile_id().await {
        Some(id) => id,
        None => bootstrap_default_profiles(&active).await?,
    };

    let mut avatar_db_path: Option<String> = None;

    if let Some(src) = &request.avatar_source_path {
        let trimmed = src.trim();
        if trimmed.is_empty() {
            avatar_db_path = Some(String::new());
        } else {
            let dest = persist_avatar(&app, trimmed).map_err(|e| {
                e.chain()
                    .map(|c| c.to_string())
                    .collect::<Vec<_>>()
                    .join(": ")
            })?;
            avatar_db_path = Some(dest);
        }
    }

    db::update_user_profile(master, &user_id, request.name.clone(), avatar_db_path, None)
        .await
        .map_err(|e| e.to_string())?;

    if request.mark_onboarded.unwrap_or(false) {
        db::set_setting(master, SETTING_PROFILE_ONBOARDED, "1")
            .await
            .map_err(|e| e.to_string())?;
    }

    let up_id = active.active_user_profile_id().await;
    Ok(resolve_profile(master, up_id.as_deref()).await)
}

/// Read a raw key-value setting from the per-engine-profile database.
#[tauri::command]
pub async fn get_raw_setting(
    active: State<'_, ActiveProfile>,
    key: String,
) -> Result<Option<String>, String> {
    let pool = active.profile_pool().await;
    db::get_setting(&pool, &key)
        .await
        .map_err(|e| e.to_string())
}

/// Write (upsert) a raw key-value setting into the per-engine-profile database.
#[tauri::command]
pub async fn set_raw_setting(
    active: State<'_, ActiveProfile>,
    key: String,
    value: String,
) -> Result<(), String> {
    let pool = active.profile_pool().await;
    db::set_setting(&pool, &key, &value)
        .await
        .map_err(|e| e.to_string())
}

fn persist_avatar(app: &AppHandle, source_path: &str) -> Result<String> {
    let src = Path::new(source_path);
    if !src.exists() {
        return Err(anyhow!("Avatar source file does not exist: {source_path}"));
    }

    let app_dir = app
        .path()
        .app_data_dir()
        .context("Failed to resolve app data directory")?;
    let profile_dir = app_dir.join("profile");
    std::fs::create_dir_all(&profile_dir)
        .with_context(|| format!("Failed to create {}", profile_dir.display()))?;

    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let dest: PathBuf = profile_dir.join(format!("avatar-{stamp}.{ext}"));

    if let Ok(entries) = std::fs::read_dir(&profile_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("avatar-"))
                .unwrap_or(false)
            {
                let _ = std::fs::remove_file(&p);
            }
        }
    }

    std::fs::copy(src, &dest).with_context(|| {
        format!(
            "Failed to copy avatar from {} to {}",
            src.display(),
            dest.display()
        )
    })?;

    Ok(dest.to_string_lossy().to_string())
}

/// Create a default engine profile + user profile when none exist yet
/// (fresh install). Returns the newly created user profile ID and
/// selects both profiles so subsequent commands work normally.
async fn bootstrap_default_profiles(active: &ActiveProfile) -> Result<String, String> {
    let master = active.master();

    let profiles = db::list_engine_profiles(master)
        .await
        .map_err(|e| e.to_string())?;

    let (ep_id, db_filename) = if let Some(ep) = profiles.first() {
        (ep.id.clone(), ep.db_filename.clone())
    } else {
        let db_filename = "xandstation.db".to_string();
        let ep = db::create_engine_profile(
            master,
            CreateEngineProfileRequest {
                name: "XandStation".to_string(),
                subtitle: None,
            },
            &db_filename,
        )
        .await
        .map_err(|e| e.to_string())?;

        let db_path = active.app_data_dir().join(&db_filename);
        let db_url = format!("sqlite:{}", db_path.display());
        let opts = sqlx::sqlite::SqliteConnectOptions::from_str(&db_url)
            .map_err(|e| e.to_string())?
            .create_if_missing(true);
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(2)
            .connect_with(opts)
            .await
            .map_err(|e| e.to_string())?;
        db::run_migrations(&pool)
            .await
            .map_err(|e| e.to_string())?;

        (ep.id, db_filename)
    };

    active
        .select_engine_profile(&ep_id, &db_filename)
        .await
        .map_err(|e| e.to_string())?;

    let users = db::list_user_profiles(master, &ep_id)
        .await
        .map_err(|e| e.to_string())?;

    let user_id = if let Some(u) = users.first() {
        u.id.clone()
    } else {
        let u = db::create_user_profile(
            master,
            CreateUserProfileRequest {
                engine_profile_id: ep_id,
                name: "Player".to_string(),
            },
        )
        .await
        .map_err(|e| e.to_string())?;
        u.id
    };

    active.set_user_profile_id(Some(user_id.clone())).await;
    Ok(user_id)
}
