//! Keeping a video's picture with its sound over a long play.
//!
//! A Video cue's picture is timed by mpv; its sound plays through the audio
//! engine on the sound card's clock. Two clocks never run at exactly the same
//! rate, so over minutes the two drift apart (a few ms a minute is typical).
//! The sound leads: every quarter of a second this compares the two
//! positions, and nudges mpv's playback `speed` by a small fraction of a
//! percent (at most [`MAX_NUDGE`]) to bring the picture back. Nothing is ever
//! seeked, so the correction can't be seen or heard. It is deliberately
//! slow — it works over tens of seconds, holding drift to about 10–15 ms
//! (well inside lip-sync tolerance) rather than chasing every jitter.
//!
//! Only the *drift* is corrected: the offset between the two positions a
//! moment after the video starts (output latencies, a frame's worth of
//! rounding) is taken as the baseline and kept. mpv reports position frame
//! by frame, so single readings are noisy; they are smoothed first. A sudden
//! jump (a loop, a seek, a slice changing) is not drift: it is skipped.

use std::time::{Duration, Instant};

/// How often the positions are compared.
const SAMPLE_EVERY: Duration = Duration::from_millis(250);
/// Let playback settle before taking the baseline (mpv can take a couple of
/// seconds to fall into step after the first frame).
const SETTLE: Duration = Duration::from_secs(5);
/// Readings averaged into the baseline (10 s of them; the middle half is
/// averaged, so stray readings don't skew it).
const BASELINE_SAMPLES: usize = 40;
/// Smoothing of the measured drift (exponential, per reading: a time
/// constant of about 30 s). Real drift is slow; single readings jitter by a
/// video frame and an audio buffer, and a busy computer wanders a few ms.
const SMOOTHING: f64 = 0.008;
/// Speed change per ms of drift (10 ms → 0.02 %).
const GAIN_PER_MS: f64 = 2.0e-5;
/// The largest speed change: 0.2 % — 2 ms of correction a second.
pub const MAX_NUDGE: f64 = 0.002;
/// Drift below this is left alone (correction stops again at half of it).
const DEADBAND_MS: f64 = 8.0;
/// A reading this far from the smoothed drift is a jump or a stall, not
/// drift: real drift moves well under 1 ms a second, while a reading's own
/// noise (one video frame, one audio buffer) stays within about 25 ms.
const JUMP_MS: f64 = 60.0;
/// After a jump, wait this long before measuring again.
const HOLDOFF: Duration = Duration::from_secs(1);
/// Speed changes smaller than this aren't sent.
const MIN_STEP: f64 = 0.000_02;
/// A pause between readings longer than this (paused, stalled): hold off.
const GAP: Duration = Duration::from_millis(500);

/// The drift controller for one playing video.
#[derive(Debug, Clone)]
pub struct AvSync {
    started: Instant,
    next_sample: Instant,
    baseline_samples: Vec<f64>,
    baseline: Option<f64>,
    drift: Option<f64>,
    holdoff_until: Option<Instant>,
    last_seen: Option<Instant>,
    speed: f64,
}

impl AvSync {
    /// A controller for a video that started (or resumed) at `now`.
    pub fn new(now: Instant) -> Self {
        Self {
            started: now,
            next_sample: now,
            baseline_samples: Vec::with_capacity(BASELINE_SAMPLES),
            baseline: None,
            drift: None,
            holdoff_until: None,
            last_seen: None,
            speed: 1.0,
        }
    }

    /// The speed mpv should play at now.
    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// The smoothed drift (ms, + = sound ahead of picture), once measured.
    pub fn drift_ms(&self) -> Option<f64> {
        self.drift
    }

    /// Feed the current positions (file time, ms). `Some(speed)`: set mpv's
    /// speed to it.
    pub fn update(&mut self, now: Instant, audio_ms: f64, video_ms: f64) -> Option<f64> {
        // mpv reports position as frames show; a long silence means playback
        // stopped (paused, stalled, a device outage). Keep the baseline and
        // the correction, but let both clocks settle again before measuring.
        if self.last_seen.is_some_and(|t| now.duration_since(t) > GAP) {
            self.holdoff_until = Some(now + HOLDOFF);
        }
        self.last_seen = Some(now);
        if now < self.next_sample {
            return None;
        }
        self.next_sample = now + SAMPLE_EVERY;
        if now.duration_since(self.started) < SETTLE {
            return None;
        }
        let raw = audio_ms - video_ms;
        let Some(baseline) = self.baseline else {
            self.baseline_samples.push(raw);
            if self.baseline_samples.len() >= BASELINE_SAMPLES {
                let mut s = self.baseline_samples.clone();
                s.sort_by(|a, b| a.total_cmp(b));
                let q = s.len() / 4;
                let mid = &s[q..s.len() - q];
                self.baseline = Some(mid.iter().sum::<f64>() / mid.len() as f64);
            }
            return None;
        };
        let err = raw - baseline;
        if (err - self.drift.unwrap_or(0.0)).abs() > JUMP_MS {
            // A loop, a seek, a slice or a stall: one clock jumped. Not drift.
            self.holdoff_until = Some(now + HOLDOFF);
            return None;
        }
        if self.holdoff_until.is_some_and(|t| now < t) {
            return None;
        }
        self.holdoff_until = None;
        // The baseline is zero drift by definition; start the filter there
        // rather than at one noisy reading.
        let d0 = self.drift.unwrap_or(0.0);
        let d = d0 + (err - d0) * SMOOTHING;
        self.drift = Some(d);
        // Sound ahead (d > 0): the picture is behind — play it a touch faster.
        // Hysteresis: start correcting past the deadband, stop once well
        // inside it, so the speed doesn't chatter on the edge.
        let correcting = self.speed != 1.0;
        let limit = if correcting {
            DEADBAND_MS / 2.0
        } else {
            DEADBAND_MS
        };
        let target = if d.abs() < limit {
            1.0
        } else {
            1.0 + (d * GAIN_PER_MS).clamp(-MAX_NUDGE, MAX_NUDGE)
        };
        let changed =
            (target - self.speed).abs() >= MIN_STEP || (target == 1.0 && self.speed != 1.0);
        if changed {
            self.speed = target;
            Some(target)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Simulate `minutes` of playback at 30 updates a second. The picture's
    /// own clock runs `video_rate` × real time (× mpv's speed); positions are
    /// reported in whole frames of `frame_ms`, like mpv's. Returns the final
    /// offset (ms) beyond the starting one, with and without the controller.
    fn simulate(minutes: f64, video_rate: f64, frame_ms: f64, control: bool) -> f64 {
        let t0 = Instant::now();
        let mut sync = AvSync::new(t0);
        let dt = 1.0 / 30.0;
        let (mut audio, mut video) = (0.0f64, 0.0f64);
        let mut speed = 1.0;
        let steps = (minutes * 60.0 / dt) as usize;
        for i in 0..steps {
            audio += dt * 1000.0;
            video += dt * 1000.0 * video_rate * speed;
            let now = t0 + Duration::from_secs_f64(i as f64 * dt);
            let shown = (video / frame_ms).floor() * frame_ms; // frame-stepped
            if let Some(s) = sync.update(now, audio, shown) {
                if control {
                    speed = s;
                }
            }
        }
        audio - video
    }

    #[test]
    fn a_long_video_stays_with_its_sound() {
        // A picture clock 300 ppm slow — a bad case; 18 ms a minute.
        let free = simulate(30.0, 1.0 - 300e-6, 40.0, false);
        assert!(free > 500.0, "uncorrected drift over 30 min: {free} ms");
        let held = simulate(30.0, 1.0 - 300e-6, 40.0, true);
        assert!(held.abs() < 20.0, "corrected: {held} ms");
        // Fast picture clock: corrected the other way.
        let fast = simulate(30.0, 1.0 + 300e-6, 40.0, true);
        assert!(fast.abs() < 20.0, "corrected: {fast} ms");
        // A typical 50 ppm: held inside the deadband's reach.
        let typical = simulate(30.0, 1.0 - 50e-6, 40.0, true);
        assert!(typical.abs() < 12.0, "corrected: {typical} ms");
    }

    #[test]
    fn matched_clocks_are_left_alone() {
        let t0 = Instant::now();
        let mut sync = AvSync::new(t0);
        let mut changes = 0;
        for i in 0..(5 * 60 * 30) {
            let ms = i as f64 * 1000.0 / 30.0;
            let now = t0 + Duration::from_millis((ms) as u64);
            // A constant 37 ms offset (latency) and frame-stepped picture.
            let shown = ((ms - 37.0) / 40.0).floor() * 40.0;
            if sync.update(now, ms, shown).is_some() {
                changes += 1;
            }
        }
        assert_eq!(changes, 0, "a steady offset is the baseline, not drift");
        assert_eq!(sync.speed(), 1.0);
    }

    #[test]
    fn a_loop_or_seek_is_not_mistaken_for_drift() {
        let t0 = Instant::now();
        let mut sync = AvSync::new(t0);
        let at = |s: f64| t0 + Duration::from_secs_f64(s);
        let mut s = 0.0;
        while s < 16.0 {
            sync.update(at(s), s * 1000.0, s * 1000.0);
            s += 0.25;
        }
        // The sound loops back to 0 a moment before the picture does.
        assert!(sync.drift_ms().is_some(), "measuring by now");
        assert_eq!(sync.update(at(16.25), 0.0, 16250.0), None);
        assert_eq!(sync.speed(), 1.0, "no lurch");
        // Both are back in step: no correction afterwards either.
        let mut t = 16.5;
        while t < 30.0 {
            assert_eq!(
                sync.update(at(t), (t - 16.25) * 1000.0, (t - 16.25) * 1000.0),
                None
            );
            t += 0.25;
        }
        assert_eq!(sync.speed(), 1.0);
    }

    #[test]
    fn a_stall_ramp_is_not_drift() {
        // The sound card stalls for a moment: its position stops while the
        // picture runs on, one 40 ms frame per reading.
        let t0 = Instant::now();
        let mut sync = AvSync::new(t0);
        let at = |s: f64| t0 + Duration::from_secs_f64(s);
        let mut s = 0.0;
        while s < 16.0 {
            sync.update(at(s), s * 1000.0, s * 1000.0);
            s += 0.25;
        }
        assert_eq!(sync.drift_ms(), Some(0.0));
        let frozen = 16000.0;
        for k in 1..=6 {
            let t = 16.0 + k as f64 * 0.25;
            assert_eq!(sync.update(at(t), frozen, t * 1000.0), None);
        }
        assert_eq!(sync.speed(), 1.0, "no correction for a stall");
    }

    #[test]
    fn a_pause_keeps_the_correction() {
        let t0 = Instant::now();
        let mut sync = AvSync::new(t0);
        let at = |s: f64| t0 + Duration::from_secs_f64(s);
        let mut s = 0.0;
        while s < 16.0 {
            sync.update(at(s), s * 1000.0, s * 1000.0);
            s += 0.25;
        }
        assert!(sync.drift_ms().is_some());
        // Paused for 20 s, then resumed with the first reading a little off
        // (a frame not yet shown): no reaction for the settle time.
        assert_eq!(sync.update(at(36.0), 16000.0, 15960.0), None);
        assert_eq!(sync.drift_ms(), Some(0.0));
    }

    #[test]
    fn a_noisy_computer_does_not_make_it_wander() {
        // Matched clocks, but every reading jitters by up to ±25 ms (a busy
        // machine, big audio buffers) and playback starts 300 ms out,
        // settling over 3 s. The picture must not be pushed around.
        let t0 = Instant::now();
        let mut sync = AvSync::new(t0);
        let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
        let mut noise = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 5000) as f64 / 100.0 - 25.0
        };
        let dt = 1.0 / 25.0;
        let (mut video, mut speed, mut worst) = (0.0f64, 1.0f64, 0.0f64);
        for i in 0..(20 * 60 * 25) {
            let t = i as f64 * dt;
            let settle = 300.0 * (1.0 - t / 3.0).max(0.0);
            let audio = t * 1000.0 + settle + noise();
            if let Some(s) = sync.update(t0 + Duration::from_secs_f64(t), audio, video) {
                speed = s;
            }
            if t > 15.0 {
                worst = worst.max((t * 1000.0 - video).abs());
            }
            video += dt * 1000.0 * speed;
        }
        assert!(worst < 12.0, "pushed the picture {worst} ms");
    }
}
