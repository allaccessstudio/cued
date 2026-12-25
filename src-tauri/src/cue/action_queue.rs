//! Cues that act on other cues — Fade, Stop, Devamp and the Command cues
//! (Start, Pause, Goto…) — need the cue list to do their job, which only the
//! show layer holds. When one of them goes, it queues itself here; the
//! transport carries out the action straight away for the cue a GO landed
//! on, and the event loop drains the rest — the ones a Group started (at
//! once or after a Pre-Wait) — on its next tick.

use std::sync::Mutex;

use super::types::CueId;

static QUEUE: Mutex<Vec<CueId>> = Mutex::new(Vec::new());

fn queue() -> std::sync::MutexGuard<'static, Vec<CueId>> {
    // Only ids are held; a poisoned lock still holds valid data.
    QUEUE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Called from an acting cue's `go()`.
pub fn push(id: CueId) {
    queue().push(id);
}

/// The transport handled `id` itself: drop it so it isn't acted on twice.
pub fn forget(id: CueId) {
    queue().retain(|&q| q != id);
}

/// Everything queued, oldest first, emptying the queue.
pub fn take_all() -> Vec<CueId> {
    std::mem::take(&mut *queue())
}
