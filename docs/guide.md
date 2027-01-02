# Using WallKiln

**English** · [Русский](guide.ru.md)

## First steps

1. Install WallKiln, see [Install](../README.md#install) for Linux and [Windows](../README.md#windows).
2. Open it from the menu. On Linux run `wallkiln setup` once in a terminal. It lists the packages
   WallKiln still needs and what each is for, asks once and installs them.
3. Get a wallpaper: **Discover** has some to download, **Import** takes your own files, **Create** opens the
   [editor](editor.md).
4. Pick it in the library and apply it.

WallKiln stays in the tray and keeps the wallpaper on screen when you close the window. **Stop** takes the wallpaper off, and the
one you had before comes back.

## Importing

Drop files or folders into the window, or use the **Import** menu.
**Import, File…** and **Folder…** copy into the library, so the original can be moved or deleted afterwards.

| What | Types |
| --- | --- |
| Video | MP4, WebM, MKV, MOV, AVI |
| Picture | PNG, JPEG, BMP, WebP, GIF |
| Web page | HTML file or a folder with one |
| Archive | ZIP, also one exported from WallKiln |
| Wallpaper Engine | `scene.pkg`, or a wallpaper folder with `project.json` |

**From Wallpaper Engine** copies every wallpaper you have there and the library does not. They then stay when Steam is gone.
You can also use them from Steam's folder without copying.

An archive or folder may have up to 4 GB and 20,000 files. What cannot be imported is named at the bottom of the window, and the
rest is imported.

### A page from the internet

**Import, Web address…** makes a wallpaper of a page that stays on its site. Only `http` and `https` addresses are taken, and
WallKiln asks before it adds one. A wallpaper with such an address that came from elsewhere, for example in a ZIP, is not
loaded until you apply it in the window and agree. It is marked **Online** in the library.

It differs from a page that is a wallpaper of its own:

- It is loaded from the internet each time, so it changes when the site changes and is empty without a connection. It is
  tried again every 30 seconds.
- The site sees your address, as with any browser.
- It cannot read files on your computer. It gets the sound spectrum, but not the track that is playing, not the keys, not the
  load of the computer and not the lights.
- A click may take it to other pages of the same site, not away from it.
- An `http` address is not encrypted: others on the network can see the page and change it. The window says so.

## Finding wallpapers in the library

The star on a card marks a favourite, and **Favourites** at the top shows only those. Folders are yours to make with
**All folders**: create, rename and delete them there, and put a wallpaper into one with a right click or in the panel on
the right. A wallpaper is in one folder at most. Folders and stars are settings of WallKiln: no file is moved, and deleting a
folder keeps its wallpapers.

**Delete** on the keyboard removes the selected wallpapers after the same question as **Remove**. They go to the trash.

## Kinds of wallpapers

- **Video and picture** are played or shown as they are.
- **Scene** comes from Wallpaper Engine. It is rendered to a short video the first time, which can take minutes. Scenes that
  react to sound or the mouse are drawn live. `wallkiln check <folder>` says which parts of a scene are not supported. More in
  [Scenes made for Wallpaper Engine](scenes.md).
- **Web page** runs in an embedded browser. A page in a folder sees only its own files. A page reaches the internet only when you allow it in its
  settings on Windows. On Linux see [Plasma plugins](plugins.md).
- **Program** (`.exe`) is not run: a program can do anything on the computer. The library shows it as not supported.

## Settings of a wallpaper

The panel on the right shows what a wallpaper lets you change: switches, sliders, colours, texts, files. A change is seen
on the desktop at once, except in rendered scenes, which are rendered again. **Reset** brings the original values back. Only what you changed is kept.

The panel is laid out as its author made it for Wallpaper Engine: groups that fold (closed until you open them), titles, lines, pictures and
notes in coloured boxes. A link in it asks first and shows its address, then opens in your browser. Pictures that a text loads from the
internet are not fetched.

**Save preset…** keeps the present values under a name of your own, for this wallpaper; pick the name in the list to bring them back, and
**Delete preset** forgets it.

A setting that is a picture in a scene also takes a video or an animated GIF, which then moves in the scene (without sound).

## How a wallpaper is shown

**Display**, in the panel on the right, says how the picked wallpaper is shown: fill, fit, stretch or centre and a shift, its volume, the speed of a
video or a scene, a limit of frames, colours of videos, pictures and web pages, and the mouse parallax of a scene. A change is seen at once. **Use for
all wallpapers** gives every wallpaper with nothing of its own the same alignment, volume, speed, frame limit and parallax.

## In a window

Right click a wallpaper and choose **Play in window**, or `wallkiln window <folder> --size 1920x1080`, to have it in an ordinary window,
for recording it with a program such as OBS. The desktop stays as it is. `--size` is in pixels of the display; without it the window is
1280x720, and it can be resized. It is shown with the settings of the wallpaper, and heard only while wallpaper sound is on. On Linux it
needs the live module (`live/install.sh`) and shows what a wallpaper in Plasma shows. On Windows videos and pictures play in mpv's own window,
a video has no clock there, and a scene does not follow the mouse.

## The accent colour and the lock screen

On Plasma two switches in **Settings** let the rest of the desktop follow the wallpaper of the first display. Both are off at first.

- **Accent colour from the wallpaper**: the accent colour of Plasma is taken from a frame of the wallpaper, its strongest hue. While it
  is on, Plasma's own "accent colour from wallpaper" is off. A colour you choose yourself is kept until the wallpaper changes.
- **Lock screen shows the wallpaper**: the lock screen gets a still picture of it. For a web page that is its preview picture.

Both work while the tray icon runs, and follow within a few seconds (a scene takes longer, its frame is drawn first). Turning a switch
off puts back what was there before, unless you have chosen something else in System Settings meanwhile, which then stays. In the
settings file they are `accent_from_wallpaper` and `lock_screen_from_wallpaper`. Windows has no such switches: it can take its accent
colour from the background by itself.

## A wallpaper for each virtual desktop

On Plasma a virtual desktop can have a wallpaper of its own. Apply a wallpaper to the screen first; it is what every desktop without one of
its own shows. Then right click another wallpaper, **Virtual desktops**, **Show on Desktop 2 only**, or
`wallkiln run <folder> --desktop 2` (with `--screen` for one screen). `wallkiln stop --desktop 2` takes it off again. The plugin of
Plasma switches when the desktop does, with the transition chosen in Settings; a scene or a web page starts anew each time, so a video is
the lightest. Applying a wallpaper to the screen ends the ones of the desktops; a playlist changes only the screen's and leaves them. Not on
a divided screen, nor under one wallpaper over all screens. A change of a wallpaper's settings reaches a desktop's own copy when you apply
it there again.

## Several monitors

With two monitors or more WallKiln opens with a map of them, **Your displays**. Each has its own buttons: change the wallpaper, turn
its sound off, take the wallpaper off. A click on the picture of a display chooses a wallpaper for it too: the library opens, and a
double click puts a wallpaper there.

At the top you choose the arrangement: a wallpaper for each display, the same one on all, or one across all. When you go back to
a wallpaper for each display, those from before return. **Profiles** keep which wallpaper is on which display under a name.

Untick **Show on start** if you do not want the map at every start. **Displays**, at the bottom of the window, opens it any time.

**One wallpaper across all displays** shows one wallpaper over all of them together, and each screen has its part. A wallpaper is cut to the
shape of all screens, so with two monitors side by side the top and the bottom of a usual one are missing. For a sharp scene
choose a larger **Settings → Scene size**.

## A display in parts

One display can show several wallpapers, which suits a wide monitor. It works with a single monitor too; it is on Linux only.

1. Open **Displays** and click **Split display** in the line **Additional** at the bottom.
2. Click the picture of how to divide it: two side by side, one above the other, three parts or four.
3. The wallpaper from before stays in the first part. Click an empty part to choose one for it.

Each part has the buttons of a display: change the wallpaper, sound, mirror, take the wallpaper off. The mouse plays with the part it is over, and the
menu of the desktop (right click) is for that part. The playlist gives each part a wallpaper of its own, and a profile remembers the parts.

To undo it click **Split display** again and choose **Whole**: the wallpaper of the first part that has one fills the display. Taking the wallpaper off the last
part brings back what was there before WallKiln. The same wallpaper on all displays, or one across all, ends the parts for that time; they return with a
wallpaper for each display.

## Transitions

**Settings → Transition** says how a new wallpaper takes the place of the old one, and for how many seconds. There are 27, from
a plain fade to burning paper, and **Random** takes another one each time. It works for every change: your own, the playlist and
the rules for programs. While wallpapers are paused or covered by a window they change at once.

On Windows the old wallpaper is cut away in pieces. Transitions that move or fade the whole picture look like a circle, a
mosaic or a wipe there.

## A display as in a mirror

In **Displays** the button with the two arrows turns the wallpaper of a display around, so that two displays side by side can
mirror each other. It is not for one wallpaper across all displays.

## Colours of a scene

Click a scene in the library. Below its own settings are **Colour filter** with 25 filters and their strength, and **Change the
colours** with brightness, contrast, saturation and hue. Then **Apply to desktop**. They work for scenes made for Wallpaper
Engine. For a picture or a video open the editor, which has colours for every layer.

## Playlist

Wallpapers can take turns. Right click a wallpaper and choose **Add to playlist**; do so for each one you want. Then
**Settings → Change the wallpaper** says how often: from every minute to once a day, in the order you added them or shuffled.
With several monitors every screen gets the following wallpaper of the list, so they differ.

The tray icon keeps the time, so the playlist works while it runs, with the window closed too. The time does not run while the
wallpapers are paused. **Next wallpaper** in the tray's menu, or `wallkiln next`, changes them at once, also when the playlist
is set to **Never**.

**Settings → Day and night** gives the night a playlist of its own. Choose how to tell them apart: two times of the day,
sunrise and sunset, or the light or dark theme of the system. Then right click wallpapers and choose **Add to day playlist** or
**Add to night playlist**. When the day or the night begins, its wallpapers come at once, also when **Change the wallpaper** is
set to **Never**. For the sun WallKiln takes the city of your time zone, or the latitude and longitude you enter. It does not
ask the internet. On Windows enter them yourself: until then the day is from 07:00 to 19:00.

### Several playlists and a schedule

**Settings → Playlists and schedule…** keeps further playlists with names of their own. Make one, then add wallpapers with
**Add** for the one selected in the library, or with a right click and **Playlists**. **Show on** puts a playlist on all screens
or on one, so each screen can have its own. Type another name and press **Rename**: the screens, the schedule, the rules for programs and the shortcuts keep to the playlist under its new name. The same from the tray's **Playlists**, or with `wallkiln playlist Work`
(`--screen 1` for the second screen, `wallkiln playlist main` to go back, `wallkiln playlist` to list them).

Every playlist has its own time and order, and may:

- **Always start with the first wallpaper** when it is opened and after logging in;
- treat the first wallpaper as an **introduction**, shown at the start only;
- **change at login** (this needs **Start at login**, as do the two above after logging in);
- **change when a video has played to its end**, instead of after the minutes (screens on one playlist change together,
  after the longest of their videos);
- give a wallpaper a time of its own, and with **Keep its settings** the values its settings have now.

The **schedule** shows a wallpaper or a playlist from one time to another on the days you choose. The first line that fits counts. With
several displays a line can be for one of them only; each display follows the first line that fits it.
Choosing a playlist yourself puts it before the schedule until its next line begins or ends. Outside all lines the playlists are
as usual; if they are empty, the scheduled wallpaper stays.

The length of a video is counted by the tray, so a pause by a maximised window, a locked screen or the battery is not taken off
it. With a wallpaper on two screens at once, the last values kept for it count on both.

The tray's menu also has **Pause wallpapers**. The same from a terminal or a keyboard shortcut of your desktop:
`wallkiln pause --toggle`, `wallkiln mute --toggle` and `wallkiln next` ([all commands](command-line.md)).

## Rules for programs

**Settings → Playback, rules and shortcuts…** has a list of rules. Choose a program that runs now or type the name of its file, then when the rule holds
(it runs, is in front, is maximized, is full screen) and what happens: the wallpaper keeps playing, falls silent, pauses, stops and frees its memory, or
another wallpaper, playlist or profile of yours is shown. When the rule ends, the wallpapers go on, or those from before come back. A wallpaper you chose
in the meantime stays.

The first rule of the list that holds on a screen counts there. A rule about a window holds on the screen of the window (or on all screens, if **A window
counts for** says so) and takes the place of what is set for windows in general, so **Keep playing** excepts a program from pausing. The tray icon looks
every three seconds, every second when a rule is about windows, so the rules work while it runs. Windows games in Wine or Proton go by the name of their
`.exe`.

## Keyboard shortcuts

Under **Keyboard shortcuts** in the same window, choose what a key does and type it, such as `Ctrl+Alt+P`. A letter or a digit needs Ctrl, Alt or Meta;
F1 to F12 may stand alone. On Plasma the actions are also in System Settings, Shortcuts, under WallKiln, and a key left empty here can be chosen there.
The button with ⌘ copies the command that does the same, for a shortcut of another desktop.

## Exporting

**Export** packs a wallpaper into a ZIP that WallKiln imports again. Ctrl+click or Ctrl+A picks several. Your own paths are left
out. A scene can go as its rendered video instead of its files.

You need the right to pass a wallpaper on. Wallpapers from the Steam Workshop belong to their authors.

## Discover

Discover lists wallpapers you can download from `https://wallkiln.maks.top`. All of them are CC0, free for any use. Each file is
compared with its checksum before it is opened. Nothing about you is sent.

A newer WallKiln comes from its releases on GitHub, not from there: see [Updates](#updates). It is installed only when its
signature fits the key built into WallKiln.

## Settings of WallKiln

| Setting | What it does |
| --- | --- |
| Language | Of the window, the tray and the editor: English (Australia, United Kingdom, United States), Spanish, Italian, Chinese, Ukrainian or Russian. The tray and an open editor change after they are opened again |
| Play sound | Sound of videos and scenes. Off at first |
| Sound output | Where it plays |
| Wallpapers listen to, Noise threshold | The output or microphone that moves spectrum wallpapers, and how loud sound has to be |
| Album covers from the internet | On Linux: fetch covers that a player such as Spotify names by an https address |
| Playback, rules and shortcuts | What the wallpapers do under other windows, on battery, on the lock screen, with the displays off and while other programs are heard; [rules for programs](#rules-for-programs) and [keys](#keyboard-shortcuts) |
| Scene smoothness, Scene size | How scenes are rendered: 30 or 60 fps, and the longer side in pixels |
| Scenes in Ultra quality | Wide glow in HDR scenes, softer shadows and darker corners in 3D scenes. Needs more from the graphics card. Off at first. See [Scenes](scenes.md) |
| Smooth edges in 3D scenes | Draws the edges of 3D models with 2, 4 or 8 samples a pixel. Needs more from the graphics card. Off at first |
| Keep rendered scenes | How much disk space their videos may take |
| Start at login | The wallpaper is back after a restart |
| Screensaver | After so many minutes without the mouse and the keyboard the wallpapers come before all windows, without sound of their own. Any key, click or move of the mouse ends it. It waits while a program keeps the screen on, such as a video player, and while the wallpapers are paused. It needs the tray icon, and on Linux a Wayland session. It does not lock the screen: that stays with the settings of the system |
| Transition | See [Transitions](#transitions) |
| Change the wallpaper | How often the wallpapers of the [playlist](#playlist) take turns, and whether shuffled |
| Day and night | One [playlist](#playlist), or one for the day and one for the night |
| Lights follow the wallpaper | Videos, scenes and web wallpapers made for it colour the lights of the keyboard, the mouse and the case, with their screen, brightness and stronger colours below it. Needs [OpenRGB](https://openrgb.org) running with its SDK server on (in OpenRGB: **SDK Server → Start Server**). Off unless you turn it on |
| Look for updates | Looks at WallKiln's releases on GitHub once an hour, from the tray and from the window. A newer one that is signed brings the **Update** button and, once for each version, a notification. See [Updates](#updates) |
| Library folder | Move the library to another disk. Copies are checked before the old ones go to the trash |
| Duplicates | Find wallpapers that are in the library twice, or in Steam too. After each download and import WallKiln itself puts second copies inside the library into the trash; copies of what Steam has are only listed here |
| AI assistants | See [AI assistants](ai-assistants.md) |

At first a wallpaper pauses while a maximized or full-screen window covers its monitor, on battery, in the power saving mode of the system and on the lock screen. While other programs need the processor or the graphics card it draws less often, or stands still ([how it works](features.md#staying-out-of-the-way-of-work)). What to do while the displays are switched off can be chosen too; at first nothing changes, and this condition has not been tried on real hardware.

## Updates

**Update**, at the right end of the top bar, is there when a newer version is. WallKiln downloads it, compares it with the
signed checksum, installs it and starts again. How it is installed depends on how you got WallKiln:

| Your WallKiln | What happens |
| --- | --- |
| Windows | It is downloaded in the background. A click restarts WallKiln into it; without one it goes in at the next login |
| The `.deb` package | apt installs the new package, and the system asks for the administrator's password |
| Your own copy, `~/.local/bin/wallkiln` | Its files are replaced without a password. The ones before are kept in `~/.local/share/wallkiln/previous-version` |
| Another copy, such as one of the AUR | The button opens the page of the release |

On Plasma the window then offers to restart Plasma, which still runs the part of the version before. WallKiln up to 0.14.0
only opens the page on Linux: install the next version by hand once.

## When something does not work

**Nothing is shown on Windows.** Run `wallkiln doctor` in a terminal. `mpv.exe` and `ffmpeg.exe` must
lie next to `wallkiln.exe` or be on `PATH`: if one is missing, run Setup again and it downloads it.
`WebView2Loader.dll` must lie next to `wallkiln.exe`, and the WebView2 runtime must be installed (Windows 11 has it).

**Windows warns about the installer.** The files are not signed with a certificate that Windows knows. Compare the file
with `SHA256SUMS` of the release.

**A scene looks wrong or parts are missing.** `wallkiln check <folder>` lists what is not supported. What is not done
yet is in the [README](../README.md#not-done-yet).

**The screen stays as it was on Plasma.** After an update Plasma may still use the old plugin. Run
`systemctl --user restart plasma-plasmashell`.

**The equaliser does not move.** It follows the sound that goes to the speakers. On Linux it needs `pactl` and `parec`.

Anything else: open an [issue](https://github.com/NickelFace/wallkiln/issues) and add what `wallkiln doctor` says.
