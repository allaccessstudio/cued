//! Zone (🟠 import) — a synthetic QLab workspace, imported end to end.
//!
//! Builds a real NSKeyedArchiver binary plist (outer archive + nested cue
//! archive, the way QLab writes it) holding the cue types whose mapping is
//! easiest to get subtly wrong — Light, Target, MSC, a shaped Fade — plus MIDI
//! and hotkey triggers, then runs the full importer and loads the result into
//! a real `Workspace`. This proves the importer's JSON matches what every
//! Cued factory and the Cue List actually accept. The QLab key names follow
//! QLab's published OSC / AppleScript dictionaries; a real-file fixture still
//! lives in `qlab_import_fixture.rs` (opt-in).

mod common;

use plist::{Dictionary, Uid, Value as P};
use serde_json::{json, Value};

use cued_lib::show::Workspace;

/// JSON → keyed-archiver objects. Objects carrying `__class__` get a `$class`
/// reference; everything else is stored inline, which the resolver accepts.
fn encode(v: &Value, objects: &mut Vec<P>) -> P {
    match v {
        Value::Null => P::String("$null".into()),
        Value::Bool(b) => P::Boolean(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => P::Integer(i.into()),
            None => P::Real(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => P::String(s.clone()),
        Value::Array(items) => P::Array(items.iter().map(|i| encode(i, objects)).collect()),
        Value::Object(map) => {
            let mut dict = Dictionary::new();
            for (k, val) in map {
                if k == "__class__" {
                    objects.push(P::Dictionary(Dictionary::from_iter([(
                        "$classname".to_string(),
                        P::String(val.as_str().unwrap().into()),
                    )])));
                    dict.insert("$class".into(), P::Uid(Uid::new(objects.len() as u64 - 1)));
                } else {
                    dict.insert(k.clone(), encode(val, objects));
                }
            }
            P::Dictionary(dict)
        }
    }
}

/// A complete NSKeyedArchiver plist whose root object (UID 1) is `root`.
fn archive(root: &Value, extra: impl FnOnce(&mut Dictionary)) -> Vec<u8> {
    let mut objects = vec![P::String("$null".into()), P::Boolean(false)];
    let mut encoded = match encode(root, &mut objects) {
        P::Dictionary(d) => d,
        _ => unreachable!("root is an object"),
    };
    extra(&mut encoded);
    objects[1] = P::Dictionary(encoded);
    let top = Dictionary::from_iter([("root".to_string(), P::Uid(Uid::new(1)))]);
    let doc = Dictionary::from_iter([
        ("$archiver".to_string(), P::String("NSKeyedArchiver".into())),
        ("$version".to_string(), P::Integer(100_000.into())),
        ("$top".to_string(), P::Dictionary(top)),
        ("$objects".to_string(), P::Array(objects)),
    ]);
    let mut out = Vec::new();
    plist::to_writer_binary(&mut out, &P::Dictionary(doc)).unwrap();
    out
}

const STOP: &str = "aaaaaaaa-0000-0000-0000-000000000001";
const WAIT_A: &str = "aaaaaaaa-0000-0000-0000-000000000002";
const WAIT_B: &str = "aaaaaaaa-0000-0000-0000-000000000003";
const TARGET: &str = "aaaaaaaa-0000-0000-0000-000000000004";
const LIGHT: &str = "aaaaaaaa-0000-0000-0000-000000000005";
const MSC: &str = "aaaaaaaa-0000-0000-0000-000000000006";
const FADE: &str = "aaaaaaaa-0000-0000-0000-000000000007";

fn cue_tree() -> Value {
    json!({ "cues": [{
        "__class__": "CueList",
        "name": "Main",
        "uniqueID": "bbbbbbbb-0000-0000-0000-000000000001",
        "cues": [
            { "__class__": "WaitCue", "uniqueID": WAIT_A, "number": "1", "name": "A", "duration": 5.0,
              "midiTrigger": true, "midiCommand": 1, "midiByteOne": 60, "midiTriggerChannel": -1 },
            { "__class__": "WaitCue", "uniqueID": WAIT_B, "number": "2", "name": "B", "duration": 5.0,
              "hotkeyTrigger": true, "hotkey": "\u{F704}" },
            { "__class__": "StopCue", "uniqueID": STOP, "number": "3", "cueTargetUniqueID": WAIT_A },
            { "__class__": "TargetCue", "uniqueID": TARGET, "number": "4",
              "cueTargetUniqueID": STOP, "assignedNumber": "2" },
            { "__class__": "LightCue", "uniqueID": LIGHT, "number": "5", "duration": 3.0,
              "commandText": "Front = 75\nCyc.color = #ff0000\nall = out\nFront = 40" },
            { "__class__": "MIDICue", "uniqueID": MSC, "number": "6", "messageType": 2, "status": 1,
              "deviceID": 1, "commandFormat": 1, "command": 1, "qNumber": "12", "qList": "1" },
            { "__class__": "FadeCue", "uniqueID": FADE, "number": "7", "duration": 2.0,
              "cueTargetUniqueID": WAIT_A,
              "upShape": { "type": 2, "points": ["{0.5, 0.2}"] }, "downShape": "linear",
              "fade": { "entries": [{ "row": 0, "column": 0, "live": true, "endValue": 0.5 }] } },
        ],
    }]})
}

fn import() -> (Value, cued_lib::qlab_import::ImportReport, Workspace) {
    let inner = archive(&cue_tree(), |_| {});
    let outer = archive(
        &json!({ "workspaceName": "Synthetic", "settings": {} }),
        |d| {
            d.insert("cueLists".into(), P::Data(inner));
        },
    );
    let dir = std::env::temp_dir().join(format!("cued-qlab-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Synthetic.qlab5");
    std::fs::write(&path, outer).unwrap();

    let (json_text, report) = cued_lib::qlab_import::import_workspace(&path).expect("import");
    let registry = common::full_registry();
    let workspace = Workspace::from_json_str(&json_text, Some(&dir), &registry).expect("load");
    let _ = std::fs::remove_dir_all(&dir);
    (serde_json::from_str(&json_text).unwrap(), report, workspace)
}

fn cue<'a>(doc: &'a Value, id: &str) -> &'a Value {
    doc["cue_lists"][0]["cues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == json!(id))
        .unwrap()
}

#[test]
fn every_cue_loads_into_a_real_workspace() {
    let (_, report, ws) = import();
    assert_eq!(report.cue_count, 7);
    assert_eq!(
        ws.cue_lists[0].cues.len(),
        7,
        "the loader must not skip an imported cue"
    );
}

#[test]
fn the_target_cue_resolves_its_assigned_number() {
    let (_, _, ws) = import();
    let list = &ws.cue_lists[0];
    let target = list.get(&TARGET.parse().unwrap()).unwrap();
    let (ids, _) = target.retarget_specification().expect("a Target cue");
    assert_eq!(
        ids,
        vec![WAIT_B.parse::<uuid::Uuid>().unwrap()],
        "\"2\" resolves to cue B when the workspace loads"
    );
}

#[test]
fn light_commands_become_a_patch_and_targets() {
    let (doc, report, ws) = import();
    assert_eq!(ws.fixtures.len(), 2, "Front + Cyc");
    assert!(report.notes.iter().any(|n| n.contains("Light patch")));
    let light = cue(&doc, LIGHT);
    assert_eq!(light["cue_type"], json!("light"));
    assert_eq!(light["fade"]["duration_ms"], json!(3000));
    let front_id = ws
        .fixtures
        .iter()
        .find(|f| f.label == "Front")
        .unwrap()
        .id
        .to_string();
    let front: Vec<&Value> = light["targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["fixture_id"] == json!(front_id))
        .collect();
    assert_eq!(front.len(), 1);
    assert_eq!(
        front[0]["value"],
        json!(0.4),
        "the last command wins over `all = out`"
    );
    assert!(
        doc["universe_outputs"].as_array().unwrap().is_empty(),
        "nothing is sent until an output is enabled"
    );
}

#[test]
fn triggers_land_on_the_cue_list() {
    let (_, _, ws) = import();
    let list = &ws.cue_lists[0];
    let a: uuid::Uuid = WAIT_A.parse().unwrap();
    let b: uuid::Uuid = WAIT_B.parse().unwrap();
    assert!(list.midi_triggers[&a].matches(&[0x93, 60, 90]));
    assert_eq!(list.hotkey_triggers[&b], "F1");
}

#[test]
fn msc_and_fade_shapes_survive_the_load() {
    let (_, _, ws) = import();
    let list = &ws.cue_lists[0];
    let msc = list.get(&MSC.parse().unwrap()).unwrap().serialize();
    assert_eq!(msc["messages"][0]["message_type"], json!("msc"));
    assert_eq!(msc["messages"][0]["msc_q_number"], json!("12"));
    let fade = list.get(&FADE.parse().unwrap()).unwrap().serialize();
    assert_eq!(fade["fade_shapes"]["up"]["kind"], json!("linear"));
    assert_eq!(
        fade["fade_shapes"]["up"]["points"],
        json!([{ "t": 0.5, "v": 0.2 }])
    );
    assert_eq!(fade["fade_shapes"]["mirrored"], json!(false));
}
