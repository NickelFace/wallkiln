// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! sway.rs: bones of 3D models that swing by themselves, such as ponytails, spines and brows.
//!
//! The same as `swing.rs` does for pictures, with the same settings of the editor, but in space: a bone is pulled back to where
//! its parents and the animations want it, along and about all three axes. The editor says neither in which units the settings
//! act nor whose axes it means: lengths are taken in the units of the parent bone and axes as those of the bone itself, which
//! suits the models that were at hand (a ponytail may be 0.03 away, its bones are 0.05 long in a model 100 times as large).

use serde_json::Value;

use crate::model::{self, Mat};
use crate::swing::{Motion, FALL, PAUSE, PULL, STEP};
use crate::we::numbers;

type Vec3 = [f32; 3];

/// How a bone sways.
#[derive(Clone, Debug, PartialEq)]
pub struct Sway {
    /// With a spring; without one it only drags behind.
    spring: bool,
    turns: Option<Motion>,
    about: [bool; 3],
    moves: Option<Motion>,
    along: [bool; 3],
    farthest: f32,
    /// Which way is down for it in a scene whose own down is down, with its mass.
    gravity: Option<Vec3>,
    mass: f32,
    /// Where its tip is, seen from the bone: how far, and which way.
    size: f32,
    tip: Vec3,
    limits: Option<[Vec3; 2]>,
}

impl Sway {
    /// The settings of a bone, if it sways.
    pub fn of(settings: &Value) -> Option<Sway> {
        let on = |k: &str, or: bool| settings[k].as_bool().unwrap_or(or);
        let number = |k: &str, or: f32| settings[k].as_f64().map_or(or, |v| v as f32);
        let three = |k: &str, or: Vec3| match numbers(&settings[k])[..] {
            [x, y, z, ..] => [x, y, z],
            _ => or,
        };
        let way = |k: &str, or: Vec3| Some(model::normalize(three(k, or))).filter(|v| *v != [0.0; 3]).unwrap_or(or);
        let spring = on("se", false);
        if !spring && !on("re", false) {
            return None;
        }
        let pi = std::f32::consts::PI;
        let limits = [three("lamin", [-pi; 3]), three("lamax", [pi; 3])];
        Some(Sway {
            spring,
            turns: on("r", true).then(|| Motion::of(settings, ["rs", "rf", "ri"], spring)),
            about: [on("rax", true), on("ray", true), on("raz", true)],
            moves: on("t", false).then(|| Motion::of(settings, ["ts", "tf", "ti"], spring)),
            along: [on("tax", true), on("tay", true), on("taz", true)],
            farthest: number("tm", 100.0).max(0.0),
            gravity: on("ge", false).then(|| way("gd", [0.0, -1.0, 0.0])),
            mass: number("m", 20.0).clamp(0.0, 10_000.0),
            size: number("s", 0.0),
            tip: way("a", [1.0, 0.0, 0.0]),
            limits: (on("la", false) && (0..3).all(|i| limits[0][i] <= limits[1][i])).then_some(limits),
        })
    }

    /// What is left of the way a bone is behind after `dt`, as for pictures.
    fn returns(&self, m: &Motion, dt: f32) -> f32 {
        if self.spring || self.gravity.is_some() {
            1.0
        } else {
            m.fades(dt)
        }
    }
}

/// What a swaying bone remembers, seen from the model.
#[derive(Clone, Copy, Default)]
struct Behind {
    /// Where the others wanted it last, without its size.
    wanted: Option<Mat>,
    /// How far from there it is, and how fast that changes. A turn is its axis times its angle.
    turned: Vec3,
    turning: Vec3,
    moved: Vec3,
    moving: Vec3,
}

/// All bones of a model over time.
#[derive(Default)]
pub struct Swaying {
    bones: Vec<Behind>,
    time: Option<f32>,
    /// Where the model was in the scene.
    body: Option<Mat>,
}

impl Swaying {
    /// The bones as seen from the model at `time`, where `body` is the place of the model in the scene and `gravity` pulls there.
    /// `own` gives the bones seen from their parents at a time.
    pub fn at(
        &mut self,
        time: f32,
        body: &Mat,
        gravity: Vec3,
        parents: &[Option<usize>],
        sways: &[Option<Sway>],
        own: impl Fn(f32) -> Vec<Mat>,
    ) -> Vec<Mat> {
        self.bones.resize(sways.len(), Behind::default());
        let back = model::inverse(body);
        let gravity = model::normalize(way(&back, gravity)).map(|v| v * length(gravity));
        let from = match self.time {
            Some(t) if (0.0..PAUSE).contains(&(time - t)) => t,
            // Not drawn for a while, or a loop begins again: it goes on from there as it was.
            Some(_) => {
                self.bones.iter_mut().for_each(|b| b.wanted = None);
                self.body = None;
                time
            }
            None => {
                // The first picture has everything hanging still already.
                let still = own(time);
                for _ in 0..(3.0 / STEP) as u32 {
                    self.step(STEP, gravity, parents, sways, &still);
                }
                time
            }
        };
        // What was still in the scene while the model went on is now somewhere else, seen from it. Its size does not count.
        let gone = self.body.replace(*body).filter(|b| b != body).map(|before| {
            let m = model::mul(&back, &before);
            ([m[12], m[13], m[14]], turn_of(&straight(&m)))
        });
        // That after a part of the way.
        let part = |s: f32| {
            let ([x, y, z], turn) = gone.unwrap_or_default();
            model::mul(&model::translate(x * s, y * s, z * s), &turning_by(turn.map(|v| v * s)))
        };
        self.time = Some(time);
        let steps = ((time - from) / STEP).ceil().max(1.0);
        let dt = (time - from) / steps;
        let mut out = Vec::new();
        for i in 1..=steps as u32 {
            if gone.is_some() {
                let went = model::mul(&part(i as f32 / steps), &model::inverse(&part((i - 1) as f32 / steps)));
                self.bones.iter_mut().for_each(|b| b.seen_from(&went));
            }
            out = self.step(dt, gravity, parents, sways, &own(from + dt * i as f32));
        }
        out
    }

    /// Push one bone, or all, by a change of speed: of its place, and of its angle in radians.
    pub fn push(&mut self, bone: Option<usize>, by: Vec3, turn: Vec3) {
        for (_, b) in self.bones.iter_mut().enumerate().filter(|(i, _)| bone.is_none_or(|n| n == *i)) {
            b.moving = plus(b.moving, by);
            b.turning = plus(b.turning, turn);
        }
    }

    /// Let one bone, or all, hang where the others want them.
    pub fn still(&mut self, bone: Option<usize>) {
        for (_, b) in self.bones.iter_mut().enumerate().filter(|(i, _)| bone.is_none_or(|n| n == *i)) {
            *b = Behind::default();
        }
    }

    fn step(&mut self, dt: f32, gravity: Vec3, parents: &[Option<usize>], sways: &[Option<Sway>], own: &[Mat]) -> Vec<Mat> {
        let mut out: Vec<Mat> = Vec::with_capacity(own.len());
        for (i, m) in own.iter().enumerate() {
            let over = parents[i].map_or(model::IDENTITY, |p| out[p]);
            let mut world = model::mul(&over, m);
            if let Some(sway) = &sways[i] {
                // How large the units of its parent are.
                let unit = length([over[0], over[1], over[2]]).max(1e-9);
                self.bones[i].step(dt, gravity, sway, &world, unit);
                self.bones[i].place(&mut world);
            }
            out.push(world);
        }
        out
    }
}

fn length(v: Vec3) -> f32 {
    model::dot(v, v).sqrt()
}

fn plus(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i])
}

/// A way turned by a matrix.
fn way(m: &Mat, v: Vec3) -> Vec3 {
    std::array::from_fn(|r| m[r] * v[0] + m[4 + r] * v[1] + m[8 + r] * v[2])
}

/// Only how a matrix turns.
fn straight(m: &Mat) -> Mat {
    let mut out = model::IDENTITY;
    for c in [0, 4, 8] {
        out[c..c + 3].copy_from_slice(&model::normalize([m[c], m[c + 1], m[c + 2]]));
    }
    out
}

fn transposed(m: &Mat) -> Mat {
    std::array::from_fn(|i| m[i % 4 * 4 + i / 4])
}

/// The axis times the angle of a matrix that only turns.
fn turn_of(m: &Mat) -> Vec3 {
    let axis = [m[6] - m[9], m[8] - m[2], m[1] - m[4]];
    let (sin, cos) = (length(axis) / 2.0, (m[0] + m[5] + m[10] - 1.0) / 2.0);
    let angle = sin.atan2(cos);
    // So little that it is no more than the sine, or half a circle, whose axis is of no use here.
    if sin < 1e-6 {
        return axis.map(|v| v / 2.0);
    }
    axis.map(|v| v / (2.0 * sin) * angle)
}

fn turning_by(v: Vec3) -> Mat {
    let angle = length(v);
    if angle < 1e-9 {
        return model::IDENTITY;
    }
    let [x, y, z] = v.map(|v| v / angle);
    let (s, c) = angle.sin_cos();
    let t = 1.0 - c;
    [
        c + x * x * t,
        y * x * t + z * s,
        z * x * t - y * s,
        0.0,
        x * y * t - z * s,
        c + y * y * t,
        z * y * t + x * s,
        0.0,
        x * z * t + y * s,
        y * z * t - x * s,
        c + z * z * t,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ]
}

impl Behind {
    /// The same after the model itself went: `gone` leads from what it saw before to what it sees now.
    fn seen_from(&mut self, gone: &Mat) {
        self.wanted = self.wanted.map(|w| model::mul(gone, &w));
        for v in [&mut self.turned, &mut self.turning, &mut self.moved, &mut self.moving] {
            *v = way(gone, *v);
        }
    }

    fn step(&mut self, dt: f32, gravity: Vec3, sway: &Sway, world: &Mat, unit: f32) {
        let axes = straight(world);
        let mut wanted = axes;
        wanted[12..15].copy_from_slice(&world[12..15]);
        let before = self.wanted.replace(wanted).unwrap_or(wanted);
        let gone: Vec3 = std::array::from_fn(|i| wanted[12 + i] - before[12 + i]);
        // Only what its settings let change, along its own axes.
        let only = |v: Vec3, on: [bool; 3]| {
            if on == [true; 3] {
                return v;
            }
            let own = way(&transposed(&axes), v);
            way(&axes, std::array::from_fn(|i| if on[i] { own[i] } else { 0.0 }))
        };
        // The bone says where down is in a scene whose own down is down.
        let pull = sway.gravity.map_or([0.0; 3], |down| {
            let much = length(gravity);
            let from = [0.0, -1.0, 0.0];
            let to = model::normalize(gravity);
            let axis = crate::swarm::cross(from, to);
            let sin = length(axis);
            let angle = sin.atan2(model::dot(from, to));
            let about = if sin < 1e-6 { [angle, 0.0, 0.0] } else { axis.map(|v| v / sin * angle) };
            way(&turning_by(about), down).map(|v| v * much * sway.mass)
        });
        if let Some(m) = sway.moves {
            self.moved = only(std::array::from_fn(|i| self.moved[i] - gone[i] * m.inertia), sway.along);
            for i in 0..3 {
                let force = pull[i] * FALL * unit - m.stiffness * self.moved[i];
                self.moving[i] = (self.moving[i] + force * dt) / (1.0 + m.friction * dt);
            }
            self.moving = only(self.moving, sway.along);
            self.moved = plus(self.moved, self.moving.map(|v| v * dt)).map(|v| v * sway.returns(&m, dt));
            let (far, most) = (length(self.moved), sway.farthest * unit);
            if far > most {
                self.moved = self.moved.map(|v| v * most / far);
                self.moving = [0.0; 3];
            }
        }
        let Some(m) = sway.turns else { return };
        let went = turn_of(&model::mul(&axes, &transposed(&straight(&before))));
        self.turned = std::array::from_fn(|i| self.turned[i] - went[i] * m.inertia);
        let tip = |turned: Vec3| way(&turning_by(turned), way(&axes, sway.tip));
        if sway.size > 0.0 {
            // The tip stays behind when the bone goes away under it.
            let by = crate::swarm::cross(tip(self.turned), gone.map(|v| -v)).map(|v| v / (sway.size * unit) * m.inertia);
            let much = length(by);
            self.turned = plus(self.turned, by.map(|v| if much > 0.5 { v * 0.5 / much } else { v }));
        }
        let force = crate::swarm::cross(tip(self.turned), pull);
        for i in 0..3 {
            self.turning[i] = (self.turning[i] + (force[i] * PULL - m.stiffness * self.turned[i]) * dt) / (1.0 + m.friction * dt);
        }
        self.turning = only(self.turning, sway.about);
        self.turned = only(plus(self.turned, self.turning.map(|v| v * dt)).map(|v| v * sway.returns(&m, dt)), sway.about);
        // The short way round.
        let angle = length(self.turned);
        if angle > std::f32::consts::PI {
            self.turned = self.turned.map(|v| v * (1.0 - std::f32::consts::TAU / angle));
        }
        if let Some([low, high]) = sway.limits {
            let own = way(&transposed(&axes), self.turned);
            let held: Vec3 = std::array::from_fn(|i| own[i].clamp(low[i], high[i]));
            if held != own {
                (self.turned, self.turning) = (way(&axes, held), [0.0; 3]);
            }
        }
    }

    /// Turn a bone round its own place, and move it.
    fn place(&self, m: &mut Mat) {
        let at = [m[12], m[13], m[14]];
        let turned = model::mul(&turning_by(self.turned), m);
        *m = turned;
        for i in 0..3 {
            m[12 + i] = at[i] + self.moved[i];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const DOWN: Vec3 = [0.0, -1.0, 0.0];

    fn close(a: Vec3, b: Vec3, by: f32) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < by)
    }

    /// One bone with these settings on a model that goes `way(t)`. The bone at the end, seen from the model.
    fn run(settings: Value, way: impl Fn(f32) -> Mat, until: f32) -> Mat {
        let (mut all, sways) = (Swaying::default(), [Sway::of(&settings)]);
        let mut last = Vec::new();
        for i in 0..=(until * 30.0).round() as u32 {
            let t = i as f32 / 30.0;
            last = all.at(t, &way(t), DOWN, &[None], &sways, |_| vec![model::IDENTITY]);
        }
        last[0]
    }

    #[test]
    fn a_turn_is_its_axis_and_its_angle() {
        for v in [[0.3, -0.5, 1.2], [0.0, 0.0, 3.0], [1e-4, 0.0, 0.0]] {
            assert!(close(turn_of(&turning_by(v)), v, 1e-4), "{v:?}");
        }
        assert!(close(way(&turning_by([0.0, 0.0, std::f32::consts::FRAC_PI_2]), [1.0, 0.0, 0.0]), [0.0, 1.0, 0.0], 1e-6));
    }

    #[test]
    fn a_ponytail_stays_behind_and_comes_back() {
        // As in a real model: a spring that only moves it, and not far.
        let hair = json!({"se": true, "r": false, "t": true, "ts": 300, "tf": 20, "ti": 30, "tm": 0.03});
        let go = |t: f32| model::translate(0.0, 0.0, t.min(1.0) * 10.0);
        let at = |t| {
            let m = run(hair.clone(), go, t);
            [m[12], m[13], m[14]]
        };
        assert!(close(at(0.5), [0.0, 0.0, -0.03], 1e-4), "no further than it may: {:?}", at(0.5));
        assert!(close(at(4.0), [0.0; 3], 1e-4));
        // Units of a model as large as it is wherever it stands.
        let large = |t: f32| model::mul(&go(t), &model::scale(0.01, 0.01, 0.01));
        assert!(run(hair, large, 0.5)[14] < -0.02);
    }

    #[test]
    fn a_wing_turns_about_the_axes_it_may() {
        let wing = json!({"se": true, "r": true, "t": false, "rs": 100, "rf": 5, "ri": 0, "rax": false, "la": true,
            "lamin": "-3 -3 -0.2", "lamax": "3 3 0.2"});
        let spun = |turn: fn(f32) -> Mat| {
            let m = run(wing.clone(), |t| turn(t.min(0.2) * 5.0), 0.2);
            turn_of(&straight(&m))
        };
        assert!(close(spun(|a| model::rotate(a, 0.0, 0.0)), [0.0; 3], 1e-3));
        let [x, y, z] = spun(|a| model::rotate(0.0, a, 0.0));
        assert!(y < -0.2 && x.abs() + z.abs() < 1e-3, "{x} {y} {z}");
        assert!((spun(|a| model::rotate(0.0, 0.0, a))[2] + 0.2).abs() < 1e-3, "no further than it may");
    }

    #[test]
    fn a_tail_hangs_down() {
        let tail = json!({"se": true, "rs": 0, "rf": 5, "ge": true, "m": 20, "s": 1, "a": "1 0 0"});
        let m = run(tail.clone(), |_| model::IDENTITY, 0.0);
        assert!(close([m[0], m[1], m[2]], DOWN, 0.02), "{m:?}");
        // Also on a model that lies on its side.
        let m = run(tail, |_| model::rotate(1.0, 0.0, 0.0), 0.0);
        assert!(close(way(&model::rotate(1.0, 0.0, 0.0), [m[0], m[1], m[2]]), DOWN, 0.02), "{m:?}");
    }

    #[test]
    fn only_simulated_bones_sway() {
        assert_eq!(Sway::of(&Value::Null), None);
        assert_eq!(Sway::of(&json!({"se": false, "re": false, "t": true})), None);
        assert!(Sway::of(&json!({"re": true})).is_some());
    }
}
