; Build with installer\build.ps1
#ifndef Version
  #define Version "0.0.0"
#endif
#define PawnUrl "https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe"
#define PawnSha "1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032"

[Setup]
AppId={{6E0B4C1B-9C0F-4E57-9B57-2B9C1E6F7A31}
AppName=Minimon
AppVersion={#Version}
AppPublisherURL=https://github.com/Perchusha/minimon
VersionInfoVersion={#Version}
DefaultDirName={autopf}\Minimon
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
; the program runs with administrator rights, so its folder must be one that only administrators can change
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
WizardStyle=modern
SetupIconFile=..\assets\minimon.ico
UninstallDisplayIcon={app}\minimon.exe
OutputDir=..\dist
OutputBaseFilename=Minimon-Setup-{#Version}
Compression=lzma2/max
SolidCompression=yes
CloseApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "pawnio"; Description: "Install the PawnIO driver from its official page (needed for the CPU temperature)"; Check: not HasPawnIO

[Files]
Source: "..\target\release\minimon.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\minimon-settings.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}\licenses"; DestName: "Minimon-MIT.txt"; Flags: ignoreversion
Source: "..\assets\fonts\OFL.txt"; DestDir: "{app}\licenses"; DestName: "NotoSans-OFL.txt"; Flags: ignoreversion
Source: "..\assets\pawnio\COPYING"; DestDir: "{app}\licenses"; DestName: "PawnIO.Modules-LGPL-2.1.txt"; Flags: ignoreversion
Source: "..\assets\THIRD-PARTY.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Minimon"; Filename: "{app}\minimon.exe"

[Run]
Filename: "{app}\minimon.exe"; Parameters: "--install-task"; Flags: runhidden waituntilterminated; StatusMsg: "Setting up startup…"
Filename: "{app}\minimon.exe"; Description: "Start Minimon"; Flags: postinstall nowait

[UninstallRun]
Filename: "{app}\minimon.exe"; Parameters: "--quit"; Flags: runhidden waituntilterminated; RunOnceId: "quit"
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM minimon-settings.exe"; Flags: runhidden waituntilterminated; RunOnceId: "settings"
Filename: "{app}\minimon.exe"; Parameters: "--remove-task"; Flags: runhidden waituntilterminated; RunOnceId: "task"

[Code]
var
  Download: TDownloadWizardPage;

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
    SuppressibleMsgBox('The PawnIO driver could not be installed. Minimon will work, but without the CPU temperature.'#13#10#13#10'To try again, run this installer once more.', mbInformation, MB_OK, IDOK);
end;

{ An update: the running copy has to let go of its files first. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  if FileExists(ExpandConstant('{app}\minimon.exe')) then
  begin
    Exec(ExpandConstant('{app}\minimon.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM minimon-settings.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  end;
  if WizardIsTaskSelected('pawnio') then
    InstallPawnIO;
  Result := '';
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if (Step = usPostUninstall) and DirExists(ExpandConstant('{userappdata}\Minimon')) then
    if SuppressibleMsgBox('Delete the Minimon settings too?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(ExpandConstant('{userappdata}\Minimon'), True, True, True);
end;
