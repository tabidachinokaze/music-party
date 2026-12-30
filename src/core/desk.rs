//! 系统托盘、媒体键，和对窗口做的界面库没有的操作。两个系统各写一份，用法一样。
#[cfg_attr(windows, path = "desk_win.rs")]
#[cfg_attr(not(windows), path = "desk_linux.rs")]
mod sys;
pub use sys::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Toggle,
    Play,
    Pause,
    Next,
    Prev,
    /// 房间里请求切歌，只从托盘菜单发出
    Skip,
    /// 在主窗口和小窗之间切换
    Mini,
    /// 主窗口被叫出来了，小窗该收起
    Home,
    Quit,
    /// 点了提醒
    Told,
    Louder,
    Softer,
    /// 喜欢正在放的
    Love,
    /// 全局快捷键注册完了，按位记着哪几个没成
    Keys(u16),
    /// 后退、快进 5 秒
    Back,
    Ahead,
    Find,
    /// 打开或收起桌面歌词
    Words,
    /// 锁上或解锁桌面歌词
    Lock,
    /// 从外面点了邀请，链接在 `outside` 里
    Asked,
}

/// 托盘和系统媒体面板显示的内容
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    pub title: String,
    pub artist: String,
    pub cover: String,
    pub playing: bool,
    pub in_room: bool,
    /// 人在房间，正插着放一首自己挑的歌
    pub aside: bool,
    /// 正在用小窗
    pub mini: bool,
    /// 桌面歌词开着、锁着
    pub words: bool,
    pub lock: bool,
}

/// 在方框里就给出按宽高的比例
fn inside((x, y): (i32, i32), (l, t, r, b): (i32, i32, i32, i32)) -> Option<(f32, f32)> {
    (x >= l && x < r && y >= t && y < b).then(|| ((x - l) as f32 / (r - l) as f32, (y - t) as f32 / (b - t) as f32))
}

/// 窗口和任务栏上的图标。Windows 用编进程序里的那个，不用另给
pub fn window_icon() -> Option<std::sync::Arc<image::RgbaImage>> {
    #[cfg(windows)]
    return None;
    #[cfg(not(windows))]
    image::load_from_memory(ICON).ok().map(|i| i.thumbnail(128, 128).to_rgba8().into())
}
