// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! swing.rs: bones of a puppet that swing by themselves, such as hair (Wallpaper Engine's bone physics).
//!
//! A bone hangs behind where its parents and the animations want it, and a spring, gravity and friction bring it back. The
//! settings are the ones the editor of Wallpaper Engine keeps with each bone, its defaults too. It does not say in which
//! units they act: `PULL` and the way of a bone without a spring are chosen by eye.

use serde_json::Value;

use crate::model::{self, Mat};
use crate::we::{numbers, plain};

/// Seconds between two steps, at most.
pub const STEP: f32 = 1.0 / 120.0;
/// Longer than this between two pictures: the wallpaper was not drawn, and nothing swings from it.
pub const PAUSE: f32 = 0.5;
/// How strongly gravity turns a tip of mass 1, and moves the bone (points of the picture for the latter).
pub const PULL: f32 = 0.981;
pub const FALL: f32 = 9.81;
/// The wind pulls every tip like gravity one of this mass (the editor's own default).
const SAIL: f32 = 20.0;

/// How a bone swings.
#[derive(Clone, Debug, PartialEq)]
pub struct Swing {
    /// With a spring; without one it only drags behind.
    spring: bool,
    turns: Option<Motion>,
    moves: Option<Motion>,
    along: [bool; 2],
    farthest: f32,
    gravity: Option<[f32; 2]>,
    mass: f32,
    /// Where its tip is, seen from the bone: how far, and which way.
    size: f32,
    tip: [f32; 2],
    limits: Option<[f32; 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub stiffness: f32,
    pub friction: f32,
    /// How much of the way of its parent it stays behind: 1 all of it.
    pub inertia: f32,
}

impl Motion {
    /// From the settings with these names.
    pub fn of(settings: &Value, [stiffness, friction, inertia]: [&str; 3], spring: bool) -> Motion {
        let number = |k: &str, or: f32| settings[k].as_f64().map_or(or, |v| v as f32);
        Motion {
            stiffness: if spring { number(stiffness, 200.0).clamp(-1000.0, 5000.0) } else { 0.0 },
            friction: number(friction, 20.0).clamp(0.0, 1000.0),
            inertia: 1.0 - number(inertia, 30.0).clamp(-900.0, 100.0) / 100.0,
        }
    }

    /// What is left after `dt` of the way a bone without a spring is behind: it follows, slower with more friction.
    pub fn fades(&self, dt: f32) -> f32 {
        (-100.0 / self.friction.max(1.0) * dt).exp()
    }
}

impl Swing {
    /// The settings of a bone, if it swings.
    pub fn of(settings: &Value) -> Option<Swing> {
        let on = |k: &str, or: bool| settings[k].as_bool().unwrap_or(or);
        let number = |k: &str, or: f32| settings[k].as_f64().map_or(or, |v| v as f32);
        let pair = |k: &str, or: [f32; 2]| match numbers(&settings[k])[..] {
            [x, y, ..] if x.hypot(y) > 1e-3 => [x / x.hypot(y), y / x.hypot(y)],
            _ => or,
        };
        let spring = on("se", false);
        if !spring && !on("re", false) {
            return None;
        }
        let motion = |s: &str, f: &str, i: &str| Motion::of(settings, [s, f, i], spring);
        let angle = |k: &str, or: f32| numbers(&settings[k]).get(2).copied().unwrap_or(or);
        let pi = std::f32::consts::PI;
        let limits = [angle("lamin", -pi), angle("lamax", pi)];
        Some(Swing {
            spring,
            // Pictures turn only in their plane.
            turns: (on("r", true) && on("raz", true)).then(|| motion("rs", "rf", "ri")),
            moves: on("t", false).then(|| motion("ts", "tf", "ti")),
            along: [on("tax", true), on("tay", true)],
            farthest: number("tm", 100.0).max(0.0),
            gravity: on("ge", false).then(|| pair("gd", [0.0, -1.0])),
            mass: number("m", 20.0).clamp(0.0, 10_000.0),
            size: number("s", 0.0),
            tip: pair("a", [1.0, 0.0]),
            limits: (on("la", false) && limits[0] <= limits[1]).then_some(limits),
        })
    }
}

/// The gravity and the wind of a scene: which way and how strong.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Air {
    gravity: ([f32; 2], f32),
    wind: [f32; 2],
}

impl Default for Air {
    fn default() -> Self {
        Air { gravity: ([0.0, -1.0], 1.0), wind: [0.0; 2] }
    }
}

impl Air {
    pub fn of(general: &Value) -> Air {
        let number = |k: &str| numbers(&general[k]).first().copied().unwrap_or(1.0);
        let pair = |k: &str, or: [f32; 2]| match numbers(&general[k])[..] {
            [x, y, ..] => [x, y],
            _ => or,
        };
        let blows = plain(&general["windenabled"]).as_bool().unwrap_or(false);
        let (wind, much) = (pair("winddirection", [0.707; 2]), number("windstrength"));
        Air {
            gravity: (pair("gravitydirection", [0.0, -1.0]), number("gravitystrength")),
            wind: if blows { wind.map(|v| v * much) } else { [0.0; 2] },
        }
    }

    /// What pulls the tip of a bone.
    fn pull(&self, swing: &Swing) -> [f32; 2] {
        let mut out = self.wind.map(|v| v * SAIL);
        if let Some([x, y]) = swing.gravity {
            // The bone says where down is in a scene whose own down is down.
            let ([gx, gy], much) = self.gravity;
            let much = much * swing.mass;
            out[0] += (-gy * x - gx * y) * much;
            out[1] += (gx * x - gy * y) * much;
        }
        out
    }
}

/// What a swinging bone remembers.
#[derive(Clone, Copy, Default)]
struct Behind {
    /// Where the others wanted it last: the place and the angle.
    wanted: Option<([f32; 2], f32)>,
    /// How far from there it is, and how fast that changes.
    turned: f32,
    turning: f32,
    moved: [f32; 2],
    moving: [f32; 2],
}

/// All bones of a puppet over time.
#[derive(Default)]
pub struct Swinging {
    bones: Vec<Behind>,
    time: Option<f32>,
    /// Where the whole picture was, in its own points.
    body: [f32; 2],
}

impl Swinging {
    /// The bones as seen from the picture at `time`, where `body` is the place of the picture. `own` gives the bones seen
    /// from their parents at a time.
    pub fn at(
        &mut self,
        time: f32,
        body: [f32; 2],
        air: &Air,
        parents: &[Option<usize>],
        swings: &[Option<Swing>],
        own: impl Fn(f32) -> Vec<Mat>,
    ) -> Vec<Mat> {
        self.bones.resize(swings.len(), Behind::default());
        let from = match self.time {
            Some(t) if (0.0..PAUSE).contains(&(time - t)) => t,
            // Not drawn for a while, or a loop begins again: it goes on from there as it was.
            Some(_) => {
                self.bones.iter_mut().for_each(|b| b.wanted = None);
                self.body = body;
                time
            }
            None => {
                // The first picture has everything hanging still already.
                self.body = body;
                let still = own(time);
                for _ in 0..(3.0 / STEP) as u32 {
                    self.step(STEP, [0.0; 2], air, parents, swings, &still);
                }
                time
            }
        };
        self.time = Some(time);
        let steps = ((time - from) / STEP).ceil().max(1.0);
        let dt = (time - from) / steps;
        let far = std::array::from_fn(|i| (body[i] - self.body[i]) / steps);
        self.body = body;
        let mut out = Vec::new();
        for i in 1..=steps as u32 {
            out = self.step(dt, far, air, parents, swings, &own(from + dt * i as f32));
        }
        out
    }

    /// Push one bone, or all, by a change of speed: of its place, and of its angle in radians.
    pub fn push(&mut self, bone: Option<usize>, by: [f32; 2], turn: f32) {
        for (_, b) in self.bones.iter_mut().enumerate().filter(|(i, _)| bone.is_none_or(|n| n == *i)) {
            b.moving = [b.moving[0] + by[0], b.moving[1] + by[1]];
            b.turning += turn;
        }
    }

    /// Let one bone, or all, hang where the others want them.
    pub fn still(&mut self, bone: Option<usize>) {
        for (_, b) in self.bones.iter_mut().enumerate().filter(|(i, _)| bone.is_none_or(|n| n == *i)) {
            *b = Behind::default();
        }
    }

    fn step(&mut self, dt: f32, body: [f32; 2], air: &Air, parents: &[Option<usize>], swings: &[Option<Swing>], own: &[Mat]) -> Vec<Mat> {
        let mut out: Vec<Mat> = Vec::with_capacity(own.len());
        for (i, m) in own.iter().enumerate() {
            let mut world = parents[i].map_or(*m, |p| model::mul(&out[p], m));
            if let Some(swing) = &swings[i] {
                self.bones[i].step(dt, body, air.pull(swing), swing, &world);
                self.bones[i].place(&mut world);
            }
            out.push(world);
        }
        out
    }
}

/// The short way round.
fn wrap(angle: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (angle + PI).rem_euclid(TAU) - PI
}

impl Behind {
    fn step(&mut self, dt: f32, body: [f32; 2], pull: [f32; 2], swing: &Swing, world: &Mat) {
        let (at, angle) = ([world[12], world[13]], world[1].atan2(world[0]));
        let (before, was) = self.wanted.unwrap_or((at, angle));
        self.wanted = Some((at, angle));
        let way: [f32; 2] = std::array::from_fn(|i| at[i] - before[i] + body[i]);
        if let Some(m) = swing.moves {
            for i in (0..2).filter(|i| swing.along[*i]) {
                self.moved[i] -= way[i] * m.inertia;
                let force = pull[i] * FALL - m.stiffness * self.moved[i];
                self.moving[i] = (self.moving[i] + force * dt) / (1.0 + m.friction * dt);
                self.moved[i] += self.moving[i] * dt;
                self.moved[i] *= swing.returns(&m, dt);
            }
            let far = self.moved[0].hypot(self.moved[1]);
            if far > swing.farthest {
                self.moved = self.moved.map(|v| v * swing.farthest / far);
                self.moving = [0.0; 2];
            }
        }
        let Some(m) = swing.turns else { return };
        self.turned -= wrap(angle - was) * m.inertia;
        let tip = |turned: f32| {
            let [x, y] = [world[0] * swing.tip[0] + world[4] * swing.tip[1], world[1] * swing.tip[0] + world[5] * swing.tip[1]];
            let (sin, cos) = turned.sin_cos();
            let long = x.hypot(y).max(1e-6);
            [(x * cos - y * sin) / long, (x * sin + y * cos) / long]
        };
        if swing.size >= 1.0 {
            // The tip stays behind when the bone goes away under it.
            let t = tip(self.turned);
            self.turned -= ((t[0] * way[1] - t[1] * way[0]) / swing.size * m.inertia).clamp(-0.5, 0.5);
        }
        let t = tip(self.turned);
        let force = (t[0] * pull[1] - t[1] * pull[0]) * PULL - m.stiffness * self.turned;
        self.turning = (self.turning + force * dt) / (1.0 + m.friction * dt);
        self.turned = wrap(self.turned + self.turning * dt) * swing.returns(&m, dt);
        if let Some([low, high]) = swing.limits {
            let held = self.turned.clamp(low, high);
            if held != self.turned {
                (self.turned, self.turning) = (held, 0.0);
            }
        }
    }

    /// Turn a bone round its own place, and move it.
    fn place(&self, m: &mut Mat) {
        let (sin, cos) = self.turned.sin_cos();
        for c in [0, 4, 8] {
            let (x, y) = (m[c], m[c + 1]);
            (m[c], m[c + 1]) = (x * cos - y * sin, x * sin + y * cos);
        }
        m[12] += self.moved[0];
        m[13] += self.moved[1];
    }
}

impl Swing {
    /// What is left of the way a bone is behind after `dt`: without a spring and gravity it follows, slower with more friction.
    fn returns(&self, m: &Motion, dt: f32) -> f32 {
        if self.spring || self.gravity.is_some() {
            1.0
        } else {
            m.fades(dt)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// One bone with these settings, which hangs down and goes `way(t)` to the right. Its angle from down and its place.
    fn run(settings: Value, air: Air, way: impl Fn(f32) -> f32 + Copy, until: f32) -> (f32, [f32; 2]) {
        let own = |t: f32| vec![model::mul(&model::translate(way(t), 0.0, 0.0), &model::rotate(0.0, 0.0, -std::f32::consts::FRAC_PI_2))];
        let (mut all, swings) = (Swinging::default(), [Swing::of(&settings)]);
        let mut last = Vec::new();
        for i in 0..=(until * 30.0) as u32 {
            last = all.at(i as f32 / 30.0, [0.0; 2], &air, &[None], &swings, own);
        }
        (wrap(last[0][1].atan2(last[0][0]) + std::f32::consts::FRAC_PI_2), [last[0][12], last[0][13]])
    }

    #[test]
    fn only_simulated_bones_swing() {
        assert_eq!(Swing::of(&Value::Null), None);
        assert_eq!(Swing::of(&json!({"m": 20, "se": false, "re": false})), None);
        let s = Swing::of(&json!({"se": true, "ri": -5, "la": true, "lamin": "0 0 -1", "lamax": "0 0 1"})).unwrap();
        assert_eq!((s.turns.unwrap().inertia, s.limits, s.moves), (1.05, Some([-1.0, 1.0]), None));
    }

    #[test]
    fn hair_hangs_still_stays_behind_and_comes_back() {
        // As in a real scene: gravity alone holds it, against a weak spring that pushes away.
        let hair = json!({"se": true, "rs": -5, "rf": 25, "ri": -10, "ge": true, "gd": "0 -1 0", "m": 100, "s": 1000});
        assert!(run(hair.clone(), Air::default(), |_| 0.0, 2.0).0.abs() < 1e-3);
        let go = |t: f32| t.min(1.0) * 600.0;
        let (angle, at) = run(hair.clone(), Air::default(), go, 0.5);
        assert!(angle < -0.05, "the tip stays behind on the left: {angle}");
        assert_eq!(at, [300.0, 0.0]);
        assert!(run(hair, Air::default(), go, 6.0).0.abs() < 0.01);
    }

    #[test]
    fn the_way_is_limited() {
        let falls = json!({"re": true, "r": false, "t": true, "ge": true, "tm": 40, "tf": 5});
        let (_, at) = run(falls, Air::default(), |_| 0.0, 1.0);
        assert!((at[1] + 40.0).abs() < 0.01, "{at:?}");
        let pushed = json!({"re": true, "ge": true, "gd": "1 0 0", "la": true, "lamin": "0 0 -0.5", "lamax": "0 0 0.5"});
        assert!((run(pushed, Air::default(), |_| 0.0, 1.0).0 - 0.5).abs() < 1e-3);
    }

    #[test]
    fn wind_and_gravity_come_from_the_scene() {
        let hair = json!({"se": true, "rs": 0, "ge": true, "m": 20, "s": 100});
        let general = json!({"windenabled": true, "winddirection": "1 0 0", "windstrength": 1.0});
        let (angle, _) = run(hair.clone(), Air::of(&general), |_| 0.0, 1.0);
        assert!((angle - std::f32::consts::FRAC_PI_4).abs() < 0.01, "as strong as gravity: {angle}");
        assert_eq!(Air::of(&json!({"windenabled": false, "windstrength": 3.0})).wind, [0.0; 2]);
        let aside = Air::of(&json!({"gravitydirection": "1 0 0", "gravitystrength": 1.0}));
        assert!((run(hair, aside, |_| 0.0, 3.0).0 - std::f32::consts::FRAC_PI_2).abs() < 0.02);
    }

    #[test]
    fn a_pause_does_not_throw_it_about() {
        let hair = json!({"se": true, "rs": 100, "s": 100, "t": true});
        let swings = [Swing::of(&hair)];
        let own = |t: f32| vec![model::translate(t * 100.0, 0.0, 0.0)];
        let mut all = Swinging::default();
        for time in [0.0, 60.0, 5.0] {
            let m = all.at(time, [0.0; 2], &Air::default(), &[None], &swings, own);
            assert!((m[0][12] - time * 100.0).abs() < 1e-3 && m[0][1].abs() < 1e-3);
        }
    }
}
