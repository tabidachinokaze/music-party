# Music Party

[简体中文](README.md)

A third-party desktop player for NetEase Cloud Music, built around listening together. You and friends on the official phone app can share a room, hear the same second of the same song, pick songs, like them and chat.

[Download (Windows / Linux)](https://github.com/tabidachinokaze/music-party/releases/latest) · [Release notes](docs/RELEASE-NOTES.md) · [Report a problem](https://github.com/tabidachinokaze/music-party/issues)

<img src="docs/images/en/room.webp" alt="A room: people around the cover, the current song in the middle, the queue on the right">

<table>
  <tr>
    <td width="50%" align="center" valign="top"><img src="docs/images/en/discover.webp" alt="Discover: daily picks and recommended playlists"><br>Discover</td>
    <td width="50%" align="center" valign="top"><img src="docs/images/en/player.webp" alt="Solo listening in the dark theme"><br>Solo, dark theme</td>
  </tr>
  <tr>
    <td width="50%" align="center" valign="top"><img src="docs/images/en/profile.webp" alt="Your profile with liked songs"><br>Your profile</td>
    <td width="50%" align="center" valign="top"><img src="docs/images/desktop.webp" alt="Mini player and desktop lyrics"><br>Mini player and desktop lyrics</td>
  </tr>
</table>

## What it does

- **Together**: open a private or public room, join from an invite link, or get matched by a song. The queue, history, people and chat share one page, and the room's songs can carry on as your own queue after you leave.
- **Solo**: daily picks, personal radio, heart mode, search, playlists, artists, charts, cloud drive, comments and listening rankings.
- **Lyrics**: word by word, translated and romanized, in full screen or floating on the desktop.
- **Messages**: text, pictures, stickers and voice, plus invite and song cards you can open directly.
- **Small comforts**: mini player, tray, media keys, custom shortcuts, sleep timer, dark theme and your own background.
- **Four languages**: 简体中文, 繁體中文, English and 日本語. The first launch follows your system.

## Install

| System | File | Notes |
| --- | --- | --- |
| Windows 10 1903 or later, 64-bit | `music-party-VERSION-win-x64.exe` | Installs for the current user without administrator rights. It is not code-signed, so Windows may say it "protected your PC"; choose "More info" to run it |
| Linux x86_64, glibc 2.35 or later | `music-party-VERSION-linux-x86_64.AppImage` | Make it executable and run it. Needs a graphics driver with Vulkan |

Sign in by scanning the code with the NetEase Cloud Music phone app. When a new version is out, a dialog shows what changed and lets you download and install it. Automatic checks can be turned off in Settings → Updates.

### Upgrading from 0.13.1 or earlier

Update from inside the old version, or download and install the new one. On Windows the old version is removed once the new one is in place. Your sign-in does not carry over, so scan the code again.

### Differences on Linux

- No global shortcuts; media keys work.
- When both Wayland and XWayland are available it uses XWayland, because hiding to the tray, keeping the mini player on top and click-through lyrics are not possible on Wayland.
- The tray needs StatusNotifierItem support. On GNOME, install the AppIndicator extension. Without a tray, closing the window quits.
- "Share to QQ" is Windows only.

## Your data

Sign-ins, preferences and caches stay on your computer: `%LOCALAPPDATA%\music-party` on Windows, `~/.local/share/music-party` on Linux. The app talks only to NetEase and its messaging service, and to GitHub when checking for updates. Listening time is not reported unless you turn that on. Crash reports are only saved on your computer and never uploaded. Uninstalling leaves this data in place.

Members-only, preview and unavailable songs follow your account's rights. There is no way around them here.

## Contributing

Start with the [development guide](docs/DEVELOPMENT.md) (in Chinese, like the other developer docs): [features and interface rules](docs/DESIGN.md) · [releasing](docs/RELEASING.md) · [NetEase API notes](docs/api/README.md)

## Licence

[AGPL-3.0-only](LICENSE). Open-source components are listed in the [third-party notices](THIRD_PARTY_NOTICES.md).

This project is not affiliated with NetEase Cloud Music, a trademark of its owner.
