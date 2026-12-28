# 一起听

第三方网易云音乐桌面播放器，重点是多人一起听。Rust + GPUI，Windows。与网易云音乐官方无关。

功能范围、界面规则和当前限制见 [docs/FEATURES.md](docs/FEATURES.md)，接口说明见 [docs/README.md](docs/README.md)。

## 编译

```powershell
./tools/build.ps1 build --release --bin music-party
```

程序在 `target/release/music-party.exe`。依赖缓存放在项目内的 `.cargo-home`，不占用 C 盘。

## 检查

```powershell
./tools/build.ps1 test --lib --features shot              # 单元测试，不联网
./tools/build.ps1 build --features shot                   # 带演示数据的检查版
./tools/shot.ps1 <命令文件> 1360x860                       # 按命令操作检查版并截图，不联网、不出声
```

`mp-check` 会用已保存的账号访问网易云，请少用；`write` 参数还会建一间私密房再退出。

## 本机数据

位于 `%LOCALAPPDATA%\music-party`：`accounts` 是登录（只有当前 Windows 用户能读），`cache` 是封面和歌曲缓存（上限约 1.2 GB），`paused` 记录请求暂停到什么时候。
