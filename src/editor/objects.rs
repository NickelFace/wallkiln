// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! objects.rs — where the layers of a new wallpaper can come from: ready-made
//! objects, files of earlier wallpapers, and Blender, which also turns models
//! the player cannot read (OBJ, FBX, .blend) into GLB.

use super::*;
use std::process::{Command, Stdio};

/// Made for WallKiln with `editor/objects/make.py`, CC0.
macro_rules! ready {
    ($($name:literal),* $(,)?) => { &[$(($name, include_bytes!(concat!("../../editor/objects/", $name)))),*] };
}
const READY: &[(&str, &[u8])] = ready![
    "gem.glb",
    "heart.glb",
    "star.glb",
    "crystals.glb",
    "tree.glb",
    "mushroom.glb",
    "cloud.glb",
    "island.glb",
    "planet.glb",
    "rocket.glb",
    "boat.glb",
    "lantern.glb",
    "sun.svg",
    "moon.svg",
    "cloud-flat.svg",
    "sparkle.svg",
    "snowflake.svg",
    "leaf.svg",
    "bird.svg",
    "mountains.svg",
    "hills.svg",
    "skyline.svg",
    "sea.svg",
    "lightning.svg",
];
const SCRIPT: &str = include_str!("../../editor/blender.py");
/// Models that only Blender reads.
const FOREIGN: [&str; 3] = ["obj", "fbx", "blend"];
/// How long Blender may take for one model.
const PATIENCE: Duration = Duration::from_secs(240);
/// Files listed from earlier wallpapers.
const MOST: usize = 2000;

pub fn ready(name: &str) -> Option<&'static [u8]> {
    READY.iter().find(|(n, _)| *n == name).map(|(_, bytes)| *bytes)
}

/// A file of an earlier wallpaper.
pub struct Found {
    pub path: PathBuf,
    workshop: bool,
}

/// What objects.js shows. `Found` has the files behind the numbers it gives.
pub fn list(folders: &[PathBuf]) -> (Value, Vec<Found>) {
    let made: Vec<Value> = READY.iter().map(|(name, bytes)| json!({"name": name, "kind": kind(name), "size": bytes.len()})).collect();
    let (mut found, mut shown, mut seen) = (Vec::new(), Vec::new(), std::collections::HashSet::new());
    for folder in folders {
        let Ok(project) = crate::library::read_project(folder) else { continue };
        let files: Vec<PathBuf> = if folder.join("design.js").is_file() {
            let all = std::fs::read_dir(folder.join("assets")).into_iter().flatten().flatten();
            let mut all: Vec<PathBuf> = all.map(|e| e.path()).filter(|p| p.is_file()).collect();
            all.sort();
            all
        } else if matches!(crate::library::project_kind(&project).as_str(), "image" | "video") {
            project["file"].as_str().and_then(|f| crate::library::inside(folder, f)).into_iter().collect()
        } else {
            continue;
        };
        let license = project["license"].as_str().or(project["catalogue"]["license"].as_str()).unwrap_or("");
        let workshop = crate::library::rights_note(folder).is_some();
        for path in files {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let kind = kind(&name);
            // What the brush painted is of no use elsewhere.
            let painted = name
                .strip_prefix("mask")
                .and_then(|n| n.strip_suffix(".png"))
                .is_some_and(|n| n.chars().all(|c| c == '-' || c.is_ascii_digit()));
            let size = path.metadata().map_or(0, |m| m.len());
            if kind.is_empty() || painted || found.len() >= MOST || !seen.insert((name.clone(), size)) {
                continue;
            }
            shown.push(json!({"id": found.len(), "name": name, "kind": kind, "size": size, "from": project["title"], "license": license, "workshop": workshop}));
            found.push(Found { path, workshop });
        }
    }
    (json!({"ready": made, "mine": shown}), found)
}

fn kind(name: &str) -> &'static str {
    match asset_type(name).and_then(|t| t.split('/').next()) {
        Some("image") => "image",
        Some("video") => "video",
        Some("model") => "model",
        Some("audio") => "music",
        _ => "",
    }
}

/// Put an object into the design; gives the name it has there.
pub fn take(work: &mut Work, found: &Found) -> Result<String> {
    let name = add_asset(work, &found.path)?;
    // Whoever made that has a say in what becomes of it.
    work.from_workshop |= found.workshop;
    Ok(name)
}

pub fn take_ready(work: &Work, name: &str) -> Result<String> {
    let bytes = ready(name).context("there is no such object")?;
    let dir = work.dir.join("assets");
    let name = free_name(&dir, name)?;
    std::fs::write(dir.join(&name), bytes)?;
    Ok(name)
}

// ── SVG ──

/// A picture of lines often names no size, only the box it is drawn in; then a
/// browser cannot tell its shape. The size is written into it.
pub fn tidy_svg(path: &Path) -> Result<()> {
    anyhow::ensure!(path.metadata()?.len() <= 32 << 20, "an SVG file has at most 32 MB");
    let text = String::from_utf8_lossy(&std::fs::read(path)?).into_owned();
    let plain = without_pages(&text)?;
    let better = with_size(plain.as_deref().unwrap_or(&text))?;
    if let Some(better) = better.or(plain) {
        std::fs::write(path, better)?;
    }
    Ok(())
}

/// Parts of a web page inside of the picture (`foreignObject`) are left out: a
/// browser keeps a canvas with them to itself, and no preview could be made.
/// Programs that write them, such as draw.io, add a picture to show instead.
fn without_pages(text: &str) -> Result<Option<String>> {
    const TAG: &str = "foreignObject";
    let (mut out, mut rest, mut any) = (String::new(), text, false);
    while let Some(start) = rest.find(&format!("<{TAG}")) {
        any = true;
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let open = rest.find('>').context("this SVG picture is damaged")?;
        let close = format!("</{TAG}>");
        rest = if rest[..open].ends_with('/') {
            &rest[open + 1..]
        } else {
            &rest[rest.find(&close).context("this SVG picture is damaged")? + close.len()..]
        };
    }
    out.push_str(rest);
    Ok(any.then_some(out))
}

fn with_size(text: &str) -> Result<Option<String>> {
    let after = |from: usize, close: &str| text[from..].find(close).map(|n| from + n + close.len());
    // The first tag that is no comment and no declaration.
    let mut at = 0;
    let start = loop {
        at += text[at..].find('<').context("this is no SVG picture")?;
        let rest = &text[at..];
        if rest.starts_with("<!--") {
            at = after(at, "-->").context("this is no SVG picture")?;
        } else if rest.starts_with("<!") && rest.find('[').is_some_and(|b| b < rest.find('>').unwrap_or(0)) {
            at = after(at, "]>").or_else(|| after(at, ">")).context("this is no SVG picture")?;
        } else if rest.starts_with("<!") || rest.starts_with("<?") {
            at = after(at, ">").context("this is no SVG picture")?;
        } else {
            break at;
        }
    };
    let name: String = text[start + 1..].chars().take_while(|c| c.is_alphanumeric() || *c == ':').collect();
    anyhow::ensure!(name == "svg" || name.ends_with(":svg"), "this is no SVG picture");
    // Its attributes: (name, value, where it is).
    let (mut all, mut i) = (Vec::new(), start + 1 + name.len());
    let bytes = text.as_bytes();
    while i < bytes.len() && bytes[i] != b'>' && bytes[i] != b'/' {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let equals = i + text[i..].find('=').context("this SVG picture is damaged")?;
        let quote = equals + 1 + text[equals + 1..].find(['"', '\'']).context("this SVG picture is damaged")?;
        let end = quote + 1 + text[quote + 1..].find(bytes[quote] as char).context("this SVG picture is damaged")?;
        all.push((text[i..equals].trim(), &text[quote + 1..end], i..end + 1));
        i = end + 1;
    }
    let of = |key: &str| all.iter().find(|(k, ..)| *k == key).map(|(_, v, _)| *v);
    let given = |key: &str| of(key).is_some_and(|v| !v.contains('%') && v.trim().starts_with(|c: char| c.is_ascii_digit() || c == '.'));
    if given("width") && given("height") {
        return Ok(None);
    }
    let area: Vec<f64> = of("viewBox").unwrap_or("").split([' ', ',', '\n', '\t']).filter_map(|n| n.trim().parse().ok()).collect();
    let (w, h) = match area[..] {
        [_, _, w, h] if w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite() => (w, h),
        _ => (512.0, 512.0),
    };
    let k = 1024.0 / w.max(h);
    let mut out = format!("{}<{name} width=\"{:.2}\" height=\"{:.2}\"", &text[..start], w * k, h * k);
    for (key, _, place) in &all {
        if *key != "width" && *key != "height" {
            out.push(' ');
            out.push_str(&text[place.clone()]);
        }
    }
    out.push_str(&text[i..]);
    Ok(Some(out))
}

// ── Blender ──

/// Files a model came with, before Blender has read them.
fn batch(work: &Work, id: &str) -> Result<PathBuf> {
    anyhow::ensure!((1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric()), "bad name");
    Ok(work.dir.join("raw").join(id))
}

/// Where such a file goes. It keeps its name, by which the model finds it.
pub fn raw(work: &Work, id: &str, name: &str) -> Result<PathBuf> {
    let bad = |c: char| c.is_control() || "/\\:*?\"<>|".contains(c);
    anyhow::ensure!(!name.is_empty() && name.len() <= 200 && !name.starts_with('.') && !name.contains(bad), "bad file name: {name}");
    let dir = batch(work, id)?;
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(name))
}

/// Blender on this computer.
fn blender() -> Result<PathBuf> {
    if let Some(own) = std::env::var_os("WALLKILN_BLENDER") {
        return Ok(own.into());
    }
    let name = if cfg!(windows) { "blender.exe" } else { "blender" };
    let mut places: Vec<PathBuf> =
        std::env::var_os("PATH").map(|p| std::env::split_paths(&p).map(|d| d.join(name)).collect()).unwrap_or_default();
    #[cfg(windows)]
    for base in ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(std::env::var_os) {
        let all = std::fs::read_dir(PathBuf::from(base).join("Blender Foundation")).into_iter().flatten().flatten();
        let mut all: Vec<PathBuf> = all.map(|e| e.path().join(name)).collect();
        all.sort();
        places.extend(all.into_iter().rev());
    }
    #[cfg(not(windows))]
    {
        places.push("/snap/bin/blender".into());
        let flatpak = "flatpak/exports/bin/org.blender.Blender";
        places.push(PathBuf::from("/var/lib").join(flatpak));
        places.extend(dirs::data_dir().map(|d| d.join(flatpak)));
    }
    places.into_iter().find(|p| p.is_file()).context("Blender is needed for this. It is free: install it from blender.org and try again")
}

/// Run blender.py with these words. `dir` is a folder of ours, apart from the model.
fn run_blender(dir: &Path, words: &[&std::ffi::OsStr]) -> Result<()> {
    let program = blender()?;
    let tools = dir.join("tools");
    std::fs::create_dir_all(&tools)?;
    let (script, log) = (tools.join("blender.py"), tools.join(format!("{}.log", random_key())));
    std::fs::write(&script, SCRIPT)?;
    let out = std::fs::File::create(&log)?;
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // no console window
    }
    command
        .args(["--background", "--factory-startup", "--disable-autoexec", "--python-exit-code", "3", "--python"])
        .arg(&script)
        .arg("--")
        .args(words);
    let mut child =
        command.current_dir(&tools).stdin(Stdio::null()).stdout(out.try_clone()?).stderr(out).spawn().context("starting Blender")?;
    let end = Instant::now() + PATIENCE;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&log);
            anyhow::bail!("Blender took too long for this model");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let said = String::from_utf8_lossy(&std::fs::read(&log).unwrap_or_default()).into_owned();
    let _ = std::fs::remove_file(&log);
    if !status.success() || said.contains("WALLKILN: ") {
        log::warn!("Blender: {said}");
        let why = said.lines().rev().find_map(|l| l.split("WALLKILN: ").nth(1).or_else(|| l.split_once("Error: ").map(|(_, w)| w)));
        anyhow::bail!("Blender could not read this model{}", why.map(|w| format!(": {w}")).unwrap_or_default());
    }
    Ok(())
}

/// A model of any kind as a GLB among the files of the design.
fn to_glb(dir: &Path, from: &Path, stem: &str, copy: Option<&Path>) -> Result<String> {
    let made = dir.join("raw").join(format!("{}.glb", random_key()));
    std::fs::create_dir_all(dir.join("raw"))?;
    let mut words = vec!["glb".as_ref(), from.as_os_str(), made.as_os_str()];
    words.extend(copy.map(Path::as_os_str));
    let done = run_blender(dir, &words).and_then(|_| {
        anyhow::ensure!(made.is_file(), "Blender made no model of this file");
        let assets = dir.join("assets");
        let name = free_name(&assets, &format!("{stem}.glb"))?;
        std::fs::rename(&made, assets.join(&name))?;
        Ok(name)
    });
    let _ = std::fs::remove_file(&made);
    done
}

/// A file Blender has open, and the model of the design that is made from it.
struct Watch {
    file: PathBuf,
    asset: String,
    /// When it was changed last, as far as the design has it,
    has: u64,
    /// and as it was at the last look: a file that still changes is left alone.
    last: u64,
}

/// The files for Blender. They outlive the editor, and `links.json` says which
/// one a GLB was made from, by the checksum of the GLB.
pub struct Studio {
    folder: PathBuf,
    watched: Vec<Watch>,
}

fn changed(file: &Path) -> u64 {
    let at = file.metadata().and_then(|m| m.modified()).ok();
    at.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64)
}

impl Studio {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder, watched: Vec::new() }
    }

    fn links(&self) -> serde_json::Map<String, Value> {
        let text = std::fs::read_to_string(self.folder.join("links.json")).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn link(&self, glb: &Path, file: &Path, has: u64) -> Result<()> {
        let mut all = self.links();
        all.retain(|_, l| l["file"].as_str().is_some_and(|f| self.folder.join(f).is_file()));
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        all.insert(crate::catalogue::checksum(glb)?.1, json!({"file": name, "has": has}));
        let part = self.folder.join(format!("links.{}.part", std::process::id()));
        std::fs::write(&part, serde_json::to_string_pretty(&all)?)?;
        std::fs::rename(part, self.folder.join("links.json"))?;
        Ok(())
    }

    fn free(&self, stem: &str) -> Result<PathBuf> {
        std::fs::create_dir_all(&self.folder)?;
        let name = |n: u32| if n == 1 { format!("{stem}.blend") } else { format!("{stem}-{n}.blend") };
        Ok((1..).map(|n| self.folder.join(name(n))).find(|p| !p.exists()).expect("some number is free"))
    }

    /// Models of files that came together as `id`, for example an OBJ with its MTL and pictures.
    pub fn convert(&self, dir: &Path, id: &str, from: &Path) -> Result<Vec<String>> {
        let mut names = Vec::new();
        let mut files: Vec<PathBuf> =
            std::fs::read_dir(from).with_context(|| format!("no files {id}"))?.flatten().map(|e| e.path()).collect();
        files.sort();
        for file in files.iter().filter(|f| foreign(&f.to_string_lossy())) {
            let stem = stem(&file.file_name().unwrap_or_default().to_string_lossy());
            // The file for Blender stays, so that it can be changed later.
            let copy = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("blend")).then(|| self.free(&stem)).transpose()?;
            let name = to_glb(dir, file, &stem, copy.as_deref())?;
            if let Some(copy) = copy.filter(|c| c.is_file()) {
                self.link(&dir.join("assets").join(&name), &copy, changed(&copy))?;
            }
            names.push(name);
        }
        anyhow::ensure!(!names.is_empty(), "there is no model among these files");
        Ok(names)
    }

    /// Open a model of the design in Blender, or a new one. Gives the model the design is to show.
    pub fn open(&mut self, dir: &Path, asset: Option<&str>) -> Result<String> {
        let program = blender()?;
        let assets = dir.join("assets");
        let (file, name) = match asset {
            None => {
                let file = self.free("model")?;
                run_blender(dir, &["new".as_ref(), file.as_os_str()])?;
                let name = to_glb(dir, &file, "model", None)?;
                (file, name)
            }
            Some(asset) => {
                let glb = assets.join(asset);
                anyhow::ensure!(is_plain(asset) && kind(asset) == "model" && glb.is_file(), "there is no model {asset}");
                let known = self.links().get(&crate::catalogue::checksum(&glb)?.1).cloned().unwrap_or_default();
                let file = known["file"].as_str().filter(|f| !f.contains(['/', '\\'])).map(|f| self.folder.join(f)).filter(|f| f.is_file());
                match file {
                    // Changed in Blender while no editor was there to see it.
                    Some(file) if known["has"].as_u64() != Some(changed(&file)) => {
                        let name = to_glb(dir, &file, &stem(asset), None)?;
                        (file, name)
                    }
                    Some(file) => (file, asset.to_owned()),
                    None => {
                        let file = self.free(&stem(asset))?;
                        run_blender(dir, &["blend".as_ref(), glb.as_os_str(), file.as_os_str()])?;
                        anyhow::ensure!(file.is_file(), "Blender made no file of this model");
                        (file, asset.to_owned())
                    }
                }
            }
        };
        let has = changed(&file);
        self.link(&assets.join(&name), &file, has)?;
        self.watched.retain(|w| w.file != file);
        self.watched.push(Watch { file: file.clone(), asset: name.clone(), has, last: has });
        let mut child = Command::new(program);
        child.arg("--disable-autoexec").arg(&file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let mut child = child.spawn().context("starting Blender")?;
        std::thread::spawn(move || child.wait());
        Ok(name)
    }

    /// Models whose files were saved in Blender since the last question: what they were, and what they are now.
    pub fn news(&mut self, dir: &Path) -> Vec<Value> {
        let mut out = Vec::new();
        for i in 0..self.watched.len() {
            let (file, now) = (self.watched[i].file.clone(), changed(&self.watched[i].file));
            let still = std::mem::replace(&mut self.watched[i].last, now) == now;
            if now == 0 || !still || now == self.watched[i].has {
                continue;
            }
            self.watched[i].has = now;
            let old = self.watched[i].asset.clone();
            let made = to_glb(dir, &file, &stem(&old), None).and_then(|name| {
                self.link(&dir.join("assets").join(&name), &file, now)?;
                Ok(name)
            });
            match made {
                Ok(name) => {
                    self.watched[i].asset = name.clone();
                    out.push(json!({"old": old, "name": name}));
                }
                Err(e) => out.push(json!({"old": old, "error": format!("{e:#}")})),
            }
        }
        out
    }
}

fn foreign(name: &str) -> bool {
    Path::new(name).extension().and_then(|e| e.to_str()).is_some_and(|e| FOREIGN.contains(&e.to_ascii_lowercase().as_str()))
}

/// `monkey` of `monkey-3.glb`, with letters a file of a design may have.
fn stem(name: &str) -> String {
    let stem = Path::new(name).file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let stem = match stem.rsplit_once('-') {
        Some((before, n)) if !before.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => before.to_owned(),
        _ => stem,
    };
    let stem: String = stem.chars().take(40).map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
    if stem.is_empty() {
        "model".into()
    } else {
        stem
    }
}

/// What objects.js asks for. `None`: it is no question for here.
pub fn post(server: &Server, reader: &mut BufReader<TcpStream>, route: &str, request: &Request) -> Option<Result<Value>> {
    let words: HashMap<&str, String> = request.query.split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (k, decode(v))).collect();
    let word = |key: &str| words.get(key).map(String::as_str);
    let dir = || lock(&server.work).dir.clone();
    Some(match route {
        "take" => (|| {
            let mut work = lock(&server.work);
            let name = match (word("ready"), word("id").and_then(|n| n.parse::<usize>().ok())) {
                (Some(name), _) => take_ready(&work, name)?,
                (None, Some(id)) => take(&mut work, lock(&server.found).get(id).context("there is no such object")?)?,
                _ => anyhow::bail!("which object?"),
            };
            Ok(json!({ "name": name }))
        })(),
        "raw" => (|| {
            anyhow::ensure!(request.length <= MAX_ASSET, "the file is larger than 2 GB");
            let path = raw(&lock(&server.work), word("batch").unwrap_or(""), word("name").unwrap_or(""))?;
            let copied = std::io::copy(&mut reader.by_ref().take(request.length), &mut std::fs::File::create(&path)?)?;
            anyhow::ensure!(copied == request.length, "the file did not arrive whole");
            Ok(json!({}))
        })(),
        "convert" => (|| {
            let id = word("batch").unwrap_or("");
            let from = batch(&lock(&server.work), id)?;
            let made = lock(&server.studio).convert(&dir(), id, &from);
            let _ = std::fs::remove_dir_all(&from);
            Ok(json!({ "names": made? }))
        })(),
        "blender" => {
            let dir = dir();
            lock(&server.studio).open(&dir, word("name")).map(|name| json!({ "name": name }))
        }
        "blender-news" => {
            let dir = dir();
            Ok(lock(&server.studio).news(&dir).into())
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wallkiln-objects-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        dir
    }

    #[test]
    fn an_svg_without_a_size_gets_one() {
        let of = |t: &str| with_size(t).unwrap();
        assert_eq!(of("<svg width='10' height=\"5mm\" viewBox=\"0 0 1 1\"><g/></svg>"), None);
        let made = of("<?xml version=\"1.0\"?><!DOCTYPE svg [<!ENTITY a \"b\">]><!-- <svg> --><svg xmlns=\"x\" width=\"100%\" viewBox=\"0 0 20 10\" ><g/></svg>").unwrap();
        assert!(made.contains("--><svg width=\"1024.00\" height=\"512.00\" xmlns=\"x\" viewBox=\"0 0 20 10\"><g/></svg>"), "{made}");
        assert!(of("<svg><g/></svg>").unwrap().starts_with("<svg width=\"1024.00\" height=\"1024.00\"><g/>"));
        let plain =
            without_pages("<svg><switch><foreignObject width='1'><b>x</b></foreignObject><g/></switch><foreignObject/></svg>").unwrap();
        assert_eq!(plain.as_deref(), Some("<svg><switch><g/></switch></svg>"));
        assert!(without_pages("<svg/>").unwrap().is_none() && without_pages("<svg><foreignObject>").is_err());
        for bad in ["", "text", "<html></html>", "<svg width=", "<!-- <svg/>"] {
            assert!(with_size(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn ready_made_objects_are_whole() {
        for (name, bytes) in READY {
            match kind(name) {
                "model" => assert_eq!(
                    (&bytes[..4], u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize),
                    (&b"glTF"[..], bytes.len()),
                    "{name}"
                ),
                "image" => assert_eq!(with_size(std::str::from_utf8(bytes).unwrap()).unwrap(), None, "{name}"),
                other => panic!("{name} is {other}"),
            }
        }
    }

    #[test]
    fn files_of_earlier_wallpapers_are_found_once() {
        let tmp = temp("list");
        let folder = |name: &str, project: Value| {
            let dir = tmp.join(name);
            std::fs::create_dir_all(dir.join("assets")).unwrap();
            std::fs::write(dir.join("project.json"), project.to_string()).unwrap();
            dir
        };
        let a = folder("a", json!({"title": "A", "type": "web", "file": "x.html", "license": "CC0"}));
        let b = folder("b", json!({"title": "B", "type": "web", "file": "x.html", "workshopid": "5"}));
        let c = folder("c", json!({"title": "C", "type": "web", "file": "x.html"}));
        for (dir, name) in [(&a, "cat.png"), (&a, "mask-2.png"), (&a, "song.ogg"), (&b, "cat.png"), (&b, "ship.glb"), (&c, "other.png")] {
            std::fs::write(dir.join("assets").join(name), b"1").unwrap();
        }
        for dir in [&a, &b] {
            std::fs::write(dir.join("design.js"), "x").unwrap();
        }
        let (shown, found) = list(&[a, b, c]);
        let names: Vec<_> =
            shown["mine"].as_array().unwrap().iter().map(|o| (o["name"].as_str().unwrap(), o["from"].as_str().unwrap())).collect();
        assert_eq!(
            names,
            [("cat.png", "A"), ("song.ogg", "A"), ("ship.glb", "B")],
            "no masks, nothing twice, nothing of pages made elsewhere"
        );
        assert_eq!((shown["mine"][0]["license"].as_str(), shown["ready"].as_array().unwrap().len()), (Some("CC0"), READY.len()));

        let mut work = super::super::open(None, &tmp).unwrap();
        assert_eq!(take(&mut work, &found[0]).unwrap(), "cat.png");
        assert!(!work.from_workshop);
        take(&mut work, &found[2]).unwrap();
        assert!(work.from_workshop, "what is made with content of the Workshop says so");
        assert_eq!((take_ready(&work, "gem.glb").unwrap(), take_ready(&work, "gem.glb").unwrap()), ("gem.glb".into(), "gem-2.glb".into()));
        assert!(take_ready(&work, "../gem.glb").is_err());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn files_that_come_with_a_model_stay_in_their_folder() {
        let tmp = temp("raw");
        let work = super::super::open(None, &tmp).unwrap();
        assert_eq!(raw(&work, "ab1", "My cat (2).mtl").unwrap(), tmp.join("raw/ab1/My cat (2).mtl"));
        for (id, name) in [("ab1", "../x"), ("ab1", ".x"), ("ab1", "a\\b"), ("..", "x"), ("", "x"), ("a/b", "x"), ("ab1", "")] {
            assert!(raw(&work, id, name).is_err(), "{id} {name}");
        }
        assert_eq!((stem("monkey-12.glb"), stem("a b.obj"), stem("-3.glb")), ("monkey".into(), "a_b".into(), "-3".into()));
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    /// With Blender on this computer: an OBJ, a file changed in Blender, and one opened again.
    #[test]
    #[ignore = "needs Blender"]
    fn blender_reads_models_and_brings_changes_back() {
        let tmp = temp("blender");
        let work = super::super::open(None, &tmp).unwrap();
        let mut studio = Studio::new(tmp.join("studio"));
        std::fs::write(raw(&work, "a", "my tri.obj").unwrap(), "mtllib t.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl red\nf 1 2 3\n").unwrap();
        std::fs::write(raw(&work, "a", "t.mtl").unwrap(), "newmtl red\nKd 1 0 0\n").unwrap();
        let names = studio.convert(&tmp, "a", &tmp.join("raw/a")).unwrap();
        assert_eq!(names, ["my_tri.glb"]);
        let glb = std::fs::read(tmp.join("assets/my_tri.glb")).unwrap();
        assert!(String::from_utf8_lossy(&glb).contains("\"red\""));
        std::fs::write(raw(&work, "b", "bad.obj").unwrap(), "nothing").unwrap();
        assert!(studio.convert(&tmp, "b", &tmp.join("raw/b")).unwrap_err().to_string().contains("no model"));

        // As `open` does, without its window.
        let file = studio.free("my_tri").unwrap();
        run_blender(&tmp, &["blend".as_ref(), tmp.join("assets/my_tri.glb").as_os_str(), file.as_os_str()]).unwrap();
        let has = changed(&file);
        studio.watched.push(Watch { file: file.clone(), asset: names[0].clone(), has, last: has });
        assert!(studio.news(&tmp).is_empty());
        std::thread::sleep(Duration::from_millis(20));
        run_blender(&tmp, &["new".as_ref(), file.as_os_str()]).unwrap();
        assert!(studio.news(&tmp).is_empty(), "it may still be written");
        assert_eq!(studio.news(&tmp), [json!({"old": "my_tri.glb", "name": "my_tri-2.glb"})]);
        assert!(studio.news(&tmp).is_empty());
        let sum = crate::catalogue::checksum(&tmp.join("assets/my_tri-2.glb")).unwrap().1;
        assert_eq!(studio.links()[&sum]["file"], "my_tri.blend");

        // A .blend keeps its own file.
        std::fs::copy(&file, raw(&work, "c", "Cube.blend").unwrap()).unwrap();
        let cube = studio.convert(&tmp, "c", &tmp.join("raw/c")).unwrap();
        assert!(tmp.join("studio/Cube.blend").is_file() && cube == ["Cube.glb"]);
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
