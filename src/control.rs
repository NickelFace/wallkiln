// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! control.rs — the commands that ask and steer from outside, for scripts and
//! keyboard shortcuts: `property`, `current` and `stop`.

use crate::gui::properties::Panel;
use crate::mcp::Listed;
use crate::place;
use anyhow::{Context, Result};
use clap::Subcommand;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Subcommand, Debug)]
pub enum Property {
    /// Print one setting of a wallpaper, or all of them as JSON.
    Get {
        /// Wallpaper folder, or the name or title of one in the library
        wallpaper: String,
        /// Name of the setting (default: all)
        key: Option<String>,
    },
    /// Change a setting; a wallpaper on the desktop takes it at once.
    Set {
        /// Wallpaper folder, or the name or title of one in the library
        wallpaper: String,
        /// Name of the setting, as `get` prints it
        key: String,
        /// true or false, a number, a colour (#ff8800), a choice, a text or the path of a file
        #[arg(allow_hyphen_values = true)]
        value: String,
    },
}

pub fn property(action: Property) -> Result<()> {
    match action {
        Property::Get { wallpaper, key } => {
            let panel = panel(&folder_of(&wallpaper)?)?;
            let Some(key) = key else {
                println!("{}", serde_json::to_string_pretty(&panel.describe())?);
                return Ok(());
            };
            match panel.value(&key) {
                Some(Value::String(text)) => println!("{text}"),
                Some(other) => println!("{other}"),
                None => anyhow::bail!("there is no setting \"{key}\": `wallkiln property get` without a name lists them"),
            }
        }
        Property::Set { wallpaper, key, value } => {
            let folder = folder_of(&wallpaper)?;
            let mut panel = panel(&folder)?;
            match panel.kind_of(&key) {
                Some("directory") => {
                    let chosen = if value.is_empty() { String::new() } else { whole_path(&value, true)? };
                    panel.set_folder(&key, chosen)?;
                }
                kind => {
                    let value = read_value(kind, &value);
                    panel.set(&key, &value, |file| whole_path(file, false))?;
                }
            }
            show_again(&folder, panel.is_scene())?;
        }
    }
    Ok(())
}

fn panel(folder: &Path) -> Result<Panel> {
    Panel::load(folder).with_context(|| format!("{} has no settings", folder.display()))
}

/// The text of a command line as the value a setting of this kind holds.
fn read_value(kind: Option<&str>, text: &str) -> Value {
    match kind {
        Some("bool") => match text.to_ascii_lowercase().as_str() {
            "true" | "on" | "yes" | "1" => true.into(),
            "false" | "off" | "no" | "0" => false.into(),
            _ => text.into(),
        },
        Some("slider") => serde_json::from_str::<Value>(text).ok().filter(Value::is_number).unwrap_or_else(|| text.into()),
        _ => text.into(),
    }
}

/// The path from the root of a file (or folder) that is there.
fn whole_path(path: &str, folder: bool) -> Result<String> {
    let whole = std::path::absolute(path).with_context(|| format!("bad path {path}"))?;
    let there = if folder { whole.is_dir() } else { whole.is_file() };
    anyhow::ensure!(there, "there is no {} {}", if folder { "folder" } else { "file" }, whole.display());
    Ok(whole.to_string_lossy().into_owned())
}

/// A wallpaper named by its folder, or by its name or title in the library.
fn folder_of(wanted: &str) -> Result<PathBuf> {
    let path = Path::new(wanted);
    if path.join("project.json").is_file() {
        return Ok(std::path::absolute(path)?);
    }
    Ok(crate::mcp::pick(crate::gui::listed(), wanted)
        .with_context(|| format!("\"{wanted}\" is neither a wallpaper folder nor the name of one wallpaper in the library"))?
        .folder)
}

/// Let the screens that show a wallpaper see its new values.
fn show_again(folder: &Path, is_scene: bool) -> Result<()> {
    let now = shown();
    let on: Vec<&Spot> = now.iter().filter(|s| s.wallpaper.as_deref().is_some_and(|w| same(w, folder))).collect();
    if on.is_empty() {
        return Ok(());
    }
    if !is_scene {
        let kind = crate::library::read_project(&crate::library::resolve_preset(folder).0).map(|p| crate::library::project_kind(&p));
        if kind.is_ok_and(|k| k == "web") {
            crate::plasma::set_web_properties(folder, &crate::web::properties(folder)?)?;
        }
        return Ok(());
    }
    #[cfg(windows)]
    {
        if crate::plasma::try_live(folder)? == crate::win::Tried::UntilRendered {
            wallkiln(&["refresh".as_ref(), folder.as_os_str()])?;
        }
    }
    #[cfg(not(windows))]
    {
        // A scene is rendered anew: by `run`, as when it was chosen.
        crate::gui::send_socket_cmd("stop");
        if on.len() == now.len() && crate::plasma::spanned_now() {
            run(folder, None, true)?;
        } else {
            for spot in on {
                run(folder, Some(spot.place()), false)?;
            }
        }
    }
    Ok(())
}

/// This program again, with other arguments.
fn wallkiln(arguments: &[&std::ffi::OsStr]) -> Result<()> {
    let status = std::process::Command::new(crate::desktop::executable()).args(arguments).status().context("starting wallkiln")?;
    anyhow::ensure!(status.success(), "the wallpaper could not be shown");
    Ok(())
}

fn run(wallpaper: &Path, at: Option<u32>, span: bool) -> Result<()> {
    let mut arguments: Vec<std::ffi::OsString> = vec!["run".into(), wallpaper.into()];
    arguments.extend(at.map(place::arguments).unwrap_or_default().into_iter().map(Into::into));
    arguments.extend(span.then(|| "--span".into()));
    wallkiln(&arguments.iter().map(|a| a.as_os_str()).collect::<Vec<_>>())
}

/// A screen, or a part of a divided one, and what WallKiln shows there.
#[derive(Serialize)]
struct Spot {
    /// From 0, as `--screen` counts.
    screen: u32,
    /// From 1, on a divided screen.
    #[serde(skip_serializing_if = "Option::is_none")]
    part: Option<u32>,
    /// `None`: nothing of WallKiln.
    wallpaper: Option<PathBuf>,
}

impl Spot {
    fn place(&self) -> u32 {
        place::of(self.screen, self.part.unwrap_or(0))
    }
}

/// What every screen shows now.
fn shown() -> Vec<Spot> {
    let listed = crate::gui::listed();
    let own = dirs::data_dir().map(|d| d.join("wallkiln"));
    crate::plasma::shown()
        .into_iter()
        .map(|(screen, what)| Spot {
            screen: place::screen(screen.index),
            part: place::part(screen.index),
            wallpaper: what.as_deref().and_then(|what| chosen(what, &listed, own.as_deref())),
        })
        .collect()
}

/// The wallpaper among the paths of what a screen shows (`plasma::shown`): what
/// the user chose comes first; else the one of the library it belongs to.
fn chosen(what: &str, listed: &[Listed], own: Option<&Path>) -> Option<PathBuf> {
    let first = what.lines().next().unwrap_or_default();
    let first = Path::new(first.strip_prefix("file://").unwrap_or(first));
    // WallKiln's own copies of pages and pictures are not what was chosen.
    let copy = own.is_some_and(|own| first.starts_with(own) && !first.starts_with(own.join("library")));
    if !copy && (first.join("project.json").is_file() || (first.is_file() && is_video(first))) {
        return Some(first.to_path_buf());
    }
    listed.iter().find(|l| l.is_shown_by(what)).map(|l| l.folder.clone())
}

fn is_video(file: &Path) -> bool {
    file.extension().is_some_and(|e| ["mp4", "webm", "mkv", "avi"].iter().any(|v| e.eq_ignore_ascii_case(v)))
}

fn same(a: &Path, b: &Path) -> bool {
    let whole = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    whole(a) == whole(b)
}

pub fn current(json: bool) -> Result<()> {
    let spots = shown();
    if json {
        let spanned = crate::plasma::spanned_now();
        println!("{}", serde_json::to_string_pretty(&json!({"span": spanned, "screens": spots}))?);
        return Ok(());
    }
    if spots.is_empty() {
        println!("no screens: is the desktop running?");
    }
    for spot in spots {
        let part = spot.part.map(|p| format!(", part {p}")).unwrap_or_default();
        let what = spot.wallpaper.map_or_else(|| "nothing of WallKiln".to_owned(), |w| w.display().to_string());
        println!("screen {}{part}: {what}", spot.screen);
    }
    Ok(())
}

pub fn stop(screen: Option<u32>) -> Result<()> {
    // What is still being rendered would appear after all.
    crate::gui::send_socket_cmd("stop");
    if crate::plasma::restore_previous(screen)? {
        println!("stopped: the wallpaper from before WallKiln is back");
    } else {
        println!("stopped; there is no earlier wallpaper to put back");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_line_value_is_read_by_the_kind_of_the_setting() {
        assert_eq!(read_value(Some("bool"), "Off"), json!(false));
        assert_eq!(read_value(Some("bool"), "maybe"), json!("maybe"));
        assert_eq!(read_value(Some("slider"), "0.5"), json!(0.5));
        assert_eq!(read_value(Some("slider"), "-3"), json!(-3));
        assert_eq!(read_value(Some("slider"), "true"), json!("true"));
        assert_eq!(read_value(Some("combo"), "2"), json!("2"));
        assert_eq!(read_value(None, "x"), json!("x"));
    }

    #[test]
    fn the_wallpaper_of_a_screen_is_the_one_chosen() {
        let root = std::env::temp_dir().join(format!("wallkiln-current-{}", std::process::id()));
        let own = root.join("wallkiln");
        let (wall, copy) = (own.join("library/Rain"), own.join("web/Rain"));
        for folder in [&wall, &copy] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("project.json"), "{}").unwrap();
        }
        let listed = [Listed { folder: wall.clone(), id: "Rain".into(), title: "Rain".into() }];
        let of = |what: String| chosen(&what, &listed, Some(&own));
        assert_eq!(of(format!("{}\n\n", wall.display())), Some(wall.clone()));
        // Without a note of the choice, the copy of a page names its wallpaper.
        assert_eq!(of(format!("\nfile://{}/index.html\n", copy.display())), Some(wall.clone()));
        assert_eq!(of(copy.display().to_string()), Some(wall.clone()));
        assert_eq!(of("\nfile:///nowhere/x.mp4".into()), None);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
