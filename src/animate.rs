// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! animate.rs — turn a moving scene into a looping video.
//!
//! The effect shaders that the scene package brings with it run once on this
//! GPU; afterwards a weak PC only has to play a video.

use crate::compose::{package_path, transform, world_transform};
use crate::fx::{Blend, Depth, Gpu, MeshBuf, Skin, Target, Tex};
use crate::grade::Grade;
use crate::light::{self, Lamp, FOGS};
use crate::model::{self, Mat};
use crate::particles::{Facing, Place, Spawn, Sprite, System};
use crate::path::{Bend, Lie, Path as Curve};
use crate::pkg::{Node, PkgLayer, ScenePkg};
use crate::puppet::{Puppet, Run, Stroke, Through};
use crate::script::{Change, Scripts, Shot};
use crate::skeleton::{self, Play, Skeleton};
use crate::swarm::{Shell, Spots};
use crate::sway::Swaying;
use crate::swing::{Air, Swinging};
use crate::tex;
use crate::text;
use crate::we::{numbers, plain, vec3, Files};
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::Rc;

use crate::film::Films;
use crate::video_cache;

/// Bump when the picture of a scene changes, so that cached videos are made
/// again. Every scene of every user is then rendered anew, so never for changes
/// in speed or order, and when only some scenes change, give those a version of
/// their own, like the two below.
const VERSION: u32 = 12;
/// Scenes with 3D models were drawn without them (or without reflections) before this version.
const MODELS_VERSION: u32 = 6;
/// Scripts, text, blend modes and layers used as masks were left out before this version.
const SCRIPTS_VERSION: u32 = 13;
/// Scenes that ask for bloom were drawn without it before this version.
const BLOOM_VERSION: u32 = 14;
/// Scenes whose camera shakes stood still before this version.
const SHAKE_VERSION: u32 = 15;
/// Effects that remember the last frame (`copy` and `swap` commands) were left out before this version.
const MEMORY_VERSION: u32 = 16;
/// Scripts and animations did not reach the scene's own settings before this version.
const GENERAL_VERSION: u32 = 17;
/// Particles did not take these steps before this version, and ropes had one width and colour.
const PARTICLES_VERSION: u32 = 18;
/// Scripts could not turn layers or run particle systems before this version.
const LAYERS_VERSION: u32 = 19;
/// Videos inside a scene were left out before this version.
const FILMS_VERSION: u32 = 20;
/// Scripts did not run the GIFs of layers before this version.
const GIFS_VERSION: u32 = 21;
/// Before this version puppets stood still, some particles were too opaque, and effects blurred texts too much.
const PUPPETS_VERSION: u32 = 22;
/// Texts had no outline, shadow, blur, background or stretched lines before this version.
const TEXTS_VERSION: u32 = 23;
/// Bones did not swing by themselves before this version.
const SWINGS_VERSION: u32 = 24;
/// Presets could not change the colours of a scene before this version.
const GRADE_VERSION: u32 = 25;
/// Scripts change values over time, copy layers and make shapes of their own.
const CALLS_VERSION: u32 = 26;
/// Before this version points of paths stood still, layers did not bend along a path in 3D scenes,
/// lamps did not shine on pictures and effects, cameras that are layers and the zoom of flat scenes were left out,
/// particles did not stand in 3D scenes, and none took the colours of a picture.
const LATER_VERSION: u32 = 27;
/// Before this version pictures and texts did not stand in 3D scenes, and particles there did not come out of them
/// or of paths, kept to one plane as a flock, and faced the viewer even when they were tied to an axis. Lit pictures
/// threw and got no shadows, animations had no clock in common, no speed of their own, did not follow the time of day
/// and told scripts of no events.
const DEPTH_VERSION: u32 = 28;
/// Before this version linked animations of a layer went each by a clock of its own, and so did the flights of the
/// scene's own camera that have one in common with the scene. There was no fog on pictures and texts in 3D scenes, and
/// pictures with an older material took the colour and opacity of the layer.
const LINKS_VERSION: u32 = 29;
/// Before this version there was no fog on pictures and texts in flat scenes, the brightness of a layer counted
/// without HDR too, `genericimage` took the colour and opacity of the layer, and a layer along a path had its size but
/// neither its place nor its angle.
const FLAT_VERSION: u32 = 30;
/// Before this version spotlights and suns shone another way until they were turned, no lamp threw a picture, older
/// shaders of models took every lamp for a bulb, and newer ones saw the oldest lamps.
const THROWS_VERSION: u32 = 30;
/// Before this version scripts had no `clamp`, `fract`, `mod` and other methods of vectors, no end of an animation,
/// heard no general settings, and `conditions` of the buffers of an effect were not minded.
const SCRIPT_CALLS_VERSION: u32 = 31;
/// Before this version 3D models stood as they were bound to their bones, nothing was fixed to a bone, limbs did not reach
/// for their goals, scripts on animations of bones did not run, and pictures with blend shapes were not bent at all.
const BONES_VERSION: u32 = 32;
/// Before this version materials knew two ways of blending, solid pictures were as opaque as their picture, see-through
/// things of 3D scenes were never sorted, flat scenes saw models as wide as 3D scenes do, pictures had no depth there,
/// more than 32 lamps went dark, nothing got soft near other things and fur had one shell. 31 and 32 went to other changes.
const MATERIALS_VERSION: u32 = 33;
/// Before this version the parts of a picture with bones did not cut one another, nor did they fade or change places with its
/// bones, blend shapes did not move, and limbs did not mind which way to bend and how the point they reach for is turned.
const PARTS_VERSION: u32 = 36;
/// The places on bones that layers are fixed to are nodes of their own, numbered from here.
const HOOKS: i64 = i64::MIN / 2;
/// So many parents above each other at most.
const DEEPEST: usize = 32;
/// Before this version the emitter did not sit on its control point, control points went by their `id`, ropes had
/// another picture and no curves, trails faded, and particles knew no audio, no fog in flat scenes, no perspective
/// there, and fewer settings.
const POINTS_VERSION: u32 = 34;
/// Textures with variants are shown, with the one the settings ask for.
const VARIANTS_VERSION: u32 = 35;
/// Since this version a video or a GIF the user chose for a texture moves: a GIF showed its first picture only.
const USER_FILMS_VERSION: u32 = 37;
/// Before this version most videos in textures were not seen, buffers of effects needed names that begin with `_rt_`,
/// shaders of the wallpaper's own got neither the opacity nor the colour of their layer and had to be strict, models made
/// small or large were lit too much, a picture of one point gave its effects one point, no system had more than 4000
/// particles, BC7 was not read, letters of other scripts could be empty boxes, fog did not dim light in the air, parallax
/// did not lay layers apart, and in 3D things lay on their side on paths that run over the ground.
const SWEEP_VERSION: u32 = 38;
/// Before this version letters stood one by one, without joining, kerning as in newer fonts, or colours, the colour a layer
/// gives its particles tinted them, shaders whose halves disagree were left out, and so were triangles without bones, and a
/// script that chose the frame of an animation of its own value put the old value back. Scripts on values of particles and
/// of materials of models did not run, most shaders did not know the size of the screen, an effect could not put its picture
/// into a 3D scene by itself, what hangs on a `composelayer` was not drawn into it, rays drawn straight into the scene
/// covered what is behind them and were cut off, and parallax moved what hangs on something else by its own depth.
const LETTERS_VERSION: u32 = 39;
/// Before this version a script that said how deep a layer lies for the parallax ended there, and scripts from
/// the Workshop did not find their own files: what they were to make was missing.
const NEARNESS_VERSION: u32 = 40;
const TEXT_LOOKS: [&str; 5] = ["outline", "blur", "dropshadow", "opaquebackground", "blockalign"];
const NEW_STEPS: [&str; 4] = ["vortex", "oscillatesize", "mapsequencearoundcontrolpoint", "mapsequencebetweencontrolpoints"];
/// Such effects run this long on the first frame, so that a video starts with them going.
const WARM_SECONDS: u32 = 5;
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
    /// HDR scenes get the wide glow Wallpaper Engine gives them with post-processing on Ultra.
    pub ultra: bool,
    /// So many samples a pixel where 3D models are drawn (MSAA); 0 for one.
    pub samples: u32,
}

impl Quality {
    pub fn from_config() -> Quality {
        let cfg = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
        Quality {
            fps: if cfg.render_fps >= 60 { 60 } else { 30 },
            max_side: cfg.render_size.clamp(640, 3840) as f32,
            ultra: cfg.hdr_glow,
            samples: match cfg.smooth_edges {
                n @ (2 | 4 | 8) => n,
                _ => 0,
            },
        }
    }
}

/// The scene's time starts over after this many seconds: particle numbers
/// grow with it and lose precision in f32 after about an hour.
const WRAP: f32 = 1800.0;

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
#define CAST4U(x) (uvec4(x))
#define CASTI(x) (int(x))
#define CASTU(x) (uint(x))
#define CASTF(x) (float(x))
#define DECLARE_SAMPLER2D_PARAMETER(x) sampler2D x
#define MAKE_SAMPLER2D_ARGUMENT(x) x
#define saturate(x) (clamp(x, 0.0, 1.0))
#define frac fract
#define lerp mix
#define atan2 atan
#define ddx dFdx
#define ddy(x) dFdy(x)
#define fmod(a, b) mod(a, b)
#define texSample2DGrad textureGrad
#define texLoad2D(s, u, r) texelFetch(s, ivec2((u) * (r)), 0)
#define MapTexCoordToFrameBuffer(u) (u)
#define HINT_LOOP
";

/// The combo that brings `LIGHTS` into a shader.
const LIT: &str = "WALLKILN_LIGHTS";
/// For shaders that do not compile as they are: Wallpaper Engine lets `max`,
/// `min` and `pow` take a number and a vector in either order, and has `inverse`.
const LENIENT: &str = "
float we_max(float a, float b) { return max(a, b); }
vec2 we_max(vec2 a, vec2 b) { return max(a, b); }
vec3 we_max(vec3 a, vec3 b) { return max(a, b); }
vec4 we_max(vec4 a, vec4 b) { return max(a, b); }
vec2 we_max(vec2 a, float b) { return max(a, b); }
vec3 we_max(vec3 a, float b) { return max(a, b); }
vec4 we_max(vec4 a, float b) { return max(a, b); }
vec2 we_max(float a, vec2 b) { return max(b, a); }
vec3 we_max(float a, vec3 b) { return max(b, a); }
vec4 we_max(float a, vec4 b) { return max(b, a); }
float we_min(float a, float b) { return min(a, b); }
vec2 we_min(vec2 a, vec2 b) { return min(a, b); }
vec3 we_min(vec3 a, vec3 b) { return min(a, b); }
vec4 we_min(vec4 a, vec4 b) { return min(a, b); }
vec2 we_min(vec2 a, float b) { return min(a, b); }
vec3 we_min(vec3 a, float b) { return min(a, b); }
vec4 we_min(vec4 a, float b) { return min(a, b); }
vec2 we_min(float a, vec2 b) { return min(b, a); }
vec3 we_min(float a, vec3 b) { return min(b, a); }
vec4 we_min(float a, vec4 b) { return min(b, a); }
mat3 we_inverse(mat3 m) {
    vec3 a = cross(m[1], m[2]), b = cross(m[2], m[0]), c = cross(m[0], m[1]);
    return transpose(mat3(a, b, c)) / dot(m[0], a);
}
float we_pow(float a, float b) { return pow(a, b); }
vec2 we_pow(vec2 a, vec2 b) { return pow(a, b); }
vec3 we_pow(vec3 a, vec3 b) { return pow(a, b); }
vec4 we_pow(vec4 a, vec4 b) { return pow(a, b); }
vec2 we_pow(vec2 a, float b) { return pow(a, vec2(b)); }
vec3 we_pow(vec3 a, float b) { return pow(a, vec3(b)); }
vec4 we_pow(vec4 a, float b) { return pow(a, vec4(b)); }
vec2 we_pow(float a, vec2 b) { return pow(vec2(a), b); }
vec3 we_pow(float a, vec3 b) { return pow(vec3(a), b); }
vec4 we_pow(float a, vec4 b) { return pow(vec4(a), b); }
#define max we_max
#define min we_min
#define pow we_pow
#define inverse we_inverse
";

/// Wallpaper Engine gives both shaders what the vertex shader says of a varying. So the fragment shader may say less and
/// still read `.zw`, or write a part after the name (`varying vec4 v_Size.xy;`), which means nothing. Long lists of
/// pairs need more room than some drivers have: two pairs share one place.
fn varyings_agreed(vert: &str, frag: &str) -> (String, String) {
    let declared = |line: &str| {
        let (kind, name) = line.trim_start().strip_prefix("varying ")?.split(';').next()?.trim().split_once(' ')?;
        Some((kind.to_owned(), name.trim().to_owned()))
    };
    let size = |kind: &str| ["float", "vec2", "vec3", "vec4"].iter().position(|k| *k == kind);
    let given: HashMap<String, String> = vert.lines().filter_map(declared).map(|(kind, name)| (name, kind)).collect();
    // Whether the shader reads a part that a vector of `n + 1` numbers does not have.
    let reads_beyond = |name: &str, n: usize| {
        frag.match_indices(name).any(|(at, _)| {
            let own = frag[..at].chars().next_back().is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
            let Some(parts) = frag[at + name.len()..].strip_prefix('.').filter(|_| own) else { return false };
            let parts = parts.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("");
            parts.chars().any(|c| "xyzw".find(c).or_else(|| "rgba".find(c)).is_some_and(|i| i > n))
        })
    };
    let frag: String = frag
        .lines()
        .map(|line| {
            let Some((kind, name)) = declared(line) else { return format!("{line}\n") };
            let bare = name.split('.').next().unwrap_or("").trim();
            let wider = given.get(bare).filter(|g| size(g) > size(&kind) && size(&kind).is_some_and(|n| reads_beyond(bare, n)));
            match wider {
                Some(wider) => format!("varying {wider} {bare};\n"),
                None if bare != name => format!("varying {kind} {bare};\n"),
                None => format!("{line}\n"),
            }
        })
        .collect();
    // So many places of four numbers there are at least in OpenGL 3, with some left for the rest.
    const ROOM: usize = 12;
    let (mut vert, mut frag) = (vert.to_owned(), frag);
    let lists = given.iter().filter(|(_, kind)| *kind == "vec2").filter_map(|(name, _)| {
        let (bare, count) = name.strip_suffix(']')?.split_once('[')?;
        Some((name, bare.trim(), count.trim().parse::<usize>().ok().filter(|n| *n > ROOM && *n < 1000)?))
    });
    for (name, bare, count) in lists {
        let (line, places, last) = (format!("varying vec2 {name};"), count.div_ceil(2), count - 1);
        let (Some(end), Some(start)) = (vert.rfind('}'), frag.find("void main(").and_then(|m| Some(m + frag[m..].find('{')? + 1))) else {
            continue;
        };
        if !vert.contains(&line) || !frag.contains(&line) {
            continue;
        }
        let pack = format!(
            "for (int we_i = 0; we_i < {places}; we_i++) {{ we_{bare}[we_i] = vec4({bare}[we_i * 2], {bare}[min(we_i * 2 + 1, {last})]); }}\n"
        );
        let unpack = format!(
            "\nfor (int we_i = 0; we_i < {count}; we_i++) {{ {bare}[we_i] = we_i % 2 == 0 ? we_{bare}[we_i / 2].xy : we_{bare}[we_i / 2].zw; }}\n"
        );
        vert.insert_str(end, &pack);
        frag.insert_str(start, &unpack);
        let both = format!("varying vec4 we_{bare}[{places}];\nvec2 {bare}[{count}];");
        vert = vert.replacen(&line, &both, 1);
        frag = frag.replacen(&line, &both, 1);
    }
    (vert, frag)
}

/// A fragment shader may take fewer numbers of a varying than the vertex shader gives.
fn narrow_varyings(vert: &str, frag: &str) -> (String, String) {
    let varying = |line: &str| {
        let (kind, name) = line.trim_start().strip_prefix("varying ")?.split(';').next()?.trim().split_once(' ')?;
        let size = ["float", "vec2", "vec3", "vec4"].iter().position(|k| *k == kind)?;
        Some((name.trim().to_owned(), size))
    };
    let given: HashMap<String, usize> = vert.lines().filter_map(varying).collect();
    let asked: HashMap<String, usize> = frag.lines().filter_map(varying).collect();
    let mut out = String::with_capacity(frag.len());
    let mut renamed = String::new();
    for line in frag.lines() {
        match varying(line).and_then(|(name, size)| Some((given.get(&name).copied().filter(|g| *g > size)?, name, size))) {
            Some((given, name, size)) => {
                let part = &"xyzw"[..size + 1];
                out.push_str(&format!("varying vec{} we_{name};\n#define {name} (we_{name}.{part})", given + 1));
                renamed.push_str(&format!("#define {name} we_{name}\n"));
            }
            None => out.push_str(line),
        }
        out.push('\n');
    }
    // Or more, and gets nothing in the rest.
    let vert: String = vert
        .lines()
        .map(|line| match varying(line).and_then(|(name, size)| Some((asked.get(&name).copied().filter(|a| *a > size)?, name, size))) {
            Some((asked, name, size)) => format!("varying vec{} {name};\n#define {name} {name}.{}\n", asked + 1, &"xyzw"[..size + 1]),
            None => format!("{line}\n"),
        })
        .collect();
    (format!("{renamed}{vert}"), out)
}

/// A fragment shader may change what the vertex shader gave it: then it gets a copy of its own.
fn varyings_owned(frag: &str) -> String {
    let changed = |name: &str| {
        frag.lines().any(|line| {
            let Some(rest) = line.trim_start().strip_prefix(name) else { return false };
            let rest = rest.strip_prefix('.').map_or(rest, |r| r.trim_start_matches(|c: char| c.is_ascii_alphanumeric())).trim_start();
            let rest = rest.strip_prefix(['+', '-', '*', '/']).unwrap_or(rest);
            rest.starts_with('=') && !rest.starts_with("==")
        })
    };
    let mut out = String::with_capacity(frag.len());
    for line in frag.lines() {
        out.push_str(line);
        out.push('\n');
        let given = line.trim_start().strip_prefix("varying ").and_then(|l| l.split(';').next()?.trim().split_once(' '));
        if let Some((kind, name)) = given.map(|(kind, name)| (kind, name.trim())).filter(|(_, name)| changed(name)) {
            out.push_str(&format!("{kind} we_own_{name} = {name};\n#define {name} we_own_{name}\n"));
        }
    }
    out
}

/// Shared headers may read a texture that the shader names only after them: name all of them first.
fn samplers_first(src: &str) -> String {
    let name = |line: &str| line.trim_start().strip_prefix("uniform sampler2D ")?.split(';').next().map(|n| n.trim().to_owned());
    let names: std::collections::BTreeSet<String> = src.lines().filter_map(name).collect();
    let mut out: String = names.iter().map(|n| format!("uniform sampler2D {n};\n")).collect();
    for line in src.lines().filter(|l| name(l).is_none()) {
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Wallpaper Engine's shaders may put a fraction into an `int`, or a larger vector into a smaller one, which
/// then takes what fits. GLSL has to be told: `vec2 a = b;` becomes `vec2 a = vec2(b);`, also where a loop starts.
/// An `#endif` too many, which it passes over, is left out.
fn converted(src: &str) -> String {
    const KINDS: [&str; 5] = ["int", "float", "vec2", "vec3", "vec4"];
    let plain = |name: &str| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    // What each name was last declared as; one with two kinds is left alone.
    let mut kinds: HashMap<&str, Option<&str>> = HashMap::new();
    let mut out = String::with_capacity(src.len());
    let mut open = 0;
    for line in src.lines() {
        let code = line.split("//").next().unwrap_or("").trim();
        if let Some(asks) = code.strip_prefix('#').map(str::trim_start) {
            open += asks.starts_with("if") as u32;
            if asks.starts_with("endif") {
                if open == 0 {
                    continue;
                }
                open -= 1;
            }
        }
        let from = code.strip_prefix("for").map(str::trim_start).and_then(|l| l.strip_prefix("(int ")?.split_once('='));
        if let Some((count, (start, rest))) = from
            .and_then(|(count, l)| Some((count.trim(), l.split_once(';')?)))
            .filter(|l| plain(l.0) && l.1 .0.trim().parse::<i64>().is_err())
        {
            out.push_str(&format!("for (int {count} = int({});{rest}\n", start.trim()));
            continue;
        }
        let bare = code.trim_start_matches("varying ").trim_start_matches("uniform ").trim_start_matches("attribute ");
        let declared = bare.split_once(' ').filter(|(kind, _)| KINDS.contains(kind));
        let name = |s: &str| s.split(['=', ';', ',']).next().unwrap_or("").trim().len();
        if let Some((kind, rest)) = declared {
            let name = rest[..name(rest) + (rest.len() - rest.trim_start().len())].trim();
            if plain(name) {
                kinds.entry(name).and_modify(|k| *k = k.filter(|k| *k == kind)).or_insert(Some(kind));
            }
        }
        // One plain assignment on one line, nothing that starts a loop or a comparison.
        let whole = code.strip_suffix(';').filter(|c| !c.contains(';')).and_then(|c| c.split_once('='));
        let changed = whole.filter(|(_, value)| !value.starts_with('=')).and_then(|(to, value)| {
            let to = to.trim_end();
            let kind = match declared {
                Some((kind, name)) if plain(name.split('=').next()?.trim()) => kind,
                None if plain(to) => kinds.get(to).copied().flatten()?,
                _ => return None,
            };
            Some(format!("{to} = {kind}({});", narrowed(value.trim(), kind, &kinds)))
        });
        out.push_str(changed.as_deref().unwrap_or(line));
        out.push('\n');
    }
    out
}

/// Larger vectors in a sum or a product that goes into a smaller one, `a * b` with `a` of four numbers and `b` of two,
/// give only what fits. What stands in brackets is left alone.
fn narrowed(value: &str, kind: &str, kinds: &HashMap<&str, Option<&str>>) -> String {
    let size = |k: &str| ["vec2", "vec3", "vec4"].iter().position(|v| *v == k).map(|i| i + 2);
    let Some(wanted) = size(kind) else { return value.to_owned() };
    let in_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let (mut out, mut rest, mut deep, mut before) = (String::new(), value, 0, ' ');
    while let Some(first) = rest.chars().next() {
        let end = if in_name(first) { rest.find(|c| !in_name(c)).unwrap_or(rest.len()) } else { first.len_utf8() };
        let (word, after) = rest.split_at(end);
        deep += matches!(first, '(' | '[') as i32 - matches!(first, ')' | ']') as i32;
        out.push_str(word);
        let given = kinds.get(word).copied().flatten().and_then(size);
        if deep == 0 && before != '.' && given.is_some_and(|g| g > wanted) && !after.trim_start().starts_with(['.', '[', '(']) {
            out.push_str(&format!(".{}", &"xyzw"[..wanted]));
        }
        (before, rest) = (first, after);
    }
    out
}

/// The same for what is given to the functions of a shader, as seen from `main`.
fn arguments_converted(src: &str) -> String {
    let function = |line: &str| {
        let (kind, rest) = line.split_once(' ')?;
        let (name, rest) = rest.split_once('(')?;
        let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !plain(kind) || !plain(name) || name == "main" || LENIENT.contains(&format!("#define {name} ")) {
            return None;
        }
        Some((name.to_owned(), rest.split_once(')')?.0.to_owned()))
    };
    let mut found: HashMap<String, Vec<String>> = HashMap::new();
    for (name, takes) in src.lines().filter_map(function) {
        found.entry(name).or_default().push(takes);
    }
    let mut macros: Vec<String> = Vec::new();
    for (name, takes) in found.iter().filter(|(_, t)| t.len() == 1) {
        let words: Vec<Vec<&str>> =
            takes[0].split(',').map(|p| p.split_whitespace().filter(|w| !matches!(*w, "in" | "const")).collect()).collect();
        if words.iter().any(|w| w.len() != 2 || matches!(w[0], "out" | "inout")) {
            continue;
        }
        let names: Vec<String> = (0..words.len()).map(|i| format!("a{i}")).collect();
        let given: Vec<String> = words
            .iter()
            .zip(&names)
            .map(|(w, n)| if ["float", "vec2", "vec3", "vec4"].contains(&w[0]) { format!("{}({n})", w[0]) } else { n.clone() })
            .collect();
        macros.push(format!("#define {name}({}) {name}({})\n", names.join(","), given.join(",")));
    }
    macros.sort();
    match src.find("void main(") {
        Some(at) => format!("{}{}{}", &src[..at], macros.concat(), &src[at..]),
        None => src.to_owned(),
    }
}

/// Some effects move the corners of the picture, counted in its points from the middle. Everything else is drawn
/// from -1 to 1 with the top at -1, so these get larger corners with the top up (and a matrix that takes them
/// back). `None` for other shaders.
fn moving_corners(vert: &str) -> Option<String> {
    let declared = "attribute vec3 a_Position;";
    let moves = vert.contains("vec3 position = a_Position;") && vert.contains("g_ModelViewProjectionMatrix") && vert.contains(declared);
    // Not a macro of the same name: inside another macro some drivers would put it in twice.
    let (before, after) = vert.split_once(declared).filter(|_| moves)?;
    let after = after.replace("a_Position", "we_Corner");
    let corner = "uniform vec2 we_Half;\n#define we_Corner (a_Position * vec3(we_Half.x, -we_Half.y, 1.0))";
    Some(format!("{before}{declared}\n{corner}{after}"))
}

/// Whether the vertex shader of an effect puts the picture somewhere in the scene without asking where its corners are.
/// Wallpaper Engine draws the last pass of a layer straight into the scene, with its camera.
fn finds_its_place(vert: &str) -> bool {
    let code = vert.replacen("attribute vec3 a_Position;", "", 1);
    code.contains("gl_Position = mul(") && code.contains("g_ModelViewProjectionMatrix)") && !code.contains("a_Position")
}

/// The shaders of pictures take it that all of a picture looks the same way. Bones turn its parts, each point by
/// its own `we_Turn`.
fn turning(vert: &str) -> String {
    vert.replacen(
        "uniform mat3 g_AltNormalModelMatrix;",
        "uniform mat3 we_Normals;
attribute vec2 we_Turn;
#define g_AltNormalModelMatrix (we_Normals * mat3(1.0 + we_Turn.x, we_Turn.y, 0.0, -we_Turn.y, 1.0 + we_Turn.x, 0.0, 0.0, 0.0, 1.0))",
        1,
    )
}

/// Whether the lamps of the scene, or what it reflects, change how a picture with this material looks.
fn is_lit(pass: &Value, instance: &Value) -> bool {
    let on = |name: &str| {
        let combos = [instance, pass].into_iter().filter_map(|v| v["combos"].as_object());
        combos.flatten().find(|(k, _)| k.eq_ignore_ascii_case(name)).is_some_and(|(_, v)| plain(v).as_i64().unwrap_or(0) != 0)
    };
    let shader = pass["shader"].as_str().unwrap_or("");
    // The first of these shaders knew no light.
    shader.strip_prefix("genericimage").is_some_and(|n| !n.is_empty()) && (on("LIGHTING") || on("REFLECTION"))
}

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
    /// The names scenes and scripts give to uniforms.
    names: Vec<(String, String)>,
    /// What its shaders were made with.
    combos: HashMap<String, i64>,
    /// Its picture may leave parts of the target empty (`moving_corners`).
    moves_corners: bool,
    /// It finds the place of its corners in the scene by itself (`finds_its_place`).
    placed: bool,
    /// What a script made of its blending, and whether it draws at all (`colorwrite`).
    blend: Blend,
    unseen: bool,
}

impl Pass {
    /// Another value for what the scene calls `name`. Both shaders of a pass may declare it, and then it is there twice.
    fn set(&mut self, name: &str, value: &[f32]) {
        let uniforms: std::collections::BTreeSet<String> = self.names.iter().filter(|n| n.0 == name).map(|n| n.1.clone()).collect();
        for uniform in uniforms {
            self.uniforms.retain(|u| u.0 != uniform);
            self.uniforms.push((uniform, value.to_vec()));
        }
    }
}

/// What is drawn into layers before they are shown.
type Inside<'a> = HashMap<i64, Vec<(&'a Item, Part)>>;

/// The pass whose picture a layer shows in the end.
fn last_pass(effects: &[Effect]) -> Option<&Pass> {
    let seen = effects.iter().rev().filter(|e| e.visible);
    let mut passes = seen.flat_map(|e| e.steps.iter().rev().filter_map(|s| if let Step::Pass(i) = s { e.passes.get(*i) } else { None }));
    passes.find(|p| p.target.is_none())
}

#[derive(Clone)]
enum Input {
    Previous,
    Buffer(String),
    Fixed(Tex),
    /// Another layer with its effects, by its id.
    Layer(i64),
    /// The cover of the track that plays (or played before it), or else a picture.
    Cover {
        before: bool,
        without: Box<Input>,
    },
}

impl Input {
    /// The other layer this needs to be drawn first.
    fn uses(&self) -> Option<i64> {
        match self {
            Self::Layer(id) => Some(*id),
            Self::Cover { without, .. } => without.uses(),
            _ => None,
        }
    }
}

struct Effect {
    /// Its place in the scene's list; `None` for the shader of the layer itself.
    index: Option<usize>,
    visible: bool,
    /// As scenes and scripts count them: without commands.
    passes: Vec<Pass>,
    /// What is done in a frame, in order.
    steps: Vec<Step>,
    /// Those of commands change places and keep what they hold until the next frame.
    buffers: RefCell<HashMap<String, Target>>,
    /// What scripts may ask of it by name (`executeMaterialFunction`).
    functions: Functions,
}

/// The `functions` of an effect that WallKiln knows, those that clear buffers: which ones, and to what colour.
type Functions = HashMap<String, Vec<(String, [f32; 4])>>;

impl Effect {
    /// Whether it goes on from what it drew in the last frame.
    fn remembers(&self) -> bool {
        self.steps.iter().any(|s| !matches!(s, Step::Pass(_)))
    }
}

#[derive(Debug, PartialEq)]
enum Step {
    /// Draw with the pass of this number.
    Pass(usize),
    /// Copy the first buffer into the second.
    Copy(String, String),
    /// Give each of two buffers the other's name.
    Swap(String, String),
}

/// The steps of an effect whose shaders were made with `combos`: its passes, without those whose
/// conditions are not met, and its commands. An error names a command that is not known.
fn steps(def: &Value, combos: &HashMap<String, i64>) -> Result<Vec<Step>> {
    let mut out = Vec::new();
    let mut number = 0;
    for p in def["passes"].as_array().context("effect without passes")? {
        let met = conditions_met(&p["conditions"], combos);
        let step = if p["material"].is_string() {
            number += 1;
            Step::Pass(number - 1)
        } else {
            let name = |k: &str| p[k].as_str().map(str::to_owned).with_context(|| format!("effect command without {k}"));
            match p["command"].as_str() {
                Some("copy") => Step::Copy(name("source")?, name("target")?),
                Some("swap") => Step::Swap(name("source")?, name("target")?),
                other => bail!("effect uses an unknown command ({})", other.unwrap_or("?")),
            }
        };
        if met {
            out.push(step);
        }
    }
    Ok(out)
}

/// `[{"LIGHTING": 1}]`, or `{"op": "ge", "value": 2}` in place of the number: all of them hold.
fn conditions_met(conditions: &Value, combos: &HashMap<String, i64>) -> bool {
    conditions.as_array().into_iter().flatten().filter_map(Value::as_object).flatten().all(|(name, want)| {
        let have = combos.get(&name.to_uppercase()).copied().unwrap_or(0);
        let number = want["value"].as_i64().or(want.as_i64()).unwrap_or(1);
        match want["op"].as_str() {
            Some("ge") => have >= number,
            Some("gt") => have > number,
            Some("le") => have <= number,
            Some("lt") => have < number,
            Some("ne") => have != number,
            _ => have == number,
        }
    })
}

enum Source {
    Picture(Tex),
    /// An animated texture (a GIF): frames and the moment each one ends.
    Frames(Vec<(Tex, f32)>),
    /// A layer that applies its effects to what is already on the canvas.
    Canvas,
    /// Nothing: the effects draw on an empty picture.
    Empty(Tex),
    /// The cover of the track that plays, or else a picture.
    Cover(Tex),
}

/// A text layer: what it says and how.
struct Writing {
    style: text::Style,
    padding: [f32; 2],
    halign: String,
    valign: String,
    /// Effects work on it: drawn as large as the scene says, on black that is see-through.
    worked: bool,
    looks: text::Looks,
    color: [f32; 3],
    /// What the scene and its scripts say of the layer, to read all this again.
    object: Value,
}

impl Writing {
    fn of(object: &Value) -> Writing {
        let number = |k: &str, d: f32| numbers(&object[k]).first().copied().unwrap_or(d);
        let pair = |k: &str, d: [f32; 2]| match numbers(&object[k])[..] {
            [] => d,
            [x] => [x, x],
            [x, y, ..] => [x, y],
        };
        let on = |k: &str| plain(&object[k]).as_bool() == Some(true);
        let word = |k: &str| plain(&object[k]).as_str().unwrap_or("center").to_owned();
        let said = plain(&object["text"]);
        // The effects are made from distance fields, which a scene may turn off.
        let fields = plain(&object["msdf"]).as_bool() != Some(false);
        // Wallpaper Engine leaves usual values out of the scene and does not say what they are: these are guesses.
        let looks = text::Looks {
            outline: (fields && on("outline")).then(|| (number("outlinethickness", 2.0), vec3(&object["outlinecolor"], [0.0; 3]))),
            blur: (fields && on("blur")).then(|| number("blursize", 2.0)),
            shadow: (fields && on("dropshadow")).then(|| text::Shadow {
                size: number("dropshadowsize", 2.0),
                opacity: number("dropshadowopacity", 1.0),
                color: vec3(&object["dropshadowcolor"], [0.0; 3]),
                offset: pair("dropshadowoffset", [2.0; 2]),
            }),
            background: on("opaquebackground")
                .then(|| vec3(&object["backgroundcolor"], [0.0; 3]).map(|c| c * number("backgroundbrightness", 1.0))),
        };
        Writing {
            style: text::Style {
                text: said.as_str().map_or_else(|| said.to_string(), str::to_owned),
                font: plain(&object["font"]).as_str().unwrap_or("").to_owned(),
                points: number("pointsize", 32.0),
                align: word("horizontalalign"),
                spacing: pair("spacing", [0.0; 2]),
                width: on("limitwidth").then(|| number("maxwidth", 0.0)),
                rows: on("limitrows").then(|| number("maxrows", 1.0) as usize),
                ellipsis: on("limituseellipsis"),
                justify: on("blockalign"),
            },
            padding: pair("padding", [0.0; 2]),
            halign: word("horizontalalign"),
            valign: word("verticalalign"),
            worked: object["effects"].as_array().is_some_and(|e| e.iter().any(|e| plain(&e["visible"]).as_bool().unwrap_or(true))),
            looks,
            color: vec3(&object["color"], [1.0; 3]),
            object: object.clone(),
        }
    }

    /// The room around the letters: the padding, and what an outline or a shadow needs beyond it.
    /// Effects of the layer work on a picture of the size the scene gives it.
    fn room(&self) -> [f32; 2] {
        let extra = self.extra();
        self.padding.map(|p| p + extra)
    }

    fn extra(&self) -> f32 {
        if self.worked {
            0.0
        } else {
            self.looks.room(self.style.points).ceil()
        }
    }
}

struct Layer {
    id: i64,
    /// Where scripts and the scene put it.
    at: PkgLayer,
    /// Its size before scaling, in scene units, and how far its middle is from its origin.
    own: (f32, f32),
    anchor: [f32; 2],
    /// Covers the whole canvas wherever it is.
    full: bool,
    /// What is fixed to it is drawn into it first (`gather`).
    gathers: bool,
    rgb: [f32; 3],
    brightness: f32,
    /// How it is mixed with what is behind it (`colorBlendMode`), 0 for the usual way.
    mode: u32,
    hidden: bool,
    text: Option<Writing>,
    source: Source,
    shine: Option<Shine>,
    puppet: Option<Moving>,
    /// Triangles for lying along a path, once it does.
    ribbon: Cell<Option<MeshBuf>>,
    /// The letters of its text.
    letters: Vec<text::Letter>,
    /// The picture of its text has its colours in it.
    painted: bool,
    effects: Vec<Effect>,
    /// Made only for layers that need them.
    ping: Option<[Target; 2]>,
    center: [f32; 2],
    size: [f32; 2],
    angle: f32,
    tint: [f32; 4],
    look: Meets,
    /// The shader of the wallpaper's own that draws it takes its colour and its opacity itself, or does without: they
    /// do not count once more when the layer is shown.
    own_shader: bool,
    /// Shows what is behind it: its shader asks for no colour and no opacity of the layer.
    clear: bool,
    /// Its picture begins anew at its edges on a model (`clampuvs: false`).
    tiles: bool,
    /// Drawn with depth in a flat scene (`perspective`).
    deep: bool,
    /// How far the layer moves with the mouse (`parallaxDepth`).
    depth: [f32; 2],
    /// Where its own place (`origin`) is on the canvas.
    from: [f32; 2],
    /// It stands in a 3D scene; whether models in front of it hide it.
    stands: Option<bool>,
    /// Where its middle is there, in its own units.
    world: Option<Mat>,
    /// It throws shadows.
    casts: bool,
    /// The fog of the scene covers it.
    fog: bool,
}

/// What the lamps do to a picture before its effects.
struct Shine {
    pass: Pass,
    out: Target,
    /// It shows what was around it in the last picture.
    reflects: bool,
}

/// A picture on triangles that bones move.
struct Moving {
    puppet: Puppet,
    plays: Vec<Play>,
    mesh: MeshBuf,
    /// The masks by which its parts cut one another.
    masks: Vec<Tex>,
    swinging: RefCell<Hanging>,
}

/// What swinging bones remember, and how the layer they are on has moved.
#[derive(Default)]
struct Hanging {
    /// Where the bones are, and at which time.
    now: Option<(f32, Vec<Mat>)>,
    bones: Swinging,
    center: Option<[f32; 2]>,
    /// In points of the picture.
    way: [f32; 2],
}

impl Layer {
    /// Nothing shines through it in a 3D scene.
    fn is_solid(&self) -> bool {
        self.look.solid() && self.mode == 0 && self.world.is_some()
    }
}

impl Moving {
    /// Where its bones are, seen from the middle of the picture in its own points.
    fn bones(&self, l: &Layer, time: f32, general: &Value) -> Vec<Mat> {
        let mut hanging = self.swinging.borrow_mut();
        let hanging = &mut *hanging;
        if let Some((_, bones)) = hanging.now.as_ref().filter(|n| n.0 == time) {
            return bones.clone();
        }
        let bones = if self.puppet.swings() {
            let before = hanging.center.replace(l.center).unwrap_or(l.center);
            let (dx, dy) = (l.center[0] - before[0], l.center[1] - before[1]);
            let (sin, cos) = l.angle.sin_cos();
            let points = |v: f32, own: f32, shown: f32| if shown.abs() < 1e-3 { 0.0 } else { v * own / shown };
            hanging.way[0] += points(dx * cos - dy * sin, l.own.0, l.size[0]);
            hanging.way[1] -= points(dx * sin + dy * cos, l.own.1, l.size[1]);
            self.puppet.bones(&self.plays, time, Some((&mut hanging.bones, hanging.way, &Air::of(general))))
        } else {
            self.puppet.bones(&self.plays, time, None)
        };
        hanging.now = Some((time, bones.clone()));
        bones
    }

    /// How to draw its triangles, if not all at once.
    fn steps(&self, time: f32) -> Option<Vec<Stroke>> {
        self.puppet.steps(&self.puppet.looks(&self.plays, time))
    }

    fn vertices(&self, l: &Layer, time: f32, general: &Value) -> Vec<f32> {
        self.puppet.vertices(&self.bones(l, time, general), &self.puppet.looks(&self.plays, time), l.own)
    }
}

/// The bones of a 3D model.
struct Limbs {
    skeleton: Rc<Skeleton>,
    plays: Vec<Play>,
    /// Where a script puts bones in the next picture, seen from their parents.
    forced: Vec<(usize, Mat)>,
    swaying: Swaying,
    /// Where they are, seen from the model, and at which time.
    now: Option<(f32, Vec<Mat>)>,
    /// The meshes that have blend shapes as they are in the file, by their places there, and the weights they have now.
    shaped: Vec<(usize, model::Mesh, Vec<f32>)>,
    /// What a script makes of some of those in the next picture.
    weighed: Vec<(usize, f32)>,
    /// How the points of the model were turned last, and whether that was for this picture.
    turned: Vec<Mat>,
    moved: bool,
}

impl Limbs {
    /// The new vertices of the meshes whose blend shapes weigh otherwise at `time` than before.
    fn bend(&mut self, time: f32) -> Vec<(usize, Vec<f32>)> {
        let mut out = Vec::new();
        for (shape, mesh, before) in &mut self.shaped {
            let weights = self.skeleton.weights(&self.plays, &self.weighed, time, *shape);
            if *before != weights {
                out.push((*shape, self.skeleton.shapes[*shape].bend(mesh, &weights)));
                *before = weights;
            }
        }
        out
    }

    /// Work out where the bones are at `time` on a model that stands at `world`; whether its points have to be turned anew.
    fn go(&mut self, time: f32, world: &Mat, general: &Value) -> bool {
        self.moved = false;
        if self.now.as_ref().is_some_and(|n| n.0 == time) {
            return false;
        }
        let (skeleton, plays, forced) = (&self.skeleton, &self.plays, &self.forced);
        let parents = skeleton.parents();
        let own = |t: f32| {
            let mut own = skeleton.posed(plays, t);
            forced.iter().for_each(|(bone, m)| own[*bone] = *m);
            own
        };
        let bones = if skeleton.sways.iter().any(Option::is_some) {
            let strength = numbers(&general["gravitystrength"]).first().copied().unwrap_or(1.0);
            let gravity = vec3(&general["gravitydirection"], [0.0, -1.0, 0.0]).map(|v| v * strength);
            self.swaying.at(time, world, gravity, &parents, &skeleton.sways, own)
        } else {
            skeleton::whole(&parents, &own(time))
        };
        let turned: Vec<Mat> = bones.iter().zip(&skeleton.bones).map(|(w, b)| model::mul(w, &b.unbind)).collect();
        self.moved = turned != self.turned;
        self.turned = turned;
        self.now = Some((time, bones));
        self.moved
    }
}

fn to_opacity(img: &mut image::RgbaImage) {
    img.pixels_mut().for_each(|p| p.0 = [255, 255, 255, p[0]]);
}

/// Where parts of pictures with bones are seen that others cut.
struct Masks {
    /// What draws those others, in a flat scene and in space.
    programs: [glow::Program; 2],
    /// Half as large as the picture, as Wallpaper Engine has them. The second is for those that are cut themselves.
    seen: [Target; crate::puppet::MASKS],
}

/// How a material meets what is already drawn.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Meets {
    blend: Blend,
    /// What is less opaque than this is not there. Below 0 opacity does not count at all.
    cut: f32,
    /// It hides what is behind it from what is drawn later.
    hides: bool,
}

impl Meets {
    const USUAL: Meets = Meets { blend: Blend::Alpha, cut: 0.0, hides: false };

    /// Only what is solid hides, as in Wallpaper Engine: `depthwrite` of see-through things changes nothing there.
    fn of(pass: &Value) -> Meets {
        let Some(name) = pass["blending"].as_str() else { return Meets::USUAL };
        let blend = Blend::named(Some(name));
        let cut = match name {
            "alphatocoverage" => 0.5,
            _ if blend == Blend::Replace => -1.0,
            _ => 0.0,
        };
        Meets { blend, cut, hides: blend == Blend::Replace && pass["depthwrite"] != "disabled" }
    }

    fn solid(self) -> bool {
        self.blend == Blend::Replace
    }
}

/// Which parts of something are drawn.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    All,
    Solid,
    /// What one sees through.
    Clear,
}

/// How the particles of one system are drawn: their material.
struct Style {
    texture: Tex,
    /// Frames of a sprite sheet picture, empty for a single picture.
    sheet: Vec<Tex>,
    look: Meets,
    /// They fade where something is closer behind them than this (`SOFTBLENDING`).
    soft: Option<f32>,
    overbright: f32,
    /// How much of a particle's own opacity a shader of the wallpaper keeps.
    keeps: f32,
    refract: Option<Refract>,
    /// Lit by the lamps of the scene; whether also by the light that is everywhere.
    lit: Option<bool>,
    /// The fog of a 3D scene covers them.
    fog: bool,
}

/// A particle system placed on the canvas.
struct Cloud {
    id: i64,
    at: PkgLayer,
    hidden: bool,
    /// When it was made: scripts make some later than the scene.
    start: f32,
    system: System,
    /// The system's own style first, then those of its child systems.
    styles: Vec<Style>,
    /// The layer its particles come out of, and when it was last looked at.
    source: Option<i64>,
    looked: Cell<Option<f32>>,
    /// Models its particles hit, and where those were when that was last worked out.
    hits: Vec<i64>,
    stood: RefCell<Vec<Mat>>,
    /// Canvas position of the origin, pixels per unit on each axis, rotation.
    origin: [f32; 2],
    scale: [f32; 2],
    angle: f32,
    depth: [f32; 2],
    /// Where parallax counts from.
    from: [f32; 2],
    /// Where it stands in a 3D scene.
    world: Option<Mat>,
}

impl Standing {
    fn new(gpu: &Gpu) -> Result<Self> {
        let vert = "#version 130
in vec3 a_Position, a_Normal, a_Tangent4; in vec4 a_TexCoordVec4, a_Color4, we_Turn;
out vec2 v_uv; out vec3 v_at; flat out vec4 v_tint, v_turn;
uniform mat4 u_see;
void main() {
    vec2 corner = a_TexCoordVec4.xy;
    v_uv = vec2(corner.x, a_TexCoordVec4.z + corner.y * a_TexCoordVec4.w);
    v_at = a_Position + a_Normal * (corner.x - 0.5) + a_Tangent4 * (0.5 - corner.y);
    v_tint = a_Color4;
    v_turn = we_Turn;
    gl_Position = u_see * vec4(v_at, 1.0);
}";
        let program = gpu.program(
            vert,
            &["#version 130\n#define WALLKILN_BOTH\n", light::SHADOWS, light::LIGHTING, light::FOG, READY, STANDING].concat(),
        )?;
        use crate::fx::{COLOR, NORMAL, TANGENT, TURN};
        let parts = [(0, 3, 0), (1, 4, 3), (NORMAL, 3, 7), (TANGENT, 3, 10), (COLOR, 4, 13), (TURN, 4, 17)];
        let quads = std::cell::Cell::new(gpu.mesh(&[0.0; CORNER * 4], CORNER, &parts, &squares(1))?);
        Ok(Self { program, quads })
    }

    /// Draw the particles whose corners were gathered, in their order, and begin anew. One call for all of them:
    /// with a call for each the driver of NVIDIA takes more and more memory.
    fn show(&self, gpu: &Gpu, canvas: Target, textures: &[Tex], look: Meets, corners: &mut Vec<f32>) {
        let count = corners.len() / (CORNER * 4) * 6;
        if count == 0 {
            return;
        }
        let mut quads = self.quads.get();
        if quads.corners() < count {
            gpu.reindex(&mut quads, &squares((count / 6).next_power_of_two()));
            self.quads.set(quads);
        }
        gpu.refill(quads, corners);
        gpu.draw_mesh(
            self.program,
            canvas,
            textures,
            look.blend,
            quads.first(count),
            Depth { test: true, write: look.hides, ..Depth::NONE },
        );
        corners.clear();
    }
}

/// A particle in a 3D scene: its picture, what it bends, the lamps, then the fog.
const STANDING: &str = "
uniform sampler2D g_Texture0, g_Texture1, g_Texture2;
uniform vec3 u_bend, g_LightAmbientColor;
uniform vec2 u_canvas; uniform float u_lit, u_near;
uniform sampler2D u_seen; uniform vec4 u_line;
in vec2 v_uv; in vec3 v_at; flat in vec4 v_tint, v_turn;
// Without a picture of its bumps a particle is lit from both sides.
vec3 ComputePBRLightShadow(vec3 N, vec3 L, vec3 V, vec3 albedo, vec3 color, float radius, float exponent, vec3 tint, vec3 f0, float roughness, float metallic, float seen) {
    float far = max(length(L), 1e-4);
    return albedo / 3.14159 * color * abs(dot(L / far, N)) * pow(clamp(1.0 - far / radius, 1e-5, 1.0), exponent) * seen;
}
void main() {
    vec4 c = texture2D(g_Texture0, v_uv) * v_tint;
    vec3 to = u_eye - v_at;
    if (u_lit > 0.5) {
        vec3 light = PerformLighting_V1(v_at, c.rgb, normalize(to), normalize(to), vec3(1.0), vec3(0.04), 0.0, 0.0);
        c.rgb = light + (u_lit > 1.5 ? g_LightAmbientColor * c.rgb : vec3(0.0));
    }
    if (u_bend.x > 0.5) {
        vec4 t = texture2D(g_Texture1, v_uv);
        vec2 n = vec2(t.a, mix(t.g, t.r, u_bend.z)) * 2.0 - 1.0;
        vec2 offset = vec2(dot(v_turn.xy, n), dot(v_turn.zw, n)) * u_bend.y * mix(t.r, 1.0, u_bend.z) * v_tint.a;
        c.rgb *= texture2D(g_Texture2, gl_FragCoord.xy / u_canvas + offset).rgb;
    }
    vec2 thick = wk_thick_at(v_at);
    float fog = clamp(max(thick.x, thick.y), 0.0, 1.0);
    c = vec4(wk_fogged(c.rgb, thick), clamp(c.a, 0.0, 1.0) * (1.0 - fog * fog));
    if (u_near > 0.0) {
        vec2 deep = vec2(texture2D(u_seen, gl_FragCoord.xy / u_canvas).r, gl_FragCoord.z);
        vec2 far = (deep * u_line.z + u_line.w) / (deep * u_line.x + u_line.y);
        c.a *= clamp((far.x - far.y) / u_near, 0.0, 1.0);
    }
    gl_FragColor = wk_ready(c);
}
";

/// The last step of a colour: its holes, and what its way of blending asks for (`Blend::prepared`).
const READY: &str = "
uniform float u_cut; uniform int u_prep;
vec4 wk_ready(vec4 c) {
    if (c.a < u_cut) discard;
    if (u_cut < 0.0) c.a = 1.0;
    if (u_prep == 3) c.rgb *= c.a;
    if (u_prep == 4) c.rgb = c.rgb * c.a + 0.5 * (1.0 - c.a);
    return c;
}
";

impl Cloud {
    /// Its own time. The scene's starts over now and then.
    fn age(&self, time: f32) -> f32 {
        let age = time - self.start;
        if age < 0.0 {
            age + WRAP
        } else {
            age
        }
    }
}

/// Camera parallax: layers move against the mouse, each by its depth.
#[derive(Clone, Copy)]
struct Parallax {
    amount: f32,
    influence: f32,
}

impl Parallax {
    /// `None` when the scene does not ask for it.
    fn of(general: &Value) -> Option<Self> {
        let number = |name: &str| numbers(&general[name]).first().copied().unwrap_or(0.5);
        (plain(&general["cameraparallax"]).as_bool() == Some(true))
            .then(|| Self { amount: number("cameraparallaxamount"), influence: number("cameraparallaxmouseinfluence") })
    }
}

/// How far parallax moves something at `depth` that is `off` the middle.
fn apart(amount: f32, depth: [f32; 2], off: [f32; 2]) -> [f32; 2] {
    [0, 1].map(|i| off[i] * depth[i] * amount)
}

/// Seconds the eased mouse takes to catch up with the real one.
fn parallax_delay(general: &Value) -> f32 {
    numbers(&general["cameraparallaxdelay"]).first().copied().unwrap_or(0.1)
}

/// Camera shake: the whole view sways gently.
#[derive(Clone, Copy)]
struct Shake {
    amplitude: f32,
    /// Radians a second of the slowest sway.
    speed: f32,
    /// How much quick trembling there is on top, 0..1.
    roughness: f32,
}

impl Shake {
    /// How far a flat scene moves with an amplitude of 1, as a part of its height. Wallpaper Engine
    /// does not say; this keeps within a picture made 5% larger than the screen.
    const FLAT: f32 = 0.025;

    /// `None` when the scene does not ask for it, or nothing would move.
    fn of(general: &Value) -> Option<Self> {
        let number = |name: &str, default: f32| numbers(&general[name]).first().copied().unwrap_or(default);
        let shake = Self {
            amplitude: number("camerashakeamplitude", 0.5),
            speed: number("camerashakespeed", 3.0),
            roughness: number("camerashakeroughness", 1.0).clamp(0.0, 1.0),
        };
        (plain(&general["camerashake"]).as_bool() == Some(true) && shake.amplitude != 0.0 && shake.speed != 0.0).then_some(shake)
    }

    /// Where the camera is at `time`, right and up, within the amplitude. It is back where it was
    /// after `period` seconds, so that the end of a video joins its start.
    fn at(&self, time: f32, period: f32) -> [f32; 2] {
        use std::f32::consts::TAU;
        let sway = |times: f32, phase: f32| {
            let turns = (self.speed.abs() * times * period / TAU).round().max(1.0);
            (TAU * (turns * time / period).fract() + phase).sin()
        };
        let slow = [sway(1.0, 0.0) * 0.6 + sway(0.53, 1.3) * 0.4, sway(0.81, 2.1) * 0.6 + sway(0.47, 4.0) * 0.4];
        let quick = [sway(3.7, 0.7) * 0.6 + sway(6.1, 2.9) * 0.4, sway(4.3, 5.1) * 0.6 + sway(5.7, 0.4) * 0.4];
        let r = self.roughness * 0.5;
        [0, 1].map(|i| self.amplitude * (slow[i] * (1.0 - r) + quick[i] * r))
    }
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
    /// The file of its material.
    material: String,
    /// Its points go with the bones of the model.
    skin: Option<Skin>,
    /// Which shape of its model it is.
    shape: usize,
    pass: Pass,
    textures: Vec<Tex>,
    /// Which texture shows the mirror image of the scene (`_rt_Reflection`).
    reflection: Option<usize>,
    /// Which one shows how far everything solid is.
    far: Option<usize>,
    /// Those that are pictures of layers.
    layers: Vec<(usize, i64)>,
    blend: Blend,
    depth: Depth,
    /// How many times it is drawn, each time further out (fur).
    shells: usize,
    /// It throws shadows, and its holes do not.
    casts: bool,
    holes: bool,
    /// The middle of a ball around it, and how large that is.
    ball: ([f32; 3], f32),
}

impl Piece {
    fn is(&self, part: Part) -> bool {
        match part {
            Part::All => true,
            Part::Solid => self.blend == Blend::Replace,
            Part::Clear => self.blend != Blend::Replace,
        }
    }
}

/// A ball around points that come after each other, `stride` numbers apart.
fn ball_around(vertices: &[f32], stride: usize) -> ([f32; 3], f32) {
    let points = || vertices.chunks_exact(stride.max(3)).map(|v| [v[0], v[1], v[2]]);
    let edge = |pick: fn(f32, f32) -> f32| points().reduce(|a, b| std::array::from_fn(|i| pick(a[i], b[i]))).unwrap_or([0.0; 3]);
    let (low, high) = (edge(f32::min), edge(f32::max));
    let middle = std::array::from_fn(|i| (low[i] + high[i]) / 2.0);
    (middle, points().map(|p| light::apart(p, middle)).fold(0.0, f32::max))
}

/// A 3D model (`.mdl`) placed in the scene.
struct Model {
    id: i64,
    hidden: bool,
    pieces: Vec<Piece>,
    world: Mat,
    /// Also seen in the floor's mirror (`reflected`).
    reflected: bool,
    /// Its triangles in its own units and where they look, when particles hit it.
    shell: Vec<([[f32; 3]; 3], [f32; 3])>,
    /// The number of the shapes a script made for it.
    made: Option<i64>,
    /// In a flat scene: drawn with depth (`perspective`), the scene itself being at 0.
    deep: bool,
    limbs: Option<Limbs>,
}

/// What draws particles in a 3D scene.
struct Standing {
    program: glow::Program,
    /// As many at once as there were so far.
    quads: Cell<MeshBuf>,
}

/// Numbers of a corner of such a particle: its place, the corner and its part of the picture, its two sides, colour and turn.
const CORNER: usize = 21;

/// The triangles of so many squares in a row.
fn squares(n: usize) -> Vec<u32> {
    (0..n as u32).flat_map(|i| [0, 1, 2, 2, 1, 3].map(|c| i * 4 + c)).collect()
}

/// How a model is seen at a moment.
struct Sight {
    view: Mat,
    proj: Mat,
    eye: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
}

/// What lamps need besides the picture itself. Each part is made when something needs it.
struct Shades {
    /// Draws only how far things are.
    far: glow::Program,
    /// The same for pictures, where they are solid.
    cut: glow::Program,
    /// The shadows of all lamps side by side.
    map: Option<Target>,
    /// How far everything in the picture is.
    seen: Option<Target>,
    /// Light in the air: how each lamp is drawn, how all of them come over the picture, and where they gather.
    air: Option<([glow::Program; 2], Target)>,
    /// How open each place is, before and after smoothing.
    corners: Option<[Target; 2]>,
    draw_corners: Option<[glow::Program; 2]>,
    /// The shadows of this moment and the first one of each lamp.
    tiles: RefCell<(Vec<light::Tile>, Vec<Option<usize>>)>,
    /// What stood where when the shadows were drawn.
    drawn: RefCell<Vec<Mat>>,
}

/// Where the camera is at a moment: eye, the point it looks at, and up.
#[derive(Clone, Copy)]
struct Look {
    time: f32,
    eye: [f32; 3],
    center: [f32; 3],
    up: [f32; 3],
}

/// One flight of the camera and how many seconds it lasts; after its last point it stands still.
struct Flight {
    looks: Vec<Look>,
    length: f32,
}

/// How long the picture takes to go, and as long to come back, when the camera goes on to its next flight.
/// Wallpaper Engine does not say how long it takes there.
const CAMERA_FADE: f32 = 1.0;

/// How a flat scene is looked at, in pixels of the canvas, when it is not seen just as it is.
#[derive(Clone, Copy)]
struct Window {
    middle: [f32; 2],
    /// How far the camera is from where it sees the whole scene.
    at: [f32; 2],
    zoom: f32,
    /// How far the picture is turned.
    turn: f32,
}

impl Window {
    /// Where something at `p` is seen.
    fn put(&self, p: [f32; 2]) -> [f32; 2] {
        let [x, y] = Self::turned([0, 1].map(|i| p[i] - self.middle[i] - self.at[i]), self.turn);
        [x * self.zoom + self.middle[0], y * self.zoom + self.middle[1]]
    }

    /// What is seen at `p`.
    fn back(&self, p: [f32; 2]) -> [f32; 2] {
        let [x, y] = Self::turned([0, 1].map(|i| (p[i] - self.middle[i]) / self.zoom), -self.turn);
        [x + self.middle[0] + self.at[0], y + self.middle[1] + self.at[1]]
    }

    /// The rows of the canvas go down.
    fn turned([x, y]: [f32; 2], by: f32) -> [f32; 2] {
        let (sin, cos) = by.sin_cos();
        [x * cos + y * sin, y * cos - x * sin]
    }
}

/// How the scene is looked at, for drawing 3D models.
struct Camera {
    /// Projection, already turned upside down like the stored pictures.
    proj: Mat,
    /// `None` for a flat scene drawn in pixels.
    path: Option<Vec<Flight>>,
    ambient: [f32; 3],
    skylight: [f32; 3],
}

// A scene has few of them.
#[allow(clippy::large_enum_variant)]
enum Item {
    Layer(Layer),
    Cloud(Cloud),
    Model(Model),
}

impl Item {
    /// Whether it needs the camera of a 3D scene, or depth.
    fn stands(&self) -> bool {
        match self {
            Item::Layer(l) => l.world.is_some(),
            Item::Cloud(c) => c.world.is_some(),
            Item::Model(_) => true,
        }
    }

    fn id(&self) -> i64 {
        match self {
            Item::Layer(l) => l.id,
            Item::Cloud(c) => c.id,
            Item::Model(m) => m.id,
        }
    }
}

struct Loader {
    /// Whether the scene has fog by distance and by height.
    fogs: [bool; 2],
    /// How many lamps of each kind there may be, as in `light::KINDS`.
    kinds: [usize; 4],
    gpu: Rc<Gpu>,
    files: Files,
    /// The wallpaper's folder, and the one the user picked (a preset's may differ).
    folder: PathBuf,
    original: PathBuf,
    textures: HashMap<String, Tex>,
    sheets: HashMap<String, Vec<Tex>>,
    films: Films,
    white: Tex,
    black: Tex,
    /// See-through.
    empty: Tex,
}

impl Loader {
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
    /// The picture of a particle: one with a single channel says how opaque it is.
    fn dust_texture(&mut self, name: &str) -> Tex {
        if !self.files.is_only_opacity(name) {
            return self.texture(name);
        }
        let key = format!("{name}#opacity");
        if let Some(t) = self.textures.get(&key) {
            return *t;
        }
        let made = self.files.get(&format!("materials/{name}.tex")).and_then(|d| tex::decode_tex_bytes(&d).ok()).and_then(|img| {
            let mut img = img.to_rgba8();
            to_opacity(&mut img);
            self.gpu.texture(img.width(), img.height(), Some(img.as_raw()), true).ok()
        });
        let t = made.unwrap_or(self.white);
        self.textures.insert(key, t);
        t
    }

    fn sheet(&mut self, name: &str) -> Vec<Tex> {
        if let Some(s) = self.sheets.get(name) {
            return s.clone();
        }
        let made = self.read_sheet(name);
        self.sheets.insert(name.to_owned(), made.clone());
        made
    }

    fn read_sheet(&self, name: &str) -> Vec<Tex> {
        let Some(frames) = self.files.get(&format!("materials/{name}.tex")).and_then(|d| tex::decode_tex_frames(&d).ok()) else {
            return Vec::new();
        };
        if frames.len() < 2 {
            return Vec::new();
        }
        let mut frames = frames;
        if self.files.is_only_opacity(name) {
            frames.iter_mut().for_each(|f| to_opacity(&mut f.image));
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
        let texture = picture
            .map(|t| if bokeh { self.bokeh_texture(t) } else { self.dust_texture(t) })
            .filter(|t| t.id != self.white.id)
            .unwrap_or(dot);
        let sheet = match picture {
            Some(t) if !bokeh && texture.id != dot.id => self.sheet(t),
            _ => Vec::new(),
        };
        let keeps = pass["shader"].as_str().map_or(1.0, |s| self.files.opacity_kept(s));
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
        let combo = |k: &str| pass["combos"][k].as_i64();
        let lit = (combo("LIGHTING") == Some(1)).then(|| combo("AMBIENTLIGHTING") != Some(0));
        Ok(Style {
            texture,
            sheet,
            look: Meets::of(pass),
            soft: (combo("SOFTBLENDING") == Some(1)).then(|| {
                numbers(&pass["constantshadervalues"]["ui_editor_properties_soft_blend_distance"]).first().copied().unwrap_or(1.0)
            }),
            overbright,
            keeps,
            refract,
            lit,
            fog: combo("FOG") != Some(0),
        })
    }

    fn texture(&mut self, name: &str) -> Tex {
        if let Some(t) = self.textures.get(name) {
            return *t;
        }
        let entry = format!("materials/{name}.tex");
        let data = self.files.get(&entry);
        if let Some(film) = data.as_ref().and_then(|d| self.films.texture(&entry, d)) {
            self.textures.insert(name.to_owned(), film);
            return film;
        }
        let loaded = data.and_then(|d| match tex::halves(&d) {
            Some((w, h, channels, halves)) => self.gpu.numbers(w, h, channels, &halves).ok(),
            None => {
                let img = tex::decode_tex_bytes(&d).ok()?.to_rgba8();
                self.gpu.texture(img.width(), img.height(), Some(img.as_raw()), true).ok()
            }
        });
        // What lamps throw comes with the lamps.
        if loaded.is_none() && name != "util/white" && name != "_alias_lightCookie" {
            log::warn!("texture {name} is not available, using white");
        }
        let t = loaded.unwrap_or(self.white);
        self.textures.insert(name.to_owned(), t);
        t
    }

    /// The same picture with its edges going on beyond it, if its file asks for that. Ropes run their pictures past
    /// the edges; elsewhere particles show them whole.
    fn clamped(&mut self, name: &str) -> Option<Tex> {
        let key = format!("{name}#clamped");
        if let Some(t) = self.textures.get(&key) {
            return Some(*t);
        }
        let data = self.files.get(&format!("materials/{name}.tex"))?;
        let img = tex::clamps(&data).then(|| tex::decode_tex_bytes(&data).ok())??.to_rgba8();
        let t = self.gpu.texture(img.width(), img.height(), Some(img.as_raw()), false).ok()?;
        self.textures.insert(key, t);
        Some(t)
    }

    fn clamp_rope(&mut self, rope: bool, material: &Value, style: &mut Style) {
        let picture = material["passes"][0]["textures"][0].as_str().filter(|_| rope && style.sheet.is_empty());
        if let Some(t) = picture.and_then(|p| self.clamped(p)) {
            style.texture = t;
        }
    }

    /// What a `usertextures` entry comes to: the picture the user chose for a
    /// setting, the player's cover, or the icon of a program.
    fn user_texture(&mut self, entry: &Value, without: &Input) -> Option<Input> {
        let name = entry.as_str().or_else(|| entry["name"].as_str())?;
        match name {
            "$mediaThumbnail" => return Some(Input::Cover { before: false, without: Box::new(without.clone()) }),
            "$mediaPreviousThumbnail" => return Some(Input::Cover { before: true, without: Box::new(without.clone()) }),
            _ => {}
        }
        let key = format!("{name}#user");
        if let Some(t) = self.textures.get(&key) {
            return Some(Input::Fixed(*t));
        }
        let path = self.user_picture(name, entry["type"].as_str() == Some("usershortcut"))?;
        // A video or a GIF moves, as the scene's own videos do.
        if let Some(t) = self.films.file(&key, &path) {
            self.textures.insert(key, t);
            return Some(Input::Fixed(t));
        }
        let picture = image::ImageReader::open(&path).and_then(|r| r.with_guessed_format()).ok().and_then(|r| r.decode().ok());
        let Some(picture) = picture else {
            log::warn!("{} cannot be read as a picture", path.display());
            return None;
        };
        let picture = if picture.width().max(picture.height()) > 4096 { picture.thumbnail(4096, 4096) } else { picture }.to_rgba8();
        let t = self.gpu.texture(picture.width(), picture.height(), Some(picture.as_raw()), false).ok()?;
        self.textures.insert(key, t);
        Some(Input::Fixed(t))
    }

    fn user_picture(&self, name: &str, program: bool) -> Option<PathBuf> {
        let value = self.files.settings.get(name)?.as_str().filter(|v| !v.is_empty())?;
        if program {
            #[cfg(target_os = "linux")]
            return crate::shortcut::icon(crate::we::user_value(&self.original, name)?.as_str()?);
            #[cfg(not(target_os = "linux"))]
            return None;
        }
        // A path the wallpaper itself brings must stay inside its folder.
        let chosen = crate::we::user_value(&self.original, name).is_some();
        if chosen && Path::new(value).is_absolute() {
            return Some(PathBuf::from(value)).filter(|p| p.is_file());
        }
        crate::library::inside(&self.folder, value)
    }

    /// `own` is the id of the layer the pass belongs to.
    fn pass(&mut self, material: &Value, instance: &Value, binds: &[(usize, String)], own: i64) -> Result<Pass> {
        let shader = material["shader"].as_str().context("material without shader")?;
        let source = |ext: &str| -> Result<String> {
            let d = self.files.get(&format!("shaders/{shader}.{ext}")).with_context(|| format!("no {shader}.{ext}"))?;
            self.files.expand(&String::from_utf8_lossy(&d), &mut HashSet::new(), false)
        };
        let (mut vert, frag) = (source("vert")?, source("frag")?);
        // `HLSL` is 0 here, yet some parts ask whether it is there at all. What is seen through them was made for that;
        // soft edges need the truth.
        let (vert_soft, frag) = if frag.contains("SOFTBLEND_DEPTH_SAMPLER") {
            (vert.replace("v_ScreenCoord.y = -v_ScreenCoord.y;", ""), frag.replace("#ifndef HLSL", "#if GLSL"))
        } else {
            (vert, frag)
        };
        vert = vert_soft;
        let placed = shader.contains("effects/") && finds_its_place(&vert);
        let corners = if shader.contains("effects/") { moving_corners(&vert) } else { None };
        let moves_corners = corners.is_some();
        vert = corners.unwrap_or(vert);
        if instance["combos"]["PRELIGHTING"] == 1 {
            vert = turning(&vert);
        }
        if vert.contains("gl_InstanceID") {
            // Each shell of a fur is drawn on its own.
            vert = format!("uniform int we_Instance;\n{}", vert.replace("gl_InstanceID", "we_Instance"));
        }

        let mut combos: HashMap<String, i64> = HashMap::new();
        let mut samplers: HashMap<usize, (Option<String>, Option<String>)> = HashMap::new();
        let mut uniforms: Vec<(String, Vec<f32>)> = Vec::new();
        let mut names: Vec<(String, String)> = Vec::new();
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
            if let Some(k) = a["material"].as_str() {
                names.push((k.to_owned(), name.to_owned()));
            }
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
            // What a pass binds is a buffer, whatever its name begins with.
            let buffer = bound.is_some();
            let name = bound.or(explicit).or_else(|| samplers.get(&i).and_then(|s| s.0.clone()));
            let another = name.as_deref().and_then(composite).filter(|id| *id != own && own >= 0);
            let input = match name {
                _ if another.is_some() => Input::Layer(another.unwrap_or(own)),
                None if i == 0 => Input::Previous,
                None => Input::Fixed(self.white),
                Some(n) if n == "previous" || n == "prev" || n.starts_with("_rt_imageLayerComposite") || n == "_rt_FullFrameBuffer" => {
                    Input::Previous
                }
                Some(n) if buffer || n.starts_with("_rt_") => Input::Buffer(n),
                Some(n) => Input::Fixed(self.texture(&n)),
            };
            let chosen_by_user = [instance, material].into_iter().find_map(|v| v["usertextures"].get(i).filter(|e| !e.is_null()));
            inputs.push(chosen_by_user.and_then(|e| self.user_texture(e, &input)).unwrap_or(input));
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
        // The lamps are for the surface alone.
        let lamps = if !combos.contains_key(LIT) {
            String::new()
        } else {
            let own = if frag.contains("vec3 ComputePBRLightShadow(") { "" } else { "#define WALLKILN_OWN\n" };
            [light::SHADOWS, own, light::LIGHTING].concat()
        };
        // What is less than half opaque is not there, unless a pixel has several samples to leave out.
        let frag = if combos.get("NATIVEBLENDPREP") == Some(&2) {
            let least =
                |f: &str, alpha: &str| f.replace(&format!("if ({alpha} < 0.5) discard;"), &format!("if ({alpha} < we_least) discard;"));
            format!("uniform float we_least;\n{}", least(&least(&frag, "alpha"), "gl_FragColor.a"))
        } else {
            frag
        };
        let program = self.gpu.program(&format!("{head}{vert}"), &format!("{head}{lamps}{frag}")).or_else(|strict| {
            let lamps = |src: &str| if src.contains("gl_FragColor") { lamps.clone() } else { String::new() };
            let lenient = |src: &str| format!("{head}{}{LENIENT}{}", lamps(src), arguments_converted(&samplers_first(&converted(src))));
            let (vert, frag) = varyings_agreed(&vert, &frag);
            let (vert, frag) = narrow_varyings(&vert, &frag);
            let frag = varyings_owned(&frag);
            self.gpu.program(&lenient(&vert), &lenient(&frag)).or_else(|e| {
                log::debug!("in the lenient form: {e:#}");
                let typed = |src: &str| crate::cast::strict(&format!("{head}{}{}", lamps(src), samplers_first(src)));
                let made = typed(&vert).and_then(|v| Ok((v, typed(&frag)?))).and_then(|(v, f)| self.gpu.program(&v, &f));
                made.map_err(|e| {
                    log::debug!("with its types worked out: {e:#}");
                    strict
                })
            })
        })?;
        Ok(Pass { program, inputs, target: None, uniforms, names, combos, moves_corners, placed, blend: Blend::Replace, unseen: false })
    }

    /// The pass that lights a picture, and whether it reflects the last picture.
    /// `flat`: it is seen from straight in front, wherever it is.
    fn shine(&mut self, material: &Value, instance: &Value, flat: bool) -> Result<(Pass, bool)> {
        let mut instance = instance.clone();
        let named = |i: usize| [&instance, material].into_iter().find_map(|v| v["textures"][i].as_str()).map(str::to_owned);
        let (normal, mask) = (named(1), named(2));
        let mut combos = serde_json::json!({
            LIT: 1,
            // Drawn into a picture of its own, where its texture has it, and not where it is in the scene.
            "PRELIGHTING": 1,
            "PRELIGHTINGSHEETUV": 1,
            // The colour comes as one value.
            "VERSION": 2,
            "SCENE_ORTHO": flat as i64,
            "HDR": self.gpu.hdr.get() as i64,
            // Done elsewhere.
            "BLENDMODE": 0,
            "SPRITESHEET": 0,
            "SKINNING": 0,
        });
        light::KINDS.iter().zip(self.kinds).for_each(|(k, count)| combos[k.1] = count.into());
        // The mask itself says what is in it.
        let channels = mask.and_then(|m| self.files.get(&format!("materials/{m}.tex"))).map_or(0, |d| tex::channels(&d));
        for (i, name) in ["METALLIC_MAP", "ROUGHNESS_MAP", "REFLECTION_MAP", "EMISSIVE_MAP"].into_iter().enumerate() {
            if channels >> i & 1 == 1 {
                combos[name] = 1.into();
            }
        }
        if let (Some(all), Some(given)) = (combos.as_object_mut(), instance["combos"].as_object()) {
            given.iter().for_each(|(k, v)| {
                all.entry(k.to_uppercase()).or_insert_with(|| v.clone());
            });
        }
        instance["combos"] = combos;
        let mut pass = self.pass(material, &instance, &[], -1)?;
        if let (Some(name), Some(input)) = (normal, pass.inputs.get_mut(1)) {
            if let Some(t) = self.bumps(&name) {
                *input = Input::Fixed(t);
            }
        }
        let reflects = pass.combos.get("REFLECTION").is_some_and(|r| *r != 0) && pass.inputs.len() > 3;
        Ok((pass, reflects))
    }

    /// A normal map of two channels with them in red and green, where the shaders of pictures look for them.
    fn bumps(&mut self, name: &str) -> Option<Tex> {
        let key = format!("{name}#bumps");
        if let Some(t) = self.textures.get(&key) {
            return Some(*t);
        }
        let data = self.files.get(&format!("materials/{name}.tex"))?;
        if data.get(18..22) != Some(&8u32.to_le_bytes()) {
            return None;
        }
        let mut img = tex::decode_tex_bytes(&data).ok()?.to_rgba8();
        img.pixels_mut().for_each(|p| p.0 = [p[0], p[3], 0, 255]);
        let t = self.gpu.texture(img.width(), img.height(), Some(img.as_raw()), true).ok()?;
        self.textures.insert(key, t);
        Some(t)
    }

    /// A mesh of a model, ready to draw with its material.
    fn piece(&mut self, mesh: &model::Mesh, skin: usize, shape: usize) -> Result<Piece> {
        let name = mesh.skins.get(skin).unwrap_or(&mesh.material);
        let material = if name.is_empty() {
            serde_json::json!({"passes": [{"shader": "generic4", "combos": {"LIGHTING": 1, "FOG": 0}, "textures": ["util/white"]}]})
        } else {
            self.files.json(name).with_context(|| format!("missing {name}"))?
        };
        let def = &material["passes"][0];
        let mut combos = serde_json::json!({LIT: 1});
        if mesh.layout.color.is_some() {
            combos["VERTEXCOLOR"] = 1.into();
        }
        if def["combos"]["FOG"] != 0 {
            FOGS.iter().zip(self.fogs).filter(|f| f.1).for_each(|f| combos[f.0.define] = 1.into());
        }
        let shader = def["shader"].as_str().and_then(|s| self.files.get(&format!("shaders/{s}.frag"))).unwrap_or_default();
        let shader = String::from_utf8_lossy(&shader);
        if shader.contains("common_pbr_legacy.h") {
            light::KINDS.iter().zip(self.kinds).for_each(|(k, count)| combos[k.1] = count.into());
        }
        // Shaders may ask how the numbers of a texture are kept.
        let asked = shader.lines().filter_map(|line| {
            let at: usize = line.trim_start().strip_prefix("uniform sampler2D g_Texture")?.split(';').next()?.parse().ok()?;
            let a = annotation(line).filter(|a| a["formatcombo"] == true)?;
            let name = def["textures"][at].as_str().or(a["default"].as_str())?.to_owned();
            Some((at, name))
        });
        let asked: Vec<(usize, String)> = asked.collect();
        let mut two = Vec::new();
        for (at, name) in asked {
            let Some(format) = self.files.head(&name).and_then(|d| tex::format(&d)) else { continue };
            combos[format!("TEX{at}FORMAT")] = format.into();
            if format == tex::TWO_CHANNELS {
                two.push((at, name));
            }
        }
        let blend = Blend::named(def["blending"].as_str());
        let holes = def["blending"] == "alphatocoverage";
        combos["NATIVEBLENDPREP"] = if holes { 2 } else { blend.prepared() }.into();
        let mut pass = self.pass(def, &serde_json::json!({"combos": combos}), &[], -1)?;
        for (at, name) in two {
            if let (Some(input), Some(t)) = (pass.inputs.get_mut(at), self.bumps(&name)) {
                *input = Input::Fixed(t);
            }
        }
        for (i, name) in def["textures"].as_array().into_iter().flatten().enumerate() {
            if let (Some(name), Some(Input::Fixed(t))) = (name.as_str(), pass.inputs.get(i)) {
                if t.id != self.white.id && self.files.head(name).is_some_and(|d| tex::is_clamped(&d)) {
                    self.gpu.wrap(*t, false);
                }
            }
        }
        let layers: Vec<(usize, i64)> = (def["textures"].as_array().into_iter().flatten().enumerate())
            .filter_map(|(i, t)| Some((i, composite(t.as_str()?)?)))
            .filter(|(i, _)| *i < pass.inputs.len())
            .collect();
        // Models draw straight onto the canvas: there is no picture before them,
        // and buffers such as reflections are not made.
        let reflection = pass.inputs.iter().position(|i| matches!(i, Input::Buffer(n) if n == "_rt_Reflection"));
        // Shaders name it even when they do not read it.
        let far = pass.inputs.iter().position(|i| matches!(i, Input::Buffer(n) if n == "_rt_FullDepthBuffer"));
        let far = far.filter(|_| pass.combos.get("SOFTBLENDING") != Some(&0));
        let textures = pass
            .inputs
            .iter()
            .map(|i| match i {
                Input::Fixed(t) => *t,
                Input::Previous => self.white,
                Input::Buffer(_) | Input::Layer(_) | Input::Cover { .. } => self.black,
            })
            .collect();
        let solid = blend == Blend::Replace;
        let depth = Depth {
            test: def["depthtest"] != "disabled",
            // See-through surfaces never hide what is drawn after them.
            write: solid && def["depthwrite"] != "disabled",
            cull: def["cullmode"] != "nocull",
            mirror: false,
            unseen: def["colorwrite"] == "disabled",
            covers: holes,
        };
        let shells = pass.combos.get("INSTANCECOUNT").map_or(1, |n| (*n).clamp(2, 64) as usize);
        let l = mesh.layout;
        let mut parts = vec![(0, 3, 0)];
        // The second pair follows the first, so shaders can read both as one vec4.
        let uv_size = if l.uv2 == l.uv.map(|u| u + 2) { 4 } else { 2 };
        let optional = [
            (1, uv_size, l.uv),
            (crate::fx::NORMAL, 3, l.normal),
            (crate::fx::TANGENT, 4, l.tangent),
            (crate::fx::UV2, 2, l.uv2),
            (crate::fx::COLOR, 4, l.color),
        ];
        parts.extend(optional.into_iter().filter_map(|(at, n, o)| Some((at, n, o?))));
        let buf = self.gpu.mesh(&mesh.vertices, l.stride, &parts, &mesh.indices)?;
        // See-through things throw shadows only when they are asked to, and then with holes.
        let holes = holes || !solid;
        let casts = if solid { def["castshadow"] != false } else { def["castshadowalphatocoverage"] == true };
        let ball = ball_around(&mesh.vertices, l.stride);
        let material = name.clone();
        Ok(Piece { buf, material, skin: None, shape, pass, textures, reflection, far, layers, blend, depth, shells, casts, holes, ball })
    }

    fn effect(&mut self, object: &Value, index: usize, own: i64, w: u32, h: u32) -> Result<Effect> {
        let file = object["file"].as_str().context("effect without file")?;
        let def = self.files.json(file).with_context(|| format!("missing {file}"))?;
        let mut passes = Vec::new();
        let mut conditional = Vec::new();
        for (i, p) in def["passes"].as_array().context("effect without passes")?.iter().filter(|p| p["material"].is_string()).enumerate() {
            let material = p["material"].as_str().unwrap_or_default();
            let material = self.files.json(material).with_context(|| format!("missing {material}"))?;
            let mut chosen = object["passes"][i].clone();
            if is_lit_effect(&chosen) {
                chosen["combos"][LIT] = 1.into();
            }
            // A binding with `conditions` waits until the combos of all passes are known.
            let mut pass = self.pass(&material["passes"][0], &chosen, &bound(&p["bind"], None), own)?;
            pass.target = p["target"].as_str().map(str::to_owned);
            if p["bind"].as_array().into_iter().flatten().any(|b| !b["conditions"].is_null()) {
                conditional.push((passes.len(), material, chosen, &p["bind"]));
            }
            passes.push(pass);
        }
        // A condition may ask for what another pass was made with.
        let mut combos = HashMap::new();
        for (k, v) in passes.iter().flat_map(|p: &Pass| &p.combos) {
            let had = combos.entry(k.clone()).or_insert(*v);
            if *had == 0 {
                *had = *v;
            }
        }
        for (i, material, chosen, binds) in conditional {
            let mut pass = self.pass(&material["passes"][0], &chosen, &bound(binds, Some(&combos)), own)?;
            pass.target = passes[i].target.take();
            passes[i] = pass;
        }
        let mut buffers = HashMap::new();
        let mut cleared = HashMap::new();
        for f in def["fbos"].as_array().into_iter().flatten().filter(|f| conditions_met(&f["conditions"], &combos)) {
            let name = f["name"].as_str().unwrap_or_default().to_owned();
            let (w, h) = match f["fit"].as_u64() {
                // The longer side gets this size.
                Some(fit) => {
                    let k = fit as f32 / w.max(h).max(1) as f32;
                    ((w as f32 * k).round() as u32, (h as f32 * k).round() as u32)
                }
                None => {
                    let scale = f["scale"].as_u64().unwrap_or(1).max(1) as u32;
                    (w / scale, h / scale)
                }
            };
            // What lasts from frame to frame fades to nothing only with fractions.
            let fine = f["unique"] == true || f["format"].as_str().is_some_and(|f| f.ends_with('f'));
            let target = self.gpu.target_of(w, h, fine)?;
            let clear = numbers(&f["clear"]);
            self.gpu.clear(target, [0, 1, 2, 3].map(|i| clear.get(i).copied().unwrap_or(0.0)));
            cleared.insert(name.clone(), [0, 1, 2, 3].map(|i| clear.get(i).copied().unwrap_or(0.0)));
            buffers.insert(name, target);
        }
        let steps = steps(&def, &combos)?;
        for step in &steps {
            if let Step::Copy(a, b) | Step::Swap(a, b) = step {
                for name in [a, b] {
                    buffers.get(name).with_context(|| format!("effect command with an unknown buffer {name}"))?;
                }
            }
        }
        let visible = plain(&object["visible"]).as_bool().unwrap_or(true);
        let functions = functions(&def, &cleared);
        Ok(Effect { index: Some(index), visible, passes, steps, buffers: RefCell::new(buffers), functions })
    }
}

/// The textures of a pass of an effect that are its buffers: their places and names. Without `combos`
/// those with `conditions` are left out.
fn bound(bind: &Value, combos: Option<&HashMap<String, i64>>) -> Vec<(usize, String)> {
    bind.as_array()
        .into_iter()
        .flatten()
        .filter(|b| combos.map_or(b["conditions"].is_null(), |c| conditions_met(&b["conditions"], c)))
        .filter_map(|b| Some((b["index"].as_u64()? as usize, b["name"].as_str()?.to_owned())))
        .collect()
}

/// `{"clearDye": {"action": "clear", "fbos": [...]}}`; `cleared` has the colour each buffer starts with.
fn functions(def: &Value, cleared: &HashMap<String, [f32; 4]>) -> Functions {
    let named = def["functions"].as_object().into_iter().flatten();
    named
        .filter(|(_, f)| f["action"] == "clear")
        .map(|(name, f)| {
            let buffers = f["fbos"].as_array().into_iter().flatten().filter_map(Value::as_str);
            (name.clone(), buffers.filter_map(|b| Some((b.to_owned(), *cleared.get(b)?))).collect())
        })
        .collect()
}

/// Whether a pass of an effect is to be lit by the lamps of the scene.
fn is_lit_effect(pass: &Value) -> bool {
    plain(&pass["combos"]["LIGHTING"]).as_i64().unwrap_or(0) != 0
}

/// Rays drawn straight into the scene lie between four points, which may be outside of their square. Then a larger one
/// is needed: the object with its points counted in that, and where it is in parts of the first one. That nothing is cut
/// off there is a guess from one frame of Wallpaper Engine.
fn rays_wider(object: &Value) -> Option<(Value, [f32; 4])> {
    let pass = |o: &Value| o["effects"][0]["passes"][0].clone();
    if object["effects"].as_array()?.len() != 1 || pass(object)["combos"]["DIRECTDRAW"] != 1 {
        return None;
    }
    let names = ["point0", "point1", "point2", "point3"];
    let values = pass(object)["constantshadervalues"].clone();
    let points: Option<Vec<[f32; 2]>> = names.iter().map(|n| numbers(&values[*n]).first_chunk::<2>().copied()).collect();
    let points = points?;
    let side = |i: usize, start: f32, most: fn(f32, f32) -> f32| points.iter().fold(start, |a, p| most(a, p[i]));
    let all @ [x0, y0, x1, y1] = [side(0, 0.0, f32::min), side(1, 0.0, f32::min), side(0, 1.0, f32::max), side(1, 1.0, f32::max)];
    if all == [0.0, 0.0, 1.0, 1.0] || all.iter().any(|n| n.abs() > 8.0) {
        return None;
    }
    let mut wider = object.clone();
    for (name, [x, y]) in names.iter().zip(points) {
        let at = format!("{} {}", (x - x0) / (x1 - x0), (y - y0) / (y1 - y0));
        wider["effects"][0]["passes"][0]["constantshadervalues"][*name] = at.into();
    }
    Some((wider, all))
}

/// Where the square that effects are drawn on is, for a layer of this size. Its rows go down, the scene goes up.
fn on_quad(place: &Mat, (w, h): (f32, f32)) -> Mat {
    model::mul(place, &model::scale(w / 2.0, -h / 2.0, 1.0))
}

/// Where places in a picture are, given in parts of its width and height from its top left.
fn by_parts(place: &Mat, (w, h): (f32, f32)) -> Mat {
    model::mul(place, &model::mul(&model::scale(w, -h, 1.0), &model::translate(-0.5, -0.5, 0.0)))
}

/// The layer a texture such as `_rt_imageLayerComposite_12_a` shows.
fn composite(name: &str) -> Option<i64> {
    name.strip_prefix("_rt_imageLayerComposite_")?.split('_').next()?.parse().ok()
}

/// How far the middle of a picture is from its origin, in halves of its size.
fn alignment(a: &str, size: (f32, f32)) -> [f32; 2] {
    let side = |before: &str, after: &str| {
        if a.contains(before) {
            0.5
        } else if a.contains(after) {
            -0.5
        } else {
            0.0
        }
    };
    [side("left", "right") * size.0, side("bottom", "top") * size.1]
}

/// The same for text, which starts or ends at its origin without its padding.
fn text_alignment(w: &Writing, size: (f32, f32)) -> [f32; 2] {
    let side = |align: &str, before: &str, after: &str, size: f32, padding: f32| {
        let shift = size / 2.0 - padding;
        if align == before {
            shift
        } else if align == after {
            -shift
        } else {
            0.0
        }
    };
    [side(&w.halign, "left", "right", size.0, w.room()[0]), side(&w.valign, "bottom", "top", size.1, w.room()[1])]
}

/// Where a layer lands on the canvas, in pixels from the top left.
fn placement(anchor: [f32; 2], t: &Node, size: (f32, f32), k: f32, canvas_h: f32) -> ([f32; 2], [f32; 2]) {
    let (dw, dh) = (size.0 * t.scale_x * k, size.1 * t.scale_y * k);
    let (s, c) = t.angle.sin_cos();
    let (ox, oy) = (anchor[0] * t.scale_x.abs() * k, anchor[1] * t.scale_y.abs() * k);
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

/// Covers the whole target, with (0, 0) of the picture at the bottom left.
const WHOLE: &str = "#version 130
in vec3 a_Position; out vec2 v_uv;
void main() { v_uv = a_Position.xy * 0.5 + 0.5; gl_Position = vec4(a_Position.xy, 0.0, 1.0); }";

/// The glow around the bright parts of a scene (`bloom` in its general settings), made the way
/// Wallpaper Engine makes it without HDR: what is brighter than the threshold is kept at a
/// quarter of the size, blurred both ways at an eighth, and added to the picture.
struct Bloom {
    /// A script may turn it off and on.
    on: bool,
    /// Used in place of the rest in HDR scenes, if the user wants it.
    hdr: Option<HdrBloom>,
    bright: glow::Program,
    blur: glow::Program,
    add: glow::Program,
    quarter: Target,
    eighth: [Target; 2],
    strength: f32,
    threshold: f32,
    tint: [f32; 3],
}

/// The last step of a picture: the colours the user wants.
struct Colours {
    program: glow::Program,
    grade: Grade,
    table: Tex,
    before: Target,
}

impl Colours {
    fn of(gpu: &Gpu, grade: Grade, canvas: Target) -> Result<Self> {
        let side = crate::grade::SIDE;
        let table = match grade.filter {
            Some(f) => gpu.texture(side, side * side, Some(&f.table()), false)?,
            None => gpu.texture(1, 1, Some(&[255; 4]), false)?,
        };
        let program = gpu.program(WHOLE, crate::grade::SHADER)?;
        Ok(Self { program, grade, table, before: gpu.target(canvas.tex.w, canvas.tex.h)? })
    }

    fn draw(&self, gpu: &Gpu, same: glow::Program, canvas: Target) {
        gpu.draw(same, self.before, &[canvas.tex], Blend::Replace);
        gpu.set(self.program, "u_params", &self.grade.params);
        gpu.set(self.program, "u_strength", &[if self.grade.filter.is_some() { self.grade.strength } else { 0.0 }]);
        gpu.draw(self.program, canvas, &[self.before.tex, self.table], Blend::Replace);
    }
}

impl Bloom {
    /// `None` when the scene does not ask for bloom.
    fn of(gpu: &Gpu, general: &Value, canvas: Target) -> Result<Option<Self>> {
        if !asks_for_bloom(general) {
            return Ok(None);
        }
        let (w, h) = (canvas.tex.w, canvas.tex.h);
        let mut bloom = Self {
            on: true,
            hdr: if gpu.hdr.get() { Some(HdrBloom::of(gpu, canvas)?) } else { None },
            bright: gpu.program(
                WHOLE,
                "#version 130
uniform sampler2D g_Texture0; uniform vec2 u_texel, u_glow; uniform vec3 u_tint; in vec2 v_uv;
void main() {
    vec3 c = (texture2D(g_Texture0, v_uv - u_texel).rgb + texture2D(g_Texture0, v_uv + u_texel).rgb
        + texture2D(g_Texture0, v_uv + vec2(-u_texel.x, u_texel.y)).rgb + texture2D(g_Texture0, v_uv + vec2(u_texel.x, -u_texel.y)).rgb) * 0.25;
    c *= clamp(max(c.r, max(c.g, c.b)) - u_glow.y, 0.0, 1.0);
    c = c * 2.0 - dot(c, vec3(0.2989, 0.587, 0.114));
    gl_FragColor = vec4(max(c * u_glow.x * u_tint, vec3(0.0)), 1.0);
}",
            )?,
            // A bell curve over thirteen points, 2.33 points wide.
            blur: gpu.program(
                WHOLE,
                "#version 130
uniform sampler2D g_Texture0; uniform vec2 u_step; in vec2 v_uv;
void main() {
    vec3 sum = vec3(0.0);
    float total = 0.0;
    for (int i = -6; i <= 6; i++) {
        float w = exp(-float(i * i) / 10.9);
        sum += texture2D(g_Texture0, v_uv + u_step * float(i)).rgb * w;
        total += w;
    }
    gl_FragColor = vec4(sum / total, 1.0);
}",
            )?,
            add: gpu.program(WHOLE, "#version 130\nuniform sampler2D g_Texture0; in vec2 v_uv;\nvoid main() { gl_FragColor = vec4(texture2D(g_Texture0, v_uv).rgb, 1.0); }")?,
            quarter: gpu.target(w / 4, h / 4)?,
            eighth: [gpu.target(w / 8, h / 8)?, gpu.target(w / 8, h / 8)?],
            strength: 0.0,
            threshold: 0.0,
            tint: [1.0; 3],
        };
        bloom.tune(general);
        Ok(Some(bloom))
    }

    /// Take the scene's settings as they are now.
    fn tune(&mut self, general: &Value) {
        let number = |name: &str, default: f32| numbers(&general[name]).first().copied().unwrap_or(default);
        self.on = asks_for_bloom(general);
        self.strength = number("bloomstrength", 2.0);
        self.threshold = number("bloomthreshold", 0.65);
        self.tint = vec3(&general["bloomtint"], [1.0; 3]);
        if let Some(hdr) = &mut self.hdr {
            hdr.tune(general);
        }
    }

    /// Add the glow of what is on `canvas` to it.
    fn draw(&self, gpu: &Gpu, canvas: Target) {
        if let Some(hdr) = &self.hdr {
            return hdr.draw(gpu, canvas, self.tint);
        }
        let [a, b] = self.eighth;
        gpu.set(self.bright, "u_texel", &[1.0 / canvas.tex.w as f32, 1.0 / canvas.tex.h as f32]);
        gpu.set(self.bright, "u_glow", &[self.strength, self.threshold]);
        gpu.set(self.bright, "u_tint", &self.tint);
        gpu.draw(self.bright, self.quarter, &[canvas.tex], Blend::Replace);
        gpu.set(self.blur, "u_step", &[1.0 / a.tex.w as f32, 0.0]);
        gpu.draw(self.blur, a, &[self.quarter.tex], Blend::Replace);
        gpu.set(self.blur, "u_step", &[0.0, 1.0 / b.tex.h as f32]);
        gpu.draw(self.blur, b, &[a.tex], Blend::Replace);
        gpu.draw(self.add, canvas, &[b.tex], Blend::Additive);
    }
}

/// Bloom of an HDR scene: what is brighter than the threshold, which may be brighter than white, is
/// halved in size again and again, and every size is added to the one above it on the way back.
struct HdrBloom {
    bright: glow::Program,
    scale: glow::Program,
    /// From half the size of the canvas down.
    sizes: Vec<Target>,
    /// How many of them are used.
    count: usize,
    strength: f32,
    /// Threshold, where its soft edge starts, how wide the edge is and what its square is multiplied by.
    edge: [f32; 4],
    scatter: f32,
}

impl HdrBloom {
    /// How many sizes there are when the scene does not say.
    const SIZES: f32 = 8.0;
    const MOST: usize = 12;
    /// Of a scene's strength. Measured on frames of Wallpaper Engine (Razer Bedroom), not documented: with it the glow is
    /// within a few of 255 levels nearly everywhere.
    const PART: f32 = 0.05;

    fn of(gpu: &Gpu, canvas: Target) -> Result<Self> {
        let mut sizes = Vec::new();
        let (mut w, mut h) = (canvas.tex.w / 2, canvas.tex.h / 2);
        while sizes.len() < Self::MOST && w.min(h) >= 2 {
            sizes.push(gpu.target(w, h)?);
            (w, h) = (w / 2, h / 2);
        }
        // Four points around the middle, `u_off` away from it.
        const FOUR: &str = "#version 130
uniform sampler2D g_Texture0; uniform vec2 u_off; in vec2 v_uv;
vec3 four() {
    return (texture2D(g_Texture0, v_uv - u_off).rgb + texture2D(g_Texture0, v_uv + u_off).rgb
        + texture2D(g_Texture0, v_uv + vec2(-u_off.x, u_off.y)).rgb + texture2D(g_Texture0, v_uv + vec2(u_off.x, -u_off.y)).rgb) * 0.25;
}";
        Ok(Self {
            // A pixel that is not a number would spread over the whole picture.
            bright: gpu.program(
                WHOLE,
                &format!(
                    "{FOUR}
uniform vec4 u_edge; uniform vec3 u_tint;
void main() {{
    vec3 c = max(four(), vec3(0.0));
    if (any(isnan(c)) || any(isinf(c))) c = vec3(0.0);
    float b = max(c.r, max(c.g, c.b));
    float soft = clamp(b - u_edge.y, 0.0, u_edge.z);
    float part = max(soft * soft * u_edge.w, b - u_edge.x) / max(b, 0.00001);
    gl_FragColor = vec4(c * part * u_tint, 1.0);
}}"
                ),
            )?,
            scale: gpu
                .program(WHOLE, &format!("{FOUR}\nuniform float u_part;\nvoid main() {{ gl_FragColor = vec4(four() * u_part, 1.0); }}"))?,
            sizes,
            count: 0,
            strength: 0.0,
            edge: [0.0; 4],
            scatter: 0.0,
        })
    }

    fn tune(&mut self, general: &Value) {
        let number = |name: &str, default: f32| numbers(&general[name]).first().copied().unwrap_or(default);
        self.count = (number("bloomhdriterations", Self::SIZES).clamp(1.0, Self::MOST as f32) as usize).min(self.sizes.len());
        self.strength = number("bloomhdrstrength", 2.0) * Self::PART;
        self.edge = soft_edge(number("bloomhdrthreshold", 1.0), number("bloomhdrfeather", 0.1));
        self.scatter = number("bloomhdrscatter", 1.62);
    }

    fn draw(&self, gpu: &Gpu, canvas: Target, tint: [f32; 3]) {
        let sizes = &self.sizes[..self.count];
        let off = |t: Tex, points: f32| [points / t.w as f32, points / t.h as f32];
        gpu.set(self.bright, "u_off", &off(canvas.tex, 1.0));
        gpu.set(self.bright, "u_edge", &self.edge);
        gpu.set(self.bright, "u_tint", &tint.map(|c| c * self.strength));
        gpu.draw(self.bright, sizes[0], &[canvas.tex], Blend::Replace);
        gpu.set(self.scale, "u_part", &[1.0]);
        for pair in sizes.windows(2) {
            gpu.set(self.scale, "u_off", &off(pair[0].tex, 1.0));
            gpu.draw(self.scale, pair[1], &[pair[0].tex], Blend::Replace);
        }
        gpu.set(self.scale, "u_part", &[self.scatter]);
        for pair in sizes.windows(2).rev() {
            gpu.set(self.scale, "u_off", &off(pair[1].tex, 0.5));
            gpu.draw(self.scale, pair[0], &[pair[1].tex], Blend::Additive);
        }
        gpu.set(self.scale, "u_part", &[1.0]);
        gpu.set(self.scale, "u_off", &off(canvas.tex, 1.0));
        gpu.draw(self.scale, canvas, &[sizes[0].tex], Blend::Additive);
    }
}

/// The curve by which light starts to glow around `threshold`; `feather` is the part of it that is soft.
fn soft_edge(threshold: f32, feather: f32) -> [f32; 4] {
    let knee = threshold * feather;
    [threshold, threshold - knee, 2.0 * knee, 0.25 / (knee + 0.00001)]
}

fn is_hdr(general: &Value) -> bool {
    plain(&general["hdr"]).as_bool() == Some(true)
}

/// Whether scripts or animations sit anywhere in `v`.
/// The values of materials that have scripts or animations, by their files.
fn moving_materials(files: &Files) -> serde_json::Map<String, Value> {
    let named = files.pkg.iter().filter(|(n, d)| {
        let has = |word: &[u8]| d.windows(word.len()).any(|w| w == word);
        n.starts_with("materials/") && n.ends_with(".json") && (has(b"\"script\"") || has(b"\"animation\""))
    });
    named
        .filter_map(|(n, _)| {
            let values = files.json(n)?["passes"][0]["constantshadervalues"].take();
            moves(&values).then(|| (n.clone(), serde_json::json!({"values": values})))
        })
        .collect()
}

fn moves(v: &Value) -> bool {
    crate::script::has_scripts(v) || crate::script::has_animations(v)
}

/// Whether the general settings of a scene ask for bloom. An HDR scene has settings for both kinds:
/// Wallpaper Engine makes the HDR kind only with post-processing on Ultra, and this one otherwise.
fn asks_for_bloom(general: &Value) -> bool {
    plain(&general["bloom"]).as_bool() == Some(true)
}

/// How far in front of a flat scene its fog takes the viewer to be.
const FLAT_EYE: f32 = 2000.0;

/// `place` for a piece of a ribbon, whose ends are turned to meet its neighbours: `u_join` is what a turned width
/// loses and gains at the top end and at the bottom end, nothing for a plain rectangle.
const JOINED: &str = "uniform vec4 u_join;
vec2 joined(vec2 uv) {
    vec2 l = vec2(uv.x - 0.5, 0.5 - uv.y) * u_size, turn = uv.y < 0.5 ? u_join.xy : u_join.zw;
    l = vec2(l.x * (1.0 - turn.x), l.y + l.x * turn.y);
    float c = cos(u_angle), s = sin(u_angle);
    return u_center + vec2(l.x * c - l.y * s, -(l.x * s + l.y * c));
}
";

const PUT: &str = "uniform sampler2D g_Texture0; uniform vec4 u_tint; in vec2 v_uv;\nvoid main() { vec4 c = texture2D(g_Texture0, v_uv) * u_tint; gl_FragColor = wk_ready(vec4(c.rgb, clamp(c.a, 0.0, 1.0))); }";

/// Mixes a layer with what is behind it, by Wallpaper Engine's numbers for
/// the usual blend modes.
const MIX: &str = "#version 130
uniform sampler2D g_Texture0, g_Texture1; uniform vec4 u_tint; uniform vec2 u_canvas; uniform int u_mode; in vec2 v_uv;
float lum(vec3 c) { return dot(c, vec3(0.3, 0.59, 0.11)); }
float sat(vec3 c) { return max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b)); }
vec3 clip(vec3 c) {
    float l = lum(c), n = min(c.r, min(c.g, c.b)), x = max(c.r, max(c.g, c.b));
    if (n < 0.0) c = l + (c - l) * l / max(l - n, 1e-5);
    if (x > 1.0) c = l + (c - l) * (1.0 - l) / max(x - l, 1e-5);
    return c;
}
vec3 with_lum(vec3 c, float l) { return clip(c + (l - lum(c))); }
vec3 with_sat(vec3 c, float s) {
    float n = min(c.r, min(c.g, c.b)), x = max(c.r, max(c.g, c.b));
    return x > n ? (c - n) * s / (x - n) : vec3(0.0);
}
vec3 burn(vec3 a, vec3 b) { return 1.0 - min((1.0 - a) / max(b, vec3(1e-5)), vec3(1.0)); }
vec3 dodge(vec3 a, vec3 b) { return min(a / max(1.0 - b, vec3(1e-5)), vec3(1.0)); }
vec3 overlay(vec3 a, vec3 b) { return mix(2.0 * a * b, 1.0 - 2.0 * (1.0 - a) * (1.0 - b), step(0.5, a)); }
vec3 reflected(vec3 a, vec3 b) { return min(a * a / max(1.0 - b, vec3(1e-5)), vec3(1.0)); }
vec3 vivid(vec3 a, vec3 b) { return mix(burn(a, 2.0 * b), dodge(a, 2.0 * b - 1.0), step(0.5, b)); }
vec3 mixed(vec3 a, vec3 b) {
    if (u_mode == 1 || u_mode == 5) return min(a, b);
    if (u_mode == 2) return a * b;
    if (u_mode == 3) return burn(a, b);
    if (u_mode == 4 || u_mode == 20) return max(a + b - 1.0, vec3(0.0));
    if (u_mode == 6 || u_mode == 10) return max(a, b);
    if (u_mode == 7) return 1.0 - (1.0 - a) * (1.0 - b);
    if (u_mode == 8) return dodge(a, b);
    if (u_mode == 9) return min(a + b, vec3(1.0));
    if (u_mode == 11) return overlay(a, b);
    if (u_mode == 12) return mix(2.0 * a * b + a * a * (1.0 - 2.0 * b), sqrt(a) * (2.0 * b - 1.0) + 2.0 * a * (1.0 - b), step(0.5, b));
    if (u_mode == 13) return overlay(b, a);
    if (u_mode == 14) return vivid(a, b);
    if (u_mode == 15) return clamp(a + 2.0 * b - 1.0, 0.0, 1.0);
    if (u_mode == 16) return mix(min(a, 2.0 * b), max(a, 2.0 * b - 1.0), step(0.5, b));
    if (u_mode == 17) return step(0.5, vivid(a, b));
    if (u_mode == 18) return abs(a - b);
    if (u_mode == 19) return a + b - 2.0 * a * b;
    if (u_mode == 21) return reflected(a, b);
    if (u_mode == 22) return reflected(b, a);
    if (u_mode == 23) return min(a, b) - max(a, b) + 1.0;
    if (u_mode == 24) return (a + b) / 2.0;
    if (u_mode == 25) return 1.0 - abs(1.0 - a - b);
    if (u_mode == 26) return with_lum(with_sat(b, sat(a)), lum(a));
    if (u_mode == 27) return with_lum(with_sat(a, sat(b)), lum(a));
    if (u_mode == 28) return with_lum(b, lum(a));
    if (u_mode == 29) return with_lum(a, lum(b));
    if (u_mode == 30) return lum(a) * b;
    return b;
}
void main() {
    vec4 c = texture2D(g_Texture0, v_uv) * u_tint;
    vec4 under = texture2D(g_Texture1, gl_FragCoord.xy / u_canvas);
    float a = clamp(c.a, 0.0, 1.0);
    vec3 top = clamp(c.rgb, 0.0, 1.0);
    gl_FragColor = vec4(u_mode == 31 ? under.rgb + top * a : mix(under.rgb, mixed(clamp(under.rgb, 0.0, 1.0), top), a), under.a);
}";

/// Places a picture that is made of triangles on a flat canvas.
fn warp() -> String {
    format!("#version 130\nin vec3 a_Position, a_TexCoord; out vec2 v_uv; out float v_gone;\n{PLACE}void main() {{ v_uv = a_TexCoord.xy; v_gone = a_Position.z + a_TexCoord.z; gl_Position = vec4(place(a_Position.xy) / u_canvas * 2.0 - 1.0, 0.0, 1.0); }}")
}

/// The same in a 3D scene.
const SPACE: &str = "#version 130\nin vec3 a_Position, a_TexCoord; out vec2 v_uv; out float v_gone; out vec3 v_at; uniform mat4 u_see, u_world;
void main() { v_uv = a_TexCoord.xy; v_gone = a_TexCoord.z; v_at = (u_world * vec4(a_Position, 1.0)).xyz; gl_Position = u_see * vec4(a_Position, 1.0); }";

/// `PUT` or `MIX` for triangles. What bends along a path may fade at its end, and what bones move with them; parts of the latter
/// may be seen only through a mask.
fn fading(shader: &str) -> String {
    shader.replacen("in vec2 v_uv;", &format!("in vec2 v_uv; in float v_gone; {SEEN}"), 1).replacen(
        "texture2D(g_Texture0, v_uv) * u_tint;",
        "texture2D(g_Texture0, v_uv) * u_tint; if (v_gone > 0.0) c.a *= 1.0 - v_gone; if (u_through.z > 0.0) c.a *= seen();",
        1,
    )
}

/// How much is seen through a mask (`Renderer::cut`).
const SEEN: &str = "uniform sampler2D u_seen; uniform vec3 u_through;
float seen() { float m = texture2D(u_seen, gl_FragCoord.xy * u_through.xy).r; return u_through.z > 1.5 ? 1.0 - m : m; }";

/// Draws a part that others are seen through: red where they are, as `clippingmaskimage4` of Wallpaper Engine does. Where the
/// picture of the mask is black the part hides what is below it.
const MASK: &str = "#version 130
uniform sampler2D g_Texture0, g_Texture1, u_seen; uniform vec3 u_through; in vec2 v_uv; in float v_gone;
void main() {
    float a = clamp(texture2D(g_Texture0, v_uv).a, 0.0, 1.0), mask = texture2D(g_Texture1, v_uv).r;
    a = mix(pow(a, 4.0), a, mask) * (1.0 - v_gone);
    if (u_through.z > 0.0) {
        float m = texture2D(u_seen, gl_FragCoord.xy * u_through.xy).r;
        a *= u_through.z > 1.5 ? 1.0 - m : m;
    }
    gl_FragColor = vec4(mask * a, 0.0, 0.0, a);
}";

/// `PUT` or `MIX` with the fog, which comes last, also over what was mixed with what is behind. Light that is only
/// added gets it before.
fn foggy(shader: &str) -> String {
    shader
        .replacen("void main() {", &format!("in vec3 v_at;{}void main() {{ vec2 thick = wk_thick_at(v_at);", light::FOG), 1)
        .replacen("wk_ready(vec4(c.rgb,", "wk_ready(vec4(wk_fogged(c.rgb, thick),", 1)
        .replacen(
            "u_mode == 31 ? under.rgb + top * a : mix(under.rgb, mixed(clamp(under.rgb, 0.0, 1.0), top), a),",
            "u_mode == 31 ? under.rgb + wk_fogged(top, thick) * a : wk_fogged(mix(under.rgb, mixed(clamp(under.rgb, 0.0, 1.0), top), a), thick),",
            1,
        )
}

struct Renderer {
    gpu: Rc<Gpu>,
    stage: Stage,
    scripts: Option<Scripts>,
    /// Covers of the track that plays and of the one before it.
    covers: [Option<Tex>; 2],
    /// Pictures of GIFs that scripts have set, by layer.
    frame_of: HashMap<i64, usize>,
    mix: glow::Program,
    /// `put` and `mix` for puppets.
    warped: [glow::Program; 2],
    /// The same with the fog of a flat scene, if it has some.
    hazy: Option<[glow::Program; 2]>,
    /// `put` with that fog, for particles.
    misty: Option<glow::Program>,
    /// The same for what bends along a path or stands in a 3D scene.
    spaced: [glow::Program; 2],
    /// A whole picture as triangles, in parts of its width and height.
    square: MeshBuf,
    fps: u32,
    /// The mouse over the picture (0..1 from the top left), eased; the middle without one.
    pointer: Cell<[f32; 2]>,
    /// Where it was a frame before.
    pointer_last: Cell<[f32; 2]>,
    /// A live scene has seen the mouse.
    has_pointer: Cell<bool>,
    /// The user turned the mouse parallax of this scene off (`showing.rs`).
    unmoved: Cell<bool>,
    /// The clock of the scripts of a live scene.
    pace: Option<f32>,
    parallax: Option<Parallax>,
    shake: Option<Shake>,
    /// Seconds after which the shake starts over.
    shake_period: f32,
    /// Where the shake has the camera in this frame.
    swing: Cell<[f32; 2]>,
    /// Seconds the eased mouse takes to catch up with the real one.
    delay: f32,
    items: Vec<Item>,
    /// What is drawn on now: the picture itself, or a room of `gather`.
    canvas: Cell<Target>,
    /// One for every layer inside another that what is fixed to it is drawn into.
    rooms: RefCell<Vec<Target>>,
    /// The layer whose picture is in the room now.
    gathering: Cell<Option<i64>>,
    /// How many layers inside one another are being drawn into.
    within: Cell<u32>,
    background: [f32; 4],
    /// The scene's own settings as they are now.
    general: Value,
    put: glow::Program,
    grab: glow::Program,
    /// Copies a whole picture as it is.
    same: glow::Program,
    /// One colour over everything.
    plain: glow::Program,
    bend: glow::Program,
    standing: Option<Standing>,
    /// Only scenes where parts of a picture cut others have them.
    masks: Option<Masks>,
    /// A copy of the canvas for particles that read what is behind them.
    behind: Target,
    /// Only scenes with 3D models, or with particles in 3D, need one.
    camera: Option<Camera>,
    /// What the camera sees that is a layer and used instead.
    shot: Option<Shot>,
    /// The zoom of the scene's own camera, for flat scenes.
    zoom: f32,
    /// The lights of the scene, for particles.
    lamps: Vec<Lamp>,
    /// Which of them throw a picture and where it lies, and that picture.
    cookies: (Vec<(usize, Mat)>, Option<Tex>),
    /// Shadows, light in the air and dark corners, for scenes with models that need them.
    shades: Option<Shades>,
    /// What costs more: softer shadows, dark corners.
    ultra: bool,
    /// So many samples a pixel once there are models, 0 for one.
    samples: u32,
    /// Objects that follow a path, and how they were turned before.
    followers: Vec<(i64, [f32; 3])>,
    /// The picture of a layer that lamps throw in this frame.
    thrown: Cell<Option<Tex>>,
    /// What was drawn so far, for scenes that are never wiped (`clearenabled`): light and glow would add up in it.
    kept: Option<Target>,
    /// How far everything solid is, for what fades in front of it, and whether that has changed since.
    far: Option<Target>,
    stale: Cell<bool>,
    /// The last picture for those that reflect it, and how many smaller copies it has.
    glass: Option<(Target, u32)>,
    /// The reflected models seen in a mirror at the floor (height 0).
    reflection: Option<Target>,
    bloom: Option<Bloom>,
    colours: Option<Colours>,
    /// What is playing, as `audio::Spectrum` gives it; silence in a video.
    audio: RefCell<Vec<f32>>,
    /// Spatialised sound layers, by their ids.
    sounds: Vec<i64>,
    /// The camera they are heard from, in a scene whose picture needs none.
    ear: Option<Camera>,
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

    /// How far something at `depth` whose place is `from` moves by parallax and the shake, in canvas pixels.
    fn shift(&self, depth: [f32; 2], from: [f32; 2]) -> [f32; 2] {
        let ([x, y], [ax, ay], [sx, sy]) = (self.follow(depth), self.apart(depth, from), self.sway());
        [x + ax + sx, y + ay + sy]
    }

    /// Parallax also moves what is not in the middle of a flat scene away from it, the further the nearer it is, whether or not
    /// there is a mouse: that is how Wallpaper Engine places it. Seen on its frames of 3167262483, and four layers of 3817652306
    /// meet edge to edge only so. That a layer with a parent counts from its own place, and not from its parent's, is a guess.
    fn apart(&self, depth: [f32; 2], from: [f32; 2]) -> [f32; 2] {
        let Some(p) = self.parallax.filter(|_| self.is_flat()) else { return [0.0; 2] };
        let (w, h) = (self.canvas.get().tex.w as f32, self.canvas.get().tex.h as f32);
        let at = self.shot().map_or([0.0; 2], |s| [s.eye[0] * self.stage.k, -s.eye[1] * self.stage.k]);
        apart(p.amount, depth, [from[0] - w / 2.0 - at[0], from[1] - h / 2.0 - at[1]])
    }

    /// What a camera that is a layer sees. Scripts tell it from where things are for them, and do not know how what it hangs on
    /// goes along a path.
    fn shot(&self) -> Option<Shot> {
        let mut s = self.shot.clone()?;
        let Some((id, was)) = s.hung.take() else { return Some(s) };
        let Some(o) = self.stage.objects.get(&id) else { return Some(s) };
        let moved = model::mul(&place_of(&self.stage.objects, o), &model::inverse(&was));
        s.eye = model::put(&moved, s.eye);
        s.center = model::put(&moved, s.center);
        s.up = model::normalize(turned_by(&moved, s.up));
        Some(s)
    }

    /// How far the shake moves everything in a flat scene, in canvas pixels.
    fn sway(&self) -> [f32; 2] {
        if self.camera.as_ref().is_some_and(|c| c.path.is_some()) {
            return [0.0; 2];
        }
        let [x, y] = self.swing.get();
        let k = Shake::FLAT * self.canvas.get().tex.h as f32;
        [-x * k, y * k]
    }

    /// How far something at `depth` moves with the mouse, in canvas pixels.
    fn follow(&self, depth: [f32; 2]) -> [f32; 2] {
        let Some(p) = self.parallax.filter(|_| self.has_pointer.get() && !self.unmoved.get()) else { return [0.0; 2] };
        let [mx, my] = self.pointer.get();
        let k = p.amount * p.influence;
        [(0.5 - mx) * self.canvas.get().tex.w as f32 * k * depth[0], (0.5 - my) * self.canvas.get().tex.h as f32 * k * depth[1]]
    }

    /// Ease the mouse towards `to` (`None`: not known) over `dt` seconds.
    fn set_pointer(&self, to: Option<[f32; 2]>, dt: f32) {
        self.pointer_last.set(self.pointer.get());
        let Some(to) = to else { return };
        if !self.has_pointer.get() {
            self.has_pointer.set(true);
            self.pointer_last.set(to);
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
        self.gpu.set(program, "g_PointerPositionLast", &self.pointer_last.get());
        let influence = if self.unmoved.get() { 0.0 } else { influence };
        self.gpu.set(program, "g_ParallaxPosition", &[0.5 + (mx - 0.5) * influence, 0.5 + (0.5 - my) * influence]);
    }

    fn place(&self, program: glow::Program, l: &Layer) {
        // What covers the canvas would show its edges.
        let s = if l.full { self.follow(l.depth) } else { self.shift(l.depth, l.from) };
        let (mut center, mut size, mut angle) = ([l.center[0] + s[0], l.center[1] + s[1]], l.size, l.angle);
        if let Some(w) = self.window().filter(|_| !l.full) {
            (center, size, angle) = (w.put(center), size.map(|n| n * w.zoom), angle + w.turn);
        }
        self.gpu.set(program, "u_center", &center);
        self.gpu.set(program, "u_size", &size);
        self.gpu.set(program, "u_angle", &[angle]);
        self.gpu.set(program, "u_canvas", &[self.canvas.get().tex.w as f32, self.canvas.get().tex.h as f32]);
    }

    /// Tell a program of the fog, or that there is none.
    fn fog(&self, program: glow::Program, on: bool) {
        for (fog, name) in FOGS.iter().zip(["Distance", "Height"]) {
            let (color, numbers) = fog.numbers(&self.general);
            self.gpu.set(program, &format!("g_Fog{name}Color"), &color);
            self.gpu.set(program, &format!("g_Fog{name}Params"), if on { &numbers } else { &[0.0, 1.0, 0.0, 0.0] });
        }
    }

    /// Where in a flat scene something at a place on the canvas is, when it is as `far` to the front.
    fn scene_of_canvas(&self, far: f32) -> Mat {
        let (k, ch, window) = (self.stage.k, self.stage.ch, self.window());
        let place = |p: [f32; 2]| {
            let [x, y] = window.map_or(p, |w| w.back(p));
            [x / k, ch - y / k]
        };
        const STEP: f32 = 1000.0;
        let ([ox, oy], a, b) = (place([0.0; 2]), place([STEP, 0.0]), place([0.0, STEP]));
        let way = |[x, y]: [f32; 2]| [(x - ox) / STEP, (y - oy) / STEP];
        let ([ax, ay], [bx, by]) = (way(a), way(b));
        [ax, ay, 0.0, 0.0, bx, by, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, ox, oy, far, 1.0]
    }

    /// Keep the canvas as it is now, for what is mixed with it.
    fn copy_behind(&self) {
        let canvas = [self.canvas.get().tex.w as f32, self.canvas.get().tex.h as f32];
        let gpu = &self.gpu;
        gpu.set(self.put, "u_canvas", &canvas);
        gpu.set(self.put, "u_center", &[canvas[0] / 2.0, canvas[1] / 2.0]);
        gpu.set(self.put, "u_size", &canvas);
        gpu.set(self.put, "u_angle", &[0.0]);
        gpu.set(self.put, "u_uv", &[0.0, 1.0]);
        gpu.set(self.put, "u_tint", &[1.0; 4]);
        self.meets(self.put, Meets::USUAL);
        gpu.draw(self.put, self.behind, &[self.canvas.get().tex], Blend::Replace);
    }

    /// Tell one of our own programs of the holes of what it draws and what its way of blending asks for.
    fn meets(&self, program: glow::Program, look: Meets) {
        self.gpu.set(program, "u_cut", &[look.cut]);
        self.gpu.set(program, "u_prep", &[look.blend.prepared() as f32]);
    }

    /// Whether the scene is drawn in pixels, where particles have a place among lamps and models.
    fn is_flat(&self) -> bool {
        self.stage.scene.canvas_width > 0 && self.stage.scene.canvas_height > 0
    }

    /// How a flat scene is looked at; `None` when it is seen just as it is.
    fn window(&self) -> Option<Window> {
        if !self.is_flat() {
            return None;
        }
        let (at, zoom, turn) = match &self.shot() {
            Some(s) => ([s.eye[0] * self.stage.k, -s.eye[1] * self.stage.k], s.zoom, s.up[0].atan2(s.up[1])),
            None => ([0.0; 2], self.zoom, 0.0),
        };
        let middle = [self.canvas.get().tex.w as f32 / 2.0, self.canvas.get().tex.h as f32 / 2.0];
        (at != [0.0; 2] || zoom != 1.0 || turn != 0.0).then_some(Window { middle, at, zoom, turn })
    }

    /// The light on something at a place on the canvas that looks at the viewer.
    fn shine(&self, [x, y]: [f32; 2], ambient: bool) -> [f32; 3] {
        let at = [x / self.stage.k, self.stage.ch - y / self.stage.k, 0.0];
        let mut sum = if ambient { vec3(&self.general["ambientcolor"], [0.3; 3]) } else { [0.0; 3] };
        for lamp in &self.lamps {
            // Without a picture of its bumps a particle is lit from both sides.
            let light = lamp.on_flat(at);
            sum = std::array::from_fn(|i| sum[i] + light[i]);
        }
        sum
    }

    /// Tell a particle system of the picture it comes out of and the models in its way.
    fn surround(&self, c: &Cloud, time: f32, done: &mut HashMap<i64, Tex>) {
        let (pictured, solid) = c.system.needs();
        let pathed = c.system.needs_path();
        if let Some(world) = c.world {
            let back = model::inverse(&world);
            if solid {
                self.strike(c, world, |p| model::put(&back, p));
            }
            if pathed {
                let objects = &self.stage.objects;
                let path = c.hits.iter().find_map(|id| Some((place_of(objects, objects.get(id)?), curve_of(objects, *id)?)));
                let front = path.as_ref().map_or([0.0, 0.0, 1.0], |(m, _)| turned_by(&back, [m[8], m[9], m[10]]));
                c.system.set_path(path.and_then(|(_, p)| p.map(|p| model::put(&back, p))), front);
            }
            if pictured {
                self.look_for_spots(c, time, done, |l| {
                    let place = model::mul(&back, &by_parts(&l.world?, l.own));
                    Some([model::put(&place, [0.0; 3]), turned_by(&place, [1.0, 0.0, 0.0]), turned_by(&place, [0.0, 1.0, 0.0])])
                });
            }
            return;
        }
        if !pictured && !solid && !pathed || !self.is_flat() {
            return;
        }
        let (sin, cos) = c.angle.sin_cos();
        let unit = |x: f32, scale: f32| x / if scale.abs() < 1e-6 { 1e-6 } else { scale };
        // A way on the canvas in the system's own units.
        let way = |dx: f32, dy: f32| [unit(dx * cos - dy * sin, c.scale[0]), unit(-dx * sin - dy * cos, c.scale[1])];
        if pathed {
            let curve = c.hits.iter().find_map(|id| curve_of(&self.stage.objects, *id));
            let k = self.stage.k;
            let own = |[x, y, z]: [f32; 3]| {
                let [x, y] = way(x * k - c.origin[0], (self.stage.ch - y) * k - c.origin[1]);
                [x, y, unit(z * k, c.scale[0].abs())]
            };
            c.system.set_path(curve.and_then(|p| p.map(own)), [0.0, 0.0, 1.0]);
        }
        if pictured {
            self.look_for_spots(c, time, done, |l| {
                let (s, co) = l.angle.sin_cos();
                let (w, h) = (l.size[0], l.size[1]);
                // Its edges on the canvas, whose rows go down.
                let (across, down) = ([w * co, -w * s], [h * s, h * co]);
                let corner = [0, 1].map(|i| l.center[i] - (across[i] + down[i]) / 2.0 - c.origin[i]);
                Some([corner, across, down].map(|[x, y]| way(x, y)).map(|[x, y]| [x, y, 0.0]))
            });
        }
        if solid {
            let k = self.stage.k;
            let stand = std::array::from_fn(|i| [c.origin[0], c.origin[1], c.scale[0], c.scale[1], c.angle].get(i).copied().unwrap_or(0.0));
            self.strike(c, stand, |[x, y, z]| {
                let [x, y] = way(x * k - c.origin[0], (self.stage.ch - y) * k - c.origin[1]);
                [x, y, unit(z * k, c.scale[0].abs())]
            });
        }
    }

    /// See where the picture that particles come out of has something. `lies`: where it is in the system's own units.
    fn look_for_spots(&self, c: &Cloud, time: f32, done: &mut HashMap<i64, Tex>, lies: impl Fn(&Layer) -> Option<[[f32; 3]; 3]>) {
        // Texts change; other pictures are looked at once.
        let old = |l: &&Layer| c.looked.get().is_none_or(|t| l.text.is_some() && !(0.0..1.0).contains(&(time - t)));
        let Some(l) = c.source.and_then(|id| self.layer(id)).filter(old) else { return };
        let Some(lies) = lies(l) else { return };
        if let Some(spots) = self.picture(l, time, done, 0).and_then(|t| self.spots(t)) {
            let [r, g, b, _] = l.tint;
            c.system.set_spots(Spots::new(&spots.0, spots.1 as usize, spots.2 as usize, lies, [r, g, b]));
            c.looked.set(Some(time));
        }
    }

    /// Put the models that particles hit in their way. `stands`: where the system is; `own`: from
    /// the scene to the system's own units.
    fn strike(&self, c: &Cloud, stands: Mat, own: impl Fn([f32; 3]) -> [f32; 3]) {
        let models = || {
            self.items
                .iter()
                .filter_map(|i| if let Item::Model(m) = i { Some(m) } else { None })
                .filter(|m| !m.hidden && c.hits.contains(&m.id))
        };
        let mut stand: Vec<Mat> = models().map(|m| m.world).collect();
        stand.push(stands);
        if *c.stood.borrow() == stand {
            return;
        }
        let place = |m: &Mat, p: [f32; 3]| own(model::put(m, p));
        let all = models().flat_map(|m| m.shell.iter().map(move |t| (m, t))).map(|(m, (corners, front))| {
            let from = place(&m.world, corners[0]);
            let tip = place(&m.world, std::array::from_fn(|i| corners[0][i] + front[i]));
            (corners.map(|p| place(&m.world, p)), std::array::from_fn(|i| tip[i] - from[i]))
        });
        let mut shell = Shell::new(all);
        if c.world.is_some() {
            // A 3D scene may be small.
            shell.gap = (shell.reach() * 1e-4).min(shell.gap);
        }
        c.system.set_shell(Rc::new(shell));
        *c.stood.borrow_mut() = stand;
    }

    /// A picture made small enough to look for its points: they, its width and its height.
    fn spots(&self, picture: Tex) -> Option<(Vec<u8>, u32, u32)> {
        let less = (512.0 / picture.w.max(picture.h) as f32).min(1.0);
        let (w, h) = (((picture.w as f32 * less) as u32).max(1), ((picture.h as f32 * less) as u32).max(1));
        let small = self.gpu.target_of(w, h, false).inspect_err(|e| log::warn!("particles cannot see their picture: {e:#}")).ok()?;
        self.gpu.clear(small, [0.0; 4]);
        self.gpu.draw(self.same, small, &[picture], Blend::Replace);
        let mut rgba = vec![0; (w * h * 4) as usize];
        self.gpu.read(small, &mut rgba);
        self.gpu.forget_target(small);
        Some((rgba, w, h))
    }

    fn cloud(&self, c: &Cloud, time: f32, sprites: &mut Vec<Sprite>) {
        c.system.set_audio(&self.audio.borrow());
        // A video is rendered once: its time of day stays at noon, as for the shaders.
        let day = if self.stage.live { part_of_day() } else { 0.5 };
        if let Some(world) = &c.world {
            c.system.set_place(None, c.age(time), day);
            self.cloud_in_depth(c, world, time, sprites);
            return;
        }
        let gpu = &self.gpu;
        let (sin, cos) = c.angle.sin_cos();
        let s = self.shift(c.depth, c.from);
        let origin = [c.origin[0] + s[0], c.origin[1] + s[1]];
        let window = self.window();
        // The mouse in the system's own units: the inverse of the placing below.
        let mouse = self.has_pointer.get().then(|| {
            let [mx, my] = self.pointer.get();
            let at = [mx * self.canvas.get().tex.w as f32, my * self.canvas.get().tex.h as f32];
            let [mx, my] = window.map_or(at, |w| w.back(at));
            let (dx, dy) = (mx - origin[0], origin[1] - my);
            let (x, y) = (dx * cos + dy * sin, -dx * sin + dy * cos);
            [x / c.scale[0].abs().max(1e-6) * c.scale[0].signum(), y / c.scale[1].abs().max(1e-6) * c.scale[1].signum(), 0.0]
        });
        c.system.set_mouse(mouse);
        let (k, high) = (self.stage.k.max(1e-6), self.stage.ch);
        let stands = self.stage.objects.get(&c.id).map_or([0.0; 3], |o| vec3(&o["origin"], [0.0; 3]));
        let place = Place {
            at: [origin[0] / k, high - origin[1] / k],
            angle: c.angle,
            scale: c.scale.map(|s| s / k),
            camera: [self.stage.cw / 2.0, high / 2.0, FLAT_EYE],
            origin: stands,
        };
        c.system.set_place(Some(place), c.age(time), day);
        // The edges of the scene in those units; around them when the system is turned.
        let corners = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]].map(|[u, v]| {
            let (dx, dy) = (u * self.canvas.get().tex.w as f32 - c.origin[0], c.origin[1] - v * self.canvas.get().tex.h as f32);
            let unit = |x: f32, scale: f32| x / if scale.abs() < 1e-6 { 1e-6 } else { scale };
            [unit(dx * cos + dy * sin, c.scale[0]), unit(-dx * sin + dy * cos, c.scale[1])]
        });
        let edge = |i: usize, pick: fn(f32, f32) -> f32| corners.iter().map(|c| c[i]).reduce(pick).unwrap_or(0.0);
        c.system.set_bounds([edge(0, f32::min), edge(1, f32::min), edge(0, f32::max), edge(1, f32::max)]);
        c.system.sprites(c.age(time), sprites);
        let canvas = [self.canvas.get().tex.w as f32, self.canvas.get().tex.h as f32];
        let flat = self.is_flat();
        // Particles of a flat scene that leave its plane are seen from this far, in canvas pixels.
        let fov = numbers(&self.general["perspectiveoverridefov"]).first().copied().filter(|f| *f > 0.0).unwrap_or(95.0);
        let away = high / 2.0 / (fov.clamp(1.0, 170.0).to_radians() / 2.0).tan() * k;
        // Plain particles first; those that bend the picture see them.
        for bending in [false, true] {
            if !sprites.iter().any(|p| c.styles.get(p.picture).is_some_and(|l| l.refract.is_some() == bending)) {
                continue;
            }
            let program = if bending {
                self.copy_behind();
                self.bend
            } else {
                self.put
            };
            gpu.set(program, "u_canvas", &canvas);
            let misty = self.misty.filter(|_| !bending && flat);
            if let Some(misty) = misty {
                gpu.set(misty, "u_canvas", &canvas);
                gpu.set(misty, "u_scene", &self.scene_of_canvas(0.0));
                gpu.set(misty, "u_eye", &[self.stage.cw / 2.0, high / 2.0, FLAT_EYE]);
                self.fog(misty, true);
            }
            for p in sprites.iter() {
                let Some(style) = c.styles.get(p.picture).filter(|l| l.refract.is_some() == bending) else { continue };
                let mut textures = vec![style.sheet.get(p.frame).copied().unwrap_or(style.texture)];
                if let Some(r) = &style.refract {
                    textures.extend([r.normal, self.behind.tex]);
                    gpu.set(program, "u_amount", &[r.amount]);
                    gpu.set(program, "u_two_channel", &[r.two_channel as u8 as f32]);
                }
                let (x, y) = (p.pos[0] * c.scale[0], p.pos[1] * c.scale[1]);
                let mut center = [origin[0] + x * cos - y * sin, origin[1] - (x * sin + y * cos)];
                // Only systems with `flags` bit 4 leave the plane of a flat scene.
                let mut near = 1.0;
                if flat && p.pos[2] != 0.0 {
                    let far = away - p.pos[2] * k;
                    if far < away * 0.01 {
                        continue;
                    }
                    near = away / far;
                    center = std::array::from_fn(|i| canvas[i] / 2.0 + (center[i] - canvas[i] / 2.0) * near);
                }
                let program = misty.filter(|_| style.fog).unwrap_or(program);
                gpu.set(program, "u_center", &window.map_or(center, |w| w.put(center)));
                // The object's scale acts after the particle's turn: a turned quad
                // under an uneven scale is squashed, not just resized. The quad
                // keeps its width along the turned side and its area (no shear).
                let (sx, sy) = (c.scale[0].abs(), c.scale[1].abs());
                let (s, co) = p.angle.sin_cos();
                let along = [sx * p.size[0] * co, sy * p.size[0] * s];
                let across = [-sx * p.size[1] * s, sy * p.size[1] * co];
                let width = along[0].hypot(along[1]).max(1e-6);
                let height = (along[0] * across[1] - along[1] * across[0]).abs() / width;
                let (zoom, turn) = window.map_or((1.0, 0.0), |w| (w.zoom, w.turn));
                gpu.set(program, "u_size", &[width * zoom * near, height * zoom * near]);
                let [top, top_side, bottom, bottom_side] = p.bend;
                gpu.set(program, "u_join", &[1.0 - top, top_side, 1.0 - bottom, bottom_side]);
                gpu.set(program, "u_angle", &[along[1].atan2(along[0]) + c.angle + turn]);
                gpu.set(program, "u_uv", &p.v);
                let [r, g, b, a] = p.color;
                let [r, g, b] = match style.lit {
                    Some(ambient) if flat => {
                        let light = self.shine(center, ambient);
                        [r * light[0], g * light[1], b * light[2]]
                    }
                    _ => [r, g, b],
                };
                let o = style.overbright;
                gpu.set(program, "u_tint", &[r * o, g * o, b * o, a * style.keeps]);
                self.meets(program, style.look);
                gpu.draw(program, self.canvas.get(), &textures, style.look.blend);
            }
            // Layers are drawn with the same program.
            gpu.set(program, "u_join", &[0.0; 4]);
        }
    }

    /// The same in a 3D scene: particles stand in the world and look at the viewer.
    fn cloud_in_depth(&self, c: &Cloud, world: &Mat, time: f32, sprites: &mut Vec<Sprite>) {
        let (Some(standing), Some(cam)) = (&self.standing, &self.camera) else { return };
        let (gpu, program) = (&self.gpu, standing.program);
        let Sight { view, proj, eye, right: see_right, up: see_up } = self.sight(cam, false, time);
        let see = model::mul(&proj, &view);
        let mouse = self.has_pointer.get().then(|| under_mouse(&see, world, self.pointer.get()));
        c.system.set_mouse(mouse.filter(|m| m.iter().all(|x| x.is_finite())));
        c.system.sprites(c.age(time), sprites);
        gpu.set(program, "u_see", &see);
        gpu.set(program, "u_eye", &eye);
        gpu.set(program, "u_canvas", &[self.canvas.get().tex.w as f32, self.canvas.get().tex.h as f32]);
        gpu.set(program, "g_LightAmbientColor", &cam.ambient);
        if c.styles.iter().any(|s| s.lit.is_some()) {
            self.tell_lamps(program, &self.lamps_at(None, eye));
        }
        let fogs = FOGS.map(|f| f.numbers(&self.general));
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let wide = [0, 4].map(|i| dot([world[i], world[i + 1], world[i + 2]], [world[i], world[i + 1], world[i + 2]]).sqrt());
        // Plain particles first; those that bend the picture see them.
        for bending in [false, true] {
            if !sprites.iter().any(|p| c.styles.get(p.picture).is_some_and(|l| l.refract.is_some() == bending)) {
                continue;
            }
            if bending {
                self.copy_behind();
            }
            for (i, style) in c.styles.iter().enumerate().filter(|s| s.1.refract.is_some() == bending) {
                for ((color, numbers), name) in fogs.iter().zip(["Distance", "Height"]) {
                    gpu.set(program, &format!("g_Fog{name}Color"), color);
                    gpu.set(program, &format!("g_Fog{name}Params"), if style.fog { numbers } else { &[0.0, 1.0, 0.0, 0.0] });
                }
                gpu.set(program, "u_lit", &[style.lit.map_or(0.0, |ambient| 1.0 + ambient as u8 as f32)]);
                let [across, upward] = match c.system.facing(i) {
                    Facing::Viewer => [see_right.map(|x| x * wide[0]), see_up.map(|x| x * wide[1])],
                    // Its height goes up as far as the plane allows.
                    Facing::Fixed(front) => {
                        let up = if front[1].abs() > 0.999 { [0.0, 0.0, -front[1].signum()] } else { [0.0, 1.0, 0.0] };
                        let side = model::normalize(crate::swarm::cross(up, front));
                        [side, crate::swarm::cross(front, side)].map(|v| turned_by(world, v))
                    }
                    Facing::Upright(along) => {
                        let up = model::normalize(turned_by(world, along));
                        let side = crate::swarm::cross(up, crate::swarm::cross(see_right, see_up));
                        let side = if dot(side, side) < 1e-9 { see_right } else { model::normalize(side) };
                        [side.map(|x| x * wide[0]), up.map(|x| x * wide[1])]
                    }
                };
                let bends = style.refract.as_ref().map_or([0.0; 3], |r| [1.0, r.amount, r.two_channel as u8 as f32]);
                gpu.set(program, "u_bend", &bends);
                let look = style.look;
                self.meets(program, look);
                gpu.set(program, "u_near", &[if self.far.is_some() { style.soft.unwrap_or(0.0) } else { 0.0 }]);
                if let Some(far) = style.soft.and_then(|_| self.how_far()) {
                    gpu.set(program, "u_line", &straight(&proj));
                    gpu.lend(program, "u_seen", 13, far);
                }
                let mut textures = vec![style.texture];
                textures.extend(style.refract.iter().flat_map(|r| [r.normal, self.behind.tex]));
                let mut corners = Vec::new();
                for p in sprites.iter().filter(|p| p.picture == i) {
                    // Those with another picture come over the ones before them.
                    let own = style.sheet.get(p.frame).copied().unwrap_or(style.texture);
                    if own.id != textures[0].id {
                        standing.show(gpu, self.canvas.get(), &textures, look, &mut corners);
                        textures[0] = own;
                    }
                    let at = model::put(world, p.pos);
                    let [right, up] = match p.along {
                        Some(way) => {
                            // Along its way, and as far as that allows towards the viewer.
                            let end = model::put(world, std::array::from_fn(|i| p.pos[i] + way[i]));
                            let way = model::normalize(std::array::from_fn(|i| end[i] - at[i]));
                            let side = model::normalize(crate::swarm::cross(std::array::from_fn(|i| at[i] - eye[i]), way));
                            [side.map(|x| x * p.size[0] * wide[0]), way.map(|x| x * p.size[1] * wide[1])]
                        }
                        None => {
                            let (s, co) = p.angle.sin_cos();
                            let (w, h) = (p.size[0], p.size[1]);
                            [
                                std::array::from_fn(|i| (across[i] * co + upward[i] * s) * w),
                                std::array::from_fn(|i| (upward[i] * co - across[i] * s) * h),
                            ]
                        }
                    };
                    let turn = if bending {
                        let [r, u] = [model::normalize(right), model::normalize(up)];
                        [dot(r, see_right), dot(r, see_up), dot(u, see_right), dot(u, see_up)]
                    } else {
                        [0.0; 4]
                    };
                    let ([r, g, b, a], o) = (p.color, style.overbright);
                    for [x, y] in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]] {
                        corners.extend(at.into_iter().chain([x, y, p.v[0], p.v[1]]).chain(right).chain(up));
                        corners.extend([r * o, g * o, b * o, a * style.keeps].into_iter().chain(turn));
                    }
                }
                standing.show(gpu, self.canvas.get(), &textures, look, &mut corners);
                if look.hides {
                    self.stale.set(true);
                }
            }
        }
    }

    /// How far everything solid is that was drawn so far, as a picture.
    fn how_far(&self) -> Option<Tex> {
        let far = self.far?;
        if self.stale.replace(false) {
            self.gpu.copy_depth(self.canvas.get(), far);
        }
        Some(far.tex)
    }

    /// Where a model is seen from; a `deep` one in a flat scene has a camera of its own.
    fn sight(&self, cam: &Camera, deep: bool, time: f32) -> Sight {
        let (mut view, mut eye, right, up) = cam.view(time);
        let mut proj = cam.proj;
        let (mut right, mut up) = (right, up);
        if let Some(s) = self.shot().filter(|_| cam.path.is_some()) {
            (view, right, up) = model::look_at(s.eye, s.center, s.up);
            eye = s.eye;
            proj = perspective(&self.general, Some(s.fov), self.canvas.get().tex.w as f32, self.canvas.get().tex.h as f32);
        }
        // How far from the scene the camera stands.
        let mut away = 1.0;
        if deep {
            let (w, h) = (self.stage.cw, self.stage.ch);
            let fov = flat_fov(&self.general);
            away = h / 2.0 / (fov.to_radians() / 2.0).tan();
            proj = upside_down(&model::perspective(fov, w / h, away / 100.0, away + 10000.0));
            eye = [w / 2.0, h / 2.0, away];
            view = model::translate(-eye[0], -eye[1], -eye[2]);
        }
        if self.shake.is_some() {
            let [x, y] = if cam.path.is_some() {
                let [x, y] = self.swing.get();
                eye = [0, 1, 2].map(|i| eye[i] + right[i] * x + up[i] * y);
                [-x, -y]
            } else {
                // From canvas pixels to units of the scene.
                let unit = 2.0 * away / (proj[5].abs() * self.canvas.get().tex.h as f32);
                let [x, y] = self.sway();
                [x * unit, -y * unit]
            };
            view = model::mul(&model::translate(x, y, 0.0), &view);
        }
        if let Some(w) = self.window() {
            // The same in units of the scene, whose y goes up.
            let (k, [x, y]) = (self.stage.k, [self.stage.cw / 2.0, self.stage.ch / 2.0]);
            let turn = model::mul(&model::rotate(0.0, 0.0, w.turn), &model::translate(-x - w.at[0] / k, -y + w.at[1] / k, 0.0));
            view = model::mul(&view, &model::mul(&model::translate(x, y, 0.0), &model::mul(&model::scale(w.zoom, w.zoom, 1.0), &turn)));
        }
        Sight { view, proj, eye, right, up }
    }

    /// Where the scene is seen from.
    fn viewer(&self, time: f32) -> [f32; 3] {
        match self.camera.as_ref().filter(|c| c.path.is_some()) {
            Some(cam) => self.sight(cam, false, time).eye,
            None => [self.stage.cw / 2.0, self.stage.ch / 2.0, FLAT_EYE],
        }
    }

    fn models(&self) -> impl Iterator<Item = &Model> {
        self.items.iter().filter_map(|i| if let Item::Model(m) = i { Some(m) } else { None }).filter(|m| !m.hidden)
    }

    /// The lamps that shaders hear of, when there are more than they have room for: those that reach what stands in a
    /// ball, and of them those nearest to the viewer.
    fn lamps_at(&self, ball: Option<([f32; 3], f32)>, eye: [f32; 3]) -> Vec<usize> {
        light::nearest(&self.lamps, ball, eye)
    }

    /// Tell a shader of some of the lamps and their shadows.
    fn tell_lamps(&self, program: glow::Program, chosen: &[usize]) {
        let gpu = &self.gpu;
        gpu.set(program, "u_lights", &[chosen.len() as f32]);
        let tiles = self.shades.as_ref().map(|s| s.tiles.borrow());
        for (i, which) in chosen.iter().enumerate() {
            let numbers = self.lamps[*which].numbers(tiles.as_ref().and_then(|t| t.1.get(*which).copied().flatten()));
            for (name, four) in ["u_lightAt", "u_lightColor", "u_lightWay", "u_lightCone"].into_iter().zip(numbers) {
                gpu.set(program, &format!("{name}[{i}]"), &four);
            }
        }
        for (i, t) in tiles.iter().flat_map(|t| &t.0).enumerate() {
            gpu.set(program, &format!("u_shade[{i}]"), &t.sees);
            gpu.set(program, &format!("u_grain[{i}]"), &[t.grain]);
        }
        gpu.set(program, "u_soft", &[self.ultra as u8 as f32]);
        let (throwers, picture) = &self.cookies;
        let picture = &self.thrown.get().or(*picture);
        let mut throwers = throwers.iter().filter_map(|(lamp, sees)| Some((chosen.iter().position(|c| c == lamp)?, sees)));
        for i in 0..light::COOKIES {
            let thrower = throwers.next();
            gpu.set(program, &format!("u_cookieLamp[{i}]"), &[thrower.map_or(-1.0, |t| t.0 as f32)]);
            if let Some((_, sees)) = thrower {
                gpu.set(program, &format!("u_cookieSees[{i}]"), sees);
            }
        }
        gpu.lend(program, "u_cookie", 12, picture.unwrap_or(self.stage.loader.white));
        gpu.lend(program, "u_shades", 15, self.shades.as_ref().and_then(|s| s.map).map_or(self.stage.loader.white, |m| m.tex));
    }

    /// Tell a shader of the third generation of the lamps of each kind it was made for.
    fn tell_kinds(&self, program: glow::Program, combos: &HashMap<String, i64>, chosen: &[usize]) {
        for (kind, combo, array) in light::KINDS {
            let mut lamps = chosen.iter().map(|i| &self.lamps[*i]).filter(|l| l.kind == kind && !l.old);
            for i in 0..combos.get(combo).copied().unwrap_or(0) {
                for (part, four) in light::by_kind(kind, lamps.next()) {
                    self.gpu.set(program, &format!("g_{array}_{part}[{i}]"), &four);
                }
            }
        }
    }

    /// Tell a shader of pictures of the second generation of the lamps of its time: it has room for four, three
    /// colours and the last one spread over what is left of them.
    fn tell_bulbs(&self, program: glow::Program) {
        let old: Vec<&Lamp> = self.lamps.iter().filter(|l| l.old).collect();
        for i in 0..4 {
            self.gpu.set(program, &format!("g_LightsPosition[{i}]"), &old.get(i).map_or([0.0, 0.0, 1e6], |l| l.at));
        }
        for (i, four) in light::for_older(&old).iter().enumerate() {
            self.gpu.set(program, &format!("g_LightsColorPremultiplied[{i}]"), four);
        }
    }

    /// Where a layer is in the scene, from its own units; how deep a flat one is, is left out.
    fn in_scene(&self, l: &Layer) -> Mat {
        if let Some(world) = l.world {
            return world;
        }
        let k = self.stage.k;
        let at = model::translate(l.center[0] / k, self.stage.ch - l.center[1] / k, 0.0);
        let scale = model::scale(l.size[0] / k / l.own.0.max(1e-3), l.size[1] / k / l.own.1.max(1e-3), 1.0);
        model::mul(&at, &model::mul(&model::rotate(0.0, 0.0, l.angle), &scale))
    }

    /// The same with its depth.
    fn in_depth(&self, l: &Layer) -> Mat {
        let here = self.in_scene(l);
        if l.world.is_some() {
            return here;
        }
        let deep = self.stage.objects.get(&l.id).map_or(0.0, |o| place_of(&self.stage.objects, o)[14]);
        model::mul(&model::translate(0.0, 0.0, deep), &here)
    }

    /// A ball around a layer, in the scene.
    fn ball_of(&self, l: &Layer) -> ([f32; 3], f32) {
        let (w, h) = l.own;
        ball_in(&self.in_depth(l), ([0.0; 3], w.hypot(h) / 2.0))
    }

    /// The picture of a layer as the lamps of the scene light it, laid out like the picture itself.
    fn lit(&self, l: &Layer, shine: &Shine, picture: Tex, time: f32) -> Tex {
        let (gpu, program) = (&self.gpu, shine.pass.program);
        for (name, value) in &shine.pass.uniforms {
            gpu.set(program, name, value);
        }
        if let Some((_, sizes)) = self.glass {
            // How blurred the roughest surface is: matched on frames of one scene.
            gpu.set(program, "g_Texture3MipMapInfo", &[sizes.saturating_sub(3) as f32]);
        }
        let loader = &self.stage.loader;
        let inputs = shine.pass.inputs.iter().enumerate().map(|(i, input)| match input {
            _ if i == 0 => picture,
            Input::Fixed(t) => *t,
            Input::Buffer(_) => self.glass.map_or(loader.black, |g| g.0.tex),
            _ => loader.black,
        });
        let inputs: Vec<Tex> = inputs.collect();
        for (i, t) in inputs.iter().enumerate() {
            let (w, h) = (t.w as f32, t.h as f32);
            gpu.set(program, &format!("g_Texture{i}Resolution"), &[w, h, w, h]);
        }
        let world = self.in_depth(l);
        let side = |size: f32| if size < 0.0 { -1.0 } else { 1.0 };
        let normals = match &l.world {
            Some(w) => {
                let [x, y, z] = [0, 4, 8].map(|i| model::normalize([w[i], w[i + 1], w[i + 2]]));
                [x[0], x[1], x[2], 0.0, y[0], y[1], y[2], 0.0, z[0], z[1], z[2], 0.0, 0.0, 0.0, 0.0, 1.0]
            }
            None => model::mul(&model::rotate(0.0, 0.0, l.angle), &model::scale(side(l.size[0]), side(l.size[1]), 1.0)),
        };
        gpu.set(program, "we_Normals", &normals);
        gpu.set(program, "g_AltNormalModelMatrix", &normals);
        // Not upside down as for models: these shaders turn it around themselves.
        let (see, eye) = match self.camera.as_ref().filter(|_| l.world.is_some() && !self.is_flat()) {
            Some(cam) => {
                let sight = self.sight(cam, false, time);
                (model::mul(&upside_down(&sight.proj), &sight.view), sight.eye)
            }
            None => {
                let (w, h) = (self.stage.cw, self.stage.ch);
                (model::ortho(0.0, w, 0.0, h, -10000.0, 10000.0), [w / 2.0, h / 2.0, 1000.0])
            }
        };
        gpu.set(program, "g_AltViewProjectionMatrix", &see);
        gpu.set(program, "g_ViewProjectionMatrix", &see);
        // From the places in the picture, which go from 0 to 1, to the whole target.
        gpu.set(program, "g_ModelViewProjectionMatrix", &model::mul(&model::translate(-1.0, -1.0, 0.0), &model::scale(2.0, 2.0, 1.0)));
        let (w, h) = (self.canvas.get().tex.w as f32, self.canvas.get().tex.h as f32);
        gpu.set(program, "g_Screen", &[w, h, w / h]);
        gpu.set(program, "g_EyePosition", &eye);
        gpu.set(program, "g_Time", &[time]);
        gpu.set(program, "g_Color4", &[l.tint[0], l.tint[1], l.tint[2], 1.0]);
        gpu.set(program, "g_LightAmbientColor", &vec3(&self.general["ambientcolor"], [0.3; 3]));
        self.tell_bulbs(program);
        let near = self.lamps_at(Some(self.ball_of(l)), eye);
        self.tell_kinds(program, &shine.pass.combos, &near);
        self.tell_lamps(program, &near);
        gpu.set(program, "u_cornerSize", &[1.0, 1.0, 0.0]);
        gpu.lend(program, "u_corners", 14, loader.white);

        gpu.clear(shine.out, [0.0; 4]);
        let (w, h) = l.own;
        gpu.set(program, "g_AltModelMatrix", &model::mul(&world, &model::scale(w / 2.0, -h / 2.0, 1.0)));
        gpu.draw(program, shine.out, &inputs, Blend::Replace);
        if let Some(p) = &l.puppet {
            // Over the picture at rest, so that the edges of the triangles have something beside them.
            gpu.refill(p.mesh, &p.vertices(l, self.bones_at(time), &self.general));
            gpu.set(program, "g_AltModelMatrix", &by_parts(&world, l.own));
            gpu.draw_mesh(program, shine.out, &inputs, Blend::Replace, p.mesh, Depth::NONE);
        }
        shine.out.tex
    }

    /// Make what the lamps of the scene need, once one of them needs it.
    fn need_shades(&mut self) {
        let lit =
            self.models().flat_map(|m| &m.pieces).any(|p| p.pass.combos.contains_key(LIT) && p.pass.combos.get("LIGHTING") != Some(&0));
        let effects = self.items.iter().filter_map(|i| if let Item::Layer(l) = i { Some(&l.effects) } else { None }).flatten();
        let lit_effects = effects.flat_map(|e| &e.passes).any(|p| p.combos.contains_key(LIT));
        let shines = self.items.iter().filter_map(|i| if let Item::Layer(l) = i { l.shine.as_ref() } else { None });
        let lit_pictures = shines.into_iter().any(|s| s.pass.combos.get("LIGHTING").is_some_and(|l| *l != 0));
        let shadows = light::tiles(&self.lamps, [0.0; 3], None).1.iter().any(Option::is_some);
        if lit_pictures && shadows {
            // A flat scene without models had no need to know where things are.
            self.look_at_models();
        }
        if self.camera.is_none() || !lit && !lit_effects && !lit_pictures && self.lamps.iter().all(|l| l.air.is_none()) {
            return;
        }
        let air = self.lamps.iter().any(|l| l.air.is_some());
        let corners = self.ultra && lit;
        if !shadows && !air && !corners {
            return;
        }
        if let Err(e) = self.make_shades(shadows, air, corners) {
            log::warn!("no room for shadows: {e:#}");
        }
    }

    /// Keep a copy of every picture from now on, once something reflects it.
    fn need_glass(&mut self) {
        let wanted = self.items.iter().any(|i| matches!(i, Item::Layer(l) if l.shine.as_ref().is_some_and(|s| s.reflects)));
        if !wanted || self.glass.is_some() {
            return;
        }
        match self.gpu.target(self.canvas.get().tex.w, self.canvas.get().tex.h) {
            Ok(t) => {
                self.gpu.clear(t, [0.0, 0.0, 0.0, 1.0]);
                self.glass = Some((t, self.gpu.shrink(t.tex)));
            }
            Err(e) => log::warn!("no room for reflections: {e:#}"),
        }
    }

    /// Make what parts of pictures with bones need that are seen only where others are, once there are some.
    fn need_masks(&mut self) {
        let wanted = self.items.iter().any(|i| matches!(i, Item::Layer(Layer { puppet: Some(p), .. }) if !p.masks.is_empty()));
        if !wanted || self.masks.is_some() {
            return;
        }
        let make = || -> Result<Masks> {
            let (w, h) = (self.canvas.get().tex.w.div_ceil(2), self.canvas.get().tex.h.div_ceil(2));
            Ok(Masks {
                programs: [self.gpu.program(&warp(), MASK)?, self.gpu.program(SPACE, MASK)?],
                seen: [self.gpu.target_of(w, h, false)?, self.gpu.target_of(w, h, false)?],
            })
        };
        match make() {
            Ok(m) => self.masks = Some(m),
            Err(e) => log::warn!("parts of pictures cannot be cut: {e:#}"),
        }
    }

    /// Draw where the parts that cut others are into the mask of this depth. `ready` tells a program where the picture is.
    fn look_through(&self, p: &Moving, t: &Through, picture: Tex, space: bool, ready: &dyn Fn(glow::Program), deep: usize) {
        let Some(masks) = &self.masks else { return };
        let Some(mask) = p.masks.get(t.clip) else { return };
        let (gpu, program) = (&self.gpu, masks.programs[space as usize]);
        gpu.clear(masks.seen[deep], [0.0; 4]);
        for (run, through) in &t.by {
            let under = masks.seen.get(deep + 1).filter(|_| through.is_some());
            if let (Some(t), Some(_)) = (through, under) {
                self.look_through(p, t, picture, space, ready, deep + 1);
            }
            ready(program);
            self.cut(program, under.map(|u| u.tex).zip(through.as_ref()), masks.seen[deep].tex);
            gpu.draw_mesh(program, masks.seen[deep], &[picture, *mask], Blend::Alpha, p.mesh.part(run.0, run.1), Depth::NONE);
        }
    }

    /// Tell a program through which mask it draws into something of the size of `onto`, or through none.
    fn cut(&self, program: glow::Program, mask: Option<(Tex, &Through)>, onto: Tex) {
        let how = mask.map_or(0.0, |(_, t)| if t.inside_out { 2.0 } else { 1.0 });
        self.gpu.set(program, "u_through", &[1.0 / onto.w as f32, 1.0 / onto.h as f32, how]);
        if let Some((mask, _)) = mask {
            self.gpu.lend(program, "u_seen", 12, mask);
        }
    }

    /// Stop wiping the picture before each frame, or begin to again. It starts black, as in Wallpaper Engine.
    fn keep(&mut self) {
        let wiped = plain(&self.general["clearenabled"]).as_bool() != Some(false);
        if wiped != self.kept.is_some() {
            return;
        }
        if let Some(old) = self.kept.take() {
            self.gpu.forget_target(old);
        } else if let Ok(new) = self.gpu.target(self.canvas.get().tex.w, self.canvas.get().tex.h) {
            self.gpu.clear(new, [0.0, 0.0, 0.0, 1.0]);
            self.kept = Some(new);
            if self.camera.is_some() {
                self.gpu.clear_depth(self.canvas.get());
            }
        }
    }

    /// Keep how far things are from now on, once something fades in front of them.
    fn need_far(&mut self) {
        let wanted = self.items.iter().any(|i| match i {
            Item::Model(m) => m.pieces.iter().any(|p| p.far.is_some()),
            Item::Cloud(c) => c.world.is_some() && c.styles.iter().any(|s| s.soft.is_some()),
            Item::Layer(_) => false,
        });
        if !wanted || self.far.is_some() || self.camera.is_none() {
            return;
        }
        let made = self.gpu.depth_target(self.canvas.get().tex.w, self.canvas.get().tex.h);
        self.far = made.inspect_err(|e| log::warn!("no room for soft edges: {e:#}")).ok();
    }

    fn make_shades(&mut self, shadows: bool, air: bool, corners: bool) -> Result<()> {
        let gpu = self.gpu.clone();
        let (w, h) = (self.canvas.get().tex.w, self.canvas.get().tex.h);
        if self.shades.is_none() {
            let far = "#version 130\nin vec3 a_Position; uniform mat4 u_see;\nvoid main() { gl_Position = u_see * vec4(a_Position, 1.0); }";
            self.shades = Some(Shades {
                far: gpu.program(far, "#version 130\nvoid main() {}")?,
                cut: gpu.program(
                    "#version 130\nin vec3 a_Position, a_TexCoord; out vec2 v_uv; out float v_gone; uniform mat4 u_see;\nvoid main() { v_uv = a_TexCoord.xy; v_gone = a_TexCoord.z; gl_Position = u_see * vec4(a_Position, 1.0); }",
                    "#version 130\nuniform sampler2D u_picture; uniform float u_solid; in vec2 v_uv; in float v_gone;\nvoid main() { if (texture2D(u_picture, v_uv).a * u_solid * (1.0 - v_gone) < 0.5) discard; }",
                )?,
                map: None,
                seen: None,
                air: None,
                corners: None,
                draw_corners: None,
                tiles: RefCell::default(),
                drawn: RefCell::default(),
            });
        }
        let Some(s) = &mut self.shades else { return Ok(()) };
        let whole = |body: &str| gpu.program(WHOLE, &format!("#version 130\n{body}"));
        if shadows && s.map.is_none() {
            let side = light::TILE * light::ROW as u32;
            s.map = Some(gpu.depth_target(side, side)?);
        }
        if (air || corners) && s.seen.is_none() {
            s.seen = Some(gpu.depth_target(w, h)?);
        }
        if air && s.air.is_none() {
            let programs = [whole(&[light::SHADOWS, light::FOG, light::AIR].concat())?, whole(light::OVER)?];
            s.air = Some((programs, gpu.target_of(w, h, true)?));
        }
        if corners && s.corners.is_none() {
            s.draw_corners = Some([whole(light::CORNERS)?, whole(light::SMOOTH)?]);
            s.corners = Some([gpu.target_of(w, h, false)?, gpu.target_of(w, h, false)?]);
        }
        Ok(())
    }

    /// Before the picture: shadows, and how far everything in it is.
    fn prepare_light(&self, time: f32) {
        let (Some(s), Some(cam)) = (&self.shades, &self.camera) else { return };
        let gpu = &self.gpu;
        // What is solid, with its holes where its material has some.
        let far = |m: &Model, see: &Mat, target: Target, part: [u32; 4], shadow: bool| {
            let see = model::mul(see, &m.world);
            for p in m.pieces.iter().filter(|p| if shadow { p.casts } else { p.is(Part::Solid) }) {
                let program = if p.holes { s.cut } else { s.far };
                gpu.set(program, "u_see", &see);
                if p.holes {
                    let given = p.pass.uniforms.iter().find(|u| u.0 == "g_TintAlpha").and_then(|u| u.1.first());
                    gpu.set(program, "u_solid", &[given.copied().unwrap_or(1.0)]);
                    gpu.lend(program, "u_picture", 13, p.textures.first().copied().unwrap_or(self.stage.loader.white));
                }
                gpu.draw_depth(program, target, part, p.buf, shadow);
            }
        };
        if let Some(map) = s.map {
            let sight = self.sight(cam, false, time);
            let flat = self.is_flat().then(|| self.stage.cw.max(self.stage.ch));
            let middle = if flat.is_some() { [self.stage.cw / 2.0, self.stage.ch / 2.0, 0.0] } else { sight.eye };
            let (tiles, first) = light::tiles(&self.lamps, middle, flat);
            let casts = |m: &&Model| {
                let o = self.stage.objects.get(&m.id);
                o.is_none_or(|o| plain(&o["castshadow"]).as_bool() != Some(false))
            };
            // As long as nothing moves the shadows stay. Shapes made by scripts may change without moving.
            let layers = self.items.iter().filter_map(|i| if let Item::Layer(l) = i { Some(l) } else { None });
            let pictures: Vec<(&Layer, Mat)> =
                layers.filter(|l| l.casts && !l.hidden).map(|l| (l, by_parts(&self.in_depth(l), l.own))).collect();
            let moving = |l: &Layer| {
                l.puppet.is_some() || matches!(l.source, Source::Frames(_) | Source::Cover(_)) || self.stage.film_of.contains_key(&l.id)
            };
            let now: Vec<Mat> = tiles
                .iter()
                .map(|t| t.sees)
                .chain(self.models().filter(casts).map(|m| m.world))
                .chain(pictures.iter().flat_map(|(l, place)| [*place, [l.tint[3]; 16]]))
                .collect();
            let bent = |m: &Model| m.made.is_some() || m.limbs.as_ref().is_some_and(|l| l.moved);
            if *s.drawn.borrow() != now || self.models().any(bent) || pictures.iter().any(|(l, _)| moving(l)) {
                for (l, _) in &pictures {
                    if let Some(p) = &l.puppet {
                        gpu.refill(p.mesh, &p.vertices(l, self.bones_at(time), &self.general));
                    }
                }
                gpu.clear_depth(map);
                for (i, t) in tiles.iter().enumerate() {
                    let (x, y) = ((i % light::ROW) as u32 * light::TILE, (i / light::ROW) as u32 * light::TILE);
                    for m in self.models().filter(casts) {
                        far(m, &t.sees, map, [x, y, light::TILE, light::TILE], true);
                    }
                    for (l, place) in &pictures {
                        let Some(picture) = self.own_picture(l, time) else { continue };
                        gpu.set(s.cut, "u_see", &model::mul(&t.sees, place));
                        gpu.set(s.cut, "u_solid", &[l.tint[3]]);
                        gpu.lend(s.cut, "u_picture", 13, picture);
                        let mesh = l.puppet.as_ref().map_or(self.square, |p| p.mesh);
                        // What is seen only through a mask throws none.
                        let steps = l.puppet.as_ref().and_then(|p| p.steps(self.bones_at(time)));
                        let runs =
                            steps.map(|s| s.into_iter().filter_map(|s| if let Stroke::Draw(r) = s { Some(r) } else { None }).flatten());
                        let runs = runs.map_or_else(|| vec![(0, mesh.corners())], Iterator::collect);
                        for (from, count) in runs {
                            gpu.draw_depth(s.cut, map, [x, y, light::TILE, light::TILE], mesh.part(from, count), true);
                        }
                    }
                }
                *s.drawn.borrow_mut() = now;
            }
            *s.tiles.borrow_mut() = (tiles, first);
        }
        if let Some(seen) = s.seen {
            gpu.clear_depth(seen);
            for m in self.models() {
                let sight = self.sight(cam, m.deep, time);
                far(m, &model::mul(&sight.proj, &sight.view), seen, [0, 0, seen.tex.w, seen.tex.h], false);
            }
            if let (Some([draw, smooth]), Some([rough, even])) = (s.draw_corners, s.corners) {
                let sight = self.sight(cam, false, time);
                let back = model::inverse(&model::mul(&sight.proj, &sight.view));
                // As far as Wallpaper Engine looks, or what looks like it in a scene measured in pixels.
                let reach = if self.is_flat() { self.stage.ch / 40.0 } else { 1.0 };
                let reach = [1.0 / seen.tex.w as f32, 1.0 / seen.tex.h as f32, reach, 0.0];
                for program in [draw, smooth] {
                    gpu.set(program, "u_back", &back);
                    gpu.set(program, "u_reach", &reach);
                    gpu.lend(program, "u_depth", 13, seen.tex);
                }
                gpu.draw(draw, rough, &[], Blend::Replace);
                gpu.draw(smooth, even, &[rough.tex], Blend::Replace);
            }
        }
    }

    /// The light of lamps in the air, over everything.
    fn light_the_air(&self, time: f32) {
        let (Some(s), Some(cam)) = (&self.shades, &self.camera) else { return };
        let (Some(([program, over], gathered)), Some(seen)) = (s.air, s.seen) else { return };
        if self.lamps.iter().all(|l| l.air.is_none()) {
            return;
        }
        let gpu = &self.gpu;
        let sight = self.sight(cam, false, time);
        gpu.set(program, "u_back", &model::inverse(&model::mul(&sight.proj, &sight.view)));
        gpu.set(program, "u_eye", &sight.eye);
        let fogs = FOGS.map(|f| f.numbers(&self.general).1);
        gpu.set(program, "u_foggy", &[FOGS.iter().any(|f| f.is_on(&self.general)) as u8 as f32]);
        gpu.set(program, "g_FogDistanceParams", &fogs[0]);
        gpu.set(program, "g_FogHeightParams", &fogs[1]);
        gpu.lend(program, "u_depth", 13, seen.tex);
        gpu.clear(gathered, [0.0; 4]);
        for (i, lamp) in self.lamps.iter().enumerate() {
            let Some(air) = lamp.air else { continue };
            self.tell_lamps(program, &[i]);
            gpu.set(program, "u_lamp", &[0.0]);
            gpu.set(program, "u_air", &[air.density, air.bright, air.exponent, air.distance]);
            gpu.draw(program, gathered, &[], Blend::Additive);
        }
        gpu.draw(over, self.canvas.get(), &[gathered.tex], Blend::Alpha);
    }

    /// Draw a model into `target`, or its mirror image below the floor.
    fn model(&self, m: &Model, time: f32, target: Target, mirror: bool, part: Part, done: &mut HashMap<i64, Tex>) {
        let Some(cam) = &self.camera else { return };
        let gpu = &self.gpu;
        let Sight { view, proj, eye, right, up } = self.sight(cam, m.deep, time);
        let view_proj = model::mul(&proj, &view);
        let world = if mirror { model::mul(&model::scale(1.0, -1.0, 1.0), &m.world) } else { m.world };
        let mvp = model::mul(&view_proj, &world);
        let normals = model::normals(&world);
        let (w, h) = (self.canvas.get().tex.w as f32, self.canvas.get().tex.h as f32);
        // Solid parts first, so see-through ones (glass) lie over them.
        let pieces = |which: Part| m.pieces.iter().filter(move |p| p.is(which) && p.is(part));
        for p in pieces(Part::Solid).chain(pieces(Part::Clear)) {
            let program = p.pass.program;
            let mut textures = p.textures.clone();
            for (i, id) in &p.layers {
                textures[*i] = self.layer(*id).and_then(|l| self.picture(l, time, done, 1)).unwrap_or(self.stage.loader.black);
                gpu.wrap(textures[*i], self.layer(*id).is_some_and(|l| l.tiles));
            }
            if let Some(i) = p.far {
                // Nothing behind it is near in a mirror.
                textures[i] = self.how_far().filter(|_| !mirror).unwrap_or(self.stage.loader.white);
                gpu.set(program, "g_DepthLinearizeParams", &straight(&proj));
            }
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
            gpu.set(program, "g_Screen", &[w, h, w / h]);
            gpu.set(program, "g_ModelMatrix", &world);
            gpu.set(program, "g_NormalModelMatrix", &normals);
            gpu.set(program, "g_ModelMatrixInverse", &model::inverse(&world));
            gpu.set(program, "g_ViewProjectionMatrix", &view_proj);
            gpu.set(program, "g_ModelViewProjectionMatrix", &mvp);
            gpu.set(program, "g_ModelViewProjectionMatrixInverse", &model::inverse(&mvp));
            gpu.set(program, "g_EyePosition", &eye);
            gpu.set(program, "g_ViewRight", &right);
            gpu.set(program, "g_ViewUp", &up);
            gpu.set(program, "g_LightAmbientColor", &cam.ambient);
            gpu.set(program, "g_LightSkylightColor", &cam.skylight);
            // The first shaders know four lamps, all of them bulbs of their time.
            let mut old = self.lamps.iter().filter(|l| l.old);
            for i in 0..4 {
                let (at, [r, g, b], radius) = old.next().map_or(([0.0; 3], [0.0; 3], 1.0), |l| (l.at, l.color, l.radius));
                gpu.set(program, &format!("g_LightsPosition[{i}]"), &at);
                gpu.set(program, &format!("g_LightsColorRadius[{i}]"), &[r, g, b, radius]);
            }
            let near = self.lamps_at(Some(ball_in(&world, p.ball)), eye);
            self.tell_kinds(program, &p.pass.combos, &near);
            if p.pass.combos.contains_key(LIT) {
                self.tell_lamps(program, &near);
                let (w, h) = (self.canvas.get().tex.w as f32, self.canvas.get().tex.h as f32);
                let corners = self.shades.as_ref().and_then(|s| s.corners).filter(|_| !mirror);
                gpu.set(program, "u_cornerSize", &[w, h, corners.is_some() as u8 as f32]);
                gpu.set(program, "u_cornerAmbient", &cam.ambient);
                gpu.set(program, "u_cornerSky", &cam.skylight);
                gpu.lend(program, "u_corners", 14, corners.map_or(self.stage.loader.white, |c| c[1].tex));
            }
            for (fog, name) in FOGS.iter().zip(["Distance", "Height"]) {
                let (color, numbers) = fog.numbers(&self.general);
                gpu.set(program, &format!("g_Fog{name}Color"), &color);
                gpu.set(program, &format!("g_Fog{name}Params"), &numbers);
            }
            // The picture of a layer has the layer's colour.
            if let Some(l) = p.layers.iter().find(|l| l.0 == 0).and_then(|l| self.layer(l.1)).filter(|l| l.rgb != [1.0; 3]) {
                let own = p.pass.uniforms.iter().find(|u| u.0 == "g_TintColor").map_or(&[1.0; 3][..], |u| &u.1);
                let both: Vec<f32> = own.iter().zip(l.rgb).map(|(a, b)| a * b).collect();
                gpu.set(program, "g_TintColor", &both);
            }
            if p.depth.covers {
                gpu.set(program, "we_least", &[if gpu.is_smooth(target) { 1.0 / 255.0 } else { 0.5 }]);
            }
            for shell in 0..p.shells {
                if p.shells > 1 {
                    gpu.set(program, "we_Instance", &[shell as f32]);
                }
                gpu.draw_mesh(program, target, &textures, p.blend, p.buf, Depth { mirror, ..p.depth });
            }
            for (i, id) in &p.layers {
                // Pictures from files begin anew, those of effects do not.
                let made = self.layer(*id).and_then(|l| l.ping).is_some_and(|ping| ping.iter().any(|t| t.tex.id == textures[*i].id));
                gpu.wrap(textures[*i], !made);
            }
            if p.depth.write && !mirror {
                self.stale.set(true);
            }
        }
    }

    /// What is drawn after what. Usually that is the order of the scene. A 3D scene may ask for its see-through things
    /// to be sorted (`transparentsorting`): then everything solid comes first, then the others by their own number
    /// (`sortorder`) and from far to near, by how far the camera looks to where they stand; what covers the whole
    /// screen is last. All this was seen in Wallpaper Engine.
    fn order(&self, time: f32) -> Vec<(&Item, Part)> {
        let asked = plain(&self.general["transparentsorting"]).as_bool() == Some(true) && !self.is_flat();
        let Some(cam) = self.camera.as_ref().filter(|_| asked) else {
            return self.items.iter().map(|i| (i, Part::All)).collect();
        };
        let objects = &self.stage.objects;
        let view = self.sight(cam, false, time).view;
        let solid = self.items.iter().filter_map(|i| match i {
            Item::Model(m) => m.pieces.iter().any(|p| p.is(Part::Solid)).then_some((i, Part::Solid)),
            Item::Layer(l) => l.is_solid().then_some((i, Part::All)),
            Item::Cloud(_) => None,
        });
        let clear = self.items.iter().filter_map(|i| {
            let (part, stands, full) = match i {
                Item::Model(m) => (Part::Clear, m.pieces.iter().any(|p| p.is(Part::Clear)).then_some(m.world)?, false),
                Item::Layer(l) if l.is_solid() => return None,
                Item::Layer(l) => (Part::All, l.world.unwrap_or(model::IDENTITY), l.full),
                Item::Cloud(c) => (Part::All, c.world.unwrap_or(model::IDENTITY), false),
            };
            let object = objects.get(&i.id());
            let at = object.map_or(stands, |o| place_of(objects, o));
            let number = object.and_then(|o| numbers(&o["sortorder"]).first().copied()).unwrap_or(0.0);
            // What the camera looks at has less than 0 here.
            Some(((i, part), full, number, model::put(&view, [at[12], at[13], at[14]])[2]))
        });
        let mut clear: Vec<_> = clear.collect();
        clear.sort_by(|a, b| a.1.cmp(&b.1).then(a.2.total_cmp(&b.2)).then(a.3.total_cmp(&b.3)));
        solid.chain(clear.into_iter().map(|c| c.0)).collect()
    }

    /// Move the bones, and with them the layers that are fixed to them.
    fn go_with_bones(&mut self, time: f32) {
        let objects = &self.stage.objects;
        let mut fixed: HashMap<i64, Vec<(i64, Value)>> = HashMap::new();
        for (id, o) in objects {
            let hook = plain(&o["attachment"]);
            if let Some(parent) = o["parent"].as_i64().filter(|_| !hook.is_null() && hook != "") {
                fixed.entry(parent).or_default().push((*id, hook.clone()));
            }
        }
        // First those that others with bones may be fixed to.
        let above = |id: i64| {
            let parent = |id: &i64| objects.get(id)?["parent"].as_i64();
            std::iter::successors(Some(id), parent).take(DEEPEST).count()
        };
        let mut order: Vec<(usize, usize)> = (self.items.iter().enumerate())
            .filter(|(_, i)| match i {
                Item::Model(m) => m.limbs.is_some(),
                Item::Layer(l) => l.puppet.is_some() && fixed.contains_key(&l.id),
                Item::Cloud(_) => false,
            })
            .map(|(n, i)| (if fixed.is_empty() { 0 } else { above(i.id()) }, n))
            .collect();
        order.sort_unstable();
        let mut moved = HashSet::new();
        for (_, n) in order {
            // It may itself have gone along with a bone.
            if goes_with(&self.stage.objects, self.items[n].id(), &moved) {
                self.stage.arrange(&mut self.items[n]);
            }
            let hooks: Vec<(i64, Option<Mat>)> = match &mut self.items[n] {
                Item::Model(m) => {
                    let Some(limbs) = m.limbs.as_mut().filter(|_| !m.hidden) else { continue };
                    let bent = limbs.bend(time);
                    for p in &m.pieces {
                        bent.iter().filter(|b| b.0 == p.shape).for_each(|b| self.gpu.refill(p.buf, &b.1));
                    }
                    if limbs.go(time, &m.world, &self.general) || !bent.is_empty() {
                        limbs.moved = true;
                        self.gpu.turn(m.pieces.iter().filter_map(|p| p.skin), &limbs.turned);
                    }
                    let Some((list, (_, bones))) = fixed.get(&m.id).zip(limbs.now.as_ref()) else { continue };
                    let at = |which: &Value| limbs.skeleton.hook(which).map(|h| model::mul(&bones[h.bone], &h.at));
                    list.iter().map(|(id, which)| (*id, at(which))).collect()
                }
                Item::Layer(l) => {
                    // What is fixed to one that is only transparent is still seen.
                    let gone = l.hidden && l.at.opacity > 0.0;
                    let Some((p, list)) = l.puppet.as_ref().zip(fixed.get(&l.id)).filter(|_| !gone) else { continue };
                    let bones = p.bones(l, time, &self.general);
                    let middle = model::translate(l.anchor[0], l.anchor[1], 0.0);
                    let at = |h: &skeleton::Hook| model::mul(&middle, &model::mul(&bones[h.bone], &h.at));
                    list.iter().map(|(id, which)| (*id, p.puppet.skeleton.hook(which).map(at))).collect()
                }
                Item::Cloud(_) => continue,
            };
            for (id, at) in hooks {
                if self.stage.hang(id, at) {
                    moved.insert(id);
                }
            }
        }
        if moved.is_empty() {
            return;
        }
        let paths = !self.followers.is_empty();
        if paths {
            self.go_along_paths();
        }
        for item in &mut self.items {
            if !paths && !goes_with(&self.stage.objects, item.id(), &moved) {
                continue;
            }
            if let Some(n) = self.stage.scene.nodes.get(&item.id()) {
                match item {
                    Item::Layer(l) => l.at.parent = n.parent,
                    Item::Cloud(c) => c.at.parent = n.parent,
                    Item::Model(_) => {}
                }
            }
            self.stage.arrange(item);
        }
        let objects = &self.stage.objects;
        if !self.lamps.is_empty() && objects.iter().any(|(id, o)| o["light"].is_string() && (paths || goes_with(objects, *id, &moved))) {
            self.lamps = lights_of(&self.stage.objects);
            self.cookies = self.stage.cookies_of(&self.lamps);
        }
    }

    fn frame(&mut self, time: f32) {
        // Scripts that run animations tell their times by their own clock, which stops in a pause.
        self.go_with_bones(self.pace.unwrap_or(time));
        self.draw(time);
    }

    /// The time bones go by.
    fn bones_at(&self, time: f32) -> f32 {
        self.pace.unwrap_or(time)
    }

    /// What is drawn on the picture, and what is drawn into a layer first (`composelayer`): everything fixed to it, in the
    /// order of the scene.
    fn inside<'a>(&'a self, order: Vec<(&'a Item, Part)>) -> (Vec<(&'a Item, Part)>, Inside<'a>) {
        let mut inside = Inside::new();
        let into: HashSet<i64> = (self.items.iter())
            .filter_map(|i| if let Item::Layer(l) = i { Some(l) } else { None })
            .filter(|l| l.gathers && !l.hidden && self.is_flat())
            .map(|l| l.id)
            .collect();
        if into.is_empty() {
            return (order, inside);
        }
        let parent = |id: &i64| self.stage.objects.get(id)?["parent"].as_i64();
        let (shown, held): (Vec<_>, Vec<_>) = order
            .into_iter()
            .partition(|(item, _)| !std::iter::successors(parent(&item.id()), parent).take(DEEPEST).any(|id| into.contains(&id)));
        for (item, part) in held {
            let holder = std::iter::successors(parent(&item.id()), parent).take(DEEPEST).find(|id| into.contains(id));
            holder.into_iter().for_each(|id| inside.entry(id).or_default().push((item, part)));
        }
        (shown, inside)
    }

    /// The picture of a layer with what is fixed to it drawn into it: on what is behind it, or on nothing with
    /// `copybackground` off. Its effects then change all of that together.
    fn gather<'a>(
        &'a self,
        l: &'a Layer,
        members: &[(&'a Item, Part)],
        time: f32,
        inside: &Inside<'a>,
        done: &mut HashMap<i64, Tex>,
        sprites: &mut Vec<Sprite>,
    ) -> Option<Tex> {
        let gpu = &self.gpu;
        let onto = self.canvas.get();
        let room = match self.rooms.borrow_mut().pop() {
            Some(r) => r,
            None => gpu.target(onto.tex.w, onto.tex.h).inspect_err(|e| log::warn!("no room for {}: {e:#}", l.at.name)).ok()?,
        };
        match l.source {
            Source::Canvas => gpu.draw(self.same, room, &[onto.tex], Blend::Replace),
            _ => gpu.clear(room, [0.0; 4]),
        }
        self.canvas.set(room);
        self.within.set(self.within.get() + 1);
        for (item, part) in members {
            self.show(item, *part, time, inside, done, sprites);
        }
        self.within.set(self.within.get() - 1);
        // Another layer may have asked for it without them.
        done.remove(&l.id);
        self.gathering.set(Some(l.id));
        let picture = self.picture(l, time, done, 0);
        self.gathering.set(None);
        self.canvas.set(onto);
        self.rooms.borrow_mut().push(room);
        picture
    }

    fn show<'a>(
        &'a self,
        item: &'a Item,
        part: Part,
        time: f32,
        inside: &Inside<'a>,
        done: &mut HashMap<i64, Tex>,
        sprites: &mut Vec<Sprite>,
    ) {
        let gpu = &self.gpu;
        match item {
            // Another layer may show what was on the canvas here, before later layers.
            Item::Layer(l) if l.hidden => {
                if matches!(l.source, Source::Canvas) && self.used(l.id) {
                    self.picture(l, time, done, 0);
                }
            }
            Item::Layer(l) => {
                let members = inside.get(&l.id);
                let gathered = members.and_then(|m| self.gather(l, m, time, inside, done, sprites));
                let Some(picture) = gathered.or_else(|| self.picture(l, time, done, 0)) else { return };
                if last_pass(&l.effects).is_some_and(|p| p.unseen) || self.puts_itself(l, time).is_some() {
                    return;
                }
                let ribbon = match self.bent(l, time) {
                    Bent::No => None,
                    Bent::Along(mesh, depth) => Some((mesh, depth)),
                    Bent::Gone => return,
                };
                let (ribbon, far) = (ribbon.map(|r| r.0), ribbon.map(|r| r.1));
                // In a 3D scene it stands, or a path lies, among the models.
                let stands = l.world.filter(|_| ribbon.is_none());
                let space = self.camera.as_ref().filter(|_| stands.is_some() || ribbon.is_some() && !self.is_flat());
                let hides = l.look.hides && l.mode == 0 && space.is_some();
                let test = space.is_some() && (ribbon.is_some() || l.stands == Some(true));
                let depth = Depth { test, write: hides, ..Depth::NONE };
                let hazy = self.hazy.filter(|_| l.fog && space.is_none());
                let program = match (space.is_some() || ribbon.is_some() || l.puppet.is_some(), l.mode) {
                    (true, mode) if space.is_some() => self.spaced[(mode != 0) as usize],
                    (_, mode) if hazy.is_some() => hazy.unwrap_or(self.warped)[(mode != 0) as usize],
                    (true, mode) => self.warped[(mode != 0) as usize],
                    (false, 0) => self.put,
                    (false, _) => self.mix,
                };
                // A lit one has been bent already, to see how the light falls on it.
                if let Some(p) = l.puppet.as_ref().filter(|_| l.shine.is_none()) {
                    gpu.refill(p.mesh, &p.vertices(l, self.bones_at(time), &self.general));
                }
                let mesh = ribbon.or(l.puppet.as_ref().map(|p| p.mesh)).or((space.is_some() || hazy.is_some()).then_some(self.square));
                let ready = |program| {
                    self.place(program, l);
                    if let Some(cam) = space {
                        let sight = self.sight(cam, l.deep, time);
                        let see = model::mul(&sight.proj, &sight.view);
                        // With the mouse it moves as flat ones do; in a 3D scene nothing does.
                        let [x, y] = if self.is_flat() {
                            let (a, b) = (self.follow(l.depth), self.apart(l.depth, l.from));
                            [0, 1].map(|i| (a[i] + b[i]) / self.stage.k)
                        } else {
                            [0.0; 2]
                        };
                        // A path is in the places of the scene already.
                        let world = stands.map_or(model::IDENTITY, |w| model::mul(&model::translate(x, -y, 0.0), &by_parts(&w, l.own)));
                        gpu.set(program, "u_see", &model::mul(&see, &world));
                        gpu.set(program, "u_world", &world);
                        gpu.set(program, "u_eye", &sight.eye);
                    }
                };
                ready(program);
                if space.is_some() {
                    self.fog(program, l.fog);
                } else if hazy.is_some() {
                    let scene = &self.stage.scene;
                    let objects = &self.stage.objects;
                    let far = far.or_else(|| Some(place_of(objects, objects.get(&l.id)?)[14])).unwrap_or(0.0);
                    gpu.set(program, "u_scene", &self.scene_of_canvas(far));
                    gpu.set(program, "u_eye", &[scene.canvas_width as f32 / 2.0, scene.canvas_height as f32 / 2.0, FLAT_EYE]);
                    self.fog(program, true);
                }
                // The light has its colour already.
                let tint = match l {
                    _ if l.own_shader => [1.0; 4],
                    _ if l.shine.is_some() => [1.0, 1.0, 1.0, l.tint[3]],
                    _ => l.tint,
                };
                gpu.set(program, "u_tint", &tint);
                gpu.set(program, "u_uv", &[0.0, 1.0]);
                let all = mesh.map_or(0, MeshBuf::corners);
                // Parts of a picture with bones may have an order of their own, or cut others.
                let steps = l.puppet.as_ref().filter(|_| ribbon.is_none()).and_then(|p| Some((p, p.steps(self.bones_at(time))?)));
                let draw = |runs: &[Run], masked: bool, light: bool| {
                    // Solid, but for the soft end of a path and what is seen through a mask.
                    let soft = l.look.cut < 0.0 && (ribbon.is_some() || masked);
                    let blend = match light {
                        true => Blend::Additive,
                        false if soft => Blend::Alpha,
                        false => l.look.blend,
                    };
                    let (textures, blend) =
                        if l.mode == 0 { (&[picture][..], blend) } else { (&[picture, self.behind.tex][..], Blend::Replace) };
                    if l.mode != 0 {
                        self.copy_behind();
                        gpu.set(program, "u_mode", &[l.mode as f32]);
                    } else {
                        // The shaders of pictures do not prepare their colour.
                        // A solid one is see-through where its picture is, as far as the layer it is drawn into goes.
                        gpu.set(program, "u_cut", &[if self.within.get() > 0 { l.look.cut.max(0.0) } else { l.look.cut }]);
                        gpu.set(program, "u_prep", &[0.0]);
                        if hides {
                            self.stale.set(true);
                        }
                    }
                    match mesh {
                        Some(m) => {
                            runs.iter().for_each(|r| gpu.draw_mesh(program, self.canvas.get(), textures, blend, m.part(r.0, r.1), depth))
                        }
                        None => gpu.draw(program, self.canvas.get(), textures, blend),
                    }
                };
                let Some((p, steps)) = steps else {
                    draw(&[(0, all)], false, false);
                    return;
                };
                for step in &steps {
                    match step {
                        Stroke::Draw(runs) => draw(runs, false, false),
                        Stroke::Cut(runs, through, light) => {
                            self.look_through(p, through, picture, space.is_some(), &ready, 0);
                            let Some(masks) = &self.masks else { continue };
                            self.cut(program, Some((masks.seen[0].tex, through)), self.canvas.get().tex);
                            draw(runs, true, *light);
                            self.cut(program, None, self.canvas.get().tex);
                        }
                    }
                }
            }
            Item::Cloud(c) if !c.hidden => {
                self.surround(c, time, done);
                self.cloud(c, time, sprites)
            }
            Item::Model(m) if !m.hidden => self.model(m, time, self.canvas.get(), false, part, done),
            _ => {}
        }
    }

    fn draw(&self, time: f32) {
        let gpu = &self.gpu;
        self.stage.loader.films.show(time, !self.stage.live);
        self.swing.set(self.shake.map_or([0.0; 2], |s| s.at(time, self.shake_period)));
        self.prepare_light(time);
        // Flat pictures have smooth edges of their own.
        if self.samples > 0 && self.camera.is_some() && self.models().next().is_some() {
            gpu.smoothen(self.canvas.get(), self.samples);
        }
        match self.kept {
            Some(kept) => gpu.draw(self.same, self.canvas.get(), &[kept.tex], Blend::Replace),
            None => gpu.clear(self.canvas.get(), self.background),
        }
        // Depth is not wiped either, by what frames of Wallpaper Engine show.
        if self.kept.is_none() && self.camera.is_some() {
            gpu.clear_depth(self.canvas.get());
        }
        self.stale.set(true);
        let mut done = HashMap::new();
        // A lamp may throw the picture of a layer.
        let thrown = self.lamps.iter().rev().find_map(|l| l.cookie.as_deref()).and_then(composite).and_then(|id| self.layer(id));
        self.thrown.set(thrown.and_then(|l| self.picture(l, time, &mut done, 1)));
        if let Some(r) = self.reflection {
            gpu.clear(r, self.background);
            gpu.clear_depth(r);
            for item in &self.items {
                if let Item::Model(m) = item {
                    if m.reflected {
                        self.model(m, time, r, true, Part::All, &mut done);
                    }
                }
            }
        }
        let mut sprites = Vec::new();
        let (shown, inside) = self.inside(self.order(time));
        for (item, part) in shown {
            self.show(item, part, time, &inside, &mut done, &mut sprites);
        }
        gpu.settle();
        if let Some(kept) = self.kept {
            gpu.draw(self.same, kept, &[self.canvas.get().tex], Blend::Replace);
        }
        self.light_the_air(time);
        if let Some((glass, _)) = self.glass {
            gpu.draw(self.same, glass, &[self.canvas.get().tex], Blend::Replace);
            gpu.shrink(glass.tex);
        }
        if let Some(bloom) = self.bloom.as_ref().filter(|b| b.on) {
            bloom.draw(gpu, self.canvas.get());
        }
        let fades = plain(&self.general["camerafade"]).as_bool() == Some(true);
        let covered = match (&self.shot, &self.camera) {
            (Some(s), _) => s.covered,
            (None, Some(c)) if fades => c.covered(time),
            _ => 0.0,
        };
        if covered > 0.0 {
            // As its own shader for this does: the colour of the scheme, a little darker.
            let scheme = self.stage.loader.files.settings.get("schemecolor").map_or([0.0; 3], |v| vec3(v, [0.0; 3]));
            gpu.set(self.plain, "u_colour", &[scheme[0] * 0.7, scheme[1] * 0.7, scheme[2] * 0.7, covered]);
            gpu.draw(self.plain, self.canvas.get(), &[], Blend::Alpha);
        }
        if let Some(c) = &self.colours {
            c.draw(gpu, self.same, self.canvas.get());
        }
    }

    /// A script or an animation changed one of the scene's own settings.
    fn set_general(&mut self, name: &str, value: Value) {
        // Scenes write vectors as text.
        let numbers: Option<Vec<String>> = value.as_array().map(|a| a.iter().map(Value::to_string).collect());
        self.general[name] = numbers.map_or(value, |n| n.join(" ").into());
        let general = &self.general;
        match name {
            _ if name.starts_with("bloom") => match &mut self.bloom {
                Some(b) => b.tune(general),
                None => self.bloom = Bloom::of(&self.gpu, general, self.canvas.get()).unwrap_or(None),
            },
            _ if name.starts_with("camerashake") => self.shake = Shake::of(general),
            _ if name.starts_with("cameraparallax") => {
                self.parallax = Parallax::of(general);
                self.delay = parallax_delay(general);
            }
            "clearenabled" => self.keep(),
            "clearcolor" => {
                let [r, g, b] = vec3(&general[name], [0.0; 3]);
                self.background = [r, g, b, 1.0];
            }
            _ => {
                let (w, h) = (self.canvas.get().tex.w as f32, self.canvas.get().tex.h as f32);
                if let Some(camera) = &mut self.camera {
                    if camera.path.is_some() {
                        camera.proj = perspective(general, None, w, h);
                    }
                    camera.ambient = vec3(&general["ambientcolor"], [0.3; 3]);
                    camera.skylight = vec3(&general["skylightcolor"], [0.3; 3]);
                }
            }
        }
    }

    /// Whether an effect goes on from the last frame, so that no frame may be left out.
    fn remembers(&self) -> bool {
        self.kept.is_some() || self.items.iter().any(|i| matches!(i, Item::Layer(l) if l.effects.iter().any(Effect::remembers)))
    }

    /// Let such effects get going on the first frame.
    /// Whether bones swing, which goes on from picture to picture.
    fn swings(&self) -> bool {
        self.items.iter().any(|i| match i {
            Item::Layer(l) => l.puppet.as_ref().is_some_and(|p| p.puppet.swings()),
            Item::Model(m) => m.limbs.as_ref().is_some_and(|l| l.skeleton.sways.iter().any(Option::is_some)),
            Item::Cloud(_) => false,
        })
    }

    fn warm_up(&mut self) {
        if self.glass.is_some() {
            // Reflections need a picture before the first.
            self.frame(0.0);
        }
        if self.remembers() {
            (0..WARM_SECONDS * self.fps).for_each(|_| self.frame(0.0));
        }
    }

    /// Whether a layer that is shown draws with the picture of layer `id`.
    fn used(&self, id: i64) -> bool {
        let shown = self.items.iter().filter_map(|i| if let Item::Layer(l) = i { (!l.hidden).then_some(l) } else { None });
        let mut inputs = shown.flat_map(|l| &l.effects).filter(|e| e.visible).flat_map(|e| &e.passes).flat_map(|p| &p.inputs);
        inputs.any(|i| i.uses() == Some(id))
    }

    /// The picture a layer has of its own, before light and effects; `None` for one that shows what is behind it.
    fn own_picture(&self, l: &Layer, time: f32) -> Option<Tex> {
        Some(match &l.source {
            Source::Picture(t) | Source::Empty(t) => *t,
            Source::Cover(without) => self.covers[0].unwrap_or(*without),
            Source::Frames(f) => {
                let period = f.last().map_or(1.0, |l| l.1);
                let t = time % period;
                let set = self.frame_of.get(&l.id).and_then(|n| f.get(*n));
                set.or_else(|| f.iter().find(|x| t < x.1)).unwrap_or(&f[0]).0
            }
            Source::Canvas => return None,
        })
    }

    /// A layer's picture after its effects. `done` keeps those of this frame,
    /// `depth` counts layers that use each other.
    fn picture(&self, l: &Layer, time: f32, done: &mut HashMap<i64, Tex>, depth: u32) -> Option<Tex> {
        if let Some(t) = done.get(&l.id) {
            return Some(*t);
        }
        // Layers this one uses come first: they may share programs with it.
        let others = l.effects.iter().filter(|e| e.visible).flat_map(|e| &e.passes).flat_map(|p| &p.inputs);
        for id in others.filter_map(Input::uses) {
            if depth < 4 && !done.contains_key(&id) {
                if let Some(other) = self.layer(id) {
                    self.picture(other, time, done, depth + 1);
                }
            }
        }
        let gpu = &self.gpu;
        let mut current = match self.own_picture(l, time).filter(|_| self.gathering.get() != Some(l.id)) {
            Some(t) => t,
            None => {
                let ping = l.ping?;
                self.place(self.grab, l);
                gpu.draw(self.grab, ping[1], &[self.canvas.get().tex], Blend::Replace);
                ping[1].tex
            }
        };
        // Where the layer is in the scene, for shaders that keep their shape when it is stretched.
        let in_scene = self.in_scene(l);
        if let Some(shine) = &l.shine {
            current = self.lit(l, shine, current, time);
        }
        // Lit effects also need its depth, and get rows that go down.
        let lit = l.effects.iter().filter(|e| e.visible).flat_map(|e| &e.passes).any(|p| p.combos.contains_key(LIT));
        let in_light = lit.then(|| on_quad(&self.in_depth(l), l.own));
        let mut next = 0;
        let last = last_pass(&l.effects);
        for effect in l.effects.iter().filter(|e| e.visible) {
            let previous = current;
            let mut buffers = effect.buffers.borrow_mut();
            for step in &effect.steps {
                let pass = match step {
                    Step::Pass(i) => &effect.passes[*i],
                    Step::Copy(from, to) => {
                        if let (Some(from), Some(to)) = (buffers.get(from), buffers.get(to)) {
                            gpu.draw(self.same, *to, &[from.tex], Blend::Replace);
                        }
                        continue;
                    }
                    Step::Swap(a, b) => {
                        if let (Some(x), Some(y)) = (buffers.get(a).copied(), buffers.get(b).copied()) {
                            buffers.insert(a.clone(), y);
                            buffers.insert(b.clone(), x);
                        }
                        continue;
                    }
                };
                let out = match &pass.target {
                    Some(name) => match buffers.get(name) {
                        Some(b) => *b,
                        None => continue,
                    },
                    None => {
                        let ping = l.ping?;
                        // Never draw into a picture that is being read.
                        if ping[next].tex.id == previous.id {
                            next = 1 - next;
                        }
                        ping[next]
                    }
                };
                let found = |i: &Input| match i {
                    Input::Previous => previous,
                    Input::Buffer(n) => buffers.get(n).map_or(previous, |b| b.tex),
                    Input::Fixed(t) => *t,
                    Input::Layer(id) => done.get(id).copied().unwrap_or(self.stage.loader.black),
                    Input::Cover { .. } => self.stage.loader.black,
                };
                let inputs: Vec<Tex> = pass
                    .inputs
                    .iter()
                    .map(|i| match i {
                        Input::Cover { before, without } => self.covers[*before as usize].unwrap_or_else(|| found(without)),
                        i => found(i),
                    })
                    .collect();
                // The first shader of a layer takes its looks. Effects get none: a guess, as none of the shared ones asks.
                let looks = if effect.index.is_none() { l.tint } else { [1.0; 4] };
                gpu.set(pass.program, "g_Color4", &looks);
                gpu.set(pass.program, "g_Color", &looks[..3]);
                gpu.set(pass.program, "g_Alpha", &looks[3..]);
                for (name, value) in &pass.uniforms {
                    gpu.set(pass.program, name, value);
                }
                for (i, t) in inputs.iter().enumerate() {
                    // A plain colour is one point here, but as large as its layer to shaders.
                    let t = match (&pass.inputs[i], l.ping) {
                        (Input::Previous, Some(ping)) if (t.w, t.h) == (1, 1) => ping[0].tex,
                        _ => *t,
                    };
                    let (w, h) = (t.w as f32, t.h as f32);
                    gpu.set(pass.program, &format!("g_Texture{i}Resolution"), &[w, h, w, h]);
                }
                gpu.set(pass.program, "g_Time", &[time]);
                self.listen(pass.program);
                gpu.set(pass.program, "g_Frametime", &[1.0 / self.fps as f32]);
                gpu.set(pass.program, "g_Daytime", &[0.5]);
                self.pointer_uniforms(pass.program);
                gpu.set(pass.program, "g_LayerModelMatrix", &in_scene);
                let (w, h) = (self.canvas.get().tex.w as f32, self.canvas.get().tex.h as f32);
                gpu.set(pass.program, "g_Screen", &[w, h, w / h]);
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
                if let Some(place) = in_light.filter(|_| pass.combos.contains_key(LIT)) {
                    gpu.set(pass.program, "g_EffectModelMatrix", &place);
                    gpu.set(pass.program, "g_LightAmbientColor", &vec3(&self.general["ambientcolor"], [0.3; 3]));
                    self.tell_lamps(pass.program, &self.lamps_at(Some(self.ball_of(l)), self.viewer(time)));
                    // The fluid of older scenes knows four, and only bulbs.
                    for i in 0..4 {
                        gpu.set(pass.program, &format!("g_LightsPosition[{i}]"), &self.lamps.get(i).map_or([0.0; 3], |l| l.at));
                    }
                    for (i, four) in light::for_older(&self.lamps.iter().collect::<Vec<_>>()).iter().enumerate() {
                        gpu.set(pass.program, &format!("g_LightsColorPremultiplied[{i}]"), four);
                    }
                }
                let is_last = last.is_some_and(|p| std::ptr::eq(p, pass));
                if let (true, Some(see)) = (is_last && depth == 0, self.puts_itself(l, time)) {
                    gpu.set(pass.program, "g_ModelViewProjectionMatrix", &see);
                    gpu.draw(pass.program, self.canvas.get(), &inputs, l.look.blend);
                    continue;
                }
                if pass.moves_corners {
                    let (w, h) = (out.tex.w as f32 / 2.0, out.tex.h as f32 / 2.0);
                    gpu.set(pass.program, "we_Half", &[w, h]);
                    gpu.set(pass.program, "g_ModelViewProjectionMatrix", &model::scale(1.0 / w, -1.0 / h, 1.0));
                    gpu.clear(out, [0.0; 4]);
                }
                // The last one is blended as the layer is. The others are drawn onto what they start from.
                let onto = pass.target.is_none() && !is_last;
                if onto && (pass.unseen || pass.blend != Blend::Replace) {
                    gpu.draw(self.same, out, &[previous], Blend::Replace);
                }
                if !pass.unseen {
                    gpu.draw_onto(pass.program, out, &inputs, if onto { pass.blend } else { Blend::Replace });
                }
                if pass.target.is_none() {
                    current = out.tex;
                    next = 1 - next;
                }
            }
        }
        done.insert(l.id, current);
        Some(current)
    }

    /// How the camera sees a layer of a 3D scene whose last shader finds its place by itself.
    fn puts_itself(&self, l: &Layer, time: f32) -> Option<Mat> {
        let cam = self.camera.as_ref().filter(|_| !l.hidden && !self.is_flat())?;
        let world = l.world.filter(|_| last_pass(&l.effects).is_some_and(|p| p.placed && !p.unseen))?;
        let sight = self.sight(cam, l.deep, time);
        Some(model::mul(&model::mul(&sight.proj, &sight.view), &world))
    }

    fn layer(&self, id: i64) -> Option<&Layer> {
        self.items.iter().find_map(|i| match i {
            Item::Layer(l) if l.id == id => Some(l),
            _ => None,
        })
    }

    /// The cover of a new track; the last one is kept for fading.
    fn set_cover(&mut self, cover: Option<image::RgbaImage>) {
        let new = cover.and_then(|c| self.gpu.texture(c.width(), c.height(), Some(c.as_raw()), false).ok());
        let [last, before] = &mut self.covers;
        if let Some(t) = before.take() {
            self.gpu.forget(t);
        }
        *before = std::mem::replace(last, new);
    }

    /// Run the scripts for the next picture and do what they say. What the
    /// renderer cannot do itself (sounds, programs, storage) is returned.
    fn step(&mut self, input: &crate::script::Input) -> Vec<Change> {
        let Some(scripts) = &self.scripts else { return Vec::new() };
        let (mut bones, mut shapes) = (serde_json::Map::new(), serde_json::Map::new());
        if scripts.bones {
            let hung = self.stage.objects.values().filter(|o| !scripts.all_bones && crate::script::is_hung(o));
            let carry: HashSet<i64> = hung.filter_map(|o| o["parent"].as_i64()).collect();
            for item in &self.items {
                let (id, skeleton, plays) = match item {
                    Item::Layer(Layer { id, puppet: Some(p), .. }) => (id, &p.puppet.skeleton, &p.plays),
                    Item::Model(Model { id, hidden: false, limbs: Some(l), .. }) => (id, &*l.skeleton, &l.plays),
                    _ => continue,
                };
                if scripts.shapes && !skeleton.shapes.is_empty() {
                    shapes.insert(id.to_string(), serde_json::json!(skeleton.named_weights(plays, input.time)));
                }
                // Telling all of them takes longer than drawing them.
                if !scripts.all_bones && !carry.contains(id) {
                    continue;
                }
                bones.insert(id.to_string(), serde_json::json!(skeleton.posed(plays, input.time)));
            }
        }
        if self.stage.live {
            self.pace = Some(input.time);
        }
        let changes = scripts.frame_with(input, bones.into(), shapes.into());
        self.change(changes, input.time)
    }

    fn change(&mut self, changes: Vec<Change>, time: f32) -> Vec<Change> {
        let mut rest = Vec::new();
        let mut moved = false;
        for c in changes {
            match c {
                Change::Layer(id, name, value) => {
                    moved = true;
                    self.set_layer(id, &name, &value);
                }
                Change::Scene(name, value) => self.set_general(&name, value),
                Change::Gif(id, Some(n)) => {
                    self.frame_of.insert(id, n);
                }
                Change::Gif(id, None) => {
                    self.frame_of.remove(&id);
                }
                Change::Film(id, order) => {
                    if let Some(name) = self.stage.film_of.get(&id) {
                        self.stage.loader.films.order(name, &order, time);
                    }
                }
                Change::Function(id, index, name) => self.run_function(id, index, &name),
                Change::Bones(id, order) => {
                    use crate::skeleton::Order;
                    for item in &mut self.items {
                        let Item::Model(Model { id: this, limbs: Some(l), .. }) = item else { continue };
                        if *this != id {
                            continue;
                        }
                        l.now = None;
                        match &order {
                            Order::Plays(plays) => l.plays.clone_from(plays),
                            Order::Force(bones) => {
                                l.forced.clone_from(bones);
                                l.forced.retain(|(bone, m)| *bone < l.skeleton.bones.len() && m.iter().all(|v| v.is_finite()));
                            }
                            Order::Push(bone, by, turn) => l.swaying.push(*bone, *by, *turn),
                            Order::Still(bone) => l.swaying.still(*bone),
                            Order::Weigh(weights) => l.weighed.clone_from(weights),
                        }
                    }
                    let layers = self.items.iter_mut().filter_map(|i| match i {
                        Item::Layer(l) if l.id == id => l.puppet.as_mut(),
                        _ => None,
                    });
                    for p in layers {
                        p.swinging.get_mut().now = None;
                        match &order {
                            Order::Plays(plays) => p.plays.clone_from(plays),
                            Order::Force(bones) => p.puppet.force(bones.clone()),
                            Order::Push(bone, by, turn) => p.swinging.get_mut().bones.push(*bone, [by[0], by[1]], turn[2]),
                            Order::Still(bone) => p.swinging.get_mut().bones.still(*bone),
                            Order::Weigh(weights) => p.puppet.weigh(weights.clone()),
                        }
                    }
                }
                Change::Particles(id, order) => {
                    for item in &self.items {
                        if let Item::Cloud(c) = item {
                            if c.id == id {
                                c.system.order(order, c.age(time));
                            }
                        }
                    }
                }
                Change::Shot(shot) => self.shot = shot,
                Change::Camera(eye, center, up, zoom) => {
                    self.zoom = zoom;
                    // Of a flat scene only the zoom changes.
                    if let Some(path) = self.camera.as_mut().and_then(|c| c.path.as_mut()) {
                        *path = vec![Flight { looks: vec![Look { time: 0.0, eye, center, up }], length: 0.0 }];
                    }
                }
                Change::Effect(id, index, visible) => {
                    if let Some(e) = self.effect_mut(id, index) {
                        e.visible = visible;
                    }
                }
                Change::Look(id, index, pass, name, value) => {
                    let Some(pass) = self.effect_mut(id, index).and_then(|e| e.passes.get_mut(pass)) else { continue };
                    match name.as_str() {
                        "blending" => pass.blend = Blend::named(Some(&value)),
                        "colorwrite" => pass.unseen = value == "disabled",
                        // Effects are drawn on a flat picture that has no depth and no back.
                        _ => {}
                    }
                }
                Change::Value(id, index, pass, name, value) => {
                    let Some(pass) = self.effect_mut(id, index).and_then(|e| e.passes.get_mut(pass)) else { continue };
                    pass.set(&name, &value);
                }
                Change::Material(file, name, value) => {
                    let models = self.items.iter_mut().filter_map(|i| if let Item::Model(m) = i { Some(m) } else { None });
                    models.flat_map(|m| &mut m.pieces).filter(|p| p.material == file).for_each(|p| p.pass.set(&name, &value));
                }
                Change::Create(object) => {
                    moved = true;
                    match self.stage.create(object, time) {
                        Ok(Some(item)) => {
                            if item.stands() {
                                self.look_at_models();
                            }
                            self.items.push(item);
                        }
                        Ok(None) => {}
                        Err(e) => log::warn!("a layer made by a script cannot be drawn: {e:#}"),
                    }
                }
                Change::Model(id, None) => {
                    self.stage.made.remove(&id);
                }
                Change::Model(id, Some(shapes)) => {
                    for item in &mut self.items {
                        if let Item::Model(m) = item {
                            if m.made == Some(id) {
                                let old = std::mem::replace(&mut m.pieces, self.stage.pieces(&shapes, 0, "a script"));
                                self.stage.release_pieces(old);
                            }
                        }
                    }
                    self.stage.made.insert(id, shapes);
                }
                Change::Mesh(id, shape, vertices, indices) => {
                    let Some(mesh) = self.stage.made.get_mut(&id).and_then(|m| m.get_mut(shape)) else { continue };
                    let before = mesh.clone();
                    if let Some(v) = &vertices {
                        mesh.vertices.clone_from(v);
                    }
                    if let Some(i) = &indices {
                        mesh.indices.clone_from(i);
                    }
                    if let Err(e) = mesh.check() {
                        log::warn!("a script's change of a model is left out: {e:#}");
                        *mesh = before;
                        continue;
                    }
                    let models = self.items.iter_mut().filter_map(|i| if let Item::Model(m) = i { Some(m) } else { None });
                    for p in models.filter(|m| m.made == Some(id)).flat_map(|m| &mut m.pieces).filter(|p| p.shape == shape) {
                        if vertices.is_some() {
                            self.gpu.refill(p.buf, &mesh.vertices);
                        }
                        if indices.is_some() {
                            self.gpu.reindex(&mut p.buf, &mesh.indices);
                        }
                    }
                }
                Change::Destroy(id) => {
                    if let Some(at) = self.items.iter().position(|i| i.id() == id) {
                        match self.items.remove(at) {
                            Item::Layer(l) => self.stage.release(l),
                            Item::Model(m) => self.stage.release_pieces(m.pieces),
                            Item::Cloud(_) => {}
                        }
                    }
                    self.stage.scene.nodes.remove(&id);
                    self.stage.scene.nodes.remove(&(HOOKS + id));
                    self.stage.objects.remove(&id);
                }
                Change::Order(ids) => {
                    let place: HashMap<i64, usize> = ids.into_iter().enumerate().map(|(i, id)| (id, i)).collect();
                    self.items.sort_by_key(|i| place.get(&i.id()).copied().unwrap_or(usize::MAX));
                }
                other => rest.push(other),
            }
        }
        if moved {
            self.go_along_paths();
            for item in &mut self.items {
                self.stage.arrange(item);
            }
            self.lamps = lights_of(&self.stage.objects);
            self.cookies = self.stage.cookies_of(&self.lamps);
            self.need_shades();
            self.need_glass();
            self.need_masks();
            self.need_far();
        }
        rest
    }

    /// `executeMaterialFunction` of an effect of a layer.
    fn run_function(&self, id: i64, index: usize, name: &str) {
        for item in &self.items {
            let Item::Layer(l) = item else { continue };
            if l.id != id {
                continue;
            }
            for effect in l.effects.iter().filter(|e| e.index == Some(index)) {
                let buffers = effect.buffers.borrow();
                for (buffer, colour) in effect.functions.get(name).into_iter().flatten() {
                    if let Some(target) = buffers.get(buffer) {
                        self.gpu.clear(*target, *colour);
                    }
                }
            }
        }
    }

    /// How loud the left and the right channel of each spatialised sound layer are now, by where it is
    /// as seen from the camera.
    fn hearing(&self, time: f32) -> Vec<(i64, [f32; 2])> {
        let Some(camera) = self.camera.as_ref().or(self.ear.as_ref()) else { return Vec::new() };
        let view = self.sight(camera, false, time).view;
        let objects = &self.stage.objects;
        self.sounds
            .iter()
            .filter_map(|id| {
                let object = objects.get(id)?;
                let world = place_of(objects, object);
                let at = model::put(&view, [world[12], world[13], world[14]]);
                let number = |k: &str| numbers(&object[k]).first().copied().unwrap_or(1.0);
                Some((*id, crate::sound::heard(at, number("attenuation"), number("mindistance"))))
            })
            .collect()
    }

    fn set_layer(&mut self, id: i64, name: &str, value: &Value) {
        self.stage.change(id, name, value);
        if name == "pathfollow" && !self.followers.iter().any(|f| f.0 == id) {
            self.followers.extend(self.stage.objects.get(&id).map(|o| (id, vec3(&o["angles"], [0.0; 3]))));
        }
        let Some(item) = self.items.iter_mut().find(|i| i.id() == id) else { return };
        let place = match item {
            Item::Layer(l) => &mut l.at,
            Item::Cloud(c) => &mut c.at,
            Item::Model(_) => return,
        };
        if let Some(n) = self.stage.scene.nodes.get(&id) {
            (place.x, place.y, place.scale_x, place.scale_y) = (n.x, n.y, n.scale_x, n.scale_y);
            (place.angle_z, place.visible, place.parent) = (n.angle, n.visible, n.parent);
        }
        if name == "parallaxDepth" {
            place.parallax_depth = [0, 1].map(|i| value[i].as_f64().unwrap_or(0.0) as f32);
        }
        if let Item::Layer(l) = item {
            self.stage.restyle(l, name, value);
        }
    }

    /// Put what follows a path where it has to be by now.
    fn go_along_paths(&mut self) {
        // One may follow a path that follows another.
        for _ in 0..4 {
            let steps = self.along_paths();
            if steps.is_empty() {
                break;
            }
            for (id, name, value) in steps {
                self.set_layer(id, name, &value);
            }
        }
    }

    /// Changes that put what follows a path where it has to be by now; none when all is in place.
    fn along_paths(&self) -> Vec<(i64, &'static str, Value)> {
        let objects = &self.stage.objects;
        let mut out = Vec::new();
        for (id, turned) in &self.followers {
            let Some(o) = objects.get(id).filter(|o| plain(&o["pathfollow"]).as_bool() == Some(true)) else { continue };
            // Without a path of its own (0) it follows the one it belongs to.
            let source = numbers(&o["pathsource"]).first().map(|n| *n as i64).filter(|n| *n != 0).or(o["parent"].as_i64());
            let Some(curve) = source.and_then(|s| curve_of(objects, s)) else { continue };
            let over = o["parent"].as_i64().and_then(|p| objects.get(&p)).map_or(model::IDENTITY, |p| place_of(objects, p));
            let Some(curve) = curve.map(|p| moved_by(&model::inverse(&over), p)) else { continue };
            let progress = numbers(&o["pathprogress"]).first().copied().unwrap_or(0.0).clamp(0.0, 1.0);
            // A closed path ends where it starts; taking its very end keeps the way right.
            let (at, way) = curve.at((progress * curve.length()).min(curve.length() * 0.99999));
            let mut put = |name: &'static str, now: [f32; 3], to: [f32; 3]| {
                if (0..3).any(|i| (now[i] - to[i]).abs() > 1e-3) {
                    out.push((*id, name, serde_json::json!(to)));
                }
            };
            put("origin", vec3(&o["origin"], [0.0; 3]), at);
            if plain(&o["pathalign"]).as_bool() == Some(true) {
                let path = source.and_then(|s| objects.get(&s)).map_or(model::IDENTITY, |p| place_of(objects, p));
                put("angles", vec3(&o["angles"], [0.0; 3]), aligned(*turned, way, &path, &over));
            }
        }
        out
    }

    /// The triangles of a layer that lies along a path.
    fn bent(&self, l: &Layer, time: f32) -> Bent {
        let objects = &self.stage.objects;
        let Some(o) = objects.get(&l.id).filter(|o| is_bent(o)) else { return Bent::No };
        // Its parent is not asked, and without a path there is nothing to see.
        let source = numbers(&o["pathdeformsource"]).first().map(|n| *n as i64).filter(|n| *n != 0);
        if source.is_none() {
            return Bent::Gone;
        }
        let (k, ch) = (self.stage.k, self.stage.ch);
        let path = source.and_then(|s| objects.get(&s));
        let Some((path, curve)) = path.and_then(|p| Some((p, Curve::of(&p["path"])?))) else { return Bent::No };
        // It is bent where the path has its own places, and then goes where the path is, as its child would.
        let world = model::mul(&place_of(objects, path), &local_place(o));
        let number = |name: &str| numbers(&o[name]).first().copied().unwrap_or(0.0);
        let or = |n: f32, usual: f32| if n > 0.0 { n } else { usual };
        let kept = |name: &str| plain(&o[name]).as_bool() != Some(false);
        let mode = number("pathdeformmode") as i64;
        let lie = match mode {
            1 => Lie::Stretch,
            2 => Lie::Reveal,
            3 | 4 if !l.letters.is_empty() => Lie::Pieces,
            _ => Lie::Fixed,
        };
        // Letters keep their size.
        let given = |name: &str| if lie == Lie::Pieces { 0.0 } else { number(name) };
        let bend = Bend {
            lie,
            progress: number("pathdeformprogress"),
            wide: or(given("pathdeformwidth"), l.own.1),
            long: or(given("pathdeformlength"), l.own.0),
            feather: number("pathdeformfeather"),
            kept: [kept("pathdeformalignstart"), kept("pathdeformalignend")],
        };
        // It lies in the plane of the path, or looks at the camera of a 3D scene.
        let camera = self.camera.as_ref().filter(|_| !self.is_flat());
        let eye = camera.filter(|_| number("pathdeformorientation") == 1.0).map(|c| self.sight(c, false, time).eye);
        let eye = eye.map(|e| model::put(&model::inverse(&world), e));
        let front = |p: [f32; 3]| eye.map_or([0.0, 0.0, 1.0], |e| std::array::from_fn(|i| e[i] - p[i]));
        let (mut corners, triangles) = bend.mesh(&curve, &text::pieces(&l.letters, mode == 4), front);
        corners.iter_mut().for_each(|c| c.0 = model::put(&world, c.0));
        if triangles.is_empty() {
            return Bent::Gone;
        }
        let parts: &[(u32, i32, usize)] = if camera.is_some() { &[(0, 3, 0), (1, 3, 3)] } else { &[(0, 3, 0), (1, 2, 3)] };
        // Into parts of the picture where it would lie unbent, which is how `place` takes them.
        let (sin, cos) = l.angle.sin_cos();
        let size = l.size.map(|s| if s.abs() < 1e-3 { 1e-3 } else { s });
        let flat = |(p, uv, gone): &crate::path::Corner| {
            let (dx, dy) = (p[0] * k - l.center[0], l.center[1] - (ch - p[1]) * k);
            [(dx * cos + dy * sin) / size[0] + 0.5, 0.5 - (-dx * sin + dy * cos) / size[1], *gone, uv[0], uv[1]]
        };
        let vertices: Vec<f32> = if camera.is_some() {
            corners.iter().flat_map(|(p, uv, gone)| [p[0], p[1], p[2], uv[0], uv[1], *gone]).collect()
        } else {
            corners.iter().flat_map(flat).collect()
        };
        let mesh = match l.ribbon.get() {
            Some(mut mesh) => {
                self.gpu.refill(mesh, &vertices);
                self.gpu.reindex(&mut mesh, &triangles);
                mesh
            }
            None => match self.gpu.mesh(&vertices, if camera.is_some() { 6 } else { 5 }, parts, &triangles) {
                Ok(mesh) => mesh,
                Err(e) => {
                    log::warn!("a layer cannot lie along its path: {e:#}");
                    return Bent::No;
                }
            },
        };
        l.ribbon.set(Some(mesh));
        Bent::Along(mesh, world[14])
    }

    /// The first model of a scene, or its first particles in 3D, need its camera, and depth.
    fn look_at_models(&mut self) {
        if self.camera.is_some() {
            return;
        }
        if let Err(e) = self.gpu.add_depth(self.canvas.get()) {
            log::warn!("models cannot be drawn: {e:#}");
            return;
        }
        let stage = &self.stage;
        let root = serde_json::json!({
            "general": self.general,
            "camera": stage.look,
            "objects": stage.objects.values().filter(|o| o["light"].is_string()).collect::<Vec<_>>(),
        });
        self.camera = Some(scene_camera(&root, &stage.loader.files, &stage.scene, stage.cw, stage.ch));
    }

    fn effect_mut(&mut self, id: i64, index: usize) -> Option<&mut Effect> {
        self.items.iter_mut().find_map(|i| match i {
            Item::Layer(l) if l.id == id => l.effects.iter_mut().find(|e| e.index == Some(index)),
            _ => None,
        })
    }

    /// The scene starts: scripts are loaded and have their first say. `clock`
    /// is what time a video pretends it is; `stored` what scripts kept.
    fn start_scripts(&mut self, root: &Value, clock: Option<f64>, stored: Value) -> Vec<Change> {
        let objects = &root["objects"];
        let tour = shared_flights(&self.stage.loader.files, root);
        // Each runs once, however many models have the material. That it belongs to the first of them is a guess.
        let mut materials = moving_materials(&self.stage.loader.files);
        materials.retain(|file, m| {
            let mut models = self.items.iter().filter_map(|i| if let Item::Model(m) = i { Some(m) } else { None });
            models.find(|x| x.pieces.iter().any(|p| p.material == *file)).map(|x| m["layer"] = x.id.into()).is_some()
        });
        if !moves(objects) && !moves(&root["general"]) && !crate::script::has_cameras(objects) && tour.is_none() && materials.is_empty() {
            return Vec::new();
        }
        let sizes: HashMap<i64, (f32, f32)> = self.stage.scene.layers.iter().filter_map(|l| Some((l.id, l.size?))).collect();
        let mut objects = objects.clone();
        for o in objects.as_array_mut().into_iter().flatten() {
            if let (true, Some((w, h))) = (o["size"].is_null(), o["id"].as_i64().and_then(|id| sizes.get(&id))) {
                o["size"] = format!("{w} {h}").into();
            }
        }
        for o in objects.as_array_mut().into_iter().flatten().filter(|o| crate::script::is_camera(o)) {
            o["paths"] = camera_paths(&self.stage.loader.files, o).into();
        }
        let films: HashMap<String, f64> =
            self.stage.film_of.iter().filter_map(|(id, name)| Some((id.to_string(), self.stage.loader.films.facts(name)?.1))).collect();
        let gifs: HashMap<String, Vec<f32>> = (self.items.iter())
            .filter_map(|i| match i {
                Item::Layer(l) => Some(l),
                _ => None,
            })
            .filter_map(|l| match &l.source {
                Source::Frames(f) => Some((l.id.to_string(), f.iter().map(|x| x.1).collect())),
                _ => None,
            })
            .collect();
        // How large layers made later are, as far as their models say.
        let files = &self.stage.loader.files;
        let made: HashMap<&String, [f64; 2]> = files
            .pkg
            .keys()
            .filter(|n| n.starts_with("models/") && n.ends_with(".json"))
            .filter_map(|n| files.json(n).and_then(|m| Some((n, [m["width"].as_f64()?, m["height"].as_f64()?]))))
            .collect();
        // By the models they belong to, as layers made later have them too.
        let mut puppets = serde_json::Map::new();
        if crate::script::moves_bones(root) {
            for name in files.pkg.keys().filter(|n| n.starts_with("models/") && n.ends_with(".json")) {
                let data = files.json(name).and_then(|m| files.get(m["puppet"].as_str()?));
                if let Some(Ok(p)) = data.map(|d| Puppet::read(&d)) {
                    puppets.insert(name.clone(), p.facts());
                }
            }
            let makes = objects.to_string().contains("createLayer(");
            for name in files.pkg.keys().filter(|n| n.ends_with(".mdl")) {
                let used = || makes || objects.as_array().into_iter().flatten().any(|o| o["model"] == name.as_str());
                let facts = match self.stage.skeletons.get(name) {
                    Some(known) => known.as_ref().map(|s| s.facts()),
                    None if used() => files.get(name).and_then(|d| Skeleton::read(&d).ok()?).map(|s| s.facts()),
                    None => None,
                };
                puppets.extend(facts.map(|f| (name.clone(), f)));
            }
        }
        let host = serde_json::json!({
            "puppets": puppets,
            "objects": objects,
            "general": root["general"],
            "materials": materials,
            "globalanimations": shared_animations(root),
            "films": films,
            "gifs": gifs,
            "camera": root["camera"],
            "tour": tour,
            "flat": self.is_flat(),
            "fade": CAMERA_FADE,
            "settings": files.settings.values(),
            "canvas": [self.stage.cw, self.stage.ch],
            "sizes": made,
            "borrowed": files.pkg.keys().filter(|n| n.contains("/workshop/")).collect::<Vec<_>>(),
            "stored": stored,
            "clock": clock,
            "language": crate::i18n::current().to_lowercase(),
            "screensaver": is_screensaver(),
        });
        match Scripts::start(&host) {
            Ok((scripts, changes)) => {
                self.scripts = Some(scripts);
                self.change(changes, 0.0)
            }
            Err(e) => {
                log::warn!("the scene's scripts cannot run: {e:#}");
                Vec::new()
            }
        }
    }
}

/// What layers are made from; a scene with scripts makes some while it runs.
struct Stage {
    gpu: Rc<Gpu>,
    loader: Loader,
    scene: ScenePkg,
    objects: HashMap<i64, Value>,
    /// Canvas pixels per scene unit, and the scene's size.
    k: f32,
    cw: f32,
    ch: f32,
    canvas: Target,
    /// Soft round dot, for particle pictures that are not available.
    dot: Tex,
    live: bool,
    scripted: bool,
    /// A 3D scene, seen by a camera with perspective.
    deep: bool,
    /// The scene's `version`.
    version: Value,
    /// Frames of pictures already read, with the moment each one ends.
    pictures: HashMap<String, Vec<(Tex, f32)>>,
    /// Layers whose picture is a video, and its name.
    film_of: HashMap<i64, String>,
    /// Shapes that scripts made, by their numbers.
    made: HashMap<i64, Vec<model::Mesh>>,
    /// The scene's `camera`.
    look: Value,
    /// Bones of models already read, by their files.
    skeletons: HashMap<String, Option<Rc<Skeleton>>>,
    fonts: HashMap<String, Option<text::Font>>,
    /// Fonts of this computer, for the letters in `asked_for`.
    spare_fonts: Vec<text::Font>,
    asked_for: HashSet<char>,
    asked_for_pictures: bool,
    skipped: Vec<String>,
    animated: usize,
    /// Length of the longest animated texture, 0 when there is none.
    loop_period: f32,
}

fn soft_dot(gpu: &Gpu) -> Result<Tex> {
    let dot: Vec<u8> = (0..64 * 64)
        .flat_map(|i| {
            let d = ((i % 64) as f32 - 31.5).hypot((i / 64) as f32 - 31.5) / 32.0;
            [255, 255, 255, ((1.0 - d).clamp(0.0, 1.0) * 255.0) as u8]
        })
        .collect();
    gpu.texture(64, 64, Some(&dot), false)
}

/// Video encoders want even sizes.
fn even(v: f32) -> u32 {
    ((v.round() as u32) / 2 * 2).max(2)
}

impl Stage {
    /// The frames of a picture of the scene, uploaded once.
    fn frames(&mut self, name: &str) -> Result<Vec<(Tex, f32)>> {
        if let Some(f) = self.pictures.get(name) {
            return Ok(f.clone());
        }
        let outside = if self.scene.texture_data.contains_key(name) { None } else { self.loader.files.get(name) };
        let data = self.scene.texture_data.get(name).or(outside.as_ref());
        if let Some(film) = data.and_then(|d| self.loader.films.texture(name, d)) {
            let shown = vec![(film, 0.0)];
            self.pictures.insert(name.to_owned(), shown.clone());
            return Ok(shown);
        }
        let frames = data.and_then(|d| tex::decode_tex_frames(d).ok()).unwrap_or_default();
        let sharp = data.is_some_and(|d| tex::wants_point_filter(d));
        let mut uploaded = Vec::new();
        let mut end = 0.0;
        for f in &frames {
            let t = self.gpu.texture(f.image.width(), f.image.height(), Some(f.image.as_raw()), false)?;
            if sharp {
                self.gpu.sharpen(t);
            }
            // A frame without its own time lasts as long as a GIF's default frame.
            end += if f.time > 0.0 { f.time } else { 0.1 };
            uploaded.push((t, end));
        }
        self.pictures.insert(name.to_owned(), uploaded.clone());
        Ok(uploaded)
    }

    /// A picture layer with its effects. `used`: another layer needs it.
    /// `None` when it is not drawn.
    fn image(&mut self, layer: &PkgLayer, object: &Value, used: bool) -> Result<Option<Layer>> {
        // One that is not seen may have others on its bones that are.
        let carries = |o: &Value| o["parent"] == layer.id && crate::script::is_hung(o);
        let keep = self.scripted || used || layer.opacity <= 0.0 && self.objects.values().any(carries);
        if !keep && (!layer.visible || layer.opacity <= 0.0 || world_transform(&self.scene, layer).is_none()) {
            return Ok(None);
        }
        let (cw, ch, k) = (self.cw, self.ch, self.k);
        let model = self.loader.files.json(&layer.model).unwrap_or(Value::Null);
        // A picture whose model says `fullscreen` covers the canvas and draws it with its own shader.
        let fullscreen = model["fullscreen"] == true && layer.shader.is_some();
        let on_canvas = fullscreen
            || layer.model.contains("util/composelayer")
            || layer.model.contains("util/projectlayer")
            || layer.model.contains("util/fullscreenlayer");
        let wanted = |e: &Value| keep || plain(&e["visible"]).as_bool().unwrap_or(true);
        // The scene may give a shared model pictures of its own.
        let instance = &object["instance"];
        let own_picture = instance["textures"][0].as_str().map(|n| format!("materials/{n}.tex"));
        let solid = layer.model.contains("util/solidlayer") || model["solidlayer"] == true && own_picture.is_none();
        let white = self.loader.white;
        let (source, size, buffer) = if on_canvas {
            if !object["effects"].as_array().into_iter().flatten().any(wanted) && !fullscreen && !used {
                return Ok(None);
            }
            let size = if fullscreen || layer.model.contains("fullscreenlayer") { (cw, ch) } else { layer.size.unwrap_or((cw, ch)) };
            let source = if object["copybackground"] == false { Source::Empty(self.loader.empty) } else { Source::Canvas };
            (source, size, (even(size.0 * k), even(size.1 * k)))
        } else if solid {
            let size = layer.size.unwrap_or((cw, ch));
            // Its effects draw its shape (round corners), so it gets the points it takes on the screen.
            let world = transform(&self.scene, layer);
            let most = (2048.0 / (size.0.max(size.1) * k).max(1.0)).max(1.0);
            let k = k * world.scale_x.abs().max(world.scale_y.abs()).clamp(1.0, most);
            (Source::Picture(white), size, (even(size.0 * k), even(size.1 * k)))
        } else {
            let picture = own_picture.as_ref().or(layer.texture.as_ref());
            let frames = match picture {
                Some(name) => self.frames(name)?,
                None => Vec::new(),
            };
            if frames.is_empty() {
                self.skipped.push(format!("{}: no readable picture", layer.name));
                return Ok(None);
            }
            let t = frames[0].0;
            // A film may be drawn smaller than it is.
            let film = picture.and_then(|name| Some((name, self.loader.films.facts(name)?.0)));
            if let Some((name, _)) = film {
                self.film_of.insert(layer.id, name.clone());
            }
            let (w, h) = film.map_or((t.w, t.h), |f| f.1);
            let size = layer.size.unwrap_or((w as f32, h as f32));
            // A layer with its own shader is drawn at its size, not its first texture's.
            let custom = layer.shader.as_deref().is_some_and(|s| !s.starts_with("genericimage"));
            // So is one that is larger than its picture (one point for a whole layer): effects draw in its own points.
            let stretched = film.is_none() && (size.0 > t.w as f32 + 1.0 || size.1 > t.h as f32 + 1.0);
            let buffer = match k.min(1.0) {
                _ if custom => (even(size.0 * k), even(size.1 * k)),
                k if stretched => (even(size.0 * k).max(t.w), even(size.1 * k).max(t.h)),
                _ => (t.w, t.h),
            };
            let material = model["material"].as_str().and_then(|m| self.loader.files.json(m)).unwrap_or(Value::Null);
            let chosen = [&instance["usertextures"][0], &material["passes"][0]["usertextures"][0]].into_iter().find(|v| !v.is_null());
            let source = match chosen.and_then(|e| self.loader.user_texture(e, &Input::Fixed(t))) {
                Some(Input::Cover { .. }) => Source::Cover(t),
                Some(Input::Fixed(t)) => Source::Picture(t),
                _ if frames.len() > 1 => {
                    self.animated += 1;
                    self.loop_period = self.loop_period.max(frames.last().map_or(0.0, |f| f.1));
                    Source::Frames(frames)
                }
                _ => Source::Picture(t),
            };
            (source, size, buffer)
        };

        let mut effects = Vec::new();
        // A picture drawn with its own shader (flowing water, waving flags…)
        // runs that shader first, as if it were the first effect.
        if let Some(shader) = layer.shader.as_deref().filter(|s| !s.starts_with("genericimage") && (!on_canvas || fullscreen)) {
            let files = &self.loader.files;
            let material = model["material"].as_str().and_then(|m| files.json(m));
            let moves = ["vert", "frag"]
                .iter()
                .any(|ext| files.get(&format!("shaders/{shader}.{ext}")).is_some_and(|d| String::from_utf8_lossy(&d).contains("g_Time")));
            match material.map(|m| self.loader.pass(&m["passes"][0], &Value::Null, &[], layer.id)) {
                Some(Ok(pass)) => {
                    effects.push(Effect {
                        index: None,
                        visible: true,
                        passes: vec![pass],
                        steps: vec![Step::Pass(0)],
                        buffers: Default::default(),
                        functions: Default::default(),
                    });
                    if moves {
                        self.animated += 1;
                    }
                }
                Some(Err(err)) => {
                    self.skipped.push(format!("{}: shader {shader}: {}", layer.name, format!("{err:#}").lines().next().unwrap_or("")))
                }
                None => self.skipped.push(format!("{}: material of shader {shader} is missing", layer.name)),
            }
        }
        let whole = self.add_effects(object, &layer.name, buffer, &mut effects, &wanted);
        // The effects of a plain colour are what gives it a shape: without one of them it would cover the scene.
        let source = if solid && !whole { Source::Empty(self.loader.empty) } else { source };
        if on_canvas && effects.is_empty() && !used {
            return Ok(None);
        }
        let mut made = self.layer(object, layer.clone(), source, effects, size, buffer)?;
        made.anchor = alignment(&layer.alignment, size);
        if !on_canvas && !solid {
            made.puppet = self.puppet(&model, object, &layer.name);
            made.shine = self.shine(&model, instance, &layer.name, buffer);
        }
        made.own_shader = made.effects.iter().any(|e| e.index.is_none());
        made.clear = on_canvas && !fullscreen;
        made.full = fullscreen || layer.model.contains("fullscreenlayer");
        if !on_canvas {
            let material = model["material"].as_str().and_then(|m| self.loader.files.json(m)).unwrap_or(Value::Null);
            let pass = &material["passes"][0];
            made.deep = self.seen_deep(object);
            made.stands = (self.deep || made.deep).then_some(pass["depthtest"] == "enabled");
            if made.stands.is_none() && is_tilted(object) {
                // Seen from straight ahead, it only gets narrower.
                made.stands = Some(false);
            }
            if !solid {
                made.look = Meets::of(pass);
            }
            // A shader of the wallpaper's own may say itself whether it is usual.
            let own = made.effects.iter().find(|e| e.index.is_none()).and_then(|e| e.passes[0].combos.get("FOG").copied());
            let usual = own.unwrap_or((layer.shader.as_deref() == Some("genericimage4")) as i64);
            // One colour alone is drawn with a shader that knows none.
            made.fog = !solid && light::covers(&self.version, is_bent(object), Some((pass, instance, usual)));
        } else if made.gathers && matches!(made.source, Source::Empty(_)) && !self.deep && is_tilted(object) {
            // It shows only what is fixed to it, and may lie: a shadow on the ground.
            made.stands = Some(false);
        }
        // Only the newest of their shaders has a shadow.
        made.casts =
            !on_canvas && layer.shader.as_deref() == Some("genericimage4") && plain(&object["castshadow"]).as_bool() != Some(false);
        self.place(&mut made);
        Ok(Some(made))
    }

    /// What lights a picture, if its material asks for that.
    fn shine(&mut self, model: &Value, instance: &Value, name: &str, (w, h): (u32, u32)) -> Option<Shine> {
        let material = model["material"].as_str().and_then(|m| self.loader.files.json(m))?;
        let pass = &material["passes"][0];
        let flat = self.scene.canvas_width > 0 && self.scene.canvas_height > 0;
        if !is_lit(pass, instance) || !flat && !self.deep {
            return None;
        }
        let made =
            self.loader.shine(pass, instance, flat).and_then(|(pass, reflects)| Ok(Shine { pass, out: self.gpu.target(w, h)?, reflects }));
        match made {
            Ok(s) => {
                // Even one that stands still needs the video: the still picture is not lit.
                self.animated += 1;
                Some(s)
            }
            Err(err) => {
                self.skipped.push(format!(
                    "{name}: light: {}",
                    format!("{err:#}").lines().find(|l| l.contains("error")).unwrap_or("does not work")
                ));
                None
            }
        }
    }

    /// The bones of a picture, if it has any.
    fn puppet(&mut self, model: &Value, object: &Value, name: &str) -> Option<Moving> {
        let file = model["puppet"].as_str()?;
        let data = self.loader.files.get(file).with_context(|| format!("missing {file}"));
        let made = data.and_then(|d| Puppet::read(&d)).and_then(|puppet| {
            let plays = Play::all(object);
            let vertices = puppet.vertices(&puppet.bones(&plays, 0.0, None), &puppet.looks(&plays, 0.0), (1.0, 1.0));
            let mesh = self.gpu.mesh(&vertices, 8, &[(0, 3, 0), (1, 3, 3), (crate::fx::TURN, 2, 6)], &puppet.indices)?;
            let masks = puppet.clips.iter().map(|c| self.loader.texture(&c.mask)).collect();
            Ok(Moving { puppet, plays, mesh, masks, swinging: RefCell::default() })
        });
        match made {
            Ok(m) => {
                // Even one that stands still may do so in another pose than the picture.
                self.animated += 1;
                self.loop_period = self.loop_period.max(m.puppet.skeleton.period(&m.plays));
                Some(m)
            }
            Err(err) => {
                self.skipped.push(format!("{name}: bones: {err:#}"));
                None
            }
        }
    }

    /// Whether all that are to be seen work.
    fn add_effects(
        &mut self,
        object: &Value,
        name: &str,
        buffer: (u32, u32),
        effects: &mut Vec<Effect>,
        wanted: &dyn Fn(&Value) -> bool,
    ) -> bool {
        let before = effects.len();
        let mut whole = true;
        for (index, e) in object["effects"].as_array().into_iter().flatten().enumerate().filter(|(_, e)| wanted(e)) {
            match self.loader.effect(e, index, object["id"].as_i64().unwrap_or(-1), buffer.0, buffer.1) {
                Ok(e) => effects.push(e),
                Err(err) => {
                    let file = e["file"].as_str().unwrap_or("?");
                    let why = format!("{err:#}");
                    whole &= plain(&e["visible"]).as_bool() == Some(false);
                    self.skipped.push(format!(
                        "{name}: {file}: {}",
                        why.lines().filter(|l| l.contains("error")).chain(why.lines()).take(2).collect::<Vec<_>>().join(" ")
                    ));
                }
            }
        }
        self.animated += effects.len() - before;
        whole
    }

    /// A layer from its parts, not placed yet.
    fn layer(
        &self,
        object: &Value,
        at: PkgLayer,
        source: Source,
        effects: Vec<Effect>,
        own: (f32, f32),
        buffer: (u32, u32),
    ) -> Result<Layer> {
        let ping = if effects.is_empty() && !matches!(source, Source::Canvas) {
            None
        } else {
            Some([self.gpu.target(buffer.0, buffer.1)?, self.gpu.target(buffer.0, buffer.1)?])
        };
        Ok(Layer {
            id: at.id,
            own,
            anchor: [0.0; 2],
            full: false,
            rgb: if at.own_look { at.color } else { vec3(&object["color"], [1.0; 3]) },
            brightness: if at.own_look { 1.0 } else { numbers(&object["brightness"]).first().copied().unwrap_or(1.0) },
            mode: numbers(&object["colorBlendMode"]).first().map_or(0, |m| *m as u32),
            hidden: false,
            text: None,
            source,
            shine: None,
            puppet: None,
            ribbon: Default::default(),
            letters: Vec::new(),
            painted: false,
            effects,
            ping,
            center: [0.0; 2],
            size: [0.0; 2],
            angle: 0.0,
            tint: [1.0; 4],
            look: if at.additive { Meets { blend: Blend::Additive, ..Meets::USUAL } } else { Meets::USUAL },
            own_shader: false,
            gathers: at.model.contains("util/composelayer"),
            clear: false,
            tiles: plain(&object["clampuvs"]).as_bool() == Some(false),
            deep: false,
            depth: at.parallax_depth,
            from: [0.0; 2],
            stands: None,
            world: None,
            casts: false,
            fog: false,
            at,
        })
    }

    /// Where an object without a picture of its own is, as a layer.
    fn spot(&self, id: i64, object: &Value) -> PkgLayer {
        let (n, _) = crate::pkg::read_object(object, &|_| None, &self.loader.files.settings);
        let depth = numbers(&object["parallaxDepth"]);
        PkgLayer {
            id,
            name: object["name"].as_str().unwrap_or("").to_owned(),
            x: n.x,
            y: n.y,
            scale_x: n.scale_x,
            scale_y: n.scale_y,
            angle_z: n.angle,
            visible: n.visible,
            parent: n.parent,
            opacity: numbers(&object["alpha"]).first().copied().unwrap_or(1.0),
            parallax_depth: [depth.first().copied().unwrap_or(0.0), depth.get(1).copied().unwrap_or(0.0)],
            ..PkgLayer::default()
        }
    }

    /// An empty square its effects draw on (`"shape": "quad"`), as high as the scene.
    fn quad(&mut self, object: &Value, used: bool) -> Result<Option<Layer>> {
        let at = self.spot(object["id"].as_i64().unwrap_or(-1), object);
        if !self.scripted && !used && (!at.visible || world_transform(&self.scene, &at).is_none()) {
            return Ok(None);
        }
        let size = match numbers(&object["size"])[..] {
            [w, h, ..] => (w, h),
            _ => (self.ch, self.ch),
        };
        let wider = rays_wider(object);
        let (object, size, anchor) = match &wider {
            Some((o, [x0, y0, x1, y1])) => {
                let middle = [((x0 + x1) / 2.0 - 0.5) * size.0, (0.5 - (y0 + y1) / 2.0) * size.1];
                (o, (size.0 * (x1 - x0), size.1 * (y1 - y0)), middle)
            }
            None => (object, size, [0.0; 2]),
        };
        let world = transform(&self.scene, &at);
        let buffer = (even(size.0 * world.scale_x.abs() * self.k), even(size.1 * world.scale_y.abs() * self.k));
        let mut effects = Vec::new();
        self.add_effects(object, &at.name, buffer, &mut effects, &|_| true);
        if effects.is_empty() {
            return Ok(None);
        }
        let mut made = self.layer(object, at, Source::Empty(self.loader.empty), effects, size, buffer)?;
        // Rays drawn straight into the scene bring only their light: seen in Wallpaper Engine.
        if last_pass(&made.effects).is_some_and(|p| p.combos.get("DIRECTDRAW") == Some(&1)) {
            made.look.blend = Blend::Additive;
        }
        made.anchor = anchor;
        made.stands = self.deep.then_some(true);
        self.place(&mut made);
        Ok(Some(made))
    }

    /// A text layer. `used`: something else shows it, even when it is hidden.
    fn writing(&mut self, object: &Value, used: bool) -> Result<Option<Layer>> {
        let at = self.spot(object["id"].as_i64().unwrap_or(-1), object);
        if !self.scripted && !used && (!at.visible || at.opacity <= 0.0 || world_transform(&self.scene, &at).is_none()) {
            return Ok(None);
        }
        let text = Writing::of(object);
        let Some((picture, own, letters, painted)) = self.write(&text, &at)? else { return Ok(None) };
        let buffer = (picture.w, picture.h);
        let mut effects = Vec::new();
        self.add_effects(object, &at.name, buffer, &mut effects, &|e| plain(&e["visible"]).as_bool().unwrap_or(true));
        let mut made = self.layer(object, at, Source::Picture(picture), effects, own, buffer)?;
        made.anchor = text_alignment(&text, own);
        made.text = Some(text);
        made.letters = letters;
        made.painted = painted;
        made.deep = self.seen_deep(object);
        made.stands = (self.deep || made.deep).then_some(self.deep);
        made.fog = light::covers(&self.version, is_bent(object), None);
        self.place(&mut made);
        Ok(Some(made))
    }

    /// The picture of a text and its size in scene units.
    fn write(&mut self, w: &Writing, at: &PkgLayer) -> Result<Option<Written>> {
        let name = &w.style.font;
        if !self.fonts.contains_key(name) {
            let font = self.loader.files.get(name).and_then(|d| text::Font::read(d, 0));
            if font.is_none() {
                log::info!("font {name} is not available, using the system's");
            }
            self.fonts.insert(name.clone(), font);
        }
        let own = self.fonts[name].as_ref();
        // Asking the system takes a moment, so only for letters that no font has yet, and once for each.
        let (missing, pictures) = text::lacks(&w.style.text, &text::Fonts(own.into_iter().chain(&self.spare_fonts).collect()));
        let missing: String = missing.chars().filter(|c| !self.asked_for.contains(c)).collect();
        if !missing.is_empty() || own.is_none() && self.spare_fonts.is_empty() {
            self.asked_for.extend(missing.chars());
            self.spare_fonts.extend(text::system_font(&missing));
        }
        if pictures && !self.asked_for_pictures {
            self.asked_for_pictures = true;
            // Wallpaper Engine brings a font for computers that have none.
            let theirs = || self.loader.files.get("fonts/TwemojiMozilla.ttf").and_then(|d| text::Font::read(d, 0));
            self.spare_fonts.extend(text::picture_font().or_else(theirs));
        }
        let fonts = text::Fonts(own.into_iter().chain(&self.spare_fonts).collect());
        if fonts.0.is_empty() {
            return Ok(None);
        }
        let scale = transform(&self.scene, at);
        // In a 3D scene its scale does not say how large it is seen.
        let zoom = if self.deep { 1.0 } else { self.k * scale.scale_x.abs().max(scale.scale_y.abs()) };
        let zoom = zoom.clamp(if w.worked { 1.0 } else { 0.01 }, 4.0);
        let Some(text::Drawn { mut picture, size, letters, coloured }) = text::draw(&w.style, &fonts, zoom, w.room()) else {
            return Ok(None);
        };
        let painted = coloured.is_some() || !w.looks.is_plain();
        if painted {
            let zoom = picture.width() as f32 / size[0].max(1.0);
            text::dress(
                &mut picture,
                coloured.as_ref(),
                &w.looks,
                w.color,
                w.style.points * text::PIXELS_PER_POINT * zoom,
                w.extra() * zoom,
            );
        }
        if w.worked {
            for p in picture.pixels_mut() {
                let [r, g, b, a] = p.0.map(u32::from);
                p.0 = [r * a / 255, g * a / 255, b * a / 255, a].map(|v| v as u8);
            }
        }
        let t = self.gpu.texture(picture.width(), picture.height(), Some(picture.as_raw()), false)?;
        Ok(Some((t, (size[0], size[1]), letters, painted)))
    }

    /// Whether an object of a flat scene is drawn with depth.
    fn seen_deep(&self, object: &Value) -> bool {
        !self.deep && self.scene.canvas_width > 0 && self.scene.canvas_height > 0 && plain(&object["perspective"]).as_bool() == Some(true)
    }

    /// How deep something is for the parallax, and where that counts from, on the canvas. What hangs on something else
    /// moves together with the topmost of its parents, whatever it says itself: seen in Wallpaper Engine.
    fn carried(&self, id: i64, depth: [f32; 2], at: [f32; 2]) -> ([f32; 2], [f32; 2]) {
        let parent = |id: &i64| self.objects.get(id)?["parent"].as_i64().filter(|p| self.objects.contains_key(p));
        let top = std::iter::successors(parent(&id), parent).take(DEEPEST).last();
        let of_top = top.and_then(|id| {
            let node = self.scene.nodes.get(&id)?;
            let depth = numbers(plain(&self.objects.get(&id)?["parallaxDepth"]));
            Some(([0, 1].map(|i| depth.get(i).copied().unwrap_or(0.0)), [node.x, node.y]))
        });
        let (depth, [x, y]) = of_top.unwrap_or((depth, at));
        (depth, [x * self.k, self.canvas.tex.h as f32 - y * self.k])
    }

    /// Put a layer where it, its parents and the scene's size say.
    fn place(&self, l: &mut Layer) {
        let world = transform(&self.scene, &l.at);
        l.hidden = !l.at.visible || !world.visible || l.at.opacity <= 0.0;
        (l.center, l.size) = placement(l.anchor, &world, l.own, self.k, self.ch);
        if l.full {
            let (w, h) = (self.canvas.tex.w as f32, self.canvas.tex.h as f32);
            (l.center, l.size) = ([w / 2.0, h / 2.0], [w, h]);
        }
        (l.depth, l.from) = self.carried(l.id, l.at.parallax_depth, [world.x, world.y]);
        l.angle = world.angle;
        if l.stands.is_some() {
            let [x, y] = l.anchor;
            l.world = self.objects.get(&l.id).map(|o| model::mul(&place_of(&self.objects, o), &model::translate(x, y, 0.0)));
        }
        // The picture of a text with an outline, an emoji or the like has its colours in it.
        let rgb = if l.painted { [1.0; 3] } else { l.rgb };
        // Wallpaper Engine forgets the brightness where light cannot be brighter than white.
        let bright = if self.gpu.hdr.get() { l.brightness } else { 1.0 };
        let [r, g, b] = rgb.map(|c| c * bright);
        l.tint = if l.clear { [1.0; 4] } else { [r, g, b, l.at.opacity] };
    }

    fn arrange(&self, item: &mut Item) {
        match item {
            Item::Layer(l) => self.place(l),
            Item::Cloud(c) => {
                let world = transform(&self.scene, &c.at);
                c.hidden = !c.at.visible || !world.visible;
                c.origin = [world.x * self.k, self.canvas.tex.h as f32 - world.y * self.k];
                (c.depth, c.from) = self.carried(c.id, c.at.parallax_depth, [world.x, world.y]);
                c.scale = [world.scale_x * self.k, world.scale_y * self.k];
                c.angle = world.angle;
                if self.deep {
                    c.world = self.objects.get(&c.id).map(|o| place_of(&self.objects, o)).or(c.world);
                }
            }
            Item::Model(m) => {
                let world = self.objects.get(&m.id).and_then(|o| object_matrix(&self.objects, o));
                m.hidden = world.is_none();
                m.world = world.unwrap_or(m.world);
            }
        }
    }

    /// Keep what a script changed of an object, whatever it is.
    fn change(&mut self, id: i64, name: &str, value: &Value) {
        let list: Vec<f32> = value.as_array().into_iter().flatten().filter_map(|v| v.as_f64()).map(|v| v as f32).collect();
        if let Some(n) = self.scene.nodes.get_mut(&id) {
            match (name, &list[..]) {
                ("origin", [x, y, ..]) => (n.x, n.y) = (*x, *y),
                ("scale", [x, y, ..]) => (n.scale_x, n.scale_y) = (*x, *y),
                ("angles", [_, _, z]) => n.angle = *z,
                ("visible", _) => n.visible = value.as_bool().unwrap_or(true),
                ("parent", _) => n.parent = value.as_i64(),
                _ => {}
            }
        }
        // Models read the object itself.
        if let Some(o) = self.objects.get_mut(&id).filter(|o| {
            name.starts_with("path")
                || o["light"].is_string()
                || [
                    "origin",
                    "scale",
                    "angles",
                    "visible",
                    "parent",
                    "sortorder",
                    "attachment",
                    "attenuation",
                    "mindistance",
                    "parallaxDepth",
                ]
                .contains(&name)
        }) {
            if ["parent", "attachment"].contains(&name) {
                // It goes along with no bone until the next picture.
                o["hooked"] = Value::Null;
            }
            o[name] = if list.is_empty() { value.clone() } else { list.iter().map(f32::to_string).collect::<Vec<_>>().join(" ").into() };
        }
    }

    /// Fix an object to a bone: `at` is where that is, seen from the parent of the object, which has the bone. Whether it moved.
    fn hang(&mut self, id: i64, at: Option<Mat>) -> bool {
        let Some(o) = self.objects.get_mut(&id) else { return false };
        // Its places are found in two ways: of objects by `local_place`, and of pictures by their nodes.
        let now = at.map_or(Value::Null, |m| serde_json::json!(m));
        if o["hooked"] == now {
            return false;
        }
        o["hooked"] = now;
        let parent = o["parent"].as_i64();
        let Some(node) = self.scene.nodes.get_mut(&id) else { return true };
        let Some(m) = at else {
            node.parent = parent;
            return true;
        };
        let between = HOOKS + id;
        node.parent = Some(between);
        let flipped = if m[0] * m[5] - m[1] * m[4] < 0.0 { -1.0 } else { 1.0 };
        let hook = Node {
            x: m[12],
            y: m[13],
            scale_x: m[0].hypot(m[1]),
            scale_y: m[4].hypot(m[5]) * flipped,
            angle: m[1].atan2(m[0]),
            visible: true,
            parent,
        };
        self.scene.nodes.insert(between, hook);
        true
    }

    /// The bones of a model file, if it has any.
    fn skeleton(&mut self, file: &str) -> Option<Rc<Skeleton>> {
        if let Some(known) = self.skeletons.get(file) {
            return known.clone();
        }
        let read = self.loader.files.get(file).map_or(Ok(None), |d| Skeleton::read(&d));
        let made = read.unwrap_or_else(|err| {
            self.skipped.push(format!("{file}: bones: {err:#}"));
            None
        });
        self.skeletons.entry(file.to_owned()).or_insert(made.map(Rc::new)).clone()
    }

    /// What a script changed of a layer's looks.
    fn restyle(&mut self, l: &mut Layer, name: &str, value: &Value) {
        let number = value.as_f64().map(|n| n as f32);
        match name {
            "alpha" | "brightness" | "color" if l.at.own_look => {}
            "alpha" => l.at.opacity = number.unwrap_or(1.0).clamp(0.0, 1.0),
            "brightness" => l.brightness = number.unwrap_or(1.0),
            "colorBlendMode" => l.mode = number.unwrap_or(0.0) as u32,
            "color" => {
                for (to, from) in l.rgb.iter_mut().zip(value.as_array().into_iter().flatten()) {
                    *to = from.as_f64().unwrap_or(1.0) as f32;
                }
            }
            "alignment" if l.text.is_none() => l.anchor = alignment(value.as_str().unwrap_or("center"), l.own),
            _ => {}
        }
        let Some(mut text) = l.text.take() else { return };
        if ["origin", "scale", "angles", "visible", "parent", "alpha", "parallaxDepth"].contains(&name) {
            l.text = Some(text);
            return;
        }
        // Vectors arrive as lists.
        text.object[name] = match value.as_array() {
            Some(list) => list.iter().map(Value::to_string).collect::<Vec<_>>().join(" ").into(),
            None => value.clone(),
        };
        let new = Writing::of(&text.object);
        let again = new.style != text.style
            || new.looks != text.looks
            || new.padding != text.padding
            || (&new.halign, &new.valign) != (&text.halign, &text.valign)
            || new.color != text.color && l.painted;
        text = new;
        if again {
            match self.write(&text, &l.at) {
                Ok(Some((t, own, letters, painted))) => {
                    l.letters = letters;
                    l.painted = painted;
                    let old = std::mem::replace(&mut l.source, Source::Picture(t));
                    if let Source::Picture(old) = old {
                        self.gpu.forget(old);
                    }
                    l.own = own;
                    l.anchor = text_alignment(&text, own);
                    if let Some(ping) = l.ping.filter(|p| (p[0].tex.w, p[0].tex.h) != (t.w, t.h)) {
                        match (self.gpu.target(t.w, t.h), self.gpu.target(t.w, t.h)) {
                            (Ok(a), Ok(b)) => {
                                ping.into_iter().for_each(|p| self.gpu.forget_target(p));
                                l.ping = Some([a, b]);
                            }
                            _ => log::warn!("no room for a text of {}×{} pixels", t.w, t.h),
                        }
                    }
                }
                Ok(None) => {}
                Err(e) => log::warn!("a text cannot be drawn: {e:#}"),
            }
        }
        l.text = Some(text);
    }

    /// A layer made by a script.
    fn create(&mut self, mut object: Value, time: f32) -> Result<Option<Item>> {
        self.loader.files.settings.bind(&mut object);
        let id = object["id"].as_i64().context("a layer without an id")?;
        let files = &self.loader.files;
        let (node, layer) = crate::pkg::read_object(&object, &|n| files.json(n), &files.settings);
        self.scene.nodes.insert(id, node);
        self.objects.insert(id, object.clone());
        let item = if let Some(layer) = layer {
            self.image(&layer, &object, false)?.map(Item::Layer)
        } else if object["particle"].is_string() {
            self.cloud(id, &object, time).map(Item::Cloud)
        } else if !object["text"].is_null() {
            self.writing(&object, false)?.map(Item::Layer)
        } else if let Some(made) = object["model"]["made"].as_i64() {
            let shapes = self.made.get(&made).cloned().context("its shapes are gone")?;
            self.solid(&object, &shapes, Some(made)).map(Item::Model)
        } else if let Some(file) = object["model"].as_str().filter(|f| f.ends_with(".mdl")) {
            let shapes = model::parse(&self.loader.files.get(file).with_context(|| format!("missing {file}"))?)?;
            self.solid(&object, &shapes, None).map(Item::Model)
        } else {
            None
        };
        for s in std::mem::take(&mut self.skipped) {
            log::info!("skipped {s}");
        }
        Ok(item)
    }

    /// The shapes of a model, ready to be drawn; those that cannot be are noted.
    fn pieces(&mut self, meshes: &[model::Mesh], skin: usize, name: &str) -> Vec<Piece> {
        let mut pieces = Vec::new();
        for (i, mesh) in meshes.iter().enumerate() {
            match self.loader.piece(mesh, skin, i) {
                Ok(p) => pieces.push(p),
                Err(err) => {
                    log::debug!("{name}: {err:#}");
                    self.skipped.push(format!("{name}: {}: {}", mesh.material, format!("{err:#}").lines().next().unwrap_or("")));
                }
            }
        }
        pieces
    }

    /// The lamps that throw a picture. As in Wallpaper Engine, all of them throw that of the last one.
    fn cookies_of(&mut self, lamps: &[Lamp]) -> (Vec<(usize, Mat)>, Option<Tex>) {
        let throwers = lamps.iter().enumerate().filter(|l| l.1.cookie.is_some()).take(light::COOKIES);
        let picture = lamps.iter().rev().find_map(|l| l.cookie.as_deref()).filter(|name| composite(name).is_none());
        let picture = picture.map(|name| self.loader.texture(name));
        (throwers.map(|(i, l)| (i, l.throws())).collect(), picture)
    }

    /// A model of the scene; `None` when nothing of it can be drawn.
    fn solid(&mut self, object: &Value, meshes: &[model::Mesh], made: Option<i64>) -> Option<Model> {
        let name = object["name"].as_str().filter(|n| !n.is_empty()).or(object["model"].as_str()).unwrap_or("a model");
        let world = object_matrix(&self.objects, object);
        let mut pieces = self.pieces(meshes, object["skin"].as_u64().unwrap_or(0) as usize, name);
        if pieces.is_empty() {
            return None;
        }
        let file = object["model"].as_str().filter(|_| made.is_none() && meshes.iter().any(|m| m.layout.bones.is_some()));
        let skeleton = file.and_then(|f| self.skeleton(f));
        let mut limbs = None;
        if let Some(skeleton) = skeleton {
            let shaped = skeleton.shapes.iter().enumerate().filter(|(i, s)| !s.shapes.is_empty() && *i < meshes.len());
            let shaped = shaped.map(|(i, _)| (i, meshes[i].clone(), Vec::new())).collect();
            match self.skins(&mut pieces, meshes, skeleton.bones.len()) {
                Ok(()) => {
                    let plays = Play::all(object);
                    if !self.scripted {
                        self.loop_period = self.loop_period.max(skeleton.period(&plays));
                    }
                    limbs = Some(Limbs {
                        skeleton,
                        plays,
                        forced: Vec::new(),
                        swaying: Swaying::default(),
                        now: None,
                        shaped,
                        weighed: Vec::new(),
                        turned: Vec::new(),
                        moved: false,
                    });
                }
                Err(err) => self.skipped.push(format!("{name}: bones: {err:#}")),
            }
        }
        Some(Model {
            id: object["id"].as_i64().unwrap_or(-1),
            hidden: world.is_none(),
            pieces,
            world: world.unwrap_or(model::IDENTITY),
            shell: Vec::new(),
            reflected: object["reflected"].as_bool().unwrap_or(false),
            made,
            deep: self.seen_deep(object),
            limbs,
        })
    }

    /// Let the points of a model go with its bones.
    fn skins(&self, pieces: &mut [Piece], meshes: &[model::Mesh], bones: usize) -> Result<()> {
        for p in pieces {
            let mesh = &meshes[p.shape];
            let (l, Some(at)) = (mesh.layout, mesh.layout.bones) else { continue };
            let lost = |v: &[f32]| (0..4).any(|i| v[at + i].to_bits() as usize >= bones && v[at + 4 + i] != 0.0);
            if mesh.vertices.chunks_exact(l.stride).any(lost) {
                bail!("the triangles follow bones that are not there");
            }
            p.skin = Some(self.gpu.skin(p.buf, l.stride, mesh.vertices.len() / l.stride, [l.normal, l.tangent], at)?);
        }
        Ok(())
    }

    fn release_pieces(&self, pieces: Vec<Piece>) {
        for p in pieces {
            self.gpu.forget_mesh(p.buf);
            p.skin.into_iter().for_each(|s| self.gpu.forget_skin(s));
            self.gpu.forget_program(p.pass.program);
        }
    }

    /// Give back what only this layer used.
    fn release(&self, l: Layer) {
        if let (true, Source::Picture(t)) = (l.text.is_some(), &l.source) {
            self.gpu.forget(*t);
        }
        if let Some(mesh) = l.ribbon.get().into_iter().chain(l.puppet.as_ref().map(|p| p.mesh)).next() {
            self.gpu.forget_mesh(mesh);
        }
        l.ping
            .into_iter()
            .flatten()
            .chain(l.effects.iter().flat_map(|e| e.buffers.borrow().values().copied().collect::<Vec<_>>()))
            .for_each(|t| self.gpu.forget_target(t));
        for p in l.effects.iter().flat_map(|e| &e.passes).chain(l.shine.as_ref().map(|s| &s.pass)) {
            self.gpu.forget_program(p.program);
        }
        l.shine.iter().for_each(|s| self.gpu.forget_target(s.out));
    }

    /// A particle system. `start` is the moment it is made.
    fn cloud(&mut self, id: i64, object: &Value, start: f32) -> Option<Cloud> {
        let file = object["particle"].as_str()?;
        let name = object["name"].as_str().unwrap_or(file);
        let at = self.spot(id, object);
        let world = transform(&self.scene, &at);
        if !self.scripted && (!at.visible || !world.visible) {
            return None;
        }
        let Some(def) = self.loader.files.json(file) else {
            self.skipped.push(format!("{name}: missing {file}"));
            return None;
        };
        let material = def["material"].as_str().and_then(|m| self.loader.files.json(m)).unwrap_or(Value::Null);
        if !self.live && crate::particles::follows_mouse(&def) {
            self.skipped.push(format!("{name}: follows the mouse pointer"));
            return None;
        }
        let mut style = match self.loader.style(&material, self.dot) {
            Ok(style) => style,
            Err(why) => {
                self.skipped.push(format!("{name}: {why}"));
                return None;
            }
        };
        let children: Vec<(Value, Spawn, Value)> = def["children"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| Some((self.loader.files.json(c["name"].as_str()?)?, Spawn::from_type(c["type"].as_str())?, c.clone())))
            .collect();
        let is_rope = def["renderer"][0]["name"] == "rope";
        let Some(mut system) = System::new(def, object, id as u64, self.live) else {
            self.skipped.push(format!("{name}: unknown kind of particle"));
            return None;
        };
        self.loader.clamp_rope(is_rope, &material, &mut style);
        system.aspect = style.texture.h as f32 / style.texture.w as f32;
        system.frames = style.sheet.len().max(1);
        system.deep = self.deep;
        let pass = &material["passes"][0];
        if pass["combos"]["USERCOLORBLEND"].as_i64() == Some(1) {
            // `usershadervalues` names the setting that gives each colour.
            let user = |key: &str| {
                pass["usershadervalues"]
                    .as_object()
                    .and_then(|m| m.iter().find(|(_, to)| to.as_str() == Some(key)))
                    .and_then(|(name, _)| self.loader.files.settings.get(name))
                    .map(numbers)
                    .filter(|c| c.len() >= 3)
                    .map_or([1.0; 3], |c| [c[0], c[1], c[2]])
            };
            system.blend = Some((user("color1"), user("color2")));
        }
        let mut styles = vec![style];
        for (i, (child, spawn, link)) in children.into_iter().enumerate() {
            // One without a renderer only starts others, and shows nothing itself.
            if child["renderer"].as_array().is_some_and(|r| r.is_empty()) {
                continue;
            }
            let child_material = child["material"].as_str().and_then(|m| self.loader.files.json(m)).unwrap_or(Value::Null);
            let mut style = match self.loader.style(&child_material, self.dot) {
                Ok(style) => style,
                Err(why) => {
                    self.skipped.push(format!("{name}: child {}: {why}", link["name"].as_str().unwrap_or("?")));
                    continue;
                }
            };
            // Children take over what the scene changed of their parent (as the
            // Wallpaper Engine KDE renderer does); its `rate` already reaches
            // them through the parent's time.
            let mut inherited = serde_json::json!({"instanceoverride": object["instanceoverride"].clone()});
            if let Some(o) = inherited["instanceoverride"].as_object_mut() {
                // Nor do its control points: a child has its own.
                o.retain(|key, _| key != "rate" && !key.starts_with("controlpoint"));
            }
            self.loader.clamp_rope(child["renderer"][0]["name"] == "rope", &child_material, &mut style);
            if let Some(mut c) = System::new(child, &inherited, id as u64 + 1000 + i as u64, self.live) {
                c.aspect = style.texture.h as f32 / style.texture.w as f32;
                c.frames = style.sheet.len().max(1);
                c.deep = self.deep;
                let origin = vec3(&link["origin"], [0.0; 3]);
                let probability = link["probability"].as_f64().unwrap_or(1.0) as f32;
                // Sprites name their style by the child's place among those attached.
                system.attach(c, spawn, [origin[0], origin[1], if self.deep { origin[2] } else { 0.0 }], probability);
                system.link(&link);
                styles.push(style);
            }
        }
        self.animated += 1;
        let mut cloud = Item::Cloud(Cloud {
            id,
            hidden: false,
            start,
            source: depends_on(object, true).next(),
            looked: Default::default(),
            hits: depends_on(object, false).collect(),
            stood: RefCell::default(),
            system,
            styles,
            origin: [0.0; 2],
            scale: [1.0; 2],
            angle: 0.0,
            depth: at.parallax_depth,
            from: [0.0; 2],
            world: self.deep.then(|| place_of(&self.objects, object)),
            at,
        });
        self.arrange(&mut cloud);
        match cloud {
            Item::Cloud(c) => Some(c),
            _ => None,
        }
    }
}

struct Built {
    renderer: Renderer,
    /// What the scripts asked for at the start and the renderer cannot do.
    started: Vec<Change>,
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
    let grade = Grade::of(&settings);
    let files = Files { pkg: crate::pkg::read_entries(&path)?, assets: assets_dir(), settings };
    let root = files.json("scene.json").or_else(|| files.json("gifscene.json")).context("no scene.json")?;
    let objects: HashMap<i64, Value> =
        root["objects"].as_array().into_iter().flatten().filter_map(|o| Some((o["id"].as_i64()?, o.clone()))).collect();

    let (cw, ch) = match (scene.canvas_width, scene.canvas_height) {
        // The places of a 3D scene are no points of a picture.
        (0, _) | (_, 0) if is_deep(&root["general"]) => (1920.0, 1080.0),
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

    let gpu = Rc::new(Gpu::new()?);
    // Without bloom, light brighter than white would only be cut off at the end.
    gpu.hdr.set(quality.ultra && is_hdr(&root["general"]) && asks_for_bloom(&root["general"]));
    let canvas = gpu.target(even(cw * k), even(ch * k))?;
    let white = gpu.texture(1, 1, Some(&[255; 4]), true)?;
    let put_shader = ["#version 130\n", READY, PUT].concat();
    let put = gpu.program(
        &format!("#version 130\nin vec3 a_Position; in vec2 a_TexCoord; out vec2 v_uv; uniform vec2 u_uv;\n{PLACE}{JOINED}void main() {{ v_uv = vec2(a_TexCoord.x, u_uv.x + a_TexCoord.y * u_uv.y); gl_Position = vec4(joined(a_TexCoord) / u_canvas * 2.0 - 1.0, 0.0, 1.0); }}"),
        &put_shader,
    )?;
    let grab = gpu.program(
        &format!("#version 130\nin vec3 a_Position; in vec2 a_TexCoord; out vec2 v_uv;\n{PLACE}void main() {{ v_uv = place(a_TexCoord) / u_canvas; gl_Position = vec4(a_Position.xy, 0.0, 1.0); }}"),
        "#version 130\nuniform sampler2D g_Texture0; in vec2 v_uv;\nvoid main() { gl_FragColor = texture2D(g_Texture0, v_uv); }",
    )?;

    let bend = gpu.program(
        &format!("#version 130\nin vec3 a_Position; in vec2 a_TexCoord; out vec2 v_uv; out vec2 v_turn; uniform vec2 u_uv;\n{PLACE}{JOINED}void main() {{ v_uv = vec2(a_TexCoord.x, u_uv.x + a_TexCoord.y * u_uv.y); v_turn = vec2(cos(u_angle), sin(u_angle)); gl_Position = vec4(joined(a_TexCoord) / u_canvas * 2.0 - 1.0, 0.0, 1.0); }}"),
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
    let same = gpu.program(
        WHOLE,
        "#version 130\nuniform sampler2D g_Texture0; in vec2 v_uv;\nvoid main() { gl_FragColor = texture2D(g_Texture0, v_uv); }",
    )?;
    let covering = gpu.program(WHOLE, "#version 130\nuniform vec4 u_colour;\nvoid main() { gl_FragColor = u_colour; }")?;
    let behind = gpu.target(canvas.tex.w, canvas.tex.h)?;
    let black = gpu.texture(1, 1, Some(&[0, 0, 0, 255]), true)?;
    let mix = gpu.program(
        &format!("#version 130\nin vec3 a_Position; in vec2 a_TexCoord; out vec2 v_uv; uniform vec2 u_uv;\n{PLACE}void main() {{ v_uv = a_TexCoord; gl_Position = vec4(place(a_TexCoord) / u_canvas * 2.0 - 1.0, 0.0, 1.0); }}"),
        MIX,
    )?;
    let warp = warp();
    let spaced = [gpu.program(SPACE, &foggy(&fading(&put_shader)))?, gpu.program(SPACE, &foggy(&fading(MIX)))?];
    let corners = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]].map(|[u, v]| [u, v, 0.0, u, v]);
    let square = gpu.mesh(corners.as_flattened(), 5, &[(0, 3, 0), (1, 2, 3)], &[0, 1, 2, 2, 1, 3])?;
    let warped = [gpu.program(&warp, &fading(&put_shader))?, gpu.program(&warp, &fading(MIX))?];
    // A script may switch it on later.
    let fogs = [0, 1].map(|i| FOGS[i].is_on(&root["general"]) || root["objects"].to_string().contains(FOGS[i].name));
    let hazy = if fogs.contains(&true) && scene.canvas_width > 0 && scene.canvas_height > 0 {
        let warp = warp.replacen("void main() {", "out vec3 v_at; uniform mat4 u_scene; void main() {", 1).replacen(
            "place(a_Position.xy) / u_canvas",
            "at / u_canvas",
            1,
        );
        let warp =
            warp.replacen("gl_Position =", "vec2 at = place(a_Position.xy); v_at = (u_scene * vec4(at, 0.0, 1.0)).xyz; gl_Position =", 1);
        Some([gpu.program(&warp, &foggy(&fading(&put_shader)))?, gpu.program(&warp, &foggy(&fading(MIX)))?])
    } else {
        None
    };
    let misty = if hazy.is_some() {
        let vert = format!("#version 130\nin vec3 a_Position; in vec2 a_TexCoord; out vec2 v_uv; out vec3 v_at; uniform vec2 u_uv; uniform mat4 u_scene;\n{PLACE}{JOINED}void main() {{ v_uv = vec2(a_TexCoord.x, u_uv.x + a_TexCoord.y * u_uv.y); vec2 at = joined(a_TexCoord); v_at = (u_scene * vec4(at, 0.0, 1.0)).xyz; gl_Position = vec4(at / u_canvas * 2.0 - 1.0, 0.0, 1.0); }}");
        // Particles also fade in it, as `ApplyFogAlpha` of Wallpaper Engine has it.
        let frag = foggy(&put_shader).replacen(
            "clamp(c.a, 0.0, 1.0)",
            "clamp(c.a * (1.0 - pow(clamp(max(thick.x, thick.y), 0.0, 1.0), 2.0)), 0.0, 1.0)",
            1,
        );
        Some(gpu.program(&vert, &frag)?)
    } else {
        None
    };
    let chosen = files.settings.clone();
    let loader = Loader {
        kinds: light::KINDS
            .map(|k| objects.values().filter(|o| o["light"].is_string() && Lamp::kind_of(o) == (k.0, false)).count().min(light::MOST)),
        fogs,
        gpu: gpu.clone(),
        files,
        folder: folder.clone(),
        original: original.to_path_buf(),
        textures: HashMap::new(),
        sheets: HashMap::new(),
        films: Films::new(gpu.clone(), &path, assets_dir(), chosen, quality.fps, (canvas.tex.w, canvas.tex.h)),
        white,
        black,
        empty: gpu.texture(1, 1, Some(&[0; 4]), false)?,
    };
    let dot = soft_dot(&gpu)?;
    let scripted = root["objects"].as_array().into_iter().flatten().any(|o| !crate::clock::is_clock(o) && moves(o))
        || live && crate::script::has_scripts(&root["objects"])
        // Scripts keep the time of such cameras.
        || crate::script::has_cameras(&root["objects"])
        || shared_flights(&loader.files, &root).is_some()
        || moves(&root["general"])
        || !moving_materials(&loader.files).is_empty();
    let mut stage = Stage {
        gpu: gpu.clone(),
        loader,
        scene,
        objects,
        made: HashMap::new(),
        look: root["camera"].clone(),
        k,
        cw,
        ch,
        canvas,
        dot,
        live,
        scripted,
        deep: is_deep(&root["general"]),
        version: root["version"].clone(),
        pictures: HashMap::new(),
        film_of: HashMap::new(),
        skeletons: HashMap::new(),
        fonts: HashMap::new(),
        spare_fonts: Vec::new(),
        asked_for: HashSet::new(),
        asked_for_pictures: false,
        skipped: Vec::new(),
        animated: 0,
        loop_period: 0.0,
    };
    // Layers used as masks by others are made even when they are hidden.
    let used: HashSet<i64> = root["objects"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|o| o["effects"].as_array().into_iter().flatten().map(move |e| (o, e)))
        .flat_map(|(o, e)| e["passes"].as_array().into_iter().flatten().map(move |p| (o, p)))
        .flat_map(|(o, p)| p["textures"].as_array().into_iter().flatten().map(move |t| (o, t)))
        .filter_map(|(o, t)| composite(t.as_str()?).filter(|id| o["id"].as_i64() != Some(*id)))
        // Those that models show.
        .chain(shown_on_models(&stage.loader.files))
        // And those that lamps throw.
        .chain(root["objects"].as_array().into_iter().flatten().filter_map(|o| composite(o["cookie"].as_str()?)))
        // And those that particles come out of.
        .chain(depends(&root["objects"], true))
        .collect();
    let struck: HashSet<i64> = depends(&root["objects"], false).collect();
    // In the order of the scene, which is the drawing order.
    let mut items: Vec<(usize, Item)> = Vec::new();
    let mut pictures = stage.scene.layers.clone().into_iter();
    for (index, object) in root["objects"].as_array().into_iter().flatten().enumerate() {
        let id = object["id"].as_i64().unwrap_or(-1);
        let item = if let Some(layer) = object["image"].as_str().and_then(|_| pictures.next()) {
            stage.image(&layer, object, used.contains(&id))?.map(Item::Layer)
        } else if object["particle"].is_string() {
            stage.cloud(object["id"].as_i64().unwrap_or(index as i64), object, 0.0).map(Item::Cloud)
        } else if object["shape"] == "quad" {
            stage.quad(object, used.contains(&id))?.map(Item::Layer)
        } else if !object["text"].is_null() && (live || !crate::clock::is_clock(object)) {
            stage.writing(object, used.contains(&id))?.map(Item::Layer)
        } else {
            None
        };
        items.extend(item.map(|i| (index, i)));
    }
    let mut camera = None;
    for (index, object) in root["objects"].as_array().into_iter().flatten().enumerate() {
        let Some(file) = object["model"].as_str().filter(|f| f.ends_with(".mdl")) else { continue };
        let name = object["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(file);
        // A script may show it later.
        if !scripted && object_matrix(&stage.objects, object).is_none() {
            continue;
        }
        let meshes = match stage.loader.files.get(file).with_context(|| format!("missing {file}")).and_then(|d| model::parse(&d)) {
            Ok(m) => m,
            Err(err) => {
                stage.skipped.push(format!("{name}: {err:#}"));
                continue;
            }
        };
        let Some(mut model) = stage.solid(object, &meshes, None) else { continue };
        if struck.contains(&model.id) {
            model.shell = shell_of(&meshes);
        }
        if camera.is_none() {
            gpu.add_depth(canvas)?;
            camera = Some(scene_camera(&root, &stage.loader.files, &stage.scene, cw, ch));
        }
        // Even a still model needs the video: the still picture cannot draw it.
        stage.animated += 1;
        items.push((index, Item::Model(model)));
    }
    // What lies along a path needs the video even when it is still, and in a 3D scene the camera.
    let laid = root["objects"].as_array().into_iter().flatten().filter(|o| !o["pathdeform"].is_null()).count();
    stage.animated += laid;
    let standing = if stage.deep {
        // Without it only the particles are missing.
        Standing::new(&gpu).inspect_err(|e| log::warn!("no particles in this 3D scene: {e:#}")).ok()
    } else {
        None
    };
    // The still picture of a 3D scene knows no depth.
    stage.animated += items.iter().filter(|i| matches!(&i.1, Item::Layer(l) if l.world.is_some())).count();
    let bent = laid > 0 && (stage.scene.canvas_width == 0 || stage.scene.canvas_height == 0);
    if camera.is_none() && (bent || items.iter().any(|i| i.1.stands())) {
        gpu.add_depth(canvas)?;
        camera = Some(scene_camera(&root, &stage.loader.files, &stage.scene, cw, ch));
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
        bail!("no layer could be drawn ({})", stage.skipped.join("; "));
    }
    let bg = stage.scene.background;
    let background = [bg[0], bg[1], bg[2], 1.0];
    let shake = Shake::of(&root["general"]);
    let zoom = crate::script::zoom_of(&root["general"]);
    let lamps = lights_of(&stage.objects);
    let cookies = stage.cookies_of(&lamps);
    let all = root["objects"].as_array().into_iter().flatten().filter(|o| !o["pathfollow"].is_null());
    let followers: Vec<(i64, [f32; 3])> = all.filter_map(|o| Some((o["id"].as_i64()?, vec3(&o["angles"], [0.0; 3])))).collect();
    let (animated, loop_period, skipped) = (
        stage.animated + stage.loader.films.count() + shake.is_some() as usize + moves(&root["general"]) as usize
            // The still picture of a scene is made elsewhere, without them.
            + grade.is_some() as usize
            + (zoom != 1.0) as usize,
        stage.loop_period.max(stage.loader.films.period()),
        std::mem::take(&mut stage.skipped),
    );
    // Only a scene drawn live can be heard from its places.
    let sounds = if live { crate::sound::spatial(&root) } else { Vec::new() };
    let ear = (!sounds.is_empty() && camera.is_none()).then(|| scene_camera(&root, &stage.loader.files, &stage.scene, cw, ch));
    if !scripted {
        // Nothing more will be made from the files.
        stage.scene.texture_data.clear();
        stage.loader.files.pkg.clear();
        stage.pictures.clear();
    }
    let bloom = Bloom::of(&gpu, &root["general"], canvas)?;
    let colours = grade.map(|g| Colours::of(&gpu, g, canvas)).transpose()?;
    let ultra = quality.ultra;
    let samples = quality.samples.min(gpu.most_samples());
    let mut built = Built {
        renderer: Renderer {
            stage,
            scripts: None,
            covers: [None; 2],
            frame_of: HashMap::new(),
            mix,
            warped,
            hazy,
            misty,
            spaced,
            square,
            fps: quality.fps,
            pointer: std::cell::Cell::new([0.5, 0.5]),
            pointer_last: std::cell::Cell::new([0.5, 0.5]),
            has_pointer: std::cell::Cell::new(false),
            unmoved: Default::default(),
            pace: None,
            parallax: Parallax::of(&root["general"]),
            shake,
            shake_period: WRAP,
            swing: Default::default(),
            delay: parallax_delay(&root["general"]),
            gpu,
            items,
            canvas: Cell::new(canvas),
            rooms: RefCell::default(),
            gathering: Cell::default(),
            within: Cell::default(),
            background,
            general: root["general"].clone(),
            put,
            grab,
            same,
            plain: covering,
            bend,
            standing,
            behind,
            camera,
            shot: None,
            zoom,
            lamps,
            cookies,
            shades: None,
            ultra: false,
            samples,
            followers,
            thrown: Default::default(),
            kept: None,
            far: None,
            stale: Default::default(),
            glass: None,
            masks: None,
            reflection,
            bloom,
            colours,
            audio: RefCell::new(vec![0.0; crate::audio::VALUES]),
            sounds,
            ear,
        },
        animated,
        loop_period,
        skipped,
        started: Vec::new(),
    };
    built.renderer.ultra = ultra;
    built.renderer.need_shades();
    built.renderer.need_glass();
    built.renderer.need_masks();
    built.renderer.need_far();
    built.renderer.keep();
    if !built.renderer.followers.is_empty() {
        built.renderer.go_along_paths();
        let r = &mut built.renderer;
        r.items.iter_mut().for_each(|i| r.stage.arrange(i));
    }
    if scripted {
        // A video starts at a whole second, so what follows the seconds joins up in its loop.
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let clock = (!live).then_some(now as f64 * 1000.0);
        let stored = if live { read_stored(original) } else { Value::Null };
        built.started = built.renderer.start_scripts(&root, clock, stored);
        if built.renderer.scripts.is_some() {
            built.animated += 1;
        }
    }
    Ok(built)
}

/// What the scripts of a scene keep between runs (`localStorage`).
fn stored_file(original: &Path) -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("wallkiln/storage").join(format!("{}.json", scene_id(original))))
}

fn read_stored(original: &Path) -> Value {
    stored_file(original).and_then(|f| std::fs::read(f).ok()).and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or(Value::Null)
}

/// Whether this process draws for the screensaver of Plasma (`wallkiln-play` starts it so).
fn is_screensaver() -> bool {
    std::env::var_os("WALLKILN_PLAY_KIND").is_some_and(|k| k == "saver")
}

/// Where an object of the scene sits in the 3D world, through its parents;
/// `None` when it or a parent is hidden.
fn object_matrix(objects: &HashMap<i64, Value>, object: &Value) -> Option<Mat> {
    let parent = |o: &Value| o["parent"].as_i64().and_then(|p| objects.get(&p));
    let seen = |o: &Value| o["visible"].as_bool().or_else(|| o["visible"]["value"].as_bool()).unwrap_or(true);
    let hidden = std::iter::successors(Some(object), |o| parent(o)).take(DEEPEST).any(|o| !seen(o));
    (!hidden).then(|| place_of(objects, object))
}

/// Whether an object or one that it belongs to is among `moved`.
fn goes_with(objects: &HashMap<i64, Value>, id: i64, moved: &HashSet<i64>) -> bool {
    let parent = |id: &i64| objects.get(id)?["parent"].as_i64();
    !moved.is_empty() && std::iter::successors(Some(id), parent).take(DEEPEST).any(|id| moved.contains(&id))
}

/// Where an object is among those next to it, or seen from its parent when it is fixed to a bone of that.
fn local_place(object: &Value) -> Mat {
    let [x, y, z] = vec3(&object["origin"], [0.0; 3]);
    let [sx, sy, sz] = vec3(&object["scale"], [1.0; 3]);
    let [ax, ay, az] = vec3(&object["angles"], [0.0; 3]);
    let own = model::mul(&model::translate(x, y, z), &model::mul(&model::rotate(ax, ay, az), &model::scale(sx, sy, sz)));
    let Some(hook) = object["hooked"].as_array() else { return own };
    let hook: Mat = std::array::from_fn(|i| hook.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32);
    model::mul(&hook, &own)
}

/// The same for what may be hidden.
fn place_of(objects: &HashMap<i64, Value>, object: &Value) -> Mat {
    let mut m = model::IDENTITY;
    let mut current = object;
    for _ in 0..DEEPEST {
        m = model::mul(&local_place(current), &m);
        match current["parent"].as_i64().and_then(|p| objects.get(&p)) {
            Some(p) => current = p,
            None => break,
        }
    }
    m
}

impl Camera {
    /// The flight at a moment, the time within it, and how long it lasts. They follow each other, over and over.
    fn flight(&self, time: f32) -> Option<(&[Look], f32, f32)> {
        let all = self.path.as_deref()?;
        if all.len() < 2 {
            return Some((&all.first()?.looks, time, f32::INFINITY));
        }
        let mut left = time.max(0.0) % all.iter().map(|f| f.length).sum::<f32>();
        let one = all.iter().find(|f| {
            let here = left < f.length;
            left -= if here { 0.0 } else { f.length };
            here
        });
        one.or(all.last()).map(|f| (&f.looks[..], left, f.length))
    }

    /// How much of the picture is covered at a moment because the camera is about to leave, or has just come.
    fn covered(&self, time: f32) -> f32 {
        match (self.flight(time), &self.path) {
            (Some((_, at, length)), Some(all)) if all.len() > 1 => {
                // Nothing goes before the very first picture.
                let come = if time < all[0].length { 1.0 } else { at / CAMERA_FADE };
                1.0 - come.min((length - at) / CAMERA_FADE).clamp(0.0, 1.0)
            }
            _ => 0.0,
        }
    }

    /// View matrix, eye, right and up at a moment of the camera's path.
    fn view(&self, time: f32) -> (Mat, [f32; 3], [f32; 3], [f32; 3]) {
        let Some((path, time, _)) = self.flight(time) else {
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

/// How many flights of the camera a scene has: with more than one it is drawn live, as no video lasts that long.
pub fn flights(files: &Files, root: &Value) -> usize {
    shared_flights(files, root).map_or_else(|| camera_path(files, &root["camera"]).len(), |f| f.len())
}

/// The flights of a 3D scene's own camera when one of them goes by a clock that the scene has for several
/// animations. Scripts may stop and turn that clock, so the prelude keeps the time of all these flights then.
/// That they name their clock as the paths of cameras that are layers do is a guess.
fn shared_flights(files: &Files, root: &Value) -> Option<Vec<Value>> {
    let clocks = shared_animations(root).as_array().filter(|_| is_deep(&root["general"]))?;
    let name = |v: &Value| match plain(v) {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    };
    let shared = |v: &Value| {
        let id = name(&v["globalanimation"]);
        plain(&v["scope"]) == "global" && id.is_some() && clocks.iter().any(|c| name(&c["id"]) == id)
    };
    let all = camera_paths(files, &root["camera"]);
    all.iter().any(|p| shared(p) || shared(&p["animation"])).then_some(all)
}

/// The paths of a camera that is a layer: written in the scene, or in files like those of the scene's own camera.
pub fn camera_paths(files: &Files, object: &Value) -> Vec<Value> {
    let listed = object["paths"].as_array().cloned().unwrap_or_default();
    let all = listed.into_iter().chain([object["paths"].clone(), object["path"].clone()]);
    all.flat_map(|p| match p.as_str() {
        Some(file) => files.json(file).and_then(|f| f["paths"].as_array().cloned()).unwrap_or_default(),
        None if p.is_object() => vec![p],
        None => Vec::new(),
    })
    .collect()
}

/// The animations that several values of a scene share. Where a scene keeps them is a guess: next to
/// its camera and objects, or among its settings.
fn shared_animations(root: &Value) -> &Value {
    [&root["globalanimations"], &root["general"]["globalanimations"]].into_iter().find(|l| l.is_array()).unwrap_or(&Value::Null)
}

/// The picture of a text, its size in units of the scene, its letters, and whether its colours are in it.
type Written = (Tex, (f32, f32), Vec<text::Letter>, bool);

/// How a layer is drawn that may lie along a path.
enum Bent {
    No,
    /// Its triangles, and how far to the front its path is.
    Along(MeshBuf, f32),
    /// Nothing of it is on the path yet.
    Gone,
}

fn moved_by(m: &Mat, p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r])
}

/// The mouse at `pointer` (0..1 over the picture) in the units of something that stands at `world` and is
/// seen through `see`: as far away as it stands, so not in its plane when that is seen from above or aside.
fn under_mouse(see: &Mat, world: &Mat, pointer: [f32; 2]) -> [f32; 3] {
    let whole = |m: &Mat, p: [f32; 4]| -> [f32; 4] { std::array::from_fn(|r| (0..4).map(|i| m[i * 4 + r] * p[i]).sum()) };
    let [_, _, z, w] = whole(see, [world[12], world[13], world[14], 1.0]);
    let [x, y] = pointer.map(|p| (p * 2.0 - 1.0) * w);
    let [x, y, z, w] = whole(&model::inverse(see), [x, y, z, w]);
    model::put(&model::inverse(world), [x / w, y / w, z / w])
}

/// The angles of a thing that looks along a path, whose way there is `way`, seen from the parent of the thing. It turns in the
/// plane of the path, which may itself lie in a 3D scene in any way: one that runs over the ground has its front up. That
/// the thing does not lean when the path leaves that plane is a guess.
fn aligned(own: [f32; 3], way: [f32; 3], path: &Mat, parent: &Mat) -> [f32; 3] {
    let turn = |m: &Mat| -> Mat {
        let side = |c: usize| model::normalize([m[c * 4], m[c * 4 + 1], m[c * 4 + 2]]);
        let ([a, b, c], [d, e, f], [g, h, i]) = (side(0), side(1), side(2));
        [a, b, c, 0.0, d, e, f, 0.0, g, h, i, 0.0, 0.0, 0.0, 0.0, 1.0]
    };
    let (path, parent) = (turn(path), turn(parent));
    let upright = |m: &Mat| (m[10] - 1.0).abs() < 1e-5;
    if upright(&path) && upright(&parent) {
        return [own[0], own[1], own[2] + way[1].atan2(way[0])];
    }
    let from_path = model::mul(&model::inverse(&parent), &path);
    let [x, y, _] = model::put(&model::inverse(&from_path), way);
    let m = model::mul(&model::mul(&from_path, &model::rotate(0.0, 0.0, y.atan2(x))), &model::rotate(own[0], own[1], own[2]));
    // Back to angles about x, y and z, applied in that order.
    if m[2].abs() > 0.99999 {
        return [(-m[9]).atan2(m[5]), (-m[2]).clamp(-1.0, 1.0).asin(), 0.0];
    }
    [m[6].atan2(m[10]), (-m[2]).asin(), m[1].atan2(m[0])]
}

/// A direction, without the place of the matrix.
fn turned_by(m: &Mat, p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2])
}

/// The path of an object, in units of the scene.
fn curve_of(objects: &HashMap<i64, Value>, id: i64) -> Option<Curve> {
    let o = objects.get(&id)?;
    let m = place_of(objects, o);
    Curve::of(&o["path"])?.map(|p| moved_by(&m, p))
}

/// The layers whose pictures materials take for textures, as models do. Effects name theirs in the scene.
fn shown_on_models(files: &Files) -> Vec<i64> {
    let materials = files.pkg.iter().filter(|f| f.0.starts_with("materials/") && f.0.ends_with(".json"));
    let named = materials.filter(|f| f.1.windows(23).any(|w| w == b"_rt_imageLayerComposite"));
    let passes = named.filter_map(|f| files.json(f.0)).flat_map(|m| m["passes"].as_array().cloned().unwrap_or_default());
    passes.flat_map(|p| p["textures"].as_array().cloned().unwrap_or_default()).filter_map(|t| composite(t.as_str()?)).collect()
}

/// What particle systems among `objects` depend on: layers they come out of, or anything else (models they hit).
fn depends(objects: &Value, pictures: bool) -> impl Iterator<Item = i64> + '_ {
    let systems = objects.as_array().into_iter().flatten().filter(|o| o["particle"].is_string());
    systems.flat_map(move |o| depends_on(o, pictures))
}

fn depends_on(object: &Value, pictures: bool) -> impl Iterator<Item = i64> + '_ {
    let all = object["dependencies"].as_array().into_iter().flatten();
    all.filter(move |d| (d["type"] == "emitterimage") == pictures).filter_map(|d| d["id"].as_i64())
}

/// The triangles of a model and where they look.
fn shell_of(meshes: &[model::Mesh]) -> Vec<([[f32; 3]; 3], [f32; 3])> {
    let mut out = Vec::new();
    for m in meshes {
        let part = |i: u32, at: usize| -> [f32; 3] { std::array::from_fn(|k| m.vertices[i as usize * m.layout.stride + at + k]) };
        for t in m.indices.as_chunks::<3>().0 {
            let corners = [part(t[0], 0), part(t[1], 0), part(t[2], 0)];
            let less = |a: [f32; 3], b: [f32; 3]| [0, 1, 2].map(|i| a[i] - b[i]);
            let front = match m.layout.normal {
                Some(at) => t.iter().map(|i| part(*i, at)).fold([0.0; 3], |s, n| [0, 1, 2].map(|i| s[i] + n[i])),
                None => crate::swarm::cross(less(corners[1], corners[0]), less(corners[2], corners[0])),
            };
            out.push((corners, front));
        }
    }
    out
}

/// The camera's recorded flights (`camera.paths`), or where it stands.
fn camera_path(files: &Files, camera: &Value) -> Vec<Flight> {
    let look = |t: &Value, time: f32| Look {
        time,
        eye: vec3(&t["eye"], [0.0, 0.0, 1.0]),
        center: vec3(&t["center"], [0.0; 3]),
        up: vec3(&t["up"], [0.0, 1.0, 0.0]),
    };
    let number = |v: &Value| numbers(v).first().copied().filter(|n| n.is_finite());
    let written = camera["paths"].as_array().into_iter().flatten().filter_map(|p| files.json(p.as_str()?));
    let paths = written.flat_map(|f| f["paths"].as_array().cloned().unwrap_or_default());
    let path: Vec<Flight> = paths
        .filter_map(|p| {
            let looks: Vec<Look> = p["transforms"].as_array()?.iter().map(|t| look(t, number(&t["timestamp"]).unwrap_or(0.0))).collect();
            let length = number(&p["duration"]).unwrap_or(0.0).max(looks.last()?.time).max(0.1);
            Some(Flight { looks, length })
        })
        .collect();
    if path.is_empty() {
        vec![Flight { looks: vec![look(camera, 0.0)], length: 0.0 }]
    } else {
        path
    }
}

/// Pictures are stored top row first, so the world is drawn upside down.
fn upside_down(proj: &Mat) -> Mat {
    model::mul(&model::scale(1.0, -1.0, 1.0), proj)
}

/// Whether an object lies along a path.
fn is_bent(object: &Value) -> bool {
    plain(&object["pathdeform"]).as_bool() == Some(true)
}

/// Whether a scene is not drawn in pixels but in 3D, with perspective.
fn is_deep(general: &Value) -> bool {
    plain(&general["orthogonalprojection"]).is_null()
}

/// Whether a picture is turned out of the plane of the scene.
fn is_tilted(object: &Value) -> bool {
    numbers(&object["angles"]).iter().take(2).any(|a| a.sin().abs() > 1e-3 || a.cos() < 0.0)
}

/// How wide a flat scene sees what is drawn with depth in it. Wallpaper Engine takes 95 degrees when the scene does not say.
fn flat_fov(general: &Value) -> f32 {
    numbers(&general["perspectiveoverridefov"]).first().copied().unwrap_or(95.0).clamp(1.0, 170.0)
}

/// What turns a value of the depth buffer into a distance, as shaders take it (`g_DepthLinearizeParams`):
/// (value * z + w) / (value * x + y).
fn straight(proj: &Mat) -> [f32; 4] {
    // The projection gives a * z + b, over -z when it has perspective; the buffer keeps half of it and a half.
    let (a, b) = (proj[10], proj[14]);
    if proj[11] == 0.0 {
        return [0.0, a, -2.0, 1.0 + b];
    }
    [2.0, a - 1.0, 0.0, b]
}

/// A ball of something that stands where `m` says.
fn ball_in(m: &Mat, (middle, radius): ([f32; 3], f32)) -> ([f32; 3], f32) {
    let long = |i: usize| (m[i] * m[i] + m[i + 1] * m[i + 1] + m[i + 2] * m[i + 2]).sqrt();
    (model::put(m, middle), radius * long(0).max(long(4)).max(long(8)))
}

/// The view of a 3D scene by its settings. A camera may have a field of view of its own.
fn perspective(general: &Value, fov: Option<f32>, w: f32, h: f32) -> Mat {
    let number = |k: &str, d: f32| numbers(&general[k]).first().copied().unwrap_or(d);
    let fov = fov.map_or_else(|| number("fov", 50.0), |f| f.clamp(1.0, 170.0));
    upside_down(&model::perspective(fov, w / h, number("nearz", 0.01), number("farz", 10000.0)))
}

/// The lamps among the objects of a scene that are switched on.
fn lights_of(objects: &HashMap<i64, Value>) -> Vec<Lamp> {
    let mut all: Vec<_> = objects.iter().filter(|o| o.1["light"].is_string()).collect();
    all.sort_by_key(|o| *o.0);
    all.into_iter().filter_map(|(_, o)| Some(Lamp::of(o, &object_matrix(objects, o)?))).collect()
}

/// The scene's camera: a flat one over the canvas when the scene is drawn in
/// pixels, otherwise a perspective one from `camera`.
fn scene_camera(root: &Value, files: &Files, scene: &ScenePkg, w: f32, h: f32) -> Camera {
    let general = &root["general"];
    let flat = scene.canvas_width > 0 && scene.canvas_height > 0;
    let (proj, path) = if flat {
        (upside_down(&model::ortho(0.0, w, 0.0, h, -10000.0, 10000.0)), None)
    } else {
        (perspective(general, None, w, h), Some(camera_path(files, &root["camera"])))
    };
    Camera { proj, path, ambient: vec3(&general["ambientcolor"], [0.3; 3]), skylight: vec3(&general["skylightcolor"], [0.3; 3]) }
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
    let mut built = build(folder, quality, false)?;
    if built.animated == 0 {
        return Ok(None);
    }
    let r = &mut built.renderer;
    let (w, h) = (r.canvas.get().tex.w, r.canvas.get().tex.h);
    let mut frames = (seconds * fps).max(fade * 2);
    // Whole cycles of a GIF, so that its loop joins the video's loop.
    if built.loop_period > 0.0 {
        let cycle = built.loop_period * fps as f32;
        frames = ((frames as f32 / cycle).round().max(1.0) * cycle).round().max((fade * 2) as f32) as u32;
    }
    r.shake_period = frames as f32 / fps as f32;
    // Scripts remember what they did, so frames are drawn in their order.
    let mut at = |i: u32| {
        r.step(&crate::script::Input { dt: 1.0 / fps as f32, time: i as f32 / fps as f32, ..Default::default() });
        if i == 0 {
            r.warm_up();
        }
        r.frame(i as f32 / fps as f32);
        let mut px = vec![0u8; (w * h * 4) as usize];
        r.gpu.read(r.canvas.get(), &mut px);
        px
    };
    // The video begins after these; its end fades into them, so that it goes
    // on where it began.
    // The window that started this reads these lines to draw its progress bar.
    let report = std::env::var_os("WALLKILN_PROGRESS").is_some();
    let mut shown = None;
    let mut progress = |drawn: u32| {
        let percent = drawn * 100 / (fade + frames);
        if report && shown != Some(percent) {
            shown = Some(percent);
            // The window may be closed meanwhile; the render goes on without it.
            let _ = writeln!(std::io::stderr(), "progress {percent}");
        }
    };
    progress(0);
    let mut head: Vec<Vec<u8>> = Vec::with_capacity(fade as usize);
    for i in 0..fade {
        head.push(at(i));
        progress(i + 1);
    }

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
    for i in 0..frames {
        let mut px = at(fade + i);
        progress(fade + i + 1);
        if let Some(begin) = (fade + i).checked_sub(frames).and_then(|j| head.get(j as usize).map(|h| (j, h))) {
            let new = begin.0 * 256 / fade;
            for (p, n) in px.iter_mut().zip(begin.1) {
                *p = ((*n as u32 * new + *p as u32 * (256 - new)) >> 8) as u8;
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
#[cfg(unix)]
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
    /// Written by the viewer: how often the left button went down, and up.
    pub const PRESSES_AT: u64 = 32;
    pub const RELEASES_AT: u64 = 36;
    /// Written by the viewer: how loud spatialised sounds are to be, an f32 of 0..1. Only a viewer that
    /// leaves them to this process writes more than 0.
    pub const VOLUME_AT: u64 = 40;
    /// How far to step back from other work (`ease.rs`).
    pub const EASE_AT: u64 = 44;
    pub const DATA_AT: u64 = 64;
}

/// The spatialised sounds of a scene, which Plasma leaves to the process that draws it: only this one
/// knows where they are. Nothing plays until the viewer says how loud.
#[cfg(unix)]
struct Placed {
    /// The description by `sound::tracks` of these sounds alone; empty without one, or without mpv.
    tracks: String,
    output: String,
    jukebox: Option<crate::jukebox::Jukebox>,
}

#[cfg(unix)]
impl Placed {
    /// Without a `folder` there are none.
    fn of(folder: Option<&Path>) -> Placed {
        let all = folder.map_or(Ok(None), |f| sounds_dir().and_then(|d| crate::sound::tracks(f, &d.join(scene_id(f)))));
        let all: Vec<Value> = match all {
            Ok(text) => text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default(),
            Err(e) => {
                log::warn!("the sounds cannot be played: {e:#}");
                Vec::new()
            }
        };
        let placed: Vec<Value> = all.into_iter().filter(|t| t["spatial"] == true).collect();
        let tracks = if placed.is_empty() { String::new() } else { Value::Array(placed).to_string() };
        // The settings name the output as PulseAudio does.
        let output = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default().sound_output;
        let output = if output.is_empty() { output } else { format!("pulse/{output}") };
        Placed { tracks, output, jukebox: None }
    }

    /// `volume` of the viewer; `heard`: where the sounds are heard from now.
    fn keep(&mut self, volume: f32, heard: impl FnOnce() -> Vec<(i64, [f32; 2])>) {
        if self.tracks.is_empty() || volume.is_nan() || volume <= 0.0 {
            // As in Plasma the sounds begin anew when sound is turned on.
            self.jukebox = None;
            return;
        }
        if self.jukebox.is_none() {
            self.jukebox = crate::jukebox::Jukebox::start(&self.tracks, &self.output);
        }
        if let Some(j) = &self.jukebox {
            j.heard(heard().into_iter().map(|(id, both)| (id, both.map(|c| c * volume.min(1.0)))).collect());
        }
    }

    fn rest(&mut self, rests: bool) {
        if let Some(j) = &self.jukebox {
            j.rest(rests);
        }
    }

    fn command(&self, layer: i64, what: &str) {
        if let Some(j) = &self.jukebox {
            j.command(layer, what);
        }
    }
}

/// The time of a live scene: the clock's since it started, faster or slower as the user set the speed.
struct Clock {
    /// Finer than what is drawn with: after days a frame is less than the steps of an `f32`.
    time: f64,
    last: std::time::Instant,
}

impl Clock {
    fn new(now: std::time::Instant) -> Clock {
        Clock { time: 0.0, last: now }
    }

    fn tick(&mut self, now: std::time::Instant, rate: f32) -> f32 {
        self.time += now.duration_since(self.last).as_secs_f64() * f64::from(rate);
        self.last = now;
        // Particle numbers grow with time and lose precision in f32 after
        // about an hour of a busy system: start over every half hour.
        (self.time % f64::from(WRAP)) as f32
    }
}

/// Where the picture of a scene lies in a window of `window` pixels: left, top, width and height.
#[cfg(windows)]
fn lies(shown: &crate::showing::Showing, window: (i32, i32), canvas: (f32, f32)) -> [f32; 4] {
    let window = [f64::from(window.0), f64::from(window.1)];
    let source = [f64::from(canvas.0), f64::from(canvas.1)];
    crate::showing::place(window, source, &shown.align, shown.x, shown.y).map(|v| v as f32)
}

/// How long a live scene was drawn, without pauses.
struct Played {
    /// Finer than the others: after days a frame is less than the steps of an `f32`.
    time: f64,
    last: std::time::Instant,
}

impl Played {
    fn new(now: std::time::Instant) -> Played {
        Played { time: 0.0, last: now }
    }

    /// From one frame to the next, with the work of both. A long stop is not caught up with.
    fn step(&mut self, now: std::time::Instant, rate: f32) -> f32 {
        let dt = now.duration_since(self.last).as_secs_f32().min(0.25) * rate;
        self.last = now;
        self.time += f64::from(dt);
        dt
    }

    fn pause(&mut self, now: std::time::Instant) {
        self.last = now;
    }
}

/// Draw a scene live into a window of its own inside the host's wallpaper
/// window `parent`, reacting to the sound that is playing and to the mouse.
/// The host pauses it with the window property `PAUSE_PROPERTY`; it ends
/// when that window is gone.
#[cfg(windows)]
pub fn live_window(folder: &Path, parent: isize) -> Result<()> {
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let parent = parent as HWND;
    // SAFETY: a process-wide setting with no pointers.
    unsafe {
        use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let quality = Quality::from_config();
    let mut built = build(folder, quality, true)?;
    for s in &built.skipped {
        log::info!("skipped {s}");
    }
    let mut asked = std::mem::take(&mut built.started);
    let r = &mut built.renderer;
    let size = |w: HWND| {
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        // SAFETY: the out pointer is valid for the call.
        unsafe { GetClientRect(w, &mut rc) };
        (rc.right - rc.left, rc.bottom - rc.top)
    };
    let (mut w, mut h) = size(parent);
    // SAFETY: registers a plain class and makes a child window of the host's;
    // a second registration fails harmlessly.
    let window = unsafe {
        let class: Vec<u16> = "WallKilnLive\0".encode_utf16().collect();
        let instance = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            style: CS_OWNDC,
            lpfnWndProc: Some(DefWindowProcW),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        CreateWindowExW(
            WS_EX_NOACTIVATE,
            class.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE | WS_DISABLED,
            0,
            0,
            w,
            h,
            parent,
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        )
    };
    anyhow::ensure!(!window.is_null(), "no window to draw the scene into");
    let screen = r.gpu.screen(window)?;
    let mut spectrum = crate::audio::Spectrum::start();
    let [property, muted, saving] = [crate::win::PAUSE_PROPERTY, crate::win::MUTE_PROPERTY, crate::win::SAVER_PROPERTY]
        .map(|p| format!("{p}\0").encode_utf16().collect::<Vec<u16>>());
    let tracks = sounds_dir().and_then(|d| crate::sound::tracks(folder, &d.join(scene_id(folder)))).unwrap_or_else(|e| {
        log::warn!("the sounds cannot be played: {e:#}");
        None
    });
    let output = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default().sound_output;
    let mut jukebox: Option<crate::jukebox::Jukebox> = None;
    let start = Instant::now();
    let mut shown = crate::showing::Watch::new(folder);
    let mut clock = Clock::new(start);
    let [mirror, eased] =
        [crate::win::FLIP_PROPERTY, crate::win::EASE_PROPERTY].map(|p| format!("{p}\0").encode_utf16().collect::<Vec<u16>>());
    let (cw, ch) = (r.canvas.get().tex.w as f32, r.canvas.get().tex.h as f32);
    let media = r.scripts.is_some().then(crate::media::watch);
    let mut stored = Stored { file: stored_file(folder), waiting: None, since: start };
    // What scripts count: how long the scene was drawn, without pauses.
    let mut played = Played::new(start);
    let (mut held, mut resting) = (false, false);
    loop {
        let began = Instant::now();
        let changed = shown.poll(began);
        // SAFETY: only asks for a property of a window, which is a plain number.
        let ease = unsafe { GetPropW(parent, eased.as_ptr()) as usize }.min(3) as u8;
        let (rate, fps) = (shown.now.rate as f32, crate::ease::frames(ease, shown.now.frames(quality.fps)));
        r.unmoved.set(!shown.now.parallax);
        // SAFETY: only asks for a property of a window.
        let flipped = unsafe { !GetPropW(parent, mirror.as_ptr()).is_null() };
        // SAFETY: the usual message loop and window queries of this thread.
        unsafe {
            if IsWindow(parent) == 0 {
                break;
            }
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if !GetPropW(parent, property.as_ptr()).is_null() {
                // Nothing is listened to while nothing is drawn.
                spectrum = None;
                if let Some(j) = &jukebox {
                    j.rest(true);
                }
                resting = true;
                std::thread::sleep(Duration::from_millis(200));
                played.pause(Instant::now());
                continue;
            }
        }
        if spectrum.is_none() {
            spectrum = crate::audio::Spectrum::start();
        }
        // As in Plasma its sounds begin anew when sound is turned on.
        // SAFETY: only asks for a property of a window.
        if unsafe { !GetPropW(parent, muted.as_ptr()).is_null() } {
            jukebox = None;
        } else if jukebox.is_none() {
            jukebox = tracks.as_deref().and_then(|t| crate::jukebox::Jukebox::start(t, &output));
            if let Some(j) = &jukebox {
                j.level(shown.now.volume / 100.0);
            }
        } else if let Some(j) = jukebox.as_ref().filter(|_| changed) {
            j.level(shown.now.volume / 100.0);
        }
        if std::mem::take(&mut resting) {
            if let Some(j) = &jukebox {
                j.rest(false);
            }
        }
        let now = size(parent);
        if now != (w, h) {
            (w, h) = now;
            // SAFETY: our own window.
            unsafe { MoveWindow(window, 0, 0, w, h, 0) };
        }
        if let Some(s) = &spectrum {
            *r.audio.borrow_mut() = s.now();
        }
        // SAFETY: only asks for a property of a window.
        let screensaver = unsafe { !GetPropW(parent, saving.as_ptr()).is_null() };
        // The mouse, as a point of the canvas: the window shows its middle.
        let mut at = POINT { x: 0, y: 0 };
        let mut corner = POINT { x: 0, y: 0 };
        // SAFETY: out pointers valid for the calls.
        let pointer = unsafe {
            GetCursorPos(&mut at) != 0 && {
                windows_sys::Win32::Graphics::Gdi::ClientToScreen(parent, &mut corner);
                crate::win::over_desktop(at)
            }
        }
        .then(|| {
            let [left, top, width, height] = lies(&shown.now, (w, h), (cw, ch));
            let x = (at.x - corner.x) as f32;
            let x = if flipped { w as f32 - x } else { x };
            [(x - left) / width, ((at.y - corner.y) as f32 - top) / height]
        })
        .filter(|[u, v]| (0.0..=1.0).contains(u) && (0.0..=1.0).contains(v));
        r.set_pointer(pointer, 1.0 / fps as f32);
        let time = clock.tick(Instant::now(), rate);
        if let Some(scripts) = &r.scripts {
            let mut input = crate::script::Input { dt: played.step(Instant::now(), rate), screensaver, ..Default::default() };
            input.time = played.time as f32;
            input.mouse = pointer.map(|[x, y]| [x * r.stage.cw, (1.0 - y) * r.stage.ch]);
            // A press counts on the desktop only; its release anywhere.
            // SAFETY: reads the state of a key.
            let down = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(1) } < 0;
            if down != held && (held || pointer.is_some()) {
                held = down;
                input.buttons.push(down);
            }
            if scripts.listens {
                let audio = r.audio.borrow();
                let side = |n, right| crate::audio::Spectrum::bands(&audio, n, right).to_vec();
                input.audio = Some(
                    crate::audio::COUNTS.iter().map(|&n| (n.to_string(), serde_json::json!([side(n, false), side(n, true)]))).collect(),
                );
            }
            for news in media.iter().flat_map(|m| m.try_iter()) {
                input.events.extend(news.events);
                if let Some(cover) = news.cover {
                    r.set_cover(cover);
                }
            }
            asked.extend(r.step(&input));
        }
        for a in asked.drain(..) {
            match a {
                Change::Sound(layer, what) => {
                    if let Some(j) = &jukebox {
                        j.command(layer, &what);
                    }
                }
                Change::Open(name) => open_chosen(folder, &name),
                Change::Store(all) => stored.waiting = Some(all),
                _ => {}
            }
        }
        if let Some(j) = &jukebox {
            let heard = r.hearing(time);
            if !heard.is_empty() {
                j.heard(heard);
            }
        }
        stored.write(false);
        r.frame(time);
        r.gpu.present(&screen, r.canvas.get(), w, h, lies(&shown.now, (w, h), (cw, ch)), flipped);
        if let Some(rest) = Duration::from_secs_f32(1.0 / fps as f32).checked_sub(began.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    stored.write(true);
    Ok(())
}

/// Draw a scene live into the file `out` (best under /dev/shm), RGBA top row
/// first, for the Plasma plugin to show; with the spectrum of what is playing.
/// Sounds that scripts play are told to it on the standard output, a line of
/// JSON each: `{"sound": <layer>, "do": "play"}`.
/// Ends when told to, or when the process that started it is gone.
#[cfg(unix)]
pub fn live(folder: &Path, out: &Path) -> Result<()> {
    use std::os::unix::fs::FileExt;
    let quality = Quality::from_config();
    let mut built = build(folder, quality, true)?;
    for s in &built.skipped {
        log::info!("skipped {s}");
    }
    let mut asked = std::mem::take(&mut built.started);
    let r = &mut built.renderer;
    let (w, h) = (r.canvas.get().tex.w, r.canvas.get().tex.h);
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
    let mut shown = crate::showing::Watch::new(folder);
    let mut clock = Clock::new(start);
    let mut px = vec![0u8; frame_len as usize];
    let mut seq = 0u64;
    let mut word = [0u8; 4];
    let media = r.scripts.is_some().then(crate::media::watch);
    let mut stored = Stored { file: stored_file(folder), waiting: None, since: start };
    // What scripts count: how long the scene was drawn, without pauses.
    let mut played = Played::new(start);
    let mut clicks = [0u32; 2];
    // Reading the sounds takes the whole package: only where some are heard from their places.
    let mut sounds = Placed::of((!r.sounds.is_empty()).then_some(folder));
    let screensaver = is_screensaver();
    loop {
        let began = std::time::Instant::now();
        if std::os::unix::process::parent_id() != parent {
            break;
        }
        file.read_exact_at(&mut word, shared::CONTROL_AT)?;
        match u32::from_le_bytes(word) {
            2 => break,
            1 => {
                sounds.rest(true);
                std::thread::sleep(std::time::Duration::from_millis(100));
                played.pause(std::time::Instant::now());
                continue;
            }
            _ => {}
        }
        sounds.rest(false);
        shown.poll(began);
        file.read_exact_at(&mut word, shared::EASE_AT)?;
        let ease = u32::from_le_bytes(word).min(3) as u8;
        let (rate, fps) = (shown.now.rate as f32, crate::ease::frames(ease, shown.now.frames(quality.fps)));
        r.unmoved.set(!shown.now.parallax);
        file.read_exact_at(&mut word, shared::VOLUME_AT)?;
        let volume = f32::from_le_bytes(word);
        if let Some(s) = &spectrum {
            *r.audio.borrow_mut() = s.now();
        }
        let mut xy = [0u8; 8];
        file.read_exact_at(&mut xy, shared::POINTER_AT)?;
        let (x, y) = (f32::from_le_bytes([xy[0], xy[1], xy[2], xy[3]]), f32::from_le_bytes([xy[4], xy[5], xy[6], xy[7]]));
        let mouse = (x >= 0.0 && y >= 0.0).then_some([x.min(1.0), y.min(1.0)]);
        r.set_pointer(mouse, 1.0 / fps as f32);
        let time = clock.tick(std::time::Instant::now(), rate);
        if let Some(scripts) = &r.scripts {
            let mut input = crate::script::Input { dt: played.step(std::time::Instant::now(), rate), screensaver, ..Default::default() };
            input.time = played.time as f32;
            input.mouse = mouse.map(|[x, y]| [x * r.stage.cw, (1.0 - y) * r.stage.ch]);
            let mut counts = [0u32; 2];
            for (count, at) in counts.iter_mut().zip([shared::PRESSES_AT, shared::RELEASES_AT]) {
                file.read_exact_at(&mut word, at)?;
                *count = u32::from_le_bytes(word);
            }
            input.buttons = presses(&mut clicks, counts);
            if scripts.listens {
                let audio = r.audio.borrow();
                let side = |n, right| crate::audio::Spectrum::bands(&audio, n, right).to_vec();
                input.audio = Some(
                    crate::audio::COUNTS.iter().map(|&n| (n.to_string(), serde_json::json!([side(n, false), side(n, true)]))).collect(),
                );
            }
            for news in media.iter().flat_map(|m| m.try_iter()) {
                input.events.extend(news.events);
                if let Some(cover) = news.cover {
                    r.set_cover(cover);
                }
            }
            asked.extend(r.step(&input));
        }
        for a in asked.drain(..) {
            match a {
                Change::Sound(layer, what) => {
                    sounds.command(layer, &what);
                    // Nobody may be listening.
                    let mut out = std::io::stdout();
                    let _ = writeln!(out, "{}", serde_json::json!({"sound": layer, "do": what})).and_then(|()| out.flush());
                }
                Change::Open(name) => open_chosen(folder, &name),
                Change::Store(all) => stored.waiting = Some(all),
                _ => {}
            }
        }
        sounds.keep(volume, || r.hearing(time));
        stored.write(false);
        r.frame(time);
        // Plasma takes the picture as solid, and a picture of the desktop is too bright where it is not.
        r.gpu.make_solid(r.canvas.get());
        r.gpu.read(r.canvas.get(), &mut px);
        seq += 1;
        file.write_all_at(&px, shared::DATA_AT + (seq % 2) * frame_len)?;
        file.write_all_at(&seq.to_le_bytes(), shared::SEQ_AT)?;
        if let Some(rest) = std::time::Duration::from_secs_f32(1.0 / fps as f32).checked_sub(began.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    stored.write(true);
    let _ = std::fs::remove_file(out);
    Ok(())
}

/// What scripts keep, written a little later: a drag changes it all the time.
struct Stored {
    file: Option<PathBuf>,
    waiting: Option<Value>,
    since: std::time::Instant,
}

impl Stored {
    fn write(&mut self, now: bool) {
        /// A script may not fill the disk.
        const MOST: usize = 1 << 20;
        if !now && self.since.elapsed().as_secs() < 2 {
            return;
        }
        let (Some(all), Some(file)) = (self.waiting.take(), &self.file) else { return };
        self.since = std::time::Instant::now();
        let text = all.to_string();
        let saved = if text.len() > MOST {
            Err(std::io::Error::other("too much"))
        } else {
            file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, text))
        };
        if let Err(e) = saved {
            log::warn!("what the scene's scripts keep cannot be saved: {e}");
        }
    }
}

/// The button's presses (`true`) and releases since the counts in `known`,
/// which take turns.
#[cfg(any(unix, test))]
pub fn presses(known: &mut [u32; 2], now: [u32; 2]) -> Vec<bool> {
    let mut out = Vec::new();
    // The viewer counts up; anything else is not worth catching up with.
    if now[0].wrapping_sub(known[0]) > 100 || now[1].wrapping_sub(known[1]) > 100 {
        *known = now;
    }
    while *known != now {
        let down = known[0] == known[1];
        let i = !down as usize;
        if known[i] == now[i] {
            *known = now;
            break;
        }
        known[i] = known[i].wrapping_add(1);
        out.push(down);
    }
    out
}

/// Open what the user chose for a setting.
fn open_chosen(folder: &Path, name: &str) {
    let chosen = crate::we::user_value(folder, name);
    let Some(value) = chosen.as_ref().and_then(Value::as_str).filter(|v| !v.is_empty()) else {
        log::info!("nothing is chosen for {name}");
        return;
    };
    if let Err(e) = crate::shortcut::open(value) {
        log::warn!("{e:#}");
    }
}

/// One frame at the given time, for checking the picture.
pub fn save_frame(folder: &Path, time: f32, out: &Path) -> Result<Report> {
    let quality = Quality::from_config();
    let mut built = build(folder, quality, false)?;
    let r = &mut built.renderer;
    let (w, h) = (r.canvas.get().tex.w, r.canvas.get().tex.h);
    let dt = 1.0 / quality.fps as f32;
    for i in 0..=(time / dt) as u32 {
        r.step(&crate::script::Input { dt, time: i as f32 * dt, ..Default::default() });
        if i == 0 {
            r.warm_up();
        }
        if r.remembers() || r.swings() {
            r.frame(i as f32 * dt);
        }
    }
    if r.glass.is_some() && !r.remembers() && !r.swings() {
        // What is reflected is the picture before.
        r.frame(time);
    }
    r.frame(time);
    let mut px = vec![0u8; (w * h * 4) as usize];
    r.gpu.read(r.canvas.get(), &mut px);
    for p in px.chunks_mut(4) {
        p[3] = 255;
    }
    image::RgbaImage::from_raw(w, h, px).context("bad frame size")?.save(out)?;
    Ok(Report { effects: built.animated, skipped: built.skipped })
}

/// A short name for what else changes the picture of a scene: its settings,
/// and whether Wallpaper Engine's own assets were found.
fn settings_key(settings: &crate::we::Settings, quality: Quality) -> String {
    let text = format!("{}{}{}x{}", serde_json::Value::Object(settings.values().clone()), assets_dir().is_some(), quality.fps, quality.max_side)
            + if quality.ultra { "ultra" } else { "" }
            // Videos made without it keep their names.
            + &if quality.samples > 0 { format!("x{}", quality.samples) } else { String::new() };
    // FNV-1a: the same on every build, unlike the standard library's hasher.
    let hash = text.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    format!("{hash:08x}")
}

/// What Plasma (or the Windows player) is showing now, to keep its videos.
fn shown_now() -> Option<String> {
    #[cfg(target_os = "linux")]
    let used = dirs::config_dir().and_then(|d| std::fs::read_to_string(d.join("plasma-org.kde.plasma.desktop-appletsrc")).ok());
    #[cfg(windows)]
    let used = crate::win::shown_text();
    // And what comes back when a program of the rules ends.
    used.map(|u| u + &crate::programs::held_text().unwrap_or_default())
}

/// Size of the rendered videos, and with `clean` delete those no screen is
/// showing. Returns (files, bytes) of what is there, or of what was deleted.
pub fn cache(clean: bool) -> Result<(usize, u64)> {
    let used = if clean { Some(shown_now().context("cannot tell which videos are in use")?) } else { None };
    Ok(video_cache::clean(&video_cache::dir()?, used.as_deref()))
}

/// The name of the scene's folder, which identifies the wallpaper.
pub(crate) fn scene_id(folder: &Path) -> String {
    let real = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
    real.file_name().and_then(|n| n.to_str()).unwrap_or("scene").to_owned()
}

pub(crate) fn sounds_dir() -> Result<PathBuf> {
    Ok(dirs::data_dir().context("no data directory")?.join("wallkiln/sounds"))
}

/// Whether a text has one of `TEXT_LOOKS`, or a script may give it one.
fn has_looks(object: &Value) -> bool {
    let mut scripts = Vec::new();
    crate::support::find_scripts(object, &mut scripts);
    let on = |k: &&str| !matches!(plain(&object[*k]), Value::Null | Value::Bool(false)) || object[*k].is_object();
    !object["text"].is_null() && TEXT_LOOKS.iter().any(on)
        || scripts.iter().any(|s| TEXT_LOOKS.iter().any(|k| s.contains(&format!(".{k}"))))
}

/// Whether lamps shine on an effect of the object, before `LATER_VERSION` not done.
fn has_lit_effect(object: &Value) -> bool {
    let effects = object["effects"].as_array().into_iter().flatten();
    effects.flat_map(|e| e["passes"].as_array().into_iter().flatten()).any(is_lit_effect)
}

/// Whether an effect of a layer was left out, or did not move the corners of its picture, before `PUPPETS_VERSION`.
fn has_mended(effect: &Value) -> bool {
    let is = |names: &[&str]| effect["file"].as_str().is_some_and(|f| names.iter().any(|n| f.contains(n)));
    let by_corners = || effect["passes"].as_array().into_iter().flatten().any(|p| p["combos"]["MODE"].as_i64() == Some(1));
    is(&["shimmer", "glitter", "caustics", "cloudmotion"]) || is(&["skew", "perspective", "transform", "foliagesway"]) && by_corners()
}

/// Whether particles were drawn with another opacity, or without some of their steps, before `PUPPETS_VERSION`.
fn has_new_opacity(files: &Files, file: &Value, depth: u32) -> bool {
    let Some(def) = file.as_str().filter(|_| depth < 4).and_then(|f| files.json(f)) else { return false };
    let material = def["material"].as_str().and_then(|m| files.json(m)).unwrap_or_default();
    let pass = &material["passes"][0];
    let steps = ["initializer", "operator"].into_iter().flat_map(|g| def[g].as_array().into_iter().flatten());
    pass["textures"][0].as_str().is_some_and(|t| files.is_only_opacity(t))
        || steps.filter_map(|s| s["name"].as_str()).any(crate::remap::is_new)
        || pass["shader"].as_str().is_some_and(|s| files.opacity_kept(s) != 1.0)
        || def["children"].as_array().into_iter().flatten().any(|c| has_new_opacity(files, &c["name"], depth + 1))
}

/// Whether a particle system, or one that belongs to it, takes one of `NEW_STEPS`.
fn takes_new_steps(files: &Files, file: &Value, depth: u32) -> bool {
    let Some(def) = file.as_str().filter(|_| depth < 4).and_then(|f| files.json(f)) else { return false };
    let steps = ["initializer", "operator"].into_iter().flat_map(|g| def[g].as_array().into_iter().flatten());
    steps.filter_map(|s| s["name"].as_str()).any(|n| NEW_STEPS.contains(&n))
        || def["renderer"][0]["name"] == "rope"
        || def["children"].as_array().into_iter().flatten().any(|c| takes_new_steps(files, &c["name"], depth + 1))
}

/// Whether particles see each other, models, a picture or lamps, or come in portions, before `CALLS_VERSION` not done.
fn looks_around(files: &Files, file: &Value, depth: u32) -> bool {
    let Some(def) = file.as_str().filter(|_| depth < 4).and_then(|f| files.json(f)) else { return false };
    let steps = def["operator"].as_array().into_iter().flatten().filter_map(|s| s["name"].as_str());
    let emitter = &def["emitter"][0];
    let lit = || files.json(def["material"].as_str()?).map(|m| m["passes"][0]["combos"]["LIGHTING"] == 1);
    steps.into_iter().any(|n| ["boids", "movementpath", "forcepath"].contains(&n) || n.starts_with("collisionmodel"))
        || emitter["name"] == "layerimage"
        || emitter["name"] == "layerpath"
        || emitter["flags"].as_i64().unwrap_or(0) & 4 != 0
        || lit() == Some(true)
        || def["children"].as_array().into_iter().flatten().any(|c| looks_around(files, &c["name"], depth + 1))
}

/// Whether particles take the colours of the picture they come out of.
fn takes_colors(files: &Files, file: &Value, depth: u32) -> bool {
    let Some(def) = file.as_str().filter(|_| depth < 4).and_then(|f| files.json(f)) else { return false };
    crate::particles::copies_color(&def["emitter"][0])
        || def["children"].as_array().into_iter().flatten().any(|c| takes_colors(files, &c["name"], depth + 1))
}

/// Whether particles of a 3D scene are drawn differently since `DEPTH_VERSION`.
fn goes_deeper(files: &Files, file: &Value, depth: u32) -> bool {
    let Some(def) = file.as_str().filter(|_| depth < 4).and_then(|f| files.json(f)) else { return false };
    let steps = def["operator"].as_array().into_iter().flatten().filter_map(|s| s["name"].as_str());
    steps.into_iter().any(|n| ["boids", "movementpath", "forcepath"].contains(&n))
        || def["emitter"][0]["name"] == "layerimage"
        || def["emitter"][0]["name"] == "layerpath"
        || def["renderer"][0]["orientation"].as_str().is_some_and(|o| o != "screen")
        || def["children"].as_array().into_iter().flatten().any(|c| goes_deeper(files, &c["name"], depth + 1))
}

/// Whether fog covers a picture or text of a 3D scene, or one of an older `genericimage2` has a look of its own that is
/// not that of its layer, before `LINKS_VERSION` not done.
fn has_new_pictures(files: &Files, root: &Value) -> bool {
    is_deep(&root["general"]) && has_fogged(root) || has_own_look(files, root, "genericimage2")
}

/// Whether there is something of `FLAT_VERSION`: fog on a picture or text of a flat scene, an old `genericimage` with
/// a look of its own, a path, or a layer that is to be brighter or darker.
fn has_flat_pictures(files: &Files, root: &Value) -> bool {
    let scripted = crate::script::has_scripts(&root["objects"]) && root["objects"].to_string().contains(".brightness");
    let other = |o: &Value| moves(&o["brightness"]) || numbers(&o["brightness"]).first().is_some_and(|b| *b != 1.0);
    !is_deep(&root["general"]) && has_fogged(root)
        || has_own_look(files, root, "genericimage")
        || scripted
        || root["objects"].as_array().into_iter().flatten().any(|o| o["path"].is_object() || is_picture(o) && (is_bent(o) || other(o)))
}

fn is_picture(object: &Value) -> bool {
    object["image"].is_string() || !object["text"].is_null()
}

/// Whether the scene has fog that covers pictures or texts.
fn has_fogged(root: &Value) -> bool {
    let all = root["objects"].to_string();
    let covered = |o: &Value| is_picture(o) && (is_bent(o) || light::covers(&root["version"], false, None));
    FOGS.iter().any(|f| f.is_on(&root["general"]) || all.contains(f.name)) && root["objects"].as_array().into_iter().flatten().any(covered)
}

/// Whether the material of a picture, made with `shader`, gives it other looks than the layer asks for.
fn has_own_look(files: &Files, root: &Value, shader: &str) -> bool {
    let names = || [".alpha", ".brightness", ".color"].iter();
    let scripted = crate::script::has_scripts(&root["objects"]) && names().any(|n| root["objects"].to_string().contains(n));
    root["objects"].as_array().into_iter().flatten().filter(|o| o["image"].is_string()).any(|o| {
        let (_, layer) = crate::pkg::read_object(o, &|n| files.json(n), &files.settings);
        layer.filter(|l| l.own_look && l.shader.as_deref() == Some(shader)).is_some_and(|l| {
            let given = |name: &str| numbers(&o[name]).first().copied().unwrap_or(1.0);
            let color = vec3(&o["color"], [1.0; 3]).map(|c| c * given("brightness"));
            scripted || ["alpha", "brightness", "color"].iter().any(|n| moves(&o[n])) || (l.opacity, l.color) != (given("alpha"), color)
        })
    })
}

/// Whether an effect of the scene has buffers, or bindings of them, that count only on some conditions.
fn has_conditional_buffers(files: &Files, root: &Value) -> bool {
    let objects = root["objects"].as_array().into_iter().flatten();
    let effects = objects.flat_map(|o| o["effects"].as_array().into_iter().flatten()).filter_map(|e| e["file"].as_str());
    effects.filter_map(|f| files.json(f)).any(|d| {
        let conditional = |list: &Value| list.as_array().into_iter().flatten().any(|x| !x["conditions"].is_null());
        conditional(&d["fbos"]) || d["passes"].as_array().into_iter().flatten().any(|p| conditional(&p["bind"]))
    })
}

/// Whether lamps shine otherwise since `THROWS_VERSION`: all but the oldest, and these on what has newer shaders.
fn has_new_light(files: &Files, root: &Value) -> bool {
    let lamps = || root["objects"].as_array().into_iter().flatten().filter(|o| o["light"].is_string()).map(Lamp::kind_of);
    let newer = || {
        files.pkg.iter().filter(|f| f.0.starts_with("materials/") && f.0.ends_with(".json")).any(|f| {
            let material: Value = serde_json::from_slice(f.1).unwrap_or_default();
            material["passes"].as_array().into_iter().flatten().any(|p| {
                let shader = p["shader"].as_str().unwrap_or_default();
                let lit = crate::pkg::combo(p, &Value::Null, "LIGHTING");
                // Models are lit unless their material says no.
                let usual = !shader.starts_with("genericimage") && !shader.contains("particle");
                !["generic", "generic2", "genericimage2"].contains(&shader) && lit.map_or(usual, |l| l != 0)
            })
        })
    };
    lamps().any(|l| !l.1) || lamps().any(|l| l.1) && newer()
}

/// Whether pictures or particles look otherwise since `MATERIALS_VERSION`.
fn has_new_materials(files: &Files, root: &Value) -> bool {
    let deep = is_deep(&root["general"]);
    let objects = || root["objects"].as_array().into_iter().flatten();
    let fresh = |m: &Value| {
        let pass = &m["passes"][0];
        let look = Meets::of(pass);
        let soft = deep && crate::pkg::combo(pass, &Value::Null, "SOFTBLENDING") == Some(1);
        look.cut != 0.0 || !matches!(look.blend, Blend::Alpha | Blend::Additive) || soft
    };
    let sorted = deep && !root["general"]["transparentsorting"].is_null();
    sorted
        || plain(&root["general"]["clearenabled"]).as_bool() == Some(false)
        || crate::script::changes_materials(root)
        || objects().filter(|o| o["light"].is_string()).count() > 32
        || objects().any(|o| {
            let picture = o["image"].as_str().and_then(|m| files.json(m)).filter(|m| m["solidlayer"] != true);
            picture.and_then(|m| files.json(m["material"].as_str()?)).is_some_and(|m| fresh(&m))
                || !deep && !o["particle"].is_string() && plain(&o["perspective"]).as_bool() == Some(true)
                || !deep && o["image"].is_string() && is_tilted(o)
                || has_idle_tint(o)
                || has_new_grains(files, &o["particle"], 0)
        })
}

/// Whether a layer that shows what is behind it was given a colour or an opacity, which counted before `MATERIALS_VERSION`.
fn has_idle_tint(object: &Value) -> bool {
    let over = ["util/composelayer", "util/projectlayer", "util/fullscreenlayer"];
    object["image"].as_str().is_some_and(|m| over.iter().any(|o| m.contains(o)))
        && ["color", "alpha", "brightness"].iter().any(|k| {
            let value = &object[*k];
            value.is_object() || numbers(value).iter().any(|n| *n != 1.0)
        })
}

/// The same for particles and those that come out of them.
fn has_new_grains(files: &Files, name: &Value, depth: u32) -> bool {
    let Some(system) = name.as_str().filter(|_| depth < 8).and_then(|n| files.json(n)) else { return false };
    let material = system["material"].as_str().and_then(|m| files.json(m));
    material.is_some_and(|m| {
        let pass = &m["passes"][0];
        Meets::of(pass).cut != 0.0
            || !matches!(Blend::named(pass["blending"].as_str()), Blend::Alpha | Blend::Additive) && pass["blending"].is_string()
            || crate::pkg::combo(pass, &Value::Null, "SOFTBLENDING") == Some(1)
    }) || system["children"].as_array().into_iter().flatten().any(|c| has_new_grains(files, &c["name"], depth + 1))
}

/// Whether the scene places 3D models (`.mdl`), whether it asks for bloom, whether its camera shakes,
/// whether an effect has commands, whether scripts change the scene's own settings, whether
/// particles take `NEW_STEPS`, whether scripts turn layers or run particle systems, whether there are
/// videos in it, whether scripts run GIFs, puppets and what else changed with them, whether texts have `TEXT_LOOKS`,
/// whether bones swing, whether scripts have calls of `CALLS_VERSION`, and whether there is
/// something of `LATER_VERSION`, of `DEPTH_VERSION`, of `LINKS_VERSION`, of `FLAT_VERSION`, of `THROWS_VERSION`, of
/// `SCRIPT_CALLS_VERSION` or of `BONES_VERSION`, whether a texture has variants, and whether there is something of
/// `POINTS_VERSION`, of `MATERIALS_VERSION`, of `PARTS_VERSION`, of `SWEEP_VERSION`, of `LETTERS_VERSION` or of
/// `NEARNESS_VERSION`.
fn uses(folder: &Path, settings: &crate::we::Settings) -> [bool; 27] {
    let path = package_path(folder);
    let Ok(files) = crate::pkg::read_entries(&path) else { return [false; 27] };
    let files = Files { pkg: files, assets: assets_dir(), settings: settings.clone() };
    let Some(root) = files.json("scene.json").or_else(|| files.json("gifscene.json")) else { return [false; 27] };
    let mended = root["objects"].as_array().into_iter().flatten().any(|o| o["effects"].as_array().into_iter().flatten().any(has_mended));
    let models = root["objects"].as_array().into_iter().flatten().any(|o| o["model"].as_str().is_some_and(|m| m.ends_with(".mdl")));
    let effects = root["objects"].as_array().into_iter().flatten().flat_map(|o| o["effects"].as_array().into_iter().flatten());
    let files_of: HashSet<&str> = effects.filter_map(|e| e["file"].as_str()).collect();
    let films = files.pkg.iter().any(|(n, d)| n.ends_with(".tex") && tex::is_video(d));
    let general = crate::script::changes_scene(&root);
    let layers = crate::script::turns_layers(&root["objects"]);
    let gifs = crate::script::runs_gifs(&root["objects"]);
    let pictures: Vec<Value> = root["objects"].as_array().into_iter().flatten().filter_map(|o| files.json(o["image"].as_str()?)).collect();
    let swings = pictures.iter().filter_map(|m| files.get(m["puppet"].as_str()?)).any(|d| Puppet::read(&d).is_ok_and(|p| p.swings()));
    let texts = root["objects"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|o| !o["text"].is_null() && o["effects"].as_array().is_some_and(|e| !e.is_empty()));
    let mut clouds = root["objects"].as_array().into_iter().flatten().map(|o| &o["particle"]);
    let puppets = pictures.iter().any(|m| m["puppet"].is_string()) || clouds.any(|p| has_new_opacity(&files, p, 0)) || texts || mended;
    let particles = root["objects"].as_array().into_iter().flatten().any(|o| takes_new_steps(&files, &o["particle"], 0));
    let flat = root["general"]["orthogonalprojection"].is_object();
    let commands = files_of
        .into_iter()
        .filter_map(|f| files.json(f))
        .any(|d| d["passes"].as_array().into_iter().flatten().any(|p| p["command"].is_string()));
    [
        models,
        asks_for_bloom(&root["general"]),
        Shake::of(&root["general"]).is_some(),
        commands,
        general,
        particles,
        layers,
        films,
        gifs,
        puppets,
        root["objects"].as_array().into_iter().flatten().any(has_looks),
        swings,
        // Or more lights than were drawn before that version.
        crate::script::has_new_calls(&root)
            // Without any script, animations of layers stood still.
            || crate::script::has_animations(&root["objects"]) && !crate::script::has_scripts(&root["objects"])
            || root["objects"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|o| looks_around(&files, &o["particle"], 0) || !o["pathfollow"].is_null() || !o["pathdeform"].is_null())
            || models && root["objects"].as_array().into_iter().flatten().any(|o| o["light"].is_string())
            || models && FOGS.iter().any(|f| f.is_on(&root["general"])),
        crate::script::has_new_animations(&root)
            || crate::script::looks_through_cameras(&root)
            || root["objects"].as_array().into_iter().flatten().any(|o| {
                let model = o["image"].as_str().and_then(|m| files.json(m));
                let material = model.and_then(|m| files.json(m["material"].as_str()?));
                moves(&o["path"])
                    || o["particle"].is_string() && is_deep(&root["general"])
                    || takes_colors(&files, &o["particle"], 0)
                    || has_lit_effect(o)
                    || !flat && !o["pathdeform"].is_null()
                    || material.is_some_and(|m| is_lit(&m["passes"][0], &o["instance"]))
            }),
        root["objects"].as_array().into_iter().flatten().any(|o| o["light"].is_string() && plain(&o["castshadow"]).as_bool() == Some(true))
            && root["objects"].as_array().into_iter().flatten().any(|o| {
                let model = o["image"].as_str().and_then(|m| files.json(m));
                let material = model.and_then(|m| files.json(m["material"].as_str()?));
                material.is_some_and(|m| is_lit(&m["passes"][0], &o["instance"]))
            })
            || crate::script::has_clocks(&root)
            || crate::script::finds_animations(&root)
            || swings && crate::script::changes_air(&root)
            || is_deep(&root["general"])
                && root["objects"].as_array().into_iter().flatten().any(|o| {
                    let covers = |m: &str| m.starts_with("models/util/") && !m.contains("solidlayer");
                    o["image"].as_str().is_some_and(|m| !covers(m) && files.json(m).is_some_and(|m| m["fullscreen"] != true))
                        || !o["text"].is_null()
                        || o["shape"] == "quad"
                        || goes_deeper(&files, &o["particle"], 0)
                }),
        crate::script::has_links(&root) || shared_flights(&files, &root).is_some() || has_new_pictures(&files, &root),
        has_flat_pictures(&files, &root),
        has_new_light(&files, &root),
        crate::script::has_added_calls(&root) || has_conditional_buffers(&files, &root),
        has_new_bones(&files, &root),
        files.pkg.iter().any(|(n, d)| n.ends_with(".tex") && !tex::conditions(d).is_empty()),
        root["objects"].as_array().into_iter().flatten().any(|o| {
            has_new_particles(&files, o, &o["particle"], 0)
                || root["objects"].to_string().contains(".instance.")
                || o["particle"].is_string() && flat && FOGS.iter().any(|f| f.is_on(&root["general"]))
        }),
        models || has_new_materials(&files, &root),
        has_new_parts(&files, &root),
        models || has_swept(&files, &root),
        has_new_letters(&files, &root),
        crate::script::has_calls_of_40(&root),
    ]
}

/// Whether there is something of `LETTERS_VERSION` in a scene. Any text may stand a little otherwise.
fn has_new_letters(files: &Files, root: &Value) -> bool {
    let mended = |(name, frag): (&String, &Vec<u8>)| {
        let Some(bare) = name.strip_prefix("shaders/").and_then(|n| n.strip_suffix(".frag")) else { return false };
        let Some(vert) = files.get(&format!("shaders/{bare}.vert")) else { return false };
        let (vert, frag) = (String::from_utf8_lossy(&vert), String::from_utf8_lossy(frag));
        let (v, f) = varyings_agreed(&vert, &frag);
        v != *vert || !f.lines().eq(frag.lines())
    };
    let objects = || root["objects"].as_array().into_iter().flatten();
    // Shaders of the wallpaper's own that know the screen, or find their place by themselves.
    let knows = |(name, text): (&String, &Vec<u8>)| {
        let ours = name.starts_with("shaders/") && [".vert", ".frag"].iter().any(|e| name.ends_with(e));
        ours && (text.windows(8).any(|w| w == b"g_Screen") || name.ends_with(".vert") && finds_its_place(&String::from_utf8_lossy(text)))
    };
    let general = &root["general"];
    let moves_apart = Parallax::of(general).is_some_and(|p| p.amount != 0.0) || general["cameraparallax"].is_object();
    let flat = !plain(&general["orthogonalprojection"]).is_null();
    let hangs = |o: &Value| {
        let on = o["parent"].as_i64().and_then(|id| objects().find(|p| p["id"] == id));
        on.is_some_and(|p| flat && moves_apart || p["image"].as_str().is_some_and(|i| i.contains("util/composelayer")))
    };
    files.pkg.iter().any(mended)
        || files.pkg.iter().any(knows)
        || objects().any(|o| hangs(o) || o["shape"] == "quad" && o.to_string().contains("DIRECTDRAW"))
        || root.to_string().contains(".setFrame(")
        || !moving_materials(files).is_empty()
        || root["objects"].as_array().into_iter().flatten().any(|o| {
            let colored = &o["instanceoverride"]["colorn"];
            let puppet = || files.get(files.json(o["image"].as_str()?)?["puppet"].as_str()?);
            !o["text"].is_null()
                || o["instanceoverride"].as_object().is_some_and(|v| v.values().any(moves))
                || !colored.is_null() && has_own_colors(files, &o["particle"], 0)
                || puppet().is_some_and(|d| Puppet::read(&d).is_ok_and(|p| p.still))
        })
}

/// Whether particles, or those that come out of them, have colours other than white.
fn has_own_colors(files: &Files, name: &Value, depth: u32) -> bool {
    let Some(system) = name.as_str().filter(|_| depth < 8).and_then(|n| files.json(n)) else { return false };
    crate::particles::middle_color(&system).is_some_and(|m| m != [0.0, 0.0, 1.0])
        || system["children"].as_array().into_iter().flatten().any(|c| has_own_colors(files, &c["name"], depth + 1))
}

/// Whether there is something of `SWEEP_VERSION` in a scene, models apart. Its own shaders may be any of those that did
/// not work before.
fn has_swept(files: &Files, root: &Value) -> bool {
    const USUAL: f32 = 4000.0;
    let textures = || files.pkg.iter().filter(|f| f.0.ends_with(".tex"));
    let crowd = |d: &[u8]| {
        let def: Value = serde_json::from_slice(d).unwrap_or_default();
        numbers(&def["maxcount"]).first().is_some_and(|m| *m > USUAL)
    };
    let general = &root["general"];
    let moves = Parallax::of(general).is_some_and(|p| p.amount != 0.0) || general["cameraparallax"].is_object();
    let apart = moves && !plain(&general["orthogonalprojection"]).is_null();
    files.pkg.keys().any(|n| n.starts_with("shaders/") && n.ends_with(".frag"))
        || textures().any(|(_, d)| tex::is_bare_video(d) || tex::format(d).is_some_and(|f| f >= 10))
        || files.pkg.iter().any(|(n, d)| n.starts_with("particles/") && n.ends_with(".json") && crowd(d))
        || root["objects"].as_array().into_iter().flatten().any(|o| {
            let stretched = || {
                let model = files.json(o["image"].as_str()?)?;
                let material = files.json(model["material"].as_str()?)?;
                let picture = files.pkg.get(&format!("materials/{}.tex", material["passes"][0]["textures"][0].as_str()?))?;
                let (w, h) = tex::size(picture)?;
                let side = |i: usize, name: &str| numbers(&o["size"]).get(i).copied().or(model[name].as_f64().map(|v| v as f32));
                Some(side(0, "width")? > w as f32 + 1.0 || side(1, "height")? > h as f32 + 1.0)
            };
            // Light in the air, and things turned along paths that may lie in any way.
            let is = |name: &str| !o[name].is_null() && plain(&o[name]).as_bool() != Some(false);
            let off = || {
                let (at, depth) = (numbers(&o["origin"]), numbers(&o["parallaxDepth"]));
                let size = plain(&general["orthogonalprojection"]);
                ["width", "height"].iter().enumerate().any(|(i, side)| {
                    let middle = numbers(&size[side]).first().map_or(0.0, |s| s / 2.0);
                    depth.get(i).is_some_and(|d| *d != 0.0) && (o["parent"].is_i64() || at.get(i).is_some_and(|a| (a - middle).abs() > 0.5))
                })
            };
            apart && off()
                || is("castvolumetrics")
                || is("pathalign")
                // Beyond Latin.
                || plain(&o["text"]).as_str().is_some_and(|t| t.chars().any(|c| c > '\u{24f}'))
                || o["effects"].as_array().is_some_and(|e| !e.is_empty()) && stretched() == Some(true)
        })
}

/// Whether bones move something in a scene that they did not move before `BONES_VERSION`.
fn has_new_bones(files: &Files, root: &Value) -> bool {
    use crate::script::{has_animations, has_scripts, is_hung};
    root["objects"].as_array().into_iter().flatten().any(|o| {
        let bones = |file: &str| files.get(file).and_then(|d| Some((Skeleton::read(&d).ok()??, d)));
        let plays = &o["animationlayers"];
        is_hung(o)
            // Animated angles were taken for degrees.
            || has_animations(&o["angles"])
            || has_scripts(plays)
            || has_animations(plays)
            || o["model"].as_str().is_some_and(|m| bones(m).is_some())
            || o["image"].as_str().and_then(|i| files.json(i)).and_then(|i| bones(i["puppet"].as_str()?)).is_some_and(|(s, d)| {
                let raised = |m: &model::Mesh| m.layout.normal.is_some_and(|n| n > 3);
                s.reaches() || model::parse(&d).is_ok_and(|m| m.iter().any(raised))
            })
    })
}

/// Whether something of `PARTS_VERSION` moves in a scene.
fn has_new_parts(files: &Files, root: &Value) -> bool {
    root["objects"].as_array().into_iter().flatten().any(|o| {
        let picture = o["image"].as_str().and_then(|i| files.json(i)).and_then(|i| files.get(i["puppet"].as_str()?));
        picture
            .and_then(|d| Puppet::read(&d).ok())
            .is_some_and(|p| !p.clips.is_empty() || p.skeleton.reaches() || p.skeleton.changes_looks())
            || (o["model"].as_str().and_then(|m| files.get(m)))
                .and_then(|d| Skeleton::read(&d).ok()?)
                .is_some_and(|s| s.reaches() || s.changes_looks())
    }) || crate::script::weighs_shapes(root)
}

/// Whether a particle layer is drawn otherwise since `POINTS_VERSION`.
fn has_new_particles(files: &Files, object: &Value, file: &Value, depth: u32) -> bool {
    let Some(def) = file.as_str().filter(|_| depth < 4).and_then(|f| files.json(f)) else { return false };
    let list = |key: &str| def[key].as_array().map(Vec::as_slice).unwrap_or_default();
    let resized = numbers(&object["instanceoverride"]["size"]).first().is_some_and(|s| *s != 1.0);
    let moved = |c: &Value| numbers(&c["offset"]).iter().any(|v| *v != 0.0) || c["flags"].as_i64().unwrap_or(0) != 0;
    let step = |s: &Value| {
        let name = s["name"].as_str().unwrap_or_default();
        name == "inheritcontrolpointvelocity"
            || name == "mapsequencearoundcontrolpoint"
            || name == "sizechange" && resized
            || name == "movement" && !s["gravityspeedlimit"].is_null()
            || ["turbulence", "controlpointattract", "oscillateposition", "oscillatealpha"].contains(&name)
                && (!s["blendinstart"].is_null() || !s["blendoutstart"].is_null())
            || !s["exponent"].is_null()
            || s["onlywhenmoving"] == true
            || !s["arcamount"].is_null()
            || name.starts_with("collision") && s["flags"].as_i64().unwrap_or(0) & 4 != 0
            || name.starts_with("remap")
    };
    def["controlpoint"]
        .as_array()
        .is_some_and(|c| c.iter().any(moved) || c.iter().enumerate().any(|(i, c)| c["id"].as_u64() != Some(i as u64)))
        || list("initializer").iter().chain(list("operator")).any(step)
        || list("renderer").iter().any(|r| r["name"] == "rope" || r["name"] == "ropetrail")
        || list("emitter").iter().any(|e| !e["audioprocessingmode"].is_null() || e["flags"].as_i64().unwrap_or(0) & 2 != 0)
        || def["flags"].as_i64().unwrap_or(0) & 5 != 0
        || list("children")
            .iter()
            .any(|c| c["flags"].as_i64().unwrap_or(0) & 1 != 0 || has_new_particles(files, object, &c["name"], depth + 1))
}

/// The part of the local day that is over.
fn part_of_day() -> f32 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    (now + crate::journal::offset_seconds()).rem_euclid(86_400) as f32 / 86_400.0
}

/// Where the video of a scene with its present settings belongs, and where
/// versions before 0.3.3 kept it: they named it by the folder of the scene and
/// the time the scene changed.
fn video_paths(folder: &Path) -> Result<(PathBuf, PathBuf)> {
    let dir = video_cache::dir()?;
    let (base, settings) = crate::we::Settings::of(folder);
    let source = package_path(&base);
    let id = video_cache::content_id(folder, &base, &source)?;
    let [models, bloom, shake, commands, general, particles, layers, films, gifs, puppets, looks, swings, calls, later, depth, links, flat, throws, calls_of_31, bones, variants, points, materials, parts, swept, letters, nearness] =
        uses(&base, &settings);
    let mut version = if models { VERSION.max(MODELS_VERSION) } else { VERSION };
    if bloom {
        version = version.max(BLOOM_VERSION);
    }
    if shake {
        version = version.max(SHAKE_VERSION);
    }
    if commands {
        version = version.max(MEMORY_VERSION);
    }
    if general {
        version = version.max(GENERAL_VERSION);
    }
    if particles {
        version = version.max(PARTICLES_VERSION);
    }
    if layers {
        version = version.max(LAYERS_VERSION);
    }
    if films {
        version = version.max(FILMS_VERSION);
    }
    if gifs {
        version = version.max(GIFS_VERSION);
    }
    if puppets {
        version = version.max(PUPPETS_VERSION);
    }
    if looks {
        version = version.max(TEXTS_VERSION);
    }
    if swings {
        version = version.max(SWINGS_VERSION);
    }
    if calls {
        version = version.max(CALLS_VERSION);
    }
    if later {
        version = version.max(LATER_VERSION);
    }
    if depth {
        version = version.max(DEPTH_VERSION);
    }
    if links {
        version = version.max(LINKS_VERSION);
    }
    if flat {
        version = version.max(FLAT_VERSION);
    }
    if throws {
        version = version.max(THROWS_VERSION);
    }
    if bones {
        version = version.max(BONES_VERSION);
    }
    if parts {
        version = version.max(PARTS_VERSION);
    }
    if swept {
        version = version.max(SWEEP_VERSION);
    }
    if letters {
        version = version.max(LETTERS_VERSION);
    }
    if nearness {
        version = version.max(NEARNESS_VERSION);
    }
    if calls_of_31 {
        version = version.max(SCRIPT_CALLS_VERSION);
    }
    if variants {
        version = version.max(VARIANTS_VERSION);
    }
    if points {
        version = version.max(POINTS_VERSION);
    }
    if materials {
        version = version.max(MATERIALS_VERSION);
    }
    if settings.values().values().any(|v| v.as_str().is_some_and(crate::film::names_a_film)) {
        version = version.max(USER_FILMS_VERSION);
    }
    if Grade::of(&settings).is_some() {
        version = version.max(GRADE_VERSION);
    }
    if crate::support::was_incomplete(&base) {
        version = version.max(SCRIPTS_VERSION);
    }
    let key = settings_key(&settings, Quality::from_config());
    let source = if source.exists() { source } else { source.with_extension("json") };
    let changed = std::fs::metadata(source)?.modified()?.duration_since(std::time::UNIX_EPOCH)?.as_secs();
    Ok((dir.join(format!("{id}-{key}-v{version}.mp4")), dir.join(format!("{}-{changed}-{key}-v{version}.mp4", scene_id(folder)))))
}

/// Where the video of a scene with its present settings is, or would be.
#[cfg(windows)]
pub fn video_path(folder: &Path) -> Result<PathBuf> {
    Ok(video_paths(folder)?.0)
}

/// Render the video of a scene into the cache, or reuse the one that is there.
/// `Ok(None)` when nothing in the scene moves.
/// `folder` is the one the user picked: for a preset, not the scene's own.
pub fn prepare(folder: &Path) -> Result<Option<PathBuf>> {
    let dir = video_cache::dir()?;
    let (out, old) = video_paths(folder)?;
    video_cache::remove_leftovers(&dir);
    if !out.exists() && !video_cache::take_over(&old, &out) {
        println!("rendering {SECONDS} s of video, this takes a while…");
        let Some(report) = render(folder, &out, SECONDS)? else { return Ok(None) };
        println!("effects: {}, skipped: {}", report.effects, report.skipped.len());
    }
    video_cache::touch(&out);
    // Without knowing what is shown there is no telling what may go.
    if let Some(shown) = shown_now() {
        let limit = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default().video_cache_gb;
        video_cache::trim(&dir, limit as u64 * 1_000_000_000, &out, &shown);
    }
    Ok(Some(out))
}

/// Render (or reuse) the video of a scene and hand it to the Plasma plugin.
/// `Ok(false)` when this is not Plasma or the scene does not move.
pub fn apply_to_plasma(folder: &Path) -> Result<bool> {
    if !crate::plasma::is_plasma() {
        return Ok(false);
    }
    // What is always drawn live needs no video first: one is made only when it cannot be drawn live.
    #[cfg(windows)]
    if crate::support::drawn_live(&crate::we::Settings::of(folder).0) {
        let sound = crate::sound::tracks(folder, &sounds_dir()?.join(scene_id(folder))).ok().flatten();
        if crate::plasma::apply_live(folder, &video_path(folder)?, sound.is_some())? {
            return Ok(true);
        }
    }
    let Some(out) = prepare(folder)? else { return Ok(false) };
    let clock = crate::clock::overlay(folder, &video_cache::dir()?).unwrap_or_else(|e| {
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
    use super::{flat_fov, model, narrow_varyings, samplers_first, scene_id, sounds_dir, steps, straight, uses, Blend, Meets, Shake, Step};
    use crate::we::relaxed;
    use std::collections::HashMap;

    #[test]
    fn particles_share_one_list_of_triangles() {
        // Two squares of four corners each, the second one after the first.
        assert_eq!(super::squares(2), [0, 1, 2, 2, 1, 3, 4, 5, 6, 6, 5, 7]);
        assert_eq!(super::squares(300).iter().max(), Some(&1199));
    }

    #[test]
    fn time_of_scripts_keeps_up_with_the_clock() {
        let start = std::time::Instant::now();
        let at = |ms: u64| start + std::time::Duration::from_millis(ms);
        let mut played = super::Played::new(start);
        // Whatever the work of a frame costs, a second is a second.
        let all: f32 = (1..=50).map(|i| played.step(at(i * 20), 1.0)).sum();
        assert!((all - 1.0).abs() < 1e-4 && (played.time - 1.0).abs() < 1e-4, "{all}");
        // A pause does not count.
        played.pause(at(5000));
        assert!((played.step(at(5020), 1.0) - 0.02).abs() < 1e-4);
        assert!((played.time - 1.02).abs() < 1e-4);
        // Nor does more than a quarter of a second at once.
        assert_eq!(played.step(at(9000), 1.0), 0.25);
        // It goes on after a week as well.
        played.time = 604_800.0;
        (1..=50).for_each(|i| {
            played.step(at(9000 + i * 20), 1.0);
        });
        assert!((played.time - 604_801.0).abs() < 1e-3);
        // Twice as fast: two seconds in one.
        let mut fast = super::Played::new(start);
        assert!((fast.step(at(100), 2.0) - 0.2).abs() < 1e-4 && (fast.time - 0.2).abs() < 1e-4);
        let mut clock = super::Clock::new(start);
        assert!((clock.tick(at(1000), 0.5) - 0.5).abs() < 1e-4);
        assert!((clock.tick(at(2000), 2.0) - 2.5).abs() < 1e-4);
    }

    #[test]
    fn button_counts_become_presses_and_releases() {
        let mut known = [0, 0];
        assert_eq!(super::presses(&mut known, [1, 0]), [true]);
        assert_eq!(super::presses(&mut known, [2, 2]), [false, true, false]);
        assert!(super::presses(&mut known, [2, 2]).is_empty());
        assert!(super::presses(&mut known, [9000, 9000]).is_empty());
        assert_eq!(super::presses(&mut known, [9001, 9001]), [true, false]);
    }

    #[test]
    fn fragment_shaders_may_change_what_they_are_given() {
        let src = "varying vec2 v_A;\nvarying vec2 v_B;\nvoid main() {\n    v_A.x *= 2.0;\n    if (v_B == v_A) discard;\n}\n";
        let out = super::varyings_owned(src);
        assert!(
            out.starts_with("varying vec2 v_A;\nvec2 we_own_v_A = v_A;\n#define v_A we_own_v_A\nvarying vec2 v_B;\nvoid main"),
            "{out}"
        );
    }

    #[test]
    fn loops_start_at_whole_numbers_and_spare_ends_go() {
        let src = "#if A\n#ifdef B\n#endif\n#endif\n#endif // spare\n#if C\n#endif\nfor (int i = u_From; i < u_To; i++) {\n";
        let out = "#if A\n#ifdef B\n#endif\n#endif\n#if C\n#endif\nfor (int i = int(u_From); i < u_To; i++) {\n";
        assert_eq!(super::converted(src), out);
    }

    #[test]
    fn fractions_may_go_into_whole_numbers() {
        let src = "  int a = step(b.x, 0.1) * c;\nfor (int i = 0; i < 3; i++) {}\nint n;\nfloat f = 1.0;";
        let out = "int a = int(step(b.x, 0.1) * c);\nfor (int i = 0; i < 3; i++) {}\nint n;\nfloat f = float(1.0);\n";
        assert_eq!(super::converted(src), out);
    }

    #[test]
    fn larger_vectors_give_what_fits() {
        let src = "vec4 a = f(1.0);\nuniform vec2 b;\nvec2 c = a * b * 2.0 + a.zw + f(a);";
        let out = "vec4 a = vec4(f(1.0));\nuniform vec2 b;\nvec2 c = vec2(a.xy * b * 2.0 + a.zw + f(a));\n";
        assert_eq!(super::converted(src), out);
    }

    #[test]
    fn corners_are_not_named_after_themselves() {
        let vert = "uniform mat4 g_ModelViewProjectionMatrix;\nattribute vec3 a_Position;\nvoid main() {\nvec3 position = a_Position;\n}\n";
        let out = super::moving_corners(vert).unwrap();
        assert!(out.contains("vec3 position = we_Corner;"));
        assert_eq!(out.matches("a_Position").count(), 2, "{out}");
        assert!(super::moving_corners("attribute vec3 a_Position;\n").is_none());
        assert!(!super::finds_its_place(vert));
        let own = "attribute vec3 a_Position;\nvoid main() { gl_Position = mul(vec4(9.0, 1.0, 1.0, 1.0), g_ModelViewProjectionMatrix); }";
        assert!(super::finds_its_place(own) && !super::finds_its_place(&own.replace("9.0", "a_Position.x")));
    }

    #[test]
    fn some_pictures_are_lit() {
        let lit = |shader: &str, combos: serde_json::Value, own: serde_json::Value| {
            super::is_lit(&serde_json::json!({"shader": shader, "combos": combos}), &serde_json::json!({"combos": own}))
        };
        let none = serde_json::Value::Null;
        assert!(lit("genericimage2", serde_json::json!({"lighting": 1}), none.clone()));
        assert!(lit("genericimage4", serde_json::json!({"LIGHTING": 0, "REFLECTION": 1}), none.clone()));
        assert!(!lit("genericimage4", serde_json::json!({"LIGHTING": 0}), none.clone()));
        assert!(!lit("genericimage", serde_json::json!({"LIGHTING": 1}), none.clone()));
        assert!(!lit("effects/fluid", serde_json::json!({"LIGHTING": 1}), none));
        // What the object says goes before its material.
        assert!(!lit("genericimage4", serde_json::json!({"LIGHTING": 1}), serde_json::json!({"LIGHTING": 0})));
    }

    #[test]
    fn bones_turn_the_light_too() {
        let vert = "uniform mat3 g_NormalModelMatrix;\nuniform mat3 g_AltNormalModelMatrix;\n#define M g_AltNormalModelMatrix\n";
        let out = super::turning(vert);
        assert!(out.contains("attribute vec2 we_Turn;") && !out.contains("uniform mat3 g_AltNormalModelMatrix;"));
        assert!(out.contains("uniform mat3 g_NormalModelMatrix;") && out.ends_with("#define M g_AltNormalModelMatrix\n"));
        assert_eq!(super::turning("void main() {}"), "void main() {}");
    }

    #[test]
    fn a_larger_vector_may_go_into_a_smaller_one() {
        let src = "varying vec2 v_A;\nvec2 b = v_B; // all of it\nv_A = v_B;\nv_A.x = 1.0;\nv_A *= 2.0;\nif (a == b) {\n";
        let out = "varying vec2 v_A;\nvec2 b = vec2(v_B);\nv_A = vec2(v_B);\nv_A.x = 1.0;\nv_A *= 2.0;\nif (a == b) {\n";
        assert_eq!(super::converted(src), out);
        let src = "vec2 turn(vec2 v, float r) {\nreturn v;\n}\nvoid main() {\n}\n";
        let out = "vec2 turn(vec2 v, float r) {\nreturn v;\n}\n#define turn(a0,a1) turn(vec2(a0),float(a1))\nvoid main() {\n}\n";
        assert_eq!(super::arguments_converted(src), out);
    }

    #[test]
    fn a_layer_used_as_a_picture_is_named_by_its_id() {
        assert_eq!(super::composite("_rt_imageLayerComposite_499_a"), Some(499));
        assert_eq!(super::composite("_rt_FullFrameBuffer"), None);
    }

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
    fn commands_and_conditions_of_an_effect() {
        let effect = serde_json::json!({"passes": [
            {"material": "a"},
            {"command": "copy", "source": "x", "target": "y"},
            {"material": "b", "conditions": [{"LIGHTING": 1}]},
            {"material": "c", "conditions": [{"COUNT": {"op": "ge", "value": 2}}]},
            {"command": "swap", "source": "x", "target": "y"},
        ]});
        let (x, y) = (|| "x".to_owned(), || "y".to_owned());
        let of = |light: i64, count: i64| steps(&effect, &HashMap::from([("LIGHTING".into(), light), ("COUNT".into(), count)])).unwrap();
        // Passes keep their numbers when one is left out.
        assert_eq!(of(0, 3), [Step::Pass(0), Step::Copy(x(), y()), Step::Pass(2), Step::Swap(x(), y())]);
        assert_eq!(of(1, 1), [Step::Pass(0), Step::Copy(x(), y()), Step::Pass(1), Step::Swap(x(), y())]);
        assert!(steps(&serde_json::json!({"passes": [{"command": "dance"}]}), &HashMap::new()).is_err());
    }

    #[test]
    fn the_shake_stays_within_its_amplitude_and_joins_up() {
        let general = |on: bool| serde_json::json!({"camerashake": {"value": on}, "camerashakeamplitude": 0.3, "camerashakespeed": 1.5, "camerashakeroughness": 0.1});
        assert!(Shake::of(&general(false)).is_none());
        let shake = Shake::of(&general(true)).unwrap();
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;
        let places: Vec<_> = (0..1200).map(|i| shake.at(i as f32 / 60.0, 20.0)).collect();
        assert!(places.iter().flatten().all(|p| p.abs() <= 0.3));
        assert!(places.iter().any(|p| p[0].abs() > 0.15) && places.iter().any(|p| p[1].abs() > 0.15));
        assert!(places.windows(2).all(|p| (p[0][0] - p[1][0]).abs() < 0.02));
        // The end of a video fades into its start, drawn at these times.
        assert!((0..90).all(|i| near(shake.at(i as f32 / 60.0, 20.0), shake.at(20.0 + i as f32 / 60.0, 20.0))));
    }

    #[test]
    fn light_starts_to_glow_smoothly_around_the_threshold() {
        let glow = |b: f32, [threshold, start, wide, by]: [f32; 4]| {
            let soft = (b - start).clamp(0.0, wide);
            (soft * soft * by).max(b - threshold)
        };
        let edge = super::soft_edge(1.0, 0.1);
        assert!(glow(0.89, edge).abs() < 1e-6);
        assert!(glow(1.0, edge) > 0.02);
        assert!((glow(1.1, edge) - 0.1).abs() < 1e-3);
        let hard = super::soft_edge(0.7, 0.0);
        assert!(glow(0.7, hard).abs() < 1e-6 && (glow(1.7, hard) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn buffers_of_an_effect_may_be_cleared_and_count_on_conditions() {
        let def = serde_json::json!({"functions": {"clearDye": {"action": "clear", "fbos": ["a", "gone"]}, "odd": {"action": "fill"}}});
        let cleared = HashMap::from([("a".to_owned(), [0.5, 0.0, 0.0, 1.0])]);
        let out = super::functions(&def, &cleared);
        assert_eq!((out.len(), &out["clearDye"]), (1, &vec![("a".to_owned(), [0.5, 0.0, 0.0, 1.0])]));
        let bind = serde_json::json!([{"index": 0, "name": "a"}, {"index": 2, "name": "b", "conditions": [{"LIGHTING": 1}]}]);
        let names = |c: Option<&HashMap<String, i64>>| super::bound(&bind, c).len();
        assert_eq!(names(None), 1);
        assert_eq!(names(Some(&HashMap::new())), 1);
        assert_eq!(names(Some(&HashMap::from([("LIGHTING".to_owned(), 1)]))), 2);
    }

    #[test]
    fn both_shaders_agree_on_varyings() {
        use super::varyings_agreed;
        let vert = "varying vec4 v_A;\nvarying vec4 v_B;\nvarying vec4 v_C;\nvoid main() {}";
        let frag = "varying vec2 v_A;\nvarying vec4 v_B.xy; // size\nvarying vec2 v_C;\nvoid main() { v_A.zw; v_B.xy; v_C.xy; xv_C.zw; }";
        let (same, got) = varyings_agreed(vert, frag);
        assert_eq!(same, vert);
        assert!(got.starts_with("varying vec4 v_A;\nvarying vec4 v_B;\nvarying vec2 v_C;\n"), "{got}");
        // 49 pairs in 25 places.
        let list = "varying vec2 v_K[49];\nvoid main() { v_K[3]; }\n";
        let (vert, frag) = varyings_agreed(list, list);
        for s in [&vert, &frag] {
            assert!(s.starts_with("varying vec4 we_v_K[25];\nvec2 v_K[49];\n"), "{s}");
            crate::cast::strict(&format!("#version 130\n{s}")).unwrap();
        }
        assert!(vert.find("we_v_K[we_i] =").unwrap() > vert.find("v_K[3]").unwrap());
        assert!(frag.find("= we_i % 2").unwrap() < frag.find("v_K[3]").unwrap());
        let few = "varying vec2 v_K[9];\nvoid main() {}\n";
        assert_eq!(varyings_agreed(few, few).1, few);
    }

    #[test]
    fn a_fragment_shader_may_take_part_of_a_varying() {
        let (vert, frag) = narrow_varyings("varying vec4 v_A;\nvarying vec2 v_B;\n", "varying vec2 v_A; // two\nvarying vec2 v_B;\n");
        assert_eq!(vert, "#define v_A we_v_A\nvarying vec4 v_A;\nvarying vec2 v_B;\n");
        assert_eq!(frag, "varying vec4 we_v_A;\n#define v_A (we_v_A.xy)\nvarying vec2 v_B;\n");
        let (vert, frag) = narrow_varyings("varying vec2 v_A;\n", "varying vec4 v_A;\n");
        assert_eq!((vert.as_str(), frag.as_str()), ("varying vec4 v_A;\n#define v_A v_A.xy\n", "varying vec4 v_A;\n"));
    }

    #[test]
    fn textures_are_named_before_shared_headers() {
        let src = "vec4 a() { return texture2D(g_Texture0, v); }\nuniform sampler2D g_Texture0; // {}\n  uniform sampler2D g_Texture0;\nvoid main() {}\n";
        let out = samplers_first(src);
        assert_eq!(out, "uniform sampler2D g_Texture0;\nvec4 a() { return texture2D(g_Texture0, v); }\nvoid main() {}\n");
    }

    #[test]
    fn texts_are_read_with_their_looks() {
        let object = |more: serde_json::Value| {
            let mut o = serde_json::json!({"text": "12", "pointsize": 24, "padding": "5 6", "color": "1 0 0"});
            o.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            o
        };
        let of = |more| super::Writing::of(&object(more));
        let bare = of(serde_json::json!({"outline": false}));
        assert!(bare.looks.is_plain() && bare.room() == [5.0, 6.0] && bare.color == [1.0, 0.0, 0.0]);
        let line = serde_json::json!({"outline": {"value": true}, "outlinethickness": 3, "outlinecolor": "0 0 1"});
        let text = of(line.clone());
        assert_eq!(text.looks.outline, Some((3.0, [0.0, 0.0, 1.0])));
        assert!(text.room()[0] > 5.0 && super::has_looks(&object(line)));
        // Without distance fields there are no effects.
        assert!(of(serde_json::json!({"msdf": false, "outline": true, "blur": true, "dropshadow": true})).looks.is_plain());
        let shadow = of(serde_json::json!({"dropshadow": true, "dropshadowoffset": "3 -4"})).looks.shadow.unwrap();
        assert_eq!((shadow.offset, shadow.opacity), ([3.0, -4.0], 1.0));
        assert!(!super::has_looks(&object(serde_json::json!({"outline": false}))));
        assert!(super::has_looks(&serde_json::json!({"origin": {"value": "0 0 0", "script": "thisLayer.dropshadow = true"}})));
    }

    #[test]
    fn fog_gets_into_both_ways_of_drawing() {
        let times = |s: &str| super::foggy(s).split("void main()").nth(1).map_or(0, |m| m.matches("wk_fogged(").count());
        assert_eq!((times(super::PUT), times(super::MIX)), (1, 2));
    }

    #[test]
    fn finds_models_in_an_unpacked_scene() {
        let only = |on: &[usize]| -> [bool; 27] { std::array::from_fn(|i| on.contains(&i)) };
        let dir = std::env::temp_dir().join(format!("wallkiln-models-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("project.json"), r#"{"type": "scene", "file": "car.json"}"#).unwrap();
        std::fs::write(dir.join("car.json"), r#"{"objects": [{"id": 1, "image": "models/a.json"}]}"#).unwrap();
        assert_eq!(uses(&dir, &Default::default()), only(&[]));
        std::fs::write(dir.join("car.json"), r#"{"objects": [{"id": 1, "model": "models/car/body.mdl"}]}"#).unwrap();
        assert_eq!(uses(&dir, &Default::default()), only(&[0, 22, 24]));
        // Points of a path that move; layers bent along a path are new only in 3D scenes.
        for (general, object, new) in [
            ("{}", r#"{"path": {"points": [{"position": "0 0"}]}}"#, false),
            ("{}", r#"{"path": {"points": [{"position": {"animation": {}, "value": "0 0"}}]}}"#, true),
            ("{}", r#"{"pathdeform": true}"#, true),
            (r#"{"orthogonalprojection": {"width": 9, "height": 9}}"#, r#"{"pathdeform": true}"#, false),
        ] {
            std::fs::write(dir.join("car.json"), format!(r#"{{"general": {general}, "objects": [{object}]}}"#)).unwrap();
            assert_eq!(uses(&dir, &Default::default())[13], new, "{general} {object}");
        }
        std::fs::write(dir.join("car.json"), r#"{"general": {"bloom": {"value": true}}, "objects": []}"#).unwrap();
        assert_eq!(uses(&dir, &Default::default()), only(&[1]));
        std::fs::write(dir.join("car.json"), r#"{"general": {"bloom": true, "hdr": true}, "objects": []}"#).unwrap();
        assert_eq!(uses(&dir, &Default::default()), only(&[1]));
        std::fs::write(dir.join("car.json"), r#"{"general": {"bloom": false, "hdr": true}, "objects": []}"#).unwrap();
        assert_eq!(uses(&dir, &Default::default()), only(&[]));
        std::fs::create_dir_all(dir.join("materials")).unwrap();
        // A texture with variants, which were not shown before `VARIANTS_VERSION`.
        std::fs::write(dir.join("car.json"), r#"{"objects": []}"#).unwrap();
        let mut varied = b"TEXV0005\0TEXI0001\0".to_vec();
        varied.extend([0u8; 28]);
        varied.extend(b"TEXB0004\0");
        [1, u32::MAX, 1, 1, 1, 0].iter().for_each(|n: &u32| varied.extend(n.to_le_bytes()));
        varied.extend(b"{\"condition\":{\"name\":\"color\",\"condition\":\"1\"}}\0");
        std::fs::write(dir.join("materials/a.tex"), varied).unwrap();
        assert!(uses(&dir, &Default::default())[20]);
        std::fs::remove_file(dir.join("materials/a.tex")).unwrap();
        std::fs::create_dir_all(dir.join("materials")).unwrap();
        std::fs::write(dir.join("car.json"), r#"{"objects": [{"id": 1, "image": "car.model"}]}"#).unwrap();
        std::fs::write(dir.join("car.model"), r#"{"material": "materials/car.json"}"#).unwrap();
        let material = r#"{"passes": [{"shader": "genericimage4", "combos": {"LIGHTING": 1}}]}"#;
        std::fs::write(dir.join("materials/car.json"), material).unwrap();
        assert!(uses(&dir, &Default::default())[13], "a lit picture");
        // Particles are seen differently since `LATER_VERSION` only in 3D.
        for (general, later) in [("", true), (r#""orthogonalprojection": {"width": 9, "height": 9}"#, false)] {
            let scene = format!(r#"{{"general": {{{general}}}, "objects": [{{"id": 1, "particle": "particles/a.json"}}]}}"#);
            std::fs::write(dir.join("car.json"), scene).unwrap();
            assert_eq!(uses(&dir, &Default::default())[13], later);
            // Pictures that stand there, and particles tied to an axis, since `DEPTH_VERSION`.
            assert!(!uses(&dir, &Default::default())[14]);
            for object in [r#""image": "car.model""#, r#""text": "a""#, r#""particle": "particles/axis.json""#] {
                std::fs::create_dir_all(dir.join("particles")).unwrap();
                std::fs::write(dir.join("particles/axis.json"), r#"{"renderer": [{"name": "sprite", "orientation": "upright"}]}"#).unwrap();
                let scene = format!(r#"{{"general": {{{general}}}, "objects": [{{"id": 1, {object}}}]}}"#);
                std::fs::write(dir.join("car.json"), scene).unwrap();
                assert_eq!(uses(&dir, &Default::default())[14], later, "{object}");
            }
        }
        // Fog on pictures and texts, and the older material, since `LINKS_VERSION`.
        let new = |scene: String, pass: &str| {
            std::fs::write(dir.join("car.json"), scene).unwrap();
            std::fs::write(dir.join("materials/car.json"), format!(r#"{{"passes": [{pass}]}}"#)).unwrap();
            let all = uses(&dir, &Default::default());
            [all[15], all[16]]
        };
        let old = r#"{"shader": "genericimage2"}"#;
        let size = r#", "orthogonalprojection": {"width": 9, "height": 9}"#;
        for (version, flat, object, expected) in [
            (3, "", r#""text": "a""#, [true, false]),
            (2, "", r#""text": "a""#, [false, false]),
            (2, "", r#""text": "a", "pathdeform": true"#, [true, true]),
            (3, size, r#""text": "a""#, [false, true]),
            (2, size, r#""text": "a""#, [false, false]),
            (3, "", r#""model": "a.mdl""#, [false, false]),
        ] {
            let scene = format!(r#"{{"version": {version}, "general": {{"fogheight": true{flat}}}, "objects": [{{"id": 1, {object}}}]}}"#);
            assert_eq!(new(scene, old), expected, "{version} {flat} {object}");
        }
        for (object, pass, expected) in [
            ("", old, [false, false]),
            (r#", "alpha": 1, "brightness": 1, "color": "1 1 1""#, old, [false, false]),
            (r#", "alpha": 0.5"#, old, [true, false]),
            (r#", "alpha": 0.5"#, r#"{"shader": "genericimage2", "combos": {"version": 2}}"#, [false, false]),
            ("", r#"{"shader": "genericimage2", "constantshadervalues": {"Alpha": 0.5}}"#, [true, false]),
            // The oldest material, and brightness, since `FLAT_VERSION`.
            ("", r#"{"shader": "genericimage"}"#, [false, false]),
            (r#", "alpha": 0.5"#, r#"{"shader": "genericimage"}"#, [false, true]),
            ("", r#"{"shader": "genericimage", "constantshadervalues": {"Bright": 2}}"#, [false, true]),
            (r#", "brightness": 2"#, r#"{"shader": "genericimage4"}"#, [false, true]),
        ] {
            let scene = format!(r#"{{"objects": [{{"id": 1, "image": "car.model"{object}}}]}}"#);
            assert_eq!(new(scene, pass), expected, "{object} {pass}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn other_settings_give_another_video() {
        let q = super::Quality { fps: 30, max_side: 1920.0, ultra: false, samples: 0 };
        let of = |v: serde_json::Value| super::settings_key(&crate::we::Settings::from_project(&v), q);
        let zoom = |z: f64| serde_json::json!({"general": {"properties": {"zoom": {"value": z}}}});
        assert_eq!(of(zoom(1.0)), of(zoom(1.0)));
        assert_ne!(of(zoom(1.0)), of(zoom(2.0)));
        assert_eq!(of(zoom(1.0)).len(), 8);
        let smooth = super::Quality { fps: 60, ..q };
        let key = |q| super::settings_key(&crate::we::Settings::from_project(&serde_json::json!({})), q);
        assert_ne!(key(q), key(super::Quality { ultra: true, ..q }));
        assert_ne!(key(q), key(super::Quality { samples: 4, ..q }));
        assert_ne!(of(zoom(1.0)), super::settings_key(&crate::we::Settings::from_project(&zoom(1.0)), smooth));
    }

    #[test]
    fn particles_in_3d_are_seen_under_the_mouse() {
        use crate::model::{look_at, mul, perspective, rotate, scale, translate};
        // From above, and a system that is turned and small: what it makes at the mouse must be seen there.
        let (view, ..) = look_at([-2.3, 2.5, 4.7], [-2.4, 1.7, 4.0], [-0.2, 1.0, 0.0]);
        let see = mul(&super::upside_down(&perspective(50.0, 16.0 / 9.0, 0.01, 10000.0)), &view);
        for turn in [[0.0; 3], [0.4, 0.9, 0.5]] {
            let world = mul(&translate(-1.1, 1.6, -0.2), &mul(&rotate(turn[0], turn[1], turn[2]), &scale(0.5, 0.5, 0.5)));
            for pointer in [[0.5, 0.5], [0.25, 0.3], [0.75, 0.8]] {
                let [x, y, z] = super::under_mouse(&see, &world, pointer);
                let m = mul(&see, &world);
                let row = |r: usize| m[r] * x + m[4 + r] * y + m[8 + r] * z + m[12 + r];
                let seen = [0, 1].map(|r| (row(r) / row(3) + 1.0) / 2.0);
                assert!((0..2).all(|i| (seen[i] - pointer[i]).abs() < 1e-3), "{seen:?} {pointer:?}");
            }
        }
    }

    #[test]
    fn a_window_shows_a_part_of_a_flat_scene() {
        use std::f32::consts::FRAC_PI_2;
        let near = |a: [f32; 2], b: [f32; 2]| assert!((a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3, "{a:?} {b:?}");
        // The camera is 10 further right and turned a quarter to the left, so the picture turns to the right.
        let w = super::Window { middle: [50.0, 25.0], at: [10.0, 0.0], zoom: 2.0, turn: -FRAC_PI_2 };
        near(w.put([60.0, 25.0]), [50.0, 25.0]);
        near(w.put([60.0, 15.0]), [70.0, 25.0]);
        near(w.back(w.put([12.0, 34.0])), [12.0, 34.0]);
    }

    #[test]
    fn paths_of_a_camera_are_in_the_scene_or_in_files() {
        let file = serde_json::json!({"paths": [{"name": "a"}, {"name": "b"}]});
        let files = super::Files {
            pkg: std::collections::HashMap::from([("a.json".to_owned(), file.to_string().into_bytes())]),
            assets: None,
            settings: Default::default(),
        };
        let count = |o: super::Value| super::camera_paths(&files, &o).len();
        assert_eq!(count(serde_json::json!({"paths": [{"name": "c"}, "a.json"]})), 3);
        assert_eq!(count(serde_json::json!({"path": "a.json"})), 2);
        assert_eq!(count(serde_json::json!({"camera": "x", "paths": "none.json"})), 0);
    }

    #[test]
    fn the_camera_goes_from_flight_to_flight() {
        use super::{camera_path, model, Camera, Files, Value};
        use std::collections::HashMap;
        let point = |time: f32, x: f32| serde_json::json!({"timestamp": time, "eye": format!("{x} 0 5"), "center": format!("{x} 0 0"), "up": "0 1 0"});
        let flights = serde_json::json!({"paths": [
            {"duration": 10, "transforms": [point(0.0, 0.0), point(10.0, 10.0)]}, {"duration": 30, "transforms": [point(0.0, 100.0), point(20.0, 200.0)]}]});
        let files = Files {
            pkg: HashMap::from([("a.json".to_owned(), flights.to_string().into_bytes())]),
            assets: None,
            settings: Default::default(),
        };
        let camera = |paths: Value| Camera {
            proj: model::IDENTITY,
            path: Some(camera_path(&files, &serde_json::json!({"eye": "7 0 1", "paths": paths}))),
            ambient: [0.0; 3],
            skylight: [0.0; 3],
        };
        let tour = camera(serde_json::json!(["a.json"]));
        for (time, x) in [(0.0, 0.0), (5.0, 5.0), (10.0, 100.0), (20.0, 150.0), (35.0, 200.0), (45.0, 5.0)] {
            assert_eq!(tour.view(time).1[0], x, "after {time} s");
        }
        for (time, covered) in [(0.0, 0.0), (5.0, 0.0), (9.5, 0.5), (10.0, 1.0), (10.25, 0.75), (39.5, 0.5), (40.0, 1.0)] {
            assert!((tour.covered(time) - covered).abs() < 1e-3, "after {time} s: {}", tour.covered(time));
        }
        let still = camera(Value::Null);
        assert_eq!((still.view(99.0).1[0], still.covered(0.0)), (7.0, 0.0));
    }

    #[test]
    fn flights_that_share_a_clock_are_found() {
        use super::{flights, shared_flights, Files, Value};
        let flight = |more: Value| {
            let mut f = serde_json::json!({"duration": 2, "transforms": [{"timestamp": 0, "eye": "0 0 5"}]});
            f.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            f
        };
        let of = |more: Value, clock: Value, general: Value| {
            let file = serde_json::json!({"paths": [flight(serde_json::json!({})), flight(more)]});
            let files = Files {
                pkg: std::collections::HashMap::from([("a.json".to_owned(), file.to_string().into_bytes())]),
                assets: None,
                settings: Default::default(),
            };
            let root = serde_json::json!({"camera": {"paths": ["a.json"]}, "general": general, "globalanimations": [{"id": clock}]});
            assert_eq!(flights(&files, &root), 2);
            shared_flights(&files, &root).map(|f| f.len())
        };
        let goes = serde_json::json!({"scope": "global", "globalanimation": 5});
        let (deep, flat) = (serde_json::json!({}), serde_json::json!({"orthogonalprojection": {"width": 9, "height": 9}}));
        assert_eq!(of(goes.clone(), 5.into(), deep.clone()), Some(2));
        assert_eq!(of(serde_json::json!({"animation": goes}), "5".into(), deep.clone()), Some(2));
        // A clock the scene does not have, one of its own, and a flat scene.
        assert_eq!(of(goes.clone(), 6.into(), deep.clone()), None);
        assert_eq!(of(serde_json::json!({"scope": "local", "globalanimation": 5}), 5.into(), deep), None);
        assert_eq!(of(goes, 5.into(), flat), None);
    }

    #[test]
    fn links_and_shared_flights_make_a_new_video() {
        let dir = std::env::temp_dir().join(format!("wallkiln-links-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let of = |scene: serde_json::Value| {
            std::fs::write(dir.join("scene.json"), scene.to_string()).unwrap();
            std::fs::write(dir.join("project.json"), r#"{"file": "scene.json", "type": "scene"}"#).unwrap();
            uses(&dir, &Default::default())[15]
        };
        let alpha = |options: serde_json::Value| serde_json::json!({"objects": [{"id": 1, "alpha": {"animation": {"options": options}}}]});
        assert!(!of(alpha(serde_json::json!({"fps": 30}))));
        assert!(of(alpha(serde_json::json!({"parent": {"key": "origin"}}))));
        let camera = |id: i32| serde_json::json!({"globalanimations": [{"id": 5}], "camera": {"paths": [{"scope": "global", "globalanimation": id}]}});
        assert!(of(camera(5)) && !of(camera(6)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn lamps_that_shine_otherwise_make_a_new_video() {
        let dir = std::env::temp_dir().join(format!("wallkiln-lamps-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("materials")).unwrap();
        std::fs::write(dir.join("project.json"), r#"{"file": "scene.json", "type": "scene"}"#).unwrap();
        let of = |lamp: &str, pass: &str| {
            std::fs::write(dir.join("scene.json"), format!(r#"{{"objects": [{{"id": 1, "light": "{lamp}"}}]}}"#)).unwrap();
            std::fs::write(dir.join("materials/a.json"), format!(r#"{{"passes": [{pass}]}}"#)).unwrap();
            uses(&dir, &Default::default())[17]
        };
        let pass = |shader: &str, lit: i32| format!(r#"{{"shader": "{shader}", "combos": {{"LIGHTING": {lit}}}}}"#);
        assert!(of("lspot", &pass("generic2", 1)) && of("lpoint", &pass("generic2", 1)));
        // The oldest lamps are new only to what does not see them any more.
        assert!(!of("point", &pass("generic", 1)) && !of("point", &pass("genericimage2", 1)));
        assert!(of("point", &pass("genericimage4", 1)) && !of("point", &pass("genericimage4", 0)));
        assert!(of("point", r#"{"shader": "generic4"}"#) && !of("point", r#"{"shader": "genericparticle"}"#));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn materials_meet_what_is_there_by_name() {
        let of = |pass: serde_json::Value| Meets::of(&pass);
        assert_eq!(of(serde_json::json!({})), Meets::USUAL);
        assert_eq!(of(serde_json::json!({"blending": "translucent", "depthwrite": "enabled"})), Meets::USUAL);
        let solid = of(serde_json::json!({"blending": "normal"}));
        assert!(solid.solid() && solid.hides && solid.cut < 0.0);
        let holes = of(serde_json::json!({"blending": "alphatocoverage", "depthwrite": "disabled"}));
        assert!(holes.solid() && !holes.hides && holes.cut == 0.5);
        assert_eq!(of(serde_json::json!({"blending": "screen"})).blend, Blend::Screen);
        let prepared =
            ["translucent", "additive", "multiply", "modulate2x", "subtractive", "darken"].map(|n| Blend::named(Some(n)).prepared());
        assert_eq!(prepared, [0, 1, 3, 4, 0, 0]);
    }

    #[test]
    fn flat_scenes_see_models_wide() {
        assert_eq!(flat_fov(&serde_json::json!({"fov": 50})), 95.0);
        assert_eq!(flat_fov(&serde_json::json!({"fov": 50, "perspectiveoverridefov": 30})), 30.0);
    }

    #[test]
    fn depth_becomes_a_distance() {
        for deep in [true, false] {
            let proj = if deep { model::perspective(50.0, 1.5, 0.5, 200.0) } else { model::ortho(-1.5, 1.5, -1.0, 1.0, 0.5, 200.0) };
            let [x, y, z, w] = straight(&proj);
            for far in [0.5, 3.0, 150.0] {
                let row = |r: usize| proj[8 + r] * -far + proj[12 + r];
                let value = row(2) / row(3) * 0.5 + 0.5;
                let back = (value * z + w) / (value * x + y);
                assert!((back - far).abs() < far * 0.01, "{deep} {far} {back}");
            }
        }
    }

    #[test]
    fn models_show_pictures_of_layers() {
        let pass = r#"{"passes": [{"textures": ["_rt_imageLayerComposite_641_a", null, "skin"]}]}"#;
        let pkg = [("materials/eye.json".to_owned(), pass.as_bytes().to_vec()), ("models/x.json".to_owned(), pass.as_bytes().to_vec())];
        let files = crate::we::Files { pkg: pkg.into(), assets: None, settings: Default::default() };
        assert_eq!(super::shown_on_models(&files), [641]);
    }

    #[test]
    fn things_look_along_paths_that_lie_down() {
        use super::{aligned, model};
        use std::f32::consts::FRAC_PI_2;
        let same = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-3);
        let flat = model::IDENTITY;
        assert!(same(aligned([0.1, 0.2, 0.3], [0.0, 2.0, 0.0], &flat, &flat), [0.1, 0.2, 0.3 + FRAC_PI_2]));
        // The paths of Sonic Jam: over the ground, with a thing that stands on them.
        let path = model::rotate(-FRAC_PI_2, std::f32::consts::PI, 0.0);
        for way in [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [-0.6, 0.0, 0.8]] {
            let [x, y, z] = aligned([FRAC_PI_2, 0.0, FRAC_PI_2], way, &path, &flat);
            let m = model::rotate(x, y, z);
            // It stands upright and its front, z, looks along the path.
            assert!(same([m[4], m[5], m[6]], [0.0, 1.0, 0.0]) && same([m[8], m[9], m[10]], way), "{way:?} {m:?}");
        }
    }

    #[test]
    fn parallax_lays_layers_apart() {
        // The trees of 3817652306 are 2048 wide.
        let x = |at: f32| at + super::apart(2.0, [1.85, 1.0], [at - 960.0, 0.0])[0];
        for (a, b) in [(88.6, 524.257), (524.257, 960.0), (960.0, 1395.74)] {
            assert!((x(b) - x(a) - 2048.0).abs() < 1.0, "{}", x(b) - x(a));
        }
    }

    #[test]
    fn what_the_sweep_found_makes_a_new_video() {
        let dir = std::env::temp_dir().join(format!("wallkiln-swept-{}", std::process::id()));
        for d in ["materials", "particles", "shaders"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("project.json"), r#"{"file": "scene.json", "type": "scene"}"#).unwrap();
        let of = |object: &str| {
            std::fs::write(dir.join("scene.json"), format!(r#"{{"general": {{}}, "objects": [{{"id": 1, {object}}}]}}"#)).unwrap();
            uses(&dir, &Default::default())[24]
        };
        assert!(!of(r#""text": "12:34""#) && of(r#""text": "\u6211""#));
        let many = |n: u32| std::fs::write(dir.join("particles/a.json"), format!(r#"{{"maxcount": {n}}}"#)).unwrap();
        many(4000);
        assert!(!of(r#""particle": "particles/a.json""#));
        many(4001);
        assert!(of(r#""particle": "particles/a.json""#));
        many(1);
        std::fs::write(dir.join("shaders/a.frag"), "void main() {}").unwrap();
        assert!(of(r#""particle": "particles/a.json""#));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rays_get_as_much_room_as_their_points_take() {
        let rays = |p0: &str| {
            let points = serde_json::json!({"point0": p0, "point1": "1 0", "point2": "1 3", "point3": "0 1", "rayspeed": 1});
            let passes = serde_json::json!([{"combos": {"DIRECTDRAW": 1}, "constantshadervalues": points}]);
            serde_json::json!({"shape": "quad", "effects": [{"file": "effects/lightshafts/effect.json", "passes": passes}]})
        };
        let (wider, room) = super::rays_wider(&rays("-1 0")).unwrap();
        assert_eq!(room, [-1.0, 0.0, 1.0, 3.0]);
        let now = &wider["effects"][0]["passes"][0]["constantshadervalues"];
        assert_eq!((&now["point0"], &now["point1"], &now["point2"]), (&"0 0".into(), &"1 0".into(), &"1 1".into()));
        let mut inside = rays("0 0");
        inside["effects"][0]["passes"][0]["constantshadervalues"]["point2"] = "1 1".into();
        assert!(super::rays_wider(&inside).is_none() && super::rays_wider(&serde_json::json!({"shape": "quad"})).is_none());
    }

    #[test]
    fn new_letters_and_colours_make_a_new_video() {
        let dir = std::env::temp_dir().join(format!("wallkiln-letters-{}", std::process::id()));
        for d in ["particles", "shaders"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("project.json"), r#"{"file": "scene.json", "type": "scene"}"#).unwrap();
        let of = |object: &str| {
            std::fs::write(dir.join("scene.json"), format!(r#"{{"general": {{}}, "objects": [{{"id": 1, {object}}}]}}"#)).unwrap();
            uses(&dir, &Default::default())[25]
        };
        let grains = |color: &str| {
            let step = format!(r#"{{"initializer": [{{"name": "colorrandom", "min": "{color}", "max": "{color}"}}]}}"#);
            std::fs::write(dir.join("particles/a.json"), step).unwrap();
        };
        let plain = r#""particle": "particles/a.json""#;
        let chosen = r#""particle": "particles/a.json", "instanceoverride": {"colorn": "1 0 0"}"#;
        grains("255 255 255");
        assert!(!of(plain) && !of(chosen) && of(r#""text": "12:34""#));
        grains("0 0 255");
        assert!(!of(plain) && of(chosen));
        let shaders = |ours: &str| {
            std::fs::write(dir.join("shaders/a.vert"), "varying vec4 v;\nvoid main() { v = vec4(1.0); }\n").unwrap();
            std::fs::write(dir.join("shaders/a.frag"), format!("varying {ours} v;\r\nvoid main() {{ gl_FragColor = vec4(v.z); }}\r\n"))
                .unwrap();
        };
        shaders("vec4");
        assert!(!of(plain));
        let rays = |on: u32| {
            format!(r#""shape": "quad", "effects": [{{"passes": [{{"combos": {{"{}": 1}}}}]}}]"#, ["RAYMODE", "DIRECTDRAW"][on as usize])
        };
        assert!(!of(&rays(0)) && of(&rays(1)));
        let on = |image: &str| format!(r#""image": "models/util/{image}.json"}}, {{"id": 2, "parent": 1"#);
        assert!(!of(&on("solidlayer")) && of(&on("composelayer")));
        shaders("vec2");
        assert!(of(plain));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn new_materials_make_a_new_video() {
        let dir = std::env::temp_dir().join(format!("wallkiln-materials-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("materials")).unwrap();
        std::fs::write(dir.join("project.json"), r#"{"file": "scene.json", "type": "scene"}"#).unwrap();
        std::fs::write(dir.join("a.json"), r#"{"material": "materials/a.json"}"#).unwrap();
        let of = |general: &str, object: &str, blending: &str| {
            std::fs::write(dir.join("scene.json"), format!(r#"{{"general": {{{general}}}, "objects": [{{"id": 1, {object}}}]}}"#)).unwrap();
            std::fs::write(dir.join("materials/a.json"), format!(r#"{{"passes": [{{"blending": "{blending}"}}]}}"#)).unwrap();
            uses(&dir, &Default::default())[22]
        };
        let (flat, picture) = (r#""orthogonalprojection": {"width": 9, "height": 9}"#, r#""image": "a.json""#);
        assert!(!of(flat, picture, "translucent") && !of("", picture, "additive"));
        assert!(of(flat, picture, "normal") && of(flat, picture, "screen"));
        assert!(of(r#""transparentsorting": true"#, picture, "translucent"));
        let over = |more: &str| format!(r#""image": "models/util/fullscreenlayer.json"{more}"#);
        assert!(of(flat, &over(r#", "color": "0 0 0""#), "translucent") && !of(flat, &over(r#", "alpha": 1"#), "translucent"));
        assert!(of(flat, r#""image": "a.json", "perspective": true"#, "translucent"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn effects_are_lit_where_their_layer_is() {
        use super::{has_lit_effect, model, on_quad, Value};
        let lit = |v: Value| serde_json::json!({"effects": [{"passes": [{}, {"combos": {"LIGHTING": v}}]}]});
        assert!(has_lit_effect(&lit(1.into())) && has_lit_effect(&lit(serde_json::json!({"value": 1}))));
        assert!(!has_lit_effect(&lit(0.into())) && !has_lit_effect(&serde_json::json!({"effects": [{"passes": [{}]}]})));
        // The first row is the top of the layer.
        let m = on_quad(&model::translate(100.0, 50.0, 7.0), (40.0, 20.0));
        let at = |x: f32, y: f32| [0, 1, 2].map(|r| m[r] * x + m[4 + r] * y + m[12 + r]);
        assert_eq!(at(-1.0, -1.0), [80.0, 60.0, 7.0]);
        assert_eq!(at(1.0, 1.0), [120.0, 40.0, 7.0]);
    }
}
