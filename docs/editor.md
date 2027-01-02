# The editor

**English** · [Русский](editor.ru.md)

Press **Create** to make a wallpaper, or **Edit** in the details of one to change it. The editor opens in a window of Edge on
Windows and in the default browser on Linux. It talks only to WallKiln on your computer, and WallKiln closes it when you
close the window.

![The editor while the mouse is tried](images/editor.jpg)

The editor speaks the language chosen in *Settings → Language*.

## What can be edited

| Wallpaper | What happens |
| --- | --- |
| Made in the editor | It is changed in place |
| Made in the editor and imported from elsewhere | A copy is opened, the original stays |
| Picture or video (MP4, WebM) | A copy is opened with the file as its first layer |
| Video in another format (MKV, MOV, AVI), or an MP4 that browsers do not play (MPEG-4 Part 2, HEVC) | The same, after it is converted |
| Somebody else's web page, or one from Discover | A copy is opened, and your layers lie over its page |
| Scene | It becomes a video first, which can take some minutes. A copy is opened with that video as its first layer |

### Over a web page

A web page is a program, and WallKiln cannot take it apart into layers. It stays whole and goes on moving, hearing the music
and following the mouse, and everything you add lies over it. **Scene options → The page under the layers** changes its brightness,
contrast, saturation, hue and blur. Its own settings stay in the library beside those of your layers. To change its code,
press **… → Open folder**.

Effects layers, lamps and ways of blending act on your layers, not on the page. The preview shows the picture the page had,
with your layers over it. In the editor the page gets no mouse and no internet.

### A scene as a video

The video is the one WallKiln makes of the scene, with the settings it has now, so it repeats. What only a live scene
has is not in it: the reaction to the mouse and to sound, the clock and the sounds. Add a layer for those.

A wallpaper whose every object is a layer, such as its clock and its date, has the mark **WallKiln** in the library.

## Layers

**＋ Add a layer** at the top left opens the kinds of layers. You can also drop files onto the picture or paste them.

| Layer | What it is |
| --- | --- |
| Picture | PNG, JPEG, WebP, GIF, BMP or SVG |
| Video | MP4 or WebM, with volume and speed |
| Text | With any font of the computer or a font file of your own |
| Clock, date | With a pattern such as `HH:mm` or `dddd, D MMMM` |
| Dial clock | With hands |
| Shape | Rectangle or ellipse, filled, outlined or with a gradient |
| Particles | Snow, rain, stars, fireflies, dust, bubbles, or your own picture |
| Sound | Bars, a ring or a wave that follow the music |
| Music | Files that play by themselves; nothing of it is seen |
| 3D model | A file (GLB, glTF, OBJ, FBX, .blend), or a ready-made knot, ring, ball or cube |
| Album cover | A picture that shows the cover of the music that is playing |
| Effects layer | Nothing of its own: its effects, blur and colours act on everything under it |
| Lamp | A light for layers that have the effect Lit by lamps |
| Drawn by code | What the function `draw` of its code draws, see [Code in a wallpaper](scripting.md#drawing) |
| Path | A line that layers, texts and particles follow |

The list at the left shows the front layer first. Drag a layer to another place, or use ▲ and ▼. The lock keeps it from
being moved by accident, the dot hides it, and ✕ on the picked layer removes it. The lock and the dot are also at the top
of the panel on the right.

## Scene options

The second tab at the left has what belongs to the whole wallpaper: its size, background, smoothness, code and sounds.

A new wallpaper is 1920 × 1080. Pick another size from the list or type your own, from 16 to 16384 pixels each way. All
layers grow or shrink with the wallpaper and keep their places, and a layer that covered all of it covers it still. Code
keeps the numbers written in it, so look through it after a change of size.

## Moving things

Drag a layer to move it, pull a corner to resize it, pull the round handle to turn it. Shift and a click picks several.

The buttons at the top left of the picture change what the handles do:

| Tool | Key | What it does |
| --- | --- | --- |
| Frame | Q | Corners resize, the round handle turns |
| Move | W | The red arrow moves only across, the green one only up and down, the square both ways |
| Turn | E | A ring around the middle; with Shift in steps of 15 degrees |
| Stretch | R | The red bar changes only the width, the green one only the height, the square both |

Beside them are helpers for looking. They are not saved with the wallpaper.

| Button | What it shows |
| --- | --- |
| Grid | Lines that moved layers stick to; they get finer when you look closer. Alt lets a layer go freely |
| Edges | The outline of every layer, also of those that are clear or behind others |
| Frames a second | How often the picture is drawn and how long one frame takes |
| Screen | The part of the wallpaper a screen of another shape shows, from 4:3 to 32:9 and an upright phone. A wallpaper fills every screen, and what does not fit is cut at its edges |

| Keys | What they do |
| --- | --- |
| Ctrl+Z, Ctrl+Y | Undo, redo |
| Ctrl+C, Ctrl+X, Ctrl+V | Copy, cut, paste |
| Ctrl+D | Duplicate |
| Ctrl+G, Ctrl+Shift+G | Group, ungroup |
| Ctrl+A | Pick everything that is not locked |
| Arrows, with Shift | Move by 1 pixel, by 10 |
| Delete | Remove the keyframe or the layer |
| Space | Play or stop the timeline |
| Ctrl and the wheel, Ctrl+0 | Zoom, show all |
| Ctrl+S | Save |
| Q, W, E, R | Frame, move, turn, stretch |
| Esc | Let go of what is picked |

## Bring a picture to life

For a still picture in the library, press **Bring to life** in its details or in its menu. The editor opens with the picture
and one panel. Pick what should move and watch it at once:

| Choice | What you set |
| --- | --- |
| Rain on glass | How many drops, how fast they run, their size and the mist on the glass |
| Moving clouds | How far and how fast they drift, and which way. At first only the upper part of the picture moves |
| Water | How strong and how fast the waves are. At first only the lower part moves |
| Depth | How far near parts move with the mouse, and what is near |

**Where it moves** takes the whole picture, a **Rectangle** you drag over it (a new one replaces the old), or what you
paint with the **Brush**. With
Depth you give a depth picture, where bright is near, or paint it. Without either, what is lower counts as nearer.

**Save as a new wallpaper** makes another wallpaper in the library. The picture stays as it was. What was added are
ordinary effects, so **All the tools of the editor** lets you change the rest.

Clouds do not cross the whole sky: they go a short way and hand over to a second copy, so no seam ever shows. Clouds and
water stretch and blend the picture a little; a strong setting shows it on sharp edges inside the chosen place.
Nothing is painted in behind near things, so keep the depth small where near and far meet sharply.

## Quick effects

**Quick effects…** on the left shows your picture in twelve looks: rain, snow, dust in the light, sparkles, rays of light, a
shine, hot air, under water, fog, following the mouse, a soft glow and an old film. Choose one or more and press **Add**. They
are ordinary layers and effects, so everything in them can be changed. The window opens by itself when you start a new
wallpaper from one picture.

## What a layer can do

The panel on the right has these parts:

- **Motion**: ready-made ones such as floating or swinging, moving with the mouse, beating with the bass.
- **Colours**: brightness, contrast, saturation, hue.
- **Form**: cut the layer to a shape or to a picture.
- **Effects**: a list of up to eight, see [Effects](#effects).
- **Look**: bending like water, hot air or wind, blur, glow, blending. With a brush you paint where blur, bending and
  colours act.
- **Under the mouse**: what happens when the layer is pointed at or clicked.
- **Time of day**: show it only at certain hours.
- **Code**: JavaScript of your own, see [Code in a wallpaper](scripting.md).
- **For others**: with **In settings**, people can hide the layer and change its colour and text in WallKiln.

A picked layer keeps still so that you can move it. Click beside it to see its motion.

### Effects

**Add an effect…** puts one at the end of the list. They act from the first to the last: a blur after a ripple blurs the
ripple. The arrows change the order, the dot turns one off, and **Only in one place…** opens a brush for that effect alone.
Their numbers and colours can have keyframes, under **More to change over time…**.

| | |
| --- | --- |
| Movement | Scroll, Shake, Spin, Pulse, Water ripple, Waves, Leaves in the wind, Twirl, Rain on glass, Drifting clouds |
| With the mouse | Waves from the mouse, Depth |
| Colour | Tint, Split colours, Film grain, Old video tape, Remove a colour, Mix in a picture |
| Light | Lit by lamps, Bloom, Rays of light, Shine, Glowing edges, Reflection |
| My own | Shader of my own: GLSL that you write, see [Shaders of your own](scripting.md#shaders-of-your-own) |
| Form | Blur from the middle, Blur along a line, Fisheye, Perspective, Bone of a puppet |

- **Depth** moves near parts of a picture more than far ones when the mouse moves. It needs to know what is near: take a
  picture of the depth, where bright is near, or paint it. The brush has a strength, so that the middle can be half as near.
  **Edges of near things** set to **Solid** moves a near thing in one piece over what is behind it, which suits a depth
  picture with sharp outlines; **Soft** bends the outline. **Bring to life** starts with solid ones.
- **Mix in a picture** takes a file or another layer. To use a layer only for this, hide it.
- **Lit by lamps** makes the layer dark, apart from **From around**, and lets the layers **Lamp** light it, at most four. The
  relief comes from the picture itself, or from a normal map (OpenGL style, green is up). A lamp is a bulb, a spotlight or a
  sun, can follow the mouse, and beats with the bass like any layer.
- An **Effects layer** changes all that is under it, inside its frame. In a group, **Only its group** keeps it from what is
  behind the group. That is how several layers get one effect together.

#### Puppets

A figure drawn as one picture can move its arms, its tail or its hair: give the layer the effect **Bone of a puppet**, one for
every part that turns. A bone has a joint (the larger dot on the picture) and a tip; drag both. What lies along the bone, from
the joint to the tip and as wide as **Width of the part**, turns about the joint by **Turn**, and **Soft edge** says how gently
it bends there. So the bone of an arm goes from the shoulder to the fingers.

- A bone whose joint lies on a bone above it in the list goes along with that one. For an arm that bends, add the bone of the
  whole arm first, then one from the elbow to the fingers, then one for the hand.
- **Swings by** moves the part to and fro by itself; **Starts at** lets one part follow a little after another.
- **Turn** takes keyframes, under **More to change over time…**: that is how a figure waves or walks.
- When a bone takes along what does not belong to it, such as the body beside the arm, **Only in one place…** opens the
  brush: paint what belongs to the bone.
- Place the bones while **Turn** is 0. The part may leave the frame of the layer; room is made for it.

This bends the picture itself; there is no mesh to edit, and where a part moves away the picture has nothing behind it. Cut
a figure so that what is hidden is drawn too, or keep the turns small.

Effects are drawn by the graphics card and cost time for every layer that has them. **Frames a second** shows how much.
A wallpaper opened as a file in an ordinary browser shows its layers without them; on the desktop and in the editor they work.

### Text

- **Line width** breaks lines that are wider, 0 breaks them only where you did. **Most lines** cuts off the rest with "…".
- **Line height** is the space between lines, in percent.
- **Plate behind it** puts a box behind the letters, with its own colour, opacity, room around and round corners.

### Paths

A **Path** is a circle, a rectangle, a line, a wave, or what you draw: with **Draw the points…**, a click adds a point at the end
or, on the line, between two others. Drag while you click to bend it. Alt+click on a point makes it round or sharp, Delete
removes it, Esc ends. A hidden path still works.

- **Along a path**, under Motion, sends a layer along it, at a speed in pixels a second or by keyframes of **On the path**. At
  the end of an open path the layer starts from its beginning.
- **On a path**, of a text or a clock, writes along the form of the path. It is put on the path once and can then be moved.
- Particles of your own can come from a path.

### Particles of your own

**Make my own of it** turns ready-made particles into your own, to change them from there. Besides place, direction and life
they have air that slows them, swirl, a size at the end, up to three colours over their life, a trail, and a lower edge of the
frame on which they lie or bounce. **All at once** with a **Pause** makes bursts. **Born with bass** lets the music decide how
many there are.

**Then come** starts particles of another layer where each one ends: a rocket and its sparks. Hide that other layer if it is
only for this. A wallpaper draws at most 2,000 of them for one layer.

### Screens of another shape

A wallpaper fills every screen, and what does not fit is cut at its edges. **Edge of screen**, under Place, lets a layer keep
its distance to an edge or a corner, so that a clock in the corner stays in the corner. Pick a screen above the picture to see
where it goes; a picked layer stays where it is in the design.

### Music that is playing

- An **Album cover** shows the cover from the media player. Without music it shows its own file, if you gave it one.
- `{title}`, `{artist}` and `{album}` in a text are filled in.
- **While music plays**, under Time of day, shows any layer only then.

**Sample sound** at the top plays a made-up track, so that you see all of it in the editor.

### Pixel art and frames

A picture can be a sheet of frames: cells of one size, a row for each motion, as made for games.

- **Frames across** and **Rows of frames** say how the sheet is cut. The layer then shows one cell.
- **Row** picks the motion. **Frames a second** plays the row in a loop; at 0, **Frame** picks a cell.
- **Sharp pixels** makes pixel art larger without blurring. It looks best when the wallpaper grows by a whole number,
  such as a design of 640 × 360 on a screen of 1920 × 1080.
- **Mirror** turns the picture left to right, so a sheet drawn facing right also walks left.
- **Lower is in front**, under Place, is for a view from above. Among neighbouring layers that have it, the one whose
  bottom is lower on the screen is drawn in front, so animals walking past each other overlap the right way.

Code can change the row, the frame, the speed and the mirroring while the wallpaper runs, see
[Code in a wallpaper](scripting.md).

### Objects

**Objects…**, under *Add a layer*, is where layers can come from:

- **Ready-made**: 12 models and 12 pictures of lines, made for WallKiln. They are CC0: use them for anything.
- **From your wallpapers**: the pictures, models and videos of what is in your library. A ⚠ marks what came from the Steam
  Workshop. A wallpaper that uses it says so when you export it.
- **From the computer…** opens files, as dropping them onto the picture does. **New model in Blender…** begins one.

SVG pictures stay sharp at any size. One that names no size gets one from its `viewBox`, and parts of web pages in it
(`foreignObject`) are left out.

### Models and Blender

OBJ, FBX and .blend files are turned into GLB by [Blender](https://www.blender.org), which must be installed; it is found by
itself, also as a Flatpak or Snap. Pick or drop an OBJ together with its `.mtl` and its pictures. Code inside a .blend file
does not run.

**Open in Blender**, beside a model, opens it there. Save with Ctrl+S, and the layer shows the new form a moment later, as long
as the editor is open. What you saved after that is picked up the next time you press the button. The files for Blender are kept
in `~/.local/share/wallkiln/blender`, on Windows in `%APPDATA%\wallkiln\blender`.

### 3D models

A 3D model starts as a ready-made form. **Open a model…** puts a file in its place; you can also drop the file onto the
picture. A `.gltf` that comes with other files (`.bin`, textures) is picked together with all of them, and WallKiln packs
them into one GLB. A model is always scaled to fit its layer, however large it is in its file.

| Part | What it has |
| --- | --- |
| In depth | Nearer or farther (Z), tilt (X) and turn (Y), turning by itself, and how strong the perspective is |
| Material | As in the file, with a tint, or your own colour, metal and roughness. Either can shine by itself |
| Lighting | One lamp with its colour and direction, light from all around, and light on the edge |
| Its motion | Which animation of the file plays, and how fast |

The tools have more handles for a model: with **Move** a blue arrow for nearer and farther, with **Turn** a red and a green
ring for tilt and turn, and the middle for both at once. Turn in depth and Z can have keyframes.

Read are glTF 2.0 files with metal and rough materials, their textures, see-through and unlit parts, and skeletons. Models
compressed with Draco or Meshopt, KTX2 textures and morph targets are not; export the model again without compression. Every
model is a layer of its own: two of them do not pass through each other and cast no shadows. A file is at most 256 MB. The
desktop draws a turning model all the time, so a light one is kinder to the graphics card.

### Music of your own

A layer **Music** plays OGG, MP3 or WAV files one after another. Its panel has the list of files: ▲ and ▼ change their order,
▶ listens to one, and ✕ takes one out.

| | |
| --- | --- |
| Order | Over again, mixed, or once |
| Soft change | How many seconds one file goes while the next one comes |
| Give way to my music | It is silent while a media player plays |
| Time of day | Heard only at certain hours |

On the desktop the music plays by itself when sound is on in WallKiln. When the wallpaper is paused the music stops, and goes on
from the same place. With the same wallpaper on several screens only one of them is heard. In the editor it is silent until
you press **▶ Listen**.

The volume can have keyframes or follow a setting, and **In settings** lets other people turn the music off and change its
volume. A sound file dropped onto the picture asks whether it is music or a sound for code. Before you pass a wallpaper on,
make sure that you may pass on the music in it.

### Sounds

**Sounds**, in the settings of the wallpaper when no layer is picked, holds OGG, MP3 and WAV files. A sound file dropped
onto the picture can go there too. ▶ listens to one. Code plays them with `engine.playSound('name.ogg')`, for example
when an animal is clicked. On the desktop they are heard only when sound is on in WallKiln.

## Settings for others

What other people may change without the editor. In **Scene options**, under **Settings for others**, pick a kind:

| Kind | What people see |
| --- | --- |
| Slider | A number between two ends |
| Switch | On or off |
| List | One of several choices |
| Colour, text | What they are called |
| Heading | A line of text that parts the list |

Each setting has a name, and a value people start with. Change the value there to try it. **Shown** hides a setting until a
switch is on.

A setting does something once a layer is connected to it. Pick the layer, go to **For others** at the end of the panel and
choose a value of the layer under **Connect to a setting…**. One setting can change many layers. With a list, **Seen** shows the
layer only for one of the choices, so a list can switch between whole scenes.

A setting wins over keyframes, and code wins over a setting. A layer that a setting hides stays hidden, whatever code says.
**In settings** is the short way for one layer: people can hide it and change its colour and text.

## The timeline

Place, size, turn, opacity and colour can change over time. **More to change over time…** under them has blur, glow, colours,
bending, round corners, the number of particles and the volume of a video.

1. Pick a layer and go to the second where it starts.
2. Press ◇ beside what should change.
3. Go to another second and change the layer there. This makes the next keyframe.
4. Press ▶ to look at it.

With a keyframe picked, the list above the timeline says how the value gets to the next one: evenly, or with a slow start or
end, or by staying and then jumping. **Join the ends** repeats the first keyframe at the end, so that nothing jumps when the
timeline starts over. **Length** is 1 to 600 seconds. Ctrl+C and Ctrl+V copy the picked keyframe to another moment.

The list beside the length says how the timeline plays:

| | |
| --- | --- |
| Over again | From the end back to the start |
| There and back | To the end, then backwards |
| Once | It stays at the end; good for an opening |
| Over the day | Its length is stretched over 24 hours and follows the clock of the computer |

## Trying it

☝ above the timeline makes the mouse do what it does on the desktop: point, click, run code. Press it again to go on
editing.

## Saving

**Save** puts the wallpaper into the library. A wallpaper in the library is changed in place; one opened from a folder
elsewhere (`wallkiln editor <folder>`) is saved into the library, and its folder is left as it was. Saved again later, it
replaces that copy.
**Put on desktop** saves and applies it. **Description…** is what other people
read about it, with tags and a license. It can also make a moving preview: three seconds as `preview.gif`, a square of 256
pixels, next to the still picture that WallKiln shows.

A saved wallpaper is a folder with a web page. `design.js` holds the design, `player.js` draws it, and the files you used lie in
`assets`. To give it to somebody, use **Export** in WallKiln.

### As a scene of Wallpaper Engine

**Export as a scene…** makes a second wallpaper in the library, in the format of Wallpaper Engine (`scene.json`). It appears
under **Scenes**. WallKiln plays it as a video, as it does other scenes, so it asks less of a weak computer. The wallpaper you
are editing stays as it is; export it again after a change, and the scene is replaced. The editor opens the scene itself only
as a video.

| Goes into the scene | How |
| --- | --- |
| Pictures, text, shapes, paths | As a picture of the layer, with its colours, form, blur, glow and effects as they are at that moment |
| Place, turn, opacity, blending | As they are |
| Float, sway, swing, pulse, slow zoom, spin, blink | As scripts of the scene |
| Particles | As a particle system that looks alike, not the same: each one starts elsewhere |

Everything else stays out: clocks, videos, music, 3D models, equalizers, lamps, effects layers and layers
drawn by code. Keyframes, code, moving effects, shaders of your own and reactions to the mouse and to sound stand still.
What **Quick effects…** adds goes in like any other layer or effect. A layer with hours of the day goes in only if it is seen at the
moment of the export. Before anything is written, a list says what this wallpaper loses.

## Versions

A wallpaper can be opened in the editor of the version that knows everything it uses, or a newer one.

| Uses | Needs |
| --- | --- |
| Layers without the things below | 0.3.0 |
| Keyframes, groups | 0.4.0 |
| Colours, forms, bending, brush, mouse, hours, own particles | 0.8.0 |
| Code | 0.9.0 |
| Sheets of frames, sharp pixels, mirroring, lower is in front, sounds, the button going down and up in code | 0.10.1 |
| 3D models | 0.11.0 |
| Settings for others, other ways to play the timeline, keyframes of effects, plates and wrapped text, edges of the screen, music that is playing, storage and copies in code, effects, effects layers and lamps | 0.14.0 |
| Paths, particles that come from paths, rings and pictures, and what is new about them: swirl, trails, bouncing, bursts, others that follow | 0.14.0 |
| SVG pictures | 0.15.0 |
| Music, volume in code | 0.16.0 |
| Bones of puppets | 0.16.0 |
| Layers drawn by code, shaders of your own, the keyboard in code | 0.22.0 |
| Layers over a web page | 0.27.0 |
| Rain on glass, drifting clouds | 0.28.0 |

On the desktop it runs with older versions too, because it brings its own player.
