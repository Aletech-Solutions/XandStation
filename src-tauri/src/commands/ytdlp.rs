use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::services::ytdlp;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YtdlpStatus {
    pub installed: bool,
    pub version: Option<String>,
    pub path: Option<String>,
}

/// Probe whether yt-dlp is installed and report its version. Never
/// errors — a missing binary is reported via `installed: false`. This
/// keeps the settings UI from showing a scary error on first launch.
#[tauri::command]
pub async fn ytdlp_status(app: AppHandle) -> Result<YtdlpStatus, String> {
    let path = match ytdlp::ytdlp_path(&app) {
        Ok(p) => p,
        Err(e) => return Err(e.to_string()),
    };
    if !path.exists() {
        return Ok(YtdlpStatus {
            installed: false,
            version: None,
            path: None,
        });
    }
    let version = ytdlp::version(&app).await.unwrap_or(None);
    Ok(YtdlpStatus {
        installed: true,
        version,
        path: Some(path.to_string_lossy().to_string()),
    })
}

/// Download the latest yt-dlp release from GitHub. Returns the resulting
/// status (installed: true on success).
#[tauri::command]
pub async fn ytdlp_install(app: AppHandle) -> Result<YtdlpStatus, String> {
    ytdlp::install_latest(&app).await.map_err(|e| e.to_string())?;
    ytdlp_status(app).await
}
