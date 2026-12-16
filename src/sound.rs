// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! sound.rs — sounds of a scene, played by the Plasma plugin beside its video.
//!
//! The video is a short loop; music would restart with it. So the sound files
//! are taken out of the scene and the plugin plays them on their own.

use crate::compose::package_path;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::path::Path;

/// A value that may follow a setting: `{"user": name, "value": ...}`.
fn setting<'a>(v: &'a Value, properties: &'a Value) -> &'a Value {
    if let Some(name) = v.get("user").and_then(Value::as_str) {
        if let Some(p) = properties.get(name) {
            return p.get("value").unwrap_or(p);
        }
    }
    v.get("value").unwrap_or(v)
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())
}

/// JSON describing the sounds of a scene folder, for the plugin. The sound
/// files are copied into `dir`. `None` when the scene is silent.
pub fn tracks(folder: &Path, dir: &Path) -> Result<Option<String>> {
    let pkg = package_path(folder);
    let entries = crate::pkg::read_entries(&pkg)?;
    let json_of = |name: &str| -> Option<Value> {
        let d = entries.get(name)?;
        serde_json::from_slice(d.strip_prefix(b"\xef\xbb\xbf").unwrap_or(d)).ok()
    };
    let root = json_of("scene.json").or_else(|| json_of("gifscene.json")).context("no scene.json")?;
    let properties = std::fs::read_to_string(folder.join("project.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok())
        .map_or(Value::Null, |p| p["general"]["properties"].clone());

    let mut tracks = Vec::new();
    for object in root["objects"].as_array().into_iter().flatten() {
        let Some(names) = object["sound"].as_array() else { continue };
        if !setting(&object["visible"], &properties).as_bool().unwrap_or(true) {
            continue;
        }
        let mut files = Vec::new();
        for name in names.iter().filter_map(Value::as_str) {
            let Some(data) = entries.get(name) else {
                log::warn!("sound {name} is not in the scene");
                continue;
            };
            let Some(file) = Path::new(name).file_name() else { continue };
            let path = dir.join(file);
            // The same file from an earlier Apply is used again.
            if std::fs::metadata(&path).map(|m| m.len()).ok() != Some(data.len() as u64) {
                std::fs::create_dir_all(dir)?;
                std::fs::write(&path, data).with_context(|| format!("writing {}", path.display()))?;
            }
            files.push(crate::plasma::file_url(&path));
        }
        if files.is_empty() {
            continue;
        }
        let volume = number(setting(&object["volume"], &properties)).unwrap_or(1.0).clamp(0.0, 1.0);
        tracks.push(json!({
            "files": files,
            "volume": volume,
            // loop: one after another forever; random: a random one, then a pause; single: once.
            "mode": object["playbackmode"].as_str().unwrap_or("loop"),
            "mintime": number(&object["mintime"]).unwrap_or(0.0),
            "maxtime": number(&object["maxtime"]).unwrap_or(0.0),
            "silent": object["startsilent"].as_bool().unwrap_or(false),
        }));
    }
    Ok((!tracks.is_empty()).then(|| Value::Array(tracks).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_follows_its_setting() {
        let properties = json!({"music": {"type": "bool", "value": false}});
        assert_eq!(setting(&json!({"user": "music", "value": true}), &properties), &json!(false));
        assert_eq!(setting(&json!({"user": "missing", "value": true}), &properties), &json!(true));
        assert_eq!(setting(&json!(0.5), &properties), &json!(0.5));
    }
}
