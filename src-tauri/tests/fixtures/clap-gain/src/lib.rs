//! "Cued Test Gain": the smallest useful CLAP effect, for host tests.
#![allow(clippy::missing_safety_doc)]

use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicU32, Ordering};

use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::{clap_event_header, clap_event_param_value, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE};
use clap_sys::ext::params::{clap_param_info, clap_plugin_params, CLAP_EXT_PARAMS, CLAP_PARAM_IS_AUTOMATABLE};
use clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
use clap_sys::host::clap_host;
use clap_sys::id::clap_id;
use clap_sys::plugin::{clap_plugin, clap_plugin_descriptor};
use clap_sys::process::{clap_process, clap_process_status, CLAP_PROCESS_CONTINUE, CLAP_PROCESS_ERROR};
use clap_sys::version::CLAP_VERSION;

const ID: &CStr = c"com.allaccessstudio.cued.test-gain";
const GAIN: clap_id = 1;

struct Wrap<T>(T);
unsafe impl<T> Sync for Wrap<T> {}

static FEATURES: Wrap<[*const c_char; 3]> = Wrap([c"audio-effect".as_ptr(), c"stereo".as_ptr(), std::ptr::null()]);

static DESC: Wrap<clap_plugin_descriptor> = Wrap(clap_plugin_descriptor {
    clap_version: CLAP_VERSION,
    id: ID.as_ptr(),
    name: c"Cued Test Gain".as_ptr(),
    vendor: c"Cued".as_ptr(),
    url: c"".as_ptr(),
    manual_url: c"".as_ptr(),
    support_url: c"".as_ptr(),
    version: c"1.0.0".as_ptr(),
    description: c"Multiplies the signal by a gain parameter".as_ptr(),
    features: &FEATURES.0 as *const _ as *const *const c_char,
});

struct State {
    gain_bits: AtomicU32,
    host: *const clap_host,
    /// GUI: a pipe the "editor" watches, and its timer id.
    pipe: std::cell::Cell<[i32; 2]>,
    timer: std::cell::Cell<u32>,
}

unsafe fn state<'a>(p: *const clap_plugin) -> &'a State {
    &*((*p).plugin_data as *const State)
}

unsafe extern "C" fn init(_p: *const clap_plugin) -> bool {
    true
}
unsafe extern "C" fn destroy(p: *const clap_plugin) {
    drop(Box::from_raw((*p).plugin_data as *mut State));
    drop(Box::from_raw(p as *mut clap_plugin));
}
unsafe extern "C" fn activate(_p: *const clap_plugin, _sr: f64, _min: u32, _max: u32) -> bool {
    true
}
unsafe extern "C" fn deactivate(_p: *const clap_plugin) {}
unsafe extern "C" fn start_processing(_p: *const clap_plugin) -> bool {
    true
}
unsafe extern "C" fn stop_processing(_p: *const clap_plugin) {}
unsafe extern "C" fn reset(_p: *const clap_plugin) {}

unsafe fn apply_events(p: *const clap_plugin, process: &clap_process) {
    let ev = process.in_events;
    if ev.is_null() {
        return;
    }
    let (Some(size), Some(get)) = ((*ev).size, (*ev).get) else { return };
    for i in 0..size(ev) {
        let h: *const clap_event_header = get(ev, i);
        if !h.is_null() && (*h).space_id == CLAP_CORE_EVENT_SPACE_ID && (*h).type_ == CLAP_EVENT_PARAM_VALUE {
            let pv = &*(h as *const clap_event_param_value);
            if pv.param_id == GAIN {
                state(p).gain_bits.store((pv.value as f32).to_bits(), Ordering::Relaxed);
            }
        }
    }
}

unsafe extern "C" fn process(p: *const clap_plugin, process: *const clap_process) -> clap_process_status {
    let pr = &*process;
    apply_events(p, pr);
    if pr.audio_inputs_count < 1 || pr.audio_outputs_count < 1 {
        return CLAP_PROCESS_ERROR;
    }
    let gain = f32::from_bits(state(p).gain_bits.load(Ordering::Relaxed));
    let input = &*pr.audio_inputs;
    let output = &*pr.audio_outputs;
    let ch = input.channel_count.min(output.channel_count) as usize;
    for c in 0..ch {
        let i = *input.data32.add(c);
        let o = *output.data32.add(c);
        for f in 0..pr.frames_count as usize {
            *o.add(f) = *i.add(f) * gain;
        }
    }
    CLAP_PROCESS_CONTINUE
}

// ── clap.params ─────────────────────────────────────────────────────────────
unsafe extern "C" fn params_count(_p: *const clap_plugin) -> u32 {
    1
}
unsafe extern "C" fn params_info(_p: *const clap_plugin, index: u32, info: *mut clap_param_info) -> bool {
    if index != 0 {
        return false;
    }
    let i = &mut *info;
    *i = std::mem::zeroed();
    i.id = GAIN;
    i.flags = CLAP_PARAM_IS_AUTOMATABLE;
    i.min_value = 0.0;
    i.max_value = 2.0;
    i.default_value = 0.5;
    for (d, s) in i.name.iter_mut().zip(b"Gain\0") {
        *d = *s as c_char;
    }
    true
}
unsafe extern "C" fn params_get(p: *const clap_plugin, id: clap_id, out: *mut f64) -> bool {
    if id != GAIN {
        return false;
    }
    *out = f32::from_bits(state(p).gain_bits.load(Ordering::Relaxed)) as f64;
    true
}
static PARAMS: clap_plugin_params = clap_plugin_params {
    count: Some(params_count),
    get_info: Some(params_info),
    get_value: Some(params_get),
    value_to_text: None,
    text_to_value: None,
    flush: None,
};

// ── clap.gui (logs calls; no drawing) ──────────────────────────────────────
pub(crate) fn gui_log(line: &str) {
    if let Some(path) = std::env::var_os("CUED_FIXTURE_GUI_LOG") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{line}");
        }
    }
}
unsafe extern "C" fn gui_supported(_p: *const clap_plugin, _api: *const c_char, floating: bool) -> bool {
    !floating
}
unsafe fn host_ext<T>(p: *const clap_plugin, id: &CStr) -> Option<&'static T> {
    let h = state(p).host;
    let g = (*h).get_extension?;
    (g(h, id.as_ptr()) as *const T).as_ref()
}
unsafe extern "C" fn gui_create(p: *const clap_plugin, api: *const c_char, _floating: bool) -> bool {
    gui_log(&format!("clap create {}", CStr::from_ptr(api).to_string_lossy()));
    // Like a real Linux GUI: a timer, a watched descriptor, and a request
    // to be called back on the main thread.
    let st = state(p);
    if let Some(t) = host_ext::<clap_sys::ext::timer_support::clap_host_timer_support>(
        p,
        clap_sys::ext::timer_support::CLAP_EXT_TIMER_SUPPORT,
    ) {
        let mut id = 0;
        if (t.register_timer.unwrap())(st.host, 20, &mut id) {
            st.timer.set(id);
        }
    }
    #[cfg(unix)]
    if let Some(f) = host_ext::<clap_sys::ext::posix_fd_support::clap_host_posix_fd_support>(
        p,
        clap_sys::ext::posix_fd_support::CLAP_EXT_POSIX_FD_SUPPORT,
    ) {
        let mut fds = [0i32; 2];
        if libc_pipe(&mut fds) {
            st.pipe.set(fds);
            (f.register_fd.unwrap())(st.host, fds[0], clap_sys::ext::posix_fd_support::CLAP_POSIX_FD_READ);
            libc_write(fds[1]);
        }
    }
    ((*st.host).request_callback.unwrap())(st.host);
    true
}
unsafe extern "C" fn gui_destroy(p: *const clap_plugin) {
    gui_log("clap destroy");
    let st = state(p);
    if let Some(t) = host_ext::<clap_sys::ext::timer_support::clap_host_timer_support>(
        p,
        clap_sys::ext::timer_support::CLAP_EXT_TIMER_SUPPORT,
    ) {
        (t.unregister_timer.unwrap())(st.host, st.timer.get());
    }
}
unsafe extern "C" fn on_timer(_p: *const clap_plugin, _id: u32) {
    gui_log("clap timer");
}
static TIMER: clap_sys::ext::timer_support::clap_plugin_timer_support =
    clap_sys::ext::timer_support::clap_plugin_timer_support { on_timer: Some(on_timer) };
unsafe extern "C" fn on_fd(_p: *const clap_plugin, fd: i32, flags: u32) {
    gui_log(&format!("clap fd {flags}"));
    // Drain it so it is not reported again.
    let mut b = [0u8; 8];
    libc_read(fd, &mut b);
}
static FD: clap_sys::ext::posix_fd_support::clap_plugin_posix_fd_support =
    clap_sys::ext::posix_fd_support::clap_plugin_posix_fd_support { on_fd: Some(on_fd) };

// Tiny libc bindings (the fixture has no dependencies beyond the SDKs).
#[cfg(unix)]
extern "C" {
    fn pipe(fds: *mut i32) -> i32;
    fn write(fd: i32, buf: *const c_void, n: usize) -> isize;
    fn read(fd: i32, buf: *mut c_void, n: usize) -> isize;
}
#[cfg(unix)]
fn libc_pipe(fds: &mut [i32; 2]) -> bool {
    unsafe { pipe(fds.as_mut_ptr()) == 0 }
}
#[cfg(unix)]
fn libc_write(fd: i32) {
    unsafe { write(fd, b"x".as_ptr().cast(), 1) };
}
#[cfg(unix)]
fn libc_read(fd: i32, b: &mut [u8]) {
    unsafe { read(fd, b.as_mut_ptr().cast(), b.len()) };
}
#[cfg(not(unix))]
fn libc_read(_fd: i32, _b: &mut [u8]) {}
unsafe extern "C" fn gui_get_size(_p: *const clap_plugin, w: *mut u32, h: *mut u32) -> bool {
    *w = 320;
    *h = 200;
    true
}
unsafe extern "C" fn gui_set_parent(_p: *const clap_plugin, win: *const clap_sys::ext::gui::clap_window) -> bool {
    let w = &*win;
    gui_log(&format!("clap parent {} {}", CStr::from_ptr(w.api).to_string_lossy(), w.specific.ptr as usize));
    true
}
unsafe extern "C" fn gui_show(_p: *const clap_plugin) -> bool {
    gui_log("clap show");
    true
}
static GUI: clap_sys::ext::gui::clap_plugin_gui = clap_sys::ext::gui::clap_plugin_gui {
    is_api_supported: Some(gui_supported),
    get_preferred_api: None,
    create: Some(gui_create),
    destroy: Some(gui_destroy),
    set_scale: None,
    get_size: Some(gui_get_size),
    can_resize: None,
    get_resize_hints: None,
    adjust_size: None,
    set_size: None,
    set_parent: Some(gui_set_parent),
    set_transient: None,
    suggest_title: None,
    show: Some(gui_show),
    hide: None,
};

unsafe extern "C" fn get_extension(_p: *const clap_plugin, id: *const c_char) -> *const c_void {
    let id = CStr::from_ptr(id);
    if id == CLAP_EXT_PARAMS {
        return &PARAMS as *const _ as *const c_void;
    }
    if id == clap_sys::ext::gui::CLAP_EXT_GUI {
        return &GUI as *const _ as *const c_void;
    }
    if id == clap_sys::ext::timer_support::CLAP_EXT_TIMER_SUPPORT {
        return &TIMER as *const _ as *const c_void;
    }
    if id == clap_sys::ext::posix_fd_support::CLAP_EXT_POSIX_FD_SUPPORT {
        return &FD as *const _ as *const c_void;
    }
    std::ptr::null()
}
unsafe extern "C" fn on_main_thread(_p: *const clap_plugin) {
    gui_log("clap main-thread callback");
}

// ── factory / entry ─────────────────────────────────────────────────────────
unsafe extern "C" fn count(_f: *const clap_plugin_factory) -> u32 {
    1
}
unsafe extern "C" fn descriptor(_f: *const clap_plugin_factory, i: u32) -> *const clap_plugin_descriptor {
    if i == 0 { &DESC.0 } else { std::ptr::null() }
}
unsafe extern "C" fn create(_f: *const clap_plugin_factory, h: *const clap_host, id: *const c_char) -> *const clap_plugin {
    if CStr::from_ptr(id) != ID {
        return std::ptr::null();
    }
    let st = Box::into_raw(Box::new(State {
        gain_bits: AtomicU32::new(0.5f32.to_bits()),
        host: h,
        pipe: std::cell::Cell::new([-1, -1]),
        timer: std::cell::Cell::new(0),
    }));
    Box::into_raw(Box::new(clap_plugin {
        desc: &DESC.0,
        plugin_data: st as *mut c_void,
        init: Some(init),
        destroy: Some(destroy),
        activate: Some(activate),
        deactivate: Some(deactivate),
        start_processing: Some(start_processing),
        stop_processing: Some(stop_processing),
        reset: Some(reset),
        process: Some(process),
        get_extension: Some(get_extension),
        on_main_thread: Some(on_main_thread),
    }))
}
static FACTORY: clap_plugin_factory = clap_plugin_factory {
    get_plugin_count: Some(count),
    get_plugin_descriptor: Some(descriptor),
    create_plugin: Some(create),
};

unsafe extern "C" fn entry_init(_path: *const c_char) -> bool {
    true
}
unsafe extern "C" fn entry_deinit() {}
unsafe extern "C" fn get_factory(id: *const c_char) -> *const c_void {
    if CStr::from_ptr(id) == CLAP_PLUGIN_FACTORY_ID {
        return &FACTORY as *const _ as *const c_void;
    }
    std::ptr::null()
}

#[no_mangle]
#[used]
pub static clap_entry: clap_plugin_entry = clap_plugin_entry {
    clap_version: CLAP_VERSION,
    init: Some(entry_init),
    deinit: Some(entry_deinit),
    get_factory: Some(get_factory),
};
mod vst3_gain;
