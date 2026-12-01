//! The real helper process (`cued --cued-plugin-host`) with the test CLAP
//! plug-in: audio goes through it, parameters change live, and a helper
//! crash leaves the show playing dry instead of stopping it.
#[path = "common_clap.rs"]
mod common_clap;

use std::process::Command;
use std::time::{Duration, Instant};

use cued_lib::plugins::bus::{scan, PluginBus, PluginHost};
use cued_lib::plugins::helper::InsertSpec;

fn block(v: f32) -> Vec<f32> {
    vec![v; 2 * 64]
}

/// Push blocks of `v` until one comes back processed (or give up).
fn processed(bus: &PluginBus, v: f32, want: f32) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let mut b = block(v);
        if bus.process(&mut b, 2) && (b[0] - want).abs() < 1e-5 {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

#[test]
fn audio_runs_through_the_helper_and_survives_a_crash() {
    let plugin = common_clap::test_gain_plugin();
    let bus =
        PluginBus::start(Command::new(env!("CARGO_BIN_EXE_cued")), 2, 256, 48_000).expect("helper");
    let reply = bus
        .set_chain(&[InsertSpec {
            path: plugin.clone(),
            id: "com.allaccessstudio.cued.test-gain".into(),
            name: "Cued Test Gain".into(),
            params: Default::default(),
            bypass: false,
        }])
        .expect("chain");
    assert_eq!(reply["params"][0][0]["name"], "Gain");

    // Default gain 0.5: 0.8 comes back as 0.4.
    assert!(processed(&bus, 0.8, 0.4), "processed audio");
    bus.set_param(0, 1, 2.0).unwrap();
    assert!(processed(&bus, 0.8, 1.6), "live parameter change");
    bus.set_bypass(0, true).unwrap();
    assert!(processed(&bus, 0.8, 0.8), "bypass passes the signal");

    // A crash: the helper dies; blocks pass straight through, nothing blocks.
    bus.kill_helper();
    let deadline = Instant::now() + Duration::from_secs(5);
    while bus.is_alive() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!bus.is_alive());
    let mut b = block(0.3);
    let t = Instant::now();
    assert!(!bus.process(&mut b, 2));
    assert!(t.elapsed() < Duration::from_millis(5));
    assert_eq!(b[0], 0.3, "dry after a crash");
    assert!(
        bus.set_chain(&[]).is_err(),
        "commands report the stopped helper"
    );
}

#[test]
fn one_helper_hosts_several_chains_independently() {
    let gain = |v: f64| InsertSpec {
        path: common_clap::test_gain_plugin(),
        id: "com.allaccessstudio.cued.test-gain".into(),
        name: "gain".into(),
        params: [(1u32, v)].into_iter().collect(),
        bypass: false,
    };
    let host = PluginHost::start(Command::new(env!("CARGO_BIN_EXE_cued")), 48_000).expect("helper");
    let a = host.add_chain(2, 256).expect("chain a");
    let b = host.add_chain(2, 256).expect("chain b");
    a.set_chain(&[gain(2.0)]).unwrap();
    b.set_chain(&[gain(0.25), gain(2.0)]).unwrap();
    assert!(processed(&a, 0.1, 0.2), "chain a: ×2");
    assert!(processed(&b, 0.8, 0.4), "chain b: ×0.25 ×2");
    // Parameters go to the right chain.
    b.set_param(1, 1, 4.0).unwrap();
    assert!(processed(&b, 0.8, 0.8), "chain b retuned");
    assert!(processed(&a, 0.1, 0.2), "chain a untouched");
    // Removing one leaves the other running.
    drop(b);
    assert!(processed(&a, 0.3, 0.6), "chain a after b is gone");
    assert!(a.is_alive());
}

#[test]
fn scanning_isolates_each_file() {
    let bad = std::env::temp_dir().join("cued-scan-bad.clap");
    std::fs::write(&bad, b"not a plug-in").unwrap();
    // `scan` runs this executable's helper mode; point it at the app binary.
    std::env::set_var("CUED_HELPER_EXE", env!("CARGO_BIN_EXE_cued"));
    let (found, problems) = scan(&[common_clap::test_gain_plugin(), bad.clone()]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "Cued Test Gain");
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].0, bad);
}
