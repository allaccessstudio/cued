//! NDI® output, through the NDI Runtime the user installs themselves.
//!
//! Cued ships no NDI code or binaries. When the free NDI Runtime (or NDI
//! Tools, which include it) is installed, Cued loads it at run time — the
//! mechanism NDI documents for open-source projects — and sends shared
//! outputs as NDI sources alongside Spout / Syphon. Without the runtime,
//! nothing changes.
//!
//! The few declarations below follow the NDI SDK's public C API (whose
//! headers NDI licenses under MIT); they are written here rather than copied.
//!
//! NDI® is a registered trademark of Vizrt NDI AB.

use std::ffi::{c_char, c_int, c_void, CString};
use std::path::PathBuf;
use std::sync::OnceLock;

use anyhow::{anyhow, Result};

use super::video_tap::FrameSink;

/// `NDIlib_send_create_t`.
#[repr(C)]
struct SendCreate {
    p_ndi_name: *const c_char,
    p_groups: *const c_char,
    clock_video: bool,
    clock_audio: bool,
}

/// `NDIlib_video_frame_v2_t`.
#[repr(C)]
struct VideoFrameV2 {
    xres: c_int,
    yres: c_int,
    four_cc: u32,
    frame_rate_n: c_int,
    frame_rate_d: c_int,
    picture_aspect_ratio: f32,
    frame_format_type: c_int,
    timecode: i64,
    p_data: *mut u8,
    line_stride_in_bytes: c_int,
    p_metadata: *const c_char,
    timestamp: i64,
}

/// `NDIlib_audio_frame_v2_t`: planar 32-bit float.
#[repr(C)]
struct AudioFrameV2 {
    sample_rate: c_int,
    no_channels: c_int,
    no_samples: c_int,
    timecode: i64,
    p_data: *mut f32,
    channel_stride_in_bytes: c_int,
    p_metadata: *const c_char,
    timestamp: i64,
}

const fn fourcc(a: u8, b: u8, c: u8, d: u8) -> u32 {
    a as u32 | (b as u32) << 8 | (c as u32) << 16 | (d as u32) << 24
}
const FOURCC_RGBA: u32 = fourcc(b'R', b'G', b'B', b'A');
const FOURCC_BGRA: u32 = fourcc(b'B', b'G', b'R', b'A');
/// `NDIlib_frame_format_type_progressive`.
const PROGRESSIVE: c_int = 1;
/// `NDIlib_send_timecode_synthesize`.
const TIMECODE_SYNTHESIZE: i64 = i64::MAX;

/// `NDIlib_source_t`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Source {
    p_ndi_name: *const c_char,
    p_url_address: *const c_char,
}

/// `NDIlib_find_create_t`.
#[repr(C)]
struct FindCreate {
    show_local_sources: bool,
    p_groups: *const c_char,
    p_extra_ips: *const c_char,
}

/// `NDIlib_recv_create_v3_t`.
#[repr(C)]
struct RecvCreate {
    source_to_connect_to: Source,
    color_format: c_int,
    bandwidth: c_int,
    allow_video_fields: bool,
    p_ndi_recv_name: *const c_char,
}

/// `NDIlib_recv_color_format_UYVY_BGRA`: UYVY, or BGRA when the source has
/// alpha.
const RECV_UYVY_BGRA: c_int = 1;
/// `NDIlib_recv_bandwidth_highest`.
const BANDWIDTH_HIGHEST: c_int = 100;
/// `NDIlib_frame_type_video` / `_error`.
const FRAME_VIDEO: c_int = 1;
const FRAME_AUDIO: c_int = 2;
const FRAME_ERROR: c_int = 4;
const FOURCC_UYVY: u32 = fourcc(b'U', b'Y', b'V', b'Y');
const FOURCC_BGRX: u32 = fourcc(b'B', b'G', b'R', b'X');
const FOURCC_RGBX: u32 = fourcc(b'R', b'G', b'B', b'X');

type FindCreateFn = unsafe extern "C" fn(*const FindCreate) -> *mut c_void;
type FindWait = unsafe extern "C" fn(*mut c_void, u32) -> bool;
type FindSources = unsafe extern "C" fn(*mut c_void, *mut u32) -> *const Source;
type FindDestroy = unsafe extern "C" fn(*mut c_void);
type RecvCreateFn = unsafe extern "C" fn(*const RecvCreate) -> *mut c_void;
type RecvCapture = unsafe extern "C" fn(
    *mut c_void,
    *mut VideoFrameV2,
    *mut AudioFrameV2,
    *mut c_void,
    u32,
) -> c_int;
type RecvFreeVideo = unsafe extern "C" fn(*mut c_void, *const VideoFrameV2);
type RecvFreeAudio = unsafe extern "C" fn(*mut c_void, *const AudioFrameV2);
type RecvDestroy = unsafe extern "C" fn(*mut c_void);

/// The runtime's finding and receiving entry points (every NDI 5 / 6 runtime
/// has them; optional so a stripped-down runtime still sends).
struct RecvApi {
    find_create: FindCreateFn,
    find_wait: FindWait,
    find_sources: FindSources,
    find_destroy: FindDestroy,
    recv_create: RecvCreateFn,
    recv_capture: RecvCapture,
    recv_free_video: RecvFreeVideo,
    recv_free_audio: RecvFreeAudio,
    recv_destroy: RecvDestroy,
}

type Initialize = unsafe extern "C" fn() -> bool;
type SendCreateFn = unsafe extern "C" fn(*const SendCreate) -> *mut c_void;
type SendVideo = unsafe extern "C" fn(*mut c_void, *const VideoFrameV2);
type SendDestroy = unsafe extern "C" fn(*mut c_void);
type Version = unsafe extern "C" fn() -> *const c_char;

/// The loaded runtime.
struct Runtime {
    _lib: libloading::Library,
    send_create: SendCreateFn,
    send_video: SendVideo,
    send_destroy: SendDestroy,
    recv: Option<RecvApi>,
    version: String,
    path: PathBuf,
}

// The function pointers are plain C entry points, callable from any thread.
unsafe impl Send for Runtime {}
unsafe impl Sync for Runtime {}

/// Where the runtime may be, most specific first.
fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    // Tests and unusual installs.
    if let Some(p) = std::env::var_os("CUED_NDI_LIBRARY") {
        out.push(PathBuf::from(p));
    }
    #[cfg(windows)]
    let names: &[&str] = &["Processing.NDI.Lib.x64.dll"];
    #[cfg(target_os = "macos")]
    let names: &[&str] = &["libndi.dylib"];
    #[cfg(all(unix, not(target_os = "macos")))]
    let names: &[&str] = &["libndi.so.6", "libndi.so.5", "libndi.so"];
    // The installers set these to the runtime's folder.
    for var in ["NDI_RUNTIME_DIR_V6", "NDI_RUNTIME_DIR_V5"] {
        if let Some(dir) = std::env::var_os(var) {
            for n in names {
                out.push(PathBuf::from(&dir).join(n));
            }
        }
    }
    #[cfg(target_os = "macos")]
    for dir in [
        "/usr/local/lib",
        "/Library/NDI SDK for Apple/lib/macOS",
        "/Library/NDI Advanced SDK for Apple/lib/macOS",
    ] {
        out.push(PathBuf::from(dir).join("libndi.dylib"));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    for dir in [
        "/usr/lib",
        "/usr/local/lib",
        "/usr/lib/x86_64-linux-gnu",
        "/usr/lib/aarch64-linux-gnu",
    ] {
        for n in names {
            out.push(PathBuf::from(dir).join(n));
        }
    }
    // Finally the system's own search (PATH / LD_LIBRARY_PATH …).
    for n in names {
        out.push(PathBuf::from(n));
    }
    out
}

fn load(path: PathBuf) -> Result<Runtime> {
    // SAFETY: loading the NDI runtime runs its initialisers; it is a library
    // the user installed for exactly this purpose.
    let lib = unsafe { libloading::Library::new(&path) }?;
    unsafe {
        let init: Initialize = *lib.get(b"NDIlib_initialize\0")?;
        let send_create: SendCreateFn = *lib.get(b"NDIlib_send_create\0")?;
        let send_video: SendVideo = *lib.get(b"NDIlib_send_send_video_v2\0")?;
        let send_destroy: SendDestroy = *lib.get(b"NDIlib_send_destroy\0")?;
        let version = lib
            .get::<Version>(b"NDIlib_version\0")
            .ok()
            .and_then(|f| {
                let p = f();
                (!p.is_null()).then(|| std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        if !init() {
            return Err(anyhow!("the NDI runtime does not support this CPU"));
        }
        let recv = (|| -> Result<RecvApi> {
            Ok(RecvApi {
                find_create: *lib.get(b"NDIlib_find_create_v2\0")?,
                find_wait: *lib.get(b"NDIlib_find_wait_for_sources\0")?,
                find_sources: *lib.get(b"NDIlib_find_get_current_sources\0")?,
                find_destroy: *lib.get(b"NDIlib_find_destroy\0")?,
                recv_create: *lib.get(b"NDIlib_recv_create_v3\0")?,
                recv_capture: *lib.get(b"NDIlib_recv_capture_v2\0")?,
                recv_free_video: *lib.get(b"NDIlib_recv_free_video_v2\0")?,
                recv_free_audio: *lib.get(b"NDIlib_recv_free_audio_v2\0")?,
                recv_destroy: *lib.get(b"NDIlib_recv_destroy\0")?,
            })
        })()
        .map_err(|e| log::warn!("[ndi] receiving unavailable in this runtime: {e}"))
        .ok();
        Ok(Runtime {
            _lib: lib,
            send_create,
            send_video,
            send_destroy,
            recv,
            version,
            path,
        })
    }
}

fn runtime() -> Option<&'static Runtime> {
    static RT: OnceLock<Option<Runtime>> = OnceLock::new();
    RT.get_or_init(|| {
        for p in candidates() {
            match load(p.clone()) {
                Ok(rt) => {
                    log::info!("[ndi] using {} ({})", p.display(), rt.version);
                    return Some(rt);
                }
                Err(e) => log::debug!("[ndi] {}: {e}", p.display()),
            }
        }
        None
    })
    .as_ref()
}

/// The installed NDI runtime's version, if there is one.
pub fn runtime_version() -> Option<String> {
    runtime().map(|r| {
        if r.version.is_empty() {
            r.path.display().to_string()
        } else {
            r.version.clone()
        }
    })
}

/// Where to get the free NDI runtime for this system.
pub fn runtime_download_url() -> &'static str {
    if cfg!(target_os = "macos") {
        "https://ndi.link/NDIRedistV6Apple"
    } else if cfg!(windows) {
        "https://ndi.link/NDIRedistV6"
    } else {
        "https://ndi.video/for-developers/ndi-sdk/download/"
    }
}

/// One NDI source.
pub struct NdiSender {
    rt: &'static Runtime,
    instance: *mut c_void,
    name: String,
    bgra: bool,
}

// The NDI sender is used from the render thread only, but may be created on
// another; NDI senders are not tied to a thread.
unsafe impl Send for NdiSender {}

impl NdiSender {
    /// Announce an NDI source called `name`. `bgra`: frames come in BGRA
    /// order (otherwise RGBA).
    pub fn new(name: &str, bgra: bool) -> Result<Self> {
        let rt = runtime().ok_or_else(|| anyhow!("the NDI Runtime is not installed"))?;
        let c_name = CString::new(name.replace('\0', ""))?;
        let desc = SendCreate {
            p_ndi_name: c_name.as_ptr(),
            p_groups: std::ptr::null(),
            // The render loop already paces frames; don't block it.
            clock_video: false,
            clock_audio: false,
        };
        let instance = unsafe { (rt.send_create)(&desc) };
        if instance.is_null() {
            return Err(anyhow!("NDI could not create the source \"{name}\""));
        }
        Ok(Self {
            rt,
            instance,
            name: name.to_string(),
            bgra,
        })
    }
}

impl FrameSink for NdiSender {
    fn send(&mut self, w: u32, h: u32, px: &[u8]) -> Result<()> {
        if px.len() < w as usize * h as usize * 4 {
            return Err(anyhow!("short frame"));
        }
        let frame = VideoFrameV2 {
            xres: w as c_int,
            yres: h as c_int,
            four_cc: if self.bgra { FOURCC_BGRA } else { FOURCC_RGBA },
            // Nominal; frames go out as the output renders them.
            frame_rate_n: 60,
            frame_rate_d: 1,
            picture_aspect_ratio: 0.0,
            frame_format_type: PROGRESSIVE,
            timecode: TIMECODE_SYNTHESIZE,
            p_data: px.as_ptr() as *mut u8,
            line_stride_in_bytes: (w * 4) as c_int,
            p_metadata: std::ptr::null(),
            timestamp: 0,
        };
        // Synchronous send: NDI has copied (or sent) the frame on return.
        unsafe { (self.rt.send_video)(self.instance, &frame) };
        Ok(())
    }

    fn describe(&self) -> String {
        format!("NDI source \"{}\"", self.name)
    }

    fn wants_bgra(&self) -> bool {
        self.bgra
    }
}

impl Drop for NdiSender {
    fn drop(&mut self) {
        unsafe { (self.rt.send_destroy)(self.instance) };
    }
}

// ---------------------------------------------------------------------------
// Receiving
// ---------------------------------------------------------------------------

/// The NDI sources on the network, by name ("MACHINE (Source)"), found
/// within `wait_ms`.
pub fn list_sources(wait_ms: u32) -> Result<Vec<String>> {
    let rt = runtime().ok_or_else(|| anyhow!("the NDI Runtime is not installed"))?;
    let api = rt
        .recv
        .as_ref()
        .ok_or_else(|| anyhow!("this NDI Runtime can't receive"))?;
    let desc = FindCreate {
        show_local_sources: true,
        p_groups: std::ptr::null(),
        p_extra_ips: std::ptr::null(),
    };
    let find = unsafe { (api.find_create)(&desc) };
    if find.is_null() {
        return Err(anyhow!("NDI could not start looking for sources"));
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(wait_ms as u64);
    let mut names = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        // Wakes when the list changes; keep listening until the time is up so
        // slower machines are found too.
        unsafe { (api.find_wait)(find, left.as_millis().min(u32::MAX as u128) as u32) };
        let mut n = 0u32;
        let list = unsafe { (api.find_sources)(find, &mut n) };
        names.clear();
        for i in 0..n as usize {
            // SAFETY: the runtime returns `n` sources, valid until the next
            // call on `find`.
            let s = unsafe { *list.add(i) };
            if !s.p_ndi_name.is_null() {
                names.push(
                    unsafe { std::ffi::CStr::from_ptr(s.p_ndi_name) }
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
        if left.is_zero() {
            break;
        }
    }
    unsafe { (api.find_destroy)(find) };
    names.sort();
    names.dedup();
    Ok(names)
}

/// One received video frame, in the receiver's own buffer (valid until
/// dropped).
pub struct ReceivedFrame<'a> {
    pub width: u32,
    pub height: u32,
    /// `true`: packed UYVY 4:2:2; `false`: 4 bytes a pixel, `bgr` order
    /// given by [`Self::bgr_order`].
    pub uyvy: bool,
    /// For 4-byte frames: B, G, R order (else R, G, B).
    pub bgr_order: bool,
    pub stride: usize,
    pub data: &'a [u8],
    pub frame_rate: (u32, u32),
}

/// One received block of sound: `channels` planes of `samples` floats.
pub struct ReceivedAudio<'a> {
    pub sample_rate: u32,
    pub channels: usize,
    pub samples: usize,
    /// Floats between the starts of two channels' planes.
    pub channel_stride: usize,
    pub data: &'a [f32],
}

impl ReceivedAudio<'_> {
    /// Sample `i` of channel `ch` (silence past the end).
    pub fn sample(&self, ch: usize, i: usize) -> f32 {
        self.data
            .get(ch * self.channel_stride + i)
            .copied()
            .unwrap_or(0.0)
    }
}

/// A connection to one NDI source.
pub struct NdiReceiver {
    api: &'static RecvApi,
    instance: *mut c_void,
}

// NDI receivers are not tied to a thread.
unsafe impl Send for NdiReceiver {}

impl NdiReceiver {
    /// Connect to the source called `name` (as [`list_sources`] gives it).
    pub fn connect(name: &str) -> Result<Self> {
        let rt = runtime().ok_or_else(|| anyhow!("the NDI Runtime is not installed"))?;
        let api = rt
            .recv
            .as_ref()
            .ok_or_else(|| anyhow!("this NDI Runtime can't receive"))?;
        let c_name = CString::new(name.replace('\0', ""))?;
        let recv_name = CString::new("Cued")?;
        let desc = RecvCreate {
            // By name: the runtime finds it on the network.
            source_to_connect_to: Source {
                p_ndi_name: c_name.as_ptr(),
                p_url_address: std::ptr::null(),
            },
            color_format: RECV_UYVY_BGRA,
            bandwidth: BANDWIDTH_HIGHEST,
            allow_video_fields: false,
            p_ndi_recv_name: recv_name.as_ptr(),
        };
        // The runtime copies the strings it needs.
        let instance = unsafe { (api.recv_create)(&desc) };
        if instance.is_null() {
            return Err(anyhow!("NDI could not receive \"{name}\""));
        }
        Ok(Self { api, instance })
    }

    /// Wait up to `timeout_ms` for the next video frame and hand it to `f`.
    /// `Ok(false)`: nothing arrived in time. Audio and metadata are dropped.
    pub fn next_video(&mut self, timeout_ms: u32, f: impl FnOnce(&ReceivedFrame)) -> Result<bool> {
        self.next(timeout_ms, None, f)
    }

    /// Like [`Self::next_video`], and sound goes to `on_audio` when given
    /// (otherwise the runtime drops it). `Ok(true)`: a picture arrived.
    pub fn next(
        &mut self,
        timeout_ms: u32,
        on_audio: Option<&mut dyn FnMut(&ReceivedAudio)>,
        f: impl FnOnce(&ReceivedFrame),
    ) -> Result<bool> {
        let mut frame: VideoFrameV2 = unsafe { std::mem::zeroed() };
        let mut audio: AudioFrameV2 = unsafe { std::mem::zeroed() };
        let want_audio = on_audio.is_some();
        let kind = unsafe {
            (self.api.recv_capture)(
                self.instance,
                &mut frame,
                if want_audio {
                    &mut audio
                } else {
                    std::ptr::null_mut()
                },
                std::ptr::null_mut(),
                timeout_ms,
            )
        };
        match kind {
            FRAME_VIDEO => {}
            FRAME_AUDIO => {
                let (ch, n) = (
                    audio.no_channels.max(0) as usize,
                    audio.no_samples.max(0) as usize,
                );
                let stride = (audio.channel_stride_in_bytes.max(0) as usize) / 4;
                if let Some(cb) = on_audio {
                    if !audio.p_data.is_null() && ch > 0 && n > 0 && stride >= n {
                        // SAFETY: the runtime owns `ch` planes of `stride`
                        // floats until the frame is freed.
                        let data = unsafe { std::slice::from_raw_parts(audio.p_data, stride * ch) };
                        cb(&ReceivedAudio {
                            sample_rate: audio.sample_rate.max(1) as u32,
                            channels: ch,
                            samples: n,
                            channel_stride: stride,
                            data,
                        });
                    }
                }
                unsafe { (self.api.recv_free_audio)(self.instance, &audio) };
                return Ok(false);
            }
            FRAME_ERROR => return Err(anyhow!("the NDI connection failed")),
            _ => return Ok(false),
        }
        let w = frame.xres.max(0) as u32;
        let h = frame.yres.max(0) as u32;
        let stride = frame.line_stride_in_bytes.max(0) as usize;
        let uyvy = frame.four_cc == FOURCC_UYVY;
        let four = matches!(
            frame.four_cc,
            FOURCC_BGRA | FOURCC_BGRX | FOURCC_RGBA | FOURCC_RGBX
        );
        let row = if uyvy { w as usize * 2 } else { w as usize * 4 };
        let ok = !frame.p_data.is_null() && w > 0 && h > 0 && (uyvy || four) && stride >= row;
        if ok {
            // SAFETY: the runtime owns `h` rows of `stride` bytes until freed.
            let data = unsafe { std::slice::from_raw_parts(frame.p_data, stride * h as usize) };
            f(&ReceivedFrame {
                width: w,
                height: h,
                uyvy,
                bgr_order: matches!(frame.four_cc, FOURCC_BGRA | FOURCC_BGRX),
                stride,
                data,
                frame_rate: (
                    frame.frame_rate_n.max(0) as u32,
                    frame.frame_rate_d.max(0) as u32,
                ),
            });
        } else {
            log::debug!("[ndi] skipped a frame in format {:#x}", frame.four_cc);
        }
        unsafe { (self.api.recv_free_video)(self.instance, &frame) };
        Ok(ok)
    }
}

impl Drop for NdiReceiver {
    fn drop(&mut self) {
        unsafe { (self.api.recv_destroy)(self.instance) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fourcc_matches_the_ndi_constants() {
        // NDI_LIB_FOURCC('B','G','R','A') and ('R','G','B','A').
        assert_eq!(FOURCC_BGRA, 0x4152_4742);
        assert_eq!(FOURCC_RGBA, 0x4142_4752);
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn the_layout_matches_the_c_api() {
        // Field offsets of NDIlib_video_frame_v2_t on 64-bit platforms.
        assert_eq!(std::mem::offset_of!(VideoFrameV2, timecode), 32);
        assert_eq!(std::mem::offset_of!(VideoFrameV2, p_data), 40);
        assert_eq!(std::mem::offset_of!(VideoFrameV2, line_stride_in_bytes), 48);
        assert_eq!(std::mem::size_of::<VideoFrameV2>(), 72);
        assert_eq!(std::mem::size_of::<SendCreate>(), 24);
        // NDIlib_recv_create_v3_t: source (16), colour (4), bandwidth (4),
        // bool (padded to 8), name (8).
        assert_eq!(std::mem::offset_of!(RecvCreate, color_format), 16);
        assert_eq!(std::mem::offset_of!(RecvCreate, allow_video_fields), 24);
        assert_eq!(std::mem::offset_of!(RecvCreate, p_ndi_recv_name), 32);
        assert_eq!(std::mem::size_of::<FindCreate>(), 24);
        // NDIlib_audio_frame_v2_t: 3 ints, timecode at 16, data at 24,
        // stride at 32, metadata at 40, timestamp at 48.
        assert_eq!(std::mem::offset_of!(AudioFrameV2, timecode), 16);
        assert_eq!(std::mem::offset_of!(AudioFrameV2, p_data), 24);
        assert_eq!(
            std::mem::offset_of!(AudioFrameV2, channel_stride_in_bytes),
            32
        );
        assert_eq!(std::mem::size_of::<AudioFrameV2>(), 56);
        assert_eq!(FOURCC_UYVY, 0x5956_5955);
    }
}
