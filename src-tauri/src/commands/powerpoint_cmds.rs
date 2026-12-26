//! PowerPoint import commands (see [`crate::powerpoint`]).

use tauri::{Emitter, State};

use crate::powerpoint::{self, ImportOptions};
use crate::state::app_state::AppState;

/// Render every slide of a PowerPoint deck with PowerPoint (transitions and
/// animations included) and append one Group per slide to the active Cue
/// List. Emits `powerpoint-import-progress` `{ done, total }` per slide.
/// Returns the number of slides imported.
#[tauri::command]
pub async fn import_powerpoint(
    path: String,
    options: Option<ImportOptions>,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<usize, String> {
    let slot = state.slot(&window);
    let deck = std::path::PathBuf::from(&path);
    let opts = options.unwrap_or_default();
    let progress_handle = app_handle.clone();
    let deck_for_job = deck.clone();
    let slides = tauri::async_runtime::spawn_blocking(move || {
        powerpoint::import_deck(&deck_for_job, opts, |done, total| {
            let _ = progress_handle.emit(
                "powerpoint-import-progress",
                serde_json::json!({ "done": done, "total": total }),
            );
        })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("{e:#}"))?;

    let deck_name = deck
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let cues_json = powerpoint::cue_json_for(&deck_name, &slides);

    super::undo_cmds::push_current_snapshot(&slot)?;
    let registry = state.registry.lock().map_err(|e| e.to_string())?;
    let mut built = Vec::with_capacity(cues_json.len());
    for v in cues_json {
        built.push(registry.from_json(v).map_err(|e| e.to_string())?);
    }
    drop(registry);

    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    ws.mark_modified();
    let list = ws.active_cue_list_mut().ok_or("No active cue list")?;
    let n = built.len();
    for mut cue in built {
        if !list.auto_renumber {
            cue.set_number(list.new_cue_number());
        }
        list.push(cue);
    }
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    Ok(n)
}

/// `true` when this OS can drive PowerPoint (Windows or macOS). Whether
/// PowerPoint is actually installed is only known when it is first used.
#[tauri::command]
pub fn powerpoint_supported() -> bool {
    cfg!(any(windows, target_os = "macos"))
}
