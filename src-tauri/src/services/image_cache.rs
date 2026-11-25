use anyhow::{Context, Result};
use reqwest::Client;
use std::path::PathBuf;
use std::time::Duration;
use tokio::fs;

pub struct ImageCache {
    cache_dir: PathBuf,
    client: Client,
}

impl ImageCache {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            // Bounded timeouts so an offline machine fails fast instead of
            // letting metadata-apply hang on a missing image.
            client: Client::builder()
                .timeout(Duration::from_secs(20))
                .connect_timeout(Duration::from_secs(5))
                .user_agent("Xandstation/0.1 (https://github.com/keyce/xandstation)")
                .build()
                .unwrap_or_else(|_| Client::new()),
        }
    }

    /// Download a remote image and persist it under the cache directory.
    /// Returns the absolute filesystem path of the saved file.
    pub async fn download(&self, url: &str, game_id: &str, kind: &str) -> Result<PathBuf> {
        fs::create_dir_all(&self.cache_dir)
            .await
            .context("Failed to create image cache directory")?;

        let dest = self.cache_path_for(game_id, kind, url);

        if dest.exists() {
            return Ok(dest);
        }

        let resp = self
            .client
            .get(url)
            .send()
            .await
            .with_context(|| format!("Image download request failed for {url}"))?;

        let status = resp.status();
        if !status.is_success() {
            return Err(anyhow::anyhow!(
                "Image download returned HTTP {} for {}",
                status,
                url
            ));
        }

        let bytes = resp
            .bytes()
            .await
            .with_context(|| format!("Image body read failed for {url}"))?;

        fs::write(&dest, &bytes)
            .await
            .context("Image write to disk failed")?;

        Ok(dest)
    }

    pub fn cache_path_for(&self, game_id: &str, kind: &str, url: &str) -> PathBuf {
        let ext = guess_extension(url);
        let file_name = format!("{}_{}_{}.{}", game_id, kind, hash_url(url), ext);
        self.cache_dir.join(file_name)
    }

    pub fn cache_dir(&self) -> &std::path::Path {
        &self.cache_dir
    }
}

/// Best-effort image extension guesser for arbitrary URLs.
/// Falls back to `jpg` because game covers from Steam/RAWG are typically JPEG.
fn guess_extension(url: &str) -> String {
    let stripped = url.split(|c| c == '?' || c == '#').next().unwrap_or(url);
    let candidate = stripped.rsplit('.').next().unwrap_or("");

    let lower = candidate.to_ascii_lowercase();
    let ok = matches!(
        lower.as_str(),
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp"
    );

    if ok && candidate.len() <= 5 {
        lower
    } else {
        "jpg".to_string()
    }
}

fn hash_url(url: &str) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    url.hash(&mut h);
    h.finish()
}
