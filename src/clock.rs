// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! clock.rs — clocks of a scene, drawn live over its video.
//!
//! A video cannot tell the time, so the Plasma plugin draws the digits. The
//! scene's script is not run; only the usual clock format is recognised.

use crate::compose::{package_path, world_transform};
use crate::pkg::PkgLayer;
use crate::we::{numbers, plain};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Whether a text layer is a clock this module can draw: its script tells the
/// time in the usual way.
pub fn is_clock(object: &Value) -> bool {
    let script = object["text"]["script"].as_str().unwrap_or("");
    script.contains("new Date") && script.contains("use24hFormat")
}

/// JSON describing the clocks of a scene folder, for the plugin. Fonts and
/// masks it refers to are placed in `dir`. `None` when there is no clock.
pub fn overlay(original: &Path, dir: &Path) -> Result<Option<String>> {
    describe(original, dir, &|path| Some(crate::plasma::file_url(path)))
}

/// The same for a scene exported as a video: fonts and masks lie in `dir`,
/// beside the video, and go by their names. It is kept as "clock" in the
/// project.json of the export, where `of_video` finds it.
pub fn portable(original: &Path, dir: &Path) -> Result<Option<Value>> {
    let text = describe(original, dir, &|path| {
        let name = path.file_name()?;
        let here = dir.join(name);
        if path != here {
            std::fs::copy(path, &here).ok()?;
        }
        Some(name.to_str()?.to_owned())
    })?;
    Ok(text.map(|t| serde_json::from_str(&t)).transpose()?)
}

/// The clock of a video wallpaper (see `portable`), for the plugin. An item
/// may also be one digit of the time, drawn with segments: `"digit"` counts
/// in HHMMSS from 0.
pub fn of_video(folder: &Path, project: &Value) -> Option<String> {
    let mut clock = project.get("clock").filter(|c| c.is_object())?.clone();
    if !["width", "height"].iter().all(|k| clock[*k].as_f64().is_some_and(|n| n > 0.0)) {
        return None;
    }
    let items = clock["items"].as_array_mut()?;
    items.retain(Value::is_object);
    for item in items.iter_mut() {
        for key in ["font", "mask"] {
            let file = item[key].as_str().and_then(|n| crate::library::inside(folder, n)).filter(|p| p.is_file());
            item[key] = file.map(|p| crate::plasma::file_url(&p)).into();
        }
    }
    (!items.is_empty()).then(|| clock.to_string())
}

fn describe(original: &Path, dir: &Path, name_of: &dyn Fn(&Path) -> Option<String>) -> Result<Option<String>> {
    let (folder, settings) = crate::we::Settings::of(original);
    let folder = folder.as_path();
    let pkg = package_path(folder);
    let scene = crate::pkg::read_pkg(&pkg, &settings)?;
    let entries = crate::pkg::read_entries(&pkg)?;
    let json_of = |name: &str| -> Option<Value> {
        let mut v = crate::we::json(entries.get(name)?)?;
        settings.bind(&mut v);
        Some(v)
    };
    let root = json_of("scene.json").or_else(|| json_of("gifscene.json")).context("no scene.json")?;
    let size = &root["general"]["orthogonalprojection"];
    let (Some(cw), Some(ch)) = (size["width"].as_f64(), size["height"].as_f64()) else { return Ok(None) };

    let mut items = Vec::new();
    for object in root["objects"].as_array().into_iter().flatten() {
        let text = &object["text"];
        if !is_clock(object) {
            continue;
        }
        if !plain(&object["visible"]).as_bool().unwrap_or(true) {
            continue;
        }
        let Some(id) = object["id"].as_i64() else { continue };
        let Some(node) = scene.nodes.get(&id) else { continue };
        let place = PkgLayer {
            x: node.x,
            y: node.y,
            scale_x: node.scale_x,
            scale_y: node.scale_y,
            angle_z: node.angle,
            parent: node.parent,
            ..PkgLayer::default()
        };
        let Some(world) = world_transform(&scene, &place) else { continue };
        let box_size = numbers(&object["size"]);
        let (Some(&w), Some(&h)) = (box_size.first(), box_size.get(1)) else { continue };
        let (w, h) = (w * world.scale_x, h * world.scale_y);
        let rgb = numbers(&object["color"]);
        let channel = |i: usize| (rgb.get(i).copied().unwrap_or(1.0).clamp(0.0, 1.0) * 255.0).round() as u8;
        let props = &text["scriptproperties"];

        // The mask of an opacity effect cuts out the part meant to be seen.
        let mask = object["effects"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|e| e["file"] == "effects/opacity/effect.json")
            .find_map(|e| e["passes"][0]["textures"][1].as_str())
            .and_then(|name| {
                let data = entries.get(&format!("materials/{name}.tex"))?;
                let grey = crate::tex::decode_tex_bytes(data).ok()?.to_rgba8();
                // The plugin masks by alpha, the scene stores it as brightness.
                let mut out = image::RgbaImage::new(grey.width(), grey.height());
                for (to, from) in out.pixels_mut().zip(grey.pixels()) {
                    *to = image::Rgba([255, 255, 255, from[0]]);
                }
                let path = dir.join(format!("mask-{}.png", Path::new(name).file_name()?.to_str()?));
                out.save(&path).ok()?;
                name_of(&path)
            });

        let padding = object["padding"].as_f64().unwrap_or(0.0) as f32;
        let halign = object["horizontalalign"].as_str().unwrap_or("center");
        let valign = object["verticalalign"].as_str().unwrap_or("center");
        // Alignment is about the origin: aligned right means the text ends there.
        let side = |align: &str, before: &str, after: &str, size: f32| {
            let shift = size / 2.0 - padding * world.scale_x.abs();
            if align == before {
                shift
            } else if align == after {
                -shift
            } else {
                0.0
            }
        };
        let x = world.x - w / 2.0 + side(halign, "left", "right", w);
        let y = ch as f32 - world.y - h / 2.0 + side(valign, "top", "bottom", h);

        items.push(json!({
            "x": x,
            "y": y,
            "width": w,
            "height": h,
            "padding": padding,
            "font": font(folder, object["font"].as_str().unwrap_or(""), &entries, dir).and_then(|p| name_of(&p)),
            "color": format!("#{:02x}{:02x}{:02x}", channel(0), channel(1), channel(2)),
            "alpha": plain(&object["alpha"]).as_f64().unwrap_or(1.0),
            "halign": halign,
            "valign": valign,
            "h24": plain(&props["use24hFormat"]).as_bool().unwrap_or(true),
            "seconds": plain(&props["showSeconds"]).as_bool().unwrap_or(false),
            "delimiter": plain(&props["delimiter"]).as_str().unwrap_or(":"),
            "mask": mask,
        }));
    }
    Ok((!items.is_empty()).then(|| json!({ "width": cw, "height": ch, "items": items }).to_string()))
}

/// The font from the package, or the one shipped with an installed
/// Wallpaper Engine. Without either the plugin uses the system font.
fn font(folder: &Path, name: &str, entries: &std::collections::HashMap<String, Vec<u8>>, dir: &Path) -> Option<PathBuf> {
    let file = Path::new(name).file_name()?;
    if let Some(data) = entries.get(name) {
        let path = dir.join(file);
        std::fs::write(&path, data).ok()?;
        return Some(path);
    }
    if name.contains("..") {
        return None;
    }
    // The scene may sit in the library, so ask Steam where the assets are.
    // Fall back to .../steamapps/workshop/content/431960/<id> -> .../steamapps.
    let path = match crate::library::wallpaper_engine_assets() {
        Some(assets) => assets.join(name),
        None => folder.canonicalize().ok()?.ancestors().nth(4)?.join("common/wallpaper_engine/assets").join(name),
    };
    path.is_file().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_names_only_files_of_its_own_folder() {
        let dir = std::env::temp_dir().join(format!("wallkiln-clock-{}", std::process::id()));
        let folder = dir.join("wallpaper");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("digits.ttf"), b"x").unwrap();
        std::fs::write(dir.join("secret.ttf"), b"x").unwrap();
        let item = |font: &str| json!({ "x": 1, "y": 2, "width": 3, "height": 4, "font": font });
        let project = json!({ "clock": { "width": 1920, "height": 1080, "items": [item("digits.ttf"), item("../secret.ttf")] } });
        let clock: Value = serde_json::from_str(&of_video(&folder, &project).unwrap()).unwrap();
        assert!(clock["items"][0]["font"].as_str().unwrap().ends_with("/digits.ttf"));
        assert!(clock["items"][1]["font"].is_null());
        let digit =
            json!({ "clock": { "width": 1920, "height": 1080, "items": [{ "digit": 3, "x": 1, "y": 2, "width": 3, "height": 4 }] } });
        let clock: Value = serde_json::from_str(&of_video(&folder, &digit).unwrap()).unwrap();
        assert_eq!(clock["items"][0]["digit"], 3);
        assert!(of_video(&folder, &json!({ "type": "video" })).is_none());
        assert!(of_video(&folder, &json!({ "clock": { "items": [item("digits.ttf")] } })).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
