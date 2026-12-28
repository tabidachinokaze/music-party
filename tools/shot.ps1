# 界面核对：用演示数据（不联网、不出声）运行程序，按命令文件操作并截图
# 用法：tools/shot.ps1 <命令文件> <宽x高>
param([string]$Cmds, [string]$Size = "1360x860")
$env:MP_DEMO = "1"; $env:MP_SILENT = "1"
$env:GPUI_KIT_DRIVER = "stdin"; $env:GPUI_KIT_DRIVER_SIZE = $Size
$root = Split-Path $PSScriptRoot
cmd /c "`"$root\target\debug\music-party.exe`" < `"$root\$Cmds`" > `"$env:TEMP\mp-shot.log`" 2>&1"
"exit $LASTEXITCODE size $Size cmds $Cmds" | Out-File "$env:TEMP\mp-shot.txt"
exit $LASTEXITCODE
