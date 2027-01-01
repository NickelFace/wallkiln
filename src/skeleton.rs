// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! skeleton.rs: bones and their animations, of pictures (`puppet.rs`) and of 3D models.
//!
//! After the meshes of a `.mdl` file come blocks, each with a tag, a four digit version, a NUL and where the block ends in
//! the file:
//! - `MDLS`, the bones: for each its name, a kind, its parent, a 4×4 matrix (where it was when the mesh was bound to it, seen
//!   from its parent) and the settings of its physics as JSON. Then the points that limbs go by (`goals`), where the bones rest, if
//!   that is not where they were bound, the limbs (`limbs`), boxes around what each one moves, the order in which pictures draw what follows each bone, and the depths that order comes
//!   from: 100 more for every bone, and what the editor was told besides. The deepest is the lowest and drawn first;
//! - `MDAT`, the places other layers may be fixed to: the number of a bone, a name and a matrix seen from that bone;
//! - `MDLA`, the animations: for every bone its position, angles and size in each frame, then the same for the points that
//!   limbs go by, then opacities of the bones, weights of blend shapes (`morph.rs`), a box, what the depths of the bones
//!   change by (only the box is in every file) and events;
//! - `MDLE`, one more matrix for every bone: where the parts of a picture lay before they were put together in the editor.
//!   The mesh is bound to the bones of `MDLS` and every animation begins there, so this changes nothing in the picture.
//!
//! An object of the scene plays some of the animations at once (`animationlayers`).

use anyhow::{bail, Context, Result};
use serde_json::Value;

use crate::model::{self, Mat, Reader};
use crate::morph::{self, Shapes};
use crate::sway::Sway;
use crate::swing::Swing;
use crate::we::{numbers, plain};

/// Where a bone is, seen from its parent: position, angles, size.
type Pose = [f32; 9];

pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    /// From the mesh as it was drawn to the bone.
    pub unbind: Mat,
    /// Where it is while nothing moves it.
    rest: Pose,
    /// Pictures draw what follows a bone with a higher number later.
    pub depth: i32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Loop,
    /// There and back.
    Mirror,
    Single,
}

#[derive(Clone)]
struct Animation {
    id: u32,
    name: String,
    mode: Mode,
    fps: f32,
    frames: u32,
    /// For each bone, its pose in every frame, and mostly in the one after the last.
    tracks: Vec<Vec<Pose>>,
    /// The same for each point of `Skeleton::goals`, seen from the whole.
    goals: Vec<Vec<Pose>>,
    /// For each bone how opaque it is in every frame; empty when the animation does not change that.
    opacities: Vec<Vec<f32>>,
    /// For each bone what its depth changes by; empty as above.
    depths: Vec<Vec<f32>>,
    /// Blend shapes it moves: the mesh, the shape and its weight in every frame.
    weights: Vec<(usize, usize, Vec<f32>)>,
    /// Frames at which scripts hear a name.
    events: Vec<(f32, String)>,
}

/// A place on a bone that other layers may be fixed to.
#[derive(Debug, Clone, PartialEq)]
pub struct Hook {
    pub name: String,
    pub bone: usize,
    /// Seen from the bone.
    pub at: Mat,
}

#[derive(Default)]
pub struct Skeleton {
    pub bones: Vec<Bone>,
    animations: Vec<Animation>,
    pub hooks: Vec<Hook>,
    /// How bones swing by themselves, in a picture and in space.
    pub swings: Vec<Option<Swing>>,
    pub sways: Vec<Option<Sway>>,
    /// The points that limbs reach for or bend to, where they are while nothing moves them.
    goals: Vec<Pose>,
    limbs: Vec<Limb>,
    /// Some limbs have no point to reach for: they only follow the others here.
    pub chains: bool,
    /// The blend shapes of every mesh of the file.
    pub shapes: Vec<Shapes>,
}

/// Bones in a row that bend so that the last one gets to a point.
struct Limb {
    bones: Vec<usize>,
    /// The places of that point and of the one that says which way it bends among `Skeleton::goals`.
    goal: usize,
    hint: Option<usize>,
    /// Turns the last bone to the point once it is out of reach, all the way from this far on.
    turns: Option<f32>,
}

/// What a script does with the bones of a layer.
#[derive(Debug, Clone, PartialEq)]
pub enum Order {
    /// The animations it plays from now on.
    Plays(Vec<Play>),
    /// Where bones are in this picture only.
    Force(Vec<(usize, Mat)>),
    /// A push for a swinging bone, or for all: points a second, and radians a second about each axis.
    Push(Option<usize>, [f32; 3], [f32; 3]),
    /// A bone, or all, hang still again.
    Still(Option<usize>),
    /// The weights of blend shapes in this picture only, by their places in `Skeleton::shape_names`.
    Weigh(Vec<(usize, f32)>),
}

/// An animation that a scene plays on a skeleton.
#[derive(Debug, Clone, PartialEq)]
pub struct Play {
    pub animation: u32,
    /// Adds its movement to that of the others, where another replaces them.
    pub additive: bool,
    pub blend: f32,
    pub rate: f32,
    /// Seconds of the animation that had passed when the scene began.
    pub from: f32,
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
pub fn block(data: &[u8], tag: &[u8; 4], from: usize) -> Option<(usize, usize, u32)> {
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

/// The pose a matrix stands for.
fn pose(m: &Mat) -> Pose {
    let long = |i: usize| (m[i] * m[i] + m[i + 1] * m[i + 1] + m[i + 2] * m[i + 2]).sqrt();
    // Turned only in the plane of a picture, which may be mirrored there.
    if [m[2], m[6], m[8], m[9]] == [0.0; 4] {
        let flipped = m[0] * m[5] - m[1] * m[4] < 0.0;
        return [m[12], m[13], m[14], 0.0, 0.0, m[1].atan2(m[0]), long(0), if flipped { -long(4) } else { long(4) }, long(8)];
    }
    let size = [long(0), long(4), long(8)].map(|l| l.max(1e-12));
    let side = |i: usize| [m[i], m[i + 1], m[i + 2]];
    let mirrored = model::dot(crate::swarm::cross(side(0), side(4)), side(8)) < 0.0;
    let size = [if mirrored { -size[0] } else { size[0] }, size[1], size[2]];
    let [x, y, z] = angles(&std::array::from_fn(|i| if i < 12 { m[i] / size[i / 4] } else { 0.0 }));
    [m[12], m[13], m[14], x, y, z, size[0], size[1], size[2]]
}

/// The angles about x, y and z of a matrix that only turns (the inverse of `model::rotate`).
fn angles(m: &Mat) -> [f32; 3] {
    let y = (-m[2]).clamp(-1.0, 1.0).asin();
    if m[2].abs() > 0.999_999 {
        // Looking straight along an axis, x and z turn the same way: x takes it all.
        return [(-m[9]).atan2(m[5]), y, 0.0];
    }
    [m[6].atan2(m[10]), y, m[1].atan2(m[0])]
}

/// A turn as a quaternion: x, y, z, w.
type Turn = [f32; 4];

fn turn_of([x, y, z]: [f32; 3]) -> Turn {
    let [(sx, cx), (sy, cy), (sz, cz)] = [x, y, z].map(|a| (a / 2.0).sin_cos());
    [sx * cy * cz - cx * sy * sz, cx * sy * cz + sx * cy * sz, cx * cy * sz - sx * sy * cz, cx * cy * cz + sx * sy * sz]
}

fn after([ax, ay, az, aw]: Turn, [bx, by, bz, bw]: Turn) -> Turn {
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

/// Part `t` of the short way from one turn to another.
fn on_the_way(a: Turn, b: Turn, t: f32) -> Turn {
    let cos: f32 = (0..4).map(|i| a[i] * b[i]).sum();
    let (b, cos) = if cos < 0.0 { (b.map(|v| -v), -cos) } else { (b, cos) };
    let (from, to) = if cos > 0.9995 {
        (1.0 - t, t)
    } else {
        let angle = cos.acos();
        (((1.0 - t) * angle).sin() / angle.sin(), (t * angle).sin() / angle.sin())
    };
    let q: Turn = std::array::from_fn(|i| a[i] * from + b[i] * to);
    let long = q.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-12);
    q.map(|v| v / long)
}

fn angles_of([x, y, z, w]: Turn) -> [f32; 3] {
    let mut m = model::IDENTITY;
    m[0] = 1.0 - 2.0 * (y * y + z * z);
    m[1] = 2.0 * (x * y + z * w);
    m[2] = 2.0 * (x * z - y * w);
    m[5] = 1.0 - 2.0 * (x * x + z * z);
    m[6] = 2.0 * (y * z + x * w);
    m[9] = 2.0 * (y * z - x * w);
    m[10] = 1.0 - 2.0 * (x * x + y * y);
    angles(&m)
}

/// Whether a bone turns only in the plane of a picture.
fn lies(p: &Pose) -> bool {
    p[3] == 0.0 && p[4] == 0.0
}

fn turned(p: &Pose) -> Turn {
    turn_of([p[3], p[4], p[5]])
}

/// The short way from one angle to another.
fn turn(from: f32, to: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (to - from + PI).rem_euclid(TAU) - PI
}

fn between(a: &Pose, b: &Pose, t: f32) -> Pose {
    let mut out = std::array::from_fn(|i| if (3..6).contains(&i) { a[i] + turn(a[i], b[i]) * t } else { a[i] + (b[i] - a[i]) * t });
    if !lies(a) || !lies(b) {
        out[3..6].copy_from_slice(&angles_of(on_the_way(turned(a), turned(b), t)));
    }
    out
}

/// `now` and as much as `blend` of what `there` is away from `rest`.
fn added(now: &Pose, rest: &Pose, there: &Pose, blend: f32) -> Pose {
    let mut out: Pose = std::array::from_fn(|k| {
        now[k]
            + blend
                * match k {
                    3..6 => turn(rest[k], there[k]),
                    _ => there[k] - rest[k],
                }
    });
    if !(lies(now) && lies(rest) && lies(there)) {
        let [x, y, z, w] = turned(rest);
        let way = on_the_way([0.0, 0.0, 0.0, 1.0], after([-x, -y, -z, w], turned(there)), blend.clamp(0.0, 1.0));
        out[3..6].copy_from_slice(&angles_of(after(turned(now), way)));
    }
    out
}

/// The poses of one bone or point.
fn track(r: &mut Reader) -> Result<Vec<Pose>> {
    r.u32()?;
    let size = r.u32()? as usize;
    if size == 0 || !size.is_multiple_of(36) || size > r.data.len() {
        bail!("a track of an animation has a wrong size");
    }
    (0..size / 36).map(|_| floats(r)).collect()
}

/// So many bytes of numbers as come next says.
fn curve(r: &mut Reader) -> Result<Vec<f32>> {
    let size = r.u32()? as usize;
    let all: Vec<f32> = r.bytes(size)?.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    if all.is_empty() || all.iter().any(|v| !v.is_finite()) {
        bail!("a curve of an animation is broken");
    }
    Ok(all)
}

/// What an animation says of every bone, if it says something: a curve for each.
fn curves(r: &mut Reader, bones: usize) -> Result<Vec<Vec<f32>>> {
    if !r.flag()? {
        return Ok(Vec::new());
    }
    (0..bones).map(|_| r.u32().and_then(|_| curve(r))).collect()
}

/// What is known of a model file before its animations are read.
struct Known {
    version: u32,
    bones: usize,
    meshes: usize,
    goals: usize,
}

/// One animation, if a whole one for these bones begins here. `before` are those already read: an animation cut out of one
/// of them may have no poses of its own.
fn animation(r: &mut Reader, known: &Known, before: &[Animation]) -> Result<Animation> {
    let id = r.u32()?;
    r.u32()?;
    let name = r.text()?;
    let mode = match r.text()?.as_str() {
        // One cut out of another says nothing; they are seen to go round.
        "loop" | "" => Mode::Loop,
        "mirror" => Mode::Mirror,
        "single" => Mode::Single,
        other => bail!("unknown way to play ({other})"),
    };
    let [fps] = floats(r)?;
    let frames = r.u32()?;
    let flags = r.u32()?;
    let cut = known.version >= 6 && flags & 1 != 0;
    let count = r.u32()? as usize;
    if fps <= 0.0 || count != known.bones && !(cut && count == 0) || frames == 0 && !cut {
        bail!("an animation does not fit the skeleton");
    }
    let tracks = (0..count).map(|_| track(r)).collect::<Result<_>>()?;
    let mut made = Animation {
        id,
        name,
        mode,
        fps,
        frames: frames.max(1),
        tracks,
        goals: Vec::new(),
        opacities: Vec::new(),
        depths: Vec::new(),
        weights: Vec::new(),
        events: Vec::new(),
    };
    // What follows in older files is not known, and the next animation is looked for.
    if known.version < 6 {
        return Ok(made);
    }
    let from = r.at;
    if let Err(err) = tail(r, &mut made, known, cut, before) {
        // What it says of the bones is still good, and the next one is looked for.
        if made.tracks.is_empty() {
            return Err(err);
        }
        log::debug!("{}: {err:#}", made.name);
        r.at = from;
        (made.goals, made.events) = (Vec::new(), Vec::new());
        (made.opacities, made.depths, made.weights) = (Vec::new(), Vec::new(), Vec::new());
    }
    Ok(made)
}

/// What follows the poses of the bones in an animation of a newer file.
fn tail(r: &mut Reader, made: &mut Animation, known: &Known, cut: bool, before: &[Animation]) -> Result<()> {
    let bones = made.tracks.len();
    if bones > 0 {
        made.goals = (0..known.goals).map(|_| track(r)).collect::<Result<_>>()?;
    }
    r.u32()?;
    made.opacities = curves(r, bones)?;
    // The weights of blend shapes: for each mesh whether it has some, how far its shapes lead at most, and which ones move.
    if r.flag()? {
        for mesh in 0..known.meshes {
            if r.u32()? == 0 {
                continue;
            }
            r.bytes(4)?;
            for _ in 0..r.u16()? {
                let shape = r.u16()? as usize;
                made.weights.push((mesh, shape, curve(r)?));
            }
        }
    }
    // A box around it all.
    r.bytes(24)?;
    made.depths = curves(r, bones)?;
    if cut {
        let of = r.u16()? as usize;
        let from = r.u32()? as usize;
        r.bytes(12)?;
        if bones == 0 {
            // A single frame of the other one, held.
            let source = before.get(of).context("an animation cut out of nothing")?;
            let held = |t: &Vec<Pose>| vec![t[from.min(t.len() - 1)]];
            made.tracks = source.tracks.iter().map(held).collect();
            made.goals = source.goals.iter().map(held).collect();
        }
    }
    for _ in 0..r.u32()? {
        let [time] = floats(r)?;
        let said: Value = serde_json::from_str(&r.text()?).unwrap_or_default();
        let frame = said["frame"].as_f64().map_or(time * made.fps, |f| f as f32);
        made.events.push((frame, said["name"].as_str().unwrap_or_default().to_owned()));
    }
    if known.version >= 7 {
        r.u32()?;
    }
    Ok(())
}

impl Animation {
    /// Of a curve with so many frames the two around `time`, and how far it is from the first to the second.
    fn frame(&self, count: usize, time: f32) -> (usize, usize, f32) {
        let frames = self.frames as f32;
        let t = time * self.fps;
        let t = match self.mode {
            Mode::Loop => t.rem_euclid(frames),
            Mode::Mirror => {
                let t = t.rem_euclid(frames * 2.0);
                t.min(frames * 2.0 - t)
            }
            Mode::Single => t.clamp(0.0, frames),
        };
        let last = count - 1;
        let i = (t as usize).min(last);
        // Newer files leave out the frame after the last, which is the first one again.
        let next = if i < last {
            i + 1
        } else if self.mode == Mode::Loop && count == self.frames as usize {
            0
        } else {
            last
        };
        (i, next, t.fract())
    }

    fn at(&self, track: &[Pose], time: f32) -> Pose {
        let (i, next, part) = self.frame(track.len(), time);
        between(&track[i], &track[next], part)
    }

    fn value(&self, curve: &[f32], time: f32) -> f32 {
        let (i, next, part) = self.frame(curve.len(), time);
        curve[i] + (curve[next] - curve[i]) * part
    }

    fn period(&self) -> f32 {
        let once = self.frames as f32 / self.fps;
        match self.mode {
            _ if self.tracks.iter().all(|t| t.len() == 1) => 0.0,
            Mode::Loop => once,
            Mode::Mirror => once * 2.0,
            Mode::Single => 0.0,
        }
    }
}

impl Skeleton {
    /// The bones and blend shapes of a model file; `None` when it has no bones.
    pub fn read(data: &[u8]) -> Result<Option<Skeleton>> {
        // The header of the file: its tag, its flags, skins and meshes.
        let meshes = (Reader { data, at: 17 }).u32().unwrap_or(0).min(4096) as usize;
        let shapes = morph::read(data, meshes).unwrap_or_else(|err| {
            log::warn!("blend shapes: {err:#}");
            Vec::new()
        });
        let Some((at, end, _)) = block(data, b"MDLS", 0) else { return Ok(None) };
        let mut r = Reader { data: &data[..end], at };
        let count = r.u32()? as usize;
        if count == 0 {
            return Ok(None);
        }
        if count > 4096 {
            bail!("implausible number of bones ({count})");
        }
        let (mut names, mut parents) = (Vec::new(), Vec::new());
        let mut bound = Vec::new();
        let (mut swings, mut sways, mut turns) = (Vec::new(), Vec::new(), Vec::new());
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
            sways.push(Sway::of(&settings));
            turns.push((settings["ikr"] == true).then(|| settings["ikrd"].as_f64().unwrap_or(25.0) as f32));
            parents.push(match parent {
                p if p < i => Some(p),
                0xffff_ffff => None,
                _ => bail!("a bone comes before its parent"),
            });
        }
        // Older files end here.
        let goals = goals(&mut r, count).unwrap_or_else(|_| {
            r.at = end;
            Vec::new()
        });
        // Newer files may say where the bones rest, if not where the picture was bound to them.
        let has_rest = r.flag().unwrap_or(false);
        let rest = if has_rest { (0..count).map(|_| floats::<16>(&mut r)).collect::<Result<_>>()? } else { bound.clone() };
        let bound = whole(&parents, &bound);
        let limbs = if r.at < end { limbs(&mut r, &parents, &turns, &goals) } else { Ok(Vec::new()) };
        let limbs = limbs.unwrap_or_else(|err| {
            log::warn!("limbs: {err:#}");
            Vec::new()
        });
        let depths = depths(&mut r, count).unwrap_or_else(|_| (0..count as i32).map(|i| i * 100).collect());
        let bones: Vec<Bone> = (names.into_iter().enumerate())
            .map(|(i, name)| Bone { name, parent: parents[i], unbind: model::inverse(&bound[i]), rest: pose(&rest[i]), depth: depths[i] })
            .collect();

        let mut animations: Vec<Animation> = Vec::new();
        let moved = block(data, b"MDLA", end);
        if let Some((at, end, version)) = moved {
            let mut r = Reader { data: &data[..end], at };
            let wanted = r.u32()? as usize;
            let known = Known { version, bones: count, meshes, goals: goals.len() };
            while animations.len() < wanted && r.at < end {
                // Events and more follow each one, as many bytes as its version likes.
                let from = r.at;
                match animation(&mut r, &known, &animations) {
                    Ok(a) => animations.push(a),
                    Err(_) => r.at = from + 1,
                }
            }
            if animations.len() < wanted {
                log::warn!("a skeleton has {wanted} animations, {} could be read", animations.len());
            }
        }
        let hooks = match block(&data[..moved.map_or(data.len(), |m| m.0)], b"MDAT", end) {
            Some((at, end, _)) => hooks(&mut Reader { data: &data[..end], at }, count)?,
            None => Vec::new(),
        };
        let chains = !limbs.is_empty() && animations.iter().any(|a| a.goals.is_empty());
        Ok(Some(Skeleton {
            bones,
            animations,
            hooks,
            swings,
            sways,
            goals: goals.into_iter().map(|g| g.2).collect(),
            limbs,
            chains,
            shapes,
        }))
    }

    pub fn parents(&self) -> Vec<Option<usize>> {
        self.bones.iter().map(|b| b.parent).collect()
    }

    /// Seconds after which all of it starts over, as far as one number can say it.
    pub fn period(&self, plays: &[Play]) -> f32 {
        let periods = plays.iter().filter(|p| p.rate != 0.0).filter_map(|p| Some(self.animation(p)?.period() / p.rate.abs()));
        periods.fold(0.0, f32::max)
    }

    fn animation(&self, play: &Play) -> Option<&Animation> {
        self.animations.iter().find(|a| a.id == play.animation)
    }

    pub fn swings(&self) -> bool {
        self.swings.iter().any(Option::is_some)
    }

    /// Whether some limbs reach for points.
    pub fn reaches(&self) -> bool {
        !self.limbs.is_empty()
    }

    /// The place with this name or number that a layer may be fixed to.
    pub fn hook(&self, which: &Value) -> Option<&Hook> {
        match plain(which) {
            Value::String(name) => self.hooks.iter().find(|h| h.name == *name),
            n => self.hooks.get(n.as_u64()? as usize),
        }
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
            let mut said = serde_json::json!({"id": a.id, "name": a.name, "mode": mode, "fps": a.fps, "frames": a.frames});
            if !a.events.is_empty() {
                said["events"] = a.events.iter().map(|(frame, name)| serde_json::json!({"frame": frame, "name": name})).collect();
            }
            said
        });
        let hooks = self.hooks.iter().map(|h| serde_json::json!([h.name, h.bone, h.at]));
        serde_json::json!({
            "bones": bones.collect::<Vec<_>>(),
            "animations": animations.collect::<Vec<_>>(),
            "hooks": hooks.collect::<Vec<_>>(),
            "shapes": self.shape_names(),
        })
    }

    /// A number that animations change: `rest` while none does, and what each of them makes of it. One that adds to others does
    /// not add here: `both` says what its number, by how much it takes part, makes of that of the others.
    fn mixed<'a>(
        &'a self,
        (plays, time): (&[Play], f32),
        rest: f32,
        both: fn(f32, f32, f32) -> f32,
        curve: impl Fn(&'a Animation, f32) -> Option<f32>,
    ) -> f32 {
        let known = plays.iter().filter(|p| p.blend != 0.0).filter_map(|p| Some((p, self.animation(p)?)));
        known.fold(rest, |now, (p, a)| {
            let there = curve(a, p.time(time)).unwrap_or(rest);
            if p.additive {
                both(now, there, p.blend)
            } else {
                now + p.blend * (there - now)
            }
        })
    }

    /// How opaque each bone is at `time`; `None` when no animation changes that.
    pub fn opacities(&self, plays: &[Play], time: f32) -> Option<Vec<f32>> {
        plays.iter().filter_map(|p| self.animation(p)).any(|a| !a.opacities.is_empty()).then(|| {
            // As seen with Wallpaper Engine 2.9: it takes away, but not more than down to the less opaque of the two.
            let both = |now: f32, there: f32, blend: f32| (now + (there - 1.0) * blend).max(now.min(there));
            let of = |bone: usize| self.mixed((plays, time), 1.0, both, |a, t| Some(a.value(a.opacities.get(bone)?, t))).clamp(0.0, 1.0);
            (0..self.bones.len()).map(of).collect()
        })
    }

    /// How deep each bone is at `time`; `None` when no animation changes that.
    pub fn depths(&self, plays: &[Play], time: f32) -> Option<Vec<i32>> {
        plays.iter().filter_map(|p| self.animation(p)).any(|a| !a.depths.is_empty()).then(|| {
            // The deeper one counts, however much it takes part.
            let both = |now: f32, there: f32, _: f32| now.min(there);
            let of = |(i, bone): (usize, &Bone)| {
                // Nothing is between one depth and the next.
                let held = |a: &Animation, t| {
                    let curve = a.depths.get(i)?;
                    Some(curve[a.frame(curve.len(), t).0])
                };
                bone.depth + self.mixed((plays, time), 0.0, both, held).round() as i32
            };
            self.bones.iter().enumerate().map(of).collect()
        })
    }

    /// The names of all blend shapes. Meshes of a model may share some.
    pub fn shape_names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = Vec::new();
        for s in self.shapes.iter().flat_map(|s| &s.shapes) {
            if !names.contains(&s.name.as_str()) {
                names.push(&s.name);
            }
        }
        names
    }

    /// The weight of each blend shape of a mesh at `time`; `weighed` says what scripts make of some.
    pub fn weights(&self, plays: &[Play], weighed: &[(usize, f32)], time: f32, mesh: usize) -> Vec<f32> {
        let Some(own) = self.shapes.get(mesh).filter(|s| !s.shapes.is_empty()) else { return Vec::new() };
        let names = if weighed.is_empty() { Vec::new() } else { self.shape_names() };
        let of = |shape| {
            let curve = |a: &Animation, t| a.weights.iter().find(|w| (w.0, w.1) == (mesh, shape)).map(|w| a.value(&w.2, t));
            self.mixed((plays, time), 0.0, |now, there, blend| now.max(there * blend), curve)
        };
        let told = |s: &morph::Shape| weighed.iter().rev().find(|w| names.get(w.0) == Some(&s.name.as_str())).map(|w| w.1);
        own.shapes.iter().enumerate().map(|(i, s)| told(s).unwrap_or_else(|| of(i))).collect()
    }

    /// The weights of all blend shapes by their names, as animations have them.
    pub fn named_weights(&self, plays: &[Play], time: f32) -> Vec<f32> {
        let all = self
            .shapes
            .iter()
            .enumerate()
            .flat_map(|(mesh, s)| s.shapes.iter().map(|s| s.name.as_str()).zip(self.weights(plays, &[], time, mesh)));
        let all: Vec<_> = all.collect();
        self.shape_names().iter().map(|n| all.iter().find(|a| a.0 == *n).map_or(0.0, |a| a.1)).collect()
    }

    /// Whether animations of it make bones fade, change their order or move blend shapes.
    pub fn changes_looks(&self) -> bool {
        self.animations.iter().any(|a| !a.opacities.is_empty() || !a.depths.is_empty() || !a.weights.is_empty())
    }

    /// Where the animations want each bone at `time`, seen from its parent.
    pub fn posed(&self, plays: &[Play], time: f32) -> Vec<Mat> {
        let plays: Vec<_> = plays.iter().filter(|p| p.blend != 0.0).filter_map(|p| Some((p, self.animation(p)?))).collect();
        // One that replaces all before it makes those needless. Flat pictures have few bones and keep to the last digit.
        let flat = self.bones.iter().all(|b| lies(&b.rest));
        let last = plays.iter().rposition(|(p, _)| !flat && !p.additive && p.blend == 1.0);
        let poses = self.bones.iter().enumerate().map(|(i, bone)| {
            let mut now = bone.rest;
            for (n, (play, animation)) in plays.iter().enumerate().skip(last.unwrap_or(0)) {
                let there = animation.at(&animation.tracks[i], play.time(time));
                now = if Some(n) == last {
                    there
                } else if play.additive {
                    added(&now, &bone.rest, &there, play.blend)
                } else {
                    between(&now, &there, play.blend)
                };
            }
            matrix(&now)
        });
        let mut own: Vec<Mat> = poses.collect();
        for limb in &self.limbs {
            let point = |n: usize| {
                let rest = self.goals[n];
                let mut there = plays.iter().filter_map(|(p, a)| Some((p, a.at(a.goals.get(n)?, p.time(time))))).peekable();
                there.peek()?;
                Some(there.fold(
                    rest,
                    |now, (p, there)| {
                        if p.additive {
                            added(&now, &rest, &there, p.blend)
                        } else {
                            between(&now, &there, p.blend)
                        }
                    },
                ))
            };
            let Some(goal) = point(limb.goal) else { continue };
            let hint = limb.hint.and_then(point).map(|h| [h[0], h[1], h[2]]);
            self.reach(&mut own, limb, &goal, hint);
        }
        own
    }

    /// A bone seen from the whole, where `own` gives the bones seen from their parents.
    fn placed(&self, bone: usize, own: impl Fn(usize) -> Mat) -> Mat {
        let above = std::iter::successors(self.bones[bone].parent, |p| self.bones[*p].parent);
        above.fold(own(bone), |m, p| model::mul(&own(p), &m))
    }

    /// Turn the bones of a limb so that the last one gets to `goal`, as far as they are long enough, and is turned as `goal` is.
    /// They bend to the side where `hint` is, or else to the one they are bent to already.
    fn reach(&self, own: &mut [Mat], limb: &Limb, goal: &Pose, hint: Option<[f32; 3]>) {
        let chain = &limb.bones;
        let (mut end, goal) = (*goal, [goal[0], goal[1], goal[2]]);
        let place = |own: &[Mat], b: usize| {
            let m = self.placed(b, |i| own[i]);
            [m[12], m[13], m[14]]
        };
        let less = |a: [f32; 3], b: [f32; 3]| -> [f32; 3] { std::array::from_fn(|i| a[i] - b[i]) };
        let far = |a, b| {
            let d = less(a, b);
            model::dot(d, d).sqrt()
        };
        let joints: Vec<[f32; 3]> = chain.iter().map(|b| place(own, *b)).collect();
        let long: Vec<f32> = joints.windows(2).map(|j| far(j[0], j[1])).collect();
        let (all, root) = (long.iter().sum::<f32>(), joints[0]);
        // A limb that is straight has no side yet.
        let mut to = joints;
        if let Some(hint) = hint {
            let count = to.len();
            to[1..count - 1].iter_mut().for_each(|j| *j = std::array::from_fn(|i| j[i] + (hint[i] - j[i]) * 1e-3));
        }
        // From the end to the root and back, pulling every joint to the next one.
        let pulled = |from: [f32; 3], joint: [f32; 3], long: f32| {
            let way = less(joint, from);
            let k = long / model::dot(way, way).sqrt().max(1e-9);
            std::array::from_fn(|i| from[i] + way[i] * k)
        };
        for _ in 0..32 {
            *to.last_mut().unwrap_or(&mut [0.0; 3]) = goal;
            (0..long.len()).rev().for_each(|i| to[i] = pulled(to[i + 1], to[i], long[i]));
            to[0] = root;
            (0..long.len()).for_each(|i| to[i + 1] = pulled(to[i], to[i + 1], long[i]));
            if far(to[long.len()], goal) < all * 1e-4 {
                break;
            }
        }
        // Turned over when they bend away from the point that says where to. With more than two bones Wallpaper Engine gets there in
        // another way: on the same side, but not as round.
        let line = less(goal, root);
        let straight = model::dot(line, line).max(1e-12);
        let along = |v: [f32; 3]| model::dot(v, line) / straight;
        if let Some(hint) = hint.map(|h| less(h, root)) {
            let aside: [f32; 3] = std::array::from_fn(|i| hint[i] - along(hint) * line[i]);
            if to[1..long.len()].iter().map(|j| model::dot(less(*j, root), aside)).sum::<f32>() < 0.0 {
                for j in &mut to[1..long.len()] {
                    let v = less(*j, root);
                    *j = std::array::from_fn(|i| root[i] + 2.0 * along(v) * line[i] - v[i]);
                }
            }
        }
        for (i, bone) in chain[..chain.len() - 1].iter().enumerate() {
            let over = self.bones[*bone].parent.map_or(model::IDENTITY, |p| self.placed(p, |i| own[i]));
            let back = model::inverse(&model::mul(&over, &own[*bone]));
            // The ways to the next joint, now and as it has to be, seen from the bone.
            let [now, then] = [place(own, chain[i + 1]), to[i + 1]].map(|p| model::normalize(model::put(&back, p)));
            let axis = crate::swarm::cross(now, then);
            // Half the angle between them.
            let w = 1.0 + model::dot(now, then);
            if w < 1e-6 {
                continue;
            }
            let q = [axis[0], axis[1], axis[2], w];
            let size = q.iter().map(|v| v * v).sum::<f32>().sqrt();
            let [x, y, z] = angles_of(q.map(|v| v / size));
            own[*bone] = model::mul(&own[*bone], &model::rotate(x, y, z));
        }
        let [.., above, last] = chain[..] else { return };
        // The first unit does not count.
        let beyond = straight.sqrt() - all - 1.0;
        if let Some(over) = limb.turns.filter(|_| lies(&end) && beyond > 0.0) {
            end[5] += turn(end[5], line[1].atan2(line[0])) * (beyond / over.max(1e-6)).min(1.0);
        }
        // It keeps its place and its size.
        let over = self.placed(above, |i| own[i]);
        let now = pose(&model::mul(&over, &own[last]));
        let then = [now[0], now[1], now[2], end[3], end[4], end[5], now[6], now[7], now[8]];
        own[last] = model::mul(&model::inverse(&over), &matrix(&then));
    }
}

/// The points that limbs go by: how many, then for each a name, the bone it is for, whether it says where that bone goes (0) or
/// which way the bones above it bend (1), and where it is.
fn goals(r: &mut Reader, bones: usize) -> Result<Vec<(usize, u32, Pose)>> {
    let count = r.u16()?;
    let goal = |_| {
        r.text()?;
        let (bone, kind) = (r.u32()? as usize, r.u32()?);
        if bone >= bones {
            bail!("a limb ends in a bone that is not there");
        }
        Ok((bone, kind, pose(&floats::<16>(r)?)))
    };
    (0..count).map(goal).collect()
}

/// The limbs. First come a zero, how long every bone is and where its children are from it, which their places say already.
/// Then how many limbs, and for each its first bone, the numbers of its points, its first and its last bones, its settings, how
/// long it is, a zero and all its bones.
fn limbs(r: &mut Reader, parents: &[Option<usize>], turns: &[Option<f32>], goals: &[(usize, u32, Pose)]) -> Result<Vec<Limb>> {
    r.u32()?;
    let long = r.u16()? as usize;
    r.bytes(long * 4)?;
    for _ in 0..long {
        let children = r.u16()? as usize;
        r.bytes(children * 16)?;
    }
    let count = r.u16()?;
    let mut limb = |_: u16| {
        r.u32()?;
        let points: Vec<u32> = (0..r.u32()?).map(|_| r.u32()).collect::<Result<_>>()?;
        for _ in 0..2 {
            let ends = r.u16()? as usize;
            r.bytes(ends * 4)?;
        }
        let on = r.u32()? & 1 != 0;
        r.bytes(8)?;
        let bones: Vec<usize> = (0..r.u16()?).map(|_| Ok(r.u32()? as usize)).collect::<Result<_>>()?;
        let goal = *points.first().context("a limb reaches for nothing")? as usize;
        let row = bones.windows(2).all(|b| parents.get(b[1]) == Some(&Some(b[0])));
        let (Some(end), true, true) = (bones.last(), row && bones.len() > 1, goal < goals.len()) else {
            bail!("the bones of a limb are not in a row");
        };
        let hint = goals.iter().position(|g| (g.0, g.1) == (*end, 1));
        let turns = turns[*end];
        Ok(on.then_some(Limb { bones, goal, hint, turns }))
    };
    (0..count).filter_map(|n| limb(n).transpose()).collect()
}

/// How deep each bone is, which is the last thing said of them.
fn depths(r: &mut Reader, bones: usize) -> Result<Vec<i32>> {
    if r.flag()? {
        // Half the size of a box and where it is.
        r.bytes(bones * 76)?;
    }
    if r.flag()? {
        r.bytes(bones * 4)?;
    }
    if !r.flag()? {
        bail!("the bones have no depths");
    }
    (0..bones).map(|_| Ok(r.u32()? as i32)).collect()
}

/// The places other layers may be fixed to.
fn hooks(r: &mut Reader, bones: usize) -> Result<Vec<Hook>> {
    let count = u16::from_le_bytes(r.bytes(2)?.try_into()?);
    let hook = |_| {
        let bone = u16::from_le_bytes(r.bytes(2)?.try_into()?) as usize;
        let (name, at) = (r.text()?, floats::<16>(r)?);
        if bone >= bones {
            bail!("{name} is on a bone that is not there");
        }
        Ok(Hook { name, bone, at })
    };
    (0..count).map(hook).collect()
}

/// Matrices seen from the parents, made into ones seen from the whole. Parents come first.
pub fn whole(parents: &[Option<usize>], own: &[Mat]) -> Vec<Mat> {
    let mut out: Vec<Mat> = Vec::with_capacity(own.len());
    for (parent, m) in parents.iter().zip(own) {
        out.push(parent.map_or(*m, |p| model::mul(&out[p], m)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::f32::consts::{FRAC_PI_2, PI};

    fn put(d: &mut Vec<u8>, words: &[u32]) {
        words.iter().for_each(|w| d.extend(w.to_le_bytes()));
    }

    fn put_all(d: &mut Vec<u8>, numbers: &[f32]) {
        numbers.iter().for_each(|w| d.extend(w.to_le_bytes()));
    }

    fn closed(d: &mut Vec<u8>, tag: &str, inside: &[u8]) {
        d.extend(tag.as_bytes());
        d.push(0);
        let end = (d.len() + 4 + inside.len()) as u32;
        put(d, &[end]);
        d.extend(inside);
    }

    fn moved(x: f32, y: f32, z: f32) -> Pose {
        [x, y, z, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0]
    }

    /// A clip for `MDLA0007`: its id, mode, flags, the poses of every track (bones, then bends and goals of limbs) and events.
    struct Clip<'a>(u32, &'a str, u32, Vec<Vec<Pose>>, &'a [(f32, &'a str)]);

    /// Three bones in a row, each 10 above the one before, the last reaching for a point if `limb`.
    fn file(limb: bool, clips: &[Clip]) -> Vec<u8> {
        let mut d = b"MDLV0023\0".to_vec();
        put(&mut d, &[0, 1, 1]);
        let mut b = Vec::new();
        put(&mut b, &[3]);
        for i in 0..3u32 {
            b.extend(format!("bone{i}\0").as_bytes());
            put(&mut b, &[0, i.wrapping_sub(1), 64]);
            put_all(&mut b, &model::translate(0.0, if i == 0 { 0.0 } else { 10.0 }, 0.0));
            b.extend(if limb && i == 2 { &b"{\"ikr\":true,\"ikrd\":10}\0"[..] } else { &b"\0"[..] });
        }
        if limb {
            // Where the limb bends to, and where it reaches.
            b.extend([2, 0]);
            for (kind, at) in [(1, 5.0), (0, 0.0)] {
                b.push(0);
                put(&mut b, &[2, kind]);
                put_all(&mut b, &model::translate(at, 20.0 - at, 0.0));
            }
            b.extend([0, 0, 0, 0, 0, 0, 0, 1, 0]);
            put(&mut b, &[0, 1, 1]);
            for end in [0, 2] {
                b.extend([1, 0]);
                put(&mut b, &[end]);
            }
            put(&mut b, &[1, 20f32.to_bits(), 0]);
            b.extend([3, 0]);
            put(&mut b, &[0, 1, 2]);
            b.extend([0; 3]);
        } else {
            b.extend([0; 20]);
        }
        closed(&mut d, "MDLS0004", &b);
        let mut b = vec![1, 0, 2, 0];
        b.extend(b"hand\0");
        put_all(&mut b, &model::translate(0.0, 0.0, 3.0));
        closed(&mut d, "MDAT0001", &b);
        let mut b = Vec::new();
        put(&mut b, &[clips.len() as u32]);
        for Clip(id, mode, flags, tracks, events) in clips {
            put(&mut b, &[*id, 0]);
            b.extend(format!("clip{id}\0{mode}\0").as_bytes());
            put_all(&mut b, &[1.0]);
            let frames = if tracks.is_empty() { 0 } else { 2 };
            put(&mut b, &[frames, *flags, if tracks.is_empty() { 0 } else { 3 }]);
            for t in tracks {
                put(&mut b, &[0, t.len() as u32 * 36]);
                t.iter().for_each(|p| put_all(&mut b, p));
            }
            put(&mut b, &[0]);
            if flags & 8 == 0 {
                b.extend([0; 27]);
            } else {
                // Opacities, a blend shape, the box and depths.
                let each = |b: &mut Vec<u8>, last: [f32; 2]| {
                    (0..3).for_each(|i| {
                        put(b, &[0, 8]);
                        put_all(b, if i == 2 { &last } else { &[0.0, 0.0] });
                    })
                };
                b.push(1);
                each(&mut b, [1.0, 0.5]);
                b.push(1);
                put(&mut b, &[1]);
                put_all(&mut b, &[1.0]);
                // One shape, the second one.
                b.extend([1, 0, 1, 0]);
                put(&mut b, &[8]);
                put_all(&mut b, &[0.0, 0.5]);
                b.extend([0; 24]);
                b.push(1);
                each(&mut b, [0.0, -250.0]);
            }
            if flags & 1 != 0 {
                // The second frame of the first one.
                b.extend([0, 0]);
                put(&mut b, &[1, 2, 0, u32::MAX]);
            }
            put(&mut b, &[events.len() as u32]);
            for (at, name) in *events {
                put_all(&mut b, &[*at]);
                b.extend(json!({"frame": at, "name": name}).to_string().as_bytes());
                b.push(0);
            }
            put(&mut b, &[0]);
        }
        b.extend([0; 12]);
        closed(&mut d, "MDLA0007", &b);
        // Two blend shapes of one point.
        let mut b = vec![2, 0];
        put_all(&mut b, &[10.0]);
        put(&mut b, &[1]);
        for (name, way, opacity) in [("smile", [16384i16, 0, 0], 32767i16), ("blink", [0, -32767, 0], 0)] {
            put(&mut b, &[600, 0]);
            b.extend(format!("{name}\0").as_bytes());
            put(&mut b, &[6]);
            way.iter().for_each(|w| b.extend(w.to_le_bytes()));
            put(&mut b, &[2]);
            b.extend(opacity.to_le_bytes());
        }
        closed(&mut d, "MDMP0001", &b);
        d
    }

    fn still(at: Pose) -> Vec<Pose> {
        vec![at; 2]
    }

    fn play(animation: u32) -> Play {
        Play { animation, additive: false, blend: 1.0, rate: 1.0, from: 0.0 }
    }

    fn end(s: &Skeleton, plays: &[Play], time: f32) -> [f32; 3] {
        let m = whole(&s.parents(), &s.posed(plays, time))[2];
        [m[12], m[13], m[14]].map(|v| (v * 100.0).round() / 100.0 + 0.0)
    }

    #[test]
    fn newer_animations_are_read_to_their_ends() {
        let up = || still(moved(0.0, 10.0, 0.0));
        let walk = vec![vec![moved(0.0, 0.0, 0.0), moved(4.0, 0.0, 8.0)], up(), up()];
        let clips = [
            Clip(7, "loop", 12, walk, &[(1.0, "step")]),
            Clip(8, "", 1, Vec::new(), &[]),
            Clip(9, "single", 4, vec![up(), up(), up()], &[]),
        ];
        let s = Skeleton::read(&file(false, &clips)).unwrap().unwrap();
        assert_eq!((s.bones.len(), s.animations.len(), s.chains, s.reaches()), (3, 3, false, false));
        assert_eq!(end(&s, &[], 5.0), [0.0, 20.0, 0.0]);
        assert_eq!(end(&s, &[play(7)], 0.5), [2.0, 20.0, 4.0]);
        // After the last frame comes the first one again.
        assert_eq!([1.5, 2.0].map(|t| end(&s, &[play(7)], t)), [[2.0, 20.0, 4.0], [0.0, 20.0, 0.0]]);
        // What else the first one changes.
        assert!(s.changes_looks() && s.opacities(&[play(9)], 0.0).is_none() && s.depths(&[play(9)], 0.0).is_none());
        assert_eq!(s.opacities(&[play(7)], 0.5), Some(vec![0.0, 0.0, 0.75]));
        assert_eq!(s.depths(&[play(7)], 1.0), Some(vec![0, 100, -50]));
        assert_eq!(s.weights(&[play(7)], &[], 0.5, 0), [0.0, 0.25]);
        assert_eq!(s.weights(&[play(7)], &[(0, 0.75), (9, 2.0)], 0.5, 0), [0.75, 0.25]);
        assert_eq!((s.shape_names(), s.named_weights(&[play(7)], 1.0)), (vec!["smile", "blink"], vec![0.0, 0.5]));
        let halves = [play(7), Play { additive: true, blend: 0.5, ..play(7) }, Play { blend: 0.5, ..play(9) }];
        assert_eq!(s.opacities(&halves, 1.0), Some(vec![0.5, 0.5, 0.75]));
        assert_eq!(s.weights(&halves, &[], 1.0, 0), [0.0, 0.25]);
        assert!(s.weights(&halves, &[], 1.0, 1).is_empty());
        // One that is a single frame of another is held.
        assert_eq!([0.0, 0.7].map(|t| end(&s, &[play(8)], t)), [[4.0, 20.0, 8.0]; 2]);
        assert_eq!([7, 8, 9].map(|n| s.period(&[play(n)])), [2.0, 0.0, 0.0]);
        let facts = s.facts();
        assert_eq!(facts["animations"][0]["events"], json!([{"frame": 1.0, "name": "step"}]));
        assert_eq!((&facts["hooks"][0][0], &facts["hooks"][0][1]), (&json!("hand"), &json!(2)));
        let hand = Hook { name: "hand".into(), bone: 2, at: model::translate(0.0, 0.0, 3.0) };
        for which in [json!("hand"), json!(0), json!({"user": "x", "value": "hand"})] {
            assert_eq!(s.hook(&which), Some(&hand), "{which}");
        }
        assert_eq!((s.hook(&json!("foot")), s.hook(&json!(1))), (None, None));
    }

    #[test]
    fn broken_skeletons_are_refused() {
        let all = file(true, &[Clip(7, "loop", 4, vec![still(moved(0.0, 0.0, 0.0)); 5], &[(1.0, "step")])]);
        for cut in 0..all.len() {
            let _ = Skeleton::read(&all[..cut]);
        }
        assert!(Skeleton::read(b"MDLV0023\0").unwrap().is_none());
    }

    #[test]
    fn limbs_reach_for_their_goals() {
        let slant = |angle: f32| [0.0, 10.0, 0.0, 0.0, 0.0, angle, 1.0, 1.0, 1.0];
        let goal = |x, y, z| {
            let bones = [still(moved(0.0, 0.0, 0.0)), still(slant(0.3)), still(moved(0.0, 10.0, 0.0))];
            bones.into_iter().chain([still(moved(5.0, 0.0, 0.0)), still(moved(x, y, z))]).collect::<Vec<_>>()
        };
        let clips = [Clip(7, "loop", 4, goal(4.0, 12.0, 3.0), &[]), Clip(8, "loop", 4, goal(0.0, 50.0, 0.0), &[])];
        let s = Skeleton::read(&file(true, &clips)).unwrap().unwrap();
        assert!(s.reaches() && !s.chains);
        let there = end(&s, &[play(7)], 0.5);
        assert!((0..3).all(|i| (there[i] - [4.0, 12.0, 3.0][i]).abs() < 0.02), "{there:?}");
        // Bones keep their length when it is too far.
        let far = end(&s, &[play(8)], 0.0);
        assert!(far[1] > 19.9 && far[1] < 20.01, "{far:?}");
    }

    #[test]
    fn limbs_bend_to_their_side() {
        let turned = |angle: f32, mut p: Pose| {
            p[5] = angle;
            p
        };
        let to = |side: f32, goal: Pose| {
            let bones = [0.0, 10.0, 10.0].map(|y| still(moved(0.0, y, 0.0)));
            bones.into_iter().chain([still(moved(side, 5.0, 0.0)), still(goal)]).collect::<Vec<_>>()
        };
        let clips = [
            Clip(7, "loop", 4, to(5.0, turned(0.5, moved(0.0, 12.0, 0.0))), &[]),
            Clip(8, "loop", 4, to(-5.0, moved(0.0, 12.0, 0.0)), &[]),
            // Half the way from where the last bone is turned to the point.
            Clip(9, "loop", 4, to(5.0, moved(0.0, 26.0, 0.0)), &[]),
        ];
        let s = Skeleton::read(&file(true, &clips)).unwrap().unwrap();
        let whole = |id| whole(&s.parents(), &s.posed(&[play(id)], 0.0));
        let (right, left, far) = (whole(7), whole(8), whole(9));
        assert!((right[1][12] - 8.0).abs() < 0.01 && (left[1][12] + 8.0).abs() < 0.01, "{:?} {:?}", right[1], left[1]);
        let angle = |m: &Mat| m[1].atan2(m[0]);
        assert!((angle(&right[2]) - 0.5).abs() < 1e-4 && angle(&left[2]).abs() < 1e-4);
        assert!((angle(&far[2]) - FRAC_PI_2 / 2.0).abs() < 1e-4 && (far[2][13] - 20.0).abs() < 1e-3);
    }

    #[test]
    fn bones_turn_the_short_way_in_space() {
        let a = [0.0, 0.0, 0.0, 0.4, -0.7, 2.9, 1.0, 1.0, 1.0];
        let b = [0.0, 0.0, 0.0, 1.1, 0.2, -2.8, 1.0, 1.0, 1.0];
        let same = |m: &Mat, n: &Mat| (0..16).all(|i| (m[i] - n[i]).abs() < 1e-4);
        assert!(same(&matrix(&between(&a, &b, 0.0)), &matrix(&a)) && same(&matrix(&between(&a, &b, 1.0)), &matrix(&b)));
        // Half the way is as far from one end as from the other.
        let half = matrix(&between(&a, &b, 0.5));
        let like = |n: &Mat| [0, 1, 2, 4, 5, 6, 8, 9, 10].iter().map(|i| half[*i] * n[*i]).sum::<f32>();
        assert!((like(&matrix(&a)) - like(&matrix(&b))).abs() < 1e-4);
        // All of what one is away from the rest, and the rest itself, make that one.
        assert!(same(&matrix(&added(&a, &a, &b, 1.0)), &matrix(&b)));
        let tilted = model::mul(&model::rotate(0.3, 1.2, -0.8), &model::scale(2.0, 3.0, 4.0));
        assert!(same(&matrix(&pose(&tilted)), &tilted));
        assert!(same(&matrix(&pose(&model::rotate(0.5, FRAC_PI_2, 0.2))), &model::rotate(0.5, FRAC_PI_2, 0.2)));
        let mirrored = model::mul(&model::rotate(0.3, 1.2, -0.8), &model::scale(1.0, 1.0, -1.0));
        assert!(same(&matrix(&pose(&mirrored)), &mirrored));
        assert!((turn(3.0, -3.0) - (2.0 * PI - 6.0)).abs() < 1e-5);
    }
}
