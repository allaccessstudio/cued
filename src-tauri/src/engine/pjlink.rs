//! PJLink class 1 projector control (TCP 4352): power, shutter (AV mute),
//! input — the open standard most projectors and many displays speak.
//!
//! Exchange: the projector greets with `PJLINK 0` (no password) or
//! `PJLINK 1 <8-char random>`; with a password, the command is prefixed by
//! `md5(random + password)` as 32 lowercase hex digits. Commands look like
//! `%1POWR 1\r`, replies `%1POWR=OK\r` or `%1POWR=ERR3\r`.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use md5::{Digest, Md5};

/// Standard PJLink port.
pub const PORT: u16 = 4352;

/// Errors talking to a projector.
#[derive(Debug, thiserror::Error)]
pub enum PjlinkError {
    /// Connection or socket failure.
    #[error("network: {0}")]
    Io(#[from] std::io::Error),
    /// The device did not greet like a PJLink projector.
    #[error("not a PJLink device (greeting {0:?})")]
    Greeting(String),
    /// The projector requires a password and none is set.
    #[error("the projector wants a password")]
    PasswordRequired,
    /// The password was rejected.
    #[error("wrong PJLink password")]
    BadPassword,
    /// The projector answered with an error code.
    #[error("the projector answered {0}")]
    Refused(String),
}

/// `POWR 1` → `%1POWR 1`. Accepts input with or without the `%1` prefix.
pub fn normalise_command(cmd: &str) -> String {
    let c = cmd.trim().trim_end_matches(['\r', '\n']);
    if c.starts_with('%') {
        c.to_string()
    } else {
        format!("%1{c}")
    }
}

/// Authentication digest: md5(random + password) as lowercase hex.
pub fn auth_digest(random: &str, password: &str) -> String {
    let mut h = Md5::new();
    h.update(random.as_bytes());
    h.update(password.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Human meaning of a PJLink error reply.
pub fn describe_reply(reply: &str) -> Option<&'static str> {
    let code = reply.rsplit('=').next()?;
    Some(match code {
        "ERR1" => "undefined command",
        "ERR2" => "value not supported",
        "ERR3" => "not available right now (warming up or cooling down?)",
        "ERR4" => "projector failure",
        "ERRA" => "wrong password",
        _ => return None,
    })
}

fn read_line(r: &mut impl BufRead) -> std::io::Result<String> {
    let mut buf = Vec::new();
    r.read_until(b'\r', &mut buf)?;
    Ok(String::from_utf8_lossy(&buf).trim().to_string())
}

/// Send one command and return the projector's reply (e.g. `%1POWR=OK`).
pub fn send(host: &str, port: u16, password: &str, command: &str) -> Result<String, PjlinkError> {
    let addr = (host, port)
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "cannot resolve host"))?;
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = stream;

    let greeting = read_line(&mut reader)?;
    let prefix = if greeting == "PJLINK 0" {
        String::new()
    } else if let Some(random) = greeting.strip_prefix("PJLINK 1 ") {
        if password.is_empty() {
            return Err(PjlinkError::PasswordRequired);
        }
        auth_digest(random.trim(), password)
    } else if greeting == "PJLINK ERRA" {
        return Err(PjlinkError::BadPassword);
    } else {
        return Err(PjlinkError::Greeting(greeting));
    };

    writer.write_all(format!("{prefix}{}\r", normalise_command(command)).as_bytes())?;
    writer.flush()?;
    let reply = read_line(&mut reader)?;
    if reply == "PJLINK ERRA" || reply.ends_with("=ERRA") {
        return Err(PjlinkError::BadPassword);
    }
    if reply.contains("=ERR") {
        return Err(PjlinkError::Refused(match describe_reply(&reply) {
            Some(d) => format!("{reply} ({d})"),
            None => reply,
        }));
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A fake projector: greets, checks the command line, replies.
    fn fake_projector(greeting: &'static str, expect: String, reply: &'static str) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            s.write_all(format!("{greeting}\r").as_bytes()).unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let line = read_line(&mut r).unwrap();
            let answer = if line == expect { reply } else { "%1POWR=ERR1" };
            s.write_all(format!("{answer}\r").as_bytes()).unwrap();
        });
        port
    }

    #[test]
    fn commands_get_the_class_prefix() {
        assert_eq!(normalise_command("POWR 1"), "%1POWR 1");
        assert_eq!(normalise_command("%1AVMT 31\r"), "%1AVMT 31");
    }

    #[test]
    fn digest_matches_the_pjlink_spec_example() {
        // PJLink spec example: random "498e4a67", password "JBMIAProjectorLink".
        assert_eq!(
            auth_digest("498e4a67", "JBMIAProjectorLink"),
            "5d8409bc1c3fa39749434aa3a5c38682"
        );
    }

    #[test]
    fn sends_without_a_password() {
        let port = fake_projector("PJLINK 0", "%1POWR 1".into(), "%1POWR=OK");
        assert_eq!(send("127.0.0.1", port, "", "POWR 1").unwrap(), "%1POWR=OK");
    }

    #[test]
    fn authenticates_with_a_password() {
        let expect = format!("{}%1AVMT 31", auth_digest("1a2b3c4d", "secret"));
        let port = fake_projector("PJLINK 1 1a2b3c4d", expect, "%1AVMT=OK");
        assert_eq!(
            send("127.0.0.1", port, "secret", "AVMT 31").unwrap(),
            "%1AVMT=OK"
        );
    }

    #[test]
    fn reports_missing_password_and_error_codes() {
        let port = fake_projector("PJLINK 1 1a2b3c4d", String::new(), "");
        assert!(matches!(
            send("127.0.0.1", port, "", "POWR 1"),
            Err(PjlinkError::PasswordRequired)
        ));
        let port = fake_projector("PJLINK 0", "%1POWR 1".into(), "%1POWR=ERR3");
        let err = send("127.0.0.1", port, "", "POWR 1")
            .unwrap_err()
            .to_string();
        assert!(err.contains("ERR3") && err.contains("warming"), "{err}");
    }
}
