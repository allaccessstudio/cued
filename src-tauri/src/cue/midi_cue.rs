//! [`MidiCue`] — sends one or more MIDI messages when triggered.
//!
//! All messages are dispatched synchronously at GO.  The cue completes
//! instantly.  Supported message types: Note On, Note Off, Control Change,
//! Program Change, Key (poly) Pressure, Channel Pressure, Pitch Bend,
//! MIDI Show Control (MSC) and raw System Exclusive.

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
}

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
        }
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
    /// The MIDI messages to send on GO.
    pub messages: Vec<MidiMessage>,
}

impl MidiCue {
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
        self.state = CueState::Running;
        self.started_at = Some(Instant::now());
        context.emit(CueEvent::ActionStarted { cue_id: self.id });

        send_midi_messages(&self.messages);

        self.state = CueState::Completed;
        context.emit(CueEvent::ActionCompleted { cue_id: self.id });
        Ok(())
    }

    fn stop(&mut self, context: &CueContext) -> Result<()> {
        self.state = CueState::Standby;
        self.started_at = None;
        context.emit(CueEvent::Stopped { cue_id: self.id });
        Ok(())
    }

    fn pause(&mut self, _context: &CueContext) -> Result<()> {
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

    fn duration(&self) -> Option<Duration> {
        None
    }

    fn elapsed(&self) -> Duration {
        self.started_at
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
