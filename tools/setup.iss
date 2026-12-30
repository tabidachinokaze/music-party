; 安装包。由 tools/pack.ps1 调用，版本号取自 Cargo.toml
; 只装给当前用户，不需要管理员
#ifndef PartyVer
  #define PartyVer "0.0.0"
#endif

[Setup]
AppId={{6D1C7E52-3B0B-4C0E-9B7E-5A1D0F6C2E94}
AppName=一起听
AppVersion={#PartyVer}
AppVerName=一起听 {#PartyVer}
VersionInfoVersion={#PartyVer}
VersionInfoDescription=一起听 安装程序
DefaultDirName={localappdata}\Programs\music-party
DefaultGroupName=一起听
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; 界面用到的 icuuc.dll 从 1903 起才有
MinVersion=10.0.18362
OutputDir=..\dist
OutputBaseFilename=music-party-{#PartyVer}-setup
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\music-party.exe
UninstallDisplayName=一起听
WizardStyle=modern dynamic
Compression=lzma2/max
SolidCompression=yes
; 收在托盘的程序收到系统的关闭消息不会退出，下面自己请它退
CloseApplications=no

[Languages]
Name: "zh"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"

[Tasks]
Name: "desktop"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "..\target\release\music-party.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\一起听"; Filename: "{app}\music-party.exe"
Name: "{autodesktop}\一起听"; Filename: "{app}\music-party.exe"; Tasks: desktop

[Run]
Filename: "{app}\music-party.exe"; Description: "{cm:LaunchProgram,一起听}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; 撤掉开机自启和邀请链接的登记。登录、听歌记录和缓存在 %LOCALAPPDATA%\music-party，不删
Filename: "{app}\music-party.exe"; Parameters: "--forget"; RunOnceId: "forget"

[Code]
const
  WM_COMMAND = $0111;
  { 托盘菜单里“退出”的编号，见 src/core/desk.rs }
  QUIT = 5;

function Open: HWND;
begin
  Result := FindWindowByClassName('music-party-tray');
end;

{ 文件还被占着就是没退干净 }
function Busy(const Exe: String): Boolean;
var
  F: TFileStream;
begin
  Result := False;
  if not FileExists(Exe) then Exit;
  try
    F := TFileStream.Create(Exe, fmOpenReadWrite or fmShareExclusive);
    F.Free;
  except
    Result := True;
  end;
end;

{ 请正在运行的退出，最多等 15 秒：在房间里或匹配中，要先离开 }
function Leave(const Exe: String): Boolean;
var
  N: Integer;
begin
  if Open <> 0 then PostMessage(Open, WM_COMMAND, QUIT, 0);
  for N := 1 to 75 do
  begin
    if (Open = 0) and not Busy(Exe) then Break;
    Sleep(200);
  end;
  Result := (Open = 0) and not Busy(Exe);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if (Open <> 0) and (SuppressibleMsgBox('一起听正在运行。继续安装会先退出它，正在放的歌会停，也会离开现在的房间。', mbConfirmation, MB_OKCANCEL, IDOK) <> IDOK) then
    Result := '没有安装。退出一起听以后再来。'
  else if not Leave(ExpandConstant('{app}\music-party.exe')) then
    Result := '一起听还没有退出。请在托盘图标上点右键选“退出”，再试一次。';
end;

function InitializeUninstall: Boolean;
begin
  Result := (Open = 0) or (SuppressibleMsgBox('一起听正在运行。继续卸载会先退出它。', mbConfirmation, MB_OKCANCEL, IDOK) = IDOK);
  if Result and not Leave(ExpandConstant('{app}\music-party.exe')) then
  begin
    SuppressibleMsgBox('一起听还没有退出。请在托盘图标上点右键选“退出”，再试一次。', mbError, MB_OK, IDOK);
    Result := False;
  end;
end;
