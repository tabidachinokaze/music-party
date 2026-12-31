//! 系统托盘、媒体键，和对窗口做的界面库没有的操作。两个系统各写一份，用法一样。
#[cfg_attr(windows, path = "desk_win.rs")]
#[cfg_attr(not(windows), path = "desk_linux.rs")]
mod sys;
pub use sys::*;
#[cfg(windows)]
#[path = "toast_win.rs"]
mod toast;
#[cfg(windows)]
pub use toast::forget;

use std::{path::PathBuf, sync::Mutex, time::{Duration, Instant}};
use tokio::sync::mpsc::UnboundedSender;

/// 一条系统通知
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// 是谁的，点了交回来；同一个的新通知盖掉旧的。0 是房间
    pub key: u64,
    /// 发给哪个账号的
    pub me: u64,
    pub title: String,
    pub text: String,
    pub face: Option<PathBuf>,
    /// 可以就地回复
    pub reply: bool,
}
/// 程序自己说的话，点了只打开窗口
const TELL: u64 = u64::MAX;
fn telling(s: &str) -> Note {
    Note { key: TELL, me: 0, title: crate::core::tongue::tr("一起听").into(), text: s.into(), face: None, reply: false }
}

/// 在通知上写的回复
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub me: u64,
    pub to: u64,
    pub text: String,
}
static REPLIES: Mutex<Vec<Reply>> = Mutex::new(vec![]);
fn put_reply(r: Reply, to: &UnboundedSender<Act>) {
    if !r.text.trim().is_empty() {
        REPLIES.lock().unwrap().push(r);
        let _ = to.send(Act::Reply);
    }
}
pub fn replies() -> Vec<Reply> {
    std::mem::take(&mut REPLIES.lock().unwrap())
}

/// 通知的正文按标记语言读，尖括号要换掉，看不见的控制字符不能有
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            c if (c.is_control() && c != '\n') || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Toggle,
    Play,
    Pause,
    Next,
    Prev,
    /// 把哪首歌拖到哪里，毫秒
    Seek { id: u64, at: u64 },
    /// 房间里请求切歌，只从托盘菜单发出
    Skip,
    /// 在主窗口和小窗之间切换
    Mini,
    /// 主窗口被叫出来了，小窗该收起
    Home,
    Quit,
    /// 点了通知，是谁的
    Open(u64),
    /// 在通知上写了回复，内容用 `replies` 取
    Reply,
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
    /// 网易云的歌曲编号，外面的歌词程序靠它找对歌
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// 整首多长，毫秒
    pub ms: u64,
    /// 带时间的歌词。只有 Linux 的媒体控制有地方放
    pub lrc: String,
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

impl Look {
    /// 房间的进度大家共用，不能拖
    fn can_seek(&self) -> bool {
        self.id > 0 && self.ms > 0 && !self.in_room
    }
    fn same_song(&self, l: &Look) -> bool {
        (self.id, &self.title, &self.artist, &self.cover, &self.album, self.ms) == (l.id, &l.title, &l.artist, &l.cover, &l.album, l.ms)
    }
}

/// 告诉系统放到哪里了。对方自己往下数，所以只在对不上时才再说一次
#[derive(Debug, Clone, Copy)]
pub struct Spot {
    at: u64,
    when: Instant,
    run: bool,
}
impl Spot {
    pub fn new(at: u64, run: bool) -> Self {
        Self { at, when: Instant::now(), run }
    }
    /// 对方现在数到哪里
    fn now(&self, now: Instant) -> u64 {
        self.at + if self.run { now.saturating_duration_since(self.when).as_millis() as u64 } else { 0 }
    }
    /// 拖动、重放、校准或者没声音停住了
    fn jumped(&self, at: u64, now: Instant) -> bool {
        self.now(now).abs_diff(at) > 300
    }
    /// 该再说一次了。Windows 建议放着的时候每 5 秒说一次
    pub fn stale(&self, at: u64, now: Instant) -> bool {
        self.jumped(at, now) || self.run && now.saturating_duration_since(self.when) >= Duration::from_secs(5)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeks_only_when_listening_alone() {
        let l = Look { id: 1, ms: 1000, ..Default::default() };
        assert!(l.can_seek() && Look { aside: true, ..l.clone() }.can_seek());
        assert!(!Look { in_room: true, ..l.clone() }.can_seek() && !Look { ms: 0, ..l }.can_seek() && !Look::default().can_seek());
    }
    #[test]
    fn tells_the_position_again_only_when_it_drifts() {
        let s = Spot::new(10_000, true);
        let after = |ms| s.when + Duration::from_millis(ms);
        assert_eq!(s.now(after(2000)), 12_000);
        assert!(!s.stale(12_300, after(2000)));
        // 拖动、停住没声音、隔得久了
        assert!(s.stale(60_000, after(2000)) && s.stale(10_000, after(2000)) && s.stale(15_000, after(5000)));
        let s = Spot { run: false, ..s };
        assert!(!s.stale(10_000, after(60_000)) && s.stale(20_000, after(10)));
    }
}
