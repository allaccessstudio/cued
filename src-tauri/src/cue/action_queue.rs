//! Cues that act on other cues — Fade, Stop, Devamp and the Command cues
//! (Start, Pause, Goto…) — need the cue list to do their job, which only the
//! show layer holds. When one of them goes, it queues itself here; the
//! transport carries out the action straight away for the cue a GO landed
//! on, and the event loop drains the rest — the ones a Group started (at
//! once or after a Pre-Wait) — on its next tick.

use std::collections::HashMap;
use std::sync::Mutex;

use super::types::CueId;

/// One queued action: the cue, and which of its GOs queued it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Queued {
    /// The acting cue.
    pub id: CueId,
    seq: u64,
}

#[derive(Default)]
struct State {
    queue: Vec<Queued>,
    next_seq: u64,
    /// Per cue, the newest GO the transport already acted on. The event loop
    /// takes the queue without the workspace lock, so it can take an entry
    /// before the transport's `forget` runs; this tells it the entry is done.
    handled: HashMap<CueId, u64>,
    last_pushed: HashMap<CueId, u64>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    // Only ids are held; a poisoned lock still holds valid data.
    let mut g = STATE.lock().unwrap_or_else(|p| p.into_inner());
    f(g.get_or_insert_with(State::default))
}

/// Called from an acting cue's `go()`.
pub fn push(id: CueId) {
    with(|s| {
        s.next_seq += 1;
        let seq = s.next_seq;
        s.last_pushed.insert(id, seq);
        s.queue.push(Queued { id, seq });
    });
}

/// The transport handled `id` itself: drop it so it isn't acted on twice —
/// also when the event loop has already taken it from the queue.
pub fn forget(id: CueId) {
    with(|s| {
        s.queue.retain(|q| q.id != id);
        if let Some(&seq) = s.last_pushed.get(&id) {
            s.handled.insert(id, seq);
        }
        // Keep the maps small: a cue's entry only matters until its next GO.
        if s.handled.len() > 4096 {
            s.handled.clear();
            s.last_pushed.clear();
        }
    });
}

/// Everything queued, oldest first, emptying the queue.
pub fn take_all() -> Vec<Queued> {
    with(|s| std::mem::take(&mut s.queue))
}

/// `true` when the transport already acted on this entry (see [`forget`]).
/// Ask with the workspace lock held, just before acting.
pub fn was_handled(q: &Queued) -> bool {
    with(|s| s.handled.get(&q.id).is_some_and(|&h| h >= q.seq))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_taken_before_the_transport_forgot_it_is_not_acted_on_twice() {
        let id = uuid::Uuid::new_v4();
        push(id);
        // The event loop takes the queue while the transport still works…
        let taken: Vec<_> = take_all().into_iter().filter(|q| q.id == id).collect();
        assert_eq!(taken.len(), 1);
        // …and the transport then acts and forgets.
        forget(id);
        assert!(was_handled(&taken[0]));
        // A later GO of the same cue, from a Group, is acted on.
        push(id);
        let later: Vec<_> = take_all().into_iter().filter(|q| q.id == id).collect();
        assert_eq!(later.len(), 1);
        assert!(!was_handled(&later[0]));
    }
}
