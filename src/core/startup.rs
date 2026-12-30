//! 开机自启。开没开以系统里的登记为准，不另外记。
#[cfg_attr(windows, path = "startup_win.rs")]
#[cfg_attr(not(windows), path = "startup_linux.rs")]
mod sys;
pub use sys::*;

/// 带着它启动的直接收在托盘，不弹窗口
pub const TRAY: &str = "--tray";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Auto {
    #[default]
    Off,
    On,
    /// 登记的是另一个位置的本程序
    Elsewhere,
    /// 登记了，但在系统的“启动应用”里被关掉
    Blocked,
}

pub fn in_tray() -> bool {
    std::env::args().skip(1).any(|a| a == TRAY)
}
