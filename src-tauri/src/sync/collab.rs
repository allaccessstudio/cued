//! Live collaboration: the edit format and how edits merge.
//!
//! Editors (other computers editing the same show) never send whole
//! workspaces. After a local change an editor compares its show with the last
//! version it got from the main and sends only what differs, cue by cue:
//!
//! * a changed or new cue travels whole (a Group with everything in it);
//! * a removed cue travels as its id;
//! * a cue list's order travels only when the editor actually reordered,
//!   added or removed cues in it;
//! * other settings (patches, fixtures, preferences…) travel per top-level
//!   section; cue-list settings (name, triggers, flags) per list.
//!
//! The main merges each edit into its current show, so two people editing
//! different cues never overwrite each other. A changed cue (or section)
//! travels with the version it was changed from, so the main can merge
//! property by property ([`merge3`]): one person retiming a cue while another
//! renames it keeps both. Only when two people change the *same property* at
//! once does the edit that reaches the main last win.
//!
//! The playhead and the active cue list are per computer and never travel.
//!
//! Everything here works on the JSON form of a workspace
//! ([`crate::show::workspace::Workspace::to_recovery_json`]) and is pure, so
//! it is tested without a running app.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Top-level keys that never travel: per-computer or derived.
const LOCAL_TOP_KEYS: &[&str] = &[
    "schema_version",
    "recovery_original_path",
    "active_cue_list_id",
    "cue_lists",
];
/// Cue-list keys that never travel (besides `cues`, handled per cue).
const LOCAL_LIST_KEYS: &[&str] = &["id", "cues", "playhead_cue_id"];

/// One edit: what changed between two versions of a workspace.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EditPatch {
    /// Changed top-level sections (`output_patches`, `preferences`, …), whole.
    /// `workspace` carries only `{ "name": … }`.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub top: Map<String, Value>,
    /// The versions those sections were changed from (for merging).
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub top_base: Map<String, Value>,
    /// Per cue list changes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lists: Vec<ListPatch>,
}

/// Changes to one cue list.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ListPatch {
    /// The cue list's id.
    pub id: String,
    /// The list was deleted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
    /// The list is new: its whole JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added: Option<Value>,
    /// Changed list settings (name, mode, triggers, flags…), whole per key.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub fields: Map<String, Value>,
    /// Changed or new top-level cues, whole.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cues_set: Vec<Value>,
    /// For changed (not new) cues: the version they were changed from, by id.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub cues_base: Map<String, Value>,
    /// For changed list settings: the values they were changed from.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub fields_base: Map<String, Value>,
    /// Removed top-level cue ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cues_removed: Vec<String>,
    /// The new order of top-level cue ids, when it changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
}

impl EditPatch {
    /// Nothing changed.
    pub fn is_empty(&self) -> bool {
        self.top.is_empty() && self.lists.is_empty()
    }

    /// Every `file_path` string in the edit, mutable (for path mapping).
    pub fn for_each_path_mut(&mut self, f: &mut impl FnMut(&mut String)) {
        for v in self.top.values_mut() {
            paths_mut(v, f);
        }
        for l in &mut self.lists {
            if let Some(v) = &mut l.added {
                paths_mut(v, f);
            }
            for v in l.fields.values_mut() {
                paths_mut(v, f);
            }
            for v in &mut l.cues_set {
                paths_mut(v, f);
            }
        }
    }
}

fn paths_mut(v: &mut Value, f: &mut impl FnMut(&mut String)) {
    match v {
        Value::Object(map) => {
            for (k, val) in map.iter_mut() {
                match val {
                    Value::String(s) if k == "file_path" && !s.is_empty() => f(s),
                    _ => paths_mut(val, f),
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| paths_mut(x, f)),
        _ => {}
    }
}

fn id_of(v: &Value) -> Option<&str> {
    v.get("id").and_then(Value::as_str)
}

fn lists_of(doc: &Value) -> &[Value] {
    doc.get("cue_lists")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn cues_of(list: &Value) -> &[Value] {
    list.get("cues")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn workspace_name(doc: &Value) -> Value {
    doc.get("workspace")
        .and_then(|w| w.get("name"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// What changed from `base` to `local`. Top-level cues whose id is in `skip`
/// are left out (cues this computer could not update yet because they were
/// playing — sending them would undo someone else's edit).
pub fn diff(base: &Value, local: &Value, skip: &HashSet<String>) -> EditPatch {
    let mut patch = EditPatch::default();

    // Top-level sections.
    let empty = Map::new();
    let b = base.as_object().unwrap_or(&empty);
    let l = local.as_object().unwrap_or(&empty);
    let mut keys: Vec<&String> = b.keys().chain(l.keys()).collect();
    keys.sort();
    keys.dedup();
    for k in keys {
        if LOCAL_TOP_KEYS.contains(&k.as_str()) {
            continue;
        }
        if k == "workspace" {
            let (bn, ln) = (workspace_name(base), workspace_name(local));
            if bn != ln {
                patch
                    .top
                    .insert(k.clone(), serde_json::json!({ "name": ln }));
            }
            continue;
        }
        let (bv, lv) = (b.get(k), l.get(k));
        if bv != lv {
            patch
                .top
                .insert(k.clone(), lv.cloned().unwrap_or(Value::Null));
            if let Some(bv) = bv {
                patch.top_base.insert(k.clone(), bv.clone());
            }
        }
    }

    // Cue lists.
    let base_lists: HashMap<&str, &Value> = lists_of(base)
        .iter()
        .filter_map(|v| id_of(v).map(|id| (id, v)))
        .collect();
    let local_ids: HashSet<&str> = lists_of(local).iter().filter_map(id_of).collect();
    for (id, _) in base_lists.iter().filter(|(id, _)| !local_ids.contains(*id)) {
        patch.lists.push(ListPatch {
            id: (*id).to_string(),
            removed: true,
            ..Default::default()
        });
    }
    for list in lists_of(local) {
        let Some(id) = id_of(list) else { continue };
        let Some(old) = base_lists.get(id) else {
            patch.lists.push(ListPatch {
                id: id.to_string(),
                added: Some(list.clone()),
                ..Default::default()
            });
            continue;
        };
        let lp = diff_list(id, old, list, skip);
        if lp
            != (ListPatch {
                id: id.to_string(),
                ..Default::default()
            })
        {
            patch.lists.push(lp);
        }
    }
    patch.lists.sort_by(|a, b| a.id.cmp(&b.id));
    patch
}

fn diff_list(id: &str, old: &Value, new: &Value, skip: &HashSet<String>) -> ListPatch {
    let mut lp = ListPatch {
        id: id.to_string(),
        ..Default::default()
    };
    let empty = Map::new();
    let o = old.as_object().unwrap_or(&empty);
    let n = new.as_object().unwrap_or(&empty);
    let mut keys: Vec<&String> = o.keys().chain(n.keys()).collect();
    keys.sort();
    keys.dedup();
    for k in keys {
        if LOCAL_LIST_KEYS.contains(&k.as_str()) {
            continue;
        }
        if o.get(k) != n.get(k) {
            lp.fields
                .insert(k.clone(), n.get(k).cloned().unwrap_or(Value::Null));
            if let Some(ov) = o.get(k) {
                lp.fields_base.insert(k.clone(), ov.clone());
            }
        }
    }

    let old_cues: HashMap<&str, &Value> = cues_of(old)
        .iter()
        .filter_map(|c| id_of(c).map(|i| (i, c)))
        .collect();
    let new_ids: Vec<&str> = cues_of(new).iter().filter_map(id_of).collect();
    let old_ids: Vec<&str> = cues_of(old).iter().filter_map(id_of).collect();
    for cue in cues_of(new) {
        let Some(cid) = id_of(cue) else { continue };
        if skip.contains(cid) {
            continue;
        }
        match old_cues.get(cid) {
            Some(old) if *old == cue => {}
            Some(old) => {
                lp.cues_set.push(cue.clone());
                lp.cues_base.insert(cid.to_string(), (*old).clone());
            }
            None => lp.cues_set.push(cue.clone()),
        }
    }
    let new_set: HashSet<&str> = new_ids.iter().copied().collect();
    lp.cues_removed = old_ids
        .iter()
        .filter(|i| !new_set.contains(*i) && !skip.contains(**i))
        .map(|s| s.to_string())
        .collect();
    if old_ids != new_ids {
        lp.order = Some(new_ids.iter().map(|s| s.to_string()).collect());
    }
    lp
}

/// Merge `patch` into `doc` (the main's current show). Cues and settings the
/// edit does not mention stay as they are, including cues someone else added
/// meanwhile: those keep their place next to the cue they followed.
pub fn apply(doc: &mut Value, patch: &EditPatch) {
    let Some(root) = doc.as_object_mut() else {
        return;
    };
    for (k, v) in &patch.top {
        if k == "workspace" {
            if let (Some(Value::Object(meta)), Some(name)) =
                (root.get_mut("workspace"), v.get("name"))
            {
                meta.insert("name".into(), name.clone());
            }
            continue;
        }
        if LOCAL_TOP_KEYS.contains(&k.as_str()) {
            continue;
        }
        let merged = match (patch.top_base.get(k), root.get(k)) {
            (Some(base), Some(cur)) => merge3(base, v, cur),
            _ => v.clone(),
        };
        root.insert(k.clone(), merged);
    }

    let lists = root
        .entry("cue_lists")
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(lists) = lists.as_array_mut() else {
        return;
    };
    for lp in &patch.lists {
        let pos = lists.iter().position(|l| id_of(l) == Some(lp.id.as_str()));
        if lp.removed {
            if let Some(i) = pos {
                lists.remove(i);
            }
            continue;
        }
        if let Some(added) = &lp.added {
            match pos {
                Some(i) => lists[i] = added.clone(),
                None => lists.push(added.clone()),
            }
            continue;
        }
        // A list someone else deleted meanwhile: the edit to it is dropped.
        let Some(i) = pos else { continue };
        apply_list(&mut lists[i], lp);
    }
}

fn apply_list(list: &mut Value, lp: &ListPatch) {
    let Some(obj) = list.as_object_mut() else {
        return;
    };
    for (k, v) in &lp.fields {
        if !LOCAL_LIST_KEYS.contains(&k.as_str()) {
            let merged = match (lp.fields_base.get(k), obj.get(k)) {
                (Some(base), Some(cur)) => merge3(base, v, cur),
                _ => v.clone(),
            };
            obj.insert(k.clone(), merged);
        }
    }
    let cues = obj
        .entry("cues")
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(cues) = cues.as_array_mut() else {
        return;
    };
    let before: Vec<String> = cues
        .iter()
        .filter_map(|c| id_of(c).map(String::from))
        .collect();

    let removed: HashSet<&str> = lp.cues_removed.iter().map(String::as_str).collect();
    cues.retain(|c| id_of(c).is_none_or(|i| !removed.contains(i)));
    for cue in &lp.cues_set {
        let Some(cid) = id_of(cue) else { continue };
        match cues.iter().position(|c| id_of(c) == Some(cid)) {
            Some(i) => {
                cues[i] = match lp.cues_base.get(cid) {
                    Some(base) => merge3(base, cue, &cues[i]),
                    None => cue.clone(),
                }
            }
            None => cues.push(cue.clone()),
        }
    }
    if let Some(order) = &lp.order {
        let mut by_id: HashMap<String, Value> = std::mem::take(cues)
            .into_iter()
            .filter_map(|c| id_of(&c).map(String::from).map(|i| (i, c)))
            .collect();
        let mut out: Vec<String> = order
            .iter()
            .filter(|i| by_id.contains_key(*i))
            .cloned()
            .collect();
        // Cues the edit did not know about (added by someone else): after the
        // cue they followed before, or first.
        let mut placed: HashSet<String> = out.iter().cloned().collect();
        for (idx, id) in before.iter().enumerate() {
            if placed.contains(id) || !by_id.contains_key(id) {
                continue;
            }
            let at = before[..idx]
                .iter()
                .rev()
                .find_map(|p| out.iter().position(|x| x == p))
                .map(|p| p + 1)
                .unwrap_or(0);
            out.insert(at, id.clone());
            placed.insert(id.clone());
        }
        // New cues from this edit that the order did not list.
        let mut rest: Vec<String> = by_id
            .keys()
            .filter(|k| !placed.contains(*k))
            .cloned()
            .collect();
        rest.sort();
        out.extend(rest);
        *cues = out.into_iter().filter_map(|i| by_id.remove(&i)).collect();
    }
}

/// Three-way merge: `theirs` and `current` both started from `base`. Each
/// property takes whichever side changed it; when both changed the same
/// property, objects merge deeper, arrays of things with ids merge by id, and
/// otherwise `theirs` (the edit arriving now) wins.
pub fn merge3(base: &Value, theirs: &Value, current: &Value) -> Value {
    if theirs == base {
        return current.clone();
    }
    if current == base || current == theirs {
        return theirs.clone();
    }
    match (base, theirs, current) {
        (Value::Object(b), Value::Object(t), Value::Object(c)) => {
            let mut out = Map::new();
            // Keep `theirs`' key order, then keys only the current side has.
            for (k, tv) in t {
                let merged = match (b.get(k), c.get(k)) {
                    (Some(bv), Some(cv)) => merge3(bv, tv, cv),
                    // Removed on the current side and untouched by them: stays removed.
                    (Some(bv), None) if bv == tv => continue,
                    _ => tv.clone(),
                };
                out.insert(k.clone(), merged);
            }
            for (k, cv) in c {
                if t.contains_key(k) {
                    continue;
                }
                match b.get(k) {
                    // They removed it and the current side did not change it.
                    Some(bv) if bv == cv => {}
                    _ => {
                        out.insert(k.clone(), cv.clone());
                    }
                }
            }
            Value::Object(out)
        }
        (Value::Array(b), Value::Array(t), Value::Array(c))
            if [b, t, c]
                .iter()
                .all(|a| a.iter().all(|v| id_of(v).is_some())) =>
        {
            merge_by_id(b, t, c)
        }
        _ => theirs.clone(),
    }
}

fn merge_by_id(base: &[Value], theirs: &[Value], current: &[Value]) -> Value {
    let index = |a: &[Value]| -> HashMap<String, Value> {
        a.iter()
            .filter_map(|v| id_of(v).map(|i| (i.to_string(), v.clone())))
            .collect()
    };
    let (b, t, c) = (index(base), index(theirs), index(current));
    let ids =
        |a: &[Value]| -> Vec<String> { a.iter().filter_map(id_of).map(String::from).collect() };
    let (bo, to, co) = (ids(base), ids(theirs), ids(current));
    // Order: theirs if they reordered, else the current one; then the rest.
    let mut order: Vec<String> = if to != bo { to.clone() } else { co.clone() };
    for id in co.iter().chain(to.iter()) {
        if !order.contains(id) {
            order.push(id.clone());
        }
    }
    let mut out = Vec::new();
    for id in order {
        let item = match (b.get(&id), t.get(&id), c.get(&id)) {
            (Some(bv), Some(tv), Some(cv)) => merge3(bv, tv, cv),
            // Removed by them; keep only if the current side changed it.
            (Some(bv), None, Some(cv)) if bv != cv => cv.clone(),
            (Some(_), None, Some(_)) => continue,
            // Removed on the current side; keep only if they changed it.
            (Some(bv), Some(tv), None) if bv != tv => tv.clone(),
            (Some(_), Some(_), None) => continue,
            (None, Some(tv), Some(cv)) => merge3(&Value::Null, tv, cv),
            (None, Some(v), None) | (None, None, Some(v)) => v.clone(),
            _ => continue,
        };
        out.push(item);
    }
    Value::Array(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn show(cues: Value) -> Value {
        json!({
            "schema_version": 3,
            "workspace": { "name": "Gala", "modified_at": "t0" },
            "output_patches": [],
            "preferences": { "a": 1 },
            "active_cue_list_id": "L",
            "cue_lists": [{ "id": "L", "name": "Main", "playhead_cue_id": null, "cues": cues }],
        })
    }
    fn cue(id: &str, name: &str) -> Value {
        json!({ "id": id, "name": name })
    }
    fn names(doc: &Value) -> Vec<String> {
        cues_of(&lists_of(doc)[0])
            .iter()
            .map(|c| format!("{}:{}", id_of(c).unwrap(), c["name"].as_str().unwrap()))
            .collect()
    }

    #[test]
    fn unchanged_show_gives_an_empty_edit() {
        let a = show(json!([cue("1", "a")]));
        let mut b = a.clone();
        // Per-computer things never travel.
        b["active_cue_list_id"] = json!("other");
        b["cue_lists"][0]["playhead_cue_id"] = json!("1");
        b["workspace"]["modified_at"] = json!("t1");
        assert!(diff(&a, &b, &HashSet::new()).is_empty());
    }

    #[test]
    fn edits_to_different_cues_both_survive() {
        let base = show(json!([cue("1", "a"), cue("2", "b")]));
        let mut alice = base.clone();
        alice["cue_lists"][0]["cues"][0]["name"] = json!("A!");
        let mut bob = base.clone();
        bob["cue_lists"][0]["cues"][1]["name"] = json!("B!");
        let pa = diff(&base, &alice, &HashSet::new());
        let pb = diff(&base, &bob, &HashSet::new());
        assert_eq!(pa.lists[0].cues_set.len(), 1);
        assert!(pa.lists[0].order.is_none(), "editing doesn't send an order");
        let mut main = base.clone();
        apply(&mut main, &pa);
        apply(&mut main, &pb);
        assert_eq!(names(&main), ["1:A!", "2:B!"]);
    }

    #[test]
    fn same_cue_different_properties_both_survive() {
        let base = show(json!([{ "id": "1", "name": "a", "level": 0, "pre_wait": 0 }]));
        let mut x = base.clone();
        x["cue_lists"][0]["cues"][0]["name"] = json!("renamed");
        let mut y = base.clone();
        y["cue_lists"][0]["cues"][0]["level"] = json!(-6);
        let mut main = base.clone();
        apply(&mut main, &diff(&base, &x, &HashSet::new()));
        apply(&mut main, &diff(&base, &y, &HashSet::new()));
        assert_eq!(
            main["cue_lists"][0]["cues"][0],
            json!({ "id": "1", "name": "renamed", "level": -6, "pre_wait": 0 })
        );
    }

    #[test]
    fn group_children_merge_by_id() {
        let kid = |id: &str, n: &str| json!({ "id": id, "name": n });
        let base =
            show(json!([{ "id": "G", "name": "g", "children": [kid("a", "a"), kid("b", "b")] }]));
        // One renames child a; the other adds child c and renames b.
        let mut x = base.clone();
        x["cue_lists"][0]["cues"][0]["children"][0]["name"] = json!("A");
        let mut y = base.clone();
        y["cue_lists"][0]["cues"][0]["children"][1]["name"] = json!("B");
        y["cue_lists"][0]["cues"][0]["children"]
            .as_array_mut()
            .unwrap()
            .push(kid("c", "c"));
        let mut main = base.clone();
        apply(&mut main, &diff(&base, &x, &HashSet::new()));
        apply(&mut main, &diff(&base, &y, &HashSet::new()));
        assert_eq!(
            main["cue_lists"][0]["cues"][0]["children"],
            json!([kid("a", "A"), kid("b", "B"), kid("c", "c")])
        );
    }

    #[test]
    fn settings_merge_per_property() {
        let base = show(json!([]));
        let mut x = base.clone();
        x["preferences"] = json!({ "a": 1, "b": 2 });
        let mut y = base.clone();
        y["preferences"] = json!({ "a": 5 });
        let mut main = base.clone();
        apply(&mut main, &diff(&base, &x, &HashSet::new()));
        apply(&mut main, &diff(&base, &y, &HashSet::new()));
        assert_eq!(main["preferences"], json!({ "a": 5, "b": 2 }));
    }

    #[test]
    fn same_cue_last_edit_wins() {
        let base = show(json!([cue("1", "a")]));
        let mut x = base.clone();
        x["cue_lists"][0]["cues"][0]["name"] = json!("x");
        let mut y = base.clone();
        y["cue_lists"][0]["cues"][0]["name"] = json!("y");
        let mut main = base.clone();
        apply(&mut main, &diff(&base, &x, &HashSet::new()));
        apply(&mut main, &diff(&base, &y, &HashSet::new()));
        assert_eq!(names(&main), ["1:y"]);
    }

    #[test]
    fn concurrent_adds_keep_their_places() {
        let base = show(json!([cue("1", "a"), cue("2", "b"), cue("3", "c")]));
        // Alice adds X after 1; Bob adds Y after 2 and moves 3 to the top.
        let alice = show(json!([
            cue("1", "a"),
            cue("X", "x"),
            cue("2", "b"),
            cue("3", "c")
        ]));
        let bob = show(json!([
            cue("3", "c"),
            cue("1", "a"),
            cue("2", "b"),
            cue("Y", "y")
        ]));
        let mut main = base.clone();
        apply(&mut main, &diff(&base, &alice, &HashSet::new()));
        apply(&mut main, &diff(&base, &bob, &HashSet::new()));
        assert_eq!(names(&main), ["3:c", "1:a", "X:x", "2:b", "Y:y"]);
    }

    #[test]
    fn removal_and_concurrent_edit_of_another_cue() {
        let base = show(json!([cue("1", "a"), cue("2", "b")]));
        let alice = show(json!([cue("2", "b")]));
        let mut bob = base.clone();
        bob["cue_lists"][0]["cues"][1]["name"] = json!("B!");
        let pa = diff(&base, &alice, &HashSet::new());
        assert_eq!(pa.lists[0].cues_removed, ["1"]);
        let mut main = base.clone();
        apply(&mut main, &pa);
        apply(&mut main, &diff(&base, &bob, &HashSet::new()));
        assert_eq!(names(&main), ["2:B!"]);
    }

    #[test]
    fn skipped_cues_are_not_sent() {
        let base = show(json!([cue("1", "a"), cue("2", "b")]));
        let local = show(json!([cue("1", "stale"), cue("2", "new")]));
        let skip: HashSet<String> = ["1".to_string()].into();
        let p = diff(&base, &local, &skip);
        assert_eq!(p.lists[0].cues_set, vec![cue("2", "new")]);
    }

    #[test]
    fn settings_lists_and_name_travel() {
        let base = show(json!([]));
        let mut local = base.clone();
        local["preferences"] = json!({ "a": 2 });
        local["workspace"]["name"] = json!("Gala 2");
        local["cue_lists"][0]["name"] = json!("Act 1");
        local["cue_lists"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "id": "M", "name": "Sound", "cues": [cue("9", "z")] }));
        let p = diff(&base, &local, &HashSet::new());
        // Round-trips through the wire format.
        let p: EditPatch = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        let mut main = base.clone();
        main["workspace"]["modified_at"] = json!("main's own");
        apply(&mut main, &p);
        assert_eq!(main["preferences"], json!({ "a": 2 }));
        assert_eq!(
            main["workspace"],
            json!({ "name": "Gala 2", "modified_at": "main's own" })
        );
        assert_eq!(main["cue_lists"][0]["name"], json!("Act 1"));
        assert_eq!(main["cue_lists"][1]["id"], json!("M"));
        assert_eq!(main["active_cue_list_id"], json!("L"));

        let mut gone = local.clone();
        gone["cue_lists"].as_array_mut().unwrap().remove(1);
        apply(&mut main, &diff(&local, &gone, &HashSet::new()));
        assert_eq!(lists_of(&main).len(), 1);
    }

    #[test]
    fn file_paths_can_be_mapped() {
        let base = show(json!([]));
        let local = show(
            json!([{ "id": "1", "name": "a", "file_path": "/mirror/a.wav",
            "children": [{ "id": "2", "file_path": "/local/b.wav" }] }]),
        );
        let mut p = diff(&base, &local, &HashSet::new());
        let mut seen = Vec::new();
        p.for_each_path_mut(&mut |s| {
            seen.push(s.clone());
            *s = s.replace("/mirror", "/show");
        });
        seen.sort();
        assert_eq!(seen, ["/local/b.wav", "/mirror/a.wav"]);
        assert_eq!(p.lists[0].cues_set[0]["file_path"], json!("/show/a.wav"));
    }
}
