// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// The lights of the keyboard and the case for a web page: `wallkiln led` hands
// its pictures to OpenRGB. Loaded through a Loader: without the
// org.wallkiln.live module, or with one from before `say`, the page gets no lights.
import QtQuick
import org.wallkiln.live

MediaNews {
    command: "led"
}
