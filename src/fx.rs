// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! fx.rs — a small headless OpenGL layer for running scene effect shaders.
//!
//! All pictures are stored top row first, so texture coordinate (0,0) is the
//! top left corner, which is what the scene shaders expect.

use anyhow::{anyhow, Result};
use glow::HasContext;
#[cfg(target_os = "linux")]
use khronos_egl as egl;
use std::cell::RefCell;
use std::collections::HashMap;

/// Location, type and size of each uniform asked for; `None` for those a program lacks.
type Uniforms = HashMap<(glow::Program, String), Option<(glow::UniformLocation, u32, i32)>>;

pub struct Gpu {
    pub gl: glow::Context,
    /// Uniform locations and types, looked up once per program.
    uniforms: RefCell<Uniforms>,
    /// Vertices of the full quad that most drawing uses.
    quad: glow::VertexArray,
    /// Targets made from now on keep light brighter than white (HDR scenes).
    pub hdr: std::cell::Cell<bool>,
    /// The program that turns points by bones, and the texture that has the bones, once a model needs them.
    skinner: std::cell::Cell<Option<(glow::Program, glow::Texture)>>,
    smooth: std::cell::Cell<Option<Smooth>>,
}

/// Where a target is drawn with several samples a pixel (MSAA) before they go into it.
#[derive(Clone, Copy)]
struct Smooth {
    /// The target it stands for.
    of: Target,
    fbo: glow::Framebuffer,
    /// What is drawn into the target goes here now.
    on: bool,
    /// Something was drawn here that the target does not have yet.
    ahead: bool,
}

/// Triangles of a model on the GPU.
#[derive(Clone, Copy)]
pub struct MeshBuf {
    vao: glow::VertexArray,
    vertices: glow::Buffer,
    indices: glow::Buffer,
    from: i32,
    count: i32,
}

/// What turns the points of a mesh by bones before it is drawn: the mesh then reads the turned ones.
#[derive(Clone, Copy)]
pub struct Skin {
    /// The points as they are in the file.
    vao: glow::VertexArray,
    out: glow::Buffer,
    points: i32,
}

/// Numbers of a turned point: its place, where it looks and its tangent.
const TURNED: usize = 10;

impl MeshBuf {
    /// Only the first so many of its corners.
    pub fn first(self, count: usize) -> MeshBuf {
        MeshBuf { count: self.count.min(count as i32), ..self }
    }

    /// Only `count` of its corners, `from` the first.
    pub fn part(self, from: usize, count: usize) -> MeshBuf {
        MeshBuf { from: from as i32, count: count as i32, ..self }
    }

    pub fn corners(self) -> usize {
        self.count as usize
    }
}

/// How a model's triangles meet what is already drawn.
#[derive(Clone, Copy)]
pub struct Depth {
    pub test: bool,
    pub write: bool,
    pub cull: bool,
    /// Drawn in a mirror, which turns the winding around once more.
    pub mirror: bool,
    /// Only its depth counts (`colorwrite`).
    pub unseen: bool,
    /// Its opacity says how many samples of a pixel it covers (`alphatocoverage`), where there are several.
    pub covers: bool,
}

impl Depth {
    /// For flat pictures: no depth buffer, both sides seen.
    pub const NONE: Depth = Depth { test: false, write: false, cull: false, mirror: false, unseen: false, covers: false };
}

/// Vertex attributes after position (0) and texture coordinates (1).
pub const NORMAL: u32 = 2;
pub const TANGENT: u32 = 3;
pub const UV2: u32 = 4;
pub const COLOR: u32 = 5;
/// How a point of a picture is turned by its bones.
pub const TURN: u32 = 6;
/// The bones a point of a model follows, and how much.
const BONES: u32 = 7;
const PULLS: u32 = 8;

#[derive(Clone, Copy)]
pub struct Tex {
    pub id: glow::Texture,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Copy)]
pub struct Target {
    pub fbo: glow::Framebuffer,
    pub tex: Tex,
}

/// How what is drawn meets what is there. The sums of all but the first three were measured in Wallpaper Engine.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Blend {
    Replace,
    Alpha,
    Additive,
    Screen,
    Multiply,
    Subtractive,
    Exclusion,
    Lighten,
    Darken,
    Modulate2x,
    NegativeTint,
    InverseMultiply,
    ModulatedAdditive,
}

impl Blend {
    /// By the name a material gives it (`blending`). What is solid but for its holes (`alphatocoverage`) has smooth edges
    /// only with several samples a pixel (see `Depth::covers`). Otherwise they are cut at half opacity, as the shaders of
    /// Wallpaper Engine do it themselves.
    pub fn named(name: Option<&str>) -> Blend {
        match name {
            Some("translucent") => Blend::Alpha,
            Some("additive") => Blend::Additive,
            Some("screen") => Blend::Screen,
            Some("multiply") => Blend::Multiply,
            Some("subtractive") => Blend::Subtractive,
            Some("exclusion") => Blend::Exclusion,
            Some("lighten") => Blend::Lighten,
            Some("darken") => Blend::Darken,
            Some("modulate2x") => Blend::Modulate2x,
            Some("negativetint") => Blend::NegativeTint,
            Some("inversemultiply") => Blend::InverseMultiply,
            Some("modulatedadditive") => Blend::ModulatedAdditive,
            _ => Blend::Replace,
        }
    }

    /// What newer shaders do to their colour for it (`NATIVEBLENDPREP`): 1 light in fog gets weaker, 3 the colour is
    /// multiplied by the opacity, 4 it also goes to the middle grey that changes nothing.
    pub fn prepared(self) -> i64 {
        match self {
            Blend::Additive => 1,
            Blend::Modulate2x => 4,
            Blend::Screen
            | Blend::Multiply
            | Blend::Exclusion
            | Blend::NegativeTint
            | Blend::InverseMultiply
            | Blend::ModulatedAdditive => 3,
            _ => 0,
        }
    }

    /// The factors of what is drawn and of what is there, and the sum. The opacity of the target stays as it was.
    fn sum(self) -> (u32, u32, u32) {
        use glow::*;
        match self {
            Blend::Replace => (ONE, ZERO, FUNC_ADD),
            Blend::Alpha => (SRC_ALPHA, ONE_MINUS_SRC_ALPHA, FUNC_ADD),
            Blend::Additive => (SRC_ALPHA, ONE, FUNC_ADD),
            Blend::Screen => (ONE, ONE_MINUS_SRC_COLOR, FUNC_ADD),
            Blend::Multiply => (DST_COLOR, ONE_MINUS_SRC_ALPHA, FUNC_ADD),
            Blend::Subtractive => (SRC_ALPHA, ONE, FUNC_REVERSE_SUBTRACT),
            Blend::Exclusion => (ONE_MINUS_DST_COLOR, ONE_MINUS_SRC_COLOR, FUNC_ADD),
            Blend::Lighten => (ONE, ONE, MAX),
            Blend::Darken => (ONE, ONE, MIN),
            Blend::Modulate2x => (DST_COLOR, SRC_COLOR, FUNC_ADD),
            Blend::NegativeTint => (ONE_MINUS_DST_COLOR, ONE_MINUS_SRC_ALPHA, FUNC_ADD),
            Blend::InverseMultiply => (ZERO, ONE_MINUS_SRC_COLOR, FUNC_ADD),
            Blend::ModulatedAdditive => (DST_COLOR, ONE, FUNC_ADD),
        }
    }
}

/// An OpenGL context without a window, current on this thread.
#[cfg(target_os = "linux")]
unsafe fn context() -> Result<glow::Context> {
    // Without a platform named, the default display of EGL can be one that
    // only Mesa's software renderer serves (it was, started from Plasma),
    // while the Wayland one reaches the graphics card's driver.
    if std::env::var_os("EGL_PLATFORM").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_some() {
        std::env::set_var("EGL_PLATFORM", "wayland");
    }
    let egl = egl::DynamicInstance::<egl::EGL1_5>::load_required().map_err(|e| anyhow!("loading EGL: {e}"))?;
    let display = egl.get_display(egl::DEFAULT_DISPLAY).ok_or_else(|| anyhow!("no EGL display"))?;
    egl.initialize(display)?;
    egl.bind_api(egl::OPENGL_API)?;
    let config = egl
        .choose_first_config(display, &[egl::RENDERABLE_TYPE, egl::OPENGL_BIT, egl::SURFACE_TYPE, egl::PBUFFER_BIT, egl::NONE])?
        .ok_or_else(|| anyhow!("no EGL config"))?;
    let context = egl.create_context(display, config, None, &[egl::NONE])?;
    egl.make_current(display, None, None, Some(context))?;
    let gl = glow::Context::from_loader_function(|n| egl.get_proc_address(n).map_or(std::ptr::null(), |p| p as *const _));
    // The library must outlive the context.
    std::mem::forget(egl);
    Ok(gl)
}

/// An OpenGL context without a window, current on this thread. Windows gives
/// one only for a window, so a hidden window of our own holds it; everything is
/// drawn into framebuffers anyway.
#[cfg(windows)]
unsafe fn context() -> Result<glow::Context> {
    use windows_sys::Win32::Graphics::Gdi::GetDC;
    use windows_sys::Win32::Graphics::OpenGL::*;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WS_OVERLAPPEDWINDOW};

    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let window = CreateWindowExW(
        0,
        class.as_ptr(),
        std::ptr::null(),
        WS_OVERLAPPEDWINDOW,
        0,
        0,
        16,
        16,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        std::ptr::null(),
    );
    anyhow::ensure!(!window.is_null(), "no window for OpenGL");
    let dc = GetDC(window);
    set_pixel_format(dc)?;
    let rc = wglCreateContext(dc);
    anyhow::ensure!(!rc.is_null() && wglMakeCurrent(dc, rc) != 0, "no OpenGL context");
    let library = LoadLibraryA(c"opengl32.dll".as_ptr().cast());
    Ok(glow::Context::from_loader_function_cstr(|name| {
        // Old functions come from the library, newer ones from the driver.
        match wglGetProcAddress(name.as_ptr().cast()) {
            Some(f) if !matches!(f as usize, 1 | 2 | 3 | usize::MAX) => f as *const _,
            _ => GetProcAddress(library, name.as_ptr().cast()).map_or(std::ptr::null(), |f| f as *const _),
        }
    }))
}

/// The pixel format of every window this context draws into: one context can
/// draw only into windows of the same format.
#[cfg(windows)]
unsafe fn set_pixel_format(dc: windows_sys::Win32::Graphics::Gdi::HDC) -> Result<()> {
    use windows_sys::Win32::Graphics::OpenGL::*;
    let wanted = PIXELFORMATDESCRIPTOR {
        nSize: std::mem::size_of::<PIXELFORMATDESCRIPTOR>() as u16,
        nVersion: 1,
        dwFlags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER,
        iPixelType: PFD_TYPE_RGBA,
        cColorBits: 32,
        cDepthBits: 24,
        cStencilBits: 8,
        ..std::mem::zeroed()
    };
    let format = ChoosePixelFormat(dc, &wanted);
    anyhow::ensure!(format != 0 && SetPixelFormat(dc, format, &wanted) != 0, "no OpenGL pixel format");
    Ok(())
}

/// A window that a scene is drawn into live, with the context of `Gpu`.
#[cfg(windows)]
pub struct Screen {
    dc: windows_sys::Win32::Graphics::Gdi::HDC,
}

#[cfg(windows)]
impl Gpu {
    /// Draw from now on into `window` as well (a window of this process).
    pub fn screen(&self, window: windows_sys::Win32::Foundation::HWND) -> Result<Screen> {
        use windows_sys::Win32::Graphics::Gdi::GetDC;
        use windows_sys::Win32::Graphics::OpenGL::*;
        // SAFETY: plain WGL calls on a window of this thread.
        unsafe {
            let rc = wglGetCurrentContext();
            anyhow::ensure!(!rc.is_null(), "no OpenGL context");
            let dc = GetDC(window);
            set_pixel_format(dc)?;
            anyhow::ensure!(wglMakeCurrent(dc, rc) != 0, "the window cannot be drawn into");
            Ok(Screen { dc })
        }
    }

    /// Show `canvas` on the screen, filling a `w`×`h` window and cropping
    /// what does not fit, like the videos.
    /// The canvas lies at `place` (left, top, width, height) of the window, as in a mirror when `flipped`.
    pub fn present(&self, screen: &Screen, canvas: Target, w: i32, h: i32, place: [f32; 4], flipped: bool) {
        let [left, top, width, height] = place;
        let (mut from, mut to) = (left, left + width);
        if flipped {
            (from, to) = (w as f32 - from, w as f32 - to);
        }
        // SAFETY: framebuffers of this context; the window's DC is current.
        unsafe {
            let gl = &self.gl;
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(canvas.fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, None);
            gl.viewport(0, 0, w, h);
            // The canvas keeps its top row first; the window's bottom row is first.
            // What the picture does not cover is black.
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            let (high, low) = (h as f32 - top, h as f32 - top - height);
            let (cw, ch) = (canvas.tex.w, canvas.tex.h);
            let round = |v: f32| v.round() as i32;
            gl.blit_framebuffer(
                0,
                0,
                cw as i32,
                ch as i32,
                round(from),
                round(high),
                round(to),
                round(low),
                glow::COLOR_BUFFER_BIT,
                glow::LINEAR,
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            windows_sys::Win32::Graphics::OpenGL::SwapBuffers(screen.dc);
        }
    }
}

impl Gpu {
    pub fn new() -> Result<Self> {
        // SAFETY: plain GL initialisation; the context stays current on this
        // thread for the rest of the process.
        unsafe {
            let gl = context()?;
            let renderer = gl.get_parameter_string(glow::RENDERER);
            if renderer.contains("llvmpipe") || renderer.contains("softpipe") {
                log::warn!("drawing without the graphics card ({renderer}): slow");
            } else {
                log::info!("drawing with {renderer}");
            }
            let vao = gl.create_vertex_array().map_err(|e| anyhow!(e))?;
            gl.bind_vertex_array(Some(vao));
            let vbo = gl.create_buffer().map_err(|e| anyhow!(e))?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            // x, y, z, u, v
            let quad: [f32; 20] = [
                -1.0, -1.0, 0.0, 0.0, 0.0, 1.0, -1.0, 0.0, 1.0, 0.0, //
                -1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0, 1.0,
            ];
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytemuck::cast_slice(&quad), glow::STATIC_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 20, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, 20, 12);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            Ok(Self {
                gl,
                uniforms: RefCell::default(),
                quad: vao,
                hdr: Default::default(),
                skinner: Default::default(),
                smooth: Default::default(),
            })
        }
    }

    pub fn texture(&self, w: u32, h: u32, rgba: Option<&[u8]>, repeat: bool) -> Result<Tex> {
        let gl = &self.gl;
        // SAFETY: the buffer, if any, holds w*h RGBA pixels (checked by callers).
        unsafe {
            let id = gl.create_texture().map_err(|e| anyhow!(e))?;
            gl.bind_texture(glow::TEXTURE_2D, Some(id));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w as i32, h as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, rgba);
            let wrap = if repeat { glow::REPEAT } else { glow::CLAMP_TO_EDGE } as i32;
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, wrap);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, wrap);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            Ok(Tex { id, w, h })
        }
    }

    /// A texture of numbers instead of colours: one or two halves of a float a point.
    pub fn numbers(&self, w: u32, h: u32, channels: usize, halves: &[u8]) -> Result<Tex> {
        assert_eq!(halves.len(), w as usize * h as usize * channels * 2);
        let t = self.texture(1, 1, Some(&[0; 4]), true)?;
        let gl = &self.gl;
        let (kept, given) = if channels == 2 { (glow::RG16F, glow::RG) } else { (glow::R16F, glow::RED) };
        // SAFETY: t is a valid texture of this context, and the buffer holds all its numbers, row after row.
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(t.id));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, kept as i32, w as i32, h as i32, 0, given, glow::HALF_FLOAT, Some(halves));
        }
        Ok(Tex { w, h, ..t })
    }

    /// Put other pixels into a texture, as many as it has.
    pub fn fill(&self, t: Tex, rgba: &[u8]) {
        assert_eq!(rgba.len(), (t.w * t.h * 4) as usize);
        let gl = &self.gl;
        // SAFETY: t is a valid texture of this context, and the buffer holds all its pixels.
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(t.id));
            let pixels = glow::PixelUnpackData::Slice(rgba);
            gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, t.w as i32, t.h as i32, glow::RGBA, glow::UNSIGNED_BYTE, pixels);
        }
    }

    /// Show the texture's pixels as sharp squares when it is enlarged.
    pub fn sharpen(&self, t: Tex) {
        let gl = &self.gl;
        // SAFETY: t is a valid texture of this context.
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(t.id));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
        }
    }

    /// Make smaller and smaller copies of a picture for shaders that want it blurred. Says how many there are.
    pub fn shrink(&self, t: Tex) -> u32 {
        let gl = &self.gl;
        // SAFETY: t is a valid texture of this context.
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(t.id));
            gl.generate_mipmap(glow::TEXTURE_2D);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR as i32);
        }
        t.w.max(t.h).ilog2()
    }

    pub fn target(&self, w: u32, h: u32) -> Result<Target> {
        self.target_of(w, h, self.hdr.get())
    }

    /// A target for `target`; a `fine` one holds fractions and numbers below 0 and above 1.
    pub fn target_of(&self, w: u32, h: u32, fine: bool) -> Result<Target> {
        let (w, h) = (w.max(1), h.max(1));
        let tex = self.texture(w, h, None, false)?;
        let gl = &self.gl;
        if fine {
            // SAFETY: tex is a valid texture of this context; no pixels are given.
            unsafe {
                gl.bind_texture(glow::TEXTURE_2D, Some(tex.id));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA16F as i32, w as i32, h as i32, 0, glow::RGBA, glow::HALF_FLOAT, None);
            }
        }
        // SAFETY: tex is a valid texture of this context.
        unsafe {
            let fbo = gl.create_framebuffer().map_err(|e| anyhow!(e))?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex.id), 0);
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                return Err(anyhow!("cannot create a {w}x{h} render target"));
            }
            Ok(Target { fbo, tex })
        }
    }

    /// Give back a texture that nothing uses any more.
    pub fn forget(&self, t: Tex) {
        // SAFETY: the texture belongs to this context.
        unsafe { self.gl.delete_texture(t.id) };
    }

    pub fn forget_target(&self, t: Target) {
        // SAFETY: the framebuffer belongs to this context.
        unsafe { self.gl.delete_framebuffer(t.fbo) };
        self.forget(t.tex);
    }

    pub fn forget_program(&self, p: glow::Program) {
        self.uniforms.borrow_mut().retain(|(of, _), _| *of != p);
        // SAFETY: the program belongs to this context.
        unsafe { self.gl.delete_program(p) };
    }

    pub fn program(&self, vert: &str, frag: &str) -> Result<glow::Program> {
        let gl = &self.gl;
        // SAFETY: standard shader compilation; failures are returned.
        unsafe {
            let program = gl.create_program().map_err(|e| anyhow!(e))?;
            for (kind, src) in [(glow::VERTEX_SHADER, vert), (glow::FRAGMENT_SHADER, frag)] {
                let shader = gl.create_shader(kind).map_err(|e| anyhow!(e))?;
                gl.shader_source(shader, src);
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    return Err(anyhow!("shader does not compile: {}", gl.get_shader_info_log(shader).trim()));
                }
                gl.attach_shader(program, shader);
            }
            gl.bind_attrib_location(program, 0, "a_Position");
            gl.bind_attrib_location(program, 1, "a_TexCoord");
            // Both pairs of a model's texture coordinates at once (lightmaps).
            gl.bind_attrib_location(program, 1, "a_TexCoordVec4");
            gl.bind_attrib_location(program, NORMAL, "a_Normal");
            gl.bind_attrib_location(program, TANGENT, "a_Tangent4");
            gl.bind_attrib_location(program, UV2, "a_TexCoordC2");
            for name in ["a_Color", "a_Color4", "a_Color4u"] {
                gl.bind_attrib_location(program, COLOR, name);
            }
            gl.bind_attrib_location(program, TURN, "we_Turn");
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(anyhow!("shader does not link: {}", gl.get_program_info_log(program).trim()));
            }
            Ok(program)
        }
    }

    /// Set a float/vector/matrix uniform from as many numbers as its type needs.
    pub fn set(&self, program: glow::Program, name: &str, value: &[f32]) {
        let gl = &self.gl;
        // SAFETY: the location belongs to this program, which is made current.
        unsafe {
            gl.use_program(Some(program));
            let mut cache = self.uniforms.borrow_mut();
            let found = cache.entry((program, name.to_owned())).or_insert_with(|| {
                let loc = gl.get_uniform_location(program, name)?;
                let kind = (0..gl.get_active_uniforms(program))
                    .filter_map(|i| gl.get_active_uniform(program, i))
                    .find(|u| u.name.trim_end_matches("[0]") == name.split('[').next().unwrap_or(name))?;
                // An element named on its own (`a[2]`) is one value.
                let size = if name.contains('[') { 1 } else { kind.size };
                Some((loc, kind.utype, size))
            });
            let Some((loc, kind, size)) = found else { return };
            let (loc, kind, size) = (Some(&*loc), Some(*kind), *size);
            let v = |i: usize| value.get(i).or_else(|| value.last()).copied().unwrap_or(0.0);
            // A whole array of numbers at once, missing ones 0.
            if size > 1 && kind == Some(glow::FLOAT) {
                let all: Vec<f32> = (0..size as usize).map(|i| value.get(i).copied().unwrap_or(0.0)).collect();
                gl.uniform_1_f32_slice(loc, &all);
                return;
            }
            match kind {
                Some(glow::FLOAT) => gl.uniform_1_f32(loc, v(0)),
                Some(glow::FLOAT_VEC2) => gl.uniform_2_f32(loc, v(0), v(1)),
                Some(glow::FLOAT_VEC3) => gl.uniform_3_f32(loc, v(0), v(1), v(2)),
                Some(glow::FLOAT_VEC4) => gl.uniform_4_f32(loc, v(0), v(1), v(2), v(3)),
                Some(glow::INT | glow::BOOL) => gl.uniform_1_i32(loc, v(0) as i32),
                // A whole 4×4 matrix is used as given (its upper left part for 3×3),
                // anything shorter means the identity.
                Some(glow::FLOAT_MAT3) if value.len() >= 16 => {
                    let m = value;
                    gl.uniform_matrix_3_f32_slice(loc, false, &[m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10]])
                }
                Some(glow::FLOAT_MAT4) if value.len() >= 16 => gl.uniform_matrix_4_f32_slice(loc, false, &value[..16]),
                Some(glow::FLOAT_MAT3) => gl.uniform_matrix_3_f32_slice(loc, false, &[1., 0., 0., 0., 1., 0., 0., 0., 1.]),
                Some(glow::FLOAT_MAT4) => {
                    gl.uniform_matrix_4_f32_slice(loc, false, &[1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.])
                }
                _ => {}
            }
        }
    }

    /// Draw the full quad with `program` into `target`. `textures[i]` is bound
    /// to the sampler named `g_Texture{i}`.
    pub fn draw(&self, program: glow::Program, target: Target, textures: &[Tex], blend: Blend) {
        self.prepare(program, target, textures, blend);
        // SAFETY: the quad belongs to this context.
        unsafe { self.gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4) };
    }

    /// The same onto another picture, whose opacity takes part like its colours do.
    pub fn draw_onto(&self, program: glow::Program, target: Target, textures: &[Tex], blend: Blend) {
        self.prepare(program, target, textures, blend);
        // SAFETY: the quad belongs to this context.
        unsafe {
            if blend != Blend::Replace {
                let (source, there, sum) = blend.sum();
                self.gl.blend_equation(sum);
                self.gl.blend_func(source, there);
            }
            self.gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
    }

    /// Upload a model's triangles. `parts` lists attribute, size and offset in floats.
    pub fn mesh(&self, vertices: &[f32], stride: usize, parts: &[(u32, i32, usize)], indices: &[u32]) -> Result<MeshBuf> {
        let gl = &self.gl;
        // SAFETY: the buffers are filled from slices of the given sizes.
        unsafe {
            let vao = gl.create_vertex_array().map_err(|e| anyhow!(e))?;
            gl.bind_vertex_array(Some(vao));
            let vbo = gl.create_buffer().map_err(|e| anyhow!(e))?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytemuck::cast_slice(vertices), glow::STATIC_DRAW);
            for &(at, size, offset) in parts {
                gl.enable_vertex_attrib_array(at);
                gl.vertex_attrib_pointer_f32(at, size, glow::FLOAT, false, (stride * 4) as i32, (offset * 4) as i32);
            }
            let ibo = gl.create_buffer().map_err(|e| anyhow!(e))?;
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ibo));
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytemuck::cast_slice(indices), glow::STATIC_DRAW);
            gl.bind_vertex_array(Some(self.quad));
            Ok(MeshBuf { vao, vertices: vbo, indices: ibo, from: 0, count: indices.len() as i32 })
        }
    }

    /// Give triangles new vertices, as many as they had.
    pub fn refill(&self, mesh: MeshBuf, vertices: &[f32]) {
        // SAFETY: the buffer belongs to this context and is filled from a slice of the given size.
        unsafe {
            self.gl.bind_buffer(glow::ARRAY_BUFFER, Some(mesh.vertices));
            self.gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytemuck::cast_slice(vertices), glow::STREAM_DRAW);
        }
    }

    /// Give it other triangles.
    pub fn reindex(&self, mesh: &mut MeshBuf, indices: &[u32]) {
        // SAFETY: the buffer belongs to this context and is filled from a slice of the given size.
        unsafe {
            self.gl.bind_vertex_array(Some(mesh.vao));
            self.gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(mesh.indices));
            self.gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytemuck::cast_slice(indices), glow::STREAM_DRAW);
            self.gl.bind_vertex_array(Some(self.quad));
        }
        mesh.count = indices.len() as i32;
    }

    pub fn forget_mesh(&self, mesh: MeshBuf) {
        // SAFETY: they belong to this context.
        unsafe {
            self.gl.delete_vertex_array(mesh.vao);
            self.gl.delete_buffer(mesh.vertices);
            self.gl.delete_buffer(mesh.indices);
        }
    }

    /// Let bones move a mesh from now on. Its vertices begin with the place; `normal`, `tangent` and `bones` say where
    /// those parts are, in floats from the start of one.
    pub fn skin(&self, mesh: MeshBuf, stride: usize, points: usize, parts: [Option<usize>; 2], bones: usize) -> Result<Skin> {
        self.skinner()?;
        let gl = &self.gl;
        // SAFETY: every object belongs to this context, and the offsets are inside the vertices.
        unsafe {
            let vao = gl.create_vertex_array().map_err(|e| anyhow!(e))?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(mesh.vertices));
            let own = [(0, 3, Some(0)), (NORMAL, 3, parts[0]), (TANGENT, 4, parts[1]), (PULLS, 4, Some(bones + 4))];
            for (at, size, offset) in own.iter().filter_map(|(a, n, o)| Some((*a, *n, (*o)?))) {
                gl.enable_vertex_attrib_array(at);
                gl.vertex_attrib_pointer_f32(at, size, glow::FLOAT, false, (stride * 4) as i32, (offset * 4) as i32);
            }
            gl.enable_vertex_attrib_array(BONES);
            gl.vertex_attrib_pointer_i32(BONES, 4, glow::UNSIGNED_INT, (stride * 4) as i32, (bones * 4) as i32);
            let out = gl.create_buffer().map_err(|e| anyhow!(e))?;
            gl.bind_vertex_array(Some(mesh.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(out));
            gl.buffer_data_size(glow::ARRAY_BUFFER, (points * TURNED * 4) as i32, glow::DYNAMIC_COPY);
            for (at, size, offset) in [(0, 3, Some(0)), (NORMAL, 3, parts[0].map(|_| 3)), (TANGENT, 4, parts[1].map(|_| 6))] {
                if let Some(offset) = offset {
                    gl.vertex_attrib_pointer_f32(at, size, glow::FLOAT, false, (TURNED * 4) as i32, offset * 4);
                }
            }
            gl.bind_vertex_array(Some(self.quad));
            Ok(Skin { vao, out, points: points as i32 })
        }
    }

    fn skinner(&self) -> Result<(glow::Program, glow::Texture)> {
        if let Some(made) = self.skinner.get() {
            return Ok(made);
        }
        let vert = "#version 130
in vec3 a_Position, a_Normal; in vec4 a_Tangent4; in uvec4 we_Bones; in vec4 we_Pulls;
uniform sampler2D u_bones; uniform int u_last;
out vec3 o_at, o_normal; out vec4 o_tangent;
mat4 bone(uint n) {
    int i = min(int(n), u_last);
    return mat4(texelFetch(u_bones, ivec2(0, i), 0), texelFetch(u_bones, ivec2(1, i), 0), texelFetch(u_bones, ivec2(2, i), 0), texelFetch(u_bones, ivec2(3, i), 0));
}
void main() {
    mat4 m = bone(we_Bones.x) * we_Pulls.x + bone(we_Bones.y) * we_Pulls.y + bone(we_Bones.z) * we_Pulls.z + bone(we_Bones.w) * we_Pulls.w;
    o_at = (m * vec4(a_Position, 1.0)).xyz;
    o_normal = mat3(m) * a_Normal;
    o_tangent = vec4(mat3(m) * a_Tangent4.xyz, a_Tangent4.w);
    gl_Position = vec4(0.0);
}";
        let gl = &self.gl;
        // SAFETY: standard shader compilation; failures are returned.
        unsafe {
            let program = gl.create_program().map_err(|e| anyhow!(e))?;
            for (kind, src) in [(glow::VERTEX_SHADER, vert), (glow::FRAGMENT_SHADER, "#version 130\nvoid main() {}")] {
                let shader = gl.create_shader(kind).map_err(|e| anyhow!(e))?;
                gl.shader_source(shader, src);
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    return Err(anyhow!("bones of models: {}", gl.get_shader_info_log(shader).trim()));
                }
                gl.attach_shader(program, shader);
            }
            for (at, name) in [(0, "a_Position"), (NORMAL, "a_Normal"), (TANGENT, "a_Tangent4"), (BONES, "we_Bones"), (PULLS, "we_Pulls")] {
                gl.bind_attrib_location(program, at, name);
            }
            gl.transform_feedback_varyings(program, &["o_at", "o_normal", "o_tangent"], glow::INTERLEAVED_ATTRIBS);
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(anyhow!("bones of models: {}", gl.get_program_info_log(program).trim()));
            }
            let bones = gl.create_texture().map_err(|e| anyhow!(e))?;
            gl.bind_texture(glow::TEXTURE_2D, Some(bones));
            for name in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, name, glow::NEAREST as i32);
            }
            self.skinner.set(Some((program, bones)));
            Ok((program, bones))
        }
    }

    /// Turn the points of these meshes by bones: a matrix each, from the mesh as it was drawn to where it goes.
    pub fn turn(&self, skins: impl Iterator<Item = Skin>, bones: &[[f32; 16]]) {
        let Some((program, texture)) = self.skinner.get().filter(|_| !bones.is_empty()) else { return };
        let gl = &self.gl;
        // SAFETY: every object belongs to this context, every buffer has room for its points, and the state is put back.
        unsafe {
            gl.use_program(Some(program));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            let pixels = Some(bytemuck::cast_slice(bones));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA32F as i32, 4, bones.len() as i32, 0, glow::RGBA, glow::FLOAT, pixels);
            gl.uniform_1_i32(gl.get_uniform_location(program, "u_bones").as_ref(), 0);
            gl.uniform_1_i32(gl.get_uniform_location(program, "u_last").as_ref(), bones.len() as i32 - 1);
            gl.enable(glow::RASTERIZER_DISCARD);
            for s in skins {
                gl.bind_vertex_array(Some(s.vao));
                gl.bind_buffer_base(glow::TRANSFORM_FEEDBACK_BUFFER, 0, Some(s.out));
                gl.begin_transform_feedback(glow::POINTS);
                gl.draw_arrays(glow::POINTS, 0, s.points);
                gl.end_transform_feedback();
            }
            gl.bind_buffer_base(glow::TRANSFORM_FEEDBACK_BUFFER, 0, None);
            gl.disable(glow::RASTERIZER_DISCARD);
            gl.bind_vertex_array(Some(self.quad));
        }
    }

    pub fn forget_skin(&self, skin: Skin) {
        // SAFETY: they belong to this context.
        unsafe {
            self.gl.delete_vertex_array(skin.vao);
            self.gl.delete_buffer(skin.out);
        }
    }

    /// Draw a model's triangles; the target needs a depth buffer for `depth.test`.
    pub fn draw_mesh(&self, program: glow::Program, target: Target, textures: &[Tex], blend: Blend, mesh: MeshBuf, depth: Depth) {
        self.prepare(program, target, textures, blend);
        let gl = &self.gl;
        // SAFETY: every object belongs to this context; the state is put back afterwards.
        unsafe {
            if depth.test {
                gl.enable(glow::DEPTH_TEST);
                // Of two things at one place the first stays, as in Wallpaper Engine.
                gl.depth_func(glow::LESS);
            }
            gl.depth_mask(depth.write);
            if depth.cull {
                gl.enable(glow::CULL_FACE);
                // Pictures are stored upside down, which turns the winding around.
                gl.front_face(if depth.mirror { glow::CCW } else { glow::CW });
                gl.cull_face(glow::BACK);
            }
            if depth.unseen {
                gl.color_mask(false, false, false, false);
            }
            let covers = depth.covers && self.is_smooth(target);
            if covers {
                gl.enable(glow::SAMPLE_ALPHA_TO_COVERAGE);
            }
            gl.bind_vertex_array(Some(mesh.vao));
            gl.draw_elements(glow::TRIANGLES, mesh.count, glow::UNSIGNED_INT, mesh.from * 4);
            gl.bind_vertex_array(Some(self.quad));
            if depth.unseen {
                gl.color_mask(true, true, true, true);
            }
            if covers {
                gl.disable(glow::SAMPLE_ALPHA_TO_COVERAGE);
            }
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.depth_mask(true);
        }
    }

    /// A target that keeps only how far things are, to be read as a picture.
    pub fn depth_target(&self, w: u32, h: u32) -> Result<Target> {
        let tex = self.texture(w.max(1), h.max(1), None, false)?;
        let gl = &self.gl;
        // SAFETY: tex is a valid texture of this context; no pixels are given.
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(tex.id));
            let (w, h) = (tex.w as i32, tex.h as i32);
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::DEPTH_COMPONENT24 as i32, w, h, 0, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT, None);
            for (name, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::NEAREST),
                (glow::TEXTURE_MAG_FILTER, glow::NEAREST),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
            }
            let fbo = gl.create_framebuffer().map_err(|e| anyhow!(e))?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::TEXTURE_2D, Some(tex.id), 0);
            gl.draw_buffer(glow::NONE);
            gl.read_buffer(glow::NONE);
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                return Err(anyhow!("cannot create a {w}x{h} depth target"));
            }
            Ok(Target { fbo, tex })
        }
    }

    /// Draw how far a mesh is into a part (x, y, width, height) of a depth target. `leaning`: a
    /// little further than it is, more so on slopes, so that it throws no shadow on itself.
    pub fn draw_depth(&self, program: glow::Program, target: Target, part: [u32; 4], mesh: MeshBuf, leaning: bool) {
        let gl = &self.gl;
        // SAFETY: every object belongs to this context; the state is put back afterwards.
        unsafe {
            gl.use_program(Some(program));
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.fbo));
            let [x, y, w, h] = part.map(|n| n as i32);
            gl.viewport(x, y, w, h);
            gl.disable(glow::BLEND);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.depth_mask(true);
            if leaning {
                gl.enable(glow::POLYGON_OFFSET_FILL);
                gl.polygon_offset(2.0, 4.0);
            }
            gl.bind_vertex_array(Some(mesh.vao));
            gl.draw_elements(glow::TRIANGLES, mesh.count, glow::UNSIGNED_INT, mesh.from * 4);
            gl.bind_vertex_array(Some(self.quad));
            gl.disable(glow::POLYGON_OFFSET_FILL);
            gl.disable(glow::DEPTH_TEST);
        }
    }

    /// Give a shader a picture under a name of its own. The first places are those of `draw`.
    pub fn lend(&self, program: glow::Program, name: &str, place: u32, picture: Tex) {
        self.settle_for(&[picture]);
        // SAFETY: both belong to this context.
        unsafe {
            self.gl.use_program(Some(program));
            if let Some(at) = self.gl.get_uniform_location(program, name) {
                self.gl.uniform_1_i32(Some(&at), place as i32);
                self.gl.active_texture(glow::TEXTURE0 + place);
                self.gl.bind_texture(glow::TEXTURE_2D, Some(picture.id));
            }
        }
    }

    /// Give a render target a depth buffer, for drawing models into it.
    pub fn add_depth(&self, target: Target) -> Result<()> {
        let gl = &self.gl;
        // SAFETY: the framebuffer belongs to this context.
        unsafe {
            let rb = gl.create_renderbuffer().map_err(|e| anyhow!(e))?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rb));
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, target.tex.w as i32, target.tex.h as i32);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.fbo));
            gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(rb));
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                return Err(anyhow!("cannot add a depth buffer"));
            }
        }
        Ok(())
    }

    /// So many samples a pixel can have at most.
    pub fn most_samples(&self) -> u32 {
        // SAFETY: asks for a number.
        unsafe { self.gl.get_parameter_i32(glow::MAX_SAMPLES) }.max(0) as u32
    }

    /// Draw what goes into `target` with so many samples a pixel until `settle`. The target has a depth buffer, and both
    /// are wiped or drawn over whole before anything else. A failure is told once, and then it is drawn as usual.
    pub fn smoothen(&self, target: Target, samples: u32) {
        let made = self.smooth.get().filter(|s| s.of.fbo == target.fbo).map_or_else(|| self.samples_of(target, samples), Ok);
        match made {
            Ok(s) => self.smooth.set(Some(Smooth { on: true, ahead: true, ..s })),
            Err(e) => log::warn!("edges of models stay rough: {e:#}"),
        }
    }

    fn samples_of(&self, of: Target, samples: u32) -> Result<Smooth> {
        let gl = &self.gl;
        let (w, h) = (of.tex.w as i32, of.tex.h as i32);
        let color = if self.hdr.get() { glow::RGBA16F } else { glow::RGBA8 };
        // SAFETY: new objects of this context.
        unsafe {
            let fbo = gl.create_framebuffer().map_err(|e| anyhow!(e))?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            for (format, part) in [(color, glow::COLOR_ATTACHMENT0), (glow::DEPTH_COMPONENT24, glow::DEPTH_ATTACHMENT)] {
                let rb = gl.create_renderbuffer().map_err(|e| anyhow!(e))?;
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rb));
                gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, samples as i32, format, w, h);
                gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, part, glow::RENDERBUFFER, Some(rb));
            }
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                return Err(anyhow!("no {w}x{h} target with {samples} samples a pixel"));
            }
            Ok(Smooth { of, fbo, on: false, ahead: false })
        }
    }

    /// Whether what goes into `target` has several samples a pixel now.
    pub fn is_smooth(&self, target: Target) -> bool {
        self.smooth.get().is_some_and(|s| s.on && s.of.fbo == target.fbo)
    }

    /// Where to draw what goes into `target`.
    fn way_into(&self, target: Target) -> glow::Framebuffer {
        match self.smooth.get().filter(|s| s.on && s.of.fbo == target.fbo) {
            Some(s) => {
                self.smooth.set(Some(Smooth { ahead: true, ..s }));
                s.fbo
            }
            None => target.fbo,
        }
    }

    /// One of the textures may be that of the target: bring it up to date.
    fn settle_for(&self, textures: &[Tex]) {
        if let Some(s) = self.smooth.get().filter(|s| s.on && s.ahead && textures.iter().any(|t| t.id == s.of.tex.id)) {
            self.gather(s, glow::COLOR_BUFFER_BIT);
            self.smooth.set(Some(Smooth { ahead: false, ..s }));
        }
    }

    /// Everything with several samples is drawn: put it into the target, which is drawn into as usual from now on.
    pub fn settle(&self) {
        if let Some(s) = self.smooth.get().filter(|s| s.on) {
            self.gather(s, glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            self.smooth.set(Some(Smooth { on: false, ..s }));
        }
    }

    fn gather(&self, s: Smooth, what: u32) {
        let (w, h) = (s.of.tex.w as i32, s.of.tex.h as i32);
        // SAFETY: both framebuffers belong to this context and are as large and of the same kind.
        unsafe {
            self.gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(s.fbo));
            self.gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(s.of.fbo));
            self.gl.blit_framebuffer(0, 0, w, h, 0, 0, w, h, what, glow::NEAREST);
        }
    }

    /// Copy how far things are in `from` into a target of `depth_target` as large.
    pub fn copy_depth(&self, from: Target, to: Target) {
        let (w, h) = (to.tex.w as i32, to.tex.h as i32);
        // SAFETY: both framebuffers belong to this context.
        unsafe {
            self.gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.way_into(from)));
            self.gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(to.fbo));
            self.gl.blit_framebuffer(0, 0, w, h, 0, 0, w, h, glow::DEPTH_BUFFER_BIT, glow::NEAREST);
        }
    }

    /// Let a picture begin anew at its edges, or end there.
    pub fn wrap(&self, t: Tex, again: bool) {
        let way = if again { glow::REPEAT } else { glow::CLAMP_TO_EDGE };
        // SAFETY: t is a valid texture of this context.
        unsafe {
            self.gl.bind_texture(glow::TEXTURE_2D, Some(t.id));
            for side in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                self.gl.tex_parameter_i32(glow::TEXTURE_2D, side, way as i32);
            }
        }
    }

    pub fn clear_depth(&self, target: Target) {
        // SAFETY: the framebuffer belongs to this context.
        unsafe {
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.way_into(target)));
            self.gl.depth_mask(true);
            self.gl.clear_depth_f32(1.0);
            self.gl.clear(glow::DEPTH_BUFFER_BIT);
        }
    }

    fn prepare(&self, program: glow::Program, target: Target, textures: &[Tex], blend: Blend) {
        self.settle_for(textures);
        let gl = &self.gl;
        // SAFETY: every object belongs to this context.
        unsafe {
            gl.use_program(Some(program));
            for (i, t) in textures.iter().enumerate() {
                gl.active_texture(glow::TEXTURE0 + i as u32);
                gl.bind_texture(glow::TEXTURE_2D, Some(t.id));
                if let Some(loc) = gl.get_uniform_location(program, &format!("g_Texture{i}")) {
                    gl.uniform_1_i32(Some(&loc), i as i32);
                }
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.way_into(target)));
            gl.viewport(0, 0, target.tex.w as i32, target.tex.h as i32);
            match blend {
                Blend::Replace => gl.disable(glow::BLEND),
                Blend::Alpha => {
                    gl.enable(glow::BLEND);
                    gl.blend_equation(glow::FUNC_ADD);
                    gl.blend_func_separate(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
                }
                other => {
                    let (source, there, sum) = other.sum();
                    gl.enable(glow::BLEND);
                    gl.blend_equation_separate(sum, glow::FUNC_ADD);
                    gl.blend_func_separate(source, there, glow::ZERO, glow::ONE);
                }
            }
        }
    }

    pub fn clear(&self, target: Target, c: [f32; 4]) {
        // SAFETY: the framebuffer belongs to this context.
        unsafe {
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.way_into(target)));
            self.gl.clear_color(c[0], c[1], c[2], c[3]);
            self.gl.clear(glow::COLOR_BUFFER_BIT);
        }
    }

    /// Let nothing shine through `target`: materials of models leave their own numbers in its alpha.
    #[cfg(any(unix, test))]
    pub fn make_solid(&self, target: Target) {
        // SAFETY: the framebuffer belongs to this context.
        unsafe {
            self.gl.color_mask(false, false, false, true);
            self.clear(target, [0.0, 0.0, 0.0, 1.0]);
            self.gl.color_mask(true, true, true, true);
        }
    }

    pub fn read(&self, target: Target, out: &mut [u8]) {
        assert_eq!(out.len(), (target.tex.w * target.tex.h * 4) as usize);
        // SAFETY: the slice has exactly the size of the framebuffer.
        unsafe {
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.fbo));
            self.gl.read_pixels(
                0,
                0,
                target.tex.w as i32,
                target.tex.h as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(out),
            );
        }
    }
}
