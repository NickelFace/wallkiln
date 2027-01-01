// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// export.js — the wallpaper as a scene of Wallpaper Engine. Every layer is drawn to a picture by the player, as it
// is now; src/editor/scene.rs makes the files. What a scene cannot take over is said before anything is written.
'use strict';
const INTO_SCENE = ['image', 'text', 'shape', 'path', 'particles'];
const SCENE_SIDE = 4096; // pixels of a picture, at most

// Why a layer stays out of the scene, or ''.
function leftOut(l) {
    if (l.cover || l.whenPlaying || (l.type === 'text' && /\{(title|artist|album)\}/.test(l.text || ''))) return T('shows the music that is playing', 'показывает, что играет');
    // As they are now: what is there only at other hours, or under the mouse, is not.
    if (player.daylight(l) <= 0.05) return T('hours of the day', 'время суток');
    if (l.hover === 'show') return T('reaction to the mouse', 'реакция на мышь');
    return INTO_SCENE.includes(l.type) ? '' : TYPES[l.type] ? TYPES[l.type].name : l.type;
}
// Whether an effect moves by itself, and whether it follows the mouse or the sound. Of a shader of one's own its code says so.
const fxMoves = e => { const m = WallKilnEffects.KINDS[e.kind].moves; return !!m && !!m(e, { drops: 0 }); };
const fxMouse = e => { const k = WallKilnEffects.KINDS[e.kind]; return k.own ? /\b(look|mouse)\b/.test(WallKilnEffects.codeOf(e)) : !!(k.look || k.mouse); };
const fxHears = e => !!WallKilnEffects.KINDS[e.kind].own && /\bbass\b/.test(WallKilnEffects.codeOf(e));
// What a layer that goes into the scene does no longer do there.
function standsStill(l) {
    const out = [], own = l.type === 'particles', p = own ? particlesOf(l) : l, effects = WallKilnEffects.of(l);
    if (l.keys && Object.keys(l.keys).length) out.push(T('keyframes', 'ключевые кадры'));
    if (l.code) out.push(T('code', 'код'));
    if (l.way) out.push(T('movement along a path', 'движение по пути'));
    if (l.fps > 0 && (l.cols > 1 || l.rows > 1) || own && (p.cols > 1 || p.rows > 1)) out.push(T('frames of the picture', 'кадры картинки'));
    if (l.type === 'text' && l.curve && l.curveSpeed) out.push(T('movement of the text', 'движение текста'));
    if (!own && (player.bends(l) || effects.some(fxMoves))) out.push(T('movement of effects', 'движение эффектов'));
    if (l.parallax || l.pull || (l.hover && l.hover !== 'none') || (l.click && l.click !== 'none') || effects.some(fxMouse)) out.push(T('reaction to the mouse', 'реакция на мышь'));
    if (l.bass || p.onBass || effects.some(fxHears)) out.push(T('reaction to sound', 'реакция на звук'));
    if (l.dayOn) out.push(T('hours of the day', 'время суток'));
    if (l.anchor && l.anchor !== 'none') out.push(T('edge of the screen', 'край экрана'));
    if (l.bind || l.showWhen || l.expose) out.push(T('settings for others', 'настройки для других'));
    if (own) {
        if (['path', 'picture'].includes(p.from) || p.burst || p.wait || p.onDeath || (p.floor && p.floor !== 'none') || p.tints > 1) out.push(T('some of what the particles do', 'часть поведения частиц'));
        if (l.anim === 'blink' || effects.length || l.blur || l.glow || l.mask || (l.clip && l.clip !== 'none') || WallKilnPlayer.tones(l) || !['source-over', 'lighter', undefined].includes(l.blend)) out.push(T('looks of the particles', 'вид частиц'));
    }
    return out;
}
// Ready-made particles as one's own, with the speed and size that were picked for them.
function particlesOf(l) {
    if (l.kind === 'own') return { ...OWN, ...l };
    const r = READY[l.kind] || READY.snow, part = v => (v == null ? 50 : v) / 50;
    return { ...OWN, ...r, color: l.color, count: l.count, flow: r.flow * part(l.flow), grain: r.grain * part(l.grain) };
}
// The layers that are seen now, the back one first, and what becomes of them.
function scenePlan() {
    const goes = [], out = [], still = [];
    for (const l of player.order(player.layers)) {
        if (!player.shown(l)) continue;
        const why = leftOut(l), what = why ? [] : standsStill(l);
        if (why) out.push([l.name, why]); else goes.push(l);
        if (what.length) still.push([l.name, what.join(', ')]);
    }
    if (design.page) out.push([T('The page under the layers', 'Страница под слоями'), '']);
    if (design.code) out.push([T('Code of the wallpaper', 'Код обоев'), '']);
    return { goes, out, still };
}

// A layer alone, upright and unmoved, on a canvas with its middle in the middle: { canvas, w, h } in pixels of the design.
function pictureOf(raw) {
    const l = { ...player.now(raw), id: 'for the scene', x: 0, y: 0, rot: 0, opacity: 100, visible: true, anim: 'none', blend: 'source-over', way: '', parallax: 0, bass: 0, anchor: 'none', hover: 'none', click: 'none' };
    for (const k of ['keys', 'bind', 'showWhen', 'code', 'of', 'group']) delete l[k];
    const media = l.type === 'image' ? player.ready(l.asset) : null; if (l.type === 'image' && !media) return null;
    const b = player.box(l), fx = WallKilnEffects.of(l), full = l.type === 'image' && !l.warp && !fx.length;
    const room = Math.min(3000, Math.ceil((l.blur || 0) * 3 + (l.glow || 0) * 2 + (full ? 0 : (l.stroke || 0) * 2 + (l.size || 0) * 0.5 + 4 + (player.bends(l) ? Math.abs(l.warpAmount == null ? 12 : l.warpAmount) * 2 : 0) + WallKilnEffects.room(fx, b) + WallKilnEffects.reach(fx))));
    const w = b.w + room * 2, h = b.h + room * 2;
    // Sharp on a screen of 3840 pixels; a picture gets no more pixels than it has, unless they are to stay sharp.
    let k = Math.max(1, 3840 / design.width);
    if (media && !l.pixel) k = clamp(Math.max((media.naturalWidth || media.width) / (l.cols || 1) / b.w, (media.naturalHeight || media.height) / (l.rows || 1) / b.h), 1, k);
    k = Math.min(k, SCENE_SIDE / Math.max(w, h));
    const c = el('canvas', { width: Math.max(1, Math.round(w * k)), height: Math.max(1, Math.round(h * k)) }), g = c.getContext('2d', { willReadFrequently: true });
    const was = { scale: player.scale, left: player.left, top: player.top, board: player.board };
    Object.assign(player, { scale: k, left: c.width / 2, top: c.height / 2, board: c });
    try { g.save(); player.layer(g, l, k, 1); g.restore(); } finally { Object.assign(player, was); player.sheets.delete(l.id); for (const e of fx) player.wrong.delete(l.id + ' ' + e.id); }
    return trimmed(c, g, k);
}
// Without the empty edges, the same on both sides, so that the middle stays the middle. Null when nothing is on it.
function trimmed(c, g, k) {
    const { width: w, height: h } = c, d = new Uint32Array(g.getImageData(0, 0, w, h).data.buffer);
    let left = w, right = -1, top = h, bottom = -1;
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) if (d[y * w + x] >>> 24) {
        if (x < left) left = x; if (x > right) right = x; if (y < top) top = y; bottom = y;
    }
    if (right < 0) return null;
    const x = Math.min(left, w - 1 - right), y = Math.min(top, h - 1 - bottom), to = el('canvas', { width: w - x * 2, height: h - y * 2 });
    to.getContext('2d').drawImage(c, -x, -y);
    return { canvas: to, w: to.width / k, h: to.height / k };
}
// One particle: the picture picked for it, or a dot. A bubble is a ring.
function spriteOf(l, p) {
    const m = player.ready(p.asset), c = el('canvas', { width: 64, height: 64 }), g = c.getContext('2d');
    if (m) {
        const w = (m.naturalWidth || m.width) / (p.cols || 1), h = (m.naturalHeight || m.height) / (p.rows || 1), s = Math.min(1, 512 / Math.max(w, h));
        // Square, for a particle has one size.
        c.width = c.height = Math.max(1, Math.round(Math.max(w, h) * s)); g.drawImage(m, 0, 0, w, h, (c.width - w * s) / 2, (c.height - h * s) / 2, w * s, h * s);
        return c;
    }
    g.fillStyle = g.strokeStyle = '#fff'; g.lineWidth = 4; g.beginPath(); g.arc(32, 32, l.kind === 'bubbles' ? 29 : 31, 0, 7); if (l.kind === 'bubbles') g.stroke(); else g.fill();
    return c;
}

async function exportScene(plan) {
    if (saving) return;
    saving = true; for (const b of ['save', 'apply', 'to-scene']) $(b).disabled = true;
    try {
        await strokes; play(false); status(T('Exporting…', 'Экспортирую…'));
        const objects = [];
        for (const raw of plan.goes) {
            const l = player.now(raw), name = 'p' + (objects.length + 1), o = { picture: name, name: l.name, x: l.x, y: l.y, rot: l.rot || 0, opacity: (l.opacity == null ? 100 : l.opacity) * player.daylight(l), blend: l.blend, anim: l.anim, speed: l.speed || 50, amount: l.amount };
            let canvas;
            if (l.type === 'particles') {
                const p = particlesOf(l); canvas = spriteOf(l, p);
                for (const n of ['count', 'life', 'dir', 'spread', 'flow', 'vary', 'slow', 'fall', 'sizeEnd', 'swirl', 'turn', 'trail', 'fade', 'from']) o[n] = p[n];
                Object.assign(o, { kind: 'particles', w: l.w, h: l.h, size: (player.ready(p.asset) ? 70 : 10) * p.grain / 50, color: player.ready(p.asset) ? '#ffffff' : player.value(l, 'color') });
            } else {
                const made = pictureOf(raw); if (!made) continue;
                canvas = made.canvas; Object.assign(o, { kind: 'picture', w: made.w, h: made.h });
            }
            await send('scene-picture?name=' + name, await new Promise(r => canvas.toBlob(r, 'image/png')));
            objects.push(o);
        }
        if (!objects.length) throw new Error(T('Nothing in this wallpaper can go into a scene.', 'В этих обоях нечего перенести в сцену.'));
        await send('preview', await previewPicture());
        const done = await send('scene', JSON.stringify({ title: title.trim() || T('My wallpaper', 'Мои обои'), description: describe, tags, license, width: design.width, height: design.height, background: design.background || '#000000', objects }));
        status(T('The scene is in the library: ', 'Сцена в библиотеке: ') + done.folder);
    } catch (e) { status(T('Not exported: ', 'Не экспортировано: ') + e.message, true); } finally { saving = false; for (const b of ['save', 'apply', 'to-scene']) $(b).disabled = false; }
}
function askExport() {
    const plan = scenePlan(), d = $('as-scene');
    const list = (title, all) => all.length ? [head(title), el('ul', {}, ...all.map(([name, what]) => el('li', {}, name || '', ...(what ? [el('span', { textContent: ': ' + what })] : []))))] : [];
    d.querySelector('h1').textContent = T('Export as a scene', 'Экспорт в сцену');
    d.querySelector('p').textContent = T('A second wallpaper appears under Scenes, in the format of Wallpaper Engine. It cannot be edited here; this one stays as it is, and exporting it again replaces the scene.', 'Во вкладке «Сцены» появятся вторые обои, в формате Wallpaper Engine. Изменить их здесь нельзя; эти останутся как есть, а повторный экспорт заменит сцену.');
    d.querySelector('.lost').replaceChildren(...list(T('Left out', 'Не войдёт'), plan.out), ...list(T('Goes without', 'Войдёт без этого'), plan.still));
    if (!plan.goes.length) d.querySelector('.lost').append(note(T('Nothing in this wallpaper can go into a scene.', 'В этих обоях нечего перенести в сцену.')));
    $('as-scene-no').textContent = T('Cancel', 'Отмена'); $('as-scene-ok').textContent = T('Export', 'Экспортировать'); $('as-scene-ok').disabled = !plan.goes.length;
    $('as-scene-no').onclick = () => d.close(); $('as-scene-ok').onclick = () => { d.close(); exportScene(plan); };
    d.showModal();
}
function startExport() { $('to-scene').onclick = askExport; }
