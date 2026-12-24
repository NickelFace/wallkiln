; SPDX-FileCopyrightText: WallKiln Contributors
; SPDX-License-Identifier: GPL-3.0-or-later
;
; WallKiln installer for Inno Setup 6. Run build.ps1: it fills StageDir and passes the version.

#if !Defined(AppVersion) || !Defined(StageDir)
  #error Run build.ps1
#endif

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

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: ignoreversion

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
; The Update button of WallKiln runs Setup silently and wants it to start again.
Filename: "{app}\wallkiln.exe"; Parameters: "gui"; Flags: nowait skipifnotsilent; Check: IsUpdate

[Code]
function IsUpdate: Boolean;
begin
  Result := ExpandConstant('{param:update|0}') = '1';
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
