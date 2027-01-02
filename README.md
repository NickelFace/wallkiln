<p align="center"><img src="assets/wallkiln.svg" width="128" alt="WallKiln logo"></p>

# WallKiln

Live wallpapers for KDE Plasma 6 and Windows, without Steam. WallKiln plays videos, animated scenes and web pages
behind your desktop icons, and has an editor for making your own. It is free, open source and written in Rust.

<p align="center"><img src="docs/images/wallpapers.webp" width="800" alt="Eight of the wallpapers in Discover, running on a Plasma desktop"></p>

**[Download](https://github.com/NickelFace/wallkiln/releases)** for Kubuntu or Windows 10 and 11, or
**[try the wallpapers in your browser](https://wallkiln.maks.top)** first. Discover, inside the app, has 18 of them. They
were made for WallKiln and are free for any use (CC0). WallKiln can also show wallpapers you already have on disk,
including many made for Wallpaper Engine.

On Linux it needs KDE Plasma 6 on Wayland. Other desktops are not supported yet.

![The WallKiln library with the settings of the wallpaper Vesper](docs/images/library.jpg)

This is a learning project and still early. It is used on two machines: KDE Plasma 6 on Wayland with two monitors, and
Windows 10. Not every new part has been tried on both.

The [documentation](docs/README.md) ([по-русски](docs/README.ru.md)) has a list of [all functions](docs/features.md), a guide, the editor, code in wallpapers, AI assistants and the command line.

## What it does

- **Video wallpapers** through its own Plasma wallpaper plugin, so desktop icons stay visible. Playback
  pauses while a maximized or fullscreen window covers that monitor, on battery and on the lock screen. What happens then,
  and with another window in front, is yours to choose, as are rules for programs, silence while other programs are heard
  and keyboard shortcuts.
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
- **A page from the internet as a wallpaper** by its address (http or https), added only after you agree. It reads no files.
- **Scene scripts and text.** Scripts run in a sandbox with no files and no network. Scenes can show the
  time and the track that is playing, follow the mouse, take clicks and play their own sounds. Texts can have an
  outline, a shadow, a blur and a background.
- **Wallpaper settings.** The window shows the settings a wallpaper offers (switches, sliders, colours,
  choices, pictures, and what a button of the wallpaper opens) and keeps only what you change.
- **Different wallpapers per monitor.**
- **Import** of videos, pictures, GIFs, HTML pages, ZIP archives, `scene.pkg` files and folders into a
  library under `~/.local/share/wallkiln/library`, from the menu or dropped into the window. Favourites and folders of your
  own sort it.
- **Export** of one wallpaper, or of everything you pick with Ctrl+A or Ctrl+click, to ZIPs that WallKiln imports again, without your own paths. A scene can
  go as its rendered video.
- **An editor** for wallpapers of your own: pictures, text, clocks, shapes, particles and sound, with a timeline
  and [code](docs/scripting.md).
- **AI assistants** can choose and make wallpapers through MCP, if you turn that on.
- **Discover**: wallpapers to download, made for WallKiln and free to use (CC0). Their sources are in `demo/`.
- **A library window** (egui) with a tray icon, single instance and autostart.
- **Virtual desktops** (Plasma): each can have a wallpaper of its own.
- **Play in window**: a wallpaper in an ordinary window, for recording it (`wallkiln window`).
- **Accent colour and lock screen** (Plasma, off at first) can follow the wallpaper.
- **A small widget for the desktop** (`plasma/org.wallkiln.widgets`): humidity, water counter, timer,
  music from a folder, open windows and installed games.

## Not done yet

Videos, pictures, GIFs and web pages play on both systems. These parts are missing:

In scenes made for Wallpaper Engine:

- Some of what bones can do. Bones of pictures (puppet warp) and 3D models move, swing, and carry what is fixed to them.
  Left out are animations mixed by a state machine, ropes, blend shapes of 3D models without bones, and limbs that reach
  for a point in files from older versions of the editor, which do not store that point.
- Emojis that a font keeps as SVG, and scripts on `count` and `speed` of a layer's particles.
- Some particle steps. 52 kinds work. Particles do not hit pictures with bones: no wallpaper where they do was at hand.
- Cameras that are layers of the scene, animations shared by the whole scene and animations of one layer that are linked to
  each other work, but no wallpaper with one was at hand: how they are stored is partly a guess.
- In 3D scenes, layers that show what is behind them (`composelayer`) do not stand among the models: they lie flat on the picture.

Wallpapers that are programs (`.exe`, Wallpaper Engine's type "application") are not run on either system: a program can do
anything on the computer. The library shows them as not supported.

The desktop widget is a part of Plasma, so there is none on Windows.

`wallkiln check <folder>` says which of these a scene needs, apart from the lights.

## Install

Run `wallkiln doctor` after installing: it lists what WallKiln found and what is missing.

`wallkiln setup` installs what is missing, with apt on Debian and Ubuntu or pacman on Arch. Before it changes anything
it lists every package, what each is for and what is already here, and asks once. Then it installs them all with one
command, checks again and says what was installed. `--only-required` leaves out what WallKiln can work without, and
`--dry-run` only shows the list.

### Package

For Kubuntu with Plasma 6, download the `.deb` from [Releases](https://github.com/NickelFace/wallkiln/releases). It holds
the program, the live module, a menu entry and the icon. Install it from the folder you saved it in:

```bash
sudo apt install ./wallkiln_*_amd64.deb
wallkiln setup
wallkiln gui
```

For Windows 10 and 11, run `WallKiln-Setup-<version>.exe` from the same page. The file is not signed for Windows, so
SmartScreen may show a warning. `SHA256SUMS` next to it has the checksums.

To build the `.deb` yourself:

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
| mpv | `mpv` | placed sounds of 3D scenes (optional) |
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
wallkiln setup                      # install what is missing (apt or pacman), after asking once
wallkiln library                    # where the library is (--move-to <folder>: move it)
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
monitor (the `WorkerW` window Explorer makes for wallpapers) and shows the wallpaper in it:

| Wallpaper | On Windows |
| --- | --- |
| Video, picture, GIF | mpv, with the video's sound when Sound is on |
| Scene | rendered to a video loop as on Linux; a clock and the scene's own sounds play over it in a page; drawn live while its settings change |
| Scene that reacts to sound or the mouse | drawn live with OpenGL by `wallkiln live`, from the sound going to the speakers (WASAPI loopback) and the cursor; its video plays if that cannot start. Sounds that its scripts play are heard. A scene with sounds that no script plays shows its video with them |
| Web page | the WebView2 runtime, with the wallpaper's settings, the mouse, the sound spectrum and what the media controls show (title, artist, album art, playing or paused, position), files and folders you choose for it, and the lights through OpenRGB. No internet unless you allow it for that page |
| Preset whose wallpaper is missing | its own video, when it brought one |

- The installer (`WallKiln-Setup-<version>.exe`) brings `WebView2Loader.dll` and downloads `mpv.exe`
  and `ffmpeg.exe` when neither its folder nor `PATH` has a copy that works. An update leaves them as they
  are. Their versions and addresses are in `windows/installer/tools.iss`. Built by hand, put all three next
  to `wallkiln.exe`.
- `wallkiln.exe gui` opens the library. The first wallpaper you apply starts the tray process,
  which keeps the wallpapers on screen. It pauses a monitor while a maximized or fullscreen window covers
  it, and every monitor on battery and on the lock screen, unless Settings say otherwise.
- A web page sees only its own files. "Let this page use the internet" in its settings (or
  `wallkiln run FOLDER --allow-internet`) lets that one page reach https sites, in a browser profile of
  its own; the sites then see your address.
- Settings, Start at login adds the tray process to the `Run` key of the current user, and it
  restores the wallpapers at login.
- Wallpaper Engine wallpapers are found through the Steam path in the registry.
- Remove moves a library copy to the Recycle Bin.

Not on Windows yet: the desktop widget.

To build it from Linux with Docker:

```bash
windows/build.sh
```

`windows/build.sh --bundle` makes a single `wallkiln.exe` (about 150 MB) with mpv and ffmpeg inside, so
nothing has to be installed. It downloads both programs (needs `gh`, `curl` and `7z`), and they are
unpacked to `%LOCALAPPDATA%\wallkiln\bin` on first use. `WebView2Loader.dll` (from the
`webview2-com-sys` crate) still has to lie next to it. Anyone you pass that exe to also needs the
license and source information from `windows/THIRD-PARTY.txt`.

On Windows itself it builds with Rust and [llvm-mingw](https://github.com/mstorsjo/llvm-mingw):
`cargo build --release --target x86_64-pc-windows-gnullvm`; `.cargo/config.toml` picks its linker.

## Editor

The Create button opens an editor for wallpapers of your own (Edge on Windows, the default browser elsewhere; it
talks only to WallKiln on this computer). A wallpaper is made of layers: pictures, videos, text, clocks and dates,
shapes, particles (snow, rain, stars, fireflies, dust, bubbles), bars that follow the sound and music of your own. Layers can move,
follow the mouse and beat with the bass. On the timeline their place, size, turn, opacity and colour change with
keyframes. Start from a sample or your own file.

A layer can be cut to a shape or a picture, recoloured, and bent by water, shaking or wind, also in a part that you
paint with a brush. Particles can be your own picture and fly to the mouse or away from it. A layer can grow under the
mouse, show or hide another one with a click, and appear only at certain hours.

For everything else a layer can have code of its own, in JavaScript:

```js
function update() {
    thisLayer.rot += 30 * engine.frametime;
}
function cursorClick() { thisLayer.color = '#ffc24b'; }
```

It runs without files and network. [Code in a wallpaper](docs/scripting.md) has the whole list of what it can do, and
[The editor](docs/editor.md) the rest.

Edit in the details panel opens a wallpaper made there again; pictures and videos (MP4, WebM) open as a copy.
Scenes and other people's web pages cannot be edited. A layer marked "In settings" can be hidden, recoloured and
reworded in WallKiln without the editor.

```
wallkiln editor                      # a new wallpaper
wallkiln editor <wallpaper folder>   # change one
```

## AI assistants

`wallkiln mcp` is a server for the Model Context Protocol. The assistant's program starts it and talks to it through
standard input and output, so no port is opened for it. Turn it on in Settings, AI assistants. The text that connects an
assistant is there too:

```json
{ "mcpServers": { "wallkiln": { "command": "<path of wallkiln>", "args": ["mcp"], "env": { "WALLKILN_KEY": "<key from Settings>" } } } }
```

An assistant can list, apply and stop wallpapers, change their settings, import and export, and make wallpapers of
layers, with a picture of the design to look at. Files are read and written only in the folders you name. It cannot
start a wallpaper that is a program, give a page the internet, choose what a shortcut opens, or delete or overwrite
your wallpapers. [AI assistants](docs/ai-assistants.md) lists its tools.

## Discover

The Discover page lists wallpapers to download from the catalogue at `https://wallkiln.maks.top`. A download is compared
with its checksum before it is opened, programs are refused, and what is downloaded works without the internet. The list
is read when the page is opened. A newer WallKiln is looked for in its releases on GitHub, and
**Update** shows when there is one; Settings turns that off. Nothing about you is sent. `catalogue` in `config.toml` names
another catalogue.

A catalogue is a folder of plain files that any web server can serve:

```bash
wallkiln publish <wallpaper> --into <folder> --author <name> --license <license>   # put a wallpaper into it
wallkiln release WallKiln-Setup-<version>.exe --deb wallkiln_<version>_amd64.deb --into <folder> --key <secret key>    # and the newest WallKiln
```

A release is signed. WallKiln offers only updates signed with a key in `update-key.pub`, which is built into it, so
somebody who can write to the server still cannot make anybody install something. `wallkiln release-key` makes a key.

Both only prepare the folder; uploading its `v1` is up to you. Wallpapers from the Workshop and programs are refused.

## Presets

A Wallpaper Engine preset changes the settings of another wallpaper. When that one is neither in the library nor where
Steam keeps it, WallKiln uses one of its own in its place, if it has one: for a clock and for rings that move with
the sound. They are part of the preset, not wallpapers of the library. They were drawn anew, so the result is like the
original, not the same.

## Wallpapers and rights

WallKiln contains only the two stand-ins in `workshop/`, which were drawn for it and have its license. It
downloads only what you choose in Discover. Otherwise it only reads files already on your machine, and you are responsible for having the right to use them. Third-party wallpapers must not be
redistributed through this repository. The shader helper headers are written from scratch.

WallKiln is not affiliated with or endorsed by Wallpaper Engine, Valve or Steam.

## License

GPL-3.0-or-later, see [LICENSE](LICENSE).
