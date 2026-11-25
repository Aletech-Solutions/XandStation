use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::Mutex;

use crate::services::db;

/// Holds the master DB pool (always open) and the currently active
/// engine-profile DB pool (swapped when the user selects a different profile).
#[derive(Clone)]
pub struct ActiveProfile {
    inner: Arc<Mutex<Inner>>,
    master_pool: SqlitePool,
    app_data_dir: PathBuf,
}

struct Inner {
    engine_profile_id: Option<String>,
    user_profile_id: Option<String>,
    profile_pool: Option<SqlitePool>,
}

impl ActiveProfile {
    pub fn new(master_pool: SqlitePool, app_data_dir: PathBuf) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                engine_profile_id: None,
                user_profile_id: None,
                profile_pool: None,
            })),
            master_pool,
            app_data_dir,
        }
    }

    /// The master.db pool — always available.
    pub fn master(&self) -> &SqlitePool {
        &self.master_pool
    }

    pub fn app_data_dir(&self) -> &PathBuf {
        &self.app_data_dir
    }

    /// The currently active per-engine-profile pool.
    /// Panics if no profile is selected (callers must gate on profileReady).
    pub async fn profile_pool(&self) -> SqlitePool {
        let guard = self.inner.lock().await;
        guard
            .profile_pool
            .clone()
            .expect("No engine profile selected — profile_pool called before select_engine_profile")
    }

    /// Try to get the profile pool, returning None if not yet selected.
    pub async fn try_profile_pool(&self) -> Option<SqlitePool> {
        let guard = self.inner.lock().await;
        guard.profile_pool.clone()
    }

    pub async fn active_engine_profile_id(&self) -> Option<String> {
        self.inner.lock().await.engine_profile_id.clone()
    }

    pub async fn active_user_profile_id(&self) -> Option<String> {
        self.inner.lock().await.user_profile_id.clone()
    }

    pub async fn set_user_profile_id(&self, id: Option<String>) {
        self.inner.lock().await.user_profile_id = id;
    }

    /// Open (or switch to) the DB for the given engine profile.
    /// Creates the DB file + runs migrations if it doesn't exist yet.
    pub async fn select_engine_profile(
        &self,
        engine_profile_id: &str,
        db_filename: &str,
    ) -> Result<SqlitePool, anyhow::Error> {
        let db_path = self.app_data_dir.join(db_filename);
        let db_url = format!("sqlite:{}", db_path.display());

        let opts = SqliteConnectOptions::from_str(&db_url)?.create_if_missing(true);

        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(opts)
            .await?;

        db::run_migrations(&pool).await?;

        let mut guard = self.inner.lock().await;
        guard.engine_profile_id = Some(engine_profile_id.to_string());
        guard.user_profile_id = None;
        guard.profile_pool = Some(pool.clone());

        Ok(pool)
    }
}
