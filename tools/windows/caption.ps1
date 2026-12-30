# Checks the title bar on Windows with the same messages a real mouse sends; the pointer is not moved.
# Usage: caption.ps1 <music-party.exe built with --features shot>
param([Parameter(Mandatory)][string]$Exe, [string]$Out)
$ErrorActionPreference = "Stop"
$Exe = (Resolve-Path $Exe).Path
# SSH and service sessions have no desktop: run in the signed-in one through a temporary task
if ([Diagnostics.Process]::GetCurrentProcess().SessionId -eq 0) {
    $name = "music-party-caption-" + [guid]::NewGuid().ToString("N").Substring(0, 6); $log = "$env:TEMP\$name.txt"
    $act = New-ScheduledTaskAction -Execute "powershell.exe" -Argument "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File `"$PSCommandPath`" `"$Exe`" `"$log`""
    $who = New-ScheduledTaskPrincipal -UserId "$env:USERDOMAIN\$env:USERNAME" -LogonType Interactive -RunLevel Limited
    Register-ScheduledTask -TaskName $name -Action $act -Principal $who | Out-Null
    try {
        Start-ScheduledTask -TaskName $name
        for ($i = 0; $i -lt 60 -and -not ((Test-Path $log) -and (Select-String -Quiet "^done" $log)); $i++) { Start-Sleep -Milliseconds 500 }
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
$env:MP_DEMO = "1"; $env:MP_SILENT = "1"; $env:MP_PAGE = "room"
$app = Start-Process $Exe -PassThru
$bad = 0
function Check($name, $ok) { if ($ok) { Say "ok    $name" } else { Say "FAIL  $name"; $script:bad++ } }
# From the right edge: close 48, maximize 42, minimize 42
function Press($fromRight, $code) {
    $c = New-Object W+R; [void][W]::GetClientRect($win, [ref]$c)
    $z = [W]::GetDpiForWindow($win) / 96
    $p = New-Object W+P; $p.X = $c.Rt - [int]($fromRight * $z); $p.Y = [int](18 * $z); [void][W]::ClientToScreen($win, [ref]$p)
    $l = [IntPtr]((($p.Y -band 0xFFFF) -shl 16) -bor ($p.X -band 0xFFFF))
    [void][W]::PostMessage($win, 0xA0, [IntPtr]$code, $l); Start-Sleep -Milliseconds 300
    $hit = [W]::SendMessage($win, 0x84, [IntPtr]::Zero, $l)
    [void][W]::PostMessage($win, 0xA1, [IntPtr]$code, $l); Start-Sleep -Milliseconds 80
    [void][W]::PostMessage($win, 0xA2, [IntPtr]$code, $l); Start-Sleep -Milliseconds 900
    Say "      hit test $hit, expected $code"
}
try {
    for ($i = 0; $i -lt 24 -and -not $win; $i++) { Start-Sleep -Milliseconds 500; $h = [W]::Biggest($app.Id); if ($h -ne [IntPtr]::Zero) { $win = $h } }
    if (-not $win) { throw "no window" }
    Start-Sleep 3
    Press 69 9;  Check "maximize" ([W]::IsZoomed($win))
    Press 69 9;  Check "restore" (-not [W]::IsZoomed($win))
    Press 111 8; Check "minimize" ([W]::IsIconic($win))
    [void][W]::ShowWindow($win, 9); Start-Sleep 1
    Press 27 20; Check "close" ($app.HasExited -or -not [W]::IsWindowVisible($win))
} catch { Say "$_"; $bad++ } finally { if (-not $app.HasExited) { $app.Kill() } }
Say "done $bad"
exit $bad
