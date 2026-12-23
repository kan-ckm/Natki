; Inno Setup 6 script for Natki (Windows x64)
; Build from CI or locally:
;   ISCC.exe /DMyAppVersion=2.0.0 /DMySourceExe=C:\path\to\Natki.exe /DMyOutputDir=C:\path\to\dist scripts\natki-setup.iss
;
; Per-user install into %LOCALAPPDATA%\Programs\Natki so:
;   - no admin/UAC prompt is required
;   - the in-app updater (core/src/updater.rs) can replace Natki.exe in place
;   - Start Menu shortcut is always created so Windows Search finds Natki
;   - previous Mochy Desktop installs (including custom install dirs) are detected and
;     optionally uninstalled while keeping %APPDATA%\Mochy and downloaded music intact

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
; Fixed GUID unique to Natki so it never collides with Mochy Desktop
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
; Avoid "windows-x64" in the filename so core/src/updater.rs keeps picking the .zip asset
OutputBaseFilename=Natki-{#MyAppVersion}-win64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ChangesEnvironment=no
CloseApplications=yes
CloseApplicationsFilter=Natki.exe,Mochy.exe
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "removelegacy"; Description: "Uninstall previous Mochy Desktop (keeps your library, playlists, and downloaded songs)"; GroupDescription: "Migration:"; Check: IsLegacyMochyInstalled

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
Filename: "{app}\Natki.exe"; Parameters: "--migrate-legacy"; Flags: runhidden waituntilterminated
Filename: "{app}\Natki.exe"; Description: "{cm:LaunchProgram,Natki}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Clean up a leftover backup binary from the in-app updater without touching user data in %APPDATA%\Natki
Type: files; Name: "{app}\Natki.old.exe"

[Code]
const
  LEGACY_UNINSTALL_KEY = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{A7C9E2F4-6B31-4D8A-9E15-2F7C4B8D1A30}_is1';
  LEGACY_APP_PATHS_KEY = 'Software\Microsoft\Windows\CurrentVersion\App Paths\Mochy.exe';

function TryReadUninstaller(RootKey: Integer; const SubKey, ValueName: String; AppendExe: Boolean): String;
var
  Raw: String;
  Candidate: String;
begin
  Result := '';
  if RegQueryStringValue(RootKey, SubKey, ValueName, Raw) then
  begin
    Candidate := Trim(RemoveQuotes(Raw));
    if AppendExe and (Candidate <> '') then
      Candidate := AddBackslash(Candidate) + 'unins000.exe';
    if (Candidate <> '') and FileExists(Candidate) then
      Result := Candidate;
  end;
end;

{ Finds the previous Mochy Desktop uninstaller even when installed in a custom directory. }
function FindLegacyUninstaller(): String;
var
  DefaultExe: String;
begin
  Result := TryReadUninstaller(HKCU, LEGACY_UNINSTALL_KEY, 'UninstallString', False);
  if Result <> '' then Exit;

  Result := TryReadUninstaller(HKLM, LEGACY_UNINSTALL_KEY, 'UninstallString', False);
  if Result <> '' then Exit;

  Result := TryReadUninstaller(HKCU, LEGACY_APP_PATHS_KEY, 'Path', True);
  if Result <> '' then Exit;

  Result := TryReadUninstaller(HKLM, LEGACY_APP_PATHS_KEY, 'Path', True);
  if Result <> '' then Exit;

  DefaultExe := ExpandConstant('{localappdata}\Programs\Mochy\unins000.exe');
  if FileExists(DefaultExe) then
    Result := DefaultExe;
end;

function IsLegacyMochyInstalled(): Boolean;
begin
  Result := FindLegacyUninstaller() <> '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Uninstaller: String;
  LegacyExe: String;
  ResultCode: Integer;
  Tries: Integer;
begin
  if CurStep <> ssInstall then
    Exit;

  if not (WizardSilent() or WizardIsTaskSelected('removelegacy')) then
    Exit;

  Uninstaller := FindLegacyUninstaller();
  if Uninstaller = '' then
    Exit;

  LegacyExe := AddBackslash(ExtractFileDir(Uninstaller)) + 'Mochy.exe';
  Log('Found legacy Mochy Desktop uninstaller: ' + Uninstaller);

  { Uninstalling Mochy never deletes %APPDATA%\Mochy or Music\Mochy\Downloads;
    Natki migrates user data non-destructively on first launch. }
  if Exec(Uninstaller, '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
  begin
    Log('Legacy Mochy uninstall exited with code ' + IntToStr(ResultCode));
    Tries := 0;
    while FileExists(LegacyExe) and (Tries < 16) do
    begin
      Sleep(250);
      Tries := Tries + 1;
    end;
  end
  else
    Log('Could not launch legacy Mochy uninstaller: ' + IntToStr(ResultCode));
end;
