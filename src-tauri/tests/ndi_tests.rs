//! NDI output through a runtime loaded at run time. A stand-in runtime
//! (tests/fixtures/fake-ndi) records each call, so the test needs no NDI
//! installation and contains no NDI code.
use std::path::PathBuf;

use cued_lib::engine::output_engine::ndi::{runtime_version, NdiSender};
use cued_lib::engine::output_engine::video_tap::FrameSink;

fn fake_runtime() -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let target = root.join("target").join("fake-ndi");
    let status = std::process::Command::new(env!("CARGO"))
        .args(["build", "--quiet", "--manifest-path"])
        .arg(root.join("tests/fixtures/fake-ndi/Cargo.toml"))
        .env("CARGO_TARGET_DIR", &target)
        .status()
        .expect("run cargo for the fake runtime");
    assert!(status.success());
    let file = if cfg!(windows) {
        "cued_fake_ndi.dll"
    } else if cfg!(target_os = "macos") {
        "libcued_fake_ndi.dylib"
    } else {
        "libcued_fake_ndi.so"
    };
    target.join("debug").join(file)
}

#[test]
fn shared_frames_go_to_the_ndi_runtime() {
    let log = std::env::temp_dir().join(format!("cued-fake-ndi-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    std::env::set_var("CUED_FAKE_NDI_LOG", &log);
    std::env::set_var("CUED_NDI_LIBRARY", fake_runtime());

    assert_eq!(runtime_version().as_deref(), Some("fake 6.0"));
    {
        let mut s = NdiSender::new("Cued – Main", true).expect("sender");
        assert_eq!(s.describe(), "NDI source \"Cued – Main\"");
        assert!(s.wants_bgra());
        // 2×1 BGRA frame.
        s.send(2, 1, &[1, 2, 3, 255, 4, 5, 6, 255]).unwrap();
        assert!(s.send(2, 2, &[0; 8]).is_err(), "short frames are refused");
    }
    let mut rgba = NdiSender::new("Cued – Side", false).unwrap();
    rgba.send(1, 1, &[9, 8, 7, 255]).unwrap();
    drop(rgba);

    let text = std::fs::read_to_string(&log).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines,
        [
            "initialize",
            "create Cued – Main clock_video=false",
            "video inst=7 2x1 BGRA stride=8 progressive=true first=[1, 2, 3, 255]",
            "destroy",
            "create Cued – Side clock_video=false",
            "video inst=7 1x1 RGBA stride=4 progressive=true first=[9, 8, 7, 255]",
            "destroy",
        ]
    );
}
