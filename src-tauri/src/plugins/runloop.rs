//! Main-thread services the helper gives plug-ins: timers, file-descriptor
//! watches and "call me back on the main thread" requests.
//!
//! Plug-in GUIs on Linux have no event loop of their own: CLAP plug-ins ask the
//! host for timers (`clap.timer-support`) and to watch their X11 / pipe file
//! descriptors (`clap.posix-fd-support`); VST3 plug-ins ask the editor's frame
//! for `Linux::IRunLoop`. Plug-ins on every platform may also ask for
//! `request_callback` (CLAP). All of it is serviced here, on the helper's main
//! thread, by [`service`], which the event loop calls at least every
//! [`TICK`] while anything is registered.
//!
//! Registration happens on the main thread (both standards require it), so
//! the registry is thread-local; only callback requests, which may come from
//! any thread, go through a shared queue.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How often the event loop wakes while anything is registered (fd watches
/// are polled at this rate).
pub const TICK: Duration = Duration::from_millis(10);

/// Who registered something, so it can all be dropped with its plug-in.
pub type Owner = usize;

/// Called when a watched descriptor is ready, with what it is ready for
/// (bit 0 read, bit 1 write, bit 2 error — the CLAP flags).
pub type FdCallback = Rc<dyn Fn(i32, u32)>;

/// Called when a timer fires, with its id.
pub type TimerCallback = Rc<dyn Fn(u32)>;

struct Timer {
    id: u32,
    owner: Owner,
    period: Duration,
    next: Instant,
    cb: TimerCallback,
}

struct FdWatch {
    fd: i32,
    flags: u32,
    owner: Owner,
    cb: FdCallback,
}

#[derive(Default)]
struct Registry {
    timers: Vec<Timer>,
    fds: Vec<FdWatch>,
    next_id: u32,
    callbacks: Vec<(Owner, Rc<dyn Fn()>)>,
}

thread_local! {
    static REG: RefCell<Registry> = RefCell::new(Registry::default());
}

/// Owners that asked for a main-thread callback (from any thread).
static WANTS_CALLBACK: Mutex<Vec<Owner>> = Mutex::new(Vec::new());

/// Main thread: call `cb(id)` every `period` (at least [`TICK`] apart).
/// Returns the timer's id.
pub fn add_timer(owner: Owner, period: Duration, cb: TimerCallback) -> u32 {
    REG.with(|r| {
        let mut r = r.borrow_mut();
        r.next_id = r.next_id.wrapping_add(1).max(1);
        let id = r.next_id;
        let period = period.max(TICK);
        r.timers.push(Timer {
            id,
            owner,
            period,
            next: Instant::now() + period,
            cb,
        });
        id
    })
}

/// Main thread: stop a timer. Returns whether it existed.
pub fn remove_timer(owner: Owner, id: u32) -> bool {
    REG.with(|r| {
        let mut r = r.borrow_mut();
        let before = r.timers.len();
        r.timers.retain(|t| !(t.owner == owner && t.id == id));
        r.timers.len() != before
    })
}

/// Main thread: watch `fd` for `flags` (CLAP bits); replaces an earlier
/// watch of the same fd by the same owner.
pub fn watch_fd(owner: Owner, fd: i32, flags: u32, cb: FdCallback) {
    REG.with(|r| {
        let mut r = r.borrow_mut();
        r.fds.retain(|w| !(w.owner == owner && w.fd == fd));
        r.fds.push(FdWatch {
            fd,
            flags,
            owner,
            cb,
        });
    })
}

/// Main thread: change what `fd` is watched for. Returns whether it was watched.
pub fn modify_fd(owner: Owner, fd: i32, flags: u32) -> bool {
    REG.with(|r| {
        let mut r = r.borrow_mut();
        match r.fds.iter_mut().find(|w| w.owner == owner && w.fd == fd) {
            Some(w) => {
                w.flags = flags;
                true
            }
            None => false,
        }
    })
}

/// Main thread: stop watching `fd`. Returns whether it was watched.
pub fn unwatch_fd(owner: Owner, fd: i32) -> bool {
    REG.with(|r| {
        let mut r = r.borrow_mut();
        let before = r.fds.len();
        r.fds.retain(|w| !(w.owner == owner && w.fd == fd));
        r.fds.len() != before
    })
}

/// Main thread: what to run when `owner` asks for a callback.
pub fn set_callback(owner: Owner, cb: Rc<dyn Fn()>) {
    REG.with(|r| {
        let mut r = r.borrow_mut();
        r.callbacks.retain(|(o, _)| *o != owner);
        r.callbacks.push((owner, cb));
    })
}

/// Any thread: `owner` wants its callback run on the main thread soon.
pub fn request_callback(owner: Owner) {
    if let Ok(mut w) = WANTS_CALLBACK.lock() {
        if !w.contains(&owner) {
            w.push(owner);
        }
    }
}

/// Main thread: drop everything `owner` registered (its plug-in is going).
pub fn forget(owner: Owner) {
    REG.with(|r| {
        let mut r = r.borrow_mut();
        r.timers.retain(|t| t.owner != owner);
        r.fds.retain(|w| w.owner != owner);
        r.callbacks.retain(|(o, _)| *o != owner);
    });
    if let Ok(mut w) = WANTS_CALLBACK.lock() {
        w.retain(|o| *o != owner);
    }
}

/// Whether anything needs the loop to keep waking up.
pub fn busy() -> bool {
    REG.with(|r| {
        let r = r.borrow();
        !r.timers.is_empty() || !r.fds.is_empty() || !r.callbacks.is_empty()
    })
}

/// Main thread: run due timers, ready descriptors and requested callbacks.
/// Returns when the loop should wake next (`None`: nothing registered).
pub fn service() -> Option<Instant> {
    let now = Instant::now();
    // Collect first, call after: a callback may register or remove things.
    let mut due: Vec<(u32, TimerCallback)> = Vec::new();
    let mut watches: Vec<(i32, u32, FdCallback)> = Vec::new();
    let mut calls: Vec<Rc<dyn Fn()>> = Vec::new();
    REG.with(|r| {
        let mut r = r.borrow_mut();
        // Take only the requests whose callbacks live on this thread; leave
        // any others queued for the thread that registered them.
        let wanted: Vec<Owner> = WANTS_CALLBACK
            .lock()
            .map(|mut w| {
                let mine: Vec<Owner> = w
                    .iter()
                    .copied()
                    .filter(|o| r.callbacks.iter().any(|(c, _)| c == o))
                    .collect();
                w.retain(|o| !mine.contains(o));
                mine
            })
            .unwrap_or_default();
        for t in r.timers.iter_mut().filter(|t| t.next <= now) {
            due.push((t.id, Rc::clone(&t.cb)));
            // Skip missed ticks instead of firing a burst.
            while t.next <= now {
                t.next += t.period;
            }
        }
        watches = r
            .fds
            .iter()
            .map(|w| (w.fd, w.flags, Rc::clone(&w.cb)))
            .collect();
        calls = r
            .callbacks
            .iter()
            .filter(|(o, _)| wanted.contains(o))
            .map(|(_, c)| Rc::clone(c))
            .collect();
    });
    for (id, cb) in due {
        cb(id);
    }
    for (fd, ready, cb) in poll_ready(&watches) {
        let _ = fd;
        cb(fd, ready);
    }
    for cb in calls {
        cb();
    }
    REG.with(|r| {
        let r = r.borrow();
        let next_timer = r.timers.iter().map(|t| t.next).min();
        let tick = (!r.fds.is_empty() || !r.callbacks.is_empty()).then(|| Instant::now() + TICK);
        match (next_timer, tick) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    })
}

/// The watches whose descriptor is ready now (never blocks).
#[cfg(unix)]
fn poll_ready(watches: &[(i32, u32, FdCallback)]) -> Vec<(i32, u32, FdCallback)> {
    if watches.is_empty() {
        return Vec::new();
    }
    let mut pfds: Vec<libc::pollfd> = watches
        .iter()
        .map(|(fd, flags, _)| libc::pollfd {
            fd: *fd,
            events: (if flags & 1 != 0 { libc::POLLIN } else { 0 })
                | (if flags & 2 != 0 { libc::POLLOUT } else { 0 }),
            revents: 0,
        })
        .collect();
    // SAFETY: `pfds` is a valid array of `pfds.len()` entries; timeout 0.
    let n = unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, 0) };
    if n <= 0 {
        return Vec::new();
    }
    pfds.iter()
        .zip(watches)
        .filter_map(|(p, (fd, flags, cb))| {
            let mut ready = 0u32;
            if p.revents & libc::POLLIN != 0 {
                ready |= 1;
            }
            if p.revents & libc::POLLOUT != 0 {
                ready |= 2;
            }
            if p.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
                ready |= 4;
            }
            // Errors are always reported; read/write only when asked for.
            let ready = ready & (flags | 4);
            (ready != 0).then(|| (*fd, ready, Rc::clone(cb)))
        })
        .collect()
}

/// No descriptors to watch off Unix (the extensions are POSIX-only).
#[cfg(not(unix))]
fn poll_ready(_watches: &[(i32, u32, FdCallback)]) -> Vec<(i32, u32, FdCallback)> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn timers_fire_and_go_away_with_their_owner() {
        let hits = Rc::new(Cell::new(0));
        let h = Rc::clone(&hits);
        let id = add_timer(
            7,
            Duration::from_millis(1),
            Rc::new(move |_| h.set(h.get() + 1)),
        );
        assert!(service().is_some());
        std::thread::sleep(TICK + Duration::from_millis(2));
        service();
        assert_eq!(hits.get(), 1, "fires once per period, no burst");
        assert!(remove_timer(7, id));
        assert!(!remove_timer(7, id));
        add_timer(7, Duration::from_millis(1), Rc::new(|_| {}));
        forget(7);
        assert!(!busy());
    }

    #[test]
    fn callbacks_run_on_request_from_any_thread() {
        let hits = Rc::new(Cell::new(0));
        let h = Rc::clone(&hits);
        set_callback(9, Rc::new(move || h.set(h.get() + 1)));
        service();
        assert_eq!(hits.get(), 0);
        std::thread::spawn(|| request_callback(9)).join().unwrap();
        service();
        assert_eq!(hits.get(), 1);
        service();
        assert_eq!(hits.get(), 1, "once per request");
        forget(9);
    }

    #[cfg(unix)]
    #[test]
    fn ready_descriptors_are_reported() {
        let mut fds = [0i32; 2];
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        let got = Rc::new(Cell::new(0u32));
        let g = Rc::clone(&got);
        watch_fd(11, fds[0], 1, Rc::new(move |_, ready| g.set(ready)));
        service();
        assert_eq!(got.get(), 0, "nothing to read yet");
        assert_eq!(unsafe { libc::write(fds[1], b"x".as_ptr().cast(), 1) }, 1);
        service();
        assert_eq!(got.get(), 1, "readable");
        assert!(modify_fd(11, fds[0], 0));
        assert!(unwatch_fd(11, fds[0]));
        unsafe {
            libc::close(fds[0]);
            libc::close(fds[1]);
        }
        forget(11);
    }
}
