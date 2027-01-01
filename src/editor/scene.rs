// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! scene.rs — a design of the editor as a scene of Wallpaper Engine.
//!
//! The page draws every layer to a PNG with its own player and says where it
//! goes (`editor/export.js`); this writes the files of the scene: `scene.json`,
//! and for each picture a model, a material and a texture. Simple motions
//! become scripts, and particles become particle systems. The folder is not
//! packed, as the projects of Wallpaper Engine's own editor.
//!
//! The editor counts y down and turns with the clock, a scene does neither.

use super::{Work, MAX_JSON};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// How `source` in project.json begins for a scene made here. The rest is the
/// key of the design, so that exporting it again replaces the scene.
const SOURCE: &str = "wallkiln-scene:";
/// Bytes one picture may have.
const MAX_PICTURE: u64 = 128 << 20;
const MOST_OBJECTS: usize = 500;

/// Where the pictures wait until the scene is written.
fn waiting(work: &Work) -> PathBuf {
    work.dir.join("scene")
}

fn is_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 16 && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn take_picture(work: &Work, name: &str, png: &[u8]) -> Result<()> {
    anyhow::ensure!(is_name(name), "bad name of a picture");
    size_of(png)?;
    let dir = waiting(work);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join(name), png)?;
    Ok(())
}

fn size_of(png: &[u8]) -> Result<(u32, u32)> {
    let reader = image::ImageReader::with_format(std::io::Cursor::new(png), image::ImageFormat::Png);
    reader.into_dimensions().context("a layer did not arrive as a picture")
}

/// A number of the request, kept within limits.
fn num(v: &Value, key: &str, or: f64, low: f64, high: f64) -> f64 {
    v[key].as_f64().filter(|n| n.is_finite()).unwrap_or(or).clamp(low, high)
}

fn vec3(x: f64, y: f64, z: f64) -> String {
    format!("{x:.5} {y:.5} {z:.5}")
}

/// `#ff8000` as three numbers from 0 to `most`.
fn color(v: &Value, or: [f64; 3], most: f64) -> String {
    let part = |i: usize| {
        let hex = v.as_str()?.strip_prefix('#').filter(|h| h.len() == 6)?;
        Some(u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()? as f64 / 255.0)
    };
    let c: [f64; 3] = std::array::from_fn(|i| part(i).unwrap_or(or[i]) * most);
    vec3(c[0], c[1], c[2])
}

/// A `.tex` around a PNG file, which Wallpaper Engine takes as it is.
fn texture(png: &[u8], (w, h): (u32, u32)) -> Vec<u8> {
    const CLAMP: u32 = 2;
    const PNG: u32 = 13;
    let mut out = b"TEXV0005\0TEXI0001\0".to_vec();
    let mut put = |numbers: &[u32]| out.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
    // RGBA; the size of the texture and of the picture in it; its colour from afar.
    put(&[0, CLAMP, w, h, w, h, u32::MAX]);
    out.extend(b"TEXB0004\0");
    let mut put = |numbers: &[u32]| out.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
    // One picture, no video; one size of it, not packed.
    put(&[1, PNG, 0, 1, w, h, 0, 0, png.len() as u32]);
    out.extend(png);
    out
}

/// What the motion of a layer changes, and the script for it. The same sums
/// as `place` in player.js.
fn motion(o: &Value) -> Option<(&'static str, String)> {
    let speed = num(o, "speed", 50.0, 0.0, 1000.0) / 50.0;
    let a = num(o, "amount", 50.0, -1000.0, 1000.0) / 50.0;
    // `start` is the value the layer has in the scene.
    let (key, line) = match o["anim"].as_str()? {
        "float" => ("origin", format!("value.y = start.y - Math.sin(t * 1.3) * {:.5};", 24.0 * a)),
        "sway" => ("origin", format!("value.x = start.x + Math.sin(t) * {:.5};", 40.0 * a)),
        "swing" => ("angles", format!("value.z = start.z - Math.sin(t * 1.4) * {:.5};", (0.12 * a).to_degrees())),
        "spin" => ("angles", format!("value.z = start.z - t * {:.5} % 360;", (0.4 * a).to_degrees())),
        "pulse" => ("scale", grows(&format!("1 + Math.sin(t * 2) * {:.5}", 0.06 * a))),
        "zoom" => ("scale", grows(&format!("1 + (0.5 - 0.5 * Math.cos(t * 0.25)) * {:.5}", 0.2 * a))),
        "blink" => ("alpha", format!("value = start * (1 - (0.5 + 0.5 * Math.sin(t * 2.4)) * {:.5});", (0.8 * a).min(1.0))),
        _ => return None,
    };
    let start = if key == "alpha" { "value" } else { "{ x: value.x, y: value.y, z: value.z }" };
    let script = format!(
        "'use strict';\n\nlet start;\n\nexport function init(value) {{\n\tstart = {start};\n\treturn value;\n}}\n\n\
         export function update(value) {{\n\tconst t = engine.runtime * {speed:.5};\n\t{line}\n\treturn value;\n}}\n"
    );
    Some((key, script))
}

fn grows(by: &str) -> String {
    format!("const by = {by};\n\tvalue.x = start.x * by;\n\tvalue.y = start.y * by;")
}

/// `colorBlendMode` of a layer. Adding light is said in its material instead.
fn blend_mode(o: &Value) -> u32 {
    match o["blend"].as_str() {
        Some("multiply") => 2,
        Some("screen") => 7,
        Some("overlay") => 11,
        Some("soft-light") => 12,
        _ => 0,
    }
}

fn material(name: &str, shader: &str, o: &Value) -> Value {
    let blending = if o["blend"] == "lighter" { "additive" } else { "translucent" };
    json!({"passes": [{
        "blending": blending, "combos": {}, "cullmode": "nocull", "depthtest": "disabled", "depthwrite": "disabled",
        "shader": shader, "textures": [name],
    }]})
}

/// Particles of one's own (`particles.js`) as a system of Wallpaper Engine.
fn particles(name: &str, o: &Value) -> Value {
    let life = num(o, "life", 6.0, 0.2, 600.0);
    let count = num(o, "count", 100.0, 1.0, 1500.0).round();
    let (w, h) = (num(o, "w", 1920.0, 1.0, 1e5), num(o, "h", 1080.0, 1.0, 1e5));
    // The width of a particle, from half to all of it. Wallpaper Engine's size is twice the width.
    let width = num(o, "size", 10.0, 0.01, 1e4);
    let fast = num(o, "flow", 50.0, -1e4, 1e4) * 3.0;
    let slowest = fast * (1.0 - num(o, "vary", 50.0, 0.0, 100.0) / 100.0);

    // The box around all the ways they may set out.
    let (dir, half) = (num(o, "dir", 0.0, -3600.0, 3600.0).to_radians(), num(o, "spread", 40.0, 0.0, 360.0).to_radians() / 2.0);
    let ways = (0..=32).map(|i| dir + half * (i as f64 / 16.0 - 1.0)).flat_map(|a| [slowest, fast].map(|v| [a.sin() * v, a.cos() * v]));
    let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
    for v in ways {
        for i in 0..2 {
            low[i] = low[i].min(v[i]);
            high[i] = high[i].max(v[i]);
        }
    }

    let mut emitter = json!({"id": 1, "name": "boxrandom", "rate": count / life, "distancemin": "0 0 0"});
    let (at, far) = match o["from"].as_str().unwrap_or("all") {
        "middle" => ([0.0, 0.0], [0.0, 0.0]),
        "top" => ([0.0, h / 2.0], [w / 2.0, 0.0]),
        "bottom" => ([0.0, -h / 2.0], [w / 2.0, 0.0]),
        "left" => ([-w / 2.0, 0.0], [0.0, h / 2.0]),
        "right" => ([w / 2.0, 0.0], [0.0, h / 2.0]),
        _ => ([0.0, 0.0], [w / 2.0, h / 2.0]),
    };
    emitter["origin"] = vec3(at[0], at[1], 0.0).into();
    emitter["distancemax"] = vec3(far[0], far[1], 0.0).into();
    if o["from"] == "ring" {
        emitter["name"] = "sphererandom".into();
        emitter["directions"] = vec3(1.0, h / w, 0.0).into();
        emitter["distancemin"] = (w * 0.35).into();
        emitter["distancemax"] = (w * 0.35).into();
    }

    let tint = color(&o["color"], [1.0; 3], 255.0);
    let alpha = num(o, "opacity", 100.0, 0.0, 100.0) / 100.0;
    let mut initializer = vec![
        json!({"name": "lifetimerandom", "min": life, "max": life}),
        json!({"name": "sizerandom", "min": width, "max": width * 2.0}),
        json!({"name": "velocityrandom", "min": vec3(low[0], low[1], 0.0), "max": vec3(high[0], high[1], 0.0)}),
        json!({"name": "colorrandom", "min": tint, "max": tint}),
        json!({"name": "alpharandom", "min": alpha, "max": alpha}),
    ];
    let gravity = vec3(0.0, -num(o, "fall", 0.0, -1e4, 1e4) * 3.0, 0.0);
    let mut operator = vec![json!({"name": "movement", "gravity": gravity, "drag": num(o, "slow", 0.0, 0.0, 1e3) / 25.0})];
    if o["fade"] != false {
        operator.push(json!({"name": "alphafade", "fadeintime": 0.125, "fadeouttime": 0.667}));
    }
    let grow = num(o, "sizeEnd", 100.0, 0.0, 1e4) / 100.0;
    if grow != 1.0 {
        operator.push(json!({"name": "sizechange", "starttime": 0, "endtime": 1, "startvalue": 1, "endvalue": grow}));
    }
    let swirl = num(o, "swirl", 0.0, 0.0, 1e4);
    if swirl > 0.0 {
        operator.push(json!({"name": "oscillateposition", "mask": "1 1 0", "scalemin": swirl, "scalemax": swirl,
            "frequencymin": 1.3, "frequencymax": 1.7, "phasemin": 0, "phasemax": std::f64::consts::TAU}));
    }
    let turn = num(o, "turn", 0.0, -1e3, 1e3) / 50.0;
    if turn != 0.0 {
        initializer.push(json!({"name": "rotationrandom", "min": "0 0 0", "max": vec3(0.0, 0.0, std::f64::consts::TAU)}));
        initializer.push(json!({"name": "angularvelocityrandom", "min": vec3(0.0, 0.0, -turn.abs()), "max": vec3(0.0, 0.0, turn.abs())}));
        operator.push(json!({"name": "angularmovement", "drag": 0, "force": "0 0 0"}));
    }
    // A trail is as long as the way done in its time, for a particle of middle size.
    let trail = num(o, "trail", 0.0, 0.0, 1e4) / 1000.0;
    let renderer = if trail > 0.0 {
        json!({"id": 2, "name": "spritetrail", "length": trail / (width * 0.75), "maxlength": 1000})
    } else {
        json!({"id": 2, "name": "sprite"})
    };
    json!({
        "material": format!("materials/{name}.json"), "maxcount": count as u32, "starttime": life.ceil() as u32,
        "emitter": [emitter], "initializer": initializer, "operator": operator, "renderer": [renderer],
    })
}

/// Write the scene that `request` describes into `to`, with the pictures of `from`.
fn write(request: &Value, from: &Path, to: &Path) -> Result<()> {
    let (width, height) = (num(request, "width", 1920.0, 16.0, 16384.0), num(request, "height", 1080.0, 16.0, 16384.0));
    let wanted = request["objects"].as_array().context("no layers")?;
    anyhow::ensure!(!wanted.is_empty(), "nothing in this wallpaper can go into a scene");
    anyhow::ensure!(wanted.len() <= MOST_OBJECTS, "too many layers");
    for folder in ["models", "materials", "particles"] {
        std::fs::create_dir_all(to.join(folder))?;
    }
    let save = |name: String, v: &Value| -> Result<()> { Ok(std::fs::write(to.join(name), serde_json::to_string_pretty(v)?)?) };

    let mut objects = Vec::new();
    for (i, o) in wanted.iter().enumerate() {
        let name = o["picture"].as_str().filter(|n| is_name(n)).context("a layer without a picture")?;
        let png = std::fs::read(from.join(name)).with_context(|| format!("the picture {name} did not arrive"))?;
        let size = size_of(&png)?;
        std::fs::write(to.join(format!("materials/{name}.tex")), texture(&png, size))?;

        let mut object = json!({
            "id": i + 1,
            "name": o["name"].as_str().unwrap_or("").chars().take(200).collect::<String>(),
            "origin": vec3(num(o, "x", 0.0, -1e6, 1e6), height - num(o, "y", 0.0, -1e6, 1e6), 0.0),
            "angles": vec3(0.0, 0.0, -num(o, "rot", 0.0, -1e6, 1e6).to_radians()),
            "scale": vec3(1.0, 1.0, 1.0),
            "parallaxDepth": "0.00000 0.00000",
            "visible": true,
        });
        if o["kind"] == "particles" {
            save(format!("materials/{name}.json"), &material(name, "genericparticle", o))?;
            save(format!("particles/{name}.json"), &particles(name, o))?;
            object["particle"] = format!("particles/{name}.json").into();
        } else {
            // Wallpaper Engine draws a layer with genericimage2 opaque, whatever its `alpha` says.
            save(format!("materials/{name}.json"), &material(name, "genericimage4", o))?;
            save(format!("models/{name}.json"), &json!({"autosize": true, "material": format!("materials/{name}.json")}))?;
            object["image"] = format!("models/{name}.json").into();
            object["size"] = format!("{:.5} {:.5}", size.0 as f64, size.1 as f64).into();
            let shrunk = |key: &str, pixels: u32| num(o, key, pixels as f64, 0.01, 1e6) / pixels as f64;
            object["scale"] = vec3(shrunk("w", size.0), shrunk("h", size.1), 1.0).into();
            object["alignment"] = "center".into();
            object["alpha"] = (num(o, "opacity", 100.0, 0.0, 100.0) / 100.0).into();
            object["brightness"] = 1.0.into();
            object["color"] = vec3(1.0, 1.0, 1.0).into();
            object["colorBlendMode"] = blend_mode(o).into();
        }
        if let Some((key, script)) = motion(o).filter(|(key, _)| !object[*key].is_null()) {
            object[key] = json!({"script": script, "value": object[key]});
        }
        objects.push(object);
    }
    let scene = json!({
        "camera": {"center": "0.00000 0.00000 -1.00000", "eye": "0.00000 0.00000 0.00000", "up": "0.00000 1.00000 0.00000"},
        "general": {
            "ambientcolor": "0.30000 0.30000 0.30000", "skylightcolor": "0.30000 0.30000 0.30000",
            "bloom": false, "cameraparallax": false, "camerashake": false, "camerafade": true,
            "clearcolor": color(&request["background"], [0.0; 3], 1.0), "clearenabled": true,
            "orthogonalprojection": {"width": width.round() as u32, "height": height.round() as u32},
        },
        "objects": objects,
        "version": 0,
    });
    save("scene.json".into(), &scene)
}

/// Write the scene into the library; its folder. The design stays as it is.
fn export(work: &Work, root: &Path, request: &Value) -> Result<PathBuf> {
    let title = request["title"].as_str().map(str::trim).filter(|t| !t.is_empty()).unwrap_or("My wallpaper");
    let mut project = json!({
        "title": title,
        "description": request["description"].as_str().unwrap_or(""),
        "type": "scene",
        "file": "scene.json",
        "source": format!("{SOURCE}{}", work.source.trim_start_matches(super::SOURCE)),
        "general": {"properties": {}},
    });
    let tags = super::tags_of(&request["tags"]);
    if !tags.is_empty() {
        project["tags"] = tags.into();
    }
    if let Some(license) = request["license"].as_str().map(str::trim).filter(|l| !l.is_empty()) {
        project["license"] = license.chars().take(200).collect::<String>().into();
    }
    if work.from_workshop {
        project["made_from_workshop"] = true.into();
    }
    if work.preview.is_some() {
        project["preview"] = "preview.jpg".into();
    }
    let from = waiting(work);
    let folder = crate::library::write_wallpaper(root, None, &super::folder_name(title), project["source"].as_str().unwrap_or(""), |to| {
        write(request, &from, to)?;
        if let Some(picture) = &work.preview {
            std::fs::write(to.join("preview.jpg"), picture)?;
        }
        std::fs::write(to.join("project.json"), serde_json::to_string_pretty(&project)?)?;
        Ok(())
    });
    let _ = std::fs::remove_dir_all(&from);
    folder
}

/// The requests of the page about scenes; `None` for others.
pub fn post(
    server: &super::Server,
    reader: &mut std::io::BufReader<std::net::TcpStream>,
    route: &str,
    request: &super::Request,
) -> Option<Result<Value>> {
    let mut answer = || -> Result<Value> {
        if route == "scene-picture" {
            let name = request.query.strip_prefix("name=").context("no name")?;
            let png = super::body(reader, request.length, MAX_PICTURE)?;
            take_picture(&super::lock(&server.work), name, &png)?;
            return Ok(json!({}));
        }
        let wanted: Value = serde_json::from_slice(&super::body(reader, request.length, MAX_JSON)?)?;
        let folder = export(&super::lock(&server.work), &server.root, &wanted)?;
        super::tell(&format!("saved {}", folder.display()));
        Ok(json!({"folder": folder.file_name().unwrap_or_default().to_string_lossy()}))
    };
    matches!(route, "scene-picture" | "scene").then(&mut answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32, color: [u8; 4]) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(w, h, image::Rgba(color)).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn work(tag: &str) -> (Work, PathBuf) {
        let base = std::env::temp_dir().join(format!("wallkiln-scene-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("library")).unwrap();
        let work = super::super::begin(None, &base.join("work").join("1")).unwrap();
        (work, base)
    }

    #[test]
    fn a_design_becomes_a_scene_that_is_read_back() {
        let (work, base) = work("read");
        take_picture(&work, "p1", &png(40, 20, [255, 0, 0, 255])).unwrap();
        take_picture(&work, "p2", &png(8, 8, [255, 255, 255, 255])).unwrap();
        let request = json!({"title": "Sky: one", "width": 200, "height": 100, "background": "#0000ff", "objects": [
            {"kind": "picture", "name": "Moon", "picture": "p1", "x": 50, "y": 30, "w": 20, "h": 10, "rot": 90, "opacity": 50, "blend": "screen", "anim": "none"},
            {"kind": "particles", "name": "Snow", "picture": "p2", "x": 100, "y": 50, "w": 200, "h": 100, "count": 60, "life": 6, "blend": "lighter"},
        ]});
        let root = base.join("library");
        let folder = export(&work, &root, &request).unwrap();
        let settings = crate::we::Settings::default();
        let scene = crate::pkg::read_pkg(&crate::compose::package_path(&folder), &settings).unwrap();
        assert_eq!((scene.canvas_width, scene.canvas_height, scene.layers.len(), scene.total_objects), (200, 100, 1, 2));
        let moon = &scene.layers[0];
        assert_eq!((moon.x, moon.y, moon.size, moon.scale_x, moon.opacity), (50.0, 70.0, Some((40.0, 20.0)), 0.5, 0.5), "y counts up");
        assert!((moon.angle_z + std::f32::consts::FRAC_PI_2).abs() < 1e-4, "turned with the clock");
        // Another shader of Wallpaper Engine would ignore the opacity.
        let material: Value = serde_json::from_slice(&std::fs::read(folder.join("materials/p1.json")).unwrap()).unwrap();
        assert_eq!(material["passes"][0]["shader"], "genericimage4");
        let picture = crate::tex::decode_tex(&folder.join("materials/p1.tex")).unwrap().to_rgba8();
        assert_eq!((picture.dimensions(), picture.get_pixel(3, 3).0), ((40, 20), [255, 0, 0, 255]));
        assert!(crate::support::scene_gaps(&folder).is_empty(), "{:?}", crate::support::scene_gaps(&folder));

        // Exported again it is the same wallpaper, and the design is another one.
        take_picture(&work, "p1", &png(4, 4, [0, 0, 0, 255])).unwrap();
        let mut again = request.clone();
        again["objects"].as_array_mut().unwrap().truncate(1);
        assert_eq!(export(&work, &root, &again).unwrap(), folder);
        assert!(!folder.join("particles/p2.json").exists());
        let project = crate::library::read_project(&folder).unwrap();
        assert_eq!((&project["type"], &project["title"]), (&json!("scene"), &json!("Sky: one")));
        assert!(!project["source"].as_str().unwrap().starts_with(crate::editor::SOURCE));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn what_is_wrong_is_refused_and_leaves_nothing() {
        let (work, base) = work("wrong");
        assert!(take_picture(&work, "../p1", &png(1, 1, [0; 4])).is_err());
        assert!(take_picture(&work, "p1", b"no picture").is_err());
        let root = base.join("library");
        assert!(export(&work, &root, &json!({"title": "A", "objects": []})).is_err());
        assert!(export(&work, &root, &json!({"title": "A", "objects": [{"picture": "p9"}]})).is_err());
        assert!(crate::library::folders_of(&root).is_empty());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn motions_move_as_in_the_editor() {
        let at = |anim: &str, value: &str, time: f64| -> Value {
            let (_, script) = motion(&json!({"anim": anim, "speed": 100, "amount": 25})).unwrap();
            let runtime = rquickjs::Runtime::new().unwrap();
            let context = rquickjs::Context::full(&runtime).unwrap();
            context.with(|ctx| {
                let source = script.replace("export ", "").replace("'use strict';", "");
                // `update` gets the value it gave before, so nothing may add up.
                let code = format!("const engine = {{ runtime: {time} }};\n{source}\nlet v = init({value}); v = update(v); v = update(v); JSON.stringify(v)");
                let text: String = ctx.eval(code).unwrap();
                serde_json::from_str(&text).unwrap()
            })
        };
        let near = |v: &Value, want: f64| assert!((v.as_f64().unwrap() - want).abs() < 1e-3, "{v} is not {want}");
        let place = "{ x: 10, y: 20, z: 0 }";
        near(&at("float", place, 0.7)["y"], 20.0 - (1.4f64 * 1.3).sin() * 12.0);
        near(&at("sway", place, 0.7)["x"], 10.0 + 1.4f64.sin() * 20.0);
        near(&at("spin", place, 0.7)["z"], -(1.4f64 * 0.2).to_degrees());
        near(&at("pulse", place, 0.7)["y"], 20.0 * (1.0 + 2.8f64.sin() * 0.03));
        near(&at("blink", "0.5", 0.7), 0.5 * (1.0 - (0.5 + 0.5 * (1.4f64 * 2.4).sin()) * 0.4));
        assert!(motion(&json!({"anim": "none"})).is_none());
    }

    #[test]
    fn particles_go_where_the_editor_sends_them() {
        let own =
            json!({"count": 60, "life": 6, "dir": 180, "spread": 0, "flow": 50, "vary": 50, "from": "top", "w": 200, "h": 100, "size": 10});
        let p = particles("p1", &own);
        assert_eq!((&p["emitter"][0]["rate"], &p["emitter"][0]["origin"]), (&json!(10.0), &json!("0.00000 50.00000 0.00000")));
        let speeds = crate::we::numbers(&p["initializer"][2]["min"]);
        assert!((speeds[1] + 150.0).abs() < 0.01, "downwards is negative: {speeds:?}");
        assert!((crate::we::numbers(&p["initializer"][2]["max"])[1] + 75.0).abs() < 0.01);
        let system = crate::particles::System::new(p, &json!({}), 1, false).unwrap();
        let mut sprites = Vec::new();
        system.sprites(30.0, &mut sprites);
        assert!((55..=61).contains(&sprites.len()), "{}", sprites.len());
        assert!(sprites.iter().all(|s| s.pos[1] <= 50.0 && (5.0..=10.0).contains(&s.size[0])));
    }
}
