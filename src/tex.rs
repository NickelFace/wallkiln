// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! tex.rs — decoder for `.tex` textures (community-documented layout).
//!
//! ```text
//! "TEXV0005\0" "TEXI0001\0"
//! format, flags, tex_w, tex_h, image_w, image_h, unknown      (7 x u32)
//! "TEXB000n\0" image_count  [n>=3: free_image_format]  [n=4: record_count, records]
//! a record:  1, number, kind (0 picture, 2 video), text ending with 0
//! per image: mip_count, then per mip:
//!            width, height, [n>=2: lz4, raw_size], size, bytes
//!            [records with conditions: 1, count, patches]
//! a patch:   1, record number, x, y, width, height, format, size, bytes
//! animated textures only: "TEXS000n\0" frame table
//! ```
//! Only the first mip of each image is decoded; animated textures give every frame.
//!
//! Variants of a picture: the text of a record is `{"condition":{"name":"tuniccolor",
//! "condition":"2"}}`, and its patch is the rectangle of the picture (for a video, a whole
//! other file) that differs while that setting has that value. [`choose`] puts the patch in.

use crate::we::Settings;
use anyhow::{bail, ensure, Context, Result};
use image::{DynamicImage, RgbaImage};
use serde_json::Value;
use std::path::Path;

const FLAG_ANIMATED: u32 = 4;
const FLAG_VIDEO: u32 = 32;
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
    /// A text that ends with 0.
    fn text(&mut self) -> Result<&'a [u8]> {
        let rest = self.data.get(self.pos..).context("unexpected end of .tex")?;
        let end = rest.iter().position(|b| *b == 0).context("no end of the text")?;
        Ok(&self.bytes(end + 1)?[..end])
    }
}

/// When a variant of a texture is shown: while the setting `name` is `value`.
#[derive(Debug, Clone, PartialEq)]
pub struct Condition {
    pub name: String,
    pub value: Value,
    /// The number its patches carry.
    record: u32,
}

impl Condition {
    pub fn holds(&self, settings: &Settings) -> bool {
        // Without a value it is a switch that is on; not seen in a real file.
        let value = if self.value.is_null() { &Value::Bool(true) } else { &self.value };
        settings.is(&self.name, value)
    }
}

/// What a `TEXB0004` block says before its pictures.
struct Records {
    video: bool,
    conditions: Vec<Condition>,
}

fn records(r: &mut Reader, count: u32) -> Result<Records> {
    ensure!(count <= 256, "implausible record count");
    let mut out = Records { video: false, conditions: Vec::new() };
    for i in 0..count {
        r.u32()?;
        let record = r.u32()?;
        let kind = r.u32()?;
        out.video |= i == 0 && kind != 0;
        let text: Value = serde_json::from_slice(r.text()?).unwrap_or_default();
        let c = &text["condition"];
        if let Some(name) = c["name"].as_str() {
            out.conditions.push(Condition { name: name.to_owned(), value: c["condition"].clone(), record });
        }
    }
    // Records without any condition say nothing about variants: such a texture is a video.
    out.video |= count > 0 && out.conditions.is_empty();
    Ok(out)
}

/// A rectangle of a variant, and its bytes.
struct Patch<'a> {
    record: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    /// Where `data` begins in the texture.
    at: usize,
    data: &'a [u8],
}

/// The patches after a mip of a texture with conditions.
fn patches<'a>(r: &mut Reader<'a>) -> Result<Vec<Patch<'a>>> {
    r.u32()?;
    let count = r.u32()?;
    ensure!(count <= 256, "implausible variant count");
    (0..count)
        .map(|_| {
            r.u32()?;
            let (record, x, y, w, h) = (r.u32()?, r.u32()?, r.u32()?, r.u32()?, r.u32()?);
            r.u32()?;
            let size = r.u32()? as usize;
            let at = r.pos;
            Ok(Patch { record, x, y, w, h, at, data: r.bytes(size)? })
        })
        .collect()
}

/// The conditions of a texture's variants; none when it has no variants. Its first bytes are enough.
pub fn conditions(head: &[u8]) -> Vec<Condition> {
    let read = || -> Result<Vec<Condition>> {
        let mut r = Reader { data: head, pos: 0 };
        r.tag("TEXV")?;
        r.tag("TEXI")?;
        r.bytes(7 * 4)?;
        ensure!(r.tag("TEXB")? >= 4, "no records");
        r.bytes(2 * 4)?;
        let count = r.u32()?;
        Ok(records(&mut r, count)?.conditions)
    };
    read().unwrap_or_default()
}

/// The side of a block of pixels in `format`, and its bytes.
fn block(format: u32) -> Result<(u32, usize)> {
    Ok(match format {
        0 => (1, 4),
        4 | 6 | BC7 => (4, 16),
        7 => (4, 8),
        8 => (1, 2),
        RG_HALVES => (1, 4),
        9 => (1, 1),
        other => bail!("unknown texture format {other}"),
    })
}

fn unpack(data: &[u8], size: usize) -> Result<Vec<u8>> {
    ensure!(size <= (MAX_SIDE * MAX_SIDE) as usize, "implausible size");
    lz4_flex::block::decompress(data, size).context("LZ4 decompression")
}

/// The texture as `settings` ask for it: when one of its conditions holds, a plain texture with
/// that variant's picture in it, else one with the usual picture. Only the first mip is kept.
/// A texture without variants, and a video ([`video_part_for`]), are as they were.
pub fn choose(data: Vec<u8>, settings: &Settings) -> Vec<u8> {
    // With no condition holding, the decoder shows the usual picture of the texture as it is.
    if !conditions(&data).iter().any(|c| c.holds(settings)) {
        return data;
    }
    match plain(&data, settings) {
        Ok(Some(chosen)) => chosen,
        Ok(None) => data,
        Err(e) => {
            log::warn!("a variant of a texture is not shown: {e:#}");
            data
        }
    }
}

fn plain(data: &[u8], settings: &Settings) -> Result<Option<Vec<u8>>> {
    let mut r = Reader { data, pos: 0 };
    r.tag("TEXV")?;
    r.tag("TEXI")?;
    let format = r.u32()?;
    r.bytes(6 * 4)?;
    r.tag("TEXB")?;
    let head = r.pos;
    let images = r.u32()?;
    ensure!((1..=256).contains(&images), "implausible image count");
    let container = r.u32()? as i32;
    let count = r.u32()?;
    let records = records(&mut r, count)?;
    if records.video {
        return Ok(None);
    }
    let Some(wanted) = records.conditions.iter().find(|c| c.holds(settings)).map(|c| c.record) else { return Ok(None) };

    let mut out = data[..head].to_vec();
    for n in [images, container as u32, 0] {
        out.extend(n.to_le_bytes());
    }
    for _ in 0..images {
        let mips = r.u32()?;
        ensure!((1..=32).contains(&mips), "implausible mip count");
        out.extend(1u32.to_le_bytes());
        for m in 0..mips {
            let (w, h, lz4, raw_size, size) = (r.u32()?, r.u32()?, r.u32()?, r.u32()?, r.u32()?);
            let payload = r.bytes(size as usize)?;
            let patches = patches(&mut r)?;
            if m > 0 {
                continue;
            }
            let Some(patch) = patches.iter().find(|p| p.record == wanted) else {
                for n in [w, h, lz4, raw_size, size] {
                    out.extend(n.to_le_bytes());
                }
                out.extend(payload);
                continue;
            };
            ensure!(w >= 1 && h >= 1 && w <= MAX_SIDE && h <= MAX_SIDE, "bad size {w}x{h}");
            let (pixels, raw) = if container >= 0 {
                // Whole picture files: only one of the same size can take its place. Not seen in a real file.
                ensure!((patch.x, patch.y, patch.w, patch.h) == (0, 0, w, h), "a part of a PNG or JPEG");
                (patch.data.to_vec(), 0)
            } else {
                let (side, bytes) = block(format)?;
                let across = |pixels: u32| pixels.div_ceil(side) as usize;
                let whole = across(w) * across(h) * bytes;
                let mut pixels = if lz4 != 0 { unpack(payload, raw_size as usize)? } else { payload.to_vec() };
                ensure!(pixels.len() >= whole, "picture data too short");
                ensure!(patch.x % side == 0 && patch.y % side == 0, "a variant between blocks");
                let (x, y) = (patch.x / side, patch.y / side);
                ensure!(
                    x as usize + across(patch.w) <= across(w) && y as usize + across(patch.h) <= across(h),
                    "a variant outside the picture"
                );
                let row = across(patch.w) * bytes;
                let size = row * across(patch.h);
                // There is no flag: bytes of the full size are not packed.
                let new = if patch.data.len() == size { patch.data.to_vec() } else { unpack(patch.data, size)? };
                ensure!(new.len() == size, "variant data too short");
                for (i, line) in new.chunks_exact(row.max(1)).enumerate() {
                    let at = ((y as usize + i) * across(w) + x as usize) * bytes;
                    pixels[at..at + row].copy_from_slice(line);
                }
                let len = pixels.len() as u32;
                (pixels, len)
            };
            for n in [w, h, 0, raw, pixels.len() as u32] {
                out.extend(n.to_le_bytes());
            }
            out.extend(pixels);
        }
    }
    // The frames of an animated texture.
    out.extend(&data[r.pos..]);
    Ok(Some(out))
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

/// Textures of these keep numbers rather than colours, below 0 and above 1 too: two halves of a float a point, or one.
const RG_HALVES: u32 = 10;
const R_HALVES: u32 = 11;
const BC7: u32 = 12;

/// The numbers of a texture that keeps such: its width, its height, how many a point has, and the halves themselves.
/// `None` for every other texture.
pub fn halves(data: &[u8]) -> Option<(u32, u32, usize, Vec<u8>)> {
    let channels = match format(data)? {
        RG_HALVES => 2,
        R_HALVES => 1,
        _ => return None,
    };
    let (w, h, mut pixels) = first_mip(data)?;
    let size = w as usize * h as usize * channels * 2;
    (pixels.len() >= size).then(|| {
        pixels.truncate(size);
        (w, h, channels, pixels)
    })
}

/// The first mip of the first picture of a texture without variants, unpacked.
fn first_mip(data: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let read = || -> Result<(u32, u32, Vec<u8>)> {
        let mut r = Reader { data, pos: 0 };
        r.tag("TEXV")?;
        r.tag("TEXI")?;
        r.bytes(7 * 4)?;
        let version = r.tag("TEXB")?;
        // Pictures, and what kind of file they would be.
        r.bytes(if version >= 3 { 8 } else { 4 })?;
        ensure!(version < 4 || r.u32()? == 0, "it has records");
        ensure!(r.u32()? >= 1, "no picture");
        let (w, h) = (r.u32()?, r.u32()?);
        ensure!(w >= 1 && h >= 1 && w <= MAX_SIDE && h <= MAX_SIDE, "bad size {w}x{h}");
        let (lz4, raw_size) = if version >= 2 { (r.u32()? != 0, r.u32()?) } else { (false, 0) };
        let size = r.u32()? as usize;
        let pixels = r.bytes(size)?;
        Ok((w, h, if lz4 { unpack(pixels, raw_size as usize)? } else { pixels.to_vec() }))
    };
    read().ok()
}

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
        r.u32()?;
        let flags = r.u32()?;
        r.bytes(5 * 4)?;
        let version = r.tag("TEXB")?;
        r.bytes(2 * 4)?;
        if version < 4 {
            return Ok(false);
        }
        // Without records, as most are, only the flags say so.
        match r.u32()? {
            0 => Ok(flags & FLAG_VIDEO != 0),
            count => Ok(records(&mut r, count)?.video),
        }
    };
    read().unwrap_or(false)
}

/// Whether it is a video without any record, which earlier versions took for a picture.
pub fn is_bare_video(head: &[u8]) -> bool {
    // After the tags, the seven numbers, the next tag and two more numbers.
    is_video(head) && head.get(63..67) == Some(&[0; 4])
}

/// The size of the picture of a texture, without what pads it.
pub fn size(head: &[u8]) -> Option<(u32, u32)> {
    let at = |from: usize| head.get(from..from + 4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes);
    at(34).zip(at(38))
}

/// Where the MP4 file is in a video texture: its first byte and its length. `None` when it is
/// packed or laid out in a way not known. The first bytes of the texture are enough.
pub fn video_part(head: &[u8]) -> Option<(usize, usize)> {
    video_part_for(head, None)
}

/// [`video_part`] of the variant `settings` ask for, which needs the whole texture.
pub fn video_part_for(data: &[u8], settings: Option<&Settings>) -> Option<(usize, usize)> {
    let read = || -> Result<(usize, usize)> {
        let mut r = Reader { data, pos: 0 };
        r.tag("TEXV")?;
        r.tag("TEXI")?;
        r.bytes(7 * 4)?;
        r.tag("TEXB")?;
        // Pictures and their format.
        r.bytes(2 * 4)?;
        let count = r.u32()?;
        let records = records(&mut r, count)?;
        // Smaller copies, width, height.
        r.bytes(3 * 4)?;
        ensure!(r.u32()? == 0, "packed");
        r.u32()?;
        let len = r.u32()? as usize;
        let mut found = (r.pos, len);
        if let Some(c) = settings.and_then(|s| records.conditions.iter().find(|c| c.holds(s))) {
            r.bytes(len)?;
            if let Some(patch) = patches(&mut r)?.iter().find(|p| p.record == c.record) {
                found = (patch.at, patch.data.len());
            }
        }
        ensure!(data.get(found.0 + 4..found.0 + 8) == Some(b"ftyp"), "no MP4 file");
        Ok(found)
    };
    read().ok()
}

/// Whether a picture is not to be repeated: its edge goes on beyond it (`ClampUVs`).
pub fn clamps(data: &[u8]) -> bool {
    let mut r = Reader { data, pos: 0 };
    let read = (|| -> Result<u32> {
        r.tag("TEXV")?;
        r.tag("TEXI")?;
        r.u32()?;
        r.u32()
    })();
    read.is_ok_and(|flags| flags & 2 != 0)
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
    let count = if version >= 4 { r.u32()? } else { 0 };
    let records = records(&mut r, count)?;
    ensure!(!records.video && (count != 0 || flags & FLAG_VIDEO == 0), "a video (mp4)");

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
            if !records.conditions.is_empty() {
                patches(&mut r)?;
            }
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
        BC7 => decode_bc7(w, h, p)?,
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

fn decode_bc7(w: u32, h: u32, p: &[u8]) -> Result<Vec<u8>> {
    let (w, h) = (w as usize, h as usize);
    let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
    ensure!(p.len() >= bw * bh * 16, "BC7 data too short");
    let mut out = vec![0u8; w * h * 4];
    let mut block = [0u8; 4 * 4 * 4];
    for (i, b) in p.as_chunks::<16>().0.iter().take(bw * bh).enumerate() {
        bcdec_rs::bc7(b, &mut block, 16);
        let (x, y) = (i % bw * 4, i / bw * 4);
        let wide = (w - x).min(4) * 4;
        for (row, line) in block.as_chunks::<16>().0.iter().enumerate().take((h - y).min(4)) {
            let at = ((y + row) * w + x) * 4;
            out[at..at + wide].copy_from_slice(&line[..wide]);
        }
    }
    Ok(out)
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
    use super::{channels, choose, conditions, decode_tex_bytes, is_video, video_part, video_part_for};
    use crate::we::Settings;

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

    /// A 8x4 RGBA texture with variants for `color` 1 and 2: the first paints the right half,
    /// the second all of it.
    fn varied() -> Vec<u8> {
        let put = |numbers: &[u32], t: &mut Vec<u8>| numbers.iter().for_each(|n| t.extend(n.to_le_bytes()));
        let mut t = b"TEXV0005\0TEXI0001\0".to_vec();
        put(&[0, 0, 8, 4, 8, 4, 0], &mut t);
        t.extend(b"TEXB0004\0");
        put(&[1, u32::MAX, 2], &mut t);
        for (record, value) in [(1, "1"), (2, "2")] {
            put(&[1, record, 0], &mut t);
            t.extend(format!(r#"{{"condition":{{"condition":"{value}","name":"color"}}}}"#).as_bytes());
            t.push(0);
        }
        put(&[1, 8, 4, 0, 128, 128], &mut t);
        t.extend([10u8; 128]);
        put(&[1, 2], &mut t);
        put(&[1, 1, 4, 0, 4, 4, 13, 64], &mut t);
        t.extend([20u8; 64]);
        let packed = lz4_flex::block::compress(&[30u8; 128]);
        put(&[1, 2, 0, 0, 8, 4, 13, packed.len() as u32], &mut t);
        t.extend(packed);
        t
    }

    fn color(value: &str) -> Settings {
        Settings::from_project(&serde_json::json!({"general": {"properties": {"color": {"type": "combo", "value": value}}}}))
    }

    #[test]
    fn the_variant_of_a_texture_follows_the_setting() {
        let t = varied();
        assert_eq!(conditions(&t).len(), 2);
        assert!(!is_video(&t));
        let ends = |data: &[u8]| {
            let img = decode_tex_bytes(data).unwrap().to_rgba8();
            (img.get_pixel(0, 0).0[0], img.get_pixel(7, 3).0[0])
        };
        // As it is, and with no condition that holds: the usual picture.
        assert_eq!(ends(&t), (10, 10));
        assert_eq!(ends(&choose(t.clone(), &color("0"))), (10, 10));
        assert_eq!(ends(&choose(t.clone(), &Settings::default())), (10, 10));
        assert_eq!(ends(&choose(t.clone(), &color("1"))), (10, 20));
        assert_eq!(ends(&choose(t.clone(), &color("2"))), (30, 30));
        // A damaged one stays as it was.
        let short = t[..t.len() - 3].to_vec();
        assert_eq!(choose(short.clone(), &color("2")), short);
    }

    #[test]
    fn the_variant_of_a_video_follows_the_setting() {
        let put = |numbers: &[u32], t: &mut Vec<u8>| numbers.iter().for_each(|n| t.extend(n.to_le_bytes()));
        let (usual, other): (&[u8], &[u8]) = (b"\0\0\0\x18ftypusual", b"\0\0\0\x18ftypanother one");
        let mut t = b"TEXV0005\0TEXI0001\0".to_vec();
        put(&[0, 32, 64, 64, 64, 36, 0], &mut t);
        t.extend(b"TEXB0004\0");
        put(&[1, u32::MAX, 1, 1, 1, 2], &mut t);
        t.extend(br#"{"condition":{"condition":"1","name":"color"}}"#);
        t.push(0);
        put(&[1, 64, 36, 0, usual.len() as u32, usual.len() as u32], &mut t);
        t.extend(usual);
        put(&[1, 1, 1, 1, 0, 0, 0, 0, u32::MAX, other.len() as u32], &mut t);
        t.extend(other);
        assert!(is_video(&t));
        assert_eq!(choose(t.clone(), &color("1")), t);
        let film = |s: &Settings| {
            let (start, len) = video_part_for(&t, Some(s)).unwrap();
            &t[start..start + len]
        };
        assert_eq!(film(&color("0")), usual);
        assert_eq!(film(&color("1")), other);
        let (start, len) = video_part(&t).unwrap();
        assert_eq!(&t[start..start + len], usual);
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
    fn a_video_may_have_no_records() {
        let put = |numbers: &[u32], t: &mut Vec<u8>| numbers.iter().for_each(|n| t.extend(n.to_le_bytes()));
        let mp4 = b"\0\0\0\x18ftypisom and so on";
        let bare = |flags: u32| {
            let mut t = b"TEXV0005\0TEXI0001\0".to_vec();
            put(&[0, flags, 64, 36, 64, 36, 0], &mut t);
            t.extend(b"TEXB0004\0");
            put(&[1, u32::MAX, 0, 1, 64, 36, 0, 0, mp4.len() as u32], &mut t);
            t.extend(mp4);
            t
        };
        let t = bare(34);
        let (start, len) = video_part(&t).unwrap();
        assert!(is_video(&t) && t[start..start + len] == *mp4);
        assert!(super::is_bare_video(&t) && !super::is_bare_video(&film(mp4, "", 0)));
        assert_eq!(super::size(&t), Some((64, 36)));
        assert!(decode_tex_bytes(&t).unwrap_err().to_string().contains("a video"));
        // Without the flag it is a picture.
        assert!(!is_video(&bare(2)));
    }

    /// A texture of one picture whose points are kept as `format` says.
    fn bare(format: u32, w: u32, h: u32, pixels: &[u8]) -> Vec<u8> {
        let mut t = b"TEXV0005\0TEXI0001\0".to_vec();
        for n in [format, 2, w, h, w, h, 0] {
            t.extend(u32::to_le_bytes(n));
        }
        t.extend(b"TEXB0003\0");
        for n in [1, u32::MAX, 1, w, h, 0, 0, pixels.len() as u32] {
            t.extend(u32::to_le_bytes(n));
        }
        t.extend(pixels);
        t
    }

    #[test]
    fn bc7_is_unpacked() {
        // Mode 6, both ends and every point the same: red and alpha 255, green and blue 0.
        // Seven bits of mode, then seven of each end for red, green, blue and alpha, and a lowest bit for each end.
        let bits = 1u128 << 6 | 0x3fff << 7 | 0x3fff << 49;
        let block = bits.to_le_bytes();
        let img = decode_tex_bytes(&bare(super::BC7, 6, 4, &[block, block].concat())).unwrap().to_rgba8();
        assert_eq!((img.width(), img.height()), (6, 4));
        assert!(img.pixels().all(|p| p.0 == [254, 0, 0, 254]), "{:?}", img.get_pixel(0, 0));
        assert!(decode_tex_bytes(&bare(super::BC7, 6, 4, &block)).is_err());
    }

    #[test]
    fn halves_are_given_as_they_are() {
        let pixels: Vec<u8> = (0..24).collect();
        assert_eq!(super::halves(&bare(10, 3, 2, &pixels)), Some((3, 2, 2, pixels.clone())));
        assert_eq!(super::halves(&bare(11, 3, 2, &pixels)), Some((3, 2, 1, pixels[..12].to_vec())));
        assert_eq!(super::halves(&bare(10, 4, 2, &pixels)), None);
        assert_eq!(super::halves(&bare(0, 3, 2, &pixels)), None);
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
