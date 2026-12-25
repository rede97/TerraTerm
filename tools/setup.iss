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
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
; Detaching is not enough to make a host safe to replace.
CloseApplications=no
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Payload}\terraterm.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\terraterm-serial.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\OpenConsole.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\LICENSE*"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\NOTICE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\OFL.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\TerraTerm"; Filename: "{app}\terraterm.exe"; WorkingDir: "{%USERPROFILE}"; AppUserModelID: "ReConsole.TerraTerm"
Name: "{userdesktop}\TerraTerm"; Filename: "{app}\terraterm.exe"; WorkingDir: "{%USERPROFILE}"; AppUserModelID: "ReConsole.TerraTerm"; Tasks: desktopicon

[Run]
Filename: "{app}\terraterm.exe"; WorkingDir: "{%USERPROFILE}"; Description: "{cm:LaunchProgram,TerraTerm}"; Flags: nowait postinstall skipifsilent

[Code]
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
  if not (Idle('terraterm.exe') and Idle('terraterm-serial.exe') and Idle('OpenConsole.exe')) then
    Result := 'Finish running sessions, including detached sessions, and close TerraTerm before continuing.';
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Entry: TFindRec;
begin
  Result := BusyMessage;
  if (Result <> '') or not DirExists(ExpandConstant('{app}')) or
     SameText(ExpandConstant('{app}'), RemoveBackslashUnlessRoot(ExpandConstant('{reg:HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\TerraTerm_is1,InstallLocation|}'))) then exit;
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

function InitializeUninstall: Boolean;
var
  Reason: String;
begin
  Reason := BusyMessage;
  Result := Reason = '';
  if not Result then SuppressibleMsgBox(Reason, mbError, MB_OK, IDOK);
end;
