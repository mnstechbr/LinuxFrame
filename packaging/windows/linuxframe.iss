; LinuxFrame installer for Windows. Built by .github/workflows/windows.yml:
;   iscc /DVersion=0.1.11 /DSource=<folder with LinuxFrame.exe, DLLs and tessdata> linuxframe.iss

#ifndef Version
  #define Version "0.0.0"
#endif

[Setup]
AppId={{6F3B9E2A-2C41-4D8E-9A7B-1F0C5E3D2A10}
AppName=LinuxFrame
AppVersion={#Version}
AppPublisher=mnstechbr
AppPublisherURL=https://github.com/mnstechbr/LinuxFrame
DefaultDirName={localappdata}\Programs\LinuxFrame
DefaultGroupName=LinuxFrame
DisableProgramGroupPage=yes
; No admin rights: installs for the current user only.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputBaseFilename=LinuxFrame-Setup-{#Version}
OutputDir=.
SetupIconFile=linuxframe.ico
UninstallDisplayIcon={app}\linuxframe.ico
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
; The app reopens from [Run]; a second restart would only show the running one.
RestartApplications=no

[Languages]
Name: "pt"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#Source}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs
Source: "linuxframe.ico"; DestDir: "{app}"

[Icons]
Name: "{group}\LinuxFrame"; Filename: "{app}\linuxframe.exe"; IconFilename: "{app}\linuxframe.ico"
Name: "{autodesktop}\LinuxFrame"; Filename: "{app}\linuxframe.exe"; IconFilename: "{app}\linuxframe.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\linuxframe.exe"; Description: "{cm:LaunchProgram,LinuxFrame}"; Flags: nowait postinstall
