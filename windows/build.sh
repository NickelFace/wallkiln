#!/bin/sh
# Build wallkiln.exe for Windows from Linux, in a container with the MinGW toolchain.
# Result: target/win/x86_64-pc-windows-gnu/release/wallkiln.exe
# With --bundle, mpv and ffmpeg go inside the exe (fetched by bundle.sh).
set -e
here="$(cd "$(dirname "$0")/.." && pwd)"
features=""
if [ "$1" = "--bundle" ]; then
  "$here/windows/bundle.sh" >/dev/null
  features="--features bundle"
fi
docker build -q -t wallkiln-winbuild "$here/windows" >/dev/null
mkdir -p "$HOME/.cache/wallkiln-wincargo"
docker run --rm -u "$(id -u):$(id -g)" \
  -v "$here:/src" -w /src \
  -v "$HOME/.cache/wallkiln-wincargo:/cargo-home" -e CARGO_HOME=/cargo-home \
  -e CARGO_TARGET_DIR=/src/target/win -e WALLKILN_BUNDLE=/src/target/win/bundle \
  wallkiln-winbuild sh -c "PATH=/usr/local/cargo/bin:\$PATH cargo build --release --target x86_64-pc-windows-gnu $features"
echo "$here/target/win/x86_64-pc-windows-gnu/release/wallkiln.exe"
