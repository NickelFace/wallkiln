# SPDX-FileCopyrightText: WallKiln Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Makes the ready-made objects of the editor: blender -b --factory-startup -P make.py
# What it makes (the .glb and .svg files) is CC0: anybody may use it for anything.
import bpy, math, os, random
from mathutils import Vector

HERE = os.path.dirname(os.path.abspath(__file__))


def fresh():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    random.seed(4)


def paint(o, colour, rough=0.6, metal=0.0, glow=0.0):
    rgb = [int(colour[i : i + 2], 16) / 255 for i in (1, 3, 5)]
    rgb = [c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in rgb]
    name = f"{colour}-{rough}-{metal}-{glow}"
    m = bpy.data.materials.get(name) or bpy.data.materials.new(name)
    m.use_nodes = True
    b = next(n for n in m.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    b.inputs["Base Color"].default_value = (*rgb, 1)
    b.inputs["Roughness"].default_value = rough
    b.inputs["Metallic"].default_value = metal
    if glow:
        b.inputs["Emission Color"].default_value = (*rgb, 1)
        b.inputs["Emission Strength"].default_value = glow
    o.data.materials.clear()
    o.data.materials.append(m)
    return o


def put(make, at=(0, 0, 0), size=(1, 1, 1), turn=(0, 0, 0), smooth=False, **more):
    make(location=at, rotation=turn, **more)
    o = bpy.context.object
    o.scale = size
    if smooth:
        bpy.ops.object.shade_smooth()
    return o


ops = bpy.ops.mesh
ball = lambda at, size, detail=2, smooth=False, **k: put(ops.primitive_ico_sphere_add, at, size if isinstance(size, tuple) else (size,) * 3, smooth=smooth, subdivisions=detail, **k)
cone = lambda at, r1, r2, h, n=8, **k: put(ops.primitive_cone_add, at, vertices=n, radius1=r1, radius2=r2, depth=h, **k)


def mesh(points, faces):
    m = bpy.data.meshes.new("m")
    m.from_pydata(points, [], faces)
    m.update()
    o = bpy.data.objects.new("m", m)
    bpy.context.collection.objects.link(o)
    return o


def plate(outline, thick, bevel):
    """A flat form with round edges, standing upright and facing the viewer."""
    c = bpy.data.curves.new("c", "CURVE")
    c.dimensions, c.fill_mode, c.extrude, c.bevel_depth, c.bevel_resolution = "2D", "BOTH", thick, bevel, 2
    s = c.splines.new("POLY")
    s.points.add(len(outline) - 1)
    for p, (x, y) in zip(s.points, outline):
        p.co = (x, y, 0, 1)
    s.use_cyclic_u = True
    o = bpy.data.objects.new("c", c)
    bpy.context.collection.objects.link(o)
    o.rotation_euler = (math.pi / 2, 0, 0)
    bpy.context.view_layer.objects.active = o
    o.select_set(True)
    bpy.ops.object.convert(target="MESH")
    return bpy.context.object


def crystal(at, r, h, turn=(0, 0, 0)):
    ring = [(math.cos(i * math.pi / 3) * r, math.sin(i * math.pi / 3) * r) for i in range(6)]
    pts = [(x, y, 0) for x, y in ring] + [(x * 0.9, y * 0.9, h * 0.72) for x, y in ring] + [(0, 0, h)]
    o = mesh(pts, [tuple(reversed(range(6)))] + [(i, (i + 1) % 6, 6 + (i + 1) % 6, 6 + i) for i in range(6)] + [(6 + i, 6 + (i + 1) % 6, 12) for i in range(6)])
    o.location, o.rotation_euler = at, turn
    return o


def rough_up(o, by):
    for v in o.data.vertices:
        v.co += Vector((random.uniform(-by, by) for _ in range(3)))
    return o


def gem():
    n = 8
    ring = lambda r, z, off=0.0: [(math.cos((i + off) * 2 * math.pi / n) * r, math.sin((i + off) * 2 * math.pi / n) * r, z) for i in range(n)]
    pts = ring(0.55, 0.45) + ring(1, 0.12, 0.5) + [(0, 0, -0.95)]
    f = [tuple(range(n))]
    for i in range(n):
        j = (i + 1) % n
        f += [(i, n + i, j), (j, n + i, n + j), (n + i, 2 * n, n + j)]
    paint(mesh(pts, f), "#39c6e8", 0.08, 0.35)


def heart():
    # Like a cushion: the outline gets smaller towards the front and the back.
    n, half = 48, 7
    line = [(0.06 * 16 * math.sin(a) ** 3, 0.06 * (13 * math.cos(a) - 5 * math.cos(2 * a) - 2 * math.cos(3 * a) - math.cos(4 * a))) for a in (i * 2 * math.pi / n for i in range(n))]
    turns = [k * math.pi / 2 / half for k in range(-half + 1, half)]
    pts = [(x * math.cos(t) ** 0.55, 0.38 * math.sin(t), y * math.cos(t) ** 0.55) for t in turns for x, y in line] + [(0, -0.38, 0), (0, 0.38, 0)]
    rows = len(turns)
    f = [(k * n + i, k * n + (i + 1) % n, (k + 1) * n + (i + 1) % n, (k + 1) * n + i) for k in range(rows - 1) for i in range(n)]
    f += [(rows * n, (i + 1) % n, i) for i in range(n)] + [(rows * n + 1, (rows - 1) * n + i, (rows - 1) * n + (i + 1) % n) for i in range(n)]
    o = paint(mesh(pts, f), "#e8304f", 0.25)
    for p in o.data.polygons:
        p.use_smooth = True


def star():
    paint(plate([(math.sin(i * math.pi / 5) * (1 if i % 2 == 0 else 0.48), math.cos(i * math.pi / 5) * (1 if i % 2 == 0 else 0.48)) for i in range(10)], 0.1, 0.1), "#ffc62e", 0.3, 0.4)


def crystals():
    for at, r, h, turn, c in [((0, 0, 0), 0.32, 1.9, (0, 0, 0.2), "#a06bff"), ((0.42, 0.1, 0), 0.22, 1.25, (0, 0.38, 0), "#7d5cff"), ((-0.4, 0, 0), 0.24, 1.4, (0, -0.34, 0.5), "#c07bff"), ((0.1, -0.4, 0), 0.18, 0.9, (0.45, 0.1, 0), "#8f6bff"), ((-0.15, 0.4, 0), 0.2, 1.1, (-0.4, -0.1, 0), "#6f58e8")]:
        paint(crystal(at, r, h, turn), c, 0.12, 0.1, 0.25)
    paint(rough_up(ball((0, 0, -0.08), (0.95, 0.85, 0.28)), 0.06), "#4a4658", 0.95)


def tree():
    paint(cone((0, 0, 0.35), 0.16, 0.11, 0.8, 7), "#7a4a2b", 0.9)
    for z, r, c in [(1.0, 0.85, "#2f7d46"), (1.5, 0.67, "#3a9152"), (1.98, 0.48, "#48a660")]:
        paint(cone((0, 0, z), r, 0.06, 0.85, 9, turn=(0, 0, z)), c, 0.85)


def mushroom():
    paint(cone((0, 0, 0.4), 0.3, 0.2, 0.9, 12, smooth=True), "#f3e6cf", 0.8)
    cap = ball((0, 0, 0.8), (0.9, 0.9, 0.75), 3, True)
    for v in cap.data.vertices:
        v.co.z = max(v.co.z, 0)
    paint(cap, "#d93a32", 0.45)
    for a, up in [(0.2, 0.9), (1.5, 0.55), (2.6, 0.95), (3.7, 0.5), (4.6, 0.8), (5.5, 0.45), (0.8, 0.35), (4.1, 1.25)]:
        d = Vector((math.cos(a) * math.cos(up) * 0.9, math.sin(a) * math.cos(up) * 0.9, math.sin(up) * 0.75))
        paint(ball(tuple(Vector((0, 0, 0.8)) + d * 0.99), 0.12, 2, True), "#fff6ea", 0.6)


def cloud():
    for x, y, z, r in [(-0.95, 0, 0, 0.5), (-0.4, 0.1, 0.22, 0.68), (0.32, 0, 0.3, 0.78), (0.95, 0.05, 0.02, 0.52), (0, -0.35, -0.02, 0.55), (0.55, -0.3, -0.04, 0.48)]:
        paint(ball((x, y, z), (r, r * 0.9, r * 0.85), 3, True), "#f7f9ff", 1.0)


def island():
    rock = cone((0, 0, -0.75), 0.12, 1.0, 1.4, 11)
    paint(rough_up(rock, 0.07), "#7b6a5c", 1.0)
    paint(rough_up(cone((0, 0, 0.02), 1.06, 0.98, 0.2, 11), 0.03), "#5da84e", 0.9)
    for x, y, s in [(-0.35, 0.2, 1.0), (0.3, 0.35, 0.75), (0.02, -0.35, 0.6)]:
        paint(cone((x, y, 0.1 + 0.15 * s), 0.07 * s, 0.05 * s, 0.35 * s, 6), "#7a4a2b", 0.9)
        paint(cone((x, y, 0.1 + 0.62 * s), 0.3 * s, 0.02, 0.75 * s, 8), "#2f7d46", 0.85)
    paint(rough_up(ball((0.55, -0.2, 0.18), (0.2, 0.16, 0.15), 1), 0.03), "#9a948c", 1.0)


def planet():
    paint(ball((0, 0, 0), 0.8, 4, True), "#e8a35c", 0.7)
    for r, w, c in [(1.15, 0.1, "#f0d9ae"), (1.42, 0.12, "#c79d6e")]:
        ops.primitive_torus_add(major_radius=r, minor_radius=w, major_segments=56, minor_segments=6, rotation=(0.35, 0.2, 0))
        o = bpy.context.object
        o.scale = (1, 1, 0.12)
        paint(o, c, 0.8)


def rocket():
    n, line = 16, [(0, 1.5), (0.16, 1.25), (0.3, 0.9), (0.38, 0.45), (0.38, 0), (0.3, -0.45), (0.24, -0.6), (0, -0.6)]
    pts = [(math.cos(i * 2 * math.pi / n) * r, math.sin(i * 2 * math.pi / n) * r, z) for r, z in line for i in range(n)]
    f = [(k * n + i, (k + 1) * n + i, (k + 1) * n + (i + 1) % n, k * n + (i + 1) % n) for k in range(len(line) - 1) for i in range(n)]
    body = paint(mesh(pts, f), "#eef1f6", 0.35, 0.1)
    red = paint(ball((9, 9, 9), 0.1), "#d8433b", 0.4).data.materials[0]
    bpy.data.objects.remove(bpy.context.object)
    body.data.materials.append(red)
    for p in body.data.polygons:
        p.use_smooth = True
        p.material_index = 1 if p.center.z > 0.85 else 0
    for i in range(3):
        a = i * 2 * math.pi / 3 + math.pi / 6
        fin = mesh([(0.3, -0.04, 0), (0.3, 0.04, 0), (0.72, 0.03, -0.75), (0.72, -0.03, -0.75), (0.26, -0.04, -0.5), (0.26, 0.04, -0.5)], [(0, 1, 2, 3), (4, 3, 2, 5), (0, 3, 4), (1, 5, 2), (0, 4, 5, 1)])
        fin.rotation_euler = (0, 0, a)
        paint(fin, "#d8433b", 0.4)
    paint(ball((0, -0.35, 0.5), (0.17, 0.07, 0.17), 3, True), "#58b7e8", 0.1, 0.2)
    paint(cone((0, 0, -0.95), 0.02, 0.2, 0.7, 10, smooth=True), "#ff9a2e", 0.6, 0, 3)


def boat():
    x = [-1.1, -0.6, 0, 0.6, 1.15]
    w = [0.3, 0.42, 0.46, 0.36, 0.02]
    top = [(a, b, 0.32 + 0.12 * abs(a)) for a, b in zip(x, w)] + [(a, -b, 0.32 + 0.12 * abs(a)) for a, b in zip(x, w)]
    low = [(a * 0.8, b * 0.5, -0.1) for a, b in zip(x, w)] + [(a * 0.8, -b * 0.5, -0.1) for a, b in zip(x, w)]
    f = []
    for i in range(4):
        f += [(i, i + 1, 11 + i, 10 + i), (5 + i, 15 + i, 16 + i, 6 + i), (10 + i, 11 + i, 16 + i, 15 + i), (i, 5 + i, 6 + i, i + 1)]
    f += [(0, 10, 15, 5), (4, 9, 19, 14)]
    paint(mesh(top + low, f), "#9b5a32", 0.8)
    paint(cone((0, 0, 1.1), 0.04, 0.03, 1.7, 8), "#6b4024", 0.8)
    for pts, c in [([(0.06, 0, 0.55), (0.06, 0, 1.9), (0.95, 0, 0.6)], "#fbf4e6"), ([(-0.06, 0, 0.6), (-0.06, 0, 1.7), (-0.75, 0, 0.62)], "#e8604c")]:
        back = [(a, b + 0.03, z) for a, b, z in pts]
        paint(mesh(pts + back, [(0, 1, 2), (5, 4, 3), (0, 3, 4, 1), (1, 4, 5, 2), (2, 5, 3, 0)]), c, 0.9)


def lantern():
    paint(cone((0, 0, 0), 0.5, 0.5, 0.12, 6), "#3a3340", 0.5, 0.6)
    paint(cone((0, 0, 0.95), 0.62, 0.12, 0.4, 6), "#3a3340", 0.5, 0.6)
    for i in range(6):
        a = i * math.pi / 3
        paint(cone((math.sin(a) * 0.43, math.cos(a) * 0.43, 0.42), 0.035, 0.035, 0.75, 6), "#3a3340", 0.5, 0.6)
    paint(ball((0, 0, 0.36), (0.2, 0.2, 0.28), 3, True), "#ffb347", 0.6, 0, 4)
    ops.primitive_torus_add(location=(0, 0, 1.28), rotation=(math.pi / 2, 0, 0), major_radius=0.15, minor_radius=0.03, major_segments=20, minor_segments=6)
    paint(bpy.context.object, "#3a3340", 0.5, 0.6)


for make in [gem, heart, star, crystals, tree, mushroom, cloud, island, planet, rocket, boat, lantern]:
    fresh()
    make()
    bpy.ops.object.select_all(action="SELECT")
    meshes = [o for o in bpy.context.scene.objects if o.type == "MESH"]
    bpy.context.view_layer.objects.active = meshes[0]
    if len(meshes) > 1:
        bpy.ops.object.join()
    o = bpy.context.object
    o.name = o.data.name = make.__name__
    # Every face looks outward.
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.mesh.normals_make_consistent(inside=False)
    bpy.ops.object.mode_set(mode="OBJECT")
    bpy.ops.export_scene.gltf(filepath=os.path.join(HERE, make.__name__ + ".glb"), export_format="GLB", export_animations=False, export_texcoords=False, export_copyright="CC0 1.0, WallKiln Contributors")


def svg(name, w, h, inner):
    with open(os.path.join(HERE, name + ".svg"), "w") as f:
        f.write(f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><!-- CC0 1.0, WallKiln Contributors -->{inner}</svg>\n')


def shade(name, *stops, straight=True):
    inner = "".join(f'<stop offset="{a}" stop-color="{c}"/>' for a, c in stops)
    return f'<linearGradient id="{name}" x1="0" y1="0" x2="0" y2="1">{inner}</linearGradient>' if straight else f'<radialGradient id="{name}">{inner}</radialGradient>'


def ridge(w, base, high, steps):
    pts = [(i * w / steps, base - random.uniform(0.25, 1) * high * (1 if i % 2 else 0.35)) for i in range(steps + 1)]
    return "M0 600 L" + " L".join(f"{x:.0f} {y:.0f}" for x, y in pts) + f" L{w} 600Z"


random.seed(9)
P = lambda r, a: f"{256 + r * math.cos(a):.1f} {256 + r * math.sin(a):.1f}"
svg("sun", 512, 512, "<defs>" + shade("a", (0, "#fff3b0"), (1, "#ffb52e"), straight=False) + "</defs>" + "".join(f'<path d="M{P(150, i * math.pi / 8 - 0.09)} L{P(238 if i % 2 else 200, i * math.pi / 8)} L{P(150, i * math.pi / 8 + 0.09)}Z" fill="#ffc145"/>' for i in range(16)) + '<circle cx="256" cy="256" r="130" fill="url(#a)"/>')
svg("moon", 512, 512, "<defs>" + shade("a", (0, "#fffbe6"), (1, "#d9d2b0")) + '</defs><path d="M330 60A205 205 0 1 0 452 330A165 165 0 0 1 330 60Z" fill="url(#a)"/><g fill="#c9c19c" opacity=".55"><circle cx="190" cy="300" r="26"/><circle cx="260" cy="390" r="17"/><circle cx="180" cy="200" r="13"/></g>')
svg("cloud-flat", 640, 360, "<defs>" + shade("a", (0, "#ffffff"), (1, "#cfdcf2")) + '</defs><path d="M150 310a90 90 0 0 1-6-180a130 130 0 0 1 246-38a104 104 0 0 1 134 98a62 62 0 0 1-14 120Z" fill="url(#a)"/>')
svg("sparkle", 512, 512, '<path d="M256 20C268 190 322 244 492 256C322 268 268 322 256 492C244 322 190 268 20 256C190 244 244 190 256 20Z" fill="#fff8dc"/>')
arm = '<path d="M256 256V40M256 110l-44-40M256 110l44-40M256 170l-32-30M256 170l32-30"/>'
svg("snowflake", 512, 512, '<g fill="none" stroke="#e6f4ff" stroke-width="16" stroke-linecap="round" stroke-linejoin="round">' + "".join(f'<g transform="rotate({i * 60} 256 256)">{arm}</g>' for i in range(6)) + "</g>")
svg("leaf", 512, 512, "<defs>" + shade("a", (0, "#8ed36a"), (1, "#2e8b4a")) + '</defs><path d="M90 440C40 220 200 70 450 60C450 300 320 480 90 440Z" fill="url(#a)"/><path d="M60 480C160 340 260 230 400 120M180 340l10-110M180 340l120-6M262 254l8-90M262 254l100-6" fill="none" stroke="#1f6b38" stroke-width="10" stroke-linecap="round"/>')
svg("bird", 640, 320, '<path d="M20 120C130 40 240 70 310 190C370 70 490 30 620 90C500 90 420 150 370 240C350 280 280 285 262 240C220 140 130 100 20 120Z" fill="#1b2033"/>')
svg("mountains", 1920, 600, "<defs>" + shade("a", (0, "#8fa5c9"), (1, "#5d7299")) + shade("b", (0, "#4a5d86"), (1, "#2a3756")) + f'</defs><path d="{ridge(1920, 330, 300, 12)}" fill="url(#a)"/><path d="{ridge(1920, 470, 260, 16)}" fill="url(#b)"/>')
svg("hills", 1920, 500, "<defs>" + shade("a", (0, "#7fbf73"), (1, "#4c8f56")) + shade("b", (0, "#4f9a57"), (1, "#25603c")) + '</defs><path d="M0 260C260 90 520 60 860 200S1500 60 1920 190V500H0Z" fill="url(#a)"/><path d="M0 380C320 220 620 330 980 350S1600 210 1920 330V500H0Z" fill="url(#b)"/>')
city, x = "", 0
while x < 1920:
    w, h = random.randint(70, 150), random.randint(140, 500)
    city += f'<path d="M{x} {600 - h}h{min(w, 1920 - x)}v{h}h-{min(w, 1920 - x)}z" fill="#141a2e"/>'
    city += "".join(f'<path d="M{a} {b}h10v14h-10z" fill="#ffd37a" opacity="{random.choice([0.9, 0.6, 0.35])}"/>' for a in range(x + 14, min(x + w, 1920) - 18, 24) for b in range(620 - h, 580, 32) if random.random() < 0.38)
    x += w
svg("skyline", 1920, 600, city)
wave = lambda y, d: f"M0 {y}" + "".join(f"q80 -{d} 160 0t160 0" for _ in range(6)) + "V400H0Z"
svg("sea", 1920, 400, f'<path d="{wave(110, 60)}" fill="#4aa3d8"/><path d="{wave(190, 48)}" fill="#2c7fb8"/><path d="{wave(270, 40)}" fill="#1b5c8f"/>')
svg("lightning", 320, 640, "<defs>" + shade("a", (0, "#fffbe0"), (1, "#ffd23e")) + '</defs><path d="M190 10L50 350H150L110 630L280 250H175L250 10Z" fill="url(#a)"/>')
