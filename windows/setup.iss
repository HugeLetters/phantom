; Phantom's setup for Windows: one program that installs it for the current user, with no administrator rights
; (scripts/package-windows.sh compiles it, after the build).
;
;   %LOCALAPPDATA%\Programs\Phantom    the three programs, the App icons, the licenses, and what removes it again
;   the Start menu                     Phantom
;   HKEY_CURRENT_USER\Software         Phantom among the apps for magnet links and .torrent files, the default of neither
;   the user's PATH                    that folder, if its box is ticked
;
; The list of torrents, settings and log, in %LOCALAPPDATA%\Phantom, stay when it's removed, unless the person ticks the box that removes them
; too. Downloaded files always stay.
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
DisableReadyPage=yes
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
WizardSelectTasks=Install Phantom
SelectTasksDesc=Version {#Version}
SelectTasksLabel2=Choose what else to set up, then click Install.
; Only when unins000.exe is opened by hand: from Windows' Settings it asks with its own window (Ask, below).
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
Filename: "{app}\phantom-gui.exe"; Description: "Open Phantom"; Flags: postinstall nowait skipifsilent
Filename: "ms-settings:defaultapps?registeredAppUser=Phantom"; Description: "Choose the app for magnet links and .torrent files in Windows' Settings"; Flags: postinstall shellexec nowait skipifsilent unchecked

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

// Whether the file at `Path` can't be opened to write, sharing it as `Share` says: a running program's never can.
function InUse(Path: String; Share: Word): Boolean;
begin
  Result := False;
  if FileExists(Path) then
    try
      TFileStream.Create(Path, fmOpenReadWrite or Share).Free;
    except
      Result := True;
    end;
end;

// Adds `Name` of the installed Phantom to `List` if it's in use.
procedure AddIfInUse(Name: String; var List: String);
begin
  if InUse(ExpandConstant('{app}\') + Name, fmShareDenyNone) then
    List := List + #13#10 + Name;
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

// With no Ready page, the page before it is where the install starts.
procedure CurPageChanged(Page: Integer);
begin
  if Page = wpSelectTasks then
    WizardForm.NextButton.Caption := SetupMessage(msgButtonInstall);
end;

procedure CurStepChanged(Step: TSetupStep);
begin
  if Step <> ssPostInstall then
    exit;
  SetInPath(WizardIsTaskSelected('path'));
  // What Windows' Settings start to remove it: see InitializeUninstall.
  RegWriteStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#SetupSetting("AppId")}_is1', 'UninstallString',
    '"' + ExpandConstant('{uninstallexe}') + '" /SILENT /ASK');
end;

// What Phantom writes in its data folder, for RemoveOurs: folders end in \. * is an info hash, : a number, ? six letters or digits, which no
// file's name has. A new file of the service's or the app's is to be added here.
const
  Ours = '|\|\settings.json|\settings.invalid.json|\gui.json|\gui.invalid.json|\gui.json.tmp|\undo.json|\undo.invalid.json|\.tmp?' +
    '|\records.db|\records.db-wal|\records.db-shm|\records.db-journal' +
    '|\records.invalid.db|\records.invalid.db-wal|\records.invalid.db-shm|\records.invalid-:.db|\records.invalid-:.db-wal|\records.invalid-:.db-shm' +
    '|\records.unreadable.json|\records.unreadable-:.json|\records.unreadable.tmp' +
    '|\dht.json|\dht.json.tmp.:|\service.log|\service.log.1|\service.log.new|\service.lock' +
    '|\session\|\session\session.json|\session\session.json.tmp|\session\*.torrent|\session\*.torrent.tmp|\session\*.bitv|\session\*.bitv.tmp' +
    '|\undo\|\undo\*-:\|\undo\*-:\torrent|\undo\*-:\bitv|\undo\*-:\bitv.bitv.tmp|\parts\|\parts\*\|\parts\*\:|';

var
  // Started from Windows' Settings, so it asks with its own window.
  Asked: Boolean;
  // That window's box is ticked.
  AlsoOurs: Boolean;

function DataFolder: String;
begin
  Result := GetEnv('PHANTOM_DATA_DIR');
  if Result = '' then
    Result := ExpandConstant('{localappdata}\Phantom');
end;

// `Inside` with each part that differs from one file to the next as `Ours` has it.
function Shape(Inside: String): String;
var
  At, Hex, Digits, Any: Integer;
begin
  Result := '';
  At := 1;
  while At <= Length(Inside) do begin
    Hex := At;
    while (Hex <= Length(Inside)) and (Pos(Inside[Hex], '0123456789abcdef') > 0) do
      Hex := Hex + 1;
    Digits := At;
    while (Digits <= Length(Inside)) and (Pos(Inside[Digits], '0123456789') > 0) do
      Digits := Digits + 1;
    Any := At;
    while (Result = '\.tmp') and (Any <= Length(Inside)) and (Pos(Lowercase(Inside[Any]), '0123456789abcdefghijklmnopqrstuvwxyz') > 0) do
      Any := Any + 1;
    if Any - At = 6 then begin
      Result := Result + '?';
      At := Any;
    end else if Hex - At = 40 then begin
      Result := Result + '*';
      At := Hex;
    end else if Digits > At then begin
      Result := Result + ':';
      At := Digits;
    end else begin
      Result := Result + Inside[At];
      At := At + 1;
    end;
  end;
end;

// Deletes what's at `Path`, which is `Inside` the data folder, if it's Phantom's: of a folder only what's Phantom's in it, and the folder
// once it's empty. A link is left alone, and so is what it leads to.
procedure RemoveOurs(Path, Inside: String);
var
  Found: TFindRec;
  Folder: Boolean;
begin
  if not FindFirst(Path, Found) then
    exit;
  FindClose(Found);
  Folder := Found.Attributes and FILE_ATTRIBUTE_DIRECTORY <> 0;
  if Folder then
    Inside := Inside + '\';
  if (Found.Attributes and FILE_ATTRIBUTE_REPARSE_POINT <> 0) or
    (Pos('|' + Inside + '|', Ours) = 0) and (Pos('|' + Shape(Inside) + '|', Ours) = 0) then
    exit;
  if not Folder then begin
    DeleteFile(Path);
    exit;
  end;
  if FindFirst(Path + '\*', Found) then
    try
      repeat
        if (Found.Name <> '.') and (Found.Name <> '..') then
          RemoveOurs(Path + '\' + Found.Name, Inside + Found.Name);
      until not FindNext(Found);
    finally
      FindClose(Found);
    end;
  RemoveDir(Path);
end;

// Asks whether to remove Phantom, and whether what it keeps of the person's goes too. In place of Inno's own question, which takes no box.
function Ask: Boolean;
var
  Form: TSetupForm;
  Main: TPanel;
  Icon: TBitmapImage;
  Question, Stays: TNewStaticText;
  Also: TNewCheckBox;
  Remove, Cancel: TNewButton;
begin
  // It scales this size itself; the sizes below it doesn't.
  Form := CreateCustomForm(400, 161, True, True);
  try
    // The first thing a screen reader says.
    Form.Caption := 'Remove Phantom';

    Main := TPanel.Create(Form);
    Main.BevelOuter := bvNone;
    // As Inno's own windows: white above the buttons, and all one in the dark.
    if not IsDarkInstallMode then begin
      Main.StyleElements := [];
      Main.ParentBackground := False;
      Main.Color := clWindow;
    end;
    Main.Parent := Form;
    Main.SetBounds(0, 0, Form.ClientWidth, Form.ClientHeight - ScaleY(47));

    Icon := TBitmapImage.Create(Form);
    Icon.Parent := Main;
    Icon.SetBounds(ScaleX(20), ScaleY(20), ScaleX(32), ScaleY(32));
    InitializeBitmapImageFromStockIcon(Icon, SIID_HELP, clNone, [32, 48, 64]);

    Question := TNewStaticText.Create(Form);
    Question.Parent := Main;
    Question.Caption := 'Remove Phantom?';
    Question.Left := ScaleX(64);
    Question.Top := ScaleY(18);
    Question.Font.Height := Question.Font.Height * 4 div 3;

    Also := TNewCheckBox.Create(Form);
    Also.Parent := Main;
    Also.Caption := '&Also remove my list of torrents and my settings';
    Also.SetBounds(ScaleX(64), ScaleY(50), Main.Width - ScaleX(64 + 8), ScaleY(17));

    Stays := TNewStaticText.Create(Form);
    Stays.Parent := Main;
    Stays.Caption := 'Your downloaded files stay either way.';
    Stays.Left := ScaleX(64);
    Stays.Top := ScaleY(78);

    Remove := TNewButton.Create(Form);
    Remove.Parent := Form;
    Remove.Caption := '&Remove';
    Remove.ModalResult := mrOk;
    Cancel := TNewButton.Create(Form);
    Cancel.Parent := Form;
    Cancel.Caption := SetupMessage(msgButtonCancel);
    Cancel.ModalResult := mrCancel;
    Cancel.Cancel := True;
    Cancel.Default := True;
    Cancel.Width := Form.CalculateButtonWidth([Remove.Caption, Cancel.Caption]);
    Cancel.SetBounds(Form.ClientWidth - ScaleX(12) - Cancel.Width, Main.Height + ScaleY(12), Cancel.Width, ScaleY(23));
    Remove.SetBounds(Cancel.Left - ScaleX(10) - Cancel.Width, Cancel.Top, Cancel.Width, Cancel.Height);

    Form.ActiveControl := Also;
    Result := Form.ShowModal = mrOk;
    AlsoOurs := Result and Also.Checked;
  finally
    Form.Free;
  end;
end;

// Windows' Settings start it with /SILENT, for Inno to ask nothing, and /ASK. Silent in any other way, it asks nothing and keeps everything.
function InitializeUninstall: Boolean;
var
  I: Integer;
begin
  for I := 1 to ParamCount do
    Asked := Asked or (CompareText(ParamStr(I), '/ASK') = 0);
  for I := 1 to ParamCount do
    Asked := Asked and (CompareText(ParamStr(I), '/VERYSILENT') <> 0) and (CompareText(ParamStr(I), '/SUPPRESSMSGBOXES') <> 0);
  Result := not Asked or Ask;
end;

// Once the programs are gone: whether all of them are, and no other copy's service keeps its data there.
function MayRemoveOurs: Boolean;
begin
  Result := not FileExists(ExpandConstant('{app}\phantom-gui.exe')) and not FileExists(ExpandConstant('{app}\phantom-service.exe')) and
    not FileExists(ExpandConstant('{app}\phantom.exe')) and not InUse(DataFolder + '\service.lock', fmShareExclusive);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Why: String;
  Told: TSetupMessageID;
begin
  if (Step = usPostUninstall) and AlsoOurs and MayRemoveOurs then
    RemoveOurs(DataFolder, '');
  // As Inno says it when it asked.
  if (Step = usDone) and Asked then begin
    Told := msgUninstalledAll;
    if DirExists(ExpandConstant('{app}')) then
      Told := msgUninstalledMost;
    MsgBox(FmtMessage(SetupMessage(Told), ['Phantom']), mbInformation, MB_OK);
  end;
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
