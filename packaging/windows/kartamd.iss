; Windows installer for KartaMD (Inno Setup 6).
;
; Built by CI next to the portable exe, after `cargo build --release`:
;   iscc /DVersion=0.1.25 packaging\windows\kartamd.iss   -> dist\kartamd-v0.1.25-windows-x64-setup.exe
;
; Installs for the current user by default (no admin prompt), into
; %LOCALAPPDATA%\Programs\KartaMD; "Install for all users" puts it in Program Files.
; The in-app updater recognises an installed copy by the uninstaller next to kartamd.exe
; and updates it by running the newer setup with /SILENT /RELAUNCH=1.

#ifndef Version
  #define Version "0.0.0"
#endif
#ifndef Source
  #define Source "..\..\target\release\kartamd.exe"
#endif
#ifndef Output
  #define Output "..\..\dist"
#endif

[Setup]
; Never change AppId: it's how Windows matches upgrades and the uninstaller.
AppId={{7E4C9A12-8B3F-4D61-A5E2-91C4F0B7D382}
AppName=KartaMD
AppVersion={#Version}
AppVerName=KartaMD {#Version}
AppPublisher=nayosx
AppPublisherURL=https://github.com/nayosx/kartamd
AppSupportURL=https://github.com/nayosx/kartamd/issues
AppUpdatesURL=https://github.com/nayosx/kartamd/releases
VersionInfoVersion={#Version}
VersionInfoProductName=KartaMD
DefaultDirName={autopf}\KartaMD
DefaultGroupName=KartaMD
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
WizardStyle=modern
SetupIconFile=..\icons\kartamd.ico
UninstallDisplayIcon={app}\kartamd.exe
UninstallDisplayName=KartaMD
CloseApplications=yes
RestartApplications=no
Compression=lzma2/max
SolidCompression=yes
OutputDir={#Output}
OutputBaseFilename=kartamd-v{#Version}-windows-x64-setup

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Source}"; DestDir: "{app}"; DestName: "kartamd.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\KartaMD"; Filename: "{app}\kartamd.exe"; AppUserModelID: "io.github.nayosx.KartaMD"
Name: "{autodesktop}\KartaMD"; Filename: "{app}\kartamd.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\kartamd.exe"; Description: "{cm:LaunchProgram,KartaMD}"; Flags: nowait postinstall skipifsilent runasoriginaluser
; After an in-app update (silent), start KartaMD again.
Filename: "{app}\kartamd.exe"; Flags: nowait runasoriginaluser; Check: Relaunch

[UninstallDelete]
; Left behind by an update that replaced the exe while it was running.
Type: files; Name: "{app}\kartamd.exe.old"
Type: files; Name: "{app}\kartamd.exe.new"

[Code]
function Relaunch: Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;
