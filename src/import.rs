// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! import.rs — Importer for Wallpaper Engine wallpaper folders.
//!
//! This module reads a **locally-stored** Wallpaper Engine workshop folder
//! (the kind you download with a Steam client) and converts it to the
//! WallKiln native format.
//!
//! # What it handles
//! | WE type  | Conversion                                           |
//! |----------|------------------------------------------------------|
//! | `video`  | Copies the mp4/webm file; writes `manifest.json`    |
//! | `image`  | Copies the image; writes `manifest.json`            |
//! | `scene`  | Converts `.tex` images; reconstructs layers from    |
//! |          | `scene.pkg` where the format is understood          |
//!
//! # What is skipped
//! - Proprietary shaders / effects (`*.glsl` or unknown material nodes)
//! - Particle systems
//! - Sound tracks
//! - Everything in `scene.pkg` that uses an unrecognised binary opcode
//!
//! Each skipped item produces a printed warning so users know what
//! they are missing.
//!
//! # Legal notice
//! The importer only reads files the user already owns.  It never downloads
//! anything from Steam, Valve, or the Workshop.  You are responsible for
//! having the right to use the content you import.
//!
//! # Does not require
//! - Steam client
//! - `~/.steam` or `steamapps/` on the system path
//! - Wallpaper Engine itself
//!
//! # Reference format information
//! The `.pkg` and `.tex` binary formats are documented through community
//! research; the open-source project linux-wallpaperengine was consulted
//! as a format reference only.  No code from that project is included here.

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};

use crate::format::{
    ImageManifest, LayerDef, LayerType, SceneManifest, VideoManifest,
    WallpaperManifest, WallpaperType,
};

// ── Entry point ───────────────────────────────────────────────────────────────

/// Import a Wallpaper Engine wallpaper folder into a WallKiln folder.
///
/// `src` — path to the WE workshop folder containing `project.json`.
/// `dst` — path where the new WallKiln wallpaper folder will be created.
///
/// Prints a legal notice, then converts the content, warning about anything
/// that cannot be automatically translated.
pub fn import_wallpaper(src: &Path, dst: &Path) -> Result<()> {
    // ── Legal notice ─────────────────────────────────────────────────────────
    println!();
    println!("╔══════════════════════════════════════════════════════════════╗");
    println!("║               WallKiln — Import Notice                      ║");
    println!("║                                                              ║");
    println!("║  You are responsible for having the rights to use the       ║");
    println!("║  content you import.  WallKiln never downloads or           ║");
    println!("║  distributes wallpaper assets; it only reads files you       ║");
    println!("║  already own on your local machine.                          ║");
    println!("╚══════════════════════════════════════════════════════════════╝");
    println!();

    // ── Read project.json ────────────────────────────────────────────────────
    let project_json = src.join("project.json");
    if !project_json.exists() {
        bail!("No project.json found in {}", src.display());
    }

    let text = std::fs::read_to_string(&project_json)
        .with_context(|| format!("reading {}", project_json.display()))?;
    let project: WeProject = serde_json::from_str(&text)
        .with_context(|| format!("parsing {}", project_json.display()))?;

    println!("Importing:  {}", project.title.as_deref().unwrap_or("(untitled)"));
    println!("WE type:    {}", project.kind.as_deref().unwrap_or("unknown"));
    println!("Source:     {}", src.display());
    println!("Output:     {}", dst.display());
    println!();

    // Create destination directory
    std::fs::create_dir_all(dst)
        .with_context(|| format!("creating output directory {}", dst.display()))?;

    // ── Dispatch by type ─────────────────────────────────────────────────────
    let we_type = project.kind.as_deref().unwrap_or("unknown").to_lowercase();
    match we_type.as_str() {
        "video" => import_video(src, dst, &project)?,
        "image" => import_image(src, dst, &project)?,
        "scene" => import_scene(src, dst, &project)?,
        other => {
            bail!(
                "Unsupported Wallpaper Engine type '{}'. \
                 WallKiln only imports: video, image, scene.",
                other
            );
        }
    }

    println!("✓ Import complete: {}", dst.display());
    Ok(())
}

// ── project.json structure ────────────────────────────────────────────────────

/// Minimal Wallpaper Engine `project.json` we care about.
/// Any extra fields are ignored — the format contains many more.
#[derive(Debug, Deserialize)]
struct WeProject {
    /// Wallpaper type: "video", "image", "scene", "web", …
    #[serde(rename = "type")]
    kind: Option<String>,

    /// Human-readable title.
    title: Option<String>,

    /// Main file (scene.pkg, video.mp4, image.jpg, …).
    file: Option<String>,

    /// Preview image filename.
    preview: Option<String>,

    /// Optional description text.
    description: Option<String>,
}

// ── Video import ──────────────────────────────────────────────────────────────

fn import_video(src: &Path, dst: &Path, project: &WeProject) -> Result<()> {
    // Find the video file: prefer the explicit "file" field, then scan the folder
    let video_src = find_media_file(src, project.file.as_deref(), &["mp4", "webm", "mkv", "avi"])?;
    let video_name = video_src.file_name().unwrap_or_default().to_string_lossy().to_string();

    println!("Copying video: {video_name}");
    std::fs::copy(&video_src, dst.join(&video_name))
        .with_context(|| format!("copying {}", video_src.display()))?;

    // Copy preview if present
    let preview_name = copy_preview(src, dst, project);

    // Write manifest
    let manifest = WallpaperManifest {
        version:     1,
        name:        project.title.clone().unwrap_or_else(|| "Imported Video".into()),
        description: project.description.clone().unwrap_or_default(),
        kind:        WallpaperType::Video,
        preview:     preview_name,
        scene:       None,
        video:       Some(VideoManifest {
            source:        video_name,
            loop_playback: true,
            audio:         false,
        }),
        image:       None,
    };
    write_manifest(dst, &manifest)?;
    Ok(())
}

// ── Image import ──────────────────────────────────────────────────────────────

fn import_image(src: &Path, dst: &Path, project: &WeProject) -> Result<()> {
    let img_src = find_media_file(src, project.file.as_deref(), &["png", "jpg", "jpeg", "bmp"])?;
    let img_name = img_src.file_name().unwrap_or_default().to_string_lossy().to_string();

    println!("Copying image: {img_name}");
    std::fs::copy(&img_src, dst.join(&img_name))
        .with_context(|| format!("copying {}", img_src.display()))?;

    let preview_name = copy_preview(src, dst, project);

    let manifest = WallpaperManifest {
        version:     1,
        name:        project.title.clone().unwrap_or_else(|| "Imported Image".into()),
        description: project.description.clone().unwrap_or_default(),
        kind:        WallpaperType::Image,
        preview:     preview_name,
        scene:       None,
        video:       None,
        image:       Some(ImageManifest { source: img_name }),
    };
    write_manifest(dst, &manifest)?;
    Ok(())
}

// ── Scene import ──────────────────────────────────────────────────────────────

fn import_scene(src: &Path, dst: &Path, project: &WeProject) -> Result<()> {
    println!("Importing scene...");

    // project.json "file" = entry name inside the pkg (e.g. "scene.json").
    // The pkg archive itself is <stem>.pkg (e.g. "scene.pkg").
    let pkg_path = project
        .file
        .as_deref()
        .and_then(|f| std::path::Path::new(f).file_stem())
        .map(|stem| src.join(format!("{}.pkg", stem.to_string_lossy())))
        .unwrap_or_else(|| src.join("scene.pkg"));

    // ── Collect .tex sources ─────────────────────────────────────────────────
    // Prefer textures extracted from the pkg archive; fall back to loose files
    // in the folder for older WE versions that stored them separately.
    let tex_sources: Vec<(String, Vec<u8>)> = {
        let from_pkg = if pkg_path.exists() {
            crate::pkg::read_pkg(&pkg_path).ok()
                .filter(|s| !s.texture_data.is_empty())
                .map(|s| {
                    let mut v: Vec<(String, Vec<u8>)> = s.texture_data.into_iter().collect();
                    v.sort_by(|a, b| a.0.cmp(&b.0));
                    v
                })
        } else { None };

        from_pkg.unwrap_or_else(|| {
            // Loose .tex files in the source directory
            let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(src)
                .into_iter().flatten().flatten()
                .filter_map(|e| {
                    let p = e.path();
                    if p.extension().and_then(|x| x.to_str()) == Some("tex") {
                        let name = p.file_name()?.to_string_lossy().to_string();
                        let data = std::fs::read(&p).ok()?;
                        Some((name, data))
                    } else { None }
                })
                .collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            v
        })
    };

    // ── Convert .tex → PNG ───────────────────────────────────────────────────
    let mut layers: Vec<LayerDef> = Vec::new();
    let mut tex_warnings: Vec<String> = Vec::new();

    for (name, data) in &tex_sources {
        let stem = std::path::Path::new(name)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let out_name = format!("{stem}.png");

        println!("  Converting texture: {name} → {out_name}");

        match decode_tex_bytes_to_png(data) {
            Ok(png_data) => {
                std::fs::write(dst.join(&out_name), &png_data)
                    .with_context(|| format!("writing {out_name}"))?;

                layers.push(LayerDef {
                    name:      stem.clone(),
                    kind:      LayerType::Image,
                    source:    out_name,
                    x:         0.5,
                    y:         0.5,
                    scale_x:   1.0,
                    scale_y:   1.0,
                    opacity:   1.0,
                    parallax:  0.0,
                    animation: None,
                    effects:   vec![],
                });
            }
            Err(e) => {
                tex_warnings.push(format!("{name}: {e}"));
                println!("  ⚠ Could not decode {name}: {e}");
            }
        }
    }

    // ── Attempt scene.pkg parsing ────────────────────────────────────────────
    // pkg_path is already derived above with the correct stem logic.

    let pkg_warnings = if pkg_path.exists() {
        match read_pkg_layer_names(&pkg_path) {
            Ok(names) => {
                println!("  scene.pkg: found {} layer reference(s) (positions/effects not yet supported)", names.len());
                vec![format!(
                    "scene.pkg layer structure partially read ({} names). \
                     Positions, transforms, materials and effects from scene.pkg \
                     are not yet imported — layers appear stacked at the center.",
                    names.len()
                )]
            }
            Err(e) => {
                vec![format!("scene.pkg: could not parse binary structure: {e}. \
                              Layers placed from .tex files found in the folder instead.")]
            }
        }
    } else {
        vec!["scene.pkg not found; layers constructed from .tex files only.".into()]
    };

    // ── Warn about everything skipped ────────────────────────────────────────
    let all_warnings: Vec<String> = tex_warnings.into_iter().chain(pkg_warnings).collect();
    if !all_warnings.is_empty() {
        println!();
        println!("⚠ The following items were skipped or approximated:");
        for w in &all_warnings {
            println!("  • {w}");
        }
        println!("  You can edit manifest.json in the output folder to adjust layers manually.");
        println!();
    }

    if layers.is_empty() {
        println!("⚠ No layers could be extracted.  Creating a gradient fallback.");
        layers.push(LayerDef {
            name:      "fallback_gradient".into(),
            kind:      LayerType::Shader,
            source:    "gradient".into(),
            x:         0.5, y: 0.5,
            scale_x:   1.0, scale_y: 1.0,
            opacity:   1.0, parallax: 0.0,
            animation: None,
            effects:   vec![],
        });
    }

    let preview_name = copy_preview(src, dst, project);

    let manifest = WallpaperManifest {
        version:     1,
        name:        project.title.clone().unwrap_or_else(|| "Imported Scene".into()),
        description: project.description.clone().unwrap_or_default(),
        kind:        WallpaperType::Scene,
        preview:     preview_name,
        scene:       Some(SceneManifest {
            fps:        30,
            background: "#000000".into(),
            layers,
        }),
        video:  None,
        image:  None,
    };
    write_manifest(dst, &manifest)?;
    Ok(())
}

// ── .tex decoder ──────────────────────────────────────────────────────────────
//
// All decoding logic (JPEG/PNG extraction, zlib decompression) lives in
// tex.rs.  Here we just re-encode the DynamicImage as PNG bytes.

fn decode_tex_bytes_to_png(data: &[u8]) -> Result<Vec<u8>> {
    let img = crate::tex::decode_tex_bytes(data)?;
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .context("re-encoding decoded .tex as PNG")?;
    Ok(out)
}

// ── scene.pkg partial parser ──────────────────────────────────────────────────
//
// scene.pkg is a binary serialisation of Wallpaper Engine's scene graph.
// The format is proprietary; this parser only extracts the string table
// (which often contains layer/material names) and skips everything else.
//
// If the magic bytes are not recognised, we bail immediately so the caller
// can warn the user and fall back to listing .tex files.

fn read_pkg_layer_names(path: &Path) -> Result<Vec<String>> {
    let data = std::fs::read(path)
        .with_context(|| format!("reading {}", path.display()))?;

    if data.len() < 8 {
        bail!("file too small to be a valid scene.pkg");
    }

    // Known scene.pkg magic patterns (community-documented).
    // If we don't recognise the magic we report what we found so the user
    // can file an issue or update this parser.
    let magic4 = &data[0..4];
    if magic4 != b"WPKG" && magic4 != b"SCNE" && &data[0..8] != b"PKGV0001" {
        bail!(
            "unrecognised scene.pkg magic {:?}; \
             this version of WallKiln cannot parse this file",
            String::from_utf8_lossy(magic4)
        );
    }

    // Scan the binary data for null-terminated ASCII strings that look like
    // asset names (contain '.' or '/' and are between 4 and 128 chars long).
    // This is a heuristic — it extracts names without understanding the full
    // binary structure, so results may include false positives.
    let names = extract_strings_from_binary(&data);
    Ok(names)
}

/// Extract printable ASCII strings ≥4 chars from arbitrary binary data.
/// Returns strings that look like filenames (contain a '.' character).
fn extract_strings_from_binary(data: &[u8]) -> Vec<String> {
    let mut results = Vec::new();
    let mut current = Vec::new();

    for &byte in data {
        if byte.is_ascii_graphic() || byte == b' ' {
            current.push(byte as char);
        } else {
            if current.len() >= 4 {
                let s: String = current.iter().collect();
                if s.contains('.') && s.len() <= 128 {
                    results.push(s);
                }
            }
            current.clear();
        }
    }
    results.dedup();
    results
}

// ── Helpers ───────────────────────────────────────────────────────────────────

/// Find a media file in `src_dir`.
/// First tries the explicit `hint` filename, then scans for any file with
/// one of the given extensions.
fn find_media_file(src_dir: &Path, hint: Option<&str>, exts: &[&str]) -> Result<PathBuf> {
    if let Some(name) = hint {
        let p = src_dir.join(name);
        if p.exists() {
            return Ok(p);
        }
        // Hint given but file not found — scan anyway
    }

    for entry in std::fs::read_dir(src_dir)
        .with_context(|| format!("reading {}", src_dir.display()))?
        .flatten()
    {
        let p = entry.path();
        if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            if exts.iter().any(|&e| e.eq_ignore_ascii_case(ext)) {
                return Ok(p);
            }
        }
    }

    bail!(
        "No {} file found in {} (expected one of: {})",
        exts.join("/"),
        src_dir.display(),
        exts.join(", ")
    )
}

/// Copy the preview image (gif/png/jpg) to `dst` and return the filename.
/// Returns `None` if no preview is found (non-fatal).
fn copy_preview(src: &Path, dst: &Path, project: &WeProject) -> Option<String> {
    // Try the explicit preview field first
    if let Some(name) = &project.preview {
        let p = src.join(name);
        if p.exists() {
            let dst_name = p.file_name()?.to_string_lossy().to_string();
            if std::fs::copy(&p, dst.join(&dst_name)).is_ok() {
                // Convert .gif previews to .png for picker compatibility
                if dst_name.to_lowercase().ends_with(".gif") {
                    if let Ok(img) = image::open(dst.join(&dst_name)) {
                        let png_name = dst_name.trim_end_matches(".gif").to_string() + ".png";
                        if img.save(dst.join(&png_name)).is_ok() {
                            let _ = std::fs::remove_file(dst.join(&dst_name));
                            return Some(png_name);
                        }
                    }
                }
                return Some(dst_name);
            }
        }
    }

    // Scan for any preview-like file
    for ext in &["png", "jpg", "jpeg"] {
        let p = src.join(format!("preview.{ext}"));
        if p.exists() {
            let name = format!("preview.{ext}");
            if std::fs::copy(&p, dst.join(&name)).is_ok() {
                return Some(name);
            }
        }
    }
    None
}

/// Serialise and write `manifest.json` to `dst`.
fn write_manifest(dst: &Path, manifest: &WallpaperManifest) -> Result<()> {
    let path = dst.join("manifest.json");
    let text = serde_json::to_string_pretty(manifest)
        .context("serialising manifest")?;
    std::fs::write(&path, text)
        .with_context(|| format!("writing {}", path.display()))?;
    println!("Wrote {}", path.display());
    Ok(())
}
