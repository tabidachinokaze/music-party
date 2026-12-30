# 界面核对：用演示数据（不联网、不出声）运行程序，按命令文件操作并截图
# 用法：tools/shot.ps1 <命令文件> <宽x高>
param([string]$Cmds, [string]$Size = "1360x860")
$env:MP_DEMO = "1"; $env:MP_WALL = "$(Split-Path $PSScriptRoot)\probe-out\wall-test.jpg"; $env:MP_SILENT = "1"; $env:MP_UPDATE = "http://127.0.0.1:18765"
$env:GPUI_KIT_DRIVER = "stdin"; $env:GPUI_KIT_DRIVER_SIZE = $Size
$root = Split-Path $PSScriptRoot
# 命令文件首行可写 `#页名 状态…`，传给程序的 MP_PAGE
$lines = Get-Content -Encoding UTF8 "$root\$Cmds"
if ($lines[0].StartsWith("#")) { $env:MP_PAGE = $lines[0].Substring(1); $lines = $lines[1..($lines.Count - 1)] }
$in = "$env:TEMP\mp-shot.in"; [IO.File]::WriteAllLines($in, $lines)
cmd /c "`"$root\target\debug\music-party.exe`" < `"$in`" > `"$env:TEMP\mp-shot.log`" 2>&1"
"exit $LASTEXITCODE size $Size cmds $Cmds" | Out-File "$env:TEMP\mp-shot.txt"
exit $LASTEXITCODE
