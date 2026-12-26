//! Main / Backup redundancy.
//!
//! One machine runs as **Main**, one (or more) as **Backup**. The backup keeps
//! a live copy of the show and runs it in step, so it can take over the moment
//! the main fails:
//!
//! * **Edits** — every change on the main (cues, triggers, patches, settings)
//!   reaches the backup as a fresh workspace snapshot within ~150 ms.
//! * **Where we are** — GO, Stop, Pause/Resume and the Playhead are mirrored
//!   as they happen, so the backup plays the same cues at the same moment.
//! * **Media** — files the backup does not have yet (or has an older copy of)
//!   are copied across on a second connection, so a big video never delays a
//!   GO. They land in a local mirror folder; the backup's cues point there.
//!
//! While following, the backup's own GO is disabled (Stop still works) and its
//! own triggers stay quiet — the main decides. If the main goes silent for
//! [`MAIN_TIMEOUT`], the backup raises a banner and runs on its own; it
//! follows again when the main comes back. "Take control" stops following.
//!
//! **Editors** (live collaboration) connect to the same main with the same
//! passcode. They get the show and its media like a backup, but play on their
//! own and send their edits back; the main merges them cue by cue and every
//! other machine sees the result within a moment — see [`editor`] and
//! [`collab`].
//!
//! Transport: TCP, length-prefixed frames, a shared passcode. Only files that
//! the main's current show references can be requested.

pub mod collab;
pub mod editor;
pub mod protocol;
pub mod reconcile;

use std::collections::{HashMap, HashSet};
use std::io::{BufReader, BufWriter, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use tauri::{Emitter, Listener, Manager};

use crate::state::app_state::AppState;
use protocol::{read_frame, write_frame, Frame, MediaEntry, Msg, TransportEvent, PROTOCOL_VERSION};

/// Default TCP port for Main/Backup sync.
pub const DEFAULT_PORT: u16 = 53110;
/// Silence from the main after which the backup takes over.
pub const MAIN_TIMEOUT: Duration = Duration::from_millis(2500);
const HEARTBEAT: Duration = Duration::from_millis(500);
const SNAPSHOT_DEBOUNCE: Duration = Duration::from_millis(150);

/// This machine's part in a redundant pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Standalone.
    #[default]
    Off,
    /// Serves the show to backups.
    Main,
    /// Follows a main.
    Backup,
    /// Edits the main's show together with others; plays on its own.
    Editor,
}

/// Machine-level sync settings (`<config>/Cued/sync.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncConfig {
    /// This machine's role.
    #[serde(default)]
    pub role: Role,
    /// Port the main listens on / the backup connects to.
    #[serde(default = "default_port")]
    pub port: u16,
    /// The main's address (backup only), e.g. "192.168.1.20".
    #[serde(default)]
    pub main_host: String,
    /// Shared passcode; both machines must match. Required.
    #[serde(default)]
    pub passcode: String,
}

fn default_port() -> u16 {
    DEFAULT_PORT
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            role: Role::Off,
            port: DEFAULT_PORT,
            main_host: String::new(),
            passcode: String::new(),
        }
    }
}

/// What the status pill shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SyncStatus {
    /// Redundancy off.
    Off,
    /// Main: listening; `backups` connected, `editors` by name.
    Serving {
        backups: usize,
        editors: Vec<String>,
    },
    /// Backup: trying to reach the main.
    Connecting { main: String },
    /// Backup: in step with the main; `files_pending` still copying.
    Following { main: String, files_pending: usize },
    /// Backup: the main went silent — this machine is running the show.
    MainLost { main: String },
    /// Backup: the operator took control; not following.
    InControl,
    /// Editor: connected and in step; `others` are the other editors.
    Editing {
        main: String,
        files_pending: usize,
        others: Vec<String>,
    },
    /// Editor: lost the main. Edits made now are sent when it is back.
    EditorOffline { main: String },
    /// Misconfigured (no passcode, port in use…).
    Error { message: String },
}

// ---------------------------------------------------------------------------
// Global state
// ---------------------------------------------------------------------------

struct Shared {
    app: Option<tauri::AppHandle>,
    config: SyncConfig,
    status: SyncStatus,
    /// Main: one sender per connected backup control connection.
    backups: Vec<Sender<Msg>>,
    /// Main: connected editors.
    editors: Vec<EditorConn>,
    /// Main: the cue selected on the main itself (shown to editors).
    main_selection: Option<String>,
    /// Main: paths the current show references (the only files served).
    manifest: HashSet<String>,
    /// Bumped on every (re)configure so old threads exit.
    generation: u64,
}

fn shared() -> &'static Mutex<Shared> {
    static S: OnceLock<Mutex<Shared>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(Shared {
            app: None,
            config: SyncConfig::default(),
            status: SyncStatus::Off,
            backups: Vec::new(),
            editors: Vec::new(),
            main_selection: None,
            manifest: HashSet::new(),
            generation: 0,
        })
    })
}

static FOLLOWING: AtomicBool = AtomicBool::new(false);
static SNAPSHOT_DIRTY: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// Main: one connected editor.
#[derive(Clone)]
struct EditorConn {
    id: u64,
    name: String,
    tx: Sender<Msg>,
    /// The show version it has (`None`: needs a whole snapshot).
    seq: Option<u64>,
    /// The cue it has selected.
    selection: Option<String>,
}

/// Main: editors' edits merged so far (stamped on snapshots).
static COLLAB_REV: AtomicU64 = AtomicU64::new(0);
static NEXT_EDITOR_ID: AtomicU64 = AtomicU64::new(1);

/// Main: cues whose merged edit waits for them to stop playing.
fn main_held() -> &'static Mutex<reconcile::Held> {
    static H: OnceLock<Mutex<reconcile::Held>> = OnceLock::new();
    H.get_or_init(|| Mutex::new(reconcile::Held::new()))
}

/// This computer's name as shown to the others.
pub fn machine_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::fs::read_to_string("/etc/hostname")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "Cued".into())
}

thread_local! {
    /// Set while the backup applies a mirrored transport event, so the local
    /// "GO is disabled while following" guard lets it through.
    static APPLYING_REMOTE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `false` while this backup follows a main and the call is the local
/// operator's own GO — the main decides. Mirrored events always pass.
pub fn local_go_allowed() -> bool {
    !FOLLOWING.load(Ordering::SeqCst) || APPLYING_REMOTE.with(|c| c.get())
}

/// `true` while this machine follows a main (its own triggers stay quiet).
pub fn is_following() -> bool {
    FOLLOWING.load(Ordering::SeqCst)
}

/// Current status.
pub fn status() -> SyncStatus {
    shared()
        .lock()
        .map(|s| s.status.clone())
        .unwrap_or(SyncStatus::Off)
}

fn set_status(st: SyncStatus) {
    let app = {
        let Ok(mut s) = shared().lock() else { return };
        if s.status == st {
            return;
        }
        s.status = st.clone();
        s.app.clone()
    };
    FOLLOWING.store(matches!(st, SyncStatus::Following { .. }), Ordering::SeqCst);
    match &st {
        SyncStatus::MainLost { main } => crate::health::set(crate::health::HealthAlert::new(
            "sync",
            crate::health::HealthLevel::Error,
            format!("Lost the main ({main}) — this backup is now running the show on its own."),
        )),
        SyncStatus::EditorOffline { main } => crate::health::set(crate::health::HealthAlert::new(
            "sync",
            crate::health::HealthLevel::Warning,
            format!("Lost contact with the main ({main}). Your edits stay here and are sent when it is back."),
        )),
        SyncStatus::Error { message } => crate::health::set(crate::health::HealthAlert::new(
            "sync",
            crate::health::HealthLevel::Warning,
            format!("Backup sync: {message}"),
        )),
        _ => crate::health::clear("sync"),
    }
    if let Some(app) = app {
        let _ = app.emit("sync-status", &st);
    }
}

/// Main: send a transport event to every backup. No-op unless this machine is
/// the main. Cheap and non-blocking — called from GO paths.
pub fn publish(event: TransportEvent) {
    let Ok(mut s) = shared().lock() else { return };
    if s.config.role != Role::Main {
        return;
    }
    let msg = Msg::Transport { event };
    s.backups.retain(|tx| tx.send(msg.clone()).is_ok());
}

/// Main: send a transport event that happened in workspace `slot`. Backups
/// mirror the primary workspace only (see `Workspaces::primary`), so events
/// from any other open workspace stay on this machine — except Panic, which
/// stops everything everywhere.
pub fn publish_for(
    workspaces: &crate::state::Workspaces,
    slot: &crate::state::WorkspaceSlot,
    event: TransportEvent,
) {
    if matches!(event, TransportEvent::HardStopAll) || workspaces.primary().label == slot.label {
        publish(event);
    }
}

// ---------------------------------------------------------------------------
// Start / reconfigure
// ---------------------------------------------------------------------------

/// Apply `config`: stops whatever was running and starts the new role.
pub fn configure(app: &tauri::AppHandle, config: SyncConfig) {
    let generation = {
        let Ok(mut s) = shared().lock() else { return };
        s.app = Some(app.clone());
        s.config = config.clone();
        s.backups.clear();
        s.editors.clear();
        s.generation += 1;
        s.generation
    };
    GENERATION.store(generation, Ordering::SeqCst);
    FOLLOWING.store(false, Ordering::SeqCst);

    if config.role != Role::Off && config.passcode.trim().is_empty() {
        set_status(SyncStatus::Error {
            message: "set a passcode on both machines".into(),
        });
        return;
    }
    match config.role {
        Role::Off => set_status(SyncStatus::Off),
        Role::Main => {
            set_status(SyncStatus::Serving {
                backups: 0,
                editors: Vec::new(),
            });
            let app = app.clone();
            std::thread::Builder::new()
                .name("cued-sync-main".into())
                .spawn(move || run_main(app, config, generation))
                .ok();
        }
        Role::Backup => {
            if config.main_host.trim().is_empty() {
                set_status(SyncStatus::Error {
                    message: "enter the main's address".into(),
                });
                return;
            }
            set_status(SyncStatus::Connecting {
                main: config.main_host.clone(),
            });
            let app = app.clone();
            std::thread::Builder::new()
                .name("cued-sync-backup".into())
                .spawn(move || run_backup(app, config, generation))
                .ok();
        }
        Role::Editor => {
            if config.main_host.trim().is_empty() {
                set_status(SyncStatus::Error {
                    message: "enter the main's address".into(),
                });
                return;
            }
            set_status(SyncStatus::Connecting {
                main: config.main_host.clone(),
            });
            let app = app.clone();
            std::thread::Builder::new()
                .name("cued-sync-editor".into())
                .spawn(move || editor::run_editor(app, config, generation))
                .ok();
        }
    }
}

/// Backup: stop following and run the show locally until reconfigured.
pub fn take_control() {
    let Ok(mut s) = shared().lock() else { return };
    if s.config.role != Role::Backup {
        return;
    }
    s.generation += 1;
    GENERATION.store(s.generation, Ordering::SeqCst);
    drop(s);
    set_status(SyncStatus::InControl);
}

pub(crate) fn alive(generation: u64) -> bool {
    GENERATION.load(Ordering::SeqCst) == generation
}

/// Set the status only if this thread's configuration is still current — a
/// thread that was blocked on the network must not overwrite "In control" or a
/// new role's status when it wakes up.
pub(crate) fn set_status_for(generation: u64, st: SyncStatus) {
    let Ok(s) = shared().lock() else { return };
    if s.generation != generation {
        return;
    }
    drop(s);
    set_status(st);
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

/// Build the current snapshot: the workspace (absolute media paths) and the
/// media it references with size + mtime.
/// Main: the show versions sent to editors. After a whole snapshot an editor
/// gets only what changed ([`Msg::Delta`]); one that fell behind or just
/// joined gets the whole show again.
#[derive(Default)]
struct EditorVersions {
    seq: u64,
    doc: Option<serde_json::Value>,
    media: Vec<MediaEntry>,
}

impl EditorVersions {
    fn publish(
        &mut self,
        editors: &mut Vec<EditorConn>,
        workspace: String,
        media: Vec<MediaEntry>,
        rev: u64,
    ) {
        let Ok(doc) = serde_json::from_str::<serde_json::Value>(&workspace) else {
            return;
        };
        let delta = self
            .doc
            .as_ref()
            .map(|old| collab::diff(old, &doc, &HashSet::new()));
        let media_changed = media != self.media;
        let changed = delta.as_ref().is_none_or(|d| !d.is_empty()) || media_changed;
        let prev = self.seq;
        if changed {
            self.seq += 1;
        }
        let seq = self.seq;
        let delta_msg = delta.filter(|_| changed).map(|patch| Msg::Delta {
            seq,
            prev,
            patch,
            media: media_changed.then(|| media.clone()),
            rev,
        });
        editors.retain_mut(|e| {
            let msg = match (&delta_msg, e.seq) {
                (_, Some(have)) if have == seq => return true,
                (Some(d), Some(have)) if have == prev => d.clone(),
                _ => Msg::Snapshot {
                    workspace: workspace.clone(),
                    media: media.clone(),
                    rev,
                    seq,
                },
            };
            e.seq = Some(seq);
            e.tx.send(msg).is_ok()
        });
        self.doc = Some(doc);
        self.media = media;
    }
}

fn build_snapshot(state: &AppState) -> Result<(String, Vec<MediaEntry>, u64)> {
    let slot = state.primary();
    let (json, rev) = {
        let ws = slot
            .workspace
            .lock()
            .map_err(|_| anyhow::anyhow!("workspace lock poisoned"))?;
        (ws.to_recovery_json()?, COLLAB_REV.load(Ordering::SeqCst))
    };
    let doc: serde_json::Value = serde_json::from_str(&json)?;
    let mut paths = Vec::new();
    collect_file_paths(&doc, &mut paths);
    paths.sort();
    paths.dedup();
    let manifest = paths
        .into_iter()
        .filter_map(|p| {
            let md = std::fs::metadata(&p).ok()?;
            md.is_file().then(|| MediaEntry {
                size: md.len(),
                mtime: mtime_secs(&md),
                path: p,
            })
        })
        .collect();
    Ok((json, manifest, rev))
}

pub(crate) fn mtime_secs(md: &std::fs::Metadata) -> u64 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Every non-empty `"file_path"` string in a JSON tree.
pub fn collect_file_paths(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::Object(map) => {
            for (k, val) in map {
                if k == "file_path" {
                    if let Some(s) = val.as_str().filter(|s| !s.is_empty()) {
                        out.push(s.to_string());
                    }
                } else {
                    collect_file_paths(val, out);
                }
            }
        }
        serde_json::Value::Array(a) => a.iter().for_each(|x| collect_file_paths(x, out)),
        _ => {}
    }
}

fn run_main(app: tauri::AppHandle, config: SyncConfig, generation: u64) {
    let addr = SocketAddr::new(crate::engine::net_interface::bind_ip(), config.port);
    let listener = match TcpListener::bind(addr) {
        Ok(l) => l,
        Err(e) => {
            set_status_for(
                generation,
                SyncStatus::Error {
                    message: format!("cannot listen on port {}: {e}", config.port),
                },
            );
            return;
        }
    };
    let _ = listener.set_nonblocking(true);
    log::info!("[sync] main listening on {addr}");

    // Any edit → snapshot soon after.
    let listener_id = app.listen_any("workspace-modified", |_| {
        SNAPSHOT_DIRTY.store(true, Ordering::SeqCst);
    });
    SNAPSHOT_DIRTY.store(true, Ordering::SeqCst);

    // Snapshot + heartbeat pump.
    {
        let app = app.clone();
        std::thread::spawn(move || {
            let mut last_beat = Instant::now();
            let mut editor_versions = EditorVersions::default();
            while alive(generation) {
                std::thread::sleep(SNAPSHOT_DEBOUNCE);
                if SNAPSHOT_DIRTY.load(Ordering::SeqCst) {
                    // Never panic this thread: no state yet = try next tick.
                    let Some(state) = app.try_state::<AppState>() else {
                        continue;
                    };
                    SNAPSHOT_DIRTY.store(false, Ordering::SeqCst);
                    match build_snapshot(&state) {
                        Ok((workspace, media, rev)) => {
                            if let Ok(mut s) = shared().lock() {
                                s.manifest = media.iter().map(|m| m.path.clone()).collect();
                                let full = Msg::Snapshot {
                                    workspace: workspace.clone(),
                                    media: media.clone(),
                                    rev,
                                    seq: 0,
                                };
                                s.backups.retain(|tx| tx.send(full.clone()).is_ok());
                                editor_versions.publish(&mut s.editors, workspace, media, rev);
                            }
                        }
                        Err(e) => log::warn!("[sync] snapshot failed: {e:#}"),
                    }
                }
                // Merged edits to cues that were playing: in once they stop.
                if let Some(state) = app.try_state::<AppState>() {
                    let held = main_held().lock().map(|mut h| std::mem::take(&mut *h));
                    if let Ok(held) = held {
                        let still = reconcile::apply_held(&state, &app, held);
                        if let Ok(mut h) = main_held().lock() {
                            h.extend(still);
                        }
                    }
                }
                if last_beat.elapsed() >= HEARTBEAT {
                    last_beat = Instant::now();
                    if let Ok(mut s) = shared().lock() {
                        s.backups.retain(|tx| tx.send(Msg::Heartbeat).is_ok());
                        s.editors.retain(|e| e.tx.send(Msg::Heartbeat).is_ok());
                        let n = s.backups.len();
                        let editors = s.editors.iter().map(|e| e.name.clone()).collect();
                        drop(s);
                        set_status_for(
                            generation,
                            SyncStatus::Serving {
                                backups: n,
                                editors,
                            },
                        );
                    }
                }
            }
        });
    }

    while alive(generation) {
        match listener.accept() {
            Ok((stream, peer)) => {
                if SYNC_LOCKOUT.locked(peer.ip()) {
                    // Say why, so the other machine can show it instead of
                    // "connecting…" forever — on its own short-lived thread
                    // (within the connection cap) so the accept loop never waits.
                    if let Some(slot) = SYNC_CONNS.try_acquire() {
                        std::thread::spawn(move || {
                            let _slot = slot;
                            refuse_locked_out(stream);
                        });
                    }
                    continue;
                }
                let Some(slot) = SYNC_CONNS.try_acquire() else {
                    log::warn!("[sync] refusing {peer}: too many connections");
                    drop(stream);
                    continue;
                };
                let app = app.clone();
                let passcode = config.passcode.clone();
                std::thread::spawn(move || {
                    let _slot = slot;
                    if let Err(e) = serve_connection(app, stream, &passcode, generation) {
                        log::info!("[sync] {peer}: {e:#}");
                    }
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => {
                log::warn!("[sync] accept: {e}");
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
    app.unlisten(listener_id);
}

/// Tell a locked-out machine why it is refused. Its Hello is read and
/// discarded first: closing a socket with unread data sends a reset, which
/// can destroy the reply before the other side reads it.
fn refuse_locked_out(stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let _ = protocol::read_frame_max(&mut reader, protocol::MAX_HELLO_FRAME);
    let mut w = BufWriter::new(stream);
    let _ = write_frame(
        &mut w,
        &Frame::Msg(Msg::Denied {
            reason: "too many wrong passcodes — check the passcode; this machine can try \
                     again in a minute"
                .into(),
        }),
    );
}

/// Wrong-passcode lockout for sync connections: five tries, then 60 s.
static SYNC_LOCKOUT: crate::net_guard::Lockout =
    crate::net_guard::Lockout::new(5, Duration::from_secs(60), 4096);
/// Backups, editors and their file channels together; more are refused.
static SYNC_CONNS: crate::net_guard::ConnLimit = crate::net_guard::ConnLimit::new(64);

/// The main's side of the handshake ([`protocol::auth`]): returns the
/// channel and the peer's name once the peer has proved the passcode.
pub(crate) fn server_handshake(
    reader: &mut impl std::io::Read,
    writer: &mut impl std::io::Write,
    passcode: &str,
    ip: Option<std::net::IpAddr>,
) -> Result<(String, String)> {
    let Frame::Msg(Msg::Hello {
        channel,
        version,
        name: peer_name,
        nonce: peer_nonce,
    }) = protocol::read_frame_max(reader, protocol::MAX_HELLO_FRAME)?
    else {
        bail!("expected Hello");
    };
    if version != PROTOCOL_VERSION {
        write_frame(writer, &Frame::Msg(Msg::Denied {
            reason: format!("version mismatch (main {PROTOCOL_VERSION}, backup {version}) — update both to the same Cued"),
        }))?;
        bail!("protocol version {version}");
    }
    if !protocol::auth::valid_nonce(&peer_nonce) {
        bail!("bad handshake");
    }
    let main_nonce = protocol::auth::nonce();
    write_frame(
        writer,
        &Frame::Msg(Msg::Challenge {
            nonce: main_nonce.clone(),
        }),
    )?;
    let Frame::Msg(Msg::Proof { mac }) =
        protocol::read_frame_max(reader, protocol::MAX_HELLO_FRAME)?
    else {
        bail!("expected Proof");
    };
    let expected = protocol::auth::peer_mac(passcode, &channel, &peer_nonce, &main_nonce);
    if !protocol::auth::same(&mac, &expected) {
        if let Some(ip) = ip {
            SYNC_LOCKOUT.fail(ip);
        }
        write_frame(
            writer,
            &Frame::Msg(Msg::Denied {
                reason: "wrong passcode".into(),
            }),
        )?;
        bail!("wrong passcode");
    }
    if let Some(ip) = ip {
        SYNC_LOCKOUT.succeed(ip);
    }
    write_frame(
        writer,
        &Frame::Msg(Msg::Welcome {
            main_name: machine_name(),
            mac: protocol::auth::main_mac(passcode, &channel, &peer_nonce, &main_nonce),
        }),
    )?;
    Ok((channel, peer_name))
}

fn serve_connection(
    app: tauri::AppHandle,
    stream: TcpStream,
    passcode: &str,
    generation: u64,
) -> Result<()> {
    stream.set_nodelay(true).ok();
    stream.set_nonblocking(false).ok();
    stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = BufWriter::new(stream.try_clone()?);
    let ip = stream.peer_addr().map(|a| a.ip()).ok();
    let (channel, peer_name) = server_handshake(&mut reader, &mut writer, passcode, ip)?;

    match channel.as_str() {
        "control" => {
            let (tx, rx) = channel_pair();
            if let Ok(mut s) = shared().lock() {
                s.backups.push(tx);
            }
            SNAPSHOT_DIRTY.store(true, Ordering::SeqCst); // send it a full snapshot
            let _ = app; // state is read by the pump thread
            stream.set_read_timeout(None).ok();
            for msg in rx {
                if !alive(generation) {
                    break;
                }
                write_frame(&mut writer, &Frame::Msg(msg))?;
            }
            Ok(())
        }
        "edit" => {
            stream.set_read_timeout(None).ok();
            editor::serve_editor(app, reader, writer, peer_name, generation)
        }
        "files" => {
            stream.set_read_timeout(None).ok();
            loop {
                let Frame::Msg(Msg::FileRequest { path }) = read_frame(&mut reader)? else {
                    bail!("expected FileRequest");
                };
                let allowed = shared()
                    .lock()
                    .map(|s| s.manifest.contains(&path))
                    .unwrap_or(false);
                if !allowed {
                    write_frame(&mut writer, &Frame::Msg(Msg::FileMissing { path }))?;
                    continue;
                }
                send_file(&mut writer, &path)?;
                if !alive(generation) {
                    return Ok(());
                }
            }
        }
        other => bail!("unknown channel {other}"),
    }
}

fn channel_pair() -> (Sender<Msg>, Receiver<Msg>) {
    channel()
}

pub(crate) fn send_file(w: &mut impl Write, path: &str) -> Result<()> {
    let Ok(mut f) = std::fs::File::open(path) else {
        return write_frame(w, &Frame::Msg(Msg::FileMissing { path: path.into() }));
    };
    let md = f.metadata()?;
    write_frame(
        w,
        &Frame::Msg(Msg::FileBegin {
            path: path.into(),
            size: md.len(),
            mtime: mtime_secs(&md),
        }),
    )?;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        write_frame(w, &Frame::Data(buf[..n].to_vec()))?;
    }
    write_frame(w, &Frame::Msg(Msg::FileEnd { path: path.into() }))
}

// ---------------------------------------------------------------------------
// Backup
// ---------------------------------------------------------------------------

/// Folder where a backup keeps copies of the main's media.
pub fn mirror_root() -> PathBuf {
    crate::machine_config::config_base_dir()
        .join("Cued")
        .join("Backup media")
}

/// Local mirror path for one of the main's absolute paths. Drive letters and
/// roots become plain folders; `..` and other odd components are dropped, so a
/// path can never escape the mirror folder.
pub fn mirror_path(root: &Path, main_path: &str) -> PathBuf {
    let mut out = root.to_path_buf();
    // Treat both separators as separators: the main may run another OS.
    for part in main_path.split(['/', '\\']) {
        let part = part.trim_end_matches(':');
        if part.is_empty() || part == "." || part == ".." {
            continue;
        }
        let clean: String = part
            .chars()
            .map(|c| {
                if matches!(c, '<' | '>' | '"' | '|' | '?' | '*' | ':') {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        if Path::new(&clean)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
        {
            out.push(clean);
        }
    }
    out
}

/// Rewrite every `"file_path"` in a snapshot to the local mirror.
pub fn rewrite_paths(v: &mut serde_json::Value, root: &Path) {
    match v {
        serde_json::Value::Object(map) => {
            for (k, val) in map.iter_mut() {
                if k == "file_path" {
                    if let Some(s) = val.as_str().filter(|s| !s.is_empty()) {
                        *val = serde_json::Value::String(
                            mirror_path(root, s).to_string_lossy().into(),
                        );
                    }
                } else {
                    rewrite_paths(val, root);
                }
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(|x| rewrite_paths(x, root)),
        _ => {}
    }
}

/// Which manifest entries the backup still needs (absent or different).
pub fn files_needed(
    root: &Path,
    index: &HashMap<String, (u64, u64)>,
    media: &[MediaEntry],
) -> Vec<String> {
    media
        .iter()
        .filter(|m| {
            let local = mirror_path(root, &m.path);
            let present = std::fs::metadata(&local)
                .map(|md| md.len() == m.size)
                .unwrap_or(false);
            !(present && index.get(&m.path) == Some(&(m.size, m.mtime)))
        })
        .map(|m| m.path.clone())
        .collect()
}

fn index_path(root: &Path) -> PathBuf {
    root.join(".cued-index.json")
}

pub(crate) fn load_index(root: &Path) -> HashMap<String, (u64, u64)> {
    std::fs::read_to_string(index_path(root))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub(crate) fn save_index(root: &Path, index: &HashMap<String, (u64, u64)>) {
    if let Ok(s) = serde_json::to_string(index) {
        let _ = std::fs::write(index_path(root), s);
    }
}

pub(crate) fn connect(
    config: &SyncConfig,
    channel: &str,
) -> Result<(BufReader<TcpStream>, BufWriter<TcpStream>, String)> {
    let addr = format!("{}:{}", config.main_host.trim(), config.port);
    let sock = std::net::ToSocketAddrs::to_socket_addrs(&addr)?
        .next()
        .with_context(|| format!("cannot resolve {addr}"))?;
    let stream = TcpStream::connect_timeout(&sock, Duration::from_secs(2))?;
    stream.set_nodelay(true).ok();
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = BufWriter::new(stream);
    reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_secs(5)))
        .ok();
    let main_name = client_handshake(&mut reader, &mut writer, &config.passcode, channel)?;
    Ok((reader, writer, main_name))
}

/// The connecting side of the handshake ([`protocol::auth`]): returns the
/// main's name once both sides have proved the passcode.
pub(crate) fn client_handshake(
    reader: &mut impl std::io::Read,
    writer: &mut impl std::io::Write,
    passcode: &str,
    channel: &str,
) -> Result<String> {
    let nonce = protocol::auth::nonce();
    write_frame(
        writer,
        &Frame::Msg(Msg::Hello {
            channel: channel.into(),
            version: PROTOCOL_VERSION,
            name: machine_name(),
            nonce: nonce.clone(),
        }),
    )?;
    let main_nonce = match protocol::read_frame_max(reader, protocol::MAX_HELLO_FRAME)? {
        Frame::Msg(Msg::Challenge { nonce }) if protocol::auth::valid_nonce(&nonce) => nonce,
        Frame::Msg(Msg::Denied { reason }) => bail!("the main refused: {reason}"),
        _ => bail!("unexpected reply — is the main running the same Cued version?"),
    };
    write_frame(
        writer,
        &Frame::Msg(Msg::Proof {
            mac: protocol::auth::peer_mac(passcode, channel, &nonce, &main_nonce),
        }),
    )?;
    match protocol::read_frame_max(reader, protocol::MAX_HELLO_FRAME)? {
        Frame::Msg(Msg::Welcome { main_name, mac }) => {
            let expected = protocol::auth::main_mac(passcode, channel, &nonce, &main_nonce);
            if !protocol::auth::same(&mac, &expected) {
                bail!("the main could not prove it knows the passcode — refusing to follow it");
            }
            Ok(main_name)
        }
        Frame::Msg(Msg::Denied { reason }) => bail!("the main refused: {reason}"),
        _ => bail!("unexpected reply"),
    }
}

fn run_backup(app: tauri::AppHandle, config: SyncConfig, generation: u64) {
    let root = mirror_root();
    let _ = std::fs::create_dir_all(&root);
    let main = config.main_host.trim().to_string();
    let (req_tx, req_rx) = channel::<Vec<String>>();
    let pending = Arc::new(AtomicU64::new(0));
    let reapply = Arc::new(AtomicBool::new(false));

    // File copier: its own connection, so a big file never delays a GO.
    {
        let config = config.clone();
        let root = root.clone();
        let pending = Arc::clone(&pending);
        let reapply = Arc::clone(&reapply);
        std::thread::spawn(move || file_worker(config, root, req_rx, pending, reapply, generation));
    }

    let mut had_contact = false;
    let mut last_snapshot: Option<String> = None;
    // A refusal (wrong passcode, version mismatch…) stays on screen through
    // the retries that follow, until a connection succeeds.
    let mut refused: Option<String> = None;
    while alive(generation) {
        let (mut reader, _writer, main_name) = match connect(&config, "control") {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("{e:#}");
                if msg.contains("refused:") || msg.contains("could not prove") {
                    refused = Some(msg.clone());
                    set_status_for(generation, SyncStatus::Error { message: msg });
                } else if let Some(r) = &refused {
                    set_status_for(generation, SyncStatus::Error { message: r.clone() });
                } else if had_contact {
                    set_status_for(generation, SyncStatus::MainLost { main: main.clone() });
                } else {
                    set_status_for(generation, SyncStatus::Connecting { main: main.clone() });
                }
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        };
        had_contact = true;
        refused = None;
        let label = format!("{main_name} ({main})");
        log::info!("[sync] following {label}");
        reader.get_ref().set_read_timeout(Some(MAIN_TIMEOUT)).ok();
        set_status_for(
            generation,
            SyncStatus::Following {
                main: label.clone(),
                files_pending: 0,
            },
        );

        loop {
            if !alive(generation) {
                return;
            }
            // Re-apply the last snapshot once copied files arrive, so cues
            // pick up their media.
            if reapply.swap(false, Ordering::SeqCst) {
                if let Some(ws) = &last_snapshot {
                    apply_snapshot(&app, ws, &root);
                }
            }
            let frame = match read_frame(&mut reader) {
                Ok(_) if !alive(generation) => return,
                Ok(f) => f,
                Err(_) if !alive(generation) => return,
                Err(e) => {
                    log::warn!("[sync] lost the main: {e:#}");
                    set_status_for(
                        generation,
                        SyncStatus::MainLost {
                            main: label.clone(),
                        },
                    );
                    break;
                }
            };
            match frame {
                Frame::Msg(Msg::Snapshot {
                    workspace, media, ..
                }) => {
                    let need = files_needed(&root, &load_index(&root), &media);
                    if !need.is_empty() {
                        pending.fetch_add(need.len() as u64, Ordering::SeqCst);
                        let _ = req_tx.send(need);
                    }
                    apply_snapshot(&app, &workspace, &root);
                    last_snapshot = Some(workspace);
                }
                Frame::Msg(Msg::Transport { event }) => apply_transport(&app, event),
                Frame::Msg(Msg::Heartbeat) => {}
                _ => {}
            }
            set_status_for(
                generation,
                SyncStatus::Following {
                    main: label.clone(),
                    files_pending: pending.load(Ordering::SeqCst) as usize,
                },
            );
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

pub(crate) fn file_worker(
    config: SyncConfig,
    root: PathBuf,
    requests: Receiver<Vec<String>>,
    pending: Arc<AtomicU64>,
    reapply: Arc<AtomicBool>,
    generation: u64,
) {
    let mut queue: std::collections::VecDeque<String> = Default::default();
    let mut conn: Option<(BufReader<TcpStream>, BufWriter<TcpStream>)> = None;
    while alive(generation) {
        while let Ok(batch) = requests.try_recv() {
            for p in batch {
                if !queue.contains(&p) {
                    queue.push_back(p);
                } else {
                    pending.fetch_sub(1, Ordering::SeqCst);
                }
            }
        }
        let Some(path) = queue.front().cloned() else {
            match requests.recv_timeout(Duration::from_millis(500)) {
                Ok(batch) => queue.extend(batch),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                Err(_) => {}
            }
            continue;
        };
        if conn.is_none() {
            match connect(&config, "files") {
                Ok((r, w, _)) => {
                    r.get_ref()
                        .set_read_timeout(Some(Duration::from_secs(30)))
                        .ok();
                    conn = Some((r, w));
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
            }
        }
        let (r, w) = conn.as_mut().expect("connected above");
        match fetch_file(r, w, &root, &path) {
            Ok(done) => {
                queue.pop_front();
                pending.fetch_sub(1, Ordering::SeqCst);
                if done {
                    reapply.store(true, Ordering::SeqCst);
                }
            }
            Err(e) => {
                log::warn!("[sync] copying {path}: {e:#}");
                conn = None;
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
}

/// Request one file; write it via a temp file. `Ok(false)` if the main no
/// longer has it.
fn fetch_file(
    r: &mut BufReader<TcpStream>,
    w: &mut BufWriter<TcpStream>,
    root: &Path,
    path: &str,
) -> Result<bool> {
    write_frame(w, &Frame::Msg(Msg::FileRequest { path: path.into() }))?;
    let (size, mtime) = match read_frame(r)? {
        Frame::Msg(Msg::FileBegin { size, mtime, .. }) => (size, mtime),
        Frame::Msg(Msg::FileMissing { .. }) => return Ok(false),
        _ => bail!("unexpected reply"),
    };
    let dest = mirror_path(root, path);
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = dest.with_extension("cued-part");
    let mut out = BufWriter::new(std::fs::File::create(&tmp)?);
    let mut got = 0u64;
    loop {
        match read_frame(r)? {
            Frame::Data(d) => {
                got += d.len() as u64;
                out.write_all(&d)?;
            }
            Frame::Msg(Msg::FileEnd { .. }) => break,
            _ => bail!("unexpected frame during transfer"),
        }
    }
    out.flush()?;
    drop(out);
    if got != size {
        let _ = std::fs::remove_file(&tmp);
        bail!("short transfer ({got} of {size} bytes)");
    }
    std::fs::rename(&tmp, &dest)?;
    let mut index = load_index(root);
    index.insert(path.into(), (size, mtime));
    save_index(root, &index);
    Ok(true)
}

/// Install a snapshot: cues playing on this backup keep running (their new
/// version lands with the next snapshot after they stop), decoded audio is
/// reused, media paths point at the local mirror.
pub(crate) fn apply_snapshot(app: &tauri::AppHandle, workspace_json: &str, root: &Path) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let slot = state.primary();
    let mut doc: serde_json::Value = match serde_json::from_str(workspace_json) {
        Ok(d) => d,
        Err(e) => return log::warn!("[sync] bad snapshot: {e}"),
    };
    rewrite_paths(&mut doc, root);
    let Ok(text) = serde_json::to_string(&doc) else {
        return;
    };
    let loaded = {
        let Ok(registry) = state.registry.lock() else {
            return;
        };
        match crate::show::workspace::Workspace::from_json_str(&text, None, &registry) {
            Ok(w) => w,
            Err(e) => return log::warn!("[sync] snapshot load failed: {e:#}"),
        }
    };
    let mut loaded = loaded;
    // Keep playing cues and hold on to every old cue until the new ones have
    // their audio (the shared decode cache hands it over without re-decoding).
    let keep_alive = {
        let Ok(mut ws) = slot.workspace.lock() else {
            return;
        };
        let before = crate::cue::script_cue::script_fingerprint(&ws.cue_lists);
        let after = crate::cue::script_cue::script_fingerprint(&loaded.cue_lists);
        crate::cue::script_cue::guard_remote_scripts(&before, &after, app, "sync");
        for new_list in loaded.cue_lists.iter_mut() {
            let Some(old_list) = ws.cue_lists.iter_mut().find(|l| l.id == new_list.id) else {
                continue;
            };
            for new_cue in new_list.cues.iter_mut() {
                if let Some(old_cue) = old_list.cues.iter_mut().find(|c| c.id() == new_cue.id()) {
                    if old_cue.state() != crate::cue::types::CueState::Standby {
                        std::mem::swap(new_cue, old_cue);
                    }
                }
            }
        }
        ws.cue_lists
            .iter_mut()
            .map(|l| std::mem::take(&mut l.cues))
            .collect::<Vec<_>>()
    };
    if let Err(e) =
        crate::commands::workspace_cmds::install_workspace(state.inner(), &slot, app, loaded)
    {
        log::warn!("[sync] installing snapshot: {e}");
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(30));
        drop(keep_alive);
    });
}

fn apply_transport(app: &tauri::AppHandle, event: TransportEvent) {
    use crate::commands::{cue_cmds, cue_list_cmds, transport_cmds};
    APPLYING_REMOTE.with(|c| c.set(true));
    let state = || app.state::<AppState>();
    let result: Result<(), String> = (|| match event {
        TransportEvent::GoCue { list_id, cue_id } => {
            ensure_active_list(app, list_id)?;
            transport_cmds::go_cue(
                cue_id.to_string(),
                app.clone(),
                state(),
                crate::state::workspaces::primary_window(app)?,
            )
        }
        TransportEvent::StopAll => transport_cmds::stop_all(
            app.clone(),
            state(),
            crate::state::workspaces::primary_window(app)?,
        ),
        TransportEvent::HardStopAll => transport_cmds::hard_stop_all(
            app.clone(),
            state(),
            crate::state::workspaces::primary_window(app)?,
        ),
        TransportEvent::StopCue { cue_id } => transport_cmds::stop_cue(
            cue_id.to_string(),
            app.clone(),
            state(),
            crate::state::workspaces::primary_window(app)?,
        ),
        TransportEvent::PauseCue { cue_id } => transport_cmds::pause_cue(
            cue_id.to_string(),
            app.clone(),
            state(),
            crate::state::workspaces::primary_window(app)?,
        ),
        TransportEvent::ResumeCue { cue_id } => transport_cmds::resume_cue(
            cue_id.to_string(),
            app.clone(),
            state(),
            crate::state::workspaces::primary_window(app)?,
        ),
        TransportEvent::Playhead { list_id, cue_id } => {
            ensure_active_list(app, list_id)?;
            cue_cmds::set_playhead(
                cue_id.map(|c| c.to_string()),
                state(),
                app.clone(),
                crate::state::workspaces::primary_window(app)?,
            )
        }
        TransportEvent::ActiveList { list_id } => cue_list_cmds::set_active_cue_list(
            state(),
            app.clone(),
            list_id.to_string(),
            crate::state::workspaces::primary_window(app)?,
        ),
    })();
    APPLYING_REMOTE.with(|c| c.set(false));
    if let Err(e) = result {
        log::warn!("[sync] mirrored transport failed: {e}");
    }
}

fn ensure_active_list(app: &tauri::AppHandle, list_id: uuid::Uuid) -> Result<(), String> {
    let state = app.state::<AppState>();
    let slot = state.primary();
    let active = slot
        .workspace
        .lock()
        .map_err(|e| e.to_string())?
        .active_cue_list_id;
    if active != list_id {
        crate::commands::cue_list_cmds::set_active_cue_list(
            state,
            app.clone(),
            list_id.to_string(),
            crate::state::workspaces::primary_window(app)?,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run the main's handshake on one end of a loopback socket and a peer's
    /// on the other.
    fn handshake(
        main_pass: &'static str,
        peer_pass: &'static str,
    ) -> (Result<String>, Result<(String, String)>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let main = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = BufWriter::new(s);
            server_handshake(&mut r, &mut w, main_pass, None)
        });
        let s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut r = BufReader::new(s.try_clone().unwrap());
        let mut w = BufWriter::new(s);
        let peer = client_handshake(&mut r, &mut w, peer_pass, "control");
        (peer, main.join().unwrap())
    }

    #[test]
    fn handshake_succeeds_with_the_same_passcode() {
        let (peer, main) = handshake("stage left", "stage left");
        assert_eq!(peer.unwrap(), machine_name());
        assert_eq!(main.unwrap().0, "control");
    }

    #[test]
    fn handshake_refuses_a_wrong_passcode() {
        let (peer, main) = handshake("stage left", "stage right");
        assert!(peer.unwrap_err().to_string().contains("wrong passcode"));
        assert!(main.is_err());
    }

    #[test]
    fn a_locked_out_machine_is_told_why() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let main = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            refuse_locked_out(s);
        });
        let s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut r = BufReader::new(s.try_clone().unwrap());
        let mut w = BufWriter::new(s);
        let err = client_handshake(&mut r, &mut w, "stage left", "control").unwrap_err();
        assert!(
            err.to_string().contains("too many wrong passcodes"),
            "{err}"
        );
        main.join().unwrap();
    }

    #[test]
    fn a_fake_main_without_the_passcode_is_refused() {
        // A "main" that skips the check and welcomes anyone, without a valid
        // proof of its own.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let fake = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = BufWriter::new(s);
            let _hello = read_frame(&mut r).unwrap();
            write_frame(
                &mut w,
                &Frame::Msg(Msg::Challenge {
                    nonce: protocol::auth::nonce(),
                }),
            )
            .unwrap();
            let _proof = read_frame(&mut r).unwrap();
            write_frame(
                &mut w,
                &Frame::Msg(Msg::Welcome {
                    main_name: "evil".into(),
                    mac: "00".repeat(32),
                }),
            )
            .unwrap();
        });
        let s = TcpStream::connect(addr).unwrap();
        let mut r = BufReader::new(s.try_clone().unwrap());
        let mut w = BufWriter::new(s);
        let err = client_handshake(&mut r, &mut w, "stage left", "control").unwrap_err();
        assert!(err.to_string().contains("could not prove"));
        fake.join().unwrap();
    }

    #[test]
    fn the_passcode_never_crosses_the_wire() {
        // Record everything the peer sends.
        struct Tee<W: std::io::Write>(W, std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
        impl<W: std::io::Write> std::io::Write for Tee<W> {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.1.lock().unwrap().extend_from_slice(b);
                self.0.write(b)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                self.0.flush()
            }
        }
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let main = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = BufWriter::new(s);
            server_handshake(&mut r, &mut w, "hunter2-secret", None)
        });
        let s = TcpStream::connect(addr).unwrap();
        let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut r = BufReader::new(s.try_clone().unwrap());
        let mut w = Tee(s, sent.clone());
        client_handshake(&mut r, &mut w, "hunter2-secret", "control").unwrap();
        main.join().unwrap().unwrap();
        let sent = sent.lock().unwrap();
        assert!(!sent.windows(7).any(|w| w == b"hunter2"));
    }

    #[test]
    fn editors_get_one_snapshot_then_deltas_that_rebuild_the_show() {
        let (tx, rx) = channel();
        let mut editors = vec![EditorConn {
            id: 1,
            name: "Sam".into(),
            tx,
            seq: None,
            selection: None,
        }];
        let mut v = EditorVersions::default();
        let show = |name: &str| {
            serde_json::json!({ "workspace": { "name": "G" }, "cue_lists": [{ "id": "L", "cues": [
                { "id": "1", "name": name }, { "id": "2", "name": "big", "notes": "x".repeat(5000) }
            ] }] })
            .to_string()
        };
        v.publish(&mut editors, show("a"), vec![], 0);
        let Ok(Msg::Snapshot { workspace, seq, .. }) = rx.try_recv() else {
            panic!("first a whole snapshot")
        };
        let mut doc: serde_json::Value = serde_json::from_str(&workspace).unwrap();
        // Nothing changed: nothing sent.
        v.publish(&mut editors, show("a"), vec![], 0);
        assert!(rx.try_recv().is_err());
        v.publish(&mut editors, show("b"), vec![], 1);
        let msg = rx.try_recv().unwrap();
        let wire = serde_json::to_string(&msg).unwrap();
        assert!(
            wire.len() < 1000,
            "a delta, not the whole show ({} bytes)",
            wire.len()
        );
        let Msg::Delta {
            prev, patch, rev, ..
        } = msg
        else {
            panic!("then a delta")
        };
        assert_eq!((prev, rev), (seq, 1));
        collab::apply(&mut doc, &patch);
        assert_eq!(
            doc,
            serde_json::from_str::<serde_json::Value>(&show("b")).unwrap()
        );
        // An editor that fell behind gets the whole show again.
        editors[0].seq = None;
        v.publish(&mut editors, show("c"), vec![], 1);
        assert!(matches!(rx.try_recv(), Ok(Msg::Snapshot { .. })));
    }

    #[test]
    fn mirror_paths_stay_inside_the_mirror_folder() {
        let root = Path::new("/m");
        assert_eq!(
            mirror_path(root, r"C:\Shows\Gala\a.wav"),
            Path::new("/m/C/Shows/Gala/a.wav")
        );
        assert_eq!(
            mirror_path(root, "/Users/x/Show/b.mov"),
            Path::new("/m/Users/x/Show/b.mov")
        );
        assert_eq!(
            mirror_path(root, "/a/../../etc/passwd"),
            Path::new("/m/a/etc/passwd")
        );
        assert_eq!(
            mirror_path(root, r"\\server\share\c.wav"),
            Path::new("/m/server/share/c.wav")
        );
        assert!(mirror_path(root, "/x/y").starts_with(root));
    }

    #[test]
    fn paths_are_collected_and_rewritten_everywhere() {
        let mut doc = serde_json::json!({
            "cue_lists": [{ "cues": [
                { "file_path": "/show/a.wav" },
                { "children": [{ "file_path": "C:\\show\\b.mp4" }, { "file_path": "" }] },
                { "loop_path": "not a file" }
            ]}]
        });
        let mut found = Vec::new();
        collect_file_paths(&doc, &mut found);
        assert_eq!(found, vec!["/show/a.wav", "C:\\show\\b.mp4"]);
        rewrite_paths(&mut doc, Path::new("/m"));
        let cues = &doc["cue_lists"][0]["cues"];
        assert_eq!(
            cues[0]["file_path"],
            mirror_path(Path::new("/m"), "/show/a.wav")
                .to_string_lossy()
                .as_ref()
        );
        assert_eq!(
            cues[1]["children"][0]["file_path"],
            mirror_path(Path::new("/m"), "C:\\show\\b.mp4")
                .to_string_lossy()
                .as_ref()
        );
        assert_eq!(cues[1]["children"][1]["file_path"], "");
        assert_eq!(cues[2]["loop_path"], "not a file");
    }

    #[test]
    fn only_missing_or_changed_files_are_requested() {
        let dir =
            std::env::temp_dir().join(format!("cued-sync-test-{}", uuid::Uuid::new_v4().simple()));
        let have = mirror_path(&dir, "/show/have.wav");
        std::fs::create_dir_all(have.parent().unwrap()).unwrap();
        std::fs::write(&have, b"1234").unwrap();
        let mut index = HashMap::new();
        index.insert("/show/have.wav".to_string(), (4u64, 100u64));
        let media = vec![
            MediaEntry {
                path: "/show/have.wav".into(),
                size: 4,
                mtime: 100,
            },
            MediaEntry {
                path: "/show/changed.wav".into(),
                size: 4,
                mtime: 100,
            },
            MediaEntry {
                path: "/show/new.wav".into(),
                size: 9,
                mtime: 1,
            },
        ];
        assert_eq!(
            files_needed(&dir, &index, &media),
            vec!["/show/changed.wav", "/show/new.wav"]
        );
        // Same size but a newer mtime on the main: fetch again.
        let newer = vec![MediaEntry {
            path: "/show/have.wav".into(),
            size: 4,
            mtime: 200,
        }];
        assert_eq!(files_needed(&dir, &index, &newer), vec!["/show/have.wav"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn go_is_only_blocked_for_the_local_operator_while_following() {
        FOLLOWING.store(false, Ordering::SeqCst);
        assert!(local_go_allowed());
        FOLLOWING.store(true, Ordering::SeqCst);
        assert!(!local_go_allowed());
        APPLYING_REMOTE.with(|c| c.set(true));
        assert!(local_go_allowed(), "mirrored GO passes");
        APPLYING_REMOTE.with(|c| c.set(false));
        FOLLOWING.store(false, Ordering::SeqCst);
    }
}
