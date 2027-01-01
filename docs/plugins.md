<p align="center"><img src="../assets/wallkiln.svg" width="96" alt="WallKiln logo"></p>

# WallKiln Plasma plugins

**English** · [Русский](plugins.ru.md)

WallKiln shows wallpapers in KDE Plasma 6 through three parts that live in this repository:

| Part | Folder | What it is |
|------|--------|------------|
| `org.wallkiln.video` | `plasma/org.wallkiln.video` | the wallpaper plugin: video, live scene, web page, clock, sounds |
| `org.wallkiln.live` | `live/` | a C++ QML module the plugin loads for live scenes and for sound and media in web pages |
| `org.wallkiln.widgets` | `plasma/org.wallkiln.widgets` | an optional desktop widget |

The `wallkiln` program drives the wallpaper plugin. You do not set it up by hand.

## org.wallkiln.video: the wallpaper plugin

### Installing

`wallkiln` keeps a copy of the plugin inside its binary. Every time you apply a wallpaper it writes the
plugin to `~/.local/share/plasma/wallpapers/org.wallkiln.video`. When those files change, Plasma keeps
running the old copy from its cache until it restarts. The library window then shows a "Restart
Plasma" banner. From a terminal, run:

```bash
systemctl --user restart plasma-plasmashell
```

### How wallkiln drives it

`wallkiln` calls `org.kde.PlasmaShell.evaluateScript` over D-Bus (`qdbus6`). The script it sends
switches the chosen desktops (one screen, or all) to `org.wallkiln.video` and writes the plugin's
settings into the `Wallpaper/org.wallkiln.video/General` group. The plugin reacts to every key at once,
so no restart is needed for a new wallpaper. Each apply writes all the keys, so nothing from the
previous wallpaper is left behind.

Before switching, it saves the plugin and image each screen had into
`~/.local/share/wallkiln/previous.json`. **Stop** in the window puts them back.

### Configuration keys

All keys are strings (`contents/config/main.xml`).

| Key | Meaning |
|-----|---------|
| `Split` | Columns x rows of a divided monitor, as `2x1`. Empty means it is whole. |
| `VideoUrl` | `file://` URL of the video to loop. For a scene, this is its rendered video. |
| `LiveScene` | Folder of a scene to draw live over the video. Empty plays the video only. |
| `LiveProgram` | Path of the `wallkiln` program, which the live module starts for live scenes and for sound in web pages. |
| `WebUrl` | `file://` URL of a web wallpaper's page. When set, it is shown instead of the video. |
| `WebProperties` | JSON of the page's user properties, given to `wallpaperPropertyListener.applyUserProperties`. |
| `WebStamp` | Changes on every apply, so applying the same page again gives it another try after a crash. |
| `Overlay` | JSON description of a clock drawn over the wallpaper. Empty means no clock. |
| `Sound` | JSON description of the scene's sounds (files, volume, loop). Empty means none. |
| `Volume` | `0` mutes the sound; `1` plays it. |
| `SoundOutput` | Description of the sound output to play on. Empty means the default output. |
| `PauseOnBattery` | `1` pauses everything while the computer runs on battery. |
| `PauseOnLock` | `1` pauses everything while the screen is locked. |
| `Paused` | `1` pauses everything: the user's own pause (`wallkiln pause`, the tray). |

The first part of a divided monitor has its wallpaper, `Volume`, `Flip` and the like under these names. The other parts have them with their number: `VideoUrl2`,
`Volume3`. `main.qml` has what there is once for a monitor, and `Part.qml` plays one wallpaper on one part.

Playback pauses on its own while a maximized or full-screen window covers the screen.

### Web pages

A web wallpaper runs in QtWebEngine, in a process of its own: `wallkiln-web`, one for each screen. A crash of the
engine or of the page leaves Plasma alone, and the page is started again, up to three times in a minute. `WebRemote.qml`
shows its frames (see WebScene below), and `WebHost.qml` holds the page over there. Where `wallkiln-web` is not installed,
the page runs inside Plasma, as it did before.

The page gets the parts of Wallpaper Engine's page API that make sense
on a desktop: `wallpaperPropertyListener`, `wallpaperRegisterAudioListener` and the media listeners
(`wallpaperRegisterMediaPropertiesListener` and the rest). Because desktop icons sit above the page and take the real mouse, the plugin replays the
cursor and the left button into the page.

A page is somebody else's code, so it gets no windows, no permissions and no navigation outside its
folder. A page opened from a file may read any file, so it reaches the network only behind PageGuard
(`org.wallkiln.web`, built when `qt6-webengine-dev` is installed). PageGuard watches every request of
the page's profile: https and wss go out, files are read only from the page's own copy and the files
the user chose, anything else is refused. Only then is `localContentCanAccessRemoteUrls` bound to
`true`, and a test checks that nothing else turns it on. Without the module the page stays offline.
The content policy written into copied pages does not apply to SVG and XHTML documents. With remote
access on and nothing watching the disk, such a page has managed to send a local file to a server.

## org.wallkiln.live: the live module

### Installing

The `.deb` package puts the module where Qt looks for QML modules. To build it from source, run
`live/install.sh` instead. It needs cmake, `qt6-base-dev` and `qt6-declarative-dev`, and installs to
`~/.local/lib/qt6/qml`. `wallkiln` then tells Plasma to look there: it writes `QML_IMPORT_PATH` into
`~/.config/systemd/user/plasma-plasmashell.service.d/wallkiln-live.conf`, and Plasma needs one restart
afterwards. Without the module, live scenes play as videos, and web pages hear silence and see no media player.

The module and `wallkiln` share file layouts that change between versions. Rebuild the module whenever
you update WallKiln.

### LiveScene

`LiveScene` shows a scene that `wallkiln live <folder> --shm <file>` draws in its own process, so a
crash in the renderer cannot take Plasma down with it. The two sides share a file under `/dev/shm`:

| Offset | Type | Content |
|--------|------|---------|
| 0 | u32 | magic `WKL2`, written last |
| 4, 8 | u32 | width and height of a frame |
| 12 | u32 | control, written by the module: 0 run, 1 pause, 2 stop |
| 16 | u64 | number of the last finished frame |
| 24 | 2 × f32 | the mouse over the picture, 0..1 from the top left, below 0 while unknown |
| 32, 36 | u32 | how many times the left button went down and up |
| 64 | 2 frames | RGBA, top row first. Frame *n* is in slot *n* mod 2. |

The plugin sends the cursor to `LiveScene.pointer`. The module maps it back through the crop that fits
the picture to the screen. The renderer uses it for pointer shaders, camera parallax, control points
held by the mouse, emitters that sit under the mouse, and scene scripts. `LiveScene.button(down)` passes
on the left button.

Scene scripts can ask for a sound of the scene. The renderer writes such a request to its standard
output as a line of JSON, `{"sound": <layer id>, "do": "play"}`, and `LiveScene` emits
`sound(layer, what)`. `SoundPlayer.qml` then plays, pauses or stops the track with that `id`.

Scripts run in QuickJS without files or network, with limits on time and memory. The renderer opens a
program or a file for them only when the user chose it in the wallpaper's settings. What a script keeps
in `localStorage` goes to `~/.local/share/wallkiln/storage/<wallpaper>.json`.

### WebScene

`WebScene` starts `wallkiln-web`, which lies beside the module and is built when `qt6-webengine-dev` is installed.
Orders go to its standard input as lines of JSON: `{"set": {...}}` changes properties of the page,
`{"call": "move", "with": [x, y]}` moves the mouse. The end of that input ends the process, so it never outlives Plasma.

Frames come as four textures that both processes hold (dma-buf), without copying. Graphics that cannot share textures get
every frame through a file under `/dev/shm`. The layout is in `live/webframe.h`. The file also gets a frame every ten
seconds or less, which Plasma shows after a crash. The page's records stay where they were while pages ran in Plasma:
`~/.local/share/plasmashell/QtWebEngine/wallkiln-<x>-<y>`.

### MediaNews

`MediaNews` tells web pages what the media player is playing. It starts `wallkiln media` only for pages
that register a media listener, and stops it while the wallpaper is paused. The program watches the
players over D-Bus (MPRIS) and writes a line of JSON for every change:
`{"event": "mediaPlaybackChanged", "value": {"state": 1}}`. Covers are read from local files only.

With `command: "system"` it starts `wallkiln system` instead, for pages that call `wallkilnRegisterSystemListener`: the load of
the processors, the memory, the graphics card, the network, the drives and the battery, read from `/proc`, `/sys` and NVIDIA's
NVML every second, see [the list](command-line.md). Only cards that
draw a screen are asked, so a laptop's second card can sleep. The page gets the numbers and nothing else: no files, no port.

### AudioSpectrum

`AudioSpectrum` gives web pages the sound spectrum. It starts `wallkiln spectrum --shm <file>` only
for pages that register an audio listener, and pauses it together with the wallpaper.

| Offset | Type | Content |
|--------|------|---------|
| 0 | u32 | magic `WKS1` |
| 4 | u32 | control: 0 run, 1 pause, 2 stop |
| 8 | u64 | number of spectra written |
| 16 | 128 × f32 | 64 bands of the left channel, then 64 of the right, each 0..1 |

## org.wallkiln.widgets: the desktop widget

This optional widget shows humidity for a city (data from open-meteo.com), a water counter, a timer,
music from a folder, open windows and installed games. Install it with:

```bash
kpackagetool6 -t Plasma/Applet -i plasma/org.wallkiln.widgets
```

Then add "WallKiln Widgets" from the desktop's widget list. Its settings (`city`, `latitude`,
`longitude`, `musicFolder`, `waterMl`, `waterDay`) are stored by Plasma and changed in the widget
itself.

The widget speaks the language chosen in WallKiln's Settings: it asks `wallkiln words widgets` for its
words when it starts and whenever a panel opens. Without WallKiln it stays in English.
