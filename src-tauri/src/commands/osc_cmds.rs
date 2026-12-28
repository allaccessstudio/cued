//! Tauri commands for OSC Patch management and OSC receive configuration.

use tauri::State;
use uuid::Uuid;

use crate::{
    cue::osc_types::OscMessage, engine::osc_patch::OscPatch, preferences::OscReceiveConfig,
    state::AppState,
};

// ---------------------------------------------------------------------------
// OSC Patch commands
// ---------------------------------------------------------------------------

/// Return all OSC patches in the active workspace.
#[tauri::command]
pub fn list_osc_patches(
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> Result<Vec<OscPatch>, String> {
    let slot = state.slot(&window);
    let ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    Ok(ws.osc_patches.clone())
}

/// Add a new OSC patch to the workspace.  Returns the created patch.
#[tauri::command]
pub fn add_osc_patch(
    name: String,
    ip: String,
    port: u16,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<OscPatch, String> {
    let slot = state.slot(&window);
    let patch = OscPatch::new(name, ip, port);
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    ws.osc_patches.push(patch.clone());
    ws.mark_modified();
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    Ok(patch)
}

/// Update an existing OSC patch (matched by ID).
#[tauri::command]
pub fn update_osc_patch(
    patch: OscPatch,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    if let Some(existing) = ws.osc_patches.iter_mut().find(|p| p.id == patch.id) {
        *existing = patch;
        ws.mark_modified();
        crate::state::workspaces::emit_to_slot(
            &app_handle,
            &slot,
            "workspace-modified",
            serde_json::json!({}),
        );
        Ok(())
    } else {
        Err(format!("OSC patch {} not found", patch.id))
    }
}

/// Remove an OSC patch by ID.
#[tauri::command]
pub fn remove_osc_patch(
    patch_id: String,
    state: State<'_, AppState>,
    app_handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let slot = state.slot(&window);
    let id: Uuid = patch_id.parse().map_err(|e: uuid::Error| e.to_string())?;
    let mut ws = slot.workspace.lock().map_err(|e| e.to_string())?;
    let before = ws.osc_patches.len();
    ws.osc_patches.retain(|p| p.id != id);
    if ws.osc_patches.len() == before {
        return Err(format!("OSC patch {id} not found"));
    }
    ws.mark_modified();
    crate::state::workspaces::emit_to_slot(
        &app_handle,
        &slot,
        "workspace-modified",
        serde_json::json!({}),
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// OSC receive config commands
// ---------------------------------------------------------------------------

/// Return the current machine-level OSC receive configuration.
#[tauri::command]
pub fn get_osc_config() -> OscReceiveConfig {
    crate::machine_config::load_osc()
}

/// Send a single OSC message immediately and return a human-readable result string.
///
/// Used by the inspector "Test" button so the operator can verify connectivity
/// without firing a GO.  Returns `"OK: sent N bytes to ip:port"` on success or
/// an error description on failure.
#[tauri::command]
pub fn send_osc_test(
    patch_id: String,
    message: OscMessage,
    state: State<'_, AppState>,
    window: tauri::WebviewWindow,
) -> String {
    let slot = state.slot(&window);
    let id: Uuid = match patch_id.parse() {
        Ok(u) => u,
        Err(e) => return format!("Error: invalid patch_id — {e}"),
    };

    let ws = match slot.workspace.lock() {
        Ok(w) => w,
        Err(e) => return format!("Error: workspace lock — {e}"),
    };

    let patch = match ws.osc_patches.iter().find(|p| p.id == id) {
        Some(p) => p.clone(),
        None => return format!("Error: patch '{patch_id}' not found in workspace"),
    };
    drop(ws);

    // PJLink: a real request/reply, so the test shows the projector's answer.
    if message.kind == crate::cue::osc_types::NetMessageKind::Pjlink {
        return match crate::engine::pjlink::send(
            &patch.ip,
            crate::engine::pjlink::PORT,
            &message.password,
            &message.payload,
        ) {
            Ok(reply) => format!("OK: {} answered {reply}", patch.ip),
            Err(e) => format!("Error: {e}"),
        };
    }

    let target = format!("{}:{}", patch.ip, patch.port);

    let bytes = match message.to_bytes() {
        Ok(b) => b,
        Err(e) => return format!("Error: {e}"),
    };
    if message.is_tcp() {
        return match crate::cue::osc_cue::send_tcp(&target, &bytes) {
            Ok(()) => format!("OK: sent {} bytes over TCP → {target}", bytes.len()),
            Err(e) => format!("Error: TCP {target} — {e}"),
        };
    }

    match crate::engine::net_interface::udp_send_socket() {
        Ok(socket) => match socket.send_to(&bytes, &target) {
            Ok(n) => format!(
                "OK: sent {n} bytes → {target}  ({} args)",
                message.args.len()
            ),
            Err(e) => format!("Error: send_to {target} failed — {e}"),
        },
        Err(e) => format!("Error: socket bind failed — {e}"),
    }
}

/// Save a new OSC receive configuration and hot-apply it to the running server.
#[tauri::command]
pub fn set_osc_config(config: OscReceiveConfig, state: State<'_, AppState>) -> Result<(), String> {
    crate::engine::osc_feedback::apply(
        config.feedback_enabled,
        config.feedback_host.clone(),
        config.feedback_port,
        config.feedback_progress_hz,
    );
    crate::engine::osc_feedback::set_workspace(&config.feedback_workspace);
    crate::machine_config::save_osc(&config).map_err(|e| e.to_string())?;
    state.osc_server.reconfigure(config);
    Ok(())
}

/// Whether the OSC listener has its port (Preferences → OSC).
#[tauri::command]
pub fn get_osc_port_status() -> crate::engine::osc_server::OscPortStatus {
    crate::engine::osc_server::port_status()
}

/// Try the OSC port again now, instead of waiting for the next retry.
#[tauri::command]
pub fn retry_osc_port(state: State<'_, AppState>) {
    state
        .osc_server
        .reconfigure(crate::machine_config::load_osc());
}
