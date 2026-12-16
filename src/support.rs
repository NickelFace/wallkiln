// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! support.rs — what of a scene WallKiln does not show.
//!
//! The library marks a scene "partial" only when it uses something the video
//! loop cannot have: reaction to sound or to the mouse, authors' scripts, text
//! other than a clock, particle motions the simulation does not know, child
//! systems of an unknown kind. This is read from the scene's files without
//! drawing anything, so it is cheap enough for every card of the library.

use crate::compose::package_path;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// Particle steps `particles.rs` carries out; others are left out of the video.
const PARTICLE_STEPS: &[&str] = &[
    // emitters
    "sphererandom",
    "boxrandom",
    // initializers
    "lifetimerandom",
    "sizerandom",
    "colorrandom",
    "alpharandom",
    "velocityrandom",
    "rotationrandom",
    "angularvelocityrandom",
    "turbulentvelocityrandom",
    // operators
    "movement",
    "alphafade",
    "sizechange",
    "oscillatealpha",
    "oscillateposition",
    "angularmovement",
    "alphachange",
    "colorchange",
    "turbulence",
    "controlpointattract",
    // renderers
    "sprite",
    "spritetrail",
    "ropetrail",
    "rope",
];

struct Files {
    pkg: HashMap<String, Vec<u8>>,
    assets: Option<PathBuf>,
}

impl Files {
    fn get(&self, name: &str) -> Option<Vec<u8>> {
        if let Some(d) = self.pkg.get(name) {
            return Some(d.clone());
        }
        if name.contains("..") {
            return None;
        }
        std::fs::read(self.assets.as_ref()?.join(name)).ok()
    }

    fn text(&self, name: &str) -> Option<String> {
        self.get(name).map(|d| String::from_utf8_lossy(&d).into_owned())
    }

    /// Shader source with its `#include`s spliced in, as the renderer reads
    /// it. A header that cannot be found is skipped, and a cycle is cut.
    fn shader(&self, name: &str) -> Option<String> {
        let mut seen = BTreeSet::new();
        Some(self.expand(&self.text(name)?, &mut seen))
    }

    fn expand(&self, src: &str, seen: &mut BTreeSet<String>) -> String {
        let mut out = String::new();
        for line in src.lines() {
            if let Some(rest) = line.trim_start().strip_prefix("#include") {
                let name = rest.trim().trim_matches('"').to_owned();
                if seen.insert(name.clone()) {
                    let text = self.text(&format!("shaders/{name}")).or_else(|| crate::animate::builtin_header(&name).map(str::to_owned));
                    if let Some(text) = text {
                        out.push_str(&self.expand(&text, seen));
                    }
                }
            } else {
                out.push_str(line);
            }
            out.push('\n');
        }
        out
    }

    fn json(&self, name: &str) -> Option<Value> {
        let d = self.get(name)?;
        let d = d.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&d);
        serde_json::from_slice(d).ok().or_else(|| serde_json::from_str(&crate::animate::relaxed(&String::from_utf8_lossy(d))).ok())
    }
}

/// A property is either plain or `{"value": ..., "user": ..., "script": ...}`.
fn plain(v: &Value) -> &Value {
    v.get("value").unwrap_or(v)
}

fn shown(v: &Value) -> bool {
    plain(v).as_bool().unwrap_or(true)
}

/// What the scene in `folder` uses that WallKiln leaves out, one line per
/// kind. Empty when everything is shown. Sound reaction is shown when Plasma
/// can draw the scene live.
pub fn scene_gaps(folder: &Path) -> Vec<String> {
    let (mut gaps, _) = analyse(folder);
    #[cfg(target_os = "linux")]
    if crate::plasma::live_ready() {
        gaps.retain(|g| !g.starts_with(SOUND));
    }
    gaps
}

/// Whether the scene in `folder` changes with the sound that is playing.
pub fn reacts_to_sound(folder: &Path) -> bool {
    analyse(folder).1
}

const SOUND: &str = "reacts to sound";

fn analyse(folder: &Path) -> (Vec<String>, bool) {
    // Pictures and sounds are not needed, and they are most of a package. Headers are, for `#include`.
    let wanted = |name: &str| [".json", ".frag", ".vert", ".h", ".mdl"].iter().any(|e| name.ends_with(e));
    let Ok(pkg) = crate::pkg::read_entries_where(&package_path(folder), wanted) else {
        return (vec!["the scene package cannot be read".into()], false);
    };
    let files = Files { pkg, assets: crate::library::wallpaper_engine_assets() };
    let Some(root) = files.json("scene.json").or_else(|| files.json("gifscene.json")) else {
        return (vec!["scene.json cannot be read".into()], false);
    };

    let mut sound = BTreeSet::new();
    let mut mouse = BTreeSet::new();
    let mut scripts = BTreeSet::new();
    let mut texts = BTreeSet::new();
    let mut motions = BTreeSet::new();
    let mut children = BTreeSet::new();

    if plain(&root["general"]["cameraparallax"]).as_bool() == Some(true) {
        mouse.insert("camera parallax".to_owned());
    }

    for (index, object) in root["objects"].as_array().into_iter().flatten().enumerate() {
        if !shown(&object["visible"]) {
            continue;
        }
        // A layer without a name goes by its file.
        let file = ["image", "particle", "model", "sound"]
            .iter()
            .find_map(|k| object[*k].as_str())
            .map(|f| Path::new(f).file_stem().map_or(f.to_owned(), |s| s.to_string_lossy().into_owned()));
        let name = object["name"]
            .as_str()
            .filter(|n| !n.trim().is_empty())
            .map(str::to_owned)
            .or(file)
            .unwrap_or_else(|| format!("layer {}", index + 1));

        // A clock is drawn by the plugin, and its scripts (time, dragging) are
        // replaced by that.
        let clock = crate::clock::is_clock(object);
        if object.get("text").is_some() && !clock {
            texts.insert(name.clone());
        }
        if !clock {
            let mut found = Vec::new();
            find_scripts(object, &mut found);
            for script in found {
                if script.contains("cursor") || script.contains("input.cursorWorldPosition") {
                    mouse.insert(name.clone());
                } else if script.contains("export function") {
                    scripts.insert(name.clone());
                }
            }
        }

        // Shaders the object draws with, and the combos chosen for them.
        let mut shaders: Vec<(String, HashMap<String, i64>)> = Vec::new();
        if let Some(model) = object["image"].as_str().and_then(|m| files.json(m)) {
            if let Some(m) = model["material"].as_str() {
                material_shaders(&files, m, &Value::Null, &mut shaders);
            }
        }
        for effect in object["effects"].as_array().into_iter().flatten() {
            if !shown(&effect["visible"]) {
                continue;
            }
            let Some(def) = effect["file"].as_str().and_then(|f| files.json(f)) else { continue };
            for (i, pass) in def["passes"].as_array().into_iter().flatten().enumerate() {
                if let Some(m) = pass["material"].as_str() {
                    material_shaders(&files, m, &effect["passes"][i]["combos"], &mut shaders);
                }
            }
        }
        if let Some(model) = object["model"].as_str().filter(|m| m.ends_with(".mdl")) {
            for m in mdl_materials(&files, model) {
                material_shaders(&files, &m, &Value::Null, &mut shaders);
            }
        }
        if let Some(def) = object["particle"].as_str().and_then(|p| files.json(p)) {
            if let Some(m) = def["material"].as_str() {
                material_shaders(&files, m, &Value::Null, &mut shaders);
            }
            if def["emitter"][0]["flags"].as_i64().unwrap_or(0) & 2 != 0 {
                mouse.insert(name.clone());
            }
            // A control point linked to the mouse moves with it.
            if def["controlpoint"].as_array().into_iter().flatten().any(|c| c["flags"].as_i64().unwrap_or(0) & 1 != 0) {
                mouse.insert(name.clone());
            }
            // Child systems of a kind not known are not drawn.
            if def["children"].as_array().into_iter().flatten().any(|c| crate::particles::Spawn::from_type(c["type"].as_str()).is_none()) {
                children.insert(name.clone());
            }
            for group in ["emitter", "initializer", "operator", "renderer"] {
                for step in def[group].as_array().into_iter().flatten() {
                    if let Some(s) = step["name"].as_str().filter(|s| !PARTICLE_STEPS.contains(s)) {
                        motions.insert(s.to_owned());
                    }
                }
            }
        }
        for (shader, combos) in &shaders {
            let source =
                ["vert", "frag"].iter().filter_map(|e| files.shader(&format!("shaders/{shader}.{e}"))).collect::<Vec<_>>().join("\n");
            if source.contains("g_AudioSpectrum") && combo_on(&source, combos, "AUDIOPROCESSING") {
                sound.insert(name.clone());
            }
            if source.contains("g_PointerPosition") {
                mouse.insert(name.clone());
            }
        }
    }

    let reacts = !sound.is_empty();
    let mut gaps = Vec::new();
    let mut line = |what: &str, names: BTreeSet<String>| {
        if !names.is_empty() {
            gaps.push(format!("{what}: {}", short_list(&names)));
        }
    };
    line(SOUND, sound);
    line("follows the mouse", mouse);
    line("scripts not run", scripts);
    line("text not drawn", texts);
    line("particle motions left out", motions);
    line("child particle systems left out", children);
    (gaps, reacts)
}

/// At most three names, then how many more.
fn short_list(names: &BTreeSet<String>) -> String {
    let mut s = names.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    if names.len() > 3 {
        s.push_str(&format!(" and {} more", names.len() - 3));
    }
    s
}

fn find_scripts<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    match v {
        Value::Object(map) => {
            for (k, x) in map {
                match (k.as_str(), x) {
                    ("script", Value::String(s)) => out.push(s),
                    _ => find_scripts(x, out),
                }
            }
        }
        Value::Array(list) => list.iter().for_each(|x| find_scripts(x, out)),
        _ => {}
    }
}

/// Shaders of a material, with the material's combos under those of the scene.
fn material_shaders(files: &Files, material: &str, scene_combos: &Value, out: &mut Vec<(String, HashMap<String, i64>)>) {
    let Some(def) = files.json(material) else { return };
    for pass in def["passes"].as_array().into_iter().flatten() {
        let Some(shader) = pass["shader"].as_str() else { continue };
        let mut combos = HashMap::new();
        for c in [&pass["combos"], scene_combos] {
            for (k, v) in c.as_object().into_iter().flatten() {
                if let Some(n) = v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())) {
                    combos.insert(k.to_uppercase(), n);
                }
            }
        }
        out.push((shader.to_owned(), combos));
    }
}

/// Whether a combo is on: as chosen, or else the shader's own default. A
/// shader that has no such combo always does what it does.
fn combo_on(source: &str, chosen: &HashMap<String, i64>, combo: &str) -> bool {
    if let Some(&n) = chosen.get(combo) {
        return n != 0;
    }
    let declared = source.lines().filter(|l| l.contains("[COMBO]")).find_map(|l| {
        let json: Value = serde_json::from_str(&l[l.find('{')?..]).ok()?;
        (json["combo"].as_str()? == combo).then(|| json["default"].as_i64().unwrap_or(0))
    });
    declared.map_or(true, |n| n != 0)
}

/// Materials a `.mdl` model names inside its binary data.
fn mdl_materials(files: &Files, model: &str) -> Vec<String> {
    let Some(data) = files.get(model) else { return Vec::new() };
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = find(&data[at..], b"materials/").map(|i| at + i) {
        let end = data[start..].iter().position(|&b| b == 0 || !b.is_ascii_graphic()).map_or(data.len(), |i| start + i);
        let name = String::from_utf8_lossy(&data[start..end]).into_owned();
        if name.ends_with(".json") && !found.contains(&name) {
            found.push(name);
        }
        at = end.max(start + 1);
    }
    found
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combo_follows_choice_then_default() {
        let src = "// [COMBO] {\"material\":\"Audio\",\"combo\":\"AUDIOPROCESSING\",\"type\":\"options\",\"default\":0}\nuniform float g_AudioSpectrum16Left[16];";
        assert!(!combo_on(src, &HashMap::new(), "AUDIOPROCESSING"));
        assert!(combo_on(src, &HashMap::from([("AUDIOPROCESSING".into(), 1)]), "AUDIOPROCESSING"));
        assert!(combo_on("uniform float g_AudioSpectrum16Left[16];", &HashMap::new(), "AUDIOPROCESSING"));
    }

    #[test]
    fn includes_are_followed() {
        let dir = std::env::temp_dir().join(format!("wallkiln-support-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("shaders")).unwrap();
        std::fs::write(dir.join("shaders/a.frag"), "#include \"head.h\"\n#include \"gone.h\"\nvoid main() {}\n").unwrap();
        std::fs::write(dir.join("shaders/head.h"), "#include \"a.h\"\n").unwrap();
        // a.h includes head.h again: a cycle.
        std::fs::write(dir.join("shaders/a.h"), "#include \"head.h\"\nuniform float g_AudioSpectrum16Left[16];\n").unwrap();
        let files = Files { pkg: HashMap::new(), assets: Some(dir.clone()) };
        let src = files.shader("shaders/a.frag").unwrap();
        assert!(src.contains("g_AudioSpectrum"));
        assert!(src.contains("void main"));
        assert!(files.shader("shaders/none.frag").is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn long_lists_are_cut() {
        let names: BTreeSet<String> = ["a", "b", "c", "d", "e"].iter().map(|s| s.to_string()).collect();
        assert_eq!(short_list(&names), "a, b, c and 2 more");
    }
}
