//! Unified OpenGL Render API output path — one render thread per output.
//!
//! Drives mpv with `vo=libmpv` and renders each frame into the default
//! framebuffer of an OS window via `glutin` (OpenGL Core) + `mpv_render_context`.
//! A fullscreen black quad handles fade-to-black.  The render loop and the GL
//! fade are identical on every OS and for every output — only native window
//! creation differs (`window.rs`: winit on Windows/Linux, AppKit/objc2 on macOS).
//!
//! ## Thread model (per output)
//!
//! | Thread                    | Role |
//! |---------------------------|------|
//! | `cued-output-window`    | (Windows/Linux only, **one for all outputs**) winit EventLoop + window events |
//! | `cued-output-render`    | glutin context + `mpv_render_context` + render loop of one output |
//! | `cued-output-mpv-events`| overlay context log / diagnostics |

use std::ffi::{c_void, CStr, CString};
use std::num::NonZeroU32;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use anyhow::{anyhow, Result};
use glow::HasContext;
use glutin::config::ConfigTemplateBuilder;
use glutin::context::{ContextApi, ContextAttributesBuilder, NotCurrentGlContext, Version};
use glutin::display::{Display, DisplayApiPreference, GlDisplay};
use glutin::surface::{GlSurface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

use super::crossfade::{self, MixLink};
use super::motion;
use super::output::Output;
use super::slot;
use super::types::{MpvCtx, VoiceId};
use super::video_tap;
use super::window::{create_window, SendableHandles};
use crate::engine::mpv_sys::{
    MpvLib, MpvOpenglFbo, MpvOpenglInitParams, MpvRenderParam, MPV_RENDER_PARAM_API_TYPE,
    MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME, MPV_RENDER_PARAM_FLIP_Y, MPV_RENDER_PARAM_OPENGL_FBO,
    MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, MPV_RENDER_UPDATE_FRAME,
};

/// One visual layer of an output, as the compositor draws it this frame.
struct LayerDraw {
    slot_index: usize,
    voice: VoiceId,
    layer_key: u64,
    opacity: f32,
    blend_mode: i32,
    /// `u_color[4]` (`ColorAdjust::shader_params`).
    color: [f32; 20],
    /// `u_layer_xform`: the layer's motion (geometry / path fade), as the
    /// output-UV → layer-UV matrix.
    xform: [f32; 9],
    /// `u_content`: where the picture is in the layer (layer UV: x0, y0, x1,
    /// y1). Outside it — mpv's letterbox / pillarbox bars — is transparent,
    /// whatever background the libmpv build paints there.
    content: [f32; 4],
    has_new_frame: bool,
    render_ctx: *mut c_void,
    /// The slot's mpv handle (to read where it put the picture).
    mpv_ctx: *mut c_void,
}

/// The whole layer is picture (no bars known).
const FULL_AREA: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// The picture's area in a rendered frame of `w`×`h` with mpv's margins
/// (`osd-dimensions/ml|mt|mr|mb`, pixels; negative when the picture overflows
/// the frame), as layer UV — y up, the top margin at the top. Pure.
fn picture_area(w: i64, h: i64, ml: i64, mt: i64, mr: i64, mb: i64) -> [f32; 4] {
    if w <= 0 || h <= 0 {
        return FULL_AREA;
    }
    let (w, h) = (w as f32, h as f32);
    let m = |v: i64, of: f32| (v.max(0) as f32 / of).min(0.5);
    // Exact edges: pixel centres sit half a pixel in, so the picture's first
    // and last columns are inside and the bars' are not.
    [m(ml, w), m(mb, h), 1.0 - m(mr, w), 1.0 - m(mt, h)]
}

/// [`picture_area`] of the frame mpv last rendered for `ctx`; `None` before
/// it has one.
///
/// # Safety
/// `ctx` must be a live mpv handle from `lib`.
unsafe fn read_picture_area(lib: &MpvLib, ctx: *mut c_void) -> Option<[f32; 4]> {
    use super::get_prop_i64 as get;
    let w = get(lib, ctx, "osd-dimensions/w")?;
    let h = get(lib, ctx, "osd-dimensions/h")?;
    Some(picture_area(
        w,
        h,
        get(lib, ctx, "osd-dimensions/ml").unwrap_or(0),
        get(lib, ctx, "osd-dimensions/mt").unwrap_or(0),
        get(lib, ctx, "osd-dimensions/mr").unwrap_or(0),
        get(lib, ctx, "osd-dimensions/mb").unwrap_or(0),
    ))
}

/// GL side of the video tap for one output.
#[derive(Default)]
struct TapState {
    target: Option<WarpTarget>,
    pbos: [Option<glow::Buffer>; 2],
    size: (u32, u32),
    index: usize,
    primed: bool,
    sink: Option<Box<dyn video_tap::FrameSink>>,
    sink_name: String,
    /// Name whose sender could not be created (not retried every frame).
    failed_name: Option<String>,
    scratch: Vec<u8>,
}

impl TapState {
    fn is_active(&self) -> bool {
        self.target.is_some() || self.sink.is_some()
    }

    /// Free the GL objects and drop the sender (output no longer shared).
    fn release(&mut self, gl: &glow::Context) {
        self.release_buffers(gl);
        *self = TapState::default();
    }
}

/// Draw the finished frame into the tap target, start its async read-back
/// and hand the previous frame to the sender.
#[allow(clippy::too_many_arguments)]
fn tap_frame(
    gl: &glow::Context,
    tap: &mut TapState,
    compositor: &Compositor,
    fade_program: glow::Program,
    fade_vao: glow::VertexArray,
    final_tex: glow::Texture,
    alpha: u8,
    w: u32,
    h: u32,
    output: &Output,
) {
    let name = video_tap::sender_name(&output.name());
    // Rebuild the senders when the name or the NDI switch changes.
    let key = format!("{name}\u{1}{}", video_tap::send_ndi());
    if tap.sink.is_none() || tap.sink_name != key {
        if tap.failed_name.as_deref() == Some(key.as_str()) {
            return;
        }
        tap.sink = None;
        match video_tap::create_sink(&name) {
            Ok(sink) => {
                video_tap::set_status(output.id, format!("Sending as {}", sink.describe()));
                tap.sink = Some(sink);
                tap.sink_name = key;
                tap.failed_name = None;
            }
            Err(e) => {
                log::warn!("[video-tap] {name}: {e}");
                video_tap::set_status(output.id, format!("Not sending: {e}"));
                tap.failed_name = Some(key);
                return;
            }
        }
    }
    if tap.size != (w, h) {
        tap.release_buffers(gl);
        tap.size = (w, h);
    }
    if ensure_warp_target(gl, &mut tap.target, w, h).is_err() {
        return;
    }
    let bytes = (w as usize) * (h as usize) * 4;
    unsafe {
        for slot in tap.pbos.iter_mut() {
            if slot.is_none() {
                let Ok(b) = gl.create_buffer() else { return };
                gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(b));
                gl.buffer_data_size(glow::PIXEL_PACK_BUFFER, bytes as i32, glow::STREAM_READ);
                *slot = Some(b);
            }
        }
        let Some(target) = tap.target.as_ref() else {
            return;
        };
        draw_blit_into(
            gl,
            compositor.blit.0,
            compositor.blit.1,
            final_tex,
            w,
            h,
            Some(target.fbo),
        );
        if alpha > 0 {
            draw_fade_quad(gl, fade_program, fade_vao, alpha as f32 / 255.0);
        }
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(target.fbo));
        gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
        let (cur, prev) = (tap.index, 1 - tap.index);
        gl.bind_buffer(glow::PIXEL_PACK_BUFFER, tap.pbos[cur]);
        gl.read_pixels(
            0,
            0,
            w as i32,
            h as i32,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelPackData::BufferOffset(0),
        );
        if tap.primed {
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, tap.pbos[prev]);
            let ptr =
                gl.map_buffer_range(glow::PIXEL_PACK_BUFFER, 0, bytes as i32, glow::MAP_READ_BIT);
            if !ptr.is_null() {
                let src = std::slice::from_raw_parts(ptr, bytes);
                let mut out = std::mem::take(&mut tap.scratch);
                video_tap::flip_rows(src, &mut out, w, h);
                gl.unmap_buffer(glow::PIXEL_PACK_BUFFER);
                if tap.sink.as_ref().is_some_and(|s| s.wants_bgra()) {
                    video_tap::swap_red_blue(&mut out);
                }
                if let Some(sink) = tap.sink.as_mut() {
                    if let Err(e) = sink.send(w, h, &out) {
                        log::warn!("[video-tap] send: {e}");
                        video_tap::set_status(output.id, format!("Sender error: {e}"));
                    }
                }
                tap.scratch = out;
            }
        }
        gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        tap.primed = true;
        tap.index = prev;
    }
}

impl TapState {
    fn release_buffers(&mut self, gl: &glow::Context) {
        unsafe {
            if let Some(t) = self.target.take() {
                gl.delete_framebuffer(t.fbo);
                gl.delete_texture(t.tex);
            }
            for b in self.pbos.iter_mut().filter_map(Option::take) {
                gl.delete_buffer(b);
            }
        }
        self.primed = false;
        self.index = 0;
    }
}

/// `u_color` that leaves a layer unchanged.
const NO_COLOR: [f32; 20] = [
    0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.25, 0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    0.0,
];

/// The GL programs of the layer compositor.
struct Compositor {
    composite: (glow::Program, glow::VertexArray),
    mix: (glow::Program, glow::VertexArray),
    blit: (glow::Program, glow::VertexArray),
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

/// Create the native window of `output` and spawn its render thread.
///
/// Blocks until `mpv_render_context_create()` succeeds so that no `loadfile`
/// can reach mpv before the render context is live.
pub(super) fn init(
    output: &Arc<Output>,
    app_handle: &tauri::AppHandle,
    lib: Arc<MpvLib>,
    mpv_ctx: Arc<MpvCtx>,
) -> Result<()> {
    let handles = create_window(output, app_handle)?;
    output.set_surface_size(handles.width, handles.height);

    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<()>>();

    let thread = spawn_render_thread(Arc::clone(output), handles, lib, mpv_ctx, ready_tx)?;
    output.adopt_thread(thread);

    // On macOS, Tauri's NSApplication event loop hasn't started yet when setup()
    // runs. If glutin/CGL needs the run loop during context creation, blocking
    // here deadlocks: setup() waits for the render thread, the render thread
    // waits for the run loop, the run loop waits for setup() to return.
    // Solution: let the render thread initialise after the event loop starts and
    // watch for errors on a background watcher thread.
    #[cfg(target_os = "macos")]
    std::thread::Builder::new()
        .name("cued-render-watcher".into())
        .spawn(move || match ready_rx.recv() {
            Ok(Ok(())) => log::info!("[render] macOS GL context ready"),
            Ok(Err(e)) => log::error!("[render] macOS GL init failed: {e}"),
            Err(_) => log::error!("[render] macOS render thread closed before ready"),
        })
        .ok();

    #[cfg(not(target_os = "macos"))]
    ready_rx
        .recv()
        .map_err(|_| anyhow!("render thread exited before signalling ready"))??;

    Ok(())
}

// ---------------------------------------------------------------------------
// Spawn render thread
// ---------------------------------------------------------------------------

fn spawn_render_thread(
    output: Arc<Output>,
    handles: SendableHandles,
    lib: Arc<MpvLib>,
    mpv_ctx: Arc<MpvCtx>,
    ready_tx: std::sync::mpsc::Sender<Result<()>>,
) -> Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("cued-output-render".into())
        .spawn(move || {
            let label = output.name();
            if let Err(e) = render_thread_main(output, handles, lib, mpv_ctx, ready_tx) {
                log::error!("[render] output '{label}' fatal: {e}");
            }
        })
        .map_err(|e| anyhow!("spawn render thread: {e}"))
}

// ---------------------------------------------------------------------------
// Render thread
// ---------------------------------------------------------------------------

/// Picks the GL framebuffer config for the output window.
///
/// An alpha channel is only a nicety (the output window is opaque), so it is
/// requested first and dropped when the driver exposes no such config — the
/// NVIDIA proprietary stack on X11 only offers alpha-less configs for some
/// visuals, and giving up there left the whole video engine headless.
fn pick_gl_config(display: &Display, window: RawWindowHandle) -> Result<glutin::config::Config> {
    for alpha_size in [Some(8u8), None] {
        let mut template = ConfigTemplateBuilder::new().compatible_with_native_window(window);
        if let Some(bits) = alpha_size {
            template = template.with_alpha_size(bits);
        }
        let found = unsafe { display.find_configs(template.build()) }
            .map_err(|e| anyhow!("find_configs: {e}"))?
            .next();
        if let Some(config) = found {
            if alpha_size.is_none() {
                log::warn!("[render] no GL config with alpha — using an alpha-less one");
            }
            return Ok(config);
        }
    }
    Err(anyhow!("no compatible GL config found"))
}

fn render_thread_main(
    output: Arc<Output>,
    handles: SendableHandles,
    lib: Arc<MpvLib>,
    mpv_ctx: Arc<MpvCtx>,
    ready_tx: std::sync::mpsc::Sender<Result<()>>,
) -> Result<()> {
    macro_rules! try_init {
        ($expr:expr) => {
            match $expr {
                Ok(v) => v,
                Err(e) => {
                    let msg = format!("{e}");
                    let _ = ready_tx.send(Err(anyhow!("{msg}")));
                    return Err(anyhow!("{msg}"));
                }
            }
        };
    }

    // ── 1. glutin Display ────────────────────────────────────────────────────
    let display = try_init!(create_display(handles.rdh, handles.rwh));

    // ── 2. GL config ─────────────────────────────────────────────────────────
    let config = try_init!(pick_gl_config(&display, handles.rwh));

    // ── 3. Context (OpenGL Core, not yet current) ────────────────────────────
    // macOS exposes only 3.2 and 4.1 core profiles (no 3.3); request 3.2 there.
    // Our shaders are `#version 150 core`, which both 3.2 and 3.3 contexts accept.
    #[cfg(target_os = "macos")]
    let gl_version = Version::new(3, 2);
    #[cfg(not(target_os = "macos"))]
    let gl_version = Version::new(3, 3);
    let ctx_attrs = ContextAttributesBuilder::new()
        .with_context_api(ContextApi::OpenGl(Some(gl_version)))
        .build(Some(handles.rwh));
    let not_current = try_init!(unsafe {
        display
            .create_context(&config, &ctx_attrs)
            .map_err(|e| anyhow!("create_context: {e}"))
    });

    // ── 4. Window surface ─────────────────────────────────────────────────────
    let w0 = NonZeroU32::new(handles.width).unwrap_or(NonZeroU32::new(1).unwrap());
    let h0 = NonZeroU32::new(handles.height).unwrap_or(NonZeroU32::new(1).unwrap());
    let surf_attrs = SurfaceAttributesBuilder::<WindowSurface>::new()
        .with_srgb(Some(false))
        .build(handles.rwh, w0, h0);
    let surface = try_init!(unsafe {
        display
            .create_window_surface(&config, &surf_attrs)
            .map_err(|e| anyhow!("create_window_surface: {e}"))
    });

    // ── 5. Make context current on THIS thread ────────────────────────────────
    let ctx = try_init!(not_current
        .make_current(&surface)
        .map_err(|e| anyhow!("make_current: {e}")));

    // ── 6. vsync ──────────────────────────────────────────────────────────────
    // DontWait on every OS. mpv's own clock (video-sync=desync) paces playback, so
    // our swap is not the timing source — blocking on the driver's vblank only adds
    // a redundant sync point.
    //
    // Do NOT switch Linux to SwapInterval::Wait(1): on Mesa/Wayland with a weak
    // shared-memory iGPU, blocking inside eglSwapBuffers holds a driver lock for the
    // whole vblank wait, serialising this render thread's GL with WebKitGTK's
    // compositing on the main thread — which starved the Cued UI to ~1 fps for the
    // entire duration of video playback (regression seen 2026-06; reverted). Under a
    // VM with an emulated vblank the same block can stall the whole desktop.
    if let Err(e) = surface.set_swap_interval(&ctx, SwapInterval::DontWait) {
        log::warn!("[render] swap_interval: {e:?}");
    }

    // ── 7. glow GL loader ─────────────────────────────────────────────────────
    // Used only on this render thread — no Arc/sharing needed.
    let display_box = Box::new(display);
    let gl = unsafe {
        glow::Context::from_loader_function_cstr(|name| {
            display_box.get_proc_address(name) as *const _
        })
    };

    // ── 8. Fade-quad + warp shaders ───────────────────────────────────────────
    let (fade_program, fade_vao) = build_fade_shader(&gl)?;
    let (warp_program, warp_vao) = build_warp_shader(&gl)?;
    let mut mask_cache = MaskCache::default();

    // ── 9. mpv render context with OpenGL backend ─────────────────────────────
    let display_ptr = &*display_box as *const Display as *mut c_void;
    let mut gl_init = MpvOpenglInitParams {
        get_proc_address: gl_get_proc_address,
        get_proc_address_ctx: display_ptr,
    };
    let api_str = CString::new("opengl").unwrap();
    let flip_y: i32 = 1;
    let params = [
        MpvRenderParam {
            type_: MPV_RENDER_PARAM_API_TYPE,
            data: api_str.as_ptr() as *mut c_void,
        },
        MpvRenderParam {
            type_: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
            data: &mut gl_init as *mut _ as *mut c_void,
        },
        MpvRenderParam {
            type_: 0,
            data: std::ptr::null_mut(),
        },
    ];
    let mut render_ctx: *mut c_void = std::ptr::null_mut();
    let ret =
        unsafe { (lib.mpv_render_context_create)(&mut render_ctx, mpv_ctx.0, params.as_ptr()) };
    if ret < 0 {
        let _ = ready_tx.send(Err(anyhow!("mpv_render_context_create: {ret}")));
        return Err(anyhow!("mpv_render_context_create: {ret}"));
    }
    log::info!(
        "[render] mpv render context created (OpenGL {}.{} Core)",
        gl_version.major,
        gl_version.minor
    );
    let renderer = unsafe { gl.get_parameter_string(glow::RENDERER) };
    log::info!("[render] GL renderer: {renderer}");
    slot::note_gl_renderer(&renderer);
    let _ = ready_tx.send(Ok(()));

    // ── 10. Update callback ───────────────────────────────────────────────────
    let signal_ptr = Arc::as_ptr(&output.signal) as *mut c_void;
    unsafe {
        (lib.mpv_render_context_set_update_callback)(render_ctx, Some(on_mpv_update), signal_ptr);
    }

    // ── 11. Render loop ───────────────────────────────────────────────────────
    let (lock, cvar) = output.signal.as_ref();
    let mut w_px = handles.width;
    let mut h_px = handles.height;

    // Layer compositor state: the overlay context (timer OSD / Text Cue /
    // test patterns) renders into its own target like every video slot; the
    // ping-pong pair accumulates the blend stack, and the mix pair averages
    // the composites of a dissolve (allocated on the first crossfade).
    let compositor = Compositor {
        composite: build_composite_shader(&gl)?,
        mix: build_mix_shader(&gl)?,
        blit: build_blit_shader(&gl)?,
    };
    let mut overlay_target: Option<WarpTarget> = None;
    let mut slot_targets: Vec<Option<WarpTarget>> = Vec::new();
    let mut slot_valid: Vec<bool> = Vec::new();
    // Each slot's picture area (`LayerDraw::content`), re-read on new frames.
    let mut picture_areas: Vec<[f32; 4]> = Vec::new();
    let mut pingpong: [Option<WarpTarget>; 2] = [None, None];
    let mut mix_targets: [Option<WarpTarget>; 2] = [None, None];
    // Spout / Syphon tap (only allocated while this output is shared).
    let mut tap = TapState::default();

    // Opt-in output frame-rate cap (Linux).  `CUED_OUTPUT_FPS=30` makes the render
    // loop present at most ~30 fps, halving the output window's GPU compositing load so
    // a weak shared-memory iGPU keeps headroom for the WebKitGTK UI during playback.
    // Off by default (0/unset = uncapped) — it trades some video smoothness, so it is a
    // knob the operator turns on only if the UI still lags after hwdec/XWayland.
    #[cfg(target_os = "linux")]
    let min_present_interval: Option<Duration> = std::env::var("CUED_OUTPUT_FPS")
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|&fps| fps > 0)
        .map(|fps| Duration::from_micros(1_000_000 / fps as u64));
    #[cfg(target_os = "linux")]
    if let Some(iv) = min_present_interval {
        log::info!(
            "[render] output FPS cap enabled: ~{} fps",
            1_000_000 / iv.as_micros().max(1) as u64
        );
    }
    #[cfg(target_os = "linux")]
    let mut last_present = std::time::Instant::now();
    // Curtain opacity drawn last time (a change forces a redraw).
    let mut last_alpha: u8 = u8::MAX - 1;
    // Hidden last time round (being revealed forces a redraw).
    let mut last_hidden = true;
    // One more pass is owed to the video tap (see the idle check).
    let mut tap_flush = false;

    loop {
        // The output is being destroyed: hand every render context back while
        // this thread's GL context is still current, then let it go.
        if output.shutdown.load(Ordering::Acquire) {
            release_render_contexts(&lib, &output, render_ctx);
            log::info!("[render] output '{}' render thread ended", output.name());
            return Ok(());
        }

        // Create render contexts for slots the engine spawned since last pass.
        let slots = output.slots_snapshot();
        for s in &slots {
            if s.needs_render_init.swap(false, Ordering::AcqRel) {
                let mut gl_init2 = MpvOpenglInitParams {
                    get_proc_address: gl_get_proc_address,
                    get_proc_address_ctx: display_ptr,
                };
                let api_str2 = CString::new("opengl").unwrap();
                let params2 = [
                    MpvRenderParam {
                        type_: MPV_RENDER_PARAM_API_TYPE,
                        data: api_str2.as_ptr() as *mut c_void,
                    },
                    MpvRenderParam {
                        type_: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                        data: &mut gl_init2 as *mut _ as *mut c_void,
                    },
                    MpvRenderParam {
                        type_: 0,
                        data: std::ptr::null_mut(),
                    },
                ];
                let mut rc: *mut c_void = std::ptr::null_mut();
                let ret = unsafe {
                    (lib.mpv_render_context_create)(&mut rc, s.mpv_ctx.0, params2.as_ptr())
                };
                if ret < 0 {
                    log::error!("[render] slot {} render context failed: {ret}", s.index);
                } else {
                    unsafe {
                        (lib.mpv_render_context_set_update_callback)(
                            rc,
                            Some(on_mpv_update),
                            signal_ptr,
                        );
                    }
                    s.render_ctx.store(rc, Ordering::Release);
                    log::info!("[render] slot {} render context created", s.index);
                }
            }
        }

        // Per-slot opacity animations and dissolves pace the loop at 16 ms
        // just like the master fade — a crossfade between two still images
        // has no mpv frame to wake it.
        let master_animating = output
            .fade
            .lock()
            .map(|s| s.current_alpha != s.target_alpha)
            .unwrap_or(false);
        let slots_animating = slots.iter().any(slot::is_animating);
        let needs_animation = master_animating || slots_animating;
        let timeout = if needs_animation {
            Duration::from_millis(16)
        } else {
            Duration::from_millis(100)
        };

        {
            let mut ready = lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !*ready {
                let (g, _) = cvar
                    .wait_timeout(ready, timeout)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                ready = g;
            }
            *ready = false;
        }

        // Apply pending resize from the event loop / window backend.
        let new_w = output.width.load(Ordering::Relaxed).max(1);
        let new_h = output.height.load(Ordering::Relaxed).max(1);
        let resized = new_w != w_px || new_h != h_px;
        if resized {
            surface.resize(
                &ctx,
                NonZeroU32::new(new_w).unwrap(),
                NonZeroU32::new(new_h).unwrap(),
            );
            w_px = new_w;
            h_px = new_h;
        }

        let (alpha, _) = output.tick_fade();
        // The blackout curtain only needs drawing again when it changes; a
        // static curtain (idle output) is already on screen.
        let alpha_changed = alpha != last_alpha;
        last_alpha = alpha;

        // Overlay context (timer OSD / Text Cue / test patterns / win32 path).
        let flags = unsafe { (lib.mpv_render_context_update)(render_ctx) };
        let has_frame = flags & MPV_RENDER_UPDATE_FRAME != 0;
        let text_active = output.text_overlay_active.load(Ordering::Relaxed);
        // Warp params changed since the last pass — must redraw even without a
        // new mpv frame (paused video / held image), or alignment edits would
        // only show on the next frame.
        let warp_dirty = output.warp_dirty.swap(false, Ordering::Relaxed)
            || output.overlay_dirty.swap(false, Ordering::Relaxed);

        // Tick each slot: advance opacity anims, finish pending unloads, and
        // check for fresh frames.  Ticks must run even while hidden so stop
        // fades can finish, but rendering below is gated on visibility.
        let slots = output.slots_snapshot();
        let mut layers: Vec<LayerDraw> = Vec::with_capacity(slots.len());
        let mut any_slot_frame = false;
        for s in &slots {
            let rc = s.render_ctx.load(Ordering::Acquire);
            if rc.is_null() {
                continue;
            }
            let sflags = unsafe { (lib.mpv_render_context_update)(rc) };
            let s_new_frame = sflags & MPV_RENDER_UPDATE_FRAME != 0;
            let (opacity, _still_animating) = slot::tick_slot(s);
            let Some((voice, layer_key, blend_mode, color)) = s.state.lock().ok().map(|st| {
                (
                    st.voice_id,
                    st.layer_key,
                    st.blend_mode.shader_id(),
                    st.color,
                )
            }) else {
                continue;
            };
            let Some(voice) = voice else {
                if let Some(v) = slot_valid.get_mut(s.index) {
                    *v = false;
                }
                if let Some(a) = picture_areas.get_mut(s.index) {
                    *a = FULL_AREA;
                }
                continue;
            };
            any_slot_frame |= s_new_frame;
            if picture_areas.len() <= s.index {
                picture_areas.resize(s.index + 1, FULL_AREA);
            }
            // Updated after each render below (mpv knows where it put the
            // picture only once it has drawn the frame).
            let content = picture_areas[s.index];
            let layer_motion = slot::motion_frame(s, w_px, h_px);
            let xform = if layer_motion.is_identity() {
                motion::IDENTITY_MATRIX
            } else {
                motion::sample_matrix(&layer_motion, w_px, h_px)
            };
            layers.push(LayerDraw {
                slot_index: s.index,
                voice,
                layer_key,
                opacity,
                blend_mode,
                color,
                xform,
                content,
                has_new_frame: s_new_frame,
                render_ctx: rc,
                mpv_ctx: s.mpv_ctx.0,
            });
        }
        layers.sort_by_key(|l| l.layer_key);

        // Dissolves on this output (crossfades), expanded into the weighted
        // composites that render them exactly.
        let plan = crossfade::plan_dissolves(&mix_links(&slots, &layers));
        for &(slot_index, factor) in &plan.approximated {
            if let Some(layer) = layers.iter_mut().find(|l| l.slot_index == slot_index) {
                layer.opacity *= factor;
            }
        }

        // Do not commit frames while the output window is hidden.  On Wayland
        // a wl_surface.commit() with a buffer permanently maps the surface, so
        // a single frame emitted before show_output() would make the window
        // appear at startup instead of staying invisible until the operator
        // opens it.  show() sets this flag and wakes the loop so the first
        // committed frame arrives immediately when the window is revealed.
        // A hidden output still renders — offscreen only, never presented —
        // when it is shared over NDI / Spout / Syphon, so other apps get the
        // picture without a window or projector (e.g. NDI-only setups).
        let hidden = !output.visible.load(Ordering::Relaxed);
        // Just revealed: draw at once, even if nothing else changed.
        let revealed = !hidden && last_hidden;
        last_hidden = hidden;
        if hidden && !video_tap::is_shared(output.id) {
            continue;
        }
        // Skip rendering when nothing changed anywhere: no new frame from any
        // mpv, no animation, no active layers or overlay work.  Text/timer
        // overlays render unconditionally (mpv does not signal OSD-only
        // changes in idle mode).
        let idle = !has_frame
            && !any_slot_frame
            && (alpha == 0 || !alpha_changed)
            && !resized
            && !revealed
            && !text_active
            && !warp_dirty
            && !needs_animation
            && layers.is_empty()
            // A newly shared output sends one (black) frame straight away, so
            // other apps list the source before anything plays.
            && !(video_tap::is_shared(output.id) && !tap.is_active() && tap.failed_name.is_none());
        // The tap hands each frame to the sender one pass late (async
        // read-back), so after the last change one more pass delivers it —
        // otherwise other apps would keep the picture from before the change.
        if idle && !tap_flush {
            continue;
        }
        tap_flush = !idle && video_tap::is_shared(output.id);

        // Opt-in FPS cap: drop video frames arriving faster than the target interval.
        // Never throttle a fade animation or a Text overlay redraw (must stay smooth);
        // mpv wakes us again on the next frame, so the latest one still presents.
        #[cfg(target_os = "linux")]
        if let Some(iv) = min_present_interval {
            if !needs_animation && !text_active && last_present.elapsed() < iv {
                continue;
            }
        }

        // ── Size all offscreen targets ────────────────────────────────────────
        let mut targets_ok = ensure_warp_target(&gl, &mut overlay_target, w_px, h_px).is_ok();
        targets_ok &= ensure_warp_target(&gl, &mut pingpong[0], w_px, h_px).is_ok();
        targets_ok &= ensure_warp_target(&gl, &mut pingpong[1], w_px, h_px).is_ok();
        if slot_targets.len() < slots.len() {
            slot_targets.resize_with(slots.len(), || None);
            slot_valid.resize(slots.len(), false);
        }
        for l in &layers {
            if let Some(t) = slot_targets.get_mut(l.slot_index) {
                targets_ok &= ensure_warp_target(&gl, t, w_px, h_px).is_ok();
            }
        }
        if !targets_ok {
            log::warn!("[render] compositor targets unavailable — skipping frame");
            continue;
        }

        // ── Render mpv contexts into their targets ────────────────────────────
        // Overlay: render every pass **while it shows something** (timer OSD /
        // Text Cue / test pattern) — OSD-only changes never signal a new
        // frame.  While inactive it is neither rendered nor composited: mpv's
        // *idle* render clears the target to opaque black on some libmpv
        // builds (`background=none` ignored in idle — measured on 0.41-dev,
        // Windows), which would mask every video layer below.
        // All render calls pass block_for_target_time=0: the default (1) makes
        // each call sleep until *that* context's frame display time, and with
        // several contexts sharing this one thread the waits serialise — two
        // simultaneous videos stuttered even when one was fully transparent.
        // Our loop is paced by the update callbacks instead; each context just
        // hands over its current frame (video-sync=desync owns the clock).
        let mut no_block: i32 = 0;
        let overlay_on = output.overlay_active();
        if let (true, Some(t)) = (overlay_on, &overlay_target) {
            let mut fbo = MpvOpenglFbo {
                fbo: t.fbo.0.get() as i32,
                w: w_px as i32,
                h: h_px as i32,
                internal_format: 0,
            };
            let mut flip = flip_y;
            let rp = [
                MpvRenderParam {
                    type_: MPV_RENDER_PARAM_OPENGL_FBO,
                    data: &mut fbo as *mut _ as *mut c_void,
                },
                MpvRenderParam {
                    type_: MPV_RENDER_PARAM_FLIP_Y,
                    data: &mut flip as *mut _ as *mut c_void,
                },
                MpvRenderParam {
                    type_: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                    data: &mut no_block as *mut _ as *mut c_void,
                },
                MpvRenderParam {
                    type_: 0,
                    data: std::ptr::null_mut(),
                },
            ];
            let ret = unsafe { (lib.mpv_render_context_render)(render_ctx, rp.as_ptr()) };
            if ret < 0 {
                log::warn!("[render] overlay render: {ret}");
            }
        }
        let overlay_valid = overlay_on;

        for l in layers.iter_mut() {
            let needs = l.has_new_frame || !slot_valid.get(l.slot_index).copied().unwrap_or(false);
            if !needs {
                continue;
            }
            if let Some(Some(t)) = slot_targets.get(l.slot_index) {
                let mut fbo = MpvOpenglFbo {
                    fbo: t.fbo.0.get() as i32,
                    w: w_px as i32,
                    h: h_px as i32,
                    internal_format: 0,
                };
                let mut flip = flip_y;
                let rp = [
                    MpvRenderParam {
                        type_: MPV_RENDER_PARAM_OPENGL_FBO,
                        data: &mut fbo as *mut _ as *mut c_void,
                    },
                    MpvRenderParam {
                        type_: MPV_RENDER_PARAM_FLIP_Y,
                        data: &mut flip as *mut _ as *mut c_void,
                    },
                    MpvRenderParam {
                        type_: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                        data: &mut no_block as *mut _ as *mut c_void,
                    },
                    MpvRenderParam {
                        type_: 0,
                        data: std::ptr::null_mut(),
                    },
                ];
                let ret = unsafe { (lib.mpv_render_context_render)(l.render_ctx, rp.as_ptr()) };
                if ret < 0 {
                    log::warn!("[render] slot {} render: {ret}", l.slot_index);
                }
                if let Some(v) = slot_valid.get_mut(l.slot_index) {
                    *v = true;
                }
                // Where mpv put the picture in the frame it just drew.
                // SAFETY: the slot (and its handle) outlives this frame.
                if let Some(area) = unsafe { read_picture_area(&lib, l.mpv_ctx) } {
                    l.content = area;
                    if let Some(a) = picture_areas.get_mut(l.slot_index) {
                        *a = area;
                    }
                }
            }
        }

        // ── Composite the layer stack ─────────────────────────────────────────
        // Base = opaque black; each layer blends over the accumulated result.
        // A dissolve in flight composites the stack once per side and mixes
        // the pictures (crossfade.rs) — never a dip, never a cut in the bars.
        let targets = StackTargets {
            slots: &slot_targets,
            pingpong: &pingpong,
            w: w_px,
            h: h_px,
        };
        let stage = if plan.is_plain() {
            composite_stack(&gl, &compositor, &layers, &[], &targets)
        } else {
            let mixable = ensure_warp_target(&gl, &mut mix_targets[0], w_px, h_px).is_ok()
                && ensure_warp_target(&gl, &mut mix_targets[1], w_px, h_px).is_ok();
            if mixable {
                mix_dissolves(&gl, &compositor, &plan, &layers, &targets, &mix_targets)
            } else {
                log::warn!("[render] mix targets unavailable — dissolve shown unmixed");
                composite_stack(&gl, &compositor, &layers, &[], &targets)
            }
        };
        let Some((staged, free)) = stage else {
            continue;
        };
        let mut final_tex = staged;

        // Overlay (timer / text / patterns) on top — only while active.
        if overlay_valid {
            if let (Some(t), Some(dst)) = (&overlay_target, &pingpong[free]) {
                draw_composite_pass(
                    &gl,
                    compositor.composite.0,
                    compositor.composite.1,
                    final_tex,
                    t.tex,
                    0,
                    1.0,
                    &NO_COLOR,
                    &motion::IDENTITY_MATRIX,
                    &FULL_AREA,
                    w_px,
                    h_px,
                    dst.fbo,
                );
                final_tex = dst.tex;
            }
        }

        // ── Video tap (Spout / Syphon): the unwarped picture + master fade ───
        if video_tap::is_shared(output.id) {
            tap_frame(
                &gl,
                &mut tap,
                &compositor,
                fade_program,
                fade_vao,
                final_tex,
                alpha,
                w_px,
                h_px,
                &output,
            );
        } else if tap.is_active() {
            tap.release(&gl);
        }

        if hidden {
            // Shared but not shown: the frame went to the other apps only.
            // Never touch the window (presenting would reveal it on macOS);
            // still tell mpv the frames were used so its timing stays right.
            for l in &layers {
                if l.has_new_frame {
                    unsafe {
                        (lib.mpv_render_context_report_swap)(l.render_ctx);
                    }
                }
            }
            #[cfg(target_os = "linux")]
            {
                last_present = std::time::Instant::now();
            }
            continue;
        }

        // ── Present: warp (or plain blit) + master fade quad ──────────────────
        let warp = output.warp.lock().ok().and_then(|g| *g);
        match warp {
            Some(hinv) => {
                let (blend, mask) = match output.transform.lock() {
                    Ok(t) => (
                        t.blend_uniforms(),
                        mask_cache.update(&gl, t.mask_path.as_deref()),
                    ),
                    Err(_) => ([0.0, 0.0, 0.0, 0.0, 2.2], None),
                };
                draw_warp_pass(
                    &gl,
                    warp_program,
                    warp_vao,
                    final_tex,
                    &hinv,
                    &blend,
                    mask,
                    w_px,
                    h_px,
                )
            }
            None => draw_blit_pass(
                &gl,
                compositor.blit.0,
                compositor.blit.1,
                final_tex,
                w_px,
                h_px,
            ),
        }

        if alpha > 0 {
            draw_fade_quad(&gl, fade_program, fade_vao, alpha as f32 / 255.0);
        }

        if let Err(e) = surface.swap_buffers(&ctx) {
            log::warn!("[render] swap: {e:?}");
        }
        unsafe {
            (lib.mpv_render_context_report_swap)(render_ctx);
        }
        for l in &layers {
            if l.has_new_frame {
                unsafe {
                    (lib.mpv_render_context_report_swap)(l.render_ctx);
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            last_present = std::time::Instant::now();
        }
    }
}

/// Free every mpv render context of `output` — its slots' and its overlay's.
/// libmpv requires it on the GL thread, with the context current, before the
/// cores are destroyed.
fn release_render_contexts(lib: &MpvLib, output: &Output, overlay_ctx: *mut c_void) {
    for slot in output.slots_snapshot() {
        let rc = slot.render_ctx.swap(std::ptr::null_mut(), Ordering::AcqRel);
        if !rc.is_null() {
            // SAFETY: created on this thread by `mpv_render_context_create`;
            // swapped out above so nothing renders with it again.
            unsafe { (lib.mpv_render_context_free)(rc) };
        }
    }
    // SAFETY: the overlay's render context, created at the top of
    // `render_thread_main` and used by no one else.
    unsafe { (lib.mpv_render_context_free)(overlay_ctx) };
}

// ---------------------------------------------------------------------------
// GL proc-address bridge for mpv
// ---------------------------------------------------------------------------

unsafe extern "C" fn gl_get_proc_address(
    user_ctx: *mut c_void,
    name: *const std::ffi::c_char,
) -> *mut c_void {
    let display = unsafe { &*(user_ctx as *const Display) };
    let cname = unsafe { CStr::from_ptr(name) };
    display.get_proc_address(cname) as *mut c_void
}

// ---------------------------------------------------------------------------
// mpv update callback
// ---------------------------------------------------------------------------

unsafe extern "C" fn on_mpv_update(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    let signal = unsafe { &*(ctx as *const (Mutex<bool>, Condvar)) };
    if let Ok(mut ready) = signal.0.lock() {
        *ready = true;
        signal.1.notify_one();
    }
}

// ---------------------------------------------------------------------------
// Platform-specific glutin Display creation
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
fn create_display(rdh: RawDisplayHandle, _rwh: RawWindowHandle) -> Result<Display> {
    // Pass None so glutin uses its own temporary invisible window for WGL
    // extension loading — avoids double SetPixelFormat on our actual HWND.
    let display = unsafe {
        Display::new(rdh, DisplayApiPreference::WglThenEgl(None))
            .map_err(|e| anyhow!("WGL display: {e}"))?
    };
    Ok(display)
}

#[cfg(target_os = "macos")]
fn create_display(rdh: RawDisplayHandle, _rwh: RawWindowHandle) -> Result<Display> {
    let display = unsafe {
        Display::new(rdh, DisplayApiPreference::Cgl).map_err(|e| anyhow!("CGL display: {e}"))?
    };
    Ok(display)
}

#[cfg(target_os = "linux")]
fn create_display(rdh: RawDisplayHandle, _rwh: RawWindowHandle) -> Result<Display> {
    // Try EGL first (works on both X11 and Wayland), fall back to GLX (X11 only).
    let display = unsafe {
        Display::new(rdh, DisplayApiPreference::EglThenGlx(Box::new(|_| {})))
            .map_err(|e| anyhow!("EGL/GLX display: {e}"))?
    };
    Ok(display)
}

// ---------------------------------------------------------------------------
// Fade-quad shader (fullscreen black triangle)
// ---------------------------------------------------------------------------

fn build_fade_shader(gl: &glow::Context) -> Result<(glow::Program, glow::VertexArray)> {
    // `#version 150 core` is the highest GLSL accepted by macOS's 3.2 core profile,
    // and is a strict subset of what the Windows/Linux 3.3 contexts accept — one
    // shader for all three. `gl_VertexID` + const array constructors are valid in 150.
    const VERT: &str = r#"
#version 150 core
const vec2 POS[3] = vec2[3](vec2(-1,-1), vec2(3,-1), vec2(-1,3));
void main() { gl_Position = vec4(POS[gl_VertexID], 0.0, 1.0); }
"#;
    const FRAG: &str = r#"
#version 150 core
uniform float u_alpha;
out vec4 color;
void main() { color = vec4(0.0, 0.0, 0.0, u_alpha); }
"#;
    unsafe {
        let vs = gl
            .create_shader(glow::VERTEX_SHADER)
            .map_err(|e| anyhow!("{e}"))?;
        gl.shader_source(vs, VERT);
        gl.compile_shader(vs);
        if !gl.get_shader_compile_status(vs) {
            return Err(anyhow!("vert: {}", gl.get_shader_info_log(vs)));
        }

        let fs = gl
            .create_shader(glow::FRAGMENT_SHADER)
            .map_err(|e| anyhow!("{e}"))?;
        gl.shader_source(fs, FRAG);
        gl.compile_shader(fs);
        if !gl.get_shader_compile_status(fs) {
            return Err(anyhow!("frag: {}", gl.get_shader_info_log(fs)));
        }

        let prog = gl.create_program().map_err(|e| anyhow!("{e}"))?;
        gl.attach_shader(prog, vs);
        gl.attach_shader(prog, fs);
        gl.link_program(prog);
        if !gl.get_program_link_status(prog) {
            return Err(anyhow!("link: {}", gl.get_program_info_log(prog)));
        }
        gl.detach_shader(prog, vs);
        gl.delete_shader(vs);
        gl.detach_shader(prog, fs);
        gl.delete_shader(fs);

        let vao = gl.create_vertex_array().map_err(|e| anyhow!("{e}"))?;
        log::info!("[render] fade shader compiled");
        Ok((prog, vao))
    }
}

fn draw_fade_quad(gl: &glow::Context, program: glow::Program, vao: glow::VertexArray, alpha: f32) {
    unsafe {
        gl.enable(glow::BLEND);
        gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
        gl.use_program(Some(program));
        if let Some(loc) = gl.get_uniform_location(program, "u_alpha") {
            gl.uniform_1_f32(Some(&loc), alpha);
        }
        gl.bind_vertex_array(Some(vao));
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
        gl.bind_vertex_array(None);
        gl.use_program(None);
        gl.disable(glow::BLEND);
    }
}

// ---------------------------------------------------------------------------
// Output warp pass (corner pin / fine rotation)
// ---------------------------------------------------------------------------

/// Offscreen target mpv renders into when the warp is active; the warp pass
/// then samples it with the inverse homography.
struct WarpTarget {
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    w: u32,
    h: u32,
}

/// Create (or resize) the warp FBO to the current window size.
fn ensure_warp_target(
    gl: &glow::Context,
    slot: &mut Option<WarpTarget>,
    w: u32,
    h: u32,
) -> Result<()> {
    if let Some(t) = slot {
        if t.w == w && t.h == h {
            return Ok(());
        }
    }
    unsafe {
        if let Some(old) = slot.take() {
            gl.delete_framebuffer(old.fbo);
            gl.delete_texture(old.tex);
        }
        let tex = gl.create_texture().map_err(|e| anyhow!("warp tex: {e}"))?;
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            w as i32,
            h as i32,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(None),
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MIN_FILTER,
            glow::LINEAR as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MAG_FILTER,
            glow::LINEAR as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_WRAP_S,
            glow::CLAMP_TO_EDGE as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_WRAP_T,
            glow::CLAMP_TO_EDGE as i32,
        );
        gl.bind_texture(glow::TEXTURE_2D, None);

        let fbo = gl
            .create_framebuffer()
            .map_err(|e| anyhow!("warp fbo: {e}"))?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(
            glow::FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::TEXTURE_2D,
            Some(tex),
            0,
        );
        let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        if status != glow::FRAMEBUFFER_COMPLETE {
            gl.delete_framebuffer(fbo);
            gl.delete_texture(tex);
            return Err(anyhow!("warp FBO incomplete: 0x{status:x}"));
        }
        *slot = Some(WarpTarget { fbo, tex, w, h });
        log::info!("[render] warp target (re)created: {w}x{h}");
    }
    Ok(())
}

/// Fullscreen inverse-homography pass: for every window pixel, sample where in
/// the mpv frame it comes from; pixels outside the destination quad are black.
fn build_warp_shader(gl: &glow::Context) -> Result<(glow::Program, glow::VertexArray)> {
    const VERT: &str = r#"
#version 150 core
const vec2 POS[3] = vec2[3](vec2(-1,-1), vec2(3,-1), vec2(-1,3));
void main() { gl_Position = vec4(POS[gl_VertexID], 0.0, 1.0); }
"#;
    // All warp math is in y-down normalized window space ([0,1]², origin at the
    // top-left — matching the editor UI).  gl_FragCoord is y-up, so flip once
    // on input; the mpv texture is rendered with FLIP_Y (y-up), so flip once
    // more on sampling.
    const FRAG: &str = r#"
#version 150 core
uniform sampler2D u_tex;
uniform mat3  u_hinv;
uniform vec2  u_size;
uniform vec4  u_blend;       // soft-edge widths: left, right, top, bottom
uniform float u_blend_gamma;
uniform sampler2D u_mask;    // coverage in .r, rows top-down (mask.rs)
uniform bool  u_has_mask;
out vec4 color;
// Edge blend (types.rs OutputTransform::blend_factor is the CPU reference).
float ramp(float d, float w) {
    if (w <= 0.0) return 1.0;
    float u = clamp(d / w, 0.0, 1.0);
    return u < 0.5 ? 0.5 * pow(2.0 * u, 2.0) : 1.0 - 0.5 * pow(2.0 * (1.0 - u), 2.0);
}
float blend_factor(vec2 p) {
    if (u_blend == vec4(0.0)) return 1.0;
    float light = ramp(p.x, u_blend.x) * ramp(1.0 - p.x, u_blend.y)
                * ramp(p.y, u_blend.z) * ramp(1.0 - p.y, u_blend.w);
    return pow(light, 1.0 / u_blend_gamma);
}
void main() {
    vec2 win = vec2(gl_FragCoord.x / u_size.x, 1.0 - gl_FragCoord.y / u_size.y);
    vec3 t = u_hinv * vec3(win, 1.0);
    if (t.z == 0.0) { color = vec4(0.0, 0.0, 0.0, 1.0); return; }
    vec2 uv = t.xy / t.z;
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        color = vec4(0.0, 0.0, 0.0, 1.0);
    } else {
        color = texture(u_tex, vec2(uv.x, 1.0 - uv.y));
    }
    // The blend is on the projector's raster, after the warp.
    color.rgb *= blend_factor(win);
    // The mask covers the raster too: stretched over the whole output.
    if (u_has_mask) color.rgb *= texture(u_mask, win).r;
}
"#;
    unsafe {
        let vs = gl
            .create_shader(glow::VERTEX_SHADER)
            .map_err(|e| anyhow!("{e}"))?;
        gl.shader_source(vs, VERT);
        gl.compile_shader(vs);
        if !gl.get_shader_compile_status(vs) {
            return Err(anyhow!("warp vert: {}", gl.get_shader_info_log(vs)));
        }

        let fs = gl
            .create_shader(glow::FRAGMENT_SHADER)
            .map_err(|e| anyhow!("{e}"))?;
        gl.shader_source(fs, FRAG);
        gl.compile_shader(fs);
        if !gl.get_shader_compile_status(fs) {
            return Err(anyhow!("warp frag: {}", gl.get_shader_info_log(fs)));
        }

        let prog = gl.create_program().map_err(|e| anyhow!("{e}"))?;
        gl.attach_shader(prog, vs);
        gl.attach_shader(prog, fs);
        gl.link_program(prog);
        if !gl.get_program_link_status(prog) {
            return Err(anyhow!("warp link: {}", gl.get_program_info_log(prog)));
        }
        gl.detach_shader(prog, vs);
        gl.delete_shader(vs);
        gl.detach_shader(prog, fs);
        gl.delete_shader(fs);

        let vao = gl.create_vertex_array().map_err(|e| anyhow!("{e}"))?;
        log::info!("[render] warp shader compiled");
        Ok((prog, vao))
    }
}

// ---------------------------------------------------------------------------
// Layer compositor (blend stack) + plain blit
// ---------------------------------------------------------------------------

/// One blend step: `result = blend(backdrop, layer, mode, opacity)`.
///
/// The per-channel math is [`super::blend::GLSL_BLEND_FN`], whose executable
/// spec is the Rust `blend_channel` in `blend.rs` — keep them identical.
fn build_composite_shader(gl: &glow::Context) -> Result<(glow::Program, glow::VertexArray)> {
    const VERT: &str = r#"
#version 150 core
const vec2 POS[3] = vec2[3](vec2(-1,-1), vec2(3,-1), vec2(-1,3));
out vec2 v_uv;
void main() {
    gl_Position = vec4(POS[gl_VertexID], 0.0, 1.0);
    v_uv = POS[gl_VertexID] * 0.5 + 0.5;
}
"#;
    let frag = format!(
        r#"
#version 150 core
uniform sampler2D u_backdrop;
uniform sampler2D u_layer;
uniform int   u_blend_mode;
uniform float u_opacity;
uniform mat3  u_layer_xform;
uniform vec4  u_content;     // the picture's area in the layer (x0, y0, x1, y1)
// [0] brightness, contrast, saturation, hue (radians)
// [1] gamma, invert, blur radius (px), key mode (0 none, 1 chroma, 2 luma)
// [2] key colour rgb, threshold
// [3] softness, pixelate block (px), posterize levels (0 off), vignette
// [4] sepia
uniform vec4  u_color[5];
in vec2 v_uv;
out vec4 color;
{}
// Colour correction (types.rs ColorAdjust::apply is the CPU reference).
vec3 adjust(vec3 rgb) {{
    if (u_color[0] == vec4(0.0, 1.0, 1.0, 0.0) && u_color[1].xy == vec2(1.0, 0.0)
        && u_color[3].z < 2.0 && u_color[4].x <= 0.0) return rgb;
    const vec3 k = vec3(0.57735027);
    float cs = cos(u_color[0].w), sn = sin(u_color[0].w);
    rgb = rgb * cs + cross(k, rgb) * sn + k * dot(k, rgb) * (1.0 - cs);
    float luma = dot(rgb, vec3(0.2126, 0.7152, 0.0722));
    rgb = mix(vec3(luma), rgb, u_color[0].z);
    rgb = (rgb - 0.5) * u_color[0].y + 0.5 + u_color[0].x;
    rgb = pow(clamp(rgb, 0.0, 1.0), vec3(1.0 / u_color[1].x));
    if (u_color[4].x > 0.0) {{
        vec3 t = vec3(dot(rgb, vec3(0.393, 0.769, 0.189)),
                      dot(rgb, vec3(0.349, 0.686, 0.168)),
                      dot(rgb, vec3(0.272, 0.534, 0.131)));
        rgb = clamp(mix(rgb, min(t, vec3(1.0)), u_color[4].x), 0.0, 1.0);
    }}
    float levels = u_color[3].z;
    if (levels >= 2.0) rgb = clamp(floor(rgb * levels) / (levels - 1.0), 0.0, 1.0);
    if (u_color[1].y > 0.5) rgb = 1.0 - rgb;
    return rgb;
}}
// Key (ColorAdjust::key_alpha is the CPU reference): alpha multiplier.
float key_alpha(vec3 rgb) {{
    int mode = int(u_color[1].w + 0.5);
    if (mode == 0) return 1.0;
    float thr = u_color[2].w, soft = max(u_color[3].x, 1e-4);
    const vec3 L = vec3(0.2126, 0.7152, 0.0722);
    float d;
    if (mode == 2) {{
        d = dot(rgb, L);
    }} else {{
        vec3 kc = u_color[2].rgb;
        vec2 a = vec2((rgb.b - dot(rgb, L)) * 0.5389, (rgb.r - dot(rgb, L)) * 0.6350);
        vec2 kk = vec2((kc.b - dot(kc, L)) * 0.5389, (kc.r - dot(kc, L)) * 0.6350);
        float kl = max(length(kk), 1e-4);
        vec2 kn = kk / kl;
        float along = dot(a, kn);
        float perp = length(a - kn * along) / kl;
        d = max(perp, max(1.0 - along / kl, 0.0) * 0.4);
    }}
    return smoothstep(thr, thr + soft, d);
}}
// Blur: a 7×7 Gaussian-weighted tap grid spread over the radius.
vec4 sample_layer(vec2 luv) {{
    float r = u_color[1].z;
    if (r <= 0.0) return texture(u_layer, luv);
    vec2 px = r / 3.0 / vec2(textureSize(u_layer, 0));
    vec4 acc = vec4(0.0);
    float wsum = 0.0;
    for (int y = -3; y <= 3; y++) {{
        for (int x = -3; x <= 3; x++) {{
            float w = exp(-float(x * x + y * y) / 4.5);
            acc += texture(u_layer, luv + vec2(x, y) * px) * w;
            wsum += w;
        }}
    }}
    return acc / wsum;
}}
void main() {{
    vec4 b = texture(u_backdrop, v_uv);
    // Layer motion (motion.rs): where in the layer this output pixel comes
    // from.  Outside the layer is transparent, not a smeared edge.
    vec2 luv = (u_layer_xform * vec3(v_uv, 1.0)).xy;
    // Outside the layer, and in its letterbox bars, is transparent.
    bool inside = all(greaterThanEqual(luv, u_content.xy)) && all(lessThanEqual(luv, u_content.zw));
    // Pixelate: sample each block at its centre (within the picture).
    vec2 suv = luv;
    float block = u_color[3].y;
    if (block > 0.0) {{
        vec2 cell = block / vec2(textureSize(u_layer, 0));
        suv = clamp((floor(luv / cell) + 0.5) * cell, u_content.xy, u_content.zw);
    }}
    vec4 s = inside ? sample_layer(suv) : vec4(0.0);
    s.a *= key_alpha(s.rgb);
    s.rgb = adjust(s.rgb);
    // Vignette (ColorAdjust::vignette_gain is the CPU reference), across the picture.
    if (u_color[3].w > 0.0) {{
        vec2 pc = (luv - u_content.xy) / max(u_content.zw - u_content.xy, vec2(1e-6));
        float d = min(length(pc - 0.5) / 0.70711, 1.0);
        s.rgb *= 1.0 - u_color[3].w * smoothstep(0.35, 1.0, d);
    }}
    float sa = clamp(s.a * u_opacity, 0.0, 1.0);
    float ao = sa + b.a * (1.0 - sa);
    vec3 rgb = vec3(0.0);
    for (int c = 0; c < 3; c++) {{
        float blended = (1.0 - b.a) * s[c] + b.a * blend_channel(u_blend_mode, b[c], s[c]);
        rgb[c] = sa * blended + (1.0 - sa) * b.a * b[c];
    }}
    if (ao > 0.0) rgb /= ao;
    color = vec4(rgb, ao);
}}
"#,
        super::blend::GLSL_BLEND_FN,
    );
    build_program(gl, VERT, &frag, "composite")
}

/// Plain textured fullscreen blit (composite → window when no warp).
fn build_blit_shader(gl: &glow::Context) -> Result<(glow::Program, glow::VertexArray)> {
    const VERT: &str = r#"
#version 150 core
const vec2 POS[3] = vec2[3](vec2(-1,-1), vec2(3,-1), vec2(-1,3));
out vec2 v_uv;
void main() {
    gl_Position = vec4(POS[gl_VertexID], 0.0, 1.0);
    v_uv = POS[gl_VertexID] * 0.5 + 0.5;
}
"#;
    const FRAG: &str = r#"
#version 150 core
uniform sampler2D u_tex;
in vec2 v_uv;
out vec4 color;
void main() { color = vec4(texture(u_tex, v_uv).rgb, 1.0); }
"#;
    build_program(gl, VERT, FRAG, "blit")
}

/// Compile + link a program and create its (empty) VAO.
fn build_program(
    gl: &glow::Context,
    vert: &str,
    frag: &str,
    name: &str,
) -> Result<(glow::Program, glow::VertexArray)> {
    unsafe {
        let vs = gl
            .create_shader(glow::VERTEX_SHADER)
            .map_err(|e| anyhow!("{e}"))?;
        gl.shader_source(vs, vert);
        gl.compile_shader(vs);
        if !gl.get_shader_compile_status(vs) {
            return Err(anyhow!("{name} vert: {}", gl.get_shader_info_log(vs)));
        }

        let fs = gl
            .create_shader(glow::FRAGMENT_SHADER)
            .map_err(|e| anyhow!("{e}"))?;
        gl.shader_source(fs, frag);
        gl.compile_shader(fs);
        if !gl.get_shader_compile_status(fs) {
            return Err(anyhow!("{name} frag: {}", gl.get_shader_info_log(fs)));
        }

        let prog = gl.create_program().map_err(|e| anyhow!("{e}"))?;
        gl.attach_shader(prog, vs);
        gl.attach_shader(prog, fs);
        gl.link_program(prog);
        if !gl.get_program_link_status(prog) {
            return Err(anyhow!("{name} link: {}", gl.get_program_info_log(prog)));
        }
        gl.detach_shader(prog, vs);
        gl.delete_shader(vs);
        gl.detach_shader(prog, fs);
        gl.delete_shader(fs);

        let vao = gl.create_vertex_array().map_err(|e| anyhow!("{e}"))?;
        log::info!("[render] {name} shader compiled");
        Ok((prog, vao))
    }
}

/// One blend step of the layer stack into `dst_fbo`.
#[allow(clippy::too_many_arguments)]
fn draw_composite_pass(
    gl: &glow::Context,
    program: glow::Program,
    vao: glow::VertexArray,
    backdrop_tex: glow::Texture,
    layer_tex: glow::Texture,
    blend_mode: i32,
    opacity: f32,
    color: &[f32; 20],
    layer_xform: &[f32; 9],
    content: &[f32; 4],
    w: u32,
    h: u32,
    dst_fbo: glow::Framebuffer,
) {
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(dst_fbo));
        gl.viewport(0, 0, w as i32, h as i32);
        gl.disable(glow::BLEND);
        gl.use_program(Some(program));
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(backdrop_tex));
        gl.active_texture(glow::TEXTURE1);
        gl.bind_texture(glow::TEXTURE_2D, Some(layer_tex));
        if let Some(loc) = gl.get_uniform_location(program, "u_backdrop") {
            gl.uniform_1_i32(Some(&loc), 0);
        }
        if let Some(loc) = gl.get_uniform_location(program, "u_layer") {
            gl.uniform_1_i32(Some(&loc), 1);
        }
        if let Some(loc) = gl.get_uniform_location(program, "u_blend_mode") {
            gl.uniform_1_i32(Some(&loc), blend_mode);
        }
        if let Some(loc) = gl.get_uniform_location(program, "u_opacity") {
            gl.uniform_1_f32(Some(&loc), opacity);
        }
        if let Some(loc) = gl.get_uniform_location(program, "u_layer_xform") {
            gl.uniform_matrix_3_f32_slice(Some(&loc), false, layer_xform);
        }
        if let Some(loc) = gl.get_uniform_location(program, "u_color[0]") {
            gl.uniform_4_f32_slice(Some(&loc), color);
        }
        if let Some(loc) = gl.get_uniform_location(program, "u_content") {
            gl.uniform_4_f32_slice(Some(&loc), content);
        }
        gl.bind_vertex_array(Some(vao));
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
        gl.bind_vertex_array(None);
        gl.active_texture(glow::TEXTURE1);
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.use_program(None);
    }
}

/// The textures a stack composite reads and writes.
struct StackTargets<'a> {
    slots: &'a [Option<WarpTarget>],
    pingpong: &'a [Option<WarpTarget>; 2],
    w: u32,
    h: u32,
}

/// Composite every layer not in `excluded` over opaque black, ping-ponging
/// between the two buffers.  Returns the texture holding the result and the
/// index of the ping-pong buffer left free.
fn composite_stack(
    gl: &glow::Context,
    compositor: &Compositor,
    layers: &[LayerDraw],
    excluded: &[usize],
    targets: &StackTargets<'_>,
) -> Option<(glow::Texture, usize)> {
    let mut src = 0usize;
    let base = targets.pingpong[src].as_ref()?;
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(base.fbo));
        gl.viewport(0, 0, targets.w as i32, targets.h as i32);
        gl.clear_color(0.0, 0.0, 0.0, 1.0);
        gl.clear(glow::COLOR_BUFFER_BIT);
    }
    for l in layers {
        if l.opacity <= 0.0 || excluded.contains(&l.slot_index) {
            continue;
        }
        let Some(Some(layer_t)) = targets.slots.get(l.slot_index) else {
            continue;
        };
        let dst = 1 - src;
        let (Some(backdrop), Some(out)) = (&targets.pingpong[src], &targets.pingpong[dst]) else {
            continue;
        };
        draw_composite_pass(
            gl,
            compositor.composite.0,
            compositor.composite.1,
            backdrop.tex,
            layer_t.tex,
            l.blend_mode,
            l.opacity,
            &l.color,
            &l.xform,
            &l.content,
            targets.w,
            targets.h,
            out.fbo,
        );
        src = dst;
    }
    targets.pingpong[src].as_ref().map(|t| (t.tex, 1 - src))
}

/// A frame with dissolves in it: composite the stack once per pass of the
/// plan and fold each composite into a running weighted average held by the
/// mix pair.  Returns the averaged picture and a free ping-pong buffer.
fn mix_dissolves(
    gl: &glow::Context,
    compositor: &Compositor,
    plan: &crossfade::DissolvePlan,
    layers: &[LayerDraw],
    targets: &StackTargets<'_>,
    mix_targets: &[Option<WarpTarget>; 2],
) -> Option<(glow::Texture, usize)> {
    let mut average: Option<usize> = None; // mix_targets[i] holds the average so far
    let aspect = targets.w as f32 / targets.h.max(1) as f32;
    for (i, pass) in plan.passes.iter().enumerate() {
        let (composite, _) = composite_stack(gl, compositor, layers, &pass.excluded, targets)?;
        let dst = average.map_or(0, |current| 1 - current);
        let out = mix_targets[dst].as_ref()?;
        let previous = match average {
            None => composite,
            Some(current) => mix_targets[current].as_ref()?.tex,
        };
        // The shader weighs the pass per pixel (`crossfade::pass_fold_factor`).
        draw_mix_pass(
            gl,
            compositor.mix.0,
            compositor.mix.1,
            previous,
            composite,
            MixPass {
                index: i,
                in_flight: &plan.in_flight,
                aspect,
            },
            targets.w,
            targets.h,
            out.fbo,
        );
        average = Some(dst);
    }
    let picture = mix_targets[average?].as_ref()?.tex;
    Some((picture, 0))
}

/// The dissolves on this output, in slot indices: each incoming layer and the
/// outgoing layers it mixes away here.
fn mix_links(slots: &[Arc<slot::VideoSlot>], layers: &[LayerDraw]) -> Vec<MixLink> {
    let now = std::time::Instant::now();
    layers
        .iter()
        .filter_map(|l| {
            let incoming = slots.iter().find(|s| s.index == l.slot_index)?;
            let (mixed, weight, transition, softness) = slot::dissolve_of(incoming, now)?;
            let outgoing = mixed
                .iter()
                .filter_map(|voice| layers.iter().find(|o| o.voice == *voice))
                .map(|o| (o.slot_index, o.layer_key))
                .collect();
            Some(MixLink {
                incoming: l.slot_index,
                incoming_key: l.layer_key,
                outgoing,
                weight,
                transition,
                softness,
            })
        })
        .collect()
}

/// Folds one composite of a dissolve plan into the running average, weighing
/// it per pixel by the transitions in flight (dissolves, wipes, irises).
/// Both inputs are opaque (composited over black).
fn build_mix_shader(gl: &glow::Context) -> Result<(glow::Program, glow::VertexArray)> {
    const VERT: &str = r#"
#version 150 core
const vec2 POS[3] = vec2[3](vec2(-1,-1), vec2(3,-1), vec2(-1,3));
out vec2 v_uv;
void main() {
    gl_Position = vec4(POS[gl_VertexID], 0.0, 1.0);
    v_uv = POS[gl_VertexID] * 0.5 + 0.5;
}
"#;
    // The spec is crossfade::pass_fold_factor and Transition::mask.
    const FRAG: &str = r#"
#version 150 core
uniform sampler2D u_a;
uniform sampler2D u_b;
uniform int u_pass;        // index of the pass being folded in
uniform int u_links;       // transitions in flight (0..2)
uniform int u_kind[2];     // 0 = dissolve, else a wipe / iris
uniform float u_progress[2];
uniform float u_soft[2];
uniform float u_aspect;
in vec2 v_uv;
out vec4 color;
float mask(int k) {
    float p = clamp(u_progress[k], 0.0, 1.0);
    int kind = u_kind[k];
    if (kind == 0) return p;
    float s;
    if (kind == 1) s = v_uv.x;
    else if (kind == 2) s = 1.0 - v_uv.x;
    else if (kind == 3) s = v_uv.y;
    else if (kind == 4) s = 1.0 - v_uv.y;
    else if (kind == 5) {
        vec2 d = vec2((v_uv.x - 0.5) * u_aspect, v_uv.y - 0.5);
        s = length(d) / sqrt(0.25 * u_aspect * u_aspect + 0.25);
    } else s = abs(v_uv.x - 0.5) * 2.0;
    float e = clamp(u_soft[k], 0.0001, 1.0);
    float edge = p * (1.0 + e);
    return clamp((edge - s) / e, 0.0, 1.0);
}
float weight(int pass, float m0, float m1) {
    float w = 1.0;
    if (u_links > 0) w *= ((pass & 1) != 0) ? m0 : 1.0 - m0;
    if (u_links > 1) w *= ((pass & 2) != 0) ? m1 : 1.0 - m1;
    return w;
}
void main() {
    float m0 = u_links > 0 ? mask(0) : 0.0;
    float m1 = u_links > 1 ? mask(1) : 0.0;
    float before = 0.0;
    for (int p = 0; p < u_pass; p++) before += weight(p, m0, m1);
    float w = weight(u_pass, m0, m1);
    float total = before + w;
    float t = total <= 0.0 ? 0.0 : w / total;
    color = mix(texture(u_a, v_uv), texture(u_b, v_uv), t);
}
"#;
    build_program(gl, VERT, FRAG, "mix")
}

/// Which pass of a dissolve plan a mix fold is, and the transitions that
/// weigh it (see `crossfade::pass_fold_factor`).
struct MixPass<'a> {
    index: usize,
    in_flight: &'a [crossfade::Wipe],
    aspect: f32,
}

/// One fold of the dissolve average into `dst_fbo`: `mix(a, b, t)` with `t`
/// worked out per pixel from the transitions in flight.
#[allow(clippy::too_many_arguments)]
fn draw_mix_pass(
    gl: &glow::Context,
    program: glow::Program,
    vao: glow::VertexArray,
    a: glow::Texture,
    b: glow::Texture,
    pass: MixPass<'_>,
    w: u32,
    h: u32,
    dst_fbo: glow::Framebuffer,
) {
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(dst_fbo));
        gl.viewport(0, 0, w as i32, h as i32);
        gl.disable(glow::BLEND);
        gl.use_program(Some(program));
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(a));
        gl.active_texture(glow::TEXTURE1);
        gl.bind_texture(glow::TEXTURE_2D, Some(b));
        let int = |name: &str, v: i32| {
            if let Some(loc) = gl.get_uniform_location(program, name) {
                gl.uniform_1_i32(Some(&loc), v);
            }
        };
        let float = |name: &str, v: f32| {
            if let Some(loc) = gl.get_uniform_location(program, name) {
                gl.uniform_1_f32(Some(&loc), v);
            }
        };
        int("u_a", 0);
        int("u_b", 1);
        // A plan never has more than MAX_EXACT_DISSOLVES (2) in flight.
        let links = &pass.in_flight[..pass.in_flight.len().min(2)];
        int("u_pass", pass.index as i32);
        int("u_links", links.len() as i32);
        float("u_aspect", pass.aspect);
        for (k, l) in links.iter().enumerate() {
            int(&format!("u_kind[{k}]"), l.transition.shader_kind());
            float(&format!("u_progress[{k}]"), l.progress);
            float(&format!("u_soft[{k}]"), l.softness);
        }
        gl.bind_vertex_array(Some(vao));
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
        gl.bind_vertex_array(None);
        gl.active_texture(glow::TEXTURE1);
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.use_program(None);
    }
}

/// Blit the final composite to the window's default framebuffer.
fn draw_blit_pass(
    gl: &glow::Context,
    program: glow::Program,
    vao: glow::VertexArray,
    tex: glow::Texture,
    w: u32,
    h: u32,
) {
    draw_blit_into(gl, program, vao, tex, w, h, None);
}

/// [`draw_blit_pass`] into `fbo` (`None` = the window).
fn draw_blit_into(
    gl: &glow::Context,
    program: glow::Program,
    vao: glow::VertexArray,
    tex: glow::Texture,
    w: u32,
    h: u32,
    fbo: Option<glow::Framebuffer>,
) {
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, fbo);
        gl.viewport(0, 0, w as i32, h as i32);
        gl.disable(glow::BLEND);
        gl.use_program(Some(program));
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        if let Some(loc) = gl.get_uniform_location(program, "u_tex") {
            gl.uniform_1_i32(Some(&loc), 0);
        }
        gl.bind_vertex_array(Some(vao));
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
        gl.bind_vertex_array(None);
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.use_program(None);
    }
}

/// The current output's mask texture, reloaded when its path changes.
#[derive(Default)]
struct MaskCache {
    path: Option<String>,
    tex: Option<glow::Texture>,
}

impl MaskCache {
    fn update(&mut self, gl: &glow::Context, want: Option<&str>) -> Option<glow::Texture> {
        let want = want.map(str::trim).filter(|p| !p.is_empty());
        if want == self.path.as_deref() {
            return self.tex;
        }
        if let Some(t) = self.tex.take() {
            unsafe { gl.delete_texture(t) };
        }
        self.path = want.map(str::to_string);
        let Some(path) = want else {
            crate::health::clear("output-mask");
            return None;
        };
        match super::mask::load(path) {
            Ok(img) => unsafe {
                let tex = gl.create_texture().ok()?;
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::R8 as i32,
                    img.width as i32,
                    img.height as i32,
                    0,
                    glow::RED,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(&img.coverage)),
                );
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
                for (k, v) in [
                    (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                    (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                    (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                    (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                ] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
                }
                gl.bind_texture(glow::TEXTURE_2D, None);
                log::info!("Output mask loaded: {path} ({}×{})", img.width, img.height);
                crate::health::clear("output-mask");
                self.tex = Some(tex);
                self.tex
            },
            Err(e) => {
                log::warn!("Output mask {path}: {e}");
                crate::health::set(crate::health::HealthAlert::new(
                    "output-mask",
                    crate::health::HealthLevel::Warning,
                    format!("Output mask not shown — {e}"),
                ));
                None
            }
        }
    }
}

/// Draw the warp pass into the window's default framebuffer.
#[allow(clippy::too_many_arguments)]
fn draw_warp_pass(
    gl: &glow::Context,
    program: glow::Program,
    vao: glow::VertexArray,
    tex: glow::Texture,
    hinv: &[f32; 9],
    blend: &[f32; 5],
    mask: Option<glow::Texture>,
    w: u32,
    h: u32,
) {
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        gl.viewport(0, 0, w as i32, h as i32);
        gl.disable(glow::BLEND);
        gl.use_program(Some(program));
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        if let Some(loc) = gl.get_uniform_location(program, "u_tex") {
            gl.uniform_1_i32(Some(&loc), 0);
        }
        if let Some(loc) = gl.get_uniform_location(program, "u_hinv") {
            // Our matrix is row-major; transpose=true converts for GLSL.
            gl.uniform_matrix_3_f32_slice(Some(&loc), true, hinv);
        }
        if let Some(loc) = gl.get_uniform_location(program, "u_size") {
            gl.uniform_2_f32(Some(&loc), w as f32, h as f32);
        }
        if let Some(loc) = gl.get_uniform_location(program, "u_blend") {
            gl.uniform_4_f32(Some(&loc), blend[0], blend[1], blend[2], blend[3]);
        }
        if let Some(loc) = gl.get_uniform_location(program, "u_blend_gamma") {
            gl.uniform_1_f32(Some(&loc), blend[4]);
        }
        if let Some(m) = mask {
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(m));
            if let Some(loc) = gl.get_uniform_location(program, "u_mask") {
                gl.uniform_1_i32(Some(&loc), 1);
            }
            gl.active_texture(glow::TEXTURE0);
        }
        if let Some(loc) = gl.get_uniform_location(program, "u_has_mask") {
            gl.uniform_1_i32(Some(&loc), mask.is_some() as i32);
        }
        gl.bind_vertex_array(Some(vao));
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
        gl.bind_vertex_array(None);
        if mask.is_some() {
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
        }
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.use_program(None);
    }
}

#[cfg(test)]
mod picture_area_tests {
    use super::*;

    #[test]
    fn pillarbox_and_letterbox_bars_are_outside_the_picture() {
        // 4:3 in 16:9 at 1280×720: 160 px bars left and right.
        let [x0, y0, x1, y1] = picture_area(1280, 720, 160, 0, 160, 0);
        let centre = |px: f32| (px + 0.5) / 1280.0;
        assert!(
            x0 <= centre(160.0) && centre(159.0) < x0,
            "first picture column in, last bar column out"
        );
        assert!(centre(1119.0) <= x1 && x1 < centre(1120.0));
        assert_eq!((y0, y1), (0.0, 1.0));
        // 2.39:1 letterbox: top and bottom.
        let a = picture_area(1920, 1080, 0, 138, 0, 138);
        assert!(a[1] > 0.12 && a[3] < 0.88);
        // Asymmetric (panned up): the top margin is at the top (y up).
        let b = picture_area(1000, 1000, 0, 100, 0, 300);
        assert!((b[1] - 0.3).abs() < 1e-6 && (b[3] - 0.9).abs() < 1e-6);
    }

    #[test]
    fn a_picture_bigger_than_the_frame_fills_it() {
        assert_eq!(picture_area(1280, 720, -50, -10, -50, -10), FULL_AREA);
        assert_eq!(picture_area(0, 0, 10, 10, 10, 10), FULL_AREA);
        // Never inside out.
        let a = picture_area(100, 100, 90, 90, 90, 90);
        assert!(
            a[0] <= a[2] && a[1] <= a[3],
            "empty at worst, never inside out"
        );
    }
}
