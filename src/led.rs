// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! led.rs — the lights of the keyboard, the mouse and the case follow the
//! wallpaper, through OpenRGB.
//!
//! Wallpaper Engine gives pages `wpPlugins.led.setAllDevicesByImageData`: a
//! small picture that it spreads over the lights of Corsair and Razer devices.
//! Here the picture goes to the OpenRGB program, which knows the devices of
//! most makers. OpenRGB must be running with its SDK server on (port 6742 of
//! this computer), and *Settings → Lights follow the wallpaper* must be on.
//!
//! Scenes and videos colour them too, from a small picture of what is shown.
//!
//! `wallkiln led` is started by the live module: for a page that asks for the
//! lights, and for a scene or a video (`FrameLights.qml`). It reads a picture a
//! line from its input (`width height hex`), and before them at most one line
//! saying whose they are: `from <screen> <part> <folder>` or `from web
//! <address>`. It writes a line of JSON when the lights are found, and one with
//! no devices when they are no longer wanted. On Windows the tray does this
//! itself (`win_web.rs`, `win.rs`).
//!
//! The protocol is version 0 of OpenRGB's SDK, which every server speaks:
//! <https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/master/Documentation/OpenRGBSDK.md>.

use anyhow::{Context, Result};
use std::io::{BufRead, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

const PORT: u16 = 6742;
const CONTROLLER_COUNT: u32 = 0;
const CONTROLLER_DATA: u32 = 1;
const SET_CLIENT_NAME: u32 = 50;
const UPDATE_LEDS: u32 = 1050;
const SET_CUSTOM_MODE: u32 = 1100;
/// No device has more lights; a count above it is not believed.
const MOST_LEDS: usize = 4096;
/// A picture for the lights is small. Larger ones are not taken.
const MOST_PIXELS: usize = 128 * 128;

/// How the lights of one part of a device lie.
#[derive(Debug, PartialEq)]
enum Shape {
    /// One light, or lights that all show one colour.
    Single,
    /// A strip, from left to right.
    Linear,
    /// Rows of keys: for each place the number of its light, or none.
    Matrix { width: usize, height: usize, lights: Vec<Option<usize>> },
}

#[derive(Debug, PartialEq)]
struct Zone {
    shape: Shape,
    /// How many lights it has; they follow those of the zone before.
    count: usize,
}

#[derive(Debug, PartialEq)]
struct Device {
    zones: Vec<Zone>,
    leds: usize,
}

/// Reads the numbers of a packet, which are little-endian.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn bytes(&mut self, count: usize) -> Option<&[u8]> {
        let (head, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(head)
    }
    fn u16(&mut self) -> Option<usize> {
        Some(u16::from_le_bytes(self.bytes(2)?.try_into().ok()?) as usize)
    }
    fn u32(&mut self) -> Option<usize> {
        Some(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?) as usize)
    }
    /// A text: its length, then its letters.
    fn text(&mut self) -> Option<()> {
        let length = self.u16()?;
        self.bytes(length).map(|_| ())
    }
}

/// What a device says about itself (the answer to `CONTROLLER_DATA`), as far
/// as the lights need it. `None` when the answer is cut short.
fn device(data: &[u8]) -> Option<Device> {
    let mut r = Reader(data);
    r.u32()?; // size of it all
    r.u32()?; // kind of device
    for _ in 0..5 {
        r.text()?; // name, description, version, serial, location
    }
    let modes = r.u16()?;
    r.u32()?; // the mode in use
    for _ in 0..modes {
        r.text()?;
        r.bytes(9 * 4)?; // value, flags, speeds, colours, direction
        let colors = r.u16()?;
        r.bytes(colors * 4)?;
    }
    let mut zones = Vec::new();
    for _ in 0..r.u16()? {
        r.text()?;
        let kind = r.u32()?;
        r.bytes(8)?; // fewest and most lights
        let count = r.u32()?.min(MOST_LEDS);
        let matrix = r.u16()?;
        let shape = if matrix >= 8 {
            let (height, width) = (r.u32()?, r.u32()?);
            if width.checked_mul(height)?.checked_mul(4)? != matrix - 8 {
                return None;
            }
            let lights = (0..width * height).map(|_| r.u32().map(|light| (light < count).then_some(light))).collect::<Option<_>>()?;
            Shape::Matrix { width, height, lights }
        } else {
            r.bytes(matrix)?;
            if kind == 1 {
                Shape::Linear
            } else {
                Shape::Single
            }
        };
        zones.push(Zone { shape, count });
    }
    let leds = r.u16()?.min(MOST_LEDS);
    Some(Device { zones, leds })
}

/// A picture of `width` × `height` points, three numbers for each.
struct Picture<'a> {
    width: usize,
    height: usize,
    rgb: &'a [u8],
}

impl Picture<'_> {
    /// The colour at a place, both from 0 to 1.
    fn at(&self, x: f32, y: f32) -> [u8; 3] {
        let column = ((x * self.width as f32) as usize).min(self.width - 1);
        let row = ((y * self.height as f32) as usize).min(self.height - 1);
        let i = (row * self.width + column) * 3;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }

    fn mean(&self) -> [u8; 3] {
        let mut sum = [0u64; 3];
        for point in self.rgb.chunks_exact(3) {
            for (s, v) in sum.iter_mut().zip(point) {
                *s += u64::from(*v);
            }
        }
        let points = (self.width * self.height) as u64;
        sum.map(|s| (s / points) as u8)
    }
}

/// The colour of every light of a device: each zone shows the whole picture,
/// a keyboard as rows of keys, a strip as its middle line, one light as its mean.
fn colors(device: &Device, picture: &Picture) -> Vec<[u8; 3]> {
    let mut all = vec![[0u8; 3]; device.leds];
    let mut first = 0;
    for zone in &device.zones {
        let mut set = |light: usize, color: [u8; 3]| {
            if let Some(place) = all.get_mut(first + light) {
                *place = color;
            }
        };
        match &zone.shape {
            Shape::Single => {
                let mean = picture.mean();
                (0..zone.count).for_each(|light| set(light, mean));
            }
            Shape::Linear => {
                (0..zone.count).for_each(|light| set(light, picture.at((light as f32 + 0.5) / zone.count as f32, 0.5)));
            }
            Shape::Matrix { width, height, lights } => {
                for (i, light) in lights.iter().enumerate() {
                    let (x, y) = (i % width, i / width);
                    if let Some(light) = light {
                        set(*light, picture.at((x as f32 + 0.5) / *width as f32, (y as f32 + 0.5) / *height as f32));
                    }
                }
            }
        }
        first += zone.count;
    }
    all
}

/// A line the page's shim wrote: `width height hex`, the hex being red, green
/// and blue of every point, row after row.
fn picture_of(line: &str) -> Option<(usize, usize, Vec<u8>)> {
    let mut parts = line.split_whitespace();
    let (width, height, hex) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?);
    let points: usize = usize::checked_mul(width, height).filter(|p| (1..=MOST_PIXELS).contains(p))?;
    if hex.len() != points * 6 || !hex.is_ascii() {
        return None;
    }
    let rgb = (0..points * 3).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()).collect::<Option<_>>()?;
    Some((width, height, rgb))
}

/// What the settings do to every picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    /// In percent.
    pub brightness: u32,
    pub boost: bool,
}

impl Tone {
    pub fn of(config: &crate::config::Config) -> Tone {
        Tone { brightness: config.lights_brightness.min(100), boost: config.lights_boost }
    }

    /// Boost makes colours purer and brighter; how much is a guess, Wallpaper
    /// Engine does not say what its "Boost LED colors" does.
    fn apply(self, rgb: &mut [u8]) {
        for point in rgb.as_chunks_mut::<3>().0 {
            if self.boost {
                let most = f32::from(point.iter().copied().max().unwrap_or(0));
                let brighter = (255.0 / most.max(1.0)).min(1.4);
                for v in point.iter_mut() {
                    let purer = (most - (most - f32::from(*v)) * 1.4).max(0.0);
                    *v = (purer * brighter).round().min(255.0) as u8;
                }
            }
            if self.brightness < 100 {
                for v in point.iter_mut() {
                    *v = (u32::from(*v) * self.brightness / 100) as u8;
                }
            }
        }
    }
}

/// Where the pictures of `wallkiln led` come from.
#[derive(Debug, PartialEq)]
enum Source {
    /// A module from before says nothing.
    Unknown,
    /// A scene or a video on a screen, or on a part of a divided one.
    Frames { screen: u32, part: u32, wallpaper: PathBuf },
    /// A page, by its address.
    Page(String),
}

impl Source {
    /// `None` when the line is not one that says whose pictures follow.
    fn of(line: &str) -> Option<Source> {
        let rest = line.strip_prefix("from ")?;
        if let Some(address) = rest.strip_prefix("web ") {
            return Some(Source::Page(address.to_owned()));
        }
        let mut parts = rest.splitn(3, ' ');
        let (screen, part) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        Some(Source::Frames { screen, part, wallpaper: parts.next().unwrap_or("").into() })
    }

    /// What the settings make of these pictures; `None` when they are not for the lights.
    fn tone(&self, config: &crate::config::Config) -> Option<Tone> {
        let wanted = config.lights
            && match self {
                Source::Unknown => true,
                Source::Frames { screen, part, wallpaper } => {
                    *screen == config.lights_screen && *part == 0 && !left_alone(&config.lights_off, wallpaper)
                }
                Source::Page(address) => !page_left_alone(&config.lights_off, address),
            };
        wanted.then(|| Tone::of(config))
    }
}

/// Whether the wallpaper at `path` is one of those that leave the lights alone, or lies in one.
pub fn left_alone(off: &[PathBuf], path: &Path) -> bool {
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    !path.as_os_str().is_empty() && off.iter().any(|o| real(path).starts_with(real(o)))
}

/// The same for a page by its address. Plasma shows a copy of it, in a folder
/// `…/wallkiln/web/<name of the wallpaper's folder>` (`web::prepare`).
fn page_left_alone(off: &[PathBuf], address: &str) -> bool {
    let address = crate::media::unescape(address.split(['?', '#']).next().unwrap_or(""));
    let copy = address.split_once("/wallkiln/web/").and_then(|(_, rest)| rest.split('/').next());
    match copy {
        Some(copy) => off.iter().any(|o| o.file_name().is_some_and(|n| n.to_str() == Some(crate::web::first_copy(copy)))),
        None => left_alone(off, Path::new(address.strip_prefix("file://").unwrap_or(&address))),
    }
}

struct Lights {
    server: TcpStream,
    devices: Vec<Device>,
}

impl Lights {
    fn send(server: &mut TcpStream, device: u32, packet: u32, data: &[u8]) -> std::io::Result<()> {
        let mut all = Vec::with_capacity(16 + data.len());
        all.extend_from_slice(b"ORGB");
        for number in [device, packet, data.len() as u32] {
            all.extend_from_slice(&number.to_le_bytes());
        }
        all.extend_from_slice(data);
        server.write_all(&all)
    }

    /// The answer to a question; what the server says by itself is passed over.
    fn answer(server: &mut TcpStream, device: u32, packet: u32) -> Result<Vec<u8>> {
        for _ in 0..32 {
            let mut head = [0u8; 16];
            server.read_exact(&mut head)?;
            anyhow::ensure!(&head[..4] == b"ORGB", "not an OpenRGB server");
            let number = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
            let size = number(12) as usize;
            anyhow::ensure!(size <= 4 << 20, "the answer is too long");
            let mut data = vec![0u8; size];
            server.read_exact(&mut data)?;
            if number(8) == packet && number(4) == device {
                return Ok(data);
            }
        }
        anyhow::bail!("OpenRGB does not answer")
    }

    fn connect(port: u16) -> Result<Lights> {
        let address = SocketAddr::from(([127, 0, 0, 1], port));
        let mut server =
            TcpStream::connect_timeout(&address, Duration::from_millis(500)).context("OpenRGB is not running, or its SDK server is off")?;
        server.set_read_timeout(Some(Duration::from_secs(3)))?;
        server.set_write_timeout(Some(Duration::from_secs(3)))?;
        server.set_nodelay(true)?;
        Self::send(&mut server, 0, SET_CLIENT_NAME, b"WallKiln\0")?;
        Self::send(&mut server, 0, CONTROLLER_COUNT, &[])?;
        let count = Self::answer(&mut server, 0, CONTROLLER_COUNT)?;
        let count = u32::from_le_bytes(count.get(..4).context("no count of devices")?.try_into()?).min(64);
        let mut devices = Vec::new();
        for index in 0..count {
            Self::send(&mut server, index, CONTROLLER_DATA, &[])?;
            let data = Self::answer(&mut server, index, CONTROLLER_DATA)?;
            // One that cannot be read keeps its place and gets no colours.
            devices.push(device(&data).unwrap_or(Device { zones: Vec::new(), leds: 0 }));
            // Its own effect stops, and it shows what it is sent.
            Self::send(&mut server, index, SET_CUSTOM_MODE, &[])?;
        }
        Ok(Lights { server, devices })
    }

    fn show(&mut self, picture: &Picture) -> std::io::Result<()> {
        for (index, device) in self.devices.iter().enumerate().filter(|(_, d)| d.leds > 0) {
            let colors = colors(device, picture);
            let mut data = Vec::with_capacity(6 + colors.len() * 4);
            data.extend_from_slice(&((6 + colors.len() * 4) as u32).to_le_bytes());
            data.extend_from_slice(&(colors.len() as u16).to_le_bytes());
            for [r, g, b] in colors {
                data.extend_from_slice(&[r, g, b, 0]);
            }
            Self::send(&mut self.server, index as u32, UPDATE_LEDS, &data)?;
        }
        Ok(())
    }
}

/// The settings, read again when their file changes.
struct Settings {
    path: PathBuf,
    read: Option<std::time::SystemTime>,
    config: crate::config::Config,
}

impl Settings {
    fn new() -> Settings {
        let path = crate::config::Config::system_path();
        Settings { path, read: None, config: Default::default() }
    }

    fn now(&mut self) -> &crate::config::Config {
        let changed = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        if changed != self.read {
            self.read = changed;
            // Half written: what was read before holds.
            if let Ok(config) = crate::config::Config::load(&self.path) {
                self.config = config;
            }
        }
        &self.config
    }
}

/// The tone of the settings as they are now, while the lights are on: for the tray of Windows.
#[cfg(windows)]
pub fn from_settings() -> impl FnMut() -> Option<Tone> {
    let mut settings = Settings::new();
    move || {
        let config = settings.now();
        config.lights.then(|| Tone::of(config))
    }
}

/// A picture as `follow` reads it, from blue, green, red and a spare byte for each point.
#[cfg(any(windows, test))]
pub fn line_of(width: usize, height: usize, bgrx: &[u8]) -> String {
    use std::fmt::Write;
    let mut line = format!("{width} {height} ");
    for point in bgrx.as_chunks::<4>().0.iter().take(width * height) {
        let _ = write!(line, "{:02x}{:02x}{:02x}", point[2], point[1], point[0]);
    }
    line
}

/// For the live module: show every picture that comes in on the lights, and
/// say when they are found. Ends when nobody writes any more.
pub fn tell() -> Result<()> {
    let mut settings = Settings::new();
    if !settings.now().lights {
        return Ok(());
    }
    let (send, lines) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(|l| l.ok()) {
            if send.send(line).is_err() {
                break;
            }
        }
    });
    // It comes at once, before OpenRGB is asked for anything.
    let source = lines.recv_timeout(Duration::from_millis(500)).ok().and_then(|line| Source::of(&line)).unwrap_or(Source::Unknown);
    follow(
        &lines,
        || source.tone(settings.now()),
        |devices| {
            let mut out = std::io::stdout().lock();
            let line = serde_json::json!({"event": "led", "value": {"devices": devices}});
            writeln!(out, "{line}").and_then(|()| out.flush()).is_ok()
        },
    );
    Ok(())
}

/// Show every picture of `lines` on the lights, until nobody sends any more. `tone` says before each
/// one what to make of it, or that the lights are not wanted now: then OpenRGB is left alone. `found`
/// is told how many devices have lights, each time OpenRGB is found, and 0 when they are let go; it
/// says whether to go on.
pub fn follow(lines: &std::sync::mpsc::Receiver<String>, mut tone: impl FnMut() -> Option<Tone>, found_lights: impl Fn(usize) -> bool) {
    follow_at(port(), lines, &mut tone, found_lights);
}

/// OpenRGB's port; a debug build may be pointed at a stand-in, so that trying
/// things out does not change the user's lights.
fn port() -> u16 {
    #[cfg(debug_assertions)]
    if let Some(port) = std::env::var("WALLKILN_TEST_OPENRGB_PORT").ok().and_then(|p| p.parse().ok()) {
        return port;
    }
    PORT
}

fn follow_at(
    port: u16,
    lines: &std::sync::mpsc::Receiver<String>,
    tone: &mut impl FnMut() -> Option<Tone>,
    found_lights: impl Fn(usize) -> bool,
) {
    let mut lights: Option<Lights> = None;
    loop {
        let wanted = tone().is_some();
        if !wanted && lights.take().is_some() && !found_lights(0) {
            return;
        }
        if wanted && lights.is_none() {
            match Lights::connect(port) {
                Ok(found) => {
                    let with_leds = found.devices.iter().filter(|d| d.leds > 0).count();
                    if !found_lights(with_leds) {
                        return;
                    }
                    lights = Some(found);
                }
                Err(e) => log::debug!("lights: {e:#}"),
            }
        }
        // Without the lights: look for OpenRGB, and at the settings, again in a while.
        let line = match lines.recv_timeout(Duration::from_secs(if lights.is_some() { 2 } else { 5 })) {
            Ok(line) => line,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
        };
        let (Some(shown), Some((width, height, mut rgb))) = (lights.as_mut(), picture_of(&line)) else { continue };
        let Some(tone) = tone() else { continue };
        tone.apply(&mut rgb);
        if let Err(e) = shown.show(&Picture { width, height, rgb: &rgb }) {
            log::warn!("lights: {e}");
            lights = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(to: &mut Vec<u8>, text: &str) {
        to.extend_from_slice(&(text.len() as u16 + 1).to_le_bytes());
        to.extend_from_slice(text.as_bytes());
        to.push(0);
    }

    /// A keyboard as OpenRGB describes it: a mode, 2 rows of 3 keys with one
    /// place empty, a strip of 4 lights, and a logo.
    fn keyboard() -> Vec<u8> {
        let n = |v: u32| v.to_le_bytes();
        let mut d = Vec::new();
        d.extend_from_slice(&n(0)); // size, not read
        d.extend_from_slice(&n(5));
        for word in ["Keyboard", "A keyboard", "1.0", "serial", "usb"] {
            text(&mut d, word);
        }
        d.extend_from_slice(&1u16.to_le_bytes());
        d.extend_from_slice(&n(0));
        text(&mut d, "Direct");
        d.extend_from_slice(&[0; 36]);
        d.extend_from_slice(&2u16.to_le_bytes());
        d.extend_from_slice(&[0; 8]);
        d.extend_from_slice(&3u16.to_le_bytes());
        text(&mut d, "Keys");
        for v in [2, 5, 5, 5] {
            d.extend_from_slice(&n(v));
        }
        d.extend_from_slice(&(8u16 + 6 * 4).to_le_bytes());
        d.extend_from_slice(&n(2));
        d.extend_from_slice(&n(3));
        for light in [0, 1, 2, 3, 0xFFFF_FFFF, 4] {
            d.extend_from_slice(&n(light));
        }
        text(&mut d, "Strip");
        for v in [1, 4, 4, 4] {
            d.extend_from_slice(&n(v));
        }
        d.extend_from_slice(&0u16.to_le_bytes());
        text(&mut d, "Logo");
        for v in [0, 1, 1, 1] {
            d.extend_from_slice(&n(v));
        }
        d.extend_from_slice(&0u16.to_le_bytes());
        d.extend_from_slice(&10u16.to_le_bytes());
        d
    }

    #[test]
    fn a_device_says_how_its_lights_lie() {
        let found = device(&keyboard()).unwrap();
        assert_eq!(found.leds, 10);
        assert_eq!(found.zones.len(), 3);
        assert_eq!(
            found.zones[0].shape,
            Shape::Matrix { width: 3, height: 2, lights: vec![Some(0), Some(1), Some(2), Some(3), None, Some(4)] }
        );
        assert_eq!((&found.zones[1].shape, found.zones[1].count), (&Shape::Linear, 4));
        assert_eq!(found.zones[2].shape, Shape::Single);
        // An answer cut short is not a device.
        let whole = keyboard();
        assert!((0..whole.len()).all(|cut| device(&whole[..cut]).is_none()));
    }

    #[test]
    fn the_picture_lies_over_keys_strips_and_single_lights() {
        // Left half red, right half blue; the lower row is green in the middle.
        let (r, g, b) = ([255, 0, 0], [0, 255, 0], [0, 0, 255]);
        let rgb = [r, r, b, b, r, g, g, b].concat();
        let picture = Picture { width: 4, height: 2, rgb: &rgb };
        let shown = colors(&device(&keyboard()).unwrap(), &picture);
        // Keys: three across the upper row, then the lower row without its middle.
        assert_eq!(shown[..5], [r, b, b, r, b]);
        // The strip follows the middle line, which is the lower row of two.
        assert_eq!(shown[5..9], [r, g, g, b]);
        // The logo is the mean of it all.
        assert_eq!(shown[9], [95, 63, 95]);
    }

    #[test]
    fn a_line_of_the_page_is_a_small_picture() {
        assert_eq!(picture_of("2 1 ff000000ff80"), Some((2, 1, vec![255, 0, 0, 0, 255, 128])));
        for bad in ["", "2 1 ff", "0 0 ", "2 1 zz000000ff80", "9999 9999 00", "2 1 ff000000ff80ff"] {
            assert!(picture_of(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn openrgb_is_told_the_colour_of_every_light() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        // What OpenRGB does: it answers the two questions and takes the rest.
        let server = std::thread::spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            loop {
                let mut head = [0u8; 16];
                if client.read_exact(&mut head).is_err() {
                    return got;
                }
                let number = |at: usize| u32::from_le_bytes(head[at..at + 4].try_into().unwrap());
                let mut data = vec![0u8; number(12) as usize];
                client.read_exact(&mut data).unwrap();
                match number(8) {
                    CONTROLLER_COUNT => Lights::send(&mut client, 0, CONTROLLER_COUNT, &1u32.to_le_bytes()).unwrap(),
                    CONTROLLER_DATA => Lights::send(&mut client, number(4), CONTROLLER_DATA, &keyboard()).unwrap(),
                    packet => got.push((packet, data)),
                }
            }
        });
        let mut lights = Lights::connect(port).unwrap();
        assert_eq!(lights.devices.len(), 1);
        lights.show(&Picture { width: 1, height: 1, rgb: &[10, 20, 30] }).unwrap();
        drop(lights);
        let got = server.join().unwrap();
        assert_eq!(got[0], (SET_CLIENT_NAME, b"WallKiln\0".to_vec()));
        assert_eq!(got[1], (SET_CUSTOM_MODE, Vec::new()));
        let (packet, data) = &got[2];
        assert_eq!((*packet, data.len()), (UPDATE_LEDS, 6 + 10 * 4));
        assert_eq!(data[..6], [46, 0, 0, 0, 10, 0]);
        assert!(data[6..].chunks(4).all(|c| c == [10, 20, 30, 0]));
    }

    #[test]
    fn a_picture_of_windows_becomes_a_line() {
        assert_eq!(picture_of(&line_of(2, 1, &[0, 0, 255, 0, 128, 255, 0, 0])), Some((2, 1, vec![255, 0, 0, 0, 255, 128])));
    }

    #[test]
    fn brightness_and_boost_change_the_picture() {
        let mut rgb = [200, 100, 0, 0, 0, 0];
        Tone { brightness: 50, boost: false }.apply(&mut rgb);
        assert_eq!(rgb, [100, 50, 0, 0, 0, 0]);
        let mut rgb = [100, 80, 60, 0, 0, 0];
        Tone { brightness: 100, boost: true }.apply(&mut rgb);
        // Brighter by 1.4, and farther apart.
        assert_eq!(rgb, [140, 101, 62, 0, 0, 0]);
    }

    #[test]
    fn the_settings_say_whose_pictures_reach_the_lights() {
        let frames = Source::of("from 1 0 /lib/a scene").unwrap();
        assert_eq!(frames, Source::Frames { screen: 1, part: 0, wallpaper: "/lib/a scene".into() });
        let page = Source::of("from web file:///home/u/.local/share/wallkiln/web/a%20scene-2/index.html").unwrap();
        assert!(Source::of("2 1 ff000000ff80").is_none());
        let mut config = crate::config::Config { lights: true, lights_screen: 1, ..Default::default() };
        assert!(frames.tone(&config).is_some() && page.tone(&config).is_some() && Source::Unknown.tone(&config).is_some());
        // Another screen, and another part of that one, do not count.
        assert!(Source::of("from 0 0 /lib/a scene").unwrap().tone(&config).is_none());
        assert!(Source::of("from 1 1 /lib/a scene").unwrap().tone(&config).is_none());
        config.lights_off = vec!["/lib/a scene".into()];
        assert!(frames.tone(&config).is_none(), "the wallpaper is switched off");
        assert!(Source::of("from 1 0 /lib/a scene/video.mp4").unwrap().tone(&config).is_none());
        assert!(Source::of("from 1 0 /lib/a scene 2").unwrap().tone(&config).is_some());
        config.lights = false;
        assert!(Source::Unknown.tone(&config).is_none());
    }

    #[test]
    fn a_page_is_known_by_the_copy_plasma_shows() {
        let off = [PathBuf::from("/lib/Rain Room")];
        assert!(page_left_alone(&off, "file:///d/wallkiln/web/Rain%20Room/index.html"));
        assert!(page_left_alone(&off, "file:///d/wallkiln/web/Rain%20Room~2/index.html?a=1"));
        assert!(!page_left_alone(&off, "file:///d/wallkiln/web/Rain%20Room%20two/index.html"));
        assert!(page_left_alone(&off, "file:///lib/Rain%20Room/index.html"));
    }

    #[test]
    fn lights_are_let_go_when_they_are_not_wanted() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (send, lines) = std::sync::mpsc::channel();
        drop(send);
        // Not wanted: OpenRGB is not even asked.
        listener.set_nonblocking(true).unwrap();
        follow_at(port, &lines, &mut || None, |_| panic!("nothing to tell"));
        assert!(listener.accept().is_err());
    }
}
