//! The shared-memory block exchange between the audio thread and the
//! plug-in helper.
//!
//! Layout of the mapped file: a 64-byte header, then `channels × max_frames`
//! interleaved f32 input, then the same for output. The audio thread writes a
//! block of input, takes the previous block's output and bumps `req`; the
//! helper processes when `req` moves and sets `done = req`. The audio thread
//! never waits: if the helper hasn't finished (or has died), that block plays
//! dry and `late` counts it.

use std::fs::OpenOptions;
use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use anyhow::{bail, Result};
use memmap2::MmapMut;

const MAGIC: u32 = 0x4355_4544; // "CUED"
const HEADER: usize = 64;

#[repr(C)]
struct Header {
    magic: AtomicU32,
    channels: AtomicU32,
    max_frames: AtomicU32,
    frames: AtomicU32,
    req: AtomicU64,
    done: AtomicU64,
    heartbeat: AtomicU64,
    late: AtomicU64,
}

/// One side's view of the exchange.
pub struct Exchange {
    map: MmapMut,
    channels: usize,
    max_frames: usize,
}

/// Loudest sample a plug-in may hand back (+18 dBFS): a misbehaving plug-in
/// must never send NaN, infinity or a huge spike to the amplifiers.
const MAX_SAMPLE: f32 = 8.0;

#[inline]
fn sanitize(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(-MAX_SAMPLE, MAX_SAMPLE)
    } else {
        0.0
    }
}

impl Exchange {
    fn bytes(channels: usize, max_frames: usize) -> usize {
        HEADER + 2 * channels * max_frames * 4
    }

    /// Create the file (main process).
    pub fn create(path: &Path, channels: usize, max_frames: usize) -> Result<Self> {
        // A fresh file only this user can read (never follow or reuse
        // something already at the path — it lives in the shared temp dir).
        let mut opts = OpenOptions::new();
        opts.read(true).write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let f = opts.open(path)?;
        f.set_len(Self::bytes(channels, max_frames) as u64)?;
        let map = unsafe { MmapMut::map_mut(&f)? };
        let ex = Self {
            map,
            channels,
            max_frames,
        };
        let h = ex.header();
        h.channels.store(channels as u32, Ordering::Relaxed);
        h.max_frames.store(max_frames as u32, Ordering::Relaxed);
        h.magic.store(MAGIC, Ordering::Release);
        Ok(ex)
    }

    /// Open an existing file (helper).
    pub fn open(path: &Path) -> Result<Self> {
        let f = OpenOptions::new().read(true).write(true).open(path)?;
        let map = unsafe { MmapMut::map_mut(&f)? };
        if map.len() < HEADER {
            bail!("exchange file too small");
        }
        let h = unsafe { &*(map.as_ptr() as *const Header) };
        if h.magic.load(Ordering::Acquire) != MAGIC {
            bail!("not a Cued plug-in exchange");
        }
        let channels = h.channels.load(Ordering::Relaxed) as usize;
        let max_frames = h.max_frames.load(Ordering::Relaxed) as usize;
        if map.len() < Self::bytes(channels, max_frames) {
            bail!("exchange file truncated");
        }
        Ok(Self {
            map,
            channels,
            max_frames,
        })
    }

    fn header(&self) -> &Header {
        unsafe { &*(self.map.as_ptr() as *const Header) }
    }

    fn input(&self) -> *mut f32 {
        unsafe { self.map.as_ptr().add(HEADER) as *mut f32 }
    }
    fn output(&self) -> *mut f32 {
        unsafe { self.input().add(self.channels * self.max_frames) }
    }

    pub fn channels(&self) -> usize {
        self.channels
    }
    pub fn max_frames(&self) -> usize {
        self.max_frames
    }

    /// Blocks the helper was too late for (or dead during).
    pub fn late_blocks(&self) -> u64 {
        self.header().late.load(Ordering::Relaxed)
    }

    /// Helper heartbeat counter (moves while the helper loop runs).
    pub fn heartbeat(&self) -> u64 {
        self.header().heartbeat.load(Ordering::Relaxed)
    }

    // ── audio-thread side ───────────────────────────────────────────────────

    /// Exchange one interleaved block in place: `buf` (this block's dry
    /// signal) is handed to the helper and replaced with the previous block's
    /// processed signal. Wait-free; returns false when it played dry.
    pub fn exchange(&self, buf: &mut [f32], channels: usize, helper_alive: bool) -> bool {
        let frames = buf.len() / channels.max(1);
        let h = self.header();
        if !helper_alive || channels != self.channels || frames > self.max_frames {
            return false;
        }
        let req = h.req.load(Ordering::Acquire);
        let done = h.done.load(Ordering::Acquire);
        if done != req {
            h.late.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        let n = frames * channels;
        let prev_frames = h.frames.load(Ordering::Relaxed) as usize;
        unsafe {
            let input = std::slice::from_raw_parts_mut(self.input(), n);
            let output = std::slice::from_raw_parts(self.output(), n);
            // The helper is idle (done == req), so both halves are ours.
            let processed_prev = req > 0 && prev_frames == frames;
            for i in 0..n {
                let dry = buf[i];
                buf[i] = if processed_prev {
                    sanitize(output[i])
                } else {
                    0.0
                };
                input[i] = dry;
            }
        }
        h.frames.store(frames as u32, Ordering::Relaxed);
        h.req.store(req + 1, Ordering::Release);
        true
    }

    // ── helper side ─────────────────────────────────────────────────────────

    /// If a new block is waiting, run `f(input, output, frames)` and mark it
    /// done. Returns whether a block was processed.
    pub fn serve(&self, f: &mut impl FnMut(&[f32], &mut [f32], usize)) -> bool {
        let h = self.header();
        h.heartbeat.fetch_add(1, Ordering::Relaxed);
        let req = h.req.load(Ordering::Acquire);
        if h.done.load(Ordering::Acquire) == req {
            return false;
        }
        let frames = (h.frames.load(Ordering::Relaxed) as usize).min(self.max_frames);
        let n = frames * self.channels;
        unsafe {
            let input = std::slice::from_raw_parts(self.input(), n);
            let output = std::slice::from_raw_parts_mut(self.output(), n);
            f(input, output, frames);
        }
        h.done.store(req, Ordering::Release);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_output_is_sanitised() {
        let path = std::env::temp_dir().join(format!("cued-shm-nan-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let main = Exchange::create(&path, 1, 4).unwrap();
        let helper = Exchange::open(&path).unwrap();
        let mut b = vec![0.5f32; 4];
        assert!(main.exchange(&mut b, 1, true));
        assert!(helper.serve(&mut |_i, o: &mut [f32], _f| {
            o.copy_from_slice(&[f32::NAN, f32::INFINITY, -1e30, 0.25]);
        }));
        let mut b = vec![0.5f32; 4];
        assert!(main.exchange(&mut b, 1, true));
        assert_eq!(b, vec![0.0, 0.0, -MAX_SAMPLE, 0.25]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "exchange file is private");
        }
        // An existing file at the path is never reused.
        assert!(Exchange::create(&path, 1, 4).is_err());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn blocks_come_back_processed_one_block_later_and_late_blocks_play_dry() {
        let path = std::env::temp_dir().join(format!("cued-shm-test-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let main = Exchange::create(&path, 2, 8).unwrap();
        let helper = Exchange::open(&path).unwrap();
        let mut double = |i: &[f32], o: &mut [f32], _f: usize| {
            for (o, i) in o.iter_mut().zip(i) {
                *o = *i * 2.0;
            }
        };
        // Block 1: nothing processed yet → silence out (latency fill).
        let mut b = vec![1.0f32; 8];
        assert!(main.exchange(&mut b, 2, true));
        assert!(b.iter().all(|v| *v == 0.0));
        // Helper hasn't run: the next block is late and stays dry.
        let mut late = vec![3.0f32; 8];
        assert!(!main.exchange(&mut late, 2, true));
        assert_eq!(late, vec![3.0; 8]);
        assert_eq!(main.late_blocks(), 1);
        // Helper processes block 1; block 2 returns block 1 doubled.
        assert!(helper.serve(&mut double));
        assert!(!helper.serve(&mut double), "nothing new");
        let mut b2 = vec![5.0f32; 8];
        assert!(main.exchange(&mut b2, 2, true));
        assert_eq!(b2, vec![2.0; 8]);
        // A dead helper never blocks: dry.
        let mut d = vec![7.0f32; 8];
        assert!(!main.exchange(&mut d, 2, false));
        assert_eq!(d, vec![7.0; 8]);
        std::fs::remove_file(path).ok();
    }
}
