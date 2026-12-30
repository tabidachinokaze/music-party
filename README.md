# 一起听

第三方网易云音乐桌面播放器，重点是多人一起听。Rust + GPUI，Windows。与网易云音乐官方无关。

功能范围、界面规则和当前限制见 [docs/FEATURES.md](docs/FEATURES.md)，接口说明见 [docs/README.md](docs/README.md)。

## 进房间

在“围坐”里选“开一间”“进朋友的房间”或“匹配同好”。朋友发来的多人邀请可以粘贴预览，点“加入房间”即可。选歌匹配时可以继续自己听或取消等待，匹配成功后自动加入。点“换一间”会先请你确认，再退出当前房间重新匹配。

## 编译

```powershell
./tools/build.ps1 build --release --bin music-party
```

程序在 `target/release/music-party.exe`。依赖缓存放在项目内的 `.cargo-home`，不占用 C 盘。

## 打安装包

```powershell
./tools/pack.ps1          # 编正式版并打包，已经编好的加 -Skip
```

得到 `dist/music-party-<版本>-setup.exe`。需要先装 [Inno Setup 7](https://jrsoftware.org/isinfo.php)。

## 检查

```powershell
./tools/build.ps1 test --lib --features shot              # 单元测试，不联网
./tools/build.ps1 build --features shot                   # 带演示数据的检查版
./tools/shot.ps1 <命令文件> 1360x860                       # 按命令操作检查版并截图，不联网、不出声
```

`mp-check` 会用已保存的账号访问网易云。以下联调会改变真实房间状态，需经账号使用者同意。演示版可用 `#empty join link` 或 `#empty match` 作为截图命令文件首行，离线体验这两个流程。

| 参数 | 真实动作 |
| --- | --- |
| `write` | 建私密房再退出 |
| `join-pair` | 核对 a、b 空闲，用 a 开私密房，b 预览并加入，核对双方房间，按 b、a 的顺序退出 |
| `match-once` | 用空闲的 b 号提交一次匹配，收到待确认通知后加入并退出。陌生人可能看到账号资料，同账号的通知连接也可能受到影响 |

## 本机数据

位于 `%LOCALAPPDATA%\music-party`：`accounts` 是登录（只有当前 Windows 用户能读），`cache` 是封面和歌曲缓存（上限约 1.2 GB），`paused` 记录请求暂停到什么时候。
