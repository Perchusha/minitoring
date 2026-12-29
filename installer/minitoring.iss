; Build with installer\build.ps1
#ifndef Version
  #define Version "0.0.0"
#endif
#define PawnUrl "https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe"
#define PawnSha "1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032"

[Setup]
AppId={{433C6118-151B-4176-BF0A-99E8D2B8FED9}
AppName=Minitoring
AppComments=FPS and hardware monitoring for games
AppVersion={#Version}
AppPublisherURL=https://github.com/Perchusha/minitoring
VersionInfoVersion={#Version}
DefaultDirName={autopf}\Minitoring
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
; an update without a window skips the driver, which must not count as the person's own choice later
UsePreviousTasks=no
; the program runs with administrator rights, so its folder must be one that only administrators can change
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
WizardStyle=modern
SetupIconFile=..\assets\minitoring.ico
UninstallDisplayIcon={app}\minitoring.exe
OutputDir=..\dist
OutputBaseFilename=Minitoring-{#Version}-Windows-Setup
Compression=lzma2/max
SolidCompression=yes
CloseApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "pawnio"; Description: "Install the PawnIO driver from its official page (needed for the CPU temperature)"; Check: not HasPawnIO

[Files]
Source: "..\target\release\minitoring.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\minitoring-settings.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}\licenses"; DestName: "Minitoring-MIT.txt"; Flags: ignoreversion
Source: "..\assets\fonts\OFL.txt"; DestDir: "{app}\licenses"; DestName: "NotoSans-OFL.txt"; Flags: ignoreversion
Source: "..\assets\pawnio\COPYING"; DestDir: "{app}\licenses"; DestName: "PawnIO.Modules-LGPL-2.1.txt"; Flags: ignoreversion
Source: "..\assets\THIRD-PARTY.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Minitoring"; Filename: "{app}\minitoring.exe"

[Run]
Filename: "{app}\minitoring.exe"; Parameters: "--install-task"; Flags: runhidden waituntilterminated; StatusMsg: "Setting up startup…"
Filename: "{app}\minitoring.exe"; Description: "Start Minitoring"; Flags: postinstall nowait

[UninstallRun]
Filename: "{app}\minitoring.exe"; Parameters: "--quit"; Flags: runhidden waituntilterminated; RunOnceId: "quit"
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM minitoring-settings.exe"; Flags: runhidden waituntilterminated; RunOnceId: "settings"
Filename: "{app}\minitoring.exe"; Parameters: "--remove-task"; Flags: runhidden waituntilterminated; RunOnceId: "task"

; what an update by the program itself leaves behind
[UninstallDelete]
Type: files; Name: "{app}\minitoring-update.exe"
Type: files; Name: "{app}\update.log"

[Code]
var
  Download: TDownloadWizardPage;
  Closed, Finished: Boolean;

function HasPawnIO: Boolean;
begin
  Result := RegKeyExists(HKLM64, 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO');
end;

procedure InitializeWizard;
begin
  Download := CreateDownloadPage('Sensor driver', 'Downloading PawnIO from its official page', nil);
end;

procedure InstallPawnIO;
var
  Code: Integer;
  Ok: Boolean;
begin
  Ok := False;
  Download.Clear;
  Download.Add('{#PawnUrl}', 'PawnIO_setup.exe', '{#PawnSha}');
  Download.Show;
  try
    try
      Download.Download;
      Ok := Exec(ExpandConstant('{tmp}\PawnIO_setup.exe'), '-install -silent', '', SW_HIDE, ewWaitUntilTerminated, Code) and ((Code = 0) or (Code = 3010));
      Log(Format('PawnIO setup exit code %d', [Code]));
    except
      Log(GetExceptionMessage);
    end;
  finally
    Download.Hide;
  end;
  if not Ok then
    SuppressibleMsgBox('The PawnIO driver could not be installed. Minitoring will work, but without the CPU temperature.'#13#10#13#10'To try again, run this installer once more.', mbInformation, MB_OK, IDOK);
end;

{ Until 0.2.0 the program was called Minimon. Its own uninstaller closes it and removes its start-up
  task; the settings stay, and Minitoring picks them up. }
procedure RemoveMinimon;
var
  Key, Command: String;
  Code, I: Integer;
begin
  Key := 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{6E0B4C1B-9C0F-4E57-9B57-2B9C1E6F7A31}_is1';
  if not RegQueryStringValue(HKLM64, Key, 'UninstallString', Command) then
    Exit;
  Exec(RemoveQuotes(Command), '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Log(Format('Minimon uninstaller exit code %d', [Code]));
  { it carries on in a copy of itself, so wait for its entry to go }
  for I := 1 to 100 do
    if RegKeyExists(HKLM64, Key) then
      Sleep(200)
    else
      Break;
end;

{ An update: the running copy has to let go of its files first. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  if FileExists(ExpandConstant('{app}\minitoring.exe')) then
  begin
    Closed := True;
    Exec(ExpandConstant('{app}\minitoring.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM minitoring-settings.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  end;
  RemoveMinimon;
  if WizardIsTaskSelected('pawnio') then
    InstallPawnIO;
  Result := '';
end;

procedure CurStepChanged(Step: TSetupStep);
begin
  if Step = ssPostInstall then
    Finished := True;
end;

{ An update without a window that didn't work out: bring back the overlay that it closed. }
procedure DeinitializeSetup;
var
  Code: Integer;
begin
  if Closed and not Finished and WizardSilent then
    Exec(ExpandConstant('{app}\minitoring.exe'), '', '', SW_SHOWNORMAL, ewNoWait, Code);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if (Step = usPostUninstall) and DirExists(ExpandConstant('{userappdata}\Minitoring')) then
    if SuppressibleMsgBox('Delete the Minitoring settings too?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(ExpandConstant('{userappdata}\Minitoring'), True, True, True);
end;
