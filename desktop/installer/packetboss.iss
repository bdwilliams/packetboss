; PacketBoss Windows installer (Inno Setup 6)
; Built by desktop/installer/build-installer.ps1

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir ".."
#endif
#ifndef DesktopDir
  #define DesktopDir ".."
#endif
#ifndef OutputDir
  #define OutputDir ".."
#endif

[Setup]
AppId={{8F3A2C1E-9B74-4D2A-A6E1-51PACKETBOSS}}
AppName=PacketBoss
AppVersion={#AppVersion}
AppPublisher=Brian Williams
AppPublisherURL=https://github.com/bdwilliams/packetboss
AppSupportURL=https://github.com/bdwilliams/packetboss/issues
DefaultDirName={autopf}\PacketBoss
DefaultGroupName=PacketBoss
DisableProgramGroupPage=yes
OutputDir={#OutputDir}
OutputBaseFilename=PacketBoss-{#AppVersion}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\PacketBoss.exe
SetupIconFile={#DesktopDir}\assets\packetboss.ico
LicenseFile={#DesktopDir}\..\LICENSE
InfoBeforeFile={#DesktopDir}\installer\readme-before.txt
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Additional icons:"; Flags: unchecked

[Files]
Source: "{#SourceDir}\PacketBoss.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{group}\PacketBoss"; Filename: "{app}\PacketBoss.exe"
Name: "{autodesktop}\PacketBoss"; Filename: "{app}\PacketBoss.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\PacketBoss.exe"; Description: "Launch PacketBoss"; Flags: nowait postinstall skipifsilent
