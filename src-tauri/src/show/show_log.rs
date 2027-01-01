//! The show log: a timestamped record of what happened during a show.
//!
//! Every cue starting, ending, pausing and resuming is recorded, with Stop
//! All and Panic, per workspace, so a stage manager can check afterwards
//! what fired when (QLab cookbook "Captain Slog"). It keeps the newest
//! [`CAPACITY`] entries in memory for the session; the operator can save it
//! as a CSV file.
//!
//! Entries are recorded from the `cue-state-changed` events the UI already
//! receives (`state::workspaces::emit_to_slot`), so nothing that changes a
//! cue's state can be missed without the UI missing it too. Cue numbers and
//! names are filled in when the log is read, so recording never needs the
//! workspace lock.

use std::collections::VecDeque;

use serde::Serialize;
use uuid::Uuid;

/// Entries kept (the oldest go first).
pub const CAPACITY: usize = 10_000;

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShowEvent {
    /// A cue started (GO, or started by another cue).
    Started,
    /// A cue finished or was stopped.
    Ended,
    /// A cue was paused.
    Paused,
    /// A paused cue carried on.
    Resumed,
    /// Stop All.
    StopAll,
    /// Panic (hard stop of everything).
    Panic,
}

impl ShowEvent {
    /// Plain-language name, as in the log window and the CSV.
    pub fn label(self) -> &'static str {
        match self {
            Self::Started => "Started",
            Self::Ended => "Ended",
            Self::Paused => "Paused",
            Self::Resumed => "Resumed",
            Self::StopAll => "Stop All",
            Self::Panic => "Panic",
        }
    }

    /// The event a `cue-state-changed` transition stands for, if any.
    fn from_transition(old: &str, new: &str) -> Option<Self> {
        let active = |s: &str| matches!(s, "running" | "paused");
        Some(match (old, new) {
            ("paused", "running") => Self::Resumed,
            (_, "paused") if old != "paused" => Self::Paused,
            (o, "running") if !active(o) => Self::Started,
            (o, n) if active(o) && !active(n) => Self::Ended,
            _ => return None,
        })
    }
}

/// One line of the log.
#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    /// When, local wall-clock time.
    pub at: jiff::civil::DateTime,
    /// The cue, for cue events.
    pub cue_id: Option<Uuid>,
    /// What happened.
    pub event: ShowEvent,
    /// When, on the monotonic clock (for telling repeats apart: reading the
    /// local time zone can take a while the first time).
    #[serde(skip)]
    pub mono: Option<std::time::Instant>,
}

/// A workspace's show log.
#[derive(Debug, Default)]
pub struct ShowLog {
    entries: VecDeque<Entry>,
}

impl ShowLog {
    /// Add an entry stamped now.
    pub fn record(&mut self, cue_id: Option<Uuid>, event: ShowEvent) {
        let mono = Some(std::time::Instant::now());
        self.push(Entry {
            at: jiff::ZonedDateTime::now().datetime(),
            cue_id,
            event,
            mono,
        });
    }

    fn push(&mut self, entry: Entry) {
        // The same cue reported twice in a row the same way (two code paths
        // announcing one change) is one event.
        if let Some(last) = self.entries.back() {
            if last.cue_id == entry.cue_id
                && last.event == entry.event
                && entry.cue_id.is_some()
                && matches!((entry.mono, last.mono), (Some(a), Some(b))
                    if a.duration_since(b) < std::time::Duration::from_millis(250))
            {
                return;
            }
        }
        if self.entries.len() == CAPACITY {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
    }

    /// Record a `cue-state-changed` payload. Returns whether anything was
    /// recorded.
    pub fn record_state_change(&mut self, payload: &serde_json::Value) -> bool {
        let get = |k: &str| payload.get(k).and_then(|v| v.as_str());
        let (Some(id), Some(old), Some(new)) = (get("cue_id"), get("old_state"), get("new_state"))
        else {
            return false;
        };
        let (Ok(id), Some(event)) = (id.parse::<Uuid>(), ShowEvent::from_transition(old, new))
        else {
            return false;
        };
        self.record(Some(id), event);
        true
    }

    /// Every entry, oldest first.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter()
    }

    /// Forget everything.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// An entry with its cue's number and name, for the log window and the CSV.
#[derive(Debug, Clone, Serialize)]
pub struct Row {
    /// `2026-12-27 19:30:05.120`.
    pub at: String,
    /// Plain-language event.
    pub event: &'static str,
    /// The cue's number ("" if none or not a cue event).
    pub number: String,
    /// The cue's name ("(deleted cue)" if it no longer exists).
    pub name: String,
}

/// `entries` as rows, cue details from `lookup` (number, name).
pub fn rows<'a>(
    entries: impl Iterator<Item = &'a Entry>,
    lookup: impl Fn(Uuid) -> Option<(String, String)>,
) -> Vec<Row> {
    entries
        .map(|e| {
            let (number, name) = match e.cue_id {
                Some(id) => lookup(id).unwrap_or_else(|| (String::new(), "(deleted cue)".into())),
                None => (String::new(), String::new()),
            };
            Row {
                at: e.at.strftime("%Y-%m-%d %H:%M:%S%.3f").to_string(),
                event: e.event.label(),
                number,
                name,
            }
        })
        .collect()
}

/// The rows as CSV (RFC 4180 quoting), with a header line.
pub fn to_csv(rows: &[Row]) -> String {
    fn field(s: &str) -> String {
        if s.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    }
    let mut out = String::from("Time,Event,Cue Number,Cue Name\r\n");
    for r in rows {
        out.push_str(&format!(
            "{},{},{},{}\r\n",
            field(&r.at),
            field(r.event),
            field(&r.number),
            field(&r.name)
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn change(id: Uuid, old: &str, new: &str) -> serde_json::Value {
        json!({ "cue_id": id.to_string(), "old_state": old, "new_state": new })
    }

    #[test]
    fn transitions_become_events() {
        use ShowEvent::*;
        let t = ShowEvent::from_transition;
        assert_eq!(t("standby", "running"), Some(Started));
        assert_eq!(t("loaded", "running"), Some(Started));
        assert_eq!(t("running", "standby"), Some(Ended));
        assert_eq!(t("running", "completed"), Some(Ended));
        assert_eq!(t("paused", "standby"), Some(Ended));
        assert_eq!(t("running", "paused"), Some(Paused));
        assert_eq!(t("paused", "running"), Some(Resumed));
        assert_eq!(t("standby", "loaded"), None);
        assert_eq!(t("standby", "standby"), None);
    }

    #[test]
    fn records_and_reads_back() {
        let mut log = ShowLog::default();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        assert!(log.record_state_change(&change(a, "standby", "running")));
        // Announced twice by two code paths: one entry.
        assert!(log.record_state_change(&change(a, "standby", "running")));
        log.record(None, ShowEvent::StopAll);
        assert!(log.record_state_change(&change(a, "running", "standby")));
        assert!(!log.record_state_change(&json!({ "cue_id": "x" })));
        assert!(log.record_state_change(&change(b, "standby", "running")));
        let rows = rows(log.entries(), |id| {
            (id == a).then(|| ("1".to_string(), "Preshow, \"house\"".to_string()))
        });
        let ev: Vec<_> = rows.iter().map(|r| r.event).collect();
        assert_eq!(ev, ["Started", "Stop All", "Ended", "Started"]);
        assert_eq!(rows[3].name, "(deleted cue)");
        let csv = to_csv(&rows);
        let lines: Vec<_> = csv.lines().collect();
        assert_eq!(lines[0], "Time,Event,Cue Number,Cue Name");
        assert!(
            lines[1].ends_with(",Started,1,\"Preshow, \"\"house\"\"\""),
            "{}",
            lines[1]
        );
        assert!(lines[2].ends_with(",Stop All,,"));
        assert_eq!(rows[0].at.len(), "2026-12-27 19:30:05.120".len());
    }

    #[test]
    fn keeps_the_newest() {
        let mut log = ShowLog::default();
        for _ in 0..CAPACITY + 5 {
            log.record(None, ShowEvent::StopAll);
        }
        assert_eq!(log.entries().count(), CAPACITY);
    }
}
