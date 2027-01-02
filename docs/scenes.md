# Scenes made for Wallpaper Engine

**English** · [Русский](scenes.ru.md)

WallKiln shows scenes that were made in Wallpaper Engine's editor. It does this with a renderer of its own, without Wallpaper
Engine and without Steam. This page says what a scene can use, and how sure we are that it looks right.

## Contents

- [How a scene gets on the screen](#how-a-scene-gets-on-the-screen)
- [Looking at a scene first](#looking-at-a-scene-first)
- [What works](#what-works): [pictures and effects](#pictures-and-effects), [glow](#glow-bloom), [camera](#camera),
  [variants of a texture](#variants-of-a-texture), [puppets](#puppets), [particles](#particles), [paths](#paths), [animations](#animations), [texts](#texts), [videos and GIFs](#videos-and-gifs),
  [3D models](#3d-models), [light](#light-shadows-and-fog), [scripts](#scripts), [colours](#colours-of-your-own), [sound](#sound)
- [What was compared and what is a guess](#what-was-compared-and-what-is-a-guess)
- [What is missing](#what-is-missing)

## How a scene gets on the screen

A scene is drawn in one of two ways. WallKiln chooses by itself.

| | When | What it costs |
| --- | --- | --- |
| Rendered video | Nothing in the scene depends on you | Minutes the first time, then as little as any video |
| Drawn live | It reacts to sound or the mouse, has scripts that need to run, follows the time of day, or has several flights of the camera | The graphics card works all the time |

The rendered videos are kept, so a scene that you show again starts at once. **Settings → Keep rendered scenes** says how much disk
they may take, and **Scene smoothness** and **Scene size** how they are made. **Prepare video** renders a scene before you need
it. Some new versions of WallKiln draw a part of a scene better than before. Then only the scenes that have this part are rendered again.

On Plasma the live drawing needs the module `org.wallkiln.live`, which the `.deb` package brings. Without it such scenes play as
videos that do not react.

Some shaders and textures belong to Wallpaper Engine and are not part of WallKiln. When Wallpaper Engine is installed, WallKiln
reads them from its folder. Without it WallKiln uses short headers of its own, and some scenes lose effects.

## Looking at a scene first

```bash
wallkiln check ~/Downloads/some-scene
```

It names what the scene uses and WallKiln does not do. It cannot name everything: what is missing in the light of 3D scenes is not
in its answer. To see one moment of a scene without putting it on the desktop:

```bash
wallkiln screenshot --wallpaper ~/Downloads/some-scene --time 5 picture.png
```

## What works

### Pictures and effects

Layers with their places, groups, blending and opacity, and the effects that come with Wallpaper Engine, such as waves, blur, shimmer,
water caustics and cloud motion. Effects that remember the last picture work too: motion blur and the fluid simulation, which the
mouse stirs in a live scene. Pictures with the shader `genericimage2` take colour, brightness and opacity from the layer only if their material has the
combo `VERSION`. Without it the `Alpha` and `Brightness` of the material count, as in Wallpaper Engine (after 0.24.0). The older
`genericimage` never asks the layer: its `Alpha` and `Bright` count (after 0.25.0). The `brightness` of a layer does something only when the scene is
drawn in HDR, that is, when it has `hdr` and bloom and the wide glow is switched on in Settings. Wallpaper Engine forgets it otherwise, and since 0.26.0
so do we. Layers that show what is behind them (`composelayer`, `fullscreenlayer`)
ask for neither the colour nor the opacity of the layer (after 0.27.0). Layers that hang on a `composelayer` are drawn into it, and its effects
change all of them together; with `copybackground` off it shows nothing else, and may lie in the scene, as a shadow on the ground does (after 0.27.0). Shaders that an author wrote are compiled as they are. A layer whose shader cannot be compiled is shown without
that effect.

After 0.27.0 shaders of authors work in more scenes. Those written the way DirectX allows, for instance with numbers of different kinds
in one sum or a vector cut short, are translated when the graphics driver does not take them. A shader that draws the picture itself gets the
colour and the opacity of its layer and applies them as it likes. Effects on a layer larger than its picture are as sharp as the layer. An
empty layer whose only effect cannot be compiled is not seen, where it used to be a white rectangle. Pictures in the formats BC7 and RG16f are read.
Shaders whose two halves declare the same value with different sizes work as well, and so do long lists of numbers in them. Every shader knows the
size of the screen, and the last effect of a layer may put its picture into a 3D scene by itself. Light shafts that are drawn straight into the
scene add their light to it.

### Glow (bloom)

Bright parts glow with the strength, threshold and tint of the author. HDR scenes get this glow as well. With **Settings → Scenes in
Ultra quality** they get the wide, soft one that Wallpaper Engine draws with post-processing on Ultra. This is off at first, because it
costs more.

### Camera

- Parallax: layers move by their depth when the mouse moves. After 0.27.0 it also moves layers that are not in the middle away from it, as in
  Wallpaper Engine, so that such scenes look as their authors put them together. What hangs on another layer moves with the topmost of its
  parents and not by a depth of its own, so that parts of a figure stay together.
- Camera shake, with the speed, strength and roughness of the scene.
- Recorded flights of the camera in 3D scenes, one after the other, and the fade between them.
- Cameras that are layers, in flat and 3D scenes: their place, turn, zoom, field of view and paths, played in order or at random.
- The zoom of a flat scene.

### Variants of a texture

A texture can hold several versions of its picture, one for each value of a setting of the wallpaper, such as the colour of a
character's clothes. WallKiln shows the one your settings ask for, and the usual picture when none does. A video inside a scene
can have variants too. Change the setting and apply the wallpaper. `wallkiln check` names the settings that pick variants.

### Puppets

Pictures with bones (puppet warp) move as they were animated, with several animations on top of each other. Bones that swing by
themselves do so, with the gravity and wind of the scene, and lag behind when the layer moves. Hair and ribbons are made this way.

Since the version after 0.27.0 one part of a picture can cut another, so that an eye does not stick out of a lid that closes. Single
bones fade and come in front of each other as animated, blend shapes move, also those of 3D models with bones, and scripts can set them.
Limbs that reach for a point bend to the side the file says, and the last bone turns with that point.

### Particles

All the usual emitters, and 52 kinds of steps: movement, turning, colours and sizes over the life of a particle, vortices, turbulence,
points that attract, collisions with planes, balls, boxes, the edges of the scene and 3D models, flocks, values that follow other values. Particles
can come out of a picture or a text, also in its colours, leave trails and ropes, start other particles, and be lit by the lamps of the scene.
In a scene that becomes a video one system has up to 40,000 of them (until 0.27.0 it was 4,000). In one drawn live it is still 4,000, as more
would take too long to work out.

In 3D scenes particles stand in the scene among the models: they get smaller with distance, go behind things, collide with models, are lit by lamps
and lie in their shadows, and fade in the fog. Since 0.24.0 they also come out of pictures, texts and paths there, travel along paths, and flock in
all directions. They face the viewer, lie in a fixed direction or stand upright around an axis, as the author chose. In flat scenes lamps throw no
shadows on particles. The fog of such a scene covers them, as it covers pictures.

Particles also follow the sound (an emitter that puts out as much as it hears), go with the time of day and with the distance from the camera,
take over how their control point moves, take the places of their parent's particles as control points, and in a flat scene may come nearer and
move away with perspective. Ropes are curves through their particles. Scripts can change `instance` of a particle layer: `lifetime`, `colorn`,
`controlpoint0` to `controlpoint7` and their angles, and after 0.27.0 also `size`, `alpha` and `rate`. The same values may have a script or an
animation of their own in the file. `count` and `speed` stay as the file says. The colour a layer gives its particles takes the place of the
middle of theirs in tone, so that differently coloured ones stay so, and their brightness is multiplied.

### Paths

A layer can go along a curve at an even speed and turn with it. A picture or a text can lie along a curve, a text also letter by
letter or word by word. Particles can come out of a curve, travel along it or be drawn to it.
The points of a curve and their handles can move by an animation or a script, and everything on the curve follows. In 3D scenes a picture or
a text bends along the curve among the models, in the plane of the curve or turned to the camera, and particles use its depth too.
After 0.25.0 a layer on a curve is placed as in Wallpaper Engine: its place, angle and scale are counted from the curve, as if it were the curve's child,
and a parent of its own does not count. Without `pathdeformsource` nothing of it is seen. A picture longer than an open curve is cut off and not squeezed.
In 3D scenes a layer also turns along a curve that lies on the ground or slants (after 0.27.0).
Letters and words keep their size, and one that does not quite fit on the curve is not seen. Automatic points are joined by arcs of circles.

### Animations

Animations of places, colours, opacity and the values of effects, once, in a loop or there and back. Since 0.24.0 also:

- a speed of their own (`rate`),
- one clock for several values, of the whole scene (`scope: global`): a script that stops one of them stops all,
- a whole day as their length (`timeofday`): such a scene is always drawn live,
- events at a frame, which scripts of the same layer hear (`animationEvent`). What the script gives back is the new value.

Paths of cameras that are layers can do the same.

Two things came after 0.24.0. Animations of one layer that the editor links (`parent` and `children`) go together: the one they are linked to gives the
speed, the length and the start, and a script that stops or moves one of them does it to all. And the recorded flights of a 3D scene's
own camera follow a clock of the whole scene when they name one.

### Texts

Texts of scripts and clocks, in the font of the scene, with outline, shadow, blur, a background, letter and line spacing, and lines stretched to the
width of the text. They stay sharp at any size. Letters that the font of the scene does not have, such as Chinese ones, come from a font of the
system that has them (after 0.27.0).

After 0.27.0 texts are put together as the rules of each script ask: Arabic letters join, Hebrew and Arabic run from right to left, the signs of
Devanagari and Thai stand where they belong, and fonts get their ligatures and kerning. Emojis have their colours, also those of several parts,
such as flags, families and skin tones. Ligatures are left out when the letters have extra spacing. Emojis drawn as SVG inside a font are not read.

### Videos and GIFs

A layer whose picture is a video plays it, also inside effects, on particles and on models. Scripts can play, pause and stop it, go to a
moment and change its speed, and do the same with GIFs. The sound of such a video is not played.

### 3D models

Models with their materials, normal maps, metal and roughness, reflections in the floor, and a camera with perspective. After 0.27.0 light
falls right on models that the scene makes larger or smaller, which used to have black or glaring parts.

**Settings → Smooth edges in 3D scenes** (after 0.27.0, off at first) draws the edges of models with 2, 4 or 8 samples a pixel (MSAA). Holes of
materials with alpha to coverage get soft edges then as well. Edges inside a picture on a model stay as they are. On an RTX 2060 at
1920x1080 it took up to 1.3 ms more for a picture, and about 36, 64 and 128 MB of its memory.
Values of a model's material may have scripts or animations of their own.

Since the version after 0.27.0 their bones move too: recorded animations, several on top of each other, with the speed and
strength that scripts and keyframes give them, and bones that swing by themselves, such as hair. Other layers, models, lamps and
particles can be fixed to a bone of a model or of a picture and go along with it. Scripts can ask where such a place is,
fix a layer to it, and hear the events of an animation.

After 0.27.0 materials of models, pictures and particles do more, as it was measured in Wallpaper Engine:

- All of its blending modes: besides the usual ones also screen, multiply, subtractive, exclusion, lighten, darken, modulate 2x, negative tint, inverse
  multiply, modulated additive, and alpha to coverage (holes with a hard edge at half opacity). What is solid (`normal`) does not ask how opaque its
  picture is. A material can also leave only its depth (`colorwrite`).
- `transparentsorting` of a 3D scene: first everything solid, then see-through things by their `sortorder` and from far to near. Without it
  everything is drawn in the order of the scene.
- Soft edges where particles or models with `generic4` touch something (`SOFTBLENDING`), fur made of shells, and pictures that end at their edges.
- Pictures of other layers on a model (`_rt_imageLayerComposite_…`), with the effects and the colour of the layer. They end at their edges unless the layer
  says `clampuvs: false`.
- See-through models throw shadows when their material asks for it (`castshadowalphatocoverage`).

In a flat scene a model or picture with `perspective` is seen from a point in front of the middle, by `perspectiveoverridefov`, or 95 degrees when the
scene does not say. A picture without it that is turned out of the plane only gets narrower.

### Light, shadows and fog

Since 0.22.0, for models with Wallpaper Engine's newer shaders (`generic4` and its kin):

- Bulbs, spotlights with a soft edge, tubes and suns. Up to 64 of them light one thing. If a scene has more, those that reach it count, and of them
  those nearest to the camera. Until 0.27.0 a scene had its first 32.
- Shadows of bulbs, spotlights and suns. Tubes cast none, in Wallpaper Engine neither. There is room for 16 shadow pictures: a bulb takes six, a
  sun three, a spotlight one. Lamps that find no room shine without shadows.
- Fog by distance and by height.
- Light in the air: the beam of a spotlight, the shine around a bulb, rays of a sun, cut by shadows. After 0.27.0 fog dims it and it covers
  what is behind it, as in Wallpaper Engine, so strong lamps no longer turn the whole picture white.
- With **Scenes in Ultra quality**: softer shadows the further they fall, and darker corners where little light gets in.

After 0.25.0 a spotlight can throw a picture (`usecookie`), as in Wallpaper Engine: a square as wide as its outer cone, which turns with
the lamp and is seen in its beam too. When several spotlights do, all of them throw the picture of the last one, and four can at most.
Spotlights and suns that were not turned shine to the right (along x); before, they shone away from the viewer.

What lights a model depends on its shader, as in Wallpaper Engine:

| Shader | Lamps | Shadows |
| --- | --- | --- |
| `generic4` and its kin | Bulbs, spotlights, tubes and suns | Yes |
| `generic3` | The same, by an older formula and without pictures: a spotlight that throws one is a bulb there | No |
| `generic2`, `generic` | Four of the oldest kind (`point`), and no others | No |

Lamps of the oldest kind do not shine on models with newer shaders, on particles and on pictures with `genericimage4`.

Since 0.23.0 pictures in flat scenes are lit too, if their material asks for it: by normal maps, maps of metal, roughness, reflection and
glow, and the light that is everywhere. Parts turned by bones catch the light the way they are turned. Shiny pictures reflect the picture as it was a frame
before. Light comes before the effects of the layer. `genericimage2` and `genericimage3` see the same lamps as `generic2` and `generic3`
in the table above (until 0.25.0 every lamp was a bulb for them). A picture bent along a path is lit as if it were flat.

Since 0.24.0 pictures are lit in 3D scenes as well, where they stand among the models. Pictures with `genericimage4` throw shadows and get them, from
each other and from models, in both kinds of scenes. The shadow has the outline of the picture, cut where it is half transparent. Pictures with the
older shaders do neither.

After 0.24.0 the fog of a 3D scene, and after 0.25.0 that of a flat one, also covers pictures and texts, as Wallpaper Engine does it: only in scenes of its format 3 or newer
(`version` in `scene.json`), and in older ones only on what lies along a path. Pictures with `genericimage4` have it unless their material says `FOG: 0`,
those with other shaders when it says `FOG: 1`. It changes the colour and not the opacity, so a picture whose light is added glows in the colour of the
fog. Layers of one plain colour have none. In a flat scene height is counted from its lower edge, and distance
from a viewer 2000 units in front of the middle of the scene.

Since 0.23.0 the lamps also shine on the fluid simulation when its "Lighting" is switched on. Before, such a fluid was drawn without light.
In older scenes the fluid takes every lamp for a bulb, knows four of them and gets no shadows.

A scene with many shadows is heavy. With a sun and six spotlights that all had shadows and beams, 20 seconds of video at 1920 × 1080 took 28 seconds
to render on our machine. With one plain bulb it took 7.

### Scripts

Scripts run in a sandbox without files and network, with limits on time and memory. They can:

- read and change layers, their effects, texts, sounds, particles, lamps and bones,
- make, copy and remove layers, and build shapes of their own (`createModelData`),
- change values over time (`engine.animate`),
- choose the camera, run its paths and hear of them (`cameraEvent`),
- change the settings of the scene: glow, colours, field of view, camera shake, parallax, fog, wind and gravity,
- change, after 0.27.0, how a material of an effect is drawn (`blending`, `colorwrite`), the `sortorder` of a layer, `transparentsorting`,
  `perspectiveoverridefov`, and whether the picture is wiped before each frame (`clearenabled`),
- find an animation by its name, run it, and hear of its events (`getAnimation`, `animationEvent`),
- follow the mouse and clicks, the sound, the time and the track that is playing,
- hear of the end of an animation of bones, learn the program's language (`applyGeneralSettings`) and whether they run as the screensaver, and run the
  functions of an effect (`executeMaterialFunction`),
- keep values in `localStorage`.

A script opens a program or a file only when you chose it in the settings of the wallpaper.

### Colours of your own

Below the settings of every scene are 25 **colour filters** and brightness, contrast, saturation and hue. The filters are WallKiln's own and
do not copy those of Wallpaper Engine. See [Colours of a scene](guide.md#colours-of-a-scene).

### Sound

The sounds of a scene play when **Play sound** is on, also those that a script starts. Scenes that react to music follow what goes to the speakers.

A sound of a 3D scene may be placed (**Spatialization**): it gets quieter with the distance from the camera and comes more from one side than the
other. Such a scene is drawn live. On Linux this needs `mpv`, as the part that draws the scene plays these sounds itself; without it, or while the
scene plays as a video, they sound as all others do.

## What was compared and what is a guess

We compared frames of 16 scenes with Wallpaper Engine 2.4.82, which ran under Proton and not on Windows. The average colour of 11 of them was almost
the same. Most other parts were checked against the previews of wallpapers, with the examples that come with Wallpaper Engine, or on scenes
made for the test.

Wallpaper Engine does not write everything down. These things were chosen by eye and may differ:

| Part | What is a guess |
| --- | --- |
| Camera shake | How far one step of the setting moves the picture |
| Wide glow on Ultra | Its strength, matched on frames of one scene |
| Swinging bones | How strong gravity, wind and a push from a script are. For 3D models also in which units the farthest way is, and that the wind does not reach them |
| Limbs that reach for a point | Seen in Wallpaper Engine on files of our own. A limb of three bones and more bends to the right side, but not as round as there; points of contact are not used |
| Parts of pictures that cut each other | The settings of a mask, seen on files of our own. With a mask that is cut by another one and has several parts, Wallpaper Engine shows a little more than we do |
| Placed sounds | How loud they are at a distance and on each side. Wallpaper Engine does not publish it; we do what the sound library it uses, miniaudio, does by default, and take a missing `attenuation` and `mindistance` as 1. In flat scenes sounds are not placed |
| Particles | Values that a file leaves out, such as how close a flock keeps. Which setting in the file gives them the colours of a picture, and that these tint the particle's own colour. That grey ones take the hue of a chosen colour |
| Particles that follow the sound | The values a file leaves out (where the response begins and ends, which bands), as the test runs of Wallpaper Engine were silent |
| Particles, some settings | What `lift` and `maxdownwardspeed` of a point that pulls do exactly; that the values a script sets count for particles already there; angles of control points from scripts are taken in radians |
| Particles and pictures with bones | They pass through them. Wallpaper Engine says that they can hit boxes around the bones, but with the one picture with bones that we tried they passed through there too, in a flat scene. A wallpaper where they do not is needed |
| Particles in 3D scenes | That those out of a picture or a path fly off to all sides; that an axis is counted in the system's own directions and is its upright one when the file has none; that they turn to where the camera looks, not each to the camera itself |
| Pictures in 3D scenes | That one point of a picture is one unit of the scene before its scale; that models hide a picture only if its material asks for it, and a text always |
| Shared animations | Where a scene keeps them: we read `globalanimations` next to its camera and objects, or among its settings. That the speed belongs to the shared one |
| Linked animations | That a script which stops or moves one of them means all; that points of a path follow the one that leads them when its name is not found; that an animation goes by itself when the other one is missing |
| Flights of the scene's own camera | That they name a shared clock as the paths of cameras that are layers do; that a flight by a clock which repeats never gives way to the next one |
| Events of animations | That every script of the layer hears them; that frames skipped by a script are silent |
| Paths | What some numbers for the way of travelling and the end of a path mean, how strongly a path draws particles; that particles which only came out of a path stay behind when it moves; that models hide what is bent along a path in a 3D scene; what an automatic end does next to a point that is not automatic, and letters on a closed path. Place, length, soft edge and shape were compared with Wallpaper Engine under Proton on scenes of our own |
| Texts | How wide an outline of 1 is, the usual shadow and blur. That ligatures are left out with extra spacing between letters |
| Materials | Which lamps are left out when more than 64 reach one thing: Wallpaper Engine drew 200 on one wall. That a picture turned by a script, and not in the file, stays flat |
| Blending of effects by scripts | Three and more effects on one layer: with two it was compared. As in Wallpaper Engine, the blending of the last one does nothing, and `depthtest`, `depthwrite` and `cullmode` have nothing to change there |
| A picture that is never wiped (`clearenabled: false`) | That depth is not wiped either. Wallpaper Engine draws by turns on two pictures of the window, so what moves leaves stripes there and an unbroken trail here |
| A layer as the picture a spotlight throws (`cookie`) | Seen only in the preview of one wallpaper: Wallpaper Engine 2.9.74 under Proton showed no light there at all |
| Shaders of authors | That only the first shader of a layer gets its colour and opacity, and its effects get white; that a thing on a path does not lean when the path leaves its plane |
| Layers in a `composelayer` | That what reaches past the edges of it is cut off |
| Light shafts drawn straight into the scene | That they are not cut off at the edges of their square: seen on one frame |
| Camera fade | One second each way |
| Cameras that are layers | How a scene stores them and their paths; that they look along -z; that the front one is used when several are shown; that in a flat scene the place 0 0 shows the whole scene |
| Lamps, shadows, fog | Values that a file leaves out, how soft shadows are on Ultra, how bright light in the air is, how far dark corners reach, how bright lamps are on the fluid of older scenes. Where lamps shine, their kinds on models, and the pictures they throw were compared with frames of Wallpaper Engine under Proton on scenes of our own. Not compared: which lamps the fluid sees |
| Lit pictures | How much roughness blurs a reflection, matched on frames of one scene with `genericimage2`. `genericimage3` and `genericimage4` were seen only on copies of it that we changed, without frames to compare. That pictures throw shadows unless the file says no, and that a shadow is cut at half opacity |
| Fog on pictures and texts | Compared with frames of Wallpaper Engine under Proton on scenes of our own, not with a wallpaper. In flat scenes also not compared: fog on what moves with the mouse. Not compared: pictures with bones, which have it, and shapes of four corners (`quad`), which have none here |
| Shapes made by scripts | The view of shapes with `perspective` in flat scenes |

We had no wallpaper from other people with videos inside, with spotlights, tubes, suns or fog, with outlined texts, with cameras as layers, with pictures
standing in a 3D scene, with shared or linked animations, events or a day as the length, with camera flights that follow a shared clock, or with scripts that change the wind. These parts were seen only on scenes of our own.
Variants of textures were seen in four wallpapers, but not compared with frames of Wallpaper Engine. If a scene looks wrong, please
[open an issue](https://github.com/NickelFace/wallkiln/issues) and name it.

On Windows scenes are drawn by the same code. Its build and tests run there for every change, but most of the newer parts have not been looked
at on a Windows desktop.

## What is missing

The list is in the [README](../README.md#not-done-yet), so that it is kept in one place. The parts you are most likely to meet: particles do not
hit pictures with bones, and animations mixed by a state machine do not play.
