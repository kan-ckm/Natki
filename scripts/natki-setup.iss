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
const
  // Microsoft's own id for the WebView2 runtime and its small installer that always gets the newest one
  WebView2Id = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
  WebView2Url = 'https://go.microsoft.com/fwlink/p/?LinkId=2124703';

function WebView2In(RootKey: Integer; Key: String): Boolean;
var
  Version: String;
begin
  Result := RegQueryStringValue(RootKey, Key + WebView2Id, 'pv', Version) and (Version <> '') and (Version <> '0.0.0.0');
end;

function HasWebView2: Boolean;
begin
  Result := WebView2In(HKLM32, 'SOFTWARE\Microsoft\EdgeUpdate\Clients\') or WebView2In(HKCU, 'Software\Microsoft\EdgeUpdate\Clients\');
end;

// signing in and answering YouTube's checks run in WebView2. Windows 11 has it, some Windows 10 computers don't.
// Natki still plays without it, so a failed download never stops the installation
procedure InstallWebView2;
var
  Code: Integer;
  Wait: TExecWait;
begin
  // an update from inside the app runs silently with Natki closed, so it never waits on Microsoft's servers
  Wait := ewWaitUntilTerminated;
  if WizardSilent then
    Wait := ewNoWait;
  WizardForm.StatusLabel.Caption := 'Getting Microsoft Edge WebView2, used for signing in...';
  WizardForm.FilenameLabel.Caption := '';
  try
    DownloadTemporaryFile(WebView2Url, 'MicrosoftEdgeWebview2Setup.exe', '', nil);
    if not Exec(ExpandConstant('{tmp}\MicrosoftEdgeWebview2Setup.exe'), '/silent /install', '', SW_HIDE, Wait, Code) then
      Log('WebView2 setup could not start: ' + SysErrorMessage(Code))
    else
      Log(Format('WebView2 setup ran, code %d', [Code]));
  except
    Log('WebView2 was not installed: ' + GetExceptionMessage);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and not HasWebView2 then
    InstallWebView2;
end;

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
