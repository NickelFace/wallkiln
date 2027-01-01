// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! support.rs — what of a scene WallKiln does not show.
//!
//! The library marks a scene "partial" only when it uses something WallKiln
//! cannot do: particle motions the simulation does not know, child systems of
//! an unknown kind, parts of Wallpaper Engine's script language that are
//! missing here; and, where scenes are not drawn live, reaction to sound, to
//! the mouse and scripts that need them. This is read from the scene's files without
//! drawing anything, so it is cheap enough for every card of the library.

use crate::compose::package_path;
use crate::puppet::Puppet;
use crate::skeleton::Skeleton;
use crate::we::{plain, Files};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

/// Particle steps `particles.rs` carries out; others are left out of the video.
const PARTICLE_STEPS: &[&str] = &[
    // emitters
    "sphererandom",
    "boxrandom",
    "layerimage",
    "layerpath",
    // initializers
    "lifetimerandom",
    "sizerandom",
    "colorrandom",
    "alpharandom",
    "velocityrandom",
    "rotationrandom",
    "angularvelocityrandom",
    "turbulentvelocityrandom",
    "mapsequencearoundcontrolpoint",
    "mapsequencebetweencontrolpoints",
    "hsvcolorrandom",
    "colorlist",
    "positionoffsetrandom",
    "remapinitialvalue",
    "inheritinitialvaluefromevent",
    "inheritcontrolpointvelocity",
    // operators
    "movement",
    "alphafade",
    "sizechange",
    "oscillatealpha",
    "oscillateposition",
    "angularmovement",
    "alphachange",
    "colorchange",
    "turbulence",
    "controlpointattract",
    "vortex",
    "oscillatesize",
    "vortex_v2",
    "remapvalue",
    "reducemovementnearcontrolpoint",
    "capvelocity",
    "maintaindistancetocontrolpoint",
    "maintaindistancebetweencontrolpoints",
    "inheritvaluefromevent",
    "collisionplane",
    "collisionsphere",
    "collisionquad",
    "collisionbounds",
    "collisionmodel",
    "collisionmodelstatic",
    "boids",
    "movementpath",
    "forcepath",
    // renderers
    "sprite",
    "spritetrail",
    "ropetrail",
    "rope",
];

fn shown(v: &Value) -> bool {
    plain(v).as_bool().unwrap_or(true)
}

/// What the scene in `folder` uses that WallKiln leaves out, one line per
/// kind. Empty when everything is shown. Reaction to sound and to the mouse
/// is shown when Plasma can draw the scene live.
pub fn scene_gaps(folder: &Path) -> Vec<String> {
    let (mut gaps, _) = analyse(folder);
    if crate::plasma::live_ready() {
        gaps.retain(|g| !g.starts_with(SOUND) && !g.starts_with(MOUSE) && !g.starts_with(SCRIPTS));
    }
    gaps
}

/// What the web page in `folder` asks Wallpaper Engine for that it does not
/// get here, one line per kind. The internet is closed to pages on purpose and
/// is not counted.
pub fn page_gaps(folder: &Path) -> Vec<String> {
    let mut asked = BTreeSet::new();
    page_requests(folder, 0, &mut asked);
    if crate::plasma::live_ready() {
        asked.retain(|a| *a != PAGE_SOUND && *a != PAGE_MEDIA);
    }
    #[cfg(windows)]
    if crate::plasma::web_sound_ready() {
        asked.remove(PAGE_SOUND);
    }
    if crate::plasma::web_guard_ready() {
        asked.remove(PAGE_NETWORK);
    }
    asked.into_iter().map(str::to_owned).collect()
}

const PAGE_SOUND: &str = "web page: hears silence instead of the music";
const PAGE_MEDIA: &str = "web page: does not see what the media player plays";
const PAGE_NETWORK: &str = "web page: cannot reach the internet (weather, lyrics, web fonts); qt6-webengine-dev lets it";

/// A page that loads something from the internet: a script that fetches an
/// address written in its code, or a tag or stylesheet that loads one.
/// Addresses in comments (licences, credits) have no quote before them, and
/// the ones libraries name (XML namespaces, their own documentation) load nothing.
fn uses_network(text: &str) -> bool {
    const NAMES_ONLY: [&str; 9] = [
        "w3.org",
        "www.w3.org",
        "schema.org",
        "purl.org",
        "ns.adobe.com",
        "github.com",
        "angular.io",
        "reactjs.org",
        "developer.mozilla.org",
    ];
    let lower = text.to_ascii_lowercase();
    let hosts = |after: &str| -> Vec<String> {
        lower
            .match_indices(after)
            .map(|(at, m)| {
                lower[at + m.len()..].split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')).next().unwrap_or("").to_owned()
            })
            .filter(|h| h.contains('.') && !NAMES_ONLY.contains(&h.as_str()))
            .collect()
    };
    let loads =
        ["src=\"", "src='", "<link href=\"", "href=\"", "@import url(\"", "@import url('", "@import url(", "@import \"", "@import '"];
    let tag_loads = loads.iter().any(|l| {
        ["https://", "http://"].iter().any(|scheme| {
            let pattern = format!("{l}{scheme}");
            lower.match_indices(&pattern).any(|(at, _)| {
                // A plain link (<a href>) is followed by the user, not loaded.
                let tag = &lower[lower[..at].rfind('<').unwrap_or(at)..at];
                !(tag.starts_with("<a ") || tag.starts_with("<a\n")) && !hosts(&pattern).is_empty()
            })
        })
    });
    let fetches = ["fetch(", "new xmlhttprequest", "new websocket(", "$.ajax", "$.get", "axios"];
    let quoted = ["\"https://", "'https://", "`https://", "\"http://", "'http://", "`http://", "\"wss://", "'wss://", "`wss://"];
    tag_loads || (fetches.iter().any(|f| lower.contains(f)) && quoted.iter().any(|q| !hosts(q).is_empty()))
}

/// Read the scripts of a page for the parts of Wallpaper Engine they call.
fn page_requests(dir: &Path, depth: u32, asked: &mut BTreeSet<&'static str>) {
    /// Larger ones are libraries or data.
    const MOST: u64 = 8 << 20;
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (path, Ok(kind)) = (entry.path(), entry.file_type()) else { continue };
        if kind.is_dir() && depth < 8 {
            page_requests(&path, depth + 1, asked);
        }
        let script = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| ["js", "mjs", "html", "htm", "css"].contains(&e.to_lowercase().as_str()));
        if !kind.is_file() || !script || entry.metadata().is_ok_and(|m| m.len() > MOST) {
            continue;
        }
        let Ok(text) = std::fs::read(&path) else { continue };
        let text = String::from_utf8_lossy(&text);
        for (word, gap) in [
            ("wallpaperRegisterAudioListener", PAGE_SOUND),
            ("wallpaperRegisterMedia", PAGE_MEDIA),
            // In Plasma the page gets the files of the folder the user chose.
            #[cfg(windows)]
            ("wallpaperRequestRandomFileForProperty", "web page: cannot take random files from a folder"),
        ] {
            if text.contains(word) {
                asked.insert(gap);
            }
        }
        if uses_network(&text) {
            asked.insert(PAGE_NETWORK);
        }
    }
}

/// Whether the scene in `folder` changes with the sound that is playing, the
/// mouse, the time of day or the media player, so that it is better drawn
/// live than as a video.
pub fn drawn_live(folder: &Path) -> bool {
    analyse(folder).1
}

/// Whether scripts of the scene do what no video can show: tell the time,
/// take clicks, follow the media player.
#[cfg(windows)]
pub fn scripts_need_live(folder: &Path) -> bool {
    analyse(folder).0.iter().any(|g| g.starts_with(SCRIPTS))
}

/// Whether the scene has sounds that are heard from their places, which a video with sounds beside it
/// cannot do.
#[cfg(windows)]
pub fn places_sounds(folder: &Path) -> bool {
    let root = crate::pkg::read_entries_where(&package_path(folder), |n| n.ends_with("scene.json")).ok();
    let files = root.map(|pkg| Files { pkg, assets: None, settings: Default::default() });
    let root = files.and_then(|f| f.json("scene.json").or_else(|| f.json("gifscene.json")));
    root.is_some_and(|r| !crate::sound::spatial(&r).is_empty())
}

const SOUND: &str = "reacts to sound";
const MOUSE: &str = "follows the mouse:";
const SCRIPTS: &str = "scripts that need the live scene:";

/// What in a script cannot be known when a video is made.
const LIVE_ONLY: &[&str] = &[
    "function cursor",
    "function media",
    "registerAudioBuffers",
    "input.",
    "localStorage",
    "openUserShortcut",
    "createLayer",
    "getHours",
    "getMinutes",
    "getDate(",
    "getDay",
    "getMonth",
];

/// Whether the scene has something earlier versions left out of its video:
/// scripts, text, blend modes, layers used as masks.
pub fn was_incomplete(folder: &Path) -> bool {
    let Ok(pkg) = crate::pkg::read_entries_where(&package_path(folder), |n| n.ends_with(".json")) else { return false };
    let files = Files { pkg, assets: None, settings: Default::default() };
    let Some(root) = files.json("scene.json").or_else(|| files.json("gifscene.json")) else { return false };
    root["objects"].as_array().into_iter().flatten().any(|o| {
        let clock = crate::clock::is_clock(o);
        !clock && (crate::script::has_scripts(o) || !o["text"].is_null())
            || crate::script::has_animations(o)
            || o["shape"] == "quad"
            || crate::we::numbers(&o["colorBlendMode"]).first().is_some_and(|m| *m != 0.0)
    })
}

fn analyse(folder: &Path) -> (Vec<String>, bool) {
    // Pictures and sounds are not needed, and they are most of a package: the start of a picture says
    // whether it is a video. Headers are needed, for `#include`.
    let wanted = |name: &str| match name {
        n if n.ends_with(".tex") => crate::tex::HEAD,
        n if [".json", ".frag", ".vert", ".h", ".mdl"].iter().any(|e| n.ends_with(e)) => usize::MAX,
        _ => 0,
    };
    let Ok(pkg) = crate::pkg::read_starts(&package_path(folder), wanted) else {
        return (vec!["the scene package cannot be read".into()], false);
    };
    let files = Files { pkg, assets: crate::library::wallpaper_engine_assets(), settings: Default::default() };
    let Some(root) = files.json("scene.json").or_else(|| files.json("gifscene.json")) else {
        return (vec!["scene.json cannot be read".into()], false);
    };

    let mut sound = BTreeSet::new();
    let mut mouse = BTreeSet::new();
    let mut scripts = BTreeSet::new();
    let mut missing = BTreeSet::new();
    let mut motions = BTreeSet::new();
    let mut children = BTreeSet::new();
    let mut videos = BTreeSet::new();
    let mut skeletons = BTreeSet::new();
    let mut swinging = BTreeSet::new();
    let mut effects = BTreeSet::new();

    if plain(&root["general"]["cameraparallax"]).as_bool() == Some(true) {
        mouse.insert("camera parallax".to_owned());
    }
    // What scripts give the scene themselves is not missing when others read it.
    let given = crate::script::given_by_scripts(&root);

    // Scripts may sit on the scene's own settings, such as the strength of its bloom.
    let mut found = Vec::new();
    find_scripts(&root["general"], &mut found);
    for script in found {
        missing.extend(crate::script::missing(script));
        if LIVE_ONLY.iter().any(|w| script.contains(w)) {
            scripts.insert("the scene".to_owned());
        }
    }

    for (index, object) in root["objects"].as_array().into_iter().flatten().enumerate() {
        // A layer without a name goes by its file.
        let file = ["image", "particle", "model", "sound"]
            .iter()
            .find_map(|k| object[*k].as_str())
            .map(|f| Path::new(f).file_stem().map_or(f.to_owned(), |s| s.to_string_lossy().into_owned()));
        let name = object["name"]
            .as_str()
            .filter(|n| !n.trim().is_empty())
            .map(str::to_owned)
            .or(file)
            .unwrap_or_else(|| format!("layer {}", index + 1));

        // A clock is also drawn over the video, by the plugin. Scripts of
        // hidden layers run as well.
        if !crate::clock::is_clock(object) {
            let mut found = Vec::new();
            find_scripts(object, &mut found);
            for script in found {
                missing.extend(crate::script::missing(script));
                if LIVE_ONLY.iter().any(|w| script.contains(w)) {
                    scripts.insert(name.clone());
                }
            }
        }
        if !shown(&object["visible"]) {
            continue;
        }

        // Shaders the object draws with, and the combos chosen for them.
        let mut shaders: Vec<(String, HashMap<String, i64>)> = Vec::new();
        let mut video = false;
        if let Some(model) = object["image"].as_str().and_then(|m| files.json(m)) {
            if let Some(m) = model["material"].as_str() {
                material_shaders(&files, m, &Value::Null, &mut shaders);
                video |= material_has_video(&files, m);
            }
            if let Some(data) = model["puppet"].as_str().and_then(|p| files.get(p)) {
                match Puppet::read(&data) {
                    Ok(p) if p.skeleton.chains => drop(swinging.insert(name.clone())),
                    Err(_) if crate::model::has_animations(&data) => drop(skeletons.insert(name.clone())),
                    _ => {}
                }
            }
        }
        for effect in object["effects"].as_array().into_iter().flatten() {
            if !shown(&effect["visible"]) {
                continue;
            }
            let Some(def) = effect["file"].as_str().and_then(|f| files.json(f)) else { continue };
            // Scenes count passes without commands.
            let mut i = 0;
            for pass in def["passes"].as_array().into_iter().flatten() {
                if let Some(m) = pass["material"].as_str() {
                    material_shaders(&files, m, &effect["passes"][i]["combos"], &mut shaders);
                    video |= material_has_video(&files, m) || names_video(&files, &effect["passes"][i]["textures"]);
                    i += 1;
                } else if !matches!(pass["command"].as_str(), Some("copy" | "swap")) {
                    // `animate.rs` leaves the whole effect out.
                    effects.insert(name.clone());
                }
            }
        }
        if let Some(model) = object["model"].as_str().filter(|m| m.ends_with(".mdl")) {
            for m in mdl_materials(&files, model) {
                material_shaders(&files, &m, &Value::Null, &mut shaders);
                video |= material_has_video(&files, &m);
            }
            let data = files.get(model).unwrap_or_default();
            match Skeleton::read(&data) {
                Ok(Some(s)) if s.chains => drop(swinging.insert(name.clone())),
                Err(_) if crate::model::has_animations(&data) => drop(skeletons.insert(name.clone())),
                _ => {}
            }
        }
        if let Some(def) = object["particle"].as_str().and_then(|p| files.json(p)) {
            if let Some(m) = def["material"].as_str() {
                material_shaders(&files, m, &Value::Null, &mut shaders);
                video |= material_has_video(&files, m);
            }
            // A control point linked to the mouse moves with it, and so does an emitter that sits on it.
            let held = |c: &Value| c["flags"].as_i64().unwrap_or(0) & 1 != 0 || c["locktopointer"] == true;
            if crate::particles::follows_mouse(&def) || def["controlpoint"].as_array().into_iter().flatten().any(held) {
                mouse.insert(name.clone());
            }
            // Emitters may put particles out with the sound.
            if def["emitter"][0]["audioprocessingmode"].as_i64().is_some_and(|m| (1..=3).contains(&m)) {
                sound.insert(name.clone());
            }
            // Child systems of a kind not known are not drawn.
            if def["children"].as_array().into_iter().flatten().any(|c| crate::particles::Spawn::from_type(c["type"].as_str()).is_none()) {
                children.insert(name.clone());
            }
            for group in ["emitter", "initializer", "operator", "renderer"] {
                for step in def[group].as_array().into_iter().flatten() {
                    if let Some(s) = step["name"].as_str().filter(|s| !PARTICLE_STEPS.contains(s) || !crate::remap::carried_out(step)) {
                        motions.insert(s.to_owned());
                    }
                }
            }
        }
        if video {
            videos.insert(name.clone());
        }
        for (shader, combos) in &shaders {
            let source =
                ["vert", "frag"].iter().filter_map(|e| files.shader(&format!("shaders/{shader}.{e}"))).collect::<Vec<_>>().join("\n");
            if source.contains("g_AudioSpectrum") && combo_on(&source, combos, "AUDIOPROCESSING") {
                sound.insert(name.clone());
            }
            if source.contains("g_PointerPosition") {
                mouse.insert(name.clone());
            }
        }
    }

    // A camera with several flights takes minutes to come back to the first one.
    let tours = plain(&root["general"]["orthogonalprojection"]).is_null() && crate::animate::flights(&files, &root) > 1;
    let mut cameras = root["objects"].as_array().into_iter().flatten().filter(|o| crate::script::is_camera(o));
    let tours = tours
        || cameras.any(|o| {
            let paths = crate::animate::camera_paths(&files, o);
            paths.len() > 1 || paths.iter().any(|p| p.to_string().contains("timeofday"))
        });
    let reacts = !sound.is_empty()
        || !mouse.is_empty()
        || !scripts.is_empty()
        || tours
        || crate::script::follows_the_day(&root)
        // Sounds heard from their places need the places as they are.
        || crate::sound::can_place() && !crate::sound::spatial(&root).is_empty();
    missing.retain(|name| !given.contains(name));
    let mut gaps = Vec::new();
    let mut line = |what: &str, names: BTreeSet<String>| {
        if !names.is_empty() {
            gaps.push(format!("{what}: {}", short_list(&names)));
        }
    };
    line(SOUND, sound);
    line(MOUSE.trim_end_matches(':'), mouse);
    line(SCRIPTS.trim_end_matches(':'), scripts);
    line("missing for its scripts", missing);
    line("particle motions left out", motions);
    line("child particle systems left out", children);
    line("videos inside the scene left out", videos);
    line("movement of a skeleton left out", skeletons);
    line("ropes and limbs of bones that reach for a point only follow the others", swinging);
    line("effects left out", effects);
    (gaps, reacts)
}

/// The kinds of line that `analyse` and `page_gaps` give, in English.
const LINES: [&str; 9] = [
    SOUND,
    "follows the mouse",
    "scripts that need the live scene",
    "missing for its scripts",
    "particle motions left out",
    "child particle systems left out",
    "videos inside the scene left out",
    "movement of a skeleton left out",
    "effects left out",
];
const WHOLE: [&str; 6] = [
    PAGE_SOUND,
    PAGE_MEDIA,
    PAGE_NETWORK,
    "web page: cannot take random files from a folder",
    "the scene package cannot be read",
    "scene.json cannot be read",
];

/// A line of `scene_gaps` or `page_gaps` in WallKiln's language. The lines
/// stay English inside, where they are compared; names of layers and of
/// script calls are kept as they are.
pub fn said(gap: &str) -> String {
    said_in(crate::i18n::current(), gap)
}

fn said_in(code: &str, gap: &str) -> String {
    let t = |english: &'static str| crate::i18n::t_in(code, english);
    if let Some(whole) = WHOLE.iter().find(|w| **w == gap) {
        return t(whole).to_owned();
    }
    for kind in LINES {
        let Some(names) = gap.strip_prefix(kind).and_then(|r| r.strip_prefix(": ")) else { continue };
        let (names, more) = match names.rsplit_once(" and ").and_then(|(n, m)| Some((n, m.strip_suffix(" more")?.parse::<usize>().ok()?))) {
            Some((n, more)) => (n, Some(more)),
            None => (names, None),
        };
        let mut out = names
            .split(", ")
            .map(|n| match n.strip_prefix("layer ").and_then(|i| i.parse::<usize>().ok()) {
                Some(i) => t("layer {n}").replace("{n}", &i.to_string()),
                None if n == "camera parallax" => t("camera parallax").to_owned(),
                None => n.to_owned(),
            })
            .collect::<Vec<_>>()
            .join(", ");
        if let Some(more) = more {
            out.push_str(&t(" and {n} more").replace("{n}", &more.to_string()));
        }
        return format!("{}: {out}", t(kind));
    }
    gap.to_owned()
}

/// At most three names, then how many more.
fn short_list(names: &BTreeSet<String>) -> String {
    let mut s = names.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    if names.len() > 3 {
        s.push_str(&format!(" and {} more", names.len() - 3));
    }
    s
}

pub fn find_scripts<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    match v {
        Value::Object(map) => {
            for (k, x) in map {
                match (k.as_str(), x) {
                    ("script", Value::String(s)) => out.push(s),
                    _ => find_scripts(x, out),
                }
            }
        }
        Value::Array(list) => list.iter().for_each(|x| find_scripts(x, out)),
        _ => {}
    }
}

/// Shaders of a material, with the material's combos under those of the scene.
fn material_shaders(files: &Files, material: &str, scene_combos: &Value, out: &mut Vec<(String, HashMap<String, i64>)>) {
    let Some(def) = files.json(material) else { return };
    for pass in def["passes"].as_array().into_iter().flatten() {
        let Some(shader) = pass["shader"].as_str() else { continue };
        let mut combos = HashMap::new();
        for c in [&pass["combos"], scene_combos] {
            for (k, v) in c.as_object().into_iter().flatten() {
                if let Some(n) = v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())) {
                    combos.insert(k.to_uppercase(), n);
                }
            }
        }
        out.push((shader.to_owned(), combos));
    }
}

/// Whether a material takes one of its pictures from a video that cannot be played.
fn material_has_video(files: &Files, material: &str) -> bool {
    files.json(material).is_some_and(|def| def["passes"].as_array().into_iter().flatten().any(|p| names_video(files, &p["textures"])))
}

/// Whether one of the textures in a list is a video that cannot be played.
fn names_video(files: &Files, textures: &Value) -> bool {
    let names = textures.as_array().into_iter().flatten().filter_map(Value::as_str);
    names
        .into_iter()
        .any(|t| files.get(&format!("materials/{t}.tex")).is_some_and(|d| crate::tex::is_video(&d) && crate::tex::video_part(&d).is_none()))
}

/// Whether a combo is on: as chosen, or else the shader's own default. A
/// shader that has no such combo always does what it does.
fn combo_on(source: &str, chosen: &HashMap<String, i64>, combo: &str) -> bool {
    if let Some(&n) = chosen.get(combo) {
        return n != 0;
    }
    let declared = source.lines().filter(|l| l.contains("[COMBO]")).find_map(|l| {
        let json: Value = serde_json::from_str(&l[l.find('{')?..]).ok()?;
        (json["combo"].as_str()? == combo).then(|| json["default"].as_i64().unwrap_or(0))
    });
    declared.is_none_or(|n| n != 0)
}

/// Materials a `.mdl` model names inside its binary data.
fn mdl_materials(files: &Files, model: &str) -> Vec<String> {
    let Some(data) = files.get(model) else { return Vec::new() };
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = find(&data[at..], b"materials/").map(|i| at + i) {
        let end = data[start..].iter().position(|&b| b == 0 || !b.is_ascii_graphic()).map_or(data.len(), |i| start + i);
        let name = String::from_utf8_lossy(&data[start..end]).into_owned();
        if name.ends_with(".json") && !found.contains(&name) {
            found.push(name);
        }
        at = end.max(start + 1);
    }
    found
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    #[test]
    fn reasons_are_said_in_the_language_and_compared_in_english() {
        let mouse = super::said_in("ru", "follows the mouse: camera parallax, Fish, layer 4 and 2 more");
        let page = super::said_in("ru", super::PAGE_MEDIA);
        let other = super::said_in("ru", "something new: x");
        assert_eq!(mouse, "следит за мышью: параллакс камеры, Fish, слой 4 и ещё 2");
        assert_eq!(page, "веб-страница: не видит, что играет медиаплеер");
        assert_eq!(other, "something new: x");
        assert_eq!(super::said_in("en-AU", "reacts to sound: Bars"), "reacts to sound: Bars");
    }

    #[test]
    fn a_page_that_loads_from_the_internet_is_told_apart() {
        assert!(super::uses_network("const u = `https://api.open-meteo.com/v1?x=1`; fetch(u)"));
        assert!(super::uses_network("<link href=\"https://fonts.googleapis.com/css2\" rel=stylesheet>"));
        assert!(!super::uses_network("// See https://github.com/x/y\nfetch('data.json')"));
        assert!(!super::uses_network("<a href=\"https://example.com\">site</a>"));
        assert!(super::uses_network("@import url(\"https://fonts.googleapis.com/css?family=R\");"));
        assert!(!super::uses_network("var x=new XMLHttpRequest; e.createElementNS(\"http://www.w3.org/2000/svg\",\"svg\")"));
    }

    #[test]
    fn pages_are_asked_what_they_use() {
        let dir = std::env::temp_dir().join(format!("wallkiln-page-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("js")).unwrap();
        std::fs::write(dir.join("index.html"), "<script src=js/a.js></script>").unwrap();
        let asked = |dir| {
            let mut asked = std::collections::BTreeSet::new();
            super::page_requests(dir, 0, &mut asked);
            asked.len()
        };
        assert_eq!(asked(&dir), 0);
        std::fs::write(dir.join("js/a.js"), "window.wallpaperRegisterAudioListener(f); wallpaperRegisterMediaStatusListener(g)").unwrap();
        assert_eq!(asked(&dir), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    use super::*;

    #[test]
    fn videos_skeletons_and_commands_are_found() {
        let dir = std::env::temp_dir().join(format!("wallkiln-gaps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let put = |name: &str, data: &[u8]| {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, data).unwrap();
        };
        let tex = |video: u32| {
            let mut t = b"TEXV0005\0TEXI0001\0".to_vec();
            t.extend([0; 28]);
            t.extend(b"TEXB0004\0");
            [1, 0, video].iter().for_each(|n: &u32| t.extend(n.to_le_bytes()));
            t.extend([0; 200]);
            t
        };
        let mdl = |animations: u32| {
            let mut m = b"MDLV0013\0....MDLS0002\0....MDLA0001\0".to_vec();
            m.extend(99u32.to_le_bytes());
            m.extend(animations.to_le_bytes());
            m
        };
        let scene = |film: u32, bones: u32, pass: &str, visible: bool| {
            put("materials/film.tex", &tex(film));
            put("models/p.mdl", &mdl(bones));
            put("materials/film.json", br#"{"passes": [{"textures": [null, "film"]}]}"#);
            put("models/film.json", br#"{"material": "materials/film.json", "puppet": "models/p.mdl"}"#);
            put("effects/e.json", format!(r#"{{"passes": [{pass}]}}"#).as_bytes());
            let object = serde_json::json!({"name": "Hero", "image": "models/film.json", "visible": visible, "effects": [{"file": "effects/e.json"}]});
            put("scene.json", serde_json::json!({ "objects": [object] }).to_string().as_bytes());
            analyse(&dir).0
        };
        let copy = r#"{"command": "copy", "source": "a", "target": "b"}"#;
        let unknown = r#"{"command": "dance"}"#;
        let plain = r#"{"material": "materials/film.json"}"#;
        assert_eq!(scene(0, 0, plain, true), Vec::<String>::new());
        // One that is not understood; another is played.
        assert_eq!(scene(1, 0, plain, true), ["videos inside the scene left out: Hero"]);
        put("materials/film.tex", &crate::tex::tests::film(b"\0\0\0\x18ftypisom", "", 0));
        assert_eq!(analyse(&dir).0, Vec::<String>::new());
        assert_eq!(scene(0, 2, plain, true), ["movement of a skeleton left out: Hero"], "one that cannot be read");
        assert_eq!(scene(0, 0, copy, true), Vec::<String>::new());
        assert_eq!(scene(0, 0, unknown, true), ["effects left out: Hero"]);
        assert_eq!(scene(1, 2, unknown, false), Vec::<String>::new(), "a hidden layer is not missed");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn combo_follows_choice_then_default() {
        let src = "// [COMBO] {\"material\":\"Audio\",\"combo\":\"AUDIOPROCESSING\",\"type\":\"options\",\"default\":0}\nuniform float g_AudioSpectrum16Left[16];";
        assert!(!combo_on(src, &HashMap::new(), "AUDIOPROCESSING"));
        assert!(combo_on(src, &HashMap::from([("AUDIOPROCESSING".into(), 1)]), "AUDIOPROCESSING"));
        assert!(combo_on("uniform float g_AudioSpectrum16Left[16];", &HashMap::new(), "AUDIOPROCESSING"));
    }

    #[test]
    fn includes_are_followed() {
        let dir = std::env::temp_dir().join(format!("wallkiln-support-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("shaders")).unwrap();
        std::fs::write(dir.join("shaders/a.frag"), "#include \"head.h\"\n#include \"gone.h\"\nvoid main() {}\n").unwrap();
        std::fs::write(dir.join("shaders/head.h"), "#include \"a.h\"\n").unwrap();
        // a.h includes head.h again: a cycle.
        std::fs::write(dir.join("shaders/a.h"), "#include \"head.h\"\nuniform float g_AudioSpectrum16Left[16];\n").unwrap();
        let files = Files { pkg: HashMap::new(), assets: Some(dir.clone()), settings: Default::default() };
        let src = files.shader("shaders/a.frag").unwrap();
        assert!(src.contains("g_AudioSpectrum"));
        assert!(src.contains("void main"));
        assert!(files.shader("shaders/none.frag").is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn long_lists_are_cut() {
        let names: BTreeSet<String> = ["a", "b", "c", "d", "e"].iter().map(|s| s.to_string()).collect();
        assert_eq!(short_list(&names), "a, b, c and 2 more");
    }
}
