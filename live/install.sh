#!/bin/sh
# SPDX-FileCopyrightText: WallKiln Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Build the org.wallkiln.live QML module and put it where WallKiln tells
# Plasma to look (~/.local/lib/qt6/qml). Needs cmake, qt6-base-dev and
# qt6-declarative-dev. After the first install, applying a scene that reacts
# to sound or the mouse (or a web page) asks for one restart of Plasma.
# Rebuild it after updating WallKiln: the frame file changes between versions.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
build="$here/../target/live"
dest="$HOME/.local/lib/qt6/qml/org/wallkiln/live"
cmake -S "$here" -B "$build" -DCMAKE_BUILD_TYPE=Release >/dev/null
cmake --build "$build" -j"$(nproc)"
mkdir -p "$dest"
# A new file rather than overwriting the one a running Plasma has loaded.
for f in qmldir wallkiln_live.qmltypes libwallkiln_live.so; do
    cp "$build/qml/org/wallkiln/live/$f" "$dest/$f.new"
    mv "$dest/$f.new" "$dest/$f"
done
echo "installed in $dest"
