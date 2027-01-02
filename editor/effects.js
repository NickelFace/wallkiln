// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// effects.js — the list of effects a layer can have. It goes into the
// wallpaper between model.js and player.js.
//
// A layer with effects is drawn on a sheet of its own first. Then every effect
// makes a new picture of the one before it, in WebGL. An effect is
//   { id, kind, on, mask, … } with the values named in KINDS;
// its mask is a picture that says by its alpha where it acts.
//
// The code of an effect is one of two functions. `vec2 bend(vec2 uv)` says how
// far to look away, in pixels; under a soft mask it looks less far away.
// `vec4 paint(vec2 uv)` gives the new colour, mixed with the old one by the
// mask. Colours are multiplied by their alpha.
'use strict';
class WallKilnEffects {
    static MOST = 8; // effects of one layer
    static LAMPS = 4;
    static DROPS = 12;
    // Of a number: the value at first, the least, the most, and 'px' when it grows with the wallpaper.
    static KINDS = {
        scroll: { of: { x: [40, -2000, 2000, 'px'], y: [0, -2000, 2000, 'px'] }, calc: (e, o) => ({ x: e.x * o.time / o.w % 1, y: e.y * o.time / o.h % 1 }), moves: e => e.x || e.y,
            code: 'vec4 paint(vec2 uv) { vec2 m = (uv * size - rim) / (size - 2.0 * rim); return at((fract(m - vec2(x, y)) * (size - 2.0 * rim) + rim) / size); }' },
        shake: { of: { amount: [6, 0, 200, 'px'], speed: [50, 0, 400] }, reach: e => e.amount, moves: e => e.amount && e.speed,
            code: 'vec2 bend(vec2 uv) { float t = time * speed / 12.0; return amount * (vec2(noise(vec2(t, 1.5)), noise(vec2(7.5, t))) * 2.0 - 1.0); }' },
        spin: { of: { speed: [20, -720, 720], cx: [50, 0, 100], cy: [50, 0, 100] }, calc: (e, o) => ({ speed: e.speed * o.time % 360 }), moves: e => e.speed,
            code: 'vec4 paint(vec2 uv) { vec2 c = inside(vec2(cx, cy) / 100.0), d = (uv - c) * size; float a = -radians(speed); return only(c + vec2(d.x * cos(a) - d.y * sin(a), d.x * sin(a) + d.y * cos(a)) / size); }' },
        pulse: { of: { amount: [40, 0, 100], speed: [50, 0, 400] }, moves: e => e.amount && e.speed,
            code: 'vec4 paint(vec2 uv) { vec4 c = at(uv); float k = 1.0 + amount / 100.0 * sin(time * speed / 25.0); return vec4(min(c.rgb * k, c.a), c.a); }' },
        ripple: { of: { amount: [6, 0, 120, 'px'], size: [60, 5, 1000, 'px'], speed: [50, 0, 400] }, reach: e => e.amount, moves: e => e.amount && e.speed,
            code: 'vec2 bend(vec2 uv) { vec2 p = uv * size / long_; float t = time * speed / 40.0; return amount * (vec2(noise(p + vec2(t, 0.0)), noise(p * 1.3 + vec2(3.7, -t))) + vec2(noise(p * 2.1 - vec2(t, t)), noise(p * 1.9 + vec2(t, 9.1))) - 1.0); }' },
        waves: { of: { amount: [14, 0, 200, 'px'], size: [240, 10, 2000, 'px'], speed: [50, -400, 400], dir: [90, -180, 180] }, reach: e => e.amount, moves: e => e.amount && e.speed,
            code: 'vec2 bend(vec2 uv) { vec2 d = vec2(cos(radians(dir)), sin(radians(dir))), n = vec2(-d.y, d.x); return n * amount * sin(dot(uv * size, d) / long_ * 6.2831853 - time * speed / 25.0); }' },
        sway: { of: { amount: [16, 0, 200, 'px'], size: [220, 10, 2000, 'px'], speed: [50, 0, 400] }, reach: e => e.amount, moves: e => e.amount && e.speed,
            code: 'vec2 bend(vec2 uv) { vec2 p = uv * size / long_; float t = time * speed / 50.0, gust = 0.4 + 0.6 * noise(vec2(p.x * 0.4 - t * 0.7, 2.0)), a = sin(t * 2.1 + noise(p) * 6.28) + 0.4 * sin(t * 5.3 + noise(p * 2.7) * 6.28); return amount * gust * vec2(a, 0.25 * a * a - 0.2) / 1.4; }' },
        twirl: { of: { amount: [90, -720, 720], size: [50, 1, 150], cx: [50, 0, 100], cy: [50, 0, 100], speed: [0, 0, 400] }, moves: e => e.speed && e.amount,
            code: 'vec4 paint(vec2 uv) { vec2 c = inside(vec2(cx, cy) / 100.0), d = (uv - c) * size; float far = length(d) / (min(size.x, size.y) * long_ / 100.0), k = max(0.0, 1.0 - far), a = -radians(amount) * k * k * (speed > 0.0 ? sin(time * speed / 50.0) : 1.0); return at(c + vec2(d.x * cos(a) - d.y * sin(a), d.x * sin(a) + d.y * cos(a)) / size); }' },
        fisheye: { of: { amount: [50, -100, 100], size: [80, 5, 150], cx: [50, 0, 100], cy: [50, 0, 100] },
            code: 'vec4 paint(vec2 uv) { vec2 c = inside(vec2(cx, cy) / 100.0), d = (uv - c) * size; float r = min(size.x, size.y) * long_ / 100.0, far = length(d) / r; if (far >= 1.0) return at(uv); return at(c + d * mix(1.0, pow(max(far, 1e-3), amount / 100.0), 1.0 - far * far) / size); }' },
        perspective: { of: { tiltX: [0, -80, 80], tiltY: [30, -80, 80] },
            code: 'vec4 paint(vec2 uv) { vec2 d = (uv - 0.5) * size; float eye = 1.6 * max(size.x, size.y), sx = sin(radians(tiltX)), cx_ = cos(radians(tiltX)), sy = sin(radians(tiltY)), cy_ = cos(radians(tiltY)); vec3 u = vec3(cy_, sx * sy, -cx_ * sy), v = vec3(0.0, cx_, sx), ray = vec3(d, -eye), n = cross(u, v); float k = dot(n, ray); if (k * n.z >= 0.0) return vec4(0.0); vec3 hit = vec3(0.0, 0.0, eye) + ray * (-eye * n.z / k); return only(0.5 + vec2(dot(hit, u), dot(hit, v)) / size); }' },
        reflection: { of: { at: [60, 0, 100], amount: [70, 0, 100], wave: [6, 0, 100, 'px'], speed: [50, 0, 400] }, moves: e => e.wave && e.speed && e.amount,
            code: 'vec4 paint(vec2 uv) { float line = inside(vec2(0.0, at_ / 100.0)).y; if (uv.y < line) return at(uv); float deep = uv.y - line, t = time * speed / 25.0; vec4 c = at(uv), m = at(vec2(uv.x + wave / size.x * sin(deep * 90.0 / (0.3 + deep) + t) * min(1.0, deep * 12.0), line - deep)); return mix(c, m, amount / 100.0 * (1.0 - 0.5 * deep / max(0.01, 1.0 - line))); }' },
        cursor: { of: { amount: [14, 0, 100, 'px'], size: [90, 10, 600, 'px'], speed: [50, 5, 400] }, mouse: true, moves: (e, o) => o.drops > 0,
            code: `vec2 bend(vec2 uv) { vec2 sum = vec2(0.0); for (int i = 0; i < ${WallKilnEffects.DROPS}; i++) { vec4 d = drops[i]; if (d.w <= 0.0) continue; vec2 v = uv * size - d.xy; float far = length(v), ring = d.z * speed * 6.0, k = exp(-pow((far - ring) / long_, 2.0) * 3.0) * exp(-d.z * 1.6); sum += v / max(far, 1.0) * sin((far - ring) / long_ * 6.2831853) * k * d.w; } return sum * amount; }` },
        // Soft edges: every point looks as far as it is near itself, which bends sharp edges of the depth. Solid edges: it
        // looks for the nearest thing that comes to lie here, so a near thing moves in one piece and covers what is behind it.
        depth: { of: { amount: [40, -300, 300, 'px'], edges: ['soft', 'solid'] }, asset: true, look: true, whole: true,
            code: `float near_(vec2 m) { m = clamp(m, 0.0, 1.0); return has > 0.5 ? texture2D(other, m).r : masked > 0.5 ? texture2D(mask, m).a : 0.5; }
                vec2 bend(vec2 uv) {
                    vec2 m = (uv * size - rim) / (size - 2.0 * rim), far = look * amount;
                    if (edges == 0) return far * (near_(m) - 0.5);
                    float k = 1.0, before = 1.0;
                    for (int i = 0; i <= 32; i++) {
                        k = 1.0 - float(i) / 32.0;
                        if (near_(m + far * (k - 0.5) / (size - 2.0 * rim)) >= k) {
                            // Between the last miss and this hit, ever closer.
                            for (int j = 0; j < 6; j++) { float mid = (k + before) * 0.5; if (near_(m + far * (mid - 0.5) / (size - 2.0 * rim)) >= mid) k = mid; else before = mid; }
                            return far * (k - 0.5);
                        }
                        before = k;
                    }
                    return -0.5 * far;
                }` },
        tint: { of: { color: '#d9713c', amount: [60, 0, 100] },
            code: 'vec4 paint(vec2 uv) { vec4 c = at(uv); return vec4(mix(c.rgb, dot(c.rgb, GREY) * color * 1.6, amount / 100.0), c.a); }' },
        chroma: { of: { amount: [6, 0, 100, 'px'], dir: [0, -180, 180] }, reach: e => e.amount,
            code: 'vec4 paint(vec2 uv) { vec2 d = vec2(cos(radians(dir)), sin(radians(dir))) * amount / size; vec4 r = at(uv + d), g = at(uv), b = at(uv - d); return vec4(r.r, g.g, b.b, max(g.a, max(r.a, b.a))); }' },
        grain: { of: { amount: [25, 0, 100], size: [2, 1, 20, 'px'], speed: [50, 0, 100] }, moves: e => e.amount && e.speed,
            code: 'vec4 paint(vec2 uv) { vec4 c = at(uv); float n = hash(floor(uv * size / long_) + floor(mod(time * speed / 2.5, 997.0)) * 17.0) - 0.5; return vec4(clamp(c.rgb + n * amount / 100.0 * c.a, 0.0, c.a), c.a); }' },
        vhs: { of: { amount: [50, 0, 100], speed: [50, 0, 400] }, moves: e => e.amount && e.speed,
            code: 'vec4 paint(vec2 uv) { float k = amount / 100.0, t = time * speed / 50.0, y = uv.y * size.y, roll = smoothstep(0.96, 1.0, fract(uv.y * 0.7 - t * 0.13)), off = (noise(vec2(y / 3.0, t * 24.0)) - 0.5) * (3.0 + 60.0 * roll) * k / size.x, d = 5.0 * k / size.x; vec4 c = at(uv + vec2(off, 0.0)); vec3 v = vec3(at(uv + vec2(off + d, 0.0)).r, c.g, at(uv + vec2(off - d, 0.0)).b); v *= 1.0 - 0.22 * k * (0.5 + 0.5 * sin(y * 1.6)); v += (hash(vec2(floor(y / 2.0), floor(uv.x * size.x / 6.0) + floor(mod(t * 24.0, 997.0)))) - 0.5) * 0.16 * k * c.a; return vec4(clamp(v, 0.0, c.a), c.a); }' },
        radial: { of: { amount: [20, 0, 100], cx: [50, 0, 100], cy: [50, 0, 100] },
            code: 'vec4 paint(vec2 uv) { vec2 c = inside(vec2(cx, cy) / 100.0); vec4 sum = vec4(0.0); for (int i = 0; i < 24; i++) sum += at(c + (uv - c) * (1.0 - amount / 200.0 * float(i) / 23.0)); return sum / 24.0; }' },
        smear: { of: { amount: [40, 0, 400, 'px'], dir: [0, -180, 180] }, reach: e => e.amount / 2,
            code: 'vec4 paint(vec2 uv) { vec2 d = vec2(cos(radians(dir)), sin(radians(dir))) * amount / size; vec4 sum = vec4(0.0); for (int i = 0; i < 24; i++) sum += at(uv + d * (float(i) / 23.0 - 0.5)); return sum / 24.0; }' },
        shine: { of: { color: '#ffffff', amount: [60, 0, 200], size: [160, 5, 2000, 'px'], dir: [20, -180, 180], speed: [50, 0, 400], wait: [2, 0, 60] }, moves: e => e.amount && e.speed,
            code: 'vec4 paint(vec2 uv) { vec4 c = at(uv); vec2 d = vec2(cos(radians(dir)), sin(radians(dir))); float whole = abs(d.x) * size.x + abs(d.y) * size.y + 2.0 * long_, run = 50.0 / max(1.0, speed) * 1.6, t = mod(time, run + wait) / run, far = dot((uv - 0.5) * size, d) + whole / 2.0 - t * whole, k = exp(-pow(far / long_ * 2.0, 2.0)); return vec4(min(c.rgb + color * k * amount / 100.0 * c.a, c.a), c.a); }' },
        rays: { of: { color: '#fff1c9', amount: [70, 0, 300], cx: [50, -50, 150], cy: [0, -50, 150], long: [60, 5, 100], from: [60, 0, 100] },
            code: 'vec4 paint(vec2 uv) { vec4 c = at(uv); vec2 s = inside(vec2(cx, cy) / 100.0), step_ = (s - uv) * length_ / 100.0 / 32.0, p = uv; vec3 sum = vec3(0.0); float k = 1.0, low = from / 100.0; for (int i = 0; i < 32; i++) { p += step_; vec4 a = only(p); sum += a.rgb * smoothstep(low, min(1.0, low + 0.25) + 0.001, dot(a.rgb, GREY)) * k; k *= 0.955; } return vec4(min(c.rgb + sum / 16.0 * color * amount / 100.0 * c.a, c.a), c.a); }' },
        key: { of: { color: '#00ff00', near: [25, 0, 100], soft: [10, 0, 100] },
            code: 'vec4 paint(vec2 uv) { vec4 c = at(uv); if (c.a <= 0.0) return c; return c * smoothstep(near / 100.0, near / 100.0 + soft / 100.0 + 0.001, distance(c.rgb / c.a, color) / 1.2); }' },
        edges: { of: { color: '#ffc24b', amount: [100, 0, 300], size: [2, 1, 20, 'px'], keep: [100, 0, 100] },
            code: 'float grey(vec2 p) { vec4 c = at(p); return dot(c.rgb, GREY) + c.a * 0.5; } vec4 paint(vec2 uv) { vec2 d = long_ / size; float a = grey(uv - d), b = grey(uv + vec2(0.0, -d.y)), c = grey(uv + vec2(d.x, -d.y)), e = grey(uv - vec2(d.x, 0.0)), f = grey(uv + vec2(d.x, 0.0)), g = grey(uv + vec2(-d.x, d.y)), h = grey(uv + vec2(0.0, d.y)), i = grey(uv + d); float k = min(1.0, length(vec2(c + 2.0 * f + i - a - 2.0 * e - g, g + 2.0 * h + i - a - 2.0 * b - c)) * amount / 100.0); vec4 o = at(uv) * keep / 100.0; return vec4(mix(o.rgb, color, k), max(o.a, k)); }' },
        blend: { of: { amount: [50, 0, 100], how: ['normal', 'multiply', 'screen', 'add'] }, asset: true, layer: true,
            code: 'vec4 paint(vec2 uv) { vec4 c = at(uv); if (has < 0.5) return c; vec4 b = texture2D(other, clamp((uv * size - rim) / (size - 2.0 * rim), 0.0, 1.0)); vec4 r = how == 0 ? b + c * (1.0 - b.a) : how == 1 ? vec4(c.rgb * (b.rgb + 1.0 - b.a), c.a) : how == 2 ? vec4(c.rgb + b.rgb * c.a - c.rgb * b.rgb, c.a) : vec4(min(c.rgb + b.rgb * c.a, c.a), c.a); return mix(c, r, amount / 100.0); }' },
        bloom: { of: { amount: [80, 0, 400], from: [60, 0, 100], size: [40, 2, 200, 'px'] }, reach: e => e.size * 2, wide: true,
            code: 'vec4 paint(vec2 uv) { vec4 c = at(uv), b = texture2D(other, uv) * amount / 100.0; return min(vec4(c.rgb + b.rgb, max(c.a, max(b.r, max(b.g, b.b)))), 1.0); }' },
        // Rain on a window: small drops that come and go, and larger ones that run down and leave a clear way in the mist.
        drops: { of: { amount: [55, 0, 100], size: [26, 6, 200, 'px'], speed: [50, 0, 400], lens: [60, 0, 100], mist: [30, 0, 100] }, moves: e => e.amount && e.speed,
            code: `vec3 seen_; float clear_;
                // A drop: d from its middle in parts of its radius r. Through it the picture is seen small and upside down.
                void drop(vec2 p, vec2 d, float r) {
                    float far = length(d); if (r < 2.5 || far >= 1.0) return;
                    float edge = 1.0 - smoothstep(1.0 - min(0.5, 1.5 / r), 1.0, far);
                    vec3 c = at((p - d * r * lens / 100.0 * 5.0 * (0.4 + 0.6 * far)) / size).rgb;
                    c *= 1.0 - 0.45 * smoothstep(0.55, 1.0, far) * (0.6 - 0.4 * d.y);
                    c += 0.55 * pow(max(0.0, 1.0 - 3.0 * length(d - vec2(-0.32, -0.42))), 2.0) + 0.1 * smoothstep(0.1, 0.9, d.y) * (1.0 - far);
                    seen_ = mix(seen_, c, edge); clear_ = max(clear_, edge);
                }
                float way(float i, float y, float wide) { return (i + 0.5 + (noise(vec2(y / wide * 0.8, i * 7.3)) - 0.5) * 0.36) * wide; }
                void running(vec2 p, float t) {
                    float wide = long_ * 5.0, i = floor(p.x / wide), a = hash(vec2(i, 3.1)), b = hash(vec2(i, 8.7));
                    if (hash(vec2(i, 11.9)) >= amount / 100.0) return;
                    // It starts above the picture and is gone, with its way, below it.
                    float run = size.y + wide * 8.0, v = long_ * (2.0 + 4.0 * b), gone = mod(t * v + a * run, run), y = gone - wide * 2.0 + sin(gone / wide * 2.5 + a * 6.28) * wide * 0.3;
                    float r = long_ * (0.6 + 0.3 * b), x = way(i, y, wide);
                    float back = y - p.y, long_way = wide * 5.0;
                    if (back > 0.0 && back < long_way) {
                        float left = 1.0 - back / long_way, off = abs(p.x - way(i, p.y, wide));
                        clear_ = max(clear_, (1.0 - smoothstep(r * 0.35, r * 0.8, off)) * left);
                        // What stays behind on the glass.
                        float step_ = r * 1.5, j = floor(p.y / step_), at_y = (j + 0.5) * step_, h = hash(vec2(i + 31.0, j));
                        float small = r * 0.36 * h * smoothstep(0.0, 0.35, left) * smoothstep(r, r * 2.5, y - at_y);
                        drop(p, (p - vec2(way(i, at_y, wide) + (h - 0.5) * r * 0.6, at_y)) / max(small, 0.001), small);
                    }
                    vec2 d = (p - vec2(x, y)) / vec2(r, r * 1.2); d.x *= 1.0 + max(0.0, -d.y) * 0.5;
                    drop(p, d, r);
                }
                void standing(vec2 p, float t, float cell, float seed, float wiped) {
                    vec2 id = floor(p / cell); float n = hash(id + seed);
                    if (hash(id.yx + seed + 19.0) >= amount / 100.0) return;
                    vec2 c = (id + 0.32 + 0.36 * vec2(hash(id + seed + 5.0), hash(id + seed + 9.0))) * cell;
                    float age = fract(t * (0.015 + 0.04 * hash(id + seed + 13.0)) + n);
                    float r = cell * (0.1 + 0.2 * n * n) * smoothstep(0.0, 0.05, age) * (1.0 - smoothstep(0.75, 1.0, age)) * (1.0 - wiped);
                    drop(p, (p - c) / max(r, 0.001), r);
                }
                vec4 paint(vec2 uv) {
                    vec4 c = at(uv); vec2 p = uv * size; float t = time * speed / 50.0, haze = mist / 100.0;
                    seen_ = c.rgb; clear_ = 0.0;
                    // The way of the running drops first: it wipes the small ones.
                    running(p, t);
                    float wiped = clear_, ran = clear_; vec3 run_ = seen_;
                    seen_ = c.rgb; clear_ = 0.0;
                    standing(p, t, long_ * 1.7, 0.0, wiped); standing(p, t, long_ * 0.8, 41.0, wiped);
                    vec3 back = c.rgb;
                    if (haze > 0.0) {
                        vec3 sum = vec3(0.0);
                        for (int i = 0; i < 24; i++) { float f = sqrt((float(i) + 0.5) / 24.0), a = float(i) * 2.39996; sum += at(uv + vec2(cos(a), sin(a)) * f * haze * 16.0 * long_ / 26.0 / size).rgb; }
                        back = mix(sum / 24.0, vec3(0.7, 0.74, 0.78) * c.a, haze * 0.22);
                    }
                    vec3 o = mix(mix(back, run_, ran), seen_, clear_);
                    return vec4(clamp(o, 0.0, c.a), c.a);
                }` },
        // Clouds and smoke that go one way without end: two copies go a short way each and take over from one another,
        // so nothing ever has to jump back and no seam runs through the picture.
        drift: { of: { amount: [80, 0, 600, 'px'], speed: [30, 0, 400], dir: [0, -180, 180] }, moves: e => e.amount && e.speed, whole: true,
            code: `vec4 seen(vec2 uv, vec2 d, float here) {
                    // Less where the place ends, and nothing from outside it is pulled in.
                    vec2 q = uv - d * here; q = uv - d * min(here, where_(clamp(q, 0.0, 1.0)));
                    return texture2D(picture, 1.0 - abs(1.0 - mod(q, 2.0)));
                }
                vec4 paint(vec2 uv) {
                    float here = where_(uv); if (here <= 0.0) return at(uv);
                    vec2 d = vec2(cos(radians(dir)), sin(radians(dir))) * amount / size;
                    float f = fract(time * speed * 0.5 / max(amount, 1.0) + noise(uv * size / (amount * 2.0 + 240.0)));
                    return mix(seen(uv, d * (fract(f + 0.5) - 0.5), here), seen(uv, d * (f - 0.5), here), 1.0 - abs(2.0 * f - 1.0));
                }` },
        // A bone of a puppet: what lies within its reach, from the joint to the tip, turns about the joint. The joint and the tip are in % of the layer.
        bone: { of: { jx: [50, -100, 200], jy: [30, -100, 200], tx: [50, -100, 200], ty: [70, -100, 200], reach: [160, 1, 4000, 'px'], soft: [50, 0, 100], angle: [0, -180, 180], swing: [10, 0, 90], speed: [50, 0, 400], phase: [0, 0, 360] },
            whole: true, moves: e => e.swing && e.speed,
            // A bone whose joint lies on a bone before it in the list goes along with that one: the forearm with the upper arm.
            calc: (e, o) => {
                const turn = (p, b) => { const a = b.turn * WallKilnEffects.held(b, p), s = Math.sin(a), k = Math.cos(a), x = p.x - b.joint.x, y = p.y - b.joint.y; return { x: b.joint.x + x * k - y * s, y: b.joint.y + x * s + y * k }; };
                let joint = { x: e.jx / 100 * o.w, y: e.jy / 100 * o.h }, tip = { x: e.tx / 100 * o.w, y: e.ty / 100 * o.h };
                for (const b of o.before) if (b.kind === 'bone') { joint = turn(joint, b); tip = turn(tip, b); }
                const angle = e.angle + e.swing * Math.sin(o.time * e.speed / 25 + e.phase * Math.PI / 180), long = Math.max(0.001, Math.hypot(tip.x - joint.x, tip.y - joint.y));
                return { angle, jx: joint.x / o.w * 100, jy: joint.y / o.h * 100, tx: tip.x / o.w * 100, ty: tip.y / o.h * 100, joint, long, way: { x: (tip.x - joint.x) / long, y: (tip.y - joint.y) / long }, turn: angle * Math.PI / 180 };
            },
            // Each point of the new picture looks for the point that came to it: first as a part of what turned, which lies in front, then as a part of what stayed.
            code: `vec2 joint, along_; float long_bone;
                vec2 turned(vec2 v, float b) { return vec2(v.x * cos(b) - v.y * sin(b), v.x * sin(b) + v.y * cos(b)); }
                float held(vec2 p) { vec2 v = p - joint; float t = dot(v, along_), edge = reach * (1.0 - soft / 100.0), far = smoothstep(-1.0, 1.0, t / max(1.0, long_bone * soft / 200.0)) * (1.0 - smoothstep(long_bone + edge, long_bone + reach + 0.001, t)), side = abs(v.x * along_.y - v.y * along_.x); return far * (1.0 - smoothstep(edge, reach + 0.001, side)) * where_(p / size); }
                vec2 seek(vec2 q, vec2 p) { for (int i = 0; i < 6; i++) p = joint + turned(q - joint, -radians(angle) * held(p)); return p; }
                float miss(vec2 p, vec2 q) { return length(joint + turned(p - joint, radians(angle) * held(p)) - q); }
                vec4 paint(vec2 uv) { vec2 q = uv * size; joint = inside(vec2(jx, jy) / 100.0) * size; along_ = inside(vec2(tx, ty) / 100.0) * size - joint; long_bone = max(length(along_), 0.001); along_ /= long_bone;
                    vec2 a = seek(q, joint + turned(q - joint, -radians(angle))), b = seek(q, q); float ma = miss(a, q), mb = miss(b, q);
                    if (ma < 2.0 && only(a / size).a > 0.02) return only(a / size); if (mb < 2.0) return only(b / size); return ma < mb && ma < 6.0 ? only(a / size) : mb < 6.0 ? only(b / size) : vec4(0.0); }` },
        // GLSL of one's own: `code` of the effect has one of the two functions.
        shader: { of: { value1: [50, 0, 100], value2: [50, 0, 100], value3: [50, 0, 100], value4: [50, 0, 100], color: '#ffc24b', color2: '#d9713c' }, asset: true, own: true, moves: e => /\b(time|bass)\b/.test(WallKilnEffects.codeOf(e)), look: true,
            code: `// The colours run through the picture like oil on water.
vec4 paint(vec2 uv) {
    vec4 c = at(uv);
    float wave = noise(uv * 6.0 + time * 0.2) + noise(uv * 13.0 - time * 0.3);
    vec3 oil = mix(color, color2, 0.5 + 0.5 * sin(wave * 9.0));
    return vec4(mix(c.rgb, c.rgb * oil * 2.0, value1 / 100.0), c.a);
}
` },
        light: { of: { ambient: [35, 0, 200], relief: [50, 0, 200], gloss: [30, 0, 200] }, asset: true, lamps: true,
            code: `float high(vec2 p) { vec4 c = at(p); return dot(c.rgb, GREY); }
                vec4 paint(vec2 uv) {
                    vec4 c = at(uv); vec3 n;
                    if (has > 0.5) { n = texture2D(other, clamp((uv * size - rim) / (size - 2.0 * rim), 0.0, 1.0)).rgb * 2.0 - 1.0; n.xy *= vec2(1.0, -1.0) * relief / 50.0; }
                    else { vec2 d = 1.5 / size; n = vec3((high(uv - vec2(d.x, 0.0)) - high(uv + vec2(d.x, 0.0))) * relief / 12.0, (high(uv - vec2(0.0, d.y)) - high(uv + vec2(0.0, d.y))) * relief / 12.0, 1.0); }
                    n = normalize(n); vec3 sum = vec3(ambient / 100.0), shine = vec3(0.0), here = vec3(uv * size, 0.0);
                    for (int i = 0; i < ${WallKilnEffects.LAMPS}; i++) {
                        vec4 a = lampAt[i], b = lampIs[i], w = lampWay[i]; if (b.a <= 0.0) continue;
                        vec3 to; float k = b.a;
                        if (w.w > 1.5) to = normalize(vec3(-w.xy, 0.6)); else { vec3 v = vec3(a.xyz) - here; float far = length(v.xy) / a.w; k *= pow(max(0.0, 1.0 - far * far), 1.5); to = normalize(v); }
                        if (w.w > 0.5 && w.w < 1.5) k *= smoothstep(w.z, mix(w.z, 1.0, 0.35), dot(normalize(here.xy - a.xy + 1e-4), w.xy));
                        sum += b.rgb * k * max(0.0, dot(n, to)); shine += b.rgb * k * pow(max(0.0, dot(n, normalize(to + vec3(0.0, 0.0, 1.0)))), 40.0) * gloss / 100.0;
                    }
                    return vec4(min(c.rgb * sum + shine * c.a, c.a), c.a);
                }` },
    };
    // How much of a bone's turn a point takes, from 0 to 1, as its code says it; `b` is a bone after its `calc`.
    static held(b, p) {
        const step = (a, z, v) => { const t = Math.max(0, Math.min(1, (v - a) / (z - a))); return t * t * (3 - 2 * t); };
        const x = p.x - b.joint.x, y = p.y - b.joint.y, t = x * b.way.x + y * b.way.y, edge = b.reach * (1 - b.soft / 100);
        return step(-1, 1, t / Math.max(1, b.long * b.soft / 200)) * (1 - step(b.long + edge, b.long + b.reach + 0.001, t)) * (1 - step(edge, b.reach + 0.001, Math.abs(x * b.way.y - y * b.way.x)));
    }
    static LONGEST = 20000; // letters of a shader of one's own
    static codeOf(e) { return typeof e.code === 'string' ? e.code.slice(0, WallKilnEffects.LONGEST) : WallKilnEffects.KINDS[e.kind].code; }
    static lost = 0; // how often the graphics driver gave up while a shader of one's own was there
    static has(kind) { return Object.prototype.hasOwnProperty.call(WallKilnEffects.KINDS, kind); }
    // A value of an effect as it can be used, or undefined.
    static good(kind, name, v) {
        const of = WallKilnEffects.has(kind) ? WallKilnEffects.KINDS[kind].of : {}, spec = Object.prototype.hasOwnProperty.call(of, name) ? of[name] : null;
        if (!spec) return undefined;
        if (typeof spec === 'string') return /^#[0-9a-f]{6}$/i.test(v) ? v : undefined;
        if (typeof spec[0] === 'string') return spec.includes(v) ? v : undefined;
        return typeof v === 'number' && isFinite(v) ? Math.max(spec[1], Math.min(spec[2], v)) : undefined;
    }
    static first(kind) { return Object.fromEntries(Object.entries(WallKilnEffects.KINDS[kind].of).map(([k, s]) => [k, typeof s === 'string' ? s : s[0]])); }
    // The effects of a layer that act, each with all of its values.
    static of(l) {
        if (!Array.isArray(l.effects)) return [];
        return l.effects.filter(e => e && e.on !== false && WallKilnEffects.has(e.kind)).slice(0, WallKilnEffects.MOST).map(e => {
            const o = { ...e, ...WallKilnEffects.first(e.kind) };
            for (const k in o) { const v = WallKilnEffects.good(e.kind, k, e[k]); if (v !== undefined) o[k] = v; }
            return o;
        });
    }
    // The room bones need around a layer of the size `box`, so that what they turn is not cut off: as far as the tip of each can go.
    static room(all, box) {
        return Math.min(2000, all.reduce((sum, e) => e.kind !== 'bone' ? sum : sum + (Math.hypot((e.tx - e.jx) / 100 * box.w, (e.ty - e.jy) / 100 * box.h) + e.reach) * 2 * Math.sin(Math.min(180, Math.abs(e.angle) + e.swing) * Math.PI / 360), 0));
    }
    static reach(all) { return Math.min(1000, all.reduce((sum, e) => { const r = WallKilnEffects.KINDS[e.kind].reach; return sum + (r ? Math.abs(r(e)) : 0); }, 0)); }

    // One engine for all players of the page; null where there is no WebGL.
    static engine() {
        if (WallKilnEffects.made === undefined) {
            try { WallKilnEffects.made = WallKilnEffects.make(); } catch (e) { console.error('effects', e); WallKilnEffects.made = null; }
        }
        return WallKilnEffects.made;
    }
    static HEAD = `
        precision highp float; precision highp int;
        varying vec2 uv;
        uniform sampler2D picture, mask, other;
        uniform vec2 size, look;
        uniform float rim, time, masked, has;
        const vec3 GREY = vec3(0.2126, 0.7152, 0.0722);
        vec4 at(vec2 p) { return texture2D(picture, clamp(p, 0.0, 1.0)); }
        vec4 only(vec2 p) { return any(lessThan(p, vec2(0.0))) || any(greaterThan(p, vec2(1.0))) ? vec4(0.0) : texture2D(picture, p); }
        vec2 inside(vec2 p) { return (p * (size - 2.0 * rim) + rim) / size; }
        float hash(vec2 p) { vec3 q = fract(vec3(p.xyx) * 0.1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
        float noise(vec2 p) { vec2 i = floor(p), f = fract(p); f = f * f * (3.0 - 2.0 * f); return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + 1.0), f.x), f.y); }
        float where_(vec2 p) { if (masked < 0.5) return 1.0; vec2 m = (p * size - rim) / (size - 2.0 * rim); return any(lessThan(m, vec2(0.0))) || any(greaterThan(m, vec2(1.0))) ? 0.0 : texture2D(mask, m).a; }
    `;
    // Names that GLSL or the helpers use already.
    static named(name) { return { size: 'long_', at: 'at_', long: 'length_' }[name] || name; }
    static source(kind, own) {
        const k = WallKilnEffects.KINDS[kind], code = own === undefined ? k.code : own, of = Object.entries(k.of).map(([n, s]) => `uniform ${typeof s === 'string' ? 'vec3' : typeof s[0] === 'string' ? 'int' : 'float'} ${WallKilnEffects.named(n)};`).join(' ');
        const more = (k.mouse ? `uniform vec4 drops[${WallKilnEffects.DROPS}];` : '') + (k.lamps ? `uniform vec4 lampAt[${WallKilnEffects.LAMPS}], lampIs[${WallKilnEffects.LAMPS}], lampWay[${WallKilnEffects.LAMPS}];` : '');
        const here = k.whole ? '1.0' : 'where_(uv)';
        const mine = k.own ? 'uniform vec2 mouse; uniform float bass;\n#line 1\n' : '';
        return WallKilnEffects.HEAD + of + more + mine + code + (/\bvec2\s+bend\s*\(/.test(code) ? `\nvoid main() { gl_FragColor = at(uv + bend(uv) * ${here} / size); }` : `\nvoid main() { gl_FragColor = mix(at(uv), paint(uv), ${here}); }`);
    }
    static make() {
        const canvas = document.createElement('canvas'), gl = canvas.getContext('webgl', { alpha: true, premultipliedAlpha: true, antialias: false, depth: false });
        if (!gl) return null;
        // The driver started anew: make everything again with the next picture.
        canvas.addEventListener('webglcontextlost', () => { WallKilnEffects.made = undefined; if (owns.size) WallKilnEffects.lost++; });
        const part = (kind, text) => { const s = gl.createShader(kind); gl.shaderSource(s, text); gl.compileShader(s); if (!gl.getShaderParameter(s, gl.COMPILE_STATUS) && !gl.isContextLost()) throw new Error(gl.getShaderInfoLog(s)); return s; };
        const vertex = part(gl.VERTEX_SHADER, 'attribute vec2 place; uniform float up; varying vec2 uv; void main() { uv = up > 0.5 ? vec2(place.x, 1.0 - place.y) : place; gl_Position = vec4(place * 2.0 - 1.0, 0.0, 1.0); }');
        const owns = new Map(); // shaders of one's own by their code: their name, or what is wrong with them
        const programs = new Map(), program = (name, text) => {
            let p = programs.get(name); if (p) return p;
            p = { it: gl.createProgram(), at: {} }; programs.set(name, p);
            gl.attachShader(p.it, vertex); gl.attachShader(p.it, part(gl.FRAGMENT_SHADER, text)); gl.bindAttribLocation(p.it, 0, 'place'); gl.linkProgram(p.it);
            if (!gl.getProgramParameter(p.it, gl.LINK_STATUS) && !gl.isContextLost()) throw new Error(gl.getProgramInfoLog(p.it));
            p.u = n => n in p.at ? p.at[n] : p.at[n] = gl.getUniformLocation(p.it, n);
            return p;
        };
        // The program of such a shader; one that cannot be read leaves the picture as it is.
        const ownProgram = (e, tell) => {
            const code = WallKilnEffects.codeOf(e); let o = owns.get(code);
            if (!o) {
                // While somebody types, each letter makes a new one.
                if (owns.size >= 24) { const [old, was] = owns.entries().next().value; owns.delete(old); const p = programs.get(was.name); if (p) gl.deleteProgram(p.it); programs.delete(was.name); }
                o = { name: 'own ' + code, wrong: '' };
                if (WallKilnEffects.lost > 1) o.wrong = 'stopped: the graphics driver gave up twice, the shader may be too slow';
                else if (!/\bvec4\s+paint\s*\(|\bvec2\s+bend\s*\(/.test(code)) o.wrong = 'it needs a function vec4 paint(vec2 uv) or vec2 bend(vec2 uv)';
                else try { program(o.name, WallKilnEffects.source('shader', code)); } catch (x) { programs.delete(o.name); o.wrong = String(x.message).replace(/\0/g, '').trim().slice(0, 500) || 'it cannot be read'; }
                owns.set(code, o);
            }
            tell(e, o.wrong);
            return o.wrong ? program('as it is', WallKilnEffects.source('shader', 'vec4 paint(vec2 uv) { return at(uv); }')) : program(o.name, '');
        };
        gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer()); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]), gl.STATIC_DRAW);
        gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0); gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
        const texture = () => { const t = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, t); for (const [a, b] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, a, b); return t; };
        const board = () => ({ t: texture(), f: gl.createFramebuffer(), w: 0, h: 0 }), boards = [board(), board(), board(), board()], given = [texture(), texture(), texture()];
        const target = (b, w, h) => {
            if (b.w !== w || b.h !== h) { gl.bindTexture(gl.TEXTURE_2D, b.t); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null); gl.bindFramebuffer(gl.FRAMEBUFFER, b.f); gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, b.t, 0); b.w = w; b.h = h; }
            gl.bindFramebuffer(gl.FRAMEBUFFER, b.f); gl.viewport(0, 0, w, h);
        };
        // Pictures that stay the same are sent once.
        const sent = [null, null, null], give = (i, m) => { gl.activeTexture(gl.TEXTURE0 + i); gl.bindTexture(gl.TEXTURE_2D, given[i]); const name = m.getContext ? m.still : m.src; if (!name || sent[i] !== name) { gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, m); sent[i] = name; } };
        const bind = (i, t) => { gl.activeTexture(gl.TEXTURE0 + i); gl.bindTexture(gl.TEXTURE_2D, t); };
        const draw = () => gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
        const rgb = c => [1, 3, 5].map(i => parseInt(c.slice(i, i + 2), 16) / 255);
        const BRIGHT = 'precision highp float; varying vec2 uv; uniform sampler2D picture; uniform float low; void main() { vec4 c = texture2D(picture, uv); float b = max(c.r, max(c.g, c.b)); gl_FragColor = c * smoothstep(low, min(1.0, low + 0.3) + 0.001, b); }';
        const SOFT = 'precision highp float; varying vec2 uv; uniform sampler2D picture; uniform vec2 way; void main() { vec4 sum = vec4(0.0); float all = 0.0; for (int i = -12; i <= 12; i++) { float k = exp(-float(i * i) / 50.0); sum += texture2D(picture, clamp(uv + way * float(i) / 12.0, 0.0, 1.0)) * k; all += k; } gl_FragColor = sum / all; }';
        const plain = (name, text, from, w, h, to, set) => { const p = program(name, text); target(to, w, h); gl.useProgram(p.it); bind(0, from); gl.uniform1i(p.u('picture'), 0); gl.uniform1f(p.u('up'), 0); set(p); draw(); };
        return {
            most: Math.min(4096, gl.getParameter(gl.MAX_TEXTURE_SIZE)),
            // `o`: picture (a canvas of pw x ph pixels), w, h, rim in the design, time, look, the effects, and what they need.
            run(o) {
                if (canvas.width < o.pw) canvas.width = o.pw; if (canvas.height < o.ph) canvas.height = o.ph;
                gl.disable(gl.BLEND); give(0, o.picture);
                let from = given[0]; const before = [];
                o.effects.forEach((e, i) => {
                    const k = WallKilnEffects.KINDS[e.kind], last = i === o.effects.length - 1, more = o.more[i] || {};
                    let other = more.other;
                    if (k.wide) {
                        // The bright parts, blurred on a small picture.
                        const far = e.size * o.pw / o.w, s = Math.min(1, 12 / Math.max(1, far)), w = Math.max(1, Math.ceil(o.pw * s)), h = Math.max(1, Math.ceil(o.ph * s));
                        plain('bright', BRIGHT, from, w, h, boards[2], p => gl.uniform1f(p.u('low'), e.from / 100));
                        plain('soft', SOFT, boards[2].t, w, h, boards[3], p => gl.uniform2f(p.u('way'), 2 * far * s / w, 0));
                        plain('soft', SOFT, boards[3].t, w, h, boards[2], p => gl.uniform2f(p.u('way'), 0, 2 * far * s / h));
                    }
                    const p = k.own ? ownProgram(e, o.tell) : program(e.kind, WallKilnEffects.source(e.kind));
                    if (last) { gl.bindFramebuffer(gl.FRAMEBUFFER, null); gl.viewport(0, 0, o.pw, o.ph); } else target(boards[i % 2], o.pw, o.ph);
                    gl.useProgram(p.it);
                    if (more.mask) give(1, more.mask); if (other) give(2, other); else if (k.wide) bind(2, boards[2].t);
                    bind(0, from); gl.uniform1i(p.u('picture'), 0); gl.uniform1i(p.u('mask'), 1); gl.uniform1i(p.u('other'), 2);
                    gl.uniform1f(p.u('up'), last ? 1 : 0); gl.uniform2f(p.u('size'), o.w, o.h); gl.uniform1f(p.u('rim'), o.rim); gl.uniform1f(p.u('time'), o.time % 3600); gl.uniform2f(p.u('look'), o.look.x, o.look.y);
                    gl.uniform1f(p.u('masked'), more.mask ? 1 : 0); gl.uniform1f(p.u('has'), other || k.wide ? 1 : 0);
                    const values = k.calc ? { ...e, ...k.calc(e, { time: o.time, w: o.w - 2 * o.rim, h: o.h - 2 * o.rim, before }) } : e; before.push(values);
                    for (const [n, s] of Object.entries(k.of)) { const u = p.u(WallKilnEffects.named(n)); if (typeof s === 'string') gl.uniform3f(u, ...rgb(values[n])); else if (typeof s[0] === 'string') gl.uniform1i(u, s.indexOf(values[n])); else gl.uniform1f(u, values[n]); }
                    if (k.own) { gl.uniform2f(p.u('mouse'), ...more.mouse); gl.uniform1f(p.u('bass'), o.bass); }
                    if (k.mouse) gl.uniform4fv(p.u('drops'), more.drops);
                    if (k.lamps) { gl.uniform4fv(p.u('lampAt'), more.lamps.at); gl.uniform4fv(p.u('lampIs'), more.lamps.is); gl.uniform4fv(p.u('lampWay'), more.lamps.way); }
                    draw(); from = boards[i % 2].t;
                });
                return { canvas, top: canvas.height - o.ph };
            },
        };
    }
}
