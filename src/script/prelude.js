// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// What a scene's scripts see: vectors, the engine, the scene and its layers.
// Everything lives in here; the renderer only calls `__start` once and
// `__frame` for every picture, and gets back a list of what changed.
"use strict";
(function (global) {
    const DEG = 180 / Math.PI;
    let changes = [];
    const emit = (...change) => changes.push(change);

    // ── Vectors ────────────────────────────────────────────────────────────
    function vector(name, axes) {
        const n = axes.length;
        const read = (v, i) => (typeof v === "number" ? v : +(v[axes[i]] ?? 0));
        const C = {
            [name]: class {
                constructor(...args) {
                    let from = args;
                    if (args.length === 1) {
                        const a = args[0];
                        if (typeof a === "string") from = a.trim().split(/\s+/).map(Number);
                        else if (typeof a === "number") from = Array(n).fill(a);
                        else if (Array.isArray(a)) from = a;
                        else if (a && typeof a === "object") from = axes.map((k) => a[k]);
                    }
                    axes.forEach((k, i) => { this[k] = +(from[i] ?? 0) || 0; });
                }
                map(f) { return new C(...axes.map((k, i) => f(this[k], i))); }
                add(v) { return this.map((x, i) => x + read(v, i)); }
                subtract(v) { return this.map((x, i) => x - read(v, i)); }
                multiply(v) { return this.map((x, i) => x * read(v, i)); }
                divide(v) { return this.map((x, i) => x / read(v, i)); }
                copy() { return this.map((x) => x); }
                equals(v) { return !!v && axes.every((k) => this[k] === v[k]); }
                isFinite() { return axes.every((k) => Number.isFinite(this[k])); }
                dot(v) { return axes.reduce((s, k, i) => s + this[k] * read(v, i), 0); }
                lengthSqr() { return this.dot(this); }
                length() { return Math.sqrt(this.lengthSqr()); }
                distance(v) { return this.subtract(v).length(); }
                distanceSqr(v) { return this.subtract(v).lengthSqr(); }
                normalize() { const l = this.length(); return l > 0 ? this.divide(l) : this.copy(); }
                mix(v, t) { return this.map((x, i) => x + (read(v, i) - x) * t); }
                min(v) { return this.map((x, i) => Math.min(x, read(v, i))); }
                max(v) { return this.map((x, i) => Math.max(x, read(v, i))); }
                abs() { return this.map(Math.abs); }
                sign() { return this.map(Math.sign); }
                round() { return this.map(Math.round); }
                floor() { return this.map(Math.floor); }
                ceil() { return this.map(Math.ceil); }
                negate() { return this.map((x) => -x); }
                reflect(normal) { return this.subtract(new C(normal).multiply(2 * this.dot(normal))); }
                // As Wallpaper Engine's `baseclasses.js` does them.
                clamp(lo, hi) { return this.map((x, i) => Math.max(read(lo, i), Math.min(read(hi, i), x))); }
                fract() { return this.map((x) => x - Math.floor(x)); }
                mod(v) { return this.map((x, i) => x - read(v, i) * Math.floor(x / read(v, i))); }
                project(v) {
                    const onto = new C(v), d = onto.lengthSqr();
                    return d === 0 ? new C(0) : onto.multiply(this.dot(onto) / d);
                }
                toArray() { return axes.map((k) => this[k]); }
                toString() { return axes.map((k) => this[k]).join(" "); }
            },
        }[name];
        // Colours are vectors too.
        ["r", "g", "b", "a"].slice(0, n).forEach((c, i) =>
            Object.defineProperty(C.prototype, c, { get() { return this[axes[i]]; }, set(v) { this[axes[i]] = v; } }));
        return C;
    }
    const Vec2 = vector("Vec2", ["x", "y"]);
    const Vec3 = vector("Vec3", ["x", "y", "z"]);
    const Vec4 = vector("Vec4", ["x", "y", "z", "w"]);
    Vec2.prototype.perpendicular = function () { return new Vec2(-this.y, this.x); };
    // Between two flat vectors the angle has a sign, between others it has not.
    Vec2.prototype.angleBetween = function (v) { return Math.atan2(this.x * v.y - this.y * v.x, this.x * v.x + this.y * v.y) * DEG; };
    Vec3.prototype.angleBetween = function (v) {
        const d = Math.sqrt(this.lengthSqr() * new Vec3(v).lengthSqr());
        return d === 0 ? 0 : Math.acos(Math.max(-1, Math.min(1, this.dot(v) / d))) * DEG;
    };
    Vec3.prototype.refract = function (normal, eta) {
        const n = new Vec3(normal), along = n.dot(this), k = 1 - eta * eta * (1 - along * along);
        return k < 0 ? new Vec3(0) : this.multiply(eta).subtract(n.multiply(eta * along + Math.sqrt(k)));
    };
    // `theta` is the angle from +Y, `phi` the one around it, both in degrees.
    Vec3.prototype.toSpherical = function () {
        const r = this.length();
        return r === 0 ? new Vec3(0) : new Vec3(r, Math.acos(this.y / r) * DEG, Math.atan2(this.z, this.x) * DEG);
    };
    Vec3.fromSpherical = (r, theta, phi) => {
        const t = theta / DEG, p = phi / DEG, side = r * Math.sin(t);
        return new Vec3(side * Math.cos(p), r * Math.cos(t), side * Math.sin(p));
    };
    Vec3.prototype.cross = function (v) {
        return new Vec3(this.y * v.z - this.z * v.y, this.z * v.x - this.x * v.z, this.x * v.y - this.y * v.x);
    };

    // ── Modules a script may import ────────────────────────────────────────
    const WEMath = {
        deg2rad: 1 / DEG,
        rad2deg: DEG,
        mix: (a, b, t) => a + (b - a) * t,
        smoothStep(lo, hi, v) {
            const t = Math.max(0, Math.min(1, (v - lo) / (hi - lo)));
            return t * t * (3 - 2 * t);
        },
    };
    const WEColor = {
        rgb2hsv(c) {
            const hi = Math.max(c.x, c.y, c.z), d = hi - Math.min(c.x, c.y, c.z);
            let h = 0;
            if (d > 0) {
                if (hi === c.x) h = ((c.y - c.z) / d + 6) % 6;
                else if (hi === c.y) h = (c.z - c.x) / d + 2;
                else h = (c.x - c.y) / d + 4;
            }
            return new Vec3(h / 6, hi > 0 ? d / hi : 0, hi);
        },
        hsv2rgb(c) {
            const part = (n) => {
                const k = (n + c.x * 6) % 6;
                return c.z - c.z * c.y * Math.max(0, Math.min(k, 4 - k, 1));
            };
            return new Vec3(part(5), part(3), part(1));
        },
        normalizeColor: (c) => new Vec3(c).divide(255),
        expandColor: (c) => new Vec3(c).multiply(255),
    };
    const WEVector = {
        angleVector2: (a) => new Vec2(Math.cos(a / DEG), Math.sin(a / DEG)),
        vectorAngle2: (v) => Math.atan2(v.y, v.x) * DEG,
    };
    const MODULES = { WEMath, WEColor, WEVector };
    const MediaPlaybackEvent = { PLAYBACK_STOPPED: 0, PLAYBACK_PLAYING: 1, PLAYBACK_PAUSED: 2 };

    // `instance` of a particle layer: `lifetime`, `colorn` and the eight control points with their angles.
    const instances = new Map();
    function particleInstance(id, given) {
        const out = {};
        const property = (name, start, send) => {
            let now = start;
            Object.defineProperty(out, name, { enumerable: true,
                get: () => now instanceof Vec3 ? new Vec3(now) : now,
                set: (v) => {
                    const next = typeof start === "number" ? +v : new Vec3(v);
                    if (!(typeof next === "number" ? Number.isFinite(next) : next.isFinite())) return;
                    if (next.equals ? next.equals(now) : next === now) return;
                    now = next;
                    emit("particles", id, "set", name, typeof next === "number" ? [next, next, next] : [next.x, next.y, next.z]);
                } });
        };
        const vector = (v, or) => { const n = numbers(plain(v)); return n.length ? new Vec3(n[0], n[1] ?? 0, n[2] ?? 0) : new Vec3(or); };
        property("lifetime", numbers(plain(given.lifetime))[0] ?? 1);
        property("colorn", vector(given.colorn, 1));
        for (const k of ["size", "alpha", "rate"]) property(k, numbers(plain(given[k]))[0] ?? 1);
        for (let i = 0; i < 8; i++) {
            property(`controlpoint${i}`, vector(given[`controlpoint${i}`], 0));
            property(`controlpointangle${i}`, vector(given[`controlpointangle${i}`], 0));
        }
        return Object.freeze(out);
    }

    // ── Values of scene.json ───────────────────────────────────────────────
    // A value with a script or an animation is {"value": ...}; unbound
    // settings may be nested in each other.
    function plain(v) {
        while (v && typeof v === "object" && !Array.isArray(v) && "value" in v) v = v.value;
        return v;
    }
    const numbers = (v) => (typeof v === "string" ? v.trim().split(/\s+/).map(Number) : typeof v === "number" ? [v] : []);
    function vec3(v, fallback) {
        const n = numbers(plain(v));
        if (n.length === 0 || n.some(Number.isNaN)) return new Vec3(fallback);
        return n.length === 1 ? new Vec3(n[0]) : new Vec3(n[0], n[1], n[2] ?? new Vec3(fallback).z);
    }
    // A shader value keeps its own number of parts.
    function shaderValue(v) {
        v = plain(v);
        if (typeof v !== "string") return typeof v === "boolean" ? +v : v;
        const n = numbers(v);
        if (n.some(Number.isNaN)) return v;
        return n.length === 1 ? n[0] : n.length === 2 ? new Vec2(...n) : n.length === 3 ? new Vec3(...n) : new Vec4(...n);
    }

    // ── Matrices, stored column by column ──────────────────────────────────
    // `Mat3` is a 2D transform and `Mat4` a 3D one; angles are in degrees.
    function matrix(n) {
        const last = n - 1, solid = n === 4;
        const Move = solid ? Vec3 : Vec2, Full = solid ? Vec4 : Vec3;
        const parts = (v, z) => (typeof v === "number" ? Array(last).fill(v) : solid ? [v.x, v.y, v.z ?? z] : [v.x, v.y]);
        const at = (f) => new M(Array.from({ length: n * n }, (_, i) => f(Math.floor(i / n), i % n)));
        const det = (rows) => (rows.length === 1 ? rows[0][0] : rows[0].reduce((sum, x, c) =>
            sum + (c % 2 ? -x : x) * det(rows.slice(1).map((r) => r.filter((_, k) => k !== c))), 0));
        class M {
            constructor(v) {
                const list = v instanceof M ? v.m : typeof v === "string" ? numbers(v) : v;
                this.m = Array.isArray(list) && list.length === n * n ? list.map(Number)
                    : Array.from({ length: n * n }, (_, i) => +(i % (n + 1) === 0));
            }
            static identity() { return new M(); }
            static fromTranslation(v) { return new M().translation(v); }
            static fromScale(v) { const s = parts(v, 1); return at((c, r) => (c !== r ? 0 : c < last ? s[c] : 1)); }
            column(c) { return new Vec3(this.m[c * n], this.m[c * n + 1], this.m[c * n + 2]); }
            right() { return this.column(0); }
            up() { return this.column(1); }
            forward() { return this.column(2); }
            translation(v) {
                if (v === undefined) return new Move(...this.m.slice(last * n, last * n + last));
                if (v instanceof Vec2 || (solid && v instanceof Vec3)) parts(v, 0).forEach((x, i) => { this.m[last * n + i] = x; });
                return this;
            }
            add(o) { return new M(this.m.map((x, i) => x + o.m[i])); }
            subtract(o) { return new M(this.m.map((x, i) => x - o.m[i])); }
            multiply(o) {
                const row = (r, column) => column.reduce((sum, x, k) => sum + this.m[k * n + r] * x, 0);
                if (typeof o === "number") return new M(this.m.map((x) => x * o));
                if (o instanceof M) return at((c, r) => row(r, o.m.slice(c * n, c * n + n)));
                if (o instanceof Full) return new Full(...o.toArray().map((_, r) => row(r, o.toArray())));
                return undefined;
            }
            translate(v) { return this.multiply(M.fromTranslation(v)); }
            rotate(...a) { return this.multiply(M.fromRotation(...a)); }
            scale(v) { return this.multiply(M.fromScale(v)); }
            transformPoint(v) { return new Move(...this.multiply(new Full(...parts(v, 0), 1)).toArray().slice(0, last)); }
            transformDirection(v) { return new Move(...this.multiply(new Full(...parts(v, 0), 0)).toArray().slice(0, last)); }
            transpose() { return at((c, r) => this.m[r * n + c]); }
            rows() { return Array.from({ length: n }, (_, r) => Array.from({ length: n }, (_, c) => this.m[c * n + r])); }
            determinant() { return det(this.rows()); }
            inverse() {
                const rows = this.rows(), d = det(rows);
                const without = (r, c) => rows.filter((_, i) => i !== r).map((x) => x.filter((_, i) => i !== c));
                return at((c, r) => ((r + c) % 2 ? -1 : 1) * det(without(c, r)) / d);
            }
            // The lengths of the axes; a mirrored matrix has the first one negative.
            sizes() {
                const s = Array.from({ length: last }, (_, c) => Math.hypot(...this.m.slice(c * n, c * n + last)));
                if (this.determinant() < 0) s[0] = -s[0];
                return s;
            }
            // Its turn alone, without the scale and the place.
            turn() {
                const s = this.sizes();
                return at((c, r) => (c < last && r < last ? this.m[c * n + r] / (s[c] || 1) : +(c === r)));
            }
            copy() { return new M(this); }
            equals(o) { return o instanceof M && this.m.every((x, i) => Math.abs(x - o.m[i]) < 1e-5); }
            toString() { return this.m.join(" "); }
        }
        return M;
    }
    const Mat3 = matrix(3), Mat4 = matrix(4);
    Mat3.fromRotation = (angle) => {
        const c = Math.cos(angle / DEG), s = Math.sin(angle / DEG);
        return new Mat3([c, s, 0, -s, c, 0, 0, 0, 1]);
    };
    Mat3.fromBasis = (x, y) => new Mat3([x.x, x.y, 0, y.x, y.y, 0, 0, 0, 1]);
    Mat3.fromMat4 = (o) => new Mat3([0, 1, 2, 4, 5, 6, 8, 9, 10].map((i) => o.m[i]));
    Mat3.compose = (t, r, s) => Mat3.fromTranslation(t).rotate(r).scale(s);
    // Made for textures: a quarter turn more than the angle of the x axis.
    Mat3.prototype.angle = function () {
        const a = Math.atan2(this.m[1], this.m[0]) * DEG + 90;
        return a > 180 ? a - 360 : a;
    };
    Mat3.prototype.decompose = function () {
        const t = this.turn().m;
        return { translation: this.translation(), rotation: Math.atan2(t[1], t[0]) * DEG, scale: new Vec2(...this.sizes()) };
    };
    Mat4.fromRotation = (angle, axis) => {
        const { x, y, z } = new Vec3(axis).normalize();
        const c = Math.cos(angle / DEG), s = Math.sin(angle / DEG), t = 1 - c;
        return new Mat4([t * x * x + c, t * x * y + s * z, t * x * z - s * y, 0, t * x * y - s * z, t * y * y + c, t * y * z + s * x, 0,
            t * x * z + s * y, t * y * z - s * x, t * z * z + c, 0, 0, 0, 0, 1]);
    };
    // Around x first, then y, then z, as layers turn.
    Mat4.fromEuler = (x, y, z) => {
        if (typeof x === "object") ({ x, y, z } = x);
        return Mat4.fromRotation(z, new Vec3(0, 0, 1)).rotate(y, new Vec3(0, 1, 0)).rotate(x, new Vec3(1, 0, 0));
    };
    Mat4.fromBasis = (x, y, z) => new Mat4([...x.toArray(), 0, ...y.toArray(), 0, ...z.toArray(), 0, 0, 0, 0, 1]);
    Mat4.compose = (t, r, s) => Mat4.fromTranslation(t).multiply(Mat4.fromEuler(r)).scale(s);
    Mat4.lookAt = (eye, center, up) => {
        const back = eye.subtract(center).normalize(), side = up.cross(back).normalize();
        return Mat4.fromBasis(side, back.cross(side), back).transpose().translate(eye.negate());
    };
    Mat4.prototype.extractEuler = function () {
        const m = this.m, y = Math.asin(Math.max(-1, Math.min(1, -m[2] / Math.hypot(m[0], m[1], m[2]))));
        // Looking straight along an axis, x and z turn the same way: x takes it all.
        const [x, z] = Math.cos(y) < 1e-6 ? [Math.atan2(-m[9], m[5]), 0] : [Math.atan2(m[6], m[10]), Math.atan2(m[1], m[0])];
        return new Vec3(x, y, z).multiply(DEG);
    };
    Mat4.prototype.normalMatrix = function () { return Mat3.fromMat4(this).inverse().transpose(); };
    Mat4.prototype.decompose = function () {
        return { translation: this.translation(), rotation: this.turn().extractEuler(), scale: new Vec3(...this.sizes()) };
    };

    const copyOf = (v) => (v && typeof v === "object" && v.copy ? v.copy() : v);
    const flat = (v) => (typeof v === "number" ? [v] : typeof v === "boolean" ? [+v] : v && v.toArray ? v.toArray() : null);
    const finite = (list) => !!list && list.length > 0 && list.every(Number.isFinite);

    // ── Property animations (`{"animation": {"c0": [...]}}`) ───────────────
    const animations = [];
    // The clocks of animations that several values share (`globalanimations` of the scene), by their ids.
    const sharedClocks = new Map();
    class Clock {
        constructor(o) {
            this.fps = +o.fps || 30;
            this.frameCount = +o.length || 1;
            this.duration = this.frameCount / this.fps;
            this.mode = o.mode || "loop";
            this.wraps = o.wraploop === true && (this.mode === "loop" || this.daily);
            this.name = o.name || "";
            this.rate = Number.isFinite(+(o.rate ?? 1)) ? +(o.rate ?? 1) : 1;
            this.time = 0;
            this.playing = !o.startpaused;
            this.users = []; // the animations that go by it
            this.shared = false; // it is one of `sharedClocks`
            this.fresh = true; // nothing of it has been played yet
            this.sought = false; // a script has put it at another frame since the last step
            this.last = [0, 0, false]; // the frames of the last step, and whether its first one counts
        }
        // Its frames are spread over the 24 hours of the day.
        get daily() { return this.mode === "timeofday"; }
        // The frame that is shown, whatever way it got there.
        get frame() {
            const all = this.duration;
            let t = this.time;
            // The speed may be below zero, so the time may be too.
            if (this.mode === "mirror") {
                t = ((t % (2 * all)) + 2 * all) % (2 * all);
                if (t > all) t = 2 * all - t;
            } else if (this.mode !== "single") {
                t = ((t % all) + all) % all;
            }
            return t * this.fps;
        }
        play() { this.playing = true; }
        pause() { this.playing = this.daily; }
        stop() {
            if (this.daily) return;
            this.playing = false;
            this.time = 0;
            this.fresh = true;
            this.sought = true;
            this.show();
        }
        seek(f) {
            if (this.daily || !Number.isFinite(+f)) return;
            this.time = f / this.fps;
            this.fresh = false;
            this.sought = true;
            this.show();
        }
        show() { this.users.forEach((a) => a.show()); }
        // Whether it went on.
        step(dt) {
            const before = this.time * this.fps, first = this.fresh;
            if (!this.playing && !this.daily) {
                this.last = [before, before, false];
                return false;
            }
            this.fresh = false;
            if (this.daily) {
                this.time = engine.timeOfDay * this.duration;
                const now = this.time * this.fps;
                // After midnight the day begins again.
                this.last = [first ? now : before, now < before && !first ? now + this.frameCount : now, false];
                return true;
            }
            this.time += dt * this.rate;
            if (this.mode === "single" && (this.time >= this.duration || this.time < 0)) {
                this.time = this.time < 0 ? 0 : this.duration;
                this.playing = false;
            }
            this.last = [before, this.time * this.fps, first];
            return true;
        }
        passed(events) { return passed(events, ...this.last, this.frameCount, this.mode); }
    }
    // The events on the way between two frames, in their order. `first`: the one it starts from counts too.
    function passed(events, from, to, first, all, mode) {
        if (!events.length || (from === to && !first)) return [];
        const round = mode === "single" ? 0 : mode === "mirror" ? 2 * all : all, back = to < from, out = [];
        let [lo, hi] = back ? [to, from] : [from, to];
        if (round) lo = Math.max(lo, hi - round);
        for (const e of events) {
            // There and back again it comes by twice, but once at the ends.
            const again = mode === "mirror" && e.frame > 0 && e.frame < all;
            for (const place of again ? [e.frame, 2 * all - e.frame] : [e.frame]) {
                for (let n = round ? Math.floor((lo - place) / round) : 0; place + n * round <= hi; n++) {
                    const at = place + n * round;
                    if (back ? at >= lo && at < hi : (at > lo && (n >= 0 || at > 0)) || (first && n >= 0 && at === lo)) out.push([at, e]);
                    if (!round) break;
                }
            }
        }
        return out.sort((a, b) => (back ? b[0] - a[0] : a[0] - b[0])).map(([, e]) => ({ name: e.name, frame: e.frame }));
    }
    const eventsOf = (o) => (Array.isArray(o && o.events) ? o.events : []).filter((e) => e && Number.isFinite(+e.frame))
        .map((e) => ({ name: String(e.name ?? ""), frame: +e.frame }));
    // The shared clock of an animation or a camera path, if it goes by one that the scene has.
    const sharedClock = (def) => (def && plain(def.scope) === "global" ? sharedClocks.get(String(plain(def.globalanimation))) : undefined);
    class Animation {
        // `base`: what the keys of a `relative` animation are counted from. `layer`: whose scripts hear its events.
        // `property`: the name of the value it is on. `owner`: what has that value: the layer, a material or the scene.
        constructor(def, apply, base, layer, property, owner) {
            const shared = sharedClock(def), clock = shared || new Clock(def.options || {});
            Object.defineProperties(this, {
                _clock: { value: clock, writable: true }, _layer: { value: layer }, _property: { value: property }, _events: { value: eventsOf(def.options) },
                _owner: { value: owner }, _options: { value: def.options || {} }, _links: { value: !shared, writable: true }, _leader: { value: null, writable: true },
                _tracks: { value: ["c0", "c1", "c2", "c3"].map((k) => def[k]).filter(Array.isArray) },
                _apply: { value: def.relative === true ? (v) => apply(v.map((x, i) => x + (base[i] || 0))) : apply },
            });
            clock.users.push(this);
        }
        get fps() { return this._clock.fps; }
        get frameCount() { return this._clock.frameCount; }
        get duration() { return this._clock.duration; }
        // One that goes along with another keeps its own name.
        get name() { return this._leader ? this._options.name || "" : this._clock.name; }
        get rate() { return this._clock.rate; }
        // Shared ones keep the speed the scene gives them.
        set rate(v) { if (!this._clock.shared && Number.isFinite(+v)) this._clock.rate = +v; }
        play() { this._clock.play(); }
        pause() { this._clock.pause(); }
        stop() { this._clock.stop(); }
        isPlaying() { return this._clock.playing || this._clock.daily; }
        getFrame() { return this._clock.frame; }
        setFrame(f) { this._clock.seek(f); }
        show() {
            const { frame, wraps, frameCount } = this._clock;
            this._apply(this._tracks.map((c) => keyed(c, frame, wraps && frameCount)));
        }
        // Goes by the clock of another one from now on.
        _follow(leader) {
            this._links = false;
            this._leader = leader;
            this._clock.users.splice(this._clock.users.indexOf(this), 1);
            // Those that already go along with this one come too.
            for (const a of [this, ...this._clock.users]) {
                a._clock = leader._clock;
                leader._clock.users.push(a);
            }
        }
    }
    // Animations are linked by the names of their values: `options.parent` is the one whose clock counts, and it lists
    // the others in `options.children`. With an `id` the value may be on another layer. What is not found goes by itself.
    function leaderOf(a) {
        const parent = a._options.parent;
        const own = (id) => id === undefined || id === null || id === "";
        const among = (id) => {
            const layer = own(id) ? a._layer : byId.get(parseInt(id, 10));
            return own(id) || layer ? animations.filter((b) => b !== a && b._layer === layer) : [];
        };
        // The same name may be on several effects.
        const nearest = (list, fits) => {
            const all = list.filter(fits);
            return all.find((b) => b._owner === a._owner) ?? all.find((b) => b._owner === b._layer) ?? all[0];
        };
        if (parent && typeof parent === "object") {
            const list = among(parent.id), named = nearest(list, (b) => b._property === String(parent.key));
            // How the points of a path are named is not known, but all of them follow one.
            return named ?? (a._options.pathanimation === true ? list.find((b) => b._options.pathanimation === true && !b._options.parent) : undefined);
        }
        const meant = (c) => c && String(c.key) === a._property && (own(c.id) || (a._layer && parseInt(c.id, 10) === a._layer.id));
        const lists = (b) => Array.isArray(b._options.children) && b._options.children.some(meant);
        return animations.find((b) => b !== a && b._layer === a._layer && b._owner === a._owner && lists(b));
    }
    function linkAnimations() {
        for (const a of animations) {
            const leader = a._links ? leaderOf(a) : undefined;
            // Two that name each other would go round in circles.
            if (leader && leader._clock !== a._clock) a._follow(leader);
        }
    }
    // By the name of the animation or of its value; on any layer, when none is given.
    function findAnimation(name, layer) {
        const among = layer ? animations.filter((a) => a._layer === layer) : animations;
        return among.find((a) => a.name !== "" && a.name === name) || among.find((a) => a._property === name) || null;
    }
    // `thisObject` of a script on an animated value: without a name it means that value's own animation.
    const ownAnimation = (animation, layer) => (name) => (name === undefined ? animation : findAnimation(name, layer));
    function stepAnimations(dt) {
        const went = new Map();
        for (const a of animations) if (!went.has(a._clock)) went.set(a._clock, a._clock.step(dt));
        sharedClocks.forEach((c) => { if (!went.has(c)) c.step(dt); });
        const told = [];
        for (const a of animations) {
            // A script that sets the frame of its own value and returns what it was given, returns what was before.
            if (!went.get(a._clock) && !a._clock.sought) continue;
            a.show();
            for (const e of a._clock.passed(a._events)) told.push([a._layer, e]);
        }
        went.forEach((_, c) => { c.sought = false; });
        for (const [layer, e] of told) tellAnimation(layer, e);
    }
    // Who hears of an event is a guess: every script of the layer the animation is on.
    function tellAnimation(layer, event) {
        for (const s of scripts.slice()) if (s.layer === layer && s.exports.animationEvent) give(s, "animationEvent", Object.assign(new AnimationEvent(), event));
    }
    class AnimationEvent {}
    Object.assign(AnimationEvent, { LIFECYCLE_ENTER: "enter", LIFECYCLE_EXIT: "exit" });
    // The value of a track at a frame. `round`: as many frames as there are when the last key leads back to the first one.
    function keyed(track, frame, round) {
        const first = track[0], last = track[track.length - 1];
        if (round && track.length > 1 && last.frame - first.frame < round) {
            if (frame >= last.frame) return bezier(last, { ...first, frame: first.frame + round }, frame);
            if (frame < first.frame) return bezier({ ...last, frame: last.frame - round }, first, frame);
        }
        let a = track[0];
        for (const b of track) {
            if (b.frame > frame) {
                if (b === a) return a.value;
                return bezier(a, b, frame);
            }
            a = b;
        }
        return a ? a.value : 0;
    }
    // Between two keys the curve is a Bézier one with the keys' handles.
    function bezier(a, b, frame) {
        const x0 = a.frame, x3 = b.frame, y0 = a.value, y3 = b.value;
        const front = a.front && a.front.enabled ? a.front : { x: 0, y: 0 };
        const back = b.back && b.back.enabled ? b.back : { x: 0, y: 0 };
        const x1 = Math.min(x0 + front.x, x3), y1 = y0 + front.y;
        const x2 = Math.max(x3 + back.x, x0), y2 = y3 + back.y;
        const curve = (p0, p1, p2, p3, t) => {
            const s = 1 - t;
            return s * s * s * p0 + 3 * s * s * t * p1 + 3 * s * t * t * p2 + t * t * t * p3;
        };
        let lo = 0, hi = 1;
        for (let i = 0; i < 20; i++) {
            const mid = (lo + hi) / 2;
            if (curve(x0, x1, x2, x3, mid) < frame) lo = mid;
            else hi = mid;
        }
        return curve(y0, y1, y2, y3, (lo + hi) / 2);
    }

    // ── Videos that layers show ────────────────────────────────────────────
    // The renderer plays them by the same clock, and is told only of changes.
    const films = new Map();
    // Copies of layers with a video, and the layers they were made from.
    const shown = new Map();
    class Film {
        constructor(id, duration) {
            const now = { at: 0, rate: 1, loop: true, playing: true, ended: [] };
            Object.defineProperties(this, { _id: { value: id }, _now: { value: now }, duration: { value: duration, enumerable: true } });
        }
        _tell(to) { emit("film", this._id, to ?? null, this._now.rate, this._now.playing, this._now.loop); }
        get rate() { return this._now.rate; }
        set rate(v) { if (Number.isFinite(+v) && +v !== this._now.rate) { this._now.rate = Math.max(0, +v); this._tell(); } }
        get loop() { return this._now.loop; }
        set loop(v) { if (!!v !== this._now.loop) { this._now.loop = !!v; this._tell(); } }
        play() {
            const now = this._now, over = now.at >= this.duration;
            if (now.playing) return;
            if (over) now.at = 0;
            now.playing = true;
            this._tell(over ? 0 : undefined);
        }
        pause() { if (this._now.playing) { this._now.playing = false; this._tell(); } }
        stop() { this._now.playing = false; this._now.at = 0; this._tell(0); }
        isPlaying() { return this._now.playing; }
        getCurrentTime() { return this._now.at; }
        setCurrentTime(t) {
            if (!Number.isFinite(+t)) return;
            this._now.at = Math.max(0, Math.min(this.duration, +t));
            this._tell(this._now.at);
        }
        addEndedCallback(f) { if (typeof f === "function") this._now.ended.push(f); }
        _step(dt) {
            const now = this._now;
            if (!now.playing) return;
            now.at += dt * now.rate;
            if (now.at < this.duration) return;
            if (now.loop) now.at %= this.duration;
            else [now.at, now.playing] = [this.duration, false];
            for (const f of now.ended.slice()) {
                try { f(); } catch (e) { emit("log", `end of a video: ${e}`); }
            }
        }
    }

    // ── GIFs and sprite sheets that layers show ────────────────────────────
    // Every layer follows the clock of the scene until its script sets one of its own.
    // The renderer is told which picture to show only when that changes.
    const gifs = new Map();
    class Gif {
        constructor(id, ends) {
            const now = { own: false, at: 0, rate: 1, playing: true, told: null };
            Object.defineProperties(this, {
                _id: { value: id }, _ends: { value: ends }, _now: { value: now },
                frameCount: { value: ends.length, enumerable: true }, duration: { value: ends[ends.length - 1], enumerable: true },
            });
        }
        _leave() { if (!this._now.own) [this._now.at, this._now.own] = [engine.runtime % this.duration, true]; }
        get rate() { return this._now.rate; }
        set rate(v) { if (Number.isFinite(+v) && +v !== this._now.rate) { this._leave(); this._now.rate = +v; } }
        play() { this._now.playing = true; }
        pause() { this._leave(); this._now.playing = false; }
        stop() { this.pause(); this._now.at = 0; }
        isPlaying() { return this._now.playing; }
        getFrame() {
            const at = this._now.own ? this._now.at : engine.runtime % this.duration;
            return Math.max(0, this._ends.findIndex((end) => at < end));
        }
        setFrame(frame) {
            if (!Number.isFinite(+frame)) return;
            this._leave();
            const n = Math.max(0, Math.min(this.frameCount - 1, Math.floor(+frame)));
            this._now.at = n ? this._ends[n - 1] : 0;
        }
        join() { Object.assign(this._now, { own: false, rate: 1, playing: true }); }
        _step(dt) {
            const now = this._now, all = this.duration;
            if (now.own && now.playing) now.at = (((now.at + dt * now.rate) % all) + all) % all;
        }
        _tell() {
            const frame = this._now.own ? this.getFrame() : null;
            if (frame !== this._now.told) emit("gif", this._id, this._now.told = frame);
        }
    }

    // ── Bones of pictures and models ───────────────────────────────────────
    // An animation layer keeps its own time and tells it as one line through the clock of the
    // scene, so the renderer hears of it only when a script changes something.
    class AnimationLayer {
        constructor(puppet, animation, o, once) {
            const value = (k, or) => plain(o[k]) ?? or;
            this.name = value("name", animation.name);
            this.rate = +value("rate", 1);
            this.blend = +value("blend", 1);
            this.visible = value("visible", true) !== false;
            Object.defineProperties(this, {
                _animation: { value: animation }, _additive: { value: value("additive", false) === true }, _once: { value: once },
                _object: { value: o }, _layer: { value: puppet.layer },
                _fade: { value: [value("blendin", false), value("blendout", false)].map((on) => (on === true ? +value("blendtime", 0.5) : 0)) },
                _now: { value: { at: 0, playing: true, end: null, fresh: true, ended: [] } },
                fps: { value: animation.fps, enumerable: true }, frameCount: { value: animation.frames, enumerable: true },
                duration: { value: animation.frames / animation.fps, enumerable: true },
            });
        }
        get _ends() { return this._once || this._animation.mode === "single"; }
        addEndedCallback(f) { if (typeof f === "function") this._now.ended.push(f); }
        play() {
            if (this._ends && this._now.at >= this.duration) this._now.at = 0;
            this._now.playing = true;
        }
        pause() { this._now.playing = false; }
        stop() { this._now.playing = false; this._now.at = 0; this._now.fresh = true; }
        isPlaying() { return this._now.playing; }
        getFrame() {
            const all = this.frameCount, at = Math.round(this._now.at * this.fps * 1e6) / 1e6;
            if (this._ends) return Math.max(0, Math.min(all, at));
            if (this._animation.mode !== "mirror") return ((at % all) + all) % all;
            const there = ((at % (2 * all)) + 2 * all) % (2 * all);
            return Math.min(there, 2 * all - there);
        }
        setFrame(frame) { if (Number.isFinite(+frame)) this._now.at = +frame / this.fps; }
        // One that moves a value of this, by its own name or that of the value.
        getAnimation(name) {
            const own = animations.filter((a) => a._owner === this);
            return own.find((a) => a.name !== "" && a.name === name) || own.find((a) => a._property === name) || null;
        }
        // Only animations that blend parameters or state machines mix have these.
        setBlendParameter() { return false; }
        resetBlendParameter() { return false; }
        resetBlendParameters() { return false; }
        requestTarget() { return false; }
        getTarget() { return ""; }
        getState() { return ""; }
        _step(dt) {
            const now = this._now, before = now.at, first = now.fresh;
            if (!now.playing) return [];
            now.fresh = false;
            now.at += dt * this.rate;
            let ended = false;
            if (this._ends && now.at >= this.duration) [now.at, now.playing, ended] = [this.duration, false, true];
            // One that goes round ends each time it comes to an end of its frames, whichever way it goes.
            else if (!this._ends) ended = Math.floor(now.at / this.duration) !== Math.floor(before / this.duration);
            const told = passed(this._animation.events || [], before * this.fps, now.at * this.fps, first, this.frameCount, this._ends ? "single" : this._animation.mode);
            for (const f of ended ? now.ended.slice() : []) {
                try { f(); } catch (e) { emit("log", `end of an animation: ${e}`); }
            }
            return told;
        }
        _said() {
            const now = this._now, [into, out] = this._fade;
            let blend = this.blend;
            if (into > 0) blend *= Math.max(0, Math.min(1, now.at / into));
            if (out > 0 && this._ends) blend *= Math.max(0, Math.min(1, (this.duration - now.at) / out));
            const rate = now.playing ? this.rate : 0;
            // Rounded, or the same line would look new in every picture.
            const from = Math.round((now.at - engine.runtime * rate) * 1e4) / 1e4;
            return { animation: this._animation.id, additive: this._additive, visible: this.visible, blend, rate, from };
        }
    }
    const puppets = new Map();
    class Puppet {
        constructor(layer, facts) {
            this.id = layer.id;
            this.layer = layer;
            this.bones = facts.bones;
            // The places on them that other layers may be fixed to: name, bone, matrix.
            this.hooks = (facts.hooks || []).map(([name, bone, at]) => [name, bone, new Mat4(at)]);
            this.animations = facts.animations;
            this.pose = facts.bones.map((b) => new Mat4(b[2]));
            this.forced = new Map();
            // Blend shapes: their names, the weights animations give them and those of scripts.
            this.shapes = facts.shapes || [];
            this.weights = this.shapes.map(() => 0);
            this.weighed = new Map();
            this.told = null;
            this.plays = (layer._object.animationlayers || []).map((o) => {
                const animation = this.animation(plain(o.animation));
                return animation && new AnimationLayer(this, animation, o, false);
            }).filter(Boolean);
            this.told = this.said();
        }
        animation(which) { return this.animations.find((a) => a.name === which) ?? this.animations.find((a) => a.id === +which); }
        bone(which) {
            const n = typeof which === "string" ? this.bones.findIndex((b) => b[0] === which) : which;
            return Number.isInteger(n) && n >= 0 && n < this.bones.length ? n : -1;
        }
        own(n) { return this.forced.get(n) ?? this.pose[n]; }
        inPicture(n) { return n < 0 ? new Mat4() : this.inPicture(this.bones[n][1]).multiply(this.own(n)); }
        force(n, m) { if (n >= 0 && m instanceof Mat4 && m.m.every(Number.isFinite)) this.forced.set(n, m.copy()); }
        hook(which) {
            const n = typeof which === "string" ? this.hooks.findIndex((h) => h[0] === which) : which;
            return Number.isInteger(n) && n >= 0 && n < this.hooks.length ? n : -1;
        }
        // Where such a place is, seen from the layer.
        hooked(n) {
            const [, bone, at] = this.hooks[n], size = this.layer._size, al = this.layer._p.alignment;
            const m = this.inPicture(bone).multiply(at);
            if (this.layer._object.model || al === "center") return m;
            const x = al.includes("left") ? size.x / 2 : al.includes("right") ? -size.x / 2 : 0;
            const y = al.includes("top") ? -size.y / 2 : al.includes("bottom") ? size.y / 2 : 0;
            return Mat4.fromTranslation(new Vec3(x, y, 0)).multiply(m);
        }
        play(which) {
            if (which instanceof AnimationLayer) return this.plays.includes(which) ? which : undefined;
            return typeof which === "number" ? this.plays[which] : this.plays.find((p) => p.name === which);
        }
        add(which, config, once) {
            const o = { ...(which && typeof which === "object" ? which : { animation: which }), ...config };
            const animation = this.animation(o.animation);
            if (!animation) return null;
            const made = new AnimationLayer(this, animation, o, once);
            // Behind the opaque layers and in front of the first one that only adds.
            const first = plain(o.autosort) === true ? this.plays.findIndex((p) => p._additive) : -1;
            this.plays.splice(first < 0 ? this.plays.length : first, 0, made);
            return made;
        }
        shape(which) {
            const n = typeof which === "string" ? this.shapes.indexOf(which) : which;
            return Number.isInteger(n) && n >= 0 && n < this.shapes.length ? n : -1;
        }
        step(dt, pose, weights) {
            if (pose) this.pose = pose.map((m) => new Mat4(m));
            if (weights) this.weights = weights;
            const told = this.plays.flatMap((p) => p._step(dt));
            this.plays = this.plays.filter((p) => !p._once || p._now.playing);
            return told.map((e) => [this.layer, e]);
        }
        said() { return JSON.stringify(this.plays.map((p) => p._said())); }
        tell() {
            const said = this.said();
            if (said !== this.told) emit("bones", this.id, "plays", JSON.parse(this.told = said));
            if (this.forced.size || this.held) emit("bones", this.id, "force", [...this.forced].map(([n, m]) => [n, m.m]));
            this.held = this.forced.size > 0;
            this.forced = new Map();
            if (this.weighed.size || this.pressed) emit("bones", this.id, "weigh", [...this.weighed]);
            this.pressed = this.weighed.size > 0;
            this.weighed = new Map();
        }
    }
    function puppetOf(layer) {
        const facts = (host.puppets || {})[layer._object.image ?? layer._object.model];
        if (!puppets.has(layer.id) && facts && byId.get(layer.id) === layer) puppets.set(layer.id, new Puppet(layer, facts));
        return puppets.get(layer.id);
    }

    // ── Layers ─────────────────────────────────────────────────────────────
    let layers = [];
    const byId = new Map();
    let nextId = 1;

    // Properties of a layer: how they are read from the scene and told to the
    // renderer. Reading one gives a copy, as in Wallpaper Engine: only
    // assigning changes the layer.
    const VECTORS = { origin: "0 0 0", scale: "1 1 1", angles: "0 0 0", color: "1 1 1" };
    const PROPERTIES = {
        visible: (v) => (typeof v === "boolean" ? v : undefined),
        alpha: (v) => (Number.isFinite(v) ? +v : undefined),
        brightness: (v) => (Number.isFinite(v) ? +v : undefined),
        pointsize: (v) => (Number.isFinite(v) ? +v : undefined),
        colorBlendMode: (v) => (Number.isFinite(+v) ? +v : undefined),
        text: (v) => (v === undefined || v === null ? undefined : String(v)),
        font: (v) => (v && v.file ? v.file : typeof v === "string" ? v : undefined),
        alignment: (v) => (typeof v === "string" ? v : undefined),
        horizontalalign: (v) => (typeof v === "string" ? v : undefined),
        verticalalign: (v) => (typeof v === "string" ? v : undefined),
        volume: (v) => (Number.isFinite(v) ? +v : undefined),
        // How a sound of a 3D scene fades with the distance.
        attenuation: (v) => (Number.isFinite(v) && v >= 0 ? +v : undefined),
        mindistance: (v) => (Number.isFinite(v) && v >= 0 ? +v : undefined),
        solid: (v) => (typeof v === "boolean" ? v : undefined),
        sortorder: (v) => (Number.isFinite(v) ? +v : undefined),
        // Curves it follows or lies along.
        pathfollow: (v) => (typeof v === "boolean" ? v : undefined),
        pathalign: (v) => (typeof v === "boolean" ? v : undefined),
        pathprogress: (v) => (Number.isFinite(v) ? +v : undefined),
        pathdeform: (v) => (typeof v === "boolean" ? v : undefined),
        ...Object.fromEntries(["mode", "orientation", "progress", "width", "length", "feather"]
            .map((k) => [`pathdeform${k}`, (v) => (Number.isFinite(v) ? +v : undefined)])),
    };
    const DEFAULTS = { pathfollow: false, pathalign: false, pathprogress: 0, pathdeform: false, pathdeformmode: 0, pathdeformorientation: 0,
        pathdeformprogress: 0, pathdeformwidth: 0, pathdeformlength: 0, pathdeformfeather: 0,
        visible: true, alpha: 1, brightness: 1, pointsize: 32, colorBlendMode: 0, text: "", font: "",
        alignment: "center", horizontalalign: "center", verticalalign: "center", volume: 1, attenuation: 1, mindistance: 1, solid: true, sortorder: 0 };

    // What only texts have. The usual values are those of `text::Looks`.
    const flag = (v) => (typeof v === "boolean" ? v : undefined);
    const amount = (v) => (Number.isFinite(v) ? +v : undefined);
    const TEXT_VECTORS = { spacing: "0 0 0", padding: "0 0 0", outlinecolor: "0 0 0", dropshadowcolor: "0 0 0", dropshadowoffset: "2 2 0",
        backgroundcolor: "0 0 0" };
    const TEXT_PROPERTIES = { msdf: flag, outline: flag, blur: flag, dropshadow: flag, opaquebackground: flag, blockalign: flag,
        limitwidth: flag, limitrows: flag, limituseellipsis: flag, outlinethickness: amount, blursize: amount, dropshadowsize: amount,
        dropshadowopacity: amount, backgroundbrightness: amount, maxwidth: amount, maxrows: amount };
    const TEXT_DEFAULTS = { msdf: true, outline: false, blur: false, dropshadow: false, opaquebackground: false, blockalign: false,
        limitwidth: false, limitrows: false, limituseellipsis: false, outlinethickness: 2, blursize: 2, dropshadowsize: 2,
        dropshadowopacity: 1, backgroundbrightness: 1, maxwidth: 0, maxrows: 1 };

    class Layer {
        constructor(object) {
            const p = {};
            for (const k in VECTORS) p[k] = vec3(object[k], VECTORS[k]);
            p.angles = p.angles.multiply(DEG);
            for (const k in PROPERTIES) {
                const v = PROPERTIES[k](plain(object[k]));
                p[k] = v === undefined ? DEFAULTS[k] : v;
            }
            const size = numbers(plain(object.size));
            // Scripts put properties of their own on layers; ours stay out of sight.
            Object.defineProperties(this, {
                _p: { value: p },
                _object: { value: object },
                _effects: { value: (object.effects || []).map((e, i) => new Effect(this, e, i)) },
                _size: { value: size.length >= 2 ? new Vec2(size[0], size[1]) : new Vec2(0, 0), writable: true },
                _parent: { value: object.parent ?? null, writable: true },
                // The place on a bone of the parent that it is fixed to.
                _hook: { value: plain(object.attachment) ?? "", writable: true },
                _handlers: { value: [] },
                _playing: { value: !object.startsilent, writable: true },
                id: { value: object.id },
            });
        }
        get name() { return this._object.name || ""; }
        get size() { return this._size.copy(); }
        get parallaxDepth() { const n = numbers(plain(this._object.parallaxDepth)); return new Vec2(n[0] || 0, n[1] || 0); }
        set parallaxDepth(v) {
            const to = typeof v === "number" ? [v, v] : typeof v === "string" ? numbers(v) : [v?.x, v?.y], now = this.parallaxDepth;
            if (to.length < 2 || !to.slice(0, 2).every(Number.isFinite) || (to[0] === now.x && to[1] === now.y)) return;
            this._object.parallaxDepth = `${to[0]} ${to[1]}`;
            emit("layer", this.id, "parallaxDepth", to.slice(0, 2));
        }
        getParent() { return this._parent === null ? undefined : byId.get(this._parent); }
        getChildren() { return layers.filter((l) => l._parent === this.id); }
        // `setParent(layer, stay)` or `setParent(layer, attachment, stay)`.
        setParent(to, ...how) {
            const hook = typeof how[0] === "string" || typeof how[0] === "number" ? how.shift() : "", stay = how[0];
            const before = this.getTransformMatrix();
            const parent = typeof to === "object" && to ? to : to === undefined || to === null ? null : scene.getLayer(to);
            this._parent = parent ? parent.id : null;
            if (hook !== this._hook) emit("layer", this.id, "attachment", (this._hook = parent ? hook : ""));
            emit("layer", this.id, "parent", this._parent);
            if (!stay) return;
            if (this._hook !== "") {
                // It comes to the bone instead.
                [this.origin, this.angles] = [new Vec3(0, 0, 0), new Vec3(0, 0, 0)];
                return;
            }
            const { translation, rotation, scale } = this._over().inverse().multiply(before).decompose();
            [this.origin, this.angles, this.scale] = [translation, rotation, scale];
        }
        // What its own place is seen from: its parent, or the place on a bone of that.
        _over() {
            const parent = this.getParent();
            if (!parent) return new Mat4();
            const puppet = this._hook === "" ? undefined : puppetOf(parent), n = puppet ? puppet.hook(this._hook) : -1;
            return n < 0 ? parent.getTransformMatrix() : parent.getTransformMatrix().multiply(puppet.hooked(n));
        }
        // The places on its bones that other layers may be fixed to.
        getAttachmentIndex(name) { return puppetOf(this)?.hook(String(name)) ?? -1; }
        getAttachmentMatrix(which) {
            const puppet = puppetOf(this), n = puppet?.hook(which) ?? -1;
            return n < 0 ? this.getTransformMatrix() : this.getTransformMatrix().multiply(puppet.hooked(n));
        }
        getAttachmentOrigin(which) { return this.getAttachmentMatrix(which).translation(); }
        getAttachmentAngles(which) { return this.getAttachmentMatrix(which).decompose().rotation; }
        getEffect(which) {
            return typeof which === "number" ? this._effects[which] : this._effects.find((e) => e.name === which);
        }
        getEffectCount() { return this._effects.length; }
        play() { this._run("play", true); }
        stop() { this._run("stop", false); }
        pause() { this._run("pause", false); }
        _run(what, playing) {
            this._playing = playing;
            emit(this._object.particle ? "particles" : "sound", this.id, what);
        }
        isPlaying() { return this._playing; }
        // The GIF or sprite sheet this layer shows, if its picture is one.
        getTextureAnimation() { return gifs.get(this.id); }
        // The video this layer shows, if its picture is one.
        getVideoTexture() { return films.get(shown.get(this.id) ?? this.id); }
        // The animations that move its bones.
        getAnimation(name) { return findAnimation(name, this); }
        getAnimationLayerCount() { return puppetOf(this)?.plays.length ?? 0; }
        getAnimationLayer(which) { return puppetOf(this)?.play(which) ?? null; }
        createAnimationLayer(which, config) { return puppetOf(this)?.add(which, config, false) ?? null; }
        playSingleAnimation(which, config) { return puppetOf(this)?.add(which, config, true) ?? null; }
        destroyAnimationLayer(which) {
            const puppet = puppetOf(this), play = puppet?.play(which);
            if (play) puppet.plays = puppet.plays.filter((p) => p !== play);
            return !!play;
        }
        // Its bones, by name or number. What is set counts for one picture.
        getBoneCount() { return puppetOf(this)?.bones.length ?? 0; }
        getBoneIndex(name) { return puppetOf(this)?.bone(String(name)) ?? -1; }
        getBoneParentIndex(which) {
            const puppet = puppetOf(this), n = puppet?.bone(which) ?? -1;
            return n < 0 ? -1 : puppet.bones[n][1];
        }
        getLocalBoneTransform(which) {
            const puppet = puppetOf(this), n = puppet?.bone(which) ?? -1;
            return n < 0 ? new Mat4() : puppet.own(n).copy();
        }
        setLocalBoneTransform(which, m) { const puppet = puppetOf(this); puppet?.force(puppet.bone(which), m); }
        getBoneTransform(which) {
            const puppet = puppetOf(this), n = puppet?.bone(which) ?? -1;
            return n < 0 ? this.getTransformMatrix() : this.getTransformMatrix().multiply(puppet.inPicture(n));
        }
        setBoneTransform(which, m) {
            const puppet = puppetOf(this), n = puppet?.bone(which) ?? -1;
            if (n < 0 || !(m instanceof Mat4)) return;
            puppet.force(n, this.getTransformMatrix().multiply(puppet.inPicture(puppet.bones[n][1])).inverse().multiply(m));
        }
        getLocalBoneOrigin(which) { return this.getLocalBoneTransform(which).translation(); }
        setLocalBoneOrigin(which, v) { this.setLocalBoneTransform(which, this.getLocalBoneTransform(which).translation(new Vec3(v))); }
        // In radians, unlike the angles of layers.
        getLocalBoneAngles(which) { return this.getLocalBoneTransform(which).decompose().rotation.divide(DEG); }
        setLocalBoneAngles(which, v) {
            const { translation, scale } = this.getLocalBoneTransform(which).decompose();
            this.setLocalBoneTransform(which, Mat4.compose(translation, new Vec3(v).multiply(DEG), scale));
        }
        applyBonePhysicsImpulse(which, way, turn) {
            const n = which === undefined || which === null ? null : puppetOf(this)?.bone(which) ?? -1;
            const by = new Vec3(way), about = new Vec3(turn);
            if (n !== -1 && by.isFinite() && about.isFinite()) emit("bones", this.id, "push", n, by.toArray(), about.divide(DEG).toArray());
        }
        resetBonePhysicsSimulation(which) {
            const n = which === undefined || which === null ? null : puppetOf(this)?.bone(which) ?? -1;
            if (n !== -1) emit("bones", this.id, "still", n);
        }
        // Other shapes its points may go to, by name or number. What is set counts for one picture.
        getBlendShapeIndex(name) { return puppetOf(this)?.shape(String(name)) ?? -1; }
        getBlendShapeWeight(which) {
            const puppet = puppetOf(this), n = puppet?.shape(which) ?? -1;
            return n < 0 ? 0 : puppet.weighed.get(n) ?? puppet.weights[n];
        }
        setBlendShapeWeight(which, weight) {
            const puppet = puppetOf(this), n = puppet?.shape(which) ?? -1;
            if (n >= 0 && Number.isFinite(+weight)) puppet.weighed.set(n, +weight);
        }
        // What the scene may change of a particle system, while it runs.
        get instance() {
            if (!this._object.particle) return undefined;
            if (!instances.has(this.id)) instances.set(this.id, particleInstance(this.id, this._object.instanceoverride ?? {}));
            return instances.get(this.id);
        }
        // Whether the system runs or not, this many particles come out at once.
        emitParticles(count) {
            if (this._object.particle) emit("particles", this.id, "emit", Math.max(1, Math.floor(+count) || 1));
        }
        // Where the layer is in the scene, through its parents.
        getTransformMatrix() {
            const p = this._p, own = Mat4.compose(p.origin, p.angles, p.scale);
            return this._parent === null ? own : this._over().multiply(own);
        }
        // Around the layer's own axes, in radians, unlike `angles`.
        rotateObjectSpace(by) {
            this.angles = Mat4.fromEuler(this._p.angles).multiply(Mat4.fromEuler(new Vec3(by).multiply(DEG))).extractEuler();
        }
        // Turn the z axis of the layer to a point of the scene.
        lookAt(center, up) { this._face(center, up, false); }
        // The same, but it only turns around `up`.
        lookAtYaw(center, up) { this._face(center, up, true); }
        // The same two, at so many degrees a second at most.
        lookAtSmooth(center, speed, up) { this._face(center, up, false, speed ?? 360); }
        lookAtYawSmooth(center, speed, up) { this._face(center, up, true, speed ?? 360); }
        _face(center, up, level, speed) {
            const top = new Vec3(up ?? "0 1 0").normalize();
            let to = new Vec3(center).subtract(this.getTransformMatrix().translation());
            if (level) to = to.subtract(top.multiply(to.dot(top)));
            const side = top.cross(to);
            // No way to turn to its own place, or straight up.
            if (!(to.length() > 1e-6) || !(side.length() > 1e-6 * to.length())) return;
            const front = to.normalize(), x = side.normalize();
            let turn = Mat4.fromBasis(x, front.cross(x), front);
            if (speed !== undefined) turn = turnTowards(this.getTransformMatrix().turn(), turn, Math.max(0, +speed || 0) * engine.frametime);
            this.angles = (this._parent === null ? turn : this._over().turn().transpose().multiply(turn)).extractEuler();
        }
    }
    // From one turn to another, by so many degrees at most.
    function turnTowards(from, to, most) {
        const by = to.multiply(from.transpose()), m = by.m;
        const angle = Math.acos(Math.max(-1, Math.min(1, (m[0] + m[5] + m[10] - 1) / 2))) * DEG;
        if (angle <= most) return to;
        let axis = new Vec3(m[6] - m[9], m[8] - m[2], m[1] - m[4]);
        // Half a turn has no such axis: any at a right angle to the front will do.
        if (axis.length() < 1e-6) axis = from.up();
        return Mat4.fromRotation(most, axis).multiply(from);
    }
    const defineVectors = (type, names) => {
        for (const k in names) Object.defineProperty(type.prototype, k, {
            get() { return this._p[k].copy(); },
            set(v) {
                const now = this._p[k];
                const to = typeof v === "number" ? new Vec3(v) : new Vec3(v && typeof v === "object" ? { x: v.x, y: v.y, z: v.z ?? now.z } : v);
                if (v === undefined || v === null || !to.isFinite() || to.equals(now)) return;
                this._p[k] = to;
                emit("layer", this.id, k, (k === "angles" ? to.divide(DEG) : to).toArray());
            },
        });
    };
    const defineProperties = (type, names) => {
        for (const k in names) Object.defineProperty(type.prototype, k, {
            get() { return this._p[k]; },
            set(v) {
                const to = names[k](v);
                if (to === undefined || to === this._p[k]) return;
                this._p[k] = to;
                emit("layer", this.id, k, to);
            },
        });
    };
    defineVectors(Layer, VECTORS);
    defineProperties(Layer, PROPERTIES);

    class TextLayer extends Layer {
        constructor(object) {
            super(object);
            for (const k in TEXT_VECTORS) this._p[k] = vec3(object[k], TEXT_VECTORS[k]);
            for (const k in TEXT_PROPERTIES) this._p[k] = TEXT_PROPERTIES[k](plain(object[k])) ?? TEXT_DEFAULTS[k];
        }
    }
    defineVectors(TextLayer, TEXT_VECTORS);
    defineProperties(TextLayer, TEXT_PROPERTIES);
    // What only lamps have. Any other layer may have things of a script's own by these names.
    const LIGHT_DEFAULTS = { intensity: 1, radius: 1, exponent: 2, innercone: 30, outercone: 45, density: 1, volumetricsscattering: 1,
        volumetricsexponent: 1, distance: 100, lightsourcesize: 0, cascadedistance0: 10, cascadedistance1: 50, cascadedistance2: 200,
        castvolumetrics: false, castshadow: false };
    const LIGHT_PROPERTIES = Object.fromEntries(Object.entries(LIGHT_DEFAULTS).map(([k, v]) => [k, typeof v === "boolean" ? flag : amount]));
    class LightLayer extends Layer {
        constructor(object) {
            super(object);
            this._p.controlpoint = vec3(object.controlpoint, "0 0 0");
            for (const k in LIGHT_PROPERTIES) this._p[k] = LIGHT_PROPERTIES[k](plain(object[k])) ?? LIGHT_DEFAULTS[k];
        }
        get light() { return plain(this._object.light); }
    }
    defineVectors(LightLayer, { controlpoint: "0 0 0" });
    defineProperties(LightLayer, LIGHT_PROPERTIES);

    // ── Cameras that are layers ────────────────────────────────────────────
    const ICamera = Object.freeze({ QUEUE_RANDOM: "random", QUEUE_SEQUENTIAL: "sequential" });
    const CameraEvent = Object.freeze({ TYPE_PATH_STARTED: "pathstarted", TYPE_PATH_COMPLETED: "pathcompleted",
        TYPE_ALL_PATHS_COMPLETED: "allpathscompleted", TYPE_CAMERA_ACTIVATED: "cameraactivated", TYPE_CAMERA_DEACTIVATED: "cameradeactivated" });
    // One flight of a camera. Either every value has keys, as other animations do, or the whole
    // camera has (`transforms`, by seconds), as in the files of the scene's own camera.
    class CameraPath {
        constructor(camera, def, index) {
            const own = def.animation || {}, shared = sharedClock(def) || sharedClock(own), points = def.transforms, tracks = {};
            const o = shared ? shared.options : def.options || own.options || {};
            for (const [k, parts] of [["eye", 3], ["center", 3], ["up", 3], ["zoom", 1], ["fov", 1]]) {
                if (Array.isArray(points)) {
                    const given = points.filter((p) => p[k] !== undefined).map((p) => [(+p.timestamp || 0) * 30, numbers(plain(p[k]))]);
                    if (given.length) tracks[k] = Array.from({ length: parts }, (_, i) => given.map(([frame, n]) => ({ frame, value: n[i] || 0 })));
                    continue;
                }
                let v = own[k] ?? def[k];
                if (v && v.animation) v = v.animation;
                const list = Array.isArray(v) ? [v] : v && typeof v === "object" ? ["c0", "c1", "c2"].map((c) => v[c]).filter(Array.isArray) : [];
                const still = numbers(plain(v));
                if (list.length === parts && list.every((t) => t.length)) tracks[k] = list;
                else if (still.length === parts) tracks[k] = still.map((value) => [{ frame: 0, value }]);
            }
            const last = Math.max(0, ...Object.values(tracks).flat(2).map((key) => +key.frame || 0));
            const fps = (!points && +o.fps) || 30, frameCount = Math.max(points ? (+def.duration || 0) * 30 : +o.length || 0, last, 1);
            this.name = String(plain(def.name) ?? (def.options || own.options || {}).name ?? o.name ?? "");
            this.visible = plain(def.visible) !== false;
            this.rate = +(plain(def.rate) ?? o.rate ?? 1);
            Object.defineProperties(this, {
                _camera: { value: camera }, _tracks: { value: tracks }, _mode: { value: o.mode || "single" }, _waits: { value: !!o.startpaused },
                _now: { value: { at: 0, playing: !o.startpaused, done: false, fresh: true } },
                _shared: { value: shared }, _events: { value: eventsOf(def.options || own.options) }, _ended: { value: { was: false } },
                _round: { value: o.wraploop === true && (o.mode === "loop" || o.mode === "timeofday") && frameCount },
                id: { value: String(def.id ?? index), enumerable: true }, fps: { value: fps, enumerable: true },
                frameCount: { value: frameCount, enumerable: true }, duration: { value: frameCount / fps, enumerable: true },
                clockSource: { value: o.mode === "timeofday" ? "timeofday" : shared ? "global" : "local", enumerable: true },
            });
        }
        play() {
            if (this._shared) this._shared.play();
            if (this._now.done) this.reset();
            this._now.playing = true;
            this._camera._select(this, false);
        }
        pause() {
            if (this._shared) this._shared.pause();
            this._now.playing = false;
        }
        stop() { this.reset(); this.pause(); }
        reset() {
            if (this._shared) this._shared.seek(0);
            Object.assign(this._now, { at: 0, done: false, fresh: true });
        }
        restart() {
            this.reset();
            if (this._shared) this._shared.play();
            this._now.playing = true;
            this._camera._select(this, true);
        }
        isPlaying() { return this.clockSource === "timeofday" || (this._shared || this._now).playing; }
        getFrame() {
            // A path that is written by seconds does not count the frames as its clock does.
            if (this._shared) return this._shared.daily ? engine.timeOfDay * this.frameCount : (this._shared.frame / this._shared.fps) * this.fps;
            if (this.clockSource === "timeofday") return engine.timeOfDay * this.frameCount;
            const all = this.duration, at = this._now.at;
            return (this._mode === "mirror" && at > all ? 2 * all - at : at) * this.fps;
        }
        setFrame(frame) {
            if (!Number.isFinite(+frame)) return;
            const to = Math.max(0, Math.min(this.frameCount, +frame));
            if (this._shared) this._shared.seek((to / this.fps) * this._shared.fps);
            Object.assign(this._now, { at: to / this.fps, done: false, fresh: false });
        }
        _begin(at) {
            Object.assign(this._now, { at: Math.min(at, this.duration), playing: !this._waits, done: false, fresh: true });
            this._ended.was = !!this._shared && this._over();
        }
        _over() { return this._shared.mode === "single" && this._shared.time >= this._shared.duration; }
        _tell(from, to, first) { for (const e of passed(this._events, from, to, first, this.frameCount, this._mode)) tellAnimation(this._camera, e); }
        // Gives the seconds that are left over when the path has come to its end.
        _step(dt) {
            const now = this._now, all = this.duration, rate = +this.rate || 0;
            if (this._shared) {
                // It goes by itself, so the path only ends when that clock comes to its end meanwhile.
                for (const e of this._shared.passed(this._events)) tellAnimation(this._camera, e);
                const ended = !this._ended.was && this._over();
                this._ended.was = this._over();
                return ended ? 0 : undefined;
            }
            if (!now.playing || this.clockSource === "timeofday") return undefined;
            const before = now.at, first = now.fresh;
            now.at = Math.max(0, now.at + dt * rate);
            now.fresh = false;
            this._tell(before * this.fps, (this._mode === "single" ? Math.min(now.at, all) : now.at) * this.fps, first);
            if (this._mode === "loop") now.at %= all;
            else if (this._mode === "mirror") now.at %= 2 * all;
            else if (now.at >= all) {
                const left = rate > 0 ? (now.at - all) / rate : 0;
                Object.assign(now, { at: all, playing: false, done: true });
                return left;
            }
            return undefined;
        }
        _look() {
            const look = {}, frame = this.getFrame();
            for (const k in this._tracks) {
                const v = this._tracks[k].map((t) => keyed(t, frame, this._round));
                look[k] = v.length === 3 ? new Vec3(...v) : v[0];
            }
            return look;
        }
    }
    const positive = (v) => (Number.isFinite(v) && v > 0 ? +v : undefined);
    const CAMERA_PROPERTIES = { zoom: positive, fov: positive, queuemode: (v) => (v === "random" || v === "sequential" ? v : undefined),
        repeatsequence: flag, disableaftercompletion: flag, backgroundplay: flag };
    const CAMERA_DEFAULTS = { zoom: 1, queuemode: "sequential", repeatsequence: true, disableaftercompletion: false, backgroundplay: true };
    class CameraLayer extends Layer {
        constructor(object) {
            super(object);
            for (const k in CAMERA_PROPERTIES) this._p[k] = CAMERA_PROPERTIES[k](plain(object[k])) ?? CAMERA_DEFAULTS[k] ?? settings[k];
            const paths = (Array.isArray(object.paths) ? object.paths : []).filter((d) => d && typeof d === "object");
            Object.defineProperties(this, {
                _paths: { value: paths.map((d, i) => new CameraPath(this, d, i)) },
                // `next` is what a script wants now, `queued` what it wants when this path ends.
                _now: { value: { path: null, next: null, queued: null, skip: false, over: false, first: true, played: new Set() } },
            });
        }
        getPathCount() { return this._paths.length; }
        getPath(which) { return (typeof which === "number" ? this._paths[which] : this._paths.find((p) => p.name === String(which))) ?? null; }
        getCurrentPath() { return this._now.path; }
        playPath(which) {
            const path = this._find(which);
            if (path) path.play();
            return !!path;
        }
        queuePath(which) {
            const path = this._find(which);
            if (!path || this._now.over) return false;
            this._now.queued = path;
            return true;
        }
        skipPath() { this._now.skip = true; }
        restartSequence() {
            Object.assign(this._now, { path: null, next: null, queued: null, skip: false, over: false });
            this._now.played.clear();
            this._paths.forEach((p) => p._begin(0));
        }
        isSequenceFinished() { return this._now.over; }
        _find(which) {
            const byName = typeof which === "object" ? null : this.getPath(which), id = String(typeof which === "object" && which ? which.id : which);
            const path = which instanceof CameraPath ? which : byName ?? this._paths.find((p) => p.id === id);
            return path && path.visible && this._paths.includes(path) ? path : undefined;
        }
        _select(path, anew) { this._now.next = anew || this._now.path !== path || this._now.over ? path : null; }
        _shown() {
            let l = this;
            for (let i = 0; l && i < 16; i++, l = l.getParent()) if (!l._p.visible) return false;
            return true;
        }
        // The path that comes after this one; none when all have been played.
        _after() {
            const now = this._now, can = this._paths.filter((p) => p.visible), queued = now.queued;
            now.queued = null;
            if (can.includes(queued)) return queued;
            let left = can.filter((p) => !now.played.has(p));
            if (!left.length && this.repeatsequence) {
                now.played.clear();
                left = can;
            }
            if (this.queuemode === "random") {
                const others = left.filter((p) => p !== now.path), from = others.length ? others : left;
                return from[Math.floor(Math.random() * from.length)];
            }
            const at = this._paths.indexOf(now.path);
            return left.find((p) => this._paths.indexOf(p) > at) ?? left[0];
        }
        _step(dt, chosen) {
            if (!chosen && !this.backgroundplay) return;
            this._go(dt);
            // A script that heard of it has chosen another path or started all over.
            if (this._paths.length && !this._now.over && (!this._now.path || this._now.next)) this._go(0);
        }
        _go(dt) {
            const now = this._now, can = this._paths.filter((p) => p.visible);
            if (!can.length) return;
            const alone = this.repeatsequence && can.length === 1 && can[0] === now.path && !now.queued;
            const skip = now.skip && !alone;
            let to = now.next, left = 0;
            now.next = null;
            now.skip = false;
            if (!to) {
                if (now.over) return;
                if (now.path && now.path.visible && !skip) {
                    left = now.path._step(dt);
                    if (left === undefined) return;
                    tellCamera(this, { type: "pathcompleted", path: now.path.name, pathid: now.path.id });
                    if (now.next || !now.path) return;
                }
                to = this._after();
                if (!to) {
                    now.over = true;
                    tellCamera(this, { type: "allpathscompleted" });
                    if (now.over && !now.next && this.disableaftercompletion) this.visible = false;
                    return;
                }
                to._begin(left * (+to.rate || 0));
            }
            now.first = !now.path;
            now.path = to;
            now.over = false;
            now.played.add(to);
            tellCamera(this, { type: "pathstarted", path: to.name, pathid: to.id });
        }
        // How much of the picture is covered, as another path is about to come or has just come.
        _covered() {
            const now = this._now, path = now.path, can = this._paths.filter((p) => p.visible);
            if (!settings.camerafade || !path || now.over || can.length < 2 || path._mode !== "single") return 0;
            // A path whose shared clock has run out before is not about to go.
            const shared = path._shared, rate = shared ? shared.rate : path.rate;
            if (!(rate > 0) || (shared && path._ended.was)) return 0;
            const at = shared ? shared.time : path._now.at, all = shared ? shared.duration : path.duration;
            const last = !this.repeatsequence && !now.queued && can.every((p) => now.played.has(p));
            const come = now.first ? 1 : at / rate / host.fade;
            const go = last ? 1 : (all - at) / rate / host.fade;
            return 1 - Math.max(0, Math.min(1, come, go));
        }
        // What the camera sees: the values of its path, and its own place for what the path leaves out.
        // Without a turn it looks along -z.
        _shot() {
            const own = this.getTransformMatrix(), over = this._over();
            const look = this._now.path ? this._now.path._look() : {};
            const front = own.forward().length() > 1e-9 ? own.forward().normalize().negate() : new Vec3(0, 0, -1);
            const eye = look.eye ? over.transformPoint(look.eye) : own.translation();
            let center = look.center ? over.transformPoint(look.center) : eye.add(front);
            if (center.distance(eye) < 1e-6) center = eye.add(front);
            const way = center.subtract(eye).normalize();
            let up = (look.up ? over.transformDirection(look.up) : own.up()).normalize();
            if (up.cross(way).length() < 1e-6) up = Math.abs(way.y) < 0.9 ? new Vec3(0, 1, 0) : new Vec3(0, 0, 1);
            return [eye.toArray(), center.toArray(), up.toArray(), positive(look.zoom) ?? this.zoom, positive(look.fov) ?? this.fov, this._covered(), ...this._hung()];
        }
        // The nearest thing it hangs on that goes along a path: the renderer knows where that is.
        _hung() {
            for (let l = this, left = 32; l && left; l = l.getParent(), left--) {
                if (plain(l._object.pathfollow) === true || l._p.pathfollow === true) return [l.id, [...l.getTransformMatrix().m]];
            }
            return [];
        }
    }
    defineProperties(CameraLayer, CAMERA_PROPERTIES);
    // The scene's own camera, when one of its recorded flights goes by a shared clock. Scripts do not see it.
    class SceneCamera extends CameraLayer {
        _shot() {
            const look = this._now.path ? this._now.path._look() : {};
            const at = ["eye", "center", "up"].map((k) => (look[k] ?? camera[k]).toArray());
            return [...at, positive(look.zoom) ?? 1, positive(look.fov) ?? settings.fov, this._covered()];
        }
    }
    let tour = null;
    let active = null; // the camera layer the picture is seen with; without one it is the scene's own
    let wanted = null; // the one a script asked for
    let seen = null; // what the renderer was told of it
    function tellCamera(layer, event) {
        for (const s of scripts.slice()) if (s.layer === layer && s.exports.cameraEvent) give(s, "cameraEvent", { ...event });
    }
    // Of several cameras that are shown the front one is taken, unless a script asked for another.
    function chosenCamera() {
        const all = layers.filter((l) => l instanceof CameraLayer && l._shown());
        if (!all.includes(wanted)) wanted = null;
        return wanted ?? all[all.length - 1] ?? null;
    }
    function stepCameras(dt) {
        const all = layers.filter((l) => l instanceof CameraLayer);
        if (tour) tour._step(dt, true);
        if (!all.length && !active && !tour && !seen) return;
        const first = chosenCamera();
        for (const c of all) if (c._shown()) c._step(dt, c === first);
        const before = active;
        active = chosenCamera();
        if (active !== before) {
            if (before) tellCamera(before, { type: "cameradeactivated" });
            if (active) tellCamera(active, { type: "cameraactivated" });
        }
        const from = active || tour, shot = from && from._shot();
        if ((shot && !shot.flat().every(Number.isFinite)) || JSON.stringify(shot) === JSON.stringify(seen)) return;
        emit("shot", ...(shot || [null]));
        seen = shot;
    }
    // The place in a flat scene that is seen at a place of the picture.
    function behind(x, y) {
        const [eye, , up, zoom] = seen || [[0, 0], null, [0, 1], camera.zoom];
        if (!host.flat || (!seen && zoom === 1)) return [x, y];
        const [w, h] = host.canvas.map((n) => n / 2), turn = Math.atan2(-up[0], up[1]), sin = Math.sin(turn), cos = Math.cos(turn);
        const dx = (x - w) / zoom, dy = (y - h) / zoom;
        return [w + eye[0] + dx * cos - dy * sin, h + eye[1] + dx * sin + dy * cos];
    }

    const layerOf = (object) => (plain(object.camera) ? new CameraLayer(object) : typeof plain(object.light) === "string" ? new LightLayer(object) : object.text === undefined || object.text === null ? new Layer(object) : new TextLayer(object));

    // How a material is drawn, with its usual values first.
    const LOOKS = {
        blending: ["normal", "translucent", "additive", "alphatocoverage", "screen", "multiply", "subtractive", "exclusion", "lighten", "darken",
            "modulate2x", "negativetint", "inversemultiply", "modulatedadditive"],
        colorwrite: ["enabled", "disabled"], depthtest: ["disabled", "enabled"], depthwrite: ["disabled", "enabled"], cullmode: ["nocull", "normal"],
    };
    const IMaterial = Object.freeze({
        BLEND_NORMAL: "normal", BLEND_TRANSLUCENT: "translucent", BLEND_ADDITIVE: "additive", BLEND_ALPHA_TO_COVERAGE: "alphatocoverage",
        BLEND_SCREEN: "screen", BLEND_MULTIPLY: "multiply", BLEND_SUBTRACTIVE: "subtractive", BLEND_EXCLUSION: "exclusion",
        BLEND_LIGHTEN: "lighten", BLEND_DARKEN: "darken", BLEND_MODULATE_2X: "modulate2x", BLEND_NEGATIVE_TINT: "negativetint",
        BLEND_INVERSE_MULTIPLY: "inversemultiply", BLEND_MODULATED_ADDITIVE: "modulatedadditive",
        COLOR_WRITE_DISABLED: "disabled", COLOR_WRITE_ENABLED: "enabled", DEPTH_TEST_DISABLED: "disabled", DEPTH_TEST_ENABLED: "enabled",
        DEPTH_WRITE_DISABLED: "disabled", DEPTH_WRITE_ENABLED: "enabled", CULL_NORMAL: "normal", CULL_NO_CULL: "nocull",
    });

    class Effect {
        constructor(layer, object, index) {
            Object.defineProperties(this, {
                _layer: { value: layer }, _index: { value: index }, _object: { value: object },
                _visible: { value: plain(object.visible) !== false, writable: true },
                _materials: { value: [] },
            });
        }
        get name() { return this._object.name || ""; }
        get visible() { return this._visible; }
        set visible(v) {
            if (typeof v !== "boolean" || v === this._visible) return;
            this._visible = v;
            emit("effect", this._layer.id, this._index, v);
        }
        getMaterialCount() { return (this._object.passes || []).length; }
        // One of the `functions` of the effect's file.
        executeMaterialFunction(name) { emit("function", this._layer.id, this._index, String(name)); }
        // In every pass that has it.
        setMaterialProperty(name, value) {
            for (let i = 0; i < this.getMaterialCount(); i++) {
                const material = this.getMaterial(i);
                if (name in material) material[name] = value;
            }
        }
        // The shader values of one pass, by the names the scene gives them.
        getMaterial(i) {
            if (!this._materials[i]) {
                const pass = (this._object.passes || [])[i] || {};
                const values = {};
                for (const k in pass.constantshadervalues || {}) values[k] = shaderValue(pass.constantshadervalues[k]);
                const looks = Object.fromEntries(Object.keys(LOOKS).filter((k) => !(k in values)).map((k) => [k, LOOKS[k][0]]));
                const set = (k, v) => {
                    if (k in looks) {
                        if (looks[k] === v || !LOOKS[k].includes(v)) return;
                        looks[k] = v;
                        emit("look", this._layer.id, this._index, i, k, v);
                        return;
                    }
                    const list = flat(v);
                    if (!finite(list)) return;
                    const before = flat(values[k]);
                    values[k] = copyOf(v);
                    if (before && before.length === list.length && before.every((x, j) => x === list[j])) return;
                    emit("value", this._layer.id, this._index, i, k, list);
                };
                this._materials[i] = new Proxy({}, {
                    get: (_, k) => (k === "getAnimation" ? () => this._animation : k in looks ? looks[k] : copyOf(values[k])),
                    set: (_, k, v) => (set(String(k), v), true),
                    has: (_, k) => k in values || k in looks,
                    ownKeys: () => Reflect.ownKeys(values),
                    getOwnPropertyDescriptor: (_, k) => (k in values ? { value: copyOf(values[k]), writable: true, enumerable: true, configurable: true } : undefined),
                });
            }
            return this._materials[i];
        }
    }

    // ── The scene ──────────────────────────────────────────────────────────
    const order = () => emit("order", layers.map((l) => l.id));

    // Shapes that scripts make themselves. The renderer keeps them by their numbers.
    let modelId = 0;
    const list = (v) => (v === undefined || v === null ? null : Array.from(v));
    const shapesOf = (v) => (Array.isArray(v) ? v : v && Array.isArray(v.shapes) ? v.shapes : [v]);
    class IModelData {
        constructor(shapes) {
            Object.defineProperties(this, { _id: { value: ++modelId }, _shapes: { value: [], writable: true } });
            this._take(shapes);
        }
        _take(shapes) {
            const before = this._shapes;
            this._shapes = shapesOf(shapes).map((s, i) => s && { ...before[i], ...s }).filter(Boolean);
            emit("model", this._id, this._shapes.map((s) => ({
                material: (s.material && s.material.file) || (typeof s.material === "string" ? s.material : ""),
                format: s.vertexFormat || ["position", "normal", "uv"],
                vertices: list(s.vertexBuffer) || [], indices: list(s.indexBuffer),
            })));
        }
        applyData(shapes) {
            shapesOf(shapes).forEach((s, i) => {
                if (!s || !this._shapes[i]) return;
                for (const k of ["vertexBuffer", "indexBuffer"]) if (s[k]) this._shapes[i][k] = s[k];
                emit("mesh", this._id, i, list(s.vertexBuffer), list(s.indexBuffer));
            });
        }
        replaceData(shapes) {
            if (updating) throw new Error("replaceData must not be called in update()");
            this._take(shapes);
        }
    }
    Object.assign(IModelData, { POSITION: "position", NORMAL: "normal", TANGENT_SIGNED: "tangentSigned", UV: "uv", UV_VEC4: "uvVec4", COLOR: "color" });
    const IScene = { BEFORE: "before", AFTER: "after" };

    // What scripts give for a new layer, as the scene would write it.
    function written(v, k) {
        if (v instanceof IModelData) return { made: v._id };
        // Layers have their angles in degrees, scenes in radians.
        if (v instanceof Vec2 || v instanceof Vec3 || v instanceof Vec4) return String(k === "angles" ? v.divide(DEG) : v);
        if (Array.isArray(v)) return v.map((x) => written(x));
        if (!v || typeof v !== "object") return v;
        return Object.fromEntries(Object.entries(v).map(([n, x]) => [n, written(x, n)]));
    }
    // The place of a new layer in the order; `undefined` for a neighbour of no layer.
    function placeOf(index) {
        if (index === undefined || index === null) return layers.length;
        if (index !== IScene.BEFORE && index !== IScene.AFTER) return Math.max(0, Math.min(layers.length, Math.floor(+index) || 0));
        const at = current && current.layer ? layers.indexOf(current.layer) : -1;
        return at < 0 ? undefined : at + (index === IScene.AFTER ? 1 : 0);
    }
    let making = 0; // layers whose scripts make layers whose scripts...
    // The settings of the program that scripts hear of: its language.
    const generalSettings = () => ({ language: host.language || "en-us" });
    function addLayers(objects, at) {
        if (making >= 16) throw new Error("layers make each other without end");
        const made = objects.map(layerOf), last = at >= layers.length;
        layers.splice(at, 0, ...made);
        for (const l of made) {
            byId.set(l.id, l);
            emit("create", l._object);
        }
        if (!last) order();
        const known = new Set(scripts);
        making++;
        try {
            made.forEach(wire);
            linkAnimations();
            for (const s of scripts.filter((s) => !known.has(s))) {
                give(s, "init");
                call(s, "applyUserProperties", engine.userProperties);
                call(s, "applyGeneralSettings", generalSettings());
            }
        } finally {
            making--;
        }
        return made;
    }
    // The object of a layer as it is now.
    function nowOf(layer) {
        const object = JSON.parse(JSON.stringify(layer._object));
        for (const k in layer._p) {
            const now = written(layer._p[k], k);
            // What the scene does not say and nobody changed stays unsaid.
            const usual = k in VECTORS ? VECTORS[k] : k in TEXT_VECTORS ? TEXT_VECTORS[k] : DEFAULTS[k] ?? TEXT_DEFAULTS[k];
            if (object[k] === undefined && now === usual) continue;
            const old = object[k];
            if (old && typeof old === "object" && !Array.isArray(old) && "value" in old) {
                delete old.user;
                old.value = now;
            } else {
                object[k] = now;
            }
        }
        if (layer._parent === null) delete object.parent;
        else object.parent = layer._parent;
        if (layer._hook !== (plain(object.attachment) ?? "")) object.attachment = layer._hook;
        return object;
    }
    const scene = {
        getLayer(which) {
            if (which instanceof Layer) return which;
            return typeof which === "number" ? layers[which] : layers.find((l) => l.name === String(which));
        },
        getLayerByID: (id) => byId.get(+id),
        getLayerCount: () => layers.length,
        getLayerIndex: (which) => layers.indexOf(scene.getLayer(which)),
        enumerateLayers: () => layers.slice(),
        getInitialLayerConfig(which) { const l = scene.getLayer(which); return l ? JSON.parse(JSON.stringify(l._object)) : undefined; },
        createLayer(what, index) {
            const at = placeOf(index);
            if (at === undefined) return null;
            let object = {};
            if (what instanceof IModelData) {
                object = written({ model: what });
            } else if (typeof what === "string" || (what && what.file)) {
                const file = fileOf(what.file || what);
                object[file.startsWith("particles/") ? "particle" : file.startsWith("sounds/") ? "sound" : "image"] = file;
            } else {
                object = written(what || {});
                for (const k of ["image", "particle", "sound"]) if (typeof object[k] === "string") object[k] = fileOf(object[k]);
            }
            object.id = nextId++;
            const size = host.sizes[object.image];
            if (!object.size && size) object.size = size.join(" ");
            return addLayers([object], at)[0];
        },
        // With its children and scripts, right in front of them.
        duplicateLayer(which) {
            const layer = scene.getLayer(which);
            if (!layer) return null;
            const family = [layer];
            for (const l of family) family.push(...l.getChildren().filter((c) => !family.includes(c)));
            family.sort((a, b) => layers.indexOf(a) - layers.indexOf(b));
            const ids = new Map(family.map((l) => [l.id, nextId++]));
            const objects = family.map((l) => {
                const object = nowOf(l), id = ids.get(l.id);
                object.id = id;
                if (l !== layer) object.parent = ids.get(l._parent);
                if (gifs.has(l.id)) gifs.set(id, new Gif(id, gifs.get(l.id)._ends));
                // Layers with the same video show it at the same moment.
                if (films.has(l.id)) shown.set(id, l.id);
                return object;
            });
            const made = addLayers(objects, layers.indexOf(family[family.length - 1]) + 1);
            return made[family.indexOf(layer)];
        },
        createModelData: (what) => new IModelData(what),
        destroyModelData(data) { if (data instanceof IModelData) emit("model", data._id, null); },
        destroyLayer(which) {
            const layer = scene.getLayer(which);
            if (!layer) return false;
            layers = layers.filter((l) => l !== layer);
            byId.delete(layer.id);
            scripts = scripts.filter((s) => s.layer !== layer);
            emit("destroy", layer.id);
            return true;
        },
        sortLayer(which, index) {
            const layer = scene.getLayer(which);
            if (!layer) return false;
            const from = layers.indexOf(layer);
            layers.splice(from, 1);
            layers.splice(Math.max(0, Math.min(layers.length, +index || 0)), 0, layer);
            if (layers.indexOf(layer) !== from) order();
            return true;
        },
        // Those of the scene's own settings come first.
        getAnimation(name) {
            if (name === undefined) return sceneAnimations[0] ? sceneAnimations[0].animation : null;
            const found = sceneAnimations.find((a) => a.animation.name === name || a.setting === name);
            return found ? found.animation : findAnimation(name);
        },
        getCameraTransforms() {
            const c = camera;
            return { eye: c.eye.copy(), center: c.center.copy(), up: c.up.copy(), zoom: c.zoom };
        },
        setCameraTransforms(to) {
            if (!to || typeof to !== "object") return false;
            for (const k of ["eye", "center", "up"]) {
                const v = to[k] === undefined || to[k] === null ? camera[k] : new Vec3(to[k]);
                if (v.isFinite()) camera[k] = v;
            }
            if (Number.isFinite(to.zoom) && to.zoom > 0) camera.zoom = +to.zoom;
            // The camera stands where the script puts it.
            tour = null;
            emit("camera", camera.eye.toArray(), camera.center.toArray(), camera.up.toArray(), camera.zoom);
            return true;
        },
        getActiveCamera: () => active,
        setActiveCamera(which) {
            const layer = which === null || which === undefined ? null : scene.getLayer(which);
            if (layer !== null && !(layer instanceof CameraLayer && byId.get(layer.id) === layer && layer._shown())) return false;
            wanted = layer;
            return true;
        },
    };
    const camera = { eye: new Vec3(0, 0, 1), center: new Vec3(0, 0, 0), up: new Vec3(0, 1, 0), zoom: 1 };
    const sceneAnimations = [];

    // The scene's own settings (`general` in scene.json), with their defaults.
    const SETTINGS = {
        bloom: false, bloomstrength: 2, bloomthreshold: 0.65, bloomtint: "1 1 1",
        clearcolor: "0 0 0", ambientcolor: "0.3 0.3 0.3", skylightcolor: "0.3 0.3 0.3",
        fov: 50, perspectiveoverridefov: 95, transparentsorting: false, clearenabled: true, nearz: 0.01, farz: 10000, camerafade: false,
        ...Object.fromEntries(["fogdistance", "fogheight"].flatMap((k) => [[k, false], [`${k}color`, "0.5 0.5 0.5"],
            [`${k}start`, 0], [`${k}end`, 100], [`${k}startdensity`, 0], [`${k}enddensity`, 1]])),
        camerashake: false, camerashakespeed: 3, camerashakeamplitude: 0.5, camerashakeroughness: 1,
        cameraparallax: false, cameraparallaxamount: 0.5, cameraparallaxdelay: 0.1, cameraparallaxmouseinfluence: 0.5,
        gravitydirection: "0 -1 0", gravitystrength: 1, windenabled: false, winddirection: "0.707 0.707 0", windstrength: 1,
    };
    const settings = {};
    // The value of a setting as its kind; `undefined` for what does not fit.
    function setting(k, v) {
        const like = SETTINGS[k];
        if (v === undefined || v === null) return undefined;
        if (typeof like === "boolean") return typeof v === "boolean" ? v : typeof v === "number" ? v !== 0 : undefined;
        if (typeof like === "number") return typeof v !== "object" && Number.isFinite(+v) ? +v : undefined;
        const to = new Vec3(v);
        return to.isFinite() ? to : undefined;
    }
    for (const k in SETTINGS) {
        Object.defineProperty(scene, k, {
            enumerable: true,
            get: () => copyOf(settings[k]),
            set(v) {
                const to = setting(k, v), now = settings[k];
                if (to === undefined || to === now || (to.equals && to.equals(now))) return;
                settings[k] = to;
                emit("scene", k, to.toArray ? to.toArray() : to);
            },
        });
    }

    // ── The engine ─────────────────────────────────────────────────────────
    let host = { sizes: {}, settings: {} };
    let timers = [];
    let timerId = 0;
    function timer(f, ms, repeat) {
        const t = { id: ++timerId, f, owner: current, at: engine.runtime + (+ms || 0) / 1000, every: repeat ? Math.max(+ms || 0, 1) / 1000 : 0 };
        timers.push(t);
        const cancel = () => { timers = timers.filter((x) => x !== t); };
        cancel.id = t.id;
        return cancel;
    }
    const clear = (t) => { if (typeof t === "function") t(); };
    // ── Changes over time (`engine.animate`) ───────────────────────────────
    const EASINGS = {
        linear: (t) => t,
        easeIn: (t) => t * t,
        easeOut: (t) => t * (2 - t),
        easeInOut: (t) => (t < 0.5 ? 2 * t * t : 1 - 2 * (1 - t) * (1 - t)),
    };
    const IEngineAnimationOptions = { EASING_LINEAR: "linear", EASING_EASE_IN: "easeIn", EASING_EASE_OUT: "easeOut", EASING_EASE_IN_OUT: "easeInOut" };
    let changing = [];
    let ended = []; // what is still to be told about those that were stopped
    let picture = 0;
    // The first of these times that is given, in seconds.
    function seconds(options, names) {
        const k = names.find((n) => options[n] !== undefined);
        if (k === undefined) return undefined;
        const v = options[k];
        if (typeof v !== "number" || !Number.isFinite(v) || v < 0) throw new TypeError(`engine.animate: ${k} must be a number, zero or more`);
        return k.endsWith("seconds") && !k.endsWith("milliseconds") ? v : v / 1000;
    }
    const isVector = (v) => v instanceof Vec2 || v instanceof Vec3 || v instanceof Vec4;
    const steady = (v) => (isVector(v) ? v.isFinite() : typeof v === "number" && Number.isFinite(v));
    function change(target, key, ...rest) {
        const options = rest.pop(), to = copyOf(rest.pop()), start = rest.length ? copyOf(rest[0]) : undefined;
        if (!options || typeof options !== "object") throw new TypeError("engine.animate: options are missing");
        const lasts = seconds(options, ["milliseconds", "seconds", "duration"]);
        const delay = seconds(options, ["delaymilliseconds", "delayseconds", "delay"]) ?? 0;
        if (lasts === undefined) throw new TypeError("engine.animate: how long is missing");
        if (!steady(to) || (rest.length && !steady(start))) throw new TypeError("engine.animate: only numbers and vectors can change");
        const ease = EASINGS[options.easing ?? "linear"];
        if (!ease) throw new TypeError(`engine.animate: no easing ${options.easing}`);
        const own = typeof target === "function";
        const a = {
            target, key, owner: current, state: "waits", from: start, thens: [], at: engine.runtime + delay, spent: 0, seen: picture,
            read: own ? target : () => target[key],
            write: own ? key : (v) => { target[key] = v; },
        };
        const stop = () => {
            if (a.state === "done" || a.state === "stopped") return false;
            a.state = "stopped";
            changing = changing.filter((x) => x !== a);
            if (typeof options.onCancelled === "function") ended.push([a.owner, options.onCancelled]);
            return true;
        };
        a.begin = () => {
            a.state = "runs";
            a.seen = picture;
            if (start === undefined) {
                a.from = copyOf(a.read());
                if (!steady(a.from)) throw new TypeError("engine.animate: only numbers and vectors can change");
            }
            a.to = isVector(a.from) ? new a.from.constructor(to) : +to;
            if (start !== undefined) a.write(copyOf(a.from));
        };
        a.step = (dt) => {
            if (a.state === "waits") {
                if (engine.runtime < a.at) return;
                a.begin();
                // A given start is seen for one picture.
                if (start !== undefined || lasts > 0) return;
            } else if (a.seen === picture) {
                return;
            }
            a.spent += dt;
            const part = lasts > 0 ? Math.min(1, a.spent / lasts) : 1, k = ease(part);
            a.write(part >= 1 ? copyOf(a.to) : isVector(a.from) ? a.from.mix(a.to, k) : a.from + (a.to - a.from) * k);
            // What it wrote to may have stopped it.
            if (part < 1 || a.state !== "runs") return;
            changing = changing.filter((x) => x !== a);
            a.state = "done";
            const told = [options.onComplete, ...a.thens].filter((f) => typeof f === "function");
            for (const f of told) as(a.owner, "the end of a change", f);
        };
        const handle = () => stop();
        a.stop = stop;
        handle.then = (f) => {
            if (a.state === "done") as(a.owner, "the end of a change", f);
            else if (a.state !== "stopped") a.thens.push(f);
            return handle;
        };
        changing.filter((x) => x.target === target && x.key === key).forEach((x) => x.stop());
        if (delay === 0) a.begin();
        changing.push(a);
        return handle;
    }
    const alive = (owner) => !owner || scripts.includes(owner);
    // Run something of a script, as that script.
    function as(owner, where, f) {
        if (!alive(owner) || typeof f !== "function") return;
        const before = current;
        current = owner;
        try { f(); } catch (e) { emit("log", `${where}: ${e}`); } finally { current = before; }
    }
    function stepChanges(dt) {
        changing = changing.filter((a) => alive(a.owner));
        for (const a of changing.slice()) {
            if (a.state !== "waits" && a.state !== "runs") continue;
            const before = current;
            current = a.owner;
            try { a.step(dt); } catch (e) { emit("log", `engine.animate: ${e}`); a.stop(); } finally { current = before; }
        }
        const tell = ended;
        ended = [];
        for (const [owner, f] of tell) as(owner, "the stop of a change", f);
    }

    const buffers = [];
    // Whether the picture is shown as the screensaver.
    let screensaver = false;
    const engine = {
        frametime: 0,
        runtime: 0,
        timeOfDay: 0,
        userProperties: {},
        AUDIO_RESOLUTION_16: 16,
        AUDIO_RESOLUTION_32: 32,
        AUDIO_RESOLUTION_64: 64,
        get canvasSize() { return new Vec2(host.canvas); },
        get screenResolution() { return new Vec2(host.canvas); },
        registerAsset: (file) => ({ file: fileOf(file) }),
        registerAudioBuffers(n) {
            const count = [16, 32, 64].includes(n) ? n : 64;
            const b = { left: Array(count).fill(0), right: Array(count).fill(0), average: Array(count).fill(0) };
            buffers.push(b);
            return b;
        },
        setTimeout: (f, ms) => timer(f, ms, false),
        setInterval: (f, ms) => timer(f, ms, true),
        animate: change,
        // Whether a layer or an effect is still in the scene.
        isObjectValid(o) {
            const layer = o instanceof Effect ? o._layer : o;
            return layer instanceof Layer ? byId.has(layer.id) : !!layer && typeof layer === "object";
        },
        openUserShortcut(name) { emit("open", String(name)); },
        isDesktopDevice: () => true,
        isMobileDevice: () => false,
        isWallpaper: () => true,
        isScreensaver: () => screensaver,
        isRunningInEditor: () => false,
        isPortrait: () => host.canvas[1] > host.canvas[0],
        isLandscape: () => host.canvas[0] >= host.canvas[1],
    };
    const input = {
        cursorWorldPosition: new Vec3(0, 0, 0),
        cursorScreenPosition: new Vec2(0, 0),
        cursorLeftDown: false,
    };
    // Kept between runs; a vector comes back as a vector.
    let stored = {};
    const pack = (v) => (v instanceof Vec2 || v instanceof Vec3 || v instanceof Vec4 ? { __vec: v.toArray() } : v);
    const unpack = (v) => {
        const n = v && v.__vec;
        return n ? new [Vec2, Vec3, Vec4][n.length - 2](...n) : v;
    };
    const localStorage = {
        LOCATION_GLOBAL: 0,
        LOCATION_SCREEN: 1,
        get(k) { return k in stored ? unpack(JSON.parse(JSON.stringify(stored[k]))) : undefined; },
        set(k, v) { stored[k] = pack(v); emit("store", stored); },
        delete(k) { delete stored[k]; emit("store", stored); },
        clear() { stored = {}; emit("store", stored); },
    };
    const say = (...a) => emit("log", a.map((x) => (typeof x === "object" && x ? (x.toString !== Object.prototype.toString ? String(x) : JSON.stringify(x)) : String(x))).join(" "));
    const console = { log: say, warn: say, error: say, info: say, debug: say };
    const shared = {};

    // ── Scripts ────────────────────────────────────────────────────────────
    const EVENTS = ["init", "update", "destroy", "applyUserProperties", "applyGeneralSettings", "resizeScreen",
        "cursorEnter", "cursorLeave", "cursorMove", "cursorDown", "cursorUp", "cursorClick",
        "mediaStatusChanged", "mediaPropertiesChanged", "mediaPlaybackChanged", "mediaThumbnailChanged", "mediaTimelineChanged", "cameraEvent", "animationEvent"];
    let scripts = [];
    let current; // the script that runs now
    let updating = false;
    // A script taken from the Workshop names files as its author has them. In a scene that
    // uses it they lie apart: `models/workshop/2115341179/bar.json`.
    function fileOf(name) {
        const file = String(name), cut = file.indexOf("/") + 1;
        const apart = current && current.workshop ? `${file.slice(0, cut)}workshop/${current.workshop}/${file.slice(cut)}` : file;
        return (host.borrowed || []).includes(apart) ? apart : file;
    }

    // Scripts declare their settings; the scene carries the chosen values.
    function propertiesBuilder(given) {
        return () => {
            const values = {};
            const add = (o) => {
                let v = o && "value" in o ? o.value : undefined;
                if (o && o.name in given) v = shaderLike(plain(given[o.name]), v);
                values[o.name] = v;
                return builder;
            };
            const builder = new Proxy({}, { get: (_, k) => (k === "finish" ? () => values : add) });
            return builder;
        };
    }
    // A colour or vector arrives as text; other text stays text.
    const shaderLike = (v, like) => (typeof v === "string" && like && typeof like === "object" ? new Vec3(v) : v);

    // A module becomes a function: its imports are ours, its exports are
    // picked up by name.
    function compile(source) {
        const body = source
            .replace(/^\s*import\s*\*\s*as\s+([\w$]+)\s*from\s*['"](\w+)['"]\s*;?/gm, "const $1 = __modules.$2;")
            .replace(/(['"];)\s*import\s*\*\s*as\s+([\w$]+)\s*from\s*['"](\w+)['"]\s*;?/g, "$1const $2 = __modules.$3;")
            .replace(/^\s*import\s*\{([^}]*)\}\s*from\s*['"](\w+)['"]\s*;?/gm, (_, names, from) => `const {${names.replace(/\bas\b/g, ":")}} = __modules.${from};`)
            .replace(/(^|[;}\s])export\s+default\s+/g, "$1")
            .replace(/(^|[;}\s])export\s+(?=(async\s+)?(function|var|let|const|class)\b)/g, "$1");
        const exported = EVENTS.map((e) => `${e}: typeof ${e} === "function" ? ${e} : undefined`).join(", ");
        return new Function("__modules", "thisLayer", "thisObject", "createScriptProperties", body + "\n;return {" + exported + "};");
    }

    function fail(script, e) {
        script.errors = (script.errors || 0) + 1;
        if (script.errors <= 3) emit("log", `script of ${script.where}: ${e}${e && e.stack ? " " + String(e.stack).split("\n")[0].trim() : ""}`);
    }
    // One script's mistake must not stop the others.
    function call(script, event, ...given) {
        const f = script.exports && script.exports[event];
        if (!f) return undefined;
        const before = [current, updating];
        [current, updating] = [script, event === "update"];
        try {
            return f(...given);
        } catch (e) {
            fail(script, e);
            return undefined;
        } finally {
            [current, updating] = before;
        }
    }

    // Every script sits on one value: it gets the value and may return a new one.
    function attach(layer, value, where, object, read, write) {
        if (!value || typeof value !== "object" || typeof value.script !== "string") return;
        const script = { layer, where: `${layer ? layer.name || layer.id : "the scene"}: ${where}`, read, write };
        script.workshop = (/__workshopId\s*=\s*['"](\d+)['"]/.exec(value.script) || [])[1];
        const before = current;
        current = script;
        try {
            script.exports = compile(value.script)(MODULES, layer, object, propertiesBuilder(value.scriptproperties || {}));
        } catch (e) {
            fail(script, e);
            return;
        } finally {
            current = before;
        }
        scripts.push(script);
        if (layer && ["cursorEnter", "cursorLeave", "cursorMove", "cursorDown", "cursorUp", "cursorClick"].some((e) => script.exports[e])) layer._handlers.push(script);
    }
    function animate(value, write, read, layer, property, owner = layer) {
        if (!value || typeof value !== "object" || !value.animation) return undefined;
        // Keys of angles are in radians, as all angles of a scene; layers have degrees.
        const unit = property === "angles" && owner === layer ? DEG : 1, base = numbers(String(read())).map((x) => x / unit);
        const put = (v) => write(v.length === 1 ? v[0] * unit : v.length === 2 ? new Vec2(...v) : new Vec3(...v.map((x) => x * unit)));
        const a = new Animation(value.animation, put, base, layer, property, owner);
        animations.push(a);
        return a;
    }

    // The place and the handles of every point of a path are values of their own. The renderer
    // gets the whole path once a picture when one of them has changed.
    const bentPaths = new Map();
    function wirePath(layer) {
        const path = plain(layer._object.path);
        if (!path || !Array.isArray(path.points)) return;
        const points = path.points.map((p) => ({ ...p }));
        path.points.forEach((point, i) => {
            for (const k of ["position", "incoming", "outgoing"]) {
                const v = point && point[k];
                if (!v || typeof v !== "object") continue;
                points[i][k] = String(vec3(v, "0 0 0"));
                const read = () => new Vec3(points[i][k]);
                const write = (x) => {
                    const to = new Vec3(x);
                    if (!to.isFinite() || to.equals(read())) return;
                    points[i][k] = String(to);
                    bentPaths.set(layer.id, { ...path, points });
                };
                const animation = animate(v, write, read, layer, k, point);
                const self = animation ? Object.create(layer, { getAnimation: { value: ownAnimation(animation, layer) } }) : layer;
                attach(layer, v, `${k} of point ${i + 1}`, self, read, write);
            }
        });
    }
    function tellPaths() {
        bentPaths.forEach((path, id) => { if (byId.has(id)) emit("layer", id, "path", path); });
        bentPaths.clear();
    }

    function wire(layer) {
        const object = layer._object;
        for (const k of Object.keys(object)) {
            const v = object[k];
            if (k === "effects" || !v || typeof v !== "object" || Array.isArray(v)) continue;
            const write = (x) => { layer[k] = x; };
            const read = () => (k in layer ? layer[k] : shaderValue(v));
            const animation = animate(v, write, read, layer, k);
            // `thisObject` is the layer here, with the animation of its value.
            const self = animation ? Object.create(layer, { getAnimation: { value: ownAnimation(animation, layer) } }) : layer;
            attach(layer, v, k, self, read, k in layer._p ? write : () => {});
        }
        wirePath(layer);
        // `instance`: how many come out (`count`) and how fast they fly (`speed`) cannot change yet.
        const instance = layer.instance;
        for (const k of Object.keys((instance && object.instanceoverride) || {})) {
            const v = object.instanceoverride[k];
            if (!(k in instance) || !v || typeof v !== "object") continue;
            const write = (x) => { instance[k] = x; }, read = () => instance[k];
            const animation = animate(v, write, read, layer, k, instance);
            const self = animation ? Object.create(layer, { getAnimation: { value: ownAnimation(animation, layer) } }) : layer;
            attach(layer, v, `${k} of its particles`, self, read, write);
        }
        // How much of an animation of its bones is seen, and how fast it goes.
        (puppetOf(layer)?.plays || []).forEach((play) => {
            for (const k of ["visible", "blend", "rate"]) {
                const read = () => play[k], write = (x) => { if (typeof x === typeof play[k]) play[k] = x; };
                const animation = animate(play._object[k], write, read, layer, k, play);
                const self = animation ? Object.create(play, { getAnimation: { value: (name) => (name === undefined ? animation : play.getAnimation(name)) } }) : play;
                attach(layer, play._object[k], `${k} of animation ${play.name}`, self, read, write);
            }
        });
        layer._effects.forEach((effect) => {
            const e = effect._object;
            attach(layer, e.visible, `effect ${effect._index} visible`, effect, () => effect.visible, (x) => { effect.visible = x; });
            (e.passes || []).forEach((pass, i) => {
                const values = pass.constantshadervalues || {};
                const material = effect.getMaterial(i);
                for (const k of Object.keys(values)) {
                    const write = (x) => { material[k] = x; };
                    const animation = animate(values[k], write, () => material[k], layer, k, material);
                    const self = animation
                        ? new Proxy(material, { get: (m, p) => (p === "getAnimation" ? ownAnimation(animation, layer) : m[p]), set: (m, p, x) => ((m[p] = x), true) })
                        : material;
                    attach(layer, values[k], `${k} of effect ${effect._index}`, self, () => material[k], write);
                }
            });
        });
    }

    // Scripts and animations of the materials of models: `thisObject` has the values of the material.
    function wireMaterial(file, { layer: id, values: given }) {
        const layer = byId.get(id), values = {}, material = {};
        for (const k of Object.keys(given)) {
            values[k] = shaderValue(given[k]);
            Object.defineProperty(material, k, { enumerable: true, get: () => copyOf(values[k]), set: (v) => {
                const list = flat(v), before = flat(values[k]);
                if (!finite(list)) return;
                values[k] = copyOf(v);
                if (!before || before.length !== list.length || before.some((x, i) => x !== list[i])) emit("material", file, k, list);
            } });
        }
        for (const k of Object.keys(given)) {
            const write = (x) => { material[k] = x; }, read = () => material[k];
            const animation = animate(given[k], write, read, layer, k, material);
            const self = animation ? Object.create(material, { getAnimation: { value: ownAnimation(animation, layer) } }) : material;
            attach(layer, given[k], `${k} of ${file}`, self, read, write);
        }
    }

    // Scripts and animations of the scene's own settings: they have no layer, `thisObject` is the scene.
    function wireScene(general) {
        for (const k of Object.keys(general)) {
            if (!(k in SETTINGS)) continue;
            const write = (x) => { scene[k] = x; };
            const animation = animate(general[k], write, () => scene[k], undefined, k);
            if (animation) sceneAnimations.push({ setting: k, animation });
            const self = animation ? Object.create(scene, { getAnimation: { value: (name) => (name === undefined ? animation : scene.getAnimation(name)) } }) : scene;
            attach(undefined, general[k], k, self, () => scene[k], write);
        }
    }

    function give(script, event, ...first) {
        const value = call(script, event, ...first, copyOf(script.read()));
        if (value !== undefined && value !== null) script.write(value);
    }

    // ── The mouse ──────────────────────────────────────────────────────────
    // The place of a point in a layer's own units, through its parents.
    function local(layer, p) {
        const parent = layer.getParent();
        let q = parent ? local(parent, p) : p;
        const puppet = parent && layer._hook !== "" ? puppetOf(parent) : undefined, n = puppet ? puppet.hook(layer._hook) : -1;
        if (n >= 0) q = puppet.hooked(n).inverse().transformPoint(new Vec3(q.x, q.y, 0));
        const a = -layer._p.angles.z / DEG, o = layer._p.origin, s = layer._p.scale;
        const x = q.x - o.x, y = q.y - o.y;
        return new Vec3((x * Math.cos(a) - y * Math.sin(a)) / (s.x || 1e-9), (x * Math.sin(a) + y * Math.cos(a)) / (s.y || 1e-9), 0);
    }
    // A place as it would be seen without parallax, which moves layers with the mouse and away from the middle.
    function unmoved(layer, p) {
        if (!host.flat || !settings.cameraparallax) return p;
        // What hangs on something else moves with the topmost of its parents.
        for (let up = layer.getParent(), left = 32; up && left; up = up.getParent(), left--) layer = up;
        const depth = layer.parallaxDepth, amount = +settings.cameraparallaxamount || 0, by = (+settings.cameraparallaxmouseinfluence || 0) * amount;
        if (!amount || (!depth.x && !depth.y)) return p;
        const at = layer.getTransformMatrix().translation(), [w, h] = host.canvas.map((n) => n / 2), [eye] = seen || [[0, 0]];
        const s = input.cursorScreenPosition;
        const x = depth.x * ((at.x - w - eye[0]) * amount + (w - s.x) * by), y = depth.y * ((at.y - h - eye[1]) * amount + (s.y - h) * by);
        return new Vec3(p.x - x, p.y - y, 0);
    }
    function under(layer, p) {
        const q = local(layer, unmoved(layer, p)), size = layer._size, al = layer._p.alignment;
        const cx = al.includes("left") ? size.x / 2 : al.includes("right") ? -size.x / 2 : 0;
        const cy = al.includes("top") ? -size.y / 2 : al.includes("bottom") ? size.y / 2 : 0;
        return Math.abs(q.x - cx) <= size.x / 2 && Math.abs(q.y - cy) <= size.y / 2;
    }
    let over = new Set();
    let held = new Set();
    function mouse(to) {
        const [x, y] = behind(to.x, to.y);
        const moved = !to.known ? false : !input.known || x !== input.cursorWorldPosition.x || y !== input.cursorWorldPosition.y;
        if (!to.known) return;
        input.known = true;
        input.cursorWorldPosition = new Vec3(x, y, 0);
        input.cursorScreenPosition = new Vec2(to.x, host.canvas[1] - to.y);
        const at = () => input.cursorWorldPosition.copy();
        const tell = (layer, event) => {
            const e = { worldPosition: at(), localPosition: local(layer, unmoved(layer, at())), cursorWorldPosition: at() };
            layer._handlers.forEach((s) => call(s, event, e));
        };
        // From the front; a layer may keep the mouse from those behind it. A
        // hidden layer gets the mouse too: scripts show and hide themselves.
        const now = new Set();
        for (let i = layers.length - 1; i >= 0; i--) {
            const l = layers[i];
            if (l._handlers.length === 0 || !l._p.solid || !under(l, input.cursorWorldPosition)) continue;
            now.add(l);
            if (l._object.disablepropagation === true) break;
        }
        for (const l of over) if (!now.has(l)) tell(l, "cursorLeave");
        for (const l of now) if (!over.has(l)) tell(l, "cursorEnter");
        over = now;
        if (moved) for (const l of new Set([...now, ...held])) tell(l, "cursorMove");
        // Presses and releases since the last picture, in their order.
        for (const down of to.buttons) {
            input.cursorLeftDown = down;
            if (down) {
                held = new Set(now);
                for (const l of held) tell(l, "cursorDown");
            } else {
                for (const l of held) {
                    tell(l, "cursorUp");
                    if (now.has(l)) tell(l, "cursorClick");
                }
                held = new Set();
            }
        }
    }

    // A video is drawn faster or slower than it plays, so its scripts get
    // the time of the picture.
    function fakeClock(start) {
        const Real = Date;
        const now = () => start + Math.round(engine.runtime * 1000);
        global.Date = class extends Real {
            constructor(...a) { if (a.length) super(...a); else super(now()); }
            static now() { return now(); }
        };
    }

    // ── What the renderer calls ────────────────────────────────────────────
    function lookAtTheClock() {
        const d = new Date();
        engine.timeOfDay = (d.getHours() * 3600 + d.getMinutes() * 60 + d.getSeconds()) / 86400;
    }
    const take = () => { const c = JSON.stringify(changes); changes = []; return c; };

    global.__start = function (text) {
        host = JSON.parse(text);
        stored = host.stored || {};
        const color = /^-?[\d.]+ -?[\d.]+ -?[\d.]+$/;
        for (const k in host.settings) {
            const v = host.settings[k];
            engine.userProperties[k] = typeof v === "string" && color.test(v) ? new Vec3(v) : v;
        }
        if (typeof host.clock === "number") fakeClock(host.clock);
        screensaver = host.screensaver === true;
        lookAtTheClock();
        Object.assign(global, { Vec2, Vec3, Vec4, Mat3, Mat4, IMaterial, MediaPlaybackEvent, engine, input, shared, localStorage, console, thisScene: scene,
            IScene, IModelData, IEngineAnimationOptions, ICamera, CameraEvent, AnimationEvent });
        input.cursorWorldPosition = new Vec3(host.canvas[0] / 2, host.canvas[1] / 2, 0);
        const general = host.general || {};
        for (const k in SETTINGS) settings[k] = setting(k, plain(general[k])) ?? setting(k, SETTINGS[k]);
        for (const k of ["eye", "center", "up"]) camera[k] = vec3((host.camera || {})[k], camera[k]);
        camera.zoom = numbers(plain(general.zoom))[0] || 1;
        nextId = 1 + host.objects.reduce((m, o) => Math.max(m, o.id || 0), 0);
        for (const d of Array.isArray(host.globalanimations) ? host.globalanimations : []) {
            const options = (d && d.options) || {};
            if (d) sharedClocks.set(String(plain(d.id)), Object.assign(new Clock(options), { options, shared: true }));
        }
        for (const o of host.objects) {
            if (typeof o.id !== "number") o.id = nextId++;
            const l = layerOf(o);
            layers.push(l);
            byId.set(l.id, l);
        }
        for (const id in host.films || {}) films.set(+id, new Film(+id, host.films[id]));
        for (const id in host.gifs || {}) gifs.set(+id, new Gif(+id, host.gifs[id]));
        // Scripts find each other's layers, so all layers exist first.
        layers.slice().forEach(wire);
        for (const file of Object.keys(host.materials || {})) wireMaterial(file, host.materials[file]);
        wireScene(general);
        linkAnimations();
        if (host.tour) tour = new SceneCamera({ camera: "scene", paths: host.tour });
        // `shared` functions come from other scripts' first lines, so every
        // script has been loaded before the first `init`.
        for (const s of scripts.slice()) give(s, "init");
        for (const s of scripts.slice()) call(s, "applyUserProperties", engine.userProperties);
        for (const s of scripts.slice()) call(s, "applyGeneralSettings", generalSettings());
        stepCameras(0);
        puppets.forEach((p) => p.tell());
        tellPaths();
        return take();
    };

    global.__frame = function (text) {
        const now = JSON.parse(text);
        picture++;
        engine.frametime = now.dt;
        engine.runtime = now.time;
        screensaver = now.screensaver === true;
        lookAtTheClock();
        if (now.audio) {
            for (const b of buffers) {
                const [l, r] = now.audio[b.left.length];
                for (let i = 0; i < b.left.length; i++) {
                    b.left[i] = l[i];
                    b.right[i] = r[i];
                    b.average[i] = (l[i] + r[i]) / 2;
                }
            }
        }
        for (const [event, argument] of now.events || []) {
            for (const k in argument) argument[k] = unpack(argument[k]);
            for (const s of scripts.slice()) call(s, event, argument);
        }
        mouse(now.mouse);
        for (const t of timers.slice()) {
            if (t.at > engine.runtime || !timers.includes(t)) continue;
            if (t.every) t.at = engine.runtime + t.every;
            else timers = timers.filter((x) => x !== t);
            const before = current;
            current = t.owner;
            try { t.f(); } catch (e) { emit("log", `timer: ${e}`); } finally { current = before; }
        }
        films.forEach((f) => f._step(engine.frametime));
        gifs.forEach((g) => g._step(engine.frametime));
        const told = [];
        puppets.forEach((p, id) => (byId.has(id) ? told.push(...p.step(engine.frametime, (now.bones || {})[id], (now.shapes || {})[id])) : puppets.delete(id)));
        for (const [layer, e] of told) tellAnimation(layer, e);
        stepAnimations(engine.frametime);
        stepChanges(engine.frametime);
        for (const s of scripts.slice()) if (s.exports.update) give(s, "update");
        // The very first picture shows where the paths start.
        stepCameras(engine.runtime > 0 ? engine.frametime : 0);
        gifs.forEach((g) => g._tell());
        puppets.forEach((p) => p.tell());
        tellPaths();
        return take();
    };
    global.setTimeout = engine.setTimeout;
    global.setInterval = engine.setInterval;
    global.clearTimeout = global.clearInterval = clear;
})(globalThis);
