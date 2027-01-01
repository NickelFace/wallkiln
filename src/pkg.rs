// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! pkg.rs — Runtime reader for Wallpaper Engine `scene.pkg` files.
//!
//! `scene.pkg` is a zip-like archive of JSON and binary files.
//! This module reads it at run time so WallKiln can execute an existing
//! wallpaper **without** modifying or redistributing any of its files.
//!
//! # What we extract
//! * Layer list from `scene.json` (name, origin, scale, angles, opacity,
//!   blend mode, visibility, effects)
//! * Per-layer material (which `.tex` file, which GLSL shader name)
//! * Scene-global properties (clear colour, canvas size)
//!
//! # Format overview (community-documented, no source copied)
//! The file starts with an optional 4-byte length prefix, then 8 bytes of
//! magic (`PKGVxxxx`), then a uint32 entry count, then per-entry variable-
//! length headers: name_len(u32) + name[name_len] + offset(u32) + size(u32).
//! Offsets are relative to the data section which begins right after all
//! headers.  The main payload is `scene.json`, a plain UTF-8 JSON file
//! describing the scene graph.

use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::io::{Cursor, Read as _, Seek, SeekFrom};
use std::path::Path;

// ── Public types ──────────────────────────────────────────────────────────────

/// Top-level scene data extracted from `scene.pkg`.
#[derive(Debug, Default)]
pub struct ScenePkg {
    /// Scene clear / background colour (RGBA, each in [0, 1]).
    pub background: [f32; 4],

    /// Canvas size in pixels (from `general.orthogonalprojection` in scene.json).
    pub canvas_width: u32,
    pub canvas_height: u32,

    /// Total number of objects in `scene.json` (all types combined).
    pub total_objects: usize,

    /// Number of image-type objects found in `scene.json`.
    /// A successful parse has `image_object_count == layers.len()`.
    pub image_object_count: usize,

    /// Transforms of all objects, used to resolve `parent`.
    pub nodes: HashMap<i64, Node>,

    /// Image layers, one per image object in scene.json (back to front).
    pub layers: Vec<PkgLayer>,

    /// Inline shader sources keyed by their entry name (`.vert` / `.frag`).
    pub shaders: HashMap<String, String>,

    /// Texture entry names (e.g. `"materials/foo.tex"`) referenced by the scene.
    pub textures: Vec<String>,

    /// Raw `.tex` payload bytes keyed by entry name.
    /// Used by the importer to decode textures without reading loose files.
    pub texture_data: HashMap<String, Vec<u8>>,
}

/// Position of an object relative to its parent. Angle is in radians.
#[derive(Debug, Clone, Copy)]
pub struct Node {
    pub x: f32,
    pub y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub angle: f32,
    pub visible: bool,
    pub parent: Option<i64>,
}

/// A single image layer extracted from scene.json.
#[derive(Debug, Clone)]
pub struct PkgLayer {
    pub id: i64,
    pub model: String,
    /// Debug name (may be empty).
    pub name: String,
    /// Centre X in pixel coordinates (from `origin`).
    pub x: f32,
    /// Centre Y in pixel coordinates (from `origin`).
    pub y: f32,
    /// Horizontal scale factor.
    pub scale_x: f32,
    /// Vertical scale factor.
    pub scale_y: f32,
    /// Parent object id.
    pub parent: Option<i64>,
    /// Size in canvas pixels before scaling.
    pub size: Option<(f32, f32)>,
    /// Tint multiplied with the texture. The brightness of the layer counts only in HDR, so not here.
    pub color: [f32; 3],
    /// Which edge `origin` refers to, e.g. "center" or "topleft".
    pub alignment: String,
    /// Additive instead of normal blending.
    pub additive: bool,
    /// Z-axis rotation in radians (from `angles`).
    pub angle_z: f32,
    /// Opacity [0, 1] (from `alpha`).
    pub opacity: f32,
    /// Colour and opacity are those of its material, whatever the layer says.
    pub own_look: bool,
    /// Whether the layer is visible.
    pub visible: bool,
    /// Full entry name of the `.tex` texture, e.g. `"materials/foo.tex"`.
    pub texture: Option<String>,
    /// Shader name from the layer's material pass, e.g. `"genericimage2"`.
    pub shader: Option<String>,
    /// How far camera parallax moves the layer with the mouse.
    pub parallax_depth: [f32; 2],
}

impl Default for PkgLayer {
    fn default() -> Self {
        Self {
            id: -1,
            model: String::new(),
            name: String::new(),
            x: 0.0,
            y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            angle_z: 0.0,
            parent: None,
            size: None,
            color: [1.0; 3],
            alignment: String::new(),
            additive: false,
            opacity: 1.0,
            own_look: false,
            parallax_depth: [0.0; 2],
            visible: true,
            texture: None,
            shader: None,
        }
    }
}

// ── Entry point ───────────────────────────────────────────────────────────────

/// Read a `scene.pkg` file and return the extracted scene data.
///
/// On parse error returns `Err`; the caller should log and fall back gracefully.
pub fn read_pkg(path: &Path, settings: &crate::we::Settings) -> Result<ScenePkg> {
    if let Some(files) = unpacked(path, &|_| usize::MAX)? {
        let map: HashMap<String, &[u8]> = files.iter().map(|(n, d)| (n.clone(), d.as_slice())).collect();
        return Ok(scene_from_entries(&map, &main_name(path), settings));
    }
    let data = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;

    if data.len() < 8 {
        bail!("scene.pkg is too small ({} bytes)", data.len());
    }

    // Detect magic offset:
    //   Variant A (bare magic):    data[0..8]  = "PKGV…"
    //   Variant B (length prefix): data[0..4]  = \x08\x00\x00\x00
    //                              data[4..12] = "PKGV…"
    let magic_offset: usize = if data.len() >= 8 && data[0..8].starts_with(b"PKGV") {
        0
    } else if data.len() >= 12 && data[4..12].starts_with(b"PKGV") {
        4
    } else {
        log::debug!("scene.pkg: unrecognised header {:02x?}", &data[0..data.len().min(12)]);
        return Ok(ScenePkg::default());
    };

    log::debug!("scene.pkg magic at offset {magic_offset}: {:?}", String::from_utf8_lossy(&data[magic_offset..magic_offset + 8]));

    parse_pkg(&data, magic_offset, &main_name(path), settings)
}

/// The scene description inside a package: `foo.pkg` holds `foo.json`.
fn main_name(pkg: &Path) -> String {
    format!("{}.json", pkg.file_stem().and_then(|s| s.to_str()).unwrap_or("scene"))
}

/// Code that looks for `scene.json` also finds a scene description named otherwise.
fn alias_main(files: &mut HashMap<String, Vec<u8>>, pkg: &Path) {
    let main = main_name(pkg);
    if !files.contains_key("scene.json") && !files.contains_key("gifscene.json") {
        if let Some(d) = files.get(&main).cloned() {
            files.insert("scene.json".into(), d);
        }
    }
}

/// Every file inside a package, plus the parsed scene.
pub fn read_entries(path: &Path) -> Result<HashMap<String, Vec<u8>>> {
    read_entries_where(path, |_| true)
}

/// Only the entries whose names `keep` accepts; the rest is not read, so
/// looking at the JSON of a large package stays quick.
pub fn read_entries_where(path: &Path, keep: impl Fn(&str) -> bool) -> Result<HashMap<String, Vec<u8>>> {
    read_starts(path, |name| if keep(name) { usize::MAX } else { 0 })
}

/// The first bytes of every file in a package, as many as `most` says for
/// its name; a file it gives 0 is left out.
pub fn read_starts(path: &Path, most: impl Fn(&str) -> usize) -> Result<HashMap<String, Vec<u8>>> {
    if let Some(mut files) = unpacked(path, &most)? {
        alias_main(&mut files, path);
        return Ok(files);
    }
    let mut file = std::io::BufReader::new(std::fs::File::open(path).with_context(|| format!("reading {}", path.display()))?);
    let (list, start) = entry_list(&mut file, path)?;
    let total = std::fs::metadata(path)?.len();
    let mut files = HashMap::new();
    for (name, offset, size) in list {
        let wanted = most(&name);
        if wanted == 0 || start + offset + size as u64 > total {
            continue;
        }
        file.seek(SeekFrom::Start(start + offset))?;
        let mut data = vec![0u8; size.min(wanted)];
        file.read_exact(&mut data)?;
        files.insert(name, data);
    }
    alias_main(&mut files, path);
    Ok(files)
}

/// Name, place after the list, and size of every file in a package, and where the list ends.
type Entries = (Vec<(String, u64, usize)>, u64);

fn entry_list(file: &mut std::io::BufReader<std::fs::File>, path: &Path) -> Result<Entries> {
    let mut head = [0u8; 8];
    file.read_exact(&mut head)?;
    let magic = if &head[..4] == b"PKGV" { 0 } else { 4 };
    if head.get(magic..magic + 4) != Some(b"PKGV") {
        bail!("{} is not a package", path.display());
    }
    file.seek(SeekFrom::Start((magic + 8) as u64))?;
    let count = read_u32le(file)?;
    if count > 4096 {
        bail!("implausible entry count {count}");
    }
    let mut list = Vec::new();
    for _ in 0..count {
        let len = read_u32le(file)? as usize;
        if len > 512 {
            bail!("implausible entry name length {len}");
        }
        let mut name = vec![0u8; len];
        file.read_exact(&mut name)?;
        let offset = read_u32le(file)? as u64;
        let size = read_u32le(file)? as usize;
        list.push((String::from_utf8_lossy(&name).into_owned(), offset, size));
    }
    let start = file.stream_position()?;
    Ok((list, start))
}

/// Where the bytes of the file `name` of a scene lie on the disk.
pub fn place(path: &Path, name: &str) -> Option<crate::film::Place> {
    if name.contains("..") {
        return None;
    }
    if !path.exists() {
        let file = path.parent()?.join(name);
        let len = std::fs::metadata(&file).ok()?.len();
        return Some(crate::film::Place { file, start: 0, len });
    }
    let mut file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let (list, start) = entry_list(&mut file, path).ok()?;
    let (_, offset, size) = list.into_iter().find(|e| e.0 == name)?;
    Some(crate::film::Place { file: path.to_owned(), start: start + offset, len: size as u64 })
}

/// Wallpapers that come with Wallpaper Engine are not packed: next to where
/// `scene.pkg` would be lie `scene.json`, `materials/` and so on. Their files,
/// named as inside a package; `None` when the package itself is there.
fn unpacked(pkg: &Path, most: &dyn Fn(&str) -> usize) -> Result<Option<HashMap<String, Vec<u8>>>> {
    let (Some(dir), Some(stem)) = (pkg.parent(), pkg.file_stem()) else { return Ok(None) };
    if pkg.exists() || !dir.join(stem).with_extension("json").is_file() {
        return Ok(None);
    }
    const MAX_FILE: u64 = 512 << 20;
    let mut files = HashMap::new();
    let mut pending = vec![(dir.to_path_buf(), String::new(), 0)];
    while let Some((folder, prefix, depth)) = pending.pop() {
        for entry in std::fs::read_dir(&folder)?.flatten() {
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() && depth < 8 {
                pending.push((entry.path(), format!("{name}/"), depth + 1));
            } else if kind.is_file() && most(&name) > 0 && entry.metadata().is_ok_and(|m| m.len() <= MAX_FILE) {
                let mut data = Vec::new();
                std::fs::File::open(entry.path())?.take(most(&name) as u64).read_to_end(&mut data)?;
                files.insert(name, data);
            }
        }
        if files.len() > 4096 {
            bail!("too many files in {}", dir.display());
        }
    }
    Ok(Some(files))
}

// ── Archive parser ────────────────────────────────────────────────────────────
//
// All known PKGV versions (PKGV0001, PKGV0012, PKGV0024, …) use the same
// variable-length entry layout.

fn parse_pkg(data: &[u8], magic_offset: usize, main: &str, settings: &crate::we::Settings) -> Result<ScenePkg> {
    let mut cur = Cursor::new(data);
    cur.seek(SeekFrom::Start((magic_offset + 8) as u64))?;

    let entry_count = read_u32le(&mut cur)?;
    if entry_count > 4096 {
        bail!("implausible entry count {entry_count} in scene.pkg");
    }
    log::debug!("scene.pkg: {entry_count} entries");

    struct RawEntry {
        name: String,
        offset: u32,
        size: u32,
    }
    let mut raw: Vec<RawEntry> = Vec::with_capacity(entry_count as usize);

    for _ in 0..entry_count {
        let name_len = read_u32le(&mut cur)? as usize;
        if name_len > 512 {
            bail!("implausible entry name length {name_len}");
        }
        let mut name_buf = vec![0u8; name_len];
        cur.read_exact(&mut name_buf).context("reading entry name")?;
        let name = String::from_utf8_lossy(&name_buf).into_owned();
        let offset = read_u32le(&mut cur)?;
        let size = read_u32le(&mut cur)?;
        raw.push(RawEntry { name, offset, size });
    }

    // Data section starts right after the last entry header
    let data_start = cur.position() as usize;

    // Build a name → byte-slice lookup for all entries
    let entry_map: HashMap<String, &[u8]> = raw
        .iter()
        .filter_map(|e| {
            let start = data_start + e.offset as usize;
            let end = start.saturating_add(e.size as usize).min(data.len());
            if start < data.len() {
                Some((e.name.clone(), &data[start..end]))
            } else {
                None
            }
        })
        .collect();

    Ok(scene_from_entries(&entry_map, main, settings))
}

/// The scene described by the files of a package.
fn scene_from_entries(entry_map: &HashMap<String, &[u8]>, main: &str, settings: &crate::we::Settings) -> ScenePkg {
    let mut scene = ScenePkg::default();

    // Collect shaders and textures from every entry, in a stable order
    let mut names: Vec<&String> = entry_map.keys().collect();
    names.sort();
    for name in names {
        let payload = entry_map[name];
        let e = RawName { name };
        if e.name.ends_with(".vert") || e.name.ends_with(".frag") || e.name.contains("shader") {
            if let Ok(src) = std::str::from_utf8(payload) {
                scene.shaders.insert(e.name.clone(), src.to_owned());
            }
        } else if e.name.ends_with(".tex") {
            scene.textures.push(e.name.clone());
            scene.texture_data.insert(e.name.clone(), crate::tex::choose(payload.to_vec(), settings));
        }
    }

    // Parse the scene graph
    if let Some(payload) = entry_map.get(main).or_else(|| entry_map.get("scene.json")).or_else(|| entry_map.get("gifscene.json")) {
        parse_scene_json(payload, entry_map, &mut scene, settings);
    }

    scene
}

struct RawName<'a> {
    name: &'a String,
}

// ── scene.json parser ─────────────────────────────────────────────────────────

fn parse_scene_json(payload: &[u8], entries: &HashMap<String, &[u8]>, scene: &mut ScenePkg, settings: &crate::we::Settings) {
    let Some(mut root) = crate::we::json(payload) else {
        log::warn!("scene.json cannot be parsed");
        return;
    };
    // Values tied to the wallpaper's settings become what the settings say.
    settings.bind(&mut root);

    // Background color — space-separated RGB or RGBA floats in [0, 1]
    if let Some(cc) = root.pointer("/general/clearcolor").and_then(|v| v.as_str()) {
        let p: Vec<f32> = cc.split_whitespace().filter_map(|s| s.parse().ok()).collect();
        if p.len() >= 3 {
            scene.background = [p[0], p[1], p[2], p.get(3).copied().unwrap_or(1.0)];
        }
    }

    // Canvas dimensions from general.orthogonalprojection
    if let Some(w) = root.pointer("/general/orthogonalprojection/width").and_then(|v| v.as_f64()) {
        scene.canvas_width = w as u32;
    }
    if let Some(h) = root.pointer("/general/orthogonalprojection/height").and_then(|v| v.as_f64()) {
        scene.canvas_height = h as u32;
    }

    let objects = match root.get("objects").and_then(|v| v.as_array()) {
        Some(arr) => arr,
        None => return,
    };
    scene.total_objects = objects.len();

    let json = |name: &str| -> Option<serde_json::Value> {
        entries.get(name).and_then(|b| serde_json::from_slice(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b)).ok())
    };
    for obj in objects {
        let (node, layer) = read_object(obj, &json, settings);
        if let Some(id) = obj.get("id").and_then(|v| v.as_i64()) {
            scene.nodes.insert(id, node);
        }
        if let Some(layer) = layer {
            scene.image_object_count += 1;
            scene.layers.push(layer);
        }
    }
}

/// Where an object of scene.json is, and the layer it draws when it is a
/// picture. `json` gives the files it refers to.
pub fn read_object(
    obj: &serde_json::Value,
    json: &dyn Fn(&str) -> Option<serde_json::Value>,
    settings: &crate::we::Settings,
) -> (Node, Option<PkgLayer>) {
    let (x, y) = parse_vec3_xy(text(obj, "origin"));
    // One number scales every axis.
    let [scale_x, scale_y, _] = crate::we::vec3(&obj["scale"], [1.0; 3]);
    let angle_z = parse_vec3_z(text(obj, "angles"));
    let parent = obj.get("parent").and_then(|v| v.as_i64());
    let visible = plain(obj, "visible").and_then(|v| v.as_bool()).unwrap_or(true);
    let node = Node { x, y, scale_x, scale_y, angle: angle_z, visible, parent };

    // Image objects: "image" key is a non-null string pointing to a model JSON
    let model_path = match obj.get("image").and_then(|v| v.as_str()) {
        Some(p) => p,
        None => return (node, None), // particle / text / sound / other
    };

    // Resolve: model JSON → material path → material JSON → texture + shader
    let model_val = json(model_path);
    let mat_val = model_val.as_ref().and_then(|m| json(m.get("material")?.as_str()?));

    // First texture of the first pass, prepend "materials/" and append ".tex"
    let texture = mat_val
        .as_ref()
        .and_then(|m| m.pointer("/passes/0/textures/0"))
        .and_then(|v| v.as_str())
        .map(|stem| format!("materials/{stem}.tex"));

    let shader = mat_val.as_ref().and_then(|m| m.pointer("/passes/0/shader")).and_then(|v| v.as_str()).map(|s| s.to_owned());

    // Appearance
    let mut opacity = extract_alpha(obj.get("alpha"));
    let name = obj.get("name").and_then(|v| v.as_str()).unwrap_or("").to_owned();
    // Without its own size an image is as large as its model says.
    let model_size = model_val.as_ref().and_then(|m| Some((m.get("width")?.as_f64()? as f32, m.get("height")?.as_f64()? as f32)));
    let size = text(obj, "size").map(|s| parse_vec3_xy(Some(s))).or(model_size);
    let alignment = text(obj, "alignment").unwrap_or("center").to_owned();
    let mut color = [1.0; 3];
    if let Some(c) = text(obj, "color") {
        for (dst, v) in color.iter_mut().zip(c.split_whitespace().filter_map(|v| v.parse::<f32>().ok())) {
            *dst *= v;
        }
    }
    let look = mat_val.as_ref().and_then(|m| look_of_material(m.pointer("/passes/0")?, &obj["instance"], settings));
    if let Some([bright, solid]) = look {
        (color, opacity) = ([bright; 3], solid);
    }
    let additive = mat_val.as_ref().and_then(|m| m.pointer("/passes/0/blending")).and_then(|v| v.as_str()) == Some("additive");
    let depth = text(obj, "parallaxDepth").map(|s| parse_vec3_xy(Some(s))).unwrap_or((0.0, 0.0));

    let layer = PkgLayer {
        id: obj.get("id").and_then(|v| v.as_i64()).unwrap_or(-1),
        model: model_path.to_owned(),
        name,
        x,
        y,
        scale_x,
        scale_y,
        angle_z,
        opacity,
        own_look: look.is_some(),
        visible,
        texture,
        shader,
        parallax_depth: [depth.0, depth.1],
        parent,
        size,
        color,
        alignment,
        additive,
    };
    (node, Some(layer))
}

/// The combo of a material, which may spell its name in any case; the layer's own one comes first.
pub fn combo(pass: &serde_json::Value, instance: &serde_json::Value, name: &str) -> Option<i64> {
    let all = [instance, pass].into_iter().filter_map(|v| v["combos"].as_object());
    all.flatten().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| crate::we::plain(v).as_i64().unwrap_or(0))
}

/// Brightness and opacity of a picture whose material has its own, whatever the layer says: `genericimage` always,
/// `genericimage2` without the combo `VERSION`.
fn look_of_material(pass: &serde_json::Value, instance: &serde_json::Value, settings: &crate::we::Settings) -> Option<[f32; 2]> {
    let bright = match pass["shader"].as_str()? {
        "genericimage" => "Bright",
        "genericimage2" if combo(pass, instance, "VERSION").is_none() => "Brightness",
        _ => return None,
    };
    let value = |name: &str| {
        let all = [instance, pass];
        let set = all.iter().find_map(|v| {
            let (setting, _) = v["usershadervalues"].as_object()?.iter().find(|(_, to)| to.as_str() == Some(name))?;
            settings.get(setting)
        });
        let mut given = set.or_else(|| all.iter().find_map(|v| v["constantshadervalues"].get(name))).cloned()?;
        settings.bind(&mut given);
        crate::we::numbers(&given).first().copied().filter(|n| n.is_finite())
    };
    Some([value(bright).unwrap_or(1.0).max(0.0), value("Alpha").unwrap_or(1.0).clamp(0.0, 1.0)])
}

// ── Value helpers ─────────────────────────────────────────────────────────────

/// A property is either a plain value or `{"value": ..., "user": ...}`.
fn plain<'a>(obj: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    let v = obj.get(key)?;
    Some(v.get("value").unwrap_or(v))
}

fn text<'a>(obj: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    plain(obj, key)?.as_str()
}

/// Parse "X Y Z" string → (X, Y).  Returns (0.0, 0.0) on any error.
fn parse_vec3_xy(s: Option<&str>) -> (f32, f32) {
    let s = match s {
        Some(s) => s,
        None => return (0.0, 0.0),
    };
    let mut it = s.split_whitespace().filter_map(|x| x.parse::<f32>().ok());
    (it.next().unwrap_or(0.0), it.next().unwrap_or(0.0))
}

/// Parse "X Y Z" string → Z.  Returns 0.0 on any error.
fn parse_vec3_z(s: Option<&str>) -> f32 {
    let s = match s {
        Some(s) => s,
        None => return 0.0,
    };
    s.split_whitespace().filter_map(|x| x.parse::<f32>().ok()).nth(2).unwrap_or(0.0)
}

/// Extract opacity from an `alpha` JSON value.
/// Accepts: null/missing → 1.0 | number → value | {"value": n, …} → n.
fn extract_alpha(v: Option<&serde_json::Value>) -> f32 {
    match v {
        None | Some(serde_json::Value::Null) => 1.0,
        Some(serde_json::Value::Number(n)) => n.as_f64().unwrap_or(1.0) as f32,
        Some(serde_json::Value::Object(map)) => map.get("value").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
        _ => 1.0,
    }
}

// ── Binary reading helpers ────────────────────────────────────────────────────

fn read_u32le(cur: &mut impl std::io::Read) -> Result<u32> {
    let mut buf = [0u8; 4];
    cur.read_exact(&mut buf).context("reading u32")?;
    Ok(u32::from_le_bytes(buf))
}

// ── Public scan helper ────────────────────────────────────────────────────────

/// Return `true` if the file at `path` has a recognisable scene.pkg magic.
pub fn is_valid_pkg(path: &Path) -> bool {
    let Ok(d) = std::fs::read(path) else { return false };
    if d.len() >= 8 && d[0..8].starts_with(b"PKGV") {
        return true;
    }
    if d.len() >= 12 && d[4..12].starts_with(b"PKGV") {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_material_has_a_look_of_its_own() {
        let read = |pass: serde_json::Value| {
            let json = |name: &str| match name {
                "m.json" => Some(serde_json::json!({"material": "a.json"})),
                _ => Some(serde_json::json!({"passes": [pass]})),
            };
            let object = serde_json::json!({"id": 1, "image": "m.json", "alpha": 0.4, "brightness": 0.5, "color": "1 0 0"});
            let layer = read_object(&object, &json, &Default::default()).1.unwrap();
            (layer.own_look, layer.color, layer.opacity)
        };
        let of_layer = (false, [1.0, 0.0, 0.0], 0.4);
        assert_eq!(read(serde_json::json!({"shader": "genericimage2"})), (true, [1.0; 3], 1.0));
        let values = serde_json::json!({"Alpha": 0.25, "Brightness": 2});
        assert_eq!(read(serde_json::json!({"shader": "genericimage2", "constantshadervalues": values})), (true, [2.0; 3], 0.25));
        // The oldest one knows nothing of the layer, and has a name of its own for the brightness.
        let values = serde_json::json!({"Alpha": 0.26, "Bright": 0.5});
        for combos in [serde_json::json!({}), serde_json::json!({"VERSION": 2})] {
            let pass = serde_json::json!({"shader": "genericimage", "combos": combos, "constantshadervalues": values});
            assert_eq!(read(pass), (true, [0.5; 3], 0.26));
        }
        // Packages spell the combo both ways.
        for version in ["VERSION", "version"] {
            let pass = serde_json::json!({"shader": "genericimage2", "combos": {version: 2}, "constantshadervalues": values});
            assert_eq!(read(pass), of_layer);
        }
        assert_eq!(read(serde_json::json!({"shader": "genericimage4"})), of_layer);
    }
}
