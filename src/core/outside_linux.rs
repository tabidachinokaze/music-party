//! 邀请链接归谁打开：写一个自己的 .desktop，再在 mimeapps.list 里指给它。只动当前用户的文件
use super::{Owner, SCHEME, program};
use std::fs;
use std::path::{Path, PathBuf};

const ID: &str = "music-party.desktop";
const LIST: &str = "[Default Applications]";
/// 接手前是谁在用，关掉时还给它
const BEFORE: &str = "X-MusicParty-Before";

/// 本程序的位置。AppImage 里的程序在临时挂载的目录，要用它外面那个文件
pub(in crate::core) fn place() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file()).or_else(|| std::env::current_exe().ok())
}
pub(in crate::core) fn config() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| Some(std::env::home_dir()?.join(".config")))
}
fn data() -> Option<PathBuf> {
    Some(crate::core::account::data_dir().parent()?.to_path_buf())
}

/// .desktop 里的一行命令，路径里的空格和引号都要写成它认的样子
pub(in crate::core) fn entry(exe: &Path, args: &str, more: &str) -> String {
    let exe: String = exe.to_string_lossy().chars().flat_map(|c| if "\"`$\\".contains(c) { vec!['\\', '\\', c] } else if c == '%' { vec!['%', '%'] } else { vec![c] }).collect();
    format!("[Desktop Entry]\nType=Application\nName=Music Party\nName[zh_CN]=一起听\nName[zh_TW]=一起聽\nExec=\"{exe}\" {args}\nIcon=music-party\nTerminal=false\nCategories=AudioVideo;Audio;Player;\nStartupWMClass=music-party\n{more}")
}
/// 找一项的值，只看给定的那一段
pub(in crate::core) fn value<'a>(text: &'a str, part: &str, key: &str) -> Option<&'a str> {
    text.lines().map(str::trim).skip_while(|l| *l != part).skip(1).take_while(|l| !l.starts_with('[')).find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == key).map(|(_, v)| v.trim()))
}
/// 改一项的值，空的就是去掉。别的行一个字不动
fn change(text: &str, part: &str, key: &str, to: Option<&str>) -> String {
    let mut out: Vec<String> = vec![];
    let (mut inside, mut done) = (false, to.is_none());
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            if inside && !done {
                // 空行留在段尾
                let at = out.iter().rposition(|l| !l.trim().is_empty()).map_or(0, |i| i + 1);
                out.insert(at, format!("{key}={}", to.unwrap()));
                done = true
            }
            inside = t == part
        } else if inside && t.split_once('=').is_some_and(|(k, _)| k.trim() == key) {
            if !done {
                out.push(format!("{key}={}", to.unwrap()));
                done = true
            }
            continue;
        }
        out.push(l.into())
    }
    if !done {
        if !inside { out.push(part.into()) }
        out.push(format!("{key}={}", to.unwrap()))
    }
    out.join("\n") + "\n"
}
/// 写到旁边再改名，不会留下半个文件
pub(in crate::core) fn put(path: &Path, text: &str) -> bool {
    let tmp = path.with_extension("music-party-tmp");
    path.parent().is_some_and(|d| fs::create_dir_all(d).is_ok()) && fs::write(&tmp, text).is_ok() && fs::rename(tmp, path).is_ok()
}

struct Files {
    list: PathBuf,
    ours: PathBuf,
}
fn files() -> Option<Files> {
    Some(Files { list: config()?.join("mimeapps.list"), ours: data()?.join("applications").join(ID) })
}
fn mime() -> String {
    format!("x-scheme-handler/{SCHEME}")
}
impl Files {
    fn now(&self) -> Option<String> {
        value(&fs::read_to_string(&self.list).ok()?, LIST, &mime()).and_then(|v| v.split(';').next()).filter(|v| !v.is_empty()).map(String::from)
    }
    fn exe(&self) -> Option<PathBuf> {
        value(&fs::read_to_string(&self.ours).ok()?, "[Desktop Entry]", "Exec").map(|c| program(c).into())
    }
    fn owner(&self) -> Owner {
        match self.now() {
            Some(id) if id != ID => Owner::Other,
            Some(_) if self.exe().is_some_and(|p| p.exists()) => Owner::Us,
            Some(_) => Owner::Moved,
            None => Owner::Nobody,
        }
    }
    fn claim(&self, exe: &Path) -> bool {
        // 接手过一次再来，记着的还是最早那个
        let before = match self.now() {
            Some(id) if id != ID => Some(id),
            _ => fs::read_to_string(&self.ours).ok().and_then(|t| value(&t, "[Desktop Entry]", BEFORE).map(String::from)),
        };
        let more = format!("MimeType={};\n{}", mime(), before.map(|b| format!("{BEFORE}={b}\n")).unwrap_or_default());
        put(&self.ours, &entry(exe, "%u", &more)) && put(&self.list, &change(&fs::read_to_string(&self.list).unwrap_or_default(), LIST, &mime(), Some(ID)))
    }
    /// 现在已经不归本程序管的不动
    fn release(&self) -> bool {
        let before = fs::read_to_string(&self.ours).ok().and_then(|t| value(&t, "[Desktop Entry]", BEFORE).map(String::from));
        let back = self.now().as_deref() != Some(ID) || put(&self.list, &change(&fs::read_to_string(&self.list).unwrap_or_default(), LIST, &mime(), before.as_deref()));
        back && (!self.ours.exists() || fs::remove_file(&self.ours).is_ok())
    }
}

pub fn owner() -> Owner {
    files().map_or(Owner::Nobody, |f| f.owner())
}
pub fn claim() -> bool {
    let done = files().zip(place()).is_some_and(|(f, exe)| f.claim(&exe));
    if let (true, Some(d)) = (done, data()) {
        let icon = d.join("icons/hicolor/256x256/apps/music-party.png");
        if !icon.exists() && icon.parent().is_some_and(|p| fs::create_dir_all(p).is_ok()) {
            let _ = fs::write(icon, crate::core::desk::ICON);
        }
        // 有的桌面要更新一下才认得，没有这个命令也不要紧
        std::thread::spawn(move || std::process::Command::new("update-desktop-database").arg(d.join("applications")).output());
    }
    done
}
pub fn release() -> bool {
    files().is_none_or(|f| f.release())
}
/// 不要这个程序了：只撤掉登记给这个文件的
pub fn forget() {
    if files().zip(place()).is_some_and(|(f, exe)| f.exe() == Some(exe)) {
        release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_one_line_only() {
        let old = "[Added Associations]\nx=1\n\n[Default Applications]\ntext/html=a.desktop\nx=2\n\n[Other]\nx=3\n";
        assert_eq!(value(old, LIST, "x"), Some("2"));
        let new = change(old, LIST, "x", Some("9"));
        assert_eq!(new, old.replace("x=2", "x=9"));
        assert_eq!(change(old, LIST, "x", None), old.replace("x=2\n", ""));
        assert_eq!(change(old, LIST, "y", Some("1")), old.replace("x=2\n", "x=2\ny=1\n"));
        assert_eq!(change("", LIST, "y", Some("1")), "[Default Applications]\ny=1\n");
        assert_eq!(change("[Default Applications]\nz=1", LIST, "y", Some("1")), "[Default Applications]\nz=1\ny=1\n");
    }
    #[test]
    fn claims_and_gives_back() {
        let dir = std::env::temp_dir().join(format!("mp-outside-{}", std::process::id()));
        let f = Files { list: dir.join("mimeapps.list"), ours: dir.join("apps").join(ID) };
        let exe = std::env::current_exe().unwrap();
        assert_eq!(f.owner(), Owner::Nobody);
        assert!(f.claim(&exe) && f.claim(&exe));
        assert_eq!((f.owner(), f.exe()), (Owner::Us, Some(exe.clone())));
        assert!(f.release() && !f.ours.exists() && f.now().is_none());
        // 本来是别人的：接手两次也记得原来是谁，关掉时还回去
        let theirs = format!("{LIST}\n{}=other.desktop\n", mime());
        fs::write(&f.list, &theirs).unwrap();
        assert_eq!(f.owner(), Owner::Other);
        assert!(f.claim(&exe) && f.claim(&exe) && f.release());
        assert_eq!(fs::read_to_string(&f.list).unwrap(), theirs);
        // 又被别人拿走的，不去动它
        assert!(f.claim(&exe) && fs::write(&f.list, &theirs).is_ok() && f.release());
        assert_eq!(fs::read_to_string(&f.list).unwrap(), theirs);
        assert!(f.claim(Path::new("/gone/music-party")));
        assert_eq!(f.owner(), Owner::Moved);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn writes_paths_the_way_desktops_read_them() {
        assert!(entry(Path::new("/a b/m$p%"), "%u", "").contains("Exec=\"/a b/m\\\\$p%%\" %u\n"));
    }
}
