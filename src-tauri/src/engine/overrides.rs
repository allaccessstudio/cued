//! Override Controls (QLab's Window → Override Controls): one switch per
//! kind of show-control traffic, in and out, so an operator can silence a
//! misbehaving desk or stop Cued driving the lights without editing cues.
//!
//! Overrides are runtime state, not saved with the workspace, and every one
//! starts **on** (traffic allowed) at launch — a show can never open with
//! outputs silently switched off. While any is off the UI shows a banner.
//!
//! Each check is a relaxed atomic load, cheap enough for any thread
//! (never called from the audio callback).

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

/// One kind of traffic an override can switch off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    /// Incoming MIDI triggers, MSC and MMC.
    MidiIn,
    /// Incoming OSC commands.
    OscIn,
    /// Cues fired by incoming timecode.
    TimecodeIn,
    /// MIDI Cues and MIDI File Cues.
    MidiOut,
    /// Network Cues (OSC, UDP, TCP, PJLink).
    NetworkOut,
    /// DMX (Art-Net / sACN) from Light Cues and the lighting engine.
    LightOut,
    /// Timecode Cues (MTC and LTC).
    TimecodeOut,
}

impl Channel {
    /// Every channel, in display order.
    pub const ALL: [Channel; 7] = [
        Channel::MidiIn,
        Channel::OscIn,
        Channel::TimecodeIn,
        Channel::MidiOut,
        Channel::NetworkOut,
        Channel::LightOut,
        Channel::TimecodeOut,
    ];

    fn slot(self) -> &'static AtomicBool {
        &FLAGS[self as usize]
    }
}

static FLAGS: [AtomicBool; 7] = [
    AtomicBool::new(true),
    AtomicBool::new(true),
    AtomicBool::new(true),
    AtomicBool::new(true),
    AtomicBool::new(true),
    AtomicBool::new(true),
    AtomicBool::new(true),
];

/// Whether `channel`'s traffic is allowed (true unless overridden off).
pub fn enabled(channel: Channel) -> bool {
    channel.slot().load(Ordering::Relaxed)
}

/// Allow (`true`) or block (`false`) `channel`'s traffic.
pub fn set(channel: Channel, on: bool) {
    let was = channel.slot().swap(on, Ordering::Relaxed);
    if was != on {
        log::warn!("Override: {channel:?} {}", if on { "on" } else { "OFF" });
    }
}

/// The current state of every channel, in display order.
pub fn snapshot() -> Vec<(Channel, bool)> {
    Channel::ALL.iter().map(|&c| (c, enabled(c))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_start_on_and_switch_independently() {
        // Runs alongside other tests, so it only flips a channel no other
        // test drives, and puts it back.
        assert!(
            Channel::ALL.iter().all(|&c| enabled(c)),
            "everything starts on"
        );
        set(Channel::TimecodeIn, false);
        assert!(!enabled(Channel::TimecodeIn));
        assert!(enabled(Channel::NetworkOut));
        let snap = snapshot();
        assert_eq!(snap.len(), 7);
        assert!(snap.contains(&(Channel::TimecodeIn, false)));
        set(Channel::TimecodeIn, true);
        assert!(enabled(Channel::TimecodeIn));
        assert_eq!(
            serde_json::to_string(&Channel::TimecodeOut).unwrap(),
            "\"timecode_out\""
        );
    }
}
