// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! text.rs — draw the text layers of a scene into pictures.

use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use image::RgbaImage;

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

/// The font to use for every letter: the first that has it.
pub struct Fonts<'a>(pub Vec<&'a FontVec>);

impl Fonts<'_> {
    fn of(&self, c: char) -> &FontVec {
        self.0.iter().find(|f| f.glyph_id(c).0 != 0).unwrap_or(&self.0[0])
    }

    fn width(&self, text: &str, px: f32, spacing: f32) -> f32 {
        let mut width = 0.0;
        let mut last: Option<char> = None;
        for c in text.chars() {
            width += self.advance(last, c, px) + if last.is_some() { spacing } else { 0.0 };
            last = Some(c);
        }
        width
    }

    fn advance(&self, last: Option<char>, c: char, px: f32) -> f32 {
        let font = self.of(c);
        let scaled = font.as_scaled(scale(font, px));
        // Letters of one font may sit closer together.
        let kern = last.filter(|&l| std::ptr::eq(self.of(l), font)).map_or(0.0, |l| scaled.kern(font.glyph_id(l), font.glyph_id(c)));
        kern + scaled.h_advance(font.glyph_id(c))
    }
}

/// `px` is the size of the em square; ab_glyph wants the height of a line.
fn scale(font: &FontVec, px: f32) -> PxScale {
    PxScale::from(px * font.height_unscaled() / font.units_per_em().unwrap_or(1000.0))
}

/// The lines, and whether each was broken off to go on in the next.
fn lines(style: &Style, fonts: &Fonts, px: f32) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    for line in style.text.lines() {
        let Some(limit) = style.width.filter(|w| *w > 0.0) else {
            out.push((line.to_owned(), false));
            continue;
        };
        let mut now = String::new();
        for word in line.split_inclusive(' ') {
            if !now.is_empty() && fonts.width(&(now.clone() + word.trim_end()), px, style.spacing[0]) > limit {
                out.push((std::mem::take(&mut now).trim_end().to_owned(), true));
            }
            now.push_str(word);
        }
        out.push((now, false));
    }
    if let Some(rows) = style.rows.filter(|r| *r > 0 && *r < out.len()) {
        out.truncate(rows);
        if style.ellipsis {
            if let Some(last) = out.last_mut() {
                last.0.push('…');
            }
        }
    }
    out
}

/// The text as a white picture whose alpha is the letters, and its size in
/// scene units. `zoom` is how many pixels a scene unit should get, `padding`
/// the empty room around the text in scene units.
/// Where a letter is in the picture of its text (left, top, right, bottom; 0..1), and whether it is a space.
pub type Letter = ([f32; 4], bool);

pub fn draw(style: &Style, fonts: &Fonts, zoom: f32, padding: [f32; 2]) -> Option<(RgbaImage, [f32; 2], Vec<Letter>)> {
    if fonts.0.is_empty() {
        return None;
    }
    let px = style.points * PIXELS_PER_POINT;
    let lines = lines(style, fonts, px);
    let main = fonts.0[0].as_scaled(scale(fonts.0[0], px));
    let step = main.height() + main.line_gap() + style.spacing[1];
    // How much wider the spaces of a line get.
    let stretch = |line: &str, broken: bool| -> f32 {
        let gaps = line.matches(' ').count();
        match style.width.filter(|_| style.justify && broken && gaps > 0) {
            Some(limit) => (limit - fonts.width(line, px, style.spacing[0])).max(0.0) / gaps as f32,
            None => 0.0,
        }
    };
    let lines: Vec<(String, f32)> = lines.into_iter().map(|(l, broken)| (stretch(&l, broken), l)).map(|(s, l)| (l, s)).collect();
    let widths: Vec<f32> = lines.iter().map(|(l, s)| fonts.width(l, px, style.spacing[0]) + s * l.matches(' ').count() as f32).collect();
    let text_w = widths.iter().copied().fold(0.0, f32::max);
    let (w, h) = (text_w + 2.0 * padding[0], step * lines.len().max(1) as f32 + 2.0 * padding[1]);
    let zoom = zoom.min(LARGEST / w.max(h).max(1.0));
    let (pw, ph) = ((w * zoom).ceil().max(1.0) as u32, (h * zoom).ceil().max(1.0) as u32);
    let mut picture = RgbaImage::from_pixel(pw, ph, image::Rgba([255, 255, 255, 0]));
    let mut letters: Vec<Letter> = Vec::new();
    for (row, ((line, stretch), width)) in lines.iter().zip(&widths).enumerate() {
        let free = text_w - width;
        let mut x = padding[0]
            + match style.align.as_str() {
                "left" => 0.0,
                "right" => free,
                _ => free / 2.0,
            };
        let base = padding[1] + step * row as f32 + main.line_gap() / 2.0 + main.ascent();
        let mut last: Option<char> = None;
        for c in line.chars() {
            let font = fonts.of(c);
            let advance = fonts.advance(last, c, px);
            let own = font.as_scaled(scale(font, px)).h_advance(font.glyph_id(c));
            if last.is_some() {
                x += style.spacing[0];
            }
            let at = ab_glyph::point((x + advance - own) * zoom, base * zoom);
            let glyph = font.glyph_id(c).with_scale_and_position(scale(font, px * zoom), at);
            if let Some(shape) = font.outline_glyph(glyph) {
                let b = shape.px_bounds();
                shape.draw(|gx, gy, cover| {
                    let (gx, gy) = (b.min.x as i64 + gx as i64, b.min.y as i64 + gy as i64);
                    if gx >= 0 && gy >= 0 && gx < pw as i64 && gy < ph as i64 {
                        let a = &mut picture.get_pixel_mut(gx as u32, gy as u32).0[3];
                        *a = (*a).max((cover.clamp(0.0, 1.0) * 255.0) as u8);
                    }
                });
            }
            let (left, top) = (x, padding[1] + step * row as f32);
            x += advance + if c == ' ' { *stretch } else { 0.0 };
            letters.push(([left / w, top / h, x / w, (top + step) / h], c.is_whitespace()));
            last = Some(c);
        }
    }
    Some((picture, [w, h], letters))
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
/// `em` is the size of the em square in pixels, `inner` the room at the edges the background leaves free.
pub fn dress(picture: &mut RgbaImage, looks: &Looks, color: [f32; 3], em: f32, inner: f32) {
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

/// A font of this computer that has most of `letters`, which the scene's font lacks.
pub fn system_font(letters: &str) -> Option<FontVec> {
    #[cfg(windows)]
    let found = {
        // Latin and Chinese, Korean, Japanese, the languages of India, signs, and one that is always there.
        const NAMES: [&str; 7] = ["msyh.ttc", "malgun.ttf", "YuGothM.ttc", "Nirmala.ttc", "seguisym.ttf", "segoeui.ttf", "arial.ttf"];
        let fonts = NAMES.iter().filter_map(|n| read_font(&std::path::Path::new(r"C:\Windows\Fonts").join(n), 0));
        let lacks = |f: &FontVec| letters.chars().filter(|c| f.glyph_id(*c).0 == 0).count();
        let mut best: Option<(usize, FontVec)> = None;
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
        let out = std::process::Command::new("fc-match").args(["-f", "%{file}\n%{index}", &pattern]).output().ok()?;
        let out = String::from_utf8(out.stdout).ok()?;
        let (path, index) = out.split_once('\n')?;
        // Above these bits is which style of a font with many it is.
        read_font(std::path::Path::new(path), index.trim().parse::<u32>().unwrap_or(0) & 0xffff)
    };
    found
}

fn read_font(path: &std::path::Path, index: u32) -> Option<FontVec> {
    FontVec::try_from_vec_and_index(std::fs::read(path).ok()?, index).ok()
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
            assert!(letters.chars().all(|c| font.glyph_id(c).0 != 0));
        }
        let _ = font;
    }

    #[test]
    fn text_gets_the_size_wallpaper_engine_gives_it() {
        let Some(font) = system_font("12:34") else { return };
        let em = font.height_unscaled() / font.units_per_em().unwrap() + font.line_gap_unscaled() / font.units_per_em().unwrap();
        let fonts = Fonts(vec![&font]);
        let (one, size, _) = draw(&style("12:34"), &fonts, 0.5, [10.0, 20.0]).unwrap();
        assert!((size[1] - (100.0 * em + 40.0)).abs() < 0.5, "{size:?}");
        assert_eq!(one.height(), (size[1] * 0.5).ceil() as u32);
        assert!(one.pixels().any(|p| p.0[3] > 200));
        // The room around the text stays empty.
        assert!(one.enumerate_pixels().filter(|(x, _, _)| *x < 4).all(|(_, _, p)| p.0[3] == 0));
        let (_, two, _) = draw(&style("12:34\n56"), &fonts, 0.5, [10.0, 20.0]).unwrap();
        assert_eq!(two[0], size[0]);
        assert!((two[1] - size[1] - 100.0 * em).abs() < 0.5);
    }

    #[test]
    fn long_text_is_broken_and_cut() {
        let Some(font) = system_font("12:34") else { return };
        let fonts = Fonts(vec![&font]);
        let mut s = style("one two three four five six");
        s.width = Some(fonts.width("one two three", 100.0, 0.0) + 1.0);
        assert_eq!(lines(&s, &fonts, 100.0)[0], ("one two three".into(), true));
        s.rows = Some(1);
        s.ellipsis = true;
        assert_eq!(lines(&s, &fonts, 100.0), vec![("one two three…".into(), true)]);
        // Stretched, the broken line is as wide as it may be.
        (s.rows, s.justify) = (None, true);
        s.width = s.width.map(|w| w + 30.0);
        assert!((draw(&s, &fonts, 0.5, [0.0; 2]).unwrap().1[0] - s.width.unwrap()).abs() < 0.1);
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
        dress(&mut p, &looks, [0.0, 1.0, 0.0], EM, 0.0);
        let at = |x, y| p.get_pixel(x, y).0;
        assert_eq!(at(30, 30), [0, 255, 0, 255]);
        assert_eq!(at(18, 30), [255, 0, 0, 255]);
        assert_eq!(at(48, 48), [0, 0, 255, 128]);
        assert_eq!(at(10, 30)[3], 0);
        // An outline grows with the letters.
        let mut twice = block();
        dress(&mut twice, &looks, [0.0, 1.0, 0.0], 2.0 * EM, 0.0);
        assert_eq!(twice.get_pixel(14, 30).0, [255, 0, 0, 255]);
        assert!((looks.room(EM / PIXELS_PER_POINT) - 14.0).abs() < 1e-3);
    }

    #[test]
    fn blur_and_background() {
        let mut p = block();
        dress(&mut p, &Looks { blur: Some(5.0), ..Looks::default() }, [1.0; 3], EM, 0.0);
        let edge = p.get_pixel(19, 30).0[3];
        assert!((90..165).contains(&edge) && p.get_pixel(17, 30).0[3] < edge && p.get_pixel(10, 30).0[3] == 0, "{edge}");
        let mut p = block();
        dress(&mut p, &Looks { background: Some([0.0, 0.0, 1.0]), ..Looks::default() }, [1.0; 3], EM, 5.0);
        assert_eq!((p.get_pixel(10, 10).0, p.get_pixel(2, 2).0[3], p.get_pixel(30, 30).0), ([0, 0, 255, 255], 0, [255; 4]));
    }
}
