; Installer for DocOpen: per user, no administrator needed. Made with Inno Setup 6:
;   ISCC /DExe=<path to docopen.exe> /O<output folder> installer\docopen.iss
; /DName="DocOpen Test" builds one that lives beside the real DocOpen and leaves it alone.

#ifndef Exe
  #define Exe "..\target\dist\docopen.exe"
#endif
#ifndef Name
  #define Name "DocOpen"
#endif
#define Id StringChange(Name, " ", "")
#define Version GetStringFileInfo(Exe, "ProductVersion")
; What the versions up to 0.17 (Electron) left as their uninstaller.
#ifndef OldUninstaller
  #define OldUninstaller "Uninstall DocOpen.exe"
#endif

[Setup]
AppId={#Id}
AppName={#Name}
AppVersion={#Version}
AppVerName={#Name} {#Version}
AppPublisher=Retile
AppPublisherURL=https://github.com/MrBeanTheOne/DocOpen
VersionInfoVersion={#Version}
DefaultDirName={autopf}\{#Name}
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Leaving our own window out of screenshots needs Windows 10 2004.
MinVersion=10.0.19041
OutputBaseFilename={#Id}-Setup
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\docopen.exe
UninstallDisplayName={#Name}
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
ChangesAssociations=yes
; We ask DocOpen to close ourselves, so it can offer to save first.
CloseApplications=no

[Tasks]
Name: desktopicon; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "docopen.exe"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\..\THIRD-PARTY-NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#Name}"; Filename: "{app}\docopen.exe"
Name: "{autodesktop}\{#Name}"; Filename: "{app}\docopen.exe"; Tasks: desktopicon

[Registry]
; Two kinds of file. Windows lets the user, not us, choose the default program; this puts
; DocOpen in "Open with" and in Settings > Default apps.
#dim Kinds[2] {"Text", "Picture"}
#dim Labels[2] {"Text file", "Picture"}
#define Texts 13
#dim Exts[20] {"txt", "log", "md", "markdown", "json", "csv", "ini", "cfg", "conf", "yaml", "yml", "xml", "toml", \
  "png", "jpg", "jpeg", "gif", "bmp", "webp", "ico"}
#define N 0
#sub Kind
Root: HKA; Subkey: "Software\Classes\{#Id}.{#Kinds[N]}"; ValueType: string; ValueData: "{#Labels[N]}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#Id}.{#Kinds[N]}\DefaultIcon"; ValueType: string; ValueData: "{app}\docopen.exe,0"
Root: HKA; Subkey: "Software\Classes\{#Id}.{#Kinds[N]}\shell\open\command"; ValueType: string; ValueData: """{app}\docopen.exe"" ""%1"""
#endsub
#sub Extension
Root: HKA; Subkey: "Software\Classes\.{#Exts[N]}\OpenWithProgids"; ValueType: string; ValueName: "{#Id}.{#Kinds[N < Texts ? 0 : 1]}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\{#Id}\Capabilities\FileAssociations"; ValueType: string; ValueName: ".{#Exts[N]}"; ValueData: "{#Id}.{#Kinds[N < Texts ? 0 : 1]}"
#endsub
#for {N = 0; N < 2; N++} Kind
#for {N = 0; N < 20; N++} Extension
Root: HKA; Subkey: "Software\{#Id}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\{#Id}\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#Name}"
Root: HKA; Subkey: "Software\{#Id}\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Notepad, screenshots and a paint editor"
; Starting with Windows is switched on in DocOpen, never here; only taking it away is up to us.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "{#Name}"; Flags: dontcreatekey uninsdeletevalue
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"; ValueType: none; ValueName: "{#Name}"; Flags: dontcreatekey uninsdeletevalue
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "{#Name}"; ValueData: "Software\{#Id}\Capabilities"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\docopen.exe"; Description: "Open {#Name}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Downloaded updates. Settings stay, as does work kept for recovery.
Type: filesandordirs; Name: "{localappdata}\{#Name}\update"
Type: dirifempty; Name: "{app}"

[Code]
const
  Programs = 'Software\Microsoft\Windows\CurrentVersion\Uninstall';

function InUse(Path: String): Boolean;
var
  F: TFileStream;
begin
  Result := False;
  if FileExists(Path) then
    try
      F := TFileStream.Create(Path, fmOpenReadWrite or fmShareExclusive);
      F.Free;
    except
      Result := True;
    end;
end;

{ Waits for a program to close; then asks, as often as it takes. }
function Closed(Path, Question: String): Boolean;
var
  I: Integer;
begin
  repeat
    for I := 1 to 50 do
      if InUse(Path) then Sleep(200) else Break;
    Result := not InUse(Path);
  until Result or (SuppressibleMsgBox(Question, mbError, MB_RETRYCANCEL, IDCANCEL) <> IDRETRY);
end;

{ DocOpen itself knows how to close its window and tray, and asks about unsaved work. }
procedure AskToQuit(Program_: String);
var
  Code: Integer;
begin
#if Id == "DocOpen"
  Exec(Program_, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
#endif
end;

{ The uninstaller of an Electron DocOpen, or ''. }
function OldVersion: String;
var
  Names: TArrayOfString;
  Command: String;
  I: Integer;
begin
  Result := '';
  if RegGetSubkeyNames(HKCU, Programs, Names) then
    for I := 0 to GetArrayLength(Names) - 1 do
      if RegQueryStringValue(HKCU, Programs + '\' + Names[I], 'UninstallString', Command)
        and (Pos('\{#OldUninstaller}', Command) > 0) then begin
        StringChangeEx(Command, '"', '', True);
        Result := Copy(Command, 1, Pos('\{#OldUninstaller}', Command) + Length('{#OldUninstaller}'));
      end;
end;

function RemoveOldVersion(Uninstaller: String): Boolean;
var
  Main: String;
  Code, I: Integer;
begin
  Main := ExtractFilePath(Uninstaller) + 'DocOpen.exe';
  Result := Closed(Main, 'The old DocOpen is still running. Save your work in it, choose Quit from its tray icon, then click Retry.');
  if Result then begin
    { Before our files arrive: it may be in the very same folder. It goes on in a copy of itself. }
    Exec(Uninstaller, '/S /currentuser', '', SW_HIDE, ewWaitUntilTerminated, Code);
    for I := 1 to 300 do
      if FileExists(Main) or FileExists(Uninstaller) then Sleep(200) else Break;
    Result := not FileExists(Main);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  ExtractTemporaryFile('docopen.exe');
  AskToQuit(ExpandConstant('{tmp}\docopen.exe'));
  if (OldVersion <> '') and not RemoveOldVersion(OldVersion) then
    Result := 'The old DocOpen could not be removed. Uninstall it in Windows Settings, then try again.'
  else if not Closed(ExpandConstant('{app}\docopen.exe'), '{#Name} is still open. Answer its question about unsaved work, then click Retry.') then
    Result := '{#Name} is still open. Close it, then try again.';
end;

function UpdateReadyMemo(Space, NewLine, MemoUserInfoInfo, MemoDirInfo, MemoTypeInfo, MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: String): String;
begin
  Result := MemoDirInfo;
  if MemoTasksInfo <> '' then
    Result := Result + NewLine + NewLine + MemoTasksInfo;
  if OldVersion <> '' then
    Result := Result + NewLine + NewLine + 'The old DocOpen will be removed first. Your documents are not touched.';
end;

{ After an update DocOpen opens again, also when the update didn't work out. }
procedure DeinitializeSetup;
var
  Code: Integer;
begin
  if ExpandConstant('{param:RELAUNCH|0}') = '1' then
    try
      Exec(ExpandConstant('{app}\docopen.exe'), '', '', SW_SHOW, ewNoWait, Code);
    except
    end;
end;

function InitializeUninstall: Boolean;
begin
  AskToQuit(ExpandConstant('{app}\docopen.exe'));
  Result := Closed(ExpandConstant('{app}\docopen.exe'), '{#Name} is still open. Answer its question about unsaved work, then click Retry.');
end;
