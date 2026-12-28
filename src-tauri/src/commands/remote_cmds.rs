//! Phone / tablet remote commands (see [`crate::remote`]).

use crate::remote::{self, RemoteConfig};

/// The saved remote settings.
#[tauri::command]
pub fn get_remote_config() -> RemoteConfig {
    crate::machine_config::load_remote()
}

/// Save and apply the remote settings. Errors (no passcode, port in use) are
/// returned; the settings are saved only when they can run.
#[tauri::command]
pub fn set_remote_config(config: RemoteConfig, app_handle: tauri::AppHandle) -> Result<(), String> {
    remote::configure(&app_handle, config.clone())?;
    crate::machine_config::save_remote(&config).map_err(|e| e.to_string())
}

/// Addresses a phone on the same network can open.
#[tauri::command]
pub fn remote_urls(port: u16) -> Vec<String> {
    remote::urls(port)
}

/// Whether the remote is serving (and why not).
#[tauri::command]
pub fn get_remote_status() -> remote::RemoteStatus {
    remote::status()
}
