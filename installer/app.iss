; Plantilla de Inno Setup 6 para runew7.
; No editar a mano: scripts/make-installer.ps1 rellena los marcadores @@...@@.
; Los marcadores usan @@ para no chocar con las constantes {autopf}, {app}, etc.

#define MyAppName "@@NAME@@"
#define MyAppVersion "@@VERSION@@"
#define MyAppPublisher "@@PUBLISHER@@"
#define MyAppExeName "@@EXE@@"
@@ICON_DEF@@

[Setup]
AppId=@@APPID@@
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
@@SETUP_ICON_LINE@@
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; lowest por defecto; el instalador permite subir a admin desde el dialogo o la linea de comandos.
PrivilegesRequired=@@PRIVILEGES@@
PrivilegesRequiredOverridesAllowed=dialog commandline
OutputDir=@@OUTPUTDIR@@
OutputBaseFilename=@@OUTPUTBASE@@

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "startupicon"; Description: "Iniciar {#MyAppName} con Windows"; Flags: unchecked
Name: "desktopicon"; Description: "Crear un acceso directo en el escritorio"; Flags: unchecked

[Files]
; Se instala todo lo que hay en la carpeta del exe (exe, dll y datos).
Source: "@@APPDIR@@\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"@@ICON_PARAM@@
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon@@ICON_PARAM@@
Name: "{userstartup}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: startupicon@@ICON_PARAM@@
