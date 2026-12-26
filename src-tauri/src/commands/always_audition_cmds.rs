//! Tools → Always Audition: run the show with every cue's sound on the
//! audition output (see `engine::audition`).

use serde::Serialize;
use tauri::{Emitter, State};

use crate::state::AppState;

/// Whether Always Audition is on, and where the sound goes.
#[derive(Debug, Clone, Serialize)]
pub struct AlwaysAudition {
    /// On / off.
    pub on: bool,
    /// The audition output's device id, when on.
    pub device_id: Option<String>,
}

fn current() -> AlwaysAudition {
    let device_id = crate::engine::audition::target();
    AlwaysAudition {
        on: device_id.is_some(),
        device_id,
    }
}

/// Current Always Audition state.
#[tauri::command]
pub fn get_always_audition() -> AlwaysAudition {
    current()
}

/// Turn Always Audition on or off. Turning it on needs an audition output
/// (Preferences → Audio) that is not the main show output. Cues already
/// playing keep their outputs; the switch applies from the next cue started.
#[tauri::command]
pub fn set_always_audition(
    enabled: bool,
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<AlwaysAudition, String> {
    if enabled {
        let device = crate::machine_config::load_audition()
            .device_id
            .filter(|d| !d.is_empty())
            .ok_or("Choose an audition output in Preferences → Audio first")?;
        if state.audio_engine.routes_to_main(Some(&device)) {
            return Err(
                "The audition output is the main show output; choose a different device in Preferences → Audio"
                    .into(),
            );
        }
        crate::engine::audition::enable(device);
    } else {
        crate::engine::audition::disable();
        crate::health::clear("always-audition");
    }
    let now = current();
    let _ = app.emit("always-audition-changed", &now);
    Ok(now)
}
