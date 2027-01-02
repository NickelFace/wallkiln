// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! emoji.rs — letters that have colours of their own: pictures in the font (`CBDT`, `sbix`), or shapes painted over
//! each other (`COLR`, both versions).

use ab_glyph_rasterizer::{point, Point, Rasterizer};
use image::RgbaImage;
use rustybuzz::ttf_parser::colr::{ClipBox, CompositeMode, GradientExtend, GradientStopsIter, Paint, Painter};
use rustybuzz::ttf_parser::{Face, GlyphId, OutlineBuilder, RasterImageFormat, RgbaColor, Transform};

/// Larger letters are left out: a font may ask for anything.
const LARGEST: f32 = 4096.0;

/// A letter with its colours multiplied by their opacity, and how far to the right of and below the pen it begins.
pub struct Glyph {
    pub picture: RgbaImage,
    pub left: f32,
    pub top: f32,
}

/// Whether letters of the font may have colours. Letters drawn as SVG are not read.
pub fn has_colours(face: &Face) -> bool {
    let t = face.tables();
    t.colr.is_some() || t.cbdt.is_some() || t.sbix.is_some()
}

/// Draw a letter at `px` pixels per em. Nothing if it has no colours.
pub fn draw(face: &Face, id: GlyphId, px: f32) -> Option<Glyph> {
    if face.is_color_glyph(id) {
        painted(face, id, px)
    } else {
        pictured(face, id, px)
    }
}

/// A picture that lies ready in the font, in the size that is nearest from above.
fn pictured(face: &Face, id: GlyphId, px: f32) -> Option<Glyph> {
    let found = face.glyph_raster_image(id, px.ceil().clamp(1.0, 65535.0) as u16)?;
    if found.format != RasterImageFormat::PNG || found.pixels_per_em == 0 {
        return None;
    }
    let mut picture = image::load_from_memory_with_format(found.data, image::ImageFormat::Png).ok()?.to_rgba8();
    for p in picture.pixels_mut() {
        let a = p.0[3] as u32;
        (0..3).for_each(|i| p.0[i] = (p.0[i] as u32 * a / 255) as u8);
    }
    let k = px / found.pixels_per_em as f32;
    let (w, h) = (picture.width() as f32 * k, picture.height() as f32 * k);
    if !(w < LARGEST && h < LARGEST) {
        return None;
    }
    let (left, top) = (found.x as f32 * k, -(found.y as f32 * k) - h);
    let (w, h) = (w.round().max(1.0) as u32, h.round().max(1.0) as u32);
    Some(Glyph { picture: image::imageops::resize(&picture, w, h, image::imageops::FilterType::Triangle), left, top })
}

fn painted(face: &Face, id: GlyphId, px: f32) -> Option<Glyph> {
    let k = px / face.units_per_em() as f32;
    // Up in a font is down in a picture.
    let scale = Transform::new(k, 0.0, 0.0, -k, 0.0, 0.0);
    let black = RgbaColor::new(0, 0, 0, 255);
    let mut size = Artist::new(face, scale, None);
    face.paint_color_glyph(id, 0, black, &mut size)?;
    let [x0, y0, x1, y1] = size.seen;
    if !(x0 < x1 && y0 < y1 && x1 - x0 < LARGEST && y1 - y0 < LARGEST) {
        return None;
    }
    let (left, top) = (x0.floor() - 1.0, y0.floor() - 1.0);
    let (w, h) = ((x1.ceil() - left) as usize + 1, (y1.ceil() - top) as usize + 1);
    let moved = Transform::new(k, 0.0, 0.0, -k, -left, -top);
    let mut artist = Artist::new(face, moved, Some((w, h)));
    face.paint_color_glyph(id, 0, black, &mut artist)?;
    let layer = artist.layers.into_iter().next()?.0;
    let bytes = layer.iter().flatten().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect();
    Some(Glyph { picture: RgbaImage::from_raw(w as u32, h as u32, bytes)?, left, top })
}

/// Colours multiplied by their opacity.
type Layer = Vec<[f32; 4]>;

struct Artist<'f, 'a> {
    face: &'f Face<'a>,
    /// Without a size it only looks where the shapes are.
    size: Option<(usize, usize)>,
    seen: [f32; 4],
    places: Vec<Transform>,
    /// How much of every point the last shape covers.
    shape: Vec<f32>,
    clips: Vec<Vec<f32>>,
    layers: Vec<(Layer, CompositeMode)>,
}

impl<'f, 'a> Artist<'f, 'a> {
    fn new(face: &'f Face<'a>, place: Transform, size: Option<(usize, usize)>) -> Self {
        let area = size.map_or(0, |(w, h)| w * h);
        let seen = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let layers = vec![(vec![[0.0; 4]; area], CompositeMode::SourceOver)];
        Artist { face, size, seen, places: vec![place], shape: vec![0.0; area], clips: Vec::new(), layers }
    }

    fn place(&self) -> Transform {
        *self.places.last().expect("there is always the first")
    }

    /// How much of every point a shape covers.
    fn fill(&mut self, lines: impl FnOnce(&mut Shape)) -> Vec<f32> {
        let (w, h) = self.size.unwrap_or((1, 1));
        let mut shape = Shape {
            place: self.place(),
            raster: self.size.map(|_| Rasterizer::new(w, h)),
            seen: self.seen,
            first: point(0.0, 0.0),
            last: point(0.0, 0.0),
            room: point(w as f32 - 0.01, h as f32 - 0.01),
        };
        lines(&mut shape);
        shape.seen.clone_into(&mut self.seen);
        let mut cover = vec![0.0; if self.size.is_some() { w * h } else { 0 }];
        if let Some(r) = shape.raster {
            r.for_each_pixel(|i, a| cover[i] = a.clamp(0.0, 1.0));
        }
        cover
    }

    fn clip(&mut self, mut cover: Vec<f32>) {
        if let Some(outer) = self.clips.last() {
            cover.iter_mut().zip(outer).for_each(|(c, o)| *c *= o);
        }
        self.clips.push(cover);
    }
}

/// Lines of a shape, where its transform puts them.
struct Shape {
    place: Transform,
    raster: Option<Rasterizer>,
    seen: [f32; 4],
    first: Point,
    last: Point,
    room: Point,
}

impl Shape {
    fn put(&mut self, x: f32, y: f32) -> Point {
        let (x, y) = put(&self.place, x, y);
        if self.raster.is_none() {
            let [a, b, c, d] = self.seen;
            self.seen = [a.min(x), b.min(y), c.max(x), d.max(y)];
            return point(x, y);
        }
        // What was measured fits; this is for fonts that are broken.
        point(x.clamp(0.0, self.room.x), y.clamp(0.0, self.room.y))
    }
}

impl OutlineBuilder for Shape {
    fn move_to(&mut self, x: f32, y: f32) {
        self.first = self.put(x, y);
        self.last = self.first;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.put(x, y);
        if let Some(r) = &mut self.raster {
            r.draw_line(self.last, p);
        }
        self.last = p;
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, p) = (self.put(x1, y1), self.put(x, y));
        if let Some(r) = &mut self.raster {
            r.draw_quad(self.last, a, p);
        }
        self.last = p;
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, p) = (self.put(x1, y1), self.put(x2, y2), self.put(x, y));
        if let Some(r) = &mut self.raster {
            r.draw_cubic(self.last, a, b, p);
        }
        self.last = p;
    }

    fn close(&mut self) {
        if let Some(r) = &mut self.raster {
            r.draw_line(self.last, self.first);
        }
        self.last = self.first;
    }
}

fn put(t: &Transform, x: f32, y: f32) -> (f32, f32) {
    (t.a * x + t.c * y + t.e, t.b * x + t.d * y + t.f)
}

/// `b` first, then `a`.
fn joined(a: &Transform, b: &Transform) -> Transform {
    let (e, f) = put(a, b.e, b.f);
    Transform::new(a.a * b.a + a.c * b.b, a.b * b.a + a.d * b.b, a.a * b.c + a.c * b.d, a.b * b.c + a.d * b.d, e, f)
}

fn inverse(t: &Transform) -> Option<Transform> {
    let det = t.a * t.d - t.b * t.c;
    if !det.is_normal() {
        return None;
    }
    let (a, b, c, d) = (t.d / det, -t.b / det, -t.c / det, t.a / det);
    Some(Transform::new(a, b, c, d, -(a * t.e + c * t.f), -(b * t.e + d * t.f)))
}

/// The colours along a gradient, by their places.
struct Ramp {
    stops: Vec<(f32, [f32; 4])>,
    extend: GradientExtend,
}

fn plain(c: RgbaColor) -> [f32; 4] {
    [c.red, c.green, c.blue, c.alpha].map(|v| v as f32 / 255.0)
}

impl Ramp {
    fn of(stops: GradientStopsIter, extend: GradientExtend) -> Ramp {
        let mut stops: Vec<_> = stops.map(|s| (s.stop_offset, plain(s.color))).collect();
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ramp { stops, extend }
    }

    fn at(&self, t: f32) -> [f32; 4] {
        let (Some(first), Some(last)) = (self.stops.first(), self.stops.last()) else { return [0.0; 4] };
        let long = last.0 - first.0;
        let t = match self.extend {
            _ if long <= 0.0 => t,
            GradientExtend::Pad => t,
            GradientExtend::Repeat => first.0 + (t - first.0).rem_euclid(long),
            GradientExtend::Reflect => first.0 + long - ((t - first.0).rem_euclid(2.0 * long) - long).abs(),
        };
        let next = self.stops.partition_point(|s| s.0 <= t);
        if next == 0 {
            return first.1;
        }
        let Some(b) = self.stops.get(next) else { return last.1 };
        let a = &self.stops[next - 1];
        let part = (t - a.0) / (b.0 - a.0);
        std::array::from_fn(|i| a.1[i] + (b.1[i] - a.1[i]) * part)
    }
}

/// The colour a paint has at a place of the font.
fn colour_of(paint: Paint) -> Box<dyn Fn(f32, f32) -> [f32; 4]> {
    match paint {
        Paint::Solid(c) => {
            let c = plain(c);
            Box::new(move |_, _| c)
        }
        Paint::LinearGradient(g) => {
            let ramp = Ramp::of(g.stops(0, &[]), g.extend);
            // The third point says which way the lines of one colour lie.
            let (dx, dy) = (g.x1 - g.x0, g.y1 - g.y0);
            let (nx, ny) = (g.y2 - g.y0, g.x0 - g.x2);
            let n = nx * nx + ny * ny;
            let k = if n > 0.0 { (dx * nx + dy * ny) / n } else { 0.0 };
            let (vx, vy) = if n > 0.0 { (nx * k, ny * k) } else { (dx, dy) };
            let long = vx * vx + vy * vy;
            Box::new(move |x, y| if long > 0.0 { ramp.at(((x - g.x0) * vx + (y - g.y0) * vy) / long) } else { [0.0; 4] })
        }
        Paint::RadialGradient(g) => {
            let ramp = Ramp::of(g.stops(0, &[]), g.extend);
            let (cx, cy, dr) = (g.x1 - g.x0, g.y1 - g.y0, g.r1 - g.r0);
            let a = cx * cx + cy * cy - dr * dr;
            Box::new(move |x, y| {
                // The largest circle through the point, of those between and beyond the two that are given.
                let (px, py) = (x - g.x0, y - g.y0);
                let (b, c) = (px * cx + py * cy + g.r0 * dr, px * px + py * py - g.r0 * g.r0);
                let found = if a.abs() < 1e-6 {
                    [if b != 0.0 { c / (2.0 * b) } else { f32::NAN }, f32::NAN]
                } else {
                    let root = (b * b - a * c).sqrt();
                    let (one, two) = ((b + root) / a, (b - root) / a);
                    [one.max(two), one.min(two)]
                };
                found.into_iter().find(|t| g.r0 + t * dr >= 0.0).map_or([0.0; 4], |t| ramp.at(t))
            })
        }
        Paint::SweepGradient(g) => {
            let ramp = Ramp::of(g.stops(0, &[]), g.extend);
            // Kept less half a turn.
            let (from, to) = ((g.start_angle + 1.0) / 2.0, (g.end_angle + 1.0) / 2.0);
            Box::new(move |x, y| {
                let turn = ((y - g.center_y).atan2(x - g.center_x) / std::f32::consts::TAU).rem_euclid(1.0);
                if to == from {
                    return [0.0; 4];
                }
                ramp.at((turn - from) / (to - from))
            })
        }
    }
}

/// One colour over another, both multiplied by their opacity.
fn mixed(mode: CompositeMode, s: [f32; 4], d: [f32; 4]) -> [f32; 4] {
    use CompositeMode::*;
    let (sa, da) = (s[3], d[3]);
    let parts = |fs: f32, fd: f32| std::array::from_fn(|i| s[i] * fs + d[i] * fd);
    // How the colours themselves are mixed where both are.
    let blend = |f: &dyn Fn(f32, f32) -> f32| {
        let bare = |c: f32, a: f32| if a > 0.0 { c / a } else { 0.0 };
        std::array::from_fn(|i| match i {
            3 => sa + da - sa * da,
            _ => s[i] * (1.0 - da) + d[i] * (1.0 - sa) + sa * da * f(bare(s[i], sa), bare(d[i], da)),
        })
    };
    let hard = |s: f32, d: f32| if s <= 0.5 { 2.0 * s * d } else { 1.0 - 2.0 * (1.0 - s) * (1.0 - d) };
    match mode {
        Clear => [0.0; 4],
        Source => s,
        Destination => d,
        DestinationOver => parts(1.0 - da, 1.0),
        SourceIn => parts(da, 0.0),
        DestinationIn => parts(0.0, sa),
        SourceOut => parts(1.0 - da, 0.0),
        DestinationOut => parts(0.0, 1.0 - sa),
        SourceAtop => parts(da, 1.0 - sa),
        DestinationAtop => parts(1.0 - da, sa),
        Xor => parts(1.0 - da, 1.0 - sa),
        Plus => parts(1.0, 1.0).map(|v: f32| v.min(1.0)),
        Screen => blend(&|s, d| s + d - s * d),
        Overlay => blend(&|s, d| hard(d, s)),
        Darken => blend(&f32::min),
        Lighten => blend(&f32::max),
        ColorDodge => blend(&|s, d| if d <= 0.0 { 0.0 } else { (d / (1.0 - s).max(1e-6)).min(1.0) }),
        ColorBurn => blend(&|s, d| if d >= 1.0 { 1.0 } else { 1.0 - ((1.0 - d) / s.max(1e-6)).min(1.0) }),
        HardLight => blend(&hard),
        SoftLight => blend(&|s, d| {
            let root = if d <= 0.25 { ((16.0 * d - 12.0) * d + 4.0) * d } else { d.sqrt() };
            if s <= 0.5 {
                d - (1.0 - 2.0 * s) * d * (1.0 - d)
            } else {
                d + (2.0 * s - 1.0) * (root - d)
            }
        }),
        Difference => blend(&|s, d| (s - d).abs()),
        Exclusion => blend(&|s, d| s + d - 2.0 * s * d),
        Multiply => blend(&|s, d| s * d),
        // Those of hue, saturation and light are not in the fonts at hand: as usual.
        SourceOver | Hue | Saturation | Color | Luminosity => parts(1.0, 1.0 - sa),
    }
}

impl<'a> Painter<'a> for Artist<'_, 'a> {
    fn outline_glyph(&mut self, id: GlyphId) {
        let face = self.face;
        self.shape = self.fill(|shape| {
            face.outline_glyph(id, shape);
        });
    }

    fn paint(&mut self, paint: Paint<'a>) {
        let Some((w, _)) = self.size else { return };
        let Some(back) = inverse(&self.place()) else { return };
        let colour = colour_of(paint);
        // The older fonts fill the last shape, the newer ones what they cut out with it before.
        let cover = self.clips.last().unwrap_or(&self.shape);
        let Some((layer, _)) = self.layers.last_mut() else { return };
        for (i, (under, cover)) in layer.iter_mut().zip(cover).enumerate().filter(|(_, (_, c))| **c > 0.0) {
            let (x, y) = put(&back, (i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
            let [r, g, b, a] = colour(x, y);
            let a = a * cover;
            *under = mixed(CompositeMode::SourceOver, [r * a, g * a, b * a, a], *under);
        }
    }

    fn push_clip(&mut self) {
        let cover = self.shape.clone();
        self.clip(cover);
    }

    fn push_clip_box(&mut self, b: ClipBox) {
        // It only says that nothing lies outside, and is no shape to measure.
        let seen = self.seen;
        let cover = self.fill(|s| {
            s.move_to(b.x_min, b.y_min);
            s.line_to(b.x_max, b.y_min);
            s.line_to(b.x_max, b.y_max);
            s.line_to(b.x_min, b.y_max);
            s.close();
        });
        if self.size.is_none() {
            self.seen = seen;
        }
        // Parts of points at its edges would be cut twice, by it and by the shapes.
        self.clip(cover.into_iter().map(|c| if c > 0.0 { 1.0 } else { 0.0 }).collect());
    }

    fn pop_clip(&mut self) {
        self.clips.pop();
    }

    fn push_layer(&mut self, mode: CompositeMode) {
        let area = self.shape.len();
        self.layers.push((vec![[0.0; 4]; area], mode));
    }

    fn pop_layer(&mut self) {
        if self.layers.len() < 2 {
            return;
        }
        let Some((top, mode)) = self.layers.pop() else { return };
        let Some((under, _)) = self.layers.last_mut() else { return };
        for (i, (d, s)) in under.iter_mut().zip(top).enumerate() {
            // What is outside of the cut stays.
            let inside = self.clips.last().is_none_or(|c| c[i] > 0.0);
            if inside {
                *d = mixed(mode, s, *d);
            }
        }
    }

    fn push_transform(&mut self, t: Transform) {
        self.places.push(joined(&self.place(), &t));
    }

    fn pop_transform(&mut self) {
        if self.places.len() > 1 {
            self.places.pop();
        }
    }
}
