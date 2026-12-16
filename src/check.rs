// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! check.rs — Analyse a wallpaper folder and report what `run` and `convert`
//! support for it.
//!
//! Output is plain text, one line per finding, prefixed with:
//!   ✓  supported / found
//!   ⚠  partial support or warning
//!   ✗  not supported / missing

use serde::Deserialize;
use std::path::Path;

/// Run the check and print results to stdout.
pub fn check_folder(path: &Path) {
    println!("\nAnalysing: {}", path.display());
    println!("{}", "─".repeat(60));

    // ── Detect folder type ────────────────────────────────────────────────────
    let manifest_json = path.join("manifest.json");
    let project_json = path.join("project.json");

    if manifest_json.exists() {
        check_wallkiln_folder(path);
    } else if project_json.exists() {
        check_we_folder(path);
    } else {
        println!("  ✗  No manifest.json or project.json found.");
        println!("     This does not look like a WallKiln or Wallpaper Engine folder.");
        return;
    }

    println!();
}

// ── WallKiln native folder ────────────────────────────────────────────────────

fn check_wallkiln_folder(path: &Path) {
    println!("  Format: WallKiln native (manifest.json)");

    match crate::format::load_manifest(path) {
        Err(e) => {
            println!("  ✗  manifest.json could not be parsed: {e}");
            return;
        }
        Ok(m) => {
            println!("  ✓  manifest.json  version={}", m.version);
            println!("  ✓  name: \"{}\"", m.name);
            println!("  ✓  type: {:?}", m.kind);

            use crate::format::WallpaperType;
            match m.kind {
                WallpaperType::Video => {
                    if let Some(v) = &m.video {
                        let vp = path.join(&v.source);
                        if vp.exists() {
                            println!("  ✓  video: {}", v.source);
                            println!("  ✓  run: fully supported (mpv required at runtime)");
                        } else {
                            println!("  ✗  video file missing: {}", v.source);
                        }
                    } else {
                        println!("  ✗  manifest type=video but no [video] section");
                    }
                }
                WallpaperType::Image => {
                    if let Some(img) = &m.image {
                        let ip = path.join(&img.source);
                        if ip.exists() {
                            println!("  ✓  image: {}", img.source);
                            println!("  ✓  run: fully supported");
                        } else {
                            println!("  ✗  image file missing: {}", img.source);
                        }
                    } else {
                        println!("  ✗  manifest type=image but no [image] section");
                    }
                }
                WallpaperType::Scene => {
                    if let Some(s) = &m.scene {
                        println!("  ✓  scene: {} layer(s), {} fps", s.layers.len(), s.fps);
                        for (i, layer) in s.layers.iter().enumerate() {
                            let asset_ok = if layer.source.is_empty() {
                                true // procedural / color layer
                            } else {
                                path.join(&layer.source).exists()
                            };
                            let mark = if asset_ok { "✓" } else { "✗" };
                            println!("    {mark}  layer {i}: \"{}\" ({:?}) → {}", layer.name, layer.kind, layer.source);
                            for eff in &layer.effects {
                                use crate::format::EffectDef;
                                if matches!(eff, EffectDef::Unknown) {
                                    println!("      ⚠  unknown effect in manifest (skipped at render)");
                                }
                            }
                        }
                        println!("  ✓  run: supported (image layers, procedural shaders)");
                        println!("  ⚠  GLSL custom shaders: planned (naga integration)");
                    } else {
                        println!("  ✗  manifest type=scene but no [scene] section");
                    }
                }
            }
        }
    }
}

// ── Wallpaper Engine folder ───────────────────────────────────────────────────

fn check_we_folder(original: &Path) {
    println!("  Format: Wallpaper Engine (project.json)");
    let (base, _) = crate::library::resolve_preset(original);
    if base != original {
        println!("  ✓  preset of {}", base.display());
    }
    let path = base.as_path();

    let pj_path = path.join("project.json");
    let text = match std::fs::read_to_string(&pj_path) {
        Ok(t) => t,
        Err(e) => {
            println!("  ✗  Could not read project.json: {e}");
            return;
        }
    };

    #[derive(Deserialize)]
    struct Proj {
        title: Option<String>,
        file: Option<String>,
    }
    let proj: Proj = match serde_json::from_str(&text) {
        Ok(p) => p,
        Err(e) => {
            println!("  ✗  project.json parse error: {e}");
            return;
        }
    };

    println!("  ✓  project.json");
    println!("  ✓  title: \"{}\"", proj.title.as_deref().unwrap_or("(none)"));
    let we_type = serde_json::from_str(&text).map(|v| crate::library::project_kind(&v)).unwrap_or_default();
    let we_type = if we_type.is_empty() { "unknown".to_owned() } else { we_type };
    println!("  ✓  type: {we_type}");

    match we_type.as_str() {
        "video" => check_we_video(path, proj.file.as_deref()),
        "image" => check_we_image(path, proj.file.as_deref()),
        "scene" => check_we_scene(path, proj.file.as_deref()),
        "web" => check_we_web(path, proj.file.as_deref()),
        other => {
            println!("  ✗  WallKiln does not support WE type '{other}'.");
            println!("     Supported: video, image, scene, web.");
        }
    }
}

fn check_we_video(path: &Path, file_hint: Option<&str>) {
    let found = find_file(path, file_hint, &["mp4", "webm", "mkv", "avi"]);
    if let Some(f) = found {
        println!("  ✓  video file: {}", f.display());
        println!();
        println!("  run:     ✓  Supported (direct mpv playback)");
        println!("  convert: ✓  Supported (copy video + write manifest.json)");
    } else {
        println!("  ✗  No video file found (expected mp4/webm/mkv)");
        println!("  run:     ✗  Missing video file");
        println!("  convert: ✗  Missing video file");
    }
}

fn check_we_image(path: &Path, file_hint: Option<&str>) {
    let found = find_file(path, file_hint, &["png", "jpg", "jpeg", "bmp", "gif"]);
    if let Some(f) = found {
        println!("  ✓  image file: {}", f.display());
        println!();
        println!("  run:     ✓  Supported");
        println!("  convert: ✓  Supported (copy image + write manifest.json)");
    } else {
        println!("  ✗  No image file found");
        println!("  run:     ✗  Missing image file");
        println!("  convert: ✗  Missing image file");
    }
}

fn check_we_scene(path: &Path, file_hint: Option<&str>) {
    // project.json "file" = entry *inside* the pkg (e.g. "scene.json").
    // The pkg archive itself is <stem>.pkg (e.g. "scene.pkg").
    let pkg_path = file_hint
        .and_then(|f| std::path::Path::new(f).file_stem())
        .map(|stem| path.join(format!("{}.pkg", stem.to_string_lossy())))
        .unwrap_or_else(|| path.join("scene.pkg"));

    println!();
    println!("  — scene.pkg:");
    if pkg_path.exists() {
        if crate::pkg::is_valid_pkg(&pkg_path) {
            match crate::pkg::read_pkg(&pkg_path) {
                Ok(scene) => {
                    let other = scene.total_objects.saturating_sub(scene.image_object_count);
                    let all_parsed = scene.layers.len() == scene.image_object_count;
                    let mark = if all_parsed { "✓" } else { "✗" };
                    let canvas = if scene.canvas_width > 0 {
                        format!("  canvas {}×{}", scene.canvas_width, scene.canvas_height)
                    } else {
                        String::new()
                    };
                    println!(
                        "  {mark}  scene.pkg: {} image layer(s) of {} object(s) \
                               ({} image, {} other){}",
                        scene.layers.len(),
                        scene.total_objects,
                        scene.image_object_count,
                        other,
                        canvas
                    );
                    println!("       {} texture(s)  {} shader(s)", scene.textures.len(), scene.shaders.len());
                    if !all_parsed {
                        println!(
                            "  ✗  {} image object(s) in scene.json but only {} layer(s) parsed \
                                   (model/material lookup failed for some)",
                            scene.image_object_count,
                            scene.layers.len()
                        );
                    }
                    if !scene.shaders.is_empty() {
                        println!(
                            "  ⚠  Custom GLSL shaders found \
                                   (GLSL→SPIR-V via naga: planned)"
                        );
                    }
                }
                Err(e) => {
                    println!("  ⚠  scene.pkg: found but could not be parsed: {e}");
                }
            }
        } else {
            println!("  ⚠  scene.pkg: unrecognised magic bytes (unknown version)");
        }
    } else {
        println!("  ✗  scene.pkg: not found");
    }

    // .tex textures
    println!();
    println!("  — .tex textures:");
    let tex_files: Vec<_> = std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("tex"))
        .collect();

    if tex_files.is_empty() {
        println!("  ⚠  No .tex files found");
    } else {
        let mut convertible = 0usize;
        let mut dxt_count = 0usize;
        for entry in &tex_files {
            let p = entry.path();
            match crate::tex::decode_tex(&p) {
                Ok(_) => {
                    convertible += 1;
                    println!("  ✓  {}: decodable", p.file_name().unwrap_or_default().to_string_lossy());
                }
                Err(e) => {
                    dxt_count += 1;
                    println!("  ⚠  {}: {e}", p.file_name().unwrap_or_default().to_string_lossy());
                }
            }
        }
        println!(
            "  {}  {}/{} textures decodable{}",
            if dxt_count == 0 { "✓" } else { "⚠" },
            convertible,
            tex_files.len(),
            if dxt_count > 0 { " (DXT block compression not yet supported)" } else { "" }
        );
    }

    println!();
    let gaps = crate::support::scene_gaps(path);
    let how = if crate::plasma::live_ready() && crate::support::reacts_to_sound(path) {
        "drawn live, reacting to the sound that plays"
    } else {
        "effects and particles baked into a video loop"
    };
    if gaps.is_empty() {
        println!("  run:     ✓  Works ({how})");
    } else {
        println!("  run:     ⚠  Partial ({how})");
        for gap in gaps {
            println!("           ⚠  {gap}");
        }
    }
    println!("  convert: ⚠  Partial (textures + manifest; shader effects need GLSL compiler)");
}

fn check_we_web(path: &Path, file_hint: Option<&str>) {
    let index = file_hint.map(|f| path.join(f)).unwrap_or_else(|| path.join("index.html"));

    if index.exists() {
        println!("  ✓  web entry point: {}", index.display());
        println!();
        println!("  run:     ⚠  KDE Plasma only; no network, sound reaction or media info");
        println!("  convert: ✓  Supported (copy web files + write manifest.json)");
    } else {
        println!("  ✗  No index.html found");
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn find_file(dir: &Path, hint: Option<&str>, exts: &[&str]) -> Option<std::path::PathBuf> {
    if let Some(name) = hint {
        let p = dir.join(name);
        if p.exists() {
            return Some(p);
        }
    }
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        let p = e.path();
        let ext = p.extension()?.to_str()?.to_lowercase();
        if exts.iter().any(|&x| x == ext) {
            Some(p)
        } else {
            None
        }
    })
}
