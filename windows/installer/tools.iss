; SPDX-FileCopyrightText: WallKiln Contributors
; SPDX-License-Identifier: GPL-3.0-or-later
;
; The FFmpeg and mpv that Setup downloads when a computer has none. Read by wallkiln.iss, build.ps1,
; test.ps1 and site/build.py, so keep one plain #define on a line.
;
; The archives are those of the builders, unchanged. Setup asks ToolsUrl first, then the builder (...Else).
; To move to another build: change File, Sum, Bytes, Else and Exe, and put the archive under ToolsUrl BEFORE
; the release. Leave the former archives there: the Setups of older versions ask for them.
; A computer that has a working copy keeps it. Raise Level as well to have Setup replace the copies it
; installed with a lower one (copies from before this file count as 1).

#ifndef ToolsUrl
#define ToolsUrl "https://wallkiln.maks.top/v1/tools/"
#endif

#define FfmpegVersion "9.1"
#define FfmpegFile "ffmpeg-9.1-essentials_build.7z"
#define FfmpegSum "835b9a733445ba7a56a37a26cf7bde84e2f3ce7da2a8ec984276bb2abb1b922c"
#define FfmpegBytes "36671021"
#define FfmpegExe "ffmpeg-9.1-essentials_build\bin\ffmpeg.exe"
#define FfmpegLevel "1"
#ifndef FfmpegElse
#define FfmpegElse "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.7z"
#endif

#define MpvVersion "2026-12-10"
#define MpvFile "mpv-x86_64-20261210-git-afd386480c.7z"
#define MpvSum "f91b579ecbbf620c7dcd4de100e5a79589fb5ea224e9d2e95c78c792d5eea63a"
#define MpvBytes "34578079"
#define MpvExe "mpv.exe"
#define MpvLevel "1"
#ifndef MpvElse
#define MpvElse "https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/20261210/mpv-x86_64-20261210-git-afd386480c.7z"
#endif
