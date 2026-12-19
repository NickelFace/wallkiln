// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Draws a wallpaper made in WallKiln's editor: the same code in the editor and
// on the desktop, so both look alike. A design is
//   { format, width, height, background, fps, length, layers: [ { id, type, … } ] }
// with the first layer at the back; x and y are a layer's middle. Format 2 has
// more: a layer may have keyframes,
//   keys: { place: [ { t, x, y, e }, … ], size: […], rot: […], opacity: […], color: […] }
// each with its time in seconds, the values it sets, and how the way to the
// next one goes (e). They repeat after `length` seconds. `group` and
// `groups` are for the editor only.
'use strict';
class WallKilnPlayer {
    constructor(canvas, design, options) {
        this.canvas = canvas;
        this.g = canvas.getContext('2d');
        this.options = options || {};
        this.media = new Map(); // asset name → image or video element
        this.fonts = new Map();
        this.levels = new Array(128).fill(0);
        this.heard = new Array(128).fill(0);
        this.bass = 0;
        this.mouse = { x: 0, y: 0 };
        this.look = { x: 0, y: 0 };
        this.paused = false;
        this.frame = 0;
        this.timer = 0;
        this.last = 0;
        this.start = performance.now();
        this.user = {}; // values from the wallpaper's settings
        this.at = 0; // seconds into the keyframes
        this.playing = !this.options.editing;
        this.set(design);
    }

    set(design) {
        this.design = design;
        const used = new Set();
        for (const l of design.layers) {
            if (l.asset) { used.add(l.asset); this.load(l); }
            if (l.fontAsset) this.loadFont(l.fontAsset);
        }
        for (const [name, m] of this.media) if (!used.has(name)) {
            if (m.pause) { m.pause(); m.removeAttribute('src'); m.load(); }
            this.media.delete(name);
        }
        this.wake();
    }

    url(name) { return (this.options.assets || 'assets/') + encodeURIComponent(name) + (this.options.version || ''); }

    load(l) {
        let m = this.media.get(l.asset);
        if (!m) {
            if (l.type === 'video') {
                m = document.createElement('video');
                m.loop = true; m.playsInline = true; m.preload = 'auto';
                m.muted = !!this.options.editing;
                m.onloadeddata = () => this.wake();
            } else {
                m = new Image();
                m.onload = () => this.wake();
            }
            m.onerror = () => { m.failed = true; this.wake(); };
            m.src = this.url(l.asset);
            this.media.set(l.asset, m);
        }
        if (l.type === 'video') {
            m.volume = Math.max(0, Math.min(1, (l.volume == null ? 0 : l.volume) / 100));
            m.playbackRate = Math.max(0.1, Math.min(4, (l.rate || 100) / 100));
            if (!this.paused) m.play().catch(() => {});
        }
    }

    loadFont(name) {
        if (this.fonts.has(name)) return;
        const family = 'wk-' + name.replace(/[^a-z0-9]/gi, '-');
        this.fonts.set(name, family);
        const face = new FontFace(family, 'url("' + this.url(name) + '")');
        face.load().then(f => { document.fonts.add(f); this.wake(); }).catch(() => {});
    }

    // ── Values the user of the wallpaper changed ──
    value(l, name) {
        const v = this.user[l.id + '_' + name];
        return v === undefined ? l[name] : v;
    }
    applyProperties(p) {
        for (const name in p) {
            const v = p[name] && p[name].value;
            if (v == null) continue;
            if (name.endsWith('_color')) {
                const c = String(v).trim().split(/\s+/).map(Number);
                if (c.length === 3 && c.every(isFinite))
                    this.user[name] = '#' + c.map(n => Math.round(Math.max(0, Math.min(1, n)) * 255).toString(16).padStart(2, '0')).join('');
            } else if (name.endsWith('_visible')) this.user[name] = v === true || v === 'true' || v === 1;
            else if (name.endsWith('_text')) this.user[name] = String(v);
        }
        this.wake();
    }

    // ── Time ──
    shown(l) { return this.value(l, 'visible') !== false; }
    moves() {
        if (this.options.editing && this.playing) return true;
        return this.design.layers.some(l => this.shown(l) && (['video', 'particles', 'sound'].includes(l.type) ||
            (l.anim && l.anim !== 'none') || l.bass > 0 || (l.keys && this.playing))) ||
            (Math.abs(this.look.x - this.mouse.x) + Math.abs(this.look.y - this.mouse.y) > 0.002 && this.design.layers.some(l => l.parallax));
    }
    // Draw soon; goes on by itself while something moves.
    wake() { if (!this.frame && !this.paused) this.frame = requestAnimationFrame(t => this.tick(t)); }
    tick(now) {
        this.frame = 0;
        if (this.paused) return;
        const step = 1000 / (this.design.fps === 60 ? 60 : 30);
        const moving = this.moves();
        if (now - this.last >= step - 4 || !moving) this.draw(now);
        clearTimeout(this.timer);
        if (moving) this.wake();
        else if (this.design.layers.some(l => l.type === 'clock' || l.type === 'analog'))
            this.timer = setTimeout(() => this.wake(), 1003 - Date.now() % 1000);
    }
    setPaused(p) {
        this.paused = !!p;
        for (const m of this.media.values()) if (m.pause) p ? m.pause() : m.play().catch(() => {});
        if (!p) this.wake();
    }

    resize(w, h) { this.canvas.width = Math.max(1, w); this.canvas.height = Math.max(1, h); this.draw(performance.now()); this.wake(); }

    // ── Drawing ──
    draw(now) {
        const since = Math.max(0, now - this.last); // also when the browser draws seldom
        const passed = Math.min(200, Math.max(1, now - this.last));
        this.last = now;
        this.time = (now - this.start) / 1000;
        // On the desktop the keyframes follow the clock; in the editor they run when played.
        const length = this.length();
        if (!this.options.editing) this.at = this.time % length;
        else if (this.playing) this.at = (this.at + since / 1000) % length;
        const keep = Math.exp(-passed / 60);
        let low = 0;
        for (let i = 0; i < 128; i++) {
            const v = Math.max(0, Math.min(1.5, +this.heard[i] || 0));
            this.levels[i] = v + (this.levels[i] - v) * keep;
            if (i % 64 < 8) low += this.levels[i] / 16;
        }
        this.bass += (Math.min(1, low) - this.bass) * 0.35;
        for (const k of ['x', 'y']) this.look[k] += (this.mouse[k] - this.look[k]) * Math.min(1, passed / 180);

        const g = this.g, W = this.canvas.width, H = this.canvas.height, d = this.design;
        g.setTransform(1, 0, 0, 1, 0, 0);
        g.globalAlpha = 1; g.globalCompositeOperation = 'source-over'; g.filter = 'none'; g.shadowBlur = 0; g.shadowColor = 'transparent';
        g.fillStyle = d.background || '#000'; g.fillRect(0, 0, W, H);
        // The design fills every screen; what does not fit is cut at its edges.
        const look = this.options.view || { zoom: 1, x: 0, y: 0 }; // the editor may look closer
        const k = (this.options.contain ? Math.min(W / d.width, H / d.height) : Math.max(W / d.width, H / d.height)) * look.zoom;
        this.scale = k; this.left = (W - d.width * k) / 2 + look.x; this.top = (H - d.height * k) / 2 + look.y;
        for (const l of d.layers) {
            if (!this.shown(l)) continue;
            g.save();
            try { this.layer(g, l, k); } catch (e) { console.error(l.type, e); }
            g.restore();
        }
        if (this.options.drawn) this.options.drawn();
    }

    // ── Keyframes ──
    length() { const s = +this.design.length; return s > 0 ? Math.min(600, s) : 10; }
    // The layer with the values its keyframes give it at this moment.
    now(l) {
        if (!l.keys) return l;
        const o = { ...l };
        for (const track in l.keys) {
            const keys = l.keys[track];
            if (!Array.isArray(keys) || !keys.length) continue;
            let i = keys.length - 1;
            while (i > 0 && keys[i].t > this.at) i--;
            const a = keys[i], b = keys[i + 1];
            const part = b && this.at > a.t ? WallKilnPlayer.ease(a.e, (this.at - a.t) / (b.t - a.t)) : 0;
            for (const name in a) if (name !== 't' && name !== 'e') o[name] = part ? WallKilnPlayer.between(a[name], b[name], part) : a[name];
        }
        return o;
    }
    static ease(kind, x) {
        switch (kind) {
            case 'in': return x * x * x;
            case 'out': return 1 - (1 - x) ** 3;
            case 'in-out': return x < 0.5 ? 4 * x * x * x : 1 - (2 - 2 * x) ** 3 / 2;
            default: return x;
        }
    }
    static between(a, b, part) {
        if (typeof a === 'number' && typeof b === 'number') return a + (b - a) * part;
        const rgb = c => /^#[0-9a-f]{6}$/i.test(c) ? [1, 3, 5].map(i => parseInt(c.slice(i, i + 2), 16)) : null, p = rgb(a), q = rgb(b);
        return p && q ? '#' + p.map((v, i) => Math.round(v + (q[i] - v) * part).toString(16).padStart(2, '0')).join('') : a;
    }

    // Where a layer is right now, with its motion.
    place(l) {
        const p = { x: l.x, y: l.y, rot: (l.rot || 0) * Math.PI / 180, size: 1, alpha: (l.opacity == null ? 100 : l.opacity) / 100 };
        const t = this.time * (l.speed || 50) / 50, a = (l.amount == null ? 50 : l.amount) / 50;
        // In the editor picked layers keep still, so that they can be moved.
        if (l.anim && l.anim !== 'none' && !(this.options.still && this.options.still.includes(l.id))) {
            if (l.anim === 'float') p.y += Math.sin(t * 1.3) * 24 * a;
            else if (l.anim === 'sway') p.x += Math.sin(t) * 40 * a;
            else if (l.anim === 'pulse') p.size *= 1 + Math.sin(t * 2) * 0.06 * a;
            else if (l.anim === 'spin') p.rot += t * 0.4 * a;
            else if (l.anim === 'swing') p.rot += Math.sin(t * 1.4) * 0.12 * a;
            else if (l.anim === 'blink') p.alpha *= 1 - (0.5 + 0.5 * Math.sin(t * 2.4)) * Math.min(1, 0.8 * a);
            else if (l.anim === 'zoom') p.size *= 1 + (0.5 - 0.5 * Math.cos(t * 0.25)) * 0.2 * a;
        }
        if (l.parallax) { p.x -= this.look.x * l.parallax * 1.2; p.y -= this.look.y * l.parallax * 0.8; }
        if (l.bass) p.size *= 1 + this.bass * l.bass / 100 * 0.35;
        return p;
    }

    layer(g, l, k) {
        l = this.now(l);
        const p = this.place(l);
        g.translate(this.left, this.top);
        g.scale(k, k);
        g.translate(p.x, p.y);
        g.rotate(p.rot);
        g.scale(p.size, p.size);
        g.globalAlpha = Math.max(0, Math.min(1, p.alpha));
        g.globalCompositeOperation = l.blend || 'source-over';
        if (l.blur) g.filter = 'blur(' + (l.blur * k).toFixed(1) + 'px)';
        if (l.glow) { g.shadowColor = l.glowColor || '#000000'; g.shadowBlur = l.glow * k; }
        this['draw_' + l.type]?.(g, l);
    }

    // Width and height of a layer in the design.
    box(l) {
        if (l.type === 'text' || l.type === 'clock') {
            const g = this.g;
            g.save();
            this.font(g, l);
            const lines = this.lines(l), m = g.measureText('Hg0');
            const w = Math.max(10, ...lines.map(t => g.measureText(t).width));
            g.restore();
            return { w, h: lines.length * l.size * 1.2, line: l.size * 1.2, rise: m.actualBoundingBoxAscent };
        }
        return { w: l.w, h: l.h };
    }

    draw_image(g, l) {
        const m = this.media.get(l.asset);
        const w = m && (m.naturalWidth || m.videoWidth), h = m && (m.naturalHeight || m.videoHeight);
        if (!w || (m.readyState !== undefined && m.readyState < 2)) {
            if (this.options.editing) { g.fillStyle = 'rgba(128,128,150,0.25)'; g.fillRect(-l.w / 2, -l.h / 2, l.w, l.h); }
            return;
        }
        if (l.radius) { g.beginPath(); g.roundRect(-l.w / 2, -l.h / 2, l.w, l.h, Math.min(l.radius, l.w / 2, l.h / 2)); g.clip(); }
        if (l.fit === 'stretch') { g.drawImage(m, -l.w / 2, -l.h / 2, l.w, l.h); return; }
        if (l.fit === 'contain') {
            const s = Math.min(l.w / w, l.h / h);
            g.drawImage(m, -w * s / 2, -h * s / 2, w * s, h * s);
            return;
        }
        const s = Math.max(l.w / w, l.h / h), cw = l.w / s, ch = l.h / s;
        g.drawImage(m, (w - cw) / 2, (h - ch) / 2, cw, ch, -l.w / 2, -l.h / 2, l.w, l.h);
    }
    draw_video(g, l) { this.draw_image(g, l); }

    font(g, l) {
        const own = l.fontAsset && this.fonts.get(l.fontAsset);
        g.font = (l.italic ? 'italic ' : '') + (l.weight || 400) + ' ' + l.size + 'px ' + (own ? '"' + own + '", ' : '') + (l.font || 'Segoe UI') + ', "Segoe UI", "Noto Sans", sans-serif';
        g.letterSpacing = (l.spacing || 0) + 'px';
    }
    lines(l) { return l.type === 'clock' ? [this.clock(l.format || 'HH:mm', l.lang || undefined)] : String(this.value(l, 'text') || '').split('\n'); }
    clock(format, language) {
        const now = new Date(), two = n => String(n).padStart(2, '0');
        const name = o => now.toLocaleDateString(language, o);
        // Russian months stand in the genitive beside a day ("5 мая").
        const month = style => {
            const part = new Intl.DateTimeFormat(language, /D/.test(format.replace(/d/g, '')) ? { day: 'numeric', month: style } : { month: style })
                .formatToParts(now).find(x => x.type === 'month');
            return part ? part.value : '';
        };
        return format.replace(/\[([^\]]*)\]|YYYY|YY|MMMM|MMM|MM|M|dddd|ddd|DD|D|HH|H|hh|h|mm|ss|A/g, (t, plain) => {
            const h = now.getHours();
            switch (t) {
                case 'YYYY': return now.getFullYear();
                case 'YY': return two(now.getFullYear() % 100);
                case 'MMMM': return month('long');
                case 'MMM': return month('short');
                case 'MM': return two(now.getMonth() + 1);
                case 'M': return now.getMonth() + 1;
                case 'dddd': return name({ weekday: 'long' });
                case 'ddd': return name({ weekday: 'short' });
                case 'DD': return two(now.getDate());
                case 'D': return now.getDate();
                case 'HH': return two(h);
                case 'H': return h;
                case 'hh': return two(h % 12 || 12);
                case 'h': return h % 12 || 12;
                case 'mm': return two(now.getMinutes());
                case 'ss': return two(now.getSeconds());
                case 'A': return h < 12 ? 'AM' : 'PM';
                default: return plain;
            }
        });
    }
    draw_text(g, l) {
        const b = this.box(l), lines = this.lines(l);
        this.font(g, l);
        g.fillStyle = this.value(l, 'color') || '#fff';
        g.textAlign = l.align || 'center'; g.textBaseline = 'middle';
        const x = l.align === 'left' ? -b.w / 2 : l.align === 'right' ? b.w / 2 : 0;
        lines.forEach((t, i) => {
            const y = -b.h / 2 + (i + 0.5) * b.line;
            if (l.stroke) { g.strokeStyle = l.strokeColor || '#000'; g.lineWidth = l.stroke * 2; g.lineJoin = 'round'; g.strokeText(t, x, y); }
            g.fillText(t, x, y);
        });
    }
    draw_clock(g, l) { this.draw_text(g, l); }

    draw_analog(g, l) {
        const r = Math.min(l.w, l.h) / 2, now = new Date(), color = this.value(l, 'color') || '#fff';
        const s = now.getSeconds(), m = now.getMinutes() + s / 60, h = now.getHours() % 12 + m / 60;
        g.strokeStyle = g.fillStyle = color; g.lineCap = 'round';
        g.lineWidth = r * 0.025; g.beginPath(); g.arc(0, 0, r * 0.97, 0, 7); g.stroke();
        for (let i = 0; i < 60; i++) {
            const a = i * Math.PI / 30, big = i % 5 === 0;
            if (!big && l.ticks === false) continue;
            g.lineWidth = r * (big ? 0.025 : 0.01);
            g.beginPath(); g.moveTo(Math.sin(a) * r * (big ? 0.82 : 0.88), -Math.cos(a) * r * (big ? 0.82 : 0.88));
            g.lineTo(Math.sin(a) * r * 0.91, -Math.cos(a) * r * 0.91); g.stroke();
        }
        const hand = (turn, long, wide, c) => {
            const a = turn * Math.PI * 2;
            g.strokeStyle = c; g.lineWidth = r * wide; g.beginPath();
            g.moveTo(-Math.sin(a) * r * 0.1, Math.cos(a) * r * 0.1); g.lineTo(Math.sin(a) * r * long, -Math.cos(a) * r * long); g.stroke();
        };
        hand(h / 12, 0.5, 0.05, color); hand(m / 60, 0.74, 0.035, color);
        if (l.seconds !== false) hand(s / 60, 0.8, 0.014, l.color2 || '#ff8a4c');
        g.beginPath(); g.arc(0, 0, r * 0.04, 0, 7); g.fill();
    }

    paint(g, l, w, h) {
        const color = this.value(l, 'color') || '#fff';
        if (!l.gradient || l.gradient === 'none') return color;
        let f;
        if (l.gradient === 'radial') f = g.createRadialGradient(0, 0, 0, 0, 0, Math.max(w, h) / 2);
        else {
            const a = (l.angle || 0) * Math.PI / 180, x = Math.sin(a) * w / 2, y = -Math.cos(a) * h / 2;
            f = g.createLinearGradient(-x, -y, x, y);
        }
        f.addColorStop(0, color);
        f.addColorStop(1, l.clear ? (l.color2 || '#000000') + '00' : l.color2 || '#000000');
        return f;
    }
    draw_shape(g, l) {
        g.beginPath();
        if (l.shape === 'ellipse') g.ellipse(0, 0, l.w / 2, l.h / 2, 0, 0, 7);
        else g.roundRect(-l.w / 2, -l.h / 2, l.w, l.h, Math.min(l.radius || 0, l.w / 2, l.h / 2));
        if (l.fill !== false) { g.fillStyle = this.paint(g, l, l.w, l.h); g.fill(); }
        if (l.stroke) { g.strokeStyle = l.strokeColor || '#fff'; g.lineWidth = l.stroke; g.stroke(); }
    }

    // Every particle follows from its number and the time: nothing is kept.
    draw_particles(g, l) {
        const n = Math.max(1, Math.min(1500, l.count || 150)), t = this.time * (l.flow == null ? 50 : l.flow) / 50, size = (l.grain || 50) / 50;
        const w = l.w, h = l.h, kind = l.kind || 'snow', base = g.globalAlpha;
        const rnd = (i, s) => { const v = Math.sin(i * 127.1 + s * 311.7) * 43758.5453; return v - Math.floor(v); };
        const wrap = (v, m) => ((v % m) + m) % m;
        g.beginPath(); g.rect(-w / 2, -h / 2, w, h); g.clip();
        g.fillStyle = g.strokeStyle = this.value(l, 'color') || '#fff';
        for (let i = 0; i < n; i++) {
            const a = rnd(i, 1), b = rnd(i, 2), c = rnd(i, 3), near = 0.35 + 0.65 * c;
            let x = a * w, y = b * h, r = 1 + 3 * c, alpha = near;
            if (kind === 'snow') {
                y = wrap(b * h + t * 70 * near, h + 20) - 10; x = wrap(a * w + Math.sin(t * 0.6 + i) * 26 * near, w);
            } else if (kind === 'rain') {
                y = wrap(b * h + t * 1500 * near, h + 60) - 30; x = wrap(a * w - t * 120 * near, w);
                g.globalAlpha = base * near * 0.55; g.lineWidth = 1.4 * size * near;
                g.beginPath(); g.moveTo(x, y); g.lineTo(x + 2.6 * size, y - 34 * size * near); g.stroke();
                continue;
            } else if (kind === 'stars') {
                r = 0.5 + 1.6 * c * c; alpha = 0.25 + 0.75 * Math.abs(Math.sin(t * (0.3 + c) + i));
            } else if (kind === 'fireflies') {
                x = wrap(x + Math.sin(t * 0.5 * near + i) * 90 + Math.sin(t * 0.23 + i * 2) * 60, w);
                y = wrap(y + Math.cos(t * 0.4 * near + i * 1.7) * 70, h); r = 1.5 + 2.5 * c; alpha = Math.max(0, Math.sin(t * (0.6 + c) + i * 3));
                g.globalAlpha = base * alpha * 0.22; g.beginPath(); g.arc(x - w / 2, y - h / 2, r * size * 4, 0, 7); g.fill();
            } else if (kind === 'dust') {
                x = wrap(x + t * 14 * near, w); y = wrap(y - t * 9 * near + Math.sin(t * 0.4 + i) * 12, h); r = 0.8 + 2 * c; alpha = 0.15 + 0.4 * c;
            } else if (kind === 'bubbles') {
                y = wrap(b * h - t * 60 * near, h + 60) - 30; x = wrap(x + Math.sin(t + i) * 14, w); r = 4 + 14 * c;
                g.globalAlpha = base * 0.5 * near; g.lineWidth = 1.5; g.beginPath(); g.arc(x - w / 2, y - h / 2, r * size, 0, 7); g.stroke();
                continue;
            }
            g.globalAlpha = base * alpha;
            g.beginPath(); g.arc(x - w / 2, y - h / 2, r * size, 0, 7); g.fill();
        }
    }

    // `at` from 0 to 1, low tones first; side 0 is left, 1 right.
    tone(side, at) {
        const x = Math.max(0, Math.min(1, at)) * 50, i = Math.floor(x), t = x - i, o = side * 64;
        return this.levels[o + i] * (1 - t) + this.levels[o + Math.min(63, i + 1)] * t;
    }
    draw_sound(g, l) {
        const n = Math.max(4, Math.min(256, l.count || 64)), gain = (l.gain || 100) / 100, kind = l.kind || 'bars';
        const thick = (l.thickness || 60) / 100, w = l.w, h = l.h;
        g.fillStyle = g.strokeStyle = this.paint(g, l, w, h); g.lineCap = 'round';
        const hear = i => Math.min(1, gain * (i < n / 2 ? this.tone(0, 1 - i / (n / 2)) : this.tone(1, (i - n / 2) / (n / 2))));
        g.beginPath();
        if (kind === 'ring') {
            const r = Math.min(w, h) / 2 * 0.62, long = Math.min(w, h) / 2 * 0.38;
            g.lineWidth = Math.max(1, Math.PI * 2 * r / n * thick);
            for (let i = 0; i < n; i++) {
                const a = Math.PI / 2 + Math.PI * 2 * (i + 0.5) / n, v = hear((i + n / 2) % n), e = r + long * v + 0.5;
                g.moveTo(Math.cos(a) * r, Math.sin(a) * r); g.lineTo(Math.cos(a) * e, Math.sin(a) * e);
            }
            g.stroke();
        } else if (kind === 'wave') {
            g.lineWidth = Math.max(1, thick * 12); g.lineJoin = 'round';
            for (let i = 0; i < n; i++) g.lineTo(-w / 2 + w * i / (n - 1), -hear(i) * h / 2 * Math.sin(i * 0.9 + this.time * 5));
            g.stroke();
        } else {
            const step = w / n, wide = Math.max(1, step * thick);
            for (let i = 0; i < n; i++) {
                const v = Math.max(wide * 0.5, hear(i) * h), x = -w / 2 + step * (i + 0.5) - wide / 2;
                g.roundRect(x, kind === 'mirror' ? -v / 2 : h / 2 - v, wide, v, Math.min(wide / 2, v / 2));
            }
            g.fill();
        }
    }
}

// On the desktop: the page has its design in WALLKILN_DESIGN.
if (typeof WALLKILN_DESIGN !== 'undefined') {
    const canvas = document.getElementById('wallpaper');
    const player = new WallKilnPlayer(canvas, WALLKILN_DESIGN, { version: new URL(document.currentScript.src).search });
    const fit = () => player.resize(Math.round(innerWidth * devicePixelRatio), Math.round(innerHeight * devicePixelRatio));
    addEventListener('resize', () => fit());
    addEventListener('mousemove', e => {
        player.mouse = { x: e.clientX / innerWidth * 2 - 1, y: e.clientY / innerHeight * 2 - 1 };
        if (WALLKILN_DESIGN.layers.some(l => l.parallax)) player.wake();
    });
    window.wallpaperPropertyListener = {
        applyUserProperties: p => player.applyProperties(p),
        setPaused: p => player.setPaused(p),
    };
    // Asked for only when it is used: WallKiln then listens to the sound.
    if (WALLKILN_DESIGN.layers.some(l => l.type === 'sound' || l.bass > 0)) {
        const listen = window['wallpaperRegister' + 'AudioListener'];
        if (listen) listen(v => { player.heard = v; });
    }
    fit();
    window.player = player;
}
