//! Script cues opened from a file must not run until the operator allows them.
//!
//! Its own test binary: the lock is process-wide.

mod common;

use std::time::{Duration, Instant};

use common::*;
use cued_lib::cue::script_cue::{set_scripts_locked, ScriptCue};
use cued_lib::cue::traits::Cue;

fn marker_cue(marker: &std::path::Path) -> ScriptCue {
    let mut cue = ScriptCue::new();
    if cfg!(windows) {
        // Separate arguments, no embedded quotes: Rust escapes quotes in a
        // way cmd.exe doesn't parse.
        cue.command = "cmd".into();
        cue.args = vec![
            "/C".into(),
            "copy".into(),
            "/Y".into(),
            "NUL".into(),
            marker.display().to_string(),
        ];
    } else {
        cue.command = "touch".into();
        cue.args = vec![marker.display().to_string()];
    }
    cue
}

fn appears_within(p: &std::path::Path, d: Duration) -> bool {
    let t = Instant::now();
    while t.elapsed() < d {
        if p.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    p.exists()
}

#[test]
fn a_locked_script_cue_runs_nothing_and_an_allowed_one_runs() {
    let dir = temp_dir("scriptlock");
    let marker = dir.join("ran");
    let (ctx, _rx, _log) = recording_context_with(vec![], vec![], vec![]);
    let mut cue = marker_cue(&marker);

    set_scripts_locked(true);
    cue.go(&ctx).unwrap();
    assert!(
        !appears_within(&marker, Duration::from_millis(1500)),
        "a locked Script cue must not launch its program"
    );

    set_scripts_locked(false);
    cue.go(&ctx).unwrap();
    assert!(
        appears_within(&marker, Duration::from_secs(10)),
        "once allowed, the Script cue runs"
    );
}
