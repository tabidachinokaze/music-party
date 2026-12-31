//! 从外面点进来的链接：登记 `orpheus://`，把链接交给正在开着的窗口。
#[cfg_attr(windows, path = "outside_win.rs")]
#[cfg_attr(not(windows), path = "outside_linux.rs")]
mod sys;
pub use sys::*;

use std::{
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

/// 网页上点“打开客户端”、邀请网页上点加入，打开的都是这个协议
pub const SCHEME: &str = "orpheus";
/// 正常的链接不到两百字，太长的不看
pub const LONGEST: usize = 2048;

static ASKED: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// 启动参数里带来的链接
pub fn given(args: impl Iterator<Item = String>) -> Option<String> {
    args.map(|a| a.trim().to_string()).find(|a| a.len() <= LONGEST && ["orpheus://", "https://st.music.163.com/"].iter().any(|s| a.get(..s.len()).is_some_and(|h| h.eq_ignore_ascii_case(s))))
}
/// 先放着，界面准备好了再来取；后来的盖掉先来的
pub fn leave(url: String) {
    *ASKED.lock().unwrap() = Some((url, Instant::now()))
}
/// 放了太久的不再打开，例如很久才登录好
pub fn take() -> Option<String> {
    ASKED.lock().unwrap().take().filter(|a| a.1.elapsed() < Duration::from_secs(600)).map(|a| a.0)
}

/// 点这种链接时会打开谁
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Owner {
    #[default]
    Nobody,
    Us,
    /// 登记的是本程序，但那个位置已经没有文件了
    Moved,
    Other,
}
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn program(command: &str) -> &str {
    let c = command.trim();
    c.strip_prefix('"').and_then(|r| r.split_once('"')).map_or_else(|| c.split_whitespace().next().unwrap_or_default(), |r| r.0)
}
#[cfg_attr(not(windows), allow(dead_code))]
fn whose(command: Option<&str>, ours: &str) -> Owner {
    let Some(p) = command.map(program).filter(|p| !p.is_empty()) else { return Owner::Nobody };
    if !p.rsplit(['\\', '/']).next().is_some_and(|n| n.eq_ignore_ascii_case(ours)) {
        Owner::Other
    } else if Path::new(p).exists() {
        Owner::Us
    } else {
        Owner::Moved
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_links_are_taken_from_arguments() {
        let a = |l: &[&str]| given(l.iter().map(|s| s.to_string()));
        assert_eq!(a(&["--x", "ORPHEUS://abc"]), Some("ORPHEUS://abc".into()));
        assert_eq!(a(&["https://evil.com/", "file:///c:/x", "orpheus:x", "一二三四五六"]), None);
        assert_eq!(a(&[&format!("orpheus://{}", "a".repeat(LONGEST))]), None);
    }
}
