//! Sound-level triggers: start a cue when an input gets loud (QLab cookbook
//! "Audio Trigger") — a door slam, a clap, a drum hit, an actor's line.
//!
//! The trigger listens to an Input Patch (one of its channels, or any of
//! them) and fires when the level reaches the threshold. It then waits for
//! the sound to fall well below the threshold ([`REARM_BELOW_DB`]) and stay
//! there for the re-arm time before it can fire again, so one long or
//! ringing sound fires the cue once.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// How far under the threshold the level must fall to re-arm.
pub const REARM_BELOW_DB: f32 = 6.0;

fn default_rearm_ms() -> u32 {
    1000
}

/// When a cue fires by sound.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LevelTrigger {
    /// The Input Patch listened to.
    pub input_patch_id: Uuid,
    /// The patch's channel (0-based within the patch); `None` = any of them.
    #[serde(default)]
    pub channel: Option<u16>,
    /// Fires at or above this peak level (dBFS).
    pub threshold_db: f32,
    /// Quiet time (below threshold − 6 dB) needed before it fires again.
    #[serde(default = "default_rearm_ms")]
    pub rearm_ms: u32,
}

impl LevelTrigger {
    /// The trigger with nonsense values made safe.
    pub fn sanitized(mut self) -> Self {
        self.threshold_db = if self.threshold_db.is_finite() {
            self.threshold_db.clamp(-80.0, 0.0)
        } else {
            -20.0
        };
        self.rearm_ms = self.rearm_ms.min(60_000);
        self
    }
}

/// A trigger's runtime state (not saved).
#[derive(Debug, Clone, Copy, Default)]
pub struct LevelGate {
    /// Fired and waiting to re-arm.
    fired: bool,
    /// When the level last went quiet, while waiting to re-arm.
    quiet_since: Option<Instant>,
}

impl LevelGate {
    /// Feed the peak level (dBFS) since the last call. `true`: fire the cue.
    pub fn update(&mut self, trigger: &LevelTrigger, level_db: f32, now: Instant) -> bool {
        if !self.fired {
            if level_db >= trigger.threshold_db {
                self.fired = true;
                self.quiet_since = None;
                return true;
            }
            return false;
        }
        if level_db < trigger.threshold_db - REARM_BELOW_DB {
            let since = *self.quiet_since.get_or_insert(now);
            if now.duration_since(since) >= Duration::from_millis(trigger.rearm_ms as u64) {
                self.fired = false;
                self.quiet_since = None;
            }
        } else {
            self.quiet_since = None;
        }
        false
    }
}

/// The input devices `ws`'s sound-level triggers listen to ("" = default).
pub fn devices_wanted(ws: &crate::show::workspace::Workspace) -> Vec<String> {
    ws.cue_lists
        .iter()
        .flat_map(|cl| cl.level_triggers.values())
        .filter_map(|t| {
            ws.input_patches
                .iter()
                .find(|p| p.id == t.input_patch_id)
                .map(|p| p.device_id.clone())
        })
        .collect()
}

/// The level a trigger hears: the peak over its channel (or all of its
/// patch's channels), from `peaks` of the patch's device.
pub fn heard_level(
    trigger: &LevelTrigger,
    patch: &crate::engine::audio_input::InputPatch,
    peaks: &[f32],
) -> f32 {
    let device_channels: Vec<usize> = match trigger.channel {
        Some(c) => patch
            .channels
            .get(c as usize)
            .map(|&d| d as usize)
            .into_iter()
            .collect(),
        None if patch.channels.is_empty() => (0..peaks.len()).collect(),
        None => patch.channels.iter().map(|&d| d as usize).collect(),
    };
    let peak = device_channels
        .iter()
        .filter_map(|&c| peaks.get(c))
        .fold(0.0_f32, |a, &b| a.max(b));
    to_db(peak)
}

/// Cues of `list` whose sound-level trigger fires on `levels` (device →
/// per-channel peaks since the last check). Triggers of deleted cues, or on
/// patches that no longer exist, fire nothing.
pub fn due(
    list: &mut crate::show::cue_list::CueList,
    patches: &[crate::engine::audio_input::InputPatch],
    levels: &std::collections::HashMap<String, Vec<f32>>,
    now: Instant,
) -> Vec<Uuid> {
    let mut fire = Vec::new();
    let triggers: Vec<(Uuid, LevelTrigger)> = list
        .level_triggers
        .iter()
        .map(|(&id, &t)| (id, t))
        .collect();
    list.level_gates
        .retain(|id, _| list.level_triggers.contains_key(id));
    for (id, t) in triggers {
        let Some(patch) = patches.iter().find(|p| p.id == t.input_patch_id) else {
            continue;
        };
        let Some(peaks) = levels.get(&patch.device_id) else {
            continue;
        };
        let level = heard_level(&t, patch, peaks);
        let gate = list.level_gates.entry(id).or_default();
        if gate.update(&t, level, now) && list.get_recursive(&id).is_some() {
            fire.push(id);
        }
    }
    fire
}

/// Linear peak → dBFS (silence = −∞ as −200).
pub fn to_db(peak: f32) -> f32 {
    if peak > 1e-10 {
        20.0 * peak.log10()
    } else {
        -200.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trig() -> LevelTrigger {
        LevelTrigger {
            input_patch_id: Uuid::new_v4(),
            channel: None,
            threshold_db: -20.0,
            rearm_ms: 500,
        }
    }

    #[test]
    fn one_loud_sound_fires_once() {
        let t = trig();
        let mut g = LevelGate::default();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        assert!(!g.update(&t, -40.0, at(0)));
        assert!(g.update(&t, -10.0, at(10)), "fires at the threshold");
        // Still loud, then ringing just under the threshold: no refire.
        assert!(!g.update(&t, -5.0, at(20)));
        assert!(!g.update(&t, -22.0, at(30)));
        assert!(!g.update(&t, -10.0, at(40)));
        // Quiet, but not for long enough.
        assert!(!g.update(&t, -50.0, at(100)));
        assert!(!g.update(&t, -10.0, at(300)), "the quiet was broken");
        assert!(!g.update(&t, -50.0, at(400)));
        assert!(!g.update(&t, -50.0, at(800)));
        assert!(!g.update(&t, -50.0, at(950)), "re-armed now");
        assert!(g.update(&t, -20.0, at(960)), "fires again");
    }

    #[test]
    fn listens_to_the_right_channels() {
        let mut patch = crate::engine::audio_input::InputPatch::new("Mics", "dev", vec![2, 3]);
        patch.channels = vec![2, 3];
        let mut t = trig();
        t.input_patch_id = patch.id;
        let peaks = [0.9, 0.9, 0.01, 0.1];
        // Any of the patch's channels (device 2 and 3), not the others.
        assert!((heard_level(&t, &patch, &peaks) + 20.0).abs() < 0.01);
        t.channel = Some(0); // the patch's first channel = device channel 2
        assert!((heard_level(&t, &patch, &peaks) + 40.0).abs() < 0.01);
        t.channel = Some(5); // no such channel: silence
        assert_eq!(heard_level(&t, &patch, &peaks), -200.0);

        // Through a cue list.
        let mut list = crate::show::cue_list::CueList::new("Main");
        let cue = crate::cue::memo_cue::MemoCue::new();
        let id = crate::cue::traits::Cue::id(&cue);
        list.cues.push(Box::new(cue));
        t.channel = None;
        list.level_triggers.insert(id, t);
        let levels: std::collections::HashMap<String, Vec<f32>> =
            [("dev".to_string(), peaks.to_vec())].into();
        let now = Instant::now();
        assert_eq!(due(&mut list, &[patch.clone()], &levels, now), vec![id]);
        assert!(
            due(&mut list, &[patch.clone()], &levels, now).is_empty(),
            "once"
        );
        // A trigger whose patch was deleted fires nothing.
        let mut fresh = crate::show::cue_list::CueList::new("Other");
        fresh.level_triggers.insert(id, t);
        assert!(due(&mut fresh, &[], &levels, now).is_empty());
    }

    #[test]
    fn levels_and_sanitizing() {
        assert!((to_db(1.0)).abs() < 1e-6);
        assert!((to_db(0.1) + 20.0).abs() < 1e-4);
        assert_eq!(to_db(0.0), -200.0);
        let mut t = trig();
        t.threshold_db = f32::NAN;
        t.rearm_ms = 999_999;
        let t = t.sanitized();
        assert_eq!(t.threshold_db, -20.0);
        assert_eq!(t.rearm_ms, 60_000);
        let back: LevelTrigger = serde_json::from_value(serde_json::json!({
            "input_patch_id": Uuid::nil(), "threshold_db": -12.0,
        }))
        .unwrap();
        assert_eq!((back.channel, back.rearm_ms), (None, 1000));
    }
}
