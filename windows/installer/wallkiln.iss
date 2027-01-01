; SPDX-FileCopyrightText: WallKiln Contributors
; SPDX-License-Identifier: GPL-3.0-or-later
;
; WallKiln installer for Inno Setup 6. Run build.ps1: it fills StageDir and passes the version.

#if !Defined(AppVersion) || !Defined(StageDir)
  #error Run build.ps1
#endif
#if Ver < EncodeVer(6,5,0)
  #error Needs Inno Setup 6.5 or newer, which unpacks .7z
#endif
#include "tools.iss"

[Setup]
; Never change AppId: a newer Setup finds the old install by it and updates it in place.
AppId={{5A0D4C0B-2B7E-4C0E-8C37-9E0B6C1F2D58}
AppName=WallKiln
AppVersion={#AppVersion}
AppVerName=WallKiln {#AppVersion}
AppPublisher=WallKiln Contributors
AppPublisherURL=https://github.com/NickelFace/wallkiln
; For the current user only, so there is no administrator prompt.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\WallKiln
DisableProgramGroupPage=yes
DisableWelcomePage=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
LicenseFile={#StageDir}\LICENSE
UninstallDisplayIcon={app}\wallkiln.exe
OutputDir=output
; FFmpeg and mpv come as .7z.
ArchiveExtraction=enhanced/nopassword
OutputBaseFilename=WallKiln-Setup-{#AppVersion}
#ifdef IconFile
SetupIconFile={#IconFile}
#endif
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; StopWallKiln below closes the program instead.
CloseApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

[CustomMessages]
en.ToolsMemo=Downloaded from the internet, as this computer lacks it:
ru.ToolsMemo=Будет скачано из интернета, на компьютере этого нет:
en.ToolFfmpeg=FFmpeg, renders scenes to video
ru.ToolFfmpeg=FFmpeg, превращает сцены в видео
en.ToolMpv=mpv, plays the wallpapers
ru.ToolMpv=mpv, проигрывает обои
en.ToolsDownload=Downloading what WallKiln needs
ru.ToolsDownload=Загрузка нужных программ
en.ToolsDownloadAbout=FFmpeg and mpv are downloaded once. Later versions of WallKiln use the same copies.
ru.ToolsDownloadAbout=FFmpeg и mpv скачиваются один раз. Следующие версии WallKiln возьмут те же копии.
en.ToolsUnpack=Unpacking what WallKiln needs
ru.ToolsUnpack=Распаковка нужных программ
en.ToolsFailed=%1 could not be downloaded, and WallKiln does not work without it. Check the internet connection and try again.%n%nYou can also install it yourself and start Setup again: https://wallkiln.maks.top/#tools
ru.ToolsFailed=Не удалось скачать %1, а без него WallKiln не работает. Проверьте подключение к интернету и повторите.%n%nМожно установить его самостоятельно и снова запустить установку: https://wallkiln.maks.top/#tools

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: ignoreversion
Source: "{tmp}\ffmpeg\{#FfmpegExe}"; DestDir: "{app}"; Flags: external ignoreversion; ExternalSize: 110590976; Check: Fetched('ffmpeg')
Source: "{tmp}\mpv\{#MpvExe}"; DestDir: "{app}"; Flags: external ignoreversion; ExternalSize: 123271680; Check: Fetched('mpv')

[INI]
; Which copies these are, for the Level in tools.iss.
Filename: "{app}\tools.ini"; Section: "level"; Key: "ffmpeg"; String: "{#FfmpegLevel}"; Check: Fetched('ffmpeg')
Filename: "{app}\tools.ini"; Section: "level"; Key: "mpv"; String: "{#MpvLevel}"; Check: Fetched('mpv')

[UninstallDelete]
Type: files; Name: "{app}\tools.ini"

[Icons]
; The same name and place as the shortcut WallKiln makes itself, so there is only one.
Name: "{userprograms}\WallKiln"; Filename: "{app}\wallkiln.exe"; Parameters: "gui"
Name: "{userdesktop}\WallKiln"; Filename: "{app}\wallkiln.exe"; Parameters: "gui"; Tasks: desktopicon

[Registry]
; WallKiln writes this value when "Start at login" is on. Setup only removes it on uninstall.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "WallKiln"; ValueType: none; Flags: dontcreatekey uninsdeletevalue
; WallKiln writes this for its notifications of a newer version. Setup only removes it on uninstall.
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\WallKiln.WallKiln"; ValueType: none; Flags: dontcreatekey uninsdeletekey

[Run]
Filename: "{app}\wallkiln.exe"; Parameters: "gui"; Description: "{cm:LaunchProgram,WallKiln}"; Flags: nowait postinstall skipifsilent
; WallKiln runs Setup silently to update itself and wants it to start again:
; /update=1 the window (the user asked), /update=tray only the tray (at login).
Filename: "{app}\wallkiln.exe"; Parameters: "gui"; Flags: nowait skipifnotsilent; Check: UpdateStarts('1')
Filename: "{app}\wallkiln.exe"; Parameters: "tray"; Flags: nowait skipifnotsilent; Check: UpdateStarts('tray')

[Code]
function UpdateStarts(What: String): Boolean;
begin
  Result := ExpandConstant('{param:update|0}') = What;
end;

// Closes only the WallKiln of this install folder. Its mpv ends with it (job object).
procedure StopWallKiln;
var
  Code: Integer;
  Exe: String;
begin
  Exe := ExpandConstant('{app}\wallkiln.exe');
  StringChangeEx(Exe, '''', '''''', True);
  Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
    '-NoProfile -NonInteractive -Command "Get-Process wallkiln -ErrorAction SilentlyContinue | ' +
    'Where-Object { $_.Path -eq ''' + Exe + ''' } | Stop-Process -Force; Start-Sleep -Milliseconds 500"',
    '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

// ── FFmpeg and mpv: used if they are there, downloaded if not ──

type
  TTool = record
    Name, Title, File, Sum, Other: String;
    Level, MB: Integer;
    Needed, Got: Boolean;
  end;

var
  Tools: array of TTool;
  Looked: Boolean;
  DownloadPage: TDownloadWizardPage;
  UnpackPage: TExtractionWizardPage;

procedure InitializeWizard;
begin
  SetArrayLength(Tools, 2);
  Tools[0].Name := 'ffmpeg';
  Tools[0].Title := 'FFmpeg';
  Tools[0].File := '{#FfmpegFile}';
  Tools[0].Sum := '{#FfmpegSum}';
  Tools[0].Other := '{#FfmpegElse}';
  Tools[0].Level := {#FfmpegLevel};
  Tools[0].MB := {#FfmpegBytes} div 1000000;
  Tools[1].Name := 'mpv';
  Tools[1].Title := 'mpv';
  Tools[1].File := '{#MpvFile}';
  Tools[1].Sum := '{#MpvSum}';
  Tools[1].Other := '{#MpvElse}';
  Tools[1].Level := {#MpvLevel};
  Tools[1].MB := {#MpvBytes} div 1000000;
  DownloadPage := CreateDownloadPage(CustomMessage('ToolsDownload'), CustomMessage('ToolsDownloadAbout'), nil);
  UnpackPage := CreateExtractionPage(CustomMessage('ToolsUnpack'), '', nil);
end;

function Fetched(Name: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 0 to GetArrayLength(Tools) - 1 do
    if Tools[I].Name = Name then
      Result := Tools[I].Got;
end;

// Starts, and can do what WallKiln asks of it: not every FFmpeg has the libx264 encoder.
function Works(Name, Exe: String): Boolean;
var
  Code, I: Integer;
  Params: String;
  Output: TExecOutput;
begin
  Result := False;
  if Name = 'ffmpeg' then
    Params := '-hide_banner -encoders'
  else
    Params := '--no-config --version';
  try
    if not ExecAndCaptureOutput(Exe, Params, ExpandConstant('{tmp}'), SW_HIDE, ewWaitUntilTerminated, Code, Output) then
      Exit;
  except
    Log(Exe + ': ' + GetExceptionMessage);
    Exit;
  end;
  if Code <> 0 then
    Exit;
  Result := Name <> 'ffmpeg';
  for I := 0 to GetArrayLength(Output.StdOut) - 1 do
    if Pos(' libx264 ', Output.StdOut[I]) > 0 then
      Result := True;
end;

// Full folders of PATH only. FileSearch would also take a file beside Setup, in Downloads.
function OnPath(Name: String): String;
var
  Rest, Folder: String;
  At: Integer;
begin
  Result := '';
  Rest := GetEnv('PATH') + ';';
  while Rest <> '' do begin
    At := Pos(';', Rest);
    Folder := RemoveQuotes(Trim(Copy(Rest, 1, At - 1)));
    Delete(Rest, 1, At);
    if ((Copy(Folder, 2, 2) = ':\') or (Copy(Folder, 1, 2) = '\\')) and FileExists(AddBackslash(Folder) + Name + '.exe') then begin
      Result := AddBackslash(Folder) + Name + '.exe';
      Exit;
    end;
  end;
end;

// The copy WallKiln would start: the one beside it, else the first on PATH.
function Missing(Tool: TTool): Boolean;
var
  Exe: String;
  Beside: Boolean;
begin
  Exe := ExpandConstant('{app}\') + Tool.Name + '.exe';
  Beside := FileExists(Exe);
  if not Beside then
    Exe := OnPath(Tool.Name);
  Result := Exe = '';
  if not Result then
    Result := not Works(Tool.Name, Exe);
  if Beside and not Result then
    Result := GetIniInt('level', Tool.Name, 1, 0, 0, ExpandConstant('{app}\tools.ini')) < Tool.Level;
  if Result then
    Log('Tool ' + Tool.Name + ': to download')
  else
    Log('Tool ' + Tool.Name + ': using ' + Exe);
end;

procedure LookForTools;
var
  I: Integer;
begin
  for I := 0 to GetArrayLength(Tools) - 1 do begin
    Tools[I].Needed := Missing(Tools[I]);
    Tools[I].Got := False;
  end;
  Looked := True;
end;

function UpdateReadyMemo(Space, NewLine, MemoUserInfoInfo, MemoDirInfo, MemoTypeInfo, MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: String): String;
var
  I: Integer;
  List: String;
begin
  LookForTools;
  Result := MemoDirInfo;
  if MemoTasksInfo <> '' then
    Result := Result + NewLine + NewLine + MemoTasksInfo;
  for I := 0 to GetArrayLength(Tools) - 1 do
    if Tools[I].Needed then
      List := List + NewLine + Space + CustomMessage('Tool' + Tools[I].Name) + ' (' + IntToStr(Tools[I].MB) + ' MB)';
  if List <> '' then
    Result := Result + NewLine + NewLine + CustomMessage('ToolsMemo') + List;
end;

// From one address. The checksum is the same for both, so either may be asked.
function Download(Tool: TTool; Url: String): Boolean;
begin
  Result := False;
  DownloadPage.Clear;
  DownloadPage.Add(Url, Tool.File, Tool.Sum);
  try
    DownloadPage.Download;
    Log('Tool ' + Tool.Name + ': downloaded from ' + Url);
    Result := True;
  except
    Log('Tool ' + Tool.Name + ': ' + Url + ': ' + GetExceptionMessage);
  end;
end;

function Unpack(Tool: TTool): Boolean;
begin
  Result := False;
  UnpackPage.Clear;
  UnpackPage.Add(ExpandConstant('{tmp}\') + Tool.File, ExpandConstant('{tmp}\') + Tool.Name, True);
  UnpackPage.Show;
  try
    try
      UnpackPage.Extract;
      Result := True;
    except
      Log('Tool ' + Tool.Name + ': ' + GetExceptionMessage);
    end;
  finally
    UnpackPage.Hide;
  end;
end;

function Fetch(Tool: TTool): Boolean;
begin
  DownloadPage.Show;
  try
    Result := Download(Tool, '{#ToolsUrl}' + Tool.File);
    if not Result and not DownloadPage.AbortedByUser then
      Result := Download(Tool, Tool.Other);
  finally
    DownloadPage.Hide;
  end;
  if Result then
    Result := Unpack(Tool);
end;

// Before anything is changed: if a download fails, the version that is installed stays and keeps running.
function NextButtonClick(CurPageID: Integer): Boolean;
var
  I: Integer;
begin
  Result := True;
  if CurPageID <> wpReady then
    Exit;
  // The memo has looked already, in a silent Setup too.
  if not Looked then
    LookForTools;
  for I := 0 to GetArrayLength(Tools) - 1 do
    while Result and Tools[I].Needed and not Tools[I].Got do begin
      Tools[I].Got := Fetch(Tools[I]);
      if not Tools[I].Got then begin
        // Cancel in the download goes back to the page before, without a question.
        if DownloadPage.AbortedByUser then
          Result := False
        else
          Result := SuppressibleMsgBox(FmtMessage(CustomMessage('ToolsFailed'), [Tools[I].Title]), mbError, MB_RETRYCANCEL, IDCANCEL) = IDRETRY;
      end;
    end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopWallKiln;
  Result := '';
end;

function InitializeUninstall: Boolean;
begin
  StopWallKiln;
  Result := True;
end;
