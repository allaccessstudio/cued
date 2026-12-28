//! Show transport — GO, STOP, PAUSE, and continue mode chaining.
//!
//! The [`Transport`] struct is the primary interface between the UI commands
//! and the cue execution system.  It holds a reference to the active
//! [`CueList`] and a [`CueContext`] so it can drive cue lifecycle methods.

use anyhow::{anyhow, Result};

use crate::cue::{
    context::CueContext,
    control_cue::ControlAction,
    types::{ContinueMode, CueId, CueState},
};

use super::cue_list::CueList;

/// Hard cap on how many cues a single GO call will chain through via
/// Auto-Continue / Auto-Follow. A cycle (a Goto routing a chain back into
/// itself) is caught when the chain comes back to a cue it already fired;
/// this only bounds a chain through a list far longer than any show.
const MAX_CHAIN_STEPS: u32 = 100_000;

/// What `Transport::run_actions` did, for the UI to refresh.
#[derive(Debug, Default)]
pub struct ActionOutcome {
    /// Cues a Stop Cue stopped.
    pub stopped: Vec<CueId>,
    /// Cues a Command cue acted on.
    pub commanded: Vec<CueId>,
    /// Cues a crossfading Fade Cue started.
    pub crossfade_started: Vec<CueId>,
}

/// Result returned by [`Transport::go`].
pub struct GoResult {
    /// IDs of all cues triggered by this GO (including chained Auto-Continue /
    /// Auto-Follow cues).  The first element is always the primary cue.
    pub triggered: Vec<CueId>,
    /// IDs of cues stopped by a Stop Cue's action during this GO.
    pub stopped: Vec<CueId>,
}

/// Manages playback state for a single [`CueList`].
pub struct Transport {
    pub context: CueContext,
}

impl Transport {
    /// Create a new transport bound to the given context.
    pub fn new(context: CueContext) -> Self {
        Self { context }
    }

    // -----------------------------------------------------------------------
    // GO
    // -----------------------------------------------------------------------

    /// Carry out what an acting cue does to other cues — a Fade Cue taking
    /// its targets' voices (or starting a crossfade), Devamp, Stop and the
    /// Command cues (Start, Pause, Resume, Load, Reset, Goto, Arm, Disarm,
    /// Target). `cue_id` may be anywhere in the list, inside a Group too.
    /// Called by GO for the cue it fires, and by the event loop for acting
    /// cues a Group started (see `cue::action_queue`).
    pub fn run_actions(&mut self, cue_list: &mut CueList, cue_id: CueId) -> ActionOutcome {
        let mut stopped: Vec<CueId> = Vec::new();
        // Fade Cues: hand them their targets' voices — and start the cue a
        // crossfade dissolves into, which the UI must see as triggered.
        let crossfade_started = if cue_list
            .get_recursive(&cue_id)
            .is_some_and(|c| c.fade_specification().is_some())
        {
            super::crossfade::on_fade_go(cue_list, &self.context, cue_id)
        } else {
            Vec::new()
        };

        // Devamp Cues: release the current slice loop on every target voice.
        // The engines act at the next slice boundary, so ordering with
        // Auto-Follow below is not timing-sensitive.
        let devamp_spec = cue_list
            .get_recursive(&cue_id)
            .and_then(|c| c.devamp_specification());
        if let Some((stop_at_end, target_ids)) = devamp_spec {
            for target_id in &target_ids {
                let Some(target) = cue_list.get_recursive(target_id) else {
                    continue;
                };
                if target.is_visual() {
                    // Video: devamp the mpv slice plan and the paired audio
                    // voice together so picture and sound release in step.
                    let Some(voice) = target.playing_voice_id() else {
                        continue;
                    };
                    self.context.output_engine.devamp_voice(voice, stop_at_end);
                    if let Some(aid) = self.context.output_engine.video_audio_voice(voice) {
                        let _ = self.context.audio_engine.devamp_voice(aid, stop_at_end);
                    }
                } else {
                    // Audio / Group — devamp every audio voice the target owns.
                    for vid in target.all_voice_ids() {
                        let _ = self.context.audio_engine.devamp_voice(vid, stop_at_end);
                    }
                }
            }
        }

        // Execute the stop action declared by Stop Cues **before** evaluating
        // Auto-Follow, so the chained cue is not immediately killed.
        let stop_spec = cue_list
            .get_recursive(&cue_id)
            .and_then(|c| c.stop_specification());
        if let Some((hard, target_ids)) = stop_spec {
            let ids_to_stop: Vec<CueId> = if target_ids.is_empty() {
                // Empty = stop all running/paused cues (except the Stop Cue itself).
                cue_list
                    .cues
                    .iter()
                    .filter(|c| (c.is_running() || c.is_paused()) && c.id() != cue_id)
                    .map(|c| c.id())
                    .collect()
            } else {
                target_ids
                    .iter()
                    .copied()
                    .filter(|&tid| tid != cue_id)
                    .collect()
            };
            for id in &ids_to_stop {
                if let Some(c) = cue_list.get_mut_recursive(id) {
                    if hard {
                        let _ = c.hard_stop(&self.context);
                    } else {
                        let _ = c.stop(&self.context);
                    }
                }
            }
            stopped.extend(ids_to_stop);
        }

        // Command cues (Start, Pause, Resume, Load, Reset, Goto, Arm, Disarm)
        // act on other cues, so the transport — which owns the cue list and the
        // playhead — carries them out. Like the stop action above, this runs
        // before Auto-Follow is evaluated.
        let control_spec = cue_list
            .get_recursive(&cue_id)
            .and_then(|c| c.control_specification());
        let mut commanded: Vec<CueId> = Vec::new();
        // A Target cue's new target is read up front: the loop below holds
        // the target cue mutably, so the commanding cue can't be read there.
        let retarget = cue_list
            .get_recursive(&cue_id)
            .and_then(|c| c.retarget_specification());
        if let Some((action, target_ids)) = control_spec {
            // Never let a Command cue address itself: a Start targeting itself
            // would recurse, and the rest are meaningless on an instant cue.
            for target_id in target_ids.iter().copied().filter(|&t| t != cue_id) {
                if action == ControlAction::Goto {
                    // The Playhead is a position in *this* list, so a nested
                    // cue cannot hold it.
                    if cue_list.index_of(&target_id).is_some() {
                        cue_list.playhead_cue_id = Some(target_id);
                    }
                    continue;
                }
                let Some(target) = cue_list.get_mut_recursive(&target_id) else {
                    continue;
                };
                match action {
                    ControlAction::Start => {
                        let _ = target.go(&self.context);
                    }
                    ControlAction::Pause => {
                        let _ = target.pause(&self.context);
                    }
                    ControlAction::Resume => {
                        let _ = target.resume(&self.context);
                    }
                    ControlAction::Load => {
                        // `preload` is the cue's own business: audio brings up
                        // a paused voice, visual cues decode without putting
                        // anything on the output.
                        let _ = target.preload(&self.context);
                    }
                    ControlAction::Reset => {
                        let _ = target.hard_stop(&self.context);
                        let _ = target.reset();
                    }
                    ControlAction::Arm => target.set_disabled(false),
                    ControlAction::Disarm => target.set_disabled(true),
                    ControlAction::Target => {
                        let (ids, numbers) = retarget.clone().unwrap_or_default();
                        // A cue with no cue target (Audio, Video, …) cannot
                        // be retargeted; leave it untouched.
                        if !target.set_cue_targets(ids, numbers) {
                            log::warn!("Target cue: {target_id} has no cue target to change");
                            continue;
                        }
                    }
                    ControlAction::Goto => unreachable!("handled above"),
                }
                commanded.push(target_id);
            }
        }
        ActionOutcome {
            stopped,
            commanded,
            crossfade_started,
        }
    }

    /// Trigger the cue at the Playhead.
    ///
    /// Returns a [`GoResult`] containing:
    /// - `triggered`: IDs of **all** cues fired in this call (primary + chains).
    /// - `stopped`: IDs of cues stopped by a Stop Cue action.
    ///
    /// Sequence:
    /// 1. Read the cue at the Playhead.
    /// 2. Advance the Playhead to the next cue.
    /// 3. Stop any running cues with `stop_on_next_go()` (visual-only logic).
    /// 4. Call `cue.go()`.
    /// 5. Execute any stop action declared by `cue.stop_specification()` — this
    ///    runs **before** chain evaluation so Auto-Follow cannot start a cue that
    ///    the Stop Cue would immediately kill.
    /// 6. Chain via Auto-Continue (post_wait = 0) or instant Auto-Follow.
    pub fn go(&mut self, cue_list: &mut CueList) -> Result<GoResult> {
        let mut triggered: Vec<CueId> = Vec::new();
        let mut stopped: Vec<CueId> = Vec::new();

        // Each loop iteration processes one cue. Auto-Continue (post_wait = 0)
        // and Auto-Follow-on-an-instant-cue chain straight into the next
        // iteration instead of returning, so a cycle — e.g. a Goto cue that
        // routes an Auto-Continue chain back into itself — no longer recurses
        // the call stack without limit. MAX_CHAIN_STEPS bounds it outright:
        // and a chain that comes back to a cue it already fired is a cycle.
        // A long list of Auto-Continue cues (thousands) is fine.
        let mut fired: std::collections::HashSet<CueId> = std::collections::HashSet::new();
        for _ in 0..MAX_CHAIN_STEPS {
            let cue_id = match cue_list.playhead_cue_id {
                Some(id) => id,
                None => return Ok(GoResult { triggered, stopped }),
            };
            if !fired.insert(cue_id) {
                log::error!(
                    "GO chain came back to cue {cue_id} — an Auto-Continue/Goto cycle in \
                     the show; stopping the chain there instead of looping forever."
                );
                return Ok(GoResult { triggered, stopped });
            }

            // If the cue at the playhead is disabled (e.g., toggled while the
            // playhead was parked on it), advance past it and retry.
            if cue_list.get(&cue_id).is_some_and(|c| c.is_disabled()) {
                cue_list.advance_playhead();
                continue;
            }

            // If the cue wants to absorb this GO (e.g., a Sequential Group paused
            // mid-sequence), delegate to the cue and skip outer Playhead advancement.
            if cue_list.get(&cue_id).is_some_and(|c| c.absorbs_go()) {
                if let Some(cue) = cue_list.get_mut(&cue_id) {
                    cue.go(&self.context)?;
                }
                // If that GO fired the group's last child, release the outer Playhead
                // to the cue after the group so the next GO continues the outer list.
                if cue_list.get(&cue_id).is_some_and(|c| c.released_playhead()) {
                    cue_list.advance_playhead();
                }
                triggered.push(cue_id);
                return Ok(GoResult { triggered, stopped });
            }

            // Advance playhead before triggering (matches QLab behaviour).
            cue_list.advance_playhead();

            // Stop any running cues that should automatically stop on the next GO
            // (only the Text Cue opts in — visual cues are layers and never
            // auto-stop each other).  If a visual type ever opts back in, it only
            // stops when the incoming cue is also visual.
            let incoming_is_visual = cue_list
                .get(&cue_id)
                .map(|c| c.is_visual())
                .unwrap_or(false);

            let stop_ids: Vec<CueId> = cue_list
                .cues
                .iter()
                .filter(|c| {
                    if !c.is_running() || c.id() == cue_id || !c.stop_on_next_go() {
                        return false;
                    }
                    !c.is_visual() || incoming_is_visual
                })
                .map(|c| c.id())
                .collect();
            for id in stop_ids {
                if let Some(cue) = cue_list.get_mut(&id) {
                    let _ = cue.stop(&self.context);
                }
            }

            // Trigger the cue.
            {
                let cue = cue_list
                    .get_mut(&cue_id)
                    .ok_or_else(|| anyhow!("Cue not found: {:?}", cue_id))?;
                cue.go(&self.context)?;
            }

            // Fade / Devamp / Stop / Command cues act on other cues: carry
            // that out now (before Auto-Follow is evaluated).
            let acts_later = cue_list
                .get_recursive(&cue_id)
                .is_some_and(|c| c.acts_later());
            let outcome = if acts_later {
                ActionOutcome::default() // its Pre-Wait first; the event loop acts
            } else {
                let o = self.run_actions(cue_list, cue_id);
                crate::cue::action_queue::forget(cue_id);
                o
            };
            let crossfade_started = outcome.crossfade_started;
            let commanded = outcome.commanded;
            stopped.extend(outcome.stopped);

            // Read continue-mode metadata after go() (state may have changed for
            // instant cues that complete synchronously).
            let (continue_mode, post_wait, is_still_running, holds_playhead) = cue_list
                .cues
                .iter()
                .find(|c| c.id() == cue_id)
                .map(|c| {
                    (
                        c.continue_mode(),
                        c.post_wait(),
                        c.state() == CueState::Running,
                        c.holds_playhead(),
                    )
                })
                .ok_or_else(|| anyhow!("Cue not found after go: {:?}", cue_id))?;

            // Sequential groups retain the outer Playhead while running so that
            // subsequent GOs are routed into the group's internal sequence via
            // absorbs_go().  The advance_playhead() already moved the Playhead
            // forward; we move it back here.  The event loop will advance it again
            // once the group completes.
            if is_still_running && holds_playhead {
                cue_list.playhead_cue_id = Some(cue_id);
            }

            // Determine whether to chain immediately:
            //
            // • AutoContinue + post_wait = 0 → always chain now (audio or instant).
            //   Mark the flag so the event loop skips this cue.
            // • AutoFollow on an instant cue  → chain now (cue already completed).
            //   Audio AutoFollow is handled by the event loop on voice completion.
            let chain_now = (continue_mode == ContinueMode::AutoContinue && post_wait.is_zero())
                || (!is_still_running && continue_mode == ContinueMode::AutoFollow);

            if continue_mode == ContinueMode::AutoContinue && post_wait.is_zero() {
                if let Some(cue) = cue_list.get_mut(&cue_id) {
                    cue.mark_auto_continue_fired();
                }
            }
            // An instant cue (Memo, OSC, Stop…) has already finished, so the
            // event loop never sees it running to count its post-wait down.
            // Hand the countdown to the list instead — QLab counts post-wait
            // from the GO, whether or not the cue is still playing.
            if !is_still_running
                && !post_wait.is_zero()
                && continue_mode == ContinueMode::AutoContinue
            {
                cue_list.schedule_continue(cue_id, std::time::Instant::now() + post_wait);
            }

            // Cues a Command cue acted on are reported as triggered so the UI
            // refreshes their row — their state changed without them being GO'd.
            triggered.push(cue_id);
            triggered.extend(commanded);
            triggered.extend(crossfade_started);

            if !chain_now {
                return Ok(GoResult { triggered, stopped });
            }
            // else: loop around and process the next cue in this same GO call.
        }

        log::error!(
            "GO chain exceeded {MAX_CHAIN_STEPS} steps without stopping — likely an \
             Auto-Continue/Goto cycle in the show; breaking the chain here instead of \
             hanging or overflowing the stack."
        );
        Ok(GoResult { triggered, stopped })
    }

    // -----------------------------------------------------------------------
    // CART MODE — trigger by ID
    // -----------------------------------------------------------------------

    /// Trigger a specific cue by ID (Cart Mode).
    ///
    /// Parks the Playhead on `cue_id` then fires it via the normal GO path so
    /// Auto-Continue / Auto-Follow chains still work.
    pub fn go_by_id(&mut self, cue_list: &mut CueList, cue_id: &CueId) -> Result<GoResult> {
        // A disabled cue does nothing when fired directly (cart tile, trigger).
        // Without this, `go` would skip past it and fire its neighbour.
        if cue_list
            .get_recursive(cue_id)
            .is_some_and(|c| c.is_disabled())
        {
            return Ok(GoResult {
                triggered: Vec::new(),
                stopped: Vec::new(),
            });
        }
        cue_list.set_playhead(Some(*cue_id))?;
        self.go(cue_list)
    }

    // -----------------------------------------------------------------------
    // STOP / PAUSE / RESUME
    // -----------------------------------------------------------------------

    /// Stop a specific cue (with soft fade-out).
    pub fn stop_cue(&mut self, cue_list: &mut CueList, cue_id: &CueId) -> Result<()> {
        // Stopping a cue also cancels its post-wait chain.
        cue_list.pending_continues.remove(cue_id);
        let cue = cue_list
            .get_mut_recursive(cue_id)
            .ok_or_else(|| anyhow!("Cue not found: {:?}", cue_id))?;
        cue.stop(&self.context)
    }

    /// Hard-stop a specific cue (immediate cut, no fade).
    pub fn hard_stop_cue(&mut self, cue_list: &mut CueList, cue_id: &CueId) -> Result<()> {
        // Stopping a cue also cancels its post-wait chain.
        cue_list.pending_continues.remove(cue_id);
        let cue = cue_list
            .get_mut_recursive(cue_id)
            .ok_or_else(|| anyhow!("Cue not found: {:?}", cue_id))?;
        cue.hard_stop(&self.context)
    }

    /// Stop all running cues with a soft fade-out.
    pub fn stop_all(&mut self, cue_list: &mut CueList) -> Result<()> {
        // Stop All also cancels chains still counting down a post-wait.
        cue_list.pending_continues.clear();
        cue_list.pending_quantized.clear();
        let running_ids: Vec<CueId> = cue_list
            .cues
            .iter()
            .filter(|c| c.is_running() || c.is_paused())
            .map(|c| c.id())
            .collect();

        for id in running_ids {
            if let Some(cue) = cue_list.get_mut(&id) {
                let _ = cue.stop(&self.context);
            }
        }
        Ok(())
    }

    /// Panic stop (double-Escape): hard-stop all running cues, then cut
    /// everything the engines are outputting regardless of cue bookkeeping.
    ///
    /// The per-cue pass alone is not enough: a cue whose state desynced from
    /// its engine voice (state says Standby/Completed but the voice still
    /// plays) is invisible to the `is_running()` filter and unstoppable
    /// through its own `hard_stop()`.  The engine-level backstop silences
    /// those too, and the final reset pass clears their stale bookkeeping.
    pub fn hard_stop_all(&mut self, cue_list: &mut CueList) -> Result<()> {
        cue_list.pending_continues.clear();
        cue_list.pending_quantized.clear();
        let running_ids: Vec<CueId> = cue_list
            .cues
            .iter()
            .filter(|c| c.is_running() || c.is_paused())
            .map(|c| c.id())
            .collect();

        for id in running_ids {
            if let Some(cue) = cue_list.get_mut(&id) {
                let _ = cue.hard_stop(&self.context);
            }
        }

        let _ = self.context.audio_engine.panic_stop_all();
        self.context.output_engine.panic_stop();

        for cue in cue_list.cues.iter_mut() {
            let _ = cue.reset();
        }
        Ok(())
    }

    /// Pause a specific cue.
    pub fn pause_cue(&mut self, cue_list: &mut CueList, cue_id: &CueId) -> Result<()> {
        let cue = cue_list
            .get_mut_recursive(cue_id)
            .ok_or_else(|| anyhow!("Cue not found: {:?}", cue_id))?;
        cue.pause(&self.context)
    }

    /// Resume a paused cue.
    pub fn resume_cue(&mut self, cue_list: &mut CueList, cue_id: &CueId) -> Result<()> {
        let cue = cue_list
            .get_mut_recursive(cue_id)
            .ok_or_else(|| anyhow!("Cue not found: {:?}", cue_id))?;
        cue.resume(&self.context)
    }
}
