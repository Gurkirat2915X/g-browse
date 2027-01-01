; Inno Setup script for building a standalone per-user Windows installer (`g-browse-0.2.0-setup-x64.exe`).
; Build on Windows with Inno Setup (`iscc installer\g-browse.iss`) after:
;   cd ui && bun run build
;   cd .. && cargo build --release

#define MyAppName "G-browse"
#ifndef MyAppVersion
#define MyAppVersion "0.2.0"
#endif
#define MyAppPublisher "Gurkirat2915X"
#define MyAppExeName "g-browse.exe"
#define MyAppURL "https://github.com/Gurkirat2915X/g-browse"

[Setup]
AppId={{4E9B8C2D-7A1F-4B6E-9C3A-2D8F5A1B6E90}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={localappdata}\Programs\G-browse
DefaultGroupName={#MyAppName}
PrivilegesRequired=lowest
OutputDir=..\target\installer
OutputBaseFilename=g-browse-{#MyAppVersion}-setup-x64
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{group}\G-browse"; Filename: "{app}\{#MyAppExeName}"
Name: "{group}\G-browse Incognito"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--incognito"
Name: "{autodesktop}\G-browse"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Launch G-browse"; Flags: postinstall nowait skipifsilent
