// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! model.rs — Wallpaper Engine 3D models (`.mdl`) and the matrices to place them.
//!
//! A model file starts with `MDLV` and a four digit version, then a flags word
//! that says what each vertex holds, the number of skins and the number of
//! meshes. Every mesh names one material a skin, then gives its vertices (floats) and
//! its triangles (16-bit indices, or 32-bit ones when there are too many points for them), each preceded by its size in bytes.
//! Skeletons (`MDLS`) and animations (`MDLA`) may follow; `skeleton.rs` reads them.

use anyhow::{bail, Context, Result};

/// Where the parts of a vertex are, in floats from its start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub stride: usize,
    pub normal: Option<usize>,
    pub tangent: Option<usize>,
    /// The number of its place in the blend shapes, 0 when none moves it.
    pub morph: Option<usize>,
    /// The numbers of four bones (whole numbers), then how much each one pulls.
    pub bones: Option<usize>,
    pub uv: Option<usize>,
    pub uv2: Option<usize>,
    pub color: Option<usize>,
}

impl Layout {
    fn from_flags(flags: u32) -> Layout {
        // With blend shapes the position has a fourth number.
        let morph = (flags & 0x1_0000 != 0).then_some(3);
        let mut at = if morph.is_some() { 4 } else { 3 };
        let mut take = |bit: u32, n: usize| {
            (flags & bit != 0).then(|| {
                at += n;
                at - n
            })
        };
        let normal = take(2, 3);
        let tangent = take(4, 4);
        let bones = take(0x0180_0000, 8);
        // 0x20 brings a second pair of texture coordinates, and the first with it.
        let uv = take(8 | 0x20, 2);
        let uv2 = take(0x20, 2);
        Layout { stride: at, morph, normal, tangent, bones, uv, uv2, color: None }
    }

    /// The parts as scripts name them (`IModelData.POSITION` and the others), in their order.
    pub fn named(format: &[&str]) -> Result<Layout> {
        let mut l = Layout { stride: 0, morph: None, normal: None, tangent: None, bones: None, uv: None, uv2: None, color: None };
        for (i, part) in format.iter().enumerate() {
            let at = l.stride;
            l.stride += match *part {
                "position" if i == 0 => 3,
                "normal" => {
                    l.normal = Some(at);
                    3
                }
                "tangentSigned" => {
                    l.tangent = Some(at);
                    4
                }
                "uv" => {
                    l.uv = Some(at);
                    2
                }
                "uvVec4" => {
                    (l.uv, l.uv2) = (Some(at), Some(at + 2));
                    4
                }
                "color" => {
                    l.color = Some(at);
                    4
                }
                other => bail!("vertices with {other} in place {i}"),
            };
        }
        if l.stride == 0 {
            bail!("vertices without a position");
        }
        Ok(l)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mesh {
    pub material: String,
    /// The material of each skin, the first being `material`; a scene object picks one (`skin`).
    pub skins: Vec<String>,
    pub layout: Layout,
    pub vertices: Vec<f32>,
    pub indices: Vec<u32>,
}

impl Mesh {
    /// Whether its vertices are whole and its triangles have all their corners.
    pub fn check(&self) -> Result<()> {
        if !self.vertices.len().is_multiple_of(self.layout.stride) {
            bail!("{} numbers are not whole vertices of {}", self.vertices.len(), self.layout.stride);
        }
        let n = self.vertices.len() / self.layout.stride;
        if self.indices.iter().any(|&i| i as usize >= n) {
            bail!("triangles point past the {n} vertices");
        }
        Ok(())
    }
}

pub struct Reader<'a> {
    pub data: &'a [u8],
    pub at: usize,
}

impl Reader<'_> {
    pub fn bytes(&mut self, n: usize) -> Result<&[u8]> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.data.len()).context("the model file ends too early")?;
        let b = &self.data[self.at..end];
        self.at = end;
        Ok(b)
    }

    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into()?))
    }

    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.bytes(2)?.try_into()?))
    }

    /// One byte that says whether something follows.
    pub fn flag(&mut self) -> Result<bool> {
        Ok(self.bytes(1)?[0] != 0)
    }

    pub fn text(&mut self) -> Result<String> {
        let rest = &self.data[self.at..];
        let end = rest.iter().position(|&b| b == 0).context("unterminated name in the model file")?;
        let s = String::from_utf8_lossy(&rest[..end]).into_owned();
        self.at += end + 1;
        Ok(s)
    }
}

/// Whether the file has animations of a skeleton (`MDLA`: the tag with its
/// NUL, where the block ends, how many there are).
pub fn has_animations(data: &[u8]) -> bool {
    data.windows(17).any(|w| w.starts_with(b"MDLA") && w[4..8].iter().all(u8::is_ascii_digit) && w[8] == 0 && w[13..17] != [0; 4])
}

/// Read the meshes of a `.mdl` file.
///
/// Newer files (`MDLV0026` is one) put a bounding box and a flags word of its
/// own before the vertices of every mesh. Which form a file has is told by
/// whether its vertices come out whole, so the older form is tried first.
pub fn parse(data: &[u8]) -> Result<Vec<Mesh>> {
    parse_to_end(data).map(|(meshes, _)| meshes)
}

/// The meshes, and where the last triangle ends in the file.
pub fn parse_to_end(data: &[u8]) -> Result<(Vec<Mesh>, usize)> {
    if data.len() < 9 || &data[..4] != b"MDLV" {
        bail!("not a model file");
    }
    read(data, false).or_else(|first| read(data, true).map_err(|_| first))
}

fn read(data: &[u8], per_mesh_flags: bool) -> Result<(Vec<Mesh>, usize)> {
    let mut r = Reader { data, at: 9 };
    let flags = r.u32()?;
    let skins = r.u32()?.max(1);
    let count = r.u32()?;
    if skins > 64 {
        bail!("implausible number of skins ({skins})");
    }
    if count > 4096 {
        bail!("implausible number of meshes ({count})");
    }
    // Six of them since `MDLV0023`, two in `MDLV0021`; no file of 22 was seen.
    let between = if data[4..8] < b"0023"[..] { 2 } else { 6 };
    let mut layout = Layout::from_flags(flags);
    let mut meshes = Vec::new();
    for _ in 0..count {
        let skins = (0..skins).map(|_| r.text()).collect::<Result<Vec<_>>>()?;
        let material = skins[0].clone();
        let _ = r.u32()?;
        let mut flags = flags;
        if per_mesh_flags {
            // The corners of the box the mesh fits in: not needed to draw it.
            r.bytes(24)?;
            flags = r.u32()?;
            layout = Layout::from_flags(flags);
        }
        let size = r.u32()? as usize;
        // An empty box read as the size of the vertices.
        if size == 0 && !per_mesh_flags {
            bail!("{material} has no vertices");
        }
        if !size.is_multiple_of(layout.stride * 4) {
            bail!("vertices of {material} do not match the model's flags {flags:#x}");
        }
        let vertices: Vec<f32> = r.bytes(size)?.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
        let n = vertices.len() / layout.stride;
        let size = r.u32()? as usize;
        let indices: Vec<u32> = match r.bytes(size)? {
            long if n > 1 << 16 => long.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect(),
            short => short.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c) as u32).collect(),
        };
        if indices.iter().any(|&i| i as usize >= n) {
            bail!("triangles of {material} point past its vertices");
        }
        meshes.push(Mesh { material, skins, layout, vertices, indices });
        // Zero bytes close each mesh of the newer form; the last one's end may be cut.
        if per_mesh_flags && meshes.len() < count as usize {
            r.bytes(between)?;
        }
    }
    Ok((meshes, r.at))
}

/// A 4×4 matrix, column after column, as OpenGL wants it.
pub type Mat = [f32; 16];

pub const IDENTITY: Mat = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];

pub fn mul(a: &Mat, b: &Mat) -> Mat {
    let mut m = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            m[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    m
}

pub fn translate(x: f32, y: f32, z: f32) -> Mat {
    let mut m = IDENTITY;
    m[12] = x;
    m[13] = y;
    m[14] = z;
    m
}

pub fn scale(x: f32, y: f32, z: f32) -> Mat {
    let mut m = IDENTITY;
    m[0] = x;
    m[5] = y;
    m[10] = z;
    m
}

/// Where a matrix that only moves, turns and scales puts a point.
pub fn put(m: &Mat, p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r])
}

/// Rotation about the x, y and z axes, applied in that order.
pub fn rotate(x: f32, y: f32, z: f32) -> Mat {
    let (sx, cx) = x.sin_cos();
    let (sy, cy) = y.sin_cos();
    let (sz, cz) = z.sin_cos();
    let rx = [1., 0., 0., 0., 0., cx, sx, 0., 0., -sx, cx, 0., 0., 0., 0., 1.];
    let ry = [cy, 0., -sy, 0., 0., 1., 0., 0., sy, 0., cy, 0., 0., 0., 0., 1.];
    let rz = [cz, sz, 0., 0., -sz, cz, 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];
    mul(&rz, &mul(&ry, &rx))
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn normalize(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt();
    if l > 0.0 {
        [a[0] / l, a[1] / l, a[2] / l]
    } else {
        a
    }
}

/// The camera's view, and its right and up directions in the world.
pub fn look_at(eye: [f32; 3], center: [f32; 3], up: [f32; 3]) -> (Mat, [f32; 3], [f32; 3]) {
    let f = normalize(sub(center, eye));
    let s = normalize(cross(f, up));
    let u = cross(s, f);
    let m = [s[0], u[0], -f[0], 0., s[1], u[1], -f[1], 0., s[2], u[2], -f[2], 0., -dot(s, eye), -dot(u, eye), dot(f, eye), 1.];
    (m, s, u)
}

/// Perspective projection; `fov` is the vertical angle in degrees.
pub fn perspective(fov: f32, aspect: f32, near: f32, far: f32) -> Mat {
    let f = 1.0 / (fov.to_radians() / 2.0).tan();
    let d = near - far;
    [f / aspect, 0., 0., 0., 0., f, 0., 0., 0., 0., (far + near) / d, -1., 0., 0., 2.0 * far * near / d, 0.]
}

pub fn ortho(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) -> Mat {
    let (w, h, d) = (right - left, top - bottom, far - near);
    [2. / w, 0., 0., 0., 0., 2. / h, 0., 0., 0., 0., -2. / d, 0., -(right + left) / w, -(top + bottom) / h, -(far + near) / d, 1.]
}

/// What turns the normals of a thing that `world` places: they keep their length, however large the thing is made.
/// Shaders count on that, and take longer ones for stronger light.
pub fn normals(world: &Mat) -> Mat {
    let back = inverse(world);
    let turned: Mat = std::array::from_fn(|i| back[i % 4 * 4 + i / 4]);
    let column = |c: usize| [turned[c * 4], turned[c * 4 + 1], turned[c * 4 + 2]];
    let size = dot(column(0), cross(column(1), column(2))).abs().cbrt();
    if size > 0.0 && size.is_finite() {
        turned.map(|n| n / size)
    } else {
        turned
    }
}

/// The inverse of a matrix, or the identity when there is none.
pub fn inverse(m: &Mat) -> Mat {
    // Cofactor expansion, as in the classic MESA gluInvertMatrix.
    let mut inv = [0.0f32; 16];
    inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15] + m[9] * m[7] * m[14] + m[13] * m[6] * m[11]
        - m[13] * m[7] * m[10];
    inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15] - m[8] * m[7] * m[14] - m[12] * m[6] * m[11]
        + m[12] * m[7] * m[10];
    inv[8] =
        m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15] + m[8] * m[7] * m[13] + m[12] * m[5] * m[11] - m[12] * m[7] * m[9];
    inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14] - m[8] * m[6] * m[13] - m[12] * m[5] * m[10]
        + m[12] * m[6] * m[9];
    inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15] - m[9] * m[3] * m[14] - m[13] * m[2] * m[11]
        + m[13] * m[3] * m[10];
    inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15] + m[8] * m[3] * m[14] + m[12] * m[2] * m[11]
        - m[12] * m[3] * m[10];
    inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15] - m[8] * m[3] * m[13] - m[12] * m[1] * m[11]
        + m[12] * m[3] * m[9];
    inv[13] =
        m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14] + m[8] * m[2] * m[13] + m[12] * m[1] * m[10] - m[12] * m[2] * m[9];
    inv[2] =
        m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15] + m[5] * m[3] * m[14] + m[13] * m[2] * m[7] - m[13] * m[3] * m[6];
    inv[6] =
        -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15] - m[4] * m[3] * m[14] - m[12] * m[2] * m[7] + m[12] * m[3] * m[6];
    inv[10] =
        m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15] + m[4] * m[3] * m[13] + m[12] * m[1] * m[7] - m[12] * m[3] * m[5];
    inv[14] =
        -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14] - m[4] * m[2] * m[13] - m[12] * m[1] * m[6] + m[12] * m[2] * m[5];
    inv[3] =
        -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11] - m[5] * m[3] * m[10] - m[9] * m[2] * m[7] + m[9] * m[3] * m[6];
    inv[7] =
        m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11] + m[4] * m[3] * m[10] + m[8] * m[2] * m[7] - m[8] * m[3] * m[6];
    inv[11] =
        -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11] - m[4] * m[3] * m[9] - m[8] * m[1] * m[7] + m[8] * m[3] * m[5];
    inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10] + m[4] * m[2] * m[9] + m[8] * m[1] * m[6] - m[8] * m[2] * m[5];
    let det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
    if det.abs() < 1e-12 {
        return IDENTITY;
    }
    inv.map(|v| v / det)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(flags: u32, vertices: &[f32], indices: &[u16]) -> Vec<u8> {
        let mut d = b"MDLV0014\0".to_vec();
        for w in [flags, 1, 1] {
            d.extend(w.to_le_bytes());
        }
        d.extend(b"materials/a.json\0");
        d.extend(0u32.to_le_bytes());
        d.extend(((vertices.len() * 4) as u32).to_le_bytes());
        vertices.iter().for_each(|v| d.extend(v.to_le_bytes()));
        d.extend(((indices.len() * 2) as u32).to_le_bytes());
        indices.iter().for_each(|i| d.extend(i.to_le_bytes()));
        d.push(0);
        d
    }

    #[test]
    fn many_points_need_longer_numbers() {
        let v: Vec<f32> = (0..65_540).flat_map(|i| [i as f32, 0.0, 0.0, 0.5, 1.0]).collect();
        // 65539, 1 and 2, each as two halves.
        let meshes = parse(&model(0x9, &v, &[3, 1, 1, 0, 2, 0])).unwrap();
        assert_eq!(meshes[0].indices, [65_539, 1, 2]);
    }

    #[test]
    fn reads_a_textured_quad() {
        let v: Vec<f32> = (0..4).flat_map(|i| [i as f32, 0.0, 0.0, 0.5, 1.0]).collect();
        let meshes = parse(&model(0x9, &v, &[0, 1, 2, 0, 2, 3])).unwrap();
        assert_eq!(meshes.len(), 1);
        assert_eq!(meshes[0].material, "materials/a.json");
        assert_eq!(
            meshes[0].layout,
            Layout { stride: 5, morph: None, normal: None, tangent: None, bones: None, uv: Some(3), uv2: None, color: None }
        );
        assert_eq!(meshes[0].vertices.len(), 20);
        assert_eq!(meshes[0].indices, [0, 1, 2, 0, 2, 3]);
    }

    #[test]
    fn reads_every_skin_of_a_mesh() {
        // The floor of Audiophile: two skins, so each mesh names two materials.
        let v: Vec<f32> = (0..4).flat_map(|i| [i as f32, 0.0, 0.0, 0.5, 1.0]).collect();
        let mut d = b"MDLV0004\0".to_vec();
        for w in [0x9u32, 2, 1] {
            d.extend(w.to_le_bytes());
        }
        d.extend(b"materials/grid.json\0materials/grid2.json\0");
        d.extend(0u32.to_le_bytes());
        d.extend(((v.len() * 4) as u32).to_le_bytes());
        v.iter().for_each(|x| d.extend(x.to_le_bytes()));
        d.extend(12u32.to_le_bytes());
        [0u16, 1, 2, 0, 2, 3].iter().for_each(|i| d.extend(i.to_le_bytes()));
        let meshes = parse(&d).unwrap();
        assert_eq!(meshes[0].material, "materials/grid.json");
        assert_eq!(meshes[0].skins, ["materials/grid.json", "materials/grid2.json"]);
        assert_eq!(meshes[0].vertices.len(), 20);
    }

    #[test]
    fn reads_meshes_that_carry_their_own_box_and_flags() {
        // Ricepod, MDLV0026: after the skins a box (six floats) and the flags of this mesh.
        let v: Vec<f32> = (0..4).flat_map(|i| [i as f32, 0.0, 0.0, 0.0, 1.0, 0.0, 0.5, 1.0]).collect();
        let mut d = b"MDLV0026\0".to_vec();
        for w in [0xbu32, 1, 1] {
            d.extend(w.to_le_bytes());
        }
        d.extend(b"materials/a.json\0");
        d.extend(0u32.to_le_bytes());
        [-1.0f32, -1.0, -1.0, 1.0, 1.0, 1.0].iter().for_each(|x| d.extend(x.to_le_bytes()));
        d.extend(0xbu32.to_le_bytes());
        d.extend(((v.len() * 4) as u32).to_le_bytes());
        v.iter().for_each(|x| d.extend(x.to_le_bytes()));
        d.extend(12u32.to_le_bytes());
        [0u16, 1, 2, 0, 2, 3].iter().for_each(|i| d.extend(i.to_le_bytes()));
        d.extend([0u8; 6]);
        let meshes = parse(&d).unwrap();
        assert_eq!(meshes[0].material, "materials/a.json");
        assert_eq!(meshes[0].layout.stride, 8);
        assert_eq!(meshes[0].vertices.len(), 32);
        assert_eq!(meshes[0].indices, [0, 1, 2, 0, 2, 3]);
    }

    #[test]
    fn reads_every_mesh_of_a_newer_model() {
        // The ship of Ricepod: three meshes, six zero bytes after each. Older files have two.
        let quad = |d: &mut Vec<u8>, name: &[u8], after: usize| {
            let v: Vec<f32> = (0..4).flat_map(|i| [i as f32, 0.0, 0.0, 0.5, 1.0]).collect();
            d.extend(name);
            d.extend(0u32.to_le_bytes());
            [-1.0f32, -1.0, -1.0, 1.0, 1.0, 1.0].iter().for_each(|x| d.extend(x.to_le_bytes()));
            d.extend(9u32.to_le_bytes());
            d.extend(((v.len() * 4) as u32).to_le_bytes());
            v.iter().for_each(|x| d.extend(x.to_le_bytes()));
            d.extend(12u32.to_le_bytes());
            [0u16, 1, 2, 0, 2, 3].iter().for_each(|i| d.extend(i.to_le_bytes()));
            d.extend(vec![0u8; after]);
        };
        for (version, after) in [(b"MDLV0026\0", 6), (b"MDLV0021\0", 2)] {
            let mut d = version.to_vec();
            for w in [9u32, 1, 3] {
                d.extend(w.to_le_bytes());
            }
            for name in [&b"materials/a.json\0"[..], b"materials/b.json\0", b"materials/c.json\0"] {
                quad(&mut d, name, after);
            }
            d.extend([0u8; 9]);
            let meshes = parse(&d).unwrap();
            assert_eq!(
                meshes.iter().map(|m| m.material.as_str()).collect::<Vec<_>>(),
                ["materials/a.json", "materials/b.json", "materials/c.json"]
            );
            assert!(meshes.iter().all(|m| m.indices.len() == 6 && m.vertices.len() == 20));
        }
    }

    #[test]
    fn normals_keep_their_length() {
        let world = mul(&translate(3.0, -2.0, 7.0), &mul(&rotate(0.3, 0.8, -1.1), &scale(0.005, 0.005, 0.005)));
        let m = normals(&world);
        let n = [0.6, 0.0, 0.8];
        let turned = put(&mul(&m, &IDENTITY), n);
        // Only the upper left part counts.
        let turned: [f32; 3] = std::array::from_fn(|i| turned[i] - m[12 + i]);
        assert!((dot(turned, turned).sqrt() - 1.0).abs() < 1e-3);
        let same = put(&rotate(0.3, 0.8, -1.1), n);
        assert!((0..3).all(|i| (turned[i] - same[i]).abs() < 1e-3), "{turned:?} {same:?}");
    }

    #[test]
    fn knows_vertex_layouts() {
        assert_eq!(Layout::from_flags(0xb).stride, 8);
        assert_eq!(
            Layout::from_flags(0xf),
            Layout { stride: 12, morph: None, normal: Some(3), tangent: Some(6), bones: None, uv: Some(10), uv2: None, color: None }
        );
        assert_eq!(Layout::from_flags(0x27).stride, 14);
        assert_eq!(Layout::from_flags(0x27).uv2, Some(12));
        // An eye of a puppet with blend shapes.
        let eye = Layout::from_flags(0x0181_000e);
        assert_eq!((eye.stride, eye.normal, eye.tangent, eye.bones, eye.uv), (21, Some(4), Some(7), Some(11), Some(19)));
        assert_eq!(
            Layout::from_flags(0x0180_0009),
            Layout { stride: 13, morph: None, normal: None, tangent: None, bones: Some(3), uv: Some(11), uv2: None, color: None }
        );
    }

    #[test]
    fn rejects_broken_models() {
        assert!(parse(b"MDLV0014\0").is_err());
        assert!(parse(&model(0x9, &[0.0; 5], &[0, 1, 2])).is_err());
        assert!(parse(&model(0x9, &[0.0; 6], &[0])).is_err());
    }

    #[test]
    fn matrices_invert_and_look() {
        let m = mul(&translate(1.0, 2.0, 3.0), &mul(&rotate(0.3, 0.2, 0.1), &scale(2.0, 2.0, 2.0)));
        let i = mul(&m, &inverse(&m));
        assert!(i.iter().zip(IDENTITY).all(|(a, b)| (a - b).abs() < 1e-5));
        let (view, right, up) = look_at([0.0, 0.0, 5.0], [0.0; 3], [0.0, 1.0, 0.0]);
        assert_eq!(view[14], -5.0);
        assert_eq!((right, up), ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
    }
}
