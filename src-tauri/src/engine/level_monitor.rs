//! Input level monitors: how loud each channel of an input device is, for
//! sound-level triggers (`show::level_trigger`).
//!
//! A monitor opens its own input stream and keeps, per channel, the peak
//! since it was last read. The input callback only compares and stores
//! atomics: no allocation, no lock. Monitors are machine-wide, one per
//! device, opened while some cue's trigger listens to that device and closed
//! when none does ([`sync`]); the event loop reads them all once per tick
//! ([`snapshot`]).
//!
//! A Mic cue on the same device opens a separate capture. Core Audio,
//! WASAPI (shared) and PipeWire allow that; a raw ALSA `hw:` device may not,
//! in which case the trigger's device shows as unavailable.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, StreamTrait};

/// Channels tracked per device (more are folded onto the last).
pub const MAX_CHANNELS: usize = 64;

/// Don't retry a device that failed to open more often than this.
const RETRY_EVERY: Duration = Duration::from_secs(5);

/// Per-channel peaks since the last read, as `f32` bits (non-negative
/// floats order the same as their bits, so `fetch_max` works).
type Peaks = Arc<[AtomicU32; MAX_CHANNELS]>;

struct Monitor {
    peaks: Peaks,
    channels: usize,
    _stream: cpal::Stream,
}

// SAFETY: as for `audio_input::InputCapture` — cpal's Stream is not Send on
// Windows, but it is only kept alive here, never used across threads.
unsafe impl Send for Monitor {}

#[derive(Default)]
struct Registry {
    open: HashMap<String, Monitor>,
    failed: HashMap<String, Instant>,
}

static REGISTRY: Mutex<Option<Registry>> = Mutex::new(None);

/// Open monitors for every device in `wanted` (by device id; "" = the
/// default input) and close the rest. Cheap when nothing changed.
pub fn sync(wanted: &HashSet<String>) {
    let Ok(mut guard) = REGISTRY.lock() else {
        return;
    };
    let reg = guard.get_or_insert_with(Registry::default);
    reg.open.retain(|dev, _| wanted.contains(dev));
    reg.failed.retain(|dev, _| wanted.contains(dev));
    for dev in wanted {
        if reg.open.contains_key(dev) {
            continue;
        }
        if reg
            .failed
            .get(dev)
            .is_some_and(|t| t.elapsed() < RETRY_EVERY)
        {
            continue;
        }
        match open(dev) {
            Ok(m) => {
                log::info!("[level] listening to input {dev:?} ({} ch)", m.channels);
                reg.failed.remove(dev);
                reg.open.insert(dev.clone(), m);
            }
            Err(e) => {
                if !reg.failed.contains_key(dev) {
                    log::warn!("[level] can't listen to input {dev:?}: {e}");
                }
                reg.failed.insert(dev.clone(), Instant::now());
            }
        }
    }
}

/// Every open device's per-channel peak (linear, 0…1+) since the last
/// snapshot.
pub fn snapshot() -> HashMap<String, Vec<f32>> {
    let Ok(guard) = REGISTRY.lock() else {
        return HashMap::new();
    };
    let Some(reg) = guard.as_ref() else {
        return HashMap::new();
    };
    reg.open
        .iter()
        .map(|(dev, m)| {
            let peaks = m.peaks[..m.channels]
                .iter()
                .map(|p| f32::from_bits(p.swap(0, Ordering::Relaxed)))
                .collect();
            (dev.clone(), peaks)
        })
        .collect()
}

/// Whether a device failed to open (for the Triggers tab).
pub fn is_unavailable(device: &str) -> bool {
    REGISTRY
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|r| r.failed.contains_key(device)))
        .unwrap_or(false)
}

fn open(device_id: &str) -> Result<Monitor> {
    let super::audio_host::Resolved {
        host: _host,
        device,
        ..
    } = super::audio_host::input_device(Some(device_id).filter(|s| !s.is_empty()))?;
    let config = device
        .default_input_config()
        .map_err(|e| anyhow!("input config: {e}"))?;
    let channels = (config.channels() as usize).clamp(1, MAX_CHANNELS);
    let in_channels = config.channels().max(1) as usize;
    let format = config.sample_format();
    let mut cfg: cpal::StreamConfig = config.into();
    cfg.buffer_size = cpal::BufferSize::Default;
    let peaks: Peaks = Arc::new(std::array::from_fn(|_| AtomicU32::new(0)));
    let err_fn = |e: cpal::Error| log::warn!("[level] input stream error: {e}");

    macro_rules! build {
        ($t:ty, $to_f32:expr) => {{
            let peaks = Arc::clone(&peaks);
            device.build_input_stream(
                cfg,
                move |data: &[$t], _| {
                    let mut local = [0.0_f32; MAX_CHANNELS];
                    for (i, s) in data.iter().enumerate() {
                        let ch = (i % in_channels).min(MAX_CHANNELS - 1);
                        let v: f32 = $to_f32(*s);
                        let v = v.abs();
                        if v > local[ch] {
                            local[ch] = v;
                        }
                    }
                    for (p, v) in peaks.iter().zip(local) {
                        if v > 0.0 {
                            p.fetch_max(v.to_bits(), Ordering::Relaxed);
                        }
                    }
                },
                err_fn,
                None,
            )?
        }};
    }
    let stream = match format {
        cpal::SampleFormat::F32 => build!(f32, |s: f32| s),
        cpal::SampleFormat::I16 => build!(i16, |s: i16| s as f32 / i16::MAX as f32),
        cpal::SampleFormat::I32 => build!(i32, |s: i32| s as f32 / i32::MAX as f32),
        f => return Err(anyhow!("unsupported input sample format {f:?}")),
    };
    stream.play()?;
    Ok(Monitor {
        peaks,
        channels,
        _stream: stream,
    })
}
