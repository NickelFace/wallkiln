// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! transition.rs — how one wallpaper gives way to the next.
//!
//! Some move the whole old picture. The others take it away piece by piece: a
//! map says in which order. On Linux the maps are pictures beside the plugin of
//! Plasma, whose `Curtain.qml` does the rest; on Windows the window of the old
//! wallpaper is cut by them.

/// Another one at every change.
pub const RANDOM: &str = "random";

/// Their names in the settings file and in `Transitions.js`, and in the window.
pub const KINDS: [(&str, &str); 27] = [
    ("fade", "Fade"),
    ("black", "Through black"),
    ("slide-h", "Slide sideways"),
    ("slide-v", "Slide up"),
    ("zoom", "Zoom"),
    ("door", "Door"),
    ("twister", "Twister"),
    ("hole", "Black hole"),
    ("crt", "Old television"),
    ("pixels", "Pixels"),
    ("fade-h", "Fade sideways"),
    ("fade-v", "Fade from the top"),
    ("circle", "Circle"),
    ("radial", "Clock hand"),
    ("clouds", "Clouds"),
    ("diffuse", "Dust"),
    ("mosaic", "Mosaic"),
    ("bricks", "Bricks"),
    ("lines", "Lines"),
    ("zipper", "Zipper"),
    ("drip", "Drips"),
    ("paint", "Paint"),
    ("burn", "Burning paper"),
    ("shatter", "Broken glass"),
    ("bullets", "Holes"),
    ("ice", "Ice"),
    ("boil", "Boiling over"),
];

/// Those before it move the whole picture and have no map.
const MOVES: usize = 10;

/// Those with a map.
pub fn mapped() -> impl Iterator<Item = &'static str> {
    KINDS[MOVES..].iter().map(|k| k.0)
}

fn random(x: f32, y: f32) -> f32 {
    // An integer hash of the two numbers.
    let mut h = x.to_bits().wrapping_mul(0x9E37_79B1) ^ y.to_bits().wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

fn noise(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v) = (ease(x - i), ease(y - j));
    let a = random(i, j) * (1.0 - u) + random(i + 1.0, j) * u;
    let b = random(i, j + 1.0) * (1.0 - u) + random(i + 1.0, j + 1.0) * u;
    a * (1.0 - v) + b * v
}

fn clouds(x: f32, y: f32) -> f32 {
    noise(x, y) * 0.55 + noise(x * 2.3 + 7.0, y * 2.3) * 0.3 + noise(x * 5.1, y * 5.1 + 3.0) * 0.15
}

const WIDE: f32 = 1.78;

/// Points of the screen, each with a number from 0 to 1.
fn points(count: u32) -> Vec<[f32; 3]> {
    (0..count).map(|i| i as f32).map(|i| [random(i, 1.5) * WIDE, random(i, 8.3), random(i, 4.7)]).collect()
}

/// When each place of the old wallpaper goes, row after row: 0 first, 255 last.
/// `None` for one without a map.
pub fn order(kind: &str, width: u32, height: u32) -> Option<Vec<u8>> {
    let far = |x: f32, y: f32| (x - WIDE / 2.0).hypot(y - 0.5);
    let odd = |n: f32| n as i32 % 2 != 0;
    let points = match kind {
        "shatter" => points(70),
        "bullets" => points(16),
        "ice" => points(90),
        "boil" => points(40).into_iter().map(|[x, y, r]| [x, y, (1.0 - y) * 0.9 + r * 0.4]).collect(),
        _ => Vec::new(),
    };
    let nearest =
        |x: f32, y: f32| points.iter().map(|p| ((p[0] - x).hypot(p[1] - y), *p)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or_default();
    // Circles that begin at their own moments and grow over each other.
    let circles = |x: f32, y: f32, slow: f32| points.iter().map(|p| p[2] + (p[0] - x).hypot(p[1] - y) * slow).fold(f32::INFINITY, f32::min);
    let when = |x: f32, y: f32| match kind {
        "fade-h" => x,
        "fade-v" => y,
        "circle" => far(x, y),
        "radial" => (x - WIDE / 2.0).atan2(0.5 - y).rem_euclid(std::f32::consts::TAU),
        "clouds" => clouds(x * 3.0, y * 3.0),
        "diffuse" => random(x, y),
        "mosaic" => random((x * 9.0).floor(), (y * 9.0).floor()),
        "bricks" => {
            let row = (y * 12.0).floor();
            y * 1.6 + random((x * 6.0 + if odd(row) { 0.5 } else { 0.0 }).floor(), row) * 0.6
        }
        "lines" if odd((y * 12.0).floor()) => x,
        "lines" => WIDE - x,
        "zipper" => y * 1.5 + (x - WIDE / 2.0 + if odd((y * 28.0).floor()) { 0.03 } else { -0.03 }).abs(),
        "drip" => y * 0.8 + noise(x * 16.0, 2.0) * 0.5 + noise(x * 5.0, 9.0) * 0.3,
        "paint" => {
            let row = (y * 6.0 + noise(x * 3.0, 1.0) * 0.5).floor();
            row * 1.2 + if odd(row) { WIDE - x } else { x } + noise(x * 4.0, y * 60.0) * 0.35
        }
        "burn" => far(x, y) * 0.6 + clouds(x * 4.0, y * 4.0),
        "shatter" => {
            let p = nearest(x, y).1;
            far(p[0], p[1]) + p[2] * 0.5
        }
        "bullets" => circles(x, y, 1.2),
        "ice" => x.min(WIDE - x).min(y).min(1.0 - y) * 1.6 + nearest(x, y).0 * 2.5 + noise(x * 20.0, y * 20.0) * 0.15,
        _ => circles(x, y, 1.6),
    };
    if !mapped().any(|k| k == kind) {
        return None;
    }
    let at = |n: u32| ((n % width) as f32 + 0.5, (n / width) as f32 + 0.5);
    let all: Vec<f32> = (0..width * height).map(at).map(|(i, j)| when(i / width as f32 * WIDE, j / height as f32)).collect();
    let least = all.iter().copied().fold(f32::INFINITY, f32::min);
    let most = all.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    Some(all.iter().map(|v| ((v - least) / (most - least).max(1e-6) * 255.0).round() as u8).collect())
}

/// A map as a PNG picture that is transparent where the old wallpaper goes first.
#[cfg(target_os = "linux")]
pub fn picture(kind: &str) -> Option<Vec<u8>> {
    let (w, h) = (320, 180);
    let pixels = order(kind, w, h)?.into_iter().flat_map(|a| [255, a]).collect();
    let map = image::GrayAlphaImage::from_raw(w, h, pixels)?;
    let mut png = std::io::Cursor::new(Vec::new());
    map.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_map_goes_from_first_to_last() {
        for kind in mapped() {
            let map = order(kind, 64, 36).unwrap();
            assert_eq!((map.len(), map.iter().min(), map.iter().max()), (64 * 36, Some(&0), Some(&255)), "{kind}");
            // Neither nearly all at the start nor at the end.
            let half = map.iter().filter(|v| **v < 128).count();
            assert!((200..2100).contains(&half), "{kind}: {half}");
        }
        assert_eq!(order("fade", 4, 4), None);
        let sideways = order("fade-h", 4, 1).unwrap();
        assert_eq!(sideways, [0, 85, 170, 255]);
    }

    #[test]
    fn plasma_knows_the_same_ones() {
        let script = include_str!("../plasma/org.wallkiln.video/contents/ui/Transitions.js");
        let curtain = include_str!("../plasma/org.wallkiln.video/contents/ui/Curtain.qml");
        for (i, (kind, _)) in KINDS.iter().enumerate() {
            assert!(script.contains(&format!("\"{kind}\"")), "{kind}");
            assert_eq!(script.contains(&format!("\"{kind}\": {{")), i >= MOVES, "{kind}");
            if (1..MOVES).contains(&i) {
                assert!(curtain.contains(&format!("\"{kind}\"")), "{kind}");
            }
        }
        assert_eq!(script.matches("soft:").count(), KINDS.len() - MOVES);
    }
}
