#!/bin/sh
# SPDX-FileCopyrightText: WallKiln Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Build the org.wallkiln.live QML module and put it where WallKiln tells
# Plasma to look (~/.local/lib/qt6/qml). Needs cmake, qt6-base-dev and
# qt6-declarative-dev (and qt6-webengine-dev for web pages that use the
# network). After the first install, applying a scene that reacts
# to sound or the mouse (or a web page) asks for one restart of Plasma.
# Rebuild it after updating WallKiln: the frame file changes between versions.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
build="${CARGO_TARGET_DIR:-$here/../target}/live"
dest="$HOME/.local/lib/qt6/qml/org/wallkiln/live"
cmake -S "$here" -B "$build" -DCMAKE_BUILD_TYPE=Release >/dev/null
cmake --build "$build" -j"$(nproc)"
mkdir -p "$dest"
# A new file rather than overwriting the one a running Plasma has loaded.
for f in qmldir wallkiln_live.qmltypes libwallkiln_live.so wallkiln-play; do
    cp "$build/qml/org/wallkiln/live/$f" "$dest/$f.new"
    mv "$dest/$f.new" "$dest/$f"
done
# What draws web pages outside Plasma, when it could be built.
if [ -f "$build/qml/org/wallkiln/live/wallkiln-web" ]; then
    cp "$build/qml/org/wallkiln/live/wallkiln-web" "$dest/wallkiln-web.new"
    mv "$dest/wallkiln-web.new" "$dest/wallkiln-web"
fi
echo "installed in $dest"
# The guard that lets web pages reach the network, when it could be built.
web="$build/qml/org/wallkiln/web"
if [ -f "$web/qmldir" ]; then
    wdest="$HOME/.local/lib/qt6/qml/org/wallkiln/web"
    mkdir -p "$wdest"
    for f in qmldir wallkiln_web.qmltypes libwallkiln_web.so; do
        cp "$web/$f" "$wdest/$f.new"
        mv "$wdest/$f.new" "$wdest/$f"
    done
    echo "installed in $wdest"
else
    echo "web pages stay off the network and are drawn inside Plasma: install qt6-webengine-dev and run this again"
fi
