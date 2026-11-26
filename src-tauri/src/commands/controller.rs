use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tauri::{AppHandle, State};

use crate::domain::game::Game;
use crate::domain::key_mapping::{KeyMapping, KeyMappingInput};
use crate::services::active_profile::ActiveProfile;
use crate::services::{controller_proxy, db, ds4windows, emulator_setup, hidhide, vigem};
use crate::services::controller_proxy::{ControllerKind, PhysicalController};
use crate::services::hidhide::HidHideStatus;
use crate::services::input_plan::{self, Ds4Backend, InputDevice, InputPlan, PlanInputs};
use crate::services::vigem::VigemStatus;

const SETTING_CTRL_ENABLED: &str = "controller.translation_enabled";
const SETTING_CTRL_MODE: &str = "controller.global_mode";
const SETTING_DS4W_PATH: &str = "controller.ds4windows_path";
const SETTING_INPUT_DEVICE: &str = "controller.input_device";
const SETTING_DS4_BACKEND: &str = "controller.ds4_backend";
const SETTING_DEADZONE: &str = "controller.stick_deadzone";
const SETTING_HIDE_PHYSICAL: &str = "controller.hide_physical";
const SETTING_EMU_CONTROLLERS: &str = "emulators.auto_controllers";
const SETTING_EMU_FULLSCREEN: &str = "emulators.fullscreen";
const SETTING_EMU_LOW_LATENCY: &str = "emulators.low_latency";
const SETTING_ASK_ON_PLAY: &str = "controller.ask_on_play";

/// Default radial stick deadzone, percent.
pub const DEFAULT_DEADZONE_PCT: u8 = 8;

// ---------------------------------------------------------------------------
// Response types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControllerSettings {
    pub global_enabled: bool,
    pub global_mode: String,
    pub ds4windows_path: Option<String>,
    /// "auto" | "keyboard" | "xbox" | "playstation"
    pub input_device: InputDevice,
    /// "builtin" | "ds4windows"
    pub ds4_backend: Ds4Backend,
    /// Radial stick deadzone for the built-in layer, 0–30 %.
    pub stick_deadzone: u8,
    /// Hide the real pad from games with HidHide while translating.
    pub hide_physical: bool,
    /// Point supported emulators' player 1 at the chosen device before launch.
    pub emulator_controllers: bool,
    /// Start every emulated game fullscreen.
    pub emulator_fullscreen: bool,
    /// Switch supported emulators to their lowest-input-lag display settings.
    pub emulator_low_latency: bool,
    /// Ask which controller to use every time Play is pressed.
    pub ask_on_play: bool,
}

/// Partial update sent by the UI; `None` fields are left unchanged.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ControllerSettingsPatch {
    pub input_device: Option<InputDevice>,
    pub ds4_backend: Option<Ds4Backend>,
    pub stick_deadzone: Option<u8>,
    pub hide_physical: Option<bool>,
    pub emulator_controllers: Option<bool>,
    pub emulator_fullscreen: Option<bool>,
    pub emulator_low_latency: Option<bool>,
    pub ask_on_play: Option<bool>,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

async fn read_global_mode(pool: &SqlitePool) -> String {
    if let Ok(Some(m)) = db::get_setting(pool, SETTING_CTRL_MODE).await {
        let m = m.trim().to_string();
        match m.as_str() {
            "proxy" | "none" => return m,
            "ds4windows" => return "proxy".to_string(),
            _ => {}
        }
    }
    let enabled = db::get_setting(pool, SETTING_CTRL_ENABLED)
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
}

async fn setting(pool: &SqlitePool, key: &str) -> Option<String> {
    db::get_setting(pool, key)
        .await
        .ok()
        .flatten()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

pub(crate) async fn read_settings(pool: &SqlitePool) -> ControllerSettings {
    let mode = read_global_mode(pool).await;
    let saved_ds4w = setting(pool, SETTING_DS4W_PATH).await;
    let ds4windows_path = ds4windows::resolve_path(saved_ds4w.as_deref(), &ds4windows::system_env);
    if saved_ds4w.is_some() && ds4windows_path != saved_ds4w {
        static NOTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !NOTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
            let saved_problem = saved_ds4w
                .as_deref()
                .and_then(|p| ds4windows::launch_problem(std::path::Path::new(p), &ds4windows::system_env));
            let using_problem = ds4windows_path
                .as_deref()
                .and_then(|p| ds4windows::launch_problem(std::path::Path::new(p), &ds4windows::system_env));
            diag::warn(
                "layer",
                match &ds4windows_path {
                    Some(p) => format!("saved DS4Windows path can't be used ({}); using {p}", saved_problem.as_deref().unwrap_or("no reason found")),
                    None => format!("saved DS4Windows path can't be used ({}) and no working DS4Windows was found", saved_problem.as_deref().unwrap_or("no reason found")),
                },
                None,
                serde_json::json!({
                    "saved": saved_ds4w,
                    "saved_problem": saved_problem,
                    "using": ds4windows_path,
                    "using_problem": using_problem,
                }),
            );
        }
    }
    let input_device = setting(pool, SETTING_INPUT_DEVICE)
        .await
        .map(|v| InputDevice::parse(&v))
        .unwrap_or(InputDevice::Auto);
    let ds4_backend = setting(pool, SETTING_DS4_BACKEND)
        .await
        .map(|v| Ds4Backend::parse(&v))
        .unwrap_or(Ds4Backend::Builtin);
    let stick_deadzone = setting(pool, SETTING_DEADZONE)
        .await
        .and_then(|v| v.parse::<u8>().ok())
        .unwrap_or(DEFAULT_DEADZONE_PCT)
        .min(30);
    let hide_physical = setting(pool, SETTING_HIDE_PHYSICAL)
        .await
        .map(|v| v == "1")
        .unwrap_or(false);
    let flag = |v: Option<String>| v.map(|v| v != "0").unwrap_or(true);
    let emulator_controllers = flag(setting(pool, SETTING_EMU_CONTROLLERS).await);
    let emulator_fullscreen = flag(setting(pool, SETTING_EMU_FULLSCREEN).await);
    let emulator_low_latency = flag(setting(pool, SETTING_EMU_LOW_LATENCY).await);
    let ask_on_play = flag(setting(pool, SETTING_ASK_ON_PLAY).await);
    ControllerSettings {
        global_enabled: mode != "none",
        global_mode: mode,
        ds4windows_path,
        input_device,
        ds4_backend,
        stick_deadzone,
        hide_physical,
        emulator_controllers,
        emulator_fullscreen,
        emulator_low_latency,
        ask_on_play,
    }
}

/// Build the input plan for a game (or the generic plan when `game` is
/// None) from the saved settings and the pads connected right now. Shared by
/// the launcher and the UI preview so both always agree.
/// The emulator definition id (e.g. "pcsx2") an emulated game runs in.
pub(crate) async fn emulator_def_for_game(master: &SqlitePool, game: &Game) -> Option<String> {
    let profile_id = game.emulator_profile_id.as_deref().filter(|s| !s.is_empty())?;
    let profile = db::get_emulator_profile(master, profile_id).await.ok().flatten()?;
    let emu = db::get_emulator(master, &profile.emulator_id).await.ok().flatten()?;
    Some(emu.definition_id)
}

pub(crate) async fn build_plan(
    pool: &SqlitePool,
    master: &SqlitePool,
    game: Option<&Game>,
) -> (InputPlan, ControllerSettings) {
    build_plan_for(pool, master, game, None).await
}

/// Like [`build_plan`], optionally previewing another device than the saved one
/// (the Play modal shows the plan for each choice before it's saved).
pub(crate) async fn build_plan_for(
    pool: &SqlitePool,
    master: &SqlitePool,
    game: Option<&Game>,
    device: Option<InputDevice>,
) -> (InputPlan, ControllerSettings) {
    let mut settings = read_settings(pool).await;
    if let Some(d) = device {
        settings.input_device = d;
    }
    let emulator_def = match game {
        Some(g) if settings.emulator_controllers => emulator_def_for_game(master, g).await,
        _ => None,
    };
    let emulator = emulator_def
        .as_deref()
        .filter(|d| emulator_setup::supports(d))
        .map(emulator_setup::display_name);
    let devices = controller_proxy::enumerate_devices().await;
    let connected: Vec<ControllerKind> = devices.iter().map(|d| d.kind).collect();
    let vigem_ok = vigem::status().await.can_create_virtual;
    let has_key_mappings = match game {
        Some(g) if g.controller_translation.as_deref() == Some("keymap") => {
            !db::list_key_mappings(pool, &g.id).await.unwrap_or_default().is_empty()
        }
        _ => false,
    };
    let plan = input_plan::resolve(&PlanInputs {
        device: settings.input_device,
        ds4_backend: settings.ds4_backend,
        game_override: game.and_then(|g| g.controller_translation.as_deref()),
        connected: &connected,
        vigem_ok,
        ds4windows_configured: settings.ds4windows_path.is_some(),
        has_key_mappings,
        hide_physical_pref: settings.hide_physical,
        hidhide_installed: hidhide::status().installed,
        emulator,
    });
    let mut plan = plan;
    add_visibility_warnings(&mut plan, &devices).await;
    (plan, settings)
}

/// Warnings about pads XandStation itself can't read (HidHide), appended
/// after the pure resolver.
async fn add_visibility_warnings(plan: &mut InputPlan, devices: &[PhysicalController]) {
    let family = match plan.device {
        InputDevice::Xbox => "xbox",
        InputDevice::Playstation => "playstation",
        _ => return,
    };
    let hh = hidhide::state().await;
    if hh.hides_from_us(family) {
        plan.warnings.push(format!(
            "HidHide is hiding your {} from XandStation. Settings → Controllers → \"Allow XandStation in HidHide\" fixes it.",
            if family == "xbox" { "Xbox controller" } else { "PlayStation controller" }
        ));
    }
    // The Xbox pad is only visible through XInput: fine for native play,
    // but layers that read the pad themselves can't use it.
    let xinput_only = devices.iter().any(|d| d.via == "xinput")
        && !devices.iter().any(|d| d.kind == ControllerKind::Xbox && d.via == "wgi");
    if family == "xbox"
        && xinput_only
        && matches!(plan.layer, input_plan::Layer::Keymap | input_plan::Layer::VirtualDs4)
    {
        plan.warnings.push(
            "XandStation can see your Xbox controller only through XInput, so it can't translate its buttons. Allow XandStation in HidHide (Settings → Controllers)."
                .to_string(),
        );
    }
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn vigem_status() -> Result<VigemStatus, String> {
    Ok(vigem::status().await)
}

#[tauri::command]
pub async fn vigem_install(app: AppHandle) -> Result<VigemStatus, String> {
    vigem::install_latest(&app)
        .await
        .map_err(|e| e.to_string())?;
    Ok(vigem::status().await)
}

#[tauri::command]
pub async fn controller_list_devices() -> Result<Vec<PhysicalController>, String> {
    Ok(controller_proxy::enumerate_devices().await)
}

#[tauri::command]
pub async fn controller_get_settings(
    active: State<'_, ActiveProfile>,
) -> Result<ControllerSettings, String> {
    let pool = active.profile_pool().await;
    Ok(read_settings(&pool).await)
}

/// Update any of the input-device settings in one call.
#[tauri::command]
pub async fn controller_update_settings(
    active: State<'_, ActiveProfile>,
    patch: ControllerSettingsPatch,
) -> Result<ControllerSettings, String> {
    let pool = active.profile_pool().await;
    let set = |k: &'static str, v: String| {
        let pool = pool.clone();
        async move { db::set_setting(&pool, k, &v).await.map_err(|e| e.to_string()) }
    };
    if let Some(d) = patch.input_device {
        set(SETTING_INPUT_DEVICE, d.as_str().to_string()).await?;
    }
    if let Some(b) = patch.ds4_backend {
        set(SETTING_DS4_BACKEND, b.as_str().to_string()).await?;
    }
    if let Some(dz) = patch.stick_deadzone {
        set(SETTING_DEADZONE, dz.min(30).to_string()).await?;
    }
    if let Some(h) = patch.hide_physical {
        set(SETTING_HIDE_PHYSICAL, if h { "1" } else { "0" }.to_string()).await?;
    }
    if let Some(v) = patch.emulator_controllers {
        set(SETTING_EMU_CONTROLLERS, if v { "1" } else { "0" }.to_string()).await?;
    }
    if let Some(v) = patch.ask_on_play {
        set(SETTING_ASK_ON_PLAY, if v { "1" } else { "0" }.to_string()).await?;
    }
    if let Some(v) = patch.emulator_fullscreen {
        set(SETTING_EMU_FULLSCREEN, if v { "1" } else { "0" }.to_string()).await?;
    }
    if let Some(v) = patch.emulator_low_latency {
        set(SETTING_EMU_LOW_LATENCY, if v { "1" } else { "0" }.to_string()).await?;
    }
    Ok(read_settings(&pool).await)
}

/// What will happen with controllers when `game_id` is launched now (or the
/// general plan when `game_id` is None). Used for the "Playing with…"
/// preview next to Play buttons and in Settings.
#[tauri::command]
pub async fn controller_plan(
    active: State<'_, ActiveProfile>,
    game_id: Option<String>,
    device: Option<InputDevice>,
) -> Result<InputPlan, String> {
    let pool = active.profile_pool().await;
    let game = match game_id {
        Some(id) => db::get_game(&pool, &id).await.map_err(|e| e.to_string())?,
        None => None,
    };
    Ok(build_plan_for(&pool, active.master(), game.as_ref(), device).await.0)
}

/// What HidHide is doing (cloak, hidden pads, whether XandStation is allowed).
#[tauri::command]
pub async fn hidhide_state() -> Result<hidhide::HidHideState, String> {
    Ok(hidhide::state().await)
}

/// Put XandStation (and DS4Windows, when found) on HidHide's allow-list so
/// hidden pads are visible to them. May show a UAC prompt.
#[tauri::command]
pub async fn hidhide_allow_xandstation(active: State<'_, ActiveProfile>) -> Result<hidhide::HidHideState, String> {
    let mut apps = vec![std::env::current_exe().map_err(|e| e.to_string())?.to_string_lossy().to_string()];
    let pool = active.profile_pool().await;
    if let Some(p) = read_settings(&pool).await.ds4windows_path {
        apps.push(p);
    }
    let res = hidhide::allow_apps(&apps).await;
    let st = hidhide::state().await;
    match &res {
        Ok(()) => diag::info("pads", "added XandStation to HidHide's allow-list", None, serde_json::json!({ "apps": apps, "state": st })),
        Err(e) => diag::warn("pads", format!("couldn't add XandStation to HidHide: {e}"), None, serde_json::json!({ "apps": apps })),
    }
    res.map_err(|e| e.to_string())?;
    Ok(st)
}

#[tauri::command]
pub async fn hidhide_status() -> Result<HidHideStatus, String> {
    Ok(hidhide::status())
}

#[tauri::command]
pub async fn controller_set_global_enabled(
    active: State<'_, ActiveProfile>,
    enabled: bool,
) -> Result<ControllerSettings, String> {
    let pool = active.profile_pool().await;
    let mode = if enabled { "proxy" } else { "none" };
    db::set_setting(&pool, SETTING_CTRL_MODE, mode)
        .await
        .map_err(|e| e.to_string())?;
    db::set_setting(
        &pool,
        SETTING_CTRL_ENABLED,
        if enabled { "1" } else { "0" },
    )
    .await
    .map_err(|e| e.to_string())?;
    Ok(read_settings(&pool).await)
}

#[tauri::command]
pub async fn controller_set_global_mode(
    active: State<'_, ActiveProfile>,
    mode: String,
) -> Result<ControllerSettings, String> {
    let pool = active.profile_pool().await;
    if !matches!(mode.as_str(), "proxy" | "none") {
        return Err(format!(
            "Invalid controller mode '{}'. Expected proxy or none.",
            mode
        ));
    }
    db::set_setting(&pool, SETTING_CTRL_MODE, &mode)
        .await
        .map_err(|e| e.to_string())?;
    let enabled_str = if mode != "none" { "1" } else { "0" };
    db::set_setting(&pool, SETTING_CTRL_ENABLED, enabled_str)
        .await
        .map_err(|e| e.to_string())?;
    Ok(read_settings(&pool).await)
}

#[tauri::command]
pub async fn controller_set_ds4windows_path(
    active: State<'_, ActiveProfile>,
    path: Option<String>,
) -> Result<ControllerSettings, String> {
    let pool = active.profile_pool().await;
    let value = path.as_deref().unwrap_or("").trim().to_string();
    db::set_setting(&pool, SETTING_DS4W_PATH, &value)
        .await
        .map_err(|e| e.to_string())?;
    Ok(read_settings(&pool).await)
}

#[tauri::command]
pub async fn controller_set_game_override(
    active: State<'_, ActiveProfile>,
    game_id: String,
    override_value: String,
) -> Result<(), String> {
    let pool = active.profile_pool().await;
    let col_value: Option<String> = match override_value.as_str() {
        "always" => Some("always".to_string()),
        "never" => Some("never".to_string()),
        "ds4windows" => Some("ds4windows".to_string()),
        "keymap" => Some("keymap".to_string()),
        "dinput" => Some("dinput".to_string()),
        _ => None,
    };

    let req = crate::domain::game::UpdateGameRequest {
        title: None,
        description: None,
        description_html: None,
        cover_image_path: None,
        hero_image_path: None,
        icon_path: None,
        install_directory: None,
        executable_path: None,
        launch_arguments: None,
        working_directory: None,
        platform: None,
        genres: None,
        developers: None,
        publishers: None,
        release_year: None,
        is_favorite: None,
        sort_title: None,
        notes: None,
        screenshots: None,
        emulator_profile_id: None,
        rom_path: None,
        controller_translation: col_value,
        controller_friendly: None,
    };

    db::update_game(&pool, &game_id, req)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn controller_launch_ds4windows(
    active: State<'_, ActiveProfile>,
) -> Result<(), String> {
    let pool = active.profile_pool().await;
    // The resolved copy (saved path, or a working one found elsewhere).
    let path = read_settings(&pool).await.ds4windows_path.unwrap_or_default();
    if path.is_empty() {
        return Err(
            "DS4Windows path is not configured. Set it in Settings → Controller Compatibility."
                .to_string(),
        );
    }
    ds4windows::open_ui(&path)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Whether `DS4Windows.exe` is currently running. Polled by the Settings UI
/// (desktop and Big Picture alike) to keep the on/off toggle in sync with
/// reality — e.g. if the user closes it manually or a game session already
/// started/stopped it via the per-game "always run DS4Windows" override.
#[tauri::command]
pub async fn controller_ds4windows_running() -> Result<bool, String> {
    Ok(ds4windows::is_running().await)
}

/// Start DS4Windows silently in the background — used by the Settings
/// on/off toggle so the user can have it running for gameplay without going
/// through the per-game override, e.g. while browsing Big Picture with a
/// DualShock/DualSense pad plugged in.
#[tauri::command]
pub async fn controller_start_ds4windows(
    active: State<'_, ActiveProfile>,
) -> Result<(), String> {
    let pool = active.profile_pool().await;
    // The resolved copy (saved path, or a working one found elsewhere).
    let path = read_settings(&pool).await.ds4windows_path.unwrap_or_default();
    if path.is_empty() {
        return Err(
            "DS4Windows path is not configured. Set it in Settings → Controller Compatibility."
                .to_string(),
        );
    }
    ds4windows::start(&path).await.map_err(|e| e.to_string())
}

/// Kill DS4Windows.exe — the "off" side of the Settings toggle.
#[tauri::command]
pub async fn controller_stop_ds4windows() -> Result<(), String> {
    ds4windows::stop().await;
    Ok(())
}

// ---------------------------------------------------------------------------
// Key mapping commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn key_mapping_list(
    active: State<'_, ActiveProfile>,
    game_id: String,
) -> Result<Vec<KeyMapping>, String> {
    let pool = active.profile_pool().await;
    db::list_key_mappings(&pool, &game_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn key_mapping_save(
    active: State<'_, ActiveProfile>,
    game_id: String,
    mappings: Vec<KeyMappingInput>,
) -> Result<Vec<KeyMapping>, String> {
    let pool = active.profile_pool().await;
    db::upsert_key_mappings(&pool, &game_id, &mappings)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn key_mapping_delete(
    active: State<'_, ActiveProfile>,
    game_id: String,
) -> Result<(), String> {
    let pool = active.profile_pool().await;
    db::delete_key_mappings(&pool, &game_id)
        .await
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Diagnostics (local only — see services::diag)
// ---------------------------------------------------------------------------

use crate::services::diag::{self, DiagEvent};

/// Recent diagnostics events, oldest first. `after_seq` = only newer ones.
#[tauri::command]
pub async fn diag_recent(after_seq: Option<u64>, limit: Option<usize>) -> Result<Vec<DiagEvent>, String> {
    Ok(diag::recent(after_seq, limit.unwrap_or(500).min(diag::RING_CAP)))
}

#[tauri::command]
pub async fn diag_clear() -> Result<(), String> {
    diag::clear();
    Ok(())
}

/// Log every button press / stick move while the Diagnostics panel is open.
#[tauri::command]
pub async fn diag_set_input_monitor(on: bool) -> Result<(), String> {
    diag::set_input_monitor(on);
    diag::info("input", if on { "input monitor on" } else { "input monitor off" }, None, serde_json::Value::Null);
    Ok(())
}

#[tauri::command]
pub async fn diag_log_dir() -> Result<Option<String>, String> {
    Ok(diag::log_dir().map(|p| p.to_string_lossy().to_string()))
}

/// A full snapshot of the controller setup right now, for "Copy report".
#[tauri::command]
pub async fn diag_report(
    active: State<'_, ActiveProfile>,
    app: AppHandle,
) -> Result<serde_json::Value, String> {
    let pool = active.profile_pool().await;
    let (plan, settings) = build_plan(&pool, active.master(), None).await;
    let pads = controller_proxy::enumerate_devices().await;
    let report = serde_json::json!({
        "app_version": app.package_info().version.to_string(),
        "os": std::env::consts::OS,
        "time": chrono::Local::now().to_rfc3339(),
        "settings": settings,
        "pads": pads,
        "vigem": vigem::status().await,
        "hidhide": hidhide::status(),
        "hidhide_state": hidhide::state().await,
        "xinput_slots": controller_proxy::xinput_slots(),
        "ds4windows_running": ds4windows::is_running().await,
        "plan_without_game": plan,
        "log_dir": diag::log_dir(),
        "recent_events": diag::recent(None, 200),
    });
    diag::info("pads", format!("report taken: {} controller(s) connected", pads.len()), None, serde_json::json!({ "pads": pads }));
    Ok(report)
}
