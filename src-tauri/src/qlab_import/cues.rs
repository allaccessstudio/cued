//! QLab cue → Cued cue JSON.
//!
//! A port of the reference implementation in `qlab2inkue/qlab_to_inkue.py`,
//! which is where a new QLab property should be decoded and proven first (it
//! can decode an unknown `.qlab5` offline, and its `test_mapping.py` runs
//! against a fixture holding one cue of every type).
//!
//! Two rules the whole module follows:
//!
//! - **Nothing is ever dropped silently.** A cue with no Cued counterpart
//!   becomes a clearly-named Memo carrying whatever it can, so the operator
//!   sees what needs rebuilding and where.
//! - **Nothing is pretended.** A QLab Script cue holds AppleScript, which has
//!   no command-line equivalent; it is imported disarmed with the script in
//!   the notes rather than as a cue that would silently do nothing.

use serde_json::{json, Map, Value};

use super::geometry;
use super::outputs::VideoOutputs;
use super::patches::Patches;

/// QLab `continueMode` → Cued.
fn continue_mode(cue: &Value) -> &'static str {
    match cue.get("continueMode").and_then(Value::as_i64).unwrap_or(0) {
        1 => "auto_continue",
        2 => "auto_follow",
        _ => "do_not_continue",
    }
}

const COLORS: [&str; 11] = [
    "none", "red", "orange", "yellow", "green", "cyan", "blue", "purple", "pink", "white", "black",
];

fn color(cue: &Value) -> String {
    let name = cue
        .get("colorName")
        .and_then(Value::as_str)
        .unwrap_or("none")
        .to_lowercase();
    if COLORS.contains(&name.as_str()) {
        name
    } else {
        "none".into()
    }
}

/// Seconds → milliseconds, treating 0 and absent alike (QLab writes both).
fn ms(cue: &Value, key: &str) -> Option<u64> {
    let seconds = cue.get(key).and_then(Value::as_f64)?;
    if seconds == 0.0 {
        return None;
    }
    Some((seconds * 1000.0).round() as u64)
}

fn ms_or_zero(cue: &Value, key: &str) -> u64 {
    ms(cue, key).unwrap_or(0)
}

/// Reuse QLab's `uniqueID` as the Cued cue id — it is already a UUID, which
/// is what makes every cue target resolve without a lookup table.
fn cue_id(cue: &Value) -> String {
    cue.get("uniqueID")
        .and_then(Value::as_str)
        .and_then(|s| uuid::Uuid::parse_str(s).ok())
        .unwrap_or_else(uuid::Uuid::new_v4)
        .to_string()
}

/// `cueTargetUniqueID` as Cued's target list.
fn target_ids(cue: &Value) -> Vec<String> {
    match cue.get("cueTargetUniqueID").and_then(Value::as_str) {
        Some(id) if !id.is_empty() => vec![uuid::Uuid::parse_str(id)
            .unwrap_or_else(|_| uuid::Uuid::new_v4())
            .to_string()],
        _ => Vec::new(),
    }
}

fn loop_count(cue: &Value) -> u64 {
    if cue
        .get("infiniteLoop")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return u32::MAX as u64;
    }
    let plays = cue.get("playCount").and_then(Value::as_i64).unwrap_or(1);
    plays.saturating_sub(1).max(0) as u64
}

/// The fields every cue type shares.
fn common(cue: &Value, cue_type: &str) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("type".into(), json!(cue_type));
    out.insert("cue_type".into(), json!(cue_type));
    out.insert("id".into(), json!(cue_id(cue)));
    let number = cue
        .get("number")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    out.insert("number".into(), json!(number));
    out.insert(
        "name".into(),
        json!(cue.get("name").and_then(Value::as_str).unwrap_or("")),
    );
    out.insert(
        "notes".into(),
        json!(cue.get("notes").and_then(Value::as_str).unwrap_or("")),
    );
    out.insert("color".into(), json!(color(cue)));
    out.insert("pre_wait_ms".into(), json!(ms_or_zero(cue, "preWait")));
    out.insert("post_wait_ms".into(), json!(ms_or_zero(cue, "postWait")));
    out.insert("continue_mode".into(), json!(continue_mode(cue)));
    // QLab arms a cue; Cued disables it.
    let armed = cue.get("armed").and_then(Value::as_bool).unwrap_or(true);
    out.insert("is_disabled".into(), json!(!armed));
    out
}

/// Append an explanatory line to a cue's notes without losing what is there.
fn add_note(cue_json: &mut Map<String, Value>, extra: &str) {
    let existing = cue_json
        .get("notes")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let combined = if existing.is_empty() {
        extra.to_string()
    } else {
        format!("{existing}\n\n{extra}")
    };
    cue_json.insert("notes".into(), json!(combined));
}

// ---------------------------------------------------------------------------
// Media paths
// ---------------------------------------------------------------------------

/// Bundle-relative media path, across QLab 4 and 5 — the first of
/// [`media_path_candidates`].
pub fn media_path(cue: &Value) -> Option<String> {
    media_path_candidates(cue).into_iter().next()
}

/// Every plausible location of a cue's media file, best first.
///
/// QLab 5 wraps the target in an `F53Alias` carrying `relativePath`; QLab 4
/// uses an `NSURL` (percent-encoded, relative or absolute). Media that lives
/// *outside* the bundle — common in QLab 4 shows that were never bundled —
/// only resolves through its absolute `lastKnownPath`, so that is kept as a
/// candidate too. The importer picks the first one that exists on disk.
pub fn media_path_candidates(cue: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |p: String| {
        if !p.is_empty() && !out.contains(&p) {
            out.push(p);
        }
    };
    let Some(target) = cue.get("fileTarget") else {
        return Vec::new();
    };
    if let Some(rel) = target.get("relativePath").and_then(Value::as_str) {
        push(rel.to_string());
    }
    if target.get("__class__").and_then(Value::as_str) == Some("NSURL") {
        if let Some(url) = target.get("relative").and_then(Value::as_str) {
            let path = percent_decode(url.strip_prefix("file://").unwrap_or(url));
            // "file://localhost/Users/…" is a valid absolute file URL too.
            let path = path
                .strip_prefix("localhost")
                .map(str::to_string)
                .unwrap_or(path);
            if is_absolute(&path) {
                push(relative_from_absolute(&path));
                push(path);
            } else {
                push(path);
            }
        }
    }
    if let Some(last_known) = target.get("lastKnownPath").and_then(Value::as_str) {
        push(relative_from_absolute(last_known));
        push(last_known.to_string());
    }
    out
}

fn is_absolute(path: &str) -> bool {
    path.starts_with('/') || path.as_bytes().get(1) == Some(&b':') // C:\…
}

/// Decode `%XX` escapes (NSURL stores "Cue%201.aif"). Invalid escapes and
/// non-UTF-8 results are left as they were.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            // Byte-level parse: slicing the &str here could split a UTF-8 char.
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(b) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

fn relative_from_absolute(path: &str) -> String {
    let normalised = path.replace('\\', "/");
    let lower = normalised.to_lowercase();
    for folder in ["/audio/", "/video/", "/midi file/", "/midi/"] {
        if let Some(index) = lower.rfind(folder) {
            return normalised[index + 1..].to_string();
        }
    }
    normalised
        .rsplit('/')
        .next()
        .unwrap_or(&normalised)
        .to_string()
}

// ---------------------------------------------------------------------------
// Audio levels
// ---------------------------------------------------------------------------

/// Linear gain at a crosspoint of an `AudioLevelMatrix`.
fn crosspoint(matrix: &Value, row: i64, column: i64) -> Option<f64> {
    let entries = matrix.get("entries")?;
    let values: Vec<&Value> = match entries {
        Value::Object(map) => map.values().collect(),
        Value::Array(items) => items.iter().collect(),
        _ => return None,
    };
    for entry in values {
        if entry.get("row").and_then(Value::as_i64) == Some(row)
            && entry.get("column").and_then(Value::as_i64) == Some(column)
        {
            let initial = entry
                .get("initialLevel")
                .and_then(Value::as_f64)
                .unwrap_or(1.0);
            let trim = entry
                .get("trimLevel")
                .and_then(Value::as_f64)
                .unwrap_or(1.0);
            return Some(initial * trim);
        }
    }
    None
}

/// Master level in dB. QLab silence (0.0 linear) maps to Cued's -60 floor; a
/// missing matrix means unity. This is the level a following Fade ramps *from*,
/// so a wrong value here silently breaks fade-ins.
pub fn master_db(cue: &Value) -> f64 {
    let Some(matrix) = cue.get("levels") else {
        return 0.0;
    };
    match crosspoint(matrix, 0, 0) {
        None => 0.0,
        Some(gain) if gain <= 0.0 => -60.0,
        Some(gain) => (20.0 * gain.log10()).max(-60.0),
    }
}

/// The cue's own main-row output levels (row 0, columns 1 and 2) as
/// `(pan, gain_db)`: QLab "pans" a cue by lowering one output column, and
/// lowering both turns the whole cue down. `None` without both columns.
fn matrix_pan_and_gain(cue: &Value) -> Option<(f64, f64)> {
    let matrix = cue.get("levels")?;
    let left = crosspoint(matrix, 0, 1)?;
    let right = crosspoint(matrix, 0, 2)?;
    let loudest = left.max(right);
    let gain_db = if loudest <= 0.0 {
        -60.0
    } else {
        (20.0 * loudest.log10()).clamp(-60.0, 0.0)
    };
    Some((pan_from_lr(left, right), gain_db))
}

// ---------------------------------------------------------------------------
// Per-type mappings
// ---------------------------------------------------------------------------

pub fn audio(cue: &Value, pan_starts: &std::collections::HashMap<String, f64>) -> Value {
    let mut out = common(cue, "audio");
    out.insert("file_path".into(), json!(media_path(cue)));
    let (matrix_pan, output_gain_db) = matrix_pan_and_gain(cue).unwrap_or((0.0, 0.0));
    let volume = (master_db(cue) + output_gain_db).max(-60.0);
    out.insert("volume_db".into(), json!(volume));
    // A following pan fade's start position wins over the cue's own matrix.
    let pan = pan_starts.get(&cue_id(cue)).copied().unwrap_or(matrix_pan);
    out.insert("pan".into(), json!(pan));
    out.insert("fade_in_ms".into(), Value::Null);
    out.insert("fade_in_curve".into(), Value::Null);
    out.insert("fade_out_ms".into(), Value::Null);
    out.insert("fade_out_curve".into(), Value::Null);
    out.insert("start_time_ms".into(), json!(ms(cue, "startTime")));
    out.insert("end_time_ms".into(), json!(ms(cue, "endTime")));
    out.insert("loop_count".into(), json!(loop_count(cue)));
    out.insert("output_patch_id".into(), Value::Null);
    out.insert(
        "rate".into(),
        json!(cue.get("rate").and_then(Value::as_f64).unwrap_or(1.0)),
    );
    Value::Object(out)
}

pub fn video(cue: &Value) -> Value {
    let mut out = common(cue, "video");
    out.insert("file_path".into(), json!(media_path(cue)));
    // A video's audio level lives in the same matrix as an Audio cue's; it was
    // previously forced to unity, so a muted QLab video played at full volume.
    let output_gain_db = matrix_pan_and_gain(cue).map(|(_, g)| g).unwrap_or(0.0);
    out.insert(
        "volume_db".into(),
        json!((master_db(cue) + output_gain_db).max(-60.0)),
    );
    out.insert("start_time_ms".into(), json!(ms(cue, "startTime")));
    out.insert("end_time_ms".into(), json!(ms(cue, "endTime")));
    out.insert("loop_count".into(), json!(loop_count(cue)));
    out.insert("output_patch_id".into(), Value::Null);
    Value::Object(out)
}

pub fn camera(cue: &Value, patches: &Patches) -> Value {
    let mut out = common(cue, "camera");
    let device = patches.camera_device(cue.get("cameraPatchID").and_then(Value::as_str));
    out.insert(
        "source".into(),
        json!({ "kind": "device", "id": device, "name": device }),
    );
    if !device.is_empty() {
        add_note(
            &mut out,
            &format!(
                "[QLab camera patch: \"{device}\" — a macOS capture device name; \
                      re-pick the camera on Windows or Linux]"
            ),
        );
    }
    Value::Object(out)
}

pub fn memo(cue: &Value, text: &str) -> Value {
    let mut out = common(cue, "memo");
    out.insert("memo_text".into(), json!(text));
    Value::Object(out)
}

pub fn wait(cue: &Value) -> Value {
    let mut out = common(cue, "wait");
    out.insert(
        "wait_duration_ms".into(),
        json!(ms_or_zero(cue, "duration")),
    );
    Value::Object(out)
}

/// Start / Pause / Load / Reset / Goto / Arm / Disarm — one Cued type each.
pub fn control(cue: &Value, cue_type: &str) -> Value {
    let mut out = common(cue, cue_type);
    out.insert("target_cue_ids".into(), json!(target_ids(cue)));
    out.insert("target_cue_numbers".into(), json!(Vec::<String>::new()));
    Value::Object(out)
}

// ---------------------------------------------------------------------------
// Triggers
// ---------------------------------------------------------------------------

/// `true` when the cue has an enabled QLab wall-clock trigger.
///
/// The archive's wall-clock key names are not documented (they are not in the
/// OSC dictionary) and no sample file has been decoded yet, so the time and
/// days are *not* mapped — only the presence is detected, by an enabled
/// `wallClock…Trigger…`/`…Enabled` key, so the import report can say so.
pub fn has_wallclock_trigger(cue: &Value) -> bool {
    cue.as_object().is_some_and(|o| {
        o.iter().any(|(k, v)| {
            let k = k.to_lowercase();
            k.starts_with("wallclock")
                && (k.contains("trigger") || k.contains("enabled"))
                && flag(v) == Some(true)
        })
    })
}

/// A QLab-style enable flag: `true`, a non-zero number, or "enabled".
fn flag(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_i64().map(|i| i != 0),
        Value::String(s) => Some(matches!(
            s.to_lowercase().as_str(),
            "enabled" | "on" | "true" | "yes" | "1"
        )),
        _ => None,
    }
}

/// The cue's MIDI trigger as a Cued `MidiTrigger` JSON, if it has one.
///
/// QLab's AppleScript dictionary documents the pieces — an enable flag, the
/// command (note on/off, key pressure, control change, program change,
/// channel pressure; pitch bend cannot trigger), byte one, byte two, and a
/// channel where 0 = the workspace channel and −1 = any — but not the archive
/// keys, so the likely spellings are tried. A note trigger fires on any
/// velocity, as QLab's default does; a controller keeps its value.
pub fn midi_trigger(cue: &Value) -> Option<Value> {
    let enabled = first_key(cue, &["midiTrigger", "midiTriggerEnabled"]).and_then(flag);
    if enabled == Some(false) {
        return None;
    }
    let command = first_key(
        cue,
        &["midiCommand", "midiTriggerCommand", "midiTriggerStatus"],
    )?;
    let kind = match command {
        Value::String(s) => match s.to_lowercase().replace([' ', '-'], "_").as_str() {
            "note_on" => "note_on",
            "note_off" => "note_off",
            "control_change" => "control_change",
            "program_change" => "program_change",
            "key_pressure" | "aftertouch" => "key_pressure",
            "channel_pressure" => "channel_pressure",
            _ => return None,
        },
        other => {
            let n = other.as_i64()?;
            // A full status byte, or QLab's 0-based voice index (as on MIDI cues).
            let index = if n >= 0x80 { (n >> 4) - 8 } else { n };
            match index {
                0 => "note_off",
                1 => "note_on",
                2 => "key_pressure",
                3 => "control_change",
                4 => "program_change",
                5 => "channel_pressure",
                _ => return None, // pitch bend / unknown: QLab can't trigger on it either
            }
        }
    };
    if enabled.is_none()
        && first_key(
            cue,
            &[
                "midiByteOne",
                "midiByte1",
                "midiTriggerByte1",
                "midiTriggerByteOne",
            ],
        )
        .is_none()
    {
        // A bare default command with no flag and no data is not a trigger.
        return None;
    }
    let data1 = int_key(
        cue,
        &[
            "midiByteOne",
            "midiByte1",
            "midiTriggerByte1",
            "midiTriggerByteOne",
        ],
    )
    .unwrap_or(0)
    .clamp(0, 127);
    let data2 = match kind {
        "control_change" => int_key(
            cue,
            &[
                "midiByteTwo",
                "midiByte2",
                "midiTriggerByte2",
                "midiTriggerByteTwo",
            ],
        )
        .map(|v| v.clamp(0, 127)),
        _ => None,
    };
    let channel = match int_key(cue, &["midiTriggerChannel", "midiChannel"]).unwrap_or(0) {
        c @ 1..=16 => c,
        _ => 0, // −1 = any; 0 = the workspace channel, which Cued has no setting for → any
    };
    Some(json!({ "message_type": kind, "channel": channel, "data1": data1, "data2": data2 }))
}

/// Keys Cued keeps for itself (mirrors `src/lib/hotkeys.ts`).
const RESERVED_HOTKEYS: [&str; 17] = [
    "Space",
    "Escape",
    "Enter",
    "Tab",
    "Backspace",
    "Delete",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "S",
    "P",
    "[",
    "]",
    "F5",
    "F9",
    " ",
];

/// The cue's hotkey trigger as a Cued combo ("Shift+A", "F1"), or an
/// explanation of why it could not be kept.
pub fn hotkey(cue: &Value) -> Option<Result<String, String>> {
    let enabled = first_key(cue, &["hotkeyTrigger", "hotkeyTriggerEnabled"]).and_then(flag);
    if enabled == Some(false) {
        return None;
    }
    let raw = [
        "hotkey",
        "hotkeyString",
        "hotkeyCharacter",
        "hotkeyCharacters",
        "keyEquivalent",
        "triggerKey",
    ]
    .iter()
    .find_map(|k| cue.get(*k).and_then(Value::as_str))
    .filter(|s| !s.is_empty())?;
    let mods = int_key(
        cue,
        &[
            "hotkeyModifiers",
            "hotkeyModifierFlags",
            "keyEquivalentModifierMask",
            "modifierFlags",
        ],
    )
    .unwrap_or(0);
    // NSEvent modifier flags.
    let (shift, ctrl, alt, cmd) = (
        mods & (1 << 17) != 0,
        mods & (1 << 18) != 0,
        mods & (1 << 19) != 0,
        mods & (1 << 20) != 0,
    );
    let mut chars = raw.chars();
    let first = chars.next()?;
    let key = if chars.next().is_none() {
        let code = first as u32;
        match code {
            // NSF1FunctionKey … NSF35FunctionKey
            0xF704..=0xF726 => format!("F{}", code - 0xF704 + 1),
            0xF700 => "ArrowUp".into(),
            0xF701 => "ArrowDown".into(),
            0xF702 => "ArrowLeft".into(),
            0xF703 => "ArrowRight".into(),
            0x20 => "Space".into(),
            0x0D | 0x03 => "Enter".into(),
            0x1B => "Escape".into(),
            _ => first.to_uppercase().collect(),
        }
    } else {
        raw.to_string()
    };
    if ctrl || cmd {
        return Some(Err(format!(
            "QLab hotkey uses Cmd/Ctrl ({key}) — Cued keeps those for menus; pick another key"
        )));
    }
    let mut combo = Vec::new();
    if alt {
        combo.push("Alt".to_string());
    }
    if shift {
        combo.push("Shift".to_string());
    }
    combo.push(key.clone());
    let combo = combo.join("+");
    if !combo.contains('+') && RESERVED_HOTKEYS.contains(&combo.as_str()) {
        return Some(Err(format!(
            "QLab hotkey \"{combo}\" is a Cued transport key (GO / Stop / Pause) — not imported"
        )));
    }
    Some(Ok(combo))
}

/// Record every cue's number against its (normalised) id.
pub fn collect_numbers(cue: &Value, out: &mut std::collections::HashMap<String, String>) {
    if let (Some(id), Some(number)) = (
        cue.get("uniqueID").and_then(Value::as_str),
        cue.get("number")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty()),
    ) {
        out.insert(normalise_id(id), number.to_string());
    }
    for child in cue
        .get("cues")
        .and_then(Value::as_array)
        .unwrap_or(&Vec::new())
    {
        collect_numbers(child, out);
    }
}

/// A QLab Target cue → Cued Target cue.
///
/// Its own `cueTargetUniqueID` is the cue being retargeted (as for every
/// other cue). The *new* target's key is not in QLab's documentation, so the
/// likely spellings are tried, then `targetCueNumber`. A new target that is
/// the retargeted cue itself is rejected — that is the cue, not its target.
/// Returns the cue and whether a new target was found.
pub fn target(cue: &Value, numbers: &std::collections::HashMap<String, String>) -> (Value, bool) {
    let mut out = common(cue, "target");
    let retargeted = target_ids(cue);
    out.insert("target_cue_ids".into(), json!(retargeted));
    out.insert("target_cue_numbers".into(), json!(Vec::<String>::new()));

    let retargeted_number = retargeted.first().and_then(|id| numbers.get(id)).cloned();
    let id_keys = [
        "newTargetUniqueID",
        "newCueTargetUniqueID",
        "targetTargetUniqueID",
        "targetCueTargetUniqueID",
        "retargetUniqueID",
        "newTargetID",
    ];
    let new_id = id_keys
        .iter()
        .filter_map(|k| cue.get(*k).and_then(Value::as_str))
        .find(|s| !s.is_empty())
        .map(normalise_id)
        .filter(|id| !retargeted.contains(id));
    // QLab's AppleScript calls it `assigned number`.
    let new_number = [
        "assignedNumber",
        "assignedCueNumber",
        "newTargetCueNumber",
        "targetCueNumber",
    ]
    .iter()
    .filter_map(|k| cue.get(*k).and_then(Value::as_str))
    .find(|s| !s.is_empty())
    .filter(|n| Some(*n) != retargeted_number.as_deref())
    .map(str::to_string);

    let (ids, nums) = match (new_id, new_number) {
        (Some(id), _) => {
            let n = numbers.get(&id).cloned().into_iter().collect::<Vec<_>>();
            (vec![id], n)
        }
        // Numbers resolve to ids when the workspace loads.
        (None, Some(n)) => (Vec::new(), vec![n]),
        (None, None) => (Vec::new(), Vec::new()),
    };
    let resolved = !ids.is_empty() || !nums.is_empty();
    out.insert("new_target_cue_ids".into(), json!(ids));
    out.insert("new_target_cue_numbers".into(), json!(nums));
    if !resolved {
        add_note(
            &mut out,
            "[QLab Target cue: the new target could not be read — set it in the Inspector]",
        );
    }
    (Value::Object(out), resolved)
}

/// A QLab Light cue whose commands were translated by
/// [`super::lights::LightRig::targets`]. The original command text is kept in
/// the notes for reference.
pub fn light(cue: &Value, targets: Vec<Value>, text: &str, skipped: &[String]) -> Value {
    let mut out = common(cue, "light");
    out.insert("targets".into(), json!(targets));
    let (shapes, _) = fade_shapes(cue);
    let curve = shapes
        .as_ref()
        .and_then(|s| s["up"]["kind"].as_str())
        .filter(|k| matches!(*k, "linear" | "s_curve" | "exponential"))
        .unwrap_or("s_curve")
        .to_string();
    out.insert(
        "fade".into(),
        json!({ "duration_ms": ms_or_zero(cue, "duration"), "curve": curve }),
    );
    if !text.trim().is_empty() {
        add_note(&mut out, &format!("[QLab light commands]\n{}", text.trim()));
    }
    if !skipped.is_empty() {
        add_note(
            &mut out,
            &format!("[Not translated]\n{}", skipped.join("\n")),
        );
    }
    Value::Object(out)
}

pub fn stop(cue: &Value) -> Value {
    let mut out = common(cue, "stop");
    out.insert("target_cue_ids".into(), json!(target_ids(cue)));
    out.insert("target_cue_numbers".into(), json!(Vec::<String>::new()));
    // QLab's Stop uses the target's own fade time; Cued's soft stop matches.
    out.insert("hard_stop_mode".into(), json!(false));
    Value::Object(out)
}

pub fn devamp(cue: &Value) -> Value {
    let mut out = common(cue, "devamp");
    out.insert("target_cue_ids".into(), json!(target_ids(cue)));
    out.insert("target_cue_numbers".into(), json!(Vec::<String>::new()));
    out.insert(
        "stop_at_end".into(),
        json!(cue
            .get("stopTargetWhenDone")
            .and_then(Value::as_bool)
            .unwrap_or(false)),
    );
    Value::Object(out)
}

pub fn script(cue: &Value) -> Value {
    let mut out = common(cue, "script");
    out.insert("command".into(), json!(""));
    out.insert("args".into(), json!(Vec::<String>::new()));
    out.insert("working_dir".into(), Value::Null);
    out.insert("timeout_ms".into(), json!(30_000));
    // Disarmed on purpose: a cue that silently did nothing would be worse.
    out.insert("is_disabled".into(), json!(true));
    let source = cue.get("source").and_then(Value::as_str).unwrap_or("");
    add_note(
        &mut out,
        &format!(
            "[QLab AppleScript — no command-line equivalent; rewrite this as an \
             executable + arguments, then re-arm the cue]\n\n{source}"
        ),
    );
    Value::Object(out)
}

/// Type an OSC argument the way QLab's single message string implies.
fn osc_arg(token: &str) -> Value {
    if let Ok(int) = token.parse::<i64>() {
        return json!({ "type": "int", "value": int });
    }
    if let Ok(float) = token.parse::<f64>() {
        return json!({ "type": "float", "value": float });
    }
    json!({ "type": "str", "value": token })
}

/// Split a QLab OSC string into tokens, honouring double quotes so
/// `/say "hello world"` is one string argument, not two. The flag marks a
/// quoted token: `"42"` stays a string rather than becoming an int.
fn osc_tokens(raw: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut was_quoted = false;
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if in_quotes => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            '"' => {
                in_quotes = !in_quotes;
                was_quoted = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if !current.is_empty() || was_quoted {
                    out.push((std::mem::take(&mut current), was_quoted));
                }
                was_quoted = false;
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() || was_quoted {
        out.push((current, was_quoted));
    }
    out
}

pub fn osc(cue: &Value, patches: &Patches) -> Value {
    let mut out = common(cue, "osc");
    let raw = cue
        .get("oscString")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let patch_id = patches.osc_patch(cue.get("networkPatchID").and_then(Value::as_str));
    let tokens = osc_tokens(&raw);
    let mut parts = tokens.iter();
    let messages = match parts.next() {
        Some((address, _)) => json!([{
            "patch_id": patch_id,
            "address": address,
            "args": parts
                .map(|(t, quoted)| if *quoted { json!({ "type": "str", "value": t }) } else { osc_arg(t) })
                .collect::<Vec<_>>(),
        }]),
        None => json!([]),
    };
    // Not trimmed: a trailing CR/LF is often part of a device's text protocol.
    let text = cue
        .get("plainTextString")
        .and_then(Value::as_str)
        .unwrap_or("");
    let hex = cue
        .get("hexCodesString")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    // A QLab Network cue sends exactly one kind of payload. With no OSC string,
    // a plain-text or hex payload is the message — import it as a raw UDP
    // datagram to the same patch instead of dropping it.
    let messages = if raw.is_empty() && !text.trim().is_empty() {
        json!([{ "patch_id": patch_id, "address": "", "args": [], "kind": "udp_text", "payload": text }])
    } else if raw.is_empty() && !hex.is_empty() {
        json!([{ "patch_id": patch_id, "address": "", "args": [], "kind": "udp_hex", "payload": hex }])
    } else {
        if !text.trim().is_empty() || !hex.is_empty() {
            add_note(
                &mut out,
                &format!("[QLab also held a raw UDP payload here (text: \"{text}\", hex: \"{hex}\") \
                          — imported the OSC message; switch the message to UDP if that was the live one]"),
            );
        }
        messages
    };
    out.insert("messages".into(), messages);
    Value::Object(out)
}

/// QLab's voice-message index follows the MIDI status nibbles
/// (0x8 note off … 0xE pitch bend).
fn midi_message_type(status: i64) -> Option<&'static str> {
    match status {
        0 => Some("note_off"),
        1 => Some("note_on"),
        2 => Some("key_pressure"),
        3 => Some("control_change"),
        4 => Some("program_change"),
        5 => Some("channel_pressure"),
        6 => Some("pitch_bend"),
        _ => None,
    }
}

/// First of several candidate keys that is present. QLab's OSC dictionary
/// names these properties; the archive keys are tried under both spellings.
fn first_key<'a>(cue: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter()
        .find_map(|k| cue.get(*k).filter(|v| !v.is_null()))
}

fn int_key(cue: &Value, keys: &[&str]) -> Option<i64> {
    first_key(cue, keys).and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
}

/// A QLab cue-number field (string or number) as MSC ASCII.
fn str_key(cue: &Value, keys: &[&str]) -> String {
    match first_key(cue, keys) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// Base message every MIDI message JSON carries.
fn midi_base(port: String, kind: &str, channel: i64) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("port_name".into(), json!(port));
    m.insert("message_type".into(), json!(kind));
    m.insert("channel".into(), json!(channel.clamp(1, 16)));
    m.insert("data1".into(), json!(0));
    m.insert("data2".into(), json!(0));
    m
}

pub fn midi(cue: &Value, patches: &Patches) -> Value {
    let mut out = common(cue, "midi");
    let port = patches.midi_port(cue.get("midiPatchID").and_then(Value::as_str));
    let channel = cue.get("channel").and_then(Value::as_i64).unwrap_or(1);

    // QLab: messageType 1 = voice, 2 = MIDI Show Control, 3 = SysEx. An MSC or
    // SysEx cue still carries a (default) voice `status`, so this must be
    // checked first or the cue would import as a stray Note On.
    match int_key(cue, &["messageType", "midiMessageType"]).unwrap_or(1) {
        2 => {
            let mut m = midi_base(port, "msc", channel);
            m.insert(
                "msc_device_id".into(),
                json!(int_key(cue, &["deviceID", "mscDeviceID", "deviceId"])
                    .unwrap_or(0)
                    .clamp(0, 127)),
            );
            m.insert(
                "msc_command_format".into(),
                json!(int_key(cue, &["commandFormat", "mscCommandFormat"])
                    .unwrap_or(1)
                    .clamp(0, 127)),
            );
            let cmd_byte = int_key(cue, &["command", "mscCommand"]).unwrap_or(1);
            let command = u8::try_from(cmd_byte)
                .ok()
                .and_then(crate::cue::midi_cue::MscCommand::from_byte);
            if command.is_none() {
                add_note(
                    &mut out,
                    &format!(
                        "[QLab MSC command {cmd_byte} (e.g. TIMED_GO / standby / sequence) \
                     has no Cued equivalent — imported as GO, check it]"
                    ),
                );
            }
            m.insert(
                "msc_command".into(),
                json!(command.unwrap_or(crate::cue::midi_cue::MscCommand::Go)),
            );
            m.insert(
                "msc_q_number".into(),
                json!(str_key(cue, &["qNumber", "mscQNumber"])),
            );
            m.insert(
                "msc_q_list".into(),
                json!(str_key(cue, &["qList", "mscQList"])),
            );
            m.insert(
                "msc_q_path".into(),
                json!(str_key(cue, &["qPath", "mscQPath"])),
            );
            m.insert(
                "msc_macro".into(),
                json!(int_key(cue, &["macro", "mscMacro"])
                    .unwrap_or(0)
                    .clamp(0, 127)),
            );
            m.insert(
                "msc_control".into(),
                json!(int_key(cue, &["control", "mscControl"])
                    .unwrap_or(0)
                    .clamp(0, 16383)),
            );
            m.insert(
                "msc_value".into(),
                json!(int_key(cue, &["value", "mscValue"])
                    .unwrap_or(0)
                    .clamp(0, 16383)),
            );
            out.insert("messages".into(), json!([Value::Object(m)]));
            return Value::Object(out);
        }
        3 => {
            let hex = str_key(cue, &["sysexMessage", "sysexString", "sysex", "rawString"]);
            let mut m = midi_base(port, "sysex", channel);
            if crate::cue::midi_cue::parse_sysex_hex(&hex).is_none() {
                add_note(
                    &mut out,
                    "[QLab SysEx message could not be read — re-enter the hex]",
                );
            }
            m.insert("sysex_hex".into(), json!(hex));
            out.insert("messages".into(), json!([Value::Object(m)]));
            return Value::Object(out);
        }
        _ => {}
    }

    let status = cue.get("status").and_then(Value::as_i64).unwrap_or(-1);
    let Some(kind) = midi_message_type(status) else {
        out.insert("messages".into(), json!([]));
        add_note(
            &mut out,
            &format!("[QLab MIDI message type {status} has no Cued equivalent — not converted]"),
        );
        return Value::Object(out);
    };
    let mut data1 = cue.get("byte1").and_then(Value::as_i64).unwrap_or(0);
    let mut data2 = cue.get("byte2").and_then(Value::as_i64).unwrap_or(0);
    if kind == "control_change" && data1 == 0 {
        if let Some(number) = cue.get("controlNumber").and_then(Value::as_i64) {
            if number != 0 {
                data1 = number;
                data2 = cue.get("controlValue").and_then(Value::as_i64).unwrap_or(0);
            }
        }
    }
    let mut m = midi_base(port, kind, channel);
    m.insert("data1".into(), json!(data1.clamp(0, 127)));
    m.insert("data2".into(), json!(data2.clamp(0, 127)));
    if kind == "pitch_bend" {
        // `byteCombo` is QLab's 14-bit value (0 … 16383, 8192 = centre).
        let raw = int_key(cue, &["byteCombo"])
            .unwrap_or((data1.clamp(0, 127)) | (data2.clamp(0, 127) << 7));
        m.insert("bend".into(), json!((raw.clamp(0, 16383) - 8192)));
    }
    // QLab's MIDI fade (OSC dictionary: `doFade`, `endValue` 0–127 or
    // 0–16383 for pitch bend, the cue's `duration`): Control Change, key /
    // channel pressure and pitch bend only, as in Cued.
    let fades = matches!(
        kind,
        "control_change" | "key_pressure" | "channel_pressure" | "pitch_bend"
    );
    if fades && cue.get("doFade").and_then(flag).unwrap_or(false) {
        let end = int_key(cue, &["endValue"]).unwrap_or(0);
        let end = if kind == "pitch_bend" {
            end.clamp(0, 16383) - 8192
        } else {
            end.clamp(0, 127)
        };
        m.insert(
            "fade".into(),
            json!({
                "duration_ms": ms_or_zero(cue, "duration"),
                "end_value": end,
                "curve": "linear",
            }),
        );
    }
    out.insert("messages".into(), json!([Value::Object(m)]));
    Value::Object(out)
}

pub fn midi_file(cue: &Value, patches: &Patches) -> Value {
    let mut out = common(cue, "midi_file");
    out.insert("file_path".into(), json!(media_path(cue)));
    out.insert(
        "port_name".into(),
        json!(patches.midi_port(cue.get("midiPatchID").and_then(Value::as_str))),
    );
    out.insert(
        "playback_rate".into(),
        json!(cue
            .get("playbackRate")
            .and_then(Value::as_f64)
            .unwrap_or(1.0)),
    );
    Value::Object(out)
}

pub fn titles(cue: &Value) -> Value {
    let mut out = common(cue, "text");
    let font = cue
        .get("lastSeenFontNames")
        .and_then(Value::as_array)
        .and_then(|fonts| fonts.first())
        .and_then(Value::as_str)
        .unwrap_or("Helvetica");
    out.insert(
        "text".into(),
        json!(cue
            .get("titlesAttributedString")
            .and_then(Value::as_str)
            .unwrap_or("")),
    );
    out.insert("font".into(), json!(font));
    out.insert("font_size".into(), json!(48));
    out.insert("text_color".into(), json!("#FFFFFF"));
    out.insert("position".into(), json!("center"));
    out.insert("display_duration_ms".into(), json!(ms(cue, "duration")));
    Value::Object(out)
}

pub fn mic(cue: &Value) -> Value {
    let mut out = common(cue, "mic");
    let count = cue
        .get("channels")
        .and_then(Value::as_i64)
        .unwrap_or(1)
        .max(1);
    let offset = cue
        .get("channelOffset")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let channels: Vec<i64> = (offset..offset + count).collect();
    out.insert("input_patch_id".into(), Value::Null);
    out.insert("input_channels".into(), json!(channels));
    out.insert("output_patch_id".into(), Value::Null);
    out.insert("volume_db".into(), json!(master_db(cue)));
    out.insert("pan".into(), json!(0.0));
    out.insert("fade_in_ms".into(), Value::Null);
    out.insert("fade_in_curve".into(), Value::Null);
    out.insert("fade_out_ms".into(), Value::Null);
    out.insert("fade_out_curve".into(), Value::Null);
    add_note(
        &mut out,
        "[Input Patch not set — QLab's audio input patch has no Cued equivalent \
         to import; pick one in the Mic tab]",
    );
    Value::Object(out)
}

// ---------------------------------------------------------------------------
// Fade
// ---------------------------------------------------------------------------

/// The `live` fade entries a QLab Fade cue actually animates.
fn live_fade_entries(cue: &Value) -> Vec<&Value> {
    let Some(entries) = cue.pointer("/fade/entries") else {
        return Vec::new();
    };
    let values: Vec<&Value> = match entries {
        Value::Object(map) => map.values().collect(),
        Value::Array(items) => items.iter().collect(),
        _ => return Vec::new(),
    };
    values
        .into_iter()
        .filter(|e| e.get("live").and_then(Value::as_bool).unwrap_or(false))
        .collect()
}

fn linear_to_db(gain: f64) -> f64 {
    if gain <= 0.0 {
        -60.0
    } else {
        (20.0 * gain.log10()).max(-60.0)
    }
}

/// Target master level in dB, or `None` when the fade does not touch the
/// master crosspoint (a pan or geometry fade).
fn fade_target_db(cue: &Value) -> Option<f64> {
    live_fade_entries(cue)
        .into_iter()
        .find(|e| {
            e.get("row").and_then(Value::as_i64) == Some(0)
                && e.get("column").and_then(Value::as_i64) == Some(0)
        })
        .map(|e| linear_to_db(e.get("endValue").and_then(Value::as_f64).unwrap_or(1.0)))
}

/// Cued pan (-1 left … +1 right) from a linear left/right output pair.
fn pan_from_lr(left: f64, right: f64) -> f64 {
    let total = left + right;
    if total <= 0.0 {
        0.0
    } else {
        ((right - left) / total).clamp(-1.0, 1.0)
    }
}

/// The live row-0 crosspoints on *output* columns, sorted left to right.
///
/// A pan fade animates those rather than the master, so the lowest active
/// column is L and the highest is R.
fn pan_entries(cue: &Value) -> Vec<&Value> {
    let mut entries: Vec<&Value> = live_fade_entries(cue)
        .into_iter()
        .filter(|e| {
            e.get("row").and_then(Value::as_i64) == Some(0)
                && e.get("column").and_then(Value::as_i64).unwrap_or(0) > 0
        })
        .collect();
    entries.sort_by_key(|e| e.get("column").and_then(Value::as_i64).unwrap_or(0));
    entries
}

/// Destination pan of a QLab pan fade, or `None` if it is not one.
fn fade_target_pan(cue: &Value) -> Option<f64> {
    let entries = pan_entries(cue);
    if entries.len() < 2 {
        return None;
    }
    let value = |e: &Value| e.get("endValue").and_then(Value::as_f64).unwrap_or(0.0);
    Some(pan_from_lr(
        value(entries[0]),
        value(entries[entries.len() - 1]),
    ))
}

/// Starting pan of a QLab pan fade.
///
/// QLab applies these at the fade's onset, which is how a cue "begins in the
/// left speaker" even though its own matrix is centred. Cued's fade reads the
/// voice's *current* pan at GO, so this is lifted onto the target cue's initial
/// pan by [`collect_pan_starts`].
fn fade_start_pan(cue: &Value) -> Option<f64> {
    let entries = pan_entries(cue);
    if entries.len() < 2 {
        return None;
    }
    let value = |e: &Value| e.get("startValue").and_then(Value::as_f64).unwrap_or(0.0);
    Some(pan_from_lr(
        value(entries[0]),
        value(entries[entries.len() - 1]),
    ))
}

/// Walk the cue tree recording each pan fade's start pan against its target,
/// so an Audio cue can inherit the position its following pan fade begins at.
pub fn collect_pan_starts(cue: &Value, out: &mut std::collections::HashMap<String, f64>) {
    if cue.get("__class__").and_then(Value::as_str) == Some("FadeCue") {
        if let (Some(pan), Some(target)) = (fade_start_pan(cue), cue.get("cueTargetUniqueID")) {
            if let Some(id) = target.as_str().filter(|s| !s.is_empty()) {
                out.entry(normalise_id(id)).or_insert(pan);
            }
        }
    }
    for child in cue
        .get("cues")
        .and_then(Value::as_array)
        .unwrap_or(&Vec::new())
    {
        collect_pan_starts(child, out);
    }
}

fn normalise_id(id: &str) -> String {
    uuid::Uuid::parse_str(id)
        .unwrap_or_else(|_| uuid::Uuid::new_v4())
        .to_string()
}

/// A QLab Fade cue. A pan-only fade must not move the level, hence
/// `fade_volume: false` when the master crosspoint is untouched; its Geometry
/// tab (Curve or Path mode) maps through [`geometry::map`].
pub fn fade(cue: &Value, outputs: &VideoOutputs) -> Value {
    let mut out = common(cue, "fade");
    let target_db = fade_target_db(cue);
    let target_pan = fade_target_pan(cue);
    out.insert("target_cue_ids".into(), json!(target_ids(cue)));
    out.insert("target_cue_numbers".into(), json!(Vec::<String>::new()));
    out.insert("target_volume_db".into(), json!(target_db.unwrap_or(0.0)));
    out.insert("target_brightness_pct".into(), json!(100.0));
    out.insert("target_pan".into(), json!(target_pan));
    out.insert("fade_volume".into(), json!(target_db.is_some()));
    out.insert(
        "fade_duration_ms".into(),
        json!(ms_or_zero(cue, "duration")),
    );
    out.insert("fade_curve".into(), json!("s_curve"));
    let (shapes, curve_note) = fade_shapes(cue);
    if let Some(shapes) = shapes {
        out.insert("fade_shapes".into(), shapes);
    }
    if let Some(n) = curve_note {
        add_note(&mut out, &n);
    }
    out.insert(
        "stop_at_end".into(),
        json!(cue
            .get("stopTargetWhenDone")
            .and_then(Value::as_bool)
            .unwrap_or(false)),
    );
    let pictures = geometry::map(cue, outputs);
    if let Some(fades) = pictures.fade_opacity {
        out.insert("fade_opacity".into(), json!(fades));
    }
    if let Some(pct) = pictures.brightness_pct {
        out.insert("target_brightness_pct".into(), json!(pct));
    }
    let moves = pictures.geometry.is_some();
    out.insert("geometry".into(), pictures.geometry.unwrap_or(Value::Null));
    for note in &pictures.notes {
        add_note(&mut out, note);
    }
    let fades_picture = pictures.fade_opacity == Some(true);
    if target_db.is_none()
        && target_pan.is_none()
        && !moves
        && !fades_picture
        && pictures.notes.is_empty()
    {
        add_note(
            &mut out,
            "[QLab fade with nothing Cued could convert — check its target and settings]",
        );
    }
    Value::Object(out)
}

// ---------------------------------------------------------------------------
// Fade curve shapes
// ---------------------------------------------------------------------------

/// QLab's rising / falling curve shapes → Cued `fade_shapes`.
///
/// QLab keeps one shape per direction (`upShape` / `downShape`, on the cue or
/// inside its `fade`) plus a lock. The documentation does not describe how a
/// shape is archived, so every plausible encoding is read:
///
/// - a name ("linear", "s-curve", "parametric", "exponential", "custom");
/// - an object carrying a kind under `type`/`kind`/`curveType`/`shape`, a
///   parametric amount, and/or control points;
/// - control points as `{x,y}` objects, `[x, y]` pairs or NSPoint strings
///   ("{0.5, 0.25}") — points are what a custom curve *is*, so they import as
///   a point curve whatever the kind code says;
/// - integer 0 (QLab's default, S-curve). Other bare integers are not
///   documented; they import as S-curve with a note rather than as a guess.
///
/// Returns `(fade_shapes JSON, note)`; `None` shapes = nothing found (the
/// default S-curve applies, which is QLab's default too).
pub fn fade_shapes(cue: &Value) -> (Option<Value>, Option<String>) {
    let fade = cue.get("fade");
    let find = |keys: &[&str]| -> Option<&Value> {
        keys.iter().find_map(|k| {
            cue.get(*k)
                .or_else(|| fade.and_then(|f| f.get(*k)))
                .filter(|v| !v.is_null())
        })
    };
    let up_raw = find(&[
        "upShape",
        "upCurve",
        "fadeUpShape",
        "curveShape",
        "fadeShape",
    ]);
    let down_raw = find(&["downShape", "downCurve", "fadeDownShape"]);
    if up_raw.is_none() && down_raw.is_none() {
        return (None, None);
    }
    let mut notes = Vec::new();
    let mut parse = |v: Option<&Value>| v.map(|v| curve_shape(v, &mut notes));
    let up = parse(up_raw);
    let down = parse(down_raw);
    let locked = find(&[
        "shapesLocked",
        "curvesLocked",
        "lockShapes",
        "lockCurves",
        "mirrored",
    ])
    .and_then(Value::as_bool);
    let (up, down) = match (up, down) {
        (Some(u), Some(d)) => (u, d),
        (Some(u), None) => (u.clone(), u),
        (None, Some(d)) => (d.clone(), d),
        (None, None) => unreachable!("one of the two was present"),
    };
    let mirrored = locked.unwrap_or(up == down);
    let note = (!notes.is_empty()).then(|| notes.join(" "));
    (
        Some(json!({ "up": up, "down": down, "mirrored": mirrored })),
        note,
    )
}

/// One QLab curve shape → Cued `CurveShape` JSON.
fn curve_shape(raw: &Value, notes: &mut Vec<String>) -> Value {
    let points = curve_points(raw);
    let kind_val = match raw {
        Value::Object(map) => ["type", "kind", "curveType", "shape", "shapeType", "style"]
            .iter()
            .find_map(|k| map.get(*k)),
        other => Some(other),
    };
    let intensity = match raw {
        Value::Object(map) => ["parameter", "intensity", "amount", "curvature", "exponent"]
            .iter()
            .find_map(|k| map.get(*k).and_then(Value::as_f64)),
        _ => None,
    };
    let kind = match kind_val {
        Some(Value::String(s)) => {
            let s = s.to_lowercase().replace(['-', '_', ' '], "");
            match s.as_str() {
                "linear" | "custom" => "linear",
                "scurve" | "s" | "default" => "s_curve",
                "parametric" => "parametric",
                "exponential" | "log" | "logarithmic" => "exponential",
                other => {
                    notes.push(format!(
                        "[QLab curve \"{other}\" not recognised — imported as S-curve]"
                    ));
                    "s_curve"
                }
            }
        }
        Some(Value::Number(n)) if n.as_i64() == Some(0) => "s_curve",
        Some(Value::Number(n)) => {
            if points.is_empty() && intensity.is_none() {
                notes.push(format!(
                    "[QLab curve code {n} is undocumented — imported as S-curve; check the fade]"
                ));
                "s_curve"
            } else {
                "parametric"
            }
        }
        _ => "s_curve",
    };
    if !points.is_empty() {
        // A point list is a custom curve, whatever the kind code says.
        return json!({ "kind": "linear", "intensity": 0.0, "points": points, "bends": [] });
    }
    let kind = if kind == "parametric" && intensity.is_none() {
        "s_curve"
    } else {
        kind
    };
    json!({
        "kind": kind,
        "intensity": intensity.unwrap_or(0.0).clamp(-10.0, 10.0),
        "points": [],
        "bends": [],
    })
}

/// Interior control points of a custom curve, normalised to 0..1 and sorted.
fn curve_points(raw: &Value) -> Vec<Value> {
    let list = match raw {
        Value::Object(map) => ["points", "controlPoints", "curvePoints", "entries"]
            .iter()
            .find_map(|k| map.get(*k)),
        Value::Array(_) => Some(raw),
        _ => None,
    };
    let items: Vec<&Value> = match list {
        Some(Value::Array(items)) => items.iter().collect(),
        Some(Value::Object(map)) => map.values().collect(),
        _ => return Vec::new(),
    };
    let mut pts: Vec<(f64, f64)> = items.into_iter().filter_map(parse_point).collect();
    if pts.is_empty() {
        return Vec::new();
    }
    // Normalise if the points are in seconds / another scale.
    let max_x = pts.iter().map(|p| p.0).fold(0.0_f64, f64::max);
    let max_y = pts.iter().map(|p| p.1).fold(0.0_f64, f64::max);
    let sx = if max_x > 1.0 { max_x } else { 1.0 };
    let sy = if max_y > 1.0 { max_y } else { 1.0 };
    pts.iter_mut().for_each(|p| {
        p.0 /= sx;
        p.1 /= sy;
    });
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    pts.into_iter()
        .filter(|(t, _)| *t > 0.0 && *t < 1.0)
        .map(|(t, v)| json!({ "t": t, "v": v.clamp(0.0, 1.0) }))
        .collect()
}

fn parse_point(v: &Value) -> Option<(f64, f64)> {
    match v {
        Value::Object(m) => {
            let x = m.get("x").or_else(|| m.get("t")).and_then(Value::as_f64)?;
            let y = m.get("y").or_else(|| m.get("v")).and_then(Value::as_f64)?;
            Some((x, y))
        }
        Value::Array(a) if a.len() >= 2 => Some((a[0].as_f64()?, a[1].as_f64()?)),
        Value::String(s) => {
            // NSPoint string: "{0.5, 0.25}"
            let inner = s.trim().trim_start_matches('{').trim_end_matches('}');
            let mut parts = inner.split(',').map(|p| p.trim().parse::<f64>());
            Some((parts.next()?.ok()?, parts.next()?.ok()?))
        }
        _ => None,
    }
}

/// The pan an Audio cue should start at, given the pan-start table.
pub fn start_pan(cue: &Value, pan_starts: &std::collections::HashMap<String, f64>) -> f64 {
    pan_starts.get(&cue_id(cue)).copied().unwrap_or(0.0)
}

/// `F53Timecode` counts ticks of 1/48,000,000 s of **real** time.
const F53_TICKS_PER_SECOND: f64 = 48_000_000.0;

/// `F53Timecode` → Cued `TcPosition` JSON.
///
/// At "video speed" (the 1000/1001 pull-down) the timecode clock runs slower
/// than real time, so real seconds must be divided by 1.001 to get the label:
/// 172,972,800,000 ticks = 3603.6 s real = exactly 01:00:00:00 at 29.97.
pub fn timecode_position(tc: Option<&Value>) -> Value {
    let Some(tc) = tc else {
        return default_position();
    };
    let framerate = tc.get("F53TimecodeFramerate");
    let fps = framerate
        .and_then(|f| f.get("F53FramerateFramesPerSecond"))
        .and_then(Value::as_i64)
        .unwrap_or(30)
        .max(1);
    let drop_frame = framerate
        .and_then(|f| f.get("F53FramerateDropFrame"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let video_speed = framerate
        .and_then(|f| f.get("F53FramerateVideoSpeed"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let Some(ticks) = tc.get("F53TimecodeCommonTicks").and_then(Value::as_f64) else {
        return default_position();
    };

    let mut seconds = ticks / F53_TICKS_PER_SECOND;
    if video_speed {
        seconds /= 1.001;
    }
    let total_frames = (seconds * fps as f64).round().max(0.0) as i64;
    let rate = match (fps, video_speed, drop_frame) {
        (30, true, true) => "29.97df",
        (30, true, false) => "29.97",
        (24, _, _) => "24",
        (25, _, _) => "25",
        _ => "30",
    };
    if rate == "29.97df" {
        // A drop-frame label skips frame numbers 00/01 every minute but the
        // tenth, so the frame count must go through the DF mapping — reading it
        // as non-drop puts the cue ~3.6 s late per hour.
        let pos = crate::engine::TcPosition::from_frame_number(
            total_frames as u64,
            crate::engine::TcRate::Fps2997Df,
        );
        return json!({
            "h": pos.hours % 24, "m": pos.minutes, "s": pos.seconds, "f": pos.frames,
            "rate": rate,
        });
    }
    // Labels use the nominal integer rate (30 for 29.97 NDF).
    json!({
        "h": (total_frames / (3600 * fps)) % 24,
        "m": (total_frames / (60 * fps)) % 60,
        "s": (total_frames / fps) % 60,
        "f": total_frames % fps,
        "rate": rate,
    })
}

fn default_position() -> Value {
    json!({ "h": 0, "m": 0, "s": 0, "f": 0, "rate": "29.97df" })
}

pub fn timecode(cue: &Value, patches: &Patches) -> Value {
    let mut out = common(cue, "timecode");
    let start = timecode_position(cue.get("startTimecode"));
    let rate = start.get("rate").cloned().unwrap_or(json!("29.97df"));
    let port = patches.midi_port(cue.get("midiPatchID").and_then(Value::as_str));
    let is_ltc = cue.get("outputType").and_then(Value::as_i64).unwrap_or(0) != 0;
    out.insert("tc_type".into(), json!(if is_ltc { "ltc" } else { "mtc" }));
    out.insert(
        "midi_port".into(),
        if port.is_empty() {
            Value::Null
        } else {
            json!(port)
        },
    );
    out.insert("output_patch_id".into(), Value::Null);
    out.insert("rate".into(), rate);
    out.insert("start_frame".into(), start);
    out.insert("end_frame".into(), Value::Null);
    Value::Object(out)
}

/// A QLab type with no Cued counterpart, kept as an explicitly named Memo.
pub fn unconvertible(cue: &Value, label: &str, detail: &str) -> Value {
    let text = if detail.is_empty() {
        format!("[{label}]")
    } else {
        format!("[{label}] {detail}")
    };
    let mut out = match memo(cue, &text) {
        Value::Object(map) => map,
        _ => unreachable!("memo always builds an object"),
    };
    let name = cue.get("name").and_then(Value::as_str).unwrap_or("");
    out.insert(
        "name".into(),
        json!(format!("[{label}] {name}").trim().to_string()),
    );
    if !detail.is_empty() {
        add_note(&mut out, detail);
    }
    Value::Object(out)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continue_mode_maps_qlabs_integers() {
        assert_eq!(
            continue_mode(&json!({ "continueMode": 0 })),
            "do_not_continue"
        );
        assert_eq!(
            continue_mode(&json!({ "continueMode": 1 })),
            "auto_continue"
        );
        assert_eq!(continue_mode(&json!({ "continueMode": 2 })), "auto_follow");
        assert_eq!(continue_mode(&json!({})), "do_not_continue");
    }

    #[test]
    fn armed_becomes_not_disabled() {
        let out = common(&json!({ "armed": false }), "memo");
        assert_eq!(out["is_disabled"], json!(true));
        let out = common(&json!({ "armed": true }), "memo");
        assert_eq!(out["is_disabled"], json!(false));
    }

    #[test]
    fn a_qlab_unique_id_is_reused_as_the_cue_id() {
        // This is what makes every control cue's target resolve for free.
        let id = "68a9990a-7835-46ae-b9b8-2e231407d2fe";
        let cue = json!({ "uniqueID": id.to_uppercase() });
        assert_eq!(cue_id(&cue), id);
        assert_eq!(target_ids(&json!({ "cueTargetUniqueID": id })), vec![id]);
    }

    #[test]
    fn infinite_loop_becomes_the_sentinel() {
        assert_eq!(
            loop_count(&json!({ "infiniteLoop": true })),
            u32::MAX as u64
        );
        assert_eq!(loop_count(&json!({ "playCount": 3 })), 2);
        assert_eq!(loop_count(&json!({})), 0);
    }

    #[test]
    fn master_level_reads_the_matrix_and_floors_silence() {
        let unity = json!({ "levels": { "entries": {
            "0": { "row": 0, "column": 0, "initialLevel": 1.0, "trimLevel": 1.0 } } } });
        assert_eq!(master_db(&unity), 0.0);

        // QLab's Mic cue really does default to silence at the master
        // crosspoint; importing it as 0 dB would put a live mic up at unity.
        let silent = json!({ "levels": { "entries": {
            "0": { "row": 0, "column": 0, "initialLevel": 0.0, "trimLevel": 1.0 } } } });
        assert_eq!(master_db(&silent), -60.0);

        assert_eq!(master_db(&json!({})), 0.0, "no matrix means unity");
    }

    #[test]
    fn output_columns_pan_and_trim_an_audio_cue() {
        let cue = json!({ "levels": { "entries": [
            { "row": 0, "column": 0, "initialLevel": 1.0 },
            { "row": 0, "column": 1, "initialLevel": 0.0 },
            { "row": 0, "column": 2, "initialLevel": 0.5 },
        ] } });
        let out = audio(&cue, &Default::default());
        assert_eq!(out["pan"], json!(1.0), "left muted = hard right");
        let vol = out["volume_db"].as_f64().unwrap();
        assert!(
            (vol + 6.02).abs() < 0.01,
            "both outputs at most -6 dB, got {vol}"
        );
    }

    #[test]
    fn a_silent_video_does_not_import_at_unity() {
        let cue = json!({ "levels": { "entries": [
            { "row": 0, "column": 0, "initialLevel": 0.0 } ] } });
        assert_eq!(video(&cue)["volume_db"], json!(-60.0));
    }

    #[test]
    fn a_qlab5_alias_gives_a_bundle_relative_path() {
        let cue = json!({ "fileTarget": { "relativePath": "audio/Intro.wav" } });
        assert_eq!(media_path(&cue).as_deref(), Some("audio/Intro.wav"));
    }

    #[test]
    fn a_qlab4_nsurl_gives_a_path_too() {
        let cue =
            json!({ "fileTarget": { "__class__": "NSURL", "relative": "file://video/A.mov" } });
        assert_eq!(media_path(&cue).as_deref(), Some("video/A.mov"));
    }

    #[test]
    fn a_percent_encoded_nsurl_is_decoded() {
        let cue = json!({ "fileTarget": { "__class__": "NSURL", "relative": "audio/Cue%201%C3%A9.aif" } });
        assert_eq!(media_path(&cue).as_deref(), Some("audio/Cue 1é.aif"));
    }

    #[test]
    fn an_absolute_nsurl_keeps_both_the_bundle_guess_and_the_absolute_path() {
        let cue = json!({ "fileTarget": { "__class__": "NSURL",
            "relative": "file:///Users/me/Sounds/audio/Rain%20loop.wav" } });
        assert_eq!(
            media_path_candidates(&cue),
            vec![
                "audio/Rain loop.wav".to_string(),
                "/Users/me/Sounds/audio/Rain loop.wav".to_string()
            ]
        );
    }

    #[test]
    fn an_absolute_bookmark_falls_back_to_the_media_folder() {
        let cue = json!({ "fileTarget": {
            "lastKnownPath": "/Users/x/Show.qlab5/audio/Cue 1.aif" } });
        assert_eq!(media_path(&cue).as_deref(), Some("audio/Cue 1.aif"));
    }

    #[test]
    fn a_script_cue_arrives_disarmed_with_its_source() {
        let cue = json!({ "source": "tell application \"QLab\"" });
        let out = script(&cue);
        assert_eq!(out["is_disabled"], json!(true));
        assert_eq!(out["command"], json!(""));
        assert!(out["notes"].as_str().unwrap().contains("tell application"));
    }

    #[test]
    fn an_osc_string_splits_into_address_and_typed_args() {
        let patches = Patches::default();
        let out = osc(&json!({ "oscString": "/cue/1/go 2 0.5 hello" }), &patches);
        let message = &out["messages"][0];
        assert_eq!(message["address"], json!("/cue/1/go"));
        assert_eq!(message["args"][0], json!({ "type": "int", "value": 2 }));
        assert_eq!(message["args"][1], json!({ "type": "float", "value": 0.5 }));
        assert_eq!(
            message["args"][2],
            json!({ "type": "str", "value": "hello" })
        );
    }

    #[test]
    fn quoted_osc_arguments_stay_whole_strings() {
        let out = osc(
            &json!({ "oscString": r#"/say "hello world" "42" 7"# }),
            &Patches::default(),
        );
        let args = &out["messages"][0]["args"];
        assert_eq!(args[0], json!({ "type": "str", "value": "hello world" }));
        assert_eq!(args[1], json!({ "type": "str", "value": "42" }));
        assert_eq!(args[2], json!({ "type": "int", "value": 7 }));
    }

    #[test]
    fn a_plain_text_network_cue_becomes_a_udp_message() {
        let out = osc(
            &json!({ "oscString": "", "plainTextString": "PWR ON\\r" }),
            &Patches::default(),
        );
        let m = &out["messages"][0];
        assert_eq!(m["kind"], json!("udp_text"));
        assert_eq!(m["payload"], json!("PWR ON\\r"));
        let msg: crate::cue::osc_types::OscMessage = serde_json::from_value(m.clone()).unwrap();
        assert_eq!(msg.to_bytes().unwrap(), b"PWR ON\r".to_vec());
    }

    #[test]
    fn an_empty_osc_string_yields_no_message() {
        let out = osc(&json!({ "oscString": "  " }), &Patches::default());
        assert_eq!(out["messages"], json!([]));
    }

    #[test]
    fn a_midi_voice_message_maps_to_a_note() {
        let cue = json!({ "status": 1, "channel": 1, "byte1": 60, "byte2": 64 });
        let message = &midi(&cue, &Patches::default())["messages"][0];
        assert_eq!(message["message_type"], json!("note_on"));
        assert_eq!(message["data1"], json!(60));
        assert_eq!(message["data2"], json!(64));
    }

    #[test]
    fn an_unsupported_midi_type_is_reported_not_faked() {
        let out = midi(&json!({ "status": 9 }), &Patches::default());
        assert_eq!(out["messages"], json!([]));
        assert!(out["notes"]
            .as_str()
            .unwrap()
            .contains("no Cued equivalent"));
    }

    #[test]
    fn a_midi_fade_comes_across() {
        let cc = json!({ "status": 3, "channel": 2, "byte1": 7, "byte2": 10,
            "doFade": true, "endValue": 100, "duration": 2.5 });
        let m = &midi(&cc, &Patches::default())["messages"][0];
        assert_eq!(
            m["fade"],
            json!({ "duration_ms": 2500, "end_value": 100, "curve": "linear" })
        );
        // And it loads as a Cued MIDI message with that fade.
        let msg: crate::cue::midi_cue::MidiMessage = serde_json::from_value(m.clone()).unwrap();
        assert_eq!(msg.active_fade().unwrap().end_value, 100);
        // Pitch bend ends are QLab's 0–16383, centred at 8192.
        let bend =
            json!({ "status": 6, "byteCombo": 0, "doFade": 1, "endValue": 16383, "duration": 1 });
        assert_eq!(
            midi(&bend, &Patches::default())["messages"][0]["fade"]["end_value"],
            json!(8191)
        );
        // No fade without the checkbox, and none on a note.
        let off = json!({ "status": 3, "byte1": 7, "doFade": false, "endValue": 100 });
        assert!(midi(&off, &Patches::default())["messages"][0]
            .get("fade")
            .is_none());
        let note = json!({ "status": 1, "byte1": 60, "doFade": true, "endValue": 100 });
        assert!(midi(&note, &Patches::default())["messages"][0]
            .get("fade")
            .is_none());
    }

    #[test]
    fn a_pitch_bend_uses_the_14_bit_combo() {
        let out = midi(
            &json!({ "status": 6, "byteCombo": 16383 }),
            &Patches::default(),
        );
        assert_eq!(out["messages"][0]["message_type"], json!("pitch_bend"));
        assert_eq!(out["messages"][0]["bend"], json!(8191));
    }

    #[test]
    fn an_msc_cue_is_not_mistaken_for_a_note_on() {
        // QLab keeps a default voice status on MSC cues.
        let cue = json!({ "messageType": 2, "status": 1, "deviceID": 1,
                          "commandFormat": 16, "command": 1, "qNumber": "5", "qList": "1" });
        let out = midi(&cue, &Patches::default());
        let m = &out["messages"][0];
        assert_eq!(m["message_type"], json!("msc"));
        assert_eq!(m["msc_command"], json!("go"));
        assert_eq!(m["msc_command_format"], json!(16));
        assert_eq!(m["msc_q_number"], json!("5"));
        // and it round-trips into a real Cued message
        let msg: crate::cue::midi_cue::MidiMessage = serde_json::from_value(m.clone()).unwrap();
        assert_eq!(msg.to_bytes()[..6], [0xF0, 0x7F, 1, 0x02, 0x10, 0x01]);
    }

    #[test]
    fn a_sysex_cue_keeps_its_hex() {
        let out = midi(
            &json!({ "messageType": 3, "sysexMessage": "F0 43 10 F7" }),
            &Patches::default(),
        );
        assert_eq!(out["messages"][0]["sysex_hex"], json!("F0 43 10 F7"));
        assert!(out["notes"].as_str().unwrap_or("").is_empty());
    }

    #[test]
    fn timecode_ticks_decode_through_the_pulldown() {
        // 172_972_800_000 ticks = 3603.6 s real = 01:00:00:00 at 29.97.
        let tc = json!({
            "F53TimecodeCommonTicks": 172_972_800_000i64,
            "F53TimecodeFramerate": {
                "F53FramerateFramesPerSecond": 30,
                "F53FramerateDropFrame": false,
                "F53FramerateVideoSpeed": true,
            },
        });
        let pos = timecode_position(Some(&tc));
        assert_eq!(
            pos,
            json!({ "h": 1, "m": 0, "s": 0, "f": 0, "rate": "29.97" })
        );
    }

    #[test]
    fn drop_frame_timecode_uses_the_df_label() {
        // One real hour at 29.97 = 107_892 frames = exactly 01:00:00;00 DF.
        let tc = json!({
            "F53TimecodeCommonTicks": 48_000_000i64 * 3600,
            "F53TimecodeFramerate": {
                "F53FramerateFramesPerSecond": 30,
                "F53FramerateDropFrame": true,
                "F53FramerateVideoSpeed": true,
            },
        });
        let pos = timecode_position(Some(&tc));
        assert_eq!(
            pos,
            json!({ "h": 1, "m": 0, "s": 0, "f": 0, "rate": "29.97df" })
        );
    }

    #[test]
    fn timecode_without_pulldown_is_read_at_face_value() {
        let tc = json!({
            "F53TimecodeCommonTicks": 48_000_000i64 * 90, // 90 s
            "F53TimecodeFramerate": {
                "F53FramerateFramesPerSecond": 25,
                "F53FramerateDropFrame": false,
                "F53FramerateVideoSpeed": false,
            },
        });
        let pos = timecode_position(Some(&tc));
        assert_eq!(
            pos,
            json!({ "h": 0, "m": 1, "s": 30, "f": 0, "rate": "25" })
        );
    }

    #[test]
    fn an_unconvertible_cue_names_itself_and_keeps_the_detail() {
        let out = unconvertible(&json!({ "name": "House" }), "QLab Light cue", "all = home");
        assert_eq!(out["cue_type"], json!("memo"));
        assert_eq!(out["name"], json!("[QLab Light cue] House"));
        assert!(out["memo_text"].as_str().unwrap().contains("all = home"));
    }

    #[test]
    fn a_target_cue_reads_its_new_target() {
        let a = "11111111-1111-1111-1111-111111111111";
        let b = "22222222-2222-2222-2222-222222222222";
        let mut numbers = std::collections::HashMap::new();
        numbers.insert(a.to_string(), "5".to_string());
        numbers.insert(b.to_string(), "9".to_string());
        let (out, ok) = target(
            &json!({ "cueTargetUniqueID": a, "newTargetUniqueID": b }),
            &numbers,
        );
        assert!(ok);
        assert_eq!(out["cue_type"], json!("target"));
        assert_eq!(out["target_cue_ids"], json!([a]));
        assert_eq!(out["new_target_cue_ids"], json!([b]));
        assert_eq!(out["new_target_cue_numbers"], json!(["9"]));
    }

    #[test]
    fn a_target_cue_number_naming_the_retargeted_cue_is_not_its_new_target() {
        let a = "11111111-1111-1111-1111-111111111111";
        let mut numbers = std::collections::HashMap::new();
        numbers.insert(a.to_string(), "5".to_string());
        let (out, ok) = target(
            &json!({ "cueTargetUniqueID": a, "targetCueNumber": "5" }),
            &numbers,
        );
        assert!(!ok, "\"5\" is the retargeted cue itself");
        assert_eq!(out["new_target_cue_numbers"], json!([]));
        let (out, ok) = target(
            &json!({ "cueTargetUniqueID": a, "targetCueNumber": "7" }),
            &numbers,
        );
        assert!(ok);
        assert_eq!(out["new_target_cue_numbers"], json!(["7"]));
    }

    #[test]
    fn fade_shapes_read_names_points_and_locks() {
        let (s, n) = fade_shapes(&json!({ "upShape": "linear", "downShape": "S-Curve" }));
        let s = s.unwrap();
        assert_eq!(s["up"]["kind"], json!("linear"));
        assert_eq!(s["down"]["kind"], json!("s_curve"));
        assert_eq!(s["mirrored"], json!(false));
        assert!(n.is_none());

        let (s, _) = fade_shapes(&json!({ "fade": { "upShape": {
            "type": 3, "points": ["{0.5, 0.25}", "{0, 0}", "{1, 1}"] } } }));
        let s = s.unwrap();
        assert_eq!(
            s["up"]["kind"],
            json!("linear"),
            "points make a custom curve"
        );
        assert_eq!(s["up"]["points"], json!([{ "t": 0.5, "v": 0.25 }]));
        assert_eq!(s["mirrored"], json!(true), "one shape given → locked");

        let (s, _) = fade_shapes(&json!({ "upShape": { "kind": "parametric", "parameter": 4.0 } }));
        assert_eq!(s.unwrap()["up"]["intensity"], json!(4.0));

        let (s, n) = fade_shapes(&json!({ "upShape": 7 }));
        assert_eq!(s.unwrap()["up"]["kind"], json!("s_curve"));
        assert!(
            n.unwrap().contains("undocumented"),
            "unknown codes are flagged, not guessed"
        );

        assert!(fade_shapes(&json!({})).0.is_none());
    }

    #[test]
    fn imported_fade_shapes_load_into_a_real_fade_cue() {
        let shapes = fade_shapes(&json!({ "upShape": { "points": [[0.25, 0.75]] } }))
            .0
            .unwrap();
        let parsed: crate::cue::curve::FadeShapes = serde_json::from_value(shapes).unwrap();
        assert!((parsed.up.sample(0.25) - 0.75).abs() < 1e-9);
    }

    #[test]
    fn midi_triggers_import_in_cueds_shape() {
        let t = midi_trigger(&json!({ "midiTrigger": true, "midiCommand": 1,
            "midiByteOne": 60, "midiByteTwo": 100, "midiTriggerChannel": -1 }))
        .unwrap();
        assert_eq!(
            t,
            json!({ "message_type": "note_on", "channel": 0, "data1": 60, "data2": null })
        );
        let parsed: crate::engine::midi_trigger::MidiTrigger = serde_json::from_value(t).unwrap();
        assert!(parsed.matches(&[0x95, 60, 1]), "any channel, any velocity");

        let cc = midi_trigger(&json!({ "midiTrigger": 1, "midiCommand": 0xB0,
            "midiByteOne": 64, "midiByteTwo": 127, "midiTriggerChannel": 3 }))
        .unwrap();
        assert_eq!(cc["message_type"], json!("control_change"));
        assert_eq!(cc["data2"], json!(127));
        assert_eq!(cc["channel"], json!(3));

        assert!(
            midi_trigger(&json!({ "midiTrigger": false, "midiCommand": 1, "midiByteOne": 1 }))
                .is_none()
        );
        assert!(
            midi_trigger(&json!({ "midiTrigger": true, "midiCommand": 6, "midiByteOne": 1 }))
                .is_none(),
            "pitch bend cannot trigger"
        );
        assert!(midi_trigger(&json!({})).is_none());
    }

    #[test]
    fn hotkeys_import_and_protect_the_transport() {
        assert_eq!(
            hotkey(&json!({ "hotkeyTrigger": true, "hotkey": "a" })),
            Some(Ok("A".into()))
        );
        assert_eq!(
            hotkey(&json!({ "hotkey": "a", "hotkeyModifiers": (1 << 17) | (1 << 19) })),
            Some(Ok("Alt+Shift+A".into()))
        );
        assert_eq!(
            hotkey(&json!({ "hotkey": "\u{F705}" })),
            Some(Ok("F2".into()))
        );
        assert!(
            matches!(hotkey(&json!({ "hotkey": " " })), Some(Err(_))),
            "Space is GO"
        );
        assert!(matches!(
            hotkey(&json!({ "hotkey": "x", "hotkeyModifiers": 1 << 20 })),
            Some(Err(_))
        ));
        assert_eq!(
            hotkey(&json!({ "hotkeyTrigger": false, "hotkey": "a" })),
            None
        );
        assert_eq!(hotkey(&json!({})), None);
    }

    #[test]
    fn wallclock_trigger_presence_is_detected() {
        assert!(has_wallclock_trigger(&json!({ "wallClockTrigger": true })));
        assert!(has_wallclock_trigger(
            &json!({ "wallClockTriggerEnabled": 1 })
        ));
        assert!(!has_wallclock_trigger(
            &json!({ "wallClockTrigger": false, "wallClockHours": 19 })
        ));
        assert!(!has_wallclock_trigger(&json!({ "hotkeyTrigger": true })));
    }

    #[test]
    fn wait_seconds_become_milliseconds() {
        assert_eq!(
            wait(&json!({ "duration": 1.5 }))["wait_duration_ms"],
            json!(1500)
        );
    }
}
