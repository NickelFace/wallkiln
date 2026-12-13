// SPDX-License-Identifier: GPL-3.0-or-later
// Fallback: only normal blending; other modes need the full header.
vec3 ApplyBlending(const int mode, in vec3 a, in vec3 b, in float opacity) { return mix(a, b, opacity); }
