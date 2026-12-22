//! Outgoing network messages, logged (QLab 5.5 "log all OSC output"): every
//! message a Network cue sends goes to the log file and to the OSC Monitor,
//! marked as outgoing, so a show can be checked against what a console got.

use std::sync::OnceLock;
use tauri::Emitter;

static APP: OnceLock<tauri::AppHandle> = OnceLock::new();

/// Called once at startup.
pub fn install(app: tauri::AppHandle) {
    let _ = APP.set(app);
}

/// The Monitor/log line for one sent message.
pub fn describe(msg: &crate::cue::osc_types::OscMessage) -> (String, Vec<String>) {
    use crate::cue::osc_types::{NetMessageKind, OscArg};
    if msg.kind != NetMessageKind::Osc {
        return (msg.short_label(), Vec::new());
    }
    let args = msg
        .args
        .iter()
        .map(|a| match a {
            OscArg::Int(i) => i.to_string(),
            OscArg::Float(f) => format!("{f}"),
            OscArg::Str(s) => format!("\"{s}\""),
            OscArg::Bool(b) => b.to_string(),
        })
        .collect();
    (msg.address.clone(), args)
}

/// Record a message sent to `target` ("host:port").
pub fn sent(target: &str, msg: &crate::cue::osc_types::OscMessage) {
    let (addr, args) = describe(msg);
    log::info!("[net out] {target} {addr} {}", args.join(" "));
    if let Some(app) = APP.get() {
        let _ = app.emit(
            "osc-debug",
            serde_json::json!({ "addr": addr, "args": args, "matched": true, "out": true, "target": target }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cue::osc_types::{NetMessageKind, OscArg, OscMessage};

    #[test]
    fn osc_and_raw_messages_read_back_as_sent() {
        let m = OscMessage {
            address: "/eos/cue/1/fire".into(),
            args: vec![
                OscArg::Int(3),
                OscArg::Float(0.5),
                OscArg::Str("x".into()),
                OscArg::Bool(true),
            ],
            ..Default::default()
        };
        assert_eq!(
            describe(&m),
            (
                "/eos/cue/1/fire".to_string(),
                vec!["3".into(), "0.5".into(), "\"x\"".into(), "true".into()]
            )
        );
        let raw = OscMessage {
            kind: NetMessageKind::UdpText,
            payload: "GO\r".into(),
            ..Default::default()
        };
        assert_eq!(describe(&raw).0, "UDP GO");
    }
}
