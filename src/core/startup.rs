//! 开机自启：写在当前用户的 `Run` 里，不需要管理员。开没开以注册表为准，不另外记。
use super::outside::{USER, drop_value, program, read, write};
use std::path::Path;

/// 带着它启动的直接收在托盘，不弹窗口
pub const TRAY: &str = "--tray";
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
/// 在任务管理器或系统设置里关掉“启动应用”时，系统记在这里
const ALLOWED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";
const NAME: &str = "music-party";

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
fn here() -> Option<String> {
    std::env::current_exe().ok().map(|p| p.to_string_lossy().into_owned())
}
pub fn state() -> Auto {
    here().map_or(Auto::Off, |exe| state_of(NAME, &exe))
}
fn state_of(name: &str, exe: &str) -> Auto {
    match read(USER, RUN, name) {
        None => Auto::Off,
        Some((c, _)) if !program(&c).eq_ignore_ascii_case(exe) => Auto::Elsewhere,
        // 头一个字节是单数就是关掉的
        _ if super::outside::first_byte(ALLOWED, name).is_some_and(|b| b & 1 == 1) => Auto::Blocked,
        _ => Auto::On,
    }
}
pub fn set(on: bool) -> bool {
    here().is_some_and(|exe| set_as(NAME, &exe, on))
}
fn set_as(name: &str, exe: &str, on: bool) -> bool {
    let run = if on { write(RUN, name, &format!("\"{exe}\" {TRAY}"), 1) } else { drop_value(RUN, name) };
    run && drop_value(ALLOWED, name)
}
/// 程序换了位置、原来那个已经没有了，就改成现在的位置；在系统里关掉的照旧关着
pub fn follow() {
    if let Some(exe) = here() {
        follow_as(NAME, &exe)
    }
}
fn follow_as(name: &str, exe: &str) {
    if read(USER, RUN, name).is_some_and(|(c, _)| !Path::new(program(&c)).exists()) {
        write(RUN, name, &format!("\"{exe}\" {TRAY}"), 1);
    }
}
/// 卸载时用：只撤掉登记给这个文件的
pub fn forget() {
    if matches!(state(), Auto::On | Auto::Blocked) {
        set(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 用一个自己起的名字，指向不存在的文件，测完删掉
    #[test]
    fn turns_on_and_off() {
        let name = format!("music-party-selftest-{}", std::process::id());
        let (here, gone) = (std::env::current_exe().unwrap().to_string_lossy().into_owned(), "Z:\\gone\\music-party.exe");
        assert_eq!(state_of(&name, gone), Auto::Off);
        assert!(set_as(&name, gone, true));
        assert_eq!(read(USER, RUN, &name).unwrap().0, format!("\"{gone}\" --tray"));
        assert_eq!((state_of(&name, &gone.to_uppercase()), state_of(&name, &here)), (Auto::On, Auto::Elsewhere));
        // 系统里关掉的认得出，搬家也不替用户打开；自己勾上才打开
        assert!(super::super::outside::write_bytes(ALLOWED, &name, &[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        assert_eq!(state_of(&name, gone), Auto::Blocked);
        follow_as(&name, &here);
        assert_eq!(state_of(&name, &here), Auto::Blocked);
        assert!(set_as(&name, &here, true));
        assert_eq!(state_of(&name, &here), Auto::On);
        // 那个位置还有文件的，不抢
        follow_as(&name, gone);
        assert_eq!(state_of(&name, &here), Auto::On);
        assert!(set_as(&name, &here, false) && set_as(&name, &here, false));
        assert_eq!(state_of(&name, &here), Auto::Off);
        assert!(super::super::outside::first_byte(ALLOWED, &name).is_none());
    }
}
