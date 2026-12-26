//! Read-only OSC queries in QLab's dictionary: a message with no argument
//! asks for a value, and Cued answers `/reply/{address}` with JSON, exactly
//! like the transport replies.  Controllers and QLab remote apps use these
//! to show the standby cue, what's running, and the cue list.
//!
//! Supported:
//! - `/cue/{who}/{property}` — `name`, `number`, `displayName`, `notes`,
//!   `uniqueID`, `type`, `colorName`, `armed`, `isRunning`, `isPaused`,
//!   `preWait`, `postWait`, `duration`, `currentDuration`, `actionElapsed`,
//!   `continueMode`, `isBroken` (always false), `pathLoop`, `pathSmooth`,
//!   `children`.  `{who}` is a cue number, `playhead`/`playbackPosition`,
//!   `selected` (the cues selected in the window), or `active` (one value
//!   per running or paused cue, as an array).
//! - `/cueLists` — every list with its cues (shallow dictionaries, nested
//!   for groups); `/runningCues`, `/runningOrPausedCues`;
//!   `/playhead` / `/playbackPosition` — the standby cue's unique ID.

use serde_json::{json, Value};

use crate::cue::traits::Cue;
use crate::cue::types::ContinueMode;
use crate::show::cue_list::CueList;
use crate::show::workspace::Workspace;

/// The cue or property asked about doesn't exist (QLab answers such reads
/// with `status: "error"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotFound;

/// The cues selected in the window, mirrored here by the frontend (the
/// selection otherwise lives only in the UI) so OSC reads of `selected` work.
static SELECTED: std::sync::Mutex<Vec<uuid::Uuid>> = std::sync::Mutex::new(Vec::new());

/// Record the window's selection (from the `set_osc_selection` command).
pub fn set_selection(ids: Vec<uuid::Uuid>) {
    if let Ok(mut s) = SELECTED.lock() {
        *s = ids;
    }
}

fn selection() -> Vec<uuid::Uuid> {
    SELECTED.lock().map(|s| s.clone()).unwrap_or_default()
}

/// Tauri command: the frontend reports its selection whenever it changes.
#[tauri::command]
pub fn set_osc_selection(cue_ids: Vec<String>) {
    set_selection(cue_ids.iter().filter_map(|s| s.parse().ok()).collect());
}

/// Outcome of a query: a value for the reply, or [`NotFound`].
pub type QueryResult = Result<Value, NotFound>;

/// Is `/cue/{who}/{property}` (no argument) a read we answer?
pub fn is_cue_property(property: &str) -> bool {
    matches!(
        property,
        "name"
            | "number"
            | "displayName"
            | "notes"
            | "fileTarget"
            | "uniqueID"
            | "type"
            | "colorName"
            | "armed"
            | "isRunning"
            | "isPaused"
            | "isBroken"
            | "percentActionElapsed"
            | "flagged"
            | "cueTargetNumber"
            | "hasFileTargets"
            | "hasCueTargets"
            | "preWait"
            | "postWait"
            | "duration"
            | "currentDuration"
            | "actionElapsed"
            | "continueMode"
            | "pathLoop"
            | "pathSmooth"
            | "children"
    )
}

/// Workspace-level reads.
pub fn is_workspace_query(addr: &str) -> bool {
    matches!(
        addr,
        "/cueLists" | "/runningCues" | "/runningOrPausedCues" | "/playhead" | "/playbackPosition"
    )
}

fn secs(d: std::time::Duration) -> f64 {
    d.as_secs_f64()
}

fn display_name(cue: &dyn Cue) -> String {
    if cue.name().is_empty() {
        let t = cue.cue_type().to_string();
        let mut c = t.chars();
        match c.next() {
            Some(f) => format!("{}{} cue", f.to_uppercase(), c.as_str()),
            None => "Cue".into(),
        }
    } else {
        cue.name().to_string()
    }
}

fn path_flag(cue: &dyn Cue, field: &str) -> Option<Value> {
    let v = cue.serialize();
    let g = v.get("geometry")?;
    (g.get("mode")?.as_str()? == "path").then(|| g.get(field).cloned().unwrap_or(json!(false)))
}

/// QLab's shallow cue dictionary (used by `/cueLists` and `children`).
pub fn cue_summary(cue: &dyn Cue) -> Value {
    let mut d = json!({
        "uniqueID": cue.id().to_string(),
        "number": cue.number().unwrap_or(""),
        "name": cue.name(),
        "listName": display_name(cue),
        "type": cue.cue_type().to_string(),
        "colorName": serde_json::to_value(cue.color()).unwrap_or(json!("none")),
        "armed": !cue.is_disabled(),
        "flagged": false,
    });
    if let Some(kids) = cue.child_cues() {
        d["cues"] = Value::Array(kids.iter().map(|c| cue_summary(c.as_ref())).collect());
    }
    d
}

/// One property of one cue.
pub fn cue_property(cue: &dyn Cue, property: &str) -> QueryResult {
    Ok(match property {
        "name" => json!(cue.name()),
        "number" => json!(cue.number().unwrap_or("")),
        "displayName" => json!(display_name(cue)),
        "notes" => json!(cue.notes()),
        // The media file (Audio, Video, Image, MIDI File); "" when none.
        "fileTarget" => json!(cue
            .serialize()
            .get("file_path")
            .and_then(|v| v.as_str())
            .unwrap_or("")),
        "uniqueID" => json!(cue.id().to_string()),
        "type" => json!(cue.cue_type().to_string()),
        "colorName" => serde_json::to_value(cue.color()).unwrap_or(json!("none")),
        "armed" => json!(!cue.is_disabled()),
        "isRunning" => json!(cue.is_running()),
        "isPaused" => json!(cue.is_paused()),
        // A media cue whose file is gone (same test as the list's red cue).
        "isBroken" => json!(cue
            .media_file_path()
            .is_some_and(|p| !p.as_os_str().is_empty() && p.is_absolute() && !p.exists())),
        "percentActionElapsed" => {
            let total = cue
                .duration()
                .or_else(|| cue.file_duration())
                .map(secs)
                .unwrap_or(0.0);
            json!(if total > 0.0 {
                (secs(cue.action_elapsed()) / total).clamp(0.0, 1.0)
            } else {
                0.0
            })
        }
        "cueTargetNumber" => json!(cue
            .serialize()
            .get("target_cue_numbers")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|v| v.as_str())
            .unwrap_or("")),
        "hasFileTargets" => json!(matches!(
            cue.cue_type(),
            crate::cue::types::CueType::Audio
                | crate::cue::types::CueType::Video
                | crate::cue::types::CueType::Image
                | crate::cue::types::CueType::MidiFile
        )),
        "hasCueTargets" => json!(cue.serialize().get("target_cue_numbers").is_some()),
        "preWait" => json!(secs(cue.pre_wait())),
        "postWait" => json!(secs(cue.post_wait())),
        "duration" | "currentDuration" => json!(cue
            .duration()
            .or_else(|| cue.file_duration())
            .map(secs)
            .unwrap_or(0.0)),
        "actionElapsed" => json!(secs(cue.action_elapsed())),
        // QLab: 0 = do not continue, 1 = auto-continue, 2 = auto-follow.
        "continueMode" => json!(match cue.continue_mode() {
            ContinueMode::DoNotContinue => 0,
            ContinueMode::AutoContinue => 1,
            ContinueMode::AutoFollow => 2,
        }),
        // Answered from the cue list in `cue_query` (flags aren't on the cue).
        "flagged" => json!(false),
        "pathLoop" => path_flag(cue, "loop_path").ok_or(NotFound)?,
        "pathSmooth" => path_flag(cue, "smooth").ok_or(NotFound)?,
        "children" => Value::Array(
            cue.child_cues()
                .ok_or(NotFound)?
                .iter()
                .map(|c| cue_summary(c.as_ref()))
                .collect(),
        ),
        _ => return Err(NotFound),
    })
}

fn walk<'a>(cues: &'a [Box<dyn Cue>], out: &mut Vec<&'a dyn Cue>) {
    for c in cues {
        out.push(c.as_ref());
        if let Some(kids) = c.child_cues() {
            walk(kids, out);
        }
    }
}

fn all_cues(list: &CueList) -> Vec<&dyn Cue> {
    let mut out = Vec::new();
    walk(&list.cues, &mut out);
    out
}

/// Set `"flagged": true` on every cue dictionary in `v` whose cue is flagged.
fn mark_flagged(v: &mut Value, flagged: &std::collections::HashSet<crate::cue::types::CueId>) {
    match v {
        Value::Array(items) => items.iter_mut().for_each(|i| mark_flagged(i, flagged)),
        Value::Object(map) => {
            let is_flagged = map
                .get("uniqueID")
                .and_then(|id| id.as_str())
                .and_then(|id| id.parse().ok())
                .is_some_and(|id| flagged.contains(&id));
            if is_flagged && map.contains_key("flagged") {
                map.insert("flagged".into(), json!(true));
            }
            if let Some(kids) = map.get_mut("cues") {
                mark_flagged(kids, flagged);
            }
        }
        _ => {}
    }
}

/// Answer `/cue/{who}/{property}` from the active list.
pub fn cue_query(ws: &Workspace, who: &str, property: &str) -> QueryResult {
    let list = ws.active_cue_list().ok_or(NotFound)?;
    let cues = all_cues(list);
    // Flags live on the cue list, not the cue: answer `flagged` and fill
    // the `flagged` field of cue dictionaries (children) from it.
    let prop = |c: &dyn Cue| -> QueryResult {
        if property == "flagged" {
            return Ok(json!(list.flagged.contains(&c.id())));
        }
        // Targets are kept by id (numbers are optional): look the number up.
        if property == "cueTargetNumber" {
            let v = c.serialize();
            let by_id = v
                .get("target_cue_ids")
                .and_then(|a| a.as_array())
                .and_then(|a| a.first())
                .and_then(|id| id.as_str())
                .and_then(|id| id.parse().ok())
                .and_then(|id| list.get_recursive(&id))
                .and_then(|t| t.number().map(str::to_string));
            if let Some(n) = by_id {
                return Ok(json!(n));
            }
        }
        let mut v = cue_property(c, property)?;
        mark_flagged(&mut v, &list.flagged);
        Ok(v)
    };
    match who {
        "active" => {
            let vals: Result<Vec<Value>, NotFound> = cues
                .iter()
                .filter(|c| c.is_running() || c.is_paused())
                .map(|c| prop(*c))
                .collect();
            Ok(Value::Array(vals?))
        }
        "selected" => {
            // One cue → its value; several → an array (like `active`).
            let ids = selection();
            let picked: Vec<&dyn Cue> = cues
                .iter()
                .copied()
                .filter(|c| ids.contains(&c.id()))
                .collect();
            match picked.as_slice() {
                [] => Err(NotFound),
                [one] => prop(*one),
                many => Ok(Value::Array(
                    many.iter()
                        .map(|c| prop(*c))
                        .collect::<Result<Vec<_>, _>>()?,
                )),
            }
        }
        "playhead" | "playbackPosition" => {
            let id = list.playhead_cue_id.ok_or(NotFound)?;
            let cue = cues.iter().find(|c| c.id() == id).ok_or(NotFound)?;
            prop(*cue)
        }
        n => {
            let cue = cues
                .iter()
                .find(|c| c.number() == Some(n))
                .ok_or(NotFound)?;
            prop(*cue)
        }
    }
}

/// Answer a workspace-level read.
pub fn workspace_query(ws: &Workspace, addr: &str) -> QueryResult {
    match addr {
        "/cueLists" => Ok(Value::Array(
            ws.cue_lists
                .iter()
                .map(|l| {
                    let mut cues =
                        Value::Array(l.cues.iter().map(|c| cue_summary(c.as_ref())).collect());
                    mark_flagged(&mut cues, &l.flagged);
                    json!({
                        "uniqueID": l.id.to_string(),
                        "number": "",
                        "name": l.name,
                        "listName": l.name,
                        "type": "cue_list",
                        "cues": cues,
                    })
                })
                .collect(),
        )),
        "/runningCues" | "/runningOrPausedCues" => {
            let paused_too = addr == "/runningOrPausedCues";
            let list = ws.active_cue_list().ok_or(NotFound)?;
            Ok(Value::Array(
                all_cues(list)
                    .into_iter()
                    .filter(|c| c.is_running() || (paused_too && c.is_paused()))
                    .map(cue_summary)
                    .collect(),
            ))
        }
        "/playhead" | "/playbackPosition" => {
            let list = ws.active_cue_list().ok_or(NotFound)?;
            Ok(json!(list
                .playhead_cue_id
                .map(|i| i.to_string())
                .unwrap_or_default()))
        }
        _ => Err(NotFound),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cue::traits::CueFactory;

    fn ws_with(cues: Vec<Box<dyn Cue>>) -> Workspace {
        let mut ws = Workspace::new("Test");
        let list = ws.active_cue_list_mut().unwrap();
        list.cues = cues;
        ws
    }

    fn memo(number: &str, name: &str) -> Box<dyn Cue> {
        let mut c = crate::cue::memo_cue::MemoCue::new();
        c.set_number(Some(number.into()));
        c.set_name(name.into());
        Box::new(c)
    }

    #[test]
    fn reads_properties_by_number_and_playhead() {
        let mut ws = ws_with(vec![memo("1", "House to half"), memo("2", "")]);
        let first = ws.active_cue_list().unwrap().cues[0].id();
        ws.active_cue_list_mut().unwrap().playhead_cue_id = Some(first);
        assert_eq!(cue_query(&ws, "1", "name"), Ok(json!("House to half")));
        assert_eq!(cue_query(&ws, "playhead", "number"), Ok(json!("1")));
        assert_eq!(cue_query(&ws, "2", "displayName"), Ok(json!("Memo cue")));
        assert_eq!(cue_query(&ws, "2", "armed"), Ok(json!(true)));
        assert_eq!(cue_query(&ws, "2", "continueMode"), Ok(json!(0)));
        assert_eq!(cue_query(&ws, "1", "isRunning"), Ok(json!(false)));
        assert_eq!(cue_query(&ws, "active", "name"), Ok(json!([])));
        assert_eq!(cue_query(&ws, "9", "name"), Err(NotFound), "no such cue");
        assert_eq!(
            cue_query(&ws, "1", "pathLoop"),
            Err(NotFound),
            "not a path fade"
        );
        assert_eq!(
            workspace_query(&ws, "/playhead"),
            Ok(json!(first.to_string()))
        );
    }

    #[test]
    fn selected_reads_follow_the_windows_selection() {
        let ws = ws_with(vec![memo("1", "A"), memo("2", "B")]);
        let ids: Vec<_> = ws
            .active_cue_list()
            .unwrap()
            .cues
            .iter()
            .map(|c| c.id())
            .collect();
        set_selection(vec![]);
        assert_eq!(cue_query(&ws, "selected", "name"), Err(NotFound));
        set_selection(vec![ids[1]]);
        assert_eq!(cue_query(&ws, "selected", "name"), Ok(json!("B")));
        set_selection(ids.clone());
        assert_eq!(cue_query(&ws, "selected", "number"), Ok(json!(["1", "2"])));
        set_selection(vec![]);
    }

    #[test]
    fn flags_and_missing_files_are_reported() {
        let mut ws = ws_with(vec![memo("1", "A"), memo("2", "B")]);
        let two = ws.active_cue_list().unwrap().cues[1].id();
        ws.active_cue_list_mut().unwrap().flagged.insert(two);
        assert_eq!(cue_query(&ws, "2", "flagged"), Ok(json!(true)));
        assert_eq!(cue_query(&ws, "1", "flagged"), Ok(json!(false)));
        let lists = workspace_query(&ws, "/cueLists").unwrap();
        assert_eq!(lists[0]["cues"][0]["flagged"], false);
        assert_eq!(lists[0]["cues"][1]["flagged"], true);
        assert_eq!(
            cue_query(&ws, "1", "isBroken"),
            Ok(json!(false)),
            "no file, not broken"
        );
        assert_eq!(cue_query(&ws, "1", "hasFileTargets"), Ok(json!(false)));
        assert_eq!(cue_query(&ws, "1", "percentActionElapsed"), Ok(json!(0.0)));
    }

    #[test]
    fn cue_lists_are_shallow_dictionaries() {
        let ws = ws_with(vec![memo("1", "A")]);
        let lists = workspace_query(&ws, "/cueLists").unwrap();
        let cue = &lists[0]["cues"][0];
        assert_eq!(cue["number"], "1");
        assert_eq!(cue["name"], "A");
        assert_eq!(cue["armed"], true);
        assert!(cue["uniqueID"].as_str().unwrap().len() > 30);
        assert_eq!(workspace_query(&ws, "/runningCues"), Ok(json!([])));
        assert!(is_cue_property("name") && !is_cue_property("start"));
        assert!(is_cue_property("fileTarget") && is_cue_property("percentActionElapsed"));
    }

    #[test]
    fn fade_path_flags_read_back() {
        let mut fade = crate::cue::fade_cue::FadeCue::new();
        fade.set_number(Some("4".into()));
        let mut v = fade.serialize();
        v["geometry"] = json!({ "mode": "path", "points": [[0, 0], [1, 1]], "loop_path": true });
        let fade = crate::cue::fade_cue::FadeCueFactory.from_json(v).unwrap();
        let ws = ws_with(vec![fade]);
        assert_eq!(cue_query(&ws, "4", "pathLoop"), Ok(json!(true)));
        assert_eq!(cue_query(&ws, "4", "pathSmooth"), Ok(json!(false)));
    }
}
