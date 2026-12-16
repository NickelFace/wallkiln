// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! glsl_headers.rs — WallKiln's original implementations of the GLSL common
//! header files that Wallpaper Engine wallpaper shaders `#include`.
//!
//! When WallKiln compiles a shader extracted from a user's `scene.pkg`, it
//! injects these headers **before** the shader source, replacing the
//! `#include "common*.h"` directives.  This way the user's shaders compile
//! against an open-source drop-in rather than the proprietary originals.
//!
//! # How to add a new effect shader
//! 1. Write a GLSL fragment shader that calls the effect functions defined
//!    in `common_fragment.h` (see constants below).
//! 2. Add a new `EffectDef` variant in `format.rs`.
//! 3. Register the shader source as a constant here.
//! 4. In `we_scene.rs` (or `scene.rs`), add a match arm that creates a
//!    pipeline with the new shader.
//!
//! All shaders are GLSL 3.30 (OpenGL 3.3 / OpenGL ES 3.0 compatible).
//! wgpu's naga translator accepts this via the `glsl-in` feature.
//!
//! # Authorship
//! These are **original implementations** written for WallKiln.  They
//! provide the same function signatures as the Wallpaper Engine originals so
//! that community shaders compile, but all math is written from scratch.

// ── Uniform interface ─────────────────────────────────────────────────────────
//
// Every WE fragment shader receives these uniforms.  Our runtime must bind
// them before drawing any layer.

pub const UNIFORM_BLOCK: &str = r#"
// ── WallKiln standard uniforms ────────────────────────────────────────────────
// These match the names used by Wallpaper Engine shaders.
// (Original WallKiln implementation — same interface, independent math.)

uniform float g_Time;           // seconds since wallpaper start
uniform vec2  g_Resolution;     // viewport size in pixels
uniform vec2  g_TexelSize;      // 1.0 / g_Resolution
uniform vec3  g_CameraPosition; // camera world position (usually 0,0,1)
uniform mat4  g_ModelMatrix;    // model transform
uniform mat4  g_ViewMatrix;     // view transform
uniform mat4  g_ProjectionMatrix; // projection

// Textures — up to 8 bound simultaneously
uniform sampler2D g_Texture0;
uniform sampler2D g_Texture1;
uniform sampler2D g_Texture2;
uniform sampler2D g_Texture3;
uniform sampler2D g_Texture4;
uniform sampler2D g_Texture5;
uniform sampler2D g_Texture6;
uniform sampler2D g_Texture7;
"#;

// ── common.h ─────────────────────────────────────────────────────────────────

pub const COMMON_H: &str = r#"
// common.h — WallKiln original implementation
// Provides utility functions expected by Wallpaper Engine scene shaders.
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef COMMON_H
#define COMMON_H

// Map a UV coordinate through the layer's transform.
// In WE shaders this accounts for parallax, scroll, and rotation.
// WallKiln: identity transform by default; effects override this.
vec2 getTexCoord(vec2 uv) {
    return uv;
}

// Clamp a value to [0, 1].
float saturate(float v) {
    return clamp(v, 0.0, 1.0);
}
vec3 saturate3(vec3 v) {
    return clamp(v, vec3(0.0), vec3(1.0));
}
vec4 saturate4(vec4 v) {
    return clamp(v, vec4(0.0), vec4(1.0));
}

// Convert linear RGB to sRGB gamma.
vec3 linearToSrgb(vec3 c) {
    return mix(
        12.92 * c,
        1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055,
        step(0.0031308, c)
    );
}

// Convert sRGB gamma to linear.
vec3 srgbToLinear(vec3 c) {
    return mix(
        c / 12.92,
        pow((c + 0.055) / 1.055, vec3(2.4)),
        step(0.04045, c)
    );
}

// Smooth remap from [a,b] → [0,1].
float remap(float v, float a, float b) {
    return saturate((v - a) / (b - a));
}

// Snap a UV to the nearest texel centre (avoids sub-pixel bleed).
vec2 snapToTexel(vec2 uv, vec2 texelSize) {
    return (floor(uv / texelSize) + 0.5) * texelSize;
}

// 2D rotation matrix.
mat2 rotate2D(float angle) {
    float s = sin(angle);
    float c = cos(angle);
    return mat2(c, -s, s, c);
}

// Pseudo-random noise [0, 1] from a 2D seed.
float hash21(vec2 p) {
    p = fract(p * vec2(234.56, 789.01));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

// Value noise — smooth pseudo-random field.
float valueNoise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f); // smoothstep
    return mix(
        mix(hash21(i + vec2(0,0)), hash21(i + vec2(1,0)), u.x),
        mix(hash21(i + vec2(0,1)), hash21(i + vec2(1,1)), u.x),
        u.y
    );
}

#endif // COMMON_H
"#;

// ── common_blending.h ─────────────────────────────────────────────────────────

pub const COMMON_BLENDING_H: &str = r#"
// common_blending.h — WallKiln original implementation
// Standard Photoshop-compatible blend modes.
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef COMMON_BLENDING_H
#define COMMON_BLENDING_H

// Normal blend (Porter-Duff over).
vec4 BlendNormal(vec4 src, vec4 dst) {
    float a = src.a + dst.a * (1.0 - src.a);
    if (a < 0.0001) return vec4(0.0);
    vec3 rgb = (src.rgb * src.a + dst.rgb * dst.a * (1.0 - src.a)) / a;
    return vec4(rgb, a);
}

// Additive: src colour is added on top.
vec4 BlendAdd(vec4 src, vec4 dst) {
    return vec4(dst.rgb + src.rgb * src.a, dst.a);
}

// Multiply: each channel multiplied.
vec4 BlendMultiply(vec4 src, vec4 dst) {
    vec3 rgb = mix(dst.rgb, dst.rgb * src.rgb, src.a);
    return vec4(rgb, dst.a);
}

// Screen: inverted multiply.
vec4 BlendScreen(vec4 src, vec4 dst) {
    vec3 s   = src.rgb * src.a;
    vec3 rgb = 1.0 - (1.0 - dst.rgb) * (1.0 - s);
    return vec4(mix(dst.rgb, rgb, src.a), dst.a);
}

// Overlay: multiply or screen depending on luminance.
float _overlayChannel(float s, float d) {
    return d < 0.5
        ? 2.0 * s * d
        : 1.0 - 2.0 * (1.0 - s) * (1.0 - d);
}
vec4 BlendOverlay(vec4 src, vec4 dst) {
    vec3 rgb = vec3(
        _overlayChannel(src.r, dst.r),
        _overlayChannel(src.g, dst.g),
        _overlayChannel(src.b, dst.b)
    );
    return vec4(mix(dst.rgb, rgb, src.a), dst.a);
}

// Hard light (Overlay with src/dst swapped).
vec4 BlendHardLight(vec4 src, vec4 dst) {
    return BlendOverlay(dst, src);
}

// Soft light.
float _softLightChannel(float s, float d) {
    if (s <= 0.5)
        return d - (1.0 - 2.0*s) * d * (1.0 - d);
    float D = d < 0.25
        ? ((16.0*d - 12.0)*d + 4.0)*d
        : sqrt(d);
    return d + (2.0*s - 1.0) * (D - d);
}
vec4 BlendSoftLight(vec4 src, vec4 dst) {
    vec3 rgb = vec3(
        _softLightChannel(src.r, dst.r),
        _softLightChannel(src.g, dst.g),
        _softLightChannel(src.b, dst.b)
    );
    return vec4(mix(dst.rgb, rgb, src.a), dst.a);
}

// Translucent — same as normal blend; kept for WE shader compatibility.
vec4 BlendTranslucent(vec4 src, vec4 dst) {
    return BlendNormal(src, dst);
}

// Dispatch by WE blend mode integer (0=Normal, 1=Add, 2=Translucent,
// 3=Multiply, 4=Screen, 5=Overlay).
vec4 BlendByMode(vec4 src, vec4 dst, int mode) {
    if (mode == 1) return BlendAdd(src, dst);
    if (mode == 2) return BlendTranslucent(src, dst);
    if (mode == 3) return BlendMultiply(src, dst);
    if (mode == 4) return BlendScreen(src, dst);
    if (mode == 5) return BlendOverlay(src, dst);
    return BlendNormal(src, dst); // default: Normal
}

#endif // COMMON_BLENDING_H
"#;

// ── common_composite.h ────────────────────────────────────────────────────────

pub const COMMON_COMPOSITE_H: &str = r#"
// common_composite.h — WallKiln original implementation
// Alpha compositing helpers used by scene layers.
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef COMMON_COMPOSITE_H
#define COMMON_COMPOSITE_H

// Composite `src` over `dst` with explicit opacity [0,1].
vec4 Composite(vec4 src, vec4 dst, float opacity) {
    src.a *= opacity;
    float a = src.a + dst.a * (1.0 - src.a);
    if (a < 0.0001) return vec4(0.0);
    vec3 rgb = (src.rgb * src.a + dst.rgb * dst.a * (1.0 - src.a)) / a;
    return vec4(rgb, a);
}

// Pre-multiply alpha: colour channels already multiplied by alpha.
vec4 Premultiply(vec4 c) {
    return vec4(c.rgb * c.a, c.a);
}

// Undo pre-multiplication.
vec4 UnPremultiply(vec4 c) {
    if (c.a < 0.0001) return vec4(0.0);
    return vec4(c.rgb / c.a, c.a);
}

// Luminance (perceptual brightness) of a linear RGB colour.
float Luminance(vec3 rgb) {
    return dot(rgb, vec3(0.2126, 0.7152, 0.0722));
}

#endif // COMMON_COMPOSITE_H
"#;

// ── common_perspective.h ──────────────────────────────────────────────────────

pub const COMMON_PERSPECTIVE_H: &str = r#"
// common_perspective.h — WallKiln original implementation
// Perspective transform helpers for 3-D scene layers.
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef COMMON_PERSPECTIVE_H
#define COMMON_PERSPECTIVE_H

// Transform a 2-D UV coordinate using a 4×4 matrix.
// The UV is lifted to homogeneous coordinates (z=0, w=1), transformed, then
// projected back to 2-D by dividing by w.
vec2 PerspectiveTransform(vec2 uv, mat4 m) {
    vec4 h = m * vec4(uv, 0.0, 1.0);
    return h.xy / h.w;
}

// Build a perspective matrix for a simple "tilt" effect.
// `tilt` in [-1, 1]: positive values tilt the top away from the viewer.
mat4 TiltMatrix(float tilt) {
    float d = 1.0 - 0.3 * tilt;
    return mat4(
        1,     0,     0, 0,
        0,     1,     0, 0,
        0, 0.3*tilt, d, 0,
        0,     0,     0, 1
    );
}

// Apply a parallax offset given the mouse/cursor position.
// `uv`    — input UV [0,1]
// `mouse` — cursor in normalised screen coordinates [0,1]
// `depth` — parallax strength [0,1]; 0 = no shift
vec2 ParallaxOffset(vec2 uv, vec2 mouse, float depth) {
    // Convert mouse from [0,1] to [-0.5,0.5] centred
    vec2 offset = (mouse - 0.5) * depth * 0.1;
    return uv - offset;
}

#endif // COMMON_PERSPECTIVE_H
"#;

// ── common_fragment.h ─────────────────────────────────────────────────────────

pub const COMMON_FRAGMENT_H: &str = r#"
// common_fragment.h — WallKiln original implementation
// Fragment shader entry-point helpers and varying declarations.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// WE shaders typically declare their own `main()` and call back through
// these helpers.  WallKiln provides the same names so community shaders
// compile unmodified.

#ifndef COMMON_FRAGMENT_H
#define COMMON_FRAGMENT_H

// In / out declarations used by WE-style fragment shaders.
// Most shaders only need `v_TexCoord` and `gl_FragColor`.
in  vec2 v_TexCoord;     // UV from vertex shader
in  vec4 v_Color;        // per-vertex tint (usually vec4(1))
out vec4 glFragColor;    // final pixel colour

// Convenience: sample g_Texture0 with the layer UV.
vec4 sampleLayer(vec2 uv) {
    return texture(g_Texture0, uv);
}

// Apply a simple opacity fade to a colour.
vec4 applyOpacity(vec4 color, float opacity) {
    return vec4(color.rgb, color.a * opacity);
}

#endif // COMMON_FRAGMENT_H
"#;

// ── Effect shaders ────────────────────────────────────────────────────────────
//
// These are WallKiln's own fragment shaders for the built-in effects.
// They are compiled at run time and applied as post-process passes.

/// Tint effect: multiplies the layer colour by a solid colour.
pub const EFFECT_TINT_FRAG: &str = r#"
#version 330 core
in  vec2 v_TexCoord;
out vec4 glFragColor;
uniform sampler2D g_Texture0;
uniform vec3  u_TintColor;    // RGB tint [0,1]
uniform float u_TintStrength; // 0 = no tint, 1 = full tint

void main() {
    vec4 src = texture(g_Texture0, v_TexCoord);
    vec3 tinted = mix(src.rgb, src.rgb * u_TintColor, u_TintStrength);
    glFragColor = vec4(tinted, src.a);
}
"#;

/// Waves / ripple effect: sinusoidal UV distortion.
pub const EFFECT_WAVES_FRAG: &str = r#"
#version 330 core
in  vec2 v_TexCoord;
out vec4 glFragColor;
uniform sampler2D g_Texture0;
uniform float g_Time;
uniform float u_Amplitude;  // UV units, default 0.02
uniform float u_Frequency;  // cycles across image, default 4.0
uniform float u_Speed;      // animation speed multiplier, default 1.0

void main() {
    vec2 uv = v_TexCoord;
    // Horizontal sine wave displaces V; vertical sine wave displaces U.
    uv.y += sin(uv.x * u_Frequency * 6.28318 + g_Time * u_Speed) * u_Amplitude;
    uv.x += sin(uv.y * u_Frequency * 6.28318 + g_Time * u_Speed * 0.7) * u_Amplitude * 0.5;
    glFragColor = texture(g_Texture0, uv);
}
"#;

/// Scroll effect: constant-speed UV offset.
pub const EFFECT_SCROLL_FRAG: &str = r#"
#version 330 core
in  vec2 v_TexCoord;
out vec4 glFragColor;
uniform sampler2D g_Texture0;
uniform float g_Time;
uniform float u_SpeedX; // UV units per second (horizontal)
uniform float u_SpeedY; // UV units per second (vertical)

void main() {
    vec2 uv = fract(v_TexCoord + vec2(u_SpeedX, u_SpeedY) * g_Time);
    glFragColor = texture(g_Texture0, uv);
}
"#;

/// Blur effect: 9-tap Gaussian blur.
pub const EFFECT_BLUR_FRAG: &str = r#"
#version 330 core
in  vec2 v_TexCoord;
out vec4 glFragColor;
uniform sampler2D g_Texture0;
uniform vec2  g_TexelSize;   // 1 / resolution
uniform float u_Radius;      // blur radius in pixels

void main() {
    // 3x3 Gaussian kernel weights
    float w[9] = float[](0.0625, 0.125, 0.0625,
                          0.125,  0.25,  0.125,
                          0.0625, 0.125, 0.0625);
    vec2 offsets[9] = vec2[](
        vec2(-1,-1), vec2(0,-1), vec2(1,-1),
        vec2(-1, 0), vec2(0, 0), vec2(1, 0),
        vec2(-1, 1), vec2(0, 1), vec2(1, 1)
    );

    vec4 color = vec4(0.0);
    for (int i = 0; i < 9; i++) {
        vec2 uv = v_TexCoord + offsets[i] * g_TexelSize * u_Radius;
        color += texture(g_Texture0, uv) * w[i];
    }
    glFragColor = color;
}
"#;

/// Glow effect: additive blurred copy on top of original.
pub const EFFECT_GLOW_FRAG: &str = r#"
#version 330 core
in  vec2 v_TexCoord;
out vec4 glFragColor;
uniform sampler2D g_Texture0;
uniform vec2  g_TexelSize;
uniform float u_Radius;    // glow spread in pixels
uniform float u_Strength;  // glow intensity multiplier

void main() {
    // Simple box blur for the glow halo
    vec4 blur = vec4(0.0);
    int samples = 0;
    for (int dx = -2; dx <= 2; dx++) {
        for (int dy = -2; dy <= 2; dy++) {
            vec2 uv = v_TexCoord + vec2(float(dx), float(dy)) * g_TexelSize * u_Radius;
            blur += texture(g_Texture0, uv);
            samples++;
        }
    }
    blur /= float(samples);

    vec4 src = texture(g_Texture0, v_TexCoord);
    // Add the blurred copy (glow) on top of the sharp original
    glFragColor = src + blur * u_Strength;
}
"#;

// ── Header injection ──────────────────────────────────────────────────────────

/// Prepend WallKiln's common headers to a shader source string, replacing
/// `#include "common*.h"` directives.
///
/// This is called by the GLSL compiler stage before passing source to naga.
pub fn inject_headers(source: &str) -> String {
    // Replace known #include directives with inline content.
    // Unknown includes are left as-is (they will cause a compile error which
    // is reported to the user with a suggestion to file an issue).
    let mut out = String::with_capacity(source.len() + 4096);

    // Always prepend the uniform block so every shader has the standard uniforms.
    out.push_str(UNIFORM_BLOCK);
    out.push('\n');

    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed == r#"#include "common.h""# {
            out.push_str(COMMON_H);
        } else if trimmed == r#"#include "common_blending.h""# {
            out.push_str(COMMON_BLENDING_H);
        } else if trimmed == r#"#include "common_composite.h""# {
            out.push_str(COMMON_COMPOSITE_H);
        } else if trimmed == r#"#include "common_perspective.h""# {
            out.push_str(COMMON_PERSPECTIVE_H);
        } else if trimmed == r#"#include "common_fragment.h""# {
            out.push_str(COMMON_FRAGMENT_H);
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }

    out
}
