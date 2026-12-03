//! Shared media decoding: extract an audio track to interleaved f32 samples.
//!
//! Used by both [`AudioCue`](super::audio_cue::AudioCue) (audio files) and
//! [`VideoCue`](super::video_cue::VideoCue) (the audio track of a video
//! container).
//!
//! Decode chain:
//! 1. Symphonia with gapless decoding  (handles most MP3/WAV/FLAC/OGG/AAC)
//! 2. Symphonia without gapless trimming (MP3s with malformed Xing/LAME headers)
//! 3. libmpv → temp WAV → symphonia   (handles anything ffmpeg can read: MP2,
//!    unusual MPEG encodings, edge-case containers)

use std::path::Path;

use anyhow::{anyhow, Context, Result};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::engine::sample_store::{SampleWriter, Samples};

/// Decode the first audio track of `path` to interleaved f32 samples.
///
/// Returns:
/// - `Ok(Some((samples, channels, sample_rate)))` when an audio track is found
///   and decoded,
/// - `Ok(None)` when the container has **no** audio track (e.g. a silent video),
/// - `Err(..)` on an I/O or decode failure after all fallbacks are exhausted.
pub fn decode_audio_track(path: &Path) -> Result<Option<(Samples, u16, u32)>> {
    // Try symphonia first (two attempts: gapless on, then off).
    match decode_with_symphonia(path) {
        Ok(r) => return Ok(r),
        Err(e) => {
            log::warn!(
                "Symphonia could not decode '{}': {e}. Trying libmpv fallback.",
                path.display()
            );
        }
    }

    // Fallback: transcode via libmpv (ffmpeg) → temp WAV → re-read with symphonia.
    decode_via_mpv(path)
}

// ---------------------------------------------------------------------------
// Shared decode cache (Inkue issue #20)
// ---------------------------------------------------------------------------

/// A decoded audio track that cues share by reference.
#[derive(Clone)]
pub struct SharedAudio {
    /// Interleaved f32 samples, shared read-only by every cue and voice.
    pub samples: std::sync::Arc<crate::engine::sample_store::Samples>,
    pub channels: u16,
    pub sample_rate: u32,
}

impl SharedAudio {
    /// Length of the track.
    pub fn duration(&self) -> std::time::Duration {
        std::time::Duration::from_secs_f64(
            self.samples.len() as f64
                / self.channels.max(1) as f64
                / self.sample_rate.max(1) as f64,
        )
    }
}

struct CacheEntry {
    samples: std::sync::Weak<crate::engine::sample_store::Samples>,
    channels: u16,
    sample_rate: u32,
    len: u64,
    modified: Option<std::time::SystemTime>,
}

fn decode_cache(
) -> &'static std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, CacheEntry>> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, CacheEntry>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// [`decode_audio_track`], shared: if another cue already holds this exact
/// file in memory (same path, size and modification time), its buffer is
/// reused instead of decoding a second full copy.
///
/// Every audio file is decoded to f32 (≈ 1.4 GB per hour of stereo 48 kHz;
/// long ones go to the memory-mapped disk cache, see
/// [`crate::engine::sample_store`]). Assigning, duplicating, pasting or relinking a cue used to decode
/// its own copy each time, so a show with the same long file on several cues
/// — or a cue edited repeatedly — multiplied that (issue #20). The cache holds
/// only weak references: memory is freed as soon as no cue uses the buffer.
pub fn decode_audio_shared(path: &Path) -> Result<Option<SharedAudio>> {
    let meta = std::fs::metadata(path).ok();
    let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let modified = meta.as_ref().and_then(|m| m.modified().ok());
    let key = path.to_path_buf();

    if let Ok(cache) = decode_cache().lock() {
        if let Some(entry) = cache.get(&key) {
            if entry.len == len && entry.modified == modified {
                if let Some(samples) = entry.samples.upgrade() {
                    return Ok(Some(SharedAudio {
                        samples,
                        channels: entry.channels,
                        sample_rate: entry.sample_rate,
                    }));
                }
            }
        }
    }

    // Decode outside the lock: it can take seconds for a long file.
    let Some((samples, channels, sample_rate)) = decode_audio_track(path)? else {
        return Ok(None);
    };
    let samples = std::sync::Arc::new(samples);
    if let Ok(mut cache) = decode_cache().lock() {
        cache.retain(|_, e| e.samples.strong_count() > 0);
        cache.insert(
            key,
            CacheEntry {
                samples: std::sync::Arc::downgrade(&samples),
                channels,
                sample_rate,
                len,
                modified,
            },
        );
    }
    Ok(Some(SharedAudio {
        samples,
        channels,
        sample_rate,
    }))
}

// ---------------------------------------------------------------------------
// Symphonia decoder (steps 1 & 2)
// ---------------------------------------------------------------------------

/// Probe and decode `path` using symphonia only — no libmpv fallback.
///
/// Separating this from [`decode_audio_track`] ensures that [`decode_via_mpv`]
/// can call it on the temp WAV without risking infinite recursion.
fn decode_with_symphonia(path: &Path) -> Result<Option<(Samples, u16, u32)>> {
    match decode_with_symphonia_opts(path, true) {
        Ok(r) => Ok(r),
        // Some MP3s have malformed Xing/LAME gapless headers — retry without.
        Err(first) => decode_with_symphonia_opts(path, false).map_err(|_| first),
    }
}

fn decode_with_symphonia_opts(path: &Path, gapless: bool) -> Result<Option<(Samples, u16, u32)>> {
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let file = std::fs::File::open(path)
        .with_context(|| format!("Cannot open media file: {}", path.display()))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .with_context(|| format!("Unsupported media format: {}", path.display()))?;

    // The first audio track (video and subtitle tracks are skipped).
    let Some((track_id, codec_params)) =
        format.tracks().iter().find_map(|t| match &t.codec_params {
            Some(CodecParameters::Audio(a)) => Some((t.id, a.clone())),
            _ => None,
        })
    else {
        return Ok(None);
    };
    let num_frames = format
        .tracks()
        .iter()
        .find(|t| t.id == track_id)
        .and_then(|t| t.num_frames);

    // Container-level guesses only.  An MP4 track (.m4a) carries no channel
    // layout, so AAC there reports `None` — and a mono file guessed as stereo
    // plays at twice the speed.  The decoder's output spec is authoritative:
    // the first decoded buffer overrides both values below.
    let mut channels = codec_params
        .channels
        .as_ref()
        .map(|c| c.count() as u16)
        .unwrap_or(2);
    let mut sample_rate = codec_params.sample_rate.unwrap_or(44100);
    let mut spec_locked = false;

    let mut opts = AudioDecoderOptions::default();
    opts.gapless = gapless;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&codec_params, &opts)
        .with_context(|| "Failed to create audio decoder")?;

    let estimated_samples = num_frames
        .map(|n| n as usize * channels as usize)
        .unwrap_or(44_100 * 2 * 60);
    // Long tracks stream to the PCM disk cache instead of RAM (issue #20).
    let mut samples = SampleWriter::new(estimated_samples);
    let mut scratch: Vec<f32> = Vec::new();

    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(symphonia::core::errors::Error::IoError(_)) => break,
            Err(symphonia::core::errors::Error::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) => return Err(anyhow!("Decode error: {e}")),
        };

        if packet.track_id != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            // Malformed frame — skip and continue rather than aborting.
            Err(symphonia::core::errors::Error::DecodeError(e)) => {
                log::warn!("Skipping malformed audio frame in {}: {e}", path.display());
                continue;
            }
            Err(e) => return Err(anyhow!("Decode error: {e}")),
        };

        let n_frames = decoded.frames();
        let n_ch = decoded.spec().channels().count();
        if n_ch == 0 || n_frames == 0 {
            continue;
        }
        if !spec_locked {
            channels = n_ch as u16;
            sample_rate = decoded.spec().rate();
            spec_locked = true;
        } else if n_ch != channels as usize {
            // Interleaving a buffer of another width would shift every later
            // frame; drop it so the voice's channel count stays truthful.
            log::warn!(
                "Skipping audio frame with {n_ch} channels (stream is {channels}) in {}",
                path.display()
            );
            continue;
        }
        // Any sample format → interleaved f32 (symphonia converts).
        scratch.clear();
        scratch.resize(n_frames * n_ch, 0.0);
        decoded.copy_to_slice_interleaved(&mut scratch[..]);
        samples.reserve(scratch.len());
        for &v in &scratch {
            samples.push(v);
        }
    }

    Ok(Some((samples.finish()?, channels, sample_rate)))
}

// ---------------------------------------------------------------------------
// libmpv fallback decoder (step 3)
// ---------------------------------------------------------------------------

/// Decode `path` by having libmpv transcode it to a temp WAV file, then reading
/// that WAV with symphonia.
///
/// libmpv delegates to ffmpeg internally and can handle formats symphonia cannot
/// (MP2, unusual MPEG variants, some AAC-in-MP3 wrappers, etc.).
fn decode_via_mpv(path: &Path) -> Result<Option<(Samples, u16, u32)>> {
    use crate::engine::mpv_sys::{MpvLib, MPV_EVENT_END_FILE, MPV_EVENT_SHUTDOWN};
    use std::ffi::CString;

    // Shared and never unloaded: see `MpvLib::shared`.
    let mpv = MpvLib::shared().context("libmpv not available for audio fallback")?;

    let tmp_path =
        std::env::temp_dir().join(format!("cued_audio_{}.wav", uuid::Uuid::new_v4().simple()));

    let decode_result: Result<()> = (|| {
        unsafe {
            #[cfg(not(target_os = "windows"))]
            libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr());

            let ctx = (mpv.mpv_create)();
            if ctx.is_null() {
                return Err(anyhow!("mpv_create returned null"));
            }

            // Helper: set a string option before initialize.
            let set = |key: &str, val: &str| {
                if let (Ok(k), Ok(v)) = (CString::new(key), CString::new(val)) {
                    (mpv.mpv_set_option_string)(ctx, k.as_ptr(), v.as_ptr());
                }
            };

            // A decode-only instance: no user config, no scripts (no Lua /
            // youtube-dl threads to outlive the handle, and a path that looks
            // like a URL is never handed to youtube-dl), no input or terminal.
            set("config", "no");
            set("load-scripts", "no");
            set("ytdl", "no");
            set("osc", "no");
            set("input-default-bindings", "no");
            set("input-vo-keyboard", "no");
            set("terminal", "no");
            set("video", "no");
            set("vo", "null");
            set("ao", "pcm");
            set("audio-channels", "stereo");

            // Forward slashes required — libmpv on Windows does not always accept backslashes.
            let tmp_str = tmp_path
                .to_str()
                .ok_or_else(|| anyhow!("temp path is not valid UTF-8"))?
                .replace('\\', "/");
            set("ao-pcm-file", &tmp_str);

            if (mpv.mpv_initialize)(ctx) < 0 {
                (mpv.mpv_terminate_destroy)(ctx);
                return Err(anyhow!("mpv_initialize failed"));
            }

            let path_str = path
                .to_str()
                .ok_or_else(|| anyhow!("file path is not valid UTF-8"))?;
            let cmd = CString::new("loadfile").unwrap();
            let arg = CString::new(path_str)?;
            let null: *const std::ffi::c_char = std::ptr::null();
            let argv = [cmd.as_ptr(), arg.as_ptr(), null];
            (mpv.mpv_command)(ctx, argv.as_ptr());

            // Block until playback ends (up to 5 minutes).
            loop {
                let ev = (mpv.mpv_wait_event)(ctx, 300.0);
                if ev.is_null() {
                    break;
                }
                match (*ev).event_id {
                    MPV_EVENT_END_FILE | MPV_EVENT_SHUTDOWN => break,
                    _ => {}
                }
            }

            (mpv.mpv_terminate_destroy)(ctx);
        }
        Ok(())
    })();

    if let Err(e) = decode_result {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e);
    }

    // Read the WAV that mpv wrote, using the pure-symphonia path (no recursion).
    let wav_result = decode_with_symphonia(&tmp_path);
    let _ = std::fs::remove_file(&tmp_path);

    wav_result.with_context(|| {
        format!(
            "libmpv transcoded '{}' but the resulting WAV could not be read",
            path.display()
        )
    })
}
