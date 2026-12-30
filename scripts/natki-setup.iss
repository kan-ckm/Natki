; Inno Setup 6 script for Natki (Windows x64)
; Build from CI or locally:
;   ISCC.exe /DMyAppVersion=2.0.0 /DMySourceExe=C:\path\to\Natki.exe /DMyOutputDir=C:\path\to\dist scripts\natki-setup.iss
;
; Per-user install into %LOCALAPPDATA%\Programs\Natki so:
;   - no admin/UAC prompt is required
;   - the in-app updater (core/src/updater.rs) can replace Natki.exe in place
;   - Start Menu shortcut is always created so Windows Search finds Natki

#ifndef MyAppVersion
  #define MyAppVersion "0.1.0-dev"
#endif

#ifndef MySourceExe
  #define MySourceExe "..\dist\Natki.exe"
#endif

#ifndef MyOutputDir
  #define MyOutputDir "..\dist"
#endif

[Setup]
; Fixed GUID so newer installers upgrade the existing install in place
AppId={{6D4B8A2E-9F1C-4E7B-B305-8A2D4F9C7E11}
AppName=Natki
AppVerName=Natki {#MyAppVersion}
AppVersion={#MyAppVersion}
AppPublisher=Natki
AppPublisherURL=https://github.com/kan-ckm/Natki
AppSupportURL=https://github.com/kan-ckm/Natki/issues
AppUpdatesURL=https://github.com/kan-ckm/Natki/releases
DefaultDirName={localappdata}\Programs\Natki
DisableProgramGroupPage=yes
AllowNoIcons=no
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile=..\LICENSE
SetupIconFile=..\native\assets\app-icons\icon.ico
UninstallDisplayIcon={app}\Natki.ico
UninstallDisplayName=Natki
OutputDir={#MyOutputDir}
; Keep "windows-x64" out of the filename, 2.10.0 and older pick their .zip by it
OutputBaseFilename=Natki-{#MyAppVersion}-win64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ChangesEnvironment=no
CloseApplications=yes
CloseApplicationsFilter=Natki.exe
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#MySourceExe}"; DestDir: "{app}"; DestName: "Natki.exe"; Flags: ignoreversion
Source: "..\native\assets\app-icons\icon.ico"; DestDir: "{app}"; DestName: "Natki.ico"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Natki"; Filename: "{app}\Natki.exe"; IconFilename: "{app}\Natki.ico"; Comment: "Natki Music"
Name: "{autodesktop}\Natki"; Filename: "{app}\Natki.exe"; IconFilename: "{app}\Natki.ico"; Tasks: desktopicon; Comment: "Natki Music"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\Natki.exe"; ValueType: string; ValueName: ""; ValueData: "{app}\Natki.exe"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\Natki.exe"; ValueType: string; ValueName: "Path"; ValueData: "{app}"; Flags: uninsdeletekey

[Run]
Filename: "{app}\Natki.exe"; Description: "{cm:LaunchProgram,Natki}"; Flags: nowait postinstall skipifsilent
; the in-app updater runs this silently after Natki has closed, so nothing else would open it again
Filename: "{app}\Natki.exe"; Parameters: "--wait-instance"; Flags: nowait; Check: StartedByUpdater

[UninstallDelete]
; Clean up a leftover backup binary from the in-app updater without touching user data in %APPDATA%\Natki
Type: files; Name: "{app}\Natki.old.exe"

[Code]
// core/src/updater.rs passes /RESTARTAPPLICATIONS, and nobody else installs silently with it
function StartedByUpdater: Boolean;
var
  I: Integer;
begin
  Result := False;
  if WizardSilent then
    for I := 1 to ParamCount do
      if CompareText(ParamStr(I), '/RESTARTAPPLICATIONS') = 0 then
        Result := True;
end;
