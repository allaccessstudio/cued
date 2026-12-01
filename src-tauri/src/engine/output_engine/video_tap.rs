//! Video tap: hand each shared output's finished picture to a frame sender
//! (Spout on Windows, Syphon on macOS) so other software — media servers,
//! streaming apps, NDI bridges — can take Cued's outputs live.
//!
//! The render loop draws the composite (after overlays, before keystone
//! warp, with the master fade) into a tap texture and reads it back through a
//! pair of pixel-pack buffers, so the GPU never waits for the copy: frame N
//! is read while frame N−1 is handed on. Nothing runs for outputs that are
//! not shared.

use std::collections::{HashMap, HashSet};
use std::sync::{OnceLock, RwLock};

use anyhow::Result;

use super::OutputId;

/// Receives finished frames: top-down rows, RGBA8, `w * h * 4` bytes.
pub trait FrameSink: Send {
    /// Publish one frame.
    fn send(&mut self, w: u32, h: u32, rgba: &[u8]) -> Result<()>;
    /// What receivers see, e.g. `Spout sender "Cued – Main"`.
    fn describe(&self) -> String;
    /// Wants BGRA byte order instead of RGBA (DirectX's native order).
    fn wants_bgra(&self) -> bool {
        false
    }
}

fn shared() -> &'static RwLock<HashSet<OutputId>> {
    static S: OnceLock<RwLock<HashSet<OutputId>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn statuses() -> &'static RwLock<HashMap<OutputId, String>> {
    static S: OnceLock<RwLock<HashMap<OutputId, String>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

/// Replace the set of outputs to share.
pub fn set_shared(ids: &[OutputId]) {
    if let Ok(mut s) = shared().write() {
        *s = ids.iter().copied().collect();
    }
    if let Ok(mut st) = statuses().write() {
        st.retain(|id, _| ids.contains(id));
    }
}

/// Whether `id` should be sent.
pub fn is_shared(id: OutputId) -> bool {
    shared().read().map(|s| s.contains(&id)).unwrap_or(false)
}

/// Status line per shared output (for Preferences).
pub fn status(id: OutputId) -> Option<String> {
    statuses().read().ok()?.get(&id).cloned()
}

pub(super) fn set_status(id: OutputId, text: String) {
    if let Ok(mut st) = statuses().write() {
        st.insert(id, text);
    }
}

/// The sender name other apps list: "Cued – <output name>".
pub fn sender_name(output_name: &str) -> String {
    let n = output_name.trim();
    if n.is_empty() {
        "Cued".into()
    } else {
        format!("Cued – {n}")
    }
}

/// Whether this build can send video to other apps at all.
pub fn platform_support() -> Option<&'static str> {
    if std::env::var_os("CUED_TAP_DUMP").is_some() {
        Some("frame dump (diagnostic)")
    } else if cfg!(windows) {
        Some("Spout")
    } else if cfg!(target_os = "macos") {
        Some("Syphon")
    } else {
        None
    }
}

/// Create the platform's sender for `name`.
pub fn create_sink(name: &str) -> Result<Box<dyn FrameSink>> {
    if let Some(dir) = std::env::var_os("CUED_TAP_DUMP") {
        // Diagnostic: write frames to disk instead (used to verify the tap).
        return Ok(Box::new(DumpSink {
            dir: dir.into(),
            name: name.to_string(),
            frames: 0,
        }));
    }
    #[cfg(windows)]
    {
        return Ok(Box::new(super::spout::SpoutSender::new(name)?));
    }
    #[cfg(target_os = "macos")]
    {
        return Err(anyhow::anyhow!(
            "Syphon output is not available in this build yet"
        ));
    }
    #[allow(unreachable_code)]
    Err(anyhow::anyhow!(
        "Spout and Syphon exist on Windows and macOS only"
    ))
}

/// Flip bottom-up GL rows into top-down rows.
pub fn flip_rows(src: &[u8], dst: &mut Vec<u8>, w: u32, h: u32) {
    let row = w as usize * 4;
    dst.resize(row * h as usize, 0);
    for y in 0..h as usize {
        let from = &src[y * row..(y + 1) * row];
        let to = (h as usize - 1 - y) * row;
        dst[to..to + row].copy_from_slice(from);
    }
}

/// Swap R and B in place (RGBA ↔ BGRA).
pub fn swap_red_blue(px: &mut [u8]) {
    for p in px.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
}

/// Writes every 15th frame to `<dir>/<name>.rgba` (+ `.txt` with the size).
struct DumpSink {
    dir: std::path::PathBuf,
    name: String,
    frames: u64,
}

impl FrameSink for DumpSink {
    fn send(&mut self, w: u32, h: u32, rgba: &[u8]) -> Result<()> {
        self.frames += 1;
        if self.frames % 15 == 1 {
            let safe: String = self
                .name
                .chars()
                .map(|c| if c.is_alphanumeric() { c } else { '_' })
                .collect();
            std::fs::write(self.dir.join(format!("{safe}.rgba")), rgba)?;
            std::fs::write(
                self.dir.join(format!("{safe}.txt")),
                format!("{w} {h} {}", self.frames),
            )?;
        }
        Ok(())
    }
    fn describe(&self) -> String {
        format!("frame dump \"{}\"", self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flips_rows_and_names_senders() {
        // 1×2 image: bottom row red, top row blue (GL order: bottom first).
        let gl = [255, 0, 0, 255, 0, 0, 255, 255];
        let mut out = Vec::new();
        flip_rows(&gl, &mut out, 1, 2);
        assert_eq!(out, vec![0, 0, 255, 255, 255, 0, 0, 255]);
        assert_eq!(sender_name("Main"), "Cued – Main");
        assert_eq!(sender_name("  "), "Cued");
    }

    #[test]
    fn shared_set_round_trips() {
        let a = uuid::Uuid::new_v4();
        set_shared(&[a]);
        assert!(is_shared(a));
        set_shared(&[]);
        assert!(!is_shared(a));
    }
}
