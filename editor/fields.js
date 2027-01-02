// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// fields.js — the settings of what is picked, on the right.
'use strict';

// ── Kinds of fields ── `all` are the objects a field changes: layers, or the design.
const seen = (o, key) => { if (o === design) return o[key]; const v = player.now(o)[key]; return v == null ? COMMON[key] ?? OWN[key] ?? SHEET[key] ?? PLAIN[key] ?? ALONG[key] ?? CURVE[key] : v; }; // earlier layers lack what is new
const put = (all, key, v) => { for (const o of all) if (o === design) o[key] = v; else write(o, key, v); };

function slide(all, key, label, low, high, step) {
    const value = seen(all[0], key) || 0, whole = key === 'opacity' || key === 'volume';
    const range = el('input', { type: 'range', min: low, max: high, step: step || 1, value });
    const num = el('input', { type: 'number', step: step || 1, value: round(value, 2), ariaLabel: label });
    range.oninput = () => { num.value = range.value; put(all, key, +range.value); change(); drawTimeline(); };
    num.oninput = () => {
        if (num.value === '' || !isFinite(+num.value)) return;
        // Typed numbers may go beyond the slider, but not beyond sense.
        const v = clamp(+num.value, low < 0 ? -1e5 : low, whole ? high : Math.max(high, 1e4));
        range.value = v; put(all, key, v); change(); drawTimeline();
    };
    num.dataset.key = key;
    return field(label, el('span', { className: 'slide' }, range, num));
}
function choose(all, key, label, options) {
    const value = seen(all[0], key), s = el('select', {}, ...options.map(([v, t]) => el('option', { value: v, textContent: t })));
    if (!options.some(([v]) => String(v) === String(value))) s.append(el('option', { value, textContent: value }));
    s.value = value;
    s.onchange = () => { put(all, key, typeof options[0][0] === 'number' ? +s.value : s.value); change(true); drawFields(); };
    return field(label, s);
}
function color(all, key, label) {
    const value = seen(all[0], key), i = el('input', { type: 'color', value: /^#[0-9a-f]{6}$/i.test(value) ? value : '#ffffff' });
    i.oninput = () => { put(all, key, i.value); change(); drawTimeline(); };
    i.dataset.key = key;
    return field(label, i);
}
function check(all, key, label, hint) {
    const i = el('input', { type: 'checkbox', checked: !!seen(all[0], key) });
    i.onchange = () => { put(all, key, i.checked); change(true); drawFields(); };
    const f = field(label, i); if (hint) f.title = hint;
    return f;
}
function line(l, key, label, big) {
    const i = big ? el('textarea', { value: l[key] || '', rows: 3 }) : el('input', { type: 'text', value: l[key] || '' });
    i.oninput = () => { l[key] = i.value; change(); if (key === 'name' || key === 'text') drawLayers(); };
    return field(label, i);
}
// The present values in the fields that are there, without making them anew.
function syncFields() {
    const l = only() || picks()[0]; if (!l) return;
    const o = player.now(l);
    for (const i of document.querySelectorAll('#fields input[data-key]')) {
        if (o[i.dataset.key] == null || i === document.activeElement) continue;
        if (i.type === 'color') i.value = o[i.dataset.key]; else { i.value = round(o[i.dataset.key], 2); i.previousSibling.value = i.value; }
    }
    for (const i of document.querySelectorAll('#fields input[data-fx]')) {
        const [id, name] = i.dataset.fx.split(' '), v = ((o.effects || []).find(e => e.id === id) || {})[name]; if (v == null || i === document.activeElement) continue;
        if (i.type === 'color') i.value = v; else { i.value = round(v, 2); i.previousSibling.value = i.value; }
    }
}

// ── Aligning ──
function shift(l, dx, dy) { const o = player.now(l); if (dx) write(l, 'x', round(o.x + dx)); if (dy) write(l, 'y', round(o.y + dy)); }
// One layer, or one group, goes to the edges of the wallpaper; several go to each other's.
function align(how) {
    const all = free(); if (!all.length) return;
    const whole = all.length === 1 || isGroup(), frame = whole ? { x1: 0, y1: 0, x2: design.width, y2: design.height } : bounds(all);
    const move = new Map(all.map(l => [l, bounds(whole ? all : [l])]));
    for (const [l, b] of move) shift(l,
        { left: frame.x1 - b.x1, centre: (frame.x1 + frame.x2 - b.x1 - b.x2) / 2, right: frame.x2 - b.x2 }[how],
        { top: frame.y1 - b.y1, middle: (frame.y1 + frame.y2 - b.y1 - b.y2) / 2, bottom: frame.y2 - b.y2 }[how]);
    change(true); drawFields(); drawTimeline();
}
// The same space between neighbours; the outer two stay.
function spread(axis) {
    const all = free().map(l => ({ l, b: bounds([l]) })), from = axis + '1', to = axis + '2';
    if (all.length < 3) return;
    all.sort((p, q) => p.b[from] + p.b[to] - q.b[from] - q.b[to]);
    const filled = all.reduce((sum, p) => sum + p.b[to] - p.b[from], 0), gap = (all[all.length - 1].b[to] - all[0].b[from] - filled) / (all.length - 1);
    let at = all[0].b[from];
    for (const { l, b } of all) { const d = at - b[from]; shift(l, axis === 'x' ? d : 0, axis === 'y' ? d : 0); at += b[to] - b[from] + gap; }
    change(true); drawFields(); drawTimeline();
}
function alignRow() {
    const b = (sign, hint, how) => el('button', { className: 'icon', textContent: sign, title: hint, ariaLabel: hint, onclick: () => align(how) });
    const r = el('div', { className: 'row tools' }, b('⇤', T('Left', 'По левому краю'), 'left'), b('↔', T('Centre across', 'По центру'), 'centre'), b('⇥', T('Right', 'По правому краю'), 'right'),
        b('⤒', T('Top', 'По верху'), 'top'), b('↕', T('Centre down', 'По середине'), 'middle'), b('⤓', T('Bottom', 'По низу'), 'bottom'));
    if (picked.length > 2 && !isGroup()) r.append(
        el('button', { textContent: T('Spread across', 'Распределить ↔'), onclick: () => spread('x') }), el('button', { textContent: T('Spread down', 'Распределить ↕'), onclick: () => spread('y') }));
    return r;
}

// ── What is shown for what is picked ──
function drawFields() {
    const box = $('fields'), l = only();
    box.replaceChildren(...(l ? layerFields(l) : picked.length ? severalFields(picks()) : nothingFields()));
    $('scene').replaceChildren(...wallpaperFields());
    if (alive) drawAlive();
}

function wallpaperFields() {
    const d = [design];
    return [head(T('Wallpaper', 'Обои')), ...sizeFields(), ...(design.page ? [] : [color(d, 'background', T('Background', 'Фон'))]),
        choose(d, 'fps', T('Smoothness', 'Плавность'), [[30, T('30 fps, lighter', '30 к/с, легче')], [60, T('60 fps', '60 к/с')]]), ...(design.layers.some(l => l.dayOn) || design.loop === 'day' ? [hourField()] : []), ...pageFields(), ...settingFields(), ...codeFields(design), ...soundFields()];
}
// How large the wallpaper is. Everything in it grows or shrinks with it and keeps its place.
const SIZES = [[1920, 1080], [2560, 1440], [3840, 2160], [1920, 1200], [2560, 1080], [3440, 1440], [1080, 1920]];
function resize(w, h) {
    w = clamp(Math.round(w) || design.width, 16, 16384); h = clamp(Math.round(h) || design.height, 16, 16384);
    const was = { w: design.width, h: design.height }, sx = w / was.w, sy = h / was.h, k = Math.min(sx, sy);
    if (sx === 1 && sy === 1) return;
    const grow = (o, whole) => {
        if (o.x != null) o.x = round(o.x * sx); if (o.y != null) o.y = round(o.y * sy);
        if (o.w != null) o.w = Math.max(4, round(o.w * (whole ? sx : k))); if (o.h != null) o.h = Math.max(4, round(o.h * (whole ? sy : k)));
        if (o.size != null) o.size = Math.max(6, round(o.size * k));
        if (o.z) o.z = round(o.z * k);
    };
    for (const l of design.layers) {
        // What covered the whole wallpaper covers it still.
        const whole = l.w === was.w && l.h === was.h && !(l.keys && l.keys.size);
        grow(l, whole);
        for (const keys of Object.values(l.keys || {})) for (const key of keys) grow(key, false);
        for (const n of ['radius', 'stroke', 'spacing', 'blur', 'glow', 'clipSoft', 'warpAmount', 'warpSize', 'wrap', 'backPad', 'backRadius']) for (const o of [l, ...Object.values(l.keys || {}).flat()]) if (o[n]) o[n] = round(o[n] * k, 1);
        for (const n of ['high', 'waySpeed', 'curveSpeed', 'dash', 'swirl']) if (l[n]) l[n] = round(l[n] * k, 1);
        for (const e of l.effects || []) for (const [n, s] of Object.entries((WallKilnEffects.KINDS[e.kind] || { of: {} }).of)) if (s[3] === 'px') for (const o of [e, ...keysOf(l, 'fx ' + e.id)]) if (o[n]) o[n] = round(clamp(o[n] * k, s[1], s[2]), 1);
    }
    design.width = w; design.height = h;
    change(true); fit(); refresh();
}
function sizeFields() {
    const here = design.width + ' × ' + design.height, all = SIZES.map(([w, h]) => w + ' × ' + h);
    const s = el('select', { ariaLabel: T('Size', 'Размер') }, ...[...new Set([here, ...all])].map(t => el('option', { value: t, textContent: t })));
    s.value = here; s.onchange = () => resize(...s.value.split(' × ').map(Number));
    const w = el('input', { type: 'number', min: 16, max: 16384, value: design.width, ariaLabel: T('Width', 'Ширина') }), h = el('input', { type: 'number', min: 16, max: 16384, value: design.height, ariaLabel: T('Height', 'Высота') });
    w.onchange = h.onchange = () => resize(+w.value, +h.value);
    return [field(T('Size', 'Размер'), s), field(T('Own size', 'Свой размер'), el('span', { className: 'pair' }, w, el('span', { textContent: '×' }), h)),
        ...(WallKilnScripts.of(design).length ? [note(T('Code keeps the numbers written in it: look through it after a change of size.', 'Код сохраняет записанные в нём числа: просмотрите его после смены размера.'))] : [])];
}
function nothingFields() {
    return [head(T('Nothing is picked', 'Ничего не выбрано')),
        note(T('Pick a layer to change it. Drag to move, pull a corner to resize, the round handle to turn. Shift and a click picks several, Shift and a drag draws a frame around them.',
            'Выберите слой, чтобы изменить его. Тяните, чтобы двигать; за угол — менять размер; за круглую ручку — поворачивать. Shift и щелчок выбирают несколько слоёв, Shift и протягивание — рамкой.')),
        note(T('Ctrl+C, Ctrl+V copy and paste, Ctrl+D doubles, Ctrl+G groups, Delete removes, arrows move by a pixel. Space plays the timeline. Ctrl and the wheel zoom, the wheel moves the view, Ctrl+0 shows all.',
            'Ctrl+C и Ctrl+V — копировать и вставить, Ctrl+D — удвоить, Ctrl+G — в группу, Delete — удалить, стрелки двигают на пиксель. Пробел запускает шкалу времени. Ctrl и колесо меняют масштаб, колесо двигает вид, Ctrl+0 — всё целиком.'))];
}

// ── Settings for others ──
// They are tried here: the value a setting has now is the one people start with.
function settingFields() {
    const all = design.settings || [], done = () => { tidySettings(design); useFormat(); change(true); refresh(); };
    const text = (o, key, label, then) => { const i = el('input', { type: 'text', value: o[key] ?? '', ariaLabel: label, maxLength: 200 }); i.oninput = () => { o[key] = i.value; if (then) then(); change(); }; i.onchange = () => drawFields(); return i; };
    const add = kind => {
        const first = T('First', 'Первый'), second = T('Second', 'Второй');
        const s = { id: newId('s', [...all.map(x => x.id), ...(pageUnder ? pageUnder.names : [])]), kind, label: SETTINGS.find(x => x[0] === kind)[1], ...{
            slider: { value: 50, min: 0, max: 100, step: 1 }, check: { value: true }, choice: { value: '1', options: [{ label: first, value: '1' }, { label: second, value: '2' }] }, color: { value: '#ffffff' }, text: { value: '' }, title: {} }[kind] };
        design.settings = [...all, s]; done();
    };
    const number = (s, key, label) => { const i = el('input', { type: 'number', value: s[key], step: 'any', ariaLabel: label, title: label }); i.onchange = () => {
        if (i.value === '' || !isFinite(+i.value)) { i.value = s[key]; return; }
        s[key] = +i.value; if (key === 'step') s.step = Math.max(0.01, Math.abs(s.step) || 1); if (s.max <= s.min) s.max = s.min + s.step; s.value = clamp(s.value, s.min, s.max); done(); }; return i; };
    const value = s => {
        if (s.kind === 'slider') { const i = el('input', { type: 'range', min: s.min, max: s.max, step: s.step, value: s.value }), n = el('output', { textContent: s.value }); i.oninput = () => { s.value = +i.value; n.textContent = i.value; change(); }; return el('span', { className: 'slide' }, i, n); }
        if (s.kind === 'check') { const i = el('input', { type: 'checkbox', checked: !!s.value }); i.onchange = () => { s.value = i.checked; change(true); }; return i; }
        if (s.kind === 'color') { const i = el('input', { type: 'color', value: s.value }); i.oninput = () => { s.value = i.value; change(); }; return i; }
        if (s.kind === 'text') return text(s, 'value', T('Text', 'Текст'));
        const i = el('select', {}, ...s.options.map(o => el('option', { value: o.value, textContent: o.label }))); i.value = s.value; i.onchange = () => { s.value = i.value; change(true); }; return i;
    };
    const card = (s, n) => {
        const swap = by => { const list = [...all]; list.splice(n, 1); list.splice(n + by, 0, s); design.settings = list; done(); };
        const f = [el('div', { className: 'top' }, text(s, 'label', T('Name', 'Название')), small('▲', T('Up', 'Выше'), () => swap(-1), { disabled: !n }), small('▼', T('Down', 'Ниже'), () => swap(1), { disabled: n === all.length - 1 }),
            small('✕', T('Remove', 'Убрать'), () => { design.settings = all.filter(x => x !== s); done(); }))];
        if (s.kind === 'title') return el('div', { className: 'card' }, ...f);
        f.push(field(SETTINGS.find(x => x[0] === s.kind)[1], value(s)));
        if (s.kind === 'slider') f.push(note(T('From, to, step', 'От, до, шаг')), el('span', { className: 'pair' }, number(s, 'min', T('From', 'От')), number(s, 'max', T('To', 'До')), number(s, 'step', T('Step', 'Шаг'))));
        if (s.kind === 'choice') f.push(...s.options.map(o => el('div', { className: 'top' }, text(o, 'label', T('Choice', 'Вариант')), small('✕', T('Remove', 'Убрать'), () => { s.options = s.options.filter(x => x !== o); if (s.value === o.value) s.value = s.options[0].value; done(); }, { disabled: s.options.length < 2 }))),
            row(el('button', { textContent: T('Add a choice', 'Добавить вариант'), disabled: s.options.length >= 32, onclick: () => { s.options.push({ label: T('Choice', 'Вариант') + ' ' + (s.options.length + 1), value: newId('', s.options.map(o => o.value)) }); done(); } })));
        const checks = all.filter(x => x.kind === 'check' && x !== s);
        if (checks.length) { const i = el('select', {}, el('option', { value: '', textContent: T('Always', 'Всегда') }), ...checks.map(x => el('option', { value: x.id, textContent: T('If on: ', 'Если вкл.: ') + x.label }))); i.value = s.when || ''; i.onchange = () => { if (i.value) s.when = i.value; else delete s.when; done(); }; f.push(field(T('Shown', 'Показана'), i)); }
        const used = design.layers.flatMap(l => [...Object.entries(l.bind || {}).filter(([, id]) => id === s.id).map(([k]) => layerName(l) + ': ' + (canBind(l, s.kind).find(b => b[0] === k) || [k, k])[1]), ...(l.showWhen && l.showWhen.setting === s.id ? [layerName(l)] : [])]);
        f.push(note(used.length ? T('Changes ', 'Меняет: ') + used.join('; ') : T('Changes nothing yet: pick a layer and connect it under "For others".', 'Пока ничего не меняет: выберите слой и свяжите его в разделе «Для других».')));
        f.push(note(T('In code: ', 'В коде: ') + 'settings.' + s.id));
        return el('div', { className: 'card' }, ...f);
    };
    const kinds = el('select', { ariaLabel: T('Add a setting…', 'Добавить настройку…') }, el('option', { value: '', textContent: T('Add a setting…', 'Добавить настройку…') }), ...SETTINGS.map(([v, t]) => el('option', { value: v, textContent: t })));
    kinds.onchange = () => add(kinds.value); kinds.disabled = all.length >= 64;
    return [head(T('Settings for others', 'Настройки для других')), ...all.map(card), row(kinds)];
}
// Which settings change this layer.
function bindFields(l) {
    const all = design.settings || [], done = () => { tidySettings(design); useFormat(); change(true); drawFields(); }, f = [];
    for (const [k, id] of Object.entries(l.bind || {})) {
        const s = all.find(s => s.id === id); if (!s) continue;
        f.push(el('div', { className: 'top' }, el('span', { className: 'said', textContent: (canBind(l, s.kind).find(b => b[0] === k) || [k, k])[1] + ' ← ' + s.label }), small('✕', T('Remove', 'Убрать'), () => { delete l.bind[k]; done(); })));
    }
    const open = all.flatMap(s => boundOf(l, s.kind).filter(([k]) => !(l.bind || {})[k])
        .map(([k, t]) => [s.id + ' ' + k, t + ' ← ' + s.label]));
    if (open.length) {
        const i = el('select', {}, el('option', { value: '', textContent: T('Connect to a setting…', 'Связать с настройкой…') }), ...open.map(([v, t]) => el('option', { value: v, textContent: t })));
        i.ariaLabel = T('Connect to a setting…', 'Связать с настройкой…');
        i.onchange = () => { const id = i.value.split(' ')[0], k = i.value.slice(id.length + 1); l.bind = { ...l.bind, [k]: id }; done(); }; f.push(row(i));
    }
    const lists = all.filter(s => s.kind === 'choice').flatMap(s => s.options.map(o => [s.id + ' ' + o.value, s.label + ': ' + o.label]));
    if (lists.length) {
        const i = el('select', {}, el('option', { value: '', textContent: T('Always', 'Всегда') }), ...lists.map(([v, t]) => el('option', { value: v, textContent: t }))); i.value = l.showWhen ? l.showWhen.setting + ' ' + l.showWhen.is : '';
        i.onchange = () => { if (i.value) { const [setting, is] = i.value.split(' '); l.showWhen = { setting, is }; } else delete l.showWhen; done(); }; f.push(field(T('Seen', 'Виден'), i));
    }
    return f;
}

// Sound files that the code plays with engine.playSound(name).
const SOUNDS = 'audio/ogg,audio/mpeg,audio/wav,.ogg,.mp3,.wav';
function addSounds(names) {
    design.sounds = [...new Set([...(design.sounds || []), ...names])].slice(0, 32);
    change(true); refresh();
}
function soundFields() {
    const all = design.sounds || [];
    const listen = name => { const a = new Audio(player.url(name)); a.play().catch(() => {}); };
    const drop = name => { design.sounds = all.filter(n => n !== name); if (!design.sounds.length) delete design.sounds; change(true); refresh(); };
    return [head(T('Sounds', 'Звуки')),
        ...all.map(name => row(el('span', { className: 'sound', textContent: name, title: "engine.playSound('" + name + "')" }),
            el('button', { textContent: '▶', title: T('Listen', 'Послушать'), onclick: () => listen(name) }),
            el('button', { textContent: '✕', title: T('Remove', 'Убрать'), onclick: () => drop(name) }))),
        row(el('button', { textContent: T('Add sound…', 'Добавить звук…'), onclick: () => browse(SOUNDS, addSounds) })),
        note(T('Code plays them: engine.playSound(name). On the desktop they are heard only when sound is on in WallKiln.',
            'Их проигрывает код: engine.playSound(имя). На рабочем столе они слышны, только если звук включён в WallKiln.'))];
}

// The editor may show the wallpaper as it is at another hour.
function hourField() {
    const now = new Date(), range = el('input', { type: 'range', min: 0, max: 24, step: 0.25, value: player.options.hour ?? now.getHours() + now.getMinutes() / 60 });
    const said = () => { const h = player.options.hour; return h == null ? T('now', 'сейчас') : String(Math.floor(h)).padStart(2, '0') + ':' + String(Math.round(h % 1 * 60)).padStart(2, '0'); };
    const text = el('button', { className: 'hour', textContent: said(), title: T('Back to the present hour', 'Вернуть настоящее время'), onclick: () => { player.options.hour = null; text.textContent = said(); player.wake(); } });
    range.oninput = () => { player.options.hour = +range.value; text.textContent = said(); if (design.loop === 'day' && !player.playing) goTo(range.value / 24 * player.length()); player.wake(); };
    return field(T('Look at', 'Посмотреть в'), el('span', { className: 'slide' }, range, text));
}

function severalFields(all) {
    return [head(isGroup() ? (design.groups || {})[all[0].group] || T('Group', 'Группа') : T('Layers picked: ', 'Выбрано слоёв: ') + all.length), alignRow(),
        slide(all, 'opacity', T('Opacity, %', 'Видимость, %'), 0, 100), slide(all, 'parallax', T('Follow mouse', 'За мышью'), -100, 100),
        choose(all, 'blend', T('Blending', 'Наложение'), BLENDS),
        row(...(isGroup() ? [] : [el('button', { textContent: T('Group', 'В группу'), onclick: group })]),
            ...(all.some(l => l.group) ? [el('button', { textContent: T('Ungroup', 'Разгруппировать'), onclick: ungroup })] : []),
            el('button', { textContent: T('Duplicate', 'Копировать'), onclick: duplicate }), el('button', { textContent: T('Delete', 'Удалить'), onclick: remove }))];
}

function letterFields(l, a) {
    const f = [slide(a, 'size', T('Size', 'Размер'), 8, 600), choose(a, 'font', T('Font', 'Шрифт'), FONTS),
        row(el('button', { textContent: l.fontAsset ? T('Change own font…', 'Сменить свой шрифт…') : T('Own font…', 'Свой шрифт…'), onclick: () => browse('.ttf,.otf,.woff,.woff2', names => { l.fontAsset = names[0]; change(true); drawFields(); }) }),
            ...(l.fontAsset ? [el('button', { textContent: T('Remove font', 'Убрать шрифт'), onclick: () => { delete l.fontAsset; change(true); drawFields(); } })] : [])),
        choose(a, 'weight', T('Weight', 'Насыщенность'), [[100, T('Thin', 'Тонкий')], [300, T('Light', 'Лёгкий')], [400, T('Regular', 'Обычный')], [600, T('Semibold', 'Полужирный')], [800, T('Bold', 'Жирный')]]),
        check(a, 'italic', T('Italic', 'Курсив')), color(a, 'color', T('Colour', 'Цвет')),
        choose(a, 'align', T('Align', 'Выравнивание'), [['left', T('Left', 'Слева')], ['center', T('Centre', 'По центру')], ['right', T('Right', 'Справа')]]),
        slide(a, 'spacing', T('Spacing', 'Интервал'), -20, 100), slide(a, 'leading', T('Line height, %', 'Высота строк, %'), 50, 300),
        ...(l.type === 'text' ? [slide(a, 'wrap', T('Line width', 'Ширина строк'), 0, design.width), slide(a, 'maxLines', T('Most lines', 'Не больше строк'), 0, 20)] : []), slide(a, 'stroke', T('Outline', 'Обводка'), 0, 30)];
    if (l.stroke) f.push(color(a, 'strokeColor', T('Outline colour', 'Цвет обводки')));
    f.push(check(a, 'back', T('Plate behind it', 'Плашка сзади')));
    if (seen(l, 'back')) f.push(color(a, 'backColor', T('Its colour', 'Цвет плашки')), slide(a, 'backOpacity', T('Opacity, %', 'Видимость, %'), 0, 100), slide(a, 'backPad', T('Room around', 'Поля'), 0, 200), slide(a, 'backRadius', T('Round corners', 'Скругление'), 0, 200));
    return f;
}

// What only layers of one type have.
const OWN_FIELDS = {
    text: (l, a) => [line(l, 'text', T('Text', 'Текст'), true), note(T('{title}, {artist} and {album} are the music that is playing.', '{title}, {artist} и {album} — музыка, которая играет.')), ...letterFields(l, a), ...curveFields(l, a)],
    clock: (l, a) => {
        const pattern = line(l, 'format', T('Pattern', 'Шаблон'));
        pattern.title = 'HH H hh h mm ss A · dddd ddd D DD · MMMM MMM MM M · YYYY YY · [' + T('plain text', 'обычный текст') + ']';
        return [choose(a, 'format', T('Shows', 'Показывает'), FORMATS), pattern, ...letterFields(l, a), ...curveFields(l, a)];
    },
    image: (l, a) => [
        ...(l.type === 'image' ? [check(a, 'cover', T('Album cover', 'Обложка альбома'), T('Shows the cover of the music that is playing. Without one it shows its own file, if there is one.', 'Показывает обложку музыки, которая играет. Без неё — свой файл, если он есть.')), ...(seen(l, 'cover') ? [slide(a, 'coverFade', T('Change, ms', 'Смена, мс'), 0, 5000, 100)] : [])] : []),
        row(el('button', { textContent: T('Replace file…', 'Заменить файл…'), onclick: () => browse(TYPES[l.type].pick, names => { l.asset = names[0]; change(true); }) }),
            el('button', { textContent: T('Fill the screen', 'На весь экран'), onclick: () => { for (const [k, v] of Object.entries({ x: design.width / 2, y: design.height / 2, w: design.width, h: design.height, rot: 0 })) write(l, k, v); change(true); drawFields(); drawTimeline(); } })),
        choose(a, 'fit', T('Fit', 'Вписать'), [['cover', T('Fill, cut edges', 'Заполнить, обрезав края')], ['contain', T('Whole picture', 'Целиком')], ['stretch', T('Stretch', 'Растянуть')]]),
        slide(a, 'radius', T('Round corners', 'Скругление'), 0, 540), ...(l.type === 'image' ? sheetFields(l, a) : [])],
    video: (l, a) => [...OWN_FIELDS.image(l, a), slide(a, 'volume', T('Volume', 'Громкость'), 0, 100), slide(a, 'rate', T('Speed, %', 'Скорость, %'), 10, 300)],
    shape: (l, a) => [
        choose(a, 'shape', T('Shape', 'Форма'), [['rect', T('Rectangle', 'Прямоугольник')], ['ellipse', T('Ellipse', 'Эллипс')]]), check(a, 'fill', T('Fill', 'Заливка')),
        ...(l.shape === 'rect' ? [slide(a, 'radius', T('Round corners', 'Скругление'), 0, 540)] : []),
        slide(a, 'stroke', T('Outline', 'Обводка'), 0, 60), ...(l.stroke ? [color(a, 'strokeColor', T('Outline colour', 'Цвет обводки'))] : []), color(a, 'color', T('Colour', 'Цвет')), ...gradientFields(l, a)],
    particles: (l, a) => [
        choose(a, 'kind', T('Kind', 'Вид'), [['snow', T('Snow', 'Снег')], ['rain', T('Rain', 'Дождь')], ['stars', T('Stars', 'Звёзды')], ['fireflies', T('Fireflies', 'Светлячки')], ['dust', T('Dust', 'Пыль')], ['bubbles', T('Bubbles', 'Пузыри')], ['own', T('My own', 'Свои')]]),
        ...(l.kind === 'own' ? ownParticleFields(l, a) : [row(el('button', { textContent: T('Make my own of it', 'Сделать своими'), onclick: () => readyToOwn(l) }))]),
        slide(a, 'count', T('How many', 'Количество'), 5, 800), slide(a, 'grain', T('Size', 'Размер'), 5, 200), slide(a, 'flow', T('Speed', 'Скорость'), 0, 200),
        ...(l.kind === 'own' && l.asset ? [] : [color(a, 'color', T('Colour', 'Цвет'))]), slide(a, 'pull', T('To the mouse', 'К курсору'), -100, 100)],
    sound: (l, a) => [
        choose(a, 'kind', T('Kind', 'Вид'), [['bars', T('Bars', 'Столбики')], ['mirror', T('Both ways', 'В обе стороны')], ['ring', T('Ring', 'Кольцо')], ['wave', T('Wave', 'Волна')]]),
        slide(a, 'count', T('Bars', 'Столбиков'), 8, 200), slide(a, 'thickness', T('Thickness, %', 'Толщина, %'), 5, 100), slide(a, 'gain', T('Height, %', 'Высота, %'), 10, 300), color(a, 'color', T('Colour', 'Цвет')), ...gradientFields(l, a)],
    path: (l, a) => [row(...WAYS.map(([, name, w, h, closed, points]) => el('button', { textContent: name, onclick: () => { stopBrush(); Object.assign(l, { closed, points: clone(points) }); write(l, 'w', w); write(l, 'h', h); change(true); refresh(); } }))),
        row(pen ? el('button', { className: 'main', textContent: T('Done', 'Готово'), onclick: stopBrush }) : el('button', { textContent: T('Draw the points…', 'Рисовать точки…'), onclick: () => startPen(l) })),
        ...(pen ? [note(T('Click to add a point, drag to bend the path. Alt+click makes a corner round or sharp, Delete removes the point.', 'Щелчок ставит точку, перетаскивание изгибает путь. Alt+щелчок делает угол гладким или острым, Delete убирает точку.'))] : []),
        check(a, 'closed', T('Closed', 'Замкнут')), slide(a, 'stroke', T('Thickness', 'Толщина'), 0, 60), slide(a, 'dash', T('Dashes', 'Штрихи'), 0, 200), color(a, 'color', T('Colour', 'Цвет')),
        note(T('Other layers can go along it, see Motion. Hide it if only its form is needed.', 'По нему могут идти другие слои, см. «Движение». Скройте его, если нужна только форма.'))],
    canvas: (l, a) => [row(el('button', { className: 'main', textContent: T('Change the code…', 'Изменить код…'), onclick: () => openCode(l) })), note(T('The function draw of its code makes the picture. Press ☝ above the timeline to see it move.', 'Картинку рисует функция draw в его коде. Нажмите ☝ над шкалой времени, чтобы увидеть её в движении.'))],
    adjust: (l, a) => [note(T('Its effects, blur and colours act on everything under it.', 'Его эффекты, размытие и цвета действуют на всё, что под ним.')), ...(l.group ? [check(a, 'only', T('Only its group', 'Только своя группа'), T('It acts on the layers of its group that are under it, and on nothing behind the group', 'Действует на слои своей группы, которые под ним, и не трогает то, что за группой'))] : [])],
    lamp: (l, a) => [note(T('Lights layers that have the effect "Lit by lamps", at most four lamps at a time.', 'Светит на слои с эффектом «Освещение лампами», до четырёх ламп сразу.')), choose(a, 'kind', T('Kind', 'Вид'), LAMPS), color(a, 'color', T('Colour', 'Цвет')), slide(a, 'power', T('Strength, %', 'Сила, %'), 0, 400),
        slide(a, 'high', T('Height', 'Высота'), 5, 1000), ...(l.kind === 'spot' ? [slide(a, 'spread', T('Spread', 'Разброс'), 5, 178)] : []), ...(l.kind === 'sun' ? [] : [slide(a, 'halo', T('Seen itself, %', 'Видна сама, %'), 0, 100)]), check(a, 'toMouse', T('Follow mouse', 'За мышью'))],
    model: (l, a) => modelFields(l, a),
    analog: (l, a) => [check(a, 'seconds', T('Second hand', 'Секундная стрелка')), check(a, 'ticks', T('Minute marks', 'Деления минут')), color(a, 'color', T('Colour', 'Цвет')), color(a, 'color2', T('Second hand', 'Секундная'))],
};
const MODELS = '.glb,.gltf,.bin,.obj,.mtl,.fbx,.blend,image/png,image/jpeg,image/webp';
function modelFields(l, a) {
    const m = player.model(l), own = l.material === 'own';
    // What the file has is known once it is read.
    if (l.asset && m && !m.ok && !m.failed) m.done.then(() => { if (only() === l || (only() && only().id === l.id)) drawFields(); });
    const open = () => browse(MODELS, names => {
        const name = names.find(n => /\.glb$/i.test(n)); if (!name) { status(T('Pick a model: GLB, glTF, OBJ, FBX or .blend, together with its files.', 'Выберите модель: GLB, glTF, OBJ, FBX или .blend вместе с её файлами.'), true); return; }
        if (!l.asset) { Object.assign(l, { material: 'file', color: '#ffffff' }); if (l.keys) delete l.keys.color; }
        l.asset = name; l.act = 1; change(true); refresh();
    });
    const f = [row(el('button', { textContent: l.asset ? T('Replace file…', 'Заменить файл…') : T('Open a model…', 'Открыть модель…'), onclick: open }),
        ...(l.asset ? [el('button', { textContent: T('Open in Blender', 'Открыть в Blender'), title: T('What is saved there appears here', 'Сохранённое там появится здесь'), onclick: () => toBlender(l) })] : []),
        ...(l.asset ? [el('button', { textContent: T('Ready-made form', 'Готовая форма'), onclick: () => { delete l.asset; l.material = 'own'; change(true); refresh(); } })] : []))];
    if (!l.asset) f.push(choose(a, 'form', T('Ready-made form', 'Готовая форма'), FORMS));
    if (m && m.failed) f.push(el('p', { className: 'note said bad', textContent: T('The model cannot be shown: ', 'Модель не показать: ') + m.error }));
    if (m && m.ok && !WallKilnModel.engine()) f.push(el('p', { className: 'note said bad', textContent: T('This browser has no WebGL 2, which 3D needs.', 'В этом браузере нет WebGL 2, без него 3D не работает.') }));
    if (m && m.ok && m.motions.length) f.push(choose(a, 'act', T('Its motion', 'Анимация'), [[0, T('None', 'Нет')], ...m.motions.map((x, i) => [i + 1, x.name])]), slide(a, 'actSpeed', T('Speed, %', 'Скорость, %'), 0, 400));
    f.push(head(T('In depth', 'Объём')), slide(a, 'z', T('Nearer (Z)', 'Ближе (Z)'), -2000, 1000), slide(a, 'rotX', T('Tilt (X)', 'Наклон (X)'), -180, 180), slide(a, 'rotY', T('Turn (Y)', 'Поворот (Y)'), -180, 180),
        slide(a, 'spinX', T('Tilts, °/s', 'Наклон, °/с'), -180, 180), slide(a, 'spinY', T('Turns, °/s', 'Вращение, °/с'), -180, 180), slide(a, 'lens', T('Perspective', 'Перспектива'), 5, 60));
    if (l.spinX || l.spinY) f.push(note(T('A picked layer keeps still. Click beside it to see the motion.', 'Выбранный слой стоит на месте. Щёлкните мимо него, чтобы увидеть движение.')));
    f.push(head(T('Material', 'Материал')), ...(l.asset ? [choose(a, 'material', T('Material', 'Материал'), MATERIALS)] : []), color(a, 'color', own ? T('Colour', 'Цвет') : T('Tint', 'Оттенить')));
    if (own) f.push(slide(a, 'metal', T('Metal, %', 'Металл, %'), 0, 100), slide(a, 'rough', T('Roughness, %', 'Матовость, %'), 0, 100));
    f.push(slide(a, 'emit', T('Shines itself, %', 'Светится, %'), 0, 300));
    f.push(head(T('Lighting', 'Свет')), slide(a, 'light', T('Strength, %', 'Сила, %'), 0, 400), color(a, 'lightColor', T('Colour', 'Цвет')), slide(a, 'lightDir', T('From the side', 'Сбоку'), -180, 180), slide(a, 'lightHigh', T('From above', 'Сверху'), -90, 90),
        slide(a, 'ambient', T('From around, %', 'Вокруг, %'), 0, 300), slide(a, 'rim', T('On the edge, %', 'По краю, %'), 0, 300), ...(l.rim ? [color(a, 'rimColor', T('Edge colour', 'Цвет края'))] : []));
    return f;
}
// Which path; the last choice makes a new one.
function pathField(l, key, label, all, after) {
    const paths = design.layers.filter(o => o.type === 'path' && o !== l), s = el('select', {}, el('option', { value: '', textContent: T('None', 'Нет') }), ...paths.map(o => el('option', { value: o.id, textContent: layerName(o) })), el('option', { value: '+', textContent: T('New path', 'Новый путь') })); s.value = paths.some(o => o.id === l[key]) ? l[key] : '';
    s.onchange = () => {
        let id = s.value;
        if (id === '+') { const o = add('path'); id = o.id; design.layers = design.layers.filter(x => x !== o); design.layers.splice(design.layers.indexOf(l), 0, o); if (l.group) o.group = l.group; picked = [l.id]; }
        if (id) { for (const n in all) if (l[n] == null) l[n] = all[n]; l[key] = id; if (after) after(find(id)); } else for (const n in all) delete l[n];
        tidyKeys(l); change(true); refresh();
    };
    return field(label, s);
}
const wayFields = (l, a) => l.type === 'path' ? [] : [pathField(l, 'way', T('Along a path', 'По пути'), ALONG), ...(l.way ? [slide(a, 'waySpeed', T('Speed, px/s', 'Скорость, пкс/с'), -2000, 2000), slide(a, 'wayAt', T('Begins at, %', 'Начало, %'), 0, 100), check(a, 'wayTurn', T('Turn with it', 'Поворачивать')), note(T('A picked layer keeps still. Click beside it to see the motion.', 'Выбранный слой стоит на месте. Щёлкните мимо него, чтобы увидеть движение.'))] : [])];
// A text takes the form of a path and is put on it.
const curveFields = (l, a) => [pathField(l, 'curve', T('On a path', 'По форме пути'), CURVE, o => { const n = player.now(o); for (const k of ['x', 'y', 'rot']) write(l, k, n[k] || 0); }), ...(l.curve ? [slide(a, 'curveAt', T('Place on it, %', 'Место на нём, %'), 0, 100), slide(a, 'curveSpeed', T('Speed, px/s', 'Скорость, пкс/с'), -1000, 1000)] : [])];
function readyToOwn(l) { const to = READY[l.kind], k = player.now(l), rate = (k.flow == null ? 50 : k.flow) / 50, size = (k.grain == null ? 50 : k.grain) / 50; Object.assign(l, to, { kind: 'own', from: 'all', flow: clamp(round(to.flow * rate), 0, 200), grain: clamp(round(to.grain * size), 5, 200) }); change(true); refresh(); }
function ownParticleFields(l, a) {
    const others = design.layers.filter(o => o !== l && o.type === 'particles' && o.kind === 'own'), after = el('select', {}, el('option', { value: '', textContent: T('Nothing', 'Ничего') }), ...others.map(o => el('option', { value: o.id, textContent: layerName(o) }))); after.value = l.onDeath || '';
    after.onchange = () => { if (after.value) l.onDeath = after.value; else delete l.onDeath; change(true); refresh(); };
    const tints = choose(a, 'tints', T('Over its life', 'За жизнь'), TINTS), many = tints.querySelector('select'); many.onchange = () => { l.tints = +many.value; change(true); refresh(); };
    return [...ownBasics(l, a),
        slide(a, 'vary', T('Speeds differ, %', 'Разные скорости, %'), 0, 100), slide(a, 'slow', T('Slows down', 'Торможение'), 0, 100), slide(a, 'swirl', T('Swirl', 'Вихрь'), 0, 200), slide(a, 'sizeEnd', T('Size at the end, %', 'Размер в конце, %'), 0, 400), slide(a, 'trail', T('Trail, ms', 'Хвост, мс'), 0, 1500, 10),
        ...(l.asset && !l.trail ? [] : [tints, ...(+l.tints > 1 ? [color(a, 'tint2', T('Second colour', 'Второй цвет'))] : []), ...(+l.tints > 2 ? [color(a, 'tint3', T('Third colour', 'Третий цвет'))] : [])]),
        choose(a, 'floor', T('At the lower edge', 'У нижнего края'), FLOORS), check(a, 'burst', T('All at once', 'Все сразу')), slide(a, 'wait', T('Pause, s', 'Пауза, с'), 0, 30, 0.1), slide(a, 'onBass', T('Born with bass, %', 'Рождать басом, %'), 0, 100),
        field(T('Then come', 'После них'), after), ...(l.onDeath ? [slide(a, 'deathCount', T('Of each', 'Из каждой'), 1, 40), note(T('Hide that layer if it should be seen only here.', 'Скройте тот слой, если он нужен только здесь.'))] : []),
        ...(l.asset ? [redraws(slide(a, 'cols', T('Frames across', 'Кадров в ряду'), 1, 64)), redraws(slide(a, 'rows', T('Rows of frames', 'Рядов кадров'), 1, 64)), ...(l.cols > 1 || l.rows > 1 ? [choose(a, 'cells', T('Frame', 'Кадр'), CELLS)] : [])] : [])];
}
function ownBasics(l, a) {
    return [row(el('button', { textContent: l.asset ? T('Replace picture…', 'Заменить картинку…') : T('Picture…', 'Картинка…'), onclick: () => browse(TYPES.image.pick, names => { l.asset = names[0]; change(true); drawFields(); }) }),
        ...(l.asset ? [el('button', { textContent: T('Dots', 'Точки'), onclick: () => { delete l.asset; change(true); drawFields(); } })] : [])),
        choose(a, 'from', T('Come from', 'Откуда'), FROMS), ...(l.from === 'path' ? [pathField(l, 'fromPath', T('Path', 'Путь'), { fromPath: '' })] : l.from === 'picture' ? [row(el('button', { textContent: l.fromAsset ? T('Replace picture…', 'Заменить картинку…') : T('Picture…', 'Картинка…'), onclick: () => browse(TYPES.image.pick, names => { l.fromAsset = names[0]; change(true); drawFields(); }) }))] : []), slide(a, 'dir', T('Direction', 'Направление'), -180, 180), slide(a, 'spread', T('Spread', 'Разброс'), 0, 360),
        slide(a, 'life', T('Live, s', 'Живут, с'), 1, 30), slide(a, 'fall', T('Fall', 'Тяжесть'), -100, 100), slide(a, 'turn', T('Turn', 'Вращение'), 0, 200), check(a, 'fade', T('Come and go softly', 'Плавно'))];
}
function gradientFields(l, a) {
    const f = [choose(a, 'gradient', T('Gradient', 'Градиент'), [['none', T('None', 'Нет')], ['linear', T('Straight', 'Прямой')], ['radial', T('Round', 'Круговой')]])];
    if (l.gradient !== 'none') f.push(color(a, 'color2', T('Second colour', 'Второй цвет')), check(a, 'clear', T('Fade to clear', 'В прозрачность')));
    if (l.gradient === 'linear') f.push(slide(a, 'angle', T('Angle', 'Угол'), 0, 360));
    return f;
}

function clipFields(l, a) {
    const form = choose(a, 'clip', T('Cut to', 'По форме'), CLIPS), s = form.querySelector('select'), set = s.onchange;
    const own = () => browse(TYPES.image.pick, async names => { l.clipAsset = names[0]; l.clip = 'picture'; l.clipLight = !await seesThrough(names[0]); change(true); drawFields(); });
    s.onchange = () => { if (s.value === 'picture' && !l.clipAsset) { s.value = seen(l, 'clip'); own(); } else set(); };
    if (seen(l, 'clip') === 'none') return [form];
    return [form, ...(l.clip === 'picture' ? [row(el('button', { textContent: T('Replace file…', 'Заменить файл…'), onclick: own })),
        check(a, 'clipLight', T('By brightness', 'По яркости'), T('Bright parts of the picture stay. Otherwise its transparent parts are cut away.', 'Остаются светлые места картинки. Иначе отрезаются её прозрачные места.'))] : []),
        slide(a, 'clipSoft', T('Soft edge', 'Мягкий край'), 0, 200), check(a, 'clipOut', T('The other way', 'Наоборот'), T('Cut the form out of the layer', 'Вырезать форму из слоя'))];
}
// Whether a picture has transparent parts.
async function seesThrough(name) {
    const m = new Image(); m.src = player.url(name); await m.decode();
    const c = el('canvas', { width: 64, height: 64 }), g = c.getContext('2d'); g.drawImage(m, 0, 0, 64, 64);
    return g.getImageData(0, 0, 64, 64).data.some((v, i) => i % 4 === 3 && v < 250);
}

// A field after which others come or go.
function redraws(f) { for (const i of f.querySelectorAll('input')) i.addEventListener('change', () => drawFields()); return f; }
// A picture may be a sheet of frames: cells of one size, a row for each motion.
function sheetFields(l, a) {
    const o = player.now(l), cols = Math.max(1, o.cols | 0 || 1), rows = Math.max(1, o.rows | 0 || 1);
    const f = [check(a, 'pixel', T('Sharp pixels', 'Чёткие пиксели'), T('Pixel art grows without blurring', 'Пиксельная графика увеличивается без размытия')),
        check(a, 'flip', T('Mirror', 'Отразить')),
        redraws(slide(a, 'cols', T('Frames across', 'Кадров в ряду'), 1, 64)), redraws(slide(a, 'rows', T('Rows of frames', 'Рядов кадров'), 1, 64))];
    if (cols > 1 || rows > 1) {
        if (rows > 1) f.push(slide(a, 'row', T('Row', 'Ряд'), 0, rows - 1));
        f.push(redraws(slide(a, 'fps', T('Frames a second', 'Кадров в секунду'), 0, 60)));
        if (!(o.fps > 0)) f.push(slide(a, 'frame', T('Frame', 'Кадр'), 0, cols - 1));
    }
    return f;
}

// ── The list of effects ──
function effectFields(l) {
    const all = l.effects || [], done = () => { if (!all.length && !(l.effects || []).length) delete l.effects; tidyKeys(l); tidySettings(design); useFormat(); change(true); refresh(); };
    const f = [head(T('Effects', 'Эффекты'))];
    if (all.length && !WallKilnEffects.engine()) f.push(el('p', { className: 'note said bad', textContent: T('This browser has no WebGL, which effects need.', 'В этом браузере нет WebGL, без него эффекты не работают.') }));
    all.forEach((e, n) => {
        const known = WallKilnEffects.KINDS[e.kind]; if (!known) return;
        const swap = by => { const list = [...all]; list.splice(n, 1); list.splice(n + by, 0, e); l.effects = list; done(); }, now = () => ({ ...WallKilnEffects.first(e.kind), ...((player.now(l).effects || []).find(x => x.id === e.id) || e) });
        const c = el('div', { className: 'card' }, el('div', { className: 'top' }, el('h2', { textContent: FX_NAMES[e.kind] }),
            small(e.on === false ? '○' : '●', e.on === false ? T('Show', 'Показать') : T('Hide', 'Скрыть'), () => { e.on = e.on === false; done(); }),
            small('▲', T('Up', 'Выше'), () => swap(-1), { disabled: !n }), small('▼', T('Down', 'Ниже'), () => swap(1), { disabled: n === all.length - 1 }), small('✕', T('Remove', 'Убрать'), () => { l.effects = all.filter(x => x !== e); if (!l.effects.length) delete l.effects; done(); })));
        f.push(c); if (e.on === false) return;
        const file = (key, label) => row(el('button', { textContent: e[key] ? T('Replace picture…', 'Заменить картинку…') : label, onclick: () => browse(TYPES.image.pick, names => { e[key] = names[0]; delete e.layer; done(); }) }), ...(e[key] ? [el('button', { textContent: T('Remove', 'Убрать'), onclick: () => { delete e[key]; done(); } })] : []));
        for (const [name, s] of Object.entries(known.of)) {
            const label = FX_FIELDS[name], put = v => { writeEffect(l, e, name, v); change(); drawTimeline(); };
            if (typeof s === 'string') { const i = el('input', { type: 'color', value: now()[name] }); i.oninput = () => put(i.value); i.dataset.fx = e.id + ' ' + name; c.append(field(label, i)); continue; }
            if (typeof s[0] === 'string') { const i = el('select', {}, ...s.map(v => el('option', { value: v, textContent: HOWS[v] }))); i.value = now()[name]; i.onchange = () => { put(i.value); change(true); }; c.append(field(label, i)); continue; }
            const [, low, high] = s, range = el('input', { type: 'range', min: low, max: high, step: 1, value: now()[name] }), num = el('input', { type: 'number', step: 1, value: round(now()[name], 2), ariaLabel: label });
            range.oninput = () => { num.value = range.value; put(+range.value); }; num.oninput = () => { if (num.value === '' || !isFinite(+num.value)) return; const v = clamp(+num.value, low, high); range.value = v; put(v); };
            num.dataset.fx = e.id + ' ' + name; c.append(field(label, el('span', { className: 'slide' }, range, num)));
        }
        if (e.kind === 'blend') {
            const others = design.layers.filter(o => o !== l && !['adjust', 'lamp', 'path'].includes(o.type)), i = el('select', {}, el('option', { value: '', textContent: T('A picture', 'Картинка') }), ...others.map(o => el('option', { value: o.id, textContent: layerName(o) }))); i.value = e.layer || '';
            i.onchange = () => { if (i.value) e.layer = i.value; else delete e.layer; done(); }; c.append(field(T('What', 'Что'), i)); if (!e.layer) c.append(file('asset', T('Picture…', 'Картинка…')));
        } else if (e.kind === 'depth') c.append(file('asset', T('Depth picture…', 'Карта глубины…')), note(T('Bright parts are near and move most. Take a picture of the depth, or paint it with the brush.', 'Светлое ближе и движется сильнее. Возьмите карту глубины или нарисуйте её кистью.')));
        else if (e.kind === 'light') c.append(file('asset', T('Normal map…', 'Карта нормалей…')), note(T('Add a layer "Lamp". Without a map the relief is made from the picture itself.', 'Добавьте слой «Лампа». Без карты рельеф берётся из самой картинки.')));
        else if (e.kind === 'bone') c.append(note(T('Drag the joint and the tip on the picture. What lies along the bone, from the joint to the tip, turns about the joint, so a bone reaches to the end of its limb. A bone whose joint lies on a bone above it in the list goes along with that one: for an arm, add the bone of the upper arm first and the bone of the forearm after it. Place bones while Turn is 0. Paint with the brush what belongs to the bone when it takes too much.', 'Перетащите сустав и конец кости на картинке. Всё, что лежит вдоль кости от сустава до конца, поворачивается вокруг сустава, поэтому кость тянется до конца конечности. Кость, сустав которой лежит на кости выше по списку, движется вместе с ней: для руки сначала добавьте кость плеча, а после неё кость предплечья. Расставляйте кости при повороте 0. Если кость захватывает лишнее, закрасьте кистью то, что к ней относится.')));
        if (known.own) c.append(...shaderFields(l, e), file('asset', T('Second picture…', 'Вторая картинка…')));
        if (!(e.kind === 'depth' && e.asset)) c.append(...brushFields(l, e));
    });
    if (all.length < WallKilnEffects.MOST) {
        const s = el('select', { ariaLabel: T('Add an effect…', 'Добавить эффект…') }, el('option', { value: '', textContent: T('Add an effect…', 'Добавить эффект…') }), ...FX.map(([name, kinds]) => el('optgroup', { label: name }, ...kinds.map(([v, t]) => el('option', { value: v, textContent: t })))));
        s.onchange = () => { l.effects = [...all, makeEffect(l, s.value)]; done(); }; f.push(row(s));
    }
    return f;
}
// Keyframes of parts that a layer no longer has.
function tidyKeys(l) { for (const t of Object.keys(l.keys || {})) if (!tracks(l).some(x => x[0] === t)) delete l.keys[t]; if (l.keys && !Object.keys(l.keys).length) delete l.keys; }

// A layer that is heard: nothing of it is seen, so it has no place, colours or effects.
function musicFields(l) {
    const a = [l], files = WallKilnMusic.filesOf(l), on = player.listening === l.id, set = list => { l.files = list; change(true); drawFields(); };
    const hear = name => { player.listen(l.id, name); drawFields(); }, quiet = () => { player.listen(null); drawFields(); };
    const swap = (i, by) => { const list = [...files]; [list[i], list[i + by]] = [list[i + by], list[i]]; set(list); };
    return [row(el('button', { textContent: on ? T('■ Stop', '■ Остановить') : T('▶ Listen', '▶ Послушать'), disabled: !files.length, onclick: () => on ? quiet() : hear() }),
            el('button', { textContent: T('Add files…', 'Добавить файлы…'), disabled: files.length >= WallKilnMusic.MOST, onclick: () => browse(TYPES.music.pick, names => set([...new Set([...files, ...names])].slice(0, WallKilnMusic.MOST))) })),
        ...files.map((name, i) => row(el('span', { className: 'sound', textContent: name, title: name }), small('▶', T('Listen', 'Послушать'), () => hear(name)),
            small('▲', T('Up', 'Выше'), () => swap(i, -1), { disabled: !i }), small('▼', T('Down', 'Ниже'), () => swap(i, 1), { disabled: i === files.length - 1 }), small('✕', T('Remove', 'Убрать'), () => set(files.filter(f => f !== name))))),
        ...(files.length ? [] : [note(T('No files yet: OGG, MP3 or WAV.', 'Файлов пока нет: OGG, MP3 или WAV.'))]),
        slide(a, 'volume', T('Volume', 'Громкость'), 0, 100), choose(a, 'order', T('Order', 'Порядок'), ORDERS), slide(a, 'overlap', T('Soft change, s', 'Плавный переход, с'), 0, 15, 0.5),
        check(a, 'duck', T('Give way to my music', 'Уступать моей музыке'), T('Silent while a media player plays', 'Молчит, пока играет медиаплеер')),
        note(T('It plays by itself on the desktop, when sound is on in WallKiln; here only after ▶. Pass on only music that you may.', 'На рабочем столе играет сама, если звук включён в WallKiln; здесь только после ▶. Передавайте другим только ту музыку, на которую есть права.'))];
}

// Where a layer is and how it looks and moves.
function lookFields(l, a) {
    const f = [];
    f.push(head(T('Place', 'Положение')), alignRow(), slide(a, 'x', T('Across', 'По горизонтали'), 0, design.width), slide(a, 'y', T('Down', 'По вертикали'), 0, design.height));
    if (l.size == null) f.push(slide(a, 'w', T('Width', 'Ширина'), 4, design.width), slide(a, 'h', T('Height', 'Высота'), 4, design.height));
    f.push(slide(a, 'rot', T('Turn', 'Поворот'), -180, 180), slide(a, 'opacity', T('Opacity, %', 'Видимость, %'), 0, 100));
    const edge = choose(a, 'anchor', T('Edge of screen', 'Край экрана'), ANCHORS); edge.title = T('On a screen of another shape the layer keeps its distance to this edge. Pick a screen above the picture to see it.', 'На экране другой формы слой держит расстояние до этого края. Чтобы увидеть, выберите экран над картинкой.'); f.push(edge);
    f.push(check(a, 'sortY', T('Lower is in front', 'Кто ниже, тот впереди'),
        T('Among neighbouring layers with this on, the one lower on the screen is drawn in front, as in a view from above', 'Среди соседних слоёв с этой галочкой тот, кто ниже на экране, рисуется впереди, как при виде сверху')));
    f.push(head(T('Motion', 'Движение')), choose(a, 'anim', T('Ready-made', 'Готовое'), ANIMS));
    if (l.anim !== 'none') f.push(slide(a, 'speed', T('Speed', 'Скорость'), 1, 200), slide(a, 'amount', T('How much', 'Сила'), 1, 200),
        note(T('A picked layer keeps still. Click beside it to see the motion.', 'Выбранный слой стоит на месте. Щёлкните мимо него, чтобы увидеть движение.')));
    f.push(...wayFields(l, a), slide(a, 'parallax', T('Follow mouse', 'За мышью'), -100, 100), slide(a, 'bass', T('Beat with bass', 'В такт басам'), 0, 200));
    f.push(head(T('Colours', 'Цвета')), slide(a, 'bright', T('Brightness, %', 'Яркость, %'), 0, 200), slide(a, 'contrast', T('Contrast, %', 'Контраст, %'), 0, 200),
        slide(a, 'saturate', T('Saturation, %', 'Насыщенность, %'), 0, 200), slide(a, 'hue', T('Hue', 'Оттенок'), -180, 180));
    f.push(head(T('Form', 'Обрезка')), ...clipFields(l, a));
    f.push(head(T('Look', 'Вид')), choose(a, 'warp', T('Bending', 'Искажение'), WARPS));
    if (seen(l, 'warp') !== 'none') f.push(slide(a, 'warpAmount', T('How much', 'Сила'), 0, 120), slide(a, 'warpSize', T('Wave length', 'Длина волны'), 10, 1000), slide(a, 'warpSpeed', T('Speed', 'Скорость'), 0, 200));
    f.push(slide(a, 'blur', T('Blur', 'Размытие'), 0, 80), slide(a, 'glow', T('Glow, shadow', 'Свечение, тень'), 0, 120),
        ...(l.glow ? [color(a, 'glowColor', T('Its colour', 'Цвет свечения'))] : []), choose(a, 'blend', T('Blending', 'Наложение'), BLENDS));
    if (l.mask || l.blur || seen(l, 'warp') !== 'none' || WallKilnPlayer.tones(l)) f.push(...brushFields(l));
    f.push(...effectFields(l));
    f.push(head(T('Under the mouse', 'Под мышью')), choose(a, 'hover', T('When pointed at', 'При наведении'), HOVERS), choose(a, 'click', T('When clicked', 'При щелчке'), CLICKS));
    if (seen(l, 'click') === 'toggle') f.push(choose(a, 'clickTarget', T('Which layer', 'Какой слой'), [['', T('Itself', 'Сам себя')], ...design.layers.filter(o => o !== l).reverse().map(o => [o.id, layerName(o)])]));
    if (seen(l, 'hover') !== 'none' || seen(l, 'click') !== 'none') f.push(note(T('Press ☝ above the timeline to try it.', 'Чтобы попробовать, нажмите ☝ над шкалой времени.')));
    return f;
}

function layerFields(l) {
    const a = [l], off = l.visible === false, set = (key, v) => { if (v) l[key] = v; else delete l[key]; change(true); refresh(); };
    const f = [el('div', { className: 'top' }, head(TYPES[l.type].name),
        small(off ? '○' : '●', off ? T('Show', 'Показать') : T('Hide', 'Скрыть'), () => { l.visible = off; change(true); refresh(); }),
        small(l.locked ? '🔒' : '🔓', l.locked ? T('Unlock', 'Открепить') : T('Lock', 'Закрепить'), () => set('locked', !l.locked), { className: l.locked ? 'tiny' : 'tiny faint' }))];
    if (l.type !== 'text') f.push(line(l, 'name', T('Name', 'Название')));
    if (hasPlace(l)) f.push(...OWN_FIELDS[l.type](l, a), ...lookFields(l, a)); else f.push(...musicFields(l));
    f.push(head(T('Time of day', 'Время суток')), check(a, 'dayOn', T('Only at some hours', 'Только в часы')));
    if (seen(l, 'dayOn')) f.push(slide(a, 'dayFrom', T('From, h', 'С, ч'), 0, 24, 0.25), slide(a, 'dayTo', T('To, h', 'До, ч'), 0, 24, 0.25), slide(a, 'daySoft', T('Comes and goes, min', 'Переход, мин'), 0, 240), hourField());
    if (hasPlace(l)) f.push(check(a, 'whenPlaying', T('While music plays', 'Пока играет музыка'), T('The layer is seen only while a media player plays', 'Слой виден, только пока медиаплеер играет')));
    f.push(...codeFields(l));
    f.push(head(T('For others', 'Для других')), check(a, 'expose', T('In settings', 'В настройках'), hasPlace(l) ? T('People can show or hide this layer and change its colour and text in WallKiln', 'В WallKiln можно будет скрыть слой, сменить его цвет и текст') : T('People can turn the music off and change its volume in WallKiln', 'В WallKiln можно будет выключить музыку и сменить громкость')), ...bindFields(l));
    f.push(row(el('button', { textContent: T('Duplicate', 'Копировать'), onclick: duplicate }), el('button', { textContent: T('Delete', 'Удалить'), onclick: remove }),
        ...(l.group ? [el('button', { textContent: T('Take out of the group', 'Убрать из группы'), onclick: ungroup })] : [])));
    return f;
}
