//! yt-dlp installer + invoker.
//!
//! Downloads the latest official yt-dlp release into `<app_data>/yt-dlp/`
//! and exposes helpers for the rest of the app (currently only the
//! trailer downloader).
//!
//! We deliberately avoid system-wide installation — the binary lives in
//! the per-user app data dir so XandStation can self-contain its
//! dependencies and reinstall / update without touching the user's
//! `PATH`.

use std::path::PathBuf;
use std::process::Stdio;

use anyhow::{anyhow, Context, Result};
use tauri::{AppHandle, Manager};
use tokio::process::Command;

const YTDLP_DOWNLOAD_URL_WIN: &str =
    "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
const YTDLP_DOWNLOAD_URL_LINUX: &str =
    "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp";
const YTDLP_DOWNLOAD_URL_MAC: &str =
    "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos";

/// Returns the resolved path where yt-dlp lives (or would live once
/// installed). Creates the parent directory if needed so callers can
/// write to it directly. Path may not yet exist.
pub fn ytdlp_path(app: &AppHandle) -> Result<PathBuf> {
    let app_dir = app
        .path()
        .app_data_dir()
        .context("Failed to resolve app data directory")?;
    let dir = app_dir.join("yt-dlp");
    std::fs::create_dir_all(&dir).with_context(|| {
        format!("Failed to create yt-dlp directory at {}", dir.display())
    })?;
    let exe_name = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" };
    Ok(dir.join(exe_name))
}

/// True iff a yt-dlp binary already exists at the expected path.
pub fn is_installed(app: &AppHandle) -> bool {
    ytdlp_path(app).map(|p| p.exists()).unwrap_or(false)
}

/// Download the latest yt-dlp release for the host OS. Overwrites any
/// existing binary so this command doubles as an updater. On Unix the
/// downloaded file is `chmod 755`'d so it's directly executable.
pub async fn install_latest(app: &AppHandle) -> Result<PathBuf> {
    let url = if cfg!(windows) {
        YTDLP_DOWNLOAD_URL_WIN
    } else if cfg!(target_os = "macos") {
        YTDLP_DOWNLOAD_URL_MAC
    } else {
        YTDLP_DOWNLOAD_URL_LINUX
    };

    let response = reqwest::Client::builder()
        .user_agent("XandStation/1.0 (yt-dlp installer)")
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .context("Failed to build HTTP client")?
        .get(url)
        .send()
        .await
        .with_context(|| format!("Failed to download yt-dlp from {url}"))?;

    if !response.status().is_success() {
        return Err(anyhow!(
            "Download failed with HTTP {}",
            response.status()
        ));
    }

    let bytes = response
        .bytes()
        .await
        .context("Failed to read yt-dlp response body")?;

    let path = ytdlp_path(app)?;
    tokio::fs::write(&path, &bytes)
        .await
        .with_context(|| format!("Failed to write yt-dlp to {}", path.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&path)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms)?;
    }

    Ok(path)
}

/// Run `yt-dlp --version` and return the trimmed stdout. Returns
/// `Ok(None)` if yt-dlp isn't installed; `Err` only on actual exec /
/// process errors.
pub async fn version(app: &AppHandle) -> Result<Option<String>> {
    let path = ytdlp_path(app)?;
    if !path.exists() {
        return Ok(None);
    }

    let mut cmd = Command::new(&path);
    cmd.arg("--version")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    hide_window(&mut cmd);

    let output = cmd
        .output()
        .await
        .with_context(|| format!("Failed to invoke yt-dlp at {}", path.display()))?;

    if !output.status.success() {
        return Err(anyhow!(
            "yt-dlp --version exited with status {:?}",
            output.status.code()
        ));
    }

    let v = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok(Some(v))
}

/// Suppress the brief Windows console flash that would otherwise appear
/// when invoking a console binary like yt-dlp from our background
/// processes.  No-op on non-Windows platforms.
#[cfg(windows)]
pub(crate) fn hide_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    // CREATE_NO_WINDOW = 0x0800_0000
    cmd.as_std_mut().creation_flags(0x0800_0000);
}

#[cfg(not(windows))]
pub(crate) fn hide_window(_cmd: &mut Command) {}
