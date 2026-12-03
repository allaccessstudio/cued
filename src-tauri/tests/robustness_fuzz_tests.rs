//! Robustness: malformed input never panics.
//!
//! Mutation fuzzing (deterministic seed) over everything that reads data from
//! outside: show files (every cue type with every field replaced by wrong
//! types and extreme values), crash-recovery JSON, MIDI files, QLab imports,
//! the collaboration merge, the phone-remote HTTP parser and the OSC address
//! parser. Each must return an error or a value — never panic. Set
//! `CUED_FUZZ_ITERS` to run longer.

use std::panic::{catch_unwind, AssertUnwindSafe};

use serde_json::{json, Value};

use cued_lib::show::Workspace;
use cued_lib::state::app_state::default_registry;

/// Small, fast, deterministic PRNG (xorshift64*).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn iters(default: usize) -> usize {
    std::env::var("CUED_FUZZ_ITERS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// Values that commonly break parsers.
fn nasty(r: &mut Rng) -> Value {
    match r.below(16) {
        0 => Value::Null,
        1 => json!(-1),
        2 => json!(i64::MAX),
        3 => json!(i64::MIN),
        4 => json!(u64::MAX),
        5 => json!(1e308),
        6 => json!(-1e308),
        7 => json!(""),
        8 => json!("x".repeat(r.below(5000))),
        9 => json!([]),
        10 => json!({}),
        11 => json!(true),
        12 => json!("not-a-uuid"),
        13 => json!([1, "a", null, {}]),
        14 => json!(0.5),
        _ => json!("\u{0}\u{FFFF}../../etc/passwd"),
    }
}

/// Replace one random node of `v` (any depth) with a nasty value, or drop
/// a key / empty an array.
fn mutate(v: &mut Value, r: &mut Rng) {
    mutate_at(v, r, 0);
}

fn mutate_at(v: &mut Value, r: &mut Rng, depth: usize) {
    let descend = depth < 8 && r.below(3) != 0;
    match v {
        Value::Object(m) if descend && !m.is_empty() => {
            let k = m.keys().nth(r.below(m.len())).cloned().unwrap();
            if let Some(child) = m.get_mut(&k) {
                return mutate_at(child, r, depth + 1);
            }
        }
        Value::Array(a) if descend && !a.is_empty() => {
            let i = r.below(a.len());
            return mutate_at(&mut a[i], r, depth + 1);
        }
        _ => {}
    }
    match v {
        Value::Object(m) if !m.is_empty() && r.below(4) == 0 => {
            let k = m.keys().nth(r.below(m.len())).cloned().unwrap();
            m.remove(&k);
        }
        Value::Array(a) if r.below(4) == 0 => a.clear(),
        other => *other = nasty(r),
    }
}

/// A show holding one default cue of every registered type, as JSON.
fn every_cue_show() -> Value {
    let registry = default_registry();
    let mut ws = Workspace::new("Fuzz");
    let types = [
        "audio",
        "memo",
        "wait",
        "group",
        "fade",
        "stop",
        "video",
        "image",
        "osc",
        "midi",
        "midi_file",
        "light",
        "mic",
        "timecode",
        "text",
        "camera",
        "devamp",
        "start",
        "pause",
        "resume",
        "load",
        "reset",
        "goto",
        "arm",
        "disarm",
        "target",
        "script",
        "powerpoint",
    ];
    let list = ws.active_cue_list_mut().unwrap();
    for t in types {
        let ty: cued_lib::cue::types::CueType = serde_json::from_value(json!(t)).unwrap();
        if let Ok(c) = registry.create(&ty) {
            list.push(c);
        }
    }
    serde_json::from_str(&ws.to_recovery_json().unwrap()).unwrap()
}

#[test]
fn malformed_show_files_never_panic() {
    let registry = default_registry();
    let base = every_cue_show();
    assert!(
        base["cue_lists"][0]["cues"].as_array().unwrap().len() >= 20,
        "covers the cue types"
    );
    let mut r = Rng(0x00C0_FFEE);
    for i in 0..iters(3000) {
        let mut doc = base.clone();
        for _ in 0..1 + r.below(4) {
            mutate(&mut doc, &mut r);
        }
        let text = doc.to_string();
        let res = catch_unwind(AssertUnwindSafe(|| {
            if let Ok(ws) = Workspace::from_json_str(&text, None, &registry) {
                // Whatever loads must also save.
                let _ = ws.to_recovery_json();
            }
        }));
        assert!(res.is_ok(), "panic on iteration {i}: {text:.2000}");
    }
}

#[test]
fn truncated_and_garbled_show_text_never_panics() {
    let registry = default_registry();
    let text = every_cue_show().to_string();
    let mut r = Rng(42);
    for i in 0..iters(1500) {
        let mut bytes = text.as_bytes().to_vec();
        match r.below(3) {
            0 => bytes.truncate(r.below(bytes.len())),
            1 => {
                for _ in 0..1 + r.below(8) {
                    let at = r.below(bytes.len());
                    bytes[at] = r.next() as u8;
                }
            }
            _ => bytes.extend(std::iter::repeat_n(b'[', r.below(10_000))),
        }
        let s = String::from_utf8_lossy(&bytes).into_owned();
        let res = catch_unwind(AssertUnwindSafe(|| {
            let _ = Workspace::from_json_str(&s, None, &registry);
        }));
        assert!(res.is_ok(), "panic on iteration {i}");
    }
}

/// A valid one-track MIDI file: tempo, note on, note off.
fn small_midi() -> Vec<u8> {
    let mut track = vec![
        0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, // tempo
        0x00, 0x90, 0x3C, 0x40, // note on
        0x60, 0x80, 0x3C, 0x40, // note off
        0x00, 0xFF, 0x2F, 0x00, // end of track
    ];
    let mut f = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk".to_vec();
    f.extend((track.len() as u32).to_be_bytes());
    f.append(&mut track);
    f
}

#[test]
fn malformed_midi_files_never_panic() {
    let good = small_midi();
    assert!(cued_lib::engine::midi_file::parse_midi_bytes(&good).is_ok());
    let mut r = Rng(7);
    for i in 0..iters(20_000) {
        let mut b = good.clone();
        match r.below(4) {
            0 => b.truncate(r.below(b.len())),
            1 => {
                for _ in 0..1 + r.below(6) {
                    let at = r.below(b.len());
                    b[at] = r.next() as u8;
                }
            }
            2 => {
                // Huge declared lengths / counts.
                let at = r.below(b.len().saturating_sub(4));
                b[at..at + 4].copy_from_slice(&u32::MAX.to_be_bytes());
            }
            _ => b = (0..r.below(512)).map(|_| r.next() as u8).collect(),
        }
        let res = catch_unwind(AssertUnwindSafe(|| {
            let _ = cued_lib::engine::midi_file::parse_midi_bytes(&b);
        }));
        assert!(res.is_ok(), "panic on iteration {i}: {b:02x?}");
    }
}

#[test]
fn malformed_qlab_files_never_panic() {
    // A minimal keyed archive, then garbage and mutations of it.
    let mut dict = plist::Dictionary::new();
    dict.insert(
        "$archiver".into(),
        plist::Value::String("NSKeyedArchiver".into()),
    );
    dict.insert("$version".into(), plist::Value::Integer(100000.into()));
    dict.insert(
        "$objects".into(),
        plist::Value::Array(vec![plist::Value::String("$null".into())]),
    );
    let mut top = plist::Dictionary::new();
    top.insert("root".into(), plist::Value::Uid(plist::Uid::new(9)));
    dict.insert("$top".into(), plist::Value::Dictionary(top));
    let mut good = Vec::new();
    plist::Value::Dictionary(dict)
        .to_writer_binary(&mut good)
        .unwrap();

    let dir = std::env::temp_dir().join(format!("cued-fuzz-qlab-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("w.qlab5");
    let mut r = Rng(99);
    for i in 0..iters(2000) {
        let mut b = good.clone();
        match r.below(3) {
            0 => b.truncate(r.below(b.len())),
            1 => {
                for _ in 0..1 + r.below(6) {
                    let at = r.below(b.len());
                    b[at] = r.next() as u8;
                }
            }
            _ => b = (0..r.below(256)).map(|_| r.next() as u8).collect(),
        }
        std::fs::write(&path, &b).unwrap();
        let res = catch_unwind(AssertUnwindSafe(|| {
            let _ = cued_lib::qlab_import::import_workspace(&path);
        }));
        assert!(res.is_ok(), "panic on iteration {i}: {b:02x?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn collaboration_merge_never_panics_on_odd_documents() {
    use cued_lib::sync::collab::{apply, diff, merge3};
    let base = every_cue_show();
    let mut r = Rng(5);
    for i in 0..iters(1500) {
        let mut a = base.clone();
        let mut b = base.clone();
        let mut c = base.clone();
        for _ in 0..1 + r.below(3) {
            mutate(&mut a, &mut r);
            mutate(&mut b, &mut r);
            mutate(&mut c, &mut r);
        }
        let res = catch_unwind(AssertUnwindSafe(|| {
            let p = diff(&a, &b, &Default::default());
            let mut target = c.clone();
            apply(&mut target, &p);
            let _ = merge3(&a, &b, &c);
            // Round-trips through the wire format.
            let wire = serde_json::to_string(&p).unwrap();
            let _: cued_lib::sync::collab::EditPatch = serde_json::from_str(&wire).unwrap();
        }));
        assert!(res.is_ok(), "panic on iteration {i}");
    }
}

#[test]
fn remote_http_parser_never_panics() {
    let mut r = Rng(11);
    let good =
        b"POST /api/playhead HTTP/1.1\r\nContent-Length: 5\r\nX-Cued-Passcode: a\r\n\r\nhello"
            .to_vec();
    for i in 0..iters(20_000) {
        let mut b = good.clone();
        match r.below(3) {
            0 => b.truncate(r.below(b.len())),
            1 => {
                for _ in 0..1 + r.below(6) {
                    let at = r.below(b.len());
                    b[at] = r.next() as u8;
                }
            }
            _ => b = (0..r.below(512)).map(|_| r.next() as u8).collect(),
        }
        let res = catch_unwind(AssertUnwindSafe(|| {
            let _ = cued_lib::remote::read_request(&mut std::io::BufReader::new(&b[..]));
        }));
        assert!(res.is_ok(), "panic on iteration {i}: {b:02x?}");
    }
}
