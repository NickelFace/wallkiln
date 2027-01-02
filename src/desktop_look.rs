// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! desktop_look.rs — the rest of Plasma after the wallpaper: the accent colour of the system, and the picture of
//! the lock screen. Both are off until the user turns them on, and turning one off puts back what was there.
//!
//! The tray looks at what the first screen shows (`watch`). What was there before is kept in
//! `<data>/wallkiln/desktop-look.json`, written before anything is changed. What the user has changed himself
//! meanwhile is left as he has it.

use crate::config::Config;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const GENERAL: &str = "[General]";
/// The keys of the accent colour in `kdeglobals`.
const ACCENT: [&str; 2] = ["AccentColor", "accentColorFromWallpaper"];
const GREETER: &str = "[Greeter]";
const GREETER_IMAGE: &str = "[Greeter][Wallpaper][org.kde.image][General]";

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    accent: Option<Accent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lock: Option<Lock>,
}

#[derive(Default, Serialize, Deserialize)]
struct Accent {
    /// The values of [`ACCENT`] before, in that order.
    before: [Option<String>; 2],
    /// The colour scheme then, and the colours `kdeglobals` had of it (`[Colors:…]` and their like).
    scheme: Option<String>,
    colours: String,
    /// The colour WallKiln set, as `r,g,b`.
    set: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Lock {
    plugin: Option<String>,
    image: Option<String>,
    preview: Option<String>,
    /// The address of the picture WallKiln set.
    set: String,
}

// ── The files of KConfig ─────────────────────────────────────────────────────

/// The sections of a KConfig file: the header of each (empty before the first) and its lines.
fn sections(text: &str) -> Vec<(String, Vec<String>)> {
    let mut all = vec![(String::new(), Vec::new())];
    for line in text.lines() {
        if line.starts_with('[') {
            all.push((line.trim_end().to_owned(), Vec::new()));
        } else if let Some((_, lines)) = all.last_mut() {
            lines.push(line.to_owned());
        }
    }
    all
}

fn written(sections: &[(String, Vec<String>)]) -> String {
    let mut out = String::new();
    for (header, lines) in sections {
        if !header.is_empty() {
            if !out.is_empty() && !out.ends_with("\n\n") {
                out.push('\n');
            }
            out.push_str(header);
            out.push('\n');
        }
        for line in lines {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn value_of<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split_once('=').filter(|(k, _)| k.trim() == key).map(|(_, v)| v)
}

fn get(text: &str, group: &str, key: &str) -> Option<String> {
    let all = sections(text);
    let lines = all.iter().filter(|(header, _)| header == group).flat_map(|(_, lines)| lines);
    lines.filter_map(|l| value_of(l, key)).next_back().map(str::to_owned)
}

/// The file with `key` of `group` as `value`, or without it. A group left with nothing goes too.
fn set(text: &str, group: &str, key: &str, value: Option<&str>) -> String {
    let mut all = sections(text);
    for (_, lines) in all.iter_mut().filter(|(header, _)| header == group) {
        lines.retain(|l| value_of(l, key).is_none());
    }
    match value {
        Some(value) => {
            let line = format!("{key}={value}");
            match all.iter_mut().find(|(header, _)| header == group) {
                Some((_, lines)) => {
                    let end = lines.iter().rposition(|l| !l.is_empty()).map_or(0, |i| i + 1);
                    lines.insert(end, line);
                }
                None => all.push((group.to_owned(), vec![line])),
            }
        }
        None => all.retain(|(header, lines)| header != group || lines.iter().any(|l| !l.is_empty())),
    }
    written(&all)
}

/// The sections a colour scheme brings.
fn of_scheme(header: &str) -> bool {
    header.starts_with("[Colors:") || header.starts_with("[ColorEffects:") || header == "[WM]"
}

fn colours_of(text: &str) -> String {
    let mut all = sections(text);
    all.retain(|(header, _)| of_scheme(header));
    written(&all)
}

/// The file with the colour sections `colours` instead of its own.
fn with_colours(text: &str, colours: &str) -> String {
    let mut all = sections(text);
    all.retain(|(header, _)| !of_scheme(header));
    all.extend(sections(colours).into_iter().filter(|(header, _)| of_scheme(header)));
    written(&all)
}

fn config_file(name: &str) -> Result<PathBuf> {
    Ok(dirs::config_dir().context("no config directory")?.join(name))
}

fn read(name: &str) -> Result<String> {
    match std::fs::read_to_string(config_file(name)?) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e).with_context(|| format!("reading {name}")),
    }
}

/// Written beside it and put in its place, so that nobody reads half a file; a link stays a link.
fn write(name: &str, text: &str) -> Result<()> {
    let path = config_file(name)?;
    let path = path.canonicalize().unwrap_or(path);
    let dir = path.parent().context("bad path")?;
    std::fs::create_dir_all(dir)?;
    let beside = dir.join(format!(".{name}.wallkiln"));
    std::fs::write(&beside, text).with_context(|| format!("writing {name}"))?;
    if let Ok(old) = std::fs::metadata(&path) {
        std::fs::set_permissions(&beside, old.permissions())?;
    }
    std::fs::rename(&beside, &path).with_context(|| format!("writing {name}"))
}

// ── What is kept ─────────────────────────────────────────────────────────────

fn data_dir() -> Result<PathBuf> {
    Ok(dirs::data_dir().context("no data directory")?.join("wallkiln"))
}

fn kept_file() -> Result<PathBuf> {
    Ok(data_dir()?.join("desktop-look.json"))
}

/// Read, change and write what is kept, one process at a time: the tray and the window both do.
fn with_kept(change: impl FnOnce(&mut Kept, &dyn Fn(&Kept) -> Result<()>) -> Result<()>) -> Result<()> {
    let dir = data_dir()?;
    std::fs::create_dir_all(&dir)?;
    let lock = std::fs::File::create(dir.join("desktop-look.lock"))?;
    // SAFETY: the descriptor of a file that is open until the end of this function.
    unsafe { libc::flock(std::os::fd::AsRawFd::as_raw_fd(&lock), libc::LOCK_EX) };
    let file = kept_file()?;
    let mut kept: Kept = match std::fs::read_to_string(&file) {
        Ok(text) => serde_json::from_str(&text).with_context(|| format!("reading {}", file.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Kept::default(),
        Err(e) => return Err(e.into()),
    };
    let save = |kept: &Kept| -> Result<()> {
        if kept.accent.is_none() && kept.lock.is_none() {
            let _ = std::fs::remove_file(&file);
        } else {
            std::fs::write(&file, serde_json::to_string_pretty(kept)?)?;
        }
        Ok(())
    };
    change(&mut kept, &save)?;
    save(&kept)
}

// ── The accent colour ────────────────────────────────────────────────────────

/// Running programs take the colours of `kdeglobals` again.
fn palette_changed() {
    let told = zbus::blocking::Connection::session().and_then(|bus| {
        // 0: the palette.
        bus.emit_signal(None::<&str>, "/KGlobalSettings", "org.kde.KGlobalSettings", "notifyChange", &(0i32, 0i32))
    });
    if let Err(e) = told {
        log::warn!("the programs were not told of the colours: {e}");
    }
}

/// Plasma's own tool puts the accent into the colours of the scheme and tells the programs.
fn apply_accent(rgb: &str) -> Result<()> {
    let [r, g, b] = [0, 1, 2].map(|i| rgb.split(',').nth(i).and_then(|n| n.parse::<u8>().ok()).unwrap_or(0));
    let status = Command::new("plasma-apply-colorscheme").arg("--accent-color").arg(format!("#{r:02x}{g:02x}{b:02x}")).status();
    let status = status.context("cannot run plasma-apply-colorscheme")?;
    anyhow::ensure!(status.success(), "plasma-apply-colorscheme ended with {status}");
    Ok(())
}

fn set_accent(colour: [u8; 3]) -> Result<()> {
    let rgb = colour.map(|c| c.to_string()).join(",");
    with_kept(|kept, save| {
        let text = read("kdeglobals")?;
        let now = get(&text, GENERAL, ACCENT[0]);
        // The first time, and after the user chose a colour himself: what is there now is what comes back.
        if kept.accent.as_ref().is_none_or(|a| now.as_deref() != Some(&a.set)) {
            kept.accent = Some(Accent {
                before: ACCENT.map(|key| get(&text, GENERAL, key)),
                scheme: get(&text, GENERAL, "ColorScheme"),
                colours: colours_of(&text),
                set: rgb.clone(),
            });
        } else if now.as_deref() == Some(&rgb) {
            return Ok(());
        }
        if let Some(accent) = &mut kept.accent {
            accent.set.clone_from(&rgb);
        }
        save(kept)?;
        // "From wallpaper" of Plasma would take its own colour over ours.
        let text = set(&set(&text, GENERAL, ACCENT[0], Some(&rgb)), GENERAL, ACCENT[1], Some("false"));
        write("kdeglobals", &text)?;
        apply_accent(&rgb)
    })
}

/// Put back the accent colour from before, unless the user has chosen another meanwhile.
fn restore_accent(kept: &mut Kept) -> Result<()> {
    let Some(accent) = &kept.accent else { return Ok(()) };
    let mut text = read("kdeglobals")?;
    if get(&text, GENERAL, ACCENT[0]).as_deref() == Some(&accent.set) {
        for (key, value) in ACCENT.into_iter().zip(&accent.before) {
            text = set(&text, GENERAL, key, value.as_deref());
        }
        // Another scheme was applied meanwhile: its colours stay.
        if get(&text, GENERAL, "ColorScheme") == accent.scheme {
            text = with_colours(&text, &accent.colours);
            write("kdeglobals", &text)?;
            palette_changed();
        } else {
            write("kdeglobals", &text)?;
            match &accent.before[0] {
                Some(before) => apply_accent(before)?,
                None => palette_changed(),
            }
        }
    }
    kept.accent = None;
    Ok(())
}

/// The colour a picture is best known by: the strongest of its hues, or its average when it has hardly any.
pub fn accent_of(picture: &image::RgbaImage) -> [u8; 3] {
    const HUES: usize = 24;
    let small = image::imageops::thumbnail(picture, 96, 54);
    let mut hues = [[0.0f64; 4]; HUES];
    let mut all = [0.0f64; 4];
    for p in small.pixels() {
        let rgb = [p[0], p[1], p[2]].map(|c| f64::from(c) / 255.0);
        let (most, least) = (rgb.iter().fold(0.0f64, |a, &b| a.max(b)), rgb.iter().fold(1.0f64, |a, &b| a.min(b)));
        let chroma = most - least;
        for i in 0..3 {
            all[i] += rgb[i];
        }
        all[3] += 1.0;
        if chroma < 0.08 || most < 0.15 {
            continue;
        }
        let [r, g, b] = rgb;
        let turn = if most == r {
            ((g - b) / chroma).rem_euclid(6.0)
        } else if most == g {
            (b - r) / chroma + 2.0
        } else {
            (r - g) / chroma + 4.0
        } / 6.0;
        // Colourful and bright points count for more.
        let weight = chroma * chroma * most;
        let hue = &mut hues[((turn * HUES as f64) as usize).min(HUES - 1)];
        for i in 0..3 {
            hue[i] += rgb[i] * weight;
        }
        hue[3] += weight;
    }
    let near = |i: usize| hues[(i + HUES - 1) % HUES][3] / 2.0 + hues[i][3] + hues[(i + 1) % HUES][3] / 2.0;
    let best = (0..HUES).max_by(|&a, &b| near(a).total_cmp(&near(b))).unwrap_or(0);
    // Hardly a point of colour in the picture: it is a grey one.
    let from = if near(best) > all[3] * 0.002 && hues[best][3] > 0.0 { hues[best] } else { all };
    let mean = [0, 1, 2].map(|i| from[i] / from[3].max(f64::EPSILON));
    // Neither too dark nor too pale to be told from the window behind it.
    let most = mean.iter().fold(0.0f64, |a, &b| a.max(b));
    let scale = if most > 0.0 { most.clamp(0.45, 0.92) / most } else { 0.0 };
    mean.map(|c| if most > 0.0 { (c * scale * 255.0).round() as u8 } else { 115 })
}

// ── The lock screen ──────────────────────────────────────────────────────────

fn set_lock(picture: &Path) -> Result<()> {
    let url = crate::plasma::file_url(picture);
    with_kept(|kept, save| {
        let text = read("kscreenlockerrc")?;
        let now = get(&text, GREETER_IMAGE, "Image");
        if kept.lock.as_ref().is_none_or(|l| now.as_deref() != Some(&l.set)) {
            kept.lock = Some(Lock {
                plugin: get(&text, GREETER, "WallpaperPlugin"),
                image: now,
                preview: get(&text, GREETER_IMAGE, "PreviewImage"),
                set: url.clone(),
            });
        }
        if let Some(lock) = &mut kept.lock {
            lock.set.clone_from(&url);
        }
        save(kept)?;
        let text = set(&text, GREETER, "WallpaperPlugin", Some("org.kde.image"));
        let text = set(&text, GREETER_IMAGE, "Image", Some(&url));
        write("kscreenlockerrc", &set(&text, GREETER_IMAGE, "PreviewImage", Some(&url)))
    })
}

/// Put back the picture from before, unless the user has chosen another meanwhile.
fn restore_lock(kept: &mut Kept) -> Result<()> {
    let Some(lock) = &kept.lock else { return Ok(()) };
    let text = read("kscreenlockerrc")?;
    let ours = get(&text, GREETER_IMAGE, "Image").as_deref() == Some(&lock.set)
        && get(&text, GREETER, "WallpaperPlugin").as_deref() == Some("org.kde.image");
    if ours {
        let text = set(&text, GREETER, "WallpaperPlugin", lock.plugin.as_deref());
        let text = set(&text, GREETER_IMAGE, "Image", lock.image.as_deref());
        write("kscreenlockerrc", &set(&text, GREETER_IMAGE, "PreviewImage", lock.preview.as_deref()))?;
        let _ = std::fs::remove_dir_all(data_dir()?.join("lockscreen"));
    }
    kept.lock = None;
    Ok(())
}

/// Put back what is not wanted any more: after a switch was turned off, by the window or by the tray.
pub fn restore_unwanted() -> Result<()> {
    if !kept_file()?.exists() {
        return Ok(());
    }
    with_kept(|kept, _| {
        // Read inside the lock: a switch may just have been turned on again.
        let config = Config::load(&Config::system_path())?;
        if !config.accent_from_wallpaper {
            restore_accent(kept)?;
        }
        if !config.lock_screen_from_wallpaper {
            restore_lock(kept)?;
        }
        Ok(())
    })
}

// ── A picture of the wallpaper ───────────────────────────────────────────────

/// A frame of the wallpaper the user chose, as a PNG file at `out`.
fn frame(wallpaper: &Path, out: &Path) -> Result<()> {
    let video = |file: &Path| -> Result<()> {
        // A second in, past a fade from black; a shorter video gives its first frame.
        for at in ["1", "0"] {
            let _ = std::fs::remove_file(out);
            let done = crate::desktop::tool("ffmpeg")
                .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-ss", at, "-i"])
                .arg(file)
                .args(["-frames:v", "1"])
                .arg(out)
                .status()
                .context("cannot run ffmpeg")?;
            if done.success() && out.is_file() {
                return Ok(());
            }
        }
        anyhow::bail!("no frame of {}", file.display())
    };
    let picture = |file: &Path| -> Result<()> {
        image::open(file).with_context(|| format!("reading {}", file.display()))?.save_with_format(out, image::ImageFormat::Png)?;
        Ok(())
    };
    if wallpaper.is_file() {
        let still = wallpaper.extension().is_some_and(|e| ["png", "jpg", "jpeg"].iter().any(|p| e.eq_ignore_ascii_case(p)));
        return if still { picture(wallpaper) } else { video(wallpaper) };
    }
    let (folder, _) = crate::library::resolve_preset(wallpaper);
    let project = crate::library::read_project(&folder)?;
    let named = project["file"].as_str().and_then(|f| crate::library::inside(&folder, f));
    // Web pages are not drawn without a window: their preview stands for them.
    let preview = || crate::gui::find_preview(wallpaper).or_else(|| crate::gui::find_preview(&folder)).context("no preview picture");
    match crate::library::project_kind(&project).as_str() {
        "video" => video(&named.context("no video in this wallpaper")?),
        "image" => picture(&named.context("no picture in this wallpaper")?),
        "scene" => {
            // In a process of its own: a scene that brings down the graphics driver takes only it along.
            let done = Command::new(crate::desktop::executable())
                .args(["screenshot", "--time", "2", "--wallpaper"])
                .arg(wallpaper)
                .arg(out)
                .stdout(std::process::Stdio::null())
                .status();
            if done.is_ok_and(|s| s.success()) && out.is_file() {
                return Ok(());
            }
            picture(&preview()?)
        }
        _ => picture(&preview()?),
    }
}

// ── Following the wallpaper ──────────────────────────────────────────────────

/// The wallpaper of the first screen that shows one of ours.
fn current() -> Option<PathBuf> {
    let mut shown = crate::plasma::shown();
    shown.sort_by_key(|(screen, _)| screen.index);
    // The chosen one first; then what the plugin is told to show.
    shown.into_iter().filter_map(|(_, what)| what).find_map(|what| {
        let first = what.lines().find(|l| !l.is_empty())?;
        let path = PathBuf::from(first.strip_prefix("file://").unwrap_or(first));
        path.exists().then_some(path)
    })
}

/// Give the desktop the colour and the lock screen the picture of `wallpaper`, as far as that is turned on.
fn follow(wallpaper: &Path, accent: bool, lock: bool) -> Result<()> {
    let dir = data_dir()?.join("lockscreen");
    std::fs::create_dir_all(&dir)?;
    // A new name every time: Plasma keeps a picture it has read by its name.
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis();
    let out = dir.join(format!("{stamp}.png"));
    frame(wallpaper, &out)?;
    if accent {
        set_accent(accent_of(&image::open(&out)?.to_rgba8()))?;
    }
    if lock {
        set_lock(&out)?;
    }
    // Only the newest is kept.
    for old in std::fs::read_dir(&dir)?.flatten().map(|e| e.path()).filter(|p| *p != out) {
        let _ = std::fs::remove_file(old);
    }
    if !lock {
        let _ = std::fs::remove_file(&out);
    }
    Ok(())
}

/// In the tray: keep the accent colour and the lock screen at the wallpaper, and put them back when turned off.
pub fn watch() {
    let mut done = None;
    loop {
        std::thread::sleep(Duration::from_secs(5));
        let Ok(config) = Config::load(&Config::system_path()) else { continue };
        let (accent, lock) = (config.accent_from_wallpaper, config.lock_screen_from_wallpaper);
        if !accent || !lock {
            if let Err(e) = restore_unwanted() {
                log::warn!("what the desktop had before was not put back: {e:#}");
            }
        }
        if !accent && !lock {
            done = None;
            continue;
        }
        let Some(wallpaper) = current() else { continue };
        let now = Some((crate::showing::stamp(&wallpaper), wallpaper.clone(), accent, lock));
        if done == now {
            continue;
        }
        if let Err(e) = follow(&wallpaper, accent, lock) {
            log::warn!("the desktop does not follow {}: {e:#}", wallpaper.display());
        }
        // Not tried again every few seconds.
        done = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GLOBALS: &str = "[ColorEffects:Disabled]\nColor=1\n\n[Colors:View]\nDecorationFocus=61,174,233\n\n[General]\nColorScheme=BreezeLight\naccentColorFromWallpaper=true\n\n[KDE]\ncontrast=4\n";

    #[test]
    fn a_key_is_read_set_and_taken_out_again() {
        assert_eq!(get(GLOBALS, GENERAL, "ColorScheme").as_deref(), Some("BreezeLight"));
        assert_eq!(get(GLOBALS, GENERAL, "AccentColor"), None);
        let with = set(GLOBALS, GENERAL, "AccentColor", Some("1,2,3"));
        assert_eq!(get(&with, GENERAL, "AccentColor").as_deref(), Some("1,2,3"));
        assert!(with.contains("accentColorFromWallpaper=true\nAccentColor=1,2,3\n\n[KDE]"), "{with}");
        assert_eq!(set(&with, GENERAL, "AccentColor", None), GLOBALS);
        // A group made for a key goes with it; one with a name in brackets of several parts is found.
        let lock = set("[Daemon]\nTimeout=5\n", GREETER_IMAGE, "Image", Some("file:///a.png"));
        assert_eq!(lock, "[Daemon]\nTimeout=5\n\n[Greeter][Wallpaper][org.kde.image][General]\nImage=file:///a.png\n");
        assert_eq!(set(&lock, GREETER_IMAGE, "Image", None), "[Daemon]\nTimeout=5\n\n");
        assert_eq!(set("", GREETER, "WallpaperPlugin", Some("org.kde.image")), "[Greeter]\nWallpaperPlugin=org.kde.image\n");
    }

    #[test]
    fn the_colours_of_a_scheme_come_back_as_they_were() {
        let kept = colours_of(GLOBALS);
        assert!(kept.contains("[ColorEffects:Disabled]") && !kept.contains("[General]"), "{kept}");
        let tinted = GLOBALS.replace("61,174,233", "9,9,9") + "\n[Colors:Header]\nDecorationFocus=9,9,9\n";
        let back = with_colours(&tinted, &kept);
        assert!(!back.contains("9,9,9") && back.contains("61,174,233") && back.contains("contrast=4"), "{back}");
    }

    #[test]
    fn the_accent_is_the_strongest_hue_of_the_picture() {
        let picture = |f: &dyn Fn(u32) -> [u8; 3]| {
            image::RgbaImage::from_fn(96, 54, |x, _| {
                let [r, g, b] = f(x);
                image::Rgba([r, g, b, 255])
            })
        };
        // Mostly grey with some orange: the orange.
        let [r, g, b] = accent_of(&picture(&|x| if x < 20 { [220, 120, 20] } else { [60, 60, 60] }));
        assert!(r > 180 && g > 80 && g < 150 && b < 60, "{r} {g} {b}");
        // A dark blue is lifted until it can be seen.
        let [r, g, b] = accent_of(&picture(&|_| [5, 10, 60]));
        assert!(b >= 114 && b > 2 * r && b > 2 * g, "{r} {g} {b}");
        // A grey picture gives a grey, a black one too.
        let [r, g, b] = accent_of(&picture(&|_| [90, 90, 90]));
        assert!(r == g && g == b && r >= 114, "{r} {g} {b}");
        assert_eq!(accent_of(&picture(&|_| [0, 0, 0])), [115, 115, 115]);
    }
}
