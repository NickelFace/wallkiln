# Command line, settings file and folders

**English** · [Русский](command-line.ru.md)

`wallkiln --help` lists the commands, `wallkiln <command> --help` explains one.

## Commands

| Command | What it does |
| --- | --- |
| `wallkiln gui` | Opens the window. `--minimized` starts it small, `--restore` applies the last wallpaper again |
| `wallkiln tray` | Only the tray icon |
| `wallkiln run <folder or video>` | Applies a wallpaper. `--screen <n>` for one screen, counted from 0, with `--part <n>` for a part of a divided one, counted from 1, `--span` for one wallpaper over all screens together |
| `wallkiln run <folder> --allow-internet` | Windows: lets this page use the internet from now on |
| `wallkiln pause`, `wallkiln resume` | Pauses every wallpaper, and lets them play again. `pause --toggle` does the one or the other, for a keyboard shortcut |
| `wallkiln mute`, `wallkiln unmute` | Turns the sound of wallpapers off and on. `mute --toggle` for a keyboard shortcut |
| `wallkiln split <grid>` | Divides a screen into parts, each with a wallpaper of its own: `2x1`, `1x2`, `3x1`, `1x3`, `2x2` (columns x rows), and `1x1` makes it whole again. `--screen <n>`, the first one when left out. Plasma only |
| `wallkiln stop` | Takes the wallpapers off and puts back what the desktop showed before. `--screen <n>` for one screen |
| `wallkiln current` | Says which wallpaper every screen shows, screens counted from 0. `--json` for scripts |
| `wallkiln property get <wallpaper> [name]` | Prints a setting of a wallpaper, or all of them as JSON. The wallpaper is its folder, or its name or title in the library |
| `wallkiln property set <wallpaper> <name> <value>` | Changes a setting: `true` or `false`, a number, a colour (`#ff8800`), a choice, a text or the path of a file. A wallpaper on the desktop takes it at once; a scene is rendered again |
| `wallkiln profile [name]` | Puts back a profile kept in the window (**Displays**): which wallpaper was on which screen. Without a name: lists them |
| `wallkiln next` | Shows the next wallpaper of the [playlist](guide.md#playlist). `--screen <n>` for one screen |
| `wallkiln playlist <name>` | Takes that [playlist](guide.md#several-playlists-and-a-schedule) and shows it; `main` is the unnamed one. `--screen <n>` for one screen. Without a name, lists them |
| `wallkiln add <file or folder>` | Imports into the library. A wallpaper folder is copied there; added again, the copy is replaced |
| `wallkiln import-wallpaper-engine` | Copies what the library does not have yet |
| `wallkiln export <folder> [out.zip]` | Packs a wallpaper. `--as-video` for a scene as its video |
| `wallkiln editor [folder]` | Opens the editor; `--alive` brings a picture of the library to life |
| `wallkiln saver` | Shows the [screensaver](guide.md#settings-of-wallkiln) at once |
| `wallkiln run <folder> --desktop <n>` | Plasma: [only for one virtual desktop](guide.md#a-wallpaper-for-each-virtual-desktop), counted from 1. `wallkiln stop --desktop <n>` takes it off |
| `wallkiln window <folder or video>` | Shows a wallpaper [in a window of its own](guide.md#in-a-window), for recording it. `--size 1920x1080` |
| `wallkiln play` | Opens the wallpaper of a screen as a game. `--at x,y` picks the screen |
| `wallkiln check <folder>` | Says which parts of a wallpaper are supported |
| `wallkiln doctor` | Says what is missing on this computer |
| `wallkiln setup` | Installs what is missing with apt or pacman, after listing it and asking once. `--only-required`, `--dry-run` |
| `wallkiln library` | Says where the library is. `--move-to <folder>` moves it |
| `wallkiln cache` | Size of the rendered videos. `--clean` deletes those no screen shows |
| `wallkiln convert <scene> --out x.mp4` | Renders a scene to a video |
| `wallkiln screenshot out.png --wallpaper <scene>` | A picture of a scene. `--time <second>` with its effects |
| `wallkiln mcp` | Server for [AI assistants](ai-assistants.md), started by them |
| `wallkiln publish`, `release`, `release-key` | For those who run a [catalogue](../README.md#discover) |

## Settings file

`~/.config/wallkiln/config.toml` on Linux, `%APPDATA%\wallkiln\config.toml` on Windows. The window writes it, and you can change it
while WallKiln is closed. Every line is optional.

```toml
library = "/mnt/big/wallpapers"     # another folder for the library
catalogue = "https://example.com"   # another place for Discover
sound = false                       # play sounds of scenes and videos
sound_output = ""                   # empty: the default output
render_fps = 30                     # 30 or 60
render_size = 1920                  # longer side of rendered scenes, in pixels
hdr_glow = false                    # what costs more, as on Ultra: wide glow in HDR scenes, softer shadows and darker corners in 3D
smooth_edges = 0                    # MSAA for the edges of 3D models: 0 (off), 2, 4 or 8 samples a pixel
video_cache_gb = 2                  # rendered scenes may take this much
ai = false                          # AI assistants may use WallKiln
ai_folders = []                     # folders they may use
pause_on_battery = true
pause_on_lock = true
language = "en-AU"                 # en-AU, en-GB, en-US, es, it, zh, uk or ru
lights = false                      # the lights of devices follow the wallpaper, through OpenRGB
lights_screen = 0                   # the screen whose video or scene colours them, from 0
lights_brightness = 100             # percent
lights_boost = false                # stronger, brighter colours
lights_off = []                     # folders of wallpapers that leave the lights alone
covers_online = true                # fetch album covers a player names by an https address (Linux)
audio_device = ""                   # what spectrum wallpapers listen to; empty: the default output
audio_threshold = 0                 # percent; quieter sound is silence
paused = false                      # what `wallkiln pause` and the tray set
accent_from_wallpaper = false       # Plasma: the accent colour follows the wallpaper
lock_screen_from_wallpaper = false  # Plasma: the lock screen shows a picture of it

[playlist]
minutes = 30                        # a wallpaper stays this long; 0: until `wallkiln next`
shuffle = false                     # in any order
wallpapers = ["/home/me/.local/share/wallkiln/library/Lagoon"]
night = ["/home/me/.local/share/wallkiln/library/Vesper"]   # for the night

[playlist.daynight]
by = "sun"                          # off (one playlist), clock, sun or theme (of the system)
day = "07:00"                       # for clock
night = "19:00"
place = [-33.87, 151.21]            # for sun; without it the city of the time zone (Linux)

[[playlists]]                       # further playlists, by name; the keys of [playlist]
name = "Work"
minutes = 60
from_first = false                  # begin with the first wallpaper when opened and after login
intro = false                       # the first wallpaper at the start only
at_login = false                    # change after logging in
video_end = true                    # a video stays until it ends
wallpapers = ["/home/me/.local/share/wallkiln/library/Lagoon"]

[playlists.items."/home/me/.local/share/wallkiln/library/Lagoon"]
minutes = 5                         # its own time
preset = { schemecolor = "0.2 0.4 0.8" }   # values of its settings while this playlist shows it

[screen_playlists]                  # screens with a playlist of their own; "" is [playlist]
1 = "Work"

[[schedule]]                        # the first that fits counts
days = ["mon", "tue", "wed", "thu", "fri"]   # none: every day
from = "09:00"
to = "17:00"                        # the same as from: all day; earlier: over midnight
playlist = "Work"                   # or wallpaper = "/path"
screen = 1                          # only on the second display; none: on all

[[programs]]                        # while it runs the wallpapers pause
program = "blender"

[[programs]]                        # or another one is shown
program = "witcher3.exe"
wallpaper = "/home/me/.local/share/wallkiln/library/Lagoon"   # or playlist = "Work", or profile = "Evening"

[[programs]]
program = "konsole"
when = "focused"                    # running (if left out), focused, maximized, fullscreen
action = "keep"                     # keep, mute, pause (if left out), stop

[playback]                          # what is left out stays as shown here
focused = "keep"                    # keep, mute, pause, stop
maximized = "pause"
fullscreen = "pause"
battery = "pause"                   # left out: as pause_on_battery says; also in the power saving mode
tell_saving = true                  # a notification when they stop for it
busy = "still"                      # other programs need the computer: keep, slow, still
asleep = "keep"                     # the displays are switched off; not tried on real hardware
all_screens = false                 # a window counts for every screen
mute_for_audio = false              # silent while another program plays sound
audio_except = ["discord"]
fade_ms = 500                       # the sound fades out and in

[[hotkeys]]
action = "pause"                    # pause, mute, next, wallpaper, playlist, profile
keys = "Ctrl+Alt+P"                 # empty on Plasma: chosen in System Settings

[[hotkeys]]
action = "playlist"
target = "Work"                     # the playlist, the profile or the wallpaper folder
keys = "Meta+Shift+W"
```

## Folders

| What | Linux | Windows |
| --- | --- | --- |
| Settings | `~/.config/wallkiln` | `%APPDATA%\wallkiln` |
| Library, unless moved | `~/.local/share/wallkiln/library` | `%APPDATA%\wallkiln\library` |
| Catalogue of Discover | `~/.cache/wallkiln` | `%LOCALAPPDATA%\wallkiln` |

## A wallpaper's folder

Every wallpaper is a folder with a `project.json`:

```json
{
  "title": "My wallpaper",
  "type": "web",
  "file": "index.html",
  "preview": "preview.jpg",
  "general": {
    "properties": {
      "speed": { "type": "slider", "text": "Speed", "min": 0, "max": 200, "value": 50, "order": 1 },
      "tint": { "type": "color", "text": "Colour", "value": "1 0.33 0.07", "order": 2 }
    }
  }
}
```

`type` is `scene`, `video`, `web`, `image` or `application`. A page gets its settings the way Wallpaper Engine gives them:

```js
window.wallpaperPropertyListener = {
    applyUserProperties(p) { if (p.speed) speed = p.speed.value; },
};
```

`window.wallkilnLanguage` is the language WallKiln is set to: `en-AU`, `en-GB`, `en-US`, `es`, `it`, `zh`, `uk` or `ru`. Speak
English where it is missing. On Linux the window gets a `wallkilnlanguage` event when it changes, on Windows a page learns it when
it is set again.

A setting of the type `directory` lets the user choose a folder of pictures (`"fileType": "video"`: of videos). The page
then takes a file at a time with `window.wallpaperRequestRandomFileForProperty(name, (name, file) => ...)`, where every file comes
once before any comes again; with `"mode": "fetchall"` it is told of all of them through `userDirectoryFilesAddedOrChanged` and
`userDirectoryFilesRemoved` of its `wallpaperPropertyListener`, as in Wallpaper Engine. Put `file:///` before a file's name.

A page can colour the lights of the keyboard, the mouse and the case, as with Wallpaper Engine's LED plugin: it sets
`window.wallpaperPluginListener = { onPluginLoaded(name) { ... } }`, and once that is called with `"led"` it sends small pictures
with `window.wpPlugins.led.setAllDevicesByImageData(text, width, height)`, where `text` has a character for the red, the green and
the blue of every point, row after row. WallKiln spreads the picture over the lights through [OpenRGB](https://openrgb.org), which
must be running with its SDK server on, and only when **Settings → Lights follow the wallpaper** is on (`lights = true`).

The names of settings can come in several languages: `general.localization` of `project.json` maps a language (`en-us`, `ru-ru`,
`zh-chs`) to the texts of keys such as `ui_speed`, and a setting's `text` or a choice's `label` then holds the key.

`window.wallpaperRegisterAudioListener(f)` calls `f` with 128 numbers of the sound that is playing: 64 for the left side, then
64 for the right.

`window.wallkilnRegisterSystemListener(f)` calls `f` every second with how busy the computer is:

| Name | What it is |
|---|---|
| `cpu`, `cores` | per cent of all processors together, and a list with each of them |
| `cpuFrequency` | what the cores run at on average, in MHz |
| `cpuTemperature` | °C, on Linux only |
| `memory` | `{ used, total }` in bytes |
| `gpu`, `gpuMemory`, `gpuTemperature` | per cent, `{ used, total }` in bytes, °C; a card in the processor: of the memory it borrows |
| `network` | `{ received, sent }`, bytes in a second |
| `disk` | `{ read, written }`, bytes in a second, all drives together |
| `storage` | `{ used, total }` in bytes, of the drive with the user's folder |
| `battery` | `{ level, charging }`: per cent, and `true` while it charges |
| `uptime` | seconds since the computer was started |

What is not known is `null`: a battery the computer does not have, on Linux the graphics card with Intel's driver, on Windows the
temperature of a card that is part of the processor. Look first whether the function is there: other engines do not have it.
WallKiln 0.23 and older has it on Linux only, every two seconds, with `cpu`, `cores`, `memory` and `gpu`.

On Linux, `window.wallkilnFree` says how many pixels Plasma's panels cover at each side: `{ top, right, bottom, left }`. The
window gets a `wallkilnpanels` event when they change, and `screen.availHeight` and the like follow them.

A page that sets `window.wallkilnWantsKeys = true` gets `keydown` and `keyup` events while the desktop itself has the keyboard, that is
after a click on an empty place of it. Keys together with Ctrl, Alt or Meta, Esc, Tab, Delete and F1 to F12 are left out.

On Linux a page with a game can ask, on a click, for a window of its own over the whole screen, where the keyboard, the wheel and
the right button are its own too. `window.wallkilnPlay(query, data)` opens the page there with `?query`; `data` is an object that
becomes its `localStorage`. In that window `window.wallkilnWindow` is true, and `window.wallkilnQuit()` or Esc closes it. The page on
the desktop then gets what the window kept: `window.wallkilnPlayed(kept)`, with `null` when the window could not be opened.

The sources of the wallpapers in Discover are in [`demo/`](../demo).
