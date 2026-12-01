//! The VST3 host against the test plug-in's VST3 class, directly and in a
//! mixed CLAP → VST3 chain inside the real helper process.
#[path = "common_clap.rs"]
mod common_clap;

use std::process::Command;
use std::time::{Duration, Instant};

use cued_lib::plugins::bus::PluginBus;
use cued_lib::plugins::helper::InsertSpec;
use cued_lib::plugins::vst3::{Vst3Instance, Vst3Library};

#[test]
fn vst3_lists_processes_and_takes_parameter_changes() {
    let lib = Vst3Library::open(&common_clap::test_gain_vst3()).expect("open VST3");
    let list = lib.plugins();
    assert_eq!(list.len(), 1);
    assert_eq!(
        (
            list[0].name.as_str(),
            list[0].format.as_str(),
            list[0].vendor.as_str()
        ),
        ("Cued Test Gain", "VST3", "Cued")
    );
    assert_eq!(list[0].id.len(), 32);

    let mut inst = Vst3Instance::new(&lib, &list[0].id, 48_000.0, 256, 2).expect("instance");
    let p = inst.params();
    assert_eq!(p.len(), 1);
    assert_eq!((p[0].name.as_str(), p[0].value), ("Gain", 0.25));

    let (mut l, mut r) = (vec![0.8f32; 32], vec![0.8f32; 32]);
    let (mut ol, mut or) = (vec![0.0f32; 32], vec![0.0f32; 32]);
    assert!(inst.process(&mut [&mut l, &mut r], &mut [&mut ol, &mut or], 32));
    assert!(
        (ol[5] - 0.4).abs() < 1e-6 && (or[5] - 0.4).abs() < 1e-6,
        "{}",
        ol[5]
    );

    inst.set_param(1, 1.0); // normalized 1.0 → ×2
    assert!(inst.process(&mut [&mut l, &mut r], &mut [&mut ol, &mut or], 32));
    assert!((ol[0] - 1.6).abs() < 1e-6, "{}", ol[0]);
    assert_eq!(inst.params()[0].value, 1.0);
}

#[test]
fn a_mixed_clap_and_vst3_chain_runs_in_the_helper() {
    let bus =
        PluginBus::start(Command::new(env!("CARGO_BIN_EXE_cued")), 2, 256, 48_000).expect("helper");
    let vst3 = common_clap::test_gain_vst3();
    let vst3_id = Vst3Library::open(&vst3).unwrap().plugins()[0].id.clone();
    let reply = bus
        .set_chain(&[
            InsertSpec {
                path: common_clap::test_gain_plugin(),
                id: "com.allaccessstudio.cued.test-gain".into(),
                name: "CLAP gain".into(),
                params: Default::default(),
                bypass: false,
            },
            InsertSpec {
                path: vst3,
                id: vst3_id,
                name: "VST3 gain".into(),
                params: Default::default(),
                bypass: false,
            },
        ])
        .expect("chain");
    assert!(
        reply["errors"][0].is_null() && reply["errors"][1].is_null(),
        "{reply}"
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut got = 0.0;
    while Instant::now() < deadline {
        let mut b = vec![0.8f32; 2 * 64];
        if bus.process(&mut b, 2) && b[0] != 0.0 {
            got = b[0];
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        (got - 0.2).abs() < 1e-5,
        "0.8 × 0.5 (CLAP) × 0.5 (VST3) = 0.2, got {got}"
    );
}
