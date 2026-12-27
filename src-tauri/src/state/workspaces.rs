//! Open workspaces (QLab: several workspaces open at once, each in its own
//! window, each with its own cue lists, Playhead and GO).
//!
//! A [`WorkspaceSlot`] is one open workspace and the window showing it. The
//! engines (audio, video, DMX, OSC) are shared by every slot — as in QLab,
//! where every open workspace plays through the same machine.
//!
//! Routing:
//! - A command acts on the workspace of the window that sent it
//!   ([`Workspaces::for_label`]). Windows that belong to no workspace
//!   (Preferences, Mixer, Lighting) act on the **front** workspace: the one
//!   whose window was focused last.
//! - Show control with no workspace of its own — OSC without a
//!   `/workspace/{id}` prefix, MIDI, timecode, the phone remote, the menu bar
//!   on macOS — goes to the front workspace too, as QLab does.
//! - Updates go to the slot's own window (see [`emit_to_slot`]), so a window
//!   never shows another workspace's state.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use crate::show::{undo_stack::UndoHistory, Workspace};

/// Label of the first workspace's window (declared in `tauri.conf.json`).
pub const MAIN_LABEL: &str = "main";
/// Labels of the workspace windows opened later: `workspace-2`, `workspace-3`…
pub const WINDOW_PREFIX: &str = "workspace-";

/// One open workspace and its window.
pub struct WorkspaceSlot {
    /// 1 for the first workspace, then 2, 3… (never reused in a session).
    pub number: u32,
    /// Stable id for OSC (`/workspace/{id}/…`) and the phone remote.
    pub uid: String,
    /// Label of the window showing it.
    pub label: String,
    /// The workspace itself.
    pub workspace: Arc<Mutex<Workspace>>,
    /// Undo / redo history, one stack per cue list.
    pub undo_stack: Arc<Mutex<UndoHistory>>,
    /// Last GO in ms since the Unix epoch (double-GO protection, per workspace).
    pub last_go_at: Arc<AtomicU64>,
    /// File this workspace's window was opened for (File → Open with another
    /// workspace open): its UI takes it once to run the same steps as opening
    /// in place — the Script-cue check, Open Recent, the "on open" cue.
    pub opened_from: Mutex<Option<String>>,
    /// What happened during the show (`show::show_log`).
    pub show_log: Mutex<crate::show::show_log::ShowLog>,
}

impl WorkspaceSlot {
    fn new(number: u32, label: String, workspace: Workspace) -> Self {
        Self {
            number,
            uid: uuid::Uuid::new_v4().to_string(),
            label,
            workspace: Arc::new(Mutex::new(workspace)),
            undo_stack: Arc::new(Mutex::new(UndoHistory::new())),
            last_go_at: Arc::new(AtomicU64::new(0)),
            opened_from: Mutex::new(None),
            show_log: Mutex::new(Default::default()),
        }
    }

    /// Whether this is the first workspace (the window from `tauri.conf.json`).
    pub fn is_main(&self) -> bool {
        self.label == MAIN_LABEL
    }
}

/// All open workspaces. There is always at least one.
pub struct Workspaces {
    slots: RwLock<Vec<Arc<WorkspaceSlot>>>,
    /// Label of the workspace window focused last.
    front: Mutex<String>,
    next_number: AtomicU32,
}

impl Workspaces {
    /// Start with one workspace, shown in the main window.
    pub fn new(first: Workspace) -> Self {
        let slot = Arc::new(WorkspaceSlot::new(1, MAIN_LABEL.to_string(), first));
        Self {
            slots: RwLock::new(vec![slot]),
            front: Mutex::new(MAIN_LABEL.to_string()),
            next_number: AtomicU32::new(2),
        }
    }

    /// Every open workspace, first opened first.
    pub fn all(&self) -> Vec<Arc<WorkspaceSlot>> {
        self.slots.read().map(|s| s.clone()).unwrap_or_default()
    }

    /// The workspace shown in window `label`, if it is a workspace window.
    pub fn for_label(&self, label: &str) -> Option<Arc<WorkspaceSlot>> {
        self.slots
            .read()
            .ok()?
            .iter()
            .find(|s| s.label == label)
            .cloned()
    }

    /// The workspace with OSC id `uid` (or its number, `"2"`).
    pub fn for_uid(&self, uid: &str) -> Option<Arc<WorkspaceSlot>> {
        self.slots
            .read()
            .ok()?
            .iter()
            .find(|s| s.uid == uid || s.number.to_string() == uid)
            .cloned()
    }

    /// The workspace an OSC address names (`/workspace/{id}/…`): its unique
    /// id, its number, or its name — QLab accepts a name or unique id there.
    /// Names match without regard to case, a file's name with or without
    /// `.cued`.
    pub fn find(&self, id: &str) -> Option<Arc<WorkspaceSlot>> {
        if let Some(s) = self.for_uid(id) {
            return Some(s);
        }
        let want = id.to_lowercase();
        self.all().into_iter().find(|s| {
            s.workspace.lock().is_ok_and(|w| {
                let stem = w
                    .file_path
                    .as_ref()
                    .and_then(|p| p.file_stem())
                    .map(|n| n.to_string_lossy().to_lowercase());
                w.metadata.name.to_lowercase() == want
                    || stem.as_deref() == Some(want.as_str())
                    || stem.is_some_and(|n| format!("{n}.cued") == want)
            })
        })
    }

    /// The front workspace: the one whose window was focused last (or the
    /// first one, if that window has closed).
    /// The first open workspace (the one opened earliest that is still
    /// open). Main/Backup sync mirrors this one, not the front one, so moving
    /// between windows on the main machine never sends another show to the
    /// backup.
    pub fn primary(&self) -> Arc<WorkspaceSlot> {
        let first = self
            .slots
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .first()
            .cloned();
        first.unwrap_or_else(|| self.front())
    }

    pub fn front(&self) -> Arc<WorkspaceSlot> {
        let label = self.front.lock().map(|l| l.clone()).unwrap_or_default();
        let slots = self.slots.read().unwrap_or_else(|e| e.into_inner());
        slots
            .iter()
            .find(|s| s.label == label)
            .or_else(|| slots.first())
            .cloned()
            // The last workspace window can't close without quitting, so a
            // slot is always there; this is only a fallback.
            .unwrap_or_else(|| {
                Arc::new(WorkspaceSlot::new(
                    0,
                    MAIN_LABEL.to_string(),
                    Workspace::new("Untitled"),
                ))
            })
    }

    /// Window `label` was focused: if it shows a workspace, that one is now in
    /// front. Other windows (Preferences, Mixer…) leave the front alone.
    pub fn focused(&self, label: &str) {
        if self.for_label(label).is_some() {
            if let Ok(mut f) = self.front.lock() {
                *f = label.to_string();
            }
        }
    }

    /// The workspace for a command sent from window `label`: its own, or the
    /// front one for a window that shows no workspace.
    pub fn for_window(&self, label: &str) -> Arc<WorkspaceSlot> {
        self.for_label(label).unwrap_or_else(|| self.front())
    }

    /// Add a workspace; returns its slot (its window is made by the caller,
    /// with `slot.label`).
    pub fn open(&self, workspace: Workspace) -> Arc<WorkspaceSlot> {
        let number = self.next_number.fetch_add(1, Ordering::SeqCst);
        let slot = Arc::new(WorkspaceSlot::new(
            number,
            format!("{WINDOW_PREFIX}{number}"),
            workspace,
        ));
        if let Ok(mut s) = self.slots.write() {
            s.push(Arc::clone(&slot));
        }
        slot
    }

    /// Remove the workspace shown in window `label` (its window closed).
    /// Returns it, or None if it wasn't open or is the last one.
    pub fn close(&self, label: &str) -> Option<Arc<WorkspaceSlot>> {
        let mut s = self.slots.write().ok()?;
        if s.len() <= 1 {
            return None;
        }
        let i = s.iter().position(|x| x.label == label)?;
        Some(s.remove(i))
    }

    /// How many workspaces are open.
    pub fn len(&self) -> usize {
        self.slots.read().map(|s| s.len()).unwrap_or(0)
    }

    /// Never true: there is always a workspace (for clippy's `len` rule).
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The window of the front workspace — for show control that calls the
/// commands without a window of its own (OSC, the phone remote, sync).
pub fn front_window(app: &tauri::AppHandle) -> Result<tauri::WebviewWindow, String> {
    use tauri::Manager;
    let state = app
        .try_state::<crate::state::AppState>()
        .ok_or("Cued is still starting")?;
    let label = state.front().label.clone();
    app.get_webview_window(&label)
        .ok_or_else(|| format!("the workspace window {label} is gone"))
}

/// The primary workspace's window (see [`Workspaces::primary`]).
pub fn primary_window(app: &tauri::AppHandle) -> Result<tauri::WebviewWindow, String> {
    use tauri::Manager;
    let state = app
        .try_state::<crate::state::AppState>()
        .ok_or("Cued is still starting")?;
    let label = state.workspaces.primary().label.clone();
    app.get_webview_window(&label)
        .ok_or_else(|| format!("the workspace window {label} is gone"))
}

/// Tell every window the set of open workspaces changed (Window menu).
pub fn announce(app: &tauri::AppHandle) {
    use tauri::Emitter;
    let _ = app.emit("workspaces-changed", serde_json::json!({}));
}

/// Whether window `label` shows a workspace (`main` or `workspace-N`).
pub fn is_workspace_window(label: &str) -> bool {
    label == MAIN_LABEL || label.starts_with(WINDOW_PREFIX)
}

/// Send `event` to the slot's window and to every window that shows no
/// workspace (Preferences, Mixer…, which follow the front workspace) — never
/// to another workspace's window.
pub fn emit_to_slot<S: serde::Serialize + Clone>(
    app: &tauri::AppHandle,
    slot: &WorkspaceSlot,
    event: &str,
    payload: S,
) {
    // Every cue state change the UI hears goes in the show log too.
    if event == "cue-state-changed" {
        if let Ok(v) = serde_json::to_value(&payload) {
            let recorded = slot
                .show_log
                .lock()
                .map(|mut log| log.record_state_change(&v))
                .unwrap_or(false);
            if recorded {
                emit_to_label(app, &slot.label, "show-log-updated", serde_json::json!({}));
            }
        }
    }
    emit_to_label(app, &slot.label, event, payload);
}

/// Record the cue a GO fired in the show log: the UI learns of it from
/// `playhead-moved` rather than `cue-state-changed`, so it isn't seen there.
pub fn log_cue_started(app: &tauri::AppHandle, slot: &WorkspaceSlot, cue_id: uuid::Uuid) {
    if let Ok(mut log) = slot.show_log.lock() {
        log.record(Some(cue_id), crate::show::show_log::ShowEvent::Started);
    }
    emit_to_label(app, &slot.label, "show-log-updated", serde_json::json!({}));
}

/// Record Stop All or Panic in a workspace's show log.
pub fn log_show_event(
    app: &tauri::AppHandle,
    slot: &WorkspaceSlot,
    event: crate::show::show_log::ShowEvent,
) {
    if let Ok(mut log) = slot.show_log.lock() {
        log.record(None, event);
    }
    emit_to_label(app, &slot.label, "show-log-updated", serde_json::json!({}));
}

/// [`emit_to_slot`] by window label.
pub fn emit_to_label<S: serde::Serialize + Clone>(
    app: &tauri::AppHandle,
    label: &str,
    event: &str,
    payload: S,
) {
    use tauri::{Emitter, EventTarget};
    let own = label.to_string();
    let _ = app.emit_filter(event, payload, |target| match target {
        EventTarget::WebviewWindow { label }
        | EventTarget::Webview { label }
        | EventTarget::Window { label } => *label == own || !is_workspace_window(label),
        // App-level listeners (Rust side) and anything else: deliver.
        _ => true,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_and_closes_and_keeps_one() {
        let w = Workspaces::new(Workspace::new("A"));
        assert_eq!(w.len(), 1);
        let b = w.open(Workspace::new("B"));
        assert_eq!(b.label, "workspace-2");
        assert_eq!(b.number, 2);
        assert_eq!(w.len(), 2);
        assert!(w.close("workspace-2").is_some());
        assert!(w.close(MAIN_LABEL).is_none(), "the last workspace stays");
        assert_eq!(w.len(), 1);
        // Numbers are not reused.
        assert_eq!(w.open(Workspace::new("C")).number, 3);
    }

    #[test]
    fn routes_by_window_and_front() {
        let w = Workspaces::new(Workspace::new("A"));
        let b = w.open(Workspace::new("B"));
        assert!(w.front().is_main());
        w.focused(&b.label);
        assert_eq!(w.front().label, b.label);
        // A window with no workspace leaves the front alone…
        w.focused("preferences");
        assert_eq!(w.front().label, b.label);
        // …and its commands go to the front workspace.
        assert_eq!(w.for_window("preferences").label, b.label);
        assert!(w.for_window(MAIN_LABEL).is_main());
        // Closing the front one falls back to the first.
        w.close(&b.label);
        assert!(w.front().is_main());
    }

    #[test]
    fn finds_by_osc_id_or_number() {
        let w = Workspaces::new(Workspace::new("A"));
        let b = w.open(Workspace::new("B"));
        assert_eq!(w.for_uid(&b.uid).unwrap().label, b.label);
        assert_eq!(w.for_uid("2").unwrap().label, b.label);
        assert!(w.for_uid("nope").is_none());
    }

    #[test]
    fn finds_by_name_too() {
        let w = Workspaces::new(Workspace::new("Main Show"));
        let b = w.open(Workspace::new("Preshow"));
        assert_eq!(w.find("preshow").unwrap().label, b.label);
        assert!(w.find("Main Show").unwrap().is_main());
        assert_eq!(w.find(&b.uid).unwrap().label, b.label);
        assert!(w.find("nothing").is_none());
    }

    #[test]
    fn sync_follows_the_first_workspace_not_the_front_one() {
        let w = Workspaces::new(Workspace::new("Main Show"));
        let b = w.open(Workspace::new("Preshow"));
        w.focused(&b.label);
        assert_eq!(w.front().label, b.label);
        assert!(
            w.primary().is_main(),
            "focus never moves sync to another show"
        );
        let main = w.primary().label.clone();
        w.close(&main);
        assert_eq!(w.primary().label, b.label, "the next open one takes over");
    }

    #[test]
    fn workspace_windows() {
        assert!(is_workspace_window("main"));
        assert!(is_workspace_window("workspace-7"));
        assert!(!is_workspace_window("preferences"));
        assert!(!is_workspace_window("mixer"));
    }
}
