//! Long audio streamed from the PCM disk cache (Inkue issue #20).
//!
//! Its own test binary: it lowers the process-wide spill threshold, which must
//! not leak into other tests.

mod common;

use std::sync::Arc;

use common::*;
use cued_lib::cue::media_decode::{decode_audio_shared, decode_audio_track};
use cued_lib::engine::sample_store::{prefetch, set_spill_threshold};
use cued_lib::engine::voice::Voice;

#[test]
fn long_file_decodes_to_a_mapped_buffer_identical_to_ram() {
    let dir = temp_dir("longpcm");
    let path = dir.join("long.wav");
    write_wav_pcm16(&path, &sine(440.0, 3.0, 48_000, 2), 2, 48_000);

    set_spill_threshold(0);
    let (heap, ch_a, sr_a) = decode_audio_track(&path).unwrap().unwrap();
    assert!(!heap.is_mapped());

    // 1 second of stereo → a 3 s file spills.
    set_spill_threshold(96_000);
    let (mapped, ch_b, sr_b) = decode_audio_track(&path).unwrap().unwrap();
    assert!(
        mapped.is_mapped(),
        "a decode past the threshold must be disk-backed"
    );
    assert_eq!((ch_a, sr_a), (ch_b, sr_b));
    assert_eq!(heap.len(), mapped.len());
    assert!(
        heap.iter().zip(mapped.iter()).all(|(a, b)| a == b),
        "mapped PCM must match"
    );

    // Shared decode returns the same mapped buffer to a second cue.
    let a = decode_audio_shared(&path).unwrap().unwrap();
    let b = decode_audio_shared(&path).unwrap().unwrap();
    assert!(a.samples.is_mapped());
    assert!(Arc::ptr_eq(&a.samples, &b.samples));

    // A voice on mapped samples is watched by the prefetcher while it lives.
    let voice = Arc::new(Voice::new(Arc::clone(&a.samples), 2, 48_000, 1.0, 0.0));
    let before = prefetch::watched_count();
    prefetch::watch(&voice);
    assert_eq!(prefetch::watched_count(), before + 1);
    drop(voice);
    assert_eq!(prefetch::watched_count(), before);

    set_spill_threshold(0);
}

/// Peak-memory check on a 25-minute stereo 48 kHz file (≈ 576 MB as f32).
/// Slow and needs ~300 MB of temp disk: `cargo test --test
/// long_audio_stream_tests -- --ignored --nocapture`.
#[cfg(target_os = "linux")]
#[test]
#[ignore]
fn long_file_peak_rss_stays_below_decoded_size() {
    use std::io::Write;
    let dir = temp_dir("longrss");
    let path = dir.join("25min.wav");
    let (sr, ch, secs) = (48_000u32, 2u16, 25 * 60u32);
    let frames = sr * secs;
    let data_len = frames * ch as u32 * 2;
    {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + data_len).to_le_bytes()).unwrap();
        f.write_all(b"WAVEfmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&ch.to_le_bytes()).unwrap();
        f.write_all(&sr.to_le_bytes()).unwrap();
        f.write_all(&(sr * ch as u32 * 2).to_le_bytes()).unwrap();
        f.write_all(&(ch * 2).to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&data_len.to_le_bytes()).unwrap();
        for i in 0..frames {
            let v = ((i as f32 * 440.0 * std::f32::consts::TAU / sr as f32).sin() * 8000.0) as i16;
            f.write_all(&v.to_le_bytes()).unwrap();
            f.write_all(&v.to_le_bytes()).unwrap();
        }
    }
    set_spill_threshold(0);
    let (s, _, _) = decode_audio_track(&path).unwrap().unwrap();
    let decoded_mb = s.len() * 4 / (1024 * 1024);
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let hwm_kb: usize = status
        .lines()
        .find(|l| l.starts_with("VmHWM:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|v| v.parse().ok())
        .unwrap();
    let hwm_mb = hwm_kb / 1024;
    println!(
        "decoded {decoded_mb} MB, mapped={}, peak RSS {hwm_mb} MB",
        s.is_mapped()
    );
    assert!(s.is_mapped());
    // The heap phase holds up to the 256 MB threshold, then spills; the old
    // path peaked well above the full decoded size.
    assert!(
        hwm_mb < decoded_mb,
        "peak RSS {hwm_mb} MB vs decoded {decoded_mb} MB"
    );
    let _ = std::fs::remove_file(&path);
}
