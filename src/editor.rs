// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! editor.rs — make and change wallpapers of layers.
//!
//! The editor is a page (`editor/`) in a browser window, served by this
//! process to this computer only. Its picture is drawn by `player.js`, and the
//! same file goes into the wallpaper, so that the desktop shows what the
//! editor showed. What it makes is an ordinary web wallpaper in the library:
//! `design.js` (the layers), `assets` and `player.js`; a folder with
//! `design.js` can be opened again.
//!
//! Other pages in the browser must not reach it: the address has a random key,
//! and requests must name this host and come from the editor's own page.

use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

mod frame;
mod objects;
mod page;
#[cfg(test)]
mod playing;
mod scene;

pub use frame::picture;
pub use page::home;

/// What draws a wallpaper, in the editor and on the desktop.
pub const PLAYER: &str = concat!(
    include_str!("../editor/code.js"),
    "\n",
    include_str!("../editor/model.js"),
    "\n",
    include_str!("../editor/effects.js"),
    "\n",
    include_str!("../editor/particles.js"),
    "\n",
    include_str!("../editor/music.js"),
    "\n",
    include_str!("../editor/player.js")
);
const SANDBOX: &[u8] = include_bytes!("../editor/sandbox.html");
/// The code of a wallpaper runs under this page. It may come from somebody
/// else, so it gets no origin, no network and nothing of the editor.
const SANDBOX_POLICY: &str =
    "default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval' blob:; worker-src blob:; sandbox allow-scripts; \
                              frame-ancestors 'self'";
/// Letters one script may have (`code.js` says the same).
const LONGEST_CODE: usize = 20_000;
/// The scripts of the editor's page, in the order it loads them.
const SCRIPTS: [(&str, &str); 17] = [
    ("ui.js", include_str!("../editor/ui.js")),
    ("kinds.js", include_str!("../editor/kinds.js")),
    ("state.js", include_str!("../editor/state.js")),
    ("layers.js", include_str!("../editor/layers.js")),
    ("fields.js", include_str!("../editor/fields.js")),
    ("brush.js", include_str!("../editor/brush.js")),
    ("coding.js", include_str!("../editor/coding.js")),
    ("stage.js", include_str!("../editor/stage.js")),
    ("view.js", include_str!("../editor/view.js")),
    ("timeline.js", include_str!("../editor/timeline.js")),
    ("files.js", include_str!("../editor/files.js")),
    ("objects.js", include_str!("../editor/objects.js")),
    ("quick.js", include_str!("../editor/quick.js")),
    ("export.js", include_str!("../editor/export.js")),
    ("alive.js", include_str!("../editor/alive.js")),
    ("under.js", include_str!("../editor/under.js")),
    ("main.js", include_str!("../editor/main.js")),
];
const DESIGN_START: &str = "const WALLKILN_DESIGN = ";
/// How `source` in project.json begins for a wallpaper made here.
pub const SOURCE: &str = "wallkiln-editor:";
/// What browsers show, with their types. Anything else is refused.
const ASSETS: [(&str, &str); 17] = [
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("webp", "image/webp"),
    ("gif", "image/gif"),
    ("bmp", "image/bmp"),
    ("svg", "image/svg+xml"),
    ("mp4", "video/mp4"),
    ("webm", "video/webm"),
    ("ttf", "font/ttf"),
    ("otf", "font/otf"),
    ("woff", "font/woff"),
    ("woff2", "font/woff2"),
    ("ogg", "audio/ogg"),
    ("mp3", "audio/mpeg"),
    ("wav", "audio/wav"),
    ("glb", "model/gltf-binary"),
];
const MAX_ASSET: u64 = 2 << 30;
const MAX_JSON: u64 = 8 << 20;

/// What is being edited.
pub struct Work {
    /// Files of the design, while the editor is open: `<dir>/assets`.
    pub dir: PathBuf,
    /// The library folder it is saved into, once there is one.
    folder: Option<PathBuf>,
    source: String,
    pub title: String,
    pub description: String,
    /// Words to find it by, and what others may do with it, as its maker wrote them.
    tags: Vec<String>,
    license: String,
    pub design: Value,
    /// Opened without anything to edit: offer the samples.
    fresh: bool,
    /// Opened from a wallpaper that is left as it is.
    copy: bool,
    /// Opened to bring a picture to life: the page shows only what that needs.
    alive: bool,
    /// Holds content from Wallpaper Engine's Workshop.
    from_workshop: bool,
    pub preview: Option<Vec<u8>>,
    /// The same, moving: a GIF, when it is wanted.
    moving: Option<Vec<u8>>,
    /// The page the layers lie over, when it was not made here.
    under: Option<Arc<page::Under>>,
}

struct Server {
    work: Mutex<Work>,
    root: PathBuf,
    key: String,
    host: String,
    /// When to end, unless the page is heard again (it may only be reloading).
    end: Mutex<Option<Instant>>,
    /// The files behind the last list of objects,
    found: Mutex<Vec<objects::Found>>,
    /// and those Blender has open.
    studio: Mutex<objects::Studio>,
    /// Where the page under the layers is shown from.
    site: Option<page::Site>,
}

/// How long to wait for a page that said it was closing,
const CLOSED: Duration = Duration::from_secs(15);
/// for one that is gone without a word,
const LOST: Duration = Duration::from_secs(180);
/// and for the browser to open the page at all.
const OPENING: Duration = Duration::from_secs(600);

/// Whether `folder` can be opened by the user: as layers, with its page under them, or as a video of its scene.
pub fn can_edit(folder: &Path) -> bool {
    can_take_apart(folder) || page::page_of(folder).is_some() || is_scene(folder) || to_convert(folder).is_some()
}

/// Whether all of `folder` becomes layers at once: made here, or one picture or video. An assistant opens only these.
pub fn can_take_apart(folder: &Path) -> bool {
    let Ok(project) = crate::library::read_project(folder) else { return false };
    match crate::library::project_kind(&project).as_str() {
        "web" => is_design(folder),
        "image" | "video" => {
            project["file"].as_str().is_some_and(|f| asset_type(f).is_some() && crate::library::inside(folder, f).is_some())
        }
        _ => false,
    }
}

fn is_picture(folder: &Path) -> bool {
    can_take_apart(folder) && crate::library::read_project(folder).is_ok_and(|p| crate::library::project_kind(&p) == "image")
}

/// Made here of layers only, so that each object can be moved. Somebody else's page may have a `design.js` of its own.
pub fn is_design(folder: &Path) -> bool {
    let mut start = Vec::new();
    let read = std::fs::File::open(folder.join("design.js")).and_then(|f| f.take(200).read_to_end(&mut start));
    read.is_ok() && String::from_utf8_lossy(&start).trim_start().starts_with(DESIGN_START)
}

fn is_scene(folder: &Path) -> bool {
    let base = crate::library::resolve_preset(folder).0;
    crate::library::read_project(&base).is_ok_and(|p| crate::library::project_kind(&p) == "scene")
}

/// A video that WallKiln plays and a browser does not (MKV, MOV, AVI).
fn to_convert(folder: &Path) -> Option<PathBuf> {
    let project = crate::library::read_project(folder).ok().filter(|p| crate::library::project_kind(p) == "video")?;
    let file = project["file"].as_str().filter(|f| asset_type(f).is_none())?;
    crate::library::inside(folder, file)
}

/// Whether a video of the library is converted before the editor shows it.
fn is_converted(folder: &Path) -> bool {
    let file = || {
        let project = crate::library::read_project(folder).ok().filter(|p| crate::library::project_kind(p) == "video")?;
        crate::library::inside(folder, project["file"].as_str()?)
    };
    to_convert(folder).is_some() || file().and_then(|f| codec(&f)).is_some_and(|c| !is_for_browsers(&c))
}

/// The scene as a file a layer can show: its video, or a picture when nothing in it moves. This can take minutes.
fn film(folder: &Path, assets: &Path) -> Result<String> {
    if let Some(video) = crate::animate::prepare(folder).context("the scene could not be made into a video")? {
        std::fs::copy(video, assets.join("scene.mp4"))?;
        return Ok("scene.mp4".into());
    }
    crate::animate::save_frame(folder, 0.0, &assets.join("scene.png")).context("the scene could not be drawn")?;
    Ok("scene.png".into())
}

fn convert(video: &Path, assets: &Path) -> Result<String> {
    let name = free_name(assets, "video.mp4")?;
    let to = assets.join(&name);
    // The name is taken by making the file, as for uploads.
    std::fs::File::create(&to)?;
    let done = crate::desktop::tool("ffmpeg")
        .args(["-loglevel", "error", "-y", "-i"])
        .arg(video)
        .args(["-c:v", "libx264", "-crf", "18", "-preset", "fast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-movflags", "+faststart"])
        .args(["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"])
        .arg(&to)
        .stdin(std::process::Stdio::null())
        .status();
    if !done.is_ok_and(|s| s.success()) {
        let _ = std::fs::remove_file(&to);
        anyhow::bail!("ffmpeg could not convert {}", video.display());
    }
    Ok(name)
}

/// The video `name` of `assets`, converted if no browser plays what is in it:
/// an MP4 may hold MPEG-4 Part 2 or HEVC, and the layer would stay empty.
fn playable(assets: &Path, name: String) -> Result<String> {
    let path = assets.join(&name);
    if !asset_type(&name).is_some_and(|t| t.starts_with("video/")) || codec(&path).is_none_or(|c| is_for_browsers(&c)) {
        return Ok(name);
    }
    let made = convert(&path, assets);
    let _ = std::fs::remove_file(&path);
    made
}

/// How the pictures of a video are packed, if ffmpeg is there and can tell.
fn codec(video: &Path) -> Option<String> {
    let out = crate::desktop::tool("ffmpeg").args(["-hide_banner", "-i"]).arg(video).stdin(std::process::Stdio::null()).output().ok()?;
    codec_said(&String::from_utf8_lossy(&out.stderr))
}

fn codec_said(said: &str) -> Option<String> {
    let video = said.lines().find_map(|l| l.trim_start().strip_prefix("Stream #")?.split_once("Video: "))?.1;
    Some(video.split(|c: char| !c.is_ascii_alphanumeric()).next()?.to_owned())
}

fn is_for_browsers(codec: &str) -> bool {
    ["h264", "vp8", "vp9", "av1"].contains(&codec)
}

/// Open the editor and stay until its window is closed. `print_url`: open no
/// window, say the address instead.
pub fn run(folder: Option<&Path>, print_url: bool, alive: bool) -> Result<()> {
    anyhow::ensure!(!alive || folder.is_some_and(is_picture), "only a still picture can be brought to life");
    let root = crate::library::root().context("no data directory")?;
    let data = dirs::data_dir().context("no data directory")?.join("wallkiln").join("editor");
    forget_old(&data);
    let dir = data.join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("assets"))?;
    // Said here and not in `convert`: over MCP the standard output belongs to the protocol.
    if folder.is_some_and(is_converted) {
        println!("rendering a video the editor can show…");
    }
    let result = open(folder, &dir).and_then(|mut work| {
        outside(&mut work, &root);
        work.alive = alive;
        serve(work, root, data.with_file_name("blender"), print_url)
    });
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// A wallpaper opened from outside of the library is saved into it: the
/// library is what WallKiln shows, and the folder stays as it was. It keeps
/// its source, so saving it again replaces the copy made before, as adding it
/// with `wallkiln add` does.
fn outside(work: &mut Work, root: &Path) {
    if work.folder.as_deref().is_some_and(|f| !crate::library::in_library(f, root)) {
        work.folder = None;
        work.copy = true;
    }
}

/// Begin a design for an assistant, in the new folder `dir`. What is opened is
/// always left as it is: saving makes another wallpaper.
pub fn begin(folder: Option<&Path>, dir: &Path) -> Result<Work> {
    if let Some(data) = dir.parent() {
        forget_old(data);
    }
    std::fs::create_dir_all(dir.join("assets"))?;
    anyhow::ensure!(
        folder.is_none_or(can_take_apart),
        "only wallpapers made in this editor, pictures and videos (MP4, WebM) can be opened by an assistant; this one is neither. \
         The user can put layers over it: Edit, in the window of WallKiln"
    );
    let mut work = open(folder, dir)?;
    if work.folder.take().is_some() {
        work.source = format!("{SOURCE}{}", random_key());
        work.copy = true;
    }
    Ok(work)
}

/// Copy a picture, video, font, sound or 3D model into a design; the name it has there.
pub fn add_asset(work: &Work, file: &Path) -> Result<String> {
    anyhow::ensure!(file.metadata()?.len() <= MAX_ASSET, "{} is larger than 2 GB", file.display());
    let dir = work.dir.join("assets");
    let name = free_name(&dir, &file.file_name().unwrap_or_default().to_string_lossy())?;
    std::fs::copy(file, dir.join(&name)).with_context(|| format!("copying {}", file.display()))?;
    if name.ends_with(".svg") {
        objects::tidy_svg(&dir.join(&name)).inspect_err(|_| drop(std::fs::remove_file(dir.join(&name))))?;
    }
    playable(&dir, name)
}

/// Every file a design names must be there, and be what it is used as.
pub fn check_files(work: &Work, design: &Value) -> Result<()> {
    check_design(design)?;
    for layer in design["layers"].as_array().into_iter().flatten() {
        let of = |key: &str| match key {
            "fontAsset" => "font/",
            "asset" if layer["type"] == "video" => "video/",
            "asset" if layer["type"] == "model" => "model/",
            _ => "image/",
        };
        for key in ["asset", "fontAsset", "mask", "clipAsset", "fromAsset"] {
            let Some(name) = layer[key].as_str() else { continue };
            let there = is_plain(name) && work.dir.join("assets").join(name).is_file();
            anyhow::ensure!(there, "{key}: there is no file \"{name}\" in this design; add it with add_file");
            let kind = asset_type(name).unwrap_or("");
            anyhow::ensure!(kind.starts_with(of(key)), "{key}: {name} is of the type {kind}, {}… is needed", of(key));
        }
        for (effect, key) in layer["effects"].as_array().into_iter().flatten().flat_map(|e| [(e, "mask"), (e, "asset")]) {
            let Some(name) = effect[key].as_str() else { continue };
            let there = is_plain(name) && work.dir.join("assets").join(name).is_file();
            anyhow::ensure!(there, "{key} of an effect: there is no file \"{name}\" in this design; add it with add_file");
            anyhow::ensure!(asset_type(name).is_some_and(|k| k.starts_with("image/")), "{key} of an effect: {name} is no picture");
        }
    }
    for name in design["layers"].as_array().into_iter().flatten().flat_map(|l| l["files"].as_array().into_iter().flatten()) {
        let name = name.as_str().context("files: a list of file names")?;
        let there = is_plain(name) && work.dir.join("assets").join(name).is_file();
        anyhow::ensure!(there, "files: there is no file \"{name}\" in this design; add it with add_file");
        anyhow::ensure!(asset_type(name).is_some_and(|k| k.starts_with("audio/")), "files: {name} is no music (OGG, MP3 or WAV)");
    }
    for name in sounds(design) {
        let there = is_plain(name) && work.dir.join("assets").join(name).is_file();
        anyhow::ensure!(there, "sounds: there is no file \"{name}\" in this design; add it with add_file");
        anyhow::ensure!(asset_type(name).is_some_and(|k| k.starts_with("audio/")), "sounds: {name} is no sound (OGG, MP3 or WAV)");
    }
    Ok(())
}

/// The sound files a design lists for its code.
fn sounds(design: &Value) -> impl Iterator<Item = &str> {
    design["sounds"].as_array().into_iter().flatten().filter_map(Value::as_str)
}

/// Files left by an editor that was killed more than two days ago.
pub fn forget_old(data: &Path) {
    for entry in std::fs::read_dir(data).into_iter().flatten().flatten() {
        let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if old.is_some_and(|age| age > Duration::from_secs(2 * 24 * 3600)) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn open(folder: Option<&Path>, dir: &Path) -> Result<Work> {
    let mut work = Work {
        dir: dir.to_path_buf(),
        folder: None,
        source: format!("{SOURCE}{}", random_key()),
        title: String::new(),
        description: String::new(),
        tags: Vec::new(),
        license: String::new(),
        design: Value::Null,
        fresh: folder.is_none(),
        copy: false,
        alive: false,
        from_workshop: false,
        preview: None,
        moving: None,
        under: None,
    };
    let Some(folder) = folder else { return Ok(work) };
    let project = crate::library::read_project(folder)?;
    work.title = project["title"].as_str().unwrap_or("").to_owned();
    work.description = project["description"].as_str().unwrap_or("").to_owned();
    work.tags = tags_of(&project["tags"]);
    work.license = project["license"].as_str().unwrap_or("").to_owned();
    work.from_workshop = crate::library::rights_note(folder).is_some();
    if work.license.is_empty() {
        work.license = project["catalogue"]["license"].as_str().unwrap_or("").to_owned();
    }
    anyhow::ensure!(can_edit(folder), "this wallpaper cannot be edited: its files are missing, or it is a preset without its wallpaper");
    let over_page = page::is_over_page(folder);
    if over_page || can_take_apart(folder) && is_design(folder) {
        let home = home(folder);
        work.design = read_design(&home)?;
        if over_page {
            work.under = Some(Arc::new(page::Under::again(folder)?));
        }
        work.moving = std::fs::read(home.join(MOVING)).ok();
        for name in names(&work.design)? {
            if let Some(from) = crate::library::inside(&home, &format!("assets/{name}")) {
                link(&from, &dir.join("assets").join(&name))?;
            }
        }
        // One that came from an archive or another computer is kept as it came.
        match project["source"].as_str().filter(|s| s.starts_with(SOURCE)) {
            Some(source) => {
                work.source = source.to_owned();
                work.folder = Some(folder.to_path_buf());
            }
            None => work.copy = true,
        }
    } else if page::page_of(folder).is_some() {
        work.under = Some(Arc::new(page::Under::new(folder)?));
        work.design = json!({"format": 14, "width": 1920, "height": 1080, "background": "#000000", "fps": 30, "page": {}, "layers": []});
        work.copy = true;
    } else {
        let assets = dir.join("assets");
        let name = if is_scene(folder) {
            film(folder, &assets)?
        } else if let Some(video) = to_convert(folder) {
            convert(&video, &assets)?
        } else {
            let file = project["file"].as_str().and_then(|f| crate::library::inside(folder, f)).context("its file is missing")?;
            let name = free_name(&assets, &file.file_name().unwrap_or_default().to_string_lossy())?;
            std::fs::copy(&file, assets.join(&name))?;
            playable(&assets, name)?
        };
        let video = asset_type(&name).is_some_and(|t| t.starts_with("video/"));
        work.design = json!({"format": 1, "width": 1920, "height": 1080, "background": "#000000", "fps": 30, "layers": [{
            "id": "l1", "type": if video { "video" } else { "image" }, "name": work.title, "asset": name,
            "x": 960, "y": 540, "w": 1920, "h": 1080, "fit": "cover", "visible": true, "opacity": 100, "rot": 0,
            "anim": "none", "speed": 50, "amount": 50, "parallax": 0, "bass": 0, "blur": 0, "glow": 0, "glowColor": "#000000",
            "blend": "source-over", "radius": 0, "volume": 0, "rate": 100,
        }]});
        work.copy = true;
    }
    Ok(work)
}

fn read_design(folder: &Path) -> Result<Value> {
    let text = std::fs::read_to_string(folder.join("design.js"))?;
    let text = text.trim().strip_prefix(DESIGN_START).context("design.js was not made by this editor")?;
    let design: Value = serde_json::from_str(text.trim_end().trim_end_matches(';')).context("design.js is damaged")?;
    check_design(&design)?;
    Ok(design)
}

fn check_design(design: &Value) -> Result<()> {
    // 2 has keyframes and groups, which WallKiln knows since 0.4.0; 3 has effects, and 4 reactions,
    // hours and particles of one's own, since 0.8.0; 5 has code, since 0.9.0; 6 sheets of frames,
    // sharp pixels, mirroring and the order by height, since 0.10.1; 7 has 3D models, since 0.11.0;
    // 8 has settings of its own and 9 lists of effects, since 0.14.0; 10 has paths, since 0.14.0; 11 SVG pictures, since 0.15.0;
    // 13 has layers drawn by code, shaders of one's own and the keyboard, since 0.22.0;
    // 14 has a page under the layers, since 0.27.0; 15 rain on glass and drifting clouds, since 0.28.0.
    anyhow::ensure!(design["format"].as_u64().is_some_and(|f| (1..=15).contains(&f)), "made by a newer WallKiln");
    let size = |k: &str| design[k].as_f64().is_some_and(|v| (16.0..=16384.0).contains(&v));
    anyhow::ensure!(size("width") && size("height"), "the design has no size");
    anyhow::ensure!(design["page"].is_null() || design["page"].is_object(), "the page under the layers is damaged");
    let layers = design["layers"].as_array().context("the design has no layers")?;
    anyhow::ensure!(layers.len() <= 500, "too many layers");
    anyhow::ensure!(layers.iter().all(|l| l["id"].is_string() && l["type"].is_string()), "a layer is damaged");
    let short = |code: &Value| code.is_null() || code.as_str().is_some_and(|c| c.encode_utf16().count() <= LONGEST_CODE);
    let effects = layers.iter().flat_map(|l| l["effects"].as_array().into_iter().flatten());
    let mut coded = layers.iter().chain([design]).chain(effects);
    anyhow::ensure!(coded.all(|l| short(&l["code"])), "the code of a layer is longer than {LONGEST_CODE} letters");
    Ok(())
}

/// The files a design uses. A name that is no plain file name is refused.
fn names(design: &Value) -> Result<Vec<String>> {
    let mut found: Vec<String> = Vec::new();
    for layer in design["layers"].as_array().into_iter().flatten() {
        for key in ["asset", "fontAsset", "mask", "clipAsset", "fromAsset"] {
            let Some(name) = layer[key].as_str() else { continue };
            anyhow::ensure!(is_plain(name), "bad file name: {name}");
            if !found.iter().any(|f| f == name) {
                found.push(name.to_owned());
            }
        }
        let effects = layer["effects"].as_array().into_iter().flatten().flat_map(|e| [&e["mask"], &e["asset"]]);
        for name in effects.chain(layer["files"].as_array().into_iter().flatten()) {
            let Some(name) = name.as_str() else { continue };
            anyhow::ensure!(is_plain(name), "bad file name: {name}");
            if !found.iter().any(|f| f == name) {
                found.push(name.to_owned());
            }
        }
    }
    for name in sounds(design) {
        anyhow::ensure!(is_plain(name), "bad file name: {name}");
        if !found.iter().any(|f| f == name) {
            found.push(name.to_owned());
        }
    }
    Ok(found)
}

fn is_plain(name: &str) -> bool {
    !name.starts_with('.')
        && name.len() <= 200
        && name.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c))
        && asset_type(name).is_some()
}

fn asset_type(name: &str) -> Option<&'static str> {
    let extension = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    ASSETS.iter().find(|(e, _)| *e == extension).map(|(_, t)| *t)
}

/// A plain name made from the one a file had, which `dir` does not have yet.
fn free_name(dir: &Path, name: &str) -> Result<String> {
    anyhow::ensure!(
        asset_type(name).is_some(),
        "{name}: use PNG, JPEG, WebP, GIF, BMP or SVG pictures, MP4 or WebM videos, OGG, MP3 or WAV sounds, GLB models, or TTF, OTF or WOFF fonts"
    );
    let path = Path::new(name);
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let stem: String = path.file_stem().unwrap_or_default().to_string_lossy().chars().take(40).collect();
    let stem: String = stem.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let stem = if stem.is_empty() { "file".to_owned() } else { stem };
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{stem}.{extension}") } else { format!("{stem}-{n}.{extension}") };
        if !dir.join(&name).exists() {
            return Ok(name);
        }
        n += 1;
    }
}

/// The same file under another name; a copy where the disk cannot do that.
/// Files of a design are never changed, only replaced.
fn link(from: &Path, to: &Path) -> Result<()> {
    if std::fs::hard_link(from, to).is_err() {
        std::fs::copy(from, to).with_context(|| format!("copying {}", from.display()))?;
    }
    Ok(())
}

/// 128 bits nobody can guess: the hasher's keys come from the system.
pub(crate) fn random_key() -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..2)
        .map(|n| {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u64(n);
            h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
            format!("{:016x}", h.finish())
        })
        .collect()
}

/// Write the wallpaper into the library; its folder.
const MOVING: &str = "preview.gif";

fn tags_of(list: &Value) -> Vec<String> {
    let words = list.as_array().into_iter().flatten().filter_map(Value::as_str);
    words.map(|t| t.trim().chars().take(40).collect::<String>()).filter(|t| !t.is_empty()).take(12).collect()
}

/// A GIF of square frames that stand under each other in one JPEG picture.
fn moving(strip: &[u8]) -> Result<Vec<u8>> {
    use image::codecs::gif::{GifEncoder, Repeat};
    let strip = image::load_from_memory_with_format(strip, image::ImageFormat::Jpeg).context("the frames are no picture")?.to_rgba8();
    let (side, count) = (strip.width(), strip.height() / strip.width().max(1));
    anyhow::ensure!(side <= 512 && (1..=100).contains(&count) && strip.height() == side * count, "these are no frames");
    let mut out = Vec::new();
    {
        let mut gif = GifEncoder::new_with_speed(&mut out, 10);
        gif.set_repeat(Repeat::Infinite)?;
        for i in 0..count {
            let one = image::imageops::crop_imm(&strip, 0, i * side, side, side).to_image();
            gif.encode_frame(image::Frame::from_parts(one, 0, 0, image::Delay::from_numer_denom_ms(80, 1)))?;
        }
    }
    Ok(out)
}

pub fn save(work: &mut Work, root: &Path, request: &Value) -> Result<PathBuf> {
    let design = &request["design"];
    check_design(design)?;
    anyhow::ensure!(design["page"].is_object() == work.under.is_some(), "the design and the page under it do not belong together");
    let used = names(design)?;
    let title = request["title"].as_str().map(str::trim).filter(|t| !t.is_empty()).unwrap_or("My wallpaper").to_owned();
    let layers = design["layers"].as_array().context("no layers")?;
    // As `WallKilnScripts.listens` in code.js.
    let hears = |code: &Value| {
        let code: String = code.as_str().unwrap_or("").chars().filter(|c| !c.is_whitespace()).collect();
        code.contains("engine.bass") || code.contains("engine.audio")
    };
    let sound = layers.iter().any(|l| l["type"] == "sound" || l["bass"].as_f64().is_some_and(|b| b > 0.0) || l["bind"]["bass"].is_string())
        || layers.iter().chain([design]).any(|l| hears(&l["code"]));
    // As `WallKilnPlayer.usesMedia` in player.js.
    let plays = layers.iter().any(|l| {
        let text = l["text"].as_str().unwrap_or("");
        l["cover"] == true
            || l["whenPlaying"] == true
            || (l["type"] == "music" && l["duck"] == true)
            || ["{title}", "{artist}", "{album}"].iter().any(|p| text.contains(p))
    }) || layers.iter().chain([design]).any(|l| {
        let code: String = l["code"].as_str().unwrap_or("").chars().filter(|c| !c.is_whitespace()).collect();
        code.contains("engine.media") || code.contains("mediaChanged")
    });
    let mut project = json!({
        "title": title,
        "description": request["description"].as_str().unwrap_or(""),
        "type": "web",
        "file": "",
        "source": work.source,
        "general": { "supportsaudioprocessing": sound, "properties": request["properties"].as_object().cloned().unwrap_or_default() },
    });
    // An assistant does not name these: then they stay as they are.
    if !request["tags"].is_null() {
        work.tags = tags_of(&request["tags"]);
    }
    if let Some(license) = request["license"].as_str() {
        work.license = license.trim().chars().take(200).collect();
    }
    if request["moving"] == false {
        work.moving = None;
    }
    if !work.tags.is_empty() {
        project["tags"] = work.tags.clone().into();
    }
    if !work.license.is_empty() {
        project["license"] = work.license.as_str().into();
    }
    if work.from_workshop {
        project["made_from_workshop"] = true.into();
    }
    if work.preview.is_some() {
        project["preview"] = "preview.jpg".into();
    }
    if let Some(under) = &work.under {
        project = over(under.project(), project);
    }
    let assets = work.dir.join("assets");
    // The check for what a page needs (support.rs) reads the files for this name.
    let listens = if sound { "<!-- uses wallpaperRegisterAudioListener -->\n" } else { "" };
    let listens = format!("{listens}{}", if plays { "<!-- uses wallpaperRegisterMediaPropertiesListener -->\n" } else { "" });
    let page = format!(
        "<!DOCTYPE html>\n<!-- Made with WallKiln's editor: open this folder in WallKiln to change it. -->\n{listens}<html><head><meta charset=\"utf-8\"><title>WallKiln</title>\n\
         <style>html, body {{ margin: 0; height: 100%; overflow: hidden; background: #000; }} canvas {{ display: block; width: 100%; height: 100%; }}</style></head>\n\
         <body><canvas id=\"wallpaper\"></canvas><script src=\"design.js\"></script><script src=\"player.js\"></script></body></html>\n"
    );
    // Each version has a name of its own: the host keeps a page it shows
    // already, and a browser may keep files it has read.
    let version = {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        (design.to_string(), project.to_string(), random_key()).hash(&mut h);
        format!("{:08x}", h.finish() as u32)
    };
    let mut page_name = format!("wallpaper-{version}.html");
    let page = page.replace(".js\"", &format!(".js?{version}\""));
    let folder = crate::library::write_wallpaper(root, work.folder.as_deref(), &folder_name(&title), &work.source, |to| {
        let home = match &work.under {
            Some(under) => {
                page_name = under.write(to, design, &version, &listens)?;
                to.join(page::LAYERS)
            }
            None => {
                std::fs::write(to.join("player.js"), PLAYER)?;
                std::fs::write(to.join(&page_name), &page)?;
                to.to_path_buf()
            }
        };
        project["file"] = page_name.as_str().into();
        std::fs::create_dir_all(home.join("assets"))?;
        for name in &used {
            link(&assets.join(name), &home.join("assets").join(name))?;
        }
        std::fs::write(home.join("design.js"), format!("{DESIGN_START}{};\n", serde_json::to_string(design)?))?;
        if let Some(picture) = &work.preview {
            std::fs::write(home.join("preview.jpg"), picture)?;
        }
        if let Some(gif) = &work.moving {
            std::fs::write(home.join(MOVING), gif)?;
        }
        std::fs::write(to.join("project.json"), serde_json::to_string_pretty(&project)?)?;
        Ok(())
    })?;
    work.folder = Some(folder.clone());
    work.design = design.clone();
    work.title = title;
    work.description = project["description"].as_str().unwrap_or("").to_owned();
    work.fresh = false;
    work.copy = false;
    Ok(folder)
}

/// The project.json of a page with layers over it: what the page needs, and what is said of the layers.
fn over(mut theirs: Value, mut ours: Value) -> Value {
    let own = ours["general"]["properties"].take();
    let hears = theirs["general"]["supportsaudioprocessing"] == true || ours["general"]["supportsaudioprocessing"] == true;
    for (key, value) in ours.as_object_mut().into_iter().flatten().filter(|(k, _)| *k != "general") {
        theirs[key] = value.take();
    }
    if let Some(preview) = theirs["preview"].as_str() {
        theirs["preview"] = format!("{}/{preview}", page::LAYERS).into();
    }
    theirs["general"]["supportsaudioprocessing"] = hears.into();
    if !theirs["general"]["properties"].is_object() {
        theirs["general"]["properties"] = json!({});
    }
    let Some(all) = theirs["general"]["properties"].as_object_mut() else { return theirs };
    // The settings of the layers come after those of the page.
    let last = all.values().filter_map(|p| p["order"].as_f64()).fold(0.0, f64::max).ceil();
    for (name, mut property) in own.as_object().cloned().unwrap_or_default() {
        property["order"] = (last + property["order"].as_f64().unwrap_or(0.0)).into();
        all.entry(name).or_insert(property);
    }
    theirs
}

/// The title as the name of a folder.
fn folder_name(title: &str) -> String {
    let name: String = title.chars().take(60).map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect();
    name.trim().to_owned()
}

// ── The server ────────────────────────────────────────────────────────────────

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A line for whoever started this process; the window reads "saved <folder>".
fn tell(line: &str) {
    let mut out = std::io::stdout();
    // Nobody may be listening any more.
    let _ = writeln!(out, "{line}").and_then(|_| out.flush());
}

fn serve(work: Work, root: PathBuf, studio: PathBuf, print_url: bool) -> Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).context("opening the editor")?;
    let host = listener.local_addr()?.to_string();
    let site = work.under.clone().map(|under| page::Site::open(under, &host)).transpose()?;
    let server = Arc::new(Server {
        site,
        work: Mutex::new(work),
        root,
        key: random_key(),
        host,
        end: Mutex::new(Some(Instant::now() + OPENING)),
        found: Mutex::default(),
        studio: Mutex::new(objects::Studio::new(studio)),
    });
    let url = format!("http://{}/{}/", server.host, server.key);
    let shared = server.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let server = shared.clone();
            std::thread::spawn(move || {
                if let Err(e) = answer(&server, stream) {
                    log::debug!("editor: {e:#}");
                }
            });
        }
    });
    if print_url {
        tell(&url);
    } else {
        open_window(&url)?;
    }
    while lock(&server.end).is_none_or(|end| Instant::now() < end) {
        std::thread::sleep(Duration::from_secs(1));
    }
    // Let a save that is being written finish.
    let _last = lock(&server.work);
    Ok(())
}

/// A window without an address bar where Edge is installed, or else a tab.
fn open_window(url: &str) -> Result<()> {
    #[cfg(windows)]
    {
        if let Some(edge) = edge() {
            if std::process::Command::new(edge).arg(format!("--app={url}")).arg("--window-size=1440,880").spawn().is_ok() {
                return Ok(());
            }
        }
        std::process::Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(url).spawn().context("opening the browser")?;
    }
    #[cfg(not(windows))]
    std::process::Command::new("xdg-open").arg(url).spawn().context("opening the browser")?;
    Ok(())
}

#[cfg(windows)]
fn edge() -> Option<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|p| PathBuf::from(p).join(r"Microsoft\Edge\Application\msedge.exe"))
        .find(|p| p.is_file())
}

struct Request {
    method: String,
    path: String,
    query: String,
    headers: HashMap<String, String>,
    length: u64,
}

fn read_request(reader: &mut BufReader<TcpStream>) -> Result<Request> {
    const MOST: u64 = 32 << 10;
    let mut head = reader.by_ref().take(MOST);
    let mut line = String::new();
    head.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().context("no method")?.to_owned();
    let target = parts.next().context("no path")?.to_owned();
    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        anyhow::ensure!(head.read_line(&mut line)? > 0, "the request is cut short");
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let length = headers.get("content-length").map_or(Ok(0), |l| l.parse())?;
    Ok(Request { method, path: path.to_owned(), query: query.to_owned(), length, headers })
}

/// `%D0%B0` and so on.
pub fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| bytes.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok());
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn send_sandbox(stream: &mut TcpStream) -> Result<()> {
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: {SANDBOX_POLICY}\r\n\r\n",
        SANDBOX.len()
    )?;
    stream.write_all(SANDBOX)?;
    Ok(())
}

fn reply(stream: &mut TcpStream, status: &str, kind: &str, extra: &str, length: u64) -> Result<()> {
    reply_with(stream, status, kind, extra, length, "")
}

/// `frames`: another address the page may show in a frame, or nothing.
fn reply_with(stream: &mut TcpStream, status: &str, kind: &str, extra: &str, length: u64, frames: &str) -> Result<()> {
    // The page gets nothing from anywhere else, and tells its address to nobody.
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\nConnection: close\r\nCache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\nCross-Origin-Resource-Policy: same-origin\r\n\
         Content-Security-Policy: default-src 'self'; frame-src 'self' {frames}; frame-ancestors 'none'; base-uri 'none'; form-action 'none'\r\n{extra}\r\n"
    )?;
    Ok(())
}

fn send(stream: &mut TcpStream, kind: &str, body: &[u8]) -> Result<()> {
    reply(stream, "200 OK", kind, "", body.len() as u64)?;
    stream.write_all(body)?;
    Ok(())
}

fn refuse(stream: &mut TcpStream, status: &str, why: &str) -> Result<()> {
    reply(stream, status, "text/plain; charset=utf-8", "", why.len() as u64)?;
    stream.write_all(why.as_bytes())?;
    Ok(())
}

fn answer(server: &Server, mut stream: TcpStream) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let request = read_request(&mut reader)?;
    let route = request.path.strip_prefix('/').and_then(|p| p.strip_prefix(server.key.as_str())).and_then(|p| p.strip_prefix('/'));
    let ours = request.headers.get("host") == Some(&server.host);
    let Some(route) = route.filter(|_| ours) else {
        return refuse(&mut stream, "404 Not Found", "nothing here");
    };
    match request.method.as_str() {
        "GET" => get(server, &mut stream, route, &request),
        "POST" => {
            if request.headers.get("origin") != Some(&format!("http://{}", server.host)) {
                return refuse(&mut stream, "403 Forbidden", "not from the editor");
            }
            match post(server, &mut reader, route, &request) {
                Ok(value) => send(&mut stream, "application/json", value.to_string().as_bytes()),
                Err(e) => {
                    // Read on a little, or the browser shows its own error instead of this one.
                    let _ = std::io::copy(&mut reader.by_ref().take(request.length.min(64 << 20)), &mut std::io::sink());
                    refuse(&mut stream, "400 Bad Request", &format!("{e:#}"))
                }
            }
        }
        _ => refuse(&mut stream, "405 Method Not Allowed", "no"),
    }
}

fn get(server: &Server, stream: &mut TcpStream, route: &str, request: &Request) -> Result<()> {
    if let Some((_, script)) = SCRIPTS.iter().find(|(name, _)| *name == route) {
        return send(stream, "text/javascript; charset=utf-8", script.as_bytes());
    }
    match route {
        "" => {
            let html = include_bytes!("../editor/editor.html");
            let frames = server.site.as_ref().map(page::Site::origin).unwrap_or_default();
            reply_with(stream, "200 OK", "text/html; charset=utf-8", "", html.len() as u64, &frames)?;
            stream.write_all(html)?;
            Ok(())
        }
        "under" => {
            let under = lock(&server.work).under.clone();
            let Some(under) = under else { return refuse(stream, "404 Not Found", "there is no page under it") };
            page::send_picture(stream, &under)
        }
        "editor.css" => send(stream, "text/css; charset=utf-8", include_bytes!("../editor/editor.css")),
        "sandbox.html" => send_sandbox(stream),
        "player.js" => send(stream, "text/javascript; charset=utf-8", PLAYER.as_bytes()),
        "words.js" => send(stream, "text/javascript; charset=utf-8", crate::i18n::script().as_bytes()),
        // Open as long as the page is, also while the browser lets it sleep.
        "alive" => {
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n")?;
            *lock(&server.end) = None;
            while stream.write_all(b":\n\n").is_ok() {
                std::thread::sleep(Duration::from_secs(3));
            }
            lock(&server.end).get_or_insert_with(|| Instant::now() + LOST);
            Ok(())
        }
        "icon.png" => send(stream, "image/png", crate::desktop::ICON_64),
        "design" => {
            let body = {
                let w = lock(&server.work);
                json!({"design": w.design, "title": w.title, "description": w.description, "tags": w.tags, "license": w.license, "moving": w.moving.is_some(), "fresh": w.fresh, "copy": w.copy, "alive": w.alive,
                    "under": server.site.as_ref().zip(w.under.as_ref()).map(|(site, under)| json!({"url": site.url(), "names": under.names()}))}).to_string()
            };
            send(stream, "application/json", body.as_bytes())
        }
        "objects" => {
            let (shown, found) = objects::list(&crate::library::folders());
            *lock(&server.found) = found;
            send(stream, "application/json", shown.to_string().as_bytes())
        }
        _ if route.starts_with("ready/") => {
            let name = &route["ready/".len()..];
            let Some(bytes) = objects::ready(name) else { return refuse(stream, "404 Not Found", "no such object") };
            send(stream, asset_type(name).unwrap_or("application/octet-stream"), bytes)
        }
        _ if route.starts_with("object/") => {
            let id = route["object/".len()..].parse::<usize>().ok();
            let path = id.and_then(|id| lock(&server.found).get(id).map(|f| f.path.clone()));
            let Some(path) = path else { return refuse(stream, "404 Not Found", "no such object") };
            send_file(
                stream,
                &path,
                asset_type(&path.to_string_lossy()).unwrap_or("application/octet-stream"),
                request.headers.get("range"),
            )
        }
        _ => {
            let name = route.strip_prefix("assets/").map(decode).filter(|n| is_plain(n));
            let path = name.as_ref().map(|n| lock(&server.work).dir.join("assets").join(n)).filter(|p| p.is_file());
            let (Some(name), Some(path)) = (name, path) else { return refuse(stream, "404 Not Found", "no such file") };
            send_file(stream, &path, asset_type(&name).unwrap_or("application/octet-stream"), request.headers.get("range"))
        }
    }
}

/// A file, or the part of it a video player asks for.
fn send_file(stream: &mut TcpStream, path: &Path, kind: &str, range: Option<&String>) -> Result<()> {
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let part = range.and_then(|r| part_of(r, size));
    let (from, to) = part.unwrap_or((0, size));
    let status = if part.is_some() { "206 Partial Content" } else { "200 OK" };
    let mut extra = "Accept-Ranges: bytes\r\n".to_owned();
    if kind == "image/svg+xml" {
        // In a picture its scripts never run; opened by itself it is a page, and gets no origin.
        extra.push_str("Content-Security-Policy: sandbox\r\n");
    }
    if part.is_some() {
        extra.push_str(&format!("Content-Range: bytes {from}-{}/{size}\r\n", to - 1));
    }
    reply(stream, status, kind, &extra, to - from)?;
    file.seek(std::io::SeekFrom::Start(from))?;
    std::io::copy(&mut file.take(to - from), stream)?;
    Ok(())
}

/// `bytes=5-9`, `bytes=5-` or `bytes=-5` as the first byte and the one after the last.
fn part_of(range: &str, size: u64) -> Option<(u64, u64)> {
    let (from, to) = range.trim().strip_prefix("bytes=")?.split_once('-')?;
    let (from, to) = match (from.parse::<u64>().ok(), to.parse::<u64>().ok()) {
        (Some(from), Some(to)) => (from, to.saturating_add(1).min(size)),
        (Some(from), None) if to.is_empty() => (from, size),
        (None, Some(last)) if from.is_empty() => (size.saturating_sub(last), size),
        _ => return None,
    };
    (from < to).then_some((from, to))
}

fn body(reader: &mut BufReader<TcpStream>, length: u64, most: u64) -> Result<Vec<u8>> {
    anyhow::ensure!(length <= most, "too large");
    let mut bytes = Vec::new();
    reader.by_ref().take(length).read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() as u64 == length, "the request is cut short");
    Ok(bytes)
}

fn post(server: &Server, reader: &mut BufReader<TcpStream>, route: &str, request: &Request) -> Result<Value> {
    if let Some(done) = objects::post(server, reader, route, request) {
        return done;
    }
    if let Some(done) = scene::post(server, reader, route, request) {
        return done;
    }
    match route {
        "ping" => {
            *lock(&server.end) = None;
            Ok(json!({}))
        }
        "bye" => {
            *lock(&server.end) = Some(Instant::now() + CLOSED);
            Ok(json!({}))
        }
        "upload" => {
            let name = decode(request.query.strip_prefix("name=").context("no name")?);
            anyhow::ensure!(request.length <= MAX_ASSET, "{name} is larger than 2 GB");
            anyhow::ensure!(request.length > 0, "{name} is empty");
            // The name is taken by making the file, so that two uploads never share one.
            let (name, path, mut file) = {
                let work = lock(&server.work);
                let dir = work.dir.join("assets");
                let name = free_name(&dir, &name)?;
                let path = dir.join(&name);
                let file = std::fs::File::create(&path)?;
                (name, path, file)
            };
            let copied = std::io::copy(&mut reader.by_ref().take(request.length), &mut file);
            if !copied.as_ref().is_ok_and(|n| *n == request.length) {
                drop(file);
                let _ = std::fs::remove_file(path);
                anyhow::bail!("{name} did not arrive whole");
            }
            drop(file);
            if name.ends_with(".svg") {
                objects::tidy_svg(&path).inspect_err(|_| drop(std::fs::remove_file(&path)))?;
            }
            let name = playable(path.parent().context("no folder")?, name)?;
            Ok(json!({ "name": name }))
        }
        "preview" => {
            let picture = body(reader, request.length, MAX_JSON)?;
            image::load_from_memory_with_format(&picture, image::ImageFormat::Jpeg).context("the preview is no picture")?;
            lock(&server.work).preview = Some(picture);
            Ok(json!({}))
        }
        "moving" => {
            let gif = moving(&body(reader, request.length, MAX_JSON)?)?;
            lock(&server.work).moving = Some(gif);
            Ok(json!({}))
        }
        "save" => {
            let wanted: Value = serde_json::from_slice(&body(reader, request.length, MAX_JSON)?)?;
            let folder = save(&mut lock(&server.work), &server.root, &wanted)?;
            tell(&format!("saved {}", folder.display()));
            Ok(json!({"folder": folder.file_name().unwrap_or_default().to_string_lossy()}))
        }
        "apply" => {
            let folder = lock(&server.work).folder.clone().context("save it first")?;
            // Into a file, not a pipe: the tray that `run` may start would
            // keep a pipe open for as long as it lives.
            let log = lock(&server.work).dir.join("run.log");
            let status = std::process::Command::new(crate::desktop::executable())
                .arg("run")
                .arg(&folder)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::fs::File::create(&log)?)
                .status()?;
            let said = std::fs::read(&log).unwrap_or_default();
            anyhow::ensure!(
                status.success(),
                "{}",
                String::from_utf8_lossy(&said).trim().lines().last().unwrap_or("it could not be shown")
            );
            tell(&format!("applied {}", folder.display()));
            Ok(json!({}))
        }
        _ => anyhow::bail!("unknown request"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wallkiln-editor-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("work/assets")).unwrap();
        dir
    }

    fn design(layers: Value) -> Value {
        json!({"format": 1, "width": 1920, "height": 1080, "layers": layers})
    }

    #[test]
    fn a_moving_preview_tags_and_a_license_are_kept() {
        use image::AnimationDecoder;
        let tmp = temp("moving");
        let (root, dir) = (tmp.join("lib"), tmp.join("work"));
        let mut strip = image::RgbImage::new(64, 192);
        for (_, y, p) in strip.enumerate_pixels_mut() {
            *p = image::Rgb([[250, 0, 0], [0, 250, 0], [0, 0, 250]][y as usize / 64]);
        }
        let mut jpeg = Vec::new();
        strip.write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg).unwrap();
        let mut work = open(None, &dir).unwrap();
        work.moving = Some(moving(&jpeg).unwrap());
        assert!(moving(b"no picture").is_err());
        let wanted =
            json!({"title": "Moves", "design": design(json!([])), "tags": [" sea ", "", 5, "night"], "license": "CC0", "moving": true});
        let folder = save(&mut work, &root, &wanted).unwrap();
        let gif = std::fs::read(folder.join("preview.gif")).unwrap();
        let frames = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(gif)).unwrap().into_frames().collect_frames().unwrap();
        assert_eq!(frames.len(), 3);
        assert!(frames[1].buffer().get_pixel(30, 30)[1] > 200 && frames[2].buffer().get_pixel(30, 30)[2] > 200);
        let mut opened = open(Some(&folder), &tmp.join("work2")).unwrap();
        assert_eq!(
            (opened.tags.clone(), opened.license.as_str(), opened.moving.is_some()),
            (vec!["sea".into(), "night".to_string()], "CC0", true)
        );
        // Saved by an assistant, which names none of them, and then without the moving picture.
        save(&mut opened, &root, &json!({"title": "Moves", "design": design(json!([]))})).unwrap();
        let project = crate::library::read_project(&folder).unwrap();
        assert_eq!((&project["tags"], &project["license"]), (&json!(["sea", "night"]), &json!("CC0")));
        assert!(folder.join("preview.gif").is_file());
        save(&mut opened, &root, &json!({"title": "Moves", "design": design(json!([])), "moving": false, "tags": [], "license": ""}))
            .unwrap();
        assert!(!folder.join("preview.gif").exists() && crate::library::read_project(&folder).unwrap().get("tags").is_none());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn a_design_is_saved_and_opened_again_in_place() {
        let tmp = temp("save");
        let (root, dir) = (tmp.join("lib"), tmp.join("work"));
        let mut work = open(None, &dir).unwrap();
        assert!(work.fresh);
        std::fs::write(dir.join("assets/a.png"), b"a").unwrap();
        std::fs::write(dir.join("assets/unused.png"), b"b").unwrap();
        let first = json!({"title": "Моё: утро", "design": design(json!([{"id": "l1", "type": "image", "asset": "a.png"}]))});
        let folder = save(&mut work, &root, &first).unwrap();
        assert_eq!(folder, root.join("Моё_ утро"));
        assert!(folder.join("assets/a.png").is_file() && !folder.join("assets/unused.png").exists());
        assert!(can_edit(&folder));
        let page = || {
            let file = crate::library::read_project(&folder).unwrap()["file"].as_str().unwrap().to_owned();
            (std::fs::read_to_string(folder.join(&file)).unwrap(), file)
        };
        let before = page();
        assert!(!before.0.contains("AudioListener"));

        // Another name, and sound: the same folder.
        let again = json!({"title": "Other", "design": design(json!([{"id": "l1", "type": "sound"}]))});
        assert_eq!(save(&mut work, &root, &again).unwrap(), folder);
        assert!(!folder.join("assets/a.png").exists());
        assert!(page().0.contains("wallpaperRegisterAudioListener"));
        // Another page, so that the one on the desktop is replaced.
        assert_ne!(page().1, before.1);
        assert!(!page().0.contains("RegisterMedia"));
        assert!(!folder.join(before.1).exists());

        let dir2 = tmp.join("work2");
        std::fs::create_dir_all(dir2.join("assets")).unwrap();
        let opened = open(Some(&folder), &dir2).unwrap();
        assert_eq!((opened.title.as_str(), opened.folder.as_deref(), opened.copy), ("Other", Some(folder.as_path()), false));
        assert_eq!(opened.design["layers"][0]["type"], "sound");
        let mut kept = opened;
        outside(&mut kept, &root);
        assert_eq!(kept.folder.as_deref(), Some(folder.as_path()), "in the library it is changed in place");

        // One opened from a folder of the user's goes into the library as a new one.
        let elsewhere = tmp.join("mine");
        crate::library::copy_folder(&folder, &elsewhere).unwrap();
        let mut mine = open(Some(&elsewhere), &dir2).unwrap();
        outside(&mut mine, &root);
        assert!(mine.copy && mine.folder.is_none());
        let made = save(&mut mine, &root, &json!({"title": "Other", "design": design(json!([]))})).unwrap();
        assert!(made.starts_with(&root) && made != folder, "{}", made.display());
        let pages =
            |f: &Path| std::fs::read_dir(f).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".html")).count();
        assert_eq!(pages(&elsewhere), 1, "the folder is left as it was");
        let mut later = open(Some(&elsewhere), &dir2).unwrap();
        outside(&mut later, &root);
        assert_eq!(save(&mut later, &root, &json!({"title": "Other", "design": design(json!([]))})).unwrap(), made, "the same copy");

        // One that was imported from elsewhere is edited as a copy.
        let mut project = crate::library::read_project(&folder).unwrap();
        project["source"] = "C:\\x.zip".into();
        std::fs::write(folder.join("project.json"), project.to_string()).unwrap();
        let mut copy = open(Some(&folder), &dir2).unwrap();
        assert!(copy.copy && copy.folder.is_none());
        assert_ne!(save(&mut copy, &root, &json!({"title": "Моё: утро", "design": design(json!([]))})).unwrap(), folder);
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn designs_of_this_and_earlier_versions_are_opened() {
        let of = |format: Value| check_design(&json!({"format": format, "width": 1920, "height": 1080, "layers": []})).is_ok();
        assert!(of(json!(1)) && of(json!(2)) && of(json!(3)) && of(json!(4)));
        assert!(
            of(json!(5))
                && of(json!(6))
                && of(json!(7))
                && of(json!(8))
                && of(json!(9))
                && of(json!(11))
                && of(json!(14))
                && of(json!(15))
                && !of(json!(0))
                && !of(json!(16))
                && !of(Value::Null)
        );
    }

    #[test]
    fn videos_no_browser_plays_are_told_by_their_codec() {
        let said = |codec: &str| {
            format!(
                "Input #0, mov,mp4, from 'Video: h264.mp4':\n  Duration: 00:00:04.00, bitrate: 1612 kb/s\n  \
                 Stream #0:0[0x1](und): Video: {codec}, yuv420p, 1280x720, 30 fps\n"
            )
        };
        for (codec, plays) in [
            ("h264 (High) (avc1 / 0x31637661)", true),
            ("vp9 (Profile 0)", true),
            ("av1 (libdav1d) (Main)", true),
            ("mpeg4 (Simple Profile) (mp4v / 0x7634706D)", false),
            ("hevc (Main) (hvc1 / 0x31637668)", false),
        ] {
            let told = codec_said(&said(codec)).unwrap();
            assert!(codec.starts_with(&told), "{told}");
            assert_eq!(is_for_browsers(&told), plays, "{codec}");
        }
        assert_eq!(codec_said("Error opening input: Invalid data found\n"), None);
    }

    #[test]
    fn the_editor_is_not_offered_for_translation() {
        let page = include_str!("../editor/editor.html");
        assert!(page.contains("<html translate=\"no\">") && page.contains("<meta name=\"google\" content=\"notranslate\">"));
    }

    #[test]
    fn the_page_loads_every_script_there_is() {
        let page = include_str!("../editor/editor.html");
        let loaded: Vec<&str> = page.split("<script src=\"").skip(1).filter_map(|s| s.split('"').next()).collect();
        let served: Vec<&str> = ["player.js", "words.js"].into_iter().chain(SCRIPTS.iter().map(|(name, _)| *name)).collect();
        assert_eq!(loaded, served);
    }

    /// The worker of code.js without a browser: what it answers to messages.
    fn code_says(scripts: Value, messages: &[Value]) -> Vec<Value> {
        let runtime = rquickjs::Runtime::new().unwrap();
        let context = rquickjs::Context::full(&runtime).unwrap();
        context.with(|ctx| {
            let start = json!({"start": {"scripts": scripts, "width": 1920, "height": 1080, "sounds": ["bleat-1.ogg"],
                "layers": [{"id": "l1", "name": "Moon", "type": "shape"}, {"id": "l2", "name": "Word", "type": "text"}],
                "settings": {"s1": 5}, "storage": {"n": "7"}, "keeps": 200, "copies": 3,
                "values": {"l1": {"x": 100, "y": 50, "visible": true, "color": "#ffffff"}, "l2": {"x": 5, "text": "Hi"}}}});
            let all: Vec<Value> = std::iter::once(start).chain(messages.iter().cloned()).collect();
            let source = format!(
                "{}\nvar out = [], self = globalThis; self.postMessage = m => out.push(m);\n\
                 const first = {}; first[0].start.fields = WallKilnScripts.FIELDS;\n\
                 (0, eval)(WallKilnScripts.source()); for (const data of first) self.onmessage({{ data }}); JSON.stringify(out)",
                concat!(include_str!("../editor/code.js"), "\n", include_str!("../editor/effects.js")),
                Value::Array(all)
            );
            let said: String = ctx.eval(source).map_err(|_| format!("{:?}", ctx.catch())).unwrap();
            serde_json::from_str(&said).unwrap()
        })
    }

    fn moment(time: f64, over: &[&str], clicks: &[&str]) -> Value {
        json!({"frame": {"time": time, "passed": 0.5, "day": 0.5, "mouse": {"x": 7, "y": 8}, "over": over, "clicks": clicks, "values": {}}})
    }

    fn code(text: &str, messages: &[Value]) -> Vec<Value> {
        code_says(json!([{"id": "l1", "code": text}]), messages)
    }

    #[test]
    fn code_reads_settings_and_keeps_values() {
        let mut later = moment(1.0, &[], &[]);
        later["frame"]["settings"] = json!({"s1": 9});
        let text = "let settingsSeen = 0; const shown = storage.get('n', 0);\n\
            function init() { thisLayer.x = settings.s1 + shown; storage.set('n', shown + 1); storage.set('gone', undefined); }\n\
            function settingsChanged() { thisLayer.y = settings.s1; }\n\
            function cursorClick() { storage.set('much', 'x'.repeat(300)); }";
        let said = code(text, &[later, moment(2.0, &[], &[]), moment(3.0, &[], &["l1"])]);
        assert_eq!((&said[0]["set"], &said[0]["store"]), (&json!({"l1": {"x": 12}}), &json!({"n": "8"})));
        assert_eq!((&said[1]["set"], &said[2]["set"]), (&json!({"l1": {"y": 9}}), &json!({})), "told once");
        assert!(said[3]["notes"][0]["text"].as_str().unwrap().contains("storage is full"), "{}", said[3]);
        // Names that are new do not break code that had them already.
        let old = code("const settings = 1; let storage = 2; function init() { thisLayer.x = settings + storage; }", &[]);
        assert_eq!((&old[0]["set"], &old[0]["notes"]), (&json!({"l1": {"x": 3}}), &json!([])));
    }

    #[test]
    fn code_makes_copies_of_layers_and_removes_only_those() {
        let text = "const all = []; function init() { thisLayer.y = 60; const c = thisScene.copyLayer(thisLayer); c.x = 1; all.push(c, thisScene.copyLayer(c)); }\n\
            function update() { thisScene.removeLayer(all.shift()); }\n\
            function cursorClick() { for (let i = 0; i < 9; i++) thisScene.copyLayer(thisLayer); }";
        let said = code(text, &[moment(1.0, &[], &[]), moment(2.0, &[], &["l1"])]);
        assert_eq!(said[0]["copies"], json!([{"id": "copy-1", "of": "l1"}, {"id": "copy-2", "of": "l1"}]));
        assert_eq!((&said[0]["set"]["copy-1"], &said[0]["set"]["copy-2"]), (&json!({"y": 60, "x": 1}), &json!({"x": 1, "y": 60})));
        assert_eq!(said[1]["copies"], json!([{"gone": "copy-1"}]));
        assert!(said[2]["notes"][0]["text"].as_str().unwrap().contains("3 copies already"), "{}", said[2]);
        let wrong = code("function init() { thisScene.removeLayer(thisScene.getLayer('Word')); }", &[]);
        assert!(wrong[0]["notes"][0]["text"].as_str().unwrap().contains("only copies can be removed"));
    }

    #[test]
    fn code_hears_of_the_music() {
        let mut song = moment(1.0, &[], &[]);
        song["frame"]["media"] = json!({"title": "Song", "playing": true, "position": 3});
        let mut on = song.clone();
        on["frame"]["media"]["position"] = 4.into();
        let text = "function mediaChanged() { thisLayer.x = engine.media.title.length; }\nfunction update() { thisLayer.y = engine.media.position; }";
        let said = code(text, &[song, on]);
        assert_eq!((&said[1]["set"], &said[2]["set"]), (&json!({"l1": {"x": 4, "y": 3}}), &json!({"l1": {"y": 4}})));
    }

    fn pressing(down: bool) -> Value {
        json!({"frame": {"time": 1, "passed": 0.1, "day": 0.5, "mouse": {"x": 7, "y": 8}, "over": [], "clicks": [],
            "presses": [{"id": "l1", "down": down}], "values": {}}})
    }

    #[test]
    fn code_hears_the_button_go_down_and_up_and_plays_sounds() {
        let code = "let held = false;\n\
            function cursorDown(p) { held = true; thisLayer.x = p.x; engine.playSound('bleat-1.ogg', 50); }\n\
            function cursorUp(p) { held = false; thisLayer.y = p.y; }";
        let said = code_says(json!([{"id": "l1", "code": code}]), &[pressing(true), pressing(false)]);
        assert_eq!(said[0]["ready"]["l1"], json!(["cursorDown", "cursorUp"]));
        assert_eq!((&said[1]["set"], &said[1]["sounds"]), (&json!({"l1": {"x": 7}}), &json!([{"name": "bleat-1.ogg", "volume": 50}])));
        assert_eq!((&said[2]["set"], &said[2]["sounds"]), (&json!({"l1": {"y": 8}}), &json!([])));

        let wrong = code_says(json!([{"id": "l1", "code": "function cursorDown() { engine.playSound('moo.ogg'); }"}]), &[pressing(true)]);
        let text = wrong[1]["notes"][0]["text"].as_str().unwrap();
        assert!(text.contains("no sound moo.ogg") && text.contains("bleat-1.ogg"), "{text}");
    }

    #[test]
    fn code_changes_layers_and_hears_the_mouse() {
        let code = "let n = 0; const word = thisScene.getLayer('Word');\n\
            export function init() { thisLayer.x = thisLayer.x + 1; }\n\
            export function update(s) { thisLayer.y += 10 * s; if (engine.runtime > 1) thisLayer.x = null; }\n\
            function cursorEnter() { thisLayer.color = '#ff0000'; }\n\
            function cursorClick(p) { word.text = 'Clicks: ' + (++n) + ' at ' + p.x; shared.n = n; }";
        let said = code_says(json!([{"id": "l1", "code": code}]), &[moment(0.5, &["l1"], &["l1"]), moment(1.5, &[], &[])]);
        assert_eq!(said[0]["ready"]["l1"], json!(["init", "update", "cursorClick", "cursorEnter"]));
        assert_eq!(said[0]["set"], json!({"l1": {"x": 101}}));
        assert_eq!(said[1]["set"], json!({"l1": {"color": "#ff0000", "y": 55}, "l2": {"text": "Clicks: 1 at 7"}}));
        assert_eq!(said[2]["set"], json!({"l1": {"y": 60, "x": null}}), "null gives the value of the design back");
    }

    #[test]
    fn wrong_code_is_told_and_stops_alone() {
        let scripts = json!([
            {"id": "l1", "code": "function update() {\n  thisLayer.x = 'far';\n}"},
            {"id": "l2", "code": "function update() { thisLayer.size = 1e9; console.log('here', { a: 1 }); }"},
            {"id": "", "code": "function update( {"},
        ]);
        let said = code_says(scripts, &[moment(0.1, &[], &[]), moment(0.2, &[], &[])]);
        assert_eq!((&said[0]["notes"][0]["kind"], &said[0]["notes"][0]["id"]), (&json!("error"), &json!("")));
        let error = said[1]["notes"][0]["text"].as_str().unwrap();
        assert!(error.contains("x must be a number"), "{error}");
        assert_eq!(said[1]["set"]["l2"]["size"], 2000, "kept within its limits");
        assert_eq!(said[1]["notes"][1]["text"], "here {\"a\":1}");
        assert_eq!(said[2]["notes"].as_array().unwrap().len(), 1, "what failed does not run again");
        let misspelt = code_says(json!([{"id": "l1", "code": "function init() { thisLayer.colour = 1; }"}]), &[]);
        assert_eq!(misspelt[0]["notes"][0]["kind"], "error");
        let import = code_says(json!([{"id": "l1", "code": "import x from 'y';"}]), &[]);
        assert!(import[0]["notes"][0]["text"].as_str().unwrap().contains("import"));
    }

    #[test]
    fn code_makes_a_design_of_the_newest_format() {
        let mut design = json!({"format": 5, "width": 100, "height": 100, "layers": [{"id": "l1", "type": "text", "code": "x"}]});
        check_design(&design).unwrap();
        design["layers"][0]["code"] = "x".repeat(LONGEST_CODE + 1).into();
        assert!(check_design(&design).is_err());
        design["layers"][0]["code"] = json!({"x": 1});
        assert!(check_design(&design).is_err());
        design["layers"][0]["code"] = Value::Null;
        for (length, good) in [(LONGEST_CODE, true), (LONGEST_CODE + 1, false)] {
            design["layers"][0]["effects"] = json!([{"id": "e1", "kind": "shader", "code": "x".repeat(length)}]);
            assert_eq!(check_design(&design).is_ok(), good);
        }
        assert!(include_str!("../editor/effects.js").contains(&format!("static LONGEST = {LONGEST_CODE};")));
        assert!(include_str!("../editor/code.js").contains(&format!("static LONGEST = {LONGEST_CODE};")));
    }

    #[test]
    fn code_hears_keys_and_draws() {
        let mut keys = moment(1.0, &[], &[]);
        keys["frame"]["keys"] = json!([{"down": true, "code": "KeyA", "key": "a"}, {"down": true, "code": "ArrowUp", "key": "ArrowUp"}, {"down": false, "code": "KeyA", "key": "a"}]);
        let text = "let typed = ''; function keyDown(k) { typed += k.key; } function keyUp(k) { typed += '-' + k.code; }\n\
            function update() { thisLayer.text = typed; thisLayer.x = input.isDown('ArrowUp') ? 1 : 2; thisLayer.y = input.isDown('KeyA') ? 1 : 2; }";
        let said = code_says(json!([{"id": "l2", "code": text}]), &[keys, moment(2.0, &[], &[])]);
        assert_eq!(said[0]["ready"]["l2"], json!(["update", "keyDown", "keyUp"]));
        assert_eq!(said[1]["set"]["l2"], json!({"text": "aArrowUp-KeyA", "x": 1, "y": 2}));
        assert_eq!(said[2]["set"], json!({}), "it stays down until it goes up");

        // Of the canvas a worker of a browser has, only what is called here.
        let canvas = "globalThis.OffscreenCanvas = class { getContext() { return { scale: (x, y) => { this.by = [x, y]; } }; } \
            transferToImageBitmap() { return [this.width, this.height, ...this.by]; } };";
        let mut board = moment(1.0, &[], &[]);
        board["frame"]["boards"] = json!({"l1": {"w": 100, "h": 50, "pw": 200, "ph": 100}});
        let text = format!(
            "{canvas} let n = 0; function draw(g, w, h) {{ n++; if (n === 2) return false; if (n > 2) throw new Error(w + 'x' + h); }}"
        );
        let said = code(&text, &[board.clone(), board.clone(), board.clone(), board]);
        assert_eq!(said[1]["pictures"], json!([{"id": "l1", "bitmap": [200, 100, 2, 2]}]));
        assert!(said[2].get("pictures").is_none(), "the last picture stays");
        assert!(said[3]["notes"][0]["text"].as_str().unwrap().contains("100x50"), "{}", said[3]);
        assert_eq!(said[4]["notes"], json!([]), "code with an error stops");
    }

    #[test]
    fn music_goes_along_with_the_wallpaper() {
        let tmp = temp("music");
        let mut work = open(None, &tmp.join("work")).unwrap();
        for name in ["a.ogg", "b.mp3", "unused.wav", "p.png"] {
            std::fs::write(work.dir.join("assets").join(name), b"1").unwrap();
        }
        let design = |files: Value, duck: bool| json!({"format": 12, "width": 640, "height": 360, "layers": [{"id": "l1", "type": "music", "files": files, "duck": duck}]});
        assert!(check_files(&work, &design(json!(["a.ogg", "b.mp3"]), false)).is_ok());
        for bad in [json!(["none.ogg"]), json!(["p.png"]), json!([5]), json!(["../a.ogg"])] {
            assert!(check_files(&work, &design(bad.clone(), false)).is_err(), "{bad}");
        }
        let lib = tmp.join("lib");
        let folder = save(&mut work, &lib, &json!({"title": "M", "design": design(json!(["a.ogg", "b.mp3"]), true)})).unwrap();
        let there = |name: &str| folder.join("assets").join(name).is_file();
        assert!(there("a.ogg") && there("b.mp3") && !there("unused.wav"));
        assert!(crate::library::has_music(&folder) && crate::library::rights_note(&folder).is_none());
        let page =
            std::fs::read_to_string(crate::library::read_project(&folder).map(|p| folder.join(p["file"].as_str().unwrap())).unwrap())
                .unwrap();
        assert!(page.contains("wallpaperRegisterMediaPropertiesListener"), "it gives way to a media player");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn sheets_of_frames_make_format_six_and_code_may_pick_their_frames() {
        let mut design = json!({"format": 6, "width": 640, "height": 360, "layers": [{"id": "l1", "type": "image", "cols": 6, "rows": 8}]});
        check_design(&design).unwrap();
        design["format"] = 16.into();
        assert!(check_design(&design).is_err());
        let picks = code_says(
            json!([{"id": "l1", "code": "function update() { thisLayer.row = 2; thisLayer.fps = 9; thisLayer.flip = true; }"}]),
            &[],
        );
        assert!(picks[0]["notes"].as_array().unwrap().iter().all(|n| n["kind"] != "error"), "{picks:?}");
        let kinds = include_str!("../editor/kinds.js");
        assert!(kinds.contains("return 6;"), "the editor gives such designs format 6");
    }

    #[test]
    fn a_workshop_picture_stays_marked() {
        let tmp = temp("rights");
        let from = tmp.join("from");
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("p.png"), b"p").unwrap();
        std::fs::write(from.join("project.json"), r#"{"title":"P","type":"image","file":"p.png","workshopid":"5"}"#).unwrap();
        let mut work = open(Some(&from), &tmp.join("work")).unwrap();
        assert!(work.copy);
        let wanted = json!({"title": "P", "design": work.design.clone()});
        let folder = save(&mut work, &tmp.join("lib"), &wanted).unwrap();
        assert!(crate::library::rights_note(&folder).is_some());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn only_plain_names_of_known_files_are_used() {
        for name in ["../a.png", "a/b.png", "C:\\a.png", ".a.png", "a.exe", "a.svgz", "a.html", "a", ""] {
            assert!(!is_plain(name), "{name}");
            let d = design(json!([{"id": "l", "type": "image", "asset": name}]));
            assert!(names(&d).is_err(), "{name}");
        }
        assert!(is_plain("Фото_1-2.JPG"));
        let tmp = temp("names");
        let dir = tmp.join("work/assets");
        assert_eq!(free_name(&dir, "my photo (1).PNG").unwrap(), "my_photo__1_.png");
        std::fs::write(dir.join("a.png"), b"").unwrap();
        assert_eq!(free_name(&dir, "a.png").unwrap(), "a-2.png");
        assert!(free_name(&dir, "a.svgz").is_err());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn parts_of_files_and_names_are_read() {
        assert_eq!(part_of("bytes=0-", 10), Some((0, 10)));
        assert_eq!(part_of("bytes=2-4", 10), Some((2, 5)));
        assert_eq!(part_of("bytes=-3", 10), Some((7, 10)));
        assert_eq!(part_of("bytes=10-", 10), None);
        assert_eq!(part_of("bytes=x-y", 10), None);
        assert_eq!(decode("%D0%B0%20b%"), "а b%");
    }

    #[test]
    fn only_the_editors_own_page_gets_an_answer() {
        let tmp = temp("server");
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let host = listener.local_addr().unwrap().to_string();
        let server = Arc::new(Server {
            site: None,
            work: Mutex::new(open(None, &tmp.join("work")).unwrap()),
            root: tmp.join("lib"),
            key: "key".into(),
            host: host.clone(),
            end: Mutex::new(None),
            found: Mutex::default(),
            studio: Mutex::new(objects::Studio::new(tmp.join("blender"))),
        });
        let shared = server.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = answer(&shared, stream);
            }
        });
        let ask = |text: String| {
            let mut s = TcpStream::connect(&host).unwrap();
            s.write_all(text.as_bytes()).unwrap();
            let mut out = String::new();
            let _ = s.read_to_string(&mut out);
            out.split_whitespace().nth(1).unwrap_or("").to_owned()
        };
        assert_eq!(ask(format!("GET /key/design HTTP/1.1\r\nHost: {host}\r\n\r\n")), "200");
        assert_eq!(ask(format!("GET /other/design HTTP/1.1\r\nHost: {host}\r\n\r\n")), "404");
        // A foreign name that was made to lead here.
        assert_eq!(ask("GET /key/design HTTP/1.1\r\nHost: evil.example\r\n\r\n".into()), "404");
        assert_eq!(ask(format!("GET /key/assets/..%2F..%2Fproject.json HTTP/1.1\r\nHost: {host}\r\n\r\n")), "404");
        assert_eq!(ask(format!("POST /key/ping HTTP/1.1\r\nHost: {host}\r\nOrigin: https://evil.example\r\n\r\n")), "403");
        assert_eq!(ask(format!("POST /key/ping HTTP/1.1\r\nHost: {host}\r\n\r\n")), "403");
        assert_eq!(ask(format!("POST /key/ping HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\n\r\n")), "200");
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
