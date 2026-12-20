// Living Lava, a wallpaper of WallKiln. CC0 1.0: do with it what you like.
//
// Drops of lava crawl over dark rock, melt into each other and light up what
// is around them. Every one is a chain of balls that follow its head; the
// shader adds up their fields, so that those that meet become one.
'use strict';
const DROPS = 7, LINKS = 4, BALLS = DROPS * LINKS;

const VERTEX = 'attribute vec2 a; void main() { gl_Position = vec4(a, 0.0, 1.0); }';
const NOISE = `
precision highp float;
uniform vec2 size;
float hash(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
float noise(vec2 p) {
    vec2 i = floor(p), f = fract(p); f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
}
float rough(vec2 p) { float v = 0.0, a = 0.5; for (int i = 0; i < 4; i++) { v += a * noise(p); p = p * 2.03 + 17.1; a *= 0.5; } return v; }
`;
// The rock never changes, so it is drawn once: its height, and which way it slopes.
const ROCK = NOISE + `
// Flat stones with gaps between them.
float stone(vec2 p) { float a = rough(p * 4.0), b = rough(p * 4.0 + 31.0); return smoothstep(0.0, 0.16, abs(a - b)) * 0.6 + rough(p * 13.0) * 0.4; }
void main() {
    vec2 p = gl_FragCoord.xy / size.y; float e = 0.0035, h = stone(p);
    vec2 bump = vec2(stone(p + vec2(e, 0.0)) - h, stone(p + vec2(0.0, e)) - h) / e;
    gl_FragColor = vec4(h, clamp(bump / 60.0 + 0.5, 0.0, 1.0), 1.0);
}`;
const FRAGMENT = NOISE + `
uniform float time;
uniform vec3 color;
uniform sampler2D rocks;
uniform vec4 balls[${BALLS}]; // place, radius, heat
void main() {
    vec2 p = gl_FragCoord.xy / size.y;
    float field = 0.0, heat = 0.0, light = 0.0; vec2 slope = vec2(0.0), from = vec2(0.0);
    for (int i = 0; i < ${BALLS}; i++) {
        vec4 b = balls[i]; vec2 d = p - b.xy; float q = dot(d, d) + 1e-5, k = b.z * b.z / q, s = k * k;
        field += s; slope -= 4.0 * s * d / q; heat += s * b.w;
        float l = b.w * b.z * b.z / (q + 0.012); light += l; from -= l * d / sqrt(q + 0.004);
    }
    heat /= field;
    // The rock, lit from the side by the lava near it.
    vec4 r = texture2D(rocks, gl_FragCoord.xy / size); float h = r.x; vec2 bump = (r.yz - 0.5) * 60.0;
    float side = dot(-bump, from) * 0.055;
    vec3 rock = vec3(0.10, 0.085, 0.085) * (0.35 + h);
    vec3 glow = mix(color * color, color, 0.5);
    vec3 c = rock * 0.10 + rock * glow * max(0.0, light * 1.5 + side) * 2.6 + glow * light * light * 0.018;
    // Melted rock shines in the gaps close to a drop.
    c += color * smoothstep(0.35, 0.0, h) * smoothstep(0.35, 1.0, light) * 0.5;

    float body = smoothstep(0.90, 1.06, field);
    if (body > 0.0) {
        float f = max(field, 1.0001), dome = sqrt(1.0 - 1.0 / f);
        vec3 n = normalize(vec3(-slope / (2.0 * f * f * max(dome, 0.12)) * 0.07, 1.0));
        float flow = rough(p * 7.0 + n.xy * 0.6 + vec2(time * 0.05, -time * 0.035)), veins = abs(flow - rough(p * 7.0 + 9.0 - time * 0.03));
        float hot = clamp(heat * (0.35 + 0.75 * dome) + (0.07 - veins) * 1.6, 0.0, 1.4);
        vec3 deep = color * color * 0.55, white = mix(color, vec3(1.0, 0.93, 0.68), 0.82);
        vec3 lava = mix(deep, color * 1.12, smoothstep(0.1, 0.62, hot)); lava = mix(lava, white, smoothstep(0.62, 1.25, hot));
        // A thin dark skin forms where it is cooler.
        lava = mix(lava, vec3(0.07, 0.025, 0.02) + deep * 0.3, smoothstep(0.50, 0.66, flow) * 0.62 * (1.0 - smoothstep(0.7, 1.1, hot)));
        lava += pow(max(dot(n, normalize(vec3(-0.45, 0.65, 0.75))), 0.0), 26.0) * 0.28;
        lava *= 0.72 + 0.28 * n.z;
        c = mix(c, lava, body);
    }
    c *= 1.0 - 0.28 * pow(length(gl_FragCoord.xy / size - 0.5) * 1.35, 3.0);
    c += (hash(gl_FragCoord.xy + fract(time)) - 0.5) / 200.0; // against bands
    gl_FragColor = vec4(c, 1.0);
}`;

const canvas = document.getElementById('lava'), clock = document.getElementById('clock');
const gl = canvas.getContext('webgl', { alpha: false, antialias: false });
const user = { color: [1, 0.33, 0.07], speed: 50, clock: true };
let paused = false, frame = 0, last = 0, time = 40, aspect = 16 / 9, place = {};
const mouse = { x: 0, y: 0, near: 0 };

let lava = null, rock = null, picture = null, target = null;
function make(fragment) {
    const program = gl.createProgram();
    for (const [kind, text] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, fragment]]) {
        const s = gl.createShader(kind); gl.shaderSource(s, text); gl.compileShader(s);
        if (!gl.getShaderParameter(s, gl.COMPILE_STATUS) && !gl.isContextLost()) console.error(gl.getShaderInfoLog(s));
        gl.attachShader(program, s);
    }
    gl.bindAttribLocation(program, 0, 'a'); gl.linkProgram(program);
    return program;
}
function start() {
    lava = make(FRAGMENT); rock = make(ROCK); picture = gl.createTexture(); target = gl.createFramebuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer()); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    place = Object.fromEntries(['size', 'time', 'color', 'balls'].map(n => [n, gl.getUniformLocation(lava, n)]));
    fit();
}
function drawRock() {
    gl.bindTexture(gl.TEXTURE_2D, picture); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, canvas.width, canvas.height, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
    for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
    gl.bindFramebuffer(gl.FRAMEBUFFER, target); gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, picture, 0);
    gl.viewport(0, 0, canvas.width, canvas.height); gl.useProgram(rock); gl.uniform2f(gl.getUniformLocation(rock, 'size'), canvas.width, canvas.height);
    gl.drawArrays(gl.TRIANGLES, 0, 3); gl.bindFramebuffer(gl.FRAMEBUFFER, null); gl.useProgram(lava);
}
function fit() {
    // Soft shapes need no more than this; it keeps weak graphics cards cool.
    const small = Math.min(1, 1024 / innerWidth);
    canvas.width = Math.max(1, Math.round(innerWidth * small)); canvas.height = Math.max(1, Math.round(innerHeight * small));
    aspect = innerWidth / innerHeight; if (!gl.isContextLost()) drawRock(); draw();
}

// Where the head of a drop is: it wanders over the whole screen and a little past its edges.
function head(i, t) {
    const a = i * 2.399, v = 0.045 + (i * 0.37 % 1) * 0.035;
    return [(0.5 + 0.40 * Math.sin(t * v + a * 3.1) + 0.17 * Math.sin(t * v * 2.3 + a)) * aspect, 0.5 + 0.37 * Math.sin(t * v * 1.27 + a * 1.7) + 0.16 * Math.cos(t * v * 2.9 + a * 2.3)];
}
const balls = new Float32Array(BALLS * 4);
function move() {
    for (let i = 0; i < DROPS; i++) {
        const large = 0.062 + (i * 0.618 % 1) * 0.05, beat = 0.5 + 0.5 * Math.sin(time * (0.35 + i * 0.05) + i * 2);
        for (let k = 0; k < LINKS; k++) {
            // It crawls like a caterpillar: stretches, then draws its tail in.
            const late = k * (1.25 + 0.6 * Math.sin(time * 0.7 + i * 1.9)), n = (i * LINKS + k) * 4;
            let [x, y] = head(i, time - late);
            const dx = mouse.x * aspect - x, dy = mouse.y - y, pull = mouse.near * 0.10 / (1 + 9 * (dx * dx + dy * dy)) * (1 - k * 0.2);
            balls[n] = x + dx * pull; balls[n + 1] = y + dy * pull;
            balls[n + 2] = large * (1 - k * 0.17) * (1 + 0.07 * Math.sin(time * 1.1 + i + k * 1.3)); balls[n + 3] = (0.62 + 0.42 * beat) * (1 - k * 0.07);
        }
    }
}
function draw() {
    if (gl.isContextLost()) return;
    move(); gl.viewport(0, 0, canvas.width, canvas.height);
    gl.uniform2f(place.size, canvas.width, canvas.height); gl.uniform1f(place.time, time); gl.uniform3fv(place.color, user.color); gl.uniform4fv(place.balls, balls);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
}
function tick(now) {
    frame = requestAnimationFrame(tick);
    if (now - last < 1000 / 30 - 3) return;
    const passed = Math.min(0.1, (now - last) / 1000); last = now;
    time += passed * user.speed / 50; mouse.near *= Math.exp(-passed / 4);
    draw();
}
function go() { if (!frame && !paused) frame = requestAnimationFrame(tick); }
function tell() { const d = new Date(); clock.textContent = String(d.getHours()).padStart(2, '0') + ':' + String(d.getMinutes()).padStart(2, '0'); }

addEventListener('resize', fit);
addEventListener('mousemove', e => { mouse.x = e.clientX / innerWidth; mouse.y = 1 - e.clientY / innerHeight; mouse.near = 1; });
canvas.addEventListener('webglcontextlost', e => e.preventDefault());
canvas.addEventListener('webglcontextrestored', start);
window.wallpaperPropertyListener = {
    applyUserProperties(p) {
        const c = p.lava && String(p.lava.value).trim().split(/\s+/).map(Number); if (c && c.length === 3 && c.every(isFinite)) user.color = c;
        if (p.speed && isFinite(+p.speed.value)) user.speed = Math.max(0, Math.min(200, +p.speed.value));
        if (p.clock) user.clock = p.clock.value === true || p.clock.value === 'true';
        clock.hidden = !user.clock; draw();
    },
    setPaused(p) { paused = !!p; if (paused) { cancelAnimationFrame(frame); frame = 0; } else { tell(); go(); } },
};
start(); tell(); setInterval(tell, 1000); go();
