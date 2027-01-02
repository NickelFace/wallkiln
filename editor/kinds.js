// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// kinds.js — what a layer can be, and the samples a wallpaper can start from.
'use strict';
const COMMON = { visible: true, opacity: 100, rot: 0, anim: 'none', speed: 50, amount: 50, parallax: 0, bass: 0, blur: 0, glow: 0, glowColor: '#000000', blend: 'source-over',
    bright: 100, contrast: 100, saturate: 100, hue: 0, clip: 'none', clipSoft: 0, clipOut: false, warp: 'none', warpAmount: 12, warpSize: 160, warpSpeed: 50,
    hover: 'none', click: 'none', clickTarget: '', dayOn: false, dayFrom: 6, dayTo: 18, daySoft: 30 };
// Of a picture that is a sheet of frames; only the fields need them, layers keep what differs.
const SHEET = { cols: 1, rows: 1, row: 0, frame: 0, fps: 0 };
const OWN = { from: 'all', dir: 0, spread: 40, life: 6, fall: 0, turn: 0, fade: true, pull: 0, vary: 50, slow: 0, swirl: 0, sizeEnd: 100, tints: 1, tint2: '#ff8800', tint3: '#ff0000', trail: 0, burst: false, wait: 0, onBass: 0, floor: 'none', cells: 'life', fromPath: '', fromAsset: '', onDeath: '', deathCount: 8 }; // of particles
const OWN_NEW = Object.keys(OWN).slice(Object.keys(OWN).indexOf('vary')); // since 0.14.0
const ALONG = { way: '', wayAt: 0, waySpeed: 200, wayTurn: true }, CURVE = { curve: '', curveAt: 50, curveSpeed: 0 }; // on a path
const LETTERS = { size: 90, font: 'Segoe UI', weight: 400, italic: false, color: '#ffffff', align: 'center', spacing: 0, stroke: 0, strokeColor: '#000000' };
// Of letters and of every layer; only what differs is kept with a layer.
const PLAIN = { back: false, backColor: '#000000', backOpacity: 60, backPad: 24, backRadius: 16, wrap: 0, maxLines: 0, leading: 100, anchor: 'none', cover: false, coverFade: 600, whenPlaying: false };
// What a layer drawn by code starts with.
const DRAWING = `// ${T('g is a canvas as in a web page. It is empty before each picture.', 'g — холст, как на веб-странице. Перед каждым кадром он пустой.')}
function draw(g, width, height) {
    g.lineWidth = 6;
    g.lineCap = 'round';
    for (let i = 0; i < 24; i++) {
        const a = i / 24 * Math.PI * 2 + engine.runtime * 0.3;
        const far = height * (0.3 + 0.15 * Math.sin(engine.runtime * 2 + i * 0.8));
        g.strokeStyle = 'hsl(' + (i * 15 + engine.runtime * 40) % 360 + ' 80% 65%)';
        g.beginPath();
        g.moveTo(width / 2 + Math.cos(a) * height * 0.12, height / 2 + Math.sin(a) * height * 0.12);
        g.lineTo(width / 2 + Math.cos(a) * far, height / 2 + Math.sin(a) * far);
        g.stroke();
    }
}
`;
const TYPES = {
    image: { name: T('Picture', 'Картинка'), sign: '▣', pick: 'image/png,image/jpeg,image/webp,image/gif,image/bmp,image/svg+xml,.svg', make: { fit: 'cover', radius: 0 } },
    video: { name: T('Video', 'Видео'), sign: '▶', pick: 'video/mp4,video/webm', make: { fit: 'cover', radius: 0, volume: 0, rate: 100 } },
    text: { name: T('Text', 'Текст'), sign: 'T', make: { text: T('Your text', 'Ваш текст'), ...LETTERS } },
    clock: { name: T('Clock, date', 'Часы, дата'), sign: '◷', make: { format: 'HH:mm', ...LETTERS, size: 220, weight: 300 } },
    analog: { name: T('Dial clock', 'Циферблат'), sign: '◔', make: { w: 420, h: 420, color: '#ffffff', color2: '#ff8a4c', seconds: true, ticks: true } },
    shape: {
        name: T('Shape', 'Фигура'), sign: '■',
        make: { w: 500, h: 300, shape: 'rect', fill: true, color: '#d9713c', color2: '#2b2f45', gradient: 'none', angle: 180, clear: false, radius: 24, stroke: 0, strokeColor: '#ffffff' },
    },
    particles: { name: T('Particles', 'Частицы'), sign: '✦', make: { kind: 'snow', count: 180, grain: 50, flow: 50, color: '#ffffff', pull: 0 } },
    sound: { name: T('Sound', 'Эквалайзер'), sign: '▥', make: { w: 1100, h: 260, kind: 'bars', count: 64, thickness: 60, gain: 100, color: '#ffc24b', color2: '#d9713c', gradient: 'none', angle: 180 } },
    model: { name: T('3D model', '3D-модель'), sign: '⬢', make: { w: 600, h: 600, form: 'knot', z: 0, rotX: 20, rotY: -30, spinX: 0, spinY: 20, lens: 30, act: 1, actSpeed: 100, material: 'own', color: '#d9713c', metal: 30, rough: 35, emit: 0,
        light: 100, lightColor: '#ffffff', lightDir: -40, lightHigh: 40, ambient: 60, rim: 0, rimColor: '#8ab4ff' } },
    canvas: { name: T('Drawn by code', 'Рисунок из кода'), sign: '✎', make: { w: 800, h: 600, code: DRAWING } },
    path: { name: T('Path', 'Путь'), sign: '∿', make: { w: 600, h: 600, points: [], closed: true, color: '#ffffff', stroke: 6, dash: 0 } },
    music: { name: T('Music', 'Музыка'), sign: '♪', pick: 'audio/ogg,audio/mpeg,audio/wav,.ogg,.mp3,.wav', make: { files: [], volume: 50, order: 'round', overlap: 3, duck: false } },
    adjust: { name: T('Effects layer', 'Слой эффектов'), sign: '✧', make: { only: false } },
    lamp: { name: T('Lamp', 'Лампа'), sign: '☼', make: { w: 900, h: 900, kind: 'point', color: '#ffd9a0', power: 120, high: 160, spread: 60, halo: 20, toMouse: false, blend: 'lighter' } },
};
// What is heard has no place, no size and no look; of what all layers have it takes this.
const HEARD = ['visible', 'dayOn', 'dayFrom', 'dayTo', 'daySoft'];
const commonOf = type => type === 'music' ? Object.fromEntries(HEARD.map(n => [n, COMMON[n]])) : COMMON;
const hasPlace = l => l.type !== 'music';
const ORDERS = [['round', T('Over again', 'По кругу')], ['mixed', T('Mixed', 'Вперемешку')], ['once', T('Once', 'Один раз')]];
// What a model from a file starts with: as its maker painted it, facing the viewer.
const FROM_FILE = { material: 'file', color: '#ffffff', rotX: 0, rotY: 0, spinY: 0 };
const FULL = ['image', 'video', 'particles', 'adjust']; // as large as the wallpaper at first

// ── Paths ── Ready-made ones: name, size, closed, points. The circle begins at the bottom, so that the middle of a text on it is at the top.
const knot = (x, y, ix = 0, iy = 0, ox = -ix || 0, oy = -iy || 0) => ({ x, y, ix, iy, ox, oy }), ROUND = 0.27614;
const WAYS = [['circle', T('Circle', 'Круг'), 600, 600, true, [knot(0, 0.5, ROUND, 0), knot(-0.5, 0, 0, ROUND), knot(0, -0.5, -ROUND, 0), knot(0.5, 0, 0, -ROUND)]],
    ['box', T('Rectangle', 'Прямоугольник'), 900, 500, true, [knot(-0.5, -0.5), knot(0.5, -0.5), knot(0.5, 0.5), knot(-0.5, 0.5)]],
    ['line', T('Line', 'Линия'), 1000, 4, false, [knot(-0.5, 0), knot(0.5, 0)]],
    ['wave', T('Wave', 'Волна'), 1200, 240, false, [knot(-0.5, 0.5, -0.16, 0), knot(-0.1667, -0.5, -0.16, 0), knot(0.1667, 0.5, -0.16, 0), knot(0.5, -0.5, -0.16, 0)]]];
TYPES.path.make.points = WAYS[0][5];
// Layers point at each other; what is gone, or is something else now, is forgotten.
function tidyWays(design) {
    const kind = Object.fromEntries(design.layers.map(l => [l.id, l.type === 'particles' && l.kind === 'own' ? 'own' : l.type]));
    for (const l of design.layers) {
        for (const [key, all] of [['way', ALONG], ['curve', CURVE]]) if (l[key] != null && (kind[l[key]] !== 'path' || l[key] === l.id)) for (const n in all) delete l[n];
        if (l.way == null && l.keys) delete l.keys.way; if (l.curve == null && l.keys) delete l.keys.curve; if (l.keys && !Object.keys(l.keys).length) delete l.keys;
        if (l.fromPath != null && kind[l.fromPath] !== 'path') { delete l.fromPath; if (l.from === 'path') l.from = 'all'; }
        if (l.onDeath != null && (kind[l.onDeath] !== 'own' || l.onDeath === l.id)) delete l.onDeath;
    }
}
// What the ready-made particles are like as one's own.
const READY = { snow: { dir: 180, spread: 40, life: 9, flow: 25, swirl: 30, grain: 45 }, rain: { dir: 184, spread: 1, life: 1, flow: 200, grain: 12, trail: 70, vary: 30 }, stars: { spread: 0, life: 5, flow: 0, grain: 15 },
    fireflies: { spread: 360, life: 6, flow: 6, swirl: 90, grain: 35 }, dust: { dir: 60, spread: 60, life: 12, flow: 6, grain: 20 }, bubbles: { dir: 0, spread: 20, life: 10, flow: 25, swirl: 14, grain: 110 } };

// ── Effects ── What effects.js knows, with words. The kinds stand in the order of the list one picks from.
const FX = [
    [T('Movement', 'Движение'), [['scroll', T('Scroll', 'Прокрутка')], ['shake', T('Shake', 'Тряска')], ['spin', T('Spin', 'Вращение')], ['pulse', T('Pulse', 'Пульс')], ['ripple', T('Water ripple', 'Рябь на воде')], ['waves', T('Waves', 'Волны')], ['sway', T('Leaves in the wind', 'Листва на ветру')], ['drops', T('Rain on glass', 'Дождь на стекле')], ['drift', T('Drifting clouds', 'Плывущие облака')], ['twirl', T('Twirl', 'Закручивание')]]],
    [T('With the mouse', 'С мышью'), [['cursor', T('Waves from the mouse', 'Волны от курсора')], ['depth', T('Depth', 'Глубина')]]],
    [T('Colour', 'Цвет'), [['tint', T('Tint', 'Оттенить')], ['chroma', T('Split colours', 'Сдвиг цветов')], ['grain', T('Film grain', 'Зерно')], ['vhs', T('Old video tape', 'Видеокассета')], ['key', T('Remove a colour', 'Убрать цвет')], ['blend', T('Mix in a picture', 'Примешать картинку')]]],
    [T('Light', 'Свет'), [['light', T('Lit by lamps', 'Освещение лампами')], ['bloom', T('Bloom', 'Сияние')], ['rays', T('Rays of light', 'Лучи света')], ['shine', T('Shine', 'Блик')], ['edges', T('Glowing edges', 'Контуры')], ['reflection', T('Reflection', 'Отражение')]]],
    [T('Form', 'Форма'), [['radial', T('Blur from the middle', 'Размытие от центра')], ['smear', T('Blur along a line', 'Размытие вдоль линии')], ['fisheye', T('Fisheye', 'Рыбий глаз')], ['perspective', T('Perspective', 'Перспектива')], ['bone', T('Bone of a puppet', 'Кость марионетки')]]],
    [T('My own', 'Свой'), [['shader', T('Shader of my own', 'Свой шейдер')]]],
];
const FX_NAMES = Object.fromEntries(FX.flatMap(g => g[1]));
const FX_FIELDS = { x: T('Across', 'По горизонтали'), y: T('Down', 'По вертикали'), amount: T('How much', 'Сила'), speed: T('Speed', 'Скорость'), size: T('Size', 'Размер'), dir: T('Direction', 'Направление'), cx: T('Middle, across %', 'Центр по гориз., %'), cy: T('Middle, down %', 'Центр по верт., %'), color: T('Colour', 'Цвет'),
    tiltX: T('Tilt (X)', 'Наклон (X)'), tiltY: T('Turn (Y)', 'Поворот (Y)'), at: T('Water line, %', 'Линия воды, %'), wave: T('Waves', 'Волны'), wait: T('Pause, s', 'Пауза, с'), long: T('Length, %', 'Длина, %'), from: T('Bright from, %', 'Яркость от, %'), near: T('Like it, %', 'Похожесть, %'), soft: T('Soft edge', 'Мягкий край'),
    keep: T('Keep picture, %', 'Сама картинка, %'), how: T('How', 'Как'), ambient: T('From around, %', 'Вокруг, %'), relief: T('Relief, %', 'Рельеф, %'), gloss: T('Gloss, %', 'Глянец, %'),
    lens: T('Lens of a drop', 'Преломление'), edges: T('Edges of near things', 'Края ближних предметов'), mist: T('Mist on the glass', 'Туман на стекле'),
    value1: T('Value 1', 'Значение 1'), value2: T('Value 2', 'Значение 2'), value3: T('Value 3', 'Значение 3'), value4: T('Value 4', 'Значение 4'), color2: T('Second colour', 'Второй цвет'),
    jx: T('Joint, across %', 'Сустав по гориз., %'), jy: T('Joint, down %', 'Сустав по верт., %'), tx: T('Tip, across %', 'Конец по гориз., %'), ty: T('Tip, down %', 'Конец по верт., %'), reach: T('Width of the part', 'Ширина части'), angle: T('Turn', 'Поворот'), swing: T('Swings by', 'Качается на'), phase: T('Starts at', 'Начало с') };
const HOWS = { normal: T('Normal', 'Обычное'), multiply: T('Multiply', 'Умножение'), screen: T('Screen', 'Экран'), add: T('Add light', 'Свечение'), soft: T('Soft', 'Мягкие'), solid: T('Solid', 'Чёткие') };
const LAMPS = [['point', T('Bulb', 'Лампочка')], ['spot', T('Spotlight', 'Прожектор')], ['sun', T('Sun', 'Солнце')]];
// Every value of the effects of a layer that is a number or a colour: its name for code and settings, and in words.
const fxValues = (l, colour) => (l.effects || []).filter(e => WallKilnEffects.has(e.kind)).flatMap(e => Object.entries(WallKilnEffects.KINDS[e.kind].of).filter(([, s]) => colour ? typeof s === 'string' : typeof s[0] === 'number').map(([n]) => ['fx ' + e.id + ' ' + n, FX_NAMES[e.kind] + ': ' + FX_FIELDS[n]]));
const makeEffect = (l, kind) => { let n = 1; while ((l.effects || []).some(e => e.id === 'e' + n)) n++; return { id: 'e' + n, kind, on: true, ...WallKilnEffects.first(kind) }; };

const ANIMS = [['none', T('None', 'Нет')], ['float', T('Float', 'Парит')], ['sway', T('Sway', 'Плывёт')], ['swing', T('Swing', 'Качается')], ['pulse', T('Pulse', 'Пульсирует')],
    ['zoom', T('Slow zoom', 'Медленный наезд')], ['spin', T('Spin', 'Вращается')], ['blink', T('Blink', 'Мерцает')]];
const BLENDS = [['source-over', T('Normal', 'Обычное')], ['screen', T('Screen', 'Экран')], ['lighter', T('Add light', 'Свечение')], ['multiply', T('Multiply', 'Умножение')],
    ['overlay', T('Overlay', 'Перекрытие')], ['soft-light', T('Soft light', 'Мягкий свет')]];
const WARPS = [['none', T('None', 'Нет')], ['water', T('Water', 'Вода')], ['shake', T('Hot air', 'Горячий воздух')], ['wind', T('Wind', 'Ветер')]];
const CLIPS = [['none', T('None', 'Нет')], ['ellipse', T('Ellipse', 'Эллипс')], ['round', T('Round corners', 'Скруглённая')], ['triangle', T('Triangle', 'Треугольник')], ['diamond', T('Diamond', 'Ромб')],
    ['hexagon', T('Hexagon', 'Шестиугольник')], ['star', T('Star', 'Звезда')], ['heart', T('Heart', 'Сердце')], ['picture', T('Picture…', 'Картинка…')]];
const HOVERS = [['none', T('Nothing', 'Ничего')], ['grow', T('Grows', 'Растёт')], ['light', T('Lights up', 'Светлеет')], ['shake', T('Shakes', 'Дрожит')], ['show', T('Appears', 'Появляется')], ['hide', T('Disappears', 'Исчезает')]];
const CLICKS = [['none', T('Nothing', 'Ничего')], ['bounce', T('Bounces', 'Подпрыгивает')], ['spin', T('Turns around', 'Делает оборот')], ['toggle', T('Shows or hides', 'Показывает или скрывает')]];
const FROMS = [['all', T('Everywhere', 'Везде')], ['middle', T('The middle', 'Середина')], ['top', T('Top edge', 'Верхний край')], ['bottom', T('Bottom edge', 'Нижний край')], ['left', T('Left edge', 'Левый край')], ['right', T('Right edge', 'Правый край')], ['ring', T('A ring', 'Кольцо')], ['path', T('Path', 'Путь')], ['picture', T('Parts of a picture', 'Места картинки')]];
const FLOORS = [['none', T('Falls through', 'Пролетают')], ['stop', T('Lie there', 'Ложатся')], ['bounce', T('Bounce', 'Отскакивают')]];
const CELLS = [['life', T('One after another', 'По очереди')], ['any', T('One at random', 'Случайный')]];
const TINTS = [[1, T('One colour', 'Один цвет')], [2, T('Two colours', 'Два цвета')], [3, T('Three colours', 'Три цвета')]];
const FONTS = ['Segoe UI', 'Bahnschrift', 'Arial', 'Georgia', 'Times New Roman', 'Trebuchet MS', 'Verdana', 'Impact', 'Consolas', 'Segoe Script', 'Comic Sans MS'].map(f => [f, f]);
// Dates go day, month, year unless another order is picked; Pattern takes any.
const FORMATS = [['HH:mm', '23:59'], ['HH:mm:ss', '23:59:59'], ['h:mm A', '11:59 PM'], ['dddd', 'Thursday'],
    ['D MMMM YYYY', '31 December 2026'], ['dddd, D MMMM YYYY', 'Thursday, 31 December 2026'], ['D MMMM', '31 December'],
    ['DD.MM.YYYY', '31.12.2026'], ['DD/MM/YYYY', '31/12/2026'], ['MMMM D, YYYY', 'December 31, 2026'], ['YYYY-MM-DD', '2026-12-31']];
const FORMS = [['knot', T('Knot', 'Узел')], ['ring', T('Ring', 'Кольцо')], ['ball', T('Ball', 'Шар')], ['cube', T('Cube', 'Куб')]];
const MATERIALS = [['file', T('From the file', 'Из файла')], ['own', T('My own', 'Свои')]];
const EASES = [['linear', T('Even', 'Ровно')], ['in', T('Slow start', 'Плавное начало')], ['out', T('Slow end', 'Плавный конец')], ['in-out', T('Slow start and end', 'Плавно с обеих сторон')], ['step', T('Jump at the end', 'Скачком в конце')]];
const LOOPS = [['loop', T('Over again', 'По кругу')], ['mirror', T('There and back', 'Туда и обратно')], ['once', T('Once', 'Один раз')], ['day', T('Over the day', 'За сутки')]];
const ANCHORS = [['none', T('None', 'Нет')], ['left', T('Left', 'Слева')], ['right', T('Right', 'Справа')], ['top', T('Top', 'Сверху')], ['bottom', T('Bottom', 'Снизу')], ['top-left', T('Top left', 'Сверху слева')], ['top-right', T('Top right', 'Сверху справа')], ['bottom-left', T('Bottom left', 'Снизу слева')], ['bottom-right', T('Bottom right', 'Снизу справа')]];

// What code keeps needs a name that no other wallpaper has.
function named(design) { if (!design.uid && WallKilnScripts.stores(design)) design.uid = Array.from({ length: 4 }, () => Math.random().toString(36).slice(2, 7)).join(''); }
// The parts of a layer that can have keyframes, with the values each holds.
function tracks(l) {
    if (l.type === 'music') return [['volume', T('Volume', 'Громкость'), ['volume']]];
    const t = [['place', T('Place', 'Положение'), ['x', 'y']], ['size', T('Size', 'Размер'), l.size != null ? ['size'] : ['w', 'h']],
        ['rot', T('Turn', 'Поворот'), ['rot']], ['opacity', T('Opacity', 'Видимость'), ['opacity']]];
    if (l.type === 'model') t.push(['tilt', T('Turn in depth', 'Поворот 3D'), ['rotX', 'rotY']], ['depth', T('Nearer, farther', 'Ближе, дальше'), ['z']]);
    if (l.color != null) t.push(['color', T('Colour', 'Цвет'), ['color']]);
    return [...t, ...moreTracks(l)];
}
// Those that are not shown until they are asked for.
function moreTracks(l) {
    if (l.type === 'music') return [];
    const t = [['blur', T('Blur', 'Размытие'), ['blur']], ['glow', T('Glow, shadow', 'Свечение, тень'), ['glow']], ['tone', T('Colours', 'Цвета'), ['bright', 'contrast', 'saturate', 'hue']], ['warp', T('Bending', 'Искажение'), ['warpAmount']]];
    if (l.radius != null) t.push(['radius', T('Round corners', 'Скругление'), ['radius']]);
    if (l.type === 'particles') t.push(['count', T('How many', 'Количество'), ['count']]);
    for (const e of l.effects || []) if (WallKilnEffects.has(e.kind)) t.push(['fx ' + e.id, FX_NAMES[e.kind], Object.entries(WallKilnEffects.KINDS[e.kind].of).filter(([, s]) => typeof s === 'string' || typeof s[0] === 'number').map(([n]) => n)]);
    if (l.way) t.push(['way', T('On the path', 'На пути'), ['wayAt']]);
    if (l.curve) t.push(['curve', T('Text on the path', 'Текст на пути'), ['curveAt']]);
    if (l.type === 'video') t.push(['volume', T('Volume', 'Громкость'), ['volume']]);
    return t;
}

// An earlier WallKiln says that it cannot open what it does not know: keyframes
// and groups came with 0.4.0, effects and reactions with 0.8.0, code with 0.9.0,
// sheets of frames, sharp pixels, mirroring, the order by height, the button going down
// and up and sounds played by code with 0.10.1, 3D models with 0.11.0, settings of one's own (8) and lists of effects (9) with 0.14.0,
// paths and more about particles (10) with 0.14.0, SVG pictures (11) with 0.15.0,
// music, code that sets how loud a layer is and bones of puppets (12) with 0.16.0,
// layers drawn by code, shaders of one's own and the keyboard (13) with 0.22.0,
// a page under the layers (14) with 0.27.0, rain on glass and drifting clouds (15) with 0.28.0.
const NAMES_OF = l => [...(l.files || []), l.asset, l.clipAsset, l.mask, l.fromAsset, ...(l.effects || []).flatMap(e => [e.asset, e.mask])];
function formatOf(design) {
    const all = design.layers, looks = WallKilnPlayer.prototype, effects = l => looks.special(l) || WallKilnPlayer.tones(l) !== '';
    const acts = l => l.kind === 'own' || l.pull || l.dayOn || [l.hover, l.click].some(v => v && v !== 'none');
    const sheets = l => l.pixel || l.flip || l.sortY || l.cols > 1 || l.rows > 1;
    const scripts = WallKilnScripts.of(design);
    const pressesOrSounds = s => /\b(cursorDown|cursorUp|playSound)\b/.test(s.code);
    const eighth = l => Object.keys(PLAIN).some(n => l[n] != null && l[n] !== PLAIN[n]) || Object.entries(l.keys || {}).some(([t, keys]) => moreTracks(l).some(m => m[0] === t) || keys.some(key => key.e === 'step'));
    if (all.some(l => (l.effects || []).some(e => e.kind === 'drops' || e.kind === 'drift'))) return 15;
    if (design.page) return 14;
    if (all.some(l => l.type === 'canvas' || (l.effects || []).some(e => e.kind === 'shader')) || WallKilnScripts.keyed(design)) return 13;
    if (all.some(l => l.type === 'music') || scripts.some(s => /\.\s*volume\b/.test(s.code)) || all.some(l => (l.effects || []).some(e => e.kind === 'bone'))) return 12;
    if (all.some(l => NAMES_OF(l).some(n => /\.svg$/i.test(n || '')))) return 11;
    if (all.some(l => l.type === 'path' || l.way || l.curve || (l.type === 'particles' && l.kind === 'own' && (['ring', 'path', 'picture'].includes(l.from) || l.cols > 1 || l.rows > 1 || OWN_NEW.some(n => l[n] != null && l[n] !== OWN[n]))))) return 10;
    if (all.some(l => (l.effects || []).length || l.type === 'adjust' || l.type === 'lamp')) return 9;
    if (/\b(settingsChanged|mediaChanged|copyLayer|removeLayer|storage\s*\.|settings\s*\.|engine\s*\.\s*media)\b/.test(scripts.map(s => s.code).join('\n')) || WallKilnPlayer.usesMedia(design)) return 8;
    if ((design.settings || []).length || (design.loop && design.loop !== 'loop') || all.some(eighth)) return 8;
    if (all.some(l => l.type === 'model')) return 7;
    if ((design.sounds || []).length || all.some(sheets) || scripts.some(s => /\.\s*(row|frame|fps|flip)\s*=[^=]/.test(s.code) || pressesOrSounds(s))) return 6;
    return scripts.length ? 5 : all.some(acts) ? 4 : all.some(effects) ? 3 : design.groups || all.some(l => l.keys) ? 2 : 1;
}
// ── Settings the maker of a wallpaper gives other people ──
const SETTINGS = [['slider', T('Slider', 'Ползунок')], ['check', T('Switch', 'Галочка')], ['choice', T('List', 'Список')], ['color', T('Colour', 'Цвет')], ['text', T('Text', 'Текст')], ['title', T('Heading', 'Заголовок')]];
// The values of a layer a setting may give, by what the setting holds.
const BOUND = {
    slider: [['x', T('Across', 'По горизонтали')], ['y', T('Down', 'По вертикали')], ['w', T('Width', 'Ширина')], ['h', T('Height', 'Высота')], ['size', T('Size', 'Размер')], ['rot', T('Turn', 'Поворот')], ['opacity', T('Opacity, %', 'Видимость, %')],
        ['speed', T('Speed', 'Скорость')], ['amount', T('How much', 'Сила')], ['parallax', T('Follow mouse', 'За мышью')], ['bass', T('Beat with bass', 'В такт басам')], ['bright', T('Brightness, %', 'Яркость, %')], ['contrast', T('Contrast, %', 'Контраст, %')],
        ['saturate', T('Saturation, %', 'Насыщенность, %')], ['hue', T('Hue', 'Оттенок')], ['blur', T('Blur', 'Размытие')], ['glow', T('Glow, shadow', 'Свечение, тень')], ['warpAmount', T('Bending', 'Искажение')], ['radius', T('Round corners', 'Скругление')],
        ['count', T('How many', 'Количество')], ['grain', T('Size of particles', 'Размер частиц')], ['flow', T('Speed of particles', 'Скорость частиц')], ['pull', T('To the mouse', 'К курсору')], ['gain', T('Height, %', 'Высота, %')], ['volume', T('Volume', 'Громкость')], ['rate', T('Speed, %', 'Скорость, %')]],
    check: [['visible', T('Seen', 'Виден')], ['flip', T('Mirror', 'Отразить')]],
    color: [['color', T('Colour', 'Цвет')], ['color2', T('Second colour', 'Второй цвет')], ['glowColor', T('Glow, shadow', 'Свечение, тень')], ['strokeColor', T('Outline colour', 'Цвет обводки')], ['lightColor', T('Lighting', 'Свет')]],
    text: [['text', T('Text', 'Текст')], ['format', T('Pattern', 'Шаблон')]],
};
BOUND.choice = BOUND.text; BOUND.title = [];
// The same with the values of the effects of a layer.
const canBind = (l, kind) => [...BOUND[kind], ...(kind === 'slider' || kind === 'color' ? fxValues(l, kind === 'color') : [])];
// Of those only what a layer has; `flip` and `visible` are left out while they are as usual.
const boundOf = (l, kind) => canBind(l, kind).filter(([k]) => hasPlace(l) || k === 'visible' || k === 'volume').filter(([k]) => k === 'visible' || k.startsWith('fx ') || (k === 'flip' ? l.type === 'image' : k in COMMON || k === 'rot' || k in l) && !(k === 'size' && l.size == null));
// Settings that are gone take what hung on them with them.
function tidySettings(design) {
    const all = design.settings || [], kind = id => (all.find(s => s.id === id) || {}).kind;
    for (const s of all) if (s.when && kind(s.when) !== 'check') delete s.when;
    for (const l of design.layers) {
        for (const k of Object.keys(l.bind || {})) if (!kind(l.bind[k]) || !canBind(l, kind(l.bind[k])).some(([n]) => n === k)) delete l.bind[k];
        if (l.bind && !Object.keys(l.bind).length) delete l.bind;
        const of = l.showWhen && all.find(s => s.id === l.showWhen.setting && s.kind === 'choice');
        if (l.showWhen && !(of && of.options.some(o => o.value === l.showWhen.is))) delete l.showWhen;
    }
    if (!all.length) delete design.settings;
}
// The settings other people get: the design's own, then those of layers marked "In settings".
function settingsOf(design) {
    const p = {}; let order = 1;
    const rgb = c => [1, 3, 5].map(i => +(parseInt(c.slice(i, i + 2), 16) / 255).toFixed(4)).join(' ');
    for (const s of design.settings || []) {
        const o = p[s.id] = { order: order++, text: s.label, type: { slider: 'slider', check: 'bool', choice: 'combo', color: 'color', text: 'textinput', title: 'text' }[s.kind], value: s.kind === 'color' ? rgb(s.value) : s.value };
        if (s.kind === 'title') delete o.value;
        if (s.kind === 'slider') Object.assign(o, { min: s.min, max: s.max, step: s.step || 1 }, (s.step || 1) % 1 ? { fraction: true, precision: 2 } : {});
        if (s.kind === 'choice') o.options = s.options.map(x => ({ label: x.label, value: x.value }));
        if (s.when) o.condition = s.when + '.value';
    }
    for (const l of design.layers) {
        if (!l.expose) continue;
        const name = l.type === 'text' ? l.text.split('\n')[0].slice(0, 40) || l.name : l.name, condition = l.id + '_visible.value';
        p[l.id + '_visible'] = { order: order++, text: name, type: 'bool', value: l.visible !== false };
        if (l.type === 'music') p[l.id + '_volume'] = { order: order++, text: T('Volume', 'Громкость'), type: 'slider', min: 0, max: 100, step: 1, value: l.volume, condition };
        if (l.type === 'text') p[l.id + '_text'] = { order: order++, text: T('Text', 'Текст'), type: 'textinput', value: l.text, condition };
        // A colour from the settings would take the place of the keyframes.
        if (/^#[0-9a-f]{6}$/i.test(l.color || '') && !((l.keys || {}).color || []).length) p[l.id + '_color'] = { order: order++, text: T('Colour', 'Цвет'), type: 'color', value: rgb(l.color), condition };
    }
    return p;
}

const blank = (layers, more) => ({ format: 1, width: 1920, height: 1080, background: '#101426', fps: 30, layers, ...more });
const layer = (id, type, more) => ({ id, type, name: TYPES[type].name, x: 960, y: 540, ...(FULL.includes(type) ? { w: 1920, h: 1080 } : {}), ...COMMON, ...TYPES[type].make, ...more });
const sky = (a, b, angle) => layer('l1', 'shape', { name: T('Sky', 'Небо'), w: 1920, h: 1080, radius: 0, color: a, color2: b, gradient: 'linear', angle: angle || 180, locked: true });
const fade = (...points) => ({ opacity: points.map(([t, opacity, e]) => ({ t, opacity, e: e || 'linear' })) });

// The code of the sample with eyes.
const PUPIL = `const home = { x: thisLayer.x, y: thisLayer.y };

function update() {
    // ${T('Towards the mouse, but not out of the eye.', 'К курсору, но не за край глаза.')}
    const mouse = input.cursorWorldPosition;
    const dx = mouse.x - home.x, dy = mouse.y - home.y, far = Math.hypot(dx, dy) || 1;
    const go = Math.min(95, far / 4), part = Math.min(1, engine.frametime * 8);
    thisLayer.x += (home.x + dx / far * go - thisLayer.x) * part;
    thisLayer.y += (home.y + dy / far * go - thisLayer.y) * part;
}
`;
const EYE = `// ${T('Blinks now and then, and when it is clicked.', 'Моргает иногда и по щелчку.')}
const open = thisLayer.h;
let next = 2 + Math.random() * 4, shut = -1;

function update() {
    const now = engine.runtime;
    if (now > next) { shut = now; next = now + 2 + Math.random() * 5; }
    const x = (now - shut) / 0.25;
    thisLayer.h = shut >= 0 && x < 1 ? open * Math.max(0.05, Math.abs(1 - 2 * x)) : open;
}
function cursorClick() {
    shut = engine.runtime;
    shared.clicks = (shared.clicks || 0) + 1;
}
`;
const GREET = `function update() {
    if (shared.clicks) thisLayer.text = '${T('Ouch! Clicks: ', 'Ой! Щелчков: ')}' + shared.clicks;
}
`;

const TEMPLATES = [
    [T('Empty', 'Пустые'), () => blank([])],
    [T('Evening clock', 'Вечерние часы'), () => blank([
        sky('#28315c', '#e2825a'),
        layer('l2', 'shape', { name: T('Sun', 'Солнце'), shape: 'ellipse', x: 960, y: 800, w: 460, h: 460, color: '#ffd9a0', color2: '#ff9a5c', gradient: 'linear', glow: 90, glowColor: '#ffb070' }),
        layer('l3', 'shape', { name: T('Ground', 'Земля'), x: 960, y: 990, w: 1920, h: 360, radius: 0, color: '#2a2140', color2: '#171226', gradient: 'linear' }),
        layer('l4', 'particles', { kind: 'fireflies', count: 45, y: 800, h: 560, color: '#ffe0a0' }),
        layer('l5', 'clock', { y: 330, size: 250, weight: 300, expose: true }),
        layer('l6', 'clock', { name: T('Date', 'Дата'), y: 510, size: 54, format: 'dddd, D MMMM YYYY' }),
    ])],
    [T('Snowy night', 'Снежная ночь'), () => blank([
        sky('#0b1230', '#3c5a8c'),
        layer('l2', 'particles', { name: T('Stars', 'Звёзды'), kind: 'stars', count: 220, y: 300, h: 600 }),
        layer('l3', 'shape', { name: T('Moon', 'Луна'), shape: 'ellipse', x: 1480, y: 240, w: 190, h: 190, color: '#f4f1de', glow: 80, glowColor: '#bcd0ff' }),
        layer('l4', 'shape', { name: T('Hill', 'Холм'), shape: 'ellipse', x: 500, y: 1180, w: 2100, h: 620, color: '#c3d4ee', color2: '#7e9ac6', gradient: 'linear' }),
        layer('l5', 'shape', { name: T('Hill', 'Холм'), shape: 'ellipse', x: 1600, y: 1210, w: 1900, h: 560, color: '#e8f0fc', color2: '#9db5da', gradient: 'linear' }),
        layer('l6', 'particles', { count: 260 }),
    ])],
    [T('Day and night', 'День и ночь'), () => blank([
        sky('#4d8fd1', '#f2d6b0'),
        layer('l2', 'shape', { name: T('Night', 'Ночь'), w: 1920, h: 1080, radius: 0, color: '#070b1f', color2: '#25305e', gradient: 'linear', locked: true,
            keys: fade([0, 0], [12, 0, 'in-out'], [18, 100], [32, 100, 'in-out'], [38, 0]) }),
        layer('l3', 'particles', { name: T('Stars', 'Звёзды'), kind: 'stars', count: 220, y: 320, h: 640,
            keys: fade([0, 0], [15, 0, 'in-out'], [20, 100], [30, 100, 'in-out'], [35, 0]) }),
        layer('l4', 'shape', { name: T('Sun', 'Солнце'), shape: 'ellipse', x: 960, y: 260, w: 240, h: 240, color: '#fff3c4', glow: 100, glowColor: '#ffd27a',
            keys: {
                place: [{ t: 0, x: 960, y: 260, e: 'in' }, { t: 17, x: 1700, y: 1250, e: 'linear' }, { t: 33, x: 220, y: 1250, e: 'out' }, { t: 50, x: 960, y: 260, e: 'linear' }],
                color: [{ t: 0, color: '#fff3c4', e: 'in' }, { t: 16, color: '#ff8a4c', e: 'linear' }, { t: 34, color: '#ff8a4c', e: 'out' }, { t: 50, color: '#fff3c4', e: 'linear' }],
            } }),
        layer('l5', 'shape', { name: T('Hill', 'Холм'), shape: 'ellipse', x: 960, y: 1230, w: 2700, h: 640, color: '#2f4a3a', color2: '#16251f', gradient: 'linear', locked: true }),
        layer('l6', 'clock', { y: 560, size: 210, weight: 300, expose: true }),
    ], { format: 2, length: 50 })],
    [T('Moon over a lake', 'Луна над озером'), () => blank([
        sky('#0c1636', '#51609a'),
        layer('l2', 'particles', { name: T('Stars', 'Звёзды'), kind: 'stars', count: 200, y: 280, h: 560 }),
        layer('l3', 'shape', { name: T('Moon', 'Луна'), shape: 'ellipse', x: 1180, y: 260, w: 170, h: 170, color: '#fbf3d6', glow: 90, glowColor: '#bcd0ff' }),
        layer('l4', 'shape', { name: T('Hill', 'Холм'), shape: 'ellipse', x: 300, y: 720, w: 1500, h: 420, color: '#1c2748', color2: '#10182f', gradient: 'linear' }),
        layer('l5', 'shape', { name: T('Hill', 'Холм'), shape: 'ellipse', x: 1650, y: 740, w: 1400, h: 360, color: '#172142', color2: '#0d142a', gradient: 'linear' }),
        layer('l6', 'shape', { name: T('Lake', 'Озеро'), y: 875, w: 1920, h: 410, radius: 0, color: '#3d4c84', color2: '#0b1430', gradient: 'linear' }),
        layer('l7', 'shape', { name: T('Moon in the water', 'Луна в воде'), shape: 'ellipse', x: 1180, y: 850, w: 150, h: 300, color: '#ffe6a0', opacity: 80, blur: 5, warp: 'water', warpAmount: 34, warpSize: 110, warpSpeed: 45 }),
        layer('l8', 'clock', { x: 560, y: 330, size: 200, weight: 300, expose: true }),
    ], { format: 3 })],
    [T('Music', 'Музыка'), () => blank([
        sky('#120c24', '#3a1c4e', 135),
        layer('l2', 'particles', { kind: 'dust', count: 120, color: '#d7b6ff' }),
        layer('l3', 'sound', { kind: 'ring', w: 900, h: 900, count: 120, color: '#ff8a5c', glow: 24, glowColor: '#ff5c8a', expose: true }),
        layer('l4', 'clock', { size: 150, weight: 300, bass: 40 }),
    ])],
    [T('Rain and text', 'Дождь и текст'), () => blank([
        sky('#1f2a36', '#4b6070'),
        layer('l2', 'particles', { kind: 'rain', count: 320, color: '#bcd4e6' }),
        layer('l3', 'text', { text: T('Slow down', 'Не спеши'), size: 170, weight: 300, spacing: 12, anim: 'float', amount: 25, expose: true }),
    ])],
    [T('Living eyes (code)', 'Живые глаза (код)'), () => blank([
        sky('#15324a', '#3f7a6b'),
        ...[[700, 'l2', 'l3'], [1220, 'l4', 'l5']].flatMap(([x, white, black]) => [
            layer(white, 'shape', { name: T('Eye', 'Глаз'), shape: 'ellipse', x, y: 480, w: 380, h: 380, color: '#f7f4ea', color2: '#cfd9d6', gradient: 'radial', code: EYE }),
            layer(black, 'shape', { name: T('Pupil', 'Зрачок'), shape: 'ellipse', x, y: 480, w: 150, h: 150, color: '#16222b', code: PUPIL })]),
        layer('l6', 'text', { text: T('Click an eye', 'Щёлкните по глазу'), y: 860, size: 70, weight: 300, code: GREET }),
    ], { format: 5 })],
    [T('Metal in space (3D)', 'Металл в космосе (3D)'), () => blank([
        sky('#0b1026', '#2b1f4a', 160),
        layer('l2', 'particles', { name: T('Stars', 'Звёзды'), kind: 'stars', count: 220 }),
        layer('l3', 'model', { name: T('Ring', 'Кольцо'), form: 'ring', w: 980, h: 980, z: -200, rotX: 68, rotY: 0, spinY: 0, spinX: 6, color: '#6f86d6', metal: 90, rough: 25, rim: 60, parallax: 12 }),
        layer('l4', 'model', { name: T('Knot', 'Узел'), w: 560, h: 560, spinY: 24, color: '#ffb46a', metal: 85, rough: 22, rim: 40, rimColor: '#ff8a5c', parallax: 30, expose: true }),
    ], { format: 7 })],
    [T('From my file…', 'Из моего файла…'), null],
];
