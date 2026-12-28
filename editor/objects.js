// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// objects.js — the window with ready-made objects and files of earlier
// wallpapers, and models that go to Blender and back.
'use strict';

const OBJECTS = { gem: T('Gem', 'Самоцвет'), heart: T('Heart', 'Сердце'), star: T('Star', 'Звезда'), crystals: T('Crystals', 'Кристаллы'), tree: T('Tree', 'Ёлка'), mushroom: T('Mushroom', 'Гриб'), cloud: T('Cloud', 'Облако'), island: T('Island', 'Остров'), planet: T('Planet', 'Планета'), rocket: T('Rocket', 'Ракета'), boat: T('Boat', 'Лодка'), lantern: T('Lantern', 'Фонарь'),
    sun: T('Sun', 'Солнце'), moon: T('Moon', 'Луна'), 'cloud-flat': T('Cloud', 'Облако'), sparkle: T('Sparkle', 'Искра'), snowflake: T('Snowflake', 'Снежинка'), leaf: T('Leaf', 'Лист'), bird: T('Bird', 'Птица'), mountains: T('Mountains', 'Горы'), hills: T('Hills', 'Холмы'), skyline: T('City', 'Город'), sea: T('Sea', 'Море'), lightning: T('Lightning', 'Молния') };
const SORTS = [['', T('Everything', 'Всё')], ['image', T('Pictures', 'Картинки')], ['model', T('3D models', '3D-модели')], ['video', T('Videos', 'Видео')], ['music', T('Music', 'Музыка')]];
const HEAVY = 24 << 20; // bytes; a larger model is shown by its sign

// Pictures of models are drawn one after another, and only those one scrolls to.
let drawing = Promise.resolve();
const watching = new IntersectionObserver(all => { for (const e of all) if (e.isIntersecting) { watching.unobserve(e.target); const c = e.target; drawing = drawing.then(() => c.isConnected && drawModel(c)).catch(() => {}); } });
async function drawModel(c) {
    const [folder, asset] = JSON.parse(c.dataset.from), o = layer('l1', 'model', { ...FROM_FILE, asset, x: 480, y: 270, w: 480, h: 480, rotX: 14, rotY: -28 });
    const p = new WallKilnPlayer(el('canvas', { width: 320, height: 180 }), { format: 7, width: 960, height: 540, background: '#12131c', fps: 1, layers: [o] }, { editing: true, assets: folder }); p.paused = true;
    const m = p.model(o); await m.done;
    if (m.ok) { p.draw(performance.now()); c.getContext('2d').drawImage(p.canvas, 0, 0); } else sign(c, '⬢');
    p.set({ ...p.design, layers: [] });
}
function sign(c, text) { const g = c.getContext('2d'); g.fillStyle = '#a3a6bb'; g.font = '64px sans-serif'; g.textAlign = 'center'; g.textBaseline = 'middle'; g.fillText(text, 160, 90); }
function tile(o, folder, asset, words, hint, take) {
    const url = folder + asset; let face;
    if (o.kind === 'image') face = el('img', { src: url, loading: 'lazy', alt: '' });
    else if (o.kind === 'music') { face = el('canvas', { width: 320, height: 180 }); sign(face, '♪'); }
    else if (o.kind === 'video') face = el('video', { src: url + '#t=0.5', preload: 'metadata', muted: true });
    else { face = el('canvas', { width: 320, height: 180 }); if (o.size > HEAVY) sign(face, '⬢'); else { face.dataset.from = JSON.stringify([folder, asset]); watching.observe(face); } }
    return el('button', { title: hint, onclick: take }, face, el('span', { textContent: words }));
}
async function takeObject(query, kind, name) {
    $('objects').close();
    try { const got = await send('take?' + query, ''); addObject(got.name, kind, name); } catch (e) { status(e.message, true); }
}
// A layer as large as the thing is wide, not a square with room beside it.
async function addObject(asset, kind, name) {
    if (kind === 'music') { addMusic([asset]); return; }
    const l = add(kind, { asset, ...(name ? { name } : {}), ...(kind === 'model' ? FROM_FILE : {}) });
    if (kind !== 'image') return;
    const m = new Image(); m.src = player.url(asset); try { await m.decode(); } catch { return; }
    if (!find(l.id) || !m.naturalWidth) return;
    const wide = m.naturalWidth / m.naturalHeight, k = Math.min(design.width / wide, design.height) * (wide > 2.4 ? 1 : 0.45);
    Object.assign(find(l.id), { w: round(k * wide), h: round(k) }); if (wide > 2.4) find(l.id).y = round(design.height - k / 2);
    change(true); refresh();
}
async function showObjects() {
    const d = $('objects'), cards = d.querySelector('.cards'), kind = $('objects-kind'), text = $('objects-find');
    let got; try { got = await (await fetch('objects')).json(); } catch (e) { status(e.message, true); return; }
    const show = () => {
        const want = text.value.trim().toLowerCase(), fits = (o, words) => (!kind.value || o.kind === kind.value) && words.toLowerCase().includes(want);
        const ready = got.ready.map(o => [o, OBJECTS[o.name.replace(/\.\w+$/, '')] || o.name]).filter(([o, words]) => fits(o, words)), mine = got.mine.filter(o => fits(o, o.name + ' ' + (o.from || '')));
        const part = (title, note_, all) => all.length ? [el('h2', { textContent: title }), ...(note_ ? [note(note_)] : []), ...all] : [];
        cards.replaceChildren(...part(T('Ready-made', 'Готовые'), T('Made for WallKiln, free for everything (CC0).', 'Сделаны для WallKiln, свободны для любого использования (CC0).'), ready.map(([o, words]) => tile(o, 'ready/', o.name, words, words, () => takeObject('ready=' + o.name, o.kind, words)))),
            ...part(T('From your wallpapers', 'Из ваших обоев'), '', mine.map(o => tile(o, 'object/', String(o.id), (o.workshop ? '⚠ ' : '') + o.name, [o.name, o.from, o.license, o.workshop ? T('From the Steam Workshop: pass it on only with the permission of its author.', 'Из мастерской Steam: передавать другим можно только с разрешения автора.') : ''].filter(Boolean).join('\n'), () => takeObject('id=' + o.id, o.kind)))));
        if (!cards.childElementCount) cards.append(note(T('Nothing found.', 'Ничего не найдено.')));
    };
    kind.onchange = text.oninput = show; show(); d.showModal();
}
function startObjects() {
    const d = $('objects');
    d.querySelector('h1').textContent = T('Objects', 'Объекты'); d.querySelector('p').textContent = T('A click puts one into the wallpaper as a layer.', 'Щелчок добавляет объект в обои отдельным слоем.');
    $('objects-kind').append(...SORTS.map(([value, textContent]) => el('option', { value, textContent }))); $('objects-find').placeholder = $('objects-find').ariaLabel = T('Find', 'Найти'); $('objects-kind').ariaLabel = T('Kind', 'Вид');
    $('objects-file').textContent = T('From the computer…', 'С компьютера…'); $('objects-file').onclick = () => { d.close(); browse([TYPES.image.pick, TYPES.video.pick, TYPES.music.pick, MODELS].join(), names => { const heard = names.filter(n => HEARS.test(n)); if (heard.length) askHeard(heard); for (const n of names) if (!/\.(ogg|mp3|wav|ttf|otf|woff2?)$/i.test(n)) addObject(n, kindOf(n)); }); };
    $('objects-new').textContent = T('New model in Blender…', 'Новая модель в Blender…'); $('objects-new').onclick = () => { d.close(); toBlender(null); };
    $('objects-ok').textContent = T('Close', 'Закрыть'); $('objects-ok').onclick = () => d.close(); d.onclose = () => d.querySelector('.cards').replaceChildren();
    $('objects-open').textContent = T('Objects…', 'Объекты…'); $('objects-open').onclick = showObjects;
}

// ── Blender ──
let linked = 0; // the timer that asks what was saved there
const blenderSays = e => /^Blender is needed/.test(e.message) ? T('Blender is needed for this. It is free: install it from blender.org and try again.', 'Для этого нужен Blender. Он бесплатный: установите его с blender.org и попробуйте снова.') : e.message;
// Every layer that shows a model shows what became of it.
function swapModel(old, name) {
    if (old === name) return;
    const all = design.layers.filter(l => l.type === 'model' && l.asset === old); if (!all.length) return;
    for (const l of all) l.asset = name;
    change(true); refresh();
}
async function toBlender(l) {
    status(T('Opening Blender…', 'Открываю Blender…'));
    try {
        const old = l && l.asset, { name } = await send('blender' + (old ? '?name=' + encodeURIComponent(old) : ''), '');
        if (old) swapModel(old, name); else add('model', { asset: name, ...FROM_FILE });
        status(T('Save in Blender (Ctrl+S), and the model changes here.', 'Сохраняйте в Blender (Ctrl+S), и модель обновится здесь.'));
        if (!linked) linked = setTimeout(askBlender, 1500);
    } catch (e) { status(blenderSays(e), true); }
}
async function askBlender() {
    try {
        for (const n of await send('blender-news', '')) if (n.error) status(n.error, true); else { swapModel(n.old, n.name); status(T('The model is as it was saved in Blender.', 'Модель обновлена из Blender.')); }
    } catch { /* the editor says elsewhere that WallKiln is gone */ }
    linked = setTimeout(askBlender, 1500);
}
// Models that only Blender reads, together with the files they came with.
const FOREIGN = /\.(obj|fbx|blend)$/i;
async function converted(files) {
    if (!files.some(f => FOREIGN.test(f.name))) return null;
    const batch = Math.random().toString(36).slice(2, 12) + 'x';
    for (const f of files) await send('raw?batch=' + batch + '&name=' + encodeURIComponent(f.name), f);
    status(T('Blender reads the model…', 'Blender читает модель…'));
    try { const { names } = await send('convert?batch=' + batch, ''); status(''); return names; } catch (e) { throw new Error(blenderSays(e)); }
}
