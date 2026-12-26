//! Always Audition (QLab's audition mode): while it is on, every cue's sound
//! plays on the audition output — headphones or a monitor speaker — instead
//! of the show's outputs, so a show can be run through privately with the
//! house silent.
//!
//! Runtime only and off at launch, like Override Controls: a show must never
//! start with its sound diverted because of how the app was last left.
//! Only sound is diverted. Pictures, lighting, MIDI and network messages
//! still go out — Override Controls is the way to hold those back.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

static ON: AtomicBool = AtomicBool::new(false);
static TARGET: Mutex<Option<String>> = Mutex::new(None);

/// Divert all cue sound to `device_id`. Cue levels and fades are kept as
/// they are: a fade sets levels outright, so an extra audition gain would
/// only last until the first one.
pub fn enable(device_id: String) {
    if let Ok(mut t) = TARGET.lock() {
        *t = Some(device_id);
    }
    ON.store(true, Ordering::Release);
}

/// Back to the show's own outputs.
pub fn disable() {
    ON.store(false, Ordering::Release);
    if let Ok(mut t) = TARGET.lock() {
        *t = None;
    }
}

/// Whether Always Audition is on.
pub fn is_on() -> bool {
    ON.load(Ordering::Acquire)
}

/// The audition device while Always Audition is on.
pub fn target() -> Option<String> {
    if !is_on() {
        return None;
    }
    TARGET.lock().ok().and_then(|t| t.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_and_off() {
        disable();
        assert!(target().is_none());
        enable("hp".into());
        assert_eq!(target(), Some("hp".to_string()));
        disable();
        assert!(!is_on() && target().is_none());
    }
}
