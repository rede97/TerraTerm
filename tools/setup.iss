#define LauncherHash GetSHA256OfFile(Payload + "\luncher.exe")

[Setup]
AppId=TerraTerm
AppName=TerraTerm
AppVersion={#Version}
VersionInfoVersion={#Version}
AppPublisher=TerraTerm
AppPublisherURL=https://github.com/rede97/TerraTerm
AppUpdatesURL=https://github.com/rede97/TerraTerm/releases
DefaultDirName={localappdata}\Programs\TerraTerm
PrivilegesRequired=lowest
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.17763
DisableProgramGroupPage=yes
SetupIconFile=..\assets\terraterm.ico
UninstallDisplayIcon={app}\terraterm.exe
OutputBaseFilename=terraterm-setup-x64
SetupMutex=TerraTerm.Setup
ChangesEnvironment=yes
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
; Detaching is not enough to make a host safe to replace.
CloseApplications=no
CloseApplicationsFilterExcludes=*.exe
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked
Name: "addpath"; Description: "Add TerraTerm and ReConsole to my user PATH for SSH (does not enable sharing)"; Flags: unchecked

[Files]
Source: "{#Payload}\terraterm.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\reconsole.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\luncher.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\OpenConsole.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\LICENSE*"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\NOTICE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\OFL.txt"; DestDir: "{app}"; Flags: ignoreversion

[Registry]
Root: HKCU; Subkey: "Software\TerraTerm\Installer"; ValueName: "PathOwnership"; ValueType: dword; ValueData: "0"; Flags: createvalueifdoesntexist uninsdeletevalue uninsdeletekeyifempty

[InstallDelete]
Type: files; Name: "{app}\terraterm-serial.exe"

[Icons]
Name: "{userprograms}\TerraTerm"; Filename: "{app}\terraterm.exe"; WorkingDir: "{%USERPROFILE}"; AppUserModelID: "ReConsole.TerraTerm"
Name: "{userdesktop}\TerraTerm"; Filename: "{app}\terraterm.exe"; WorkingDir: "{%USERPROFILE}"; AppUserModelID: "ReConsole.TerraTerm"; Tasks: desktopicon

[Run]
Filename: "{app}\terraterm.exe"; WorkingDir: "{%USERPROFILE}"; Description: "{cm:LaunchProgram,TerraTerm}"; Flags: nowait postinstall skipifsilent

[Code]
const
  InstallerKey = 'Software\TerraTerm\Installer';
  Owners = 'Software\ReConsole\Startup';
  PathAppended = 1;
  PathCreated = 2;
  RegString = 1;
  RegExpandString = 2;
  UnexpandedString = $10000006; { RRF_NOEXPAND with REG_SZ and REG_EXPAND_SZ }
  NotFound = 2;
  PathError = 'Could not safely update your user PATH. Check the user environment settings.';

var
  PathFailed: Boolean;

function RegGetValueType(Key: Integer; Subkey, Name: String; Flags: Cardinal;
  var ValueType: Cardinal; Data, Size: Integer): Integer;
  external 'RegGetValueW@advapi32.dll stdcall';

{ Adapted from ReConsole setup. Never persist the process's merged/expanded PATH. }
procedure UpdatePath(Add: Boolean);
var
  Ownership, ValueType: Cardinal;
  Path, Dir: String;
  Parts: TArrayOfString;
  Status, I, Offset: Integer;
  Written, Removed: Boolean;
begin
  if not RegQueryDWordValue(HKCU, InstallerKey, 'PathOwnership', Ownership) then
    RaiseException(PathError);
  if not Add and (Ownership = 0) then exit;

  Status := RegGetValueType(HKCU, 'Environment', 'Path', UnexpandedString, ValueType, 0, 0);
  if Status = NotFound then begin
    Path := '';
    ValueType := RegExpandString;
  end else if (Status <> 0) or not RegQueryStringValue(HKCU, 'Environment', 'Path', Path) then
    RaiseException(PathError);

  Dir := ExpandConstant('{app}');
  Parts := StringSplitEx(Path, [';'], '"', stAll);
  if Add then begin
    for I := 0 to GetArrayLength(Parts) - 1 do
      if SameText(RemoveBackslashUnlessRoot(RemoveQuotes(Trim(Parts[I]))), Dir) then exit;
    if Status = NotFound then Ownership := PathCreated else Ownership := PathAppended;
    if Path <> '' then Path := Path + ';';
    Path := Path + Dir;
  end else begin
    { Remove only our literal entry, without reformatting other user edits. }
    Removed := False;
    Offset := Length(Path) + 1;
    for I := GetArrayLength(Parts) - 1 downto 0 do begin
      Offset := Offset - Length(Parts[I]);
      if Parts[I] = Dir then begin
        if Offset = 1 then Delete(Path, 1, Length(Dir) + 1)
        else Delete(Path, Offset - 1, Length(Dir) + 1);
        Removed := True;
        break;
      end;
      Offset := Offset - 1;
    end;
    if not Removed then begin
      if not RegWriteDWordValue(HKCU, InstallerKey, 'PathOwnership', 0) then
        RaiseException(PathError);
      exit;
    end;
  end;

  if not Add and (Path = '') and (Ownership = PathCreated) then
    Written := RegDeleteValue(HKCU, 'Environment', 'Path')
  else if ValueType = RegString then
    Written := RegWriteStringValue(HKCU, 'Environment', 'Path', Path)
  else
    Written := RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Path);
  if not Add then Ownership := 0;
  if not Written or not RegWriteDWordValue(HKCU, InstallerKey, 'PathOwnership', Ownership) then
    RaiseException(PathError);
end;

function Idle(const Name: String): Boolean;
var
  Path: String;
  Image: TFileStream;
begin
  Path := ExpandConstant('{app}\') + Name;
  Result := True;
  if not FileExists(Path) then exit;
  try
    Image := TFileStream.Create(Path, fmOpenWrite or fmShareExclusive);
    Image.Free;
  except
    Result := False;
  end;
end;

function BusyMessage: String;
begin
  Result := '';
  if not (Idle('terraterm.exe') and Idle('terraterm-serial.exe') and Idle('OpenConsole.exe') and Idle('reconsole.exe') and Idle('luncher.exe')) then
    Result := 'Finish all sessions, including detached ones, close TerraTerm and stop any ReConsole clients and managers using this folder before continuing.';
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Entry: TFindRec;
  Dir, Previous: String;
begin
  Result := BusyMessage;
  if Result <> '' then exit;
  Dir := ExpandConstant('{app}');
  if WizardIsTaskSelected('addpath') and ((Pos(';', Dir) <> 0) or (Pos('%', Dir) <> 0)) then begin
    Result := 'Select a folder without semicolons or percent signs to add it to PATH.';
    exit;
  end;
  Previous := ExpandConstant('{reg:HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\TerraTerm_is1,InstallLocation|}');
  if Previous <> '' then begin
    if not SameText(Dir, RemoveBackslashUnlessRoot(Previous)) then
      Result := 'Upgrade TerraTerm in its installed folder or uninstall it first.';
    exit;
  end;
  if not DirExists(Dir) then exit;
  if FindFirst(ExpandConstant('{app}\*'), Entry) then begin
    try
      repeat
        if (Entry.Name <> '.') and (Entry.Name <> '..') then begin
          Result := 'Select an empty folder to install TerraTerm.';
          exit;
        end;
      until not FindNext(Entry);
    finally
      FindClose(Entry);
    end;
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep <> ssPostInstall then exit;
  try
    UpdatePath(WizardIsTaskSelected('addpath'));
  except
    PathFailed := True;
    SuppressibleMsgBox(GetExceptionMessage, mbError, MB_OK, IDOK);
  end;
end;

function GetCustomSetupExitCode: Integer;
begin
  if PathFailed then Result := 10 else Result := 0;
end;

{ Remove only registrations pointing at this installation. The launcher checks
  the complete command and owns both the logon entry and SSH policy. }
procedure RemoveServiceStartup;
var
  Names: TArrayOfString;
  I, J, Code: Integer;
  Image, Instance, Command, Args: String;
begin
  if not RegKeyExists(HKCU, Owners) then exit;
  if not RegGetValueNames(HKCU, Owners, Names) then
    RaiseException('Could not read ReConsole startup registrations.');
  Image := ExpandConstant('{app}\luncher.exe');
  for I := 0 to GetArrayLength(Names) - 1 do begin
    if Names[I] = 'ReConsole' then Instance := 'default'
    else if Pos('ReConsole-', Names[I]) = 1 then Instance := Copy(Names[I], 11, Length(Names[I]))
    else continue;
    if (Length(Instance) < 1) or (Length(Instance) > 64) then continue;
    if not RegQueryStringValue(HKCU, Owners, Names[I], Command) then continue;
    Args := '--service ' + Instance + ' ';
    if not SameText(Command, '"' + Image + '" ' + Args + 'logon') then continue;
    for J := 1 to Length(Instance) do
      if Pos(Instance[J], 'abcdefghijklmnopqrstuvwxyz0123456789-_') = 0 then
        RaiseException('Invalid ReConsole instance name.');
    if not SameText(GetSHA256OfFile(Image), '{#LauncherHash}') then
      RaiseException('The installed ReConsole launcher has changed.');
    if not Exec(Image, Args + 'ssh-disable', ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
      RaiseException('Cannot disable SSH startup for ' + Instance + '.');
    if not Exec(Image, Args + 'uninstall', ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
      RaiseException('Cannot remove the ReConsole startup entry for ' + Instance + '.');
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Reason: String;
begin
  if CurUninstallStep <> usUninstall then exit;
  try
    Reason := BusyMessage;
    if Reason <> '' then RaiseException(Reason);
    RemoveServiceStartup;
    UpdatePath(False);
  except
    SuppressibleMsgBox(GetExceptionMessage, mbError, MB_OK, IDOK);
    Abort;
  end;
end;
