// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// files.js — pictures and videos from the computer, copy and paste, and saving.
'use strict';
let saving = false;

async function send(path, body) {
    const r = await fetch(path, { method: 'POST', body });
    const text = await r.text();
    if (!r.ok) throw new Error(text || r.status);
    return text ? JSON.parse(text) : {};
}
async function upload(files) {
    const names = [];
    const models = await converted([...files]); if (models) return models;
    files = await packed([...files]);
    for (const f of files) { status(T('Adding ', 'Добавляю ') + f.name + '…'); names.push((await send('upload?name=' + encodeURIComponent(f.name), f)).name); }
    status('');
    return names;
}
// A .gltf and the files it names become one GLB; only that is kept with the wallpaper.
async function packed(files) {
    if (!files.some(f => /\.gltf$/i.test(f.name))) return files;
    if (files.filter(f => /\.gltf$/i.test(f.name)).length > 1) throw new Error(T('One .gltf at a time, please.', 'Пожалуйста, по одному .gltf за раз.'));
    const main = files.find(f => /\.gltf$/i.test(f.name)), all = await Promise.all(files.map(async f => ({ name: f.name, bytes: new Uint8Array(await f.arrayBuffer()) })));
    return [new File([WallKilnModel.pack(all)], main.name.replace(/\.gltf$/i, '.glb'))];
}
function browse(accept, then) {
    const i = $('file'); i.accept = accept; i.value = '';
    i.onchange = async () => { try { if (i.files.length) then(await upload(i.files)); } catch (e) { status(e.message, true); } };
    i.click();
}
const HEARS = /\.(ogg|mp3|wav)$/i;
const kindOf = name => HEARS.test(name) ? 'music' : /\.(mp4|webm)$/i.test(name) ? 'video' : /\.glb$/i.test(name) ? 'model' : 'image';
async function place(files) {
    try {
        const names = await upload(files), heard = names.filter(n => HEARS.test(n));
        if (heard.length) askHeard(heard);
        for (const name of names) {
            if (HEARS.test(name)) continue;
            if (!/\.(ttf|otf|woff2?)$/i.test(name)) { add(kindOf(name), { asset: name, ...(kindOf(name) === 'model' ? FROM_FILE : {}) }); continue; }
            for (const l of picks()) if (l.size != null) l.fontAsset = name;
            change(true); refresh();
        }
    } catch (e) { status(e.message, true); }
}
// Files to hear: music of their own, or short sounds that code plays?
function addMusic(names) {
    const l = only();
    if (l && l.type === 'music') { l.files = [...new Set([...l.files, ...names])].slice(0, WallKilnMusic.MOST); change(true); drawFields(); } else add('music', { files: names.slice(0, WallKilnMusic.MOST) });
}
function askHeard(names) {
    const d = $('heard'), l = only(); if (l && l.type === 'music') { addMusic(names); return; }
    d.querySelector('h1').textContent = names.length > 1 ? T('Files: ', 'Файлов: ') + names.length : names[0];
    d.querySelector('p').textContent = T('Music plays by itself, one file after another. A sound is heard when the code of the wallpaper asks for it.', 'Музыка играет сама, файл за файлом. Звук слышен, когда его включает код обоев.');
    $('heard-music').textContent = T('Music', 'Музыка'); $('heard-sound').textContent = T('Sound for code', 'Звук для кода'); $('heard-no').textContent = T('Cancel', 'Отмена');
    $('heard-music').onclick = () => { d.close(); addMusic(names); }; $('heard-sound').onclick = () => { d.close(); addSounds(names); }; $('heard-no').onclick = () => d.close();
    d.showModal();
}
const stageBox = $('stage');
stageBox.ondragover = e => { if (e.dataTransfer.types.includes('Files')) { e.preventDefault(); stageBox.classList.add('drop'); } };
stageBox.ondragleave = () => stageBox.classList.remove('drop');
stageBox.ondrop = e => { e.preventDefault(); stageBox.classList.remove('drop'); if (e.dataTransfer.files.length) place([...e.dataTransfer.files]); };

// ── Copy and paste ──
// Layers go through the clipboard as text. What comes from another editor
// window has no files here, so its pictures and videos are left out.
const CLIP_KEY = 'wallkiln-key:', CLIP = 'wallkiln-layers:', HERE = crypto.randomUUID();
const typing = () => /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement.tagName) && !/^(range|checkbox|color)$/.test(document.activeElement.type);
const busy = () => typing() || !!document.querySelector('dialog[open]');
let pasted = 0;
for (const kind of ['copy', 'cut']) addEventListener(kind, e => {
    if (busy() || !picked.length) return;
    if (pickedKey) {
        e.preventDefault(); e.clipboardData.setData('text/plain', CLIP_KEY + JSON.stringify({ track: pickedKey.track, key: pickedKey.key }));
        if (kind === 'cut') removeKey(); return;
    }
    e.preventDefault(); e.clipboardData.setData('text/plain', CLIP + JSON.stringify({ from: HERE, layers: picks() })); pasted = 0;
    if (kind === 'cut') remove();
});
addEventListener('paste', e => {
    if (busy()) return;
    const text = e.clipboardData.getData('text/plain'), files = [...e.clipboardData.files];
    if (text.startsWith(CLIP_KEY)) { e.preventDefault(); pasteKey(text.slice(CLIP_KEY.length)); }
    else if (text.startsWith(CLIP)) {
        e.preventDefault();
        try {
            const clip = JSON.parse(text.slice(CLIP.length));
            const layers = clip.layers.filter(l => TYPES[l.type] && (clip.from === HERE || (!l.asset && !l.files))).map(l => ({ ...clone(commonOf(l.type)), ...clone(TYPES[l.type].make), ...l }));
            if (clip.from !== HERE) for (const l of layers) { for (const k of ['fontAsset', 'mask', 'clipAsset', 'fromAsset', 'bind', 'showWhen']) delete l[k]; if (l.clip === 'picture') l.clip = 'none'; for (const e of l.effects || []) { delete e.mask; delete e.asset; delete e.layer; } }
            if (layers.length) insert(layers, 40 * ++pasted);
        } catch { status(T('This cannot be pasted.', 'Это нельзя вставить.'), true); }
    } else if (files.length) { e.preventDefault(); place(files); }
});

// A keyframe goes to the present moment of the picked layer.
function pasteKey(text) {
    const l = only(); if (!l) return;
    try {
        const { track, key } = JSON.parse(text), names = (tracks(l).find(t => t[0] === track) || [])[2];
        if (!names || !names.every(n => typeof key[n] === typeof (holds(player.now(l), track)[n] ?? key[n]))) throw Error();
        play(false); const to = keyNow(l, track); for (const n of names) to[n] = key[n]; to.e = EASES.some(e => e[0] === key.e) ? key.e : 'linear';
        pickedKey = { id: l.id, track, key: to }; useFormat(); change(true); drawTimeline(); drawLayers(); syncFields();
    } catch { status(T('This cannot be pasted.', 'Это нельзя вставить.'), true); }
}

// ── Saving ──
// The picture for the library: the whole wallpaper at the present moment.
async function previewPicture() {
    const was = { ...look }, still = player.options.still; stopBrush();
    Object.assign(look, { zoom: 1, x: 0, y: 0 }); player.options.still = null; player.options.pictured = true; player.draw(performance.now());
    const c = el('canvas', { width: 640, height: 360 });
    // A wallpaper of another shape fills the picture; its edges are cut.
    const k = player.scale, w = Math.min(design.width, design.height * 16 / 9) * k, h = Math.min(design.height, design.width * 9 / 16) * k;
    c.getContext('2d').drawImage(view, player.left + (design.width * k - w) / 2, player.top + (design.height * k - h) / 2, w, h, 0, 0, 640, 360);
    Object.assign(look, was); player.options.still = still; player.options.pictured = false; looked();
    return new Promise(r => c.toBlob(r, 'image/jpeg', 0.9));
}
// Three seconds of the wallpaper as one long picture, a frame under the other; the server makes a GIF of it.
const FRAMES = 36, TILE = 256;
async function movingPicture() {
    const c = el('canvas', { width: TILE, height: TILE * FRAMES }), g = c.getContext('2d'), was = { ...look }, o = player.options, still = o.still, { start, last, at, playing } = player;
    o.pictured = true;
    const real = design.layers.some(l => l.type === 'video' && l.visible !== false); // a video goes on by itself
    for (let i = 0; i < FRAMES; i++) {
        if (real) await new Promise(r => setTimeout(r, 80));
        Object.assign(look, { zoom: 1, x: 0, y: 0 }); o.still = null;
        const now = performance.now(), t = i * 0.08, length = player.length();
        Object.assign(player, { playing: false, start: now - t * 1000, last: now - 80, at: WallKilnPlayer.along(design.loop, t, length, player.hour()) }); player.draw(now);
        const k = player.scale, w = design.width * k, h = design.height * k, s = Math.min(w, h);
        g.drawImage(view, player.left + (w - s) / 2, player.top + (h - s) / 2, s, s, 0, i * TILE, TILE, TILE);
        Object.assign(look, was); o.still = still;
    }
    o.pictured = false; Object.assign(player, { start, last, at, playing }); looked();
    return new Promise(r => c.toBlob(r, 'image/jpeg', 0.92));
}
async function save(quiet) {
    if (saving) return false;
    saving = true; for (const b of ['save', 'apply', 'to-scene']) $(b).disabled = true;
    try {
        await strokes; named(design); useFormat(); if (held) keep();
        status(T('Saving…', 'Сохраняю…'));
        await send('preview', await previewPicture());
        const state = () => JSON.stringify([design, title, describe, tags, license, moving]), before = state();
        if (moving) { stopBrush(); await send('moving', await movingPicture()); }
        const done = await send('save', JSON.stringify({ design, title: title.trim() || T('My wallpaper', 'Мои обои'), description: describe, tags, license, moving, properties: settingsOf(design) }));
        if (state() === before) dirty = false;
        if (!quiet) status(T('Saved to the library: ', 'Сохранено в библиотеку: ') + done.folder);
        return true;
    } catch (e) { status(T('Not saved: ', 'Не сохранено: ') + e.message, true); return false; } finally { saving = false; for (const b of ['save', 'apply', 'to-scene']) $(b).disabled = false; }
}
