//! Output inserts: CLAP plug-ins on the main output (see `crate::plugins`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{Emitter, Manager, State};

use crate::plugins::bus::{helper_command, scan, PluginBus};
use crate::plugins::clap::{find_plugin_files, PluginInfo};
use crate::plugins::helper::InsertSpec;
use crate::plugins::plugin_dirs as standard_dirs;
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

/// Last load result per insert (parameters / errors), for the UI.
fn last_reply() -> &'static Mutex<serde_json::Value> {
    static S: std::sync::OnceLock<Mutex<serde_json::Value>> = std::sync::OnceLock::new();
    S.get_or_init(|| Mutex::new(serde_json::json!({})))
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

/// Start (or reuse) the helper and load `chain`. Returns the helper's reply
/// (parameters and per-insert errors).
pub fn apply_chain(state: &AppState, chain: &[InsertSpec]) -> Result<serde_json::Value, String> {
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
    if resolved.is_empty() {
        crate::plugins::set_output_bus(None);
        let reply = serde_json::json!({ "params": chain.iter().map(|_| serde_json::json!([])).collect::<Vec<_>>(), "errors": skipped });
        *last_reply().lock().map_err(|e| e.to_string())? = reply.clone();
        return Ok(reply);
    }
    let channels = state.audio_engine.output_channels().max(2) as usize;
    let rate = state.audio_engine.sample_rate().max(8000);
    let current = crate::plugins::OUTPUT_BUS.load_full();
    let bus: Arc<PluginBus> = match current {
        Some(b) if b.is_alive() => b,
        _ => {
            let cmd = helper_command().map_err(|e| e.to_string())?;
            PluginBus::start(cmd, channels, MAX_FRAMES, rate).map_err(|e| e.to_string())?
        }
    };
    let reply = bus.set_chain(&resolved).map_err(|e| e.to_string())?;
    crate::plugins::set_output_bus(Some(bus));
    // Line the helper's answers up with the show's chain (skipped inserts
    // have no parameters).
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
    *last_reply().lock().map_err(|e| e.to_string())? = merged.clone();
    Ok(merged)
}

/// Load the open show's inserts off the UI thread (show open / new).
pub fn apply_in_background(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        let chain = state
            .workspace
            .lock()
            .map(|w| w.output_inserts.clone())
            .unwrap_or_default();
        if chain.is_empty() {
            crate::plugins::set_output_bus(None);
            return;
        }
        if let Err(e) = apply_chain(&state, &chain) {
            log::warn!("[plugins] {e}");
        }
        let _ = app.emit("plugins-changed", serde_json::json!({}));
    });
}

/// Find CLAP plug-ins in the standard folders (each file in its own helper).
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

/// The show's output inserts, their parameters and the helper's state.
#[tauri::command]
pub fn get_output_inserts(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let chain = state
        .workspace
        .lock()
        .map_err(|e| e.to_string())?
        .output_inserts
        .clone();
    let bus = crate::plugins::OUTPUT_BUS.load_full();
    let reply = last_reply().lock().map_err(|e| e.to_string())?.clone();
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

/// Replace the output inserts (and load them).
#[tauri::command]
pub async fn set_output_inserts(
    chain: Vec<InsertSpec>,
    app_handle: tauri::AppHandle,
) -> Result<serde_json::Value, String> {
    let app = app_handle.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        {
            let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;
            ws.output_inserts = chain.clone();
            ws.mark_modified();
        }
        let r = apply_chain(&state, &chain);
        let _ = app.emit("workspace-modified", serde_json::json!({}));
        r
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Change one parameter of insert `slot` (live; saved with the show).
#[tauri::command]
pub fn set_insert_param(
    slot: usize,
    id: u32,
    value: f64,
    state: State<'_, AppState>,
) -> Result<(), String> {
    {
        let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;
        let spec = ws.output_inserts.get_mut(slot).ok_or("No such insert")?;
        spec.params.insert(id, value);
        ws.mark_modified();
    }
    if let Ok(mut r) = last_reply().lock() {
        if let Some(list) = r["params"][slot].as_array_mut() {
            for p in list.iter_mut().filter(|p| p["id"] == id) {
                p["value"] = serde_json::json!(value);
            }
        }
    }
    // The helper's slot index skips inserts that could not load.
    let helper_slot = {
        let r = last_reply().lock().map_err(|e| e.to_string())?;
        (0..slot).filter(|i| r["errors"][*i].is_null()).count()
    };
    if let Some(bus) = crate::plugins::OUTPUT_BUS.load_full() {
        bus.set_param(helper_slot, id, value)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Bypass insert `slot` on or off.
#[tauri::command]
pub fn set_insert_bypass(slot: usize, on: bool, state: State<'_, AppState>) -> Result<(), String> {
    {
        let mut ws = state.workspace.lock().map_err(|e| e.to_string())?;
        let spec = ws.output_inserts.get_mut(slot).ok_or("No such insert")?;
        spec.bypass = on;
        ws.mark_modified();
    }
    let helper_slot = {
        let r = last_reply().lock().map_err(|e| e.to_string())?;
        (0..slot).filter(|i| r["errors"][*i].is_null()).count()
    };
    if let Some(bus) = crate::plugins::OUTPUT_BUS.load_full() {
        bus.set_bypass(helper_slot, on).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Open insert `slot`'s own editor window.
#[tauri::command]
pub async fn open_insert_editor(slot: usize) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let helper_slot = {
            let r = last_reply().lock().map_err(|e| e.to_string())?;
            if !r["errors"][slot].is_null() {
                return Err("this plug-in isn't loaded".to_string());
            }
            (0..slot).filter(|i| r["errors"][*i].is_null()).count()
        };
        let bus = crate::plugins::OUTPUT_BUS
            .load_full()
            .ok_or("plug-ins aren't running")?;
        bus.open_editor(helper_slot).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Restart the helper (after a plug-in crashed) and reload the inserts.
#[tauri::command]
pub async fn restart_plugins(app_handle: tauri::AppHandle) -> Result<serde_json::Value, String> {
    crate::plugins::set_output_bus(None);
    let app = app_handle.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let chain = state
            .workspace
            .lock()
            .map_err(|e| e.to_string())?
            .output_inserts
            .clone();
        apply_chain(&state, &chain)
    })
    .await
    .map_err(|e| e.to_string())?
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
