//! Tauri commands for cue list management (create, delete, rename, switch).

use serde::Serialize;
use tauri::State;
use uuid::Uuid;

use crate::{
    show::{
        cue_list::{CueList, CueListMode},
        workspace::Workspace,
    },
    state::AppState,
};

/// Compact info about a cue list, sent to the frontend.
#[derive(Debug, Clone, Serialize)]
pub struct CueListInfo {
    pub id: String,
    pub name: String,
    pub mode: CueListMode,
}

/// Returns the list of all cue lists and which one is active.
#[tauri::command]
pub fn get_cue_lists(
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<Vec<CueListInfo>, String> {
    let slot = state.slot(&window);
    let ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    Ok(cue_list_infos(&ws))
}

/// Creates a new empty cue list, makes it active, and returns its ID.
#[tauri::command]
pub fn add_cue_list(
    state: State<'_, AppState>,
    handle: tauri::AppHandle,
    name: String,
    window: tauri::WebviewWindow,
) -> Result<String, String> {
    let slot = state.slot(&window);
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let mut new_list = CueList::new(&name);
    new_list.auto_renumber = ws.preferences.general.auto_renumber_on_reorder;
    let g = &ws.preferences.general;
    new_list.new_cue_increment = g.auto_number_new_cues.then_some(g.auto_number_increment);
    let new_id = new_list.id;
    ws.cue_lists.push(new_list);
    ws.active_cue_list_id = new_id;
    ws.mark_modified();
    emit_cue_lists_changed(&handle, &slot, &ws);
    crate::state::workspaces::emit_to_slot(
        &handle,
        &slot,
        "playhead-moved",
        serde_json::json!({ "cue_id": null }),
    );
    Ok(new_id.to_string())
}

/// Removes a cue list by ID. Errors if it is the last remaining list.
/// If the active list is removed, the first remaining list becomes active.
#[tauri::command]
pub fn remove_cue_list(
    state: State<'_, AppState>,
    handle: tauri::AppHandle,
    id: String,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    if ws.cue_lists.len() <= 1 {
        return Err("Cannot remove the last cue list".into());
    }
    let target: Uuid = id.parse().map_err(|_| "Invalid cue list ID")?;
    let was_active = ws.active_cue_list_id == target;
    let stop_fade_ms = ws.preferences.audio.default_fade_out_ms;
    // Stop any cues still running in this list before it disappears — a
    // Group's hard_stop recurses into its children, so a top-level pass
    // covers the whole tree. Otherwise their engine voices would be
    // orphaned, with no cue row left to reach them.
    if let Some(cl) = ws.cue_lists.iter_mut().find(|cl| cl.id == target) {
        for cue in cl.cues.iter_mut() {
            super::cue_cmds::stop_if_live(cue.as_mut(), &state, &slot, stop_fade_ms);
        }
    }
    ws.cue_lists.retain(|cl| cl.id != target);
    if was_active {
        ws.active_cue_list_id = ws.cue_lists[0].id;
    }
    ws.mark_modified();
    emit_cue_lists_changed(&handle, &slot, &ws);
    if was_active {
        let new_ph = ws.active_cue_list().and_then(|cl| cl.playhead_cue_id);
        crate::state::workspaces::emit_to_slot(
            &handle,
            &slot,
            "playhead-moved",
            serde_json::json!({ "cue_id": new_ph }),
        );
    }
    Ok(())
}

/// Renames a cue list.
#[tauri::command]
pub fn rename_cue_list(
    state: State<'_, AppState>,
    handle: tauri::AppHandle,
    id: String,
    name: String,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let target: Uuid = id.parse().map_err(|_| "Invalid cue list ID")?;
    let cl = ws
        .cue_lists
        .iter_mut()
        .find(|cl| cl.id == target)
        .ok_or("Cue list not found")?;
    cl.name = name;
    ws.mark_modified();
    emit_cue_lists_changed(&handle, &slot, &ws);
    Ok(())
}

/// Switches the active cue list. Emits `cue-lists-changed` and `playhead-moved`.
#[tauri::command]
pub fn set_active_cue_list(
    state: State<'_, AppState>,
    handle: tauri::AppHandle,
    id: String,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let target: Uuid = id.parse().map_err(|_| "Invalid cue list ID")?;
    if !ws.cue_lists.iter().any(|cl| cl.id == target) {
        return Err("Cue list not found".into());
    }
    ws.active_cue_list_id = target;
    crate::sync::publish_for(
        &state.workspaces,
        &slot,
        crate::sync::protocol::TransportEvent::ActiveList { list_id: target },
    );
    let new_playhead = ws.active_cue_list().and_then(|cl| cl.playhead_cue_id);
    emit_cue_lists_changed(&handle, &slot, &ws);
    crate::state::workspaces::emit_to_slot(
        &handle,
        &slot,
        "playhead-moved",
        serde_json::json!({ "cue_id": new_playhead }),
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

fn cue_list_infos(ws: &Workspace) -> Vec<CueListInfo> {
    ws.cue_lists
        .iter()
        .map(|cl| CueListInfo {
            id: cl.id.to_string(),
            name: cl.name.clone(),
            mode: cl.mode,
        })
        .collect()
}

/// Set the playback mode of a cue list (Sequential or Cart).
#[tauri::command]
pub fn set_cue_list_mode(
    state: State<'_, AppState>,
    handle: tauri::AppHandle,
    id: String,
    mode: CueListMode,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let target: Uuid = id.parse().map_err(|_| "Invalid cue list ID")?;
    let cl = ws
        .cue_lists
        .iter_mut()
        .find(|cl| cl.id == target)
        .ok_or("Cue list not found")?;
    cl.mode = mode;
    ws.mark_modified();
    emit_cue_lists_changed(&handle, &slot, &ws);
    Ok(())
}

pub fn emit_cue_lists_changed(
    handle: &tauri::AppHandle,
    slot: &crate::state::WorkspaceSlot,
    ws: &Workspace,
) {
    crate::state::workspaces::emit_to_slot(
        handle,
        slot,
        "cue-lists-changed",
        serde_json::json!({
            "cue_lists": cue_list_infos(ws),
            "active_cue_list_id": ws.active_cue_list_id.to_string(),
        }),
    );
}
