use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::services::active_profile::ActiveProfile;
use crate::services::{controller_proxy, db, diag, ds4windows, emulator_setup, hidhide, keymap_proxy, launcher};
use serde_json::json;
use crate::services::emulator_setup::{PadFamily, PadInfo, SetupOptions};
use crate::services::input_plan::InputDevice;
use crate::services::controller_proxy::{ControllerProxies, ProxyOptions, VirtualTarget};
use crate::services::input_plan::{Layer, SourceFamily};
use crate::services::emulator_definitions::Registry;
use crate::services::keymap_proxy::KeymapProxies;
use crate::services::launcher::{EmulatorContext, RunningProcesses};
use crate::services::template;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchGameResponse {
    pub history_id: String,
    pub success: bool,
    pub error_message: Option<String>,
    /// e.g. "PlayStation → virtual Xbox 360" — shown after launch.
    #[serde(default)]
    pub input_summary: Option<String>,
    /// Problems with the controller layer (the game still launched).
    #[serde(default)]
    pub input_notes: Vec<String>,
    /// What XandStation changed in the emulator's settings, e.g.
    /// "PCSX2: player 1 → PlayStation controller".
    #[serde(default)]
    pub emulator_setup: Vec<String>,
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
            input_summary: None,
            input_notes: vec![],
            emulator_setup: vec![],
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

    // (definition id, install dir, exe) of the emulator, for auto-setup.
    let mut emu_target: Option<(String, String, String)> = None;

    // Resolve emulator context if this is an emulated game (emulators live in master).
    let mut emulator_ctx = if let Some(ref profile_id) = game.emulator_profile_id {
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

        emu_target = Some((
            emulator.definition_id.clone(),
            emulator.install_dir.clone(),
            exe_path.clone(),
        ));
        diag::info(
            "launch",
            format!("emulator: {} ({})", emulator.name, emulator.definition_id),
            Some(&game_id),
            json!({ "exe": exe_path, "args": args, "cwd": working_dir, "rom": rom, "profile": profile.name }),
        );
        Some(EmulatorContext {
            emulator_exe: exe_path,
            args,
            working_dir,
        })
    } else {
        None
    };

    // Resolve and apply the controller plan for this game: the device the
    // user selected (keyboard / Xbox / PlayStation / auto) plus any per-game
    // override. Every step is best-effort and never blocks the launch.
    let (plan, ctrl_settings) =
        crate::commands::controller::build_plan(&profile_pool, &master_pool, Some(&game)).await;
    {
        let pads = controller_proxy::enumerate_devices().await;
        diag::info(
            "plan",
            format!("Play '{}': {}", game.title, plan.title),
            Some(&game_id),
            json!({
                "game": game.title,
                "emulated": game.emulator_profile_id.as_deref().is_some_and(|s| !s.is_empty()),
                "selected_device": ctrl_settings.input_device,
                "per_game_override": game.controller_translation,
                "ds4_backend": ctrl_settings.ds4_backend,
                "hide_physical_pref": ctrl_settings.hide_physical,
                "deadzone_pct": ctrl_settings.stick_deadzone,
                "pads": pads,
                "plan": plan,
            }),
        );
        for w in &plan.warnings {
            diag::warn("plan", w.clone(), Some(&game_id), serde_json::Value::Null);
        }
    }

    let mut input_notes: Vec<String> = plan.warnings.clone();
    let proxies_clone: ControllerProxies = (*proxies).clone();
    let keymap_proxies_clone: KeymapProxies = (*keymap_proxies).clone();

    if plan.stop_ds4windows && ds4windows::is_running().await {
        diag::info("layer", "DS4Windows was running: closing it so it can't add stray virtual pads", Some(&game_id), serde_json::Value::Null);
        ds4windows::stop().await;
    }

    let mut started_proxy = false;
    let mut started_ds4 = false;
    let mut started_keymap = false;
    let mut hide_session: Option<hidhide::HideSession> = None;

    match plan.layer {
        Layer::Native => {}
        Layer::VirtualXbox | Layer::VirtualDs4 => {
            let target = if plan.layer == Layer::VirtualXbox {
                VirtualTarget::Xbox360
            } else {
                VirtualTarget::DualShock4
            };
            if plan.hide_physical {
                // Hide before the virtual pad exists so only the real one is caught.
                let vids: &[&str] = match plan.source {
                    SourceFamily::Xbox => &["VID_045E"],
                    SourceFamily::NonXbox => &["VID_054C", "VID_057E"],
                };
                match hidhide::hide_for_session(vids).await {
                    Ok(s) if !s.is_empty() => {
                        diag::info("layer", "HidHide: real controller hidden", Some(&game_id), json!({ "devices": s.hidden_devices, "cloak_turned_on": s.turned_cloak_on }));
                        hide_session = Some(s)
                    }
                    Ok(_) => diag::info("layer", "HidHide: nothing new to hide", Some(&game_id), serde_json::Value::Null),
                    Err(e) => {
                        diag::warn("layer", format!("HidHide failed: {e}"), Some(&game_id), serde_json::Value::Null);
                        input_notes.push(format!("Couldn't hide the real controller: {e}."))
                    }
                }
            }
            let opts = ProxyOptions {
                target,
                source: plan.source,
                deadzone: ctrl_settings.stick_deadzone as f32 / 100.0,
            };
            match controller_proxy::start_proxy(&proxies_clone, &game_id, opts).await {
                Ok(r) if r.ready => {
                    diag::info(
                        "layer",
                        match &r.source_name {
                            Some(n) => format!("virtual pad ready, fed by '{n}'"),
                            None => "virtual pad ready, no physical pad yet (it binds when one connects)".to_string(),
                        },
                        Some(&game_id),
                        serde_json::Value::Null,
                    );
                    started_proxy = true
                }
                Ok(r) => input_notes.push(
                    r.error.unwrap_or_else(|| "The virtual controller couldn't start.".to_string()),
                ),
                Err(e) => input_notes.push(format!("The virtual controller couldn't start: {e}")),
            }
            if !started_proxy {
                if let Some(s) = hide_session.take() {
                    hidhide::restore(s).await;
                }
            }
        }
        Layer::Ds4Windows => match ctrl_settings.ds4windows_path.as_deref() {
            Some(path) => match ds4windows::start(path).await {
                Ok(()) => {
                    diag::info("layer", "DS4Windows started", Some(&game_id), json!({ "path": path }));
                    started_ds4 = true
                }
                Err(e) => {
                    diag::warn("layer", format!("DS4Windows didn't start: {e}"), Some(&game_id), serde_json::Value::Null);
                    input_notes.push(format!("DS4Windows didn't start: {e}"))
                }
            },
            None => input_notes.push("DS4Windows path isn't set.".to_string()),
        },
        Layer::Keymap => {
            let mappings = db::list_key_mappings(&profile_pool, &game_id)
                .await
                .unwrap_or_default();
            match keymap_proxy::start_keymap_proxy(
                &keymap_proxies_clone,
                &game_id,
                mappings,
                plan.source,
            )
            .await
            {
                Ok(()) => {
                    diag::info("layer", "key mapping started", Some(&game_id), serde_json::Value::Null);
                    started_keymap = true
                }
                Err(e) => {
                    diag::warn("layer", format!("key mapping didn't start: {e}"), Some(&game_id), serde_json::Value::Null);
                    input_notes.push(format!("Key mapping didn't start: {e}"))
                }
            }
        }
    }

    // Emulated game: point the emulator's player 1 at the device and make it
    // start fullscreen. Best-effort; never blocks the launch.
    let mut emulator_done: Vec<String> = vec![];
    if let (Some((def_id, install_dir, exe)), Some(ctx)) = (emu_target, emulator_ctx.as_mut()) {
        if ctrl_settings.emulator_fullscreen && emulator_setup::ensure_fullscreen_args(&def_id, &mut ctx.args) {
            diag::info("emulator", "added the fullscreen flag", Some(&game_id), json!({ "args": ctx.args }));
        }
        let opts = SetupOptions {
            controllers: ctrl_settings.emulator_controllers,
            fullscreen: ctrl_settings.emulator_fullscreen,
            low_latency: ctrl_settings.emulator_low_latency,
        };
        if emulator_setup::supports(&def_id) && (opts.controllers || opts.fullscreen || opts.low_latency) {
            let exe_name = Path::new(&exe)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if process_running(&exe_name).await {
                diag::warn("emulator", format!("{exe_name} already running; settings left alone"), Some(&game_id), serde_json::Value::Null);
                input_notes.push(format!(
                    "{} is already open, so its settings weren't changed. Close it and press Play again.",
                    emulator_setup::display_name(&def_id)
                ));
            } else {
                let pad = pad_for_emulator(&plan).await;
                let pad_dbg = format!("{pad:?}");
                let snap_dir = app
                    .path()
                    .app_data_dir()
                    .map(|d| d.join("emulator-input"))
                    .unwrap_or_else(|_| std::env::temp_dir().join("xandstation-emulator-input"));
                let report = tokio::task::spawn_blocking(move || {
                    emulator_setup::prepare(
                        &def_id,
                        Path::new(&install_dir),
                        Path::new(&exe),
                        &pad,
                        opts,
                        &emulator_setup::Locations::system(),
                        &snap_dir,
                    )
                })
                .await
                .unwrap_or_default();
                diag::log(
                    "emulator",
                    if report.notes.is_empty() { diag::Level::Info } else { diag::Level::Warn },
                    if report.done.is_empty() && report.notes.is_empty() {
                        "emulator already set up — nothing changed".to_string()
                    } else {
                        format!("emulator setup: {}", report.done.iter().chain(&report.notes).cloned().collect::<Vec<_>>().join(" · "))
                    },
                    Some(&game_id),
                    json!({ "pad": pad_dbg, "done": report.done, "notes": report.notes }),
                );
                emulator_done = report.done;
                input_notes.extend(report.notes);
            }
        }
    }

    if let Some(ctx) = emulator_ctx.as_ref() {
        diag::info("launch", "starting emulator", Some(&game_id), json!({ "exe": ctx.emulator_exe, "args": ctx.args }));
    } else {
        diag::info("launch", "starting game", Some(&game_id), json!({ "exe": game.executable_path, "args": game.launch_arguments }));
    }

    let input_summary = plan.title.clone();

    let pool_bg = profile_pool.clone();
    let app_bg = app.clone();
    let game_id_bg = game_id.clone();
    let running_for_spawn = running.inner().clone();
    let proxies_bg = proxies_clone;
    let keymap_proxies_bg = keymap_proxies_clone;

    let hide_session_for_exit = hide_session.clone();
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
            let hide_session = hide_session_for_exit;
            async move {
                diag::info(
                    "session",
                    format!("game exited after {}s; tearing down the controller layer", result.history.ended_at.map(|e| (e - result.history.started_at).num_seconds()).unwrap_or(0)),
                    Some(&gid),
                    json!({ "exit_code": result.history.exit_code, "success": result.success, "error": result.history.error_message }),
                );
                if started_proxy {
                    controller_proxy::stop_proxy(&proxies_exit, &gid).await;
                }
                if started_ds4 {
                    ds4windows::stop().await;
                }
                if started_keymap {
                    keymap_proxy::stop_keymap_proxy(&keymap_proxies_exit, &gid).await;
                }
                if let Some(s) = hide_session {
                    hidhide::restore(s).await;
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
            diag::error("launch", format!("game failed to start: {e:#}"), Some(&game_id), serde_json::Value::Null);
            // The game never started: undo the controller layer now.
            if started_proxy {
                controller_proxy::stop_proxy(&proxies, &game_id).await;
            }
            if started_ds4 {
                ds4windows::stop().await;
            }
            if started_keymap {
                keymap_proxy::stop_keymap_proxy(&keymap_proxies, &game_id).await;
            }
            if let Some(s) = hide_session {
                hidhide::restore(s).await;
            }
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
        input_summary: Some(input_summary),
        input_notes,
        emulator_setup: emulator_done,
    })
}

/// Which pad the emulator should be set up for, given the controller plan:
/// a virtual Xbox 360 / DS4 layer means the emulator sees that virtual pad.
async fn pad_for_emulator(plan: &crate::services::input_plan::InputPlan) -> PadInfo {
    match plan.layer {
        Layer::VirtualXbox | Layer::Ds4Windows => PadInfo::new(PadFamily::Xbox, Some(0x045E), Some(0x028E)),
        Layer::VirtualDs4 => PadInfo::new(PadFamily::Playstation, Some(0x054C), Some(0x05C4)),
        Layer::Keymap => PadInfo::keyboard(),
        Layer::Native => {
            let family = match plan.device {
                InputDevice::Xbox => PadFamily::Xbox,
                InputDevice::Playstation => PadFamily::Playstation,
                _ => return PadInfo::keyboard(),
            };
            let pads = controller_proxy::enumerate_devices().await;
            let hit = pads.iter().find(|p| match family {
                PadFamily::Xbox => p.kind == controller_proxy::ControllerKind::Xbox,
                _ => p.kind != controller_proxy::ControllerKind::Xbox,
            });
            PadInfo::new(family, hit.and_then(|p| p.vendor_id), hit.and_then(|p| p.product_id))
        }
    }
}

/// True when a process with this image name (e.g. "pcsx2-qt.exe") is running.
#[cfg(windows)]
async fn process_running(image: &str) -> bool {
    use std::os::windows::process::CommandExt;
    if image.is_empty() {
        return false;
    }
    let mut cmd = tokio::process::Command::new("tasklist");
    cmd.args(["/FI", &format!("IMAGENAME eq {image}"), "/NH", "/FO", "CSV"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    cmd.as_std_mut().creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    match cmd.output().await {
        Ok(o) => String::from_utf8_lossy(&o.stdout).to_lowercase().contains(&image.to_lowercase()),
        Err(_) => false,
    }
}

#[cfg(not(windows))]
async fn process_running(_image: &str) -> bool {
    false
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

/// Bring a running game's window in front of XandStation. Called when the
/// launch splash ends so an emulator that opened behind the splash doesn't
/// leave the user looking at the Now Playing screen. Returns whether the
/// game window is now in front (false while it hasn't opened yet).
#[tauri::command]
pub async fn focus_running_game(
    running: State<'_, RunningProcesses>,
    game_id: String,
) -> Result<bool, String> {
    use crate::services::foreground;

    let Some(info) = running.info_of(&game_id).await else {
        return Ok(false);
    };
    let Some(pid) = info.pid else {
        return Ok(false);
    };
    let ok = foreground::focus_game(pid);
    diag::info(
        "launch",
        if ok { "game window brought to the front" } else { "game window not found or not in front yet" },
        Some(&game_id),
        serde_json::json!({ "pid": pid }),
    );
    Ok(ok)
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
