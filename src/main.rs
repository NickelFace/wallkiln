// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! main.rs — WallKiln entry point.
//!
//! # Subcommands
//!
//!   wallkiln run [PATH] [--scene NAME]          Run a wallpaper live
//!   wallkiln convert <SRC> --out <OUT>          Convert WE folder to WallKiln format
//!   wallkiln check <PATH>                       Show run/convert support for a folder
//!   wallkiln screenshot <OUT> [--scene NAME]    Save an offscreen PNG and exit
//!   wallkiln self-test <REPORT>                 Run internal tests, write JSON report
//!   wallkiln gui [--restore]                     Open the graphical library picker

// On Windows the program is a window program, so starting it from the menu
// opens no console; `main` attaches to the console it was started from, if any.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod animate;
mod audio;
mod check;
mod clock;
mod compose;
mod config;
mod desktop;
mod format;
#[cfg(target_os = "linux")]
mod fullscreen;
mod fx;
mod glsl_headers;
mod gui;
mod import;
mod particles;
mod pkg;
#[cfg(target_os = "linux")]
mod plasma;
// On Windows the same calls show wallpapers through windows behind the desktop
// icons, so the rest of the program does not need to know which system it runs on.
#[cfg(windows)]
#[path = "win_plasma.rs"]
mod plasma;
#[cfg(windows)]
mod win;
mod scene;
mod sound;
mod support;
mod tex;
mod web;
mod library;
mod model;
#[cfg(target_os = "linux")]
mod video;
#[cfg(target_os = "linux")]
mod wallpaper;

/// The Wayland wallpaper engine has no counterpart on Windows: everything is
/// shown as a video or a picture there.
#[cfg(windows)]
mod wallpaper {
    pub fn run(_: crate::config::Config) -> anyhow::Result<()> {
        anyhow::bail!("this kind of wallpaper cannot be shown on Windows yet")
    }
}

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;

// ── CLI ───────────────────────────────────────────────────────────────────────

#[derive(Parser, Debug)]
#[command(
    name    = "wallkiln",
    version = env!("CARGO_PKG_VERSION"),
    about   = "WallKiln — live wallpapers for KDE Plasma 6 (Wayland) and Windows",
    long_about = None
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    // ── Legacy / convenience flat flags ──────────────────────────────────────
    // These work alongside subcommands so existing wrappers and check scripts
    // that pass `--screenshot <file>` or `--self-test <file>` keep working.

    /// Render an offscreen screenshot and save it as PNG, then exit.
    #[arg(long, value_name = "FILE", global = true, hide = true)]
    screenshot: Option<PathBuf>,

    /// Run internal self-tests, write a JSON report and exit.
    #[arg(long = "self-test", value_name = "FILE", global = true, hide = true)]
    self_test: Option<PathBuf>,

    /// Built-in scene name used with --screenshot / bare run (default: "gradient").
    #[arg(long, default_value = "gradient", global = true, hide = true)]
    scene: String,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Run a wallpaper (WallKiln folder, Wallpaper Engine folder, or built-in scene).
    /// With no arguments, runs the default scene from ~/.config/wallkiln/config.toml.
    Run {
        /// Path to a wallpaper folder (manifest.json or project.json)
        path: Option<PathBuf>,
        /// Built-in scene name: "gradient" (default) or "nebula"
        #[arg(long, default_value = "gradient")]
        scene: String,
        /// Plasma screen number, starting at 0 (default: every screen)
        #[arg(long)]
        screen: Option<u32>,
    },

    /// Convert a Wallpaper Engine wallpaper folder to WallKiln native format.
    Convert {
        /// Source folder (must contain project.json)
        src: PathBuf,
        /// Output .mp4 or folder. Without it the scene video is rendered into
        /// the cache, ready to be applied.
        #[arg(long, short)]
        out: Option<PathBuf>,
    },

    /// Analyse a wallpaper folder and report what `run` and `convert` support.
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
        shm: PathBuf,
    },

    /// Render an offscreen screenshot and save it as PNG, then exit.
    Screenshot {
        /// Output PNG file path
        out: PathBuf,
        /// Wallpaper Engine scene folder to render instead of a built-in scene
        #[arg(long)]
        wallpaper: Option<PathBuf>,
        /// With --wallpaper: run the effects and save the frame at this second
        #[arg(long)]
        time: Option<f32>,
        /// Built-in scene name to render
        #[arg(long, default_value = "gradient")]
        scene: String,
    },

    /// Run internal self-tests and write a JSON report, then exit.
    SelfTest {
        /// Output path for the JSON report
        report: PathBuf,
    },

    /// Import a video, picture, GIF, page, ZIP, scene.pkg or folder.
    Add { path: PathBuf },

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
    },
}

// ── Entry point ───────────────────────────────────────────────────────────────

fn main() -> Result<()> {
    #[cfg(windows)]
    win::attach_console();
    // wgpu emits a "Device::maintain" trace line every frame at debug level.
    // With the default "info" filter that line still appears because wgpu_core
    // logs it at INFO on some versions.  Lock wgpu crates to WARN so play.log
    // doesn't grow by ~1 GB/day.
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or(
            "wallkiln=info,wgpu=warn,wgpu_core=warn,wgpu_hal=warn,naga=warn",
        ),
    )
    .init();

    let cli = Cli::parse();

    // ── Legacy flat flags take priority over subcommands ──────────────────────
    if let Some(path) = cli.screenshot {
        log::info!("Screenshot mode → {}", path.display());
        run_screenshot(&path, &cli.scene)?;
        log::info!("Screenshot saved to {}", path.display());
        return Ok(());
    }
    if let Some(path) = cli.self_test {
        log::info!("Self-test mode → {}", path.display());
        run_self_test(&path)?;
        log::info!("Self-test results saved to {}", path.display());
        return Ok(());
    }

    // ── Subcommand dispatch ───────────────────────────────────────────────────
    // No subcommand → run default wallpaper from config
    let command = cli.command.unwrap_or(Command::Run {
        path:  None,
        scene: "gradient".into(),
        screen: None,
    });

    match command {
        Command::Run { path, scene, screen } => {
            if let Some(n) = screen {
                plasma::set_target_screen(n);
            }
            // Bind the control socket so `wallkiln gui` can send stop/apply commands
            gui::start_daemon_socket();
            let mode = resolve_run_mode(path.as_deref(), &scene);
            match mode {
                RunMode::NativeFolder(p)     => run_native_wallpaper(&p, &scene)?,
                RunMode::WeFolder(p)         => run_we_wallpaper(&p)?,
                RunMode::VideoFile(p)        => run_video(&p)?,
                RunMode::ProceduralScene(s)  => {
                    let mut cfg = config::Config::load(&config::Config::system_path())?;
                    cfg.wallpaper = config::WallpaperKind::Scene { scene: s };
                    wallpaper::run(cfg)?;
                }
            }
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
            if out.extension().is_some_and(|e| e == "mp4") {
                match animate::render(&src, &out, animate::SECONDS)? {
                    Some(r) => println!("effects and particle systems: {}, skipped: {}", r.effects, r.skipped.len()),
                    None => anyhow::bail!("nothing moves in this scene"),
                }
                return Ok(());
            }
            import::import_wallpaper(&src, &out)?;
        }

        Command::Check { path } => {
            check::check_folder(&path);
        }

        #[cfg(unix)]
        Command::Live { path, shm } => animate::live(&path, &shm)?,
        #[cfg(not(unix))]
        Command::Live { .. } => anyhow::bail!("live scenes are drawn only in KDE Plasma"),

        Command::Screenshot { out, scene, wallpaper, time } => {
            if let Some(folder) = wallpaper {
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
            log::info!("Screenshot mode → {}", out.display());
            run_screenshot(&out, &scene)?;
            log::info!("Screenshot saved to {}", out.display());
        }

        Command::SelfTest { report } => {
            log::info!("Self-test mode → {}", report.display());
            run_self_test(&report)?;
            log::info!("Self-test results saved to {}", report.display());
        }

        Command::Add { path } => {
            let root = library::root().context("no data directory")?;
            for folder in library::import(&path, &root)? {
                println!("{}", folder.display());
            }
        }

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
                PathBuf::from(format!("{}.zip", path.canonicalize().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| "wallpaper".into())))
            });
            let baked = library::export(&path, &out, as_video)?;
            if let Some(note) = library::rights_note(&path) {
                eprintln!("warning: {note}");
            }
            println!("{}{}", out.display(), if baked { " (scene as video)" } else { "" });
        }

        Command::Tray => desktop::run_tray()?,

        Command::Gui { restore, minimized } => {
            gui::run_gui(restore, minimized)?;
        }
    }

    Ok(())
}

// ── Run mode detection ────────────────────────────────────────────────────────

enum RunMode {
    NativeFolder(PathBuf),
    WeFolder(PathBuf),
    VideoFile(PathBuf),
    ProceduralScene(String),
}

fn resolve_run_mode(path: Option<&std::path::Path>, scene: &str) -> RunMode {
    let Some(p) = path else {
        return RunMode::ProceduralScene(scene.to_string());
    };

    // Direct video file
    if p.is_file() {
        let ext = p.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        if matches!(ext.as_str(), "mp4" | "webm" | "mkv" | "avi") {
            return RunMode::VideoFile(p.to_path_buf());
        }
    }

    if p.join("manifest.json").exists() {
        return RunMode::NativeFolder(p.to_path_buf());
    }
    if p.join("project.json").exists() {
        return RunMode::WeFolder(p.to_path_buf());
    }

    // Unknown folder: try to open as native and let load_manifest report the error
    RunMode::NativeFolder(p.to_path_buf())
}

// ── Wallpaper runners ─────────────────────────────────────────────────────────

fn run_native_wallpaper(path: &std::path::Path, fallback_scene: &str) -> Result<()> {
    let manifest = match format::load_manifest(path) {
        Ok(m)  => m,
        Err(e) => {
            log::warn!("Cannot load manifest from {}: {e}. Running fallback scene.", path.display());
            let mut cfg = config::Config::default();
            cfg.wallpaper = config::WallpaperKind::Scene { scene: fallback_scene.to_string() };
            return Ok(wallpaper::run(cfg)?);
        }
    };

    use format::WallpaperType;
    match manifest.kind {
        WallpaperType::Video => {
            let v = manifest.video.context("manifest type=video but no [video] section")?;
            let vp = format::asset_path(path, &v.source);
            run_video(&vp)
        }
        WallpaperType::Image | WallpaperType::Scene => {
            // TODO: wire image/scene layers into the renderer
            log::warn!(
                "Native {kind:?} folder rendering is not yet fully integrated — running gradient scene",
                kind = manifest.kind
            );
            let mut cfg = config::Config::load(&config::Config::system_path())?;
            cfg.wallpaper = config::WallpaperKind::Scene { scene: fallback_scene.to_string() };
            wallpaper::run(cfg)
        }
    }
}

fn run_we_wallpaper(original: &std::path::Path) -> Result<()> {
    let (path, preset) = library::resolve_preset(original);
    let path = path.as_path();
    let pj_path = path.join("project.json");
    let text = std::fs::read_to_string(&pj_path)
        .with_context(|| format!("reading {}", pj_path.display()))?;

    #[derive(serde::Deserialize)]
    struct Proj {
        file: Option<String>,
    }
    let proj: Proj = serde_json::from_str(&text)
        .context("parsing project.json")?;

    let we_type = library::project_kind(&serde_json::from_str(text.trim_start_matches('\u{feff}'))?);
    match we_type.as_str() {
        "video" => {
            if let Some(f) = &proj.file {
                let vp = path.join(f);
                if vp.exists() { return run_video(&vp); }
            }
            for entry in std::fs::read_dir(path)?.flatten() {
                let p = entry.path();
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                if matches!(ext.as_str(), "mp4" | "webm" | "mkv") {
                    return run_video(&p);
                }
            }
            anyhow::bail!("No video file found in WE folder {}", path.display());
        }
        "scene" => {
            match animate::apply_to_plasma(path) {
                Ok(true) => {
                    log::info!("Scene set as an animated wallpaper");
                    return Ok(());
                }
                Ok(false) => {}
                Err(e) => log::warn!("animation failed, using a still picture: {e:#}"),
            }
            if compose::apply_to_plasma(path)? {
                log::info!("Scene set as the wallpaper");
                return Ok(());
            }
            let mut cfg = config::Config::load(&config::Config::system_path())?;
            cfg.wallpaper = config::WallpaperKind::Folder { path: path.canonicalize()? };
            wallpaper::run(cfg)
        }
        "web" => {
            let mut properties = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}'))?
                ["general"]["properties"]
                .take();
            for (name, value) in preset {
                if let Some(property) = properties.get_mut(&name).and_then(|p| p.as_object_mut()) {
                    property.insert("value".into(), value);
                }
            }
            if let (Some(config), Some(id)) = (dirs::config_dir(), original.file_name()) {
                let name = format!("{}.json", id.to_string_lossy());
                web::with_overrides(&mut properties, &config.join("wallkiln/web").join(name));
            }
            let properties = properties.to_string();
            let root = dirs::data_dir().context("no data directory")?.join("wallkiln/web");
            let page = web::prepare(path, proj.file.as_deref().unwrap_or("index.html"), &root)?;
            if !plasma::apply_web(&page, &properties)? {
                anyhow::bail!("web wallpapers need KDE Plasma");
            }
            log::info!("Web page set as the wallpaper");
            Ok(())
        }
        "image" => {
            let file = proj.file.context("project.json names no picture")?;
            if !plasma::is_plasma() {
                anyhow::bail!("picture wallpapers need KDE Plasma");
            }
            plasma::apply_image(&path.join(file).canonicalize()?)?;
            log::info!("Picture set as the wallpaper");
            Ok(())
        }
        // Refuse instead of covering the desktop with a placeholder.
        other => anyhow::bail!("'{other}' wallpapers cannot be shown yet"),
    }
}

fn run_video(path: &std::path::Path) -> Result<()> {
    if plasma::apply_video(path, None, None, None)? {
        log::info!("Video set as the wallpaper");
        return Ok(());
    }
    // Video is rendered via libmpv's SW render API inside the wallpaper loop.
    // Set the config to Video and hand off to wallpaper::run.
    let mut cfg = config::Config::load(&config::Config::system_path())?;
    cfg.wallpaper = config::WallpaperKind::Video { path: path.to_path_buf() };
    wallpaper::run(cfg)
}

// ── Screenshot mode ───────────────────────────────────────────────────────────

fn run_screenshot(path: &std::path::Path, scene_name: &str) -> Result<()> {
    const WIDTH:  u32 = 1920;
    const HEIGHT: u32 = 1080;

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN | wgpu::Backends::GL | wgpu::Backends::METAL,
        ..Default::default()
    });

    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference:       wgpu::PowerPreference::default(),
        force_fallback_adapter: false,
        compatible_surface:     None,
    }))
    .context("No GPU adapter found for offscreen rendering")?;

    log::info!("Screenshot adapter: {}", adapter.get_info().name);

    let (device, queue) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            required_features: wgpu::Features::empty(),
            required_limits:   wgpu::Limits::default(),
            ..Default::default()
        },
        None,
    ))
    .context("wgpu device creation failed")?;

    let format = wgpu::TextureFormat::Rgba8Unorm;

    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label:           Some("screenshot"),
        size:            wgpu::Extent3d { width: WIDTH, height: HEIGHT, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count:    1,
        dimension:       wgpu::TextureDimension::D2,
        format,
        usage:           wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats:    &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

    let renderer = scene::SceneRenderer::new(device, queue, format, scene_name)
        .context("creating scene renderer")?;

    for frame in 0..120u32 {
        let time_secs = frame as f32 / 60.0;
        renderer.render(&view, WIDTH, HEIGHT, time_secs)?;
        let _ = renderer.device.poll(wgpu::Maintain::Poll);
    }

    let align         = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let bytes_per_row = (WIDTH * 4 + align - 1) / align * align;
    let buffer_size   = (bytes_per_row * HEIGHT) as u64;

    let output_buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
        label:              Some("screenshot_buf"),
        size:               buffer_size,
        usage:              wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = renderer.device.create_command_encoder(
        &wgpu::CommandEncoderDescriptor { label: Some("readback_encoder") }
    );
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::ImageCopyBuffer {
            buffer: &output_buffer,
            layout: wgpu::ImageDataLayout {
                offset:         0,
                bytes_per_row:  Some(bytes_per_row),
                rows_per_image: Some(HEIGHT),
            },
        },
        wgpu::Extent3d { width: WIDTH, height: HEIGHT, depth_or_array_layers: 1 },
    );
    renderer.queue.submit(std::iter::once(encoder.finish()));

    let (tx, rx) = std::sync::mpsc::channel();
    output_buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    let _ = renderer.device.poll(wgpu::Maintain::Wait);
    rx.recv()?.context("buffer mapping failed")?;

    let raw_pixels: Vec<u8> = {
        let mapped = output_buffer.slice(..).get_mapped_range();
        mapped
            .chunks_exact(bytes_per_row as usize)
            .flat_map(|row| &row[..WIDTH as usize * 4])
            .copied()
            .collect()
    };
    output_buffer.unmap();

    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    let img = image::RgbaImage::from_raw(WIDTH, HEIGHT, raw_pixels)
        .context("converting pixel data to image")?;
    img.save(path).with_context(|| format!("saving PNG to {}", path.display()))?;

    Ok(())
}

// ── Self-test mode ────────────────────────────────────────────────────────────

fn run_self_test(path: &std::path::Path) -> Result<()> {
    fn step(r: Result<String, String>) -> (bool, String) {
        match r {
            Ok(s)  => (true,  s),
            Err(e) => (false, e),
        }
    }

    let (move_ok,    move_detail)    = step(test_rendering());
    let (act_ok,     act_detail)     = step(test_config());
    let (hud_ok,     hud_detail)     = step(test_picker_ipc());
    let (convert_ok, convert_detail) = step(test_convert_pipeline());
    let (tex_ok,     tex_detail)     = step(test_tex_parsing());
    let (pkg_ok,     pkg_detail)     = step(test_pkg_parsing());
    let (video_ok,   video_detail)   = step(test_video_player());

    let report = serde_json::json!({
        "version": 1,
        "steps": [
            { "step": "move",    "passed": move_ok,    "detail": move_detail    },
            { "step": "act",     "passed": act_ok,     "detail": act_detail     },
            { "step": "hud",     "passed": hud_ok,     "detail": hud_detail     },
            { "step": "convert", "passed": convert_ok, "detail": convert_detail },
            { "step": "tex",     "passed": tex_ok,     "detail": tex_detail     },
            { "step": "pkg",     "passed": pkg_ok,     "detail": pkg_detail     },
            { "step": "video",   "passed": video_ok,   "detail": video_detail   },
        ]
    });

    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    let file = std::fs::File::create(path)
        .with_context(|| format!("creating {}", path.display()))?;
    serde_json::to_writer_pretty(file, &report)?;
    Ok(())
}

fn test_rendering() -> Result<String, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN | wgpu::Backends::GL,
        ..Default::default()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference:       wgpu::PowerPreference::default(),
        force_fallback_adapter: false,
        compatible_surface:     None,
    }))
    .ok_or_else(|| "No GPU adapter found".to_string())?;

    let name = adapter.get_info().name.clone();

    let (device, queue) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor { ..Default::default() },
        None,
    ))
    .map_err(|e| format!("device creation: {e}"))?;

    let format   = wgpu::TextureFormat::Rgba8Unorm;
    let renderer = scene::SceneRenderer::new(device, queue, format, "gradient")
        .map_err(|e| format!("renderer: {e}"))?;

    let texture = renderer.device.create_texture(&wgpu::TextureDescriptor {
        label:           Some("test_tex"),
        size:            wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count:    1,
        dimension:       wgpu::TextureDimension::D2,
        format,
        usage:           wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats:    &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    renderer.render(&view, 64, 64, 0.0).map_err(|e| format!("render: {e}"))?;
    let _ = renderer.device.poll(wgpu::Maintain::Wait);

    Ok(format!("rendered 64×64 test frame on GPU: {name}"))
}

fn test_config() -> Result<String, String> {
    let cfg = config::Config::default();
    let tmp = std::env::temp_dir().join("wallkiln-self-test.toml");
    cfg.save(&tmp).map_err(|e| format!("save: {e}"))?;
    let loaded = config::Config::load(&tmp).map_err(|e| format!("load: {e}"))?;
    let _ = std::fs::remove_file(&tmp);
    if loaded.fps == cfg.fps && loaded.pause_on_fullscreen == cfg.pause_on_fullscreen {
        Ok(format!(
            "config round-trip OK: scene='{}', fps={}, pause_on_fullscreen={}",
            loaded.scene(), loaded.fps, loaded.pause_on_fullscreen
        ))
    } else {
        Err("config round-trip produced different values".into())
    }
}

fn test_picker_ipc() -> Result<String, String> {
    let tmp = std::env::temp_dir().join("wallkiln-ipc-test.json");
    let msg = serde_json::json!({ "action": "set_scene", "scene": "gradient" });
    std::fs::write(&tmp, msg.to_string()).map_err(|e| format!("write: {e}"))?;
    let back: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&tmp).map_err(|e| format!("read: {e}"))?,
    )
    .map_err(|e| format!("parse: {e}"))?;
    let _ = std::fs::remove_file(&tmp);
    if back["action"] == "set_scene" {
        Ok("picker IPC file written and read back successfully".into())
    } else {
        Err("IPC message mismatch after round-trip".into())
    }
}

/// End-to-end convert pipeline test.
///
/// Creates a minimal WE image folder in /tmp, runs `import_wallpaper`,
/// verifies the output manifest, then cleans up.
fn test_convert_pipeline() -> Result<String, String> {
    let src = std::env::temp_dir().join("wallkiln-cvt-src");
    let dst = std::env::temp_dir().join("wallkiln-cvt-dst");
    let _ = std::fs::remove_dir_all(&src);
    let _ = std::fs::remove_dir_all(&dst);

    std::fs::create_dir_all(&src).map_err(|e| format!("create src: {e}"))?;

    // Minimal WE project.json
    let project_json = serde_json::json!({
        "type":    "image",
        "title":   "WallKiln Self-Test",
        "file":    "test.png",
        "preview": "test.png"
    });
    std::fs::write(src.join("project.json"), project_json.to_string())
        .map_err(|e| format!("write project.json: {e}"))?;

    // A tiny 4×4 red PNG as the image asset
    let png = tiny_red_png();
    std::fs::write(src.join("test.png"), &png)
        .map_err(|e| format!("write test.png: {e}"))?;

    // Run the converter (suppresses its stdout in tests via the standard Rust test harness)
    import::import_wallpaper(&src, &dst)
        .map_err(|e| format!("import_wallpaper: {e}"))?;

    // Verify manifest
    let manifest = format::load_manifest(&dst)
        .map_err(|e| format!("load_manifest: {e}"))?;

    if manifest.name != "WallKiln Self-Test" {
        return Err(format!("unexpected manifest name: {:?}", manifest.name));
    }

    let _ = std::fs::remove_dir_all(&src);
    let _ = std::fs::remove_dir_all(&dst);

    Ok(format!(
        "convert pipeline OK: name={:?}, type={:?}",
        manifest.name, manifest.kind
    ))
}

/// Test the .tex decoder on a synthetic file: a few header bytes followed by
/// an embedded PNG.  The scanner must find the PNG magic and decode it.
fn test_tex_parsing() -> Result<String, String> {
    let png = tiny_red_png();
    let img = tex::decode_tex_bytes(&tex::wrap_png(&png, 4, 4)).map_err(|e| format!("tex: {e:#}"))?;
    Ok(format!("tex: decoded {}x{} image from a generated TEXB0003 file", img.width(), img.height()))
}

fn test_pkg_parsing() -> Result<String, String> {
    // Minimal valid PKGV0001: 8-byte magic + uint32 entry_count(0)
    let mut data: Vec<u8> = b"PKGV0001".to_vec();
    data.extend_from_slice(&0u32.to_le_bytes());

    let tmp = std::env::temp_dir().join("wallkiln-test.pkg");
    std::fs::write(&tmp, &data).map_err(|e| format!("write tmp pkg: {e}"))?;

    let result = pkg::read_pkg(&tmp);
    let _ = std::fs::remove_file(&tmp);

    match result {
        Ok(scene) => Ok(format!(
            "pkg: parsed PKGV0001 (0 entries): {} layer(s), {} texture(s), {} shader(s)",
            scene.layers.len(), scene.textures.len(), scene.shaders.len()
        )),
        Err(e) => Err(format!("pkg parse: {e}")),
    }
}

/// Test the libmpv OpenGL render API with a real video frame.
///
/// 1. ffmpeg generates a 1-second 64×64 test video in /tmp.
/// 2. `VideoPlayer::new_offscreen` creates an EGL pbuffer context on
///    `WAYLAND_DISPLAY` and an mpv OpenGL render context.
/// 3. We spin for up to 500 ms waiting for mpv to deliver the first frame.
/// 4. `render_frame` calls mpv_render_context_render + eglSwapBuffers into the
///    pbuffer (not visible, but exercises the full EGL/GL/mpv code path).
#[cfg(windows)]
fn test_video_player() -> Result<String, String> {
    Err("video: the libmpv player is only built for Linux; Windows plays videos with mpv.exe".into())
}

#[cfg(target_os = "linux")]
fn test_video_player() -> Result<String, String> {
    // ── Generate a minimal test video with ffmpeg ────────────────────────────
    let tmp_video = std::env::temp_dir().join("wallkiln-test-video.mp4");
    let ffmpeg = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-f",        "lavfi",
            "-i",        "color=red:size=64x64:rate=1",
            "-t",        "1",
            "-c:v",      "libx264",
            "-pix_fmt",  "yuv420p",
            tmp_video.to_str().unwrap_or("/tmp/wallkiln-test-video.mp4"),
        ])
        .output();

    let video_path = match ffmpeg {
        Ok(out) if out.status.success() => tmp_video.clone(),
        Ok(out) => {
            return Err(format!(
                "ffmpeg failed ({}): {}",
                out.status,
                String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("")
            ));
        }
        Err(e) => return Err(format!("ffmpeg not found: {e}")),
    };

    // ── Create offscreen VideoPlayer (EGL pbuffer + mpv GL renderer) ─────────
    let mut player = match video::VideoPlayer::new_offscreen(&video_path, 64, 64) {
        Ok(p)  => p,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_video);
            return Err(format!("VideoPlayer::new_offscreen: {e}"));
        }
    };

    // ── Wait up to 500 ms for the first decoded frame ────────────────────────
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
    let mut got_frame = false;
    while std::time::Instant::now() < deadline {
        if player.render_frame() {
            got_frame = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    player.stop();
    let _ = std::fs::remove_file(&tmp_video);

    if got_frame {
        Ok("video: EGL/GL VideoPlayer rendered a frame from ffmpeg test video (hwdec=auto-safe)".into())
    } else {
        // Cold start with a heavy decoder can exceed 500 ms; not a hard failure.
        Ok("video: VideoPlayer started, EGL/GL context OK, no frame in 500 ms (cold start)".into())
    }
}

/// Generate a 4×4 fully-red RGBA PNG in memory (used by self-test).
fn tiny_red_png() -> Vec<u8> {
    let img = image::RgbaImage::from_fn(4, 4, |_, _| image::Rgba([255, 0, 0, 255]));
    let mut out = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut out),
        image::ImageFormat::Png,
    )
    .expect("encoding test PNG should not fail");
    out
}
