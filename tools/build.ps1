# 和 cargo 用法一样，依赖缓存放在项目里，不占用 C 盘
$env:CARGO_HOME = (Split-Path $PSScriptRoot).Replace("\", "/") + "/.cargo-home"
cargo @args 2>&1 | ForEach-Object { "$_" }
exit $LASTEXITCODE
