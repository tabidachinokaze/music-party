# 一起听 · Music Party

[English](README.en.md)

第三方网易云音乐桌面播放器，重点是和朋友一起听。手机上的网易云音乐用户和你可以待在同一间房里，听同一首歌的同一秒，推歌、点赞、聊天。

[下载（Windows / Linux）](https://github.com/tabidachinokaze/music-party/releases/latest) · [本版更新](docs/RELEASE-NOTES.md) · [反馈问题](https://github.com/tabidachinokaze/music-party/issues)

<img src="docs/images/zh/room.webp" alt="一起听的房间：成员围着封面，中间是正在放的歌，右边是待播">

<table>
  <tr>
    <td width="50%" align="center" valign="top"><img src="docs/images/zh/discover.webp" alt="发现页：每日推荐和推荐歌单"><br>发现</td>
    <td width="50%" align="center" valign="top"><img src="docs/images/zh/player.webp" alt="深色主题下的自己听"><br>自己听，深色主题</td>
  </tr>
  <tr>
    <td width="50%" align="center" valign="top"><img src="docs/images/zh/profile.webp" alt="我的主页：喜欢的音乐"><br>我的主页</td>
    <td width="50%" align="center" valign="top"><img src="docs/images/desktop.webp" alt="小窗和桌面歌词"><br>小窗和桌面歌词</td>
  </tr>
</table>

## 能做什么

- **一起听**：开私密房或公开房、用邀请链接进房、按一首歌匹配同好。待播、听过、成员、聊天都在同一页，听过的歌可以挑着存成歌单，离开后房间里的歌可以接着自己听。
- **自己听**：每日推荐、私人漫游、心动模式、搜索、歌单、歌手、榜单、云盘、评论、听歌排行。
- **歌词**：逐字、译文、罗马音，全屏歌词和桌面歌词。
- **私信**：文字、图片、表情、语音，以及能直接点开的邀请和歌曲卡片。
- **顺手的地方**：小窗、托盘、媒体键、可改的快捷键、定时关闭、深色主题、自定义背景。
- **四种语言**：简体中文、繁體中文、English、日本語，第一次打开时跟随系统。

## 安装

| 系统 | 文件 | 说明 |
| --- | --- | --- |
| Windows 10 1903 及以上，64 位 | `music-party-版本-win-x64.exe` | 只装给当前用户，不需要管理员。没有代码签名，系统可能提示“已保护你的电脑”，点“更多信息”再运行 |
| Linux x86_64，glibc 2.35 及以上 | `music-party-版本-linux-x86_64.AppImage` | 加上可执行权限后直接运行。需要能用 Vulkan 的显卡驱动 |

打开后用网易云音乐手机 App 扫码登录。有新版本时会弹窗列出更新内容，可以直接下载和安装；自动检查能在“设置 → 更新”里关掉。

### 从 0.13.1 及更早版本升级

直接在旧版里更新，或下载新版安装。Windows 上装好后会自动卸载旧版；登录不会带过来，需要重新扫码。

### Linux 上的不同

- 没有全局快捷键，媒体键可以用。
- 同时有 Wayland 和 XWayland 时使用 XWayland，因为收进托盘、小窗置顶和歌词不挡鼠标在 Wayland 上做不到。
- 托盘需要桌面支持 StatusNotifierItem，GNOME 要装 AppIndicator 扩展。没有托盘时，关窗就是退出。
- “分享到 QQ”只在 Windows 上有。

## 你的数据

登录、偏好和缓存只存在本机：Windows 在 `%LOCALAPPDATA%\music-party`，Linux 在 `~/.local/share/music-party`。程序只连接网易云和它的消息服务；检查更新时连接 GitHub。听歌时长默认不上报，要在设置里自己打开。程序出错时的记录也只留在本机，不会上传。卸载不会删除这些数据。

会员歌曲、试听和灰色歌曲按你的账号权限播放，不提供绕过的办法。

## 参与开发

从[开发说明](docs/DEVELOPMENT.md)开始。[功能与界面规则](docs/DESIGN.md) · [发布流程](docs/RELEASING.md) · [网易云接口](docs/api/README.md)

## 许可证

[AGPL-3.0-only](LICENSE)。用到的开源组件见[第三方声明](THIRD_PARTY_NOTICES.md)。

本项目与网易云音乐官方无关，“网易云音乐”是其所有者的商标。
