//! Audio plug-ins (CLAP). Plug-ins run in a helper process; the audio
//! thread exchanges blocks with it through shared memory and never waits.
pub mod bus;
pub mod clap;
pub mod helper;
pub mod shm;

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
