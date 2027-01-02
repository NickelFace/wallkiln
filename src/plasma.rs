// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! plasma.rs — video wallpapers through our own Plasma wallpaper plugin.
//!
//! A layer-shell surface covers the desktop icons. A Plasma wallpaper plugin
//! is drawn underneath them, and Plasma keeps it running after we exit.

use crate::place::{self, Grid};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

const PLUGIN: &str = "org.wallkiln.video";

/// The settings that every part of a divided monitor has for itself. The first part has them under these names, as an
/// undivided monitor does, the others with their number: `VideoUrl2`.
const OWN: [&str; 16] = [
    "VideoUrl",
    "WebUrl",
    "LiveScene",
    "Image",
    "Chosen",
    "LiveProgram",
    "WebProperties",
    "WebStamp",
    "Overlay",
    "Sound",
    "Volume",
    "Rules",
    "Game",
    "LiveOff",
    "Flip",
    "Look",
];

const FILES: [(&str, &str); 36] = [
    ("contents/ui/Playback.js", include_str!("../plasma/org.wallkiln.video/contents/ui/Playback.js")),
    ("contents/ui/Part.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/Part.qml")),
    ("contents/ui/FrameLights.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/FrameLights.qml")),
    ("contents/ui/Parts.js", include_str!("../plasma/org.wallkiln.video/contents/ui/Parts.js")),
    ("contents/ui/Saver.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/Saver.qml")),
    ("contents/ui/SaverLayer.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/SaverLayer.qml")),
    ("contents/ui/SaverWindow.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/SaverWindow.qml")),
    ("contents/ui/Transitions.js", include_str!("../plasma/org.wallkiln.video/contents/ui/Transitions.js")),
    ("contents/ui/Curtain.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/Curtain.qml")),
    ("contents/ui/Span.js", include_str!("../plasma/org.wallkiln.video/contents/ui/Span.js")),
    ("contents/ui/Heard.js", include_str!("../plasma/org.wallkiln.video/contents/ui/Heard.js")),
    ("contents/ui/Play.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/Play.qml")),
    ("contents/ui/Window.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/Window.qml")),
    ("contents/ui/LiveView.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/LiveView.qml")),
    ("contents/ui/SoundDevice.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/SoundDevice.qml")),
    ("contents/ui/SoundPlayer.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/SoundPlayer.qml")),
    ("contents/ui/CrashGuard.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/CrashGuard.qml")),
    ("contents/ui/WebView.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/WebView.qml")),
    ("contents/ui/WebHost.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/WebHost.qml")),
    ("contents/ui/WebRemote.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/WebRemote.qml")),
    ("contents/ui/WebAudio.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/WebAudio.qml")),
    ("contents/ui/WebMedia.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/WebMedia.qml")),
    ("contents/ui/Keyboard.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/Keyboard.qml")),
    ("contents/ui/WebSystem.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/WebSystem.qml")),
    ("contents/ui/WebLed.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/WebLed.qml")),
    ("contents/ui/ClockOverlay.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/ClockOverlay.qml")),
    ("contents/ui/WindowWatcher.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/WindowWatcher.qml")),
    ("contents/ui/Grade.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/Grade.qml")),
    ("contents/ui/Place.js", include_str!("../plasma/org.wallkiln.video/contents/ui/Place.js")),
    ("contents/ui/PageEase.js", include_str!("../plasma/org.wallkiln.video/contents/ui/PageEase.js")),
    ("contents/ui/Cover.js", include_str!("../plasma/org.wallkiln.video/contents/ui/Cover.js")),
    ("contents/ui/PageLevels.js", include_str!("../plasma/org.wallkiln.video/contents/ui/PageLevels.js")),
    ("metadata.json", include_str!("../plasma/org.wallkiln.video/metadata.json")),
    ("contents/config/main.xml", include_str!("../plasma/org.wallkiln.video/contents/config/main.xml")),
    ("contents/ui/main.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/main.qml")),
    ("contents/ui/VideoView.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/VideoView.qml")),
];

/// Its files that are not texts: the compiled shader of the colours (plasma/shaders/grade.py).
const COMPILED: [(&str, &[u8]); 1] =
    [("contents/ui/grade.frag.qsb", include_bytes!("../plasma/org.wallkiln.video/contents/ui/grade.frag.qsb"))];

/// Copy the plugin into the user's data directory (also updates it). Plasma
/// keeps the QML it has loaded, so a changed plugin is noted for the window,
/// which offers to restart Plasma.
fn install() -> Result<()> {
    let root = dirs::data_dir().context("no data directory")?.join("plasma/wallpapers").join(PLUGIN);
    let mut changed = false;
    for (name, body) in FILES.iter().map(|(name, body)| (*name, body.as_bytes())).chain(COMPILED) {
        let path = root.join(name);
        if std::fs::read(&path).is_ok_and(|old| old == body) {
            continue;
        }
        changed |= path.exists();
        std::fs::create_dir_all(path.parent().context("bad path")?)?;
        std::fs::write(&path, body).with_context(|| format!("writing {}", path.display()))?;
    }
    let maps = root.join("contents/ui/maps");
    for kind in crate::transition::mapped() {
        let path = maps.join(format!("{kind}.png"));
        if !path.is_file() {
            std::fs::create_dir_all(&maps)?;
            let map = crate::transition::picture(kind).context("a transition without a picture")?;
            std::fs::write(&path, map).with_context(|| format!("writing {}", path.display()))?;
        }
    }
    if changed {
        if let Some(mark) = updated_mark() {
            let _ = std::fs::write(mark, "");
        }
    }
    Ok(())
}

/// WallKiln was updated: so is its plugin, where it is in use, and the window
/// offers to restart Plasma, which still runs the module of the version before.
pub fn after_update() {
    if !dirs::data_dir().is_some_and(|d| d.join("plasma/wallpapers").join(PLUGIN).is_dir()) {
        return;
    }
    if let Err(e) = install() {
        log::warn!("the plugin of Plasma was not updated: {e:#}");
    }
    if let Some(mark) = updated_mark() {
        let _ = std::fs::write(mark, "");
    }
}

/// Written when the plugin's files change under a running Plasma.
fn updated_mark() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("wallkiln/plugin-updated"))
}

/// Whether the plugin changed after Plasma started, so Plasma still shows the old one.
pub fn plugin_waits_for_restart() -> bool {
    let Some(marked) = updated_mark().and_then(|m| std::fs::metadata(m).ok()).and_then(|m| m.modified().ok()) else { return false };
    let started = Command::new("pgrep")
        .args(["-x", "plasmashell"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(|p| p.trim().to_owned()))
        .and_then(|pid| std::fs::metadata(format!("/proc/{pid}")).ok()?.modified().ok());
    started.is_some_and(|started| marked > started)
}

/// Restart Plasma, so it loads the plugin anew.
pub fn restart_plasma() -> Result<()> {
    if let Some(mark) = updated_mark() {
        let _ = std::fs::remove_file(mark);
    }
    let status = Command::new("systemctl").args(["--user", "restart", "plasma-plasmashell"]).status().context("running systemctl")?;
    anyhow::ensure!(status.success(), "systemctl failed ({status})");
    Ok(())
}

/// `file://` URL with every unusual byte percent-encoded.
pub(crate) fn file_url(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut url = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

/// Which Plasma screen, or part of one (`place`), to change; unset means all screens.
static SCREEN: OnceLock<u32> = OnceLock::new();

pub fn set_target_screen(screen: u32) {
    let _ = SCREEN.set(screen);
}

/// The keys a virtual desktop has its own values of, as `Part.qml` reads them, and those the window reads.
const PER_DESKTOP: [&str; 14] = [
    "VideoUrl",
    "WebUrl",
    "WebStamp",
    "LiveScene",
    "Overlay",
    "Sound",
    "Rules",
    "Game",
    "LiveOff",
    "Image",
    "WebProperties",
    "Look",
    "Chosen",
    "LiveProgram",
];

/// The id of the virtual desktop whose wallpaper to change; unset: the wallpaper of the screen.
static DESKTOP: OnceLock<String> = OnceLock::new();
/// A playlist changes the wallpaper: virtual desktops with one of their own keep it.
static KEEP_DESKTOPS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn keep_desktops() {
    KEEP_DESKTOPS.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The virtual desktops of KWin in their order: id and name.
pub fn virtual_desktops() -> Result<Vec<(String, String)>> {
    let bus = zbus::blocking::Connection::session().context("no session bus")?;
    let reply = bus
        .call_method(
            Some("org.kde.KWin"),
            "/VirtualDesktopManager",
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &("org.kde.KWin.VirtualDesktopManager", "desktops"),
        )
        .context("KWin does not say which virtual desktops there are")?;
    let value: zbus::zvariant::OwnedValue = reply.body().deserialize()?;
    let mut all: Vec<(u32, String, String)> = value.try_into()?;
    all.sort_by_key(|(at, ..)| *at);
    Ok(all.into_iter().map(|(_, id, name)| (id, name)).collect())
}

/// The id of the virtual desktop with the number `n`, counted from 1.
fn desktop_id(n: u32) -> Result<String> {
    let all = virtual_desktops()?;
    let found = (n as usize).checked_sub(1).and_then(|i| all.get(i));
    Ok(found.with_context(|| format!("there is no virtual desktop {n}: there are {}", all.len()))?.0.clone())
}

pub fn set_target_desktop(n: u32) -> Result<()> {
    let _ = DESKTOP.set(desktop_id(n)?);
    Ok(())
}

/// Give one virtual desktop the wallpaper in `values`; the others, and the screen's own, stay.
fn desktop_script(target: Option<u32>, desktop: &str, values: &[(&str, &str)]) -> Result<String> {
    let wanted = target.map_or("d.screen >= 0".to_owned(), |at| format!("d.screen == {}", place::screen(at)));
    let value = |key: &str| values.iter().find(|(k, _)| *k == key).map_or("", |(_, v)| v);
    let entry: serde_json::Map<String, serde_json::Value> = PER_DESKTOP.iter().map(|k| ((*k).to_owned(), value(k).into())).collect();
    let program = match value("LiveProgram") {
        "" => String::new(),
        p => format!(" d.writeConfig('LiveProgram', {});", serde_json::to_string(p)?),
    };
    Ok(format!(
        "for (const d of desktops()) {{ if (!({wanted})) continue; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; \
           if (d.wallpaperPlugin != '{PLUGIN}' || partsOf(d).length > 1 || d.readConfig('Span') == '1') {{ print('not here'); continue; }} \
           let all = {{}}; try {{ all = JSON.parse(String(d.readConfig('Desktops')) || '{{}}'); }} catch (e) {{}} \
           all[{id}] = {entry}; d.writeConfig('Desktops', JSON.stringify(all));{program} }}",
        id = serde_json::to_string(desktop)?,
        entry = serde_json::Value::Object(entry),
    ))
}

/// Take the wallpaper of its own off the virtual desktop with the number `n`, on every screen or one.
pub fn clear_desktop(n: u32, screen: Option<u32>) -> Result<bool> {
    let id = serde_json::to_string(&desktop_id(n)?)?;
    let wanted = screen.map_or("d.screen >= 0".to_owned(), |at| format!("d.screen == {}", place::screen(at)));
    let said = evaluate(&format!(
        "for (const d of desktops()) {{ if (!({wanted}) || d.wallpaperPlugin != '{PLUGIN}') continue; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; \
           let all = {{}}; try {{ all = JSON.parse(String(d.readConfig('Desktops')) || '{{}}'); }} catch (e) {{}} \
           if (!({id} in all)) continue; delete all[{id}]; \
           d.writeConfig('Desktops', Object.keys(all).length ? JSON.stringify(all) : ''); print('taken'); }}"
    ))?;
    Ok(said.contains("taken"))
}

/// The wallpaper the user chose, whatever is made of it to show it.
static CHOSEN: OnceLock<PathBuf> = OnceLock::new();

pub fn set_chosen(wallpaper: &Path) {
    let _ = CHOSEN.set(wallpaper.canonicalize().unwrap_or_else(|_| wallpaper.to_path_buf()));
}

/// The volume in a script of what is at the place `at` (JavaScript): screens the user silenced stay silent, but one
/// wallpaper over all of them has one sound.
fn volume_of(volume: &str, at: &str) -> String {
    let muted = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default().muted_screens;
    format!("(d.readConfig('Span') != '1' && {muted:?}.includes({at}) ? '0' : '{volume}')")
}

/// Whether the place `at` shows its wallpaper as in a mirror, in a script. One over all screens is never turned.
fn flip_of(flipped: &[u32], at: &str) -> String {
    format!("(d.readConfig('Span') != '1' && {flipped:?}.includes({at}) ? '1' : '0')")
}

/// For scripts: the parts of a desktop, each as the end of the names of its settings and its `place`. An undivided
/// one is one. It selects the settings of our plugin.
fn with_parts(script: &str) -> String {
    if !script.contains("partsOf(") {
        return script.to_owned();
    }
    format!(
        "function partsOf(d) {{ const whole = [['', d.screen]]; if (d.wallpaperPlugin != '{PLUGIN}') return whole; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; \
           const [c, r] = String(d.readConfig('Split')).split('x').map(Number), n = c * r; \
           return n > 1 && n <= {most} ? Array.from({{length: n}}, (_, i) => [i ? String(i + 1) : '', d.screen + {step} * (i + 1)]) : whole; }} \
         {script}",
        most = place::MOST,
        step = place::of(0, 1),
    )
}

/// For scripts: the monitor of `d` is not divided any more, and nothing of the parts but the first is left.
fn undivide() -> String {
    format!(
        "for (const [end] of partsOf(d).slice(1)) for (const k of {OWN:?}) d.writeConfig(k + end, ''); \
         if (d.wallpaperPlugin == '{PLUGIN}') d.writeConfig('Split', '');"
    )
}

/// Give the desktops that show our plugin the transition and the mirrors of the settings file, at once.
pub fn set_looks() -> Result<()> {
    if !is_plasma() {
        return Ok(());
    }
    let config = crate::config::Config::load(&crate::config::Config::system_path())?;
    if !config.transition.is_empty() && dirs::data_dir().is_some_and(|d| d.join("plasma/wallpapers").join(PLUGIN).is_dir()) {
        install()?;
    }
    evaluate(&format!(
        "for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}') continue; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; \
           d.writeConfig('TransitionTime', '{ms}'); d.writeConfig('Transition', {kind}); \
           for (const [end, at] of partsOf(d)) d.writeConfig('Flip' + end, {flip}); }}",
        ms = config.transition_ms,
        kind = serde_json::to_string(&config.transition)?,
        flip = flip_of(&config.flipped_screens, "at"),
    ))?;
    Ok(())
}

/// One wallpaper over all monitors instead of a copy on each.
static SPAN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn span_screens() {
    SPAN.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn spans() -> bool {
    SPAN.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether one wallpaper is shown over all monitors now.
pub fn spanned_now() -> bool {
    let script = format!(
        "print(desktops().some(d => {{ d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; \
           return d.screen >= 0 && d.wallpaperPlugin == '{PLUGIN}' && d.readConfig('Span') == '1'; }}))"
    );
    is_plasma() && evaluate(&script).is_ok_and(|o| o.trim() == "true")
}

pub fn is_plasma() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().contains("KDE")
}

/// Plasma 6.6 can report `screen == -1` for every desktop (seen right after
/// login), although `desktopForScreen()` still knows which desktop is on which
/// monitor. Scripts say `d.screen`; this looks the screen up that way instead.
const SCREEN_OF: &str = "function screenOf(d) { if (d.screen >= 0) return d.screen; \
    for (let i = 0; i < screenCount; i++) { const x = desktopForScreen(i); if (x && x.id == d.id) return i; } \
    return -1; } ";

fn with_screen_lookup(script: &str) -> String {
    if script.contains("d.screen") {
        format!("{SCREEN_OF}{}", script.replace("d.screen", "screenOf(d)"))
    } else {
        script.to_owned()
    }
}

fn evaluate(script: &str) -> Result<String> {
    let script = with_screen_lookup(&with_parts(script));
    let out = Command::new("qdbus6")
        .args(["org.kde.plasmashell", "/PlasmaShell", "org.kde.PlasmaShell.evaluateScript", &script])
        .output()
        .context("running qdbus6")?;
    anyhow::ensure!(out.status.success(), "Plasma refused the request: {}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The script that switches desktops to `plugin` and gives it one file.
/// The plugin is always set: writing only the file would leave a video
/// playing over a newly chosen picture. The URL is percent-encoded, so it
/// cannot break out of the string.
fn wallpaper_script(plugin: &str, key: &str, url: &str, screen: Option<u32>) -> String {
    let wanted = match screen {
        Some(n) => format!("d.screen == {n}"),
        None => "d.screen >= 0".into(),
    };
    format!(
        "for (const d of desktops()) {{ if (!({wanted})) continue; {undivide} \
           d.wallpaperPlugin = '{plugin}'; \
           d.currentConfigGroup = ['Wallpaper', '{plugin}', 'General']; \
           d.writeConfig('{key}', '{url}'); }}",
        undivide = undivide()
    )
}

fn set_wallpaper(plugin: &str, key: &str, file: &Path) -> Result<()> {
    remember_previous(SCREEN.get().copied());
    evaluate(&wallpaper_script(plugin, key, &file_url(file), SCREEN.get().copied()))?;
    Ok(())
}

/// Where the wallpapers shown before WallKiln's are kept, per screen.
fn previous_path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("wallkiln/previous.json"))
}

/// What each desktop shows now: screen, plugin and picture.
fn current_wallpapers() -> Result<Vec<serde_json::Value>> {
    let out = evaluate(
        "print(JSON.stringify(desktops().filter(d => d.screen >= 0).map(d => { \
           d.currentConfigGroup = ['Wallpaper', d.wallpaperPlugin, 'General']; \
           return {screen: d.screen, plugin: d.wallpaperPlugin, image: d.readConfig('Image')}; })))",
    )?;
    Ok(serde_json::from_str(out.trim())?)
}

/// Whether a desktop shows something WallKiln put there.
fn is_ours(wallpaper: &serde_json::Value, data: &str) -> bool {
    wallpaper["plugin"] == PLUGIN || wallpaper["image"].as_str().is_some_and(|i| i.contains(data))
}

/// Before WallKiln changes a desktop, write down what it shows, so Stop can
/// bring it back. A desktop already showing WallKiln keeps what was written.
fn remember_previous(target: Option<u32>) {
    let Some(path) = previous_path() else { return };
    let Ok(now) = current_wallpapers() else { return };
    let data = dirs::data_dir().map(|d| d.join("wallkiln").to_string_lossy().into_owned()).unwrap_or_default();
    let mut saved: serde_json::Map<String, serde_json::Value> =
        std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let target = target.map(place::screen);
    for w in now {
        let Some(screen) = w["screen"].as_u64() else { continue };
        if target.is_some_and(|t| t as u64 != screen) || is_ours(&w, &data) {
            continue;
        }
        saved.insert(screen.to_string(), w);
    }
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
    let _ = std::fs::write(&path, serde_json::Value::Object(saved).to_string());
}

/// Put back what the desktops (or one screen) showed before WallKiln. A part of a divided screen is emptied, and with
/// its last wallpaper the whole screen is put back. `false` when nothing was written down for them.
pub fn restore_previous(screen: Option<u32>) -> Result<bool> {
    let mut screen = screen;
    if let Some(at) = screen.filter(|at| place::part(*at).is_some()) {
        if empty_part(at)? {
            return Ok(true);
        }
        screen = Some(place::screen(at));
    }
    let path = previous_path().context("no data directory")?;
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(false) };
    let mut saved: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&text).unwrap_or_default();
    let wanted: Vec<String> = saved.keys().filter(|k| screen.is_none_or(|s| **k == s.to_string())).cloned().collect();
    if wanted.is_empty() {
        return Ok(false);
    }
    let mut script = String::new();
    for key in &wanted {
        let w = &saved[key];
        let (Some(n), Some(plugin)) = (w["screen"].as_u64(), w["plugin"].as_str()) else { continue };
        // JSON strings are safe JavaScript string literals.
        let plugin = serde_json::to_string(plugin)?;
        let image = serde_json::to_string(w["image"].as_str().unwrap_or(""))?;
        script.push_str(&format!(
            "for (const d of desktops()) {{ if (d.screen != {n}) continue; {undivide} d.wallpaperPlugin = {plugin}; \
               if ({image} != '') {{ d.currentConfigGroup = ['Wallpaper', {plugin}, 'General']; d.writeConfig('Image', {image}); }} }}",
            undivide = undivide()
        ));
    }
    evaluate(&script)?;
    for key in wanted {
        saved.remove(&key);
    }
    std::fs::write(&path, serde_json::Value::Object(saved).to_string())?;
    Ok(true)
}

/// Everything the desktops are set to show, to bring it back later.
pub fn snapshot() -> Result<serde_json::Value> {
    anyhow::ensure!(is_plasma(), "only Plasma can say what it shows");
    let out = evaluate(
        "print(JSON.stringify(desktops().map(d => { \
           d.currentConfigGroup = ['Wallpaper', d.wallpaperPlugin, 'General']; const values = {}; \
           for (const k of d.configKeys) values[k] = d.readConfig(k); \
           return {id: d.id, plugin: d.wallpaperPlugin, values}; })))",
    )?;
    Ok(serde_json::from_str(out.trim())?)
}

/// What the user can change while another wallpaper is shown: not brought back.
const SETTINGS: [&str; 11] =
    ["Volume", "SoundOutput", "PauseOnBattery", "PauseOnLock", "Paused", "Words", "Playback", "Rule", "Hush", "Ease", "Saving"];

/// The desktops of `before` to bring back: those that `now` still show what
/// they did `after` the change, and not what the user chose since.
fn to_bring_back<'a>(before: &'a serde_json::Value, after: &serde_json::Value, now: &serde_json::Value) -> Vec<&'a serde_json::Value> {
    let of = |all: &serde_json::Value, id: &serde_json::Value| -> Option<Vec<serde_json::Value>> {
        let d = all.as_array()?.iter().find(|d| d["id"] == *id)?;
        // What was never written is empty, as what a wallpaper over the whole screen clears.
        let value = |k: String| d["values"][k].as_str().unwrap_or_default().into();
        let of_parts = ["", "2", "3", "4"].into_iter().flat_map(|end| OWN[..4].iter().map(move |k| format!("{k}{end}")));
        Some(std::iter::once(d["plugin"].clone()).chain(std::iter::once("Split".to_owned()).chain(of_parts).map(value)).collect())
    };
    let changed = |id| {
        let was = of(before, id);
        let is = of(now, id);
        // Without `after` the change was cut short, and nobody chose since.
        is.is_some() && is != was && (after.is_null() || is == of(after, id))
    };
    before.as_array().into_iter().flatten().filter(|d| changed(&d["id"])).collect()
}

/// Put back what [`snapshot`] wrote down in `before`, where the desktops still show `after`.
pub fn bring_back(before: &serde_json::Value, after: &serde_json::Value) -> Result<()> {
    let back = to_bring_back(before, after, &snapshot()?);
    if back.is_empty() {
        return Ok(());
    }
    let (volume, output) = sound_settings();
    let (battery, lock, paused) = pause_settings();
    let config = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
    let flipped = config.flipped_screens.clone();
    let mut script = String::new();
    for d in back {
        let mut values = d["values"].as_object().cloned().unwrap_or_default();
        let of_now = |k: &str| {
            k.starts_with("Volume")
                || k.starts_with("Flip")
                || ["Transition", "TransitionTime", "Lights", "Monitor", "Program"].contains(&k)
        };
        values.retain(|k, _| !SETTINGS.contains(&k.as_str()) && !of_now(k));
        if d["plugin"] == PLUGIN {
            let settings = [volume, &output, battery, lock, paused, &words()].map(serde_json::Value::from);
            // The rest (`Rule`, `Hush`, `Ease`, `Saving`) stays as the desktop has it now.
            values.extend(SETTINGS.map(str::to_owned).into_iter().zip(settings));
            values.insert("Playback".into(), playback_settings(&config).1.into());
        }
        // JSON is safe JavaScript.
        script.push_str(&format!(
            "for (const d of desktops()) {{ if (d.id != {id}) continue; const values = {values}; d.wallpaperPlugin = {plugin}; \
               d.currentConfigGroup = ['Wallpaper', {plugin}, 'General']; for (const k in values) d.writeConfig(k, values[k]); \
               if ({plugin} == '{PLUGIN}') for (const [end, at] of partsOf(d)) {{ d.writeConfig('Volume' + end, {volume}); d.writeConfig('Flip' + end, {flip}); }} }}",
            volume = volume_of(volume, "at"),
            flip = flip_of(&flipped, "at"),
            id = d["id"],
            plugin = d["plugin"],
            values = serde_json::Value::Object(values),
        ));
    }
    evaluate(&script)?;
    Ok(())
}

/// Show a still picture.
pub fn apply_image(image: &Path) -> Result<()> {
    let config = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
    let on_a_part = SCREEN.get().is_some_and(|at| place::part(*at).is_some());
    // Wallpapers of virtual desktops are ours too, and a playlist leaves them.
    let desktops = DESKTOP.get().is_some() || KEEP_DESKTOPS.load(std::sync::atomic::Ordering::Relaxed);
    if spans() || on_a_part || desktops || !config.transition.is_empty() || !config.flipped_screens.is_empty() || !chosen_look().is_empty()
    {
        // Plasma's own plugin knows only its monitor, no parts, neither transitions nor mirrors, and none of the
        // choices of how a picture is shown.
        install()?;
        let (battery, lock, paused) = pause_settings();
        return show(&[
            ("VideoUrl", ""),
            ("WebUrl", ""),
            ("LiveScene", ""),
            ("Overlay", ""),
            ("Sound", ""),
            ("PauseOnBattery", battery),
            ("PauseOnLock", lock),
            ("Paused", paused),
            ("Rules", ""),
            ("Game", "0"),
            ("LiveOff", "0"),
            ("Words", &words()),
            ("Image", &file_url(image)),
        ]);
    }
    set_wallpaper("org.kde.image", "Image", image)
}

/// Volume of every sound the plugin plays and the output to play it on.
fn sound_settings() -> (&'static str, String) {
    let cfg = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
    (if cfg.sound { "1" } else { "0" }, output_description(&cfg.sound_output))
}

/// Whether to pause on battery and while the screen is locked, as the plugin reads them.
/// The third says whether the user paused the wallpapers.
fn pause_settings() -> (&'static str, &'static str, &'static str) {
    let cfg = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
    let flag = |on: bool| if on { "1" } else { "0" };
    (flag(cfg.pause_on_battery), flag(cfg.pause_on_lock), flag(cfg.paused))
}

/// Pause or play every desktop that shows our plugin, at once.
pub fn set_paused(paused: bool) -> Result<()> {
    if !is_plasma() {
        return Ok(());
    }
    evaluate(&format!(
        "for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}') continue; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; d.writeConfig('Paused', '{}'); }}",
        if paused { "1" } else { "0" }
    ))?;
    Ok(())
}

/// The words of the plugin's menu and of the game window in WallKiln's
/// language, keyed by the English ones the QML has.
pub fn words() -> String {
    words_in(crate::i18n::current())
}

/// Not a text but the code of the language, which web pages are told.
const LANGUAGE: &str = "language";

fn words_in(code: &str) -> String {
    const WORDS: [&str; 14] = [
        "Play",
        "Restart",
        "How to Play",
        "Hide Rules",
        "Turn On",
        "Turn Off",
        "Click anywhere to close.",
        "Menu",
        "Paused",
        "Resume",
        "Back to Desktop",
        "The mouse and the keyboard play.",
        "The mouse plays: move it, click and drag.",
        "The Menu button pauses the game; Esc goes back to the desktop.",
    ];
    let mut words = words_of(&WORDS, code);
    words.insert(LANGUAGE.into(), crate::i18n::known(code).into());
    serde_json::Value::Object(words).to_string()
}

/// The words of the desktop widget (org.wallkiln.widgets), which asks for
/// them with `wallkiln words widgets`: WallKiln does not install it.
pub fn widget_words() -> String {
    widget_words_in(crate::i18n::current())
}

fn widget_words_in(code: &str) -> String {
    const WORDS: [&str; 13] = [
        "Cannot reach open-meteo.com",
        "City not found",
        "Type a city and press Enter",
        "City",
        "Data: open-meteo.com",
        "{city}: humidity {humidity}, {temperature}",
        "No music in the folder",
        "No games found",
        "No open windows",
        "Games",
        "ml",
        "Timer",
        "Time is up",
    ];
    serde_json::Value::Object(words_of(&WORDS, code)).to_string()
}

/// The words that `code` has other than the English ones.
fn words_of(words: &[&'static str], code: &str) -> serde_json::Map<String, serde_json::Value> {
    words
        .iter()
        .map(|en| (*en, crate::i18n::t_in(code, en)))
        .filter(|(en, there)| en != there)
        .map(|(en, there)| (en.to_owned(), there.into()))
        .collect()
}

/// Give every screen's menu the words of the language chosen now.
pub fn set_words() -> Result<()> {
    if !is_plasma() {
        return Ok(());
    }
    let words = serde_json::to_string(&words())?;
    evaluate(&format!(
        "for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}') continue; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; d.writeConfig('Words', {words}); }}"
    ))?;
    Ok(())
}

/// How the plugin is told of `[playback]`, and whether to pause while locked.
fn playback_settings(config: &crate::config::Config) -> (&'static str, String, String) {
    let watch = config.programs.iter().any(|r| r.when != crate::config::When::Running);
    let program = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let lock = if config.pause_on_lock { "1" } else { "0" };
    (lock, config.playback.told(config.pause_on_battery, watch), program)
}

/// Tell every desktop that shows our plugin how to behave under windows, on battery and so on, at once.
pub fn set_playback() -> Result<()> {
    if !is_plasma() {
        return Ok(());
    }
    let config = crate::config::Config::load(&crate::config::Config::system_path())?;
    let (lock, playback, program) = playback_settings(&config);
    let (playback, program) = (serde_json::to_string(&playback)?, serde_json::to_string(&program)?);
    evaluate(&format!(
        "for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}') continue; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; \
           d.writeConfig('PauseOnLock', '{lock}'); d.writeConfig('Program', {program}); d.writeConfig('Playback', {playback}); }}"
    ))?;
    Ok(())
}

/// What the rules for programs say of each screen ([`crate::programs::EVERY_SCREEN`]: of all).
pub fn set_rules(actions: &std::collections::BTreeMap<u32, crate::playback::Action>) -> Result<()> {
    if !is_plasma() {
        return Ok(());
    }
    evaluate(&rules_script(actions))?;
    Ok(())
}

fn rules_script(actions: &std::collections::BTreeMap<u32, crate::playback::Action>) -> String {
    let every = actions.get(&crate::programs::EVERY_SCREEN).map_or("", |a| a.word());
    let screens: serde_json::Map<String, serde_json::Value> =
        actions.iter().filter(|(n, _)| **n != crate::programs::EVERY_SCREEN).map(|(n, a)| (n.to_string(), a.word().into())).collect();
    format!(
        "const rules = {rules}; for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}') continue; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; d.writeConfig('Rule', rules[d.screen] || '{every}'); }}",
        rules = serde_json::Value::Object(screens)
    )
}

/// Whether another program is heard now, so the wallpapers are to be silent.
pub fn set_hush(on: bool) -> Result<()> {
    if !is_plasma() {
        return Ok(());
    }
    evaluate(&format!(
        "for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}') continue; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; d.writeConfig('Hush', '{}'); }}",
        if on { "1" } else { "0" }
    ))?;
    Ok(())
}

/// How far the wallpapers step back from other work (`ease.rs`), and whether the system saves power.
pub fn set_ease(level: u8, saving: bool) -> Result<()> {
    if !is_plasma() {
        return Ok(());
    }
    evaluate(&format!(
        "for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}') continue; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; \
           d.writeConfig('Ease', '{level}'); d.writeConfig('Saving', '{}'); }}",
        u8::from(saving)
    ))?;
    Ok(())
}

/// Whether a desktop shows a wallpaper of ours.
pub fn anything_shown() -> bool {
    is_plasma() && evaluate(&format!("print(desktops().some(d => d.wallpaperPlugin == '{PLUGIN}'))")).is_ok_and(|s| s.trim() == "true")
}

/// The plugin finds an output by its description: Qt hands QML the name in
/// a form it cannot read. Empty (the default output) when it is not there.
fn output_description(name: &str) -> String {
    if name.is_empty() {
        return String::new();
    }
    sound_outputs().into_iter().find(|(n, _)| n == name).map(|(_, d)| d).unwrap_or_default()
}

/// Outputs to play sound on, as PipeWire name and description.
pub fn sound_outputs() -> Vec<(String, String)> {
    let Ok(out) = Command::new("pactl").args(["-f", "json", "list", "sinks"]).output() else { return Vec::new() };
    let sinks: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    sinks
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let name = s["name"].as_str()?.to_owned();
            let description = s["description"].as_str().unwrap_or(&name).to_owned();
            Some((name, description))
        })
        .collect()
}

/// Where `live/install.sh` puts the org.wallkiln.live QML module.
pub fn live_module_root() -> Option<PathBuf> {
    Some(dirs::home_dir()?.join(".local/lib/qt6/qml"))
}

/// Folders Qt itself looks in for QML modules, where packages install them.
pub fn system_qml_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Command::new("qtpaths6")
        .args(["--query", "QT_INSTALL_QML"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
        .filter(|p| p.is_dir())
        .into_iter()
        .collect();
    for d in ["/usr/lib/x86_64-linux-gnu/qt6/qml", "/usr/lib/qt6/qml", "/usr/lib64/qt6/qml"] {
        let d = PathBuf::from(d);
        if d.is_dir() && !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    dirs
}

/// The folder holding org/wallkiln/live, if the module is installed: the
/// user's own first, then a package's.
pub fn live_module() -> Option<PathBuf> {
    live_module_root().into_iter().chain(system_qml_dirs()).find(|r| r.join("org/wallkiln/live/qmldir").is_file())
}

/// Whether web pages may reach the network: PageGuard (org.wallkiln.web),
/// which keeps them off the disk, is installed.
pub fn web_guard_ready() -> bool {
    live_module_root().into_iter().chain(system_qml_dirs()).any(|r| r.join("org/wallkiln/web/qmldir").is_file())
}

/// Whether scenes can be drawn live in Plasma: the QML module is installed.
pub fn live_ready() -> bool {
    is_plasma() && live_module().is_some()
}

/// Let plasmashell find the org.wallkiln.live module. `true` when Plasma
/// must restart for it.
pub fn use_live_module() -> Result<bool> {
    let root = live_module_root().context("no home directory")?;
    // A package puts it where Plasma looks anyway.
    if !root.join("org/wallkiln/live/qmldir").is_file() && live_module().is_some() {
        return Ok(false);
    }
    let path = dirs::config_dir().context("no config directory")?.join("systemd/user/plasma-plasmashell.service.d/wallkiln-live.conf");
    let setting = format!("QML_IMPORT_PATH={}", root.display());
    let body = format!(
        "# Written by WallKiln: Plasma finds the module that shows scenes reacting to\n\
         # sound here. Delete this file to undo.\n\
         [Service]\nEnvironment={setting}\n"
    );
    if std::fs::read_to_string(&path).ok().as_deref() != Some(body.as_str()) {
        std::fs::create_dir_all(path.parent().context("bad path")?)?;
        std::fs::write(&path, &body).with_context(|| format!("writing {}", path.display()))?;
        let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).status();
    }
    let running = Command::new("pgrep").args(["-x", "plasmashell"]).output().ok().and_then(|o| {
        let pid = String::from_utf8_lossy(&o.stdout).lines().next()?.trim().to_owned();
        std::fs::read(format!("/proc/{pid}/environ")).ok()
    });
    Ok(!running.is_some_and(|env| env.split(|&b| b == 0).any(|v| v == setting.as_bytes())))
}

/// Play a video, with the sounds of its scene (`sound::tracks`). With `live`
/// (a scene folder) the plugin draws that scene live instead, keeping the
/// video for when it cannot. Returns `false` when this is not a Plasma session.
pub fn apply_video(video: &Path, overlay: Option<&str>, sound: Option<&str>, live: Option<&Path>) -> Result<bool> {
    if !is_plasma() {
        return Ok(false);
    }
    let video = video.canonicalize().with_context(|| format!("no video at {}", video.display()))?;
    install()?;
    let (volume, output) = sound_settings();
    let (battery, lock, paused) = pause_settings();
    let live_scene = live.map(|f| f.canonicalize()).transpose()?.map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let program = if live.is_some() { std::env::current_exe()?.to_string_lossy().into_owned() } else { String::new() };
    let rules = live.map(crate::rules::for_folder).unwrap_or_default();
    let game = if live.is_some_and(crate::rules::is_game) { "1" } else { "0" };
    // Every key is written, so nothing of the previous wallpaper stays on top.
    show(&[
        ("VideoUrl", &file_url(&video)),
        ("LiveScene", &live_scene),
        ("LiveProgram", &program),
        ("Overlay", overlay.unwrap_or("")),
        ("Sound", sound.unwrap_or("")),
        ("Volume", volume),
        ("SoundOutput", &output),
        ("PauseOnBattery", battery),
        ("PauseOnLock", lock),
        ("Paused", paused),
        ("Rules", &rules),
        ("Game", game),
        ("LiveOff", "0"),
        ("Words", &words()),
        ("WebUrl", ""),
    ])?;
    Ok(true)
}

/// What a script said of every part, a line of JSON each: the place of its screen becomes the place of the part, and
/// that of the screen stays in `screenX` and `screenY`.
fn parts_read(said: &str) -> Vec<serde_json::Value> {
    let read = |line: &str| {
        let mut d: serde_json::Value = serde_json::from_str(line).ok()?;
        let whole = ["x", "y", "w", "h"].map(|k| d[k].as_f64().unwrap_or(0.0) as i32);
        let grid = Grid::read(d["split"].as_str().unwrap_or_default());
        (d["screenX"], d["screenY"], d["part"]) = (whole[0].into(), whole[1].into(), (grid != Grid::WHOLE).into());
        let part = *grid.cut(whole).get(d["index"].as_u64()? as usize)?;
        for (k, v) in ["x", "y", "w", "h"].into_iter().zip(part) {
            d[k] = v.into();
        }
        Some(d)
    };
    said.lines().filter_map(read).collect()
}

/// The path a `file://` URL names.
fn path_of_url(url: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    // A `#` of a folder's name is written `%23`.
    let rest = url.strip_prefix("file://")?.split('#').next()?.as_bytes();
    let mut bytes = Vec::with_capacity(rest.len());
    let mut i = 0;
    while i < rest.len() {
        if rest[i] == b'%' && i + 2 < rest.len() {
            if let Ok(b) = u8::from_str_radix(std::str::from_utf8(&rest[i + 1..i + 3]).ok()?, 16) {
                bytes.push(b);
                i += 3;
                continue;
            }
        }
        bytes.push(rest[i]);
        i += 1;
    }
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

/// Open the wallpaper of the desktop at `at` (a point of the screen, or the
/// first desktop with one) as a game, in a window over that whole screen.
/// `open` starts a page at once with that query. With `data`, what the page
/// keeps, this waits for the end and passes on what the window says of it.
pub fn play(at: Option<(i32, i32)>, open: Option<&str>, data: Option<&str>) -> Result<()> {
    let script = format!(
        "const out = []; for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}') continue; \
           const g = screenGeometry(d.screen); \
           partsOf(d).forEach(([end], i) => out.push(JSON.stringify({{x: g.x, y: g.y, w: g.width, h: g.height, split: d.readConfig('Split'), index: i, \
             web: d.readConfig('WebUrl' + end), live: d.readConfig('LiveScene' + end), program: d.readConfig('LiveProgram' + end), \
             properties: d.readConfig('WebProperties' + end)}}))); }} \
         print(out.join('\\n'));"
    );
    let desktops = parts_read(&evaluate(&script)?);
    let text = |d: &serde_json::Value, k: &str| d[k].as_str().unwrap_or_default().to_owned();
    let number = |d: &serde_json::Value, k: &str| d[k].as_i64().unwrap_or(0) as i32;
    let has_game = |d: &&serde_json::Value| !text(d, "web").is_empty() || !text(d, "live").is_empty();
    let desktop = match at {
        Some((x, y)) => desktops.iter().find(|d| {
            let (dx, dy) = (number(d, "x"), number(d, "y"));
            x >= dx && y >= dy && x < dx + number(d, "w") && y < dy + number(d, "h")
        }),
        None => desktops.iter().find(has_game),
    }
    .filter(has_game)
    .context("no wallpaper of WallKiln on that screen moves or takes the mouse")?;

    let module = live_module().context("the org.wallkiln.live module is not installed: run live/install.sh")?;
    let launcher = module.join("org/wallkiln/live/wallkiln-play");
    anyhow::ensure!(launcher.is_file(), "wallkiln-play is not built: run live/install.sh again");
    install()?;
    let page = dirs::data_dir().context("no data directory")?.join("plasma/wallpapers").join(PLUGIN).join("contents/ui/Play.qml");
    // One game at a time.
    if playing() {
        println!("A game is already open.");
        return Ok(());
    }

    let (kind, source, folder) = if text(desktop, "web").is_empty() {
        let folder = PathBuf::from(text(desktop, "live"));
        ("live", folder.to_string_lossy().into_owned(), Some(folder))
    } else {
        let url = text(desktop, "web");
        let folder = path_of_url(&url).and_then(|p| p.parent().map(Path::to_path_buf));
        ("web", url, folder)
    };
    let about = folder.as_deref().and_then(crate::rules::about).unwrap_or_default();
    let title = about.lines().next().unwrap_or("WallKiln").to_owned();
    let program = match text(desktop, "program") {
        p if !p.is_empty() => p,
        _ => std::env::current_exe()?.to_string_lossy().into_owned(),
    };
    let mut command = Command::new(&launcher);
    command
        .arg(&page)
        .env("WALLKILN_PLAY_KIND", kind)
        .env("WALLKILN_PLAY_SOURCE", &source)
        .env("WALLKILN_PLAY_PROGRAM", &program)
        .env("WALLKILN_PLAY_PROPERTIES", text(desktop, "properties"))
        .env("WALLKILN_PLAY_RULES", &about)
        .env("WALLKILN_PLAY_TITLE", &title)
        .env("WALLKILN_PLAY_WORDS", words())
        .env("WALLKILN_PLAY_OPEN", open.unwrap_or_default())
        .env("WALLKILN_PLAY_DATA", data.unwrap_or_default())
        .env("WALLKILN_PLAY_X", number(desktop, "screenX").to_string())
        .env("WALLKILN_PLAY_Y", number(desktop, "screenY").to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    let starting = || format!("starting {}", launcher.display());
    if data.is_some() {
        let status = command.env("QT_FORCE_STDERR_LOGGING", "1").status().with_context(starting)?;
        anyhow::ensure!(status.success(), "the game's window ended with {status}");
    } else {
        command.stderr(Stdio::null()).spawn().with_context(starting)?;
    }
    Ok(())
}

/// What `Window.qml` is told to show (`window.rs`), with the values the user chose for showing the wallpaper.
fn window_description(original: &Path, shown: &crate::window::Shown, title: &str, size: Option<(u32, u32)>) -> Result<serde_json::Value> {
    use crate::window::Shown;
    let config = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
    let look = crate::showing::Showing::of(original).told();
    let mut told = serde_json::json!({
        "title": title,
        "size": size.map(|(w, h)| [w, h]),
        "usual": [crate::window::USUAL.0, crate::window::USUAL.1],
        "sound": config.sound,
        "output": output_description(&config.sound_output),
        "look": serde_json::from_str::<serde_json::Value>(&look).unwrap_or_default(),
        "language": crate::i18n::current(),
    });
    match shown {
        Shown::Video { file, clock } => {
            told["video"] = file_url(file).into();
            told["overlay"] = clock.clone().into();
        }
        Shown::Picture(file) => told["image"] = file_url(file).into(),
        Shown::Scene(folder) => {
            told["live"] = folder.to_string_lossy().into_owned().into();
            let sounds = crate::animate::sounds_dir()?.join(crate::animate::scene_id(folder));
            told["tracks"] = crate::sound::tracks(folder, &sounds)
                .unwrap_or_else(|e| {
                    log::warn!("the sounds cannot be played: {e:#}");
                    None
                })
                .into();
        }
        Shown::Page { page, properties } => {
            told["web"] = web_url(page).into();
            told["properties"] = properties.clone().into();
        }
    }
    Ok(told)
}

/// Show a wallpaper in a window of its own and wait until it is closed. Needs no Plasma, only the parts built for it.
pub fn window(original: &Path, shown: &crate::window::Shown, title: &str, size: Option<(u32, u32)>) -> Result<()> {
    let module = live_module().context("the org.wallkiln.live module is not installed: run live/install.sh")?;
    let launcher = module.join("org/wallkiln/live/wallkiln-play");
    anyhow::ensure!(launcher.is_file(), "wallkiln-play is not built: run live/install.sh again");
    install()?;
    let page = dirs::data_dir().context("no data directory")?.join("plasma/wallpapers").join(PLUGIN).join("contents/ui/Window.qml");
    let told = window_description(original, shown, title, size)?;
    let status = Command::new(&launcher)
        .arg(&page)
        .env("WALLKILN_PLAY_KIND", "window")
        .env("WALLKILN_PLAY_SOURCE", told.to_string())
        .env("WALLKILN_PLAY_PROGRAM", std::env::current_exe()?)
        .stdin(Stdio::null())
        .status()
        .with_context(|| format!("starting {}", launcher.display()))?;
    anyhow::ensure!(status.success(), "the window ended with {status}");
    Ok(())
}

/// Whether a game or the screensaver is open: `wallkiln-play` also shows wallpapers in windows, which count for
/// neither.
fn playing() -> bool {
    Command::new("pgrep").args(["-f", "wallkiln-play .*(Play|Saver)\\.qml"]).output().is_ok_and(|o| o.status.success())
}

/// Open the wallpapers of all screens over all windows. `None`: no wallpaper of WallKiln is shown, or a
/// window like this, or a game, is open.
pub fn saver() -> Result<Option<std::process::Child>> {
    let keys = [
        ("video", "VideoUrl"),
        ("web", "WebUrl"),
        ("live", "LiveScene"),
        ("image", "Image"),
        ("overlay", "Overlay"),
        ("properties", "WebProperties"),
        ("program", "LiveProgram"),
        ("off", "LiveOff"),
        ("flip", "Flip"),
        ("look", "Look"),
        ("span", "Span"),
    ];
    let read: String =
        keys.iter().map(|(k, key)| format!(", {k}: d.readConfig('{key}'{})", if OWN.contains(key) { " + end" } else { "" })).collect();
    let script = format!(
        "const out = []; for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}' || d.screen < 0) continue; \
           const g = screenGeometry(d.screen); \
           partsOf(d).forEach(([end], i) => out.push(JSON.stringify({{x: g.x, y: g.y, w: g.width, h: g.height, split: d.readConfig('Split'), index: i{read}}}))); }} \
         print(out.join('\\n'));"
    );
    let mut desktops = parts_read(&evaluate(&script)?);
    desktops.iter_mut().for_each(|d| d["language"] = crate::i18n::current().into());
    if desktops.is_empty() || playing() {
        return Ok(None);
    }
    let module = live_module().context("the org.wallkiln.live module is not installed: run live/install.sh")?;
    let launcher = module.join("org/wallkiln/live/wallkiln-play");
    install()?;
    let page = dirs::data_dir().context("no data directory")?.join("plasma/wallpapers").join(PLUGIN).join("contents/ui/Saver.qml");
    let child = Command::new(&launcher)
        .arg(&page)
        .env("WALLKILN_PLAY_KIND", "saver")
        .env("WALLKILN_PLAY_SOURCE", serde_json::to_string(&desktops)?)
        .env("WALLKILN_PLAY_PROGRAM", crate::desktop::executable())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .with_context(|| format!("starting {}", launcher.display()))?;
    Ok(Some(child))
}

/// Show a web page with the user properties of its project.
pub fn apply_web(page: &Path, properties: &str) -> Result<bool> {
    if !is_plasma() {
        return Ok(false);
    }
    let page = page.canonicalize().with_context(|| format!("no page at {}", page.display()))?;
    install()?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis().to_string();
    let (volume, output) = sound_settings();
    let (battery, lock, paused) = pause_settings();
    // With the live module a page that asks for the sound spectrum gets it.
    let program = if live_ready() {
        if let Ok(true) = use_live_module() {
            println!("Restart Plasma once for web wallpapers to hear the sound: systemctl --user restart plasma-plasmashell");
        }
        std::env::current_exe()?.to_string_lossy().into_owned()
    } else {
        String::new()
    };
    show(&[
        ("VideoUrl", ""),
        ("LiveScene", ""),
        ("LiveProgram", &program),
        ("Overlay", ""),
        ("Sound", ""),
        ("Volume", volume),
        ("SoundOutput", &output),
        ("WebProperties", properties),
        ("WebStamp", &stamp),
        ("PauseOnBattery", battery),
        ("PauseOnLock", lock),
        ("Paused", paused),
        ("Rules", ""),
        ("Game", "0"),
        ("LiveOff", "0"),
        ("Words", &words()),
        ("WebUrl", &web_url(&page)),
    ])?;
    Ok(true)
}

/// The address of a page for the plugin. For a wallpaper that is a page from the
/// internet (`address.rs`) that address goes behind it, and the plugin loads it.
fn web_url(page: &Path) -> String {
    let mut url = file_url(page);
    if let Some(address) = page.parent().and_then(crate::address::shown_by) {
        url = format!("{url}#wallkiln-address={}", crate::address::encode(&address));
    }
    url
}

/// Give the page of the wallpaper in `folder` new settings wherever it is
/// shown; it takes them at once.
pub fn set_web_properties(folder: &Path, properties: &str) -> Result<()> {
    if !is_plasma() {
        return Ok(());
    }
    let value = serde_json::to_string(properties)?;
    // The copy of its page, or another one beside it (`web::prepare`).
    let copy = file_url(&Path::new("/wallkiln/web").join(folder.file_name().context("bad wallpaper folder")?));
    let copy = serde_json::to_string(copy.trim_start_matches("file://"))?;
    evaluate(&format!(
        "for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}') continue; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; \
           for (const [end] of partsOf(d)) {{ const at = String(d.readConfig('WebUrl' + end)).split({copy}); \
             if (at.length > 1 && /^(~\\d+)?\\//.test(at[1])) d.writeConfig('WebProperties' + end, {value}); }} }}"
    ))?;
    Ok(())
}

/// Qt plays sound in Plasma through PipeWire directly: it offers only sound
/// cards (no Bluetooth) and ties the stream to one of them, so the sound
/// applet cannot move it. Its PulseAudio backend has neither problem. This
/// sets it for plasmashell alone; `true` when Plasma must restart for it.
pub fn use_pulse_backend() -> Result<bool> {
    let path = dirs::config_dir().context("no config directory")?.join("systemd/user/plasma-plasmashell.service.d/wallkiln-audio.conf");
    let body = "# Written by WallKiln: Qt plays wallpaper sound through PulseAudio, so every\n\
                # output (Bluetooth too) can be chosen. Delete this file to undo.\n\
                [Service]\nEnvironment=QT_AUDIO_BACKEND=pulseaudio\n";
    if std::fs::read_to_string(&path).is_ok_and(|b| b == body) {
        return Ok(false);
    }
    std::fs::create_dir_all(path.parent().context("bad path")?)?;
    std::fs::write(&path, body).with_context(|| format!("writing {}", path.display()))?;
    let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).status();
    // Already running that way (set by hand before): nothing to restart.
    let running = Command::new("pgrep").args(["-x", "plasmashell"]).output().ok().and_then(|o| {
        let pid = String::from_utf8_lossy(&o.stdout).lines().next()?.trim().to_owned();
        std::fs::read(format!("/proc/{pid}/environ")).ok()
    });
    Ok(!running.is_some_and(|env| env.split(|&b| b == 0).any(|v| v == b"QT_AUDIO_BACKEND=pulseaudio")))
}

/// Turn sound on or off and choose its output on every desktop that shows
/// our plugin, at once.
pub fn set_sound(on: bool, output: &str) -> Result<()> {
    if !is_plasma() {
        return Ok(());
    }
    let volume = volume_of(if on { "1" } else { "0" }, "at");
    // A JSON string is also a safe JavaScript string literal.
    let output = serde_json::to_string(&output_description(output))?;
    evaluate(&format!(
        "for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}') continue; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; \
           d.writeConfig('SoundOutput', {output}); \
           for (const [end, at] of partsOf(d)) d.writeConfig('Volume' + end, {volume}); }}"
    ))?;
    Ok(())
}

/// Whether the lights follow, as the plugin reads it, and the program it asks for their pictures' way.
fn light_settings(config: &crate::config::Config) -> (&'static str, String) {
    let program = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    (if config.lights { "1" } else { "0" }, program)
}

/// Start or stop colouring the lights from scenes and videos on every desktop that shows our plugin.
pub fn set_lights() -> Result<()> {
    if !is_plasma() {
        return Ok(());
    }
    let config = crate::config::Config::load(&crate::config::Config::system_path())?;
    if config.lights && dirs::data_dir().is_some_and(|d| d.join("plasma/wallpapers").join(PLUGIN).is_dir()) {
        install()?;
    }
    let (lights, program) = light_settings(&config);
    let program = serde_json::to_string(&program)?;
    evaluate(&format!(
        "for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}') continue; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; \
           d.writeConfig('Monitor', String(d.screen)); d.writeConfig('Program', {program}); d.writeConfig('Lights', '{lights}'); }}"
    ))?;
    Ok(())
}

/// How the wallpaper the user chose is shown, as the plugin reads it.
fn chosen_look() -> String {
    CHOSEN.get().map(|folder| crate::showing::Showing::of(folder).told()).unwrap_or_default()
}

/// Tell every desktop (and part of one) how the wallpaper it shows is to be shown, after the user changed that.
pub fn set_showing() -> Result<()> {
    if !is_plasma() || !dirs::data_dir().is_some_and(|d| d.join("plasma/wallpapers").join(PLUGIN).is_dir()) {
        return Ok(());
    }
    install()?;
    let said = evaluate(&format!(
        "const out = []; for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}') continue; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; \
           for (const [end] of partsOf(d)) out.push([d.id, end, String(d.readConfig('Chosen' + end))]); }} \
         print(JSON.stringify(out));"
    ))?;
    let shown: Vec<(u32, String, String)> = serde_json::from_str(said.trim())?;
    let mut script = String::new();
    for (id, end, chosen) in shown.iter().filter(|(_, _, chosen)| !chosen.is_empty()) {
        let look = serde_json::to_string(&crate::showing::Showing::of(Path::new(chosen)).told())?;
        let key = serde_json::to_string(&format!("Look{end}"))?;
        script.push_str(&format!(
            "for (const d of desktops()) {{ if (d.id != {id}) continue; \
               d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; d.writeConfig({key}, {look}); }}"
        ));
    }
    if !script.is_empty() {
        evaluate(&script)?;
    }
    Ok(())
}

/// Switch to our plugin and write its settings.
fn show(values: &[(&str, &str)]) -> Result<()> {
    let target = SCREEN.get().copied();
    remember_previous(target);
    // What the last wallpaper left there.
    let picture = values.iter().any(|(k, _)| *k == "Image");
    let chosen = CHOSEN.get().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let config = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
    let time = config.transition_ms.to_string();
    let (lights, program) = light_settings(&config);
    let look = chosen_look();
    let playback = playback_settings(&config).1;
    // The transition is told first: it holds back what follows.
    let shared = [
        ("TransitionTime", &time[..]),
        ("Transition", &config.transition),
        ("Span", if spans() { "1" } else { "0" }),
        ("Flip", ""),
        ("Chosen", &chosen),
        ("Lights", lights),
        ("Monitor", ""),
        ("Program", &program),
        ("Playback", &playback),
        ("Look", &look),
        ("Image", ""),
    ];
    let shared = &shared[..shared.len() - picture as usize];
    let mut all = [shared, values].concat();
    if let Some(desktop) = DESKTOP.get() {
        // Its own first: the values given come before the shared ones of the same key.
        all = [values, shared].concat();
        let done = evaluate(&desktop_script(target, desktop, &all)?)?;
        anyhow::ensure!(
            !done.contains("not here"),
            "a virtual desktop gets a wallpaper of its own where the screen already shows one of WallKiln, neither \
             divided nor spanned over all screens"
        );
        return Ok(());
    }
    // A wallpaper for the screen is for every virtual desktop.
    if !KEEP_DESKTOPS.load(std::sync::atomic::Ordering::Relaxed) {
        all.push(("Desktops", ""));
    }
    let script = show_script(target, &all, &config.flipped_screens)?;
    let done = evaluate(&script)?;
    anyhow::ensure!(!done.contains("no such part"), "that screen is not divided into so many parts");
    Ok(())
}

/// Write `values` for a place, or for every screen. A wallpaper for a whole screen ends its parts.
fn show_script(target: Option<u32>, values: &[(&str, &str)], flipped: &[u32]) -> Result<String> {
    let part = target.filter(|at| place::part(*at).is_some());
    let wanted = target.map_or("d.screen >= 0".to_owned(), |at| format!("d.screen == {}", place::screen(at)));
    let (begin, at) = match part {
        Some(at) => (
            format!("const own = partsOf(d).find(p => p[1] == {at}); if (!own) {{ print('no such part'); continue; }} const end = own[0];"),
            at.to_string(),
        ),
        None => (format!("const end = ''; {}", undivide()), "d.screen".to_owned()),
    };
    let mut script = format!(
        "for (const d of desktops()) {{ if (!({wanted})) continue; {begin} d.wallpaperPlugin = '{PLUGIN}'; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General'];"
    );
    for (key, value) in values {
        // A JSON string is also a safe JavaScript string literal.
        let value = match *key {
            "Volume" => volume_of(value, &at),
            "Flip" => flip_of(flipped, &at),
            "Monitor" => "String(d.screen)".to_owned(),
            _ => serde_json::to_string(value)?,
        };
        let end = if OWN.contains(key) { " + end" } else { "" };
        script.push_str(&format!(" d.writeConfig('{key}'{end}, {value});"));
    }
    script.push_str(" }");
    Ok(script)
}

/// Take the wallpaper off a part of a divided screen. `false`: no other part shows anything either.
pub fn empty_part(at: u32) -> Result<bool> {
    let left = evaluate(&format!(
        "for (const d of desktops()) {{ if (d.screen != {screen}) continue; const all = partsOf(d); \
           for (const [end, at] of all) if (at == {at}) for (const k of {OWN:?}) d.writeConfig(k + end, ''); \
           print(all.some(([end]) => {shows:?}.some(k => String(d.readConfig(k + end)) != ''))); }}",
        screen = place::screen(at),
        shows = &OWN[..4],
    ))?;
    Ok(left.contains("true"))
}

/// Whether a monitor can be divided here.
pub fn can_split() -> bool {
    is_plasma()
}

/// Divide a screen into parts, each with a wallpaper of its own, or make it whole again. What it shows stays in the
/// first part; the others are empty. When there are fewer parts than before, those that stay keep their wallpapers.
pub fn split(screen: u32, grid: Grid) -> Result<()> {
    anyhow::ensure!(is_plasma(), "only Plasma shows several wallpapers on one screen");
    let read = format!(
        "for (const d of desktops()) {{ if (d.screen != {screen}) continue; const all = partsOf(d); \
           const group = d.wallpaperPlugin; d.currentConfigGroup = ['Wallpaper', group, 'General']; \
           print(JSON.stringify({{plugin: group, image: d.readConfig('Image'), \
             parts: all.map(([end]) => {OWN:?}.reduce((p, k) => {{ p[k] = String(d.readConfig(k + end)); return p; }}, {{}}))}})); break; }}"
    );
    let said = evaluate(&read)?;
    anyhow::ensure!(!said.trim().is_empty(), "there is no such screen");
    let now: serde_json::Value = serde_json::from_str(said.trim())?;
    let data = dirs::data_dir().map(|d| d.join("wallkiln").to_string_lossy().into_owned()).unwrap_or_default();
    let mut parts: Vec<serde_json::Value> = now["parts"].as_array().cloned().unwrap_or_default();
    if now["plugin"] != PLUGIN {
        if grid == Grid::WHOLE {
            return Ok(());
        }
        // A picture WallKiln gave to Plasma's own plugin stays; what is not WallKiln's comes back when the parts are emptied.
        let image = if is_ours(&now, &data) { now["image"].as_str().unwrap_or_default() } else { "" };
        parts = vec![serde_json::json!({ "Image": image })];
    }
    install()?;
    remember_previous(Some(screen));
    let full: Vec<bool> = parts.iter().map(|p| OWN[..4].iter().any(|k| p[*k].as_str().is_some_and(|v| !v.is_empty()))).collect();
    let moved = place::moved(&full, grid.parts() as usize);
    let path = crate::config::Config::system_path();
    let mut config = crate::config::Config::load(&path)?;
    config.muted_screens = place::follow(&config.muted_screens, screen, parts.len(), &moved);
    config.flipped_screens = place::follow(&config.flipped_screens, screen, parts.len(), &moved);
    config.save(&path)?;
    if grid == Grid::WHOLE && moved == [None] {
        evaluate(&format!("for (const d of desktops()) {{ if (d.screen != {screen}) continue; {} }}", undivide()))?;
        restore_previous(Some(screen))?;
        return Ok(());
    }
    let new: Vec<serde_json::Value> = (0..place::MOST as usize)
        .map(|i| moved.get(i).copied().flatten().map_or_else(|| serde_json::json!({}), |from| parts[from].clone()))
        .collect();
    let (volume, output) = sound_settings();
    let (battery, lock, paused) = pause_settings();
    evaluate(&format!(
        "for (const d of desktops()) {{ if (d.screen != {screen}) continue; d.wallpaperPlugin = '{PLUGIN}'; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; const shared = {shared}; \
           for (const k in shared) d.writeConfig(k, shared[k]); \
           const all = {new}; all.forEach((p, i) => {{ for (const k of {OWN:?}) {{ const name = k + (i ? i + 1 : ''), v = p[k] || ''; \
             if (String(d.readConfig(name)) != v) d.writeConfig(name, v); }} }}); \
           d.writeConfig('Split', '{key}'); d.writeConfig('Monitor', String(d.screen)); \
           for (const [end, at] of partsOf(d)) {{ d.writeConfig('Volume' + end, {volume}); d.writeConfig('Flip' + end, {flip}); }} }}",
        shared = serde_json::json!({
            "Span": "0", "SoundOutput": output, "PauseOnBattery": battery, "PauseOnLock": lock, "Paused": paused, "Words": words(),
            "Transition": config.transition, "TransitionTime": config.transition_ms.to_string(),
            "Lights": light_settings(&config).0, "Program": light_settings(&config).1,
        }),
        new = serde_json::Value::Array(new),
        key = grid.key(),
        volume = volume_of(volume, "at"),
        flip = flip_of(&config.flipped_screens, "at"),
    ))?;
    Ok(())
}

/// One monitor as Plasma numbers it.
#[derive(Debug, Clone)]
pub struct Screen {
    pub index: u32,
    pub label: String,
    /// Left, top, width and height.
    pub rect: [i32; 4],
}

fn parse_screens(output: &str) -> Vec<Screen> {
    let mut screens: Vec<Screen> = output
        .lines()
        .filter_map(|line| {
            let v: Vec<i64> = line.split_whitespace().filter_map(|n| n.parse().ok()).collect();
            let [index, x, y, w, h] = v[..] else { return None };
            let rect = [x, y, w, h].map(|v| v as i32);
            Some(Screen { index: u32::try_from(index).ok()?, label: format!("Screen {} ({w}x{h} at {x},{y})", index + 1), rect })
        })
        .collect();
    screens.sort_by_key(|s| s.index);
    screens.dedup_by_key(|s| s.index);
    screens
}

/// Monitors of the running Plasma session (read-only query).
pub fn screens() -> Vec<Screen> {
    if !is_plasma() {
        return Vec::new();
    }
    let script = "for (const d of desktops()) { if (d.screen < 0) continue; \
        const g = screenGeometry(d.screen); \
        print(d.screen + ' ' + g.x + ' ' + g.y + ' ' + g.width + ' ' + g.height + '\\n'); }";
    evaluate(script).map(|o| parse_screens(&o)).unwrap_or_default()
}

/// The screens, and instead of a divided one its parts, numbered as in `place`.
pub fn places() -> Vec<Screen> {
    shown().into_iter().map(|(s, _)| s).collect()
}

/// What all desktops show, also those of other activities; `None` when Plasma does not say.
pub fn shown_anywhere() -> Option<Vec<String>> {
    if !is_plasma() {
        return None;
    }
    let script = "print(JSON.stringify([].concat(...desktops().map(d => { const all = partsOf(d); \
        d.currentConfigGroup = ['Wallpaper', d.wallpaperPlugin, 'General']; \
        const parts = all.map(([end]) => ['WebUrl', 'LiveScene', 'VideoUrl', 'Image'].map(k => String(d.readConfig(k + end)))); \
        parts[0].push(String(d.readConfig('Desktops'))); return parts; }))))";
    let all: Vec<Vec<String>> = serde_json::from_str(evaluate(script).ok()?.trim()).ok()?;
    let all: Vec<String> = all.iter().map(|d| d.iter().map(|w| crate::editor::decode(w)).collect::<Vec<_>>().join("\n")).collect();
    (!all.is_empty()).then_some(all)
}

/// The screens, or the parts of divided ones, and for each the paths of what WallKiln shows there.
pub fn shown() -> Vec<(Screen, Option<String>)> {
    let script = "print(JSON.stringify(desktops().filter(d => d.screen >= 0).map(d => { const all = partsOf(d); \
        d.currentConfigGroup = ['Wallpaper', d.wallpaperPlugin, 'General']; \
        return {screen: d.screen, plugin: d.wallpaperPlugin, split: all.length > 1 ? String(d.readConfig('Split')) : '', \
          parts: all.map(([end]) => ['Chosen', 'WebUrl', 'LiveScene', 'VideoUrl', 'Image'].map(k => String(d.readConfig(k + end))))}; })))";
    let now: Vec<serde_json::Value> =
        if is_plasma() { evaluate(script).ok().and_then(|o| serde_json::from_str(o.trim()).ok()).unwrap_or_default() } else { Vec::new() };
    let data = dirs::data_dir().map(|d| d.join("wallkiln").to_string_lossy().into_owned()).unwrap_or_default();
    shown_of(screens(), &now, &data)
}

fn shown_of(screens: Vec<Screen>, now: &[serde_json::Value], data: &str) -> Vec<(Screen, Option<String>)> {
    let on = |d: &serde_json::Value, part: usize| {
        let all: Vec<String> = d["parts"][part].as_array()?.iter().filter_map(|w| Some(crate::editor::decode(w.as_str()?))).collect();
        let empty = all.iter().all(String::is_empty);
        let all = all.join("\n");
        let divided = d["split"].as_str().is_some_and(|s| !s.is_empty());
        ((d["plugin"] == PLUGIN && !(divided && empty)) || all.contains(data)).then_some(all)
    };
    let mut found = Vec::new();
    for s in screens {
        let d = now.iter().find(|d| d["screen"] == s.index).unwrap_or(&serde_json::Value::Null);
        let grid = Grid::read(d["split"].as_str().unwrap_or_default());
        if grid == Grid::WHOLE {
            found.push((s, on(d, 0)));
            continue;
        }
        for (i, rect) in grid.cut(s.rect).into_iter().enumerate() {
            let part = i as u32 + 1;
            let label = format!("Screen {}, part {part} ({}x{} at {},{})", s.index + 1, rect[2], rect[3], rect[0], rect[1]);
            found.push((Screen { index: place::of(s.index, part), label, rect }, on(d, i)));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_has_the_words_of_the_language() {
        let russian: serde_json::Value = serde_json::from_str(&words_in("ru")).unwrap();
        assert_eq!(russian["Turn Off"], "Выключить");
        assert_eq!(russian["Back to Desktop"], "Вернуться на рабочий стол");
        assert_eq!(serde_json::from_str::<serde_json::Value>(&words_in("en-AU")).unwrap(), serde_json::json!({"language": "en-AU"}));
        assert_eq!(russian["language"], "ru");
        let widget: serde_json::Value = serde_json::from_str(&widget_words_in("uk")).unwrap();
        assert_eq!(widget.as_object().map(|o| o.len()), Some(13));
    }

    #[test]
    fn only_what_the_rule_changed_comes_back() {
        let desktop = |id: u32, url: &str| serde_json::json!({"id": id, "plugin": PLUGIN, "values": {"WebUrl": url, "Paused": "0"}});
        let before = serde_json::json!([desktop(1, "a"), desktop(2, "b"), desktop(3, "rule")]);
        let after = serde_json::json!([desktop(1, "rule"), desktop(2, "rule"), desktop(3, "rule")]);
        // The user chose another wallpaper on the second screen meanwhile.
        let now = serde_json::json!([desktop(1, "rule"), desktop(2, "mine"), desktop(3, "rule")]);
        let ids = |v: Vec<&serde_json::Value>| v.iter().map(|d| d["id"].as_u64().unwrap()).collect::<Vec<_>>();
        assert_eq!(ids(to_bring_back(&before, &after, &now)), [1]);
        assert_eq!(ids(to_bring_back(&before, &serde_json::Value::Null, &after)), [1, 2]);
        assert!(to_bring_back(&before, &after, &before).is_empty());
    }

    #[test]
    fn screens_are_looked_up_when_plasma_does_not_say() {
        let s = with_screen_lookup("for (const d of desktops()) { if (d.screen != 1) continue; }");
        assert!(s.starts_with("function screenOf(d)"));
        assert!(s.contains("screenOf(d) != 1") && s.contains("desktopForScreen(i)"));
        assert_eq!(with_screen_lookup("print(1)"), "print(1)");
    }

    #[test]
    fn a_virtual_desktop_gets_all_of_a_wallpaper() {
        let values = [("VideoUrl", "file:///a.mp4"), ("WebUrl", ""), ("Chosen", "/a"), ("Transition", "fade")];
        let s = desktop_script(Some(1), "id'1", &values).unwrap();
        assert!(s.contains("d.screen == 1") && s.contains(r#"all["id'1"] = {"#), "{s}");
        // Every key of its own is there, also the empty ones; what all share is not.
        assert!(PER_DESKTOP.iter().all(|k| s.contains(&format!("\"{k}\":"))), "{s}");
        assert!(s.contains(r#""VideoUrl":"file:///a.mp4""#) && s.contains(r#""Chosen":"/a""#) && !s.contains("fade"), "{s}");
        assert!(!s.contains("writeConfig('LiveProgram'"));
    }

    #[test]
    fn script_sets_plugin_and_screen() {
        let s = wallpaper_script("org.kde.image", "Image", "file:///a.png", Some(1));
        assert!(s.contains("d.wallpaperPlugin = 'org.kde.image'"));
        assert!(s.contains("d.screen == 1"));
    }

    #[test]
    fn rules_are_written_by_screen() {
        use crate::playback::Action;
        let some = std::collections::BTreeMap::from([(1, Action::Stop)]);
        let s = rules_script(&some);
        assert!(s.contains(r#"const rules = {"1":"stop"};"#) && s.contains("rules[d.screen] || ''"), "{s}");
        let every = std::collections::BTreeMap::from([(crate::programs::EVERY_SCREEN, Action::Keep)]);
        assert!(rules_script(&every).contains("rules[d.screen] || 'keep'"));
    }

    #[test]
    fn a_wallpaper_for_a_part_leaves_the_others() {
        let values = [("VideoUrl", "file:///a.mp4"), ("Volume", "1"), ("Paused", "0")];
        let part = show_script(Some(place::of(1, 2)), &values, &[]).unwrap();
        assert!(part.contains("d.screen == 1") && part.contains("p[1] == 201"), "{part}");
        assert!(part.contains("d.writeConfig('VideoUrl' + end, \"file:///a.mp4\")") && part.contains(".includes(201)"));
        // The pause is for the whole monitor, and it stays divided.
        assert!(part.contains("d.writeConfig('Paused', \"0\")") && !part.contains("'Split', ''"));
        let whole = show_script(Some(1), &values, &[]).unwrap();
        assert!(whole.contains("const end = ''") && whole.contains("d.writeConfig('Split', '')") && whole.contains(".includes(d.screen)"));
        assert!(with_parts(&whole).starts_with("function partsOf(d)"));
        assert_eq!(with_parts("print(1)"), "print(1)");
    }

    #[test]
    fn a_divided_screen_is_told_by_its_parts() {
        let screens = || parse_screens("0 0 0 1920 1080\n1 1920 0 1920 1080\n");
        let now = serde_json::json!([
            {"screen": 0, "plugin": PLUGIN, "split": "2x1", "parts": [["/library/a", "", "", "", ""], ["", "", "", "", ""]]},
            {"screen": 1, "plugin": "org.kde.image", "split": "", "parts": [["", "", "", "", "/usr/share/b.png"]]},
        ]);
        let all = shown_of(screens(), now.as_array().unwrap(), "/data/wallkiln");
        assert_eq!(all.iter().map(|(s, _)| s.index).collect::<Vec<_>>(), [100, 200, 1]);
        assert_eq!(all[1].0.rect, [960, 0, 960, 1080]);
        assert!(all[0].1.as_ref().is_some_and(|w| w.contains("/library/a")) && all[1].1.is_none() && all[2].1.is_none());
    }

    #[test]
    fn a_divided_screen_comes_back_after_a_rule() {
        let whole = |url: &str| serde_json::json!([{"id": 1, "plugin": PLUGIN, "values": {"WebUrl": url, "Split": ""}}]);
        // The rule shows what the first part had: only the division tells them apart.
        let before = serde_json::json!([{"id": 1, "plugin": PLUGIN, "values": {"WebUrl": "a", "Split": "2x1", "WebUrl2": "b"}}]);
        assert_eq!(to_bring_back(&before, &whole("a"), &whole("a")).len(), 1);
        assert!(to_bring_back(&before, &whole("a"), &whole("mine")).is_empty());
        // Keys that were never written are not a difference.
        let old = serde_json::json!([{"id": 1, "plugin": PLUGIN, "values": {"WebUrl": "a"}}]);
        assert!(to_bring_back(&old, &whole("a"), &whole("a")).is_empty());
    }

    #[test]
    fn a_game_knows_its_part_and_its_screen() {
        let said = r#"{"x":1920,"y":0,"w":1920,"h":1080,"split":"1x2","index":1,"web":"w"}"#;
        let d = &parts_read(said)[0];
        assert_eq!((d["x"].as_i64(), d["y"].as_i64(), d["h"].as_i64()), (Some(1920), Some(540), Some(540)));
        assert_eq!((d["screenY"].as_i64(), d["part"].as_bool()), (Some(0), Some(true)));
    }

    #[test]
    fn every_setting_of_a_part_is_in_the_plugin() {
        let known = include_str!("../plasma/org.wallkiln.video/contents/config/main.xml");
        // `Chosen` is only for the window.
        for key in OWN.iter().filter(|k| **k != "Chosen") {
            for end in ["", "2", "3", "4"] {
                assert!(known.contains(&format!("name=\"{key}{end}\"")), "{key}{end}");
            }
        }
    }

    #[test]
    fn screens_are_sorted_and_unique() {
        let s = parse_screens("1 1920 0 1920 1080\n0 0 0 1920 1080\n0 0 0 1920 1080\n");
        assert_eq!(s.iter().map(|s| s.index).collect::<Vec<_>>(), [0, 1]);
    }

    #[test]
    fn url_escapes_quotes_and_spaces() {
        assert_eq!(file_url(Path::new("/a b/it's#1.mp4")), "file:///a%20b/it%27s%231.mp4");
    }
}

#[cfg(test)]
mod web_safety {
    /// Web wallpapers are somebody else's code. The policy written into their
    /// pages does not act on SVG and XHTML documents, so this setting is what
    /// keeps them off the network: with it on and nothing watching the disk,
    /// such a page has sent a local file to a server. It is on only behind
    /// PageGuard, which refuses every file outside the page and chosen files.
    #[test]
    fn web_pages_never_reach_remote_urls() {
        let (_, view) = super::FILES.iter().find(|(name, _)| name.ends_with("WebView.qml")).unwrap();
        let settings: Vec<&str> =
            view.lines().map(str::trim).filter(|l| l.starts_with("settings.localContentCanAccessRemoteUrls")).collect();
        // A site (`address.rs`) is no local content, and gets nothing of the setting.
        assert_eq!(settings, [r#"settings.localContentCanAccessRemoteUrls: web.guarded && web.address === """#]);
        // And `guarded` comes from the guard alone.
        let guarded: Vec<&str> = view.lines().map(str::trim).filter(|l| l.contains("bool guarded")).collect();
        assert_eq!(guarded, ["readonly property bool guarded: guard !== null"]);
    }

    /// Windows takes the code of the page's volume from between the backquotes of this file (`win_web.rs`).
    #[test]
    fn the_volume_of_pages_is_all_between_two_backquotes() {
        let file = super::FILES.iter().find(|(name, _)| name.ends_with("PageLevels.js")).unwrap().1;
        let parts: Vec<&str> = file.split('`').collect();
        assert!(parts.len() == 3 && parts[1].contains("window.wallkilnLevel = function"));
    }

    /// A file of the plugin left out of the program would be missing on every
    /// desktop but the maker's.
    #[test]
    fn every_file_of_the_plugin_is_carried() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("plasma/org.wallkiln.video/contents/ui");
        for file in std::fs::read_dir(folder).unwrap() {
            let name = format!("contents/ui/{}", file.unwrap().file_name().to_string_lossy());
            let carried = super::FILES.iter().any(|(n, _)| *n == name) || super::COMPILED.iter().any(|(n, _)| *n == name);
            assert!(carried, "{name} is not in FILES");
        }
    }

    /// The web engine is loaded into Plasma only where wallkiln-web is missing.
    #[test]
    fn plasma_shows_pages_of_another_process() {
        let text = |file: &str| super::FILES.iter().find(|(name, _)| name.ends_with(file)).unwrap().1;
        assert!(text("/Part.qml").contains("source: root.webInside ? \"WebView.qml\" : \"WebRemote.qml\""));
        for file in ["/main.qml", "/Part.qml", "/WebRemote.qml"] {
            assert!(!text(file).contains("import QtWebEngine"), "{file}");
        }
    }
}
