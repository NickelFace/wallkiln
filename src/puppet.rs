// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! puppet.rs — Pictures that move with bones (Wallpaper Engine's puppet warp).
//!
//! The picture is cut into triangles in a `.mdl` file, whose mesh `model.rs` reads and whose bones
//! `skeleton.rs` reads. Every point of the mesh follows up to four bones.
//!
//! Between the triangles and the bones newer files say
//! - where the points lay before the picture was put together (a byte whether they do, a one, the size in bytes, three numbers
//!   a point), which changes nothing in the picture;
//! - which triangles belong to which bone, in the order they are drawn (a byte whether they do, the size in bytes, then four
//!   numbers for each part: the bone, zero, the first index and how many);
//! - which parts are seen only where others are, by masks (`Clip`).

use anyhow::{bail, Context, Result};
use serde_json::Value;

use crate::model::{self, Mat, Reader};
use crate::skeleton::{whole, Play, Skeleton};
use crate::swing::{Air, Swinging};

/// How many masks may be cut by one another, the first one counted.
pub const MASKS: usize = 2;

/// A corner of the triangles.
struct Point {
    at: [f32; 2],
    uv: [f32; 2],
    /// Up to four bones with how much each one pulls.
    pulls: [(usize, f32); 4],
    /// Its place in the blend shapes, from 1; 0 when none moves it.
    morph: usize,
}

/// Triangles that go together, and the bone they belong to.
#[derive(Debug, Clone, PartialEq)]
struct Part {
    bone: usize,
    from: usize,
    count: usize,
}

/// Parts that are seen only where others are, and where a picture of a mask is white on those.
///
/// In the file: a number of the mask, a zero, the name of its picture, its settings, and two lists, each after how long it is:
/// the parts that are cut, and those that cut them, by their places in the list of all. What the settings mean was seen with
/// Wallpaper Engine 2.9 on files of our own: no wallpaper at hand has any.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    /// The picture, in `materials/`.
    pub mask: String,
    settings: u32,
    cut: Vec<usize>,
    by: Vec<usize>,
}

impl Clip {
    /// The cut parts are light on what is there.
    const LIGHT: u32 = 1;
    /// They are seen where the others are not.
    const INSIDE_OUT: u32 = 2;
    /// The others are not drawn.
    const ALONE: u32 = 4;
    /// The cut ones keep their places in the order; without this they come right after the last of the others.
    const IN_ORDER: u32 = 8;

    fn has(&self, setting: u32) -> bool {
        self.settings & setting != 0
    }
}

/// A piece of the list of triangles: the first index, and how many.
pub type Run = (usize, usize);

/// One thing after another that makes the picture.
#[derive(Debug, Clone, PartialEq)]
pub enum Stroke {
    Draw(Vec<Run>),
    /// Draw these through a mask, maybe as light.
    Cut(Vec<Run>, Through, bool),
}

/// Where parts cut by others are seen.
#[derive(Debug, Clone, PartialEq)]
pub struct Through {
    /// Which of `Puppet::clips` has the picture.
    pub clip: usize,
    pub inside_out: bool,
    /// The parts that cut, in their order; some may be cut themselves.
    pub by: Vec<(Run, Option<Through>)>,
}

/// What animations and scripts change of a puppet besides its bones.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Looks {
    /// Of every bone, when some are not opaque.
    opacities: Option<Vec<f32>>,
    /// Of every blend shape.
    weights: Vec<f32>,
    /// Of every bone, when they are not those the parts were sorted by.
    depths: Option<Vec<i32>>,
}

pub struct Puppet {
    pub skeleton: Skeleton,
    points: Vec<Point>,
    pub indices: Vec<u32>,
    parts: Vec<Part>,
    pub clips: Vec<Clip>,
    /// No point follows any bone.
    pub still: bool,
    /// Where a script puts bones in the next picture, seen from their parents.
    forced: Vec<(usize, Mat)>,
    /// The weights of blend shapes in it.
    weighed: Vec<(usize, f32)>,
}

/// Add a step to others, or to the last one if it is drawn the same way.
fn add(steps: &mut Vec<Stroke>, step: Option<Stroke>) {
    match (steps.last_mut(), step) {
        (Some(Stroke::Draw(all)), Some(Stroke::Draw(more))) => all.extend(more),
        (Some(Stroke::Cut(all, t, light)), Some(Stroke::Cut(more, u, same))) if *t == u && *light == same => all.extend(more),
        (_, step) => steps.extend(step),
    }
}

/// The parts, and which of them are cut.
fn parts(r: &mut Reader, bones: usize, indices: usize) -> Result<(Vec<Part>, Vec<Clip>)> {
    if r.flag()? {
        r.u32()?;
        let size = r.u32()? as usize;
        r.bytes(size)?;
    }
    let mut parts = Vec::new();
    if r.flag()? {
        for _ in 0..r.u32()? / 16 {
            let [bone, _, from, count] = [r.u32()?, r.u32()?, r.u32()?, r.u32()?].map(|n| n as usize);
            if bone >= bones || from.checked_add(count).is_none_or(|end| end > indices) {
                bail!("a part of the puppet is not in it");
            }
            parts.push(Part { bone, from, count });
        }
    }
    let mut clips = Vec::new();
    for _ in 0..r.u32()? {
        r.bytes(8)?;
        let mask = r.text()?;
        let settings = r.u32()?;
        let mut list = || {
            let list = (0..r.u32()?).map(|_| r.u32().map(|n| n as usize)).collect::<Result<Vec<_>>>()?;
            if list.iter().any(|n| *n >= parts.len()) {
                bail!("a mask is for a part that is not there");
            }
            Ok(list)
        };
        clips.push(Clip { mask, settings, cut: list()?, by: list()? });
    }
    Ok((parts, clips))
}

impl Puppet {
    pub fn read(data: &[u8]) -> Result<Puppet> {
        let (meshes, end) = model::parse_to_end(data)?;
        let mesh = meshes.first().context("a puppet without triangles")?;
        let uv = mesh.layout.uv.context("the triangles have no place in the picture")?;
        let pull = mesh.layout.bones;
        let skeleton = match Skeleton::read(data)? {
            Some(s) => s,
            // Triangles were made for the picture, but no bones yet: they only say which part of it is seen.
            None if pull.is_none() => Skeleton::default(),
            None => bail!("a puppet without a skeleton"),
        };
        let points = mesh.vertices.chunks_exact(mesh.layout.stride).map(|v| {
            let pulls = pull.map_or([(0, 0.0); 4], |at| std::array::from_fn(|i| (v[at + i].to_bits() as usize, v[at + 4 + i])));
            let morph = mesh.layout.morph.map_or(0, |at| v[at].max(0.0) as usize);
            Point { at: [v[0], v[1]], uv: [v[uv], v[uv + 1]], pulls, morph }
        });
        let points: Vec<_> = points.collect();
        if points.iter().flat_map(|p| p.pulls).any(|(bone, weight)| bone >= skeleton.bones.len() && weight != 0.0) {
            bail!("the triangles follow bones that are not there");
        }
        // Older files say nothing of this.
        let known = parts(&mut Reader { data, at: end }, skeleton.bones.len(), mesh.indices.len());
        let (parts, clips) = known.unwrap_or_default();
        Ok(Puppet {
            skeleton,
            points,
            indices: mesh.indices.clone(),
            parts,
            clips,
            still: pull.is_none(),
            forced: Vec::new(),
            weighed: Vec::new(),
        })
    }

    /// Take a bone's place from a script, if there is such a bone.
    pub fn force(&mut self, forced: Vec<(usize, Mat)>) {
        self.forced = forced;
        self.forced.retain(|(bone, m)| *bone < self.skeleton.bones.len() && m.iter().all(|v| v.is_finite()));
    }

    /// Take the weights of blend shapes from a script.
    pub fn weigh(&mut self, weighed: Vec<(usize, f32)>) {
        self.weighed = weighed;
        self.weighed.retain(|w| w.1.is_finite());
    }

    /// What else changes at `time`.
    pub fn looks(&self, plays: &[Play], time: f32) -> Looks {
        if !self.skeleton.changes_looks() && self.weighed.is_empty() {
            return Looks::default();
        }
        let weights = self.skeleton.weights(plays, &self.weighed, time, 0);
        Looks { opacities: self.skeleton.opacities(plays, time), weights, depths: self.skeleton.depths(plays, time) }
    }

    /// How to draw the triangles; `None` when all at once, as they are.
    pub fn steps(&self, looks: &Looks) -> Option<Vec<Stroke>> {
        if self.parts.is_empty() || self.clips.is_empty() && looks.depths.is_none() {
            return None;
        }
        let mut order: Vec<usize> = (0..self.parts.len()).collect();
        if let Some(depths) = &looks.depths {
            order.sort_by_key(|p| (depths[self.parts[*p].bone], self.parts[*p].bone));
        }
        let place = |part: &usize| order.iter().position(|p| p == part);
        let mut steps: Vec<Stroke> = Vec::new();
        for (i, part) in order.iter().enumerate() {
            if self.clips.iter().any(|c| c.cut.contains(part) && c.has(Clip::IN_ORDER)) {
                add(&mut steps, self.cut(*part, &order, 0));
            }
            let shown = !self.clips.iter().any(|c| c.cut.contains(part) || c.has(Clip::ALONE) && c.by.contains(part));
            add(&mut steps, shown.then(|| Stroke::Draw(vec![(self.parts[*part].from, self.parts[*part].count)])));
            for c in self.clips.iter().filter(|c| !c.has(Clip::IN_ORDER) && c.by.iter().filter_map(place).max() == Some(i)) {
                order.iter().filter(|p| c.cut.contains(p)).for_each(|p| add(&mut steps, self.cut(*p, &order, 0)));
            }
        }
        Some(steps)
    }

    /// A part that others cut. Those may be cut too: `deep` says by how many we came here.
    fn cut(&self, part: usize, order: &[usize], deep: usize) -> Option<Stroke> {
        let (clip, c) = self.clips.iter().enumerate().find(|(_, c)| c.cut.contains(&part))?;
        let run = |p: usize| (self.parts[p].from, self.parts[p].count);
        let by = order.iter().filter(|p| c.by.contains(p)).map(|p| {
            let through = if deep < MASKS - 1 { self.cut(*p, order, deep + 1) } else { None };
            let through = through.and_then(|s| if let Stroke::Cut(_, t, _) = s { Some(t) } else { None });
            (run(*p), through)
        });
        let through = Through { clip, inside_out: c.has(Clip::INSIDE_OUT), by: by.collect() };
        Some(Stroke::Cut(vec![run(part)], through, c.has(Clip::LIGHT)))
    }

    pub fn swings(&self) -> bool {
        self.skeleton.swings()
    }

    /// What scripts can know of it before anything moves.
    pub fn facts(&self) -> Value {
        self.skeleton.facts()
    }

    /// Where each bone is at `time`, seen from the picture. `swinging` is what its bones remember, and with it the place of the
    /// picture in its own points.
    pub fn bones(&self, plays: &[Play], time: f32, swinging: Option<(&mut Swinging, [f32; 2], &Air)>) -> Vec<Mat> {
        let parents = self.skeleton.parents();
        let own = |t| {
            let mut own = self.skeleton.posed(plays, t);
            self.forced.iter().for_each(|(bone, m)| own[*bone] = *m);
            own
        };
        match swinging {
            Some((s, body, air)) if self.swings() => s.at(time, body, air, &parents, &self.skeleton.swings, own),
            _ => whole(&parents, &own(time)),
        }
    }

    /// The points as `x y z u v`, how clear they are and how they are turned, the position in parts of a picture of this size,
    /// from its top left. The turn is where the way to the right leads, less that way itself. `bones` is what `bones` gave.
    pub fn vertices(&self, bones: &[Mat], looks: &Looks, size: (f32, f32)) -> Vec<f32> {
        let bones: Vec<Mat> = bones.iter().zip(&self.skeleton.bones).map(|(w, b)| model::mul(w, &b.unbind)).collect();
        let mut out = Vec::with_capacity(self.points.len() * 8);
        let shapes = self.skeleton.shapes.first();
        for Point { at: [x, y], uv, pulls, morph } in &self.points {
            let (way, mut opacity) = match morph {
                0 => ([0.0; 3], 1.0),
                n => shapes.map_or(([0.0; 3], 1.0), |s| s.at(n - 1, &looks.weights)),
            };
            let (x, y) = (x + way[0], y + way[1]);
            if self.still {
                out.extend([x / size.0 + 0.5, 0.5 - y / size.1, 0.0, uv[0], uv[1], 1.0 - opacity, 0.0, 0.0]);
                continue;
            }
            if let Some(all) = &looks.opacities {
                let sum: f32 = pulls.iter().filter_map(|(bone, weight)| Some(all.get(*bone)? * weight)).sum();
                opacity *= sum.clamp(0.0, 1.0);
            }
            let (mut to, mut right) = ([0.0; 2], [0.0; 2]);
            for (bone, weight) in pulls.iter().filter(|p| p.1 != 0.0) {
                let m = &bones[*bone];
                to[0] += (m[0] * x + m[4] * y + m[12]) * weight;
                to[1] += (m[1] * x + m[5] * y + m[13]) * weight;
                right[0] += m[0] * weight;
                right[1] += m[1] * weight;
            }
            out.extend([to[0] / size.0 + 0.5, 0.5 - to[1] / size.1, 0.0, uv[0], uv[1], 1.0 - opacity, right[0] - 1.0, right[1]]);
        }
        out
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A square of 100×100 on two bones: the left half follows the first, the right half the
    /// second, whose rest is 10 further up when `lifted`. Its animations: id, mode, and how far the
    /// second bone goes to the right in their two frames.
    pub(crate) fn file(lifted: bool, animations: &[(u32, &str, f32)]) -> Vec<u8> {
        let mut d = b"MDLV0013\0".to_vec();
        [0x0180_0009u32, 1, 1].iter().for_each(|w| d.extend(w.to_le_bytes()));
        d.extend(b"materials/a.json\0\0\0\0\0");
        d.extend((4u32 * 52).to_le_bytes());
        for (x, y, bone) in [(-50.0f32, 50.0f32, 0u32), (50.0, 50.0, 1), (50.0, -50.0, 1), (-50.0, -50.0, 0)] {
            [x, y, 0.0].iter().for_each(|v| d.extend(v.to_le_bytes()));
            [bone, 0, 0, 0].iter().for_each(|v| d.extend(v.to_le_bytes()));
            [1.0f32, 0.0, 0.0, 0.0, x / 100.0 + 0.5, 0.5 - y / 100.0].iter().for_each(|v| d.extend(v.to_le_bytes()));
        }
        d.extend(12u32.to_le_bytes());
        [0u16, 1, 2, 0, 2, 3].iter().for_each(|i| d.extend(i.to_le_bytes()));
        let at = [model::translate(-50.0, 0.0, 0.0), model::translate(100.0, 0.0, 0.0)];
        let bone = |d: &mut Vec<u8>, m: &Mat| m.iter().for_each(|v| d.extend(v.to_le_bytes()));
        let close = |d: &mut Vec<u8>, from: usize| {
            let end = d.len() as u32;
            d[from + 9..from + 13].copy_from_slice(&end.to_le_bytes());
        };
        let from = d.len();
        d.extend(b"MDLS0002\0\0\0\0\0");
        d.extend(2u32.to_le_bytes());
        for (parent, m) in [(-1i32, &at[0]), (0, &at[1])] {
            d.push(0);
            d.extend(1u32.to_le_bytes());
            d.extend(parent.to_le_bytes());
            d.extend(64u32.to_le_bytes());
            bone(&mut d, m);
            d.push(0);
        }
        d.extend([0, 0, lifted as u8]);
        let up = if lifted { 10.0 } else { 0.0 };
        if lifted {
            bone(&mut d, &at[0]);
            bone(&mut d, &model::translate(100.0, up, 0.0));
        }
        d.extend([0; 7]);
        close(&mut d, from);
        let from = d.len();
        d.extend(b"MDLA0005\0\0\0\0\0");
        d.extend((animations.len() as u32).to_le_bytes());
        for (id, mode, far) in animations {
            [*id, 0].iter().for_each(|v| d.extend(v.to_le_bytes()));
            d.extend(format!("Wave\0{mode}\0").as_bytes());
            d.extend(1.0f32.to_le_bytes());
            [2u32, 0, 2].iter().for_each(|v| d.extend(v.to_le_bytes()));
            for (x, y, step) in [(-50.0, 0.0, 0.0), (100.0, up, far / 2.0)] {
                [0u32, 3 * 36].iter().for_each(|v| d.extend(v.to_le_bytes()));
                for frame in 0..3 {
                    let pose = [x + step * frame as f32, y, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0f32];
                    pose.iter().for_each(|v| d.extend(v.to_le_bytes()));
                }
            }
            d.extend([0; 34]);
        }
        close(&mut d, from);
        d
    }

    fn play(animation: u32, additive: bool, blend: f32, rate: f32) -> Play {
        Play { animation, additive, blend, rate, from: 0.0 }
    }

    /// Where the top right corner is, in points of the square from its middle.
    fn corner(p: &Puppet, plays: &[Play], time: f32) -> [f32; 2] {
        let v = p.vertices(&p.bones(plays, time, None), &p.looks(plays, time), (100.0, 100.0));
        assert_eq!((v[0], v[1]), (0.0, 0.0), "the left half stays");
        [(v[8] - 0.5) * 100.0, (0.5 - v[9]) * 100.0].map(|v| (v * 100.0).round() / 100.0)
    }

    #[test]
    fn points_follow_their_bones() {
        let p = Puppet::read(&file(false, &[(7, "loop", 20.0), (8, "mirror", 20.0), (9, "single", 20.0)])).unwrap();
        assert_eq!((p.skeleton.bones.len(), p.facts()["animations"].as_array().unwrap().len(), p.indices.len()), (2, 3, 6));
        assert!(!p.swings() && !p.skeleton.chains);
        assert_eq!(corner(&p, &[], 1.0), [50.0, 50.0]);
        assert_eq!(corner(&p, &[play(5, false, 1.0, 1.0)], 1.0), [50.0, 50.0], "an animation that is not there");
        let at = |id, time| corner(&p, &[play(id, false, 1.0, 1.0)], time)[0];
        assert_eq!([at(7, 0.5), at(7, 1.5), at(7, 2.5)], [55.0, 65.0, 55.0]);
        assert_eq!([at(8, 1.5), at(8, 2.5), at(8, 4.5)], [65.0, 65.0, 55.0]);
        assert_eq!([at(9, 1.5), at(9, 9.0)], [65.0, 70.0]);
        assert_eq!(corner(&p, &[play(7, false, 0.5, 2.0)], 0.5), [55.0, 50.0]);
        let periods = [7, 8, 9].map(|id| p.skeleton.period(&[play(id, false, 1.0, 0.5)]));
        assert_eq!(periods, [4.0, 8.0, 0.0]);
    }

    #[test]
    fn triangles_without_bones_stay() {
        let mut d = b"MDLV0013\0".to_vec();
        [9u32, 1, 1].iter().for_each(|w| d.extend(w.to_le_bytes()));
        d.extend(b"materials/a.json\0\0\0\0\0");
        d.extend((3u32 * 20).to_le_bytes());
        for v in [[-25.0f32, 25.0, 0.0, 0.25, 0.25], [25.0, 25.0, 0.0, 0.75, 0.25], [25.0, -25.0, 0.0, 0.75, 0.75]] {
            v.iter().for_each(|v| d.extend(v.to_le_bytes()));
        }
        d.extend(6u32.to_le_bytes());
        [0u16, 1, 2].iter().for_each(|i| d.extend(i.to_le_bytes()));
        d.extend([0; 11]);
        let p = Puppet::read(&d).unwrap();
        let v = p.vertices(&p.bones(&[play(1, false, 1.0, 1.0)], 1.0, None), &p.looks(&[], 1.0), (100.0, 100.0));
        assert_eq!(v[8..16], [0.75, 0.25, 0.0, 0.75, 0.25, 0.0, 0.0, 0.0]);
        assert_eq!((p.indices.len(), p.swings(), p.steps(&Looks::default()).is_none()), (3, false, true));
    }

    #[test]
    fn animations_add_up_from_the_rest() {
        let p = Puppet::read(&file(true, &[(7, "loop", 20.0), (8, "loop", -8.0)])).unwrap();
        assert_eq!(corner(&p, &[], 0.0), [50.0, 60.0], "the rest is not where it was bound");
        let both = [play(7, true, 1.0, 1.0), play(8, true, 0.5, 1.0)];
        assert_eq!(corner(&p, &both, 1.0), [58.0, 60.0]);
        // One that does not add replaces what came before it.
        assert_eq!(corner(&p, &[both[0].clone(), play(8, false, 1.0, 1.0)], 1.0), [46.0, 60.0]);
    }

    #[test]
    fn parts_cut_others_and_change_places() {
        let mut p = Puppet::read(&file(false, &[])).unwrap();
        let clip = |settings, cut: &[usize], by: &[usize]| Clip { mask: String::new(), settings, cut: cut.to_vec(), by: by.to_vec() };
        p.parts = (0..4).map(|i| Part { bone: i, from: i * 3, count: 3 }).collect();
        let none = Looks::default();
        assert!(p.steps(&none).is_none());
        // The last goes behind the second, drawn right after the first, which is its bone before.
        let deep = Looks { depths: Some(vec![0, 100, 200, 50]), ..Looks::default() };
        assert_eq!(p.steps(&deep), Some(vec![Stroke::Draw(vec![(0, 3), (9, 3), (3, 3), (6, 3)])]));
        let through = |inside_out, by| Through { clip: 0, inside_out, by };
        let by_second = vec![((3, 3), None)];
        // What is cut comes right after what cuts it.
        p.clips = vec![clip(0, &[3], &[1])];
        let cut = |light, t| Stroke::Cut(vec![(9, 3)], t, light);
        let wanted = vec![Stroke::Draw(vec![(0, 3), (3, 3)]), cut(false, through(false, by_second.clone())), Stroke::Draw(vec![(6, 3)])];
        assert_eq!(p.steps(&none), Some(wanted));
        // Light where the other is not, which is hidden, and in the order of all.
        p.clips = vec![clip(1 | 2 | 4 | 8, &[3], &[1])];
        assert_eq!(p.steps(&none), Some(vec![Stroke::Draw(vec![(0, 3), (6, 3)]), cut(true, through(true, by_second.clone()))]));
        // One that is cut by one that is cut.
        p.clips = vec![clip(0, &[2], &[1]), clip(0, &[3], &[2])];
        let steps = p.steps(&none).unwrap();
        let inner = through(false, by_second);
        assert_eq!(steps[2], cut(false, Through { clip: 1, inside_out: false, by: vec![((6, 3), Some(inner))] }));
        // Masks that cut each other do not go on for ever.
        p.clips = vec![clip(0, &[2], &[3]), clip(0, &[3], &[2])];
        assert!(p.steps(&none).is_some());
    }

    #[test]
    fn broken_puppets_are_refused() {
        let whole = file(true, &[(7, "loop", 20.0)]);
        for cut in 0..whole.len() {
            let _ = Puppet::read(&whole[..cut]);
        }
        assert!(Puppet::read(&whole[..400]).is_err());
    }

    #[test]
    fn plays_what_the_scene_shows() {
        let object = serde_json::json!({"animationlayers": [
            {"animation": 7, "additive": true, "blend": {"user": "much", "value": 0.5}, "rate": 2, "visible": true},
            {"animation": 8, "visible": {"user": "wave", "value": false}},
            {"animation": 9}
        ]});
        assert_eq!(Play::all(&object), [play(7, true, 0.5, 2.0), play(9, false, 1.0, 1.0)]);
        assert_eq!(Play::all(&Value::Null), []);
    }

    #[test]
    fn scripts_move_bones_and_run_animations() {
        let mut p = Puppet::read(&file(false, &[(7, "loop", 20.0)])).unwrap();
        let facts = p.facts();
        assert_eq!((facts["bones"][0][1].as_i64(), facts["bones"][1][1].as_i64()), (Some(-1), Some(0)));
        assert_eq!(facts["animations"][0], serde_json::json!({"id": 7, "name": "Wave", "mode": "loop", "fps": 1.0, "frames": 2}));
        // Held at its frame and a half, whatever the time.
        let held = Play { from: 1.5, ..play(7, false, 1.0, 0.0) };
        assert_eq!(corner(&p, std::slice::from_ref(&held), 9.0), [65.0, 50.0]);
        p.force(vec![(1, model::translate(100.0, 30.0, 0.0)), (9, model::translate(0.0, 0.0, 0.0))]);
        assert_eq!(corner(&p, &[held], 0.0), [50.0, 80.0]);
        p.force(Vec::new());
        assert_eq!(corner(&p, &[], 0.0), [50.0, 50.0]);
        // A quarter to the left: what led to the right leads up.
        p.force(vec![(1, model::rotate(0.0, 0.0, std::f32::consts::FRAC_PI_2))]);
        let v = p.vertices(&p.bones(&[], 0.0, None), &Looks::default(), (100.0, 100.0));
        assert_eq!(v[5..8], [0.0, 0.0, 0.0]);
        assert!((v[14] + 1.0).abs() < 1e-5 && (v[15] - 1.0).abs() < 1e-5);
    }
}
