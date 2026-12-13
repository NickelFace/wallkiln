// SPDX-License-Identifier: GPL-3.0-or-later
// WallKiln's own minimal helpers, used when no other common.h is available.
#define M_PI 3.14159265359
#define M_PI_HALF 1.57079632679
#define M_PI_2 6.28318530718
#define SQRT_2 1.41421356237
#define SQRT_3 1.73205080756
vec2 rotateVec2(vec2 v, float a) { float c = cos(a), s = sin(a); return vec2(c * v.x - s * v.y, s * v.x + c * v.y); }
float greyscale(vec3 c) { return dot(c, vec3(0.299, 0.587, 0.114)); }
vec3 hsv2rgb(vec3 c) { vec3 p = abs(fract(c.xxx + vec3(0.0, 2.0, 1.0) / 3.0) * 6.0 - 3.0); return c.z * mix(vec3(1.0), clamp(p - 1.0, 0.0, 1.0), c.y); }
vec3 rgb2hsv(vec3 c) {
    float hi = max(c.r, max(c.g, c.b)), d = hi - min(c.r, min(c.g, c.b)), h = 0.0;
    if (d > 0.0) h = (hi == c.r) ? (c.g - c.b) / d : (hi == c.g) ? 2.0 + (c.b - c.r) / d : 4.0 + (c.r - c.g) / d;
    return vec3(fract(h / 6.0), hi > 0.0 ? d / hi : 0.0, hi);
}
