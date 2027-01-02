; Phantom's setup for Windows: one program that installs it for the current user, with no administrator rights
; (scripts/package-windows.sh compiles it, after the build).
;
;   %LOCALAPPDATA%\Programs\Phantom    the three programs, the App icons, the licenses, and what removes it again
;   the Start menu                     Phantom
;   HKEY_CURRENT_USER\Software         Phantom among the apps for magnet links and .torrent files, the default of neither
;   the user's PATH                    that folder, if its box is ticked
;
; The torrents, settings and log, in %LOCALAPPDATA%\Phantom, are never touched.
;
; Silent: /VERYSILENT /SUPPRESSMSGBOXES. Exit code 7: Phantom couldn't be closed, and nothing was replaced. It isn't opened after.

#define Built "..\target\release\"
#define Version GetStringFileInfo(Built + "phantom-gui.exe", "ProductVersion")

[Setup]
AppId=io.github.hugeletters.phantom
AppName=Phantom
AppVersion={#Version}
AppPublisher=HugeLetters
VersionInfoVersion={#GetVersionNumbersString(Built + "phantom-gui.exe")}
OutputDir=..\dist
OutputBaseFilename=Phantom-{#Version}-windows-x86_64-setup

PrivilegesRequired=lowest
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DefaultDirName={autopf}\Phantom
DisableDirPage=yes
DisableProgramGroupPage=yes
; `phantom quit` closes it instead (below): this would close the app alone, and the service by force.
CloseApplications=no
; Two at once would mix their files.
SetupMutex=PhantomSetup
ChangesAssociations=yes
ChangesEnvironment=yes
UninstallDisplayName=Phantom
UninstallDisplayIcon={app}\phantom-gui.exe

WizardStyle=modern dynamic
SetupIconFile=phantom.ico
WizardSmallImageFile=..\design\icons\picks\phantom.png
WizardSmallImageFileDynamicDark=..\design\icons\picks\phantom.png
WizardImageFile=setup.png
WizardImageFileDynamicDark=setup.png

[Messages]
ConfirmUninstall=Remove %1?%n%nYour downloads, your list of torrents and your settings stay.
; In place of Inno's "Setup is currently running", which doesn't say whose. It shows for a second setup.
SetupAppRunningError=Phantom's setup is already running.%n%nClose it, then click OK to continue, or Cancel to exit.
; Under why Phantom couldn't be closed.
CannotContinue=To try again, click Back, then Install. If that doesn't help, click Cancel and restart the computer.

[Tasks]
Name: path; Description: "Add the phantom command to the terminal (your PATH)"; GroupDescription: "Command line:"

[Files]
Source: "{#Built}phantom-gui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Built}phantom-service.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Built}phantom.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\design\icons\app\*"; DestDir: "{app}\icons"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\dist\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Phantom"; Filename: "{app}\phantom-gui.exe"

[Registry]
; What opens each.
Root: HKCU; Subkey: "Software\Classes\Phantom.Magnet"; ValueType: string; ValueData: "Magnet link"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Phantom.Magnet"; ValueType: string; ValueName: "URL Protocol"
Root: HKCU; Subkey: "Software\Classes\Phantom.Magnet\shell\open\command"; ValueType: string; ValueData: """{app}\phantom-gui.exe"" ""%1"""
; Without it Windows takes no magnet link for a link, whoever opens them. It's shared, so it's taken out with care (below).
Root: HKCU; Subkey: "Software\Classes\magnet"; ValueType: string; ValueName: "URL Protocol"; Flags: createvalueifdoesntexist
Root: HKCU; Subkey: "Software\Classes\Phantom.Torrent"; ValueType: string; ValueData: "Torrent file"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Phantom.Torrent\DefaultIcon"; ValueType: string; ValueData: "{app}\phantom-gui.exe,0"
Root: HKCU; Subkey: "Software\Classes\Phantom.Torrent\shell\open\command"; ValueType: string; ValueData: """{app}\phantom-gui.exe"" ""%1"""
; A choice in Windows' Settings (Default apps) and under Open with. Which one is the default is the person's to say.
Root: HKCU; Subkey: "Software\Phantom"; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Phantom\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "Phantom"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Phantom\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "A BitTorrent client"
Root: HKCU; Subkey: "Software\Phantom\Capabilities\UrlAssociations"; ValueType: string; ValueName: "magnet"; ValueData: "Phantom.Magnet"; Check: MayOfferMagnets
Root: HKCU; Subkey: "Software\Phantom\Capabilities\FileAssociations"; ValueType: string; ValueName: ".torrent"; ValueData: "Phantom.Torrent"
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "Phantom"; ValueData: "Software\Phantom\Capabilities"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.torrent"; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\.torrent\OpenWithProgids"; ValueType: string; ValueName: "Phantom.Torrent"; Flags: uninsdeletevalue uninsdeletekeyifempty

[Run]
; Settings goes first: see OpenPhantomBehind.
Filename: "ms-settings:defaultapps?registeredAppUser=Phantom"; Description: "Choose the app for magnet links and .torrent files in Windows' Settings"; BeforeInstall: OpenPhantomBehind; Flags: postinstall shellexec nowait skipifsilent unchecked
Filename: "{app}\phantom-gui.exe"; Description: "Open Phantom"; Flags: postinstall nowait skipifsilent

[Code]
function RegGetValue(Key: Cardinal; Sub, Name: String; Flags, Kind, Data, Size: Cardinal): Integer;
  external 'RegGetValueW@advapi32.dll stdcall';
function AssocQueryString(Flags, What: Cardinal; Scheme, Verb, Told: String; var Size: Cardinal): Integer;
  external 'AssocQueryStringW@shlwapi.dll stdcall';

// Whether Phantom may be offered for magnet links. Not beside a client registered the old way alone, by a command in the scheme's own
// key: Windows would give them to Phantom, the only one in its Settings, without asking.
function MayOfferMagnets: Boolean;
var
  Id: String;
  Size: Cardinal;
begin
  Size := 260;
  Id := StringOfChar(' ', Size);
  // ASSOCSTR_PROGID, the key of what opens them now.
  Result := not RegKeyExists(HKCR, 'magnet\shell\open\command') or
    ((AssocQueryString(0, 20, 'magnet', 'open', Id, Size) = 0) and (CompareText(Copy(Id, 1, Size - 1), 'magnet') <> 0));
end;

function IsWindowVisible(Window: HWND): Boolean;
  external 'IsWindowVisible@user32.dll stdcall';

// With both ticked, Settings has to end in front. Phantom takes the front as it opens, unless whoever starts it asks for no such
// thing, which its own entry, the next, can't. So it's started here, and that entry unticked; Settings opens once its window is up.
procedure OpenPhantomBehind;
var
  I, Code: Integer;
begin
  if not WizardForm.RunList.Checked[1] then // "Open Phantom"
    exit;
  WizardForm.RunList.Checked[1] := False;
  // 4: SW_SHOWNOACTIVATE.
  if not Exec(ExpandConstant('{app}\phantom-gui.exe'), '', '', 4, ewNoWait, Code) then
    exit;
  for I := 1 to 100 do begin
    if IsWindowVisible(FindWindowByClassName('RuneWindow')) then
      break;
    Sleep(100);
  end;
  Sleep(500); // It's visible a moment before it's drawn.
end;

// Adds `Name` of the installed Phantom to `List` if it's in use: Windows lets nobody write into a running program's file.
procedure AddIfInUse(Name: String; var List: String);
begin
  if not FileExists(ExpandConstant('{app}\') + Name) then
    exit;
  try
    TFileStream.Create(ExpandConstant('{app}\') + Name, fmOpenReadWrite or fmShareDenyNone).Free;
  except
    List := List + #13#10 + Name;
  end;
end;

// Has the installed Phantom quit, the app and then the service. Empty once its files can be replaced; otherwise what to tell.
function Quit: String;
var
  Phantom, Why: String;
  Code: Integer;
  Said: TExecOutput;
begin
  Result := '';
  Phantom := ExpandConstant('{app}\phantom.exe');
  if FileExists(Phantom) and ExecAndCaptureOutput(Phantom, 'quit', '', SW_SHOWNORMAL, ewWaitUntilTerminated, Code, Said) then begin
    if Code = 0 then
      exit;
    Why := StringJoin(#13#10, Said.StdErr);
  end else begin
    // It's missing, damaged or blocked: that alone mustn't stop a repair or a removal.
    Why := '';
    AddIfInUse('phantom-gui.exe', Why);
    AddIfInUse('phantom-service.exe', Why);
    if Why = '' then
      exit;
    Why := 'In use:' + Why;
  end;
  Result := 'Phantom couldn''t be closed, so nothing was changed.' + #13#10#13#10 + Why;
end;

// Puts Phantom's folder in the user's PATH, or takes it out. The other entries stay as they are.
procedure SetInPath(Wanted: Boolean);
var
  Path, Dir, Bare: String;
  At: Integer;
begin
  Path := '';
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', Path) and RegValueExists(HKCU, 'Environment', 'Path') then
    exit; // There's one that can't be read: it's not to be written over.
  Dir := ExpandConstant('{app}');
  // The person's own entry for it, in quotes or with a closing \, counts too.
  Bare := ';' + Lowercase(Path) + ';';
  StringChangeEx(Bare, '"', '', True);
  StringChangeEx(Bare, '\;', ';', True);
  At := Pos(Lowercase(';' + Dir + ';'), Lowercase(';' + Path + ';'));
  if Wanted and (Pos(Lowercase(';' + Dir + ';'), Bare) > 0) or not Wanted and (At = 0) then
    exit;
  if not Wanted then begin
    if At > 1 then
      At := At - 1; // The ; before it goes with it; at the start, the one after it.
    Delete(Path, At, Length(Dir) + 1);
  end else if Path = '' then
    Path := Dir
  else if Path[Length(Path)] = ';' then
    Path := Path + Dir + ';'
  else
    Path := Path + ';' + Dir;
  if Path = '' then
    RegDeleteValue(HKCU, 'Environment', 'Path')
  // HKCU, and RRF_RT_REG_SZ or RRF_NOEXPAND: whether it's a REG_SZ, which it then stays.
  else if RegGetValue($80000001, 'Environment', 'Path', $10000002, 0, 0, 0) = 0 then
    RegWriteStringValue(HKCU, 'Environment', 'Path', Path)
  else
    RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Path);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  // Closing takes a minute if the service hangs: the page says what it waits for.
  if FileExists(ExpandConstant('{app}\phantom.exe')) then begin
    WizardForm.PreparingLabel.Caption := 'Closing Phantom' + #$2026;
    WizardForm.PreparingLabel.Visible := True;
  end;
  Result := Quit;
end;

procedure CurStepChanged(Step: TSetupStep);
begin
  if Step = ssPostInstall then
    SetInPath(WizardIsTaskSelected('path'));
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Why: String;
begin
  if Step <> usUninstall then
    exit;
  Why := Quit;
  if Why <> '' then begin
    SuppressibleMsgBox(Why + #13#10#13#10 + 'Try again. If that doesn''t help, restart the computer first.', mbError, MB_OK, IDOK);
    Abort;
  end;
  SetInPath(False);
  // Nobody else has put anything there.
  if not RegKeyExists(HKCU, 'Software\Classes\magnet\shell') and not RegValueExists(HKCU, 'Software\Classes\magnet', '') then begin
    RegDeleteValue(HKCU, 'Software\Classes\magnet', 'URL Protocol');
    RegDeleteKeyIfEmpty(HKCU, 'Software\Classes\magnet');
  end;
end;
