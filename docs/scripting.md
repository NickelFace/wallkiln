# Code in a wallpaper

**English** · [Русский](scripting.ru.md)

Since 0.9.0 a wallpaper made in the [editor](editor.md) can have JavaScript of its own. Each layer can have code, and so
can the wallpaper as a whole. Use it for what the editor has no switch for: an eye that follows the mouse, a counter of
clicks, a colour that changes with the music.

If you have written scripts for Wallpaper Engine, many names will be familiar. The [differences](#coming-from-wallpaper-engine)
are listed below.

## A first script

1. Press **Create** in WallKiln and start from any sample.
2. Pick a layer. On the right, under **Code**, press **Write code…**.
3. Type this:

   ```js
   function update() {
       thisLayer.rot += 30 * engine.frametime;
   }
   ```

4. Press **Try it**. The layer turns by 30 degrees a second.

Click ☝ above the timeline to stop trying. The layer goes back to where it was in the design, because code never changes
the design itself. On the desktop the code runs all the time.

![The window for code](images/code.jpg)

The sample **Living eyes (code)** has three short scripts to take apart. **Put in an example…** in the code window has six
more.

## Events

Write a function with one of these names and WallKiln calls it. All of them are optional.

| Function | When it is called |
| --- | --- |
| `init()` | Once, before the first picture |
| `update(seconds)` | Before every picture, 30 or 60 times a second. `seconds` is the time since the last one |
| `cursorClick(p)` | The left button was pressed on this layer |
| `cursorDown(p)` | The left button went down on this layer |
| `cursorUp(p)` | The button went up again, wherever the mouse is now. Comes to the layer that got `cursorDown` |
| `cursorEnter(p)` | The mouse came onto this layer |
| `cursorLeave(p)` | The mouse left this layer |
| `cursorMove(p)` | The mouse moved, anywhere on the screen |
| `settingsChanged()` | Somebody changed a setting of the wallpaper |
| `mediaChanged()` | Another track, or the music began or stopped |
| `keyDown(k)`, `keyUp(k)` | A key went down or up, see [The keyboard](#the-keyboard) |
| `draw(g, width, height)` | Makes the picture of a layer **Drawn by code**, see [Drawing](#drawing) |

`p.x` and `p.y` are the place of the mouse in pixels of the design.

Code outside of these functions runs once at the start, before `init`. That is the place for variables that must be
kept between calls.

A click goes to the front layer under the mouse that does something when clicked. The code of the whole wallpaper has no
layer: it gets `cursorClick`, `cursorDown` and `cursorUp` for every click, and no `cursorEnter` or `cursorLeave`.

`cursorDown`, `cursorMove` and `cursorUp` together are what dragging needs: see the examples.

## The layer

`thisLayer` is the layer the code belongs to. Read a value, or set it:

```js
thisLayer.x = 400;
thisLayer.color = '#ffc24b';
thisLayer.visible = false;
```

| Values | What they are |
| --- | --- |
| `x`, `y` | The middle of the layer, in pixels of the design |
| `w`, `h` | Width and height. Text and clocks have `size` instead |
| `rot` | Degrees |
| `opacity` | 0 to 100 |
| `visible` | `true` or `false` |
| `color`, `color2`, `glowColor`, `strokeColor` | A text like `'#ff8800'` |
| `text` | Of a text layer |
| `format` | Pattern of a clock, like `'HH:mm'` |
| `size`, `spacing`, `stroke` | Letters and outline |
| `radius`, `angle` | Round corners, direction of a gradient |
| `blur`, `glow` | 0 to 80, 0 to 120 |
| `bright`, `contrast`, `saturate` | Percent, 0 to 200 |
| `hue` | Degrees |
| `warpAmount`, `warpSize` | Strength and wave length of the bending |
| `count`, `grain`, `flow`, `pull` | Particles: how many, size, speed, towards the mouse |
| `slow`, `swirl`, `sizeEnd`, `onBass` | Particles of your own: air that slows them, swirl, size at the end, born with the bass |
| `wayAt`, `waySpeed` | A layer on a path: percent of the way, pixels a second |
| `curveAt`, `curveSpeed` | The same for a text written on a path |
| `dash` | The dashes of a path |
| `volume` | Music and videos: how loud, in percent |
| `gain`, `thickness` | Sound bars: height and width in percent |
| `row`, `frame`, `fps` | A picture that is a sheet of frames: which row, which cell when `fps` is 0, frames a second |
| `flip` | `true` turns a picture left to right |
| `z`, `rotX`, `rotY` | A 3D model: towards the viewer in pixels, tilt and turn in degrees |
| `metal`, `rough`, `emit` | A 3D model: its material in percent |
| `light`, `lightDir`, `lightHigh`, `ambient`, `rim`, `lightColor`, `rimColor` | A 3D model: its light |
| `act`, `actSpeed` | A 3D model: which motion of its file plays (0 for none), and its speed in percent |

`id`, `name` and `type` can be read only.

Numbers outside of the limits are moved to the nearest one that is allowed. A wrong type (a text for `x`) or a name that
does not exist is an error, so a typo does not go unnoticed.

Set a value to `null` and it is again what the design says:

```js
function cursorEnter() { thisLayer.color = '#ffc24b'; }
function cursorLeave() { thisLayer.color = null; }
```

A value set by code wins over keyframes. A ready-made motion, parallax and the beat with the bass are added on top of it. A
layer that the user hid in the settings of the wallpaper stays hidden.

## Other layers

```js
const moon = thisScene.getLayer('Moon');   // by name or id, null when there is none
thisScene.layers                           // all of them, the back one first
thisScene.width; thisScene.height;         // size of the design
```

What `getLayer` returns has the same values as `thisLayer`, and code may set them. When two scripts set the same value,
the last one counts.

`thisScene.copyLayer(layer)` makes a layer like `layer`, with its values as they are now, and gives it back. It is drawn in
front of the one it is a copy of. `thisScene.removeLayer(copy)` takes it away. A wallpaper can have 200 copies at a time; they
have no code of their own, and only copies can be removed.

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

A layer of music can be played by code, its own or that of another layer:

```js
const music = thisScene.getLayer('Music');
function cursorClick() { music.next(); }   // the next file
music.play();                              // goes on after stop()
music.play('rain.ogg');                    // this file of the layer
music.stop();
music.volume = 30;
```

`shared` is an empty object that the code of all layers sees:

```js
// on one layer
function cursorClick() { shared.clicks = (shared.clicks || 0) + 1; }
// on another
function update() { thisLayer.text = 'Clicks: ' + (shared.clicks || 0); }
```

## Drawing

Since 0.22.0 a layer can be drawn by its code. **Add layer** → **Drawn by code** gives a layer with a small example. Its code has
a function `draw`, which WallKiln calls before every picture:

```js
function draw(g, width, height) {
    g.fillStyle = '#ffc24b';
    g.beginPath();
    g.arc(width / 2, height / 2, 100 + 80 * engine.bass, 0, 7);
    g.fill();
}
```

- `g` is the 2D canvas that web pages have, with all of its functions. `0, 0` is the top left corner of the layer, and `width` and
  `height` are its size in pixels of the design. It is as sharp as the screen.
- The canvas is empty before each call. To build a picture up over time, draw on an `OffscreenCanvas` of your own and copy it
  with `g.drawImage`.
- `return false` keeps the last picture. Use it when nothing changed: it saves work.
- Effects, colours, masks, opacity and movement of the layer act on the drawing like on any other layer.
- Letters can use the fonts of the computer. Files of the wallpaper cannot be drawn here.

In the editor the drawing is made while you try the wallpaper. Before that a dashed frame shows where it is.

## The keyboard

Since 0.22.0:

```js
function keyDown(k) { console.log(k.code, k.key); }   // 'KeyA' 'a'
function update() {
    if (input.isDown('ArrowRight')) thisLayer.x += 300 * engine.frametime;
}
```

`k.code` is the place of the key on the keyboard, the same in every layout: `KeyA`, `Digit1`, `Space`, `Enter`, `ArrowLeft`,
`ShiftLeft`. `k.key` is the letter it types. A key that is held down comes once.

The wallpaper gets keys only while the desktop itself has the keyboard, so click an empty place of the desktop first. What you type
in a window, in a text field on the desktop or together with Ctrl, Alt or the Windows key never reaches it. Esc, Tab, Delete and
F1 to F12 stay with the desktop.

- In Plasma the keys a wallpaper gets do nothing else on the desktop, so letters do not open the search there. Only wallpapers whose
  code names `keyDown`, `keyUp` or `input.isDown` get them.
- On Windows the desktop gets the keys as well: a letter also picks an icon that begins with it. `k.key` is the Latin letter there.

## Shaders of your own

Since 0.22.0 the effect **Shader of my own** changes the picture of a layer with GLSL that you write. Pick it under **Effects**, and
write one of two functions:

```glsl
// The new colour of a point. Colours are multiplied by their alpha.
vec4 paint(vec2 uv) {
    vec4 c = at(uv);
    return vec4(mix(c.rgb, c.rgb * color * 2.0, value1 / 100.0), c.a);
}
```

```glsl
// How many pixels to look away from the point.
vec2 bend(vec2 uv) {
    return vec2(sin(uv.y * 30.0 + time) * value1 / 5.0, 0.0);
}
```

| Name | What it is |
| --- | --- |
| `uv` | The point, 0 to 1, from the top left corner |
| `at(p)` | The picture at a point |
| `time` | Seconds since the wallpaper started |
| `size` | Width and height in pixels of the design |
| `mouse` | Where the mouse is, like `uv` |
| `bass` | The low tones that are playing, 0 to 1 |
| `value1` to `value4` | The sliders of the effect, 0 to 100 |
| `color`, `color2` | Its colours |
| `noise(p)`, `hash(p)` | Smooth and rough chance, 0 to 1 |
| `texture2D(other, uv)` | The second picture, when `has > 0.5` |

This is GLSL of WebGL 1. The sliders and colours can have keyframes, and code can set them:
`thisLayer.effect('shader').value1 = 80`. A shader that cannot be read leaves the layer as it is, and the field under it says why. One
that stops the graphics driver twice is switched off.

## Time, mouse and sound

| Name | What it is |
| --- | --- |
| `engine.runtime` | Seconds since the wallpaper started |
| `engine.frametime` | Seconds since the last picture |
| `engine.timeOfDay` | The time of day from 0 to 1, where 0.5 is noon |
| `engine.bass` | Loudness of the low tones that are playing, 0 to 1 |
| `engine.audio` | 64 numbers from 0 to 1, low tones first |
| `input.cursorWorldPosition` | `{ x, y }` of the mouse in pixels of the design. The middle until the mouse has been seen |
| `input.cursorSeen` | Whether the mouse has been seen |
| `engine.playSound(file, volume)` | Plays a sound file of the wallpaper. `volume` is 0 to 100, 100 if left out |

Multiply movement by `engine.frametime`. The speed is then the same at 30 and at 60 pictures a second.

WallKiln listens to the sound only for wallpapers that need it, and looks for `engine.bass` or `engine.audio` in the code
to find out. Write these names out.

Sounds to play are added under **Sounds** in the settings of the wallpaper: OGG, MP3 or WAV. Code can play only those, and
each at most four times at once. On the desktop they are heard only when sound is on in WallKiln.

In the editor, **Sample sound** plays the part of the music, and **Look at** (shown when a layer has hours) changes
`engine.timeOfDay`.

`Math`, `Date`, `JSON`, `Intl` and the rest of plain JavaScript are there too.

`thisLayer.effect(1)` is the first effect of the layer, `thisLayer.effect('ripple')` the first one of that kind. Its numbers and
colours can be read and set: `thisLayer.effect('ripple').amount = 20`.

`engine.media` is what the media player plays: `title`, `artist`, `album`, `playing`, `position` and `duration` in seconds, and
`color`, the main colour of the cover.

## Settings and storage

What people chose under [Settings for others](editor.md#settings-for-others) is in `settings`, by the name shown under each
setting: `settings.s1` is a number, `true` or `false`, a text or a colour like `'#ff8800'`. A list gives the value of the choice:
`'1'` for the first one, `'2'` for the second.

`storage` keeps values, also after the wallpaper is started again:

```js
let clicks = storage.get('clicks', 0);   // 0 when nothing is kept yet
function cursorClick() { storage.set('clicks', ++clicks); }
```

Numbers, texts, lists and plain objects can be kept, 65,536 letters in all for one wallpaper. `storage.set(name, undefined)`
forgets a value. The editor has a storage of its own, which is gone when it is closed.

## Examples

A layer that runs away from the mouse and comes back:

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

An animal from a sheet of frames, drawn facing right, with standing in row 0 and walking in row 1. It walks to a place,
stands a while and picks another:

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

A layer that can be picked up and carried, and bleats when it is picked up:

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

A text that greets by the hour:

```js
function update() {
    const hour = engine.timeOfDay * 24;
    thisLayer.text = hour < 5 ? 'Good night' : hour < 12 ? 'Good morning' : hour < 18 ? 'Good afternoon' : 'Good evening';
}
```

Colour and glow that follow the bass without jumping:

```js
let heat = 0;

function update() {
    heat += (engine.bass - heat) * Math.min(1, engine.frametime * 8);
    thisLayer.hue = heat * 180;
    thisLayer.glow = heat * 100;
}
```

The code of the whole wallpaper, which shows one of three layers and goes on with each click:

```js
const pages = ['One', 'Two', 'Three'].map(name => thisScene.getLayer(name));
let now = 0;

function show() { pages.forEach((layer, i) => { layer.visible = i === now; }); }
function init() { show(); }
function cursorClick() { now = (now + 1) % pages.length; show(); }
```

## When something goes wrong

Errors appear in red in the code window and under **Code**, with the line when it is known. A script with an error stops.
The other scripts and the wallpaper go on.

`console.log(…)` writes to the same place while you try the wallpaper.

Code that does not answer for two seconds, for example because of a loop without an end, is stopped together with all other
code of the wallpaper. The layers stay where they were.

## What code cannot do

The code runs in a worker with no page around it. It cannot read files, open sites, see what is on your screen or start
programs. `fetch`, `WebSocket`, `import` and the like do not work. This also holds for wallpapers you got from other people.

One script has at most 20,000 letters.

A wallpaper with code needs WallKiln 0.9.0 or newer to be opened in the editor.

## Coming from Wallpaper Engine

This is not a copy of SceneScript, and scripts from there need changes. Scenes made for Wallpaper Engine still run their own
scripts in WallKiln as before. Only the editor is meant here.

| Wallpaper Engine | WallKiln's editor |
| --- | --- |
| `export function update(value)` returns the new value of one property | `update(seconds)` sets values on `thisLayer` |
| `thisLayer.origin`, a `Vec3` counted from the bottom | `thisLayer.x`, `thisLayer.y`, counted from the top |
| `thisLayer.angles.z` | `thisLayer.rot` |
| `thisLayer.angles.x`, `thisLayer.angles.y` of a model | `thisLayer.rotX`, `thisLayer.rotY` |
| `thisLayer.scale` | `thisLayer.w`, `thisLayer.h`, or `size` for text |
| `thisLayer.alpha`, 0 to 1 | `thisLayer.opacity`, 0 to 100 |
| `engine.registerAudioBuffers(64)` | `engine.audio` |
| `thisScene.createLayer(…)`, `destroyLayer` | `thisScene.copyLayer(layer)`, `removeLayer` |
| `localStorage.get`, `localStorage.set` | `storage.get`, `storage.set` |
| `createScriptProperties()` | Settings for others and `settings.s1` |
| `mediaPropertiesChanged(event)` and the other media events | `mediaChanged()` and `engine.media` |
| `thisScene.getLayer`, `engine.frametime`, `engine.runtime`, `engine.timeOfDay`, `shared`, `input.cursorWorldPosition` | the same names |

`export` in front of a function is allowed and does nothing.
