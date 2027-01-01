// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! page.rs — layers of the editor over a web wallpaper that was not made in it.
//!
//! Such a page cannot be taken apart, so it is kept as it is: its files are
//! copied, and a copy of the page itself loads `over.js`, which draws the
//! layers above it. Everything of the editor is in the folder `LAYERS`, where it
//! takes no name the page uses.
//!
//! While it is edited the page is somebody else's code beside the editor. It is
//! served from an address of its own, so that for the browser it is another
//! site, and it reaches neither the editor nor the network.

use super::*;

/// What the editor adds to the folder of a page.
pub const LAYERS: &str = "wallkiln-layers";
/// In `LAYERS`: what the wallpaper was before (`project`, `file`, `preview`) and the page made from it.
const ABOUT: &str = "page.json";
const OVER: &str = include_str!("../../editor/over.js");
const BENEATH: &str = include_str!("../../editor/beneath.js");
/// As web.rs allows a page on the desktop, and only the editor may show it.
const POLICY: &str = "default-src 'self' data: blob: 'unsafe-inline' 'unsafe-eval'; form-action 'none'";

/// The page under the layers.
pub struct Under {
    /// Where its files are: the wallpaper it came from, or the one it was saved as.
    folder: PathBuf,
    /// The page, from there.
    file: String,
    /// Its project.json as it was, with the values its user had chosen.
    project: Value,
    preview: Option<PathBuf>,
    /// What the page is given while it is edited, as JSON.
    properties: String,
}

/// Where the design of a wallpaper is: in its folder, or beside the page it lies over.
pub fn home(folder: &Path) -> PathBuf {
    if is_over_page(folder) {
        folder.join(LAYERS)
    } else {
        folder.to_path_buf()
    }
}

pub fn is_over_page(folder: &Path) -> bool {
    folder.join(LAYERS).join(ABOUT).is_file()
}

/// The page of a web wallpaper, when it is there. A preset has that of the wallpaper it changes.
pub fn page_of(folder: &Path) -> Option<(PathBuf, String)> {
    let base = crate::library::resolve_preset(folder).0;
    let project = crate::library::read_project(&base).ok()?;
    let file = project["file"].as_str()?.to_owned();
    // A page from the internet has none of its own to lay layers over.
    if crate::address::of(&base).is_some() {
        return None;
    }
    let there = crate::library::project_kind(&project) == "web" && crate::library::inside(&base, &file).is_some_and(|p| p.is_file());
    there.then_some((base, file))
}

impl Under {
    /// A page opened for the first time.
    pub fn new(folder: &Path) -> Result<Under> {
        let (base, file) = page_of(folder).context("its page is missing")?;
        // `./index.html` and `a\b.html` as they are in an address.
        let file = file.replace('\\', "/").split('/').filter(|p| !matches!(*p, "" | ".")).collect::<Vec<_>>().join("/");
        let mut project = crate::library::read_project(&base)?;
        project["general"]["properties"] = crate::web::chosen(folder)?;
        let own = crate::library::read_project(folder)?;
        let picture = |folder: &Path, project: &Value| project["preview"].as_str().and_then(|p| crate::library::inside(folder, p));
        let preview = picture(folder, &own).or_else(|| picture(&base, &project));
        Ok(Under { folder: base, file, project, preview, properties: crate::web::properties(folder)? })
    }

    /// The one under a design that was saved before.
    pub fn again(folder: &Path) -> Result<Under> {
        let about: Value =
            serde_json::from_str(&std::fs::read_to_string(folder.join(LAYERS).join(ABOUT))?).context("page.json is damaged")?;
        let file = about["file"].as_str().context("page.json names no page")?.to_owned();
        anyhow::ensure!(crate::library::inside(folder, &file).is_some(), "the page {file} is missing");
        let preview = about["preview"].as_str().and_then(|p| crate::library::inside(&folder.join(LAYERS), p));
        Ok(Under {
            folder: folder.to_path_buf(),
            file,
            project: about["project"].clone(),
            preview,
            properties: crate::web::properties(folder)?,
        })
    }

    /// Names of the settings the page has itself.
    pub fn names(&self) -> Vec<&String> {
        self.project["general"]["properties"].as_object().into_iter().flat_map(|p| p.keys()).collect()
    }

    /// The project.json to begin with: that of the page, without what says where it came from.
    pub fn project(&self) -> Value {
        let mut project = self.project.clone();
        for gone in ["workshopid", "workshopurl", "catalogue", "stands_for", "dependency", "preset", "tags", "license", "preview"] {
            project.as_object_mut().map(|p| p.remove(gone));
        }
        project
    }

    /// Put the page with its files into the new folder `to`, and the page that shows the
    /// layers too; its name. `said` goes into that page as it is.
    pub fn write(&self, to: &Path, design: &Value, version: &str, said: &str) -> Result<String> {
        crate::library::copy_folder(&self.folder, to)?;
        // What an earlier save put there.
        let about = std::fs::read_to_string(to.join(LAYERS).join(ABOUT)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
        if let Some(made) = about.as_ref().and_then(|a| a["made"].as_str()).filter(|m| *m != self.file) {
            if let Some(made) = crate::library::inside(to, made) {
                std::fs::remove_file(made)?;
            }
        }
        let layers = to.join(LAYERS);
        let _ = std::fs::remove_dir_all(&layers);
        std::fs::create_dir_all(layers.join("assets"))?;
        let preview = match &self.preview {
            Some(from) => {
                let name = format!("under.{}", from.extension().unwrap_or_default().to_string_lossy());
                std::fs::copy(from, layers.join(&name))?;
                Some(name)
            }
            None => None,
        };
        let (folder, _) = self.file.rsplit_once('/').unwrap_or(("", ""));
        let name = format!("wallpaper-{version}.html");
        let made = if folder.is_empty() { name } else { format!("{folder}/{name}") };
        let up = "../".repeat(Path::new(folder).components().filter(|c| matches!(c, std::path::Component::Normal(_))).count());
        let html = std::fs::read(to.join(&self.file))?;
        let script = format!("{said}<script charset=\"utf-8\" src=\"{up}{LAYERS}/over.js?{version}\"></script>");
        std::fs::write(to.join(&made), with_first(&html, &script))?;
        std::fs::write(
            layers.join("over.js"),
            // In a function, so that none of its names meets one of the page.
            format!("(() => {{\n{PLAYER}\nconst DESIGN = {};\n{OVER}\n}})();\n", serde_json::to_string(design)?),
        )?;
        let about = json!({"file": self.file, "made": made, "preview": preview, "project": self.project});
        std::fs::write(layers.join(ABOUT), serde_json::to_string_pretty(&about)?)?;
        Ok(made)
    }
}

/// `html` with `first` before anything else in it; only a doctype stays in front.
fn with_first(html: &[u8], first: &str) -> Vec<u8> {
    let start = if html.starts_with(b"\xef\xbb\xbf") { 3 } else { 0 };
    let lead = start + html[start..].iter().take_while(|b| b.is_ascii_whitespace()).count();
    let doctype = html.get(lead..lead + 9).is_some_and(|d| d.eq_ignore_ascii_case(b"<!doctype"));
    let at = if doctype { html[lead..].iter().position(|b| *b == b'>').map_or(start, |i| lead + i + 1) } else { start };
    [&html[..at], first.as_bytes(), &html[at..]].concat()
}

/// The page on an address of its own, for as long as the editor runs.
pub struct Site {
    under: Arc<Under>,
    key: String,
    host: String,
    /// The address of the editor, the only one that may show it.
    editor: String,
}

impl Site {
    pub fn open(under: Arc<Under>, editor: &str) -> Result<Site> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).context("opening the page")?;
        let (key, host) = (random_key(), listener.local_addr()?.to_string());
        let shared = Arc::new(Site { under: under.clone(), key: key.clone(), host: host.clone(), editor: editor.to_owned() });
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let site = shared.clone();
                std::thread::spawn(move || {
                    if let Err(e) = site.answer(stream) {
                        log::debug!("page: {e:#}");
                    }
                });
            }
        });
        Ok(Site { under, key, host, editor: editor.to_owned() })
    }

    pub fn origin(&self) -> String {
        format!("http://{}", self.host)
    }

    pub fn url(&self) -> String {
        let file: Vec<String> = self.under.file.split('/').map(encode).collect();
        format!("http://{}/{}/{}", self.host, self.key, file.join("/"))
    }

    fn answer(&self, mut stream: TcpStream) -> Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(60)))?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let request = read_request(&mut reader)?;
        let route = request.path.strip_prefix('/').and_then(|p| p.strip_prefix(self.key.as_str())).and_then(|p| p.strip_prefix('/'));
        let Some(route) = route.filter(|_| request.headers.get("host") == Some(&self.host) && request.method == "GET") else {
            return refuse(&mut stream, "404 Not Found", "nothing here");
        };
        let name = decode(route);
        let Some(path) = crate::library::inside(&self.under.folder, &name).filter(|p| p.is_file()) else {
            return refuse(&mut stream, "404 Not Found", "no such file");
        };
        let kind = type_of(&name);
        let policy = format!("Content-Security-Policy: {POLICY}; frame-ancestors 'self' http://{}\r\n", self.editor);
        if name == self.under.file {
            // JSON is also a JavaScript value; `<` could end the script.
            let given = self.under.properties.replace('<', "\\u003c");
            let language = serde_json::to_string(crate::i18n::current())?;
            let shim = format!("<script>(() => {{ const GIVEN = {given}, LANGUAGE = {language};\n{BENEATH}\n}})();</script>");
            let html = with_first(&std::fs::read(&path)?, &shim);
            head(&mut stream, "200 OK", kind, &policy, html.len() as u64)?;
            stream.write_all(&html)?;
            return Ok(());
        }
        let mut file = std::fs::File::open(&path)?;
        let size = file.metadata()?.len();
        let part = request.headers.get("range").and_then(|r| part_of(r, size));
        let (from, to) = part.unwrap_or((0, size));
        let mut extra = format!("Accept-Ranges: bytes\r\n{policy}");
        if part.is_some() {
            extra.push_str(&format!("Content-Range: bytes {from}-{}/{size}\r\n", to - 1));
        }
        head(&mut stream, if part.is_some() { "206 Partial Content" } else { "200 OK" }, kind, &extra, to - from)?;
        file.seek(std::io::SeekFrom::Start(from))?;
        std::io::copy(&mut file.take(to - from), &mut stream)?;
        Ok(())
    }
}

fn head(stream: &mut TcpStream, status: &str, kind: &str, extra: &str, length: u64) -> Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\nConnection: close\r\nCache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\n{extra}\r\n"
    )?;
    Ok(())
}

/// The picture of the page, for previews: a page of another site cannot be drawn.
pub fn send_picture(stream: &mut TcpStream, under: &Under) -> Result<()> {
    let Some(path) = &under.preview else { return refuse(stream, "404 Not Found", "it has no picture") };
    send_file(stream, path, asset_type(&path.to_string_lossy()).unwrap_or("application/octet-stream"), None)
}

fn encode(name: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.~".contains(&b);
    name.bytes().map(|b| if plain(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn type_of(name: &str) -> &'static str {
    let extension = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match extension.as_str() {
        "html" | "htm" => "text/html",
        "xhtml" => "application/xhtml+xml",
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "json" => "application/json",
        "wasm" => "application/wasm",
        "txt" | "glsl" | "vert" | "frag" => "text/plain",
        _ => asset_type(name).unwrap_or("application/octet-stream"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGINAL: &str = r#"{"title": "Sea", "type": "web", "file": "dist/index.html", "preview": "preview.jpg", "workshopid": "5",
        "license": "CC0", "general": {"supportsaudioprocessing": true, "properties": {"waves": {"type": "slider", "value": 3, "order": 1}}}}"#;

    fn page(tag: &str) -> (PathBuf, PathBuf) {
        let tmp = std::env::temp_dir().join(format!("wallkiln-page-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let folder = tmp.join("lib/Sea");
        std::fs::create_dir_all(folder.join("dist/assets")).unwrap();
        std::fs::create_dir_all(tmp.join("work/assets")).unwrap();
        std::fs::write(folder.join("project.json"), ORIGINAL).unwrap();
        std::fs::write(folder.join("preview.jpg"), "theirs").unwrap();
        std::fs::write(folder.join("dist/index.html"), "<!DOCTYPE html>\n<title>Sea</title><script src=design.js></script>").unwrap();
        std::fs::write(folder.join("dist/design.js"), "their own file").unwrap();
        (tmp, folder)
    }

    fn design(layers: Value) -> Value {
        json!({"format": 14, "width": 1920, "height": 1080, "page": {"bright": 80}, "layers": layers})
    }

    #[test]
    fn layers_lie_over_a_copy_of_the_page_and_can_be_changed_again() {
        let (tmp, folder) = page("over");
        let root = tmp.join("lib");
        assert!(can_edit(&folder) && !can_take_apart(&folder));
        let mut work = super::super::open(Some(&folder), &tmp.join("work")).unwrap();
        assert!(work.copy && work.folder.is_none() && work.from_workshop && work.license == "CC0");
        assert!(work.design["page"].is_object());
        std::fs::write(tmp.join("work/assets/a.png"), "picture").unwrap();
        work.preview = Some(b"ours".to_vec());
        let layer = json!([{"id": "l1", "type": "image", "asset": "a.png"}]);
        let own = json!({"s1": {"type": "bool", "value": true, "order": 1}});
        let wanted = json!({"title": "Sea", "design": design(layer.clone()), "properties": own});
        let saved = save(&mut work, &root, &wanted).unwrap();

        // The original is as it was.
        assert_eq!(std::fs::read_to_string(folder.join("project.json")).unwrap(), ORIGINAL);
        assert!(!folder.join(LAYERS).exists() && saved != folder);
        let project = crate::library::read_project(&saved).unwrap();
        assert!(project["workshopid"].is_null() && project["made_from_workshop"] == true);
        assert_eq!(project["general"]["supportsaudioprocessing"], true, "the page still hears");
        let properties = &project["general"]["properties"];
        assert!(properties["waves"]["value"] == 3 && properties["s1"]["order"].as_f64() > properties["waves"]["order"].as_f64());
        let first = project["file"].as_str().unwrap().to_owned();
        let html = std::fs::read_to_string(saved.join(&first)).unwrap();
        assert!(first.starts_with("dist/wallpaper-") && html.starts_with("<!DOCTYPE html>"), "{html}");
        assert!(html.find("../wallkiln-layers/over.js").unwrap() < html.find("<title>").unwrap(), "{html}");
        assert_eq!(std::fs::read_to_string(saved.join("dist/design.js")).unwrap(), "their own file");
        assert!(saved.join(LAYERS).join("assets/a.png").is_file());
        assert_eq!(std::fs::read(saved.join("preview.jpg")).unwrap(), b"theirs");
        assert_eq!(project["preview"], "wallkiln-layers/preview.jpg");

        // Opened again it is changed in place, over the same page.
        std::fs::create_dir_all(tmp.join("work2/assets")).unwrap();
        let mut again = super::super::open(Some(&saved), &tmp.join("work2")).unwrap();
        assert!(!again.copy && again.design["layers"] == layer && again.design["page"]["bright"] == 80);
        let second = save(&mut again, &root, &json!({"title": "Sea", "design": design(json!([]))})).unwrap();
        assert_eq!(second, saved);
        let project = crate::library::read_project(&saved).unwrap();
        assert!(project["file"] != first.as_str() && !saved.join(&first).exists(), "the page before is gone");
        assert!(saved.join("dist/index.html").is_file() && !saved.join(LAYERS).join("assets/a.png").exists());
        assert!(project["general"]["properties"].get("s1").is_none() && project["general"]["properties"]["waves"].is_object());
        // And once more by the same editor.
        save(&mut again, &root, &json!({"title": "Sea", "design": design(json!([]))})).unwrap();
        assert_eq!(std::fs::read_dir(saved.join("dist")).unwrap().flatten().filter(|e| e.path().is_file()).count(), 3);
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn a_page_is_served_apart_from_the_editor_and_without_a_network() {
        let (tmp, folder) = page("site");
        std::fs::write(tmp.join("secret.txt"), "x").unwrap();
        let site = Site::open(Arc::new(Under::new(&folder).unwrap()), "127.0.0.1:1").unwrap();
        let ask = |path: &str| {
            let mut stream = TcpStream::connect(&site.host).unwrap();
            write!(stream, "GET {path} HTTP/1.1\r\nHost: {}\r\n\r\n", site.host).unwrap();
            let mut all = String::new();
            stream.read_to_string(&mut all).unwrap();
            all
        };
        let base = format!("/{}", site.key);
        let html = ask(&format!("{base}/dist/index.html"));
        assert!(html.contains("default-src 'self'") && html.contains("frame-ancestors 'self' http://127.0.0.1:1"), "{html}");
        assert!(html.contains("\"waves\"") && html.contains("wallpaperRegisterAudioListener"), "{html}");
        assert!(ask(&format!("{base}/dist/design.js")).contains("text/javascript"));
        assert!(ask(&format!("{base}/../../secret.txt")).starts_with("HTTP/1.1 404"));
        assert!(ask(&format!("{base}/%2e%2e/%2e%2e/secret.txt")).starts_with("HTTP/1.1 404"));
        assert!(ask("/dist/index.html").starts_with("HTTP/1.1 404"), "without the key");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn only_a_doctype_stays_in_front() {
        for (html, out) in [
            ("<!doctype html><p>", "<!doctype html>X<p>"),
            ("\u{feff}\n<!DOCTYPE html>\n<p>", "\u{feff}\n<!DOCTYPE html>X\n<p>"),
            ("<p>", "X<p>"),
            ("", "X"),
        ] {
            assert_eq!(with_first(html.as_bytes(), "X"), out.as_bytes());
        }
    }
}
