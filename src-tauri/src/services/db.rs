use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use sqlx::{sqlite::SqliteRow, Row, SqlitePool};
use uuid::Uuid;

use crate::domain::emulator::{
    CreateEmulatorProfileRequest, CreateEmulatorRequest, Emulator, EmulatorProfile,
    EmulatorProfileKind, UpdateEmulatorProfileRequest, UpdateEmulatorRequest,
};
use crate::domain::game::{
    CreateGameRequest, CreateScriptRequest, Game, LaunchHistory, LaunchScript, ScriptType,
    UpdateGameRequest,
};
use crate::domain::key_mapping::{KeyMapping, KeyMappingInput};
use crate::domain::metadata::{MarketplacePreviewCache, MetadataCache};
use crate::domain::profile::{
    CreateEngineProfileRequest, CreateUserProfileRequest, EngineProfile,
    UpdateEngineProfileRequest, UserProfileEntry,
};

pub async fn run_migrations(pool: &SqlitePool) -> Result<()> {
    sqlx::query(include_str!("../../migrations/0001_initial.sql"))
        .execute(pool)
        .await
        .context("Initial migration failed")?;

    // 0002 / 0003: ADD COLUMN migrations. Wrap each in best-effort handling
    // so re-running the app on an already-migrated database doesn't error
    // out. SQLite has no native "ADD COLUMN IF NOT EXISTS".
    let _ = sqlx::query(include_str!("../../migrations/0002_description_html.sql"))
        .execute(pool)
        .await;
    let _ = sqlx::query(include_str!("../../migrations/0003_screenshots.sql"))
        .execute(pool)
        .await;
    // 0004: emulator/profile tables (CREATE TABLE IF NOT EXISTS — idempotent).
    let _ = sqlx::query(include_str!("../../migrations/0004_emulators.sql"))
        .execute(pool)
        .await;
    // 0005: ADD COLUMN on games for emulator linking — wrapped to survive re-runs.
    let _ = sqlx::query(include_str!("../../migrations/0005_game_emulator_columns.sql"))
        .execute(pool)
        .await;
    // 0006: ADD COLUMN controller_translation on games.
    let _ = sqlx::query(include_str!("../../migrations/0006_controller.sql"))
        .execute(pool)
        .await;
    // 0007: key_mappings table (CREATE TABLE IF NOT EXISTS — idempotent).
    let _ = sqlx::query(include_str!("../../migrations/0007_key_mappings.sql"))
        .execute(pool)
        .await;
    // 0009: ADD COLUMN vault storage tracking on games — wrapped to survive re-runs.
    let _ = sqlx::query(include_str!("../../migrations/0009_vault_storage.sql"))
        .execute(pool)
        .await;
    // 0010: ADD COLUMN controller_friendly flag on games — wrapped to survive re-runs.
    let _ = sqlx::query(include_str!("../../migrations/0010_controller_friendly.sql"))
        .execute(pool)
        .await;
    // 0011: marketplace_preview_cache table (CREATE TABLE IF NOT EXISTS — idempotent).
    let _ = sqlx::query(include_str!("../../migrations/0011_marketplace_preview_cache.sql"))
        .execute(pool)
        .await;

    Ok(())
}

/// Run migrations on the master.db (engine profiles, user profiles, shared emulators).
pub async fn run_master_migrations(pool: &SqlitePool) -> Result<()> {
    sqlx::query(include_str!("../../migrations/0008_master_db.sql"))
        .execute(pool)
        .await
        .context("Master DB migration failed")?;
    Ok(())
}

/// Check if the legacy migration from single-DB to multi-DB has been done.
pub async fn is_legacy_migrated(master_pool: &SqlitePool) -> Result<bool> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM engine_profiles")
        .fetch_one(master_pool)
        .await
        .context("Failed to count engine profiles")?;
    Ok(count > 0)
}

fn serialize_vec(v: &[String]) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "[]".to_string())
}

fn deserialize_vec(s: &str) -> Vec<String> {
    serde_json::from_str(s).unwrap_or_default()
}

fn parse_dt(s: &str) -> DateTime<Utc> {
    s.parse::<DateTime<Utc>>().unwrap_or_else(|_| Utc::now())
}

// ---------------------------------------------------------------------------
// Games
// ---------------------------------------------------------------------------

pub async fn create_game(pool: &SqlitePool, req: CreateGameRequest) -> Result<Game> {
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let platform = req.platform.clone().unwrap_or_else(|| "PC".to_string());
    let genres = serialize_vec(req.genres.as_deref().unwrap_or(&[]));
    let desc = req.description.clone().unwrap_or_default();
    let args = req.launch_arguments.clone().unwrap_or_default();
    let cwd = req.working_directory.clone().unwrap_or_default();
    let install = req.install_directory.clone().unwrap_or_default();
    let notes = req.notes.clone().unwrap_or_default();

    let emulator_profile_id = req.emulator_profile_id.clone().unwrap_or_default();
    let rom_path = req.rom_path.clone().unwrap_or_default();

    sqlx::query(
        "INSERT INTO games (id, title, description, executable_path, launch_arguments,
         working_directory, install_directory, platform, genres, developers, publishers,
         play_time_seconds, is_favorite, notes, emulator_profile_id, rom_path,
         controller_translation, created_at, updated_at)
         VALUES (?,?,?,?,?,?,?,?,?,'[]','[]',0,0,?,?,?,?,?,?)",
    )
    .bind(&id)
    .bind(&req.title)
    .bind(&desc)
    .bind(&req.executable_path)
    .bind(&args)
    .bind(&cwd)
    .bind(&install)
    .bind(&platform)
    .bind(&genres)
    .bind(&notes)
    .bind(&emulator_profile_id)
    .bind(&rom_path)
    .bind(&req.controller_translation)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .context("Failed to insert game")?;

    Ok(Game {
        id,
        title: req.title,
        description: req.description,
        description_html: None,
        cover_image_path: None,
        hero_image_path: None,
        icon_path: None,
        install_directory: req.install_directory,
        executable_path: req.executable_path,
        launch_arguments: req.launch_arguments,
        working_directory: req.working_directory,
        platform,
        genres: req.genres.unwrap_or_default(),
        developers: vec![],
        publishers: vec![],
        release_year: None,
        play_time_seconds: 0,
        last_played_at: None,
        is_favorite: false,
        sort_title: None,
        notes: req.notes,
        screenshots: vec![],
        emulator_profile_id: req.emulator_profile_id,
        rom_path: req.rom_path,
        controller_translation: req.controller_translation,
        controller_friendly: None,
        storage_status: "local".to_string(),
        vault_game_id: None,
        vault_peer_id: None,
        created_at: Utc::now(),
        updated_at: Utc::now(),
    })
}

pub async fn get_game(pool: &SqlitePool, id: &str) -> Result<Option<Game>> {
    let row = sqlx::query("SELECT * FROM games WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .context("Failed to fetch game")?;
    Ok(row.map(row_to_game))
}

pub async fn list_games(pool: &SqlitePool) -> Result<Vec<Game>> {
    let rows = sqlx::query("SELECT * FROM games ORDER BY COALESCE(sort_title, title) ASC")
        .fetch_all(pool)
        .await
        .context("Failed to list games")?;
    Ok(rows.into_iter().map(row_to_game).collect())
}

pub async fn update_game(pool: &SqlitePool, id: &str, req: UpdateGameRequest) -> Result<Option<Game>> {
    let now = Utc::now().to_rfc3339();
    let _sets: Vec<String> = vec!["updated_at = ?".to_string()];

    // We build the SQL dynamically but use a helper struct to carry bound values
    // SQLite doesn't support $N params natively with sqlx in the same way for dynamics,
    // so we use a Vec approach with format! and bind with sqlx's QueryBuilder.
    let mut builder = sqlx::QueryBuilder::new("UPDATE games SET updated_at = ");
    builder.push_bind(&now);

    macro_rules! bind_opt {
        ($field:literal, $val:expr) => {
            if let Some(v) = $val {
                builder.push(concat!(", ", $field, " = "));
                builder.push_bind(v);
            }
        };
    }

    bind_opt!("title", req.title.clone());
    bind_opt!("description", req.description.clone());
    bind_opt!("description_html", req.description_html.clone());
    bind_opt!("cover_image_path", req.cover_image_path.clone());
    bind_opt!("hero_image_path", req.hero_image_path.clone());
    bind_opt!("icon_path", req.icon_path.clone());
    bind_opt!("install_directory", req.install_directory.clone());
    bind_opt!("executable_path", req.executable_path.clone());
    bind_opt!("launch_arguments", req.launch_arguments.clone());
    bind_opt!("working_directory", req.working_directory.clone());
    bind_opt!("platform", req.platform.clone());
    bind_opt!("sort_title", req.sort_title.clone());
    bind_opt!("notes", req.notes.clone());

    if let Some(genres) = &req.genres {
        builder.push(", genres = ");
        builder.push_bind(serialize_vec(genres));
    }
    if let Some(devs) = &req.developers {
        builder.push(", developers = ");
        builder.push_bind(serialize_vec(devs));
    }
    if let Some(pubs) = &req.publishers {
        builder.push(", publishers = ");
        builder.push_bind(serialize_vec(pubs));
    }
    if let Some(shots) = &req.screenshots {
        builder.push(", screenshots = ");
        builder.push_bind(serialize_vec(shots));
    }
    bind_opt!("emulator_profile_id", req.emulator_profile_id.clone());
    bind_opt!("rom_path", req.rom_path.clone());
    bind_opt!("controller_translation", req.controller_translation.clone());
    if let Some(yr) = req.release_year {
        builder.push(", release_year = ");
        builder.push_bind(yr);
    }
    if let Some(fav) = req.is_favorite {
        builder.push(", is_favorite = ");
        builder.push_bind(if fav { 1i64 } else { 0i64 });
    }
    if let Some(cf) = req.controller_friendly {
        builder.push(", controller_friendly = ");
        builder.push_bind(cf.map(|b| if b { 1i64 } else { 0i64 }));
    }

    builder.push(" WHERE id = ");
    builder.push_bind(id);

    builder.build().execute(pool).await.context("Failed to update game")?;
    get_game(pool, id).await
}

pub async fn delete_game(pool: &SqlitePool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM games WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .context("Failed to delete game")?;
    Ok(())
}

pub async fn get_game_by_vault_id(pool: &SqlitePool, vault_game_id: &str) -> Result<Option<Game>> {
    let row = sqlx::query("SELECT * FROM games WHERE vault_game_id = ?")
        .bind(vault_game_id)
        .fetch_optional(pool)
        .await
        .context("Failed to fetch game by vault id")?;
    Ok(row.map(row_to_game))
}

/// Update the XandVault storage tracking fields for a game.
pub async fn set_game_vault_status(
    pool: &SqlitePool,
    id: &str,
    storage_status: &str,
    vault_game_id: Option<&str>,
    vault_peer_id: Option<&str>,
) -> Result<()> {
    sqlx::query(
        "UPDATE games SET storage_status = ?, vault_game_id = ?, vault_peer_id = ?,
            updated_at = ? WHERE id = ?",
    )
    .bind(storage_status)
    .bind(vault_game_id)
    .bind(vault_peer_id)
    .bind(Utc::now().to_rfc3339())
    .bind(id)
    .execute(pool)
    .await
    .context("Failed to update game vault status")?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Scripts
// ---------------------------------------------------------------------------

pub async fn create_script(pool: &SqlitePool, req: CreateScriptRequest) -> Result<LaunchScript> {
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let sort_order = req.sort_order.unwrap_or(0);
    let run_on_error = req.run_on_error.unwrap_or(false);
    let args = req.arguments.clone().unwrap_or_default();
    let cwd = req.working_directory.clone().unwrap_or_default();

    sqlx::query(
        "INSERT INTO launch_scripts
         (id, game_id, script_type, name, command, arguments, working_directory, run_on_error, sort_order, created_at)
         VALUES (?,?,?,?,?,?,?,?,?,?)",
    )
    .bind(&id)
    .bind(&req.game_id)
    .bind(req.script_type.as_str())
    .bind(&req.name)
    .bind(&req.command)
    .bind(&args)
    .bind(&cwd)
    .bind(if run_on_error { 1i64 } else { 0i64 })
    .bind(sort_order)
    .bind(&now)
    .execute(pool)
    .await
    .context("Failed to insert script")?;

    Ok(LaunchScript {
        id,
        game_id: req.game_id,
        script_type: req.script_type,
        name: req.name,
        command: req.command,
        arguments: req.arguments,
        working_directory: req.working_directory,
        run_on_error,
        sort_order,
        created_at: Utc::now(),
    })
}

pub async fn list_scripts(pool: &SqlitePool, game_id: &str) -> Result<Vec<LaunchScript>> {
    let rows = sqlx::query(
        "SELECT * FROM launch_scripts WHERE game_id = ? ORDER BY script_type, sort_order",
    )
    .bind(game_id)
    .fetch_all(pool)
    .await
    .context("Failed to list scripts")?;
    Ok(rows.into_iter().filter_map(row_to_script).collect())
}

pub async fn delete_script(pool: &SqlitePool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM launch_scripts WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .context("Failed to delete script")?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Launch history
// ---------------------------------------------------------------------------

pub async fn save_launch_history(pool: &SqlitePool, history: &LaunchHistory) -> Result<()> {
    sqlx::query(
        "INSERT INTO launch_history
         (id, game_id, started_at, ended_at, exit_code, pre_script_log, post_script_log, error_message)
         VALUES (?,?,?,?,?,?,?,?)",
    )
    .bind(&history.id)
    .bind(&history.game_id)
    .bind(history.started_at.to_rfc3339())
    .bind(history.ended_at.map(|d| d.to_rfc3339()).unwrap_or_default())
    .bind(history.exit_code.unwrap_or(0))
    .bind(history.pre_script_log.as_deref().unwrap_or(""))
    .bind(history.post_script_log.as_deref().unwrap_or(""))
    .bind(history.error_message.as_deref().unwrap_or(""))
    .execute(pool)
    .await
    .context("Failed to save launch history")?;
    Ok(())
}

pub async fn update_play_time(pool: &SqlitePool, game_id: &str, elapsed_secs: i64) -> Result<()> {
    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "UPDATE games SET play_time_seconds = play_time_seconds + ?, last_played_at = ?, updated_at = ? WHERE id = ?",
    )
    .bind(elapsed_secs)
    .bind(&now)
    .bind(&now)
    .bind(game_id)
    .execute(pool)
    .await
    .context("Failed to update play time")?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Metadata cache
// ---------------------------------------------------------------------------

pub async fn upsert_metadata_cache(pool: &SqlitePool, cache: &MetadataCache) -> Result<()> {
    sqlx::query(
        "INSERT INTO metadata_cache (id, game_id, provider, external_id, raw_json, fetched_at)
         VALUES (?,?,?,?,?,?)
         ON CONFLICT(id) DO UPDATE SET raw_json = excluded.raw_json, fetched_at = excluded.fetched_at",
    )
    .bind(&cache.id)
    .bind(&cache.game_id)
    .bind(&cache.provider)
    .bind(&cache.external_id)
    .bind(&cache.raw_json)
    .bind(cache.fetched_at.to_rfc3339())
    .execute(pool)
    .await
    .context("Failed to upsert metadata cache")?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Marketplace preview cache (offline display metadata for peer catalog games)
// ---------------------------------------------------------------------------

pub async fn get_marketplace_preview_cache(
    pool: &SqlitePool,
    id: &str,
) -> Result<Option<MarketplacePreviewCache>> {
    let row = sqlx::query(
        "SELECT id, description, genres, developers, publishers, release_year,
                cover_path, hero_path, screenshot_paths, cached_at
         FROM marketplace_preview_cache WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .context("Failed to fetch marketplace preview cache")?;

    Ok(row.map(|r| MarketplacePreviewCache {
        id: r.try_get::<String, _>("id").unwrap_or_default(),
        description: r
            .try_get::<Option<String>, _>("description")
            .unwrap_or(None)
            .filter(|s| !s.is_empty()),
        genres: deserialize_vec(&r.try_get::<String, _>("genres").unwrap_or_default()),
        developers: deserialize_vec(&r.try_get::<String, _>("developers").unwrap_or_default()),
        publishers: deserialize_vec(&r.try_get::<String, _>("publishers").unwrap_or_default()),
        release_year: r.try_get::<Option<i64>, _>("release_year").unwrap_or(None),
        cover_path: r
            .try_get::<Option<String>, _>("cover_path")
            .unwrap_or(None)
            .filter(|s| !s.is_empty()),
        hero_path: r
            .try_get::<Option<String>, _>("hero_path")
            .unwrap_or(None)
            .filter(|s| !s.is_empty()),
        screenshot_paths: deserialize_vec(
            &r.try_get::<String, _>("screenshot_paths").unwrap_or_default(),
        ),
        cached_at: parse_dt(&r.try_get::<String, _>("cached_at").unwrap_or_default()),
    }))
}

pub async fn upsert_marketplace_preview_cache(
    pool: &SqlitePool,
    cache: &MarketplacePreviewCache,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO marketplace_preview_cache
            (id, description, genres, developers, publishers, release_year,
             cover_path, hero_path, screenshot_paths, cached_at)
         VALUES (?,?,?,?,?,?,?,?,?,?)
         ON CONFLICT(id) DO UPDATE SET
            description = excluded.description,
            genres = excluded.genres,
            developers = excluded.developers,
            publishers = excluded.publishers,
            release_year = excluded.release_year,
            cover_path = excluded.cover_path,
            hero_path = excluded.hero_path,
            screenshot_paths = excluded.screenshot_paths,
            cached_at = excluded.cached_at",
    )
    .bind(&cache.id)
    .bind(&cache.description)
    .bind(serialize_vec(&cache.genres))
    .bind(serialize_vec(&cache.developers))
    .bind(serialize_vec(&cache.publishers))
    .bind(cache.release_year)
    .bind(&cache.cover_path)
    .bind(&cache.hero_path)
    .bind(serialize_vec(&cache.screenshot_paths))
    .bind(cache.cached_at.to_rfc3339())
    .execute(pool)
    .await
    .context("Failed to upsert marketplace preview cache")?;
    Ok(())
}

// ---------------------------------------------------------------------------
// App settings (key/value store)
// ---------------------------------------------------------------------------

pub async fn get_setting(pool: &SqlitePool, key: &str) -> Result<Option<String>> {
    let row = sqlx::query("SELECT value FROM app_settings WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await
        .context("Failed to fetch setting")?;
    Ok(row.and_then(|r| r.try_get::<String, _>("value").ok()))
}

pub async fn set_setting(pool: &SqlitePool, key: &str, value: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO app_settings (key, value) VALUES (?, ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await
    .context("Failed to upsert setting")?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Row mappers
// ---------------------------------------------------------------------------

fn row_to_game(row: SqliteRow) -> Game {
    let get_str = |col: &str| -> String {
        row.try_get::<String, _>(col).unwrap_or_default()
    };
    let get_opt_str = |col: &str| -> Option<String> {
        row.try_get::<Option<String>, _>(col).unwrap_or(None).filter(|s| !s.is_empty())
    };
    let get_i64 = |col: &str| -> i64 {
        row.try_get::<i64, _>(col).unwrap_or(0)
    };
    let get_opt_i64 = |col: &str| -> Option<i64> {
        row.try_get::<Option<i64>, _>(col).unwrap_or(None)
    };

    let last_played = get_opt_str("last_played_at")
        .and_then(|s| s.parse::<DateTime<Utc>>().ok());

    Game {
        id: get_str("id"),
        title: get_str("title"),
        description: get_opt_str("description"),
        description_html: get_opt_str("description_html"),
        cover_image_path: get_opt_str("cover_image_path"),
        hero_image_path: get_opt_str("hero_image_path"),
        icon_path: get_opt_str("icon_path"),
        install_directory: get_opt_str("install_directory"),
        executable_path: get_str("executable_path"),
        launch_arguments: get_opt_str("launch_arguments"),
        working_directory: get_opt_str("working_directory"),
        platform: get_str("platform"),
        genres: deserialize_vec(&get_str("genres")),
        developers: deserialize_vec(&get_str("developers")),
        publishers: deserialize_vec(&get_str("publishers")),
        release_year: get_opt_i64("release_year"),
        play_time_seconds: get_i64("play_time_seconds"),
        last_played_at: last_played,
        is_favorite: get_i64("is_favorite") == 1,
        sort_title: get_opt_str("sort_title"),
        notes: get_opt_str("notes"),
        screenshots: deserialize_vec(&get_str("screenshots")),
        emulator_profile_id: get_opt_str("emulator_profile_id"),
        rom_path: get_opt_str("rom_path"),
        controller_translation: get_opt_str("controller_translation"),
        controller_friendly: get_opt_i64("controller_friendly").map(|v| v == 1),
        storage_status: {
            let s = get_opt_str("storage_status");
            s.unwrap_or_else(|| "local".to_string())
        },
        vault_game_id: get_opt_str("vault_game_id"),
        vault_peer_id: get_opt_str("vault_peer_id"),
        created_at: parse_dt(&get_str("created_at")),
        updated_at: parse_dt(&get_str("updated_at")),
    }
}

// ---------------------------------------------------------------------------
// Emulators
// ---------------------------------------------------------------------------

pub async fn create_emulator(pool: &SqlitePool, req: CreateEmulatorRequest) -> Result<Emulator> {
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO emulators (id, definition_id, name, install_dir, created_at, updated_at)
         VALUES (?,?,?,?,?,?)",
    )
    .bind(&id)
    .bind(&req.definition_id)
    .bind(&req.name)
    .bind(&req.install_dir)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .context("Failed to insert emulator")?;

    Ok(Emulator { id, definition_id: req.definition_id, name: req.name, install_dir: req.install_dir, created_at: now.clone(), updated_at: now })
}

pub async fn list_emulators(pool: &SqlitePool) -> Result<Vec<Emulator>> {
    let rows = sqlx::query("SELECT * FROM emulators ORDER BY name ASC")
        .fetch_all(pool)
        .await
        .context("Failed to list emulators")?;
    Ok(rows.into_iter().map(row_to_emulator).collect())
}

pub async fn get_emulator(pool: &SqlitePool, id: &str) -> Result<Option<Emulator>> {
    let row = sqlx::query("SELECT * FROM emulators WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .context("Failed to fetch emulator")?;
    Ok(row.map(row_to_emulator))
}

pub async fn update_emulator(pool: &SqlitePool, id: &str, req: UpdateEmulatorRequest) -> Result<Option<Emulator>> {
    let now = Utc::now().to_rfc3339();
    let mut builder = sqlx::QueryBuilder::new("UPDATE emulators SET updated_at = ");
    builder.push_bind(&now);
    if let Some(n) = req.name { builder.push(", name = "); builder.push_bind(n); }
    if let Some(d) = req.install_dir { builder.push(", install_dir = "); builder.push_bind(d); }
    builder.push(" WHERE id = ");
    builder.push_bind(id);
    builder.build().execute(pool).await.context("Failed to update emulator")?;
    get_emulator(pool, id).await
}

pub async fn delete_emulator(pool: &SqlitePool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM emulators WHERE id = ?")
        .bind(id).execute(pool).await.context("Failed to delete emulator")?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Emulator Profiles
// ---------------------------------------------------------------------------

pub async fn create_emulator_profile(pool: &SqlitePool, req: CreateEmulatorProfileRequest) -> Result<EmulatorProfile> {
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let platforms = serialize_vec(&req.platforms);
    sqlx::query(
        "INSERT INTO emulator_profiles
         (id, emulator_id, kind, built_in_profile_id, name, executable_path,
          arguments_template, working_directory, platforms, created_at)
         VALUES (?,?,?,?,?,?,?,?,?,?)",
    )
    .bind(&id)
    .bind(&req.emulator_id)
    .bind(req.kind.as_str())
    .bind(req.built_in_profile_id.as_deref().unwrap_or(""))
    .bind(&req.name)
    .bind(req.executable_path.as_deref().unwrap_or(""))
    .bind(&req.arguments_template)
    .bind(req.working_directory.as_deref().unwrap_or(""))
    .bind(&platforms)
    .bind(&now)
    .execute(pool)
    .await
    .context("Failed to insert emulator profile")?;

    Ok(EmulatorProfile {
        id,
        emulator_id: req.emulator_id,
        kind: req.kind,
        built_in_profile_id: req.built_in_profile_id,
        name: req.name,
        executable_path: req.executable_path,
        arguments_template: req.arguments_template,
        working_directory: req.working_directory,
        platforms: req.platforms,
        created_at: now,
    })
}

pub async fn list_emulator_profiles(pool: &SqlitePool, emulator_id: &str) -> Result<Vec<EmulatorProfile>> {
    let rows = sqlx::query(
        "SELECT * FROM emulator_profiles WHERE emulator_id = ? ORDER BY name ASC",
    )
    .bind(emulator_id)
    .fetch_all(pool)
    .await
    .context("Failed to list emulator profiles")?;
    Ok(rows.into_iter().filter_map(row_to_emulator_profile).collect())
}

/// All profiles across every installed emulator — used to re-match a
/// portable emulator reference from a restored/pulled game's metadata
/// sidecar against whatever is actually installed on this machine.
pub async fn list_all_emulator_profiles(pool: &SqlitePool) -> Result<Vec<EmulatorProfile>> {
    let rows = sqlx::query("SELECT * FROM emulator_profiles ORDER BY name ASC")
        .fetch_all(pool)
        .await
        .context("Failed to list all emulator profiles")?;
    Ok(rows.into_iter().filter_map(row_to_emulator_profile).collect())
}

pub async fn get_emulator_profile(pool: &SqlitePool, id: &str) -> Result<Option<EmulatorProfile>> {
    let row = sqlx::query("SELECT * FROM emulator_profiles WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .context("Failed to fetch emulator profile")?;
    Ok(row.and_then(row_to_emulator_profile))
}

pub async fn update_emulator_profile(pool: &SqlitePool, id: &str, req: UpdateEmulatorProfileRequest) -> Result<Option<EmulatorProfile>> {
    let mut builder = sqlx::QueryBuilder::new("UPDATE emulator_profiles SET name = name");
    if let Some(n) = req.name { builder.push(", name = "); builder.push_bind(n); }
    if let Some(p) = req.executable_path { builder.push(", executable_path = "); builder.push_bind(p); }
    if let Some(t) = req.arguments_template { builder.push(", arguments_template = "); builder.push_bind(t); }
    if let Some(w) = req.working_directory { builder.push(", working_directory = "); builder.push_bind(w); }
    if let Some(pl) = req.platforms { builder.push(", platforms = "); builder.push_bind(serialize_vec(&pl)); }
    builder.push(" WHERE id = ");
    builder.push_bind(id);
    builder.build().execute(pool).await.context("Failed to update emulator profile")?;
    get_emulator_profile(pool, id).await
}

pub async fn delete_emulator_profile(pool: &SqlitePool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM emulator_profiles WHERE id = ?")
        .bind(id).execute(pool).await.context("Failed to delete emulator profile")?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Emulator row mappers
// ---------------------------------------------------------------------------

fn row_to_emulator(row: SqliteRow) -> Emulator {
    let get_str = |col: &str| -> String { row.try_get::<String, _>(col).unwrap_or_default() };
    Emulator {
        id: get_str("id"),
        definition_id: get_str("definition_id"),
        name: get_str("name"),
        install_dir: get_str("install_dir"),
        created_at: get_str("created_at"),
        updated_at: get_str("updated_at"),
    }
}

fn row_to_emulator_profile(row: SqliteRow) -> Option<EmulatorProfile> {
    let get_str = |col: &str| -> String { row.try_get::<String, _>(col).unwrap_or_default() };
    let get_opt_str = |col: &str| -> Option<String> {
        row.try_get::<Option<String>, _>(col).unwrap_or(None).filter(|s| !s.is_empty())
    };
    let kind = EmulatorProfileKind::try_from(get_str("kind")).ok()?;
    Some(EmulatorProfile {
        id: get_str("id"),
        emulator_id: get_str("emulator_id"),
        kind,
        built_in_profile_id: get_opt_str("built_in_profile_id"),
        name: get_str("name"),
        executable_path: get_opt_str("executable_path"),
        arguments_template: get_str("arguments_template"),
        working_directory: get_opt_str("working_directory"),
        platforms: deserialize_vec(&get_str("platforms")),
        created_at: get_str("created_at"),
    })
}

fn row_to_script(row: SqliteRow) -> Option<LaunchScript> {
    let get_str = |col: &str| -> String {
        row.try_get::<String, _>(col).unwrap_or_default()
    };
    let get_opt_str = |col: &str| -> Option<String> {
        row.try_get::<Option<String>, _>(col).unwrap_or(None).filter(|s| !s.is_empty())
    };
    let get_i64 = |col: &str| -> i64 {
        row.try_get::<i64, _>(col).unwrap_or(0)
    };

    let script_type = ScriptType::try_from(get_str("script_type")).ok()?;
    Some(LaunchScript {
        id: get_str("id"),
        game_id: get_str("game_id"),
        script_type,
        name: get_str("name"),
        command: get_str("command"),
        arguments: get_opt_str("arguments"),
        working_directory: get_opt_str("working_directory"),
        run_on_error: get_i64("run_on_error") == 1,
        sort_order: get_i64("sort_order"),
        created_at: parse_dt(&get_str("created_at")),
    })
}

// ---------------------------------------------------------------------------
// Key mappings
// ---------------------------------------------------------------------------

/// Return all key mappings for a game, ordered by gamepad_input name.
pub async fn list_key_mappings(pool: &SqlitePool, game_id: &str) -> Result<Vec<KeyMapping>> {
    let rows = sqlx::query(
        "SELECT id, game_id, gamepad_input, keyboard_key, created_at \
         FROM key_mappings WHERE game_id = ? ORDER BY gamepad_input ASC",
    )
    .bind(game_id)
    .fetch_all(pool)
    .await
    .context("Failed to list key mappings")?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let get = |col: &str| -> String { row.try_get::<String, _>(col).unwrap_or_default() };
            KeyMapping {
                id: get("id"),
                game_id: get("game_id"),
                gamepad_input: get("gamepad_input"),
                keyboard_key: get("keyboard_key"),
                created_at: get("created_at"),
            }
        })
        .collect())
}

/// Replace all key mappings for a game in a single transaction.
pub async fn upsert_key_mappings(
    pool: &SqlitePool,
    game_id: &str,
    inputs: &[KeyMappingInput],
) -> Result<Vec<KeyMapping>> {
    let mut tx = pool.begin().await.context("Failed to begin transaction")?;

    sqlx::query("DELETE FROM key_mappings WHERE game_id = ?")
        .bind(game_id)
        .execute(&mut *tx)
        .await
        .context("Failed to delete old key mappings")?;

    for input in inputs {
        let id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO key_mappings (id, game_id, gamepad_input, keyboard_key) VALUES (?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(game_id)
        .bind(&input.gamepad_input)
        .bind(&input.keyboard_key)
        .execute(&mut *tx)
        .await
        .context("Failed to insert key mapping")?;
    }

    tx.commit().await.context("Failed to commit key mappings")?;

    list_key_mappings(pool, game_id).await
}

/// Remove all key mappings for a game.
pub async fn delete_key_mappings(pool: &SqlitePool, game_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM key_mappings WHERE game_id = ?")
        .bind(game_id)
        .execute(pool)
        .await
        .context("Failed to delete key mappings")?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Engine profiles (master.db)
// ---------------------------------------------------------------------------

pub async fn list_engine_profiles(pool: &SqlitePool) -> Result<Vec<EngineProfile>> {
    let rows = sqlx::query("SELECT * FROM engine_profiles ORDER BY sort_order ASC, name ASC")
        .fetch_all(pool)
        .await
        .context("Failed to list engine profiles")?;
    Ok(rows.into_iter().map(row_to_engine_profile).collect())
}

pub async fn get_engine_profile(pool: &SqlitePool, id: &str) -> Result<Option<EngineProfile>> {
    let row = sqlx::query("SELECT * FROM engine_profiles WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .context("Failed to fetch engine profile")?;
    Ok(row.map(row_to_engine_profile))
}

pub async fn create_engine_profile(
    pool: &SqlitePool,
    req: CreateEngineProfileRequest,
    db_filename: &str,
) -> Result<EngineProfile> {
    let id = Uuid::new_v4().to_string();
    let now = Utc::now();
    let now_str = now.to_rfc3339();

    let max_order: i64 =
        sqlx::query_scalar("SELECT COALESCE(MAX(sort_order), -1) FROM engine_profiles")
            .fetch_one(pool)
            .await
            .unwrap_or(0);

    sqlx::query(
        "INSERT INTO engine_profiles (id, name, subtitle, icon_path, db_filename, sort_order, created_at, updated_at)
         VALUES (?,?,?,NULL,?,?,?,?)",
    )
    .bind(&id)
    .bind(&req.name)
    .bind(&req.subtitle)
    .bind(db_filename)
    .bind(max_order + 1)
    .bind(&now_str)
    .bind(&now_str)
    .execute(pool)
    .await
    .context("Failed to insert engine profile")?;

    Ok(EngineProfile {
        id,
        name: req.name,
        subtitle: req.subtitle,
        icon_path: None,
        db_filename: db_filename.to_string(),
        sort_order: max_order + 1,
        created_at: now,
        updated_at: now,
    })
}

pub async fn update_engine_profile(
    pool: &SqlitePool,
    id: &str,
    req: UpdateEngineProfileRequest,
) -> Result<Option<EngineProfile>> {
    let now = Utc::now().to_rfc3339();
    let mut builder = sqlx::QueryBuilder::new("UPDATE engine_profiles SET updated_at = ");
    builder.push_bind(&now);

    if let Some(name) = req.name {
        builder.push(", name = ");
        builder.push_bind(name);
    }
    if let Some(subtitle) = req.subtitle {
        builder.push(", subtitle = ");
        builder.push_bind(subtitle);
    }
    if let Some(icon) = req.icon_path {
        builder.push(", icon_path = ");
        builder.push_bind(icon);
    }
    if let Some(order) = req.sort_order {
        builder.push(", sort_order = ");
        builder.push_bind(order);
    }

    builder.push(" WHERE id = ");
    builder.push_bind(id);
    builder
        .build()
        .execute(pool)
        .await
        .context("Failed to update engine profile")?;
    get_engine_profile(pool, id).await
}

pub async fn delete_engine_profile(pool: &SqlitePool, id: &str) -> Result<String> {
    let row = sqlx::query("SELECT db_filename FROM engine_profiles WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .context("Failed to find engine profile for deletion")?;
    let db_filename: String = row
        .map(|r| r.try_get::<String, _>("db_filename").unwrap_or_default())
        .unwrap_or_default();

    sqlx::query("DELETE FROM engine_profiles WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .context("Failed to delete engine profile")?;

    Ok(db_filename)
}

fn row_to_engine_profile(row: SqliteRow) -> EngineProfile {
    let get_str =
        |col: &str| -> String { row.try_get::<String, _>(col).unwrap_or_default() };
    let get_opt_str = |col: &str| -> Option<String> {
        row.try_get::<Option<String>, _>(col)
            .unwrap_or(None)
            .filter(|s| !s.is_empty())
    };
    EngineProfile {
        id: get_str("id"),
        name: get_str("name"),
        subtitle: get_opt_str("subtitle"),
        icon_path: get_opt_str("icon_path"),
        db_filename: get_str("db_filename"),
        sort_order: row.try_get::<i64, _>("sort_order").unwrap_or(0),
        created_at: parse_dt(&get_str("created_at")),
        updated_at: parse_dt(&get_str("updated_at")),
    }
}

// ---------------------------------------------------------------------------
// User profiles (master.db)
// ---------------------------------------------------------------------------

pub async fn list_user_profiles(
    pool: &SqlitePool,
    engine_profile_id: &str,
) -> Result<Vec<UserProfileEntry>> {
    let rows = sqlx::query(
        "SELECT * FROM user_profiles WHERE engine_profile_id = ? ORDER BY is_default DESC, name ASC",
    )
    .bind(engine_profile_id)
    .fetch_all(pool)
    .await
    .context("Failed to list user profiles")?;
    Ok(rows.into_iter().map(row_to_user_profile).collect())
}

pub async fn get_user_profile(pool: &SqlitePool, id: &str) -> Result<Option<UserProfileEntry>> {
    let row = sqlx::query("SELECT * FROM user_profiles WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .context("Failed to fetch user profile")?;
    Ok(row.map(row_to_user_profile))
}

pub async fn create_user_profile(
    pool: &SqlitePool,
    req: CreateUserProfileRequest,
) -> Result<UserProfileEntry> {
    let id = Uuid::new_v4().to_string();
    let now = Utc::now();
    let now_str = now.to_rfc3339();

    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_profiles WHERE engine_profile_id = ?",
    )
    .bind(&req.engine_profile_id)
    .fetch_one(pool)
    .await
    .unwrap_or(0);
    let is_default = count == 0;

    sqlx::query(
        "INSERT INTO user_profiles (id, engine_profile_id, name, avatar_path, is_default, created_at, updated_at)
         VALUES (?,?,?,NULL,?,?,?)",
    )
    .bind(&id)
    .bind(&req.engine_profile_id)
    .bind(&req.name)
    .bind(if is_default { 1i64 } else { 0i64 })
    .bind(&now_str)
    .bind(&now_str)
    .execute(pool)
    .await
    .context("Failed to insert user profile")?;

    Ok(UserProfileEntry {
        id,
        engine_profile_id: req.engine_profile_id,
        name: req.name,
        avatar_path: None,
        is_default,
        created_at: now,
        updated_at: now,
    })
}

pub async fn update_user_profile(
    pool: &SqlitePool,
    id: &str,
    name: Option<String>,
    avatar_path: Option<String>,
    is_default: Option<bool>,
) -> Result<Option<UserProfileEntry>> {
    let now = Utc::now().to_rfc3339();
    let mut builder = sqlx::QueryBuilder::new("UPDATE user_profiles SET updated_at = ");
    builder.push_bind(&now);

    if let Some(n) = name {
        builder.push(", name = ");
        builder.push_bind(n);
    }
    if let Some(a) = avatar_path {
        builder.push(", avatar_path = ");
        builder.push_bind(a);
    }
    if let Some(d) = is_default {
        builder.push(", is_default = ");
        builder.push_bind(if d { 1i64 } else { 0i64 });
    }

    builder.push(" WHERE id = ");
    builder.push_bind(id);
    builder
        .build()
        .execute(pool)
        .await
        .context("Failed to update user profile")?;
    get_user_profile(pool, id).await
}

pub async fn delete_user_profile(pool: &SqlitePool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM user_profiles WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .context("Failed to delete user profile")?;
    Ok(())
}

fn row_to_user_profile(row: SqliteRow) -> UserProfileEntry {
    let get_str =
        |col: &str| -> String { row.try_get::<String, _>(col).unwrap_or_default() };
    let get_opt_str = |col: &str| -> Option<String> {
        row.try_get::<Option<String>, _>(col)
            .unwrap_or(None)
            .filter(|s| !s.is_empty())
    };
    UserProfileEntry {
        id: get_str("id"),
        engine_profile_id: get_str("engine_profile_id"),
        name: get_str("name"),
        avatar_path: get_opt_str("avatar_path"),
        is_default: row.try_get::<i64, _>("is_default").unwrap_or(0) == 1,
        created_at: parse_dt(&get_str("created_at")),
        updated_at: parse_dt(&get_str("updated_at")),
    }
}

/// One-time migration: copy emulators + global settings from the legacy
/// single-DB (`xandstation.db`) into the master.db, and create a default
/// engine profile pointing at the existing DB file.
pub async fn migrate_legacy_to_master(
    master_pool: &SqlitePool,
    legacy_pool: &SqlitePool,
    legacy_db_filename: &str,
    default_profile_name: &str,
    default_subtitle: Option<&str>,
) -> Result<(EngineProfile, UserProfileEntry)> {
    let now = Utc::now();
    let now_str = now.to_rfc3339();
    let ep_id = Uuid::new_v4().to_string();
    let up_id = Uuid::new_v4().to_string();

    sqlx::query(
        "INSERT INTO engine_profiles (id, name, subtitle, db_filename, sort_order, created_at, updated_at)
         VALUES (?,?,?,?,0,?,?)",
    )
    .bind(&ep_id)
    .bind(default_profile_name)
    .bind(&default_subtitle)
    .bind(legacy_db_filename)
    .bind(&now_str)
    .bind(&now_str)
    .execute(master_pool)
    .await
    .context("Failed to create default engine profile during legacy migration")?;

    let legacy_name = get_setting(legacy_pool, "profile.name")
        .await
        .ok()
        .flatten()
        .filter(|v| !v.trim().is_empty());
    let legacy_avatar = get_setting(legacy_pool, "profile.avatar_path")
        .await
        .ok()
        .flatten()
        .filter(|v| !v.trim().is_empty());

    let user_name = legacy_name.unwrap_or_else(|| "Player".to_string());

    sqlx::query(
        "INSERT INTO user_profiles (id, engine_profile_id, name, avatar_path, is_default, created_at, updated_at)
         VALUES (?,?,?,?,1,?,?)",
    )
    .bind(&up_id)
    .bind(&ep_id)
    .bind(&user_name)
    .bind(&legacy_avatar)
    .bind(&now_str)
    .bind(&now_str)
    .execute(master_pool)
    .await
    .context("Failed to create default user profile during legacy migration")?;

    // Copy emulators from legacy DB to master DB
    let emu_rows = sqlx::query("SELECT * FROM emulators")
        .fetch_all(legacy_pool)
        .await
        .unwrap_or_default();

    for row in &emu_rows {
        let id: String = row.try_get("id").unwrap_or_default();
        let def_id: String = row.try_get("definition_id").unwrap_or_default();
        let name: String = row.try_get("name").unwrap_or_default();
        let dir: String = row.try_get("install_dir").unwrap_or_default();
        let cat: String = row.try_get("created_at").unwrap_or_default();
        let uat: String = row.try_get("updated_at").unwrap_or_default();
        let _ = sqlx::query(
            "INSERT OR IGNORE INTO emulators (id, definition_id, name, install_dir, created_at, updated_at) VALUES (?,?,?,?,?,?)",
        )
        .bind(&id)
        .bind(&def_id)
        .bind(&name)
        .bind(&dir)
        .bind(&cat)
        .bind(&uat)
        .execute(master_pool)
        .await;
    }

    // Copy emulator_profiles from legacy DB to master DB
    let ep_rows = sqlx::query("SELECT * FROM emulator_profiles")
        .fetch_all(legacy_pool)
        .await
        .unwrap_or_default();

    for row in &ep_rows {
        let id: String = row.try_get("id").unwrap_or_default();
        let emu_id: String = row.try_get("emulator_id").unwrap_or_default();
        let kind: String = row.try_get("kind").unwrap_or_default();
        let bip: String = row.try_get("built_in_profile_id").unwrap_or_default();
        let name: String = row.try_get("name").unwrap_or_default();
        let exe: String = row.try_get("executable_path").unwrap_or_default();
        let args: String = row.try_get("arguments_template").unwrap_or_default();
        let wd: String = row.try_get("working_directory").unwrap_or_default();
        let plats: String = row.try_get("platforms").unwrap_or_default();
        let cat: String = row.try_get("created_at").unwrap_or_default();
        let _ = sqlx::query(
            "INSERT OR IGNORE INTO emulator_profiles (id, emulator_id, kind, built_in_profile_id, name, executable_path, arguments_template, working_directory, platforms, created_at) VALUES (?,?,?,?,?,?,?,?,?,?)",
        )
        .bind(&id)
        .bind(&emu_id)
        .bind(&kind)
        .bind(&bip)
        .bind(&name)
        .bind(&exe)
        .bind(&args)
        .bind(&wd)
        .bind(&plats)
        .bind(&cat)
        .execute(master_pool)
        .await;
    }

    // Copy global settings (API keys) from legacy DB to master DB
    for key in &["rawg_api_key", "igdb_client_id", "igdb_client_secret"] {
        if let Ok(Some(val)) = get_setting(legacy_pool, key).await {
            if !val.trim().is_empty() {
                let _ = set_setting(master_pool, key, &val).await;
            }
        }
    }

    let engine_profile = EngineProfile {
        id: ep_id,
        name: default_profile_name.to_string(),
        subtitle: default_subtitle.map(|s| s.to_string()),
        icon_path: None,
        db_filename: legacy_db_filename.to_string(),
        sort_order: 0,
        created_at: now,
        updated_at: now,
    };

    let user_profile = UserProfileEntry {
        id: up_id,
        engine_profile_id: engine_profile.id.clone(),
        name: user_name,
        avatar_path: legacy_avatar,
        is_default: true,
        created_at: now,
        updated_at: now,
    };

    Ok((engine_profile, user_profile))
}
