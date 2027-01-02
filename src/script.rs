// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! script.rs — run the scripts of a scene (SceneScript).
//!
//! The scripts are somebody else's code. They run in QuickJS, which by itself
//! knows no files, network or programs, with a limit on memory and on the time
//! one picture may take. What they see of Wallpaper Engine is written in
//! `script/prelude.js`; it keeps the scene's state and tells the renderer only
//! what changed.

use anyhow::{anyhow, Result};
use rquickjs::{CatchResultExt, Context, Ctx, Function, Persistent, Runtime};
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

const PRELUDE: &str = include_str!("script/prelude.js");
const MEMORY: usize = 256 << 20;
/// A script that runs longer than this in one picture is stopped.
const PATIENCE: Duration = Duration::from_secs(2);

/// Something a script changed or asked for.
#[derive(Debug, PartialEq)]
pub enum Change {
    /// A property of a layer: id, name, value.
    Layer(i64, String, Value),
    /// An effect was shown or hidden: layer, effect.
    Effect(i64, usize, bool),
    /// A shader value: layer, effect, pass, its name in the scene, numbers.
    Value(i64, usize, usize, String, Vec<f32>),
    /// A shader value of a material of models: its file, the name, numbers.
    Material(String, String, Vec<f32>),
    /// One of the scene's own settings (`general`): name, value.
    Scene(String, Value),
    /// The camera: where it is, what it looks at, which way is up, and its zoom.
    Camera([f32; 3], [f32; 3], [f32; 3], f32),
    /// What a camera that is a layer sees now; `None`: back to the scene's own camera.
    Shot(Option<Shot>),
    Create(Value),
    /// The shapes scripts made for models, by their number; `None`: no longer needed.
    Model(i64, Option<Vec<crate::model::Mesh>>),
    /// New vertices or triangles for one of these shapes.
    Mesh(i64, usize, Option<Vec<f32>>, Option<Vec<u32>>),
    Destroy(i64),
    /// All layers, from back to front.
    Order(Vec<i64>),
    /// Play, stop or pause a sound layer.
    Sound(i64, String),
    /// A function of an effect is to be run: layer, effect, name.
    Function(i64, usize, String),
    /// How a pass of an effect is drawn: blending, `colorwrite` and the like.
    Look(i64, usize, usize, String, String),
    /// Which picture of its GIF a layer shows; `None`: the one that goes with the time.
    Gif(i64, Option<usize>),
    /// The video a layer shows is told where to be and how to play.
    Film(i64, crate::film::Order),
    /// What scripts do with the bones of a layer.
    Bones(i64, crate::skeleton::Order),
    /// A particle system is told to play, pause, stop, or emit that many at once.
    Particles(i64, crate::particles::Order),
    /// Open what the user chose for a setting of kind `usershortcut`.
    Open(String),
    /// `localStorage`, to be kept.
    Store(Value),
}

/// The view of a camera that is a layer, or of the scene's own when the prelude keeps its time.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub eye: [f32; 3],
    pub center: [f32; 3],
    pub up: [f32; 3],
    /// For flat scenes.
    pub zoom: f32,
    /// For 3D scenes, in degrees.
    pub fov: f32,
    /// How much of the picture is covered between two paths, 0..1.
    pub covered: f32,
    /// What it hangs on that goes along a path, and where scripts think that is.
    pub hung: Option<(i64, [f32; 16])>,
}

/// What the scripts get to know for one picture.
#[derive(Default)]
pub struct Input {
    pub dt: f32,
    pub time: f32,
    /// The mouse in scene units from the bottom left; `None` while unknown.
    pub mouse: Option<[f32; 2]>,
    /// The left button's presses (`true`) and releases since the last picture.
    pub buttons: Vec<bool>,
    /// `{"16": [left, right], ...}`, for scripts that listen.
    pub audio: Option<Value>,
    /// Events for every script: name and argument.
    pub events: Vec<(&'static str, Value)>,
    /// The picture is shown as the screensaver.
    pub screensaver: bool,
}

pub struct Scripts {
    frame: Option<Persistent<Function<'static>>>,
    context: Context,
    _runtime: Runtime,
    deadline: Rc<Cell<Instant>>,
    /// Some script asked for the sound spectrum.
    pub listens: bool,
    /// Some script asks where bones are.
    pub bones: bool,
    /// Of any layer, and not only of those that others are fixed to.
    pub all_bones: bool,
    /// Some script asks for blend shapes.
    pub shapes: bool,
}

/// Whether any value in `v` has a script.
pub fn has_scripts(v: &Value) -> bool {
    match v {
        Value::Object(o) => o.get("script").is_some_and(Value::is_string) || o.values().any(has_scripts),
        Value::Array(a) => a.iter().any(has_scripts),
        _ => false,
    }
}

/// Whether any value in `v` moves by itself (`{"animation": ...}`).
pub fn has_animations(v: &Value) -> bool {
    match v {
        Value::Object(o) => o.get("animation").is_some_and(Value::is_object) || o.values().any(has_animations),
        Value::Array(a) => a.iter().any(has_animations),
        _ => false,
    }
}

impl Scripts {
    /// Load the scripts of `host["objects"]` and run their `init`. See
    /// `__start` for the other parts of `host`.
    pub fn start(host: &Value) -> Result<(Scripts, Vec<Change>)> {
        let runtime = Runtime::new()?;
        runtime.set_memory_limit(MEMORY);
        let deadline = Rc::new(Cell::new(Instant::now() + PATIENCE * 5));
        let until = deadline.clone();
        runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() > until.get())));
        let context = Context::full(&runtime)?;
        let (frame, text) = context.with(|ctx| -> Result<_> {
            ctx.eval::<(), _>(PRELUDE).catch(&ctx).map_err(|e| anyhow!("{e}"))?;
            let start: Function = ctx.globals().get("__start")?;
            let text: String = start.call((host.to_string(),)).catch(&ctx).map_err(|e| anyhow!("{e}"))?;
            let frame: Function = ctx.globals().get("__frame")?;
            // Out of reach of the scripts.
            for name in ["__start", "__frame"] {
                ctx.globals().remove(name)?;
            }
            Ok((Persistent::save(&ctx, frame), text))
        })?;
        let listens = ["objects", "general", "materials"].iter().any(|k| host[*k].to_string().contains("registerAudioBuffers"));
        Ok((
            Scripts {
                frame: Some(frame),
                context,
                _runtime: runtime,
                deadline,
                listens,
                bones: sees_bones(host),
                all_bones: asks(host, &["Bone", "ttachment"]),
                shapes: weighs_shapes(host),
            },
            changes(&text),
        ))
    }

    /// Run what is due for one picture.
    #[cfg(test)]
    pub fn frame(&self, input: &Input) -> Vec<Change> {
        self.frame_with(input, Value::Null, Value::Null)
    }

    /// What the scripts change in the next picture. `bones` has the matrices of the bones of each layer.
    pub fn frame_with(&self, input: &Input, bones: Value, shapes: Value) -> Vec<Change> {
        let Some(frame) = &self.frame else { return Vec::new() };
        self.deadline.set(Instant::now() + PATIENCE);
        let [x, y] = input.mouse.unwrap_or_default();
        let text = json!({
            "dt": input.dt,
            "time": input.time,
            "mouse": {"known": input.mouse.is_some(), "x": x, "y": y, "buttons": input.buttons},
            "audio": input.audio,
            "events": input.events,
            "bones": bones,
            "shapes": shapes,
            "screensaver": input.screensaver,
        })
        .to_string();
        let out = self.context.with(|ctx: Ctx| -> Result<String> {
            let frame = frame.clone().restore(&ctx)?;
            frame.call((text,)).catch(&ctx).map_err(|e| anyhow!("{e}"))
        });
        match out {
            Ok(text) => changes(&text),
            Err(e) => {
                log::warn!("scripts: {e:#}");
                Vec::new()
            }
        }
    }
}

impl Drop for Scripts {
    fn drop(&mut self) {
        // QuickJS wants its values back before the runtime goes.
        let frame = self.frame.take();
        self.context.with(|_| drop(frame));
    }
}

fn changes(text: &str) -> Vec<Change> {
    let Ok(Value::Array(list)) = serde_json::from_str(text) else { return Vec::new() };
    list.iter().filter_map(change).collect()
}

fn floats(v: &Value) -> Vec<f32> {
    v.as_array().into_iter().flatten().map(|n| n.as_f64().unwrap_or(0.0) as f32).collect()
}

fn whole(v: &Value) -> Vec<u32> {
    v.as_array().into_iter().flatten().map(|n| n.as_f64().map_or(u32::MAX, |n| n as u32)).collect()
}

/// A shape of `createModelData`. Without `indices` every three vertices are a triangle.
fn shape(v: &Value) -> Result<crate::model::Mesh> {
    use crate::model::{Layout, Mesh};
    let format: Vec<&str> = v["format"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let layout = Layout::named(&format)?;
    let vertices = floats(&v["vertices"]);
    let indices = if v["indices"].is_array() { whole(&v["indices"]) } else { (0..(vertices.len() / layout.stride) as u32).collect() };
    let mesh = Mesh { material: v["material"].as_str().unwrap_or_default().to_owned(), skins: Vec::new(), layout, vertices, indices };
    mesh.check()?;
    Ok(mesh)
}

fn change(c: &Value) -> Option<Change> {
    let id = || c[1].as_i64();
    let index = |i: usize| c[i].as_u64().map(|n| n as usize);
    let text = |i: usize| c[i].as_str().map(str::to_owned);
    let three = |i: usize| <[f32; 3]>::try_from(floats(&c[i])).ok();
    let number = |i: usize| c[i].as_f64().map(|n| n as f32);
    Some(match c[0].as_str()? {
        "layer" => Change::Layer(id()?, text(2)?, c[3].clone()),
        "effect" => Change::Effect(id()?, index(2)?, c[3].as_bool()?),
        "value" => {
            let numbers = c[5].as_array()?.iter().filter_map(Value::as_f64).map(|n| n as f32).collect();
            Change::Value(id()?, index(2)?, index(3)?, text(4)?, numbers)
        }
        "material" => Change::Material(text(1)?, text(2)?, floats(&c[3])),
        "scene" => Change::Scene(text(1)?, c[2].clone()),
        "camera" => Change::Camera(three(1)?, three(2)?, three(3)?, number(4)?),
        "shot" if c[1].is_null() => Change::Shot(None),
        "shot" => Change::Shot(Some(Shot {
            eye: three(1)?,
            center: three(2)?,
            up: three(3)?,
            zoom: number(4)?,
            fov: number(5)?,
            covered: number(6)?,
            hung: c[7].as_i64().zip(floats(&c[8]).try_into().ok()),
        })),
        "create" => Change::Create(c[1].clone()),
        "model" => {
            let shapes = c[2].as_array().map(|s| s.iter().map(shape).collect::<Result<Vec<_>>>());
            match shapes.transpose() {
                Ok(shapes) => Change::Model(id()?, shapes),
                Err(e) => {
                    log::warn!("a model made by a script cannot be drawn: {e:#}");
                    return None;
                }
            }
        }
        "mesh" => {
            let indices = c[4].is_array().then(|| whole(&c[4]));
            Change::Mesh(id()?, index(2)?, c[3].is_array().then(|| floats(&c[3])), indices)
        }
        "destroy" => Change::Destroy(id()?),
        "order" => Change::Order(c[1].as_array()?.iter().filter_map(Value::as_i64).collect()),
        "sound" => Change::Sound(id()?, text(2)?),
        "function" => Change::Function(id()?, index(2)?, text(3)?),
        "look" => Change::Look(id()?, index(2)?, index(3)?, text(4)?, text(5)?),
        "gif" => Change::Gif(id()?, c[2].as_u64().map(|n| n as usize)),
        "film" => Change::Film(
            id()?,
            crate::film::Order { to: c[2].as_f64(), rate: c[3].as_f64()?, playing: c[4].as_bool()?, looped: c[5].as_bool()? },
        ),
        "bones" => {
            use crate::skeleton::{Order, Play};
            let bone = || c[3].as_u64().map(|n| n as usize);
            let matrix = |v: &Value| Some((v[0].as_u64()? as usize, <[f32; 16]>::try_from(floats(&v[1])).ok()?));
            Change::Bones(
                id()?,
                match c[2].as_str()? {
                    "plays" => Order::Plays(Play::all(&json!({"animationlayers": c[3]}))),
                    "force" => Order::Force(c[3].as_array()?.iter().filter_map(matrix).collect()),
                    "weigh" => Order::Weigh(
                        c[3].as_array()?.iter().filter_map(|w| Some((w[0].as_u64()? as usize, w[1].as_f64()? as f32))).collect(),
                    ),
                    "push" => Order::Push(bone(), <[f32; 3]>::try_from(floats(&c[4])).ok()?, <[f32; 3]>::try_from(floats(&c[5])).ok()?),
                    _ => Order::Still(bone()),
                },
            )
        }
        "particles" => {
            use crate::particles::Order;
            Change::Particles(
                id()?,
                match c[2].as_str()? {
                    "play" => Order::Play,
                    "pause" => Order::Pause,
                    "stop" => Order::Stop,
                    "emit" => Order::Emit(c[3].as_f64()? as u32),
                    "set" => Order::Set(setting(c[3].as_str()?)?, <[f32; 3]>::try_from(floats(&c[4])).ok()?),
                    _ => return None,
                },
            )
        }
        "open" => Change::Open(text(1)?),
        "store" => Change::Store(c[1].clone()),
        "log" => {
            log::info!("script: {}", c[1].as_str()?);
            return None;
        }
        _ => return None,
    })
}

/// What the prelude gives to scripts; anything else they call is missing.
const ENGINE: &[&str] = &[
    "frametime",
    "runtime",
    "timeOfDay",
    "userProperties",
    "AUDIO_RESOLUTION_16",
    "AUDIO_RESOLUTION_32",
    "AUDIO_RESOLUTION_64",
    "canvasSize",
    "screenResolution",
    "registerAsset",
    "registerAudioBuffers",
    "setTimeout",
    "setInterval",
    "openUserShortcut",
    "animate",
    "isObjectValid",
    "isDesktopDevice",
    "isMobileDevice",
    "isWallpaper",
    "isScreensaver",
    "isRunningInEditor",
    "isPortrait",
    "isLandscape",
    // Written by some authors where `engine.AUDIO_RESOLUTION_…` is cut off.
    "AUDIO_RESOLUTION_",
];
const SCENE: &[&str] = &[
    "getLayer",
    "getLayerByID",
    "getLayerCount",
    "getLayerIndex",
    "enumerateLayers",
    "getInitialLayerConfig",
    "createLayer",
    "duplicateLayer",
    "createModelData",
    "destroyModelData",
    "destroyLayer",
    "sortLayer",
    "getAnimation",
    "getCameraTransforms",
    "setCameraTransforms",
    "getActiveCamera",
    "setActiveCamera",
    "bloom",
    "bloomstrength",
    "bloomthreshold",
    "bloomtint",
    "perspectiveoverridefov",
    "transparentsorting",
    "clearenabled",
    "clearcolor",
    "ambientcolor",
    "skylightcolor",
    "fov",
    "nearz",
    "farz",
    "camerafade",
    "fogdistance",
    "fogdistancecolor",
    "fogdistancestart",
    "fogdistanceend",
    "fogdistancestartdensity",
    "fogdistanceenddensity",
    "fogheight",
    "fogheightcolor",
    "fogheightstart",
    "fogheightend",
    "fogheightstartdensity",
    "fogheightenddensity",
    "camerashake",
    "camerashakespeed",
    "camerashakeamplitude",
    "camerashakeroughness",
    "cameraparallax",
    "cameraparallaxamount",
    "cameraparallaxdelay",
    "cameraparallaxmouseinfluence",
    "gravitydirection",
    "gravitystrength",
    "windenabled",
    "winddirection",
    "windstrength",
];
/// What the swinging bones of puppets feel. Scripts could not change it before `DEPTH_VERSION` of the videos.
const AIR: &[&str] = &["gravitydirection", "gravitystrength", "windenabled", "winddirection", "windstrength"];
/// Whether scripts or animations change the wind or the gravity of the scene.
pub fn changes_air(root: &Value) -> bool {
    let mut scripts = Vec::new();
    crate::support::find_scripts(root, &mut scripts);
    AIR.iter().any(|k| has_scripts(&root["general"][*k]) || has_animations(&root["general"][*k]))
        || scripts.iter().any(|s| {
            let code = without_comments(s);
            AIR.iter().any(|n| code.contains(&format!(".{n}")))
        })
}
/// Whether scripts or animations change the scene's own settings: they sit on a setting of
/// `general`, or a script of a layer names one.
pub fn changes_scene(root: &Value) -> bool {
    let mut scripts = Vec::new();
    crate::support::find_scripts(&root["objects"], &mut scripts);
    // The first names are of layers; the settings follow.
    let settings = &SCENE[SCENE.iter().position(|n| *n == "getAnimation").unwrap_or(0)..];
    has_scripts(&root["general"])
        || has_animations(&root["general"])
        || scripts.iter().any(|s| {
            let code = without_comments(s);
            settings.iter().any(|n| code.contains(&format!("thisScene.{n}")))
        })
}

const INPUT: &[&str] = &["cursorWorldPosition", "cursorScreenPosition", "cursorLeftDown"];
/// Methods Wallpaper Engine has and the prelude does not.
const METHODS: &[&str] = &[
    "transformAttachmentToTexture",
    "setBlendParameter",
    "getBlendParameter",
    "resetBlendParameter",
    "resetBlendParameters",
    "requestTarget",
];
/// The name of a value of `instance` of a particle layer.
fn setting(name: &str) -> Option<crate::particles::Setting> {
    use crate::particles::Setting;
    let point = |prefix: &str| name.strip_prefix(prefix)?.parse().ok().filter(|n| *n < 8);
    match name {
        "lifetime" => Some(Setting::Lifetime),
        "colorn" => Some(Setting::Color),
        "size" => Some(Setting::Size),
        "alpha" => Some(Setting::Alpha),
        "rate" => Some(Setting::Rate),
        _ => point("controlpointangle").map(Setting::Angle).or_else(|| point("controlpoint").map(Setting::Point)),
    }
}

/// What scripts could not do with layers and particles before `LAYERS_VERSION` of the videos.
const LAYER_CALLS: &[&str] = &["emitParticles", "lookAt", "lookAtYaw", "getTransformMatrix", "rotateObjectSpace", "play", "pause", "stop"];
/// Whether scripts of layers call one of `LAYER_CALLS` or use matrices.
pub fn turns_layers(objects: &Value) -> bool {
    let mut scripts = Vec::new();
    crate::support::find_scripts(objects, &mut scripts);
    scripts.iter().any(|s| {
        let code = without_comments(s);
        code.contains("Mat3") || code.contains("Mat4") || LAYER_CALLS.iter().any(|n| code.contains(&format!(".{n}(")))
    })
}

/// Whether an animation in `v` counts from the value itself or leads back to its first key.
pub fn has_new_animations(v: &Value) -> bool {
    match v {
        Value::Object(o) => {
            o.get("animation").is_some_and(|a| a["relative"] == true || a["options"]["wraploop"] == true)
                || o.values().any(has_new_animations)
        }
        Value::Array(a) => a.iter().any(has_new_animations),
        _ => false,
    }
}

/// Whether an animation in `v` goes by a clock of the whole scene or by the time of day, has a speed
/// or tells scripts of events: none of it was done before `DEPTH_VERSION` of the videos.
pub fn has_clocks(v: &Value) -> bool {
    match v {
        Value::Object(o) => {
            let options = &v["options"];
            o.get("globalanimation").is_some_and(|g| !g.is_null())
                || options["mode"] == "timeofday"
                || options["rate"].as_f64().is_some_and(|r| r != 1.0)
                || options["events"].as_array().is_some_and(|e| !e.is_empty())
                || o.values().any(has_clocks)
        }
        Value::Array(a) => a.iter().any(has_clocks),
        _ => false,
    }
}

/// Whether an animation in `v` goes along with another one: each went by a clock of its own before
/// `LINKS_VERSION` of the videos.
pub fn has_links(v: &Value) -> bool {
    match v {
        Value::Object(o) => {
            let options = &v["animation"]["options"];
            options["parent"].is_object() || options["children"].as_array().is_some_and(|c| !c.is_empty()) || o.values().any(has_links)
        }
        Value::Array(a) => a.iter().any(has_links),
        _ => false,
    }
}

/// Whether scripts look for animations by their names on layers, which they found only among the
/// scene's own settings before `DEPTH_VERSION` of the videos.
pub fn finds_animations(root: &Value) -> bool {
    let mut scripts = Vec::new();
    crate::support::find_scripts(root, &mut scripts);
    scripts.iter().any(|s| {
        let code = without_comments(s);
        ["thisScene", "thisLayer", ")"].iter().any(|of| code.contains(&format!("{of}.getAnimation(")))
    })
}

/// Whether something in `v` changes with the time of day, which no video can show.
pub fn follows_the_day(v: &Value) -> bool {
    match v {
        Value::Object(o) => v["options"]["mode"] == "timeofday" || o.values().any(follows_the_day),
        Value::Array(a) => a.iter().any(follows_the_day),
        _ => false,
    }
}

/// What scripts could not do before `CALLS_VERSION` of the videos. New layers took no vectors.
const NEW_CALLS: &[&str] = &[
    "engine.animate",
    "isObjectValid(",
    "duplicateLayer(",
    "createLayer(",
    "createModelData(",
    "lookAtSmooth(",
    "lookAtYawSmooth(",
    "setMaterialProperty(",
];

/// What scripts could not do before `SPATIAL_VERSION` of the videos.
const ADDED_CALLS: &[&str] = &[
    "addEndedCallback(",
    "applyGeneralSettings",
    "executeMaterialFunction(",
    "angleBetween(",
    ".clamp(",
    ".fract(",
    ".mod(",
    ".project(",
    ".refract(",
    "toSpherical(",
    "fromSpherical(",
    "autosort",
];

/// Whether a script of the scene calls one of `ADDED_CALLS`.
pub fn has_added_calls(root: &Value) -> bool {
    let mut scripts = Vec::new();
    for part in ["objects", "general"] {
        crate::support::find_scripts(&root[part], &mut scripts);
    }
    scripts.iter().any(|s| {
        let code = without_comments(s);
        ADDED_CALLS.iter().any(|n| code.contains(n))
    })
}

/// What scripts could not do with materials and the order of things before `MATERIALS_VERSION` of the videos.
const LOOKS: &[&str] = &["blending", "colorwrite", "sortorder", "transparentsorting", "perspectiveoverridefov", "clearenabled"];
/// Whether scripts change how materials are drawn, or in what order.
pub fn changes_materials(root: &Value) -> bool {
    let mut scripts = Vec::new();
    for part in ["objects", "general"] {
        crate::support::find_scripts(&root[part], &mut scripts);
    }
    scripts.iter().any(|s| {
        let code = without_comments(s);
        LOOKS.iter().any(|n| code.contains(n))
    })
}

/// Whether scripts ask for bones or their animations, or sit on those, or layers that scripts may look at are fixed to bones.
pub fn moves_bones(root: &Value) -> bool {
    let objects = || root["objects"].as_array().into_iter().flatten();
    asks(root, &["Bone", "AnimationLayer", "playSingleAnimation", "animationEvent", "ttachment", "BlendShape"])
        || objects().any(|o| has_scripts(&o["animationlayers"]) || has_animations(&o["animationlayers"]))
        || objects().any(is_hung) && has_scripts(&root["objects"])
}

/// Whether scripts ask for blend shapes.
pub fn weighs_shapes(root: &Value) -> bool {
    asks(root, &["BlendShape"])
}

/// Whether scripts ask where bones are in every picture, or layers are fixed to some.
pub fn sees_bones(root: &Value) -> bool {
    asks(root, &["Bone", "ttachment", "BlendShape"]) || root["objects"].as_array().into_iter().flatten().any(is_hung)
}

/// Whether an object is fixed to a bone of its parent.
pub fn is_hung(object: &Value) -> bool {
    let hook = crate::we::plain(&object["attachment"]);
    !hook.is_null() && hook != "" && !object["parent"].is_null()
}

/// Whether one of these words is in the scripts of a scene.
fn asks(root: &Value, words: &[&str]) -> bool {
    let mut scripts = Vec::new();
    for part in ["objects", "general"] {
        crate::support::find_scripts(&root[part], &mut scripts);
    }
    scripts.iter().any(|s| {
        let code = without_comments(s);
        words.iter().any(|w| code.contains(w))
    })
}

pub fn has_new_calls(root: &Value) -> bool {
    if asks(root, &["Bone", "AnimationLayer", "playSingleAnimation"]) {
        return true;
    }
    let mut scripts = Vec::new();
    crate::support::find_scripts(root, &mut scripts);
    scripts.iter().any(|s| {
        let code = without_comments(s);
        NEW_CALLS.iter().any(|n| code.contains(n))
    })
}

/// Whether scripts may say how deep a layer lies, or use files that came with them from the Workshop, which failed
/// before `NEARNESS_VERSION` of the videos.
pub fn has_calls_of_40(root: &Value) -> bool {
    asks(root, &["parallaxDepth"]) || asks(root, &["__workshopId"]) && asks(root, &["createLayer(", "registerAsset("])
}

/// Whether an object of a scene is a camera.
pub fn is_camera(object: &Value) -> bool {
    !object["camera"].is_null()
}

pub fn has_cameras(objects: &Value) -> bool {
    objects.as_array().into_iter().flatten().any(is_camera)
}

/// Whether a scene has cameras that are layers, or a flat one may be zoomed: left out before `LATER_VERSION` of the videos.
pub fn looks_through_cameras(root: &Value) -> bool {
    let mut scripts = Vec::new();
    crate::support::find_scripts(root, &mut scripts);
    has_cameras(&root["objects"])
        || zoom_of(&root["general"]) != 1.0
        || scripts.iter().any(|s| {
            let code = without_comments(s);
            code.contains("setCameraTransforms") || code.contains("createLayer(") && code.contains("camera")
        })
}

/// The zoom of a flat scene's own camera.
pub fn zoom_of(general: &Value) -> f32 {
    let zoom = crate::we::vec3(&general["zoom"], [1.0; 3])[0];
    if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        1.0
    }
}

/// Whether scripts of layers run their GIFs.
pub fn runs_gifs(objects: &Value) -> bool {
    let mut scripts = Vec::new();
    crate::support::find_scripts(objects, &mut scripts);
    scripts.iter().any(|s| without_comments(s).contains("getTextureAnimation"))
}

/// `thisScene.x` for what a script of the scene gives the scene itself: others read it there.
pub fn given_by_scripts(root: &Value) -> Vec<String> {
    let mut scripts = Vec::new();
    for part in ["objects", "general"] {
        crate::support::find_scripts(&root[part], &mut scripts);
    }
    let mut out = Vec::new();
    for script in scripts {
        let code = without_comments(script);
        for (at, mark) in code.match_indices("thisScene.") {
            let rest = &code[at + mark.len()..];
            let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            let after = rest[name.len()..].trim_start();
            if !name.is_empty() && after.starts_with('=') && !after.starts_with("==") {
                out.push(format!("thisScene.{name}"));
            }
        }
    }
    out
}

/// Whether the script has a variable of its own by this name, which is not the one of Wallpaper Engine.
fn has_own(code: &str, name: &str) -> bool {
    let ends = |after: &str| !after.starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '$');
    ["const ", "let ", "var ", "("]
        .iter()
        .any(|before| code.match_indices(&format!("{before}{name}")).any(|(at, found)| ends(&code[at + found.len()..])))
        && !code.contains(&format!("({name}."))
}

/// What a script calls that WallKiln does not have.
pub fn missing(script: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut note = |name: String| {
        if !out.contains(&name) {
            out.push(name);
        }
    };
    let code = without_comments(script);
    for (object, known) in [("engine", ENGINE), ("thisScene", SCENE), ("input", INPUT)] {
        if object == "input" && has_own(&code, object) {
            continue;
        }
        for (at, _) in code.match_indices(&format!("{object}.")) {
            // Not the tail of a longer name such as `myengine.`.
            let part_of_name = |c: char| c.is_alphanumeric() || c == '_' || c == '$' || c == '.';
            if code[..at].chars().next_back().is_some_and(part_of_name) {
                continue;
            }
            let name: String = code[at + object.len() + 1..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            if !name.is_empty() && !known.contains(&name.as_str()) {
                note(format!("{object}.{name}"));
            }
        }
    }
    for m in METHODS {
        if code.contains(&format!(".{m}(")) {
            note((*m).to_owned());
        }
    }
    out
}

/// The code without its comments; texts are kept.
fn without_comments(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut chars = code.chars().peekable();
    let mut quote = None;
    while let Some(c) = chars.next() {
        match (quote, c, chars.peek()) {
            (Some(_), '\\', _) => {
                out.push(c);
                out.extend(chars.next());
                continue;
            }
            (Some(q), _, _) if c == q => quote = None,
            (None, '"' | '\'' | '`', _) => quote = Some(c),
            (None, '/', Some('/')) => {
                while chars.next_if(|&n| n != '\n').is_some() {}
                continue;
            }
            (None, '/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for n in chars.by_ref() {
                    if last == '*' && n == '/' {
                        break;
                    }
                    last = n;
                }
                out.push(' ');
                continue;
            }
            _ => {}
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(objects: Value) -> Value {
        json!({"objects": objects, "settings": {"mode": "2", "tint": "1 0 0"}, "canvas": [100.0, 50.0], "sizes": {"models/coin.json": [8.0, 8.0]}})
    }

    fn at(time: f32) -> Input {
        Input { dt: 0.5, time, ..Input::default() }
    }

    #[test]
    fn a_script_moves_its_layer_and_reads_only_copies() {
        let script = "'use strict';\nexport function update(value) { let o = thisLayer.origin; o.x = 99; value.x += engine.frametime * 10; return value; }";
        let (s, first) = Scripts::start(&host(json!([{"id": 1, "name": "a", "origin": {"script": script, "value": "1 2 3"}}]))).unwrap();
        assert!(first.is_empty(), "{first:?}");
        assert_eq!(s.frame(&at(0.0)), vec![Change::Layer(1, "origin".into(), json!([6, 2, 3]))]);
    }

    #[test]
    fn angles_are_degrees_for_scripts_and_radians_for_the_scene() {
        let script = "export function update(v) { return new Vec3(0, 0, v.z + 90); }";
        let (s, _) = Scripts::start(&host(json!([{"id": 1, "angles": {"script": script, "value": "0 0 0"}}]))).unwrap();
        let out = s.frame(&at(0.0));
        let [Change::Layer(1, _, v)] = &out[..] else { panic!("{out:?}") };
        assert!((v[2].as_f64().unwrap() - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    }

    #[test]
    fn settings_reach_shader_values_and_modules_can_be_imported() {
        let set = "export function applyUserProperties(p) { if (p.hasOwnProperty('mode')) thisObject.colormode = parseInt(p.mode); }";
        let hue =
            "'use strict';import*as WEColor from'WEColor';export function update(v) { return WEColor.hsv2rgb({x: 1 / 3, y: 1, z: 1}); }";
        let objects = json!([{"id": 4, "effects": [{"passes": [{"constantshadervalues": {
            "colormode": {"script": set, "value": 0}, "color": {"script": hue, "value": "1 0 0"}}}]}]}]);
        let (s, first) = Scripts::start(&host(objects)).unwrap();
        assert_eq!(first, vec![Change::Value(4, 0, 0, "colormode".into(), vec![2.0])]);
        assert_eq!(s.frame(&at(0.0)), vec![Change::Value(4, 0, 0, "color".into(), vec![0.0, 1.0, 0.0])]);
    }

    #[test]
    fn scripts_and_animations_change_the_settings_of_the_scene() {
        let follow = "export function applyUserProperties(p) { if (p.hasOwnProperty('glow')) thisObject.bloomstrength = p.glow * 0.5; }";
        let keys = json!([{"frame": 0, "value": 0.0}, {"frame": 10, "value": 1.0}]);
        let layer = "export function update() { thisScene.clearcolor = new Vec3(1, 0, 0); const c = thisScene.getCameraTransforms();
            c.eye.x += 1; thisScene.setCameraTransforms({eye: c.eye}); thisScene.fov = 'wide'; }";
        let mut h = host(json!([{"id": 1, "visible": {"script": layer, "value": true}}]));
        h["settings"] = json!({"glow": 3.0});
        h["camera"] = json!({"eye": "1 2 3", "center": "0 0 0", "up": "0 1 0"});
        h["general"] = json!({"bloom": true, "bloomstrength": {"script": follow, "value": 1.12}, "clearcolor": "0 0 0",
            "bloomthreshold": {"animation": {"c0": keys, "options": {"fps": 10, "length": 10}}, "value": 0.65}});
        assert!(changes_scene(&h));
        let (s, first) = Scripts::start(&h).unwrap();
        assert_eq!(first, vec![Change::Scene("bloomstrength".into(), json!(1.5))]);
        let out = s.frame(&at(0.0));
        assert!(matches!(&out[0], Change::Scene(n, v) if n == "bloomthreshold" && (v.as_f64().unwrap() - 0.5).abs() < 1e-3), "{out:?}");
        assert_eq!(out[1], Change::Scene("clearcolor".into(), json!([1, 0, 0])));
        assert_eq!(out[2], Change::Camera([2.0, 2.0, 3.0], [0.0; 3], [0.0, 1.0, 0.0], 1.0));
        assert_eq!(out.len(), 3);
        // Nothing is told twice, and a plain scene is left alone.
        assert!(!s.frame(&at(0.5)).iter().any(|c| matches!(c, Change::Scene(n, _) if n == "clearcolor")));
        assert!(!changes_scene(&host(json!([{"id": 1, "origin": "1 2 3"}]))));
    }

    /// A camera with two paths of a second each, and a text that keeps what its script heard.
    fn camera_scene(camera: Value, script: &str) -> Value {
        let key = |frame: i32, value: f32| json!({"frame": frame, "value": value});
        let heard = format!(
            "const t = thisScene.getLayer('says'); let said = ''; const say = (x) => {{ said += x + ';'; t.text = said; }};
            export function cameraEvent(e, value) {{ say(e.type + (e.path ? ' ' + e.path + e.pathid : '')); return value; }} {script}"
        );
        let mut object = json!({"id": 1, "name": "cam", "camera": "perspective", "origin": "0 0 5",
            "visible": {"script": heard, "value": true}, "paths": [
                {"id": 7, "options": {"name": "a", "fps": 10, "length": 10}, "fov": [key(0, 40.0)],
                    "eye": {"c0": [key(0, 0.0), key(10, 10.0)], "c1": [key(0, 1.0)], "c2": [key(0, 2.0)]}},
                {"id": 8, "name": "b", "duration": 1, "transforms": [
                    {"timestamp": 0, "eye": "100 0 0", "center": "100 0 -9", "up": "0 1 0"},
                    {"timestamp": 1, "eye": "200 0 0", "center": "200 0 -9", "up": "0 1 0"}]}]});
        object.as_object_mut().unwrap().extend(camera.as_object().unwrap().clone());
        let mut h = host(json!([{"id": 2, "name": "says", "text": ""}, object]));
        h["fade"] = json!(0.5);
        h
    }

    /// What was heard last, and where the camera is.
    fn heard(out: &[Change]) -> (Option<String>, Option<Shot>) {
        let text = out.iter().rev().find_map(|c| match c {
            Change::Layer(2, _, v) => v.as_str().map(str::to_owned),
            _ => None,
        });
        // Curves are met closely, not exactly.
        let near = |v: [f32; 3]| v.map(|n| (n * 1000.0).round() / 1000.0);
        let shot = out.iter().rev().find_map(|c| if let Change::Shot(s) = c { s.clone() } else { None });
        (text, shot.map(|s| Shot { eye: near(s.eye), center: near(s.center), ..s }))
    }

    #[test]
    fn a_camera_goes_along_its_paths_and_tells_its_script() {
        let h = camera_scene(json!({"repeatsequence": false, "disableaftercompletion": true}), "");
        let (s, first) = Scripts::start(&h).unwrap();
        let (said, shot) = heard(&first);
        assert_eq!(said.unwrap(), "pathstarted a7;cameraactivated;");
        // It looks along -z, and its path says nothing of the way up.
        let shot = shot.unwrap();
        assert_eq!((shot.eye, shot.center, shot.up, shot.fov), ([0.0, 1.0, 2.0], [0.0, 1.0, 1.0], [0.0, 1.0, 0.0], 40.0));
        let shot = heard(&s.frame(&at(0.5))).1.unwrap();
        assert!((shot.eye[0] - 5.0).abs() < 1e-3, "{shot:?}");
        let (said, shot) = heard(&s.frame(&at(1.0)));
        assert!(said.unwrap().ends_with("pathcompleted a7;pathstarted b8;"));
        assert_eq!((shot.clone().unwrap().eye[0], shot.unwrap().fov), (100.0, 50.0));
        s.frame(&at(1.5));
        let last = s.frame(&at(2.0));
        assert!(heard(&last).0.unwrap().ends_with("pathcompleted b8;allpathscompleted;cameradeactivated;"), "{last:?}");
        assert!(last.contains(&Change::Layer(1, "visible".into(), json!(false))) && last.contains(&Change::Shot(None)), "{last:?}");
        assert!(s.frame(&at(2.5)).is_empty());
    }

    #[test]
    fn cameras_start_over_and_take_orders() {
        let (s, _) = Scripts::start(&camera_scene(json!({"queuemode": "sequential"}), "")).unwrap();
        let eyes: Vec<f32> = (1..=5).map(|i| heard(&s.frame(&at(i as f32 / 2.0))).1.unwrap().eye[0]).collect();
        assert!(eyes.iter().zip([5.0, 100.0, 150.0, 0.0, 5.0]).all(|(a, b)| (a - b).abs() < 1e-2), "{eyes:?}");
        // What it was told from a script, and what a script gets to know.
        let orders = "export function update() { const c = thisLayer, t = engine.runtime;
            if (t === 1) say([c.getPathCount(), c.queuePath('a'), c.queuePath('none'), c.playPath({id: '8'}), c.getPath(5), c.getCurrentPath().name].join());
            if (t === 2) { const p = c.getCurrentPath(); p.pause(); p.setFrame(15); say([p.name, p.isPlaying(), p.fps, p.frameCount, p.duration, p.getFrame()].join()); }
            if (t === 3) c.skipPath();
            if (t === 4) c.restartSequence(); }";
        let (s, _) = Scripts::start(&camera_scene(json!({}), orders)).unwrap();
        let (said, shot) = heard(&s.frame(&at(1.0)));
        assert!(said.unwrap().ends_with("2,true,false,true,,a;pathstarted b8;"));
        assert_eq!(shot.unwrap().eye[0], 100.0);
        let (said, shot) = heard(&s.frame(&at(2.0)));
        assert!(said.unwrap().ends_with("b,false,30,30,1,15;"));
        assert!((shot.unwrap().eye[0] - 150.0).abs() < 1e-2);
        assert!(heard(&s.frame(&at(3.0))).0.unwrap().ends_with("pathstarted a7;"));
        assert!(s.frame(&at(3.5)).iter().any(|c| matches!(c, Change::Shot(Some(s)) if (s.eye[0] - 5.0).abs() < 1e-2)));
        assert!(heard(&s.frame(&at(4.0))).0.unwrap().ends_with("pathstarted a7;"));
    }

    #[test]
    fn a_script_of_the_end_may_start_a_camera_again() {
        let again = "export function update() {} let once = false;
            const old = cameraEvent; cameraEvent = (e, v) => { old(e, v); if (e.type === CameraEvent.TYPE_ALL_PATHS_COMPLETED && !once) { once = true; thisLayer.restartSequence(); } };";
        let h = camera_scene(json!({"repeatsequence": false, "disableaftercompletion": true}), again);
        let (s, _) = Scripts::start(&h).unwrap();
        let all: Vec<_> = (1..=4).map(|i| heard(&s.frame(&at(i as f32 / 2.0)))).collect();
        assert!(all[3].0.as_ref().unwrap().ends_with("allpathscompleted;pathstarted a7;"), "{all:?}");
        assert_eq!(all[3].1.as_ref().unwrap().eye[0], 0.0);
    }

    #[test]
    fn the_picture_fades_between_the_paths_of_a_camera() {
        let mut h = camera_scene(json!({}), "");
        h["general"] = json!({"camerafade": true});
        let (s, first) = Scripts::start(&h).unwrap();
        let step = |time: f32| heard(&s.frame(&Input { dt: 0.25, time, ..Input::default() })).1.unwrap().covered;
        assert_eq!(heard(&first).1.unwrap().covered, 0.0);
        let covered: Vec<f32> = (1..=6).map(|i| step(i as f32 / 4.0)).collect();
        assert!(covered.iter().zip([0.0, 0.0, 0.5, 1.0, 0.5, 0.0]).all(|(a, b)| (a - b).abs() < 1e-3), "{covered:?}");
    }

    #[test]
    fn one_of_several_cameras_is_used() {
        let script = "export function update() { const s = thisScene, t = engine.runtime, name = () => s.getActiveCamera()?.name;
            if (t === 1) thisLayer.text = [name(), s.setActiveCamera('left'), name(), s.setActiveCamera('off'), s.setActiveCamera('says')].join();
            if (t === 2) { thisLayer.text = name(); s.setActiveCamera(null); }
            if (t === 3) { s.getLayer('left').visible = s.getLayer('right').visible = false; }
            if (t === 4) { thisLayer.text = String(s.getActiveCamera()); s.createLayer({camera: 'x', origin: new Vec3(3, 0, 0), zoom: 2}); } }";
        let objects = json!([{"id": 2, "name": "says", "text": {"script": script, "value": ""}},
            {"id": 3, "name": "left", "camera": "a", "origin": "1 0 0"}, {"id": 4, "name": "right", "camera": "a", "origin": "2 0 0", "angles": "0 0 0.5"},
            {"id": 5, "name": "off", "camera": "a", "visible": false}]);
        let mut h = host(objects);
        h["flat"] = json!(true);
        assert!(has_cameras(&h["objects"]) && looks_through_cameras(&h));
        assert!(!looks_through_cameras(&host(json!([{"id": 1, "image": "a.json"}]))));
        assert!(missing(script).is_empty());
        let (s, first) = Scripts::start(&h).unwrap();
        let x = |out: &[Change]| heard(out).1.map(|s| s.eye[0]);
        assert_eq!(x(&first), Some(2.0));
        let out = s.frame(&at(1.0));
        assert_eq!((heard(&out).0.unwrap().as_str(), x(&out)), ("right,true,right,false,false", Some(1.0)));
        let out = s.frame(&at(2.0));
        assert_eq!((heard(&out).0.unwrap().as_str(), x(&out)), ("left", Some(2.0)));
        assert!(s.frame(&at(3.0)).contains(&Change::Shot(None)));
        let out = s.frame(&at(4.0));
        assert_eq!((heard(&out).0.unwrap().as_str(), heard(&out).1.unwrap().zoom), ("null", 2.0));
    }

    #[test]
    fn the_mouse_is_where_the_camera_sees_it() {
        let script = "export function update() { const p = input.cursorWorldPosition, s = input.cursorScreenPosition; thisLayer.text = [p.x, p.y, s.x, s.y].map(Math.round).join(); }";
        let mut h = host(json!([{"id": 2, "text": {"script": script, "value": ""}},
            {"id": 3, "camera": "a", "origin": "10 0 0", "zoom": 2, "angles": "0 0 1.5707963"}]));
        h["flat"] = json!(true);
        let (s, _) = Scripts::start(&h).unwrap();
        // 20 to the right of the middle: with this turn that is 10 up in the scene.
        let out = s.frame(&Input { mouse: Some([70.0, 25.0]), ..at(1.0) });
        assert_eq!(heard(&out).0.unwrap(), "60,35,70,25");
    }

    #[test]
    fn matrices_turn_and_place_layers() {
        // Every line that is not true is told.
        let checks = r#"
            const near = (a, b) => a.toArray().every((x, i) => Math.abs(x - b.toArray()[i]) < 1e-4);
            const say = (name, ok) => { if (!ok) thisLayer.text = thisLayer.text + name + ";"; };
            export function init() {
                const m = Mat4.compose(new Vec3(1, 2, 3), new Vec3(10, 20, 30), new Vec3(2, 3, 4)), d = m.decompose();
                say("place", near(d.translation, new Vec3(1, 2, 3)));
                say("turn", near(d.rotation, new Vec3(10, 20, 30)));
                say("scale", near(d.scale, new Vec3(2, 3, 4)));
                say("inverse", m.multiply(m.inverse()).equals(Mat4.identity()));
                say("determinant", Math.abs(m.determinant() - 24) < 1e-6);
                say("text", new Mat4(m.toString()).equals(m));
                say("axis", near(Mat4.fromRotation(90, new Vec3(0, 0, 2)).transformPoint(new Vec3(1, 0, 0)), new Vec3(0, 1, 0)));
                say("view", near(Mat4.lookAt(new Vec3(0, 0, 5), new Vec3(0, 0, 0), new Vec3(0, 1, 0)).transformPoint(new Vec3(1, 0, 0)), new Vec3(1, 0, -5)));
                say("flat", near(Mat3.compose(new Vec2(5, 6), 90, 2).transformPoint(new Vec2(1, 0)), new Vec2(5, 8)));
                say("angle", Math.abs(Mat3.fromRotation(100).angle() + 170) < 1e-6);
                const child = thisScene.getLayer("child"), target = new Vec3(10, 20, 30);
                say("world", near(child.getTransformMatrix().translation(), new Vec3(0, 7, 0)));
                child.lookAt(target);
                const w = child.getTransformMatrix();
                say("look", near(w.forward().normalize(), target.subtract(w.translation()).normalize()));
                child.lookAtYaw(target);
                say("yaw", Math.abs(child.getTransformMatrix().forward().y) < 1e-6);
                const before = child.angles;
                child.lookAt(w.translation());
                say("itself", near(before, child.angles));
                child.angles = new Vec3(0, 0, 90);
                child.rotateObjectSpace(new Vec3(0, 0, Math.PI / 2));
                say("own axes", Math.abs(Math.abs(child.angles.z) - 180) < 1e-4);
            }"#;
        let h = host(json!([
            {"id": 1, "text": {"script": checks, "value": ""}},
            {"id": 2, "origin": "0 5 0", "angles": "0 0 1.5707963", "scale": "2 2 2"},
            {"id": 3, "name": "child", "parent": 2, "origin": "1 0 0"}
        ]));
        let (_, out) = Scripts::start(&h).unwrap();
        assert!(!out.iter().any(|c| matches!(c, Change::Layer(1, ..))), "{out:?}");
        assert!(out.iter().any(|c| matches!(c, Change::Layer(3, n, _) if n == "angles")), "{out:?}");
        assert!(turns_layers(&h["objects"]));
    }

    #[test]
    fn scripts_run_particle_systems() {
        use crate::particles::{Order, Setting};
        let script = "export function init() { const p = thisScene.getLayer('p'); p.emitParticles(); p.emitParticles(20.7); p.pause();
            thisLayer.text = String(p.isPlaying()); p.stop(); p.play(); thisLayer.emitParticles(5); thisScene.getLayer('s').stop();
            p.instance.lifetime = 2; p.instance.controlpoint3 = new Vec3(p.instance.lifetime, 4, 5); }";
        let (_, out) = Scripts::start(&host(json!([{"id": 1, "text": {"script": script, "value": ""}},
            {"id": 2, "name": "p", "particle": "particles/a.json"}, {"id": 3, "name": "s", "sound": ["a.mp3"]}])))
        .unwrap();
        let p = |o| Change::Particles(2, o);
        let told = Change::Layer(1, "text".into(), json!("false"));
        assert_eq!(
            out,
            [
                p(Order::Emit(1)),
                p(Order::Emit(20)),
                p(Order::Pause),
                told,
                p(Order::Stop),
                p(Order::Play),
                Change::Sound(3, "stop".into()),
                p(Order::Set(Setting::Lifetime, [2.0; 3])),
                p(Order::Set(Setting::Point(3), [2.0, 4.0, 5.0]))
            ]
        );
    }

    #[test]
    fn scripts_run_the_gif_of_a_layer() {
        let script = "const g = thisLayer.getTextureAnimation();
            export function update() { const t = engine.runtime;
                if (t === 2) g.pause(); if (t === 4) g.setFrame(2); if (t === 5) { g.rate = -1; g.play(); }
                if (t === 7) g.stop(); if (t === 8) g.join();
                thisScene.getLayer('says').text = [g.getFrame(), g.frameCount, g.duration, g.isPlaying()].join(' '); }";
        let mut h = host(json!([{"id": 1, "visible": {"script": script, "value": true}}, {"id": 2, "name": "says", "text": "x"}]));
        // Shown for 1, 1 and 2 seconds.
        h["gifs"] = json!({"1": [1.0, 2.0, 4.0]});
        let (s, _) = Scripts::start(&h).unwrap();
        let at = |time: f32| {
            let mut shown = None;
            let mut text = String::new();
            for c in s.frame(&Input { dt: 1.0, time, ..Default::default() }) {
                match c {
                    Change::Gif(1, n) => shown = Some(n),
                    Change::Layer(2, _, v) => text = v.as_str().unwrap_or_default().to_owned(),
                    other => panic!("{other:?}"),
                }
            }
            (shown, text)
        };
        let says = |t: &str| t.to_owned();
        // With the time of the scene nothing is told.
        assert_eq!(at(1.0), (None, says("1 3 4 true")));
        assert_eq!(at(2.0), (Some(Some(2)), says("2 3 4 false")));
        assert_eq!(at(3.0), (None, says("")));
        assert_eq!(at(4.0), (None, says("")));
        assert_eq!(at(5.0), (None, says("2 3 4 true")));
        // Backwards from 2 seconds.
        assert_eq!(at(6.0), (Some(Some(1)), says("1 3 4 true")));
        assert_eq!(at(7.0), (Some(Some(0)), says("0 3 4 false")));
        assert_eq!(at(8.0), (Some(None), says("0 3 4 true")));
        assert!(missing(script).is_empty() && runs_gifs(&h["objects"]));
    }

    /// The sound bars of 2412448157 are layers that do not move with the mouse.
    #[test]
    fn scripts_set_how_deep_a_layer_lies() {
        let script =
            "export function init() { thisLayer.parallaxDepth = new Vec2(0.5, 0.25); thisLayer.parallaxDepth = new Vec2(0.5, 0.25);
                thisLayer.parallaxDepth = 'deep'; thisLayer.parallaxDepth = undefined; }
            export function update() { thisLayer.text = String(thisLayer.parallaxDepth); thisLayer.parallaxDepth = 0; }";
        let object = json!({"id": 1, "parallaxDepth": "1 1", "text": {"script": script, "value": ""}});
        let (s, first) = Scripts::start(&host(json!([object]))).unwrap();
        assert_eq!(first, [Change::Layer(1, "parallaxDepth".into(), json!([0.5, 0.25]))]);
        let out = s.frame(&at(0.0));
        assert!(out.contains(&Change::Layer(1, "text".into(), json!("0.5 0.25"))), "{out:?}");
        assert!(out.contains(&Change::Layer(1, "parallaxDepth".into(), json!([0, 0]))), "{out:?}");
        assert!(has_calls_of_40(&json!({"objects": [object]})) && !has_calls_of_40(&json!({"objects": [{"parallaxDepth": "1 1"}]})));
    }

    #[test]
    fn scripts_play_the_video_of_a_layer() {
        let script = "const f = thisScene.getLayer('film').getVideoTexture(); let ends = 0;
            export function init() { f.addEndedCallback(() => { ends++; }); f.loop = false; f.rate = 2;
                if (thisLayer.getVideoTexture()) thisLayer.text = 'no'; }
            export function update() { thisLayer.text = [f.getCurrentTime(), f.duration, f.isPlaying(), ends].join(' ');
                if (engine.runtime === 3) f.setCurrentTime(1); if (engine.runtime === 4) f.play(); if (engine.runtime === 5) f.stop(); }";
        let mut h = host(json!([{"id": 1, "text": {"script": script, "value": ""}}, {"id": 2, "name": "film"}]));
        h["films"] = json!({"2": 4.0});
        let film =
            |to: Option<f64>, rate: f64, playing: bool, looped: bool| Change::Film(2, crate::film::Order { to, rate, playing, looped });
        let says = |t: &str| Change::Layer(1, "text".into(), json!(t));
        let (s, first) = Scripts::start(&h).unwrap();
        assert_eq!(first, [film(None, 1.0, true, false), film(None, 2.0, true, false)]);
        let at = |time: f32| Input { dt: 1.0, time, ..Default::default() };
        assert_eq!(s.frame(&at(1.0)), [says("2 4 true 0")]);
        // At its end it stops, and says so once.
        assert_eq!(s.frame(&at(2.0)), [says("4 4 false 1")]);
        assert_eq!(s.frame(&at(3.0)), [film(Some(1.0), 2.0, false, false)]);
        assert_eq!(s.frame(&at(4.0)), [says("1 4 false 1"), film(None, 2.0, true, false)]);
        assert_eq!(s.frame(&at(5.0)), [says("3 4 true 1"), film(Some(0.0), 2.0, false, false)]);
        assert!(missing(script).is_empty());
    }

    #[test]
    fn points_of_a_path_move() {
        let keys = |a: f32, b: f32| json!([{"frame": 0, "value": a}, {"frame": 10, "value": b}]);
        let options = json!({"fps": 10, "length": 20, "mode": "loop", "wraploop": true});
        let mut moving = json!({"c0": keys(0.0, 40.0), "c1": keys(0.0, 0.0), "c2": keys(0.0, 0.0), "options": options, "relative": true});
        let points = json!([
            {"id": 1, "mode": 1, "position": {"animation": moving, "value": "10 20 0"}, "outgoing": "5 0 0"},
            {"id": 2, "mode": 0, "position": {"script": "export function update(v) { v.y += 1; return v; }", "value": "100 0 0"}}
        ]);
        let objects = json!([{"id": 1, "path": {"closed": false, "points": points}}]);
        assert!(has_new_animations(&objects));
        let (s, _) = Scripts::start(&host(objects)).unwrap();
        // One change for the whole path. What did not move is as the scene says.
        let points_at = |t: f32| match &s.frame(&Input { dt: 0.1, ..at(t) })[..] {
            [Change::Layer(1, name, path)] if name == "path" => path["points"].clone(),
            other => panic!("{other:?}"),
        };
        let x = |p: &Value| crate::we::vec3(&p["position"], [0.0; 3]);
        points_at(0.0);
        let all: Vec<Value> = (1..=20).map(|i| points_at(i as f32 / 10.0)).collect();
        assert_eq!(all[0][0]["outgoing"], "5 0 0");
        assert!(all[0][1]["incoming"].is_null());
        // From its own place to 40 beside it, and back by the end of the loop.
        let most = all.iter().map(|p| x(&p[0])[0]).fold(0.0, f32::max);
        assert!((most - 50.0).abs() < 0.1, "{most}");
        assert!(all.windows(2).all(|w| (x(&w[1][0])[0] - x(&w[0][0])[0]).abs() < 10.0), "{all:?}");
        assert!(all.iter().all(|p| x(&p[0])[1] == 20.0));
        assert!(x(&all[19][1])[1] > x(&all[0][1])[1]);
        // Neither is new without the two words.
        moving["relative"] = json!(false);
        moving["options"]["wraploop"] = json!(false);
        assert!(!has_new_animations(&json!({"origin": {"animation": moving, "value": "0 0 0"}})));
    }

    #[test]
    fn one_broken_script_does_not_stop_the_others() {
        let objects = json!([
            {"id": 1, "alpha": {"script": "this is not code", "value": 1}},
            {"id": 2, "alpha": {"script": "export function update(v) { return nothing.at.all; }", "value": 1}},
            {"id": 3, "alpha": {"script": "export function update(v) { return 0.5; }", "value": 1}}
        ]);
        let (s, _) = Scripts::start(&host(objects)).unwrap();
        assert_eq!(s.frame(&at(0.0)), vec![Change::Layer(3, "alpha".into(), json!(0.5))]);
    }

    #[test]
    fn scripts_reach_bones_and_their_animations() {
        use crate::skeleton::{Order, Play};
        let script = "let a; export function init() { a = thisLayer.getAnimationLayer('Idle'); thisLayer.playSingleAnimation('Jump', {blend: 0.5}); }
            export function update() {
                if (engine.runtime === 1) { a.rate = 2; a.setFrame(3); }
                if (engine.runtime === 2) {
                    thisLayer.text = [thisLayer.getAnimationLayerCount(), a.getFrame(), thisLayer.getBoneCount(), thisLayer.getBoneIndex('hand'),
                        thisLayer.getBoneParentIndex('hand'), thisLayer.getBoneTransform('hand').translation()].join(' ');
                    thisLayer.setLocalBoneOrigin('hand', new Vec3(1, 2, 0));
                    thisLayer.applyBonePhysicsImpulse(1, new Vec3(3, 4, 0), new Vec3(0, 0, 180));
                }
            }";
        let plays = json!([{"animation": 7, "name": "Idle", "rate": 1.0, "visible": true}]);
        let mut host = host(json!([{"id": 1, "image": "models/a.json", "origin": "100 0 0", "animationlayers": plays,
            "visible": {"script": script, "value": true}}]));
        let still = |x: f32| crate::model::translate(x, 0.0, 0.0);
        host["puppets"] = json!({"models/a.json": {"bones": [["", -1, still(0.0)], ["hand", 0, still(10.0)]], "animations": [
            {"id": 7, "name": "Wave", "mode": "loop", "fps": 10.0, "frames": 20}, {"id": 8, "name": "Jump", "mode": "loop", "fps": 10.0, "frames": 5}]}});
        let (s, first) = Scripts::start(&host).unwrap();
        assert!(s.bones);
        let layer = |animation, blend, rate, from| json!({"animation": animation, "blend": blend, "rate": rate, "from": from});
        let told = |layers: Value| Change::Bones(1, Order::Plays(Play::all(&json!({"animationlayers": layers}))));
        assert_eq!(first, vec![told(json!([layer(7, 1.0, 1.0, 0.0), layer(8, 0.5, 1.0, 0.0)]))]);
        // The jump is over after half a second.
        assert_eq!(s.frame(&at(0.5)), vec![told(json!([layer(7, 1.0, 1.0, 0.0)]))]);
        assert_eq!(s.frame(&at(1.0)), vec![told(json!([layer(7, 1.0, 2.0, -1.7)]))]);
        let out = s.frame_with(&Input { dt: 1.0, ..at(2.0) }, json!({"1": [still(0.0), still(20.0)]}), Value::Null);
        let text = Change::Layer(1, "text".into(), json!("1 3 2 1 0 120 0 0"));
        let force = Change::Bones(1, Order::Force(vec![(1, crate::model::translate(1.0, 2.0, 0.0))]));
        assert_eq!(out, vec![text, Change::Bones(1, Order::Push(Some(1), [3.0, 4.0, 0.0], [0.0, 0.0, std::f32::consts::PI])), force]);
        // What was set counts for one picture.
        assert_eq!(s.frame(&at(2.5)), vec![Change::Bones(1, Order::Force(Vec::new()))]);
    }

    #[test]
    fn scripts_weigh_blend_shapes() {
        let script = "export function update() { const l = thisLayer, n = l.getBlendShapeIndex('blink');
            if (engine.runtime === 2) { l.setBlendShapeWeight(n, 0.5); l.setBlendShapeWeight('frown', 1); }
            l.text = [n, l.getBlendShapeIndex('frown'), l.getBlendShapeWeight('blink'), l.getBlendShapeWeight(9)].join(' '); }";
        let mut host = host(json!([{"id": 1, "image": "models/a.json", "visible": {"script": script, "value": true}}]));
        assert!(weighs_shapes(&host) && missing(script).is_empty());
        host["puppets"] =
            json!({"models/a.json": {"bones": [["", -1, crate::model::IDENTITY]], "animations": [], "shapes": ["smile", "blink"]}});
        let (s, _) = Scripts::start(&host).unwrap();
        let text = |t: &str| Change::Layer(1, "text".into(), json!(t));
        let weigh = |w| Change::Bones(1, crate::skeleton::Order::Weigh(w));
        assert_eq!(s.frame_with(&at(1.0), Value::Null, json!({"1": [0.0, 0.25]})), vec![text("1 -1 0.25 0")]);
        assert_eq!(s.frame_with(&at(2.0), Value::Null, json!({"1": [0.0, 0.25]})), vec![text("1 -1 0.5 0"), weigh(vec![(1, 0.5)])]);
        // What was set counts for one picture.
        assert_eq!(s.frame_with(&at(3.0), Value::Null, json!({"1": [0.0, 0.25]})), vec![text("1 -1 0.25 0"), weigh(vec![])]);
    }

    #[test]
    fn animated_angles_are_in_radians() {
        let turn = json!({"value": "0 0 3.1415927", "animation": {"relative": true, "c0": [{"frame": 0, "value": 0}], "c1": [{"frame": 0, "value": 2.5}],
            "c2": [{"frame": 0, "value": -1}], "options": {"fps": 1, "length": 1, "mode": "loop"}}});
        let (s, _) = Scripts::start(&host(json!([{"id": 1, "angles": turn}]))).unwrap();
        let out = s.frame(&at(0.5));
        let Some(Change::Layer(1, _, v)) = out.iter().find(|c| matches!(c, Change::Layer(1, k, _) if k == "angles")) else {
            panic!("{out:?}")
        };
        let now: Vec<f64> = v.as_array().unwrap().iter().map(|v| (v.as_f64().unwrap() * 1e3).round() / 1e3).collect();
        assert_eq!(now, [0.0, 2.5, 2.142]);
    }

    #[test]
    fn scripts_reach_models_and_places_on_their_bones() {
        let at_hand = "let w; export function init() { w = thisScene.getLayer('sword'); }
            export function animationEvent(e) { w.text = [w.text ?? '', e.name, e.frame].join(' '); }
            export function update() {
                if (engine.runtime !== 2) return;
                const o = thisLayer.getAttachmentOrigin('hand'), a = thisLayer.getAttachmentAngles(0);
                shared.fades = thisLayer.getAnimationLayer(0).getAnimation('blink').name;
                shared.seen = [shared.fades, thisLayer.getAttachmentIndex('hand'), thisLayer.getAttachmentIndex('tail'), o.x, o.y, o.z, a.z,
                    w.getTransformMatrix().translation().x].map((v) => v === 'blink' ? v : Math.round(v * 100) / 100).join(' ');
                w.alpha = 0.5; w.text = shared.seen;
                w.setParent(thisLayer, 'hand', true);
                w.setParent(thisLayer, false);
            }";
        let plays = json!([{"animation": 7, "name": "Walk", "rate": {"script": "export function update(v) { return engine.runtime > 2 ? 3 : v; }", "value": 1.0},
            "blend": {"value": 1.0, "animation": {"c0": [{"frame": 0, "value": 0.25}], "options": {"fps": 1, "length": 1, "mode": "loop", "name": "blink"}}}}]);
        let mut host = host(json!([
            {"id": 1, "model": "models/man.mdl", "origin": "100 0 0", "scale": "2 2 2", "animationlayers": plays,
                "visible": {"script": at_hand, "value": true}},
            {"id": 2, "name": "sword", "text": "", "parent": 1, "attachment": "hand", "origin": "1 0 0", "angles": "0 0 0"}
        ]));
        let still = |x: f32| crate::model::translate(x, 0.0, 0.0);
        let turned = crate::model::rotate(0.0, 0.0, std::f32::consts::FRAC_PI_2);
        host["puppets"] = json!({"models/man.mdl": {"bones": [["", -1, still(0.0)], ["arm", 0, still(10.0)]],
            "hooks": [["hand", 1, turned]], "animations": [
            {"id": 7, "name": "Walk", "mode": "loop", "fps": 10.0, "frames": 20, "events": [{"frame": 5.0, "name": "step"}]}]}});
        assert!(moves_bones(&host) && sees_bones(&host));
        let (s, _) = Scripts::start(&host).unwrap();
        let out = s.frame_with(&at(1.0), json!({"1": [still(0.0), still(10.0)]}), Value::Null);
        assert!(out.contains(&Change::Layer(2, "text".into(), json!(" step 5"))), "{out:?}");
        let out = s.frame_with(&at(2.0), json!({"1": [still(0.0), still(20.0)]}), Value::Null);
        assert!(out.contains(&Change::Layer(2, "text".into(), json!("blink 0 -1 140 0 0 90 140"))), "{out:?}");
        let hung: Vec<_> = out.iter().filter(|c| matches!(c, Change::Layer(2, k, _) if k == "attachment" || k == "parent")).collect();
        assert_eq!(hung.last(), Some(&&Change::Layer(2, "parent".into(), json!(1))), "{out:?}");
        assert!(hung.contains(&&Change::Layer(2, "attachment".into(), json!(""))), "{out:?}");
        // A script of the animation itself, which finds what moves its values by name.
        let plays = |out: &[Change]| {
            out.iter().any(|c| matches!(c, Change::Bones(1, crate::skeleton::Order::Plays(p)) if p[0].rate == 3.0 && p[0].blend == 0.25))
        };
        assert!(!plays(&out) && plays(&s.frame_with(&at(3.0), json!({}), Value::Null)));
    }

    #[test]
    fn vectors_have_the_methods_of_wallpaper_engine() {
        // Every line that is not true is told.
        let checks = r#"
            const near = (a, b) => a.toArray().every((x, i) => Math.abs(x - b.toArray()[i]) < 1e-5);
            const say = (name, ok) => { if (!ok) thisLayer.text = thisLayer.text + name + ";"; };
            export function init() {
                const v = new Vec3(1.5, -0.25, 3);
                say("clamp", near(v.clamp(0, 2), new Vec3(1.5, 0, 2)) && near(v.clamp(new Vec3(2, -1, 0), 4), new Vec3(2, -0.25, 3)));
                say("fract", near(v.fract(), new Vec3(0.5, 0.75, 0)));
                say("mod", near(v.mod(1), new Vec3(0.5, 0.75, 0)) && near(new Vec2(-1, 7).mod(new Vec2(4, 5)), new Vec2(3, 2)));
                say("project", near(new Vec3(3, 4, 0).project(new Vec3(5, 0, 0)), new Vec3(3, 0, 0)) && near(v.project(new Vec3(0)), new Vec3(0)));
                say("angle2", Math.abs(new Vec2(0, 1).angleBetween(new Vec2(1, 0)) + 90) < 1e-6);
                say("angle3", Math.abs(new Vec3(0, 1, 0).angleBetween(new Vec3(1, 0, 0)) - 90) < 1e-6);
                say("straight", near(new Vec3(0, -1, 0).refract(new Vec3(0, 1, 0), 0.5), new Vec3(0, -1, 0)));
                say("total", near(new Vec3(1, -0.1, 0).normalize().refract(new Vec3(0, 1, 0), 2), new Vec3(0)));
                say("spherical", near(Vec3.fromSpherical(2, 90, 90), new Vec3(0, 0, 2)) && near(new Vec3(0, 0, 2).toSpherical(), new Vec3(2, 90, 90)));
                say("four", near(new Vec4(1, 2, 3, 4).mod(3), new Vec4(1, 2, 0, 1)));
            }"#;
        let (_, out) = Scripts::start(&host(json!([{"id": 1, "text": {"script": checks, "value": ""}}]))).unwrap();
        assert!(out.is_empty(), "{out:?}");
        assert!(has_added_calls(&json!({"objects": [{"visible": {"script": checks, "value": true}}]})));
    }

    #[test]
    fn scripts_change_how_materials_are_drawn() {
        let script = "export function init() {
                const m = thisLayer.getEffect(0).getMaterial(0);
                if (m.blending === 'normal') m.blending = IMaterial.BLEND_ADDITIVE;
                m.blending = 'nonsense';
                m.colorwrite = IMaterial.COLOR_WRITE_ENABLED;
                m.cullmode = 'normal';
                thisLayer.sortorder = 3;
                thisScene.clearenabled = false;
                thisScene.perspectiveoverridefov = 40;
            }";
        let objects = json!([{"id": 1, "image": "a.json", "effects": [{"file": "e.json", "passes": [{}]}], "visible": {"script": script, "value": true}}]);
        let (_, out) = Scripts::start(&host(objects.clone())).unwrap();
        let look = |name: &str, to: &str| Change::Look(1, 0, 0, name.into(), to.into());
        let looks: Vec<&Change> = out.iter().filter(|c| matches!(c, Change::Look(..))).collect();
        assert_eq!(looks, [&look("blending", "additive"), &look("cullmode", "normal")]);
        assert!(out.iter().any(|c| matches!(c, Change::Layer(1, n, v) if n == "sortorder" && v.as_f64() == Some(3.0))), "{out:?}");
        assert!(out.iter().any(|c| matches!(c, Change::Scene(n, v) if n == "clearenabled" && *v == false)), "{out:?}");
        assert!(
            out.iter().any(|c| matches!(c, Change::Scene(n, v) if n == "perspectiveoverridefov" && v.as_f64() == Some(40.0))),
            "{out:?}"
        );
        assert!(changes_materials(&json!({"objects": objects})) && !changes_materials(&json!({"objects": [{"id": 1}]})));
    }

    #[test]
    fn scripts_hear_of_ends_the_language_and_the_screensaver() {
        let script = "let ends = 0, heard = '';
            export function init() {
                const a = thisLayer.getAnimationLayer('Idle');
                a.addEndedCallback(() => { ends++; });
                const once = thisLayer.playSingleAnimation('Jump', {autosort: true});
                once.addEndedCallback(() => { ends += 10; });
            }
            export function applyGeneralSettings(changed) { if (changed.hasOwnProperty('language')) heard = changed.language; }
            export function update() {
                const a = thisLayer.getAnimationLayer(0), b = thisLayer.getAnimationLayer(1);
                thisLayer.text = [ends, heard, engine.isScreensaver(), a.name, b && b.name].join(' ');
                thisLayer.getEffect(0).executeMaterialFunction('clearDye');
            }";
        let plays = json!([{"animation": 7, "name": "Idle"}, {"animation": 9, "name": "Glow", "additive": true}]);
        let mut h = host(json!([{"id": 1, "image": "models/a.json", "animationlayers": plays, "effects": [{"file": "e.json"}],
            "visible": {"script": script, "value": true}}]));
        h["language"] = json!("de-de");
        h["puppets"] = json!({"models/a.json": {"bones": [], "animations": [
            {"id": 7, "name": "Wave", "mode": "loop", "fps": 10.0, "frames": 10},
            {"id": 8, "name": "Jump", "mode": "loop", "fps": 10.0, "frames": 5},
            {"id": 9, "name": "Glow", "mode": "loop", "fps": 10.0, "frames": 1000}]}});
        let (s, _) = Scripts::start(&h).unwrap();
        let text = |out: &[Change]| {
            out.iter().find_map(|c| match c {
                Change::Layer(1, n, v) if n == "text" => v.as_str().map(str::to_owned),
                _ => None,
            })
        };
        // The jump, sorted in front of the layer that only adds, is over and gone after half a second.
        let out = s.frame(&Input { dt: 0.4, ..at(0.4) });
        assert_eq!(text(&out).unwrap(), "0 de-de false Idle Jump");
        assert!(out.contains(&Change::Function(1, 0, "clearDye".into())), "{out:?}");
        let out = s.frame(&Input { dt: 0.7, screensaver: true, ..at(1.1) });
        assert_eq!(text(&out).unwrap(), "11 de-de true Idle Glow");
        assert!(missing(script).is_empty());
    }

    #[test]
    fn an_endless_script_is_stopped() {
        let objects = json!([{"id": 1, "alpha": {"script": "export function update(v) { while (true) {} }", "value": 1}}]);
        let (s, _) = Scripts::start(&host(objects)).unwrap();
        let began = Instant::now();
        assert!(s.frame(&at(0.0)).is_empty());
        assert!(began.elapsed() < PATIENCE * 3);
    }

    #[test]
    fn the_mouse_enters_presses_and_leaves_even_a_hidden_layer() {
        let script = "const s = []; const say = (e) => { s.push(e); thisLayer.text = s.join(' '); };
            export function cursorEnter() { say('enter'); } export function cursorDown(e) { say('down' + e.worldPosition.x); }
            export function cursorUp() { say('up'); } export function cursorClick() { say('click'); } export function cursorLeave() { say('leave'); }";
        let objects = json!([
            {"id": 1, "origin": "40 10 0", "scale": "2 2 2", "visible": false},
            {"id": 2, "parent": 1, "origin": "5 5 0", "size": "10 10", "visible": {"script": script, "value": false}}
        ]);
        let (s, _) = Scripts::start(&host(objects)).unwrap();
        let mouse = |x, y, buttons: &[bool]| Input { mouse: Some([x, y]), buttons: buttons.to_vec(), ..at(0.0) };
        assert!(s.frame(&mouse(39.0, 20.0, &[])).is_empty());
        let out = s.frame(&mouse(41.0, 20.0, &[true, false]));
        assert_eq!(out.last(), Some(&Change::Layer(2, "text".into(), json!("enter down41 up click"))));
        let out = s.frame(&mouse(0.0, 0.0, &[]));
        assert_eq!(out.last(), Some(&Change::Layer(2, "text".into(), json!("enter down41 up click leave"))));
    }

    #[test]
    fn layers_are_made_sorted_and_removed() {
        let script = "let coin; export function init() { coin = thisScene.createLayer(engine.registerAsset('models/coin.json')); coin.origin = new Vec3(1, 2, 0); thisScene.sortLayer(coin, 0); }
            export function update() { if (coin) { thisScene.destroyLayer(coin); coin = null; } }";
        let (s, first) = Scripts::start(&host(json!([{"id": 7, "visible": {"script": script, "value": true}}]))).unwrap();
        assert_eq!(
            first,
            vec![
                Change::Create(json!({"image": "models/coin.json", "id": 8, "size": "8 8"})),
                Change::Layer(8, "origin".into(), json!([1, 2, 0])),
                Change::Order(vec![8, 7]),
            ]
        );
        assert_eq!(s.frame(&at(0.0)), vec![Change::Destroy(8)]);
    }

    #[test]
    fn scripts_from_the_workshop_find_their_own_files() {
        let script = "export let __workshopId = '2115'; export function init() { thisScene.createLayer('models/bar.json');
            thisScene.createLayer(engine.registerAsset('models/bar.json')); thisScene.createLayer({image: 'models/bar.json'});
            thisScene.createLayer('models/coin.json'); }";
        let made = |script: &str| {
            let object = json!([{"id": 7, "visible": {"script": script, "value": true}}]);
            let mut h = host(object.clone());
            h["borrowed"] = json!(["models/workshop/2115/bar.json"]);
            let images = Scripts::start(&h).unwrap().1.into_iter().filter_map(|c| match c {
                Change::Create(o) => o["image"].as_str().map(str::to_owned),
                _ => None,
            });
            (images.collect::<Vec<_>>(), has_calls_of_40(&json!({"objects": object})))
        };
        let own = "models/workshop/2115/bar.json";
        assert_eq!(made(script), ([own, own, own, "models/coin.json"].map(String::from).to_vec(), true));
        // Another author's script does not get it.
        let (images, new) = made(&script.replace("export let __workshopId = '2115';", ""));
        assert!(images[..3].iter().all(|i| i == "models/bar.json") && !new, "{images:?}");
    }

    #[test]
    fn a_value_changes_over_time_and_says_when_it_is_done() {
        let script = "let log = []; const say = () => { thisLayer.text = log.join(' '); };
            export function init() {
                const o = {seconds: 1, onComplete: () => log.push('done'), onCancelled: () => log.push('stopped')};
                engine.animate(thisLayer, 'alpha', 0, o).then(() => { log.push('then'); say(); });
                engine.animate(thisLayer, 'scale', new Vec3(1), new Vec3(3), {milliseconds: 1000, easing: IEngineAnimationOptions.EASING_EASE_IN});
                const stop = engine.animate(() => 0, (v) => log.push(v), 1, o);
                log.push(stop(), stop());
                try { engine.animate(thisLayer, 'alpha', 1, {seconds: -1}); } catch (e) { log.push(e.name); }
                engine.animate(thisLayer, 'pointsize', 40, {seconds: 0, delayseconds: 1});
            }";
        let (s, first) = Scripts::start(&host(json!([{"id": 1, "text": {"script": script, "value": ""}}]))).unwrap();
        assert!(first.is_empty(), "{first:?}");
        let layer = |name: &str, v: Value| Change::Layer(1, name.into(), v);
        assert_eq!(s.frame(&at(0.5)), vec![layer("alpha", json!(0.5)), layer("scale", json!([1.5, 1.5, 1.5]))]);
        let words = layer("text", json!("true false TypeError stopped done then"));
        assert_eq!(
            s.frame(&at(1.0)),
            vec![layer("alpha", json!(0)), words, layer("scale", json!([3, 3, 3])), layer("pointsize", json!(40))]
        );
        assert!(s.frame(&at(1.5)).is_empty());
    }

    #[test]
    fn layers_are_copied_with_their_children_and_scripts() {
        let counts = "export function init() { shared.n = (shared.n || 0) + 1; }";
        let script = "export function init() {
                const a = thisScene.getLayer('a'); a.origin = new Vec3(5, 6, 0); a.angles = new Vec3(0, 0, 180);
                const b = thisScene.duplicateLayer(a);
                const near = thisScene.createLayer({text: 'x', origin: a.origin}, IScene.BEFORE);
                thisScene.destroyLayer(a);
                thisLayer.text = [shared.n, b.id, b.origin, Math.round(b.angles.z), b.getChildren().map((c) => c.id), near.origin,
                    thisScene.enumerateLayers().map((l) => l.id), engine.isObjectValid(a), engine.isObjectValid(b)].join('|');
            }";
        let objects = json!([
            {"id": 1, "name": "a", "origin": {"script": counts, "value": "1 2 0"}},
            {"id": 2, "parent": 1, "image": "models/coin.json"},
            {"id": 3, "text": {"script": script, "value": ""}},
        ]);
        let (_, first) = Scripts::start(&host(objects)).unwrap();
        let text = first.iter().rev().find_map(|c| if let Change::Layer(3, _, v) = c { v.as_str() } else { None });
        assert_eq!(text, Some("2|4|5 6 0|180|5|5 6 0|2,4,5,6,3|false|true"));
        let made: Vec<i64> = first.iter().filter_map(|c| if let Change::Create(o) = c { o["id"].as_i64() } else { None }).collect();
        assert_eq!(made, [4, 5, 6]);
    }

    #[test]
    fn layers_turn_slowly_and_keep_their_place_under_a_new_parent() {
        let script = "export function init() { thisLayer.setParent('p', true); thisLayer.name; }
            export function update() { const t = thisScene.getLayer('t'); t.lookAtSmooth(new Vec3(100, 0, 0), 90);
                const at = thisLayer.getTransformMatrix().translation();
                thisLayer.text = [t.angles.y.toFixed(1), at.x.toFixed(2), at.y.toFixed(2), thisLayer.origin.x.toFixed(2)].join(' '); }";
        let objects = json!([
            {"id": 1, "origin": "30 10 0", "text": {"script": script, "value": ""}},
            {"id": 2, "name": "p", "origin": "10 10 0", "scale": "2 2 2", "angles": "0 0 1"},
            {"id": 3, "name": "t"},
        ]);
        let (s, _) = Scripts::start(&host(objects)).unwrap();
        let text =
            |out: Vec<Change>| out.iter().find_map(|c| if let Change::Layer(1, _, v) = c { v.as_str().map(str::to_owned) } else { None });
        assert_eq!(text(s.frame(&at(0.5))).as_deref(), Some("45.0 30.00 10.00 5.40"));
        assert_eq!(text(s.frame(&at(1.0))).as_deref(), Some("90.0 30.00 10.00 5.40"));
    }

    #[test]
    fn scripts_make_shapes() {
        let script = "let data; export function init() {
                data = thisScene.createModelData({shapes: [{vertexFormat: [IModelData.POSITION, IModelData.COLOR], material: engine.registerAsset('materials/a.json'),
                    vertexBuffer: new Float32Array([0,0,0,1,1,1,1, 9,0,0,1,1,1,1, 0,9,0,1,1,1,1]), indexBuffer: new Uint16Array([0, 1, 2])}]});
                thisScene.createLayer({model: data, perspective: true});
            }
            export function update() { data.applyData({indexBuffer: new Uint16Array([2, 1, 0])}); try { data.replaceData({}); } catch (e) { thisLayer.text = 'no'; } }
            export function destroy() {}";
        let (s, first) = Scripts::start(&host(json!([{"id": 1, "text": {"script": script, "value": ""}}]))).unwrap();
        let [Change::Model(1, Some(shapes)), Change::Create(object)] = &first[..] else { panic!("{first:?}") };
        assert_eq!((shapes[0].layout.stride, shapes[0].layout.color, &shapes[0].material[..]), (7, Some(3), "materials/a.json"));
        assert_eq!((shapes[0].vertices.len(), &shapes[0].indices[..], &object["model"]), (21, &[0, 1, 2][..], &json!({"made": 1})));
        let out = s.frame(&at(0.5));
        assert_eq!(out, vec![Change::Mesh(1, 0, None, Some(vec![2, 1, 0])), Change::Layer(1, "text".into(), json!("no"))]);
        // A triangle without a corner is not drawn.
        assert!(changes(r#"[["model", 1, [{"format": ["position"], "vertices": [0, 0, 0], "indices": [0, 1, 2]}]]]"#).is_empty());
    }

    #[test]
    fn storage_gives_vectors_back_and_the_clock_of_a_video_is_its_own() {
        let script = "export function init() { const p = localStorage.get('p'); thisLayer.origin = p; localStorage.set('p', p.add(new Vec3(1, 1, 1))); }
            export function update() { thisLayer.text = Date.now() + ' ' + new Date().getTime(); }";
        let mut h = host(json!([{"id": 1, "visible": {"script": script, "value": true}}]));
        h["stored"] = json!({"p": {"__vec": [1, 2, 3]}});
        h["clock"] = json!(5000);
        let (s, first) = Scripts::start(&h).unwrap();
        assert_eq!(first, vec![Change::Layer(1, "origin".into(), json!([1, 2, 3])), Change::Store(json!({"p": {"__vec": [2, 3, 4]}}))]);
        assert_eq!(s.frame(&at(1.5)), vec![Change::Layer(1, "text".into(), json!("6500 6500"))]);
    }

    #[test]
    fn scripts_on_the_values_of_particles_run() {
        use crate::particles::{Order, Setting};
        let grow = json!({"script": "export function update(v) { return v + 1; }", "value": 0.5});
        let keys = json!([{"frame": 0, "value": 0.0}, {"frame": 10, "value": 1.0}]);
        let fade = json!({"animation": {"c0": keys, "options": {"fps": 10, "length": 10}}, "value": 0.5});
        let (s, _) = Scripts::start(&host(
            json!([{"id": 2, "particle": "particles/a.json", "instanceoverride": {"size": grow, "alpha": fade, "rate": 3}}]),
        ))
        .unwrap();
        let set = |out: Vec<Change>| -> Vec<(Setting, f32)> {
            out.iter()
                .filter_map(
                    |c| if let Change::Particles(2, Order::Set(s, v)) = c { Some((*s, (v[0] * 10.0).round() / 10.0)) } else { None },
                )
                .collect()
        };
        assert_eq!(set(s.frame(&Input { dt: 0.5, ..at(0.5) })), [(Setting::Alpha, 0.5), (Setting::Size, 1.5)]);
        assert_eq!(set(s.frame(&Input { dt: 0.25, ..at(0.75) })), [(Setting::Alpha, 0.8), (Setting::Size, 2.5)]);
    }

    #[test]
    fn scripts_on_the_values_of_materials_run() {
        let keys = json!([{"frame": 0, "value": 0.0}, {"frame": 10, "value": 1.0}]);
        let stars = json!({"animation": {"c0": keys, "options": {"fps": 10, "length": 10, "name": "stars", "startpaused": true}},
            "script": "export function update(v) { thisObject.getAnimation('stars').setFrame(5); return v; }", "value": 1});
        let color =
            json!({"script": "export function update(v) { v.x = thisObject.bright + thisLayer.id; return v; }", "value": "0 0.5 1"});
        let mut h = host(json!([{"id": 7, "model": "a.mdl"}]));
        h["materials"] = json!({"materials/a.json": {"layer": 7, "values": {"alpha": stars, "color": color, "bright": 2}}});
        let (s, _) = Scripts::start(&h).unwrap();
        let value = |name: &str, v: &[f32]| Change::Material("materials/a.json".into(), name.into(), v.to_vec());
        assert!(s.frame(&at(1.0)).contains(&value("color", &[9.0, 0.5, 1.0])));
        let Some(Change::Material(_, _, v)) = s.frame(&at(2.0)).pop() else { panic!() };
        assert!((v[0] - 0.5).abs() < 1e-3, "{v:?}");
    }

    #[test]
    fn a_script_shows_a_frame_of_its_own_value_and_returns_what_it_was_given() {
        let keys = json!([{"frame": 0, "value": 0.25}, {"frame": 10, "value": 0.75}]);
        let script = "export function update(value) { thisObject.getAnimation('a').setFrame(engine.runtime < 3 ? 10 : 0); return value; }";
        let value = json!({"animation": {"c0": keys, "options": {"fps": 10, "length": 10, "mode": "single", "name": "a", "startpaused": true}},
            "script": script, "value": 0.5});
        let (s, _) = Scripts::start(&host(json!([{"id": 2, "alpha": value}]))).unwrap();
        let alpha = |out: Vec<Change>| {
            out.into_iter().rev().find_map(|c| {
                if let Change::Layer(_, k, v) = c {
                    (k == "alpha").then(|| (v.as_f64().unwrap() * 1e4).round() / 1e4)
                } else {
                    None
                }
            })
        };
        s.frame(&at(1.0));
        assert_eq!(alpha(s.frame(&at(2.0))), Some(0.75));
        s.frame(&at(3.0));
        assert_eq!(alpha(s.frame(&at(4.0))), Some(0.25));
    }

    #[test]
    fn an_animation_waits_for_play_and_ends() {
        let keys = json!([{"frame": 0, "value": 1}, {"frame": 10, "value": 0}]);
        let script = "export function mediaThumbnailChanged(e) { const a = thisObject.getAnimation(); a.stop(); a.play(); }";
        let objects = json!([{"id": 1, "effects": [{"passes": [{"constantshadervalues": {"m": {
            "animation": {"c0": keys, "options": {"fps": 10, "length": 10, "mode": "single", "startpaused": true}}, "script": script, "value": 1}}}]}]}]);
        let (s, _) = Scripts::start(&host(objects)).unwrap();
        assert!(s.frame(&at(0.0)).is_empty());
        let mut input = Input { dt: 0.5, ..at(0.5) };
        input.events.push(("mediaThumbnailChanged", json!({"hasThumbnail": true})));
        let out = s.frame(&input);
        let Some(Change::Value(1, 0, 0, _, v)) = out.last() else { panic!("{out:?}") };
        assert!((v[0] - 0.5).abs() < 0.01, "{v:?}");
        s.frame(&Input { dt: 5.0, ..at(6.0) });
        assert!(s.frame(&at(7.0)).is_empty());
    }

    /// Two layers go by one clock, and the second one's script says what it hears.
    fn shared_scene(options: Value, script: &str) -> Value {
        let keys = json!([{"frame": 0, "value": 0.0}, {"frame": 10, "value": 1.0}]);
        let own = |events: Value| json!({"c0": keys, "options": {"fps": 99, "length": 99, "events": events}, "scope": "global", "globalanimation": 5});
        let heard = format!(
            "let said = ''; export function animationEvent(e, v) {{ said += e.name + e.frame + (e instanceof AnimationEvent) + ';'; thisLayer.text = said; }} {script}"
        );
        let mut h = host(json!([
            {"id": 1, "name": "one", "alpha": {"animation": own(json!([])), "value": 0.5}},
            {"id": 2, "name": "two", "text": {"script": heard, "value": ""},
                "alpha": {"animation": own(json!([{"name": "b", "frame": 10}, {"name": "a", "frame": 5}])), "value": 0.5}}]));
        h["globalanimations"] = json!([{"id": 5, "options": options}]);
        h
    }

    fn alphas(out: &[Change]) -> Vec<(i64, f64)> {
        let round = |v: &Value| (v.as_f64().unwrap() * 1000.0).round() / 1000.0;
        out.iter().filter_map(|c| if let Change::Layer(id, n, v) = c { (n == "alpha").then(|| (*id, round(v))) } else { None }).collect()
    }

    fn said(out: &[Change]) -> Option<&str> {
        out.iter().rev().find_map(|c| if let Change::Layer(2, n, v) = c { (n == "text").then(|| v.as_str().unwrap()) } else { None })
    }

    #[test]
    fn animations_share_a_clock_and_tell_of_events() {
        let options = json!({"fps": 10, "length": 10, "mode": "loop", "name": "pulse", "rate": 2});
        let script = "export function update() { const a = thisScene.getLayer('one').getAnimation('alpha'), t = engine.runtime;
            if (t === 3) { a.pause(); a.setFrame(5); a.rate = 9; }
            if (t === 4) thisLayer.text = [a.name, a.rate, a.fps, a.isPlaying(), thisScene.getAnimation('pulse') !== null, thisLayer.getAnimation('none')].join(); }";
        let h = shared_scene(options, script);
        assert!(has_clocks(&h) && !follows_the_day(&h));
        let (s, _) = Scripts::start(&h).unwrap();
        let step = |dt: f32, time: f32| s.frame(&Input { dt, time, ..at(time) });
        // Twice as fast as the keys say.
        let out = step(0.25, 0.25);
        assert_eq!(alphas(&out), [(1, 0.5), (2, 0.5)]);
        assert_eq!(said(&out), Some("a5true;"));
        // Both events of one step come in their order.
        let out = step(0.5, 0.75);
        assert_eq!(said(&out), Some("a5true;b10true;a5true;"));
        // One of them is stopped, and so is the other; what was skipped is not told.
        let out = step(0.1, 3.0);
        assert_eq!(alphas(&out)[2..], [(1, 0.5), (2, 0.5)]);
        assert_eq!(said(&out), None);
        let out = step(0.5, 4.0);
        assert!(alphas(&out).is_empty());
        assert_eq!(said(&out), Some("pulse,2,10,false,true,"));
    }

    #[test]
    fn events_come_once_in_every_mode() {
        let count = |mode: &str, script: &str| {
            let (s, _) = Scripts::start(&shared_scene(json!({"fps": 10, "length": 10, "mode": mode}), script)).unwrap();
            let mut last = String::new();
            for i in 1..=34 {
                let out = s.frame(&Input { dt: 0.0625, time: i as f32 / 16.0, ..at(0.0) });
                last = said(&out).unwrap_or(&last).to_owned();
            }
            last.replace("true", "")
        };
        assert_eq!(count("loop", ""), "a5;b10;a5;b10;");
        assert_eq!(count("mirror", ""), "a5;b10;a5;");
        assert_eq!(count("single", ""), "a5;b10;");
    }

    #[test]
    fn what_an_event_gives_back_is_the_new_value() {
        let keys = json!([{"frame": 0, "value": 1}, {"frame": 10, "value": 1}]);
        let script = "export function animationEvent(e, v) { return e.name === 'start' ? v + '!' : v; }";
        let h = host(json!([{"id": 1, "text": {"script": script, "value": "x"},
            "alpha": {"animation": {"c0": keys, "options": {"fps": 10, "length": 10, "events": [{"name": "start", "frame": 0}]}}, "value": 1}}]));
        let (s, _) = Scripts::start(&h).unwrap();
        // The frame it starts from counts too.
        let texts = |out: Vec<Change>| out.into_iter().filter(|c| matches!(c, Change::Layer(1, n, _) if n == "text")).collect::<Vec<_>>();
        assert_eq!(texts(s.frame(&Input { dt: 0.1, ..at(0.1) })), [Change::Layer(1, "text".into(), json!("x!"))]);
        assert!(texts(s.frame(&Input { dt: 0.1, ..at(0.2) })).is_empty());
    }

    #[test]
    fn an_animation_may_last_a_day() {
        let keys = json!([{"frame": 0, "value": 0}, {"frame": 24, "value": 24}]);
        let daily = json!({"c0": keys, "options": {"fps": 30, "length": 24, "mode": "timeofday"}});
        let script = "export function update() { return [engine.timeOfDay, thisLayer.getAnimation('alpha').getFrame() / 24].join(); }";
        let mut h = host(json!([{"id": 1, "alpha": {"animation": daily, "value": 0}, "text": {"script": script, "value": ""}}]));
        h["clock"] = json!(1_700_000_000_000i64);
        assert!(follows_the_day(&h));
        let (s, _) = Scripts::start(&h).unwrap();
        let day = |t: f32| {
            let out = s.frame(&at(t));
            let text = out.iter().find_map(|c| {
                if let Change::Layer(1, n, v) = c {
                    (n == "text").then(|| v.as_str().unwrap().to_owned())
                } else {
                    None
                }
            });
            let parts: Vec<f64> = text.unwrap().split(',').map(|n| n.parse().unwrap()).collect();
            assert!((parts[0] - parts[1]).abs() < 1e-6, "{parts:?}");
            parts[0]
        };
        // Six hours later a quarter of it has gone by.
        let gone = day(21600.0) - day(0.0);
        assert!((gone.rem_euclid(1.0) - 0.25).abs() < 1e-4, "{gone}");
    }

    #[test]
    fn a_path_of_a_camera_goes_by_the_clock_of_the_scene() {
        let hear = "export function animationEvent(e) { say(e.name); } export function update() {
            if (engine.runtime === 2) say(thisLayer.getCurrentPath()?.clockSource); }";
        let mut h = camera_scene(json!({}), hear);
        h["objects"][1]["paths"][0]["scope"] = json!("global");
        h["objects"][1]["paths"][0]["globalanimation"] = json!(5);
        h["objects"][1]["paths"][0]["options"]["events"] = json!([{"name": "half", "frame": 5}]);
        h["globalanimations"] = json!([{"id": 5, "options": {"fps": 10, "length": 10, "mode": "single", "rate": 0.5}}]);
        let (s, _) = Scripts::start(&h).unwrap();
        let (_, shot) = heard(&s.frame(&at(0.5)));
        assert!((shot.unwrap().eye[0] - 2.5).abs() < 1e-2);
        let (said, shot) = heard(&s.frame(&at(1.0)));
        assert!((shot.unwrap().eye[0] - 5.0).abs() < 1e-2);
        assert!(said.unwrap().ends_with("half;"));
        s.frame(&at(1.5));
        // The path ends with its clock.
        let (said, _) = heard(&s.frame(&at(2.0)));
        assert!(said.as_ref().unwrap().contains("global;pathcompleted a7;pathstarted b8;"), "{said:?}");
    }

    /// Two values of a layer: `alpha` goes along with `brightness`, which is twice as fast and starts late.
    fn linked_scene(child: Value, parent: Value, script: &str) -> Value {
        let value = |options: &Value, to: f32| {
            json!({"value": 0, "animation": {"options": options,
            "c0": [{"frame": 0, "value": 0}, {"frame": 10, "value": to}]}})
        };
        host(json!([{"id": 1, "name": "one", "alpha": value(&child, 1.0), "brightness": value(&parent, 10.0),
            "visible": {"script": script, "value": true}}]))
    }

    #[test]
    fn linked_animations_go_together() {
        let script =
            "export function update() { const a = thisLayer.getAnimation('alpha'), b = thisLayer.getAnimation('lead'), t = engine.runtime;
            if (t === 1) a.play(); if (t === 2) a.pause(); if (t === 3) b.setFrame(8); if (t === 4) { b.stop(); a.rate = 1; b.play(); } }";
        let lead = |more: Value| {
            let mut o = json!({"fps": 10, "length": 10, "name": "lead", "startpaused": true, "rate": 2});
            o.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            o
        };
        let children = json!({"children": [{"key": "alpha"}]});
        // Named by the one that follows, by the one it follows, and by both as the editor does.
        for (child, parent) in [
            (json!({"fps": 10, "length": 10, "parent": {"key": "brightness"}}), json!({})),
            (json!({"fps": 10, "length": 10}), children.clone()),
            (json!({"fps": 10, "length": 10, "parent": {"id": "1", "key": "brightness"}}), children),
        ] {
            let h = linked_scene(child, lead(parent), script);
            assert!(has_links(&h));
            let (s, _) = Scripts::start(&h).unwrap();
            // Nobody moves before the first one is told to, and then both do.
            let mut now = (0.0, 0.0);
            let mut step = |time: f32| {
                for c in s.frame(&Input { dt: 0.1, ..at(time) }) {
                    match c {
                        Change::Layer(1, n, v) if n == "alpha" => now.0 = v.as_f64().unwrap(),
                        Change::Layer(1, n, v) if n == "brightness" => now.1 = v.as_f64().unwrap(),
                        _ => {}
                    }
                }
                [now.0, now.1 / 10.0].map(|v| (v * 1000.0).round() / 1000.0)
            };
            let seen = [0.5, 1.0, 1.1, 1.2, 2.0, 2.1, 3.0, 3.1, 4.0, 4.1].map(&mut step);
            assert_eq!(seen.map(|v| v[0]), [0.0, 0.0, 0.2, 0.4, 0.6, 0.6, 0.8, 0.8, 0.0, 0.1]);
            assert!(seen.iter().all(|v| v[0] == v[1]), "{seen:?}");
        }
    }

    #[test]
    fn links_that_lead_nowhere_are_left_alone() {
        let to = |key: &str| json!({"fps": 10, "length": 10, "parent": {"key": key}});
        let alone = json!({"fps": 10, "length": 10});
        let after = |child: Value, parent: Value| {
            let (s, _) = Scripts::start(&linked_scene(child, parent, "")).unwrap();
            alphas(&s.frame(&Input { dt: 0.3, ..at(0.3) }))
        };
        assert!(!has_links(&linked_scene(alone.clone(), alone.clone(), "")));
        let slow = json!({"fps": 10, "length": 10, "rate": 0.5});
        assert_eq!(after(to("color"), slow.clone()), [(1, 0.3)]);
        assert_eq!(after(to("alpha"), slow.clone()), [(1, 0.3)]);
        assert_eq!(after(json!({"fps": 10, "length": 10, "parent": {"id": 9, "key": "brightness"}}), slow.clone()), [(1, 0.3)]);
        assert_eq!(after(to("brightness"), slow), [(1, 0.15)]);
        // Two that follow each other still go.
        assert_eq!(after(to("brightness"), to("alpha")), [(1, 0.3)]);
    }

    #[test]
    fn values_of_an_effect_follow_their_own_effect() {
        let value = |options: Value| json!({"value": 0, "animation": {"options": options, "c0": [{"frame": 0, "value": 0}, {"frame": 10, "value": 1}]}});
        let effect = |rate: f32| {
            let lead = value(json!({"fps": 10, "length": 10, "rate": rate, "children": [{"key": "speed"}]}));
            let led = value(json!({"fps": 10, "length": 10, "parent": {"key": "strength"}}));
            json!({"file": "a.json", "passes": [{"constantshadervalues": {"speed": led, "strength": lead}}]})
        };
        let script =
            "export function update() { return [0, 1].map((i) => thisLayer.getEffect(i).getMaterial(0).speed.toFixed(2)).join(); }";
        let (s, _) =
            Scripts::start(&host(json!([{"id": 2, "text": {"script": script, "value": ""}, "effects": [effect(1.0), effect(0.5)]}])))
                .unwrap();
        assert_eq!(said(&s.frame(&Input { dt: 0.4, ..at(0.4) })), Some("0.40,0.20"));
    }

    #[test]
    fn the_scenes_own_camera_goes_by_the_clock_of_the_scene() {
        let point = |time: f32, x: f32| json!({"timestamp": time, "eye": format!("{x} 0 5"), "center": format!("{x} 0 0"), "up": "0 1 0"});
        let script = "export function update() { const a = thisScene.getLayer('a').getAnimation('alpha'), t = engine.runtime;
            if (t === 1) a.pause(); if (t === 2) { a.setFrame(15); a.play(); } if (t === 5) thisScene.setCameraTransforms({eye: new Vec3(7, 0, 0)}); }";
        let keys = json!([{"frame": 0, "value": 0}, {"frame": 20, "value": 1}]);
        let mut h = host(json!([{"id": 1, "name": "a", "visible": {"script": script, "value": true},
            "alpha": {"value": 0, "animation": {"c0": keys, "scope": "global", "globalanimation": 5}}}]));
        // Its clock counts ten frames a second, the flight is written by seconds.
        h["globalanimations"] = json!([{"id": 5, "options": {"fps": 10, "length": 20, "mode": "single"}}]);
        h["general"] = json!({"fov": 35, "camerafade": true});
        h["fade"] = json!(0.5);
        h["tour"] = json!([
            {"duration": 2, "scope": "global", "globalanimation": 5, "transforms": [point(0.0, 0.0), point(2.0, 20.0)]},
            {"duration": 2, "transforms": [point(0.0, 100.0), point(2.0, 120.0)]}]);
        let (s, first) = Scripts::start(&h).unwrap();
        let (_, shot) = heard(&first);
        let shot = shot.unwrap();
        assert_eq!((shot.eye, shot.center, shot.fov, shot.covered), ([0.0, 0.0, 5.0], [0.0, 0.0, 0.0], 35.0, 0.0));
        let mut last = shot;
        let mut step = |dt: f32, time: f32| {
            if let Some(shot) = heard(&s.frame(&Input { dt, ..at(time) })).1 {
                last = shot;
            }
            (last.eye[0].round(), (last.covered * 100.0).round())
        };
        assert_eq!(step(0.5, 0.5), (5.0, 0.0));
        // A script stops the clock on a layer, and the camera stands too, also when it is moved on.
        assert_eq!(step(0.5, 1.0), (10.0, 0.0));
        assert_eq!(step(0.5, 1.5), (10.0, 0.0));
        assert_eq!(step(0.5, 2.0), (15.0, 0.0));
        assert_eq!(step(0.25, 2.25), (18.0, 50.0));
        // The clock has run out, so the next flight comes, which has its own time.
        assert_eq!(step(0.25, 2.5), (100.0, 100.0));
        assert_eq!(step(0.5, 3.0), (105.0, 0.0));
        // Who moves the camera by hand ends its flights.
        let out = s.frame(&Input { dt: 0.5, ..at(5.0) });
        assert!(out.iter().any(|c| matches!(c, Change::Camera(eye, ..) if eye[0] == 7.0)) && out.contains(&Change::Shot(None)), "{out:?}");
        assert!(heard(&s.frame(&at(5.5))).1.is_none());
    }

    #[test]
    fn scripts_change_the_wind_and_the_gravity() {
        let layer = "export function update() { const s = thisScene; if (engine.runtime > 0) return;
            s.windenabled = true; s.windstrength = s.windstrength * 3; s.winddirection = new Vec3(-1, 0, 0); s.gravitydirection = s.gravitydirection.multiply(-1); }";
        let keys = json!([{"frame": 0, "value": 0.0}, {"frame": 10, "value": 1.0}]);
        let mut h = host(json!([{"id": 1, "visible": {"script": layer, "value": true}}]));
        assert!(changes_air(&h) && missing(layer).is_empty());
        h["general"] = json!({"gravitystrength": {"animation": {"c0": keys, "options": {"fps": 10, "length": 10}}, "value": 1}});
        let (s, _) = Scripts::start(&h).unwrap();
        let out = s.frame(&at(0.0));
        let set = |n: &str| out.iter().find_map(|c| if let Change::Scene(k, v) = c { (k == n).then(|| v.clone()) } else { None }).unwrap();
        assert!((set("gravitystrength").as_f64().unwrap() - 0.5).abs() < 1e-3);
        assert_eq!((set("windenabled"), set("windstrength"), set("winddirection")), (json!(true), json!(3), json!([-1, 0, 0])));
        assert_eq!(set("gravitydirection")[1], 1);
        assert!(!changes_air(&host(json!([{"id": 1, "origin": "1 2 3"}]))));
    }

    #[test]
    fn names_wallkiln_does_not_have_are_found() {
        let code = "// engine.nothing\nengine.runtime; engine.openUrl('x'); myengine.other; thisLayer.getBlendParameter(); thisScene.bloom = 1; thisScene.windspeed = 1; thisScene.windstrength = 1;";
        assert_eq!(missing(code), vec!["engine.openUrl", "thisScene.windspeed", "getBlendParameter"]);
        // A variable of its own called `input`, and what another script gives the scene.
        assert!(missing("const f = (input) => input.replace('a', 'b');").is_empty());
        assert_eq!(missing("f(input.cursorWorldPosition); input.replace();"), vec!["input.replace"]);
        let sets = json!({"objects": [{"visible": {"script": "thisScene.car = 1; thisScene.bus == 2;", "value": true}}]});
        assert_eq!(given_by_scripts(&sets), ["thisScene.car"]);
    }
}
