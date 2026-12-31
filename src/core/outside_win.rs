//! 注册表里的登记：网易云链接归谁打开
use super::{Owner, SCHEME, program, whose};

type Key = isize;
pub(in crate::core) const USER: Key = 0x8000_0001u32 as i32 as isize;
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
pub(in crate::core) fn read(root: Key, sub: &str, name: &str) -> Option<(String, u32)> {
    const TEXT_AS_IS: u32 = 0x1000_0006;
    let (sub, name, mut buf) = (wide(sub), wide(name), vec![0u16; 4096]);
    let (mut size, mut kind) = (buf.len() as u32 * 2, 0);
    let code = unsafe { RegGetValueW(root, sub.as_ptr(), name.as_ptr(), TEXT_AS_IS, &mut kind, buf.as_mut_ptr(), &mut size) };
    (code == 0).then(|| (String::from_utf16_lossy(&buf[..size as usize / 2]).trim_end_matches('\0').to_string(), kind))
}
/// 二进制值或数字的头一个字节
pub(in crate::core) fn first_byte(sub: &str, name: &str) -> Option<u8> {
    let (sub, name, mut buf) = (wide(sub), wide(name), [0u16; 32]);
    // 二进制和数字要分开问：写在一起的意思是“只要四个字节的”
    [0x8, 0x10].into_iter().find_map(|sort| {
        let (mut size, mut kind) = (64, 0);
        let code = unsafe { RegGetValueW(USER, sub.as_ptr(), name.as_ptr(), sort, &mut kind, buf.as_mut_ptr(), &mut size) };
        (code == 0 && size > 0).then(|| buf[0] as u8)
    })
}
#[cfg(test)]
pub(in crate::core) fn write_bytes(sub: &str, name: &str, b: &[u8]) -> bool {
    unsafe { RegSetKeyValueW(USER, wide(sub).as_ptr(), wide(name).as_ptr(), 3, b.as_ptr() as _, b.len() as u32) == 0 }
}
/// 删掉一个值，本来就没有也算成
pub(in crate::core) fn drop_value(sub: &str, name: &str) -> bool {
    matches!(unsafe { RegDeleteKeyValueW(USER, wide(sub).as_ptr(), wide(name).as_ptr()) }, 0 | 2)
}
pub(in crate::core) fn write(sub: &str, name: &str, value: &str, kind: u32) -> bool {
    let (sub, name, value) = (wide(sub), wide(name), wide(value));
    unsafe { RegSetKeyValueW(USER, sub.as_ptr(), name.as_ptr(), kind, value.as_ptr(), value.len() as u32 * 2) == 0 }
}

/// 连同下面的都删掉
pub(in crate::core) fn drop_tree(sub: &str) -> bool {
    matches!(unsafe { RegDeleteTreeW(USER, wide(sub).as_ptr()) }, 0 | 2)
}

fn key(scheme: &str) -> (String, String) {
    let k = format!("Software\\Classes\\{scheme}");
    (format!("{k}\\shell\\open\\command"), k)
}
const OURS: &str = "music-party.exe";

/// 这种链接现在由哪条命令打开
pub(in crate::core) fn command(scheme: &str) -> Option<String> {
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
    } else if old.is_none() && !write(&k, "", "URL:Music Party", 1) {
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
