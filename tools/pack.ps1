# 编正式版并打成安装包，放在 dist。需要 Inno Setup 7（jrsoftware.org）
# 用法：tools/pack.ps1；加 -Skip 表示正式版已经编好，只打包
param([switch]$Skip)
$root = Split-Path $PSScriptRoot
$iscc = "$env:LOCALAPPDATA\Programs", $env:ProgramFiles, ${env:ProgramFiles(x86)} | ForEach-Object { "$_\Inno Setup 7\ISCC.exe" } | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { "没有找到 Inno Setup 7"; exit 1 }
$ver = ([regex]'(?m)^version = "([^"]+)"').Match((Get-Content -Raw "$root\Cargo.toml")).Groups[1].Value
if (-not $Skip) {
    & "$PSScriptRoot\build.ps1" build --release --bin music-party --message-format short
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
}
& $iscc /Qp "/DPartyVer=$ver" "$PSScriptRoot\setup.iss"
if ($LASTEXITCODE) { exit $LASTEXITCODE }
Get-Item "$root\dist\music-party-$ver-win-x64.exe" | Select-Object Name, Length, LastWriteTime | Format-Table
