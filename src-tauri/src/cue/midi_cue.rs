//! [`MidiCue`] — sends one or more MIDI messages when triggered.
//!
//! Messages are dispatched at GO and the cue completes at once — unless one
//! fades (QLab's MIDI fade: a Control Change, pressure or pitch bend value
//! stepping to an end value over time), when the cue runs for the longest
//! fade. Supported message types: Note On, Note Off, Control Change, Program
//! Change, Key (poly) Pressure, Channel Pressure, Pitch Bend, MIDI Show
//! Control (MSC) and raw System Exclusive.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    context::{CueContext, CueEvent},
    traits::{Cue, CueFactory},
    types::{ContinueMode, CueColor, CueId, CueState, CueType},
};

// ---------------------------------------------------------------------------
// MIDI message types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MidiMessageType {
    #[default]
    NoteOn,
    NoteOff,
    ControlChange,
    ProgramChange,
    /// Polyphonic key pressure (aftertouch): note + pressure.
    KeyPressure,
    /// Channel pressure (aftertouch): one pressure value.
    ChannelPressure,
    /// Pitch bend, 14-bit, carried in [`MidiMessage::bend`].
    PitchBend,
    /// MIDI Show Control (a Universal Real-Time SysEx), see the `msc_*` fields.
    Msc,
    /// Raw System Exclusive, carried as hex in [`MidiMessage::sysex_hex`].
    Sysex,
}

/// MIDI Show Control command bytes (MSC 1.0, §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MscCommand {
    #[default]
    Go,
    Stop,
    Resume,
    Load,
    Set,
    Fire,
    AllOff,
    Restore,
    Reset,
    GoOff,
}

impl MscCommand {
    /// The command byte on the wire.
    pub fn byte(self) -> u8 {
        match self {
            MscCommand::Go => 0x01,
            MscCommand::Stop => 0x02,
            MscCommand::Resume => 0x03,
            MscCommand::Load => 0x05,
            MscCommand::Set => 0x06,
            MscCommand::Fire => 0x07,
            MscCommand::AllOff => 0x08,
            MscCommand::Restore => 0x09,
            MscCommand::Reset => 0x0A,
            MscCommand::GoOff => 0x0B,
        }
    }

    /// Command from its wire byte (as QLab stores it).
    pub fn from_byte(byte: u8) -> Option<Self> {
        Some(match byte {
            0x01 => MscCommand::Go,
            0x02 => MscCommand::Stop,
            0x03 => MscCommand::Resume,
            0x05 => MscCommand::Load,
            0x06 => MscCommand::Set,
            0x07 => MscCommand::Fire,
            0x08 => MscCommand::AllOff,
            0x09 => MscCommand::Restore,
            0x0A => MscCommand::Reset,
            0x0B => MscCommand::GoOff,
            _ => return None,
        })
    }
}

fn default_msc_device() -> u8 {
    0x7F
}
fn default_msc_format() -> u8 {
    0x01
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MidiMessage {
    /// Name of the MIDI output port to send on.
    pub port_name: String,
    pub message_type: MidiMessageType,
    /// MIDI channel, 1–16.
    pub channel: u8,
    /// Note number / CC number / program number (0–127).
    pub data1: u8,
    /// Velocity / CC value (0–127).  Unused for Program Change.
    pub data2: u8,
    /// Pitch bend, −8192 … +8191 (0 = centre).
    #[serde(default)]
    pub bend: i16,
    /// MSC device ID, 0–127 (127 = all-call).
    #[serde(default = "default_msc_device")]
    pub msc_device_id: u8,
    /// MSC command format (0x01 lighting, 0x10 sound, 0x7F all types, …).
    #[serde(default = "default_msc_format")]
    pub msc_command_format: u8,
    /// MSC command.
    #[serde(default)]
    pub msc_command: MscCommand,
    /// MSC Q number, Q list and Q path (digits and '.'; empty = omitted).
    #[serde(default)]
    pub msc_q_number: String,
    #[serde(default)]
    pub msc_q_list: String,
    #[serde(default)]
    pub msc_q_path: String,
    /// MSC FIRE macro number (0–127).
    #[serde(default)]
    pub msc_macro: u8,
    /// MSC SET control number (0–16383) and value (0–16383).
    #[serde(default)]
    pub msc_control: u16,
    #[serde(default)]
    pub msc_value: u16,
    /// Raw SysEx bytes as hex (`F0 … F7`; the framing bytes are added if absent).
    #[serde(default)]
    pub sysex_hex: String,
    /// Fade the value to an end value (Control Change, pressures, pitch bend).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade: Option<MidiFade>,
}

/// A MIDI fade (QLab 5): the message's value steps from where it is set to
/// `end_value` over `duration_ms`, one message per value change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MidiFade {
    /// Fade length in milliseconds.
    pub duration_ms: u64,
    /// Where the value ends: 0–127, or −8192…8191 for pitch bend.
    pub end_value: i32,
    /// Shape of the ramp.
    #[serde(default)]
    pub curve: super::osc_types::NetFadeCurve,
}

impl MidiFade {
    /// Position 0–1 after `elapsed`, shaped by the curve.
    pub fn progress(&self, elapsed: Duration) -> f32 {
        let t = if self.duration_ms == 0 {
            1.0
        } else {
            (elapsed.as_secs_f64() * 1000.0 / self.duration_ms as f64).clamp(0.0, 1.0) as f32
        };
        match self.curve {
            super::osc_types::NetFadeCurve::Linear => t,
            super::osc_types::NetFadeCurve::SCurve => t * t * (3.0 - 2.0 * t),
        }
    }
}

/// Fastest a MIDI fade sends (a 7-bit value rarely changes this often).
const MIDI_FADE_TICK: Duration = Duration::from_millis(10);

impl MidiMessage {
    /// A plain voice message (no MSC / SysEx payload).
    pub fn voice(
        port_name: String,
        message_type: MidiMessageType,
        channel: u8,
        data1: u8,
        data2: u8,
    ) -> Self {
        Self {
            port_name,
            message_type,
            channel,
            data1,
            data2,
            bend: 0,
            msc_device_id: default_msc_device(),
            msc_command_format: default_msc_format(),
            msc_command: MscCommand::Go,
            msc_q_number: String::new(),
            msc_q_list: String::new(),
            msc_q_path: String::new(),
            msc_macro: 0,
            msc_control: 0,
            msc_value: 0,
            sysex_hex: String::new(),
            fade: None,
        }
    }

    /// Whether this kind of message has a value that can fade.
    pub fn can_fade(&self) -> bool {
        matches!(
            self.message_type,
            MidiMessageType::ControlChange
                | MidiMessageType::KeyPressure
                | MidiMessageType::ChannelPressure
                | MidiMessageType::PitchBend
        )
    }

    /// The fade, when this message has one it can use.
    pub fn active_fade(&self) -> Option<&MidiFade> {
        self.fade.as_ref().filter(|_| self.can_fade())
    }

    /// The value a fade moves (and its range).
    fn fade_value(&self) -> (i32, i32, i32) {
        match self.message_type {
            MidiMessageType::PitchBend => (i32::from(self.bend), -8192, 8191),
            MidiMessageType::ChannelPressure => (i32::from(self.data1), 0, 127),
            _ => (i32::from(self.data2), 0, 127),
        }
    }

    /// This message with its value at fade position `t` (0–1), rounded to
    /// the nearest step; `None` without a fade.
    pub fn faded(&self, t: f32) -> Option<MidiMessage> {
        let fade = self.active_fade()?;
        let (start, lo, hi) = self.fade_value();
        let end = fade.end_value.clamp(lo, hi);
        let v = (start as f32 + (end - start) as f32 * t.clamp(0.0, 1.0)).round() as i32;
        let v = v.clamp(lo, hi);
        let mut m = self.clone();
        match self.message_type {
            MidiMessageType::PitchBend => m.bend = v as i16,
            MidiMessageType::ChannelPressure => m.data1 = v as u8,
            _ => m.data2 = v as u8,
        }
        Some(m)
    }

    /// The bytes on the wire.  An unparsable SysEx yields an empty vector
    /// (nothing is sent) — see [`parse_sysex_hex`].
    pub fn to_bytes(&self) -> Vec<u8> {
        let ch = self.channel.saturating_sub(1) & 0x0F;
        let d1 = self.data1 & 0x7F;
        let d2 = self.data2 & 0x7F;
        match self.message_type {
            MidiMessageType::NoteOff => vec![0x80 | ch, d1, d2],
            MidiMessageType::NoteOn => vec![0x90 | ch, d1, d2],
            MidiMessageType::KeyPressure => vec![0xA0 | ch, d1, d2],
            MidiMessageType::ControlChange => vec![0xB0 | ch, d1, d2],
            MidiMessageType::ProgramChange => vec![0xC0 | ch, d1],
            MidiMessageType::ChannelPressure => vec![0xD0 | ch, d1],
            MidiMessageType::PitchBend => {
                let raw = (i32::from(self.bend).clamp(-8192, 8191) + 8192) as u16;
                vec![0xE0 | ch, (raw & 0x7F) as u8, ((raw >> 7) & 0x7F) as u8]
            }
            MidiMessageType::Msc => self.msc_bytes(),
            MidiMessageType::Sysex => parse_sysex_hex(&self.sysex_hex).unwrap_or_default(),
        }
    }

    /// `F0 7F <dev> 02 <fmt> <cmd> <data> F7` (MSC 1.0).
    fn msc_bytes(&self) -> Vec<u8> {
        let mut out = vec![
            0xF0,
            0x7F,
            self.msc_device_id & 0x7F,
            0x02,
            self.msc_command_format & 0x7F,
            self.msc_command.byte(),
        ];
        match self.msc_command {
            MscCommand::Go
            | MscCommand::Stop
            | MscCommand::Resume
            | MscCommand::Load
            | MscCommand::GoOff => {
                // Q number, then Q list, then Q path, each 00-delimited; a
                // later field needs every earlier one present.
                let fields = [&self.msc_q_number, &self.msc_q_list, &self.msc_q_path];
                let last = fields.iter().rposition(|f| !msc_ascii(f).is_empty());
                if let Some(last) = last {
                    for (i, field) in fields.iter().enumerate().take(last + 1) {
                        if i > 0 {
                            out.push(0x00);
                        }
                        out.extend(msc_ascii(field));
                    }
                }
            }
            MscCommand::Set => {
                let c = self.msc_control.min(0x3FFF);
                let v = self.msc_value.min(0x3FFF);
                out.extend([
                    (c & 0x7F) as u8,
                    (c >> 7) as u8,
                    (v & 0x7F) as u8,
                    (v >> 7) as u8,
                ]);
            }
            MscCommand::Fire => out.push(self.msc_macro & 0x7F),
            MscCommand::AllOff | MscCommand::Restore | MscCommand::Reset => {}
        }
        out.push(0xF7);
        out
    }
}

/// MSC cue fields carry ASCII digits and '.' only.
fn msc_ascii(field: &str) -> Vec<u8> {
    field
        .trim()
        .bytes()
        .filter(|b| b.is_ascii_digit() || *b == b'.')
        .collect()
}

/// Parse a hex SysEx string ("F0 41 10 … F7", separators optional).
///
/// Adds the `F0`/`F7` framing when missing.  Returns `None` when the text is
/// not hex, or a data byte has its top bit set (that would corrupt the stream).
pub fn parse_sysex_hex(text: &str) -> Option<Vec<u8>> {
    let digits: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',' && *c != ':')
        .collect();
    let digits = digits.replace("0x", "").replace("0X", "");
    if digits.is_empty() || !digits.len().is_multiple_of(2) {
        return None;
    }
    let mut bytes = Vec::with_capacity(digits.len() / 2 + 2);
    for i in (0..digits.len()).step_by(2) {
        bytes.push(u8::from_str_radix(digits.get(i..i + 2)?, 16).ok()?);
    }
    if bytes.first() != Some(&0xF0) {
        bytes.insert(0, 0xF0);
    }
    if bytes.last() != Some(&0xF7) {
        bytes.push(0xF7);
    }
    if bytes[1..bytes.len() - 1].iter().any(|b| *b > 0x7F) {
        return None;
    }
    Some(bytes)
}

// ---------------------------------------------------------------------------
// MIDI send helper (pub so midi_cmds can reuse it)
// ---------------------------------------------------------------------------

/// Open each required MIDI port, send the message, and close.
/// Port open/close is negligible latency for fire-and-forget MIDI events.
pub fn send_midi_messages(messages: &[MidiMessage]) {
    if messages.is_empty() {
        return;
    }
    let mut midi_out = match midir::MidiOutput::new("Cued") {
        Ok(m) => m,
        Err(e) => {
            log::warn!("MIDI: failed to create output: {e}");
            return;
        }
    };
    if !crate::engine::overrides::enabled(crate::engine::overrides::Channel::MidiOut) {
        log::warn!("MIDI Cue: not sent — MIDI output is overridden off");
        return;
    }
    for msg in messages {
        let ports = midi_out.ports();
        let port = ports
            .into_iter()
            .find(|p| midi_out.port_name(p).ok().as_deref() == Some(msg.port_name.as_str()));

        let alert_key = format!("midi:{}", msg.port_name);

        let Some(port) = port else {
            log::warn!("MIDI: port '{}' not found", msg.port_name);
            crate::health::set(crate::health::HealthAlert::new(
                &alert_key,
                crate::health::HealthLevel::Error,
                format!("MIDI port \"{}\" not found", msg.port_name),
            ));
            continue;
        };

        let bytes = msg.to_bytes();
        if bytes.is_empty() {
            log::warn!(
                "MIDI: message on '{}' has no valid bytes (bad SysEx hex?) — not sent",
                msg.port_name
            );
            continue;
        }

        match midi_out.connect(&port, "cued") {
            Ok(mut conn) => {
                if let Err(e) = conn.send(&bytes) {
                    log::warn!("MIDI send failed on '{}': {e}", msg.port_name);
                    crate::health::set(crate::health::HealthAlert::new(
                        &alert_key,
                        crate::health::HealthLevel::Error,
                        format!("MIDI send failed on \"{}\"", msg.port_name),
                    ));
                } else {
                    // The port is reachable again — drop any stale alert for it.
                    crate::health::clear(&alert_key);
                }
                midi_out = conn.close();
            }
            Err(e) => {
                log::warn!(
                    "MIDI: failed to connect to '{}': {:?}",
                    msg.port_name,
                    e.kind()
                );
                crate::health::set(crate::health::HealthAlert::new(
                    &alert_key,
                    crate::health::HealthLevel::Error,
                    format!("Cannot connect to MIDI port \"{}\"", msg.port_name),
                ));
                midi_out = e.into_inner();
            }
        }
    }
}

/// Lets a MIDI Cue stop or pause the threads sending its fades.
#[derive(Default)]
struct FadeControl {
    cancel: AtomicBool,
    paused: AtomicBool,
}

/// Send `msg`'s fade until it ends or is cancelled: one connection for the
/// whole fade, a message each time the value changes. A pause holds the
/// value; the end value is always the last message sent.
fn run_midi_fade(msg: MidiMessage, control: Arc<FadeControl>) {
    let Some(fade) = msg.active_fade().cloned() else {
        return;
    };
    let Ok(midi_out) = midir::MidiOutput::new("Cued") else {
        log::warn!("MIDI fade: failed to create output");
        return;
    };
    let port = midi_out
        .ports()
        .into_iter()
        .find(|p| midi_out.port_name(p).ok().as_deref() == Some(msg.port_name.as_str()));
    let Some(port) = port else {
        log::warn!("MIDI fade: port '{}' not found", msg.port_name);
        crate::health::set(crate::health::HealthAlert::new(
            format!("midi:{}", msg.port_name),
            crate::health::HealthLevel::Error,
            format!("MIDI port \"{}\" not found", msg.port_name),
        ));
        return;
    };
    let mut conn = match midi_out.connect(&port, "cued-fade") {
        Ok(c) => c,
        Err(e) => {
            log::warn!(
                "MIDI fade: can't connect to '{}': {:?}",
                msg.port_name,
                e.kind()
            );
            return;
        }
    };
    drive_fade(&msg, &fade, &control, |bytes| {
        if !crate::engine::overrides::enabled(crate::engine::overrides::Channel::MidiOut) {
            return false; // skipped, not sent: tried again on the next change
        }
        match conn.send(bytes) {
            Ok(()) => true,
            Err(e) => {
                log::warn!("MIDI fade send failed on '{}': {e}", msg.port_name);
                false
            }
        }
    });
    conn.close();
}

/// The fade loop: calls `send` with each new value's bytes (it returns
/// whether they went out) until the fade ends or is cancelled. A pause holds
/// the value; the end value is always the last one sent.
fn drive_fade(
    msg: &MidiMessage,
    fade: &MidiFade,
    control: &FadeControl,
    mut send: impl FnMut(&[u8]) -> bool,
) {
    let mut elapsed = Duration::ZERO;
    let mut last = Instant::now();
    let mut sent: Option<Vec<u8>> = None;
    loop {
        if control.cancel.load(Ordering::SeqCst) {
            return;
        }
        let now = Instant::now();
        if !control.paused.load(Ordering::SeqCst) {
            elapsed += now - last;
        }
        last = now;
        let t = fade.progress(elapsed);
        if let Some(m) = msg.faded(t) {
            let bytes = m.to_bytes();
            if sent.as_ref() != Some(&bytes) && send(&bytes) {
                sent = Some(bytes);
            }
        }
        if t >= 1.0 {
            return;
        }
        std::thread::sleep(MIDI_FADE_TICK);
    }
}

// ---------------------------------------------------------------------------
// MidiCue
// ---------------------------------------------------------------------------

pub struct MidiCue {
    id: CueId,
    name: String,
    number: Option<String>,
    notes: String,
    color: CueColor,
    state: CueState,
    continue_mode: ContinueMode,
    pre_wait: Duration,
    post_wait: Duration,
    started_at: Option<Instant>,
    is_disabled: bool,
    /// Time run before the last pause (fades).
    elapsed_before_pause: Duration,
    /// Shared with running fade threads: stop / pause them.
    fade_control: Option<Arc<FadeControl>>,
    /// The MIDI messages to send on GO.
    pub messages: Vec<MidiMessage>,
}

impl MidiCue {
    /// Longest fade among the messages (`None`: the cue is instant).
    fn fade_length(&self) -> Option<Duration> {
        self.messages
            .iter()
            .filter_map(MidiMessage::active_fade)
            .map(|f| Duration::from_millis(f.duration_ms))
            .max()
    }

    fn cancel_fades(&mut self) {
        if let Some(c) = self.fade_control.take() {
            c.cancel.store(true, Ordering::SeqCst);
        }
    }

    pub fn new() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: String::from("MIDI"),
            number: None,
            notes: String::new(),
            color: CueColor::White,
            state: CueState::Standby,
            continue_mode: ContinueMode::DoNotContinue,
            pre_wait: Duration::ZERO,
            post_wait: Duration::ZERO,
            started_at: None,
            is_disabled: false,
            elapsed_before_pause: Duration::ZERO,
            fade_control: None,
            messages: Vec::new(),
        }
    }
}

impl Default for MidiCue {
    fn default() -> Self {
        Self::new()
    }
}

impl Cue for MidiCue {
    fn id(&self) -> CueId {
        self.id
    }
    fn cue_type(&self) -> CueType {
        CueType::Midi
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

    fn load(&mut self, _context: &CueContext) -> Result<()> {
        Ok(())
    }

    fn go(&mut self, context: &CueContext) -> Result<()> {
        self.cancel_fades();
        self.state = CueState::Running;
        self.started_at = Some(Instant::now());
        self.elapsed_before_pause = Duration::ZERO;
        context.emit(CueEvent::ActionStarted { cue_id: self.id });

        let (fading, instant): (Vec<_>, Vec<_>) = self
            .messages
            .iter()
            .cloned()
            .partition(|m| m.active_fade().is_some());
        send_midi_messages(&instant);
        if fading.is_empty() {
            self.state = CueState::Completed;
            context.emit(CueEvent::ActionCompleted { cue_id: self.id });
            return Ok(());
        }
        // Runs for the fade; the event loop completes it at `duration()`.
        let control = Arc::new(FadeControl::default());
        let midi_out =
            crate::engine::overrides::enabled(crate::engine::overrides::Channel::MidiOut);
        if !midi_out {
            log::warn!("MIDI Cue: fades not sent — MIDI output is overridden off");
        }
        for msg in fading.into_iter().filter(|_| midi_out) {
            let c = Arc::clone(&control);
            std::thread::Builder::new()
                .name("cued-midi-fade".into())
                .spawn(move || run_midi_fade(msg, c))
                .ok();
        }
        self.fade_control = Some(control);
        Ok(())
    }

    fn stop(&mut self, context: &CueContext) -> Result<()> {
        // Stop holds the value a fade reached (as QLab).
        self.cancel_fades();
        self.state = CueState::Standby;
        self.started_at = None;
        self.elapsed_before_pause = Duration::ZERO;
        context.emit(CueEvent::Stopped { cue_id: self.id });
        Ok(())
    }

    fn pause(&mut self, _context: &CueContext) -> Result<()> {
        if self.state == CueState::Running {
            if let Some(t) = self.started_at.take() {
                self.elapsed_before_pause += t.elapsed();
            }
            if let Some(c) = &self.fade_control {
                c.paused.store(true, Ordering::SeqCst);
            }
            self.state = CueState::Paused;
        }
        Ok(())
    }
    fn resume(&mut self, _context: &CueContext) -> Result<()> {
        if self.state == CueState::Paused {
            self.started_at = Some(Instant::now());
            if let Some(c) = &self.fade_control {
                c.paused.store(false, Ordering::SeqCst);
            }
            self.state = CueState::Running;
        }
        Ok(())
    }

    fn hard_stop(&mut self, context: &CueContext) -> Result<()> {
        self.stop(context)
    }

    fn reset(&mut self) -> Result<()> {
        // A finished fade's thread ends by itself after its last value; only
        // drop the handle so it is not cancelled before sending it.
        self.fade_control = None;
        self.state = CueState::Standby;
        self.started_at = None;
        self.elapsed_before_pause = Duration::ZERO;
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

    fn duration(&self) -> Option<Duration> {
        self.fade_length()
    }

    fn elapsed(&self) -> Duration {
        self.elapsed_before_pause
            + self
                .started_at
                .map(|t| t.elapsed())
                .unwrap_or(Duration::ZERO)
    }

    fn action_elapsed(&self) -> Duration {
        self.elapsed()
    }

    fn continue_mode(&self) -> ContinueMode {
        self.continue_mode
    }
    fn set_continue_mode(&mut self, mode: ContinueMode) {
        self.continue_mode = mode;
    }

    fn validate(
        &self,
        ctx: &crate::cue::validation::ValidationContext,
    ) -> Vec<crate::cue::validation::CueIssue> {
        use crate::cue::validation::CueIssue;
        let mut issues = Vec::new();
        if self.messages.is_empty() {
            issues.push(CueIssue::warning("No MIDI messages"));
        }
        for msg in &self.messages {
            if msg.message_type == MidiMessageType::Sysex
                && parse_sysex_hex(&msg.sysex_hex).is_none()
            {
                issues.push(CueIssue::error(
                    "SysEx message is not valid hex (7-bit data bytes)",
                ));
            }
            if msg.port_name.is_empty() {
                issues.push(CueIssue::warning("MIDI port not configured"));
            } else if !ctx.midi_ports.iter().any(|p| p == &msg.port_name) {
                issues.push(CueIssue::error(format!(
                    "MIDI port not available: \"{}\"",
                    msg.port_name
                )));
            }
        }
        issues
    }

    fn serialize(&self) -> Value {
        json!({
            "type": "midi",
            "cue_type": "midi",
            "id": self.id,
            "number": self.number,
            "name": self.name,
            "notes": self.notes,
            "color": self.color,
            "pre_wait_ms": self.pre_wait.as_millis() as u64,
            "post_wait_ms": self.post_wait.as_millis() as u64,
            "continue_mode": self.continue_mode,
            "is_disabled": self.is_disabled,
            "messages": self.messages,
        })
    }
}

// ---------------------------------------------------------------------------
// Factory
// ---------------------------------------------------------------------------

pub struct MidiCueFactory;

impl CueFactory for MidiCueFactory {
    fn create(&self) -> Box<dyn Cue> {
        Box::new(MidiCue::new())
    }

    fn from_json(&self, value: Value) -> anyhow::Result<Box<dyn Cue>> {
        let mut cue = MidiCue::new();

        if let Some(s) = value.get("id").and_then(|v| v.as_str()) {
            cue.id = s.parse().unwrap_or_else(|_| Uuid::new_v4());
        }
        if let Some(s) = value.get("name").and_then(|v| v.as_str()) {
            cue.name = s.to_string();
        }
        if let Some(s) = value.get("number").and_then(|v| v.as_str()) {
            cue.number = Some(s.to_string());
        }
        if let Some(s) = value.get("notes").and_then(|v| v.as_str()) {
            cue.notes = s.to_string();
        }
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
        if let Some(Value::Array(arr)) = value.get("messages") {
            for item in arr {
                match serde_json::from_value::<MidiMessage>(item.clone()) {
                    Ok(msg) => cue.messages.push(msg),
                    Err(e) => log::warn!("MidiCue: skipping invalid message: {e}"),
                }
            }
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

    fn cc_fade(from: u8, to: i32, ms: u64) -> MidiMessage {
        let mut m = MidiMessage::voice("p".into(), MidiMessageType::ControlChange, 1, 7, from);
        m.fade = Some(MidiFade {
            duration_ms: ms,
            end_value: to,
            curve: Default::default(),
        });
        m
    }

    #[test]
    fn a_cc_fade_steps_from_its_value_to_the_end_value() {
        let m = cc_fade(0, 100, 1000);
        let at = |t: f32| m.faded(t).unwrap().to_bytes();
        assert_eq!(at(0.0), vec![0xB0, 7, 0]);
        assert_eq!(at(0.5), vec![0xB0, 7, 50]);
        assert_eq!(at(1.0), vec![0xB0, 7, 100]);
        // Fading down, and an end value out of range is clamped to 127.
        assert_eq!(cc_fade(90, 10, 1).faded(1.0).unwrap().data2, 10);
        assert_eq!(cc_fade(0, 500, 1).faded(1.0).unwrap().data2, 127);
    }

    #[test]
    fn pitch_bend_and_channel_pressure_fade_their_own_value() {
        let mut bend = MidiMessage::voice("p".into(), MidiMessageType::PitchBend, 1, 0, 0);
        bend.bend = -8192;
        bend.fade = cc_fade(0, 8191, 1000).fade;
        assert_eq!(bend.faded(1.0).unwrap().bend, 8191);
        assert!(
            bend.faded(0.5).unwrap().bend.abs() <= 1,
            "half way is the centre"
        );
        let mut cp = MidiMessage::voice("p".into(), MidiMessageType::ChannelPressure, 1, 20, 0);
        cp.fade = cc_fade(0, 120, 1000).fade;
        assert_eq!(cp.faded(1.0).unwrap().to_bytes(), vec![0xD0, 120]);
    }

    #[test]
    fn only_value_messages_fade() {
        let mut note = MidiMessage::voice("p".into(), MidiMessageType::NoteOn, 1, 60, 100);
        note.fade = cc_fade(0, 0, 1000).fade;
        assert!(note.active_fade().is_none() && note.faded(0.5).is_none());
        let mut cue = MidiCue::new();
        cue.messages = vec![note];
        assert_eq!(
            cue.duration(),
            None,
            "a note with a stray fade stays instant"
        );
        cue.messages.push(cc_fade(0, 127, 1500));
        cue.messages.push(cc_fade(0, 127, 4000));
        assert_eq!(cue.duration(), Some(Duration::from_millis(4000)));
    }

    #[test]
    fn the_fade_loop_sends_each_value_once_and_ends_on_the_end_value() {
        let m = cc_fade(0, 5, 100);
        let fade = m.fade.clone().unwrap();
        let mut got = Vec::new();
        drive_fade(&m, &fade, &FadeControl::default(), |b| {
            got.push(b[2]);
            true
        });
        assert_eq!(got.first(), Some(&0));
        assert_eq!(got.last(), Some(&5));
        assert!(
            got.windows(2).all(|w| w[0] < w[1]),
            "one message per change: {got:?}"
        );
    }

    #[test]
    fn a_cancelled_fade_stops_where_it_was() {
        let m = cc_fade(0, 127, 60_000);
        let fade = m.fade.clone().unwrap();
        let control = FadeControl::default();
        let mut n = 0;
        drive_fade(&m, &fade, &control, |_| {
            n += 1;
            control.cancel.store(true, Ordering::SeqCst);
            true
        });
        assert_eq!(n, 1, "only the start value went out");
    }

    #[test]
    fn fade_progress_and_s_curve() {
        let mut f = cc_fade(0, 127, 2000).fade.unwrap();
        assert_eq!(f.progress(Duration::from_millis(1000)), 0.5);
        assert_eq!(f.progress(Duration::from_secs(9)), 1.0);
        f.curve = super::super::osc_types::NetFadeCurve::SCurve;
        assert!(f.progress(Duration::from_millis(500)) < 0.25);
        f.duration_ms = 0;
        assert_eq!(f.progress(Duration::ZERO), 1.0);
    }

    #[test]
    fn fades_save_and_old_messages_load() {
        let m = cc_fade(3, 90, 2500);
        let json = serde_json::to_value(&m).unwrap();
        let back: MidiMessage = serde_json::from_value(json).unwrap();
        assert_eq!(back.fade, m.fade);
        // Saved before fades existed: no field, no fade.
        let plain = serde_json::to_value(MidiMessage::voice(
            "p".into(),
            MidiMessageType::ControlChange,
            1,
            7,
            3,
        ))
        .unwrap();
        assert!(plain.get("fade").is_none());
        let old: MidiMessage = serde_json::from_value(plain).unwrap();
        assert!(old.fade.is_none());
    }

    #[test]
    fn note_on_bytes() {
        let msg = MidiMessage::voice(String::new(), MidiMessageType::NoteOn, 1, 60, 127);
        assert_eq!(msg.to_bytes(), vec![0x90, 60, 127]);
    }

    #[test]
    fn note_on_channel_16() {
        let msg = MidiMessage::voice(String::new(), MidiMessageType::NoteOn, 16, 60, 64);
        assert_eq!(msg.to_bytes(), vec![0x9F, 60, 64]);
    }

    #[test]
    fn program_change_two_bytes() {
        let msg = MidiMessage::voice(String::new(), MidiMessageType::ProgramChange, 1, 5, 0);
        assert_eq!(msg.to_bytes(), vec![0xC0, 5]);
    }

    #[test]
    fn control_change_bytes() {
        let msg = MidiMessage::voice(String::new(), MidiMessageType::ControlChange, 3, 7, 100);
        assert_eq!(msg.to_bytes(), vec![0xB2, 7, 100]);
    }

    #[test]
    fn validate_flags_absent_and_unconfigured_ports() {
        use crate::cue::validation::{Severity, ValidationContext};
        use std::collections::HashSet;
        let ctx = ValidationContext {
            all_cue_ids: HashSet::new(),
            fixture_ids: HashSet::new(),
            fixture_group_ids: HashSet::new(),
            osc_patch_ids: HashSet::new(),
            output_patch_ids: HashSet::new(),
            midi_ports: vec!["Real Port".to_string()],
            video_output_ids: Default::default(),
            visual_cue_ids: Default::default(),
        };

        let mut cue = MidiCue::new();
        // A port that is not present on this machine → an error.
        cue.messages.push(MidiMessage::voice(
            "Ghost Port".to_string(),
            MidiMessageType::NoteOn,
            1,
            60,
            100,
        ));
        let issues = cue.validate(&ctx);
        assert!(issues.iter().any(|i| i.severity == Severity::Error));

        // A present port → no issue.
        cue.messages = vec![MidiMessage::voice(
            "Real Port".to_string(),
            MidiMessageType::NoteOn,
            1,
            60,
            100,
        )];
        assert!(cue.validate(&ctx).is_empty());
    }

    #[test]
    fn serialize_roundtrip() {
        let factory = MidiCueFactory;
        let mut cue = MidiCue::new();
        cue.set_name("My MIDI".to_string());
        cue.messages.push(MidiMessage::voice(
            "Test Port".to_string(),
            MidiMessageType::NoteOn,
            1,
            60,
            100,
        ));

        let json = cue.serialize();
        assert_eq!(json["name"], "My MIDI");
        assert_eq!(json["messages"].as_array().unwrap().len(), 1);

        let rebuilt = factory.from_json(json).unwrap();
        assert_eq!(rebuilt.name(), "My MIDI");
        assert_eq!(rebuilt.cue_type(), CueType::Midi);
    }

    #[test]
    fn pitch_bend_is_14_bit_lsb_first() {
        let mut msg = MidiMessage::voice(String::new(), MidiMessageType::PitchBend, 1, 0, 0);
        assert_eq!(msg.to_bytes(), vec![0xE0, 0x00, 0x40], "centre");
        msg.bend = 8191;
        assert_eq!(msg.to_bytes(), vec![0xE0, 0x7F, 0x7F]);
        msg.bend = -8192;
        assert_eq!(msg.to_bytes(), vec![0xE0, 0x00, 0x00]);
    }

    #[test]
    fn pressure_messages() {
        let msg = MidiMessage::voice(String::new(), MidiMessageType::KeyPressure, 2, 60, 90);
        assert_eq!(msg.to_bytes(), vec![0xA1, 60, 90]);
        let msg = MidiMessage::voice(String::new(), MidiMessageType::ChannelPressure, 2, 90, 0);
        assert_eq!(msg.to_bytes(), vec![0xD1, 90]);
    }

    #[test]
    fn msc_go_with_q_number_and_list() {
        let mut msg = MidiMessage::voice(String::new(), MidiMessageType::Msc, 1, 0, 0);
        msg.msc_device_id = 1;
        msg.msc_command_format = 0x01;
        msg.msc_q_number = "12.5".into();
        msg.msc_q_list = "2".into();
        assert_eq!(
            msg.to_bytes(),
            vec![0xF0, 0x7F, 0x01, 0x02, 0x01, 0x01, b'1', b'2', b'.', b'5', 0x00, b'2', 0xF7]
        );
    }

    #[test]
    fn msc_go_without_cue_and_all_off() {
        let mut msg = MidiMessage::voice(String::new(), MidiMessageType::Msc, 1, 0, 0);
        assert_eq!(
            msg.to_bytes(),
            vec![0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x01, 0xF7]
        );
        msg.msc_command = MscCommand::AllOff;
        assert_eq!(
            msg.to_bytes(),
            vec![0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x08, 0xF7]
        );
    }

    #[test]
    fn msc_set_and_fire() {
        let mut msg = MidiMessage::voice(String::new(), MidiMessageType::Msc, 1, 0, 0);
        msg.msc_command = MscCommand::Set;
        msg.msc_control = 200;
        msg.msc_value = 1000;
        assert_eq!(
            msg.to_bytes(),
            vec![0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x06, 72, 1, 104, 7, 0xF7]
        );
        msg.msc_command = MscCommand::Fire;
        msg.msc_macro = 9;
        assert_eq!(
            msg.to_bytes(),
            vec![0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x07, 9, 0xF7]
        );
    }

    #[test]
    fn sysex_hex_parsing() {
        assert_eq!(
            parse_sysex_hex("F0 41 10 F7"),
            Some(vec![0xF0, 0x41, 0x10, 0xF7])
        );
        assert_eq!(
            parse_sysex_hex("41,10"),
            Some(vec![0xF0, 0x41, 0x10, 0xF7]),
            "framing added"
        );
        assert_eq!(parse_sysex_hex("F0 41 9"), None, "odd digit count");
        assert_eq!(parse_sysex_hex("F0 80 F7"), None, "8-bit data byte");
        assert_eq!(parse_sysex_hex("zz"), None);
        let mut msg = MidiMessage::voice(String::new(), MidiMessageType::Sysex, 1, 0, 0);
        msg.sysex_hex = "nonsense".into();
        assert!(msg.to_bytes().is_empty(), "bad hex sends nothing");
    }

    #[test]
    fn old_messages_without_new_fields_still_load() {
        let msg: MidiMessage = serde_json::from_value(json!({
            "port_name": "P", "message_type": "note_on", "channel": 1, "data1": 60, "data2": 1
        }))
        .unwrap();
        assert_eq!(msg.msc_device_id, 0x7F);
        assert_eq!(msg.to_bytes(), vec![0x90, 60, 1]);
    }

    #[test]
    fn cue_type_is_midi() {
        assert_eq!(MidiCue::new().cue_type(), CueType::Midi);
    }
}
