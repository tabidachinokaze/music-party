# 依赖缓存放在 D 盘，避免占用 C 盘
$env:CARGO_HOME = "D:/kaze/music-party/.cargo-home"
cargo @args 2>&1 | ForEach-Object { "$_" }
exit $LASTEXITCODE
