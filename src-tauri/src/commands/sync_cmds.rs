//! Main/Backup redundancy commands (see [`crate::sync`]).

use crate::sync::{self, SyncConfig, SyncStatus};

/// The saved Main/Backup settings.
#[tauri::command]
pub fn get_sync_config() -> SyncConfig {
    crate::machine_config::load_sync()
}

/// Save and apply Main/Backup settings (restarts sync with the new role).
#[tauri::command]
pub fn set_sync_config(config: SyncConfig, app_handle: tauri::AppHandle) -> Result<(), String> {
    crate::machine_config::save_sync(&config).map_err(|e| e.to_string())?;
    sync::configure(&app_handle, config);
    Ok(())
}

/// Current sync status (also pushed as the `sync-status` event).
#[tauri::command]
pub fn get_sync_status() -> SyncStatus {
    sync::status()
}

/// Backup: stop following the main and run the show from this machine.
#[tauri::command]
pub fn sync_take_control() {
    sync::take_control();
}

/// Backup: follow the main again after "Take control".
#[tauri::command]
pub fn sync_follow_again(app_handle: tauri::AppHandle) {
    sync::configure(&app_handle, crate::machine_config::load_sync());
}

/// The operator's selected cue changed: shown to the other people editing
/// (main and editors only; otherwise does nothing).
#[tauri::command]
pub fn collab_select(app: tauri::AppHandle, cue_id: Option<String>) {
    crate::sync::editor::set_selection(&app, cue_id);
}
