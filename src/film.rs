// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! film.rs — videos used as textures of a scene.
//!
//! Such a texture is an MP4 file inside a `.tex` file, which may itself lie in a
//! `scene.pkg`. ffmpeg reads it where it is, so nothing is unpacked, and hands over
//! one picture after the other. Each picture goes into the same texture of the
//! graphics card: a layer, an effect, a particle or a model that has the texture
//! shows the video without knowing of it. There is no sound.
//!
//! A video or an animated GIF that the user chose for a setting of the kind `scenetexture`
//! is shown the same way, read from its own file.

use crate::fx::{Gpu, Tex};
use crate::we::Settings;
use anyhow::{ensure, Context, Result};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::rc::Rc;
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};

/// A film this small when unpacked is kept in memory after it was shown once, so that
/// ffmpeg is not started again for every round of a short loop.
const KEEP: usize = 192 << 20;
/// Pictures read ahead.
const AHEAD: usize = 3;
/// A longer film does not make the video of its scene longer than this many seconds.
const LONGEST_LOOP: f64 = 120.0;
/// Farther ahead than this many seconds, ffmpeg starts there instead of reading up to it.
const FAR: f64 = 5.0;

/// Where the MP4 file lies: in which file, from which byte, and how long it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub file: PathBuf,
    pub start: u64,
    pub len: u64,
}

impl Place {
    /// `format`: `None` for a part of a texture file, which is MP4; a file of the
    /// user is read whole, by the reader of what it begins like.
    fn input(&self, format: Option<&str>) -> std::ffi::OsString {
        let mut s = std::ffi::OsString::from(match format {
            None => format!("subfile,,start,{},end,{},,:", self.start, self.start + self.len),
            Some(_) => "file:".to_owned(),
        });
        s.push(&self.file);
        s
    }

    fn ffmpeg(&self, format: Option<&str>, level: &str) -> std::process::Command {
        let mut c = crate::desktop::tool("ffmpeg");
        // Only that file, or that part of it: a film names no others to be opened. The reader
        // is named, so that a list of files that calls itself a video is not followed.
        let protocols = if format.is_none() { "subfile,file" } else { "file" };
        c.args(["-nostdin", "-hide_banner", "-loglevel", level, "-protocol_whitelist", protocols, "-f", format.unwrap_or("mov")]);
        c
    }
}

/// The ffmpeg reader of a file of the user that may move, by how it begins.
fn reader(head: &[u8]) -> Option<&'static str> {
    match head {
        [_, _, _, _, b'f', b't', b'y', b'p', ..] | [_, _, _, _, b'm', b'o', b'o', b'v', ..] => Some("mov"),
        [_, _, _, _, b'm', b'd', b'a', b't', ..] | [_, _, _, _, b'w', b'i', b'd', b'e', ..] => Some("mov"),
        [0x1a, 0x45, 0xdf, 0xa3, ..] => Some("matroska"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'A', b'V', b'I', b' ', ..] => Some("avi"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        _ => None,
    }
}

/// The reader of a file that moves: a video, or a GIF of more than one picture.
fn moving(file: &Path) -> Option<&'static str> {
    let mut head = [0; 12];
    std::fs::File::open(file).and_then(|mut f| f.read_exact(&mut head)).ok()?;
    let found = reader(&head)?;
    if found == "gif" {
        use image::AnimationDecoder;
        let read = std::io::BufReader::new(std::fs::File::open(file).ok()?);
        if image::codecs::gif::GifDecoder::new(read).ok()?.into_frames().take(2).count() < 2 {
            return None;
        }
    }
    Some(found)
}

/// Whether the name is that of a file that may move: such a choice of the user is shown as a film.
pub fn names_a_film(name: &str) -> bool {
    let ext = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or_default();
    ["gif", "mp4", "webm", "mkv", "mov", "avi", "m4v"].iter().any(|k| ext.eq_ignore_ascii_case(k))
}

/// What ffmpeg says of a film.
#[derive(Debug, PartialEq)]
struct Facts {
    size: (u32, u32),
    seconds: f64,
    /// Large, and without a word on its colours: they are those of HD video then.
    hd_colours: bool,
}

fn facts(said: &str) -> Option<Facts> {
    let after = |key: &str| said.lines().find_map(|l| l.split_once(key).map(|p| p.1));
    let time = after("Duration: ")?.split(',').next()?;
    let mut seconds = 0.0;
    for part in time.split(':') {
        seconds = seconds * 60.0 + part.trim().parse::<f64>().ok()?;
    }
    let video = after("Video: ")?;
    let size = video.split([',', ' ']).find_map(|w| {
        let (a, b) = w.split_once('x')?;
        let (a, b) = (a.parse::<u32>().ok()?, b.parse::<u32>().ok()?);
        (a > 0 && b > 0 && a <= 16384 && b <= 16384).then_some((a, b))
    })?;
    let told = ["bt709", "bt470", "bt2020", "smpte"].iter().any(|c| video.contains(c));
    (seconds > 0.0).then_some(Facts { size, seconds, hd_colours: size.1 >= 720 && !told })
}

/// Whether ffmpeg says that the pictures are shown a quarter turned.
fn turned(said: &str) -> bool {
    let quarter = |l: &str| {
        let degrees = l.split_once("rotation of ").map(|(_, r)| r).or_else(|| l.split_once("rotate          :").map(|(_, r)| r));
        let degrees = degrees.and_then(|r| r.split_whitespace().next()?.parse::<f64>().ok());
        degrees.is_some_and(|d| (d.abs() % 180.0 - 90.0).abs() < 1.0)
    };
    said.lines().any(quarter)
}

/// The boxes an MP4 file is made of: kind and content.
fn boxes(mut data: &[u8]) -> Vec<(&[u8], &[u8])> {
    let mut out = Vec::new();
    while data.len() >= 8 {
        let short = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
        let (head, size) = match short {
            0 => (8, data.len()),
            1 => match data.get(8..16).and_then(|b| b.try_into().ok()) {
                Some(long) => (16, usize::try_from(u64::from_be_bytes(long)).unwrap_or(usize::MAX)),
                None => break,
            },
            n => (8, n),
        };
        if size < head || size > data.len() {
            break;
        }
        out.push((&data[4..8], &data[head..size]));
        data = &data[size..];
    }
    out
}

/// How long the pictures of a film last. ffmpeg tells the length of the whole file,
/// and its sound may be longer.
fn pictures_last(mp4: &[u8]) -> Option<f64> {
    let find = |list: &[(&[u8], &'_ [u8])], kind: &[u8]| list.iter().position(|b| b.0 == kind);
    let number = |b: &[u8], at: usize| b.get(at..at + 4).and_then(|n| n.try_into().ok()).map(u32::from_be_bytes);
    let top = boxes(mp4);
    let movie = boxes(top[find(&top, b"moov")?].1);
    let head = movie[find(&movie, b"mvhd")?].1;
    // The numbers before are longer in the second version of these boxes.
    let scale = number(head, if head.first() == Some(&1) { 20 } else { 12 })?;
    for (_, track) in movie.iter().filter(|b| b.0 == b"trak") {
        let track = boxes(track);
        let media = boxes(track[find(&track, b"mdia")?].1);
        if media[find(&media, b"hdlr")?].1.get(8..12) != Some(b"vide") {
            continue;
        }
        let head = track[find(&track, b"tkhd")?].1;
        let lasts = match head.first()? {
            1 => (number(head, 28)? as u64) << 32 | number(head, 32)? as u64,
            _ => number(head, 20)? as u64,
        };
        return (scale > 0 && lasts > 0).then(|| lasts as f64 / scale as f64);
    }
    None
}

/// One run of ffmpeg through a film.
struct Run {
    child: Child,
    pictures: Receiver<Vec<u8>>,
    /// The number of the last picture taken; one less than the first before that.
    at: i64,
    ended: bool,
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Film {
    place: Place,
    format: Option<&'static str>,
    tex: Tex,
    /// Its own size; the texture may be smaller.
    size: (u32, u32),
    seconds: f64,
    hd_colours: bool,
    fps: u32,
    run: Option<Run>,
    /// The next round, started ahead of time.
    next: Option<Run>,
    kept: Vec<Vec<u8>>,
    /// Whether it is small enough to be kept, and whether all of it is.
    keep: bool,
    whole: bool,
    shown: Option<i64>,
    /// Where it is, in seconds, and when that was.
    now: f64,
    time: f32,
    rate: f64,
    playing: bool,
    looped: bool,
}

impl Film {
    /// `mp4`: the bytes of a film that lies in a texture file.
    fn open(gpu: &Gpu, place: Place, format: Option<&'static str>, mp4: Option<&[u8]>, fps: u32, most: (u32, u32)) -> Result<Self> {
        let mut ask = place.ffmpeg(format, "info");
        let out = ask.arg("-i").arg(place.input(format)).stdin(Stdio::null()).output().context("starting ffmpeg")?;
        let said = String::from_utf8_lossy(&out.stderr);
        let Facts { mut size, seconds, hd_colours } = facts(&said).context("ffmpeg cannot read the video")?;
        // A phone's video may lie on its side; ffmpeg stands it up.
        if format.is_some() && turned(&said) {
            size = (size.1, size.0);
        }
        let seconds = mp4.and_then(pictures_last).map_or(seconds, |s| s.min(seconds));
        // More points than the picture of the scene has are of no use.
        let part = (most.0 as f32 / size.0 as f32).max(most.1 as f32 / size.1 as f32).min(1.0);
        let small = |v: u32| ((v as f32 * part).round() as u32).max(1);
        let (w, h) = (small(size.0), small(size.1));
        let bytes = (w * h * 4) as usize;
        // A picture of the user is not repeated past its edges, as a still one is not.
        let tex = gpu.texture(w, h, Some(&vec![0; bytes]), format.is_none())?;
        Ok(Self {
            place,
            format,
            tex,
            size,
            seconds,
            hd_colours,
            fps,
            run: None,
            next: None,
            kept: Vec::new(),
            keep: (seconds * fps as f64 * bytes as f64) < KEEP as f64,
            whole: false,
            shown: None,
            now: 0.0,
            time: 0.0,
            rate: 1.0,
            playing: true,
            looped: true,
        })
    }

    fn start(&self, from: f64) -> Result<Run> {
        let mut c = self.place.ffmpeg(self.format, "error");
        if from > 0.0 {
            c.args(["-ss", &format!("{from:.3}")]);
        }
        let (w, h) = (self.tex.w, self.tex.h);
        let colours = if self.hd_colours { ":in_color_matrix=bt709" } else { "" };
        let mut child = c
            .arg("-i")
            .arg(self.place.input(self.format))
            .args(["-map", "0:v:0", "-vf", &format!("fps={},scale={w}:{h}{colours},format=rgba", self.fps)])
            .args(["-f", "rawvideo", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("starting ffmpeg")?;
        let mut pipe = child.stdout.take().context("no pipe from ffmpeg")?;
        let (send, pictures) = sync_channel(AHEAD);
        let bytes = (w * h * 4) as usize;
        std::thread::spawn(move || loop {
            let mut picture = vec![0; bytes];
            if pipe.read_exact(&mut picture).is_err() || send.send(picture).is_err() {
                return;
            }
        });
        Ok(Run { child, pictures, at: (from * self.fps as f64).round() as i64 - 1, ended: false })
    }

    /// Let it run on to the scene's `time`.
    fn go(&mut self, time: f32) {
        let passed = (time - self.time).max(0.0) as f64;
        self.time = time;
        if !self.playing {
            return;
        }
        self.now += passed * self.rate;
        if self.now >= self.seconds {
            if self.looped {
                self.now %= self.seconds;
            } else {
                self.now = self.seconds;
                self.playing = false;
            }
        }
    }

    /// Put the picture of this moment into the texture. `wait`: for a picture that is not
    /// there yet; otherwise the one before stays, so that a slow film does not hold up a live scene.
    fn show(&mut self, gpu: &Gpu, wait: bool) -> Result<()> {
        let want = (self.now * self.fps as f64 + 0.01).floor() as i64;
        if !self.whole {
            self.read(want, wait || self.shown.is_none(), gpu)?;
        }
        if self.whole {
            let n = want.min(self.kept.len() as i64 - 1);
            if self.shown != Some(n) {
                gpu.fill(self.tex, &self.kept[n as usize]);
                self.shown = Some(n);
            }
        }
        Ok(())
    }

    fn read(&mut self, want: i64, wait: bool, gpu: &Gpu) -> Result<()> {
        let most = (FAR * self.fps as f64) as i64;
        let far = |at: i64| want < at || want - at > most;
        if self.run.as_ref().is_none_or(|r| far(r.at) && !(r.ended && want > r.at)) {
            // Read to its end first, if it is to be kept from there on.
            if self.keep && self.run.as_ref().is_some_and(|r| want < r.at && self.kept.len() as i64 == r.at + 1) {
                self.take(i64::MAX, true);
                if !self.kept.is_empty() {
                    (self.whole, self.run) = (true, None);
                    return Ok(());
                }
            }
            self.run = match self.next.take() {
                Some(next) if !far(next.at) => Some(next),
                _ => Some(self.start(if want < self.fps as i64 { 0.0 } else { self.now })?),
            };
            // What was kept so far fits only a run from the start.
            self.kept.clear();
        }
        if let Some(picture) = self.take(want, wait) {
            gpu.fill(self.tex, &picture);
            self.shown = Some(want);
        }
        if self.playing && self.looped && !self.keep && self.next.is_none() && self.seconds - self.now < self.rate.max(1.0) {
            self.next = Some(self.start(0.0)?);
        }
        Ok(())
    }

    /// Take pictures up to number `want`; the last of them.
    fn take(&mut self, want: i64, wait: bool) -> Option<Vec<u8>> {
        let run = self.run.as_mut()?;
        let mut last = None;
        while run.at < want && !run.ended {
            let got = if wait {
                run.pictures.recv().ok()
            } else {
                match run.pictures.try_recv() {
                    Ok(p) => Some(p),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => None,
                }
            };
            let Some(picture) = got else {
                run.ended = true;
                break;
            };
            run.at += 1;
            if self.keep && self.kept.len() as i64 == run.at {
                self.kept.push(picture.clone());
            }
            last = Some(picture);
        }
        last
    }
}

/// What a script asks of a film.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    /// Go to this second.
    pub to: Option<f64>,
    pub rate: f64,
    pub playing: bool,
    pub looped: bool,
}

/// The films of a scene by the names of their textures.
pub struct Films {
    gpu: Rc<Gpu>,
    /// The package of the scene, or where it would be.
    package: PathBuf,
    assets: Option<PathBuf>,
    /// The wallpaper's settings, which say what variant of a video is shown.
    settings: Settings,
    fps: u32,
    most: (u32, u32),
    all: RefCell<HashMap<String, Film>>,
}

impl Films {
    pub fn new(gpu: Rc<Gpu>, package: &Path, assets: Option<PathBuf>, settings: Settings, fps: u32, most: (u32, u32)) -> Self {
        Self { gpu, package: package.to_owned(), assets, settings, fps, most, all: RefCell::default() }
    }

    /// The texture a film is shown in, when `data`, the file `name` of the scene, is one.
    pub fn texture(&self, name: &str, data: &[u8]) -> Option<Tex> {
        if let Some(f) = self.all.borrow().get(name) {
            return Some(f.tex);
        }
        if !crate::tex::is_video(data) {
            return None;
        }
        match self.open(name, data) {
            Ok(film) => {
                let tex = film.tex;
                self.all.borrow_mut().insert(name.to_owned(), film);
                Some(tex)
            }
            Err(e) => {
                log::warn!("the video {name} is not shown: {e:#}");
                None
            }
        }
    }

    fn open(&self, name: &str, data: &[u8]) -> Result<Film> {
        let (start, len) = crate::tex::video_part_for(data, Some(&self.settings)).context("its file is not understood")?;
        ensure!(start + len <= data.len(), "its file ends too early");
        let mut place = crate::pkg::place(&self.package, name)
            .or_else(|| {
                let file = self.assets.as_ref()?.join(name);
                let len = std::fs::metadata(&file).ok()?.len();
                Some(Place { file, start: 0, len })
            })
            .context("it is not in the scene")?;
        ensure!(place.len == data.len() as u64, "its file has changed");
        place.start += start as u64;
        place.len = len as u64;
        Film::open(&self.gpu, place, None, Some(&data[start..start + len]), self.fps, self.most)
    }

    /// The texture a file of the user is shown in, when it moves; `name` must be no name of the scene's.
    pub fn file(&self, name: &str, path: &Path) -> Option<Tex> {
        if let Some(f) = self.all.borrow().get(name) {
            return Some(f.tex);
        }
        let format = moving(path)?;
        let len = std::fs::metadata(path).ok()?.len();
        let place = Place { file: path.to_owned(), start: 0, len };
        match Film::open(&self.gpu, place, Some(format), None, self.fps, self.most) {
            Ok(film) => {
                let tex = film.tex;
                self.all.borrow_mut().insert(name.to_owned(), film);
                Some(tex)
            }
            Err(e) => {
                log::warn!("the video {} is not shown: {e:#}", path.display());
                None
            }
        }
    }

    /// The size of a film before it was made to fit the scene, and its length.
    pub fn facts(&self, name: &str) -> Option<((u32, u32), f64)> {
        self.all.borrow().get(name).map(|f| (f.size, f.seconds))
    }

    pub fn count(&self) -> usize {
        self.all.borrow().len()
    }

    /// How long the video of the scene should be for the films in it to go round.
    pub fn period(&self) -> f32 {
        self.all.borrow().values().map(|f| f.seconds.min(LONGEST_LOOP)).fold(0.0, f64::max) as f32
    }

    pub fn order(&self, name: &str, order: &Order, time: f32) {
        if let Some(f) = self.all.borrow_mut().get_mut(name) {
            f.go(time);
            (f.rate, f.playing, f.looped) = (order.rate.max(0.0), order.playing, order.looped);
            if let Some(to) = order.to {
                f.now = to.clamp(0.0, f.seconds);
            }
        }
    }

    /// Show every film as it is at `time`.
    pub fn show(&self, time: f32, wait: bool) {
        for (name, film) in self.all.borrow_mut().iter_mut() {
            film.go(time);
            if let Err(e) = film.show(&self.gpu, wait) {
                log::warn!("the video {name} stops: {e:#}");
                film.playing = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pictures_may_end_before_the_sound() {
        let make = |kind: &[u8], content: &[u8]| [&(content.len() as u32 + 8).to_be_bytes()[..], kind, content].concat();
        let numbers = |list: &[u32]| list.iter().flat_map(|n| n.to_be_bytes()).collect::<Vec<u8>>();
        let track = |kind: &[u8], lasts: u32| {
            let media = make(b"mdia", &make(b"hdlr", &[&[0; 8], kind].concat()));
            make(b"trak", &[make(b"tkhd", &numbers(&[0, 0, 0, 1, 0, lasts])), media].concat())
        };
        let movie = [make(b"mvhd", &numbers(&[0, 0, 0, 1000, 3400])), track(b"soun", 3400), track(b"vide", 3000)].concat();
        let film = [make(b"ftyp", b"isom"), make(b"moov", &movie)].concat();
        assert_eq!(pictures_last(&film), Some(3.0));
        // Cut off, or no such file: nothing is read past the end.
        assert_eq!(pictures_last(&film[..film.len() - 1]), None);
        assert_eq!(pictures_last(b"\0\0\0\x01moov"), None);
    }

    #[test]
    fn a_file_of_the_user_is_read_by_what_it_begins_like() {
        assert_eq!(reader(b"\0\0\0\x20ftypisom...."), Some("mov"));
        assert_eq!(reader(b"GIF89a......"), Some("gif"));
        assert_eq!(reader(b"RIFF\0\0\0\0AVI LIST"), Some("avi"));
        // A list of files that calls itself a video is no video.
        for other in [&b"#EXTM3U\n#EXT-"[..], b"ffconcat version 1.0", b"\x89PNG\r\n\x1a\n....", b""] {
            assert_eq!(reader(other), None);
        }
        assert!(names_a_film("/a/b.GIF") && names_a_film("c.webm") && !names_a_film("d.png") && !names_a_film("gif"));
        assert!(turned("      displaymatrix: rotation of -90.00 degrees") && !turned("rotation of 180.00 degrees"));
    }

    #[test]
    fn ffmpeg_tells_size_and_length() {
        let said = "  Duration: 00:01:03.50, start: 0.000000, bitrate: 771 kb/s\n  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(progressive), 1920x1080 [SAR 1:1 DAR 16:9], 766 kb/s, 25 fps\n";
        assert_eq!(facts(said), Some(Facts { size: (1920, 1080), seconds: 63.5, hd_colours: true }));
        assert!(!facts(&said.replace("yuv420p(", "yuv420p(tv, bt709, ")).unwrap().hd_colours);
        assert_eq!(facts(&said.replace("00:01:03.50", "N/A")), None);
        assert_eq!(facts("film: Invalid data found"), None);
    }
}
