//! Insert buses: plug-in chains on an output patch or on a cue.
//!
//! Voices of a cue with effects (or else of a patch with effects) are mixed
//! into that bus's stereo buffer instead of the device. After all voices,
//! cue buses run through their chains and feed their patch's bus (when it has
//! one) or the device; then patch buses run. Buses process every callback,
//! with or without voices, so reverb and delay tails ring out after a cue
//! stops.
//!
//! The audio thread only reads the bus list (wait-free) and writes each
//! bus's own mixing buffer. Old lists are kept alive on the control side
//! until the audio thread has let go, so nothing is freed in the callback.

use std::cell::UnsafeCell;
use std::sync::{Arc, Mutex};

use arc_swap::{ArcSwap, Guard};
use uuid::Uuid;

/// Most frames one callback mixes through a bus.
pub const BUS_FRAMES: usize = 16_384;

/// Processes one interleaved block in place (wait-free).
pub trait BlockProcessor: Send + Sync {
    fn process_block(&self, buf: &mut [f32], channels: usize) -> bool;
}

impl BlockProcessor for super::bus::PluginBus {
    fn process_block(&self, buf: &mut [f32], channels: usize) -> bool {
        self.process(buf, channels)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BusKey {
    Patch(Uuid),
    Cue(Uuid),
}

/// One bus.
pub struct InsertBus {
    pub key: BusKey,
    pub processor: Arc<dyn BlockProcessor>,
    /// Device channels the bus output goes to.
    pub out_l: usize,
    pub out_r: usize,
    /// Cue buses: the patch whose bus they feed, if that patch has one.
    pub feeds_patch: Option<Uuid>,
    accum: UnsafeCell<Box<[f32]>>,
}

// `accum` is only touched by the single audio callback thread.
unsafe impl Sync for InsertBus {}
unsafe impl Send for InsertBus {}

impl InsertBus {
    pub fn new(
        key: BusKey,
        processor: Arc<dyn BlockProcessor>,
        out_l: usize,
        out_r: usize,
        feeds_patch: Option<Uuid>,
    ) -> Self {
        Self {
            key,
            processor,
            out_l,
            out_r,
            feeds_patch,
            accum: UnsafeCell::new(vec![0.0; BUS_FRAMES * 2].into_boxed_slice()),
        }
    }

    /// Audio thread: add one stereo frame.
    #[inline]
    pub fn rt_add(&self, frame: usize, l: f32, r: f32) {
        let a = unsafe { &mut *self.accum.get() };
        if frame < BUS_FRAMES {
            a[frame * 2] += l;
            a[frame * 2 + 1] += r;
        }
    }

    #[allow(clippy::mut_from_ref)]
    fn rt_buf(&self, frames: usize) -> &mut [f32] {
        let a = unsafe { &mut *self.accum.get() };
        &mut a[..frames.min(BUS_FRAMES) * 2]
    }
}

type BusList = Vec<Arc<InsertBus>>;

static BUSES: std::sync::OnceLock<ArcSwap<BusList>> = std::sync::OnceLock::new();
static RETIRED: Mutex<Vec<Arc<BusList>>> = Mutex::new(Vec::new());

fn buses() -> &'static ArcSwap<BusList> {
    BUSES.get_or_init(|| ArcSwap::from_pointee(Vec::new()))
}

/// Replace the bus list (control side).
pub fn set_buses(list: BusList) {
    let old = buses().swap(Arc::new(list));
    if let Ok(mut r) = RETIRED.lock() {
        r.push(old);
        // Free generations the audio thread no longer holds.
        r.retain(|g| Arc::strong_count(g) > 1);
    }
}

/// The current buses (control side).
pub fn current() -> Arc<BusList> {
    buses().load_full()
}

/// Audio thread: take the list and clear every bus for this block.
pub fn rt_begin(frames: usize) -> Guard<Arc<BusList>> {
    let g = buses().load();
    for b in g.iter() {
        b.rt_buf(frames).fill(0.0);
    }
    g
}

/// Audio thread: the bus a voice mixes into (its cue's, else its patch's).
#[inline]
pub fn rt_bus_for(list: &BusList, cue: Option<Uuid>, patch: Option<Uuid>) -> Option<&InsertBus> {
    if list.is_empty() {
        return None;
    }
    if let Some(c) = cue {
        if let Some(b) = list.iter().find(|b| b.key == BusKey::Cue(c)) {
            return Some(b);
        }
    }
    let p = patch?;
    list.iter()
        .find(|b| b.key == BusKey::Patch(p))
        .map(|b| &**b)
}

/// Audio thread: run cue buses (into their patch bus or the device), then
/// patch buses (into the device).
pub fn rt_finish(list: &BusList, output: &mut [f32], channels: usize, frames: usize) {
    if list.is_empty() || frames > BUS_FRAMES {
        return;
    }
    let to_device = |b: &InsertBus, out: &mut [f32]| {
        let buf = b.rt_buf(frames);
        for f in 0..frames {
            if b.out_l < channels {
                out[f * channels + b.out_l] += buf[f * 2];
            }
            if b.out_r < channels {
                out[f * channels + b.out_r] += buf[f * 2 + 1];
            }
        }
    };
    for b in list.iter().filter(|b| matches!(b.key, BusKey::Cue(_))) {
        // Late or dead helper: the block passes through dry (never silent).
        b.processor.process_block(b.rt_buf(frames), 2);
        let target = b
            .feeds_patch
            .and_then(|p| list.iter().find(|x| x.key == BusKey::Patch(p)));
        match target {
            Some(pb) => {
                let src = b.rt_buf(frames);
                for f in 0..frames {
                    pb.rt_add(f, src[f * 2], src[f * 2 + 1]);
                }
            }
            None => to_device(b, output),
        }
    }
    for b in list.iter().filter(|b| matches!(b.key, BusKey::Patch(_))) {
        b.processor.process_block(b.rt_buf(frames), 2);
        to_device(b, output);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Times(f32);
    impl BlockProcessor for Times {
        fn process_block(&self, buf: &mut [f32], _c: usize) -> bool {
            buf.iter_mut().for_each(|v| *v *= self.0);
            true
        }
    }

    #[test]
    fn cue_bus_feeds_patch_bus_and_patch_bus_reaches_its_channels() {
        let (cue, patch) = (Uuid::new_v4(), Uuid::new_v4());
        let list: BusList = vec![
            Arc::new(InsertBus::new(
                BusKey::Patch(patch),
                Arc::new(Times(3.0)),
                2,
                3,
                None,
            )),
            Arc::new(InsertBus::new(
                BusKey::Cue(cue),
                Arc::new(Times(2.0)),
                0,
                1,
                Some(patch),
            )),
        ];
        for b in &list {
            b.rt_buf(4).fill(0.0);
        }
        // A voice of the cue, and a voice only on the patch.
        let cb = rt_bus_for(&list, Some(cue), Some(patch)).unwrap();
        assert_eq!(cb.key, BusKey::Cue(cue));
        let pb = rt_bus_for(&list, Some(Uuid::new_v4()), Some(patch)).unwrap();
        assert_eq!(pb.key, BusKey::Patch(patch));
        assert!(rt_bus_for(&list, None, None).is_none());
        for f in 0..4 {
            cb.rt_add(f, 0.1, 0.2);
            pb.rt_add(f, 0.01, 0.0);
        }
        let mut out = vec![0.0f32; 4 * 4];
        rt_finish(&list, &mut out, 4, 4);
        // (0.1 × 2 + 0.01) × 3 on ch 2; (0.2 × 2) × 3 on ch 3; nothing on 0/1.
        assert!(
            (out[2] - 0.63).abs() < 1e-6 && (out[3] - 1.2).abs() < 1e-6,
            "{out:?}"
        );
        assert_eq!((out[0], out[1]), (0.0, 0.0));
    }
}
