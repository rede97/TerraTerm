#define LauncherHash GetSHA256OfFile(Payload + "\luncher.exe")
#define ReviewHash GetSHA256OfFile(Payload + "\terraterm.exe")

[Setup]
AppId=TerraTerm
AppName=TerraTerm
AppVersion={#Version}
VersionInfoVersion={#StringChange(Version, "-beta.", ".")}
VersionInfoTextVersion={#Version}
VersionInfoProductTextVersion={#Version}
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
ChangesAssociations=yes
WizardStyle=modern
LanguageDetectionMethod=uilanguage
UsePreviousLanguage=yes
Compression=lzma2
SolidCompression=yes
; Detaching is not enough to make a host safe to replace.
CloseApplications=no
CloseApplicationsFilterExcludes=*.exe
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "chinesesimplified"; MessagesFile: "ChineseSimplified.isl"

[CustomMessages]
english.ExplorerTask=Add "Open TerraTerm here" to the File Explorer context menu
chinesesimplified.ExplorerTask=将“在此处打开 TerraTerm”添加到文件资源管理器右键菜单
english.ExplorerCaption=Open TerraTerm here
chinesesimplified.ExplorerCaption=在此处打开 TerraTerm
english.ExplorerError=Could not update the TerraTerm File Explorer menu.
chinesesimplified.ExplorerError=无法更新文件资源管理器中的 TerraTerm 右键菜单。
english.PathError=Could not safely update your user PATH. Check the user environment settings.
chinesesimplified.PathError=无法安全更新当前用户的 PATH。请检查用户环境变量。
english.PathInvalid=Choose an installation folder without semicolons or percent signs.
chinesesimplified.PathInvalid=请选择不含分号或百分号的安装目录。
english.WrongDir=Upgrade TerraTerm in its installed folder or uninstall it first.
chinesesimplified.WrongDir=请在原安装目录升级 TerraTerm。如需更换目录，请先卸载。
english.EmptyDir=Select an empty folder to install TerraTerm.
chinesesimplified.EmptyDir=请选择空目录安装 TerraTerm。
english.UpdateMismatch=This update no longer matches the installed TerraTerm.
chinesesimplified.UpdateMismatch=此更新与已安装的 TerraTerm 不再匹配。
english.Busy=Close TerraTerm and any clients using this installation. Finish local sessions, including detached ones, and stop the bundled ReConsole services before retrying.
chinesesimplified.Busy=请关闭 TerraTerm 和使用此安装目录的客户端，结束本地会话（包括已分离的会话），停止随附的 ReConsole 服务后重试。
english.ReviewFailed=Could not verify the installation or review running sessions. No automatic shutdown will be attempted.
chinesesimplified.ReviewFailed=无法核实安装目录或检查运行中的会话。不会自动结束会话。
english.StopFailed=The selection changed or a program could not be stopped safely. Some sessions may already have ended. Check the remaining programs before trying again.
chinesesimplified.StopFailed=会话状态已变更，或部分程序无法安全停止。部分会话可能已结束，请核对剩余程序后重试。
english.Cancelled=Installation cancelled. No files were replaced.
chinesesimplified.Cancelled=已取消安装，未替换文件。
english.StartupReadError=Could not read ReConsole startup registrations.
chinesesimplified.StartupReadError=无法读取 ReConsole 自启动项。
english.InvalidInstance=Invalid ReConsole service name.
chinesesimplified.InvalidInstance=ReConsole 服务名无效。
english.BadLauncher=The installed ReConsole launcher has changed.
chinesesimplified.BadLauncher=已安装的 ReConsole 启动器已更改。
english.StartupRemoveError=Cannot remove the ReConsole startup entry for %1.
chinesesimplified.StartupRemoveError=无法移除服务 %1 的 ReConsole 自启动项。

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked
; Inno restores both checked and unchecked tasks. Default a *new* task off
; on unattended upgrades from releases that never offered this choice.
Name: "explorer"; Description: "{cm:ExplorerTask}"; Check: not SilentUpgrade; Flags: checkablealone
Name: "explorer"; Description: "{cm:ExplorerTask}"; Check: SilentUpgrade; Flags: checkablealone unchecked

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
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\TerraTerm_is1';
  UpdateSwitch = '/TERRAUPDATE=';
  ExplorerEnglish = 'Open TerraTerm here';
  ExplorerChinese = '在此处打开 TerraTerm';
  Owners = 'Software\ReConsole\Startup';
  PathAppended = 1;
  PathCreated = 2;
  RegString = 1;
  RegExpandString = 2;
  UnexpandedString = $10000006; { RRF_NOEXPAND with REG_SZ and REG_EXPAND_SZ }
  NotFound = 2;

var
  IntegrationFailed: Boolean;
  UpdateFrom: String;

function RegGetValueType(Key: Integer; Subkey, Name: String; Flags: Cardinal;
  var ValueType: Cardinal; Data, Size: Integer): Integer;
  external 'RegGetValueW@advapi32.dll stdcall';

function ParseRelease(Value: String; var Core: Int64; var Rank: Integer): Boolean;
var
  Marker: Integer;
  Number: String;
begin
  Result := False;
  Marker := Pos('-beta.', Value);
  Rank := 65536;  { Stable sorts after all betas of the same version. }
  if Marker > 0 then begin
    Number := Copy(Value, Marker + Length('-beta.'), Length(Value));
    Rank := StrToIntDef(Number, 0);
    if (Rank < 1) or (Rank > 65535) or (IntToStr(Rank) <> Number) then exit;
    Value := Copy(Value, 1, Marker - 1);
  end;
  { Inno compares signed Int64. Keep the three numeric components in 48 bits. }
  Result := StrToVersion('0.' + Value, Core) and (VersionToStr(Core) = '0.' + Value);
end;

function InitializeSetup: Boolean;
var
  I: Integer;
  Arg: String;
  OldVersion, NewVersion: Int64;
  OldRank, NewRank: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do begin
    Arg := ParamStr(I);
    if not SameText(Copy(Arg, 1, Length(UpdateSwitch) - 1), '/TERRAUPDATE') then continue;
    if (UpdateFrom <> '') or not SameText(Copy(Arg, 1, Length(UpdateSwitch)), UpdateSwitch) then exit;
    UpdateFrom := Copy(Arg, Length(UpdateSwitch) + 1, Length(Arg));
    if not WizardSilent or not ParseRelease(UpdateFrom, OldVersion, OldRank) or
       not ParseRelease('{#Version}', NewVersion, NewRank) or
       ((OldRank = 65536) and (NewRank <> 65536)) or
       (OldVersion > NewVersion) or
       ((OldVersion = NewVersion) and (OldRank >= NewRank)) then exit;
  end;
  Result := True;
end;

function SilentUpgrade: Boolean;
begin
  Result := WizardSilent and RegKeyExists(HKCU, UninstallKey);
end;

procedure UpdateVerb(const Kind, Target: String; Add: Boolean);
var
  Key, Image, Command, Existing, Caption: String;
begin
  Key := 'Software\Classes\' + Kind + '\shell\TerraTerm';
  Image := '"' + ExpandConstant('{app}\terraterm.exe') + '"';
  { A drive root ends in a backslash. Keep it away from the closing quote. }
  Command := Image + ' --cwd "' + Target + '\."';
  if RegKeyExists(HKCU, Key) then begin
    { Do not take over or remove a verb that points somewhere else. }
    if not RegQueryStringValue(HKCU, Key + '\command', '', Existing) or
       not SameText(Existing, Command) then exit;
  end else if not Add then exit;

  if Add then begin
    Caption := CustomMessage('ExplorerCaption');
    if not RegWriteStringValue(HKCU, Key + '\command', '', Command) or
       not RegWriteStringValue(HKCU, Key, 'Icon', Image + ',0') or
       not RegWriteStringValue(HKCU, Key, '', Caption) then
      RaiseException(CustomMessage('ExplorerError'));
  end else begin
    if not RegDeleteValue(HKCU, Key + '\command', '') then RaiseException(CustomMessage('ExplorerError'));
    RegDeleteKeyIfEmpty(HKCU, Key + '\command');
    if RegQueryStringValue(HKCU, Key, 'Icon', Existing) and SameText(Existing, Image + ',0') then
      if not RegDeleteValue(HKCU, Key, 'Icon') then RaiseException(CustomMessage('ExplorerError'));
    if RegQueryStringValue(HKCU, Key, '', Existing) and
       ((Existing = ExplorerEnglish) or (Existing = ExplorerChinese)) then
      if not RegDeleteValue(HKCU, Key, '') then RaiseException(CustomMessage('ExplorerError'));
    RegDeleteKeyIfEmpty(HKCU, Key);
  end;
end;

procedure UpdateExplorer(Add: Boolean);
begin
  UpdateVerb('Directory', '%1', Add);
  UpdateVerb('Directory\Background', '%V', Add);
  UpdateVerb('Drive', '%1', Add);
end;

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
    RaiseException(CustomMessage('PathError'));
  if not Add and (Ownership = 0) then exit;

  Status := RegGetValueType(HKCU, 'Environment', 'Path', UnexpandedString, ValueType, 0, 0);
  if Status = NotFound then begin
    Path := '';
    ValueType := RegExpandString;
  end else if (Status <> 0) or not RegQueryStringValue(HKCU, 'Environment', 'Path', Path) then
    RaiseException(CustomMessage('PathError'));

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
        RaiseException(CustomMessage('PathError'));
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
    RaiseException(CustomMessage('PathError'));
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

function IdleInstallation: Boolean;
begin
  Result := Idle('terraterm.exe') and Idle('terraterm-serial.exe') and
    Idle('OpenConsole.exe') and Idle('reconsole.exe') and Idle('luncher.exe');
end;

{ The review process owns the confirmation and the verified process handles.
  Run this package's helper, never an arbitrary executable in a chosen folder. }
function EnsureIdle(Removing, Silent: Boolean; var Cancelled: Boolean): String;
var
  Reviewer, Mode, Dir: String;
  Code, I: Integer;
begin
  Cancelled := False;
  Result := '';
  if IdleInstallation then exit;
  Result := CustomMessage('Busy');
  if Silent or (UpdateFrom <> '') then exit;
  Dir := ExpandConstant('{app}');
  Result := CustomMessage('ReviewFailed');
  if Removing then begin
    Mode := 'uninstall';
    Reviewer := Dir + '\terraterm.exe';
  end else begin
    Mode := 'install';
    Reviewer := ExpandConstant('{tmp}\terraterm.exe');
    if not FileExists(Reviewer) then ExtractTemporaryFile('terraterm.exe');
  end;
  repeat
    if not SameText(GetSHA256OfFile(Reviewer), '{#ReviewHash}') then exit;
    if not Exec(Reviewer, '--setup-review ' + Mode + ' ' + ActiveLanguage + ' "' + Dir + '"',
        ExpandConstant('{sys}'), SW_SHOWNORMAL, ewWaitUntilTerminated, Code) then exit;
    case Code of
      0: begin
        { Allow closing bridge processes to release their images. Never assume
          that ending the reviewed sessions released every file. }
        for I := 1 to 8 do begin
          if IdleInstallation then begin
            Result := '';
            exit;
          end;
          Sleep(125);
        end;
      end;
      2: begin
        Cancelled := True;
        Result := CustomMessage('Cancelled');
        exit;
      end;
      3: begin
        Result := CustomMessage('StopFailed');
        exit;
      end;
    else
      exit;
    end;
  until False;
end;

function MatchesUpdate(const Dir: String): Boolean;
var
  Location, AppPath, Version, Tasks: String;
begin
  Result := RegQueryStringValue(HKCU, UninstallKey, 'DisplayVersion', Version) and
    (Version = UpdateFrom) and
    RegQueryStringValue(HKCU, UninstallKey, 'InstallLocation', Location) and
    SameText(Dir, RemoveBackslashUnlessRoot(Location)) and
    RegQueryStringValue(HKCU, UninstallKey, 'Inno Setup: App Path', AppPath) and
    SameText(Dir, AppPath) and FileExists(ExpandConstant('{app}\terraterm.exe')) and
    RegQueryStringValue(HKCU, UninstallKey, 'Inno Setup: Selected Tasks', Tasks) and
    (Tasks = WizardSelectedTasks(False));
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Entry: TFindRec;
  Dir, Previous: String;
  I: Integer;
  Cancelled: Boolean;
begin
  Dir := ExpandConstant('{app}');
  if UpdateFrom <> '' then begin
    Result := CustomMessage('UpdateMismatch');
    if not MatchesUpdate(Dir) then exit;
    { The GUI started us on its way out. Never shut down a running session. }
    for I := 1 to 60 do begin
      if Idle('terraterm.exe') then break;
      Sleep(250);
    end;
    if not MatchesUpdate(Dir) then exit;
  end;
  Result := '';
  if (Pos(';', Dir) <> 0) or (Pos('%', Dir) <> 0) then begin
    Result := CustomMessage('PathInvalid');
    exit;
  end;
  if RegQueryStringValue(HKCU, UninstallKey, 'InstallLocation', Previous) and (Previous <> '') then begin
    if not SameText(Dir, RemoveBackslashUnlessRoot(Previous)) then
      Result := CustomMessage('WrongDir')
    else begin
      Result := EnsureIdle(False, WizardSilent, Cancelled);
      { The Cancel button stays disabled during PrepareToInstall. Queue the
        normal close until the wizard has processed the non-empty result. }
      if Cancelled then PostMessage(WizardForm.Handle, $0010, 0, 0);
    end;
    exit;
  end;
  if UpdateFrom <> '' then begin
    Result := CustomMessage('UpdateMismatch');
    exit;
  end;
  if not DirExists(Dir) then exit;
  if FindFirst(ExpandConstant('{app}\*'), Entry) then begin
    try
      repeat
        if (Entry.Name <> '.') and (Entry.Name <> '..') then begin
          Result := CustomMessage('EmptyDir');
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
    UpdatePath(True);
    UpdateExplorer(WizardIsTaskSelected('explorer'));
  except
    IntegrationFailed := True;
    SuppressibleMsgBox(GetExceptionMessage, mbError, MB_OK, IDOK);
  end;
end;

function GetCustomSetupExitCode: Integer;
begin
  if IntegrationFailed then Result := 10 else Result := 0;
end;

{ Remove only registrations pointing at this installation. The launcher checks
  the complete command before removing the logon entry. }
procedure RemoveServiceStartup;
var
  Names: TArrayOfString;
  I, J, Code: Integer;
  Image, Instance, Command, Args: String;
begin
  if not RegKeyExists(HKCU, Owners) then exit;
  if not RegGetValueNames(HKCU, Owners, Names) then
    RaiseException(CustomMessage('StartupReadError'));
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
        RaiseException(CustomMessage('InvalidInstance'));
    if not SameText(GetSHA256OfFile(Image), '{#LauncherHash}') then
      RaiseException(CustomMessage('BadLauncher'));
    if not Exec(Image, Args + 'uninstall', ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
      RaiseException(FmtMessage(CustomMessage('StartupRemoveError'), [Instance]));
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Reason: String;
  Cancelled: Boolean;
begin
  if CurUninstallStep <> usUninstall then exit;
  try
    Reason := EnsureIdle(True, UninstallSilent, Cancelled);
    if not Cancelled then begin
      if Reason <> '' then RaiseException(Reason);
      RemoveServiceStartup;
      UpdatePath(False);
      UpdateExplorer(False);
    end;
  except
    SuppressibleMsgBox(GetExceptionMessage, mbError, MB_OK, IDOK);
    Abort;
  end;
  if Cancelled then Abort;
end;
