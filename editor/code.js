// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// code.js — JavaScript that the author of a wallpaper writes for its layers.
// It goes into the wallpaper in front of player.js.
//
// The code runs in a worker: it has no page, no files and no network, and when
// it hangs the wallpaper is still drawn. Before each picture the player says
// what time it is, where the mouse is and what was clicked (`frame`); the
// worker answers with the values the code has set, and the player checks them.
// In the editor the worker is started by a page without an origin
// (sandbox.html), because the code may come from somebody else.
// The names are those of Wallpaper Engine where both have the same thing.
// docs/scripting.md describes them.
'use strict';
class WallKilnScripts {
    // What code may change, and within which limits: a huge blur or count would stop the computer.
    static FIELDS = {
        x: [-1e5, 1e5], y: [-1e5, 1e5], w: [1, 16384], h: [1, 16384], rot: [-1e6, 1e6], opacity: [0, 100], size: [1, 2000], blur: [0, 80], glow: [0, 120],
        bright: [0, 200], contrast: [0, 200], saturate: [0, 200], hue: [-1e6, 1e6], radius: [0, 8192], spacing: [-100, 300], stroke: [0, 60], angle: [-1e6, 1e6],
        count: [1, 800], grain: [1, 200], flow: [0, 200], pull: [-100, 100], gain: [0, 300], thickness: [1, 100], warpAmount: [0, 120], warpSize: [10, 1000],
        z: [-1e5, 1e5], rotX: [-1e6, 1e6], rotY: [-1e6, 1e6], metal: [0, 100], rough: [0, 100], emit: [0, 300], light: [0, 400], lightDir: [-1e6, 1e6], lightHigh: [-90, 90], ambient: [0, 300], rim: [0, 300], act: [0, 64], actSpeed: [-400, 400],
        wrap: [0, 16384], maxLines: [0, 100], leading: [50, 300], back: 'switch', backColor: 'color', backOpacity: [0, 100], backPad: [0, 400], backRadius: [0, 400],
        wayAt: [0, 100], waySpeed: [-5000, 5000], curveAt: [0, 100], curveSpeed: [-5000, 5000], dash: [0, 400], sizeEnd: [0, 500], swirl: [0, 400], slow: [0, 100], onBass: [0, 100],
        row: [0, 63], frame: [0, 1e6], fps: [0, 60], flip: 'switch', volume: [0, 100],
        color: 'color', color2: 'color', glowColor: 'color', strokeColor: 'color', lightColor: 'color', rimColor: 'color', text: 'text', format: 'text', visible: 'switch',
    };
    // What a setting of the wallpaper may change: the same, and some values code has no use for.
    static BINDS = { ...WallKilnScripts.FIELDS, parallax: [-100, 100], bass: [0, 200], speed: [0, 1000], amount: [0, 1000], warpSpeed: [0, 200], rate: [10, 300] };
    static MOST_POINTS = 8e6; // pixels of what one layer draws
    static LONGEST = 20000; // letters of one script
    static PATIENCE = 2000; // ms until code that does not answer is stopped
    static KEEPS = 65536; // letters a wallpaper may keep between two starts
    static COPIES = 200; // layers code may make
    static uses(design, what) { return WallKilnScripts.of(design).some(s => what.test(s.code)); }
    static stores(design) { return WallKilnScripts.uses(design, /\bstorage\s*\.\s*(get|set)\b/); }
    static media(design) { return WallKilnScripts.uses(design, /\bengine\s*\.\s*media\b|\bmediaChanged\b/); }

    // Whether the design has code that wants the keyboard.
    static keyed(design) { return WallKilnScripts.uses(design, /\b(keyDown|keyUp)\b|\binput\s*\.\s*isDown\b/); }

    static of(design) {
        const all = design.layers.filter(l => l.code && l.code.trim()).map(l => ({ id: l.id, code: String(l.code) }));
        if (design.code && design.code.trim()) all.unshift({ id: '', code: String(design.code) });
        return all;
    }
    // The sound files code may play; only those of the design.
    static soundsOf(design) { return Array.isArray(design.sounds) ? design.sounds.filter(s => typeof s === 'string').slice(0, 32) : []; }
    static listens(design) { return WallKilnScripts.of(design).some(s => /\bengine\s*\.\s*(bass|audio)\b/.test(s.code)) || design.layers.some(l => (l.effects || []).some(e => e.kind === 'shader' && /\bbass\b/.test(e.code || ''))); }
    // A value as the player can use it, or undefined.
    static good(name, v, fields = WallKilnScripts.FIELDS) {
        const kind = Object.prototype.hasOwnProperty.call(fields, name) ? fields[name] : null;
        if (!kind) return undefined;
        if (Array.isArray(kind)) return typeof v === 'number' && isFinite(v) ? Math.max(kind[0], Math.min(kind[1], v)) : undefined;
        if (kind === 'color') return typeof v === 'string' && /^#[0-9a-f]{6}$/i.test(v) ? v : undefined;
        if (kind === 'switch') return typeof v === 'boolean' ? v : undefined;
        return typeof v === 'string' ? v.slice(0, 2000) : undefined;
    }

    // `say` gets what comes from the worker: { kind: 'error' | 'log', id, text }.
    // `check`: only read the code, run none of its events.
    constructor(player, scripts, say, check) {
        this.player = player; this.say = say || (() => {});
        this.values = new Map(); // layer → what its code has set
        this.has = new Map(); // layer → names of the events it has
        this.clicks = []; this.presses = []; this.keys = []; this.over = []; this.passed = 0; this.asked = 0; this.draws = 0; this.waiting = false; this.ready = false; this.stale = true; this.ended = false;
        this.hears = scripts.some(s => /\bengine\s*\.\s*(bass|audio)\b/.test(s.code));
        const d = player.design;
        this.copies = []; // layers the code made: { id, of }
        this.tells = WallKilnScripts.media(d);
        this.first = { start: { check: !!check, scripts, fields: WallKilnScripts.FIELDS, sounds: WallKilnScripts.soundsOf(d), width: d.width, height: d.height, layers: d.layers.map(l => ({ id: l.id, name: l.name || '', type: l.type, ...(l.type === 'music' ? { files: WallKilnMusic.filesOf(l) } : {}), fx: WallKilnScripts.fx(l) })), values: this.base(true), settings: player.settings(), storage: check ? {} : player.kept(), keeps: WallKilnScripts.KEEPS, copies: WallKilnScripts.COPIES, media: player.playingNow() } };
        this.open();
    }
    // The effects of a layer with what code may set of them.
    static fx(l) {
        return (l.effects || []).filter(e => e && WallKilnEffects.has(e.kind)).map(e => ({ id: e.id, kind: e.kind, of: Object.fromEntries(Object.entries(WallKilnEffects.KINDS[e.kind].of).map(([n, s]) => [n, typeof s === 'string' ? 'color' : typeof s[0] === 'string' ? { one: s } : [s[1], s[2]]])) }));
    }
    static source() { return '({' + WallKilnScripts.worker.toString() + '}).worker();'; }
    open() {
        const box = this.player.options.sandbox;
        const heard = m => { if (!this.ended) this.heard(m); }, broke = e => this.fail('', String(e && e.message || 'the code could not be started'));
        if (!box) {
            try {
                const url = URL.createObjectURL(new Blob([WallKilnScripts.source()], { type: 'text/javascript' })), w = new Worker(url);
                w.onmessage = e => heard(e.data); w.onerror = broke;
                this.send = m => w.postMessage(m); this.close = () => { w.terminate(); URL.revokeObjectURL(url); };
                this.send(this.first);
            } catch (e) { broke(e); }
            return;
        }
        const f = document.createElement('iframe'); f.setAttribute('sandbox', 'allow-scripts'); f.hidden = true; f.src = box;
        const listen = e => {
            if (e.source !== f.contentWindow || !e.data) return;
            if (e.data.opened) { f.contentWindow.postMessage({ source: WallKilnScripts.source() }, '*'); this.send(this.first); }
            else if (e.data.broke) broke({ message: String(e.data.broke) }); else heard(e.data);
        };
        addEventListener('message', listen);
        this.send = m => f.contentWindow && f.contentWindow.postMessage({ say: m }, '*');
        this.close = () => { removeEventListener('message', listen); f.remove(); };
        document.body.append(f);
    }
    end() { this.ended = true; if (this.close) this.close(); if (this.done) this.done(); }
    late() { this.fail('', 'stopped: the code did not answer (a loop without an end?)'); }
    fail(id, text) { this.say({ kind: 'error', id, text }); if (!this.ended) this.end(); }

    // The values of the design, as the settings and keyframes have them now.
    base(all) {
        const p = this.player, out = {};
        for (const l of p.design.layers) {
            if (!all && !l.keys) continue;
            const o = p.keyed(l), v = {};
            if (all) for (const name in WallKilnScripts.FIELDS) { const x = name === 'visible' ? p.value(p.bound(l), name, true) !== false : ['color', 'text'].includes(name) ? p.value(o, name, true) : o[name]; if (x !== undefined) v[name] = x; }
            if (all) for (const e of o.effects || []) if (WallKilnEffects.has(e.kind)) for (const [name, x] of Object.entries({ ...WallKilnEffects.first(e.kind), ...e })) if (name in WallKilnEffects.KINDS[e.kind].of) v['fx ' + e.id + ' ' + name] = x;
            if (!all) for (const track in l.keys) for (const name in l.keys[track][0] || {}) if (name !== 't' && name !== 'e') { if (track.startsWith('fx ')) v[track + ' ' + name] = ((o.effects || []).find(e => 'fx ' + e.id === track) || {})[name]; else v[name] = o[name]; }
            out[l.id] = v;
        }
        return out;
    }
    moves() { return !this.ended && (!this.ready || this.waiting || this.clicks.length > 0 || this.presses.length > 0 || this.keys.length > 0 || [...this.has.values()].some(h => h.includes('update') || h.includes('draw'))); }
    // A key went down or up while the wallpaper had the keyboard.
    key(down, code, key) { if (this.ended) return; this.keys.push({ down, code, key }); if (this.keys.length > 40) this.keys.shift(); this.player.wake(); }
    // How many pixels each layer that draws itself has on the screen now.
    boards() {
        const p = this.player, out = {};
        for (const l of p.layers) {
            if (l.type !== 'canvas' || l.of || !(this.has.get(l.id) || []).includes('draw') || !(p.shown(l) || p.touch.has(l.id))) continue;
            const o = p.now(l), k = Math.min(Math.max(0.05, (p.scale || 1) * (p.placed_ && p.placed_[l.id] || 1)), 4096 / o.w, 4096 / o.h, Math.sqrt(WallKilnScripts.MOST_POINTS / (o.w * o.h)));
            out[l.id] = { w: o.w, h: o.h, pw: Math.max(1, Math.round(o.w * k)), ph: Math.max(1, Math.round(o.h * k)) };
        }
        return out;
    }
    clickable(l) { const h = this.has.get(l.id); return !!h && h.includes('cursorClick') && !this.ended; }
    // Whether the code of a layer wants to know when the button goes down or up on it.
    pressable(l) { const h = this.has.get(l.id); return !!h && !this.ended && ['cursorClick', 'cursorDown', 'cursorUp'].some(n => h.includes(n)); }
    // The button went down (true) or up on a layer, or anywhere for the code of the whole wallpaper ('').
    pressed(id, down) {
        const h = this.has.get(id);
        if (this.ended || !h || !h.includes(down ? 'cursorDown' : 'cursorUp')) return;
        this.presses.push({ id, down }); if (this.presses.length > 40) this.presses.shift();
    }
    click(id) { if (!this.ended) { this.clicks.push(id); if (this.clicks.length > 20) this.clicks.shift(); } }

    // Once for each picture. A picture is never kept waiting: what the code says is used in the next one.
    frame(passed) {
        if (this.ended) return;
        this.passed += passed; this.draws++;
        const now = performance.now();
        if (this.waiting || !this.ready) {
            // Counted in pictures too: a computer that slept is no code that hangs.
            if (!this.asked) { this.asked = now; this.draws = 0; }
            if (now - this.asked > (this.ready ? 1 : 5) * WallKilnScripts.PATIENCE && this.draws > 20) this.late();
            return;
        }
        const p = this.player, at = p.pointed && p.scale !== undefined ? p.inDesign(p.mouse) : null;
        const over = at ? p.design.layers.filter(l => this.has.has(l.id) && p.seen(l) && p.under(l)).map(l => l.id) : [];
        const when = new Date(), hour = p.options.hour != null ? p.options.hour : when.getHours() + when.getMinutes() / 60 + when.getSeconds() / 3600;
        const m = { time: p.time, passed: this.passed / 1000, day: hour / 24, mouse: at, over, clicks: this.clicks, presses: this.presses, keys: this.keys, boards: this.boards(), values: this.base(this.stale) };
        if (this.hears) { m.bass = Math.max(0, Math.min(1, p.bass)); m.audio = Array.from({ length: 64 }, (_, i) => Math.min(1, (p.levels[i] + p.levels[i + 64]) / 2)); }
        if (this.stale) m.settings = p.settings();
        if (this.tells) m.media = p.playingNow();
        this.clicks = []; this.presses = []; this.keys = []; this.passed = 0; this.stale = false; this.waiting = true; this.asked = now; this.draws = 0; this.sent = p.mouse;
        this.send({ frame: m });
    }
    heard(m) {
        if (!m || typeof m !== 'object') return;
        for (const note of Array.isArray(m.notes) ? m.notes.slice(0, 50) : []) if (note && (note.kind === 'error' || note.kind === 'log')) this.say({ kind: note.kind, id: String(note.id || ''), text: String(note.text).slice(0, 500) });
        if (m.ready && typeof m.ready === 'object') {
            this.has = new Map(Object.entries(m.ready).filter(([, h]) => Array.isArray(h)).map(([id, h]) => [id, h.map(String)]));
            this.ready = true; this.asked = 0;
        } else if (m.frame) this.waiting = false;
        for (const s of Array.isArray(m.sounds) ? m.sounds.slice(0, 8) : []) if (s && typeof s.name === 'string') this.player.playSound(s.name, +s.volume);
        for (const a of Array.isArray(m.asks) ? m.asks.slice(0, 20) : []) { const of = a && this.player.music.get(a.id); if (of && ['play', 'stop', 'next'].includes(a.what)) of.ask(a.what, typeof a.name === 'string' ? a.name : undefined); }
        let changed = false;
        for (const x of Array.isArray(m.pictures) ? m.pictures : []) if (x && x.bitmap instanceof ImageBitmap) {
            if (this.player.design.layers.some(l => l.id === x.id && l.type === 'canvas')) { this.player.picture(x.id, x.bitmap); changed = true; } else x.bitmap.close();
        }
        for (const x of Array.isArray(m.copies) ? m.copies : []) {
            if (x && x.gone) { if (this.copies.some(o => o.id === x.gone)) { this.copies = this.copies.filter(o => o.id !== x.gone); this.values.delete(x.gone); this.player.sheets.delete(x.gone); this.player.touch.delete(x.gone); changed = true; } }
            else if (x && /^copy-\d+$/.test(x.id) && this.copies.length < WallKilnScripts.COPIES && !this.copies.some(o => o.id === x.id) && this.player.design.layers.some(l => l.id === x.of)) { this.copies.push({ id: x.id, of: x.of }); changed = true; }
        }
        if (m.store && typeof m.store === 'object') this.player.keep(m.store);
        for (const [id, set] of Object.entries(m.set || {})) {
            if (!set || !(this.player.design.layers.some(l => l.id === id) || this.copies.some(o => o.id === id))) continue;
            const mine = this.values.get(id) || {};
            for (const [name, v] of Object.entries(set)) {
                // null gives the value of the design back.
                if (v === null) { delete mine[name]; changed = true; continue; }
                const good = WallKilnPlayer.good(this.player.design.layers.find(l => l.id === id) || this.player.layers.find(l => l.id === id) || {}, name, v);
                if (good !== undefined && mine[name] !== good) { mine[name] = good; changed = true; }
            }
            this.values.set(id, mine);
        }
        if (this.done) this.done();
        if (changed || this.clicks.length || this.presses.length || this.keys.length || (this.sent && this.sent !== this.player.mouse)) this.player.wake();
    }
    // For a picture of one moment: the answer to what was asked last.
    answer(ms) { return new Promise(r => { if (this.ended || (this.ready && !this.waiting)) { r(); return; } const t = setTimeout(() => { this.done = null; r(); }, ms); this.done = () => { if (this.ended || (this.ready && !this.waiting)) { clearTimeout(t); this.done = null; r(); } }; }); }

    // ── In the worker ── This runs alone: nothing from outside of it is there.
    static worker() {
        'use strict';
        const post = self.postMessage.bind(self), layers = new Map(), scripts = [];
        const EVENTS = ['init', 'update', 'cursorClick', 'cursorDown', 'cursorUp', 'cursorEnter', 'cursorLeave', 'cursorMove', 'settingsChanged', 'mediaChanged', 'keyDown', 'keyUp', 'draw'];
        const down = new Set(); let pictures = [];
        let made = 0, there = 0, copies = [], store = {}, stored = null, chosen = {}, media = null, limits = {};
        let fields = {}, set = {}, notes = [], sounds = [], asks = [], known = [], state = { time: 0, passed: 0, day: 0, mouse: null, bass: 0, audio: new Array(64).fill(0) }, lost = 0;
        for (const name of ['fetch', 'XMLHttpRequest', 'WebSocket', 'EventSource', 'importScripts', 'Worker', 'SharedWorker', 'BroadcastChannel', 'indexedDB', 'caches', 'WebTransport'])
            try { Object.defineProperty(self, name, { value: undefined }); } catch { /* it is not there */ }
        const note = (kind, id, text) => { if (notes.length < 50) notes.push({ kind, id, text: String(text).slice(0, 500) }); else lost++; };
        const show = v => { try { return typeof v === 'string' ? v : v instanceof Error ? v.message : JSON.stringify(v) ?? String(v); } catch { return String(v); } };
        // The message of an error, with the line of the author's code.
        const why = e => {
            const line = e && e.stack && /(?:wallkiln-code\.js|<anonymous>|Function):(\d+):\d+/.exec(String(e.stack).replace(String(e.message), ''));
            return (e && e.name ? e.name + ': ' : '') + show(e instanceof Error ? e.message : e) + (line && line[1] > 2 ? ' (line ' + (line[1] - 2) + ')' : '');
        };
        const take = (l, name, v, kind = fields[name]) => {
            if (v == null) { delete l.set[name]; (set[l.id] = set[l.id] || {})[name] = null; return; }
            if (Array.isArray(kind)) {
                if (typeof v !== 'number' || !isFinite(v)) throw new TypeError(name + ' must be a number, not ' + show(v));
                v = Math.max(kind[0], Math.min(kind[1], v));
            } else if (kind === 'color') { if (typeof v !== 'string' || !/^#[0-9a-f]{6}$/i.test(v)) throw new TypeError(name + ' must be a colour like #ff8800, not ' + show(v)); }
            else if (kind.one) { if (!kind.one.includes(v)) throw new TypeError(name + ' is one of ' + kind.one.join(', ')); }
            else if (kind === 'switch') v = !!v; else v = String(v).slice(0, 2000);
            if (l.set[name] === v) return;
            l.set[name] = v; (set[l.id] = set[l.id] || {})[name] = v;
        };
        const make = from => {
            const l = { id: from.id, from, set: Object.create(null), base: Object.create(null) }, face = {};
            for (const k of ['id', 'name', 'type']) Object.defineProperty(face, k, { value: from[k], enumerable: true });
            for (const name of Object.keys(fields)) Object.defineProperty(face, name, { enumerable: true, get: () => name in l.set ? l.set[name] : l.base[name], set: v => take(l, name, v) });
            // effect(1) is the first one of the list; effect('ripple') the first of that kind.
            l.fx = (from.fx || []).map(e => {
                const one = { kind: e.kind };
                for (const n of Object.keys(e.of)) { const name = 'fx ' + e.id + ' ' + n; Object.defineProperty(one, n, { enumerable: true, get: () => name in l.set ? l.set[name] : l.base[name], set: v => take(l, name, v, e.of[n]) }); }
                return Object.freeze(one);
            });
            Object.defineProperty(face, 'effect', { value: which => { const e = typeof which === 'number' ? l.fx[which - 1] : l.fx.find(e => e.kind === which); if (!e) throw new TypeError(from.name + ' has no effect ' + show(which) + (l.fx.length ? '; it has ' + l.fx.map((e, i) => i + 1 + ' ' + e.kind).join(', ') : '')); return e; } });
            // Only layers of music are played; their files are named as in the editor.
            if (from.type === 'music') for (const what of ['play', 'stop', 'next']) Object.defineProperty(face, what, { value: name => {
                if (what === 'play' && name !== undefined && !(from.files || []).includes(name)) throw new TypeError(from.name + ' has no file ' + show(name) + '; it has ' + (from.files || []).join(', '));
                if (asks.length < 20) asks.push({ id: from.id, what, ...(what === 'play' && name !== undefined ? { name } : {}) });
            } });
            // A misspelt name is an error, not silence.
            l.face = Object.freeze(face); layers.set(from.id, l); return l;
        };
        const based = values => { for (const id of Object.keys(values || {})) if (layers.has(id)) Object.assign(layers.get(id).base, values[id]); };
        const run = (s, event, ...args) => {
            if (!s.on[event] || s.off) return;
            try { s.on[event](...args); } catch (e) { s.off = true; note('error', s.id, why(e)); }
        };
        const answer = more => { post({ ...more, ...(pictures.length ? { pictures } : {}), set, notes, sounds, ...(asks.length ? { asks } : {}), ...(copies.length ? { copies } : {}), ...(stored ? { store: stored } : {}) }, pictures.map(p => p.bitmap)); pictures = []; set = {}; notes = []; sounds = []; asks = []; copies = []; stored = null; };
        // A layer like another one, with its values as they are now. It has no code of its own.
        const copyLayer = face => {
            const from = face && layers.get(face.id); if (!from || from.face !== face) throw new TypeError('copyLayer needs a layer, such as thisLayer');
            if (there >= limits.copies) throw new RangeError('there are ' + limits.copies + ' copies already; take some away with thisScene.removeLayer');
            const of = from.of || face.id, l = make({ id: 'copy-' + ++made, name: face.name, type: face.type, fx: from.from.fx }); l.of = of; there++;
            Object.assign(l.base, layers.get(of).base); copies.push({ id: l.face.id, of });
            for (const name of Object.keys(fields)) { const v = face[name]; if (v !== undefined && v !== l.base[name]) take(l, name, v); }
            return l.face;
        };
        const removeLayer = face => {
            const l = face && layers.get(face.id); if (!l || l.face !== face) return;
            if (!l.of) throw new TypeError('only copies can be removed, not ' + face.name + '; set visible to false instead');
            layers.delete(face.id); delete set[face.id]; there--; copies.push({ gone: face.id });
        };
        const storage = Object.freeze({
            get: (name, other = null) => Object.prototype.hasOwnProperty.call(store, name) ? JSON.parse(store[name]) : other,
            set: (name, v) => {
                name = String(name); const text = v === undefined ? undefined : JSON.stringify(v), next = { ...store };
                if (text === undefined) delete next[name]; else next[name] = text;
                if (JSON.stringify(next).length > limits.keeps) throw new RangeError('the storage is full: at most ' + limits.keeps + ' letters for the whole wallpaper');
                if (store[name] === text) return;
                store = next; (stored = stored || {})[name] = text === undefined ? null : text;
            },
        });
        const playSound = (name, volume = 100) => {
            if (!known.includes(name)) throw new TypeError('there is no sound ' + show(name) + (known.length ? '; the sounds are ' + known.join(', ') : '; add sound files to the wallpaper first'));
            if (typeof volume !== 'number' || !isFinite(volume)) throw new TypeError('the volume must be a number from 0 to 100, not ' + show(volume));
            if (sounds.length < 8) sounds.push({ name, volume: Math.max(0, Math.min(100, volume)) });
        };
        const start = o => {
            fields = o.fields; known = Array.isArray(o.sounds) ? o.sounds : []; store = { ...o.storage }; chosen = o.settings || {}; media = o.media || null; limits = { keeps: o.keeps || 65536, copies: o.copies || 200 }; o.layers.forEach(make); based(o.values);
            const getLayer = which => { const l = layers.get(which) || [...layers.values()].find(l => l.face.name === which); return l ? l.face : null; };
            const settings = Object.freeze(Object.defineProperties({}, Object.fromEntries(Object.keys(chosen).map(id => [id, { enumerable: true, get: () => chosen[id] }]))));
            const scene = Object.freeze({ width: o.width, height: o.height, getLayer, copyLayer, removeLayer, layers: Object.freeze([...layers.values()].map(l => l.face)) });
            const engine = Object.freeze({ get runtime() { return state.time; }, get frametime() { return state.passed; }, get timeOfDay() { return state.day; }, get bass() { return state.bass; }, get audio() { return state.audio; }, get media() { return Object.freeze({ title: '', artist: '', album: '', playing: false, position: 0, duration: 0, color: '#ffffff', ...media }); }, playSound });
            const input = Object.freeze({ get cursorWorldPosition() { return state.mouse ? { x: state.mouse.x, y: state.mouse.y } : { x: o.width / 2, y: o.height / 2 }; }, get cursorSeen() { return !!state.mouse; }, isDown: code => down.has(String(code)) });
            const shared = {}, ready = {};
            for (const from of o.scripts) {
                const s = { id: from.id, on: {}, over: false, off: false }; scripts.push(s);
                const console = Object.freeze(Object.fromEntries(['log', 'info', 'warn', 'error'].map(k => [k, (...a) => note('log', s.id, a.map(show).join(' '))])));
                try {
                    if (/^\s*import\b/m.test(from.code)) throw new SyntaxError('import is not possible: the code has only what WallKiln gives it');
                    const code = from.code.replace(/^(\s*)export\s+(default\s+)?(?=(async\s+)?function|const|let|var|class)/gm, '$1');
                    const found = EVENTS.map(n => n + ': typeof ' + n + ' === "function" ? ' + n + ' : null').join(', ');
                    s.on = new Function('thisLayer', 'thisScene', 'engine', 'input', 'shared', 'console', 'settings', 'storage', '"use strict"; { ' + code + '\n;return { ' + found + ' }; }\n//# sourceURL=wallkiln-code.js')(
                        s.id ? layers.get(s.id).face : null, scene, engine, input, shared, console, settings, storage);
                } catch (e) { s.off = true; note('error', s.id, why(e)); }
                ready[s.id] = EVENTS.filter(n => s.on[n]);
            }
            if (!o.check) for (const s of scripts) run(s, 'init');
            answer({ ready });
        };
        const frame = m => {
            const before = state.mouse; state = { ...state, ...m }; based(m.values);
            const other = m.settings && JSON.stringify(m.settings) !== JSON.stringify(chosen), news = m.media && (!media || ['title', 'artist', 'album', 'playing', 'color'].some(k => m.media[k] !== media[k]));
            if (m.settings) chosen = m.settings; if (m.media) media = m.media;
            for (const s of scripts) { if (other) run(s, 'settingsChanged'); if (news) run(s, 'mediaChanged'); }
            const at = input => input ? { x: input.x, y: input.y } : null, moved = m.mouse && (!before || before.x !== m.mouse.x || before.y !== m.mouse.y);
            for (const k of m.keys || []) {
                if (k.down) down.add(k.code); else down.delete(k.code);
                for (const s of scripts) run(s, k.down ? 'keyDown' : 'keyUp', { code: k.code, key: k.key });
            }
            for (const s of scripts) {
                const over = m.over.includes(s.id);
                if (over !== s.over) { s.over = over; run(s, over ? 'cursorEnter' : 'cursorLeave', at(m.mouse)); }
                if (moved) run(s, 'cursorMove', at(m.mouse));
                for (const p of m.presses || []) if (p.id === s.id) run(s, p.down ? 'cursorDown' : 'cursorUp', at(m.mouse));
                for (const id of m.clicks) if (id === s.id) run(s, 'cursorClick', at(m.mouse));
                run(s, 'update', m.passed);
            }
            if (lost) { notes.push({ kind: 'log', id: '', text: '… ' + lost + ' more' }); lost = 0; }
            for (const s of scripts) {
                const b = (m.boards || {})[s.id]; if (!b || !s.on.draw || s.off) continue;
                try {
                    if (!s.board) { s.board = new OffscreenCanvas(b.pw, b.ph); s.g = s.board.getContext('2d'); }
                    // A canvas that gets a size is empty and as new.
                    s.board.width = b.pw; s.board.height = b.ph; s.g.scale(b.pw / b.w, b.ph / b.h);
                    if (s.on.draw(s.g, b.w, b.h) !== false) pictures.push({ id: s.id, bitmap: s.board.transferToImageBitmap() });
                } catch (e) { s.off = true; note('error', s.id, why(e)); }
            }
            answer({ frame: true });
        };
        self.onmessage = e => { if (e.data.start) start(e.data.start); else if (e.data.frame) frame(e.data.frame); };
    }
}
