//! Audition must play on its own device or not at all — never on the show
//! output, which is what a normal patch does when its device is missing.
use std::sync::Arc;

use cued_lib::engine::audio_engine::AudioEngine;
use cued_lib::engine::voice::Voice;
use cued_lib::preferences::MachineAudioConfig;

fn voice() -> Voice {
    let samples = Arc::new(cued_lib::engine::sample_store::Samples::from(vec![
        0.0f32;
        4800
    ]));
    Voice::new(samples, 2, 48_000, 1.0, 0.0)
}

#[test]
fn audition_refuses_the_main_output_and_missing_devices() {
    let engine = AudioEngine::new_silent(&MachineAudioConfig::default());
    let err = engine.play_voice_on_device_only(voice(), "").unwrap_err();
    assert!(err.to_string().contains("main show output"), "{err}");

    let v = voice();
    let id = v.id;
    let missing = engine.play_voice_on_device_only(v, "no-such-device-cued-test");
    assert!(
        missing.is_err(),
        "a missing audition device must be an error"
    );
    // ... and the voice did not fall back to the main stream.
    assert!(engine.voice_position_ms(id).is_none());

    // Control: a voice that does go to the main stream is visible there.
    let main = voice();
    let main_id = engine.play_voice(main).unwrap();
    assert!(engine.voice_position_ms(main_id).is_some());
}
