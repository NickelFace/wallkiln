// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! clock.rs — clocks of a scene, drawn live over its video.
//!
//! A video cannot tell the time, so the Plasma plugin draws the digits. The
//! scene's script is not run; only the usual clock format is recognised.

use crate::compose::{package_path, world_transform};
use crate::pkg::PkgLayer;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// A property is either plain or `{"value": ..., "user": ...}`.
fn plain(v: &Value) -> &Value {
    v.get("value").unwrap_or(v)
}

fn numbers(v: &Value) -> Vec<f32> {
    plain(v).as_str().unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect()
}

/// Whether a text layer is a clock this module can draw: its script tells the
/// time in the usual way.
pub fn is_clock(object: &Value) -> bool {
    let script = object["text"]["script"].as_str().unwrap_or("");
    script.contains("new Date") && script.contains("use24hFormat")
}

/// JSON describing the clocks of a scene folder, for the plugin. Fonts and
/// masks it refers to are placed in `dir`. `None` when there is no clock.
pub fn overlay(folder: &Path, dir: &Path) -> Result<Option<String>> {
    let pkg = package_path(folder);
    let scene = crate::pkg::read_pkg(&pkg)?;
    let entries = crate::pkg::read_entries(&pkg)?;
    let json_of = |name: &str| -> Option<Value> {
        let d = entries.get(name)?;
        serde_json::from_slice(d.strip_prefix(b"\xef\xbb\xbf").unwrap_or(d)).ok()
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
                Some(crate::plasma::file_url(&path))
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
            "font": font(folder, object["font"].as_str().unwrap_or(""), &entries, dir).map(|p| crate::plasma::file_url(&p)),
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
