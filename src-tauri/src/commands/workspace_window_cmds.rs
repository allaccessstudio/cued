//! Several workspaces open at once, each in its own window (QLab's
//! File → New / Open with a workspace already open). See
//! `state::workspaces` for how commands, show control and updates are routed.
//!
//! A new window loads the same page as the first; it finds its workspace
//! through the commands it sends (each command carries its window).

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tauri::{Manager, State, WebviewUrl, WebviewWindowBuilder};

use crate::{
    show::Workspace,
    state::{AppState, WorkspaceSlot},
};

/// One open workspace, for the Window menu.
#[derive(Debug, Clone, Serialize)]
pub struct OpenWorkspace {
    /// 1, 2, 3… in the order they were opened.
    pub number: u32,
    /// OSC id (`/workspace/{id}/…`).
    pub id: String,
    /// Window label (to bring it to the front).
    pub label: String,
    /// Display name.
    pub name: String,
    /// Unsaved changes.
    pub modified: bool,
    /// The file it was opened from / saved to.
    pub file_path: Option<String>,
    /// The front workspace (focused last).
    pub front: bool,
}

/// Every open workspace.
#[tauri::command]
pub fn list_open_workspaces(state: State<'_, AppState>) -> Vec<OpenWorkspace> {
    let front = state.front().label.clone();
    state
        .workspaces
        .all()
        .iter()
        .map(|s| {
            let (name, modified, file_path) = s
                .workspace
                .lock()
                .map(|w| {
                    (
                        w.metadata.name.clone(),
                        w.is_modified,
                        w.file_path
                            .as_ref()
                            .map(|p| p.to_string_lossy().into_owned()),
                    )
                })
                .unwrap_or_default();
            OpenWorkspace {
                number: s.number,
                id: s.uid.clone(),
                label: s.label.clone(),
                name,
                modified,
                file_path,
                front: s.label == front,
            }
        })
        .collect()
}

/// Bring workspace window `label` to the front.
#[tauri::command]
pub fn focus_workspace_window(app: tauri::AppHandle, label: String) -> Result<(), String> {
    let w = app
        .get_webview_window(&label)
        .ok_or("That workspace is no longer open")?;
    let _ = w.unminimize();
    w.show().map_err(|e| e.to_string())?;
    w.set_focus().map_err(|e| e.to_string())
}

/// Quit: ask every workspace window to close. Each runs its own close path
/// (the unsaved-changes prompt, the "before close" cue); the app quits when
/// the last one has gone. The calling window goes last, so its prompt is the
/// one left on screen.
#[tauri::command]
pub fn close_all_workspace_windows(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let mut labels: Vec<String> = state
        .workspaces
        .all()
        .iter()
        .map(|s| s.label.clone())
        .collect();
    labels.sort_by_key(|l| *l == window.label());
    for label in labels {
        if let Some(w) = app.get_webview_window(&label) {
            let _ = w.close();
        }
    }
    Ok(())
}

/// File → New: a new, empty workspace in its own window. Async: building a
/// window from a synchronous command deadlocks on Windows.
#[tauri::command]
pub async fn new_workspace_window(app: tauri::AppHandle) -> Result<u32, String> {
    let slot = reserve(&app, Workspace::new("Untitled"));
    // "Untitled 2", "Untitled 3"…, so the windows can be told apart.
    if let Ok(mut w) = slot.workspace.lock() {
        w.metadata.name = format!("Untitled {}", slot.number);
    }
    build_window(&app, &slot)?;
    Ok(slot.number)
}

/// The file this window was opened for, once (see `WorkspaceSlot::opened_from`).
#[tauri::command]
pub fn take_window_open_request(
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Option<String> {
    state
        .workspaces
        .for_label(window.label())
        .and_then(|s| s.opened_from.lock().ok().and_then(|mut p| p.take()))
}

/// File → Open with a workspace already open: open `path` in a new window.
#[tauri::command]
pub async fn open_workspace_in_new_window(
    app: tauri::AppHandle,
    path: String,
) -> Result<u32, String> {
    let state = app.state::<AppState>();
    // Script cues from a file stay locked until the new window's UI asks
    // (as with Open in the same window).
    crate::cue::script_cue::set_scripts_locked(true);
    let loaded = {
        let registry = state.registry.lock().map_err(|e| e.to_string())?;
        Workspace::load(PathBuf::from(&path), &registry).map_err(|e| e.to_string())?
    };
    // The show is in place before the window exists, so the window opens on
    // it rather than on an empty workspace that changes a moment later.
    let slot = reserve(&app, Workspace::new("Untitled"));
    if let Err(e) = crate::commands::workspace_cmds::install_workspace(&state, &slot, &app, loaded)
    {
        state.workspaces.close(&slot.label);
        return Err(e);
    }
    if let Ok(mut p) = slot.opened_from.lock() {
        *p = Some(path);
    }
    build_window(&app, &slot)?;
    Ok(slot.number)
}

/// Add `workspace` as a new open workspace (its window comes next, with
/// [`build_window`]).
pub fn reserve(app: &tauri::AppHandle, mut workspace: Workspace) -> Arc<WorkspaceSlot> {
    let state = app.state::<AppState>();
    // The machine's audio buffer size lives in each workspace's runtime
    // preferences (Mic cues read it): copy it from the open one.
    if let Ok(front) = state.front().workspace.lock() {
        workspace.preferences.audio.audio_buffer_size = front.preferences.audio.audio_buffer_size;
    }
    state.workspaces.open(workspace)
}

/// Give a reserved workspace its window. On failure the workspace is closed
/// again: no window, no workspace.
pub fn build_window(app: &tauri::AppHandle, slot: &Arc<WorkspaceSlot>) -> Result<(), String> {
    let state = app.state::<AppState>();
    let built = WebviewWindowBuilder::new(app, &slot.label, WebviewUrl::App("index.html".into()))
        .title("Cued")
        .inner_size(1280.0, 800.0)
        .min_inner_size(900.0, 600.0)
        .resizable(true)
        .zoom_hotkeys_enabled(false)
        // Like the first window: its own title strip on macOS; the OS frame
        // (which holds the menu bar) on Windows and Linux.
        .decorations(cfg!(not(target_os = "macos")))
        .build();
    match built {
        Ok(w) => {
            let _ = w.set_focus();
            state.workspaces.focused(&slot.label);
            log::info!(
                "[workspaces] opened workspace {} ({})",
                slot.number,
                slot.label
            );
            crate::state::workspaces::announce(app);
            Ok(())
        }
        Err(e) => {
            state.workspaces.close(&slot.label);
            Err(format!("Couldn't open a new window: {e}"))
        }
    }
}

/// [`reserve`] + [`build_window`].
pub fn open_in_new_window(
    app: &tauri::AppHandle,
    workspace: Workspace,
) -> Result<Arc<WorkspaceSlot>, String> {
    let slot = reserve(app, workspace);
    build_window(app, &slot)?;
    Ok(slot)
}

/// Stop every cue of a workspace that is closing (its window is gone, so
/// nothing could stop them later). Only its own cues — not the engines, which
/// other workspaces are still playing through.
pub fn stop_everything(state: &AppState, slot: &WorkspaceSlot) {
    let Ok(mut ws) = slot.workspace.lock() else {
        return;
    };
    let context = crate::commands::transport_cmds::make_context_ws(state, &ws, 0);
    for cl in ws.cue_lists.iter_mut() {
        cl.pending_continues.clear();
        cl.pending_quantized.clear();
        for cue in cl.cues.iter_mut() {
            if cue.is_running() || cue.is_paused() {
                let _ = cue.hard_stop(&context);
            }
            let _ = cue.reset();
        }
    }
}

/// After a crash: reopen every other workspace that had unsaved work, each in
/// its own window. Returns how many opened.
pub fn restore_extra_snapshots(app: &tauri::AppHandle) -> usize {
    let state = app.state::<AppState>();
    let mut opened = 0;
    for (n, path) in crate::recovery::extra_snapshots() {
        let restored = (|| -> Result<Workspace, String> {
            let content = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let registry = state.registry.lock().map_err(|e| e.to_string())?;
            let mut w =
                Workspace::from_json_str(&content, None, &registry).map_err(|e| e.to_string())?;
            let doc: serde_json::Value =
                serde_json::from_str(&content).map_err(|e| e.to_string())?;
            w.file_path = doc
                .get("recovery_original_path")
                .and_then(|v| v.as_str())
                .map(PathBuf::from);
            w.mark_modified();
            Ok(w)
        })();
        match restored {
            Ok(w) => {
                let slot = reserve(app, Workspace::new("Untitled"));
                if let Err(e) =
                    crate::commands::workspace_cmds::install_workspace(&state, &slot, app, w)
                {
                    log::warn!("[recovery] workspace {n}: {e}");
                }
                match build_window(app, &slot) {
                    Ok(()) => {
                        // Its snapshot now belongs to the new window's number.
                        crate::recovery::renumber(n, slot.number);
                        opened += 1;
                    }
                    Err(e) => log::warn!("[recovery] workspace {n}: {e}"),
                }
            }
            Err(e) => log::warn!("[recovery] couldn't read workspace {n}'s snapshot: {e}"),
        }
    }
    opened
}

// ---------------------------------------------------------------------------
// Outputs shared by every open workspace
// ---------------------------------------------------------------------------

/// The video outputs the engine should show with several workspaces open:
/// every workspace's extra outputs (their ids are unique), and the main output
/// as the outputs owner sets it (`owner`: its window label — the first open
/// workspace with a show in it). The owner also decides the timer output;
/// outputs shared with other apps add up. Pure, for tests.
pub fn merge_outputs(
    configs: &[(String, crate::engine::output_engine::OutputsConfig)],
    owner: &str,
) -> Option<crate::engine::output_engine::OutputsConfig> {
    let (_, first) = configs
        .iter()
        .find(|(label, _)| label == owner)
        .or_else(|| configs.first())?;
    let mut merged = first.clone();
    for (label, c) in configs {
        if label == owner {
            continue;
        }
        for extra in &c.extras {
            if !merged.extras.iter().any(|e| e.id == extra.id) {
                merged.extras.push(extra.clone());
            }
        }
        for shared in &c.shared_outputs {
            if !merged.shared_outputs.contains(shared) {
                merged.shared_outputs.push(*shared);
            }
        }
        merged.share_ndi |= c.share_ndi;
    }
    Some(merged)
}

/// Every open workspace's DMX universe outputs, without duplicates (two
/// workspaces lighting the same rig send to the same place once). Pure.
pub fn merge_dmx_outputs(
    lists: &[Vec<crate::engine::dmx_sink::UniverseOutput>],
) -> Vec<crate::engine::dmx_sink::UniverseOutput> {
    let mut out: Vec<crate::engine::dmx_sink::UniverseOutput> = Vec::new();
    let mut seen: Vec<serde_json::Value> = Vec::new();
    for list in lists {
        for u in list {
            let key = serde_json::to_value(u).unwrap_or_default();
            if !seen.contains(&key) {
                seen.push(key);
                out.push(u.clone());
            }
        }
    }
    out
}

/// Gather what every open workspace wants: `(label, video outputs, DMX
/// outputs)`. `wait`: lock each workspace (commands, which hold no workspace
/// lock); otherwise skip the round if any is busy (the event loop — it retries
/// next tick rather than wait, and never pushes a partial set, which would
/// drop the busy workspace's outputs).
#[allow(clippy::type_complexity)]
fn gather(
    slots: &[Arc<WorkspaceSlot>],
    wait: bool,
) -> Option<
    Vec<(
        String,
        crate::engine::output_engine::OutputsConfig,
        Vec<crate::engine::dmx_sink::UniverseOutput>,
    )>,
> {
    let mut all = Vec::with_capacity(slots.len());
    for s in slots {
        let ws = if wait {
            s.workspace.lock().ok()?
        } else {
            s.workspace.try_lock().ok()?
        };
        all.push((
            s.label.clone(),
            ws.outputs_config(),
            ws.universe_outputs.clone(),
        ));
    }
    Some(all)
}

/// The outputs owner: the first open workspace with a show in it (saved, or
/// edited), else the first one.
fn owner_label(slots: &[Arc<WorkspaceSlot>], wait: bool) -> Option<String> {
    slots
        .iter()
        .find(|s| {
            let busy_or = |w: &Workspace| w.file_path.is_some() || w.is_modified;
            if wait {
                s.workspace.lock().map(|w| busy_or(&w)).unwrap_or(false)
            } else {
                s.workspace.try_lock().map(|w| busy_or(&w)).unwrap_or(false)
            }
        })
        .or_else(|| slots.first())
        .map(|s| s.label.clone())
}

/// Push every open workspace's video outputs to the output engine (no-op when
/// nothing changed). See [`gather`] for `wait`.
pub fn sync_video_outputs(
    workspaces: &crate::state::Workspaces,
    output_engine: &crate::engine::output_engine::OutputEngine,
    wait: bool,
) {
    let slots = workspaces.all();
    let Some(owner) = owner_label(&slots, wait) else {
        return;
    };
    let Some(all) = gather(&slots, wait) else {
        return;
    };
    let configs: Vec<_> = all.into_iter().map(|(l, c, _)| (l, c)).collect();
    if let Some(merged) = merge_outputs(&configs, &owner) {
        output_engine.sync_outputs_config(&merged);
    }
}

/// Send every open workspace's DMX universes (call after a workspace's
/// universe outputs change, opens or closes). Waits for each workspace's lock:
/// call holding none.
pub fn sync_dmx_outputs(state: &AppState) {
    let slots = state.workspaces.all();
    if let Some(all) = gather(&slots, true) {
        let lists: Vec<_> = all.into_iter().map(|(_, _, d)| d).collect();
        state.dmx_engine.set_outputs(merge_dmx_outputs(&lists));
    }
}

#[cfg(test)]
mod merge_tests {
    use super::*;
    use crate::engine::output_engine::{OutputConfig, OutputsConfig};

    fn cfg(main_screen: Option<u32>, extras: Vec<OutputConfig>) -> OutputsConfig {
        OutputsConfig {
            main_screen,
            extras,
            ..Default::default()
        }
    }

    #[test]
    fn every_workspace_brings_its_extra_outputs() {
        let a = OutputConfig::new("Façade");
        let b = OutputConfig::new("Retour");
        let merged = merge_outputs(
            &[
                ("main".into(), cfg(Some(1), vec![a.clone()])),
                (
                    "workspace-2".into(),
                    cfg(Some(2), vec![b.clone(), a.clone()]),
                ),
            ],
            "main",
        )
        .unwrap();
        assert_eq!(
            merged.main_screen,
            Some(1),
            "the owner places the main output"
        );
        let ids: Vec<_> = merged.extras.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![a.id, b.id], "each output once, the owner's first");
    }

    #[test]
    fn the_owner_decides_the_main_output() {
        let merged = merge_outputs(
            &[
                ("main".into(), cfg(Some(1), vec![])),
                ("workspace-2".into(), cfg(Some(2), vec![])),
            ],
            "workspace-2",
        )
        .unwrap();
        assert_eq!(merged.main_screen, Some(2));
        assert!(merge_outputs(&[], "main").is_none());
    }

    #[test]
    fn dmx_destinations_are_sent_once() {
        let u: crate::engine::dmx_sink::UniverseOutput =
            serde_json::from_value(serde_json::json!({
                "universe": 1, "protocol": "Sacn", "destination": null, "enabled": true
            }))
            .unwrap();
        let mut v = u.clone();
        v.universe = 2;
        let merged = merge_dmx_outputs(&[vec![u.clone()], vec![u.clone(), v.clone()]]);
        assert_eq!(
            merged.iter().map(|x| x.universe).collect::<Vec<_>>(),
            vec![1, 2]
        );
    }
}
