//! Zone (🔴 core) — Transport GO orchestration.
//!
//! Exercises `Transport::go` end-to-end: playhead advance, Auto-Follow /
//! Auto-Continue chaining, Stop-Cue action ordering, and Sequential-Group
//! hold/absorb. This is the show's trigger logic — previously untestable
//! because `CueContext` required concrete engines (an audio device + a GL/mpv
//! window). The `engine_traits` seam lets us inject inert engine doubles here,
//! so the logic runs with no hardware.
//!
//! MemoCue completes instantly in `go()` (Running → Completed); WaitCue stays
//! Running — that difference is what these scenarios lean on.

mod common;

use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::Receiver;

use common::{full_registry, recording_context, CallLog, EngineCall};
use cued_lib::cue::context::{CueContext, CueEvent};
use cued_lib::cue::devamp_cue::DevampCue;
use cued_lib::cue::fade_cue::FadeCue;
use cued_lib::cue::group_cue::GroupCue;
use cued_lib::cue::registry::CueRegistry;
use cued_lib::cue::traits::Cue;
use cued_lib::cue::types::{ContinueMode, CueType, GroupMode};
use cued_lib::show::cue_list::CueList;
use cued_lib::show::transport::Transport;

fn test_context() -> (CueContext, Receiver<CueEvent>) {
    let (ctx, rx, _log) = recording_context();
    (ctx, rx)
}

fn memo(reg: &CueRegistry, name: &str, mode: ContinueMode, post_wait: Duration) -> Box<dyn Cue> {
    let mut c = reg.create(&CueType::Memo).unwrap();
    c.set_name(name.to_string());
    c.set_continue_mode(mode);
    c.set_post_wait(post_wait);
    c
}

fn list_of(cues: Vec<Box<dyn Cue>>) -> CueList {
    let mut list = CueList::new("T");
    for c in cues {
        list.push(c);
    }
    list
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Command cues — the transport performs their action on other cues
// ---------------------------------------------------------------------------

/// A Command cue of `cue_type` aimed at `targets`.
fn command(reg: &CueRegistry, cue_type: CueType, targets: Vec<uuid::Uuid>) -> Box<dyn Cue> {
    let mut json = reg.create(&cue_type).unwrap().serialize();
    json["target_cue_ids"] =
        serde_json::json!(targets.iter().map(|id| id.to_string()).collect::<Vec<_>>());
    reg.from_json(json).unwrap()
}

/// Fire the Command cue sitting at the playhead of a freshly-built list.
fn go_command(list: &mut CueList) -> (Transport, ()) {
    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);
    list.playhead_cue_id = list.cues.last().map(|c| c.id());
    transport.go(list).unwrap();
    (transport, ())
}

#[test]
fn start_command_fires_its_target() {
    let reg = full_registry();
    let target = reg.create(&CueType::Wait).unwrap();
    let target_id = target.id();
    let mut list = list_of(vec![target, command(&reg, CueType::Start, vec![target_id])]);

    go_command(&mut list);

    assert!(
        list.get(&target_id).unwrap().is_running(),
        "a Start Cue must trigger its target",
    );
}

#[test]
fn goto_command_moves_the_playhead_to_its_target() {
    let reg = full_registry();
    let first = memo(&reg, "1", ContinueMode::DoNotContinue, Duration::ZERO);
    let first_id = first.id();
    let mut list = list_of(vec![
        first,
        memo(&reg, "2", ContinueMode::DoNotContinue, Duration::ZERO),
        command(&reg, CueType::Goto, vec![first_id]),
    ]);

    go_command(&mut list);

    assert_eq!(
        list.playhead_cue_id,
        Some(first_id),
        "a Goto Cue must leave the Playhead on its target, not advance past itself",
    );
}

#[test]
fn disarm_command_disables_its_target_and_arm_puts_it_back() {
    let reg = full_registry();
    let target = memo(&reg, "target", ContinueMode::DoNotContinue, Duration::ZERO);
    let target_id = target.id();

    let mut list = list_of(vec![
        target,
        command(&reg, CueType::Disarm, vec![target_id]),
    ]);
    go_command(&mut list);
    assert!(
        list.get(&target_id).unwrap().is_disabled(),
        "Disarm disables its target"
    );

    // Same list, now with an Arm cue at the playhead.
    list.push(command(&reg, CueType::Arm, vec![target_id]));
    go_command(&mut list);
    assert!(
        !list.get(&target_id).unwrap().is_disabled(),
        "Arm re-enables it"
    );
}

#[test]
fn target_command_retargets_a_stop_cue_at_runtime() {
    // QLab Target cue: GO on it changes which cue a Stop cue will stop.
    let reg = full_registry();
    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);

    let wait_a = reg.create(&CueType::Wait).unwrap();
    let wait_b = reg.create(&CueType::Wait).unwrap();
    let (id_a, id_b) = (wait_a.id(), wait_b.id());

    let mut stop_json = reg.create(&CueType::Stop).unwrap().serialize();
    stop_json["target_cue_ids"] = serde_json::json!([id_a.to_string()]);
    let stop = reg.from_json(stop_json).unwrap();
    let stop_id = stop.id();

    let mut target_json = reg.create(&CueType::Target).unwrap().serialize();
    target_json["target_cue_ids"] = serde_json::json!([stop_id.to_string()]);
    target_json["new_target_cue_ids"] = serde_json::json!([id_b.to_string()]);
    let retarget = reg.from_json(target_json).unwrap();

    // Order: A, B, Target (retarget Stop → B), Stop.
    let mut list = list_of(vec![wait_a, wait_b, retarget, stop]);
    transport.go(&mut list).unwrap(); // A running
    transport.go(&mut list).unwrap(); // B running
    transport.go(&mut list).unwrap(); // Target cue: Stop now aims at B
    let result = transport.go(&mut list).unwrap(); // Stop

    assert_eq!(
        result.stopped,
        vec![id_b],
        "the Stop must follow its new target"
    );
    assert!(
        list.get(&id_a).unwrap().is_running(),
        "the old target is spared"
    );
    assert!(!list.get(&id_b).unwrap().is_running());
}

#[test]
fn a_target_cue_leaves_cues_without_a_cue_target_alone() {
    let reg = full_registry();
    let wait = reg.create(&CueType::Wait).unwrap();
    let wait_id = wait.id();
    let mut target_json = reg.create(&CueType::Target).unwrap().serialize();
    target_json["target_cue_ids"] = serde_json::json!([wait_id.to_string()]);
    target_json["new_target_cue_ids"] = serde_json::json!([uuid::Uuid::new_v4().to_string()]);
    let mut list = list_of(vec![wait, reg.from_json(target_json).unwrap()]);
    go_command(&mut list); // must not panic or error
    assert!(!list.get(&wait_id).unwrap().is_running());
}

#[test]
fn pause_then_resume_commands_drive_a_running_target() {
    let reg = full_registry();
    let target = reg.create(&CueType::Wait).unwrap();
    let target_id = target.id();
    let mut list = list_of(vec![target, command(&reg, CueType::Pause, vec![target_id])]);

    // Start the target by hand, then let the Pause cue act on it.
    let (ctx, _rx) = test_context();
    list.get_mut(&target_id).unwrap().go(&ctx).unwrap();
    go_command(&mut list);
    assert!(
        list.get(&target_id).unwrap().is_paused(),
        "Pause pauses its target"
    );

    list.push(command(&reg, CueType::Resume, vec![target_id]));
    go_command(&mut list);
    assert!(
        list.get(&target_id).unwrap().is_running(),
        "Resume puts it back to running"
    );
}

#[test]
fn reset_command_returns_a_running_target_to_standby() {
    let reg = full_registry();
    let target = reg.create(&CueType::Wait).unwrap();
    let target_id = target.id();
    let mut list = list_of(vec![target, command(&reg, CueType::Reset, vec![target_id])]);

    let (ctx, _rx) = test_context();
    list.get_mut(&target_id).unwrap().go(&ctx).unwrap();
    go_command(&mut list);

    assert_eq!(
        list.get(&target_id).unwrap().state(),
        cued_lib::cue::types::CueState::Standby,
        "Reset must stop the target and return it to Standby",
    );
}

#[test]
fn a_command_cue_never_acts_on_itself() {
    // A Start Cue targeting itself would recurse; the transport filters it out.
    let reg = full_registry();
    let mut list = CueList::new("T");
    let start = reg.create(&CueType::Start).unwrap();
    let real_id = start.id();
    // Aim it at its own id.
    let mut json = start.serialize();
    json["target_cue_ids"] = serde_json::json!(vec![real_id.to_string()]);
    list.push(reg.from_json(json).unwrap());

    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);
    list.playhead_cue_id = Some(real_id);

    let result = transport.go(&mut list).unwrap();

    assert_eq!(
        result.triggered,
        vec![real_id],
        "only the Command cue itself fired"
    );
}

#[test]
fn load_command_prepares_a_video_without_putting_it_on_screen() {
    // The whole point of Load: the file is opened and decoded, but the output
    // stays dark until a Start releases it. Going and pausing — the naive
    // implementation — would show frame 0.
    let reg = full_registry();
    let (ctx, _rx, log) = recording_context();
    let mut transport = Transport::new(ctx);

    let mut vj = reg.create(&CueType::Video).unwrap().serialize();
    vj["file_path"] = serde_json::json!("video/act2.mp4");
    let video = reg.from_json(vj).unwrap();
    let video_id = video.id();
    let mut list = list_of(vec![video, command(&reg, CueType::Load, vec![video_id])]);
    list.playhead_cue_id = list.cues.last().map(|c| c.id());

    transport.go(&mut list).unwrap();

    assert!(
        log.lock()
            .unwrap()
            .iter()
            .any(|c| matches!(c, EngineCall::OutputShowContent { preload: true, .. })),
        "Load must reach the output engine as a preload, not an ordinary show",
    );
    assert!(
        list.get(&video_id).unwrap().is_paused(),
        "a loaded cue stands by paused, ready to start",
    );
}

#[test]
fn starting_a_loaded_video_reveals_it_instead_of_reloading() {
    let reg = full_registry();
    let (ctx, _rx, log) = recording_context();
    let mut transport = Transport::new(ctx);

    let mut vj = reg.create(&CueType::Video).unwrap().serialize();
    vj["file_path"] = serde_json::json!("video/act2.mp4");
    let video = reg.from_json(vj).unwrap();
    let video_id = video.id();
    let mut list = list_of(vec![
        video,
        command(&reg, CueType::Load, vec![video_id]),
        command(&reg, CueType::Start, vec![video_id]),
    ]);

    // Load, then Start.
    list.playhead_cue_id = Some(list.cues[1].id());
    transport.go(&mut list).unwrap();
    list.playhead_cue_id = Some(list.cues[2].id());
    transport.go(&mut list).unwrap();

    let calls = log.lock().unwrap();
    let loads = calls
        .iter()
        .filter(|c| matches!(c, EngineCall::OutputShowContent { .. }))
        .count();
    assert_eq!(
        loads, 1,
        "starting a loaded cue must not load the file a second time"
    );
    assert!(
        calls
            .iter()
            .any(|c| matches!(c, EngineCall::OutputStartPreloaded)),
        "it releases the preload instead",
    );
    drop(calls);
    assert!(
        list.get(&video_id).unwrap().is_running(),
        "and the cue is running"
    );
}

#[test]
fn a_command_cue_with_no_target_is_a_harmless_no_op() {
    let reg = full_registry();
    let mut list = list_of(vec![
        memo(&reg, "1", ContinueMode::DoNotContinue, Duration::ZERO),
        command(&reg, CueType::Reset, vec![]),
    ]);

    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);
    list.playhead_cue_id = list.cues.last().map(|c| c.id());

    assert!(
        transport.go(&mut list).is_ok(),
        "an untargeted Command cue must not fail GO"
    );
}

#[test]
fn go_on_empty_playhead_returns_empty() {
    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);
    let mut list = CueList::new("empty");
    let result = transport.go(&mut list).unwrap();
    assert!(result.triggered.is_empty());
    assert!(result.stopped.is_empty());
}

#[test]
fn go_triggers_playhead_cue_and_advances() {
    let reg = full_registry();
    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);

    let m1 = memo(&reg, "1", ContinueMode::DoNotContinue, Duration::ZERO);
    let m2 = memo(&reg, "2", ContinueMode::DoNotContinue, Duration::ZERO);
    let id1 = m1.id();
    let id2 = m2.id();
    let mut list = list_of(vec![m1, m2]);

    let result = transport.go(&mut list).unwrap();
    assert_eq!(
        result.triggered,
        vec![id1],
        "only the playhead cue fires (no continue)"
    );
    assert_eq!(
        list.playhead_cue_id,
        Some(id2),
        "playhead advances to the next cue"
    );
}

#[test]
fn auto_follow_chains_through_instant_cues() {
    let reg = full_registry();
    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);

    let m1 = memo(&reg, "1", ContinueMode::AutoFollow, Duration::ZERO);
    let m2 = memo(&reg, "2", ContinueMode::AutoFollow, Duration::ZERO);
    let m3 = memo(&reg, "3", ContinueMode::DoNotContinue, Duration::ZERO);
    let (id1, id2, id3) = (m1.id(), m2.id(), m3.id());
    let mut list = list_of(vec![m1, m2, m3]);

    let result = transport.go(&mut list).unwrap();
    assert_eq!(
        result.triggered,
        vec![id1, id2, id3],
        "Auto-Follow chains through the two instant cues and stops at DoNotContinue"
    );
    assert_eq!(
        list.playhead_cue_id, None,
        "playhead ends past the last cue"
    );
}

#[test]
fn auto_continue_with_zero_postwait_chains_once() {
    let reg = full_registry();
    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);

    let m1 = memo(&reg, "1", ContinueMode::AutoContinue, Duration::ZERO);
    let m2 = memo(&reg, "2", ContinueMode::DoNotContinue, Duration::ZERO);
    let (id1, id2) = (m1.id(), m2.id());
    let mut list = list_of(vec![m1, m2]);

    let result = transport.go(&mut list).unwrap();
    assert_eq!(
        result.triggered,
        vec![id1, id2],
        "zero post-wait Auto-Continue fires the next cue now"
    );
}

#[test]
fn auto_continue_with_nonzero_postwait_defers_the_chain() {
    let reg = full_registry();
    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);

    // Non-zero post-wait: the chain is the event loop's job, not this synchronous GO.
    let m1 = memo(
        &reg,
        "1",
        ContinueMode::AutoContinue,
        Duration::from_millis(100),
    );
    let m2 = memo(&reg, "2", ContinueMode::DoNotContinue, Duration::ZERO);
    let id1 = m1.id();
    let mut list = list_of(vec![m1, m2]);

    let result = transport.go(&mut list).unwrap();
    assert_eq!(
        result.triggered,
        vec![id1],
        "a post-wait > 0 must not chain within the same GO"
    );

    // The Memo finished instantly, so nothing would ever count its post-wait
    // down while it runs: the list must hold the owed GO (it was lost, and
    // the chain silently stopped at the Memo).
    let due = *list.pending_continues.get(&id1).expect("chain scheduled");
    let now = std::time::Instant::now();
    assert!(due > now && due <= now + Duration::from_millis(100));
    assert!(!list.take_due_continues(now), "not due yet");
    assert!(list.take_due_continues(now + Duration::from_millis(150)));
    assert!(list.pending_continues.is_empty());

    // Stop All cancels a chain still counting down.
    list.playhead_cue_id = Some(id1);
    transport.go(&mut list).unwrap();
    assert!(!list.pending_continues.is_empty());
    transport.stop_all(&mut list).unwrap();
    assert!(list.pending_continues.is_empty(), "Stop All cancels it");
}

#[test]
fn stop_cue_stops_running_cues_and_reports_them() {
    let reg = full_registry();
    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);

    // A Wait cue stays Running after GO; a default Stop cue (empty targets)
    // stops everything running when it fires.
    let wait = reg.create(&CueType::Wait).unwrap();
    let stop = reg.create(&CueType::Stop).unwrap();
    let wait_id = wait.id();
    let mut list = list_of(vec![wait, stop]);

    // GO #1 starts the Wait (now Running).
    transport.go(&mut list).unwrap();
    assert!(
        list.get(&wait_id).unwrap().is_running(),
        "wait cue should be running after GO"
    );

    // GO #2 fires the Stop cue, which stops the running Wait.
    let result = transport.go(&mut list).unwrap();
    assert!(
        result.stopped.contains(&wait_id),
        "the Stop cue must report the wait it stopped, got {:?}",
        result.stopped
    );
    assert!(
        !list.get(&wait_id).unwrap().is_running(),
        "the wait cue must no longer be running"
    );
}

#[test]
fn stop_cue_with_specific_target_spares_the_others() {
    let reg = full_registry();
    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);

    let wait_a = reg.create(&CueType::Wait).unwrap();
    let wait_b = reg.create(&CueType::Wait).unwrap();
    let (id_a, id_b) = (wait_a.id(), wait_b.id());

    // A Stop cue that targets only wait A (built via the real serializer).
    let mut stop_json = reg.create(&CueType::Stop).unwrap().serialize();
    stop_json["target_cue_ids"] = serde_json::json!([id_a.to_string()]);
    let stop = reg.from_json(stop_json).unwrap();

    let mut list = list_of(vec![wait_a, wait_b, stop]);

    transport.go(&mut list).unwrap(); // A running
    transport.go(&mut list).unwrap(); // B running
    let result = transport.go(&mut list).unwrap(); // Stop targets A only

    assert_eq!(
        result.stopped,
        vec![id_a],
        "only the targeted cue is stopped"
    );
    assert!(!list.get(&id_a).unwrap().is_running(), "A must be stopped");
    assert!(list.get(&id_b).unwrap().is_running(), "B must keep running");
}

#[test]
fn sequential_group_holds_the_outer_playhead() {
    let reg = full_registry();
    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);

    // Build a Sequential group with two memo children via the real serializer.
    let children: Vec<serde_json::Value> = (0..2)
        .map(|i| {
            memo(
                &reg,
                &format!("child {i}"),
                ContinueMode::DoNotContinue,
                Duration::ZERO,
            )
            .serialize()
        })
        .collect();
    let mut group = reg.create(&CueType::Group).unwrap();
    group.set_group_mode(GroupMode::Sequential);
    let mut gj = group.serialize();
    gj["children"] = serde_json::json!(children);
    let group = reg.from_json(gj).unwrap();
    let group_id = group.id();

    let mut list = list_of(vec![group]);

    // First GO fires the group's first child; because more children remain, the
    // sequential group holds the outer playhead on itself.
    let result = transport.go(&mut list).unwrap();
    assert_eq!(
        result.triggered,
        vec![group_id],
        "the group is the triggered cue"
    );
    assert_eq!(
        list.playhead_cue_id,
        Some(group_id),
        "a running Sequential group with children left must retain the outer playhead"
    );

    // Second GO is absorbed by the group (fires its next child) rather than
    // advancing the outer playhead to a sibling.
    let result2 = transport.go(&mut list).unwrap();
    assert_eq!(
        result2.triggered,
        vec![group_id],
        "the second GO is absorbed by the group"
    );
}

/// An Audio cue with a decoded buffer preloaded, so `go()` actually plays it
/// through the (recording) audio engine and assigns it a voice id.
fn preloaded_audio(reg: &CueRegistry) -> Box<dyn Cue> {
    let mut c = reg.create(&CueType::Audio).unwrap();
    // Long duration so nothing auto-completes by wall clock during the test.
    c.accept_preloaded_audio(
        Arc::new(vec![0.0f32; 4800].into()),
        1,
        48_000,
        Duration::from_secs(30),
    );
    c
}

fn set_gain_count(log: &CallLog) -> usize {
    log.lock()
        .unwrap()
        .iter()
        .filter(|c| matches!(c, EngineCall::AudioSetGain { .. }))
        .count()
}

#[test]
fn fade_targeting_a_group_fades_every_child_voice() {
    // Regression: a Fade cue targeting a Group did nothing — the transport only
    // looked at top-level cues and only knew how to read a single Audio voice,
    // so a Group (which owns one voice per child) contributed no voices and the
    // fade had nothing to drive. It now collects the group's voices recursively.
    let reg = full_registry();
    let (ctx, _rx, log) = recording_context();
    let tick_ctx = ctx.clone(); // shares the same recording engine double + log
    let mut transport = Transport::new(ctx);

    // A Simultaneous group with two audio children (both play at once).
    let mut group = GroupCue::new();
    group.mode = GroupMode::Simultaneous;
    group.children.push(preloaded_audio(&reg));
    group.children.push(preloaded_audio(&reg));
    let group_id = group.id();

    // A Fade cue targeting the group: fade the volume down to silence.
    let mut fade = FadeCue::new();
    fade.target_cue_ids = vec![group_id];
    fade.target_volume_db = -60.0;
    fade.fade_duration_ms = 30;
    let fade_id = fade.id();

    let mut list = list_of(vec![Box::new(group), Box::new(fade)]);

    // GO the group: both children play and get voice ids.
    transport.go(&mut list).unwrap();
    // GO the fade: the transport injects the group's child voices into it.
    transport.go(&mut list).unwrap();

    let before = set_gain_count(&log);

    // Tick the fade to completion; it interpolates gain on every injected voice.
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_millis(200) {
        if let Some(fc) = list.get_mut(&fade_id) {
            let _ = fc.tick(&tick_ctx);
        }
        std::thread::sleep(Duration::from_millis(3));
    }

    let applied = set_gain_count(&log) - before;
    assert!(
        applied >= 2,
        "a fade on a group must drive set_voice_gain on every child voice \
         (got {applied} gain updates — 0 would mean the group contributed no voices)"
    );
}

#[test]
fn devamp_forwards_to_every_target_voice_with_mode() {
    // GO on a Devamp cue must resolve its targets' voices and forward the
    // devamp (with the stop-at-end flag) to the audio engine — including the
    // voices of a Group's children, like Fade does.
    let reg = full_registry();
    let (ctx, _rx, log) = recording_context();
    let mut transport = Transport::new(ctx);

    let mut group = GroupCue::new();
    group.mode = GroupMode::Simultaneous;
    group.children.push(preloaded_audio(&reg));
    group.children.push(preloaded_audio(&reg));
    let group_id = group.id();

    let mut devamp = DevampCue::new();
    devamp.target_cue_ids = vec![group_id];
    devamp.stop_at_end = true;

    let mut list = list_of(vec![Box::new(group), Box::new(devamp)]);

    transport.go(&mut list).unwrap(); // group: children play
    transport.go(&mut list).unwrap(); // devamp: forward to the voices

    let devamps: Vec<bool> = log
        .lock()
        .unwrap()
        .iter()
        .filter_map(|c| match c {
            EngineCall::AudioDevamp { stop_at_end } => Some(*stop_at_end),
            _ => None,
        })
        .collect();
    assert_eq!(
        devamps,
        vec![true, true],
        "one devamp per child voice, carrying the stop-at-end flag"
    );
}

#[test]
fn devamp_without_running_target_is_a_no_op() {
    let reg = full_registry();
    let (ctx, _rx, log) = recording_context();
    let mut transport = Transport::new(ctx);

    let idle_audio = preloaded_audio(&reg); // never GO'd — no voice
    let mut devamp = DevampCue::new();
    devamp.target_cue_ids = vec![idle_audio.id()];

    // Playhead starts on the devamp: put it first.
    let mut list = list_of(vec![Box::new(devamp), idle_audio]);
    transport.go(&mut list).unwrap();

    let count = log
        .lock()
        .unwrap()
        .iter()
        .filter(|c| matches!(c, EngineCall::AudioDevamp { .. }))
        .count();
    assert_eq!(
        count, 0,
        "an idle target contributes no voices — nothing to devamp"
    );
}

/// Firing one cue directly (a cart tile, a hotkey/MIDI/OSC trigger) must not
/// fall through to its neighbour when that cue is disabled: a disabled cue
/// does nothing, and the cue after it stays where it is.
#[test]
fn firing_a_disabled_cue_by_id_does_nothing() {
    let reg = full_registry();
    let mut off = reg.create(&CueType::Wait).unwrap();
    off.set_disabled(true);
    let next = reg.create(&CueType::Wait).unwrap();
    let (off_id, next_id) = (off.id(), next.id());
    let mut list = list_of(vec![off, next]);
    list.playhead_cue_id = Some(next_id);

    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);
    let result = transport.go_by_id(&mut list, &off_id).unwrap();

    assert!(result.triggered.is_empty(), "fired {:?}", result.triggered);
    assert!(!list.get(&next_id).unwrap().is_running());
    assert_eq!(list.playhead_cue_id, Some(next_id), "playhead left alone");
}

/// The Active Cues panel stops, pauses and resumes a cue running inside a
/// group by its own id. Those used to look only at the top level, so the
/// buttons failed with "Cue not found" for every grouped cue.
#[test]
fn a_cue_inside_a_group_can_be_paused_resumed_and_stopped_by_id() {
    let reg = full_registry();
    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);

    let mut group = GroupCue::new();
    group.mode = GroupMode::Simultaneous;
    group.children.push(reg.create(&CueType::Wait).unwrap());
    let child_id = group.children[0].id();
    let mut list = list_of(vec![Box::new(group)]);

    transport.go(&mut list).unwrap();
    assert!(list.get_recursive(&child_id).unwrap().is_running());

    transport.pause_cue(&mut list, &child_id).unwrap();
    assert!(list.get_recursive(&child_id).unwrap().is_paused());
    transport.resume_cue(&mut list, &child_id).unwrap();
    assert!(list.get_recursive(&child_id).unwrap().is_running());
    transport.stop_cue(&mut list, &child_id).unwrap();
    assert!(!list.get_recursive(&child_id).unwrap().is_running());
    transport.hard_stop_cue(&mut list, &child_id).unwrap();
}

/// Undo during a show: rebuilding a playing cue from the snapshot reset it to
/// standby while its sound/picture carried on with nothing owning it. A
/// playing cue must survive the restore, and one the undo removes must be
/// handed back so it can be stopped.
#[test]
fn undo_keeps_playing_cues_alive_and_hands_back_removed_ones() {
    use cued_lib::commands::undo_cmds::{restore_snapshot, take_snapshot};
    let reg = full_registry();
    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);

    // The snapshot holds a standby Wait; then it is fired and a Memo added.
    let wait = reg.create(&CueType::Wait).unwrap();
    let wait_id = wait.id();
    let mut list = list_of(vec![wait]);
    let before_add = take_snapshot(&list);
    transport.go(&mut list).unwrap();
    list.push(memo(
        &reg,
        "added",
        ContinueMode::DoNotContinue,
        Duration::ZERO,
    ));

    let removed = restore_snapshot(before_add, &mut list, &reg).unwrap();
    assert!(removed.is_empty());
    assert_eq!(list.cues.len(), 1, "the added memo is undone");
    assert!(
        list.get(&wait_id).unwrap().is_running(),
        "the playing Wait must still be running after undo"
    );

    // Undo the creation of a cue that is now playing: it leaves the list and
    // comes back to the caller (which stops it).
    let empty = take_snapshot(&CueList::new("T"));
    let removed = restore_snapshot(empty, &mut list, &reg).unwrap();
    assert!(list.cues.is_empty());
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0].id(), wait_id);
}

#[test]
fn a_long_auto_continue_chain_fires_every_cue() {
    // A list longer than the old 1,000-step guard: one GO runs it all.
    let reg = full_registry();
    let cues = (0..2500)
        .map(|i| {
            memo(
                &reg,
                &format!("M{i}"),
                ContinueMode::AutoContinue,
                Duration::ZERO,
            )
        })
        .collect();
    let mut list = list_of(cues);
    list.playhead_cue_id = list.cues.first().map(|c| c.id());
    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);
    let result = transport.go(&mut list).unwrap();
    assert_eq!(result.triggered.len(), 2500);
}

#[test]
fn an_auto_continue_cycle_stops_where_it_comes_back() {
    // M1 → M2 → Goto M1 (all Auto-Continue): a cycle. One GO fires each once.
    let reg = full_registry();
    let m1 = memo(&reg, "M1", ContinueMode::AutoContinue, Duration::ZERO);
    let m1_id = m1.id();
    let m2 = memo(&reg, "M2", ContinueMode::AutoContinue, Duration::ZERO);
    let mut goto = command(&reg, CueType::Goto, vec![m1_id]);
    goto.set_continue_mode(ContinueMode::AutoContinue);
    let mut list = list_of(vec![m1, m2, goto]);
    list.playhead_cue_id = Some(m1_id);
    let (ctx, _rx) = test_context();
    let mut transport = Transport::new(ctx);
    let result = transport.go(&mut list).unwrap();
    assert_eq!(
        result.triggered.len(),
        3,
        "each cue once, then the chain stops"
    );
}
