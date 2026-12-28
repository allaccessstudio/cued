//! Phone / tablet remote: a small web page any browser on the show network
//! can open (no app to install). Shows the standby cue, its notes and what is
//! running, with GO / Stop all / Pause all / Resume all, and tapping a cue
//! moves the Playhead.
//!
//! A deliberately tiny HTTP/1.1 server on std only: one request per
//! connection, JSON API under `/api/`, the page itself at `/`. Every API call
//! must carry the passcode (`X-Cued-Passcode` header); five wrong guesses from
//! an address lock it out for 30 s. Off by default; a passcode is required.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::Manager;

use crate::cue::types::CueState;
use crate::state::app_state::AppState;
use crate::state::WorkspaceSlot;

/// Default port of the remote page.
pub const DEFAULT_PORT: u16 = 53200;
const PAGE: &str = include_str!("remote.html");
const MAX_FAILS: u32 = 5;
const LOCKOUT: Duration = Duration::from_secs(30);

/// Machine-level settings (`<config>/Cued/remote.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteConfig {
    /// Serve the remote page.
    #[serde(default)]
    pub enabled: bool,
    /// TCP port.
    #[serde(default = "default_port")]
    pub port: u16,
    /// Required passcode.
    #[serde(default)]
    pub passcode: String,
}

fn default_port() -> u16 {
    DEFAULT_PORT
}

impl Default for RemoteConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: DEFAULT_PORT,
            passcode: String::new(),
        }
    }
}

static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Wrong-passcode lockout per address (bounded table).
static LOCKOUT_TABLE: crate::net_guard::Lockout =
    crate::net_guard::Lockout::new(MAX_FAILS, LOCKOUT, 4096);
/// At most this many requests handled at once; more are refused.
static CONNS: crate::net_guard::ConnLimit = crate::net_guard::ConnLimit::new(32);

/// Health-banner key for "the remote's port can't be opened".
const REMOTE_PORT_ALERT: &str = "remote-port";
/// How often a busy port is tried again.
const RETRY_EVERY: Duration = Duration::from_secs(5);

/// Whether the phone remote is serving, for Preferences → Remote.
#[derive(Debug, Clone, Default, Serialize)]
pub struct RemoteStatus {
    /// Turned on.
    pub enabled: bool,
    /// The port asked for.
    pub port: u16,
    /// Serving on it.
    pub serving: bool,
    /// Why not, when it isn't (retrying every 5 s).
    pub error: Option<String>,
}

static STATUS: std::sync::Mutex<Option<RemoteStatus>> = std::sync::Mutex::new(None);

/// The remote's status now.
pub fn status() -> RemoteStatus {
    STATUS
        .lock()
        .ok()
        .and_then(|s| s.clone())
        .unwrap_or_default()
}

fn set_status(app: &tauri::AppHandle, st: RemoteStatus) {
    if let Ok(mut s) = STATUS.lock() {
        *s = Some(st.clone());
    }
    use tauri::Emitter;
    let _ = app.emit("remote-status", &st);
    match &st.error {
        Some(e) if st.enabled => crate::health::set(crate::health::HealthAlert::new(
            REMOTE_PORT_ALERT,
            crate::health::HealthLevel::Warning,
            format!("Phone remote: {e} — Cued retries every 5 s"),
        )),
        _ => crate::health::clear(REMOTE_PORT_ALERT),
    }
}

/// Start the remote as the app launches: when its port is taken (another
/// app, an older Cued still quitting), keep trying every few seconds until it
/// is free, rather than giving up for the session (QLab 5.6 does the same).
pub fn configure_retrying(app: &tauri::AppHandle, config: RemoteConfig) {
    match configure(app, config.clone()) {
        Ok(()) => {}
        Err(e) if config.enabled && !config.passcode.trim().is_empty() => {
            log::warn!("[remote] not started yet: {e}");
            // The generation our own last try left; anything else means a
            // new configuration (Preferences) took over.
            let mut ours = GENERATION.load(Ordering::SeqCst);
            let app = app.clone();
            let _ = std::thread::Builder::new()
                .name("cued-remote-retry".into())
                .spawn(move || loop {
                    std::thread::sleep(RETRY_EVERY);
                    if GENERATION.load(Ordering::SeqCst) != ours {
                        return;
                    }
                    if configure(&app, config.clone()).is_ok() {
                        log::info!("[remote] port free again: serving");
                        return;
                    }
                    ours = GENERATION.load(Ordering::SeqCst);
                });
        }
        Err(e) => log::warn!("[remote] not started: {e}"),
    }
}

/// Start (or stop) the remote with `config`. Returns an error message when it
/// cannot run (no passcode, port in use).
pub fn configure(app: &tauri::AppHandle, config: RemoteConfig) -> Result<(), String> {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let status = |serving: bool, error: Option<String>| RemoteStatus {
        enabled: config.enabled,
        port: config.port,
        serving,
        error,
    };
    if !config.enabled {
        set_status(app, status(false, None));
        return Ok(());
    }
    if config.passcode.trim().is_empty() {
        let e = "set a passcode to turn the remote on".to_string();
        set_status(app, status(false, None));
        return Err(e);
    }
    let addr = SocketAddr::new(crate::engine::net_interface::bind_ip(), config.port);
    let listener = match TcpListener::bind(addr) {
        Ok(l) => l,
        Err(e) => {
            let msg = if e.kind() == std::io::ErrorKind::AddrInUse {
                format!("port {} is in use by another app", config.port)
            } else {
                format!("cannot use port {}: {e}", config.port)
            };
            set_status(app, status(false, Some(msg.clone())));
            return Err(msg);
        }
    };
    set_status(app, status(true, None));
    listener.set_nonblocking(true).ok();
    log::info!("[remote] serving on {addr}");
    let app = app.clone();
    std::thread::Builder::new()
        .name("cued-remote".into())
        .spawn(move || {
            while GENERATION.load(Ordering::SeqCst) == generation {
                match listener.accept() {
                    Ok((stream, peer)) => {
                        let Some(slot) = CONNS.try_acquire() else {
                            drop(stream); // full: refuse rather than grow
                            continue;
                        };
                        let app = app.clone();
                        let pass = config.passcode.clone();
                        std::thread::spawn(move || {
                            let _slot = slot;
                            if let Err(e) = handle(&app, stream, peer.ip(), &pass) {
                                log::debug!("[remote] {peer}: {e}");
                            }
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(80));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(250)),
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// One parsed request.
#[derive(Debug, PartialEq)]
pub struct Request {
    /// "GET" / "POST".
    pub method: String,
    /// Path without query.
    pub path: String,
    /// Lower-cased header names.
    pub headers: HashMap<String, String>,
    /// Body (JSON for POST).
    pub body: String,
}

/// Parse an HTTP/1.1 request (bounded sizes).
pub fn read_request(r: &mut impl BufRead) -> std::io::Result<Request> {
    let line = crate::net_guard::read_line_bounded(r, 8192)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let target = parts.next().unwrap_or("/");
    let path = target.split('?').next().unwrap_or("/").to_string();
    let mut headers = HashMap::new();
    for _ in 0..64 {
        let h = crate::net_guard::read_line_bounded(r, 8192)?;
        if h.is_empty() || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let len = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0)
        .min(64 * 1024);
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    Ok(Request {
        method,
        path,
        headers,
        body: String::from_utf8_lossy(&body).into(),
    })
}

fn respond(w: &mut impl Write, status: &str, ctype: &str, body: &[u8]) -> std::io::Result<()> {
    write!(
        w,
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\n\
         Content-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
         connect-src 'self'; img-src 'self' data:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'\r\n\
         Connection: close\r\n\r\n",
        body.len()
    )?;
    w.write_all(body)?;
    w.flush()
}

fn handle(
    app: &tauri::AppHandle,
    stream: TcpStream,
    ip: IpAddr,
    passcode: &str,
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut w = stream;
    let req = read_request(&mut reader)?;

    if req.method == "GET" && (req.path == "/" || req.path == "/index.html") {
        return respond(
            &mut w,
            "200 OK",
            "text/html; charset=utf-8",
            PAGE.as_bytes(),
        );
    }
    if !req.path.starts_with("/api/") {
        return respond(&mut w, "404 Not Found", "text/plain", b"not found");
    }
    if LOCKOUT_TABLE.locked(ip) {
        return respond(
            &mut w,
            "429 Too Many Requests",
            "application/json",
            br#"{"error":"too many wrong passcodes, wait 30 s"}"#,
        );
    }
    let given = req
        .headers
        .get("x-cued-passcode")
        .map(String::as_str)
        .unwrap_or("");
    if !crate::engine::osc_server::secret_eq(given.trim(), passcode.trim()) {
        LOCKOUT_TABLE.fail(ip);
        return respond(
            &mut w,
            "401 Unauthorized",
            "application/json",
            br#"{"error":"wrong passcode"}"#,
        );
    }
    LOCKOUT_TABLE.succeed(ip);

    // The workspace this phone controls: the one it picked, or the front one.
    let picked = req
        .headers
        .get("x-cued-workspace")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let Some(slot) = pick_workspace(app, &picked) else {
        // Never fall back to another show: a GO meant for a closed workspace
        // must not fire someone else's cue.
        return respond(
            &mut w,
            "409 Conflict",
            "application/json",
            br#"{"error":"that workspace was closed","workspace_closed":true}"#,
        );
    };
    let result: Result<serde_json::Value, String> = match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/state") => Ok(state_json(app, &slot, !picked.is_empty())),
        ("POST", path) => {
            act(app, &slot, path, &req.body).map(|()| serde_json::json!({ "ok": true }))
        }
        _ => Err("unknown request".into()),
    };
    match result {
        Ok(v) => respond(
            &mut w,
            "200 OK",
            "application/json",
            v.to_string().as_bytes(),
        ),
        Err(e) => respond(
            &mut w,
            "400 Bad Request",
            "application/json",
            serde_json::json!({ "error": e }).to_string().as_bytes(),
        ),
    }
}

fn state_name(s: CueState) -> &'static str {
    match s {
        CueState::Running => "running",
        CueState::Paused => "paused",
        _ => "standby",
    }
}

/// The workspace a request is for: `picked` (its OSC unique ID) when the
/// phone chose one, else the front one. `None`: the chosen one is closed.
fn pick_workspace(app: &tauri::AppHandle, picked: &str) -> Option<Arc<WorkspaceSlot>> {
    let state = app.try_state::<AppState>()?;
    if picked.is_empty() {
        Some(state.front())
    } else {
        state.workspaces.for_uid(picked)
    }
}

/// The window of workspace `slot`, to call commands with.
fn window_of(app: &tauri::AppHandle, slot: &WorkspaceSlot) -> Result<tauri::WebviewWindow, String> {
    app.get_webview_window(&slot.label)
        .ok_or_else(|| "that workspace was closed".to_string())
}

/// Snapshot for the page: the open workspaces, and in `slot` the standby
/// cue, running cues and the active list. `pinned`: the phone chose `slot`.
pub fn state_json(app: &tauri::AppHandle, slot: &WorkspaceSlot, pinned: bool) -> serde_json::Value {
    let Some(state) = app.try_state::<AppState>() else {
        return serde_json::json!({});
    };
    let front = state.front().label.clone();
    let workspaces: Vec<serde_json::Value> = state
        .workspaces
        .all()
        .iter()
        .map(|s| {
            let name = s
                .workspace
                .try_lock()
                .map(|w| w.metadata.name.clone())
                .unwrap_or_default();
            serde_json::json!({ "id": s.uid, "name": name, "front": s.label == front })
        })
        .collect();
    let Ok(ws) = slot.workspace.lock() else {
        return serde_json::json!({});
    };
    let Some(list) = ws.active_cue_list() else {
        return serde_json::json!({});
    };
    let playhead = list.playhead_cue_id;
    let cues: Vec<serde_json::Value> = list
        .cues
        .iter()
        .take(500)
        .map(|c| {
            serde_json::json!({
                "id": c.id(), "number": c.number(), "name": c.name(),
                "state": state_name(c.state()), "type": c.cue_type(),
                "disabled": c.is_disabled(),
            })
        })
        .collect();
    let standby = playhead.and_then(|id| list.cues.iter().find(|c| c.id() == id)).map(|c| {
        serde_json::json!({ "id": c.id(), "number": c.number(), "name": c.name(), "notes": c.notes() })
    });
    let lists: Vec<serde_json::Value> = ws
        .cue_lists
        .iter()
        .map(|l| serde_json::json!({ "id": l.id, "name": l.name, "active": l.id == ws.active_cue_list_id }))
        .collect();
    serde_json::json!({
        "workspace": ws.metadata.name,
        "workspace_id": slot.uid,
        "pinned": pinned,
        "workspaces": workspaces,
        "list": list.name,
        "lists": lists,
        "standby": standby,
        "cues": cues,
        "following_main": crate::sync::is_following(),
    })
}

fn act(app: &tauri::AppHandle, slot: &WorkspaceSlot, path: &str, body: &str) -> Result<(), String> {
    use crate::commands::{cue_cmds, transport_cmds};
    let st = || app.state::<AppState>();
    let win = || window_of(app, slot);
    match path {
        "/api/go" => transport_cmds::go(st(), app.clone(), win()?),
        "/api/stop" => transport_cmds::stop_all(app.clone(), st(), win()?),
        "/api/panic" => transport_cmds::hard_stop_all(app.clone(), st(), win()?),
        "/api/pause" | "/api/resume" => {
            let want = if path == "/api/pause" {
                CueState::Running
            } else {
                CueState::Paused
            };
            let ids: Vec<String> = slot
                .workspace
                .lock()
                .map_err(|e| e.to_string())?
                .active_cue_list()
                .map(|l| {
                    l.cues
                        .iter()
                        .filter(|c| c.state() == want)
                        .map(|c| c.id().to_string())
                        .collect()
                })
                .unwrap_or_default();
            for id in ids {
                if path == "/api/pause" {
                    transport_cmds::pause_cue(id, app.clone(), st(), win()?)?;
                } else {
                    transport_cmds::resume_cue(id, app.clone(), st(), win()?)?;
                }
            }
            Ok(())
        }
        "/api/playhead" => {
            let v: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
            let id = v.get("cue_id").and_then(|x| x.as_str()).map(str::to_string);
            cue_cmds::set_playhead(id, st(), app.clone(), win()?)
        }
        "/api/list" => {
            let v: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
            let id = v
                .get("list_id")
                .and_then(|x| x.as_str())
                .ok_or("list_id missing")?
                .to_string();
            crate::commands::cue_list_cmds::set_active_cue_list(st(), app.clone(), id, win()?)
        }
        _ => Err("unknown action".into()),
    }
}

/// Addresses the page can be opened at (for Preferences).
pub fn urls(port: u16) -> Vec<String> {
    crate::engine::net_interface::list()
        .into_iter()
        .filter(|i| !i.is_loopback)
        .map(|i| format!("http://{}:{port}/", i.ip))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_get_and_post_requests() {
        let raw = "POST /api/playhead?x=1 HTTP/1.1\r\nHost: a\r\nX-Cued-Passcode: pw\r\nContent-Length: 13\r\n\r\n{\"cue_id\":\"\"}";
        let req = read_request(&mut BufReader::new(raw.as_bytes())).unwrap();
        assert_eq!(req.method, "POST");
        assert_eq!(req.path, "/api/playhead");
        assert_eq!(req.headers.get("x-cued-passcode").unwrap(), "pw");
        assert_eq!(req.body, "{\"cue_id\":\"\"}");
        let get = read_request(&mut BufReader::new("GET / HTTP/1.1\r\n\r\n".as_bytes())).unwrap();
        assert_eq!(
            (get.method.as_str(), get.path.as_str(), get.body.as_str()),
            ("GET", "/", "")
        );
    }

    #[test]
    fn locks_out_after_repeated_wrong_passcodes() {
        let ip: IpAddr = "10.9.8.7".parse().unwrap();
        for _ in 0..MAX_FAILS - 1 {
            LOCKOUT_TABLE.fail(ip);
        }
        assert!(!LOCKOUT_TABLE.locked(ip));
        LOCKOUT_TABLE.fail(ip);
        assert!(LOCKOUT_TABLE.locked(ip));
    }

    #[test]
    fn overlong_request_lines_are_refused() {
        let mut big = b"GET /".to_vec();
        big.extend(std::iter::repeat_n(b'a', 100_000));
        assert!(read_request(&mut BufReader::new(&big[..])).is_err());
    }

    #[test]
    fn responses_forbid_framing_and_outside_scripts() {
        let mut out = Vec::new();
        respond(&mut out, "200 OK", "text/html", b"x").unwrap();
        let head = String::from_utf8(out).unwrap();
        assert!(head.contains("frame-ancestors 'none'"));
        assert!(head.contains("X-Frame-Options: DENY"));
        assert!(head.contains("default-src 'none'"));
    }

    #[test]
    fn page_talks_only_to_its_own_api() {
        assert!(PAGE.contains("\"/api/\"") && PAGE.contains("X-Cued-Passcode"));
        // Disabled cues are drawn struck through (GO skips them).
        assert!(PAGE.contains("c.disabled") && PAGE.contains("li.off"));
        assert!(
            PAGE.contains("act(\"list\"") && PAGE.contains("s.lists"),
            "cue-list switching"
        );
        assert!(
            !PAGE.contains("http://") && !PAGE.contains("https://"),
            "no external resources"
        );
    }
}
