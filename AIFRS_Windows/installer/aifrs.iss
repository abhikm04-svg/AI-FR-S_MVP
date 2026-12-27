; setup.exe for AIFRS: installs for the current user, without administrator rights.
#define AppVersion "0.2.0"

[Setup]
AppId={{5B7C2E4A-9D13-4F0B-8A6E-2C1F7B9D4E33}
AppName=AIFRS
AppVersion={#AppVersion}
AppPublisher=FinAgents India contributors
DefaultDirName={autopf}\AIFRS
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir=..\dist
OutputBaseFilename=setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
LicenseFile=..\..\LICENSE
InfoBeforeFile=..\legal\DISCLAIMER.txt
UninstallDisplayIcon={app}\AIFRS.exe
SetupIconFile=..\app\AIFRS\aifrs.ico
CloseApplications=yes
; Setup and uninstall wait for AIFRS to be closed.
AppMutex=AIFRS-running

[Tasks]
Name: desktopicon; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "..\dist\app\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{autoprograms}\AIFRS"; Filename: "{app}\AIFRS.exe"
Name: "{autodesktop}\AIFRS"; Filename: "{app}\AIFRS.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\AIFRS.exe"; Description: "Start AIFRS"; Flags: nowait postinstall skipifsilent
