//! Thin HTTP client for the local XandVault node.
//!
//! XandStation talks to the hot-tier `xandvault-node` running on the same
//! machine (default `http://localhost:8787`) to archive games to cold storage
//! and restore them. The node handles all the heavy lifting (manifest hashing,
//! rclone orchestration, verify-before-delete); this client just issues the
//! high-level archive/restore/status calls.

use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Legacy combined-URL setting, kept only so existing installs migrate
/// cleanly into the split host/port fields below.
pub const SETTING_VAULT_URL: &str = "vault.node_url";
pub const SETTING_VAULT_HOST: &str = "vault.node_host";
pub const SETTING_VAULT_PORT: &str = "vault.node_port";
pub const SETTING_VAULT_TOKEN: &str = "vault.node_token";

pub const DEFAULT_VAULT_HOST: &str = "localhost";
pub const DEFAULT_VAULT_PORT: u16 = 8787;

/// Split an `http(s)://host:port` URL into its host and port parts, falling
/// back to the defaults for anything that doesn't parse. Used once to
/// migrate installs that only have the old combined-URL setting.
pub fn split_host_port(url: &str) -> (String, u16) {
    let without_scheme = url
        .trim()
        .trim_end_matches('/')
        .split("://")
        .last()
        .unwrap_or(url);
    match without_scheme.rsplit_once(':') {
        Some((host, port_str)) if !host.is_empty() => {
            let port = port_str.parse::<u16>().unwrap_or(DEFAULT_VAULT_PORT);
            (host.to_string(), port)
        }
        _ => (DEFAULT_VAULT_HOST.to_string(), DEFAULT_VAULT_PORT),
    }
}

/// Compose a base URL from separate host + port fields.
pub fn build_url(host: &str, port: u16) -> String {
    let host = if host.trim().is_empty() {
        DEFAULT_VAULT_HOST
    } else {
        host.trim()
    };
    format!("http://{host}:{port}")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultPeer {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub last_seen_at: Option<String>,
}

/// Mirrors `xandvault_core::domain::Game` — the fields the marketplace UI
/// needs to render a catalog tile. Kept as a loosely-typed passthrough so
/// XandStation doesn't need a hard dependency on the xandvault-core crate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultGame {
    pub id: String,
    pub title: String,
    pub size_bytes: i64,
    pub file_count: i64,
    #[serde(default)]
    pub cover_image_path: Option<String>,
    #[serde(default)]
    pub hero_image_path: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub developers: Vec<String>,
    #[serde(default)]
    pub publishers: Vec<String>,
    #[serde(default)]
    pub release_year: Option<i32>,
    pub location: String,
    /// Where the game's files currently sit on the node's own filesystem.
    /// Only meaningful when talking to the *local* embedded node (a peer's
    /// folder_path is a path on its machine, not ours) — used after a
    /// restore/pull to find that folder's metadata sidecar and reconcile
    /// this game's launch config.
    #[serde(default)]
    pub folder_path: String,
}

/// One row in the aggregated marketplace catalog: a game held locally by the
/// vault node (`peer_id: None`) or discovered on one of its paired peers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogEntry {
    pub peer_id: Option<String>,
    pub peer_name: Option<String>,
    pub game: VaultGame,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultTransfer {
    pub id: String,
    pub game_id: String,
    pub game_title: String,
    pub direction: String,
    pub peer_id: String,
    pub status: String,
    pub bytes_total: i64,
    pub bytes_done: i64,
    pub error_message: Option<String>,
}

pub struct VaultClient {
    http: Client,
    base_url: String,
    token: String,
}

impl VaultClient {
    pub fn new(base_url: String, token: String) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_default();
        Self {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            token,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}/api{}", self.base_url, path)
    }

    /// The node's own base URL (no `/api` suffix), for resolving
    /// node-relative asset paths such as `cover_image_path` values that
    /// point at this node's own image-serving route.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    async fn get_json(&self, path: &str) -> Result<Value> {
        let resp = self
            .http
            .get(self.url(path))
            .bearer_auth(&self.token)
            .send()
            .await
            .context("vault node unreachable")?;
        self.parse(resp).await
    }

    async fn post_json(&self, path: &str, body: Value) -> Result<Value> {
        let resp = self
            .http
            .post(self.url(path))
            .bearer_auth(&self.token)
            .json(&body)
            .send()
            .await
            .context("vault node unreachable")?;
        self.parse(resp).await
    }

    async fn parse(&self, resp: reqwest::Response) -> Result<Value> {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            let msg = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v["error"].as_str().map(String::from))
                .unwrap_or(text);
            return Err(anyhow!("vault node error ({status}): {msg}"));
        }
        if text.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&text).context("invalid JSON from vault node")
    }

    /// Check reachability and return the node's settings summary.
    pub async fn status(&self) -> Result<Value> {
        self.get_json("/settings").await
    }

    pub async fn list_peers(&self) -> Result<Vec<VaultPeer>> {
        let v = self.get_json("/peers").await?;
        Ok(serde_json::from_value(v).unwrap_or_default())
    }

    /// Import a local game folder into the vault catalog, returning its vault
    /// game id (shared across nodes).
    pub async fn import_game(
        &self,
        folder_path: &str,
        title: &str,
        cover_image_path: Option<&str>,
    ) -> Result<String> {
        let v = self
            .post_json(
                "/games/import",
                json!({
                    "folder_path": folder_path,
                    "title": title,
                    "cover_image_path": cover_image_path,
                }),
            )
            .await?;
        v["id"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| anyhow!("vault import returned no id"))
    }

    /// Upload a local image file as a game's cover or hero art. Used after
    /// `import_game` so the vault catalog entry has a self-hosted image that
    /// peers can actually display (a bare local filesystem path is useless
    /// off-machine, whereas this uploads the bytes into the node itself),
    /// instead of requiring the vault's own online "enrich" fetch.
    pub async fn upload_game_image(
        &self,
        vault_game_id: &str,
        kind: &str,
        file_path: &str,
    ) -> Result<()> {
        let bytes = tokio::fs::read(file_path)
            .await
            .with_context(|| format!("failed to read image file {file_path}"))?;
        let file_name = std::path::Path::new(file_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("image.png")
            .to_string();
        let part = reqwest::multipart::Part::bytes(bytes).file_name(file_name);
        let form = reqwest::multipart::Form::new().part("file", part);

        let resp = self
            .http
            .post(self.url(&format!("/games/{vault_game_id}/image/{kind}")))
            .bearer_auth(&self.token)
            .multipart(form)
            .send()
            .await
            .context("vault node unreachable")?;
        self.parse(resp).await?;
        Ok(())
    }

    /// Start archiving a vault game to a cold-storage peer. Returns the transfer.
    pub async fn archive(&self, vault_game_id: &str, peer_id: &str) -> Result<VaultTransfer> {
        let v = self
            .post_json(
                &format!("/games/{vault_game_id}/archive"),
                json!({ "peer_id": peer_id, "delete_after": true }),
            )
            .await?;
        serde_json::from_value(v).context("bad archive transfer response")
    }

    /// Start restoring an archived vault game back to local storage.
    pub async fn restore(&self, vault_game_id: &str) -> Result<VaultTransfer> {
        let v = self
            .post_json(&format!("/games/{vault_game_id}/restore"), json!({}))
            .await?;
        serde_json::from_value(v).context("bad restore transfer response")
    }

    /// Get the latest transfer for a given vault game (for progress display).
    pub async fn latest_transfer(&self, vault_game_id: &str) -> Result<Option<VaultTransfer>> {
        let v = self.get_json("/transfers").await?;
        let transfers: Vec<VaultTransfer> = serde_json::from_value(v).unwrap_or_default();
        Ok(transfers.into_iter().find(|t| t.game_id == vault_game_id))
    }

    /// Fetch a single transfer by id (used to poll marketplace pull progress).
    pub async fn get_transfer(&self, transfer_id: &str) -> Result<VaultTransfer> {
        let v = self.get_json(&format!("/transfers/{transfer_id}")).await?;
        serde_json::from_value(v).context("bad transfer response")
    }

    /// Fetch the aggregated network catalog: this node's local games plus
    /// every reachable peer's catalog, for the marketplace UI.
    pub async fn catalog(&self) -> Result<Vec<CatalogEntry>> {
        let v = self.get_json("/catalog").await?;
        serde_json::from_value(v).context("bad catalog response")
    }

    /// Fetch a single vault game's current record — notably its
    /// `folder_path`, which only reflects *this* node's own filesystem.
    pub async fn get_game(&self, vault_game_id: &str) -> Result<VaultGame> {
        let v = self.get_json(&format!("/games/{vault_game_id}")).await?;
        serde_json::from_value(v).context("bad game response")
    }

    /// Delete a vault game's catalog entry (and, if it still holds the
    /// files, the files themselves) — used to clean up a redundant local
    /// vault-catalog row once it's been linked to an existing archived copy
    /// instead of re-transferred.
    pub async fn delete_game(&self, vault_game_id: &str) -> Result<()> {
        let resp = self
            .http
            .delete(self.url(&format!("/games/{vault_game_id}")))
            .bearer_auth(&self.token)
            .send()
            .await
            .context("vault node unreachable")?;
        self.parse(resp).await?;
        Ok(())
    }

    /// Download a copy of a game currently held by `peer_id` (marketplace
    /// pull — the peer keeps its own copy).
    pub async fn pull(&self, peer_id: &str, game_id: &str) -> Result<VaultTransfer> {
        let v = self
            .post_json(
                &format!("/peers/{peer_id}/pull"),
                json!({ "game_id": game_id }),
            )
            .await?;
        serde_json::from_value(v).context("bad pull transfer response")
    }
}
