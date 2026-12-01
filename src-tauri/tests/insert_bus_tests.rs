//! A patch's effects bus backed by the real plug-in helper: audio mixed into
//! the bus comes out processed on the patch's channels only.
#[path = "common_clap.rs"]
mod common_clap;

use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cued_lib::plugins::bus::PluginBus;
use cued_lib::plugins::helper::InsertSpec;
use cued_lib::plugins::insert_bus::{
    rt_begin, rt_bus_for, rt_finish, set_buses, BusKey, InsertBus,
};
use uuid::Uuid;

#[test]
fn a_patch_bus_runs_through_the_plugin_helper_to_the_patch_channels() {
    let bus = PluginBus::start(Command::new(env!("CARGO_BIN_EXE_cued")), 2, 1024, 48_000)
        .expect("helper");
    bus.set_chain(&[InsertSpec {
        path: common_clap::test_gain_plugin(),
        id: "com.allaccessstudio.cued.test-gain".into(),
        name: "gain".into(),
        params: Default::default(),
        bypass: false,
    }])
    .expect("chain");
    let patch = Uuid::new_v4();
    set_buses(vec![Arc::new(InsertBus::new(
        BusKey::Patch(patch),
        bus.clone(),
        2,
        3,
        None,
    ))]);

    // Callbacks of 64 frames on a 4-channel device; a voice on the patch
    // adds 0.8 to every frame until processed audio comes back (×0.5 = 0.4).
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut got = None;
    while Instant::now() < deadline && got.is_none() {
        let mut out = vec![0.0f32; 64 * 4];
        let list = rt_begin(64);
        let b = rt_bus_for(&list, None, Some(patch)).expect("bus");
        for f in 0..64 {
            b.rt_add(f, 0.8, 0.8);
        }
        rt_finish(&list, &mut out, 4, 64);
        if out[2] > 0.0 {
            got = Some(out);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let out = got.expect("processed audio arrived");
    assert!(
        (out[2] - 0.4).abs() < 1e-5 && (out[3] - 0.4).abs() < 1e-5,
        "{:?}",
        &out[..4]
    );
    assert_eq!((out[0], out[1]), (0.0, 0.0), "only the patch's channels");
    set_buses(vec![]);
}
