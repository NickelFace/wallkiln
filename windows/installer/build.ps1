# SPDX-FileCopyrightText: WallKiln Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Packs wallkiln.exe and WebView2Loader.dll into output\WallKiln-Setup-<version>.exe. Setup downloads
# mpv and ffmpeg (tools.iss) on a computer that has none.
# A wallkiln.exe built with a GNU toolchain loads the WebView2 loader as a DLL (from the webview2-com-sys crate).
# Needs Inno Setup 6.5 or newer. -Define replaces addresses of tools.iss, for test.ps1.
param(
    [Parameter(Mandatory)][string]$WallKiln,
    [Parameter(Mandatory)][string]$License,
    [Parameter(Mandatory)][string]$WebView2Loader,
    [Parameter(Mandatory)][string]$Version,
    [string]$Icon,
    [string]$Out = "$PSScriptRoot\output",
    [string[]]$Define = @()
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
Copy-Item $WebView2Loader "$stage\WebView2Loader.dll"
$tools = @{}
Select-String -Path "$PSScriptRoot\tools.iss" -Pattern '^#define (\w+) "(.*)"' | ForEach-Object {
    $tools[$_.Matches[0].Groups[1].Value] = $_.Matches[0].Groups[2].Value
}
$sources = ("Ffmpeg", "Mpv" | ForEach-Object {
    "$($tools["${_}Else"])`r`n  also $($tools.ToolsUrl)$($tools["${_}File"])`r`n  sha256 $($tools["${_}Sum"])"
}) -join "`r`n"
$notice = (Get-Content "$PSScriptRoot\THIRD-PARTY.txt" -Raw).Replace("@SOURCES@", $sources)
Set-Content "$stage\THIRD-PARTY.txt" $notice -Encoding ascii

$options = @("/Qp", "/DAppVersion=$Version", "/DStageDir=$stage", "/O$Out")
if ($Icon) { $options += "/DIconFile=$((Resolve-Path $Icon).Path)" }
$options += $Define | ForEach-Object { "/D$_" }
& $iscc @options "$PSScriptRoot\wallkiln.iss"
if ($LASTEXITCODE) { throw "ISCC failed with code $LASTEXITCODE" }
# All of it is in Setup now; left here, it would look like a portable WallKiln.
Remove-Item $stage -Recurse -Force
Get-Item "$Out\WallKiln-Setup-$Version.exe" | Select-Object FullName, Length
