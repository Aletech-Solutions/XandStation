//! Offline display cache for marketplace catalog entries.
//!
//! Games shown in the fullscreen marketplace live on a paired vault peer, not
//! in the local library, so they have no `Game` row and never get enriched by
//! the normal `apply_metadata` flow. To still show a rich description and
//! gameplay screenshots — and to keep showing them once the machine is offline
//! or the peer is unreachable — we persist a small, display-only cache keyed by
//! the vault game's stable shared UUID: text fields in SQLite, images
//! downloaded into the shared `ImageCache` exactly like owned games.

use tauri::State;

use crate::commands::metadata::{
    chain_with_fallbacks, download_first_available, download_screenshots,
};
use crate::domain::metadata::{GameMetadata, MarketplacePreviewCache};
use crate::services::active_profile::ActiveProfile;
use crate::services::db;
use crate::services::image_cache::ImageCache;

fn anyhow_chain(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Read the cached preview for a marketplace entry. Pure DB read — no network,
/// so it resolves instantly and works fully offline once populated.
#[tauri::command]
pub async fn marketplace_preview_get(
    active: State<'_, ActiveProfile>,
    cache_id: String,
) -> Result<Option<MarketplacePreviewCache>, String> {
    let pool = active.profile_pool().await;
    db::get_marketplace_preview_cache(&pool, &cache_id)
        .await
        .map_err(anyhow_chain)
}

/// Persist the enriched metadata the frontend already resolved (via
/// `preview_metadata_details`) for a marketplace entry: download cover, hero
/// and gameplay screenshots into the local `ImageCache` and store the text
/// fields + resulting local paths. Best-effort per asset — a failed image
/// download is simply skipped and never fails the whole call, so a partially
/// reachable provider still yields a usable, offline-capable cache.
#[tauri::command]
pub async fn marketplace_preview_store(
    active: State<'_, ActiveProfile>,
    image_cache: State<'_, ImageCache>,
    cache_id: String,
    metadata: GameMetadata,
) -> Result<MarketplacePreviewCache, String> {
    let pool = active.profile_pool().await;

    let cover_chain =
        chain_with_fallbacks(metadata.cover_url.as_deref(), &metadata.cover_url_fallbacks);
    let cover_path = download_first_available(&image_cache, &cover_chain, &cache_id, "cover").await;

    let hero_chain =
        chain_with_fallbacks(metadata.hero_url.as_deref(), &metadata.hero_url_fallbacks);
    let hero_path = download_first_available(&image_cache, &hero_chain, &cache_id, "hero").await;

    let screenshot_paths =
        download_screenshots(&image_cache, &metadata.screenshot_urls, &cache_id).await;

    let cache = MarketplacePreviewCache {
        id: cache_id,
        description: metadata.description.clone(),
        genres: metadata.genres.clone(),
        developers: metadata.developers.clone(),
        publishers: metadata.publishers.clone(),
        release_year: metadata.release_year,
        cover_path,
        hero_path,
        screenshot_paths,
        cached_at: chrono::Utc::now(),
    };

    db::upsert_marketplace_preview_cache(&pool, &cache)
        .await
        .map_err(anyhow_chain)?;

    Ok(cache)
}
