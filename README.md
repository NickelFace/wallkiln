# WallKiln

Live wallpapers for KDE Plasma 6 on Wayland and for Windows, written in Rust. It runs without Steam and can show
wallpapers you already have on disk, including ones made for Wallpaper Engine. On Linux it needs KDE Plasma 6:
other desktops are not supported.

This is a learning project and still early. It works on one machine (KDE Plasma 6, Wayland, two monitors)
and has not been tested elsewhere.

## What it does

- **Video wallpapers** through its own Plasma wallpaper plugin, so desktop icons stay visible. Playback
  pauses while a maximized or fullscreen window covers that monitor.
- **Animated scenes.** Image layers, effect shaders and particle systems from a `scene.pkg` are rendered
  headless with OpenGL and baked into a short looping video, which then plays like any other video.
- **Web wallpapers** in an embedded Chromium (QtWebEngine). Pages get no network access, the cursor and
  left button are passed through, and what a page saves stays on disk.
- **Different wallpapers per monitor.**
- **Import** of videos, pictures, GIFs, HTML pages, ZIP archives, `scene.pkg` files and folders into a
  library under `~/.local/share/wallkiln/library`.
- **Export** of one wallpaper, or of everything you pick with Ctrl+A or Ctrl+click, to ZIPs that WallKiln imports again, without your own paths. A scene can
  go as its rendered video.
- **A library window** (egui) with a tray icon, single instance and autostart.
- **A small widget for the desktop** (`plasma/org.wallkiln.widgets`): humidity, water counter, timer,
  music from a folder, open windows and installed games.

## Not done yet

Text other than the clock, scene scripts, effects driven by the mouse or by sound, some scene shaders,
sound in web wallpapers, and an editor. Run `wallkiln check <folder>` to see what a given wallpaper
needs.

## Build

You need Rust, ffmpeg, and for the web and widget parts the Qt 6 QML modules that come with Plasma
(QtWebEngine, QtMultimedia, KDE taskmanager).

```bash
cargo build --release
cargo test
./target/release/wallkiln gui
```

Other commands:

```bash
wallkiln run <folder or video>      # apply a wallpaper
wallkiln add <file or folder>       # import into the library
wallkiln export <folder> out.zip    # pack a wallpaper (--as-video for scenes)
wallkiln check <folder>             # what works for this wallpaper
wallkiln convert <scene> --out x.mp4
wallkiln tray                       # tray icon only
```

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

Not on Windows yet: web wallpapers, the clock overlay of Future Clock-like scenes, and the desktop widget.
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
