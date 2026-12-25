//! Record Cue Sequence (QLab's Tools → Record cue sequence).
//!
//! While recording, every GO — from the GO button, the keyboard, OSC, MIDI
//! or a hotkey — notes which cue it fired and when. Stopping turns that into
//! a Simultaneous Group of Start Cues, each with a Pre-Wait equal to when its
//! GO came, so one GO of the group replays the sequence with the same timing.
//! Only the cue each GO fired is recorded: cues it chained by Auto-Continue
//! or Auto-Follow chain again on replay.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::cue::control_cue::{ControlAction, ControlCue};
use crate::cue::group_cue::GroupCue;
use crate::cue::traits::Cue;
use crate::cue::types::{CueId, GroupMode};

struct Recording {
    /// (time since the first GO, cue fired, its number for display).
    steps: Vec<(Duration, CueId, Option<String>)>,
    first_go: Option<Instant>,
}

static RECORDING: Mutex<Option<Recording>> = Mutex::new(None);

fn lock() -> std::sync::MutexGuard<'static, Option<Recording>> {
    // A panic while holding this lock leaves only a recording behind; carry on.
    RECORDING.lock().unwrap_or_else(|p| p.into_inner())
}

/// Start a new recording (discarding any unfinished one).
pub fn start() {
    *lock() = Some(Recording {
        steps: Vec::new(),
        first_go: None,
    });
}

/// Whether a recording is in progress.
pub fn is_recording() -> bool {
    lock().is_some()
}

/// Number of GOs recorded so far, or `None` when not recording.
pub fn count() -> Option<usize> {
    lock().as_ref().map(|r| r.steps.len())
}

/// Note a GO that fired `cue` (`number` for display). No-op unless recording.
/// Timing is measured from the first GO, so the wait before it doesn't count.
pub fn note_go(cue: CueId, number: Option<String>) {
    note_go_at(cue, number, Instant::now());
}

fn note_go_at(cue: CueId, number: Option<String>, at: Instant) {
    if let Some(rec) = lock().as_mut() {
        let first = *rec.first_go.get_or_insert(at);
        rec.steps
            .push((at.saturating_duration_since(first), cue, number));
    }
}

/// Stop recording. With `build`, returns the Group that replays it (`None`
/// when nothing was recorded); without, the recording is thrown away.
pub fn stop(build: bool) -> Option<GroupCue> {
    let rec = lock().take()?;
    if !build || rec.steps.is_empty() {
        return None;
    }
    Some(build_group(&rec.steps))
}

fn build_group(steps: &[(Duration, CueId, Option<String>)]) -> GroupCue {
    let mut group = GroupCue::new();
    group.mode = GroupMode::Simultaneous;
    group.set_name(format!(
        "Recorded sequence ({} GO{})",
        steps.len(),
        if steps.len() == 1 { "" } else { "s" }
    ));
    for (offset, cue, number) in steps {
        let mut start = ControlCue::new(ControlAction::Start);
        start.target_cue_ids = vec![*cue];
        start.target_cue_numbers = number.iter().cloned().collect();
        start.set_name(match number {
            Some(n) => format!("Start {n}"),
            None => "Start".to_string(),
        });
        // Millisecond precision, like every other time in a workspace.
        start.set_pre_wait(Duration::from_millis(offset.as_millis() as u64));
        group.children.push(Box::new(start));
    }
    group
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn gos_become_start_cues_timed_from_the_first_go() {
        // Only this test drives the global recorder.
        assert!(stop(true).is_none(), "nothing recording");
        note_go(Uuid::new_v4(), None); // ignored: not recording
        start();
        assert_eq!(count(), Some(0));
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let t0 = Instant::now() + Duration::from_secs(5); // waited 5 s before GO 1
        note_go_at(a, Some("1".into()), t0);
        note_go_at(b, Some("2".into()), t0 + Duration::from_millis(2_500));
        note_go_at(a, None, t0 + Duration::from_millis(4_000));
        assert_eq!(count(), Some(3));
        let group = stop(true).expect("a group");
        assert!(!is_recording());
        assert_eq!(group.mode, GroupMode::Simultaneous);
        assert_eq!(group.name(), "Recorded sequence (3 GOs)");
        let kids: Vec<_> = group
            .children
            .iter()
            .map(|c| (c.name().to_string(), c.pre_wait()))
            .collect();
        assert_eq!(
            kids,
            vec![
                ("Start 1".to_string(), Duration::ZERO),
                ("Start 2".to_string(), Duration::from_millis(2_500)),
                ("Start".to_string(), Duration::from_millis(4_000)),
            ]
        );
        let json = group.children[1].serialize();
        assert_eq!(json["target_cue_ids"][0], serde_json::json!(b.to_string()));

        start();
        note_go(a, None);
        assert!(stop(false).is_none(), "cancel throws it away");
        start();
        assert!(stop(true).is_none(), "nothing recorded, nothing built");
    }
}
