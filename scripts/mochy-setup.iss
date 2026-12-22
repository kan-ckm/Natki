; Inno Setup 6 script for Mochy Desktop (Windows x64)
; Build from CI or locally:
;   ISCC.exe /DMyAppVersion=1.2.1 /DMySourceExe=C:\path\to\Mochy.exe /DMyOutputDir=C:\path\to\dist scripts\mochy-setup.iss
;
; Per-user install into %LOCALAPPDATA%\Programs\Mochy so:
;   - no admin/UAC prompt is required
;   - the in-app updater (core/src/updater.rs) can replace Mochy.exe in place
;   - Start Menu shortcut is always created so Windows Search finds Mochy

#ifndef MyAppVersion
  #define MyAppVersion "0.1.0-dev"
#endif

#ifndef MySourceExe
  #define MySourceExe "..\dist\Mochy.exe"
#endif

#ifndef MyOutputDir
  #define MyOutputDir "..\dist"
#endif

[Setup]
; Fixed GUID so newer installers upgrade the existing install in place
AppId={{A7C9E2F4-6B31-4D8A-9E15-2F7C4B8D1A30}
AppName=Mochy
AppVerName=Mochy {#MyAppVersion}
AppVersion={#MyAppVersion}
AppPublisher=Mochy
AppPublisherURL=https://github.com/kan-ckm/Mochy-Desktop
AppSupportURL=https://github.com/kan-ckm/Mochy-Desktop/issues
AppUpdatesURL=https://github.com/kan-ckm/Mochy-Desktop/releases
DefaultDirName={localappdata}\Programs\Mochy
DisableProgramGroupPage=yes
AllowNoIcons=no
PrivilegesRequired=lowest
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
LicenseFile=..\LICENSE
SetupIconFile=..\native\assets\app-icons\icon.ico
UninstallDisplayIcon={app}\Mochy.exe
UninstallDisplayName=Mochy
OutputDir={#MyOutputDir}
; Avoid "windows-x64" in the filename so core/src/updater.rs keeps picking the .zip asset
OutputBaseFilename=Mochy-{#MyAppVersion}-win64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ChangesEnvironment=no
CloseApplications=yes
CloseApplicationsFilter=Mochy.exe
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#MySourceExe}"; DestDir: "{app}"; DestName: "Mochy.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Mochy"; Filename: "{app}\Mochy.exe"; Comment: "Mochy Music"
Name: "{autodesktop}\Mochy"; Filename: "{app}\Mochy.exe"; Tasks: desktopicon; Comment: "Mochy Music"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\Mochy.exe"; ValueType: string; ValueName: ""; ValueData: "{app}\Mochy.exe"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\Mochy.exe"; ValueType: string; ValueName: "Path"; ValueData: "{app}"; Flags: uninsdeletekey

[Run]
Filename: "{app}\Mochy.exe"; Description: "{cm:LaunchProgram,Mochy}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Clean up a leftover backup binary from the in-app updater without touching user data in %APPDATA%\Mochy
Type: files; Name: "{app}\Mochy.old.exe"
