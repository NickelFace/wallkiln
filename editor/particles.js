// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// particles.js — paths that layers follow, and particles of one's own. It goes
// into the wallpaper between effects.js and player.js.
'use strict';

// A path is a list of points { x, y, ix, iy, ox, oy }: the place in the box of its layer, from -0.5 to 0.5, and
// the two handles beside it, as far as they are from the point.
class WallKilnWay {
    static MOST = 200; // points
    static FINE = 24; // straight pieces between two points
    // The path as short straight pieces, in a box of w x h, with the way done up to each.
    constructor(points, closed, w, h) {
        const n = v => typeof v === 'number' && isFinite(v) ? v : 0;
        const all = (Array.isArray(points) ? points : []).slice(0, WallKilnWay.MOST).map(p => ({ x: n(p.x) * w, y: n(p.y) * h, ix: (n(p.x) + n(p.ix)) * w, iy: (n(p.y) + n(p.iy)) * h, ox: (n(p.x) + n(p.ox)) * w, oy: (n(p.y) + n(p.oy)) * h }));
        this.closed = !!closed && all.length > 1; this.line = []; this.long = 0;
        const add = (x, y) => { const last = this.line[this.line.length - 1]; if (last) { const d = Math.hypot(x - last.x, y - last.y); if (!d) return; this.long += d; } this.line.push({ x, y, d: this.long }); };
        if (all.length) add(all[0].x, all[0].y);
        for (let i = 0; i < all.length - (this.closed ? 0 : 1); i++) {
            const a = all[i], b = all[(i + 1) % all.length], straight = a.ox === a.x && a.oy === a.y && b.ix === b.x && b.iy === b.y, f = straight ? 1 : WallKilnWay.FINE;
            for (let k = 1; k <= f; k++) { const t = k / f, u = 1 - t, A = u * u * u, B = 3 * u * u * t, C = 3 * u * t * t, E = t * t * t; add(A * a.x + B * a.ox + C * b.ix + E * b.x, A * a.y + B * a.oy + C * b.iy + E * b.y); }
        }
    }
    // Where one is after a part of the way, 0 to 1, and how it is turned there. Beyond the ends it begins anew.
    at(part) {
        const line = this.line; if (!line.length) return { x: 0, y: 0, rot: 0 }; if (line.length < 2) return { ...line[0], rot: 0 };
        const d = (part >= 0 && part <= 1 ? part : (part % 1 + 1) % 1) * this.long;
        let low = 1, high = line.length - 1; while (low < high) { const m = low + high >> 1; if (line[m].d < d) low = m + 1; else high = m; }
        const a = line[low - 1], b = line[low], k = (d - a.d) / (b.d - a.d);
        return { x: a.x + (b.x - a.x) * k, y: a.y + (b.y - a.y) * k, rot: Math.atan2(b.y - a.y, b.x - a.x) };
    }
}

// Particles are not remembered from frame to frame: where each one is follows from the time alone.
class WallKilnParticles {
    static MOST = 2000; // drawn at once, with those that come from others
    static or(v, other) { return v == null ? other : +v; }
    static of(player, l) {
        const or = WallKilnParticles.or, m = player.ready(l.asset), tints = +l.tints || 1;
        const c = { l, m, life: Math.max(0.2, or(l.life, 6)), v: or(l.flow, 50) * 3, grain: or(l.grain, 50) / 50, way: or(l.dir, 0) * Math.PI / 180, wide: or(l.spread, 40) * Math.PI / 180, fall: or(l.fall, 0) * 3, turn: or(l.turn, 0) / 50,
            vary: Math.max(0, Math.min(1, or(l.vary, 50) / 100)), slow: Math.max(0, or(l.slow, 0)) / 25, swirl: or(l.swirl, 0), grow: or(l.sizeEnd, 100) / 100, trail: Math.max(0, or(l.trail, 0)) / 1000, floor: l.floor === 'stop' || l.floor === 'bounce' ? l.floor : '', h: l.h,
            cols: Math.max(1, l.cols | 0 || 1), rows: Math.max(1, l.rows | 0 || 1), colour: player.value(l, 'color') || '#fff', shades: null };
        if (tints > 1) c.shades = WallKilnParticles.shades([c.colour, l.tint2 || '#ff8800', l.tint3 || '#ff0000'].slice(0, tints));
        return c;
    }
    // Colours from the first to the last, in 33 steps.
    static shades(list) {
        const rgb = list.map(c => [1, 3, 5].map(i => parseInt(c.slice(i, i + 2), 16) || 0));
        return Array.from({ length: 33 }, (_, i) => { const t = i / 32 * (rgb.length - 1), a = Math.min(rgb.length - 2, Math.floor(t)), k = t - a; return 'rgb(' + rgb[a].map((v, j) => Math.round(v + (rgb[a + 1][j] - v) * k)).join(',') + ')'; });
    }
    // Where a particle is at an age, from where it began.
    static move(c, j, age, x, y, rnd) {
        const go = c.way + (rnd(j, 4) - 0.5) * c.wide, fast = c.v * (1 - c.vary + c.vary * rnd(j, 5)), k = c.slow;
        const run = t => k ? (1 - Math.exp(-k * t)) / k : t, sink = t => k ? c.fall * (t - run(t)) / k : c.fall * t * t / 2;
        let t = age, down = null;
        if (c.floor && y <= c.h) {
            // It meets the lower edge, a few times when it bounces.
            let vy = -Math.cos(go) * fast, from = y, begun = 0; const speed = t => k ? vy * Math.exp(-k * t) + c.fall * run(t) : vy + c.fall * t, at = t => from + vy * run(t) + sink(t);
            for (let n = 0; ; n++) {
                const left = age - begun; if (at(left) < c.h) { down = at(left); break; }
                let low = vy < 0 && c.fall > 0 ? Math.min(left, k ? Math.log(1 - vy * k / c.fall) / k : -vy / c.fall) : 0, high = left;
                for (let i = 0; i < 16; i++) { const m = (low + high) / 2; if (at(m) < c.h) low = m; else high = m; }
                const hit = speed(high); begun += high; from = c.h; vy = -hit * 0.6;
                if (c.floor === 'stop' || hit < 25 || n > 7) { down = c.h; t = Math.min(age, begun); break; }
            }
        }
        x += Math.sin(go) * fast * run(t);
        if (down == null) y += -Math.cos(go) * fast * run(age) + sink(age); else y = down;
        if (c.swirl) {
            const s = c.swirl * Math.min(1, t / 0.8), p = rnd(j, 7) * 6.28, q = rnd(j, 8) * 6.28;
            x += s * (Math.sin(t * 1.7 + p) - Math.sin(p) + 0.5 * (Math.sin(t * 3.9 + q) - Math.sin(q))); if (down == null) y += s * (Math.sin(t * 1.3 + q) - Math.sin(q) + 0.5 * (Math.sin(t * 3.1 + p) - Math.sin(p)));
        }
        return [x, y];
    }
    static begin(player, l, j, rnd) {
        const a = rnd(j, 2), b = rnd(j, 3), w = l.w, h = l.h, from = l.from;
        if (from === 'middle') return [w / 2, h / 2]; if (from === 'top') return [a * w, 0]; if (from === 'bottom') return [a * w, h]; if (from === 'left') return [0, b * h]; if (from === 'right') return [w, b * h];
        if (from === 'ring') return [w / 2 + Math.cos(a * 6.2832) * w * 0.35, h / 2 + Math.sin(a * 6.2832) * h * 0.35];
        if (from === 'path') { const way = player.wayOf(l.fromPath); if (way) { const p = WallKilnPlayer.within(player.placed, way.at(a)); return [p.x + w / 2, p.y + h / 2]; } }
        if (from === 'picture') { const seen = player.spotsOf(l.fromAsset); if (seen && seen.length) { const s = seen[Math.floor(a * seen.length)]; return [(s[0] + b) / 64 * w, (s[1] + rnd(j, 9)) / 64 * h]; } }
        return [a * w, b * h];
    }
    static one(g, c, i, j, age, x, y, rnd, put, base) {
        const part = age / c.life, l = c.l, near = 0.5 + 0.5 * rnd(i, 6), big = c.grain * near * (1 + (c.grow - 1) * part), [px, py] = put(...WallKilnParticles.move(c, j, age, x, y, rnd));
        g.globalAlpha = base * (l.fade === false ? 1 : Math.min(1, part * 8, (1 - part) * 3));
        if (c.shades) g.fillStyle = g.strokeStyle = c.shades[Math.min(32, Math.floor(part * 33))];
        if (c.trail) {
            const alpha = g.globalAlpha, back = Math.min(age, c.trail); let [ax, ay] = [px, py]; g.lineWidth = Math.max(0.5, 10 * big);
            for (let n = 1; n <= 6; n++) { const [bx, by] = put(...WallKilnParticles.move(c, j, age - back * n / 6, x, y, rnd)); g.globalAlpha = alpha * (1 - n / 7) * 0.7; g.beginPath(); g.moveTo(ax, ay); g.lineTo(bx, by); g.stroke(); ax = bx; ay = by; }
            g.globalAlpha = alpha;
        }
        const m = c.m; if (!m) { g.beginPath(); g.arc(px, py, Math.max(0, 5 * big), 0, 7); g.fill(); return; }
        const mw = (m.naturalWidth || m.width) / c.cols, mh = (m.naturalHeight || m.height) / c.rows, s = 70 * big / Math.max(mw, mh), all = c.cols * c.rows;
        g.save(); g.translate(px, py); g.rotate((c.turn ? rnd(j, 2) * 7 : 0) + c.turn * age * (rnd(j, 5) > 0.5 ? 1 : -1));
        if (all < 2) g.drawImage(m, -mw * s / 2, -mh * s / 2, mw * s, mh * s);
        else { const cell = Math.min(all - 1, Math.floor((l.cells === 'any' ? rnd(j, 10) : part) * all)); g.drawImage(m, cell % c.cols * mw, Math.floor(cell / c.cols) * mh, mw, mh, -mw * s / 2, -mh * s / 2, mw * s, mh * s); }
        g.restore();
    }
    static draw(player, g, l, n, rnd, put, base) {
        const or = WallKilnParticles.or, c = WallKilnParticles.of(player, l), wait = Math.max(0, or(l.wait, 0)), period = c.life + wait, beat = Math.max(0, Math.min(1, or(l.onBass, 0) / 100));
        const next = l.onDeath ? player.layers.find(o => o.id === l.onDeath && o.id !== l.id && o.type === 'particles' && o.kind === 'own') : null, d = next && WallKilnParticles.of(player, player.now(next)), many = Math.max(1, Math.min(40, or(l.deathCount, 8)));
        const said = (i, j, born) => !beat || rnd(j, 11) < 1 - beat + beat * player.bassAt(born), number = (i, round) => i + (round % 991) * 1013;
        let left = WallKilnParticles.MOST;
        for (let i = 0; i < n; i++) {
            const whole = player.time / period + (l.burst ? 0 : rnd(i, 1)), round = Math.floor(whole), age = wait ? (whole - round) * period : (whole - round) * c.life;
            if (age <= c.life) { const j = number(i, round); if (said(i, j, player.time - age)) { WallKilnParticles.one(g, c, i, j, age, ...WallKilnParticles.begin(player, l, j, rnd), rnd, put, base); left--; } }
            if (!d) continue;
            // What came of those that are gone.
            for (let r = round, k = 0; k < 40 && left > 0 && !(l.burst && r < 0); r--, k++) {
                const since = (whole - r) * period - c.life; if (since < 0) continue; if (since > d.life) break;
                const j = number(i, r); if (!said(i, j, player.time - since - c.life)) continue;
                const [x, y] = WallKilnParticles.move(c, j, c.life, ...WallKilnParticles.begin(player, l, j, rnd), rnd);
                if (!d.shades) g.fillStyle = g.strokeStyle = d.colour;
                for (let q = 0; q < many && left > 0; q++, left--) WallKilnParticles.one(g, d, i * 41 + q, j * 41 + q + 7, since, x, y, rnd, put, base);
                if (!c.shades) g.fillStyle = g.strokeStyle = c.colour;
            }
        }
    }
}
