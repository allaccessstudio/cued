//! Insert buses: plug-in chains on an output patch or on a cue.
//!
//! **Cue effects** sit between the cue and its routing: a voice of a cue with
//! effects mixes its signal (after level and fades, before routing) into the
//! cue's stereo bus, together with how it routes — its crosspoint matrix
//! (which is also where object-audio panning lives) or its channel pair.
//! After all voices the bus runs through its chain and is routed exactly as
//! the voice would have been.
//!
//! **Patch effects** work on the patch's first two device channels after
//! everything has been routed there, in place, so crosspoints, object audio
//! and cue effects all reach them. (Another patch sharing those channels is
//! processed too: it is the same signal.)
//!
//! Buses process every callback, with or without voices, so reverb and delay
//! tails ring out after a cue stops.
//!
//! The audio thread only reads the bus list (wait-free) and writes each bus's
//! own buffers. Old lists are kept alive on the control side until the audio
//! thread has let go, so nothing is freed in the callback.

use std::cell::UnsafeCell;
use std::sync::{Arc, Mutex};

use arc_swap::{ArcSwap, Guard};
use uuid::Uuid;

use crate::engine::voice::LevelMatrix;

/// Most frames one callback mixes through a bus.
pub const BUS_FRAMES: usize = 16_384;

/// Processes one interleaved block in place (wait-free).
pub trait BlockProcessor: Send + Sync {
    /// Process `buf` (`channels` interleaved) in place; `false` = passed dry.
    fn process_block(&self, buf: &mut [f32], channels: usize) -> bool;
}

impl BlockProcessor for super::bus::PluginBus {
    fn process_block(&self, buf: &mut [f32], channels: usize) -> bool {
        self.process(buf, channels)
    }
}

/// What a bus belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BusKey {
    /// An output patch's effects.
    Patch(Uuid),
    /// A cue's effects.
    Cue(Uuid),
}

/// How a cue bus's output is routed this block (set by its voice).
#[derive(Clone, Copy)]
struct Route {
    /// The voice's crosspoints, valid for this callback only; null = pair.
    matrix: *const LevelMatrix,
    out_l: usize,
    out_r: usize,
}

/// One bus.
pub struct InsertBus {
    /// What it belongs to.
    pub key: BusKey,
    /// The chain.
    pub processor: Arc<dyn BlockProcessor>,
    /// Patch buses: the device channels processed. Cue buses: where the
    /// output goes when no voice said otherwise.
    pub out_l: usize,
    /// See `out_l`.
    pub out_r: usize,
    accum: UnsafeCell<Box<[f32]>>,
    route: UnsafeCell<Route>,
}

// `accum` and `route` are only touched by the single audio callback thread.
unsafe impl Sync for InsertBus {}
unsafe impl Send for InsertBus {}

impl InsertBus {
    /// A bus processing through `processor`.
    pub fn new(
        key: BusKey,
        processor: Arc<dyn BlockProcessor>,
        out_l: usize,
        out_r: usize,
    ) -> Self {
        Self {
            key,
            processor,
            out_l,
            out_r,
            accum: UnsafeCell::new(vec![0.0; BUS_FRAMES * 2].into_boxed_slice()),
            route: UnsafeCell::new(Route {
                matrix: std::ptr::null(),
                out_l,
                out_r,
            }),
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

    /// Audio thread: how the voice feeding this cue bus routes. `matrix`
    /// must stay alive until [`rt_finish`] in this same callback.
    #[inline]
    pub fn rt_route(&self, matrix: Option<&LevelMatrix>, out_l: usize, out_r: usize) {
        unsafe {
            *self.route.get() = Route {
                matrix: matrix.map_or(std::ptr::null(), |m| m as *const _),
                out_l,
                out_r,
            };
        }
    }

    #[allow(clippy::mut_from_ref)]
    fn rt_buf(&self, frames: usize) -> &mut [f32] {
        let a = unsafe { &mut *self.accum.get() };
        &mut a[..frames.min(BUS_FRAMES) * 2]
    }

    fn rt_reset_route(&self) {
        self.rt_route(None, self.out_l, self.out_r);
    }
}

type BusList = Vec<Arc<InsertBus>>;

static RETIRED: Mutex<Vec<Arc<BusList>>> = Mutex::new(Vec::new());

/// The buses of one audio device's stream. Each device's callback only ever
/// touches its own buses, so two devices never share a bus.
#[derive(Clone)]
pub struct Scope {
    list: Arc<ArcSwap<BusList>>,
    /// The main output (which also runs the main output's inserts).
    pub main: bool,
}

fn main_list() -> &'static Arc<ArcSwap<BusList>> {
    static L: std::sync::OnceLock<Arc<ArcSwap<BusList>>> = std::sync::OnceLock::new();
    L.get_or_init(|| Arc::new(ArcSwap::from_pointee(Vec::new())))
}

fn device_lists() -> &'static Mutex<std::collections::HashMap<String, Arc<ArcSwap<BusList>>>> {
    static D: std::sync::OnceLock<Mutex<std::collections::HashMap<String, Arc<ArcSwap<BusList>>>>> =
        std::sync::OnceLock::new();
    D.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

impl Scope {
    /// The main output device.
    pub fn main() -> Self {
        Self {
            list: Arc::clone(main_list()),
            main: true,
        }
    }

    /// Another output device (by id), for patches that play there.
    pub fn device(id: &str) -> Self {
        let list = device_lists()
            .lock()
            .map(|mut d| {
                Arc::clone(
                    d.entry(id.to_string())
                        .or_insert_with(|| Arc::new(ArcSwap::from_pointee(Vec::new()))),
                )
            })
            .unwrap_or_else(|_| Arc::new(ArcSwap::from_pointee(Vec::new())));
        Self { list, main: false }
    }

    /// Replace this scope's buses (control side).
    pub fn set(&self, list: BusList) {
        swap_in(&self.list, list);
    }

    /// A scope of its own, connected to nothing (tests).
    pub fn detached() -> Self {
        Self {
            list: Arc::new(ArcSwap::from_pointee(Vec::new())),
            main: false,
        }
    }
}

fn swap_in(list: &ArcSwap<BusList>, new: BusList) {
    let old = list.swap(Arc::new(new));
    if let Ok(mut r) = RETIRED.lock() {
        r.push(old);
        // Free generations the audio thread no longer holds.
        r.retain(|g| Arc::strong_count(g) > 1);
    }
}

/// Replace the main output's bus list (control side).
pub fn set_buses(list: BusList) {
    swap_in(main_list(), list);
}

/// Replace every device's buses: `None` = the main output. Devices left out
/// get none.
pub fn set_all_buses(mut by_device: std::collections::HashMap<Option<String>, BusList>) {
    set_buses(by_device.remove(&None).unwrap_or_default());
    let Ok(mut d) = device_lists().lock() else {
        return;
    };
    for (id, list) in d.iter_mut() {
        swap_in(
            list,
            by_device.remove(&Some(id.clone())).unwrap_or_default(),
        );
    }
    for (id, list) in by_device {
        if let Some(id) = id {
            d.insert(id, Arc::new(ArcSwap::from_pointee(list)));
        }
    }
}

/// The main output's current buses (control side).
pub fn current() -> Arc<BusList> {
    main_list().load_full()
}

/// Audio thread: take this device's list and clear every bus for this block.
pub fn rt_begin(scope: &Scope, frames: usize) -> Guard<Arc<BusList>> {
    let g = scope.list.load();
    for b in g.iter() {
        b.rt_buf(frames).fill(0.0);
        b.rt_reset_route();
    }
    g
}

/// Audio thread: the effects bus of a voice's cue, if it has one.
#[inline]
pub fn rt_bus_for(list: &BusList, cue: Option<Uuid>) -> Option<&InsertBus> {
    let c = cue?;
    list.iter().find(|b| b.key == BusKey::Cue(c)).map(|b| &**b)
}

/// Audio thread: run cue buses and route them like their voices, then run
/// patch buses on their channels in place.
pub fn rt_finish(list: &BusList, output: &mut [f32], channels: usize, frames: usize) {
    if list.is_empty() || frames > BUS_FRAMES {
        return;
    }
    for b in list.iter().filter(|b| matches!(b.key, BusKey::Cue(_))) {
        // Late or dead helper: the block passes through dry (never silent).
        b.processor.process_block(b.rt_buf(frames), 2);
        let route = unsafe { *b.route.get() };
        let buf = b.rt_buf(frames);
        // SAFETY: set this callback by the voice, which the caller still holds.
        match unsafe { route.matrix.as_ref() } {
            Some(m) => {
                let width = m.width.min(channels);
                for f in 0..frames {
                    let (l, r) = (buf[f * 2], buf[f * 2 + 1]);
                    for o in 0..width {
                        output[f * channels + o] += l * m.gains[0][o] + r * m.gains[1][o];
                    }
                }
            }
            None => {
                for f in 0..frames {
                    if route.out_l < channels {
                        output[f * channels + route.out_l] += buf[f * 2];
                    }
                    if route.out_r < channels {
                        output[f * channels + route.out_r] += buf[f * 2 + 1];
                    }
                }
            }
        }
        b.rt_reset_route();
    }
    for b in list.iter().filter(|b| matches!(b.key, BusKey::Patch(_))) {
        if b.out_l >= channels || b.out_r >= channels {
            continue;
        }
        let buf = b.rt_buf(frames);
        for f in 0..frames {
            buf[f * 2] = output[f * channels + b.out_l];
            buf[f * 2 + 1] = if b.out_r == b.out_l {
                0.0
            } else {
                output[f * channels + b.out_r]
            };
        }
        b.processor.process_block(buf, 2);
        for f in 0..frames {
            output[f * channels + b.out_l] = buf[f * 2];
            if b.out_r != b.out_l {
                output[f * channels + b.out_r] = buf[f * 2 + 1];
            }
        }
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
    fn cue_bus_routes_like_its_voice_then_patch_bus_processes_in_place() {
        let (cue, patch) = (Uuid::new_v4(), Uuid::new_v4());
        let list: BusList = vec![
            Arc::new(InsertBus::new(
                BusKey::Patch(patch),
                Arc::new(Times(3.0)),
                2,
                3,
            )),
            Arc::new(InsertBus::new(BusKey::Cue(cue), Arc::new(Times(2.0)), 0, 1)),
        ];
        assert!(rt_bus_for(&list, Some(Uuid::new_v4())).is_none());
        assert!(rt_bus_for(&list, None).is_none());

        // Crosspoints: L → ch 2 at 0.5, R → ch 3 and ch 0.
        let mut gains =
            [[0.0f32; crate::engine::voice::MATRIX_OUTPUTS]; crate::engine::voice::MATRIX_INPUTS];
        gains[0][2] = 0.5;
        gains[1][3] = 1.0;
        gains[1][0] = 1.0;
        let m = LevelMatrix { gains, width: 4 };

        let mut out = vec![0.0f32; 4 * 4];
        let g = &list;
        for b in g {
            b.rt_buf(4).fill(0.0);
            b.rt_reset_route();
        }
        let cb = rt_bus_for(g, Some(cue)).unwrap();
        cb.rt_route(Some(&m), 0, 1);
        for f in 0..4 {
            cb.rt_add(f, 0.1, 0.2);
            // Something else routed straight to the patch's channel 2.
            out[f * 4 + 2] += 0.01;
        }
        rt_finish(g, &mut out, 4, 4);
        // Cue ×2 then crosspoints: ch2 = 0.2×0.5 (+0.01), ch3 = 0.4, ch0 = 0.4.
        // Patch ×3 on ch 2/3 only.
        for f in 0..4 {
            let o = &out[f * 4..f * 4 + 4];
            assert!((o[0] - 0.4).abs() < 1e-6, "{o:?}");
            assert_eq!(o[1], 0.0);
            assert!((o[2] - 0.33).abs() < 1e-6, "{o:?}");
            assert!((o[3] - 1.2).abs() < 1e-6, "{o:?}");
        }
    }

    #[test]
    fn each_device_gets_only_its_own_buses() {
        let (p1, p2) = (Uuid::new_v4(), Uuid::new_v4());
        let dev = format!("test-device-{}", Uuid::new_v4());
        let scope = Scope::device(&dev);
        assert!(!scope.main);
        let mut by: std::collections::HashMap<Option<String>, BusList> = Default::default();
        by.insert(
            Some(dev.clone()),
            vec![Arc::new(InsertBus::new(
                BusKey::Patch(p2),
                Arc::new(Times(1.0)),
                0,
                1,
            ))],
        );
        by.insert(
            None,
            vec![Arc::new(InsertBus::new(
                BusKey::Patch(p1),
                Arc::new(Times(1.0)),
                0,
                1,
            ))],
        );
        set_all_buses(by);
        let keys = |s: &Scope| rt_begin(s, 4).iter().map(|b| b.key).collect::<Vec<_>>();
        assert_eq!(keys(&scope), vec![BusKey::Patch(p2)]);
        // The main list holds p1 (other tests may add their own; only check p2 is absent).
        let main = keys(&Scope::main());
        assert!(main.contains(&BusKey::Patch(p1)) && !main.contains(&BusKey::Patch(p2)));
        // Dropping the device's patch empties its list.
        set_all_buses(Default::default());
        assert!(keys(&scope).is_empty());
    }
}
