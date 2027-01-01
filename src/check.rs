// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! check.rs — Analyse a wallpaper folder and report what of it `run` can show.
//!
//! Output is plain text, one line per finding, prefixed with:
//!   ✓  supported / found
//!   ⚠  partial support or warning
//!   ✗  not supported / missing

use std::path::Path;

/// Run the check and print results to stdout.
pub fn check_folder(path: &Path) {
    println!("\nAnalysing: {}", path.display());
    println!("{}", "─".repeat(60));

    if path.join("project.json").exists() {
        check_we_folder(path);
    } else {
        println!("  ✗  No project.json found.");
        println!("     This does not look like a wallpaper folder.");
        return;
    }

    println!();
}

// ── Wallpaper Engine folder ───────────────────────────────────────────────────

fn check_we_folder(original: &Path) {
    println!("  Format: Wallpaper Engine (project.json)");
    let (base, _) = crate::library::resolve_preset(original);
    if base != original {
        println!("  ✓  preset of {}", base.display());
    }
    let path = base.as_path();

    let project = match crate::library::read_project(path) {
        Ok(p) => p,
        Err(e) => {
            println!("  ✗  {e:#}");
            return;
        }
    };
    let file = project["file"].as_str();

    println!("  ✓  project.json");
    println!("  ✓  title: \"{}\"", project["title"].as_str().unwrap_or("(none)"));
    let we_type = crate::library::project_kind(&project);
    let we_type = if we_type.is_empty() { "unknown".to_owned() } else { we_type };
    println!("  ✓  type: {we_type}");

    match we_type.as_str() {
        "video" => check_we_video(path, file),
        "image" => check_we_image(path, file),
        "scene" => check_we_scene(path, file),
        "web" => check_we_web(path, file),
        "application" => println!("  run:     ✗  a program (.exe): WallKiln does not run those, as they can do anything on this computer"),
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
        println!("  run:     ✓  Supported (played as the wallpaper video)");
    } else {
        println!("  ✗  No video file found (expected mp4/webm/mkv)");
        println!("  run:     ✗  Missing video file");
    }
}

fn check_we_image(path: &Path, file_hint: Option<&str>) {
    let found = find_file(path, file_hint, &["png", "jpg", "jpeg", "bmp", "gif"]);
    if let Some(f) = found {
        println!("  ✓  image file: {}", f.display());
        println!();
        println!("  run:     ✓  Supported");
    } else {
        println!("  ✗  No image file found");
        println!("  run:     ✗  Missing image file");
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
            match crate::pkg::read_pkg(&pkg_path, &crate::we::Settings::of(path).1) {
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
                    for line in variants(&pkg_path, &crate::we::Settings::of(path).1) {
                        println!("  {line}");
                    }
                    if !all_parsed {
                        println!(
                            "  ✗  {} image object(s) in scene.json but only {} layer(s) parsed \
                                   (model/material lookup failed for some)",
                            scene.image_object_count,
                            scene.layers.len()
                        );
                    }
                    if !scene.shaders.is_empty() {
                        println!("  ✓  custom shaders: run through OpenGL");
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
        let mut failed = 0usize;
        for entry in &tex_files {
            let p = entry.path();
            if std::fs::read(&p).is_ok_and(|d| crate::tex::video_part(&d).is_some()) {
                convertible += 1;
                println!("  ✓  {}: a video", p.file_name().unwrap_or_default().to_string_lossy());
                continue;
            }
            match crate::tex::decode_tex(&p) {
                Ok(_) => {
                    convertible += 1;
                    println!("  ✓  {}: decodable", p.file_name().unwrap_or_default().to_string_lossy());
                }
                Err(e) => {
                    failed += 1;
                    println!("  ⚠  {}: {e}", p.file_name().unwrap_or_default().to_string_lossy());
                }
            }
        }
        println!("  {}  {}/{} textures decodable", if failed == 0 { "✓" } else { "⚠" }, convertible, tex_files.len());
    }

    println!();
    let gaps = crate::support::scene_gaps(path);
    let how = if crate::plasma::live_ready() && crate::support::drawn_live(path) {
        "drawn live, as it changes with sound, the mouse, the time or the media player"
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
}

/// A line for each setting that picks variants of textures.
fn variants(package: &Path, settings: &crate::we::Settings) -> Vec<String> {
    let wanted = |name: &str| if name.ends_with(".tex") { crate::tex::HEAD } else { 0 };
    let heads = crate::pkg::read_starts(package, wanted).unwrap_or_default();
    // The textures of each setting, and how many of them have a variant for its value now.
    let mut by = std::collections::BTreeMap::<String, (usize, usize)>::new();
    for head in heads.values() {
        let mut of = std::collections::BTreeMap::<String, bool>::new();
        for c in crate::tex::conditions(head) {
            *of.entry(c.name.clone()).or_default() |= c.holds(settings);
        }
        for (name, held) in of {
            let count = by.entry(name).or_default();
            count.0 += 1;
            count.1 += held as usize;
        }
    }
    by.into_iter()
        .map(|(name, (all, held))| match settings.get(&name) {
            Some(value) => {
                let value = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
                format!("✓  texture variants by \"{name}\": {all} texture(s), {held} show a variant for its value \"{value}\"")
            }
            None => {
                format!("⚠  texture variants by \"{name}\", which the wallpaper does not have: {all} texture(s) keep their usual picture")
            }
        })
        .collect()
}

fn check_we_web(path: &Path, file_hint: Option<&str>) {
    let index = file_hint.and_then(|f| crate::library::inside(path, f)).unwrap_or_else(|| path.join("index.html"));

    if index.exists() {
        println!("  ✓  web entry point: {}", index.display());
        println!();
        let gaps = crate::support::page_gaps(path);
        let net = if crate::plasma::web_guard_ready() {
            "internet through https only, its own files only"
        } else {
            "without access to the internet"
        };
        if gaps.is_empty() {
            println!("  run:     ✓  Works (a web page, {net})");
        } else {
            println!("  run:     ⚠  Partial (a web page, {net})");
            for gap in gaps {
                println!("           ⚠  {gap}");
            }
        }
    } else {
        println!("  ✗  No index.html found");
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn find_file(dir: &Path, hint: Option<&str>, exts: &[&str]) -> Option<std::path::PathBuf> {
    if let Some(p) = hint.and_then(|name| crate::library::inside(dir, name)) {
        return Some(p);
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
