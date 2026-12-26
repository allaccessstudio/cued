//! Crash-recovery snapshot of the in-memory workspace.
//!
//! While a show has unsaved changes, the autosave thread (`lib.rs`) writes the
//! current workspace to `recovery.cued` in the per-user config dir every few
//! seconds.  A clean exit (window close) deletes it, so its **presence at
//! startup means the previous session ended abnormally** (crash / power loss)
//! and the unsaved work can be offered back to the operator.
//!
//! The snapshot stores absolute media paths (see [`Workspace::to_recovery_json`]).
//!
//! With several workspaces open, each has its own snapshot: the first
//! workspace keeps `recovery.cued`, workspace *n* uses `recovery-n.cued`.
//! Restoring brings every one back (the extra ones in their own windows).

use std::path::PathBuf;

use serde::Serialize;

use crate::machine_config::config_base_dir;

/// Absolute path to the recovery snapshot file (the first workspace's).
fn recovery_path() -> PathBuf {
    path_for(1)
}

/// Snapshot file of workspace number `n` (1 = the first workspace).
fn path_for(n: u32) -> PathBuf {
    let dir = config_base_dir().join("Cued");
    if n <= 1 {
        dir.join("recovery.cued")
    } else {
        dir.join(format!("recovery-{n}.cued"))
    }
}

/// Write workspace `n`'s snapshot (see [`write`]).
pub fn write_n(n: u32, json: &str) -> std::io::Result<()> {
    write_to(&path_for(n), json)
}

/// Delete workspace `n`'s snapshot.
pub fn delete_n(n: u32) {
    let _ = std::fs::remove_file(path_for(n));
}

/// Snapshots of workspaces other than the first, as `(n, path)`, lowest first.
pub fn extra_snapshots() -> Vec<(u32, PathBuf)> {
    let dir = config_base_dir().join("Cued");
    let mut found: Vec<(u32, PathBuf)> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let n: u32 = name
                .strip_prefix("recovery-")?
                .strip_suffix(".cued")?
                .parse()
                .ok()?;
            (n > 1).then(|| (n, e.path()))
        })
        .collect();
    found.sort_by_key(|(n, _)| *n);
    found
}

/// Move workspace `from`'s snapshot to number `to` (a restored workspace
/// opens with a new number; its snapshot follows it).
pub fn renumber(from: u32, to: u32) {
    if from != to {
        let _ = std::fs::rename(path_for(from), path_for(to));
    }
}

/// Delete every snapshot (clean exit).
pub fn delete_all() {
    delete();
    for (_, p) in extra_snapshots() {
        let _ = std::fs::remove_file(p);
    }
}

/// Metadata shown in the "recover unsaved work?" prompt — parsed from the
/// snapshot header without fully deserialising the workspace.
#[derive(Debug, Clone, Serialize)]
pub struct RecoveryInfo {
    /// Workspace name (file stem, or "Untitled" if never saved).
    pub name: String,
    /// Original `.cued` path, if the show had been saved before the crash.
    pub original_path: Option<String>,
    /// ISO-8601 timestamp of the last edit captured in the snapshot.
    pub modified_at: Option<String>,
    /// How many other workspaces also have unsaved work to restore (each
    /// reopens in its own window).
    pub other_workspaces: usize,
}

/// Atomically write the recovery snapshot: write to a sibling `.tmp` then
/// rename, so a crash mid-write never leaves a half-written (corrupt) file.
pub fn write(json: &str) -> std::io::Result<()> {
    write_to(&recovery_path(), json)
}

fn write_to(path: &std::path::Path, json: &str) -> std::io::Result<()> {
    let path = path.to_path_buf();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(json.as_bytes())?;
        // On disk before the rename, or a power cut can leave it empty.
        f.sync_all()?;
    }
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

/// Whether a recovery snapshot currently exists on disk (any workspace's).
pub fn exists() -> bool {
    recovery_path().exists() || !extra_snapshots().is_empty()
}

/// Whether the first workspace has a snapshot.
pub fn has_main() -> bool {
    recovery_path().exists()
}

/// Read the raw recovery snapshot JSON.
pub fn read() -> std::io::Result<String> {
    std::fs::read_to_string(recovery_path())
}

/// Delete the recovery snapshot (no error if it does not exist).
pub fn delete() {
    let _ = std::fs::remove_file(recovery_path());
}

/// Parse the snapshot header for the recovery prompt.  Returns `None` when no
/// snapshot exists or it cannot be parsed.
pub fn info() -> Option<RecoveryInfo> {
    // The first workspace's snapshot, else the first extra one (the first
    // workspace may have had nothing unsaved).
    let content = read().ok().or_else(|| {
        extra_snapshots()
            .first()
            .and_then(|(_, p)| std::fs::read_to_string(p).ok())
    })?;
    let doc: serde_json::Value = serde_json::from_str(&content).ok()?;
    let original_path = doc
        .get("recovery_original_path")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let workspace = doc.get("workspace");
    let name = workspace
        .and_then(|w| w.get("name"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Untitled")
        .to_string();
    let modified_at = workspace
        .and_then(|w| w.get("modified_at"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let extras = extra_snapshots().len();
    Some(RecoveryInfo {
        name,
        original_path,
        modified_at,
        // `info` describes the first workspace's snapshot when there is one;
        // otherwise the first extra one, which is then not "other".
        other_workspaces: if recovery_path().exists() {
            extras
        } else {
            extras.saturating_sub(1)
        },
    })
}
