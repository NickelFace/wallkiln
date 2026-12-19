// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
'use strict';
const $ = id => document.getElementById(id);
// A cookie, because it is kept although the port is another one each time.
const chosen = (document.cookie.match(/(?:^|; )wallkiln_language=(\w+)/) || [])[1];
const RU = chosen ? chosen === 'ru' : navigator.languages.some(l => /^ru/i.test(l));
const T = (en, ru) => RU ? ru : en;
const el = (tag, props, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids); return e; };
const clone = v => JSON.parse(JSON.stringify(v));

// ── What a layer can be ──
const COMMON = { visible: true, opacity: 100, rot: 0, anim: 'none', speed: 50, amount: 50, parallax: 0, bass: 0, blur: 0, glow: 0, glowColor: '#000000', blend: 'source-over' };
const LETTERS = { size: 90, font: 'Segoe UI', weight: 400, italic: false, color: '#ffffff', align: 'center', spacing: 0, stroke: 0, strokeColor: '#000000' };
const TYPES = {
    image: { name: T('Picture', 'Картинка'), sign: '▣', pick: 'image/png,image/jpeg,image/webp,image/gif,image/bmp', make: { fit: 'cover', radius: 0 } },
    video: { name: T('Video', 'Видео'), sign: '▶', pick: 'video/mp4,video/webm', make: { fit: 'cover', radius: 0, volume: 0, rate: 100 } },
    text: { name: T('Text', 'Текст'), sign: 'T', make: { text: T('Your text', 'Ваш текст'), ...LETTERS } },
    clock: { name: T('Clock, date', 'Часы, дата'), sign: '◷', make: { format: 'HH:mm', lang: RU ? 'ru' : '', ...LETTERS, size: 220, weight: 300 } },
    analog: { name: T('Dial clock', 'Циферблат'), sign: '◔', make: { w: 420, h: 420, color: '#ffffff', color2: '#ff8a4c', seconds: true, ticks: true } },
    shape: { name: T('Shape', 'Фигура'), sign: '■', make: { w: 500, h: 300, shape: 'rect', fill: true, color: '#d9713c', color2: '#2b2f45', gradient: 'none', angle: 180, clear: false, radius: 24, stroke: 0, strokeColor: '#ffffff' } },
    particles: { name: T('Particles', 'Частицы'), sign: '✦', make: { kind: 'snow', count: 180, grain: 50, flow: 50, color: '#ffffff' } },
    sound: { name: T('Sound', 'Эквалайзер'), sign: '▥', make: { w: 1100, h: 260, kind: 'bars', count: 64, thickness: 60, gain: 100, color: '#ffc24b', color2: '#d9713c', gradient: 'none', angle: 180 } },
};
const ANIMS = [['none', T('None', 'Нет')], ['float', T('Float', 'Парит')], ['sway', T('Sway', 'Плывёт')], ['swing', T('Swing', 'Качается')], ['pulse', T('Pulse', 'Пульсирует')],
    ['zoom', T('Slow zoom', 'Медленный наезд')], ['spin', T('Spin', 'Вращается')], ['blink', T('Blink', 'Мерцает')]];
const BLENDS = [['source-over', T('Normal', 'Обычное')], ['screen', T('Screen', 'Экран')], ['lighter', T('Add light', 'Свечение')], ['multiply', T('Multiply', 'Умножение')], ['overlay', T('Overlay', 'Перекрытие')], ['soft-light', T('Soft light', 'Мягкий свет')]];
const FONTS = ['Segoe UI', 'Bahnschrift', 'Arial', 'Georgia', 'Times New Roman', 'Trebuchet MS', 'Verdana', 'Impact', 'Consolas', 'Segoe Script', 'Comic Sans MS'].map(f => [f, f]);
const FORMATS = [['HH:mm', '23:59'], ['HH:mm:ss', '23:59:59'], ['h:mm A', '11:59 PM'], ['dddd', T('Weekday', 'День недели')], ['D MMMM', T('Day and month', 'Число и месяц')], ['dddd, D MMMM', T('Weekday, day, month', 'День недели, число')], ['DD.MM.YYYY', '31.12.2026']];

// ── State ──
let design = null, title = '', describe = '', selected = null, dirty = false, saving = false;
let history = [], future = [], held = null;
const view = $('view'), over = $('over'), stage = $('stage');
let player = null, guides = [], drag = null;
const pick = () => design.layers.find(l => l.id === selected);
const newId = () => { let n = 1; while (design.layers.some(l => l.id === 'l' + n)) n++; return 'l' + n; };

function status(text, bad) { $('status').textContent = text; $('status').classList.toggle('bad', !!bad); $('status').title = text; }

// One step of undo for everything until the hand rests.
function change(now) {
    dirty = true;
    player.set(design); player.draw(performance.now()); drawOver();
    clearTimeout(held);
    // A drag is one step, however long it takes.
    if (now) keep(); else if (!drag) held = setTimeout(keep, 350);
}
function keep() {
    clearTimeout(held); held = null;
    const text = JSON.stringify(design);
    if (history[history.length - 1] === text) return;
    history.push(text); future = [];
    if (history.length > 120) history.shift();
    buttons();
}
function travel(from, to) {
    if (drag) return;
    if (held) keep();
    if (from === history ? history.length < 2 : !future.length) return;
    if (from === history) { to.push(history.pop()); design = JSON.parse(history[history.length - 1]); } else { history.push(future.pop()); design = JSON.parse(history[history.length - 1]); }
    if (!pick()) selected = null;
    dirty = true; player.set(design); refresh();
}
function buttons() { $('undo').disabled = history.length < 2; $('redo').disabled = !future.length; }
function refresh() { buttons(); drawLayers(); drawFields(); player.options.still = selected; player.wake(); drawOver(); }
function select(id) { if (selected !== id) { selected = id; refresh(); } }

// ── Layers ──
function add(type, more) {
    const full = ['image', 'video', 'particles'].includes(type) ? { w: design.width, h: design.height } : {};
    const l = { id: newId(), type, name: TYPES[type].name, x: design.width / 2, y: design.height / 2, ...full, ...clone(COMMON), ...clone(TYPES[type].make), ...more };
    design.layers.push(l); selected = l.id;
    change(true); refresh();
    return l;
}
function remove() { const i = design.layers.findIndex(l => l.id === selected); if (i < 0) return; design.layers.splice(i, 1); selected = null; change(true); refresh(); }
function duplicate() { const l = pick(); if (!l) return; const c = clone(l); c.id = newId(); c.x += 40; c.y += 40; design.layers.splice(design.layers.indexOf(l) + 1, 0, c); selected = c.id; change(true); refresh(); }
function move(id, to) { const i = design.layers.findIndex(l => l.id === id); if (i < 0) return; const [l] = design.layers.splice(i, 1); design.layers.splice(Math.max(0, Math.min(design.layers.length, to)), 0, l); change(true); drawLayers(); }

function drawLayers() {
    const list = $('layers'); list.replaceChildren();
    // The front layer is at the top of the list.
    [...design.layers].reverse().forEach(l => {
        const at = design.layers.indexOf(l);
        const tiny = (sign, hint, act) => el('button', { className: 'tiny', textContent: sign, title: hint, ariaLabel: hint + ': ' + l.name, onclick: act });
        const li = el('li', { className: (l.id === selected ? 'on ' : '') + (l.visible === false ? 'off' : ''), draggable: true },
            el('button', { className: 'name', textContent: TYPES[l.type].sign + '  ' + (l.type === 'text' ? l.text.split('\n')[0] || l.name : l.name), onclick: () => select(l.id) }),
            tiny(l.locked ? '🔒' : '🔓', T('Lock', 'Закрепить'), () => { l.locked = !l.locked; change(true); drawLayers(); drawOver(); }),
            tiny(l.visible === false ? '○' : '●', T('Show or hide', 'Показать или скрыть'), () => { l.visible = l.visible === false; change(true); drawLayers(); }),
            tiny('▲', T('Forward', 'Выше'), () => move(l.id, at + 1)), tiny('▼', T('Back', 'Ниже'), () => move(l.id, at - 1)));
        li.children[1].style.opacity = l.locked ? 1 : 0.3;
        li.ondragstart = e => { e.dataTransfer.setData('text/wallkiln-layer', l.id); };
        li.ondragover = e => { if (e.dataTransfer.types.includes('text/wallkiln-layer')) { e.preventDefault(); li.classList.add('over'); } };
        li.ondragleave = () => li.classList.remove('over');
        li.ondrop = e => { e.preventDefault(); e.stopPropagation(); li.classList.remove('over'); const id = e.dataTransfer.getData('text/wallkiln-layer'); const from = design.layers.findIndex(x => x.id === id); move(id, from < at ? at : at + (from === at ? 0 : 1)); };
        list.append(li);
    });
    if (!design.layers.length) list.append(el('li', { className: 'note', textContent: T('Nothing yet: add a layer above or drop a file onto the picture.', 'Пока пусто: добавьте слой выше или перетащите файл на картинку.') }));
}

// ── The fields on the right ──
function field(label, control) { return el('label', { className: 'field' }, el('span', { textContent: label }), control); }
function slide(o, key, label, low, high, step) {
    const value = o[key] == null ? 0 : o[key];
    const range = el('input', { type: 'range', min: low, max: high, step: step || 1, value }), num = el('input', { type: 'number', step: step || 1, value: Math.round(value * 100) / 100, ariaLabel: label });
    const put = v => { if (!isFinite(v)) return; o[key] = v; change(); };
    range.oninput = () => { num.value = range.value; put(+range.value); };
    num.oninput = () => { if (num.value === '') return; const v = Math.max(low < 0 ? -1e5 : low, Math.min(Math.max(high, 1e4) * (key === 'opacity' || key === 'volume' ? 0 : 1) || high, +num.value)); range.value = v; put(v); };
    num.dataset.key = key;
    return field(label, el('span', { className: 'slide' }, range, num));
}
function choose(o, key, label, options, after) {
    const s = el('select', {}, ...options.map(([v, t]) => el('option', { value: v, textContent: t })));
    if (!options.some(([v]) => String(v) === String(o[key]))) s.append(el('option', { value: o[key], textContent: o[key] }));
    s.value = o[key];
    s.onchange = () => { o[key] = typeof options[0][0] === 'number' ? +s.value : s.value; change(true); drawFields(); if (after) after(); };
    return field(label, s);
}
function color(o, key, label) { const i = el('input', { type: 'color', value: /^#[0-9a-f]{6}$/i.test(o[key]) ? o[key] : '#ffffff' }); i.oninput = () => { o[key] = i.value; change(); }; return field(label, i); }
function check(o, key, label, hint) { const i = el('input', { type: 'checkbox', checked: !!o[key] }); i.onchange = () => { o[key] = i.checked; change(true); drawFields(); }; const f = field(label, i); if (hint) f.title = hint; return f; }
function line(o, key, label, big) { const i = big ? el('textarea', { value: o[key] || '', rows: 3 }) : el('input', { type: 'text', value: o[key] || '' }); i.oninput = () => { o[key] = i.value; change(); if (key === 'name' || key === 'text') drawLayers(); }; return field(label, i); }
const head = text => el('h2', { textContent: text });

function drawFields() {
    const box = $('fields'), l = pick(); box.replaceChildren();
    if (!l) {
        box.append(head(T('Wallpaper', 'Обои')), color(design, 'background', T('Background', 'Фон')),
            choose(design, 'fps', T('Smoothness', 'Плавность'), [[30, T('30 fps, lighter', '30 к/с, легче')], [60, T('60 fps', '60 к/с')]]),
            el('p', { className: 'note', textContent: T('Pick a layer to change it. Drag it to move, pull a corner to resize, the round handle to turn. Arrows move by a pixel, Delete removes, Ctrl+D copies.',
                'Выберите слой, чтобы изменить его. Тяните, чтобы двигать; за угол — менять размер; за круглую ручку — поворачивать. Стрелки двигают на пиксель, Delete удаляет, Ctrl+D копирует.') }));
        return;
    }
    const f = [head(TYPES[l.type].name)], letters = l.type === 'text' || l.type === 'clock';
    if (l.type !== 'text') f.push(line(l, 'name', T('Name', 'Название')));
    if (l.type === 'text') f.push(line(l, 'text', T('Text', 'Текст'), true));
    if (l.type === 'clock') { f.push(choose(l, 'lang', T('Language', 'Язык даты'), [['', T('Of the computer', 'Как на компьютере')], ['ru', 'Русский'], ['en', 'English'], ['uk', 'Українська'], ['de', 'Deutsch'], ['fr', 'Français'], ['es', 'Español'], ['zh', '中文'], ['ja', '日本語']]),
        choose(l, 'format', T('Shows', 'Показывает'), FORMATS), line(l, 'format', T('Pattern', 'Шаблон'))); f[f.length - 1].title = 'HH H hh h mm ss A · dddd ddd D DD · MMMM MMM MM M · YYYY YY · [' + T('plain text', 'обычный текст') + ']'; }
    if (letters) {
        f.push(slide(l, 'size', T('Size', 'Размер'), 8, 600), choose(l, 'font', T('Font', 'Шрифт'), FONTS));
        f.push(el('div', { className: 'row' }, el('button', { textContent: l.fontAsset ? T('Change own font…', 'Сменить свой шрифт…') : T('Own font…', 'Свой шрифт…'), onclick: () => browse('.ttf,.otf,.woff,.woff2', names => { l.fontAsset = names[0]; change(true); drawFields(); }) }),
            ...(l.fontAsset ? [el('button', { textContent: T('Remove font', 'Убрать шрифт'), onclick: () => { delete l.fontAsset; change(true); drawFields(); } })] : [])));
        f.push(choose(l, 'weight', T('Weight', 'Насыщенность'), [[100, T('Thin', 'Тонкий')], [300, T('Light', 'Лёгкий')], [400, T('Regular', 'Обычный')], [600, T('Semibold', 'Полужирный')], [800, T('Bold', 'Жирный')]]),
            check(l, 'italic', T('Italic', 'Курсив')), color(l, 'color', T('Colour', 'Цвет')),
            choose(l, 'align', T('Align', 'Выравнивание'), [['left', T('Left', 'Слева')], ['center', T('Centre', 'По центру')], ['right', T('Right', 'Справа')]]),
            slide(l, 'spacing', T('Spacing', 'Интервал'), -20, 100), slide(l, 'stroke', T('Outline', 'Обводка'), 0, 30), ...(l.stroke ? [color(l, 'strokeColor', T('Outline colour', 'Цвет обводки'))] : []));
    } else {
        if (l.type === 'image' || l.type === 'video') f.push(el('div', { className: 'row' }, el('button', { textContent: T('Replace file…', 'Заменить файл…'), onclick: () => browse(TYPES[l.type].pick, names => { l.asset = names[0]; change(true); }) }),
            el('button', { textContent: T('Fill the screen', 'На весь экран'), onclick: () => { Object.assign(l, { x: design.width / 2, y: design.height / 2, w: design.width, h: design.height, rot: 0 }); change(true); drawFields(); } })),
            choose(l, 'fit', T('Fit', 'Вписать'), [['cover', T('Fill, cut edges', 'Заполнить, обрезав края')], ['contain', T('Whole picture', 'Целиком')], ['stretch', T('Stretch', 'Растянуть')]]), slide(l, 'radius', T('Round corners', 'Скругление'), 0, 540));
        if (l.type === 'video') f.push(slide(l, 'volume', T('Volume', 'Громкость'), 0, 100), slide(l, 'rate', T('Speed, %', 'Скорость, %'), 10, 300));
        if (l.type === 'shape') f.push(choose(l, 'shape', T('Shape', 'Форма'), [['rect', T('Rectangle', 'Прямоугольник')], ['ellipse', T('Ellipse', 'Эллипс')]]), check(l, 'fill', T('Fill', 'Заливка')), ...(l.shape === 'rect' ? [slide(l, 'radius', T('Round corners', 'Скругление'), 0, 540)] : []),
            slide(l, 'stroke', T('Outline', 'Обводка'), 0, 60), ...(l.stroke ? [color(l, 'strokeColor', T('Outline colour', 'Цвет обводки'))] : []));
        if (l.type === 'particles') f.push(choose(l, 'kind', T('Kind', 'Вид'), [['snow', T('Snow', 'Снег')], ['rain', T('Rain', 'Дождь')], ['stars', T('Stars', 'Звёзды')], ['fireflies', T('Fireflies', 'Светлячки')], ['dust', T('Dust', 'Пыль')], ['bubbles', T('Bubbles', 'Пузыри')]]),
            slide(l, 'count', T('How many', 'Количество'), 5, 800), slide(l, 'grain', T('Size', 'Размер'), 5, 200), slide(l, 'flow', T('Speed', 'Скорость'), 0, 200));
        if (l.type === 'sound') f.push(choose(l, 'kind', T('Kind', 'Вид'), [['bars', T('Bars', 'Столбики')], ['mirror', T('Both ways', 'В обе стороны')], ['ring', T('Ring', 'Кольцо')], ['wave', T('Wave', 'Волна')]]),
            slide(l, 'count', T('Bars', 'Столбиков'), 8, 200), slide(l, 'thickness', T('Thickness, %', 'Толщина, %'), 5, 100), slide(l, 'gain', T('Height, %', 'Высота, %'), 10, 300));
        if (l.type === 'analog') f.push(check(l, 'seconds', T('Second hand', 'Секундная стрелка')), check(l, 'ticks', T('Minute marks', 'Деления минут')), color(l, 'color2', T('Its colour', 'Цвет секундной')));
        if (['shape', 'sound', 'particles', 'analog'].includes(l.type)) f.push(color(l, 'color', T('Colour', 'Цвет')));
        if (l.type === 'shape' || l.type === 'sound') { f.push(choose(l, 'gradient', T('Gradient', 'Градиент'), [['none', T('None', 'Нет')], ['linear', T('Straight', 'Прямой')], ['radial', T('Round', 'Круговой')]]));
            if (l.gradient !== 'none') f.push(color(l, 'color2', T('Second colour', 'Второй цвет')), check(l, 'clear', T('Fade to clear', 'В прозрачность')), ...(l.gradient === 'linear' ? [slide(l, 'angle', T('Angle', 'Угол'), 0, 360)] : [])); }
    }
    f.push(head(T('Place', 'Положение')), slide(l, 'x', T('Across', 'По горизонтали'), 0, design.width), slide(l, 'y', T('Down', 'По вертикали'), 0, design.height));
    if (!letters) f.push(slide(l, 'w', T('Width', 'Ширина'), 4, design.width), slide(l, 'h', T('Height', 'Высота'), 4, design.height));
    f.push(slide(l, 'rot', T('Turn', 'Поворот'), -180, 180), slide(l, 'opacity', T('Opacity, %', 'Непрозрачность, %'), 0, 100));
    f.push(head(T('Motion', 'Движение')), choose(l, 'anim', T('Motion', 'Движение'), ANIMS));
    if (l.anim !== 'none') f.push(slide(l, 'speed', T('Speed', 'Скорость'), 1, 200), slide(l, 'amount', T('How much', 'Сила'), 1, 200), el('p', { className: 'note', textContent: T('A picked layer keeps still. Click beside it to see the motion.', 'Выбранный слой стоит на месте. Щёлкните мимо него, чтобы увидеть движение.') }));
    f.push(slide(l, 'parallax', T('Follow mouse', 'За мышью'), -100, 100), slide(l, 'bass', T('Beat with bass', 'В такт басам'), 0, 200));
    f.push(head(T('Look', 'Эффекты')), slide(l, 'blur', T('Blur', 'Размытие'), 0, 80), slide(l, 'glow', T('Glow, shadow', 'Свечение, тень'), 0, 120), ...(l.glow ? [color(l, 'glowColor', T('Its colour', 'Цвет свечения'))] : []), choose(l, 'blend', T('Blending', 'Наложение'), BLENDS));
    f.push(head(T('For others', 'Для других')), check(l, 'expose', T('In settings', 'В настройках'), T('People can show or hide this layer and change its colour and text in WallKiln', 'В WallKiln можно будет скрыть слой, сменить его цвет и текст')));
    f.push(el('div', { className: 'row' }, el('button', { textContent: T('Duplicate', 'Копировать'), onclick: duplicate }), el('button', { textContent: T('Delete', 'Удалить'), onclick: remove })));
    box.append(...f);
}

// ── The picture: pick, move, resize, turn ──
const toDesign = e => { const r = over.getBoundingClientRect(), d = devicePixelRatio; return { x: ((e.clientX - r.left) * d - player.left) / player.scale, y: ((e.clientY - r.top) * d - player.top) / player.scale }; };
const turned = (l, p) => { const a = -(l.rot || 0) * Math.PI / 180, x = p.x - l.x, y = p.y - l.y; return { x: x * Math.cos(a) - y * Math.sin(a), y: x * Math.sin(a) + y * Math.cos(a) }; };
const outward = (l, x, y) => { const a = (l.rot || 0) * Math.PI / 180; return { x: l.x + x * Math.cos(a) - y * Math.sin(a), y: l.y + x * Math.sin(a) + y * Math.cos(a) }; };
function handles(l) {
    const b = player.box(l), far = 34 * devicePixelRatio / player.scale;
    return [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([sx, sy]) => ({ kind: 'size', sx, sy, ...outward(l, sx * b.w / 2, sy * b.h / 2) })).concat({ kind: 'turn', ...outward(l, 0, -b.h / 2 - far) });
}
function drawOver() {
    const g = over.getContext('2d'), d = devicePixelRatio, k = player.scale; g.setTransform(1, 0, 0, 1, 0, 0); g.clearRect(0, 0, over.width, over.height);
    // What lies outside the wallpaper is dimmed.
    g.fillStyle = 'rgba(18,19,28,0.72)'; g.beginPath(); g.rect(0, 0, over.width, over.height); g.rect(player.left, player.top, design.width * k, design.height * k); g.fill('evenodd');
    const at = p => [player.left + p.x * k, player.top + p.y * k];
    g.strokeStyle = '#ffc24b'; g.lineWidth = d;
    for (const u of guides) { g.beginPath(); if (u.x != null) { g.moveTo(player.left + u.x * k, 0); g.lineTo(player.left + u.x * k, over.height); } else { g.moveTo(0, player.top + u.y * k); g.lineTo(over.width, player.top + u.y * k); } g.stroke(); }
    const l = pick(); if (!l || l.visible === false) return;
    const hs = handles(l); g.strokeStyle = l.locked ? '#8a8da3' : '#d9713c'; g.lineWidth = 2 * d; g.beginPath(); hs.slice(0, 4).forEach(h => g.lineTo(...at(h))); g.closePath(); g.stroke();
    if (l.locked) return;
    const top = outward(l, 0, -player.box(l).h / 2); g.beginPath(); g.moveTo(...at(top)); g.lineTo(...at(hs[4])); g.stroke();
    g.fillStyle = '#fff'; for (const h of hs) { const [x, y] = at(h); g.beginPath(); h.kind === 'turn' ? g.arc(x, y, 6 * d, 0, 7) : g.rect(x - 5 * d, y - 5 * d, 10 * d, 10 * d); g.fill(); g.stroke(); }
}
function under(p) { return [...design.layers].reverse().find(l => { if (l.visible === false || l.locked) return false; const b = player.box(l), q = turned(l, p); return Math.abs(q.x) <= b.w / 2 && Math.abs(q.y) <= b.h / 2; }); }
over.onpointerdown = e => {
    if (e.button) return;
    const p = toDesign(e), l = pick(), reach = 11 * devicePixelRatio / player.scale;
    const h = l && !l.locked && l.visible !== false && handles(l).find(h => Math.hypot(h.x - p.x, h.y - p.y) < reach);
    if (h) drag = { kind: h.kind, h, from: p, was: clone(l), box: player.box(l) };
    else { const hit = under(p); select(hit ? hit.id : null); if (hit) drag = { kind: 'move', from: p, was: clone(hit) }; }
    if (drag) over.setPointerCapture(e.pointerId);
    over.focus();
};
over.onpointermove = e => {
    const p = toDesign(e), r = over.getBoundingClientRect();
    player.mouse = { x: Math.max(-1, Math.min(1, (p.x / design.width) * 2 - 1)), y: Math.max(-1, Math.min(1, (p.y / design.height) * 2 - 1)) };
    player.wake(); if (r.width && !drag) { const l = pick(), reach = 11 * devicePixelRatio / player.scale, h = l && !l.locked && handles(l).find(h => Math.hypot(h.x - p.x, h.y - p.y) < reach); over.style.cursor = h ? (h.kind === 'turn' ? 'grab' : (h.sx === h.sy ? 'nwse-resize' : 'nesw-resize')) : under(p) ? 'move' : 'default'; return; }
    const l = pick(), w = drag && drag.was; if (!drag || !l) return;
    if (drag.kind === 'move') {
        l.x = Math.round(w.x + p.x - drag.from.x); l.y = Math.round(w.y + p.y - drag.from.y); guides = [];
        if (!e.altKey && !l.rot) {
            const b = player.box(l), near = 8 * devicePixelRatio / player.scale;
            const snap = (key, size, half) => { for (const [line, v] of [[size / 2, size / 2], [0, half], [size, size - half]]) if (Math.abs(l[key] - v) < near) { l[key] = v; guides.push({ [key]: line }); return; } };
            snap('x', design.width, b.w / 2); snap('y', design.height, b.h / 2);
        }
    } else if (drag.kind === 'turn') {
        let a = Math.atan2(p.x - l.x, l.y - p.y) * 180 / Math.PI; if (e.shiftKey) a = Math.round(a / 15) * 15; else if (Math.abs(a) < 2) a = 0; l.rot = Math.round(a * 10) / 10;
    } else {
        // The corner across stays where it is.
        const q = turned(w, p), ox = -drag.h.sx * drag.box.w / 2, oy = -drag.h.sy * drag.box.h / 2;
        let nw = Math.max(8, (q.x - ox) * drag.h.sx), nh = Math.max(8, (q.y - oy) * drag.h.sy);
        if (l.size) { const s = Math.max(nw / drag.box.w, nh / drag.box.h); l.size = Math.max(6, Math.round(w.size * s)); const b = player.box(l); nw = b.w; nh = b.h; }
        else { if (e.shiftKey || l.type === 'analog' || l.type === 'image' || l.type === 'video') { const s = Math.max(nw / w.w, nh / w.h); if (!(e.ctrlKey || e.metaKey)) { nw = w.w * s; nh = w.h * s; } } l.w = Math.round(nw); l.h = Math.round(nh); }
        const c = outward(w, ox + drag.h.sx * nw / 2, oy + drag.h.sy * nh / 2); l.x = Math.round(c.x); l.y = Math.round(c.y);
    }
    change();
    for (const i of document.querySelectorAll('#fields input[data-key]')) if (l[i.dataset.key] != null) { i.value = Math.round(l[i.dataset.key] * 100) / 100; i.previousSibling.value = i.value; }
};
over.onpointerup = over.onpointercancel = () => { if (drag) { drag = null; guides = []; keep(); drawOver(); } };

addEventListener('keydown', e => {
    if (document.querySelector('dialog[open]')) return;
    const ctrl = e.ctrlKey || e.metaKey, typing = /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement.tagName) && !/^(range|checkbox|color)$/.test(document.activeElement.type), l = pick();
    if (ctrl && e.code === 'KeyS') { e.preventDefault(); save(); return; }
    if (typing) return;
    if (ctrl && e.code === 'KeyZ') { e.preventDefault(); e.shiftKey ? travel(future, history) : travel(history, future); }
    else if (ctrl && e.code === 'KeyY') { e.preventDefault(); travel(future, history); }
    else if (ctrl && e.code === 'KeyD') { e.preventDefault(); duplicate(); }
    else if (e.code === 'Delete' && l) { e.preventDefault(); remove(); }
    else if (e.code === 'Escape') select(null);
    else if (l && !l.locked && document.activeElement === over && e.code.startsWith('Arrow')) {
        e.preventDefault(); const n = e.shiftKey ? 10 : 1;
        l.x += e.code === 'ArrowLeft' ? -n : e.code === 'ArrowRight' ? n : 0; l.y += e.code === 'ArrowUp' ? -n : e.code === 'ArrowDown' ? n : 0; change(); drawFields();
    }
});

// ── Files ──
async function send(path, body) {
    const r = await fetch(path, { method: 'POST', body });
    const text = await r.text();
    if (!r.ok) throw new Error(text || r.status);
    return text ? JSON.parse(text) : {};
}
async function upload(files) {
    const names = [];
    for (const f of files) { status(T('Adding ', 'Добавляю ') + f.name + '…'); names.push((await send('upload?name=' + encodeURIComponent(f.name), f)).name); }
    status(''); return names;
}
function browse(accept, then) {
    const i = $('file'); i.accept = accept; i.value = '';
    i.onchange = async () => { try { if (i.files.length) then(await upload(i.files)); } catch (e) { status(e.message, true); } };
    i.click();
}
const kindOf = name => /\.(mp4|webm)$/i.test(name) ? 'video' : 'image';
async function place(files) {
    try { for (const name of await upload(files)) if (/\.(ttf|otf|woff2?)$/i.test(name)) { const l = pick(); if (l && l.size) { l.fontAsset = name; change(true); refresh(); } } else add(kindOf(name), { asset: name }); } catch (e) { status(e.message, true); }
}
stage.ondragover = e => { if (e.dataTransfer.types.includes('Files')) { e.preventDefault(); stage.classList.add('drop'); } };
stage.ondragleave = () => stage.classList.remove('drop');
stage.ondrop = e => { e.preventDefault(); stage.classList.remove('drop'); if (e.dataTransfer.files.length) place([...e.dataTransfer.files]); };

// ── Saving ──
function properties() {
    const p = {}; let order = 1;
    const rgb = c => [1, 3, 5].map(i => +(parseInt(c.slice(i, i + 2), 16) / 255).toFixed(4)).join(' ');
    for (const l of design.layers) if (l.expose) {
        const name = l.type === 'text' ? l.text.split('\n')[0].slice(0, 40) || l.name : l.name;
        p[l.id + '_visible'] = { order: order++, text: name, type: 'bool', value: l.visible !== false };
        const condition = l.id + '_visible.value';
        if (l.type === 'text') p[l.id + '_text'] = { order: order++, text: T('Text', 'Текст'), type: 'textinput', value: l.text, condition };
        if (/^#[0-9a-f]{6}$/i.test(l.color || '')) p[l.id + '_color'] = { order: order++, text: T('Colour', 'Цвет'), type: 'color', value: rgb(l.color), condition };
    }
    return p;
}
async function save(quiet) {
    if (saving) return false;
    saving = true; for (const b of ['save', 'apply']) $(b).disabled = true;
    try {
        if (held) keep();
        status(T('Saving…', 'Сохраняю…'));
        // The picture for the library: what the stage shows now.
        const still = player.options.still; player.options.still = null; player.draw(performance.now()); player.options.still = still;
        const small = el('canvas', { width: 640, height: 360 });
        small.getContext('2d').drawImage(view, player.left, player.top, design.width * player.scale, design.height * player.scale, 0, 0, 640, 360);
        const blob = await new Promise(r => small.toBlob(r, 'image/jpeg', 0.9));
        await send('preview', blob);
        const now = () => JSON.stringify([design, title, describe]), before = now();
        const done = await send('save', JSON.stringify({ design, title: title.trim() || T('My wallpaper', 'Мои обои'), description: describe, properties: properties() }));
        if (now() === before) dirty = false;
        if (!quiet) status(T('Saved to the library: ', 'Сохранено в библиотеку: ') + done.folder);
        return true;
    } catch (e) { status(T('Not saved: ', 'Не сохранено: ') + e.message, true); return false; } finally { saving = false; for (const b of ['save', 'apply']) $(b).disabled = false; }
}

// ── Templates ──
const layer = (id, type, more) => ({ id, type, name: TYPES[type].name, x: 960, y: 540, ...(['image', 'video', 'particles'].includes(type) ? { w: 1920, h: 1080 } : {}), ...COMMON, ...TYPES[type].make, ...more });
const sky = (a, b, angle) => layer('l1', 'shape', { name: T('Sky', 'Небо'), w: 1920, h: 1080, radius: 0, color: a, color2: b, gradient: 'linear', angle: angle || 180, locked: true });
const TEMPLATES = [
    [T('Empty', 'Пустые'), () => []],
    [T('Evening clock', 'Вечерние часы'), () => [sky('#28315c', '#e2825a'), layer('l2', 'shape', { name: T('Sun', 'Солнце'), shape: 'ellipse', x: 960, y: 800, w: 460, h: 460, color: '#ffd9a0', color2: '#ff9a5c', gradient: 'linear', glow: 90, glowColor: '#ffb070' }),
        layer('l3', 'shape', { name: T('Ground', 'Земля'), x: 960, y: 990, w: 1920, h: 360, radius: 0, color: '#2a2140', color2: '#171226', gradient: 'linear' }), layer('l4', 'particles', { kind: 'fireflies', count: 45, y: 800, h: 560, color: '#ffe0a0' }),
        layer('l5', 'clock', { y: 330, size: 250, weight: 300, expose: true }), layer('l6', 'clock', { name: T('Date', 'Дата'), y: 510, size: 54, format: 'dddd, D MMMM' })]],
    [T('Snowy night', 'Снежная ночь'), () => [sky('#0b1230', '#3c5a8c'), layer('l2', 'particles', { name: T('Stars', 'Звёзды'), kind: 'stars', count: 220, y: 300, h: 600 }), layer('l3', 'shape', { name: T('Moon', 'Луна'), shape: 'ellipse', x: 1480, y: 240, w: 190, h: 190, color: '#f4f1de', glow: 80, glowColor: '#bcd0ff' }),
        layer('l4', 'shape', { name: T('Hill', 'Холм'), shape: 'ellipse', x: 500, y: 1180, w: 2100, h: 620, color: '#c3d4ee', color2: '#7e9ac6', gradient: 'linear' }), layer('l5', 'shape', { name: T('Hill', 'Холм'), shape: 'ellipse', x: 1600, y: 1210, w: 1900, h: 560, color: '#e8f0fc', color2: '#9db5da', gradient: 'linear' }),
        layer('l6', 'particles', { count: 260 })]],
    [T('Music', 'Музыка'), () => [sky('#120c24', '#3a1c4e', 135), layer('l2', 'particles', { kind: 'dust', count: 120, color: '#d7b6ff' }), layer('l3', 'sound', { kind: 'ring', w: 900, h: 900, count: 120, color: '#ff8a5c', glow: 24, glowColor: '#ff5c8a', expose: true }), layer('l4', 'clock', { size: 150, weight: 300, bass: 40 })]],
    [T('Rain and text', 'Дождь и текст'), () => [sky('#1f2a36', '#4b6070'), layer('l2', 'particles', { kind: 'rain', count: 320, color: '#bcd4e6' }), layer('l3', 'text', { text: T('Slow down', 'Не спеши'), size: 170, weight: 300, spacing: 12, anim: 'float', amount: 25, expose: true })]],
    [T('From my file…', 'Из моего файла…'), null],
];
function showStart() {
    const d = $('start'); d.querySelector('h1').textContent = T('New wallpaper', 'Новые обои'); d.querySelector('p').textContent = T('Start from a sample or from your own picture or video. Everything can be changed.', 'Начните с образца, своей картинки или видео. Потом можно изменить всё.');
    $('start-language').textContent = RU ? 'English' : 'По-русски'; $('start-language').onclick = () => $('language').click();
    const cards = d.querySelector('.cards'); cards.replaceChildren();
    for (const [name, make] of TEMPLATES) {
        const c = el('canvas', { width: 400, height: 225 });
        if (make) { const p = new WallKilnPlayer(c, blank(make()), { editing: true }); p.heard = demoSound(1); p.paused = true; for (let i = 0; i < 12; i++) p.draw(performance.now() + i * 100); }
        else { const g = c.getContext('2d'); g.fillStyle = '#a3a6bb'; g.font = '300 96px Segoe UI'; g.textAlign = 'center'; g.textBaseline = 'middle'; g.fillText('＋', 200, 112); }
        cards.append(el('button', { onclick: () => {
            d.close(); if (make) { begin(blank(make())); dirty = !!make().length; } else browse(TYPES.image.pick + ',' + TYPES.video.pick, names => { for (const n of names) add(kindOf(n), { asset: n }); });
        } }, c, el('span', { textContent: name })));
    }
    d.showModal();
}
const blank = layers => ({ format: 1, width: 1920, height: 1080, background: '#101426', fps: 30, layers });
function demoSound(t) { return Array.from({ length: 128 }, (_, i) => { const x = i % 64; return Math.max(0, Math.exp(-x / 24) * (0.35 + 0.6 * Math.abs(Math.sin(x * 1.3 + t * 2.1) * Math.cos(x * 0.5 - t * 1.4))) * (0.7 + 0.3 * Math.sin(t * 7))); }); }

function begin(d) {
    design = d; selected = null; history = [JSON.stringify(design)]; future = [];
    if (player) player.set(design); else player = new WallKilnPlayer(view, design, { editing: true, contain: true });
    fit(); refresh();
}
function fit() {
    const r = stage.getBoundingClientRect(), w = Math.max(1, Math.round(r.width * devicePixelRatio)), h = Math.max(1, Math.round(r.height * devicePixelRatio));
    over.width = w; over.height = h; player.resize(w, h); drawOver();
}

// ── Start ──
async function main() {
    document.documentElement.lang = RU ? 'ru' : 'en';
    document.title = T('WallKiln editor', 'Редактор WallKiln');
    for (const [id, text] of [['save', T('Save', 'Сохранить')], ['apply', T('Put on desktop', 'На рабочий стол')], ['about', T('Description…', 'Описание…')], ['add-head', T('Add', 'Добавить')], ['layers-head', T('Layers, front first', 'Слои, верхний — первый')], ['info-ok', T('Done', 'Готово')]]) $(id).textContent = text;
    $('title').ariaLabel = T('Name of the wallpaper', 'Название обоев'); $('title').placeholder = T('My wallpaper', 'Мои обои');
    $('undo').title = $('undo').ariaLabel = T('Undo (Ctrl+Z)', 'Отменить (Ctrl+Z)'); $('redo').title = $('redo').ariaLabel = T('Redo (Ctrl+Y)', 'Вернуть (Ctrl+Y)');
    $('demo-label').lastElementChild.textContent = T('Sample sound', 'Пример звука'); $('demo-label').title = T('Let sound layers move in the editor. On the desktop they follow the sound that is playing.', 'Чтобы слои со звуком двигались в редакторе. На рабочем столе они следуют за настоящим звуком.');
    $('info').querySelector('h1').textContent = T('Description', 'Описание'); $('info').querySelector('label span').textContent = T('What others see in the Workshop', 'Его увидят другие в Workshop');
    for (const [type, t] of Object.entries(TYPES)) $('add').append(el('button', { textContent: t.sign + '  ' + t.name, onclick: () => t.pick ? browse(t.pick, names => { for (const n of names) add(type, { asset: n }); }) : add(type) }));
    $('language').textContent = RU ? 'EN' : 'RU'; $('language').title = RU ? 'English' : 'По-русски';
    $('language').onclick = () => { document.cookie = 'wallkiln_language=' + (RU ? 'en' : 'ru') + '; path=/; max-age=31536000; samesite=strict'; location.reload(); };
    $('undo').onclick = () => travel(history, future); $('redo').onclick = () => travel(future, history);
    $('save').onclick = () => save();
    $('apply').onclick = async () => { if (await save(true)) try { await send('apply', ''); status(T('It is on your desktop.', 'Обои на рабочем столе.')); } catch (e) { status(e.message, true); } };
    $('about').onclick = () => { $('describe').value = describe; $('info').showModal(); }; $('info-ok').onclick = () => $('info').close();
    $('describe').oninput = () => { describe = $('describe').value; dirty = true; };
    $('title').oninput = () => { title = $('title').value; dirty = true; };
    addEventListener('beforeunload', e => { if (dirty) e.preventDefault(); });
    addEventListener('pagehide', () => navigator.sendBeacon('bye'));
    setInterval(() => fetch('ping', { method: 'POST' }).catch(() => status(T('WallKiln closed the editor: your changes can no longer be saved.', 'WallKiln закрыл редактор: изменения уже не сохранить.'), true)), 5000);
    fetch('ping', { method: 'POST' });
    new EventSource('alive');

    const got = await (await fetch('design')).json();
    title = got.title || ''; describe = got.description || ''; $('title').value = title;
    begin(got.design || blank([]));
    new ResizeObserver(fit).observe(stage);
    setInterval(() => { if ($('demo').checked && design.layers.some(l => l.type === 'sound' || l.bass > 0)) { player.heard = demoSound(performance.now() / 1000); player.wake(); } else player.heard.fill(0); }, 40);
    // The box of a clock changes with the time.
    setInterval(() => { if (!drag) drawOver(); }, 1000);
    document.fonts.ready.then(() => { player.wake(); drawOver(); });
    if (got.fresh) showStart();
    if (got.copy) status(T('A copy: the original stays as it is.', 'Это копия: оригинал останется как был.'));
}
main().catch(e => status(e.message, true));
