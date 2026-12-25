; The per-user installer. package.ps1 compiles it with Inno Setup from the files it also zips:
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

[Code]
var
  RemoveData: Boolean;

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
  Round, I, Left: Integer;
  Now: Boolean;
begin
  Result := False;
  Folder := Lowercase(ExpandConstant('{app}\'));
  try
    Wmi := CreateOleObject('WbemScripting.SWbemLocator');
    Wmi := Wmi.ConnectServer('.', 'root\cimv2');
    for Round := 0 to 60 do
    begin
      Found := Wmi.ExecQuery('SELECT * FROM Win32_Process');
      Left := 0;
      for I := 0 to Found.Count - 1 do
      begin
        Process := Found.ItemIndex(I);
        Path := Process.Name;
        if (Round = 0) and (Pos('highdive', Lowercase(Path)) > 0) then
        begin
          if VarIsNull(Process.ExecutablePath) then
            Log('seen: ' + Path + ', no path')
          else
          begin
            Path := Process.ExecutablePath;
            Log('seen: ' + Path + ' in ' + Folder);
          end;
        end;
        if VarIsNull(Process.ExecutablePath) then
          continue;
        Path := Process.ExecutablePath;
        if Pos(Folder, Lowercase(Path)) <> 1 then
          continue;
        Left := Left + 1;
        Line := '';
        if not VarIsNull(Process.CommandLine) then
          Line := Process.CommandLine;
        if Round = 0 then
          Now := Pos(' --background', Line) > 0
        else
          Now := (Round >= 40) or (Pos(' release-guard', Line) = 0);
        if Now then
          Process.Terminate();
      end;
      if Left = 0 then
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
      'downloads and saved API keys?' + #13#10#13#10 + 'Choose No to keep them.',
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
    DelTree(ExpandConstant('{localappdata}\moonshine_voice'), True, True, True);
  end;
end;
