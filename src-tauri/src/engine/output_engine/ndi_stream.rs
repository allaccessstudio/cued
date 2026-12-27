//! NDI® sources as mpv streams: a Camera cue whose source is an NDI source
//! plays `cuedndi://<name>`, and this module answers that protocol.
//!
//! Opening the stream connects an [`NdiReceiver`] on a thread of its own;
//! frames become a YUV4MPEG2 (Y4M) stream — the simplest format mpv's
//! demuxer reads with no setup — so the feed goes through the same slot,
//! layering, geometry and fades as any other camera. Only the newest frame
//! is kept: a slow reader skips frames instead of falling behind the live
//! picture. The NDI Runtime is the user's own (see [`super::ndi`]).
//!
//! Colour: NDI sends UYVY, which is copied straight into the stream's 4:2:2
//! planes. A source with alpha arrives as BGRA and is converted with the
//! matrix mpv will assume for that size (BT.709 for HD, BT.601 for SD); its
//! alpha is not carried.

use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use ringbuf::traits::Producer;

use super::ndi::{NdiReceiver, ReceivedAudio, ReceivedFrame};

/// The protocol Camera cues use for NDI sources.
pub const PROTOCOL: &str = "cuedndi";

/// The mpv URL that plays NDI source `name`.
pub fn url_for(name: &str) -> String {
    let mut out = format!("{PROTOCOL}://");
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~ ()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The NDI source name in a `cuedndi://` URL.
pub fn name_from_url(url: &str) -> Option<String> {
    let rest = url.strip_prefix(PROTOCOL)?.strip_prefix("://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(b) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok().filter(|s| !s.is_empty())
}

// ---------------------------------------------------------------------------
// Frames → Y4M
// ---------------------------------------------------------------------------

/// The stream header for frames of `w`×`h` at `rate` (numerator, denominator).
pub fn y4m_header(w: u32, h: u32, rate: (u32, u32)) -> Vec<u8> {
    let (n, d) = if rate.0 == 0 || rate.1 == 0 {
        (30000, 1001)
    } else {
        rate
    };
    format!("YUV4MPEG2 W{w} H{h} F{n}:{d} Ip A1:1 C422\n").into_bytes()
}

/// One Y4M frame (`FRAME` + Y, U, V planes, 4:2:2) of `out_w`×`out_h` from a
/// received frame — scaled to the stream's size (nearest pixel) if the
/// source changed size after the stream began.
pub fn y4m_frame(f: &ReceivedFrame, out_w: u32, out_h: u32) -> Vec<u8> {
    let (ow, oh) = (out_w as usize, out_h as usize);
    let cw = ow / 2;
    let mut out = Vec::with_capacity(6 + ow * oh * 2);
    out.extend_from_slice(b"FRAME\n");
    let y0 = out.len();
    out.resize(y0 + ow * oh + 2 * cw * oh, 0);
    let (yp, rest) = out[y0..].split_at_mut(ow * oh);
    let (up, vp) = rest.split_at_mut(cw * oh);
    let (sw, sh) = (f.width as usize, f.height as usize);
    let hd = f.width >= 1280 || f.height > 576;
    for oy in 0..oh {
        let sy = oy * sh / oh;
        let row = &f.data[sy * f.stride..];
        for ox in 0..ow {
            let sx = ox * sw / ow;
            yp[oy * ow + ox] = if f.uyvy {
                row[(sx / 2) * 4 + 1 + (sx & 1) * 2]
            } else {
                rgb_to_yuv(px(row, sx, f.bgr_order), hd).0
            };
        }
        for cx in 0..cw {
            // The pair this chroma sample covers, in the source.
            let sx = (cx * 2) * sw / ow;
            let (u, v) = if f.uyvy {
                let p = (sx / 2) * 4;
                (row[p], row[p + 2])
            } else {
                let a = rgb_to_yuv(px(row, sx, f.bgr_order), hd);
                let b = rgb_to_yuv(px(row, (sx + 1).min(sw - 1), f.bgr_order), hd);
                (avg(a.1, b.1), avg(a.2, b.2))
            };
            up[oy * cw + cx] = u;
            vp[oy * cw + cx] = v;
        }
    }
    out
}

fn avg(a: u8, b: u8) -> u8 {
    (a as u16 + b as u16).div_ceil(2) as u8
}

fn px(row: &[u8], x: usize, bgr: bool) -> (f32, f32, f32) {
    let p = &row[x * 4..x * 4 + 3];
    if bgr {
        (p[2] as f32, p[1] as f32, p[0] as f32)
    } else {
        (p[0] as f32, p[1] as f32, p[2] as f32)
    }
}

/// Full-range RGB → limited-range Y, Cb, Cr (BT.709 when `hd`, else BT.601).
fn rgb_to_yuv((r, g, b): (f32, f32, f32), hd: bool) -> (u8, u8, u8) {
    let (kr, kb) = if hd { (0.2126, 0.0722) } else { (0.299, 0.114) };
    let kg = 1.0 - kr - kb;
    let y = kr * r + kg * g + kb * b;
    let cb = (b - y) / (2.0 * (1.0 - kb));
    let cr = (r - y) / (2.0 * (1.0 - kr));
    let q = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    (
        q(16.0 + y * 219.0 / 255.0),
        q(128.0 + cb * 224.0 / 255.0),
        q(128.0 + cr * 224.0 / 255.0),
    )
}

// ---------------------------------------------------------------------------
// Sound
// ---------------------------------------------------------------------------

/// Where a source's sound goes: a live feed of the audio engine (stereo,
/// interleaved, at `rate`), filled by the source's receiver.
pub struct AudioSink {
    prod: ringbuf::HeapProd<f32>,
    rate: u32,
    resampler: Resampler,
}

impl AudioSink {
    /// A sink pushing stereo at `rate` Hz into `prod`.
    pub fn new(prod: ringbuf::HeapProd<f32>, rate: u32) -> Self {
        Self {
            prod,
            rate,
            resampler: Resampler::default(),
        }
    }

    fn push(&mut self, a: &ReceivedAudio) {
        let mut out = Vec::with_capacity(
            a.samples * 2 * self.rate as usize / a.sample_rate.max(1) as usize + 4,
        );
        self.resampler.run(a, self.rate, &mut out);
        // A full ring means the engine isn't reading (cue stopping): drop.
        let _ = self.prod.push_slice(&out);
    }
}

/// Sinks waiting for their source's receiver, by source name. A Camera cue
/// puts one here before its picture is shown; the receiver that opens for
/// that name takes it.
static SINKS: Mutex<Vec<(String, AudioSink)>> = Mutex::new(Vec::new());

/// Send the sound of NDI source `name` to `sink` (the next receiver for it
/// takes it; an older waiting sink for the same name is replaced).
pub fn attach_audio(name: &str, sink: AudioSink) {
    if let Ok(mut sinks) = SINKS.lock() {
        sinks.retain(|(n, _)| n != name);
        sinks.push((name.to_string(), sink));
    }
}

fn take_audio(name: &str) -> Option<AudioSink> {
    let mut sinks = SINKS.lock().ok()?;
    let i = sinks.iter().position(|(n, _)| n == name)?;
    Some(sinks.remove(i).1)
}

/// Linear-interpolating resampler to stereo, continuous across blocks.
#[derive(Default)]
struct Resampler {
    /// Position of the next output sample, in input samples from the start
    /// of the current block (may be negative: between the previous block's
    /// last sample and this one's first).
    phase: f64,
    /// The previous block's last frame (L, R).
    prev: [f32; 2],
}

impl Resampler {
    fn run(&mut self, a: &ReceivedAudio, out_rate: u32, out: &mut Vec<f32>) {
        let frame = |i: usize| -> [f32; 2] {
            // Mono: both sides; more than two channels: the first two.
            let l = a.sample(0, i);
            let r = if a.channels > 1 { a.sample(1, i) } else { l };
            [l, r]
        };
        if a.sample_rate == out_rate {
            for i in 0..a.samples {
                out.extend_from_slice(&frame(i));
            }
            self.prev = frame(a.samples.saturating_sub(1));
            self.phase = 0.0;
            return;
        }
        let step = a.sample_rate as f64 / out_rate.max(1) as f64;
        let n = a.samples as f64;
        let mut t = self.phase;
        while t < n - 1.0 + 1e-9 {
            let (i0, frac) = (t.floor(), (t - t.floor()) as f32);
            let a0 = if i0 < 0.0 {
                self.prev
            } else {
                frame(i0 as usize)
            };
            let a1 = frame((i0 + 1.0).max(0.0) as usize);
            out.push(a0[0] + (a1[0] - a0[0]) * frac);
            out.push(a0[1] + (a1[1] - a0[1]) * frac);
            t += step;
        }
        self.prev = frame(a.samples.saturating_sub(1));
        // Next block: index 0 there is `n` here; -1 there is our last sample.
        self.phase = t - n;
    }
}

// ---------------------------------------------------------------------------
// The live feed
// ---------------------------------------------------------------------------

/// After this long with no frame, say the source is gone. With a libmpv that
/// can cancel a waiting read (client API ≥ 1.106, every current one) the
/// stream keeps waiting — the last picture stays up and NDI reconnects by
/// itself when the source comes back; an older libmpv couldn't stop a
/// waiting stream, so there it ends.
const LOST_AFTER: Duration = Duration::from_secs(10);

struct FeedState {
    /// Stream size and rate, from the first frame.
    format: Option<(u32, u32, (u32, u32))>,
    /// The newest frame not yet handed to mpv.
    latest: Option<Vec<u8>>,
    last_frame: Instant,
    error: Option<String>,
}

/// Frames from one receiver thread, newest only.
struct Feed {
    state: Mutex<FeedState>,
    ready: Condvar,
    stop: AtomicBool,
}

impl Feed {
    fn start(name: String) -> Arc<Feed> {
        let feed = Arc::new(Feed {
            state: Mutex::new(FeedState {
                format: None,
                latest: None,
                last_frame: Instant::now(),
                error: None,
            }),
            ready: Condvar::new(),
            stop: AtomicBool::new(false),
        });
        let f = Arc::clone(&feed);
        let spawned = std::thread::Builder::new()
            .name("cued-ndi-recv".into())
            .spawn(move || f.run(&name));
        if let Err(e) = spawned {
            feed.fail(format!("could not start the NDI receiver: {e}"));
        }
        feed
    }

    fn fail(&self, msg: String) {
        log::warn!("[ndi] {msg}");
        if let Ok(mut st) = self.state.lock() {
            st.error = Some(msg);
        }
        self.ready.notify_all();
    }

    fn run(&self, name: &str) {
        let mut recv = match NdiReceiver::connect(name) {
            Ok(r) => r,
            Err(e) => return self.fail(format!("{e:#}")),
        };
        log::info!("[ndi] receiving \"{name}\"");
        let mut sink: Option<AudioSink> = None;
        while !self.stop.load(Ordering::Relaxed) {
            if sink.is_none() {
                sink = take_audio(name);
                if sink.is_some() {
                    log::info!("[ndi] playing the sound of \"{name}\"");
                }
            }
            let format = self.state.lock().ok().and_then(|s| s.format);
            let has_sink = sink.is_some();
            let mut on_audio = |a: &ReceivedAudio| {
                if let Some(s) = sink.as_mut() {
                    s.push(a);
                }
            };
            let audio: Option<&mut dyn FnMut(&ReceivedAudio)> =
                if has_sink { Some(&mut on_audio) } else { None };
            let got = recv.next(100, audio, |frame| {
                let (w, h, _) =
                    format.unwrap_or((frame.width & !1, frame.height, frame.frame_rate));
                let bytes = y4m_frame(frame, w.max(2), h.max(1));
                if let Ok(mut st) = self.state.lock() {
                    st.format
                        .get_or_insert((w.max(2), h.max(1), frame.frame_rate));
                    st.latest = Some(bytes);
                    st.last_frame = Instant::now();
                }
                self.ready.notify_all();
            });
            if let Err(e) = got {
                return self.fail(format!("\"{name}\": {e:#}"));
            }
        }
        log::info!("[ndi] stopped receiving \"{name}\"");
    }
}

/// One open `cuedndi://` stream (the cookie mpv hands back).
struct Reader {
    feed: Arc<Feed>,
    /// Bytes waiting to be read, and how far mpv has read them.
    pending: Vec<u8>,
    pos: usize,
    header_sent: bool,
    cancelled: Arc<AtomicBool>,
    /// "No picture" was logged for the current gap.
    warned_lost: bool,
}

impl Reader {
    /// Fill `pending` with the next thing to read; `false` = end of stream.
    fn refill(&mut self) -> bool {
        let Ok(mut st) = self.feed.state.lock() else {
            return false;
        };
        loop {
            if self.cancelled.load(Ordering::Relaxed) || st.error.is_some() {
                return false;
            }
            if !self.header_sent {
                if let (Some((w, h, rate)), Some(_)) = (st.format, st.latest.as_ref()) {
                    self.pending = y4m_header(w, h, rate);
                    self.pos = 0;
                    self.header_sent = true;
                    return true;
                }
            } else if let Some(frame) = st.latest.take() {
                if self.warned_lost {
                    log::info!("[ndi] the picture is back");
                    self.warned_lost = false;
                }
                self.pending = frame;
                self.pos = 0;
                return true;
            }
            if st.last_frame.elapsed() > LOST_AFTER {
                if !HAS_CANCEL.load(Ordering::Relaxed) {
                    log::warn!(
                        "[ndi] no picture for {} s — the source is gone",
                        LOST_AFTER.as_secs()
                    );
                    return false;
                }
                if !self.warned_lost {
                    log::warn!(
                        "[ndi] no picture for {} s — holding the last frame until the source is back",
                        LOST_AFTER.as_secs()
                    );
                    self.warned_lost = true;
                }
            }
            st = match self.feed.ready.wait_timeout(st, Duration::from_millis(50)) {
                Ok((g, _)) => g,
                Err(_) => return false,
            };
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.feed.stop.store(true, Ordering::Relaxed);
    }
}

unsafe extern "C" fn read_fn(cookie: *mut c_void, buf: *mut c_char, nbytes: u64) -> i64 {
    // SAFETY: `cookie` is the Box<Reader> made in `open_fn`, alive until
    // `close_fn`; mpv calls read from one thread at a time.
    let r = &mut *(cookie as *mut Reader);
    if r.pos >= r.pending.len() && !r.refill() {
        return 0;
    }
    let n = (r.pending.len() - r.pos).min(nbytes as usize);
    std::ptr::copy_nonoverlapping(r.pending.as_ptr().add(r.pos), buf as *mut u8, n);
    r.pos += n;
    n as i64
}

unsafe extern "C" fn close_fn(cookie: *mut c_void) {
    drop(Box::from_raw(cookie as *mut Reader));
}

unsafe extern "C" fn cancel_fn(cookie: *mut c_void) {
    // SAFETY: called while the stream is open (possibly from another thread):
    // only the shared flag is touched.
    let r = &*(cookie as *const Reader);
    r.cancelled.store(true, Ordering::Relaxed);
    r.feed.ready.notify_all();
}

/// `mpv_stream_cb_info` up to `close_fn` — what every libmpv with stream
/// callbacks has. `cancel_fn` follows it from client API 1.106.
#[repr(C)]
struct StreamCbInfo {
    cookie: *mut c_void,
    read_fn: Option<unsafe extern "C" fn(*mut c_void, *mut c_char, u64) -> i64>,
    seek_fn: Option<unsafe extern "C" fn(*mut c_void, i64) -> i64>,
    size_fn: Option<unsafe extern "C" fn(*mut c_void) -> i64>,
    close_fn: Option<unsafe extern "C" fn(*mut c_void)>,
}

type CancelFn = Option<unsafe extern "C" fn(*mut c_void)>;

/// libmpv's client API version, for whether `cancel_fn` may be written.
static HAS_CANCEL: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn open_fn(_user: *mut c_void, uri: *mut c_char, info: *mut c_void) -> i32 {
    /// `MPV_ERROR_LOADING_FAILED`.
    const LOADING_FAILED: i32 = -13;
    let uri = CStr::from_ptr(uri).to_string_lossy();
    let Some(name) = name_from_url(&uri) else {
        return LOADING_FAILED;
    };
    let reader = Box::new(Reader {
        feed: Feed::start(name),
        pending: Vec::new(),
        pos: 0,
        header_sent: false,
        cancelled: Arc::new(AtomicBool::new(false)),
        warned_lost: false,
    });
    let info = info as *mut StreamCbInfo;
    (*info).cookie = Box::into_raw(reader) as *mut c_void;
    (*info).read_fn = Some(read_fn);
    (*info).seek_fn = None;
    (*info).size_fn = None;
    (*info).close_fn = Some(close_fn);
    if HAS_CANCEL.load(Ordering::Relaxed) {
        // SAFETY: client API ≥ 1.106 — the struct has `cancel_fn` here.
        let cancel = (info as *mut u8).add(std::mem::size_of::<StreamCbInfo>()) as *mut CancelFn;
        *cancel = Some(cancel_fn);
    }
    0
}

/// Let mpv handle `ctx` play `cuedndi://` URLs. No-op when the libmpv is too
/// old for stream callbacks.
///
/// # Safety
/// `ctx` must be a live `mpv_handle` from `lib`.
pub unsafe fn register(lib: &crate::engine::mpv_sys::MpvLib, ctx: *mut c_void) {
    let Some(add) = lib.mpv_stream_cb_add_ro else {
        return;
    };
    // `c_ulong` is 32-bit on Windows, 64-bit elsewhere.
    #[allow(clippy::useless_conversion)]
    let api = u64::from(unsafe { (lib.mpv_client_api_version)() });
    HAS_CANCEL.store(api >= (1 << 16 | 106), Ordering::Relaxed);
    let proto = std::ffi::CString::new(PROTOCOL).unwrap_or_default();
    let ret = unsafe { add(ctx, proto.as_ptr(), std::ptr::null_mut(), open_fn) };
    if ret < 0 {
        log::warn!("[ndi] could not register the NDI stream with mpv ({ret})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uyvy(w: u32, h: u32) -> Vec<u8> {
        // Pair p on row y: U = 10+p, Y0 = 100+y, V = 200-p, Y1 = 150+y.
        let mut v = Vec::new();
        for y in 0..h {
            for p in 0..w / 2 {
                v.extend_from_slice(&[10 + p as u8, 100 + y as u8, 200 - p as u8, 150 + y as u8]);
            }
        }
        v
    }

    fn tone(rate: u32, ch: usize, n: usize, start: usize) -> (Vec<f32>, ReceivedAudio<'static>) {
        // Channel c, sample i = (start + i) * (c + 1) / 1000 — a ramp.
        let data: Vec<f32> = (0..ch)
            .flat_map(|c| (0..n).map(move |i| ((start + i) * (c + 1)) as f32 / 1000.0))
            .collect();
        let leaked: &'static [f32] = Box::leak(data.clone().into_boxed_slice());
        (
            data,
            ReceivedAudio {
                sample_rate: rate,
                channels: ch,
                samples: n,
                channel_stride: n,
                data: leaked,
            },
        )
    }

    #[test]
    fn sound_at_the_same_rate_is_interleaved_as_is() {
        let (_, a) = tone(48_000, 2, 4, 0);
        let mut out = Vec::new();
        Resampler::default().run(&a, 48_000, &mut out);
        assert_eq!(
            out,
            vec![0.0, 0.0, 0.001, 0.002, 0.002, 0.004, 0.003, 0.006]
        );
        let (_, mono) = tone(48_000, 1, 2, 5);
        let mut out = Vec::new();
        Resampler::default().run(&mono, 48_000, &mut out);
        assert_eq!(out, vec![0.005, 0.005, 0.006, 0.006], "mono on both sides");
    }

    #[test]
    fn resampling_is_continuous_across_blocks() {
        // 44.1 kHz ramp → 48 kHz: every output is on the same straight line,
        // block boundaries included.
        let mut r = Resampler::default();
        let mut out = Vec::new();
        for b in 0..4 {
            let (_, a) = tone(44_100, 2, 441, b * 441);
            r.run(&a, 48_000, &mut out);
        }
        let left: Vec<f32> = out.iter().step_by(2).copied().collect();
        let step = 44_100.0 / 48_000.0 / 1000.0;
        for (i, w) in left.windows(2).enumerate() {
            assert!(
                ((w[1] - w[0]) as f64 - step).abs() < 1e-5,
                "jump at {i}: {:?}",
                w
            );
        }
        let expect = (4.0 * 441.0 - 1.0) * 48_000.0 / 44_100.0;
        assert!(
            (left.len() as f64 - expect).abs() < 2.0,
            "{} frames",
            left.len()
        );
    }

    #[test]
    fn names_survive_the_url() {
        for n in ["STUDIO-PC (OBS)", "Mac mini (Cam 1/2) é", "a%b"] {
            let u = url_for(n);
            assert!(u.starts_with("cuedndi://"));
            assert!(!u[10..].contains('/') && !u.contains(','), "{u}");
            assert_eq!(name_from_url(&u).as_deref(), Some(n));
        }
        assert_eq!(name_from_url("cuedndi://"), None);
        assert_eq!(name_from_url("http://x"), None);
    }

    #[test]
    fn uyvy_goes_straight_into_the_planes() {
        let data = uyvy(4, 2);
        let f = ReceivedFrame {
            width: 4,
            height: 2,
            uyvy: true,
            bgr_order: false,
            stride: 8,
            data: &data,
            frame_rate: (25, 1),
        };
        let out = y4m_frame(&f, 4, 2);
        assert_eq!(&out[..6], b"FRAME\n");
        let p = &out[6..];
        assert_eq!(&p[..8], &[100, 150, 100, 150, 101, 151, 101, 151], "Y");
        assert_eq!(&p[8..12], &[10, 11, 10, 11], "U");
        assert_eq!(&p[12..16], &[200, 199, 200, 199], "V");
        assert_eq!(p.len(), 16);
        assert_eq!(
            y4m_header(4, 2, (25, 1)),
            b"YUV4MPEG2 W4 H2 F25:1 Ip A1:1 C422\n"
        );
        assert!(String::from_utf8(y4m_header(4, 2, (0, 0)))
            .unwrap()
            .contains("F30000:1001"));
    }

    #[test]
    fn a_resized_source_is_scaled_to_the_stream() {
        let data = uyvy(8, 4);
        let f = ReceivedFrame {
            width: 8,
            height: 4,
            uyvy: true,
            bgr_order: false,
            stride: 16,
            data: &data,
            frame_rate: (25, 1),
        };
        let out = y4m_frame(&f, 4, 2);
        assert_eq!(out.len(), 6 + 4 * 2 * 2);
        // Row 1 of the stream is row 2 of the source.
        assert_eq!(out[6 + 4], 102);
    }

    #[test]
    fn bgra_is_converted_for_the_size_mpv_assumes() {
        // White, black, pure red (BGRA).
        let data = [
            255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 255, 255, 0, 0, 255, 255,
        ];
        let f = ReceivedFrame {
            width: 4,
            height: 1,
            uyvy: false,
            bgr_order: true,
            stride: 16,
            data: &data,
            frame_rate: (25, 1),
        };
        let out = y4m_frame(&f, 4, 1);
        let p = &out[6..];
        assert_eq!(
            &p[..2],
            &[235, 16],
            "white and black at the limited-range ends"
        );
        // SD (BT.601) red: Y 81, Cr 240.
        assert_eq!(p[2], 81);
        assert_eq!(p[4 + 1], 90, "Cb of red");
        assert_eq!(p[6 + 1], 240, "Cr of red");
        assert_eq!(
            rgb_to_yuv((255.0, 0.0, 0.0), true).0,
            63,
            "HD red is BT.709"
        );
    }
}
