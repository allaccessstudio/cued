//! Wall-clock triggers (QLab's "Wall Clock" trigger): start a cue at a time
//! of day, on chosen days of the week.
//!
//! Matching is edge-based: a trigger fires when local time crosses its time
//! between two checks (`prev < t <= now`). Large gaps are never caught up — a
//! laptop waking from sleep, or the clock being set, must not fire a cue that
//! was due an hour ago — and time running backwards (DST end, clock change)
//! fires nothing.

use std::time::Duration;

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};

/// Longest gap between two checks that is still caught up. The event loop
/// checks many times a second; anything longer means sleep or a clock jump.
pub const MAX_CATCH_UP: Duration = Duration::from_secs(60);

/// Bitmask with every day of the week set.
pub const EVERY_DAY: u8 = 0b111_1111;

fn every_day() -> u8 {
    EVERY_DAY
}

/// When a cue fires by the clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WallClockTrigger {
    /// Seconds after local midnight (0–86 399).
    pub seconds: u32,
    /// Days it fires on: bit 0 = Monday … bit 6 = Sunday.
    #[serde(default = "every_day")]
    pub days: u8,
}

impl WallClockTrigger {
    /// A trigger at `h:m:s` every day. Out-of-range parts are clamped.
    pub fn at(h: u32, m: u32, s: u32) -> Self {
        Self {
            seconds: (h.min(23) * 3600 + m.min(59) * 60 + s.min(59)).min(86_399),
            days: EVERY_DAY,
        }
    }

    /// `true` when it fires on `date`'s weekday.
    pub fn fires_on(&self, date: NaiveDate) -> bool {
        self.days & (1 << date.weekday().num_days_from_monday()) != 0
    }

    fn time(&self) -> NaiveTime {
        NaiveTime::from_num_seconds_from_midnight_opt(self.seconds.min(86_399), 0)
            .unwrap_or(NaiveTime::MIN)
    }

    /// `true` when the trigger time falls in `(prev, now]` on a day it is
    /// enabled for, and the gap is short enough to count (see module docs).
    pub fn fires_between(&self, prev: NaiveDateTime, now: NaiveDateTime) -> bool {
        if now <= prev {
            return false;
        }
        let gap = now - prev;
        if gap > chrono::Duration::from_std(MAX_CATCH_UP).unwrap_or(chrono::Duration::MAX) {
            return false;
        }
        // The window spans at most two calendar dates.
        [prev.date(), now.date()].iter().any(|d| {
            let t = d.and_time(self.time());
            self.fires_on(*d) && prev < t && t <= now
        })
    }

    /// "HH:MM:SS".
    pub fn label(&self) -> String {
        let s = self.seconds.min(86_399);
        format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dt(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, mo, d)
            .unwrap()
            .and_hms_opt(h, mi, s)
            .unwrap()
    }

    #[test]
    fn fires_once_when_the_time_is_crossed() {
        let t = WallClockTrigger::at(19, 30, 0);
        assert!(!t.fires_between(dt(2026, 12, 1, 19, 29, 58), dt(2026, 12, 1, 19, 29, 59)));
        assert!(t.fires_between(dt(2026, 12, 1, 19, 29, 59), dt(2026, 12, 1, 19, 30, 0)));
        // The next check, already past: no second fire.
        assert!(!t.fires_between(dt(2026, 12, 1, 19, 30, 0), dt(2026, 12, 1, 19, 30, 1)));
    }

    #[test]
    fn crosses_midnight() {
        let t = WallClockTrigger::at(0, 0, 0);
        assert!(t.fires_between(dt(2026, 12, 1, 23, 59, 59), dt(2026, 12, 2, 0, 0, 0)));
        let late = WallClockTrigger::at(23, 59, 59);
        assert!(late.fires_between(dt(2026, 12, 1, 23, 59, 58), dt(2026, 12, 2, 0, 0, 1)));
    }

    #[test]
    fn respects_days_of_week() {
        // 2026-12-01 is a Tuesday.
        let mut t = WallClockTrigger::at(10, 0, 0);
        t.days = 1 << 0; // Monday only
        assert!(!t.fires_between(dt(2026, 12, 1, 9, 59, 59), dt(2026, 12, 1, 10, 0, 0)));
        t.days = 1 << 1; // Tuesday
        assert!(t.fires_between(dt(2026, 12, 1, 9, 59, 59), dt(2026, 12, 1, 10, 0, 0)));
        t.days = 0;
        assert!(!t.fires_between(dt(2026, 12, 1, 9, 59, 59), dt(2026, 12, 1, 10, 0, 0)));
    }

    #[test]
    fn never_catches_up_after_sleep_or_a_clock_change() {
        let t = WallClockTrigger::at(12, 0, 0);
        // Woke up 2 h later: missed, not fired late.
        assert!(!t.fires_between(dt(2026, 12, 1, 11, 0, 0), dt(2026, 12, 1, 13, 0, 0)));
        // Clock went backwards across the time: nothing.
        assert!(!t.fires_between(dt(2026, 12, 1, 12, 0, 5), dt(2026, 12, 1, 11, 59, 0)));
        // Within the catch-up window (a stalled loop): still fires.
        assert!(t.fires_between(dt(2026, 12, 1, 11, 59, 30), dt(2026, 12, 1, 12, 0, 20)));
    }

    #[test]
    fn clamps_and_labels() {
        assert_eq!(WallClockTrigger::at(7, 5, 9).label(), "07:05:09");
        assert_eq!(WallClockTrigger::at(99, 99, 99).label(), "23:59:59");
    }

    #[test]
    fn serde_defaults_to_every_day() {
        let t: WallClockTrigger = serde_json::from_str(r#"{"seconds":3600}"#).unwrap();
        assert_eq!(t.days, EVERY_DAY);
        assert_eq!(t.seconds, 3600);
    }
}
