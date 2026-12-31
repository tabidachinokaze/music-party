# 发布

## 步骤

1. 改 `Cargo.toml` 的版本号，运行一次 `cargo check` 更新 `Cargo.lock`。
2. 改写[发布说明](RELEASE-NOTES.md)，第一行必须是 `# Music Party <版本>`。它也显示在更新弹窗里：先中文，单独一行 `---` 后面是英文；只用标题、列表、加粗和链接。
3. 推到 `main`，等 CI 通过。
4. 打标签并推送：

   ```sh
   git tag -a v1.0.0 -m "Music Party v1.0.0"
   git push origin v1.0.0
   ```

[发布流程](../.github/workflows/release.yml)会核对标签和版本号，跑完测试，编出 Windows 安装包和 Linux AppImage，先放进草稿，文件齐了再公开。中途失败可以重新运行；已经公开的版本不会被改动，要修就发新版本。

## 产物

| 文件 | 用途 |
| --- | --- |
| `music-party-<版本>-win-x64.exe` | Windows 安装包 |
| `music-party-<版本>-linux-x86_64.AppImage` | Linux |
| `latest.yml`、`latest-linux.yml` | 更新说明：版本、文件名、大小和 SHA-512 |
| `RELEASE-NOTES.md` | 更新弹窗里显示的更新内容 |

文件名和更新说明的格式不能改：0.13.1 及更早的 Electron 版也靠它们升级上来。

## 在本机打包

```powershell
./tools/pack.ps1          # 编正式版并打包，已经编好的加 -Skip
```

需要 [Inno Setup 7](https://jrsoftware.org/isinfo.php)。Linux 先编正式版，再运行 `tools/linux/pack.sh`。产物都在 `dist`。

## 安装包做的事

- 只装给当前用户，默认在 `%LOCALAPPDATA%\Programs\music-party`。
- 装之前请正在运行的程序退出，最多等 15 秒。
- 装好后卸载 Electron 版，补上被它删掉的同名快捷方式。只认它自己的卸载编号，不动别的程序。
- 卸载时撤掉开机自启和邀请链接的登记，保留登录和缓存。
- 没有代码签名。
