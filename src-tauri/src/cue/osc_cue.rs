//! [`OscCue`] — sends one or more OSC messages when triggered.
//!
//! All messages are sent simultaneously at GO over UDP.  The cue completes
//! instantly (duration = `None`), emitting `ActionStarted` + `ActionCompleted`
//! synchronously inside `go()`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    context::{CueContext, CueEvent},
    osc_types::OscMessage,
    traits::{Cue, CueFactory},
    types::{ContinueMode, CueColor, CueId, CueState, CueType},
};

/// A cue that sends one or more OSC messages on GO.
pub struct OscCue {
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
    /// Time accumulated before the last pause (network fades).
    elapsed_before_pause: Duration,
    /// Shared with running fade threads: stop / pause them.
    fade_control: Option<Arc<FadeControl>>,
    /// The messages to send on GO.
    pub messages: Vec<OscMessage>,
}

/// Lets the cue stop or pause the threads sending its network fades.
#[derive(Default)]
struct FadeControl {
    cancel: AtomicBool,
    paused: AtomicBool,
}

impl OscCue {
    /// The messages' network fades.
    fn fades(&self) -> impl Iterator<Item = &super::osc_types::NetFade> {
        self.messages
            .iter()
            .filter(|m| m.kind == super::osc_types::NetMessageKind::Osc)
            .filter_map(|m| m.fade.as_ref())
    }

    /// Whether any message fades (the cue then runs instead of completing at once).
    fn has_fades(&self) -> bool {
        self.fades().next().is_some()
    }

    /// Longest network fade among the messages (`None` = an instant cue, or
    /// one with a looping path, which runs until it is stopped).
    fn fade_length(&self) -> Option<Duration> {
        if self.fades().any(|f| f.loops()) {
            return None;
        }
        self.fades()
            .map(|f| Duration::from_millis(f.duration_ms))
            .max()
    }

    fn cancel_fades(&mut self) {
        if let Some(c) = self.fade_control.take() {
            c.cancel.store(true, Ordering::SeqCst);
        }
    }
}

/// Send `msg`'s fade to `target` until done or cancelled. Pauses hold the
/// current value; the exact end value is always the last message sent.
fn run_fade(target: String, msg: OscMessage, control: Arc<FadeControl>) {
    let Some(fade) = msg.fade.clone() else { return };
    let Ok(socket) = crate::engine::net_interface::udp_send_socket() else {
        return;
    };
    // A 2D path is compiled once; the loop only samples it.
    let path = fade
        .path
        .as_ref()
        .filter(|p| !p.points.is_empty())
        .map(|p| {
            let pts: Vec<[f64; 2]> = p
                .points
                .iter()
                .map(|q| [q[0] as f64, q[1] as f64])
                .collect();
            (
                p,
                crate::engine::output_engine::PlainPath::new(&pts, p.smooth),
            )
        });
    let mut elapsed = Duration::ZERO;
    let mut last = Instant::now();
    let mut logged_start = false;
    loop {
        if control.cancel.load(Ordering::SeqCst) {
            return;
        }
        let now = Instant::now();
        if !control.paused.load(Ordering::SeqCst) {
            elapsed += now - last;
        }
        last = now;
        let t = fade.pass_progress(elapsed.as_millis() as u64);
        let mut m = msg.clone();
        m.args = match &path {
            Some((np, compiled)) => {
                super::osc_types::fade_args_path(&msg.args, &fade.end_args, t, np, compiled)
            }
            None => super::osc_types::fade_args(&msg.args, &fade.end_args, t),
        };
        let allowed =
            crate::engine::overrides::enabled(crate::engine::overrides::Channel::NetworkOut);
        if allowed && (!control.paused.load(Ordering::SeqCst) || t == 0.0) {
            if let Ok(bytes) = m.to_bytes() {
                // The log gets the fade's first and last values, not every frame.
                let first = !logged_start;
                if socket.send_to(&bytes, &target).is_ok() && (first || t >= 1.0) {
                    crate::engine::net_log::sent(&target, &m);
                    logged_start = true;
                }
            }
        }
        if t >= 1.0 {
            return;
        }
        std::thread::sleep(fade.interval());
    }
}

impl OscCue {
    /// Create a new OSC cue with a fresh UUID and no messages.
    pub fn new() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: String::from("OSC"),
            number: None,
            notes: String::new(),
            color: CueColor::Cyan,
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

impl Default for OscCue {
    fn default() -> Self {
        Self::new()
    }
}

impl Cue for OscCue {
    fn net_targets(&self) -> Vec<(uuid::Uuid, String)> {
        self.messages
            .iter()
            .map(|m| (m.patch_id, m.short_label()))
            .collect()
    }

    fn id(&self) -> CueId {
        self.id
    }
    fn cue_type(&self) -> CueType {
        CueType::Osc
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
        let control = Arc::new(FadeControl::default());

        let network_out =
            crate::engine::overrides::enabled(crate::engine::overrides::Channel::NetworkOut);
        if !network_out {
            log::warn!(
                "Network Cue {}: not sent — Network output is overridden off",
                self.id
            );
        }
        for msg in self.messages.iter().filter(|_| network_out) {
            if let Some(patch) = context.resolve_osc_patch(msg.patch_id) {
                if msg.kind == super::osc_types::NetMessageKind::Osc && msg.fade.is_some() {
                    let (target, m, c) = (
                        format!("{}:{}", patch.ip, patch.port),
                        msg.clone(),
                        Arc::clone(&control),
                    );
                    std::thread::Builder::new()
                        .name("cued-net-fade".into())
                        .spawn(move || run_fade(target, m, c))
                        .ok();
                    continue;
                }
                if msg.kind == super::osc_types::NetMessageKind::Pjlink {
                    // TCP with a reply: off the GO path, on its own thread.
                    let (host, password, command) =
                        (patch.ip.clone(), msg.password.clone(), msg.payload.clone());
                    std::thread::spawn(move || {
                        match crate::engine::pjlink::send(
                            &host,
                            crate::engine::pjlink::PORT,
                            &password,
                            &command,
                        ) {
                            Ok(reply) => log::info!("[pjlink] {host}: {command} → {reply}"),
                            Err(e) => {
                                log::warn!("[pjlink] {host}: {command}: {e}");
                                crate::health::set(crate::health::HealthAlert::new(
                                    "pjlink",
                                    crate::health::HealthLevel::Warning,
                                    format!("Projector {host} didn't take \"{command}\": {e}"),
                                ));
                            }
                        }
                    });
                    continue;
                }
                let target = format!("{}:{}", patch.ip, patch.port);
                if msg.is_tcp() {
                    // Connect + write off the GO path (a dead device must not stall GO).
                    match msg.to_bytes() {
                        Ok(bytes) => {
                            let logged = msg.clone();
                            std::thread::spawn(move || {
                                if let Err(e) = send_tcp(&target, &bytes) {
                                    log::warn!("TCP send to {target} failed: {e}");
                                    crate::health::set(crate::health::HealthAlert::new(
                                        "network-tcp",
                                        crate::health::HealthLevel::Warning,
                                        format!(
                                            "Network cue couldn't reach {target} over TCP: {e}"
                                        ),
                                    ));
                                } else {
                                    crate::engine::net_log::sent(&target, &logged);
                                }
                            });
                        }
                        Err(e) => log::warn!("TCP message to {target}: {e}"),
                    }
                    continue;
                }
                match send_message(&target, msg) {
                    Ok(()) => crate::engine::net_log::sent(&target, msg),
                    Err(e) => log::warn!("OSC send failed to {target}: {e}"),
                }
            } else {
                log::warn!("OSC cue {}: patch {} not found", self.id, msg.patch_id);
            }
        }

        if self.has_fades() {
            // Runs for the fade; the event loop completes it at `duration()`
            // (a looping path has none: it runs until stopped).
            self.fade_control = Some(control);
            return Ok(());
        }
        self.state = CueState::Completed;
        context.emit(CueEvent::ActionCompleted { cue_id: self.id });
        Ok(())
    }

    fn stop(&mut self, context: &CueContext) -> Result<()> {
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
        // drop our handle so it is not cancelled before sending it.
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
            issues.push(CueIssue::warning("No OSC messages"));
        }
        for msg in &self.messages {
            if !ctx.osc_patch_ids.contains(&msg.patch_id) {
                issues.push(CueIssue::warning("OSC patch not found"));
            }
            if let Err(e) = msg.to_bytes() {
                issues.push(CueIssue::error(format!(
                    "Network message cannot be sent: {e}"
                )));
            }
        }
        issues
    }

    fn serialize(&self) -> Value {
        json!({
            "type": "osc",
            "cue_type": "osc",
            "id": self.id,
            "number": self.number,
            "name": self.name,
            "notes": self.notes,
            "color": self.color,
            "pre_wait_ms": self.pre_wait.as_millis() as u64,
            "post_wait_ms": self.post_wait.as_millis() as u64,
            "continue_mode": self.continue_mode,
            "messages": self.messages,
            "is_disabled": self.is_disabled,
        })
    }
}

// ---------------------------------------------------------------------------
// UDP send helper
// ---------------------------------------------------------------------------

/// Open a TCP connection, write `bytes`, close. Used by TCP text/hex messages.
pub fn send_tcp(target: &str, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    use std::net::ToSocketAddrs;
    let addr = target
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| anyhow::anyhow!("cannot resolve {target}"))?;
    let mut stream =
        std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(3))?;
    stream.set_write_timeout(Some(std::time::Duration::from_secs(3)))?;
    stream.write_all(bytes)?;
    stream.flush()?;
    Ok(())
}

fn send_message(target: &str, msg: &OscMessage) -> Result<()> {
    let bytes = msg.to_bytes()?;
    let socket = crate::engine::net_interface::udp_send_socket()?;
    socket.send_to(&bytes, target)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Factory
// ---------------------------------------------------------------------------

/// Factory for [`OscCue`].
pub struct OscCueFactory;

impl CueFactory for OscCueFactory {
    fn create(&self) -> Box<dyn Cue> {
        Box::new(OscCue::new())
    }

    fn from_json(&self, value: Value) -> anyhow::Result<Box<dyn Cue>> {
        let mut cue = OscCue::new();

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
        if let Some(serde_json::Value::Array(arr)) = value.get("messages") {
            for item in arr {
                match serde_json::from_value::<OscMessage>(item.clone()) {
                    Ok(msg) => cue.messages.push(msg),
                    Err(e) => log::warn!("OscCue: skipping invalid message in JSON: {e}"),
                }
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
    use crate::cue::osc_types::OscArg;

    #[test]
    fn osc_cue_serialize_roundtrip() {
        let mut cue = OscCue::new();
        cue.set_name("My OSC".to_string());
        cue.set_number(Some("5".to_string()));
        cue.messages.push(OscMessage {
            patch_id: Uuid::nil(),
            address: "/test/go".to_string(),
            args: vec![OscArg::Int(1)],
            ..Default::default()
        });

        let json = cue.serialize();
        let factory = OscCueFactory;
        let back = factory.from_json(json).unwrap();

        assert_eq!(back.name(), "My OSC");
        assert_eq!(back.number(), Some("5"));
        assert_eq!(back.cue_type(), CueType::Osc);
    }
}

#[cfg(test)]
mod tcp_tests {
    use super::*;
    use crate::cue::osc_types::NetMessageKind;
    use std::io::Read;

    #[test]
    fn tcp_text_message_arrives_with_escapes_decoded() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut got = Vec::new();
            s.read_to_end(&mut got).unwrap();
            got
        });
        let msg = OscMessage {
            kind: NetMessageKind::TcpText,
            payload: "PWR ON\\r".into(),
            ..Default::default()
        };
        assert!(msg.is_tcp());
        send_tcp(&format!("127.0.0.1:{port}"), &msg.to_bytes().unwrap()).unwrap();
        assert_eq!(h.join().unwrap(), b"PWR ON\r");
    }

    #[test]
    fn unreachable_tcp_target_is_an_error_not_a_hang() {
        // Port 1 on localhost: refused immediately.
        assert!(send_tcp("127.0.0.1:1", b"x").is_err());
    }
}

#[cfg(test)]
mod net_fade_tests {
    use super::*;
    use crate::cue::osc_types::{NetFade, NetFadeCurve, OscArg};

    fn recv_all(sock: &std::net::UdpSocket) -> Vec<f32> {
        let mut out = Vec::new();
        let mut buf = [0u8; 1024];
        while let Ok(n) = sock.recv(&mut buf) {
            if let Ok((_, rosc::OscPacket::Message(m))) = rosc::decoder::decode_udp(&buf[..n]) {
                if let Some(rosc::OscType::Float(v)) = m.args.first() {
                    out.push(*v);
                }
            }
        }
        out
    }

    fn fade_msg(ms: u64) -> OscMessage {
        OscMessage {
            address: "/fader".into(),
            args: vec![OscArg::Float(0.0)],
            fade: Some(NetFade {
                duration_ms: ms,
                rate_hz: 50,
                end_args: vec![OscArg::Float(1.0)],
                curve: NetFadeCurve::Linear,
                path: None,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn a_fade_ramps_up_and_ends_exactly_on_the_target() {
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_millis(300)))
            .unwrap();
        let target = sock.local_addr().unwrap().to_string();
        run_fade(target, fade_msg(300), Arc::new(FadeControl::default()));
        let v = recv_all(&sock);
        // Timer precision varies (CI VMs oversleep); what matters is a real
        // ramp: the start, at least one value in between, and the exact end.
        assert!(
            v.iter().any(|x| *x > 0.0 && *x < 1.0),
            "no intermediate values: {v:?}"
        );
        assert!(v.windows(2).all(|w| w[1] >= w[0]), "not rising: {v:?}");
        assert_eq!(*v.first().unwrap(), 0.0);
        assert_eq!(*v.last().unwrap(), 1.0);
    }

    #[test]
    fn cancel_stops_before_the_end() {
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_millis(300)))
            .unwrap();
        let target = sock.local_addr().unwrap().to_string();
        let c = Arc::new(FadeControl::default());
        let c2 = Arc::clone(&c);
        let h = std::thread::spawn(move || run_fade(target, fade_msg(2000), c2));
        std::thread::sleep(Duration::from_millis(200));
        c.cancel.store(true, Ordering::SeqCst);
        h.join().unwrap();
        let v = recv_all(&sock);
        assert!(!v.is_empty() && *v.last().unwrap() < 0.5, "{v:?}");
    }

    #[test]
    fn cue_runs_for_its_longest_fade() {
        let mut cue = OscCue::new();
        assert_eq!(cue.duration(), None);
        cue.messages = vec![fade_msg(1500), fade_msg(400)];
        assert_eq!(cue.duration(), Some(Duration::from_millis(1500)));
    }

    fn recv_pairs(sock: &std::net::UdpSocket) -> Vec<(f32, f32)> {
        let mut out = Vec::new();
        let mut buf = [0u8; 1024];
        while let Ok(n) = sock.recv(&mut buf) {
            if let Ok((_, rosc::OscPacket::Message(m))) = rosc::decoder::decode_udp(&buf[..n]) {
                if let [rosc::OscType::Float(x), rosc::OscType::Float(y), ..] = m.args.as_slice() {
                    out.push((*x, *y));
                }
            }
        }
        out
    }

    fn path_msg(ms: u64, loop_path: bool) -> OscMessage {
        OscMessage {
            address: "/pan".into(),
            args: vec![OscArg::Float(0.0), OscArg::Float(0.0)],
            fade: Some(NetFade {
                duration_ms: ms,
                rate_hz: 50,
                end_args: vec![],
                curve: NetFadeCurve::Linear,
                path: Some(crate::cue::osc_types::NetPath {
                    points: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
                    smooth: false,
                    loop_path,
                    x_arg: 0,
                    y_arg: 1,
                    view: None,
                }),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn a_path_fade_walks_the_corner_and_ends_on_the_last_point() {
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_millis(300)))
            .unwrap();
        let target = sock.local_addr().unwrap().to_string();
        run_fade(
            target,
            path_msg(400, false),
            Arc::new(FadeControl::default()),
        );
        let v = recv_pairs(&sock);
        assert_eq!(v.last(), Some(&(1.0, 1.0)), "{v:?}");
        // Every point lies on the L: along the bottom, or up the right side.
        assert!(
            v.iter()
                .all(|(x, y)| y.abs() < 1e-4 || (x - 1.0).abs() < 1e-4),
            "{v:?}"
        );
    }

    #[test]
    fn a_looping_path_runs_until_stopped() {
        let mut cue = OscCue::new();
        cue.messages = vec![path_msg(200, true)];
        assert_eq!(cue.duration(), None, "a loop has no end");
        assert!(cue.has_fades());

        let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        let target = sock.local_addr().unwrap().to_string();
        let c = Arc::new(FadeControl::default());
        let c2 = Arc::clone(&c);
        let h = std::thread::spawn(move || run_fade(target, path_msg(200, true), c2));
        std::thread::sleep(Duration::from_millis(700)); // more than three passes
        assert!(!h.is_finished(), "a looping fade must keep going");
        c.cancel.store(true, Ordering::SeqCst);
        h.join().unwrap();
        let v = recv_pairs(&sock);
        // It went back to the start: within one pass X never decreases (along
        // the bottom, then straight up the right side), so X dropping means a
        // new pass began. No timing assumption — CI timers oversleep a lot,
        // and a pass may be sampled only two or three times.
        let restarted = v.windows(2).any(|w| w[1].0 < w[0].0 - 0.05);
        assert!(restarted, "no second pass: {v:?}");
        // And every value is on the L (never off the path).
        assert!(
            v.iter()
                .all(|(x, y)| y.abs() < 1e-4 || (x - 1.0).abs() < 1e-4),
            "{v:?}"
        );
    }
}
