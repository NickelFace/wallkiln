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
// `groups` are for the editor only. Format 3 adds to a layer
//   bright, contrast, saturate (100 is as it was), hue (degrees);
//   clip, clipAsset, clipLight, clipSoft, clipOut: the form it is cut to;
//   warp, warpAmount, warpSize, warpSpeed: how it is bent;
//   mask: a picture that says by its alpha where colours, blur and warp act.
// Format 4 adds
//   particles of kind 'own' (asset, from, dir, spread, life, fall, turn, fade) and pull, to the mouse;
//   hover and click (clickTarget): what a layer does under the mouse;
//   dayOn, dayFrom, dayTo, daySoft: the hours it is seen in, and the minutes it takes to come and go.
// Format 5 adds `code` to layers and to the design: see code.js. Format 7 adds the type 'model', drawn by model.js:
//   asset (GLB) or form; z, rotX, rotY, spinX, spinY (degrees a second), lens; act (motion of the file, 0 for none), actSpeed;
//   material ('file' or 'own'), color, metal, rough, emit; light, lightColor, lightDir, lightHigh, ambient, rim, rimColor.
// Format 8 adds to the design
//   settings: [ { id, kind, label, value, min, max, step, options: [ { label, value } ], when } ], what people may change;
//     kind is slider, check, choice, color, text or title, and `when` the id of a check without which it is not shown;
// and to a layer
//   bind: { field: id of a setting that gives its value }, showWhen: { setting, is }: seen only while a choice says so.
// Format 9 adds `effects` to a layer: see effects.js; their keyframes are in the track 'fx <id>'. And the types
//   adjust: effects on what is under it, `only`: on the layers of its group; lamp: a light for the effect 'light'.
// Format 10 adds the type path (points, closed: see particles.js). `way`, wayAt, waySpeed, wayTurn: the path a layer goes along;
//   curve, curveAt, curveSpeed: the path a text is written on. More about particles: from ring, path (fromPath) and picture (fromAsset),
//   burst, wait, vary, slow, swirl, sizeEnd, tints, tint2, tint3, trail, floor, cells, onBass, onDeath and deathCount.
// Also `loop` of the design: 'loop' (as before), 'mirror' (there and back), 'once', or 'day' (the length is the whole day);
// the ease 'step', which stays and then jumps; keys of blur, glow, tone, warp, radius, count and volume;
//   text: back, backColor, backOpacity, backPad, backRadius; wrap (pixels), maxLines, leading (percent);
//   cover (a picture: the cover of the music that plays) and coverFade (ms); {title}, {artist} and {album} in a text; whenPlaying;
//   anchor: the edge or corner of the screen a layer keeps its distance to.
// Format 11 has SVG pictures. Format 12 adds the type music, which is heard and not seen (music.js): files, volume,
//   order ('round', 'mixed' or 'once'), overlap (seconds of the change between two files), duck (silent while a media player plays).
// Format 14 adds `page` to the design: it lies over a web page that was not made in the editor, and is clear where no layer is.
//   { bright, contrast, saturate, hue, blur }: how that page looks. Nothing in the picture acts on it.
// Format 13 adds the type canvas, drawn by the function `draw` of its code; the effect 'shader' with GLSL of its own in `code`;
//   and code that wants the keyboard.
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
        this.pointed = false; // whether the mouse has been seen at all
        this.touch = new Map(); // layer → { heat, seen, flipped, pressed }
        this.look = { x: 0, y: 0 };
        this.paused = false;
        this.frame = 0;
        this.timer = 0;
        this.last = 0;
        this.start = performance.now();
        this.sheets = new Map(); // layer → canvases for its effects
        this.drawn = new Map(); // layer → what its code drew last
        this.wrong = new Map(); // 'layer effect' → what is wrong with a shader of one's own
        this.placed_ = {}; // how much larger than the design a layer that draws itself is seen
        this.keysDown = new Map();
        this.drops = []; // where the mouse was, for the effect that makes waves
        this.voices = new Map(); // sound file → audio elements that play it, a few at a time
        this.held = null; // the layer whose code got the button going down
        this.user = {}; // values from the wallpaper's settings
        this.chosen = {}; // those of the design's own settings, by id
        this.memory = {}; // what code keeps, while the wallpaper is edited
        this.track = { title: '', artist: '', album: '', playing: false, position: 0, duration: 0, color: '#ffffff', since: 0, cover: null, before: null, changed: -1e9 }; // what the media player plays
        this.at = 0; // seconds into the keyframes
        this.playing = !this.options.editing;
        this.coded = !this.options.editing; // whether the code of the design runs; in the editor only while it is tried
        this.scripts = null;
        this.music = new Map(); // layer → WallKilnMusic
        this.beat = 0; // their timer
        this.leads = true; // whether this screen is the one that is heard
        this.listening = null; // the music layer that is tried in the editor
        this.set(design);
    }

    set(design) {
        this.design = design;
        const used = new Set();
        for (const l of this.layers) {
            if (l.asset) { used.add(l.asset); this.load(l); }
            for (const name of [l.clip === 'picture' && l.clipAsset, l.mask, l.from === 'picture' && l.fromAsset]) if (name) { used.add(name); this.load({ asset: name }); }
            for (const e of l.effects || []) for (const name of [e.mask, e.asset]) if (name) { used.add(name); this.load({ asset: name }); }
            if (l.fontAsset) this.loadFont(l.fontAsset);
        }
        for (const [name, m] of this.media) if (!used.has(name)) {
            if (m.pause) { m.pause(); m.removeAttribute('src'); m.load(); } else if (m.drop) m.drop();
            this.media.delete(name);
        }
        for (const id of this.sheets.keys()) if (!design.layers.some(l => l.id === id && (this.special(l) || (l.effects || []).length))) this.sheets.delete(id);
        for (const [id, m] of this.drawn) if (!design.layers.some(l => l.id === id && l.type === 'canvas')) { m.close(); this.drawn.delete(id); }
        this.startCode();
        this.tune();
        this.wake();
    }
    picture(id, bitmap) { const was = this.drawn.get(id); if (was) was.close(); this.drawn.set(id, bitmap); }
    // The keyboard, while the wallpaper has it. Held keys come once.
    key(down, code, key) {
        if (!code || down === this.keysDown.has(code)) return;
        if (down) this.keysDown.set(code, key); else this.keysDown.delete(code);
        if (this.scripts) this.scripts.key(down, code, key);
    }
    letGo() { for (const [code, key] of [...this.keysDown]) this.key(false, code, key); }

    // ── Music ──
    tune() {
        const all = this.design.layers.filter(l => l.type === 'music').map(l => l.id);
        for (const [id, m] of this.music) if (!all.includes(id)) { m.end(); this.music.delete(id); }
        for (const id of all) if (!this.music.has(id)) this.music.set(id, new WallKilnMusic(this, id));
        if (!this.music.has(this.listening)) this.listening = null;
        const on = !this.paused && this.music.size > 0 && (!this.options.editing || this.coded || !!this.listening);
        if (on && !this.beat) { this.beatAt = performance.now(); this.beat = setInterval(() => this.stepMusic(), WallKilnMusic.STEP); }
        if (!on && this.beat) { clearInterval(this.beat); this.beat = 0; for (const m of this.music.values()) m.still(); }
    }
    stepMusic() {
        const now = performance.now(), passed = Math.min(2, (now - this.beatAt) / 1000); this.beatAt = now;
        for (const l of this.layers) { const m = this.music.get(l.id); if (m) m.step(l, passed); }
    }
    // The editor plays one layer, from the beginning or from `name`.
    listen(id, name) {
        for (const m of this.music.values()) m.rest();
        this.listening = id || null; this.tune();
        const m = this.listening && this.music.get(id); if (m && name) m.ask('play', name);
    }
    // The host: the same wallpaper may be on several screens, and one of them is heard.
    setLeads(on) { this.leads = !!on; }

    // Run the code of the design, or stop it. The same code goes on as it is.
    run(on) { this.coded = on; this.startCode(); if (!on) for (const m of this.music.values()) if (this.listening !== m.id) m.rest(); this.tune(); this.wake(); }
    startCode() {
        const all = this.coded ? WallKilnScripts.of(this.design) : [], text = JSON.stringify(all);
        if (this.scripts && this.scripts.text === text) return;
        if (this.scripts) { this.scripts.end(); this.scripts = null; }
        if (!all.length) return;
        this.scripts = new WallKilnScripts(this, all, this.options.say || (m => (m.kind === 'error' ? console.error : console.log)('code' + (m.id ? ' of ' + m.id : '') + ': ' + m.text)));
        this.scripts.text = text;
    }

    url(name) { return (this.options.assets || 'assets/') + encodeURIComponent(name) + (this.options.version || ''); }

    load(l) {
        let m = this.media.get(l.asset);
        if (!m && l.type === 'model') { this.media.set(l.asset, WallKilnModel.file(this.url(l.asset), () => this.wake())); return; }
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
    // `plain`: without what the code has set.
    value(l, name, plain) {
        const set = !plain && this.scripts && this.scripts.values.get(l.id);
        // What the user hid stays hidden.
        if (set && name in set && !(name === 'visible' && (l.hidden || (this.user[(l.of || l.id) + '_visible'] === false && l.visible !== false)))) return set[name];
        if (name === 'visible' && l.hidden) return false;
        const v = this.user[(l.of || l.id) + '_' + name];
        return v === undefined ? l[name] : v;
    }
    // The layers with what the settings of the design give them.
    get layers() {
        const made = this.scripts ? this.scripts.copies : [];
        if (!made || !made.length) return this.design.layers.map(l => this.bound(l));
        // Copies that code made are in front of the layer they are of.
        return this.design.layers.flatMap(l => { const o = this.bound(l); return [o, ...made.filter(c => c.of === l.id).map(c => ({ ...o, id: c.id, of: l.id, code: undefined }))]; });
    }
    settings() { return Object.fromEntries((this.design.settings || []).filter(s => s.kind !== 'title').map(s => [s.id, this.setting(s.id)])); }
    // What code keeps: in the storage of the page, under the name of the wallpaper.
    memoryName() { return 'wallkiln:' + (this.design.uid || ''); }
    kept() {
        if (this.options.editing) return this.memory;
        try { const all = JSON.parse(localStorage.getItem(this.memoryName())); return all && typeof all === 'object' ? all : {}; } catch { return {}; }
    }
    keep(news) {
        const all = { ...this.kept() };
        for (const [k, v] of Object.entries(news)) if (v === null) delete all[k]; else if (typeof v === 'string') all[k] = v;
        const text = JSON.stringify(all); if (text.length > WallKilnScripts.KEEPS) return;
        if (this.options.editing) this.memory = all; else try { localStorage.setItem(this.memoryName(), text); } catch { /* it is only not kept */ }
    }

    // ── What the media player plays ──
    static usesMedia(d) {
        return d.layers.some(l => l.cover || l.whenPlaying || (l.type === 'music' && l.duck) || (l.type === 'text' && /\{(title|artist|album)\}/.test(l.text || ''))) || WallKilnScripts.media(d);
    }
    playingNow() {
        const t = this.track, passed = t.playing ? (performance.now() - t.since) / 1000 : 0;
        return { title: t.title, artist: t.artist, album: t.album, playing: t.playing, position: Math.max(0, Math.min(t.duration || 1e9, t.position + passed)), duration: t.duration, color: t.color };
    }
    // The events of a media player, as Wallpaper Engine names them.
    hearMedia(kind, e) {
        const t = this.track, text = v => typeof v === 'string' ? v.slice(0, 500) : '';
        if (!e) return;
        if (kind === 'Properties') { t.title = text(e.title); t.artist = text(e.artist); t.album = text(e.albumTitle); }
        else if (kind === 'Playback') { if (t.playing) t.position = this.playingNow().position; t.since = performance.now(); t.playing = e.state === 1; }
        else if (kind === 'Timeline') { t.position = +e.position || 0; t.duration = +e.duration || 0; t.since = performance.now(); }
        else if (kind === 'Thumbnail') {
            if (/^#[0-9a-f]{6}$/i.test(e.primaryColor)) t.color = e.primaryColor;
            const next = m => { t.before = t.cover; t.cover = m; t.changed = performance.now(); this.wake(); };
            if (typeof e.thumbnail === 'string' && /^(data|blob):/.test(e.thumbnail)) { const m = new Image(); t.next = m; m.onload = () => { if (t.next === m) next(m); }; m.src = e.thumbnail; }
            else { t.next = null; if (t.cover) next(null); }
        }
        this.wake();
    }
    // How far the new cover has come, 0 to 1.
    fresh(l) { const ms = l.coverFade == null ? 600 : +l.coverFade; return ms > 0 ? Math.max(0, Math.min(1, (performance.now() - this.track.changed) / ms)) : 1; }
    drawCover(g, l) {
        const t = this.track, part = this.fresh(l), base = g.globalAlpha, one = (m, alpha) => { if (alpha <= 0) return; g.save(); g.globalAlpha = base * alpha; if (m) this.drawPicture(g, l, m); else if (l.asset) this.drawPicture(g, l, this.media.get(l.asset)); else if (this.options.editing) this.drawPicture(g, l, null); g.restore(); };
        if (part < 1) one(t.before, t.cover ? 1 : 1 - part);
        one(t.cover, part);
    }

    setting(id) {
        const s = (this.design.settings || []).find(s => s.id === id);
        return s && (this.chosen[id] === undefined ? s.value : this.chosen[id]);
    }
    bound(l) {
        if (!l.bind && !l.showWhen) return l;
        const o = { ...l };
        for (const name in l.bind) WallKilnPlayer.give(o, name, WallKilnPlayer.good(l, name, this.setting(l.bind[name]), WallKilnScripts.BINDS));
        if (l.showWhen && l.showWhen.setting) { const v = this.setting(l.showWhen.setting); if (v !== undefined && String(v) !== String(l.showWhen.is)) o.visible = false; }
        if (o.visible === false && l.visible !== false) o.hidden = true; // by the user, so code does not show it
        return o;
    }
    // A value for a field of a layer, or for one of an effect: 'fx e1 amount'.
    static good(l, name, v, fields) {
        if (!name.startsWith('fx ')) return WallKilnScripts.good(name, v, fields);
        const [, id, key] = name.split(' '), e = (l.effects || []).find(e => e.id === id);
        return e && WallKilnEffects.good(e.kind, key, v);
    }
    // Put it into `o`, which is a copy of the layer.
    static give(o, name, v) {
        if (v === undefined) return;
        if (!name.startsWith('fx ')) { o[name] = v; return; }
        const [, id, key] = name.split(' ');
        if (o.effects) o.effects = o.effects.map(e => e.id === id ? { ...e, [key]: v } : e);
    }
    static choice(kind, v) {
        if (kind === 'check') return v === true || v === 'true' || v === 1;
        if (kind === 'slider') return isFinite(+v) ? +v : undefined;
        return kind === 'color' ? WallKilnPlayer.hex(v) : String(v);
    }
    // "1 0.5 0" as #ff8000.
    static hex(v) {
        const c = String(v).trim().split(/\s+/).map(Number);
        return c.length === 3 && c.every(isFinite) ? '#' + c.map(n => Math.round(Math.max(0, Math.min(1, n)) * 255).toString(16).padStart(2, '0')).join('') : undefined;
    }
    applyProperties(p) {
        for (const name in p) {
            const v = p[name] && p[name].value;
            if (v == null) continue;
            const own = (this.design.settings || []).find(s => s.id === name);
            if (own) { this.chosen[name] = WallKilnPlayer.choice(own.kind, v); continue; }
            if (name.endsWith('_color')) {
                const c = WallKilnPlayer.hex(v); if (c) this.user[name] = c;
            } else if (name.endsWith('_visible')) this.user[name] = v === true || v === 'true' || v === 1;
            else if (name.endsWith('_text')) this.user[name] = String(v);
            else if (name.endsWith('_volume') && isFinite(+v)) this.user[name] = Math.max(0, Math.min(100, +v));
        }
        for (const l of this.layers) if (l.type === 'video' && l.bind && l.asset) this.load(l);
        if (this.scripts) this.scripts.stale = true;
        this.wake();
    }

    // ── Time ──
    shown(l) { return this.value(this.bound(l), 'visible') !== false && (!l.whenPlaying || this.track.playing); }
    moves() {
        if (this.options.editing && this.playing) return true;
        if (this.scripts && this.scripts.moves()) return true;
        const on = l => { const t = this.touch.get(l.id); return this.shown(l) !== !!(t && t.flipped) || this.reacting(l); };
        const layers = this.layers;
        return layers.some(l => on(l) && (['video', 'particles', 'sound'].includes(l.type) ||
            (l.anim && l.anim !== 'none') || (l.type === 'image' && l.fps > 0 && (l.cols > 1 || l.rows > 1)) || (l.type === 'model' && this.stirs(l)) || l.bass > 0 || this.bends(l) || this.reacting(l) || (l.cover && this.fresh(l) < 1) || this.flows(l) || (l.way && l.waySpeed) || (l.curve && l.curveSpeed) || (l.keys && this.keysRun()))) ||
            (Math.abs(this.look.x - this.mouse.x) + Math.abs(this.look.y - this.mouse.y) > 0.002 && layers.some(l => l.parallax || l.toMouse || WallKilnEffects.of(l).some(e => WallKilnEffects.KINDS[e.kind].look)));
    }
    flows(l) { return !!l.effects && WallKilnEffects.of(l).some(e => { const m = WallKilnEffects.KINDS[e.kind].moves; return m && m(e, { drops: this.drops.length }); }); }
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
        else if (this.design.layers.some(l => l.type === 'clock' || l.type === 'analog' || l.dayOn || (l.keys && this.design.loop === 'day')))
            this.timer = setTimeout(() => this.wake(), 1003 - Date.now() % 1000);
    }
    setPaused(p) {
        this.paused = !!p;
        if (p) this.letGo();
        if (p) for (const all of this.voices.values()) for (const a of all) a.pause();
        for (const m of this.media.values()) if (m.pause) p ? m.pause() : m.play().catch(() => {});
        this.tune();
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
        if (!this.options.editing) this.at = WallKilnPlayer.along(this.design.loop, this.time, length, this.hour());
        else if (this.playing) this.go(since / 1000, length);
        const keep = Math.exp(-passed / 60);
        let low = 0;
        for (let i = 0; i < 128; i++) {
            const v = Math.max(0, Math.min(1.5, +this.heard[i] || 0));
            this.levels[i] = v + (this.levels[i] - v) * keep;
            if (i % 64 < 8) low += this.levels[i] / 16;
        }
        this.bass += (Math.min(1, low) - this.bass) * 0.35;
        for (const k of ['x', 'y']) this.look[k] += (this.mouse[k] - this.look[k]) * Math.min(1, passed / 180);

        if (this.scripts) this.scripts.frame(passed);

        const g = this.g, W = this.canvas.width, H = this.canvas.height, d = this.design;
        g.setTransform(1, 0, 0, 1, 0, 0);
        g.globalAlpha = 1; g.globalCompositeOperation = 'source-over'; g.filter = 'none'; g.shadowBlur = 0; g.shadowColor = 'transparent';
        if (d.page) g.clearRect(0, 0, W, H); else { g.fillStyle = d.background || '#000'; g.fillRect(0, 0, W, H); }
        // The design fills every screen; what does not fit is cut at its edges.
        const look = this.options.view || { zoom: 1, x: 0, y: 0 }; // the editor may look closer
        const k = (this.options.contain ? Math.min(W / d.width, H / d.height) : Math.max(W / d.width, H / d.height)) * look.zoom;
        this.scale = k; this.left = (W - d.width * k) / 2 + look.x; this.top = (H - d.height * k) / 2 + look.y;
        if (this.layers.some(l => l.onBass)) { const all = this.beats = this.beats || new Map(); all.set(Math.floor(this.time * 10), this.bass); if (all.size > 700) for (const k of [...all.keys()].slice(0, 100)) all.delete(k); }
        if (d.page && this.options.beneath && this.options.pictured) this.pagePicture(g, this.options.beneath, k);
        this.drops = this.drops.filter(d => now - d.born < 3500);
        const layers = this.order(this.layers), alone = new Set(layers.filter(l => l.type === 'adjust' && l.only && l.group && this.shown(l)).map(l => l.group));
        let to = g, apart = null; this.board = this.canvas; this.lamps = layers.filter(l => l.type === 'lamp');
        const join = () => { if (!apart) return; g.save(); g.setTransform(1, 0, 0, 1, 0, 0); g.drawImage(this.board, 0, 0); g.restore(); to = g; apart = null; this.board = this.canvas; };
        for (const l of layers) {
            if (l.type === 'music') continue;
            if (apart && l.group !== apart) join();
            // A group with effects of its own is drawn on a canvas of its own.
            if (!apart && l.group && alone.has(l.group)) { apart = l.group; this.aside = this.aside || document.createElement('canvas'); if (this.aside.width !== W || this.aside.height !== H) { this.aside.width = W; this.aside.height = H; } to = this.aside.getContext('2d'); to.setTransform(1, 0, 0, 1, 0, 0); to.clearRect(0, 0, W, H); this.board = this.aside; }
            const there = this.presence(l, since);
            if (there <= 0.004) continue;
            to.save();
            try { this.layer(to, l, k, there); } catch (e) { console.error(l.type, e); }
            to.restore();
        }
        join();
        if (this.options.drawn) this.options.drawn();
    }

    // ── Keyframes ──
    length() { const s = +this.design.length; return s > 0 ? Math.min(600, s) : 10; }
    // Where the keyframes are after `time` seconds, or at an hour of the day.
    static along(loop, time, length, hour) {
        if (loop === 'day') return hour / 24 * length;
        if (loop === 'once') return Math.max(0, Math.min(length, time));
        if (loop === 'mirror') { const t = ((time % (2 * length)) + 2 * length) % (2 * length); return t > length ? 2 * length - t : t; }
        return ((time % length) + length) % length;
    }
    // In the editor they go on from where they are.
    go(passed, length) {
        if (this.design.loop === 'mirror') {
            const at = this.at + (this.back ? -passed : passed);
            if (at >= length) this.back = true; else if (at <= 0) this.back = false;
            this.at = at > length ? Math.max(0, 2 * length - at) : Math.min(length, Math.abs(at));
        } else { this.back = false; this.at = this.design.loop === 'once' ? Math.min(length, this.at + passed) : (this.at + passed) % length; }
    }
    // Whether keyframes need picture after picture: once is enough for some, and a day goes slowly.
    keysRun() { const how = this.design.loop; return this.playing && how !== 'day' && !(how === 'once' && this.time > this.length() + 0.5); }
    hour() {
        if (this.options.hour != null) return this.options.hour;
        const now = new Date(); return now.getHours() + now.getMinutes() / 60 + now.getSeconds() / 3600;
    }
    // The layer with the values its keyframes and its code give it at this moment.
    now(l) {
        const o = this.keyed(l), set = this.scripts && this.scripts.values.get(l.id);
        if (!set) return o;
        const all = { ...o }; for (const name in set) WallKilnPlayer.give(all, name, set[name]);
        return all;
    }
    keyed(l) {
        if (!l.keys) return this.bound(l);
        const o = { ...l };
        for (const track in l.keys) {
            const keys = l.keys[track];
            if (!Array.isArray(keys) || !keys.length) continue;
            let i = keys.length - 1;
            while (i > 0 && keys[i].t > this.at) i--;
            const a = keys[i], b = keys[i + 1];
            const part = b && this.at > a.t ? WallKilnPlayer.ease(a.e, (this.at - a.t) / (b.t - a.t)) : 0;
            for (const name in a) if (name !== 't' && name !== 'e') WallKilnPlayer.give(o, track.startsWith('fx ') ? track + ' ' + name : name, part ? WallKilnPlayer.between(a[name], b[name], part) : a[name]);
        }
        return this.bound(o); // a setting wins over keyframes
    }
    static ease(kind, x) {
        switch (kind) {
            case 'in': return x * x * x;
            case 'out': return 1 - (1 - x) ** 3;
            case 'in-out': return x < 0.5 ? 4 * x * x * x : 1 - (2 - 2 * x) ** 3 / 2;
            case 'step': return 0;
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
        if (l.way && !this.still(l)) {
            const way = this.wayOf(l.way);
            if (way) { const q = way.at((l.wayAt || 0) / 100 + (l.waySpeed || 0) * this.time / Math.max(1, way.long)); p.x += q.x - l.x; p.y += q.y - l.y; if (l.wayTurn !== false) p.rot += q.rot; }
        }
        if (l.anchor && l.anchor !== 'none') { const d = this.drift(l); p.x += d.x; p.y += d.y; }
        if (l.parallax) { p.x -= this.look.x * l.parallax * 1.2; p.y -= this.look.y * l.parallax * 0.8; }
        if (l.bass) p.size *= 1 + this.bass * l.bass / 100 * 0.35;
        return p;
    }

    // How far a layer goes with its edge of the screen, which shows only a part of the design (`options.part` in the editor).
    drift(l) {
        const d = this.design, k = this.scale, part = this.options.part || (this.options.contain || !k ? null : { x: -this.left / k, y: -this.top / k, w: this.canvas.width / k, h: this.canvas.height / k });
        if (!part || this.still(l)) return { x: 0, y: 0 };
        const on = side => l.anchor.includes(side);
        return { x: on('left') ? part.x : on('right') ? part.x + part.w - d.width : 0, y: on('top') ? part.y : on('bottom') ? part.y + part.h - d.height : 0 };
    }

    // ── The mouse and the time of day ──
    // x and y from -1 to 1 over the screen, in the editor over the wallpaper.
    point(x, y) {
        this.mouse = { x, y }; this.pointed = true; if (!this.listens()) return;
        if (this.scale && this.design.layers.some(l => (l.effects || []).some(e => e.kind === 'cursor'))) {
            const at = this.inDesign(this.mouse), last = this.drops[this.drops.length - 1], far = last ? Math.hypot(at.x - last.x, at.y - last.y) : 1e9;
            if (far > this.design.width / 60) { this.drops.push({ ...at, born: performance.now(), k: Math.min(1, far / (this.design.width / 20)) }); if (this.drops.length > WallKilnEffects.DROPS) this.drops.shift(); }
        }
        this.wake();
    }
    listens() { return (this.scripts && !this.scripts.ended) || this.layers.some(l => l.parallax || l.pull || l.toMouse || (l.effects || []).some(e => e.kind === 'cursor' || e.kind === 'depth') || (l.hover && l.hover !== 'none')); }
    inDesign(m) {
        const d = this.design;
        return this.options.editing ? { x: (m.x + 1) / 2 * d.width, y: (m.y + 1) / 2 * d.height }
            : { x: ((m.x + 1) / 2 * this.canvas.width - this.left) / this.scale, y: ((m.y + 1) / 2 * this.canvas.height - this.top) / this.scale };
    }
    // A point of the design as the layer at `p` sees it, from its middle.
    // The form of a path layer in its own box.
    formOf(id) {
        const raw = id && this.layers.find(o => o.id === id && o.type === 'path'); if (!raw) return null;
        const o = this.now(raw), all = this.ways = this.ways || new Map(), had = all.get(id);
        if (had && had.points === o.points && had.closed === o.closed && had.w === o.w && had.h === o.h) { had.o = o; return had; }
        const made = { points: o.points, closed: o.closed, w: o.w, h: o.h, o, way: new WallKilnWay(o.points, o.closed, o.w, o.h) }; all.set(id, made); return made;
    }
    // A path as it lies in the design.
    wayOf(id) {
        const f = this.formOf(id); if (!f || !f.way.line.length) return null;
        const o = f.o, a = (o.rot || 0) * Math.PI / 180, c = Math.cos(a), s = Math.sin(a), d = o.anchor && o.anchor !== 'none' ? this.drift(o) : { x: 0, y: 0 };
        return { long: f.way.long, closed: f.way.closed, at: part => { const q = f.way.at(part); return { x: o.x + d.x + q.x * c - q.y * s, y: o.y + d.y + q.x * s + q.y * c, rot: q.rot + a }; } };
    }
    // The cells of a 64 x 64 grid where a picture is not clear.
    spotsOf(name) {
        const m = this.ready(name); if (!m) return null;
        this.spots = this.spots || new Map(); if (this.spots.has(name)) return this.spots.get(name);
        const out = [], c = document.createElement('canvas'); c.width = c.height = 64; const g = c.getContext('2d'); g.drawImage(m, 0, 0, 64, 64);
        try { const d = g.getImageData(0, 0, 64, 64).data; for (let i = 0; i < 4096; i++) if (d[i * 4 + 3] > 100) out.push([i % 64, i >> 6]); } catch { /* a page opened as a file: everywhere, then */ }
        this.spots.set(name, out); return out;
    }
    bassAt(time) { const b = this.beats && this.beats.get(Math.floor(time * 10)); return b == null ? this.bass : b; }
    static within(p, at) {
        const x = at.x - p.x, y = at.y - p.y, c = Math.cos(p.rot), s = Math.sin(p.rot);
        return { x: (x * c + y * s) / p.size, y: (y * c - x * s) / p.size };
    }
    under(l) {
        if (!this.pointed || this.scale === undefined || l.type === 'music') return false;
        const o = this.now(l), b = this.box(o), q = WallKilnPlayer.within(this.place(o), this.inDesign(this.mouse));
        return Math.abs(q.x) <= b.w / 2 && Math.abs(q.y) <= b.h / 2;
    }
    feel(l) {
        let t = this.touch.get(l.id);
        if (!t) { t = { heat: 0, seen: this.shown(l) ? 1 : 0, flipped: false, pressed: -1 }; this.touch.set(l.id, t); }
        return t;
    }
    still(l) { return !!this.options.still && this.options.still.includes(l.id); }
    seen(l) { const t = this.touch.get(l.id); return this.shown(l) !== !!(t && t.flipped) && this.daylight(l) > 0.05; }
    press() {
        const code = this.scripts;
        this.held = null;
        if (code) code.pressed('', true);
        if (code && code.clickable({ id: '' })) { code.click(''); this.wake(); } // the code of the wallpaper hears every click
        // Only the front one of those that do something.
        const l = this.order(this.layers).reverse().find(l => ((l.click && l.click !== 'none') || (code && code.pressable(l))) && (this.shown(l) || this.feel(l).flipped) && this.daylight(l) > 0.05 && this.under(l));
        if (!l) { this.wake(); return false; }
        if (code) { code.pressed(l.id, true); this.held = l.id; }
        if (code && code.clickable(l)) code.click(l.id);
        this.feel(l).pressed = this.time || 0;
        if (l.click === 'toggle') {
            const to = l.clickTarget ? this.design.layers.find(o => o.id === l.clickTarget) : l;
            if (to) { const t = this.feel(to); t.flipped = !t.flipped; }
        }
        this.wake();
        return true;
    }
    // The button went up: the layer that got it going down hears it, wherever the mouse is now.
    release() {
        const code = this.scripts;
        if (!code) return;
        code.pressed('', false);
        if (this.held) code.pressed(this.held, false);
        this.held = null;
        this.wake();
    }
    // A sound file of the design, asked for by code. The host mutes the page when sound is off.
    playSound(name, volume) {
        if (this.paused || !(Array.isArray(this.design.sounds) && this.design.sounds.includes(name))) return;
        let all = this.voices.get(name);
        if (!all) { all = []; this.voices.set(name, all); }
        let a = all.find(a => a.paused || a.ended);
        if (!a) {
            if (all.length >= 4) return; // the same sound four times at once is enough
            a = new Audio(this.url(name)); a.preload = 'auto'; all.push(a);
        }
        a.volume = Math.max(0, Math.min(1, (isFinite(volume) ? volume : 100) / 100));
        a.currentTime = 0;
        a.play().catch(() => {});
    }
    reacting(l) {
        const t = this.touch.get(l.id); if (!t) return false;
        return (t.heat > 0.004 && t.heat < 0.996) || (t.seen > 0.004 && t.seen < 0.996) || (t.pressed >= 0 && this.time - t.pressed < 1) ||
            (l.hover === 'shake' && t.heat > 0.004);
    }
    // 1 in its hours, 0 outside of them, between while it comes or goes.
    daylight(l) {
        if (!l.dayOn) return 1;
        const hour = this.hour();
        const from = l.dayFrom == null ? 6 : +l.dayFrom, to = l.dayTo == null ? 18 : +l.dayTo, turn = v => ((v % 24) + 24) % 24, long = turn(to - from);
        if (!long) return 1; // the whole day
        const since = turn(hour - from), soft = Math.min((l.daySoft == null ? 30 : +l.daySoft) / 60, 24 - long);
        // It is there from the first minute to the last one: it comes before and goes after.
        if (since <= long) return 1;
        return soft > 0 ? Math.max(0, 1 - (since - long) / soft, 1 - (24 - since) / soft) : 0;
    }
    // How much of a layer is seen now, and how it takes the mouse.
    presence(l, passed) {
        let alpha = this.shown(l) ? 1 : 0;
        if (l.whenPlaying) this.feel(l); // it comes and goes softly
        const t = this.touch.get(l.id);
        if (t) {
            const want = t.flipped ? 1 - alpha : alpha;
            t.seen += (want - t.seen) * (1 - Math.exp(-Math.min(200, passed) / 90)); if (Math.abs(want - t.seen) < 0.004) t.seen = want;
            alpha = t.seen;
        }
        alpha *= this.daylight(l);
        if (l.hover && l.hover !== 'none') {
            const h = this.feel(l), want = this.still(l) ? (l.hover === 'show' ? 1 : 0) : this.under(l) ? 1 : 0;
            h.heat += (want - h.heat) * (1 - Math.exp(-Math.min(200, passed) / 110)); if (Math.abs(want - h.heat) < 0.004) h.heat = want;
            if (l.hover === 'show') alpha *= h.heat; else if (l.hover === 'hide') alpha *= 1 - h.heat;
        }
        // A picked layer can always be found in the editor.
        return this.still(l) && this.shown(l) ? Math.max(0.3, alpha) : alpha;
    }

    layer(g, l, k, there) {
        l = this.now(l);
        const p = l.type === 'lamp' ? this.lampPlace(l) : this.place(l), t = this.touch.get(l.id);
        p.alpha *= there;
        let light = '';
        if (t && !this.still(l)) {
            if (l.hover === 'grow') p.size *= 1 + t.heat * 0.12;
            else if (l.hover === 'light') light = t.heat > 0.004 ? `brightness(${(1 + t.heat * 0.45).toFixed(3)}) ` : '';
            else if (l.hover === 'shake') p.rot += Math.sin(this.time * 22) * 0.035 * t.heat;
            const x = t.pressed >= 0 ? this.time - t.pressed : 1;
            if (x < 1 && l.click === 'bounce') p.size *= 1 + Math.sin(x * Math.PI * 3) * 0.16 * (1 - x) ** 2;
            else if (x < 1 && l.click === 'spin') p.rot += WallKilnPlayer.ease('in-out', x) * Math.PI * 2;
        }
        this.turned = p.rot; this.placed = p; if (l.type === 'canvas') this.placed_[l.id] = p.size;
        if (l.type === 'particles') this.pulled = l.pull && this.pointed ? { ...WallKilnPlayer.within(p, this.inDesign(this.look)), by: Math.max(-1, Math.min(1, l.pull / 100)) } : null;
        g.translate(this.left, this.top);
        g.scale(k, k);
        g.translate(p.x, p.y);
        g.rotate(p.rot);
        g.scale(p.size, p.size);
        g.globalAlpha = Math.max(0, Math.min(1, p.alpha));
        g.globalCompositeOperation = l.blend || 'source-over';
        const stack = l.effects ? WallKilnEffects.of(l) : [];
        if (l.type === 'adjust' && l.only && this.board !== this.canvas) { const b = this.box(l); g.beginPath(); g.rect(-b.w / 2, -b.h / 2, b.w, b.h); g.clip(); g.globalCompositeOperation = 'copy'; }
        if (stack.length && WallKilnEffects.engine()) { if (light) g.filter = light; this.drawStack(g, l, k * p.size, stack, p); return; }
        // With a mask these act inside the layer, where the mask says.
        const filter = light + (l.mask ? '' : WallKilnPlayer.tones(l)), special = this.special(l);
        if (filter && !this.blurs(l)) g.filter = filter; // else it acts before the blur
        if (l.glow) { g.shadowColor = l.glowColor || '#000000'; g.shadowBlur = l.glow * k; }
        if (special) this.drawSpecial(g, l, k * p.size, filter); else this['draw_' + l.type]?.(g, l);
    }

    // ── Effects ──
    // A layer with a list of effects: everything else it has is drawn on a sheet, and the effects make new pictures of that.
    drawStack(g, l, scale, stack, p) {
        const engine = WallKilnEffects.engine(), box = this.box(l), full = ['image', 'video', 'particles', 'adjust', 'canvas'].includes(l.type) || (l.type === 'shape' && l.shape !== 'ellipse' && !l.radius && !l.stroke);
        const rim = (full ? 0 : (l.stroke || 0) * 2 + (l.size || 0) * 0.3 + 2 + WallKilnEffects.reach(stack) + (this.bends(l) ? Math.min(400, Math.abs(l.warpAmount == null ? 12 : l.warpAmount)) * 2 : 0) + (l.type === 'model' ? Math.max(l.w, l.h) / 2 * (this.modelReach(l, l.blur || 0) - 1) : 0)) + (l.glow || 0) * 2 + (l.blur || 0) * 3 + WallKilnEffects.room(stack, box);
        const w = box.w + rim * 2, h = box.h + rim * 2, s = Math.max(0.01, Math.min(scale, engine.most / Math.max(w, h))), pw = Math.max(1, Math.round(w * s)), ph = Math.max(1, Math.round(h * s));
        const a = this.sheet(l, 'stack', pw, ph), was = this.scale;
        a.save(); a.translate(pw / 2, ph / 2); a.scale(pw / w, ph / h);
        this.scale = s; // for what counts in pixels of the screen
        try {
            const filter = l.mask ? '' : WallKilnPlayer.tones(l);
            if (filter && !this.blurs(l)) a.filter = filter;
            if (l.glow) { a.shadowColor = l.glowColor || '#000000'; a.shadowBlur = l.glow * s; }
            if (l.type === 'adjust') this.under_ = was;
            if (this.special(l)) this.drawSpecial(a, l, s, filter); else this['draw_' + l.type]?.(a, l);
        } finally { this.scale = was; a.restore(); }
        const painting = this.options.painting, more = stack.map((e, i) => {
            const k = WallKilnEffects.KINDS[e.kind], o = { mask: painting && painting.id === l.id && painting.fx === e.id ? painting.canvas : this.ready(e.mask) };
            if (k.asset) o.other = this.otherOf(l, e, i, box, s);
            if (k.mouse) o.drops = this.dropsFor(p, w, h);
            if (k.lamps) o.lamps = this.lampsFor(l, p, w, h);
            if (k.own) { const [x, y] = this.pointed ? this.onSheet(p, this.inDesign(this.look), w, h) : [w / 2, h / 2]; o.mouse = [x / w, y / h]; }
            return o;
        });
        let out;
        // A browser that opens the page as a file gives its pictures to no shader. Then the layer is seen without its effects.
        try { out = engine.run({ picture: a.canvas, pw, ph, w, h, rim, time: this.time, look: this.look, bass: Math.max(0, Math.min(1, this.bass)), effects: stack, more, tell: (e, wrong) => this.tellShader(l, e, wrong) }); }
        catch (e) { if (e.name !== 'SecurityError') throw e; if (!this.barred) console.warn('This browser keeps effects from files.'); this.barred = true; out = { canvas: a.canvas, top: 0 }; }
        g.drawImage(out.canvas, 0, out.top, pw, ph, -w / 2, -h / 2, w, h);
    }
    // What is wrong with a shader is said once.
    tellShader(l, e, wrong) {
        const name = (l.of || l.id) + ' ' + e.id; if ((this.wrong.get(name) || '') === wrong) return;
        this.wrong.set(name, wrong);
        if (this.options.shader) this.options.shader(name, wrong);
        else if (wrong) (this.options.say || (m => console.error('shader of ' + m.id + ': ' + m.text)))({ kind: 'error', id: l.of || l.id, text: 'shader: ' + wrong });
    }
    // The second picture of an effect, fitted to the box like the first one.
    otherOf(l, e, i, box, s) {
        const from = e.layer && WallKilnEffects.KINDS[e.kind].layer ? this.design.layers.find(o => o.id === e.layer && o.id !== l.id) : null, m = from ? null : this.ready(e.asset);
        if (!from && !m) return null;
        const w = Math.max(1, Math.round(box.w * s)), h = Math.max(1, Math.round(box.h * s)), name = m && [e.asset, w, h, l.fit, l.flip].join('|'), all = this.sheets.get(l.id), there = all && all['other' + i];
        if (name && there && there.still === name) return there;
        const a = this.sheet(l, 'other' + i, w, h); a.canvas.still = name || '';
        a.save(); a.translate(w / 2, h / 2); a.scale(w / box.w, h / box.h);
        if (m) this.drawPicture(a, { w: box.w, h: box.h, fit: l.type === 'image' ? l.fit : 'cover', flip: l.flip }, m);
        else if (from.type !== 'adjust') { const o = this.now(from), b = this.box(o), k = Math.max(box.w / b.w, box.h / b.h); a.scale(k, k); this['draw_' + o.type]?.(a, o); }
        a.restore();
        return a.canvas;
    }
    // A point of the design on the sheet of a layer that is at `p`.
    onSheet(p, at, w, h) { const q = WallKilnPlayer.within(p, at); return [q.x + w / 2, q.y + h / 2]; }
    dropsFor(p, w, h) {
        const out = new Float32Array(WallKilnEffects.DROPS * 4), now = performance.now();
        this.drops.forEach((d, i) => out.set([...this.onSheet(p, d, w, h), (now - d.born) / 1000, d.k], i * 4));
        return out;
    }
    lampsFor(l, p, w, h) {
        const n = WallKilnEffects.LAMPS, at = new Float32Array(n * 4), is = new Float32Array(n * 4), way = new Float32Array(n * 4);
        this.lamps.filter(o => this.presence(o, 0) > 0.004).slice(0, n).forEach((raw, i) => {
            const o = this.now(raw), q = this.lampPlace(o), turn = q.rot - p.rot, c = o.color || '#ffffff', r = Math.max(o.w, o.h) / 2 * q.size / p.size;
            at.set([...this.onSheet(p, q, w, h), Math.max(1, o.high == null ? 160 : o.high) / p.size, Math.max(1, r)], i * 4);
            is.set([...[1, 3, 5].map(j => parseInt(c.slice(j, j + 2), 16) / 255), (o.power == null ? 100 : o.power) / 100 * q.alpha * this.presence(raw, 0) * (1 + this.bass * (o.bass || 0) / 100)], i * 4);
            way.set([Math.sin(turn), -Math.cos(turn), Math.cos(Math.min(178, o.spread == null ? 60 : o.spread) / 2 * Math.PI / 180), { spot: 1, sun: 2 }[o.kind] || 0], i * 4);
        });
        return { at, is, way };
    }
    // A lamp may go with the mouse.
    lampPlace(o) { const p = this.place(o); if (o.toMouse && this.pointed && !this.still(o)) { const m = this.inDesign(this.look); p.x = m.x; p.y = m.y; } return p; }
    draw_lamp(g, l) {
        const r = Math.max(l.w, l.h) / 2, c = this.value(l, 'color') || '#ffffff', halo = (l.halo == null ? 20 : l.halo) / 100;
        if (halo > 0 && l.kind !== 'sun') {
            const f = g.createRadialGradient(0, 0, 0, 0, 0, r), hex = a => c + Math.round(Math.max(0, Math.min(1, a)) * 255).toString(16).padStart(2, '0'); f.addColorStop(0, hex(halo)); f.addColorStop(0.35, hex(halo * 0.35)); f.addColorStop(1, hex(0));
            g.fillStyle = f; g.beginPath(); if (l.kind === 'spot') { const a = Math.min(178, l.spread == null ? 60 : l.spread) / 2 * Math.PI / 180; g.moveTo(0, 0); g.arc(0, 0, r, -Math.PI / 2 - a, -Math.PI / 2 + a); } else g.arc(0, 0, r, 0, 7); g.fill();
        }
        // Without a picture it lights it can still be found in the editor.
        if (this.options.editing && this.still(l)) { g.strokeStyle = '#ffc24b'; g.lineWidth = 2; g.beginPath(); g.arc(0, 0, 14, 0, 7); g.stroke(); }
    }
    // What is on the picture already, as the frame of this layer sees it.
    draw_adjust(g, l) {
        const p = this.placed, k = this.under_ || this.scale; this.under_ = 0;
        g.save(); g.beginPath(); g.rect(-l.w / 2, -l.h / 2, l.w, l.h); g.clip();
        g.scale(1 / p.size, 1 / p.size); g.rotate(-p.rot); g.translate(-p.x, -p.y); g.scale(1 / k, 1 / k); g.translate(-this.left, -this.top);
        g.drawImage(this.board, 0, 0); g.restore();
    }
    // Such a layer is drawn on a sheet of its own first, then bent and cut.
    special(l) { return this.blurs(l) || this.bends(l) || !!l.mask || (!!l.clip && l.clip !== 'none'); }
    bends(l) { return !!l.warp && l.warp !== 'none' && l.warpAmount !== 0; }
    // Whether the finished layer is blurred. With a mask that is done inside of it, and a model blurs itself.
    blurs(l) { return l.blur > 0 && !l.mask && l.type !== 'model'; }
    // A picture of w x h pixels, blurred `far` pixels, with room for it at each side. Not by the filter of the
    // canvas: in browsers that draw through Vulkan that now and then leaves stripes. `filter` acts before.
    softened(l, name, from, top, w, h, far, filter) {
        const engine = WallKilnModel.engine(), room = Math.ceil(far * 3), W = w + room * 2, H = h + room * 2;
        // What is blurred needs fewer pixels.
        const s = Math.min(1, WallKilnModel.SOFT / far, (engine ? engine.most : 4096) / Math.max(W, H)), sw = Math.max(1, Math.ceil(W * s)), sh = Math.max(1, Math.ceil(H * s));
        const g = this.sheet(l, name, sw, sh);
        g.filter = (filter || '') + (engine ? '' : 'blur(' + (far * s).toFixed(1) + 'px)') || 'none'; g.imageSmoothingQuality = 'medium';
        g.drawImage(from, 0, top, w, h, room * sw / W, room * sh / H, w * sw / W, h * sh / H);
        g.filter = 'none';
        const p = engine ? engine.soften(g.canvas, far * s) : { canvas: g.canvas, top: 0 };
        return { room, draw: (to, x, y, width, height) => to.drawImage(p.canvas, 0, p.top, sw, sh, x, y, width, height) };
    }
    static tone(l) { return [l.bright, l.contrast, l.saturate].map(v => (v == null ? 100 : v) / 100).concat((l.hue || 0) * Math.PI / 180); }
    static tones(l) {
        const [b, c, s, h] = WallKilnPlayer.tone(l);
        return (b !== 1 ? `brightness(${b}) ` : '') + (c !== 1 ? `contrast(${c}) ` : '') + (s !== 1 ? `saturate(${s}) ` : '') + (h ? `hue-rotate(${h}rad) ` : '');
    }
    // How the page under the layers looks, for a filter in CSS.
    static looksOfPage(page) {
        const p = { ...WallKilnPlayer.PAGE, ...page }, blur = Math.max(0, +p.blur || 0);
        return (WallKilnPlayer.tones(p) + (blur ? `blur(${blur}px)` : '')).trim();
    }
    // Its picture in its place: only previews have it, for the page itself cannot be drawn here.
    pagePicture(g, m, k) {
        const d = this.design, w = d.width * k, h = d.height * k, s = Math.max(w / m.naturalWidth, h / m.naturalHeight);
        g.save(); g.beginPath(); g.rect(this.left, this.top, w, h); g.clip(); g.filter = WallKilnPlayer.looksOfPage(d.page) || 'none';
        g.drawImage(m, this.left + (w - m.naturalWidth * s) / 2, this.top + (h - m.naturalHeight * s) / 2, m.naturalWidth * s, m.naturalHeight * s); g.restore();
    }
    sheet(l, name, w, h) {
        if (!this.sheets.has(l.id)) this.sheets.set(l.id, {});
        const all = this.sheets.get(l.id), c = all[name] || (all[name] = document.createElement('canvas'));
        if (c.width !== w || c.height !== h) { c.width = w; c.height = h; }
        const g = c.getContext('2d');
        g.setTransform(1, 0, 0, 1, 0, 0); g.globalCompositeOperation = 'source-over'; g.filter = 'none'; g.globalAlpha = 1;
        g.clearRect(0, 0, w, h);
        return g;
    }
    // A picture that can be drawn already, or null.
    ready(name) {
        const m = name && this.media.get(name);
        return m && (m.getContext ? m.width : m.complete && m.naturalWidth) ? m : null;
    }
    drawSpecial(g, l, scale, filter) {
        const box = this.box(l);
        // What fills its box to the edge must not come loose from it; the rest gets room to bend.
        const full = ['image', 'video', 'particles', 'adjust', 'canvas'].includes(l.type) || (l.type === 'shape' && l.shape !== 'ellipse' && !l.radius && !l.stroke);
        const bent = this.bends(l) ? Math.min(400, Math.abs(l.warpAmount == null ? 12 : l.warpAmount)) * 2 : 0;
        const rim = full ? 0 : (l.stroke || 0) * 2 + bent + (l.size || 0) * 0.3 + (l.mask ? (l.blur || 0) * 2 : 0) + 2 + (l.type === 'model' ? Math.max(l.w, l.h) / 2 * (this.modelReach(l, l.blur || 0) - 1) : 0);
        const w = box.w + rim * 2, h = box.h + rim * 2, far = this.blurs(l) ? l.blur * this.scale / scale : 0, whole = Math.max(0.01, Math.min(scale, 4096 / Math.max(w, h)));
        // Only blurred: it is drawn small at once.
        const s = far && !this.bends(l) && (!l.clip || l.clip === 'none') ? Math.min(whole, Math.max(0.01, WallKilnModel.SOFT / far)) : whole;
        const pw = Math.max(1, Math.round(w * s)), ph = Math.max(1, Math.round(h * s));
        let a = this.sheet(l, 'plain', pw, ph);
        a.save(); a.translate(pw / 2, ph / 2); a.scale(pw / w, ph / h);
        this['draw_' + l.type]?.(a, l);
        a.restore();
        let from = a.canvas, top = 0;
        const painting = this.options.painting && this.options.painting.id === l.id && !this.options.painting.fx && this.options.painting.canvas;
        const mask = painting || this.ready(l.mask);
        if (this.bends(l) || mask) {
            let soft = null;
            if (mask && l.blur && l.type === 'model') { soft = this.sheet(l, 'soft', pw, ph); soft.save(); soft.translate(pw / 2, ph / 2); soft.scale(pw / w, ph / h); this.draw_model(soft, l, l.blur); soft.restore(); soft = soft.canvas; }
            else if (mask && l.blur) { const b = this.softened(l, 'small', a.canvas, 0, pw, ph, l.blur * s); soft = this.sheet(l, 'soft', pw, ph); b.draw(soft, -b.room, -b.room, pw + b.room * 2, ph + b.room * 2); soft = soft.canvas; }
            const bend = WallKilnPlayer.bender();
            if (bend) {
                from = bend.draw({ picture: a.canvas, soft, mask, w, h, rim, pw, ph, time: this.time * (l.warpSpeed == null ? 50 : l.warpSpeed) / 50,
                    kind: this.bends(l) ? { water: 1, shake: 2, wind: 3 }[l.warp] || 0 : 0, amount: l.warpAmount == null ? 12 : l.warpAmount, wave: Math.max(4, l.warpSize || 160),
                    tone: mask ? WallKilnPlayer.tone(l) : [1, 1, 1, 0] });
                top = from.height - ph; // WebGL counts from below
            }
        }
        if (l.clip && l.clip !== 'none') {
            const cut = this.cutter(l, box, pw, ph, pw / w, ph / h);
            if (cut) {
                const c = this.sheet(l, 'cut', pw, ph);
                c.drawImage(from, 0, top, pw, ph, 0, 0, pw, ph);
                c.globalCompositeOperation = l.clipOut ? 'destination-out' : 'destination-in';
                c.drawImage(cut, 0, 0);
                from = c.canvas; top = 0;
            }
        }
        if (far) {
            const b = this.softened(l, 'small', from, top, pw, ph, far * s, filter), rx = b.room * w / pw, ry = b.room * h / ph;
            b.draw(g, -w / 2 - rx, -h / 2 - ry, w + rx * 2, h + ry * 2);
            return;
        }
        g.drawImage(from, 0, top, pw, ph, -w / 2, -h / 2, w, h);
    }
    // The form a layer is cut to, opaque where it stays.
    cutter(l, box, pw, ph, sx, sy) {
        const c = this.sheet(l, 'form', pw, ph), w = box.w, h = box.h;
        // Its soft edge: the form is made, blurred, and put on a sheet of the same size.
        const soft = () => {
            if (!l.clipSoft) return c.canvas;
            const b = this.softened(l, 'small', c.canvas, 0, pw, ph, l.clipSoft * sx), to = this.sheet(l, 'edge', pw, ph);
            b.draw(to, -b.room, -b.room, pw + b.room * 2, ph + b.room * 2);
            return to.canvas;
        };
        c.translate(pw / 2, ph / 2); c.scale(sx, sy); c.fillStyle = '#fff';
        if (l.clip === 'picture') {
            const m = this.ready(l.clipAsset); if (!m) return null;
            const mw = m.naturalWidth || m.width, mh = m.naturalHeight || m.height, s = Math.min(w / mw, h / mh);
            c.drawImage(l.clipLight ? this.lightOf(l.clipAsset, m) : m, -mw * s / 2, -mh * s / 2, mw * s, mh * s);
            return soft();
        }
        const r = Math.min(w, h) / 2;
        c.beginPath();
        const points = (n, inner, turn) => { for (let i = 0; i < n; i++) { const a = turn + i * 2 * Math.PI / n, q = inner && i % 2 ? r * inner : r; c.lineTo(Math.cos(a) * q, Math.sin(a) * q); } c.closePath(); };
        switch (l.clip) {
            case 'ellipse': c.ellipse(0, 0, w / 2, h / 2, 0, 0, 7); break;
            case 'round': c.roundRect(-w / 2, -h / 2, w, h, r * 0.35); break;
            case 'triangle': c.moveTo(0, -h / 2); c.lineTo(w / 2, h / 2); c.lineTo(-w / 2, h / 2); c.closePath(); break;
            case 'diamond': c.moveTo(0, -h / 2); c.lineTo(w / 2, 0); c.lineTo(0, h / 2); c.lineTo(-w / 2, 0); c.closePath(); break;
            case 'hexagon': points(6, 0, 0); break;
            case 'star': points(10, 0.45, -Math.PI / 2); break;
            case 'heart':
                c.moveTo(0, r * 0.9); c.bezierCurveTo(-r * 1.5, -r * 0.1, -r * 0.8, -r * 1.15, 0, -r * 0.4);
                c.bezierCurveTo(r * 0.8, -r * 1.15, r * 1.5, -r * 0.1, 0, r * 0.9); c.closePath(); break;
            default: c.rect(-w / 2, -h / 2, w, h);
        }
        c.fill();
        return soft();
    }
    // The brightness of a picture as its alpha; made once.
    lightOf(name, m) {
        this.lights = this.lights || new Map();
        if (!this.lights.has(name)) {
            const w = m.naturalWidth || m.width, h = m.naturalHeight || m.height, s = Math.min(1, 2048 / Math.max(w, h)), c = document.createElement('canvas');
            c.width = Math.max(1, Math.round(w * s)); c.height = Math.max(1, Math.round(h * s));
            const g = c.getContext('2d', { willReadFrequently: true }); g.drawImage(m, 0, 0, c.width, c.height);
            const d = g.getImageData(0, 0, c.width, c.height), p = d.data;
            for (let i = 0; i < p.length; i += 4) p[i + 3] = p[i + 3] * (0.2126 * p[i] + 0.7152 * p[i + 1] + 0.0722 * p[i + 2]) / 255;
            g.putImageData(d, 0, 0); this.lights.set(name, c);
        }
        return this.lights.get(name);
    }
    // One WebGL canvas for all players of the page; null where there is no WebGL.
    static bender() {
        if (WallKilnPlayer.bent === undefined) {
            try { WallKilnPlayer.bent = WallKilnPlayer.makeBender(); } catch (e) { console.error('effects', e); WallKilnPlayer.bent = null; }
        }
        return WallKilnPlayer.bent;
    }
    static makeBender() {
        const canvas = document.createElement('canvas');
        const gl = canvas.getContext('webgl', { alpha: true, premultipliedAlpha: true, antialias: false, depth: false });
        if (!gl) return null;
        // The driver started anew: make everything again with the next picture.
        canvas.addEventListener('webglcontextlost', () => { WallKilnPlayer.bent = undefined; });
        const part = (kind, text) => {
            const s = gl.createShader(kind); gl.shaderSource(s, text); gl.compileShader(s);
            if (!gl.getShaderParameter(s, gl.COMPILE_STATUS) && !gl.isContextLost()) throw new Error(gl.getShaderInfoLog(s));
            return s;
        };
        const program = gl.createProgram();
        gl.attachShader(program, part(gl.VERTEX_SHADER, 'attribute vec2 at; varying vec2 uv; void main() { uv = vec2(at.x, 1.0 - at.y); gl_Position = vec4(at * 2.0 - 1.0, 0.0, 1.0); }'));
        gl.attachShader(program, part(gl.FRAGMENT_SHADER, `
            precision highp float;
            varying vec2 uv;
            uniform sampler2D picture, soft, mask;
            uniform vec2 size;
            uniform float rim, time, amount, wave, masked, softened;
            uniform int kind;
            uniform vec4 tone;
            float where(vec2 p) {
                if (masked < 0.5) return 1.0;
                vec2 m = (p * size - rim) / (size - 2.0 * rim);
                return any(lessThan(m, vec2(0.0))) || any(greaterThan(m, vec2(1.0))) ? 0.0 : texture2D(mask, m).a;
            }
            void main() {
                vec2 p = uv * size, d = vec2(0.0);
                float turn = 6.2831853 / wave, t = time;
                if (kind == 1) // water: long waves, flatter than high
                    d = vec2(sin(p.y * turn * 1.9 + t * 1.7) + 0.5 * sin(p.y * turn * 3.7 - t * 2.3 + p.x * turn * 0.6),
                             0.45 * sin(p.x * turn + t * 1.3) + 0.25 * sin(p.x * turn * 2.3 - t * 1.9 + p.y * turn)) / 1.5;
                else if (kind == 2) // hot air: small and quick, rising
                    d = vec2(sin(p.y * turn * 4.0 + t * 7.0 + 2.0 * sin(p.x * turn * 1.7 + t)), 0.6 * sin(p.x * turn * 3.0 + p.y * turn * 2.0 + t * 5.0)) * 0.6;
                else if (kind == 3) { // wind: the lower edge stands, the upper one sways in gusts
                    float high = clamp(1.0 - (p.y - rim) / (size.y - 2.0 * rim), 0.0, 1.0), gust = 0.65 + 0.35 * sin(t * 0.45 + p.x * turn * 0.2);
                    float sway = sin(t * 1.5 + p.x * turn * 0.5) + 0.35 * sin(t * 3.7 + p.x * turn * 1.6 + p.y * turn);
                    d = vec2(sway * gust, 0.12 * sway * sway) * high * sqrt(high);
                }
                float here = where(uv);
                // Bent only where the mask says; its soft edge bends less.
                vec2 q = clamp(uv + d * amount * here / size, 0.0, 1.0);
                vec4 c = texture2D(picture, q);
                if (softened > 0.5) c = mix(c, texture2D(soft, q), here);
                if (c.a > 0.0 && tone != vec4(1.0, 1.0, 1.0, 0.0)) {
                    vec3 v = c.rgb / c.a;
                    v = clamp(v * tone.x, 0.0, 1.0);
                    v = clamp((v - 0.5) * tone.y + 0.5, 0.0, 1.0);
                    v = clamp(mix(vec3(dot(v, vec3(0.213, 0.715, 0.072))), v, tone.z), 0.0, 1.0);
                    float k = cos(tone.w), s = sin(tone.w);
                    v = clamp(vec3(
                        dot(v, vec3(0.213 + k * 0.787 - s * 0.213, 0.715 - k * 0.715 - s * 0.715, 0.072 - k * 0.072 + s * 0.928)),
                        dot(v, vec3(0.213 - k * 0.213 + s * 0.143, 0.715 + k * 0.285 + s * 0.140, 0.072 - k * 0.072 - s * 0.283)),
                        dot(v, vec3(0.213 - k * 0.213 - s * 0.787, 0.715 - k * 0.715 + s * 0.715, 0.072 + k * 0.928 + s * 0.072))), 0.0, 1.0);
                    c.rgb = mix(c.rgb, v * c.a, here);
                }
                gl_FragColor = c;
            }`));
        gl.linkProgram(program); gl.useProgram(program);
        gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]), gl.STATIC_DRAW);
        const at = gl.getAttribLocation(program, 'at'); gl.enableVertexAttribArray(at); gl.vertexAttribPointer(at, 2, gl.FLOAT, false, 0, 0);
        const u = {}; for (const name of ['picture', 'soft', 'mask', 'size', 'rim', 'time', 'amount', 'wave', 'masked', 'softened', 'kind', 'tone']) u[name] = gl.getUniformLocation(program, name);
        gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
        const nothing = document.createElement('canvas'); nothing.width = nothing.height = 1;
        ['picture', 'soft', 'mask'].forEach((name, i) => {
            gl.activeTexture(gl.TEXTURE0 + i); gl.bindTexture(gl.TEXTURE_2D, gl.createTexture()); gl.uniform1i(u[name], i);
            for (const [what, how] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, what, how);
            gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, nothing);
        });
        return {
            draw(o) {
                // It only grows, so that layers of several sizes do not make it anew each time.
                if (canvas.width < o.pw) canvas.width = o.pw;
                if (canvas.height < o.ph) canvas.height = o.ph;
                gl.viewport(0, 0, o.pw, o.ph); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT);
                [o.picture, o.soft, o.mask].forEach((m, i) => { if (m) { gl.activeTexture(gl.TEXTURE0 + i); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, m); } });
                gl.uniform2f(u.size, o.w, o.h); gl.uniform1f(u.rim, o.rim); gl.uniform1f(u.time, o.time); gl.uniform1f(u.amount, o.amount); gl.uniform1f(u.wave, o.wave);
                gl.uniform1f(u.masked, o.mask ? 1 : 0); gl.uniform1f(u.softened, o.soft ? 1 : 0); gl.uniform1i(u.kind, o.kind); gl.uniform4f(u.tone, ...o.tone);
                gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
                return canvas;
            },
        };
    }

    // Width and height of a layer in the design.
    box(l) {
        if (l.type === 'text' || l.type === 'clock') {
            const f = l.curve && this.formOf(l.curve); if (f && f.way.long) return { w: f.w + l.size * 1.5, h: f.h + l.size * 1.5, line: l.size, pad: 0, lines: [this.lines(l).join(' ')], way: f.way };
            const g = this.g;
            g.save();
            this.font(g, l);
            const lines = this.laid(g, l), m = g.measureText('Hg0'), line = l.size * 1.2 * (l.leading == null ? 100 : l.leading) / 100, pad = l.back ? Math.max(0, l.backPad == null ? 24 : +l.backPad) : 0;
            const w = l.wrap > 0 ? +l.wrap : Math.max(10, ...lines.map(t => g.measureText(t).width));
            g.restore();
            return { w: w + pad * 2, h: lines.length * line + pad * 2, line, lines, pad, rise: m.actualBoundingBoxAscent };
        }
        return { w: l.w, h: l.h };
    }

    // Drawn by its code; in the editor it can be found before that has run.
    draw_canvas(g, l) {
        const m = this.drawn.get(l.of || l.id);
        if (m) { g.drawImage(m, -l.w / 2, -l.h / 2, l.w, l.h); return; }
        if (!this.options.editing) return;
        g.strokeStyle = '#ffc24b'; g.lineWidth = 3; g.setLineDash([14, 10]); g.strokeRect(-l.w / 2 + 2, -l.h / 2 + 2, l.w - 4, l.h - 4); g.setLineDash([]);
        g.fillStyle = '#ffc24b'; g.font = '600 ' + Math.max(12, Math.min(48, l.w / 12)) + 'px monospace'; g.textAlign = 'center'; g.textBaseline = 'middle'; g.fillText('draw()', 0, 0);
    }
    draw_image(g, l) { if (l.cover) this.drawCover(g, l); else this.drawPicture(g, l, this.media.get(l.asset)); }
    drawPicture(g, l, m) {
        const W = m && (m.naturalWidth || m.videoWidth || m.width), H = m && (m.naturalHeight || m.videoHeight || m.height);
        if (!W || (m.readyState !== undefined && m.readyState < 2)) {
            if (this.options.editing) { g.fillStyle = 'rgba(128,128,150,0.25)'; g.fillRect(-l.w / 2, -l.h / 2, l.w, l.h); }
            return;
        }
        // A sheet of frames shows one cell: the column the time or the code picks, in the row it names.
        const f = WallKilnPlayer.cell(l, this.time), w = W / f.cols, h = H / f.rows, x0 = f.col * w, y0 = f.row * h;
        if (l.pixel) g.imageSmoothingEnabled = false;
        if (l.flip) g.scale(-1, 1);
        if (l.radius) { g.beginPath(); g.roundRect(-l.w / 2, -l.h / 2, l.w, l.h, Math.min(l.radius, l.w / 2, l.h / 2)); g.clip(); }
        if (l.fit === 'stretch') { g.drawImage(m, x0, y0, w, h, -l.w / 2, -l.h / 2, l.w, l.h); return; }
        if (l.fit === 'contain') {
            const s = Math.min(l.w / w, l.h / h);
            g.drawImage(m, x0, y0, w, h, -w * s / 2, -h * s / 2, w * s, h * s);
            return;
        }
        const s = Math.max(l.w / w, l.h / h), cw = l.w / s, ch = l.h / s;
        g.drawImage(m, x0 + (w - cw) / 2, y0 + (h - ch) / 2, cw, ch, -l.w / 2, -l.h / 2, l.w, l.h);
    }
    // The cell of a sheet of frames that a picture shows now.
    static cell(l, time) {
        const whole = (v, low, high) => Math.max(low, Math.min(high, Math.floor(+v || 0)));
        const cols = whole(l.cols, 1, 64), rows = whole(l.rows, 1, 64);
        const at = l.fps > 0 ? Math.floor(time * Math.min(60, l.fps)) : Math.floor(+l.frame || 0);
        return { cols, rows, col: ((at % cols) + cols) % cols, row: whole(l.row, 0, rows - 1) };
    }
    // The layers in the order they are drawn. Neighbours that are ordered by height are drawn from the top of the
    // screen down, so that what stands lower is in front, as in a view from above.
    order(layers) {
        const out = [];
        for (let i = 0; i < layers.length; i++) {
            if (!layers[i].sortY) { out.push(layers[i]); continue; }
            let j = i;
            while (j < layers.length && layers[j].sortY) j++;
            const foot = l => { const p = this.now(l); return (+p.y || 0) + (+p.h || 0) / 2; };
            out.push(...layers.slice(i, j).map(l => [foot(l), l]).sort((a, b) => a[0] - b[0]).map(e => e[1]));
            i = j - 1;
        }
        return out;
    }
    // Whether code sets how loud a video is.
    loud(l) { const set = this.scripts && this.scripts.values.get(l.id); return !!set && 'volume' in set; }
    draw_video(g, l) {
        const m = this.media.get(l.asset);
        if (m && ((l.keys && l.keys.volume) || this.loud(l))) m.volume = Math.max(0, Math.min(1, (l.volume || 0) / 100));
        this.draw_image(g, l);
    }

    // ── 3D models ──
    model(l) { return l.asset ? this.media.get(l.asset) : WallKilnModel.form(l.form); }
    // Whether a model turns or moves by itself.
    stirs(l) { const m = this.model(l); return !!(l.spinX || l.spinY) || !!(m && m.ok && m.motions[(l.act == null ? 1 : l.act) - 1] && l.actSpeed !== 0); }
    // The picture of a model is larger than its box: what is near the eye and what is blurred goes over the edge.
    modelReach(l, blur) { return WallKilnModel.eye(l).reach + 6 * blur / Math.max(1, Math.min(l.w, l.h)); }
    draw_model(g, l, blur = l.mask ? 0 : l.blur || 0) {
        const m = this.model(l), engine = m && m.ok && WallKilnModel.engine();
        if (!engine) {
            if (this.options.editing) { g.fillStyle = 'rgba(128,128,150,0.25)'; g.fillRect(-l.w / 2, -l.h / 2, l.w, l.h); }
            return;
        }
        // In the editor a picked layer keeps still.
        const t = this.still(l) ? 0 : this.time, o = { ...l, color: this.value(l, 'color'), rotX: (l.rotX || 0) + (l.spinX || 0) * t % 360, rotY: (l.rotY || 0) + (l.spinY || 0) * t % 360 };
        // As many pixels as it takes on the screen.
        const now = g.getTransform(), k = Math.hypot(now.a, now.b) || 1, far = blur * this.scale / k, reach = this.modelReach(l, far), w = l.w * reach, h = l.h * reach;
        const p = engine.draw(m, o, Math.max(w, h) * k, this.turned || 0, this.time, reach, far > 0 ? { x: far / w, y: far / h } : null);
        g.drawImage(p.canvas, 0, p.top, p.size, p.size, -w / 2, -h / 2, w, h);
    }

    font(g, l) {
        const own = l.fontAsset && this.fonts.get(l.fontAsset);
        g.font = (l.italic ? 'italic ' : '') + (l.weight || 400) + ' ' + l.size + 'px ' + (own ? '"' + own + '", ' : '') + (l.font || 'Segoe UI') + ', "Segoe UI", "Noto Sans", sans-serif';
        g.letterSpacing = (l.spacing || 0) + 'px';
    }
    lines(l) { return l.type === 'clock' ? [this.clock(l.format || 'HH:mm')] : this.filled(String(this.value(l, 'text') || '')).split('\n'); }
    filled(text) { return text.includes('{') ? text.replace(/\{(title|artist|album)\}/g, (all, name) => this.track[name]) : text; }
    // The lines as they are drawn: broken where they are too wide, and not more than allowed. `g` has the font.
    laid(g, l) {
        const wide = +l.wrap > 0 ? +l.wrap : 0, most = +l.maxLines > 0 ? Math.floor(l.maxLines) : 0;
        let out = this.lines(l);
        const fits = t => g.measureText(t).width <= wide;
        if (wide) out = out.flatMap(text => {
            const all = []; let line = '';
            for (const word of text.split(' ')) {
                const next = line ? line + ' ' + word : word;
                if (fits(next)) { line = next; continue; }
                if (line) all.push(line);
                // A word wider than the line is broken inside.
                line = ''; for (const c of word) { if (line && !fits(line + c)) { all.push(line); line = ''; } line += c; }
            }
            all.push(line); return all;
        });
        if (!most || out.length <= most) return out;
        out = out.slice(0, most);
        let last = out[most - 1].trimEnd(); while (wide && last && !fits(last + '…')) last = last.slice(0, -1).trimEnd();
        out[most - 1] = last + '…'; return out;
    }
    // Names of days and months are always English, whatever `lang` an older design has.
    clock(format) {
        const now = new Date(), two = n => String(n).padStart(2, '0');
        const name = o => now.toLocaleDateString('en', o);
        const month = style => now.toLocaleDateString('en', { month: style });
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
        const b = this.box(l), lines = b.lines, inner = b.w / 2 - b.pad;
        if (b.way) { this.drawAlong(g, l, b.way, lines[0]); return; }
        if (l.back) {
            const alpha = g.globalAlpha; g.globalAlpha = alpha * (l.backOpacity == null ? 60 : l.backOpacity) / 100;
            g.fillStyle = l.backColor || '#000000'; g.beginPath(); g.roundRect(-b.w / 2, -b.h / 2, b.w, b.h, Math.max(0, Math.min(l.backRadius == null ? 16 : l.backRadius, b.w / 2, b.h / 2))); g.fill();
            g.globalAlpha = alpha; g.shadowBlur = 0; g.shadowColor = 'transparent';
        }
        this.font(g, l);
        g.fillStyle = this.value(l, 'color') || '#fff';
        g.textAlign = l.align || 'center'; g.textBaseline = 'middle';
        const x = l.align === 'left' ? -inner : l.align === 'right' ? inner : 0;
        lines.forEach((t, i) => {
            const y = -b.h / 2 + b.pad + (i + 0.5) * b.line;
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
    // Letters along a path, each turned as the path is there.
    drawAlong(g, l, way, text) {
        this.font(g, l); g.fillStyle = this.value(l, 'color') || '#fff'; g.textAlign = 'center'; g.textBaseline = 'alphabetic';
        const above = -(l.stroke || 0) - l.size * 0.12, long = g.measureText(text).width, start = way.long * (l.curveAt == null ? 50 : l.curveAt) / 100 + (this.still(l) ? 0 : (l.curveSpeed || 0) * this.time) - (l.align === 'left' ? 0 : l.align === 'right' ? long : long / 2);
        if (l.stroke) { g.strokeStyle = l.strokeColor || '#000'; g.lineWidth = l.stroke * 2; g.lineJoin = 'round'; }
        const put = []; let before = 0, done = ''; for (const letter of [...text].slice(0, 2000)) { done += letter; const after = g.measureText(done).width, at = start + (before + after) / 2; before = after; if (letter !== ' ' && way.long && (way.closed || (at >= 0 && at <= way.long))) put.push([letter, way.at(at / way.long)]); }
        g.letterSpacing = '0px';
        for (const back of l.stroke ? [true, false] : [false]) for (const [letter, q] of put) { g.save(); g.translate(q.x, q.y); g.rotate(q.rot); if (back) g.strokeText(letter, 0, above); else g.fillText(letter, 0, above); g.restore(); }
    }
    draw_path(g, l) {
        const f = this.formOf(l.id); if (!f || !(l.stroke > 0) || f.way.line.length < 2) return;
        g.beginPath(); for (const p of f.way.line) g.lineTo(p.x, p.y); if (f.way.closed) g.closePath();
        g.strokeStyle = this.value(l, 'color') || '#fff'; g.lineWidth = l.stroke; g.lineJoin = g.lineCap = 'round'; if (l.dash > 0) g.setLineDash([l.dash, l.dash + l.stroke]); g.stroke(); g.setLineDash([]);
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
        // From the corner of the layer to its middle, and towards the mouse or away from it.
        const mouse = this.pulled, reach = 320;
        const put = (x, y) => {
            x -= w / 2; y -= h / 2;
            if (!mouse) return [x, y];
            const dx = mouse.x - x, dy = mouse.y - y, f = mouse.by * Math.exp(-(dx * dx + dy * dy) / (reach * reach)) * 0.9;
            return [x + dx * f, y + dy * f];
        };
        g.beginPath(); g.rect(-w / 2, -h / 2, w, h); g.clip();
        g.fillStyle = g.strokeStyle = this.value(l, 'color') || '#fff';
        if (kind === 'own') { WallKilnParticles.draw(this, g, l, n, rnd, put, base); return; }
        for (let i = 0; i < n; i++) {
            const a = rnd(i, 1), b = rnd(i, 2), c = rnd(i, 3), near = 0.35 + 0.65 * c;
            let x = a * w, y = b * h, r = 1 + 3 * c, alpha = near;
            if (kind === 'snow') {
                y = wrap(b * h + t * 70 * near, h + 20) - 10; x = wrap(a * w + Math.sin(t * 0.6 + i) * 26 * near, w);
            } else if (kind === 'rain') {
                y = wrap(b * h + t * 1500 * near, h + 60) - 30; x = wrap(a * w - t * 120 * near, w);
                g.globalAlpha = base * near * 0.55; g.lineWidth = 1.4 * size * near;
                const [px, py] = put(x, y); g.beginPath(); g.moveTo(px, py); g.lineTo(px + 2.6 * size, py - 34 * size * near); g.stroke();
                continue;
            } else if (kind === 'stars') {
                r = 0.5 + 1.6 * c * c; alpha = 0.25 + 0.75 * Math.abs(Math.sin(t * (0.3 + c) + i));
            } else if (kind === 'fireflies') {
                x = wrap(x + Math.sin(t * 0.5 * near + i) * 90 + Math.sin(t * 0.23 + i * 2) * 60, w);
                y = wrap(y + Math.cos(t * 0.4 * near + i * 1.7) * 70, h); r = 1.5 + 2.5 * c; alpha = Math.max(0, Math.sin(t * (0.6 + c) + i * 3));
                g.globalAlpha = base * alpha * 0.22; g.beginPath(); g.arc(...put(x, y), r * size * 4, 0, 7); g.fill();
            } else if (kind === 'dust') {
                x = wrap(x + t * 14 * near, w); y = wrap(y - t * 9 * near + Math.sin(t * 0.4 + i) * 12, h); r = 0.8 + 2 * c; alpha = 0.15 + 0.4 * c;
            } else if (kind === 'bubbles') {
                y = wrap(b * h - t * 60 * near, h + 60) - 30; x = wrap(x + Math.sin(t + i) * 14, w); r = 4 + 14 * c;
                g.globalAlpha = base * 0.5 * near; g.lineWidth = 1.5; g.beginPath(); g.arc(...put(x, y), r * size, 0, 7); g.stroke();
                continue;
            }
            g.globalAlpha = base * alpha;
            g.beginPath(); g.arc(...put(x, y), r * size, 0, 7); g.fill();
        }
    }
    // Particles as the user wants them: with a picture, from somewhere, in a direction.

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

WallKilnPlayer.PAGE = { bright: 100, contrast: 100, saturate: 100, hue: 0, blur: 0 };

// On the desktop: draw `design` over the whole window, with the mouse, the keys and the sound.
// `listener` is for the host, as wallpaperPropertyListener.
function wallKilnShow(canvas, design, options) {
    const player = new WallKilnPlayer(canvas, design, options);
    const fit = () => player.resize(Math.round(innerWidth * devicePixelRatio), Math.round(innerHeight * devicePixelRatio));
    addEventListener('resize', () => fit());
    // A page that starts in a window without a size is not always told by `resize` when it gets one.
    new ResizeObserver(() => fit()).observe(document.documentElement);
    addEventListener('mousemove', e => {
        player.point(e.clientX / innerWidth * 2 - 1, e.clientY / innerHeight * 2 - 1);
    });
    addEventListener('mousedown', e => {
        if (e.button) return;
        player.point(e.clientX / innerWidth * 2 - 1, e.clientY / innerHeight * 2 - 1); player.press();
    });
    addEventListener('mouseup', e => {
        if (e.button) return;
        player.point(e.clientX / innerWidth * 2 - 1, e.clientY / innerHeight * 2 - 1); player.release();
    });
    // The desktop hands its keys only to a page that says so.
    if (WallKilnScripts.keyed(design)) {
        window.wallkilnWantsKeys = true;
        for (const kind of ['keydown', 'keyup']) addEventListener(kind, e => { if (!e.repeat) player.key(kind === 'keydown', e.code, e.key); });
        addEventListener('blur', () => player.letGo());
    }
    const listener = {
        applyUserProperties: p => player.applyProperties(p),
        setPaused: p => player.setPaused(p),
        setLeads: on => player.setLeads(on),
    };
    // Asked for only when it is used: WallKiln then listens to the sound.
    if (design.layers.some(l => l.type === 'sound' || l.bass > 0 || (l.bind && l.bind.bass)) || WallKilnScripts.listens(design)) {
        const listen = window['wallpaperRegister' + 'AudioListener'];
        if (listen) listen(v => { player.heard = v; });
    }
    if (WallKilnPlayer.usesMedia(design)) for (const kind of ['Properties', 'Thumbnail', 'Playback', 'Timeline']) {
        const listen = window['wallpaperRegister' + 'Media' + kind + 'Listener'];
        if (listen) listen(e => player.hearMedia(kind, e));
    }
    fit();
    return { player, listener };
}
// The page of a wallpaper has its design in WALLKILN_DESIGN.
if (typeof WALLKILN_DESIGN !== 'undefined') {
    const shown = wallKilnShow(document.getElementById('wallpaper'), WALLKILN_DESIGN, { version: new URL(document.currentScript.src).search });
    window.wallpaperPropertyListener = shown.listener;
    window.player = shown.player;
}
