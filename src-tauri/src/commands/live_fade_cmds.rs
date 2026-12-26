//! Live fade preview (QLab's "Live fade preview"): while a Fade cue's levels
//! are being edited and its targets are playing, the targets jump to the
//! levels being set, so the operator hears and sees the result before GO.
//!
//! It only sets the playing voices' level, pan and opacity — exactly what the
//! fade itself drives — and touches no cue state. The Fade still starts from
//! whatever the voices are at when it is fired (it reads them from the
//! engines at GO), so a previewed level carries straight into the real fade.

use tauri::State;
use uuid::Uuid;

use crate::cue::types::db_to_linear;
use crate::state::AppState;

/// The levels a Fade cue sets, read from its saved form.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveLevels {
    /// Cues the Fade acts on.
    pub targets: Vec<Uuid>,
    /// Linear gain, or None for a pan-only / picture-only fade.
    pub gain: Option<f32>,
    /// Pan −1…+1, or None when the fade leaves pan alone.
    pub pan: Option<f32>,
    /// Layer opacity 0…1, or None when the fade leaves the picture alone.
    pub opacity: Option<f32>,
}

/// Read a Fade cue's levels from its JSON. None if it isn't a Fade cue.
pub fn live_levels(json: &serde_json::Value) -> Option<LiveLevels> {
    json.get("target_volume_db")?;
    let targets = json
        .get("target_cue_ids")?
        .as_array()?
        .iter()
        .filter_map(|v| v.as_str()?.parse().ok())
        .collect();
    let flag = |k: &str| json.get(k).and_then(|v| v.as_bool()).unwrap_or(true);
    let gain = flag("fade_volume")
        .then(|| json.get("target_volume_db").and_then(|v| v.as_f64()))
        .flatten()
        .map(|db| db_to_linear(db) as f32);
    let pan = json
        .get("target_pan")
        .and_then(|v| v.as_f64())
        .map(|p| (p as f32).clamp(-1.0, 1.0));
    let opacity = flag("fade_opacity")
        .then(|| json.get("target_brightness_pct").and_then(|v| v.as_f64()))
        .flatten()
        .map(|pct| (pct / 100.0).clamp(0.0, 1.0) as f32);
    Some(LiveLevels {
        targets,
        gain,
        pan,
        opacity,
    })
}

/// Apply a Fade cue's levels to its playing targets now. Returns how many
/// voices changed (0 when none of its targets is playing).
#[tauri::command]
pub fn live_fade_preview(
    cue_id: String,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<u32, String> {
    let slot = state.slot(&window);
    let id: Uuid = cue_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let list = ws.active_cue_list().ok_or("No active cue list")?;
    let fade = list.get_recursive(&id).ok_or("Cue not found")?;
    let Some(levels) = live_levels(&fade.serialize()) else {
        return Err("Not a Fade cue".into());
    };
    let ctx = super::transport_cmds::make_context_ws(&state, &ws, 0);
    let mut changed = 0u32;
    for target_id in &levels.targets {
        let Some(target) = list.get_recursive(target_id) else {
            continue;
        };
        if !(target.is_running() || target.is_paused()) {
            continue;
        }
        let pictures = target.visual_voice_ids();
        for voice in crate::show::crossfade::audio_voices_of(target, &ctx, &pictures) {
            if let Some(g) = levels.gain {
                let _ = state.audio_engine.set_voice_gain(voice, g);
            }
            if let Some(p) = levels.pan {
                let _ = state.audio_engine.set_voice_pan(voice, p);
            }
            changed += 1;
        }
        if let Some(o) = levels.opacity {
            for voice in pictures {
                state.output_engine.set_voice_opacity(voice, o);
                changed += 1;
            }
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_levels() {
        let t = Uuid::new_v4();
        let l = live_levels(&json!({
            "target_cue_ids": [t.to_string()], "target_volume_db": 0.0,
            "fade_volume": true, "target_pan": 0.5, "target_brightness_pct": 50.0,
            "fade_opacity": true,
        }))
        .unwrap();
        assert_eq!(l.targets, vec![t]);
        assert!((l.gain.unwrap() - 1.0).abs() < 1e-6);
        assert_eq!(l.pan, Some(0.5));
        assert_eq!(l.opacity, Some(0.5));
    }

    #[test]
    fn respects_what_the_fade_leaves_alone() {
        let l = live_levels(&json!({
            "target_cue_ids": [], "target_volume_db": -6.0, "fade_volume": false,
            "target_pan": null, "target_brightness_pct": 0.0, "fade_opacity": false,
        }))
        .unwrap();
        assert_eq!((l.gain, l.pan, l.opacity), (None, None, None));
    }

    #[test]
    fn silence_below_minus_60() {
        let l = live_levels(&json!({ "target_cue_ids": [], "target_volume_db": -80.0 })).unwrap();
        assert_eq!(l.gain, Some(0.0));
    }

    #[test]
    fn not_a_fade_cue() {
        assert!(live_levels(&json!({ "name": "Audio" })).is_none());
    }
}
