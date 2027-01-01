# Код в обоях

[English](scripting.md) · **Русский**

С версии 0.9.0 обои из [редактора](editor.ru.md) могут иметь свой JavaScript. Код может быть у каждого слоя и у обоев целиком. Он нужен для того, на что в редакторе нет кнопки: глаз следит за
мышью, счётчик считает клики, цвет меняется под музыку.

Если вы писали скрипты для Wallpaper Engine, многие имена будут знакомы. [Отличия](#после-wallpaper-engine) перечислены внизу.

## Первый скрипт

1. Нажмите в WallKiln **Создать** и начните с любого образца.
2. Выберите слой. Справа в разделе **Код** нажмите **Написать код…**.
3. Введите:

   ```js
   function update() {
       thisLayer.rot += 30 * engine.frametime;
   }
   ```

4. Нажмите **Попробовать**. Слой поворачивается на 30 градусов в секунду.

Кликните ☝ над временной шкалой, чтобы закончить пробу. Слой вернётся туда, где стоял в проекте: код никогда не меняет сам проект. На рабочем столе код работает всё время.

![Окно для кода](images/code.jpg)

В образце **Живые глаза (код)** три коротких скрипта, их удобно разбирать. Ещё шесть есть в окне кода под **Вставить пример…**.

## События

Напишите функцию с одним из этих имён, и WallKiln её вызовет. Ни одна не обязательна.

| Функция | Когда вызывается |
| --- | --- |
| `init()` | Один раз, перед первым кадром |
| `update(seconds)` | Перед каждым кадром, 30 или 60 раз в секунду. `seconds` это время с прошлого |
| `cursorClick(p)` | По этому слою кликнули левой кнопкой |
| `cursorDown(p)` | Левая кнопка нажата на этом слое |
| `cursorUp(p)` | Кнопка отпущена, где бы ни была мышь. Приходит слою, который получил `cursorDown` |
| `cursorEnter(p)` | Мышь пришла на этот слой |
| `cursorLeave(p)` | Мышь ушла с этого слоя |
| `cursorMove(p)` | Мышь сдвинулась, в любом месте экрана |
| `settingsChanged()` | Кто-то изменил настройку обоев |
| `mediaChanged()` | Другая песня, или музыка началась или остановилась |
| `keyDown(k)`, `keyUp(k)` | Клавиша нажата или отпущена, см. [Клавиатура](#клавиатура) |
| `draw(g, width, height)` | Рисует картинку слоя **Рисунок из кода**, см. [Рисование](#рисование) |

`p.x` и `p.y` это место мыши в пикселях проекта.

Код вне этих функций выполняется один раз в начале, до `init`. Там место переменным, которые нужны между вызовами.

Клик получает передний слой под мышью, который что-то делает по клику. У кода всех обоев слоя нет: он получает `cursorClick`, `cursorDown` и `cursorUp` на каждый клик, а `cursorEnter` и
`cursorLeave` не получает.

Для перетаскивания нужны вместе `cursorDown`, `cursorMove` и `cursorUp`, см. примеры.

## Слой

`thisLayer` это слой, которому принадлежит код. Значение можно прочитать или задать:

```js
thisLayer.x = 400;
thisLayer.color = '#ffc24b';
thisLayer.visible = false;
```

| Значения | Что это |
| --- | --- |
| `x`, `y` | Середина слоя в пикселях проекта |
| `w`, `h` | Ширина и высота. У текста и часов вместо них `size` |
| `rot` | Градусы |
| `opacity` | От 0 до 100 |
| `visible` | `true` или `false` |
| `color`, `color2`, `glowColor`, `strokeColor` | Текст вроде `'#ff8800'` |
| `text` | Текст текстового слоя |
| `format` | Образец часов, например `'HH:mm'` |
| `size`, `spacing`, `stroke` | Буквы и контур |
| `radius`, `angle` | Скругление, направление градиента |
| `blur`, `glow` | От 0 до 80, от 0 до 120 |
| `bright`, `contrast`, `saturate` | Проценты, от 0 до 200 |
| `hue` | Градусы |
| `warpAmount`, `warpSize` | Сила и длина волны искажения |
| `count`, `grain`, `flow`, `pull` | Частицы: сколько, размер, скорость, тяга к мыши |
| `slow`, `swirl`, `sizeEnd`, `onBass` | Свои частицы: тормозящий воздух, вихрь, размер в конце, рождение от баса |
| `wayAt`, `waySpeed` | Слой на пути: процент пути, пикселей в секунду |
| `curveAt`, `curveSpeed` | То же для текста по форме пути |
| `dash` | Штрихи пути |
| `volume` | Музыка и видео: громкость в процентах |
| `gain`, `thickness` | Эквалайзер: высота и ширина в процентах |
| `row`, `frame`, `fps` | Лист кадров: какой ряд, какая клетка при `fps` 0, кадров в секунду |
| `flip` | `true` отражает картинку слева направо |
| `z`, `rotX`, `rotY` | 3D-модель: к зрителю в пикселях, наклон и поворот в градусах |
| `metal`, `rough`, `emit` | 3D-модель: материал в процентах |
| `light`, `lightDir`, `lightHigh`, `ambient`, `rim`, `lightColor`, `rimColor` | 3D-модель: свет |
| `act`, `actSpeed` | 3D-модель: какое движение из файла идёт (0: никакое) и его скорость в процентах |

`id`, `name` и `type` можно только читать.

Числа за пределами сдвигаются к ближайшему допустимому. Неверный тип (текст для `x`) или несуществующее имя это ошибка, поэтому опечатка не пройдёт незаметно.

Задайте `null`, и значение снова станет таким, как в проекте:

```js
function cursorEnter() { thisLayer.color = '#ffc24b'; }
function cursorLeave() { thisLayer.color = null; }
```

Значение из кода сильнее ключевых кадров. Готовое движение, параллакс и биение под бас прибавляются сверху. Слой, который человек скрыл в настройках обоев, останется скрытым.

## Другие слои

```js
const moon = thisScene.getLayer('Moon');   // по имени или id, null, если такого нет
thisScene.layers                           // все, задний первым
thisScene.width; thisScene.height;         // размер проекта
```

У того, что возвращает `getLayer`, те же значения, что у `thisLayer`, и код может их менять. Если одно значение задают два скрипта, считается последний.

`thisScene.copyLayer(layer)` делает слой, похожий на `layer`, с его нынешними значениями и возвращает его. Копия рисуется впереди оригинала. `thisScene.removeLayer(copy)` её убирает. Одновременно
у обоев может быть 200 копий. Своего кода у них нет, и удалять можно только копии.

```js
const drops = [];
function cursorClick(p) {
    const drop = thisScene.copyLayer(thisLayer);
    drop.x = p.x; drop.y = p.y;
    drops.push(drop);
}
function update() {
    for (const d of drops) d.y += 400 * engine.frametime;
    while (drops.length && drops[0].y > thisScene.height) thisScene.removeLayer(drops.shift());
}
```

Слой музыки может играть код, его собственный или другого слоя:

```js
const music = thisScene.getLayer('Music');
function cursorClick() { music.next(); }   // следующий файл
music.play();                              // продолжает после stop()
music.play('rain.ogg');                    // этот файл слоя
music.stop();
music.volume = 30;
```

`shared` это пустой объект, который видит код всех слоёв:

```js
// на одном слое
function cursorClick() { shared.clicks = (shared.clicks || 0) + 1; }
// на другом
function update() { thisLayer.text = 'Кликов: ' + (shared.clicks || 0); }
```

## Рисование

С версии 0.22.0 слой может рисовать его код. **Добавить слой** → **Рисунок из кода** даёт слой с маленьким примером. В его коде есть функция `draw`, которую WallKiln вызывает перед каждым кадром:

```js
function draw(g, width, height) {
    g.fillStyle = '#ffc24b';
    g.beginPath();
    g.arc(width / 2, height / 2, 100 + 80 * engine.bass, 0, 7);
    g.fill();
}
```

- `g` это двумерный холст, как на веб-страницах, со всеми его функциями. `0, 0` это левый верхний угол слоя, а `width` и `height` его размер в пикселях проекта. Чёткость у него как у экрана.
- Перед каждым вызовом холст пуст. Чтобы копить картинку, рисуйте на своём `OffscreenCanvas` и переносите через `g.drawImage`.
- `return false` оставляет прошлую картинку. Так экономится работа, если ничего не изменилось.
- Эффекты, цвета, маски, прозрачность и движение слоя действуют на рисунок как на любой другой слой.
- Буквы могут брать шрифты компьютера. Файлы обоев здесь рисовать нельзя.

В редакторе рисунок появляется, когда вы пробуете обои. До этого на его месте пунктирная рамка.

## Клавиатура

С версии 0.22.0:

```js
function keyDown(k) { console.log(k.code, k.key); }   // 'KeyA' 'a'
function update() {
    if (input.isDown('ArrowRight')) thisLayer.x += 300 * engine.frametime;
}
```

`k.code` это место клавиши на клавиатуре, одинаковое в любой раскладке: `KeyA`, `Digit1`, `Space`, `Enter`, `ArrowLeft`, `ShiftLeft`. `k.key` это буква, которую она печатает. Удерживаемая клавиша приходит
один раз.

Обои получают клавиши, только пока клавиатура у самого рабочего стола, поэтому сначала кликните по пустому месту на нём. То, что вы печатаете в окне, в текстовом поле на рабочем столе или вместе с Ctrl, Alt или
клавишей Windows, до них не доходит. Esc, Tab, Delete и F1–F12 остаются рабочему столу.

- В Plasma клавиши, которые получили обои, больше ничего на рабочем столе не делают, поэтому буквы не открывают там поиск. Получают их только обои, в коде которых есть `keyDown`, `keyUp` или
  `input.isDown`.
- На Windows рабочий стол тоже получает эти клавиши: буква ещё и выберет значок, который с неё начинается. `k.key` там всегда латинская буква.

## Свои шейдеры

С версии 0.22.0 эффект **Свой шейдер** меняет картинку слоя через GLSL, который пишете вы. Выберите его в разделе **Эффекты** и напишите одну из двух функций:

```glsl
// Новый цвет точки. Цвета уже умножены на свою прозрачность.
vec4 paint(vec2 uv) {
    vec4 c = at(uv);
    return vec4(mix(c.rgb, c.rgb * color * 2.0, value1 / 100.0), c.a);
}
```

```glsl
// На сколько пикселей от точки смотреть.
vec2 bend(vec2 uv) {
    return vec2(sin(uv.y * 30.0 + time) * value1 / 5.0, 0.0);
}
```

| Имя | Что это |
| --- | --- |
| `uv` | Точка, от 0 до 1, от левого верхнего угла |
| `at(p)` | Картинка в точке |
| `time` | Секунд с запуска обоев |
| `size` | Ширина и высота в пикселях проекта |
| `mouse` | Где мышь, как `uv` |
| `bass` | Играющие низкие частоты, от 0 до 1 |
| `value1` … `value4` | Ползунки эффекта, от 0 до 100 |
| `color`, `color2` | Его цвета |
| `noise(p)`, `hash(p)` | Плавная и резкая случайность, от 0 до 1 |
| `texture2D(other, uv)` | Вторая картинка, если `has > 0.5` |

Это GLSL из WebGL 1. Ползунки и цвета могут иметь ключевые кадры, и код может их задавать: `thisLayer.effect('shader').value1 = 80`. Если шейдер не читается, слой остаётся как есть, а поле под ним
говорит почему. Шейдер, который дважды остановил драйвер видеокарты, выключается.

## Время, мышь и звук

| Имя | Что это |
| --- | --- |
| `engine.runtime` | Секунд с запуска обоев |
| `engine.frametime` | Секунд с прошлого кадра |
| `engine.timeOfDay` | Время суток от 0 до 1, полдень это 0.5 |
| `engine.bass` | Громкость играющих низких частот, от 0 до 1 |
| `engine.audio` | 64 числа от 0 до 1, сначала низкие |
| `input.cursorWorldPosition` | `{ x, y }` мыши в пикселях проекта. Пока мышь не видели, середина |
| `input.cursorSeen` | Видели ли мышь |
| `engine.playSound(file, volume)` | Играет звук из обоев. `volume` от 0 до 100, без него 100 |

Умножайте движение на `engine.frametime`. Тогда скорость одинакова и при 30, и при 60 кадрах в секунду.

WallKiln слушает звук только для обоев, которым он нужен, и узнаёт это по `engine.bass` или `engine.audio` в коде. Пишите эти имена полностью.

Звуки добавляются в разделе **Звуки** в настройках обоев: OGG, MP3 или WAV. Код может играть только их, каждый не больше четырёх раз одновременно. На рабочем столе они слышны, только если в WallKiln включён звук.

В редакторе музыку заменяет **Пример звука**, а **Посмотреть в** (появляется, если у слоя заданы часы) меняет `engine.timeOfDay`.

`Math`, `Date`, `JSON`, `Intl` и остальной обычный JavaScript тоже есть.

`thisLayer.effect(1)` это первый эффект слоя, `thisLayer.effect('ripple')` первый такого вида. Его числа и цвета можно читать и задавать: `thisLayer.effect('ripple').amount = 20`.

`engine.media` это то, что играет плеер: `title`, `artist`, `album`, `playing`, `position` и `duration` в секундах и `color`, главный цвет обложки.

## Настройки и хранилище

То, что люди выбрали в [Настройках для других](editor.ru.md#настройки-для-других), лежит в `settings` под именем, которое написано под каждой настройкой: `settings.s1` это число, `true` или `false`, текст или
цвет вроде `'#ff8800'`. Список даёт значение варианта: `'1'` для первого, `'2'` для второго.

`storage` хранит значения и после перезапуска обоев:

```js
let clicks = storage.get('clicks', 0);   // 0, пока ничего не сохранено
function cursorClick() { storage.set('clicks', ++clicks); }
```

Хранить можно числа, тексты, списки и простые объекты, всего 65 536 знаков на одни обои. `storage.set(name, undefined)` забывает значение. У редактора своё хранилище, оно пропадает, когда его закрывают.

## Примеры

Слой, который убегает от мыши и возвращается:

```js
const home = { x: thisLayer.x, y: thisLayer.y };

function update() {
    const mouse = input.cursorWorldPosition;
    const dx = thisLayer.x - mouse.x, dy = thisLayer.y - mouse.y;
    const far = Math.hypot(dx, dy) || 1, part = Math.min(1, engine.frametime * 4);
    const push = input.cursorSeen ? Math.max(0, 400 - far) : 0;
    thisLayer.x += (home.x - thisLayer.x) * part + dx / far * push * part;
    thisLayer.y += (home.y - thisLayer.y) * part + dy / far * push * part;
}
```

Зверь из листа кадров, нарисованный вправо: в ряду 0 стоит, в ряду 1 идёт. Он идёт к месту, стоит немного и выбирает другое:

```js
let goal = { x: thisLayer.x, y: thisLayer.y };

function update() {
    const dx = goal.x - thisLayer.x, dy = goal.y - thisLayer.y, far = Math.hypot(dx, dy);
    if (far < 2) {
        thisLayer.row = 0;
        if (Math.random() < engine.frametime / 4) goal = { x: Math.random() * thisScene.width, y: Math.random() * thisScene.height };
        return;
    }
    const step = Math.min(far, 30 * engine.frametime);
    thisLayer.x += dx / far * step;
    thisLayer.y += dy / far * step;
    thisLayer.row = 1;
    thisLayer.fps = 9;
    thisLayer.flip = dx < 0;
}
```

Слой, который можно взять и унести, а он при этом блеет:

```js
let held = false, grip = { x: 0, y: 0 };

function cursorDown(p) {
    held = true;
    grip = { x: thisLayer.x - p.x, y: thisLayer.y - p.y };
    engine.playSound('bleat-1.ogg', 80);
}
function cursorMove(p) {
    if (held) { thisLayer.x = p.x + grip.x; thisLayer.y = p.y + grip.y; }
}
function cursorUp() { held = false; }
```

Текст, который здоровается по часам:

```js
function update() {
    const hour = engine.timeOfDay * 24;
    thisLayer.text = hour < 5 ? 'Доброй ночи' : hour < 12 ? 'Доброе утро' : hour < 18 ? 'Добрый день' : 'Добрый вечер';
}
```

Цвет и свечение, которые следуют за басом без рывков:

```js
let heat = 0;

function update() {
    heat += (engine.bass - heat) * Math.min(1, engine.frametime * 8);
    thisLayer.hue = heat * 180;
    thisLayer.glow = heat * 100;
}
```

Код всех обоев, который показывает один из трёх слоёв и по клику переходит к следующему:

```js
const pages = ['One', 'Two', 'Three'].map(name => thisScene.getLayer(name));
let now = 0;

function show() { pages.forEach((layer, i) => { layer.visible = i === now; }); }
function init() { show(); }
function cursorClick() { now = (now + 1) % pages.length; show(); }
```

## Если что-то пошло не так

Ошибки показываются красным в окне кода и в разделе **Код**, со строкой, если она известна. Скрипт с ошибкой останавливается. Остальные скрипты и обои работают дальше.

`console.log(…)` пишет туда же, пока вы пробуете обои.

Код, который не отвечает две секунды, например из-за бесконечного цикла, останавливается вместе со всем кодом обоев. Слои остаются там, где были.

## Чего код не может

Код работает в отдельном потоке, страницы вокруг него нет. Он не может читать файлы, открывать сайты, видеть экран и запускать программы. `fetch`, `WebSocket`, `import` и подобное не работают. Это верно и для
обоев, которые вы получили от других.

В одном скрипте не больше 20 000 знаков.

Чтобы открыть обои с кодом в редакторе, нужен WallKiln 0.9.0 или новее.

## После Wallpaper Engine

Это не копия SceneScript, и скрипты оттуда придётся менять. Сцены, сделанные для Wallpaper Engine, по-прежнему выполняют в WallKiln свои скрипты. Здесь речь только о редакторе.

| Wallpaper Engine | Редактор WallKiln |
| --- | --- |
| `export function update(value)` возвращает новое значение одного свойства | `update(seconds)` задаёт значения на `thisLayer` |
| `thisLayer.origin`, `Vec3` со счётом снизу | `thisLayer.x`, `thisLayer.y` со счётом сверху |
| `thisLayer.angles.z` | `thisLayer.rot` |
| `thisLayer.angles.x`, `thisLayer.angles.y` модели | `thisLayer.rotX`, `thisLayer.rotY` |
| `thisLayer.scale` | `thisLayer.w`, `thisLayer.h` или `size` у текста |
| `thisLayer.alpha`, от 0 до 1 | `thisLayer.opacity`, от 0 до 100 |
| `engine.registerAudioBuffers(64)` | `engine.audio` |
| `thisScene.createLayer(…)`, `destroyLayer` | `thisScene.copyLayer(layer)`, `removeLayer` |
| `localStorage.get`, `localStorage.set` | `storage.get`, `storage.set` |
| `createScriptProperties()` | Настройки для других и `settings.s1` |
| `mediaPropertiesChanged(event)` и другие события музыки | `mediaChanged()` и `engine.media` |
| `thisScene.getLayer`, `engine.frametime`, `engine.runtime`, `engine.timeOfDay`, `shared`, `input.cursorWorldPosition` | те же имена |

`export` перед функцией разрешён и ничего не делает.
