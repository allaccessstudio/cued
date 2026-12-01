//! Audio plug-ins (CLAP). Plug-ins run in a helper process; the audio
//! thread exchanges blocks with it through shared memory and never waits.
pub mod bus;
pub mod clap;
pub mod helper;
pub mod insert_bus;
pub mod runloop;
pub mod shm;
pub mod vst3;

use std::sync::Arc;

use arc_swap::ArcSwapOption;

/// The main output's insert chain (None = no plug-ins).
pub static OUTPUT_BUS: ArcSwapOption<bus::PluginBus> = ArcSwapOption::const_empty();

/// Audio thread: run the main output through its inserts (wait-free).
#[inline]
pub fn process_output(buf: &mut [f32], channels: usize) {
    let guard = OUTPUT_BUS.load();
    if let Some(bus) = guard.as_ref() {
        bus.process(buf, channels);
    }
}

/// Install or remove the output bus.
pub fn set_output_bus(bus: Option<Arc<bus::PluginBus>>) {
    OUTPUT_BUS.store(bus);
}

/// Every folder plug-ins are found in (CLAP and VST3 standard locations).
pub fn plugin_dirs() -> Vec<std::path::PathBuf> {
    let mut d = clap::standard_dirs();
    d.extend(vst3::standard_dirs());
    d
}

/// Whether `path` is a VST3 plug-in (by extension).
pub fn is_vst3(path: &std::path::Path) -> bool {
    path.extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("vst3"))
}

/// A native window a plug-in editor embeds into.
#[derive(Debug, Clone, Copy)]
pub enum NativeParent {
    /// X11 window id.
    X11(u64),
    /// Win32 HWND.
    Win32(*mut std::ffi::c_void),
    /// AppKit NSView.
    Cocoa(*mut std::ffi::c_void),
}
