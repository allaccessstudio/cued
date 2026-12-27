//! Tauri commands for MIDI device enumeration and test-send.

use std::sync::Arc;

use tauri::State;
use uuid::Uuid;

use crate::{
    cue::midi_cue::{send_midi_messages, MidiMessage, MidiMessageType},
    engine::midi_trigger::{self, MidiTrigger, MidiTriggerListener},
    machine_config::{self, MidiTriggerMachineConfig},
    state::AppState,
};

/// Return the names of all available MIDI output ports.
#[tauri::command]
pub fn list_midi_output_ports(_state: State<'_, AppState>) -> Vec<String> {
    match midir::MidiOutput::new("Cued-list") {
        Ok(out) => out
            .ports()
            .iter()
            .filter_map(|p| out.port_name(p).ok())
            .collect(),
        Err(e) => {
            log::warn!("MIDI: failed to enumerate output ports: {e}");
            Vec::new()
        }
    }
}

/// Send a single MIDI message immediately.  Used by the inspector Test button.
#[tauri::command]
pub fn send_midi_test(
    port_name: String,
    message_type: String,
    channel: u8,
    data1: u8,
    data2: u8,
    _state: State<'_, AppState>,
) -> Result<(), String> {
    let msg_type = match message_type.as_str() {
        "note_on" => MidiMessageType::NoteOn,
        "note_off" => MidiMessageType::NoteOff,
        "control_change" => MidiMessageType::ControlChange,
        "program_change" => MidiMessageType::ProgramChange,
        "key_pressure" => MidiMessageType::KeyPressure,
        "channel_pressure" => MidiMessageType::ChannelPressure,
        other => return Err(format!("Unknown MIDI message type: {other}")),
    };
    send_midi_messages(&[MidiMessage::voice(
        port_name, msg_type, channel, data1, data2,
    )]);
    Ok(())
}

/// Send one complete MIDI message (any type, incl. MSC / SysEx) — Inspector "Test".
#[tauri::command]
pub fn send_midi_message_test(message: MidiMessage) -> Result<(), String> {
    if message.to_bytes().is_empty() {
        return Err("message has no valid bytes (check the SysEx hex)".into());
    }
    send_midi_messages(&[message]);
    Ok(())
}

// ---------------------------------------------------------------------------
// Per-cue MIDI triggers
// ---------------------------------------------------------------------------

/// Names of the MIDI **input** ports on this machine (trigger source picker).
#[tauri::command]
pub fn list_midi_input_ports() -> Vec<String> {
    midi_trigger::list_midi_input_ports()
}

/// The machine's MIDI-trigger settings (enabled + input port).
#[tauri::command]
pub fn get_midi_trigger_config() -> MidiTriggerMachineConfig {
    machine_config::load_midi_trigger_config()
}

/// Persist the MIDI-trigger settings and hot-apply them: start, stop or
/// re-open the listener so a port change takes effect without a restart.
#[tauri::command]
pub fn set_midi_trigger_config(
    config: MidiTriggerMachineConfig,
    state: State<'_, AppState>,
) -> Result<(), String> {
    machine_config::save_midi_trigger_config(&config).map_err(|e| e.to_string())?;
    let mut slot = state.midi_listener.lock().map_err(|e| e.to_string())?;
    // The listener owns its connection for its whole life, so a port change is
    // a fresh listener rather than a reconfiguration.
    *slot = config.enabled.then(|| {
        Arc::new(MidiTriggerListener::with_mmc(
            config.port.clone(),
            config.mmc_device(),
        ))
    });
    Ok(())
}

/// The MIDI trigger bound to a cue, if any.
#[tauri::command]
pub fn get_cue_midi_trigger(
    cue_id: String,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Option<MidiTrigger> {
    let slot = state.slot(&window);
    let id: Uuid = cue_id.parse().ok()?;
    let ws = slot.workspace.lock().ok()?;
    ws.active_cue_list()?.midi_triggers.get(&id).copied()
}

/// Bind (or, with `trigger: null`, unbind) a MIDI trigger on a cue.
#[tauri::command]
pub fn set_cue_midi_trigger(
    cue_id: String,
    trigger: Option<MidiTrigger>,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let id: Uuid = cue_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    ws.mark_modified();
    let cue_list = ws.active_cue_list_mut().ok_or("No active cue list")?;
    match trigger {
        Some(t) => {
            cue_list.midi_triggers.insert(id, t);
        }
        None => {
            cue_list.midi_triggers.remove(&id);
        }
    }
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// Per-cue hotkey triggers (matched in the UI, stored on the Cue List)
// ---------------------------------------------------------------------------

/// The hotkey bound to a cue in the active Cue List, if any.
#[tauri::command]
pub fn get_cue_hotkey(
    cue_id: String,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Option<String> {
    let slot = state.slot(&window);
    let id: Uuid = cue_id.parse().ok()?;
    let ws = slot.workspace.lock().ok()?;
    ws.active_cue_list()?.hotkey_triggers.get(&id).cloned()
}

/// Bind (or, with `key: null` / empty, unbind) a hotkey on a cue.
#[tauri::command]
pub fn set_cue_hotkey(
    cue_id: String,
    key: Option<String>,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let id: Uuid = cue_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    ws.mark_modified();
    let cue_list = ws.active_cue_list_mut().ok_or("No active cue list")?;
    match key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty()) {
        Some(k) => {
            cue_list.hotkey_triggers.insert(id, k);
        }
        None => {
            cue_list.hotkey_triggers.remove(&id);
        }
    }
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    Ok(())
}

/// Every hotkey in the active Cue List, for the UI's key handler. Triggers
/// left behind by deleted cues are omitted.
#[tauri::command]
pub fn list_hotkey_triggers(
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Vec<serde_json::Value> {
    let slot = state.slot(&window);
    let Ok(ws) = slot.workspace.lock() else {
        return Vec::new();
    };
    let Some(list) = ws.active_cue_list() else {
        return Vec::new();
    };
    list.hotkey_triggers
        .iter()
        .filter(|(id, _)| list.get_recursive(id).is_some())
        .map(|(id, key)| serde_json::json!({ "cue_id": id.to_string(), "key": key }))
        .collect()
}

// ---------------------------------------------------------------------------
// Flagged cues
// ---------------------------------------------------------------------------

/// Ids of the flagged cues in the active Cue List.
#[tauri::command]
pub fn list_flagged_cues(state: State<'_, AppState>, window: tauri::WebviewWindow) -> Vec<String> {
    let slot = state.slot(&window);
    slot.workspace
        .lock()
        .ok()
        .and_then(|ws| {
            ws.active_cue_list()
                .map(|l| l.flagged.iter().map(|id| id.to_string()).collect())
        })
        .unwrap_or_default()
}

/// Flag or unflag cues in the active Cue List.
#[tauri::command]
pub fn set_cues_flagged(
    cue_ids: Vec<String>,
    flagged: bool,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    ws.mark_modified();
    let list = ws.active_cue_list_mut().ok_or("No active cue list")?;
    for id in cue_ids.iter().filter_map(|s| s.parse::<Uuid>().ok()) {
        if flagged {
            list.flagged.insert(id);
        } else {
            list.flagged.remove(&id);
        }
    }
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// Per-cue wall-clock triggers (matched in the event loop)
// ---------------------------------------------------------------------------

/// The wall-clock trigger on a cue in the active Cue List, if any.
#[tauri::command]
pub fn get_cue_wallclock_trigger(
    cue_id: String,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Option<crate::show::wallclock::WallClockTrigger> {
    let slot = state.slot(&window);
    let id: Uuid = cue_id.parse().ok()?;
    let ws = slot.workspace.lock().ok()?;
    ws.active_cue_list()?.wallclock_triggers.get(&id).copied()
}

/// Set (or, with `trigger: null`, remove) a cue's wall-clock trigger.
#[tauri::command]
pub fn set_cue_wallclock_trigger(
    cue_id: String,
    trigger: Option<crate::show::wallclock::WallClockTrigger>,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let id: Uuid = cue_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    ws.mark_modified();
    let cue_list = ws.active_cue_list_mut().ok_or("No active cue list")?;
    match trigger {
        Some(mut t) => {
            t.seconds = t.seconds.min(86_399);
            t.days &= crate::show::wallclock::EVERY_DAY;
            cue_list.wallclock_triggers.insert(id, t);
        }
        None => {
            cue_list.wallclock_triggers.remove(&id);
        }
    }
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    Ok(())
}

/// MIDI learn: the most recent message the listener saw, as a ready-made
/// trigger. Returns `None` until something arrives, so the UI can poll while
/// the operator presses the key they want.
#[tauri::command]
pub fn learn_midi_trigger(state: State<'_, AppState>) -> Option<MidiTrigger> {
    let slot = state.midi_listener.lock().ok()?;
    let listener = slot.as_ref()?;
    MidiTrigger::from_message(&listener.last_message()?)
}

/// Forget the last received message so a Learn starts from a clean slate.
#[tauri::command]
pub fn clear_midi_learn(state: State<'_, AppState>) -> Result<(), String> {
    let slot = state.midi_listener.lock().map_err(|e| e.to_string())?;
    if let Some(listener) = slot.as_ref() {
        listener.clear_last_message();
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Per-cue sound-level triggers (matched in the event loop)
// ---------------------------------------------------------------------------

/// The sound-level trigger on a cue in the active Cue List, if any.
#[tauri::command]
pub fn get_cue_level_trigger(
    cue_id: String,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Option<crate::show::level_trigger::LevelTrigger> {
    let slot = state.slot(&window);
    let id: Uuid = cue_id.parse().ok()?;
    let ws = slot.workspace.lock().ok()?;
    ws.active_cue_list()?.level_triggers.get(&id).copied()
}

/// Set (or, with `trigger: null`, remove) a cue's sound-level trigger.
#[tauri::command]
pub fn set_cue_level_trigger(
    cue_id: String,
    trigger: Option<crate::show::level_trigger::LevelTrigger>,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let id: Uuid = cue_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    ws.mark_modified();
    let cue_list = ws.active_cue_list_mut().ok_or("No active cue list")?;
    match trigger {
        Some(t) => {
            cue_list.level_triggers.insert(id, t.sanitized());
            // A changed trigger starts armed.
            cue_list.level_gates.remove(&id);
        }
        None => {
            cue_list.level_triggers.remove(&id);
            cue_list.level_gates.remove(&id);
        }
    }
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    Ok(())
}

/// Whether the input device of `input_patch_id` couldn't be opened for
/// listening (shown on the Triggers tab).
#[tauri::command]
pub fn level_trigger_input_unavailable(
    input_patch_id: String,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> bool {
    let slot = state.slot(&window);
    let Ok(id) = input_patch_id.parse::<Uuid>() else {
        return false;
    };
    let Ok(ws) = slot.workspace.lock() else {
        return false;
    };
    ws.input_patches
        .iter()
        .find(|p| p.id == id)
        .is_some_and(|p| crate::engine::level_monitor::is_unavailable(&p.device_id))
}

// ---------------------------------------------------------------------------
// Bars and beats: the active Cue List's tempo grid, and cues that start on it
// ---------------------------------------------------------------------------

/// What the Triggers tab shows for "Start on the beat".
#[derive(serde::Serialize)]
pub struct BeatSettings {
    /// The cue's quantize, if any.
    pub quantize: Option<crate::show::tempo::Quantize>,
    /// The list's tempo grid, if any.
    pub tempo: Option<crate::show::tempo::TempoGrid>,
    /// Whether the grid is running (its anchor cue is playing).
    pub running: bool,
}

/// A cue's "start on the beat" setting and its Cue List's tempo.
#[tauri::command]
pub fn get_cue_beat_settings(
    cue_id: String,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Option<BeatSettings> {
    let slot = state.slot(&window);
    let id: Uuid = cue_id.parse().ok()?;
    let ws = slot.workspace.lock().ok()?;
    let cl = ws.active_cue_list()?;
    Some(BeatSettings {
        quantize: cl.quantize.get(&id).copied(),
        tempo: cl.tempo,
        running: cl.tempo_anchor.is_some(),
    })
}

/// Set (or clear) a cue's "start on the next beat / bar".
#[tauri::command]
pub fn set_cue_quantize(
    cue_id: String,
    quantize: Option<crate::show::tempo::Quantize>,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let id: Uuid = cue_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    ws.mark_modified();
    let cl = ws.active_cue_list_mut().ok_or("No active cue list")?;
    match quantize {
        Some(q) => {
            cl.quantize.insert(id, q);
        }
        None => {
            cl.quantize.remove(&id);
            cl.pending_quantized.retain(|&(c, _)| c != id);
        }
    }
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    Ok(())
}

/// Set (or clear) the active Cue List's tempo grid.
#[tauri::command]
pub fn set_cue_list_tempo(
    tempo: Option<crate::show::tempo::TempoGrid>,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    ws.mark_modified();
    let cl = ws.active_cue_list_mut().ok_or("No active cue list")?;
    let anchor_changed = cl.tempo.map(|t| t.anchor_cue) != tempo.map(|t| t.anchor_cue);
    cl.tempo = tempo.map(|t| t.sanitized());
    if anchor_changed || cl.tempo.is_none() {
        cl.tempo_anchor = None;
    }
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    Ok(())
}
