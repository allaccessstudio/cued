//! CLAP plug-in hosting (runs inside the plug-in helper process — see
//! `plugins::helper` — so a crashing plug-in can't take the show down).
//!
//! Implements the parts of the CLAP host contract an effect insert needs:
//! entry/factory discovery, create → init → activate → start_processing,
//! 32-bit planar process calls with parameter-value events, and orderly
//! teardown. CLAP is MIT-licensed; bindings from `clap-sys` (MIT/Apache).

use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{anyhow, bail, Context, Result};
use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::{
    clap_event_header, clap_event_param_value, clap_input_events, clap_output_events,
    CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE,
};
use clap_sys::ext::params::{clap_param_info, clap_plugin_params, CLAP_EXT_PARAMS};
use clap_sys::ext::posix_fd_support::{
    clap_host_posix_fd_support, clap_plugin_posix_fd_support, CLAP_EXT_POSIX_FD_SUPPORT,
};
use clap_sys::ext::timer_support::{
    clap_host_timer_support, clap_plugin_timer_support, CLAP_EXT_TIMER_SUPPORT,
};
use clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
use clap_sys::host::clap_host;
use clap_sys::plugin::clap_plugin;
use clap_sys::process::{clap_process, CLAP_PROCESS_ERROR};
use clap_sys::version::{clap_version_is_compatible, CLAP_VERSION};
use serde::{Deserialize, Serialize};

/// What a plug-in file offers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginInfo {
    /// CLAP id, e.g. "com.vendor.reverb".
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    /// CLAP feature tags ("audio-effect", "reverb"…).
    pub features: Vec<String>,
    /// The `.clap` / `.vst3` file or bundle.
    pub path: PathBuf,
    /// "CLAP" or "VST3".
    #[serde(default = "default_format")]
    pub format: String,
}

fn default_format() -> String {
    "CLAP".into()
}

/// A parameter as the plug-in describes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParamInfo {
    pub id: u32,
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub value: f64,
}

/// The shared library behind a `.clap` path (macOS bundles resolve to
/// `Contents/MacOS/<name>`).
fn binary_path(path: &Path) -> PathBuf {
    if path.is_dir() {
        let stem = path
            .file_stem()
            .map(|s| s.to_os_string())
            .unwrap_or_default();
        return path.join("Contents").join("MacOS").join(stem);
    }
    path.to_path_buf()
}

unsafe fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

/// A loaded, initialised plug-in library.
pub struct ClapLibrary {
    path: PathBuf,
    entry: *const clap_plugin_entry,
    factory: *const clap_plugin_factory,
    // Last, so it unloads after `deinit` (in Drop).
    _lib: libloading::Library,
}

unsafe impl Send for ClapLibrary {}
unsafe impl Sync for ClapLibrary {}

impl ClapLibrary {
    /// Load and initialise `path`.
    pub fn open(path: &Path) -> Result<Arc<Self>> {
        let bin = binary_path(path);
        let lib = unsafe { libloading::Library::new(&bin) }
            .with_context(|| format!("cannot load {}", bin.display()))?;
        let entry: *const clap_plugin_entry = unsafe {
            *lib.get::<*const clap_plugin_entry>(b"clap_entry\0")
                .with_context(|| format!("{} is not a CLAP plug-in", path.display()))?
        };
        if entry.is_null() {
            bail!("{} has a null clap_entry", path.display());
        }
        let e = unsafe { &*entry };
        if !clap_version_is_compatible(e.clap_version) {
            bail!("{} uses an incompatible CLAP version", path.display());
        }
        let cpath = CString::new(path.to_string_lossy().as_bytes())?;
        let init = e.init.ok_or_else(|| anyhow!("no clap_entry.init"))?;
        if !unsafe { init(cpath.as_ptr()) } {
            bail!("{} failed to initialise", path.display());
        }
        let get_factory = e
            .get_factory
            .ok_or_else(|| anyhow!("no clap_entry.get_factory"))?;
        let factory =
            unsafe { get_factory(CLAP_PLUGIN_FACTORY_ID.as_ptr()) } as *const clap_plugin_factory;
        if factory.is_null() {
            if let Some(d) = e.deinit {
                unsafe { d() };
            }
            bail!("{} has no plug-in factory", path.display());
        }
        Ok(Arc::new(Self {
            path: path.to_path_buf(),
            entry,
            factory,
            _lib: lib,
        }))
    }

    /// Plug-ins in this file.
    pub fn plugins(&self) -> Vec<PluginInfo> {
        let f = unsafe { &*self.factory };
        let (Some(count), Some(get)) = (f.get_plugin_count, f.get_plugin_descriptor) else {
            return vec![];
        };
        (0..unsafe { count(self.factory) })
            .filter_map(|i| {
                let d = unsafe { get(self.factory, i) };
                if d.is_null() {
                    return None;
                }
                let d = unsafe { &*d };
                let mut features = Vec::new();
                if !d.features.is_null() {
                    let mut p = d.features;
                    while !unsafe { *p }.is_null() && features.len() < 64 {
                        features.push(unsafe { cstr(*p) });
                        p = unsafe { p.add(1) };
                    }
                }
                Some(PluginInfo {
                    id: unsafe { cstr(d.id) },
                    name: unsafe { cstr(d.name) },
                    vendor: unsafe { cstr(d.vendor) },
                    version: unsafe { cstr(d.version) },
                    features,
                    path: self.path.clone(),
                    format: "CLAP".into(),
                })
            })
            .collect()
    }
}

impl Drop for ClapLibrary {
    fn drop(&mut self) {
        if let Some(d) = unsafe { (*self.entry).deinit } {
            unsafe { d() };
        }
    }
}

// ── host callbacks ──────────────────────────────────────────────────────────
// Cued offers timers and file-descriptor watches (what plug-in GUIs on Linux
// need) and main-thread callbacks, all run by the helper's event loop
// (`runloop`). Restart / process requests are no-ops: the chain always runs.

/// What a `clap_host` knows about its plug-in (its `host_data`).
struct HostCtx {
    plugin: std::cell::Cell<*const clap_plugin>,
}

/// The run-loop owner key for a host's plug-in (0 before it exists).
unsafe fn owner_of(h: *const clap_host) -> super::runloop::Owner {
    let ctx = (*h).host_data as *const HostCtx;
    if ctx.is_null() {
        return 0;
    }
    (*ctx).plugin.get() as usize
}

unsafe fn plugin_ext<T>(plugin: *const clap_plugin, id: &CStr) -> *const T {
    match (*plugin).get_extension {
        Some(g) => g(plugin, id.as_ptr()) as *const T,
        None => std::ptr::null(),
    }
}

unsafe extern "C" fn host_get_extension(_h: *const clap_host, id: *const c_char) -> *const c_void {
    if id.is_null() {
        return std::ptr::null();
    }
    let id = CStr::from_ptr(id);
    if id == CLAP_EXT_TIMER_SUPPORT {
        return &HOST_TIMERS as *const _ as *const c_void;
    }
    if id == CLAP_EXT_POSIX_FD_SUPPORT && cfg!(unix) {
        return &HOST_FDS as *const _ as *const c_void;
    }
    std::ptr::null()
}
unsafe extern "C" fn host_request(_h: *const clap_host) {}
unsafe extern "C" fn host_request_callback(h: *const clap_host) {
    let owner = owner_of(h);
    if owner != 0 {
        super::runloop::request_callback(owner);
    }
}

static HOST_TIMERS: clap_host_timer_support = clap_host_timer_support {
    register_timer: Some(host_register_timer),
    unregister_timer: Some(host_unregister_timer),
};
static HOST_FDS: clap_host_posix_fd_support = clap_host_posix_fd_support {
    register_fd: Some(host_register_fd),
    modify_fd: Some(host_modify_fd),
    unregister_fd: Some(host_unregister_fd),
};

unsafe extern "C" fn host_register_timer(
    h: *const clap_host,
    period_ms: u32,
    id: *mut u32,
) -> bool {
    let owner = owner_of(h);
    if owner == 0 || id.is_null() {
        return false;
    }
    let plugin = owner as *const clap_plugin;
    let ext: *const clap_plugin_timer_support = plugin_ext(plugin, CLAP_EXT_TIMER_SUPPORT);
    let Some(on_timer) = ext.as_ref().and_then(|e| e.on_timer) else {
        return false;
    };
    *id = super::runloop::add_timer(
        owner,
        std::time::Duration::from_millis(period_ms as u64),
        std::rc::Rc::new(move |tid| on_timer(plugin, tid)),
    );
    true
}
unsafe extern "C" fn host_unregister_timer(h: *const clap_host, id: u32) -> bool {
    super::runloop::remove_timer(owner_of(h), id)
}
unsafe extern "C" fn host_register_fd(h: *const clap_host, fd: i32, flags: u32) -> bool {
    let owner = owner_of(h);
    if owner == 0 {
        return false;
    }
    let plugin = owner as *const clap_plugin;
    let ext: *const clap_plugin_posix_fd_support = plugin_ext(plugin, CLAP_EXT_POSIX_FD_SUPPORT);
    let Some(on_fd) = ext.as_ref().and_then(|e| e.on_fd) else {
        return false;
    };
    super::runloop::watch_fd(
        owner,
        fd,
        flags,
        std::rc::Rc::new(move |fd, ready| on_fd(plugin, fd, ready)),
    );
    true
}
unsafe extern "C" fn host_modify_fd(h: *const clap_host, fd: i32, flags: u32) -> bool {
    super::runloop::modify_fd(owner_of(h), fd, flags)
}
unsafe extern "C" fn host_unregister_fd(h: *const clap_host, fd: i32) -> bool {
    super::runloop::unwatch_fd(owner_of(h), fd)
}

static HOST_NAME: &CStr = c"Cued";
static HOST_VENDOR: &CStr = c"Cued contributors";
static HOST_URL: &CStr = c"https://allaccessstudio.github.io/cued/";
static HOST_VERSION: &CStr = c"1";

// ── event list (parameter changes for the next block) ───────────────────────
struct EventList {
    events: Vec<clap_event_param_value>,
}
unsafe extern "C" fn in_size(list: *const clap_input_events) -> u32 {
    (*((*list).ctx as *const EventList)).events.len() as u32
}
unsafe extern "C" fn in_get(list: *const clap_input_events, i: u32) -> *const clap_event_header {
    let l = &*((*list).ctx as *const EventList);
    l.events
        .get(i as usize)
        .map_or(std::ptr::null(), |e| &e.header as *const _)
}
unsafe extern "C" fn out_push(_l: *const clap_output_events, _e: *const clap_event_header) -> bool {
    true
}

/// One running plug-in instance.
pub struct ClapInstance {
    plugin: *const clap_plugin,
    host: Box<clap_host>,
    _ctx: Box<HostCtx>,
    params: *const clap_plugin_params,
    channels: usize,
    max_frames: u32,
    pending: Box<EventList>,
    /// Parameter changes from the main thread, taken by the audio thread
    /// with `try_lock` at the start of each block.
    inbox: std::sync::Mutex<Vec<(u32, f64)>>,
    steady: i64,
    // Kept alive while the instance exists.
    lib: Arc<ClapLibrary>,
}

unsafe impl Send for ClapInstance {}

impl ClapInstance {
    /// Create, initialise, activate and start `id` from `lib`.
    pub fn new(
        lib: &Arc<ClapLibrary>,
        id: &str,
        sample_rate: f64,
        max_frames: u32,
        channels: usize,
    ) -> Result<Self> {
        let ctx = Box::new(HostCtx {
            plugin: std::cell::Cell::new(std::ptr::null()),
        });
        let host = Box::new(clap_host {
            clap_version: CLAP_VERSION,
            host_data: &*ctx as *const HostCtx as *mut c_void,
            name: HOST_NAME.as_ptr(),
            vendor: HOST_VENDOR.as_ptr(),
            url: HOST_URL.as_ptr(),
            version: HOST_VERSION.as_ptr(),
            get_extension: Some(host_get_extension),
            request_restart: Some(host_request),
            request_process: Some(host_request),
            request_callback: Some(host_request_callback),
        });
        let cid = CString::new(id)?;
        let f = unsafe { &*lib.factory };
        let create = f
            .create_plugin
            .ok_or_else(|| anyhow!("factory cannot create plug-ins"))?;
        let plugin = unsafe { create(lib.factory, &*host, cid.as_ptr()) };
        if plugin.is_null() {
            bail!("plug-in {id} not found in {}", lib.path.display());
        }
        ctx.plugin.set(plugin);
        let owner = plugin as usize;
        if let Some(cb) = unsafe { (*plugin).on_main_thread } {
            super::runloop::set_callback(owner, std::rc::Rc::new(move || unsafe { cb(plugin) }));
        }
        let p = unsafe { &*plugin };
        let destroy = |why: &str| -> anyhow::Error {
            super::runloop::forget(owner);
            if let Some(d) = p.destroy {
                unsafe { d(plugin) };
            }
            anyhow!("{id}: {why}")
        };
        if !p.init.is_some_and(|f| unsafe { f(plugin) }) {
            return Err(destroy("init failed"));
        }
        let params = p
            .get_extension
            .map(|g| unsafe { g(plugin, CLAP_EXT_PARAMS.as_ptr()) } as *const clap_plugin_params)
            .unwrap_or(std::ptr::null());
        if !p
            .activate
            .is_some_and(|f| unsafe { f(plugin, sample_rate, 1, max_frames) })
        {
            return Err(destroy("activate failed"));
        }
        if !p.start_processing.is_some_and(|f| unsafe { f(plugin) }) {
            if let Some(d) = p.deactivate {
                unsafe { d(plugin) };
            }
            return Err(destroy("start_processing failed"));
        }
        Ok(Self {
            plugin,
            host,
            _ctx: ctx,
            params,
            channels,
            max_frames,
            inbox: std::sync::Mutex::new(Vec::with_capacity(64)),
            pending: Box::new(EventList {
                events: Vec::with_capacity(64),
            }),
            steady: 0,
            lib: Arc::clone(lib),
        })
    }

    /// The plug-in's parameters with current values.
    pub fn params(&self) -> Vec<ParamInfo> {
        if self.params.is_null() {
            return vec![];
        }
        let ext = unsafe { &*self.params };
        let (Some(count), Some(get_info)) = (ext.count, ext.get_info) else {
            return vec![];
        };
        (0..unsafe { count(self.plugin) })
            .filter_map(|i| {
                let mut info: clap_param_info = unsafe { std::mem::zeroed() };
                if !unsafe { get_info(self.plugin, i, &mut info) } {
                    return None;
                }
                let mut value = info.default_value;
                if let Some(g) = ext.get_value {
                    unsafe { g(self.plugin, info.id, &mut value) };
                }
                let name = unsafe { cstr(info.name.as_ptr()) };
                Some(ParamInfo {
                    id: info.id,
                    name,
                    min: info.min_value,
                    max: info.max_value,
                    default: info.default_value,
                    value,
                })
            })
            .collect()
    }

    /// Queue a parameter change for the next block (any thread).
    pub fn set_param(&self, id: u32, value: f64) {
        if let Ok(mut q) = self.inbox.lock() {
            if let Some(e) = q.iter_mut().find(|e| e.0 == id) {
                e.1 = value;
            } else if q.len() < 64 {
                q.push((id, value));
            }
        }
    }

    fn queue_event(&mut self, id: u32, value: f64) {
        let ev = clap_event_param_value {
            header: clap_event_header {
                size: std::mem::size_of::<clap_event_param_value>() as u32,
                time: 0,
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_: CLAP_EVENT_PARAM_VALUE,
                flags: 0,
            },
            param_id: id,
            cookie: std::ptr::null_mut(),
            note_id: -1,
            port_index: -1,
            channel: -1,
            key: -1,
            value,
        };
        // Replace an earlier change to the same parameter this block.
        if let Some(e) = self.pending.events.iter_mut().find(|e| e.param_id == id) {
            *e = ev;
        } else if self.pending.events.len() < self.pending.events.capacity() {
            self.pending.events.push(ev);
        }
    }

    /// Process one block, planar: `input[ch][frame]` → `output[ch][frame]`.
    /// Returns false if the plug-in reported an error.
    pub fn process(
        &mut self,
        input: &mut [&mut [f32]],
        output: &mut [&mut [f32]],
        frames: usize,
    ) -> bool {
        let mut taken = [(0u32, 0f64); 64];
        let mut n = 0;
        if let Ok(mut q) = self.inbox.try_lock() {
            for (i, e) in q.drain(..).enumerate().take(64) {
                taken[i] = e;
                n = i + 1;
            }
        }
        for &(id, v) in &taken[..n] {
            self.queue_event(id, v);
        }
        let frames = frames.min(self.max_frames as usize);
        let ch = self.channels.min(input.len()).min(output.len());
        let mut in_ptrs: Vec<*mut f32> =
            input.iter_mut().take(ch).map(|c| c.as_mut_ptr()).collect();
        let mut out_ptrs: Vec<*mut f32> =
            output.iter_mut().take(ch).map(|c| c.as_mut_ptr()).collect();
        let ain = clap_audio_buffer {
            data32: in_ptrs.as_mut_ptr(),
            data64: std::ptr::null_mut(),
            channel_count: ch as u32,
            latency: 0,
            constant_mask: 0,
        };
        let mut aout = clap_audio_buffer {
            data32: out_ptrs.as_mut_ptr(),
            data64: std::ptr::null_mut(),
            channel_count: ch as u32,
            latency: 0,
            constant_mask: 0,
        };
        let in_events = clap_input_events {
            ctx: &*self.pending as *const EventList as *mut c_void,
            size: Some(in_size),
            get: Some(in_get),
        };
        let out_events = clap_output_events {
            ctx: std::ptr::null_mut(),
            try_push: Some(out_push),
        };
        let proc = clap_process {
            steady_time: self.steady,
            frames_count: frames as u32,
            transport: std::ptr::null(),
            audio_inputs: &ain,
            audio_outputs: &mut aout,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: &in_events,
            out_events: &out_events,
        };
        let status = unsafe {
            (*self.plugin)
                .process
                .map_or(CLAP_PROCESS_ERROR, |f| f(self.plugin, &proc))
        };
        self.pending.events.clear();
        self.steady += frames as i64;
        status != CLAP_PROCESS_ERROR
    }

    fn gui(&self) -> Option<&clap_sys::ext::gui::clap_plugin_gui> {
        let p = unsafe { &*self.plugin };
        let g = p
            .get_extension
            .map(|f| unsafe { f(self.plugin, clap_sys::ext::gui::CLAP_EXT_GUI.as_ptr()) })?;
        if g.is_null() {
            None
        } else {
            Some(unsafe { &*(g as *const clap_sys::ext::gui::clap_plugin_gui) })
        }
    }

    fn gui_api(parent: &super::NativeParent) -> &'static CStr {
        use clap_sys::ext::gui::{
            CLAP_WINDOW_API_COCOA, CLAP_WINDOW_API_WIN32, CLAP_WINDOW_API_X11,
        };
        match parent {
            super::NativeParent::X11(_) => CLAP_WINDOW_API_X11,
            super::NativeParent::Win32(_) => CLAP_WINDOW_API_WIN32,
            super::NativeParent::Cocoa(_) => CLAP_WINDOW_API_COCOA,
        }
    }

    /// Whether the plug-in has an editor for this kind of window.
    pub fn has_editor(&self, kind: &super::NativeParent) -> bool {
        let Some(g) = self.gui() else { return false };
        g.is_api_supported
            .is_some_and(|f| unsafe { f(self.plugin, Self::gui_api(kind).as_ptr(), false) })
    }

    /// Create the embedded editor; returns its size in pixels (main thread).
    pub fn editor_create(&self, kind: &super::NativeParent) -> Result<(u32, u32)> {
        let g = self
            .gui()
            .ok_or_else(|| anyhow!("this plug-in has no editor"))?;
        let api = Self::gui_api(kind);
        if !g
            .create
            .is_some_and(|f| unsafe { f(self.plugin, api.as_ptr(), false) })
        {
            bail!("the plug-in could not create its editor");
        }
        let (mut w, mut h) = (400u32, 300u32);
        if let Some(f) = g.get_size {
            unsafe { f(self.plugin, &mut w, &mut h) };
        }
        Ok((w.max(50), h.max(30)))
    }

    /// Put the editor into `parent` and show it (main thread).
    pub fn editor_attach(&self, parent: super::NativeParent) -> Result<()> {
        use clap_sys::ext::gui::{clap_window, clap_window_handle};
        let g = self
            .gui()
            .ok_or_else(|| anyhow!("this plug-in has no editor"))?;
        let specific = match parent {
            super::NativeParent::X11(id) => clap_window_handle { x11: id as _ },
            super::NativeParent::Win32(h) => clap_window_handle { win32: h },
            super::NativeParent::Cocoa(v) => clap_window_handle { cocoa: v },
        };
        let win = clap_window {
            api: Self::gui_api(&parent).as_ptr(),
            specific,
        };
        if !g
            .set_parent
            .is_some_and(|f| unsafe { f(self.plugin, &win) })
        {
            bail!("the plug-in could not attach its editor");
        }
        if let Some(f) = g.show {
            unsafe { f(self.plugin) };
        }
        Ok(())
    }

    /// Close the editor (main thread).
    pub fn editor_close(&self) {
        if let Some(g) = self.gui() {
            unsafe {
                if let Some(f) = g.hide {
                    f(self.plugin);
                }
                if let Some(f) = g.destroy {
                    f(self.plugin);
                }
            }
        }
    }

    /// The library this instance came from.
    pub fn library_path(&self) -> &Path {
        &self.lib.path
    }
}

impl Drop for ClapInstance {
    fn drop(&mut self) {
        super::runloop::forget(self.plugin as usize);
        let p = unsafe { &*self.plugin };
        unsafe {
            if let Some(f) = p.stop_processing {
                f(self.plugin);
            }
            if let Some(f) = p.deactivate {
                f(self.plugin);
            }
            if let Some(f) = p.destroy {
                f(self.plugin);
            }
        }
        let _ = &self.host;
    }
}

/// Standard CLAP folders for this platform (CLAP spec "Plugin paths").
pub fn standard_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(extra) = std::env::var_os("CLAP_PATH") {
        dirs.extend(std::env::split_paths(&extra));
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".clap"));
        }
        dirs.push("/usr/lib/clap".into());
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join("Library/Audio/Plug-Ins/CLAP"));
        }
        dirs.push("/Library/Audio/Plug-Ins/CLAP".into());
    }
    #[cfg(windows)]
    {
        if let Some(c) = std::env::var_os("COMMONPROGRAMFILES") {
            dirs.push(PathBuf::from(c).join("CLAP"));
        }
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(
                PathBuf::from(l)
                    .join("Programs")
                    .join("Common")
                    .join("CLAP"),
            );
        }
    }
    dirs
}

/// `.clap` / `.vst3` files and bundles under `dirs` (recursive, bounded).
pub fn find_plugin_files(dirs: &[PathBuf]) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        if depth > 6 || out.len() > 2000 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("clap") || x.eq_ignore_ascii_case("vst3"))
            {
                out.push(p);
            } else if p.is_dir() {
                walk(&p, depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    for d in dirs {
        walk(d, 0, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_clap_and_vst3_files_and_bundles() {
        let base = std::env::temp_dir().join(format!("cued-find-{}", std::process::id()));
        let vst3_dir = base.join(".vst3");
        std::fs::create_dir_all(vst3_dir.join("Bundle.vst3/Contents")).unwrap();
        std::fs::create_dir_all(base.join(".clap/sub")).unwrap();
        std::fs::write(vst3_dir.join("File.vst3"), b"x").unwrap();
        std::fs::write(base.join(".clap/sub/Verb.clap"), b"x").unwrap();
        std::fs::write(base.join(".clap/readme.txt"), b"x").unwrap();
        let found = find_plugin_files(&[base.join(".clap"), vst3_dir.clone()]);
        let names: Vec<_> = found
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["Verb.clap", "Bundle.vst3", "File.vst3"]);
        std::fs::remove_dir_all(base).ok();
    }
}
