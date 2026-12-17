// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! compose.rs — flatten the image layers of a scene into one still picture.
//!
//! Without effects a scene does not move, so it is composed once on the CPU
//! and then only shown by the GPU, which costs almost nothing on weak PCs.

use crate::pkg::{Node, PkgLayer, ScenePkg};
use crate::tex;
use anyhow::{bail, Context, Result};
use image::{Rgba, RgbaImage};
use std::path::{Path, PathBuf};

const MAX_CANVAS: f32 = 3840.0;

/// The composed picture and what had to be left out.
pub struct Composed {
    pub image: RgbaImage,
    pub drawn: usize,
    pub skipped: Vec<String>,
}

/// Path of the package belonging to a Wallpaper Engine scene folder.
pub fn package_path(folder: &Path) -> PathBuf {
    let file = crate::library::read_project(folder)
        .ok()
        .and_then(|v| v.get("file")?.as_str().map(str::to_owned))
        .unwrap_or_else(|| "scene.json".into());
    let stem = Path::new(&file).file_stem().and_then(|s| s.to_str()).unwrap_or("scene");
    folder.join(format!("{stem}.pkg"))
}

pub fn compose_folder(original: &Path) -> Result<Composed> {
    let (folder, settings) = crate::we::Settings::of(original);
    let scene = crate::pkg::read_pkg(&package_path(&folder), &settings)?;
    compose(&scene)
}

pub fn compose(scene: &ScenePkg) -> Result<Composed> {
    let (cw, ch) = match (scene.canvas_width, scene.canvas_height) {
        // "auto" projection: the first layer sits in the middle of the canvas.
        (0, _) | (_, 0) => match scene.layers.first() {
            Some(l) if l.x > 0.0 && l.y > 0.0 => (l.x * 2.0, l.y * 2.0),
            _ => (1920.0, 1080.0),
        },
        (w, h) => (w as f32, h as f32),
    };
    let k = (MAX_CANVAS / cw.max(ch)).min(1.0);
    let bg = scene.background;
    let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
    let mut canvas = RgbaImage::from_pixel(
        (cw * k).round().max(1.0) as u32,
        (ch * k).round().max(1.0) as u32,
        Rgba([to8(bg[0]), to8(bg[1]), to8(bg[2]), 255]),
    );

    let mut drawn = 0;
    let mut skipped = Vec::new();
    for layer in &scene.layers {
        if !layer.visible || layer.opacity <= 0.0 {
            continue;
        }
        let Some(data) = layer.texture.as_ref().and_then(|t| scene.texture_data.get(t)) else {
            skipped.push(format!("{}: no texture inside the package", layer.name));
            continue;
        };
        let texture = match tex::decode_tex_bytes(data) {
            Ok(t) => t.to_rgba8(),
            Err(e) => {
                skipped.push(format!("{}: {e:#}", layer.name));
                continue;
            }
        };
        match world_transform(scene, layer) {
            Some(world) => {
                draw(&mut canvas, &texture, layer, world, k, ch);
                drawn += 1;
            }
            None => continue, // hidden through a parent
        }
    }
    if drawn == 0 {
        bail!("no layer could be drawn ({})", skipped.join("; "));
    }
    Ok(Composed { image: canvas, drawn, skipped })
}

/// Apply the parent chain. `None` when a parent is invisible.
pub(crate) fn world_transform(scene: &ScenePkg, layer: &PkgLayer) -> Option<Node> {
    Some(transform(scene, layer)).filter(|n| n.visible)
}

/// Apply the parent chain; `visible` tells whether every parent is.
pub(crate) fn transform(scene: &ScenePkg, layer: &PkgLayer) -> Node {
    let mut n = Node {
        x: layer.x,
        y: layer.y,
        scale_x: layer.scale_x,
        scale_y: layer.scale_y,
        angle: layer.angle_z,
        visible: true,
        parent: layer.parent,
    };
    for _ in 0..16 {
        let Some(p) = n.parent.and_then(|id| scene.nodes.get(&id)) else { break };
        n.visible &= p.visible;
        let (s, c) = p.angle.sin_cos();
        let (lx, ly) = (n.x * p.scale_x, n.y * p.scale_y);
        n.x = p.x + lx * c - ly * s;
        n.y = p.y + lx * s + ly * c;
        n.scale_x *= p.scale_x;
        n.scale_y *= p.scale_y;
        n.angle += p.angle;
        n.parent = p.parent;
    }
    n
}

fn draw(canvas: &mut RgbaImage, tex: &RgbaImage, layer: &PkgLayer, t: Node, k: f32, canvas_h: f32) {
    let (w, h) = layer.size.unwrap_or((tex.width() as f32, tex.height() as f32));
    let (dw, dh) = (w * t.scale_x * k, h * t.scale_y * k);
    if dw.abs() < 0.5 || dh.abs() < 0.5 {
        return;
    }
    // Scene coordinates have y pointing up; pictures have y pointing down.
    let a = layer.alignment.as_str();
    let ax = if a.contains("left") {
        0.5
    } else if a.contains("right") {
        -0.5
    } else {
        0.0
    };
    let ay = if a.contains("top") {
        -0.5
    } else if a.contains("bottom") {
        0.5
    } else {
        0.0
    };
    let (s, c) = t.angle.sin_cos();
    let (ox, oy) = (ax * dw.abs(), ay * dh.abs());
    let cx = t.x * k + ox * c - oy * s;
    let cy = (canvas_h * k) - (t.y * k + ox * s + oy * c);

    let ex = (dw * c).abs() / 2.0 + (dh * s).abs() / 2.0;
    let ey = (dw * s).abs() / 2.0 + (dh * c).abs() / 2.0;
    let x0 = (cx - ex).floor().max(0.0) as u32;
    let y0 = (cy - ey).floor().max(0.0) as u32;
    let x1 = (cx + ex).ceil().clamp(0.0, canvas.width() as f32) as u32;
    let y1 = (cy + ey).ceil().clamp(0.0, canvas.height() as f32) as u32;

    let (tw, th) = (tex.width() as f32, tex.height() as f32);
    for y in y0..y1 {
        for x in x0..x1 {
            // Inverse transform: canvas pixel -> position inside the layer.
            let (px, py) = (x as f32 + 0.5 - cx, cy - (y as f32 + 0.5));
            let u = (px * c + py * s) / dw + 0.5;
            let v = 0.5 - (-px * s + py * c) / dh;
            if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                continue;
            }
            let src = sample(tex, u * tw - 0.5, v * th - 0.5);
            let alpha = src[3] / 255.0 * layer.opacity;
            if alpha <= 0.0 {
                continue;
            }
            let dst = canvas.get_pixel_mut(x, y);
            for i in 0..3 {
                let col = src[i] * layer.color[i];
                let old = dst[i] as f32;
                let new = if layer.additive { old + col * alpha } else { old + (col - old) * alpha };
                dst[i] = new.clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Bilinear sample with clamped edges.
fn sample(t: &RgbaImage, x: f32, y: f32) -> [f32; 4] {
    let (mx, my) = (t.width() - 1, t.height() - 1);
    let (x, y) = (x.clamp(0.0, mx as f32), y.clamp(0.0, my as f32));
    let (x0, y0) = (x as u32, y as u32);
    let (x1, y1) = ((x0 + 1).min(mx), (y0 + 1).min(my));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let p = [t.get_pixel(x0, y0), t.get_pixel(x1, y0), t.get_pixel(x0, y1), t.get_pixel(x1, y1)];
    std::array::from_fn(|i| {
        let top = p[0][i] as f32 * (1.0 - fx) + p[1][i] as f32 * fx;
        let bottom = p[2][i] as f32 * (1.0 - fx) + p[3][i] as f32 * fx;
        top * (1.0 - fy) + bottom * fy
    })
}

/// Compose and save, printing what was left out.
pub fn save_png(folder: &Path, out: &Path) -> Result<()> {
    let c = compose_folder(folder)?;
    c.image.save(out).with_context(|| format!("saving {}", out.display()))?;
    println!("drawn layers: {}, skipped: {}", c.drawn, c.skipped.len());
    for s in c.skipped.iter().take(10) {
        println!("  skipped {s}");
    }
    Ok(())
}

/// Plasma draws desktop icons in the same window as its own wallpaper, so a
/// layer-shell surface hides them. A still scene is therefore handed to
/// Plasma itself: icons stay visible and no process has to keep running.
///
/// Returns `false` when this is not a Plasma session.
pub fn apply_to_plasma(folder: &Path) -> Result<bool> {
    if !crate::plasma::is_plasma() {
        return Ok(false);
    }
    let composed = compose_folder(folder)?;
    let dir = dirs::data_dir().context("no data directory")?.join("wallkiln/stills");
    std::fs::create_dir_all(&dir)?;
    // One file per wallpaper: Plasma ignores a new picture under an old name.
    let name = folder.file_name().and_then(|n| n.to_str()).unwrap_or("scene");
    let out = dir.join(format!("{name}.png"));
    composed.image.save(&out)?;
    crate::plasma::apply_image(&out)?;
    Ok(true)
}
