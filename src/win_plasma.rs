// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! win_plasma.rs — the calls of `plasma.rs`, for Windows.
//!
//! The rest of the program asks "Plasma" to show a picture, a video or a
//! page. On Windows the request is written down for the tray process
//! (`win.rs`), which keeps a window behind the desktop icons on every monitor
//! and shows it there: videos and pictures with mpv, pages with WebView2.

use crate::win::Show;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Which monitor to change; unset means all of them.
static SCREEN: OnceLock<u32> = OnceLock::new();

pub fn set_target_screen(screen: u32) {
    let _ = SCREEN.set(screen);
}

/// The wallpaper the user chose, whatever is made of it to show it.
static CHOSEN: OnceLock<PathBuf> = OnceLock::new();

pub fn set_chosen(wallpaper: &Path) {
    let _ = CHOSEN.set(wallpaper.canonicalize().unwrap_or_else(|_| wallpaper.to_path_buf()));
}

/// The tray reads how each wallpaper is to be shown by itself.
pub fn set_showing() -> Result<()> {
    Ok(())
}

/// One wallpaper over all monitors instead of a copy on each.
static SPAN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn span_screens() {
    SPAN.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Whether one wallpaper is shown over all monitors now.
pub fn spanned_now() -> bool {
    crate::win::spanned_now()
}

/// Windows always has a desktop to show wallpapers on.
pub fn is_plasma() -> bool {
    true
}

/// `canonicalize` on Windows gives `\\?\C:\…`, which some programs do not read.
pub(crate) fn plain(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\UNC\") {
        Some(rest) => PathBuf::from(format!(r"\\{rest}")),
        None => PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text)),
    }
}

pub(crate) fn real(path: &Path) -> Result<PathBuf> {
    Ok(plain(&path.canonicalize().with_context(|| format!("no file at {}", path.display()))?))
}

/// The scene this process renders, by the folder the user picked: what is
/// shown is marked as made from it, so the window can change its settings.
static SCENE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
/// Show only where the scene is shown already.
static REFRESH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_scene(folder: &Path) -> Result<()> {
    let _ = SCENE.set(real(folder)?);
    Ok(())
}

pub fn only_refresh() {
    REFRESH.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Show a scene live with its new settings wherever it is shown; see `win::try_live`.
pub fn try_live(folder: &Path) -> Result<crate::win::Tried> {
    crate::win::try_live(&real(folder)?)
}

fn show(what: Show) -> Result<()> {
    let scene = SCENE.get();
    let what = match (what, scene) {
        (Show::File(file), Some(scene)) => Show::Scene { scene: scene.clone(), file },
        (Show::Page { page, folders, properties, mouse, internet, .. }, Some(_)) => {
            Show::Page { page, folders, properties, mouse, internet, scene: scene.cloned() }
        }
        (what, _) => what,
    };
    if let (true, Some(scene)) = (REFRESH.load(std::sync::atomic::Ordering::Relaxed), scene) {
        return crate::win::replace_scene(scene, &what);
    }
    let chosen = CHOSEN.get().map(PathBuf::as_path);
    crate::win::set_shown(SCREEN.get().copied(), what, SPAN.load(std::sync::atomic::Ordering::Relaxed), chosen)?;
    crate::win::ensure_host();
    Ok(())
}

/// Show a still picture.
pub fn apply_image(image: &Path) -> Result<()> {
    show(Show::File(real(image)?))
}

/// A wallpaper in a window of its own (`window.rs`).
pub fn window(original: &Path, shown: &crate::window::Shown, title: &str, size: Option<(u32, u32)>) -> Result<()> {
    crate::win::window(original, shown, title, size)
}

/// The tray process reads the pauses from the settings itself.
pub fn set_playback() -> Result<()> {
    Ok(())
}

/// The tray's host asks whether another program is heard itself.
pub fn set_hush(_on: bool) -> Result<()> {
    Ok(())
}

/// The tray's host reads it from `ease.rs` itself.
pub fn set_ease(_level: u8, _saving: bool) -> Result<()> {
    Ok(())
}

/// Whether a screen shows a wallpaper of ours.
pub fn anything_shown() -> bool {
    shown().iter().any(|(_, file)| file.is_some())
}

/// The tray process reads what the rules for programs say itself.
pub fn set_rules(_actions: &std::collections::BTreeMap<u32, crate::playback::Action>) -> Result<()> {
    Ok(())
}

/// The tray reads the transition from the settings file itself.
pub fn set_looks() -> Result<()> {
    Ok(())
}

/// The tray reads the lights from the settings file itself.
pub fn set_lights() -> Result<()> {
    Ok(())
}

/// The tray process reads the user's pause from the settings itself.
pub fn set_paused(_paused: bool) -> Result<()> {
    Ok(())
}

/// Everything the monitors are set to show, to bring it back later.
pub fn snapshot() -> Result<serde_json::Value> {
    crate::win::snapshot()
}

/// Put back what [`snapshot`] wrote down in `before`, unless the user chose something since `after`.
pub fn bring_back(before: &serde_json::Value, after: &serde_json::Value) -> Result<()> {
    crate::win::bring_back(before, after)
}

/// Give the web wallpaper shown now new settings.
pub fn set_web_properties(folder: &Path, properties: &str) -> Result<()> {
    crate::win::set_page_properties(folder, properties)
}

/// Windows has no plugin that waits for a restart.
pub fn plugin_waits_for_restart() -> bool {
    false
}

pub fn restart_plasma() -> Result<()> {
    Ok(())
}

/// Stop WallKiln's wallpaper, so Windows' own shows again.
pub fn restore_previous(screen: Option<u32>) -> Result<bool> {
    crate::win::clear_shown(screen)
}

/// A scene that reacts to sound or to the mouse is drawn live by the tray's
/// own `wallkiln live`, which needs no module of anybody else.
pub fn live_ready() -> bool {
    true
}

/// A page reaches the internet when the user allows it; WebView2 keeps it
/// away from the disk.
pub fn web_guard_ready() -> bool {
    true
}

/// Pages hear the sound on Windows (WASAPI loopback in the tray process).
pub fn web_sound_ready() -> bool {
    true
}

pub fn use_live_module() -> Result<bool> {
    Ok(false)
}

/// Draw a scene live. `false` when its video is the better choice: with
/// sounds of its own that no script plays, those go on over the video.
pub fn apply_live(folder: &Path, video: &Path, has_sound: bool) -> Result<bool> {
    let original = crate::we::Settings::of(folder).0;
    if has_sound && !crate::support::scripts_need_live(&original) && !crate::support::places_sounds(&original) {
        return Ok(false);
    }
    show(Show::Live { live: real(folder)?, video: video.to_path_buf(), revision: 0, trying: false })?;
    Ok(true)
}

/// Play a video. A scene that reacts to sound or the mouse (`live`) is drawn
/// live, its video kept for when that cannot run. A scene with a clock or with
/// sounds of its own plays in a page that draws the clock and plays the sounds
/// over the video; any other video plays in mpv.
pub fn apply_video(video: &Path, overlay: Option<&str>, sound: Option<&str>, live: Option<&Path>) -> Result<bool> {
    let video = real(video)?;
    // Drawn live, a scene shows its clock itself, by its own scripts. One with
    // sounds stays a video, unless that would miss what its scripts do.
    let scripted = live.is_some_and(|f| {
        let original = crate::we::Settings::of(f).0;
        crate::support::scripts_need_live(&original) || crate::support::places_sounds(&original)
    });
    if (live.is_some() && (sound.is_none() || scripted)) || (overlay.is_none() && sound.is_none()) {
        let show_it = match live {
            Some(folder) => Show::Live { live: real(folder)?, video, revision: 0, trying: false },
            None => Show::File(video),
        };
        show(show_it)?;
        return Ok(true);
    }
    if live.is_some() {
        log::info!("this scene has sounds of its own, so it plays as its video, with them");
    }
    show(scene_page(&video, overlay, sound)?)?;
    Ok(true)
}

/// The page that shows a scene's video with its clock and sounds.
fn scene_page(video: &Path, overlay: Option<&str>, sound: Option<&str>) -> Result<Show> {
    let videos = video.parent().context("bad video path")?.to_path_buf();
    let mut folders = vec![videos.clone()];
    // Fonts and masks of the clock lie beside the video; sounds in their own folder.
    let mut overlay = overlay.unwrap_or("null").to_owned();
    let mut sound = sound.unwrap_or("[]").to_owned();
    let to_host = |text: &mut String, folder: &Path| {
        let from = format!("{}/", file_url(folder));
        let to = format!("https://{}/", crate::win_web::host_name(folder));
        *text = text.replace(&from, &to);
    };
    to_host(&mut overlay, &videos);
    if let Some(sounds) = sound_folder(&sound) {
        to_host(&mut sound, &sounds);
        folders.push(sounds);
    }
    let name = video.file_stem().context("bad video name")?.to_string_lossy().into_owned();
    let page = videos.join(format!("{name}.html"));
    let video_url = crate::win_web::url_path(&videos, video).context("bad video name")?;
    let data = serde_json::json!({
        "video": video_url,
        "overlay": serde_json::from_str::<serde_json::Value>(&overlay).unwrap_or_default(),
        "sounds": serde_json::from_str::<serde_json::Value>(&sound).unwrap_or_default(),
    });
    // `</` cannot end the script early: JSON may write it as `<\/`.
    let data = data.to_string().replace("</", "<\\/");
    std::fs::write(&page, SCENE_PAGE.replace("/*DATA*/null", &data)).with_context(|| format!("writing {}", page.display()))?;
    Ok(Show::Page { page, folders, properties: String::new(), mouse: false, internet: false, scene: None })
}

/// The folder of the first sound file named in the description from `sound.rs`.
fn sound_folder(description: &str) -> Option<PathBuf> {
    let tracks: serde_json::Value = serde_json::from_str(description).ok()?;
    let url = tracks.as_array()?.iter().find_map(|t| t["files"][0].as_str())?;
    let path = crate::jukebox::file_path(url)?;
    Some(path.parent()?.to_path_buf())
}

/// Video, clock and sounds of a scene. The clock is drawn as on Plasma
/// (ClockOverlay.qml), the sounds are played as there (SoundPlayer.qml).
const SCENE_PAGE: &str = r#"<!DOCTYPE html>
<html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src https: data: blob: 'unsafe-inline'">
<style>
html, body { margin: 0; height: 100%; overflow: hidden; background: #000; }
video { position: fixed; left: 0; top: 0; width: 100%; height: 100%; object-fit: cover; }
canvas { position: fixed; }
</style></head>
<body>
<video id="video" autoplay loop muted playsinline></video>
<script>
const DATA = /*DATA*/null;
const video = document.getElementById('video');
video.src = DATA.video;
const players = [];
let paused = false;

// ── Clock ──
const scene = DATA.overlay;
const clocks = [];
if (scene && scene.items) {
    scene.items.forEach(function (item, i) {
        const c = document.createElement('canvas');
        document.body.appendChild(c);
        const clock = { item: item, canvas: c, family: 'monospace', mask: null };
        if (item.font) {
            const face = new FontFace('wallkiln' + i, 'url("' + item.font + '")');
            face.load().then(function (f) { document.fonts.add(f); clock.family = 'wallkiln' + i; draw(); }).catch(function () {});
        }
        if (item.mask) {
            const m = new Image();
            m.onload = function () { clock.mask = m; draw(); };
            m.src = item.mask;
        }
        clocks.push(clock);
    });
}
function two(n) { return ('0' + n).slice(-2); }
function time(item) {
    const now = new Date();
    let hours = now.getHours();
    if (!item.h24) hours = hours % 12 || 12;
    let text = two(hours) + item.delimiter + two(now.getMinutes());
    if (item.seconds) text += item.delimiter + two(now.getSeconds());
    return text;
}
// One digit of a seven-segment display, filling a box of w by h.
const SEGMENTS = ['abcdef', 'bc', 'abged', 'abgcd', 'fgbc', 'afgcd', 'afgedc', 'abc', 'abcdefg', 'abcdfg'];
function segments(g, digit, w, h) {
    const t = Math.min(w, h) * 0.23, r = t / 2, gap = t * 0.1;
    const l = r, x = w - r, top = r, mid = h / 2, low = h - r;
    const ends = { a: [l, top, x, top], g: [l, mid, x, mid], d: [l, low, x, low],
        f: [l, top, l, mid], b: [x, top, x, mid], e: [l, mid, l, low], c: [x, mid, x, low] };
    for (const s of SEGMENTS[digit]) {
        let [x0, y0, x1, y1] = ends[s];
        g.beginPath();
        if (y0 === y1) {
            x0 += gap; x1 -= gap;
            g.moveTo(x0, y0); g.lineTo(x0 + r, y0 - r); g.lineTo(x1 - r, y0 - r);
            g.lineTo(x1, y0); g.lineTo(x1 - r, y0 + r); g.lineTo(x0 + r, y0 + r);
        } else {
            y0 += gap; y1 -= gap;
            g.moveTo(x0, y0); g.lineTo(x0 + r, y0 + r); g.lineTo(x0 + r, y1 - r);
            g.lineTo(x0, y1); g.lineTo(x0 - r, y1 - r); g.lineTo(x0 - r, y0 + r);
        }
        g.closePath(); g.fill();
    }
}
// How the user wants it shown: where the picture lies (as `showing::place`), and how fast it plays.
let look = { align: 'fill', x: 0, y: 0, rate: 1 };
function spot(pw, ph) {
    const sw = innerWidth, sh = innerHeight, ratio = devicePixelRatio || 1;
    let w = sw, h = sh;
    if (look.align === 'center') { w = pw / ratio; h = ph / ratio; }
    else if (look.align !== 'stretch') {
        const k = look.align === 'fit' ? Math.min(sw / pw, sh / ph) : Math.max(sw / pw, sh / ph);
        w = pw * k; h = ph * k;
    }
    return { x: (sw - w) / 2 + look.x * w, y: (sh - h) / 2 + look.y * h, width: w, height: h };
}
function lay() {
    const filled = look.align === 'fill' && !look.x && !look.y;
    const at = video.videoWidth && !filled ? spot(video.videoWidth, video.videoHeight) : { x: 0, y: 0, width: innerWidth, height: innerHeight };
    video.style.objectFit = filled ? 'cover' : 'fill';
    video.style.left = at.x + 'px'; video.style.top = at.y + 'px';
    video.style.width = at.width + 'px'; video.style.height = at.height + 'px';
    video.defaultPlaybackRate = video.playbackRate = look.rate;
    draw();
}
video.addEventListener('loadedmetadata', lay);
window.wallkilnShow = function (chosen) { look = chosen; lay(); };
function draw() {
    if (!scene) return;
    const W = innerWidth, H = innerHeight, ratio = devicePixelRatio || 1;
    // The clock lies where the video does.
    const at = video.videoWidth && !(look.align === 'fill' && !look.x && !look.y)
        ? spot(video.videoWidth, video.videoHeight) : { x: 0, y: 0, width: W, height: H };
    const k = Math.max(at.width / scene.width, at.height / scene.height);
    for (const clock of clocks) {
        const it = clock.item, c = clock.canvas;
        const w = it.width * k, h = it.height * k;
        c.style.left = (at.x + (at.width - scene.width * k) / 2 + it.x * k) + 'px';
        c.style.top = (at.y + (at.height - scene.height * k) / 2 + it.y * k) + 'px';
        c.style.width = w + 'px'; c.style.height = h + 'px';
        c.style.opacity = it.alpha == null ? 1 : it.alpha;
        c.width = Math.max(1, Math.round(w * ratio)); c.height = Math.max(1, Math.round(h * ratio));
        const g = c.getContext('2d');
        g.setTransform(ratio, 0, 0, ratio, 0, 0);
        g.clearRect(0, 0, w, h);
        if (it.digit != null) {
            const all = time({ h24: it.h24 !== false, delimiter: '', seconds: true });
            g.fillStyle = it.color || '#ffffff';
            segments(g, +all[it.digit] || 0, w, h);
            continue;
        }
        const pad = it.padding * k, text = time(it);
        // The box was made to fit the text, so fit the text to it.
        g.font = '100px ' + clock.family;
        const m = g.measureText(text);
        const size = Math.max(4, Math.min(h - 2 * pad, 100 * (w - 2 * pad) / Math.max(1, m.width)));
        g.font = size + 'px ' + clock.family;
        g.fillStyle = it.color;
        g.textAlign = it.halign === 'left' ? 'left' : it.halign === 'right' ? 'right' : 'center';
        g.textBaseline = it.valign === 'top' ? 'top' : it.valign === 'bottom' ? 'bottom' : 'middle';
        const x = it.halign === 'left' ? pad : it.halign === 'right' ? w - pad : w / 2;
        const y = it.valign === 'top' ? pad : it.valign === 'bottom' ? h - pad : h / 2;
        g.fillText(text, x, y);
        if (clock.mask) {
            g.globalCompositeOperation = 'destination-in';
            g.drawImage(clock.mask, 0, 0, w, h);
            g.globalCompositeOperation = 'source-over';
        }
    }
}
draw();
addEventListener('resize', lay);
setInterval(function () { if (!paused) draw(); }, 1000);

// ── Sounds ──
for (const track of (DATA.sounds || [])) {
    const files = track.files || [];
    if (!files.length) continue;
    const mode = track.mode || 'loop';
    const audio = new Audio();
    audio.volume = Math.max(0, Math.min(1, track.volume == null ? 1 : track.volume));
    audio.loop = mode === 'loop' && files.length === 1;
    const t = { audio: audio, current: 0, waiting: null, finished: false };
    const pick = function () { return files.length > 1 ? Math.floor(Math.random() * files.length) : 0; };
    const playNext = function () { t.waiting = null; audio.src = files[t.current]; if (!paused) audio.play().catch(function () {}); };
    const waitThenPlay = function () {
        const lo = Math.max(0, track.mintime || 0), hi = Math.max(lo, track.maxtime || 0);
        t.waiting = setTimeout(function () { t.current = pick(); playNext(); }, Math.max(1, (lo + Math.random() * (hi - lo)) * 1000));
    };
    audio.addEventListener('ended', function () {
        if (audio.loop) return;
        if (mode === 'loop') { t.current = (t.current + 1) % files.length; playNext(); }
        else if (mode === 'random') waitThenPlay();
        else t.finished = true;
    });
    t.current = mode === 'random' ? pick() : 0;
    if (track.silent) waitThenPlay(); else playNext();
    players.push(t);
}

window.wallkilnPause = function (p) {
    paused = p;
    if (p) { video.pause(); for (const t of players) t.audio.pause(); }
    else {
        video.play().catch(function () {});
        for (const t of players) if (!t.finished && !t.waiting && t.audio.src) t.audio.play().catch(function () {});
        draw();
    }
};
</script>
</body></html>
"#;

/// Outputs mpv can play sound on.
pub fn sound_outputs() -> Vec<(String, String)> {
    crate::win::sound_outputs()
}

/// The tray process reads sound and output from the settings itself.
pub fn set_sound(_on: bool, _output: &str) -> Result<()> {
    Ok(())
}

/// Show a web page, a copy made by `web::prepare`, with the user properties of its project; `internet`: the user lets it use the internet (and
/// its copy was made with the policy that allows that).
pub fn apply_web_online(page: &Path, properties: &str, internet: bool) -> Result<bool> {
    anyhow::ensure!(crate::win_web::available(), "web wallpapers need the WebView2 runtime from Microsoft, which is not installed");
    let page = real(page)?;
    // The copy's folder is the wallpaper's folder: `prepare` puts it in root/<name>.
    let folder = web_folder(&page).context("the page is not in a copy made by WallKiln")?;
    show(Show::Page { page, folders: vec![folder], properties: properties.to_owned(), mouse: true, internet, scene: None })?;
    Ok(true)
}

/// The top folder of a web wallpaper's copy: the child of the `web` folder that holds the page.
pub(crate) fn web_folder(page: &Path) -> Option<PathBuf> {
    let root = dirs::data_dir()?.join("wallkiln").join("web");
    let root = plain(&root.canonicalize().ok()?);
    let relative = page.strip_prefix(&root).ok()?;
    Some(root.join(relative.components().next()?))
}

/// `file:///C:/…` URL with every unusual byte percent-encoded.
pub(crate) fn file_url(path: &Path) -> String {
    let mut url = String::from("file:///");
    for &b in plain(path).to_string_lossy().replace('\\', "/").as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~:".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

/// One monitor, numbered from the left.
#[derive(Debug, Clone)]
pub struct Screen {
    pub index: u32,
    pub label: String,
    /// Left, top, width and height.
    pub rect: [i32; 4],
}

pub fn screens() -> Vec<Screen> {
    crate::win::monitors()
        .iter()
        .enumerate()
        .map(|(i, m)| Screen {
            index: i as u32,
            label: format!("Screen {} ({}x{} at {},{})", i + 1, m.right - m.left, m.bottom - m.top, m.left, m.top),
            rect: [m.left, m.top, m.right - m.left, m.bottom - m.top],
        })
        .collect()
}

/// The windows behind the icons are one for each monitor: none is divided here yet.
pub fn can_split() -> bool {
    false
}

pub fn split(_screen: u32, _grid: crate::place::Grid) -> Result<()> {
    anyhow::bail!("only Plasma shows several wallpapers on one screen")
}

pub fn empty_part(_at: u32) -> Result<bool> {
    Ok(false)
}

pub fn places() -> Vec<Screen> {
    screens()
}

/// The screens, and for each the paths of what WallKiln shows there.
pub fn shown() -> Vec<(Screen, Option<String>)> {
    screens().into_iter().map(|s| (s.clone(), crate::win::shown_on(s.index))).collect()
}

/// What all screens show, also those that are not connected now; `None` when the list cannot be read.
pub fn shown_anywhere() -> Option<Vec<String>> {
    fn texts(value: &serde_json::Value, found: &mut Vec<String>) {
        match value {
            serde_json::Value::String(s) => found.push(s.clone()),
            serde_json::Value::Array(a) => a.iter().for_each(|v| texts(v, found)),
            serde_json::Value::Object(o) => o.values().for_each(|v| texts(v, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    match crate::win::shown_text() {
        Some(text) => texts(&serde_json::from_str(&text).ok()?, &mut found),
        None if crate::win::nothing_shown_yet() => {}
        None => return None,
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_urls_turn_back_into_paths() {
        let path = Path::new(r"C:\Users\Ма ксим\sounds\a#b.mp3");
        assert_eq!(crate::jukebox::file_path(&file_url(path)).unwrap(), path);
    }

    #[test]
    fn sound_folder_is_found() {
        let url = file_url(Path::new(r"C:\x\sounds\scene\rain.ogg"));
        let tracks = format!(r#"[{{"files": ["{url}"], "volume": 1}}]"#);
        assert_eq!(sound_folder(&tracks).unwrap(), Path::new(r"C:\x\sounds\scene"));
    }

    #[test]
    fn the_scene_page_takes_its_data() {
        assert_eq!(SCENE_PAGE.matches("/*DATA*/null").count(), 1);
    }
}
