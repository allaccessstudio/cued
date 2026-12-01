//! Plug-in editors open in real native windows owned by the helper.
//! Needs a display (X11 on Linux); without one the test says so and checks
//! that opening an editor reports the missing display instead of hanging.
#[path = "common_clap.rs"]
mod common_clap;

use std::process::Command;

use cued_lib::plugins::bus::PluginBus;
use cued_lib::plugins::helper::InsertSpec;
use cued_lib::plugins::vst3::Vst3Library;

#[test]
fn editors_open_in_native_windows_for_clap_and_vst3() {
    let log = std::env::temp_dir().join(format!("cued-gui-log-{}", std::process::id()));
    let _ = std::fs::remove_file(&log);
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_cued"));
    cmd.env("CUED_FIXTURE_GUI_LOG", &log);
    let bus = PluginBus::start(cmd, 2, 256, 48_000).expect("helper");
    let vst3 = common_clap::test_gain_vst3();
    let vst3_id = Vst3Library::open(&vst3).unwrap().plugins()[0].id.clone();
    bus.set_chain(&[
        InsertSpec {
            path: common_clap::test_gain_plugin(),
            id: "com.allaccessstudio.cued.test-gain".into(),
            name: "Test CLAP".into(),
            params: Default::default(),
            bypass: false,
        },
        InsertSpec {
            path: vst3,
            id: vst3_id,
            name: "Test VST3".into(),
            params: Default::default(),
            bypass: false,
        },
    ])
    .expect("chain");

    let has_display =
        cfg!(any(windows, target_os = "macos")) || std::env::var_os("DISPLAY").is_some();
    if !has_display {
        let err = bus.open_editor(0).unwrap_err().to_string();
        assert!(err.contains("display"), "{err}");
        eprintln!("no display: editor windows not opened");
        return;
    }
    bus.open_editor(0).expect("CLAP editor");
    bus.open_editor(1).expect("VST3 editor");
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    let parent = |prefix: &str| -> usize {
        text.lines()
            .find_map(|l| l.strip_prefix(prefix))
            .and_then(|rest| rest.split_whitespace().last())
            .and_then(|n| n.parse().ok())
            .unwrap_or(0)
    };
    let clap_parent = parent("clap parent ");
    let vst3_parent = parent("vst3 attached ");
    assert!(
        text.contains("clap create") && text.contains("clap show"),
        "{text}"
    );
    assert!(
        clap_parent != 0 && vst3_parent != 0 && clap_parent != vst3_parent,
        "{text}"
    );
    #[cfg(target_os = "linux")]
    {
        // The windows really exist, at the size each plug-in asked for.
        for (id, size) in [(clap_parent, "320x200"), (vst3_parent, "360x240")] {
            let out = Command::new("xwininfo")
                .arg("-id")
                .arg(id.to_string())
                .output();
            if let Ok(o) = out {
                let info = String::from_utf8_lossy(&o.stdout);
                let (w, h) = size.split_once('x').unwrap();
                assert!(
                    info.contains(&format!("Width: {w}")) && info.contains(&format!("Height: {h}")),
                    "{info}"
                );
            }
        }
    }
    // The helper's run loop drives the editors' timers, the CLAP editor's
    // watched pipe and its main-thread callback.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let mut wanted = vec!["clap timer", "clap main-thread callback", "vst3 timer"];
    if cfg!(unix) {
        wanted.push("clap fd 1");
    }
    loop {
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        let missing: Vec<_> = wanted.iter().filter(|w| !text.contains(*w)).collect();
        if missing.is_empty() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "never saw {missing:?}:\n{text}"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    bus.close_editor(0).unwrap();
    bus.close_editor(1).unwrap();
    // Unregistered: no more timer calls after the editors closed.
    std::thread::sleep(std::time::Duration::from_millis(100));
    let before = std::fs::read_to_string(&log)
        .unwrap_or_default()
        .matches("timer")
        .count();
    std::thread::sleep(std::time::Duration::from_millis(150));
    let after = std::fs::read_to_string(&log)
        .unwrap_or_default()
        .matches("timer")
        .count();
    assert_eq!(before, after, "timers stopped with their editors");
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        text.contains("clap destroy") && text.contains("vst3 removed"),
        "{text}"
    );
    let _ = std::fs::remove_file(&log);
}
