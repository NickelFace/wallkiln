// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! frame.rs — a picture of one moment of a design, for an assistant.
//!
//! A browser without a window draws it with the player of the wallpaper
//! itself and sends it back. The page is served to this computer only, under a
//! random key, for as long as that takes.

use super::*;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Sender};

const PAGE: &str = "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>WallKiln</title></head>\
    <body><canvas id=\"view\"></canvas><script src=\"player.js\"></script><script src=\"frame.js\"></script></body></html>\n";
const PATIENCE: Duration = Duration::from_secs(60);

struct Job {
    key: String,
    host: String,
    assets: PathBuf,
    /// What the page is to draw, as JSON.
    job: String,
    done: Mutex<Sender<Result<Vec<u8>, String>>>,
    /// What the code of the design said: errors, and what it logged.
    said: Mutex<String>,
}

/// A JPEG of `design` at `second`, `width` pixels wide, at `hour` of the day
/// (or the present one), and what its code said.
pub fn picture(work: &Work, design: &Value, second: f64, hour: Option<f64>, width: u32) -> Result<(Vec<u8>, String)> {
    let (w, h) = (design["width"].as_f64().context("no width")?, design["height"].as_f64().context("no height")?);
    let height = (width as f64 * h / w).round().clamp(16.0, 4096.0);
    let listener = TcpListener::bind(("127.0.0.1", 0)).context("opening the page")?;
    listener.set_nonblocking(true)?;
    let (send, done) = channel();
    let job = Arc::new(Job {
        key: random_key(),
        host: listener.local_addr()?.to_string(),
        assets: work.dir.join("assets"),
        job: json!({"design": design, "second": second, "hour": hour, "width": width, "height": height}).to_string(),
        done: Mutex::new(send),
        said: Default::default(),
    });
    let profile = work.dir.join("browser");
    let mut browser = start(&format!("http://{}/{}/", job.host, job.key), &profile)?;
    #[cfg(windows)]
    let family = crate::win::Family::of(&browser);
    let end = Instant::now() + PATIENCE;
    let drawn = loop {
        if let Ok((stream, _)) = listener.accept() {
            let job = job.clone();
            std::thread::spawn(move || {
                if let Err(e) = stream.set_nonblocking(false).map_err(Into::into).and_then(|_| answer(&job, stream)) {
                    log::debug!("frame: {e:#}");
                }
            });
            continue;
        }
        if let Ok(drawn) = done.try_recv() {
            break drawn.map_err(|e| anyhow::anyhow!("the picture could not be drawn: {e}"));
        }
        if Instant::now() > end {
            break Err(anyhow::anyhow!("the browser did not draw the picture within {} seconds", PATIENCE.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    #[cfg(windows)]
    drop(family);
    let _ = browser.kill();
    let _ = browser.wait();
    // Its helpers let go of their files a little later.
    for _ in 0..20 {
        if std::fs::remove_dir_all(&profile).is_ok() || !profile.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let said = lock(&job.said).clone();
    drawn.map(|picture| (picture, said))
}

fn start(url: &str, profile: &Path) -> Result<Child> {
    std::fs::create_dir_all(profile)?;
    let quiet = |command: &mut Command| command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let chromium = |program: &Path| {
        let mut command = Command::new(program);
        command
            .args(["--headless=new", "--no-first-run", "--no-default-browser-check", "--disable-extensions", "--disable-sync"])
            .args(["--disable-background-networking", "--disable-component-update", "--mute-audio", "--window-size=1280,720"])
            // WebGL for 3D models and bending: without a window there is often no graphics card, and only
            // with this the browser then computes it itself. The page is WallKiln's own.
            .arg("--enable-unsafe-swiftshader")
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg(url);
        quiet(&mut command)
    };
    #[cfg(windows)]
    return chromium(&edge().context("Microsoft Edge, which draws the picture, is not installed")?).context("starting Edge");
    #[cfg(not(windows))]
    {
        for name in ["chromium", "chromium-browser", "google-chrome-stable", "google-chrome", "microsoft-edge-stable", "brave-browser"] {
            if let Ok(child) = chromium(Path::new(name)) {
                return Ok(child);
            }
        }
        quiet(Command::new("firefox").args(["--headless", "--no-remote", "--profile"]).arg(profile).arg(url))
            .context("a picture needs Chromium, Chrome, Edge, Brave or Firefox, and none of them is installed")
    }
}

fn answer(job: &Job, mut stream: TcpStream) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let request = read_request(&mut reader)?;
    let route = request.path.strip_prefix('/').and_then(|p| p.strip_prefix(job.key.as_str())).and_then(|p| p.strip_prefix('/'));
    let Some(route) = route.filter(|_| request.headers.get("host") == Some(&job.host)) else {
        return refuse(&mut stream, "404 Not Found", "nothing here");
    };
    let script = "text/javascript; charset=utf-8";
    match (request.method.as_str(), route) {
        ("GET", "") => send(&mut stream, "text/html; charset=utf-8", PAGE.as_bytes()),
        ("GET", "player.js") => send(&mut stream, script, PLAYER.as_bytes()),
        ("GET", "frame.js") => send(&mut stream, script, include_bytes!("../../editor/frame.js")),
        ("GET", "sandbox.html") => send_sandbox(&mut stream),
        ("GET", "job") => send(&mut stream, "application/json", job.job.as_bytes()),
        ("GET", _) => {
            let name = route.strip_prefix("assets/").map(decode).filter(|n| is_plain(n));
            let path = name.as_ref().map(|n| job.assets.join(n)).filter(|p| p.is_file());
            let (Some(name), Some(path)) = (name, path) else { return refuse(&mut stream, "404 Not Found", "no such file") };
            send_file(&mut stream, &path, asset_type(&name).unwrap_or("application/octet-stream"), request.headers.get("range"))
        }
        ("POST", "done" | "failed" | "said") => {
            if request.headers.get("origin") != Some(&format!("http://{}", job.host)) {
                return refuse(&mut stream, "403 Forbidden", "not from the page");
            }
            let body = body(&mut reader, request.length, MAX_JSON)?;
            if route == "said" {
                *lock(&job.said) = String::from_utf8_lossy(&body).chars().take(4000).collect();
                send(&mut stream, "application/json", b"{}")?;
                return Ok(());
            }
            send(&mut stream, "application/json", b"{}")?;
            let _ = lock(&job.done).send(if route == "done" { Ok(body) } else { Err(String::from_utf8_lossy(&body).into_owned()) });
            Ok(())
        }
        _ => refuse(&mut stream, "405 Method Not Allowed", "no"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a browser: `cargo test -- --ignored a_model_is_drawn`.
    #[test]
    #[ignore = "starts a browser"]
    fn a_model_is_drawn_without_a_window() {
        let dir = std::env::temp_dir().join(format!("wallkiln-frame-{}", std::process::id()));
        // A folder inside of it: `begin` clears old folders beside the one it gets.
        let work = crate::editor::begin(None, &dir.join("work")).unwrap();
        let design = |layers: Value| json!({"format": 7, "width": 640, "height": 360, "background": "#000000", "layers": layers});
        let ball = json!([{"id": "l1", "type": "model", "form": "ball", "material": "own", "color": "#ff8800", "x": 320, "y": 180, "w": 300, "h": 300}]);
        let (empty, _) = picture(&work, &design(json!([])), 1.0, None, 640).unwrap();
        let (drawn, _) = picture(&work, &design(ball), 1.0, None, 640).unwrap();
        if let Ok(to) = std::env::var("WALLKILN_KEEP_PICTURE") {
            std::fs::write(to, &drawn).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(drawn.len() > empty.len() + 2000, "the ball is not there: {} and {} bytes", empty.len(), drawn.len());
    }
}
