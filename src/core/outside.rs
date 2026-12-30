//! 从外面点进来的邀请：登记 `orpheus://`，把链接交给正在开着的窗口。
use std::{
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

/// 邀请网页上点加入，打开的是这个协议
pub const SCHEME: &str = "orpheus";
/// 正常的邀请不到两百字，太长的不看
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

type Key = isize;
pub(super) const USER: Key = 0x8000_0001u32 as i32 as isize;
const ALL: Key = 0x8000_0000u32 as i32 as isize;
/// 接手前是谁在用，关掉时还给它
const BEFORE: &str = "MusicPartyBefore";

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(key: Key, sub: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u16, size: *mut u32) -> i32;
    fn RegSetKeyValueW(key: Key, sub: *const u16, name: *const u16, kind: u32, data: *const u16, size: u32) -> i32;
    fn RegDeleteKeyValueW(key: Key, sub: *const u16, name: *const u16) -> i32;
    fn RegDeleteTreeW(key: Key, sub: *const u16) -> i32;
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
/// 一段文字和它的类型，`%变量%` 不展开
pub(super) fn read(root: Key, sub: &str, name: &str) -> Option<(String, u32)> {
    const TEXT_AS_IS: u32 = 0x1000_0006;
    let (sub, name, mut buf) = (wide(sub), wide(name), vec![0u16; 4096]);
    let (mut size, mut kind) = (buf.len() as u32 * 2, 0);
    let code = unsafe { RegGetValueW(root, sub.as_ptr(), name.as_ptr(), TEXT_AS_IS, &mut kind, buf.as_mut_ptr(), &mut size) };
    (code == 0).then(|| (String::from_utf16_lossy(&buf[..size as usize / 2]).trim_end_matches('\0').to_string(), kind))
}
/// 二进制值的头一个字节
pub(super) fn first_byte(sub: &str, name: &str) -> Option<u8> {
    const BYTES: u32 = 0x8;
    let (sub, name, mut buf) = (wide(sub), wide(name), [0u16; 32]);
    let (mut size, mut kind) = (64, 0);
    let code = unsafe { RegGetValueW(USER, sub.as_ptr(), name.as_ptr(), BYTES, &mut kind, buf.as_mut_ptr(), &mut size) };
    (code == 0 && size > 0).then(|| buf[0] as u8)
}
#[cfg(test)]
pub(super) fn write_bytes(sub: &str, name: &str, b: &[u8]) -> bool {
    unsafe { RegSetKeyValueW(USER, wide(sub).as_ptr(), wide(name).as_ptr(), 3, b.as_ptr() as _, b.len() as u32) == 0 }
}
/// 删掉一个值，本来就没有也算成
pub(super) fn drop_value(sub: &str, name: &str) -> bool {
    matches!(unsafe { RegDeleteKeyValueW(USER, wide(sub).as_ptr(), wide(name).as_ptr()) }, 0 | 2)
}
pub(super) fn write(sub: &str, name: &str, value: &str, kind: u32) -> bool {
    let (sub, name, value) = (wide(sub), wide(name), wide(value));
    unsafe { RegSetKeyValueW(USER, sub.as_ptr(), name.as_ptr(), kind, value.as_ptr(), value.len() as u32 * 2) == 0 }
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
pub(super) fn program(command: &str) -> &str {
    let c = command.trim();
    c.strip_prefix('"').and_then(|r| r.split_once('"')).map_or_else(|| c.split_whitespace().next().unwrap_or_default(), |r| r.0)
}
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
fn key(scheme: &str) -> (String, String) {
    let k = format!("Software\\Classes\\{scheme}");
    (format!("{k}\\shell\\open\\command"), k)
}
const OURS: &str = "music-party.exe";

/// 这种链接现在由哪条命令打开
pub(super) fn command(scheme: &str) -> Option<String> {
    read(ALL, &format!("{scheme}\\shell\\open\\command"), "").map(|c| c.0).filter(|c| !c.trim().is_empty())
}
pub fn owner() -> Owner {
    whose(command(SCHEME).as_deref(), OURS)
}
/// 只登记给当前用户，不需要管理员
pub fn claim() -> bool {
    std::env::current_exe().is_ok_and(|exe| claim_as(SCHEME, &exe.to_string_lossy(), OURS))
}
fn claim_as(scheme: &str, exe: &str, ours: &str) -> bool {
    let (command, k) = key(scheme);
    let old = read(USER, &command, "");
    if let Some((c, kind)) = &old
        && whose(Some(c), ours) == Owner::Other
    {
        if !write(&k, BEFORE, c, *kind) { return false }
    } else if old.is_none() && !write(&k, "", "URL:一起听邀请", 1) {
        return false;
    }
    write(&k, "URL Protocol", "", 1) && write(&command, "", &format!("\"{exe}\" \"%1\""), 1)
}
/// 撤销登记。现在已经不归本程序管的不动
pub fn release() -> bool {
    release_as(SCHEME, OURS)
}
/// 卸载时用：只撤掉登记给这个文件的
pub fn forget() {
    let ours = read(USER, &key(SCHEME).0, "").zip(std::env::current_exe().ok()).is_some_and(|((c, _), exe)| program(&c).eq_ignore_ascii_case(&exe.to_string_lossy()));
    if ours {
        release();
    }
}
fn release_as(scheme: &str, ours: &str) -> bool {
    let (command, k) = key(scheme);
    let Some((now, _)) = read(USER, &command, "") else { return true };
    if whose(Some(&now), ours) == Owner::Other { return true }
    let sub = wide(&k);
    match read(USER, &k, BEFORE) {
        Some((c, kind)) => write(&command, "", &c, kind) && unsafe { RegDeleteKeyValueW(USER, sub.as_ptr(), wide(BEFORE).as_ptr()) == 0 },
        None => unsafe { RegDeleteTreeW(USER, sub.as_ptr()) == 0 },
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

    /// 用一个自己起的协议名，不碰真的
    #[test]
    fn claims_and_gives_back() {
        let name = format!("music-party-selftest-{}", std::process::id());
        let (command, k) = key(&name);
        let exe = std::env::current_exe().unwrap().to_string_lossy().to_string();
        let ours = exe.rsplit('\\').next().unwrap().to_string();
        let now = || read(USER, &command, "").map(|c| c.0);
        assert!(claim_as(&name, &exe, &ours) && claim_as(&name, &exe, &ours));
        assert_eq!(now(), Some(format!("\"{exe}\" \"%1\"")));
        assert_eq!(read(USER, &k, "URL Protocol").map(|v| v.0), Some(String::new()));
        assert_eq!(whose(now().as_deref(), &ours), Owner::Us);
        assert!(release_as(&name, &ours) && now().is_none() && read(USER, &k, "").is_none());
        // 本来是别人的：接手两次也记得原来是谁，关掉时还回去
        let theirs = "\"C:\\Other App\\cloudmusic.exe\" --url \"%1\"";
        assert!(write(&k, "", "URL:theirs", 1) && write(&command, "", theirs, 2));
        assert!(claim_as(&name, &exe, &ours) && claim_as(&name, &exe, &ours) && release_as(&name, &ours));
        assert_eq!(read(USER, &command, ""), Some((theirs.into(), 2)));
        assert_eq!(read(USER, &k, "").map(|v| v.0), Some("URL:theirs".into()));
        assert!(read(USER, &k, BEFORE).is_none());
        // 又被别人拿走的，不去动它
        assert!(release_as(&name, &ours) && now().as_deref() == Some(theirs));
        assert_eq!(unsafe { RegDeleteTreeW(USER, wide(&k).as_ptr()) }, 0);
        assert_eq!(whose(Some("\"Z:\\gone\\music-party.exe\" \"%1\""), OURS), Owner::Moved);
        assert_eq!(whose(Some(""), OURS), Owner::Nobody);
    }
}
