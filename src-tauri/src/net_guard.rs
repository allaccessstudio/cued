//! Shared protections for Cued's network listeners (phone remote, show sync,
//! OSC): passcode comparison, brute-force lockout, a cap on concurrent
//! connections and bounded line reads. Everything here is bounded in memory,
//! so a flood of connections or addresses cannot exhaust the show machine.

use std::collections::BTreeMap;
use std::io::BufRead;
use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Compare a given passcode with the real one without leaking, through
/// timing, how many leading characters matched or how long the real one is.
pub fn secret_eq(given: &str, real: &str) -> bool {
    // Fold both into fixed-size digests first (FNV-1a over 4 lanes, seeded by
    // the lane) so the comparison below is the same length for any input.
    fn digest(s: &str) -> [u64; 4] {
        let mut out = [0u64; 4];
        for (lane, h) in out.iter_mut().enumerate() {
            let mut x: u64 = 0xcbf2_9ce4_8422_2325 ^ (lane as u64).wrapping_mul(0x9e37_79b9);
            for b in s.as_bytes() {
                x ^= *b as u64;
                x = x.wrapping_mul(0x0000_0100_0000_01b3);
            }
            x ^= s.len() as u64;
            *h = x;
        }
        out
    }
    let (a, b) = (digest(given), digest(real));
    let diff = a.iter().zip(&b).fold(0u64, |acc, (x, y)| acc | (x ^ y));
    // The digest is not cryptographic, so confirm a digest match exactly
    // (only reached by the right passcode or an astronomically rare collision).
    diff == 0 && given == real
}

/// Per-address brute-force lockout: after `max_fails` wrong passcodes an
/// address is refused for `lockout`. Holds at most `cap` addresses; when full,
/// the stalest entry is dropped.
pub struct Lockout {
    map: Mutex<BTreeMap<IpAddr, (u32, Instant)>>,
    max_fails: u32,
    lockout: Duration,
    cap: usize,
}

impl Lockout {
    /// A new, empty lockout table.
    pub const fn new(max_fails: u32, lockout: Duration, cap: usize) -> Self {
        Self {
            map: Mutex::new(BTreeMap::new()),
            max_fails,
            lockout,
            cap,
        }
    }

    fn map(&self) -> std::sync::MutexGuard<'_, BTreeMap<IpAddr, (u32, Instant)>> {
        self.map.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// `true` while `ip` is locked out.
    pub fn locked(&self, ip: IpAddr) -> bool {
        self.locked_at(ip, Instant::now())
    }

    fn locked_at(&self, ip: IpAddr, now: Instant) -> bool {
        let mut m = self.map();
        match m.get(&ip) {
            Some((n, since)) if now.duration_since(*since) >= self.lockout => {
                let _ = n;
                m.remove(&ip);
                false
            }
            Some((n, _)) => *n >= self.max_fails,
            None => false,
        }
    }

    /// Record a wrong passcode from `ip`.
    pub fn fail(&self, ip: IpAddr) {
        self.fail_at(ip, Instant::now());
    }

    fn fail_at(&self, ip: IpAddr, now: Instant) {
        let mut m = self.map();
        m.retain(|_, (_, t)| now.duration_since(*t) < self.lockout);
        if m.len() >= self.cap && !m.contains_key(&ip) {
            if let Some(oldest) = m.iter().min_by_key(|(_, (_, t))| *t).map(|(k, _)| *k) {
                m.remove(&oldest);
            }
        }
        let e = m.entry(ip).or_insert((0, now));
        e.0 = e.0.saturating_add(1);
        e.1 = now;
    }

    /// The right passcode came from `ip`: forget its failures.
    pub fn succeed(&self, ip: IpAddr) {
        self.map().remove(&ip);
    }
}

/// Global rate limit on wrong passcodes, for UDP (OSC) where the sender's
/// address can be forged — a per-address lockout there would let anyone lock
/// out the real controller. At most `max` failures per `window`; beyond that,
/// passcode attempts are ignored until the window rolls over. Senders that are
/// already connected are not affected.
pub struct FailRate {
    state: Mutex<(u32, Option<Instant>)>,
    max: u32,
    window: Duration,
}

impl FailRate {
    /// A new limiter.
    pub const fn new(max: u32, window: Duration) -> Self {
        Self {
            state: Mutex::new((0, None)),
            max,
            window,
        }
    }

    /// `true` if a passcode attempt may be checked now.
    pub fn allowed_at(&self, now: Instant) -> bool {
        let mut s = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if s.1.is_none_or(|t| now.duration_since(t) >= self.window) {
            *s = (0, Some(now));
        }
        s.0 < self.max
    }

    /// Record a wrong passcode.
    pub fn fail_at(&self, now: Instant) {
        let mut s = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if s.1.is_none_or(|t| now.duration_since(t) >= self.window) {
            *s = (0, Some(now));
        }
        s.0 = s.0.saturating_add(1);
    }
}

/// A cap on concurrent connections for one listener.
pub struct ConnLimit {
    live: AtomicUsize,
    max: usize,
}

/// Held for the life of one connection; releases its slot on drop.
pub struct ConnSlot<'a>(&'a ConnLimit);

impl Drop for ConnSlot<'_> {
    fn drop(&mut self) {
        self.0.live.fetch_sub(1, Ordering::SeqCst);
    }
}

impl ConnLimit {
    /// A limit of `max` concurrent connections.
    pub const fn new(max: usize) -> Self {
        Self {
            live: AtomicUsize::new(0),
            max,
        }
    }

    /// Take a slot, or `None` when the listener is full.
    pub fn try_acquire(&self) -> Option<ConnSlot<'_>> {
        let prev = self.live.fetch_add(1, Ordering::SeqCst);
        if prev >= self.max {
            self.live.fetch_sub(1, Ordering::SeqCst);
            None
        } else {
            Some(ConnSlot(self))
        }
    }
}

/// Read one `\n`-terminated line of at most `max` bytes (the newline
/// included). A longer line is an error rather than unbounded memory.
pub fn read_line_bounded(r: &mut impl BufRead, max: usize) -> std::io::Result<String> {
    let mut buf = Vec::new();
    loop {
        let avail = r.fill_buf()?;
        if avail.is_empty() {
            break;
        }
        let (take, done) = match avail.iter().position(|&b| b == b'\n') {
            Some(i) => (i + 1, true),
            None => (avail.len(), false),
        };
        if buf.len() + take > max {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "line too long",
            ));
        }
        buf.extend_from_slice(&avail[..take]);
        r.consume(take);
        if done {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_eq_matches_only_the_same_string() {
        assert!(secret_eq("abc", "abc"));
        assert!(secret_eq("", ""));
        assert!(!secret_eq("abc", "abd"));
        assert!(!secret_eq("ab", "abc"));
        assert!(!secret_eq("abc", ""));
    }

    #[test]
    fn lockout_after_max_fails_then_expires() {
        let l = Lockout::new(3, Duration::from_secs(30), 100);
        let ip: IpAddr = "10.0.0.5".parse().unwrap();
        let t0 = Instant::now();
        for _ in 0..2 {
            l.fail_at(ip, t0);
        }
        assert!(!l.locked_at(ip, t0));
        l.fail_at(ip, t0);
        assert!(l.locked_at(ip, t0));
        assert!(l.locked_at(ip, t0 + Duration::from_secs(29)));
        assert!(!l.locked_at(ip, t0 + Duration::from_secs(31)));
        // A success clears the count.
        l.fail_at(ip, t0);
        l.succeed(ip);
        l.fail_at(ip, t0);
        l.fail_at(ip, t0);
        assert!(!l.locked_at(ip, t0));
    }

    #[test]
    fn lockout_table_is_bounded() {
        let l = Lockout::new(3, Duration::from_secs(30), 16);
        let t0 = Instant::now();
        for i in 0..10_000u32 {
            let ip = IpAddr::from(std::net::Ipv4Addr::from(i));
            l.fail_at(ip, t0 + Duration::from_millis(i as u64));
        }
        assert!(l.map().len() <= 16);
    }

    #[test]
    fn fail_rate_limits_globally_per_window() {
        let f = FailRate::new(3, Duration::from_secs(10));
        let t0 = Instant::now();
        for _ in 0..3 {
            assert!(f.allowed_at(t0));
            f.fail_at(t0);
        }
        assert!(!f.allowed_at(t0 + Duration::from_secs(5)));
        assert!(f.allowed_at(t0 + Duration::from_secs(11)));
    }

    #[test]
    fn conn_limit_caps_and_releases() {
        let c = ConnLimit::new(2);
        let a = c.try_acquire().unwrap();
        let _b = c.try_acquire().unwrap();
        assert!(c.try_acquire().is_none());
        drop(a);
        assert!(c.try_acquire().is_some());
    }

    #[test]
    fn bounded_lines() {
        let mut r = std::io::BufReader::new(&b"GET / HTTP/1.1\r\nrest"[..]);
        assert_eq!(
            read_line_bounded(&mut r, 100).unwrap(),
            "GET / HTTP/1.1\r\n"
        );
        let long = vec![b'a'; 10_000];
        let mut r = std::io::BufReader::with_capacity(64, &long[..]);
        assert!(read_line_bounded(&mut r, 8192).is_err());
        let mut r = std::io::BufReader::new(&b""[..]);
        assert_eq!(read_line_bounded(&mut r, 10).unwrap(), "");
    }
}
