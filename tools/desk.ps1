# 在当前登录的桌面会话里运行 shot.ps1（SSH 会话没有桌面）。临时任务用完即删，普通权限。
param([string]$Cmds, [string]$Size = "1360x860", [int]$Wait = 40)
$name = "music-party-shot-" + [guid]::NewGuid().ToString("N").Substring(0, 6)
$arg = "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File `"$PSScriptRoot\shot.ps1`" `"$Cmds`" $Size"
$act = New-ScheduledTaskAction -Execute "powershell.exe" -Argument $arg
$who = New-ScheduledTaskPrincipal -UserId "$env:USERDOMAIN\$env:USERNAME" -LogonType Interactive -RunLevel Limited
Register-ScheduledTask -TaskName $name -Action $act -Principal $who | Out-Null
try {
  Start-ScheduledTask -TaskName $name
  Start-Sleep 2
  $end = (Get-Date).AddSeconds($Wait)
  while ((Get-ScheduledTask -TaskName $name).State -eq "Running" -and (Get-Date) -lt $end) { Start-Sleep -Milliseconds 400 }
  $i = Get-ScheduledTaskInfo -TaskName $name
  "state {0} result 0x{1:X} last {2}" -f (Get-ScheduledTask -TaskName $name).State, $i.LastTaskResult, $i.LastRunTime
} finally {
  Stop-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue
  Unregister-ScheduledTask -TaskName $name -Confirm:$false
}
