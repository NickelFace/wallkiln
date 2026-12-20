// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// frame.js — draws one moment of a design and sends the picture back
// (src/editor/frame.rs opens it in a browser without a window).
'use strict';
(async () => {
    const tell = (path, body) => fetch(path, { method: 'POST', body });
    try {
        const job = await (await fetch('job')).json(), canvas = document.getElementById('view');
        canvas.width = job.width; canvas.height = job.height;
        const player = new WallKilnPlayer(canvas, job.design, { editing: true, hour: job.hour });
        player.setPaused(true);
        const until = (promise, ms) => Promise.race([promise, new Promise(r => setTimeout(r, ms))]);
        const event = (o, ...names) => new Promise(r => { for (const n of names) o.addEventListener(n, r, { once: true }); });
        for (const m of player.media.values()) {
            if (m.tagName !== 'VIDEO') { await until(m.decode().catch(() => {}), 10000); continue; }
            if (m.readyState < 2 && !m.error) await until(event(m, 'loadeddata', 'error'), 10000);
            if (m.duration > 0) { m.pause(); m.currentTime = job.second * m.playbackRate % m.duration; await until(event(m, 'seeked', 'error'), 10000); }
        }
        await until(Promise.all([...player.fonts].map(([name, family]) => new FontFace(family, 'url("' + player.url(name) + '")').load().then(f => document.fonts.add(f)).catch(() => {}))), 10000);
        // As while music plays.
        player.heard = Array.from({ length: 128 }, (_, i) => Math.exp(-(i % 64) / 24) * (0.4 + 0.5 * Math.abs(Math.sin(i % 64 * 1.3))));
        player.playing = false; player.at = job.second % player.length();
        // More than once: the equaliser and the bass rise step by step.
        for (let i = 0; i < 15; i++) { const now = performance.now() + i * 100; player.start = now - job.second * 1000; player.draw(now); }
        const picture = await new Promise(r => canvas.toBlob(r, 'image/jpeg', 0.9));
        await tell('done', picture);
    } catch (e) { await tell('failed', String(e && e.message || e)); }
})();
