// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! we.rs — values of Wallpaper Engine files, and the settings they follow.
//!
//! A value in a scene may be tied to a setting of the wallpaper:
//! `{"user": "name", "value": X}` is the setting's value (X when it has none),
//! and `{"user": {"name": "name", "condition": "c"}, "value": X}` is true when
//! the setting equals `c`. [`Settings::bind`] replaces such values by what
//! they come to, so the readers of a scene only ever see plain values.

use anyhow::Result;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The values of a wallpaper's settings: those of `project.json`, then the
/// preset's, then the ones the user changed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    values: Map<String, Value>,
}

impl Settings {
    /// The folder a wallpaper's files are in (for a preset, the wallpaper it
    /// is made from) and its settings. `original` is the folder the user
    /// picked; its name keys the user's own values.
    pub fn of(original: &Path) -> (PathBuf, Settings) {
        let (base, preset) = crate::library::resolve_preset(original);
        let project = crate::library::read_project(&base).unwrap_or(Value::Null);
        let mut settings = Settings::from_project(&project);
        settings.set_all(preset);
        if let Some(file) = user_file(original) {
            settings.set_all(read_values(&file));
        }
        if let Some(file) = playlist_file_in_force(original) {
            settings.set_all(read_values(&file));
        }
        (base, settings)
    }

    /// Only the values `project.json` gives.
    pub fn from_project(project: &Value) -> Settings {
        let values = project["general"]["properties"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(name, p)| Some((name.clone(), switch(p, p.get("value")?.clone()))))
            .collect();
        Settings { values }
    }

    fn set_all(&mut self, values: Map<String, Value>) {
        self.values.extend(values);
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.values.get(name)
    }

    /// Every value, for a key that changes when any of them does.
    pub fn values(&self) -> &Map<String, Value> {
        &self.values
    }

    /// Whether the setting `name` is `value`, compared as conditions compare.
    pub fn is(&self, name: &str, value: &Value) -> bool {
        self.get(name).is_some_and(|v| text(v) == text(value))
    }

    /// What a value tied to a setting comes to; `None` for a value that is
    /// not tied to one.
    fn resolve(&self, v: &Value) -> Option<Value> {
        let user = v.get("user")?;
        let fallback = || v.get("value").cloned().unwrap_or(Value::Null);
        if let Some(name) = user.as_str() {
            return Some(self.get(name).cloned().unwrap_or_else(fallback));
        }
        let name = user.get("name")?.as_str()?;
        Some(match (self.get(name), user.get("condition")) {
            (Some(_), Some(condition)) => Value::Bool(self.is(name, condition)),
            _ => fallback(),
        })
    }

    /// Replace every value tied to a setting in `v` by what it comes to. One
    /// that also has a script keeps its shape, so the script stays visible.
    pub fn bind(&self, v: &mut Value) {
        match v {
            Value::Object(o) => {
                if o.contains_key("user") {
                    if let Some(resolved) = self.resolve(&Value::Object(o.clone())) {
                        if o.contains_key("script") {
                            o.remove("user");
                            o.insert("value".into(), resolved);
                        } else {
                            *v = resolved;
                            return;
                        }
                    }
                }
                o.values_mut().for_each(|c| self.bind(c));
            }
            Value::Array(a) => a.iter_mut().for_each(|c| self.bind(c)),
            _ => {}
        }
    }
}

/// A value as its setting's type has it. Some wallpapers write a switch as
/// the text `"true"`, and their pages then compare it with `=== true`.
pub fn switch(property: &Value, value: Value) -> Value {
    if property["type"].as_str().is_some_and(|t| t.eq_ignore_ascii_case("bool")) {
        match value.as_str().map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("true") => return Value::Bool(true),
            Some("false") => return Value::Bool(false),
            _ => {}
        }
    }
    value
}

/// The files a scene reads: those of its package (or folder), then
/// Wallpaper Engine's own assets, then WallKiln's built-in shader headers.
pub struct Files {
    pub pkg: HashMap<String, Vec<u8>>,
    pub assets: Option<PathBuf>,
    /// The wallpaper's settings, which values of its JSON files follow.
    pub settings: Settings,
}

impl Files {
    /// A file of the scene. A texture with variants comes with the one the settings ask for.
    pub fn get(&self, name: &str) -> Option<Vec<u8>> {
        if let Some(d) = self.pkg.get(name) {
            let d = d.clone();
            return Some(if name.ends_with(".tex") { crate::tex::choose(d, &self.settings) } else { d });
        }
        if name.contains("..") {
            return None;
        }
        std::fs::read(self.assets.as_ref()?.join(name)).ok()
    }

    /// The first bytes of a texture, which say what kind it is.
    pub fn head(&self, texture: &str) -> Option<[u8; 26]> {
        let name = format!("materials/{texture}.tex");
        if let Some(d) = self.pkg.get(&name) {
            return d.get(..26)?.try_into().ok();
        }
        if name.contains("..") {
            return None;
        }
        let mut head = [0; 26];
        std::io::Read::read_exact(&mut std::fs::File::open(self.assets.as_ref()?.join(name)).ok()?, &mut head).ok()?;
        Some(head)
    }

    pub fn text(&self, name: &str) -> Option<String> {
        self.get(name).map(|d| String::from_utf8_lossy(&d).into_owned())
    }

    /// Whether a texture has one channel (R8), which says how opaque a picture is.
    pub fn is_only_opacity(&self, texture: &str) -> bool {
        // The pixel format is the first number after the header tags.
        self.get(&format!("materials/{texture}.tex")).is_some_and(|d| d.get(18..22) == Some(&9u32.to_le_bytes()))
    }

    /// What a particle shader of the wallpaper's own multiplies the opacity of particles by (`v_Color.a *= 0.5;`).
    pub fn opacity_kept(&self, shader: &str) -> f32 {
        let source = self.pkg.get(&format!("shaders/{shader}.vert")).map(|d| String::from_utf8_lossy(d).into_owned()).unwrap_or_default();
        let factor = |line: &str| line.trim().strip_prefix("v_Color.a *=")?.split(';').next()?.trim().parse::<f32>().ok();
        source.lines().filter_map(factor).product()
    }

    /// A JSON file, with its values tied to settings bound.
    pub fn json(&self, name: &str) -> Option<Value> {
        let mut v = json(&self.get(name)?)?;
        self.settings.bind(&mut v);
        Some(v)
    }

    /// Shader source with its `#include`s spliced in (each header once) and
    /// `#require`/`#version` lines left out. A missing header is an error
    /// unless `lenient`, when it is skipped.
    pub fn expand(&self, src: &str, seen: &mut HashSet<String>, lenient: bool) -> Result<String> {
        let mut out = String::new();
        for line in src.lines() {
            let t = line.trim_start();
            if let Some(rest) = t.strip_prefix("#include") {
                let name = rest.trim().trim_matches('"').to_owned();
                if seen.insert(name.clone()) {
                    let text = self.text(&format!("shaders/{name}")).or_else(|| crate::animate::builtin_header(&name).map(str::to_owned));
                    match text {
                        Some(text) => out.push_str(&self.expand(&text, seen, lenient)?),
                        None if lenient => {}
                        None => anyhow::bail!("missing shader header {name}"),
                    }
                }
            } else if !t.starts_with("#require") && !t.starts_with("#version") {
                out.push_str(line);
                out.push('\n');
            }
        }
        Ok(out)
    }

    /// A shader file with what it includes, skipping headers that are not
    /// there: enough to see which uniforms it uses.
    pub fn shader(&self, name: &str) -> Option<String> {
        self.expand(&self.text(name)?, &mut HashSet::new(), true).ok()
    }
}

/// A setting compared as Wallpaper Engine compares it: as text.
fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// The value the user chose for a setting, never one the wallpaper brings.
pub fn user_value(original: &Path, name: &str) -> Option<Value> {
    read_values(&user_file(original)?).remove(name)
}

/// Where the values the user changed for a wallpaper are kept: a JSON object
/// of setting names and values, named after the wallpaper's folder.
pub fn user_file(original: &Path) -> Option<PathBuf> {
    let name = original.file_name()?.to_string_lossy().into_owned();
    Some(dirs::config_dir()?.join("wallkiln/properties").join(format!("{name}.json")))
}

/// Where the values are that the playlist showing a wallpaper keeps for it.
fn playlist_file(original: &Path) -> Option<PathBuf> {
    let name = original.file_name()?.to_string_lossy().into_owned();
    Some(dirs::data_dir()?.join("wallkiln/playlist-values").join(format!("{name}.json")))
}

/// Keep the values a playlist has for a wallpaper it shows, or forget those from before.
pub fn set_playlist_values(original: &Path, values: Option<&Map<String, Value>>) {
    let Some(file) = playlist_file(original) else { return };
    let Some(values) = values else {
        let _ = std::fs::remove_file(file);
        return;
    };
    let _ = std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")));
    if let Err(e) = std::fs::write(&file, Value::Object(values.clone()).to_string()) {
        log::warn!("{}: {e}", file.display());
    }
}

/// The file of those values, unless the user changed the settings since: the last word counts.
pub fn playlist_file_in_force(original: &Path) -> Option<PathBuf> {
    let file = playlist_file(original)?;
    let written = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let kept = written(&file)?;
    let changed = user_file(original).and_then(|p| written(&p)).is_some_and(|user| user > kept);
    (!changed).then_some(file)
}

/// Where the user keeps how one wallpaper is shown (`showing.rs`): beside the values of its settings, in a file of
/// its own, as those change what a scene is rendered like.
pub fn show_file(original: &Path) -> Option<PathBuf> {
    let name = original.file_name()?.to_string_lossy().into_owned();
    Some(dirs::config_dir()?.join("wallkiln/show").join(format!("{name}.json")))
}

/// The same for every wallpaper that has nothing of its own.
pub fn show_defaults_file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("wallkiln/show.json"))
}

fn read_values(file: &Path) -> Map<String, Value> {
    let Ok(text) = std::fs::read_to_string(file) else { return Map::new() };
    serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_else(|e| {
        log::warn!("ignoring {}: {e}", file.display());
        Map::new()
    })
}

/// A JSON file of a scene: with or without a byte order mark, comments and
/// trailing commas (Wallpaper Engine accepts them).
pub fn json(data: &[u8]) -> Option<Value> {
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    serde_json::from_slice(data).ok().or_else(|| serde_json::from_str(&relaxed(&String::from_utf8_lossy(data))).ok())
}

/// JSON as Wallpaper Engine accepts it: without `//` and `/* */` comments
/// and commas before a closing bracket, which strict JSON forbids.
pub fn relaxed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_string = true;
                out.push(c);
            }
            ('/', Some('/')) => while chars.next_if(|&n| n != '\n').is_some() {},
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for n in chars.by_ref() {
                    if last == '*' && n == '/' {
                        break;
                    }
                    last = n;
                }
            }
            (']' | '}', _) => {
                let kept = out.trim_end().len();
                if out[..kept].ends_with(',') {
                    out.truncate(kept - 1);
                }
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// A plain value, or the value of `{"value": ...}` (one with a script).
pub fn plain(v: &Value) -> &Value {
    v.get("value").unwrap_or(v)
}

/// The numbers in a value: a number, a bool, `"1 2 3"`, or `{"value": ...}`.
pub fn numbers(v: &Value) -> Vec<f32> {
    match v {
        Value::Number(n) => vec![n.as_f64().unwrap_or(0.0) as f32],
        Value::Bool(b) => vec![*b as u8 as f32],
        Value::String(s) => s.split_whitespace().filter_map(|x| x.parse().ok()).collect(),
        Value::Object(o) => o.get("value").map(numbers).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Three numbers from a value; a single number stands for all three (a
/// scale of `2` is `2 2 2`).
pub fn vec3(v: &Value, default: [f32; 3]) -> [f32; 3] {
    match numbers(v)[..] {
        [x, y, z, ..] => [x, y, z],
        [x, y] => [x, y, default[2]],
        [n] => [n; 3],
        [] => default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn settings(values: Value) -> Settings {
        Settings { values: values.as_object().unwrap().clone() }
    }

    #[test]
    fn a_switch_written_as_text_is_a_switch() {
        let project = json!({"general": {"properties": {
            "rings": {"type": "bool", "value": "true"},
            "color": {"type": "bool", "value": "false"},
            "bars": {"type": "bool", "value": false},
            "word": {"type": "textinput", "value": "true"},
        }}});
        let s = Settings::from_project(&project);
        assert_eq!(s.get("rings"), Some(&json!(true)));
        assert_eq!(s.get("color"), Some(&json!(false)));
        assert_eq!(s.get("bars"), Some(&json!(false)));
        assert_eq!(s.get("word"), Some(&json!("true")));
    }

    #[test]
    fn a_value_tied_to_a_setting_follows_it() {
        let s = settings(json!({"zoom": 2.0, "mode": "night", "count": 3}));
        let mut v = json!({
            "scale": {"user": "zoom", "value": "1 1 1"},
            "missing": {"user": "nothing", "value": 5},
            "night": {"user": {"name": "mode", "condition": "night"}, "value": false},
            "day": {"user": {"name": "mode", "condition": "day"}, "value": true},
            "three": {"user": {"name": "count", "condition": "3"}, "value": false},
            "scripted": {"user": "zoom", "value": 1, "script": "x", "scriptproperties": {"z": {"user": "zoom", "value": 1}}},
            "plain": {"value": 7},
            "list": [{"user": "zoom", "value": 0}],
        });
        s.bind(&mut v);
        assert_eq!(v["scale"], json!(2.0));
        assert_eq!(v["missing"], json!(5));
        assert_eq!(v["night"], json!(true));
        assert_eq!(v["day"], json!(false));
        assert_eq!(v["three"], json!(true));
        assert_eq!(v["scripted"], json!({"value": 2.0, "script": "x", "scriptproperties": {"z": 2.0}}));
        assert_eq!(v["plain"], json!({"value": 7}));
        assert_eq!(v["list"][0], json!(2.0));
    }

    #[test]
    fn a_condition_on_a_setting_that_is_not_there_keeps_its_value() {
        let mut v = json!({"user": {"name": "gone", "condition": "1"}, "value": true});
        Settings::default().bind(&mut v);
        assert_eq!(v, json!(true));
    }

    #[test]
    fn the_user_wins_over_the_preset_and_the_preset_over_the_project() {
        let root = std::env::temp_dir().join(format!("wallkiln-we-{}", std::process::id()));
        let (base, preset, config) = (root.join("100"), root.join("200"), root.join("config"));
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(&preset).unwrap();
        std::fs::create_dir_all(config.join("wallkiln/properties")).unwrap();
        let props = json!({"general": {"properties": {
            "a": {"value": 1}, "b": {"value": 1}, "c": {"value": 1}, "text": {"text": "no value"}
        }}, "type": "scene"});
        std::fs::write(base.join("project.json"), props.to_string()).unwrap();
        std::fs::write(preset.join("project.json"), r#"{"dependency":"100","preset":{"b":2,"c":2}}"#).unwrap();

        let (folder, s) = Settings::of(&preset);
        assert_eq!(folder, base);
        assert_eq!((s.get("a"), s.get("b"), s.get("c"), s.get("text")), (Some(&json!(1)), Some(&json!(2)), Some(&json!(2)), None));

        let mut s = s;
        s.set_all(read_values(&{
            let f = config.join("wallkiln/properties/200.json");
            std::fs::write(&f, "\u{feff}{\"c\": 3}").unwrap();
            f
        }));
        assert_eq!(s.get("c"), Some(&json!(3)));
        assert!(read_values(&root.join("none.json")).is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn json_with_comments_and_trailing_commas_is_read() {
        let v = json(b"\xef\xbb\xbf{ // note\n \"a\": [1, 2,], /* x */ \"b\": \"//kept\", }").unwrap();
        assert_eq!(v, json!({"a": [1, 2], "b": "//kept"}));
    }

    #[test]
    fn one_number_is_every_axis() {
        assert_eq!(vec3(&json!(2), [1.0; 3]), [2.0; 3]);
        assert_eq!(vec3(&json!("1 2 3"), [0.0; 3]), [1.0, 2.0, 3.0]);
        assert_eq!(vec3(&json!({"value": "4 5"}), [0.0, 0.0, 9.0]), [4.0, 5.0, 9.0]);
        assert_eq!(vec3(&Value::Null, [1.0; 3]), [1.0; 3]);
    }
}
