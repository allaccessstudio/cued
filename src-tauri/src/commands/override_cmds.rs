//! Override Controls (QLab's Window → Override Controls) — see
//! `engine::overrides`.

use serde::Serialize;
use tauri::Emitter;

use crate::engine::overrides::{self, Channel};

/// One channel's state for the UI.
#[derive(Serialize, Clone)]
pub struct OverrideState {
    /// Which traffic.
    pub channel: Channel,
    /// True while that traffic is allowed.
    pub enabled: bool,
}

/// Every override, in display order.
#[tauri::command]
pub fn get_overrides() -> Vec<OverrideState> {
    overrides::snapshot()
        .into_iter()
        .map(|(channel, enabled)| OverrideState { channel, enabled })
        .collect()
}

/// Allow or block one kind of traffic; every window hears `overrides-changed`.
#[tauri::command]
pub fn set_override(channel: Channel, enabled: bool, app_handle: tauri::AppHandle) {
    overrides::set(channel, enabled);
    let _ = app_handle.emit("overrides-changed", get_overrides());
}
