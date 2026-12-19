// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// gallery.js — draws the demo wallpapers of Discover. It runs in the page of
// the editor, whose functions it uses: `await GALLERY['Misty Mountains']()`
// gives a design. Every picture is painted here; nothing comes from elsewhere.
// The wallpapers it makes are CC0 1.0.
'use strict';
window.GALLERY = (() => {
    const W = 1920, H = 1080, WIDE = 2200; // wide pictures leave room to move
    let count = 0, seed = 1;
    const rnd = (a = 1, b) => { seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; const v = seed / 4294967296; return b === undefined ? v * a : a + v * (b - a); };
    const any = list => list[Math.floor(rnd(list.length))];
    const mk = (type, more) => layer('l' + ++count, type, more);
    const design = (layers, more) => blank(layers, { background: '#000000', ...more });

    function paint(w, h, draw) { const c = el('canvas', { width: w, height: h }); draw(c.getContext('2d'), w, h); return c; }
    async function picture(name, canvas, more) {
        const blob = await new Promise(r => canvas.toBlob(r, 'image/png'));
        const { name: asset } = await send('upload?name=' + encodeURIComponent(name.toLowerCase().replace(/ /g, '-') + '.png'), blob);
        return mk('image', { name, asset, fit: 'stretch', w: canvas.width, h: canvas.height, ...more });
    }
    const shade = (g, h, stops, from = 0) => { const s = g.createLinearGradient(0, from, 0, h); stops.forEach(([at, c]) => s.addColorStop(at, c)); return s; };
    const sky = (...stops) => picture('Sky', paint(W, H, g => { g.fillStyle = shade(g, H, stops); g.fillRect(0, 0, W, H); }), { w: W + 8, h: H + 8, locked: true });
    const glowing = (g, x, y, r, color) => { const s = g.createRadialGradient(x, y, 0, x, y, r); s.addColorStop(0, color); s.addColorStop(1, color.slice(0, 7) + '00'); g.fillStyle = s; g.fillRect(x - r, y - r, r * 2, r * 2); };
    // A wandering line, between -1 and 1.
    function wander(size, octaves = 5) {
        const waves = Array.from({ length: octaves }, (_, i) => ({ k: 2 ** i / size * rnd(0.8, 1.2) * 6.28, p: rnd(6.28), a: 0.55 ** i }));
        const all = waves.reduce((s, w) => s + w.a, 0);
        return x => waves.reduce((s, w) => s + w.a * Math.sin(x * w.k + w.p), 0) / all;
    }
    function ridge(h, base, amp, size, stops, octaves) {
        const line = wander(size, octaves);
        return paint(WIDE, h, g => {
            g.beginPath(); g.moveTo(0, h);
            for (let x = 0; x <= WIDE; x += 3) g.lineTo(x, base + line(x) * amp);
            g.lineTo(WIDE, h); g.closePath(); g.fillStyle = shade(g, h, stops, Math.max(0, base - amp)); g.fill();
        });
    }
    const ground = (name, canvas, more) => picture(name, canvas, { y: H - canvas.height / 2 + 30, ...more });
    const clock = more => mk('clock', { size: 190, weight: 300, lang: '', expose: true, ...more });
    const date = more => mk('clock', { name: T('Date', 'Дата'), size: 44, format: 'dddd, D MMMM', lang: '', expose: true, ...more });
    function pine(g, x, y, h, color) {
        g.fillStyle = color; g.fillRect(x - h * 0.02, y - h * 0.1, h * 0.04, h * 0.12);
        for (let i = 0; i < 6; i++) { const top = y - h + i * h * 0.14, wide = h * (0.07 + i * 0.035); g.beginPath(); g.moveTo(x, top); g.lineTo(x + wide * rnd(0.85, 1.15), top + h * 0.24); g.lineTo(x - wide * rnd(0.85, 1.15), top + h * 0.24); g.fill(); }
    }

    const all = {
        async 'Misty Mountains'() {
            const l = [await sky([0, '#f3c9a5'], [0.45, '#e9a9a0'], [1, '#8f7fa8'])];
            l.push(await picture('Sun', paint(700, 700, g => { glowing(g, 350, 350, 350, '#fff0d0aa'); g.fillStyle = '#fff6e2'; g.beginPath(); g.arc(350, 350, 88, 0, 7); g.fill(); }), { x: 1360, y: 400, parallax: 6 }));
            const tones = [['#c795a6', '#d9b0b0'], ['#a07a9c', '#c79fae'], ['#755f8b', '#a2829f'], ['#4b4470', '#76648c'], ['#272a4c', '#3b3b62']];
            for (let i = 0; i < 5; i++) {
                l.push(await ground('Ridge ' + (i + 1), ridge(640 - i * 70, 130, 100 - i * 6, 900 - i * 90, [[0, tones[i][0]], [1, tones[i][1]]], 6), { parallax: 10 + i * 14 }));
                if (i < 4) l.push(await picture('Mist', paint(2400, 260, g => { for (let n = 0; n < 26; n++) { g.save(); g.translate(rnd(2400), 130); g.scale(1, 0.28); glowing(g, 0, 0, rnd(200, 430), '#ffe9e026'); g.restore(); } }), { y: 640 + i * 95, anim: 'sway', speed: 12 + i * 5, amount: 90, parallax: 12 + i * 14 }));
            }
            l.push(clock({ x: 520, y: 300, color: '#ffffff', size: 180 }), date({ x: 520, y: 425 }));
            return design(l);
        },
        async 'Northern Lights'() {
            const l = [await sky([0, '#030818'], [0.6, '#0b2238'], [1, '#16394a'])];
            l.push(mk('particles', { name: 'Stars', kind: 'stars', count: 300, y: 380, h: 760, grain: 45 }));
            const curtain = (a, b, base) => paint(2400, 820, g => {
                const path = wander(1500, 3), light = wander(190, 4), high = wander(420, 4);
                for (let x = 0; x < 2400; x += 2) {
                    const edge = Math.min(1, x / 300, (2400 - x) / 300), y = base + path(x) * 110, tall = 330 + high(x) * 170, force = Math.max(0, 0.5 + light(x) * 0.8) * edge;
                    const s = g.createLinearGradient(0, y - tall, 0, y + 46); s.addColorStop(0, b + '00'); s.addColorStop(0.5, b + '66'); s.addColorStop(0.88, a + 'dd'); s.addColorStop(1, a + '00');
                    g.globalAlpha = force; g.fillStyle = s; g.fillRect(x, y - tall, 2, tall + 46);
                }
            });
            const breathe = (...v) => ({ opacity: v.map(([t, opacity]) => ({ t, opacity, e: 'in-out' })) });
            l.push(await picture('Violet light', curtain('#4b7bff', '#b04bff', 520), { y: 400, blend: 'screen', anim: 'sway', speed: 14, amount: 90, parallax: 8, keys: breathe([0, 45], [12, 90], [24, 45]) }));
            l.push(await picture('Green light', curtain('#35ffa0', '#2fb6d8', 560), { y: 420, blend: 'screen', anim: 'sway', speed: 20, amount: 70, parallax: 12, keys: breathe([0, 100], [9, 55], [17, 95], [24, 100]) }));
            l.push(await ground('Hills', ridge(330, 110, 60, 1100, [[0, '#0c2230'], [1, '#081722']], 5), { parallax: 22 }));
            l.push(await ground('Forest', paint(WIDE, 380, (g, w, h) => { const line = wander(900, 3); for (let x = -20; x < w; x += rnd(16, 40)) pine(g, x, 300 + line(x) * 30, rnd(110, 230), any(['#040d15', '#06121b', '#050f18'])); g.fillStyle = '#040d15'; g.fillRect(0, 290, w, h); }), { parallax: 38 }));
            l.push(clock({ y: 250, size: 170, color: '#e8fff6' }));
            return design(l, { format: 2, length: 24 });
        },
        async 'Neon City'() {
            const l = [await sky([0, '#0a0722'], [0.55, '#3a1152'], [0.8, '#a12a6b'], [1, '#e8566a'])];
            const row = (h, low, high, wide, body, windows, lit) => paint(WIDE, h, g => {
                for (let x = -20; x < WIDE;) {
                    const w = rnd(wide * 0.6, wide * 1.4), t = rnd(low, high), top = h - t;
                    g.fillStyle = body; g.fillRect(x, top, w + 1, t);
                    if (rnd() < 0.3) g.fillRect(x + w * 0.45, top - rnd(20, 70), 4, 70); else if (rnd() < 0.4) g.fillRect(x + w * 0.2, top - 16, w * 0.6, 16);
                    const step = wide * 0.13, tint = any(windows);
                    for (let wy = top + step; wy < h - 10; wy += step * 1.5) for (let wx = x + step * 0.7; wx < x + w - step; wx += step) if (rnd() < lit) { g.fillStyle = rnd() < 0.8 ? tint : any(windows); g.globalAlpha = rnd(0.35, 1); g.fillRect(wx, wy, step * 0.5, step * 0.75); g.globalAlpha = 1; }
                    x += w + rnd(0, wide * 0.12);
                }
            });
            l.push(await picture('Moon', paint(640, 640, g => { glowing(g, 320, 320, 320, '#ff9ac466'); g.fillStyle = '#ffd9e6'; g.beginPath(); g.arc(320, 320, 120, 0, 7); g.fill(); }), { x: 1440, y: 330, parallax: 5 }));
            l.push(await ground('Far houses', row(560, 180, 520, 110, '#4a1c63', ['#ff9fd0', '#ffc78a'], 0.2), { parallax: 12 }));
            l.push(await ground('Houses', row(580, 160, 540, 160, '#23103f', ['#5fe3ff', '#ff6ec7', '#ffd27a'], 0.34), { parallax: 28 }));
            const sign = (x, y, w, h, color, speed) => mk('shape', { name: 'Neon sign', x, y, w, h, radius: 8, fill: false, stroke: 7, strokeColor: color, glow: 34, glowColor: color, anim: 'blink', speed, amount: 22, parallax: 28 });
            l.push(sign(430, 760, 70, 210, '#35e8ff', 70), sign(1130, 800, 180, 60, '#ff4fb4', 45), sign(1680, 740, 56, 190, '#ffb13d', 90));
            l.push(await ground('Near houses', row(330, 60, 290, 250, '#0c0820', ['#5fe3ff', '#ffd27a'], 0.1), { parallax: 52 }));
            l.push(mk('particles', { name: 'Rain', kind: 'rain', count: 240, color: '#b9c8ff', opacity: 55, flow: 40 }));
            l.push(clock({ x: 560, y: 260, font: 'Bahnschrift', size: 200, color: '#ffe3f1', glow: 40, glowColor: '#ff4fb4' }));
            return design(l);
        },
        async 'Deep Ocean'() {
            const l = [await sky([0, '#2ba7b8'], [0.35, '#0f6288'], [1, '#04183a'])];
            l.push(await picture('Light from above', paint(2400, 1080, g => {
                for (let i = 0; i < 16; i++) { const x = rnd(200, 2200), w = rnd(20, 90), lean = (x - 1200) * 0.35; g.fillStyle = shade(g, 1000, [[0, '#d8fff62e'], [1, '#d8fff600']]); g.beginPath(); g.moveTo(x - w / 2, 0); g.lineTo(x + w / 2, 0); g.lineTo(x + w * 1.6 + lean, 1000); g.lineTo(x - w * 1.6 + lean, 1000); g.fill(); }
            }), { blend: 'screen', anim: 'sway', speed: 18, amount: 80 }));
            const fish = (color, size) => paint(size * 2, size, (g, w, h) => {
                g.fillStyle = color; g.beginPath(); g.moveTo(w * 0.96, h / 2); g.quadraticCurveTo(w * 0.62, h * 0.06, w * 0.26, h * 0.46); g.lineTo(w * 0.04, h * 0.14); g.quadraticCurveTo(w * 0.15, h / 2, w * 0.04, h * 0.86); g.lineTo(w * 0.26, h * 0.54); g.quadraticCurveTo(w * 0.62, h * 0.94, w * 0.96, h / 2); g.fill();
                g.beginPath(); g.moveTo(w * 0.62, h * 0.24); g.lineTo(w * 0.42, h * 0.02); g.lineTo(w * 0.44, h * 0.32); g.fill();
                g.fillStyle = '#ffffffcc'; g.beginPath(); g.arc(w * 0.82, h * 0.44, h * 0.035, 0, 7); g.fill();
            });
            l.push(await ground('Far reef', ridge(330, 130, 70, 520, [[0, '#0a3f66'], [1, '#062a50']], 5), { parallax: 14 }));
            const swim = (from, to, y, dip, late) => ({ place: [{ t: 0, x: from, y, e: 'linear' }, ...(late ? [{ t: late, x: from, y, e: 'linear' }] : []), { t: (late + 40) / 2, x: (from + to) / 2, y: y + dip, e: 'linear' }, { t: 40, x: to, y, e: 'linear' }] });
            const small = fish('#79cddb', 40);
            for (let i = 0; i < 9; i++) { const y = 400 + rnd(150), off = rnd(340); l.push(await picture('Small fish', small, { keys: swim(-60 - off, 2400 - off, y, rnd(-50, 50), 0), opacity: 85, x: -100, y })); }
            l.push(await picture('Orange fish', fish('#ff9d4d', 120), { x: -200, y: 610, keys: swim(-200, 2150, 610, -90, 6) }));
            l.push(await picture('Coral fish', fish('#ff6b7d', 84), { x: -200, y: 760, keys: swim(-160, 2100, 760, 70, 14) }));
            for (const [name, n, color, p] of [['Weed behind', 34, '#0b4a52', 26], ['Weed', 22, '#06303f', 48]])
                l.push(await ground(name, paint(WIDE, 420, (g, w, h) => {
                    g.lineCap = 'round';
                    for (let i = 0; i < n; i++) { const x = rnd(w), tall = rnd(110, 330), lean = rnd(-60, 60); g.strokeStyle = color; for (let k = 0; k < 4; k++) { g.lineWidth = rnd(7, 15); g.beginPath(); g.moveTo(x + k * 12, h); g.bezierCurveTo(x + k * 12 + lean, h - tall * 0.4, x + k * 18 - lean, h - tall * 0.7, x + k * 24 - 30 + lean * 0.6, h - tall * rnd(0.7, 1)); g.stroke(); } }
                    g.fillStyle = color; const line = wander(700, 4); g.beginPath(); g.moveTo(0, h); for (let x = 0; x <= w; x += 6) g.lineTo(x, h - 60 + line(x) * 26); g.lineTo(w, h); g.fill();
                }), { parallax: p, anim: 'sway', speed: 30, amount: 16 }));
            l.push(mk('particles', { name: 'Bubbles', kind: 'bubbles', count: 46, color: '#c9fbff', opacity: 70 }));
            l.push(clock({ y: 220, size: 160, color: '#eafffd' }));
            return design(l, { format: 2, length: 40 });
        },
        async 'Orbit'() {
            const rings = [[250, 15, 15, '#c9b6a0'], [390, 24, 30, '#f2b56b'], [560, 27, 60, '#5aa8ff'], [740, 18, 60, '#e2694a']], flat = 0.42;
            const l = [await sky([0, '#05060f'], [0.5, '#0c0d22'], [1, '#150d26'])];
            l.push(await picture('Nebula', paint(W, H, g => { for (let i = 0; i < 40; i++) glowing(g, rnd(W), 540 + rnd(-330, 330), rnd(160, 420), any(['#5b2d9012', '#1f4d9a12', '#9a2f6a0e'])); }), { w: 2200, h: 1240, blend: 'screen', parallax: 5 }));
            l.push(mk('particles', { name: 'Stars', kind: 'stars', count: 420, grain: 40, flow: 30 }));
            l.push(await picture('Orbits', paint(1700, 900, g => { g.strokeStyle = '#aab4ff30'; g.lineWidth = 1.5; for (const [r] of rings) { g.beginPath(); g.ellipse(850, 450, r, r * flat, 0, 0, 7); g.stroke(); } })));
            l.push(await picture('Sun', paint(620, 620, g => { glowing(g, 310, 310, 310, '#ffb44d77'); glowing(g, 310, 310, 150, '#ffe9b0ff'); g.fillStyle = '#fff3cf'; g.beginPath(); g.arc(310, 310, 66, 0, 7); g.fill(); }), { anim: 'pulse', speed: 30, amount: 30 }));
            for (const [r, size, lap, color] of rings) {
                const ball = paint(size * 4, size * 4, (g, w) => { const c = w / 2; glowing(g, c, c, c, color + '55'); const s = g.createRadialGradient(c - size * 0.35, c - size * 0.4, 1, c, c, size); s.addColorStop(0, '#ffffff'); s.addColorStop(0.35, color); s.addColorStop(1, '#0a0a18'); g.fillStyle = s; g.beginPath(); g.arc(c, c, size, 0, 7); g.fill(); });
                const start = rnd(6.28), place = [], parts = 40 * 60 / lap;
                for (let i = 0; i <= parts; i++) { const a = start + i * 6.283185307 / 40; place.push({ t: round(i * lap / 40, 3), x: round(960 + Math.cos(a) * r, 1), y: round(540 + Math.sin(a) * r * flat, 1), e: 'linear' }); }
                l.push(await picture('Planet', ball, { x: place[0].x, y: place[0].y, keys: { place } }));
            }
            l.push(clock({ y: 960, size: 90, color: '#dfe3ff', spacing: 8 }));
            return design(l, { format: 2, length: 60 });
        },
        async 'Synthwave'() {
            const line = 640, l = [await sky([0, '#0b0524'], [0.35, '#33105c'], [0.593, '#d13c8f'], [0.594, '#12052b'], [1, '#05020f'])];
            l.push(mk('particles', { name: 'Stars', kind: 'stars', count: 170, y: 200, h: 400 }));
            l.push(await picture('Sun', paint(900, 900, g => {
                glowing(g, 450, 450, 450, '#ff4fa055'); g.save(); g.beginPath(); g.arc(450, 450, 250, 0, 7); g.clip(); g.fillStyle = shade(g, 700, [[0, '#ffe66d'], [0.5, '#ff8a4f'], [1, '#ff2f92']], 200); g.fillRect(0, 0, 900, 900);
                g.globalCompositeOperation = 'destination-out'; g.fillStyle = '#000'; for (let i = 0; i < 8; i++) g.fillRect(0, 440 + i * 33, 900, 4 + i * 2.4); g.restore();
            }), { y: 500, parallax: 6 }));
            l.push(await picture('Hills', paint(WIDE, 240, (g, w, h) => {
                for (const [color, rim, tall, skip] of [['#2a0f52', '#8a3bd0', 210, 0], ['#160733', '#ff4fb4', 130, 1]]) {
                    g.beginPath(); g.moveTo(0, h); for (let x = 0; x <= w; x += rnd(50, 120)) { const open = Math.min(1, Math.abs(x - w / 2) / 620); g.lineTo(x, h - rnd(0.25, 1) * tall * (skip ? open : 0.35 + open * 0.65)); } g.lineTo(w, h); g.closePath(); g.fillStyle = color; g.fill(); g.strokeStyle = rim; g.lineWidth = 2; g.stroke();
                }
            }), { y: line - 120, parallax: 12 }));
            l.push(await picture('Floor', paint(W, H - line, (g, w, h) => {
                g.fillStyle = shade(g, h, [[0, '#3a0f5e'], [1, '#0a0320']]); g.fillRect(0, 0, w, h); g.strokeStyle = '#ff4fd0'; g.lineWidth = 2;
                for (let i = -22; i <= 22; i++) { g.globalAlpha = 0.75; g.beginPath(); g.moveTo(w / 2 + i * 34, 0); g.lineTo(w / 2 + i * 260, h); g.stroke(); }
            }), { y: line + (H - line) / 2, locked: true }));
            const lines = 14, lap = 14, depth = p => round(line + (H - line + 12) * p ** 2.6, 1);
            for (let i = 0; i < lines; i++) {
                const turn = round(lap * (1 - i / lines), 2), place = [], put = (t, p) => place.push({ t: round(t, 2), x: 960, y: depth(p), e: 'linear' });
                for (let t = 0; t <= lap + 1e-6; t += 0.5) { if (i && t > turn && t - 0.5 <= turn) { put(turn, 1); put(turn + 0.02, 0); } if (!(i && Math.abs(t - turn) < 0.03)) put(t, i === 0 ? t / lap : (t / lap + i / lines) % 1); }
                l.push(mk('shape', { name: 'Floor line', y: depth(i / lines), w: W, h: 3, radius: 0, color: '#ff4fd0', opacity: 80, locked: true, keys: { place } }));
            }
            l.push(mk('shape', { name: 'Horizon', y: line, w: W, h: 4, radius: 0, color: '#ffd0f0', glow: 30, glowColor: '#ff4fd0', locked: true }));
            l.push(clock({ y: 130, font: 'Bahnschrift', size: 130, color: '#fff0fb', glow: 30, glowColor: '#ff4fb4' }));
            return design(l, { format: 2, length: lap });
        },
        async 'Autumn Lake'() {
            const l = [await sky([0, '#9cc4d6'], [0.4, '#f2dcb8'], [0.56, '#f7c98d'], [1, '#c98f5e'])], shore = 620;
            const wood = paint(WIDE, 460, (g, w, h) => {
                const far = wander(1200, 5); g.fillStyle = '#b98a86'; g.beginPath(); g.moveTo(0, h); for (let x = 0; x <= w; x += 4) g.lineTo(x, 130 + far(x) * 80); g.lineTo(w, h); g.fill();
                for (const [n, low, size, colors] of [[170, 300, 46, ['#c9723a', '#d9903f', '#b4552f', '#8e5a35']], [150, 385, 64, ['#e0812e', '#c2441f', '#eab04a', '#9c3a20', '#6d4a2a']]])
                    for (let i = 0; i < n; i++) {
                        const x = rnd(w), s = rnd(size * 0.6, size * 1.3), y = low - s * 0.5; g.fillStyle = '#4a2c1d'; g.fillRect(x - 3, y, 6, h - y);
                        if (rnd() < 0.16) { pine(g, x, low + 60, s * 3.4, '#4d5a38'); continue; }
                        const c = any(colors); for (let k = 0; k < 16; k++) { g.globalAlpha = 0.85; g.fillStyle = k % 4 === 0 ? '#f3c46a' : c; g.beginPath(); g.arc(x + rnd(-s, s) * 0.7, y + rnd(-s, s), s * rnd(0.22, 0.5), 0, 7); g.fill(); } g.globalAlpha = 1;
                    }
                g.fillStyle = '#5a3a22'; g.fillRect(0, h - 12, w, 12);
            });
            l.push(await picture('Forest', wood, { y: shore - 230 }));
            l.push(await picture('Water', paint(WIDE, H - shore, (g, w, h) => {
                g.filter = 'blur(3px)'; g.save(); g.scale(1, -1); g.drawImage(wood, 0, -460); g.restore(); g.filter = 'none';
                const full = g.getImageData(0, 0, 1, 1); void full;
                g.globalCompositeOperation = 'destination-over'; g.fillStyle = shade(g, h, [[0, '#f2c893'], [1, '#a9c3cb']]); g.fillRect(0, 0, w, h); g.globalCompositeOperation = 'source-over';
                g.fillStyle = shade(g, h, [[0, '#2f3f5244'], [1, '#1d2f44cc']]); g.fillRect(0, 0, w, h);
            }), { y: shore + (H - shore) / 2 }));
            for (let i = 0; i < 3; i++) l.push(await picture('Ripples', paint(2400, 440, (g, w, h) => { for (let n = 0; n < 90; n++) { const y = rnd(h) ** 1, long = rnd(60, 300) * (0.4 + y / h); g.fillStyle = '#fff2d6'; g.globalAlpha = rnd(0.05, 0.3); g.beginPath(); g.ellipse(rnd(w), y, long / 2, 1 + y / h * 2, 0, 0, 7); g.fill(); } }), { y: shore + 235, anim: 'sway', speed: 26 + i * 15, amount: 30 + i * 22, opacity: 75 }));
            l.push(mk('particles', { name: 'Leaves', kind: 'snow', count: 46, color: '#e0702a', grain: 110, flow: 42 }), mk('particles', { name: 'Leaves', kind: 'snow', count: 26, color: '#f0b64a', grain: 85, flow: 55 }));
            l.push(clock({ y: 840, size: 170, color: '#fff6e6' }), date({ y: 955, color: '#fff6e6' }));
            return design(l);
        },
        async 'Desert Night'() {
            const l = [await sky([0, '#070b26'], [0.55, '#2b2a66'], [0.85, '#8a5487'], [1, '#d98a7a'])];
            l.push(await picture('Milky way', paint(W, 900, g => { g.translate(960, 450); g.rotate(-0.5); for (let i = 0; i < 80; i++) { g.save(); g.translate(rnd(-1200, 1200), rnd(-70, 70)); g.scale(1, 0.5); glowing(g, 0, 0, rnd(90, 260), any(['#8f9dff12', '#d6b8ff10', '#ffffff0c'])); g.restore(); } for (let i = 0; i < 900; i++) { g.fillStyle = '#fff'; g.globalAlpha = rnd(0.1, 0.7); const s = rnd(0.6, 1.9); g.fillRect(rnd(-1200, 1200), (rnd(-1, 1) + rnd(-1, 1)) * 110, s, s); } }), { y: 400, blend: 'screen', parallax: 4 }));
            l.push(mk('particles', { name: 'Stars', kind: 'stars', count: 260, y: 330, h: 660 }));
            l.push(await picture('Moon', paint(520, 520, g => { glowing(g, 260, 260, 260, '#ffe9c84d'); g.drawImage(paint(520, 520, m => { m.fillStyle = '#fff3dc'; m.beginPath(); m.arc(260, 260, 62, 0, 7); m.fill(); m.globalCompositeOperation = 'destination-out'; m.beginPath(); m.arc(288, 244, 56, 0, 7); m.fill(); }), 0, 0); }), { x: 1500, y: 260, parallax: 6 }));
            const fall = (at, x, y, gone) => ({
                place: [{ t: 0, x, y, e: 'linear' }, { t: at, x, y, e: 'linear' }, { t: at + gone, x: x - 620, y: y + 289, e: 'linear' }, { t: at + gone + 0.1, x, y, e: 'linear' }],
                opacity: [{ t: 0, opacity: 0, e: 'linear' }, { t: at, opacity: 0, e: 'out' }, { t: at + gone * 0.4, opacity: 100, e: 'in' }, { t: at + gone, opacity: 0, e: 'linear' }],
            });
            for (const [at, x, y, gone] of [[3, 1300, 90, 0.9], [11, 900, 60, 1.1], [17, 1750, 130, 0.8]]) l.push(mk('shape', { name: 'Falling star', x, y, w: 210, h: 3, radius: 2, rot: -25, color: '#ffffff', color2: '#9db4ff', gradient: 'linear', clear: true, angle: 90, opacity: 0, keys: fall(at, x, y, gone) }));
            const dune = (h, size, light, dark) => paint(WIDE, h, g => {
                const line = wander(size, 2), y = x => 95 + line(x) * 80, under = x => y(x) + 60 + 110 * Math.abs(Math.sin(x / size * 2.4 + 1));
                g.beginPath(); g.moveTo(0, h); for (let x = 0; x <= WIDE; x += 4) g.lineTo(x, y(x)); g.lineTo(WIDE, h); g.closePath(); g.fillStyle = shade(g, h, [[0, light], [1, dark]]); g.fill(); g.save(); g.clip();
                g.beginPath(); g.moveTo(0, h); for (let x = 0; x <= WIDE; x += 4) g.lineTo(x, under(x)); g.lineTo(WIDE, h); g.closePath(); g.fillStyle = dark; g.globalAlpha = 0.65; g.fill(); g.restore();
            });
            for (const [i, v] of [[460, 1300, '#8d5a78', '#5a3a68'], [360, 1000, '#6a4067', '#37254f'], [260, 1500, '#3b2549', '#170f2c']].entries()) l.push(await ground('Dune', dune(...v), { parallax: 14 + i * 18 }));
            l.push(clock({ x: 480, y: 270, size: 170, color: '#fff1e0' }), date({ x: 480, y: 385, color: '#fff1e0' }));
            return design(l, { format: 2, length: 22 });
        },
        async 'Paper Waves'() {
            const l = [await sky([0, '#fbe6cf'], [1, '#f7c9a9'])];
            l.push(await picture('Sun', paint(420, 420, g => { g.shadowColor = '#b8573066'; g.shadowBlur = 40; g.shadowOffsetY = 12; g.fillStyle = '#ef7d57'; g.beginPath(); g.arc(210, 200, 130, 0, 7); g.fill(); }), { x: 960, y: 400, parallax: 5 }));
            const colors = ['#f2a27b', '#dd7b6b', '#b55b6e', '#83476f', '#523668', '#2b2650'];
            for (const [i, color] of colors.entries()) l.push(await picture('Wave ' + (i + 1), paint(2500, 720, (g, w, h) => {
                const long = rnd(420, 700), p = rnd(6.28), tall = 34 + i * 7; g.shadowColor = '#2a103055'; g.shadowBlur = 34; g.shadowOffsetY = -10; g.fillStyle = color; g.beginPath(); g.moveTo(-60, h + 60);
                for (let x = -60; x <= w + 60; x += 5) g.lineTo(x, 110 + Math.sin(x / long * 6.28 + p) * tall + Math.sin(x / long * 2.7 + p * 2) * tall * 0.5); g.lineTo(w + 60, h + 60); g.fill();
            }), { y: 840 + i * 88, anim: 'sway', speed: 22 + (i % 3) * 13 + i * 2, amount: 100 + i * 14, parallax: 8 + i * 9 }));
            l.push(clock({ y: 180, size: 150, weight: 600, color: '#83476f' }));
            return design(l, { background: '#fbe6cf' });
        },
        async 'Pulse'() {
            const l = [await sky([0, '#03131a'], [0.5, '#06303a'], [1, '#020a12'])];
            l.push(await picture('Glow', paint(1300, 1300, g => glowing(g, 650, 650, 650, '#1fd6b84d')), { bass: 90, blend: 'screen' }));
            l.push(mk('particles', { name: 'Dust', kind: 'dust', count: 150, color: '#8ffbe6' }));
            l.push(mk('sound', { name: 'Horizon', kind: 'mirror', w: 1920, h: 420, count: 110, thickness: 42, gain: 110, color: '#1fd6b8', color2: '#2b6bff', gradient: 'linear', angle: 90, opacity: 30 }));
            l.push(mk('sound', { name: 'Outer ring', kind: 'ring', w: 980, h: 980, count: 150, thickness: 45, color: '#39f0c8', glow: 22, glowColor: '#1fd6b8', anim: 'spin', speed: 12, amount: 30, expose: true }));
            l.push(mk('shape', { name: 'Disc', shape: 'ellipse', w: 560, h: 560, color: '#06222b', color2: '#020d13', gradient: 'radial', stroke: 3, strokeColor: '#39f0c8', bass: 22 }));
            l.push(clock({ size: 170, color: '#e4fff8', bass: 12 }), date({ y: 650, size: 32, color: '#8ffbe6' }));
            return design(l, { fps: 60 });
        },
        async 'Harbour Sound'() {
            const shore = 690, l = [await sky([0, '#0a0b2b'], [0.45, '#3c1f63'], [0.638, '#e0655f'], [0.64, '#2b1747'], [1, '#070719'])];
            l.push(mk('particles', { name: 'Stars', kind: 'stars', count: 150, y: 190, h: 380 }));
            l.push(await picture('Evening glow', paint(1900, 700, g => { g.scale(1, 0.37); glowing(g, 950, 946, 940, '#ffb06a88'); }), { y: shore - 20, blend: 'screen', bass: 25 }));
            l.push(await picture('Far shore', ridge(150, 70, 40, 700, [[0, '#33184f'], [1, '#1f0f38']], 5), { y: shore - 72, parallax: 8 }));
            // Bars both ways, the lower half seen through the water.
            l.push(mk('sound', { name: 'Towers', kind: 'mirror', w: 1500, h: 860, y: shore, count: 44, thickness: 56, color: '#ffe2a0', color2: '#ff2f72', gradient: 'linear', angle: 180, glow: 24, glowColor: '#ff6a6a', expose: true }));
            l.push(await picture('Water', paint(W, H - shore, (g, w, h) => { g.fillStyle = shade(g, h, [[0, '#2b1747a8'], [1, '#070719f2']]); g.fillRect(0, 0, w, h); }), { y: shore + (H - shore) / 2 + 2, w: W + 8, h: H - shore + 4, locked: true }));
            l.push(await picture('Ripples', paint(2300, 390, (g, w, h) => { g.fillStyle = '#12092a'; for (let y = 6; y < h; y += 7 + y * 0.045) { g.globalAlpha = 0.55; for (let x = rnd(-200, 0); x < w; x += rnd(120, 420)) { g.beginPath(); g.ellipse(x, y, rnd(50, 190), 1.4 + y * 0.011, 0, 0, 7); g.fill(); } } }), { y: shore + 195, anim: 'sway', speed: 34, amount: 45 }));
            l.push(mk('shape', { name: 'Water line', y: shore, w: W, h: 3, radius: 0, color: '#ffcf9a', opacity: 70, glow: 16, glowColor: '#ff8a6a', locked: true }));
            l.push(clock({ y: 160, size: 140, color: '#ffeedd' }));
            return design(l, { fps: 60 });
        },
        async 'Cherry Blossom'() {
            const l = [await sky([0, '#2a2550'], [0.5, '#7a5a94'], [1, '#f0b3c0'])];
            l.push(await picture('Moon', paint(1000, 1000, g => { glowing(g, 500, 500, 500, '#fff0f066'); g.fillStyle = '#fff4ea'; g.beginPath(); g.arc(500, 500, 250, 0, 7); g.fill(); for (let i = 0; i < 14; i++) { const a = rnd(6.28), r = rnd(190); glowing(g, 500 + Math.cos(a) * r, 500 + Math.sin(a) * r, rnd(20, 60), '#d9c4c855'); } }), { x: 700, y: 430, parallax: 6 }));
            l.push(await ground('Far hills', ridge(340, 130, 70, 1000, [[0, '#8f6b9c'], [1, '#c48fae']], 4), { parallax: 12 }));
            l.push(await ground('Hills', ridge(230, 90, 46, 800, [[0, '#54406f'], [1, '#6d4c7c']], 4), { parallax: 24 }));
            l.push(await picture('Tree', paint(1500, 1200, g => {
                const ends = []; g.lineCap = 'round'; g.strokeStyle = '#2a1a30';
                const grow = (x, y, a, long, wide) => { const x2 = x + Math.cos(a) * long, y2 = y + Math.sin(a) * long; g.lineWidth = wide; g.beginPath(); g.moveTo(x, y); g.quadraticCurveTo((x + x2) / 2 + rnd(-12, 12), (y + y2) / 2 + rnd(-12, 12), x2, y2); g.stroke(); if (wide < 8) ends.push([x2, y2]); if (wide < 2) return; const n = wide > 24 ? 2 : any([2, 2, 3]); for (let i = 0; i < n; i++) grow(x2, y2, a + (i - (n - 1) / 2) * rnd(0.5, 0.85) + rnd(-0.12, 0.12) + (Math.cos(a) > 0.3 ? -0.1 : 0), long * rnd(0.72, 0.88), wide * 0.66); };
                grow(1230, 1200, -1.85, 235, 52);
                for (const pass of [0, 1, 2]) for (const [x, y] of ends) for (let k = 0; k < 4; k++) { g.globalAlpha = rnd(0.55, 0.95); g.fillStyle = [['#c76a95', '#b85a88'], ['#ee9dbb', '#e889ad'], ['#ffd3df', '#ffc0d2', '#fff0f4']][pass][Math.floor(rnd(2))]; g.beginPath(); g.arc(x + rnd(-26, 26), y + rnd(-22, 22) - pass * 5, rnd(4, 14 - pass * 3), 0, 7); g.fill(); }
            }), { x: 1300, y: 560, parallax: 34 }));
            l.push(mk('particles', { name: 'Petals', kind: 'snow', count: 90, color: '#ffc9d8', grain: 75, flow: 38 }));
            l.push(clock({ x: 700, y: 420, size: 150, color: '#5b3f6e', weight: 400, parallax: 6 }));
            return design(l);
        },
        async 'Lava Lamp'() {
            const l = [await sky([0, '#2a0a3a'], [0.5, '#5a1248'], [1, '#14061f'])], lap = 48;
            const colors = ['#ff5a3c', '#ff8a2a', '#ff3d78', '#ffb648', '#e8347a', '#ff6a4d', '#ffa03c', '#ff4b5c'];
            for (const [i, color] of colors.entries()) {
                const size = rnd(420, 860), x = 160 + i * 230, up = rnd(120, 360), down = rnd(760, 1010), high = i % 2, at = round(rnd(17, 31), 1);
                const ball = paint(400, 400, g => { const s = g.createRadialGradient(200, 200, 0, 200, 200, 200); s.addColorStop(0, color + 'ff'); s.addColorStop(0.45, color + 'd0'); s.addColorStop(0.75, color + '48'); s.addColorStop(1, color + '00'); g.fillStyle = s; g.fillRect(0, 0, 400, 400); });
                const y1 = high ? up : down, y2 = high ? down : up;
                l.push(await picture('Drop', ball, { x, y: y1, w: round(size), h: round(size), blend: i % 3 === 0 ? 'screen' : 'source-over', parallax: 6 + i * 2, keys: {
                    place: [{ t: 0, x, y: y1, e: 'in-out' }, { t: at, x: x + rnd(-120, 120), y: y2, e: 'in-out' }, { t: lap, x, y: y1, e: 'linear' }],
                    size: [{ t: 0, w: size, h: size, e: 'in-out' }, { t: at / 2, w: size * 0.82, h: size * 1.28, e: 'in-out' }, { t: at, w: size * 1.1, h: size * 0.92, e: 'in-out' }, { t: (at + lap) / 2, w: size * 0.84, h: size * 1.25, e: 'in-out' }, { t: lap, w: size, h: size, e: 'linear' }],
                } }));
            }
            l.push(clock({ size: 210, color: '#fff3ea' }));
            return design(l, { format: 2, length: lap });
        },
        async 'Night Courier'() {
            const l = [await sky([0, '#02030c'], [0.6, '#0a1030'], [1, '#13204a'])], lap = 20;
            l.push(await picture('Nebula', paint(W, H, g => { for (let i = 0; i < 46; i++) { const x = rnd(W); glowing(g, x, 620 - x * 0.28 + rnd(-170, 170), rnd(120, 330), any(['#2b6fa814', '#6a3fb012', '#1fb0a80e'])); } }), { w: 2160, h: 1215, blend: 'screen', parallax: 4 }));
            l.push(mk('particles', { name: 'Stars', kind: 'stars', count: 380, y: 400, h: 800, grain: 45 }));
            // The night side of a planet: only its upper edge is seen.
            const cx = WIDE / 2, r = 2300, ball = (g, k = r) => { g.beginPath(); g.arc(cx, 70 + r, k, 0, 7); };
            l.push(await picture('Planet', paint(WIDE, 480, (g, w, h) => {
                const air = g.createRadialGradient(cx, 70 + r, r - 6, cx, 70 + r, r + 70); air.addColorStop(0, '#8fe6ffcc'); air.addColorStop(0.25, '#3f9dff66'); air.addColorStop(1, '#2b5cff00'); g.fillStyle = air; ball(g, r + 70); g.fill();
                g.save(); ball(g); g.clip(); g.fillStyle = shade(g, h, [[0, '#2c6fa8'], [0.22, '#123a68'], [1, '#050d22']], 70); g.fillRect(0, 0, w, h);
                for (let i = 0; i < 9; i++) { const x = rnd(w), y = rnd(170, h), edge = wander(260, 5), s = rnd(130, 300); g.fillStyle = '#0a1a2c'; g.globalAlpha = 0.75; g.beginPath(); for (let a = 0; a < 6.28; a += 0.05) { const q = s * (1 + edge(a * 160) * 0.45); g.lineTo(x + Math.cos(a) * q, y + Math.sin(a) * q * 0.3); } g.fill();
                    for (let k = 0; k < 8; k++) { const tx = x + rnd(-0.6, 0.6) * s, ty = y + rnd(-0.16, 0.16) * s; g.globalAlpha = 0.9; glowing(g, tx, ty, 26, '#ffb85a40'); for (let n = 0; n < 34; n++) { g.globalAlpha = rnd(0.3, 1); g.fillStyle = any(['#ffd08a', '#ffe6b8', '#ffab52']); g.fillRect(tx + rnd(-1, 1) * rnd(34), ty + rnd(-1, 1) * rnd(11), rnd(1, 2.6), rnd(1, 2)); } } }
                g.globalAlpha = 1; const rim = g.createRadialGradient(cx, 70 + r, r - 90, cx, 70 + r, r); rim.addColorStop(0, '#9fe9ff00'); rim.addColorStop(1, '#b8f2ffaa'); g.fillStyle = rim; g.fillRect(0, 0, w, h); g.restore();
            }), { y: H - 225, parallax: 10 }));
            l.push(await picture('Clouds', paint(2400, 420, g => { for (let i = 0; i < 70; i++) { const x = rnd(2400), y = 130 + ((x - 1200) / 1200) ** 2 * 250 + rnd(0, 250); g.save(); g.translate(x, y); g.rotate((x - 1200) / 2600); g.scale(1, 0.12); glowing(g, 0, 0, rnd(70, 240), '#bfe4ff30'); g.restore(); } }), { y: H - 190, anim: 'sway', speed: 10, amount: 100, parallax: 12 }));
            // Sparks of dust fly past.
            for (let i = 0; i < 10; i++) { const y = rnd(90, 700), at = rnd(0.5, lap - 2), fast = rnd(0.5, 1.1), w = rnd(90, 260); l.push(mk('shape', { name: 'Dust', x: 2300, y, w, h: rnd(1.5, 3), radius: 1, color: '#d7f3ff', color2: '#8fc8ff', gradient: 'linear', angle: 90, clear: true, opacity: rnd(30, 70), keys: { place: [{ t: 0, x: 2300, y, e: 'linear' }, { t: round(at, 2), x: 2300, y, e: 'linear' }, { t: round(at + fast, 2), x: -300, y, e: 'linear' }, { t: round(at + fast + 0.05, 2), x: -300, y: -300, e: 'linear' }, { t: round(at + fast + 0.1, 2), x: 2300, y: -300, e: 'linear' }, { t: lap, x: 2300, y, e: 'linear' }] } })); }
            // The ship and its fire move together.
            const path = [[0, 0, 0], [5, 46, -30], [10, 10, -52], [15, -44, -18], [20, 0, 0]], along = (x, y) => ({ x, y, keys: { place: path.map(([t, dx, dy]) => ({ t, x: x + dx, y: y + dy, e: 'in-out' })) } });
            const fire = (long, tall, a, b) => paint(long, tall, (g, w, h) => { const s = g.createLinearGradient(w, 0, 0, 0); s.addColorStop(0, '#ffffff'); s.addColorStop(0.12, a); s.addColorStop(0.5, b + '99'); s.addColorStop(1, b + '00'); g.filter = 'blur(5px)'; g.fillStyle = s; g.beginPath(); g.moveTo(w - 8, h * 0.28); g.quadraticCurveTo(w * 0.55, h * 0.2, 10, h / 2); g.quadraticCurveTo(w * 0.55, h * 0.8, w - 8, h * 0.72); g.fill(); });
            const flame = fire(420, 70, '#a8fbff', '#2fa8ff'), thin = fire(250, 46, '#c9fdff', '#37d6ff');
            const px = 1010, py = 470;
            for (const [dy, dx] of [[-44, -455], [40, -470]]) { l.push(await picture('Fire', flame, { ...along(px + dx, py + dy), blend: 'screen', anim: 'blink', speed: 200, amount: 22 })); l.push(await picture('Fire', thin, { ...along(px + dx + 78, py + dy), blend: 'screen', anim: 'blink', speed: 160, amount: 34 })); }
            l.push(await picture('Ship', paint(820, 420, g => {
                g.translate(410, 210); g.lineJoin = 'round';
                const part = (stops, y1, y2, draw) => { const s = g.createLinearGradient(0, y1, 0, y2); stops.forEach(([a, c]) => s.addColorStop(a, c)); g.fillStyle = s; g.beginPath(); draw(); g.closePath(); g.fill(); };
                const metal = [[0, '#e9eef8'], [0.45, '#9aa6c2'], [1, '#39435f']], dark = [[0, '#5d6988'], [1, '#1c2338']];
                // Far wing, tail, two engines, body, near wing.
                part(dark, -150, -40, () => { g.moveTo(40, -42); g.lineTo(-110, -150); g.lineTo(-190, -150); g.lineTo(-120, -42); });
                part(metal, -160, -40, () => { g.moveTo(-120, -48); g.lineTo(-235, -165); g.lineTo(-285, -165); g.lineTo(-240, -44); });
                g.fillStyle = '#ff7a4d'; g.beginPath(); g.moveTo(-222, -152); g.lineTo(-235, -165); g.lineTo(-285, -165); g.lineTo(-281, -152); g.fill();
                for (const y of [-44, 40]) { part(dark, y - 30, y + 30, () => g.roundRect(-345, y - 27, 190, 54, 20)); part(metal, y - 27, y + 27, () => g.roundRect(-318, y - 27, 140, 54, 14)); g.fillStyle = '#9ff6ff'; g.beginPath(); g.ellipse(-343, y, 7, 19, 0, 0, 7); g.fill(); g.fillStyle = '#20283e'; g.fillRect(-250, y - 27, 7, 54); g.fillRect(-232, y - 27, 4, 54); }
                part(metal, -62, 66, () => { g.moveTo(392, 14); g.bezierCurveTo(300, -38, 190, -62, 40, -62); g.lineTo(-230, -52); g.quadraticCurveTo(-262, 0, -230, 50); g.lineTo(60, 60); g.bezierCurveTo(220, 60, 320, 44, 392, 14); });
                g.save(); g.beginPath(); g.moveTo(392, 14); g.bezierCurveTo(300, -38, 190, -62, 40, -62); g.lineTo(-230, -52); g.quadraticCurveTo(-262, 0, -230, 50); g.lineTo(60, 60); g.bezierCurveTo(220, 60, 320, 44, 392, 14); g.clip();
                g.fillStyle = '#ff7a4d'; g.beginPath(); g.moveTo(-260, 8); g.lineTo(250, 8); g.lineTo(400, 16); g.lineTo(240, 24); g.lineTo(-260, 24); g.fill();
                g.strokeStyle = '#2a334d88'; g.lineWidth = 2; for (const x of [-190, -110, -20, 70]) { g.beginPath(); g.moveTo(x, -70); g.lineTo(x - 12, 70); g.stroke(); } g.fillStyle = '#0000002e'; g.fillRect(-270, 34, 680, 40); g.restore();
                part([[0, '#8fe9ff'], [0.5, '#1d5f92'], [1, '#0b2342']], -56, -6, () => { g.moveTo(268, -18); g.bezierCurveTo(220, -44, 170, -54, 112, -54); g.quadraticCurveTo(102, -26, 124, -10); g.lineTo(236, -6); });
                g.fillStyle = '#ffffff99'; g.beginPath(); g.moveTo(232, -29); g.quadraticCurveTo(180, -48, 126, -48); g.lineTo(124, -42); g.quadraticCurveTo(180, -42, 222, -26); g.fill();
                for (let i = 0; i < 6; i++) { g.fillStyle = '#ffe9a8'; g.beginPath(); g.arc(70 - i * 34, -24, 6, 0, 7); g.fill(); }
                part([[0, '#c3cde2'], [0.6, '#6f7c9c'], [1, '#2a334d']], 34, 175, () => { g.moveTo(70, 36); g.lineTo(-90, 172); g.lineTo(-205, 176); g.lineTo(-150, 36); });
                g.fillStyle = '#ff7a4d'; g.beginPath(); g.moveTo(-72, 157); g.lineTo(-90, 172); g.lineTo(-205, 176); g.lineTo(-199, 160); g.fill(); g.strokeStyle = '#2a334d99'; g.beginPath(); g.moveTo(0, 48); g.lineTo(-130, 160); g.stroke();
            }), along(px, py)));
            l.push(mk('shape', { name: 'Lamp', shape: 'ellipse', w: 11, h: 11, color: '#ff5050', glow: 26, glowColor: '#ff3030', anim: 'blink', speed: 110, amount: 60, ...along(px - 150, py + 172) }));
            l.push(clock({ x: 400, y: 210, font: 'Bahnschrift', size: 150, color: '#e6f6ff' }), date({ x: 400, y: 310, color: '#a9c8e6', size: 38 }));
            return design(l, { format: 2, length: lap });
        },
    };
    return Object.fromEntries(Object.entries(all).map(([name, make], i) => [name, () => { count = 0; seed = 7919 * (i + 3); return make(); }]));
})();
// When the picture for the list is taken, in seconds.
window.GALLERY_MOMENT = { 'Northern Lights': 9, 'Deep Ocean': 21, 'Orbit': 8, 'Synthwave': 3.3, 'Desert Night': 3.5, 'Night Courier': 7, 'Lava Lamp': 12 };
window.GALLERY_ABOUT = {
    'Misty Mountains': 'Mountains at dawn with drifting mist. The layers follow the mouse.',
    'Northern Lights': 'Green and violet lights breathe over a dark forest.',
    'Neon City': 'A rainy city at dusk with blinking neon signs.',
    'Deep Ocean': 'Fish, weed and bubbles under rays of light.',
    'Orbit': 'Four planets on their way around a small sun.',
    'Synthwave': 'A striped sun over an endless neon grid.',
    'Autumn Lake': 'An autumn forest mirrored in a quiet lake, with falling leaves.',
    'Desert Night': 'Dunes under the Milky Way. Wait for the falling stars.',
    'Paper Waves': 'Calm waves cut from coloured paper.',
    'Pulse': 'A ring and a horizon that follow your music.',
    'Harbour Sound': 'Towers of light over the water rise with your music.',
    'Cherry Blossom': 'Petals fall from a cherry tree in front of the full moon.',
    'Night Courier': 'A small courier ship glides over the night side of a planet.',
    'Lava Lamp': 'Warm drops rise and sink slowly.',
};
