// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! main.rs — WallKiln entry point.
//!
//! # Subcommands
//!
//!   wallkiln run <PATH>                          Set a wallpaper on the desktop
//!   wallkiln convert <SRC> [--out <OUT.mp4>]     Render a scene into a video loop
//!   wallkiln check <PATH>                        Show what of a wallpaper is supported
//!   wallkiln screenshot <OUT> --wallpaper <DIR>  Save a frame of a scene as PNG
//!   wallkiln gui [--restore]                     Open the wallpaper library window

// On Windows the program is a window program, so starting it from the menu
// opens no console; `main` attaches to the console it was started from, if any.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[macro_use]
mod i18n;
mod address;
mod animate;
mod audio;
mod cast;
mod catalogue;
mod check;
mod clock;
mod compose;
mod config;
mod control;
mod daynight;
mod desktop;
#[cfg(target_os = "linux")]
mod desktop_look;
mod doctor;
mod duplicates;
mod ease;
mod editor;
mod emoji;
mod film;
mod fx;
mod grade;
mod gui;
mod hotkeys;
mod hush;
mod journal;
#[cfg(any(unix, windows))]
mod jukebox;
mod led;
mod light;
mod particles;
mod path;
mod pkg;
mod place;
#[cfg(target_os = "linux")]
mod plasma;
mod playback;
mod playlist;
mod programs;
mod remap;
#[cfg(target_os = "linux")]
mod rules;
mod setup;
mod swarm;
// On Windows the same calls show wallpapers through windows behind the desktop
// icons, so the rest of the program does not need to know which system it runs on.
mod library;
mod load;
mod mcp;
#[cfg_attr(windows, path = "win_media.rs")]
mod media;
mod model;
mod morph;
#[cfg(windows)]
#[path = "win_plasma.rs"]
mod plasma;
mod puppet;
#[cfg(target_os = "linux")]
mod saver;
mod script;
#[cfg_attr(windows, path = "win_shortcut.rs")]
mod shortcut;
mod showing;
mod skeleton;
mod sound;
mod standin;
mod storage;
mod support;
mod sway;
mod swing;
#[cfg_attr(windows, path = "win_system.rs")]
mod system;
mod tex;
mod text;
mod transition;
mod traymenu;
mod update;
mod video_cache;
mod we;
mod web;
#[cfg(windows)]
mod win;
#[cfg(windows)]
mod win_web;
mod window;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;

// ── CLI ───────────────────────────────────────────────────────────────────────

#[derive(Parser, Debug)]
#[command(
    name    = "wallkiln",
    version = env!("WALLKILN_VERSION"),
    about   = "WallKiln — live wallpapers for KDE Plasma 6 (Wayland) and Windows",
    long_about = None
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Set a wallpaper on the desktop: a wallpaper folder (with project.json) or a video file.
    Run {
        /// Wallpaper folder or video file
        path: PathBuf,
        /// Plasma screen number, starting at 0 (default: every screen)
        #[arg(long)]
        screen: Option<u32>,
        /// Part of a divided screen, starting at 1 (default: the whole screen, which is not divided any more then)
        #[arg(long, requires = "screen", value_parser = clap::value_parser!(u32).range(1..=place::MOST as i64))]
        part: Option<u32>,
        /// One wallpaper over all screens together instead of a copy on each.
        #[arg(long, conflicts_with = "screen")]
        span: bool,
        /// Only for one virtual desktop of Plasma, counted from 1; the screen must show a WallKiln wallpaper already
        #[cfg(target_os = "linux")]
        #[arg(long, conflicts_with_all = ["span", "part"], value_parser = clap::value_parser!(u32).range(1..))]
        desktop: Option<u32>,
        /// Let a web wallpaper (Windows) use the internet from now on
        #[arg(long)]
        allow_internet: bool,
    },

    /// Render a scene with its present settings and show the video wherever the
    /// scene is shown now (the window starts this after a setting changed).
    #[cfg(windows)]
    #[command(hide = true)]
    Refresh {
        /// The folder the user picked
        path: PathBuf,
    },

    /// Render a scene into a video loop.
    Convert {
        /// Scene folder (with project.json)
        src: PathBuf,
        /// Output .mp4. Without it the scene video is rendered into the cache,
        /// ready to be applied.
        #[arg(long, short)]
        out: Option<PathBuf>,
    },

    /// Analyse a wallpaper folder and report what of it is supported.
    Check {
        /// Path to a wallpaper folder
        path: PathBuf,
    },

    /// Draw a scene live into a shared frame file, for the Plasma plugin
    /// (it starts this itself), reacting to the sound that is playing.
    #[command(hide = true)]
    Live {
        /// Wallpaper Engine scene folder
        path: PathBuf,
        /// Frame file to write, under /dev/shm
        #[arg(long)]
        shm: Option<PathBuf>,
        /// On Windows: the wallpaper window of the tray to draw into
        #[arg(long)]
        window: Option<isize>,
    },

    /// Check what WallKiln needs on this computer and say what is missing.
    Doctor,

    /// Install what WallKiln needs with apt or pacman: lists the packages and
    /// why, asks once, installs them and says what came of it.
    Setup {
        /// Only what WallKiln cannot work without
        #[arg(long)]
        only_required: bool,
        /// Only list what would be installed
        #[arg(long)]
        dry_run: bool,
    },

    /// Print the words of a Plasma plugin in WallKiln's language, as JSON
    /// keyed by the English ones: `widgets` or `menu`.
    #[cfg(target_os = "linux")]
    #[command(hide = true)]
    Words { part: String },

    /// Open the wallpaper of a screen as a game, in a window over the whole
    /// screen, with its own menu (the desktop's menu starts this: Play).
    Play {
        /// A point of the screen, as x,y (default: the first screen with a wallpaper that moves)
        #[arg(long)]
        at: Option<String>,
        /// What the page is opened with, as after the ? of an address: it starts at once
        #[arg(long)]
        open: Option<String>,
        /// What the page keeps (localStorage), as JSON; waits, and tells it back on stderr
        #[arg(long, hide = true)]
        data: Option<String>,
    },

    /// Show a wallpaper in a window of its own, for recording it. The desktop stays as it is.
    Window {
        /// Wallpaper folder or video file
        path: PathBuf,
        /// Size of the picture in pixels of the display, as 1920x1080 (default: a window of 1280x720)
        #[arg(long, value_parser = window::size)]
        size: Option<(u32, u32)>,
        /// Let a web wallpaper (Windows) use the internet from now on
        #[arg(long)]
        allow_internet: bool,
    },

    /// Show the wallpapers over all windows until a key is pressed or the mouse moves.
    #[cfg(target_os = "linux")]
    Saver,

    /// Write the spectrum of the sound that is playing for a web wallpaper
    /// (the Plasma plugin starts this itself, when the page asks for it).
    #[command(hide = true)]
    Spectrum {
        /// File to write, under /dev/shm
        #[arg(long)]
        shm: PathBuf,
    },

    /// Write what the media player is playing for a web wallpaper, a line of
    /// JSON for every change (the Plasma plugin starts this itself).
    #[command(hide = true)]
    Media,

    /// Write how busy the computer is for a web wallpaper, a line of JSON
    /// every second (the Plasma plugin starts this itself).
    #[command(hide = true)]
    System,

    /// For the live module: show the pictures a web page sends on the lights of the devices, through OpenRGB.
    #[command(hide = true)]
    Led,

    /// Save a frame of a scene as PNG, then exit.
    Screenshot {
        /// Output PNG file path
        out: PathBuf,
        /// Wallpaper Engine scene folder
        #[arg(long)]
        wallpaper: PathBuf,
        /// Run the effects and save the frame at this second (without it: the still picture)
        #[arg(long)]
        time: Option<f32>,
    },

    /// Import a video, picture, GIF, page, ZIP, scene.pkg or folder.
    Add { path: PathBuf },

    /// Open the editor: make a wallpaper of layers, or change one made there,
    /// a picture or a video.
    Editor {
        /// Wallpaper folder to change (default: a new wallpaper)
        path: Option<PathBuf>,
        /// Open no window, print the address of the editor
        #[arg(long, hide = true)]
        print_url: bool,
        /// Bring a picture to life: rain on glass, moving clouds or water, depth
        #[arg(long, requires = "path")]
        alive: bool,
    },

    /// Serve an AI assistant over MCP, through standard input and output (the
    /// assistant's program starts this). Off until it is turned on in Settings.
    Mcp,

    /// Copy every Wallpaper Engine wallpaper (Workshop, bundled, your own) that
    /// the library does not have yet.
    ImportWallpaperEngine,

    /// Pack a wallpaper folder into a ZIP to pass on (your own paths are left out).
    Export {
        /// Wallpaper folder
        path: PathBuf,
        /// ZIP file to write (default: <folder name>.zip here)
        out: Option<PathBuf>,
        /// A scene goes as its rendered video instead of its files
        #[arg(long)]
        as_video: bool,
    },

    /// Show how much the rendered scene videos take; with --clean delete
    /// those no screen is showing.
    Cache {
        #[arg(long)]
        clean: bool,
    },

    /// Put a wallpaper into a folder laid out like the catalogue of Discover,
    /// to be uploaded. Nothing is sent anywhere.
    Publish {
        /// Wallpaper folder
        folder: PathBuf,
        /// The catalogue's folder; made when it is not there
        #[arg(long)]
        into: PathBuf,
        #[arg(long)]
        author: String,
        /// For example "CC BY 4.0"
        #[arg(long)]
        license: String,
        /// Its name in the catalogue: small letters, digits, dashes
        #[arg(long)]
        id: Option<String>,
        /// The author of a wallpaper not made in the editor allows it to be passed on
        #[arg(long)]
        permitted: bool,
    },

    /// Put a WallKiln-Setup-<version>.exe into the catalogue's folder as the newest
    /// version, to be uploaded. Nothing is sent anywhere.
    Release {
        setup: PathBuf,
        /// The package of the same version for Linux, which gets signed too
        #[arg(long)]
        deb: Option<PathBuf>,
        #[arg(long)]
        into: PathBuf,
        /// The file with the secret key (see `release-key`)
        #[arg(long)]
        key: PathBuf,
    },

    /// Make the key that signs releases. Keep the secret file to yourself, with a
    /// copy in a safe place: without it nobody gets updates any more.
    ReleaseKey {
        /// The new file for the secret key
        #[arg(long)]
        secret: PathBuf,
        /// The file for the public key, which is built into WallKiln
        #[arg(long)]
        public: PathBuf,
    },

    /// Show the end of the journal, where every WallKiln process writes what it did; --path only names the file.
    Log {
        /// How many of the last lines to show.
        #[arg(long, default_value_t = 80)]
        lines: usize,
        /// Only say where the journal is.
        #[arg(long)]
        path: bool,
    },

    /// Say where the library is, or move it to another folder.
    Library {
        /// The new folder. Copies are checked before the old ones go to the trash.
        #[arg(long)]
        move_to: Option<PathBuf>,
    },

    /// Pause every wallpaper until `wallkiln resume`.
    Pause {
        /// Pause when they play, play when they are paused: for a keyboard shortcut.
        #[arg(long)]
        toggle: bool,
    },

    /// Let the wallpapers play again after `wallkiln pause`.
    Resume,

    /// Turn the sound of wallpapers off.
    Mute {
        /// On when it is off, off when it is on: for a keyboard shortcut.
        #[arg(long)]
        toggle: bool,
    },

    /// Turn the sound of wallpapers on.
    Unmute,

    /// Show the next wallpaper of the playlist.
    Next {
        /// Only on this screen, counted from 0; otherwise every screen gets the following one.
        #[arg(long)]
        screen: Option<u32>,
    },

    /// Take a playlist and show it; without a name, list them.
    Playlist {
        /// Its name; "main" for the one without.
        name: Option<String>,
        /// Only on this screen, counted from 0; otherwise on every screen.
        #[arg(long)]
        screen: Option<u32>,
    },

    /// Divide a screen into parts, each with a wallpaper of its own (Plasma only).
    #[cfg(target_os = "linux")]
    Split {
        /// Columns x rows, no more than 4 parts: 2x1, 1x2, 3x1, 1x3, 2x2; 1x1 makes the screen whole again
        grid: String,
        /// Plasma screen number, starting at 0
        #[arg(long, default_value_t = 0)]
        screen: u32,
    },

    /// Read and change the settings of a wallpaper.
    Property {
        #[command(subcommand)]
        action: control::Property,
    },

    /// Say which wallpaper every screen shows.
    Current {
        /// As JSON
        #[arg(long)]
        json: bool,
    },

    /// Put back a profile kept in the window (Displays): which wallpaper was on which screen. Without a name: list them.
    Profile { name: Option<String> },

    /// Take the wallpapers off and put back what the desktop showed before.
    Stop {
        /// Only on this screen, counted from 0
        #[arg(long)]
        screen: Option<u32>,
        /// Only take the wallpaper of its own off this virtual desktop, counted from 1
        #[cfg(target_os = "linux")]
        #[arg(long)]
        desktop: Option<u32>,
    },

    /// The plugin of Plasma says which windows are in front, maximized or full screen, for the rules for programs.
    #[cfg(target_os = "linux")]
    #[command(hide = true)]
    WindowsSeen {
        /// The left top corner of the screen, as "1920,0"
        #[arg(allow_hyphen_values = true)]
        at: String,
        /// The windows as JSON
        windows: String,
    },

    /// Show the tray icon.
    Tray,

    /// Open the graphical wallpaper library picker.
    Gui {
        /// Re-apply the last-used wallpaper on startup (used for autostart).
        #[arg(long)]
        restore: bool,
        /// Open the window minimised (used for autostart).
        #[arg(long)]
        minimized: bool,
        /// Ask at once whether to install a newer version (from the notification).
        #[arg(long)]
        update: bool,
        /// Open the settings of playback (from a notification).
        #[arg(long, hide = true)]
        playback: bool,
        /// This version was just installed over another one.
        #[arg(long, hide = true)]
        updated: bool,
    },
}

// ── Entry point ───────────────────────────────────────────────────────────────

fn main() -> Result<()> {
    #[cfg(windows)]
    win::attach_console();
    journal::init();
    i18n::from_settings();

    // A double click in Explorer passes no command: open the window.
    let double_clicked = cfg!(windows) && std::env::args_os().len() == 1;
    let cli = if double_clicked { Cli::parse_from(["wallkiln", "gui"]) } else { Cli::parse() };

    match cli.command {
        Command::Run {
            path,
            screen,
            part,
            span,
            #[cfg(target_os = "linux")]
            desktop,
            allow_internet,
        } => {
            // Applied by hand: no playlist has its own values for it any more.
            if std::env::var_os(playlist::FROM_PLAYLIST).is_none() {
                we::set_playlist_values(&path, None);
            } else {
                #[cfg(target_os = "linux")]
                plasma::keep_desktops();
            }
            #[cfg(target_os = "linux")]
            if let Some(n) = desktop {
                plasma::set_target_desktop(n)?;
            }
            std::env::remove_var(playlist::FROM_PLAYLIST);
            plasma::set_chosen(&path);
            if span {
                plasma::span_screens();
            }
            if let Some(n) = screen {
                anyhow::ensure!(part.is_none() || plasma::can_split(), "only Plasma shows several wallpapers on one screen");
                plasma::set_target_screen(place::of(n, part.unwrap_or(0)));
            }
            // Bind the control socket so `wallkiln gui` can send stop/apply commands
            gui::start_daemon_socket();
            let is_video =
                path.is_file() && path.extension().is_some_and(|e| ["mp4", "webm", "mkv", "avi"].iter().any(|v| e.eq_ignore_ascii_case(v)));
            if is_video {
                run_video(&path, None)?;
            } else if path.join("project.json").is_file() {
                run_we_wallpaper(&path, allow_internet)?;
            } else {
                anyhow::bail!("{} is neither a wallpaper folder with project.json nor a video", path.display());
            }
            playlist::remember(&path);
        }

        #[cfg(windows)]
        Command::Refresh { path } => {
            plasma::only_refresh();
            run_we_wallpaper(&path, false)?
        }

        Command::Convert { src, out } => {
            let Some(out) = out else {
                match animate::prepare(&src)? {
                    Some(video) => println!("{}", video.display()),
                    None => anyhow::bail!("nothing moves in this scene"),
                }
                return Ok(());
            };
            // A scene converted to .mp4 is its animation, baked into a loop.
            anyhow::ensure!(out.extension().is_some_and(|e| e == "mp4"), "the output must be an .mp4 file");
            match animate::render(&src, &out, animate::SECONDS)? {
                Some(r) => {
                    println!("effects and particle systems: {}, skipped: {}", r.effects, r.skipped.len());
                    for why in &r.skipped {
                        println!("  skipped: {why}");
                    }
                }
                None => anyhow::bail!("nothing moves in this scene"),
            }
        }

        Command::Check { path } => {
            check::check_folder(&path);
        }

        #[cfg(unix)]
        Command::Live { path, shm, .. } => {
            let shm = shm.context("--shm is needed")?;
            animate::live(&path, &shm)?
        }
        #[cfg(windows)]
        Command::Live { path, window, .. } => animate::live_window(&path, window.context("--window is needed")?)?,
        #[cfg(target_os = "linux")]
        Command::Words { part } => match part.as_str() {
            "widgets" => println!("{}", plasma::widget_words()),
            "menu" => println!("{}", plasma::words()),
            other => anyhow::bail!("no words of {other}: widgets or menu"),
        },
        Command::Doctor => {
            if !doctor::run() {
                std::process::exit(1);
            }
        }
        Command::Setup { only_required, dry_run } => {
            if !setup::run(only_required, dry_run)? {
                std::process::exit(1);
            }
        }
        #[cfg(target_os = "linux")]
        Command::Play { at, open, data } => {
            let at = match at {
                Some(at) => {
                    let (x, y) = at.split_once(',').context("--at takes x,y")?;
                    Some((x.trim().parse()?, y.trim().parse()?))
                }
                None => None,
            };
            plasma::play(at, open.as_deref(), data.as_deref())?
        }
        #[cfg(target_os = "linux")]
        Command::Saver => {
            if let Some(mut child) = plasma::saver()? {
                child.wait()?;
            }
        }
        Command::Window { path, size, allow_internet } => window::open(&path, size, allow_internet)?,
        #[cfg(not(target_os = "linux"))]
        Command::Play { .. } => anyhow::bail!("games open in a window of their own only in KDE Plasma"),
        #[cfg(unix)]
        Command::Spectrum { shm } => audio::share(&shm)?,
        #[cfg(not(unix))]
        Command::Spectrum { .. } => anyhow::bail!("the spectrum is shared only in KDE Plasma"),
        #[cfg(target_os = "linux")]
        Command::Media => media::tell()?,
        #[cfg(not(target_os = "linux"))]
        Command::Media => anyhow::bail!("the media player is watched only in KDE Plasma"),
        Command::Led => led::tell()?,
        Command::System => system::tell()?,

        Command::Screenshot { out, wallpaper: folder, time } => {
            {
                if let Some(time) = time {
                    let report = animate::save_frame(&folder, time, &out)?;
                    // The clock is drawn by the plugin; save its description too.
                    let dir = out.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
                    if let Some(clock) = clock::overlay(&folder, &dir.canonicalize()?)? {
                        std::fs::write(out.with_extension("clock.json"), clock)?;
                    }
                    println!("effects: {}, skipped: {}", report.effects, report.skipped.len());
                    for s in &report.skipped {
                        println!("  skipped {s}");
                    }
                    return Ok(());
                }
                return compose::save_png(&folder, &out);
            }
        }

        Command::Add { path } => {
            let root = library::root().context("no data directory")?;
            let added = library::import(&path, &root)?;
            let removed = duplicates::clean(&root).unwrap_or_default();
            let mut shown: Vec<PathBuf> = Vec::new();
            for folder in added.into_iter().map(|f| duplicates::now_at(f, &removed)) {
                if !shown.contains(&folder) {
                    println!("{}", folder.display());
                    shown.push(folder);
                }
            }
            if !removed.is_empty() {
                eprintln!("duplicates put into the trash: {}", removed.len());
            }
        }

        Command::Editor { path, print_url, alive } => editor::run(path.as_deref(), print_url, alive)?,

        Command::Mcp => mcp::run()?,

        Command::ImportWallpaperEngine => {
            let root = library::root().context("no data directory")?;
            let report = library::import_wallpaper_engine(&root)?;
            for folder in &report.copied {
                println!("{}", folder.display());
            }
            for failure in &report.failed {
                eprintln!("skipped {failure}");
            }
            eprintln!("copied {}, already there {}, failed {}", report.copied.len(), report.already, report.failed.len());
        }

        Command::Export { path, out, as_video } => {
            let out = out.unwrap_or_else(|| {
                PathBuf::from(format!(
                    "{}.zip",
                    path.canonicalize()
                        .ok()
                        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                        .unwrap_or_else(|| "wallpaper".into())
                ))
            });
            let baked = library::export(&path, &out, as_video)?;
            if let Some(note) = library::rights_note(&path) {
                eprintln!("warning: {note}");
            }
            if library::has_music(&path) {
                eprintln!("It has music in it: pass it on only if you may.");
            }
            println!("{}{}", out.display(), if baked { " (scene as video)" } else { "" });
        }

        Command::Cache { clean } => {
            let (files, bytes) = animate::cache(clean)?;
            let what = if clean { "deleted" } else { "rendered videos" };
            println!("{what}: {files}, {:.1} MB", bytes as f64 / 1e6);
        }

        Command::Publish { folder, into, author, license, id, permitted } => {
            let item = catalogue::prepare(&folder, &into, &catalogue::About { author, license, id, permitted })?;
            println!("{} version {}, {:.1} MB, is ready in {}", item.id, item.version, item.bytes as f64 / 1e6, into.join("v1").display());
        }

        Command::ReleaseKey { secret, public } => {
            update::make_key(&secret, &public)?;
            println!("The secret key is in {}. Keep it to yourself, and a copy in a safe place.", secret.display());
        }

        Command::Release { setup, deb, into, key } => {
            let release = update::prepare(&setup, deb.as_deref(), &into, &key)?;
            if release.deb.is_none() {
                println!("Without --deb, WallKiln on Linux only opens the page of this version.");
            }
            println!("WallKiln {}, {:.1} MB, is ready in {}", release.version, release.bytes as f64 / 1e6, into.join("v1").display());
            println!(
                "Add {} to the release v{} on GitHub: WallKiln 0.10.3 and newer offer it then. Older ones read it from the catalogue.",
                into.join("v1").join("release.json").display(),
                release.version
            );
        }

        Command::Library { move_to } => {
            if let Some(to) = move_to {
                println!("{} wallpapers are in the new library", storage::move_library(&to)?);
            }
            println!("{}", library::root().context("no data directory")?.display());
        }

        Command::Log { lines, path } => {
            if !path {
                println!("{}", journal::tail(lines));
            }
            println!("{}", journal::file().display());
        }

        Command::Pause { toggle } => {
            let paused = playlist::set_paused((!toggle).then_some(true))?;
            println!("{}", if paused { "paused" } else { "playing" });
        }
        Command::Resume => {
            playlist::set_paused(Some(false))?;
            match programs::pausing() {
                Some(program) => println!("paused while {program} runs"),
                None => println!("playing"),
            }
        }
        Command::Mute { toggle } => {
            let muted = playlist::set_muted((!toggle).then_some(true))?;
            println!("{}", if muted { "sound off" } else { "sound on" });
        }
        Command::Unmute => {
            playlist::set_muted(Some(false))?;
            println!("sound on");
        }
        Command::Next { screen } => {
            for wallpaper in playlist::next(screen)? {
                println!("{}", wallpaper.display());
            }
        }

        Command::Playlist { name: Some(name), screen } => {
            for wallpaper in playlist::open(&name, screen)? {
                println!("{}", wallpaper.display());
            }
        }
        Command::Playlist { name: None, .. } => {
            let config = config::Config::load(&config::Config::system_path())?;
            for list in std::iter::once(&config.playlist).chain(&config.playlists) {
                let used = config.active_playlist == list.name || config.screen_playlists.values().any(|n| *n == list.name);
                let mark = if used { "*" } else { " " };
                println!("{mark} {} ({})", playlist::label(&list.name), list.wallpapers.len());
            }
        }

        #[cfg(target_os = "linux")]
        Command::Split { grid, screen } => {
            let wanted = place::Grid::read(&grid);
            anyhow::ensure!(
                wanted != place::Grid::WHOLE || grid == "1x1",
                "{grid} is not a way to divide a screen: try 2x1, 1x2, 3x1 or 2x2"
            );
            plasma::split(screen, wanted)?;
        }

        Command::Property { action } => control::property(action)?,
        Command::Current { json } => control::current(json)?,
        Command::Profile { name } => gui::profile(name.as_deref())?,
        #[cfg(target_os = "linux")]
        Command::Stop { screen, desktop: Some(n) } => {
            if plasma::clear_desktop(n, screen)? {
                println!("virtual desktop {n} shows the wallpaper of the screen again");
            } else {
                println!("virtual desktop {n} has no wallpaper of its own");
            }
        }
        Command::Stop { screen, .. } => control::stop(screen)?,

        #[cfg(target_os = "linux")]
        Command::WindowsSeen { at, windows } => programs::windows_seen(&at, &windows)?,

        Command::Tray => desktop::run_tray()?,

        Command::Gui { restore, minimized, update, playback, updated } => {
            gui::run_gui(restore, minimized, update, playback, updated)?;
        }
    }

    Ok(())
}

// ── Wallpaper runners ─────────────────────────────────────────────────────────

fn run_we_wallpaper(original: &std::path::Path, allow_internet: bool) -> Result<()> {
    let (path, _) = library::resolve_preset(original);
    let path = path.as_path();
    let project = library::read_project(path)?;
    let file = project["file"].as_str().map(str::to_owned);

    let we_type = library::project_kind(&project);
    match we_type.as_str() {
        // A preset whose wallpaper is not here: show what it brought itself.
        "" if project["dependency"].as_str().is_some_and(|d| !d.is_empty()) => {
            let id = project["dependency"].as_str().unwrap_or_default();
            match library::preset_video(path) {
                Some(video) => {
                    log::warn!("Workshop wallpaper {id}, which this preset is made from, is not here: playing the preset's own video");
                    run_video(&video, None)
                }
                None => anyhow::bail!(
                    "this is a preset of Workshop wallpaper {id}, which is not here; import that wallpaper (its folder or ZIP) too"
                ),
            }
        }
        "application" => {
            anyhow::bail!("this wallpaper is a program (.exe): WallKiln does not run those, as they can do anything on this computer")
        }
        "video" => {
            if let Some(vp) = file.as_deref().and_then(|f| library::inside(path, f)) {
                return run_video(&vp, clock::of_video(path, &project).as_deref());
            }
            for entry in std::fs::read_dir(path)?.flatten() {
                let p = entry.path();
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                if matches!(ext.as_str(), "mp4" | "webm" | "mkv") {
                    return run_video(&p, clock::of_video(path, &project).as_deref());
                }
            }
            anyhow::bail!("No video file found in WE folder {}", path.display());
        }
        // The scene reads the preset's values itself, from the folder picked.
        "scene" => {
            #[cfg(windows)]
            plasma::set_scene(original)?;
            match animate::apply_to_plasma(original) {
                Ok(true) => {
                    log::info!("Scene set as an animated wallpaper");
                    return Ok(());
                }
                Ok(false) => {}
                Err(e) => log::warn!("animation failed, using a still picture: {e:#}"),
            }
            if compose::apply_to_plasma(original)? {
                log::info!("Scene set as the wallpaper");
                return Ok(());
            }
            anyhow::bail!("{}", NEEDS_PLASMA)
        }
        "web" => {
            let (page, properties, internet) = web_page(original, path, file.as_deref(), allow_internet)?;
            #[cfg(windows)]
            let shown = plasma::apply_web_online(&page, &properties, internet)?;
            #[cfg(not(windows))]
            let (shown, _) = (plasma::apply_web(&page, &properties)?, internet);
            if !shown {
                anyhow::bail!("web wallpapers need KDE Plasma");
            }
            log::info!("Web page set as the wallpaper");
            Ok(())
        }
        "image" => {
            let file = file.context("project.json names no picture")?;
            let picture = library::inside(path, &file).context("the picture is missing or lies outside the wallpaper folder")?;
            if !plasma::is_plasma() {
                anyhow::bail!("picture wallpapers need KDE Plasma");
            }
            plasma::apply_image(&picture.canonicalize()?)?;
            log::info!("Picture set as the wallpaper");
            Ok(())
        }
        // Refuse instead of covering the desktop with a placeholder.
        other => anyhow::bail!("'{other}' wallpapers cannot be shown yet"),
    }
}

/// The page of a web wallpaper, copied for showing it: its file, the values of its settings, and whether it may
/// use the internet.
fn web_page(
    original: &std::path::Path,
    path: &std::path::Path,
    file: Option<&str>,
    allow_internet: bool,
) -> Result<(PathBuf, String, bool)> {
    // A page from the internet, which the user has to have agreed to.
    let address = address::of(path);
    if let Some(address) = &address {
        anyhow::ensure!(
            address::allowed(path, address),
            "this wallpaper loads {address} from the internet: apply it in the WallKiln window, which asks first"
        );
    }
    let properties = web::properties(original)?;
    let root = dirs::data_dir().context("no data directory")?.join("wallkiln/web");
    #[cfg(windows)]
    let internet = {
        if allow_internet {
            win::allow_internet(original, true)?;
        }
        address.is_some() || win::internet_allowed(original)
    };
    // In Plasma the guard decides it, for every page.
    #[cfg(not(windows))]
    let internet = {
        if allow_internet {
            log::warn!("--allow-internet works only on Windows");
        }
        plasma::web_guard_ready()
    };
    let page = web::prepare(path, file.unwrap_or("index.html"), &root, internet)?;
    if path != original {
        if let Err(e) = web::add_preset_files(original, &page, &root, internet) {
            log::warn!("the preset's own files are left out: {e:#}");
        }
    }
    Ok((page, properties, internet))
}

fn run_video(path: &std::path::Path, clock: Option<&str>) -> Result<()> {
    if plasma::apply_video(path, clock, None, None)? {
        log::info!("Video set as the wallpaper");
        return Ok(());
    }
    anyhow::bail!("{}", NEEDS_PLASMA)
}

/// What `run` says on a Linux desktop it cannot show wallpapers on.
const NEEDS_PLASMA: &str = "WallKiln shows wallpapers only in KDE Plasma 6 on Linux (and on Windows)";
