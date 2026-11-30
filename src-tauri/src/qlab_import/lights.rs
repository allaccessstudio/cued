//! QLab Light cues → Cued Light cues + a fixture patch.
//!
//! A QLab Light cue holds **command text**, one command per line, interpreted
//! top to bottom (a later command on the same parameter wins):
//!
//! ```text
//! Front Wash = 75            // an instrument or group, default parameter (intensity)
//! Mover 1.pan = 40           // a named parameter
//! Cyc.color = #ff8000        // colour, as hex or a name
//! all = 0                    // every instrument
//! ```
//!
//! QLab's documentation describes the form `name = setting` / `name.param =
//! setting` and sequential interpretation; that is what this parser reads.
//!
//! Cued's Light cue addresses **patched fixtures**. QLab's light patch format
//! is not documented, so this module builds the patch from what the cues use:
//! every instrument named in any command becomes a Cued fixture with exactly
//! the parameters the show touches (an intensity channel for a bare `name =`,
//! R/G/B for `.color`, and so on), and `all` becomes a group of every fixture.
//! If the workspace settings do carry recognisable instrument addresses they
//! are used; otherwise fixtures are laid out one after another in universe 1
//! and the import report says the patch must be checked. The imported
//! workspace has **no DMX outputs configured**, so nothing reaches a rig until
//! the operator has looked at the patch and enabled an output.

use std::collections::{BTreeMap, HashMap};

use serde_json::{json, Value};

/// One parsed command line.
#[derive(Debug, Clone, PartialEq)]
pub struct LightCommand {
    /// Instrument or group name as written (case preserved).
    pub instrument: String,
    /// `(parameter key, normalised value 0..1)` — one command can expand to
    /// several parameters (a colour sets red, green and blue).
    pub settings: Vec<(String, f64)>,
}

/// Parse QLab light command text. Returns the commands and the lines that
/// could not be read (kept so the operator can see what was skipped).
pub fn parse_commands(text: &str) -> (Vec<LightCommand>, Vec<String>) {
    let mut commands = Vec::new();
    let mut skipped = Vec::new();
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        match parse_line(line) {
            Some(cmd) => commands.push(cmd),
            None => skipped.push(raw.trim().to_string()),
        }
    }
    (commands, skipped)
}

fn strip_comment(line: &str) -> &str {
    match line.find("//") {
        Some(i) => &line[..i],
        None => line,
    }
}

fn parse_line(line: &str) -> Option<LightCommand> {
    let (lhs, rhs) = line.split_once('=')?;
    let lhs = lhs.trim();
    let rhs = rhs.trim();
    if lhs.is_empty() || rhs.is_empty() {
        return None;
    }
    // The parameter follows the *last* dot, so "Mover 1.5.pan" keeps
    // "Mover 1.5" as the name; a trailing number ("Light 2.5") is a name.
    let (instrument, param) = match lhs.rsplit_once('.') {
        Some((name, p)) if !name.trim().is_empty() && p.chars().any(|c| c.is_alphabetic()) => {
            (name.trim().to_string(), normalise_param(p.trim()))
        }
        _ => (lhs.to_string(), "intensity".to_string()),
    };
    let settings = if param == "color" {
        let (r, g, b) = parse_color(rhs)?;
        vec![("red".into(), r), ("green".into(), g), ("blue".into(), b)]
    } else {
        vec![(param, parse_level(rhs)?)]
    };
    Some(LightCommand {
        instrument,
        settings,
    })
}

fn normalise_param(p: &str) -> String {
    let lower = p.to_lowercase();
    match lower.as_str() {
        "intensity" | "dimmer" | "int" | "level" => "intensity".into(),
        "colour" | "color" | "rgb" => "color".into(),
        "r" => "red".into(),
        "g" => "green".into(),
        "b" => "blue".into(),
        "w" => "white".into(),
        "a" => "amber".into(),
        "ultraviolet" | "violet" => "uv".into(),
        _ => lower,
    }
}

/// A level in percent ("50", "50%", "full", "out") → 0..1.
fn parse_level(text: &str) -> Option<f64> {
    let t = text.trim().trim_end_matches('%').trim().to_lowercase();
    match t.as_str() {
        "full" | "fl" | "on" => return Some(1.0),
        "out" | "off" => return Some(0.0),
        _ => {}
    }
    let n: f64 = t.parse().ok()?;
    Some((n / 100.0).clamp(0.0, 1.0))
}

/// "#RRGGBB", "#RGB" or a colour name → normalised RGB.
fn parse_color(text: &str) -> Option<(f64, f64, f64)> {
    let t = text.trim().to_lowercase();
    if let Some(hex) = t.strip_prefix('#') {
        let expand = |s: &str| u8::from_str_radix(s, 16).ok().map(|v| f64::from(v) / 255.0);
        return match hex.len() {
            6 => Some((
                expand(&hex[0..2])?,
                expand(&hex[2..4])?,
                expand(&hex[4..6])?,
            )),
            3 => {
                let d = |i: usize| expand(&hex[i..i + 1].repeat(2));
                Some((d(0)?, d(1)?, d(2)?))
            }
            _ => None,
        };
    }
    Some(match t.as_str() {
        "red" => (1.0, 0.0, 0.0),
        "green" => (0.0, 1.0, 0.0),
        "blue" => (0.0, 0.0, 1.0),
        "white" => (1.0, 1.0, 1.0),
        "black" | "off" => (0.0, 0.0, 0.0),
        "amber" => (1.0, 0.75, 0.0),
        "orange" => (1.0, 0.5, 0.0),
        "yellow" => (1.0, 1.0, 0.0),
        "cyan" => (0.0, 1.0, 1.0),
        "magenta" => (1.0, 0.0, 1.0),
        "pink" => (1.0, 0.4, 0.7),
        "purple" | "violet" => (0.5, 0.0, 1.0),
        _ => return None,
    })
}

/// Cued `ParamKind` for a parameter key.
fn param_kind(key: &str) -> &'static str {
    match key {
        "intensity" => "intensity",
        "red" => "red",
        "green" => "green",
        "blue" => "blue",
        "white" => "white",
        "amber" => "amber",
        "uv" => "uv",
        "pan" => "pan",
        "tilt" => "tilt",
        _ => "generic",
    }
}

/// Is this name QLab's every-instrument group?
fn is_all(name: &str) -> bool {
    name.eq_ignore_ascii_case("all")
}

/// The fixture patch built from every Light cue's commands.
#[derive(Debug, Default)]
pub struct LightRig {
    /// Lowercased name → fixture.
    fixtures: BTreeMap<String, RigFixture>,
    /// Insertion order of fixtures (by lowercase name) for stable addressing.
    order: Vec<String>,
    /// Parameter keys used through `all` — every fixture gets them.
    all_params: Vec<String>,
    /// Id of the "all" group, when any command used it.
    all_group: Option<String>,
    /// Whether addresses came from the QLab settings.
    pub addresses_from_patch: bool,
}

#[derive(Debug)]
struct RigFixture {
    id: String,
    label: String,
    params: Vec<String>,
    address: Option<(u16, u16)>,
}

impl LightRig {
    /// Collect every instrument and parameter used by the Light cues under
    /// `cue` (recursively through groups and lists).
    pub fn collect(&mut self, cue: &Value) {
        if cue.get("__class__").and_then(Value::as_str) == Some("LightCue") {
            let text = command_text(cue);
            for command in parse_commands(&text).0 {
                for (param, _) in &command.settings {
                    if is_all(&command.instrument) {
                        if !self.all_params.contains(param) {
                            self.all_params.push(param.clone());
                        }
                        self.all_group
                            .get_or_insert_with(|| uuid::Uuid::new_v4().to_string());
                    } else {
                        self.add(&command.instrument, param);
                    }
                }
            }
        }
        for child in cue
            .get("cues")
            .and_then(Value::as_array)
            .unwrap_or(&Vec::new())
        {
            self.collect(child);
        }
    }

    fn add(&mut self, name: &str, param: &str) {
        let key = name.to_lowercase();
        if !self.fixtures.contains_key(&key) {
            self.order.push(key.clone());
            self.fixtures.insert(
                key.clone(),
                RigFixture {
                    id: uuid::Uuid::new_v4().to_string(),
                    label: name.to_string(),
                    params: Vec::new(),
                    address: None,
                },
            );
        }
        if let Some(f) = self.fixtures.get_mut(&key) {
            if !f.params.iter().any(|p| p == param) {
                f.params.push(param.to_string());
            }
        }
    }

    /// Apply instrument addresses found anywhere under the settings' light
    /// section: any object with a name plus a DMX address (and optional
    /// universe) whose name matches an instrument.
    pub fn apply_patch(&mut self, settings: &Value) {
        let Some(light) = ["Light", "light", "Lighting"]
            .iter()
            .find_map(|k| settings.get(*k))
        else {
            return;
        };
        let mut found: HashMap<String, (u16, u16)> = HashMap::new();
        find_addresses(light, &mut found, 0);
        for f in self.fixtures.values_mut() {
            if let Some(&addr) = found.get(&f.label.to_lowercase()) {
                f.address = Some(addr);
                self.addresses_from_patch = true;
            }
        }
    }

    /// `true` when no Light cue referenced anything.
    pub fn is_empty(&self) -> bool {
        self.fixtures.is_empty() && self.all_group.is_none()
    }

    /// Final parameter list of a fixture (its own + those set through `all`).
    fn params_of(&self, f: &RigFixture) -> Vec<String> {
        let mut params = f.params.clone();
        for p in &self.all_params {
            if !params.contains(p) {
                params.push(p.clone());
            }
        }
        if params.is_empty() {
            params.push("intensity".into());
        }
        params
    }

    /// Cued `fixtures` JSON. Unpatched fixtures are laid out one after
    /// another in universe 1, after any address the patch supplied.
    pub fn fixtures_json(&self) -> Vec<Value> {
        let mut next: u16 = 1;
        // Start after the highest address the patch supplied in universe 1.
        for f in self.fixtures.values() {
            if let Some((1, addr)) = f.address {
                next = next.max(addr + self.params_of(f).len() as u16);
            }
        }
        let mut out = Vec::new();
        for key in &self.order {
            let f = &self.fixtures[key];
            let params = self.params_of(f);
            let (universe, base) = match f.address {
                Some(a) => a,
                None => {
                    let base = next;
                    next = next.saturating_add(params.len() as u16);
                    (1, base)
                }
            };
            let parameters: Vec<Value> = params
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    json!({
                        "kind": param_kind(p),
                        "name": title(p),
                        "channel_offset": i,
                        "width": "Bit8",
                        "default": 0.0,
                    })
                })
                .collect();
            out.push(json!({
                "id": f.id,
                "label": f.label,
                "universe": universe,
                "base_address": base,
                "fixture_type": { "name": "Imported from QLab", "parameters": parameters },
            }));
        }
        out
    }

    /// Cued `fixture_groups` JSON (the `all` group, if used).
    pub fn groups_json(&self) -> Vec<Value> {
        match &self.all_group {
            Some(id) => vec![json!({
                "id": id,
                "label": "all",
                "fixture_ids": self.order.iter().map(|k| self.fixtures[k].id.clone()).collect::<Vec<_>>(),
            })],
            None => Vec::new(),
        }
    }

    /// Cued Light-cue `targets` for one command text, last write wins.
    /// Returns the targets and the skipped lines.
    pub fn targets(&self, text: &str) -> (Vec<Value>, Vec<String>) {
        let (commands, skipped) = parse_commands(text);
        // (fixture-or-group key, param key) → value; ordered for stable output.
        let mut fixture_values: BTreeMap<(usize, usize), f64> = BTreeMap::new();
        for cmd in commands {
            for (param, value) in cmd.settings {
                if is_all(&cmd.instrument) {
                    // A later `all` overrides earlier per-fixture values on
                    // that parameter, exactly as sequential evaluation would.
                    for (fi, key) in self.order.iter().enumerate() {
                        let params = self.params_of(&self.fixtures[key]);
                        if let Some(pi) = params.iter().position(|p| *p == param) {
                            fixture_values.insert((fi, pi), value);
                        }
                    }
                    continue;
                }
                let key = cmd.instrument.to_lowercase();
                let Some(fi) = self.order.iter().position(|k| *k == key) else {
                    continue;
                };
                let params = self.params_of(&self.fixtures[&key]);
                if let Some(pi) = params.iter().position(|p| *p == param) {
                    fixture_values.insert((fi, pi), value);
                }
            }
        }
        let targets = fixture_values
            .into_iter()
            .map(|((fi, pi), value)| {
                json!({
                    "kind": "fixture",
                    "fixture_id": self.fixtures[&self.order[fi]].id,
                    "param_index": pi,
                    "value": value,
                })
            })
            .collect();
        (targets, skipped)
    }
}

fn title(p: &str) -> String {
    let mut c = p.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// A Light cue's command text, under the names QLab is known to use.
pub fn command_text(cue: &Value) -> String {
    [
        "commandText",
        "lightCommandText",
        "commands",
        "lightCommands",
    ]
    .iter()
    .find_map(|k| match cue.get(*k) {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        // A list of single commands, one per element.
        Some(Value::Array(items)) => {
            let lines: Vec<String> = items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
            (!lines.is_empty()).then(|| lines.join("\n"))
        }
        _ => None,
    })
    .unwrap_or_default()
}

fn find_addresses(v: &Value, out: &mut HashMap<String, (u16, u16)>, depth: usize) {
    if depth > 12 {
        return;
    }
    match v {
        Value::Object(map) => {
            let name = ["name", "instrumentName", "label"]
                .iter()
                .find_map(|k| map.get(*k).and_then(Value::as_str));
            let addr = ["address", "dmxAddress", "startAddress", "startChannel"]
                .iter()
                .find_map(|k| map.get(*k).and_then(Value::as_u64));
            if let (Some(name), Some(addr)) = (name, addr) {
                if (1..=512).contains(&addr) {
                    let universe = ["universe", "dmxUniverse"]
                        .iter()
                        .find_map(|k| map.get(*k).and_then(Value::as_u64))
                        .unwrap_or(1)
                        .clamp(1, 63999) as u16;
                    out.entry(name.to_lowercase())
                        .or_insert((universe, addr as u16));
                }
            }
            for child in map.values() {
                find_addresses(child, out, depth + 1);
            }
        }
        Value::Array(items) => items.iter().for_each(|c| find_addresses(c, out, depth + 1)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_documented_forms() {
        let (cmds, skipped) = parse_commands(
            "Front Wash = 75\nMover 1.pan = 40%\nCyc.color = #ff8000\n// comment\nall = out\nnonsense line",
        );
        assert_eq!(skipped, vec!["nonsense line"]);
        assert_eq!(
            cmds[0],
            LightCommand {
                instrument: "Front Wash".into(),
                settings: vec![("intensity".into(), 0.75)]
            }
        );
        assert_eq!(cmds[1].instrument, "Mover 1");
        assert_eq!(cmds[1].settings, vec![("pan".into(), 0.4)]);
        assert_eq!(cmds[2].settings.len(), 3, "colour → R, G, B");
        assert!((cmds[2].settings[1].1 - 128.0 / 255.0).abs() < 1e-9);
        assert_eq!(cmds[3].settings, vec![("intensity".into(), 0.0)]);
    }

    #[test]
    fn a_numbered_name_is_not_a_parameter() {
        let (cmds, _) = parse_commands("Light 2.5 = 50");
        assert_eq!(cmds[0].instrument, "Light 2.5");
    }

    fn light_cue(text: &str) -> Value {
        json!({ "__class__": "LightCue", "commandText": text })
    }

    #[test]
    fn builds_a_patch_and_targets_with_last_write_winning() {
        let mut rig = LightRig::default();
        let root = json!({ "cues": [
            light_cue("Front = 50\nBack = 20"),
            light_cue("Front = 100\nFront = 30\nCyc.color = red"),
        ]});
        rig.collect(&root);
        let fixtures = rig.fixtures_json();
        assert_eq!(fixtures.len(), 3);
        assert_eq!(fixtures[0]["label"], json!("Front"));
        assert_eq!(fixtures[0]["base_address"], json!(1));
        assert_eq!(
            fixtures[1]["base_address"],
            json!(2),
            "laid out after Front's single channel"
        );
        assert_eq!(
            fixtures[2]["fixture_type"]["parameters"]
                .as_array()
                .unwrap()
                .len(),
            3
        );

        let (targets, _) = rig.targets("Front = 100\nFront = 30");
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0]["value"], json!(0.3), "later command wins");

        // Every target must deserialize into Cued's own type.
        let (targets, _) = rig.targets("Cyc.color = red\nBack = 20");
        for t in &targets {
            let parsed: Option<crate::cue::light_cue::ParamTarget> =
                serde_json::from_value(t.clone()).ok();
            assert!(parsed.is_some(), "{t}");
        }
        for f in &fixtures {
            let parsed: Result<crate::engine::fixture::PatchedFixture, _> =
                serde_json::from_value(f.clone());
            assert!(parsed.is_ok(), "{f}: {:?}", parsed.err());
        }
    }

    #[test]
    fn all_reaches_every_fixture_and_later_commands_override_it() {
        let mut rig = LightRig::default();
        rig.collect(&json!({ "cues": [light_cue("all = 0\nA = 80"), light_cue("B = 10")] }));
        let (targets, _) = rig.targets("all = 0\nA = 80");
        let a = rig.fixtures["a"].id.clone();
        let b = rig.fixtures["b"].id.clone();
        let find = |id: &str| {
            targets
                .iter()
                .find(|t| t["fixture_id"] == json!(id))
                .map(|t| t["value"].clone())
        };
        assert_eq!(find(&a), Some(json!(0.8)));
        assert_eq!(find(&b), Some(json!(0.0)));
        assert_eq!(
            rig.groups_json()[0]["fixture_ids"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn patch_addresses_are_used_when_present() {
        let mut rig = LightRig::default();
        rig.collect(&json!({ "cues": [light_cue("Spot = 50")] }));
        rig.apply_patch(&json!({ "Light": { "instruments": [
            { "name": "Spot", "address": 101, "universe": 2 } ] } }));
        let f = &rig.fixtures_json()[0];
        assert_eq!(
            (f["universe"].clone(), f["base_address"].clone()),
            (json!(2), json!(101))
        );
        assert!(rig.addresses_from_patch);
    }
}
