#!/bin/sh
# Fetch the Windows builds of mpv and ffmpeg that the project sites link to,
# and pack them for a wallkiln.exe that carries them inside (build.sh --bundle).
# Downloads are kept in ~/.cache/wallkiln-winbundle; delete it to fetch newer ones.
set -e
here="$(cd "$(dirname "$0")/.." && pwd)"
cache="$HOME/.cache/wallkiln-winbundle"
out="$here/target/win/bundle"
mkdir -p "$cache/download" "$out"
cd "$cache/download"

if [ ! -f ffmpeg-url.txt ]; then
  # The newest release lacks this file while a new build is put up each day; the one tagged "latest" has it.
  gh api repos/FFmpeg-Builds/FFmpeg-Builds/releases/tags/latest --jq '.assets[] | select(.name=="ffmpeg-master-latest-win64-gpl.zip" or .name=="checksums.sha256") | .browser_download_url' > ffmpeg-url.tmp
  # Both files, or nothing is kept: an empty list would stay in the cache.
  if [ "$(wc -l < ffmpeg-url.tmp)" -ne 2 ]; then
    rm -f ffmpeg-url.tmp
    echo "FFmpeg-Builds: no ffmpeg-master-latest-win64-gpl.zip in the latest release, try again in a few minutes" >&2
    exit 1
  fi
  mv ffmpeg-url.tmp ffmpeg-url.txt
fi
if [ ! -f mpv-url.txt ]; then
  gh api repos/shinchiro/mpv-winbuild-cmake/releases/latest --jq '.assets[] | select(.name|test("^mpv-x86_64-[0-9].*\\.7z$")) | .browser_download_url' > mpv-url.txt
fi
for url in $(cat ffmpeg-url.txt mpv-url.txt); do
  [ -f "$(basename "$url")" ] || curl -sSL --fail -O "$url"
done
grep ' ffmpeg-master-latest-win64-gpl.zip$' checksums.sha256 | sha256sum -c - >/dev/null
mpv_archive="$(basename "$(cat mpv-url.txt)")"

# Unpacked in their own folder, away from any script.
rm -rf "$cache/x" && mkdir -p "$cache/x"
unzip -q -j -o ffmpeg-master-latest-win64-gpl.zip '*/bin/ffmpeg.exe' -d "$cache/x"
7z e -y -o"$cache/x" "$mpv_archive" mpv.exe >/dev/null
gzip -9 -c "$cache/x/ffmpeg.exe" > "$out/ffmpeg.exe.gz"
gzip -9 -c "$cache/x/mpv.exe" > "$out/mpv.exe.gz"

{
  sed '/^@SOURCES@$/,$d' "$here/windows/THIRD-PARTY.txt"
  echo "mpv:    $(cat mpv-url.txt)"
  echo "        sha256 $(sha256sum "$mpv_archive" | cut -d' ' -f1)"
  echo "FFmpeg: $(grep 'win64-gpl.zip$' ffmpeg-url.txt)"
  echo "        sha256 $(grep ' ffmpeg-master-latest-win64-gpl.zip$' checksums.sha256 | cut -d' ' -f1), fetched $(date -u -r ffmpeg-master-latest-win64-gpl.zip +%Y-%m-%d)"
} > "$out/THIRD-PARTY.txt"
ls -la "$out"
