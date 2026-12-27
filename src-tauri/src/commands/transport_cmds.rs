//! Tauri commands for transport control (GO, STOP, PAUSE, RESUME).

use std::sync::atomic::Ordering;

use tauri::{Emitter, State};

use crate::{
    cue::{
        context::{CueContext, CueEvent},
        types::CueType,
    },
    show::transport::Transport,
    state::AppState,
};

// ---------------------------------------------------------------------------
// Shared helper
// ---------------------------------------------------------------------------

/// Build a [`CueContext`] wired to both engines, with a snapshot of the
/// workspace's Output Patch table and current audio device so cues can
/// resolve their patch and route video audio at GO time.
///
/// `stop_fade_ms` comes from `ws.preferences.audio.default_fade_out_ms` and
/// is used by [`AudioCue::stop`] when no per-cue fade-out spec is set.
///
/// Note: when the caller already holds the workspace lock, the `try_lock`
/// below fails and the context falls back to empty patch tables — fine for
/// stop paths, which only need the engines and `stop_fade_ms`.
/// A context with the workspace's patch tables, for callers that already hold
/// the workspace lock (where [`make_context`]'s `try_lock` would fail and
/// leave a Network or Light cue with no patches to send to).
pub(super) fn make_context_ws(
    state: &AppState,
    ws: &crate::show::workspace::Workspace,
    stop_fade_ms: u32,
) -> CueContext {
    let (tx, _rx) = crossbeam_channel::unbounded::<CueEvent>();
    CueContext::new(
        state.audio_engine.clone(),
        state.output_engine.clone(),
        tx,
        stop_fade_ms,
        ws.output_patches.clone(),
        ws.default_output_patch_id,
        ws.osc_patches.clone(),
        state.dmx_engine.clone(),
        ws.fixtures.clone(),
        ws.fixture_groups.clone(),
        ws.input_patches.clone(),
        ws.preferences.audio.audio_buffer_size,
    )
}

pub(super) fn make_context(
    state: &AppState,
    slot: &crate::state::WorkspaceSlot,
    stop_fade_ms: u32,
) -> CueContext {
    let (tx, _rx) = crossbeam_channel::unbounded::<CueEvent>();
    let (
        patches,
        default_patch_id,
        osc_patches,
        fixtures,
        groups,
        input_patches,
        audio_buffer_size,
    ) = slot
        .workspace
        .try_lock()
        .map(|ws| {
            (
                ws.output_patches.clone(),
                ws.default_output_patch_id,
                ws.osc_patches.clone(),
                ws.fixtures.clone(),
                ws.fixture_groups.clone(),
                ws.input_patches.clone(),
                ws.preferences.audio.audio_buffer_size,
            )
        })
        .unwrap_or_else(|_| {
            (
                Vec::new(),
                None,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                256,
            )
        });
    CueContext::new(
        state.audio_engine.clone(),
        state.output_engine.clone(),
        tx,
        stop_fade_ms,
        patches,
        default_patch_id,
        osc_patches,
        state.dmx_engine.clone(),
        fixtures,
        groups,
        input_patches,
        audio_buffer_size,
    )
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

/// "Cue 3 “Intro”" (or "Cue 3" / "The cue") for operator messages.
fn cue_label(number: &str, name: &str) -> String {
    match (number.trim(), name.trim()) {
        ("", "") => "The cue".to_string(),
        (n, "") => format!("Cue {n}"),
        ("", m) => format!("“{m}”"),
        (n, m) => format!("Cue {n} “{m}”"),
    }
}

/// Trigger the cue at the Playhead.
///
/// Audio files must already be decoded (pre-loaded) before GO is called.
/// Decoding is triggered automatically when a workspace is loaded or when a
/// file is assigned to a cue.  GO never decodes — if an Audio Cue is still
/// loading it is skipped (with a `transport-notice` event explaining why) so
/// the command always returns instantly.
/// Video Cues stream directly from disk and are never skipped.
/// Record Cue Sequence: start recording GOs.
#[tauri::command]
pub fn start_sequence_recording(app_handle: tauri::AppHandle) {
    crate::show::recorder::start();
    log::info!("Record Cue Sequence: recording");
    let _ = app_handle.emit(
        "sequence-recording",
        serde_json::json!({ "recording": true, "count": 0 }),
    );
}

/// Record Cue Sequence: stop. With `keep`, add a Group that replays the
/// recorded GOs to the end of the active cue list and return its id.
#[tauri::command]
pub fn stop_sequence_recording(
    keep: bool,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<Option<String>, String> {
    let slot = state.slot(&window);
    let group = crate::show::recorder::stop(keep);
    let _ = app_handle.emit(
        "sequence-recording",
        serde_json::json!({ "recording": false, "count": null }),
    );
    use crate::cue::traits::Cue;
    let Some(mut group) = group else {
        return Ok(None);
    };
    super::undo_cmds::push_current_snapshot(&slot)?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let list = ws.active_cue_list_mut().ok_or("No active cue list")?;
    group.set_number(list.new_cue_number());
    let id = group.id();
    list.push(Box::new(group));
    ws.mark_modified();
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    log::info!("Record Cue Sequence: added group {id}");
    Ok(Some(id.to_string()))
}

/// Record Cue Sequence: note a GO that fired `fired` and tell the UI.
pub(crate) fn note_recorded_go(
    fired: crate::cue::types::CueId,
    cue_list: &crate::show::cue_list::CueList,
    app_handle: &tauri::AppHandle,
) {
    use crate::show::recorder;
    if !recorder::is_recording() {
        return;
    }
    let number = cue_list
        .get_recursive(&fired)
        .and_then(|c| c.number().map(str::to_string));
    recorder::note_go(fired, number);
    let _ = app_handle.emit(
        "sequence-recording",
        serde_json::json!({ "recording": true, "count": recorder::count() }),
    );
}

#[tauri::command]
pub fn go(
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    // A backup following its main runs the main's GOs, not its own.
    if !crate::sync::local_go_allowed() {
        log::info!("[sync] GO ignored: this backup is following its main");
        return Ok(());
    }
    // Double-GO protection: silently ignore a second GO that arrives within
    // `double_go_protection_ms` of the previous one (default 500 ms).
    // This catches duplicate UDP packets from OSC controllers and accidental
    // rapid double-presses without affecting intentional fast GOs.
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let protection_ms = ws.preferences.general.double_go_protection_ms as u64;
    if protection_ms > 0 {
        let last = slot.last_go_at.load(Ordering::Relaxed);
        if now_ms.saturating_sub(last) < protection_ms {
            return Ok(());
        }
    }
    slot.last_go_at.store(now_ms, Ordering::Relaxed);

    let stop_fade_ms = ws.preferences.audio.default_fade_out_ms;

    let (tx, _rx) = crossbeam_channel::unbounded::<CueEvent>();
    let context = CueContext::new(
        state.audio_engine.clone(),
        state.output_engine.clone(),
        tx,
        stop_fade_ms,
        ws.output_patches.clone(),
        ws.default_output_patch_id,
        ws.osc_patches.clone(),
        state.dmx_engine.clone(),
        ws.fixtures.clone(),
        ws.fixture_groups.clone(),
        ws.input_patches.clone(),
        ws.preferences.audio.audio_buffer_size,
    );
    let mut transport = Transport::new(context);

    let cue_list = ws.active_cue_list_mut().ok_or("No active cue list")?;

    // If the Audio Cue at the playhead has no decoded samples yet (still
    // loading), skip silently.  Video Cues are exempt — they stream directly
    // from disk and need no pre-loading step.
    // NOTE: use file_duration() (raw decoded length) rather than duration()
    // to avoid blocking infinite-loop cues (loop_count = u32::MAX makes
    // duration() return None even when the file is fully decoded).
    if let Some(cue) = cue_list.playhead_cue() {
        if cue.cue_type() == CueType::Audio
            && cue.file_duration().is_none()
            && cue
                .serialize()
                .get("file_path")
                .and_then(|v| v.as_str())
                .map(|s| !s.is_empty())
                .unwrap_or(false)
        {
            // Never a silent GO: tell the operator why nothing happened.
            let label = cue_label(cue.number().unwrap_or(""), cue.name());
            log::info!("[transport] GO held: {label} is still loading");
            let _ = app_handle.emit(
                "transport-notice",
                serde_json::json!({
                    "message": format!("{label} is still loading — press GO again in a moment."),
                }),
            );
            return Ok(());
        }
    }

    // On the beat: a cue set to start on the next beat or bar waits for it
    // (the event loop GOs it then — `show::tempo`).
    if let Some((ph, label)) = cue_list
        .playhead_cue()
        .map(|c| (c.id(), cue_label(c.number().unwrap_or(""), c.name())))
    {
        let now = std::time::Instant::now();
        if let Some(due) = crate::show::tempo::quantized_go(cue_list, ph, now) {
            if !cue_list.pending_quantized.iter().any(|&(id, _)| id == ph) {
                cue_list.pending_quantized.push((ph, due));
                let what = match cue_list.quantize.get(&ph) {
                    Some(crate::show::tempo::Quantize::Beat) => "beat",
                    _ => "bar",
                };
                let _ = app_handle.emit(
                    "transport-notice",
                    serde_json::json!({ "message": format!("{label} starts on the next {what}.") }),
                );
            }
            return Ok(());
        }
    }

    let result = transport.go(cue_list).map_err(|e| e.to_string())?;
    if let Some(&fired) = result.triggered.first() {
        note_recorded_go(fired, cue_list, &app_handle);
        crate::sync::publish_for(
            &state.workspaces,
            &slot,
            crate::sync::protocol::TransportEvent::GoCue {
                list_id: cue_list.id,
                cue_id: fired,
            },
        );
    }

    // Emit state changes for cues stopped by a Stop Cue action.
    for id in &result.stopped {
        crate::state::workspaces::emit_to_slot(
            &app_handle,
            &slot,
            "cue-state-changed",
            serde_json::json!({
                "cue_id": id,
                "old_state": "running",
                "new_state": "standby",
            }),
        );
    }

    // Emit state changes for chained cues (skip the primary — the frontend
    // already shows it as triggered via playhead-moved + cue-list-refresh).
    if let Some(&fired) = result.triggered.first() {
        crate::state::workspaces::log_cue_started(&app_handle, &slot, fired);
    }
    for &id in result.triggered.iter().skip(1) {
        crate::state::workspaces::emit_to_slot(
            &app_handle,
            &slot,
            "cue-state-changed",
            serde_json::json!({
                "cue_id": id,
                "old_state": "standby",
                "new_state": state_label(cue_list, &id),
            }),
        );
    }

    // Always emit — even when playhead_cue_id is None (cue was last in list).
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "playhead-moved",
        serde_json::json!({
            "cue_id": cue_list.playhead_cue_id.map(|u| u.to_string())
        }),
    );
    // Refresh the cue list so the frontend sees updated group inner-playhead state.
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "cue-list-refresh",
        serde_json::json!({}),
    );
    Ok(())
}

/// Trigger a specific cue by ID (used in Cart Mode).
///
/// Parks the Playhead on the given cue and fires it via the normal GO path.
/// Auto-Continue / Auto-Follow chains still work. The same loading guard as
/// `go` applies to Audio Cues whose file is still being decoded.
#[tauri::command]
pub fn go_cue(
    cue_id: String,
    app_handle: tauri::AppHandle,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    fire_cue(cue_id, app_handle, state, &slot, false)
}

/// Start a specific cue and leave the Playhead where it is — QLab's
/// `/cue/{number}/start`, as opposed to `go_cue` (GO from that cue).
#[tauri::command]
pub fn start_cue(
    cue_id: String,
    app_handle: tauri::AppHandle,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    fire_cue(cue_id, app_handle, state, &slot, true)
}

fn fire_cue(
    cue_id: String,
    app_handle: tauri::AppHandle,
    state: State<'_, AppState>,
    slot: &crate::state::WorkspaceSlot,
    keep_playhead: bool,
) -> Result<(), String> {
    if !crate::sync::local_go_allowed() {
        log::info!("[sync] GO ignored: this backup is following its main");
        return Ok(());
    }
    let id: uuid::Uuid = cue_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let stop_fade_ms = ws.preferences.audio.default_fade_out_ms;
    let context = make_context_ws(&state, &ws, stop_fade_ms);
    let mut transport = Transport::new(context);
    let cue_list = ws.active_cue_list_mut().ok_or("No active cue list")?;

    if let Some(cue) = cue_list.get_recursive(&id) {
        if cue.cue_type() == CueType::Audio
            && cue.file_duration().is_none()
            && cue
                .serialize()
                .get("file_path")
                .and_then(|v| v.as_str())
                .map(|s| !s.is_empty())
                .unwrap_or(false)
        {
            return Ok(());
        }
    }

    let playhead_before = cue_list.playhead_cue_id;
    let result = transport
        .go_by_id(cue_list, &id)
        .map_err(|e| e.to_string())?;
    crate::sync::publish_for(
        &state.workspaces,
        slot,
        crate::sync::protocol::TransportEvent::GoCue {
            list_id: cue_list.id,
            cue_id: id,
        },
    );
    if keep_playhead && cue_list.playhead_cue_id != playhead_before {
        // Put it back (backups too: they move theirs on GoCue).
        if cue_list.set_playhead(playhead_before).is_ok() {
            crate::sync::publish_for(
                &state.workspaces,
                slot,
                crate::sync::protocol::TransportEvent::Playhead {
                    list_id: cue_list.id,
                    cue_id: playhead_before,
                },
            );
        }
    }

    for stopped_id in &result.stopped {
        crate::state::workspaces::emit_to_slot(
            &app_handle,
            slot,
            "cue-state-changed",
            serde_json::json!({
                "cue_id": stopped_id,
                "old_state": "running",
                "new_state": "standby",
            }),
        );
    }
    if let Some(&fired) = result.triggered.first() {
        crate::state::workspaces::log_cue_started(&app_handle, slot, fired);
    }
    for &triggered_id in result.triggered.iter().skip(1) {
        crate::state::workspaces::emit_to_slot(
            &app_handle,
            slot,
            "cue-state-changed",
            serde_json::json!({
                "cue_id": triggered_id,
                "old_state": "standby",
                "new_state": state_label(cue_list, &triggered_id),
            }),
        );
    }
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        slot,
        "playhead-moved",
        serde_json::json!({
            "cue_id": cue_list.playhead_cue_id.map(|u| u.to_string())
        }),
    );
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        slot,
        "cue-list-refresh",
        serde_json::json!({}),
    );
    Ok(())
}

/// Stop all running cues with a soft fade-out.
#[tauri::command]
pub fn stop_all(
    app_handle: tauri::AppHandle,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    crate::sync::publish_for(
        &state.workspaces,
        &slot,
        crate::sync::protocol::TransportEvent::StopAll,
    );
    crate::state::workspaces::log_show_event(
        &app_handle,
        &slot,
        crate::show::show_log::ShowEvent::StopAll,
    );
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let stop_fade_ms = ws.preferences.audio.default_fade_out_ms;
    let context = make_context(&state, &slot, stop_fade_ms);
    let mut transport = Transport::new(context);
    // Stop All must reach every cue list, not just the one on screen — a cue
    // list tab is a UI concept, cues in a non-active list keep playing in the
    // background and a global "Stop" button has to silence them too.
    let mut stopping: Vec<_> = Vec::new();
    for cue_list in ws.cue_lists.iter_mut() {
        stopping.extend(
            cue_list
                .cues
                .iter()
                .filter(|c| c.is_running() || c.is_paused())
                .map(|c| c.id()),
        );
        transport.stop_all(cue_list).map_err(|e| e.to_string())?;
    }
    for id in stopping {
        crate::state::workspaces::emit_to_slot(
            &app_handle,
            &slot,
            "cue-state-changed",
            serde_json::json!({
                "cue_id": id,
                "old_state": "running",
                "new_state": "standby",
            }),
        );
    }
    Ok(())
}

/// Hard-stop all running cues (immediate cut, no fades).
#[tauri::command]
pub fn hard_stop_all(
    app_handle: tauri::AppHandle,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let _ = window; // Panic is machine-wide: see below.
    crate::sync::publish(crate::sync::protocol::TransportEvent::HardStopAll);
    // Panic cuts everything the engines are outputting (the backstop in
    // `Transport::hard_stop_all`), so it stops every open workspace's cues —
    // otherwise another workspace's cues would show RUNNING with their sound
    // gone. It is the emergency button; Stop All stays per workspace.
    for slot in state.workspaces.all() {
        crate::state::workspaces::log_show_event(
            &app_handle,
            &slot,
            crate::show::show_log::ShowEvent::Panic,
        );
        let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
        let stop_fade_ms = ws.preferences.audio.default_fade_out_ms;
        let context = make_context(&state, &slot, stop_fade_ms);
        let mut transport = Transport::new(context);
        // See stop_all: cover every cue list, not just the active one.
        let mut stopping: Vec<_> = Vec::new();
        for cue_list in ws.cue_lists.iter_mut() {
            stopping.extend(
                cue_list
                    .cues
                    .iter()
                    .filter(|c| c.is_running() || c.is_paused())
                    .map(|c| c.id()),
            );
            transport
                .hard_stop_all(cue_list)
                .map_err(|e| e.to_string())?;
        }
        drop(ws);
        for id in stopping {
            crate::state::workspaces::emit_to_slot(
                &app_handle,
                &slot,
                "cue-state-changed",
                serde_json::json!({
                    "cue_id": id,
                    "old_state": "running",
                    "new_state": "standby",
                }),
            );
        }
    }
    Ok(())
}

/// Stop a specific cue with a soft fade-out.
#[tauri::command]
pub fn stop_cue(
    cue_id: String,
    app_handle: tauri::AppHandle,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    if let Ok(id) = cue_id.parse() {
        crate::sync::publish_for(
            &state.workspaces,
            &slot,
            crate::sync::protocol::TransportEvent::StopCue { cue_id: id },
        );
    }
    let id: uuid::Uuid = cue_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let stop_fade_ms = ws.preferences.audio.default_fade_out_ms;
    let context = make_context(&state, &slot, stop_fade_ms);
    let mut transport = Transport::new(context);
    let cue_list = ws.active_cue_list_mut().ok_or("No active cue list")?;
    transport
        .stop_cue(cue_list, &id)
        .map_err(|e| e.to_string())?;
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "cue-state-changed",
        serde_json::json!({
            "cue_id": cue_id,
            "old_state": "running",
            "new_state": "standby",
        }),
    );
    // A group's children changed state too, and they get no event of their
    // own: resync the list so the Active Cues panel doesn't freeze on them.
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "cue-list-refresh",
        serde_json::json!({}),
    );
    Ok(())
}

/// Stop a specific cue immediately, without a fade (QLab `hardStop`).
#[tauri::command]
pub fn hard_stop_cue(
    cue_id: String,
    app_handle: tauri::AppHandle,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let id: uuid::Uuid = cue_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    // Backups have no hard-stop-one-cue message; they stop it (with the
    // usual short fade), which keeps them in step.
    crate::sync::publish_for(
        &state.workspaces,
        &slot,
        crate::sync::protocol::TransportEvent::StopCue { cue_id: id },
    );
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let context = make_context(&state, &slot, 0);
    let mut transport = Transport::new(context);
    let cue_list = ws.active_cue_list_mut().ok_or("No active cue list")?;
    transport
        .hard_stop_cue(cue_list, &id)
        .map_err(|e| e.to_string())?;
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "cue-state-changed",
        serde_json::json!({
            "cue_id": cue_id,
            "old_state": "running",
            "new_state": "standby",
        }),
    );
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "cue-list-refresh",
        serde_json::json!({}),
    );
    Ok(())
}

/// Pause a specific cue.
#[tauri::command]
pub fn pause_cue(
    cue_id: String,
    app_handle: tauri::AppHandle,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    if let Ok(id) = cue_id.parse() {
        crate::sync::publish_for(
            &state.workspaces,
            &slot,
            crate::sync::protocol::TransportEvent::PauseCue { cue_id: id },
        );
    }
    let id: uuid::Uuid = cue_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let stop_fade_ms = ws.preferences.audio.default_fade_out_ms;
    let context = make_context(&state, &slot, stop_fade_ms);
    let mut transport = Transport::new(context);
    let cue_list = ws.active_cue_list_mut().ok_or("No active cue list")?;
    transport
        .pause_cue(cue_list, &id)
        .map_err(|e| e.to_string())?;
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "cue-state-changed",
        serde_json::json!({
            "cue_id": cue_id,
            "old_state": "running",
            "new_state": "paused",
        }),
    );
    // A group's children changed state too, and they get no event of their
    // own: resync the list so the Active Cues panel doesn't freeze on them.
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "cue-list-refresh",
        serde_json::json!({}),
    );
    Ok(())
}

/// Set the master output gain from a dB value.
///
/// The gain is applied atomically in the audio callback without any lock.
/// Values ≤ −60 dB are treated as silence (gain = 0.0).
#[tauri::command]
pub fn set_master_volume(db: f32, state: State<'_, AppState>) -> Result<(), String> {
    let gain = if db <= -60.0 {
        0.0_f32
    } else {
        10_f32.powf(db / 20.0)
    };
    state.audio_engine.set_master_gain(gain);
    Ok(())
}

/// Resume a paused cue.
#[tauri::command]
pub fn resume_cue(
    cue_id: String,
    app_handle: tauri::AppHandle,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    if let Ok(id) = cue_id.parse() {
        crate::sync::publish_for(
            &state.workspaces,
            &slot,
            crate::sync::protocol::TransportEvent::ResumeCue { cue_id: id },
        );
    }
    let id: uuid::Uuid = cue_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let stop_fade_ms = ws.preferences.audio.default_fade_out_ms;
    let context = make_context_ws(&state, &ws, stop_fade_ms);
    let mut transport = Transport::new(context);
    let cue_list = ws.active_cue_list_mut().ok_or("No active cue list")?;
    transport
        .resume_cue(cue_list, &id)
        .map_err(|e| e.to_string())?;
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "cue-state-changed",
        serde_json::json!({
            "cue_id": cue_id,
            "old_state": "paused",
            "new_state": "running",
        }),
    );
    // A group's children changed state too, and they get no event of their
    // own: resync the list so the Active Cues panel doesn't freeze on them.
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "cue-list-refresh",
        serde_json::json!({}),
    );
    Ok(())
}

/// Seek a running or paused cue to `position_ms` from its action start.
///
/// No-op for non-seekable cue types (Memo, Stop, …).  Does not change the
/// cue's [`CueState`] — the cue keeps running or stays paused at the new
/// position.
#[tauri::command]
pub fn seek_cue(
    cue_id: String,
    position_ms: u64,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let id: uuid::Uuid = cue_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let stop_fade_ms = ws.preferences.audio.default_fade_out_ms;
    let context = make_context_ws(&state, &ws, stop_fade_ms);
    let cue_list = ws.active_cue_list_mut().ok_or("No active cue list")?;
    if let Some(cue) = cue_list.get_mut_recursive(&id) {
        cue.seek(position_ms, &context);
    }
    Ok(())
}

/// Load to Time (QLab): start a cue, pause it in the same step and move it to
/// `position_ms` — it waits there, paused, and Resume plays from that point.
/// Everything happens under one workspace lock, so the start, pause and seek
/// reach the audio engine back to back. For rehearsing from mid-cue.
#[tauri::command]
pub fn load_cue_to_time(
    cue_id: String,
    position_ms: u64,
    app_handle: tauri::AppHandle,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    if !crate::sync::local_go_allowed() {
        return Ok(());
    }
    let id: uuid::Uuid = cue_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let stop_fade_ms = ws.preferences.audio.default_fade_out_ms;
    let context = make_context_ws(&state, &ws, stop_fade_ms);
    let mut transport = Transport::new(context.clone());
    let cue_list = ws.active_cue_list_mut().ok_or("No active cue list")?;
    {
        let cue = cue_list.get_recursive(&id).ok_or("Cue not found")?;
        if !cue.supports_seek() {
            return Err(
                "This cue type can't be loaded to a time (only audio, video and MIDI file cues)."
                    .into(),
            );
        }
    }
    transport
        .go_by_id(cue_list, &id)
        .map_err(|e| e.to_string())?;
    transport
        .pause_cue(cue_list, &id)
        .map_err(|e| e.to_string())?;
    if let Some(cue) = cue_list.get_mut_recursive(&id) {
        cue.seek(position_ms, &context);
    }
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "cue-state-changed",
        serde_json::json!({ "cue_id": cue_id, "old_state": "standby", "new_state": "paused" }),
    );
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "cue-list-refresh",
        serde_json::json!({}),
    );
    Ok(())
}

/// The UI state name of a cue that a GO just fired. An instant cue (Memo,
/// OSC, Stop…) has already finished, so it must not be announced as
/// "running" — nothing would ever say it stopped.
fn state_label(
    cue_list: &crate::show::cue_list::CueList,
    id: &crate::cue::types::CueId,
) -> &'static str {
    use crate::cue::types::CueState;
    match cue_list.get_recursive(id).map(|c| c.state()) {
        Some(CueState::Running) => "running",
        Some(CueState::Paused) => "paused",
        _ => "standby",
    }
}

#[cfg(test)]
mod tests {
    use super::cue_label;

    #[test]
    fn cue_labels_read_naturally() {
        assert_eq!(cue_label("3", "Intro"), "Cue 3 “Intro”");
        assert_eq!(cue_label("3", " "), "Cue 3");
        assert_eq!(cue_label("", "Intro"), "“Intro”");
        assert_eq!(cue_label("", ""), "The cue");
    }
}
