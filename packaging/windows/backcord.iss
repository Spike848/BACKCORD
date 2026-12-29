; BACKCORD's Windows installer. scripts/package-windows.py compiles it with
; Inno Setup 7 under Wine, from the same files as the portable ZIP.
;
; It installs for the person running it, without administrator rights, and can
; start BACKCORD in the tray when they sign in. That is the Run key value
; Settings > Advanced > "Start when you sign in" writes (src/autostart.rs), so
; the installer and the setting turn the same thing on and off.

#ifndef AppVersion
  #error Compile through scripts/package-windows.py, which defines AppVersion, VersionNumber and SourceDir
#endif
; The full preview defines Edition and FileSuffix; the Discord release neither.
; Both share the AppId, so installing one replaces the other.
#ifdef Edition
  #define DisplayName "BACKCORD (" + Edition + ")"
#else
  #define DisplayName "BACKCORD"
  #define FileSuffix ""
#endif

[Setup]
; Windows knows an installed BACKCORD by this; never change it.
AppId={{19FF8D53-8D7E-4E66-91BB-E2F5BE307E9A}
AppName=BACKCORD
AppVersion={#AppVersion}
AppVerName={#DisplayName} {#AppVersion}
AppPublisher=BACKCORD
AppPublisherURL=https://github.com/Spike848/BACKCORD
AppSupportURL=https://github.com/Spike848/BACKCORD/issues
AppUpdatesURL=https://github.com/Spike848/BACKCORD/releases
AppCopyright=Released into the public domain (the Unlicense)
; What Explorer and antivirus programs read of the installer's own file.
VersionInfoVersion={#VersionNumber}
VersionInfoCompany=BACKCORD
VersionInfoDescription=BACKCORD Setup
VersionInfoProductName=BACKCORD
VersionInfoProductTextVersion={#AppVersion}
VersionInfoOriginalFileName=BACKCORD-{#AppVersion}{#FileSuffix}-windows-x64-setup.exe
; Per user: %LOCALAPPDATA%\Programs\BACKCORD, with no UAC prompt.
PrivilegesRequired=lowest
DefaultDirName={autopf}\BACKCORD
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputBaseFilename=BACKCORD-{#AppVersion}{#FileSuffix}-windows-x64-setup
SetupIconFile=backcord.ico
UninstallDisplayIcon={app}\backcord.exe
UninstallDisplayName={#DisplayName}
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
; BACKCORD keeps running in the tray with its window closed, so an update
; closes it rather than asking. Uninstalling does it below ([UninstallRun]),
; as this is for Setup alone.
CloseApplications=force
RestartApplications=no
; In Windows' language when it's one of these, asking only otherwise.
ShowLanguageDialog=auto
#ifdef LicenseFile
LicenseFile={#LicenseFile}
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "italian"; MessagesFile: "compiler:Languages\Italian.isl"

[CustomMessages]
english.StartOnSignIn=Start BACKCORD automatically when Windows starts
english.StartOnSignInGroup=Startup:
english.DeleteData=Also delete BACKCORD's settings, saved messages and logins from this computer?%n%nA portable BACKCORD without a data folder of its own uses the same ones: close it first.%n%nNo keeps them for the next time you install BACKCORD.
english.LoginsStay=BACKCORD's program is missing from its folder, so the uninstaller can't delete the logins: they stay in Windows' Credential Manager even if you choose Yes. To delete them, install BACKCORD again and then uninstall it, or remove the entries with "io.github.spike848.BACKCORD" in their name there.
italian.StartOnSignIn=Avvia BACKCORD automaticamente all'avvio di Windows
italian.StartOnSignInGroup=Avvio:
italian.DeleteData=Eliminare anche le impostazioni, i messaggi salvati e gli accessi di BACKCORD da questo computer?%n%nUna copia portatile di BACKCORD senza una cartella dati propria usa gli stessi: prima va chiusa.%n%nNo li conserva per la prossima installazione di BACKCORD.
italian.LoginsStay=Il programma di BACKCORD manca dalla sua cartella, quindi gli accessi non possono essere eliminati: restano in Gestione credenziali di Windows anche se confermi. Per eliminarli, installa di nuovo BACKCORD e poi disinstallalo, oppure rimuovi da Gestione credenziali le voci con "io.github.spike848.BACKCORD" nel nome.

[Tasks]
Name: "startonsignin"; Description: "{cm:StartOnSignIn}"; GroupDescription: "{cm:StartOnSignInGroup}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
; README.txt explains the ZIP; the installer needs no instructions.
Source: "{#SourceDir}\*"; Excludes: "README.txt"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[InstallDelete]
; An older version's notices: their folders carry each library's version, so
; every update used to leave its predecessor's behind. Only in a folder an
; earlier Setup made (OwnFolder): a person can choose one with more in it.
Type: filesandordirs; Name: "{app}\licenses"; Check: OwnFolder
; What a Setup that was cut off halfway left: a file waits under such a name
; until it takes its own.
Type: files; Name: "{app}\is-*.tmp"

[UninstallDelete]
; The same, and what an update from the ZIP leaves (src/update/install.rs).
Type: files; Name: "{app}\is-*.tmp"
Type: files; Name: "{app}\.backcord-old*.exe"
Type: files; Name: "{app}\.backcord-before*.exe"
Type: files; Name: "{app}\.backcord-update*.exe"

[Icons]
Name: "{autoprograms}\BACKCORD"; Filename: "{app}\backcord.exe"
Name: "{autodesktop}\BACKCORD"; Filename: "{app}\backcord.exe"; Tasks: desktopicon; Check: WantsDesktopIcon

[Registry]
; Not in a silent run, as an update from inside BACKCORD is: Setup ticks the
; first install's tasks again, which would undo turning it off in Settings.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "BACKCORD"; ValueData: """{app}\backcord.exe"" --background"; Tasks: startonsignin; Check: not WizardSilent
; Chosen here, it starts even if Task Manager had turned it off before.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"; ValueType: none; ValueName: "BACKCORD"; Flags: deletevalue dontcreatekey; Tasks: startonsignin; Check: not WizardSilent
; BACKCORD's own links open here; claiming Discord's stays the person's choice.
Root: HKCU; Subkey: "Software\Classes\backcord"; ValueType: string; ValueName: ""; ValueData: "URL:BACKCORD Protocol"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\backcord"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\backcord\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\backcord.exe"",0"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\backcord\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\backcord.exe"" --open-link ""%1"""; Flags: uninsdeletekey
; Settings keeps the app discord:// links opened before claiming them here;
; uninstalling gives them back (below) and drops what was kept.
Root: HKCU; Subkey: "Software\BACKCORD"; Flags: uninsdeletekeyifempty dontcreatekey
Root: HKCU; Subkey: "Software\BACKCORD\DiscordProtocol"; Flags: uninsdeletekey dontcreatekey
; Each start registers BACKCORD's name and icon for its notifications
; (src/notify.rs); uninstalling forgets them.
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\io.github.spike848.BACKCORD"; Flags: uninsdeletekey dontcreatekey
; Uninstalling stops starting at sign-in, however it was turned on.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "BACKCORD"; Flags: uninsdeletevalue dontcreatekey
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"; ValueType: none; ValueName: "BACKCORD"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\backcord.exe"; Description: "{cm:LaunchProgram,BACKCORD}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; The BACKCORD that runs from {app}, and no other, saves, leaves its call and
; quits first (src/uninstall.rs): a program that runs can't be deleted. In a
; damaged install with no program there's nothing to run, and no warning.
Filename: "{app}\backcord.exe"; Parameters: "--close-installed"; Flags: runhidden waituntilterminated skipifdoesntexist; RunOnceId: "CloseInstalled"
; Before the files go: discord:// links open in the app that had them again,
; if Settings claimed them for this BACKCORD.
Filename: "{app}\backcord.exe"; Parameters: "--release-discord-links"; Flags: runhidden waituntilterminated skipifdoesntexist; RunOnceId: "ReleaseDiscordLinks"

[Code]
const
  InstalledKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{19FF8D53-8D7E-4E66-91BB-E2F5BE307E9A}_is1';
  KeptLinksKey = 'Software\BACKCORD\DiscordProtocol';
  DiscordKey = 'Software\Classes\discord';
  DiscordCommandKey = 'Software\Classes\discord\shell\open\command';

var
  Upgrading, DeleteData: Boolean;
  HadCommand, PreviousCommand, HadUrlProtocol: String;

function InitializeSetup: Boolean;
begin
  Upgrading := RegKeyExists(HKEY_CURRENT_USER, InstalledKey);
  Result := True;
end;

{ Whether an earlier Setup put BACKCORD in this folder. }
function OwnFolder: Boolean;
begin
  Result := FileExists(ExpandConstant('{app}\unins000.exe')) and
    FileExists(ExpandConstant('{app}\THIRD-PARTY.json'));
end;

{ An update from inside BACKCORD is silent and ticks the first install's tasks
  again: it used to put back a desktop shortcut the person had deleted. }
function WantsDesktopIcon: Boolean;
begin
  Result := not (WizardSilent and Upgrading) or
    FileExists(ExpandConstant('{autodesktop}\BACKCORD.lnk'));
end;

function UsualData: String;
begin
  Result := ExpandConstant('{localappdata}\Spike848\BACKCORD');
end;

{ The data folder "Make portable" put beside this program. }
function PortableData: String;
begin
  Result := ExpandConstant('{app}\BACKCORD-data');
end;

{ /DELETEDATA=1 answers yes for a silent run, which otherwise keeps the data. }
function AskedToDelete: Boolean;
var
  I: Integer;
  Question: String;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/DELETEDATA=1') = 0 then
      Result := True;
  if Result or UninstallSilent then
    Exit;
  if DirExists(UsualData) or DirExists(PortableData) then
  begin
    Question := CustomMessage('DeleteData');
    { ForgetLogins needs the program: said before the answer, not after. }
    if not FileExists(ExpandConstant('{app}\backcord.exe')) then
      Question := Question + #13#10#13#10 + CustomMessage('LoginsStay');
    Result := SuppressibleMsgBox(Question, mbConfirmation,
      MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES;
  end;
end;

{ BACKCORD's own "Reset everything" (reset_if_asked in backcord-core): with this
  file in its data folder, its next start empties the folder and forgets the
  logins Credential Manager holds, which deleting files alone would leave. }
procedure ForgetLogins;
var
  Exe, Data: String;
  Code: Integer;
begin
  Exe := ExpandConstant('{app}\backcord.exe');
  if not FileExists(Exe) then
    Exit;
  Data := PortableData;
  if not DirExists(Data) then
    Data := UsualData + '\data';
  Exec(Exe, '--close-installed', '', SW_HIDE, ewWaitUntilTerminated, Code);
  if ForceDirectories(Data) and SaveStringToFile(Data + '\reset-everything', 'asked', False) then
    Exec(Exe, '--version', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

{ --release-discord-links gives discord:// links back; where the program is
  missing or broken they still name it, and this does the same. }
procedure GiveLinksBack;
var
  Command: String;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, DiscordCommandKey, '', Command) then
    Exit;
  if Pos(Lowercase(ExpandConstant('{app}\backcord.exe')), Lowercase(Command)) = 0 then
    Exit;
  if (HadCommand = '1') and (PreviousCommand <> '') then
  begin
    { %SystemRoot% and the like need their own type; %1 alone doesn't. }
    if Pos(':\', PreviousCommand) = 0 then
      RegWriteExpandStringValue(HKEY_CURRENT_USER, DiscordCommandKey, '', PreviousCommand)
    else
      RegWriteStringValue(HKEY_CURRENT_USER, DiscordCommandKey, '', PreviousCommand);
  end
  else
    RegDeleteValue(HKEY_CURRENT_USER, DiscordCommandKey, '');
  if HadUrlProtocol = '0' then
    RegDeleteValue(HKEY_CURRENT_USER, DiscordKey, 'URL Protocol');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    { Read now: the registry entries above delete them. }
    RegQueryStringValue(HKEY_CURRENT_USER, KeptLinksKey, 'HadCommand', HadCommand);
    RegQueryStringValue(HKEY_CURRENT_USER, KeptLinksKey, 'PreviousCommand', PreviousCommand);
    RegQueryStringValue(HKEY_CURRENT_USER, KeptLinksKey, 'HadUrlProtocol', HadUrlProtocol);
    DeleteData := AskedToDelete;
    if DeleteData then
    begin
      ForgetLogins;
      { Before the program's folder goes, which it would keep from going. }
      DelTree(PortableData, True, True, True);
    end;
  end;
  if CurUninstallStep = usPostUninstall then
  begin
    GiveLinksBack;
    { Downloaded updates and their logs. }
    DelTree(GetTempDir + 'backcord-update', True, True, True);
    if DeleteData then
    begin
      { Last, as each of the program's runs above writes its log there. }
      DelTree(UsualData, True, True, True);
      RemoveDir(ExpandConstant('{localappdata}\Spike848'));
    end;
  end;
end;
