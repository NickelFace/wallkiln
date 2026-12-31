// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! plasma.rs — video wallpapers through our own Plasma wallpaper plugin.
//!
//! A layer-shell surface covers the desktop icons. A Plasma wallpaper plugin
//! is drawn underneath them, and Plasma keeps it running after we exit.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

const PLUGIN: &str = "org.wallkiln.video";

const FILES: [(&str, &str); 26] = [
    ("contents/ui/Saver.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/Saver.qml")),
    ("contents/ui/SaverLayer.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/SaverLayer.qml")),
    ("contents/ui/SaverWindow.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/SaverWindow.qml")),
    ("contents/ui/Transitions.js", include_str!("../plasma/org.wallkiln.video/contents/ui/Transitions.js")),
    ("contents/ui/Curtain.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/Curtain.qml")),
    ("contents/ui/Span.js", include_str!("../plasma/org.wallkiln.video/contents/ui/Span.js")),
    ("contents/ui/Heard.js", include_str!("../plasma/org.wallkiln.video/contents/ui/Heard.js")),
    ("contents/ui/Play.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/Play.qml")),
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
    ("metadata.json", include_str!("../plasma/org.wallkiln.video/metadata.json")),
    ("contents/config/main.xml", include_str!("../plasma/org.wallkiln.video/contents/config/main.xml")),
    ("contents/ui/main.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/main.qml")),
    ("contents/ui/VideoView.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/VideoView.qml")),
];

/// Copy the plugin into the user's data directory (also updates it). Plasma
/// keeps the QML it has loaded, so a changed plugin is noted for the window,
/// which offers to restart Plasma.
fn install() -> Result<()> {
    let root = dirs::data_dir().context("no data directory")?.join("plasma/wallpapers").join(PLUGIN);
    let mut changed = false;
    for (name, body) in FILES {
        let path = root.join(name);
        if std::fs::read_to_string(&path).is_ok_and(|old| old == body) {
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

/// Which Plasma screen to change; unset means all of them.
static SCREEN: OnceLock<u32> = OnceLock::new();

pub fn set_target_screen(screen: u32) {
    let _ = SCREEN.set(screen);
}

/// The wallpaper the user chose, whatever is made of it to show it.
static CHOSEN: OnceLock<PathBuf> = OnceLock::new();

pub fn set_chosen(wallpaper: &Path) {
    let _ = CHOSEN.set(wallpaper.canonicalize().unwrap_or_else(|_| wallpaper.to_path_buf()));
}

/// The volume in a script: screens the user silenced stay silent, but one wallpaper over all of them has one sound.
fn volume_of(volume: &str) -> String {
    let muted = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default().muted_screens;
    format!("(d.readConfig('Span') != '1' && {muted:?}.includes(d.screen) ? '0' : '{volume}')")
}

/// Whether a screen shows its wallpaper as in a mirror, in a script. One over all of them is never turned.
fn flip_of(flipped: &[u32]) -> String {
    format!("(d.readConfig('Span') != '1' && {flipped:?}.includes(d.screen) ? '1' : '0')")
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
           d.writeConfig('TransitionTime', '{ms}'); d.writeConfig('Transition', {kind}); d.writeConfig('Flip', {flip}); }}",
        ms = config.transition_ms,
        kind = serde_json::to_string(&config.transition)?,
        flip = flip_of(&config.flipped_screens),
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
    let script = with_screen_lookup(script);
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
        "for (const d of desktops()) {{ if (!({wanted})) continue; \
           d.wallpaperPlugin = '{plugin}'; \
           d.currentConfigGroup = ['Wallpaper', '{plugin}', 'General']; \
           d.writeConfig('{key}', '{url}'); }}"
    )
}

fn set_wallpaper(plugin: &str, key: &str, file: &Path) -> Result<()> {
    remember_previous();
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
fn remember_previous() {
    let Some(path) = previous_path() else { return };
    let Ok(now) = current_wallpapers() else { return };
    let data = dirs::data_dir().map(|d| d.join("wallkiln").to_string_lossy().into_owned()).unwrap_or_default();
    let mut saved: serde_json::Map<String, serde_json::Value> =
        std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let target = SCREEN.get().copied();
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

/// Put back what the desktops (or one screen) showed before WallKiln.
/// `false` when nothing was written down for them.
pub fn restore_previous(screen: Option<u32>) -> Result<bool> {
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
            "for (const d of desktops()) {{ if (d.screen != {n}) continue; d.wallpaperPlugin = {plugin}; \
               if ({image} != '') {{ d.currentConfigGroup = ['Wallpaper', {plugin}, 'General']; d.writeConfig('Image', {image}); }} }}"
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
const SETTINGS: [&str; 6] = ["Volume", "SoundOutput", "PauseOnBattery", "PauseOnLock", "Paused", "Words"];

/// The desktops of `before` to bring back: those that `now` still show what
/// they did `after` the change, and not what the user chose since.
fn to_bring_back<'a>(before: &'a serde_json::Value, after: &serde_json::Value, now: &serde_json::Value) -> Vec<&'a serde_json::Value> {
    let of = |all: &serde_json::Value, id: &serde_json::Value| -> Option<Vec<serde_json::Value>> {
        let d = all.as_array()?.iter().find(|d| d["id"] == *id)?;
        let shows = ["WebUrl", "LiveScene", "VideoUrl", "Image"].map(|k| d["values"][k].clone());
        Some(std::iter::once(d["plugin"].clone()).chain(shows).collect())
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
    let mut script = String::new();
    for d in back {
        let mut values = d["values"].as_object().cloned().unwrap_or_default();
        values.retain(|k, _| !SETTINGS.contains(&k.as_str()) && !["Transition", "TransitionTime", "Flip"].contains(&k.as_str()));
        if d["plugin"] == PLUGIN {
            let settings = [volume, &output, battery, lock, paused, &words()].map(serde_json::Value::from);
            values.extend(SETTINGS.map(str::to_owned).into_iter().zip(settings));
        }
        // JSON is safe JavaScript.
        script.push_str(&format!(
            "for (const d of desktops()) {{ if (d.id != {id}) continue; const values = {values}; d.wallpaperPlugin = {plugin}; \
               d.currentConfigGroup = ['Wallpaper', {plugin}, 'General']; for (const k in values) d.writeConfig(k, k == 'Volume' ? {volume} : values[k]); }}",
            volume = volume_of(volume),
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
    if spans() || !config.transition.is_empty() || !config.flipped_screens.is_empty() {
        // Plasma's own plugin knows only its monitor, and neither transitions nor mirrors.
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
/// The third says whether the user, or a rule for a program, paused the wallpapers.
fn pause_settings() -> (&'static str, &'static str, &'static str) {
    let cfg = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
    let flag = |on: bool| if on { "1" } else { "0" };
    (flag(cfg.pause_on_battery), flag(cfg.pause_on_lock), flag(cfg.paused || crate::programs::pausing().is_some()))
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

/// Change the pauses on every desktop that shows our plugin, at once.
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

pub fn set_pauses(battery: bool, lock: bool) -> Result<()> {
    if !is_plasma() {
        return Ok(());
    }
    let flag = |on: bool| if on { "1" } else { "0" };
    evaluate(&format!(
        "for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}') continue; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; \
           d.writeConfig('PauseOnBattery', '{}'); d.writeConfig('PauseOnLock', '{}'); }}",
        flag(battery),
        flag(lock)
    ))?;
    Ok(())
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

/// The path a `file://` URL names.
fn path_of_url(url: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let rest = url.strip_prefix("file://")?.as_bytes();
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
           const g = screenGeometry(d.screen); d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; \
           out.push(JSON.stringify({{x: g.x, y: g.y, w: g.width, h: g.height, web: d.readConfig('WebUrl'), \
             live: d.readConfig('LiveScene'), program: d.readConfig('LiveProgram'), properties: d.readConfig('WebProperties')}})); }} \
         print(out.join('\\n'));"
    );
    let desktops: Vec<serde_json::Value> = evaluate(&script)?.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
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
    if Command::new("pgrep").args(["-x", "wallkiln-play"]).output().is_ok_and(|o| o.status.success()) {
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
        .env("WALLKILN_PLAY_X", number(desktop, "x").to_string())
        .env("WALLKILN_PLAY_Y", number(desktop, "y").to_string())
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
        ("span", "Span"),
    ];
    let read: String = keys.iter().map(|(k, key)| format!(", {k}: d.readConfig('{key}')")).collect();
    let script = format!(
        "const out = []; for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}' || d.screen < 0) continue; \
           const g = screenGeometry(d.screen); d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; \
           out.push(JSON.stringify({{x: g.x, y: g.y{read}}})); }} \
         print(out.join('\\n'));"
    );
    let mut desktops: Vec<serde_json::Value> = evaluate(&script)?.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    desktops.iter_mut().for_each(|d| d["language"] = crate::i18n::current().into());
    if desktops.is_empty() || Command::new("pgrep").args(["-x", "wallkiln-play"]).output().is_ok_and(|o| o.status.success()) {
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
        ("WebUrl", &file_url(&page)),
    ])?;
    Ok(true)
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
           const at = String(d.readConfig('WebUrl')).split({copy}); \
           if (at.length > 1 && /^(~\\d+)?\\//.test(at[1])) d.writeConfig('WebProperties', {value}); }}"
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
    let volume = volume_of(if on { "1" } else { "0" });
    // A JSON string is also a safe JavaScript string literal.
    let output = serde_json::to_string(&output_description(output))?;
    evaluate(&format!(
        "for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}') continue; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; \
           d.writeConfig('SoundOutput', {output}); \
           d.writeConfig('Volume', {volume}); }}"
    ))?;
    Ok(())
}

/// Switch to our plugin and write its settings.
fn show(values: &[(&str, &str)]) -> Result<()> {
    let (first, rest) = values.split_first().context("nothing to show")?;
    remember_previous();
    let screen = SCREEN.get().copied();
    // What the last wallpaper left there.
    let picture = values.iter().any(|(k, _)| *k == "Image");
    let chosen = CHOSEN.get().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let config = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
    let time = config.transition_ms.to_string();
    // The transition is told first: it holds back what follows.
    let shared = [
        ("TransitionTime", &time[..]),
        ("Transition", &config.transition),
        ("Span", if spans() { "1" } else { "0" }),
        ("Flip", ""),
        ("Chosen", &chosen),
        ("Image", ""),
    ];
    let shared = &shared[..shared.len() - picture as usize];
    let mut script = wallpaper_script(PLUGIN, first.0, "", screen);
    script.truncate(script.len() - " }".len());
    for (key, value) in shared.iter().chain(std::iter::once(first)).chain(rest) {
        // A JSON string is also a safe JavaScript string literal.
        let value = match *key {
            "Volume" => volume_of(value),
            "Flip" => flip_of(&config.flipped_screens),
            _ => serde_json::to_string(value)?,
        };
        script.push_str(&format!(" d.writeConfig('{key}', {value});"));
    }
    script.push_str(" }");
    evaluate(&script)?;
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

/// What all desktops show, also those of other activities; `None` when Plasma does not say.
pub fn shown_anywhere() -> Option<Vec<String>> {
    if !is_plasma() {
        return None;
    }
    let script = "print(JSON.stringify(desktops().map(d => { \
        d.currentConfigGroup = ['Wallpaper', d.wallpaperPlugin, 'General']; \
        return ['WebUrl', 'LiveScene', 'VideoUrl', 'Image'].map(k => String(d.readConfig(k))); })))";
    let all: Vec<Vec<String>> = serde_json::from_str(evaluate(script).ok()?.trim()).ok()?;
    let all: Vec<String> = all.iter().map(|d| d.iter().map(|w| crate::editor::decode(w)).collect::<Vec<_>>().join("\n")).collect();
    (!all.is_empty()).then_some(all)
}

/// The screens, and for each the paths of what WallKiln shows there.
pub fn shown() -> Vec<(Screen, Option<String>)> {
    let script = "print(JSON.stringify(desktops().filter(d => d.screen >= 0).map(d => { \
        d.currentConfigGroup = ['Wallpaper', d.wallpaperPlugin, 'General']; \
        return {screen: d.screen, plugin: d.wallpaperPlugin, what: ['Chosen', 'WebUrl', 'LiveScene', 'VideoUrl', 'Image'].map(k => String(d.readConfig(k)))}; })))";
    let now: Vec<serde_json::Value> =
        if is_plasma() { evaluate(script).ok().and_then(|o| serde_json::from_str(o.trim()).ok()).unwrap_or_default() } else { Vec::new() };
    let data = dirs::data_dir().map(|d| d.join("wallkiln").to_string_lossy().into_owned()).unwrap_or_default();
    let on = |n: u32| {
        let d = now.iter().find(|d| d["screen"] == n)?;
        let all: Vec<String> = d["what"].as_array()?.iter().filter_map(|w| Some(crate::editor::decode(w.as_str()?))).collect();
        let all = all.join("\n");
        (d["plugin"] == PLUGIN || all.contains(&data)).then_some(all)
    };
    screens().into_iter().map(|s| (s.clone(), on(s.index))).collect()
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
    fn script_sets_plugin_and_screen() {
        let s = wallpaper_script("org.kde.image", "Image", "file:///a.png", Some(1));
        assert!(s.contains("d.wallpaperPlugin = 'org.kde.image'"));
        assert!(s.contains("d.screen == 1"));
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
        assert_eq!(settings, ["settings.localContentCanAccessRemoteUrls: web.guarded"]);
        // And `guarded` comes from the guard alone.
        let guarded: Vec<&str> = view.lines().map(str::trim).filter(|l| l.contains("bool guarded")).collect();
        assert_eq!(guarded, ["readonly property bool guarded: guard !== null"]);
    }

    /// A file of the plugin left out of the program would be missing on every
    /// desktop but the maker's.
    #[test]
    fn every_file_of_the_plugin_is_carried() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("plasma/org.wallkiln.video/contents/ui");
        for file in std::fs::read_dir(folder).unwrap() {
            let name = format!("contents/ui/{}", file.unwrap().file_name().to_string_lossy());
            assert!(super::FILES.iter().any(|(n, _)| *n == name), "{name} is not in FILES");
        }
    }

    /// The web engine is loaded into Plasma only where wallkiln-web is missing.
    #[test]
    fn plasma_shows_pages_of_another_process() {
        let text = |file: &str| super::FILES.iter().find(|(name, _)| name.ends_with(file)).unwrap().1;
        assert!(text("/main.qml").contains("source: root.webInside ? \"WebView.qml\" : \"WebRemote.qml\""));
        for file in ["/main.qml", "/WebRemote.qml"] {
            assert!(!text(file).contains("import QtWebEngine"), "{file}");
        }
    }
}
