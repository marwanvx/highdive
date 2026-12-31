; The per-user installer. package.ps1 compiles it with Inno Setup:
; ISCC /DVersion=... /DNumbers=x.y.z /DStage=<folder> /O<folder> installer.iss

[Setup]
; Never change: Windows knows an installed Highdive by it, so upgrades and removal depend on it.
AppId={{B0C7B0F4-5D1E-4C55-9C1B-6B5B6E2F7A31}
AppName=Highdive
AppVersion={#Version}
AppPublisher=Highdive
VersionInfoVersion={#Numbers}
OutputBaseFilename=Highdive-{#Version}-windows-x64-setup
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Highdive
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
; [Code] ends Highdive itself: the daemon has no window for Windows to ask to close.
CloseApplications=no
UninstallDisplayName=Highdive
UninstallDisplayIcon={app}\Start Highdive.exe
SetupIconFile=..\..\crates\ui\highdive.ico
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes

[Tasks]
Name: startup; Description: "Start Highdive when I sign in to Windows"; Flags: unchecked

[InstallDelete]
; What an older version had and this one may not.
Type: files; Name: "{app}\*.dll"; Check: Installed
Type: filesandordirs; Name: "{app}\platforms"; Check: Installed
Type: filesandordirs; Name: "{app}\qml"; Check: Installed
Type: filesandordirs; Name: "{app}\licenses"; Check: Installed
; Made again below if still wanted.
Type: files; Name: "{userstartup}\Highdive.lnk"

[Files]
Source: "{#Stage}\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{userprograms}\Highdive"; Filename: "{app}\Start Highdive.exe"
Name: "{userstartup}\Highdive"; Filename: "{app}\Start Highdive.exe"; Tasks: startup

[Run]
Filename: "{app}\Start Highdive.exe"; Description: "Start Highdive"; Flags: postinstall nowait skipifsilent
; An update from inside Highdive ran this silently and wants it back.
Filename: "{app}\Start Highdive.exe"; Flags: nowait; Check: Relaunch

[Code]
var
  RemoveData: Boolean;

function Relaunch: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:relaunch|0}') = '1');
end;

function Installed: Boolean;
begin
  Result := FileExists(ExpandConstant('{app}\highdive.exe'));
end;

// Ends what runs from the installed folder, never another program of the same name; true when
// nothing of it is left. First the watcher, which would report the others' end as a crash. The
// helper that releases held keys is left to end by itself, which it does after the daemon.
function EndHighdive: Boolean;
var
  Wmi, Found, Process: Variant;
  Folder, Path, Line: String;
  Pass, I, Remaining: Integer;
  Ends: Boolean;
begin
  Result := False;
  Folder := ExpandConstant('{app}\');
  try
    Wmi := CreateOleObject('WbemScripting.SWbemLocator');
    Wmi := Wmi.ConnectServer('.', 'root\cimv2');
    for Pass := 0 to 60 do
    begin
      // By name first, to read the path of a few processes only; the path decides.
      Found := Wmi.ExecQuery('SELECT * FROM Win32_Process WHERE Name LIKE "%highdive%"');
      Remaining := 0;
      for I := 0 to Found.Count - 1 do
      begin
        Process := Found.ItemIndex(I);
        Path := '';
        if not VarIsNull(Process.ExecutablePath) then
          Path := Process.ExecutablePath;
        if CompareText(Copy(Path, 1, Length(Folder)), Folder) = 0 then
        begin
          Remaining := Remaining + 1;
          Line := '';
          if not VarIsNull(Process.CommandLine) then
            Line := Process.CommandLine;
          if Pass = 0 then
            Ends := Pos(' --background', Line) > 0
          else
            Ends := (Pass >= 40) or (Pos(' release-guard', Line) = 0);
          if Ends then
            try
              Log('Ending ' + Line);
              Process.Terminate();
            except
              // It ended by itself meanwhile, as the bar does when the daemon goes.
              Log(GetExceptionMessage);
            end;
        end;
      end;
      if Remaining = 0 then
      begin
        Result := True;
        exit;
      end;
      Sleep(250);
    end;
  except
    Log('Could not end Highdive: ' + GetExceptionMessage);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if Installed and not EndHighdive then
    Result := 'Highdive is still running. Quit it (Settings, Quit Highdive), then run this again.';
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Code: Integer;
begin
  if Step = usUninstall then
  begin
    // Kept unless asked for, and always kept when nobody is there to ask.
    RemoveData := not UninstallSilent and (MsgBox('Also remove your Highdive settings, memory, ' +
      'saved chats, downloads and saved API keys?' + #13#10#13#10 + 'Choose No to keep them.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES);
    EndHighdive;
    if RemoveData then
      if not Exec(ExpandConstant('{app}\highdive.exe'), 'forget-keys', '', SW_HIDE,
        ewWaitUntilTerminated, Code) or (Code <> 0) then
        MsgBox('The saved API keys could not be removed. Delete the entries starting with ' +
          '"highdive/" in Credential Manager.', mbError, MB_OK);
  end;
  if (Step = usPostUninstall) and RemoveData then
  begin
    DelTree(ExpandConstant('{userappdata}\highdive'), True, True, True);
    DelTree(ExpandConstant('{localappdata}\highdive'), True, True, True);
    // Speech models of versions up to 0.2.2.
    DelTree(ExpandConstant('{localappdata}\moonshine_voice'), True, True, True);
  end;
end;
