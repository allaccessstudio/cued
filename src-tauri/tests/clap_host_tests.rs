//! The CLAP host against a real (test) plug-in: discovery, parameters,
//! processing and parameter changes.
#[path = "common_clap.rs"]
mod common_clap;

use cued_lib::plugins::clap::{ClapInstance, ClapLibrary};

#[test]
fn loads_lists_and_processes_with_parameter_changes() {
    let lib = ClapLibrary::open(&common_clap::test_gain_plugin()).expect("open test plug-in");
    let list = lib.plugins();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "Cued Test Gain");
    assert!(list[0].features.contains(&"audio-effect".to_string()));

    let mut inst = ClapInstance::new(&lib, &list[0].id, 48_000.0, 256, 2).expect("instance");
    let params = inst.params();
    assert_eq!(params.len(), 1);
    assert_eq!((params[0].name.as_str(), params[0].value), ("Gain", 0.5));

    let mut l = vec![0.8f32; 64];
    let mut r = vec![-0.4f32; 64];
    let mut ol = vec![0.0f32; 64];
    let mut or = vec![0.0f32; 64];
    assert!(inst.process(&mut [&mut l, &mut r], &mut [&mut ol, &mut or], 64));
    assert!(ol.iter().all(|v| (v - 0.4).abs() < 1e-6) && or.iter().all(|v| (v + 0.2).abs() < 1e-6));

    inst.set_param(1, 2.0);
    assert!(inst.process(&mut [&mut l, &mut r], &mut [&mut ol, &mut or], 64));
    assert!(
        (ol[0] - 1.6).abs() < 1e-6,
        "parameter change applied: {}",
        ol[0]
    );
    assert_eq!(inst.params()[0].value, 2.0);
}

#[test]
fn a_file_that_is_not_a_plugin_is_an_error() {
    let not = std::env::temp_dir().join("cued-not-a-plugin.clap");
    std::fs::write(&not, b"nope").unwrap();
    assert!(ClapLibrary::open(&not).is_err());
}
