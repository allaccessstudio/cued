//! Exports the five NDI runtime entry points Cued uses and appends one line
//! per call to the file named by `CUED_FAKE_NDI_LOG`.
#![allow(clippy::missing_safety_doc)]
use std::ffi::{c_char, c_int, c_void, CStr};
use std::io::Write;

#[repr(C)]
pub struct SendCreate {
    p_ndi_name: *const c_char,
    p_groups: *const c_char,
    clock_video: bool,
    clock_audio: bool,
}

#[repr(C)]
pub struct VideoFrameV2 {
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

fn log(line: String) {
    if let Some(p) = std::env::var_os("CUED_FAKE_NDI_LOG") {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = writeln!(f, "{line}");
        }
    }
}

#[no_mangle]
pub extern "C" fn NDIlib_initialize() -> bool {
    log("initialize".into());
    true
}

#[no_mangle]
pub extern "C" fn NDIlib_version() -> *const c_char {
    c"fake 6.0".as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn NDIlib_send_create(d: *const SendCreate) -> *mut c_void {
    let d = &*d;
    let name = CStr::from_ptr(d.p_ndi_name).to_string_lossy();
    log(format!("create {name} clock_video={}", d.clock_video));
    Box::into_raw(Box::new(7u64)) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn NDIlib_send_send_video_v2(inst: *mut c_void, f: *const VideoFrameV2) {
    let f = &*f;
    let px = std::slice::from_raw_parts(f.p_data, 4);
    let all = std::slice::from_raw_parts(f.p_data, (f.line_stride_in_bytes * f.yres) as usize);
    let mean = all.iter().map(|&b| b as u64).sum::<u64>() / all.len().max(1) as u64;
    if std::env::var_os("CUED_FAKE_NDI_MEAN").is_some() {
        log(format!("mean {mean}"));
    }
    let cc = f.four_cc.to_le_bytes();
    log(format!(
        "video inst={} {}x{} {} stride={} progressive={} first={:?}",
        *(inst as *const u64),
        f.xres,
        f.yres,
        String::from_utf8_lossy(&cc),
        f.line_stride_in_bytes,
        f.frame_format_type == 1,
        px
    ));
}

#[no_mangle]
pub unsafe extern "C" fn NDIlib_send_destroy(inst: *mut c_void) {
    drop(Box::from_raw(inst as *mut u64));
    log("destroy".into());
}
