// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! morph.rs: blend shapes, other places for the points of a mesh that it may go to by a weight.
//!
//! The block `MDMP` of a `.mdl` file has, for every mesh of the file, how many shapes there are (16 bits). If there are some,
//! then how far the largest number leads, how many points each shape has, and for each shape a number, a zero, its name and two
//! lists, each after its size in bytes: where every point goes (three 16-bit numbers), then
//! - in pictures how opaque it is there (one number). The points of the mesh say which of these is theirs, from 1;
//! - in 3D models how its normal turns (three numbers). There every point of the mesh has one, in the same order.
//!
//! The sums are those of `morph_vertex_v1.h` and `model_vertex_v1.h` of Wallpaper Engine.

use anyhow::{bail, Result};

use crate::model::{Mesh, Reader};

/// How much of the normals' way is in the numbers for it: twice the root of three, rounded as the shaders have it.
const LEAN: f32 = 3.465;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shapes {
    pub shapes: Vec<Shape>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub name: String,
    /// How far each point goes.
    ways: Vec<[f32; 3]>,
    /// How opaque each point is in the end; empty when the file does not say.
    opacities: Vec<f32>,
    leans: Vec<[f32; 3]>,
}

fn numbers(r: &mut Reader) -> Result<Vec<f32>> {
    let size = r.u32()? as usize;
    Ok(r.bytes(size)?.as_chunks::<2>().0.iter().map(|b| (i16::from_le_bytes(*b) as f32 / 32767.0).max(-1.0)).collect())
}

fn threes(all: &[f32], by: f32) -> Vec<[f32; 3]> {
    all.as_chunks::<3>().0.iter().map(|v| v.map(|c| c * by)).collect()
}

/// The shapes of each of so many meshes, which may have none.
pub fn read(data: &[u8], meshes: usize) -> Result<Vec<Shapes>> {
    let Some((at, end, _)) = crate::skeleton::block(data, b"MDMP", 0) else { return Ok(vec![Shapes::default(); meshes]) };
    let mut r = Reader { data: &data[..end], at };
    let mesh = |_| {
        let count = r.u16()?;
        if count == 0 {
            return Ok(Shapes::default());
        }
        let far = f32::from_bits(r.u32()?);
        let points = r.u32()? as usize;
        if !far.is_finite() {
            bail!("blend shapes lead to nowhere");
        }
        let shape = |_| {
            r.bytes(8)?;
            let name = r.text()?;
            let ways = threes(&numbers(&mut r)?, far);
            let rest = numbers(&mut r)?;
            if ways.len() != points || rest.len() != points && rest.len() != points * 3 {
                bail!("the blend shape {name} has a wrong size");
            }
            let (opacities, leans) = if rest.len() == points { (rest, Vec::new()) } else { (Vec::new(), threes(&rest, LEAN)) };
            Ok(Shape { name, ways, opacities, leans })
        };
        Ok(Shapes { shapes: (0..count).map(shape).collect::<Result<_>>()? })
    };
    (0..meshes).map(mesh).collect()
}

impl Shapes {
    /// How far these weights take a point, and how opaque it is then.
    pub(crate) fn at(&self, point: usize, weights: &[f32]) -> ([f32; 3], f32) {
        let (mut way, mut opacity) = ([0.0; 3], 1.0);
        for (shape, weight) in self.shapes.iter().zip(weights).filter(|(_, w)| **w != 0.0) {
            let to = shape.ways.get(point).copied().unwrap_or_default();
            way = std::array::from_fn(|i| way[i] + to[i] * weight);
            opacity *= 1.0 + (shape.opacities.get(point).copied().unwrap_or(1.0) - 1.0) * weight;
        }
        (way, opacity)
    }

    /// The vertices of a 3D mesh with these weights.
    pub fn bend(&self, mesh: &Mesh, weights: &[f32]) -> Vec<f32> {
        let mut out = mesh.vertices.clone();
        if weights.iter().all(|w| *w == 0.0) {
            return out;
        }
        for (i, v) in out.chunks_exact_mut(mesh.layout.stride).enumerate() {
            let (way, _) = self.at(i, weights);
            v.iter_mut().zip(way).for_each(|(v, w)| *v += w);
            let Some(n) = mesh.layout.normal else { continue };
            let leans = self.shapes.iter().zip(weights).filter_map(|(s, w)| Some((s.leans.get(i)?, w)));
            let normal = leans.fold([v[n], v[n + 1], v[n + 2]], |sum, (l, w)| std::array::from_fn(|k| sum[k] + l[k] * w));
            v[n..n + 3].copy_from_slice(&crate::model::normalize(normal));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Layout;

    #[test]
    fn shapes_move_points_fade_them_and_turn_normals() {
        let shape = |way, opacity, lean| Shape { name: String::new(), ways: vec![way], opacities: opacity, leans: lean };
        let puppet = Shapes { shapes: vec![shape([4.0, 0.0, 0.0], vec![0.5], vec![]), shape([0.0, -2.0, 0.0], vec![0.0], vec![])] };
        assert_eq!(puppet.at(0, &[0.0, 0.0]), ([0.0; 3], 1.0));
        assert_eq!(puppet.at(0, &[0.5, 0.5]), ([2.0, -1.0, 0.0], 0.375));
        assert_eq!(puppet.at(9, &[1.0, 0.0]), ([0.0; 3], 1.0), "a point no shape knows");
        let layout = Layout { stride: 6, normal: Some(3), tangent: None, morph: None, bones: None, uv: None, uv2: None, color: None };
        let mesh = Mesh {
            material: String::new(),
            skins: Vec::new(),
            layout,
            vertices: vec![1.0, 1.0, 1.0, 0.0, 0.0, 1.0],
            indices: vec![0, 0, 0],
        };
        let model = Shapes { shapes: vec![shape([2.0, 0.0, 0.0], vec![], vec![[1.0, 0.0, 0.0]])] };
        assert_eq!(model.bend(&mesh, &[0.0]), mesh.vertices);
        let bent = model.bend(&mesh, &[1.0]);
        assert_eq!(bent[..3], [3.0, 1.0, 1.0]);
        assert!((bent[3] - 0.5f32.sqrt()).abs() < 1e-5 && (bent[5] - 0.5f32.sqrt()).abs() < 1e-5);
    }
}
