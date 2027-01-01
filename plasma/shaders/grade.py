#!/usr/bin/env python3
# SPDX-FileCopyrightText: WallKiln Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Write grade.frag.qsb, the shader that colours videos, pictures and pages in the Plasma plugin.

Qt 6 wants its shaders compiled by `qsb`, which is not part of the usual development packages. For OpenGL, which
Plasma draws with, the compiled file only holds the GLSL sources and what they are given, so this writes it in the
container of version 5 (Qt 6.4), which every newer Qt reads. The arithmetic is that of `src/grade.rs`.

Run it after changing the shader: python3 plasma/shaders/grade.py
"""
import pathlib
import struct
import zlib

BODY = (pathlib.Path(__file__).resolve().parent / "grade.glsl").read_text()

BLOCK = """struct buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec4 colour;
    vec4 filt;
    vec4 shadows;
    vec4 lights;
};
"""


def source(version):
    head = "#version %s\n" % {100: "100\nprecision highp float;", 120: "120", 150: "150"}[version]
    if version == 150:
        decl = "uniform sampler2D source;\nin vec2 qt_TexCoord0;\nout vec4 fragColor;\n"
        fetch, out = "texture(source, qt_TexCoord0)", "fragColor"
    else:
        decl = "uniform sampler2D source;\nvarying vec2 qt_TexCoord0;\n"
        fetch, out = "texture2D(source, qt_TexCoord0)", "gl_FragColor"
    return (head + BLOCK + "uniform buf ubuf;\n" + decl + BODY + """
void main() {
    vec4 c = %s;
    vec3 v = c.a > 0.0 ? c.rgb / c.a : vec3(0.0);
    v = clamp(graded(v, ubuf.colour, ubuf.filt, ubuf.shadows, ubuf.lights), 0.0, 1.0);
    %s = vec4(v * c.a, c.a) * ubuf.qt_Opacity;
}
""" % (fetch, out)).encode()


def i32(n):
    return struct.pack(">i", n)


def text(s):
    b = s.encode("utf-16-be")
    return i32(len(b)) + b


def data(b):
    return i32(len(b)) + b


# QShaderDescription::VariableType
FLOAT, VEC2, VEC4, MAT4, SAMPLER2D = 1, 2, 4, 11, 40


def variable(name, kind, location=-1, binding=-1):
    # name, type, location, binding, descriptor set, image format, image flags, array dimensions
    descriptor_set = 0 if binding >= 0 else -1
    return text(name) + b"".join(map(i32, [kind, location, binding, descriptor_set, 0, 0, 0]))


def member(name, kind, offset, size, matrix_stride=0):
    # name, type, offset, size, array dimensions, array stride, matrix stride, row major, members
    return text(name) + b"".join(map(i32, [kind, offset, size, 0, 0, matrix_stride])) + b"\0" + i32(0)


def container():
    out = i32(5) + i32(4)  # version, fragment stage
    out += i32(1) + variable("qt_TexCoord0", VEC2, location=0)
    out += i32(1) + variable("fragColor", VEC4, location=0)
    members = [member("qt_Matrix", MAT4, 0, 64, matrix_stride=16), member("qt_Opacity", FLOAT, 64, 4),
               member("colour", VEC4, 80, 16), member("filt", VEC4, 96, 16), member("shadows", VEC4, 112, 16),
               member("lights", VEC4, 128, 16)]
    out += i32(1) + text("buf") + text("ubuf") + i32(144) + i32(0) + i32(0) + i32(len(members)) + b"".join(members)
    out += i32(0) + i32(0)  # push constants, storage blocks
    out += i32(1) + variable("source", SAMPLER2D, binding=1)
    out += bytes(16)  # storage images, local size
    versions = [(120, 0), (150, 0), (100, 1)]  # the flag 1 is OpenGL ES
    out += i32(len(versions))
    for version, flags in versions:
        # GLSL, version, flags, the standard variant
        out += i32(1) + i32(version) + i32(flags) + i32(0) + data(source(version)) + data(b"main")
    out += bytes(8)  # no resource maps
    return out


def main():
    raw = container()
    # As qCompress: the length first.
    packed = struct.pack(">I", len(raw)) + zlib.compress(raw, 9)
    ui = pathlib.Path(__file__).resolve().parent.parent / "org.wallkiln.video" / "contents" / "ui"
    (ui / "grade.frag.qsb").write_bytes(packed)


if __name__ == "__main__":
    main()
