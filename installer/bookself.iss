; Bookself - per-user Windows installer.
;
; Built by scripts/build-installer.ps1, which passes two defines:
;   /DAppVersion=0.2.1
;   /DExePath=C:\Dev\bookself\target\release\bookself.exe
;
; Nothing here touches the books: they live in %APPDATA%\Bookself, are created by the
; app on first run, and are deliberately left alone by the uninstaller.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

#ifndef ExePath
  #define ExePath "..\target\release\bookself.exe"
#endif

#define AppName "Bookself"
#define AppPublisher "Bookself contributors"
#define AppUrl "https://github.com/GarvitRakhechaa/bookself"

[Setup]
; A fixed AppId is what makes an upgrade an upgrade instead of a second copy.
AppId={{6C1B4E7A-2F5D-4C63-9F1B-9E2D3A7C51D8}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppUrl}
AppSupportURL={#AppUrl}/issues
AppUpdatesURL={#AppUrl}/releases
VersionInfoVersion={#AppVersion}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
; Install for the current user only: no UAC prompt, no admin rights needed.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
LicenseFile=..\LICENSE
OutputDir=..\dist
; One name, every release (m106): the downloads page and the updater both point at
; `Bookself-setup.exe`, and which version it is, the release says -- not the file name.
OutputBaseFilename={#AppName}-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupLogging=yes
CloseApplications=yes
RestartApplications=no
UninstallDisplayName={#AppName} {#AppVersion}
UninstallDisplayIcon={app}\bookself.exe
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
#if FileExists("..\assets\bookself.ico")
SetupIconFile=..\assets\bookself.ico
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"

[Files]
Source: "{#ExePath}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\CHANGELOG.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\*.md"; DestDir: "{app}\docs"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\bookself.exe"
Name: "{group}\Getting started"; Filename: "{app}\docs\getting-started.md"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\bookself.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\bookself.exe"; Description: "Start {#AppName}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Intentionally empty for user data. Inno removes only the files it installed, so
; %APPDATA%\Bookself (books, backups, exports, crash logs) survives an uninstall.
