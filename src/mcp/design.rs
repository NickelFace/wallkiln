// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! design.rs — an assistant makes a wallpaper of layers.
//!
//! What a layer is and which values are good is said by the editor's own
//! scripts (`editor/player.js`, `kinds.js` and `assistant.js`), which run here
//! in QuickJS: without files, network or a page, with little memory and time.

use super::*;
use crate::editor::{self, Work};

const SCRIPTS: [&str; 4] = [
    "const RU = false, T = (en, ru) => en;",
    editor::PLAYER,
    include_str!("../../editor/kinds.js"),
    include_str!("../../editor/assistant.js"),
];
/// Designs open at a time: each keeps its files on the disk.
const MOST: usize = 8;

#[derive(Default)]
pub struct Designs {
    open: std::collections::BTreeMap<u32, Work>,
    made: u32,
}

/// Ask `assistant.js`: what is to be done, the design and the arguments.
pub fn ask(what: &str, design: &Value, args: &Value) -> Result<Value> {
    use rquickjs::{CatchResultExt, Context, Function, Runtime};
    let runtime = Runtime::new()?;
    runtime.set_memory_limit(128 << 20);
    let end = Instant::now() + Duration::from_secs(5);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() > end)));
    let context = Context::full(&runtime)?;
    let said = context.with(|ctx| -> Result<String> {
        // As one script, so that each sees the constants of those before it.
        let source = format!("{}\nassistant", SCRIPTS.join("\n"));
        let assistant: Function = ctx.eval(source).catch(&ctx).map_err(|e| anyhow::anyhow!("{e}"))?;
        assistant.call((what, design.to_string(), args.to_string())).catch(&ctx).map_err(|e| anyhow::anyhow!("{e}"))
    })?;
    let mut said: Value = serde_json::from_str(&said)?;
    if let Some(why) = said["error"].as_str() {
        anyhow::bail!("{why}");
    }
    Ok(said["ok"].take())
}

/// Give the design its new form, unless something is wrong with that.
fn change(work: &mut Work, what: &str, args: &Value) -> Result<Said> {
    let mut done = ask(what, &work.design, args)?;
    let new = done["design"].take();
    editor::check_files(work, &new)?;
    work.design = new;
    let Some(id) = done["layer"].as_str() else { return Ok(Said::Data(json!({"layers": brief(&work.design)}))) };
    let layers = work.design["layers"].as_array().map(Vec::as_slice).unwrap_or_default();
    let at = layers.iter().position(|l| l["id"] == id);
    Ok(Said::Data(json!({"layer": at.map(|at| &layers[at]), "position": at})))
}

pub fn call(server: &mut Server, name: &str, args: &Map<String, Value>, allowed: &Allowed) -> Result<Said> {
    let text = |key: &str| args.get(key).and_then(Value::as_str);
    let given = Value::Object(args.clone());
    match name {
        "layer_reference" => return Ok(Said::Data(ask("reference", &Value::Null, &given)?)),
        "start_design" => return start(server, args),
        _ => {}
    }
    let id = text("design").context("\"design\" is missing")?;
    let open: Vec<String> = server.designs.open.keys().map(|n| format!("d{n}")).collect();
    let work = id.strip_prefix('d').and_then(|n| n.parse().ok()).and_then(|n: u32| server.designs.open.get_mut(&n));
    let work = work.with_context(|| {
        format!(
            "there is no design \"{id}\" ({}); start_design makes one",
            if open.is_empty() { "none is open".into() } else { open.join(", ") }
        )
    })?;
    if let Some(title) = text("title") {
        anyhow::ensure!(title.chars().count() <= 200, "a title has at most 200 letters");
    }
    match name {
        "get_design" => Ok(Said::Data(json!({"title": work.title, "description": work.description, "design": work.design}))),
        "change_design" => {
            let said = change(work, "wallpaper", &given)?;
            if let Some(title) = text("title") {
                work.title = title.to_owned();
            }
            if let Some(description) = text("description") {
                work.description = description.to_owned();
            }
            Ok(said)
        }
        "add_layer" => change(work, "add", &given),
        "change_layer" => change(work, "change", &given),
        "remove_layer" => change(work, "remove", &given),
        "set_keyframes" => change(work, "keys", &given),
        "add_file" => {
            let file = allowed.inside(text("path").unwrap_or(""))?;
            anyhow::ensure!(file.is_file(), "{} is not a file", file.display());
            let name = editor::add_asset(work, &file)?;
            Ok(Said::Data(
                json!({"file": name, "use": "as asset, fontAsset, clipAsset, fromAsset or mask of a layer; a sound that code plays goes in sounds of change_design, and music in files of a music layer"}),
            ))
        }
        "design_picture" => {
            let number = |key: &str| args.get(key).and_then(Value::as_f64);
            let (second, hour) = (number("second").unwrap_or(1.0), number("hour"));
            anyhow::ensure!((0.0..=86400.0).contains(&second), "second is 0 to 86400");
            anyhow::ensure!(hour.is_none_or(|h| (0.0..=24.0).contains(&h)), "hour is 0 to 24");
            let width = args.get("width").map_or(Some(960), Value::as_u64).filter(|w| (160..=1920).contains(w));
            let (jpeg, said) = editor::picture(work, &work.design, second, hour, width.context("width is 160 to 1920")? as u32)?;
            let title = if work.title.is_empty() { "The design" } else { &work.title };
            let said = if said.is_empty() { said } else { format!("\nThe code said:\n{said}") };
            Ok(Said::Picture(jpeg, format!("{title} at second {second}{said}")))
        }
        "save_design" => {
            if let Some(title) = text("title") {
                work.title = title.to_owned();
            }
            anyhow::ensure!(work.design["layers"].as_array().is_some_and(|l| !l.is_empty()), "the design has no layers yet");
            // Without a picture the wallpaper is as good, only bare in the library.
            let note = match editor::picture(work, &work.design, 2.0, None, 640) {
                Ok((picture, said)) => {
                    work.preview = Some(picture);
                    if said.is_empty() {
                        said
                    } else {
                        format!(" Its code said: {said}.")
                    }
                }
                Err(e) => format!(" It has no preview: {e:#}."),
            };
            let settings = ask("settings", &work.design, &json!({}))?;
            let wanted = json!({"design": work.design, "title": work.title, "description": work.description, "properties": settings});
            let folder = editor::save(work, &server.root, &wanted)?;
            let id = folder.file_name().unwrap_or_default().to_string_lossy();
            Ok(Said::Text(format!("Saved to the library as \"{}\", id \"{id}\".{note} apply_wallpaper shows it.", work.title)))
        }
        _ => anyhow::bail!("unknown tool"),
    }
}

fn start(server: &mut Server, args: &Map<String, Value>) -> Result<Said> {
    let text = |key: &str| args.get(key).and_then(Value::as_str);
    anyhow::ensure!(text("wallpaper").is_none() || text("sample").is_none(), "either \"wallpaper\" or \"sample\", not both");
    let from = text("wallpaper").map(find).transpose()?;
    server.designs.made += 1;
    let number = server.designs.made;
    let dir = server.dir.join(format!("d{number}"));
    let made = editor::begin(from.as_ref().map(|f| f.folder.as_path()), &dir).and_then(|mut work| {
        change(&mut work, if from.is_some() { "wallpaper" } else { "start" }, &Value::Object(args.clone()))?;
        Ok(work)
    });
    let mut work = made.inspect_err(|_| {
        let _ = std::fs::remove_dir_all(&dir);
    })?;
    if let Some(title) = text("title") {
        work.title = title.to_owned();
    }
    let said = json!({
        "design": format!("d{number}"), "width": work.design["width"], "height": work.design["height"], "layers": brief(&work.design),
        "note": if from.is_some() { "This is a copy: saving makes a new wallpaper, the one it is from stays as it is." }
            else { "Nothing is in the library until save_design." },
    });
    server.designs.open.insert(number, work);
    while server.designs.open.len() > MOST {
        if let Some((_, old)) = server.designs.open.pop_first() {
            let _ = std::fs::remove_dir_all(old.dir);
        }
    }
    Ok(Said::Data(said))
}

/// The layers from back to front, shortly.
fn brief(design: &Value) -> Value {
    design["layers"].as_array().into_iter().flatten().map(|l| json!({"id": l["id"], "type": l["type"], "name": l["name"]})).collect()
}

pub fn tools(wallpaper: &Value) -> Vec<Value> {
    let design = json!({"type": "string", "description": "id from start_design"});
    let layer = json!({"type": "string", "description": "id of the layer"});
    let kinds = json!(["image", "video", "text", "clock", "analog", "shape", "particles", "sound", "model", "adjust", "lamp", "path"]);
    let fields = json!({"type": "object", "description": "values by field name, see layer_reference; what is left out keeps its value"});
    let position = json!({"type": "integer", "minimum": 0, "description": "place from back (0) to front"});
    // What can be said about the whole design, and something more.
    let with = |more: Value| {
        let mut all = json!({
            "width": {"type": "integer", "description": "pixels, 1920 at first"},
            "height": {"type": "integer", "description": "pixels, 1080 at first"},
            "background": {"type": "string", "description": "colour like #101426"},
            "fps": {"type": "integer", "enum": [30, 60]},
            "length": {"type": "number", "description": "seconds until the keyframes start over, 1 to 600, 10 at first"},
            "loop": {"type": "string", "enum": ["loop", "mirror", "once", "day"], "description": "how the keyframes play: over again, there and back, once, or with the length stretched over the 24 hours of the clock"},
            "title": {"type": "string"},
            "code": {"type": "string", "description": "JavaScript of the whole wallpaper, like the field \"code\" of a layer but without thisLayer; empty removes it"},
            "sounds": {"type": "array", "items": {"type": "string"}, "description": "sound files (added with add_file) that code plays with engine.playSound(file); an empty list removes them"},
            "settings": {"type": "array", "items": {"type": "object"}, "description": "all settings people get for the wallpaper, like \
                [{\"id\": \"s1\", \"kind\": \"slider\", \"label\": \"Snow\", \"min\": 0, \"max\": 100, \"step\": 1, \"value\": 50}]; kinds: slider, check (value true or false), \
                choice (options: [{\"label\", \"value\"}]), color, text, title (a heading). \"when\": id of a check without which it is hidden. \
                The fields bind and showWhen of a layer use them; an empty list removes them"},
        });
        if let (Some(all), Value::Object(more)) = (all.as_object_mut(), more) {
            all.extend(more);
        }
        all
    };
    vec![
        tool(
            "layer_reference",
            "What layers can do",
            "reads",
            "The types of layers, their fields with defaults, ranges and choices, the keyframe tracks and the samples. \
             Read it before adding layers.",
            json!({"type": {"type": "string", "enum": kinds, "description": "only this type, with every field"}}),
            &[],
        ),
        tool(
            "start_design",
            "Start a design",
            "adds",
            "Begin a wallpaper of layers: an empty one, one from a sample, or a copy of a wallpaper whose \"editable\" is true. \
             Gives the id the other tools of designs need.",
            with(json!({"wallpaper": wallpaper, "sample": {"type": "string", "description": "name of a sample from layer_reference"}})),
            &[],
        ),
        tool(
            "get_design",
            "Read a design",
            "reads",
            "The whole design: its layers from back to front with every value.",
            json!({ "design": design }),
            &["design"],
        ),
        tool(
            "change_design",
            "Change a design",
            "adds",
            "Change the size, background, smoothness, length, title, description, code or sounds.",
            with(json!({"design": design, "description": {"type": "string"}})),
            &["design"],
        ),
        tool(
            "add_layer",
            "Add a layer",
            "adds",
            "Put a new layer in front of the others, or at a position. x and y are its middle.",
            json!({"design": design, "type": {"type": "string", "enum": kinds}, "fields": fields, "position": position}),
            &["design", "type"],
        ),
        tool(
            "change_layer",
            "Change a layer",
            "adds",
            "Change values of a layer, or move it to another position.",
            json!({"design": design, "layer": layer, "fields": fields, "position": position}),
            &["design", "layer"],
        ),
        tool(
            "remove_layer",
            "Remove a layer",
            "adds",
            "Take a layer out of the design. Wallpapers in the library stay as they are.",
            json!({"design": design, "layer": layer}),
            &["design", "layer"],
        ),
        tool(
            "set_keyframes",
            "Set keyframes",
            "adds",
            "Set all the keyframes of one track of a layer; an empty list removes them. \
             Put the first one again at the end so that nothing jumps.",
            json!({
                "design": design, "layer": layer,
                "track": {"type": "string", "description": "place, size, rot, opacity, color, tilt, depth, blur, glow, tone, warp, radius, count, volume, way, curve, or \"fx e1\" for the effect with that id"},
                "keys": {"type": "array", "items": {"type": "object"}, "description":
                    "like [{\"t\": 0, \"x\": 100, \"y\": 500, \"ease\": \"in-out\"}, {\"t\": 5, \"x\": 900, \"y\": 500}]; \
                     t in seconds, ease (the way to the next): linear, in, out, in-out, step (stays, then jumps)"},
            }),
            &["design", "layer", "track", "keys"],
        ),
        tool(
            "add_file",
            "Add a file",
            "adds",
            "Copy a picture (PNG, JPEG, WebP, GIF, BMP), video (MP4, WebM), font, sound (OGG, MP3, WAV) or 3D model (GLB) into the design, from a folder the user allowed.",
            json!({"design": design, "path": {"type": "string", "description": "whole path"}}),
            &["design", "path"],
        ),
        tool(
            "design_picture",
            "Look at a design",
            "reads",
            "A picture of the design at a moment, drawn as the desktop would show it. Look at it before saving.",
            json!({
                "design": design,
                "second": {"type": "number", "description": "the moment, 1 at first"},
                "hour": {"type": "number", "description": "hour of the day, 0 to 24, for layers with dayOn"},
                "width": {"type": "integer", "description": "pixels, 160 to 1920; 960 at first"},
            }),
            &["design"],
        ),
        tool(
            "save_design",
            "Save a design",
            "adds",
            "Save the design to the library as a wallpaper of its own. Saving the same design again updates that wallpaper.",
            json!({"design": design, "title": {"type": "string"}}),
            &["design"],
        ),
    ]
}
