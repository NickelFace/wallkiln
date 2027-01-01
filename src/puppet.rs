// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! puppet.rs — Pictures that move with bones (Wallpaper Engine's puppet warp).
//!
//! The picture is cut into triangles in a `.mdl` file, whose mesh `model.rs` reads. After it come
//! the skeleton (`MDLS`) and its animations (`MDLA`), each tag followed by a four digit version, a
//! NUL and where the block ends in the file. Every point of the mesh follows up to four bones. An
//! animation gives the position, the angles and the size of each bone for every frame, and an
//! object of the scene plays some of them at once (`animationlayers`).

use anyhow::{bail, Context, Result};
use serde_json::Value;

use crate::model::{self, Mat, Reader};
use crate::swing::{Air, Swing, Swinging};
use crate::we::{numbers, plain};

/// Where a bone is, seen from its parent: position, angles, size.
type Pose = [f32; 9];

struct Bone {
    name: String,
    parent: Option<usize>,
    /// From the picture as it was drawn to the bone.
    unbind: Mat,
    /// Where it is while nothing moves it.
    rest: Pose,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Loop,
    /// There and back.
    Mirror,
    Single,
}

struct Animation {
    id: u32,
    name: String,
    mode: Mode,
    fps: f32,
    frames: u32,
    /// For each bone, its pose in every frame and in the one after the last.
    tracks: Vec<Vec<Pose>>,
}

/// A corner of the triangles.
struct Point {
    at: [f32; 2],
    uv: [f32; 2],
    /// Up to four bones with how much each one pulls.
    pulls: [(usize, f32); 4],
}

pub struct Puppet {
    bones: Vec<Bone>,
    animations: Vec<Animation>,
    points: Vec<Point>,
    pub indices: Vec<u32>,
    /// How bones swing by themselves.
    swings: Vec<Option<Swing>>,
    /// Some are chains that reach for a point or hang as a rope; they only follow the others here.
    pub chains: bool,
    /// Where a script puts bones in the next picture, seen from their parents.
    forced: Vec<(usize, Mat)>,
}

/// What a script does with the bones of a layer.
#[derive(Debug, Clone, PartialEq)]
pub enum Order {
    /// The animations it plays from now on.
    Plays(Vec<Play>),
    /// Where bones are in this picture only.
    Force(Vec<(usize, Mat)>),
    /// A push for a swinging bone, or for all: points a second, and radians a second.
    Push(Option<usize>, [f32; 2], f32),
    /// A bone, or all, hang still again.
    Still(Option<usize>),
}

/// An animation that a scene plays on a puppet.
#[derive(Debug, Clone, PartialEq)]
pub struct Play {
    animation: u32,
    /// Adds its movement to that of the others, where another replaces them.
    additive: bool,
    blend: f32,
    rate: f32,
    /// Seconds of the animation that had passed when the scene began.
    from: f32,
}

impl Play {
    /// The visible ones of an object's `animationlayers`, in order.
    pub fn all(object: &Value) -> Vec<Play> {
        let layers = object["animationlayers"].as_array().into_iter().flatten();
        layers
            .filter(|l| plain(&l["visible"]).as_bool().unwrap_or(true))
            .filter_map(|l| {
                let number = |k: &str| numbers(&l[k]).first().copied().unwrap_or(1.0);
                Some(Play {
                    animation: u32::try_from(plain(&l["animation"]).as_i64()?).ok()?,
                    additive: plain(&l["additive"]).as_bool().unwrap_or(false),
                    blend: number("blend"),
                    rate: number("rate"),
                    from: numbers(&l["from"]).first().copied().unwrap_or(0.0),
                })
            })
            .collect()
    }

    fn time(&self, time: f32) -> f32 {
        self.from + time * self.rate
    }
}

/// The place after the tag, its version and its NUL, where the block ends, and the version.
fn block(data: &[u8], tag: &[u8; 4], from: usize) -> Option<(usize, usize, u32)> {
    let at = from + data.get(from..)?.windows(9).position(|w| w.starts_with(tag) && w[4..8].iter().all(u8::is_ascii_digit) && w[8] == 0)?;
    let version = std::str::from_utf8(&data[at + 4..at + 8]).ok()?.parse().ok()?;
    let end = u32::from_le_bytes(data.get(at + 9..at + 13)?.try_into().ok()?) as usize;
    (at + 13 <= end && end <= data.len()).then_some((at + 13, end, version))
}

fn floats<const N: usize>(r: &mut Reader) -> Result<[f32; N]> {
    let mut out = [0.0; N];
    for (to, from) in out.iter_mut().zip(r.bytes(N * 4)?.as_chunks::<4>().0) {
        *to = f32::from_le_bytes(*from);
    }
    if out.iter().any(|v| !v.is_finite()) {
        bail!("a number of the skeleton is not finite");
    }
    Ok(out)
}

fn matrix(p: &Pose) -> Mat {
    let turned = model::mul(&model::translate(p[0], p[1], p[2]), &model::rotate(p[3], p[4], p[5]));
    model::mul(&turned, &model::scale(p[6], p[7], p[8]))
}

/// The pose a matrix stands for, turned only in the plane of the picture.
fn pose(m: &Mat) -> Pose {
    let long = |i: usize| (m[i] * m[i] + m[i + 1] * m[i + 1] + m[i + 2] * m[i + 2]).sqrt();
    let flipped = m[0] * m[5] - m[1] * m[4] < 0.0;
    [m[12], m[13], m[14], 0.0, 0.0, m[1].atan2(m[0]), long(0), if flipped { -long(4) } else { long(4) }, long(8)]
}

/// The short way from one angle to another.
fn turn(from: f32, to: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (to - from + PI).rem_euclid(TAU) - PI
}

fn between(a: &Pose, b: &Pose, t: f32) -> Pose {
    std::array::from_fn(|i| if (3..6).contains(&i) { a[i] + turn(a[i], b[i]) * t } else { a[i] + (b[i] - a[i]) * t })
}

/// One animation, if a whole one for `bones` bones begins here.
fn animation(r: &mut Reader, bones: usize) -> Result<Animation> {
    let id = r.u32()?;
    r.u32()?;
    let name = r.text()?;
    let mode = match r.text()?.as_str() {
        "loop" => Mode::Loop,
        "mirror" => Mode::Mirror,
        "single" => Mode::Single,
        other => bail!("unknown way to play ({other})"),
    };
    let [fps] = floats(r)?;
    let frames = r.u32()?;
    r.u32()?;
    if fps <= 0.0 || frames == 0 || r.u32()? as usize != bones {
        bail!("an animation does not fit the skeleton");
    }
    let tracks = (0..bones)
        .map(|_| {
            r.u32()?;
            let size = r.u32()? as usize;
            if size == 0 || !size.is_multiple_of(36) || size > r.data.len() {
                bail!("a track of an animation has a wrong size");
            }
            (0..size / 36).map(|_| floats(r)).collect::<Result<Vec<Pose>>>()
        })
        .collect::<Result<_>>()?;
    Ok(Animation { id, name, mode, fps, frames, tracks })
}

impl Animation {
    fn at(&self, bone: usize, time: f32) -> Pose {
        let (track, frames) = (&self.tracks[bone], self.frames as f32);
        let t = time * self.fps;
        let t = match self.mode {
            Mode::Loop => t.rem_euclid(frames),
            Mode::Mirror => {
                let t = t.rem_euclid(frames * 2.0);
                t.min(frames * 2.0 - t)
            }
            Mode::Single => t.clamp(0.0, frames),
        };
        let last = track.len() - 1;
        let i = (t as usize).min(last);
        between(&track[i], &track[(i + 1).min(last)], t.fract())
    }

    fn period(&self) -> f32 {
        let once = self.frames as f32 / self.fps;
        match self.mode {
            Mode::Loop => once,
            Mode::Mirror => once * 2.0,
            Mode::Single => 0.0,
        }
    }
}

impl Puppet {
    pub fn read(data: &[u8]) -> Result<Puppet> {
        let meshes = model::parse(data)?;
        let mesh = meshes.first().context("a puppet without triangles")?;
        let (Some(uv), Some(pull)) = (mesh.layout.uv, mesh.layout.bones) else { bail!("the triangles follow no bones") };

        let (at, end, _) = block(data, b"MDLS", 0).context("a puppet without a skeleton")?;
        let mut r = Reader { data: &data[..end], at };
        let count = r.u32()? as usize;
        if count == 0 || count > 4096 {
            bail!("implausible number of bones ({count})");
        }
        let (mut names, mut parents) = (Vec::new(), Vec::new());
        let mut bound = Vec::new();
        let (mut swings, mut chains) = (Vec::new(), false);
        for i in 0..count {
            names.push(r.text()?);
            r.u32()?;
            let parent = r.u32()? as usize;
            if r.u32()? != 64 {
                bail!("a bone has a wrong size");
            }
            bound.push(floats::<16>(&mut r)?);
            let settings: Value = serde_json::from_str(&r.text()?).unwrap_or_default();
            swings.push(Swing::of(&settings));
            chains |= settings["ik"] == true;
            parents.push(match parent {
                p if p < i => Some(p),
                0xffff_ffff => None,
                _ => bail!("a bone comes before its parent"),
            });
        }
        // Newer files may say where the bones rest, if not where the picture was bound to them.
        let has_rest = r.bytes(3).is_ok_and(|b| b[2] == 1);
        let rest = if has_rest { (0..count).map(|_| floats::<16>(&mut r)).collect::<Result<_>>()? } else { bound.clone() };
        let bound = in_picture(&parents, &bound);
        let bones: Vec<Bone> = (names.into_iter().enumerate())
            .map(|(i, name)| Bone { name, parent: parents[i], unbind: model::inverse(&bound[i]), rest: pose(&rest[i]) })
            .collect();

        let mut animations = Vec::new();
        if let Some((at, end, _)) = block(data, b"MDLA", end) {
            let mut r = Reader { data: &data[..end], at };
            let wanted = r.u32()? as usize;
            while animations.len() < wanted && r.at < end {
                // Events and more follow each one, as many bytes as its version likes.
                let from = r.at;
                match animation(&mut r, count) {
                    Ok(a) => animations.push(a),
                    Err(_) => r.at = from + 1,
                }
            }
            if animations.len() < wanted {
                log::warn!("a puppet has {wanted} animations, {} could be read", animations.len());
            }
        }

        let points = mesh.vertices.chunks_exact(mesh.layout.stride).map(|v| {
            let pulls = std::array::from_fn(|i| (v[pull + i].to_bits() as usize, v[pull + 4 + i]));
            Point { at: [v[0], v[1]], uv: [v[uv], v[uv + 1]], pulls }
        });
        let points: Vec<_> = points.collect();
        if points.iter().flat_map(|p| p.pulls).any(|(bone, weight)| bone >= count && weight != 0.0) {
            bail!("the triangles follow bones that are not there");
        }
        Ok(Puppet { bones, animations, points, indices: mesh.indices.clone(), swings, chains, forced: Vec::new() })
    }

    /// Seconds after which all of it starts over, as far as one number can say it.
    pub fn period(&self, plays: &[Play]) -> f32 {
        let periods = plays.iter().filter(|p| p.rate != 0.0).filter_map(|p| Some(self.animation(p)?.period() / p.rate.abs()));
        periods.fold(0.0, f32::max)
    }

    fn animation(&self, play: &Play) -> Option<&Animation> {
        self.animations.iter().find(|a| a.id == play.animation)
    }

    /// Take a bone's place from a script, if there is such a bone.
    pub fn force(&mut self, forced: Vec<(usize, Mat)>) {
        self.forced = forced;
        self.forced.retain(|(bone, m)| *bone < self.bones.len() && m.iter().all(|v| v.is_finite()));
    }

    pub fn swings(&self) -> bool {
        self.swings.iter().any(Option::is_some)
    }

    /// What scripts can know of it before anything moves.
    pub fn facts(&self) -> Value {
        let bones = self.bones.iter().map(|b| serde_json::json!([b.name, b.parent.map_or(-1, |p| p as i64), matrix(&b.rest)]));
        let animations = self.animations.iter().map(|a| {
            let mode = match a.mode {
                Mode::Loop => "loop",
                Mode::Mirror => "mirror",
                Mode::Single => "single",
            };
            serde_json::json!({"id": a.id, "name": a.name, "mode": mode, "fps": a.fps, "frames": a.frames})
        });
        serde_json::json!({"bones": bones.collect::<Vec<_>>(), "animations": animations.collect::<Vec<_>>()})
    }

    /// Where the animations want each bone at `time`, seen from its parent.
    pub fn posed(&self, plays: &[Play], time: f32) -> Vec<Mat> {
        let plays: Vec<_> = plays.iter().filter_map(|p| Some((p, self.animation(p)?))).collect();
        let poses = self.bones.iter().enumerate().map(|(i, bone)| {
            let mut now = bone.rest;
            for (play, animation) in &plays {
                let there = animation.at(i, play.time(time));
                if !play.additive {
                    now = between(&now, &there, play.blend);
                    continue;
                }
                for k in 0..9 {
                    now[k] += play.blend
                        * match k {
                            3..6 => turn(bone.rest[k], there[k]),
                            _ => there[k] - bone.rest[k],
                        };
                }
            }
            matrix(&now)
        });
        poses.collect()
    }

    /// The points at `time` as `x y z u v` and how they are turned, the position in parts of a picture of this size,
    /// from its top left. The turn is where the way to the right leads, less that way itself. `swinging` is what its bones remember, and with it the place of the picture in its own points.
    pub fn vertices(&self, plays: &[Play], time: f32, size: (f32, f32), swinging: Option<(&mut Swinging, [f32; 2], &Air)>) -> Vec<f32> {
        let parents: Vec<_> = self.bones.iter().map(|b| b.parent).collect();
        let own = |t| {
            let mut own = self.posed(plays, t);
            self.forced.iter().for_each(|(bone, m)| own[*bone] = *m);
            own
        };
        let world = match swinging {
            Some((s, body, air)) if self.swings() => s.at(time, body, air, &parents, &self.swings, own),
            _ => in_picture(&parents, &own(time)),
        };
        let bones: Vec<Mat> = world.iter().zip(&self.bones).map(|(w, b)| model::mul(w, &b.unbind)).collect();
        let mut out = Vec::with_capacity(self.points.len() * 7);
        for Point { at: [x, y], uv, pulls } in &self.points {
            let (mut to, mut right) = ([0.0; 2], [0.0; 2]);
            for (bone, weight) in pulls.iter().filter(|p| p.1 != 0.0) {
                let m = &bones[*bone];
                to[0] += (m[0] * x + m[4] * y + m[12]) * weight;
                to[1] += (m[1] * x + m[5] * y + m[13]) * weight;
                right[0] += m[0] * weight;
                right[1] += m[1] * weight;
            }
            out.extend([to[0] / size.0 + 0.5, 0.5 - to[1] / size.1, 0.0, uv[0], uv[1], right[0] - 1.0, right[1]]);
        }
        out
    }
}

/// Matrices seen from the parents, made into ones seen from the picture. Parents come first.
fn in_picture(parents: &[Option<usize>], own: &[Mat]) -> Vec<Mat> {
    let mut out: Vec<Mat> = Vec::with_capacity(own.len());
    for (parent, m) in parents.iter().zip(own) {
        out.push(parent.map_or(*m, |p| model::mul(&out[p], m)));
    }
    out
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
        let v = p.vertices(plays, time, (100.0, 100.0), None);
        assert_eq!((v[0], v[1]), (0.0, 0.0), "the left half stays");
        [(v[7] - 0.5) * 100.0, (0.5 - v[8]) * 100.0].map(|v| (v * 100.0).round() / 100.0)
    }

    #[test]
    fn points_follow_their_bones() {
        let p = Puppet::read(&file(false, &[(7, "loop", 20.0), (8, "mirror", 20.0), (9, "single", 20.0)])).unwrap();
        assert_eq!((p.bones.len(), p.animations.len(), p.indices.len(), p.swings(), p.chains), (2, 3, 6, false, false));
        assert_eq!(corner(&p, &[], 1.0), [50.0, 50.0]);
        assert_eq!(corner(&p, &[play(5, false, 1.0, 1.0)], 1.0), [50.0, 50.0], "an animation that is not there");
        let at = |id, time| corner(&p, &[play(id, false, 1.0, 1.0)], time)[0];
        assert_eq!([at(7, 0.5), at(7, 1.5), at(7, 2.5)], [55.0, 65.0, 55.0]);
        assert_eq!([at(8, 1.5), at(8, 2.5), at(8, 4.5)], [65.0, 65.0, 55.0]);
        assert_eq!([at(9, 1.5), at(9, 9.0)], [65.0, 70.0]);
        assert_eq!(corner(&p, &[play(7, false, 0.5, 2.0)], 0.5), [55.0, 50.0]);
        let periods = [7, 8, 9].map(|id| p.period(&[play(id, false, 1.0, 0.5)]));
        assert_eq!(periods, [4.0, 8.0, 0.0]);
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
    fn broken_puppets_are_refused() {
        let whole = file(true, &[(7, "loop", 20.0)]);
        for cut in 0..whole.len() {
            let _ = Puppet::read(&whole[..cut]);
        }
        assert!(Puppet::read(&whole[..400]).is_err());
        assert!((turn(3.0, -3.0) - 0.283).abs() < 1e-3);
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
        let v = p.vertices(&[], 0.0, (100.0, 100.0), None);
        assert_eq!(v[5..7], [0.0, 0.0]);
        assert!((v[12] + 1.0).abs() < 1e-5 && (v[13] - 1.0).abs() < 1e-5);
    }
}
