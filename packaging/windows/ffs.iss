; iscc /DVersion=1.0.0 packaging\windows\ffs.iss
#define AppId "debarjunthakur.ffs"

[Setup]
AppId={{6B1B0E0B-7C53-4C0E-9C0E-2F6C5A0F1D7A}
AppName=ffs
AppVersion={#Version}
; Otherwise the list of installed apps says "ffs version 1.0.0".
AppVerName=ffs {#Version}
AppPublisher=Itshardtofindagoodname
AppPublisherURL=https://github.com/Itshardtofindagoodname/ffs
DefaultDirName={autopf}\ffs
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
DisableDirPage=auto
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesEnvironment=yes
; Windows only closes the windows of ffs, not the part in the background. StopFfs does.
CloseApplications=no
LicenseFile=LICENSE
SetupIconFile=public\ffs.ico
UninstallDisplayIcon={app}\ffs.exe
SolidCompression=yes
WizardStyle=modern
SourceDir=..\..
OutputDir=dist
OutputBaseFilename=ffs-{#Version}-windows-x64-setup

[Files]
Source: "target\release\ffs.exe"; DestDir: "{app}"; BeforeInstall: StopFfs
Source: "target\release\ffs-cli.exe"; DestDir: "{app}"; DestName: "ffs.com"
Source: "packaging\windows\console\conpty.dll"; DestDir: "{app}"
Source: "packaging\windows\console\OpenConsole.exe"; DestDir: "{app}"
Source: "packaging\windows\console\LICENSE.txt"; DestDir: "{app}"; DestName: "console-license.txt"
Source: "public\ffs-256.png"; DestDir: "{app}"; DestName: "ffs.png"

[Icons]
Name: "{autoprograms}\ffs"; Filename: "{app}\ffs.exe"; AppUserModelID: "{#AppId}"

[Registry]
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\{#AppId}"; ValueType: string; ValueName: "DisplayName"; ValueData: "ffs"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\{#AppId}"; ValueType: string; ValueName: "IconUri"; ValueData: "{app}\ffs.png"
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{code:PathWith|{app}}"
; Written by the setting "Start when you sign in"
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "ffs"; Flags: uninsdeletevalue
#define Menu(str Place) \
  'Root: HKCU; Subkey: "Software\Classes\' + Place + '\shell\ffs"; ValueType: string; ValueData: "Open in ffs"; Flags: uninsdeletekey' + NewLine + \
  'Root: HKCU; Subkey: "Software\Classes\' + Place + '\shell\ffs"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\ffs.exe"' + NewLine + \
  'Root: HKCU; Subkey: "Software\Classes\' + Place + '\shell\ffs\command"; ValueType: string; ValueData: """{app}\ffs.exe"" ""%V\."""'
#emit Menu("Directory")
#emit Menu("Directory\Background")
#emit Menu("Drive")

[Run]
Filename: "{app}\ffs.exe"; Description: "Open ffs"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\ffs.exe"; Parameters: "default-terminal off"; RunOnceId: "default"; Flags: runhidden

[Code]
procedure StopFfs;
var
  Code: Integer;
  Exe: String;
begin
  Exe := ExpandConstant('{app}\ffs.exe');
  if FileExists(Exe) then
  begin
    Exec(Exe, 'quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
    // Some do not listen, like `ffs mcp` of an AI agent.
    StringChangeEx(Exe, '''', '''''', True);
    Exec('powershell.exe', '-NoProfile -NonInteractive -Command "$old = Get-Process ffs -ErrorAction Ignore | ' +
      'Where-Object { $_.Path -eq ''' + Exe + ''' }; if ($old) { $old | Wait-Process -Timeout 5 -ErrorAction Ignore; ' +
      '$old | Stop-Process -Force -ErrorAction Ignore }"', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Sleep(500);
  end;
end;

function UserPath: String;
begin
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', Result) then
    Result := '';
end;

function PathWith(Dir: String): String;
begin
  Result := UserPath;
  if Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Result) + ';') > 0 then
    exit;
  if (Result <> '') and (Result[Length(Result)] <> ';') then
    Result := Result + ';';
  Result := Result + Dir;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Path, Dir: String;
  At: Integer;
begin
  if Step = usUninstall then
    StopFfs;
  if Step <> usPostUninstall then
    exit;
  Path := ';' + UserPath + ';';
  Dir := ';' + ExpandConstant('{app}') + ';';
  At := Pos(Uppercase(Dir), Uppercase(Path));
  if At = 0 then
    exit;
  Delete(Path, At, Length(Dir) - 1);
  Path := Copy(Path, 2, Length(Path) - 2);
  RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Path);
end;
