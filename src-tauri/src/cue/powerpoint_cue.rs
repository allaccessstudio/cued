//! [`PowerPointCue`] — drives a running Microsoft PowerPoint slide show:
//! next / previous / go to slide N / first / last / start / end.
//!
//! The command is queued to a background helper ([`crate::powerpoint::send`]),
//! so GO never waits on PowerPoint. The cue completes immediately.

use std::time::{Duration, Instant};

use anyhow::Result;
use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    context::CueContext,
    traits::{Cue, CueFactory},
    types::{ContinueMode, CueColor, CueId, CueState, CueType},
};

/// A cue that carries a text message and performs no action when triggered.
/// The operator uses it as an in-list reminder or stage direction.
pub struct PowerPointCue {
    id: CueId,
    name: String,
    number: Option<String>,
    notes: String,
    color: CueColor,
    state: CueState,
    continue_mode: ContinueMode,
    pre_wait: Duration,
    post_wait: Duration,
    /// Text displayed in the cue list target column.
    /// What to do to the slide show.
    pub action: crate::powerpoint::PptAction,
    /// Slide number for [`crate::powerpoint::PptAction::GoToSlide`] (1-based).
    pub slide: u32,
    /// Cached action label, shown in the cue list's Target column.
    label: String,
    is_disabled: bool,
    /// Timestamp when `go()` was last called (for elapsed tracking).
    started_at: Option<Instant>,
}

impl PowerPointCue {
    /// Create a new, empty Memo cue with a fresh UUID.
    pub fn new() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: String::from("PowerPoint: Next"),
            number: None,
            notes: String::new(),
            color: CueColor::None,
            state: CueState::Standby,
            continue_mode: ContinueMode::DoNotContinue,
            pre_wait: Duration::ZERO,
            post_wait: Duration::ZERO,
            action: crate::powerpoint::PptAction::Next,
            slide: 1,
            label: crate::powerpoint::PptAction::Next.label(1),
            is_disabled: false,
            started_at: None,
        }
    }
}

impl Default for PowerPointCue {
    fn default() -> Self {
        Self::new()
    }
}

impl Cue for PowerPointCue {
    fn id(&self) -> CueId {
        self.id
    }

    fn cue_type(&self) -> CueType {
        CueType::PowerPoint
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn set_name(&mut self, name: String) {
        self.name = name;
    }

    fn number(&self) -> Option<&str> {
        self.number.as_deref()
    }

    fn set_number(&mut self, number: Option<String>) {
        self.number = number;
    }

    fn notes(&self) -> &str {
        &self.notes
    }

    fn set_notes(&mut self, notes: String) {
        self.notes = notes;
    }

    fn color(&self) -> CueColor {
        self.color
    }

    fn set_color(&mut self, color: CueColor) {
        self.color = color;
    }

    fn is_disabled(&self) -> bool {
        self.is_disabled
    }
    fn set_disabled(&mut self, d: bool) {
        self.is_disabled = d;
    }

    fn state(&self) -> CueState {
        self.state
    }

    fn memo_text(&self) -> Option<&str> {
        Some(&self.label)
    }

    fn load(&mut self, _context: &CueContext) -> Result<()> {
        // Nothing to preload: PowerPoint is driven live.
        Ok(())
    }

    fn go(&mut self, context: &CueContext) -> Result<()> {
        self.state = CueState::Running;
        self.started_at = Some(Instant::now());
        context.emit(super::context::CueEvent::ActionStarted { cue_id: self.id });
        crate::powerpoint::send(self.action, self.slide);
        self.state = CueState::Completed;
        context.emit(super::context::CueEvent::ActionCompleted { cue_id: self.id });
        Ok(())
    }

    fn stop(&mut self, context: &CueContext) -> Result<()> {
        self.state = CueState::Standby;
        self.started_at = None;
        context.emit(super::context::CueEvent::Stopped { cue_id: self.id });
        Ok(())
    }

    fn pause(&mut self, _context: &CueContext) -> Result<()> {
        // Completes instantly; pause is a no-op.
        Ok(())
    }

    fn resume(&mut self, _context: &CueContext) -> Result<()> {
        Ok(())
    }

    fn hard_stop(&mut self, context: &CueContext) -> Result<()> {
        self.stop(context)
    }

    fn reset(&mut self) -> Result<()> {
        self.state = CueState::Standby;
        self.started_at = None;
        Ok(())
    }

    fn pre_wait(&self) -> Duration {
        self.pre_wait
    }

    fn set_pre_wait(&mut self, d: Duration) {
        self.pre_wait = d;
    }

    fn post_wait(&self) -> Duration {
        self.post_wait
    }

    fn set_post_wait(&mut self, d: Duration) {
        self.post_wait = d;
    }

    /// Memo has no meaningful duration.
    fn duration(&self) -> Option<Duration> {
        None
    }

    fn elapsed(&self) -> Duration {
        self.started_at
            .map(|t| t.elapsed())
            .unwrap_or(Duration::ZERO)
    }

    fn action_elapsed(&self) -> Duration {
        // No pre-wait distinction in practice.
        self.elapsed()
    }

    fn continue_mode(&self) -> ContinueMode {
        self.continue_mode
    }

    fn set_continue_mode(&mut self, mode: ContinueMode) {
        self.continue_mode = mode;
    }

    fn serialize(&self) -> Value {
        json!({
            "type": "powerpoint",
            "cue_type": "powerpoint",
            "id": self.id,
            "number": self.number,
            "name": self.name,
            "notes": self.notes,
            "color": self.color,
            "pre_wait_ms": self.pre_wait.as_millis() as u64,
            "post_wait_ms": self.post_wait.as_millis() as u64,
            "continue_mode": self.continue_mode,
            "ppt_action": self.action,
            "ppt_slide": self.slide,
            "is_disabled": self.is_disabled,
        })
    }
}

// ---------------------------------------------------------------------------
// Factory
// ---------------------------------------------------------------------------

/// Factory for [`PowerPointCue`].  Register this in [`super::registry::CueRegistry`].
pub struct PowerPointCueFactory;

impl CueFactory for PowerPointCueFactory {
    fn create(&self) -> Box<dyn Cue> {
        Box::new(PowerPointCue::new())
    }

    fn from_json(&self, value: Value) -> anyhow::Result<Box<dyn Cue>> {
        let mut cue = PowerPointCue::new();

        if let Some(id_str) = value.get("id").and_then(|v| v.as_str()) {
            cue.id = id_str.parse().unwrap_or_else(|_| Uuid::new_v4());
        }
        if let Some(name) = value.get("name").and_then(|v| v.as_str()) {
            cue.name = name.to_string();
        }
        if let Some(num) = value.get("number").and_then(|v| v.as_str()) {
            cue.number = Some(num.to_string());
        }
        if let Some(notes) = value.get("notes").and_then(|v| v.as_str()) {
            cue.notes = notes.to_string();
        }
        if let Some(a) = value.get("ppt_action") {
            if let Ok(a) = serde_json::from_value(a.clone()) {
                cue.action = a;
            }
        }
        if let Some(n) = value.get("ppt_slide").and_then(|v| v.as_u64()) {
            cue.slide = (n as u32).max(1);
        }
        cue.label = cue.action.label(cue.slide);
        if let Some(ms) = value.get("pre_wait_ms").and_then(|v| v.as_u64()) {
            cue.pre_wait = Duration::from_millis(ms);
        }
        if let Some(ms) = value.get("post_wait_ms").and_then(|v| v.as_u64()) {
            cue.post_wait = Duration::from_millis(ms);
        }
        if let Some(cm) = value.get("continue_mode") {
            if let Ok(mode) = serde_json::from_value(cm.clone()) {
                cue.continue_mode = mode;
            }
        }
        if let Some(col) = value.get("color") {
            if let Ok(color) = serde_json::from_value(col.clone()) {
                cue.color = color;
            }
        }
        if let Some(b) = value.get("is_disabled").and_then(|v| v.as_bool()) {
            cue.is_disabled = b;
        }

        Ok(Box::new(cue))
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::powerpoint::PptAction;

    #[test]
    fn roundtrips_action_and_slide_and_labels_the_target_column() {
        let mut cue = PowerPointCue::new();
        cue.action = PptAction::GoToSlide;
        cue.slide = 7;
        let back = PowerPointCueFactory.from_json(cue.serialize()).unwrap();
        assert_eq!(back.cue_type(), CueType::PowerPoint);
        assert_eq!(back.memo_text(), Some("Go to slide 7"));
        assert_eq!(back.serialize()["ppt_action"], "go_to_slide");
        assert_eq!(back.serialize()["ppt_slide"], 7);
    }

    #[test]
    fn slide_zero_becomes_one() {
        let v = serde_json::json!({ "cue_type": "powerpoint", "ppt_action": "go_to_slide", "ppt_slide": 0 });
        let cue = PowerPointCueFactory.from_json(v).unwrap();
        assert_eq!(cue.serialize()["ppt_slide"], 1);
    }
}
