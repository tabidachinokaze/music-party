# 开发说明

Rust 1.100.1，界面用 [GPUI](https://www.gpui.rs) 和 gpui-kit，网易云的加密与传输用 [ncm-api-rs](https://github.com/linyisu/ncm-api-rs)。

## 编译和运行

```sh
cargo run --bin music-party
cargo build --release --bin music-party
```

- **Windows**：需要 Visual Studio 的 C++ 生成工具。`tools/build.ps1` 和 `cargo` 用法一样，只是把依赖缓存放在项目里的 `.cargo-home`。
- **Linux**：系统依赖用 `sudo tools/linux/deps.sh` 安装（Debian、Ubuntu）。在其他系统上可以用容器：

  ```sh
  docker build -t music-party-linux tools/linux
  docker run --rm -it -v "$PWD:/src" -v mp-build:/build music-party-linux tools/linux/build.sh check
  ```

## 检查

```sh
cargo test --lib --bins --features shot
```

单元测试不联网。`shot` 功能带上演示数据和界面驱动，用来看界面：

| 命令 | 用途 |
| --- | --- |
| `tools/shot.ps1 <命令文件> 1360x860` | Windows：按命令操作界面并截图。文件首行可以写 `#页名 状态 语言`，如 `#room leave en` |
| `tools/windows/caption.ps1 <程序>` | Windows：用真实的系统消息点标题栏的最小化、最大化和关闭。改过标题栏要跑一遍，截图看不出按钮失灵 |
| `tools/windows/frame.ps1 <程序>` | Windows：同样核对主窗口的位置、大小和最大化，包括最小化时关闭、被强行结束、显示器拔掉 |
| `tools/linux/smoke.sh <程序>` | Linux：打开窗口，确认真的画出了内容 |
| `tools/linux/check/desk.sh <程序>` | Linux：托盘、媒体控制、提醒、单实例、歌词、小窗 |
| `tools/linux/check/frame.sh <程序>` | Linux：关掉再打开，主窗口还在原来的地方、原来的大小、是不是最大化 |
| `tools/linux/check/update.sh <程序>` | Linux：AppImage 从检查到换上新版的全过程 |

Linux 的几个脚本自己开虚拟桌面，不需要显示器和显卡。

环境变量只在调试版和 `shot` 版里有用：`MP_DEMO` 用演示数据，`MP_SILENT` 不出声，`MP_PAGE` 指定页面，`MP_LOG` 输出界面库的日志，`MP_UPDATE` 换一个更新地址。`MP_STATE` 换一个存状态的目录，正式版也认。

`mp-check` 用本机保存的账号访问真实的网易云，用来核对接口。部分命令会建房、发消息或改歌单，运行前先看 [`src/bin/check.rs`](../src/bin/check.rs) 里的说明，并征得账号主人同意。遇到风险提示就停下，不要重试。

## 代码结构

| 位置 | 内容 |
| --- | --- |
| `src/core` | 不依赖界面的部分：接口、播放、房间时间线、匹配、消息通道、本机存储 |
| `src/core/*_win.rs`、`*_linux.rs` | 同一件事在两个系统上的实现，由同名的 `desk.rs`、`clip.rs` 等选用 |
| `src/ui/shell.rs` | 应用状态和动作 |
| `src/ui` 其余文件 | 各个页面和组件，文件开头写着自己管什么 |
| `fixtures/demo.json` | 演示数据，都是虚构的 |

几个容易踩到的地方：

- 网络和计时器只能在 `api::runtime().spawn` 里创建，在界面线程上创建会崩溃。
- 登录信息只在 `core/account.rs` 里读写，不打印，不进日志，不进错误提示。
- 一个元素只能设一次 `.hover()`；`.role()` 和 `.on_click()` 之前要先 `.id()`。

## 文字和翻译

简体中文就是查译文的钥匙，直接写在代码里：

```rust
tr("播放")
tf!("还有 {} 首", n)
```

译文在 `src/core/words.tsv`，每行是简体、英文、日文、繁体，用制表符隔开。

- `{}` 按顺序填，`{0}` 指定第几个，`{0|song|songs}` 按数量选单复数。
- 同一个词要分开译时，加说明区分，如 `播放##设置`，简体显示时会去掉 `##` 后面的部分。
- 英文用直引号，弯引号会被中文字体画成全宽。
- 单元测试会找出漏译和空位对不上的句子。

## 提交

提交说明用英文，开头是 `feat:`、`fix:`、`docs:`、`perf:`、`refactor:`、`build:` 或 `test:`。标题写改了什么，正文写为什么。

依赖有变化时运行 `node tools/notices.mjs`，更新第三方声明。
