//! OSC receive server — listens on a UDP port and dispatches commands to the
//! frontend via Tauri events.
//!
//! Architecture:
//! - One background thread per server instance.
//! - `recv_from` with a 100 ms read timeout so config changes take effect quickly.
//! - On every acted-upon message: emits `osc-activity` (empty) + `osc-command`.
//! - The frontend listens for `osc-command` and calls the matching `invoke()`.

use std::collections::VecDeque;
use std::net::UdpSocket;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use tauri::Emitter;

use crate::preferences::OscReceiveConfig;

// ---------------------------------------------------------------------------
// Dedup cache — prevents duplicate UDP packets (Windows loopback quirk, some
// OSC controllers that send each message twice) from being acted upon twice.
// ---------------------------------------------------------------------------

/// Holds a short rolling window of recently-seen packets.
struct DedupCache {
    /// (received_at, fingerprint)
    entries: VecDeque<(Instant, u64)>,
    /// How long to keep an entry before considering it stale.
    window: Duration,
}

impl DedupCache {
    fn new(window: Duration) -> Self {
        Self {
            entries: VecDeque::with_capacity(32),
            window,
        }
    }

    /// Returns `true` if this fingerprint was already seen within the window
    /// (i.e. this is a duplicate).  Otherwise records it and returns `false`.
    fn is_duplicate(&mut self, fp: u64) -> bool {
        let now = Instant::now();
        // Purge stale entries.
        while self
            .entries
            .front()
            .is_some_and(|(t, _)| now.duration_since(*t) > self.window)
        {
            self.entries.pop_front();
        }
        if self.entries.iter().any(|(_, f)| *f == fp) {
            return true;
        }
        self.entries.push_back((now, fp));
        false
    }
}

/// Cheap fingerprint for a received OSC message.
fn packet_fingerprint(buf: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    buf.hash(&mut h);
    h.finish()
}

/// Handle returned by [`OscServer::start`].  Drop or call [`OscServer::stop`]
/// to shut down the listener thread.
pub struct OscServer {
    config_tx: Sender<Option<OscReceiveConfig>>,
}

impl OscServer {
    /// Spawn the listener thread with the given initial config.
    pub fn start(config: OscReceiveConfig, app_handle: tauri::AppHandle) -> Self {
        let (tx, rx) = crossbeam_channel::bounded::<Option<OscReceiveConfig>>(4);

        std::thread::Builder::new()
            .name("cued-osc-server".to_string())
            .spawn(move || server_loop(config, rx, app_handle))
            .expect("Failed to spawn OSC server thread");

        Self { config_tx: tx }
    }

    /// Apply a new configuration without restarting the app.  The listener
    /// thread picks up the change within 100 ms.
    pub fn reconfigure(&self, config: OscReceiveConfig) {
        let _ = self.config_tx.try_send(Some(config));
    }

    /// Gracefully shut down the listener thread.
    pub fn stop(&self) {
        let _ = self.config_tx.try_send(None);
    }
}

// ---------------------------------------------------------------------------
// Internal loop
// ---------------------------------------------------------------------------

/// Health-banner key for "the OSC port can't be opened".
const OSC_PORT_ALERT: &str = "osc-port";

/// Whether the OSC listener has its port, for Preferences → OSC.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct OscPortStatus {
    /// OSC input is turned on.
    pub enabled: bool,
    /// The port asked for.
    pub port: u16,
    /// Listening on it.
    pub listening: bool,
    /// Why not, when it isn't.
    pub error: Option<String>,
}

static STATUS: std::sync::Mutex<Option<OscPortStatus>> = std::sync::Mutex::new(None);

/// The OSC listener's port status now.
pub fn port_status() -> OscPortStatus {
    STATUS
        .lock()
        .ok()
        .and_then(|s| s.clone())
        .unwrap_or_default()
}

fn set_status(app: &tauri::AppHandle, status: OscPortStatus) {
    let changed = STATUS
        .lock()
        .map(|mut s| {
            let changed = s
                .as_ref()
                .map(|o| (o.enabled, o.port, o.listening, &o.error))
                != Some((status.enabled, status.port, status.listening, &status.error));
            *s = Some(status.clone());
            changed
        })
        .unwrap_or(false);
    if changed {
        use tauri::Emitter;
        let _ = app.emit("osc-port-status", &status);
    }
}

fn port_error_message(port: u16, e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::AddrInUse {
        format!(
            "OSC port {port} is in use by another app (QLab?) — Cued retries every 5 s; \
             quit that app or pick another port in Preferences → OSC"
        )
    } else {
        format!("Can't open OSC port {port}: {e} — retrying every 5 s")
    }
}

fn server_loop(
    mut config: OscReceiveConfig,
    config_rx: Receiver<Option<OscReceiveConfig>>,
    app_handle: tauri::AppHandle,
) {
    loop {
        if !config.enabled {
            crate::health::clear(OSC_PORT_ALERT);
            set_status(
                &app_handle,
                OscPortStatus {
                    enabled: false,
                    port: config.port,
                    listening: false,
                    error: None,
                },
            );
            // Wait for a new config that re-enables the server.
            match config_rx.recv() {
                Ok(Some(new)) => {
                    config = new;
                    continue;
                }
                _ => return,
            }
        }

        let addr = std::net::SocketAddr::new(super::net_interface::bind_ip(), config.port);
        let socket = match UdpSocket::bind(addr) {
            Ok(s) => s,
            Err(e) => {
                log::error!("OSC server: failed to bind {addr}: {e}");
                // Like QLab's "Network Port In Use": tell the operator, and
                // keep retrying so it recovers once the port is free.
                let message = port_error_message(config.port, &e);
                crate::health::set(crate::health::HealthAlert::new(
                    OSC_PORT_ALERT,
                    crate::health::HealthLevel::Error,
                    message.clone(),
                ));
                set_status(
                    &app_handle,
                    OscPortStatus {
                        enabled: true,
                        port: config.port,
                        listening: false,
                        error: Some(message),
                    },
                );
                // Wait a bit then retry or accept a new config.
                match config_rx.recv_timeout(Duration::from_secs(5)) {
                    Ok(Some(new)) => {
                        config = new;
                        continue;
                    }
                    Ok(None) => return,
                    Err(_) => continue,
                }
            }
        };
        socket
            .set_read_timeout(Some(Duration::from_millis(100)))
            .ok();

        log::info!("OSC server listening on {addr}");
        crate::health::clear(OSC_PORT_ALERT);
        set_status(
            &app_handle,
            OscPortStatus {
                enabled: true,
                port: config.port,
                listening: true,
                error: None,
            },
        );
        set_passcode_flag(&config.passcode);
        let mut buf = [0u8; 4096];
        // 50 ms window catches Windows loopback duplicates and OSC controllers
        // that send each message twice at the same millisecond.
        let mut dedup = DedupCache::new(Duration::from_millis(50));
        let mut gate = PasscodeGate::default();

        loop {
            // Check for config changes before blocking.
            match config_rx.try_recv() {
                Ok(Some(new)) => {
                    // Rebind only when the socket itself must change. Saving
                    // Preferences re-sends this config even when nothing in it
                    // changed; rebinding would drop every passcode session
                    // mid-show.
                    let new_addr =
                        std::net::SocketAddr::new(super::net_interface::bind_ip(), new.port);
                    if new.enabled && new_addr == addr {
                        if new.passcode != config.passcode {
                            gate = PasscodeGate::default();
                        }
                        set_passcode_flag(&new.passcode);
                        config = new;
                        continue;
                    }
                    config = new;
                    break;
                }
                Ok(None) => return,
                Err(_) => {}
            }

            match socket.recv_from(&mut buf) {
                Ok((n, src)) => {
                    if !is_allowed(&config.allowed_ips, &src.ip().to_string()) {
                        log::debug!("OSC: ignoring packet from non-allowlisted {src}");
                        continue;
                    }
                    let fp = packet_fingerprint(&buf[..n]);
                    if dedup.is_duplicate(fp) {
                        log::debug!("OSC: dropped duplicate packet from {src}");
                        continue;
                    }
                    if !bundle_depth_ok(&buf[..n], MAX_BUNDLE_DEPTH) {
                        log::warn!("OSC: dropped a packet from {src} with bundles nested too deep");
                        continue;
                    }
                    match rosc::decoder::decode_udp(&buf[..n]) {
                        Ok((_, packet)) => {
                            match gate.check(&config.passcode, src.ip(), &packet, Instant::now()) {
                                Gate::Pass => {
                                    let mut replies = Vec::new();
                                    let perms = Permissions {
                                        control: config.allow_control,
                                        edit: config.allow_edit,
                                    };
                                    handle_packet(&packet, &app_handle, perms, &mut replies);
                                    for r in replies {
                                        let _ = socket.send_to(&r, src);
                                    }
                                }
                                Gate::Connected => {
                                    log::info!("OSC: {src} connected with the passcode");
                                    if let Some(r) = connect_reply("ok") {
                                        let _ = socket.send_to(&r, src);
                                    }
                                }
                                Gate::BadPass => {
                                    log::warn!("OSC: wrong passcode from {src}");
                                    if let Some(r) = connect_reply("badpass") {
                                        let _ = socket.send_to(&r, src);
                                    }
                                }
                                Gate::Disconnected => log::info!("OSC: {src} disconnected"),
                                Gate::Denied => log::debug!(
                                    "OSC: ignoring {src} — send /connect <passcode> first"
                                ),
                            }
                        }
                        Err(e) => log::debug!("OSC: decode error: {e}"),
                    }
                }
                Err(e) if is_timeout(&e) => {}
                Err(e) => log::warn!("OSC recv error: {e}"),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Passcode (QLab-style `/connect <passcode>`)
// ---------------------------------------------------------------------------

/// How long a connected sender stays connected without sending anything.
const PASSCODE_IDLE: Duration = Duration::from_secs(60 * 60);

/// What the passcode gate decided for one packet.
#[derive(Debug, PartialEq, Eq)]
enum Gate {
    /// No passcode set, or the sender is connected: handle the packet.
    Pass,
    /// A `/connect` with the right passcode: sender is now connected.
    Connected,
    /// A `/connect` with the wrong passcode.
    BadPass,
    /// `/disconnect` from a connected sender.
    Disconnected,
    /// Not connected: drop the packet.
    Denied,
}

/// Tracks which senders (by IP) have sent the right passcode.
#[derive(Default)]
struct PasscodeGate {
    connected: std::collections::HashMap<std::net::IpAddr, Instant>,
}

/// Passcode comparison that leaks neither matching prefix nor length.
pub fn secret_eq(a: &str, b: &str) -> bool {
    crate::net_guard::secret_eq(a, b)
}

/// Wrong `/connect` passcodes allowed per 10 s across all senders (UDP source
/// addresses can be forged, so this is global rather than per address).
static OSC_FAILS: crate::net_guard::FailRate =
    crate::net_guard::FailRate::new(10, std::time::Duration::from_secs(10));

/// First message of a packet (a bundle's first message, recursively).
/// Deepest bundle nesting accepted. Real controllers send one level, rarely
/// two. The OSC decoder recurses once per level and runs before the passcode
/// check: a datagram nested thousands deep overflows the listener's stack and
/// aborts the app. Today's 4 KB receive buffer caps nesting at about 200
/// levels, which the stack survives (checked against a running build), so
/// this guard is defence in depth — it keeps that true if the buffer grows.
const MAX_BUNDLE_DEPTH: usize = 16;

/// `true` if every bundle in `buf` is nested at most `max` deep. Walks the
/// packet iteratively (no recursion) and only reads bundle headers and
/// element sizes; anything malformed is left for the decoder to reject.
fn bundle_depth_ok(buf: &[u8], max: usize) -> bool {
    const TAG: &[u8] = b"#bundle\0";
    // Each entry: (element bytes still to scan, depth of those elements).
    let mut stack: Vec<(&[u8], usize)> = vec![(buf, 0)];
    while let Some((elem, depth)) = stack.pop() {
        if !elem.starts_with(TAG) {
            continue; // a message (or garbage): no nesting below it
        }
        if depth + 1 > max {
            return false;
        }
        // Skip the tag and the 8-byte time tag, then walk the elements.
        let mut rest = elem.get(16..).unwrap_or(&[]);
        while rest.len() >= 4 {
            let size = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
            let Some(child) = rest.get(4..4 + size) else {
                break; // truncated: the decoder will reject it
            };
            stack.push((child, depth + 1));
            rest = &rest[4 + size..];
        }
    }
    true
}

fn first_message(p: &rosc::OscPacket) -> Option<&rosc::OscMessage> {
    match p {
        rosc::OscPacket::Message(m) => Some(m),
        rosc::OscPacket::Bundle(b) => b.content.iter().find_map(first_message),
    }
}

impl PasscodeGate {
    fn check(
        &mut self,
        passcode: &str,
        src: std::net::IpAddr,
        packet: &rosc::OscPacket,
        now: Instant,
    ) -> Gate {
        if passcode.is_empty() {
            return Gate::Pass;
        }
        self.connected
            .retain(|_, seen| now.duration_since(*seen) < PASSCODE_IDLE);
        let msg = first_message(packet);
        let addr = msg.map(|m| strip_workspace_prefix(&m.addr));
        match addr {
            // QLab answers these without a passcode, so clients can find the
            // workspace before connecting.
            Some("/version") | Some("/workspaces") => Gate::Pass,
            Some("/connect") => {
                let given = msg
                    .and_then(|m| m.args.first())
                    .and_then(|a| match a {
                        rosc::OscType::String(s) => Some(s.clone()),
                        rosc::OscType::Int(i) => Some(i.to_string()),
                        _ => None,
                    })
                    .unwrap_or_default();
                if !OSC_FAILS.allowed_at(now) {
                    // Too many wrong guesses lately: ignore attempts for now.
                    Gate::BadPass
                } else if secret_eq(given.trim(), passcode) {
                    self.connected.insert(src, now);
                    Gate::Connected
                } else {
                    OSC_FAILS.fail_at(now);
                    Gate::BadPass
                }
            }
            Some("/disconnect") if self.connected.remove(&src).is_some() => Gate::Disconnected,
            _ => match self.connected.get_mut(&src) {
                Some(seen) => {
                    *seen = now;
                    Gate::Pass
                }
                None => Gate::Denied,
            },
        }
    }
}

/// QLab-style `/reply/connect` answer: `"ok"` or `"badpass"`.
fn connect_reply(data: &str) -> Option<Vec<u8>> {
    let json = serde_json::json!({ "address": "/connect", "status": "ok", "data": data });
    rosc::encoder::encode(&rosc::OscPacket::Message(rosc::OscMessage {
        addr: "/reply/connect".into(),
        args: vec![rosc::OscType::String(json.to_string())],
    }))
    .ok()
}

fn is_timeout(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
    )
}

fn is_allowed(allowed_ips: &[String], src_ip: &str) -> bool {
    allowed_ips.is_empty() || allowed_ips.iter().any(|ip| ip == src_ip)
}

// ---------------------------------------------------------------------------
// Packet dispatch
// ---------------------------------------------------------------------------

/// What OSC senders may do (QLab's passcode permissions); reading is always
/// allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Permissions {
    control: bool,
    edit: bool,
}

/// Commands that change the show file rather than run it.
fn is_edit_command(payload: &serde_json::Value) -> bool {
    match payload.get("command").and_then(|c| c.as_str()) {
        Some("cue_set_properties" | "cue_set_armed" | "cue_set_path_flag") => true,
        // `translation` edits the cue; `translation/live` only runs the show.
        Some("cue_file_target") => true,
        Some("cue_translation" | "cue_output_trim") => {
            payload.get("live").and_then(|l| l.as_bool()) != Some(true)
        }
        _ => false,
    }
}

/// May this action run under `perms`?
fn permitted(action: &OscAction, perms: Permissions) -> bool {
    match action {
        OscAction::Command(p) if is_edit_command(p) => perms.edit,
        OscAction::Command(_) => perms.control,
        _ => true,
    }
}

fn handle_packet(
    packet: &rosc::OscPacket,
    app_handle: &tauri::AppHandle,
    perms: Permissions,
    replies: &mut Vec<Vec<u8>>,
) {
    // OSC input overridden off: drop the packet, reply to nothing.
    if !super::overrides::enabled(super::overrides::Channel::OscIn) {
        return;
    }
    match packet {
        rosc::OscPacket::Message(msg) => handle_message(msg, app_handle, perms, replies),
        rosc::OscPacket::Bundle(bundle) => {
            for p in &bundle.content {
                handle_packet(p, app_handle, perms, replies);
            }
        }
    }
}

/// What an incoming OSC message resolves to. Pure classification — the
/// single source of truth for both dispatch and the monitor's matched flag.
enum OscAction {
    /// Dispatch to the frontend as an `osc-command` payload.
    Command(serde_json::Value),
    /// Trigger a full cue-list feedback dump.
    CueListRequest,
    /// Trigger a playhead feedback dump.
    PlayheadRequest,
    /// Answer the sender (QLab `/reply/...` form) with this data.
    Reply(serde_json::Value),
    /// Read `/cue/{who}/{property}` from the workspace and reply.
    CueQuery { who: String, property: String },
    /// Read a workspace-level value (`/cueLists`, `/runningCues`…) and reply.
    WorkspaceQuery(String),
    /// `/workspaces`: the open workspaces (QLab's list, for choosing one).
    ListWorkspaces,
    /// Address (or its arguments) does not map to any Cued command.
    Unmatched,
}

fn resolve_action(addr: &str, args: &[rosc::OscType]) -> OscAction {
    // Controllers built for Inkue (the project Cued is forked from) keep
    // working: `/inkue/...` is accepted as an alias of `/cued/...`.
    let aliased;
    let addr = match addr.strip_prefix("/inkue/") {
        Some(rest) => {
            aliased = format!("/cued/{rest}");
            aliased.as_str()
        }
        None => addr,
    };
    let payload = match addr {
        "/cued/go" => serde_json::json!({ "command": "go" }),
        "/cued/stop" => serde_json::json!({ "command": "stop_all" }),
        "/cued/hardstop" => serde_json::json!({ "command": "hard_stop_all" }),
        "/cued/pause" => serde_json::json!({ "command": "pause_all" }),
        "/cued/resume" => serde_json::json!({ "command": "resume_all" }),
        "/cued/select/next" => serde_json::json!({ "command": "select_next" }),
        "/cued/select/previous" => serde_json::json!({ "command": "select_previous" }),
        "/cued/pause_toggle" => serde_json::json!({ "command": "pause_toggle" }),
        "/cued/cues/request" => return OscAction::CueListRequest,
        "/cued/playhead/request" => return OscAction::PlayheadRequest,
        addr if addr.starts_with("/cued/cue/") => parse_cue_address(addr, args),
        addr if addr.starts_with("/cued/patch/") => return patch_mix_action(addr, args),
        addr if !addr.starts_with("/cued/") => return resolve_qlab(addr, args),
        _ => return OscAction::Unmatched,
    };
    if payload.get("command").is_some() {
        OscAction::Command(payload)
    } else {
        OscAction::Unmatched
    }
}

fn handle_message(
    msg: &rosc::OscMessage,
    app_handle: &tauri::AppHandle,
    perms: Permissions,
    replies: &mut Vec<Vec<u8>>,
) {
    let mut action = resolve_action(&msg.addr, &msg.args);
    let denied = !permitted(&action, perms);

    // Always emit a debug event regardless of whether the address matches
    // Cued; `matched` feeds the OSC monitor so it never re-derives the
    // address list on its own.
    let args_display: Vec<String> = msg.args.iter().map(format_osc_arg).collect();
    let matched = !matches!(action, OscAction::Unmatched);
    let _ = app_handle.emit(
        "osc-debug",
        serde_json::json!({
            "addr": msg.addr,
            "args": args_display,
            "matched": matched,
        }),
    );
    log::info!("OSC in: {} {:?}", msg.addr, args_display);
    if denied {
        log::warn!(
            "OSC: {} refused — not allowed in Preferences → OSC",
            msg.addr
        );
        push_status(replies, &msg.addr, "denied");
        action = OscAction::Unmatched;
    }

    // Which workspace: the one `/workspace/{id}/…` names, else the front one
    // (QLab). A name that matches no open workspace is an error, not a GO in
    // whichever happens to be in front.
    let Some(state) = tauri::Manager::try_state::<crate::state::AppState>(app_handle) else {
        return;
    };
    let slot = match workspace_id_in(&msg.addr) {
        Some(id) => match state.workspaces.find(id) {
            Some(s) => s,
            None => {
                if !matches!(action, OscAction::Unmatched) {
                    log::warn!("OSC: {} — no open workspace called {id:?}", msg.addr);
                    push_status(replies, &msg.addr, "error");
                }
                return;
            }
        },
        None => state.front(),
    };

    match action {
        OscAction::Command(payload) => {
            // To that workspace's window only; every window would GO otherwise.
            crate::state::workspaces::emit_to_slot(app_handle, &slot, "osc-command", &payload);
            let _ = app_handle.emit("osc-activity", serde_json::json!({}));
        }
        OscAction::CueListRequest => crate::engine::osc_feedback::request_cue_list(),
        OscAction::PlayheadRequest => crate::engine::osc_feedback::request_playhead(),
        OscAction::Reply(data) => push_reply(replies, &msg.addr, Ok(data)),
        OscAction::CueQuery { who, property } => {
            let result = match slot.workspace.lock() {
                Ok(ws) => crate::engine::osc_query::cue_query(&ws, &who, &property),
                Err(_) => Err(crate::engine::osc_query::NotFound),
            };
            push_reply(replies, &msg.addr, result);
        }
        OscAction::WorkspaceQuery(addr) => {
            let result = match slot.workspace.lock() {
                Ok(ws) => crate::engine::osc_query::workspace_query(&ws, &addr),
                Err(_) => Err(crate::engine::osc_query::NotFound),
            };
            push_reply(replies, &msg.addr, result);
        }
        OscAction::ListWorkspaces => {
            let list: Vec<serde_json::Value> = state
                .workspaces
                .all()
                .iter()
                .map(|s| {
                    let name = s
                        .workspace
                        .lock()
                        .map(|w| {
                            w.file_path
                                .as_ref()
                                .and_then(|p| p.file_stem())
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| w.metadata.name.clone())
                        })
                        .unwrap_or_default();
                    serde_json::json!({
                        "uniqueID": s.uid,
                        "displayName": name,
                        "hasPasscode": crate::engine::osc_server::passcode_set(),
                        "version": env!("CARGO_PKG_VERSION"),
                    })
                })
                .collect();
            push_reply(replies, &msg.addr, Ok(serde_json::json!(list)));
        }
        OscAction::Unmatched => {}
    }
}

/// Whether OSC needs a passcode (`/workspaces` reports it, like QLab).
static PASSCODE_SET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn set_passcode_flag(passcode: &str) {
    PASSCODE_SET.store(!passcode.is_empty(), std::sync::atomic::Ordering::Relaxed);
}

/// Whether OSC input asks for a passcode.
pub fn passcode_set() -> bool {
    PASSCODE_SET.load(std::sync::atomic::Ordering::Relaxed)
}

/// The workspace id in `/workspace/{id}/…`, if the address has one.
fn workspace_id_in(addr: &str) -> Option<&str> {
    let rest = addr.strip_prefix("/workspace/")?;
    let id = rest.split('/').next()?;
    (!id.is_empty()).then_some(id)
}

/// `translation[/x|/y][/live]` → `((x, y), live)`; a missing axis is `null`
/// (kept as it is).
/// The pixel offsets of a `translation` message; `None` = keep that axis.
type TranslationXY = (Option<f64>, Option<f64>);

fn translation_args(action: &str, args: &[rosc::OscType]) -> Option<(TranslationXY, bool)> {
    let (base, live) = match action.strip_suffix("/live") {
        Some(b) => (b, true),
        None => (action, false),
    };
    let one = || numeric_arg(args.get(..1)?);
    let xy = match base {
        "translation" => (Some(one()?), Some(numeric_arg(args.get(1..2)?)?)),
        "translation/x" => (Some(one()?), None),
        "translation/y" => (None, Some(one()?)),
        _ => return None,
    };
    Some((xy, live))
}

/// QLab `scale {x} {y}` (or one value) → one uniform factor, 1 = 100 %.
/// `None` for unequal axes (Cued has a single scale) or out of 0.01–100.
fn uniform_scale(args: &[rosc::OscType]) -> Option<f64> {
    let x = numeric_arg(args.get(..1)?)?;
    if let Some(y) = args.get(1..2) {
        ((numeric_arg(y)? - x).abs() < 1e-9).then_some(())?;
    }
    (0.01..=100.0).contains(&x).then_some(x)
}

/// `sliderLevel[/live] {n} {dB}` or `sliderLevel/{n}[/live] {dB}` with
/// n ≥ 1 → `(column n − 1, dB, live)`.  `-inf` is −60 dB (silent).
fn output_fader(action: &str, args: &[rosc::OscType]) -> Option<(usize, f64, bool)> {
    use rosc::OscType;
    let (base, live) = match action.strip_suffix("/live") {
        Some(b) => (b, true),
        None => (action, false),
    };
    let rest = base.strip_prefix("sliderLevel")?;
    let (n, db_arg) = if rest.is_empty() {
        (numeric_arg(args.get(..1)?)?, args.get(1)?)
    } else {
        (rest.strip_prefix('/')?.parse::<f64>().ok()?, args.first()?)
    };
    (n >= 1.0 && n.fract() == 0.0 && n <= 64.0).then_some(())?;
    let db = match db_arg {
        OscType::String(s) if s.eq_ignore_ascii_case("-inf") => -60.0,
        other => numeric_arg(std::slice::from_ref(other))?,
    };
    Some((n as usize - 1, db.clamp(-60.0, 12.0), live))
}

/// `sliderLevel/live 0 {dB}` or `sliderLevel/0/live {dB}`: the main level of
/// the playing cue, changed live only.
fn live_main_level(action: &str, args: &[rosc::OscType]) -> Option<f64> {
    let base = match action {
        "sliderLevel/live" => "sliderLevel",
        "sliderLevel/0/live" => "sliderLevel/0",
        _ => return None,
    };
    property_write(base, args)?.get("volume_db")?.as_f64()
}

/// `/cue/{n}/{property} {value}` → the cue properties to update, for the
/// basic properties every cue has.  `None` when the property isn't one of
/// these or the argument doesn't fit.
fn property_write(property: &str, args: &[rosc::OscType]) -> Option<serde_json::Value> {
    use rosc::OscType;
    let text = || match args.first()? {
        OscType::String(s) => Some(s.clone()),
        OscType::Int(i) => Some(i.to_string()),
        OscType::Float(f) => Some(f.to_string()),
        _ => None,
    };
    let ms = |v: f64| (v.is_finite() && v >= 0.0).then(|| (v * 1000.0).round() as u64);
    let json = match property {
        "name" => serde_json::json!({ "name": text()? }),
        "number" => serde_json::json!({ "number": text()? }),
        "notes" => serde_json::json!({ "notes": text()? }),
        "preWait" => serde_json::json!({ "pre_wait_ms": ms(numeric_arg(args)?)? }),
        "postWait" => serde_json::json!({ "post_wait_ms": ms(numeric_arg(args)?)? }),
        "continueMode" => {
            let mode = match numeric_arg(args)? as i64 {
                0 => "do_not_continue",
                1 => "auto_continue",
                2 => "auto_follow",
                _ => return None,
            };
            serde_json::json!({ "continue_mode": mode })
        }
        "colorName" => {
            let c = text()?.to_ascii_lowercase();
            let known = [
                "none", "red", "orange", "yellow", "green", "cyan", "blue", "purple", "pink",
                "white", "black",
            ];
            known.contains(&c.as_str()).then_some(())?;
            serde_json::json!({ "color": c })
        }
        // Media (QLab dictionary). Cue types without the field ignore it.
        "sliderLevel" | "sliderLevel/0" | "level" | "level/0/0" => {
            // Only the main level: `sliderLevel 0 {dB}`, `sliderLevel/0 {dB}`,
            // `level 0 0 {dB}` or `level/0/0 {dB}`.
            let db_arg = match property {
                "sliderLevel" => {
                    (numeric_arg(&args[..args.len().min(1)])? == 0.0).then_some(())?;
                    args.get(1)?
                }
                "level" => {
                    (numeric_arg(&args[..args.len().min(1)])? == 0.0).then_some(())?;
                    (numeric_arg(args.get(1..2)?)? == 0.0).then_some(())?;
                    args.get(2)?
                }
                _ => args.first()?,
            };
            let db = match db_arg {
                OscType::String(s) if s.eq_ignore_ascii_case("-inf") => -120.0,
                other => numeric_arg(std::slice::from_ref(other))?,
            };
            serde_json::json!({ "volume_db": db.clamp(-120.0, 12.0) })
        }
        "rate" => {
            let r = numeric_arg(args)?;
            (0.03..=33.0).contains(&r).then_some(())?;
            serde_json::json!({ "rate": r })
        }
        "playCount" => {
            let n = numeric_arg(args)?;
            (n >= 1.0 && n.fract() == 0.0).then_some(())?;
            serde_json::json!({ "loop_count": (n as u64 - 1).min(u32::MAX as u64 - 1) })
        }
        "infiniteLoop" => {
            let on = bool_arg(args)?;
            serde_json::json!({ "loop_count": if on { u32::MAX } else { 0 } })
        }
        "startTime" => serde_json::json!({ "start_time_ms": ms(numeric_arg(args)?)? }),
        "endTime" => serde_json::json!({ "end_time_ms": ms(numeric_arg(args)?)? }),
        "duration" => {
            // Fade and Wait cues have an editable duration.
            let d = ms(numeric_arg(args)?).filter(|&d| d > 0)?;
            serde_json::json!({ "fade_duration_ms": d, "wait_duration_ms": d })
        }
        // Cued scales uniformly: `scale {x} {y}` only when x == y, or one value.
        "scale" => serde_json::json!({ "geometry.scale": uniform_scale(args)? }),
        "opacity" => {
            let o = numeric_arg(args)?;
            (0.0..=1.0).contains(&o).then_some(())?;
            serde_json::json!({ "layer_style.opacity": o })
        }
        _ => return None,
    };
    Some(json)
}

/// A reply's JSON, as QLab sends it: the address asked, in full (QLab clients
/// match replies by it), plus `workspace_id` when it named a workspace.
fn reply_json(raw_addr: &str, mut body: serde_json::Value) -> serde_json::Value {
    body["address"] = serde_json::json!(raw_addr);
    if let Some(id) = workspace_id_in(raw_addr) {
        body["workspace_id"] = serde_json::json!(id);
    }
    body
}

/// Queue a `/reply{address}` with only a status (QLab's "denied").
fn push_status(replies: &mut Vec<Vec<u8>>, raw_addr: &str, status: &str) {
    let json = reply_json(raw_addr, serde_json::json!({ "status": status }));
    if let Ok(bytes) = rosc::encoder::encode(&rosc::OscPacket::Message(rosc::OscMessage {
        addr: format!("/reply{raw_addr}"),
        args: vec![rosc::OscType::String(json.to_string())],
    })) {
        replies.push(bytes);
    }
}

/// Queue a QLab-style `/reply{address}` carrying `{address, status, data}`.
fn push_reply(
    replies: &mut Vec<Vec<u8>>,
    raw_addr: &str,
    result: crate::engine::osc_query::QueryResult,
) {
    let body = match result {
        Ok(data) => serde_json::json!({ "status": "ok", "data": data }),
        Err(_) => serde_json::json!({ "status": "error" }),
    };
    let json = reply_json(raw_addr, body);
    if let Ok(bytes) = rosc::encoder::encode(&rosc::OscPacket::Message(rosc::OscMessage {
        addr: format!("/reply{raw_addr}"),
        args: vec![rosc::OscType::String(json.to_string())],
    })) {
        replies.push(bytes);
    }
}

// ---------------------------------------------------------------------------
// QLab-compatible addresses
// ---------------------------------------------------------------------------

/// `/workspace/{id}/go` → `/go`. Which workspace the id names is decided in
/// `handle_message` (`workspace_id_in`).
fn strip_workspace_prefix(addr: &str) -> &str {
    match addr.strip_prefix("/workspace/") {
        Some(rest) => match rest.find('/') {
            Some(i) => &rest[i..],
            None => "/",
        },
        None => addr,
    }
}

/// The first string (or number, as QLab clients sometimes send) argument.
fn cue_number_arg(args: &[rosc::OscType]) -> Option<String> {
    args.iter().find_map(|a| match a {
        rosc::OscType::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        rosc::OscType::Int(i) => Some(i.to_string()),
        rosc::OscType::Float(f) => Some(format!("{f}")),
        _ => None,
    })
}

/// The Mixer by OSC: `/cued/patch/{name}/mute {0|1}`, `.../solo {0|1}` and
/// `.../level {dB}` (the fader). `{name}` is the Output Patch's name (or
/// its id); with no argument, mute and solo toggle.
fn patch_mix_action(addr: &str, args: &[rosc::OscType]) -> OscAction {
    let Some((patch, what)) = addr
        .strip_prefix("/cued/patch/")
        .and_then(|r| r.rsplit_once('/'))
    else {
        return OscAction::Unmatched;
    };
    if patch.is_empty() {
        return OscAction::Unmatched;
    }
    let value = match what {
        "mute" | "solo" => match args.first() {
            None => serde_json::Value::Null, // toggle
            Some(_) => match bool_arg(args) {
                Some(b) => serde_json::json!(b),
                None => return OscAction::Unmatched,
            },
        },
        "level" => match numeric_arg(args) {
            Some(db) if db.is_finite() => serde_json::json!(db.clamp(-60.0, 12.0)),
            _ => return OscAction::Unmatched,
        },
        _ => return OscAction::Unmatched,
    };
    OscAction::Command(serde_json::json!({
        "command": "patch_mix", "patch": patch, "field": what, "value": value,
    }))
}

/// A boolean argument as QLab takes it (`1`/`0`, `true`/`false`).
fn bool_arg(args: &[rosc::OscType]) -> Option<bool> {
    args.first().and_then(|a| match a {
        rosc::OscType::Bool(b) => Some(*b),
        rosc::OscType::Int(i) => Some(*i != 0),
        rosc::OscType::Long(i) => Some(*i != 0),
        rosc::OscType::Float(f) => Some(*f != 0.0),
        rosc::OscType::String(s) => match s.trim() {
            "1" | "true" | "yes" => Some(true),
            "0" | "false" | "no" => Some(false),
            _ => None,
        },
        _ => None,
    })
}

/// QLab 5 OSC dictionary, the subset Cued can honour: workspace transport,
/// playhead/selection and per-cue transport. Cue numbers may also be the
/// special names `selected`, `playhead` (`playbackPosition`) and `active`.
fn resolve_qlab(addr: &str, args: &[rosc::OscType]) -> OscAction {
    let addr = strip_workspace_prefix(addr);
    let cmd = |c: &str| OscAction::Command(serde_json::json!({ "command": c }));
    let cue =
        |c: &str, n: &str| OscAction::Command(serde_json::json!({ "command": c, "cue_number": n }));
    match addr {
        "/thump" => return OscAction::Reply(serde_json::json!("thump")),
        "/workspaces" => return OscAction::ListWorkspaces,
        a if args.is_empty() && crate::engine::osc_query::is_workspace_query(a) => {
            return OscAction::WorkspaceQuery(a.to_string())
        }
        "/version" => return OscAction::Reply(serde_json::json!(env!("CARGO_PKG_VERSION"))),
        "/go" => {
            return match cue_number_arg(args) {
                Some(n) => cue("cue_go", &n),
                None => cmd("go"),
            }
        }
        "/stop" | "/panic" | "/panicInTime" => return cmd("stop_all"),
        "/hardStop" => return cmd("hard_stop_all"),
        "/pause" => return cmd("pause_all"),
        "/resume" => return cmd("resume_all"),
        "/playhead/next" | "/playbackPosition/next" | "/select/next" => return cmd("select_next"),
        "/playhead/previous" | "/playbackPosition/previous" | "/select/previous" => {
            return cmd("select_previous")
        }
        "/cue/start" => {
            return match cue_number_arg(args) {
                Some(n) => cue("cue_start", &n),
                None => OscAction::Unmatched,
            }
        }
        _ => {}
    }
    if let Some(n) = addr.strip_prefix("/go/") {
        if !n.is_empty() && !n.contains('/') {
            return cue("cue_go", n);
        }
    }
    for prefix in ["/playhead/", "/playbackPosition/", "/select/"] {
        if let Some(n) = addr.strip_prefix(prefix) {
            if !n.is_empty() && !n.contains('/') {
                return cue("cue_select", n);
            }
        }
    }
    let Some(rest) = addr.strip_prefix("/cue/") else {
        return OscAction::Unmatched;
    };
    let Some((number, action)) = rest.split_once('/') else {
        return OscAction::Unmatched;
    };
    if number.is_empty() {
        return OscAction::Unmatched;
    }
    // A property with no argument is a read (QLab replies with its value).
    if args.is_empty() && crate::engine::osc_query::is_cue_property(action) {
        return OscAction::CueQuery {
            who: number.to_string(),
            property: action.to_string(),
        };
    }
    // `/cue/{n}/fileTarget {path}`: point a media cue at another file.
    if action == "fileTarget" {
        if let Some(rosc::OscType::String(path)) = args.first() {
            let path = path.trim();
            if !path.is_empty() {
                return OscAction::Command(serde_json::json!({
                    "command": "cue_file_target", "cue_number": number, "path": path,
                }));
            }
        }
    }
    // QLab output faders: `sliderLevel {n} {dB}` for n ≥ 1 (0 is the main).
    if let Some((output, db, live)) = output_fader(action, args) {
        return OscAction::Command(serde_json::json!({
            "command": "cue_output_trim", "cue_number": number,
            "output": output, "value": db, "live": live,
        }));
    }
    // `/live` variants change only the playing instance (no undo, not saved).
    if let Some(db) = live_main_level(action, args) {
        return OscAction::Command(serde_json::json!({
            "command": "cue_live_level", "cue_number": number, "value": db,
        }));
    }
    // QLab `translation {x} {y}` / `translation/x {n}` / `translation/y {n}`,
    // optionally `/live`. Converted to Cued's pan by the frontend + backend.
    if let Some((axis_args, live)) = translation_args(action, args) {
        return OscAction::Command(serde_json::json!({
            "command": "cue_translation", "cue_number": number,
            "x": axis_args.0, "y": axis_args.1, "live": live,
        }));
    }
    if action == "scale/live" {
        return match uniform_scale(args) {
            Some(v) => OscAction::Command(serde_json::json!({
                "command": "cue_live_scale", "cue_number": number, "value": v,
            })),
            None => OscAction::Unmatched,
        };
    }
    if let Some(base @ ("rate" | "opacity")) = action.strip_suffix("/live") {
        let key = if base == "rate" {
            "rate"
        } else {
            "layer_style.opacity"
        };
        return match property_write(base, args).and_then(|p| p.get(key)?.as_f64()) {
            Some(v) => OscAction::Command(serde_json::json!({
                "command": if base == "rate" { "cue_live_rate" } else { "cue_live_opacity" },
                "cue_number": number, "value": v,
            })),
            None => OscAction::Unmatched,
        };
    }
    // A property with an argument is a write (QLab's dictionary names).
    if let Some(properties) = property_write(action, args) {
        return OscAction::Command(serde_json::json!({
            "command": "cue_set_properties", "cue_number": number, "properties": properties,
        }));
    }
    let command = match action {
        "start" => "cue_start",
        "stop" | "panic" | "panicInTime" => "cue_stop",
        "hardStop" => "cue_hard_stop",
        "pause" => "cue_pause",
        "resume" => "cue_resume",
        "togglePause" => "cue_toggle_pause",
        "loadAt" => {
            // `loadAt {seconds}` or `loadAt {h} {m} {s}`.
            let nums: Vec<f64> = args
                .iter()
                .filter_map(|a| numeric_arg(std::slice::from_ref(a)))
                .collect();
            let secs = match nums.as_slice() {
                [s] => *s,
                [h, m, s] => h * 3600.0 + m * 60.0 + s,
                _ => return OscAction::Unmatched,
            };
            return OscAction::Command(serde_json::json!({
                "command": "cue_load_at", "cue_number": number, "value": secs,
            }));
        }
        // QLab 5.6: the Fade cue's path Loop / Smooth checkboxes.
        "pathLoop" | "pathSmooth" => {
            let field = if action == "pathLoop" {
                "loop_path"
            } else {
                "smooth"
            };
            return match bool_arg(args) {
                Some(on) => OscAction::Command(serde_json::json!({
                    "command": "cue_set_path_flag", "cue_number": number, "field": field, "value": on,
                })),
                None => OscAction::Unmatched,
            };
        }
        "armed" => {
            return match bool_arg(args) {
                Some(armed) => OscAction::Command(serde_json::json!({
                    "command": "cue_set_armed", "cue_number": number, "value": armed,
                })),
                None => OscAction::Unmatched,
            }
        }
        _ => return OscAction::Unmatched,
    };
    cue(command, number)
}

fn format_osc_arg(arg: &rosc::OscType) -> String {
    match arg {
        rosc::OscType::Int(i) => format!("i:{i}"),
        rosc::OscType::Float(f) => format!("f:{f}"),
        rosc::OscType::Double(d) => format!("d:{d}"),
        rosc::OscType::String(s) => format!("s:{s:?}"),
        rosc::OscType::Bool(b) => format!("b:{b}"),
        rosc::OscType::Long(l) => format!("l:{l}"),
        rosc::OscType::Blob(b) => format!("blob({} bytes)", b.len()),
        rosc::OscType::Nil => "nil".to_string(),
        rosc::OscType::Inf => "inf".to_string(),
        _ => "?".to_string(),
    }
}

/// First numeric argument of an OSC message, as f64.
fn numeric_arg(args: &[rosc::OscType]) -> Option<f64> {
    args.iter().find_map(|a| match a {
        rosc::OscType::Float(f) => Some(*f as f64),
        rosc::OscType::Double(d) => Some(*d),
        rosc::OscType::Int(i) => Some(*i as f64),
        rosc::OscType::Long(l) => Some(*l as f64),
        _ => None,
    })
}

/// Parse `/cued/cue/{number}/<action>` and build the command payload.
///
/// Actions:
/// - `go` / `select` / `stop` — no argument.
/// - `seek <seconds>` — absolute position within the clip.
/// - `seek/relative <±seconds>` — jump from the current position.
/// - `seek/percent <0..1>` — fraction of the clip (fader-friendly).
fn parse_cue_address(addr: &str, args: &[rosc::OscType]) -> serde_json::Value {
    let parts: Vec<&str> = addr.splitn(7, '/').collect();
    // parts: ["", "cued", "cue", "{number}", "action", ("seek mode")]
    if parts.len() < 5 {
        return serde_json::json!({});
    }
    let number = parts[3];
    let action = parts[4];

    if action == "seek" {
        let mode = match parts.get(5) {
            None => "absolute",
            Some(&"relative") => "relative",
            Some(&"percent") => "percent",
            Some(_) => return serde_json::json!({}),
        };
        let Some(value) = numeric_arg(args) else {
            return serde_json::json!({});
        };
        return serde_json::json!({
            "command": "cue_seek",
            "cue_number": number,
            "seek_mode": mode,
            "value": value,
        });
    }

    if parts.len() != 5 {
        return serde_json::json!({});
    }
    let command = match action {
        "go" => "cue_go",
        "select" => "cue_select",
        "stop" => "cue_stop",
        _ => return serde_json::json!({}),
    };
    serde_json::json!({ "command": command, "cue_number": number })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    /// A UDP packet of bundles nested `depth` deep around one message.
    fn nested_bundle(depth: usize) -> Vec<u8> {
        let mut inner = rosc::encoder::encode(&rosc::OscPacket::Message(rosc::OscMessage {
            addr: "/go".into(),
            args: vec![],
        }))
        .unwrap();
        for _ in 0..depth {
            let mut b = b"#bundle\0".to_vec();
            b.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
            b.extend_from_slice(&(inner.len() as u32).to_be_bytes());
            b.extend_from_slice(&inner);
            inner = b;
        }
        inner
    }

    #[test]
    fn deeply_nested_bundles_are_dropped_before_decoding() {
        // ~65 KB of nesting — the most one UDP datagram can carry. Decoding
        // this overflows a 2 MB thread stack (the receive buffer is 4 KB
        // today, so it can't arrive whole yet; the guard keeps it that way).
        let evil = nested_bundle(3_000);
        assert!(evil.len() < 65_507);
        assert!(!bundle_depth_ok(&evil, MAX_BUNDLE_DEPTH));

        // Normal packets pass: a plain message, one bundle, the limit.
        let msg = nested_bundle(0);
        assert!(bundle_depth_ok(&msg, MAX_BUNDLE_DEPTH));
        assert!(bundle_depth_ok(&nested_bundle(1), MAX_BUNDLE_DEPTH));
        let at_limit = nested_bundle(MAX_BUNDLE_DEPTH);
        assert!(bundle_depth_ok(&at_limit, MAX_BUNDLE_DEPTH));
        assert!(!bundle_depth_ok(
            &nested_bundle(MAX_BUNDLE_DEPTH + 1),
            MAX_BUNDLE_DEPTH
        ));

        // What passes the guard decodes fine even on a small stack.
        std::thread::Builder::new()
            .stack_size(128 * 1024)
            .spawn(move || {
                let (_, p) = rosc::decoder::decode_udp(&at_limit).unwrap();
                assert_eq!(first_message(&p).unwrap().addr, "/go");
            })
            .unwrap()
            .join()
            .unwrap();

        // Truncated / garbage input never panics the guard.
        for cut in 0..evil.len().min(200) {
            let _ = bundle_depth_ok(&evil[..cut], MAX_BUNDLE_DEPTH);
        }
        let _ = bundle_depth_ok(b"#bundle\0\xff\xff\xff\xff", MAX_BUNDLE_DEPTH);
    }

    #[test]
    fn odd_addresses_and_arguments_never_panic() {
        use rosc::OscType as T;
        let addrs = [
            "",
            "/",
            "//",
            "/cue",
            "/cue/",
            "/cue//start",
            "/cue/\u{0}/start",
            "/cue/1/../../start",
            "/cue/1.5.6.7/level/0/0/0",
            "/go/",
            "/select/",
            "/playhead/",
            "/cue_id//x",
            "/inkue/cue/1/start",
            "/cued/cue/★/start",
            "/workspace/x/go",
            "/cue/1/sliderLevel/-1",
        ];
        let argsets: Vec<Vec<T>> = vec![
            vec![],
            vec![T::Float(f32::NAN)],
            vec![T::Float(f32::INFINITY), T::Double(-1e308)],
            vec![T::Int(i32::MIN), T::Long(i64::MAX)],
            vec![T::String("\u{0}".repeat(1000))],
            vec![T::Blob(vec![0; 100]), T::Nil, T::Inf, T::Bool(true)],
        ];
        for a in addrs {
            for args in &argsets {
                let _ = resolve_action(a, args);
                let _ = parse_cue_address(a, args);
                let _ = numeric_arg(args);
                for x in args {
                    let _ = format_osc_arg(x);
                }
            }
        }
    }

    use super::*;

    fn command_of(a: OscAction) -> serde_json::Value {
        match a {
            OscAction::Command(v) => v,
            OscAction::Reply(v) => serde_json::json!({ "reply": v }),
            _ => serde_json::json!(null),
        }
    }

    #[test]
    fn qlab_addresses_resolve_with_or_without_a_workspace() {
        use rosc::OscType::{Float, Int, String as S};
        let r = |a: &str, args: Vec<rosc::OscType>| command_of(resolve_action(a, &args));
        assert_eq!(r("/go", vec![])["command"], "go");
        assert_eq!(r("/workspace/My-Show/go", vec![])["command"], "go");
        assert_eq!(r("/workspace/ABC-123/stop", vec![])["command"], "stop_all");
        assert_eq!(r("/panic", vec![])["command"], "stop_all");
        assert_eq!(r("/hardStop", vec![])["command"], "hard_stop_all");
        assert_eq!(r("/pause", vec![])["command"], "pause_all");
        assert_eq!(r("/resume", vec![])["command"], "resume_all");
        assert_eq!(r("/playhead/next", vec![])["command"], "select_next");
        assert_eq!(
            r("/playbackPosition/previous", vec![])["command"],
            "select_previous"
        );
        // GO a specific cue: argument (a string, per QLab) or address.
        let g = r("/go", vec![S("12.5".into())]);
        assert_eq!(
            (g["command"].as_str(), g["cue_number"].as_str()),
            (Some("cue_go"), Some("12.5"))
        );
        assert_eq!(r("/go/7", vec![])["cue_number"], "7");
        assert_eq!(r("/playhead/3", vec![])["command"], "cue_select");
        // Per-cue transport, nested numbers and the special names.
        for (action, command) in [
            ("start", "cue_start"),
            ("stop", "cue_stop"),
            ("hardStop", "cue_hard_stop"),
            ("pause", "cue_pause"),
            ("resume", "cue_resume"),
            ("togglePause", "cue_toggle_pause"),
            ("panic", "cue_stop"),
        ] {
            let v = r(&format!("/cue/1.2/{action}"), vec![]);
            assert_eq!(
                (v["command"].as_str(), v["cue_number"].as_str()),
                (Some(command), Some("1.2"))
            );
        }
        assert_eq!(r("/cue/selected/start", vec![])["cue_number"], "selected");
        assert_eq!(r("/cue/start", vec![Int(4)])["cue_number"], "4");
        let l = r("/cue/9/loadAt", vec![Float(12.5)]);
        assert_eq!(
            (l["command"].as_str(), l["value"].as_f64()),
            (Some("cue_load_at"), Some(12.5))
        );
        let l = r("/cue/9/loadAt", vec![Int(1), Int(2), Float(3.0)]);
        assert_eq!(l["value"].as_f64(), Some(3723.0));
        let p = r("/cue/9/pathLoop", vec![Int(1)]);
        assert_eq!(
            (
                p["command"].as_str(),
                p["field"].as_str(),
                p["value"].as_bool()
            ),
            (Some("cue_set_path_flag"), Some("loop_path"), Some(true))
        );
        assert_eq!(r("/cue/9/pathSmooth", vec![Int(0)])["field"], "smooth");
        assert!(matches!(
            resolve_action("/cue/9/pathSmooth", &[]),
            OscAction::CueQuery { ref who, ref property } if who == "9" && property == "pathSmooth"
        ));
        assert!(
            matches!(resolve_action("/workspace/x/cueLists", &[]), OscAction::WorkspaceQuery(ref a) if a == "/cueLists")
        );
        assert!(matches!(
            resolve_action("/playhead", &[]),
            OscAction::WorkspaceQuery(_)
        ));
        let w = r("/cue/selected/name", vec![S("Preshow".into())]);
        assert_eq!(
            (
                w["command"].as_str(),
                w["cue_number"].as_str(),
                &w["properties"]
            ),
            (
                Some("cue_set_properties"),
                Some("selected"),
                &serde_json::json!({ "name": "Preshow" })
            )
        );
        assert_eq!(
            r("/cue/2/preWait", vec![Float(1.5)])["properties"]["pre_wait_ms"],
            1500
        );
        assert_eq!(
            r("/cue/2/continueMode", vec![Int(2)])["properties"]["continue_mode"],
            "auto_follow"
        );
        assert_eq!(
            r("/cue/2/colorName", vec![S("Red".into())])["properties"]["color"],
            "red"
        );
        assert_eq!(
            r("/cue/2/number", vec![Int(7)])["properties"]["number"],
            "7"
        );
        assert!(r("/cue/2/colorName", vec![S("mauve".into())]).is_null());
        assert!(r("/cue/2/preWait", vec![Float(-1.0)]).is_null());
        assert!(r("/cue/2/continueMode", vec![Int(5)]).is_null());
        let live = r("/cue/1/sliderLevel/live", vec![Int(0), Float(-9.0)]);
        assert_eq!(
            (live["command"].as_str(), live["value"].as_f64()),
            (Some("cue_live_level"), Some(-9.0))
        );
        assert_eq!(
            r("/cue/1/sliderLevel/0/live", vec![Float(-2.0)])["value"],
            -2.0
        );
        assert_eq!(
            r("/cue/1/sliderLevel/live", vec![Int(2), Float(-9.0)])["output"],
            1
        );
        let lr = r("/cue/1/rate/live", vec![Float(0.5)]);
        assert_eq!(
            (lr["command"].as_str(), lr["value"].as_f64()),
            (Some("cue_live_rate"), Some(0.5))
        );
        assert!(r("/cue/1/rate/live", vec![Float(40.0)]).is_null());
        let lo = r("/cue/1/opacity/live", vec![Float(0.25)]);
        assert_eq!(
            (lo["command"].as_str(), lo["value"].as_f64()),
            (Some("cue_live_opacity"), Some(0.25))
        );
        assert!(r("/cue/1/opacity/live", vec![Float(2.0)]).is_null());
        assert_eq!(
            r("/cue/1/scale", vec![Float(1.5), Float(1.5)])["properties"]["geometry.scale"],
            1.5
        );
        assert_eq!(
            r("/cue/1/scale", vec![Float(0.5)])["properties"]["geometry.scale"],
            0.5
        );
        assert!(
            r("/cue/1/scale", vec![Float(1.5), Float(2.0)]).is_null(),
            "non-uniform"
        );
        assert!(r("/cue/1/scale", vec![Float(0.0)]).is_null());
        let ls = r("/cue/1/scale/live", vec![Int(2), Int(2)]);
        assert_eq!(
            (ls["command"].as_str(), ls["value"].as_f64()),
            (Some("cue_live_scale"), Some(2.0))
        );
        let lvl = |a: &str, args| r(a, args)["properties"]["volume_db"].clone();
        assert_eq!(lvl("/cue/1/sliderLevel", vec![Int(0), Float(-6.0)]), -6.0);
        assert_eq!(lvl("/cue/1/sliderLevel/0", vec![Float(-3.0)]), -3.0);
        assert_eq!(
            lvl("/cue/1/level", vec![Int(0), Int(0), Float(-10.0)]),
            -10.0
        );
        assert_eq!(lvl("/cue/1/sliderLevel/0", vec![S("-inf".into())]), -120.0);
        let f = r("/cue/7/fileTarget", vec![S("/show/sfx/door.wav".into())]);
        assert_eq!(
            (f["command"].as_str(), f["path"].as_str()),
            (Some("cue_file_target"), Some("/show/sfx/door.wav"))
        );
        assert_ne!(
            r("/cue/7/fileTarget", vec![S("  ".into())])["command"],
            "cue_file_target"
        );
        let o = r("/cue/1/sliderLevel", vec![Int(3), Float(-6.0)]);
        assert_eq!(
            (
                o["command"].as_str(),
                o["output"].as_u64(),
                o["value"].as_f64(),
                o["live"].as_bool()
            ),
            (Some("cue_output_trim"), Some(2), Some(-6.0), Some(false))
        );
        let o = r("/cue/1/sliderLevel/2/live", vec![S("-inf".into())]);
        assert_eq!(
            (
                o["output"].as_u64(),
                o["value"].as_f64(),
                o["live"].as_bool()
            ),
            (Some(1), Some(-60.0), Some(true))
        );
        assert!(r("/cue/1/level", vec![Int(1), Int(2), Float(-6.0)]).is_null());
        assert_eq!(
            r("/cue/1/rate", vec![Float(1.5)])["properties"]["rate"],
            1.5
        );
        assert!(r("/cue/1/rate", vec![Float(50.0)]).is_null());
        assert_eq!(
            r("/cue/1/playCount", vec![Int(3)])["properties"]["loop_count"],
            2
        );
        assert!(r("/cue/1/playCount", vec![Int(0)]).is_null());
        assert_eq!(
            r("/cue/1/infiniteLoop", vec![Int(1)])["properties"]["loop_count"],
            u32::MAX
        );
        assert_eq!(
            r("/cue/1/startTime", vec![Float(2.0)])["properties"]["start_time_ms"],
            2000
        );
        assert_eq!(
            r("/cue/1/duration", vec![Float(4.0)])["properties"]["fade_duration_ms"],
            4000
        );
        assert!(r("/cue/1/duration", vec![Float(0.0)]).is_null());
        assert_eq!(
            r("/cue/1/opacity", vec![Float(0.5)])["properties"]["layer_style.opacity"],
            0.5
        );
        let a = r("/cue/9/armed", vec![Int(0)]);
        assert_eq!(
            (a["command"].as_str(), a["value"].as_bool()),
            (Some("cue_set_armed"), Some(false))
        );
        // Heartbeat and version reply.
        assert_eq!(r("/workspace/x/thump", vec![])["reply"], "thump");
        assert_eq!(r("/version", vec![])["reply"], env!("CARGO_PKG_VERSION"));
        // Things Cued doesn't do stay unmatched.
        assert!(matches!(
            resolve_action("/cue/9/armed", &[]),
            OscAction::CueQuery { .. }
        ));
        assert!(r("/cue//start", vec![]).is_null());
        assert!(r("/reset", vec![]).is_null());
        // (colorName is a write now — see cue_set_properties above.)
    }

    #[test]
    fn permissions_split_control_edit_and_view() {
        use rosc::OscType::{Int, String as S};
        let all = Permissions {
            control: true,
            edit: true,
        };
        let view_only = Permissions {
            control: false,
            edit: false,
        };
        let control_only = Permissions {
            control: true,
            edit: false,
        };
        let go = resolve_action("/go", &[]);
        let rename = resolve_action("/cue/1/name", &[S("x".into())]);
        let arm = resolve_action("/cue/1/armed", &[Int(0)]);
        let read = resolve_action("/cue/1/name", &[]);
        let mv = resolve_action("/cue/1/translation", &[Int(1), Int(2)]);
        let mv_live = resolve_action("/cue/1/translation/live", &[Int(1), Int(2)]);
        assert!(!permitted(&mv, control_only) && permitted(&mv_live, control_only));
        let thump = resolve_action("/thump", &[]);
        assert!(permitted(&go, all) && permitted(&rename, all));
        assert!(!permitted(&go, view_only) && !permitted(&rename, view_only));
        assert!(permitted(&read, view_only) && permitted(&thump, view_only));
        assert!(permitted(&go, control_only));
        assert!(!permitted(&rename, control_only) && !permitted(&arm, control_only));
        let old: crate::preferences::OscReceiveConfig = serde_json::from_str("{}").unwrap();
        assert!(
            old.allow_control && old.allow_edit,
            "older settings keep full access"
        );
    }

    #[test]
    fn port_in_use_message_names_the_port_and_the_fix() {
        let e = std::io::Error::from(std::io::ErrorKind::AddrInUse);
        let m = port_error_message(53000, &e);
        assert!(m.contains("53000") && m.contains("in use") && m.contains("Preferences"));
        let other = port_error_message(
            80,
            &std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        );
        assert!(other.contains("Can't open OSC port 80"));
    }

    #[test]
    fn version_needs_no_passcode_but_go_does() {
        let mut gate = PasscodeGate::default();
        let ip: std::net::IpAddr = "10.0.0.2".parse().unwrap();
        let now = Instant::now();
        assert_eq!(
            gate.check("pw", ip, &msg("/version", vec![]), now),
            Gate::Pass
        );
        assert_eq!(
            gate.check("pw", ip, &msg("/workspace/x/go", vec![]), now),
            Gate::Denied
        );
        assert_eq!(
            gate.check(
                "pw",
                ip,
                &msg(
                    "/workspace/x/connect",
                    vec![rosc::OscType::String("pw".into())]
                ),
                now
            ),
            Gate::Connected
        );
        assert_eq!(gate.check("pw", ip, &msg("/go", vec![]), now), Gate::Pass);
    }

    #[test]
    fn legacy_inkue_addresses_still_resolve() {
        assert!(matches!(
            resolve_action("/cued/go", &[]),
            OscAction::Command(_)
        ));
        assert!(matches!(
            resolve_action("/inkue/go", &[]),
            OscAction::Command(_)
        ));
        assert!(matches!(
            resolve_action("/nope/go", &[]),
            OscAction::Unmatched
        ));
    }

    fn msg(addr: &str, args: Vec<rosc::OscType>) -> rosc::OscPacket {
        rosc::OscPacket::Message(rosc::OscMessage {
            addr: addr.into(),
            args,
        })
    }

    #[test]
    fn passcode_gate_requires_connect_first() {
        let mut g = PasscodeGate::default();
        let a: std::net::IpAddr = "10.0.0.5".parse().unwrap();
        let b: std::net::IpAddr = "10.0.0.6".parse().unwrap();
        let t = Instant::now();
        let go = msg("/cued/go", vec![]);
        // No passcode configured: everything passes.
        assert_eq!(g.check("", a, &go, t), Gate::Pass);
        // Passcode set: denied until connected.
        assert_eq!(g.check("1234", a, &go, t), Gate::Denied);
        let bad = msg("/connect", vec![rosc::OscType::String("0000".into())]);
        assert_eq!(g.check("1234", a, &bad, t), Gate::BadPass);
        assert_eq!(g.check("1234", a, &go, t), Gate::Denied);
        let good = msg("/connect", vec![rosc::OscType::String("1234".into())]);
        assert_eq!(g.check("1234", a, &good, t), Gate::Connected);
        assert_eq!(g.check("1234", a, &go, t), Gate::Pass);
        // Another sender is still not connected.
        assert_eq!(g.check("1234", b, &go, t), Gate::Denied);
        // Integer passcodes (some controllers send numbers) work too.
        let int = msg("/connect", vec![rosc::OscType::Int(1234)]);
        assert_eq!(g.check("1234", b, &int, t), Gate::Connected);
        // Disconnect, then denied again.
        assert_eq!(
            g.check("1234", a, &msg("/disconnect", vec![]), t),
            Gate::Disconnected
        );
        assert_eq!(g.check("1234", a, &go, t), Gate::Denied);
    }

    #[test]
    fn passcode_gate_expires_idle_senders() {
        let mut g = PasscodeGate::default();
        let a: std::net::IpAddr = "10.0.0.5".parse().unwrap();
        let t = Instant::now();
        let good = msg("/connect", vec![rosc::OscType::String("pw".into())]);
        assert_eq!(g.check("pw", a, &good, t), Gate::Connected);
        let go = msg("/cued/go", vec![]);
        assert_eq!(g.check("pw", a, &go, t + PASSCODE_IDLE / 2), Gate::Pass);
        // Activity refreshed the session…
        assert_eq!(g.check("pw", a, &go, t + PASSCODE_IDLE), Gate::Pass);
        // …but a full idle period later it is gone.
        assert_eq!(g.check("pw", a, &go, t + PASSCODE_IDLE * 3), Gate::Denied);
    }

    #[test]
    fn secret_eq_compares_exactly() {
        assert!(secret_eq("abc", "abc"));
        assert!(!secret_eq("abc", "abd"));
        assert!(!secret_eq("abc", "abcd"));
    }

    #[test]
    fn ip_allowlist_empty_accepts_all() {
        assert!(is_allowed(&[], "192.168.1.1"));
        assert!(is_allowed(&[], "10.0.0.1"));
    }

    #[test]
    fn ip_allowlist_filters_correctly() {
        let allowed = vec!["192.168.1.100".to_string()];
        assert!(is_allowed(&allowed, "192.168.1.100"));
        assert!(!is_allowed(&allowed, "192.168.1.101"));
        assert!(!is_allowed(&allowed, "127.0.0.1"));
    }

    #[test]
    fn parse_cue_go_address() {
        let payload = parse_cue_address("/cued/cue/1.5/go", &[]);
        assert_eq!(payload["command"], "cue_go");
        assert_eq!(payload["cue_number"], "1.5");
    }

    #[test]
    fn parse_cue_select_address() {
        let payload = parse_cue_address("/cued/cue/Intro/select", &[]);
        assert_eq!(payload["command"], "cue_select");
        assert_eq!(payload["cue_number"], "Intro");
    }

    #[test]
    fn parse_cue_stop_address() {
        let payload = parse_cue_address("/cued/cue/3/stop", &[]);
        assert_eq!(payload["command"], "cue_stop");
        assert_eq!(payload["cue_number"], "3");
    }

    #[test]
    fn parse_cue_seek_absolute() {
        let payload = parse_cue_address("/cued/cue/3/seek", &[rosc::OscType::Float(12.5)]);
        assert_eq!(payload["command"], "cue_seek");
        assert_eq!(payload["cue_number"], "3");
        assert_eq!(payload["seek_mode"], "absolute");
        assert_eq!(payload["value"], 12.5);
    }

    #[test]
    fn parse_cue_seek_relative_and_percent() {
        let rel = parse_cue_address("/cued/cue/1.5/seek/relative", &[rosc::OscType::Int(-10)]);
        assert_eq!(rel["seek_mode"], "relative");
        assert_eq!(rel["value"], -10.0);
        assert_eq!(rel["cue_number"], "1.5");

        let pct = parse_cue_address(
            "/cued/cue/Intro/seek/percent",
            &[rosc::OscType::Double(0.5)],
        );
        assert_eq!(pct["seek_mode"], "percent");
        assert_eq!(pct["value"], 0.5);
    }

    #[test]
    fn parse_cue_seek_without_value_is_ignored() {
        let payload = parse_cue_address("/cued/cue/3/seek", &[rosc::OscType::String("x".into())]);
        assert!(payload.get("command").is_none());
        let bad_mode =
            parse_cue_address("/cued/cue/3/seek/backwards", &[rosc::OscType::Float(1.0)]);
        assert!(bad_mode.get("command").is_none());
    }

    fn is_matched(addr: &str, args: &[rosc::OscType]) -> bool {
        !matches!(resolve_action(addr, args), OscAction::Unmatched)
    }

    #[test]
    fn mixer_addresses() {
        use rosc::OscType::{Float, Int};
        let cmd = |a: &str, args: Vec<rosc::OscType>| match resolve_action(a, &args) {
            OscAction::Command(c) => Some(c),
            _ => None,
        };
        let c = cmd("/cued/patch/Main PA/mute", vec![Int(1)]).unwrap();
        assert_eq!(c["command"], "patch_mix");
        assert_eq!(c["patch"], "Main PA");
        assert_eq!(c["field"], "mute");
        assert_eq!(c["value"], true);
        assert!(cmd("/cued/patch/Main/solo", vec![]).unwrap()["value"].is_null());
        assert_eq!(
            cmd("/cued/patch/Main/level", vec![Float(-90.0)]).unwrap()["value"],
            -60.0
        );
        assert!(cmd("/cued/patch/Main/level", vec![]).is_none());
        assert!(cmd("/cued/patch/Main/pan", vec![Int(1)]).is_none());
        assert!(cmd("/cued/patch//mute", vec![]).is_none());
    }

    #[test]
    fn resolve_action_matches_all_command_addresses() {
        for addr in [
            "/cued/go",
            "/cued/stop",
            "/cued/hardstop",
            "/cued/pause",
            "/cued/resume",
            "/cued/pause_toggle",
            "/cued/select/next",
            "/cued/select/previous",
            "/cued/cues/request",
            "/cued/playhead/request",
            "/cued/cue/11/go",
            "/cued/cue/11/select",
            "/cued/cue/11/stop",
        ] {
            assert!(is_matched(addr, &[]), "{addr} should match");
        }
        for addr in [
            "/cued/cue/11/seek",
            "/cued/cue/11/seek/relative",
            "/cued/cue/11/seek/percent",
        ] {
            assert!(
                is_matched(addr, &[rosc::OscType::Float(1.0)]),
                "{addr} should match"
            );
        }
    }

    #[test]
    fn resolve_action_flags_unknown_addresses() {
        assert!(!is_matched("/jog_wheel", &[rosc::OscType::Float(1.0)]));
        assert!(!is_matched("/cued/cue/11/teleport", &[]));
        assert!(!is_matched("/cued/cue/11/seek", &[])); // seek without a value
        assert!(!is_matched("/cued/nope", &[]));
    }

    #[test]
    fn replies_keep_the_full_address() {
        let mut out = Vec::new();
        push_reply(
            &mut out,
            "/workspace/second/runningCues",
            Ok(serde_json::json!([])),
        );
        push_status(&mut out, "/go", "denied");
        let decode = |b: &[u8]| match rosc::decoder::decode_udp(b).unwrap().1 {
            rosc::OscPacket::Message(m) => m,
            _ => panic!("not a message"),
        };
        let a = decode(&out[0]);
        assert_eq!(a.addr, "/reply/workspace/second/runningCues");
        let Some(rosc::OscType::String(j)) = a.args.first() else {
            panic!()
        };
        let j: serde_json::Value = serde_json::from_str(j).unwrap();
        assert_eq!(j["address"], "/workspace/second/runningCues");
        assert_eq!(j["workspace_id"], "second");
        let b = decode(&out[1]);
        assert_eq!(b.addr, "/reply/go");
        let Some(rosc::OscType::String(j)) = b.args.first() else {
            panic!()
        };
        assert!(serde_json::from_str::<serde_json::Value>(j)
            .unwrap()
            .get("workspace_id")
            .is_none());
    }

    #[test]
    fn workspace_ids_in_addresses() {
        assert_eq!(workspace_id_in("/workspace/Preshow/go"), Some("Preshow"));
        assert_eq!(
            workspace_id_in("/workspace/ABC-123/cue/1/start"),
            Some("ABC-123")
        );
        assert_eq!(workspace_id_in("/go"), None);
        assert_eq!(workspace_id_in("/workspace//go"), None);
        assert!(matches!(
            resolve_action("/workspaces", &[]),
            OscAction::ListWorkspaces
        ));
    }
}
