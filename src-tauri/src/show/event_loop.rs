//! Background event loop running at ~30 fps.
//!
//! This task bridges the engines and the Tauri frontend:
//! - Drains [`AudioStatus`] messages from the audio engine's ring buffer.
//! - Drains [`OutputStatus`] messages from the output engine's channel.
//! - Marks cues as completed when their voice ends.
//! - Applies video duration updates to the owning cue.
//! - Fires Auto-Continue chains (Post-Wait based).
//! - Emits `cue-state-changed`, `cue-time-update`, and `master-level`
//!   Tauri events so the UI stays in sync without polling.
//! - Calls [`AudioEngine::gc_voices`] to release stopped audio voice memory.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::Emitter;

use crate::{
    cue::{
        context::{CueContext, CueEvent},
        types::{ContinueMode, CueId, CueState, CueType},
    },
    engine::{
        output_engine::{OutputEngine, OutputStatus},
        ring_command::AudioStatus,
        timecode_types::TcEvent,
        AudioEngine, DmxEngine,
    },
    show::transport::Transport,
    state::workspaces::{emit_to_slot, WorkspaceSlot, Workspaces},
};

/// Target tick interval for the main event loop (~30 fps).
const TICK_MS: u64 = 33;
/// Timer overlay refresh interval — fast enough for smooth millisecond display.
const TIMER_TICK_MS: u64 = 16;
/// If the output stream produces no callback for this long, the audio is frozen
/// (device lost / mid-switch) and running audio cues are paused so their
/// timeline does not drift past the frozen audio.  Above a planned switch's
/// ~tens-of-ms gap, below a perceptible delay.
const AUDIO_FREEZE_MS: u64 = 250;

/// Entry point for the event loop thread.  Loops indefinitely.
///
/// Every open workspace is ticked each time round (QLab: all open workspaces
/// play at once). What the machine produces once — timecode, MIDI, the audio
/// and video engines' reports, the audio-freeze detector, level meters — is
/// read once per tick ([`gather_inputs`]) and handed to each workspace
/// ([`tick_workspace`]), which sends its updates to its own window only.
pub fn run(
    handle: tauri::AppHandle,
    audio_engine: Arc<AudioEngine>,
    output_engine: Arc<OutputEngine>,
    dmx_engine: Arc<DmxEngine>,
    workspaces: Arc<Workspaces>,
    tc_rx: Option<crossbeam_channel::Receiver<TcEvent>>,
    midi_listener: Arc<Mutex<Option<Arc<crate::engine::midi_trigger::MidiTriggerListener>>>>,
) {
    // Spawn a dedicated thread that refreshes the OSD timer overlay at ~60 fps.
    // This is independent of the main 30 fps tick so the millisecond display
    // stays smooth even when the workspace lock is briefly held by a command.
    {
        let ws2 = Arc::clone(&workspaces);
        let oe2 = Arc::clone(&output_engine);
        std::thread::Builder::new()
            .name("cued-timer-refresh".into())
            .spawn(move || timer_refresh_loop(ws2, oe2))
            .expect("Failed to spawn timer refresh thread");
    }

    let mut global = GlobalLoop {
        prev_tc_frame: None,
        last_cb_count: audio_engine.callback_count(),
        cb_last_advance: Instant::now(),
        audio_frozen: false,
        level_synced_at: None,
    };
    let mut per_slot: HashMap<u32, SlotLoop> = HashMap::new();
    // The workspace OSC feedback described last tick (window label).
    let mut feedback_label = String::new();

    loop {
        std::thread::sleep(Duration::from_millis(TICK_MS));
        let inputs = gather_inputs(
            &handle,
            &audio_engine,
            &output_engine,
            &workspaces,
            tc_rx.as_ref(),
            &midi_listener,
            &mut global,
        );
        let slots = workspaces.all();
        per_slot.retain(|n, _| slots.iter().any(|s| s.number == *n));
        let front = workspaces.front();
        // The engines show every open workspace's outputs (a no-op unless
        // they changed — covers open / new / close / crash recovery without
        // hooking every path). Skipped this tick if a workspace is busy.
        crate::commands::workspace_window_cmds::sync_video_outputs(
            &workspaces,
            &output_engine,
            false,
        );
        // OSC feedback describes one workspace: the one chosen in
        // Preferences → OSC if it is open, else the one in front.
        let feedback = feedback_target(&workspaces, &front);
        if feedback != feedback_label {
            feedback_label = feedback.clone();
            // Another show: send everything about it straight away.
            crate::engine::osc_feedback::request_cue_list();
            crate::engine::osc_feedback::request_playhead();
            if let Some(n) = slots.iter().find(|s| s.label == feedback).map(|s| s.number) {
                per_slot.entry(n).or_default().prev_running_cues = vec![CueId::nil()];
            }
        }
        for slot in &slots {
            let st = per_slot.entry(slot.number).or_default();
            tick_workspace(
                &handle,
                &audio_engine,
                &output_engine,
                &dmx_engine,
                slot,
                &inputs,
                st,
                slot.label == feedback,
            );
        }
        // 12. Garbage-collect finished audio voices.
        audio_engine.gc_voices();
    }
}

/// The window label of the workspace OSC feedback describes: the one named
/// in Preferences → OSC when it is open, else the front one.
fn feedback_target(
    workspaces: &crate::state::Workspaces,
    front: &crate::state::WorkspaceSlot,
) -> String {
    let chosen = crate::engine::osc_feedback::workspace();
    if chosen.is_empty() {
        return front.label.clone();
    }
    workspaces
        .find(&chosen)
        .map(|s| s.label.clone())
        .unwrap_or_else(|| front.label.clone())
}

/// Loop state that belongs to the machine (one for all workspaces).
struct GlobalLoop {
    /// Last TC position seen — for the TC dispatcher monotone guard.
    prev_tc_frame: Option<u64>,
    /// Audio-freeze guard (device-loss timeline pause).
    last_cb_count: u64,
    cb_last_advance: Instant,
    audio_frozen: bool,
    /// When the input level monitors were last matched to the triggers.
    level_synced_at: Option<Instant>,
}

/// Loop state of one workspace.
#[derive(Default)]
struct SlotLoop {
    /// Per-group snapshot: (active_child_id, any_child_running), to detect
    /// inner-sequence progress and emit cue-list-refresh.
    prev_group_state: HashMap<CueId, (Option<CueId>, bool)>,
    /// Cue sets tracked for OSC feedback (compared each tick to detect changes).
    prev_running_cues: Vec<CueId>,
    prev_playhead_cue: Option<CueId>,
    /// Fingerprint of the full cue list (number+name), sent on change.
    prev_cue_list_hash: u64,
    /// Cues this workspace paused when the audio froze, to resume after.
    auto_paused: std::collections::HashSet<CueId>,
    /// Input peaks not yet checked against this workspace's sound-level
    /// triggers (kept when its lock was busy, so no loud moment is missed).
    pending_levels: HashMap<String, Vec<f32>>,
    /// Loudest level each trigger heard since the meters were last sent.
    trigger_meters: HashMap<CueId, f32>,
    trigger_meters_sent: Option<Instant>,
}

/// Timecode this tick, for each workspace's triggers.
struct TcTick {
    abs_frame: u64,
    advanced: bool,
    jumped_back: bool,
}

/// The audio stream froze or came back this tick.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FreezeEdge {
    None,
    Froze,
    Thawed,
}

/// What the machine produced this tick, read once and shared by every
/// workspace.
struct TickInputs {
    tc: Option<TcTick>,
    midi_messages: Vec<Vec<u8>>,
    completed_voice_ids: Vec<CueId>,
    withdrawn_voice_ids: Vec<CueId>,
    video_duration_updates: Vec<(CueId, Duration)>,
    freeze: FreezeEdge,
    /// Acting cues (Fade, Stop, Start…) a Group started: each workspace acts
    /// on the ones in its own lists. Taken from the queue once, here — taking
    /// it per workspace would let the first one swallow everyone's.
    acting: Vec<crate::cue::action_queue::Queued>,
    /// Input level monitors: device → per-channel peak since the last tick.
    input_levels: HashMap<String, Vec<f32>>,
}

/// Read what the machine produced this tick (see [`TickInputs`]) and send the
/// machine-wide meters and timecode position.
#[allow(clippy::too_many_arguments)]
fn gather_inputs(
    handle: &tauri::AppHandle,
    audio_engine: &Arc<AudioEngine>,
    output_engine: &Arc<OutputEngine>,
    workspaces: &Workspaces,
    tc_rx: Option<&crossbeam_channel::Receiver<TcEvent>>,
    midi_listener: &Arc<Mutex<Option<Arc<crate::engine::midi_trigger::MidiTriggerListener>>>>,
    global: &mut GlobalLoop,
) -> TickInputs {
    // 0. Timecode.
    let mut tc = None;
    if let Some(rx) = tc_rx {
        let mut latest_pos = None;
        while let Ok(ev) = rx.try_recv() {
            match ev {
                TcEvent::Position(pos) | TcEvent::Started(pos) => latest_pos = Some(pos),
                TcEvent::Stopped => {
                    let _ = handle.emit("timecode-stopped", serde_json::json!({}));
                }
            }
        }
        if let Some(pos) = latest_pos {
            let abs_frame = pos.to_frame_number();
            let advanced = global
                .prev_tc_frame
                .map(|prev| abs_frame > prev)
                .unwrap_or(true);
            let jumped_back = global
                .prev_tc_frame
                .map(|prev| abs_frame < prev)
                .unwrap_or(false);
            global.prev_tc_frame = Some(abs_frame);
            let _ = handle.emit(
                "timecode",
                serde_json::json!({
                    "h": pos.hours, "m": pos.minutes, "s": pos.seconds, "f": pos.frames,
                    "rate": pos.rate.to_string(),
                }),
            );
            tc = Some(TcTick {
                abs_frame,
                advanced,
                jumped_back,
            });
        }
    }

    // 0b. MIDI. MMC transport goes to the front workspace's window, like the
    //     equivalent OSC command.
    let (midi_messages, mmc_device) = midi_listener
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().map(|l| (l.drain(), l.mmc_device())))
        .unwrap_or_default();
    if let Some(device) = mmc_device {
        for message in &midi_messages {
            if let Some(cmd) = crate::engine::midi_trigger::decode_mmc(message, device) {
                log::info!("[midi] MMC {cmd:?}");
                emit_to_slot(
                    handle,
                    &workspaces.front(),
                    "osc-command",
                    serde_json::json!({ "command": cmd.command_name() }),
                );
            }
        }
    }

    // 1. Audio engine reports + meters.
    let mut completed_voice_ids: Vec<CueId> = Vec::new();
    let mut master_peak_l = 0.0_f32;
    let mut master_peak_r = 0.0_f32;
    let mut has_master = false;
    // Per patch slot: heard left/right, then before the patch gain.
    let mut patch_peaks: [[f32; 4]; crate::engine::audio_engine::PATCH_VU_SLOTS] =
        [[0.0; 4]; crate::engine::audio_engine::PATCH_VU_SLOTS];
    let mut has_patch_levels = false;
    for s in audio_engine.drain_status() {
        match s {
            AudioStatus::Completed { voice_id } => completed_voice_ids.push(voice_id),
            AudioStatus::MasterLevels { peak_l, peak_r } => {
                master_peak_l = master_peak_l.max(peak_l);
                master_peak_r = master_peak_r.max(peak_r);
                has_master = true;
            }
            AudioStatus::PatchLevels {
                slot,
                peak_l,
                peak_r,
                pre_l,
                pre_r,
            } => {
                if let Some(p) = patch_peaks.get_mut(slot as usize) {
                    for (acc, v) in p.iter_mut().zip([peak_l, peak_r, pre_l, pre_r]) {
                        *acc = acc.max(v);
                    }
                    has_patch_levels = true;
                }
            }
            _ => {}
        }
    }

    // 2. Output engine reports.
    let mut video_duration_updates: Vec<(CueId, Duration)> = Vec::new();
    let mut withdrawn_voice_ids: Vec<CueId> = Vec::new();
    for s in output_engine.drain_status() {
        match s {
            OutputStatus::Completed { voice_id } => {
                completed_voice_ids.push(voice_id);
                output_engine.gc_voice(voice_id);
            }
            OutputStatus::Withdrawn { voice_id } => {
                completed_voice_ids.push(voice_id);
                withdrawn_voice_ids.push(voice_id);
            }
            OutputStatus::Duration {
                voice_id,
                duration_ms,
            } => video_duration_updates.push((voice_id, Duration::from_millis(duration_ms))),
            OutputStatus::Error { voice_id, message } => {
                log::warn!("Output voice {voice_id} error: {message}");
            }
        }
    }

    if has_master {
        let _ = handle.emit(
            "master-level",
            serde_json::json!({ "peak_l": master_peak_l, "peak_r": master_peak_r }),
        );
    }
    if has_patch_levels {
        let levels: Vec<serde_json::Value> = patch_peaks
            .iter()
            .enumerate()
            .filter(|(_, p)| p.iter().any(|v| *v > 0.0))
            .map(|(slot, [l, r, pre_l, pre_r])| {
                // Which patch this meter is (slots are machine-wide, by patch).
                let patch = crate::engine::patch_meters::patch_in(slot);
                serde_json::json!({
                    "slot": slot, "patch_id": patch, "peak_l": l, "peak_r": r,
                    "pre_l": pre_l, "pre_r": pre_r,
                })
            })
            .collect();
        let _ = handle.emit("patch-levels", serde_json::json!({ "levels": levels }));
    }

    // 3b. Audio-freeze detector: see `tick_workspace` for what it does.
    let cb = audio_engine.callback_count();
    if cb != global.last_cb_count {
        global.last_cb_count = cb;
        global.cb_last_advance = Instant::now();
    }
    let frozen_now = global.cb_last_advance.elapsed() >= Duration::from_millis(AUDIO_FREEZE_MS);
    let freeze = match (frozen_now, global.audio_frozen) {
        (true, false) => FreezeEdge::Froze,
        (false, true) => FreezeEdge::Thawed,
        _ => FreezeEdge::None,
    };
    global.audio_frozen = frozen_now;

    TickInputs {
        tc,
        midi_messages,
        completed_voice_ids,
        withdrawn_voice_ids,
        video_duration_updates,
        freeze,
        acting: crate::cue::action_queue::take_all(),
        input_levels: read_input_levels(workspaces, global),
    }
}

/// Keep an input level monitor open for each device a sound-level trigger
/// listens to (re-checked twice a second), and read their peaks.
fn read_input_levels(
    workspaces: &Workspaces,
    global: &mut GlobalLoop,
) -> HashMap<String, Vec<f32>> {
    let due = global
        .level_synced_at
        .is_none_or(|t| t.elapsed() >= Duration::from_millis(500));
    if due {
        global.level_synced_at = Some(Instant::now());
        let mut wanted = std::collections::HashSet::new();
        let mut all_read = true;
        for slot in workspaces.all() {
            match slot.workspace.try_lock() {
                Ok(ws) => wanted.extend(crate::show::level_trigger::devices_wanted(&ws)),
                Err(_) => all_read = false,
            }
        }
        // A busy workspace might still want its device: never close on a
        // partial view.
        if all_read {
            crate::engine::level_monitor::sync(&wanted);
        }
    }
    crate::engine::level_monitor::snapshot()
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn make_context(
    audio_engine: &Arc<AudioEngine>,
    output_engine: &Arc<OutputEngine>,
    dmx_engine: &Arc<DmxEngine>,
    stop_fade_ms: u32,
    output_patches: Vec<crate::engine::device_manager::OutputPatch>,
    default_patch_id: Option<uuid::Uuid>,
    osc_patches: Vec<crate::engine::osc_patch::OscPatch>,
    fixtures: Vec<crate::engine::fixture::PatchedFixture>,
    fixture_groups: Vec<crate::engine::fixture::FixtureGroup>,
    input_patches: Vec<crate::engine::audio_input::InputPatch>,
    audio_buffer_size: u32,
) -> CueContext {
    let (tx, _rx) = crossbeam_channel::unbounded::<CueEvent>();
    CueContext::new(
        audio_engine.clone(),
        output_engine.clone(),
        tx,
        stop_fade_ms,
        output_patches,
        default_patch_id,
        osc_patches,
        dmx_engine.clone(),
        fixtures,
        fixture_groups,
        input_patches,
        audio_buffer_size,
    )
}

/// Action-elapsed time for UI / OSC displays, in ms.
///
/// Sliced cues report the engine's **media position** instead of wall-clock
/// time: a vamping segment holds its file position while the clock runs on,
/// so wall-clock bars kept sweeping and looping (and stayed wrong after a
/// devamp, which only the engine knows about).  Unsliced cues keep the
/// cue's own wall-clock `action_elapsed()`.
fn media_elapsed_ms(
    cue: &dyn crate::cue::traits::Cue,
    audio_engine: &Arc<AudioEngine>,
    output_engine: &Arc<OutputEngine>,
) -> u64 {
    if cue.uses_sliced_playback() {
        let media_pos = if cue.is_visual() {
            cue.playing_voice_id()
                .and_then(|v| output_engine.voice_position_ms(v))
        } else {
            cue.playing_voice_id()
                .and_then(|v| audio_engine.voice_position_ms(v))
        };
        if let Some(pos) = media_pos {
            return pos;
        }
    }
    cue.action_elapsed().as_millis() as u64
}

/// OSC progress values for one cue: `(progress 0..1, elapsed s, remaining s,
/// duration s)`; `remaining`/`duration` are `-1.0` when unknown.
///
/// Without a total duration (vamp, ∞ loop, live feed) the progress falls back
/// to the position within one file pass — a gauge then follows the loop just
/// like the in-app bars.
fn progress_values(
    elapsed_ms: u64,
    duration_ms: Option<u64>,
    file_duration_ms: Option<u64>,
) -> (f32, f32, f32, f32) {
    let elapsed_s = elapsed_ms as f32 / 1000.0;
    match duration_ms {
        Some(d) if d > 0 => {
            let progress = (elapsed_ms as f32 / d as f32).clamp(0.0, 1.0);
            let remaining_s = d.saturating_sub(elapsed_ms) as f32 / 1000.0;
            (progress, elapsed_s, remaining_s, d as f32 / 1000.0)
        }
        _ => {
            let progress = match file_duration_ms {
                Some(fd) if fd > 0 => ((elapsed_ms % fd) as f32 / fd as f32).clamp(0.0, 1.0),
                _ => 0.0,
            };
            (progress, elapsed_s, -1.0, -1.0)
        }
    }
}

/// Collect `cue-time-update` snapshots recursively, including children of
/// running Group cues.
fn collect_time_snapshots(
    cues: &[Box<dyn crate::cue::traits::Cue>],
    audio_engine: &Arc<AudioEngine>,
    output_engine: &Arc<OutputEngine>,
) -> Vec<(CueId, u64, u64, Option<u64>)> {
    let mut result = Vec::new();
    for cue in cues {
        if cue.state() == CueState::Running || cue.state() == CueState::Paused {
            let action_elapsed = media_elapsed_ms(cue.as_ref(), audio_engine, output_engine);
            result.push((
                cue.id(),
                cue.elapsed().as_millis() as u64,
                action_elapsed,
                cue.duration()
                    .map(|d| (d.as_millis() as u64).saturating_sub(action_elapsed)),
            ));
        }
        if let Some(children) = cue.child_cues() {
            result.extend(collect_time_snapshots(
                children,
                audio_engine,
                output_engine,
            ));
        }
    }
    result
}

/// Collect the ids of `cue` and every descendant that is Running or Paused.
/// Used when a Fade force-stops a target so the UI can be told which cues
/// (including group children) are no longer active.
fn collect_running_ids(cue: &dyn crate::cue::traits::Cue, out: &mut Vec<CueId>) {
    if cue.state() == CueState::Running || cue.state() == CueState::Paused {
        out.push(cue.id());
    }
    if let Some(children) = cue.child_cues() {
        for ch in children {
            collect_running_ids(ch.as_ref(), out);
        }
    }
}

/// Reset any RUNNING group child whose audio voice has completed.
///
/// The top-level completion detector (step 6) does not descend into group
/// children, and audio cues never self-complete, so a group must reap its own
/// children.  A group can only detect a child via wall-clock `duration()`, which
/// is `None` while the child is still preloading (its buffer is played but
/// `cached_duration` isn't set yet).  Such a child would linger in Running
/// forever — stalling the group.  This closes the gap by resetting children
/// whose voice the engine reported completed, at any nesting depth.
fn reap_voice_completed_children(
    cues: &mut [Box<dyn crate::cue::traits::Cue>],
    completed: &[CueId],
) {
    for cue in cues.iter_mut() {
        if let Some(children) = cue.child_cues_mut() {
            for child in children.iter_mut() {
                let voice_done = child.state() == CueState::Running
                    && child
                        .playing_voice_id()
                        .map(|v| completed.contains(&v))
                        .unwrap_or(false);
                if voice_done {
                    let _ = child.reset();
                }
            }
            reap_voice_completed_children(children, completed);
        }
    }
}

/// One workspace's tick: everything that touches its cues, with updates sent
/// to its own window. `is_feedback`: this is the workspace OSC feedback
/// describes (see `feedback_target`).
#[allow(clippy::too_many_arguments)]
fn tick_workspace(
    handle: &tauri::AppHandle,
    audio_engine: &Arc<AudioEngine>,
    output_engine: &Arc<OutputEngine>,
    dmx_engine: &Arc<DmxEngine>,
    slot: &WorkspaceSlot,
    inputs: &TickInputs,
    st: &mut SlotLoop,
    is_feedback: bool,
) {
    let workspace = &slot.workspace;
    let prev_group_state = &mut st.prev_group_state;
    let prev_running_cues = &mut st.prev_running_cues;
    let prev_playhead_cue = &mut st.prev_playhead_cue;
    let prev_cue_list_hash = &mut st.prev_cue_list_hash;
    let auto_paused = &mut st.auto_paused;
    let completed_voice_ids = &inputs.completed_voice_ids;
    let withdrawn_voice_ids = &inputs.withdrawn_voice_ids;
    let emit = |event: &str, payload: serde_json::Value| emit_to_slot(handle, slot, event, payload);

    // ------------------------------------------------------------------
    // 0. Timecode, MIDI and time-of-day triggers of this workspace's lists.
    // ------------------------------------------------------------------
    // (list_id, cue_id) pairs fired via the real GO path further down, once
    // the engine context is assembled.
    let mut tc_fire: Vec<(uuid::Uuid, CueId)> = Vec::new();
    if let Some(tc) = inputs.tc.as_ref().filter(|t| t.advanced || t.jumped_back) {
        let abs_frame = tc.abs_frame;
        if let Ok(mut ws) = workspace.try_lock() {
            for cl in &mut ws.cue_lists {
                if !cl.tc_config.enabled {
                    continue;
                }
                // Re-arm on jump back: lower the covered mark to the rewound
                // position so triggers ahead of it fire again.
                if tc.jumped_back {
                    cl.tc_last_triggered_frame = abs_frame;
                }
                // Fire every cue whose trigger sits in (last_triggered_frame, abs_frame].
                let crossed = cl.tc_triggers_crossed(abs_frame);
                // Timecode input overridden off: the position still tracks (no
                // burst of cues when it comes back on), but nothing fires.
                if crossed.is_empty()
                    || !crate::engine::overrides::enabled(
                        crate::engine::overrides::Channel::TimecodeIn,
                    )
                {
                    if !crossed.is_empty() {
                        cl.tc_last_triggered_frame = abs_frame;
                    }
                    continue;
                }
                cl.tc_last_triggered_frame = abs_frame;
                for cue_id in crossed {
                    if cl.get_mut_recursive(&cue_id).is_none() {
                        continue;
                    };
                    tc_fire.push((cl.id, cue_id));
                }
            }
        }
    }

    // MIDI: a message *is* the event (no monotone guard), so pressing the same
    // key twice fires the cue twice.
    if !inputs.midi_messages.is_empty() {
        if let Ok(ws) = workspace.try_lock() {
            for message in &inputs.midi_messages {
                for cl in &ws.cue_lists {
                    for cue_id in cl.midi_triggers_matching(message) {
                        // A trigger left behind by a deleted cue fires nothing.
                        if cl.get_recursive(&cue_id).is_none() {
                            continue;
                        }
                        tc_fire.push((cl.id, cue_id));
                    }
                }
            }
        }
    }

    // Wall-clock triggers: fire cues whose time of day was just crossed. A
    // missed tick (lock busy) is caught up next tick — the window is edge-based.
    if let Ok(mut ws) = workspace.try_lock() {
        let now = jiff::ZonedDateTime::now().datetime();
        for cl in ws.cue_lists.iter_mut() {
            if cl.wallclock_triggers.is_empty() {
                continue;
            }
            for cue_id in cl.wallclock_due(now) {
                log::info!("[wallclock] firing cue {cue_id}");
                tc_fire.push((cl.id, cue_id));
            }
        }
    }

    // Bars and beats: follow each list's anchor cue, and GO the cues that
    // were waiting for this beat.
    if let Ok(mut ws) = workspace.try_lock() {
        let now = Instant::now();
        for cl in ws.cue_lists.iter_mut() {
            if cl.tempo.is_none() && cl.pending_quantized.is_empty() {
                continue;
            }
            crate::show::tempo::track_anchor(cl, now);
            for cue_id in crate::show::tempo::take_due(cl, now) {
                tc_fire.push((cl.id, cue_id));
            }
        }
    }

    // Sound-level triggers: fire cues whose input just got loud.
    for (dev, peaks) in &inputs.input_levels {
        let acc = st.pending_levels.entry(dev.clone()).or_default();
        if acc.len() < peaks.len() {
            acc.resize(peaks.len(), 0.0);
        }
        for (a, p) in acc.iter_mut().zip(peaks) {
            *a = a.max(*p);
        }
    }
    if !st.pending_levels.is_empty() {
        if let Ok(mut ws) = workspace.try_lock() {
            let levels = std::mem::take(&mut st.pending_levels);
            let patches = ws.input_patches.clone();
            let now = Instant::now();
            for cl in ws.cue_lists.iter_mut() {
                for cue_id in crate::show::level_trigger::due(cl, &patches, &levels, now) {
                    log::info!("[level] firing cue {cue_id}");
                    tc_fire.push((cl.id, cue_id));
                }
                for (&id, t) in &cl.level_triggers {
                    if let Some(p) = patches.iter().find(|p| p.id == t.input_patch_id) {
                        if let Some(peaks) = levels.get(&p.device_id) {
                            let db = crate::show::level_trigger::heard_level(t, p, peaks);
                            let m = st.trigger_meters.entry(id).or_insert(-200.0);
                            *m = m.max(db);
                        }
                    }
                }
            }
        }
    }
    // The Triggers tab's meter (10 a second, only while something listens).
    if !st.trigger_meters.is_empty()
        && st
            .trigger_meters_sent
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(100))
    {
        st.trigger_meters_sent = Some(Instant::now());
        let meters: HashMap<String, f32> = std::mem::take(&mut st.trigger_meters)
            .into_iter()
            .map(|(id, db)| (id.to_string(), db.max(-120.0)))
            .collect();
        emit_to_slot(
            handle,
            slot,
            "level-trigger-meters",
            serde_json::json!({ "levels": meters }),
        );
    }

    let video_duration_updates = &inputs.video_duration_updates;
    let mut emit_workspace_modified = false;

    // ------------------------------------------------------------------
    // 3. Lock the workspace (non-blocking; skip tick if a command holds it).
    // ------------------------------------------------------------------
    let mut ws = match workspace.try_lock() {
        Ok(w) => w,
        Err(_) => return,
    };

    let stop_fade_ms = ws.preferences.audio.default_fade_out_ms;
    let ws_patches = ws.output_patches.clone();
    let ws_default_patch = ws.default_output_patch_id;
    let ws_osc_patches = ws.osc_patches.clone();
    let ws_fixtures = ws.fixtures.clone();
    let ws_fixture_groups = ws.fixture_groups.clone();
    let ws_input_patches = ws.input_patches.clone();
    let ws_buffer_size = ws.preferences.audio.audio_buffer_size;
    let active_list_id = ws.active_cue_list_id;

    if ws.cue_lists.is_empty() {
        return;
    }

    let tick_ctx = make_context(
        audio_engine,
        output_engine,
        dmx_engine,
        stop_fade_ms,
        ws_patches.clone(),
        ws_default_patch,
        ws_osc_patches.clone(),
        ws_fixtures.clone(),
        ws_fixture_groups.clone(),
        ws_input_patches.clone(),
        ws_buffer_size,
    );

    // ------------------------------------------------------------------
    // 3b. Audio-freeze guard.  When the output stream stops producing
    //     callbacks (device pulled, or briefly during a switch), pause every
    //     running audio cue so its wall-clock timeline freezes in sync with
    //     the frozen (preserved) audio — otherwise the clock keeps advancing,
    //     hits `duration`, and the cue completes while its audio is still
    //     queued and unstoppable.  Resume them when callbacks return.
    // ------------------------------------------------------------------
    let mut just_paused: Vec<CueId> = Vec::new();
    let mut just_resumed: Vec<CueId> = Vec::new();
    if inputs.freeze == FreezeEdge::Froze {
        for cl in ws.cue_lists.iter_mut() {
            for cue in cl.cues.iter_mut() {
                if cue.state() == CueState::Running
                    && cue.playing_voice_id().is_some()
                    && cue.pause(&tick_ctx).is_ok()
                {
                    auto_paused.insert(cue.id());
                    just_paused.push(cue.id());
                }
            }
        }
    } else if inputs.freeze == FreezeEdge::Thawed {
        for cl in ws.cue_lists.iter_mut() {
            for cue in cl.cues.iter_mut() {
                if !(auto_paused.contains(&cue.id()) && cue.state() == CueState::Paused) {
                    continue;
                }
                // Video: mpv (its own clock) kept playing during the ~250 ms
                // detection window while the paired audio voice was frozen, so
                // they desynced.  Re-anchor the audio voice to mpv's *actual*
                // position (time-pos) — without moving the picture — so audio
                // catches up precisely before playback resumes.
                if cue.cue_type() == CueType::Video {
                    if let Some(voice) = cue.playing_voice_id() {
                        tick_ctx.output_engine.resync_audio_to_video(voice);
                    }
                }
                if cue.resume(&tick_ctx).is_ok() {
                    just_resumed.push(cue.id());
                }
            }
        }
        auto_paused.clear();
    }

    // ------------------------------------------------------------------
    // 4. Apply video duration updates — search every cue list.
    // ------------------------------------------------------------------
    'duration_update: for (voice_id, duration) in video_duration_updates {
        for cl in ws.cue_lists.iter_mut() {
            for cue in cl.cues.iter_mut() {
                if cue.playing_voice_id() == Some(*voice_id) {
                    cue.set_runtime_duration(*duration);
                    emit_workspace_modified = true;
                    continue 'duration_update;
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // 5-9. Per-list: tick, completion, auto-continue/follow, GO.
    //      We collect cue list IDs first to avoid borrow issues.
    // ------------------------------------------------------------------
    let cue_list_ids: Vec<uuid::Uuid> = ws.cue_lists.iter().map(|cl| cl.id).collect();

    // Aggregate results across all lists for event emission.
    let mut all_newly_completed: Vec<(CueId, ContinueMode, Duration)> = Vec::new();
    let mut all_time_snapshots: Vec<(CueId, u64, u64, Option<u64>)> = Vec::new();
    let mut all_go_triggered: Vec<CueId> = Vec::new();
    let mut all_crossfade_started: Vec<CueId> = Vec::new();
    let mut all_go_stopped: Vec<CueId> = Vec::new();
    let mut all_seq_group_playheads: Vec<Option<CueId>> = Vec::new();
    let mut group_child_changed = false;

    // Lists whose auto-continue chain needs a GO this tick.
    let mut should_go_lists: std::collections::HashSet<uuid::Uuid> =
        std::collections::HashSet::new();

    // Resolve pending auto-follow delays and collect which lists need a GO.
    let now = Instant::now();
    for cl in ws.cue_lists.iter_mut() {
        if cl.take_due_continues(now) {
            should_go_lists.insert(cl.id);
        }
    }

    for &list_id in &cue_list_ids {
        // 5. Tick all Running cues.
        if let Some(cl) = ws.cue_list_by_id_mut(list_id) {
            for cue in cl.cues.iter_mut() {
                let state = cue.state();
                if state == CueState::Running
                    || (state == CueState::Paused && cue.ticks_while_paused())
                {
                    let _ = cue.tick(&tick_ctx);
                }
            }
            // Crossfades that had to wait (the Fade's pre-wait, the incoming
            // cue's pre-wait or first frame) are set up as soon as they can be.
            let started = crate::show::crossfade::advance_pending(cl, &tick_ctx);
            if !started.is_empty() {
                // The incoming cue may sit in a group: resync the whole tree.
                group_child_changed = true;
                all_crossfade_started.extend(started);
            }
        }

        // 5a. A `stop_at_end` Fade that just finished asks (via take_fade_stop_targets)
        //     for its target CUES to be stopped — stopping voices alone leaves the
        //     targets (and group children) in the Running state.  hard_stop resets
        //     their state and recurses into groups.  We record every id that was
        //     running (target + descendants) so step 11 emits `cue-state-changed`
        //     for them; otherwise the UI keeps showing them RUNNING until the next
        //     GO forces a full refresh.
        let mut fade_stopped_ids: Vec<CueId> = Vec::new();
        let fade_stop_targets: Vec<CueId> = ws
            .cue_list_by_id_mut(list_id)
            .map(|cl| {
                cl.cues
                    .iter_mut()
                    .flat_map(|c| c.take_fade_stop_targets())
                    .collect()
            })
            .unwrap_or_default();
        if !fade_stop_targets.is_empty() {
            if let Some(cl) = ws.cue_list_by_id_mut(list_id) {
                for tid in fade_stop_targets {
                    if let Some(target) = cl.get_mut_recursive(&tid) {
                        if target.is_running() || target.is_paused() {
                            collect_running_ids(target, &mut fade_stopped_ids);
                            let _ = target.hard_stop(&tick_ctx);
                        }
                    }
                }
            }
        }

        // 5b. Release the outer Playhead once a Sequential group has fired its
        //     last child (overlapping children may still be playing out).  This
        //     covers Auto-Continue/Follow reaching the last child without a GO;
        //     the transport handles the manual-GO case synchronously.
        let release_ph = ws.cue_list_by_id(list_id).and_then(|cl| {
            cl.playhead_cue_id.filter(|ph| {
                cl.cues
                    .iter()
                    .any(|c| c.id() == *ph && c.released_playhead())
            })
        });
        if release_ph.is_some() {
            if let Some(cl) = ws.cue_list_by_id_mut(list_id) {
                cl.advance_playhead();
            }
            let ph = ws.cue_list_by_id(list_id).and_then(|cl| cl.playhead_cue_id);
            all_seq_group_playheads.push(ph);
        }

        // 6. Detect completions.
        let mut newly_completed: Vec<(CueId, ContinueMode, Duration)> = Vec::new();
        let mut advance_playhead_ids: Vec<CueId> = Vec::new();
        // GOs owed after a post-wait that outlasted its cue: (cue, due).
        let mut late_continues: Vec<(CueId, Instant)> = Vec::new();

        if let Some(cl) = ws.cue_list_by_id_mut(list_id) {
            // Reap nested children whose voice completed first, so a group whose
            // last child just finished can be detected complete this same tick.
            reap_voice_completed_children(&mut cl.cues, completed_voice_ids);

            let current_playhead = cl.playhead_cue_id;
            for cue in cl.cues.iter_mut() {
                if cue.state() != CueState::Running {
                    continue;
                }
                let voice_done = cue
                    .playing_voice_id()
                    .map(|vid| completed_voice_ids.contains(&vid))
                    .unwrap_or(false);
                let time_done = cue
                    .duration()
                    .map(|d| cue.action_elapsed() >= d)
                    .unwrap_or(false);
                let group_done = cue.is_complete();
                if voice_done || time_done || group_done {
                    let id = cue.id();
                    let withdrawn = cue
                        .playing_voice_id()
                        .is_some_and(|vid| withdrawn_voice_ids.contains(&vid));
                    let cm = if withdrawn {
                        ContinueMode::DoNotContinue
                    } else {
                        cue.continue_mode()
                    };
                    let pw = cue.post_wait();
                    // An Auto-Continue cue that finished before its post-wait
                    // ran out still owes the next GO (post-wait counts from GO).
                    if cm == ContinueMode::AutoContinue
                        && !cue.is_auto_continue_fired()
                        && !pw.is_zero()
                    {
                        let left = pw.saturating_sub(cue.action_elapsed());
                        late_continues.push((id, Instant::now() + left));
                    }
                    if cue.holds_playhead() && current_playhead == Some(id) {
                        advance_playhead_ids.push(id);
                    }
                    let _ = cue.reset();
                    newly_completed.push((id, cm, pw));
                }
            }
        }

        // Fade-stopped cues (target + descendants) are reported as completed so
        // the UI clears them.  DoNotContinue so they never chain a follow-on cue.
        if !fade_stopped_ids.is_empty() {
            // Force a full cue-list refresh so nested state + green playhead
            // highlights resync (they derive from the whole cue tree).
            group_child_changed = true;
            for id in fade_stopped_ids {
                newly_completed.push((id, ContinueMode::DoNotContinue, Duration::ZERO));
            }
        }

        // Advance playhead for sequential groups that held it.
        let mut playhead_advanced = false;
        if let Some(cl) = ws.cue_list_by_id_mut(list_id) {
            for id in &advance_playhead_ids {
                if cl.playhead_cue_id == Some(*id) {
                    cl.advance_playhead();
                    playhead_advanced = true;
                }
            }
        }
        if playhead_advanced {
            let ph = ws.cue_list_by_id(list_id).and_then(|cl| cl.playhead_cue_id);
            all_seq_group_playheads.push(ph);
        }

        // 7. Time snapshots.
        if let Some(cl) = ws.cue_list_by_id(list_id) {
            all_time_snapshots.extend(collect_time_snapshots(
                &cl.cues,
                audio_engine,
                output_engine,
            ));
        }

        // 8. Auto-Continue / Auto-Follow detection.
        let delayed_ac_ids: Vec<CueId> = ws
            .cue_list_by_id(list_id)
            .map(|cl| {
                cl.cues
                    .iter()
                    .filter(|c| {
                        c.state() == CueState::Running
                            && c.continue_mode() == ContinueMode::AutoContinue
                            && !c.is_auto_continue_fired()
                            && c.is_action_started()
                            && c.action_elapsed() >= c.post_wait()
                    })
                    .map(|c| c.id())
                    .collect()
            })
            .unwrap_or_default();

        if let Some(cl) = ws.cue_list_by_id_mut(list_id) {
            for id in &delayed_ac_ids {
                if let Some(cue) = cl.cues.iter_mut().find(|c| c.id() == *id) {
                    cue.mark_auto_continue_fired();
                }
            }
        }
        if !delayed_ac_ids.is_empty() {
            should_go_lists.insert(list_id);
        }

        for (cue_id, cm, pw) in &newly_completed {
            if *cm == ContinueMode::AutoFollow {
                if pw.is_zero() {
                    should_go_lists.insert(list_id);
                } else {
                    late_continues.push((*cue_id, Instant::now() + *pw));
                }
            }
        }
        if let Some(cl) = ws.cue_list_by_id_mut(list_id) {
            for (cue_id, due) in late_continues {
                cl.schedule_continue(cue_id, due);
            }
        }

        all_newly_completed.extend(newly_completed);

        // Group-child change detection (for cue-list-refresh event).
        if let Some(cl) = ws.cue_list_by_id(list_id) {
            let current: Vec<(CueId, Option<CueId>, bool)> = cl
                .cues
                .iter()
                .filter(|c| c.child_cues().is_some() && c.state() == CueState::Running)
                .map(|c| {
                    let active = c.active_child_id();
                    let any_running = c
                        .child_cues()
                        .map(|ch| ch.iter().any(|child| child.state() == CueState::Running))
                        .unwrap_or(false);
                    (c.id(), active, any_running)
                })
                .collect();
            for (id, active, any_running) in &current {
                let (prev_active, prev_running) =
                    prev_group_state.get(id).copied().unwrap_or((None, false));
                if *active != prev_active || *any_running != prev_running {
                    group_child_changed = true;
                }
            }
            for (id, active, any_running) in current {
                prev_group_state.insert(id, (active, any_running));
            }
        }
    }

    // 9. Fire Auto-Continue / Auto-Follow GO for each list that needs it.
    for &list_id in &should_go_lists {
        if let Some(cl) = ws.cue_list_by_id_mut(list_id) {
            let context = make_context(
                audio_engine,
                output_engine,
                dmx_engine,
                stop_fade_ms,
                ws_patches.clone(),
                ws_default_patch,
                ws_osc_patches.clone(),
                ws_fixtures.clone(),
                ws_fixture_groups.clone(),
                ws_input_patches.clone(),
                ws_buffer_size,
            );
            let mut transport = Transport::new(context);
            if let Ok(result) = transport.go(cl) {
                if let Some(&fired) = result.triggered.first() {
                    crate::commands::transport_cmds::note_recorded_go(fired, cl, handle);
                }
                all_go_triggered.extend(result.triggered);
                all_go_stopped.extend(result.stopped);
            }
        }
    }

    // 9b. Fire cues whose timecode trigger was crossed this tick (section 0),
    //     through the same real GO path so playback actually starts and
    //     Auto-Continue / Auto-Follow chains still work.
    // A backup following its main fires only what the main sends; the main
    // mirrors every trigger it fires.
    if crate::sync::is_following() {
        tc_fire.clear();
    }
    for (list_id, cue_id) in &tc_fire {
        if let Some(state) = tauri::Manager::try_state::<crate::state::AppState>(handle) {
            crate::sync::publish_for(
                &state.workspaces,
                slot,
                crate::sync::protocol::TransportEvent::GoCue {
                    list_id: *list_id,
                    cue_id: *cue_id,
                },
            );
        }
        if let Some(cl) = ws.cue_list_by_id_mut(*list_id) {
            let context = make_context(
                audio_engine,
                output_engine,
                dmx_engine,
                stop_fade_ms,
                ws_patches.clone(),
                ws_default_patch,
                ws_osc_patches.clone(),
                ws_fixtures.clone(),
                ws_fixture_groups.clone(),
                ws_input_patches.clone(),
                ws_buffer_size,
            );
            let mut transport = Transport::new(context);
            if let Ok(result) = transport.go_by_id(cl, cue_id) {
                all_go_triggered.extend(result.triggered);
                all_go_stopped.extend(result.stopped);
            }
        }
    }

    // 9c. Acting cues (Fade, Stop, Devamp, Start, Goto…) that a Group started
    //     — at once or after a Pre-Wait — queued themselves in their go();
    //     carry out what they do to other cues here, with the list in hand.
    for queued in &inputs.acting {
        // The transport may have acted on it while this tick began (GO).
        if crate::cue::action_queue::was_handled(queued) {
            continue;
        }
        let acting_id = queued.id;
        let Some(cl) = ws
            .cue_lists
            .iter_mut()
            .find(|cl| cl.get_recursive(&acting_id).is_some())
        else {
            continue;
        };
        let context = make_context(
            audio_engine,
            output_engine,
            dmx_engine,
            stop_fade_ms,
            ws_patches.clone(),
            ws_default_patch,
            ws_osc_patches.clone(),
            ws_fixtures.clone(),
            ws_fixture_groups.clone(),
            ws_input_patches.clone(),
            ws_buffer_size,
        );
        let mut transport = Transport::new(context);
        let outcome = transport.run_actions(cl, acting_id);
        all_go_triggered.extend(outcome.commanded);
        all_go_triggered.extend(outcome.crossfade_started);
        all_go_stopped.extend(outcome.stopped);
    }

    // Capture final playhead for the GO event (active list only, matching QLab).
    // `Some(None)` = a GO ran the playhead off the end of the list; the UI
    // must hear that too, or it keeps showing the last cue as next.
    let go_final_playhead: Option<Option<CueId>> = if !all_go_triggered.is_empty() {
        ws.active_cue_list().map(|cl| cl.playhead_cue_id)
    } else {
        None
    };

    // ------------------------------------------------------------------
    // 10. Detect running-cue-set / playhead changes for OSC feedback
    //     (active cue list only — matches QLab OSC behavior).
    //
    // This is the ONLY consumer of the per-tick cue-list flatten + fingerprint,
    // which is O(cues) and, in a large show (200+ cues), a real 30 fps drag.
    // Skip it entirely unless OSC feedback is on (or a one-shot refresh was
    // requested) — the common case pays nothing.
    // ------------------------------------------------------------------
    // Non-consuming peek — the inner block still consumes the flags when it sends.
    // OSC feedback describes one workspace (one destination).
    let osc_feedback_active = is_feedback
        && (crate::engine::osc_feedback::is_enabled()
            || crate::engine::osc_feedback::any_request_pending());
    let (running_payload, progress_payload, playhead_payload, cue_list_payload) =
        if !osc_feedback_active {
            (None, None, None, None)
        } else if let Some(active_cl) = ws.cue_list_by_id(active_list_id) {
            let running_now = all_running_cues_info(&active_cl.cues, audio_engine, output_engine);
            let playhead_now = active_cl
                .playhead_cue_id
                .and_then(|ph_id| find_cue_info(&active_cl.cues, ph_id));

            // Media progress: a continuous stream (rate-gated), unlike the
            // change-driven payloads below.  Same slot order as send_running.
            let progress_p: Option<Vec<crate::engine::osc_feedback::ProgressSlot>> =
                if crate::engine::osc_feedback::progress_due() {
                    Some(running_now.iter().map(|(_, _, _, p)| *p).collect())
                } else {
                    None
                };

            let running_ids: Vec<CueId> = running_now.iter().map(|(id, _, _, _)| *id).collect();
            let running_p: Option<Vec<(String, String)>> = if running_ids != *prev_running_cues {
                *prev_running_cues = running_ids;
                Some(
                    running_now
                        .into_iter()
                        .map(|(_, n, name, _)| (n, name))
                        .collect(),
                )
            } else {
                None
            };

            let playhead_p: Option<(String, String)> = {
                let id = playhead_now.as_ref().map(|(id, _, _)| *id);
                if id != *prev_playhead_cue || crate::engine::osc_feedback::is_playhead_requested()
                {
                    *prev_playhead_cue = id;
                    Some(
                        playhead_now
                            .map(|(_, n, name)| (n, name))
                            .unwrap_or_default(),
                    )
                } else {
                    None
                }
            };

            let all_cues = all_cues_flat(&active_cl.cues);
            let cue_list_hash = fingerprint_cue_list(&all_cues);
            let cue_list_p: Option<Vec<(String, String)>> = if cue_list_hash != *prev_cue_list_hash
                || crate::engine::osc_feedback::is_cue_list_requested()
            {
                *prev_cue_list_hash = cue_list_hash;
                Some(all_cues)
            } else {
                None
            };

            (running_p, progress_p, playhead_p, cue_list_p)
        } else {
            (None, None, None, None)
        };

    // Rename for clarity in the rest of the function.
    let newly_completed = all_newly_completed;
    let time_snapshots = all_time_snapshots;
    // Report each fired cue's real state: an instant cue (Memo, OSC, Stop…)
    // has already finished, and announcing it as "running" left it stuck on
    // RUNNING in the UI, since nothing would ever say it stopped.
    let go_triggered: Vec<(CueId, &'static str)> = all_go_triggered
        .into_iter()
        .map(|id| {
            let state = ws
                .cue_lists
                .iter()
                .find_map(|cl| cl.get_recursive(&id))
                .map(|c| c.state());
            let label = match state {
                Some(CueState::Running) => "running",
                Some(CueState::Paused) => "paused",
                _ => "standby",
            };
            (id, label)
        })
        .collect();
    let go_stopped = all_go_stopped;

    drop(ws);

    if let Some(cues) = running_payload {
        crate::engine::osc_feedback::send_running(&cues);
    }
    if let Some(slots) = progress_payload {
        crate::engine::osc_feedback::send_progress(&slots);
    }
    if let Some((number, name)) = playhead_payload {
        crate::engine::osc_feedback::send_playhead(&number, &name);
    }
    if let Some(cues) = cue_list_payload {
        crate::engine::osc_feedback::send_cue_list(&cues);
    }

    // ------------------------------------------------------------------
    // 11. Emit all events.
    // ------------------------------------------------------------------

    for (cue_id, _, _) in &newly_completed {
        emit(
            "cue-state-changed",
            serde_json::json!({
                "cue_id": cue_id,
                "old_state": "running",
                "new_state": "standby",
            }),
        );
    }

    // Audio-freeze pause / resume (device-loss timeline guard).
    for cue_id in &just_paused {
        emit(
            "cue-state-changed",
            serde_json::json!({
                "cue_id": cue_id, "old_state": "running", "new_state": "paused",
            }),
        );
    }
    for cue_id in &just_resumed {
        emit(
            "cue-state-changed",
            serde_json::json!({
                "cue_id": cue_id, "old_state": "paused", "new_state": "running",
            }),
        );
    }

    // Cues a crossfade started once its Fade's pre-wait was over.
    for cue_id in &all_crossfade_started {
        emit(
            "cue-state-changed",
            serde_json::json!({
                "cue_id": cue_id, "old_state": "standby", "new_state": "running",
            }),
        );
    }

    // Emit playhead-moved for each sequential-group completion advance.
    for new_ph in &all_seq_group_playheads {
        emit("playhead-moved", serde_json::json!({ "cue_id": new_ph }));
    }

    for (cue_id, elapsed_ms, action_elapsed_ms, remaining_ms) in &time_snapshots {
        emit(
            "cue-time-update",
            serde_json::json!({
                "cue_id": cue_id,
                "elapsed_ms": elapsed_ms,
                "action_elapsed_ms": action_elapsed_ms,
                "remaining_ms": remaining_ms,
            }),
        );
    }

    // Emit cue-list-refresh when a sequential group's active child changed.
    if group_child_changed {
        emit("cue-list-refresh", serde_json::json!({}));
    }

    for stopped_id in &go_stopped {
        emit(
            "cue-state-changed",
            serde_json::json!({
                "cue_id": stopped_id,
                "old_state": "running",
                "new_state": "standby",
            }),
        );
    }

    if !go_triggered.is_empty() {
        if let Some(phid) = go_final_playhead {
            emit(
                "playhead-moved",
                serde_json::json!({ "cue_id": phid.map(|u| u.to_string()) }),
            );
        }
        for (triggered_id, new_state) in &go_triggered {
            // A cue that finished at once (Memo, Network…) never shows as
            // running, so the show log hears of it here.
            if *new_state != "running" {
                crate::state::workspaces::log_cue_started(handle, slot, *triggered_id);
            }
            emit(
                "cue-state-changed",
                serde_json::json!({
                    "cue_id": triggered_id,
                    "old_state": "standby",
                    "new_state": new_state,
                }),
            );
        }
    }

    if emit_workspace_modified {
        emit("workspace-modified", serde_json::json!({}));
    }
}

// ---------------------------------------------------------------------------
// Fast timer refresh (runs on its own thread at ~60 fps)
// ---------------------------------------------------------------------------

/// Runs on a dedicated thread.  Reads the current running-cue position at
/// `TIMER_TICK_MS` intervals and updates the mpv OSD timer overlay.
///
/// Using a separate thread (rather than doing it inside the 30 fps main tick)
/// lets the millisecond display update smoothly without coupling the refresh
/// rate to all the other, heavier work the main tick performs.
fn timer_refresh_loop(workspaces: Arc<Workspaces>, output_engine: Arc<OutputEngine>) {
    loop {
        std::thread::sleep(Duration::from_millis(TIMER_TICK_MS));

        // The output timer shows the front workspace's running cue.
        let slot = workspaces.front();
        // Non-blocking lock — skip this frame if a command handler holds the lock.
        let Ok(ws) = slot.workspace.try_lock() else {
            continue;
        };

        let show = ws.preferences.display.show_output_timer;
        let floating = ws.preferences.display.timer_floating;
        let countdn = ws.preferences.display.timer_count_down;
        let show_ms = ws.preferences.display.timer_show_ms;

        // Preview mode overrides live cue time — show placeholder regardless of
        // whether a cue is playing or the show_output_timer setting.
        let preview = output_engine.get_timer_preview();
        let live_text = ws
            .active_cue_list()
            .and_then(|cl| first_running_timer_text(&cl.cues, countdn, show_ms));
        let text = if preview.is_some() {
            preview
        } else if show {
            live_text.clone()
        } else {
            None
        };
        drop(ws); // release workspace lock before calling into mpv

        if show && floating {
            // Floating mode: drive the Win32 window, silence the OSD.
            output_engine.set_output_timer(None);
            output_engine.update_floating_timer(text.as_deref());
        } else {
            // Normal mode: drive the OSD, clear the floating window.
            output_engine.set_output_timer(text.as_deref());
            output_engine.update_floating_timer(None);
        }
    }
}

/// Find the first running cue with time data (recursive — checks group children)
/// and format its position as a timer string.
fn first_running_timer_text(
    cues: &[Box<dyn crate::cue::traits::Cue>],
    count_down: bool,
    show_ms: bool,
) -> Option<String> {
    for cue in cues {
        if cue.state() == CueState::Running {
            let ms = if count_down {
                let remaining = cue
                    .duration()?
                    .as_millis()
                    .saturating_sub(cue.action_elapsed().as_millis());
                remaining as u64
            } else {
                cue.action_elapsed().as_millis() as u64
            };
            return Some(format_timer(ms, show_ms));
        }
        if let Some(children) = cue.child_cues() {
            if let Some(text) = first_running_timer_text(children, count_down, show_ms) {
                return Some(text);
            }
        }
    }
    None
}

/// Return `(id, number, name)` for the cue with the given ID (recursive lookup).
fn find_cue_info(
    cues: &[Box<dyn crate::cue::traits::Cue>],
    target: CueId,
) -> Option<(CueId, String, String)> {
    for cue in cues {
        if cue.id() == target {
            return Some((
                cue.id(),
                cue.number().unwrap_or("").to_owned(),
                cue.name().to_owned(),
            ));
        }
        if let Some(children) = cue.child_cues() {
            if let Some(found) = find_cue_info(children, target) {
                return Some(found);
            }
        }
    }
    None
}

/// Collect `(id, number, name)` for every running cue (recursive, ordered).
fn all_running_cues_info(
    cues: &[Box<dyn crate::cue::traits::Cue>],
    audio_engine: &Arc<AudioEngine>,
    output_engine: &Arc<OutputEngine>,
) -> Vec<(
    CueId,
    String,
    String,
    crate::engine::osc_feedback::ProgressSlot,
)> {
    let mut out = Vec::new();
    collect_running(cues, audio_engine, output_engine, &mut out);
    out
}

fn collect_running(
    cues: &[Box<dyn crate::cue::traits::Cue>],
    audio_engine: &Arc<AudioEngine>,
    output_engine: &Arc<OutputEngine>,
    out: &mut Vec<(
        CueId,
        String,
        String,
        crate::engine::osc_feedback::ProgressSlot,
    )>,
) {
    for cue in cues {
        if cue.state() == CueState::Running {
            let elapsed = media_elapsed_ms(cue.as_ref(), audio_engine, output_engine);
            let progress = progress_values(
                elapsed,
                cue.duration().map(|d| d.as_millis() as u64),
                cue.file_duration().map(|d| d.as_millis() as u64),
            );
            out.push((
                cue.id(),
                cue.number().unwrap_or("").to_owned(),
                cue.name().to_owned(),
                progress,
            ));
        }
        if let Some(children) = cue.child_cues() {
            collect_running(children, audio_engine, output_engine, out);
        }
    }
}

/// Collect `(number, name)` for every cue in display order (recursive).
fn all_cues_flat(cues: &[Box<dyn crate::cue::traits::Cue>]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    collect_all_flat(cues, &mut out);
    out
}

fn collect_all_flat(cues: &[Box<dyn crate::cue::traits::Cue>], out: &mut Vec<(String, String)>) {
    for cue in cues {
        out.push((cue.number().unwrap_or("").to_owned(), cue.name().to_owned()));
        if let Some(children) = cue.child_cues() {
            collect_all_flat(children, out);
        }
    }
}

/// Cheap fingerprint of the full cue list (number + name pairs).
fn fingerprint_cue_list(cues: &[(String, String)]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    cues.hash(&mut h);
    h.finish()
}

fn format_timer(ms: u64, show_ms: bool) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    if show_ms {
        let millis = ms % 1000;
        format!("{mins:02}:{secs:02}.{millis:03}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::progress_values;

    #[test]
    fn progress_with_known_duration() {
        let (progress, elapsed, remaining, duration) =
            progress_values(12_600, Some(30_000), Some(30_000));
        assert!((progress - 0.42).abs() < 1e-3);
        assert!((elapsed - 12.6).abs() < 1e-3);
        assert!((remaining - 17.4).abs() < 1e-3);
        assert!((duration - 30.0).abs() < 1e-3);
    }

    #[test]
    fn progress_clamps_past_the_end() {
        let (progress, _, remaining, _) = progress_values(31_000, Some(30_000), None);
        assert_eq!(progress, 1.0);
        assert_eq!(remaining, 0.0);
    }

    #[test]
    fn unknown_duration_falls_back_to_file_position() {
        // Vamp / infinite loop: no total duration — the gauge follows the
        // position within one file pass; remaining/duration report -1.
        let (progress, elapsed, remaining, duration) = progress_values(75_000, None, Some(60_000));
        assert!((progress - 0.25).abs() < 1e-3, "75s % 60s = 15s / 60s");
        assert!((elapsed - 75.0).abs() < 1e-3);
        assert_eq!(remaining, -1.0);
        assert_eq!(duration, -1.0);
    }

    #[test]
    fn nothing_known_reports_zero_progress() {
        // Live feed: no duration at all.
        let (progress, elapsed, remaining, duration) = progress_values(5_000, None, None);
        assert_eq!(progress, 0.0);
        assert!((elapsed - 5.0).abs() < 1e-3);
        assert_eq!(remaining, -1.0);
        assert_eq!(duration, -1.0);
    }
}

#[cfg(test)]
mod feedback_tests {
    use super::feedback_target;
    use crate::show::workspace::Workspace;
    use crate::state::Workspaces;

    #[test]
    fn feedback_follows_the_chosen_workspace_when_open() {
        let w = Workspaces::new(Workspace::new("Main Show"));
        let b = w.open(Workspace::new("Preshow"));
        let front = w.front();
        crate::engine::osc_feedback::set_workspace("preshow");
        assert_eq!(feedback_target(&w, &front), b.label);
        crate::engine::osc_feedback::set_workspace("Not open");
        assert_eq!(
            feedback_target(&w, &front),
            front.label,
            "else the front one"
        );
        crate::engine::osc_feedback::set_workspace("");
        assert_eq!(feedback_target(&w, &front), front.label);
    }
}
