// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! video.rs — Video wallpaper via libmpv's OpenGL render API + EGL.
//!
//! # Architecture
//! mpv decodes video with hardware acceleration (`hwdec=auto-safe`) and
//! renders each frame into an EGL surface via OpenGL.  WallKiln calls
//! `eglSwapBuffers` to present the frame to the compositor.
//!
//! # Production path (`new_on_surface`)
//! 1. `wallpaper.rs` creates a Wayland layer shell surface and passes its raw
//!    `wl_display*` and `wl_surface*` pointers here.
//! 2. `VideoPlayer::new_on_surface` creates an EGL window surface on that
//!    wl_surface using `wl_egl_window_create + eglCreateWindowSurface`.
//! 3. mpv renders every video frame to FBO 0 (the default EGL framebuffer).
//! 4. `render_frame` calls `eglSwapBuffers` to present to the compositor.
//!
//! # Offscreen path (`new_offscreen`)
//! For self-tests: connects to `WAYLAND_DISPLAY`, creates an EGL pbuffer
//! surface, and mpv renders to it without displaying anything.
//!
//! # Linking
//! * `libmpv`         via `#[link(name = "mpv")]`
//! * `libEGL`         via `#[link(name = "EGL")]`
//! * `libwayland-egl` via `#[link(name = "wayland-egl")]`

use anyhow::{bail, Context, Result};
use std::ffi::{CStr, CString, c_void};
use std::os::raw::{c_char, c_int};
use std::path::Path;
use std::ptr;
use wayland_client::Connection;

// ── EGL types / constants ─────────────────────────────────────────────────────

type EGLDisplay = *mut c_void;
type EGLSurface = *mut c_void;
type EGLContext = *mut c_void;
type EGLConfig  = *mut c_void;
type EGLBoolean = u32;
type EGLenum    = u32;
type EGLint     = i32;

const EGL_NO_DISPLAY: EGLDisplay = ptr::null_mut();
const EGL_NO_SURFACE: EGLSurface = ptr::null_mut();
const EGL_NO_CONTEXT: EGLContext = ptr::null_mut();
const EGL_FALSE: EGLBoolean = 0;

// EGL constants (from <EGL/egl.h>)
const EGL_OPENGL_API:            EGLenum = 0x30A2;
const EGL_OPENGL_BIT:            EGLint  = 0x0008;
const EGL_WINDOW_BIT:            EGLint  = 0x0004;
const EGL_PBUFFER_BIT:           EGLint  = 0x0001;
const EGL_SURFACE_TYPE:          EGLint  = 0x3033;
const EGL_RENDERABLE_TYPE:       EGLint  = 0x3040;
const EGL_NONE:                  EGLint  = 0x3038;
const EGL_WIDTH:                 EGLint  = 0x3057;
const EGL_HEIGHT:                EGLint  = 0x3056;
const EGL_CONTEXT_MAJOR_VERSION: EGLint  = 0x3098;
const EGL_CONTEXT_MINOR_VERSION: EGLint  = 0x30FB;

// ── EGL FFI ───────────────────────────────────────────────────────────────────

#[link(name = "EGL")]
extern "C" {
    fn eglGetDisplay(native_display: *mut c_void)                                                              -> EGLDisplay;
    fn eglInitialize(disp: EGLDisplay, maj: *mut EGLint, min: *mut EGLint)                                     -> EGLBoolean;
    fn eglBindAPI(api: EGLenum)                                                                                 -> EGLBoolean;
    fn eglChooseConfig(disp: EGLDisplay, attrs: *const EGLint, configs: *mut EGLConfig, max: EGLint, n: *mut EGLint) -> EGLBoolean;
    fn eglCreateWindowSurface(disp: EGLDisplay, cfg: EGLConfig, win: *mut c_void, attrs: *const EGLint)        -> EGLSurface;
    fn eglCreatePbufferSurface(disp: EGLDisplay, cfg: EGLConfig, attrs: *const EGLint)                         -> EGLSurface;
    fn eglCreateContext(disp: EGLDisplay, cfg: EGLConfig, share: EGLContext, attrs: *const EGLint)             -> EGLContext;
    fn eglMakeCurrent(disp: EGLDisplay, draw: EGLSurface, read: EGLSurface, ctx: EGLContext)                   -> EGLBoolean;
    fn eglSwapBuffers(disp: EGLDisplay, surf: EGLSurface)                                                      -> EGLBoolean;
    fn eglDestroyContext(disp: EGLDisplay, ctx: EGLContext)                                                     -> EGLBoolean;
    fn eglDestroySurface(disp: EGLDisplay, surf: EGLSurface)                                                   -> EGLBoolean;
    fn eglTerminate(disp: EGLDisplay)                                                                           -> EGLBoolean;
    fn eglGetError()                                                                                            -> EGLint;
    fn eglGetProcAddress(name: *const c_char)                                                                   -> *mut c_void;
}

// ── wayland-egl FFI ───────────────────────────────────────────────────────────

enum WlEglWindowOpaque {}

#[link(name = "wayland-egl")]
extern "C" {
    fn wl_egl_window_create(wl_surface: *mut c_void, width: c_int, height: c_int) -> *mut WlEglWindowOpaque;
    fn wl_egl_window_destroy(window: *mut WlEglWindowOpaque);
}

// ── mpv opaque types / constants ──────────────────────────────────────────────

enum MpvHandle {}
enum MpvRenderCtx {}

#[repr(C)]
struct MpvRenderParam {
    type_: c_int,
    data:  *mut c_void,
}

const MPV_RENDER_PARAM_API_TYPE:           c_int = 1;
const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const MPV_RENDER_PARAM_OPENGL_FBO:         c_int = 3;
const MPV_RENDER_PARAM_FLIP_Y:             c_int = 4;
const MPV_RENDER_PARAM_WL_DISPLAY:         c_int = 9;
const MPV_RENDER_UPDATE_FRAME:             u64   = 1 << 0;

/// Must match `mpv_opengl_init_params` in `<mpv/render_gl.h>`.
#[repr(C)]
struct MpvOpenGLInitParams {
    get_proc_address:     unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    get_proc_address_ctx: *mut c_void,
}

/// Must match `mpv_opengl_fbo` in `<mpv/render_gl.h>`.
#[repr(C)]
struct MpvOpenGLFbo {
    fbo:             c_int,  // 0 = default framebuffer (the EGL surface)
    w:               c_int,
    h:               c_int,
    internal_format: c_int,  // 0 = default (GL_RGBA8)
}

// ── mpv FFI ───────────────────────────────────────────────────────────────────

#[link(name = "mpv")]
extern "C" {
    fn mpv_create()                                                                    -> *mut MpvHandle;
    fn mpv_set_option_string(ctx: *mut MpvHandle, n: *const c_char, v: *const c_char) -> c_int;
    fn mpv_initialize(ctx: *mut MpvHandle)                                             -> c_int;
    fn mpv_command_string(ctx: *mut MpvHandle, s: *const c_char)                       -> c_int;
    fn mpv_terminate_destroy(ctx: *mut MpvHandle);
    fn mpv_error_string(err: c_int)                                                    -> *const c_char;
    fn mpv_render_context_create(
        out: *mut *mut MpvRenderCtx,
        mpv: *mut MpvHandle,
        p:   *const MpvRenderParam,
    ) -> c_int;
    fn mpv_render_context_update(ctx: *mut MpvRenderCtx)                              -> u64;
    fn mpv_render_context_render(ctx: *mut MpvRenderCtx, p: *const MpvRenderParam)    -> c_int;
    fn mpv_render_context_free(ctx: *mut MpvRenderCtx);
}

// ── get_proc_address callback ─────────────────────────────────────────────────

/// mpv calls this to resolve OpenGL entry points from our EGL context.
unsafe extern "C" fn egl_get_proc_addr(_ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    eglGetProcAddress(name)
}

// ── EGL helpers ───────────────────────────────────────────────────────────────

fn egl_choose_config(disp: EGLDisplay, surface_bit: EGLint) -> Result<EGLConfig> {
    let attrs = [
        EGL_SURFACE_TYPE,    surface_bit,
        EGL_RENDERABLE_TYPE, EGL_OPENGL_BIT,
        EGL_NONE,
    ];
    let mut cfg: EGLConfig = ptr::null_mut();
    let mut n = 0i32;
    let ok = unsafe { eglChooseConfig(disp, attrs.as_ptr(), &mut cfg, 1, &mut n) };
    if ok == EGL_FALSE || n == 0 {
        bail!("eglChooseConfig failed: EGL error 0x{:x}", unsafe { eglGetError() });
    }
    Ok(cfg)
}

fn egl_make_context(disp: EGLDisplay, cfg: EGLConfig) -> Result<EGLContext> {
    // Try OpenGL 3.3; fall back to any available version (2.x+)
    let attrs33 = [EGL_CONTEXT_MAJOR_VERSION, 3, EGL_CONTEXT_MINOR_VERSION, 3, EGL_NONE];
    let mut ctx = unsafe { eglCreateContext(disp, cfg, EGL_NO_CONTEXT, attrs33.as_ptr()) };
    if ctx == EGL_NO_CONTEXT {
        let attrs_any = [EGL_NONE];
        ctx = unsafe { eglCreateContext(disp, cfg, EGL_NO_CONTEXT, attrs_any.as_ptr()) };
    }
    if ctx == EGL_NO_CONTEXT {
        bail!("eglCreateContext failed: EGL error 0x{:x}", unsafe { eglGetError() });
    }
    Ok(ctx)
}

// ── VideoPlayer ───────────────────────────────────────────────────────────────

/// libmpv-based video renderer using `MPV_RENDER_API_TYPE_OPENGL` + EGL.
///
/// Hardware decoding is requested via `hwdec=auto-safe`; mpv falls back to
/// software decode transparently if the GPU driver does not support it.
///
/// # Lifecycle
/// 1. Create with [`VideoPlayer::new_on_surface`] (production) or
///    [`VideoPlayer::new_offscreen`] (self-tests).
/// 2. Call [`render_frame`] once per display tick.  Returns `true` when a new
///    frame was rendered and presented to the compositor.
/// 3. The player is cleaned up automatically on drop.
pub struct VideoPlayer {
    mpv:         *mut MpvHandle,
    rctx:        *mut MpvRenderCtx,
    egl_display: EGLDisplay,
    egl_surface: EGLSurface,
    egl_context: EGLContext,
    egl_window:  *mut WlEglWindowOpaque, // null in pbuffer (offscreen) mode
    pub width:   u32,
    pub height:  u32,
    // Keeps the Wayland connection alive in offscreen mode so the wl_display*
    // that the EGLDisplay was created from stays valid until after eglTerminate.
    // None in production mode (the caller's Connection outlives us).
    _wayland_conn: Option<Connection>,
}

// SAFETY: VideoPlayer is used exclusively on the Wayland main thread.
unsafe impl Send for VideoPlayer {}
unsafe impl Sync for VideoPlayer {}

impl VideoPlayer {
    // ─────────────────────────────────────────────────────────────────────────
    // Production constructor
    // ─────────────────────────────────────────────────────────────────────────

    /// Create a VideoPlayer on a Wayland layer shell surface.
    ///
    /// `wl_display_ptr` and `wl_surface_ptr` come from wayland-client's
    /// "system" feature:
    /// ```ignore
    /// let disp = conn.backend().display_ptr() as *mut c_void;
    /// let surf = proxy.id().as_ptr() as *mut c_void;
    /// ```
    /// Both must remain valid until the player is dropped.
    pub fn new_on_surface(
        path:           &Path,
        wl_display_ptr: *mut c_void,
        wl_surface_ptr: *mut c_void,
        width:          u32,
        height:         u32,
    ) -> Result<Self> {
        let egl_display = unsafe { eglGetDisplay(wl_display_ptr) };
        if egl_display == EGL_NO_DISPLAY {
            bail!("eglGetDisplay returned EGL_NO_DISPLAY for Wayland display");
        }

        let mut maj = 0i32;
        let mut min = 0i32;
        if unsafe { eglInitialize(egl_display, &mut maj, &mut min) } == EGL_FALSE {
            bail!("eglInitialize failed: EGL error 0x{:x}", unsafe { eglGetError() });
        }
        log::info!("EGL {maj}.{min} initialised for video surface");

        unsafe { eglBindAPI(EGL_OPENGL_API) };

        let cfg = egl_choose_config(egl_display, EGL_WINDOW_BIT)?;

        let egl_window = unsafe {
            wl_egl_window_create(wl_surface_ptr, width as c_int, height as c_int)
        };
        if egl_window.is_null() {
            bail!("wl_egl_window_create failed");
        }

        let egl_surface = unsafe {
            eglCreateWindowSurface(egl_display, cfg, egl_window as *mut c_void, ptr::null())
        };
        if egl_surface == EGL_NO_SURFACE {
            unsafe { wl_egl_window_destroy(egl_window) };
            bail!("eglCreateWindowSurface failed: EGL error 0x{:x}", unsafe { eglGetError() });
        }

        let egl_context = egl_make_context(egl_display, cfg)?;

        if unsafe { eglMakeCurrent(egl_display, egl_surface, egl_surface, egl_context) } == EGL_FALSE {
            bail!("eglMakeCurrent failed: EGL error 0x{:x}", unsafe { eglGetError() });
        }

        Self::init_mpv(
            path, egl_display, egl_surface, egl_context, egl_window,
            width, height, Some(wl_display_ptr), None,
        )
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Offscreen constructor (self-tests)
    // ─────────────────────────────────────────────────────────────────────────

    /// Create an offscreen VideoPlayer using an EGL pbuffer surface.
    ///
    /// Connects to `WAYLAND_DISPLAY` to obtain an EGLDisplay; mpv renders to
    /// FBO 0 of the pbuffer.  The result is not presented on screen.
    pub fn new_offscreen(path: &Path, width: u32, height: u32) -> Result<Self> {
        let conn = Connection::connect_to_env()
            .context("WAYLAND_DISPLAY not set — cannot create offscreen EGL context")?;
        let wl_display_ptr = conn.backend().display_ptr() as *mut c_void;

        let egl_display = unsafe { eglGetDisplay(wl_display_ptr) };
        if egl_display == EGL_NO_DISPLAY {
            bail!("eglGetDisplay returned EGL_NO_DISPLAY for offscreen context");
        }

        let mut maj = 0i32;
        let mut min = 0i32;
        if unsafe { eglInitialize(egl_display, &mut maj, &mut min) } == EGL_FALSE {
            bail!("eglInitialize failed: EGL error 0x{:x}", unsafe { eglGetError() });
        }
        log::info!("EGL {maj}.{min} initialised for offscreen video");

        unsafe { eglBindAPI(EGL_OPENGL_API) };

        let cfg = egl_choose_config(egl_display, EGL_PBUFFER_BIT)?;

        let pb_attrs = [EGL_WIDTH, width as EGLint, EGL_HEIGHT, height as EGLint, EGL_NONE];
        let egl_surface = unsafe { eglCreatePbufferSurface(egl_display, cfg, pb_attrs.as_ptr()) };
        if egl_surface == EGL_NO_SURFACE {
            bail!("eglCreatePbufferSurface failed: EGL error 0x{:x}", unsafe { eglGetError() });
        }

        let egl_context = egl_make_context(egl_display, cfg)?;

        if unsafe { eglMakeCurrent(egl_display, egl_surface, egl_surface, egl_context) } == EGL_FALSE {
            bail!("eglMakeCurrent failed: EGL error 0x{:x}", unsafe { eglGetError() });
        }

        Self::init_mpv(
            path, egl_display, egl_surface, egl_context, ptr::null_mut(),
            width, height, None, Some(conn),
        )
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Shared mpv setup
    // ─────────────────────────────────────────────────────────────────────────

    fn init_mpv(
        path:          &Path,
        egl_display:   EGLDisplay,
        egl_surface:   EGLSurface,
        egl_context:   EGLContext,
        egl_window:    *mut WlEglWindowOpaque,
        width:         u32,
        height:        u32,
        wl_display:    Option<*mut c_void>,  // passed to MPV_RENDER_PARAM_WL_DISPLAY
        wayland_conn:  Option<Connection>,
    ) -> Result<Self> {
        // ── Create mpv handle ────────────────────────────────────────────────
        let mpv = unsafe { mpv_create() };
        if mpv.is_null() {
            bail!("mpv_create returned null — libmpv unavailable");
        }

        let opts: &[(&str, &str)] = &[
            ("terminal",               "no"),
            ("audio",                  "no"),
            ("loop-file",              "inf"),
            ("osc",                    "no"),
            ("input-default-bindings", "no"),
            // "null" VO: mpv does not create its own window; we drive rendering
            // via the OpenGL render API.
            ("vo",                     "null"),
            // Hardware video decoding — GPU decodes, CPU does nothing heavy.
            // "auto-safe" silently falls back to software if hwdec is unavailable.
            ("hwdec",                  "auto-safe"),
        ];
        for (k, v) in opts {
            let err = unsafe {
                mpv_set_option_string(
                    mpv,
                    CString::new(*k).unwrap().as_ptr(),
                    CString::new(*v).unwrap().as_ptr(),
                )
            };
            if err < 0 {
                unsafe { mpv_terminate_destroy(mpv) };
                bail!("mpv_set_option_string({k}={v}): {}", mpv_err(err));
            }
        }

        let err = unsafe { mpv_initialize(mpv) };
        if err < 0 {
            unsafe { mpv_terminate_destroy(mpv) };
            bail!("mpv_initialize: {}", mpv_err(err));
        }

        // ── Create OpenGL render context ─────────────────────────────────────
        // The EGL context MUST be current when calling mpv_render_context_create.
        let api_type = b"opengl\0";
        let mut init_params = MpvOpenGLInitParams {
            get_proc_address:     egl_get_proc_addr,
            get_proc_address_ctx: ptr::null_mut(),
        };

        let mut rctx: *mut MpvRenderCtx = ptr::null_mut();
        let err = match wl_display {
            Some(wl_disp) => {
                // Pass WL_DISPLAY so mpv can use Wayland EGL DMA-BUF interop
                // for hardware-decoded frames (zero-copy GPU path).
                let params = [
                    MpvRenderParam {
                        type_: MPV_RENDER_PARAM_API_TYPE,
                        data:  api_type.as_ptr() as *mut c_void,
                    },
                    MpvRenderParam {
                        type_: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                        data:  &mut init_params as *mut _ as *mut c_void,
                    },
                    MpvRenderParam {
                        type_: MPV_RENDER_PARAM_WL_DISPLAY,
                        data:  wl_disp,
                    },
                    MpvRenderParam { type_: 0, data: ptr::null_mut() },
                ];
                unsafe { mpv_render_context_create(&mut rctx, mpv, params.as_ptr()) }
            }
            None => {
                // Offscreen: no Wayland display interop needed
                let params = [
                    MpvRenderParam {
                        type_: MPV_RENDER_PARAM_API_TYPE,
                        data:  api_type.as_ptr() as *mut c_void,
                    },
                    MpvRenderParam {
                        type_: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                        data:  &mut init_params as *mut _ as *mut c_void,
                    },
                    MpvRenderParam { type_: 0, data: ptr::null_mut() },
                ];
                unsafe { mpv_render_context_create(&mut rctx, mpv, params.as_ptr()) }
            }
        };
        if err < 0 {
            unsafe { mpv_terminate_destroy(mpv) };
            bail!("mpv_render_context_create: {}", mpv_err(err));
        }

        // ── Queue loadfile ────────────────────────────────────────────────────
        let path_str = path.to_string_lossy();
        let load_cmd = CString::new(format!("loadfile {path_str}"))
            .context("video path contains null byte")?;
        unsafe { mpv_command_string(mpv, load_cmd.as_ptr()) };

        log::info!("VideoPlayer GL started: {} {}×{}", path.display(), width, height);

        Ok(Self {
            mpv, rctx,
            egl_display, egl_surface, egl_context, egl_window,
            width, height,
            _wayland_conn: wayland_conn,
        })
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Per-frame rendering
    // ─────────────────────────────────────────────────────────────────────────

    /// Render the next video frame to the EGL surface.
    ///
    /// Returns `true` if a new frame was rendered and presented via
    /// `eglSwapBuffers`.  Returns `false` if no new frame is ready.
    pub fn render_frame(&mut self) -> bool {
        let flags = unsafe { mpv_render_context_update(self.rctx) };
        if flags & MPV_RENDER_UPDATE_FRAME == 0 {
            return false;
        }

        // Ensure the EGL context is current on this thread before rendering.
        unsafe {
            eglMakeCurrent(self.egl_display, self.egl_surface, self.egl_surface, self.egl_context);
        }

        let mut fbo = MpvOpenGLFbo {
            fbo:             0, // FBO 0 = the EGL surface's default framebuffer
            w:               self.width  as c_int,
            h:               self.height as c_int,
            internal_format: 0, // 0 = GL_RGBA8 default
        };
        let mut flip_y: c_int = 1; // flip Y so the image is right-side up

        let render_params = [
            MpvRenderParam {
                type_: MPV_RENDER_PARAM_OPENGL_FBO,
                data:  &mut fbo    as *mut _ as *mut c_void,
            },
            MpvRenderParam {
                type_: MPV_RENDER_PARAM_FLIP_Y,
                data:  &mut flip_y as *mut _ as *mut c_void,
            },
            MpvRenderParam { type_: 0, data: ptr::null_mut() },
        ];

        let err = unsafe { mpv_render_context_render(self.rctx, render_params.as_ptr()) };
        if err < 0 {
            log::warn!("mpv_render_context_render: {}", mpv_err(err));
            return false;
        }

        // Present the rendered frame to the compositor.
        unsafe { eglSwapBuffers(self.egl_display, self.egl_surface) };
        true
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Cleanup
    // ─────────────────────────────────────────────────────────────────────────

    /// Stop playback and release all libmpv and EGL resources.
    pub fn stop(&mut self) {
        // 1. Free mpv render context (requires current GL context)
        if !self.rctx.is_null() {
            unsafe {
                eglMakeCurrent(
                    self.egl_display, self.egl_surface,
                    self.egl_surface, self.egl_context,
                );
                mpv_render_context_free(self.rctx);
            }
            self.rctx = ptr::null_mut();
        }

        // 2. Terminate mpv
        if !self.mpv.is_null() {
            unsafe { mpv_terminate_destroy(self.mpv) };
            self.mpv = ptr::null_mut();
        }

        // 3. Tear down EGL (make nothing current, then destroy objects)
        if !self.egl_display.is_null() {
            unsafe {
                eglMakeCurrent(self.egl_display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
                if !self.egl_context.is_null() {
                    eglDestroyContext(self.egl_display, self.egl_context);
                    self.egl_context = EGL_NO_CONTEXT;
                }
                if !self.egl_surface.is_null() {
                    eglDestroySurface(self.egl_display, self.egl_surface);
                    self.egl_surface = EGL_NO_SURFACE;
                }
                if !self.egl_window.is_null() {
                    wl_egl_window_destroy(self.egl_window);
                    self.egl_window = ptr::null_mut();
                }
                eglTerminate(self.egl_display);
                self.egl_display = EGL_NO_DISPLAY;
            }
        }
        // _wayland_conn is dropped by Rust field-drop order after this returns.
        log::info!("VideoPlayer GL stopped");
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

// ── Error helper ──────────────────────────────────────────────────────────────

fn mpv_err(err: c_int) -> String {
    unsafe {
        let p = mpv_error_string(err);
        if p.is_null() { return format!("code {err}"); }
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

// ── Binary availability check ─────────────────────────────────────────────────

/// Return `true` if `mpv` is in PATH (used to gate self-test messages).
pub fn mpv_available() -> bool {
    std::env::var_os("PATH").and_then(|p| {
        std::env::split_paths(&p).find_map(|d| {
            let c = d.join("mpv");
            if c.exists() { Some(c) } else { None }
        })
    }).is_some()
}
