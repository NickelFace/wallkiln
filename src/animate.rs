// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! animate.rs — turn a moving scene into a looping video.
//!
//! The effect shaders that the scene package brings with it run once on this
//! GPU; afterwards a weak PC only has to play a video.

use crate::compose::{package_path, world_transform};
use crate::fx::{Blend, Depth, Gpu, MeshBuf, Target, Tex};
use crate::model::{self, Mat};
use crate::particles::{Spawn, Sprite, System};
use crate::pkg::{Node, PkgLayer, ScenePkg};
use crate::tex;
use crate::we::{numbers, plain, vec3, Files};
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// Bump when the rendering changes, so cached videos are made again.
const VERSION: u32 = 12;
/// Scenes with 3D models were drawn without them (or without reflections) before this version.
const MODELS_VERSION: u32 = 6;
/// A canvas wider than this (made for several monitors) keeps only its middle in the video.
const WIDEST: f32 = 3.0;
pub const SECONDS: u32 = 20;
/// The end of the loop is cross-faded into its start over this many seconds.
const FADE_SECONDS: f32 = 1.5;

/// How smooth and how large scenes are rendered (Settings, config.toml).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quality {
    pub fps: u32,
    /// The longer side of the picture, at most.
    pub max_side: f32,
}

impl Quality {
    pub fn from_config() -> Quality {
        let cfg = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
        Quality { fps: if cfg.render_fps >= 60 { 60 } else { 30 }, max_side: cfg.render_size.clamp(640, 3840) as f32 }
    }
}

/// Shared headers: from an installed Wallpaper Engine when there is one,
/// otherwise WallKiln's own reduced versions.
pub(crate) fn builtin_header(name: &str) -> Option<&'static str> {
    match name {
        "common.h" => Some(include_str!("../shaders/common.h")),
        "common_blending.h" => Some(include_str!("../shaders/common_blending.h")),
        _ => None,
    }
}

fn assets_dir() -> Option<PathBuf> {
    match std::env::var_os("WALLKILN_ASSETS") {
        Some(p) => Some(PathBuf::from(p)).filter(|p| p.is_dir()),
        None => crate::library::wallpaper_engine_assets(),
    }
}

const PRELUDE: &str = "#version 130
#define GLSL 1
#define HLSL 0
#define mul(a, b) ((b) * (a))
#define texSample2D texture2D
#define texSample2DLod texture2DLod
#define CAST2(x) (vec2(x))
#define CAST3(x) (vec3(x))
#define CAST4(x) (vec4(x))
#define CAST3X3(x) (mat3(x))
#define saturate(x) (clamp(x, 0.0, 1.0))
#define frac fract
#define lerp mix
#define atan2 atan
#define ddx dFdx
#define ddy(x) dFdy(x)
#define fmod(a, b) mod(a, b)
";

/// `// {...}` annotation of a shader line, if it is valid JSON.
fn annotation(line: &str) -> Option<Value> {
    let at = line.find("//")?;
    let json = &line[at..];
    serde_json::from_str(&json[json.find('{')?..]).ok()
}

struct Pass {
    program: glow::Program,
    /// `None` means the picture from before this effect.
    inputs: Vec<Input>,
    target: Option<String>,
    uniforms: Vec<(String, Vec<f32>)>,
}

#[derive(Clone)]
enum Input {
    Previous,
    Buffer(String),
    Fixed(Tex),
}

struct Effect {
    passes: Vec<Pass>,
    buffers: HashMap<String, Target>,
}

enum Source {
    Picture(Tex),
    /// An animated texture (a GIF): frames and the moment each one ends.
    Frames(Vec<(Tex, f32)>),
    /// A layer that applies its effects to what is already on the canvas.
    Canvas,
}

struct Layer {
    source: Source,
    effects: Vec<Effect>,
    ping: [Target; 2],
    center: [f32; 2],
    size: [f32; 2],
    angle: f32,
    tint: [f32; 4],
    additive: bool,
    /// How far the layer moves with the mouse (`parallaxDepth`).
    depth: [f32; 2],
}

/// How the particles of one system are drawn: their material.
struct Style {
    texture: Tex,
    /// Frames of a sprite sheet picture, empty for a single picture.
    sheet: Vec<Tex>,
    additive: bool,
    overbright: f32,
    refract: Option<Refract>,
}

/// A particle system placed on the canvas.
struct Cloud {
    system: System,
    /// The system's own style first, then those of its child systems.
    styles: Vec<Style>,
    /// Canvas position of the origin, pixels per unit on each axis, rotation.
    origin: [f32; 2],
    scale: [f32; 2],
    angle: f32,
    depth: [f32; 2],
}

/// Camera parallax: layers move against the mouse, each by its depth.
#[derive(Clone, Copy)]
struct Parallax {
    amount: f32,
    influence: f32,
}

/// A particle that bends the picture behind it.
#[derive(Clone, Copy)]
struct Refract {
    normal: Tex,
    /// Two-channel normal maps store x and y differently.
    two_channel: bool,
    amount: f32,
}

/// One mesh of a 3D model with its material.
struct Piece {
    buf: MeshBuf,
    pass: Pass,
    textures: Vec<Tex>,
    /// Which texture shows the mirror image of the scene (`_rt_Reflection`).
    reflection: Option<usize>,
    blend: Blend,
    depth: Depth,
}

/// A 3D model (`.mdl`) placed in the scene.
struct Model {
    pieces: Vec<Piece>,
    world: Mat,
    /// Also seen in the floor's mirror (`reflected`).
    reflected: bool,
}

/// Where the camera is at a moment: eye, the point it looks at, and up.
#[derive(Clone, Copy)]
struct Look {
    time: f32,
    eye: [f32; 3],
    center: [f32; 3],
    up: [f32; 3],
}

/// How the scene is looked at, for drawing 3D models.
struct Camera {
    /// Projection, already turned upside down like the stored pictures.
    proj: Mat,
    /// `None` for a flat scene drawn in pixels.
    path: Option<Vec<Look>>,
    ambient: [f32; 3],
    skylight: [f32; 3],
    /// Position, then colour and radius, of up to four lights.
    lights: Vec<([f32; 3], [f32; 4])>,
}

enum Item {
    Layer(Layer),
    Cloud(Cloud),
    Model(Model),
}

struct Loader<'a> {
    gpu: &'a Gpu,
    files: Files,
    textures: HashMap<String, Tex>,
    white: Tex,
    black: Tex,
}

impl Loader<'_> {
    /// The picture's red channel through the particle shader's `smoothstep`,
    /// as a white shape whose alpha is the result.
    fn bokeh_texture(&mut self, name: &str) -> Tex {
        let key = format!("{name}#bokeh");
        if let Some(t) = self.textures.get(&key) {
            return *t;
        }
        let made = self.files.get(&format!("materials/{name}.tex")).and_then(|d| tex::decode_tex_bytes(&d).ok()).and_then(|img| {
            let mut img = img.to_rgba8();
            for p in img.pixels_mut() {
                // Edges of the shader's smoothstep at a middle depth.
                let x = ((p[0] as f32 / 255.0 - 0.25) / 0.5).clamp(0.0, 1.0);
                let v = (x * x * (3.0 - 2.0 * x) * 255.0) as u8;
                p.0 = [v, v, v, v];
            }
            self.gpu.texture(img.width(), img.height(), Some(img.as_raw()), false).ok()
        });
        let t = made.unwrap_or_else(|| self.texture(name));
        self.textures.insert(key, t);
        t
    }

    /// Every frame of a sprite sheet texture; empty when it has only one.
    fn sheet(&mut self, name: &str) -> Vec<Tex> {
        let Some(frames) = self.files.get(&format!("materials/{name}.tex")).and_then(|d| tex::decode_tex_frames(&d).ok()) else {
            return Vec::new();
        };
        if frames.len() < 2 {
            return Vec::new();
        }
        frames.iter().filter_map(|f| self.gpu.texture(f.image.width(), f.image.height(), Some(f.image.as_raw()), true).ok()).collect()
    }

    /// The style of particles with `material`; `dot` stands in for a missing
    /// picture. `Err` when they cannot be drawn.
    fn style(&mut self, material: &Value, dot: Tex) -> Result<Style, String> {
        let pass = &material["passes"][0];
        // A particle shader of the wallpaper's own that blurs by depth turns the
        // picture's brightness into a disc with a soft rim (bokeh).
        let bokeh = pass["shader"].as_str().is_some_and(|s| {
            self.files.pkg.get(&format!("shaders/{s}.frag")).is_some_and(|d| {
                let d = String::from_utf8_lossy(d);
                d.contains("v_Blur") && d.contains("smoothstep")
            })
        });
        let picture = pass["textures"][0].as_str();
        let texture =
            picture.map(|t| if bokeh { self.bokeh_texture(t) } else { self.texture(t) }).filter(|t| t.id != self.white.id).unwrap_or(dot);
        let sheet = match picture {
            Some(t) if !bokeh && texture.id != dot.id => self.sheet(t),
            _ => Vec::new(),
        };
        let overbright = numbers(&pass["constantshadervalues"]["ui_editor_properties_overbright"]).first().copied().unwrap_or(1.0);
        let refract = if pass["combos"]["REFRACT"].as_i64() == Some(1) {
            let normal = pass["textures"][1].as_str().unwrap_or("util/flatnormal");
            // The pixel format is the first number after the header tags.
            let format =
                self.files.get(&format!("materials/{normal}.tex")).and_then(|d| Some(u32::from_le_bytes(d.get(18..22)?.try_into().ok()?)));
            let amount = numbers(&pass["constantshadervalues"]["ui_editor_properties_refract_amount"]).first().copied().unwrap_or(0.05);
            // Without its normal map a refracting particle cannot be drawn.
            let format = format.ok_or_else(|| format!("missing normal map {normal}"))?;
            Some(Refract { normal: self.texture(normal), two_channel: format == 8, amount })
        } else {
            None
        };
        Ok(Style { texture, sheet, additive: pass["blending"] == "additive", overbright, refract })
    }

    fn texture(&mut self, name: &str) -> Tex {
        if let Some(t) = self.textures.get(name) {
            return *t;
        }
        let loaded = self.files.get(&format!("materials/{name}.tex")).and_then(|d| tex::decode_tex_bytes(&d).ok()).and_then(|img| {
            let img = img.to_rgba8();
            self.gpu.texture(img.width(), img.height(), Some(img.as_raw()), true).ok()
        });
        if loaded.is_none() && name != "util/white" {
            log::warn!("texture {name} is not available, using white");
        }
        let t = loaded.unwrap_or(self.white);
        self.textures.insert(name.to_owned(), t);
        t
    }

    fn pass(&mut self, material: &Value, instance: &Value, binds: &[(usize, String)]) -> Result<Pass> {
        let shader = material["shader"].as_str().context("material without shader")?;
        let source = |ext: &str| -> Result<String> {
            let d = self.files.get(&format!("shaders/{shader}.{ext}")).with_context(|| format!("no {shader}.{ext}"))?;
            self.files.expand(&String::from_utf8_lossy(&d), &mut HashSet::new(), false)
        };
        let (vert, frag) = (source("vert")?, source("frag")?);

        let mut combos: HashMap<String, i64> = HashMap::new();
        let mut samplers: HashMap<usize, (Option<String>, Option<String>)> = HashMap::new();
        let mut uniforms: Vec<(String, Vec<f32>)> = Vec::new();
        for line in vert.lines().chain(frag.lines()) {
            let t = line.trim_start();
            // Textures are used even when the shader does not describe them.
            if let Some(i) = t
                .strip_prefix("uniform sampler2D g_Texture")
                .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next())
                .and_then(|n| n.parse::<usize>().ok())
            {
                samplers.entry(i).or_insert((None, None));
            }
            let Some(a) = annotation(t) else { continue };
            if t.starts_with("//") {
                if t.contains("[COMBO]") {
                    if let Some(name) = a["combo"].as_str() {
                        combos.entry(name.to_owned()).or_insert_with(|| a["default"].as_i64().unwrap_or(0));
                    }
                }
                continue;
            }
            let Some(decl) = t.strip_prefix("uniform ") else { continue };
            // Precision words (`uniform lowp vec3 …`) say nothing about the value.
            let mut words = decl.split(';').next().unwrap_or("").split_whitespace().filter(|w| !matches!(*w, "lowp" | "mediump" | "highp"));
            let (Some(kind), Some(name)) = (words.next(), words.next()) else { continue };
            if kind == "sampler2D" {
                if let Some(i) = name.strip_prefix("g_Texture").and_then(|n| n.parse::<usize>().ok()) {
                    let default = a["default"].as_str().map(str::to_owned);
                    samplers.insert(i, (default, a["combo"].as_str().map(str::to_owned)));
                }
                continue;
            }
            // A value may come from the wallpaper's settings: `usershadervalues`
            // maps a setting's name to the shader value it drives.
            let from_settings = |k: &str| {
                [instance, material].into_iter().find_map(|v| {
                    let (name, _) = v["usershadervalues"].as_object()?.iter().find(|(_, to)| to.as_str() == Some(k))?;
                    self.files.settings.get(name)
                })
            };
            // Values tied to settings were bound when the files were read.
            let given = a["material"].as_str().and_then(|k| {
                from_settings(k)
                    .cloned()
                    .or_else(|| instance["constantshadervalues"].get(k).cloned())
                    .or_else(|| material["constantshadervalues"].get(k).cloned())
            });
            let value = numbers(given.as_ref().unwrap_or(&a["default"]));
            if !value.is_empty() {
                uniforms.push((name.to_owned(), value));
            }
        }

        let named = |v: &Value, i: usize| v["textures"].get(i).and_then(Value::as_str).map(str::to_owned);
        let count = samplers.keys().max().map_or(1, |m| m + 1);
        let mut inputs = Vec::new();
        let mut chosen = Vec::new();
        for i in 0..count {
            let explicit = named(instance, i).or_else(|| named(material, i));
            if let Some((_, Some(combo))) = samplers.get(&i) {
                if explicit.is_some() {
                    chosen.push(combo.clone());
                }
            }
            let bound = binds.iter().find(|b| b.0 == i).map(|b| b.1.clone());
            let name = bound.or(explicit).or_else(|| samplers.get(&i).and_then(|s| s.0.clone()));
            inputs.push(match name {
                None if i == 0 => Input::Previous,
                None => Input::Fixed(self.white),
                Some(n) if n == "previous" || n.starts_with("_rt_imageLayerComposite") || n == "_rt_FullFrameBuffer" => Input::Previous,
                Some(n) if n.starts_with("_rt_") => Input::Buffer(n),
                Some(n) => Input::Fixed(self.texture(&n)),
            });
        }
        for c in chosen {
            combos.insert(c, 1);
        }
        for v in [material, instance] {
            if let Some(o) = v["combos"].as_object() {
                for (k, x) in o {
                    // Materials may spell a combo in lower case (`"paintwork": 1`).
                    combos.insert(k.to_uppercase(), x.as_i64().unwrap_or(0));
                }
            }
        }

        let mut head = String::from(PRELUDE);
        for (k, v) in &combos {
            if k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                head.push_str(&format!("#define {k} {v}\n"));
            }
        }
        let program = self.gpu.program(&format!("{head}{vert}"), &format!("{head}{frag}"))?;
        Ok(Pass { program, inputs, target: None, uniforms })
    }

    /// A mesh of a model, ready to draw with its material.
    fn piece(&mut self, mesh: &model::Mesh, skin: usize) -> Result<Piece> {
        let name = mesh.skins.get(skin).unwrap_or(&mesh.material);
        let material = self.files.json(name).with_context(|| format!("missing {name}"))?;
        let def = &material["passes"][0];
        let pass = self.pass(def, &Value::Null, &[])?;
        // Models draw straight onto the canvas: there is no picture before them,
        // and buffers such as reflections are not made.
        let reflection = pass.inputs.iter().position(|i| matches!(i, Input::Buffer(n) if n == "_rt_Reflection"));
        let textures = pass
            .inputs
            .iter()
            .map(|i| match i {
                Input::Fixed(t) => *t,
                Input::Previous => self.white,
                Input::Buffer(_) => self.black,
            })
            .collect();
        let blend = match def["blending"].as_str() {
            Some("translucent") => Blend::Alpha,
            Some("additive") => Blend::Additive,
            _ => Blend::Replace,
        };
        let solid = matches!(blend, Blend::Replace);
        let depth = Depth {
            test: def["depthtest"] != "disabled",
            // See-through surfaces never hide what is drawn after them.
            write: solid && def["depthwrite"] != "disabled",
            cull: def["cullmode"] != "nocull",
            mirror: false,
        };
        let l = mesh.layout;
        let mut parts = vec![(0, 3, 0)];
        // The second pair follows the first, so shaders can read both as one vec4.
        let uv_size = if l.uv2 == l.uv.map(|u| u + 2) { 4 } else { 2 };
        let optional =
            [(1, uv_size, l.uv), (crate::fx::NORMAL, 3, l.normal), (crate::fx::TANGENT, 4, l.tangent), (crate::fx::UV2, 2, l.uv2)];
        parts.extend(optional.into_iter().filter_map(|(at, n, o)| Some((at, n, o?))));
        let buf = self.gpu.mesh(&mesh.vertices, l.stride, &parts, &mesh.indices)?;
        Ok(Piece { buf, pass, textures, reflection, blend, depth })
    }

    fn effect(&mut self, object: &Value, w: u32, h: u32) -> Result<Effect> {
        let file = object["file"].as_str().context("effect without file")?;
        let def = self.files.json(file).with_context(|| format!("missing {file}"))?;
        let mut buffers = HashMap::new();
        for f in def["fbos"].as_array().into_iter().flatten() {
            let scale = f["scale"].as_u64().unwrap_or(1).max(1) as u32;
            let name = f["name"].as_str().unwrap_or_default().to_owned();
            buffers.insert(name, self.gpu.target(w / scale, h / scale)?);
        }
        let mut passes = Vec::new();
        for (i, p) in def["passes"].as_array().context("effect without passes")?.iter().enumerate() {
            let material = p["material"].as_str().context("effect uses a copy command, which is not supported")?;
            let material = self.files.json(material).with_context(|| format!("missing {material}"))?;
            let binds: Vec<(usize, String)> = p["bind"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|b| Some((b["index"].as_u64()? as usize, b["name"].as_str()?.to_owned())))
                .collect();
            let mut pass = self.pass(&material["passes"][0], &object["passes"][i], &binds)?;
            pass.target = p["target"].as_str().map(str::to_owned);
            passes.push(pass);
        }
        Ok(Effect { passes, buffers })
    }
}

/// Where a layer lands on the canvas, in pixels from the top left.
fn placement(layer: &PkgLayer, t: &Node, size: (f32, f32), k: f32, canvas_h: f32) -> ([f32; 2], [f32; 2]) {
    let (dw, dh) = (size.0 * t.scale_x * k, size.1 * t.scale_y * k);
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
    let cy = canvas_h * k - (t.y * k + ox * s + oy * c);
    ([cx, cy], [dw, dh])
}

// Maps a layer's own coordinates to canvas pixels.
const PLACE: &str = "uniform vec2 u_center, u_size, u_canvas; uniform float u_angle;
vec2 place(vec2 uv) {
    vec2 l = vec2(uv.x - 0.5, 0.5 - uv.y) * u_size;
    float c = cos(u_angle), s = sin(u_angle);
    return u_center + vec2(l.x * c - l.y * s, -(l.x * s + l.y * c));
}
";

struct Renderer {
    gpu: Gpu,
    fps: u32,
    /// The mouse over the picture (0..1 from the top left), eased; the middle without one.
    pointer: std::cell::Cell<[f32; 2]>,
    /// A live scene has seen the mouse.
    has_pointer: std::cell::Cell<bool>,
    parallax: Option<Parallax>,
    /// Seconds the eased mouse takes to catch up with the real one.
    delay: f32,
    items: Vec<Item>,
    canvas: Target,
    background: [f32; 4],
    put: glow::Program,
    grab: glow::Program,
    bend: glow::Program,
    /// A copy of the canvas for particles that read what is behind them.
    behind: Target,
    /// Only scenes with 3D models need one.
    camera: Option<Camera>,
    /// The reflected models seen in a mirror at the floor (height 0).
    reflection: Option<Target>,
    /// What is playing, as `audio::Spectrum` gives it; silence in a video.
    audio: RefCell<Vec<f32>>,
}

impl Renderer {
    /// Hand the spectrum of what is playing to a shader.
    fn listen(&self, program: glow::Program) {
        let audio = self.audio.borrow();
        for count in crate::audio::COUNTS {
            for (side, right) in [("Left", false), ("Right", true)] {
                self.gpu.set(program, &format!("g_AudioSpectrum{count}{side}"), crate::audio::Spectrum::bands(&audio, count, right));
            }
        }
    }

    /// How far something at `depth` moves with the mouse, in canvas pixels.
    fn shift(&self, depth: [f32; 2]) -> [f32; 2] {
        let Some(p) = self.parallax.filter(|_| self.has_pointer.get()) else { return [0.0; 2] };
        let [mx, my] = self.pointer.get();
        let k = p.amount * p.influence;
        [(0.5 - mx) * self.canvas.tex.w as f32 * k * depth[0], (0.5 - my) * self.canvas.tex.h as f32 * k * depth[1]]
    }

    /// Ease the mouse towards `to` (`None`: not known) over `dt` seconds.
    fn set_pointer(&self, to: Option<[f32; 2]>, dt: f32) {
        let Some(to) = to else { return };
        if !self.has_pointer.get() {
            self.has_pointer.set(true);
            self.pointer.set(to);
            return;
        }
        let t = if self.delay > 0.0 { (dt / self.delay).min(1.0) } else { 1.0 };
        let p = self.pointer.get();
        self.pointer.set([p[0] + (to[0] - p[0]) * t, p[1] + (to[1] - p[1]) * t]);
    }

    fn pointer_uniforms(&self, program: glow::Program) {
        let [mx, my] = self.pointer.get();
        let influence = self.parallax.map_or(1.0, |p| p.influence);
        self.gpu.set(program, "g_PointerPosition", &[mx, my]);
        self.gpu.set(program, "g_ParallaxPosition", &[0.5 + (mx - 0.5) * influence, 0.5 + (0.5 - my) * influence]);
    }

    fn place(&self, program: glow::Program, l: &Layer) {
        let s = self.shift(l.depth);
        self.gpu.set(program, "u_center", &[l.center[0] + s[0], l.center[1] + s[1]]);
        self.gpu.set(program, "u_size", &l.size);
        self.gpu.set(program, "u_angle", &[l.angle]);
        self.gpu.set(program, "u_canvas", &[self.canvas.tex.w as f32, self.canvas.tex.h as f32]);
    }

    fn cloud(&self, c: &Cloud, time: f32, sprites: &mut Vec<Sprite>) {
        let gpu = &self.gpu;
        let (sin, cos) = c.angle.sin_cos();
        let s = self.shift(c.depth);
        let origin = [c.origin[0] + s[0], c.origin[1] + s[1]];
        // The mouse in the system's own units: the inverse of the placing below.
        let mouse = self.has_pointer.get().then(|| {
            let [mx, my] = self.pointer.get();
            let (dx, dy) = (mx * self.canvas.tex.w as f32 - origin[0], origin[1] - my * self.canvas.tex.h as f32);
            let (x, y) = (dx * cos + dy * sin, -dx * sin + dy * cos);
            [x / c.scale[0].abs().max(1e-6) * c.scale[0].signum(), y / c.scale[1].abs().max(1e-6) * c.scale[1].signum()]
        });
        c.system.set_mouse(mouse);
        c.system.sprites(time, sprites);
        let canvas = [self.canvas.tex.w as f32, self.canvas.tex.h as f32];
        // Plain particles first; those that bend the picture see them.
        for bending in [false, true] {
            if !sprites.iter().any(|p| c.styles.get(p.picture).is_some_and(|l| l.refract.is_some() == bending)) {
                continue;
            }
            let program = if bending {
                let whole = [canvas[0] / 2.0, canvas[1] / 2.0];
                gpu.set(self.put, "u_canvas", &canvas);
                gpu.set(self.put, "u_center", &whole);
                gpu.set(self.put, "u_size", &canvas);
                gpu.set(self.put, "u_angle", &[0.0]);
                gpu.set(self.put, "u_uv", &[0.0, 1.0]);
                gpu.set(self.put, "u_tint", &[1.0; 4]);
                gpu.draw(self.put, self.behind, &[self.canvas.tex], Blend::Replace);
                self.bend
            } else {
                self.put
            };
            gpu.set(program, "u_canvas", &canvas);
            for p in sprites.iter() {
                let Some(style) = c.styles.get(p.picture).filter(|l| l.refract.is_some() == bending) else { continue };
                let mut textures = vec![style.sheet.get(p.frame).copied().unwrap_or(style.texture)];
                if let Some(r) = &style.refract {
                    textures.extend([r.normal, self.behind.tex]);
                    gpu.set(program, "u_amount", &[r.amount]);
                    gpu.set(program, "u_two_channel", &[r.two_channel as u8 as f32]);
                }
                let (x, y) = (p.pos[0] * c.scale[0], p.pos[1] * c.scale[1]);
                gpu.set(program, "u_center", &[origin[0] + x * cos - y * sin, origin[1] - (x * sin + y * cos)]);
                // The object's scale acts after the particle's turn: a turned quad
                // under an uneven scale is squashed, not just resized. The quad
                // keeps its width along the turned side and its area (no shear).
                let (sx, sy) = (c.scale[0].abs(), c.scale[1].abs());
                let (s, co) = p.angle.sin_cos();
                let along = [sx * p.size[0] * co, sy * p.size[0] * s];
                let across = [-sx * p.size[1] * s, sy * p.size[1] * co];
                let width = along[0].hypot(along[1]).max(1e-6);
                let height = (along[0] * across[1] - along[1] * across[0]).abs() / width;
                gpu.set(program, "u_size", &[width, height]);
                gpu.set(program, "u_angle", &[along[1].atan2(along[0]) + c.angle]);
                gpu.set(program, "u_uv", &p.v);
                let [r, g, b, a] = p.color;
                let o = style.overbright;
                gpu.set(program, "u_tint", &[r * o, g * o, b * o, a]);
                gpu.draw(program, self.canvas, &textures, if style.additive { Blend::Additive } else { Blend::Alpha });
            }
        }
    }

    /// Draw a model into `target`, or its mirror image below the floor.
    fn model(&self, m: &Model, time: f32, target: Target, mirror: bool) {
        let Some(cam) = &self.camera else { return };
        let gpu = &self.gpu;
        let (view, eye, right, up) = cam.view(time);
        let view_proj = model::mul(&cam.proj, &view);
        let world = if mirror { model::mul(&model::scale(1.0, -1.0, 1.0), &m.world) } else { m.world };
        let mvp = model::mul(&view_proj, &world);
        let (w, h) = (self.canvas.tex.w as f32, self.canvas.tex.h as f32);
        // Solid parts first, so see-through ones (glass) lie over them.
        let solid = |p: &&Piece| matches!(p.blend, Blend::Replace);
        for p in m.pieces.iter().filter(solid).chain(m.pieces.iter().filter(|p| !solid(p))) {
            let program = p.pass.program;
            let mut textures = p.textures.clone();
            if let (Some(i), Some(r), false) = (p.reflection, self.reflection, mirror) {
                textures[i] = r.tex;
            }
            for (name, value) in &p.pass.uniforms {
                gpu.set(program, name, value);
            }
            for (i, t) in textures.iter().enumerate() {
                let (tw, th) = (t.w as f32, t.h as f32);
                gpu.set(program, &format!("g_Texture{i}Resolution"), &[tw, th, tw, th]);
            }
            gpu.set(program, "g_Time", &[time]);
            self.listen(program);
            gpu.set(program, "g_Frametime", &[1.0 / self.fps as f32]);
            gpu.set(program, "g_Daytime", &[0.5]);
            self.pointer_uniforms(program);
            gpu.set(program, "g_TexelSize", &[1.0 / w, 1.0 / h]);
            gpu.set(program, "g_TexelSizeHalf", &[0.5 / w, 0.5 / h]);
            gpu.set(program, "g_ModelMatrix", &world);
            gpu.set(program, "g_ModelMatrixInverse", &model::inverse(&world));
            gpu.set(program, "g_ViewProjectionMatrix", &view_proj);
            gpu.set(program, "g_ModelViewProjectionMatrix", &mvp);
            gpu.set(program, "g_ModelViewProjectionMatrixInverse", &model::inverse(&mvp));
            gpu.set(program, "g_EyePosition", &eye);
            gpu.set(program, "g_ViewRight", &right);
            gpu.set(program, "g_ViewUp", &up);
            gpu.set(program, "g_LightAmbientColor", &cam.ambient);
            gpu.set(program, "g_LightSkylightColor", &cam.skylight);
            for (i, (pos, color)) in cam.lights.iter().enumerate() {
                gpu.set(program, &format!("g_LightsPosition[{i}]"), pos);
                gpu.set(program, &format!("g_LightsColorRadius[{i}]"), color);
            }
            gpu.draw_mesh(program, target, &textures, p.blend, p.buf, Depth { mirror, ..p.depth });
        }
    }

    fn frame(&self, time: f32) {
        let gpu = &self.gpu;
        gpu.clear(self.canvas, self.background);
        if self.camera.is_some() {
            gpu.clear_depth(self.canvas);
        }
        if let Some(r) = self.reflection {
            gpu.clear(r, self.background);
            gpu.clear_depth(r);
            for item in &self.items {
                if let Item::Model(m) = item {
                    if m.reflected {
                        self.model(m, time, r, true);
                    }
                }
            }
        }
        let mut sprites = Vec::new();
        for item in &self.items {
            let l = match item {
                Item::Layer(l) => l,
                Item::Cloud(c) => {
                    self.cloud(c, time, &mut sprites);
                    continue;
                }
                Item::Model(m) => {
                    self.model(m, time, self.canvas, false);
                    continue;
                }
            };
            let mut current = match &l.source {
                Source::Picture(t) => *t,
                Source::Frames(f) => {
                    let period = f.last().map_or(1.0, |l| l.1);
                    let t = time % period;
                    f.iter().find(|x| t < x.1).unwrap_or(&f[0]).0
                }
                Source::Canvas => {
                    self.place(self.grab, l);
                    gpu.draw(self.grab, l.ping[1], &[self.canvas.tex], Blend::Replace);
                    l.ping[1].tex
                }
            };
            let mut next = 0;
            for effect in &l.effects {
                let previous = current;
                for pass in &effect.passes {
                    let out = match &pass.target {
                        Some(name) => match effect.buffers.get(name) {
                            Some(b) => *b,
                            None => continue,
                        },
                        None => {
                            // Never draw into a picture that is being read.
                            if l.ping[next].tex.id == previous.id {
                                next = 1 - next;
                            }
                            l.ping[next]
                        }
                    };
                    let inputs: Vec<Tex> = pass
                        .inputs
                        .iter()
                        .map(|i| match i {
                            Input::Previous => previous,
                            Input::Buffer(n) => effect.buffers.get(n).map_or(previous, |b| b.tex),
                            Input::Fixed(t) => *t,
                        })
                        .collect();
                    for (name, value) in &pass.uniforms {
                        gpu.set(pass.program, name, value);
                    }
                    for (i, t) in inputs.iter().enumerate() {
                        let (w, h) = (t.w as f32, t.h as f32);
                        gpu.set(pass.program, &format!("g_Texture{i}Resolution"), &[w, h, w, h]);
                    }
                    gpu.set(pass.program, "g_Time", &[time]);
                    self.listen(pass.program);
                    gpu.set(pass.program, "g_Frametime", &[1.0 / self.fps as f32]);
                    gpu.set(pass.program, "g_Daytime", &[0.5]);
                    self.pointer_uniforms(pass.program);
                    gpu.set(pass.program, "g_TexelSize", &[1.0 / out.tex.w as f32, 1.0 / out.tex.h as f32]);
                    gpu.set(pass.program, "g_TexelSizeHalf", &[0.5 / out.tex.w as f32, 0.5 / out.tex.h as f32]);
                    for m in [
                        "g_ModelViewProjectionMatrix",
                        "g_ModelViewProjectionMatrixInverse",
                        "g_EffectTextureProjectionMatrix",
                        "g_EffectTextureProjectionMatrixInverse",
                        "g_ModelMatrix",
                        "g_EffectModelViewProjectionMatrix",
                    ] {
                        gpu.set(pass.program, m, &[1.0]);
                    }
                    gpu.draw(pass.program, out, &inputs, Blend::Replace);
                    if pass.target.is_none() {
                        current = out.tex;
                        next = 1 - next;
                    }
                }
            }
            self.place(self.put, l);
            gpu.set(self.put, "u_tint", &l.tint);
            gpu.set(self.put, "u_uv", &[0.0, 1.0]);
            gpu.draw(self.put, self.canvas, &[current], if l.additive { Blend::Additive } else { Blend::Alpha });
        }
    }
}

struct Built {
    renderer: Renderer,
    animated: usize,
    /// Length of the longest animated texture, 0 when there is none.
    loop_period: f32,
    skipped: Vec<String>,
}

/// `live`: drawn live, so what follows the mouse is drawn too.
fn build(original: &Path, quality: Quality, live: bool) -> Result<Built> {
    let max_side = quality.max_side;
    let (folder, settings) = crate::we::Settings::of(original);
    let path = package_path(&folder);
    let scene: ScenePkg = crate::pkg::read_pkg(&path, &settings)?;
    let files = Files { pkg: crate::pkg::read_entries(&path)?, assets: assets_dir(), settings };
    let root = files.json("scene.json").or_else(|| files.json("gifscene.json")).context("no scene.json")?;
    let objects: HashMap<i64, Value> =
        root["objects"].as_array().into_iter().flatten().filter_map(|o| Some((o["id"].as_i64()?, o.clone()))).collect();

    let (cw, ch) = match (scene.canvas_width, scene.canvas_height) {
        (0, _) | (_, 0) => match scene.layers.first() {
            Some(l) if l.x > 0.0 && l.y > 0.0 => (l.x * 2.0, l.y * 2.0),
            _ => (1920.0, 1080.0),
        },
        (w, h) => (w as f32, h as f32),
    };
    // Only the middle of a very wide canvas (made for several monitors) is shown,
    // so the scale is chosen for that part. Small canvases (pixel art) grow by a
    // whole factor, so pixels stay square.
    let shown_w = cw.min(ch * WIDEST);
    let fit = (max_side / shown_w).max(max_side * 9.0 / 16.0 / ch);
    let k = if shown_w.max(ch) < max_side { (max_side / shown_w.max(ch)).floor().max(1.0) } else { fit.min(1.0) };
    // Video encoders want even sizes.
    let even = |v: f32| ((v.round() as u32) / 2 * 2).max(2);

    let gpu = Gpu::new()?;
    let canvas = gpu.target(even(cw * k), even(ch * k))?;
    let white = gpu.texture(1, 1, Some(&[255; 4]), true)?;
    let put = gpu.program(
        &format!("#version 130\nin vec3 a_Position; in vec2 a_TexCoord; out vec2 v_uv; uniform vec2 u_uv;\n{PLACE}void main() {{ v_uv = vec2(a_TexCoord.x, u_uv.x + a_TexCoord.y * u_uv.y); gl_Position = vec4(place(a_TexCoord) / u_canvas * 2.0 - 1.0, 0.0, 1.0); }}"),
        "#version 130\nuniform sampler2D g_Texture0; uniform vec4 u_tint; in vec2 v_uv;\nvoid main() { gl_FragColor = texture2D(g_Texture0, v_uv) * u_tint; }",
    )?;
    let grab = gpu.program(
        &format!("#version 130\nin vec3 a_Position; in vec2 a_TexCoord; out vec2 v_uv;\n{PLACE}void main() {{ v_uv = place(a_TexCoord) / u_canvas; gl_Position = vec4(a_Position.xy, 0.0, 1.0); }}"),
        "#version 130\nuniform sampler2D g_Texture0; in vec2 v_uv;\nvoid main() { gl_FragColor = texture2D(g_Texture0, v_uv); }",
    )?;

    let bend = gpu.program(
        &format!("#version 130\nin vec3 a_Position; in vec2 a_TexCoord; out vec2 v_uv; out vec2 v_turn; uniform vec2 u_uv;\n{PLACE}void main() {{ v_uv = vec2(a_TexCoord.x, u_uv.x + a_TexCoord.y * u_uv.y); v_turn = vec2(cos(u_angle), sin(u_angle)); gl_Position = vec4(place(a_TexCoord) / u_canvas * 2.0 - 1.0, 0.0, 1.0); }}"),
        "#version 130
uniform sampler2D g_Texture0, g_Texture1, g_Texture2; uniform vec4 u_tint; uniform vec2 u_canvas; uniform float u_amount, u_two_channel;
in vec2 v_uv; in vec2 v_turn;
void main() {
    vec4 color = texture2D(g_Texture0, v_uv) * u_tint;
    vec4 t = texture2D(g_Texture1, v_uv);
    vec2 n = vec2(t.a, mix(t.g, t.r, u_two_channel)) * 2.0 - 1.0;
    float mask = mix(t.r, 1.0, u_two_channel);
    vec2 offset = vec2(n.x * v_turn.x + n.y * v_turn.y, n.y * v_turn.x - n.x * v_turn.y) * u_amount * mask * u_tint.a;
    color.rgb *= texture2D(g_Texture2, gl_FragCoord.xy / u_canvas + offset).rgb;
    gl_FragColor = color;
}",
    )?;
    let behind = gpu.target(canvas.tex.w, canvas.tex.h)?;
    let black = gpu.texture(1, 1, Some(&[0, 0, 0, 255]), true)?;
    let mut loader = Loader { gpu: &gpu, files, textures: HashMap::new(), white, black };
    // Keyed by position in the scene, which is the drawing order.
    let order: HashMap<i64, usize> =
        root["objects"].as_array().into_iter().flatten().enumerate().filter_map(|(i, o)| Some((o["id"].as_i64()?, i))).collect();
    let mut items: Vec<(usize, Item)> = Vec::new();
    let mut skipped = Vec::new();
    let mut animated = 0;
    let mut loop_period: f32 = 0.0;
    for layer in &scene.layers {
        if !layer.visible || layer.opacity <= 0.0 {
            continue;
        }
        let Some(world) = world_transform(&scene, layer) else { continue };
        let wanted: Vec<&Value> = objects
            .get(&layer.id)
            .and_then(|o| o["effects"].as_array())
            .into_iter()
            .flatten()
            .filter(|e| {
                let v = &e["visible"];
                v.as_bool().or_else(|| v["value"].as_bool()).unwrap_or(true)
            })
            .collect();

        // A picture whose model says `fullscreen` covers the canvas and draws it with its own shader.
        let fullscreen = loader.files.json(&layer.model).is_some_and(|m| m["fullscreen"] == true) && layer.shader.is_some();
        let on_canvas = fullscreen
            || layer.model.contains("util/composelayer")
            || layer.model.contains("util/projectlayer")
            || layer.model.contains("util/fullscreenlayer");
        let (source, size, buffer) = if on_canvas {
            if wanted.is_empty() && !fullscreen {
                continue;
            }
            let size = if fullscreen || layer.model.contains("fullscreenlayer") { (cw, ch) } else { layer.size.unwrap_or((cw, ch)) };
            (Source::Canvas, size, (even(size.0 * k), even(size.1 * k)))
        } else if layer.model.contains("util/solidlayer") {
            let size = layer.size.unwrap_or((cw, ch));
            (Source::Picture(white), size, (even(size.0 * k), even(size.1 * k)))
        } else {
            let data = layer.texture.as_ref().and_then(|t| scene.texture_data.get(t));
            let frames = data.and_then(|d| tex::decode_tex_frames(d).ok()).unwrap_or_default();
            if frames.is_empty() {
                skipped.push(format!("{}: no readable picture", layer.name));
                continue;
            }
            let sharp = data.is_some_and(|d| tex::wants_point_filter(d));
            let mut uploaded = Vec::new();
            let mut end = 0.0;
            for f in &frames {
                let t = gpu.texture(f.image.width(), f.image.height(), Some(f.image.as_raw()), false)?;
                if sharp {
                    gpu.sharpen(t);
                }
                // A frame without its own time lasts as long as a GIF's default frame.
                end += if f.time > 0.0 { f.time } else { 0.1 };
                uploaded.push((t, end));
            }
            let t = uploaded[0].0;
            let source = if uploaded.len() > 1 {
                animated += 1;
                loop_period = loop_period.max(end);
                Source::Frames(uploaded)
            } else {
                Source::Picture(t)
            };
            let size = layer.size.unwrap_or((t.w as f32, t.h as f32));
            // A layer with its own shader is drawn at its size, not its first texture's.
            let custom = layer.shader.as_deref().is_some_and(|s| !s.starts_with("genericimage"));
            let buffer = if custom { (even(size.0 * k), even(size.1 * k)) } else { (t.w, t.h) };
            (source, size, buffer)
        };

        let mut effects = Vec::new();
        // A picture drawn with its own shader (flowing water, waving flags…)
        // runs that shader first, as if it were the first effect.
        if let Some(shader) = layer.shader.as_deref().filter(|s| !s.starts_with("genericimage") && (!on_canvas || fullscreen)) {
            let material =
                loader.files.json(&layer.model).and_then(|m| Some(m["material"].as_str()?.to_owned())).and_then(|m| loader.files.json(&m));
            let moves = ["vert", "frag"].iter().any(|ext| {
                loader.files.get(&format!("shaders/{shader}.{ext}")).is_some_and(|d| String::from_utf8_lossy(&d).contains("g_Time"))
            });
            match material.map(|m| loader.pass(&m["passes"][0], &Value::Null, &[])) {
                Some(Ok(pass)) => {
                    effects.push(Effect { passes: vec![pass], buffers: HashMap::new() });
                    if moves {
                        animated += 1;
                    }
                }
                Some(Err(err)) => {
                    skipped.push(format!("{}: shader {shader}: {}", layer.name, format!("{err:#}").lines().next().unwrap_or("")))
                }
                None => skipped.push(format!("{}: material of shader {shader} is missing", layer.name)),
            }
        }
        for e in wanted {
            match loader.effect(e, buffer.0, buffer.1) {
                Ok(e) => effects.push(e),
                Err(err) => {
                    let name = e["file"].as_str().unwrap_or("?");
                    let why = format!("{err:#}");
                    skipped.push(format!(
                        "{}: {name}: {}",
                        layer.name,
                        why.lines().filter(|l| l.contains("error")).chain(why.lines()).take(2).collect::<Vec<_>>().join(" ")
                    ));
                }
            }
        }
        if on_canvas && effects.is_empty() {
            continue;
        }
        animated += effects.len();
        let (mut center, mut extent) = placement(layer, &world, size, k, ch);
        if fullscreen || layer.model.contains("fullscreenlayer") {
            center = [canvas.tex.w as f32 / 2.0, canvas.tex.h as f32 / 2.0];
            extent = [canvas.tex.w as f32, canvas.tex.h as f32];
        }
        items.push((
            order.get(&layer.id).copied().unwrap_or(0),
            Item::Layer(Layer {
                source,
                effects,
                ping: [gpu.target(buffer.0, buffer.1)?, gpu.target(buffer.0, buffer.1)?],
                center,
                size: extent,
                angle: world.angle,
                tint: [layer.color[0], layer.color[1], layer.color[2], layer.opacity],
                additive: layer.additive,
                depth: layer.parallax_depth,
            }),
        ));
    }

    // Soft round dot, for particle pictures that are not available.
    let dot: Vec<u8> = (0..64 * 64)
        .flat_map(|i| {
            let d = ((i % 64) as f32 - 31.5).hypot((i / 64) as f32 - 31.5) / 32.0;
            [255, 255, 255, ((1.0 - d).clamp(0.0, 1.0) * 255.0) as u8]
        })
        .collect();
    let dot = gpu.texture(64, 64, Some(&dot), false)?;
    for (index, object) in root["objects"].as_array().into_iter().flatten().enumerate() {
        let Some(file) = object["particle"].as_str() else { continue };
        let name = object["name"].as_str().unwrap_or(file);
        let visible = object["visible"].as_bool().or_else(|| object["visible"]["value"].as_bool()).unwrap_or(true);
        let id = object["id"].as_i64().unwrap_or(index as i64);
        let Some(node) = scene.nodes.get(&id) else { continue };
        if !visible {
            continue;
        }
        // Reuse the parent chain logic of image layers.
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
        let Some(def) = loader.files.json(file) else {
            skipped.push(format!("{name}: missing {file}"));
            continue;
        };
        let material = def["material"].as_str().and_then(|m| loader.files.json(m)).unwrap_or(Value::Null);
        if !live && def["emitter"][0]["flags"].as_i64().unwrap_or(0) & 2 != 0 {
            skipped.push(format!("{name}: follows the mouse pointer"));
            continue;
        }
        let style = match loader.style(&material, dot) {
            Ok(style) => style,
            Err(why) => {
                skipped.push(format!("{name}: {why}"));
                continue;
            }
        };
        let children: Vec<(Value, Spawn, Value)> = def["children"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| Some((loader.files.json(c["name"].as_str()?)?, Spawn::from_type(c["type"].as_str())?, c.clone())))
            .collect();
        let Some(mut system) = System::new(def, object, id as u64, live) else {
            skipped.push(format!("{name}: unknown kind of particle"));
            continue;
        };
        system.aspect = style.texture.h as f32 / style.texture.w as f32;
        system.frames = style.sheet.len().max(1);
        let pass = &material["passes"][0];
        if pass["combos"]["USERCOLORBLEND"].as_i64() == Some(1) {
            // `usershadervalues` names the setting that gives each colour.
            let user = |key: &str| {
                pass["usershadervalues"]
                    .as_object()
                    .and_then(|m| m.iter().find(|(_, to)| to.as_str() == Some(key)))
                    .and_then(|(name, _)| loader.files.settings.get(name))
                    .map(numbers)
                    .filter(|c| c.len() >= 3)
                    .map_or([1.0; 3], |c| [c[0], c[1], c[2]])
            };
            system.blend = Some((user("color1"), user("color2")));
        }
        let mut styles = vec![style];
        for (i, (child, spawn, link)) in children.into_iter().enumerate() {
            let child_material = child["material"].as_str().and_then(|m| loader.files.json(m)).unwrap_or(Value::Null);
            let style = match loader.style(&child_material, dot) {
                Ok(style) => style,
                Err(why) => {
                    skipped.push(format!("{name}: child {}: {why}", link["name"].as_str().unwrap_or("?")));
                    continue;
                }
            };
            // Children take over what the scene changed of their parent (as the
            // Wallpaper Engine KDE renderer does); its `rate` already reaches
            // them through the parent's time.
            let mut inherited = serde_json::json!({"instanceoverride": object["instanceoverride"].clone()});
            if let Some(o) = inherited["instanceoverride"].as_object_mut() {
                o.remove("rate");
            }
            if let Some(mut c) = System::new(child, &inherited, id as u64 + 1000 + i as u64, live) {
                c.aspect = style.texture.h as f32 / style.texture.w as f32;
                c.frames = style.sheet.len().max(1);
                let origin = vec3(&link["origin"], [0.0; 3]);
                let probability = link["probability"].as_f64().unwrap_or(1.0) as f32;
                // Sprites name their style by the child's place among those attached.
                system.attach(c, spawn, [origin[0], origin[1]], probability);
                styles.push(style);
            }
        }
        animated += 1;
        items.push((
            index,
            Item::Cloud(Cloud {
                system,
                styles,
                origin: [world.x * k, canvas.tex.h as f32 - world.y * k],
                scale: [world.scale_x * k, world.scale_y * k],
                angle: world.angle,
                depth: {
                    let d = numbers(&object["parallaxDepth"]);
                    [d.first().copied().unwrap_or(0.0), d.get(1).copied().unwrap_or(0.0)]
                },
            }),
        ));
    }
    let mut camera = None;
    for (index, object) in root["objects"].as_array().into_iter().flatten().enumerate() {
        let Some(file) = object["model"].as_str().filter(|f| f.ends_with(".mdl")) else { continue };
        let name = object["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(file);
        let Some(world) = object_matrix(&objects, object) else { continue };
        let meshes = match loader.files.get(file).with_context(|| format!("missing {file}")).and_then(|d| model::parse(&d)) {
            Ok(m) => m,
            Err(err) => {
                skipped.push(format!("{name}: {err:#}"));
                continue;
            }
        };
        let mut pieces = Vec::new();
        let skin = object["skin"].as_u64().unwrap_or(0) as usize;
        for mesh in &meshes {
            match loader.piece(mesh, skin) {
                Ok(p) => pieces.push(p),
                Err(err) => skipped.push(format!("{name}: {}: {}", mesh.material, format!("{err:#}").lines().next().unwrap_or(""))),
            }
        }
        if pieces.is_empty() {
            continue;
        }
        if camera.is_none() {
            gpu.add_depth(canvas)?;
            camera = Some(scene_camera(&root, &loader.files, &objects, &scene, cw, ch));
        }
        // Even a still model needs the video: the still picture cannot draw it.
        animated += 1;
        let reflected = object["reflected"].as_bool().unwrap_or(false);
        items.push((index, Item::Model(Model { pieces, world, reflected })));
    }
    // A floor that shows the mirror image of the reflected models.
    let models = || items.iter().filter_map(|i| if let Item::Model(m) = &i.1 { Some(m) } else { None });
    let reflection = if models().any(|m| m.reflected) && models().flat_map(|m| &m.pieces).any(|p| p.reflection.is_some()) {
        let r = gpu.target(canvas.tex.w, canvas.tex.h)?;
        gpu.add_depth(r)?;
        Some(r)
    } else {
        None
    };
    items.sort_by_key(|i| i.0);
    let items: Vec<Item> = items.into_iter().map(|i| i.1).collect();
    if items.is_empty() {
        bail!("no layer could be drawn ({})", skipped.join("; "));
    }
    drop(loader);
    let background = [scene.background[0], scene.background[1], scene.background[2], 1.0];
    Ok(Built {
        renderer: Renderer {
            fps: quality.fps,
            pointer: std::cell::Cell::new([0.5, 0.5]),
            has_pointer: std::cell::Cell::new(false),
            parallax: (plain(&root["general"]["cameraparallax"]).as_bool() == Some(true)).then(|| Parallax {
                amount: plain(&root["general"]["cameraparallaxamount"]).as_f64().unwrap_or(0.5) as f32,
                influence: plain(&root["general"]["cameraparallaxmouseinfluence"]).as_f64().unwrap_or(0.5) as f32,
            }),
            delay: plain(&root["general"]["cameraparallaxdelay"]).as_f64().unwrap_or(0.1) as f32,
            gpu,
            items,
            canvas,
            background,
            put,
            grab,
            bend,
            behind,
            camera,
            reflection,
            audio: RefCell::new(vec![0.0; crate::audio::VALUES]),
        },
        animated,
        loop_period,
        skipped,
    })
}

/// Where an object of the scene sits in the 3D world, through its parents;
/// `None` when it or a parent is hidden.
fn object_matrix(objects: &HashMap<i64, Value>, object: &Value) -> Option<Mat> {
    let mut m = model::IDENTITY;
    let mut current = object;
    for _ in 0..16 {
        let v = &current["visible"];
        if !v.as_bool().or_else(|| v["value"].as_bool()).unwrap_or(true) {
            return None;
        }
        let [x, y, z] = vec3(&current["origin"], [0.0; 3]);
        let [sx, sy, sz] = vec3(&current["scale"], [1.0; 3]);
        let [ax, ay, az] = vec3(&current["angles"], [0.0; 3]);
        let local = model::mul(&model::translate(x, y, z), &model::mul(&model::rotate(ax, ay, az), &model::scale(sx, sy, sz)));
        m = model::mul(&local, &m);
        match current["parent"].as_i64().and_then(|p| objects.get(&p)) {
            Some(p) => current = p,
            None => break,
        }
    }
    Some(m)
}

impl Camera {
    /// View matrix, eye, right and up at a moment of the camera's path.
    fn view(&self, time: f32) -> (Mat, [f32; 3], [f32; 3], [f32; 3]) {
        let Some(path) = &self.path else {
            return (model::IDENTITY, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        };
        let next = path.iter().position(|k| k.time > time).unwrap_or(path.len());
        let look = match next {
            0 => path[0],
            n if n == path.len() => path[n - 1],
            n => {
                let (a, b) = (path[n - 1], path[n]);
                let f = (time - a.time) / (b.time - a.time);
                let mix = |p: [f32; 3], q: [f32; 3]| [0, 1, 2].map(|i| p[i] + (q[i] - p[i]) * f);
                Look { time, eye: mix(a.eye, b.eye), center: mix(a.center, b.center), up: mix(a.up, b.up) }
            }
        };
        let (view, right, up) = model::look_at(look.eye, look.center, look.up);
        (view, look.eye, right, up)
    }
}

/// The camera's first recorded flight (`camera.paths`), or where it stands.
fn camera_path(files: &Files, camera: &Value) -> Vec<Look> {
    let look = |t: &Value, time: f32| Look {
        time,
        eye: vec3(&t["eye"], [0.0, 0.0, 1.0]),
        center: vec3(&t["center"], [0.0; 3]),
        up: vec3(&t["up"], [0.0, 1.0, 0.0]),
    };
    let flight =
        camera["paths"].as_array().into_iter().flatten().filter_map(|p| files.json(p.as_str()?)).find_map(|f| f["paths"].get(0).cloned());
    let path: Vec<Look> = flight
        .iter()
        .flat_map(|p| p["transforms"].as_array().cloned().unwrap_or_default())
        .map(|t| look(&t, numbers(&t["timestamp"]).first().copied().unwrap_or(0.0)))
        .collect();
    if path.is_empty() {
        vec![look(camera, 0.0)]
    } else {
        path
    }
}

/// The scene's camera: a flat one over the canvas when the scene is drawn in
/// pixels, otherwise a perspective one from `camera`.
fn scene_camera(root: &Value, files: &Files, objects: &HashMap<i64, Value>, scene: &ScenePkg, w: f32, h: f32) -> Camera {
    let general = &root["general"];
    let number = |k: &str, d: f32| numbers(&general[k]).first().copied().unwrap_or(d);
    let flat = scene.canvas_width > 0 && scene.canvas_height > 0;
    let (proj, path) = if flat {
        (model::ortho(0.0, w, 0.0, h, -10000.0, 10000.0), None)
    } else {
        (
            model::perspective(number("fov", 50.0), w / h, number("nearz", 0.01), number("farz", 10000.0)),
            Some(camera_path(files, &root["camera"])),
        )
    };
    // Pictures are stored top row first, so the world is drawn upside down.
    let proj = model::mul(&model::scale(1.0, -1.0, 1.0), &proj);
    let lights = root["objects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| o["light"].is_string())
        .filter_map(|o| {
            let m = object_matrix(objects, o)?;
            let [r, g, b] = vec3(&o["color"], [1.0; 3]);
            let k = numbers(&o["intensity"]).first().copied().unwrap_or(1.0);
            let radius = numbers(&o["radius"]).first().copied().unwrap_or(1.0);
            Some(([m[12], m[13], m[14]], [r * k, g * k, b * k, radius]))
        })
        .take(4)
        .collect();
    Camera { proj, path, ambient: vec3(&general["ambientcolor"], [0.3; 3]), skylight: vec3(&general["skylightcolor"], [0.3; 3]), lights }
}

/// What `render` produced.
pub struct Report {
    pub effects: usize,
    pub skipped: Vec<String>,
}

/// Render the scene to a looping video. `Ok(None)` when nothing in it moves.
pub fn render(folder: &Path, out: &Path, seconds: u32) -> Result<Option<Report>> {
    let quality = Quality::from_config();
    let fps = quality.fps;
    let fade = (FADE_SECONDS * fps as f32) as u32;
    let built = build(folder, quality, false)?;
    if built.animated == 0 {
        return Ok(None);
    }
    let r = &built.renderer;
    let (w, h) = (r.canvas.tex.w, r.canvas.tex.h);
    let mut frames = (seconds * fps).max(fade * 2);
    // Whole cycles of a GIF, so that its loop joins the video's loop.
    if built.loop_period > 0.0 {
        let cycle = built.loop_period * fps as f32;
        frames = ((frames as f32 / cycle).round().max(1.0) * cycle).round().max((fade * 2) as f32) as u32;
    }
    let at = |i: u32| {
        r.frame(i as f32 / fps as f32);
        let mut px = vec![0u8; (w * h * 4) as usize];
        r.gpu.read(r.canvas, &mut px);
        px
    };
    // The frames that follow the end of the loop, to fade out of.
    let tail: Vec<Vec<u8>> = (frames..frames + fade).map(at).collect();

    // Own name per process: a cancelled render may still be flushing its file.
    let part = out.with_extension(format!("{}.part.mp4", std::process::id()));
    let mut ffmpeg = crate::desktop::tool("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba"])
        .args(["-s", &format!("{w}x{h}"), "-r", &fps.to_string(), "-i", "-"])
        .args([
            "-vf",
            &format!("crop='min(iw,trunc(ih*{WIDEST}/2)*2)':ih,scale=out_color_matrix=bt709,format=yuv420p"),
            "-colorspace",
            "bt709",
        ])
        .args(["-c:v", "libx264", "-preset", "medium", "-crf", "21", "-movflags", "+faststart"])
        .arg(&part)
        .stdin(Stdio::piped())
        .spawn()
        .context("starting ffmpeg (is it installed?)")?;
    let mut pipe = ffmpeg.stdin.take().context("no pipe to ffmpeg")?;
    // The window that started an export reads this to draw its progress bar.
    let report = std::env::var_os("WALLKILN_PROGRESS").is_some();
    let mut shown = 0;
    for i in 0..frames {
        let percent = (i + 1) * 100 / frames;
        if report && percent != shown {
            shown = percent;
            eprintln!("progress {percent}");
        }
        let mut px = at(i);
        if let Some(old) = tail.get(i as usize) {
            let new = (i * 256 / fade) as u32;
            for (p, o) in px.iter_mut().zip(old) {
                *p = ((*p as u32 * new + *o as u32 * (256 - new)) >> 8) as u8;
            }
        }
        pipe.write_all(&px).context("sending a frame to ffmpeg")?;
    }
    drop(pipe);
    if !ffmpeg.wait()?.success() {
        bail!("ffmpeg failed");
    }
    std::fs::rename(&part, out)?;
    Ok(Some(Report { effects: built.animated, skipped: built.skipped }))
}

/// Header of the shared frame file `live` writes, before two frame buffers.
/// All numbers little-endian.
pub mod shared {
    pub const MAGIC: u32 = u32::from_le_bytes(*b"WKL2");
    pub const MAGIC_AT: u64 = 0;
    pub const WIDTH_AT: u64 = 4;
    pub const HEIGHT_AT: u64 = 8;
    /// Written by the viewer: 0 draw, 1 pause, 2 stop.
    pub const CONTROL_AT: u64 = 12;
    /// Frames finished so far; the newest is in buffer `seq % 2`.
    pub const SEQ_AT: u64 = 16;
    /// The mouse over the picture: two f32, 0..1 from the top left; below 0 while unknown.
    pub const POINTER_AT: u64 = 24;
    pub const DATA_AT: u64 = 64;
}

/// Draw a scene live into the file `out` (best under /dev/shm), RGBA top row
/// first, for the Plasma plugin to show; with the spectrum of what is playing.
/// Ends when told to, or when the process that started it is gone.
#[cfg(unix)]
pub fn live(folder: &Path, out: &Path) -> Result<()> {
    use std::os::unix::fs::FileExt;
    let quality = Quality::from_config();
    let built = build(folder, quality, true)?;
    let r = &built.renderer;
    let (w, h) = (r.canvas.tex.w, r.canvas.tex.h);
    let frame_len = (w * h * 4) as u64;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(out)
        .with_context(|| format!("creating {}", out.display()))?;
    file.set_len(shared::DATA_AT + 2 * frame_len)?;
    file.write_at(&w.to_le_bytes(), shared::WIDTH_AT)?;
    file.write_at(&h.to_le_bytes(), shared::HEIGHT_AT)?;
    file.write_at(&[(-1.0f32).to_le_bytes(), (-1.0f32).to_le_bytes()].concat(), shared::POINTER_AT)?;
    file.write_at(&shared::MAGIC.to_le_bytes(), shared::MAGIC_AT)?;
    let spectrum = crate::audio::Spectrum::start();
    let parent = std::os::unix::process::parent_id();
    let start = std::time::Instant::now();
    let step = std::time::Duration::from_secs_f32(1.0 / quality.fps as f32);
    let mut px = vec![0u8; frame_len as usize];
    let mut seq = 0u64;
    let mut word = [0u8; 4];
    loop {
        let began = std::time::Instant::now();
        if std::os::unix::process::parent_id() != parent {
            break;
        }
        file.read_exact_at(&mut word, shared::CONTROL_AT)?;
        match u32::from_le_bytes(word) {
            2 => break,
            1 => {
                std::thread::sleep(std::time::Duration::from_millis(100));
                continue;
            }
            _ => {}
        }
        if let Some(s) = &spectrum {
            *r.audio.borrow_mut() = s.now();
        }
        let mut xy = [0u8; 8];
        file.read_exact_at(&mut xy, shared::POINTER_AT)?;
        let (x, y) = (f32::from_le_bytes([xy[0], xy[1], xy[2], xy[3]]), f32::from_le_bytes([xy[4], xy[5], xy[6], xy[7]]));
        r.set_pointer((x >= 0.0 && y >= 0.0).then_some([x.min(1.0), y.min(1.0)]), 1.0 / quality.fps as f32);
        // Particle numbers grow with time and lose precision in f32 after
        // about an hour of a busy system: start over every half hour.
        r.frame(start.elapsed().as_secs_f32() % 1800.0);
        r.gpu.read(r.canvas, &mut px);
        seq += 1;
        file.write_all_at(&px, shared::DATA_AT + (seq % 2) * frame_len)?;
        file.write_all_at(&seq.to_le_bytes(), shared::SEQ_AT)?;
        if let Some(rest) = step.checked_sub(began.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    let _ = std::fs::remove_file(out);
    Ok(())
}

/// One frame at the given time, for checking the picture.
pub fn save_frame(folder: &Path, time: f32, out: &Path) -> Result<Report> {
    let built = build(folder, Quality::from_config(), false)?;
    let r = &built.renderer;
    let (w, h) = (r.canvas.tex.w, r.canvas.tex.h);
    r.frame(time);
    let mut px = vec![0u8; (w * h * 4) as usize];
    r.gpu.read(r.canvas, &mut px);
    for p in px.chunks_mut(4) {
        p[3] = 255;
    }
    image::RgbaImage::from_raw(w, h, px).context("bad frame size")?.save(out)?;
    Ok(Report { effects: built.animated, skipped: built.skipped })
}

/// Unfinished videos of renders that were cancelled a while ago.
fn remove_leftovers(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() > 600));
        if old && entry.file_name().to_string_lossy().ends_with(".part.mp4") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Whether `name` is a video of the wallpaper `id`, from any version of it
/// and with any settings: `<id>-<changed>[-<settings>]-v<version>.mp4`.
fn is_video_of(name: &str, id: &str) -> bool {
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let key = |s: &str| s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit());
    name.strip_prefix(id)
        .and_then(|rest| rest.strip_prefix('-'))
        .and_then(|rest| rest.strip_suffix(".mp4"))
        .and_then(|rest| rest.rsplit_once("-v"))
        .is_some_and(|(rest, version)| {
            number(version)
                && match rest.split_once('-') {
                    Some((changed, settings)) => number(changed) && key(settings),
                    None => number(rest),
                }
        })
}

/// A short name for what else changes the picture of a scene: its settings,
/// and whether Wallpaper Engine's own assets were found.
fn settings_key(settings: &crate::we::Settings, quality: Quality) -> String {
    let text =
        format!("{}{}{}x{}", serde_json::Value::Object(settings.values().clone()), assets_dir().is_some(), quality.fps, quality.max_side);
    // FNV-1a: the same on every build, unlike the standard library's hasher.
    let hash = text.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    format!("{hash:08x}")
}

/// Delete outdated videos of this wallpaper. A screen may still be playing one,
/// so whatever Plasma's configuration mentions stays.
fn remove_outdated(dir: &Path, id: &str, current: &Path) {
    // Without the configuration there is no telling what is in use.
    let Some(used) = shown_now() else {
        return;
    };
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if entry.path() != current && is_video_of(name, id) && !used.contains(name) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// What Plasma (or the Windows player) is showing now, to keep its videos.
fn shown_now() -> Option<String> {
    #[cfg(target_os = "linux")]
    let used = dirs::config_dir().and_then(|d| std::fs::read_to_string(d.join("plasma-org.kde.plasma.desktop-appletsrc")).ok());
    #[cfg(windows)]
    let used = crate::win::shown_text();
    used
}

/// Size of the rendered videos, and with `clean` delete those no screen is
/// showing. Returns (files, bytes) of what is there, or of what was deleted.
pub fn cache(clean: bool) -> Result<(usize, u64)> {
    let dir = videos_dir()?;
    let used = if clean { Some(shown_now().context("cannot tell which videos are in use")?) } else { None };
    let (mut files, mut bytes) = (0, 0);
    for entry in std::fs::read_dir(&dir)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if !name.ends_with(".mp4") {
            continue;
        }
        if let Some(used) = &used {
            if used.contains(&name) || std::fs::remove_file(entry.path()).is_err() {
                continue;
            }
        }
        files += 1;
        bytes += size;
    }
    Ok((files, bytes))
}

fn videos_dir() -> Result<PathBuf> {
    let dir = dirs::data_dir().context("no data directory")?.join("wallkiln/videos");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// The name of the scene's folder, which identifies the wallpaper.
fn scene_id(folder: &Path) -> String {
    let real = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
    real.file_name().and_then(|n| n.to_str()).unwrap_or("scene").to_owned()
}

fn sounds_dir() -> Result<PathBuf> {
    Ok(dirs::data_dir().context("no data directory")?.join("wallkiln/sounds"))
}

/// Whether the scene places 3D models (`.mdl`).
fn uses_models(folder: &Path) -> bool {
    let path = package_path(folder);
    let Ok(files) = crate::pkg::read_entries(&path) else { return false };
    let files = Files { pkg: files, assets: None, settings: Default::default() };
    let root = files.json("scene.json").or_else(|| files.json("gifscene.json"));
    root.is_some_and(|r| r["objects"].as_array().into_iter().flatten().any(|o| o["model"].as_str().is_some_and(|m| m.ends_with(".mdl"))))
}

/// Render the video of a scene into the cache, or reuse the one that is there.
/// `Ok(None)` when nothing in the scene moves.
/// `folder` is the one the user picked: for a preset, not the scene's own.
pub fn prepare(folder: &Path) -> Result<Option<PathBuf>> {
    let dir = videos_dir()?;
    let id = scene_id(folder);
    let id = id.as_str();
    let (base, settings) = crate::we::Settings::of(folder);
    let source = package_path(&base);
    // An unpacked scene changes with its scene.json.
    let source = if source.exists() { source } else { source.with_extension("json") };
    let changed = std::fs::metadata(source)?.modified()?.duration_since(std::time::UNIX_EPOCH)?.as_secs();
    let version = if uses_models(&base) { VERSION.max(MODELS_VERSION) } else { VERSION };
    let key = settings_key(&settings, Quality::from_config());
    let out = dir.join(format!("{id}-{changed}-{key}-v{version}.mp4"));
    remove_leftovers(&dir);
    if !out.exists() {
        println!("rendering {SECONDS} s of video, this takes a while…");
        let Some(report) = render(folder, &out, SECONDS)? else { return Ok(None) };
        println!("effects: {}, skipped: {}", report.effects, report.skipped.len());
    }
    remove_outdated(&dir, id, &out);
    Ok(Some(out))
}

/// Render (or reuse) the video of a scene and hand it to the Plasma plugin.
/// `Ok(false)` when this is not Plasma or the scene does not move.
pub fn apply_to_plasma(folder: &Path) -> Result<bool> {
    if !crate::plasma::is_plasma() {
        return Ok(false);
    }
    let Some(out) = prepare(folder)? else { return Ok(false) };
    let clock = crate::clock::overlay(folder, &videos_dir()?).unwrap_or_else(|e| {
        log::warn!("the clock cannot be shown: {e:#}");
        None
    });
    let sounds = sounds_dir()?.join(scene_id(folder));
    let sound = crate::sound::tracks(folder, &sounds).unwrap_or_else(|e| {
        log::warn!("the sounds cannot be played: {e:#}");
        None
    });
    // A scene that reacts to sound or to the mouse is drawn live, when Plasma can.
    let live = crate::plasma::live_ready() && crate::support::drawn_live(&crate::we::Settings::of(folder).0);
    if live {
        match crate::plasma::use_live_module() {
            Ok(true) => {
                println!(
                    "This scene reacts to sound or the mouse. Restart Plasma once to see it: systemctl --user restart plasma-plasmashell"
                )
            }
            Ok(false) => {}
            Err(e) => log::warn!("Plasma cannot be told where the live module is: {e:#}"),
        }
    }
    crate::plasma::apply_video(&out, clock.as_deref(), sound.as_deref(), live.then_some(folder))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::{is_video_of, scene_id, sounds_dir, uses_models};
    use crate::we::relaxed;

    #[test]
    fn scenes_with_dashes_get_their_own_sounds_folder() {
        let root = std::env::temp_dir().join(format!("wallkiln-sid-{}", std::process::id()));
        let (a, b) = (root.join("my-a"), root.join("my-b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        assert_eq!(scene_id(&a), "my-a");
        let base = sounds_dir().unwrap();
        assert_ne!(base.join(scene_id(&a)), base.join(scene_id(&b)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reads_json_with_comments_and_trailing_commas() {
        let text = "{\r\n\t\"a\": \"x // y\",\r\n\t//\"b\": 1,\r\n\t/* c */ \"d\": [1, 2,],\r\n}";
        let v: serde_json::Value = serde_json::from_str(&relaxed(text)).unwrap();
        assert_eq!(v, serde_json::json!({"a": "x // y", "d": [1, 2]}));
    }

    #[test]
    fn finds_models_in_an_unpacked_scene() {
        let dir = std::env::temp_dir().join(format!("wallkiln-models-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("project.json"), r#"{"type": "scene", "file": "car.json"}"#).unwrap();
        std::fs::write(dir.join("car.json"), r#"{"objects": [{"id": 1, "image": "models/a.json"}]}"#).unwrap();
        assert!(!uses_models(&dir));
        std::fs::write(dir.join("car.json"), r#"{"objects": [{"id": 1, "model": "models/car/body.mdl"}]}"#).unwrap();
        assert!(uses_models(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn recognises_only_videos_of_the_same_wallpaper() {
        assert!(is_video_of("12-1700000000-v3.mp4", "12"));
        assert!(!is_video_of("123-1700000000-v3.mp4", "12"));
        assert!(!is_video_of("12-old-1700000000-v3.mp4", "12"));
        assert!(!is_video_of("12-1700000000-v3.4567.part.mp4", "12"));
        assert!(is_video_of("12-1700000000-0a1b2c3d-v12.mp4", "12"));
        assert!(!is_video_of("12-1700000000-xyz-v12.mp4", "12"));
        assert!(is_video_of("my-a-1700000000-0a1b2c3d-v12.mp4", "my-a"));
        assert!(!is_video_of("my-a-1700000000-0a1b2c3d-v12.mp4", "my"));
    }

    #[test]
    fn other_settings_give_another_video() {
        let q = super::Quality { fps: 30, max_side: 1920.0 };
        let of = |v: serde_json::Value| super::settings_key(&crate::we::Settings::from_project(&v), q);
        let zoom = |z: f64| serde_json::json!({"general": {"properties": {"zoom": {"value": z}}}});
        assert_eq!(of(zoom(1.0)), of(zoom(1.0)));
        assert_ne!(of(zoom(1.0)), of(zoom(2.0)));
        assert_eq!(of(zoom(1.0)).len(), 8);
        let smooth = super::Quality { fps: 60, ..q };
        assert_ne!(of(zoom(1.0)), super::settings_key(&crate::we::Settings::from_project(&zoom(1.0)), smooth));
    }
}
