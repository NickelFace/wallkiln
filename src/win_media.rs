// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! win_media.rs — what music or video plays on Windows, for web wallpapers and scenes.
//!
//! Wallpaper Engine tells pages what the system's media controls show:
//! title, artist, album art and its colours, playing or paused, and where in
//! the track it is. Windows gives the same through its media session manager
//! (the one behind the volume flyout). A thread asks it once a second.

use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What plays now. `version` changes with everything but the position.
#[derive(Clone, Default)]
pub struct Now {
    pub version: u64,
    enabled: bool,
    title: String,
    artist: String,
    subtitle: String,
    album_title: String,
    album_artist: String,
    /// 0 stopped, 1 playing, 2 paused, as `wallpaperMediaIntegration` says.
    state: u8,
    position: f64,
    duration: f64,
    thumbnail: Option<Thumbnail>,
}

#[derive(Clone, PartialEq)]
struct Thumbnail {
    url: String,
    colors: [String; 5],
    /// The picture's file, for scenes.
    bytes: Arc<Vec<u8>>,
}

impl Now {
    /// Everything, for a page that has not had it yet: the argument of
    /// `window.wallkilnMedia`, one entry per kind of listener.
    pub fn full(&self) -> Value {
        let thumbnail = match &self.thumbnail {
            Some(t) => json!({
                "thumbnail": t.url, "primaryColor": t.colors[0], "secondaryColor": t.colors[1],
                "tertiaryColor": t.colors[2], "textColor": t.colors[3], "highContrastColor": t.colors[4],
            }),
            None => json!({
                "thumbnail": "", "primaryColor": "#000000", "secondaryColor": "#000000",
                "tertiaryColor": "#000000", "textColor": "#ffffff", "highContrastColor": "#ffffff",
            }),
        };
        json!({
            "MediaStatus": { "enabled": self.enabled },
            "MediaProperties": {
                "title": self.title, "artist": self.artist, "subTitle": self.subtitle,
                "albumTitle": self.album_title, "albumArtist": self.album_artist,
                "genres": "", "contentType": "music",
            },
            "MediaThumbnail": thumbnail,
            "MediaPlayback": { "state": self.state },
            "MediaTimeline": self.timeline_value(),
        })
    }

    /// Only where the track is, sent every second.
    pub fn timeline(&self) -> Value {
        json!({ "MediaTimeline": self.timeline_value() })
    }

    fn timeline_value(&self) -> Value {
        json!({ "position": self.position, "duration": self.duration })
    }
}

/// Asks Windows what plays, until dropped.
pub struct Media {
    now: Arc<Mutex<Now>>,
    stop: Arc<AtomicBool>,
}

impl Media {
    pub fn start() -> Self {
        let now = Arc::new(Mutex::new(Now::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, stopped) = (now.clone(), stop.clone());
        std::thread::spawn(move || follow(&shared, &stopped));
        Media { now, stop }
    }

    pub fn now(&self) -> Now {
        self.now.lock().map(|n| n.clone()).unwrap_or_default()
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// News of the player: events for the scripts of a scene, and the cover when
/// it changed (`Some(None)`: the new track has none).
#[derive(Default)]
pub struct News {
    pub events: Vec<(&'static str, Value)>,
    pub cover: Option<Option<image::RgbaImage>>,
}

/// Watch what plays from a thread of its own, for a scene.
pub fn watch() -> std::sync::mpsc::Receiver<News> {
    let (to, from) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let media = Media::start();
        let mut last = None;
        loop {
            std::thread::sleep(Duration::from_millis(700));
            let now = media.now();
            let news = compare(last.as_ref(), &now);
            last = Some(now);
            if !news.events.is_empty() && to.send(news).is_err() {
                return;
            }
        }
    });
    from
}

/// The events that tell `now` to who knows `last`.
fn compare(last: Option<&Now>, now: &Now) -> News {
    /// Covers are shown small; a larger one is made this size.
    const COVER: u32 = 512;
    let mut news = News::default();
    let first = last.is_none();
    let nothing = Now::default();
    let old = last.unwrap_or(&nothing);
    if first {
        news.events.push(("mediaStatusChanged", json!({"enabled": true})));
    }
    let full = now.full();
    let new_track = first || old.full()["MediaProperties"] != full["MediaProperties"];
    if new_track {
        news.events.push(("mediaPropertiesChanged", full["MediaProperties"].clone()));
    }
    if first || old.thumbnail != now.thumbnail {
        let cover = now.thumbnail.as_ref().and_then(|t| image::load_from_memory(&t.bytes).ok());
        let cover = cover.map(|c| if c.width().max(c.height()) > COVER { c.thumbnail(COVER, COVER).to_rgba8() } else { c.to_rgba8() });
        let mut event = json!({"hasThumbnail": cover.is_some()});
        if let Some(t) = &now.thumbnail {
            let names = ["primaryColor", "secondaryColor", "tertiaryColor", "textColor", "highContrastColor"];
            for (name, color) in names.iter().zip(&t.colors) {
                let part = |i: usize| color.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(0) as f32 / 255.0;
                event[*name] = json!({"__vec": [part(1), part(3), part(5)]});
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
    let jumped = (now.position - old.position).abs() > 2.5;
    if now.duration > 0.0 && (new_track || new_state || jumped || old.duration != now.duration) {
        news.events.push(("mediaTimelineChanged", now.timeline_value()));
    }
    news
}

/// Tell the player to do something: `PlayPause`, `Next` or `Previous`.
pub fn control(what: &str) -> anyhow::Result<()> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;
    let Ok(session) = Manager::RequestAsync()?.get()?.GetCurrentSession() else { return Ok(()) };
    match what {
        "Next" => session.TrySkipNextAsync()?.get()?,
        "Previous" => session.TrySkipPreviousAsync()?.get()?,
        _ => session.TryTogglePlayPauseAsync()?.get()?,
    };
    Ok(())
}

fn follow(shared: &Mutex<Now>, stop: &AtomicBool) {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;
    // SAFETY: COM for this thread only.
    let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
    let manager = match Manager::RequestAsync().and_then(|a| a.get()) {
        Ok(m) => m,
        Err(e) => {
            log::warn!("no media information from Windows: {e}");
            return;
        }
    };
    let mut last = Now::default();
    let mut art_of = String::new();
    while !stop.load(Ordering::Relaxed) {
        let mut next = read(&manager, &mut art_of, &last).unwrap_or_default();
        let changed =
            (next.enabled, &next.title, &next.artist, &next.subtitle, &next.album_title, &next.album_artist, next.state, &next.thumbnail)
                != (
                    last.enabled,
                    &last.title,
                    &last.artist,
                    &last.subtitle,
                    &last.album_title,
                    &last.album_artist,
                    last.state,
                    &last.thumbnail,
                );
        next.version = last.version + changed as u64;
        if let Ok(mut n) = shared.lock() {
            *n = next.clone();
        }
        last = next;
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn read(
    manager: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager,
    art_of: &mut String,
    last: &Now,
) -> windows::core::Result<Now> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
    let Ok(session) = manager.GetCurrentSession() else { return Ok(Now::default()) };
    let properties = session.TryGetMediaPropertiesAsync()?.get()?;
    let status = session.GetPlaybackInfo()?.PlaybackStatus()?;
    let state = match status {
        Status::Playing => 1,
        Status::Paused => 2,
        _ => 0,
    };
    let timeline = session.GetTimelineProperties()?;
    let seconds = |t: windows::Foundation::TimeSpan| t.Duration as f64 / 10_000_000.0;
    let start = seconds(timeline.StartTime()?);
    let mut position = seconds(timeline.Position()?) - start;
    let duration = (seconds(timeline.EndTime()?) - start).max(0.0);
    // Players tell the position only now and then: it moves on in between.
    if state == 1 {
        let updated = timeline.LastUpdatedTime()?.UniversalTime;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as i64 / 100 + 116_444_736_000_000_000);
        if updated > 0 && now > updated {
            position += (now - updated) as f64 / 10_000_000.0;
        }
    }
    if duration > 0.0 {
        position = position.clamp(0.0, duration);
    }
    let title = properties.Title()?.to_string();
    let artist = properties.Artist()?.to_string();
    let album_title = properties.AlbumTitle()?.to_string();
    // The picture is read again only for another track.
    let key = format!("{title}\u{1}{artist}\u{1}{album_title}");
    let thumbnail = if key == *art_of && last.thumbnail.is_some() {
        last.thumbnail.clone()
    } else {
        let art = properties.Thumbnail().ok().and_then(|r| thumbnail(&r).ok());
        if art.is_some() {
            *art_of = key;
        }
        art
    };
    Ok(Now {
        version: 0,
        enabled: true,
        title,
        artist,
        subtitle: properties.Subtitle()?.to_string(),
        album_title,
        album_artist: properties.AlbumArtist()?.to_string(),
        state,
        position,
        duration,
        thumbnail,
    })
}

/// The album art as a `data:` URL, with colours taken from it.
fn thumbnail(reference: &windows::Storage::Streams::IRandomAccessStreamReference) -> windows::core::Result<Thumbnail> {
    use windows::Storage::Streams::DataReader;
    let stream = reference.OpenReadAsync()?.get()?;
    let size = stream.Size()? as u32;
    if size == 0 || size > 8 << 20 {
        return Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL));
    }
    let mime = stream.ContentType()?.to_string();
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size)?.get()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(Thumbnail { url: format!("data:{};base64,{}", picture_type(&mime), base64(&bytes)), colors: colors(&bytes), bytes: Arc::new(bytes) })
}

/// The type of a picture for a `data:` URL. Windows may name several, "image/jpeg,image/jpe,image/jpg", and a comma
/// ends the type there.
fn picture_type(named: &str) -> &str {
    let first = named.split([',', ';']).next().unwrap_or_default().trim();
    if first.starts_with("image/") {
        first
    } else {
        "image/png"
    }
}

/// Main colour, a darker and a lighter one, and text colours that read on it.
fn colors(bytes: &[u8]) -> [String; 5] {
    let hex = |c: [f32; 3]| format!("#{:02x}{:02x}{:02x}", c[0] as u8, c[1] as u8, c[2] as u8);
    let average = image::load_from_memory(bytes).ok().map(|i| {
        let small = i.thumbnail(32, 32).to_rgb8();
        let mut sum = [0f32; 3];
        for p in small.pixels() {
            for k in 0..3 {
                sum[k] += p[k] as f32;
            }
        }
        let n = (small.width() * small.height()).max(1) as f32;
        sum.map(|s| s / n)
    });
    let main = average.unwrap_or([0.0; 3]);
    let darker = main.map(|c| c * 0.6);
    let lighter = main.map(|c| c + (255.0 - c) * 0.4);
    let luminance = 0.2126 * main[0] + 0.7152 * main[1] + 0.0722 * main[2];
    let text = if luminance > 140.0 { [0.0; 3] } else { [255.0; 3] };
    [hex(main), hex(darker), hex(lighter), hex(text), hex(text)]
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn a_cover_has_one_type() {
        assert_eq!(picture_type("image/jpeg,image/jpe,image/jpg"), "image/jpeg");
        assert_eq!(picture_type("image/png"), "image/png");
        assert_eq!(picture_type(""), "image/png");
        assert_eq!(picture_type("application/octet-stream"), "image/png");
    }

    #[test]
    fn scenes_hear_only_what_changed() {
        let names = |news: &News| news.events.iter().map(|e| e.0).collect::<Vec<_>>();
        let mut now = Now { enabled: true, title: "a".into(), state: 1, duration: 100.0, ..Now::default() };
        assert_eq!(compare(None, &now).events.len(), 5);
        let old = now.clone();
        now.position = 1.0;
        assert!(compare(Some(&old), &now).events.is_empty());
        now.state = 2;
        assert_eq!(names(&compare(Some(&old), &now)), ["mediaPlaybackChanged", "mediaTimelineChanged"]);
    }

    #[test]
    fn nothing_playing_says_so() {
        let v = Now::default().full();
        assert_eq!(v["MediaStatus"]["enabled"], false);
        assert_eq!(v["MediaPlayback"]["state"], 0);
        assert!(v["MediaTimeline"]["position"].is_number());
    }
}
