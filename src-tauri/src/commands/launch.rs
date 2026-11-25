use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

use crate::services::active_profile::ActiveProfile;
use crate::services::{controller_proxy, db, ds4windows, keymap_proxy, launcher};
use crate::services::controller_proxy::ControllerProxies;
use crate::services::emulator_definitions::Registry;
use crate::services::keymap_proxy::KeymapProxies;
use crate::services::launcher::{EmulatorContext, RunningProcesses};
use crate::services::template;

#[derive(Debug, Clone, PartialEq)]
enum ControllerMode {
    Proxy,
    Ds4Windows,
    Keymap,
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchGameResponse {
    pub history_id: String,
    pub success: bool,
    pub error_message: Option<String>,
}

/// Payload emitted to the frontend when a game exits.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameExitedPayload {
    pub game_id: String,
    pub history_id: String,
    pub play_time_seconds: i64,
    pub exit_code: Option<i64>,
    pub error_message: Option<String>,
    pub success: bool,
}

#[tauri::command]
pub async fn launch_game(
    active: State<'_, ActiveProfile>,
    running: State<'_, RunningProcesses>,
    proxies: State<'_, ControllerProxies>,
    keymap_proxies: State<'_, KeymapProxies>,
    registry: State<'_, Arc<Registry>>,
    app: AppHandle,
    game_id: String,
) -> Result<LaunchGameResponse, String> {
    if running.info_of(&game_id).await.is_some() {
        return Ok(LaunchGameResponse {
            history_id: String::new(),
            success: false,
            error_message: Some("Game is already running.".to_string()),
        });
    }

    let profile_pool = active.profile_pool().await;
    let master_pool = active.master().clone();

    let game = db::get_game(&profile_pool, &game_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Game not found: {game_id}"))?;

    let scripts = db::list_scripts(&profile_pool, &game_id)
        .await
        .map_err(|e| e.to_string())?;

    // Resolve emulator context if this is an emulated game (emulators live in master).
    let emulator_ctx = if let Some(ref profile_id) = game.emulator_profile_id {
        let profile = db::get_emulator_profile(&master_pool, profile_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Emulator profile not found: {profile_id}"))?;

        let emulator = db::get_emulator(&master_pool, &profile.emulator_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Emulator not found: {}", profile.emulator_id))?;

        let rom = game.rom_path.as_deref().unwrap_or("").trim();
        eprintln!(
            "[xandstation] launch: game='{}' profile_id='{}' rom_path='{}'",
            game.title, profile_id, rom
        );
        if rom.is_empty() {
            return Err(format!(
                "'{}' is configured as an emulated game but has no ROM path set.",
                game.title
            ));
        }

        let exe_path: String = match profile.executable_path.as_deref() {
            Some(p) if !p.is_empty() => p.to_string(),
            _ => {
                let install_dir = Path::new(&emulator.install_dir);
                let built_in_profile_id = profile.built_in_profile_id.as_deref().unwrap_or("");
                registry
                    .resolve_exe(&emulator.definition_id, built_in_profile_id, install_dir)
                    .ok_or_else(|| {
                        format!(
                            "Could not find the emulator executable for '{}' in '{}'. \
                             Verify the installation directory.",
                            emulator.name, emulator.install_dir
                        )
                    })?
                    .to_string_lossy()
                    .to_string()
            }
        };

        let args = template::expand_with_paths(
            &profile.arguments_template,
            rom,
            &exe_path,
            &game.title,
        );

        let working_dir = profile.working_directory.clone().or_else(|| {
            Some(
                Path::new(&exe_path)
                    .parent()?
                    .to_string_lossy()
                    .to_string(),
            )
        });

        eprintln!(
            "[xandstation] launch: exe='{}' args={:?} cwd={:?}",
            exe_path, args, working_dir
        );
        Some(EmulatorContext {
            emulator_exe: exe_path,
            args,
            working_dir,
        })
    } else {
        None
    };

    // Resolve controller mode for this game.
    let ctrl_mode = {
        let per_game = game.controller_translation.as_deref().unwrap_or("default");
        match per_game {
            "always" => ControllerMode::Proxy,
            "ds4windows" => ControllerMode::Ds4Windows,
            "keymap" => ControllerMode::Keymap,
            "never" => ControllerMode::None,
            _ => {
                let global_mode = if let Ok(Some(m)) =
                    db::get_setting(&profile_pool, "controller.global_mode").await
                {
                    let m = m.trim().to_string();
                    match m.as_str() {
                        "proxy" | "none" => m,
                        "ds4windows" => "proxy".to_string(),
                        _ => "proxy".to_string(),
                    }
                } else {
                    let enabled = db::get_setting(&profile_pool, "controller.translation_enabled")
                        .await
                        .ok()
                        .flatten()
                        .map(|v| v.trim() != "0")
                        .unwrap_or(true);
                    if enabled {
                        "proxy".to_string()
                    } else {
                        "none".to_string()
                    }
                };
                match global_mode.as_str() {
                    "none" => ControllerMode::None,
                    _ => ControllerMode::Proxy,
                }
            }
        }
    };

    let proxies_clone: ControllerProxies = (*proxies).clone();
    let keymap_proxies_clone: KeymapProxies = (*keymap_proxies).clone();
    match ctrl_mode {
        ControllerMode::Proxy | ControllerMode::None => {
            if ds4windows::is_running().await {
                eprintln!(
                    "[xandstation] ds4windows: stopping leftover instance before non-DS4 game"
                );
                ds4windows::stop().await;
            }
            if ctrl_mode == ControllerMode::Proxy {
                if let Err(e) = controller_proxy::start_proxy(&proxies_clone, &game_id).await {
                    eprintln!("[xandstation] controller proxy start failed (non-fatal): {e}");
                }
            }
        }
        ControllerMode::Ds4Windows => {
            let ds4_path = db::get_setting(&profile_pool, "controller.ds4windows_path")
                .await
                .ok()
                .flatten()
                .unwrap_or_default();
            let ds4_path = ds4_path.trim().to_string();
            if !ds4_path.is_empty() {
                if let Err(e) = ds4windows::start(&ds4_path).await {
                    eprintln!("[xandstation] DS4Windows start failed (non-fatal): {e}");
                }
            } else {
                eprintln!("[xandstation] DS4Windows mode selected but no path configured");
            }
        }
        ControllerMode::Keymap => {
            if ds4windows::is_running().await {
                eprintln!(
                    "[xandstation] ds4windows: stopping leftover instance before keymap game"
                );
                ds4windows::stop().await;
            }
            let mappings = db::list_key_mappings(&profile_pool, &game_id)
                .await
                .unwrap_or_default();
            if mappings.is_empty() {
                eprintln!(
                    "[xandstation] keymap: no mappings configured for game '{game_id}', skipping proxy"
                );
            } else if let Err(e) =
                keymap_proxy::start_keymap_proxy(&keymap_proxies_clone, &game_id, mappings).await
            {
                eprintln!("[xandstation] keymap proxy start failed (non-fatal): {e}");
            }
        }
    }

    let pool_bg = profile_pool.clone();
    let app_bg = app.clone();
    let game_id_bg = game_id.clone();
    let running_for_spawn = running.inner().clone();
    let proxies_bg = proxies_clone;
    let keymap_proxies_bg = keymap_proxies_clone;
    let started_proxy = ctrl_mode == ControllerMode::Proxy;
    let started_ds4 = ctrl_mode == ControllerMode::Ds4Windows;
    let started_keymap = ctrl_mode == ControllerMode::Keymap;

    let spawned = match launcher::spawn_game(
        &game,
        &scripts,
        running_for_spawn,
        emulator_ctx,
        move |result| {
            let pool = pool_bg;
            let app = app_bg;
            let gid = game_id_bg;
            let proxies_exit = proxies_bg;
            let keymap_proxies_exit = keymap_proxies_bg;
            async move {
                if started_proxy {
                    controller_proxy::stop_proxy(&proxies_exit, &gid).await;
                }
                if started_ds4 {
                    ds4windows::stop().await;
                }
                if started_keymap {
                    keymap_proxy::stop_keymap_proxy(&keymap_proxies_exit, &gid).await;
                }

                let elapsed = result
                    .history
                    .ended_at
                    .map(|end| (end - result.history.started_at).num_seconds())
                    .unwrap_or(0);

                let payload = GameExitedPayload {
                    game_id: gid.clone(),
                    history_id: result.history.id.clone(),
                    play_time_seconds: elapsed,
                    exit_code: result.history.exit_code,
                    error_message: result.history.error_message.clone(),
                    success: result.success,
                };

                if elapsed > 0 {
                    let _ = db::update_play_time(&pool, &gid, elapsed).await;
                }
                let _ = db::save_launch_history(&pool, &result.history).await;

                let _ = app.emit("game-exited", payload);
            }
        },
    )
    .await
    {
        Ok(s) => s,
        Err(e) => {
            let msg = e
                .chain()
                .map(|cause| cause.to_string())
                .collect::<Vec<_>>()
                .join(": ");
            return Err(msg);
        }
    };

    Ok(LaunchGameResponse {
        history_id: spawned.history_id,
        success: true,
        error_message: None,
    })
}

/// Force-stop a running game by killing its registered process tree.
#[tauri::command]
pub async fn stop_game(
    running: State<'_, RunningProcesses>,
    game_id: String,
) -> Result<(), String> {
    launcher::force_stop_game(&running, &game_id)
        .await
        .map_err(|e| {
            e.chain()
                .map(|cause| cause.to_string())
                .collect::<Vec<_>>()
                .join(": ")
        })
}

/// Minimize all windows belonging to a running game so XandStation can
/// regain the foreground. The game process stays alive.
#[tauri::command]
pub async fn minimize_game(
    running: State<'_, RunningProcesses>,
    game_id: String,
) -> Result<(), String> {
    use crate::services::foreground;

    let info = running
        .info_of(&game_id)
        .await
        .ok_or_else(|| "No running game found for this ID.".to_string())?;

    if let Some(pid) = info.pid {
        foreground::minimize_game_windows(pid);
    }
    Ok(())
}
