; Ariadne installer (Inno Setup 6). Build with tools/build-installer.ps1, which passes /DAppVersion and /DExeSource.
#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef ExeSource
  #define ExeSource "..\target\release\poe2-planner.exe"
#endif

[Setup]
AppId={{6F1B2C4E-3A7D-4E58-9B1A-A21D0C5E7F42}
AppName=Ariadne
AppVersion={#AppVersion}
AppVerName=Ariadne {#AppVersion}
AppPublisher=Ariadne contributors
DefaultDirName={localappdata}\Programs\Ariadne
DefaultGroupName=Ariadne
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
WizardStyle=modern
SetupIconFile=ariadne.ico
UninstallDisplayIcon={app}\Ariadne.exe
OutputDir=..\dist
OutputBaseFilename=Ariadne-Setup-{#AppVersion}
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
InfoBeforeFile=notice.txt

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Shortcuts:"
Name: "registermcp"; Description: "Let Claude Code control Ariadne (MCP server)"; GroupDescription: "Integration:"

[Files]
Source: "{#ExeSource}"; DestName: "Ariadne.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
Source: "README.txt"; DestDir: "{app}"; Flags: ignoreversion isreadme

[Icons]
Name: "{autoprograms}\Ariadne"; Filename: "{app}\Ariadne.exe"
Name: "{autodesktop}\Ariadne"; Filename: "{app}\Ariadne.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Ariadne.exe"; Description: "Launch Ariadne"; Flags: nowait postinstall skipifsilent

[Code]
const
  GggNotice = 'This product isn''t affiliated with or endorsed by Grinding Gear Games in any way.';

function FindClaude: String;
var
  Path: String;
begin
  Result := '';
  Path := FileSearch('claude.exe', GetEnv('PATH'));
  if Path = '' then Path := FileSearch('claude.cmd', GetEnv('PATH'));
  if Path = '' then Path := FileSearch('claude.exe', ExpandConstant('{%USERPROFILE}\.local\bin'));
  Result := Path;
end;

// Runs `claude <params>` hidden, via cmd so .cmd shims work; returns the exit code (-1 if it could not start).
function RunClaude(Params: String): Integer;
var
  Code: Integer;
begin
  if not Exec(ExpandConstant('{cmd}'), '/C ""' + FindClaude + '" ' + Params + '"', '', SW_HIDE, ewWaitUntilTerminated, Code) then
    Code := -1;
  Result := Code;
end;

procedure RemoveMcp;
begin
  if FindClaude <> '' then RunClaude('mcp remove ariadne --scope user');
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Cmd: String;
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('registermcp') then
  begin
    Cmd := 'claude mcp add --scope user ariadne -- "' + ExpandConstant('{app}\Ariadne.exe') + '" --mcp';
    if FindClaude = '' then
      SuppressibleMsgBox('Claude Code ("claude") was not found on PATH, so Ariadne was not registered.' + #13#10#13#10 +
             'Once Claude Code is installed, run this in a terminal:' + #13#10#13#10 + Cmd, mbInformation, MB_OK, IDOK)
    else
    begin
      RemoveMcp;  // ignore errors: a fresh install has nothing to remove
      if RunClaude('mcp add --scope user ariadne -- "' + ExpandConstant('{app}\Ariadne.exe') + '" --mcp') <> 0 then
        SuppressibleMsgBox('Registering with Claude Code failed. You can do it later by running:' + #13#10#13#10 + Cmd, mbInformation, MB_OK, IDOK);
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: String;
begin
  if CurUninstallStep = usUninstall then
    RemoveMcp
  else if CurUninstallStep = usPostUninstall then
  begin
    DataDir := ExpandConstant('{localappdata}\Ariadne');
    if DirExists(DataDir) and not UninstallSilent then
      // Only the tree cache lives here. The saved build and settings (session.json in
      // %APPDATA%\Ariadne) are never touched by the uninstaller, so a new version finds them.
      if SuppressibleMsgBox('Also delete Ariadne''s downloaded tree data (a cache)?' + #13#10#13#10 + DataDir + #13#10#13#10 +
                'Your saved build and settings are kept either way. Choose No to keep the tree data too (it is re-downloaded on demand).',
                mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
        DelTree(DataDir, True, True, True);
  end;
end;

procedure InitializeWizard;
begin
  WizardForm.FinishedLabel.Caption := WizardForm.FinishedLabel.Caption + #13#10#13#10 + GggNotice;
end;
