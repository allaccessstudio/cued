//! VST3 plug-in hosting (inside the plug-in helper process, like CLAP).
//!
//! VST3 is MIT-licensed since SDK 3.8; bindings from the `vst3` crate
//! (MIT/Apache). Covers what an effect insert needs: module entry,
//! factory class listing, single- and separate-controller plug-ins
//! (connected and state-synced), stereo bus setup, 32-bit processing, and
//! parameter changes through host-side change queues (normalized 0–1).

use std::cell::Cell;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{anyhow, bail, Context, Result};
use vst3::Steinberg::Linux::{
    FileDescriptor, IEventHandler, IEventHandlerTrait, IRunLoop, IRunLoopTrait, ITimerHandler,
    ITimerHandlerTrait, TimerInterval,
};
use vst3::Steinberg::Vst::{
    AudioBusBuffers, AudioBusBuffers__type0, IAudioProcessor, IAudioProcessorTrait, IComponent,
    IComponentHandler, IComponentHandlerTrait, IComponentTrait, IConnectionPoint,
    IConnectionPointTrait, IEditController, IEditControllerTrait, IHostApplication,
    IHostApplicationTrait, IParamValueQueue, IParamValueQueueTrait, IParameterChanges,
    IParameterChangesTrait, ParamID, ParamValue, ParameterInfo, ProcessData, ProcessSetup,
    SpeakerArrangement, String128,
};
use vst3::Steinberg::{
    int32, int64, kInvalidArgument, kNoInterface, kResultFalse, kResultOk, tresult, FUnknown,
    IBStream, IBStreamTrait, IPluginBaseTrait, IPluginFactory, IPluginFactoryTrait, PClassInfo,
    PFactoryInfo, TUID,
};
use vst3::Steinberg::{IPlugFrame, IPlugFrameTrait, IPlugView, IPlugViewTrait, ViewRect};
use vst3::{Class, ComPtr, ComWrapper, Interface};

use super::clap::{ParamInfo, PluginInfo};

const AUDIO_EFFECT_CATEGORY: &str = "Audio Module Class";
const STEREO: SpeakerArrangement = 3;

fn c_chars(s: &[std::ffi::c_char]) -> String {
    let bytes: Vec<u8> = s
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn utf16(s: &[u16]) -> String {
    let end = s.iter().position(|c| *c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..end])
}

/// A class id as 32 hex digits (how Cued stores VST3 ids).
pub fn cid_to_hex(cid: &TUID) -> String {
    cid.iter().map(|b| format!("{:02X}", *b as u8)).collect()
}

fn hex_to_cid(s: &str) -> Result<TUID> {
    if s.len() != 32 {
        bail!("bad VST3 class id {s}");
    }
    let mut out: TUID = [0; 16];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16)? as _;
    }
    Ok(out)
}

/// The shared library inside a `.vst3` bundle (or the file itself).
fn binary_path(path: &Path) -> PathBuf {
    if !path.is_dir() {
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_os_string())
        .unwrap_or_default();
    let contents = path.join("Contents");
    if cfg!(target_os = "macos") {
        return contents.join("MacOS").join(stem);
    }
    let arch = if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "x86_64"
    };
    if cfg!(windows) {
        contents
            .join(format!("{arch}-win"))
            .join(path.file_name().unwrap_or_default())
    } else {
        let mut so = stem;
        so.push(".so");
        contents.join(format!("{arch}-linux")).join(so)
    }
}

/// A loaded VST3 module.
pub struct Vst3Library {
    path: PathBuf,
    factory: ComPtr<IPluginFactory>,
    exit: Option<unsafe extern "C" fn() -> bool>,
    _lib: libloading::Library,
}

unsafe impl Send for Vst3Library {}
unsafe impl Sync for Vst3Library {}

impl Vst3Library {
    pub fn open(path: &Path) -> Result<Arc<Self>> {
        let bin = binary_path(path);
        let lib = unsafe { libloading::Library::new(&bin) }
            .with_context(|| format!("cannot load {}", bin.display()))?;
        let mut exit = None;
        unsafe {
            #[cfg(target_os = "linux")]
            if let Ok(entry) =
                lib.get::<unsafe extern "C" fn(*mut c_void) -> bool>(b"ModuleEntry\0")
            {
                if !entry(std::ptr::null_mut()) {
                    bail!("{} refused to start (ModuleEntry)", path.display());
                }
                exit = lib
                    .get::<unsafe extern "C" fn() -> bool>(b"ModuleExit\0")
                    .ok()
                    .map(|s| *s);
            }
            #[cfg(windows)]
            if let Ok(entry) = lib.get::<unsafe extern "system" fn() -> bool>(b"InitDll\0") {
                if !entry() {
                    bail!("{} refused to start (InitDll)", path.display());
                }
                // ExitDll pairs with InitDll (same calling convention on x64/arm64).
                exit = lib
                    .get::<unsafe extern "C" fn() -> bool>(b"ExitDll\0")
                    .ok()
                    .map(|s| *s);
            }
            #[cfg(target_os = "macos")]
            if let Ok(entry) =
                lib.get::<unsafe extern "C" fn(*mut c_void) -> bool>(b"bundleEntry\0")
            {
                if !entry(macos_bundle(path)) {
                    bail!("{} refused to start (bundleEntry)", path.display());
                }
                exit = lib
                    .get::<unsafe extern "C" fn() -> bool>(b"bundleExit\0")
                    .ok()
                    .map(|s| *s);
            }
        }
        let get: libloading::Symbol<unsafe extern "system" fn() -> *mut IPluginFactory> =
            unsafe { lib.get(b"GetPluginFactory\0") }
                .with_context(|| format!("{} is not a VST3 plug-in", path.display()))?;
        let factory = unsafe { ComPtr::from_raw(get()) }
            .ok_or_else(|| anyhow!("{} has no factory", path.display()))?;
        Ok(Arc::new(Self {
            path: path.to_path_buf(),
            factory,
            exit,
            _lib: lib,
        }))
    }

    pub fn plugins(&self) -> Vec<PluginInfo> {
        let mut finfo: PFactoryInfo = unsafe { std::mem::zeroed() };
        let vendor = if unsafe { self.factory.getFactoryInfo(&mut finfo) } == kResultOk {
            c_chars(&finfo.vendor)
        } else {
            String::new()
        };
        (0..unsafe { self.factory.countClasses() })
            .filter_map(|i| {
                let mut ci: PClassInfo = unsafe { std::mem::zeroed() };
                if unsafe { self.factory.getClassInfo(i, &mut ci) } != kResultOk
                    || c_chars(&ci.category) != AUDIO_EFFECT_CATEGORY
                {
                    return None;
                }
                Some(PluginInfo {
                    id: cid_to_hex(&ci.cid),
                    name: c_chars(&ci.name),
                    vendor: vendor.clone(),
                    version: String::new(),
                    features: vec!["audio-effect".into()],
                    path: self.path.clone(),
                    format: "VST3".into(),
                })
            })
            .collect()
    }

    unsafe fn create<I: Interface>(&self, cid: &TUID) -> Option<ComPtr<I>> {
        let mut obj: *mut c_void = std::ptr::null_mut();
        let r = self
            .factory
            .createInstance(cid.as_ptr(), I::IID.as_ptr() as *const _, &mut obj);
        if r != kResultOk {
            return None;
        }
        ComPtr::from_raw(obj as *mut I)
    }
}

impl Drop for Vst3Library {
    fn drop(&mut self) {
        if let Some(exit) = self.exit {
            unsafe { exit() };
        }
    }
}

#[cfg(target_os = "macos")]
fn macos_bundle(path: &Path) -> *mut c_void {
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(
            a: *const c_void,
            buf: *const u8,
            len: isize,
            dir: bool,
        ) -> *const c_void;
        fn CFBundleCreate(a: *const c_void, url: *const c_void) -> *mut c_void;
    }
    let bytes = path.as_os_str().as_encoded_bytes();
    unsafe {
        let url = CFURLCreateFromFileSystemRepresentation(
            std::ptr::null(),
            bytes.as_ptr(),
            bytes.len() as isize,
            true,
        );
        if url.is_null() {
            std::ptr::null_mut()
        } else {
            CFBundleCreate(std::ptr::null(), url)
        }
    }
}

// ── host-side COM objects ───────────────────────────────────────────────────

struct HostApp;
impl Class for HostApp {
    type Interfaces = (IHostApplication,);
}
impl IHostApplicationTrait for HostApp {
    unsafe fn getName(&self, name: *mut String128) -> tresult {
        let n = &mut *name;
        for (d, c) in n
            .iter_mut()
            .zip("Cued".encode_utf16().chain(std::iter::once(0)))
        {
            *d = c;
        }
        kResultOk
    }
    unsafe fn createInstance(
        &self,
        _cid: *mut TUID,
        _iid: *mut TUID,
        obj: *mut *mut c_void,
    ) -> tresult {
        *obj = std::ptr::null_mut();
        kNoInterface
    }
}

struct Handler;
impl Class for Handler {
    type Interfaces = (IComponentHandler,);
}
impl IComponentHandlerTrait for Handler {
    unsafe fn beginEdit(&self, _id: ParamID) -> tresult {
        kResultOk
    }
    unsafe fn performEdit(&self, _id: ParamID, _v: ParamValue) -> tresult {
        kResultOk
    }
    unsafe fn endEdit(&self, _id: ParamID) -> tresult {
        kResultOk
    }
    unsafe fn restartComponent(&self, _flags: int32) -> tresult {
        kResultOk
    }
}

/// An editor's frame. On Linux it is also the editor's run loop: plug-in
/// GUIs register their timers and X11 / pipe descriptors with it, and the
/// helper's event loop services them (see `runloop`).
struct PlugFrame {
    timers: std::cell::RefCell<Vec<(usize, u32, ComPtr<ITimerHandler>)>>,
    fds: std::cell::RefCell<Vec<(usize, FileDescriptor, ComPtr<IEventHandler>)>>,
}
impl Class for PlugFrame {
    type Interfaces = (IPlugFrame, IRunLoop);
}
impl PlugFrame {
    fn owner(&self) -> super::runloop::Owner {
        self as *const Self as usize
    }
}
impl IPlugFrameTrait for PlugFrame {
    unsafe fn resizeView(&self, _view: *mut IPlugView, _size: *mut ViewRect) -> tresult {
        // Editor windows keep the size the plug-in gave when it opened.
        kResultFalse
    }
}
impl IRunLoopTrait for PlugFrame {
    unsafe fn registerEventHandler(
        &self,
        handler: *mut IEventHandler,
        fd: FileDescriptor,
    ) -> tresult {
        // A new reference of our own (the plug-in keeps its own).
        let Some(h) = vst3::ComRef::from_raw(handler).map(|r| r.to_com_ptr()) else {
            return kInvalidArgument;
        };
        let cb_handler = h.clone();
        super::runloop::watch_fd(
            self.owner(),
            fd,
            1,
            std::rc::Rc::new(move |fd, _| cb_handler.onFDIsSet(fd)),
        );
        self.fds.borrow_mut().push((handler as usize, fd, h));
        kResultOk
    }
    unsafe fn unregisterEventHandler(&self, handler: *mut IEventHandler) -> tresult {
        let owner = self.owner();
        self.fds.borrow_mut().retain(|(h, fd, _)| {
            let mine = *h == handler as usize;
            if mine {
                super::runloop::unwatch_fd(owner, *fd);
            }
            !mine
        });
        kResultOk
    }
    unsafe fn registerTimer(&self, handler: *mut ITimerHandler, ms: TimerInterval) -> tresult {
        let Some(h) = vst3::ComRef::from_raw(handler).map(|r| r.to_com_ptr()) else {
            return kInvalidArgument;
        };
        let cb_handler = h.clone();
        let id = super::runloop::add_timer(
            self.owner(),
            std::time::Duration::from_millis(ms),
            std::rc::Rc::new(move |_| cb_handler.onTimer()),
        );
        self.timers.borrow_mut().push((handler as usize, id, h));
        kResultOk
    }
    unsafe fn unregisterTimer(&self, handler: *mut ITimerHandler) -> tresult {
        let owner = self.owner();
        self.timers.borrow_mut().retain(|(h, id, _)| {
            let mine = *h == handler as usize;
            if mine {
                super::runloop::remove_timer(owner, *id);
            }
            !mine
        });
        kResultOk
    }
}

thread_local! {
    /// Frames of open editors, by view (main thread only).
    static FRAMES: std::cell::RefCell<Vec<(usize, ComWrapper<PlugFrame>)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// One parameter's change this block (a single point at offset 0).
struct Queue {
    id: Cell<ParamID>,
    value: Cell<ParamValue>,
}
impl Class for Queue {
    type Interfaces = (IParamValueQueue,);
}
impl IParamValueQueueTrait for Queue {
    unsafe fn getParameterId(&self) -> ParamID {
        self.id.get()
    }
    unsafe fn getPointCount(&self) -> int32 {
        1
    }
    unsafe fn getPoint(&self, index: int32, offset: *mut int32, value: *mut ParamValue) -> tresult {
        if index != 0 {
            return kInvalidArgument;
        }
        *offset = 0;
        *value = self.value.get();
        kResultOk
    }
    unsafe fn addPoint(&self, _offset: int32, value: ParamValue, index: *mut int32) -> tresult {
        self.value.set(value);
        if !index.is_null() {
            *index = 0;
        }
        kResultOk
    }
}

const MAX_CHANGES: usize = 64;

/// The block's parameter changes (pre-allocated queues; no allocation on
/// the audio path).
struct Changes {
    queues: Vec<ComWrapper<Queue>>,
    ptrs: Vec<ComPtr<IParamValueQueue>>,
    used: Cell<usize>,
}
impl Class for Changes {
    type Interfaces = (IParameterChanges,);
}
impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> int32 {
        self.used.get() as int32
    }
    unsafe fn getParameterData(&self, index: int32) -> *mut IParamValueQueue {
        if index < 0 || index as usize >= self.used.get() {
            return std::ptr::null_mut();
        }
        self.ptrs[index as usize].as_ptr()
    }
    unsafe fn addParameterData(
        &self,
        _id: *const ParamID,
        _index: *mut int32,
    ) -> *mut IParamValueQueue {
        std::ptr::null_mut()
    }
}
impl Changes {
    fn new() -> Self {
        let queues: Vec<ComWrapper<Queue>> = (0..MAX_CHANGES)
            .map(|_| {
                ComWrapper::new(Queue {
                    id: Cell::new(0),
                    value: Cell::new(0.0),
                })
            })
            .collect();
        let ptrs = queues
            .iter()
            .map(|q| q.to_com_ptr::<IParamValueQueue>().expect("queue"))
            .collect();
        Self {
            queues,
            ptrs,
            used: Cell::new(0),
        }
    }
    fn push(&self, id: ParamID, value: ParamValue) {
        let n = self.used.get();
        if let Some(q) = self.queues[..n].iter().find(|q| q.id.get() == id) {
            q.value.set(value);
        } else if n < MAX_CHANGES {
            self.queues[n].id.set(id);
            self.queues[n].value.set(value);
            self.used.set(n + 1);
        }
    }
}

/// In-memory IBStream (component → controller state transfer).
struct MemStream {
    data: Mutex<(Vec<u8>, usize)>,
}
impl Class for MemStream {
    type Interfaces = (IBStream,);
}
impl IBStreamTrait for MemStream {
    unsafe fn read(&self, buffer: *mut c_void, n: int32, read: *mut int32) -> tresult {
        let Ok(mut d) = self.data.lock() else {
            return kResultFalse;
        };
        let (ref data, ref mut pos) = *d;
        let count = (n.max(0) as usize).min(data.len().saturating_sub(*pos));
        std::ptr::copy_nonoverlapping(data.as_ptr().add(*pos), buffer as *mut u8, count);
        *pos += count;
        if !read.is_null() {
            *read = count as int32;
        }
        kResultOk
    }
    unsafe fn write(&self, buffer: *mut c_void, n: int32, written: *mut int32) -> tresult {
        let Ok(mut d) = self.data.lock() else {
            return kResultFalse;
        };
        let (ref mut data, ref mut pos) = *d;
        let n = n.max(0) as usize;
        if data.len() < *pos + n {
            data.resize(*pos + n, 0);
        }
        std::ptr::copy_nonoverlapping(buffer as *const u8, data.as_mut_ptr().add(*pos), n);
        *pos += n;
        if !written.is_null() {
            *written = n as int32;
        }
        kResultOk
    }
    unsafe fn seek(&self, pos: int64, mode: int32, result: *mut int64) -> tresult {
        let Ok(mut d) = self.data.lock() else {
            return kResultFalse;
        };
        let len = d.0.len() as i64;
        let base = match mode {
            0 => 0,
            1 => d.1 as i64,
            2 => len,
            _ => return kInvalidArgument,
        };
        let p = (base + pos).clamp(0, len);
        d.1 = p as usize;
        if !result.is_null() {
            *result = p;
        }
        kResultOk
    }
    unsafe fn tell(&self, pos: *mut int64) -> tresult {
        let Ok(d) = self.data.lock() else {
            return kResultFalse;
        };
        *pos = d.1 as i64;
        kResultOk
    }
}

/// One running VST3 effect.
pub struct Vst3Instance {
    component: ComPtr<IComponent>,
    processor: ComPtr<IAudioProcessor>,
    controller: Option<ComPtr<IEditController>>,
    separate_controller: bool,
    connected: Option<(ComPtr<IConnectionPoint>, ComPtr<IConnectionPoint>)>,
    changes: ComWrapper<Changes>,
    changes_ptr: ComPtr<IParameterChanges>,
    /// Parameter changes from the main thread (see ClapInstance).
    inbox: Mutex<Vec<(u32, f64)>>,
    _host: ComWrapper<HostApp>,
    _handler: ComWrapper<Handler>,
    channels: usize,
    max_frames: usize,
    _lib: Arc<Vst3Library>,
}

unsafe impl Send for Vst3Instance {}

impl Vst3Instance {
    pub fn new(
        lib: &Arc<Vst3Library>,
        id: &str,
        sample_rate: f64,
        max_frames: u32,
        channels: usize,
    ) -> Result<Self> {
        let cid = hex_to_cid(id)?;
        let host = ComWrapper::new(HostApp);
        let host_unknown: ComPtr<FUnknown> = host
            .to_com_ptr::<IHostApplication>()
            .ok_or_else(|| anyhow!("host"))?
            .upcast();
        let handler = ComWrapper::new(Handler);
        unsafe {
            let component: ComPtr<IComponent> = lib
                .create(&cid)
                .ok_or_else(|| anyhow!("{id}: cannot create the plug-in"))?;
            if component.initialize(host_unknown.as_ptr()) != kResultOk {
                bail!("{id}: initialize failed");
            }
            let processor = component
                .cast::<IAudioProcessor>()
                .ok_or_else(|| anyhow!("{id}: not an audio processor"))?;
            let (controller, separate) = match component.cast::<IEditController>() {
                Some(c) => (Some(c), false),
                None => {
                    let mut ccid: TUID = [0; 16];
                    if component.getControllerClassId(&mut ccid) == kResultOk {
                        match lib.create::<IEditController>(&ccid) {
                            Some(c) if c.initialize(host_unknown.as_ptr()) == kResultOk => {
                                (Some(c), true)
                            }
                            _ => (None, false),
                        }
                    } else {
                        (None, false)
                    }
                }
            };
            let mut connected = None;
            if let (Some(ctrl), true) = (&controller, separate) {
                if let (Some(a), Some(b)) = (
                    component.cast::<IConnectionPoint>(),
                    ctrl.cast::<IConnectionPoint>(),
                ) {
                    a.connect(b.as_ptr());
                    b.connect(a.as_ptr());
                    connected = Some((a, b));
                }
                // Give the controller the component's state.
                let stream = ComWrapper::new(MemStream {
                    data: Mutex::new((Vec::new(), 0)),
                });
                if let Some(s) = stream.to_com_ptr::<IBStream>() {
                    if component.getState(s.as_ptr()) == kResultOk {
                        s.seek(0, 0, std::ptr::null_mut());
                        ctrl.setComponentState(s.as_ptr());
                    }
                }
            }
            if let Some(ctrl) = &controller {
                if let Some(h) = handler.to_com_ptr::<IComponentHandler>() {
                    ctrl.setComponentHandler(h.as_ptr());
                }
            }
            let mut ins = [STEREO];
            let mut outs = [STEREO];
            processor.setBusArrangements(ins.as_mut_ptr(), 1, outs.as_mut_ptr(), 1);
            component.activateBus(0, 0, 0, 1);
            component.activateBus(0, 1, 0, 1);
            let mut setup = ProcessSetup {
                processMode: 0,
                symbolicSampleSize: 0,
                maxSamplesPerBlock: max_frames as i32,
                sampleRate: sample_rate,
            };
            if processor.setupProcessing(&mut setup) != kResultOk {
                bail!("{id}: setupProcessing failed");
            }
            if component.setActive(1) != kResultOk {
                bail!("{id}: could not be activated");
            }
            processor.setProcessing(1);
            let changes = ComWrapper::new(Changes::new());
            let changes_ptr = changes
                .to_com_ptr::<IParameterChanges>()
                .ok_or_else(|| anyhow!("changes"))?;
            Ok(Self {
                component,
                processor,
                controller,
                separate_controller: separate,
                connected,
                changes,
                changes_ptr,
                inbox: Mutex::new(Vec::with_capacity(64)),
                _host: host,
                _handler: handler,
                channels,
                max_frames: max_frames as usize,
                _lib: Arc::clone(lib),
            })
        }
    }

    /// Visible, writable parameters (values normalized 0–1).
    pub fn params(&self) -> Vec<ParamInfo> {
        let Some(c) = &self.controller else {
            return vec![];
        };
        unsafe {
            (0..c.getParameterCount())
                .filter_map(|i| {
                    let mut info: ParameterInfo = std::mem::zeroed();
                    if c.getParameterInfo(i, &mut info) != kResultOk {
                        return None;
                    }
                    if info.flags & (2 | 16) != 0 {
                        return None; // read-only or hidden
                    }
                    Some(ParamInfo {
                        id: info.id,
                        name: utf16(&info.title),
                        min: 0.0,
                        max: 1.0,
                        default: info.defaultNormalizedValue,
                        value: c.getParamNormalized(info.id),
                    })
                })
                .collect()
        }
    }

    /// Queue a parameter change (normalized) for the next block.
    pub fn set_param(&self, id: u32, value: f64) {
        let v = value.clamp(0.0, 1.0);
        if let Some(c) = &self.controller {
            unsafe { c.setParamNormalized(id, v) };
        }
        if let Ok(mut q) = self.inbox.lock() {
            if let Some(e) = q.iter_mut().find(|e| e.0 == id) {
                e.1 = v;
            } else if q.len() < 64 {
                q.push((id, v));
            }
        }
    }

    /// Process one planar block.
    pub fn process(
        &mut self,
        input: &mut [&mut [f32]],
        output: &mut [&mut [f32]],
        frames: usize,
    ) -> bool {
        if let Ok(mut q) = self.inbox.try_lock() {
            for (id, v) in q.drain(..) {
                self.changes.push(id, v);
            }
        }
        let frames = frames.min(self.max_frames);
        let ch = self.channels.min(input.len()).min(output.len()).min(8);
        let mut in_ptrs = [std::ptr::null_mut::<f32>(); 8];
        let mut out_ptrs = [std::ptr::null_mut::<f32>(); 8];
        for c in 0..ch {
            in_ptrs[c] = input[c].as_mut_ptr();
            out_ptrs[c] = output[c].as_mut_ptr();
        }
        let mut ain = AudioBusBuffers {
            numChannels: ch as i32,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: in_ptrs.as_mut_ptr(),
            },
        };
        let mut aout = AudioBusBuffers {
            numChannels: ch as i32,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: out_ptrs.as_mut_ptr(),
            },
        };
        let mut data = ProcessData {
            processMode: 0,
            symbolicSampleSize: 0,
            numSamples: frames as i32,
            numInputs: 1,
            numOutputs: 1,
            inputs: &mut ain,
            outputs: &mut aout,
            inputParameterChanges: self.changes_ptr.as_ptr(),
            outputParameterChanges: std::ptr::null_mut(),
            inputEvents: std::ptr::null_mut(),
            outputEvents: std::ptr::null_mut(),
            processContext: std::ptr::null_mut(),
        };
        let r = unsafe { self.processor.process(&mut data) };
        self.changes.used.set(0);
        r == kResultOk
    }
}

impl Drop for Vst3Instance {
    fn drop(&mut self) {
        unsafe {
            self.processor.setProcessing(0);
            self.component.setActive(0);
            if let Some((a, b)) = self.connected.take() {
                a.disconnect(b.as_ptr());
                b.disconnect(a.as_ptr());
            }
            if self.separate_controller {
                if let Some(c) = &self.controller {
                    c.terminate();
                }
            }
            self.controller = None;
            self.component.terminate();
        }
    }
}

impl Vst3Instance {
    fn platform_type(parent: &super::NativeParent) -> &'static std::ffi::CStr {
        match parent {
            super::NativeParent::X11(_) => c"X11EmbedWindowID",
            super::NativeParent::Win32(_) => c"HWND",
            super::NativeParent::Cocoa(_) => c"NSView",
        }
    }

    /// Create the plug-in's editor view; returns it with its size.
    pub fn editor_create(
        &self,
        kind: &super::NativeParent,
    ) -> Result<(ComPtr<IPlugView>, (u32, u32))> {
        let c = self
            .controller
            .as_ref()
            .ok_or_else(|| anyhow!("this plug-in has no editor"))?;
        unsafe {
            let view = ComPtr::from_raw(c.createView(c"editor".as_ptr()))
                .ok_or_else(|| anyhow!("this plug-in has no editor"))?;
            if view.isPlatformTypeSupported(Self::platform_type(kind).as_ptr()) != kResultOk {
                bail!("the plug-in's editor doesn't support this kind of window");
            }
            let mut r = ViewRect {
                left: 0,
                top: 0,
                right: 400,
                bottom: 300,
            };
            view.getSize(&mut r);
            Ok((
                view,
                (
                    ((r.right - r.left).max(50)) as u32,
                    ((r.bottom - r.top).max(30)) as u32,
                ),
            ))
        }
    }

    /// Attach `view` to `parent` (main thread).
    pub fn editor_attach(view: &ComPtr<IPlugView>, parent: super::NativeParent) -> Result<()> {
        // The frame first: Linux editors look for the run loop while attaching.
        let frame = ComWrapper::new(PlugFrame {
            timers: Default::default(),
            fds: Default::default(),
        });
        if let Some(f) = frame.to_com_ptr::<IPlugFrame>() {
            unsafe { view.setFrame(f.as_ptr()) };
        }
        FRAMES.with(|fr| fr.borrow_mut().push((view.as_ptr() as usize, frame)));
        let ptr = match parent {
            super::NativeParent::X11(id) => id as usize as *mut c_void,
            super::NativeParent::Win32(h) => h,
            super::NativeParent::Cocoa(v) => v,
        };
        if unsafe { view.attached(ptr, Self::platform_type(&parent).as_ptr()) } != kResultOk {
            Self::drop_frame(view);
            bail!("the plug-in could not attach its editor");
        }
        Ok(())
    }

    /// Detach `view` (main thread).
    pub fn editor_close(view: &ComPtr<IPlugView>) {
        unsafe { view.removed() };
        Self::drop_frame(view);
    }

    fn drop_frame(view: &ComPtr<IPlugView>) {
        unsafe { view.setFrame(std::ptr::null_mut()) };
        let key = view.as_ptr() as usize;
        let frame = FRAMES.with(|fr| {
            let mut fr = fr.borrow_mut();
            fr.iter()
                .position(|(k, _)| *k == key)
                .map(|i| fr.remove(i).1)
        });
        if let Some(f) = frame {
            super::runloop::forget(f.owner());
            f.timers.borrow_mut().clear();
            f.fds.borrow_mut().clear();
        }
    }
}

/// Standard VST3 folders.
pub fn standard_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(target_os = "linux")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".vst3"));
        }
        dirs.push("/usr/lib/vst3".into());
        dirs.push("/usr/local/lib/vst3".into());
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join("Library/Audio/Plug-Ins/VST3"));
        }
        dirs.push("/Library/Audio/Plug-Ins/VST3".into());
    }
    #[cfg(windows)]
    {
        if let Some(c) = std::env::var_os("COMMONPROGRAMFILES") {
            dirs.push(PathBuf::from(c).join("VST3"));
        }
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(
                PathBuf::from(l)
                    .join("Programs")
                    .join("Common")
                    .join("VST3"),
            );
        }
    }
    dirs
}
