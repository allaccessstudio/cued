//! Import of Open Fixture Library fixture files (open-fixture-library.org,
//! MIT-licensed data). QLab ships its own instrument library; Cued reads the
//! open one instead, so any of its thousands of fixtures can be patched
//! without anyone retyping a channel map.
//!
//! Each mode of the file becomes one [`FixtureType`]: every DMX channel of
//! the mode is a parameter, named as in the file. Channels Cued can drive
//! by meaning (intensity, red / green / blue / white / amber / UV, pan,
//! tilt) get that kind, so groups, colour pickers and Identify work; the
//! rest are generic levels. A fine channel right after its coarse one makes
//! a 16-bit parameter; anywhere else it stays its own 8-bit channel, as on
//! the fixture. Pixel-matrix modes (LED bars, tiles) are expanded pixel by
//! pixel.

use serde_json::Value;

use super::dmx_engine::ChannelWidth;
use super::fixture::{FixtureParam, FixtureType, ParamKind};

/// Every mode of an OFL fixture file, as fixture types named
/// "`name` (`mode`)". `fallback_name`: used when the file has no name.
pub fn parse_ofl(json: &Value, fallback_name: &str) -> Result<Vec<FixtureType>, String> {
    if let Some(to) = json.get("redirectTo").and_then(Value::as_str) {
        return Err(format!(
            "This file only points to another fixture (“{to}”) — import that one instead."
        ));
    }
    let modes = json
        .get("modes")
        .and_then(Value::as_array)
        .filter(|m| !m.is_empty())
        .ok_or("This isn't an Open Fixture Library fixture file (it has no modes).")?;
    let name = json
        .get("name")
        .and_then(Value::as_str)
        .filter(|n| !n.trim().is_empty())
        .unwrap_or(fallback_name)
        .trim()
        .to_string();
    let defs = Defs::new(json);
    let mut out = Vec::new();
    let mut skipped = Vec::new();
    for mode in modes {
        let mode_name = mode
            .get("shortName")
            .or_else(|| mode.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("mode");
        match mode_channels(mode, &defs) {
            Ok(channels) if !channels.is_empty() => out.push(FixtureType {
                name: format!("{name} ({mode_name})"),
                parameters: build_params(&channels, &defs),
            }),
            Ok(_) => {}
            Err(e) => skipped.push(format!("{mode_name}: {e}")),
        }
    }
    if out.is_empty() {
        return Err(if skipped.is_empty() {
            "The file has no modes with channels.".into()
        } else {
            format!("No mode could be read — {}", skipped.join("; "))
        });
    }
    Ok(out)
}

/// The file's channel definitions, including pixel templates.
struct Defs<'a> {
    channels: Option<&'a serde_json::Map<String, Value>>,
    templates: Option<&'a serde_json::Map<String, Value>>,
    pixel_keys: Vec<String>,
    pixel_keys_xyz: Vec<String>,
}

impl<'a> Defs<'a> {
    fn new(json: &'a Value) -> Self {
        let (abc, xyz) = pixel_keys(json.get("matrix"));
        Self {
            channels: json.get("availableChannels").and_then(Value::as_object),
            templates: json.get("templateChannels").and_then(Value::as_object),
            pixel_keys: abc,
            pixel_keys_xyz: xyz,
        }
    }

    /// The definition of channel `name`, and the coarse channel it is the
    /// fine part of (if it is one).
    fn resolve(&self, name: &str) -> (Option<&'a Value>, Option<String>) {
        if let Some(chs) = self.channels {
            if let Some(d) = chs.get(name) {
                return (Some(d), None);
            }
            for (coarse, d) in chs {
                if aliases(d).any(|a| a == name) {
                    return (Some(d), Some(coarse.clone()));
                }
            }
        }
        if let Some(ts) = self.templates {
            for (template, d) in ts {
                if template_key(template, name).is_some() {
                    return (Some(d), None);
                }
                for alias in aliases(d) {
                    if let Some(key) = template_key(alias, name) {
                        return (Some(d), Some(template.replace("$pixelKey", &key)));
                    }
                }
            }
        }
        (None, None)
    }
}

fn aliases(d: &Value) -> impl Iterator<Item = &str> {
    d.get("fineChannelAliases")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

/// The pixel key that turns `template` ("Red $pixelKey") into `name`.
fn template_key(template: &str, name: &str) -> Option<String> {
    let (pre, post) = template.split_once("$pixelKey")?;
    let key = name.strip_prefix(pre)?.strip_suffix(post)?;
    (!key.is_empty()).then(|| key.to_string())
}

/// The matrix's pixel keys in "ABC" order (by name, numbers in number
/// order) and "XYZ" order (x fastest, then y, then z).
fn pixel_keys(matrix: Option<&Value>) -> (Vec<String>, Vec<String>) {
    let Some(m) = matrix else {
        return (Vec::new(), Vec::new());
    };
    let mut xyz = Vec::new();
    if let Some(count) = m.get("pixelCount").and_then(Value::as_array) {
        let n = |i: usize| count.get(i).and_then(Value::as_u64).unwrap_or(1).max(1);
        let (nx, ny, nz) = (n(0), n(1), n(2));
        let dims = [nx, ny, nz].iter().filter(|d| **d > 1).count();
        for z in 1..=nz {
            for y in 1..=ny {
                for x in 1..=nx {
                    xyz.push(match dims {
                        0 | 1 => format!("{}", x.max(y).max(z)),
                        2 if nz == 1 => format!("({x}, {y})"),
                        2 if ny == 1 => format!("({x}, {z})"),
                        2 => format!("({y}, {z})"),
                        _ => format!("({x}, {y}, {z})"),
                    });
                }
            }
        }
    } else if let Some(keys) = m.get("pixelKeys").and_then(Value::as_array) {
        // pixelKeys[z][y][x]; null = no pixel there.
        for plane in keys {
            for row in plane.as_array().into_iter().flatten() {
                for k in row.as_array().into_iter().flatten() {
                    if let Some(k) = k.as_str() {
                        xyz.push(k.to_string());
                    }
                }
            }
        }
    }
    let mut abc = xyz.clone();
    abc.sort_by(|a, b| natural(a, b));
    (abc, xyz)
}

/// Compare names with runs of digits as numbers ("2" before "10").
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(c) = a.peek().copied().filter(char::is_ascii_digit) {
                    na.push(c);
                    a.next();
                }
                let mut nb = String::new();
                while let Some(c) = b.peek().copied().filter(char::is_ascii_digit) {
                    nb.push(c);
                    b.next();
                }
                let o = na
                    .trim_start_matches('0')
                    .len()
                    .cmp(&nb.trim_start_matches('0').len())
                    .then_with(|| na.trim_start_matches('0').cmp(nb.trim_start_matches('0')));
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                a.next();
                b.next();
            }
        }
    }
}

/// The mode's channel names in DMX order; `None` = an unused channel.
fn mode_channels(mode: &Value, defs: &Defs) -> Result<Vec<Option<String>>, String> {
    let list = mode
        .get("channels")
        .and_then(Value::as_array)
        .ok_or("no channel list")?;
    let mut out = Vec::new();
    for ch in list {
        match ch {
            Value::Null => out.push(None),
            Value::String(s) => out.push(Some(s.clone())),
            Value::Object(o)
                if o.get("insert").and_then(Value::as_str) == Some("matrixChannels") =>
            {
                let keys: Vec<String> = match o.get("repeatFor") {
                    Some(Value::Array(a)) => a
                        .iter()
                        .filter_map(|k| k.as_str().map(String::from))
                        .collect(),
                    Some(Value::String(s)) if s == "eachPixelABC" => defs.pixel_keys.clone(),
                    Some(Value::String(s)) if s == "eachPixelXYZ" => defs.pixel_keys_xyz.clone(),
                    Some(Value::String(s)) => {
                        return Err(format!("pixel order “{s}” isn't supported"))
                    }
                    _ => return Err("a pixel-matrix block has no pixels".into()),
                };
                if keys.is_empty() {
                    return Err("the fixture's pixel matrix is empty".into());
                }
                let templates: Vec<&str> = o
                    .get("templateChannels")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|t| t.as_str())
                    .collect::<Option<Vec<_>>>()
                    .unwrap_or_default();
                let per_pixel = o.get("channelOrder").and_then(Value::as_str) != Some("perChannel");
                if per_pixel {
                    for k in &keys {
                        for t in &templates {
                            out.push(Some(t.replace("$pixelKey", k)));
                        }
                    }
                } else {
                    for t in &templates {
                        for k in &keys {
                            out.push(Some(t.replace("$pixelKey", k)));
                        }
                    }
                }
            }
            _ => return Err("a channel entry Cued can't read".into()),
        }
    }
    if out.len() > 512 {
        return Err(format!("{} channels is more than a universe", out.len()));
    }
    Ok(out)
}

/// What a channel does, from its (first meaningful) capability.
fn kind_of(def: Option<&Value>) -> ParamKind {
    let Some(def) = def else {
        return ParamKind::Generic;
    };
    let caps: Vec<&Value> = match def.get("capability") {
        Some(c) => vec![c],
        None => def
            .get("capabilities")
            .and_then(Value::as_array)
            .map(|a| a.iter().collect())
            .unwrap_or_default(),
    };
    let Some(cap) = caps
        .iter()
        .find(|c| c.get("type").and_then(Value::as_str) != Some("NoFunction"))
    else {
        return ParamKind::Generic;
    };
    // A channel split into several different functions is a generic level.
    let ty = cap.get("type").and_then(Value::as_str).unwrap_or("");
    if caps.len() > 1
        && caps.iter().any(|c| {
            let t = c.get("type").and_then(Value::as_str).unwrap_or("");
            t != ty && t != "NoFunction"
        })
    {
        return ParamKind::Generic;
    }
    match ty {
        "Intensity" => ParamKind::Intensity,
        "Pan" => ParamKind::Pan,
        "Tilt" => ParamKind::Tilt,
        "ColorIntensity" => match cap.get("color").and_then(Value::as_str) {
            Some("Red") => ParamKind::Red,
            Some("Green") => ParamKind::Green,
            Some("Blue") => ParamKind::Blue,
            Some("White") => ParamKind::White,
            Some("Amber") => ParamKind::Amber,
            Some("UV") => ParamKind::Uv,
            _ => ParamKind::Generic,
        },
        _ => ParamKind::Generic,
    }
}

/// A channel's resting level, 0…1: the file's `defaultValue` (a DMX value at
/// its `dmxValueResolution`, or a percentage), else centre for pan / tilt.
fn default_of(def: Option<&Value>, kind: ParamKind, width: ChannelWidth) -> f64 {
    let centre = if matches!(kind, ParamKind::Pan | ParamKind::Tilt) {
        0.5
    } else {
        0.0
    };
    let Some(v) = def.and_then(|d| d.get("defaultValue")) else {
        return centre;
    };
    if let Some(pct) = v.as_str().and_then(|s| s.trim().strip_suffix('%')) {
        return pct
            .trim()
            .parse::<f64>()
            .map(|p| (p / 100.0).clamp(0.0, 1.0))
            .unwrap_or(centre);
    }
    let Some(n) = v.as_f64() else {
        return centre;
    };
    let bits = match def
        .and_then(|d| d.get("dmxValueResolution"))
        .and_then(Value::as_str)
    {
        Some("16bit") => 16,
        Some("24bit") => 24,
        Some("8bit") => 8,
        _ => match width {
            ChannelWidth::Bit16 => 16,
            ChannelWidth::Bit8 => 8,
        },
    };
    (n / ((1u64 << bits) - 1) as f64).clamp(0.0, 1.0)
}

fn build_params(channels: &[Option<String>], defs: &Defs) -> Vec<FixtureParam> {
    let mut params = Vec::new();
    let mut i = 0;
    while i < channels.len() {
        let Some(name) = &channels[i] else {
            i += 1;
            continue;
        };
        let (def, fine_of) = defs.resolve(name);
        // A coarse channel whose fine part comes right after it: 16-bit.
        let next_is_fine = channels
            .get(i + 1)
            .and_then(|n| n.as_deref())
            .map(|n| defs.resolve(n).1.as_deref() == Some(name.as_str()))
            .unwrap_or(false);
        let kind = if fine_of.is_some() {
            ParamKind::Generic
        } else {
            kind_of(def)
        };
        let width = if next_is_fine && fine_of.is_none() {
            ChannelWidth::Bit16
        } else {
            ChannelWidth::Bit8
        };
        params.push(FixtureParam {
            kind,
            name: name.clone(),
            channel_offset: i as u16,
            width,
            default: if fine_of.is_some() {
                0.0
            } else {
                default_of(def, kind, width)
            },
        });
        i += if width == ChannelWidth::Bit16 { 2 } else { 1 };
    }
    params
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn moving_head() -> Value {
        json!({
            "name": "LED TMH-7",
            "availableChannels": {
                "Pan": { "fineChannelAliases": ["Pan fine"], "dmxValueResolution": "8bit", "defaultValue": 128,
                         "capability": { "type": "Pan", "angleStart": "0deg", "angleEnd": "540deg" } },
                "Tilt": { "fineChannelAliases": ["Tilt fine"], "capability": { "type": "Tilt" } },
                "Red": { "capability": { "type": "ColorIntensity", "color": "Red" } },
                "Lime": { "capability": { "type": "ColorIntensity", "color": "Lime" } },
                "Dimmer": { "defaultValue": "100%", "capability": { "type": "Intensity" } },
                "Macros": { "capabilities": [
                    { "dmxRange": [0, 9], "type": "NoFunction" },
                    { "dmxRange": [10, 99], "type": "ColorPreset" },
                    { "dmxRange": [100, 255], "type": "ShutterStrobe" } ] }
            },
            "modes": [
                { "name": "11-channel", "shortName": "11ch",
                  "channels": ["Pan", "Tilt", "Red", "Lime", "Macros", "Dimmer", null, "Pan fine", "Tilt fine"] },
                { "name": "16-bit", "channels": ["Pan", "Pan fine", "Tilt", "Tilt fine", "Dimmer"] }
            ]
        })
    }

    #[test]
    fn reads_every_mode_with_kinds_and_defaults() {
        let types = parse_ofl(&moving_head(), "x").unwrap();
        assert_eq!(types.len(), 2);
        let t = &types[0];
        assert_eq!(t.name, "LED TMH-7 (11ch)");
        let kinds: Vec<_> = t
            .parameters
            .iter()
            .map(|p| (p.name.as_str(), p.kind, p.channel_offset))
            .collect();
        assert_eq!(
            kinds,
            vec![
                ("Pan", ParamKind::Pan, 0),
                ("Tilt", ParamKind::Tilt, 1),
                ("Red", ParamKind::Red, 2),
                ("Lime", ParamKind::Generic, 3),
                ("Macros", ParamKind::Generic, 4),
                ("Dimmer", ParamKind::Intensity, 5),
                ("Pan fine", ParamKind::Generic, 7),
                ("Tilt fine", ParamKind::Generic, 8),
            ]
        );
        assert_eq!(t.footprint(), 9, "the unused channel still counts");
        assert!((t.parameters[0].default - 128.0 / 255.0).abs() < 1e-9);
        assert_eq!(t.parameters[5].default, 1.0);
        assert_eq!(t.parameters[1].default, 0.5, "tilt rests in the middle");
    }

    #[test]
    fn a_fine_channel_right_after_its_coarse_one_makes_16_bit() {
        let t = &parse_ofl(&moving_head(), "x").unwrap()[1];
        assert_eq!(t.name, "LED TMH-7 (16-bit)");
        let p: Vec<_> = t
            .parameters
            .iter()
            .map(|p| (p.name.as_str(), p.channel_offset, p.width))
            .collect();
        assert_eq!(
            p,
            vec![
                ("Pan", 0, ChannelWidth::Bit16),
                ("Tilt", 2, ChannelWidth::Bit16),
                ("Dimmer", 4, ChannelWidth::Bit8),
            ]
        );
        assert_eq!(t.footprint(), 5);
    }

    #[test]
    fn pixel_bars_are_expanded_pixel_by_pixel() {
        let bar = json!({
            "name": "LED Bar 240/8",
            "matrix": { "pixelCount": [10, 1, 1], "pixelGroups": { "Master": "all" } },
            "availableChannels": { "Dimmer": { "capability": { "type": "Intensity" } } },
            "templateChannels": {
                "Red $pixelKey": { "capability": { "type": "ColorIntensity", "color": "Red" } },
                "Green $pixelKey": { "capability": { "type": "ColorIntensity", "color": "Green" } }
            },
            "modes": [
                { "name": "3ch", "channels": ["Red Master", "Green Master", "Dimmer"] },
                { "name": "pixels", "channels": [
                    { "insert": "matrixChannels", "repeatFor": "eachPixelABC", "channelOrder": "perPixel",
                      "templateChannels": ["Red $pixelKey", "Green $pixelKey"] },
                    "Dimmer" ] }
            ]
        });
        let types = parse_ofl(&bar, "x").unwrap();
        let master: Vec<_> = types[0].parameters.iter().map(|p| p.kind).collect();
        assert_eq!(
            master,
            vec![ParamKind::Red, ParamKind::Green, ParamKind::Intensity]
        );
        let px = &types[1].parameters;
        assert_eq!(px.len(), 21);
        assert_eq!(px[0].name, "Red 1");
        assert_eq!(px[3].name, "Green 2");
        assert_eq!(px[18].name, "Red 10", "10 comes after 9, not after 1");
        assert_eq!(px[18].kind, ParamKind::Red);
        assert_eq!(px[20].name, "Dimmer");
    }

    #[test]
    fn explains_files_it_cannot_read() {
        assert!(parse_ofl(&json!({ "name": "x" }), "x")
            .unwrap_err()
            .contains("no modes"));
        let odd = json!({ "modes": [{ "name": "m", "channels": [{ "insert": "matrixChannels", "repeatFor": "eachPixelZYX", "templateChannels": [] }] }] });
        assert!(parse_ofl(&odd, "x").unwrap_err().contains("eachPixelZYX"));
        let named = parse_ofl(
            &json!({ "modes": [{ "name": "m", "channels": ["A"] }] }),
            "From file",
        )
        .unwrap();
        assert_eq!(named[0].name, "From file (m)");
        let moved = json!({ "name": "MH-x30", "redirectTo": "stairville/mh-x30-led-spot" });
        assert!(parse_ofl(&moved, "x")
            .unwrap_err()
            .contains("mh-x30-led-spot"));
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["10", "2", "1", "(2, 1)", "(10, 1)"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, vec!["(2, 1)", "(10, 1)", "1", "2", "10"]);
    }
}

/// Every real file in an OFL checkout at `$CUED_OFL_DIR` (fixtures/*/*.json)
/// reads, or says plainly why not. Skipped when the variable isn't set.
#[cfg(test)]
#[test]
fn real_library_files_read() {
    let Ok(dir) = std::env::var("CUED_OFL_DIR") else {
        return;
    };
    let (mut ok, mut failed, mut checked) = (0, Vec::new(), 0);
    for maker in std::fs::read_dir(&dir).unwrap().flatten() {
        for f in std::fs::read_dir(maker.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            if f.path().extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let json: Value =
                serde_json::from_str(&std::fs::read_to_string(f.path()).unwrap()).unwrap();
            match parse_ofl(&json, "x") {
                Ok(types) => {
                    for t in &types {
                        assert!(t.footprint() as usize <= 512, "{}", t.name);
                        // "24ch" modes must come out 24 channels wide.
                        let short = t
                            .name
                            .rsplit_once('(')
                            .map(|(_, m)| m.trim_end_matches(')'));
                        if let Some(n) = short
                            .and_then(|m| m.strip_suffix("ch"))
                            .and_then(|n| n.parse::<u16>().ok())
                        {
                            assert_eq!(t.footprint(), n, "{} in {}", t.name, f.path().display());
                            checked += 1;
                        }
                    }
                    ok += 1;
                }
                Err(e) => failed.push(format!("{}: {e}", f.path().display())),
            }
        }
    }
    eprintln!(
        "read {ok} files ({checked} mode widths checked); could not read {}:\n{}",
        failed.len(),
        failed.join("\n")
    );
    assert!(ok > 0);
}
