//! Storage for decoded PCM: in RAM for ordinary files, memory-mapped from a
//! disk cache for long ones (Inkue issue #20).
//!
//! Every audio file is decoded to interleaved f32 — about 1.4 GB per hour of
//! stereo 48 kHz. Keeping a long show's worth of that in RAM can exhaust a
//! laptop. A decode that grows past [`SPILL_THRESHOLD_SAMPLES`] is written to
//! a cache file instead and played through a read-only memory map, so the OS
//! keeps only the pages near each playhead resident.
//!
//! Real-time safety: the audio callback still just indexes a `[f32]`. To keep
//! it from ever waiting on the disk, a background [`prefetch`] thread touches
//! the pages ahead of every playing voice whose samples are mapped (and around
//! its loop start), so they are resident before the callback reaches them.
//!
//! Cache files never outlive the process: on Unix the file is unlinked as soon
//! as it is mapped; on Windows it is opened `FILE_FLAG_DELETE_ON_CLOSE`. Both
//! hold even if the app crashes. [`sweep_stale_cache`] removes anything a
//! previous version or an abnormal shutdown left behind.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::ops::Deref;
use std::path::PathBuf;

use anyhow::{Context, Result};

/// Decodes larger than this many samples (256 MB of f32) spill to disk.
pub const SPILL_THRESHOLD_SAMPLES: usize = 64 * 1024 * 1024;

static THRESHOLD_OVERRIDE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Current spill threshold in samples: [`set_spill_threshold`] if called,
/// else the `CUED_PCM_SPILL_MB` environment variable (MB of f32), else
/// [`SPILL_THRESHOLD_SAMPLES`].
pub fn spill_threshold() -> usize {
    let o = THRESHOLD_OVERRIDE.load(std::sync::atomic::Ordering::Relaxed);
    if o > 0 {
        return o;
    }
    std::env::var("CUED_PCM_SPILL_MB")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|mb| *mb > 0)
        .map(|mb| mb * 1024 * 1024 / std::mem::size_of::<f32>())
        .unwrap_or(SPILL_THRESHOLD_SAMPLES)
}

/// Override the spill threshold for this process (`0` restores the default).
pub fn set_spill_threshold(samples: usize) {
    THRESHOLD_OVERRIDE.store(samples, std::sync::atomic::Ordering::Relaxed);
}

/// Decoded, interleaved f32 PCM, shared read-only by cues and voices.
///
/// Dereferences to `[f32]`, so it is used exactly like the `Vec<f32>` it
/// replaces.
pub struct Samples {
    repr: Repr,
}

enum Repr {
    Heap(Vec<f32>),
    Mapped {
        map: memmap2::Mmap,
        /// Number of f32 samples (the map may be longer only if empty-padded;
        /// it never is, but slicing by `len` keeps that an invariant).
        len: usize,
        /// Keeps the delete-on-close handle open on Windows. Declared after
        /// `map`, so the view is unmapped before the file closes.
        #[allow(dead_code)]
        file: File,
    },
}

impl Samples {
    /// An empty buffer (live Mic Cue voices).
    pub fn empty() -> Self {
        Self::from(Vec::new())
    }

    /// `true` when the samples are memory-mapped from the disk cache.
    pub fn is_mapped(&self) -> bool {
        matches!(self.repr, Repr::Mapped { .. })
    }

    /// Bring the pages holding `samples[start..end]` into memory by reading one
    /// value per page. No-op for heap storage. Never call from the audio thread.
    pub fn touch(&self, start: usize, end: usize) {
        if !self.is_mapped() {
            return;
        }
        let s: &[f32] = self;
        let end = end.min(s.len());
        const STEP: usize = 4096 / std::mem::size_of::<f32>();
        let mut i = start - start % STEP;
        while i < end {
            // SAFETY: `i < end <= s.len()`; a volatile read so the touch is not
            // optimised away.
            unsafe { std::ptr::read_volatile(s.as_ptr().add(i)) };
            i += STEP;
        }
    }
}

impl From<Vec<f32>> for Samples {
    fn from(v: Vec<f32>) -> Self {
        Self {
            repr: Repr::Heap(v),
        }
    }
}

impl Deref for Samples {
    type Target = [f32];
    fn deref(&self) -> &[f32] {
        match &self.repr {
            Repr::Heap(v) => v,
            Repr::Mapped { map, len, .. } => {
                // SAFETY: the map is page-aligned (so f32-aligned), at least
                // `len * 4` bytes long (checked in `SampleWriter::finish`), and
                // read-only for its whole life; every bit pattern is a valid f32.
                unsafe { std::slice::from_raw_parts(map.as_ptr().cast::<f32>(), *len) }
            }
        }
    }
}

impl std::fmt::Debug for Samples {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Samples")
            .field("len", &self.len())
            .field("mapped", &self.is_mapped())
            .finish()
    }
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

/// Collects decoded samples: in a `Vec` until the threshold, then streamed to
/// a cache file, so a long decode never holds the whole track in RAM.
pub struct SampleWriter {
    threshold: usize,
    heap: Vec<f32>,
    spill: Option<(BufWriter<File>, usize)>,
    error: Option<std::io::Error>,
}

impl SampleWriter {
    /// A writer using the process-wide threshold ([`spill_threshold`]).
    pub fn new(capacity_hint: usize) -> Self {
        Self::with_threshold(capacity_hint, spill_threshold())
    }

    /// A writer that spills to disk past `threshold` samples.
    pub fn with_threshold(capacity_hint: usize, threshold: usize) -> Self {
        Self {
            threshold,
            heap: Vec::with_capacity(capacity_hint.min(threshold)),
            spill: None,
            error: None,
        }
    }

    /// Number of samples written so far.
    pub fn len(&self) -> usize {
        match &self.spill {
            Some((_, n)) => *n,
            None => self.heap.len(),
        }
    }

    /// `true` when nothing has been written.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Reserve room for `additional` more samples (heap phase only).
    pub fn reserve(&mut self, additional: usize) {
        if self.spill.is_none() && self.heap.len() + additional <= self.threshold {
            self.heap.reserve(additional);
        }
    }

    /// Append one sample.
    #[inline]
    pub fn push(&mut self, v: f32) {
        match &mut self.spill {
            None => {
                self.heap.push(v);
                if self.heap.len() >= self.threshold {
                    self.start_spill();
                }
            }
            Some((w, n)) => {
                if self.error.is_none() {
                    if let Err(e) = w.write_all(&v.to_ne_bytes()) {
                        self.error = Some(e);
                    }
                }
                *n += 1;
            }
        }
    }

    fn start_spill(&mut self) {
        match create_cache_file() {
            Ok(file) => {
                let mut w = BufWriter::with_capacity(1 << 20, file);
                let n = self.heap.len();
                for chunk in self.heap.chunks(1 << 16) {
                    let bytes: Vec<u8> = chunk.iter().flat_map(|s| s.to_ne_bytes()).collect();
                    if let Err(e) = w.write_all(&bytes) {
                        self.error = Some(e);
                        break;
                    }
                }
                self.heap = Vec::new();
                self.spill = Some((w, n));
            }
            Err(e) => {
                // No disk cache available: keep decoding into RAM, as before.
                log::warn!("[audio] cannot create PCM cache file ({e}); decoding in memory");
                self.threshold = usize::MAX;
            }
        }
    }

    /// Finish writing and return the samples (mapped when spilled).
    pub fn finish(mut self) -> Result<Samples> {
        let Some((w, len)) = self.spill.take() else {
            let mut heap = std::mem::take(&mut self.heap);
            heap.shrink_to_fit();
            return Ok(Samples::from(heap));
        };
        if let Some(e) = self.error.take() {
            return Err(e).context("writing the PCM disk cache failed (disk full?)");
        }
        let file = w
            .into_inner()
            .map_err(|e| e.into_error())
            .context("flushing the PCM disk cache failed")?;
        let bytes = file.metadata()?.len() as usize;
        anyhow::ensure!(
            bytes >= len * std::mem::size_of::<f32>(),
            "PCM cache file is shorter than written ({bytes} bytes for {len} samples)"
        );
        // SAFETY: the file is private to this process (unlinked or opened
        // delete-on-close with no other handle), so nothing can truncate or
        // modify it while mapped.
        let map = unsafe { memmap2::Mmap::map(&file) }.context("mapping the PCM cache failed")?;
        #[cfg(unix)]
        {
            let _ = map.advise(memmap2::Advice::Sequential);
        }
        Ok(Samples {
            repr: Repr::Mapped { map, len, file },
        })
    }
}

/// Directory holding PCM cache files. Per user on Unix, where the temp
/// directory is shared between accounts.
pub fn cache_dir() -> PathBuf {
    #[cfg(unix)]
    {
        // SAFETY: getuid has no preconditions and cannot fail.
        let uid = unsafe { libc::getuid() };
        std::env::temp_dir().join(format!("cued-pcm-{uid}"))
    }
    #[cfg(not(unix))]
    {
        std::env::temp_dir().join("cued-pcm")
    }
}

/// Create the cache directory, and on Unix make sure it is a real directory
/// owned by this user and private — someone else could have created it (or a
/// symlink in its place) in the shared temp directory first.
fn ensure_cache_dir() -> std::io::Result<PathBuf> {
    let dir = cache_dir();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
        match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        let md = std::fs::symlink_metadata(&dir)?;
        // SAFETY: getuid has no preconditions and cannot fail.
        let uid = unsafe { libc::getuid() };
        if !md.is_dir() || md.uid() != uid {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("{} is not a private folder of this user", dir.display()),
            ));
        }
        if md.permissions().mode() & 0o077 != 0 {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn create_cache_file() -> std::io::Result<File> {
    let dir = ensure_cache_dir()?;
    let path = dir.join(format!(
        "{}-{}.f32",
        std::process::id(),
        uuid::Uuid::new_v4().simple()
    ));
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
        const FILE_SHARE_ALL: u32 = 0x1 | 0x2 | 0x4; // read | write | delete
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .share_mode(FILE_SHARE_ALL)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .open(&path)
    }
    #[cfg(not(windows))]
    {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        // Unlinked right away: the open handle (and later the map) keeps the
        // data alive, and the space returns to the disk when both close —
        // even after a crash.
        let _ = std::fs::remove_file(&path);
        Ok(file)
    }
}

/// Remove cache files left by an older build or another abnormal exit. Files
/// still open by a running Cued are skipped on Windows (cannot be deleted) and
/// never present on Unix (already unlinked).
pub fn sweep_stale_cache() {
    // Only ever delete inside a folder verified to be ours.
    let Ok(dir) = ensure_cache_dir() else {
        return;
    };
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().is_some_and(|e| e == "f32") {
            let _ = std::fs::remove_file(&p);
        }
    }
}

// ---------------------------------------------------------------------------
// Prefetch
// ---------------------------------------------------------------------------

/// Keeps the pages ahead of mapped voices resident.
pub mod prefetch {
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex, OnceLock, Weak};
    use std::time::Duration;

    use crate::engine::voice::Voice;

    /// How far ahead of the playhead to keep resident.
    const AHEAD: Duration = Duration::from_secs(10);
    /// How much after a loop start (a slice/loop wrap jumps there).
    const AT_LOOP: Duration = Duration::from_secs(2);
    const PERIOD: Duration = Duration::from_millis(50);

    fn watched() -> &'static Mutex<Vec<Weak<Voice>>> {
        static W: OnceLock<Mutex<Vec<Weak<Voice>>>> = OnceLock::new();
        W.get_or_init(|| {
            std::thread::Builder::new()
                .name("cued-pcm-prefetch".into())
                .spawn(run)
                .ok();
            Mutex::new(Vec::new())
        })
    }

    fn window(voice: &Voice, d: Duration) -> usize {
        (d.as_secs_f64() * voice.sample_rate as f64) as usize * voice.channels.max(1) as usize
    }

    fn warm(voice: &Voice) {
        let ch = voice.channels.max(1) as usize;
        let pos = voice.frame_pos.load(Ordering::Relaxed) as usize * ch;
        voice.samples.touch(pos, pos + window(voice, AHEAD));
        let loop_start = voice.inner.loop_start_frame.load(Ordering::Relaxed) as usize * ch;
        voice
            .samples
            .touch(loop_start, loop_start + window(voice, AT_LOOP));
    }

    /// Start keeping `voice`'s upcoming pages resident (no-op for in-RAM
    /// samples). Warms the first window synchronously, so call it before the
    /// voice is handed to the audio thread — never from the audio thread.
    pub fn watch(voice: &Arc<Voice>) {
        if !voice.samples.is_mapped() {
            return;
        }
        warm(voice);
        if let Ok(mut w) = watched().lock() {
            w.push(Arc::downgrade(voice));
        }
    }

    /// Number of voices currently watched (tests).
    pub fn watched_count() -> usize {
        watched()
            .lock()
            .map(|mut w| {
                w.retain(|v| v.strong_count() > 0);
                w.len()
            })
            .unwrap_or(0)
    }

    fn run() {
        loop {
            std::thread::sleep(PERIOD);
            // Upgrade under the lock, warm outside it (touching can block on I/O).
            let live: Vec<Arc<Voice>> = match watched().lock() {
                Ok(mut w) => {
                    w.retain(|v| v.strong_count() > 0);
                    w.iter().filter_map(Weak::upgrade).collect()
                }
                Err(_) => return,
            };
            for v in &live {
                warm(v);
            }
            // Dropping `live` here can release the last reference to a voice the
            // engine already removed; that runs off the audio thread, as wanted.
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_decode_stays_in_ram() {
        let mut w = SampleWriter::with_threshold(0, 1000);
        for i in 0..999 {
            w.push(i as f32);
        }
        let s = w.finish().unwrap();
        assert!(!s.is_mapped());
        assert_eq!(s.len(), 999);
        assert_eq!(s[998], 998.0);
    }

    #[test]
    fn large_decode_spills_and_maps_identically() {
        let n = 10_000usize;
        let mut w = SampleWriter::with_threshold(16, 1000);
        for i in 0..n {
            w.push(i as f32 * 0.5);
        }
        assert_eq!(w.len(), n);
        let s = w.finish().unwrap();
        assert!(s.is_mapped());
        assert_eq!(s.len(), n);
        for (i, v) in s.iter().enumerate() {
            assert_eq!(*v, i as f32 * 0.5, "sample {i}");
        }
        s.touch(0, n);
        s.touch(n - 1, n + 100); // past the end: clamped
    }

    #[test]
    fn spill_at_exact_threshold() {
        let mut w = SampleWriter::with_threshold(0, 4);
        for i in 0..4 {
            w.push(i as f32);
        }
        let s = w.finish().unwrap();
        assert!(s.is_mapped());
        assert_eq!(&s[..], &[0.0, 1.0, 2.0, 3.0]);
    }
}
