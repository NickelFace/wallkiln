// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! media.rs — what the media player is playing, for scenes that show it.
//!
//! Players tell it over D-Bus (MPRIS). A cover is a file, or, unless the
//! settings say otherwise, a picture fetched over https from the address the
//! player names; that one is kept in the cache.

use image::RgbaImage;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::OwnedValue;

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PATH: &str = "/org/mpris/MediaPlayer2";
const EVERY: Duration = Duration::from_millis(700);
/// Covers are shown small; a larger one is made this size.
const COVER: u32 = 512;
/// A cover from the network is no larger than this, in bytes and on each side.
const MOST_BYTES: u64 = 5 << 20;
const MOST_SIDE: u32 = 4096;
/// Covers kept in the cache.
const KEPT: usize = 64;

#[derive(Clone, Debug, Default, PartialEq)]
struct Now {
    /// As Wallpaper Engine counts them: 0 stopped, 1 playing, 2 paused.
    state: u8,
    title: String,
    artist: String,
    album: String,
    album_artist: String,
    art: String,
    duration: f64,
    position: f64,
}

/// News of the player: events for the scripts, and the cover when it changed
/// (`Some(None)`: the new track has none).
#[derive(Default)]
pub struct News {
    pub events: Vec<(&'static str, Value)>,
    pub cover: Option<Option<RgbaImage>>,
}

/// Watch the media players from a thread of its own.
pub fn watch() -> Receiver<News> {
    let (to, from) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Err(e) = follow(&to) {
            log::warn!("media players cannot be watched: {e:#}");
        }
    });
    from
}

fn follow(to: &Sender<News>) -> anyhow::Result<()> {
    let bus = Connection::session()?;
    let mut last: Option<(Now, Instant)> = None;
    loop {
        let now = playing(&bus).unwrap_or_default();
        let news = compare(last.as_ref().map(|(n, at)| (n, at.elapsed().as_secs_f64())), &now);
        last = Some((now, Instant::now()));
        if (!news.events.is_empty() || news.cover.is_some()) && to.send(news).is_err() {
            return Ok(());
        }
        std::thread::sleep(EVERY);
    }
}

/// The events that tell `now` from what was known `elapsed` seconds ago.
fn compare(last: Option<(&Now, f64)>, now: &Now) -> News {
    let mut news = News::default();
    let first = last.is_none();
    let nothing = Now::default();
    let (old, elapsed) = last.unwrap_or((&nothing, 0.0));
    if first {
        news.events.push(("mediaStatusChanged", json!({"enabled": true})));
    }
    let track = |n: &Now| (n.title.clone(), n.artist.clone(), n.album.clone());
    let new_track = first || track(old) != track(now);
    if new_track {
        news.events.push((
            "mediaPropertiesChanged",
            json!({"title": now.title, "artist": now.artist, "albumTitle": now.album, "albumArtist": now.album_artist,
                "subTitle": "", "genres": "", "contentType": "music"}),
        ));
    }
    if first || old.art != now.art {
        let cover = cover(&now.art);
        let mut event = json!({"hasThumbnail": cover.is_some()});
        if let Some(c) = &cover {
            let [main, second, third] = colors(c);
            let light = 0.299 * main[0] + 0.587 * main[1] + 0.114 * main[2] > 0.5;
            let text = [if light { 0.0 } else { 1.0 }; 3];
            for (name, c) in [
                ("primaryColor", main),
                ("secondaryColor", second),
                ("tertiaryColor", third),
                ("textColor", text),
                ("highContrastColor", text),
            ] {
                event[name] = json!({"__vec": c});
            }
        }
        news.events.push(("mediaThumbnailChanged", event));
        news.cover = Some(cover);
    }
    let new_state = first || old.state != now.state;
    if new_state {
        news.events.push(("mediaPlaybackChanged", json!({"state": now.state})));
    }
    // Scripts count the seconds themselves; they need to know of jumps.
    let expected = old.position + if old.state == 1 { elapsed } else { 0.0 };
    let jumped = (now.position - expected).abs() > 1.5;
    if now.duration > 0.0 && (new_track || new_state || jumped || old.duration != now.duration) {
        news.events.push(("mediaTimelineChanged", json!({"position": now.position, "duration": now.duration})));
    }
    news
}

/// The player that plays, or else one that could.
fn playing(bus: &Connection) -> Option<Now> {
    let names: Vec<String> =
        Proxy::new(bus, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus").ok()?.call("ListNames", &()).ok()?;
    let mut best: Option<Now> = None;
    // playerctld repeats what another player says.
    for name in names.iter().filter(|n| n.starts_with(PREFIX) && !n.ends_with(".playerctld")) {
        let Some(now) = ask(bus, name) else { continue };
        let rank = |n: &Now| match n.state {
            1 => 2,
            2 => 1,
            _ => 0,
        };
        if best.as_ref().is_none_or(|b| rank(&now) > rank(b)) {
            best = Some(now);
        }
    }
    best
}

fn ask(bus: &Connection, name: &str) -> Option<Now> {
    let properties = Proxy::new(bus, name, PATH, "org.freedesktop.DBus.Properties").ok()?;
    let all: HashMap<String, OwnedValue> = properties.call("GetAll", &(PLAYER,)).ok()?;
    let text = |v: Option<&OwnedValue>| v.and_then(|v| <&str>::try_from(v).ok().map(str::to_owned)).unwrap_or_default();
    let seconds = |v: Option<&OwnedValue>| {
        v.and_then(|v| i64::try_from(v).ok().or_else(|| u64::try_from(v).ok().map(|n| n as i64))).unwrap_or(0) as f64 / 1e6
    };
    let meta: HashMap<String, OwnedValue> =
        all.get("Metadata").and_then(|m| m.try_clone().ok()).and_then(|m| m.try_into().ok()).unwrap_or_default();
    let names = |key: &str| {
        let list: Option<Vec<String>> = meta.get(key).and_then(|v| v.try_clone().ok()).and_then(|v| v.try_into().ok());
        list.unwrap_or_default().join(", ")
    };
    Some(Now {
        state: match text(all.get("PlaybackStatus")).as_str() {
            "Playing" => 1,
            "Paused" => 2,
            _ => 0,
        },
        title: text(meta.get("xesam:title")),
        artist: names("xesam:artist"),
        album: text(meta.get("xesam:album")),
        album_artist: names("xesam:albumArtist"),
        art: text(meta.get("mpris:artUrl")),
        duration: seconds(meta.get("mpris:length")),
        position: seconds(all.get("Position")),
    })
}

/// The picture at `address`: a file of this computer, or from the network.
fn cover(address: &str) -> Option<RgbaImage> {
    if address.starts_with("https://") {
        let config = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
        let cache = dirs::cache_dir()?.join("wallkiln").join("covers");
        return config.covers_online.then(|| fetched(address, &cache, download))?;
    }
    picture(&std::fs::read(unescape(address.strip_prefix("file://")?)).ok()?)
}

/// The cover at `address` from the cache, or else as `get` brings it.
fn fetched(address: &str, cache: &Path, get: impl Fn(&str) -> Option<Vec<u8>>) -> Option<RgbaImage> {
    use sha2::Digest;
    let name: String = sha2::Sha256::digest(address.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let kept = cache.join(name);
    if let Some(found) = std::fs::read(&kept).ok().and_then(|d| picture(&d)) {
        return Some(found);
    }
    let data = get(address)?;
    // Only what is a picture is kept.
    let found = picture(&data)?;
    if std::fs::create_dir_all(cache).and_then(|()| std::fs::write(&kept, &data)).is_ok() {
        forget_old(cache);
    }
    Some(found)
}

/// Keep the newest covers of the cache only.
fn forget_old(cache: &Path) {
    let mut all: Vec<_> = std::fs::read_dir(cache)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    all.sort_by(|a, b| b.cmp(a));
    for (_, path) in all.into_iter().skip(KEPT) {
        let _ = std::fs::remove_file(path);
    }
}

/// Get a picture over https with curl: nothing but https, also after a
/// redirect, with no settings of the user, and not for long.
fn download(address: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut child = Command::new("curl")
        .args(["--disable", "--silent", "--fail", "--globoff", "--proto", "=https", "--proto-redir", "=https"])
        .args(["--location", "--max-redirs", "3", "--connect-timeout", "3", "--max-time", "6", "--user-agent", "WallKiln"])
        .args(["--max-filesize", &MOST_BYTES.to_string(), "--output", "-", "--", address])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| log::debug!("no cover: curl: {e}"))
        .ok()?;
    let mut data = Vec::new();
    // A server need not say how long its answer is.
    let read = child.stdout.take()?.take(MOST_BYTES + 1).read_to_end(&mut data);
    let short = data.len() as u64 <= MOST_BYTES;
    if !short {
        let _ = child.kill();
    }
    let done = child.wait().ok()?.success();
    (read.is_ok() && short && done).then_some(data)
}

/// A png, jpeg or gif of a sensible size, no larger than covers are shown.
fn picture(data: &[u8]) -> Option<RgbaImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(MOST_SIDE), Some(MOST_SIDE));
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    Some(if picture.width().max(picture.height()) > COVER { picture.thumbnail(COVER, COVER).to_rgba8() } else { picture.to_rgba8() })
}

/// `%20` and the like in a file address.
pub(crate) fn unescape(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%').then(|| path.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The three colours a cover has most of, coarsely counted.
fn colors(picture: &RgbaImage) -> [[f32; 3]; 3] {
    let mut count: HashMap<[u8; 3], (u32, [u32; 3])> = HashMap::new();
    for p in picture.pixels().step_by(7) {
        let entry = count.entry([p[0] >> 5, p[1] >> 5, p[2] >> 5]).or_default();
        entry.0 += 1;
        for i in 0..3 {
            entry.1[i] += p[i] as u32;
        }
    }
    let mut list: Vec<(u32, [u32; 3])> = count.into_values().collect();
    list.sort_by(|a, b| b.cmp(a));
    let color = |i: usize| {
        let (n, sum) = list.get(i).or(list.first()).copied().unwrap_or((1, [0; 3]));
        sum.map(|s| s as f32 / n.max(1) as f32 / 255.0)
    };
    [color(0), color(1), color(2)]
}

/// Write the news on the standard output for a web wallpaper, a line of JSON
/// each, until the process that started this is gone.
pub fn tell() -> anyhow::Result<()> {
    use std::io::Write;
    let parent = std::os::unix::process::parent_id();
    let news = watch();
    while std::os::unix::process::parent_id() == parent {
        let Ok(news) = news.recv_timeout(Duration::from_secs(1)) else { continue };
        let mut out = std::io::stdout().lock();
        for (name, value) in news.events {
            let value = for_page(value, news.cover.as_ref().and_then(Option::as_ref));
            writeln!(out, "{}", json!({"event": name, "value": value}))?;
        }
        out.flush()?;
    }
    Ok(())
}

/// An event as pages get it: colours as CSS, the cover as an address.
fn for_page(mut value: Value, cover: Option<&RgbaImage>) -> Value {
    for (_, v) in value.as_object_mut().into_iter().flatten() {
        if let Some(c) = v["__vec"].as_array() {
            let c: Vec<u8> = c.iter().map(|c| (c.as_f64().unwrap_or(0.0) * 255.0).round() as u8).collect();
            *v = c.iter().fold("#".to_owned(), |s, c| s + &format!("{c:02x}")).into();
        }
    }
    if value.get("hasThumbnail").is_some() {
        let mut png = std::io::Cursor::new(Vec::new());
        let written = cover.is_some_and(|c| c.write_to(&mut png, image::ImageFormat::Png).is_ok());
        value["thumbnail"] = if written { format!("data:image/png;base64,{}", base64(png.get_ref())) } else { String::new() }.into();
    }
    value
}

fn base64(data: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = u32::from_be_bytes([0, c[0], c.get(1).copied().unwrap_or(0), c.get(2).copied().unwrap_or(0)]);
        for i in 0..4 {
            out.push(if i <= c.len() { LETTERS[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

/// Tell the player to do something: `PlayPause`, `Next` or `Previous`.
pub fn control(what: &str) -> anyhow::Result<()> {
    let bus = Connection::session()?;
    let names: Vec<String> =
        Proxy::new(&bus, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus")?.call("ListNames", &())?;
    let players = names.iter().filter(|n| n.starts_with(PREFIX) && !n.ends_with(".playerctld"));
    let Some(name) = players.max_by_key(|n| ask(&bus, n).map_or(0, |p| [1, 3, 2][p.state as usize])) else { return Ok(()) };
    Proxy::new(&bus, name.as_str(), PATH, PLAYER)?.call_method(what, &())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(news: &News) -> Vec<&'static str> {
        news.events.iter().map(|e| e.0).collect()
    }

    #[test]
    fn only_what_changed_is_told() {
        let song = Now { state: 1, title: "a".into(), duration: 100.0, position: 10.0, ..Now::default() };
        let first = compare(None, &song);
        assert_eq!(
            names(&first),
            ["mediaStatusChanged", "mediaPropertiesChanged", "mediaThumbnailChanged", "mediaPlaybackChanged", "mediaTimelineChanged"]
        );
        let later = Now { position: 11.0, ..song.clone() };
        assert!(names(&compare(Some((&song, 1.0)), &later)).is_empty());
        let moved = Now { position: 60.0, ..song.clone() };
        assert_eq!(names(&compare(Some((&song, 1.0)), &moved)), ["mediaTimelineChanged"]);
        let paused = Now { state: 2, position: 11.0, ..song.clone() };
        assert_eq!(names(&compare(Some((&song, 1.0)), &paused)), ["mediaPlaybackChanged", "mediaTimelineChanged"]);
        let next = Now { title: "b".into(), position: 0.0, ..song.clone() };
        assert_eq!(names(&compare(Some((&song, 1.0)), &next)), ["mediaPropertiesChanged", "mediaTimelineChanged"]);
    }

    #[test]
    fn pages_get_colours_and_covers_as_text() {
        assert_eq!([&b"M"[..], b"Ma", b"Man", b""].map(base64), ["TQ==", "TWE=", "TWFu", ""]);
        let red = RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]));
        let event = for_page(json!({"hasThumbnail": true, "primaryColor": {"__vec": [1.0, 0.0, 0.2]}}), Some(&red));
        assert_eq!(event["primaryColor"], "#ff0033");
        assert!(event["thumbnail"].as_str().unwrap().starts_with("data:image/png;base64,iVBORw0KGgo"));
        assert_eq!(for_page(json!({"hasThumbnail": false}), None)["thumbnail"], "");
    }

    #[test]
    fn a_cover_of_the_network_is_fetched_once_and_must_be_a_picture() {
        let cache = std::env::temp_dir().join(format!("wallkiln-covers-{}", std::process::id()));
        let mut png = std::io::Cursor::new(Vec::new());
        RgbaImage::from_pixel(1000, 500, image::Rgba([0, 255, 0, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        let c = fetched("https://example.com/a", &cache, |_| Some(png.clone())).unwrap();
        assert_eq!((c.width(), c.height()), (512, 256));
        // The second time from the cache.
        assert!(fetched("https://example.com/a", &cache, |_| None).is_some());
        assert!(fetched("https://example.com/b", &cache, |_| Some(b"<html>".to_vec())).is_none());
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
        std::fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn covers_come_only_from_files_and_https() {
        assert!(cover("http://example.com/a.png").is_none());
        assert!(cover("data:image/png;base64,AAAA").is_none());
        let file = std::env::temp_dir().join(format!("wallkiln cover {}.png", std::process::id()));
        RgbaImage::from_pixel(20, 10, image::Rgba([255, 0, 0, 255])).save(&file).unwrap();
        let c = cover(&format!("file://{}", file.display()).replace(' ', "%20")).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!((c.width(), c.height()), (20, 10));
        assert_eq!(colors(&c)[0], [1.0, 0.0, 0.0]);
    }
}
