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
    /// OSC only: ramp the numeric arguments from `args` to `fade.end_args`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade: Option<NetFade>,
}

/// A network fade (QLab "fade" OSC message): the numeric arguments move from
/// their start values to `end_args` over `duration_ms`, sent `rate_hz` times a
/// second. Non-numeric arguments keep their start value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetFade {
    /// Fade length in milliseconds.
    pub duration_ms: u64,
    /// Messages per second (1–60, default 30).
    #[serde(default = "default_rate")]
    pub rate_hz: u32,
    /// Target values, matched to `args` by position.
    #[serde(default)]
    pub end_args: Vec<OscArg>,
    /// Shape of the ramp.
    #[serde(default)]
    pub curve: NetFadeCurve,
    /// 2D path (QLab 5.4): two of the numeric arguments follow a drawn path
    /// instead of ramping straight to `end_args`. The others still ramp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<NetPath>,
}

/// A 2D Network fade: arguments `x_arg` and `y_arg` move along `points` at
/// constant speed — the first point is where they start, the last where they
/// end. With `loop_path` (QLab 5.6) the pass repeats until the cue is
/// stopped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetPath {
    /// `[x, y]` points, start first, in the arguments' own units.
    pub points: Vec<[f32; 2]>,
    /// Catmull-Rom spline through the points (`false` = straight segments).
    #[serde(default)]
    pub smooth: bool,
    /// Repeat the pass until stopped.
    #[serde(default)]
    pub loop_path: bool,
    /// Index of the argument driven by the horizontal axis.
    #[serde(default)]
    pub x_arg: usize,
    /// Index of the argument driven by the vertical axis.
    #[serde(default = "default_y_arg")]
    pub y_arg: usize,
    /// The range the Inspector draws the path over: `[x_min, x_max, y_min,
    /// y_max]`. Only for editing; playback ignores it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<[f32; 4]>,
}

fn default_y_arg() -> usize {
    1
}

fn default_rate() -> u32 {
    30
}

/// Shape of a network fade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NetFadeCurve {
    #[default]
    Linear,
    /// Slow at both ends (smoothstep).
    SCurve,
}

impl NetFade {
    /// A looping 2D path: runs until the cue is stopped.
    pub fn loops(&self) -> bool {
        self.path
            .as_ref()
            .is_some_and(|p| p.loop_path && p.points.len() > 1)
    }

    /// Fade position 0–1 after `elapsed_ms`. A looping path wraps (and never
    /// reports 1.0, which means "finished").
    pub fn pass_progress(&self, elapsed_ms: u64) -> f32 {
        if self.loops() && self.duration_ms > 0 {
            let t = (elapsed_ms % self.duration_ms) as f32 / self.duration_ms as f32;
            return match self.curve {
                NetFadeCurve::Linear => t,
                NetFadeCurve::SCurve => t * t * (3.0 - 2.0 * t),
            };
        }
        self.progress(elapsed_ms)
    }

    /// Fade position 0–1 after `elapsed_ms`, shaped by the curve.
    pub fn progress(&self, elapsed_ms: u64) -> f32 {
        let t = if self.duration_ms == 0 {
            1.0
        } else {
            (elapsed_ms as f64 / self.duration_ms as f64).clamp(0.0, 1.0) as f32
        };
        match self.curve {
            NetFadeCurve::Linear => t,
            NetFadeCurve::SCurve => t * t * (3.0 - 2.0 * t),
        }
    }

    /// Interval between messages.
    pub fn interval(&self) -> std::time::Duration {
        std::time::Duration::from_millis(1000 / u64::from(self.rate_hz.clamp(1, 60)))
    }
}

/// The arguments at fade position `t` (0–1). Int and Float pairs are
/// interpolated (Int rounds); anything else holds its start value until the
/// end, where the end value (if given) is sent.
pub fn fade_args(start: &[OscArg], end: &[OscArg], t: f32) -> Vec<OscArg> {
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    start
        .iter()
        .enumerate()
        .map(|(i, a)| match (a, end.get(i)) {
            (OscArg::Float(x), Some(OscArg::Float(y))) => OscArg::Float(lerp(*x, *y)),
            (OscArg::Float(x), Some(OscArg::Int(y))) => OscArg::Float(lerp(*x, *y as f32)),
            (OscArg::Int(x), Some(OscArg::Int(y))) => {
                OscArg::Int(lerp(*x as f32, *y as f32).round() as i32)
            }
            (OscArg::Int(x), Some(OscArg::Float(y))) => OscArg::Float(lerp(*x as f32, *y)),
            (_, Some(e)) if t >= 1.0 => e.clone(),
            _ => a.clone(),
        })
        .collect()
}

/// `fade_args`, then put the path's point at `t` into the path's two
/// arguments (as floats, or rounded for ints). `path` is the compiled
/// `NetPath::points`.
pub fn fade_args_path(
    start: &[OscArg],
    end: &[OscArg],
    t: f32,
    net_path: &NetPath,
    path: &crate::engine::output_engine::PlainPath,
) -> Vec<OscArg> {
    let mut out = fade_args(start, end, t);
    let p = path.at(t as f64);
    for (idx, v) in [(net_path.x_arg, p[0]), (net_path.y_arg, p[1])] {
        if let Some(slot) = out.get_mut(idx) {
            *slot = match slot {
                OscArg::Int(_) => OscArg::Int(v.round() as i32),
                _ => OscArg::Float(v as f32),
            };
        }
    }
    out
}

#[cfg(test)]
mod path_fade_tests {
    use super::*;
    use crate::engine::output_engine::PlainPath;

    fn path(loop_path: bool) -> NetPath {
        NetPath {
            points: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]],
            smooth: false,
            loop_path,
            x_arg: 0,
            y_arg: 1,
            view: None,
        }
    }

    #[test]
    fn two_arguments_follow_the_path_the_rest_ramp() {
        let np = path(false);
        let compiled = PlainPath::new(
            &np.points
                .iter()
                .map(|p| [p[0] as f64, p[1] as f64])
                .collect::<Vec<_>>(),
            false,
        );
        let start = [OscArg::Float(99.0), OscArg::Int(99), OscArg::Float(0.0)];
        let end = [OscArg::Float(0.0), OscArg::Int(0), OscArg::Float(1.0)];
        let mid = fade_args_path(&start, &end, 0.5, &np, &compiled);
        assert_eq!(
            mid,
            vec![OscArg::Float(10.0), OscArg::Int(0), OscArg::Float(0.5)]
        );
        let last = fade_args_path(&start, &end, 1.0, &np, &compiled);
        assert_eq!(&last[..2], &[OscArg::Float(10.0), OscArg::Int(10)]);
    }

    #[test]
    fn a_looping_path_wraps_and_never_finishes() {
        let f = NetFade {
            duration_ms: 1000,
            rate_hz: 30,
            end_args: vec![],
            curve: NetFadeCurve::Linear,
            path: Some(path(true)),
        };
        assert!(f.loops());
        assert!((f.pass_progress(1250) - 0.25).abs() < 1e-6);
        assert!(f.pass_progress(3000) < 1.0);
        let once = NetFade {
            path: Some(path(false)),
            ..f.clone()
        };
        assert!(!once.loops());
        assert_eq!(once.pass_progress(3000), 1.0);
    }

    #[test]
    fn old_saved_fades_still_load() {
        let f: NetFade = serde_json::from_str(r#"{"duration_ms":500,"end_args":[]}"#).unwrap();
        assert!(f.path.is_none());
    }
}

#[cfg(test)]
mod fade_tests {
    use super::*;

    #[test]
    fn interpolates_numbers_and_holds_the_rest() {
        let start = [OscArg::Float(0.0), OscArg::Int(0), OscArg::Str("a".into())];
        let end = [OscArg::Float(1.0), OscArg::Int(10), OscArg::Str("b".into())];
        assert_eq!(
            fade_args(&start, &end, 0.25),
            vec![OscArg::Float(0.25), OscArg::Int(3), OscArg::Str("a".into())]
        );
        assert_eq!(fade_args(&start, &end, 1.0), end.to_vec());
        // Missing end values keep the start value.
        assert_eq!(fade_args(&start, &[], 0.5), start.to_vec());
    }

    #[test]
    fn curves_and_rate() {
        let mut f = NetFade {
            duration_ms: 1000,
            rate_hz: 30,
            end_args: vec![],
            curve: NetFadeCurve::Linear,
            path: None,
        };
        assert_eq!(f.progress(500), 0.5);
        assert_eq!(f.progress(5000), 1.0);
        f.curve = NetFadeCurve::SCurve;
        assert!(f.progress(250) < 0.25 && (f.progress(500) - 0.5).abs() < 1e-6);
        f.rate_hz = 0;
        assert_eq!(f.interval().as_millis(), 1000);
        let zero = NetFade {
            duration_ms: 0,
            ..f
        };
        assert_eq!(zero.progress(0), 1.0);
    }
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

impl OscMessage {
    /// Short description for the cue list: the OSC address, or the payload
    /// for raw / PJLink messages.
    pub fn short_label(&self) -> String {
        let kind = match self.kind {
            NetMessageKind::Osc => return self.address.clone(),
            NetMessageKind::UdpText | NetMessageKind::UdpHex => "UDP",
            NetMessageKind::TcpText | NetMessageKind::TcpHex => "TCP",
            NetMessageKind::Pjlink => "PJLink",
        };
        let payload: String = self.payload.chars().take(40).collect();
        format!("{kind} {}", payload.trim())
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
