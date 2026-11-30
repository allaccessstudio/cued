//! PowerPoint import builds cues the real registry accepts.

mod common;

use common::*;
use cued_lib::cue::types::CueType;
use cued_lib::powerpoint::{cue_json_for, RenderedSlide};

#[test]
fn imported_slide_groups_load_with_video_and_stop_children() {
    let registry = full_registry();
    let slides = vec![
        RenderedSlide {
            index: 1,
            title: "Welcome".into(),
            file: "/o/slide-001.mp4".into(),
        },
        RenderedSlide {
            index: 2,
            title: "Sponsors".into(),
            file: "/o/slide-002.mp4".into(),
        },
    ];
    let cues: Vec<_> = cue_json_for("Gala.pptx", &slides)
        .into_iter()
        .map(|v| {
            registry
                .from_json(v)
                .expect("registry accepts the slide group")
        })
        .collect();
    assert_eq!(cues.len(), 2);
    assert_eq!(cues[1].cue_type(), CueType::Group);
    assert_eq!(cues[1].name(), "Slide 2 — Sponsors");
    let json = cues[1].serialize();
    let children = json["children"].as_array().unwrap();
    assert_eq!(children[0]["cue_type"], "video");
    assert_eq!(children[0]["hold_last_frame"], true);
    assert_eq!(children[0]["file_path"], "/o/slide-002.mp4");
    assert_eq!(children[1]["cue_type"], "stop");
    assert_eq!(children[1]["pre_wait_ms"], 500);
    assert_eq!(children[1]["hard_stop_mode"], true);
    // The Stop targets slide 1's video.
    let first_video = &cues[0].serialize()["children"][0]["id"];
    assert_eq!(&children[1]["target_cue_ids"][0], first_video);
}

#[test]
fn the_powerpoint_cue_is_registered() {
    let registry = full_registry();
    let cue = registry.create(&CueType::PowerPoint).unwrap();
    assert_eq!(cue.serialize()["cue_type"], "powerpoint");
}
