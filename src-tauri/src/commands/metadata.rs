use std::path::Path;

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tauri::State;

use crate::commands::settings::{resolve_igdb_credentials, resolve_rawg_api_key, resolve_sgdb_api_key};
use crate::domain::game::{Game, UpdateGameRequest};
use crate::domain::metadata::{GameMetadata, MetadataCache, MetadataSearchResult};
use crate::services::active_profile::ActiveProfile;
use crate::services::db;
use crate::services::image_cache::ImageCache;
use crate::services::metadata::{IgdbProvider, RawgProvider, SteamGridDBProvider, SteamProvider, WikipediaProvider};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchMetadataRequest {
    pub query: String,
    pub provider: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyMetadataRequest {
    pub game_id: String,
    pub provider: String,
    pub external_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewMetadataRequest {
    pub provider: String,
    pub external_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoFetchRequest {
    pub game_id: String,
    pub force: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoFetchResult {
    pub game_id: String,
    pub status: String,
    pub provider: Option<String>,
    pub matched_title: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderInfo {
    pub id: String,
    pub label: String,
    pub requires_api_key: bool,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetCustomImageRequest {
    pub game_id: String,
    pub source_path: String,
    /// "cover" or "hero" — which artwork slot to overwrite.
    pub kind: String,
}

const RAWG_NO_KEY: &str =
    "RAWG.io requires a free API key. Open Settings and paste your key from https://rawg.io/apidocs.";
const IGDB_NO_KEY: &str =
    "IGDB requires a free Twitch Client ID and Secret. Register an app at https://dev.twitch.tv/console/apps and paste both values in Settings.";
const SGDB_NO_KEY: &str =
    "SteamGridDB requires a free API key. Log in with Steam at https://www.steamgriddb.com/profile/preferences/api and paste your key in Settings.";

#[tauri::command]
pub fn list_metadata_providers() -> Vec<ProviderInfo> {
    vec![
        ProviderInfo {
            id: "steam".to_string(),
            label: "Steam Store".to_string(),
            requires_api_key: false,
            description: "Public Steam Store API. No key required.".to_string(),
        },
        ProviderInfo {
            id: "wikipedia".to_string(),
            label: "Wikipedia".to_string(),
            requires_api_key: false,
            description: "MediaWiki search + page summary. No key required.".to_string(),
        },
        ProviderInfo {
            id: "rawg".to_string(),
            label: "RAWG.io".to_string(),
            requires_api_key: true,
            description: "Large multi-platform database. Requires a free API key.".to_string(),
        },
        ProviderInfo {
            id: "steamgriddb".to_string(),
            label: "SteamGridDB".to_string(),
            requires_api_key: true,
            description:
                "Community-curated game art (covers, heroes, logos). Great for retro games. Free API key via Steam login."
                    .to_string(),
        },
        ProviderInfo {
            id: "igdb".to_string(),
            label: "IGDB".to_string(),
            requires_api_key: true,
            description:
                "Comprehensive game database. Requires free Twitch Client ID + Secret."
                    .to_string(),
        },
    ]
}

#[tauri::command]
pub async fn search_metadata(
    active: State<'_, ActiveProfile>,
    request: SearchMetadataRequest,
) -> Result<Vec<MetadataSearchResult>, String> {
    let master = active.master();
    match request.provider.as_str() {
        "steam" => SteamProvider::new()
            .search(&request.query)
            .await
            .map_err(anyhow_chain),
        "wikipedia" => WikipediaProvider::new()
            .search(&request.query)
            .await
            .map_err(anyhow_chain),
        "rawg" => {
            let api_key = resolve_rawg_api_key(master).await;
            if api_key.is_none() {
                return Err(RAWG_NO_KEY.to_string());
            }
            RawgProvider::new(api_key)
                .search(&request.query)
                .await
                .map_err(anyhow_chain)
        }
        "steamgriddb" => {
            let api_key = resolve_sgdb_api_key(master).await;
            let api_key = api_key.ok_or_else(|| SGDB_NO_KEY.to_string())?;
            SteamGridDBProvider::new(api_key)
                .search(&request.query)
                .await
                .map_err(anyhow_chain)
        }
        "igdb" => {
            let creds = resolve_igdb_credentials(master).await;
            let (client_id, client_secret) = creds.ok_or_else(|| IGDB_NO_KEY.to_string())?;
            IgdbProvider::new(client_id, client_secret)
                .await
                .map_err(anyhow_chain)?
                .search(&request.query)
                .await
                .map_err(anyhow_chain)
        }
        other => Err(format!("Unknown metadata provider: {other}")),
    }
}

#[tauri::command]
pub async fn apply_metadata(
    active: State<'_, ActiveProfile>,
    image_cache: State<'_, ImageCache>,
    request: ApplyMetadataRequest,
) -> Result<GameMetadata, String> {
    let master = active.master();
    let profile_pool = active.profile_pool().await;

    let (metadata, mut cache, _) = match request.provider.as_str() {
        "steam" => SteamProvider::new()
            .fetch_details(&request.external_id)
            .await
            .map_err(anyhow_chain)?,
        "wikipedia" => WikipediaProvider::new()
            .fetch_details(&request.external_id)
            .await
            .map_err(anyhow_chain)?,
        "rawg" => {
            let api_key = resolve_rawg_api_key(master).await;
            if api_key.is_none() {
                return Err(RAWG_NO_KEY.to_string());
            }
            RawgProvider::new(api_key)
                .fetch_details(&request.external_id)
                .await
                .map_err(anyhow_chain)?
        }
        "steamgriddb" => {
            let api_key = resolve_sgdb_api_key(master).await;
            let api_key = api_key.ok_or_else(|| SGDB_NO_KEY.to_string())?;
            SteamGridDBProvider::new(api_key)
                .fetch_details(&request.external_id)
                .await
                .map_err(anyhow_chain)?
        }
        "igdb" => {
            let creds = resolve_igdb_credentials(master).await;
            let (client_id, client_secret) = creds.ok_or_else(|| IGDB_NO_KEY.to_string())?;
            IgdbProvider::new(client_id, client_secret)
                .await
                .map_err(anyhow_chain)?
                .fetch_details(&request.external_id)
                .await
                .map_err(anyhow_chain)?
        }
        other => return Err(format!("Unknown metadata provider: {other}")),
    };

    cache.game_id = request.game_id.clone();

    let cover_chain =
        chain_with_fallbacks(metadata.cover_url.as_deref(), &metadata.cover_url_fallbacks);
    let cover_path =
        download_first_available(&image_cache, &cover_chain, &request.game_id, "cover").await;

    let hero_chain =
        chain_with_fallbacks(metadata.hero_url.as_deref(), &metadata.hero_url_fallbacks);
    let hero_path =
        download_first_available(&image_cache, &hero_chain, &request.game_id, "hero").await;

    let screenshots =
        download_screenshots(&image_cache, &metadata.screenshot_urls, &request.game_id).await;

    let description_html = match metadata.description_html.as_deref() {
        Some(html) => Some(localize_html_images(&image_cache, html, &request.game_id).await),
        None => None,
    };

    persist_and_apply(
        &profile_pool,
        &request.game_id,
        &metadata,
        &cache,
        cover_path,
        hero_path,
        screenshots,
        description_html,
    )
    .await?;

    Ok(metadata)
}

/// Fetch full metadata for a specific search candidate WITHOUT persisting
/// anything — no DB write, no image download to the local cache. Used to
/// preview higher-resolution artwork (in particular a real widescreen
/// hero/background image, not just the portrait search-result thumbnail)
/// for a game that isn't necessarily in the local library yet, e.g. while
/// browsing the cross-node marketplace. Mirrors the provider dispatch in
/// `apply_metadata`, minus the persistence side effects.
#[tauri::command]
pub async fn preview_metadata_details(
    active: State<'_, ActiveProfile>,
    request: PreviewMetadataRequest,
) -> Result<GameMetadata, String> {
    let master = active.master();

    let (metadata, _cache, _) = match request.provider.as_str() {
        "steam" => SteamProvider::new()
            .fetch_details(&request.external_id)
            .await
            .map_err(anyhow_chain)?,
        "wikipedia" => WikipediaProvider::new()
            .fetch_details(&request.external_id)
            .await
            .map_err(anyhow_chain)?,
        "rawg" => {
            let api_key = resolve_rawg_api_key(master).await;
            if api_key.is_none() {
                return Err(RAWG_NO_KEY.to_string());
            }
            RawgProvider::new(api_key)
                .fetch_details(&request.external_id)
                .await
                .map_err(anyhow_chain)?
        }
        "steamgriddb" => {
            let api_key = resolve_sgdb_api_key(master).await;
            let api_key = api_key.ok_or_else(|| SGDB_NO_KEY.to_string())?;
            SteamGridDBProvider::new(api_key)
                .fetch_details(&request.external_id)
                .await
                .map_err(anyhow_chain)?
        }
        "igdb" => {
            let creds = resolve_igdb_credentials(master).await;
            let (client_id, client_secret) = creds.ok_or_else(|| IGDB_NO_KEY.to_string())?;
            IgdbProvider::new(client_id, client_secret)
                .await
                .map_err(anyhow_chain)?
                .fetch_details(&request.external_id)
                .await
                .map_err(anyhow_chain)?
        }
        other => return Err(format!("Unknown metadata provider: {other}")),
    };

    Ok(metadata)
}

#[tauri::command]
pub async fn auto_fetch_metadata(
    active: State<'_, ActiveProfile>,
    image_cache: State<'_, ImageCache>,
    request: AutoFetchRequest,
) -> Result<AutoFetchResult, String> {
    let profile_pool = active.profile_pool().await;

    let game = db::get_game(&profile_pool, &request.game_id)
        .await
        .map_err(anyhow_chain)?
        .ok_or_else(|| format!("Game not found: {}", request.game_id))?;

    if !request.force && game.cover_image_path.is_some() {
        return Ok(AutoFetchResult {
            game_id: request.game_id,
            status: "skipped".to_string(),
            provider: None,
            matched_title: None,
            error: None,
        });
    }

    if request.force {
        reset_metadata(&profile_pool, &request.game_id)
            .await
            .map_err(|e| format!("Failed to reset metadata: {e}"))?;
    }

    let title = &game.title;
    let queries = build_search_queries(title, &game.platform);
    let master = active.master();
    let sgdb_key = resolve_sgdb_api_key(master).await;

    // Combined strategy: Wikipedia for text + SteamGridDB for images.
    // Falls back to Steam if either half is unavailable.
    if let Some(result) = try_combined_wiki_sgdb(
        &profile_pool,
        &image_cache,
        &request.game_id,
        title,
        &queries,
        sgdb_key.as_deref(),
    )
    .await
    {
        return Ok(result);
    }

    // Fallback: Steam provides both text and images
    if let Some(result) = try_provider_steam(&profile_pool, &image_cache, &request.game_id, title, &queries).await {
        return Ok(result);
    }

    // Last resort: individual providers
    if let Some(result) = try_provider_wikipedia(&profile_pool, &image_cache, &request.game_id, title, &queries).await {
        return Ok(result);
    }
    if let Some(ref key) = sgdb_key {
        let sgdb = SteamGridDBProvider::new(key.clone());
        if let Some(result) = try_provider_sgdb(&sgdb, &profile_pool, &image_cache, &request.game_id, title, &queries).await {
            return Ok(result);
        }
    }

    Ok(AutoFetchResult {
        game_id: request.game_id,
        status: "failed".to_string(),
        provider: None,
        matched_title: None,
        error: Some(format!("No metadata found for '{}'", title)),
    })
}

/// Let the user pick a local image file and use it directly as a game's
/// cover or hero art, bypassing online enrichment entirely. The file is
/// copied into the image cache (so it survives the source file being moved
/// or deleted) under a name that won't collide with provider-downloaded
/// art, then written straight onto the game record.
#[tauri::command]
pub async fn set_custom_game_image(
    active: State<'_, ActiveProfile>,
    image_cache: State<'_, ImageCache>,
    request: SetCustomImageRequest,
) -> Result<Game, String> {
    let kind = request.kind.trim().to_ascii_lowercase();
    if kind != "cover" && kind != "hero" {
        return Err(format!("Unknown image kind: {} (expected 'cover' or 'hero')", request.kind));
    }

    let dest = persist_custom_image(&image_cache, &request.game_id, &kind, &request.source_path)
        .map_err(|e| e.to_string())?;

    let profile_pool = active.profile_pool().await;
    let mut update = UpdateGameRequest::default();
    if kind == "cover" {
        update.cover_image_path = Some(dest);
    } else {
        update.hero_image_path = Some(dest);
    }

    db::update_game(&profile_pool, &request.game_id, update)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Game not found: {}", request.game_id))
}

fn persist_custom_image(
    image_cache: &ImageCache,
    game_id: &str,
    kind: &str,
    source_path: &str,
) -> anyhow::Result<String> {
    let src = Path::new(source_path);
    if !src.exists() {
        anyhow::bail!("Image source file does not exist: {source_path}");
    }

    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let dir = image_cache.cache_dir();
    std::fs::create_dir_all(dir)?;

    // Clear out any previously stored custom art of this kind for the game
    // so the folder doesn't accumulate stale copies every time it's changed.
    let prefix = format!("{game_id}_{kind}_custom");
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with(&prefix))
                .unwrap_or(false)
            {
                let _ = std::fs::remove_file(&p);
            }
        }
    }

    let dest = dir.join(format!("{prefix}_{stamp}.{ext}"));
    std::fs::copy(src, &dest)?;
    Ok(dest.to_string_lossy().to_string())
}

async fn reset_metadata(pool: &SqlitePool, game_id: &str) -> Result<(), String> {
    let update = UpdateGameRequest {
        title: None,
        description: Some(String::new()),
        description_html: Some(String::new()),
        cover_image_path: Some(String::new()),
        hero_image_path: Some(String::new()),
        icon_path: None,
        install_directory: None,
        executable_path: None,
        launch_arguments: None,
        working_directory: None,
        platform: None,
        genres: Some(Vec::new()),
        developers: Some(Vec::new()),
        publishers: Some(Vec::new()),
        release_year: None,
        is_favorite: None,
        sort_title: None,
        notes: None,
        screenshots: Some(Vec::new()),
        emulator_profile_id: None,
        rom_path: None,
        controller_translation: None,
        controller_friendly: None,
    };
    db::update_game(pool, game_id, update)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

async fn try_combined_wiki_sgdb(
    pool: &SqlitePool,
    image_cache: &ImageCache,
    game_id: &str,
    title: &str,
    queries: &[String],
    sgdb_key: Option<&str>,
) -> Option<AutoFetchResult> {
    let wiki = WikipediaProvider::new();

    // Step 1: Find the game on Wikipedia for textual metadata
    let mut wiki_metadata: Option<GameMetadata> = None;
    let mut wiki_cache: Option<MetadataCache> = None;
    for query in queries {
        if let Ok(results) = wiki.search(query).await {
            if let Some(best) = pick_best_match(&results, title) {
                if let Ok((meta, mut cache, _)) = wiki.fetch_details(&best.external_id).await {
                    cache.game_id = game_id.to_string();
                    wiki_metadata = Some(meta);
                    wiki_cache = Some(cache);
                    break;
                }
            }
        }
    }

    // Step 2: Find the game on SteamGridDB for images
    let mut sgdb_metadata: Option<GameMetadata> = None;
    if let Some(key) = sgdb_key {
        let sgdb = SteamGridDBProvider::new(key.to_string());
        for query in queries {
            if let Ok(results) = sgdb.search(query).await {
                if let Some(best) = pick_best_match(&results, title) {
                    if let Ok((meta, _, _)) = sgdb.fetch_details(&best.external_id).await {
                        sgdb_metadata = Some(meta);
                        break;
                    }
                }
            }
        }
    }

    if wiki_metadata.is_none() && sgdb_metadata.is_none() {
        return None;
    }

    let wiki_meta = wiki_metadata.unwrap_or_default();
    let sgdb_meta = sgdb_metadata.unwrap_or_default();

    // Merge: Wikipedia text + SteamGridDB images
    let merged_title = if !wiki_meta.title.is_empty() && wiki_meta.title != "Unknown" {
        wiki_meta.title.clone()
    } else if !sgdb_meta.title.is_empty() && sgdb_meta.title != "Unknown" {
        sgdb_meta.title.clone()
    } else {
        title.to_string()
    };

    let cover_chain = if sgdb_meta.cover_url.is_some() {
        chain_with_fallbacks(sgdb_meta.cover_url.as_deref(), &sgdb_meta.cover_url_fallbacks)
    } else {
        chain_with_fallbacks(wiki_meta.cover_url.as_deref(), &wiki_meta.cover_url_fallbacks)
    };
    let cover_path = download_first_available(image_cache, &cover_chain, game_id, "cover").await;

    let hero_chain = if sgdb_meta.hero_url.is_some() {
        chain_with_fallbacks(sgdb_meta.hero_url.as_deref(), &sgdb_meta.hero_url_fallbacks)
    } else {
        chain_with_fallbacks(wiki_meta.hero_url.as_deref(), &wiki_meta.hero_url_fallbacks)
    };
    let hero_path = download_first_available(image_cache, &hero_chain, game_id, "hero").await;

    let screenshots = download_screenshots(image_cache, &sgdb_meta.screenshot_urls, game_id).await;

    let merged = GameMetadata {
        title: merged_title.clone(),
        description: wiki_meta.description,
        description_html: wiki_meta.description_html,
        cover_url: None,
        hero_url: None,
        cover_url_fallbacks: Vec::new(),
        hero_url_fallbacks: Vec::new(),
        screenshot_urls: Vec::new(),
        genres: wiki_meta.genres,
        developers: wiki_meta.developers,
        publishers: wiki_meta.publishers,
        release_year: wiki_meta.release_year,
        external_id: String::new(),
        provider: "wikipedia+steamgriddb".to_string(),
    };

    if let Some(cache) = wiki_cache {
        let _ = db::upsert_metadata_cache(pool, &cache).await;
    }

    let update = UpdateGameRequest {
        title: Some(merged.title.clone()),
        description: merged.description.clone(),
        description_html: merged.description_html.clone(),
        cover_image_path: cover_path,
        hero_image_path: hero_path,
        icon_path: None,
        install_directory: None,
        executable_path: None,
        launch_arguments: None,
        working_directory: None,
        platform: None,
        genres: Some(merged.genres),
        developers: Some(merged.developers),
        publishers: Some(merged.publishers),
        release_year: merged.release_year,
        is_favorite: None,
        sort_title: None,
        notes: None,
        screenshots: if screenshots.is_empty() { None } else { Some(screenshots) },
        emulator_profile_id: None,
        rom_path: None,
        controller_translation: None,
        controller_friendly: None,
    };

    match db::update_game(pool, game_id, update).await {
        Ok(_) => Some(AutoFetchResult {
            game_id: game_id.to_string(),
            status: "applied".to_string(),
            provider: Some("wikipedia+steamgriddb".to_string()),
            matched_title: Some(merged_title),
            error: None,
        }),
        Err(e) => {
            eprintln!("[auto_fetch] combined wiki+sgdb apply failed for '{}': {}", title, e);
            None
        }
    }
}

async fn try_provider_steam(
    pool: &SqlitePool,
    image_cache: &ImageCache,
    game_id: &str,
    title: &str,
    queries: &[String],
) -> Option<AutoFetchResult> {
    for query in queries {
        if let Ok(results) = SteamProvider::new().search(query).await {
            if let Some(best) = pick_best_match(&results, title) {
                match try_apply(pool, image_cache, game_id, "steam", &best.external_id).await {
                    Ok(()) => {
                        return Some(AutoFetchResult {
                            game_id: game_id.to_string(),
                            status: "applied".to_string(),
                            provider: Some("steam".to_string()),
                            matched_title: Some(best.title.clone()),
                            error: None,
                        });
                    }
                    Err(e) => {
                        eprintln!("[auto_fetch] Steam apply failed for '{}': {}", title, e);
                    }
                }
            }
        }
    }
    None
}

async fn try_provider_wikipedia(
    pool: &SqlitePool,
    image_cache: &ImageCache,
    game_id: &str,
    title: &str,
    queries: &[String],
) -> Option<AutoFetchResult> {
    for query in queries {
        if let Ok(results) = WikipediaProvider::new().search(query).await {
            if let Some(best) = pick_best_match(&results, title) {
                match try_apply(pool, image_cache, game_id, "wikipedia", &best.external_id).await {
                    Ok(()) => {
                        return Some(AutoFetchResult {
                            game_id: game_id.to_string(),
                            status: "applied".to_string(),
                            provider: Some("wikipedia".to_string()),
                            matched_title: Some(best.title.clone()),
                            error: None,
                        });
                    }
                    Err(e) => {
                        eprintln!("[auto_fetch] Wikipedia apply failed for '{}': {}", title, e);
                    }
                }
            }
        }
    }
    None
}

async fn try_provider_sgdb(
    sgdb: &SteamGridDBProvider,
    pool: &SqlitePool,
    image_cache: &ImageCache,
    game_id: &str,
    title: &str,
    queries: &[String],
) -> Option<AutoFetchResult> {
    for query in queries {
        if let Ok(results) = sgdb.search(query).await {
            if let Some(best) = pick_best_match(&results, title) {
                match try_apply_sgdb(sgdb, pool, image_cache, game_id, &best.external_id).await {
                    Ok(()) => {
                        return Some(AutoFetchResult {
                            game_id: game_id.to_string(),
                            status: "applied".to_string(),
                            provider: Some("steamgriddb".to_string()),
                            matched_title: Some(best.title.clone()),
                            error: None,
                        });
                    }
                    Err(e) => {
                        eprintln!(
                            "[auto_fetch] SteamGridDB apply failed for '{}': {}",
                            title, e
                        );
                    }
                }
            }
        }
    }
    None
}

pub(crate) fn chain_with_fallbacks(primary: Option<&str>, fallbacks: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(fallbacks.len() + 1);
    if let Some(p) = primary {
        let p = p.trim();
        if !p.is_empty() {
            out.push(p.to_string());
        }
    }
    for f in fallbacks {
        let f = f.trim();
        if f.is_empty() || out.iter().any(|u| u == f) {
            continue;
        }
        out.push(f.to_string());
    }
    out
}

pub(crate) async fn download_first_available(
    cache: &ImageCache,
    urls: &[String],
    game_id: &str,
    kind: &str,
) -> Option<String> {
    for url in urls {
        match cache.download(url, game_id, kind).await {
            Ok(path) => return Some(path.to_string_lossy().into_owned()),
            Err(e) => {
                eprintln!("[metadata] {kind} candidate failed ({url}): {e:#}");
            }
        }
    }
    None
}

pub(crate) async fn download_screenshots(
    cache: &ImageCache,
    urls: &[String],
    game_id: &str,
) -> Vec<String> {
    const MAX_SCREENSHOTS: usize = 12;

    let mut out: Vec<String> = Vec::new();
    for (idx, url) in urls.iter().enumerate().take(MAX_SCREENSHOTS) {
        match cache
            .download(url, game_id, &format!("ss_{}", idx))
            .await
        {
            Ok(path) => out.push(path.to_string_lossy().into_owned()),
            Err(e) => {
                eprintln!("[metadata] screenshot {idx} failed ({url}): {e:#}");
            }
        }
    }
    out
}

async fn localize_html_images(cache: &ImageCache, html: &str, game_id: &str) -> String {
    const MAX_IMAGES: usize = 30;

    let mut out = String::with_capacity(html.len());
    let mut cursor = 0;
    let mut downloaded = 0usize;

    while let Some(pos) = find_next_src(html, cursor) {
        out.push_str(&html[cursor..pos.tag_start]);

        if downloaded >= MAX_IMAGES {
            out.push_str(&html[pos.tag_start..pos.value_end + 1]);
            cursor = pos.value_end + 1;
            continue;
        }

        let url = &html[pos.value_start..pos.value_end];
        if url.starts_with("http://") || url.starts_with("https://") {
            match cache
                .download(url, game_id, &format!("desc_{}", downloaded))
                .await
            {
                Ok(path) => {
                    let local = path.to_string_lossy();
                    out.push_str(&html[pos.tag_start..pos.value_start]);
                    out.push_str(&attr_escape(&local));
                    out.push_str(&html[pos.value_end..pos.value_end + 1]);
                    downloaded += 1;
                }
                Err(e) => {
                    eprintln!("[metadata] description image cache miss ({url}): {e:#}");
                    out.push_str(&html[pos.tag_start..pos.value_end + 1]);
                }
            }
        } else {
            out.push_str(&html[pos.tag_start..pos.value_end + 1]);
        }

        cursor = pos.value_end + 1;
    }
    out.push_str(&html[cursor..]);
    out
}

struct SrcPos {
    tag_start: usize,
    value_start: usize,
    value_end: usize,
}

fn find_next_src(html: &str, from: usize) -> Option<SrcPos> {
    let bytes = html.as_bytes();
    let mut i = from;
    while i + 5 < bytes.len() {
        if bytes[i..].starts_with(b"src=") || bytes[i..].starts_with(b"SRC=") {
            let q_idx = i + 4;
            if q_idx < bytes.len() && (bytes[q_idx] == b'"' || bytes[q_idx] == b'\'') {
                let q = bytes[q_idx];
                let start = q_idx + 1;
                if let Some(rel_end) = bytes[start..].iter().position(|&b| b == q) {
                    return Some(SrcPos {
                        tag_start: i,
                        value_start: start,
                        value_end: start + rel_end,
                    });
                }
            }
        }
        i += 1;
    }
    None
}

fn attr_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;")
}

async fn persist_and_apply(
    pool: &SqlitePool,
    game_id: &str,
    metadata: &GameMetadata,
    cache: &MetadataCache,
    cover_image_path: Option<String>,
    hero_image_path: Option<String>,
    screenshots: Vec<String>,
    description_html: Option<String>,
) -> Result<(), String> {
    db::upsert_metadata_cache(pool, cache)
        .await
        .map_err(|e| e.to_string())?;

    let screenshots_update = if screenshots.is_empty() {
        None
    } else {
        Some(screenshots)
    };

    let update = UpdateGameRequest {
        title: Some(metadata.title.clone()),
        description: metadata.description.clone(),
        description_html,
        cover_image_path,
        hero_image_path,
        icon_path: None,
        install_directory: None,
        executable_path: None,
        launch_arguments: None,
        working_directory: None,
        platform: None,
        genres: Some(metadata.genres.clone()),
        developers: Some(metadata.developers.clone()),
        publishers: Some(metadata.publishers.clone()),
        release_year: metadata.release_year,
        is_favorite: None,
        sort_title: None,
        notes: None,
        screenshots: screenshots_update,
        emulator_profile_id: None,
        rom_path: None,
        controller_translation: None,
        controller_friendly: None,
    };
    db::update_game(pool, game_id, update)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn build_search_queries(title: &str, _platform: &str) -> Vec<String> {
    let mut queries = Vec::new();

    queries.push(title.to_string());

    let cleaned = clean_title(title);
    if cleaned != title && !cleaned.is_empty() {
        queries.push(cleaned);
    }

    queries
}

fn clean_title(title: &str) -> String {
    let mut result = title.to_string();

    while let Some(start) = result.find('(') {
        if let Some(end) = result[start..].find(')') {
            result = format!("{}{}", &result[..start], &result[start + end + 1..]);
        } else {
            break;
        }
    }

    while let Some(start) = result.find('[') {
        if let Some(end) = result[start..].find(']') {
            result = format!("{}{}", &result[..start], &result[start + end + 1..]);
        } else {
            break;
        }
    }

    let result: String = result.split_whitespace().collect::<Vec<_>>().join(" ");
    let result = result
        .trim_end_matches(" -")
        .trim_end_matches(" –")
        .trim();

    result.to_string()
}

fn pick_best_match<'a>(
    results: &'a [MetadataSearchResult],
    query_title: &str,
) -> Option<&'a MetadataSearchResult> {
    if results.is_empty() {
        return None;
    }

    let query_lower = normalize_for_match(query_title);

    for r in results {
        if normalize_for_match(&r.title) == query_lower {
            return Some(r);
        }
    }

    for r in results {
        let r_lower = normalize_for_match(&r.title);
        if r_lower.contains(&query_lower) || query_lower.contains(&r_lower) {
            return Some(r);
        }
    }

    let query_words: Vec<&str> = query_lower.split_whitespace().collect();
    if let Some(first) = results.first() {
        let result_lower = normalize_for_match(&first.title);
        let matching_words = query_words
            .iter()
            .filter(|w| w.len() > 2 && result_lower.contains(**w))
            .count();
        let significant_words = query_words.iter().filter(|w| w.len() > 2).count();
        if significant_words > 0 && matching_words * 2 >= significant_words {
            return Some(first);
        }
    }

    None
}

fn normalize_for_match(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

async fn try_apply(
    pool: &SqlitePool,
    image_cache: &ImageCache,
    game_id: &str,
    provider: &str,
    external_id: &str,
) -> Result<(), String> {
    let (metadata, mut cache, _) = match provider {
        "steam" => SteamProvider::new()
            .fetch_details(external_id)
            .await
            .map_err(anyhow_chain)?,
        "wikipedia" => WikipediaProvider::new()
            .fetch_details(external_id)
            .await
            .map_err(anyhow_chain)?,
        other => return Err(format!("Unknown provider: {other}")),
    };

    cache.game_id = game_id.to_string();

    let cover_chain =
        chain_with_fallbacks(metadata.cover_url.as_deref(), &metadata.cover_url_fallbacks);
    let cover_path = download_first_available(image_cache, &cover_chain, game_id, "cover").await;

    let hero_chain =
        chain_with_fallbacks(metadata.hero_url.as_deref(), &metadata.hero_url_fallbacks);
    let hero_path = download_first_available(image_cache, &hero_chain, game_id, "hero").await;

    let screenshots = download_screenshots(image_cache, &metadata.screenshot_urls, game_id).await;

    let description_html = match metadata.description_html.as_deref() {
        Some(html) => Some(localize_html_images(image_cache, html, game_id).await),
        None => None,
    };

    persist_and_apply(
        pool,
        game_id,
        &metadata,
        &cache,
        cover_path,
        hero_path,
        screenshots,
        description_html,
    )
    .await
}

async fn try_apply_sgdb(
    sgdb: &SteamGridDBProvider,
    pool: &SqlitePool,
    image_cache: &ImageCache,
    game_id: &str,
    external_id: &str,
) -> Result<(), String> {
    let (metadata, mut cache, _) = sgdb
        .fetch_details(external_id)
        .await
        .map_err(anyhow_chain)?;

    cache.game_id = game_id.to_string();

    let cover_chain =
        chain_with_fallbacks(metadata.cover_url.as_deref(), &metadata.cover_url_fallbacks);
    let cover_path = download_first_available(image_cache, &cover_chain, game_id, "cover").await;

    let hero_chain =
        chain_with_fallbacks(metadata.hero_url.as_deref(), &metadata.hero_url_fallbacks);
    let hero_path = download_first_available(image_cache, &hero_chain, game_id, "hero").await;

    let screenshots = download_screenshots(image_cache, &metadata.screenshot_urls, game_id).await;

    persist_and_apply(
        pool,
        game_id,
        &metadata,
        &cache,
        cover_path,
        hero_path,
        screenshots,
        None,
    )
    .await
}

fn anyhow_chain(e: anyhow::Error) -> String {
    e.chain()
        .map(|cause| cause.to_string())
        .collect::<Vec<_>>()
        .join(": ")
}
