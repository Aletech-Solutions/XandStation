//! Embedded XandVault "hot" node.
//!
//! XandStation bundles a copy of `xandvault-node` (see `resources/vault-node`)
//! and spawns it automatically on startup, so archiving/restoring games works
//! out of the box without the user having to install and run a separate
//! service on the gaming PC. The node needs local filesystem access to
//! whatever drive the game lives on, which is why it must run on the same
//! machine as XandStation rather than only on the remote cold-storage server.
//!
//! If something is already listening on the expected port (e.g. the user
//! runs their own instance for advanced setups), we leave it alone and just
//! adopt its address/token instead of spawning a second copy.

use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use sqlx::SqlitePool;
use tauri::{AppHandle, Manager};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

use crate::services::db;
use crate::services::vault_client::{SETTING_VAULT_HOST, SETTING_VAULT_PORT, SETTING_VAULT_TOKEN};

const DEFAULT_BIND_PORT: u16 = 8787;

/// Holds the child process handle for the embedded node, if we're the ones
/// who spawned it (as opposed to reusing an already-running instance).
pub struct VaultNodeHandle {
    child: Mutex<Option<Child>>,
}

impl VaultNodeHandle {
    pub fn new() -> Self {
        Self {
            child: Mutex::new(None),
        }
    }

    /// Kill the embedded node if we spawned it during this session. No-op
    /// otherwise — we never touch a node we didn't start ourselves.
    pub async fn shutdown(&self) {
        if let Some(mut child) = self.child.lock().await.take() {
            let _ = child.kill().await;
        }
    }
}

impl Default for VaultNodeHandle {
    fn default() -> Self {
        Self::new()
    }
}

fn bundled_exe_path(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(dir) = app.path().resource_dir() {
        for candidate in [
            dir.join("resources").join("vault-node").join("xandvault-node.exe"),
            dir.join("vault-node").join("xandvault-node.exe"),
        ] {
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    // Dev-only convenience: pick up a sibling XandVault checkout so we don't
    // need to re-copy resources on every local iteration.
    let dev_candidate =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/vault-node/xandvault-node.exe");
    if dev_candidate.exists() {
        return Some(dev_candidate);
    }
    None
}

fn is_port_open(port: u16) -> bool {
    format!("127.0.0.1:{port}")
        .parse::<std::net::SocketAddr>()
        .ok()
        .and_then(|addr| TcpStream::connect_timeout(&addr, Duration::from_millis(300)).ok())
        .is_some()
}

/// Best-effort read of the node's own `config.json`, so we can mirror its
/// listen port and bearer token without asking the user to copy anything.
fn read_node_config(data_dir: &Path) -> Option<(u16, String)> {
    let text = std::fs::read_to_string(data_dir.join("config.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let bind_addr = value.get("bind_addr")?.as_str()?;
    let port = bind_addr.rsplit(':').next()?.parse::<u16>().ok()?;
    let api_token = value.get("api_token")?.as_str()?.to_string();
    Some((port, api_token))
}

/// Ensure a local XandVault node is up, spawning the bundled binary if
/// nothing is already listening, then mirror its host/port/token into
/// XandStation's settings — but only if the user hasn't already configured
/// a node manually (e.g. to point at a remote/advanced setup).
pub async fn ensure_running(app: &AppHandle, handle: &VaultNodeHandle, pool: &SqlitePool) {
    let Some(exe_path) = bundled_exe_path(app) else {
        eprintln!("[xandstation] vault-node: binary not bundled; archiving/restoring will be unavailable");
        return;
    };

    let data_dir = match app.path().app_data_dir() {
        Ok(dir) => dir.join("vault-node"),
        Err(e) => {
            eprintln!("[xandstation] vault-node: failed to resolve app data dir: {e}");
            return;
        }
    };
    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        eprintln!("[xandstation] vault-node: failed to create data dir: {e}");
        return;
    }

    let expected_port = read_node_config(&data_dir)
        .map(|(port, _)| port)
        .unwrap_or(DEFAULT_BIND_PORT);

    if !is_port_open(expected_port) {
        let mut cmd = Command::new(&exe_path);
        cmd.env("XANDVAULT_DATA_DIR", &data_dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .stdin(Stdio::null());
        crate::services::ytdlp::hide_window(&mut cmd);

        match cmd.spawn() {
            Ok(child) => {
                eprintln!(
                    "[xandstation] vault-node: spawned embedded node from {} (data dir: {})",
                    exe_path.display(),
                    data_dir.display()
                );
                *handle.child.lock().await = Some(child);
            }
            Err(e) => {
                eprintln!("[xandstation] vault-node: failed to spawn embedded node: {e}");
                return;
            }
        }

        for _ in 0..40 {
            if is_port_open(expected_port) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    let Some((port, api_token)) = read_node_config(&data_dir) else {
        eprintln!("[xandstation] vault-node: did not produce a config.json in time");
        return;
    };

    let existing_token = db::get_setting(pool, SETTING_VAULT_TOKEN)
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    if !existing_token.trim().is_empty() {
        // Already configured (possibly pointing at a different node on
        // purpose) — don't clobber the user's setup.
        return;
    }

    let _ = db::set_setting(pool, SETTING_VAULT_HOST, "127.0.0.1").await;
    let _ = db::set_setting(pool, SETTING_VAULT_PORT, &port.to_string()).await;
    let _ = db::set_setting(pool, SETTING_VAULT_TOKEN, &api_token).await;
    eprintln!("[xandstation] vault-node: now using embedded node on 127.0.0.1:{port}");
}
