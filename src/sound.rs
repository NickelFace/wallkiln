// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! sound.rs — sounds of a scene, played by the Plasma plugin beside its video.
//!
//! The video is a short loop; music would restart with it. So the sound files
//! are taken out of the scene and the plugin plays them on their own.
//!
//! A sound layer of a 3D scene may be `spatialization`: it is heard from where it is. How Wallpaper
//! Engine does it is not published; it plays its sounds with miniaudio, and the keys `attenuation` and
//! `mindistance` are named as that library names its things, so [`heard`] does what its defaults do.
//! That this is right is a guess.

use crate::compose::package_path;
use crate::we::plain;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::path::Path;

/// How loud a sound is in the left and the right channel, each 0..1. `at` is its place as the camera
/// sees it: right, up, back. Beyond `mindistance` it fades as `mindistance / distance`, faster or
/// slower with `attenuation`; towards one side the other channel gets weaker, never silent.
pub fn heard(at: [f32; 3], attenuation: f32, mindistance: f32) -> [f32; 2] {
    let away = at.iter().map(|n| n * n).sum::<f32>().sqrt();
    let near = mindistance.max(0.01);
    let far = away.max(near);
    let fade = near / (near + attenuation.max(0.0) * (far - near));
    if !away.is_finite() || !fade.is_finite() {
        return [0.0; 2];
    }
    if away < 1e-3 {
        return [fade; 2];
    }
    // The speakers stand 45 degrees to each side of the view.
    let side = std::f32::consts::FRAC_1_SQRT_2;
    let (right, front) = (at[0] / away, -at[2] / away);
    [-right, right].map(|to| fade * ((side * (to + front) + 1.0) / 2.0).max(0.2))
}

/// The spatialised sound layers of a scene that are heard from their places: only in a 3D one.
pub fn spatial(root: &Value) -> Vec<i64> {
    // A flat scene counts its places in pixels, which the distances do not suit.
    if !crate::we::plain(&root["general"]["orthogonalprojection"]).is_null() {
        return Vec::new();
    }
    let objects = root["objects"].as_array().into_iter().flatten();
    objects
        .filter(|o| o["sound"].is_array() && crate::we::plain(&o["spatialization"]).as_bool() == Some(true))
        .filter_map(|o| o["id"].as_i64())
        .collect()
}

/// Whether there is what can play each sound with its own loudness on the left and the right: mpv.
/// WallKiln brings it on Windows.
pub fn can_place() -> bool {
    cfg!(windows) || std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("mpv").is_file()))
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())
}

/// JSON describing the sounds of a scene folder, for the plugin. The sound
/// files are copied into `dir`. `None` when the scene is silent.
pub fn tracks(original: &Path, dir: &Path) -> Result<Option<String>> {
    let (folder, settings) = crate::we::Settings::of(original);
    let pkg = package_path(&folder);
    let entries = crate::pkg::read_entries(&pkg)?;
    let json_of = |name: &str| -> Option<Value> {
        let mut v = crate::we::json(entries.get(name)?)?;
        settings.bind(&mut v);
        Some(v)
    };
    let root = json_of("scene.json").or_else(|| json_of("gifscene.json")).context("no scene.json")?;

    // These are played by what draws the scene live, when it can: the plugin keeps quiet about them then.
    let placed = if can_place() { spatial(&root) } else { Vec::new() };

    // Scripts play these sounds, so nothing else starts them.
    let mut scripts = Vec::new();
    crate::support::find_scripts(&root, &mut scripts);
    let played = scripts.iter().any(|s| s.contains(".play("));
    let mut tracks = Vec::new();
    for object in root["objects"].as_array().into_iter().flatten() {
        let Some(names) = object["sound"].as_array() else { continue };
        if !plain(&object["visible"]).as_bool().unwrap_or(true) {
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
        let volume = number(plain(&object["volume"])).unwrap_or(1.0).clamp(0.0, 1.0);
        let silent = object["startsilent"].as_bool().unwrap_or(false);
        tracks.push(json!({
            "id": object["id"],
            "files": files,
            "volume": volume,
            // loop: one after another forever; random: a random one, then a pause; single: once.
            "mode": object["playbackmode"].as_str().unwrap_or("loop"),
            "mintime": number(&object["mintime"]).unwrap_or(0.0),
            "maxtime": number(&object["maxtime"]).unwrap_or(0.0),
            "silent": silent,
            "held": silent && played,
        }));
        if object["id"].as_i64().is_some_and(|id| placed.contains(&id)) {
            if let Some(track) = tracks.last_mut() {
                track["spatial"] = true.into();
            }
        }
    }
    Ok((!tracks.is_empty()).then(|| Value::Array(tracks).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
    }

    #[test]
    fn a_sound_is_heard_from_where_it_is() {
        // Ahead both channels are alike; to the right the left one is weaker.
        let ahead = heard([0.0, 0.0, -1.0], 1.0, 1.0);
        assert!(near(ahead, [0.8536; 2]), "{ahead:?}");
        let right = heard([1.0, 0.0, 0.0], 1.0, 1.0);
        assert!(near(right, [0.2, 0.8536]), "{right:?}");
        assert!(near(heard([-1.0, 0.0, 0.0], 1.0, 1.0), [0.8536, 0.2]));
        // Behind it is weaker than ahead, at the listener both are whole.
        assert!(heard([0.0, 0.0, 1.0], 1.0, 1.0)[0] < ahead[0]);
        assert!(near(heard([0.0; 3], 1.0, 1.0), [1.0; 2]));
        // Twice as far beyond the least distance: half as loud. Nearer than it: no louder.
        let far = heard([0.0, 0.0, -50.0], 1.0, 25.0);
        assert!(near(far, [ahead[0] / 2.0; 2]), "{far:?}");
        assert!(near(heard([0.0, 0.0, -3.0], 1.0, 25.0), ahead));
        // A smaller attenuation fades less, none not at all.
        assert!(heard([0.0, 0.0, -50.0], 0.5, 25.0)[0] > far[0]);
        assert!(near(heard([0.0, 0.0, -5000.0], 0.0, 25.0), ahead));
        assert!(near(heard([f32::NAN, 0.0, 0.0], 1.0, 1.0), [0.0; 2]));
    }

    #[test]
    fn only_sounds_of_a_3d_scene_are_placed() {
        let objects = json!([{"id": 1, "sound": ["a"], "spatialization": true}, {"id": 2, "sound": ["b"]},
            {"id": 3, "image": "c", "spatialization": true}]);
        assert_eq!(spatial(&json!({"general": {}, "objects": objects})), [1]);
        assert!(spatial(&json!({"general": {"orthogonalprojection": {"width": 100}}, "objects": objects})).is_empty());
    }
}
