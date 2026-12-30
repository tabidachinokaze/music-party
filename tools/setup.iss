; 安装包。由 tools/pack.ps1 调用，版本号取自 Cargo.toml
; 只装给当前用户，不需要管理员
#ifndef PartyVer
  #define PartyVer "0.0.0"
#endif
; Electron 版（Music Party 0.x）的卸载项
#ifndef OldKey
  #define OldKey "1ac38893-073a-5b36-b56a-7d6448c82b16"
#endif

[Setup]
AppId={{6D1C7E52-3B0B-4C0E-9B7E-5A1D0F6C2E94}
AppName={cm:Name}
AppVersion={#PartyVer}
AppVerName={cm:Name} {#PartyVer}
VersionInfoVersion={#PartyVer}
VersionInfoDescription=一起听 Music Party
DefaultDirName={localappdata}\Programs\music-party
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; 界面用到的 icuuc.dll 从 1903 起才有
MinVersion=10.0.18362
OutputDir=..\dist
; 沿用 Electron 版的文件名
OutputBaseFilename=music-party-{#PartyVer}-win-x64
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\music-party.exe
UninstallDisplayName={cm:Name}
WizardStyle=modern dynamic
Compression=lzma2/max
SolidCompression=yes
; 收在托盘的程序收到系统的关闭消息不会退出，下面自己请它退
CloseApplications=no

[Languages]
; 跟随系统语言，都对不上就用第一个。更新时沿用上次的，快捷方式的名字不会变
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "zh"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
Name: "zht"; MessagesFile: "compiler:Languages\ChineseTraditional.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"

[CustomMessages]
en.Name=Music Party
zh.Name=一起听
zht.Name=一起聽
ja.Name=Music Party
en.Running=Music Party is running. Setup will close it first: the music stops, and you leave the room you’re in.
zh.Running=一起听正在运行。继续安装会先退出它，正在放的歌会停，也会离开现在的房间。
zht.Running=一起聽正在執行。繼續安裝會先退出它，正在放的歌會停，也會離開現在的房間。
ja.Running=Music Party が実行中です。続けるとアプリを終了します。再生が止まり、ルームからも退出します。
en.Kept=Nothing was installed. Close Music Party and try again.
zh.Kept=没有安装。退出一起听以后再来。
zht.Kept=沒有安裝。退出一起聽以後再來。
ja.Kept=インストールしませんでした。Music Party を終了してからもう一度お試しください。
en.Stuck=Music Party hasn’t closed yet. Right-click its tray icon, choose Quit, then try again.
zh.Stuck=一起听还没有退出。请在托盘图标上点右键选“退出”，再试一次。
zht.Stuck=一起聽還沒有退出。請在系統匣圖示上點右鍵選「退出」，再試一次。
ja.Stuck=Music Party がまだ終了していません。トレイアイコンを右クリックして終了し、もう一度お試しください。
en.Removing=Music Party is running. Uninstalling will close it first.
zh.Removing=一起听正在运行。继续卸载会先退出它。
zht.Removing=一起聽正在執行。繼續解除安裝會先退出它。
ja.Removing=Music Party が実行中です。続けるとアプリを終了します。
en.Old=Removing the previous version…
zh.Old=正在卸载旧版本…
zht.Old=正在解除安裝舊版本…
ja.Old=以前のバージョンを削除しています…

[Tasks]
Name: "desktop"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "..\target\release\music-party.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; DestName: "THIRD_PARTY_NOTICES.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{cm:Name}"; Filename: "{app}\music-party.exe"
Name: "{autodesktop}\{cm:Name}"; Filename: "{app}\music-party.exe"; Tasks: desktop

[Run]
Filename: "{app}\music-party.exe"; Description: "{cm:LaunchProgram,{cm:Name}}"; Flags: nowait postinstall skipifsilent
; 从程序里点的更新，装完自己打开
Filename: "{app}\music-party.exe"; Flags: nowait skipifnotsilent; Check: Relaunch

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
  if (Open <> 0) and (SuppressibleMsgBox(CustomMessage('Running'), mbConfirmation, MB_OKCANCEL, IDOK) <> IDOK) then
    Result := CustomMessage('Kept')
  else if not Leave(ExpandConstant('{app}\music-party.exe')) then
    Result := CustomMessage('Stuck');
end;

function Relaunch: Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;

{ 装好以后卸掉 Electron 版。它的登录和设置留在 %APPDATA%\Music Party，不动 }
procedure DropOld;
var
  Key, Name, Cmd, Exe, Desk, Menu: String;
  HadDesk: Boolean;
  Code, N: Integer;
begin
  Key := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#OldKey}';
  if not RegQueryStringValue(HKCU, Key, 'DisplayName', Name) or (Pos('Music Party', Name) <> 1) then Exit;
  if not RegQueryStringValue(HKCU, Key, 'UninstallString', Cmd) then Exit;
  { 形如 "…\Uninstall Music Party.exe" /currentuser }
  if Copy(Cmd, 1, 1) <> '"' then Exit;
  Delete(Cmd, 1, 1);
  Exe := Copy(Cmd, 1, Pos('"', Cmd) - 1);
  if CompareText(ExtractFileName(Exe), 'Uninstall Music Party.exe') <> 0 then Exit;
  if not FileExists(Exe) then
  begin
    { 文件早就没了，只剩“已安装的应用”里点不动的一行 }
    Log('Electron version is already gone, dropping its entry');
    if not DirExists(ExtractFileDir(Exe)) then RegDeleteKeyIncludingSubkeys(HKCU, Key);
    Exit;
  end;
  WizardForm.StatusLabel.Caption := CustomMessage('Old');
  Desk := ExpandConstant('{autodesktop}\');
  Menu := ExpandConstant('{autoprograms}\');
  HadDesk := FileExists(Desk + 'Music Party.lnk');
  { 起始目录不写的话会是它自己的文件夹，占着就删不掉 }
  if not Exec(Exe, '/currentuser /S', ExpandConstant('{sys}'), SW_HIDE, ewWaitUntilTerminated, Code) then
  begin
    Log('Could not start the Electron uninstaller');
    Exit;
  end;
  { 它把自己复制到临时目录再干活，马上就返回，看卸载项没了才算完 }
  for N := 1 to 150 do
  begin
    if not RegKeyExists(HKCU, Key) and not FileExists(Exe) then Break;
    Sleep(200);
  end;
  if RegKeyExists(HKCU, Key) then Log('Electron version is still there') else Log('Electron version removed');
  { 两边的快捷方式可能同名，被它一起删掉的补回来；原来桌面上有的也留一个 }
  Name := CustomMessage('Name');
  if not FileExists(Menu + Name + '.lnk') then
    CreateShellLink(Menu + Name + '.lnk', '', ExpandConstant('{app}\music-party.exe'), '', ExpandConstant('{app}'), '', 0, SW_SHOWNORMAL);
  if (HadDesk or WizardIsTaskSelected('desktop')) and not FileExists(Desk + Name + '.lnk') then
  begin
    CreateShellLink(Desk + Name + '.lnk', '', ExpandConstant('{app}\music-party.exe'), '', ExpandConstant('{app}'), '', 0, SW_SHOWNORMAL);
    SaveStringToFile(ExpandConstant('{app}\desktop-link'), '', False);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then DropOld;
end;

{ 补上的桌面快捷方式不在卸载记录里，记过的才自己删 }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Mark: String;
begin
  Mark := ExpandConstant('{app}\desktop-link');
  if (CurUninstallStep = usUninstall) and FileExists(Mark) then
  begin
    DeleteFile(ExpandConstant('{autodesktop}\') + CustomMessage('Name') + '.lnk');
    DeleteFile(Mark);
  end;
end;

function InitializeUninstall: Boolean;
begin
  Result := (Open = 0) or (SuppressibleMsgBox(CustomMessage('Removing'), mbConfirmation, MB_OKCANCEL, IDOK) = IDOK);
  if Result and not Leave(ExpandConstant('{app}\music-party.exe')) then
  begin
    SuppressibleMsgBox(CustomMessage('Stuck'), mbError, MB_OK, IDOK);
    Result := False;
  end;
end;
