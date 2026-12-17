mod commands;
mod domain;
mod services;

use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::str::FromStr;
use tauri::Manager;

use services::active_profile::ActiveProfile;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = dotenvy::dotenv();

    // `xandstation.exe --home-api`: only the TV hub's read-only API, no window (logon task).
    if std::env::args().skip(1).any(|a| a == "--home-api") {
        services::home_api::run_headless();
        return;
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let app_dir = app
                .path()
                .app_data_dir()
                .expect("Failed to resolve app data directory");

            std::fs::create_dir_all(&app_dir)?;

            // Read-only API for the TV hub (newest games). Steps aside if the headless copy has the port.
            tauri::async_runtime::spawn(services::home_api::serve_in_app(app_dir.clone()));

            let image_cache_dir = app_dir.join("image_cache");
            std::fs::create_dir_all(&image_cache_dir)?;
            app.manage(services::image_cache::ImageCache::new(image_cache_dir));

            app.manage(services::launcher::RunningProcesses::new());

            // Local controller diagnostics: ring buffer + daily JSONL + live UI event.
            {
                use tauri::Emitter;
                let handle = app.handle().clone();
                services::diag::init(
                    Some(app_dir.join("logs")),
                    Some(Box::new(move |e| {
                        let _ = handle.emit("diag-event", e);
                    })),
                );
                services::diag::info(
                    "launch",
                    format!("XandStation {} started", app.package_info().version),
                    None,
                    serde_json::Value::Null,
                );
                services::controller_proxy::start_pad_watcher();
                tauri::async_runtime::spawn(async {
                    let st = services::hidhide::state().await;
                    if st.installed {
                        let msg = if !st.readable {
                            "HidHide is installed but XandStation can't read its settings (not running as administrator)".to_string()
                        } else if st.cloak_on == Some(true) && st.xandstation_allowed == Some(false) && !st.hidden_devices.is_empty() {
                            format!("HidHide is hiding {} controller(s) from XandStation ({}). Allow XandStation in Settings → Controllers.", st.hidden_devices.len(), st.hidden_families.join(", "))
                        } else {
                            format!("HidHide: cloak {}, {} hidden device(s), XandStation allowed: {:?}", if st.cloak_on == Some(true) { "on" } else { "off" }, st.hidden_devices.len(), st.xandstation_allowed)
                        };
                        let warn = !st.readable || st.hides_from_us("xbox") || st.hides_from_us("playstation");
                        services::diag::log("pads", if warn { services::diag::Level::Warn } else { services::diag::Level::Info }, msg, None, serde_json::to_value(&st).unwrap_or_default());
                    }
                });
            }

            app.manage(services::controller_proxy::ControllerProxies::new());
            app.manage(services::keymap_proxy::KeymapProxies::new());

            let emulator_override_dir = app_dir.join("emulators");
            std::fs::create_dir_all(&emulator_override_dir)?;
            let registry = services::emulator_definitions::Registry::load(
                Some(&emulator_override_dir),
            )
            .expect("Failed to load emulator definitions");
            app.manage(registry);

            // --- Multi-DB setup ---
            let master_db_path = app_dir.join("master.db");
            let legacy_db_path = app_dir.join("xandstation.db");

            let active_profile = tauri::async_runtime::block_on(async {
                let master_url = format!("sqlite:{}", master_db_path.display());
                let master_opts = SqliteConnectOptions::from_str(&master_url)
                    .expect("Invalid master DB URL")
                    .create_if_missing(true);
                let master_pool = SqlitePoolOptions::new()
                    .max_connections(5)
                    .connect_with(master_opts)
                    .await
                    .expect("Failed to open master.db pool");

                services::db::run_master_migrations(&master_pool)
                    .await
                    .expect("Master DB migration failed");

                let active = ActiveProfile::new(master_pool.clone(), app_dir.clone());

                // Legacy migration: if master has no engine profiles and xandstation.db exists,
                // migrate the old single-DB layout.
                let already_migrated = services::db::is_legacy_migrated(&master_pool)
                    .await
                    .unwrap_or(false);

                if !already_migrated && legacy_db_path.exists() {
                    let legacy_url = format!("sqlite:{}", legacy_db_path.display());
                    let legacy_opts = SqliteConnectOptions::from_str(&legacy_url)
                        .expect("Invalid legacy DB URL");
                    let legacy_pool = SqlitePoolOptions::new()
                        .max_connections(2)
                        .connect_with(legacy_opts)
                        .await
                        .expect("Failed to open legacy xandstation.db");

                    services::db::run_migrations(&legacy_pool)
                        .await
                        .expect("Legacy migration prep failed");

                    let _ = services::db::migrate_legacy_to_master(
                        &master_pool,
                        &legacy_pool,
                        "xandstation.db",
                        "XandStation",
                        Some("Royal"),
                    )
                    .await;
                }

                // If there's exactly one engine profile, auto-select it
                let profiles = services::db::list_engine_profiles(&master_pool)
                    .await
                    .unwrap_or_default();
                if profiles.len() == 1 {
                    let ep = &profiles[0];
                    let _ = active
                        .select_engine_profile(&ep.id, &ep.db_filename)
                        .await;

                    let users = services::db::list_user_profiles(&master_pool, &ep.id)
                        .await
                        .unwrap_or_default();
                    if let Some(default_user) =
                        users.iter().find(|u| u.is_default).or(users.first())
                    {
                        active
                            .set_user_profile_id(Some(default_user.id.clone()))
                            .await;
                    }
                }

                active
            });

            app.manage(active_profile);
            app.manage(services::vault_node::VaultNodeHandle::new());

            // Spin up the embedded XandVault "hot" node in the background so
            // archiving/restoring works out of the box — no separate install
            // or manual run step needed on the gaming PC. Best-effort: if the
            // active profile isn't selected yet (e.g. onboarding), this is a
            // no-op and gets retried the next time a vault command runs.
            {
                let app_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let active = app_handle.state::<ActiveProfile>();
                    let handle = app_handle.state::<services::vault_node::VaultNodeHandle>();
                    if let Some(pool) = active.try_profile_pool().await {
                        services::vault_node::ensure_running(&app_handle, &handle, &pool).await;
                    }
                });
            }

            services::return_to_ui::spawn_listeners(app.handle().clone());

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Games
            commands::games::create_game,
            commands::games::get_game,
            commands::games::list_games,
            commands::games::update_game,
            commands::games::delete_game,
            commands::games::create_script,
            commands::games::list_scripts,
            commands::games::delete_script,
            // Launch
            commands::launch::launch_game,
            commands::launch::stop_game,
            commands::launch::minimize_game,
            commands::launch::focus_running_game,
            // Metadata
            commands::metadata::search_metadata,
            commands::metadata::apply_metadata,
            commands::metadata::preview_metadata_details,
            commands::metadata::list_metadata_providers,
            commands::metadata::auto_fetch_metadata,
            commands::metadata::set_custom_game_image,
            // Marketplace preview cache (offline metadata for peer catalog games)
            commands::marketplace_preview::marketplace_preview_get,
            commands::marketplace_preview::marketplace_preview_store,
            // Settings
            commands::settings::get_settings,
            commands::settings::update_settings,
            commands::settings::update_profile,
            commands::settings::get_raw_setting,
            commands::settings::set_raw_setting,
            // Platforms & emulator definitions
            commands::emulators::list_platforms,
            commands::emulators::list_emulator_definitions,
            // Installed emulators
            commands::emulators::list_emulators,
            commands::emulators::create_emulator,
            commands::emulators::update_emulator,
            commands::emulators::delete_emulator,
            // Emulator profiles
            commands::emulators::list_emulator_profiles,
            commands::emulators::create_emulator_profile,
            commands::emulators::update_emulator_profile,
            commands::emulators::delete_emulator_profile,
            commands::emulators::launch_emulator_standalone,
            // Scanners
            commands::scan::scan_roms,
            commands::scan::scan_for_emulators,
            commands::scan::scan_executables,
            commands::scan::import_scanned_roms,
            commands::scan::import_scanned_executables,
            // yt-dlp manager
            commands::ytdlp::ytdlp_status,
            commands::ytdlp::ytdlp_install,
            // Trailers
            commands::trailers::get_trailer_path,
            commands::trailers::download_trailer_for_game,
            commands::trailers::delete_trailer_for_game,
            commands::trailers::search_trailers_for_game,
            commands::trailers::download_trailer_for_game_by_url,
            // Controller compatibility
            commands::controller::vigem_status,
            commands::controller::vigem_install,
            commands::controller::controller_list_devices,
            commands::controller::controller_get_settings,
            commands::controller::controller_set_global_enabled,
            commands::controller::controller_set_global_mode,
            commands::controller::controller_update_settings,
            commands::controller::controller_plan,
            commands::controller::hidhide_status,
            commands::controller::hidhide_state,
            commands::controller::hidhide_allow_xandstation,
            commands::controller::diag_recent,
            commands::controller::diag_clear,
            commands::controller::diag_set_input_monitor,
            commands::controller::diag_log_dir,
            commands::controller::diag_report,
            commands::controller::controller_set_ds4windows_path,
            commands::controller::controller_set_game_override,
            commands::controller::controller_launch_ds4windows,
            commands::controller::controller_ds4windows_running,
            commands::controller::controller_start_ds4windows,
            commands::controller::controller_stop_ds4windows,
            // Key mappings
            commands::controller::key_mapping_list,
            commands::controller::key_mapping_save,
            commands::controller::key_mapping_delete,
            // Engine + user profiles
            commands::profiles::list_engine_profiles,
            commands::profiles::create_engine_profile,
            commands::profiles::update_engine_profile,
            commands::profiles::delete_engine_profile,
            commands::profiles::select_engine_profile,
            commands::profiles::list_user_profiles,
            commands::profiles::create_user_profile,
            commands::profiles::update_user_profile,
            commands::profiles::delete_user_profile,
            commands::profiles::select_user_profile,
            // XandVault storage/archive
            commands::vault::vault_get_config,
            commands::vault::vault_set_config,
            commands::vault::vault_status,
            commands::vault::vault_list_peers,
            commands::vault::vault_archive_game,
            commands::vault::vault_find_duplicate_archive,
            commands::vault::vault_link_existing_archive,
            commands::vault::vault_restore_game,
            commands::vault::vault_get_transfer_status,
            commands::vault::vault_finalize_restore,
            commands::vault::vault_finalize_pull,
            commands::vault::vault_suggest_executables,
            commands::vault::vault_get_catalog,
            commands::vault::vault_pull_game,
            commands::vault::vault_get_transfer,
            commands::vault::vault_open_dashboard,
            commands::storage::list_drive_usage,
            // App lifecycle
            commands::app::quit_app,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Xandstation")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                let handle = app_handle.state::<services::vault_node::VaultNodeHandle>();
                tauri::async_runtime::block_on(handle.shutdown());
            }
        });
}
