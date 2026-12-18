<p align="center"><img src="assets/wallkiln.svg" width="128" alt="WallKiln logo"></p>

# WallKiln

Live wallpapers for KDE Plasma 6 on Wayland and for Windows, written in Rust. It runs without Steam and can show
wallpapers you already have on disk, including ones made for Wallpaper Engine. On Linux it needs KDE Plasma 6:
other desktops are not supported.

This is a learning project and still early. It works on one machine (KDE Plasma 6, Wayland, two monitors)
and has not been tested elsewhere.

## What it does

- **Video wallpapers** through its own Plasma wallpaper plugin, so desktop icons stay visible. Playback
  pauses while a maximized or fullscreen window covers that monitor, on battery and on the lock screen
  (both can be switched off in Settings).
- **Animated scenes.** Image layers, effect shaders and particle systems from a `scene.pkg` are rendered
  headless with OpenGL and baked into a short looping video (30 or 60 fps, up to 3840 px), which then
  plays like any other video.
- **Live scenes.** With the `org.wallkiln.live` module, scenes that react to the sound that is playing
  or to the mouse (particles drawn to the cursor, camera parallax, pointer shaders) are drawn live in a
  separate process instead.
- **Web wallpapers** in an embedded Chromium (QtWebEngine). The cursor and left button are passed
  through, pages that ask for it get the sound spectrum, and what a page saves stays on disk. Pages reach
  the network (https and wss) only when the `org.wallkiln.web` guard is installed, which lets them read
  nothing on disk but their own copy and the files you chose; without it they stay offline.
- **Windows programs** (`"type": "application"`, such as the Sheep wallpaper). In Plasma they run
  through Wine on a hidden X server and are drawn by the live module, mouse included; they need `wine`
  and `Xvfb`. On Windows they run behind the desktop icons.
- **Scene scripts and text.** Scripts run in a sandbox with no files and no network. Scenes can show the
  time and the track that is playing, follow the mouse, take clicks and play their own sounds.
- **Wallpaper settings.** The window shows the settings a wallpaper offers (switches, sliders, colours,
  choices, pictures, and what a button of the wallpaper opens) and keeps only what you change.
- **Different wallpapers per monitor.**
- **Import** of videos, pictures, GIFs, HTML pages, ZIP archives, `scene.pkg` files and folders into a
  library under `~/.local/share/wallkiln/library`.
- **Export** of one wallpaper, or of everything you pick with Ctrl+A or Ctrl+click, to ZIPs that WallKiln imports again, without your own paths. A scene can
  go as its rendered video.
- **A library window** (egui) with a tray icon, single instance and autostart.
- **A small widget for the desktop** (`plasma/org.wallkiln.widgets`): humidity, water counter, timer,
  music from a folder, open windows and installed games.

## Not done yet

Some scene shaders and particle steps, scripts, media and sounds on Windows, and an editor. Web pages
get no internet access, on purpose. Run `wallkiln check <folder>` to see what a given wallpaper needs.

## Install

Run `wallkiln doctor` after installing: it lists what WallKiln found and what is missing.

### Package

On Kubuntu and other Debian-based systems with Plasma 6, build a `.deb` that holds the program, the
live module, a menu entry and the icon, then install it:

```bash
packaging/deb/build.sh
sudo apt install ./target/deb/wallkiln_*.deb
```

On Arch Linux, `packaging/arch/PKGBUILD` builds the same from git (`makepkg -si`). It has not been
built on Arch yet.

### From source

Build tools: Rust (cargo), and for the live module cmake, `qt6-base-dev` and `qt6-declarative-dev`.

At run time WallKiln needs, with Kubuntu package names:

| What | Package | For |
|------|---------|-----|
| KDE Plasma 6 session | `plasma-workspace` | showing wallpapers, pausing under full-screen windows |
| ffmpeg with libx264 | `ffmpeg` | rendering scenes, importing GIFs |
| qdbus6 | `qdbus-qt6` | telling Plasma which wallpaper to show |
| QtMultimedia QML | `qml6-module-qtmultimedia` | videos and sounds |
| Plasma 5 support QML | `qml6-module-org-kde-plasma-plasma5support` | pausing on battery and on the lock screen |
| QtWebEngine QML | `qml6-module-qtwebengine` | web wallpapers (optional) |
| pactl, parec | `pulseaudio-utils` | sound outputs, scenes and pages that react to sound (optional) |
| zip, unzip | `zip`, `unzip` | export and import of ZIP archives (optional) |
| kdialog | `kdialog` | file dialogs (optional) |
| gio | `libglib2.0-bin` | Remove sends library copies to the trash (optional) |

```bash
cargo build --release
cargo test
./target/release/wallkiln doctor
./target/release/wallkiln gui
```

The live module goes to `~/.local/lib/qt6/qml`, where WallKiln tells Plasma to look. Plasma needs one
restart after the first install. Rebuild it whenever you update WallKiln, because the frame file it
reads changes between versions.

```bash
live/install.sh
```

Other commands:

```bash
wallkiln run <folder or video>      # apply a wallpaper
wallkiln add <file or folder>       # import into the library
wallkiln export <folder> out.zip    # pack a wallpaper (--as-video for scenes)
wallkiln check <folder>             # what works for this wallpaper
wallkiln doctor                     # what WallKiln needs on this computer
wallkiln cache --clean              # delete rendered videos no screen shows
wallkiln convert <scene> --out x.mp4
wallkiln tray                       # tray icon only
```

How the Plasma wallpaper plugin, the live module and the widget work, and the keys `wallkiln` writes,
is described in [docs/plugins.md](docs/plugins.md).

Plasma caches plugin QML. After the plugin changes, apply a wallpaper once and run
`systemctl --user restart plasma-plasmashell`.

The widget installs with `kpackagetool6 -t Plasma/Applet -i plasma/org.wallkiln.widgets`.

## Windows

WallKiln also builds for Windows 10 and 11. There it puts a window behind the desktop icons on every
monitor (the `WorkerW` window Explorer makes for wallpapers) and plays the wallpaper in it with mpv.
Scenes are rendered to video the same way as on Linux.

- Put `mpv.exe` and `ffmpeg.exe` next to `wallkiln.exe`, or install them so they are on `PATH`.
  mpv plays the wallpapers; ffmpeg is needed to render scenes and to import GIFs.
- `wallkiln.exe gui` opens the library. The first wallpaper you apply starts the tray process,
  which keeps the wallpapers on screen and pauses a monitor while a maximized or fullscreen window covers it.
- Settings, Start at login adds the tray process to the `Run` key of the current user, and it
  restores the wallpapers at login.
- Wallpaper Engine wallpapers are found through the Steam path in the registry.

- Web wallpapers open in WebView2 (part of Windows 11 and of most Windows 10 installs; otherwise install
  the Microsoft Edge WebView2 Runtime). Pages that react to sound get the spectrum of what plays
  (WASAPI loopback); a page is hidden, and so stops drawing, while a window covers its monitor.
  They stay offline (no https), and do not yet see the media player or the mouse.

Not on Windows yet: the clock overlay of Future Clock-like scenes, the desktop widget, the mouse and the
media player for pages.
This port has been built and checked under Wine (scene rendering, the window, applying a wallpaper),
but not yet on a real Windows desktop.

To build it from Linux with Docker:

```bash
windows/build.sh
```

`windows/build.sh --bundle` makes a single `wallkiln.exe` (about 150 MB) with mpv and ffmpeg inside, so
nothing has to be installed. It downloads both programs (needs `gh`, `curl` and `7z`), and they are
unpacked to `%LOCALAPPDATA%\wallkiln\bin` on first use. Anyone you pass that exe to also needs the
license and source information from `windows/THIRD-PARTY.txt`.

## Wallpapers and rights

WallKiln contains no wallpapers and never downloads any. It only reads files already on your machine,
and you are responsible for having the right to use them. Third-party wallpapers must not be
redistributed through this repository. The shader helper headers are written from scratch.

WallKiln is not affiliated with or endorsed by Wallpaper Engine, Valve or Steam.

## License

GPL-3.0-or-later, see [LICENSE](LICENSE).
