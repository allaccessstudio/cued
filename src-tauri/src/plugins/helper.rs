//! The plug-in helper process: `cued --cued-plugin-host <exchange> <rate>`.
//!
//! Plug-ins load here, never in the show process. The main process talks to
//! the helper with JSON lines on stdin/stdout (load chain, set parameter,
//! bypass) and swaps audio through the shared-memory [`Exchange`]. If a
//! plug-in crashes, only this process dies; the show plays on dry.
//!
//! `cued --cued-plugin-scan <file>` lists one plug-in file and exits, so a
//! plug-in that crashes while being scanned can't take down the scan either.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::clap::{ClapInstance, ClapLibrary, ParamInfo};
use super::shm::Exchange;
use super::vst3::{Vst3Instance, Vst3Library};

/// One insert in a chain (persisted with the show).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InsertSpec {
    /// The `.clap` file or bundle.
    pub path: PathBuf,
    /// CLAP plug-in id inside it.
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Parameter values by parameter id. JSON object keys are strings, so
    /// they are read back from either "12" or 12.
    #[serde(default, deserialize_with = "params_from_map")]
    pub params: std::collections::BTreeMap<u32, f64>,
    #[serde(default)]
    pub bypass: bool,
}

fn params_from_map<'de, D>(d: D) -> Result<std::collections::BTreeMap<u32, f64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error;
    let raw: std::collections::BTreeMap<String, f64> = Deserialize::deserialize(d)?;
    raw.into_iter()
        .map(|(k, v)| {
            k.trim()
                .parse::<u32>()
                .map(|k| (k, v))
                .map_err(|_| D::Error::custom(format!("bad parameter id {k}")))
        })
        .collect()
}

/// Commands from the main process.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// Host another chain, exchanging audio through the file `exchange`.
    AddChain {
        id: u32,
        exchange: PathBuf,
    },
    /// Stop and unload a chain.
    RemoveChain {
        id: u32,
    },
    SetChain {
        chain: Vec<InsertSpec>,
        /// Which chain (0: the one given on the command line).
        #[serde(default, rename = "chain_id")]
        id: u32,
    },
    SetParam {
        slot: usize,
        id: u32,
        value: f64,
        #[serde(default)]
        chain_id: u32,
    },
    Bypass {
        slot: usize,
        on: bool,
        #[serde(default)]
        chain_id: u32,
    },
    OpenEditor {
        slot: usize,
        #[serde(default)]
        chain_id: u32,
    },
    CloseEditor {
        slot: usize,
        #[serde(default)]
        chain_id: u32,
    },
    Quit,
}

/// A loaded effect of either format.
enum Effect {
    Clap(ClapInstance),
    Vst3(Vst3Instance),
}

impl Effect {
    fn params(&self) -> Vec<ParamInfo> {
        match self {
            Effect::Clap(i) => i.params(),
            Effect::Vst3(i) => i.params(),
        }
    }
    fn process(
        &mut self,
        input: &mut [&mut [f32]],
        output: &mut [&mut [f32]],
        frames: usize,
    ) -> bool {
        match self {
            Effect::Clap(i) => i.process(input, output, frames),
            Effect::Vst3(i) => i.process(input, output, frames),
        }
    }
}

/// Loaded libraries, reused across chain reloads.
#[derive(Default)]
struct Libraries {
    clap: Vec<(PathBuf, Arc<ClapLibrary>)>,
    vst3: Vec<(PathBuf, Arc<Vst3Library>)>,
}

impl Libraries {
    fn instantiate(&mut self, spec: &InsertSpec, rate: f64, max: u32) -> anyhow::Result<Effect> {
        if super::is_vst3(&spec.path) {
            let lib = match self.vst3.iter().find(|(p, _)| *p == spec.path) {
                Some((_, l)) => Arc::clone(l),
                None => {
                    let l = Vst3Library::open(&spec.path)?;
                    self.vst3.push((spec.path.clone(), Arc::clone(&l)));
                    l
                }
            };
            Ok(Effect::Vst3(Vst3Instance::new(
                &lib, &spec.id, rate, max, 2,
            )?))
        } else {
            let lib = match self.clap.iter().find(|(p, _)| *p == spec.path) {
                Some((_, l)) => Arc::clone(l),
                None => {
                    let l = ClapLibrary::open(&spec.path)?;
                    self.clap.push((spec.path.clone(), Arc::clone(&l)));
                    l
                }
            };
            Ok(Effect::Clap(ClapInstance::new(
                &lib, &spec.id, rate, max, 2,
            )?))
        }
    }
}

/// One insert, shared by the main thread (editor, parameters) and the
/// audio thread (processing). Only the audio thread calls `process`; the
/// main thread uses the `&self` methods, which are safe to call alongside it
/// (parameter changes go through a lock the audio thread only `try_lock`s;
/// editor calls go to the plug-in's main-thread API).
struct SlotCell {
    effect: std::cell::UnsafeCell<Effect>,
    bypass: std::sync::atomic::AtomicBool,
    name: String,
}
unsafe impl Send for SlotCell {}
unsafe impl Sync for SlotCell {}

impl SlotCell {
    fn effect(&self) -> &Effect {
        unsafe { &*self.effect.get() }
    }
}

type ChainList = Vec<Arc<SlotCell>>;

impl Effect {
    fn set_param_shared(&self, id: u32, v: f64) {
        match self {
            Effect::Clap(i) => i.set_param(id, v),
            Effect::Vst3(i) => i.set_param(id, v),
        }
    }
}

/// An open editor window.
struct Editor {
    slot: Arc<SlotCell>,
    window: winit::window::Window,
    vst3_view: Option<vst3::ComPtr<vst3::Steinberg::IPlugView>>,
}

impl Editor {
    fn close(self) {
        match self.slot.effect() {
            Effect::Clap(i) => i.editor_close(),
            Effect::Vst3(_) => {
                if let Some(v) = &self.vst3_view {
                    Vst3Instance::editor_close(v);
                }
            }
        }
        drop(self.window);
    }
}

enum UserEvent {
    Command(Command, std::sync::mpsc::Sender<serde_json::Value>),
}

/// One hosted chain: its plug-ins and the thread serving its audio.
struct HostedChain {
    list: Arc<arc_swap::ArcSwap<ChainList>>,
    max: usize,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

impl HostedChain {
    fn start(ex: Exchange) -> Self {
        let max = ex.max_frames();
        let list: Arc<arc_swap::ArcSwap<ChainList>> =
            Arc::new(arc_swap::ArcSwap::from_pointee(Vec::new()));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        {
            let list = Arc::clone(&list);
            let stop = Arc::clone(&stop);
            std::thread::Builder::new()
                .name("cued-plugin-audio".into())
                .spawn(move || serve_audio(ex, list, stop))
                .expect("audio thread");
        }
        Self { list, max, stop }
    }
}

struct App {
    /// Chains by id; one helper hosts every chain of the show.
    chains: std::collections::HashMap<u32, HostedChain>,
    libs: Libraries,
    rate: f64,
    /// Open editors: (chain, slot).
    editors: Vec<((u32, usize), Editor)>,
    /// Old chains waiting for the audio thread to let go before teardown.
    retired: Vec<Arc<ChainList>>,
}

/// The kind of window this platform's editors embed into.
fn platform_kind() -> super::NativeParent {
    if cfg!(windows) {
        super::NativeParent::Win32(std::ptr::null_mut())
    } else if cfg!(target_os = "macos") {
        super::NativeParent::Cocoa(std::ptr::null_mut())
    } else {
        super::NativeParent::X11(0)
    }
}

fn native_parent(window: &winit::window::Window) -> anyhow::Result<super::NativeParent> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let h = window.window_handle().map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(match h.as_raw() {
        // c_ulong is 32-bit on Windows, so the conversion isn't always a no-op.
        #[allow(clippy::useless_conversion)]
        RawWindowHandle::Xlib(x) => super::NativeParent::X11(u64::from(x.window)),
        RawWindowHandle::Xcb(x) => super::NativeParent::X11(x.window.get() as u64),
        RawWindowHandle::Win32(w) => {
            super::NativeParent::Win32(w.hwnd.get() as *mut std::ffi::c_void)
        }
        RawWindowHandle::AppKit(a) => super::NativeParent::Cocoa(a.ns_view.as_ptr()),
        _ => anyhow::bail!("plug-in editors need an X11, Windows or macOS window"),
    })
}

/// Give a plug-in editor's host window a plain dark background on X11.
/// Without one the window shows whatever was on screen beneath it until the
/// plug-in draws (some never draw the whole area). libX11 is loaded at run
/// time, so a system without it simply keeps the old look.
#[cfg(target_os = "linux")]
fn paint_x11_background(window: &winit::window::Window) {
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
    type SetBg =
        unsafe extern "C" fn(*mut std::ffi::c_void, std::ffi::c_ulong, std::ffi::c_ulong) -> i32;
    type Clear = unsafe extern "C" fn(*mut std::ffi::c_void, std::ffi::c_ulong) -> i32;
    type Flush = unsafe extern "C" fn(*mut std::ffi::c_void) -> i32;
    let (Ok(d), Ok(w)) = (window.display_handle(), window.window_handle()) else {
        return;
    };
    let (RawDisplayHandle::Xlib(d), RawWindowHandle::Xlib(w)) = (d.as_raw(), w.as_raw()) else {
        return;
    };
    let Some(display) = d.display else {
        return;
    };
    // Cued's app background (#1a1b1e) as a TrueColor pixel.
    const BG: std::ffi::c_ulong = 0x1a1b1e;
    // SAFETY: libX11 is the library winit itself uses for this window; the
    // display pointer and window id come from winit and are valid for the
    // window's lifetime, and these calls only change its background.
    unsafe {
        let Ok(lib) = libloading::Library::new("libX11.so.6") else {
            return;
        };
        let (Ok(set_bg), Ok(clear), Ok(flush)) = (
            lib.get::<SetBg>(b"XSetWindowBackground\0"),
            lib.get::<Clear>(b"XClearWindow\0"),
            lib.get::<Flush>(b"XFlush\0"),
        ) else {
            return;
        };
        set_bg(display.as_ptr(), w.window, BG);
        clear(display.as_ptr(), w.window);
        flush(display.as_ptr());
    }
}

impl App {
    fn close_editors(&mut self, chain: u32) {
        let (closing, keep): (Vec<_>, Vec<_>) =
            self.editors.drain(..).partition(|((c, _), _)| *c == chain);
        self.editors = keep;
        for (_, e) in closing {
            e.close();
        }
    }

    fn slot(&self, chain: u32, slot: usize) -> Option<Arc<SlotCell>> {
        self.chains.get(&chain)?.list.load().get(slot).cloned()
    }

    fn open_editor(
        &mut self,
        chain: u32,
        slot: usize,
        el: Option<&winit::event_loop::ActiveEventLoop>,
    ) -> anyhow::Result<serde_json::Value> {
        if let Some((_, e)) = self.editors.iter().find(|(k, _)| *k == (chain, slot)) {
            e.window.focus_window();
            return Ok(json!({ "ok": true }));
        }
        let el = el.ok_or_else(|| anyhow::anyhow!("plug-in editors need a display"))?;
        let cell = self
            .slot(chain, slot)
            .ok_or_else(|| anyhow::anyhow!("no such insert"))?;
        let kind = platform_kind();
        let (size, vst3_view) = match cell.effect() {
            Effect::Clap(i) => (i.editor_create(&kind)?, None),
            Effect::Vst3(i) => {
                let (v, size) = i.editor_create(&kind)?;
                (size, Some(v))
            }
        };
        let size: winit::dpi::Size = if cfg!(target_os = "macos") {
            winit::dpi::LogicalSize::new(size.0, size.1).into()
        } else {
            winit::dpi::PhysicalSize::new(size.0, size.1).into()
        };
        let attrs = winit::window::Window::default_attributes()
            .with_title(format!("{} — Cued", cell.name))
            .with_inner_size(size)
            .with_resizable(false);
        let window = el.create_window(attrs)?;
        #[cfg(target_os = "linux")]
        paint_x11_background(&window);
        let parent = native_parent(&window)?;
        let attached = match cell.effect() {
            Effect::Clap(i) => i.editor_attach(parent),
            Effect::Vst3(_) => {
                Vst3Instance::editor_attach(vst3_view.as_ref().expect("view"), parent)
            }
        };
        if let Err(e) = attached {
            match cell.effect() {
                Effect::Clap(i) => i.editor_close(),
                Effect::Vst3(_) => {}
            }
            return Err(e);
        }
        self.editors.push((
            (chain, slot),
            Editor {
                slot: cell,
                window,
                vst3_view,
            },
        ));
        Ok(json!({ "ok": true }))
    }

    fn handle(
        &mut self,
        cmd: Command,
        el: Option<&winit::event_loop::ActiveEventLoop>,
    ) -> serde_json::Value {
        match cmd {
            Command::Quit => std::process::exit(0),
            Command::AddChain { id, exchange } => match Exchange::open(&exchange) {
                Ok(ex) => {
                    if let Some(old) = self.chains.insert(id, HostedChain::start(ex)) {
                        self.retire(old);
                    }
                    json!({ "ok": true })
                }
                Err(e) => json!({ "error": e.to_string() }),
            },
            Command::RemoveChain { id } => {
                self.close_editors(id);
                if let Some(old) = self.chains.remove(&id) {
                    self.retire(old);
                }
                json!({ "ok": true })
            }
            Command::SetChain {
                chain: specs,
                id: chain_id,
            } => {
                let Some(max) = self.chains.get(&chain_id).map(|c| c.max) else {
                    return json!({ "error": "no such chain" });
                };
                self.close_editors(chain_id);
                let mut built: ChainList = Vec::new();
                let mut params: Vec<Vec<ParamInfo>> = Vec::new();
                let mut errors: Vec<Option<String>> = Vec::new();
                for s in &specs {
                    match self.libs.instantiate(s, self.rate, max as u32) {
                        Ok(inst) => {
                            for (id, v) in &s.params {
                                inst.set_param_shared(*id, *v);
                            }
                            let mut p = inst.params();
                            for pi in &mut p {
                                if let Some(v) = s.params.get(&pi.id) {
                                    pi.value = *v;
                                }
                            }
                            params.push(p);
                            errors.push(None);
                            built.push(Arc::new(SlotCell {
                                effect: std::cell::UnsafeCell::new(inst),
                                bypass: std::sync::atomic::AtomicBool::new(s.bypass),
                                name: if s.name.is_empty() {
                                    s.id.clone()
                                } else {
                                    s.name.clone()
                                },
                            }));
                        }
                        Err(e) => {
                            params.push(vec![]);
                            errors.push(Some(e.to_string()));
                        }
                    }
                }
                if let Some(c) = self.chains.get(&chain_id) {
                    let old = c.list.swap(Arc::new(built));
                    self.retired.push(old);
                }
                self.reap();
                json!({ "ok": true, "params": params, "errors": errors })
            }
            Command::SetParam {
                slot,
                id,
                value,
                chain_id,
            } => {
                if let Some(c) = self.slot(chain_id, slot) {
                    c.effect().set_param_shared(id, value);
                }
                json!({ "ok": true })
            }
            Command::Bypass { slot, on, chain_id } => {
                if let Some(c) = self.slot(chain_id, slot) {
                    c.bypass.store(on, std::sync::atomic::Ordering::Relaxed);
                }
                json!({ "ok": true })
            }
            Command::OpenEditor { slot, chain_id } => match self.open_editor(chain_id, slot, el) {
                Ok(v) => v,
                Err(e) => json!({ "error": e.to_string() }),
            },
            Command::CloseEditor { slot, chain_id } => {
                if let Some(i) = self
                    .editors
                    .iter()
                    .position(|(k, _)| *k == (chain_id, slot))
                {
                    self.editors.remove(i).1.close();
                }
                json!({ "ok": true })
            }
        }
    }

    /// Stop a chain's audio thread and tear its plug-ins down once it let go.
    fn retire(&mut self, c: HostedChain) {
        c.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        let old = c.list.swap(Arc::new(Vec::new()));
        self.retired.push(old);
        self.reap();
    }

    /// Tear down retired chains the audio thread no longer holds (plug-ins
    /// are destroyed on the main thread, as CLAP and VST3 require).
    fn reap(&mut self) {
        self.retired.retain(|c| Arc::strong_count(c) > 1);
    }
}

impl winit::application::ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, _el: &winit::event_loop::ActiveEventLoop) {}

    fn user_event(&mut self, el: &winit::event_loop::ActiveEventLoop, event: UserEvent) {
        let UserEvent::Command(cmd, reply) = event;
        let v = self.handle(cmd, Some(el));
        let _ = reply.send(v);
    }

    fn window_event(
        &mut self,
        _el: &winit::event_loop::ActiveEventLoop,
        id: winit::window::WindowId,
        event: winit::event::WindowEvent,
    ) {
        if let winit::event::WindowEvent::CloseRequested = event {
            if let Some(i) = self.editors.iter().position(|(_, e)| e.window.id() == id) {
                self.editors.remove(i).1.close();
            }
        }
    }

    fn about_to_wait(&mut self, el: &winit::event_loop::ActiveEventLoop) {
        self.reap();
        // Plug-in timers, descriptors and callbacks (GUIs on Linux).
        let mut wake = super::runloop::service();
        if !self.retired.is_empty() {
            let soon = std::time::Instant::now() + Duration::from_millis(20);
            wake = Some(wake.map_or(soon, |w| w.min(soon)));
        }
        el.set_control_flow(match wake {
            Some(t) => winit::event_loop::ControlFlow::WaitUntil(t),
            None => winit::event_loop::ControlFlow::Wait,
        });
    }
}

/// `exchange` "-": start with no chain (they come with `add_chain`).
fn host(exchange: &Path, rate: f64) -> i32 {
    let mut chains = std::collections::HashMap::new();
    if exchange != Path::new("-") {
        match Exchange::open(exchange) {
            Ok(ex) => {
                chains.insert(0, HostedChain::start(ex));
            }
            Err(e) => {
                eprintln!("plug-in host: {e}");
                return 2;
            }
        }
    }

    let mut app = App {
        chains,
        libs: Libraries::default(),
        rate,
        editors: Vec::new(),
        retired: Vec::new(),
    };

    // A window event loop on the main thread when there is a display.
    let event_loop = {
        let mut b = winit::event_loop::EventLoop::<UserEvent>::with_user_event();
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            // Plug-in editors on Linux embed into X11 windows.
            use winit::platform::x11::EventLoopBuilderExtX11;
            b.with_x11();
        }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || b.build()))
            .ok()
            .and_then(|r| r.ok())
    };

    match event_loop {
        Some(el) => {
            let proxy = el.create_proxy();
            spawn_control(move |cmd| {
                let (tx, rx) = std::sync::mpsc::channel();
                if proxy.send_event(UserEvent::Command(cmd, tx)).is_err() {
                    std::process::exit(0);
                }
                rx.recv()
                    .unwrap_or_else(|_| json!({ "error": "helper stopped" }))
            });
            let _ = el.run_app(&mut app);
            0
        }
        None => {
            // Headless: commands on this thread, no editors.
            let (tx, rx) =
                std::sync::mpsc::channel::<(Command, std::sync::mpsc::Sender<serde_json::Value>)>();
            spawn_control(move |cmd| {
                let (rtx, rrx) = std::sync::mpsc::channel();
                if tx.send((cmd, rtx)).is_err() {
                    std::process::exit(0);
                }
                rrx.recv()
                    .unwrap_or_else(|_| json!({ "error": "helper stopped" }))
            });
            loop {
                match rx.recv_timeout(super::runloop::TICK) {
                    Ok((cmd, reply)) => {
                        let v = app.handle(cmd, None);
                        let _ = reply.send(v);
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => app.reap(),
                    Err(_) => return 0,
                }
                // Plug-in timers and callbacks (no editors here, but
                // plug-ins may still use them).
                super::runloop::service();
            }
        }
    }
}

/// Read JSON-line commands from stdin, answer each via `run`.
fn spawn_control(run: impl Fn(Command) -> serde_json::Value + Send + 'static) {
    std::thread::Builder::new()
        .name("cued-plugin-control".into())
        .spawn(move || {
            let stdin = std::io::stdin();
            let mut out = std::io::stdout();
            for line in stdin.lock().lines() {
                let Ok(line) = line else { break };
                let reply = match serde_json::from_str::<Command>(&line) {
                    Ok(cmd) => run(cmd),
                    Err(e) => json!({ "error": e.to_string() }),
                };
                let _ = writeln!(out, "{reply}");
                let _ = out.flush();
            }
            // The show process went away.
            std::process::exit(0);
        })
        .expect("control thread");
}

/// Planar scratch for the chain (stereo: inserts run on channels 1–2).
struct Scratch {
    a: [Vec<f32>; 2],
    b: [Vec<f32>; 2],
}

fn serve_audio(
    ex: Exchange,
    chain: Arc<arc_swap::ArcSwap<ChainList>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
) {
    let max = ex.max_frames();
    let channels = ex.channels();
    let mut scratch = Scratch {
        a: [vec![0.0; max], vec![0.0; max]],
        b: [vec![0.0; max], vec![0.0; max]],
    };
    let mut idle_spins = 0u32;
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        let served = ex.serve(&mut |input: &[f32], output: &mut [f32], frames: usize| {
            output.copy_from_slice(input);
            if channels < 2 {
                return;
            }
            let list = chain.load();
            if list
                .iter()
                .all(|s| s.bypass.load(std::sync::atomic::Ordering::Relaxed))
            {
                return;
            }
            for f in 0..frames {
                scratch.a[0][f] = input[f * channels];
                scratch.a[1][f] = input[f * channels + 1];
            }
            for slot in list
                .iter()
                .filter(|s| !s.bypass.load(std::sync::atomic::Ordering::Relaxed))
            {
                let [a0, a1] = &mut scratch.a;
                let [b0, b1] = &mut scratch.b;
                // Only this thread calls `process` (see SlotCell).
                let effect = unsafe { &mut *slot.effect.get() };
                if effect.process(
                    &mut [&mut a0[..frames], &mut a1[..frames]],
                    &mut [&mut b0[..frames], &mut b1[..frames]],
                    frames,
                ) {
                    std::mem::swap(&mut scratch.a, &mut scratch.b);
                }
            }
            for f in 0..frames {
                output[f * channels] = scratch.a[0][f];
                output[f * channels + 1] = scratch.a[1][f];
            }
        });
        if served {
            idle_spins = 0;
        } else {
            idle_spins = idle_spins.saturating_add(1);
            if idle_spins < 200 {
                std::hint::spin_loop();
            } else {
                std::thread::sleep(Duration::from_micros(250));
            }
        }
    }
}

/// Entry point for the helper modes; returns the process exit code, or
/// `None` when `args` isn't a helper invocation.
pub fn run_from_args(args: &[String]) -> Option<i32> {
    match args.get(1).map(String::as_str) {
        Some("--cued-plugin-scan") => Some(scan_one(Path::new(args.get(2)?))),
        Some("--cued-plugin-host") => {
            let exchange = PathBuf::from(args.get(2)?);
            let rate: f64 = args.get(3)?.parse().ok()?;
            Some(host(&exchange, rate))
        }
        _ => None,
    }
}

fn scan_one(path: &Path) -> i32 {
    let listed = if super::is_vst3(path) {
        Vst3Library::open(path).map(|l| l.plugins())
    } else {
        ClapLibrary::open(path).map(|l| l.plugins())
    };
    let out = match listed {
        Ok(plugins) => json!({ "plugins": plugins }),
        Err(e) => json!({ "error": e.to_string() }),
    };
    println!("{out}");
    0
}

#[cfg(test)]
mod spec_tests {
    use super::*;

    #[test]
    fn insert_specs_survive_a_json_value_round_trip() {
        let mut spec = InsertSpec {
            path: "/x/Verb.clap".into(),
            id: "v".into(),
            name: "Verb".into(),
            params: Default::default(),
            bypass: true,
        };
        spec.params.insert(1, 1.64);
        spec.params.insert(42, 0.25);
        // Through a Value (how shows load) and through a string.
        let v = serde_json::to_value(&spec).unwrap();
        assert_eq!(
            serde_json::from_value::<InsertSpec>(v.clone()).unwrap(),
            spec
        );
        assert_eq!(
            serde_json::from_str::<InsertSpec>(&v.to_string()).unwrap(),
            spec
        );
    }
}
