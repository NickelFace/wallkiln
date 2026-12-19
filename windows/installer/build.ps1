# SPDX-FileCopyrightText: WallKiln Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Packs wallkiln.exe, WebView2Loader.dll, mpv.exe and ffmpeg.exe into output\WallKiln-Setup-<version>.exe.
# A wallkiln.exe built with a GNU toolchain loads the WebView2 loader as a DLL (from the webview2-com-sys crate).
# Needs Inno Setup 6. -Sources is the text that says where mpv and ffmpeg came from.
param(
    [Parameter(Mandatory)][string]$WallKiln,
    [Parameter(Mandatory)][string]$License,
    [Parameter(Mandatory)][string]$Mpv,
    [Parameter(Mandatory)][string]$Ffmpeg,
    [Parameter(Mandatory)][string]$WebView2Loader,
    [Parameter(Mandatory)][string]$Version,
    [string]$Sources = "not recorded (local build)",
    [string]$Icon
)
$ErrorActionPreference = "Stop"

$iscc = @(
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 not found" }

$stage = Join-Path $PSScriptRoot "stage"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory $stage | Out-Null
Copy-Item $WallKiln "$stage\wallkiln.exe"
Copy-Item $License "$stage\LICENSE"
Copy-Item $Mpv "$stage\mpv.exe"
Copy-Item $Ffmpeg "$stage\ffmpeg.exe"
Copy-Item $WebView2Loader "$stage\WebView2Loader.dll"
$notice = (Get-Content "$PSScriptRoot\THIRD-PARTY.txt" -Raw).Replace("@SOURCES@", $Sources)
Set-Content "$stage\THIRD-PARTY.txt" $notice -Encoding ascii

$options = @("/Qp", "/DAppVersion=$Version", "/DStageDir=$stage")
if ($Icon) { $options += "/DIconFile=$((Resolve-Path $Icon).Path)" }
& $iscc @options "$PSScriptRoot\wallkiln.iss"
if ($LASTEXITCODE) { throw "ISCC failed with code $LASTEXITCODE" }
# All of it is in Setup now; left here, it would look like a portable WallKiln.
Remove-Item $stage -Recurse -Force
Get-Item "$PSScriptRoot\output\WallKiln-Setup-$Version.exe" | Select-Object FullName, Length
