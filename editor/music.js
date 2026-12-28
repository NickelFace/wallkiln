// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// music.js — a layer that plays music by itself: files one after another, with
// soft changes between them. It goes into the wallpaper in front of player.js.
//
// It has a clock of its own, because a wallpaper in which nothing moves is not
// drawn. The host mutes the page when sound is off in WallKiln, and when the same
// wallpaper is on several screens it says which one is heard (`player.leads`):
// the others play along without a sound, so that one of them can go on.
'use strict';
class WallKilnMusic {
    static STEP = 60; // ms
    static MOST = 50; // files of one layer
    static ORDERS = ['round', 'mixed', 'once'];
    static filesOf(l) { return Array.isArray(l.files) ? [...new Set(l.files.filter(f => typeof f === 'string'))].slice(0, WallKilnMusic.MOST) : []; }

    constructor(player, id) {
        this.player = player; this.id = id;
        this.now = null; this.old = null; // { name, a: the audio element, part: 0 to 1 while it comes or goes }
        this.level = 0; this.wanted = null; // by code: true, false, or null for as the layer says
        this.queue = []; this.round = 0; this.last = null; // the file it is at, also when that cannot be played
        this.bad = new Set(); this.done = false;
    }
    open(name, part) {
        const a = new Audio(this.player.url(name)); a.preload = 'auto';
        const t = { name, a, part };
        a.onerror = () => { this.bad.add(name); this.shut(t); if (this.now === t) this.now = null; if (this.old === t) this.old = null; };
        return t;
    }
    shut(t) { if (t) { t.a.onerror = null; t.a.pause(); t.a.removeAttribute('src'); t.a.load(); } }
    end() { this.shut(this.now); this.shut(this.old); this.now = this.old = null; }
    // As it was before anybody listened or code said something.
    rest() { this.wanted = null; this.level = 0; if (this.done) { this.done = false; this.turn(null); } }
    still() { for (const t of [this.now, this.old]) if (t && !t.a.paused) t.a.pause(); }

    // The file after the present one; null when there is none.
    after(l) {
        const files = WallKilnMusic.filesOf(l), all = files.filter(f => !this.bad.has(f)), at = files.indexOf(this.last);
        if (!all.length) return null;
        const later = files.slice(at + 1).find(f => all.includes(f));
        if (l.order === 'once') return later || null;
        if (l.order !== 'mixed') return later || all[0];
        this.queue = this.queue.filter(f => all.includes(f));
        if (!this.queue.length) {
            // The same on every screen: the hour begins the row of chances.
            let seed = Math.floor(Date.now() / 3.6e6) * 31 + this.round++;
            const chance = () => { seed = (seed + 0x6d2b79f5) | 0; let t = Math.imul(seed ^ (seed >>> 15), 1 | seed); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
            this.queue = [...all];
            for (let i = all.length - 1; i > 0; i--) { const j = Math.floor(chance() * (i + 1)); [this.queue[i], this.queue[j]] = [this.queue[j], this.queue[i]]; }
            if (this.queue.length > 1 && this.queue[0] === this.last) this.queue.push(this.queue.shift());
        }
        return this.queue[0];
    }
    // Go on to `name`, over the seconds in which one goes and the other comes.
    turn(name, soft) {
        this.shut(this.old); this.old = null;
        if (this.now) { if (soft) this.old = this.now; else this.shut(this.now); }
        this.queue = this.queue[0] === name ? this.queue.slice(1) : this.queue;
        this.now = name ? this.open(name, this.old ? 0 : 1) : null; this.last = name || null;
    }
    // What code asks for: 'play' (maybe a certain file), 'stop' or 'next'.
    ask(what, name) {
        const l = this.player.design.layers.find(l => l.id === this.id); if (!l) return;
        if (what === 'stop') { this.wanted = false; return; }
        this.wanted = true;
        if (this.done) { this.done = false; this.turn(null); }
        if (what === 'next') this.turn(this.after(l) || WallKilnMusic.filesOf(l)[0], l.overlap > 0);
        else if (name && WallKilnMusic.filesOf(l).includes(name) && !(this.now && this.now.name === name)) this.turn(name, l.overlap > 0);
    }
    // How loud it should be now, 0 to 1, without the volume.
    aim(raw) {
        const p = this.player;
        if (this.wanted === false || (p.options.editing && p.listening !== this.id && !(p.coded && this.wanted))) return 0;
        const t = p.touch.get(this.id);
        if (p.shown(raw) === !!(t && t.flipped)) return 0;
        // To try it in the editor is to hear it, at any hour and beside any player.
        if (p.options.editing && p.listening === this.id) return 1;
        return raw.duck && p.track.playing ? 0 : p.daylight(raw);
    }
    step(raw, passed) {
        const l = this.player.now(raw), files = WallKilnMusic.filesOf(l), fade = Math.max(0, +l.overlap || 0);
        if (this.now && !files.includes(this.now.name)) this.turn(null);
        if (this.done && l.order !== 'once') this.done = false;
        const aim = this.done || !files.length ? 0 : this.aim(l), by = passed / Math.max(0.3, fade);
        this.level = this.level < aim ? Math.min(aim, this.level + by) : Math.max(aim, this.level - by);
        if (this.level <= 0) { this.still(); return; } // it goes on from here later
        if (!this.now) { const name = this.after(l); if (!name) { this.done = l.order === 'once'; return; } this.turn(name, false); }
        let t = this.now; const left = t.a.duration - t.a.currentTime, next = this.after(l);
        // A file shorter than two changes is played as it is.
        const soft = fade > 0 && t.a.duration > fade * 2 + 1;
        if (t.a.ended || (soft && next && left <= fade)) {
            if (!next) { this.done = true; this.level = 0; this.turn(null); return; }
            this.turn(next, soft && !t.a.ended); t = this.now;
        }
        t.part = Math.min(1, t.part + passed / Math.max(0.05, fade));
        if (this.old) { this.old.part = Math.max(0, this.old.part - passed / Math.max(0.05, fade)); if (!this.old.part || this.old.a.ended) { this.shut(this.old); this.old = null; } }
        const loud = this.level * Math.max(0, Math.min(1, (+this.player.value(l, 'volume') || 0) / 100));
        for (const o of [this.now, this.old]) {
            if (!o) continue;
            const last = o === this.now && soft && !next && left < fade ? Math.max(0, left / fade) : 1;
            o.a.volume = Math.max(0, Math.min(1, loud * last * Math.sin(o.part * Math.PI / 2)));
            o.a.muted = !this.player.leads;
            if (o.a.paused && !o.a.ended) o.a.play().catch(() => {});
        }
    }
}
