//! Application lifecycle commands.

/// Fully terminate XandStation.
///
/// Exiting from Rust rather than closing the window from JS guarantees the
/// `RunEvent::Exit` teardown runs (which shuts the embedded XandVault node
/// down cleanly), and doesn't depend on the frontend holding a window-close
/// capability.
#[tauri::command]
pub fn quit_app(app: tauri::AppHandle) {
    app.exit(0);
}
