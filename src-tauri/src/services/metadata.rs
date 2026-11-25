use anyhow::{Context, Result};
use chrono::Utc;
use reqwest::Client;
use serde_json::Value;
use std::time::Duration;
use uuid::Uuid;

use crate::domain::metadata::{GameMetadata, MetadataCache, MetadataSearchResult};

/// Sensible default for outbound metadata calls. Without this, a hung server
/// or a fully offline machine would leave the UI spinner running forever.
const HTTP_TIMEOUT: Duration = Duration::from_secs(15);

fn build_http_client() -> Client {
    Client::builder()
        .timeout(HTTP_TIMEOUT)
        .connect_timeout(Duration::from_secs(5))
        .user_agent("Xandstation/0.1 (https://github.com/keyce/xandstation)")
        .build()
        .unwrap_or_else(|_| Client::new())
}

pub trait MetadataProvider: Send + Sync {
    fn name(&self) -> &str;
}

// ---------------------------------------------------------------------------
// RAWG provider (rawg.io – free tier, no auth for basic search)
// ---------------------------------------------------------------------------
pub struct RawgProvider {
    client: Client,
    api_key: Option<String>,
}

impl RawgProvider {
    pub fn new(api_key: Option<String>) -> Self {
        Self {
            client: build_http_client(),
            api_key,
        }
    }

    pub async fn search(&self, query: &str) -> Result<Vec<MetadataSearchResult>> {
        let mut url = format!(
            "https://api.rawg.io/api/games?search={}&page_size=10",
            urlencoding::encode(query)
        );
        if let Some(key) = &self.api_key {
            url.push_str(&format!("&key={}", key));
        }

        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .context("RAWG search request failed")?;

        let status = resp.status();
        let body_text = resp.text().await.context("RAWG response body read failed")?;

        if !status.is_success() {
            // Try to extract a "detail" or "error" field from the body for nicer messages
            let detail = serde_json::from_str::<Value>(&body_text)
                .ok()
                .and_then(|v| {
                    v["detail"]
                        .as_str()
                        .or_else(|| v["error"].as_str())
                        .map(String::from)
                })
                .unwrap_or_else(|| body_text.clone());
            return Err(anyhow::anyhow!(
                "RAWG.io returned HTTP {}: {}",
                status,
                detail
            ));
        }

        let body: Value =
            serde_json::from_str(&body_text).context("RAWG search response parse failed")?;

        let results = body["results"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let id = item["id"].as_i64()?.to_string();
                        let title = item["name"].as_str()?.to_string();
                        let year = item["released"]
                            .as_str()
                            .and_then(|d| d.split('-').next())
                            .and_then(|y| y.parse::<i64>().ok());
                        let cover = item["background_image"].as_str().map(String::from);
                        Some(MetadataSearchResult {
                            external_id: id,
                            title,
                            release_year: year,
                            cover_url: cover,
                            cover_url_fallbacks: Vec::new(),
                            provider: "rawg".to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(results)
    }

    pub async fn fetch_details(&self, external_id: &str) -> Result<(GameMetadata, MetadataCache, String)> {
        let mut url = format!("https://api.rawg.io/api/games/{}", external_id);
        if let Some(key) = &self.api_key {
            url.push_str(&format!("?key={}", key));
        }

        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .context("RAWG details request failed")?;

        let raw_text = resp.text().await.context("RAWG response body failed")?;
        let data: Value = serde_json::from_str(&raw_text).context("RAWG details parse failed")?;

        let title = data["name"].as_str().unwrap_or("Unknown").to_string();
        let description = data["description_raw"].as_str().map(String::from);
        let cover_url = data["background_image"].as_str().map(String::from);
        let release_year = data["released"]
            .as_str()
            .and_then(|d| d.split('-').next())
            .and_then(|y| y.parse::<i64>().ok());

        let genres = data["genres"]
            .as_array()
            .map(|arr| arr.iter().filter_map(|g| g["name"].as_str().map(String::from)).collect())
            .unwrap_or_default();

        let developers = data["developers"]
            .as_array()
            .map(|arr| arr.iter().filter_map(|d| d["name"].as_str().map(String::from)).collect())
            .unwrap_or_default();

        let publishers = data["publishers"]
            .as_array()
            .map(|arr| arr.iter().filter_map(|p| p["name"].as_str().map(String::from)).collect())
            .unwrap_or_default();

        let metadata = GameMetadata {
            title,
            description,
            description_html: None,
            cover_url,
            hero_url: None,
            cover_url_fallbacks: Vec::new(),
            hero_url_fallbacks: Vec::new(),
            screenshot_urls: Vec::new(),
            genres,
            developers,
            publishers,
            release_year,
            external_id: external_id.to_string(),
            provider: "rawg".to_string(),
        };

        let cache_id = Uuid::new_v4().to_string();
        let cache_placeholder = MetadataCache {
            id: cache_id,
            game_id: String::new(), // filled in by caller
            provider: "rawg".to_string(),
            external_id: external_id.to_string(),
            raw_json: raw_text.clone(),
            fetched_at: Utc::now(),
        };

        Ok((metadata, cache_placeholder, raw_text))
    }
}

impl MetadataProvider for RawgProvider {
    fn name(&self) -> &str {
        "rawg"
    }
}

// ---------------------------------------------------------------------------
// IGDB provider (Twitch OAuth client credentials)
// ---------------------------------------------------------------------------
pub struct IgdbProvider {
    client: Client,
    client_id: String,
    access_token: String,
}

impl IgdbProvider {
    pub async fn new(client_id: String, client_secret: String) -> Result<Self> {
        let client = build_http_client();
        let token_url = format!(
            "https://id.twitch.tv/oauth2/token?client_id={}&client_secret={}&grant_type=client_credentials",
            client_id, client_secret
        );
        let resp = client
            .post(&token_url)
            .send()
            .await
            .context("IGDB/Twitch token request failed")?;

        let status = resp.status();
        let body = resp.text().await.context("IGDB token body read failed")?;
        if !status.is_success() {
            return Err(anyhow::anyhow!(
                "IGDB/Twitch returned HTTP {}: {}",
                status,
                body
            ));
        }
        let json: Value =
            serde_json::from_str(&body).context("IGDB token parse failed")?;
        let access_token = json["access_token"]
            .as_str()
            .context("No access_token in IGDB response")?
            .to_string();

        Ok(Self {
            client,
            client_id,
            access_token,
        })
    }

    async fn post_query(&self, endpoint: &str, body: String) -> Result<Value> {
        let resp = self
            .client
            .post(format!("https://api.igdb.com/v4/{endpoint}"))
            .header("Client-ID", &self.client_id)
            .header("Authorization", format!("Bearer {}", self.access_token))
            .body(body)
            .send()
            .await
            .context("IGDB request failed")?;

        let status = resp.status();
        let text = resp.text().await.context("IGDB body read failed")?;
        if !status.is_success() {
            return Err(anyhow::anyhow!("IGDB returned HTTP {}: {}", status, text));
        }
        serde_json::from_str(&text).context("IGDB JSON parse failed")
    }

    pub async fn search(&self, query: &str) -> Result<Vec<MetadataSearchResult>> {
        let body = format!(
            r#"search "{}"; fields name,cover.url,first_release_date; limit 10;"#,
            query.replace('"', "\\\"")
        );
        let resp = self.post_query("games", body).await?;

        let results = resp
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let id = item["id"].as_i64()?.to_string();
                        let title = item["name"].as_str()?.to_string();
                        let year = item["first_release_date"]
                            .as_i64()
                            .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
                            .map(|dt| dt.format("%Y").to_string())
                            .and_then(|y| y.parse::<i64>().ok());
                        let cover = item["cover"]["url"]
                            .as_str()
                            .map(igdb_full_url)
                            .map(|u| u.replace("t_thumb", "t_cover_big"));
                        Some(MetadataSearchResult {
                            external_id: id,
                            title,
                            release_year: year,
                            cover_url: cover,
                            cover_url_fallbacks: Vec::new(),
                            provider: "igdb".to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(results)
    }

    pub async fn fetch_details(
        &self,
        external_id: &str,
    ) -> Result<(GameMetadata, MetadataCache, String)> {
        let body = format!(
            "fields name,summary,storyline,cover.url,artworks.url,screenshots.url,genres.name,first_release_date,involved_companies.developer,involved_companies.publisher,involved_companies.company.name; where id = {};",
            external_id
        );
        let raw = self.post_query("games", body).await?;
        let arr = raw
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("IGDB response was not an array"))?;
        let item = arr
            .first()
            .ok_or_else(|| anyhow::anyhow!("IGDB returned no entry for id {}", external_id))?;

        let title = item["name"].as_str().unwrap_or("Unknown").to_string();
        let description = item["summary"]
            .as_str()
            .or_else(|| item["storyline"].as_str())
            .map(|s| s.to_string());

        let cover_url = item["cover"]["url"]
            .as_str()
            .map(igdb_full_url)
            .map(|u| u.replace("t_thumb", "t_cover_big"));

        // Collect every screenshot/artwork in priority order so the apply
        // step can use them as background candidates and persist them as a
        // gallery strip.
        let mut screenshot_urls: Vec<String> = Vec::new();
        if let Some(arr) = item["artworks"].as_array() {
            for v in arr {
                if let Some(u) = v["url"].as_str() {
                    let full = igdb_full_url(u).replace("t_thumb", "t_1080p");
                    screenshot_urls.push(full);
                }
            }
        }
        if let Some(arr) = item["screenshots"].as_array() {
            for v in arr {
                if let Some(u) = v["url"].as_str() {
                    let full = igdb_full_url(u).replace("t_thumb", "t_1080p");
                    if !screenshot_urls.contains(&full) {
                        screenshot_urls.push(full);
                    }
                }
            }
        }

        // Hero comes from the first screenshot/artwork — that's the
        // cinematic in-game frame the user wants behind the cover.
        let hero_url = screenshot_urls.first().cloned();
        let hero_url_fallbacks: Vec<String> =
            screenshot_urls.iter().skip(1).cloned().collect();

        let release_year = item["first_release_date"]
            .as_i64()
            .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
            .and_then(|dt| dt.format("%Y").to_string().parse::<i64>().ok());

        let genres = item["genres"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|g| g["name"].as_str().map(String::from))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let mut developers = Vec::new();
        let mut publishers = Vec::new();
        if let Some(arr) = item["involved_companies"].as_array() {
            for ic in arr {
                let name = ic["company"]["name"].as_str().map(String::from);
                if let Some(name) = name {
                    if ic["developer"].as_bool() == Some(true) {
                        developers.push(name.clone());
                    }
                    if ic["publisher"].as_bool() == Some(true) {
                        publishers.push(name);
                    }
                }
            }
        }

        let raw_text = serde_json::to_string(&raw).unwrap_or_default();

        let metadata = GameMetadata {
            title,
            description,
            description_html: None,
            cover_url,
            hero_url,
            cover_url_fallbacks: Vec::new(),
            hero_url_fallbacks,
            screenshot_urls,
            genres,
            developers,
            publishers,
            release_year,
            external_id: external_id.to_string(),
            provider: "igdb".to_string(),
        };

        let cache = MetadataCache {
            id: Uuid::new_v4().to_string(),
            game_id: String::new(),
            provider: "igdb".to_string(),
            external_id: external_id.to_string(),
            raw_json: raw_text.clone(),
            fetched_at: Utc::now(),
        };

        Ok((metadata, cache, raw_text))
    }
}

impl MetadataProvider for IgdbProvider {
    fn name(&self) -> &str {
        "igdb"
    }
}

/// IGDB image URLs come back as `//images.igdb.com/...` — turn them into
/// fully-qualified https URLs.
fn igdb_full_url(u: &str) -> String {
    if u.starts_with("//") {
        format!("https:{u}")
    } else {
        u.to_string()
    }
}

// ---------------------------------------------------------------------------
// SteamGridDB provider (free API key from steamgriddb.com)
// ---------------------------------------------------------------------------
pub struct SteamGridDBProvider {
    client: Client,
    api_key: String,
}

impl SteamGridDBProvider {
    const BASE: &'static str = "https://www.steamgriddb.com/api/v2";

    pub fn new(api_key: String) -> Self {
        Self {
            client: build_http_client(),
            api_key,
        }
    }

    fn auth_header(&self) -> String {
        format!("Bearer {}", self.api_key)
    }

    pub async fn search(&self, query: &str) -> Result<Vec<MetadataSearchResult>> {
        let url = format!(
            "{}/search/autocomplete/{}",
            Self::BASE,
            urlencoding::encode(query)
        );

        let resp = self
            .client
            .get(&url)
            .header("Authorization", self.auth_header())
            .send()
            .await
            .context("SteamGridDB search request failed")?;

        let status = resp.status();
        let body_text = resp
            .text()
            .await
            .context("SteamGridDB search body read failed")?;
        if !status.is_success() {
            return Err(anyhow::anyhow!(
                "SteamGridDB returned HTTP {}: {}",
                status,
                body_text
            ));
        }

        let body: Value =
            serde_json::from_str(&body_text).context("SteamGridDB search parse failed")?;

        let results = body["data"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let id = item["id"].as_i64()?.to_string();
                        let name = item["name"].as_str()?.to_string();
                        Some(MetadataSearchResult {
                            external_id: id,
                            title: name,
                            release_year: None,
                            cover_url: None,
                            cover_url_fallbacks: Vec::new(),
                            provider: "steamgriddb".to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(results)
    }

    async fn fetch_grids(&self, game_id: &str) -> Result<Vec<SgdbAsset>> {
        let url = format!(
            "{}/grids/game/{}?dimensions=600x900&types=static&nsfw=false&humor=false&limit=10",
            Self::BASE, game_id
        );
        self.fetch_assets(&url).await
    }

    async fn fetch_heroes(&self, game_id: &str) -> Result<Vec<SgdbAsset>> {
        let url = format!(
            "{}/heroes/game/{}?types=static&nsfw=false&humor=false&limit=10",
            Self::BASE, game_id
        );
        self.fetch_assets(&url).await
    }

    async fn fetch_logos(&self, game_id: &str) -> Result<Vec<SgdbAsset>> {
        let url = format!(
            "{}/logos/game/{}?types=static&nsfw=false&humor=false&limit=6",
            Self::BASE, game_id
        );
        self.fetch_assets(&url).await
    }

    async fn fetch_icons(&self, game_id: &str) -> Result<Vec<SgdbAsset>> {
        let url = format!(
            "{}/icons/game/{}?types=static&nsfw=false&humor=false&limit=6",
            Self::BASE, game_id
        );
        self.fetch_assets(&url).await
    }

    async fn fetch_assets(&self, url: &str) -> Result<Vec<SgdbAsset>> {
        let resp = self
            .client
            .get(url)
            .header("Authorization", self.auth_header())
            .send()
            .await
            .context("SteamGridDB asset request failed")?;

        let status = resp.status();
        let body_text = resp
            .text()
            .await
            .context("SteamGridDB asset body read failed")?;
        if !status.is_success() {
            return Err(anyhow::anyhow!(
                "SteamGridDB returned HTTP {}: {}",
                status,
                body_text
            ));
        }

        let body: Value =
            serde_json::from_str(&body_text).context("SteamGridDB asset parse failed")?;

        let assets = body["data"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let url = item["url"].as_str()?.to_string();
                        let thumb = item["thumb"].as_str().map(String::from);
                        let score = item["score"].as_i64().unwrap_or(0);
                        Some(SgdbAsset { url, thumb, score })
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(assets)
    }

    pub async fn fetch_details(
        &self,
        external_id: &str,
    ) -> Result<(GameMetadata, MetadataCache, String)> {
        let game_url = format!("{}/games/id/{}", Self::BASE, external_id);
        let game_resp = self
            .client
            .get(&game_url)
            .header("Authorization", self.auth_header())
            .send()
            .await
            .context("SteamGridDB game request failed")?;

        let game_status = game_resp.status();
        let game_text = game_resp
            .text()
            .await
            .context("SteamGridDB game body read failed")?;
        if !game_status.is_success() {
            return Err(anyhow::anyhow!(
                "SteamGridDB returned HTTP {}: {}",
                game_status,
                game_text
            ));
        }

        let game_json: Value =
            serde_json::from_str(&game_text).context("SteamGridDB game parse failed")?;
        let title = game_json["data"]["name"]
            .as_str()
            .unwrap_or("Unknown")
            .to_string();

        let grids = self.fetch_grids(external_id).await.unwrap_or_default();
        let heroes = self.fetch_heroes(external_id).await.unwrap_or_default();
        let logos = self.fetch_logos(external_id).await.unwrap_or_default();

        let cover_url = grids.first().map(|a| a.url.clone());
        let cover_url_fallbacks: Vec<String> =
            grids.iter().skip(1).take(4).map(|a| a.url.clone()).collect();

        let hero_url = heroes.first().map(|a| a.url.clone());
        let hero_url_fallbacks: Vec<String> = heroes
            .iter()
            .skip(1)
            .take(4)
            .map(|a| a.url.clone())
            .collect();

        // Extra heroes + logos as screenshot-like gallery images
        let screenshot_urls: Vec<String> = heroes
            .iter()
            .skip(1)
            .take(6)
            .chain(logos.iter().take(4))
            .map(|a| a.url.clone())
            .collect();

        let metadata = GameMetadata {
            title,
            description: None,
            description_html: None,
            cover_url,
            hero_url,
            cover_url_fallbacks,
            hero_url_fallbacks,
            screenshot_urls,
            genres: Vec::new(),
            developers: Vec::new(),
            publishers: Vec::new(),
            release_year: None,
            external_id: external_id.to_string(),
            provider: "steamgriddb".to_string(),
        };

        let cache = MetadataCache {
            id: Uuid::new_v4().to_string(),
            game_id: String::new(),
            provider: "steamgriddb".to_string(),
            external_id: external_id.to_string(),
            raw_json: game_text.clone(),
            fetched_at: Utc::now(),
        };

        Ok((metadata, cache, game_text))
    }
}

struct SgdbAsset {
    url: String,
    #[allow(dead_code)]
    thumb: Option<String>,
    #[allow(dead_code)]
    score: i64,
}

impl MetadataProvider for SteamGridDBProvider {
    fn name(&self) -> &str {
        "steamgriddb"
    }
}

// ---------------------------------------------------------------------------
// Wikipedia provider (no API key, MediaWiki + REST summary)
// ---------------------------------------------------------------------------
pub struct WikipediaProvider {
    client: Client,
}

impl WikipediaProvider {
    pub fn new() -> Self {
        Self {
            client: build_http_client(),
        }
    }

    pub async fn search(&self, query: &str) -> Result<Vec<MetadataSearchResult>> {
        // Bias toward video games: append "video game" to the query for better
        // disambiguation. Users still see whatever Wikipedia returns.
        let augmented = format!("{query} video game");
        let url = format!(
            "https://en.wikipedia.org/w/rest.php/v1/search/page?q={}&limit=10",
            urlencoding::encode(&augmented)
        );

        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .context("Wikipedia search request failed")?;

        let status = resp.status();
        let body_text = resp
            .text()
            .await
            .context("Wikipedia response body read failed")?;
        if !status.is_success() {
            return Err(anyhow::anyhow!(
                "Wikipedia returned HTTP {}: {}",
                status,
                body_text
            ));
        }

        let body: Value =
            serde_json::from_str(&body_text).context("Wikipedia search parse failed")?;

        let results = body["pages"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|page| {
                        let title = page["title"].as_str()?.to_string();
                        // Use the Wikipedia "key" if available (URL-friendly),
                        // otherwise fall back to title — both work with the
                        // summary endpoint.
                        let id = page["key"]
                            .as_str()
                            .or_else(|| page["title"].as_str())?
                            .to_string();
                        let cover = page["thumbnail"]["url"]
                            .as_str()
                            .map(wikipedia_full_url);
                        Some(MetadataSearchResult {
                            external_id: id,
                            title,
                            release_year: None,
                            cover_url: cover,
                            cover_url_fallbacks: Vec::new(),
                            provider: "wikipedia".to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(results)
    }

    pub async fn fetch_details(
        &self,
        external_id: &str,
    ) -> Result<(GameMetadata, MetadataCache, String)> {
        let url = format!(
            "https://en.wikipedia.org/api/rest_v1/page/summary/{}",
            urlencoding::encode_path(external_id)
        );

        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .context("Wikipedia summary request failed")?;

        let status = resp.status();
        let body_text = resp
            .text()
            .await
            .context("Wikipedia summary body read failed")?;
        if !status.is_success() {
            return Err(anyhow::anyhow!(
                "Wikipedia returned HTTP {}: {}",
                status,
                body_text
            ));
        }

        let body: Value =
            serde_json::from_str(&body_text).context("Wikipedia summary parse failed")?;

        let title = body["title"]
            .as_str()
            .unwrap_or(external_id)
            .to_string();
        let description = body["extract"].as_str().map(|s| s.to_string());
        let cover_url = body["thumbnail"]["source"].as_str().map(String::from);
        let hero_url = body["originalimage"]["source"]
            .as_str()
            .map(String::from)
            .or_else(|| cover_url.clone());

        let infobox = self.fetch_infobox(external_id).await.unwrap_or_default();

        let metadata = GameMetadata {
            title,
            description,
            description_html: None,
            cover_url,
            hero_url,
            cover_url_fallbacks: Vec::new(),
            hero_url_fallbacks: Vec::new(),
            screenshot_urls: Vec::new(),
            genres: infobox.genres,
            developers: infobox.developers,
            publishers: infobox.publishers,
            release_year: infobox.release_year,
            external_id: external_id.to_string(),
            provider: "wikipedia".to_string(),
        };

        let cache = MetadataCache {
            id: Uuid::new_v4().to_string(),
            game_id: String::new(),
            provider: "wikipedia".to_string(),
            external_id: external_id.to_string(),
            raw_json: body_text.clone(),
            fetched_at: Utc::now(),
        };

        Ok((metadata, cache, body_text))
    }

    async fn fetch_infobox(&self, page_key: &str) -> Result<WikiInfobox> {
        let url = format!(
            "https://en.wikipedia.org/w/api.php?action=parse&page={}&prop=wikitext&format=json&redirects=1",
            urlencoding::encode(page_key)
        );

        let resp = self.client.get(&url).send().await
            .context("Wikipedia parse request failed")?;
        let text = resp.text().await.context("Wikipedia parse body read")?;
        let json: Value = serde_json::from_str(&text).context("Wikipedia parse json")?;

        let wikitext = json["parse"]["wikitext"]["*"]
            .as_str()
            .unwrap_or("");

        Ok(parse_wiki_infobox(wikitext))
    }
}

impl Default for WikipediaProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl MetadataProvider for WikipediaProvider {
    fn name(&self) -> &str {
        "wikipedia"
    }
}

/// Wikipedia image URLs sometimes come back protocol-relative.
fn wikipedia_full_url(u: &str) -> String {
    if u.starts_with("//") {
        format!("https:{u}")
    } else {
        u.to_string()
    }
}

#[derive(Default)]
struct WikiInfobox {
    developers: Vec<String>,
    publishers: Vec<String>,
    genres: Vec<String>,
    release_year: Option<i64>,
}

fn parse_wiki_infobox(wikitext: &str) -> WikiInfobox {
    let mut info = WikiInfobox::default();

    let lower = wikitext.to_lowercase();
    let start = lower.find("{{infobox video game");
    if start.is_none() {
        return info;
    }
    let start = start.unwrap();

    let mut depth = 0i32;
    let mut end = start;
    let bytes = wikitext.as_bytes();
    let mut i = start;
    while i + 1 < bytes.len() {
        if bytes[i] == b'{' && bytes[i + 1] == b'{' {
            depth += 1;
            i += 2;
        } else if bytes[i] == b'}' && bytes[i + 1] == b'}' {
            depth -= 1;
            if depth == 0 {
                end = i + 2;
                break;
            }
            i += 2;
        } else {
            i += 1;
        }
    }

    let block = &wikitext[start..end];

    info.developers = extract_infobox_list(block, "developer");
    info.publishers = extract_infobox_list(block, "publisher");
    info.genres = extract_infobox_list(block, "genre");
    info.release_year = extract_infobox_year(block);

    info
}

fn extract_infobox_list(block: &str, field: &str) -> Vec<String> {
    let pattern = format!("| {}", field);
    let lower = block.to_lowercase();
    let field_start = lower.find(&pattern);
    if field_start.is_none() {
        return Vec::new();
    }
    let field_start = field_start.unwrap();
    let after_eq = block[field_start..].find('=');
    if after_eq.is_none() {
        return Vec::new();
    }
    let value_start = field_start + after_eq.unwrap() + 1;
    let next_pipe = block[value_start..]
        .find("\n|")
        .unwrap_or(block.len() - value_start);
    let raw = &block[value_start..value_start + next_pipe];

    strip_wiki_markup_list(raw)
}

fn extract_infobox_year(block: &str) -> Option<i64> {
    let lower = block.to_lowercase();
    let field_start = lower.find("| release")?;
    let after_eq = block[field_start..].find('=')?;
    let value_start = field_start + after_eq + 1;
    let next_pipe = block[value_start..]
        .find("\n|")
        .unwrap_or(block.len() - value_start);
    let raw = &block[value_start..value_start + next_pipe];

    let re = regex::Regex::new(r"((?:19|20)\d{2})").ok()?;
    let cap = re.captures(raw)?;
    cap.get(1)?.as_str().parse::<i64>().ok()
}

fn strip_wiki_markup_list(raw: &str) -> Vec<String> {
    let link_re = regex::Regex::new(r"\[\[(?:[^|\]]*\|)?([^\]]+)\]\]").unwrap();
    let tag_re = regex::Regex::new(r"<[^>]+>").unwrap();
    let template_re = regex::Regex::new(r"\{\{[^}]*\}\}").unwrap();

    let cleaned = link_re.replace_all(raw, "$1");
    let cleaned = tag_re.replace_all(&cleaned, "");
    let cleaned = template_re.replace_all(&cleaned, "");

    cleaned
        .split(&[',', '\n', '*', '·'][..])
        .map(|s| s.trim().trim_matches(&['[', ']', '{', '}', '|', '*'][..]).trim().to_string())
        .filter(|s| !s.is_empty() && s.len() > 1)
        .collect()
}

// ---------------------------------------------------------------------------
// Steam Store provider (public endpoints, no API key required)
// ---------------------------------------------------------------------------
pub struct SteamProvider {
    client: Client,
}

impl SteamProvider {
    pub fn new() -> Self {
        Self {
            client: build_http_client(),
        }
    }

    pub async fn search(&self, query: &str) -> Result<Vec<MetadataSearchResult>> {
        let trimmed = query.trim();

        // Power user shortcut: if the query is a Steam store URL (or bare app
        // id), resolve straight to a single result via the appdetails endpoint
        // instead of going through fuzzy search.
        if let Some(appid) = parse_steam_appid(trimmed) {
            if let Some(direct) = self.lookup_appid(&appid).await? {
                return Ok(vec![direct]);
            }
            return Err(anyhow::anyhow!(
                "Steam has no public app entry for id {}",
                appid
            ));
        }

        let url = format!(
            "https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US",
            urlencoding::encode(trimmed)
        );

        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .context("Steam search request failed")?;

        let status = resp.status();
        let body_text = resp.text().await.context("Steam response body read failed")?;
        if !status.is_success() {
            return Err(anyhow::anyhow!("Steam returned HTTP {}: {}", status, body_text));
        }

        let body: Value =
            serde_json::from_str(&body_text).context("Steam search response parse failed")?;

        let results = body["items"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let id = item["id"].as_i64()?.to_string();
                        let title = item["name"].as_str()?.to_string();
                        // Prefer the high-res portrait box art first — the
                        // `tiny_image` Steam's search endpoint returns is a
                        // tiny ~184x69 capsule thumbnail, and using it as the
                        // primary (as we used to) meant every cover/tile/
                        // background sourced from search results stayed
                        // blurry forever, since it practically never 404s so
                        // the fallback chain never got a chance to kick in.
                        // Quality-first order, with `tiny_image` demoted to
                        // last-resort fallback (it's virtually always
                        // present, so the UI still never ends up blank).
                        let primary = Some(steam_library_cover_url(&id));
                        let mut fallbacks = vec![
                            steam_library_capsule_url(&id),
                            steam_header_image_url(&id),
                        ];
                        if let Some(tiny) = item["tiny_image"].as_str() {
                            fallbacks.push(tiny.to_string());
                        }
                        Some(MetadataSearchResult {
                            external_id: id,
                            title,
                            release_year: None,
                            cover_url: primary,
                            cover_url_fallbacks: fallbacks,
                            provider: "steam".to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(results)
    }

    /// Resolve a known Steam app id directly via the appdetails endpoint.
    /// Returns `None` if Steam doesn't expose the app (e.g. unlisted/region-locked).
    async fn lookup_appid(&self, appid: &str) -> Result<Option<MetadataSearchResult>> {
        let url = format!(
            "https://store.steampowered.com/api/appdetails?appids={}&l=english&filters=basic",
            appid
        );

        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .context("Steam appdetails request failed")?;

        let status = resp.status();
        let body_text = resp
            .text()
            .await
            .context("Steam appdetails body read failed")?;
        if !status.is_success() {
            return Err(anyhow::anyhow!(
                "Steam returned HTTP {}: {}",
                status,
                body_text
            ));
        }

        let envelope: Value = serde_json::from_str(&body_text)
            .context("Steam appdetails parse failed")?;
        let entry = match envelope.get(appid) {
            Some(e) => e,
            None => return Ok(None),
        };
        if entry.get("success").and_then(|v| v.as_bool()) != Some(true) {
            return Ok(None);
        }

        let data = &entry["data"];
        let title = data["name"].as_str().unwrap_or("Unknown").to_string();
        // Prefer the portrait library cover (600×900 box art); fall back
        // through the capsule and finally the wide header banner — Mara
        // is a real-world example of an indie title that hasn't uploaded
        // a 600×900, so without these fallbacks the URL-paste flow
        // shows an empty letter placeholder.
        let cover = Some(steam_library_cover_url(appid));
        let mut fallbacks = vec![steam_library_capsule_url(appid)];
        if let Some(h) = data["header_image"].as_str() {
            fallbacks.push(h.to_string());
        } else {
            fallbacks.push(steam_header_image_url(appid));
        }
        let release_year = data["release_date"]["date"]
            .as_str()
            .and_then(parse_release_year);

        Ok(Some(MetadataSearchResult {
            external_id: appid.to_string(),
            title,
            release_year,
            cover_url: cover,
            cover_url_fallbacks: fallbacks,
            provider: "steam".to_string(),
        }))
    }

    pub async fn fetch_details(
        &self,
        external_id: &str,
    ) -> Result<(GameMetadata, MetadataCache, String)> {
        let url = format!(
            "https://store.steampowered.com/api/appdetails?appids={}&l=english",
            external_id
        );

        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .context("Steam details request failed")?;

        let status = resp.status();
        let raw_text = resp.text().await.context("Steam details body read failed")?;
        if !status.is_success() {
            return Err(anyhow::anyhow!(
                "Steam returned HTTP {}: {}",
                status,
                raw_text
            ));
        }

        let envelope: Value =
            serde_json::from_str(&raw_text).context("Steam details parse failed")?;

        // Response is { "<appid>": { success: bool, data: {...} } }
        let entry = envelope.get(external_id).ok_or_else(|| {
            anyhow::anyhow!("Steam returned no entry for app id {}", external_id)
        })?;

        if entry.get("success").and_then(|v| v.as_bool()) != Some(true) {
            return Err(anyhow::anyhow!(
                "Steam returned an unsuccessful response for app id {}",
                external_id
            ));
        }

        let data = &entry["data"];
        let title = data["name"].as_str().unwrap_or("Unknown").to_string();

        // Prefer about_the_game (richer text); fall back to short_description.
        // We also strip basic HTML tags for nicer display.
        // Short summary used in list/sidebar previews. Plain text only.
        let description = data["short_description"]
            .as_str()
            .or_else(|| data["about_the_game"].as_str())
            .map(strip_html);

        // Rich HTML for the details page. Steam's `about_the_game` already
        // contains formatting plus inline images/GIFs that make the
        // description page visually feel like the Steam store. We sanitize
        // it server-side so we can render it via dangerouslySetInnerHTML.
        // Image URLs are still remote at this point; the apply step
        // (commands::metadata) downloads and rewrites them so the page
        // works fully offline.
        let description_html = data["about_the_game"]
            .as_str()
            .or_else(|| data["detailed_description"].as_str())
            .map(crate::services::html_sanitize::sanitize)
            .filter(|s| !s.trim().is_empty());

        // ---------- Image candidates ----------
        // Steam exposes a few different image surfaces:
        //   * library_600x900.jpg  — portrait box-art, only uploaded by devs
        //                            who opted into the Steam library refresh
        //   * library_capsule.jpg  — capsule box-art (also opt-in but more
        //                            common than 600x900)
        //   * header_image         — the wide 460×215 banner that EVERY store
        //                            listing has (always-present floor)
        //   * library_hero.jpg     — wide cinematic background, opt-in
        //   * screenshots[].path_full — actual in-game screenshots, ALWAYS
        //                            present for store-listed games — these
        //                            are the "in-game pictures" the user
        //                            wants behind their library
        //   * background_raw / background / page_bg_generated_v6b — Steam's
        //                            store-page background fallbacks
        //
        // We always try the prettiest option first and let the apply step
        // walk a fallback chain so the tile/background never ends up empty.
        let header_image = data["header_image"].as_str().map(String::from);
        let background_raw = data["background_raw"].as_str().map(String::from);
        let background = data["background"].as_str().map(String::from);

        // Pull every screenshot Steam returns. `path_full` is the
        // 1920×1080-ish original; that's what we want both for backgrounds
        // and for the gallery strip.
        let mut screenshot_urls: Vec<String> = Vec::new();
        if let Some(arr) = data["screenshots"].as_array() {
            for s in arr {
                if let Some(u) = s["path_full"].as_str() {
                    screenshot_urls.push(u.to_string());
                } else if let Some(u) = s["path_thumbnail"].as_str() {
                    screenshot_urls.push(u.to_string());
                }
            }
        }

        // --- Cover (portrait thumbnail) ---
        // Primary: dedicated 600×900 box art.
        // Fallbacks (in order): library capsule → header banner. The header
        // is wider than ideal but is guaranteed to exist for every listing,
        // so the tile is never blank.
        let cover_url = Some(steam_library_cover_url(external_id));
        let mut cover_url_fallbacks: Vec<String> =
            vec![steam_library_capsule_url(external_id)];
        if let Some(h) = header_image.clone() {
            cover_url_fallbacks.push(h);
        }

        // --- Hero (wide background) ---
        // The user explicitly asked for in-game pictures behind their
        // library, so screenshots come BEFORE the curated library_hero.
        // library_hero.jpg is still tried (sometimes it's the best looking
        // option — it's the cinematic key art the dev curated), then we
        // fall back to Steam's store-page backgrounds.
        let mut hero_candidates: Vec<String> = Vec::new();
        if let Some(first) = screenshot_urls.first() {
            hero_candidates.push(first.clone());
        }
        hero_candidates.push(steam_library_hero_url(external_id));
        if let Some(b) = background_raw {
            hero_candidates.push(b);
        }
        if let Some(b) = background {
            hero_candidates.push(b);
        }
        // Older generated background URL — last resort.
        hero_candidates.push(format!(
            "https://steamcdn-a.akamaihd.net/steam/apps/{}/page_bg_generated_v6b.jpg",
            external_id
        ));
        let hero_url = hero_candidates.first().cloned();
        let hero_url_fallbacks: Vec<String> =
            hero_candidates.into_iter().skip(1).collect();

        let release_year = data["release_date"]["date"]
            .as_str()
            .and_then(parse_release_year);

        let genres = data["genres"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|g| g["description"].as_str().map(String::from))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let developers = data["developers"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|d| d.as_str().map(String::from))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let publishers = data["publishers"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|p| p.as_str().map(String::from))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let metadata = GameMetadata {
            title,
            description,
            description_html,
            cover_url,
            hero_url,
            cover_url_fallbacks,
            hero_url_fallbacks,
            screenshot_urls,
            genres,
            developers,
            publishers,
            release_year,
            external_id: external_id.to_string(),
            provider: "steam".to_string(),
        };

        let cache = MetadataCache {
            id: Uuid::new_v4().to_string(),
            game_id: String::new(),
            provider: "steam".to_string(),
            external_id: external_id.to_string(),
            raw_json: raw_text.clone(),
            fetched_at: Utc::now(),
        };

        Ok((metadata, cache, raw_text))
    }
}

impl Default for SteamProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl MetadataProvider for SteamProvider {
    fn name(&self) -> &str {
        "steam"
    }
}

/// Recognise a Steam app id when the user pastes a store URL or a raw id.
/// Accepts shapes like:
///   * `https://store.steampowered.com/app/12345/Game_Name/`
///   * `https://store.steampowered.com/app/12345`
///   * `store.steampowered.com/app/12345/...`
///   * `steam://store/12345`
///   * `steam://run/12345`
///   * a bare numeric id like `12345`
fn parse_steam_appid(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Bare numeric id
    if trimmed.chars().all(|c| c.is_ascii_digit()) {
        return Some(trimmed.to_string());
    }

    let lower = trimmed.to_ascii_lowercase();
    if !(lower.contains("steampowered.com/app/")
        || lower.contains("steamcommunity.com/app/")
        || lower.starts_with("steam://store/")
        || lower.starts_with("steam://run/")
        || lower.starts_with("steam://launch/"))
    {
        return None;
    }

    // Pull the first all-digit segment that follows /app/ or /store/ or /run/
    // or /launch/.
    let markers = ["/app/", "/store/", "/run/", "/launch/"];
    for marker in markers {
        if let Some(idx) = lower.find(marker) {
            let rest = &trimmed[idx + marker.len()..];
            let id: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !id.is_empty() {
                return Some(id);
            }
        }
    }
    None
}

/// Build the URL for Steam's portrait library cover (600×900 box art).
/// Not every Steam app has one; callers should be ready to fall back.
fn steam_library_cover_url(appid: &str) -> String {
    format!("https://steamcdn-a.akamaihd.net/steam/apps/{appid}/library_600x900.jpg")
}

/// Steam's library capsule (467×181-ish portrait card). Slightly more
/// commonly uploaded than the 600×900 hero box art.
fn steam_library_capsule_url(appid: &str) -> String {
    format!("https://steamcdn-a.akamaihd.net/steam/apps/{appid}/library_capsule.jpg")
}

/// Steam's wide store header banner (460×215). Always exists for any
/// store-listed app — last-resort fallback for the cover slot so we never
/// render a blank tile.
fn steam_header_image_url(appid: &str) -> String {
    format!("https://steamcdn-a.akamaihd.net/steam/apps/{appid}/header.jpg")
}

/// Build the URL for Steam's library hero (wide cinematic background).
fn steam_library_hero_url(appid: &str) -> String {
    format!("https://steamcdn-a.akamaihd.net/steam/apps/{appid}/library_hero.jpg")
}

/// Best-effort year parser for Steam release_date strings like
/// "21 Aug, 2018", "Aug 21, 2018", "2018", "Coming soon", "Q4 2024", etc.
fn parse_release_year(date: &str) -> Option<i64> {
    for token in date.split(|c: char| !c.is_ascii_digit()) {
        if token.len() == 4 {
            if let Ok(y) = token.parse::<i64>() {
                if (1970..=2100).contains(&y) {
                    return Some(y);
                }
            }
        }
    }
    None
}

/// Very small HTML tag stripper; keeps text and decodes a couple of common entities.
fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut inside_tag = false;
    for c in s.chars() {
        match c {
            '<' => inside_tag = true,
            '>' => inside_tag = false,
            _ if !inside_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .trim()
        .to_string()
}

// ---------------------------------------------------------------------------
// urlencoding helper (no extra dep needed)
// ---------------------------------------------------------------------------
mod urlencoding {
    /// Encode a query string fragment. Spaces become `+`.
    pub fn encode(s: &str) -> String {
        let mut encoded = String::new();
        for c in s.chars() {
            match c {
                'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => encoded.push(c),
                ' ' => encoded.push('+'),
                c => {
                    for byte in c.to_string().as_bytes() {
                        encoded.push_str(&format!("%{:02X}", byte));
                    }
                }
            }
        }
        encoded
    }

    /// Encode a path segment. Spaces become `%20`, slashes are preserved.
    pub fn encode_path(s: &str) -> String {
        let mut encoded = String::new();
        for c in s.chars() {
            match c {
                'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' | '/' => {
                    encoded.push(c)
                }
                c => {
                    for byte in c.to_string().as_bytes() {
                        encoded.push_str(&format!("%{:02X}", byte));
                    }
                }
            }
        }
        encoded
    }
}

#[cfg(test)]
mod tests {
    use super::parse_steam_appid;

    #[test]
    fn extracts_appid_from_full_store_url() {
        assert_eq!(
            parse_steam_appid("https://store.steampowered.com/app/440/Team_Fortress_2/"),
            Some("440".into())
        );
    }

    #[test]
    fn extracts_appid_from_short_url() {
        assert_eq!(
            parse_steam_appid("https://store.steampowered.com/app/620"),
            Some("620".into())
        );
    }

    #[test]
    fn extracts_appid_from_protocol_relative_url() {
        assert_eq!(
            parse_steam_appid("store.steampowered.com/app/72850/The_Elder_Scrolls_V_Skyrim/"),
            Some("72850".into())
        );
    }

    #[test]
    fn extracts_appid_from_steam_protocol() {
        assert_eq!(
            parse_steam_appid("steam://store/12345"),
            Some("12345".into())
        );
        assert_eq!(parse_steam_appid("steam://run/678"), Some("678".into()));
    }

    #[test]
    fn extracts_bare_numeric_id() {
        assert_eq!(parse_steam_appid("12345"), Some("12345".into()));
        assert_eq!(parse_steam_appid("  440 "), Some("440".into()));
    }

    #[test]
    fn returns_none_for_plain_text_search() {
        assert_eq!(parse_steam_appid("Mara"), None);
        assert_eq!(parse_steam_appid("Grand Theft Auto"), None);
        assert_eq!(parse_steam_appid(""), None);
    }

    #[test]
    fn returns_none_when_url_lacks_id() {
        assert_eq!(
            parse_steam_appid("https://store.steampowered.com/search/?term=mara"),
            None
        );
    }
}
