//! Output inserts: CLAP plug-ins on the main output (see `crate::plugins`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{Emitter, Manager, State};

use crate::plugins::bus::{helper_command, scan, PluginBus, PluginHost};
use crate::plugins::clap::{find_plugin_files, PluginInfo};
use crate::plugins::helper::InsertSpec;
use crate::plugins::plugin_dirs as standard_dirs;
use crate::show::workspace::Workspace;
use crate::state::app_state::AppState;

/// Frames per exchange slot: larger than any device buffer Cued opens.
const MAX_FRAMES: usize = 8192;

#[derive(Debug, Clone, Serialize, Default)]
pub struct ScanResult {
    pub plugins: Vec<PluginInfo>,
    /// (file, reason) for files that couldn't be listed.
    pub problems: Vec<(String, String)>,
    pub dirs: Vec<String>,
}

fn last_scan() -> &'static Mutex<ScanResult> {
    static S: std::sync::OnceLock<Mutex<ScanResult>> = std::sync::OnceLock::new();
    S.get_or_init(Default::default)
}

/// A show may only load plug-ins from the standard plug-in folders: a file
/// from elsewhere would let a show file run arbitrary code. A path from
/// another machine is matched by file name inside this machine's folders.
pub fn resolve_insert_path(path: &Path) -> Result<PathBuf, String> {
    let dirs: Vec<PathBuf> = standard_dirs()
        .into_iter()
        .filter_map(|d| d.canonicalize().ok())
        .collect();
    if let Ok(real) = path.canonicalize() {
        if dirs.iter().any(|d| real.starts_with(d)) {
            return Ok(real);
        }
    }
    let name = path.file_name().ok_or("no file name")?;
    find_plugin_files(&dirs)
        .into_iter()
        .find(|p| p.file_name() == Some(name))
        .ok_or_else(|| {
            format!(
                "{} is not installed in a plug-in folder on this machine",
                name.to_string_lossy()
            )
        })
}

/// Where a chain lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Deserialize, Serialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum Target {
    /// The main output (all of outputs 1–2, before the master fader).
    Output,
    /// An output patch.
    Patch(uuid::Uuid),
    /// An audio cue.
    Cue(uuid::Uuid),
}

/// Helpers for patch and cue chains (the output's is `plugins::OUTPUT_BUS`).
fn helpers() -> &'static Mutex<HashMap<Target, Arc<PluginBus>>> {
    static S: std::sync::OnceLock<Mutex<HashMap<Target, Arc<PluginBus>>>> =
        std::sync::OnceLock::new();
    S.get_or_init(Default::default)
}

/// Last load result (parameters / errors) per target, for the UI.
fn replies() -> &'static Mutex<HashMap<Target, serde_json::Value>> {
    static S: std::sync::OnceLock<Mutex<HashMap<Target, serde_json::Value>>> =
        std::sync::OnceLock::new();
    S.get_or_init(Default::default)
}

fn reply_for(target: Target) -> serde_json::Value {
    replies()
        .lock()
        .ok()
        .and_then(|r| r.get(&target).cloned())
        .unwrap_or_else(|| serde_json::json!({}))
}

fn helper_for(target: Target) -> Option<Arc<PluginBus>> {
    match target {
        Target::Output => crate::plugins::OUTPUT_BUS.load_full(),
        t => helpers().lock().ok()?.get(&t).cloned(),
    }
}

fn audio_cue_json(ws: &Workspace, id: uuid::Uuid) -> Option<serde_json::Value> {
    ws.cue_lists
        .iter()
        .find_map(|l| l.get_recursive(&id))
        .map(|c| c.serialize())
}

/// The chain stored in the show for `target`.
pub fn chain_of(ws: &Workspace, target: Target) -> Vec<InsertSpec> {
    match target {
        Target::Output => ws.output_inserts.clone(),
        Target::Patch(id) => ws
            .output_patches
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.inserts.clone())
            .unwrap_or_default(),
        Target::Cue(id) => audio_cue_json(ws, id)
            .and_then(|j| {
                serde_json::from_value(j.get("inserts").cloned().unwrap_or_default()).ok()
            })
            .unwrap_or_default(),
    }
}

/// Every target in the show that has a chain.
/// Every effect chain in the show, as text — compared before and after a
/// collaborator's edit to know whether helpers need reloading.
pub fn chains_fingerprint(ws: &Workspace) -> String {
    let all: Vec<_> = targets_with_chains(ws)
        .into_iter()
        .map(|t| (format!("{t:?}"), chain_of(ws, t)))
        .collect();
    serde_json::to_string(&all).unwrap_or_default()
}

/// The one helper process hosting every chain (started on first use, and
/// again after a crash or a sample-rate change).
fn shared_host(rate: u32) -> Result<Arc<PluginHost>, String> {
    static HOST: Mutex<Option<std::sync::Weak<PluginHost>>> = Mutex::new(None);
    let mut slot = HOST.lock().map_err(|e| e.to_string())?;
    if let Some(h) = slot.as_ref().and_then(|w| w.upgrade()) {
        if h.is_alive() && h.sample_rate() == rate {
            return Ok(h);
        }
    }
    let cmd = helper_command().map_err(|e| e.to_string())?;
    let h = PluginHost::start(cmd, rate).map_err(|e| e.to_string())?;
    *slot = Some(Arc::downgrade(&h));
    Ok(h)
}

fn targets_with_chains(ws: &Workspace) -> Vec<Target> {
    let mut out = Vec::new();
    if !ws.output_inserts.is_empty() {
        out.push(Target::Output);
    }
    out.extend(
        ws.output_patches
            .iter()
            .filter(|p| !p.inserts.is_empty())
            .map(|p| Target::Patch(p.id)),
    );
    fn walk(cues: &[Box<dyn crate::cue::traits::Cue>], out: &mut Vec<Target>) {
        for c in cues {
            let j = c.serialize();
            if j.get("inserts")
                .and_then(|v| v.as_array())
                .is_some_and(|a| !a.is_empty())
            {
                out.push(Target::Cue(c.id()));
            }
            if let Some(ch) = c.child_cues() {
                walk(ch, out);
            }
        }
    }
    for l in &ws.cue_lists {
        walk(&l.cues, &mut out);
    }
    out
}

/// Rebuild the audio thread's insert buses from the running helpers and the
/// show's routing (cheap; no helpers are started).
pub fn rebuild_insert_buses(ws: &Workspace) {
    use crate::plugins::insert_bus::{set_all_buses, BusKey, InsertBus};
    let Ok(h) = helpers().lock() else { return };
    let engine = AUDIO_ENGINE.get();
    // A patch's channels, and the device stream it plays on (None = main).
    let patch_of = |pid: Option<uuid::Uuid>| -> (usize, usize, Option<String>) {
        let p = pid
            .or(ws.default_output_patch_id)
            .and_then(|id| ws.output_patches.iter().find(|p| p.id == id));
        match p {
            Some(p) => {
                let l = p.channels.first().copied().unwrap_or(0) as usize;
                let r = p.channels.get(1).copied().map(|c| c as usize).unwrap_or(l);
                let dev = Some(p.device_id.as_str()).filter(|d| !d.is_empty());
                let on_main = match engine {
                    Some(e) => e.routes_to_main(dev),
                    None => dev.is_none(),
                };
                (l, r, if on_main { None } else { dev.map(String::from) })
            }
            None => (0, 1, None),
        }
    };
    let mut by_device: HashMap<Option<String>, Vec<Arc<InsertBus>>> = HashMap::new();
    for (target, bus) in h.iter() {
        if !bus.is_alive() {
            // A crashed helper: leave the bus out so the audio plays dry
            // through the normal routing.
            continue;
        }
        let (key, (l, r, device)) = match *target {
            Target::Patch(id) => (BusKey::Patch(id), patch_of(Some(id))),
            Target::Cue(id) => {
                let pid = audio_cue_json(ws, id).and_then(|j| {
                    j.get("output_patch_id")
                        .and_then(|v| v.as_str())
                        .and_then(|s| s.parse().ok())
                });
                (BusKey::Cue(id), patch_of(pid))
            }
            Target::Output => continue,
        };
        by_device
            .entry(device)
            .or_default()
            .push(Arc::new(InsertBus::new(key, bus.clone(), l, r)));
    }
    set_all_buses(by_device);
}

static AUDIO_ENGINE: std::sync::OnceLock<Arc<crate::engine::audio_engine::AudioEngine>> =
    std::sync::OnceLock::new();

/// The audio engine, to know which device each patch's effects run on.
pub fn set_audio_engine(engine: Arc<crate::engine::audio_engine::AudioEngine>) {
    let _ = AUDIO_ENGINE.set(engine);
}

/// Start (or reuse) `target`'s helper and load `chain`. Returns parameters
/// and per-insert errors, lined up with the show's chain.
pub fn apply_target(
    state: &AppState,
    target: Target,
    chain: &[InsertSpec],
) -> Result<serde_json::Value, String> {
    let mut resolved = Vec::new();
    let mut skipped: Vec<Option<String>> = Vec::new();
    for spec in chain {
        match resolve_insert_path(&spec.path) {
            Ok(p) => {
                resolved.push(InsertSpec {
                    path: p,
                    ..spec.clone()
                });
                skipped.push(None);
            }
            Err(e) => skipped.push(Some(e)),
        }
    }
    let empty_reply = || serde_json::json!({ "params": chain.iter().map(|_| serde_json::json!([])).collect::<Vec<_>>(), "errors": skipped });
    if resolved.is_empty() {
        match target {
            Target::Output => crate::plugins::set_output_bus(None),
            t => {
                if let Ok(mut h) = helpers().lock() {
                    h.remove(&t);
                }
            }
        }
        let reply = empty_reply();
        replies()
            .lock()
            .map_err(|e| e.to_string())?
            .insert(target, reply.clone());
        return Ok(reply);
    }
    let rate = state.audio_engine.sample_rate().max(8000);
    let channels = match target {
        Target::Output => state.audio_engine.output_channels().max(2) as usize,
        _ => 2,
    };
    let bus = match helper_for(target) {
        Some(b) if b.is_alive() && b.host().sample_rate() == rate => b,
        _ => shared_host(rate)?
            .add_chain(channels, MAX_FRAMES)
            .map_err(|e| e.to_string())?,
    };
    let reply = bus.set_chain(&resolved).map_err(|e| e.to_string())?;
    match target {
        Target::Output => crate::plugins::set_output_bus(Some(bus)),
        t => {
            helpers().lock().map_err(|e| e.to_string())?.insert(t, bus);
        }
    }
    let mut params = Vec::new();
    let mut errors = Vec::new();
    let mut it = 0usize;
    for skip in &skipped {
        match skip {
            Some(e) => {
                params.push(serde_json::json!([]));
                errors.push(serde_json::json!(e));
            }
            None => {
                params.push(reply["params"][it].clone());
                errors.push(reply["errors"][it].clone());
                it += 1;
            }
        }
    }
    let merged = serde_json::json!({ "params": params, "errors": errors });
    replies()
        .lock()
        .map_err(|e| e.to_string())?
        .insert(target, merged.clone());
    Ok(merged)
}

/// Load every chain in the open show off the UI thread (show open / new),
/// and stop helpers whose chains are gone.
pub fn apply_in_background(
    app: tauri::AppHandle,
    slot: std::sync::Arc<crate::state::WorkspaceSlot>,
) {
    std::thread::spawn(move || {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        let (targets, chains) = {
            let Ok(ws) = slot.workspace.lock() else {
                return;
            };
            let t = targets_with_chains(&ws);
            let c: Vec<_> = t.iter().map(|t| chain_of(&ws, *t)).collect();
            (t, c)
        };
        if !targets.contains(&Target::Output) {
            crate::plugins::set_output_bus(None);
        }
        if let Ok(mut h) = helpers().lock() {
            h.retain(|t, _| targets.contains(t));
        }
        for (t, c) in targets.iter().zip(&chains) {
            if let Err(e) = apply_target(&state, *t, c) {
                log::warn!("[plugins] {t:?}: {e}");
            }
        }
        if let Ok(ws) = slot.workspace.lock() {
            rebuild_insert_buses(&ws);
        }
        let _ = app.emit("plugins-changed", serde_json::json!({}));
    });
}

/// Find CLAP / VST3 plug-ins in the standard folders (each file in its own helper).
#[tauri::command]
pub async fn scan_plugins() -> Result<ScanResult, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let dirs = standard_dirs();
        let files = find_plugin_files(&dirs);
        let (plugins, problems) = scan(&files);
        let result = ScanResult {
            plugins,
            problems: problems
                .into_iter()
                .map(|(p, e)| (p.display().to_string(), e))
                .collect(),
            dirs: dirs.iter().map(|d| d.display().to_string()).collect(),
        };
        if let Ok(mut s) = last_scan().lock() {
            *s = result.clone();
        }
        result
    })
    .await
    .map_err(|e| e.to_string())
}

/// A chain, its parameters and its helper's state.
#[tauri::command]
pub fn get_inserts(
    target: Target,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<serde_json::Value, String> {
    let slot = state.slot(&window);
    let chain = chain_of(&*slot.workspace.lock().map_err(|e| e.to_string())?, target);
    let bus = helper_for(target);
    let reply = reply_for(target);
    Ok(serde_json::json!({
        "inserts": chain,
        "params": reply.get("params").cloned().unwrap_or_default(),
        "errors": reply.get("errors").cloned().unwrap_or_default(),
        "running": bus.as_ref().is_some_and(|b| b.is_alive()),
        "started": bus.is_some(),
        "late_blocks": bus.as_ref().map(|b| b.late_blocks()).unwrap_or(0),
        "known": last_scan().lock().map(|s| s.plugins.clone()).unwrap_or_default(),
    }))
}

/// Replace a chain (saved with the show) and load it.
#[tauri::command]
pub async fn set_inserts(
    target: Target,
    chain: Vec<InsertSpec>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<serde_json::Value, String> {
    let slot = app_handle.state::<AppState>().slot(&window);
    let app = app_handle.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        match target {
            Target::Output => {
                let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
                ws.output_inserts = chain.clone();
                ws.mark_modified();
            }
            Target::Patch(id) => {
                let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
                let p = ws
                    .output_patches
                    .iter_mut()
                    .find(|p| p.id == id)
                    .ok_or("Output patch not found")?;
                p.inserts = chain.clone();
                ws.mark_modified();
            }
            Target::Cue(id) => {
                crate::commands::cue_cmds::update_cue(
                    id.to_string(),
                    serde_json::json!({ "inserts": chain }),
                    state.clone(),
                    app.clone(),
                    window.clone(),
                )?;
            }
        }
        let r = apply_target(&state, target, &chain);
        if let Ok(ws) = slot.workspace.lock() {
            rebuild_insert_buses(&ws);
        }
        crate::state::workspaces::emit_to_slot(
            &app,
            &slot,
            "workspace-modified",
            serde_json::json!({}),
        );
        r
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The helper's slot for show slot `slot` (inserts that failed to load are
/// not in the helper's chain).
fn helper_slot(target: Target, slot: usize) -> Result<usize, String> {
    let r = reply_for(target);
    if !r["errors"][slot].is_null() {
        return Err("this plug-in isn't loaded".into());
    }
    Ok((0..slot).filter(|i| r["errors"][*i].is_null()).count())
}

fn edit_spec(
    state: &AppState,
    ws_slot: &crate::state::WorkspaceSlot,
    target: Target,
    slot: usize,
    f: impl FnOnce(&mut InsertSpec),
) -> Result<(), String> {
    match target {
        Target::Output | Target::Patch(_) => {
            let mut ws = ws_slot.workspace.lock().map_err(|e| e.to_string())?;
            let list = match target {
                Target::Output => &mut ws.output_inserts,
                Target::Patch(id) => {
                    &mut ws
                        .output_patches
                        .iter_mut()
                        .find(|p| p.id == id)
                        .ok_or("Output patch not found")?
                        .inserts
                }
                Target::Cue(_) => unreachable!(),
            };
            f(list.get_mut(slot).ok_or("No such insert")?);
            ws.mark_modified();
            Ok(())
        }
        Target::Cue(id) => {
            // Cue chains are stored on the cue; edit through its JSON.
            let registry = state.registry.lock().map_err(|e| e.to_string())?;
            let mut ws = ws_slot.workspace.lock().map_err(|e| e.to_string())?;
            let mut chain = chain_of(&ws, target);
            f(chain.get_mut(slot).ok_or("No such insert")?);
            crate::commands::cue_cmds::apply_cue_properties(
                state,
                &registry,
                &mut ws,
                id,
                &serde_json::json!({ "inserts": chain }),
                crate::commands::cue_cmds::MergePolicy::AllKeys,
            )?;
            ws.mark_modified();
            Ok(())
        }
    }
}

/// Change one parameter (live; saved with the show).
#[tauri::command]
pub fn set_insert_param(
    target: Target,
    slot: usize,
    id: u32,
    value: f64,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let ws_slot = state.slot(&window);
    edit_spec(&state, &ws_slot, target, slot, |s| {
        s.params.insert(id, value);
    })?;
    if let Ok(mut r) = replies().lock() {
        if let Some(list) = r
            .get_mut(&target)
            .and_then(|v| v["params"][slot].as_array_mut())
        {
            for p in list.iter_mut().filter(|p| p["id"] == id) {
                p["value"] = serde_json::json!(value);
            }
        }
    }
    let hs = helper_slot(target, slot)?;
    if let Some(bus) = helper_for(target) {
        bus.set_param(hs, id, value).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Bypass an insert on or off.
#[tauri::command]
pub fn set_insert_bypass(
    target: Target,
    slot: usize,
    on: bool,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let ws_slot = state.slot(&window);
    edit_spec(&state, &ws_slot, target, slot, |s| s.bypass = on)?;
    let hs = helper_slot(target, slot)?;
    if let Some(bus) = helper_for(target) {
        bus.set_bypass(hs, on).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Open an insert's own editor window.
#[tauri::command]
pub async fn open_insert_editor(target: Target, slot: usize) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let hs = helper_slot(target, slot)?;
        let bus = helper_for(target).ok_or("plug-ins aren't running")?;
        bus.open_editor(hs).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Restart crashed helpers and reload every chain.
#[tauri::command]
pub async fn restart_plugins(
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = app_handle.state::<AppState>().slot(&window);
    if crate::plugins::OUTPUT_BUS
        .load()
        .as_ref()
        .is_some_and(|b| !b.is_alive())
    {
        crate::plugins::set_output_bus(None);
    }
    if let Ok(mut h) = helpers().lock() {
        h.retain(|_, b| b.is_alive());
    }
    apply_in_background(app_handle, slot);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_only_load_plugins_from_plugin_folders() {
        let base = std::env::temp_dir().join(format!("cued-plugdirs-{}", std::process::id()));
        let folder = base.join("clap");
        let elsewhere = base.join("downloads");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(folder.join("Verb.clap"), b"x").unwrap();
        std::fs::write(elsewhere.join("Evil.clap"), b"x").unwrap();
        std::env::set_var("CLAP_PATH", &folder);

        assert!(resolve_insert_path(&folder.join("Verb.clap")).is_ok());
        let err = resolve_insert_path(&elsewhere.join("Evil.clap")).unwrap_err();
        assert!(err.contains("not installed in a plug-in folder"), "{err}");
        // A path from another machine resolves by name inside this one's folders.
        let moved = resolve_insert_path(Path::new("/Volumes/Other/CLAP/Verb.clap")).unwrap();
        assert_eq!(moved.file_name().unwrap(), "Verb.clap");

        std::env::remove_var("CLAP_PATH");
        std::fs::remove_dir_all(base).ok();
    }
}
