//! Live collaboration over the Main/Backup link.
//!
//! **Main side** ([`serve_editor`]): each editor holds one `edit` connection.
//! The main sends it snapshots and heartbeats (like a backup, no GOs) and the
//! list of other editors; it receives files the editor added and its edits,
//! merges each edit into the running show ([`super::reconcile::merge_edit`])
//! and confirms it. The merge marks the show modified, so every machine gets
//! the new snapshot through the usual pump.
//!
//! **Editor side** ([`run_editor`]): keeps the last show it got from the main
//! as `base`. After a local change it sends `diff(base, local)` and moves
//! `base` forward. When a snapshot arrives it first sends anything unsent,
//! then lays its own not-yet-merged edits over the snapshot and brings the
//! running show to that — so the operator's latest change never flickers away.
//! Playback is local: an editor's GO plays on the editor only.

use std::collections::{HashMap, HashSet};
use std::io::{BufReader, BufWriter, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{bail, Result};
use serde_json::Value;
use tauri::{Emitter, Listener, Manager};

use super::collab::{self, EditPatch};
use super::protocol::{read_frame, write_frame, Frame, MediaEntry, Msg, Peer, Uploaded};
use super::reconcile::{self, Held};
use super::{
    alive, connect, file_worker, files_needed, load_index, machine_name, mirror_path, save_index,
    set_status_for, shared, EditorConn, SyncConfig, SyncStatus, COLLAB_REV, MAIN_TIMEOUT,
    NEXT_EDITOR_ID, SNAPSHOT_DIRTY,
};
use crate::state::app_state::AppState;

const EDIT_DEBOUNCE: Duration = Duration::from_millis(150);

// ---------------------------------------------------------------------------
// Main side
// ---------------------------------------------------------------------------

/// Folder for files editors add to the show: beside the show when it has been
/// saved (so it travels with it), else in Cued's settings folder.
fn upload_root(state: &AppState) -> PathBuf {
    let slot = state.primary();
    let show_dir = slot.workspace.lock().ok().and_then(|ws| {
        ws.file_path
            .as_ref()
            .and_then(|p| p.parent().map(Path::to_path_buf))
    });
    match show_dir {
        Some(d) => d.join("Collaborator media"),
        None => crate::machine_config::config_base_dir()
            .join("Cued")
            .join("Collaborator media"),
    }
}

/// Where an editor's file lands: `<root>/<editor>/<file name>`; a different
/// file with the same name gets a short tag from its path.
pub fn upload_dest(root: &Path, editor: &str, their_path: &str, size: u64) -> PathBuf {
    let folder = mirror_path(root, editor);
    let name = their_path
        .rsplit(['/', '\\'])
        .find(|s| !s.is_empty())
        .unwrap_or("file");
    let plain = mirror_path(&folder, name);
    let same = std::fs::metadata(&plain)
        .map(|m| m.len() == size)
        .unwrap_or(true);
    if same || !plain.starts_with(&folder) {
        return plain;
    }
    let mut h: u32 = 2166136261;
    for b in their_path.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    mirror_path(&folder, &format!("{h:08x}-{name}"))
}

/// Everyone editing and the cue each has selected, the main included.
fn everyone() -> Vec<Peer> {
    let Ok(s) = shared().lock() else {
        return Vec::new();
    };
    let mut all = vec![Peer {
        name: machine_name(),
        cue: s.main_selection.clone(),
    }];
    all.extend(s.editors.iter().map(|e| Peer {
        name: e.name.clone(),
        cue: e.selection.clone(),
    }));
    all
}

/// Tell every editor who else is there (and where), tell the main's own
/// interface, and update the main's status.
pub(crate) fn announce_peers(app: &tauri::AppHandle, generation: u64) {
    let peers = everyone();
    let Ok(s) = shared().lock() else { return };
    let editors: Vec<EditorConn> = s.editors.clone();
    let backups = s.backups.len();
    drop(s);
    for (i, e) in editors.iter().enumerate() {
        // Index 0 is the main; editor i is at i + 1.
        let others = peers
            .iter()
            .enumerate()
            .filter(|(k, _)| *k != i + 1)
            .map(|(_, p)| p.clone())
            .collect();
        let _ = e.tx.send(Msg::Peers { peers: others });
    }
    emit_presence(app, peers.into_iter().skip(1).collect());
    set_status_for(
        generation,
        SyncStatus::Serving {
            backups,
            editors: editors.into_iter().map(|e| e.name).collect(),
        },
    );
}

/// Tell this computer's interface who else is editing which cue.
fn emit_presence(app: &tauri::AppHandle, peers: Vec<Peer>) {
    let _ = app.emit("collab-presence", peers);
}

/// Main: serve one editor's `edit` connection until it closes.
pub(crate) fn serve_editor(
    app: tauri::AppHandle,
    mut reader: BufReader<TcpStream>,
    mut writer: BufWriter<TcpStream>,
    name: String,
    generation: u64,
) -> Result<()> {
    let name = if name.trim().is_empty() {
        "Editor".to_string()
    } else {
        name.trim().chars().take(40).collect()
    };
    let id = NEXT_EDITOR_ID.fetch_add(1, Ordering::SeqCst);
    let (tx, rx) = channel::<Msg>();
    if let Ok(mut s) = shared().lock() {
        s.editors.push(EditorConn {
            id,
            name: name.clone(),
            tx: tx.clone(),
            seq: None,
            selection: None,
        });
    }
    log::info!("[collab] {name} joined");
    announce_peers(&app, generation);
    SNAPSHOT_DIRTY.store(true, Ordering::SeqCst);

    let writer_thread = std::thread::spawn(move || {
        for msg in rx {
            if write_frame(&mut writer, &Frame::Msg(msg)).is_err() {
                break;
            }
        }
    });

    let result = editor_reader(&app, &mut reader, &tx, id, &name, generation);
    if let Ok(mut s) = shared().lock() {
        s.editors.retain(|e| e.id != id);
    }
    drop(tx);
    let _ = writer_thread.join();
    log::info!("[collab] {name} left");
    announce_peers(&app, generation);
    result
}

fn editor_reader(
    app: &tauri::AppHandle,
    reader: &mut BufReader<TcpStream>,
    tx: &Sender<Msg>,
    id: u64,
    name: &str,
    generation: u64,
) -> Result<()> {
    // The editor's paths of files it sent → where they are here.
    let mut received: HashMap<String, MediaEntry> = HashMap::new();
    let mut uploaded = 0u64;
    loop {
        let frame = read_frame(reader)?;
        if !alive(generation) {
            return Ok(());
        }
        let Some(state) = app.try_state::<AppState>() else {
            continue;
        };
        match frame {
            Frame::Msg(Msg::FileBegin { path, size, .. }) => {
                uploaded = uploaded.saturating_add(size);
                if uploaded > MAX_UPLOAD_SESSION {
                    bail!("{name} has uploaded more than the limit for one session");
                }
                let dest = upload_dest(&upload_root(&state), name, &path, size);
                receive_file(reader, &dest, size)?;
                let md = std::fs::metadata(&dest)?;
                received.insert(
                    path,
                    MediaEntry {
                        path: dest.to_string_lossy().into(),
                        size: md.len(),
                        mtime: super::mtime_secs(&md),
                    },
                );
            }
            Frame::Msg(Msg::Edit {
                seq,
                mut patch,
                uploads,
            }) => {
                // An editor may only point cues at files the show already
                // uses or files it uploaded: any other path would be served
                // back to every peer from this machine's disk.
                let mut known: HashSet<String> = HashSet::new();
                if let Ok(doc) = reconcile::current_doc(&state) {
                    let mut v = Vec::new();
                    super::collect_file_paths(&doc, &mut v);
                    known.extend(v);
                }
                patch.for_each_path_mut(&mut |p| {
                    if let Some(m) = received.get(p.as_str()) {
                        *p = m.path.clone();
                    } else if !known.contains(p.as_str()) {
                        log::warn!("[collab] {name}: refused file path outside the show: {p}");
                        p.clear();
                    }
                });
                match reconcile::merge_edit(&state, app, &patch) {
                    Ok(held) => {
                        if let Ok(mut h) = super::main_held().lock() {
                            h.extend(held);
                        }
                    }
                    Err(e) => log::warn!("[collab] edit from {name}: {e}"),
                }
                let rev = COLLAB_REV.fetch_add(1, Ordering::SeqCst) + 1;
                SNAPSHOT_DIRTY.store(true, Ordering::SeqCst);
                let uploads = uploads
                    .into_iter()
                    .filter_map(|local| {
                        received.get(&local).map(|m| Uploaded {
                            local,
                            main: m.clone(),
                        })
                    })
                    .collect();
                let _ = tx.send(Msg::EditApplied { seq, rev, uploads });
            }
            Frame::Msg(Msg::NeedSnapshot) => {
                if let Ok(mut s) = shared().lock() {
                    if let Some(e) = s.editors.iter_mut().find(|e| e.id == id) {
                        e.seq = None;
                    }
                }
                SNAPSHOT_DIRTY.store(true, Ordering::SeqCst);
            }
            Frame::Msg(Msg::Select { cue }) => {
                if let Ok(mut s) = shared().lock() {
                    if let Some(e) = s.editors.iter_mut().find(|e| e.id == id) {
                        e.selection = cue;
                    }
                }
                announce_peers(app, generation);
            }
            _ => bail!("unexpected message from editor"),
        }
    }
}

/// Read `size` bytes of `D` frames up to `FileEnd` into `dest` (via a temp file).
/// Largest single file an editor may upload, and the most one connection may
/// upload in total: an editor holding the passcode must not be able to fill
/// the main's disk mid-show.
pub(crate) const MAX_UPLOAD_FILE: u64 = 32 << 30;
pub(crate) const MAX_UPLOAD_SESSION: u64 = 128 << 30;

fn receive_file(reader: &mut BufReader<TcpStream>, dest: &Path, size: u64) -> Result<()> {
    if size > MAX_UPLOAD_FILE {
        bail!("upload of {size} bytes is over the limit");
    }
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = dest.with_extension("cued-part");
    let res = (|| -> Result<()> {
        let mut out = BufWriter::new(std::fs::File::create(&tmp)?);
        let mut got = 0u64;
        loop {
            match read_frame(reader)? {
                Frame::Data(d) => {
                    got += d.len() as u64;
                    if got > size {
                        bail!("file longer than announced");
                    }
                    out.write_all(&d)?;
                }
                Frame::Msg(Msg::FileEnd { .. }) => break,
                _ => bail!("unexpected frame during upload"),
            }
        }
        out.flush()?;
        drop(out);
        if got != size {
            bail!("short upload ({got} of {size} bytes)");
        }
        std::fs::rename(&tmp, dest)?;
        Ok(())
    })();
    if res.is_err() {
        // Never leave a partial file behind.
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

// ---------------------------------------------------------------------------
// Editor side
// ---------------------------------------------------------------------------

/// Editor: the link to the main, for messages from outside the sync thread.
fn editor_link() -> &'static Mutex<Option<Sender<Out>>> {
    static L: std::sync::OnceLock<Mutex<Option<Sender<Out>>>> = std::sync::OnceLock::new();
    L.get_or_init(|| Mutex::new(None))
}

/// The cue selected on this computer (sent again after a reconnect).
fn local_selection() -> &'static Mutex<Option<String>> {
    static S: std::sync::OnceLock<Mutex<Option<String>>> = std::sync::OnceLock::new();
    S.get_or_init(|| Mutex::new(None))
}

/// The operator selected a cue (or nothing): tell the others, so they can see
/// who is working where. Does nothing unless this computer is a main or an
/// editor.
pub fn set_selection(app: &tauri::AppHandle, cue: Option<String>) {
    if let Ok(mut s) = local_selection().lock() {
        if *s == cue {
            return;
        }
        *s = cue.clone();
    }
    let link = editor_link().lock().ok().and_then(|l| l.clone());
    if let Some(out) = link {
        let _ = out.send(Out::Msg(Msg::Select { cue }));
        return;
    }
    let generation = match shared().lock() {
        Ok(mut s) if s.config.role == super::Role::Main => {
            s.main_selection = cue;
            s.generation
        }
        _ => return,
    };
    announce_peers(app, generation);
}

/// Folder where an editor keeps copies of the main's media.
pub fn editor_mirror_root() -> PathBuf {
    crate::machine_config::config_base_dir()
        .join("Cued")
        .join("Collaboration media")
}

/// What goes out on the edit connection.
enum Out {
    Msg(Msg),
    /// Upload this local file (as `FileBegin` / data / `FileEnd`).
    File(String),
}

/// An edit sent but not yet in a snapshot.
struct Pending {
    seq: u64,
    /// Rev of the snapshot that will hold it, once the main confirmed it.
    rev: Option<u64>,
    /// As made here (local paths) — laid over incoming snapshots.
    local: EditPatch,
    /// As sent (the main's paths) — re-sent after a reconnect.
    sent: EditPatch,
    uploads: Vec<String>,
}

#[derive(Default)]
struct EditorState {
    /// The show as last agreed with the main (local paths).
    base: Option<Value>,
    pending: Vec<Pending>,
    held: Held,
    /// Local path → the main's path, for media that came from the main or
    /// that this editor uploaded.
    to_main: HashMap<String, String>,
    next_seq: u64,
    out: Option<Sender<Out>>,
    /// Others editing (for the status).
    others: Vec<String>,
    /// The main's show as last received (the main's own paths), and its
    /// version — deltas build on it.
    main_doc: Option<Value>,
    main_seq: Option<u64>,
    /// Changes made here for a show the main no longer had open (it
    /// restarted, or opened another show): sent when it has that show again.
    /// With the ids of the lists that show had.
    stash: Option<(EditPatch, HashSet<String>)>,
}

fn list_ids(doc: &Value) -> HashSet<String> {
    doc.get("cue_lists")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|l| l.get("id")?.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// `lists` are the lists of the show the stash was made for, and every list
/// it changes (not counting lists it adds) is there.
fn fits(stash: &(EditPatch, HashSet<String>), lists: &HashSet<String>) -> bool {
    let (patch, origin) = stash;
    !origin.is_disjoint(lists)
        && patch
            .lists
            .iter()
            .filter(|l| l.added.is_none())
            .all(|l| lists.contains(&l.id))
}

fn held_ids(held: &Held) -> HashSet<String> {
    held.keys().map(|k| k.to_string()).collect()
}

/// Send whatever changed here since `base`. Called with the state locked.
fn flush(es: &mut EditorState, state: &AppState) {
    let (Some(base), Some(out)) = (&es.base, &es.out) else {
        return;
    };
    let Ok(local) = reconcile::current_doc(state) else {
        return;
    };
    let patch = collab::diff(base, &local, &held_ids(&es.held));
    if patch.is_empty() {
        return;
    }
    let mut sent = patch.clone();
    let mut uploads = Vec::new();
    sent.for_each_path_mut(&mut |p| {
        if let Some(m) = es.to_main.get(p.as_str()) {
            *p = m.clone();
        } else if Path::new(p.as_str()).is_file() && !uploads.contains(p) {
            uploads.push(p.clone());
        }
    });
    es.next_seq += 1;
    let seq = es.next_seq;
    for f in &uploads {
        let _ = out.send(Out::File(f.clone()));
    }
    let _ = out.send(Out::Msg(Msg::Edit {
        seq,
        patch: sent.clone(),
        uploads: uploads.clone(),
    }));
    es.pending.push(Pending {
        seq,
        rev: None,
        local: patch,
        sent,
        uploads,
    });
    es.base = Some(local);
}

fn editor_status(es: &EditorState, main: &str, files_pending: usize) -> SyncStatus {
    SyncStatus::Editing {
        main: main.to_string(),
        files_pending,
        others: es.others.clone(),
    }
}

/// Editor: connect to the main, take in its show, send edits, reconnect.
pub(crate) fn run_editor(app: tauri::AppHandle, config: SyncConfig, generation: u64) {
    let root = editor_mirror_root();
    let _ = std::fs::create_dir_all(&root);
    let main = config.main_host.trim().to_string();
    let es = Arc::new(Mutex::new(EditorState::default()));
    let (req_tx, req_rx) = channel::<Vec<String>>();
    let files_pending = Arc::new(AtomicU64::new(0));
    let arrived = Arc::new(AtomicBool::new(false));
    {
        let config = config.clone();
        let root = root.clone();
        let pending = Arc::clone(&files_pending);
        let arrived = Arc::clone(&arrived);
        std::thread::spawn(move || file_worker(config, root, req_rx, pending, arrived, generation));
    }

    // Local edits → send soon after; held cues → in once they stop; copied
    // media → decode.
    let dirty = Arc::new(AtomicBool::new(false));
    let listener = {
        let dirty = Arc::clone(&dirty);
        app.listen_any("workspace-modified", move |_| {
            dirty.store(true, Ordering::SeqCst)
        })
    };
    {
        let app = app.clone();
        let es = Arc::clone(&es);
        let arrived = Arc::clone(&arrived);
        std::thread::spawn(move || {
            while alive(generation) {
                std::thread::sleep(EDIT_DEBOUNCE);
                let Some(state) = app.try_state::<AppState>() else {
                    continue;
                };
                let Ok(mut e) = es.lock() else { return };
                if dirty.swap(false, Ordering::SeqCst) {
                    flush(&mut e, &state);
                }
                if !e.held.is_empty() {
                    flush(&mut e, &state);
                    let held = std::mem::take(&mut e.held);
                    let before = held.len();
                    e.held = reconcile::apply_held(&state, &app, held);
                    if e.held.len() != before {
                        e.base = reconcile::current_doc(&state).ok();
                    }
                }
                drop(e);
                if arrived.swap(false, Ordering::SeqCst) {
                    decode_arrived_media(&state, &app);
                }
            }
        });
    }

    let mut had_contact = false;
    // A refusal stays on screen through the retries until a connection works.
    let mut refused: Option<String> = None;
    while alive(generation) {
        let (mut reader, writer, main_name) = match connect(&config, "edit") {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("{e:#}");
                let st = if msg.contains("refused:") || msg.contains("could not prove") {
                    refused = Some(msg.clone());
                    SyncStatus::Error { message: msg }
                } else if let Some(r) = &refused {
                    SyncStatus::Error { message: r.clone() }
                } else if had_contact {
                    SyncStatus::EditorOffline { main: main.clone() }
                } else {
                    SyncStatus::Connecting { main: main.clone() }
                };
                set_status_for(generation, st);
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        };
        had_contact = true;
        refused = None;
        let label = format!("{main_name} ({main})");
        log::info!("[collab] editing with {label}");
        reader.get_ref().set_read_timeout(Some(MAIN_TIMEOUT)).ok();

        // Writer: edits and uploads, in order.
        let (out_tx, out_rx) = channel::<Out>();
        let writer_thread = std::thread::spawn(move || {
            let mut w = writer;
            for item in out_rx {
                let ok = match item {
                    Out::Msg(m) => write_frame(&mut w, &Frame::Msg(m)).is_ok(),
                    Out::File(p) => super::send_file(&mut w, &p).is_ok(),
                };
                if !ok {
                    break;
                }
            }
        });
        if let Ok(mut e) = es.lock() {
            // Edits the main may not have got before the link dropped.
            for p in e.pending.iter().filter(|p| p.rev.is_none()) {
                for f in &p.uploads {
                    let _ = out_tx.send(Out::File(f.clone()));
                }
                let _ = out_tx.send(Out::Msg(Msg::Edit {
                    seq: p.seq,
                    patch: p.sent.clone(),
                    uploads: p.uploads.clone(),
                }));
            }
            if let Ok(mut l) = editor_link().lock() {
                *l = Some(out_tx.clone());
            }
            e.out = Some(out_tx);
            set_status_for(generation, editor_status(&e, &label, 0));
        }

        let request_media = |media: &[MediaEntry]| {
            let need = files_needed(&root, &load_index(&root), media);
            if !need.is_empty() {
                files_pending.fetch_add(need.len() as u64, Ordering::SeqCst);
                let _ = req_tx.send(need);
            }
        };
        if let Ok(e) = es.lock() {
            if let Some(out) = &e.out {
                let _ = out.send(Out::Msg(Msg::Select {
                    cue: local_selection().lock().ok().and_then(|s| s.clone()),
                }));
            }
        }
        loop {
            if !alive(generation) {
                break;
            }
            let frame = match read_frame(&mut reader) {
                Ok(f) => f,
                Err(e) => {
                    if alive(generation) {
                        log::warn!("[collab] lost the main: {e:#}");
                        set_status_for(
                            generation,
                            SyncStatus::EditorOffline {
                                main: label.clone(),
                            },
                        );
                    }
                    break;
                }
            };
            let Some(state) = app.try_state::<AppState>() else {
                continue;
            };
            match frame {
                Frame::Msg(Msg::Snapshot {
                    workspace,
                    media,
                    rev,
                    seq,
                }) => {
                    request_media(&media);
                    let Ok(doc) = serde_json::from_str::<Value>(&workspace) else {
                        continue;
                    };
                    if let Ok(mut e) = es.lock() {
                        e.main_doc = Some(doc.clone());
                        e.main_seq = Some(seq);
                        take_snapshot(&mut e, &state, &app, doc, rev, &root);
                    }
                }
                Frame::Msg(Msg::Delta {
                    seq,
                    prev,
                    patch,
                    media,
                    rev,
                }) => {
                    if let Some(media) = &media {
                        request_media(media);
                    }
                    if let Ok(mut e) = es.lock() {
                        let have = e.main_seq;
                        let doc = match (&mut e.main_doc, have) {
                            (Some(doc), Some(have)) if have == prev => {
                                collab::apply(doc, &patch);
                                Some(doc.clone())
                            }
                            _ => None,
                        };
                        match doc {
                            Some(doc) => {
                                e.main_seq = Some(seq);
                                take_snapshot(&mut e, &state, &app, doc, rev, &root);
                            }
                            None => {
                                log::info!(
                                    "[collab] missed a version of the show; asking for all of it"
                                );
                                e.main_seq = None;
                                if let Some(out) = &e.out {
                                    let _ = out.send(Out::Msg(Msg::NeedSnapshot));
                                }
                            }
                        }
                    }
                }
                Frame::Msg(Msg::EditApplied { seq, rev, uploads }) => {
                    if let Ok(mut e) = es.lock() {
                        if let Some(p) = e.pending.iter_mut().find(|p| p.seq == seq) {
                            p.rev = Some(rev);
                        }
                        for u in uploads {
                            adopt_upload(&mut e, &root, &u);
                        }
                    }
                }
                Frame::Msg(Msg::Peers { peers }) => {
                    if let Ok(mut e) = es.lock() {
                        // The main is listed first; "others" are other editors.
                        e.others = peers.iter().skip(1).map(|p| p.name.clone()).collect();
                    }
                    emit_presence(&app, peers);
                }
                _ => {}
            }
            if let Ok(e) = es.lock() {
                set_status_for(
                    generation,
                    editor_status(&e, &label, files_pending.load(Ordering::SeqCst) as usize),
                );
            }
        }
        if let Ok(mut e) = es.lock() {
            e.out = None;
            e.main_seq = None;
        }
        if let Ok(mut l) = editor_link().lock() {
            *l = None;
        }
        emit_presence(&app, Vec::new());
        let _ = writer_thread.join();
        std::thread::sleep(Duration::from_millis(500));
    }
    app.unlisten(listener);
}

/// Take in a snapshot from the main: send what is unsent, lay this editor's
/// unmerged edits over it, and bring the running show to the result.
fn take_snapshot(
    e: &mut EditorState,
    state: &AppState,
    app: &tauri::AppHandle,
    mut doc: Value,
    rev: u64,
    root: &Path,
) {
    let main_form = doc.to_string();
    let snap_lists = list_ids(&doc);
    let same_show = e
        .base
        .as_ref()
        .is_none_or(|b| !list_ids(b).is_disjoint(&snap_lists));
    if !same_show {
        // The main has another show open (it restarted, or opened a file).
        // Keep what was changed here for the old one and open the new one.
        if let (Some(base), Ok(local)) = (&e.base, reconcile::current_doc(state)) {
            let d = collab::diff(base, &local, &held_ids(&e.held));
            if !d.is_empty() {
                log::info!(
                    "[collab] the main opened another show; keeping local changes for later"
                );
                e.stash = Some((d, list_ids(base)));
            }
        }
        e.pending.clear();
        e.held.clear();
        e.base = None;
    } else {
        flush(e, state);
    }
    let mut paths = Vec::new();
    super::collect_file_paths(&doc, &mut paths);
    for p in paths {
        e.to_main
            .insert(mirror_path(root, &p).to_string_lossy().into(), p);
    }
    super::rewrite_paths(&mut doc, root);
    e.pending.retain(|p| p.rev.is_none_or(|r| r > rev));
    for p in &e.pending {
        collab::apply(&mut doc, &p.local);
    }

    if e.base.is_none() {
        // First contact: open the main's show here.
        super::apply_snapshot(app, &main_form, root);
        e.held.clear();
    } else {
        match reconcile::reconcile(state, app, &doc, &HashSet::new()) {
            Ok(held) => e.held = held,
            Err(err) => log::warn!("[collab] taking in the main's show: {err}"),
        }
    }
    e.base = reconcile::current_doc(state).ok();

    // Changes kept from before: in, and on to the main, once it has that show.
    if e.stash.as_ref().is_some_and(|p| fits(p, &snap_lists)) {
        if let (Some((stash, _)), Ok(mut target)) = (e.stash.take(), reconcile::current_doc(state))
        {
            collab::apply(&mut target, &stash);
            match reconcile::reconcile(state, app, &target, &HashSet::new()) {
                Ok(held) => e.held.extend(held),
                Err(err) => log::warn!("[collab] re-applying kept changes: {err}"),
            }
            flush(e, state);
        }
    }
}

/// A file this editor uploaded: remember where it lives on the main and keep
/// a copy in the mirror under that name, so it is not downloaded back.
fn adopt_upload(e: &mut EditorState, root: &Path, u: &Uploaded) {
    let dest = mirror_path(root, &u.main.path);
    e.to_main.insert(u.local.clone(), u.main.path.clone());
    e.to_main
        .insert(dest.to_string_lossy().into(), u.main.path.clone());
    if let Some(dir) = dest.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::remove_file(&dest);
    let copied =
        std::fs::hard_link(&u.local, &dest).is_ok() || std::fs::copy(&u.local, &dest).is_ok();
    if copied {
        let mut index = load_index(root);
        index.insert(u.main.path.clone(), (u.main.size, u.main.mtime));
        save_index(root, &index);
    }
}

/// Media copied from the main has arrived: decode what still needs it.
fn decode_arrived_media(state: &AppState, app: &tauri::AppHandle) {
    let slot = state.primary();
    let loading: HashSet<uuid::Uuid> = state
        .loading_cues
        .lock()
        .map(|l| l.iter().copied().collect())
        .unwrap_or_default();
    let todo: Vec<_> = {
        let Ok(ws) = slot.workspace.lock() else {
            return;
        };
        ws.cue_lists
            .iter()
            .flat_map(|l| l.cues.iter())
            .flat_map(|c| crate::cue::decoded_audio::media_cues_needing_decode(c.as_ref()))
            .filter(|(id, _, p)| !loading.contains(id) && p.is_file())
            .collect()
    };
    for (id, ty, path) in todo {
        crate::commands::preflight_cmds::spawn_media_preload(state, &slot, app, id, ty, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_changes_wait_for_their_show() {
        let old: Value = serde_json::json!({ "cue_lists": [{ "id": "L", "cues": [] }] });
        let mut local = old.clone();
        local["cue_lists"][0]["name"] = serde_json::json!("Act 1");
        let stash = (collab::diff(&old, &local, &HashSet::new()), list_ids(&old));
        let other: HashSet<String> = ["X".to_string()].into();
        assert!(!fits(&stash, &other), "not into a different show");
        assert!(fits(&stash, &list_ids(&old)), "into the same show again");
    }

    #[test]
    fn uploads_land_in_the_editors_folder_without_clobbering() {
        let root = std::env::temp_dir().join(format!("cued-upl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let a = upload_dest(&root, "Sam's laptop", "/Users/sam/Sounds/door.wav", 10);
        assert_eq!(
            a,
            mirror_path(&mirror_path(&root, "Sam's laptop"), "door.wav")
        );
        std::fs::create_dir_all(a.parent().unwrap()).unwrap();
        std::fs::write(&a, b"0123456789").unwrap();
        // Same name, same size: the same file sent again.
        assert_eq!(
            upload_dest(&root, "Sam's laptop", "/Users/sam/Sounds/door.wav", 10),
            a
        );
        // Same name, different file: its own name.
        let b = upload_dest(&root, "Sam's laptop", r"C:\other\door.wav", 99);
        assert_ne!(a, b);
        assert!(b.starts_with(&root));
        // Odd names cannot escape.
        assert!(upload_dest(&root, "../..", "../../etc/passwd", 1).starts_with(&root));
        let _ = std::fs::remove_dir_all(&root);
    }
}
