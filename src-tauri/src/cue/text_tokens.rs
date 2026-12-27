//! Live text in Text cues: clocks and countdowns.
//!
//! A Text cue's text may hold tokens in braces, replaced while the cue is on
//! screen and kept up to date:
//!
//! | Token | Shows |
//! |---|---|
//! | `{time}` | the time of day, `19:30:05` |
//! | `{time:hm}` | the time of day without seconds, `19:30` |
//! | `{time12}` | the 12-hour time, `7:30:05 PM` |
//! | `{date}` | the date, `Sun 27 Dec 2026` |
//! | `{elapsed}` | time since the cue started, `1:05` |
//! | `{remaining}` | time left of the cue's display duration |
//! | `{countdown:5:00}` | counts down from 5:00 when the cue starts |
//! | `{until:19:30}` | counts down to that time of day |
//!
//! Durations show as `M:SS`, or `H:MM:SS` from an hour up; countdowns stop at
//! `0:00`. `{{` and `}}` give literal braces; anything else in braces is
//! left as typed, so ordinary text with braces still shows.

use std::time::Duration;

use jiff::civil::{DateTime, Time};

/// What tokens are evaluated against.
#[derive(Debug, Clone, Copy)]
pub struct TokenContext {
    /// Local wall-clock time now.
    pub now: DateTime,
    /// Local wall-clock time the cue started showing.
    pub started: DateTime,
    /// How long the cue has been showing (pauses excluded).
    pub elapsed: Duration,
    /// The cue's display duration, if it has one.
    pub duration: Option<Duration>,
}

/// Whether `text` holds any live token (so it needs refreshing).
pub fn has_tokens(text: &str) -> bool {
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        let after = &rest[i + 1..];
        if let Some(r) = after.strip_prefix('{') {
            rest = r;
            continue;
        }
        if let Some(j) = after.find('}') {
            if is_token(&after[..j]) {
                return true;
            }
        }
        rest = after;
    }
    false
}

fn is_token(name: &str) -> bool {
    matches!(
        name,
        "time" | "time:hm" | "time12" | "date" | "elapsed" | "remaining"
    ) || name
        .strip_prefix("countdown:")
        .is_some_and(|d| parse_duration(d).is_some())
        || name
            .strip_prefix("until:")
            .is_some_and(|t| parse_time_of_day(t).is_some())
}

/// `text` with every token replaced.
pub fn render(text: &str, ctx: &TokenContext) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let c = rest.as_bytes()[i];
        let after = &rest[i + 1..];
        if after.as_bytes().first() == Some(&c) {
            // `{{` / `}}`: a literal brace.
            out.push(c as char);
            rest = &after[1..];
            continue;
        }
        if c == b'{' {
            if let Some(j) = after.find('}') {
                if let Some(v) = value(&after[..j], ctx) {
                    out.push_str(&v);
                    rest = &after[j + 1..];
                    continue;
                }
            }
        }
        out.push(c as char);
        rest = after;
    }
    out.push_str(rest);
    out
}

fn value(name: &str, ctx: &TokenContext) -> Option<String> {
    let t = ctx.now;
    Some(match name {
        "time" => format!("{:02}:{:02}:{:02}", t.hour(), t.minute(), t.second()),
        "time:hm" => format!("{:02}:{:02}", t.hour(), t.minute()),
        "time12" => {
            let h = t.hour() % 12;
            let h = if h == 0 { 12 } else { h };
            let ampm = if t.hour() < 12 { "AM" } else { "PM" };
            format!("{h}:{:02}:{:02} {ampm}", t.minute(), t.second())
        }
        "date" => t.strftime("%a %-d %b %Y").to_string(),
        "elapsed" => clock(ctx.elapsed.as_secs()),
        "remaining" => match ctx.duration {
            Some(d) => countdown(d, ctx.elapsed),
            None => "--:--".into(),
        },
        _ => {
            if let Some(d) = name.strip_prefix("countdown:") {
                countdown(parse_duration(d)?, ctx.elapsed)
            } else {
                let at = name.strip_prefix("until:")?;
                let target = until_target(ctx.started, parse_time_of_day(at)?);
                let left = ctx.now.duration_until(target);
                let left = Duration::try_from(left).unwrap_or(Duration::ZERO);
                // Whole seconds, rounded up, so it reaches 0:00 on the time.
                clock(left.as_secs() + u64::from(left.subsec_nanos() > 0))
            }
        }
    })
}

/// The next `at` from when the cue started: today, or tomorrow if that time
/// had already passed (a countdown to 00:30 started at 23:00).
fn until_target(started: DateTime, at: Time) -> DateTime {
    let today = started.date().to_datetime(at);
    if today >= started {
        today
    } else {
        today
            .checked_add(jiff::Span::new().days(1))
            .unwrap_or(today)
    }
}

/// Time left of `total` after `elapsed`, in whole seconds rounded up.
fn countdown(total: Duration, elapsed: Duration) -> String {
    let left = total.saturating_sub(elapsed);
    clock(left.as_secs() + u64::from(left.subsec_nanos() > 0))
}

/// `M:SS`, or `H:MM:SS` from an hour.
fn clock(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// `90`, `5:00`, `1:30:00` → a duration.
fn parse_duration(s: &str) -> Option<Duration> {
    let parts: Vec<u64> = s
        .trim()
        .split(':')
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let secs = match parts.as_slice() {
        [s] => *s,
        [m, s] if *s < 60 => m * 60 + s,
        [h, m, s] if *m < 60 && *s < 60 => h * 3600 + m * 60 + s,
        _ => return None,
    };
    Some(Duration::from_secs(secs))
}

/// `19:30` or `19:30:15` → a time of day.
fn parse_time_of_day(s: &str) -> Option<Time> {
    let parts: Vec<i8> = s
        .trim()
        .split(':')
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let (h, m, sec) = match parts.as_slice() {
        [h, m] => (*h, *m, 0),
        [h, m, s] => (*h, *m, *s),
        _ => return None,
    };
    Time::new(h, m, sec, 0).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::datetime;

    fn ctx(elapsed_ms: u64) -> TokenContext {
        let started = datetime(2026, 12, 27, 19, 0, 0, 0);
        let now = started
            .checked_add(jiff::SignedDuration::from_millis(elapsed_ms as i64))
            .unwrap();
        TokenContext {
            now,
            started,
            elapsed: Duration::from_millis(elapsed_ms),
            duration: Some(Duration::from_secs(90)),
        }
    }

    #[test]
    fn clocks() {
        let c = ctx(3_723_000); // 20:02:03
        assert_eq!(render("{time}", &c), "20:02:03");
        assert_eq!(render("{time:hm}", &c), "20:02");
        assert_eq!(render("{time12}", &c), "8:02:03 PM");
        assert_eq!(render("{date}", &c), "Sun 27 Dec 2026");
        let mut midnight = c;
        midnight.now = datetime(2026, 12, 28, 0, 5, 9, 0);
        assert_eq!(render("{time12}", &midnight), "12:05:09 AM");
    }

    #[test]
    fn countdowns_and_elapsed() {
        assert_eq!(render("{elapsed}", &ctx(65_400)), "1:05");
        assert_eq!(render("{elapsed}", &ctx(3_725_000)), "1:02:05");
        // Rounded up: the full 5:00 shows until a whole second has gone.
        assert_eq!(render("{countdown:5:00}", &ctx(0)), "5:00");
        assert_eq!(render("{countdown:5:00}", &ctx(300)), "5:00");
        assert_eq!(render("{countdown:5:00}", &ctx(1_000)), "4:59");
        assert_eq!(render("{countdown:5:00}", &ctx(299_100)), "0:01");
        assert_eq!(render("{countdown:5:00}", &ctx(400_000)), "0:00");
        assert_eq!(render("{countdown:90}", &ctx(0)), "1:30");
        assert_eq!(render("{remaining}", &ctx(30_000)), "1:00");
        let mut none = ctx(0);
        none.duration = None;
        assert_eq!(render("{remaining}", &none), "--:--");
    }

    #[test]
    fn until_a_time_of_day() {
        assert_eq!(render("{until:19:30}", &ctx(0)), "30:00");
        assert_eq!(render("{until:19:30}", &ctx(1_799_500)), "0:01");
        assert_eq!(render("{until:19:30}", &ctx(1_900_000)), "0:00");
        // Already past when the cue started: tomorrow's.
        assert_eq!(render("{until:18:00}", &ctx(0)), "23:00:00");
    }

    #[test]
    fn ordinary_braces_are_left_alone() {
        let c = ctx(0);
        assert_eq!(render("{{time}} is {time:hm}", &c), "{time} is 19:00");
        assert_eq!(render("a {thing} b", &c), "a {thing} b");
        assert_eq!(render("{countdown:soon}", &c), "{countdown:soon}");
        assert_eq!(render("unclosed {time", &c), "unclosed {time");
        assert_eq!(render("}} {", &c), "} {");
        assert!(has_tokens("Doors in {until:19:30}"));
        assert!(!has_tokens("{{time}} {thing}"));
        assert!(!has_tokens("plain"));
    }
}
