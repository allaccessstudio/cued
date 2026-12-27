//! Tauri commands for audio device and Output Patch management.
//!
//! Output Patches live in the **workspace** (`ws.output_patches`) — the same
//! table `CueContext::resolve_patch` reads at GO time — so edits here are
//! persisted in the `.cued` file and affect playback immediately.

use tauri::{Emitter, Manager, State};
use uuid::Uuid;

use crate::{
    engine::{
        audio_input,
        device_manager::{DeviceInfo, OutputPatch},
    },
    state::AppState,
};

/// Return the audio output devices Output Patches may target.
///
/// DAW convention (Ableton-style): the selected backend defines the output
/// universe.  On the ASIO backend only ASIO drivers are listed — their WASAPI
/// endpoints are held exclusively by ASIO anyway, and the patch channels route
/// inside the full-width main ASIO stream.  On shared backends the normal
/// WASAPI/CoreAudio/ALSA devices are listed (no ASIO entries).
/// `backend` overrides the persisted one so the Preferences panel can show the
/// device universe of the backend **currently selected in the UI**, before it
/// has been applied — switching the Backend dropdown to ASIO used to keep
/// listing WASAPI endpoints until Apply was clicked, which made it look as
/// though ASIO patches were impossible.
#[tauri::command]
pub fn list_output_devices(
    backend: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<DeviceInfo>, String> {
    #[cfg(target_os = "linux")]
    use crate::engine::device_manager::linux_devices;

    // Build ALSA fallback from the engine's cached device list.
    let fallback = {
        let engine = &state.audio_engine;
        let mgr = engine.device_manager.lock().map_err(|e| e.to_string())?;
        mgr.devices().to_vec()
    };

    // Linux lists ALSA/PipeWire devices whatever backend the panel shows.
    #[cfg(target_os = "linux")]
    let _ = backend;
    #[cfg(target_os = "linux")]
    return Ok(linux_devices(false, fallback));
    #[cfg(not(target_os = "linux"))]
    {
        use crate::preferences::AudioBackend;
        let config = crate::machine_config::load();
        // What the operator is looking at wins over what is running.
        let selected = match backend.as_deref() {
            Some("asio") => AudioBackend::Asio,
            Some("wasapi_exclusive") => AudioBackend::WasapiExclusive,
            Some("wasapi_shared") => AudioBackend::WasapiShared,
            Some("system_default") => AudioBackend::SystemDefault,
            _ => config.backend,
        };

        // ASIO selected but not applied: the engine does not hold the driver
        // yet, so the live stream cannot describe it. Read the driver list
        // from the registry — fast, no cpal, safe to call either way.
        #[cfg(all(windows, feature = "asio-support"))]
        if matches!(selected, AudioBackend::Asio) && !matches!(config.backend, AudioBackend::Asio) {
            return Ok(crate::commands::preferences_cmds::list_asio_drivers_from_registry());
        }

        if cfg!(all(windows, feature = "asio-support")) && matches!(selected, AudioBackend::Asio) {
            // ASIO drivers are single-client and already held by the engine's
            // main stream — re-enumerating the ASIO host here fails or hangs.
            // Build the entry from the live stream state instead: same id as
            // `current_device_id` (→ patches route inside the full-width main
            // mix) with the open stream's real channel count.
            if let Some(id) = config.device_id.filter(|d| !d.is_empty()) {
                return Ok(vec![DeviceInfo {
                    name: format!("{id} (ASIO)"),
                    id,
                    channels: state.audio_engine.output_channels() as u16,
                    sample_rate: state.audio_engine.sample_rate(),
                }]);
            }
        }
        Ok(fallback)
    }
}

/// Return all available audio **input** devices (for Mic Cues / live capture).
///
/// Like output enumeration, the cpal input query is slow-to-hanging on Windows,
/// so it runs off the main thread and is time-bounded — the Preferences panel
/// never freezes on it.
#[tauri::command]
pub async fn list_input_devices() -> Result<Vec<DeviceInfo>, String> {
    let devices = tauri::async_runtime::spawn_blocking(|| {
        crate::engine::device_manager::run_bounded(
            crate::engine::device_manager::ENUM_TIMEOUT,
            audio_input::list_input_devices,
        )
        .unwrap_or_default()
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(devices)
}

/// Return the workspace's Output Patch table plus the default patch id.
#[derive(serde::Serialize)]
pub struct OutputPatchTable {
    pub patches: Vec<OutputPatch>,
    pub default_patch_id: Option<String>,
    /// Ids of muted patches (mixer state; not saved with the show).
    pub muted: Vec<String>,
    /// Ids of soloed patches.
    pub soloed: Vec<String>,
}

impl OutputPatchTable {
    fn of(ws: &crate::show::workspace::Workspace) -> Self {
        let ids = |f: fn(&OutputPatch) -> bool| {
            ws.output_patches
                .iter()
                .filter(|p| f(p))
                .map(|p| p.id.to_string())
                .collect()
        };
        Self {
            patches: ws.output_patches.clone(),
            default_patch_id: ws.default_output_patch_id.map(|id| id.to_string()),
            muted: ids(|p| p.muted),
            soloed: ids(|p| p.solo),
        }
    }
}

/// Return all configured Output Patches (workspace-level, persisted).
#[tauri::command]
pub fn get_output_patches(
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<OutputPatchTable, String> {
    let slot = state.slot(&window);
    let ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    Ok(OutputPatchTable::of(&ws))
}

/// Create or update an Output Patch in the workspace.
#[tauri::command]
pub fn set_output_patch(
    patch_id: Option<String>,
    name: String,
    device_id: String,
    channels: Vec<u16>,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<String, String> {
    let slot = state.slot(&window);
    let id = patch_id
        .as_deref()
        .and_then(|s| s.parse::<Uuid>().ok())
        .unwrap_or_else(Uuid::new_v4);

    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    match ws.output_patches.iter_mut().find(|p| p.id == id) {
        Some(existing) => {
            existing.name = name;
            existing.device_id = device_id;
            existing.channels = channels;
        }
        None => ws.output_patches.push(OutputPatch {
            id,
            name,
            device_id,
            channels,
            gain_db: 0.0,
            speakers: Vec::new(),
            inserts: Vec::new(),
            muted: false,
            solo: false,
        }),
    }
    // The first patch ever created becomes the default automatically.
    if ws.default_output_patch_id.is_none() {
        ws.default_output_patch_id = Some(id);
    }
    ws.mark_modified();
    drop(ws);

    // Routing changed: drop aux streams from the previous patch table so
    // nothing keeps playing on a re-configured output; the next GO reopens
    // exactly what the new table needs.
    state.audio_engine.close_all_aux();
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    if let Ok(ws) = slot.workspace.lock() {
        crate::commands::plugin_cmds::rebuild_insert_buses(&ws);
    }
    Ok(id.to_string())
}

/// Remove an Output Patch from the workspace.  Cues referencing it fall back
/// to the default patch (with a preflight warning).
#[tauri::command]
pub fn remove_output_patch(
    patch_id: String,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let id: Uuid = patch_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let before = ws.output_patches.len();
    ws.output_patches.retain(|p| p.id != id);
    if ws.output_patches.len() == before {
        return Err(format!("Output patch {id} not found"));
    }
    if ws.default_output_patch_id == Some(id) {
        ws.default_output_patch_id = ws.output_patches.first().map(|p| p.id);
    }
    ws.mark_modified();
    drop(ws);

    state.audio_engine.close_all_aux();
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    if let Ok(ws) = slot.workspace.lock() {
        crate::commands::plugin_cmds::rebuild_insert_buses(&ws);
    }
    Ok(())
}

/// Mixer fader: set an Output Patch's gain (dB), persisting it in the
/// workspace and hot-applying it to every playing voice routed through the
/// patch.
#[tauri::command]
pub fn set_output_patch_gain(
    patch_id: String,
    gain_db: f32,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let id: Uuid = patch_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    {
        let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
        let patch = ws
            .output_patches
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| format!("Output patch {id} not found"))?;
        patch.gain_db = gain_db;
        ws.mark_modified();
    }
    // Muted (or not soloed) stays silent: the fader is remembered for later.
    let gain = {
        let ws = slot.workspace.lock().map_err(|e| e.to_string())?;
        let solo = crate::engine::device_manager::any_solo(&ws.output_patches);
        ws.output_patches
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.effective_gain(solo))
            .unwrap_or(1.0)
    };
    state
        .audio_engine
        .set_patch_gain(id, gain)
        .map_err(|e| e.to_string())?;
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    Ok(())
}

/// Mute and/or solo an Output Patch (the Mixer's M and S buttons).
///
/// Mixer state only: not saved with the show and not an undoable edit. While
/// any patch of the workspace is soloed, only soloed patches are heard. The
/// change ramps over [`MIX_RAMP`] so a mute doesn't click.
#[tauri::command]
pub fn set_output_patch_mix(
    patch_id: String,
    muted: Option<bool>,
    solo: Option<bool>,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let id: Uuid = patch_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let changes = {
        let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
        apply_patch_mix(&mut ws.output_patches, id, muted, solo)?
    };
    ramp_patch_gains(&state.audio_engine, changes);
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "patch-mix-changed",
        serde_json::json!({}),
    );
    Ok(())
}

/// How long a mute, unmute or solo takes to land.
pub const MIX_RAMP: std::time::Duration = std::time::Duration::from_millis(40);

/// Set `id`'s mute/solo and return every patch whose effective gain changed,
/// as (patch, from, to).
pub(crate) fn apply_patch_mix(
    patches: &mut [OutputPatch],
    id: Uuid,
    muted: Option<bool>,
    solo: Option<bool>,
) -> Result<Vec<(Uuid, f32, f32)>, String> {
    use crate::engine::device_manager::effective_gains;
    let before = effective_gains(patches);
    let patch = patches
        .iter_mut()
        .find(|p| p.id == id)
        .ok_or_else(|| format!("Output patch {id} not found"))?;
    if let Some(m) = muted {
        patch.muted = m;
    }
    if let Some(s) = solo {
        patch.solo = s;
    }
    let after = effective_gains(patches);
    Ok(before
        .into_iter()
        .zip(after)
        .filter(|((_, a), (_, b))| a != b)
        .map(|((id, a), (_, b))| (id, a, b))
        .collect())
}

/// Move each patch's gain from → to in small steps over [`MIX_RAMP`], off
/// the calling thread.
fn ramp_patch_gains(
    engine: &std::sync::Arc<crate::engine::AudioEngine>,
    changes: Vec<(Uuid, f32, f32)>,
) {
    if changes.is_empty() {
        return;
    }
    const STEPS: u32 = 8;
    let engine = std::sync::Arc::clone(engine);
    std::thread::spawn(move || {
        for step in 1..=STEPS {
            let t = step as f32 / STEPS as f32;
            for &(id, from, to) in &changes {
                let _ = engine.set_patch_gain(id, from + (to - from) * t);
            }
            if step < STEPS {
                std::thread::sleep(MIX_RAMP / STEPS);
            }
        }
    });
}

#[cfg(test)]
mod mix_tests {
    use super::*;

    fn patch(name: &str, gain_db: f32) -> OutputPatch {
        let mut p = OutputPatch::new(name, "dev", vec![0, 1]);
        p.gain_db = gain_db;
        p
    }

    #[test]
    fn mute_and_solo_decide_who_is_heard() {
        let mut ps = vec![
            patch("Main", 0.0),
            patch("Monitors", -6.0),
            patch("FX", 0.0),
        ];
        let (a, b, c) = (ps[0].id, ps[1].id, ps[2].id);
        // Mute Main: only Main changes, to silence.
        let ch = apply_patch_mix(&mut ps, a, Some(true), None).unwrap();
        assert_eq!(ch, vec![(a, 1.0, 0.0)]);
        // Solo Monitors: FX goes silent, Monitors keeps its fader, Main stays muted.
        let ch = apply_patch_mix(&mut ps, b, None, Some(true)).unwrap();
        assert_eq!(ch, vec![(c, 1.0, 0.0)]);
        let solo = crate::engine::device_manager::any_solo(&ps);
        assert!((ps[1].effective_gain(solo) - 0.501).abs() < 0.01);
        // Soloing a muted patch doesn't unmute it.
        apply_patch_mix(&mut ps, a, None, Some(true)).unwrap();
        assert_eq!(ps[0].effective_gain(true), 0.0);
        // Clear the solos: FX comes back, Main is still muted.
        apply_patch_mix(&mut ps, a, None, Some(false)).unwrap();
        let ch = apply_patch_mix(&mut ps, b, None, Some(false)).unwrap();
        assert_eq!(ch, vec![(c, 0.0, 1.0)]);
        assert!(apply_patch_mix(&mut ps, Uuid::new_v4(), Some(true), None).is_err());
    }

    #[test]
    fn mixer_state_is_never_saved() {
        let mut p = patch("Main", 0.0);
        p.muted = true;
        p.solo = true;
        let json = serde_json::to_string(&p).unwrap();
        assert!(!json.contains("muted") && !json.contains("solo"));
        let back: OutputPatch = serde_json::from_str(&json).unwrap();
        assert!(!back.muted && !back.solo);
    }
}

/// Set the workspace's default Output Patch (used by cues with no explicit patch).
#[tauri::command]
pub fn set_default_output_patch(
    patch_id: Option<String>,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let id: Option<Uuid> = patch_id
        .as_deref()
        .map(|s| s.parse::<Uuid>().map_err(|e| e.to_string()))
        .transpose()?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    if let Some(id) = id {
        if !ws.output_patches.iter().any(|p| p.id == id) {
            return Err(format!("Output patch {id} not found"));
        }
    }
    ws.default_output_patch_id = id;
    ws.mark_modified();
    drop(ws);

    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    if let Ok(ws) = slot.workspace.lock() {
        crate::commands::plugin_cmds::rebuild_insert_buses(&ws);
    }
    Ok(())
}

/// Show and focus the pre-created floating Output Mixer window.
///
/// The window is declared in `tauri.conf.json` with `visible: false` —
/// creating windows dynamically is unreliable on WebView2 (see the
/// preferences/float-timer windows, same pattern).
#[tauri::command]
pub fn open_mixer_window(app_handle: tauri::AppHandle) -> Result<(), String> {
    let w = app_handle
        .get_webview_window("mixer")
        .ok_or("mixer window not found")?;
    w.show().map_err(|e| e.to_string())?;
    w.set_focus().map_err(|e| e.to_string())?;
    Ok(())
}

/// Refresh the cached device list (call after hotplug events).
///
/// Enumeration is bounded and runs off the main thread, so a stuck device can
/// never freeze the UI on a manual refresh.
#[tauri::command]
pub async fn refresh_devices(
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let engine = state.audio_engine.clone();
    let enumerated = tauri::async_runtime::spawn_blocking(move || {
        let devices = crate::engine::device_manager::run_bounded(
            crate::engine::device_manager::ENUM_TIMEOUT,
            crate::engine::device_manager::enumerate_output_devices,
        )
        .unwrap_or_default();
        if let Ok(mut mgr) = engine.device_manager.lock() {
            mgr.replace_cache(devices.clone());
        }
        devices
    })
    .await
    .map_err(|e| e.to_string())?;

    #[cfg(target_os = "linux")]
    let devices = crate::engine::device_manager::linux_devices(false, enumerated);
    #[cfg(not(target_os = "linux"))]
    let devices = enumerated;

    let _ = app_handle.emit("device-changed", serde_json::json!({ "devices": devices }));
    Ok(())
}

/// Object audio: save where each of a patch's speakers is on the plan.
#[tauri::command]
pub fn set_output_patch_speakers(
    patch_id: String,
    speakers: Vec<[f32; 2]>,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let id: Uuid = patch_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let patch = ws
        .output_patches
        .iter_mut()
        .find(|p| p.id == id)
        .ok_or("Output patch not found")?;
    if !speakers.is_empty() && speakers.len() != patch.channels.len() {
        return Err(format!(
            "{} speakers for {} channels",
            speakers.len(),
            patch.channels.len()
        ));
    }
    patch.speakers = speakers
        .into_iter()
        .map(|[x, y]| [x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0)])
        .collect();
    ws.mark_modified();
    Ok(())
}

/// What the object-audio pad needs for a cue: its patch, that patch's
/// speaker plan and channel numbers, and the source's channel count.
#[derive(serde::Serialize)]
pub struct ObjectAudioPlan {
    pub patch_id: Option<String>,
    pub patch_name: String,
    pub speakers: Vec<[f32; 2]>,
    /// 1-based device channel of each speaker.
    pub channel_numbers: Vec<u16>,
    pub source_channels: u16,
}

fn plan_for(
    ws: &crate::show::workspace::Workspace,
    cue_id: Uuid,
) -> Result<ObjectAudioPlan, String> {
    let list = ws.active_cue_list().ok_or("No active cue list")?;
    let cue = list.get_recursive(&cue_id).ok_or("Cue not found")?;
    let json = cue.serialize();
    let source_channels = cue
        .extract_decoded_audio()
        .map(|(_, ch, _, _)| ch)
        .unwrap_or(2);
    let patch_id = json
        .get("output_patch_id")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<Uuid>().ok())
        .or(ws.default_output_patch_id);
    let patch = patch_id.and_then(|id| ws.output_patches.iter().find(|p| p.id == id));
    Ok(match patch {
        Some(p) => ObjectAudioPlan {
            patch_id: Some(p.id.to_string()),
            patch_name: p.name.clone(),
            speakers: p.speaker_layout(),
            channel_numbers: p.channels.iter().map(|c| c + 1).collect(),
            source_channels,
        },
        None => ObjectAudioPlan {
            patch_id: None,
            patch_name: "Main output".into(),
            speakers: crate::engine::object_audio::default_layout(2),
            channel_numbers: vec![1, 2],
            source_channels,
        },
    })
}

/// The object-audio plan for a cue.
#[tauri::command]
pub fn object_audio_plan(
    cue_id: String,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<ObjectAudioPlan, String> {
    let slot = state.slot(&window);
    let id: Uuid = cue_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    plan_for(&ws, id)
}

/// The level matrix (dB) that puts the cue's sound at `object`.
#[tauri::command]
pub fn object_audio_matrix(
    cue_id: String,
    object: crate::engine::object_audio::AudioObject,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<Vec<Vec<f64>>, String> {
    let slot = state.slot(&window);
    let id: Uuid = cue_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let plan = plan_for(&ws, id)?;
    Ok(crate::engine::object_audio::object_matrix(
        &object,
        plan.source_channels as usize,
        &plan.speakers,
    ))
}
