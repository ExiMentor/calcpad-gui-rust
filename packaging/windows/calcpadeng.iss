; Inno Setup script for the CalcpadEng Windows installer (built by
; .github/workflows/release.yml from the same files as the portable ZIP).
#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\build\windows\CalcpadEng"
#endif

[Setup]
AppId={{6B3C2E51-9C1F-4E2B-9D57-CA1C9A1E5E60}
AppName=CalcpadEng
AppVersion={#AppVersion}
AppPublisher=ExiMentor
AppPublisherURL=https://github.com/ExiMentor/calcpad-gui-rust
DefaultDirName={autopf}\CalcpadEng
DefaultGroupName=CalcpadEng
PrivilegesRequiredOverridesAllowed=dialog
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile={#SourceDir}\licenses\LICENSE-CalcpadEng.txt
SetupIconFile=..\..\assets\calcpadeng.ico
UninstallDisplayIcon={app}\calcpad-eng.exe
OutputBaseFilename=CalcpadEng-{#AppVersion}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "cpdassoc"; Description: "Open .cpd worksheets with CalcpadEng"; GroupDescription: "File types:"

[Files]
; The portable data folder is left out: installed copies keep their settings in the user profile.
Source: "{#SourceDir}\*"; DestDir: "{app}"; Excludes: "data,data\*"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{group}\CalcpadEng"; Filename: "{app}\calcpad-eng.exe"
Name: "{group}\Uninstall CalcpadEng"; Filename: "{uninstallexe}"
Name: "{autodesktop}\CalcpadEng"; Filename: "{app}\calcpad-eng.exe"; Tasks: desktopicon

[Registry]
Root: HKA; Subkey: "Software\Classes\.cpd\OpenWithProgids"; ValueType: string; ValueName: "CalcpadEng.cpd"; ValueData: ""; Flags: uninsdeletevalue; Tasks: cpdassoc
Root: HKA; Subkey: "Software\Classes\CalcpadEng.cpd"; ValueType: string; ValueName: ""; ValueData: "Calcpad worksheet"; Flags: uninsdeletekey; Tasks: cpdassoc
Root: HKA; Subkey: "Software\Classes\CalcpadEng.cpd\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\calcpad-eng.exe,0"; Tasks: cpdassoc
Root: HKA; Subkey: "Software\Classes\CalcpadEng.cpd\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\calcpad-eng.exe"" ""%1"""; Tasks: cpdassoc

[Run]
Filename: "{app}\calcpad-eng.exe"; Description: "{cm:LaunchProgram,CalcpadEng}"; Flags: nowait postinstall skipifsilent
