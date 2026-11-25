use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineProfile {
    pub id: String,
    pub name: String,
    pub subtitle: Option<String>,
    pub icon_path: Option<String>,
    pub db_filename: String,
    pub sort_order: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateEngineProfileRequest {
    pub name: String,
    pub subtitle: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateEngineProfileRequest {
    pub name: Option<String>,
    pub subtitle: Option<String>,
    pub icon_path: Option<String>,
    pub sort_order: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfileEntry {
    pub id: String,
    pub engine_profile_id: String,
    pub name: String,
    pub avatar_path: Option<String>,
    pub is_default: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateUserProfileRequest {
    pub engine_profile_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateUserProfileRequest {
    pub name: Option<String>,
    pub avatar_source_path: Option<String>,
    pub is_default: Option<bool>,
}

/// Returned by select_engine_profile so the frontend has everything in one call.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineProfileSelection {
    pub engine_profile: EngineProfile,
    pub user_profiles: Vec<UserProfileEntry>,
}
