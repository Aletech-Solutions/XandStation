//! Tauri commands bridging XandStation to the local XandVault node.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::domain::game::{Game, UpdateGameRequest};
use crate::services::active_profile::ActiveProfile;
use crate::services::db;
use crate::services::game_metadata;
use crate::services::image_cache::ImageCache;
use crate::services::vault_client::{
    build_url, split_host_port, VaultClient, VaultGame, VaultPeer, VaultTransfer, CatalogEntry,
    DEFAULT_VAULT_HOST, DEFAULT_VAULT_PORT, SETTING_VAULT_HOST, SETTING_VAULT_PORT,
    SETTING_VAULT_TOKEN, SETTING_VAULT_URL,
};
use crate::services::vault_node::VaultNodeHandle;

/// Result of reconciling a game's launch config after its files land on this
/// machine (restore) or get created here for the first time (marketplace
/// pull). `needs_manual_config` tells the frontend whether to prompt the user
/// to confirm/point at the executable — either because no metadata sidecar
/// was found in the folder, or because what it pointed at isn't there.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FinalizeResult {
    pub game: Option<Game>,
    pub needs_manual_config: bool,
    pub folder_path: Option<String>,
    pub suggested_executables: Vec<String>,
}

/// A pre-existing peer catalog entry that looks like it's already a copy of
/// the game being archived (same normalized title, same folder size within
/// tolerance) — surfaced so the UI can offer linking instead of re-uploading
/// the whole thing again.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateMatch {
    pub vault_game_id: String,
    pub title: String,
    pub remote_size_bytes: i64,
    pub local_size_bytes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultConfig {
    pub host: String,
    pub port: u16,
    pub token: String,
    pub configured: bool,
}

async fn load_config(active: &ActiveProfile) -> Result<VaultConfig, String> {
    let pool = active.profile_pool().await;
    let host_setting = db::get_setting(&pool, SETTING_VAULT_HOST)
        .await
        .map_err(|e| e.to_string())?
        .filter(|s| !s.trim().is_empty());
    let port_setting = db::get_setting(&pool, SETTING_VAULT_PORT)
        .await
        .map_err(|e| e.to_string())?
        .and_then(|s| s.trim().parse::<u16>().ok());

    let (host, port) = match (host_setting, port_setting) {
        (Some(h), Some(p)) => (h, p),
        _ => {
            // One-time migration from the old combined-URL setting, if present.
            let legacy_url = db::get_setting(&pool, SETTING_VAULT_URL)
                .await
                .map_err(|e| e.to_string())?
                .filter(|s| !s.trim().is_empty());
            match legacy_url {
                Some(url) => split_host_port(&url),
                None => (DEFAULT_VAULT_HOST.to_string(), DEFAULT_VAULT_PORT),
            }
        }
    };

    let token = db::get_setting(&pool, SETTING_VAULT_TOKEN)
        .await
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let configured = !token.trim().is_empty();
    Ok(VaultConfig {
        host,
        port,
        token,
        configured,
    })
}

/// Make sure the embedded "hot" node is up (spawning the bundled binary if
/// nothing is listening yet) before we touch the config. Best-effort: a
/// failure here just means we fall through to whatever's already
/// configured (or the "not configured" error), it doesn't abort the command.
async fn ensure_node(app: &AppHandle, active: &ActiveProfile) {
    if let Some(pool) = active.try_profile_pool().await {
        let handle = app.state::<VaultNodeHandle>();
        crate::services::vault_node::ensure_running(app, &handle, &pool).await;
    }
}

async fn client(app: &AppHandle, active: &ActiveProfile) -> Result<VaultClient, String> {
    ensure_node(app, active).await;
    let cfg = load_config(active).await?;
    if !cfg.configured {
        return Err("XandVault node token not configured (Settings → Storage)".to_string());
    }
    Ok(VaultClient::new(build_url(&cfg.host, cfg.port), cfg.token))
}

#[tauri::command]
pub async fn vault_get_config(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
) -> Result<VaultConfig, String> {
    ensure_node(&app, &active).await;
    load_config(&active).await
}

#[tauri::command]
pub async fn vault_set_config(
    active: State<'_, ActiveProfile>,
    host: String,
    port: u16,
    token: String,
) -> Result<(), String> {
    let pool = active.profile_pool().await;
    db::set_setting(&pool, SETTING_VAULT_HOST, host.trim())
        .await
        .map_err(|e| e.to_string())?;
    db::set_setting(&pool, SETTING_VAULT_PORT, &port.to_string())
        .await
        .map_err(|e| e.to_string())?;
    db::set_setting(&pool, SETTING_VAULT_TOKEN, token.trim())
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Check node reachability; returns the node's settings summary or an error.
#[tauri::command]
pub async fn vault_status(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
) -> Result<Value, String> {
    let client = client(&app, &active).await?;
    client.status().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn vault_list_peers(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
) -> Result<Vec<VaultPeer>, String> {
    let client = client(&app, &active).await?;
    client.list_peers().await.map_err(|e| e.to_string())
}

/// Archive a local game to a cold-storage peer. Resolves the game's folder,
/// registers it with the vault node, starts the archive, and records the
/// resulting vault ids + status on the XandStation game.
#[tauri::command]
pub async fn vault_archive_game(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
    game_id: String,
    peer_id: String,
) -> Result<VaultTransfer, String> {
    let pool = active.profile_pool().await;
    let game = db::get_game(&pool, &game_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "game not found".to_string())?;

    let folder = resolve_game_folder(&game)
        .ok_or_else(|| {
            "could not resolve a real folder on disk for this game — check Install Directory / Executable in Edit Game".to_string()
        })?;

    // Best-effort: drop a portable launch-config sidecar into the folder
    // before it gets copied off. It travels with the files, so a future
    // restore (possibly to a different path) or a marketplace pull onto a
    // different machine can automatically re-configure how to launch this
    // game instead of leaving it broken until someone notices and fixes it
    // by hand.
    {
        let emulator_profile = match &game.emulator_profile_id {
            Some(id) => db::get_emulator_profile(active.master(), id).await.ok().flatten(),
            None => None,
        };
        let sidecar = game_metadata::build_sidecar(&game, std::path::Path::new(&folder), emulator_profile.as_ref());
        game_metadata::write_sidecar(std::path::Path::new(&folder), &sidecar);
    }

    let client = client(&app, &active).await?;
    // Cover/hero start unset: a bare local filesystem path is meaningless to
    // the vault node's own dashboard (much less a peer's), so the actual
    // bytes are uploaded separately right below instead.
    let vault_game_id = client
        .import_game(&folder, &game.title, None)
        .await
        .map_err(|e| e.to_string())?;

    // Best-effort: hand the vault node our own cover/hero art (whichever the
    // user picked or metadata enrichment already downloaded) so the catalog
    // entry has something real to show — including to peers — instead of
    // relying on the vault's own online "enrich" fetch.
    for (kind, path) in [
        ("cover", game.cover_image_path.as_deref()),
        ("hero", game.hero_image_path.as_deref()),
    ] {
        if let Some(path) = path {
            if std::path::Path::new(path).is_file() {
                if let Err(e) = client.upload_game_image(&vault_game_id, kind, path).await {
                    eprintln!("[vault] failed to upload {kind} image for '{}': {e:#}", game.title);
                }
            }
        }
    }

    let transfer = client
        .archive(&vault_game_id, &peer_id)
        .await
        .map_err(|e| e.to_string())?;

    db::set_game_vault_status(
        &pool,
        &game_id,
        "transferring",
        Some(&vault_game_id),
        Some(&peer_id),
    )
    .await
    .map_err(|e| e.to_string())?;

    Ok(transfer)
}

/// Check whether the target peer already holds a copy of this game before
/// paying to transfer it again — matches on normalized title plus folder
/// size (within a small tolerance, since a freshly-written metadata sidecar
/// or filesystem allocation differences can shift byte counts slightly
/// without the contents actually differing). Read-only: never touches the
/// vault catalog or local files. Call before `vault_archive_game`; if it
/// returns a match, `vault_link_existing_archive` skips the transfer
/// entirely and just points this game at what's already there.
#[tauri::command]
pub async fn vault_find_duplicate_archive(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
    game_id: String,
    peer_id: String,
) -> Result<Option<DuplicateMatch>, String> {
    let pool = active.profile_pool().await;
    let game = db::get_game(&pool, &game_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "game not found".to_string())?;

    let folder = match resolve_game_folder(&game) {
        Some(f) => f,
        None => return Ok(None),
    };

    let local_size_bytes = dir_size_bytes(std::path::Path::new(&folder))
        .await
        .unwrap_or(0);
    if local_size_bytes == 0 {
        return Ok(None);
    }

    let client = client(&app, &active).await?;
    let catalog = client.catalog().await.map_err(|e| e.to_string())?;

    let normalized_title = normalize_for_match(&game.title);
    let best = catalog
        .into_iter()
        .filter(|entry| entry.peer_id.as_deref() == Some(peer_id.as_str()))
        .filter(|entry| normalize_for_match(&entry.game.title) == normalized_title)
        .filter(|entry| sizes_close_enough(entry.game.size_bytes as u64, local_size_bytes))
        .min_by_key(|entry| (entry.game.size_bytes - local_size_bytes as i64).abs());

    Ok(best.map(|entry| DuplicateMatch {
        vault_game_id: entry.game.id,
        title: entry.game.title,
        remote_size_bytes: entry.game.size_bytes,
        local_size_bytes: local_size_bytes as i64,
    }))
}

/// Link a local game to an archived copy that already exists on `peer_id`
/// instead of re-uploading it — then frees the disk space by deleting the
/// local copy. Re-checks the folder size right before deleting (the same
/// verify-before-delete spirit as the vault node's own archive flow) in
/// case anything changed since `vault_find_duplicate_archive` was called;
/// aborts without deleting anything if it no longer looks like a match.
#[tauri::command]
pub async fn vault_link_existing_archive(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
    game_id: String,
    peer_id: String,
    vault_game_id: String,
    expected_size_bytes: i64,
) -> Result<Game, String> {
    let pool = active.profile_pool().await;
    let game = db::get_game(&pool, &game_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "game not found".to_string())?;

    let folder = resolve_game_folder(&game)
        .ok_or_else(|| "could not resolve a real folder on disk for this game".to_string())?;

    let current_size = dir_size_bytes(std::path::Path::new(&folder))
        .await
        .map_err(|e| e.to_string())?;
    if !sizes_close_enough(current_size, expected_size_bytes.max(0) as u64) {
        return Err(
            "folder contents changed since the match was found — refusing to delete, archive normally instead"
                .to_string(),
        );
    }

    let client = client(&app, &active).await?;

    // Clean up a stray local vault-catalog row from an earlier failed
    // archive attempt (import already succeeded, the transfer itself
    // didn't) — otherwise it'd sit orphaned once the folder it points at
    // is gone. Best-effort: never blocks linking.
    if let Some(previous_vault_id) = game.vault_game_id.as_deref() {
        if previous_vault_id != vault_game_id {
            if let Err(e) = client.delete_game(previous_vault_id).await {
                eprintln!("[vault] failed to clean up stray local catalog row '{previous_vault_id}': {e:#}");
            }
        }
    }

    tokio::task::spawn_blocking(move || remove_dir_all_robust(std::path::Path::new(&folder)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("failed to delete local files: {e}"))?;

    db::set_game_vault_status(&pool, &game_id, "archived", Some(&vault_game_id), Some(&peer_id))
        .await
        .map_err(|e| e.to_string())?;

    db::get_game(&pool, &game_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "game not found after update".to_string())
}

/// Restore an archived game back to local storage.
#[tauri::command]
pub async fn vault_restore_game(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
    game_id: String,
) -> Result<VaultTransfer, String> {
    let pool = active.profile_pool().await;
    let game = db::get_game(&pool, &game_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "game not found".to_string())?;
    let vault_game_id = game
        .vault_game_id
        .clone()
        .ok_or_else(|| "game is not archived".to_string())?;

    let client = client(&app, &active).await?;
    let transfer = client
        .restore(&vault_game_id)
        .await
        .map_err(|e| e.to_string())?;

    db::set_game_vault_status(
        &pool,
        &game_id,
        "transferring",
        Some(&vault_game_id),
        game.vault_peer_id.as_deref(),
    )
    .await
    .map_err(|e| e.to_string())?;

    Ok(transfer)
}

/// Reconcile a restored game's launch config: the vault node commits
/// restored files under its own storage root, which is almost never the
/// game's original folder path, so whatever `executable_path` was saved
/// before archiving is now stale. Reads the folder's metadata sidecar (if
/// any) to re-point everything at the new location, matching any emulator
/// profile by its portable id. Call this once a restore transfer for
/// `game_id` reaches "completed".
#[tauri::command]
pub async fn vault_finalize_restore(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
    game_id: String,
) -> Result<FinalizeResult, String> {
    let pool = active.profile_pool().await;
    let game = db::get_game(&pool, &game_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "game not found".to_string())?;
    let vault_game_id = game
        .vault_game_id
        .clone()
        .ok_or_else(|| "game has no vault id".to_string())?;

    let client = client(&app, &active).await?;
    let vgame = client.get_game(&vault_game_id).await.map_err(|e| e.to_string())?;
    let folder = std::path::Path::new(&vgame.folder_path);

    let sidecar = game_metadata::read_sidecar(folder);
    let all_profiles = db::list_all_emulator_profiles(active.master())
        .await
        .map_err(|e| e.to_string())?;

    let mut update = UpdateGameRequest {
        install_directory: Some(vgame.folder_path.clone()),
        ..Default::default()
    };
    let mut needs_manual = true;

    if let Some(sc) = &sidecar {
        let resolved = game_metadata::resolve_launch(sc, folder, &all_profiles);
        update.platform = Some(sc.platform.clone());
        update.launch_arguments = sc.launch_arguments.clone();
        update.working_directory = resolved.working_directory.clone();
        if sc.is_emulated {
            update.executable_path = Some(String::new());
            update.emulator_profile_id = Some(resolved.emulator_profile_id.clone().unwrap_or_default());
            update.rom_path = Some(resolved.rom_path.clone().unwrap_or_default());
        } else {
            update.executable_path = Some(resolved.executable_path.clone());
            update.emulator_profile_id = Some(String::new());
            update.rom_path = Some(String::new());
        }
        needs_manual = !resolved.fully_resolved;
    }

    db::update_game(&pool, &game_id, update)
        .await
        .map_err(|e| e.to_string())?;

    let suggested_executables = if needs_manual {
        game_metadata::suggest_executables(folder)
    } else {
        vec![]
    };
    let updated_game = db::get_game(&pool, &game_id).await.map_err(|e| e.to_string())?;

    Ok(FinalizeResult {
        game: updated_game,
        needs_manual_config: needs_manual,
        folder_path: Some(vgame.folder_path),
        suggested_executables,
    })
}

/// Turn a completed marketplace pull into a real, launchable library entry.
/// The vault node only ever creates a *vault catalog* record when pulling a
/// game from a peer — this bridges that into a proper XandStation `Game` row,
/// auto-configuring its launch settings from the folder's metadata sidecar
/// when present. Idempotent: calling it again for a vault game id that's
/// already linked to a library row just returns that row.
#[tauri::command]
pub async fn vault_finalize_pull(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
    image_cache: State<'_, ImageCache>,
    vault_game_id: String,
) -> Result<FinalizeResult, String> {
    let pool = active.profile_pool().await;

    if let Some(existing) = db::get_game_by_vault_id(&pool, &vault_game_id)
        .await
        .map_err(|e| e.to_string())?
    {
        let still_needs_config =
            existing.executable_path.trim().is_empty() && existing.emulator_profile_id.is_none();
        let suggested_executables = if still_needs_config {
            existing
                .install_directory
                .as_deref()
                .map(|d| game_metadata::suggest_executables(std::path::Path::new(d)))
                .unwrap_or_default()
        } else {
            vec![]
        };
        return Ok(FinalizeResult {
            folder_path: existing.install_directory.clone(),
            needs_manual_config: still_needs_config,
            suggested_executables,
            game: Some(existing),
        });
    }

    let client = client(&app, &active).await?;
    let vgame = client.get_game(&vault_game_id).await.map_err(|e| e.to_string())?;
    let folder = std::path::Path::new(&vgame.folder_path);

    let sidecar = game_metadata::read_sidecar(folder);
    let all_profiles = db::list_all_emulator_profiles(active.master())
        .await
        .map_err(|e| e.to_string())?;

    let mut req = crate::domain::game::CreateGameRequest {
        title: vgame.title.clone(),
        description: vgame.description.clone(),
        executable_path: String::new(),
        launch_arguments: None,
        working_directory: None,
        install_directory: Some(vgame.folder_path.clone()),
        platform: Some("PC".to_string()),
        genres: Some(vgame.genres.clone()),
        notes: None,
        emulator_profile_id: None,
        rom_path: None,
        controller_translation: None,
    };

    let mut needs_manual = true;
    if let Some(sc) = &sidecar {
        let resolved = game_metadata::resolve_launch(sc, folder, &all_profiles);
        req.platform = Some(sc.platform.clone());
        req.launch_arguments = sc.launch_arguments.clone();
        req.working_directory = resolved.working_directory.clone();
        if sc.is_emulated {
            req.emulator_profile_id = resolved.emulator_profile_id.clone();
            req.rom_path = resolved.rom_path.clone();
        } else {
            req.executable_path = resolved.executable_path.clone();
        }
        needs_manual = !resolved.fully_resolved;
    }

    let created = db::create_game(&pool, req).await.map_err(|e| e.to_string())?;
    db::set_game_vault_status(&pool, &created.id, "local", Some(&vault_game_id), None)
        .await
        .map_err(|e| e.to_string())?;

    // `CreateGameRequest` has no room for cover/hero art or developer/
    // publisher/release-year metadata, so a freshly pulled game would
    // otherwise show up blank in the library until manually re-enriched.
    // Backfill it here from whatever the vault node already knows about the
    // title (either genuinely enriched art, or a custom image the archiving
    // machine set) — this is the same "own infra" the desktop enrichment
    // flow uses, just applied automatically right after a pull.
    backfill_pulled_metadata(&pool, &image_cache, &client, &created.id, &vgame).await;

    let suggested_executables = if needs_manual {
        game_metadata::suggest_executables(folder)
    } else {
        vec![]
    };
    let final_game = db::get_game(&pool, &created.id).await.map_err(|e| e.to_string())?;

    Ok(FinalizeResult {
        game: final_game,
        needs_manual_config: needs_manual,
        folder_path: Some(vgame.folder_path),
        suggested_executables,
    })
}

/// Downloads the pulled game's cover/hero art (if the vault node has any)
/// into XandStation's own image cache and backfills developer/publisher/
/// release-year fields the vault catalog carried but `CreateGameRequest`
/// has no room for. Best-effort throughout — a missing or unreachable
/// image should never fail the pull itself, it just leaves the game to be
/// enriched manually later exactly like any other under-metadata'd game.
async fn backfill_pulled_metadata(
    pool: &sqlx::SqlitePool,
    image_cache: &ImageCache,
    client: &VaultClient,
    game_id: &str,
    vgame: &VaultGame,
) {
    let resolve = |path: &str| -> String {
        if path.starts_with('/') {
            format!("{}{}", client.base_url(), path)
        } else {
            path.to_string()
        }
    };

    let cover_image_path = match vgame.cover_image_path.as_deref() {
        Some(p) if !p.is_empty() => image_cache
            .download(&resolve(p), game_id, "cover")
            .await
            .ok()
            .map(|path| path.to_string_lossy().into_owned()),
        _ => None,
    };
    let hero_image_path = match vgame.hero_image_path.as_deref() {
        Some(p) if !p.is_empty() => image_cache
            .download(&resolve(p), game_id, "hero")
            .await
            .ok()
            .map(|path| path.to_string_lossy().into_owned()),
        _ => None,
    };

    if cover_image_path.is_none()
        && hero_image_path.is_none()
        && vgame.developers.is_empty()
        && vgame.publishers.is_empty()
        && vgame.release_year.is_none()
    {
        return;
    }

    let update = UpdateGameRequest {
        cover_image_path,
        hero_image_path,
        developers: (!vgame.developers.is_empty()).then(|| vgame.developers.clone()),
        publishers: (!vgame.publishers.is_empty()).then(|| vgame.publishers.clone()),
        release_year: vgame.release_year.map(|y| y as i64),
        ..Default::default()
    };
    if let Err(e) = db::update_game(pool, game_id, update).await {
        eprintln!("[vault] failed to backfill metadata for pulled game '{}': {e:#}", vgame.title);
    }
}

/// Best-effort scan of a folder for likely launch executables — used to
/// suggest candidates when a game needs manual launch configuration.
#[tauri::command]
pub async fn vault_suggest_executables(folder_path: String) -> Result<Vec<String>, String> {
    Ok(game_metadata::suggest_executables(std::path::Path::new(&folder_path)))
}

/// Poll the vault node for the latest transfer of a game, and reconcile the
/// XandStation game's storage_status when the transfer reaches a terminal state.
#[tauri::command]
pub async fn vault_get_transfer_status(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
    game_id: String,
) -> Result<Option<VaultTransfer>, String> {
    let pool = active.profile_pool().await;
    let game = db::get_game(&pool, &game_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "game not found".to_string())?;
    let vault_game_id = match &game.vault_game_id {
        Some(v) => v.clone(),
        None => return Ok(None),
    };

    let client = client(&app, &active).await?;
    let transfer = client
        .latest_transfer(&vault_game_id)
        .await
        .map_err(|e| e.to_string())?;

    if let Some(t) = &transfer {
        // Reconcile terminal states into the XandStation catalog.
        match t.status.as_str() {
            "completed" => {
                let new_status = if t.direction == "outbound" {
                    "archived"
                } else {
                    "local"
                };
                let peer = if new_status == "archived" {
                    game.vault_peer_id.as_deref()
                } else {
                    None
                };
                let _ = db::set_game_vault_status(
                    &pool,
                    &game_id,
                    new_status,
                    Some(&vault_game_id),
                    peer,
                )
                .await;
            }
            "failed" | "cancelled" => {
                // Revert to whatever the pre-transfer state most likely was.
                let revert = if t.direction == "outbound" {
                    "local"
                } else {
                    "archived"
                };
                let _ = db::set_game_vault_status(
                    &pool,
                    &game_id,
                    revert,
                    Some(&vault_game_id),
                    game.vault_peer_id.as_deref(),
                )
                .await;
            }
            _ => {}
        }
    }

    Ok(transfer)
}

/// Fetch a single transfer by id (used to poll marketplace pull progress).
#[tauri::command]
pub async fn vault_get_transfer(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
    transfer_id: String,
) -> Result<VaultTransfer, String> {
    let client = client(&app, &active).await?;
    client
        .get_transfer(&transfer_id)
        .await
        .map_err(|e| e.to_string())
}

/// Fetch the aggregated marketplace catalog (local vault games + every
/// reachable peer's catalog) for the Marketplace UI.
#[tauri::command]
pub async fn vault_get_catalog(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
) -> Result<Vec<CatalogEntry>, String> {
    let client = client(&app, &active).await?;
    client.catalog().await.map_err(|e| e.to_string())
}

/// Download a copy of a marketplace game from the peer that currently holds
/// it. The peer keeps its own copy — this is a duplicate, not a move.
#[tauri::command]
pub async fn vault_pull_game(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
    peer_id: String,
    game_id: String,
) -> Result<VaultTransfer, String> {
    let client = client(&app, &active).await?;
    client
        .pull(&peer_id, &game_id)
        .await
        .map_err(|e| e.to_string())
}

/// Open the vault node's web dashboard in the system browser.
#[tauri::command]
pub async fn vault_open_dashboard(
    app: AppHandle,
    active: State<'_, ActiveProfile>,
) -> Result<(), String> {
    ensure_node(&app, &active).await;
    let cfg = load_config(&active).await?;
    app.opener()
        .open_url(build_url(&cfg.host, cfg.port), None::<&str>)
        .map_err(|e| e.to_string())
}

/// Sum of all file sizes under `dir`, recursively. Blocking (walks the
/// filesystem), so callers should treat this as a background task for
/// large game folders — it's just `stat`-ing every file, not hashing, so
/// it's fast even for six-figure file counts, but still not instant on a
/// cold network share.
async fn dir_size_bytes(dir: &std::path::Path) -> std::io::Result<u64> {
    let dir = dir.to_path_buf();
    tokio::task::spawn_blocking(move || {
        Ok(walkdir::WalkDir::new(&dir)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
            .filter_map(|e| e.metadata().ok())
            .map(|m| m.len())
            .sum())
    })
    .await
    .unwrap_or_else(|e| Err(std::io::Error::other(e)))
}

/// Deletes a directory tree, working around Windows' refusal to delete
/// read-only files (a very common `ERROR_ACCESS_DENIED` / os error 5 cause
/// for folders copied from read-only media or extracted from archives) and
/// retrying a few times on transient locks (antivirus/search indexer holding
/// a handle for a moment). Reports exactly which path failed if it still
/// can't be removed, instead of a bare "Access is denied".
///
/// Blocking — call from `spawn_blocking`. Duplicated (rather than pulled
/// from `xandvault-core`) to keep XandStation decoupled from that crate,
/// matching the loosely-typed passthrough convention already used here.
fn remove_dir_all_robust(root: &std::path::Path) -> Result<(), String> {
    use std::time::Duration;
    if !root.exists() {
        return Ok(());
    }
    for entry in walkdir::WalkDir::new(root).contents_first(true) {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();

        if let Ok(meta) = std::fs::symlink_metadata(path) {
            let mut perms = meta.permissions();
            if perms.readonly() {
                perms.set_readonly(false);
                let _ = std::fs::set_permissions(path, perms);
            }
        }

        let is_dir = entry.file_type().is_dir();
        let mut last_err = None;
        for attempt in 0..4 {
            let result = if is_dir {
                std::fs::remove_dir(path)
            } else {
                std::fs::remove_file(path)
            };
            match result {
                Ok(()) => {
                    last_err = None;
                    break;
                }
                Err(e) => {
                    last_err = Some(e);
                    if attempt < 3 {
                        std::thread::sleep(Duration::from_millis(150 * (attempt + 1)));
                    }
                }
            }
        }
        if let Some(e) = last_err {
            return Err(format!("failed to delete '{}': {e}", path.display()));
        }
    }
    Ok(())
}

/// Whether two folder sizes are close enough to call them "the same game",
/// allowing for small differences (a freshly-written metadata sidecar, FS
/// allocation/rounding, etc.) without being so loose that two genuinely
/// different games of similar size could false-positive. Tolerance scales
/// with size: the larger of 10MB or 0.5% of the bigger folder.
fn sizes_close_enough(a: u64, b: u64) -> bool {
    let diff = a.abs_diff(b);
    let tolerance = (10 * 1024 * 1024).max(a.max(b) / 200);
    diff <= tolerance
}

/// Keep only alphanumeric characters, lowercased, so folder names like
/// `Pragmata_Win64` and titles like `PRAGMATA` compare sensibly.
fn normalize_for_match(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}

/// Most games bury their executable several folders below the actual game
/// root (e.g. `.../games/GameName/Binaries/Win64/Game-Win64-Shipping.exe`),
/// so `install_directory` is almost always empty and the executable's
/// immediate parent is usually the wrong folder to archive. Walk up from the
/// executable looking for:
///   1. An ancestor directory whose name matches the game's title, or
///   2. Failing that, the directory sitting directly inside a `games`/`game`
///      container folder (i.e. the library's per-game folder).
/// Falls back to `None` (caller tries the plain immediate parent next) if
/// neither pattern is found.
fn guess_game_root_from_executable(exe_path: &str, title: &str) -> Option<String> {
    let start = std::path::Path::new(exe_path).parent()?;
    let normalized_title = normalize_for_match(title);

    let mut container_child: Option<&std::path::Path> = None;
    let mut previous: Option<&std::path::Path> = None;
    for ancestor in start.ancestors() {
        let name = ancestor.file_name().map(|n| n.to_string_lossy().to_string());
        let normalized_name = name.as_deref().map(normalize_for_match).unwrap_or_default();

        if !normalized_title.is_empty() && normalized_name.len() >= 3 {
            let is_match = normalized_name == normalized_title
                || (normalized_title.len() >= 4
                    && (normalized_name.contains(&normalized_title)
                        || normalized_title.contains(&normalized_name)));
            if is_match {
                return Some(ancestor.to_string_lossy().to_string());
            }
        }

        if container_child.is_none() && matches!(normalized_name.as_str(), "games" | "game") {
            container_child = previous;
        }
        previous = Some(ancestor);
    }

    container_child.map(|p| p.to_string_lossy().to_string())
}

/// Resolve the folder to archive for a game: prefer the install directory,
/// then the ROM's parent, then a smart guess at the executable's game root,
/// then the executable's plain immediate parent — but since XandStation
/// runs on the same machine, verify each candidate is actually a directory
/// on disk before trusting it. Guards against stale/mistaken fields (e.g.
/// `install_directory` holding a file path, like the executable itself) by
/// falling back to that candidate's parent, then to the next field
/// entirely, instead of blindly forwarding a bad path to the vault node.
fn resolve_game_folder(game: &crate::domain::game::Game) -> Option<String> {
    let raw_candidates = [
        game.install_directory.as_ref().filter(|s| !s.is_empty()).cloned(),
        game.rom_path
            .as_ref()
            .filter(|s| !s.is_empty())
            .and_then(|p| std::path::Path::new(p).parent())
            .map(|p| p.to_string_lossy().to_string()),
        if game.executable_path.is_empty() {
            None
        } else {
            guess_game_root_from_executable(&game.executable_path, &game.title)
        },
        if game.executable_path.is_empty() {
            None
        } else {
            std::path::Path::new(&game.executable_path)
                .parent()
                .map(|p| p.to_string_lossy().to_string())
        },
    ];

    for candidate in raw_candidates.into_iter().flatten() {
        let path = std::path::Path::new(&candidate);
        if path.is_dir() {
            return Some(candidate);
        }
        // The stored value points at a file (e.g. install_directory was
        // mistakenly set to the executable itself) — try its parent.
        if let Some(parent) = path.parent() {
            if parent.is_dir() {
                return Some(parent.to_string_lossy().to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod resolve_game_folder_tests {
    use super::guess_game_root_from_executable;

    #[test]
    fn matches_title_directly_above_executable() {
        assert_eq!(
            guess_game_root_from_executable(r"G:\games\PRAGMATA\new_hv1.bat", "PRAGMATA"),
            Some(r"G:\games\PRAGMATA".to_string())
        );
    }

    #[test]
    fn matches_title_several_folders_above_executable() {
        assert_eq!(
            guess_game_root_from_executable(
                r"D:\SteamLibrary\steamapps\common\Hollow Knight\Binaries\Win64\HollowKnight-Win64-Shipping.exe",
                "Hollow Knight",
            ),
            Some(r"D:\SteamLibrary\steamapps\common\Hollow Knight".to_string())
        );
    }

    #[test]
    fn falls_back_to_games_container_child_when_title_does_not_match() {
        assert_eq!(
            guess_game_root_from_executable(
                r"D:\games\SomeGame\bin\game.exe",
                "Totally Different Name",
            ),
            Some(r"D:\games\SomeGame".to_string())
        );
    }

    #[test]
    fn returns_none_without_title_match_or_games_container() {
        assert_eq!(
            guess_game_root_from_executable(r"C:\Program Files\RandomApp\app.exe", "Unrelated"),
            None
        );
    }
}
