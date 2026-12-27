//! Bars and beats: GO on the beat (QLab cookbook "Bars and Beats").
//!
//! A Cue List can have a tempo grid — beats per minute and beats per bar —
//! whose beat 1 is the moment a chosen cue starts (the backing track, the
//! click). A cue set to start on the next beat or the next bar then waits,
//! when GO lands on it, for that boundary of the grid, so a sting or a
//! lighting hit falls on the music however early the operator presses GO.
//!
//! While the anchor cue isn't playing there is no grid, and GO starts the
//! cue at once.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::cue_list::CueList;
use crate::cue::types::CueId;

/// A Cue List's tempo.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TempoGrid {
    /// Beats per minute (20–400).
    pub bpm: f64,
    /// Beats in a bar (1–16).
    pub beats_per_bar: u32,
    /// Beat 1 of bar 1 is the moment this cue's action starts.
    pub anchor_cue: Option<CueId>,
}

impl TempoGrid {
    /// The grid with nonsense values made safe.
    pub fn sanitized(mut self) -> Self {
        self.bpm = if self.bpm.is_finite() {
            self.bpm.clamp(20.0, 400.0)
        } else {
            120.0
        };
        self.beats_per_bar = self.beats_per_bar.clamp(1, 16);
        self
    }

    /// Length of one beat.
    pub fn beat(&self) -> Duration {
        Duration::from_secs_f64(60.0 / self.sanitized().bpm)
    }
}

/// Where in the grid a cue starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quantize {
    /// On the next beat.
    Beat,
    /// On the next downbeat (beat 1 of a bar).
    Bar,
}

/// GO pressed this close before a boundary still counts as on it: the
/// event loop's tick and the GO command's own work take a few ms.
const ON_TIME: Duration = Duration::from_millis(15);

/// The first boundary of `q` on the grid that started at `anchor`, at or
/// after `now` (within [`ON_TIME`]).
pub fn next_boundary(grid: &TempoGrid, anchor: Instant, now: Instant, q: Quantize) -> Instant {
    let g = grid.sanitized();
    let beats = match q {
        Quantize::Beat => 1.0,
        Quantize::Bar => g.beats_per_bar as f64,
    };
    // Rounded once from the tempo, so a bar is exact, not 3 rounded beats.
    let step = Duration::from_nanos((60e9 * beats / g.bpm).round() as u64);
    if now <= anchor {
        return anchor;
    }
    // Whole nanoseconds, so boundaries land exactly on the grid.
    let step_ns = step.as_nanos().max(1);
    let since_ns = now.duration_since(anchor).as_nanos();
    let n = since_ns / step_ns;
    let nanos = |k: u128| Duration::from_nanos(u64::try_from(k * step_ns).unwrap_or(u64::MAX));
    let at = anchor + nanos(n);
    if now.duration_since(at) <= ON_TIME {
        at
    } else {
        anchor + nanos(n + 1)
    }
}

/// When the GO landing on `cue` should take effect: `None` = now (no grid,
/// the anchor cue isn't playing, or the cue isn't quantized).
pub fn quantized_go(list: &CueList, cue: CueId, now: Instant) -> Option<Instant> {
    let q = *list.quantize.get(&cue)?;
    let grid = list.tempo?;
    let anchor = list.tempo_anchor?;
    let due = next_boundary(&grid, anchor, now, q);
    (due > now + Duration::from_millis(2)).then_some(due)
}

/// Keep the list's beat 1 in step with its anchor cue: the moment that
/// cue's action started, or none while it isn't playing.
pub fn track_anchor(list: &mut CueList, now: Instant) {
    let anchor = list
        .tempo
        .and_then(|g| g.anchor_cue)
        .and_then(|id| list.get_recursive(&id))
        .filter(|c| c.is_running() || c.is_paused())
        .filter(|c| c.is_action_started())
        .map(|c| now.checked_sub(c.action_elapsed()).unwrap_or(now));
    match (anchor, list.tempo_anchor) {
        // Keep the first reading: re-deriving it each tick would jitter.
        (Some(_), Some(_)) => {}
        (a, _) => list.tempo_anchor = a,
    }
}

/// Quantized GOs whose moment has come, removed from the list.
pub fn take_due(list: &mut CueList, now: Instant) -> Vec<CueId> {
    let mut due = Vec::new();
    list.pending_quantized.retain(|&(id, at)| {
        if at <= now {
            due.push(id);
            false
        } else {
            true
        }
    });
    due
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> TempoGrid {
        TempoGrid {
            bpm: 120.0,
            beats_per_bar: 4,
            anchor_cue: None,
        }
    }

    #[test]
    fn boundaries_fall_on_the_grid() {
        let g = grid(); // a beat every 0.5 s, a bar every 2 s
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        assert_eq!(next_boundary(&g, t0, at(100), Quantize::Beat), at(500));
        assert_eq!(next_boundary(&g, t0, at(100), Quantize::Bar), at(2000));
        assert_eq!(next_boundary(&g, t0, at(2100), Quantize::Bar), at(4000));
        assert_eq!(next_boundary(&g, t0, at(1990), Quantize::Bar), at(2000));
        // Pressed a hair late: still on that beat, not the next one.
        assert_eq!(next_boundary(&g, t0, at(2010), Quantize::Bar), at(2000));
        assert_eq!(next_boundary(&g, t0, at(2020), Quantize::Bar), at(4000));
        // Before the anchor: beat 1 itself.
        assert_eq!(
            next_boundary(&g, at(1000), at(200), Quantize::Bar),
            at(1000)
        );
        // 3/4 at 90 bpm: a bar is 2 s.
        let waltz = TempoGrid {
            bpm: 90.0,
            beats_per_bar: 3,
            anchor_cue: None,
        };
        assert_eq!(next_boundary(&waltz, t0, at(1500), Quantize::Bar), at(2000));
    }

    #[test]
    fn sanitizing() {
        let g = TempoGrid {
            bpm: f64::NAN,
            beats_per_bar: 0,
            anchor_cue: None,
        }
        .sanitized();
        assert_eq!((g.bpm, g.beats_per_bar), (120.0, 1));
        assert_eq!(
            TempoGrid {
                bpm: 10_000.0,
                ..grid()
            }
            .beat(),
            Duration::from_millis(150)
        );
    }

    #[test]
    fn a_list_without_a_playing_anchor_goes_at_once() {
        let mut list = CueList::new("Main");
        let cue = uuid::Uuid::new_v4();
        list.quantize.insert(cue, Quantize::Bar);
        let now = Instant::now();
        assert_eq!(quantized_go(&list, cue, now), None, "no tempo");
        list.tempo = Some(grid());
        assert_eq!(quantized_go(&list, cue, now), None, "no anchor playing");
        list.tempo_anchor = Some(now - Duration::from_millis(500));
        let due = quantized_go(&list, cue, now).expect("waits for the bar");
        assert_eq!(due, now + Duration::from_millis(1500));
        // Not quantized: at once.
        assert_eq!(quantized_go(&list, uuid::Uuid::new_v4(), now), None);
        // Scheduled GOs come due in order.
        list.pending_quantized.push((cue, due));
        assert!(take_due(&mut list, now).is_empty());
        assert_eq!(take_due(&mut list, due), vec![cue]);
        assert!(list.pending_quantized.is_empty());
    }
}
