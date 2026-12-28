// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// model.js — 3D models for layers of the type 'model'. It goes into the
// wallpaper between code.js and player.js.
//
// A model is read from a GLB file (glTF 2.0 in one file), or is one of a few
// forms made here. It is moved and scaled so that a ball of radius 1 holds it,
// turned, lit and drawn with WebGL 2 on one canvas that all layers share; the
// player then puts that picture on the wallpaper like any other. Known are
// metal and rough materials with their textures, see-through and unlit ones,
// colours of corners, motion of parts and of skeletons. Not known are
// compressed meshes and textures, and shapes that melt into others (morphs).
'use strict';
class WallKilnModel {
    static FORMS = ['knot', 'ring', 'ball', 'cube'];
    static MOST = 256 << 20; // bytes of a file
    static SOFT = 4; // pixels a blur has at most: a wider one is made on a smaller picture

    // `woke` is called when there is something new to draw.
    constructor(woke) {
        this.ok = false; this.failed = false; this.error = '';
        this.parts = []; this.nodes = []; this.roots = []; this.skins = []; this.motions = []; this.images = []; this.materials = [];
        this.woke = woke || (() => {});
        this.done = Promise.resolve();
    }
    decode() { return this.done; } // as an image has it
    static file(url, woke) {
        const m = new WallKilnModel(woke);
        m.done = WallKilnModel.bytes(url).then(b => m.read(b)).then(() => { m.ok = true; }).catch(e => { m.failed = true; m.error = String(e && e.message || e); console.error('model', m.error); }).then(() => { if (m.gone) m.drop(); m.woke(); });
        return m;
    }
    // Not fetch: that refuses the files of a page that is a file itself, as on Plasma.
    static bytes(url) {
        return new Promise((good, bad) => {
            const r = new XMLHttpRequest(); r.open('GET', url); r.responseType = 'arraybuffer';
            r.onload = () => r.response && r.response.byteLength && (r.status === 200 || r.status === 0) ? good(r.response) : bad(new Error('the file cannot be read'));
            r.onerror = () => bad(new Error('the file cannot be read'));
            r.send();
        });
    }
    drop() { this.gone = true; for (const i of this.images) if (i && i.close) i.close(); this.images = []; this.ok = false; const e = WallKilnModel.made; if (e) e.forget(this); }

    // ── Reading ──
    // The two parts of a GLB file: what it says, and its numbers.
    static open(buffer) {
        if (buffer.byteLength > WallKilnModel.MOST) throw new Error('the model is larger than 256 MB');
        const v = new DataView(buffer);
        if (buffer.byteLength < 20 || v.getUint32(0, true) !== 0x46546c67) throw new Error('this is no GLB file');
        if (v.getUint32(4, true) !== 2) throw new Error('only glTF 2.0 can be read');
        let at = 12, says = null, bin = null;
        while (at + 8 <= buffer.byteLength) {
            const long = v.getUint32(at, true), kind = v.getUint32(at + 4, true);
            if (at + 8 + long > buffer.byteLength) throw new Error('the file is cut short');
            if (kind === 0x4e4f534a && !says) says = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, at + 8, long)));
            else if (kind === 0x004e4942 && !bin) bin = new Uint8Array(buffer, at + 8, long);
            at += 8 + long;
        }
        if (!says) throw new Error('the file says nothing about a model');
        return { says, bin };
    }
    static data(uri) {
        const m = /^data:([^,]*),/.exec(uri || ''); if (!m) throw new Error('the model needs other files: open the .gltf together with them');
        const rest = uri.slice(m[0].length);
        if (!/;base64$/i.test(m[1])) return new TextEncoder().encode(decodeURIComponent(rest));
        const text = atob(rest), out = new Uint8Array(text.length);
        for (let i = 0; i < text.length; i++) out[i] = text.charCodeAt(i);
        return out;
    }
    async read(buffer) {
        const { says: s, bin } = WallKilnModel.open(buffer), list = v => Array.isArray(v) ? v : [];
        const known = ['KHR_mesh_quantization', 'KHR_materials_unlit', 'KHR_materials_emissive_strength', 'EXT_texture_webp'];
        const strange = list(s.extensionsRequired).filter(n => !known.includes(n) && !/^KHR_(materials_|lights_)/.test(n));
        if (strange.length) throw new Error('the model uses what WallKiln cannot read: ' + strange.join(', '));
        const buffers = list(s.buffers).map(b => b.uri == null ? bin : WallKilnModel.data(b.uri));
        const view = i => {
            const w = list(s.bufferViews)[i], b = w && buffers[w.buffer]; if (!b) throw new Error('a part of the file is missing');
            const from = w.byteOffset || 0; if (from + w.byteLength > b.length) throw new Error('the file is cut short');
            return { bytes: b.subarray(from, from + w.byteLength), stride: w.byteStride || 0 };
        };
        const TYPES = { 5120: ['getInt8', 1, 127], 5121: ['getUint8', 1, 255], 5122: ['getInt16', 2, 32767], 5123: ['getUint16', 2, 65535], 5125: ['getUint32', 4, 4294967295], 5126: ['getFloat32', 4, 0] };
        const WIDE = { SCALAR: 1, VEC2: 2, VEC3: 3, VEC4: 4, MAT4: 16 };
        // Numbers of the file, close together and as floats; whole ones for corners and joints.
        const numbers = (i, Kind) => {
            const a = list(s.accessors)[i]; if (!a || !TYPES[a.componentType] || !WIDE[a.type]) throw new Error('the numbers of the model are damaged');
            if (a.sparse) throw new Error('the model uses what WallKiln cannot read: sparse numbers');
            const n = WIDE[a.type], count = a.count | 0; if (count < 0 || count * n > 6e7) throw new Error('the model is too large');
            const out = new (Kind || Float32Array)(count * n); out.wide = n; out.count = count;
            if (a.bufferView == null) return out;
            const w = view(a.bufferView), d = new DataView(w.bytes.buffer, w.bytes.byteOffset, w.bytes.byteLength), [get, size, whole] = TYPES[a.componentType];
            const step = w.stride || size * n, from = a.byteOffset || 0, by = a.normalized && whole ? 1 / whole : 1;
            if (count && from + step * (count - 1) + size * n > w.bytes.length) throw new Error('the file is cut short');
            for (let k = 0, o = 0; k < count; k++) for (let c = 0; c < n; c++) { const x = d[get](from + k * step + c * size, true) * by; out[o++] = by !== 1 && x < -1 ? -1 : x; }
            return out;
        };

        this.images = await Promise.all(list(s.images).map(async i => {
            try {
                const bytes = i.bufferView != null ? view(i.bufferView).bytes : WallKilnModel.data(i.uri), how = { premultiplyAlpha: 'none', colorSpaceConversion: 'none' };
                const picture = await createImageBitmap(new Blob([bytes], { type: i.mimeType || '' }), how), long = Math.max(picture.width, picture.height);
                if (long <= 4096) return picture;
                const small = await createImageBitmap(picture, { ...how, resizeWidth: Math.max(1, Math.round(picture.width * 4096 / long)), resizeHeight: Math.max(1, Math.round(picture.height * 4096 / long)) });
                picture.close(); return small;
            } catch (e) { console.warn('model: a texture cannot be read', e); return null; }
        }));
        const texture = t => {
            const x = t && list(s.textures)[t.index]; if (!x) return null;
            const webp = x.extensions && x.extensions.EXT_texture_webp, image = webp ? webp.source : x.source, how = list(s.samplers)[x.sampler] || {};
            return this.images[image] ? { image, set: t.texCoord === 1 ? 1 : 0, wrapS: how.wrapS || 10497, wrapT: how.wrapT || 10497, sharp: how.magFilter === 9728, by: t.scale ?? t.strength ?? 1 } : null;
        };
        const or = (v, other) => Array.isArray(v) && v.length === other.length && v.every(isFinite) ? v : other;
        this.materials = list(s.materials).map(m => {
            const p = m.pbrMetallicRoughness || {}, x = m.extensions || {}, strong = x.KHR_materials_emissive_strength;
            return { color: or(p.baseColorFactor, [1, 1, 1, 1]), metal: p.metallicFactor ?? 1, rough: p.roughnessFactor ?? 1, emit: or(m.emissiveFactor, [0, 0, 0]).map(v => v * (strong ? strong.emissiveStrength ?? 1 : 1)),
                base: texture(p.baseColorTexture), surface: texture(p.metallicRoughnessTexture), normal: texture(m.normalTexture), shade: texture(m.occlusionTexture), light: texture(m.emissiveTexture),
                mode: m.alphaMode === 'BLEND' ? 2 : m.alphaMode === 'MASK' ? 1 : 0, cut: m.alphaCutoff ?? 0.5, both: !!m.doubleSided, unlit: !!x.KHR_materials_unlit };
        });

        const meshes = list(s.meshes).map(m => list(m.primitives).filter(p => (p.mode ?? 4) >= 4 && p.attributes && p.attributes.POSITION != null).map(p => {
            const a = p.attributes, place = numbers(a.POSITION), get = (name, wide, Kind) => { if (a[name] == null) return null; const v = numbers(a[name], Kind); return v.count === place.count && (!wide || v.wide === wide) ? v : null; };
            if (place.wide !== 3) throw new Error('the numbers of the model are damaged');
            const corners = p.indices == null ? null : numbers(p.indices, Uint32Array);
            if (corners) for (let i = 0; i < corners.length; i++) if (corners[i] >= place.count && corners[i] !== 0xffffffff) throw new Error('the numbers of the model are damaged');
            return { place, corners, mode: p.mode ?? 4, normal: get('NORMAL', 3), uv: get('TEXCOORD_0', 2), uv1: get('TEXCOORD_1', 2), tint: get('COLOR_0'), joints: get('JOINTS_0', 4, Uint16Array), weights: get('WEIGHTS_0', 4), material: this.materials[p.material] || WallKilnModel.plain() };
        }));
        this.skins = list(s.skins).map(k => ({ joints: list(k.joints), back: k.inverseBindMatrices == null ? null : numbers(k.inverseBindMatrices) }));
        this.nodes = list(s.nodes).map(n => ({ children: list(n.children), matrix: Array.isArray(n.matrix) && n.matrix.length === 16 ? n.matrix : null, move: or(n.translation, [0, 0, 0]), turn: or(n.rotation, [0, 0, 0, 1]), grow: or(n.scale, [1, 1, 1]) }));
        const scene = list(s.scenes)[s.scene || 0];
        this.roots = scene ? list(scene.nodes) : this.nodes.map((_, i) => i).filter(i => !this.nodes.some(n => n.children.includes(i)));
        list(s.nodes).forEach((n, i) => { for (const p of meshes[n.mesh] || []) this.parts.push({ ...p, node: i, skin: p.joints && p.weights && this.skins[n.skin] || null }); });
        this.motions = list(s.animations).map((a, i) => {
            const ways = list(a.channels).map(c => {
                const w = list(a.samplers)[c.sampler], name = { translation: 'move', rotation: 'turn', scale: 'grow' }[c.target && c.target.path];
                if (!w || !name || !this.nodes[c.target.node]) return null;
                const at = numbers(w.input), to = numbers(w.output), wide = name === 'turn' ? 4 : 3;
                return at.length && to.length >= at.length * wide * (w.interpolation === 'CUBICSPLINE' ? 3 : 1) ? { node: c.target.node, name, wide, at, to, how: w.interpolation || 'LINEAR' } : null;
            }).filter(Boolean);
            return { name: String(a.name || i + 1), ways, length: ways.reduce((m, w) => Math.max(m, w.at[w.at.length - 1]), 0) };
        }).filter(m => m.ways.length && m.length > 0);
        if (!this.parts.length) throw new Error('there is nothing to draw in the file');
        this.measure();
    }
    static plain() { return { color: [1, 1, 1, 1], metal: 0, rough: 0.4, emit: [0, 0, 0], mode: 0, cut: 0.5, both: false, unlit: false }; }

    // A .gltf with the files it names, as one GLB. `files` are { name, bytes }.
    static pack(files) {
        const last = n => decodeURIComponent(String(n)).split(/[\\/]/).pop().toLowerCase(), main = files.find(f => /\.gltf$/i.test(f.name));
        const s = JSON.parse(new TextDecoder().decode(main.bytes)), parts = [], missing = [];
        let long = 0;
        const bytes = uri => {
            if (/^data:/.test(uri)) return WallKilnModel.data(uri);
            const f = files.find(f => last(f.name) === last(uri)); if (!f) { missing.push(last(uri)); return new Uint8Array(0); }
            return f.bytes;
        };
        const put = b => { const at = long; parts.push(b); long += b.length; const rest = -long & 3; if (rest) { parts.push(new Uint8Array(rest)); long += rest; } return at; };
        const from = (s.buffers || []).map(b => { if (!b.uri) throw new Error('the .gltf is damaged'); return put(bytes(b.uri)); });
        for (const v of s.bufferViews || []) { v.byteOffset = (v.byteOffset || 0) + from[v.buffer]; v.buffer = 0; }
        s.bufferViews = s.bufferViews || [];
        for (const i of s.images || []) if (i.uri) {
            const b = bytes(i.uri), kind = /\.jpe?g$/i.test(i.uri) ? 'image/jpeg' : /\.webp$/i.test(i.uri) ? 'image/webp' : 'image/png';
            i.mimeType = i.mimeType || (/^data:([^;,]+)/.exec(i.uri) || [])[1] || kind; i.bufferView = s.bufferViews.length; delete i.uri;
            s.bufferViews.push({ buffer: 0, byteOffset: put(b), byteLength: b.length });
        }
        if (missing.length) throw new Error('pick these files together with it: ' + [...new Set(missing)].join(', '));
        s.buffers = [{ byteLength: long }];
        let text = new TextEncoder().encode(JSON.stringify(s)); const pad = -text.length & 3;
        const out = new Uint8Array(12 + 8 + text.length + pad + 8 + long), v = new DataView(out.buffer);
        v.setUint32(0, 0x46546c67, true); v.setUint32(4, 2, true); v.setUint32(8, out.length, true);
        v.setUint32(12, text.length + pad, true); v.setUint32(16, 0x4e4f534a, true); out.set(text, 20); out.fill(32, 20 + text.length, 20 + text.length + pad);
        let at = 20 + text.length + pad; v.setUint32(at, long, true); v.setUint32(at + 4, 0x004e4942, true); at += 8;
        for (const p of parts) { out.set(p, at); at += p.length; }
        return out;
    }

    // ── Forms made here ──
    static form(name) {
        WallKilnModel.forms = WallKilnModel.forms || new Map();
        if (!WallKilnModel.FORMS.includes(name)) name = 'knot';
        if (!WallKilnModel.forms.has(name)) {
            const m = new WallKilnModel(), place = [], normal = [], uv = [], corners = [];
            // A net of points: `at` gives the point and its normal for u and v from 0 to 1.
            const net = (nu, nv, at) => {
                const first = place.length / 3;
                for (let i = 0; i <= nu; i++) for (let j = 0; j <= nv; j++) { const [p, n] = at(i / nu, j / nv); place.push(...p); normal.push(...n); uv.push(i / nu, j / nv); }
                for (let i = 0; i < nu; i++) for (let j = 0; j < nv; j++) { const a = first + i * (nv + 1) + j, b = a + nv + 1; corners.push(a, b, a + 1, b, b + 1, a + 1); }
            };
            const T = Math.PI * 2, { unit, cross } = WallKilnModel;
            // A tube around a closed line.
            const tube = (line, thick, n, round) => net(n, round, (u, v) => {
                const p = line(u * T), q = line(u * T + 1e-3), along = unit(q.map((x, i) => x - p[i])), side = unit(cross(along, [p[0], p[1], p[2] + 1e-5])), up = cross(side, along);
                const n2 = side.map((x, i) => x * Math.cos(v * T) + up[i] * Math.sin(v * T));
                return [p.map((x, i) => x + n2[i] * thick), n2];
            });
            if (name === 'ball') net(64, 32, (u, v) => { const p = [Math.cos(u * T) * Math.sin(v * Math.PI), Math.cos(v * Math.PI), -Math.sin(u * T) * Math.sin(v * Math.PI)]; return [p.map(x => -x), p.map(x => -x)]; });
            else if (name === 'cube') for (const [n, a] of [[[0, 0, 1], [1, 0, 0]], [[0, 0, -1], [-1, 0, 0]], [[1, 0, 0], [0, 0, -1]], [[-1, 0, 0], [0, 0, 1]], [[0, 1, 0], [1, 0, 0]], [[0, -1, 0], [1, 0, 0]]]) { const b = cross(n, a); net(1, 1, (u, v) => [n.map((x, i) => x + a[i] * (u * 2 - 1) + b[i] * (v * 2 - 1)), n]); }
            else if (name === 'ring') tube(t => [Math.cos(t), Math.sin(t), 0], 0.34, 96, 32);
            else tube(t => { const r = 1 + 0.42 * Math.cos(3 * t); return [r * Math.cos(2 * t), r * Math.sin(2 * t), 0.5 * Math.sin(3 * t)]; }, 0.24, 256, 24);
            const F = (a, wide) => Object.assign(new Float32Array(a), { wide, count: a.length / wide });
            m.nodes = [{ children: [], matrix: null, move: [0, 0, 0], turn: [0, 0, 0, 1], grow: [1, 1, 1] }]; m.roots = [0];
            m.parts = [{ place: F(place, 3), normal: F(normal, 3), uv: F(uv, 2), corners: new Uint32Array(corners), mode: 4, material: { ...WallKilnModel.plain(), both: true }, node: 0, skin: null }];
            m.measure(); m.ok = true;
            WallKilnModel.forms.set(name, m);
        }
        return WallKilnModel.forms.get(name);
    }

    // ── Numbers ── Matrices are 16 numbers, column by column.
    static unit(v) { const n = Math.hypot(...v) || 1; return v.map(x => x / n); }
    static cross(a, b) { return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]; }
    static times(a, b) {
        const o = new Float32Array(16);
        for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) o[c * 4 + r] = a[r] * b[c * 4] + a[4 + r] * b[c * 4 + 1] + a[8 + r] * b[c * 4 + 2] + a[12 + r] * b[c * 4 + 3];
        return o;
    }
    static of(move, [x, y, z, w], grow) {
        const [a, b, c] = grow;
        return new Float32Array([(1 - 2 * (y * y + z * z)) * a, 2 * (x * y + z * w) * a, 2 * (x * z - y * w) * a, 0, 2 * (x * y - z * w) * b, (1 - 2 * (x * x + z * z)) * b, 2 * (y * z + x * w) * b, 0,
            2 * (x * z + y * w) * c, 2 * (y * z - x * w) * c, (1 - 2 * (x * x + y * y)) * c, 0, move[0], move[1], move[2], 1]);
    }
    // Where every node is, `time` seconds into a motion.
    pose(motion, time) {
        const own = this.nodes.map(n => ({ move: n.move, turn: n.turn, grow: n.grow, matrix: n.matrix }));
        if (motion) for (const w of motion.ways) { own[w.node][w.name] = WallKilnModel.sample(w, time); own[w.node].matrix = null; }
        const all = new Array(this.nodes.length).fill(null);
        // A node is reached once: a damaged file could lead in circles.
        const walk = (i, above) => {
            const o = own[i]; if (!o || all[i]) return;
            const m = o.matrix || WallKilnModel.of(o.move, o.turn, o.grow);
            all[i] = above ? WallKilnModel.times(above, m) : new Float32Array(m);
            for (const c of this.nodes[i].children) walk(c, all[i]);
        };
        for (const i of this.roots) walk(i, null);
        return all;
    }
    static sample({ at, to, wide, how }, time) {
        const n = at.length, cubic = how === 'CUBICSPLINE', get = i => Array.from(to.subarray((cubic ? i * 3 + 1 : i) * wide, (cubic ? i * 3 + 1 : i) * wide + wide));
        if (time <= at[0]) return get(0); if (time >= at[n - 1]) return get(n - 1);
        let low = 0, high = n - 1;
        while (high - low > 1) { const m = (low + high) >> 1; if (at[m] <= time) low = m; else high = m; }
        const long = at[high] - at[low] || 1, t = (time - at[low]) / long, a = get(low), b = get(high);
        if (how === 'STEP') return a;
        let out;
        if (cubic) {
            const t2 = t * t, t3 = t2 * t, leave = (low * 3 + 2) * wide, come = high * 3 * wide;
            out = a.map((x, i) => (2 * t3 - 3 * t2 + 1) * x + (t3 - 2 * t2 + t) * long * to[leave + i] + (3 * t2 - 2 * t3) * b[i] + (t3 - t2) * long * to[come + i]);
        } else {
            const back = wide === 4 && a.reduce((s, x, i) => s + x * b[i], 0) < 0 ? -1 : 1; // the short way around
            out = a.map((x, i) => x + (b[i] * back - x) * t);
        }
        return wide === 4 ? WallKilnModel.unit(out) : out;
    }
    bones(skin, all) {
        const out = new Float32Array(Math.max(1, skin.joints.length) * 16);
        skin.joints.forEach((j, i) => { const m = all[j]; if (m) out.set(skin.back && skin.back.length >= (i + 1) * 16 ? WallKilnModel.times(m, skin.back.subarray(i * 16, i * 16 + 16)) : m, i * 16); });
        return out;
    }
    // The ball that holds the model, in all of its motions.
    measure() {
        const low = [Infinity, Infinity, Infinity], high = [-Infinity, -Infinity, -Infinity], points = [];
        const look = all => {
            for (const p of this.parts) {
                const m = all[p.node], bones = p.skin && this.bones(p.skin, all); if (!m && !bones) continue;
                const step = Math.max(1, Math.floor(p.place.count / 1500));
                for (let i = 0; i < p.place.count; i += step) {
                    const x = p.place[i * 3], y = p.place[i * 3 + 1], z = p.place[i * 3 + 2], q = [0, 0, 0];
                    const put = (b, o, by) => { for (let c = 0; c < 3; c++) q[c] += by * (b[o + c] * x + b[o + 4 + c] * y + b[o + 8 + c] * z + b[o + 12 + c]); };
                    if (bones) { for (let k = 0; k < 4; k++) { const by = p.weights[i * 4 + k], j = p.joints[i * 4 + k]; if (by && j < p.skin.joints.length) put(bones, j * 16, by); } } else put(m, 0, 1);
                    if (!q.every(isFinite)) continue;
                    points.push(q); for (let c = 0; c < 3; c++) { low[c] = Math.min(low[c], q[c]); high[c] = Math.max(high[c], q[c]); }
                }
            }
        };
        look(this.pose());
        for (const m of this.motions.slice(0, 8)) for (let i = 0; i < 6; i++) look(this.pose(m, m.length * i / 6));
        if (!points.length) throw new Error('there is nothing to draw in the file');
        this.middle = low.map((v, c) => (v + high[c]) / 2);
        const [a, b, c] = this.middle; let r = 0; for (const q of points) r = Math.max(r, Math.hypot(q[0] - a, q[1] - b, q[2] - c));
        this.radius = r * 1.01 || 1;
    }

    // ── How a layer is seen ──
    // The eye is `far` away from the middle; `reach` says how much larger than the layer's box the picture is.
    static eye(l) {
        const lens = Math.max(5, Math.min(60, l.lens == null ? 30 : +l.lens || 30)) * Math.PI / 360, far = 1 / Math.tan(lens), half = Math.max(1, Math.min(l.w, l.h) / 2);
        const z = Math.max(-200, Math.min(far - 1.2, (l.z || 0) / half));
        return { far, z, reach: Math.min(8, far / Math.sqrt((far - z) ** 2 - 1)) };
    }

    // One WebGL canvas for all players of the page; null where there is no WebGL 2.
    static engine() {
        if (WallKilnModel.made === undefined) {
            try { WallKilnModel.made = WallKilnModel.makeEngine(); } catch (e) { console.error('3D', e); WallKilnModel.made = null; }
        }
        return WallKilnModel.made;
    }
    static makeEngine() {
        const canvas = document.createElement('canvas'), gl = canvas.getContext('webgl2', { alpha: true, premultipliedAlpha: true, antialias: true, depth: true });
        if (!gl) return null;
        // The driver started anew: everything is made again with the next picture.
        canvas.addEventListener('webglcontextlost', () => { if (!WallKilnModel.made || WallKilnModel.made.canvas === canvas) WallKilnModel.made = undefined; });
        const part = (kind, text) => {
            const s = gl.createShader(kind); gl.shaderSource(s, '#version 300 es\n' + text); gl.compileShader(s);
            if (!gl.getShaderParameter(s, gl.COMPILE_STATUS) && !gl.isContextLost()) throw new Error(gl.getShaderInfoLog(s));
            return s;
        };
        const program = gl.createProgram(), INPUTS = ['place', 'normal', 'uv', 'uv1', 'tint', 'joints', 'weights'];
        gl.attachShader(program, part(gl.VERTEX_SHADER, `
            precision highp float; precision highp int; precision highp sampler2D;
            in vec3 place, normal; in vec2 uv, uv1; in vec4 tint, weights; in uvec4 joints;
            uniform mat4 model, world; uniform vec4 lens; uniform bool boned; uniform sampler2D bones;
            out vec3 at, up; out vec4 uvs, tone;
            mat4 bone(uint j) { int y = int(j); return mat4(texelFetch(bones, ivec2(0, y), 0), texelFetch(bones, ivec2(1, y), 0), texelFetch(bones, ivec2(2, y), 0), texelFetch(bones, ivec2(3, y), 0)); }
            void main() {
                mat4 m = model;
                if (boned) m = bone(joints.x) * weights.x + bone(joints.y) * weights.y + bone(joints.z) * weights.z + bone(joints.w) * weights.w;
                m = world * m;
                vec4 p = m * vec4(place, 1.0);
                mat3 k = mat3(m);
                // As the inverse transposed, also when one side is stretched or mirrored.
                up = mat3(cross(k[1], k[2]), cross(k[2], k[0]), cross(k[0], k[1])) * normal * (determinant(k) < 0.0 ? -1.0 : 1.0);
                at = p.xyz; uvs = vec4(uv, uv1); tone = tint;
                // lens: how large, how far the eye is, and the nearest and farthest that is drawn
                float away = lens.y - p.z;
                gl_Position = vec4(p.xy * lens.x, (away * (lens.w + lens.z) - 2.0 * lens.w * lens.z) / (lens.w - lens.z), away);
            }`));
        gl.attachShader(program, part(gl.FRAGMENT_SHADER, `
            precision highp float; precision highp int;
            in vec3 at, up; in vec4 uvs, tone; out vec4 seen;
            uniform sampler2D baseMap, surfaceMap, normalMap, shadeMap, lightMap;
            uniform float maps[5], sets[5];
            uniform vec4 color; uniform vec3 emit, lightTo, lightColor, rimColor, paint; uniform vec2 surface;
            uniform float far, ambient, rim, cut, bump, shaded, shine; uniform int mode; uniform bool flatly, unlit;
            vec2 of(int i) { return sets[i] > 0.5 ? uvs.zw : uvs.xy; }
            // A room to be mirrored: a bright window above, a dim floor, soft when the surface is rough.
            vec3 room(vec3 d, float rough) {
                float soft = mix(0.06, 0.9, rough), high = d.y;
                vec3 c = mix(vec3(0.16, 0.15, 0.17), vec3(0.62, 0.68, 0.78), smoothstep(-soft - 0.1, soft + 0.1, high));
                float window = smoothstep(0.55 - soft * 0.5, 0.62 + soft * 0.5, high) * smoothstep(-0.75 - soft, -0.15, d.z * 0.5 + d.x * 0.5);
                float strip = smoothstep(0.12 + soft * 0.4, 0.0, abs(d.x + 0.72)) * smoothstep(-0.6, 0.1, high);
                return c + (vec3(1.5) * window + vec3(0.9, 0.95, 1.0) * strip) * mix(1.0, 0.35, rough);
            }
            void main() {
                vec4 base = color * tone;
                if (maps[0] > 0.5) base *= texture(baseMap, of(0));
                if (mode == 1 && base.a < cut) discard;
                float a = mode == 2 ? clamp(base.a, 0.0, 1.0) : 1.0;
                base.rgb *= paint;
                vec3 v = normalize(vec3(0.0, 0.0, far) - at), n = flatly ? normalize(cross(dFdx(at), dFdy(at))) : normalize(up), lit;
                vec3 own = emit * paint; if (maps[4] > 0.5) own *= texture(lightMap, of(4)).rgb;
                own += base.rgb * shine;
                if (unlit) lit = base.rgb + own;
                else {
                    if (!flatly && !gl_FrontFacing) n = -n;
                    if (maps[2] > 0.5) {
                        // The directions of the texture on the surface, from how it changes on the screen.
                        vec2 t = of(2), tx = dFdx(t), ty = dFdy(t); vec3 px = dFdx(at), py = dFdy(at), sx = cross(py, n), sy = cross(n, px);
                        vec3 along = sx * tx.x + sy * ty.x, down = sx * tx.y + sy * ty.y;
                        float most = max(dot(along, along), dot(down, down));
                        vec3 m = texture(normalMap, t).xyz * 2.0 - 1.0; m.xy *= bump;
                        if (most > 0.0) n = normalize(mat3(along * inversesqrt(most), down * inversesqrt(most), n) * vec3(m.x, m.y, m.z));
                    }
                    float metal = surface.x, rough = surface.y;
                    if (maps[1] > 0.5) { vec4 s = texture(surfaceMap, of(1)); rough *= s.g; metal *= s.b; }
                    metal = clamp(metal, 0.0, 1.0); rough = clamp(rough, 0.045, 1.0);
                    float open = maps[3] > 0.5 ? mix(1.0, texture(shadeMap, of(3)).r, shaded) : 1.0;
                    vec3 body = base.rgb * (1.0 - metal), mirror = mix(vec3(0.04), base.rgb, metal), h = normalize(v + lightTo);
                    float nl = max(dot(n, lightTo), 0.0), nv = max(dot(n, v), 1e-3), nh = max(dot(n, h), 0.0), q = rough * rough, q2 = q * q;
                    float spread = q2 / max(3.14159265 * pow(nh * nh * (q2 - 1.0) + 1.0, 2.0), 1e-6), hidden = 0.5 / max(nl * sqrt(nv * nv * (1.0 - q2) + q2) + nv * sqrt(nl * nl * (1.0 - q2) + q2), 1e-4);
                    vec3 f = mirror + (1.0 - mirror) * pow(1.0 - max(dot(v, h), 0.0), 5.0);
                    lit = (body * (1.0 - f) + min(f * spread * hidden * 3.14159265, vec3(16.0))) * lightColor * nl;
                    vec3 edge = mirror + (max(vec3(1.0 - rough), mirror) - mirror) * pow(1.0 - nv, 5.0);
                    lit += (body * mix(vec3(0.42, 0.40, 0.43), vec3(0.85, 0.90, 1.0), n.y * 0.5 + 0.5) + edge * room(reflect(-v, n), rough)) * ambient * open;
                    lit += rimColor * pow(1.0 - nv, 3.0) * rim;
                    lit += own;
                    // What is too bright goes softly to white.
                    lit = mix(lit, 1.0 - 0.2 * exp(-(lit - 0.8) / 0.2), step(0.8, lit));
                }
                lit = clamp(lit, 0.0, 1.0);
                seen = vec4(mix(lit * 12.92, 1.055 * pow(max(lit, vec3(1e-5)), vec3(1.0 / 2.4)) - 0.055, step(0.0031308, lit)) * a, a);
            }`));
        INPUTS.forEach((name, i) => gl.bindAttribLocation(program, i, name));
        gl.linkProgram(program);
        if (!gl.getProgramParameter(program, gl.LINK_STATUS) && !gl.isContextLost()) throw new Error(gl.getProgramInfoLog(program));
        gl.useProgram(program);
        const u = {}; for (const n of ['model', 'world', 'lens', 'boned', 'bones', 'maps', 'sets', 'color', 'emit', 'lightTo', 'lightColor', 'rimColor', 'paint', 'surface', 'far', 'ambient', 'rim', 'cut', 'bump', 'shaded', 'shine', 'mode', 'flatly', 'unlit']) u[n] = gl.getUniformLocation(program, n);
        const MAPS = ['base', 'surface', 'normal', 'shade', 'light'];
        MAPS.forEach((n, i) => gl.uniform1i(gl.getUniformLocation(program, n + 'Map'), i)); gl.uniform1i(u.bones, 5);
        const white = gl.createTexture(); gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, white); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([255, 255, 255, 255]));
        const boneMap = gl.createTexture(); gl.activeTexture(gl.TEXTURE5); gl.bindTexture(gl.TEXTURE_2D, boneMap);
        for (const what of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, what, gl.NEAREST);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, 4, 1, 0, gl.RGBA, gl.FLOAT, new Float32Array(16));
        gl.enable(gl.DEPTH_TEST);
        gl.vertexAttribI4ui(5, 0, 0, 0, 0); // whole numbers also where a part has no skeleton, or nothing is drawn

        // Blur is done here, not by the filter of the canvas: in browsers that draw through Vulkan that
        // filter sometimes leaves stripes. Once across, once down; the picture goes from the canvas to
        // one texture, across to the other, and down back to the canvas.
        const soften = gl.createProgram();
        gl.attachShader(soften, part(gl.VERTEX_SHADER, 'void main() { gl_Position = vec4(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0, 0.0, 1.0); }'));
        gl.attachShader(soften, part(gl.FRAGMENT_SHADER, `
            precision highp float; precision highp int;
            uniform sampler2D from; uniform ivec2 way; uniform float wide; uniform ivec2 size; out vec4 seen;
            void main() {
                ivec2 at = ivec2(gl_FragCoord.xy); int far = min(32, int(ceil(wide * 3.0))); vec4 sum = vec4(0.0); float all = 0.0;
                for (int i = -far; i <= far; i++) {
                    float w = exp(-float(i * i) / (2.0 * wide * wide)); ivec2 p = at + way * i; all += w;
                    if (p.x >= 0 && p.y >= 0 && p.x < size.x && p.y < size.y) sum += texelFetch(from, p, 0) * w;
                }
                seen = sum / all;
            }`));
        gl.linkProgram(soften);
        if (!gl.getProgramParameter(soften, gl.LINK_STATUS) && !gl.isContextLost()) throw new Error(gl.getProgramInfoLog(soften));
        const s = {}; for (const n of ['from', 'way', 'wide', 'size']) s[n] = gl.getUniformLocation(soften, n);
        const sheets = [gl.createTexture(), gl.createTexture()], frame = gl.createFramebuffer(), room = { w: 0, h: 0 };
        // The lower left W x H pixels of the canvas, or the 2D canvas `from` of that size, blurred into the same place.
        const blurred = (W, H, x, y, from) => {
            gl.activeTexture(gl.TEXTURE0); gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND); gl.disable(gl.CULL_FACE); gl.viewport(0, 0, W, H);
            if (room.w < W || room.h < H) {
                room.w = Math.max(room.w, Math.ceil(W / 128) * 128); room.h = Math.max(room.h, Math.ceil(H / 128) * 128);
                for (const t of sheets) {
                    gl.bindTexture(gl.TEXTURE_2D, t); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, room.w, room.h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
                    for (const what of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, what, gl.NEAREST);
                }
            }
            gl.bindTexture(gl.TEXTURE_2D, sheets[0]);
            if (from) {
                gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true); gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true);
                gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, from);
            } else gl.copyTexSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 0, 0, W, H);
            gl.bindVertexArray(null); gl.useProgram(soften); gl.uniform1i(s.from, 0); gl.uniform2i(s.size, W, H);
            gl.bindFramebuffer(gl.FRAMEBUFFER, frame); gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, sheets[1], 0);
            gl.uniform2i(s.way, 1, 0); gl.uniform1f(s.wide, Math.max(0.1, x)); gl.drawArrays(gl.TRIANGLES, 0, 3);
            gl.bindFramebuffer(gl.FRAMEBUFFER, null); gl.bindTexture(gl.TEXTURE_2D, sheets[1]);
            // Nothing of an earlier picture beside this one: the browser smooths over the edge.
            gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT);
            gl.uniform2i(s.way, 0, 1); gl.uniform1f(s.wide, Math.max(0.1, y)); gl.drawArrays(gl.TRIANGLES, 0, 3);
            gl.useProgram(program); gl.enable(gl.DEPTH_TEST);
        };

        const kept = new Map(); // model → what it has on the graphics card
        const give = m => {
            if (kept.has(m)) return kept.get(m);
            const has = { arrays: [], buffers: [], textures: new Map() };
            for (const p of m.parts) {
                const array = gl.createVertexArray(); gl.bindVertexArray(array);
                INPUTS.forEach((name, i) => {
                    const v = p[name]; if (!v) return;
                    const b = gl.createBuffer(); has.buffers.push(b); gl.bindBuffer(gl.ARRAY_BUFFER, b); gl.bufferData(gl.ARRAY_BUFFER, v, gl.STATIC_DRAW); gl.enableVertexAttribArray(i);
                    if (name === 'joints') gl.vertexAttribIPointer(i, 4, gl.UNSIGNED_SHORT, 0, 0); else gl.vertexAttribPointer(i, v.wide, gl.FLOAT, false, 0, 0);
                });
                if (p.corners) { const b = gl.createBuffer(); has.buffers.push(b); gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, b); gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, p.corners, gl.STATIC_DRAW); }
                has.arrays.push(array);
            }
            gl.bindVertexArray(null); kept.set(m, has); return has;
        };
        const picture = (m, has, t, bright) => {
            const key = [t.image, t.wrapS, t.wrapT, t.sharp, bright].join(); if (has.textures.has(key)) return has.textures.get(key);
            const x = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, x);
            gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false); gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false);
            gl.texImage2D(gl.TEXTURE_2D, 0, bright ? gl.SRGB8_ALPHA8 : gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, m.images[t.image]); gl.generateMipmap(gl.TEXTURE_2D);
            const wrap = w => [gl.CLAMP_TO_EDGE, gl.MIRRORED_REPEAT, gl.REPEAT].includes(w) ? w : gl.REPEAT;
            gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, wrap(t.wrapS)); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, wrap(t.wrapT));
            gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, t.sharp ? gl.NEAREST : gl.LINEAR);
            has.textures.set(key, x); return x;
        };
        const linear = c => (/^#[0-9a-f]{6}$/i.test(c) ? [1, 3, 5].map(i => parseInt(c.slice(i, i + 2), 16) / 255) : [1, 1, 1]).map(v => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
        const most = Math.min(4096, gl.getParameter(gl.MAX_RENDERBUFFER_SIZE));
        return {
            canvas, most,
            // A 2D canvas blurred; `far` in its pixels, at most 10.
            soften(from, far) {
                const W = from.width, H = from.height;
                if (canvas.width < W) canvas.width = W; if (canvas.height < H) canvas.height = H;
                blurred(W, H, far, far, from);
                return { canvas, top: canvas.height - H };
            },
            forget(m) {
                const has = kept.get(m); if (!has) return;
                for (const a of has.arrays) gl.deleteVertexArray(a); for (const b of has.buffers) gl.deleteBuffer(b); for (const t of has.textures.values()) gl.deleteTexture(t);
                kept.delete(m);
            },
            // The layer `l` in a square of `size` pixels at the lower left of the canvas. `turned`: how far
            // the player will turn the picture (the light must not turn with it); `time` for its motions.
            // `reach`: how much larger than the layer's box the picture is; `soft`: how far it is blurred
            // across and down, as parts of the picture.
            draw(m, l, size, turned, time, reach, soft) {
                // What is blurred needs fewer pixels.
                const far = soft ? Math.max(soft.x, soft.y) * size : 0; if (far > WallKilnModel.SOFT) size *= WallKilnModel.SOFT / far;
                const S = Math.max(8, Math.min(most, Math.round(size))), or = (v, other) => v == null || !isFinite(v) ? other : +v;
                // It only grows, so that layers of several sizes do not make it anew each time.
                if (canvas.width < S) canvas.width = S; if (canvas.height < S) canvas.height = S;
                const has = give(m), eye = WallKilnModel.eye(l), rad = Math.PI / 180, away = eye.far - eye.z;
                gl.viewport(0, 0, S, S); gl.depthMask(true); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
                const cx = Math.cos(or(l.rotX, 0) * rad), sx = Math.sin(or(l.rotX, 0) * rad), cy = Math.cos(or(l.rotY, 0) * rad), sy = Math.sin(or(l.rotY, 0) * rad), k = 1 / m.radius;
                // First around its own upright line, then towards the eye or away from it.
                const turn = [cy * k, sx * sy * k, -cx * sy * k, 0, 0, cx * k, sx * k, 0, sy * k, -sx * cy * k, cx * cy * k, 0, 0, 0, eye.z, 1];
                const world = WallKilnModel.times(turn, [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, ...m.middle.map(v => -v), 1]);
                gl.uniformMatrix4fv(u.world, false, world); gl.uniform4f(u.lens, eye.far / (reach || eye.reach), eye.far, Math.max(0.02, away - 1.1), away + 1.1); gl.uniform1f(u.far, eye.far);
                const side = or(l.lightDir, -40) * rad, high = or(l.lightHigh, 40) * rad, c = Math.cos(turned), s = Math.sin(turned);
                const lx = Math.sin(side) * Math.cos(high), ly = Math.sin(high), lz = Math.cos(side) * Math.cos(high);
                gl.uniform3f(u.lightTo, lx * c - ly * s, lx * s + ly * c, lz);
                gl.uniform3fv(u.lightColor, linear(l.lightColor || '#ffffff').map(v => v * or(l.light, 100) / 100)); gl.uniform1f(u.ambient, or(l.ambient, 60) / 100);
                gl.uniform3fv(u.rimColor, linear(l.rimColor || '#ffffff')); gl.uniform1f(u.rim, or(l.rim, 0) / 100);
                const own = l.material === 'own', paint = linear(l.color || '#ffffff');
                gl.uniform3fv(u.paint, paint); gl.uniform1f(u.shine, or(l.emit, 0) / 100);

                const motion = m.motions[Math.round(or(l.act, 1)) - 1], all = m.pose(motion, motion ? (((time * or(l.actSpeed, 100) / 100) % motion.length) + motion.length) % motion.length : 0);
                const one = (p, i) => {
                    const at = all[p.node]; if (!at) return;
                    const a = own ? { ...p.material, color: [1, 1, 1, 1], metal: or(l.metal, 0) / 100, rough: or(l.rough, 40) / 100, emit: [0, 0, 0], base: null, surface: null, light: null, mode: 0, unlit: false } : p.material;
                    gl.uniformMatrix4fv(u.model, false, at); gl.uniform1i(u.boned, p.skin ? 1 : 0);
                    if (p.skin) { const b = m.bones(p.skin, all); gl.activeTexture(gl.TEXTURE5); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, 4, b.length / 16, 0, gl.RGBA, gl.FLOAT, b); }
                    MAPS.forEach((n, j) => { gl.activeTexture(gl.TEXTURE0 + j); gl.bindTexture(gl.TEXTURE_2D, a[n] && p.uv ? picture(m, has, a[n], n === 'base' || n === 'light') : white); });
                    gl.uniform1fv(u.maps, MAPS.map(n => a[n] && p.uv ? 1 : 0)); gl.uniform1fv(u.sets, MAPS.map(n => a[n] && a[n].set && p.uv1 ? 1 : 0));
                    gl.uniform4fv(u.color, a.color); gl.uniform3fv(u.emit, a.emit); gl.uniform2f(u.surface, a.metal, a.rough); gl.uniform1f(u.cut, a.cut);
                    gl.uniform1f(u.bump, a.normal ? a.normal.by : 1); gl.uniform1f(u.shaded, a.shade ? a.shade.by : 1);
                    gl.uniform1i(u.mode, a.mode); gl.uniform1i(u.flatly, p.normal ? 0 : 1); gl.uniform1i(u.unlit, a.unlit ? 1 : 0);
                    gl.bindVertexArray(has.arrays[i]);
                    if (!p.tint || own) { gl.disableVertexAttribArray(4); gl.vertexAttrib4f(4, 1, 1, 1, 1); } else gl.enableVertexAttribArray(4);
                    if (a.both) gl.disable(gl.CULL_FACE); else gl.enable(gl.CULL_FACE);
                    // A mirrored part has its front on the other side.
                    const d = at[0] * (at[5] * at[10] - at[6] * at[9]) - at[4] * (at[1] * at[10] - at[2] * at[9]) + at[8] * (at[1] * at[6] - at[2] * at[5]);
                    gl.frontFace(d < 0 && !p.skin ? gl.CW : gl.CCW);
                    if (a.mode === 2) { gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA); gl.depthMask(false); } else { gl.disable(gl.BLEND); gl.depthMask(true); }
                    if (p.corners) gl.drawElements(p.mode, p.corners.length, gl.UNSIGNED_INT, 0); else gl.drawArrays(p.mode, 0, p.place.count);
                };
                // What one sees through comes last, the farthest first.
                const clear = [], depth = p => { const q = all[p.node]; return q ? world[2] * q[12] + world[6] * q[13] + world[10] * q[14] : 0; };
                m.parts.forEach((p, i) => { if (!own && p.material.mode === 2) clear.push([p, i]); else one(p, i); });
                clear.sort((a, b) => depth(a[0]) - depth(b[0])); for (const [p, i] of clear) one(p, i);
                gl.bindVertexArray(null); gl.depthMask(true);
                if (soft) blurred(S, S, soft.x * S, soft.y * S);
                return { canvas, size: S, top: canvas.height - S }; // WebGL counts from below
            },
        };
    }
}
