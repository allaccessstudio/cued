//! Tauri commands for undo, redo, copy and paste.
//!
//! The undo/redo system is snapshot-based: before every mutating command
//! [`push_current_snapshot`] is called, which captures the full cue list state
//! (serialised JSON + decoded audio Arcs) and pushes it onto the [`UndoStack`].
//! Undo/redo swap the current state with the stored snapshot atomically while
//! holding the registry, workspace and undo_stack locks in that order.
//!
//! Lock ordering (always respected to prevent deadlocks):
//!   registry → workspace → undo_stack → clipboard

use tauri::State;
use uuid::Uuid;

use super::preflight_cmds::spawn_media_preload;

use crate::{
    cue::{
        decoded_audio::{
            apply_decoded_audio, apply_decoded_audio_to_copy, assign_fresh_ids,
            collect_decoded_audio, media_cues_needing_decode,
        },
        registry::CueRegistry,
    },
    show::{
        cue_list::CueList,
        undo_stack::{CueSnapshot, Snapshot},
    },
    state::{AppState, ClipboardCue},
};

// ---------------------------------------------------------------------------
// Snapshot helpers (pub so cue_cmds can call push_current_snapshot)
// ---------------------------------------------------------------------------

/// Serialise the current cue list into a [`Snapshot`].
///
/// The decoded audio `Arc` for each cue is cloned — this is a reference-count
/// bump, not a data copy, so it is O(n_cues) not O(total_samples).
pub fn take_snapshot(cue_list: &CueList) -> Snapshot {
    Snapshot {
        cues: cue_list
            .cues
            .iter()
            .map(|c| CueSnapshot {
                json: c.serialize(),
                decoded: collect_decoded_audio(c.as_ref()),
            })
            .collect(),
        playhead_id: cue_list.playhead_cue_id,
    }
}

/// Restore a [`Snapshot`] into `cue_list`, rebuilding every cue via the
/// registry and re-injecting decoded audio so there is no re-decode round-trip.
///
/// A cue that is **running or paused** is kept as it is (its live instance,
/// voices and timers) instead of being rebuilt from the snapshot: rebuilding
/// it would reset it to standby while its sound or picture carried on with
/// no cue owning it — nothing could stop or fade it any more. Undo therefore
/// leaves a playing cue's own settings alone until it stops.
///
/// Returns the running or paused cues the snapshot no longer contains (undoing
/// the cue's creation); the caller must stop them, as they are now off the list.
pub fn restore_snapshot(
    snapshot: Snapshot,
    cue_list: &mut CueList,
    registry: &CueRegistry,
) -> anyhow::Result<Vec<Box<dyn crate::cue::traits::Cue>>> {
    // Build everything first, so a bad snapshot leaves the list untouched.
    let mut rebuilt = Vec::with_capacity(snapshot.cues.len());
    for cs in snapshot.cues {
        let mut cue = registry.from_json(cs.json)?;
        apply_decoded_audio(cue.as_mut(), &cs.decoded);
        rebuilt.push(cue);
    }
    let mut live: std::collections::HashMap<Uuid, Box<dyn crate::cue::traits::Cue>> = cue_list
        .cues
        .drain(..)
        .filter(|c| c.is_running() || c.is_paused())
        .map(|c| (c.id(), c))
        .collect();
    for cue in rebuilt {
        let kept = live.remove(&cue.id());
        cue_list.cues.push(kept.unwrap_or(cue));
    }
    // Restore playhead; clear it if the referenced cue no longer exists.
    cue_list.playhead_cue_id = snapshot
        .playhead_id
        .filter(|id| cue_list.cues.iter().any(|c| c.id() == *id));
    Ok(live.into_values().collect())
}

/// Stop cues that an undo/redo took off the list while they were playing.
fn stop_removed(
    state: &AppState,
    slot: &crate::state::WorkspaceSlot,
    removed: Vec<Box<dyn crate::cue::traits::Cue>>,
    fade_ms: u32,
) {
    if removed.is_empty() {
        return;
    }
    let context = super::transport_cmds::make_context(state, slot, fade_ms);
    for mut cue in removed {
        if let Err(e) = cue.hard_stop(&context) {
            log::warn!("undo: stopping removed cue {}: {e}", cue.id());
        }
    }
}

/// Capture the current cue list state and push it onto the undo stack.
///
/// **Call this at the very start of every mutating command, before applying
/// any change.**  The function acquires and releases the workspace lock
/// separately from the undo_stack lock so no deadlock is possible.
pub fn push_current_snapshot(slot: &crate::state::WorkspaceSlot) -> Result<(), String> {
    // 1. Briefly lock the workspace to read the current state.
    let (cue_list_id, snapshot) = {
        let ws = slot.workspace.lock().map_err(|e| e.to_string())?;
        let cl = ws.active_cue_list().ok_or("No active cue list")?;
        (cl.id, take_snapshot(cl))
        // workspace lock released here
    };
    // 2. Push onto that list's undo stack (separate lock, no deadlock risk).
    slot.undo_stack
        .lock()
        .map_err(|e| e.to_string())?
        .push_action(cue_list_id, snapshot);
    Ok(())
}

// ---------------------------------------------------------------------------
// Undo / Redo
// ---------------------------------------------------------------------------

/// Whether the active cue list has at least one action that can be undone.
#[tauri::command]
pub fn can_undo(state: State<'_, AppState>, window: tauri::WebviewWindow) -> Result<bool, String> {
    let slot = state.slot(&window);
    let cue_list_id = {
        let ws = slot.workspace.lock().map_err(|e| e.to_string())?;
        ws.active_cue_list().ok_or("No active cue list")?.id
    };
    let answer = slot
        .undo_stack
        .lock()
        .map_err(|e| e.to_string())?
        .can_undo(cue_list_id);
    Ok(answer)
}

/// Whether the active cue list has at least one action that can be re-done.
#[tauri::command]
pub fn can_redo(state: State<'_, AppState>, window: tauri::WebviewWindow) -> Result<bool, String> {
    let slot = state.slot(&window);
    let cue_list_id = {
        let ws = slot.workspace.lock().map_err(|e| e.to_string())?;
        ws.active_cue_list().ok_or("No active cue list")?.id
    };
    let answer = slot
        .undo_stack
        .lock()
        .map_err(|e| e.to_string())?
        .can_redo(cue_list_id);
    Ok(answer)
}

/// Restore the cue list to its state before the most-recent mutating action.
#[tauri::command]
pub fn undo(
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    // Lock order: registry → workspace → undo_stack.
    let registry = state.registry.lock().map_err(|e| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let mut stack = slot.undo_stack.lock().map_err(|e| e.to_string())?;

    let cue_list = ws.active_cue_list_mut().ok_or("No active cue list")?;
    let cue_list_id = cue_list.id;
    let current = take_snapshot(cue_list);

    if let Some(prev) = stack.undo(cue_list_id, current) {
        let removed = restore_snapshot(prev, cue_list, &registry).map_err(|e| e.to_string())?;
        let fade_ms = ws.preferences.audio.default_fade_out_ms;
        ws.mark_modified();
        stop_removed(&state, &slot, removed, fade_ms);
    } else {
        return Ok(()); // nothing to undo
    }

    let playhead_id = ws
        .active_cue_list()
        .and_then(|cl| cl.playhead_cue_id)
        .map(|id| id.to_string());
    drop(stack);
    drop(ws);
    drop(registry);

    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "cue-list-refresh",
        serde_json::json!({}),
    );
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "playhead-moved",
        serde_json::json!({ "cue_id": playhead_id }),
    );
    Ok(())
}

/// Re-apply the most-recently undone action.
#[tauri::command]
pub fn redo(
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    // Lock order: registry → workspace → undo_stack.
    let registry = state.registry.lock().map_err(|e| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let mut stack = slot.undo_stack.lock().map_err(|e| e.to_string())?;

    let cue_list = ws.active_cue_list_mut().ok_or("No active cue list")?;
    let cue_list_id = cue_list.id;
    let current = take_snapshot(cue_list);

    if let Some(next) = stack.redo(cue_list_id, current) {
        let removed = restore_snapshot(next, cue_list, &registry).map_err(|e| e.to_string())?;
        let fade_ms = ws.preferences.audio.default_fade_out_ms;
        ws.mark_modified();
        stop_removed(&state, &slot, removed, fade_ms);
    } else {
        return Ok(()); // nothing to redo
    }

    let playhead_id = ws
        .active_cue_list()
        .and_then(|cl| cl.playhead_cue_id)
        .map(|id| id.to_string());
    drop(stack);
    drop(ws);
    drop(registry);

    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "cue-list-refresh",
        serde_json::json!({}),
    );
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "playhead-moved",
        serde_json::json!({ "cue_id": playhead_id }),
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// Copy / Paste
// ---------------------------------------------------------------------------

/// Copy a cue into the in-app clipboard by serialising it to JSON.
///
/// The clipboard is internal to Cued — it does not interact with the OS
/// clipboard.  Only one cue is stored at a time; copying a new one replaces
/// the previous entry.  The cue's decoded audio (and its children's, for a
/// Group) travels with it, so pasting into another cue list stays playable.
#[tauri::command]
pub fn copy_cue(
    cue_id: String,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let id: Uuid = cue_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let cue_list = ws.active_cue_list().ok_or("No active cue list")?;
    let cue = cue_list.get_recursive(&id).ok_or("Cue not found")?;
    let entry = ClipboardCue {
        json: cue.serialize(),
        audio: collect_decoded_audio(cue),
    };
    drop(ws);
    *state.clipboard.lock().map_err(|e| e.to_string())? = Some(entry);
    Ok(())
}

/// Paste the clipboard cue as a new cue inserted after `after_cue_id`.
///
/// - If `after_cue_id` is `Some`, the new cue is inserted immediately after
///   the specified cue.
/// - If `after_cue_id` is `None`, the new cue is appended at the end.
///
/// The pasted cue gets a fresh UUID so it is independent of the original.
/// Returns the new cue's ID string.
#[tauri::command]
pub fn paste_cue(
    after_cue_id: Option<String>,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<String, String> {
    let slot = state.slot(&window);
    // 1. Take a copy of the clipboard entry (brief clipboard lock).
    let (mut new_json, source_audio) = {
        let clip = state.clipboard.lock().map_err(|e| e.to_string())?;
        let entry = clip
            .as_ref()
            .ok_or("Clipboard is empty — copy a cue first")?;
        (entry.json.clone(), entry.audio.clone())
    };

    // 2. Fresh ids for the cue and its children (a Group's children would
    //    otherwise share ids with the original), then rebuild via the registry
    //    and re-attach the decoded audio of the whole subtree.
    let new_to_old = assign_fresh_ids(&mut new_json);
    let mut new_cue = {
        let registry = state.registry.lock().map_err(|e| e.to_string())?;
        registry.from_json(new_json).map_err(|e| e.to_string())?
    };
    apply_decoded_audio_to_copy(new_cue.as_mut(), &source_audio, &new_to_old);
    let new_id = new_cue.id().to_string();
    let pending_decodes = media_cues_needing_decode(new_cue.as_ref());

    // 3. Push undo snapshot before mutating.
    push_current_snapshot(&slot)?;

    // 4. Insert the new cue.
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    ws.mark_modified();
    let cue_list = ws.active_cue_list_mut().ok_or("No active cue list")?;

    let insert_idx = match after_cue_id {
        Some(ref s) => {
            let after_id: Uuid = s.parse().map_err(|e: uuid::Error| e.to_string())?;
            cue_list
                .index_of(&after_id)
                .map(|i| i + 1)
                .unwrap_or(cue_list.cues.len())
        }
        None => cue_list.cues.len(),
    };

    cue_list.ensure_unique_number(new_cue.as_mut());
    cue_list.insert(insert_idx, new_cue);
    drop(ws);
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );

    // 5. Anything whose audio could not be carried over (the source was never
    //    decoded, e.g. a file that was missing at copy time) decodes in the
    //    background so the pasted cue still becomes playable.
    for (cue_id, cue_type, path) in pending_decodes {
        spawn_media_preload(state.inner(), &slot, &app_handle, cue_id, cue_type, path);
    }

    Ok(new_id)
}
