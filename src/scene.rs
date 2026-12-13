// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! scene.rs — GPU-based scene renderer using wgpu.
//!
//! This module owns the WGSL shaders, the render pipeline, and the per-frame
//! uniform buffer.  It knows nothing about Wayland surfaces — it just draws
//! pixels into whatever `wgpu::TextureView` you give it.
//!
//! # How wgpu rendering works (brief intro)
//!
//! 1. A **Device** represents the GPU (logical device).
//! 2. A **Queue** accepts lists of commands to execute on the GPU.
//! 3. A **RenderPipeline** bundles shaders + vertex layout + pixel format.
//! 4. Each frame we build a **CommandEncoder**, record a render pass into it,
//!    then submit the finished encoder to the queue.
//! 5. The GPU runs the pipeline, writing pixels into a **TextureView**.

use anyhow::Result;
use bytemuck::{Pod, Zeroable};
use wgpu::{self, util::DeviceExt};

// ── Shader source ─────────────────────────────────────────────────────────────

/// WGSL source for the animated gradient scene.
///
/// WGSL ("WebGPU Shading Language") compiles to any GPU backend.
/// Comments inside explain every construct for learners.
const GRADIENT_WGSL: &str = r#"
// ============================================================
//  Uniform buffer — data we upload from CPU to GPU each frame
// ============================================================
//
// In WGSL, `var<uniform>` means "read-only data provided by the app".
// The layout must match the Rust struct `Uniforms` exactly.
// @group(0) @binding(0) selects slot 0 in bind-group 0.

struct Uniforms {
    time:    f32,  // seconds since start  (drives animation)
    width:   f32,  // viewport width  in pixels
    height:  f32,  // viewport height in pixels
    _pad:    f32,  // padding — WGSL requires structs to be 16-byte aligned
}
@group(0) @binding(0) var<uniform> u: Uniforms;

// ============================================================
//  Vertex shader
// ============================================================
//
// A vertex shader runs once per vertex and must output a clip-space position.
// We use the "big triangle" trick: generate three vertices that together form
// a triangle large enough to cover the entire screen.  No vertex buffer needed.

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    // UV layout:  v0=(0,0)  v1=(2,0)  v2=(0,2)
    // In NDC the triangle spans from (-1,-1) to (3,3), covering the viewport.
    let uv = vec2<f32>(
        f32(vi & 1u) * 2.0,   // 0, 2, 0
        f32(vi >> 1u) * 2.0,  // 0, 0, 2
    );
    return vec4<f32>(uv * 2.0 - vec2<f32>(1.0, 1.0), 0.0, 1.0);
}

// ============================================================
//  Fragment shader — "gradient" scene
// ============================================================
//
// A fragment shader runs once per pixel and must output a colour.
// @location(0) writes to the first colour attachment (the render target).

@fragment
fn fs_gradient(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    // Normalize pixel coordinates to [0, 1] range
    let p = pos.xy / vec2<f32>(u.width, u.height);

    // Slow the animation down — 0.3 × seconds feels natural for a background
    let t = u.time * 0.3;

    // Three sine waves at different axes and speeds.
    // sin() lives in [-1,1]; multiply+add converts that to [0,1].
    let r = 0.5 + 0.5 * sin(t * 0.7  + p.x * 2.5);
    let g = 0.5 + 0.5 * sin(t * 0.9  + p.y * 2.5 + 2.094);   // 2.094 ≈ 2π/3
    let b = 0.5 + 0.5 * sin(t * 1.1  + (p.x + p.y) * 2.0 + 4.189); // 4.189 ≈ 4π/3

    // Darken to make it comfortable as a desktop background
    return vec4<f32>(r * 0.4, g * 0.5, b * 0.9, 1.0);
}

// ============================================================
//  Fragment shader — "nebula" scene
// ============================================================
//
// A darker, starfield-like appearance — good for dark themes.

@fragment
fn fs_nebula(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p  = pos.xy / vec2<f32>(u.width, u.height);
    let t  = u.time * 0.1;
    let cx = p.x - 0.5;
    let cy = p.y - 0.5;
    let d  = sqrt(cx * cx + cy * cy);                   // distance from centre
    let angle = atan2(cy, cx);                           // angle around centre

    // Spiral arms via angle + distance
    let swirl = sin(angle * 3.0 + d * 8.0 - t * 2.0) * 0.5 + 0.5;
    let glow  = exp(-d * 4.0);                           // bright at centre

    let r = swirl * 0.3 * glow + 0.0;
    let g = swirl * 0.2 * glow + 0.05;
    let b = swirl * 0.6 * glow + 0.15;

    return vec4<f32>(r, g, b, 1.0);
}
"#;

const PICTURE_WGSL: &str = r#"
struct Uniforms { time: f32, width: f32, height: f32, pad: f32 }
@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let screen = vec2<f32>(u.width, u.height);
    let size = vec2<f32>(textureDimensions(tex));
    let scale = max(screen.x / size.x, screen.y / size.y);
    let uv = (pos.xy - screen * 0.5) / (size * scale) + 0.5;
    return textureSample(tex, samp, uv);
}
"#;

// ── CPU-side uniform struct ───────────────────────────────────────────────────

/// Must match the WGSL `Uniforms` struct above byte-for-byte.
///
/// `#[repr(C)]` guarantees C-compatible memory layout.
/// `Pod` ("Plain Old Data") + `Zeroable` tell bytemuck we can safely cast
/// this struct to `&[u8]` for uploading to the GPU.
#[repr(C)]
#[derive(Debug, Copy, Clone, Pod, Zeroable)]
pub struct Uniforms {
    pub time:   f32,
    pub width:  f32,
    pub height: f32,
    pub _pad:   f32,
}

// ── SceneRenderer ─────────────────────────────────────────────────────────────

/// Owns all GPU objects needed to render one wallpaper scene.
///
/// Create with [`SceneRenderer::new`], then call [`SceneRenderer::render`]
/// every frame.
pub struct SceneRenderer {
    pub device:         wgpu::Device,
    pub queue:          wgpu::Queue,
    pipeline:           wgpu::RenderPipeline,
    uniform_buffer:     wgpu::Buffer,
    bind_group:         wgpu::BindGroup,
    /// Set when a still picture is shown instead of a built-in shader.
    picture:            Option<(wgpu::RenderPipeline, wgpu::BindGroup)>,
}

impl SceneRenderer {
    /// Create a new renderer for the given texture format.
    ///
    /// `format` must match the render target (the Wayland surface texture, or
    /// `Rgba8Unorm` for the offscreen screenshot path).
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat, scene: &str) -> Result<Self> {
        // ── Shader module ────────────────────────────────────────────────────
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label:  Some("wallpaper_shader"),
            source: wgpu::ShaderSource::Wgsl(GRADIENT_WGSL.into()),
        });

        // ── Uniform buffer ───────────────────────────────────────────────────
        // We allocate a buffer once and update it each frame with `queue.write_buffer`.
        let initial_uniforms = Uniforms { time: 0.0, width: 1920.0, height: 1080.0, _pad: 0.0 };
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label:    Some("uniform_buffer"),
            contents: bytemuck::bytes_of(&initial_uniforms),
            usage:    wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        // ── Bind group layout ────────────────────────────────────────────────
        // A bind group layout describes *what* is bound at each slot.
        // This matches @group(0) @binding(0) in the shader.
        let bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("uniform_bgl"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding:    0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty:         wgpu::BindingType::Buffer {
                        ty:                 wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size:   None,
                    },
                    count:      None,
                }],
            });

        // ── Bind group ───────────────────────────────────────────────────────
        // A bind group is the actual binding: "use *this* buffer at slot 0".
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label:   Some("uniform_bg"),
            layout:  &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding:  0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        // ── Pipeline layout ──────────────────────────────────────────────────
        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label:                Some("pipeline_layout"),
                bind_group_layouts:   &[&bind_group_layout],
                push_constant_ranges: &[],
            });

        // Choose the fragment shader entry point based on the scene name.
        let fs_entry = match scene {
            "nebula" => "fs_nebula",
            _        => "fs_gradient",   // default
        };

        // ── Render pipeline ──────────────────────────────────────────────────
        // The pipeline bundles shaders + primitive topology + pixel format.
        // Once compiled on the GPU, it's cheap to use each frame.
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label:  Some("wallpaper_pipeline"),
            layout: Some(&pipeline_layout),

            vertex: wgpu::VertexState {
                module:      &shader,
                entry_point: "vs_main",
                buffers:     &[],       // no vertex buffer — positions are computed in the shader
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },

            fragment: Some(wgpu::FragmentState {
                module:      &shader,
                entry_point: fs_entry,
                targets:     &[Some(wgpu::ColorTargetState {
                    format,
                    blend:      Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),

            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },

            depth_stencil:  None,     // no depth buffer needed for 2D wallpapers
            multisample:    wgpu::MultisampleState::default(),
            multiview:      None,
            cache:          None,
        });

        Ok(Self { device, queue, pipeline, uniform_buffer, bind_group, picture: None })
    }

    /// Show `img`, scaled to cover the whole target.
    pub fn set_picture(&mut self, format: wgpu::TextureFormat, img: &image::RgbaImage) -> Result<()> {
        let max = self.device.limits().max_texture_dimension_2d;
        anyhow::ensure!(img.width() <= max && img.height() <= max, "picture larger than {max}px");
        let size = wgpu::Extent3d { width: img.width(), height: img.height(), depth_or_array_layers: 1 };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            texture.as_image_copy(),
            img,
            wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(img.width() * 4), rows_per_image: None },
            size,
        );
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("picture_shader"),
            source: wgpu::ShaderSource::Wgsl(PICTURE_WGSL.into()),
        });
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("picture_pipeline"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs",
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs",
                targets: &[Some(format.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let view = texture.create_view(&Default::default());
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("picture_bg"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.uniform_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        self.picture = Some((pipeline, group));
        Ok(())
    }

    /// Upload per-frame uniform data and record one render pass into `view`.
    pub fn render(&self, view: &wgpu::TextureView, width: u32, height: u32, time_secs: f32) -> Result<()> {
        // Upload updated uniforms (time + size) to the GPU buffer
        let uniforms = Uniforms {
            time:   time_secs,
            width:  width as f32,
            height: height as f32,
            _pad:   0.0,
        };
        self.queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));

        // Build a command list
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("frame_encoder"),
        });

        // Begin a render pass — this clears the target and runs the pipeline
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("wallpaper_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        // Clear to black before drawing (the shader covers everything anyway)
                        load:  wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes:         None,
                occlusion_query_set:      None,
            });

            let (pipeline, bind_group) = match &self.picture {
                Some((p, g)) => (p, g),
                None => (&self.pipeline, &self.bind_group),
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind_group, &[]);
            // Draw 3 vertices (the big-triangle trick in the vertex shader)
            pass.draw(0..3, 0..1);
        }

        // Submit the command list to the GPU
        self.queue.submit(std::iter::once(encoder.finish()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws a still picture offscreen and reads it back: covers the shader,
    /// the bind group and the texture upload used on the desktop.
    #[test]
    fn picture_reaches_the_target() {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).expect("GPU");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default(), None)).expect("device");
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut r = SceneRenderer::new(device, queue, format, "gradient").unwrap();
        let red = image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 10, 20, 255]));
        r.set_picture(format, &red).unwrap();

        let size = wgpu::Extent3d { width: 64, height: 32, depth_or_array_layers: 1 };
        let target = r.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        r.render(&target.create_view(&Default::default()), 64, 32, 0.0).unwrap();

        let buffer = r.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 256 * 32,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = r.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::ImageCopyBuffer {
                buffer: &buffer,
                layout: wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: None },
            },
            size,
        );
        r.queue.submit([enc.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |m| m.unwrap());
        let _ = r.device.poll(wgpu::Maintain::Wait);
        assert_eq!(&buffer.slice(..).get_mapped_range()[..4], &[200, 10, 20, 255]);
    }
}
