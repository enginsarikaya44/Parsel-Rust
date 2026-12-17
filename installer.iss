; Parsel (Rust) kurulum betiği — Inno Setup 6
#define AppName "Parsel"
; Sürüm build.bat tarafından /DAppVersion=... ile verilir; elle derlerken bu varsayılan kullanılır
#ifndef AppVersion
  #define AppVersion "1.2.4"
#endif
#define AppExe "parsel.exe"

[Setup]
AppId={{6E1B6A57-2C4B-4E0E-9F5B-7A1C1D2E5A12}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=Parsel
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=Output
OutputBaseFilename=Parsel-Setup-{#AppVersion}
SetupIconFile=resources\parsel.ico
UninstallDisplayIcon={app}\{#AppExe}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesEnvironment=yes

[Languages]
Name: "turkish"; MessagesFile: "compiler:Languages\Turkish.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "addpath"; Description: "parsel-cli komutunu PATH'e ekle (yapay zekâ ajanları için)"; GroupDescription: "Komut satırı:"

[Files]
Source: "dist\parsel.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\parsel-cli.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "docs\SKILL.md"; DestDir: "{app}\docs"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{group}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}"; Check: NeedsAddPath(ExpandConstant('{app}')); Tasks: addpath

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
; otomatik güncelleme sessiz kurar; bittiğinde Parsel'i yeniden başlat
Filename: "{app}\{#AppExe}"; Parameters: "--updated"; Flags: nowait; Check: WizardSilent

[UninstallRun]
Filename: "{app}\parsel-cli.exe"; Parameters: "app.quit"; Flags: runhidden waituntilterminated; RunOnceId: "QuitParsel"
Filename: "{app}\{#AppExe}"; Parameters: "--restore-icons --uninstall"; Flags: runhidden waituntilterminated; RunOnceId: "RestoreIcons"
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM {#AppExe}"; Flags: runhidden; RunOnceId: "KillParsel"

[UninstallDelete]
Type: filesandordirs; Name: "{app}"

[Code]
function NeedsAddPath(Param: string): boolean;
var
  OrigPath: string;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', OrigPath) then
  begin
    Result := True;
    exit;
  end;
  Result := Pos(';' + Uppercase(Param) + ';', ';' + Uppercase(OrigPath) + ';') = 0;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  P: string;
  I: Integer;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    if RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', P) then
    begin
      I := Pos(';' + Uppercase(ExpandConstant('{app}')), Uppercase(P));
      if I > 0 then
      begin
        Delete(P, I, Length(ExpandConstant('{app}')) + 1);
        RegWriteExpandStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', P);
      end;
    end;
  end;
end;
