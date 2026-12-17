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

fn lines(style: &Style, fonts: &Fonts, px: f32) -> Vec<String> {
    let mut out = Vec::new();
    for line in style.text.lines() {
        let Some(limit) = style.width.filter(|w| *w > 0.0) else {
            out.push(line.to_owned());
            continue;
        };
        let mut now = String::new();
        for word in line.split_inclusive(' ') {
            if !now.is_empty() && fonts.width(&(now.clone() + word.trim_end()), px, style.spacing[0]) > limit {
                out.push(std::mem::take(&mut now).trim_end().to_owned());
            }
            now.push_str(word);
        }
        out.push(now);
    }
    if let Some(rows) = style.rows.filter(|r| *r > 0 && *r < out.len()) {
        out.truncate(rows);
        if style.ellipsis {
            if let Some(last) = out.last_mut() {
                last.push('…');
            }
        }
    }
    out
}

/// The text as a white picture whose alpha is the letters, and its size in
/// scene units. `zoom` is how many pixels a scene unit should get, `padding`
/// the empty room around the text in scene units.
pub fn draw(style: &Style, fonts: &Fonts, zoom: f32, padding: [f32; 2]) -> Option<(RgbaImage, [f32; 2])> {
    if fonts.0.is_empty() {
        return None;
    }
    let px = style.points * PIXELS_PER_POINT;
    let lines = lines(style, fonts, px);
    let main = fonts.0[0].as_scaled(scale(fonts.0[0], px));
    let step = main.height() + main.line_gap() + style.spacing[1];
    let widths: Vec<f32> = lines.iter().map(|l| fonts.width(l, px, style.spacing[0])).collect();
    let text_w = widths.iter().copied().fold(0.0, f32::max);
    let (w, h) = (text_w + 2.0 * padding[0], step * lines.len().max(1) as f32 + 2.0 * padding[1]);
    let zoom = zoom.min(LARGEST / w.max(h).max(1.0));
    let (pw, ph) = ((w * zoom).ceil().max(1.0) as u32, (h * zoom).ceil().max(1.0) as u32);
    let mut picture = RgbaImage::from_pixel(pw, ph, image::Rgba([255, 255, 255, 0]));
    for (row, (line, width)) in lines.iter().zip(&widths).enumerate() {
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
            x += advance;
            last = Some(c);
        }
    }
    Some((picture, [w, h]))
}

/// A font of this computer, for letters the scene's font lacks.
pub fn system_font() -> Option<FontVec> {
    #[cfg(windows)]
    let path = Some(std::path::PathBuf::from(r"C:\Windows\Fonts\msyh.ttc"))
        .filter(|p| p.exists())
        .or_else(|| Some(r"C:\Windows\Fonts\arial.ttf".into()));
    #[cfg(not(windows))]
    let path = {
        // A font with Chinese letters has the Latin ones as well.
        let out = std::process::Command::new("fc-match").args(["-f", "%{file}", "sans-serif:lang=zh"]).output().ok()?;
        Some(std::path::PathBuf::from(String::from_utf8(out.stdout).ok()?))
    };
    let data = std::fs::read(path?).ok()?;
    FontVec::try_from_vec_and_index(data, 0).ok()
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
        }
    }

    #[test]
    fn text_gets_the_size_wallpaper_engine_gives_it() {
        let Some(font) = system_font() else { return };
        let em = font.height_unscaled() / font.units_per_em().unwrap() + font.line_gap_unscaled() / font.units_per_em().unwrap();
        let fonts = Fonts(vec![&font]);
        let (one, size) = draw(&style("12:34"), &fonts, 0.5, [10.0, 20.0]).unwrap();
        assert!((size[1] - (100.0 * em + 40.0)).abs() < 0.5, "{size:?}");
        assert_eq!(one.height(), (size[1] * 0.5).ceil() as u32);
        assert!(one.pixels().any(|p| p.0[3] > 200));
        // The room around the text stays empty.
        assert!(one.enumerate_pixels().filter(|(x, _, _)| *x < 4).all(|(_, _, p)| p.0[3] == 0));
        let (_, two) = draw(&style("12:34\n56"), &fonts, 0.5, [10.0, 20.0]).unwrap();
        assert_eq!(two[0], size[0]);
        assert!((two[1] - size[1] - 100.0 * em).abs() < 0.5);
    }

    #[test]
    fn long_text_is_broken_and_cut() {
        let Some(font) = system_font() else { return };
        let fonts = Fonts(vec![&font]);
        let mut s = style("one two three four five six");
        s.width = Some(fonts.width("one two three", 100.0, 0.0) + 1.0);
        assert_eq!(lines(&s, &fonts, 100.0)[0], "one two three");
        s.rows = Some(1);
        s.ellipsis = true;
        assert_eq!(lines(&s, &fonts, 100.0), vec!["one two three…"]);
    }
}
