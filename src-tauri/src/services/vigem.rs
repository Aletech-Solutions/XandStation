//! ViGEmBus driver manager.
//!
//! Downloads and runs the official ViGEmBus installer from GitHub the first
//! time a user enables controller translation.  Mirrors the `ytdlp` service's
//! "download on demand" pattern so the main installer stays small.
//!
//! ViGEmBus (https://github.com/nefarius/ViGEmBus) is the open-source kernel
//! driver used by DS4Windows, reWASD and many others to create virtual XInput
//! / DualShock 4 devices that games see as real hardware.

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

const VIGEM_RELEASES_API: &str =
    "https://api.github.com/repos/nefarius/ViGEmBus/releases/latest";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VigemStatus {
    /// True when the kernel driver is present and our `connect()` call works.
    pub installed: bool,
    /// Release tag of the installed version, if we can read it.
    pub version: Option<String>,
    /// True if we can actually create virtual controllers (driver usable).
    pub can_create_virtual: bool,
}

/// Directory used to cache the downloaded setup EXE.
pub fn vigem_cache_dir(app: &AppHandle) -> Result<PathBuf> {
    let dir = app
        .path()
        .app_data_dir()
        .context("Failed to resolve app data directory")?
        .join("vigem");
    std::fs::create_dir_all(&dir).with_context(|| {
        format!("Failed to create vigem cache dir at {}", dir.display())
    })?;
    Ok(dir)
}

// ---------------------------------------------------------------------------
// Windows implementation
// ---------------------------------------------------------------------------

/// Probe whether ViGEmBus is installed by attempting a client connection.
/// Never returns `Err` — a missing / broken driver is `installed: false`.
#[cfg(windows)]
pub async fn status() -> VigemStatus {
    // Connecting to the bus driver is a blocking I/O operation.
    tokio::task::spawn_blocking(|| match vigem_client::Client::connect() {
        Ok(_) => VigemStatus {
            installed: true,
            version: None, // ViGEm client API doesn't expose a version query
            can_create_virtual: true,
        },
        Err(_) => VigemStatus {
            installed: false,
            version: None,
            can_create_virtual: false,
        },
    })
    .await
    .unwrap_or(VigemStatus {
        installed: false,
        version: None,
        can_create_virtual: false,
    })
}

/// Download the latest ViGEmBus setup from GitHub and run it.
/// The setup EXE is marked `requireAdministrator`, so Windows will show a
/// UAC elevation prompt automatically — do NOT use `CREATE_NO_WINDOW` here.
#[cfg(windows)]
pub async fn install_latest(app: &AppHandle) -> Result<()> {
    let http = reqwest::Client::builder()
        .user_agent("XandStation/1.0 (ViGEmBus installer)")
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .context("Failed to build HTTP client")?;

    // Resolve the latest release.
    let release: serde_json::Value = http
        .get(VIGEM_RELEASES_API)
        .send()
        .await
        .context("Failed to fetch ViGEmBus release info")?
        .json()
        .await
        .context("Failed to parse ViGEmBus release JSON")?;

    let assets = release["assets"]
        .as_array()
        .ok_or_else(|| anyhow!("No assets in ViGEmBus release"))?;

    // Pick the best installer asset. Priority order:
    //   1. Any .exe with "setup" in its name (classic ViGEmBus_Setup_x64.exe)
    //   2. Any .msi (newer Nefarius releases ship as MSI)
    //   3. Any .exe that isn't a symbol / source archive
    // We intentionally skip files containing "symbol", "debug", "pdb" or ".zip".
    let is_installer = |name: &str| -> bool {
        let n = name.to_lowercase();
        (n.ends_with(".exe") || n.ends_with(".msi"))
            && !n.contains("symbol")
            && !n.contains("debug")
            && !n.contains("pdb")
            && !n.contains(".zip")
    };

    let pick = assets
        .iter()
        .find(|a| {
            let name = a["name"].as_str().unwrap_or("").to_lowercase();
            name.contains("setup") && is_installer(a["name"].as_str().unwrap_or(""))
        })
        .or_else(|| {
            assets
                .iter()
                .find(|a| is_installer(a["name"].as_str().unwrap_or("")))
        })
        .ok_or_else(|| {
            anyhow!(
                "Could not find an installer in the latest ViGEmBus release. \
                 Please install it manually from https://github.com/nefarius/ViGEmBus/releases"
            )
        })?;

    let download_url = pick["browser_download_url"]
        .as_str()
        .ok_or_else(|| anyhow!("ViGEmBus release asset is missing download URL"))?
        .to_string();

    let asset_name = pick["name"].as_str().unwrap_or("installer");
    let is_msi = asset_name.to_lowercase().ends_with(".msi");
    let tag = release["tag_name"].as_str().unwrap_or("unknown").to_string();

    eprintln!("[xandstation] Downloading ViGEmBus {tag}: {asset_name}");

    // Download the installer.
    let bytes = http
        .get(&download_url)
        .send()
        .await
        .with_context(|| format!("Failed to download ViGEmBus from {download_url}"))?
        .bytes()
        .await
        .context("Failed to read ViGEmBus installer body")?;

    let ext = if is_msi { "msi" } else { "exe" };
    let dest = vigem_cache_dir(app)?.join(format!("ViGEmBus_Setup.{ext}"));
    tokio::fs::write(&dest, &bytes)
        .await
        .with_context(|| format!("Failed to write installer to {}", dest.display()))?;

    // Run the installer.
    //   .exe  — self-elevating NSIS/Inno setup: /passive /norestart
    //   .msi  — run via msiexec: /i <path> /passive /norestart
    // The UAC elevation dialog appears in both cases without CREATE_NO_WINDOW.
    let exit = if is_msi {
        tokio::process::Command::new("msiexec")
            .args([
                "/i",
                &dest.to_string_lossy(),
                "/passive",
                "/norestart",
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .await
            .context("Failed to launch msiexec for ViGEmBus")?
    } else {
        tokio::process::Command::new(&dest)
            .args(["/passive", "/norestart"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .await
            .context("Failed to launch ViGEmBus installer")?
    };

    eprintln!("[xandstation] ViGEmBus {tag} installer exited: {:?}", exit.code());

    match exit.code() {
        // 0    = success (no reboot)
        // 3010 = success (reboot required — driver will be live after restart)
        Some(0) | Some(3010) => Ok(()),
        Some(1602) => Err(anyhow!(
            "ViGEmBus installation was cancelled (UAC denied or user clicked Cancel)."
        )),
        Some(code) => Err(anyhow!("ViGEmBus installer exited with code {code}.")),
        None => Err(anyhow!("ViGEmBus installer process was terminated.")),
    }
}

// ---------------------------------------------------------------------------
// Non-Windows stubs
// ---------------------------------------------------------------------------

#[cfg(not(windows))]
pub async fn status() -> VigemStatus {
    VigemStatus {
        installed: false,
        version: None,
        can_create_virtual: false,
    }
}

#[cfg(not(windows))]
pub async fn install_latest(_app: &AppHandle) -> Result<()> {
    Err(anyhow!("ViGEmBus is only available on Windows."))
}
