//! 分享到 QQ：叫出 QQ 自己的选人窗口，发给谁、发不发都由用户在那里定。
use crate::core::tongue::tr;
use crate::tf;
use serde_json::json;
#[cfg(windows)]
use super::outside::command;
#[cfg(windows)]
use windows::{
    Win32::{
        Foundation::HWND,
        UI::{
            Shell::ShellExecuteW,
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

/// 这个系统上能不能用
pub const QQ: bool = cfg!(windows);
/// 电脑版 QQ 自己用的协议，腾讯没有公开承诺过，以后可能变
#[cfg_attr(not(windows), allow(dead_code))]
const PICK: &str = "tencent://ntqq-open?subCmd=friendSelector&action=share&actionParams=";

/// 链接单独占一行。没有昵称时用通用的说法
pub fn words(nick: &str, url: &str) -> String {
    // 昵称里混进换行会把文案拆散
    let nick = nick.split_whitespace().collect::<Vec<_>>().join(" ");
    let who = if nick.is_empty() { tr("邀请你来网易云音乐一起听").into() } else { tf!("{} 邀请你来网易云音乐一起听", nick) };
    tf!("🎧 大家围坐听歌，就等你啦！\n{}\n{}", who, url)
}
/// 除了字母、数字和 `-_.~` 都转成 `%XX`
#[cfg_attr(not(windows), allow(dead_code))]
fn percent(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
#[cfg_attr(not(windows), allow(dead_code))]
fn link(text: &str) -> String {
    let what = json!({ "sourceType": "shareToQQ", "msgItems": [{ "type": "text", "text": text }] });
    format!("{PICK}{}", percent(&what.to_string()))
}
/// Linux 版 QQ 不认这个协议
#[cfg(not(windows))]
pub fn to_qq(_: &str) -> bool {
    false
}
/// 叫出 QQ 的选人窗口。true 只表示已经交给 QQ，不表示发出去了。会等系统，不要在界面线程里用
#[cfg(windows)]
pub fn to_qq(text: &str) -> bool {
    // 没有登记过的协议，系统会弹窗让用户挑程序，而不是告诉我们失败
    if command("tencent").is_none() { return false }
    let url = HSTRING::from(link(text));
    let code = unsafe { ShellExecuteW(None::<HWND>, w!("open"), &url, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    code.0 as isize > 32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_has_its_own_line() {
        assert_eq!(words(" 北\n岸 ", "https://a/?x=1&y=2"), "🎧 大家围坐听歌，就等你啦！\n北 岸 邀请你来网易云音乐一起听\nhttps://a/?x=1&y=2");
        assert_eq!(words("  ", "u").lines().nth(1), Some("邀请你来网易云音乐一起听"));
    }
    #[test]
    fn nothing_leaks_out_of_the_parameter() {
        let text = words("a\"&b=1#%20\\", "https://a/?x=1&y=2");
        let url = link(&text);
        let v = url.strip_prefix(PICK).unwrap();
        assert!(v.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.~%".contains(&b)));
        let mut raw = vec![];
        let mut b = v.bytes();
        while let Some(x) = b.next() {
            raw.push(if x == b'%' { u8::from_str_radix(&String::from_utf8(vec![b.next().unwrap(), b.next().unwrap()]).unwrap(), 16).unwrap() } else { x })
        }
        let back: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(back, json!({ "sourceType": "shareToQQ", "msgItems": [{ "type": "text", "text": text }] }));
    }
}
