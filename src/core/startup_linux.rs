//! 放一个 .desktop 在 ~/.config/autostart，各种桌面都认
use super::{Auto, TRAY};
use crate::core::outside::{config, entry, place, program, put, value};
use std::fs;
use std::path::{Path, PathBuf};

fn file() -> Option<PathBuf> {
    Some(config()?.join("autostart/music-party.desktop"))
}
fn get(text: &str, key: &str) -> Option<String> {
    value(text, "[Desktop Entry]", key).map(String::from)
}
pub fn state() -> Auto {
    file().zip(place()).map_or(Auto::Off, |(f, exe)| state_of(&f, &exe))
}
fn state_of(file: &Path, exe: &Path) -> Auto {
    let Ok(t) = fs::read_to_string(file) else { return Auto::Off };
    // 桌面自己的“启动应用”里关掉时，记在这两项里
    let off = get(&t, "Hidden").as_deref() == Some("true") || get(&t, "X-GNOME-Autostart-enabled").as_deref() == Some("false");
    match get(&t, "Exec") {
        None => Auto::Off,
        Some(c) if Path::new(program(&c)) != exe => Auto::Elsewhere,
        _ if off => Auto::Blocked,
        _ => Auto::On,
    }
}
pub fn set(on: bool) -> bool {
    file().zip(place()).is_some_and(|(f, exe)| set_as(&f, &exe, on))
}
fn set_as(file: &Path, exe: &Path, on: bool) -> bool {
    if on { put(file, &entry(exe, TRAY, "")) } else { !file.exists() || fs::remove_file(file).is_ok() }
}
/// 程序换了位置、原来那个已经没有了，就改成现在的位置；在系统里关掉的照旧关着
pub fn follow() {
    if let Some((f, exe)) = file().zip(place()) {
        follow_as(&f, &exe)
    }
}
fn follow_as(file: &Path, exe: &Path) {
    let Ok(t) = fs::read_to_string(file) else { return };
    let Some(old) = get(&t, "Exec") else { return };
    if !Path::new(program(&old)).exists() {
        let new = entry(exe, TRAY, "");
        put(file, &t.replace(&format!("Exec={old}"), &format!("Exec={}", get(&new, "Exec").unwrap())));
    }
}
/// 不要这个程序了：只撤掉登记给这个文件的
pub fn forget() {
    if matches!(state(), Auto::On | Auto::Blocked) {
        set(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_on_and_off() {
        let f = std::env::temp_dir().join(format!("mp-auto-{}/a.desktop", std::process::id()));
        let (here, gone) = (std::env::current_exe().unwrap(), Path::new("/gone/music-party"));
        assert_eq!(state_of(&f, &here), Auto::Off);
        assert!(set_as(&f, gone, true));
        assert_eq!((state_of(&f, gone), state_of(&f, &here)), (Auto::On, Auto::Elsewhere));
        // 在系统里关掉的，换了位置以后还是关着
        fs::write(&f, fs::read_to_string(&f).unwrap() + "Hidden=true\n").unwrap();
        assert_eq!(state_of(&f, gone), Auto::Blocked);
        follow_as(&f, &here);
        assert_eq!(state_of(&f, &here), Auto::Blocked);
        assert!(set_as(&f, &here, true));
        assert_eq!(state_of(&f, &here), Auto::On);
        follow_as(&f, gone);
        assert_eq!(state_of(&f, &here), Auto::On);
        assert!(set_as(&f, &here, false) && set_as(&f, &here, false));
        assert_eq!(state_of(&f, &here), Auto::Off);
        fs::remove_dir_all(f.parent().unwrap()).unwrap();
    }
}
