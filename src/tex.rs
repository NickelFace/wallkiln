// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! tex.rs — decoder for `.tex` textures (community-documented layout).
//!
//! ```text
//! "TEXV0005\0" "TEXI0001\0"
//! format, flags, tex_w, tex_h, image_w, image_h, unknown      (7 x u32)
//! "TEXB000n\0" image_count  [n>=3: free_image_format]  [n=4: is_mp4]
//! per image: mip_count, then per mip:
//!            width, height, [n>=2: lz4, raw_size], size, bytes
//! animated textures only: "TEXS000n\0" frame table
//! ```
//! Only the first mip of each image is decoded; animated textures give every frame.

use anyhow::{bail, ensure, Context, Result};
use image::{DynamicImage, RgbaImage};
use std::path::Path;

const FLAG_ANIMATED: u32 = 4;
const MAX_SIDE: u32 = 16384;

pub fn decode_tex(path: &Path) -> Result<DynamicImage> {
    let data = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    decode_tex_bytes(&data)
}

/// Little-endian reader that never reads past the end.
struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).context("size overflow")?;
        let out = self.data.get(self.pos..end).context("unexpected end of .tex")?;
        self.pos = end;
        Ok(out)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into()?))
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_bits(self.u32()?))
    }
    /// A 8-character tag followed by NUL, e.g. "TEXB0003".
    fn tag(&mut self, prefix: &str) -> Result<u8> {
        let t = self.bytes(9)?;
        ensure!(t.starts_with(prefix.as_bytes()), "expected {prefix} block");
        Ok(t[7].wrapping_sub(b'0'))
    }
}

/// One picture of an animated texture: shown for `time` seconds.
pub struct Frame {
    pub image: RgbaImage,
    pub time: f32,
}

/// The first picture of a texture (a still).
pub fn decode_tex_bytes(data: &[u8]) -> Result<DynamicImage> {
    let frame = decode(data, false)?.into_iter().next().context("texture has no image")?;
    Ok(DynamicImage::ImageRgba8(frame.image))
}

/// Every frame of an animated texture (a GIF), in order. A still gives one frame.
pub fn decode_tex_frames(data: &[u8]) -> Result<Vec<Frame>> {
    decode(data, true)
}

/// Whether the texture asks for sharp pixels instead of smoothing.
pub fn wants_point_filter(data: &[u8]) -> bool {
    const FLAG_NO_INTERPOLATION: u32 = 1;
    data.get(22..26).and_then(|b| b.try_into().ok()).is_some_and(|b| u32::from_le_bytes(b) & FLAG_NO_INTERPOLATION != 0)
}

/// Textures of this format keep two numbers a point, normal maps for one.
pub const TWO_CHANNELS: u32 = 8;

/// How the points of a texture are kept: the first number after the tags.
pub fn format(data: &[u8]) -> Option<u32> {
    data.get(18..22).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes)
}

/// Whether a texture ends at its edges instead of beginning anew.
pub fn is_clamped(data: &[u8]) -> bool {
    const FLAG_CLAMP: u32 = 2;
    data.get(22..26).and_then(|b| b.try_into().ok()).is_some_and(|b| u32::from_le_bytes(b) & FLAG_CLAMP != 0)
}

/// How much of a texture `is_video` and `video_part` need.
pub const HEAD: usize = 4096;

/// Whether the texture is a video. Its first bytes are enough.
pub fn is_video(head: &[u8]) -> bool {
    let read = || -> Result<bool> {
        let mut r = Reader { data: head, pos: 0 };
        r.tag("TEXV")?;
        r.tag("TEXI")?;
        r.bytes(7 * 4)?;
        let version = r.tag("TEXB")?;
        r.bytes(2 * 4)?;
        Ok(version >= 4 && r.u32()? != 0)
    };
    read().unwrap_or(false)
}

/// Where the MP4 file is in a video texture: its first byte and its length. `None` when it is
/// packed or laid out in a way not known. The first bytes of the texture are enough.
pub fn video_part(head: &[u8]) -> Option<(usize, usize)> {
    let read = || -> Result<(usize, usize)> {
        let mut r = Reader { data: head, pos: 0 };
        r.tag("TEXV")?;
        r.tag("TEXI")?;
        r.bytes(7 * 4)?;
        r.tag("TEXB")?;
        // Pictures, format, video, smaller copies.
        r.bytes(4 * 4)?;
        // Notes of the editor: two numbers, a text that ends with 0, a number.
        r.bytes(2 * 4)?;
        let text = head[r.pos..].iter().position(|b| *b == 0).context("no end of the text")?;
        r.bytes(text + 1 + 4)?;
        r.bytes(2 * 4)?;
        ensure!(r.u32()? == 0, "packed");
        r.u32()?;
        let len = r.u32()? as usize;
        ensure!(head.get(r.pos + 4..r.pos + 8) == Some(b"ftyp"), "no MP4 file");
        Ok((r.pos, len))
    };
    read().ok()
}

fn decode(data: &[u8], all_frames: bool) -> Result<Vec<Frame>> {
    let mut r = Reader { data, pos: 0 };
    r.tag("TEXV")?;
    r.tag("TEXI")?;
    let format = r.u32()?;
    let flags = r.u32()?;
    let (_tex_w, _tex_h) = (r.u32()?, r.u32()?);
    let (image_w, image_h) = (r.u32()?, r.u32()?);
    r.u32()?;
    let animated = flags & FLAG_ANIMATED != 0;

    let version = r.tag("TEXB")?;
    let image_count = r.u32()?;
    ensure!((1..=256).contains(&image_count), "implausible image count");
    let container = if version >= 3 { r.u32()? as i32 } else { -1 };
    let is_mp4 = version >= 4 && r.u32()? != 0;
    ensure!(!is_mp4, "a video (mp4)");

    // Animated textures are sprite sheets that may span several images.
    let wanted = if animated && all_frames { image_count as usize } else { 1 };
    let mut images: Vec<RgbaImage> = Vec::new();
    for _ in 0..image_count {
        let mips = r.u32()?;
        ensure!(mips <= 32, "implausible mip count");
        for m in 0..mips {
            let (w, h) = (r.u32()?, r.u32()?);
            let (lz4, raw_size) = if version >= 2 { (r.u32()? != 0, r.u32()?) } else { (false, 0) };
            let size = r.u32()? as usize;
            let payload = r.bytes(size)?;
            if m > 0 || images.len() >= wanted {
                continue;
            }
            ensure!(w >= 1 && h >= 1 && w <= MAX_SIDE && h <= MAX_SIDE, "bad size {w}x{h}");
            let raw;
            let pixels: &[u8] = if lz4 {
                ensure!(raw_size <= MAX_SIDE * MAX_SIDE, "implausible size");
                raw = lz4_flex::block::decompress(payload, raw_size as usize).context("LZ4 decompression")?;
                &raw
            } else {
                payload
            };
            images.push(if container >= 0 {
                // The payload is a whole PNG / JPEG file.
                image::load_from_memory(pixels).context("embedded image")?.to_rgba8()
            } else {
                decode_pixels(format, w, h, pixels)?
            });
        }
    }
    ensure!(!images.is_empty(), "texture has no image");

    if !animated {
        let mut img = images.swap_remove(0);
        // Textures are padded to block / power-of-two sizes.
        if image_w >= 1 && image_h >= 1 && (image_w < img.width() || image_h < img.height()) {
            img = image::imageops::crop_imm(&img, 0, 0, image_w, image_h).to_image();
        }
        return Ok(vec![Frame { image: img, time: 0.0 }]);
    }

    let v = r.tag("TEXS")?;
    let count = r.u32()?;
    ensure!((1..=4096).contains(&count), "implausible frame count");
    if v >= 3 {
        r.u32()?;
        r.u32()?;
    }
    let mut frames = Vec::new();
    for _ in 0..if all_frames { count } else { 1 } {
        let image = r.u32()? as usize;
        let time = r.f32()?;
        let mut f = [0f32; 6];
        for v_ in &mut f {
            *v_ = if v == 1 { r.u32()? as f32 } else { r.f32()? };
        }
        let [x, y, w, _, _, h] = f;
        let sheet = images.get(image).context("frame points at a missing image")?;
        let crop = image::imageops::crop_imm(sheet, x as u32, y as u32, w.abs() as u32, h.abs() as u32).to_image();
        ensure!(crop.width() >= 1 && crop.height() >= 1, "empty frame");
        frames.push(Frame { image: crop, time: if time.is_finite() { time.max(0.0) } else { 0.0 } });
    }
    Ok(frames)
}

/// Which channels of a mask say something, as bits: the numbers after the tags are the format and the flags.
pub fn channels(data: &[u8]) -> u32 {
    data.get(22..26).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) >> 20 & 15)
}

fn decode_pixels(format: u32, w: u32, h: u32, p: &[u8]) -> Result<RgbaImage> {
    let n = (w * h) as usize;
    let buf = match format {
        0 => {
            ensure!(p.len() >= n * 4, "RGBA data too short");
            p[..n * 4].to_vec()
        }
        4 | 6 | 7 => decode_dxt(format, w, h, p)?,
        8 => {
            ensure!(p.len() >= n * 2, "RG88 data too short");
            p.as_chunks::<2>().0.iter().take(n).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect()
        }
        9 => {
            ensure!(p.len() >= n, "R8 data too short");
            p[..n].iter().flat_map(|&v| [v, v, v, 255]).collect()
        }
        other => bail!("unknown texture format {other}"),
    };
    RgbaImage::from_raw(w, h, buf).context("pixel buffer size")
}

/// DXT1 (7), DXT3 (6) and DXT5 (4) block decompression.
fn decode_dxt(format: u32, w: u32, h: u32, p: &[u8]) -> Result<Vec<u8>> {
    let block = if format == 7 { 8 } else { 16 };
    let (bw, bh) = (w.div_ceil(4) as usize, h.div_ceil(4) as usize);
    ensure!(p.len() >= bw * bh * block, "DXT data too short");
    let mut out = vec![0u8; (w * h * 4) as usize];

    let rgb565 = |v: u16| {
        let (r, g, b) = ((v >> 11) as u32, ((v >> 5) & 63) as u32, (v & 31) as u32);
        [(r * 255 / 31) as u8, (g * 255 / 63) as u8, (b * 255 / 31) as u8]
    };

    for (i, b) in p.chunks_exact(block).take(bw * bh).enumerate() {
        let color = &b[block - 8..];
        let c0 = u16::from_le_bytes([color[0], color[1]]);
        let c1 = u16::from_le_bytes([color[2], color[3]]);
        let (a, z) = (rgb565(c0), rgb565(c1));
        let mix = |x: u8, y: u8, wx: u32, wy: u32| ((x as u32 * wx + y as u32 * wy) / (wx + wy)) as u8;
        let punch_through = format == 7 && c0 <= c1;
        let mut pal = [[a[0], a[1], a[2], 255], [z[0], z[1], z[2], 255], [0; 4], [0; 4]];
        for k in 0..3 {
            if punch_through {
                pal[2][k] = mix(a[k], z[k], 1, 1);
            } else {
                pal[2][k] = mix(a[k], z[k], 2, 1);
                pal[3][k] = mix(a[k], z[k], 1, 2);
            }
        }
        pal[2][3] = 255;
        pal[3][3] = if punch_through { 0 } else { 255 };
        let bits = u32::from_le_bytes([color[4], color[5], color[6], color[7]]);

        let mut alpha_pal = [0u8; 8];
        let mut alpha_bits = 0u64;
        if format == 4 {
            let (a0, a1) = (b[0], b[1]);
            alpha_pal[0] = a0;
            alpha_pal[1] = a1;
            if a0 > a1 {
                for k in 1..7u32 {
                    alpha_pal[k as usize + 1] = mix(a0, a1, 7 - k, k);
                }
            } else {
                for k in 1..5u32 {
                    alpha_pal[k as usize + 1] = mix(a0, a1, 5 - k, k);
                }
                alpha_pal[7] = 255;
            }
            alpha_bits = u64::from_le_bytes([b[2], b[3], b[4], b[5], b[6], b[7], 0, 0]);
        }

        for t in 0..16usize {
            let (x, y) = ((i % bw) * 4 + t % 4, (i / bw) * 4 + t / 4);
            if x >= w as usize || y >= h as usize {
                continue;
            }
            let mut px = pal[((bits >> (2 * t)) & 3) as usize];
            if format == 4 {
                px[3] = alpha_pal[((alpha_bits >> (3 * t)) & 7) as usize];
            } else if format == 6 {
                px[3] = ((b[t / 2] >> (4 * (t % 2))) & 15) * 17;
            }
            let o = (y * w as usize + x) * 4;
            out[o..o + 4].copy_from_slice(&px);
        }
    }
    Ok(out)
}

/// Build a minimal single-image TEXB0003 file holding a PNG (used by tests).
#[cfg(test)]
fn wrap_png(png: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut d = b"TEXV0005\0TEXI0001\0".to_vec();
    for v in [0, 0, w, h, w, h, 0] {
        d.extend_from_slice(&u32::to_le_bytes(v));
    }
    d.extend_from_slice(b"TEXB0003\0");
    for v in [1, 13, 1, w, h, 0, 0, png.len() as u32] {
        d.extend_from_slice(&u32::to_le_bytes(v));
    }
    d.extend_from_slice(png);
    d
}

#[cfg(test)]
pub mod tests {
    use super::{channels, is_video, video_part};

    /// A video texture around the bytes of an MP4 file.
    pub fn film(mp4: &[u8], note: &str, packed: u32) -> Vec<u8> {
        let put = |numbers: &[u32], t: &mut Vec<u8>| numbers.iter().for_each(|n| t.extend(n.to_le_bytes()));
        let mut t = b"TEXV0005\0TEXI0001\0".to_vec();
        put(&[0, 32, 64, 64, 64, 36, 0], &mut t);
        t.extend(b"TEXB0004\0");
        put(&[1, 35, 1, 1, 1, 2], &mut t);
        t.extend(note.as_bytes());
        t.push(0);
        put(&[1, 64, 36, packed, mp4.len() as u32, mp4.len() as u32], &mut t);
        t.extend(mp4);
        t
    }

    #[test]
    fn a_mask_says_which_channels_it_has() {
        let mut t = b"TEXV0005\0TEXI0001\0\0\0\0\0".to_vec();
        assert_eq!(channels(&t), 0);
        t.extend(0x0030_0002u32.to_le_bytes());
        assert_eq!(channels(&t), 3);
    }

    #[test]
    fn a_video_is_found_in_its_texture() {
        let mp4 = b"\0\0\0\x18ftypisom and so on";
        for note in ["", "{\"a\": 1}"] {
            let t = film(mp4, note, 0);
            let (start, len) = video_part(&t).unwrap();
            assert!(is_video(&t) && t[start..start + len] == *mp4);
            // Its beginning is enough.
            assert_eq!(video_part(&t[..start + 8]), Some((start, len)));
        }
        assert_eq!(video_part(&film(mp4, "", 1)), None);
        assert_eq!(video_part(&film(b"something else", "", 0)), None);
        assert_eq!(video_part(b"TEXV0005\0"), None);
    }

    #[test]
    fn a_picture_stored_as_png_is_decoded() {
        let img = image::RgbaImage::from_fn(4, 4, |_, _| image::Rgba([255, 0, 0, 255]));
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let decoded = super::decode_tex_bytes(&super::wrap_png(&png, 4, 4)).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (4, 4));
        assert_eq!(decoded.to_rgba8().get_pixel(1, 1).0, [255, 0, 0, 255]);
    }
}
