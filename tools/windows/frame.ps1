# Checks that the main window comes back where it was, with the demo data and a throwaway state folder.
# Usage: frame.ps1 <music-party.exe built with --features shot>
param([Parameter(Mandatory)][string]$Exe, [string]$Out)
$ErrorActionPreference = "Stop"
$Exe = (Resolve-Path $Exe).Path
# SSH and service sessions have no desktop: run in the signed-in one through a temporary task
if ([Diagnostics.Process]::GetCurrentProcess().SessionId -eq 0) {
    $name = "music-party-frame-" + [guid]::NewGuid().ToString("N").Substring(0, 6); $log = "$env:TEMP\$name.txt"
    $act = New-ScheduledTaskAction -Execute "powershell.exe" -Argument "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File `"$PSCommandPath`" `"$Exe`" `"$log`""
    $who = New-ScheduledTaskPrincipal -UserId "$env:USERDOMAIN\$env:USERNAME" -LogonType Interactive -RunLevel Limited
    Register-ScheduledTask -TaskName $name -Action $act -Principal $who | Out-Null
    try {
        Start-ScheduledTask -TaskName $name
        for ($i = 0; $i -lt 140 -and -not ((Test-Path $log) -and (Select-String -Quiet "^done" $log)); $i++) { Start-Sleep -Milliseconds 500 }
        $text = Get-Content $log -ErrorAction SilentlyContinue; $text
    } finally { Stop-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue; Unregister-ScheduledTask -TaskName $name -Confirm:$false; Remove-Item $log -ErrorAction SilentlyContinue }
    if ($text -contains "done 0") { exit 0 } else { exit 1 }
}
function Say($t) { if ($Out) { Add-Content $Out $t } else { $t } }
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public static class W {
  public delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(Each f, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int t, bool r);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern int GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref P p);
  [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Rt, B; }
  [StructLayout(LayoutKind.Sequential)] public struct P { public int X, Y; }
  public static IntPtr Biggest(uint pid) {
    IntPtr best = IntPtr.Zero; int area = 0;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); R r; GetWindowRect(h, out r); int a = (r.Rt - r.L) * (r.B - r.T);
      if (p == pid && IsWindowVisible(h) && a > area) { best = h; area = a; } return true; }, IntPtr.Zero);
    return best;
  }
}
"@
[void][W]::SetProcessDPIAware()
$state = "$env:TEMP\music-party-frame-" + [guid]::NewGuid().ToString("N").Substring(0, 6)
$env:MP_DEMO = "1"; $env:MP_SILENT = "1"; $env:MP_PAGE = "room"; $env:MP_STATE = $state
$bad = 0
function Check($name, $ok) { if ($ok) { Say "ok    $name" } else { Say "FAIL  $name"; $script:bad++ } }
function Open {
    $script:app = Start-Process $Exe -PassThru; $script:win = $null
    for ($i = 0; $i -lt 40 -and -not $script:win; $i++) { Start-Sleep -Milliseconds 250; $h = [W]::Biggest($app.Id); if ($h -ne [IntPtr]::Zero) { $script:win = $h } }
    if (-not $script:win) { throw "no window" }
    Start-Sleep -Milliseconds 1500
}
function Rect { $r = New-Object W+R; [void][W]::GetWindowRect($win, [ref]$r); "$($r.L),$($r.T),$($r.Rt),$($r.B)" }
function Shut { [void][W]::PostMessage($win, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); if (-not $app.WaitForExit(6000)) { $app.Kill(); Say "      had to be killed" } }
try {
    Open; $home1 = Rect; Say "      first run $home1"
    [void][W]::MoveWindow($win, 50, 60, 1000, 800, $true); Start-Sleep -Milliseconds 400; Shut
    Open; Check "off by default: opens in the middle, writes nothing" ((Rect) -eq $home1 -and -not (Test-Path "$state\window.json")); Shut
    [void](New-Item -ItemType Directory -Force $state); [IO.File]::WriteAllText("$state\prefs.json", '{"place":true}')
    Open
    [void][W]::MoveWindow($win, 137, 91, 1111, 903, $true); Start-Sleep -Milliseconds 400; $want = Rect; Shut
    Open; $got = Rect; Check "same place and size: $want / $got" ($got -eq $want)
    [void][W]::ShowWindow($win, 3); Start-Sleep -Milliseconds 500; Shut
    Open; Check "still maximized" ([W]::IsZoomed($win))
    [void][W]::ShowWindow($win, 9); Start-Sleep -Milliseconds 500; $got = Rect; Check "restores to the earlier size: $got" ($got -eq $want)
    [void][W]::ShowWindow($win, 6); Start-Sleep -Milliseconds 500; Shut
    Open; $got = Rect; Check "closed while minimized: $got" ($got -eq $want -and -not [W]::IsIconic($win))
    [void][W]::ShowWindow($win, 3); Start-Sleep -Milliseconds 500; [void][W]::ShowWindow($win, 6); Start-Sleep -Milliseconds 500; Shut
    Open; Check "minimized from maximized" ([W]::IsZoomed($win)); [void][W]::ShowWindow($win, 9); Start-Sleep -Milliseconds 300
    [void][W]::MoveWindow($win, 211, 120, 1003, 877, $true); Start-Sleep -Milliseconds 6000; $want = Rect; $app.Kill(); $app.WaitForExit()
    Open; $got = Rect; Check "killed, not closed: $want / $got" ($got -eq $want); Shut
    Set-Content "$state\window.json" '{"at":[-9000,200,900,700],"full":false}'
    Open; $got = Rect; Check "screen gone, back on the main one: $got" ([int]$got.Split(",")[0] -ge 0); Shut
    # Started into the tray: nothing is recorded while hidden, and the window opens where it was
    $env:MP_ACCOUNT = "frame"
    foreach ($full in "false", "true") {
        $note = "{`"at`":[300.0,160.0,1000.0,800.0],`"full`":$full}"; [IO.File]::WriteAllText("$state\window.json", $note)
        $app = Start-Process $Exe "--tray" -PassThru; Start-Sleep -Milliseconds 6500
        Check "hidden in the tray, record untouched" ([W]::Biggest($app.Id) -eq [IntPtr]::Zero -and [IO.File]::ReadAllText("$state\window.json") -eq $note)
        [void][W]::PostMessage([W]::FindWindow("music-party-tray-frame", [NullString]::Value), 0x8002, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep -Milliseconds 1500
        $win = [W]::Biggest($app.Id); $zoomed = [W]::IsZoomed($win)
        if ($zoomed) { [void][W]::ShowWindow($win, 9); Start-Sleep -Milliseconds 500 }
        $got = Rect; Check "called out of the tray, maximized $zoomed, $got" ("$zoomed" -eq $full -and $got -eq "292,156,1308,964")
        $app.Kill(); $app.WaitForExit()
    }
} catch { Say "FAIL  $_"; $bad++ } finally {
    if ($app -and -not $app.HasExited) { $app.Kill() }
    Remove-Item $state -Recurse -ErrorAction SilentlyContinue
    Say "done $bad"
}
exit $bad
