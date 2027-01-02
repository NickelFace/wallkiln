# All functions

**English** · [Русский](features.ru.md)

What WallKiln can do, what each function is good for, and where its limits are. The details are on the pages that are linked, this one is for
finding them. Functions marked **0.22.0** need that version or a newer one.

**How sure we are.** WallKiln is made and used on KDE Plasma 6 with two monitors. On Windows every change is built and tested by machine, but most
functions since 0.17.0 have not been tried by a person there. Where a function is known to differ, its part says so.

| On the desktop | Choosing and changing | Making and sharing | Around it |
| --- | --- | --- | --- |
| [Videos and pictures](#videos-and-pictures) | [Library](#library) | [Editor](#editor) | [Tray icon](#tray-icon) |
| [Scenes](#scenes-of-wallpaper-engine) | [Import](#import) | [Quick effects](#quick-effects) | [Command line](#command-line) |
| [Web pages](#web-pages) | [Duplicates](#duplicates) | [Puppets](#puppets-in-the-editor) | [AI assistants](#ai-assistants) |
| [Several displays](#several-displays) | [Discover](#discover) | [3D and Blender](#3d-models-and-blender) | [Updates](#updates) |
| [One across all](#one-wallpaper-across-all-displays) | [Settings of a wallpaper](#settings-of-a-wallpaper) | [Code](#code-in-a-wallpaper) | [Finding faults](#finding-faults) |
| [Mirrored](#mirrored-display) and [divided display](#divided-display) | [Colours of a scene](#colours-of-a-scene) | [Own shaders](#drawing-and-shaders-of-your-own) | [Languages](#languages) |
| [Transitions](#transitions) | [Playlist](#playlist) | [Settings for others](#settings-for-others) | [Desktop widget](#desktop-widget) |
| [Screensaver](#screensaver) | [Day and night](#day-and-night) | [Export](#export) | [Presets](#presets) |
| [Pausing](#pausing-by-itself) | [Rules for programs](#rules-for-programs) | [Catalogue of your own](#a-catalogue-of-your-own) | [Export as a scene](#export-as-a-scene) |
| [Sound](#sound) and [shortcuts](#keyboard-shortcuts) | | [Bring a picture to life](#bring-a-picture-to-life) | |
| [How a wallpaper is shown](#how-a-wallpaper-is-shown) | | | |
| [Lights of the keyboard](#lights-of-the-keyboard) | | | |
| [Games on the desktop](#games-on-the-desktop) | | | |

## On the desktop

### Videos and pictures

- **Problem:** Plasma and Windows show a still picture, and programs that play a video as wallpaper often cover the desktop icons.
- **How it works:** On Plasma a wallpaper plugin plays the file below the icons. On Windows mpv plays it in a window behind the icons.
- **Use:** **Import → File…**, then double-click it in the library.
- **Example:** `wallkiln run ~/Videos/waves.mp4`
- **Limits:** MP4, WebM, MKV, MOV and AVI, and PNG, JPEG, BMP, WebP and GIF. A GIF is turned into a video on import.
- **Linux and Windows:** On Linux only Plasma 6 on Wayland is supported.

### Scenes of Wallpaper Engine

- **Problem:** Scenes are bound to Wallpaper Engine, which does not exist for Linux and needs Steam.
- **How it works:** WallKiln draws the scene itself, once into a looping video, or live when the scene reacts to you.
- **Use:** **Import → From Wallpaper Engine**, or a folder or `scene.pkg` of your own.
- **Example:** `wallkiln check <folder>` says what of a scene is not supported.
- **Limits:** Not every part is drawn, and some strengths are guesses. [Scenes](scenes.md) has the whole list.
- **Linux and Windows:** The same renderer. Wallpaper Engine's own files are used when it is installed.

### Web pages

- **Problem:** A page can show weather, music or a game, but a browser is a window and not a wallpaper.
- **How it works:** The page runs in an embedded browser behind the icons, in a process of its own, and gets the mouse, the sound and the track that is
  playing. It sees only its own files and those you chose.
- **Use:** Import an HTML file or its folder.
- **Example:** What a page can ask WallKiln for is in [A wallpaper's folder](command-line.md#a-wallpapers-folder).
- **Limits:** No windows, no permissions, and no internet unless it is allowed.
- **A web address:** **Import → Web address…** shows a page from the internet instead. WallKiln asks first, takes only `http`
  and `https`, and marks it **Online**. It reads no files and gets only the sound spectrum. It needs no guard, so it works
  with the `.deb` package too. [How it differs](guide.md#a-page-from-the-internet).
- **Linux and Windows:** On Windows you allow the internet for each page in its settings. On Linux pages reach it only through a guard that
  `live/install.sh` builds. The `.deb` package does not bring it, so there pages stay offline, see [Web pages](plugins.md#web-pages). Pages can show the load of the computer (`wallkilnRegisterSystemListener`) on both systems; the temperature of the processor is on Linux only. Games in a window of their own are on Linux only.

### Several displays

- **Problem:** With two monitors it is hard to see which one a button means.
- **How it works:** **Displays** draws your monitors as they stand. Each has its own buttons for the wallpaper and the sound. A profile keeps an arrangement under a
  name.
- **Use:** It opens by itself with two displays or more, or with **Displays** at the bottom of the window.
- **Example:** Save one profile for work and one for the evening, and change between them with a click. See [the guide](guide.md#several-monitors).
- **Limits:** A profile goes by the number of a display, so it does not follow a monitor plugged in elsewhere.
- **Linux and Windows:** The same. Not tried by hand on Windows.

### One wallpaper across all displays

- **Problem:** The same wallpaper on each monitor looks like a copy. A wide picture should go over all of them.
- **How it works:** Every display shows its part of one picture.
- **Use:** **Displays → One wallpaper across all displays**.
- **Example:** `wallkiln run --span <folder>`
- **Limits:** What does not fit the shape of all displays together is cut. We tried it with two displays of one size.
- **Linux and Windows:** The same.

### Mirrored display

**0.22.0**

- **Problem:** Two monitors side by side with the same wallpaper do not meet at the edge.
- **How it works:** One of them shows its wallpaper turned left to right, so the two halves mirror each other.
- **Use:** **Displays**, the button with the two arrows.
- **Example:** With a lake on both displays the shore goes on across the gap.
- **Limits:** Not for one wallpaper across all displays. Letters are mirrored too.
- **Linux and Windows:** Both. The Windows part has not been seen by a person yet.

### Divided display

**0.26.0**

- **Problem:** On a wide monitor much of a usual wallpaper is cut away, and two different ones need two monitors.
- **How it works:** A display is divided into two, three or four equal parts. Each has its own wallpaper, sound, mirror and mouse.
- **Use:** **Displays → Additional → Split display**, then the picture of how to divide it. One display is enough.
- **Example:** `wallkiln split 2x1`, then `wallkiln run <folder> --screen 0 --part 2`. See [the guide](guide.md#a-display-in-parts).
- **Limits:** The parts are equal. Each web page or live scene runs by itself, so four of them take as much memory as on four monitors. A window
  that covers the display pauses all its parts.
- **Linux and Windows:** Linux only.

### Transitions

**0.22.0**

- **Problem:** A new wallpaper appears with a jump, sometimes with a black moment between.
- **How it works:** The old one stays until the new one has a picture, then gives way in one of 27 ways.
- **Use:** **Settings → Transition**, and its length from 0.3 to 5 seconds. It is off at first.
- **Example:** **Random** together with a playlist shows another one each time. See [the guide](guide.md#transitions).
- **Limits:** While wallpapers are paused or covered they change at once.
- **Linux and Windows:** On Linux it needs `qml6-module-qtquick-effects`, which the package asks for. Windows cuts the old wallpaper away in pieces, so
  ways that move or fade it become a circle, a mosaic or a wipe. The Windows part has not been seen by a person yet.

### Screensaver

**0.22.0**

- **Problem:** The wallpaper is covered by windows most of the time, and a screensaver would need another program.
- **How it works:** After some minutes without mouse and keyboard the wallpapers come before all windows, without sound. Any key or move ends it.
- **Use:** **Settings → Screensaver**, from 1 to 60 minutes, and **Show now** to try it.
- **Example:** `wallkiln saver` shows it at once.
- **Limits:** It does not lock the screen. It waits while a program keeps the screen on, and while wallpapers are paused. It needs the tray icon.
- **Linux and Windows:** On Linux a web page starts anew in it, and the desktop below goes on drawing. The Windows part has not been seen by a person yet.

### Staying out of the way of work

- **Problem:** A wallpaper that moves takes the processor and the graphics card from the programs you work with, and a notebook runs out sooner.
- **How it works:** What draws web wallpapers and live scenes gets a small share of the processor: nothing changes while there is enough for all, and
  other programs come first when there is not. While they need the processor or the graphics card the wallpapers also draw less often, in steps, and
  stand still when the work takes everything. They come back in steps too. On battery or in the power saving mode of the system they stand still, and a
  notification says why and what to do.
- **Use:** **Settings → Playback, rules and shortcuts…**: **When the computer is busy**, and **Stand still to save energy** with
  **Tell me when they stop for it**. Clear the first of them to let the wallpapers play on battery as well.
- **Example:** While a project is compiled the wallpaper goes down to ten pictures a second, then stands still, and plays again when it is done.
- **Limits:** All of it needs the tray icon, except the pause on battery. A video is not slowed down, it only stands still. Animations of a page's style
  sheets are not slowed down either. The graphics card is counted together with the wallpapers, and not at all with Intel's driver on Linux.
- **Linux and Windows:** On Linux the small share needs systemd. On Windows the processes get a lower priority instead.

### Pausing by itself

- **Problem:** A wallpaper that nobody sees still takes power and slows games.
- **How it works:** For another window in front, a maximized one, a full-screen one, the battery and displays that are switched off you choose what
  the wallpaper does: keeps playing, falls silent, pauses, or stops and frees its memory (its last picture stays). A window counts for its own screen or
  for all of them. It can also fall silent while another program plays sound. The sound fades out and in.
  Several windows that hide the wallpaper together count as a maximized one.
- **Use:** **Settings → Playback, rules and shortcuts…**. At first it pauses under maximized and full-screen windows, on battery and on the lock screen,
  and plays on with the displays off. **Pause wallpapers** in the tray stops all.
- **Example:** **Mute** when another window is in front, **Stop and free memory** when one is full screen.
- **Limits:** Silence for other sounds needs the tray icon. It goes by the streams that play, so a program that keeps a silent stream open counts; name it
  in the exceptions. **When the displays are off** has not
  been tried on real hardware: they should be noticed within five seconds where the graphics driver reports it. One wallpaper across all displays is paused, not stopped.
- **Linux and Windows:** On Windows a stopped wallpaper leaves the desktop's own picture in place of its last one, a live scene falls silent without a fade,
  and none of this has been tried by a person there.

### Keyboard shortcuts

- **Problem:** Pausing or changing the wallpaper should not need the window.
- **How it works:** Keys that work in every program: pause, sound, next wallpaper, a wallpaper, a playlist, a profile. The tray icon takes them.
- **Use:** **Settings → Playback, rules and shortcuts… → Keyboard shortcuts**. On Plasma they are also listed in System Settings, Shortcuts, under WallKiln.
- **Example:** `Ctrl+Alt+P` for pause or play.
- **Limits:** Only while the tray icon runs. A key another program has taken is not given to WallKiln.
- **Linux and Windows:** Plasma (KGlobalAccel) and Windows. On another Linux desktop, give the commands (`wallkiln pause --toggle`) to its own shortcuts.

### Sound

- **Problem:** Some wallpapers have sound, and you want it on the right speakers or not at all.
- **How it works:** Videos, scenes and music of the editor are played through one output.
- **Use:** **Settings → Play sound** and **Sound output**, and for each display its button in **Displays**. It is off at first.
- **What wallpapers listen to:** Spectrum bars move to what goes to the default output. **Settings → Wallpapers listen to**
  chooses another output or a microphone, and **Noise threshold** keeps quiet sound from moving them.
- **Example:** `wallkiln mute --toggle`
- **Limits:** The sound of a video inside a scene is not played.
- **Placed sounds:** Sounds of 3D scenes come from where they are. On Linux this needs `mpv`.
- **Album covers:** Wallpapers can show what a media player plays. On Linux a player that names the cover by a web address, such
  as Spotify, gets it fetched over https (at most 5 MB, kept in the cache). **Settings → Album covers from the internet** turns that off.
- **Linux and Windows:** Sounds that scripts of a scene play are heard on Windows from 0.22.0 on.

### How a wallpaper is shown

- **Problem:** A wallpaper does not have the shape of the screen, is too loud or too fast, or does not suit the colours of the desktop.
- **How it works:** Each wallpaper of the library keeps its own choices: fill, fit, stretch or centre, and a shift right and down; its volume; the speed
  of videos and scenes; a limit of frames for live scenes and web pages (a page is told it too); brightness, contrast, saturation, hue and 25 colour
  filters for videos, pictures and web pages (scenes have [their own](#colours-of-a-scene)); mouse parallax of a scene on or off.
- **Use:** Pick a wallpaper and open **Display** in the panel on the right. A change is seen on the desktop at once. **Use for all wallpapers** makes
  alignment, volume, speed, frame limit and parallax the values of every wallpaper with none of its own. **Settings → Frame limit** sets the limit for all.
- **Limits:** A web page has its own layout, so it has no alignment. Its volume turns down the sounds it plays through `<audio>`, `<video>` and Web
  Audio. Colours on Linux need Qt drawing with OpenGL, the usual. In a game's own window these choices are not applied.
- **Linux and Windows:** On Linux, after an update Plasma has to be restarted once and `live/install.sh` run again for the module (otherwise live scenes
  are cut to the screen). On Windows the colours of pages differ a little in saturation, and none of this has been tried by a person there yet.

### Lights of the keyboard

- **Problem:** The keyboard and the case do not match the wallpaper, and the programs that make them do serve certain makers only.
- **How it works:** WallKiln takes a small picture of a video or a scene ten times a second and spreads it over all lights that
  [OpenRGB](https://openrgb.org) knows. A web wallpaper made for it sends its own pictures.
- **Use:** Start the SDK server in OpenRGB, then turn on **Settings → Lights follow the wallpaper**. There you also choose the
  screen the colours come from, the brightness and stronger colours. A right click on a wallpaper keeps it from the lights.
- **Example:** Any video wallpaper: a red sunset turns the keyboard red.
- **Limits:** We tried it with a stand-in for OpenRGB, not with real devices. A web page made for the lights colours them
  whichever screen it is on. Of a divided display the first part counts. On Linux the `org.wallkiln.live` module of this version
  is needed (`live/install.sh`), and wallpapers applied with an older version have to be applied again or the setting saved anew.
- **Linux and Windows:** On Windows web wallpapers from 0.22.0 on. Videos and scenes on Windows were not tried on a real Windows.

### Games on the desktop

- **Problem:** A game in a wallpaper cannot get the keys, because the desktop keeps them.
- **How it works:** On a click the page opens over the whole screen with the mouse and the keyboard, and gives back what was played when it closes.
- **Use:** A button in such a wallpaper, for example **Pocket Arcade** in Discover. Esc closes it.
- **Example:** `wallkiln play` opens the wallpaper of a screen.
- **Limits:** The page has to be made for it, see [A wallpaper's folder](command-line.md#a-wallpapers-folder).
- **Linux and Windows:** The window is on Linux only. From 0.22.0 on a wallpaper can also use plain keys right on the desktop, on both.

## Choosing and changing

### Library

- **Problem:** Wallpapers lie in many folders, and those of Steam go when Steam goes.
- **How it works:** WallKiln keeps copies in a folder of its own. It also shows what Wallpaper Engine has, without copying.
- **Use:** The window opens with it. Ctrl+F searches, the types at the top narrow it down, a right click has the rest. Stars and folders of your own
  sort it, and Delete removes what is selected after asking.
- **Example:** `wallkiln library --move-to /mnt/big/wallpapers` moves it. Every copy is checked before the old one goes to the trash.
- **Limits:** Moving needs room for all of it on the new disk, since the old copies go last.
- **Linux and Windows:** The same.

### Import

- **Problem:** Wallpapers come as videos, pictures, pages, archives and packages.
- **How it works:** Each is copied and described by a small `project.json`.
- **Use:** **Import**, or drop files and folders into the window. [Types and limits](guide.md#importing).
- **Example:** `wallkiln add ~/Downloads/wallpaper.zip`
- **Limits:** 4 GB and 20,000 files for an archive or a folder. Programs (`.exe`) are not run, since a program can do anything on the computer.
- **Linux and Windows:** The same.

### Duplicates

- **Problem:** A wallpaper that came from a folder and again from Discover was there twice.
- **How it works:** WallKiln compares files and settings. New second copies go to the trash by themselves.
- **Use:** **Settings → Duplicates** lists older ones, and copies of what Steam has too.
- **Example:** **All** in that window ticks every copy, **Remove** puts them into the trash.
- **Limits:** The same title with other files or settings counts as another wallpaper.
- **Linux and Windows:** The same.

### Discover

- **Problem:** Finding wallpapers that you may really use, without an account.
- **How it works:** It lists wallpapers that were made for WallKiln and are free for any use (CC0). Each download is compared with its checksum.
- **Use:** **Discover**, then **Download**. You can also [try them in a browser](https://wallkiln.maks.top).
- **Example:** Download **Vesper**: its sky follows the time of day.
- **Limits:** It is a small list, not a workshop: people cannot upload to it.
- **Linux and Windows:** The same.

### Settings of a wallpaper

- **Problem:** A wallpaper is nearly right, but too fast or in the wrong colour.
- **How it works:** The author offers switches, sliders, colours, texts and files, arranged with groups, titles, pictures and links. WallKiln keeps only what you changed, and your own presets of the values (**Save preset…**).
- **Use:** Pick a wallpaper and look at the panel on the right. **Reset** takes all of it back.
- **Example:** A slower speed or another colour is seen on the desktop at once.
- **Limits:** A rendered scene is rendered again after a change. Of an animated picture in the panel only the first frame is shown.
- **Linux and Windows:** The same.

### Colours of a scene

**0.22.0**

- **Problem:** A scene does not fit the colours of your desktop, and its author gave it no setting for that.
- **How it works:** The finished picture goes through one of 25 filters, or through brightness, contrast, saturation and hue.
- **Use:** Pick a scene, **Colour filter** or **Change the colours**, then **Apply to desktop**.
- **Example:** The filter **Moonlit** makes a day scene fit a dark desktop.
- **Limits:** Scenes only. Videos, pictures and web pages are coloured in [How a wallpaper is shown](#how-a-wallpaper-is-shown).
- **Linux and Windows:** The same.

### Playlist

- **Problem:** The same wallpaper gets dull, and changing it by hand gets forgotten.
- **How it works:** The tray icon shows the next one of your list after the time you chose. Each display gets one of its own.
- **Use:** Right click, **Add to playlist**, then **Settings → Change the wallpaper**. **Playlists and schedule…** there keeps further named playlists, one for each screen if you like, and hours of the week for them.
- **Example:** `wallkiln next` on a keyboard shortcut. See [the guide](guide.md#playlist).
- **Limits:** It needs the tray icon. The length of a video is counted by the tray, not asked from the player.
- **Linux and Windows:** The same.

### Day and night

**0.22.0**

- **Problem:** A bright wallpaper is pleasant by day and glaring at night.
- **How it works:** There are two playlists. They change at set times, at sunrise and sunset, or with the light and dark theme of the system.
- **Use:** **Settings → Day and night**, then **Add to day playlist** and **Add to night playlist** with a right click.
- **Example:** One wallpaper in each list and **Change the wallpaper** on **Never** gives you one for the day and one for the night.
- **Limits:** The sun is worked out from your place, without the internet.
- **Linux and Windows:** On Linux the place comes from the time zone. On Windows enter it yourself, until then the day is from 07:00 to 19:00.

### Rules for programs

- **Problem:** A game or a program for editing video needs the whole graphics card, or you want a calm wallpaper while you work.
- **How it works:** A rule names a program, when it holds (the program runs, is in front, is maximized or full screen) and what happens: keep playing,
  mute, pause, stop, or another wallpaper, playlist or profile. The first rule that holds on a screen counts there.
- **Use:** **Settings → Playback, rules and shortcuts…**.
- **Example:** Stop for `blender`, keep playing while your terminal is maximized, the playlist "Work" for your editor. See [the guide](guide.md#rules-for-programs).
- **Limits:** Only while the tray icon runs. One rule at a time changes the wallpapers. A program that only runs counts for all screens.
- **Linux and Windows:** Both. On Linux, Windows games in Wine or Proton go by the name of their `.exe`.

## Making and sharing

### Editor

- **Problem:** Making a wallpaper that moves usually takes a programmer.
- **How it works:** You put layers on top of each other: pictures, videos, texts, clocks, shapes, particles, sound bars, music, 3D models, lamps and paths. They get
  ready-made motions, effects and keyframes on a timeline.
- **Use:** **Create**, or **Edit** on any wallpaper of the library. [The editor](editor.md) explains all of it.
- **Example:** Start from a sample and change it.
- **Limits:** What was not made in the editor opens as a copy. A web page stays whole under your layers, and a scene becomes a video first (since 0.27.0).
- **Linux and Windows:** It opens in your default browser on Linux and in Edge on Windows.

### Quick effects

**0.22.0**

- **Problem:** You have one good picture and want it alive in a minute.
- **How it works:** Twelve looks such as rain, fog, hot air and old film are shown on your own picture. What you choose is added as ordinary layers and effects.
- **Use:** Start from a picture in the editor, or press **Quick effects…**.
- **Example:** A photo of a street with **Rain** and **Fog**.
- **Limits:** They know nothing about what is in the picture. Use the brush to keep an effect in one place.
- **Linux and Windows:** The same.

### Bring a picture to life

**0.28.0**

- **Problem:** You have a still picture and want one thing in it to move.
- **How it works:** Rain on glass, moving clouds, water or depth with the mouse, over the whole picture or the part you mark. Saved as a new wallpaper.
- **Use:** **Bring to life** on a picture in the library. [The editor](editor.md#bring-a-picture-to-life) says more.
- **Example:** A photo of a lake where the sky drifts and only the water ripples.
- **Limits:** Nothing is found by itself: you mark where it moves and what is near. An export as a scene of Wallpaper Engine keeps the picture still and says so.
- **Linux and Windows:** The same.

### Export as a scene

**0.24.0**

- **Problem:** What you make in the editor is a web page, and Wallpaper Engine has scenes of its own kind.
- **How it works:** Every layer is drawn to a picture, simple motions become scripts and particles become a particle system. The result is a second wallpaper under **Scenes**.
- **Use:** **Export as a scene…** at the top of the editor. See [what goes along](editor.md#as-a-scene-of-wallpaper-engine).
- **Example:** A photo with **Snow** and a title that floats.
- **Limits:** Clocks, videos, music, 3D models and layers drawn by code stay out, keyframes and moving effects stand still. A list says so before anything is
  written. In Wallpaper Engine itself they were tried under Proton, not on Windows.
- **Linux and Windows:** The same.

### Puppets in the editor

- **Problem:** A figure drawn as one picture cannot wave.
- **How it works:** A bone turns the part of the picture that lies along it, by itself or with keyframes.
- **Use:** The effect **Bone of a puppet**, see [Puppets](editor.md#puppets).
- **Example:** One bone from the shoulder to the fingers, with **Swings by**, waves an arm.
- **Limits:** There is no mesh to edit, and nothing is behind a part that moves away.
- **Linux and Windows:** The same.

### 3D models and Blender

- **Problem:** A model made in a 3D program should turn on the desktop.
- **How it works:** The editor shows GLB and glTF. OBJ, FBX and .blend go through Blender. **Open in Blender** edits a model, and the layer follows each time you save.
- **Use:** The layer **3D model**, or **Objects…** for ready-made ones. See [3D models](editor.md#3d-models).
- **Example:** The sample **Metal in space (3D)** is a turning knot to start from.
- **Limits:** 256 MB a file, no Draco or Meshopt compression. Blender has to be installed for the other formats.
- **Linux and Windows:** The same.

### Code in a wallpaper

- **Problem:** Something that no switch is there for, such as an eye that follows the mouse.
- **How it works:** Each layer can have JavaScript. It runs without files and network, and code that hangs is stopped.
- **Use:** **Write code…** under **Code**. **Put in an example…** is a good start.
- **Example:** `function update() { thisLayer.rot += 30 * engine.frametime; }`
- **Limits:** 20,000 letters a script. [Code in a wallpaper](scripting.md) lists every value and event.
- **Linux and Windows:** From 0.22.0 on code can read keys. On Windows the desktop gets those keys too.

### Drawing and shaders of your own

**0.22.0**

- **Problem:** Code could move layers, but not draw a graph or invent an effect.
- **How it works:** A layer **Drawn by code** gets a canvas as in a web page. The effect **Shader of my own** runs GLSL on the picture of a layer.
- **Use:** See [Drawing](scripting.md#drawing) and [Shaders of your own](scripting.md#shaders-of-your-own).
- **Example:** `function draw(g, w, h) { g.fillRect(0, h * (1 - engine.bass), w, h); }` draws a bar that follows the bass.
- **Limits:** Files of the wallpaper cannot be drawn on the canvas. A shader that stops the graphics driver twice is switched off.
- **Linux and Windows:** The same.

### Settings for others

- **Problem:** People who get your wallpaper want another colour, but not an editor.
- **How it works:** You make a slider, switch, list, colour or text and connect it to layers.
- **Use:** **Scene options → Settings for others**, then **For others** on a layer. See [the editor](editor.md#settings-for-others).
- **Example:** A list **Season** that shows one of four groups of layers.
- **Limits:** A setting does nothing until a layer is connected to it.
- **Linux and Windows:** The same.

### Export

- **Problem:** Passing a wallpaper on without your own folders and choices in it.
- **How it works:** It becomes a ZIP that WallKiln imports again. Your own paths are left out. A scene can go as its video.
- **Use:** **Export…**, with Ctrl+click for several.
- **Example:** `wallkiln export <folder> lake.zip`
- **Limits:** You need the right to pass it on. WallKiln warns when a wallpaper has parts from the Steam Workshop.
- **Linux and Windows:** The same.

### A catalogue of your own

- **Problem:** A group wants to share wallpapers without a service in the middle.
- **How it works:** A catalogue is a folder of plain files that any web server can serve. Updates of WallKiln in it must be signed.
- **Use:** `wallkiln publish`, and `catalogue` in the [settings file](command-line.md#settings-file). See [Discover in the README](../README.md#discover).
- **Example:** `wallkiln publish <wallpaper> --into <folder> --author Ann --license CC0-1.0`
- **Limits:** Wallpapers from the Workshop are refused.
- **Linux and Windows:** The same.

## Around it

### Tray icon

- **Problem:** The wallpaper should stay when the window is closed.
- **How it works:** A small program stays in the tray. It runs the playlist, the rules, the screensaver and the search for updates.
- **Use:** It is there with the window. **Settings → Start at login** brings it back after a restart.
- **Example:** `wallkiln tray` starts only the icon.
- **Limits:** Without it there is no playlist, no rules and no screensaver.
- **Linux and Windows:** On Windows this program also shows the wallpapers, so quitting it takes them away.

### Command line

- **Problem:** Keyboard shortcuts and scripts need something to call.
- **How it works:** Nearly all functions have a command.
- **Use:** `wallkiln --help`, and the [list of commands](command-line.md#commands).
- **Example:** `wallkiln next`, `wallkiln pause --toggle`, `wallkiln property set "Lagoon" speed 20`
- **Limits:** Commands that change the desktop need a session that is logged in.
- **Linux and Windows:** The same commands, apart from `setup` and `--allow-internet`.

### AI assistants

- **Problem:** Saying what you want is easier than building it.
- **How it works:** An assistant that knows MCP can choose, change and make wallpapers, and look at pictures of its work.
- **Use:** **Settings → AI assistants → Set up…**. It is off until you turn it on.
- **Example:** "Make me a calm wallpaper with rain and a clock."
- **Limits:** It reads and writes only in folders you name, cannot delete your wallpapers and cannot give a page the internet. What it reads goes to the company
  that runs it. See [AI assistants](ai-assistants.md).
- **Linux and Windows:** The same.

### Updates

- **Problem:** A program outside of a store does not update itself.
- **How it works:** WallKiln looks at its releases on GitHub once an hour. It installs only what is signed with its key.
- **Use:** **Update** in the top bar. **Settings → Look for updates** turns the looking off.
- **Example:** A notification says once that a version is out, a click on it asks whether to install.
- **Limits:** A copy from elsewhere, such as the AUR, only opens the page of the release.
- **Linux and Windows:** How it is installed depends on how you got WallKiln, see [Updates](guide.md#updates).

### Finding faults

- **Problem:** Something is missing and nothing says what.
- **How it works:** `wallkiln doctor` checks the computer, `wallkiln check <folder>` a wallpaper. `wallkiln setup` installs what is missing and asks first.
- **Use:** See [When something does not work](guide.md#when-something-does-not-work).
- **Example:** `wallkiln doctor`
- **Limits:** `check` does not see everything: it says nothing about the light in 3D scenes.
- **Linux and Windows:** `setup` is for Linux, with apt or pacman.

### Languages

- **Problem:** Not everybody reads English.
- **How it works:** The window, the tray, the editor and the settings of wallpapers from Discover speak English, Spanish, Italian, Chinese, Ukrainian and Russian.
- **Use:** **Settings → Language**.
- **Example:** Choose Spanish, and the settings of wallpapers from Discover are in Spanish too.
- **Limits:** Wallpapers of other people speak the languages their authors gave them. `wallkiln --help` stays in English.
- **Linux and Windows:** The same.

### Desktop widget

- **Problem:** Small things you look at all day, without opening a program.
- **How it works:** A Plasma widget with the humidity of a city, a water counter, a timer, music from a folder, open windows and games.
- **Use:** See [the widget](plugins.md#orgwallkilnwidgets-the-desktop-widget).
- **Example:** Pick a city once, and its humidity stays in view.
- **Limits:** The humidity comes from open-meteo.com.
- **Linux and Windows:** Plasma only.

### Presets

- **Problem:** A Wallpaper Engine preset only changes another wallpaper, and that one may be missing.
- **How it works:** WallKiln looks for it in the library and in Steam. For a clock and for rings that move with sound it has stand-ins of its own.
- **Use:** Import the preset like any wallpaper.
- **Example:** A preset of a clock whose own wallpaper you never had still shows a clock.
- **Limits:** The stand-ins were drawn anew and look like the original, not the same.
- **Linux and Windows:** The same.
