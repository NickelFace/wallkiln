// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// The colours of a video, a picture or a page as the user wants them, as the
// effect of a layer. The shader is written by plasma/shaders/grade.py.
import QtQuick

ShaderEffect {
    // What `wallkiln` told (grade.rs, `uniforms`).
    property var grade
    property variant source
    readonly property vector4d colour: vector(grade.colour)
    readonly property vector4d filt: vector(grade.filter)
    readonly property vector4d shadows: vector(grade.shadows)
    readonly property vector4d lights: vector(grade.lights)

    function vector(v) {
        return Qt.vector4d(v[0], v[1], v[2], v[3])
    }

    fragmentShader: Qt.resolvedUrl("grade.frag.qsb")
    onStatusChanged: if (status === ShaderEffect.Error) console.warn("WallKiln: the colours cannot be changed:", log)
}
