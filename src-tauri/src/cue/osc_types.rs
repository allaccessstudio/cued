//! OSC argument and message types used by [`super::osc_cue::OscCue`].

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A single OSC argument value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum OscArg {
    Int(i32),
    Float(f32),
    Str(String),
    Bool(bool),
}

/// What a Network-cue message puts on the wire (QLab: OSC / UDP / hex).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NetMessageKind {
    /// An OSC message built from `address` + `args`.
    #[default]
    Osc,
    /// Raw UDP text from `payload`, with `\n` `\r` `\t` `\\` `\xHH` escapes
    /// (projectors, media servers and consoles with text protocols).
    UdpText,
    /// Raw UDP bytes from `payload` written as hex ("0D 0A", "0x7F,…").
    UdpHex,
    /// Text from `payload` (same escapes as UDP text) over a TCP connection to
    /// the patch — for devices that only listen on TCP (many matrices,
    /// displays, media servers).
    TcpText,
    /// Hex bytes from `payload` over TCP.
    TcpHex,
    /// PJLink projector command from `payload` (e.g. `POWR 1`), sent over TCP
    /// 4352 to the patch's address, authenticated with `password` if set.
    Pjlink,
}

/// One message to send on GO — targets a named patch. An OSC message by
/// default; `kind` turns it into a raw UDP datagram.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OscMessage {
    /// ID of the [`crate::engine::osc_patch::OscPatch`] to send to.
    pub patch_id: Uuid,
    /// OSC address string, e.g. `"/my/device/volume"`.
    pub address: String,
    /// Arguments to include in the message.
    pub args: Vec<OscArg>,
    /// OSC (default) or raw UDP text / hex.
    #[serde(default)]
    pub kind: NetMessageKind,
    /// Raw UDP payload (text or hex, per `kind`) or PJLink command; unused
    /// for OSC.
    #[serde(default)]
    pub payload: String,
    /// PJLink password (empty = none). Stored in the show file.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub password: String,
}

/// Errors building a message's datagram.
#[derive(Debug, thiserror::Error)]
pub enum NetMessageError {
    #[error("OSC encode failed: {0}")]
    Osc(String),
    #[error("invalid hex payload")]
    Hex,
    #[error("empty payload")]
    Empty,
}

impl OscMessage {
    /// `true` for kinds sent over a TCP connection rather than UDP.
    pub fn is_tcp(&self) -> bool {
        matches!(self.kind, NetMessageKind::TcpText | NetMessageKind::TcpHex)
    }

    /// The datagram this message sends.
    pub fn to_bytes(&self) -> Result<Vec<u8>, NetMessageError> {
        match self.kind {
            NetMessageKind::Osc => {
                let packet = rosc::OscPacket::Message(rosc::OscMessage {
                    addr: self.address.clone(),
                    args: self.args.iter().map(OscArg::to_rosc).collect(),
                });
                rosc::encoder::encode(&packet).map_err(|e| NetMessageError::Osc(e.to_string()))
            }
            NetMessageKind::UdpText | NetMessageKind::TcpText => {
                let bytes = unescape_text(&self.payload);
                if bytes.is_empty() {
                    Err(NetMessageError::Empty)
                } else {
                    Ok(bytes)
                }
            }
            NetMessageKind::UdpHex | NetMessageKind::TcpHex => parse_hex(&self.payload),
            // TCP request/reply, not a datagram: sent by `engine::pjlink`.
            NetMessageKind::Pjlink => {
                if self.payload.trim().is_empty() {
                    Err(NetMessageError::Empty)
                } else {
                    Ok(crate::engine::pjlink::normalise_command(&self.payload).into_bytes())
                }
            }
        }
    }
}

impl OscArg {
    /// The `rosc` value for this argument.
    pub fn to_rosc(&self) -> rosc::OscType {
        match self {
            OscArg::Int(i) => rosc::OscType::Int(*i),
            OscArg::Float(f) => rosc::OscType::Float(*f),
            OscArg::Str(s) => rosc::OscType::String(s.clone()),
            OscArg::Bool(b) => rosc::OscType::Bool(*b),
        }
    }
}

/// `\n` `\r` `\t` `\0` `\\` and `\xHH` → bytes; anything else is literal UTF-8.
pub fn unescape_text(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            continue;
        }
        match chars.next() {
            Some('n') => out.push(b'\n'),
            Some('r') => out.push(b'\r'),
            Some('t') => out.push(b'\t'),
            Some('0') => out.push(0),
            Some('\\') => out.push(b'\\'),
            Some('x') => {
                let hex: String = chars.clone().take(2).collect();
                match u8::from_str_radix(&hex, 16) {
                    Ok(b) if hex.len() == 2 => {
                        out.push(b);
                        chars.next();
                        chars.next();
                    }
                    _ => out.extend_from_slice(b"\\x"),
                }
            }
            Some(other) => {
                out.push(b'\\');
                let mut buf = [0u8; 4];
                out.extend_from_slice(other.encode_utf8(&mut buf).as_bytes());
            }
            None => out.push(b'\\'),
        }
    }
    out
}

/// "0D 0A", "0x0d,0x0a", "0d0a" → bytes.
pub fn parse_hex(text: &str) -> Result<Vec<u8>, NetMessageError> {
    let digits: String = text
        .replace("0x", "")
        .replace("0X", "")
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',' && *c != ':')
        .collect();
    if digits.is_empty() {
        return Err(NetMessageError::Empty);
    }
    if !digits.len().is_multiple_of(2) || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(NetMessageError::Hex);
    }
    (0..digits.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&digits[i..i + 2], 16).map_err(|_| NetMessageError::Hex))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc_arg_int_roundtrip() {
        let arg = OscArg::Int(42);
        let json = serde_json::to_string(&arg).unwrap();
        let back: OscArg = serde_json::from_str(&json).unwrap();
        assert_eq!(back, OscArg::Int(42));
    }

    #[test]
    fn osc_arg_float_roundtrip() {
        let arg = OscArg::Float(2.5);
        let json = serde_json::to_string(&arg).unwrap();
        let back: OscArg = serde_json::from_str(&json).unwrap();
        assert!(matches!(back, OscArg::Float(f) if (f - 2.5).abs() < 1e-5));
    }

    #[test]
    fn osc_arg_str_roundtrip() {
        let arg = OscArg::Str("hello".to_string());
        let json = serde_json::to_string(&arg).unwrap();
        let back: OscArg = serde_json::from_str(&json).unwrap();
        assert_eq!(back, OscArg::Str("hello".to_string()));
    }

    #[test]
    fn osc_arg_bool_roundtrip() {
        let arg = OscArg::Bool(true);
        let json = serde_json::to_string(&arg).unwrap();
        let back: OscArg = serde_json::from_str(&json).unwrap();
        assert_eq!(back, OscArg::Bool(true));
    }

    #[test]
    fn osc_message_roundtrip() {
        let msg = OscMessage {
            patch_id: Uuid::nil(),
            address: "/test/addr".to_string(),
            args: vec![
                OscArg::Int(1),
                OscArg::Float(2.0),
                OscArg::Str("x".into()),
                OscArg::Bool(false),
            ],
            ..Default::default()
        };
        let json = serde_json::to_string(&msg).unwrap();
        let back: OscMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(back.address, "/test/addr");
        assert_eq!(back.args.len(), 4);
    }

    #[test]
    fn old_messages_default_to_osc() {
        let back: OscMessage = serde_json::from_str(
            r#"{"patch_id":"00000000-0000-0000-0000-000000000000","address":"/a","args":[]}"#,
        )
        .unwrap();
        assert_eq!(back.kind, NetMessageKind::Osc);
        assert!(back.to_bytes().unwrap().starts_with(b"/a"));
    }

    #[test]
    fn udp_text_unescapes() {
        let msg = OscMessage {
            kind: NetMessageKind::UdpText,
            payload: r"PWR ON\r\x41\q".into(),
            ..Default::default()
        };
        assert_eq!(msg.to_bytes().unwrap(), b"PWR ON\rA\\q".to_vec());
        let empty = OscMessage {
            kind: NetMessageKind::UdpText,
            ..Default::default()
        };
        assert!(empty.to_bytes().is_err());
    }

    #[test]
    fn udp_hex_parses() {
        let msg = OscMessage {
            kind: NetMessageKind::UdpHex,
            payload: "0x0D, 0A ff".into(),
            ..Default::default()
        };
        assert_eq!(msg.to_bytes().unwrap(), vec![0x0D, 0x0A, 0xFF]);
        let bad = OscMessage {
            kind: NetMessageKind::UdpHex,
            payload: "0D 0".into(),
            ..Default::default()
        };
        assert!(bad.to_bytes().is_err());
    }
}
