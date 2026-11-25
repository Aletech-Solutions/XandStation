use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GameMetadata {
    pub title: String,
    pub description: Option<String>,
    /// Sanitized HTML description (e.g. Steam's "About This Game"). Image
    /// URLs in this field are still remote at this stage; the apply step
    /// is responsible for downloading and rewriting them to local paths so
    /// the description renders offline.
    pub description_html: Option<String>,
    pub cover_url: Option<String>,
    pub hero_url: Option<String>,
    /// Additional candidate URLs to try if `cover_url` doesn't download.
    /// Steam's `library_600x900.jpg` doesn't exist for every app (mostly
    /// older or smaller indie titles), so we want to fall back to the
    /// `library_capsule.jpg` and finally to the wide `header_image` instead
    /// of leaving the tile empty.
    #[serde(default)]
    pub cover_url_fallbacks: Vec<String>,
    /// Additional candidate URLs to try if `hero_url` doesn't download.
    /// We prefer in-game screenshots so the background feels cinematic
    /// (matching the user's "use in-game pictures as the background" ask),
    /// and fall back to Steam's generated page background.
    #[serde(default)]
    pub hero_url_fallbacks: Vec<String>,
    /// In-game screenshots / artworks. Kept separately from the cover/hero
    /// pair so the details page can render a thumbnail strip, and so we can
    /// use them as a richer background source.
    #[serde(default)]
    pub screenshot_urls: Vec<String>,
    pub genres: Vec<String>,
    pub developers: Vec<String>,
    pub publishers: Vec<String>,
    pub release_year: Option<i64>,
    pub external_id: String,
    pub provider: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetadataCache {
    pub id: String,
    pub game_id: String,
    pub provider: String,
    pub external_id: String,
    pub raw_json: String,
    pub fetched_at: DateTime<Utc>,
}

/// Display-only, offline cache of enriched metadata for a marketplace catalog
/// entry (a game that lives on a paired vault peer, not in the local library).
/// Image fields hold absolute local filesystem paths once the assets have been
/// downloaded into the `ImageCache`, so browsing keeps working with no network.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MarketplacePreviewCache {
    /// The vault game's stable shared UUID (`VaultGame.id`).
    pub id: String,
    pub description: Option<String>,
    pub genres: Vec<String>,
    pub developers: Vec<String>,
    pub publishers: Vec<String>,
    pub release_year: Option<i64>,
    pub cover_path: Option<String>,
    pub hero_path: Option<String>,
    pub screenshot_paths: Vec<String>,
    pub cached_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetadataSearchResult {
    pub external_id: String,
    pub title: String,
    pub release_year: Option<i64>,
    pub cover_url: Option<String>,
    /// Additional cover URLs the UI can fall back to if `cover_url`
    /// 404s (e.g. Steam's `library_600x900.jpg` isn't uploaded for every
    /// title — without this, the search-result thumbnail ends up blank).
    /// Defaulted on deserialize so older clients keep working.
    #[serde(default)]
    pub cover_url_fallbacks: Vec<String>,
    pub provider: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshMetadataRequest {
    pub game_id: String,
    pub provider: String,
    pub external_id: String,
}
