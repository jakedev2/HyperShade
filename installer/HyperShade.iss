#define MyAppName "HyperShade"
; build.ps1 passes the version from Cargo.toml
#ifndef MyAppVersion
  #define MyAppVersion "1.0.0"
#endif
#define MyAppPublisher "HyperShade"
#define MyAppExeName "HyperShade.exe"

[Setup]
AppId={{5B7C3E52-0F1A-4C6B-9D1E-7A2E4B8C91D3}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
; The only exe the user sees lives here (per-user, no admin prompt).
DefaultDirName={localappdata}\Programs\HyperShade
DisableProgramGroupPage=yes
DefaultGroupName={#MyAppName}
UninstallDisplayIcon={app}\{#MyAppExeName}
OutputDir=..\dist
OutputBaseFilename=HyperShade-Setup-{#MyAppVersion}
ArchitecturesInstallIn64BitMode=x64compatible
ArchitecturesAllowed=x64compatible
PrivilegesRequired=lowest
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
LicenseFile=..\DISCLAIMER.txt
SetupIconFile=app.ico
WizardImageFile=wizard.bmp
WizardSmallImageFile=wizard-small.bmp
; Auto-update: the app runs this installer with /VERYSILENT; close HyperShade if it is still open.
CloseApplications=force
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Files]
; The one exe the user runs:
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
; Everything else goes to AppData. Each folder in Backends is an option in the launcher:
; LunarShade is not bundled: HyperShade downloads its latest release from GitHub.
Source: "..\Backends\*"; DestDir: "{localappdata}\HyperShade\Backends"; Excludes: "LunarShade*"; Flags: ignoreversion recursesubdirs skipifsourcedoesntexist

; Optional: the ReShade shader library. Skipped if the zip is not in the project's assets folder.
Source: "..\assets\ReShadeLibrary.zip"; DestDir: "{localappdata}\HyperShade"; Flags: ignoreversion skipifsourcedoesntexist

Source: "..\DISCLAIMER.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\HyperShade"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\HyperShade"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\HyperShade\Original"
Type: filesandordirs; Name: "{localappdata}\HyperShade\Library"
Type: files; Name: "{localappdata}\HyperShade\ReShadeLibrary.zip"

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Launch HyperShade"; Flags: postinstall nowait skipifsilent
; After an in-app update (/AUTOUPDATE=1), start HyperShade again.
Filename: "{app}\{#MyAppExeName}"; Flags: nowait; Check: IsAutoUpdate

[Code]
function IsAutoUpdate: Boolean;
begin
  Result := ExpandConstant('{param:AUTOUPDATE|0}') = '1';
end;
