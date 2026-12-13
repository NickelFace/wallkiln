// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! format.rs — WallKiln native wallpaper format.
//!
//! A WallKiln wallpaper is a **folder** containing a `manifest.json` file
//! and any media assets (images, video) the manifest references.
//!
//! # Folder layout
//! ```text
//! my-wallpaper/
//!   manifest.json   ← required: metadata + scene description
//!   preview.png     ← optional: thumbnail shown in the picker
//!   bg.png          ← example asset referenced by a layer
//!   wallpaper.mp4   ← example asset for a video wallpaper
//! ```
//!
//! # manifest.json — video example
//! ```json
//! {
//!   "version": 1,
//!   "name": "Ocean Drive",
//!   "type": "video",
//!   "video": { "source": "loop.mp4", "loop": true, "audio": false }
//! }
//! ```
//!
//! # manifest.json — scene example
//! ```json
//! {
//!   "version": 1,
//!   "name": "Space Garden",
//!   "type": "scene",
//!   "scene": {
//!     "fps": 30,
//!     "background": "#000000",
//!     "layers": [
//!       {
//!         "name": "nebula",
//!         "type": "image",
//!         "source": "nebula.png",
//!         "opacity": 0.9,
//!         "parallax": 0.05,
//!         "effects": [{"type": "tint", "color": "#4466ff", "strength": 0.3}]
//!       }
//!     ]
//!   }
//! }
//! ```

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

// ── Top-level manifest ────────────────────────────────────────────────────────

/// Top-level `manifest.json` for a WallKiln wallpaper folder.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WallpaperManifest {
    /// Format version — currently always 1.
    pub version: u32,

    /// Human-readable name shown in the picker.
    pub name: String,

    /// Optional description.
    #[serde(default)]
    pub description: String,

    /// Wallpaper type determines which sub-object is used.
    #[serde(rename = "type")]
    pub kind: WallpaperType,

    /// Path to a preview image (relative to the wallpaper folder).
    pub preview: Option<String>,

    /// Present when `type == "scene"`.
    pub scene: Option<SceneManifest>,

    /// Present when `type == "video"`.
    pub video: Option<VideoManifest>,

    /// Present when `type == "image"`.
    pub image: Option<ImageManifest>,
}

/// Which rendering mode this wallpaper uses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WallpaperType {
    /// Layered scene with optional effects (stage b+d of WallKiln).
    Scene,
    /// A video file played by mpv (stage a of WallKiln).
    Video,
    /// A single static image (stage b of WallKiln).
    Image,
}

// ── Scene manifest ────────────────────────────────────────────────────────────

/// Description of a layered animated scene.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneManifest {
    /// Target frame-rate.  Defaults to 30 fps.
    #[serde(default = "default_scene_fps")]
    pub fps: u32,

    /// Background fill colour as a CSS hex string, e.g. `"#000000"`.
    #[serde(default)]
    pub background: String,

    /// Ordered list of layers, painted back-to-front.
    #[serde(default)]
    pub layers: Vec<LayerDef>,
}

fn default_scene_fps() -> u32 { 30 }

/// A single layer within a scene.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerDef {
    /// Name for debugging / editor display.
    #[serde(default)]
    pub name: String,

    /// What kind of content this layer renders.
    #[serde(rename = "type")]
    pub kind: LayerType,

    /// Relative path to the asset file (image) within the wallpaper folder.
    /// Not used for `LayerType::Color`.
    #[serde(default)]
    pub source: String,

    /// Horizontal center position in normalized screen coordinates [0, 1].
    /// 0.5 = center.
    #[serde(default = "half")]
    pub x: f32,

    /// Vertical center position in normalized screen coordinates [0, 1].
    /// 0.5 = center.
    #[serde(default = "half")]
    pub y: f32,

    /// Horizontal scale multiplier (1.0 = natural size relative to screen height).
    #[serde(default = "one")]
    pub scale_x: f32,

    /// Vertical scale multiplier.
    #[serde(default = "one")]
    pub scale_y: f32,

    /// Layer opacity [0.0, 1.0].
    #[serde(default = "one")]
    pub opacity: f32,

    /// Parallax depth [0.0, 1.0].  0 = no movement, 1 = full cursor tracking.
    #[serde(default)]
    pub parallax: f32,

    /// Optional simple looping animation.
    pub animation: Option<AnimationDef>,

    /// Visual effects applied to this layer, in order.
    #[serde(default)]
    pub effects: Vec<EffectDef>,
}

fn half() -> f32 { 0.5 }
fn one()  -> f32 { 1.0 }

/// Content types a layer can render.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LayerType {
    /// Renders an image file (PNG / JPEG).
    Image,
    /// Fills with a solid colour; uses the `background` field of the layer.
    Color,
    /// Renders a built-in procedural shader (gradient or nebula).
    Shader,
}

/// Simple looping animation for a layer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimationDef {
    /// Animation style.
    #[serde(rename = "type")]
    pub kind: AnimationType,
    /// Speed multiplier (1.0 = default rate).
    #[serde(default = "one")]
    pub speed: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimationType {
    /// Ping-pong horizontal drift.
    Drift,
    /// Constant vertical scroll.
    ScrollVertical,
    /// Constant horizontal scroll.
    ScrollHorizontal,
}

// ── Effects ───────────────────────────────────────────────────────────────────
//
// Each effect is an inline JSON object with a "type" discriminant.
// Unknown types are preserved in the parsed enum as `Unknown { type_name }`.

/// One visual effect applied to a layer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EffectDef {
    /// Multiply every pixel by a colour tint.
    Tint {
        /// CSS hex colour string, e.g. `"#ff4400"`.
        color: String,
        /// How strongly to apply the tint [0.0, 1.0].
        #[serde(default = "one")]
        strength: f32,
    },
    /// Sinusoidal wave distortion.
    Waves {
        /// Displacement strength in UV units [0.0, 1.0].
        #[serde(default = "default_wave_amplitude")]
        amplitude: f32,
        /// Wave cycles across the image.
        #[serde(default = "default_wave_frequency")]
        frequency: f32,
        /// Animation speed multiplier.
        #[serde(default = "one")]
        speed: f32,
    },
    /// Constant-speed UV scroll.
    Scroll {
        /// Horizontal scroll speed (UV units per second).
        #[serde(default)]
        speed_x: f32,
        /// Vertical scroll speed (UV units per second).
        #[serde(default)]
        speed_y: f32,
    },
    /// Mouse-cursor parallax offset (overrides the layer's `parallax` field).
    Parallax {
        /// Depth [0.0, 1.0].
        #[serde(default = "default_parallax_depth")]
        depth: f32,
    },
    /// Box blur.
    Blur {
        /// Blur radius in pixels.
        #[serde(default = "default_blur_radius")]
        radius: f32,
    },
    /// Additive glow.
    Glow {
        /// Glow intensity.
        #[serde(default = "one")]
        strength: f32,
        /// Glow spread radius in pixels.
        #[serde(default = "default_blur_radius")]
        radius: f32,
    },
    /// An effect type this version of WallKiln does not recognise.
    /// Stored so we can warn the user; silently skipped at render time.
    #[serde(other)]
    Unknown,
}

fn default_wave_amplitude() -> f32 { 0.02 }
fn default_wave_frequency() -> f32 { 4.0 }
fn default_parallax_depth() -> f32 { 0.1 }
fn default_blur_radius()    -> f32 { 3.0 }

// ── Video manifest ────────────────────────────────────────────────────────────

/// A video-wallpaper manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoManifest {
    /// Relative path to the video file (mp4, webm, mkv, …).
    pub source: String,

    /// Loop the video.  Almost always `true`.
    #[serde(default = "default_true")]
    pub loop_playback: bool,

    /// Enable audio.  Almost always `false` for a background.
    #[serde(default)]
    pub audio: bool,
}

fn default_true() -> bool { true }

// ── Image manifest ────────────────────────────────────────────────────────────

/// A static-image wallpaper manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageManifest {
    /// Relative path to the image (PNG, JPEG, …).
    pub source: String,
}

// ── I/O helpers ───────────────────────────────────────────────────────────────

/// Load a `manifest.json` from a wallpaper folder.
///
/// Returns an error if the folder does not exist, the manifest is missing,
/// or the JSON is malformed.
pub fn load_manifest(wallpaper_dir: &Path) -> Result<WallpaperManifest> {
    let path = wallpaper_dir.join("manifest.json");
    if !path.exists() {
        bail!(
            "No manifest.json found in wallpaper folder: {}",
            wallpaper_dir.display()
        );
    }
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("reading {}", path.display()))?;
    let manifest: WallpaperManifest = serde_json::from_str(&text)
        .with_context(|| format!("parsing {}", path.display()))?;
    if manifest.version != 1 {
        bail!(
            "Unsupported manifest version {} in {}",
            manifest.version,
            path.display()
        );
    }
    Ok(manifest)
}

/// Return the full path to a file referenced in the manifest.
pub fn asset_path(wallpaper_dir: &Path, relative: &str) -> PathBuf {
    wallpaper_dir.join(relative)
}
