//! VST3 side of the test plug-in: one class implementing IComponent,
//! IAudioProcessor and IEditController (a "single component" effect).
//! Parameter 1 is normalized 0–1; gain = 2 × value (default 0.25 → ×0.5).
#![allow(non_snake_case)]

use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicU64, Ordering};

use vst3::Steinberg::Vst::{
    BusDirection, BusInfo, IAudioProcessor, IAudioProcessorTrait, IComponent, IComponentHandler, IComponentTrait,
    IEditController, IEditControllerTrait, IParamValueQueueTrait, IParameterChangesTrait, IoMode, MediaType,
    ParamID, ParamValue, ParameterInfo, ProcessData, ProcessSetup, RoutingInfo, SpeakerArrangement, String128, TChar,
};
use vst3::Steinberg::{
    kInvalidArgument, kNoInterface, kNotImplemented, kResultFalse, kResultOk, int32, tresult, uint32, FIDString,
    FUnknown, IBStream, IPlugView, IPluginBase, IPluginBaseTrait, IPluginFactory, IPluginFactoryTrait, PClassInfo,
    PFactoryInfo, TBool, TUID,
};
use vst3::{Class, ComPtr, ComRef, ComWrapper, Interface};

pub const CID: TUID = vst3::uid(0x43554544, 0x54455354, 0x4741494E, 0x00000001);
const GAIN_ID: ParamID = 1;

fn copy_cstr<const N: usize>(dst: &mut [c_char; N], s: &str) {
    for (d, b) in dst.iter_mut().zip(s.bytes().chain(std::iter::once(0))) {
        *d = b as c_char;
    }
}

struct Gain {
    norm: AtomicU64,
}

impl Gain {
    fn value(&self) -> f64 {
        f64::from_bits(self.norm.load(Ordering::Relaxed))
    }
    fn set(&self, v: f64) {
        self.norm.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
}

impl Class for Gain {
    type Interfaces = (IComponent, IAudioProcessor, IEditController);
}

impl IPluginBaseTrait for Gain {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }
    unsafe fn terminate(&self) -> tresult {
        kResultOk
    }
}

impl IComponentTrait for Gain {
    unsafe fn getControllerClassId(&self, _class_id: *mut TUID) -> tresult {
        kNotImplemented
    }
    unsafe fn setIoMode(&self, _mode: IoMode) -> tresult {
        kResultOk
    }
    unsafe fn getBusCount(&self, r#type: MediaType, _dir: BusDirection) -> int32 {
        if r#type == 0 { 1 } else { 0 }
    }
    unsafe fn getBusInfo(&self, r#type: MediaType, dir: BusDirection, index: int32, bus: *mut BusInfo) -> tresult {
        if r#type != 0 || index != 0 || bus.is_null() {
            return kInvalidArgument;
        }
        let b = &mut *bus;
        b.mediaType = 0;
        b.direction = dir;
        b.channelCount = 2;
        b.busType = 0;
        b.flags = 1;
        kResultOk
    }
    unsafe fn getRoutingInfo(&self, _i: *mut RoutingInfo, _o: *mut RoutingInfo) -> tresult {
        kNotImplemented
    }
    unsafe fn activateBus(&self, _t: MediaType, _d: BusDirection, _i: int32, _s: TBool) -> tresult {
        kResultOk
    }
    unsafe fn setActive(&self, _state: TBool) -> tresult {
        kResultOk
    }
    unsafe fn setState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }
    unsafe fn getState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }
}

impl IAudioProcessorTrait for Gain {
    unsafe fn setBusArrangements(&self, _i: *mut SpeakerArrangement, ni: int32, _o: *mut SpeakerArrangement, no: int32) -> tresult {
        if ni == 1 && no == 1 { kResultOk } else { kResultFalse }
    }
    unsafe fn getBusArrangement(&self, _d: BusDirection, _i: int32, arr: *mut SpeakerArrangement) -> tresult {
        *arr = 3;
        kResultOk
    }
    unsafe fn canProcessSampleSize(&self, size: int32) -> tresult {
        if size == 0 { kResultOk } else { kResultFalse }
    }
    unsafe fn getLatencySamples(&self) -> uint32 {
        0
    }
    unsafe fn setupProcessing(&self, _setup: *mut ProcessSetup) -> tresult {
        kResultOk
    }
    unsafe fn setProcessing(&self, _state: TBool) -> tresult {
        kResultOk
    }
    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        let d = &*data;
        if let Some(changes) = ComRef::from_raw(d.inputParameterChanges) {
            for i in 0..changes.getParameterCount() {
                if let Some(q) = ComRef::from_raw(changes.getParameterData(i)) {
                    let n = q.getPointCount();
                    if q.getParameterId() == GAIN_ID && n > 0 {
                        let (mut off, mut v) = (0, 0.0);
                        if q.getPoint(n - 1, &mut off, &mut v) == kResultOk {
                            self.set(v);
                        }
                    }
                }
            }
        }
        if d.numInputs < 1 || d.numOutputs < 1 || d.numSamples <= 0 {
            return kResultOk;
        }
        let gain = (self.value() * 2.0) as f32;
        let input = &*d.inputs;
        let output = &*d.outputs;
        let ch = input.numChannels.min(output.numChannels) as usize;
        for c in 0..ch {
            let i = *input.__field0.channelBuffers32.add(c);
            let o = *output.__field0.channelBuffers32.add(c);
            for f in 0..d.numSamples as usize {
                *o.add(f) = *i.add(f) * gain;
            }
        }
        kResultOk
    }
    unsafe fn getTailSamples(&self) -> uint32 {
        0
    }
}

impl IEditControllerTrait for Gain {
    unsafe fn setComponentState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }
    unsafe fn setState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }
    unsafe fn getState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }
    unsafe fn getParameterCount(&self) -> int32 {
        1
    }
    unsafe fn getParameterInfo(&self, index: int32, info: *mut ParameterInfo) -> tresult {
        if index != 0 {
            return kInvalidArgument;
        }
        let i = &mut *info;
        *i = std::mem::zeroed();
        i.id = GAIN_ID;
        for (d, c) in i.title.iter_mut().zip("Gain".encode_utf16().chain(std::iter::once(0))) {
            *d = c as TChar;
        }
        i.defaultNormalizedValue = 0.25;
        i.flags = 1; // kCanAutomate
        kResultOk
    }
    unsafe fn getParamStringByValue(&self, _id: ParamID, _v: ParamValue, _s: *mut String128) -> tresult {
        kNotImplemented
    }
    unsafe fn getParamValueByString(&self, _id: ParamID, _s: *mut TChar, _v: *mut ParamValue) -> tresult {
        kNotImplemented
    }
    unsafe fn normalizedParamToPlain(&self, _id: ParamID, v: ParamValue) -> ParamValue {
        v * 2.0
    }
    unsafe fn plainParamToNormalized(&self, _id: ParamID, v: ParamValue) -> ParamValue {
        v / 2.0
    }
    unsafe fn getParamNormalized(&self, id: ParamID) -> ParamValue {
        if id == GAIN_ID { self.value() } else { 0.0 }
    }
    unsafe fn setParamNormalized(&self, id: ParamID, v: ParamValue) -> tresult {
        if id == GAIN_ID {
            self.set(v);
        }
        kResultOk
    }
    unsafe fn setComponentHandler(&self, _h: *mut IComponentHandler) -> tresult {
        kResultOk
    }
    unsafe fn createView(&self, _name: FIDString) -> *mut IPlugView {
        ComWrapper::new(View::default()).to_com_ptr::<IPlugView>().map_or(std::ptr::null_mut(), |p| p.into_raw())
    }
}

/// Editor view: logs attach/remove; no drawing. On attach it registers a
/// timer with the frame's run loop, as Linux editors do.
#[derive(Default)]
struct View {
    frame: std::cell::Cell<*mut vst3::Steinberg::IPlugFrame>,
    timer: std::cell::RefCell<Option<ComWrapper<Tick>>>,
}
impl Class for View {
    type Interfaces = (IPlugView,);
}

struct Tick;
impl Class for Tick {
    type Interfaces = (vst3::Steinberg::Linux::ITimerHandler,);
}
impl vst3::Steinberg::Linux::ITimerHandlerTrait for Tick {
    unsafe fn onTimer(&self) {
        crate::gui_log("vst3 timer");
    }
}

impl View {
    unsafe fn run_loop(&self) -> Option<vst3::ComPtr<vst3::Steinberg::Linux::IRunLoop>> {
        let frame = vst3::ComRef::from_raw(self.frame.get())?;
        frame.cast::<vst3::Steinberg::Linux::IRunLoop>()
    }
}
impl vst3::Steinberg::IPlugViewTrait for View {
    unsafe fn isPlatformTypeSupported(&self, _t: FIDString) -> tresult {
        kResultOk
    }
    unsafe fn attached(&self, parent: *mut c_void, t: FIDString) -> tresult {
        crate::gui_log(&format!("vst3 attached {} {}", std::ffi::CStr::from_ptr(t).to_string_lossy(), parent as usize));
        use vst3::Steinberg::Linux::IRunLoopTrait;
        if let Some(rl) = self.run_loop() {
            let tick = ComWrapper::new(Tick);
            if let Some(h) = tick.to_com_ptr::<vst3::Steinberg::Linux::ITimerHandler>() {
                rl.registerTimer(h.as_ptr(), 20);
            }
            *self.timer.borrow_mut() = Some(tick);
        }
        kResultOk
    }
    unsafe fn removed(&self) -> tresult {
        crate::gui_log("vst3 removed");
        use vst3::Steinberg::Linux::IRunLoopTrait;
        if let (Some(rl), Some(tick)) = (self.run_loop(), self.timer.borrow_mut().take()) {
            if let Some(h) = tick.to_com_ptr::<vst3::Steinberg::Linux::ITimerHandler>() {
                rl.unregisterTimer(h.as_ptr());
            }
        }
        kResultOk
    }
    unsafe fn onWheel(&self, _d: f32) -> tresult {
        kResultFalse
    }
    unsafe fn onKeyDown(&self, _k: u16, _c: i16, _m: i16) -> tresult {
        kResultFalse
    }
    unsafe fn onKeyUp(&self, _k: u16, _c: i16, _m: i16) -> tresult {
        kResultFalse
    }
    unsafe fn getSize(&self, size: *mut vst3::Steinberg::ViewRect) -> tresult {
        *size = vst3::Steinberg::ViewRect { left: 0, top: 0, right: 360, bottom: 240 };
        kResultOk
    }
    unsafe fn onSize(&self, _s: *mut vst3::Steinberg::ViewRect) -> tresult {
        kResultOk
    }
    unsafe fn onFocus(&self, _s: TBool) -> tresult {
        kResultOk
    }
    unsafe fn setFrame(&self, f: *mut vst3::Steinberg::IPlugFrame) -> tresult {
        self.frame.set(f);
        kResultOk
    }
    unsafe fn canResize(&self) -> tresult {
        kResultFalse
    }
    unsafe fn checkSizeConstraint(&self, _r: *mut vst3::Steinberg::ViewRect) -> tresult {
        kResultOk
    }
}

struct Factory;

impl Class for Factory {
    type Interfaces = (IPluginFactory,);
}

impl IPluginFactoryTrait for Factory {
    unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
        let i = &mut *info;
        *i = std::mem::zeroed();
        copy_cstr(&mut i.vendor, "Cued");
        kResultOk
    }
    unsafe fn countClasses(&self) -> int32 {
        1
    }
    unsafe fn getClassInfo(&self, index: int32, info: *mut PClassInfo) -> tresult {
        if index != 0 {
            return kInvalidArgument;
        }
        let i = &mut *info;
        i.cid = CID;
        i.cardinality = 0x7FFF_FFFF;
        copy_cstr(&mut i.category, "Audio Module Class");
        copy_cstr(&mut i.name, "Cued Test Gain");
        kResultOk
    }
    unsafe fn createInstance(&self, cid: FIDString, iid: FIDString, obj: *mut *mut c_void) -> tresult {
        *obj = std::ptr::null_mut();
        if *(cid as *const TUID) != CID {
            return kNoInterface;
        }
        let gain = ComWrapper::new(Gain { norm: AtomicU64::new(0.25f64.to_bits()) });
        let unknown: ComPtr<FUnknown> = gain.to_com_ptr::<IComponent>().expect("IComponent").upcast();
        let ptr = unknown.as_ptr();
        ((*(*ptr).vtbl).queryInterface)(ptr, iid as *const TUID, obj)
    }
}

#[no_mangle]
pub extern "system" fn GetPluginFactory() -> *mut IPluginFactory {
    ComWrapper::new(Factory).to_com_ptr::<IPluginFactory>().map_or(std::ptr::null_mut(), |p| p.into_raw())
}
#[no_mangle]
pub extern "C" fn ModuleEntry(_h: *mut c_void) -> bool {
    true
}
#[no_mangle]
pub extern "C" fn ModuleExit() -> bool {
    true
}
#[no_mangle]
pub extern "system" fn InitDll() -> bool {
    true
}
#[no_mangle]
pub extern "system" fn ExitDll() -> bool {
    true
}
#[no_mangle]
pub extern "C" fn bundleEntry(_b: *mut c_void) -> bool {
    true
}
#[no_mangle]
pub extern "C" fn bundleExit() -> bool {
    true
}

#[allow(dead_code)]
fn _iface_check() {
    let _ = IPluginBase::IID;
}
