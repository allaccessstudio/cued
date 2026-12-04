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

const fn fourcc(a: u8, b: u8, c: u8, d: u8) -> u32 {
    a as u32 | (b as u32) << 8 | (c as u32) << 16 | (d as u32) << 24
}
const FOURCC_RGBA: u32 = fourcc(b'R', b'G', b'B', b'A');
const FOURCC_BGRA: u32 = fourcc(b'B', b'G', b'R', b'A');
/// `NDIlib_frame_format_type_progressive`.
const PROGRESSIVE: c_int = 1;
/// `NDIlib_send_timecode_synthesize`.
const TIMECODE_SYNTHESIZE: i64 = i64::MAX;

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
        Ok(Runtime {
            _lib: lib,
            send_create,
            send_video,
            send_destroy,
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
    }
}
