// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! text.rs — draw the text layers of a scene into pictures.

use std::ops::Range;

use ab_glyph::{Font as _, FontVec, PxScale, ScaleFont};
use image::RgbaImage;
use rustybuzz::ttf_parser::GlyphId;
use unicode_bidi::{BidiClass, BidiInfo, Level};
use unicode_properties::{EmojiStatus, UnicodeEmoji};
use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;

use crate::emoji;

/// Wallpaper Engine renders a font's points at 300 dots per inch.
pub const PIXELS_PER_POINT: f32 = 300.0 / 72.0;
/// Larger pictures than this are drawn smaller and enlarged.
const LARGEST: f32 = 4096.0;

/// How a text layer is set.
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub text: String,
    /// Name of the font file in the scene.
    pub font: String,
    pub points: f32,
    /// `left`, `center` or `right`: which side the lines share.
    pub align: String,
    /// Between letters and between lines, in scene units.
    pub spacing: [f32; 2],
    /// Lines are broken to this width.
    pub width: Option<f32>,
    pub rows: Option<usize>,
    pub ellipsis: bool,
    /// Lines that were broken are stretched to `width`.
    pub justify: bool,
}

/// What is drawn around and behind the letters. Sizes are in points of Wallpaper Engine's picture of a font
/// (see `EM`), so they grow with the letters.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Looks {
    /// Its width and colour.
    pub outline: Option<(f32, [f32; 3])>,
    pub blur: Option<f32>,
    pub shadow: Option<Shadow>,
    pub background: Option<[f32; 3]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shadow {
    pub size: f32,
    pub opacity: f32,
    pub color: [f32; 3],
    /// To the right and down.
    pub offset: [f32; 2],
}

/// Wallpaper Engine draws every letter once, at one size, and takes the effects from that picture. How large the em
/// square is there it does not say: this is a guess.
const EM: f32 = 64.0;

impl Looks {
    /// Whether the picture has colours of its own.
    pub fn is_plain(&self) -> bool {
        *self == Looks::default()
    }

    /// The room the effects need around the letters, in scene units.
    pub fn room(&self, points: f32) -> f32 {
        let outline = self.outline.as_ref().map_or(0.0, |o| o.0.max(0.0));
        let blur = self.blur.unwrap_or(0.0).max(0.0);
        let shadow = self.shadow.as_ref().map_or(0.0, |s| s.size.max(0.0) + s.offset[0].abs().max(s.offset[1].abs()));
        (outline + blur.max(shadow)) * points * PIXELS_PER_POINT / EM
    }
}

/// A font file that is read.
pub struct Font {
    /// What puts the letters together. Its bytes are those of `shapes`.
    face: rustybuzz::Face<'static>,
    shapes: FontVec,
    coloured: bool,
}

impl Font {
    pub fn read(data: Vec<u8>, index: u32) -> Option<Font> {
        let shapes = FontVec::try_from_vec_and_index(data, index).ok()?;
        let bytes = shapes.as_slice();
        // SAFETY: the bytes are on the heap, where they stay when `shapes` moves, and nothing changes them. `face` never
        // leaves the font, and is dropped before them.
        let bytes: &'static [u8] = unsafe { std::slice::from_raw_parts(bytes.as_ptr(), bytes.len()) };
        let face = rustybuzz::Face::from_slice(bytes, index)?;
        let coloured = emoji::has_colours(&face);
        Some(Font { face, shapes, coloured })
    }

    fn has(&self, c: char) -> bool {
        self.shapes.glyph_id(c).0 != 0
    }

    /// Whether it can show one sign, which may be a letter and the marks on it.
    fn shows(&self, sign: &str) -> bool {
        // A letter and a mark may be one letter of the font.
        let together = || {
            let mut text = rustybuzz::UnicodeBuffer::new();
            text.push_str(sign);
            text.guess_segment_properties();
            rustybuzz::shape(&self.face, &[], text).glyph_infos().iter().all(|g| g.glyph_id != 0)
        };
        sign.chars().filter(|c| !is_silent(*c)).all(|c| self.has(c)) || sign.chars().nth(1).is_some() && together()
    }
}

/// Signs that only say how others look: fonts need not have them.
fn is_silent(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}')
}

/// Whether a sign is shown as a picture with colours: those that usually are, and those that ask for it.
fn is_picture(sign: &str) -> bool {
    let usual = |c: char| {
        use EmojiStatus::*;
        matches!(c.emoji_status(), EmojiPresentation | EmojiPresentationAndModifierBase | EmojiPresentationAndModifierAndEmojiComponent)
            || ('\u{1f1e6}'..='\u{1f1ff}').contains(&c)
    };
    !sign.contains('\u{fe0e}') && (sign.contains('\u{fe0f}') || sign.chars().next().is_some_and(usual))
}

/// The signs of a text that none of the fonts has: letters, and whether there are pictures among them.
pub fn lacks(text: &str, fonts: &Fonts) -> (String, bool) {
    let (mut letters, mut pictures) = (String::new(), false);
    for sign in text.graphemes(true).filter(|s| !s.chars().all(|c| c.is_whitespace() || is_silent(c))) {
        match is_picture(sign) {
            true if !fonts.0.iter().any(|f| f.coloured && f.shows(sign)) => pictures = true,
            false if !fonts.0.iter().any(|f| f.shows(sign)) => letters.push_str(sign),
            _ => {}
        }
    }
    (letters, pictures)
}

/// The font to use for every letter: the first that has it. Pictures come from one with colours, if there is one.
pub struct Fonts<'a>(pub Vec<&'a Font>);

/// A letter of a font, where the line has it. Lengths are in scene units.
struct Glyph {
    font: usize,
    id: u16,
    /// From the pen to where it is drawn: right and up.
    shift: [f32; 2],
    advance: f32,
    /// Where the sign it belongs to begins in the line.
    sign: usize,
}

impl Fonts<'_> {
    /// Which font shows a sign.
    fn of(&self, sign: &str) -> usize {
        let find = |f: &dyn Fn(&Font) -> bool| self.0.iter().position(|font| f(font));
        let picture = is_picture(sign);
        // The scene's own font may have drawn its own, unless the text asks for colours.
        let own = (!sign.contains('\u{fe0f}')).then(|| self.0.first().filter(|f| f.shows(sign)).map(|_| 0)).flatten();
        own.or_else(|| picture.then(|| find(&|f| f.coloured && f.shows(sign))).flatten())
            .or_else(|| find(&|f| !f.coloured && f.shows(sign)))
            .or_else(|| find(&|f| f.shows(sign)))
            .or_else(|| sign.chars().next().and_then(|c| find(&|f| f.has(c))))
            .unwrap_or(0)
    }

    fn width(&self, text: &str, rtl: bool, px: f32, spacing: f32) -> f32 {
        let glyphs = self.shape(text, rtl, px, spacing != 0.0);
        glyphs.iter().map(|g| g.advance).sum::<f32>() + gaps(&glyphs) as f32 * spacing
    }

    /// The letters of a line from left to right, as HarfBuzz puts them together: joined, closer together, or one for
    /// several. `rtl`: the line as a whole goes from right to left. `apart`: there is room between the letters.
    fn shape(&self, line: &str, rtl: bool, px: f32, apart: bool) -> Vec<Glyph> {
        let base = if rtl { Level::rtl() } else { Level::ltr() };
        // Parts that go one way, from left to right.
        let mut ways: Vec<(Range<usize>, bool)> = Vec::new();
        if rtl || line.chars().any(|c| c >= '\u{590}') {
            let found = BidiInfo::new(line, Some(base));
            for p in &found.paragraphs {
                let (levels, runs) = found.visual_runs(p, p.range.clone());
                ways.extend(runs.into_iter().map(|r| (r.clone(), levels[r.start].is_rtl())));
            }
        } else if !line.is_empty() {
            ways.push((0..line.len(), false));
        }
        let mut out = Vec::new();
        for (way, back) in ways {
            // Parts with one font and one script.
            let mut parts: Vec<(Range<usize>, usize, Script)> = Vec::new();
            for (at, sign) in line[way.clone()].grapheme_indices(true) {
                let range = way.start + at..way.start + at + sign.len();
                let script = sign.chars().map(|c| c.script()).find(|s| !matches!(s, Script::Common | Script::Inherited | Script::Unknown));
                let font = match parts.last() {
                    // Spaces and signs that no font needs to have do not part a word.
                    Some(p) if sign.chars().all(is_silent) => p.1,
                    _ => self.of(sign),
                };
                match parts.last_mut() {
                    Some(p) if p.1 == font && (script.is_none() || p.2 == Script::Common || script == Some(p.2)) => {
                        p.0.end = range.end;
                        p.2 = script.unwrap_or(p.2);
                    }
                    _ => parts.push((range, font, script.unwrap_or(Script::Common))),
                }
            }
            if back {
                parts.reverse();
            }
            for (range, font, script) in parts {
                self.shape_part(line, range, font, script, back, px, apart, &mut out);
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn shape_part(
        &self,
        line: &str,
        range: Range<usize>,
        font: usize,
        script: Script,
        back: bool,
        px: f32,
        apart: bool,
        out: &mut Vec<Glyph>,
    ) {
        use rustybuzz::ttf_parser::Tag;
        let used = self.0[font];
        let mut text = rustybuzz::UnicodeBuffer::new();
        text.set_pre_context(&line[..range.start]);
        text.push_str(&line[range.clone()]);
        text.set_post_context(&line[range.end..]);
        text.set_direction(if back { rustybuzz::Direction::RightToLeft } else { rustybuzz::Direction::LeftToRight });
        let tag = <[u8; 4]>::try_from(script.short_name().as_bytes())
            .ok()
            .and_then(|t| rustybuzz::Script::from_iso15924_tag(Tag::from_bytes(&t)));
        if let Some(tag) = tag {
            text.set_script(tag);
        }
        // Several letters drawn as one cannot be set apart.
        let off = [b"liga", b"clig"].map(|t| rustybuzz::Feature::new(Tag::from_bytes(t), 0, ..));
        let shaped = rustybuzz::shape(&used.face, if apart { &off } else { &[] }, text);
        let scaled = used.shapes.as_scaled(scale(&used.shapes, px));
        let unit = scaled.h_scale_factor();
        for (info, at) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            out.push(Glyph {
                font,
                id: info.glyph_id as u16,
                shift: [at.x_offset, at.y_offset].map(|v| v as f32 * unit),
                advance: at.x_advance as f32 * unit,
                sign: range.start + info.cluster as usize,
            });
        }
    }
}

/// How many gaps there are between the signs of a line.
fn gaps(glyphs: &[Glyph]) -> usize {
    glyphs.windows(2).filter(|w| w[0].sign != w[1].sign).count()
}

/// `px` is the size of the em square; ab_glyph wants the height of a line.
fn scale(font: &FontVec, px: f32) -> PxScale {
    PxScale::from(px * font.height_unscaled() / font.units_per_em().unwrap_or(1000.0))
}

/// A line of a text.
#[derive(Debug, PartialEq)]
struct Line {
    text: String,
    /// It goes on in the next one.
    broken: bool,
    /// It goes from right to left, as its first letter says.
    rtl: bool,
}

fn lines(style: &Style, fonts: &Fonts, px: f32) -> Vec<Line> {
    let mut out = Vec::new();
    for line in style.text.lines() {
        let way = |c: char| match unicode_bidi::bidi_class(c) {
            BidiClass::L => Some(false),
            BidiClass::R | BidiClass::AL => Some(true),
            _ => None,
        };
        let rtl = line.chars().find_map(way).unwrap_or(false);
        let Some(limit) = style.width.filter(|w| *w > 0.0) else {
            out.push(Line { text: line.to_owned(), broken: false, rtl });
            continue;
        };
        let mut now = String::new();
        for word in line.split_inclusive(' ') {
            if !now.is_empty() && fonts.width(&(now.clone() + word.trim_end()), rtl, px, style.spacing[0]) > limit {
                out.push(Line { text: std::mem::take(&mut now).trim_end().to_owned(), broken: true, rtl });
            }
            now.push_str(word);
        }
        out.push(Line { text: now, broken: false, rtl });
    }
    if let Some(rows) = style.rows.filter(|r| *r > 0 && *r < out.len()) {
        out.truncate(rows);
        if style.ellipsis {
            if let Some(last) = out.last_mut() {
                last.text.push('…');
            }
        }
    }
    out
}

/// Where a letter is in the picture of its text (left, top, right, bottom; 0..1), and whether it is a space.
pub type Letter = ([f32; 4], bool);

/// A text that is drawn.
pub struct Drawn {
    /// White, and its alpha is the letters.
    pub picture: RgbaImage,
    /// In scene units.
    pub size: [f32; 2],
    pub letters: Vec<Letter>,
    /// The letters with colours of their own, multiplied by their opacity. They are in `picture` too.
    pub coloured: Option<RgbaImage>,
}

/// `zoom` is how many pixels a scene unit should get, `padding` the empty room around the text in scene units.
pub fn draw(style: &Style, fonts: &Fonts, zoom: f32, padding: [f32; 2]) -> Option<Drawn> {
    if fonts.0.is_empty() {
        return None;
    }
    let px = style.points * PIXELS_PER_POINT;
    let first = &fonts.0[0].shapes;
    let main = first.as_scaled(scale(first, px));
    let step = main.height() + main.line_gap() + style.spacing[1];
    let apart = style.spacing[0];
    let is_space = |line: &str, g: &Glyph| line[g.sign..].starts_with(' ');
    let wide = |glyphs: &[Glyph]| glyphs.iter().map(|g| g.advance).sum::<f32>() + gaps(glyphs) as f32 * apart;
    // The letters of each line, how wide they are, and how much wider its spaces get.
    let rows: Vec<(String, Vec<Glyph>, f32, f32)> = lines(style, fonts, px)
        .into_iter()
        .map(|l| {
            let glyphs = fonts.shape(&l.text, l.rtl, px, apart != 0.0);
            let width = wide(&glyphs);
            let spaces = glyphs.iter().filter(|g| is_space(&l.text, g)).count();
            let stretch = match style.width.filter(|_| style.justify && l.broken && spaces > 0) {
                Some(limit) => (limit - width).max(0.0) / spaces as f32,
                None => 0.0,
            };
            (l.text, glyphs, width + stretch * spaces as f32, stretch)
        })
        .collect();
    let text_w = rows.iter().map(|r| r.2).fold(0.0, f32::max);
    let (w, h) = (text_w + 2.0 * padding[0], step * rows.len().max(1) as f32 + 2.0 * padding[1]);
    let zoom = zoom.min(LARGEST / w.max(h).max(1.0));
    let (pw, ph) = ((w * zoom).ceil().max(1.0) as u32, (h * zoom).ceil().max(1.0) as u32);
    let mut picture = RgbaImage::from_pixel(pw, ph, image::Rgba([255, 255, 255, 0]));
    let mut coloured: Option<RgbaImage> = None;
    let mut letters: Vec<Letter> = Vec::new();
    for (row, (line, glyphs, width, stretch)) in rows.iter().enumerate() {
        let free = text_w - width;
        let mut x = padding[0]
            + match style.align.as_str() {
                "left" => 0.0,
                "right" => free,
                _ => free / 2.0,
            };
        let base = padding[1] + step * row as f32 + main.line_gap() / 2.0 + main.ascent();
        let top = padding[1] + step * row as f32;
        for (i, sign) in glyphs.chunk_by(|a, b| a.sign == b.sign).enumerate() {
            if i > 0 {
                x += apart;
            }
            let left = x;
            for g in sign {
                let font = fonts.0[g.font];
                let at = ab_glyph::point((x + g.shift[0]) * zoom, (base - g.shift[1]) * zoom);
                x += g.advance;
                if let Some(own) = font.coloured.then(|| emoji::draw(&font.face, GlyphId(g.id), px * zoom)).flatten() {
                    let onto = coloured.get_or_insert_with(|| RgbaImage::new(pw, ph));
                    lay(onto, &own.picture, (at.x + own.left).round() as i64, (at.y + own.top).round() as i64);
                    continue;
                }
                let glyph = ab_glyph::GlyphId(g.id).with_scale_and_position(scale(&font.shapes, px * zoom), at);
                if let Some(shape) = font.shapes.outline_glyph(glyph) {
                    let b = shape.px_bounds();
                    shape.draw(|gx, gy, cover| {
                        let (gx, gy) = (b.min.x as i64 + gx as i64, b.min.y as i64 + gy as i64);
                        if gx >= 0 && gy >= 0 && gx < pw as i64 && gy < ph as i64 {
                            let a = &mut picture.get_pixel_mut(gx as u32, gy as u32).0[3];
                            *a = (*a).max((cover.clamp(0.0, 1.0) * 255.0) as u8);
                        }
                    });
                }
            }
            if is_space(line, &sign[0]) {
                x += stretch;
            }
            let space = line[sign[0].sign..].chars().next().is_some_and(char::is_whitespace);
            letters.push(([left / w, top / h, x / w, (top + step) / h], space));
        }
    }
    if let Some(own) = &coloured {
        for (p, c) in picture.pixels_mut().zip(own.pixels()) {
            p.0[3] = (c.0[3] as u32 + p.0[3] as u32 * (255 - c.0[3] as u32) / 255) as u8;
        }
    }
    Some(Drawn { picture, size: [w, h], letters, coloured })
}

/// Lay one picture over another, both with colours multiplied by their opacity.
fn lay(onto: &mut RgbaImage, top: &RgbaImage, x: i64, y: i64) {
    for (i, j, p) in top.enumerate_pixels() {
        let (x, y) = (x + i as i64, y + j as i64);
        if x >= 0 && y >= 0 && x < onto.width() as i64 && y < onto.height() as i64 {
            let under = onto.get_pixel_mut(x as u32, y as u32);
            let rest = 255 - p.0[3] as u32;
            under.0 = std::array::from_fn(|c| (p.0[c] as u32 + under.0[c] as u32 * rest / 255).min(255) as u8);
        }
    }
}

/// The parts of a text that keep their shape along a path: letters, or whole `words`.
pub fn pieces(letters: &[Letter], words: bool) -> Vec<[f32; 4]> {
    let same = |a: &Letter, b: &Letter| words && !a.1 && !b.1 && a.0[1] == b.0[1];
    letters
        .chunk_by(same)
        .filter(|c| !c[0].1)
        .map(|c| {
            let ([left, top, ..], [_, _, right, bottom]) = (c[0].0, c[c.len() - 1].0);
            [left, top, right, bottom]
        })
        .collect()
}

/// How far every point is from the edge of the letters, in pixels, more than 0 inside. The cover of the edge's own
/// pixels says where in them it runs.
fn distances(picture: &RgbaImage) -> Vec<f32> {
    let (w, h) = (picture.width() as usize, picture.height() as usize);
    let cover: Vec<f32> = picture.pixels().map(|p| p.0[3] as f32 / 255.0).collect();
    let far = ((w + h) * (w + h)) as f32;
    let field = |inside: bool| {
        let start = |a: &f32| {
            let a = if inside { 1.0 - a } else { *a };
            if a <= 0.0 {
                far
            } else {
                (0.5 - a).max(0.0).powi(2)
            }
        };
        let mut d: Vec<f32> = cover.iter().map(start).collect();
        for x in 0..w {
            let column: Vec<f32> = (0..h).map(|y| d[y * w + x]).collect();
            for (y, v) in nearest(&column).into_iter().enumerate() {
                d[y * w + x] = v;
            }
        }
        for row in d.chunks_mut(w) {
            let new = nearest(row);
            row.copy_from_slice(&new);
        }
        d
    };
    let (outer, inner) = (field(false), field(true));
    outer.iter().zip(&inner).map(|(o, i)| i.sqrt() - o.sqrt()).collect()
}

/// For every place the least of `f[i] + (place - i)²` (Felzenszwalb and Huttenlocher).
fn nearest(f: &[f32]) -> Vec<f32> {
    let mut hulls: Vec<(usize, f32)> = Vec::with_capacity(f.len());
    let height = |i: usize| f[i] as f64 + (i * i) as f64;
    for q in 0..f.len() {
        loop {
            let Some(&(last, from)) = hulls.last() else {
                hulls.push((q, f32::NEG_INFINITY));
                break;
            };
            let meet = ((height(q) - height(last)) / (2 * (q - last)) as f64) as f32;
            if meet > from {
                hulls.push((q, meet));
                break;
            }
            hulls.pop();
        }
    }
    let mut at = 0;
    (0..f.len())
        .map(|x| {
            while at + 1 < hulls.len() && hulls[at + 1].1 < x as f32 {
                at += 1;
            }
            let i = hulls[at].0;
            f[i] + (x as f32 - i as f32).powi(2)
        })
        .collect()
}

/// Colour the letters and add what `looks` asks for, the way the `font` shader of Wallpaper Engine does.
/// `coloured` has the letters with colours of their own. `em` is the size of the em square in pixels, `inner` the room
/// at the edges the background leaves free.
pub fn dress(picture: &mut RgbaImage, coloured: Option<&RgbaImage>, looks: &Looks, color: [f32; 3], em: f32, inner: f32) {
    let unit = em / EM;
    let (w, h) = (picture.width() as usize, picture.height() as usize);
    let field = if looks.outline.is_some() || looks.blur.is_some() || looks.shadow.is_some() { distances(picture) } else { Vec::new() };
    // How much of a point is covered by letters grown by `wider` and blurred.
    let cover = |distance: f32, wider: f32, blur: f32| {
        if blur > 0.5 {
            let t = ((distance + wider + blur) / (2.0 * blur)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        } else {
            (distance + wider + 0.5).clamp(0.0, 1.0)
        }
    };
    let over = |top: ([f32; 3], f32), under: ([f32; 3], f32)| {
        let a = top.1 + under.1 * (1.0 - top.1);
        if a <= 0.0 {
            return (under.0, 0.0);
        }
        (std::array::from_fn(|i| (top.0[i] * top.1 + under.0[i] * under.1 * (1.0 - top.1)) / a), a)
    };
    let blur = looks.blur.unwrap_or(0.0) * unit;
    let wider = looks.outline.map_or(0.0, |o| o.0 * unit);
    // Between points, as the picture is moved by parts of one.
    let shadow_at = |x: f32, y: f32| {
        let at = |x: f32, y: f32| field[(y.clamp(0.0, h as f32 - 1.0) as usize) * w + x.clamp(0.0, w as f32 - 1.0) as usize];
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let (x, y) = (x.floor(), y.floor());
        (at(x, y) * (1.0 - fx) + at(x + 1.0, y) * fx) * (1.0 - fy) + (at(x, y + 1.0) * (1.0 - fx) + at(x + 1.0, y + 1.0) * fx) * fy
    };
    for (i, p) in picture.pixels_mut().enumerate() {
        let (x, y) = ((i % w) as f32, (i / w) as f32);
        let plain = p.0[3] as f32 / 255.0;
        let color = coloured.map_or(color, |own| own_color(own, i % w, i / w, color, plain));
        let fill = if looks.blur.is_some() { cover(field[i], 0.0, blur) } else { plain };
        let mut now = match looks.outline {
            Some((_, line)) => (std::array::from_fn(|c| line[c] + (color[c] - line[c]) * fill), cover(field[i], wider, blur).max(fill)),
            None => (color, fill),
        };
        if let Some(s) = &looks.shadow {
            let d = shadow_at(x - s.offset[0] * unit, y - s.offset[1] * unit);
            now = over(now, (s.color, (s.opacity * cover(d, wider, s.size * unit)).clamp(0.0, 1.0)));
        }
        if let Some(back) = looks.background {
            let inside = x + 0.5 >= inner && y + 0.5 >= inner && x + 0.5 <= w as f32 - inner && y + 0.5 <= h as f32 - inner;
            now = over(now, (back, inside as u8 as f32));
        }
        let [r, g, b] = now.0.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
        p.0 = [r, g, b, (now.1 * 255.0).round() as u8];
    }
}

/// The colour at a point of a text that has letters with colours of their own, as opaque as `all`.
fn own_color(own: &RgbaImage, x: usize, y: usize, color: [f32; 3], all: f32) -> [f32; 3] {
    let at = |x: usize, y: usize| own.get_pixel_checked(x as u32, y as u32).map_or([0.0; 4], |p| p.0.map(|v| v as f32 / 255.0));
    let [r, g, b, a] = at(x, y);
    if a > 0.0 {
        let rest = (all - a).max(0.0);
        return std::array::from_fn(|i| ([r, g, b][i] + color[i] * rest) / (a + rest));
    }
    if all > 0.0 {
        return color;
    }
    // Next to them their colour goes on, or the edge would shine in that of the text when the picture is resized.
    let near = [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)].map(|(x, y)| at(x, y));
    near.into_iter().find(|n| n[3] > 0.0).map_or(color, |[r, g, b, a]| [r, g, b].map(|c| (c / a).min(1.0)))
}

/// The font of this computer with coloured pictures.
pub fn picture_font() -> Option<Font> {
    #[cfg(windows)]
    let found = read_font(&std::path::Path::new(r"C:\Windows\Fonts").join("seguiemj.ttf"), 0);
    #[cfg(not(windows))]
    let found = ask_for("emoji:charset=1f600:color=true");
    found.filter(|f| f.coloured)
}

/// A font of this computer that has most of `letters`, which the scene's font lacks.
pub fn system_font(letters: &str) -> Option<Font> {
    #[cfg(windows)]
    let found = {
        // Latin and Chinese, Korean, Japanese, the languages of India, signs, and one that is always there.
        const NAMES: [&str; 7] = ["msyh.ttc", "malgun.ttf", "YuGothM.ttc", "Nirmala.ttc", "seguisym.ttf", "segoeui.ttf", "arial.ttf"];
        let fonts = NAMES.iter().filter_map(|n| read_font(&std::path::Path::new(r"C:\Windows\Fonts").join(n), 0));
        let lacks = |f: &Font| letters.chars().filter(|c| !f.has(*c)).count();
        let mut best: Option<(usize, Font)> = None;
        for f in fonts {
            let n = lacks(&f);
            if best.as_ref().is_none_or(|b| n < b.0) {
                best = Some((n, f));
            }
            if n == 0 {
                break;
            }
        }
        best.map(|b| b.1)
    };
    #[cfg(not(windows))]
    let found = {
        // By the letters themselves: asked for a language, it may give the font of another one.
        let codes: std::collections::BTreeSet<u32> = letters.chars().take(64).map(u32::from).collect();
        let codes: Vec<String> = codes.iter().map(|c| format!("{c:x}")).collect();
        let pattern = if codes.is_empty() { "sans-serif".into() } else { format!("sans-serif:charset={}", codes.join(" ")) };
        ask_for(&pattern)
    };
    found
}

#[cfg(not(windows))]
fn ask_for(pattern: &str) -> Option<Font> {
    let out = std::process::Command::new("fc-match").args(["-f", "%{file}\n%{index}", pattern]).output().ok()?;
    let out = String::from_utf8(out.stdout).ok()?;
    let (path, index) = out.split_once('\n')?;
    // Above these bits is which style of a font with many it is.
    read_font(std::path::Path::new(path), index.trim().parse::<u32>().unwrap_or(0) & 0xffff)
}

fn read_font(path: &std::path::Path, index: u32) -> Option<Font> {
    Font::read(std::fs::read(path).ok()?, index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(text: &str) -> Style {
        Style {
            text: text.into(),
            font: String::new(),
            points: 24.0,
            align: "center".into(),
            spacing: [0.0; 2],
            width: None,
            rows: None,
            ellipsis: false,
            justify: false,
        }
    }

    #[test]
    fn the_system_has_a_font_for_the_letters() {
        let letters = "\u{62b9}\u{53bb}\u{6211}";
        let Some(font) = system_font(letters) else { return };
        // A computer may have none with Chinese, then there is nothing to compare.
        #[cfg(not(windows))]
        if std::process::Command::new("fc-list").arg(":charset=62b9 53bb 6211").output().is_ok_and(|o| !o.stdout.is_empty()) {
            assert!(letters.chars().all(|c| font.has(c)));
        }
        let _ = font;
    }

    #[test]
    fn text_gets_the_size_wallpaper_engine_gives_it() {
        let Some(font) = system_font("12:34") else { return };
        let shapes = &font.shapes;
        let em = (shapes.height_unscaled() + shapes.line_gap_unscaled()) / shapes.units_per_em().unwrap();
        let fonts = Fonts(vec![&font]);
        let Drawn { picture: one, size, coloured, .. } = draw(&style("12:34"), &fonts, 0.5, [10.0, 20.0]).unwrap();
        assert!(coloured.is_none());
        assert!((size[1] - (100.0 * em + 40.0)).abs() < 0.5, "{size:?}");
        assert_eq!(one.height(), (size[1] * 0.5).ceil() as u32);
        assert!(one.pixels().any(|p| p.0[3] > 200));
        // The room around the text stays empty.
        assert!(one.enumerate_pixels().filter(|(x, _, _)| *x < 4).all(|(_, _, p)| p.0[3] == 0));
        let two = draw(&style("12:34\n56"), &fonts, 0.5, [10.0, 20.0]).unwrap().size;
        assert_eq!(two[0], size[0]);
        assert!((two[1] - size[1] - 100.0 * em).abs() < 0.5);
    }

    #[test]
    fn long_text_is_broken_and_cut() {
        let Some(font) = system_font("12:34") else { return };
        let fonts = Fonts(vec![&font]);
        let mut s = style("one two three four five six");
        s.width = Some(fonts.width("one two three", false, 100.0, 0.0) + 1.0);
        let cut = |text: &str| Line { text: text.into(), broken: true, rtl: false };
        assert_eq!(lines(&s, &fonts, 100.0)[0], cut("one two three"));
        s.rows = Some(1);
        s.ellipsis = true;
        assert_eq!(lines(&s, &fonts, 100.0), vec![cut("one two three…")]);
        // Stretched, the broken line is as wide as it may be.
        (s.rows, s.justify) = (None, true);
        s.width = s.width.map(|w| w + 30.0);
        assert!((draw(&s, &fonts, 0.5, [0.0; 2]).unwrap().size[0] - s.width.unwrap()).abs() < 0.1);
    }

    /// Latin letters stand where they stood before they were put together by rustybuzz: after one another.
    #[test]
    fn latin_letters_follow_one_another() {
        let Some(font) = system_font("12:34") else { return };
        let fonts = Fonts(vec![&font]);
        let scaled = font.shapes.as_scaled(scale(&font.shapes, 100.0));
        let mut x = 0.0;
        for (g, c) in fonts.shape("12:34", false, 100.0, false).iter().zip("12:34".chars()) {
            let id = font.shapes.glyph_id(c);
            assert_eq!((g.id, g.shift), (id.0, [0.0; 2]));
            assert!((g.advance - scaled.h_advance(id)).abs() < 1e-3);
            x += g.advance;
        }
        assert!((fonts.width("12:34", false, 100.0, 5.0) - x - 20.0).abs() < 1e-3);
    }

    #[test]
    fn what_needs_a_picture() {
        for yes in ["😀", "❤\u{fe0f}", "🇦🇺", "👨\u{200d}👩\u{200d}👧", "1\u{fe0f}\u{20e3}", "👍🏽"] {
            assert!(is_picture(yes) && yes.graphemes(true).count() == 1, "{yes}");
        }
        for no in ["a", "1", "❤", "#", "é", "😀\u{fe0e}", "م", "→"] {
            assert!(!is_picture(no), "{no}");
        }
    }

    #[test]
    fn joined_letters_go_from_right_to_left() {
        let text = "سلام 12";
        let Some(font) = system_font(text).filter(|f| f.shows("س") && f.shows("م")) else { return };
        let fonts = Fonts(vec![&font]);
        let glyphs = fonts.shape(text, true, 100.0, false);
        // The number stays readable, at the left; the first letter is at the right.
        assert_eq!(&text[glyphs[0].sign..][..1], "1");
        assert_eq!(glyphs.last().unwrap().sign, 0);
        // The letters have other shapes than alone.
        assert_ne!(glyphs.last().unwrap().id, font.shapes.glyph_id('س').0);
        let all = lines(&style("12 سلام\nabc سلام\n12"), &fonts, 100.0);
        assert_eq!(all.iter().map(|l| l.rtl).collect::<Vec<_>>(), [true, false, false]);
    }

    const FAMILY: &str = "👨\u{200d}👩\u{200d}👧";

    /// The font of `tests/fonts`: a yellow face, and a green square for a family.
    fn signs() -> Font {
        Font::read(include_bytes!("../tests/fonts/signs.ttf").to_vec(), 0).unwrap()
    }

    /// How many solid points of each letter of a drawn text there are, and how many of them have the colour asked for.
    fn points_of(text: &str, fonts: &Fonts, letter: usize, wanted: &dyn Fn([u8; 4]) -> bool) -> (usize, usize) {
        let Drawn { mut picture, letters, coloured, .. } = draw(&style(text), fonts, 0.5, [10.0; 2]).unwrap();
        dress(&mut picture, coloured.as_ref(), &Looks::default(), [0.0, 0.0, 1.0], 50.0, 0.0);
        let [from, to] = [0, 2].map(|i| (letters[letter].0[i] * picture.width() as f32) as u32);
        let solid = picture.enumerate_pixels().filter(|(x, _, p)| (from..to).contains(x) && p.0[3] == 255);
        solid.fold((0, 0), |(all, some), (_, _, p)| (all + 1, some + wanted(p.0) as usize))
    }

    #[test]
    fn emojis_keep_their_colours() {
        let signs = signs();
        assert!(signs.coloured);
        let fonts = Fonts(vec![&signs]);
        assert_eq!(lacks("A😀", &fonts), (String::new(), false));
        assert_eq!(lacks("B😃", &fonts), ("B".into(), true));
        // A family is one letter.
        let family = fonts.shape(FAMILY, false, 100.0, false);
        assert_eq!((family.len(), family[0].advance), (1, 100.0));
        // Letters have the colour of the text, pictures their own.
        let (all, blue) = points_of("A😀", &fonts, 0, &|p| p == [0, 0, 255, 255]);
        assert!(all > 0 && blue == all, "{blue} of {all}");
        let (all, yellow) = points_of("A😀", &fonts, 1, &|p| p == [255, 204, 0, 255]);
        let (_, black) = points_of("A😀", &fonts, 1, &|p| p == [0, 0, 0, 255]);
        assert!(yellow > all * 8 / 10 && black > 0, "{yellow} and {black} of {all}");
        let (all, green) = points_of(FAMILY, &fonts, 0, &|p| p == [0, 153, 0, 255]);
        assert!(green > all * 9 / 10, "{green} of {all}");
    }

    /// The same with the fonts of this computer, which differ.
    #[test]
    fn this_computer_shows_emojis_in_colour() {
        let (Some(font), Some(own)) = (system_font("A"), picture_font()) else {
            eprintln!("skipped: this computer has no font with coloured emojis");
            return;
        };
        let fonts = Fonts(vec![&font, &own]);
        assert_eq!(lacks("A😀", &fonts), (String::new(), false));
        // A font of letters may have a face without colours, as DejaVu Sans does. One with colours is still asked for.
        assert_eq!(lacks("A😀", &Fonts(vec![&font])).1, !(font.coloured && font.shows("😀")));
        // A family is one sign. Most fonts have one picture for it. Segoe UI Emoji puts it together from the people.
        let wide = |text: &str| fonts.shape(text, false, 100.0, false).iter().map(|g| g.advance).sum::<f32>();
        let family = fonts.shape(FAMILY, false, 100.0, false);
        let told: Vec<_> = family.iter().map(|g| (g.id, g.advance, g.shift, g.sign)).collect();
        assert!(family.iter().all(|g| g.font == 1) && gaps(&family) == 0, "{told:?}");
        assert!(wide(FAMILY) < 2.0 * wide("👨\u{fe0f}"), "{told:?}, one: {}", wide("👨\u{fe0f}"));
        // The face is yellow, also when the font of the letters has one without colours.
        let (all, yellow) = points_of("A😀\u{fe0f}", &fonts, 1, &|p| p[0] > 200 && p[1] > 120 && p[2] < 120);
        assert!(all > 0 && yellow > all / 4, "{yellow} of {all}");
        // Nor does a family take the colour of the text. In new versions of Noto it is black on grey.
        let (all, own) = points_of(FAMILY, &fonts, 0, &|p| p != [0, 0, 255, 255]);
        assert!(all > 0 && own > all * 9 / 10, "{own} of {all}");
    }

    /// A block of 20×20 in the middle of 60×60.
    fn block() -> RgbaImage {
        RgbaImage::from_fn(60, 60, |x, y| {
            let inside = (20..40).contains(&x) && (20..40).contains(&y);
            image::Rgba([255, 255, 255, if inside { 255 } else { 0 }])
        })
    }

    #[test]
    fn distances_are_exact() {
        let d = distances(&block());
        let at = |x: usize, y: usize| d[y * 60 + x];
        assert!((at(20, 30) - 0.5).abs() < 0.51 && (at(29, 30) - 9.5).abs() < 0.6, "{} {}", at(20, 30), at(29, 30));
        assert!((at(10, 30) + 10.0).abs() < 0.6 && (at(10, 10) + 200f32.sqrt()).abs() < 0.8, "{} {}", at(10, 30), at(10, 10));
    }

    #[test]
    fn letters_get_an_outline_and_a_shadow() {
        let mut p = block();
        let shadow = Shadow { size: 0.0, opacity: 0.5, color: [0.0, 0.0, 1.0], offset: [10.0, 10.0] };
        let looks = Looks { outline: Some((4.0, [1.0, 0.0, 0.0])), shadow: Some(shadow), ..Looks::default() };
        dress(&mut p, None, &looks, [0.0, 1.0, 0.0], EM, 0.0);
        let at = |x, y| p.get_pixel(x, y).0;
        assert_eq!(at(30, 30), [0, 255, 0, 255]);
        assert_eq!(at(18, 30), [255, 0, 0, 255]);
        assert_eq!(at(48, 48), [0, 0, 255, 128]);
        assert_eq!(at(10, 30)[3], 0);
        // An outline grows with the letters.
        let mut twice = block();
        dress(&mut twice, None, &looks, [0.0, 1.0, 0.0], 2.0 * EM, 0.0);
        assert_eq!(twice.get_pixel(14, 30).0, [255, 0, 0, 255]);
        assert!((looks.room(EM / PIXELS_PER_POINT) - 14.0).abs() < 1e-3);
    }

    #[test]
    fn blur_and_background() {
        let mut p = block();
        dress(&mut p, None, &Looks { blur: Some(5.0), ..Looks::default() }, [1.0; 3], EM, 0.0);
        let edge = p.get_pixel(19, 30).0[3];
        assert!((90..165).contains(&edge) && p.get_pixel(17, 30).0[3] < edge && p.get_pixel(10, 30).0[3] == 0, "{edge}");
        let mut p = block();
        dress(&mut p, None, &Looks { background: Some([0.0, 0.0, 1.0]), ..Looks::default() }, [1.0; 3], EM, 5.0);
        assert_eq!((p.get_pixel(10, 10).0, p.get_pixel(2, 2).0[3], p.get_pixel(30, 30).0), ([0, 0, 255, 255], 0, [255; 4]));
    }
}
