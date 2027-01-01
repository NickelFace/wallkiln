// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// The arithmetic of `src/grade.rs` in GLSL: for the Plasma plugin's shader (grade.py) and mpv's on Windows (showing.rs).
vec3 turn(vec3 c, float part) {
    float a = part * 6.2831853; vec3 k = vec3(0.57735);
    return c * cos(a) + cross(k, c) * sin(a) + k * dot(k, c) * (1.0 - cos(a));
}
vec3 graded(vec3 c, vec4 colour, vec4 filt, vec4 shadows, vec4 lights) {
    vec3 v = mix(vec3(0.5), c, colour.y) * colour.x;
    if (colour.w != 0.0) v = turn(v, colour.w);
    v = max(mix(vec3(max(v.r, max(v.g, v.b))), v, colour.z), vec3(0.0));
    if (filt.w > 0.0) {
        vec3 f = clamp(v, 0.0, 1.0);
        float grey = dot(f, vec3(0.2126, 0.7152, 0.0722));
        vec3 t;
        if (shadows.w > 0.5) {
            float step4 = floor(sqrt(grey) * 4.0);
            t = step4 < 1.0 ? vec3(0.09, 0.16, 0.10) : step4 < 2.0 ? vec3(0.24, 0.38, 0.22)
                : step4 < 3.0 ? vec3(0.52, 0.65, 0.31) : vec3(0.78, 0.86, 0.55);
        } else {
            t = clamp((mix(vec3(grey), f, filt.x) - 0.5) * filt.y + 0.5, 0.0, 1.0);
            t = pow(t, vec3(1.0 / filt.z));
            t = clamp(shadows.rgb + t * (lights.rgb - shadows.rgb), 0.0, 1.0);
        }
        v = mix(v, t, filt.w);
    }
    return v;
}
