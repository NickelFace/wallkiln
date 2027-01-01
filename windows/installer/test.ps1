# SPDX-FileCopyrightText: WallKiln Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Installs the Setup of build.ps1 as people meet it: on a computer without FFmpeg and mpv, over an older
# copy, with both on PATH, and without a working server. For a throwaway Windows, as it removes WallKiln.
# -App is the folder with wallkiln.exe and WebView2Loader.dll.
param(
    [Parameter(Mandatory)][string]$App,
    [Parameter(Mandatory)][string]$Version
)
$ErrorActionPreference = "Stop"
if (-not $env:CI) { throw "This removes the WallKiln of this computer: only for CI" }

$installed = "$env:LOCALAPPDATA\Programs\WallKiln"
$work = Join-Path ([IO.Path]::GetTempPath()) "wallkiln-setup-test"
New-Item -ItemType Directory "$work\www\bad", "$work\path", "$work\other" -Force | Out-Null
$python = (Get-Command python).Source
# Nothing of the runner's own on PATH.
$env:PATH = "$env:SystemRoot\System32;$env:SystemRoot"
$plain = $env:PATH

$tools = @{}
Select-String -Path "$PSScriptRoot\tools.iss" -Pattern '^#define (\w+) "(.*)"' | ForEach-Object {
    $tools[$_.Matches[0].Groups[1].Value] = $_.Matches[0].Groups[2].Value
}

function Build($name, $define) {
    & "$PSScriptRoot\build.ps1" -WallKiln "$App\wallkiln.exe" -License "$PSScriptRoot\..\..\LICENSE" `
        -WebView2Loader "$App\WebView2Loader.dll" -Version $Version -Out "$work\$name" -Define $define | Out-Null
    "$work\$name\WallKiln-Setup-$Version.exe"
}

# Runs Setup and gives its log. $fails: it must give up.
function Install($case, $setup, [switch]$fails) {
    Write-Host "== $case"
    $log = "$work\setup.log"
    Remove-Item $log -ErrorAction Ignore
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $p = Start-Process $setup "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG=`"$log`"" -Wait -PassThru
    $text = Get-Content $log -Raw
    Select-String -Path $log -Pattern 'Tool (ffmpeg|mpv):.*' | ForEach-Object { Write-Host "   $($_.Matches[0].Value)" }
    Write-Host "   code $($p.ExitCode), $([int]$clock.Elapsed.TotalSeconds) s"
    if ([bool]$p.ExitCode -ne [bool]$fails) { Write-Host $text; throw "$case`: Setup ended with code $($p.ExitCode)" }
    if (-not $fails) {
        $p = Start-Process "$installed\wallkiln.exe" doctor -Wait -PassThru
        if ($p.ExitCode) { throw "$case`: wallkiln doctor found something missing" }
    }
    $text
}

function Expect($text, $pattern, $times) {
    $n = [regex]::Matches($text, $pattern).Count
    if ($n -ne $times) { Write-Host $text; throw "expected $times times, found $n`: $pattern" }
}

function Uninstall {
    Start-Process "$installed\unins000.exe" "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART" -Wait
    foreach ($try in 1..20) { if (-not (Test-Path $installed)) { return }; Start-Sleep -Milliseconds 500 }
    throw "left after uninstalling: $(Get-ChildItem $installed -Name)"
}

# The Setup of the release.
$real = (Get-Item "$PSScriptRoot\output\WallKiln-Setup-$Version.exe").FullName
Write-Host "Setup has $([math]::Round((Get-Item $real).Length / 1e6, 1)) MB"
if ((Get-Item $real).Length -gt 20e6) { throw "Setup is too large: something was packed that it should download" }

$log = Install "nothing there: both are downloaded" $real
Expect $log 'Tool \w+: downloaded from' 2
$log = Install "update: the copies stay, nothing is downloaded" $real
Expect $log 'Tool \w+: downloaded from' 0
Copy-Item "$installed\ffmpeg.exe", "$installed\mpv.exe" "$work\path"

# Setups that ask a server here, and ones with no server at all.
foreach ($tool in "Ffmpeg", "Mpv") {
    $file = $tools["${tool}File"]
    Invoke-WebRequest $tools["${tool}Else"] -OutFile "$work\www\$file" -MaximumRetryCount 5 -RetryIntervalSec 10
    Set-Content "$work\www\bad\$file" "not the archive"
}
$here = "http://127.0.0.1:8099"
$server = Start-Process $python "-m http.server 8099 --bind 127.0.0.1 --directory `"$work\www`"" -PassThru -WindowStyle Hidden
try {
    $own = Build own "ToolsUrl=$here/", "FfmpegElse=$here/none", "MpvElse=$here/none"
    $damaged = Build damaged "ToolsUrl=$here/bad/", "FfmpegElse=$here/$($tools.FfmpegFile)", "MpvElse=$here/$($tools.MpvFile)"
    $offline = Build offline "ToolsUrl=http://127.0.0.1:9/", "FfmpegElse=http://127.0.0.1:9/f", "MpvElse=http://127.0.0.1:9/m"

    $before = (Get-Item "$installed\unins000.dat").LastWriteTime
    Remove-Item "$installed\mpv.exe"
    Install "update without a server, mpv is gone: gives up and changes nothing" $offline -fails | Out-Null
    if ((Get-Item "$installed\unins000.dat").LastWriteTime -ne $before) { throw "the install was changed" }

    Set-Content "$installed\tools.ini" "[level]`r`nffmpeg=0`r`nmpv=1"
    $log = Install "a lower level of ffmpeg and no mpv: both from our server" $own
    Expect $log "Tool \w+: downloaded from $here/" 2
    if ((Get-Content "$installed\tools.ini" -Raw) -notmatch "ffmpeg=$($tools.FfmpegLevel)") { throw "the level was not written" }
    Uninstall

    Install "nothing there and no server: gives up" $offline -fails | Out-Null
    if (Test-Path "$installed\wallkiln.exe") { throw "installed without FFmpeg and mpv" }

    $env:PATH = "$plain;$work\path"
    $log = Install "both on PATH: nothing is downloaded" $offline
    Expect $log 'Tool \w+: using .*\\path\\' 2
    if (Test-Path "$installed\mpv.exe") { throw "mpv was copied" }
    Uninstall

    # Some program that is called ffmpeg, and damaged files on our server.
    Copy-Item "$env:SystemRoot\System32\whoami.exe" "$work\other\ffmpeg.exe"
    $env:PATH = "$plain;$work\other"
    $log = Install "a useless ffmpeg on PATH, damaged files on our server: both from the builders" $damaged
    Expect $log "Tool \w+: $here/bad/" 2
    Expect $log "Tool \w+: downloaded from $here/(ffmpeg|mpv)-" 2
    Uninstall
} finally {
    $env:PATH = $plain
    Stop-Process $server -ErrorAction Ignore
}
Write-Host "All fine"
