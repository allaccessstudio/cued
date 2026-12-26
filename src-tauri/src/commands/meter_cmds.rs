//! Live meters for cues (QLab 5.6: meters in a cue's Levels and Trim tabs).
//!
//! The audio callback keeps each voice's peak since it was last read
//! (`VoiceInner::meter_bits`); the Inspector polls this a few dozen times a
//! second while it shows a cue's levels.

use std::collections::HashMap;

use tauri::State;
use uuid::Uuid;

use crate::state::AppState;

/// One cue's peak since the last call: linear 0…1 (and above when it clips),
/// left and right, after the cue's own level, before the main volume.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct CueMeter {
    pub peak_l: f32,
    pub peak_r: f32,
}

/// Peaks of `cue_ids` since the last call. A cue that isn't playing through
/// the audio engine (stopped, or a video cue's sound) is not in the answer.
#[tauri::command]
pub fn cue_meters(cue_ids: Vec<String>, state: State<'_, AppState>) -> HashMap<String, CueMeter> {
    let ids: Vec<Uuid> = cue_ids.iter().filter_map(|s| s.parse().ok()).collect();
    if ids.is_empty() {
        return HashMap::new();
    }
    state
        .audio_engine
        .cue_meters(&ids)
        .into_iter()
        .map(|(id, l, r)| {
            (
                id.to_string(),
                CueMeter {
                    peak_l: l,
                    peak_r: r,
                },
            )
        })
        .collect()
}
