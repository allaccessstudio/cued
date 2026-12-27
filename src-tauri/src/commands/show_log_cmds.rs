//! The show log window: read, clear and save a workspace's show log.

use tauri::State;

use crate::show::show_log::{rows, to_csv, Row};
use crate::state::AppState;

/// The window's workspace's show log, oldest first, with cue numbers and names.
#[tauri::command]
pub fn get_show_log(
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<Vec<Row>, String> {
    let slot = state.slot(&window);
    read_rows(&slot)
}

/// Empty the window's workspace's show log.
#[tauri::command]
pub fn clear_show_log(
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    slot.show_log.lock().map_err(|e| e.to_string())?.clear();
    Ok(())
}

/// Save the show log as a CSV file at `path` (chosen by the operator).
#[tauri::command]
pub fn save_show_log(
    path: String,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let csv = to_csv(&read_rows(&slot)?);
    std::fs::write(&path, csv).map_err(|e| format!("Couldn't save the show log: {e}"))
}

fn read_rows(slot: &crate::state::workspaces::WorkspaceSlot) -> Result<Vec<Row>, String> {
    // Copy the entries first: never hold the log while waiting for the workspace.
    let entries: Vec<_> = slot
        .show_log
        .lock()
        .map_err(|e| e.to_string())?
        .entries()
        .cloned()
        .collect();
    let ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    Ok(rows(entries.iter(), |id| {
        ws.cue_lists.iter().find_map(|cl| {
            cl.get_recursive(&id)
                .map(|c| (c.number().unwrap_or("").to_string(), c.name().to_string()))
        })
    }))
}
