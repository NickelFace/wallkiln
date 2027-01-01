// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! led.rs — the lights of the keyboard, the mouse and the case follow a web
//! wallpaper, through OpenRGB.
//!
//! Wallpaper Engine gives pages `wpPlugins.led.setAllDevicesByImageData`: a
//! small picture that it spreads over the lights of Corsair and Razer devices.
//! Here the picture goes to the OpenRGB program, which knows the devices of
//! most makers. OpenRGB must be running with its SDK server on (port 6742 of
//! this computer), and *Settings → Lights follow the wallpaper* must be on.
//!
//! `wallkiln led` is started by the live module for a page that asks for the
//! lights. It reads a picture a line from its input (`width height hex`) and
//! writes a line of JSON when the lights are found. On Windows the tray does this itself (`win_web.rs`).
//!
//! The protocol is version 0 of OpenRGB's SDK, which every server speaks:
//! <https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/master/Documentation/OpenRGBSDK.md>.

use anyhow::{Context, Result};
use std::io::{BufRead, Read, Write};
use std::net::{SocketAddr, TcpStream};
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

/// For the live module: show every picture that comes in on the lights, and
/// say when they are found. Ends when nobody writes any more.
pub fn tell() -> Result<()> {
    let config = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
    if !config.lights {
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
    follow(&lines, |devices| {
        let mut out = std::io::stdout().lock();
        let line = serde_json::json!({"event": "led", "value": {"devices": devices}});
        writeln!(out, "{line}").and_then(|()| out.flush()).is_ok()
    });
    Ok(())
}

/// Show every picture of `lines` on the lights, until nobody sends any more. `found` is told how many
/// devices have lights, each time OpenRGB is found, and says whether to go on.
pub fn follow(lines: &std::sync::mpsc::Receiver<String>, found_lights: impl Fn(usize) -> bool) {
    let mut lights: Option<Lights> = None;
    loop {
        if lights.is_none() {
            match Lights::connect(PORT) {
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
        // Without the lights: look for OpenRGB again in a while.
        let line = match lines.recv_timeout(Duration::from_secs(if lights.is_some() { 3600 } else { 5 })) {
            Ok(line) => line,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
        };
        let (Some(shown), Some((width, height, rgb))) = (lights.as_mut(), picture_of(&line)) else { continue };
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
}
