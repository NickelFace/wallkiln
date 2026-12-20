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
    for (const f of files) { status(T('Adding ', 'Добавляю ') + f.name + '…'); names.push((await send('upload?name=' + encodeURIComponent(f.name), f)).name); }
    status('');
    return names;
}
function browse(accept, then) {
    const i = $('file'); i.accept = accept; i.value = '';
    i.onchange = async () => { try { if (i.files.length) then(await upload(i.files)); } catch (e) { status(e.message, true); } };
    i.click();
}
const kindOf = name => /\.(mp4|webm)$/i.test(name) ? 'video' : 'image';
async function place(files) {
    try {
        for (const name of await upload(files)) {
            if (!/\.(ttf|otf|woff2?)$/i.test(name)) { add(kindOf(name), { asset: name }); continue; }
            for (const l of picks()) if (l.size != null) l.fontAsset = name;
            change(true); refresh();
        }
    } catch (e) { status(e.message, true); }
}
const stageBox = $('stage');
stageBox.ondragover = e => { if (e.dataTransfer.types.includes('Files')) { e.preventDefault(); stageBox.classList.add('drop'); } };
stageBox.ondragleave = () => stageBox.classList.remove('drop');
stageBox.ondrop = e => { e.preventDefault(); stageBox.classList.remove('drop'); if (e.dataTransfer.files.length) place([...e.dataTransfer.files]); };

// ── Copy and paste ──
// Layers go through the clipboard as text. What comes from another editor
// window has no files here, so its pictures and videos are left out.
const CLIP = 'wallkiln-layers:', HERE = crypto.randomUUID();
const typing = () => /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement.tagName) && !/^(range|checkbox|color)$/.test(document.activeElement.type);
const busy = () => typing() || !!document.querySelector('dialog[open]');
let pasted = 0;
for (const kind of ['copy', 'cut']) addEventListener(kind, e => {
    if (busy() || !picked.length) return;
    e.preventDefault(); e.clipboardData.setData('text/plain', CLIP + JSON.stringify({ from: HERE, layers: picks() })); pasted = 0;
    if (kind === 'cut') remove();
});
addEventListener('paste', e => {
    if (busy()) return;
    const text = e.clipboardData.getData('text/plain'), files = [...e.clipboardData.files];
    if (text.startsWith(CLIP)) {
        e.preventDefault();
        try {
            const clip = JSON.parse(text.slice(CLIP.length));
            const layers = clip.layers.filter(l => TYPES[l.type] && (clip.from === HERE || !l.asset)).map(l => ({ ...clone(COMMON), ...clone(TYPES[l.type].make), ...l }));
            if (clip.from !== HERE) for (const l of layers) { for (const k of ['fontAsset', 'mask', 'clipAsset']) delete l[k]; if (l.clip === 'picture') l.clip = 'none'; }
            if (layers.length) insert(layers, 40 * ++pasted);
        } catch { status(T('This cannot be pasted.', 'Это нельзя вставить.'), true); }
    } else if (files.length) { e.preventDefault(); place(files); }
});

// ── Saving ──
// The settings other people get for layers marked "In settings".
function properties() {
    const p = {}; let order = 1;
    const rgb = c => [1, 3, 5].map(i => +(parseInt(c.slice(i, i + 2), 16) / 255).toFixed(4)).join(' ');
    for (const l of design.layers) {
        if (!l.expose) continue;
        const name = l.type === 'text' ? l.text.split('\n')[0].slice(0, 40) || l.name : l.name, condition = l.id + '_visible.value';
        p[l.id + '_visible'] = { order: order++, text: name, type: 'bool', value: l.visible !== false };
        if (l.type === 'text') p[l.id + '_text'] = { order: order++, text: T('Text', 'Текст'), type: 'textinput', value: l.text, condition };
        // A colour from the settings would take the place of the keyframes.
        if (/^#[0-9a-f]{6}$/i.test(l.color || '') && !keysOf(l, 'color').length) p[l.id + '_color'] = { order: order++, text: T('Colour', 'Цвет'), type: 'color', value: rgb(l.color), condition };
    }
    return p;
}
// The picture for the library: the whole wallpaper at the present moment.
async function previewPicture() {
    const was = { ...look }, still = player.options.still; stopBrush();
    Object.assign(look, { zoom: 1, x: 0, y: 0 }); player.options.still = null; player.draw(performance.now());
    const c = el('canvas', { width: 640, height: 360 });
    c.getContext('2d').drawImage(view, player.left, player.top, design.width * player.scale, design.height * player.scale, 0, 0, 640, 360);
    Object.assign(look, was); player.options.still = still; looked();
    return new Promise(r => c.toBlob(r, 'image/jpeg', 0.9));
}
async function save(quiet) {
    if (saving) return false;
    saving = true; for (const b of ['save', 'apply']) $(b).disabled = true;
    try {
        await strokes; useFormat(); if (held) keep();
        status(T('Saving…', 'Сохраняю…'));
        await send('preview', await previewPicture());
        const state = () => JSON.stringify([design, title, describe]), before = state();
        const done = await send('save', JSON.stringify({ design, title: title.trim() || T('My wallpaper', 'Мои обои'), description: describe, properties: properties() }));
        if (state() === before) dirty = false;
        if (!quiet) status(T('Saved to the library: ', 'Сохранено в библиотеку: ') + done.folder);
        return true;
    } catch (e) { status(T('Not saved: ', 'Не сохранено: ') + e.message, true); return false; } finally { saving = false; for (const b of ['save', 'apply']) $(b).disabled = false; }
}
