#!/bin/sh
# SPDX-FileCopyrightText: WallKiln Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Build a .deb for Kubuntu (and other Debian-based systems with Plasma 6):
# the program, the org.wallkiln.live module, a menu entry and the icon.
# Needs cargo, cmake, qt6-base-dev, qt6-declarative-dev, qt6-webengine-dev
# (without it web pages are drawn inside Plasma) and dpkg-deb.
# Result: target/deb/wallkiln_<version>_<arch>.deb
set -eu
here=$(cd "$(dirname "$0")/../.." && pwd)
cd "$here"
target=${CARGO_TARGET_DIR:-$here/target}
cargo build --release --locked
cmake -S live -B "$target/live-release" -DCMAKE_BUILD_TYPE=Release -Wno-dev >/dev/null
cmake --build "$target/live-release" -j"$(nproc)"

arch=$(dpkg --print-architecture)
multiarch=$(dpkg-architecture -qDEB_HOST_MULTIARCH 2>/dev/null || echo x86_64-linux-gnu)
version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
commit=$(git rev-parse --short=9 HEAD 2>/dev/null || true)
[ -n "$commit" ] && version="$version+git$commit"

root="$target/deb/root"
rm -rf "$root"
install -Dm755 "$target/release/wallkiln" "$root/usr/bin/wallkiln"
qml="$root/usr/lib/$multiarch/qt6/qml/org/wallkiln/live"
for f in qmldir wallkiln_live.qmltypes libwallkiln_live.so; do
    install -Dm644 "$target/live-release/qml/org/wallkiln/live/$f" "$qml/$f"
done
# Shows a wallpaper that is a game in a window of its own.
install -Dm755 "$target/live-release/qml/org/wallkiln/live/wallkiln-play" "$qml/wallkiln-play"
# Draws web pages outside Plasma; built only with qt6-webengine-dev.
if [ -f "$target/live-release/qml/org/wallkiln/live/wallkiln-web" ]; then
    install -Dm755 "$target/live-release/qml/org/wallkiln/live/wallkiln-web" "$qml/wallkiln-web"
fi
install -Dm644 assets/wallkiln.svg "$root/usr/share/icons/hicolor/scalable/apps/wallkiln.svg"
install -Dm644 packaging/wallkiln.desktop "$root/usr/share/applications/wallkiln.desktop"
install -Dm644 LICENSE "$root/usr/share/doc/wallkiln/copyright"

mkdir -p "$root/DEBIAN"
size=$(du -sk "$root/usr" | cut -f1)
cat > "$root/DEBIAN/control" <<CONTROL
Package: wallkiln
Version: $version
Architecture: $arch
Maintainer: WallKiln Contributors <noreply@github.com>
Installed-Size: $size
Depends: libc6, libgcc-s1, libegl1, libqt6core6t64 | libqt6core6, libqt6gui6t64 | libqt6gui6, libqt6qml6, libqt6quick6, ffmpeg, qdbus-qt6, qml6-module-qtmultimedia, qml6-module-org-kde-plasma-plasma5support, qml6-module-qtquick-effects, plasma-workspace
Recommends: curl, qml6-module-qtwebengine, qml6-module-org-kde-layershell, pulseaudio-utils, mpv, zip, unzip, kdialog, libglib2.0-bin, libxkbcommon0, libwayland-client0
Section: x11
Priority: optional
Homepage: https://github.com/NickelFace/wallkiln
Description: live wallpapers for KDE Plasma 6
 Video, scene and web wallpapers for KDE Plasma 6 on Wayland, without Steam.
 Shows Wallpaper Engine wallpapers you already have on disk: scenes are
 rendered to looping videos, or drawn live when they react to sound or the
 mouse.
CONTROL
dpkg-deb --root-owner-group --build "$root" "$target/deb/wallkiln_${version}_$arch.deb" >/dev/null
echo "$target/deb/wallkiln_${version}_$arch.deb"
