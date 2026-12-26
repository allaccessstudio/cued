//! Bring the running show in line with a target version, touching only what
//! differs.
//!
//! Used by live collaboration on both sides: the main merges an editor's edit,
//! and an editor takes in the main's latest show. Unlike loading a show, this
//! keeps the undo history, the playheads, playing cues and decoded audio:
//!
//! * only cues whose JSON changed are rebuilt; the others are the same
//!   objects as before;
//! * a cue that is playing is not swapped under the operator's feet: its new
//!   version waits ("held") until it stops — see [`apply_held`];
//! * decoded audio carries over to a rebuilt cue when its file did not change;
//!   new files decode in the background.

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use uuid::Uuid;

use super::collab::{self, EditPatch};
use crate::cue::decoded_audio::{
    apply_decoded_audio, collect_decoded_audio, media_cues_needing_decode,
};
use crate::cue::traits::Cue;
use crate::cue::types::CueState;
use crate::show::workspace::Workspace;
use crate::state::app_state::AppState;

/// Cues whose new version is waiting for them to stop: cue id → (list id,
/// new JSON, or `None` = remove).
pub type Held = HashMap<Uuid, (Uuid, Option<Value>)>;

/// The current show as JSON (absolute media paths).
pub fn current_doc(state: &AppState) -> Result<Value, String> {
    let slot = state.primary();
    let json = slot
        .workspace
        .lock()
        .map_err(|e| e.to_string())?
        .to_recovery_json()
        .map_err(|e| e.to_string())?;
    serde_json::from_str(&json).map_err(|e| e.to_string())
}

/// Make the running show match `target`, except for the top-level cues listed
/// in `skip`. Returns cues that were playing and so are held.
pub fn reconcile(
    state: &AppState,
    app: &tauri::AppHandle,
    target: &Value,
    skip: &HashSet<String>,
) -> Result<Held, String> {
    apply_with(state, app, skip, |_| target.clone())
}

/// Merge an editor's edit into the main's show. Cues the edit repeats
/// unchanged are not rebuilt.
pub fn merge_edit(
    state: &AppState,
    app: &tauri::AppHandle,
    patch: &EditPatch,
) -> Result<Held, String> {
    apply_with(state, app, &HashSet::new(), |current| {
        let mut t = current.clone();
        collab::apply(&mut t, patch);
        t
    })
}

/// Build the target from the current show and apply the difference — all
/// under the workspace lock, so a local edit landing at the same moment is
/// never undone.
fn apply_with(
    state: &AppState,
    app: &tauri::AppHandle,
    skip: &HashSet<String>,
    make_target: impl FnOnce(&Value) -> Value,
) -> Result<Held, String> {
    let slot = state.primary();
    // Lock order: registry → workspace.
    let registry = state.registry.lock().map_err(|e| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let current: Value = serde_json::from_str(&ws.to_recovery_json().map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let target = make_target(&current);
    let patch = collab::diff(&current, &target, skip);
    if patch.is_empty() {
        return Ok(Held::new());
    }
    let text = serde_json::to_string(&target).map_err(|e| e.to_string())?;
    let mut fresh =
        Workspace::from_json_str(&text, None, &registry).map_err(|e| format!("{e:#}"))?;
    let chains_before = crate::commands::plugin_cmds::chains_fingerprint(&ws);
    let scripts_before = crate::cue::script_cue::script_fingerprint(&ws.cue_lists);

    let mut held = Held::new();
    let mut to_decode = Vec::new();
    let mut lists_changed = false;
    let mut outputs_changed = false;
    let mut dmx_changed = false;
    let mut prefs_changed = false;

    for key in patch.top.keys() {
        match key.as_str() {
            "workspace" => {
                ws.metadata.name = fresh.metadata.name.clone();
                lists_changed = true;
            }
            "output_patches" => std::mem::swap(&mut ws.output_patches, &mut fresh.output_patches),
            "default_output_patch" => ws.default_output_patch_id = fresh.default_output_patch_id,
            "osc_patches" => std::mem::swap(&mut ws.osc_patches, &mut fresh.osc_patches),
            "video_outputs" => {
                std::mem::swap(&mut ws.video_outputs, &mut fresh.video_outputs);
                outputs_changed = true;
            }
            "input_patches" => std::mem::swap(&mut ws.input_patches, &mut fresh.input_patches),
            "universe_outputs" => {
                std::mem::swap(&mut ws.universe_outputs, &mut fresh.universe_outputs);
                dmx_changed = true;
            }
            "fixtures" => std::mem::swap(&mut ws.fixtures, &mut fresh.fixtures),
            "fixture_groups" => std::mem::swap(&mut ws.fixture_groups, &mut fresh.fixture_groups),
            "cue_templates" => std::mem::swap(&mut ws.cue_templates, &mut fresh.cue_templates),
            "output_inserts" => std::mem::swap(&mut ws.output_inserts, &mut fresh.output_inserts),
            "preferences" => {
                std::mem::swap(&mut ws.preferences, &mut fresh.preferences);
                prefs_changed = true;
                outputs_changed = true;
            }
            other => log::debug!("[collab] ignoring unknown section {other}"),
        }
    }

    for lp in &patch.lists {
        let Ok(list_id) = lp.id.parse::<Uuid>() else {
            continue;
        };
        if lp.removed {
            let playing = ws
                .cue_list_by_id(list_id)
                .is_some_and(|l| l.cues.iter().any(|c| c.state() != CueState::Standby));
            // Never remove the last list, nor one that is playing right now
            // (it goes with the next edit after it stops).
            if ws.cue_lists.len() > 1 && !playing {
                ws.cue_lists.retain(|l| l.id != list_id);
                if ws.active_cue_list_id == list_id {
                    ws.active_cue_list_id = ws.cue_lists[0].id;
                }
                lists_changed = true;
            }
            continue;
        }
        let Some(fi) = fresh.cue_lists.iter().position(|l| l.id == list_id) else {
            continue;
        };
        let Some(wi) = ws.cue_lists.iter().position(|l| l.id == list_id) else {
            let list = fresh.cue_lists.remove(fi);
            for c in &list.cues {
                to_decode.extend(media_cues_needing_decode(c.as_ref()));
            }
            ws.cue_lists.push(list);
            lists_changed = true;
            continue;
        };
        let new_list = &mut fresh.cue_lists[fi];
        let list = &mut ws.cue_lists[wi];
        if !lp.fields.is_empty() {
            list.name = new_list.name.clone();
            list.mode = new_list.mode;
            list.tc_config = new_list.tc_config.clone();
            std::mem::swap(&mut list.tc_triggers, &mut new_list.tc_triggers);
            std::mem::swap(&mut list.midi_triggers, &mut new_list.midi_triggers);
            std::mem::swap(&mut list.hotkey_triggers, &mut new_list.hotkey_triggers);
            std::mem::swap(
                &mut list.wallclock_triggers,
                &mut new_list.wallclock_triggers,
            );
            std::mem::swap(&mut list.flagged, &mut new_list.flagged);
            lists_changed = true;
        }
        if lp.cues_set.is_empty() && lp.cues_removed.is_empty() && lp.order.is_none() {
            continue;
        }
        let changed: HashSet<Uuid> = lp
            .cues_set
            .iter()
            .filter_map(|c| c.get("id")?.as_str()?.parse().ok())
            .collect();
        let old_order: Vec<Uuid> = list.cues.iter().map(|c| c.id()).collect();
        let mut old: HashMap<Uuid, Box<dyn Cue>> =
            list.cues.drain(..).map(|c| (c.id(), c)).collect();
        let mut new_cues = Vec::with_capacity(new_list.cues.len());
        for mut cue in new_list.cues.drain(..) {
            let id = cue.id();
            match old.remove(&id) {
                Some(prev) if !changed.contains(&id) => new_cues.push(prev),
                Some(prev) if prev.state() != CueState::Standby => {
                    held.insert(id, (list_id, Some(cue.serialize())));
                    new_cues.push(prev);
                }
                Some(prev) => {
                    carry_audio(prev.as_ref(), cue.as_mut());
                    to_decode.extend(media_cues_needing_decode(cue.as_ref()));
                    new_cues.push(cue);
                }
                None => {
                    to_decode.extend(media_cues_needing_decode(cue.as_ref()));
                    new_cues.push(cue);
                }
            }
        }
        // Removed cues: gone, unless playing — then they stay until they stop.
        let mut leftovers: Vec<Box<dyn Cue>> = old.into_values().collect();
        leftovers.retain(|c| c.state() != CueState::Standby);
        for c in leftovers {
            held.insert(c.id(), (list_id, None));
            new_cues.push(c);
        }
        list.cues = new_cues;
        list.playhead_cue_id = playhead_after_merge(
            list.playhead_cue_id,
            &old_order,
            &list.cues.iter().map(|c| c.id()).collect::<Vec<_>>(),
        );
    }

    if prefs_changed {
        ws.sync_auto_renumber();
    }
    ws.mark_modified();
    let chains_changed = crate::commands::plugin_cmds::chains_fingerprint(&ws) != chains_before;
    // Every change applied here came from another machine.
    let scripts_after = crate::cue::script_cue::script_fingerprint(&ws.cue_lists);
    crate::cue::script_cue::guard_remote_scripts(&scripts_before, &scripts_after, app, "sync");
    crate::commands::plugin_cmds::rebuild_insert_buses(&ws);
    if lists_changed {
        crate::commands::cue_list_cmds::emit_cue_lists_changed(app, &slot, &ws);
    }
    let floating =
        ws.preferences.display.show_output_timer && ws.preferences.display.timer_floating;
    drop(ws);
    drop(registry);

    if outputs_changed {
        crate::commands::workspace_window_cmds::sync_video_outputs(
            &state.workspaces,
            &state.output_engine,
            true,
        );
        state.output_engine.set_floating_timer_visible(floating);
    }
    if dmx_changed {
        crate::commands::workspace_window_cmds::sync_dmx_outputs(state);
    }
    if chains_changed {
        crate::commands::plugin_cmds::apply_in_background(
            app.clone(),
            std::sync::Arc::clone(&slot),
        );
    }
    for (id, ty, path) in to_decode {
        crate::commands::preflight_cmds::spawn_media_preload(state, &slot, app, id, ty, path);
    }
    crate::state::workspaces::emit_to_slot(app, &slot, "workspace-modified", serde_json::json!({}));
    crate::state::workspaces::emit_to_slot(app, &slot, "cue-list-refresh", serde_json::json!({}));
    Ok(held)
}

/// Give `new` (and its children) the decoded audio of `old` wherever the file
/// is the same, so an edit to a cue's name never re-decodes its audio.
fn carry_audio(old: &dyn Cue, new: &mut dyn Cue) {
    let mut paths = HashMap::new();
    collect_paths(old, &mut paths);
    let mut decoded = collect_decoded_audio(old);
    let mut new_paths = HashMap::new();
    collect_paths(new, &mut new_paths);
    decoded.retain(|id, _| paths.contains_key(id) && paths.get(id) == new_paths.get(id));
    apply_decoded_audio(new, &decoded);
}

fn collect_paths(cue: &dyn Cue, out: &mut HashMap<Uuid, Option<std::path::PathBuf>>) {
    out.insert(cue.id(), cue.media_file_path().map(|p| p.to_path_buf()));
    if let Some(children) = cue.child_cues() {
        for c in children {
            collect_paths(c.as_ref(), out);
        }
    }
}

/// Swap in held cues that have stopped. Returns what is still held.
/// Where the playhead stands after another machine changed a cue list, so a
/// collaborator's edit behaves like the same edit made here:
/// - its cue is still there: unchanged;
/// - its cue was deleted: the next surviving cue after it (as a local delete
///   does), or the end of the list if none follows — never silently jumping
///   to "End of the cue list" with cues still to run;
/// - it was at the end and cues were added: the first added cue (as adding a
///   cue here does), so a show built remotely stands by on its first cue.
pub(crate) fn playhead_after_merge(
    playhead: Option<Uuid>,
    old_order: &[Uuid],
    new_order: &[Uuid],
) -> Option<Uuid> {
    match playhead {
        Some(p) if new_order.contains(&p) => Some(p),
        Some(p) => {
            let at = old_order
                .iter()
                .position(|c| *c == p)
                .unwrap_or(old_order.len());
            old_order[at..]
                .iter()
                .skip(1)
                .find(|c| new_order.contains(c))
                .copied()
        }
        None => new_order.iter().find(|c| !old_order.contains(c)).copied(),
    }
}

pub fn apply_held(state: &AppState, app: &tauri::AppHandle, mut held: Held) -> Held {
    let slot = state.primary();
    if held.is_empty() {
        return held;
    }
    let Ok(registry) = state.registry.lock() else {
        return held;
    };
    let Ok(mut ws) = slot.workspace.lock() else {
        return held;
    };
    let mut done = Vec::new();
    let mut to_decode = Vec::new();
    for (id, (list_id, json)) in &held {
        let Some(list) = ws.cue_list_by_id_mut(*list_id) else {
            done.push(*id);
            continue;
        };
        let Some(pos) = list.cues.iter().position(|c| c.id() == *id) else {
            done.push(*id);
            continue;
        };
        if list.cues[pos].state() != CueState::Standby {
            continue;
        }
        match json {
            None => {
                list.cues.remove(pos);
                if list.playhead_cue_id == Some(*id) {
                    list.playhead_cue_id = None;
                }
            }
            Some(v) => match registry.from_json(v.clone()) {
                Ok(mut cue) => {
                    carry_audio(list.cues[pos].as_ref(), cue.as_mut());
                    to_decode.extend(media_cues_needing_decode(cue.as_ref()));
                    list.cues[pos] = cue;
                }
                Err(e) => log::warn!("[collab] held cue {id}: {e:#}"),
            },
        }
        done.push(*id);
    }
    if done.is_empty() {
        return held;
    }
    for id in &done {
        held.remove(id);
    }
    ws.mark_modified();
    crate::commands::plugin_cmds::rebuild_insert_buses(&ws);
    drop(ws);
    drop(registry);
    for (id, ty, path) in to_decode {
        crate::commands::preflight_cmds::spawn_media_preload(state, &slot, app, id, ty, path);
    }
    crate::state::workspaces::emit_to_slot(app, &slot, "workspace-modified", serde_json::json!({}));
    crate::state::workspaces::emit_to_slot(app, &slot, "cue-list-refresh", serde_json::json!({}));
    held
}

#[cfg(test)]
mod tests {
    use super::playhead_after_merge;
    use uuid::Uuid;

    #[test]
    fn playhead_follows_collaborators_edits_like_local_ones() {
        let [a, b, c, d] = [(); 4].map(|_| Uuid::new_v4());
        // Still there: unchanged, even if reordered.
        assert_eq!(
            playhead_after_merge(Some(b), &[a, b, c], &[c, b, a]),
            Some(b)
        );
        // Standby cue deleted: the next surviving cue.
        assert_eq!(playhead_after_merge(Some(b), &[a, b, c], &[a, c]), Some(c));
        // ...skipping cues deleted with it.
        assert_eq!(
            playhead_after_merge(Some(b), &[a, b, c, d], &[a, d]),
            Some(d)
        );
        // Nothing after it: end of the list.
        assert_eq!(playhead_after_merge(Some(c), &[a, b, c], &[a, b]), None);
        // Empty show filled in by an editor: first new cue.
        assert_eq!(playhead_after_merge(None, &[], &[a, b]), Some(a));
        // At the end and a cue is added: the added cue, as locally.
        assert_eq!(playhead_after_merge(None, &[a], &[a, b]), Some(b));
        // At the end, nothing added: stays at the end.
        assert_eq!(playhead_after_merge(None, &[a, b], &[b, a]), None);
    }
}
