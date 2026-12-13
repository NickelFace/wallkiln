// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! wallpaper.rs — The live wallpaper engine.
//!
//! Connects to Wayland, creates a wlr-layer-shell surface on every monitor,
//! attaches a wgpu render surface, and runs the animation loop.
//!
//! # Protocol overview
//!
//! Normal Wayland windows use *xdg-shell* and stack above each other.
//! Layer shell (`zwlr_layer_shell_v1`) lets us place a surface at a specific
//! compositor layer:
//!
//!   Overlay > Top > Normal windows > Bottom > **Background**  ← we use Background
//!
//! # KDE Plasma 6 note
//!
//! KDE Plasma 6 on Wayland does implement `zwlr_layer_shell_v1`, but its
//! plasmashell renders its own wallpaper/desktop above the Background layer.
//! To see WallKiln's layer, set KDE's wallpaper to a solid transparent colour,
//! or switch to `Layer::Bottom` (above Background, below windows).
//! A native Plasma wallpaper plugin is planned as the proper integration path.
//!
//! # Dispatch correctness
//!
//! Wayland events arrive on a socket.  `dispatch_pending` only processes events
//! already buffered in memory — it never reads the socket, so configure events
//! are never received if used in a wait loop.  `blocking_dispatch` reads from
//! the socket and blocks until at least one event is dispatched.
//! In the render loop we use `prepare_read()` + `dispatch_pending` for
//! non-blocking socket reads that don't stall rendering.

use anyhow::{bail, Context, Result};
use std::time::Instant;
use wayland_client::{
    protocol::{
        wl_compositor::WlCompositor,
        wl_output::{self, WlOutput},
        wl_registry,
        wl_surface::{self, WlSurface},
    },
    Connection, Dispatch, QueueHandle,
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{self, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, ZwlrLayerSurfaceV1},
};

use crate::{
    config::{Config, WallpaperKind},
    fullscreen::FullscreenDetector,
    scene::SceneRenderer,
    video::VideoPlayer,
};

// ── Helpers ───────────────────────────────────────────────────────────────────

fn proxy_ptr(proxy: &impl wayland_client::Proxy) -> usize {
    proxy.id().as_ptr() as usize
}

// ── Per-monitor state ─────────────────────────────────────────────────────────

struct OutputInfo {
    output: WlOutput,
    name:   String,
    width:  i32,
    height: i32,
    done:   bool,
}

struct MonitorSurface {
    wl_surface:    WlSurface,
    layer_surface: ZwlrLayerSurfaceV1,
    output_name:   String,
    surface_ptr:   usize,
    configured:    bool,
    width:         u32,
    height:        u32,
    wgpu_surface:  Option<wgpu::Surface<'static>>,
    surface_config: Option<wgpu::SurfaceConfiguration>,
}

// (video blit state removed — mpv now renders directly to the EGL surface via
//  the OpenGL render API; no CPU→GPU texture upload is needed)

// ── App state ─────────────────────────────────────────────────────────────────

pub struct WaylandState {
    // Wayland globals
    compositor:    Option<WlCompositor>,
    layer_shell:   Option<ZwlrLayerShellV1>,
    outputs:       Vec<OutputInfo>,
    display_ptr:   usize,

    // Layer surfaces
    surfaces:      Vec<MonitorSurface>,

    // Rendering
    wgpu_instance: Option<wgpu::Instance>,
    renderer:      Option<SceneRenderer>,

    // Video (mpv GL renderer — owns its own EGL context, no wgpu blit needed)
    video_player:  Option<VideoPlayer>,

    start_time:    Instant,

    // Control
    pub running:   bool,
    fullscreen:    FullscreenDetector,
    config:        Config,
}

unsafe impl Send for WaylandState {}
unsafe impl Sync for WaylandState {}

// ── Dispatch: wl_registry ─────────────────────────────────────────────────────

impl Dispatch<wl_registry::WlRegistry, ()> for WaylandState {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global { name, interface, version } = event {
            match interface.as_str() {
                "wl_compositor" => {
                    let ver = version.min(5);
                    state.compositor = Some(registry.bind(name, ver, qh, ()));
                    log::debug!("Bound wl_compositor v{ver}");
                }
                "zwlr_layer_shell_v1" => {
                    let ver = version.min(4);
                    state.layer_shell = Some(registry.bind(name, ver, qh, ()));
                    log::debug!("Bound zwlr_layer_shell_v1 v{ver}");
                }
                "wl_output" => {
                    let ver = version.clamp(2, 4);
                    let output: WlOutput = registry.bind(name, ver, qh, ());
                    state.outputs.push(OutputInfo {
                        output,
                        name:   String::new(),
                        width:  0,
                        height: 0,
                        done:   false,
                    });
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<WlCompositor, ()> for WaylandState {
    fn event(_: &mut Self, _: &WlCompositor,
             _: wayland_client::protocol::wl_compositor::Event,
             _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlSurface, ()> for WaylandState {
    fn event(_: &mut Self, _: &WlSurface, event: wl_surface::Event,
             _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let _ = event;
    }
}

impl Dispatch<WlOutput, ()> for WaylandState {
    fn event(state: &mut Self, output: &WlOutput, event: wl_output::Event,
             _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let Some(info) = state.outputs.iter_mut().find(|o| o.output == *output) else { return };
        match event {
            wl_output::Event::Mode { width, height, .. } => {
                info.width  = width;
                info.height = height;
            }
            wl_output::Event::Name { name } => {
                info.name = name;
            }
            wl_output::Event::Done => {
                info.done = true;
                log::info!("Output ready: {} {}×{}", info.name, info.width, info.height);
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwlrLayerShellV1, ()> for WaylandState {
    fn event(_: &mut Self, _: &ZwlrLayerShellV1, _: zwlr_layer_shell_v1::Event,
             _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for WaylandState {
    fn event(state: &mut Self, layer_surface: &ZwlrLayerSurfaceV1,
             event: zwlr_layer_surface_v1::Event,
             _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, width, height } => {
                // ACK is mandatory — if we skip it, the compositor ignores our surface.
                layer_surface.ack_configure(serial);

                if let Some(ms) = state.surfaces.iter_mut()
                    .find(|s| s.layer_surface == *layer_surface)
                {
                    ms.configured = true;
                    ms.width  = if width  == 0 { 1920 } else { width };
                    ms.height = if height == 0 { 1080 } else { height };
                    log::info!("Surface configured: {}×{}", ms.width, ms.height);
                    ms.wl_surface.commit();
                }
            }
            zwlr_layer_surface_v1::Event::Closed => {
                log::info!("Layer surface closed by compositor");
                state.running = false;
            }
            _ => {}
        }
    }
}

// ── Engine entry point ────────────────────────────────────────────────────────

pub fn run(config: Config) -> Result<()> {
    let conn = Connection::connect_to_env()
        .context("Could not connect to Wayland — run from a Wayland session")?;
    log::info!("Connected to Wayland");

    let display_ptr = conn.backend().display_ptr() as usize;

    let mut event_queue = conn.new_event_queue::<WaylandState>();
    let qh = event_queue.handle();

    let _registry = conn.display().get_registry(&qh, ());

    let mut state = WaylandState {
        compositor:    None,
        layer_shell:   None,
        outputs:       Vec::new(),
        display_ptr,
        surfaces:      Vec::new(),
        wgpu_instance: None,
        renderer:      None,
        video_player:  None,
        start_time:    Instant::now(),
        running:       true,
        fullscreen:    FullscreenDetector::new(),
        config,
    };

    // First roundtrip: fires all Global events, populates compositor / layer_shell / outputs.
    // `roundtrip` sends a wl_display.sync, waits for the compositor to reply,
    // and processes all events received in between — it reads the socket.
    event_queue.roundtrip(&mut state)?;

    if state.compositor.is_none() {
        bail!("Compositor does not provide wl_compositor");
    }
    if state.layer_shell.is_none() {
        bail!("Compositor does not support zwlr_layer_shell_v1.  \
               KDE Plasma 6 on Wayland should support this.");
    }

    // Second roundtrip: picks up wl_output name / mode / done events that the
    // compositor may have queued in response to our registry binding.
    event_queue.roundtrip(&mut state)?;

    // Create one layer surface per output
    if state.outputs.is_empty() {
        log::warn!("No wl_output found — creating surface on compositor-chosen output");
        create_layer_surface(&mut state, None, String::new(), &qh)?;
    } else {
        let outputs: Vec<(WlOutput, String)> = state.outputs.iter()
            .map(|o| (o.output.clone(), o.name.clone()))
            .collect();
        for (output, name) in outputs {
            create_layer_surface(&mut state, Some(&output), name, &qh)?;
        }
    }

    // Flush the initial commit so the compositor receives the layer surface creation.
    event_queue.flush().ok();

    // Wait for configure events on all layer surfaces.
    //
    // FIX: use blocking_dispatch instead of dispatch_pending.
    // dispatch_pending only processes events already in the buffer and never
    // reads the Wayland socket — the configure event would never arrive.
    // blocking_dispatch reads from the socket and blocks until at least one
    // event is dispatched per call, so the configure is received quickly.
    for _ in 0..100 {
        event_queue.blocking_dispatch(&mut state)?;
        if state.surfaces.iter().all(|s| s.configured) { break; }
    }

    if !state.surfaces.iter().any(|s| s.configured) {
        bail!("No layer surface received a configure event — is the compositor running?");
    }

    // Video uses EGL + mpv OpenGL render API (no wgpu surface needed).
    // Scene / image modes use wgpu.
    if matches!(&state.config.wallpaper, WallpaperKind::Video { .. }) {
        setup_video(&mut state)?;
    } else {
        setup_wgpu(&mut state)?;
    }

    // ── Main render loop ──────────────────────────────────────────────────────
    // A still picture only needs an occasional redraw.
    let fps = match state.config.wallpaper {
        WallpaperKind::Folder { .. } => 2,
        _ => state.config.fps.max(1),
    };
    let frame_ns     = 1_000_000_000u64 / fps as u64;
    let frame_target = std::time::Duration::from_nanos(frame_ns);
    let mut last_frame = Instant::now();

    log::info!("Render loop started at {} fps", state.config.fps);

    while state.running {
        // Read available events from the Wayland socket without blocking.
        //
        // prepare_read() locks the event queue for reading and returns a guard.
        // The guard's read() calls the underlying non-blocking socket read.
        // We still call dispatch_pending after to process any events found.
        if let Some(guard) = event_queue.prepare_read() {
            let _ = guard.read();
        }
        event_queue.dispatch_pending(&mut state)?;
        event_queue.flush().ok();

        let elapsed = last_frame.elapsed();
        if elapsed < frame_target {
            std::thread::sleep(frame_target.saturating_sub(elapsed).min(std::time::Duration::from_millis(50)));
            continue;
        }
        last_frame = Instant::now();

        if state.config.pause_on_fullscreen && state.fullscreen.any_fullscreen() {
            continue;
        }

        if let Err(e) = render_all(&mut state) {
            log::warn!("Render error: {e}");
        }
    }

    // Clean up video player before the event queue is dropped
    if let Some(mut vp) = state.video_player.take() {
        vp.stop();
    }

    log::info!("Wallpaper engine exiting");
    Ok(())
}

// ── Surface creation ──────────────────────────────────────────────────────────

fn create_layer_surface(
    state:  &mut WaylandState,
    output: Option<&WlOutput>,
    name:   String,
    qh:     &QueueHandle<WaylandState>,
) -> Result<()> {
    let (wl_surface, layer_surface) = {
        let compositor  = state.compositor.as_ref().context("no wl_compositor")?;
        let layer_shell = state.layer_shell.as_ref().context("no layer shell")?;

        let wl_surface = compositor.create_surface(qh, ());

        let layer_surface = layer_shell.get_layer_surface(
            &wl_surface,
            output,
            zwlr_layer_shell_v1::Layer::Background,
            "wallkiln".to_string(),
            qh,
            (),
        );

        // Stretch to fill the entire output.
        layer_surface.set_anchor(zwlr_layer_surface_v1::Anchor::all());
        layer_surface.set_size(0, 0);               // fill output
        layer_surface.set_exclusive_zone(-1);        // don't push panels aside
        layer_surface.set_keyboard_interactivity(
            zwlr_layer_surface_v1::KeyboardInteractivity::None,
        );

        (wl_surface, layer_surface)
    };

    let surface_ptr = proxy_ptr(&wl_surface);

    state.surfaces.push(MonitorSurface {
        surface_ptr,
        wl_surface,
        layer_surface,
        output_name:    name,
        configured:     false,
        width:          0,
        height:         0,
        wgpu_surface:   None,
        surface_config: None,
    });

    // Initial commit → asks the compositor to send a Configure event.
    state.surfaces.last().unwrap().wl_surface.commit();
    log::debug!("Layer surface created, waiting for configure…");
    Ok(())
}

// ── Video setup (EGL + mpv OpenGL renderer) ───────────────────────────────────

/// Create a VideoPlayer on the first configured layer shell surface.
///
/// mpv will render directly to that surface's EGL window via OpenGL, so no
/// wgpu surface is created for video mode.
fn setup_video(state: &mut WaylandState) -> Result<()> {
    let path = match &state.config.wallpaper {
        WallpaperKind::Video { path } => path.clone(),
        _ => return Ok(()),
    };

    let first = state.surfaces.iter().find(|s| s.configured)
        .context("no configured surface for video")?;

    let display_ptr = state.display_ptr      as *mut std::ffi::c_void;
    let surface_ptr = first.surface_ptr      as *mut std::ffi::c_void;
    let video_w     = first.width;
    let video_h     = first.height;

    state.video_player = match VideoPlayer::new_on_surface(
        &path, display_ptr, surface_ptr, video_w, video_h,
    ) {
        Ok(p)  => { log::info!("Video player started on EGL surface"); Some(p) }
        Err(e) => { log::error!("VideoPlayer::new_on_surface: {e}"); None }
    };
    Ok(())
}

// ── wgpu setup ────────────────────────────────────────────────────────────────

fn setup_wgpu(state: &mut WaylandState) -> Result<()> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN | wgpu::Backends::GL,
        ..Default::default()
    });

    let display_ptr = state.display_ptr as *mut std::ffi::c_void;

    let first = state.surfaces.iter().find(|s| s.configured)
        .context("no configured surface")?;
    let first_surface_ptr = first.surface_ptr as *mut std::ffi::c_void;

    let first_wgpu = unsafe { make_wgpu_surface(&instance, display_ptr, first_surface_ptr)? };

    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference:       wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface:     Some(&first_wgpu),
    }))
    .context("No GPU adapter compatible with the Wayland surface")?;

    log::info!("GPU adapter: {}", adapter.get_info().name);

    let (device, queue) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            required_features: wgpu::Features::empty(),
            required_limits:   wgpu::Limits::default(),
            ..Default::default()
        },
        None,
    ))
    .context("wgpu device creation failed")?;

    let caps   = first_wgpu.get_capabilities(&adapter);
    let format = caps.formats.iter()
        .find(|&&f| !f.is_srgb())
        .copied()
        .unwrap_or(caps.formats[0]);

    let scene = match &state.config.wallpaper {
        WallpaperKind::Scene { scene } => scene.clone(),
        WallpaperKind::Video { .. } | WallpaperKind::Folder { .. } => "gradient".to_string(),
    };

    let mut renderer = SceneRenderer::new(device, queue, format, &scene)
        .context("creating scene renderer")?;

    if let WallpaperKind::Folder { path } = &state.config.wallpaper {
        let composed = crate::compose::compose_folder(path)
            .with_context(|| format!("composing {}", path.display()))?;
        log::info!("Scene: {} layer(s) drawn, {} skipped", composed.drawn, composed.skipped.len());
        renderer.set_picture(format, &composed.image)?;
    }

    // Configure first wgpu surface
    {
        let ms = state.surfaces.iter_mut().find(|s| s.configured).unwrap();
        let cfg = make_config(&caps, format, ms.width, ms.height);
        first_wgpu.configure(&renderer.device, &cfg);
        ms.wgpu_surface  = Some(first_wgpu);
        ms.surface_config = Some(cfg);
    }

    // Configure remaining wgpu surfaces
    for ms in state.surfaces.iter_mut().filter(|s| s.configured && s.wgpu_surface.is_none()) {
        let sp = ms.surface_ptr as *mut std::ffi::c_void;
        match unsafe { make_wgpu_surface(&instance, display_ptr, sp) } {
            Ok(surf) => {
                let cfg = make_config(&caps, format, ms.width, ms.height);
                surf.configure(&renderer.device, &cfg);
                ms.wgpu_surface  = Some(surf);
                ms.surface_config = Some(cfg);
            }
            Err(e) => log::warn!("wgpu surface for '{}': {e}", ms.output_name),
        }
    }

    state.wgpu_instance = Some(instance);
    state.renderer      = Some(renderer);
    Ok(())
}

unsafe fn make_wgpu_surface(
    instance: &wgpu::Instance,
    display:  *mut std::ffi::c_void,
    surface:  *mut std::ffi::c_void,
) -> Result<wgpu::Surface<'static>> {
    use raw_window_handle::{
        RawDisplayHandle, RawWindowHandle,
        WaylandDisplayHandle, WaylandWindowHandle,
    };
    use std::ptr::NonNull;

    let s = instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
        raw_display_handle: RawDisplayHandle::Wayland(
            WaylandDisplayHandle::new(NonNull::new(display).context("null display")?)
        ),
        raw_window_handle: RawWindowHandle::Wayland(
            WaylandWindowHandle::new(NonNull::new(surface).context("null surface")?)
        ),
    })?;
    Ok(s)
}

fn make_config(
    caps:   &wgpu::SurfaceCapabilities,
    format: wgpu::TextureFormat,
    w:      u32,
    h:      u32,
) -> wgpu::SurfaceConfiguration {
    wgpu::SurfaceConfiguration {
        usage:         wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        width:         w.max(1),
        height:        h.max(1),
        present_mode:  wgpu::PresentMode::Fifo,
        alpha_mode:    caps.alpha_modes[0],
        view_formats:  vec![],
        desired_maximum_frame_latency: 2,
    }
}

// ── Per-frame rendering ───────────────────────────────────────────────────────

fn render_all(state: &mut WaylandState) -> Result<()> {
    // GL video mode: mpv renders directly to its EGL surface and calls
    // eglSwapBuffers internally.  Nothing else needed from the wgpu path.
    if let Some(player) = &mut state.video_player {
        player.render_frame();
        return Ok(());
    }

    // wgpu scene / image mode
    let time = state.start_time.elapsed().as_secs_f32();
    let renderer = match &state.renderer { Some(r) => r, None => return Ok(()) };

    for ms in &mut state.surfaces {
        let Some(surf) = &ms.wgpu_surface else { continue };

        let frame = match surf.get_current_texture() {
            Ok(f)  => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                if let Some(cfg) = &ms.surface_config {
                    surf.configure(&renderer.device, cfg);
                }
                continue;
            }
            Err(e) => { log::warn!("Surface error: {e}"); continue; }
        };

        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        renderer.render(&view, ms.width, ms.height, time)?;
        frame.present();
    }
    Ok(())
}
