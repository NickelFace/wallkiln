// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// main.js — keys, the first window, and starting the editor.
'use strict';

// ── Keys ── Ctrl+C, Ctrl+X and Ctrl+V are in files.js.
addEventListener('keyup', e => { if (trying) player.key(false, e.code, e.key); });
addEventListener('blur', () => player.letGo());
addEventListener('keydown', e => {
    if (document.querySelector('dialog[open]')) return;
    const ctrl = e.ctrlKey || e.metaKey, arrow = e.code.startsWith('Arrow');
    // While it is tried, the wallpaper has the keys as on the desktop.
    if (trying && !ctrl && !e.altKey && e.code !== 'Escape' && e.code !== 'Tab' && !typing() && WallKilnScripts.keyed(design)) { e.preventDefault(); if (!e.repeat) player.key(true, e.code, e.key); return; }
    if (ctrl && e.code === 'KeyS') { e.preventDefault(); save(); return; }
    if (typing()) return;
    // While a picture is brought to life, nothing is picked, moved or removed.
    if (alive && !(ctrl && ['KeyS', 'KeyZ', 'KeyY'].includes(e.code)) && e.code !== 'Escape') return;
    const does = act => { e.preventDefault(); act(); };
    if (ctrl) {
        const act = { KeyZ: e.shiftKey ? redo : undo, KeyY: redo, KeyD: duplicate, KeyG: e.shiftKey ? ungroup : group, Digit0: zoomAll, Numpad0: zoomAll, Equal: () => zoomBy(1.25), NumpadAdd: () => zoomBy(1.25), Minus: () => zoomBy(0.8), NumpadSubtract: () => zoomBy(0.8),
            KeyA: () => select(design.layers.filter(l => !l.locked && l.visible !== false).map(l => l.id)) }[e.code];
        if (act) does(act);
    } else if (e.code === 'Delete' || e.code === 'Backspace') does(() => removePoint() || removeKey() || remove());
    else if (TOOLS.some(t => t[3] === e.code) && !e.altKey) does(() => pickTool(TOOLS.find(t => t[3] === e.code)[0]));
    else if (e.code === 'Escape') { if (brush || pen) stopBrush(); else if (trying) tryOut(false); else if (pickedKey) { pickedKey = null; drawTimeline(); } else select([]); }
    // On a button the space bar presses it.
    else if (e.code === 'Space' && document.activeElement.tagName !== 'BUTTON') does(() => play(!player.playing));
    else if (arrow && document.activeElement === over && free().length) does(() => {
        const n = e.shiftKey ? 10 : 1, dx = { ArrowLeft: -n, ArrowRight: n }[e.code] || 0, dy = { ArrowUp: -n, ArrowDown: n }[e.code] || 0;
        play(false); for (const l of free()) shift(l, dx, dy);
        change(); syncFields(); drawTimeline();
    });
});

// ── The first window ──
function demoSound(t) {
    return Array.from({ length: 128 }, (_, i) => {
        const x = i % 64;
        return Math.max(0, Math.exp(-x / 24) * (0.35 + 0.6 * Math.abs(Math.sin(x * 1.3 + t * 2.1) * Math.cos(x * 0.5 - t * 1.4))) * (0.7 + 0.3 * Math.sin(t * 7)));
    });
}
// A track that does not exist, with a cover drawn here.
function demoTrack(on) {
    const t = player.track;
    if (!on) { Object.assign(t, { title: '', artist: '', album: '', playing: false, cover: null, before: null }); player.wake(); return; }
    if (t.playing) return;
    const c = el('canvas', { width: 300, height: 300 }), g = c.getContext('2d'), f = g.createLinearGradient(0, 0, 300, 300); f.addColorStop(0, '#d9713c'); f.addColorStop(1, '#2b2f45'); g.fillStyle = f; g.fillRect(0, 0, 300, 300);
    g.strokeStyle = '#ffc24b'; g.lineWidth = 6; for (let r = 30; r < 150; r += 24) { g.beginPath(); g.arc(150, 150, r, r / 20, r / 20 + 4.4); g.stroke(); }
    const m = new Image(); m.onload = () => { t.cover = m; player.wake(); }; m.src = c.toDataURL();
    Object.assign(t, { title: T('Sample track', 'Пример трека'), artist: T('Nobody', 'Никто'), album: 'WallKiln', playing: true, position: 42, duration: 210, color: '#d9713c', since: performance.now() }); player.wake();
}
function sample(make) {
    const c = el('canvas', { width: 400, height: 225 });
    if (!make) { const g = c.getContext('2d'); g.fillStyle = '#a3a6bb'; g.font = '300 96px Segoe UI'; g.textAlign = 'center'; g.textBaseline = 'middle'; g.fillText('＋', 200, 112); return c; }
    const d = make(), p = new WallKilnPlayer(c, d, { editing: true });
    // Where something happens: a fifth into the keyframes.
    p.at = p.length() * 0.22; p.heard = demoSound(1); p.paused = true;
    for (let i = 0; i < 12; i++) p.draw(performance.now() + i * 100);
    return c;
}
function showStart() {
    const d = $('start'), cards = d.querySelector('.cards');
    d.querySelector('h1').textContent = T('New wallpaper', 'Новые обои');
    d.querySelector('p').textContent = T('Start from a sample or from your own picture or video. Everything can be changed.', 'Начните с образца, своей картинки или видео. Потом можно изменить всё.');
    cards.replaceChildren(...TEMPLATES.map(([name, make]) => el('button', { onclick: () => {
        d.close();
        if (make) { begin(make()); dirty = !!design.layers.length; if (design.layers.some(l => l.keys)) play(true); }
        else browse(TYPES.image.pick + ',' + TYPES.video.pick, names => { for (const n of names) add(kindOf(n), { asset: n }); if (names.length === 1 && quickFor()) showQuick(); });
    } }, sample(make), el('span', { textContent: name }))));
    d.showModal();
}

function begin(d) {
    design = d; picked = []; pickedKey = null; history = [JSON.stringify(design)]; future = [];
    if (player) { player.at = 0; player.set(design); } else player = new WallKilnPlayer(view, design, { editing: true, contain: true, view: look, sandbox: 'sandbox.html', say: heardCode, shader: heardShader, drawn: () => { placeUnder(); if (player && player.playing) moved(); } });
    showPart(); fit(); refresh();
}

// ── Start ──
function words() {
    document.documentElement.lang = LANGUAGE;
    document.title = T('WallKiln editor', 'Редактор WallKiln');
    for (const [id, text] of [['save', T('Save', 'Сохранить')], ['apply', T('Put on desktop', 'На рабочий стол')], ['about', T('Description…', 'Описание…')], ['to-scene', T('Export as a scene…', 'Экспорт в сцену…')], ['add-open', T('＋ Add a layer', '＋ Добавить слой')], ['tab-layers', T('Layers', 'Слои')], ['tab-scene', T('Scene options', 'Сцена')],
        ['layers-head', T('Layers, front first', 'Слои, верхний — первый')], ['info-ok', T('Done', 'Готово')]]) $(id).textContent = text;
    for (const [id, text] of [['undo', T('Undo (Ctrl+Z)', 'Отменить (Ctrl+Z)')], ['redo', T('Redo (Ctrl+Y)', 'Вернуть (Ctrl+Y)')], ['zoom-out', T('Smaller (Ctrl+−)', 'Мельче (Ctrl+−)')],
        ['zoom-in', T('Larger (Ctrl++)', 'Крупнее (Ctrl++)')], ['zoom-value', T('Show all (Ctrl+0)', 'Всё целиком (Ctrl+0)')]]) $(id).title = $(id).ariaLabel = text;
    $('title').ariaLabel = T('Name of the wallpaper', 'Название обоев'); $('title').placeholder = T('My wallpaper', 'Мои обои');
    $('demo-label').lastElementChild.textContent = T('Sample sound', 'Пример звука');
    $('demo-label').title = T('Let layers with sound and music move in the editor. On the desktop they follow what is playing.', 'Чтобы слои со звуком и музыкой жили в редакторе. На рабочем столе они следуют за тем, что играет.');
    $('info').querySelector('h1').textContent = T('Description', 'Описание'); [T('What others read about the wallpaper', 'Что прочитают об обоях другие'), T('Tags, with commas between them', 'Метки через запятую'), T('License, such as CC BY 4.0', 'Лицензия, например CC BY 4.0'), T('Also a moving preview, 3 seconds (GIF)', 'Ещё и движущееся превью, 3 секунды (GIF)')].forEach((t, i) => { $('info').querySelectorAll('label span')[i].textContent = t; });
}
function actions() {
    for (const [type, t] of Object.entries(TYPES)) $('add').append(el('button', { textContent: t.sign + '  ' + t.name, onclick: () => type === 'music' ? browse(t.pick, names => add(type, { files: names })) : t.pick ? browse(t.pick, names => { for (const n of names) add(type, { asset: n }); }) : add(type) }));
    $('add').append(el('button', { textContent: '♫  ' + T('Album cover', 'Обложка альбома'), onclick: () => add('image', { name: T('Album cover', 'Обложка альбома'), cover: true, w: 480, h: 480, radius: 24 }) }));
    for (const b of $('add').children) b.addEventListener('click', () => { $('add').hidden = true; });
    $('add-open').onclick = () => { $('add').hidden = !$('add').hidden; $('add-open').ariaExpanded = !$('add').hidden; };
    const tab = name => { for (const n of ['layers', 'scene']) { $('pane-' + n).hidden = n !== name; $('tab-' + n).classList.toggle('on', n === name); $('tab-' + n).ariaSelected = n === name; } };
    $('tab-layers').onclick = () => tab('layers'); $('tab-scene').onclick = () => tab('scene'); tab('layers');
    $('undo').onclick = undo; $('redo').onclick = redo;
    $('zoom-out').onclick = () => zoomBy(0.8); $('zoom-in').onclick = () => zoomBy(1.25); $('zoom-value').onclick = zoomAll;
    $('save').onclick = () => save();
    $('apply').onclick = async () => { if (await save(true)) try { await send('apply', ''); status(T('It is on your desktop.', 'Обои на рабочем столе.')); } catch (e) { status(e.message, true); } };
    $('about').onclick = () => { $('describe').value = describe; $('tags').value = tags.join(', '); $('license').value = license; $('moving').checked = moving; $('info').showModal(); }; $('info-ok').onclick = () => $('info').close();
    $('describe').oninput = () => { describe = $('describe').value; dirty = true; };
    $('tags').oninput = () => { tags = [...new Set($('tags').value.split(',').map(t => t.trim().slice(0, 40)).filter(Boolean))].slice(0, 12); dirty = true; };
    $('license').oninput = () => { license = $('license').value; dirty = true; }; $('moving').onchange = () => { moving = $('moving').checked; dirty = true; };
    $('title').oninput = () => { title = $('title').value; dirty = true; };
}
async function main() {
    words(); actions(); startView(); startTimeline(); startCoding(); startObjects(); startQuick(); startExport();
    addEventListener('beforeunload', e => { if (dirty) e.preventDefault(); });
    addEventListener('pagehide', () => navigator.sendBeacon('bye'));
    const ping = () => fetch('ping', { method: 'POST' });
    setInterval(() => ping().catch(() => status(T('WallKiln closed the editor: your changes can no longer be saved.', 'WallKiln закрыл редактор: изменения уже не сохранить.'), true)), 5000);
    ping(); new EventSource('alive');

    const got = await (await fetch('design')).json();
    // Beside the original in the library it needs a name of its own.
    title = (got.title || '') + (got.copy && got.under && got.title ? T(' (copy)', ' (копия)') : ''); describe = got.description || ''; tags = got.tags || []; license = got.license || ''; moving = !!got.moving; $('title').value = title;
    begin(got.design || blank([]));
    startUnder(got.under); player.draw(performance.now());
    new ResizeObserver(fit).observe(stage);
    demoTrack($('demo').checked); $('demo').addEventListener('change', () => demoTrack($('demo').checked));
    setInterval(() => { if ($('demo').checked && (design.layers.some(l => l.type === 'sound' || l.bass > 0) || (trying && WallKilnScripts.listens(design)))) { player.heard = demoSound(performance.now() / 1000); player.wake(); } else player.heard.fill(0); }, 40);
    // The box of a clock changes with the time.
    setInterval(() => { if (!drag) drawOver(); }, 1000);
    document.fonts.ready.then(() => { player.wake(); drawOver(); });
    if (got.fresh) showStart();
    if (got.alive) startAlive();
    if (got.copy) status(got.under ? T('A copy: the original stays as it is. Your layers lie over its page.', 'Это копия: оригинал останется как был. Ваши слои лежат поверх его страницы.') : T('A copy: the original stays as it is.', 'Это копия: оригинал останется как был.'));
}
main().catch(e => status(e.message, true));
