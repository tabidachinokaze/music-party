//! 界面语言。代码里直接写简体中文，它同时是查译文的钥匙；译文在 `words.tsv`，一行一条：
//! 简体、英文、日文、繁体，用制表符分开。
//!
//! 同一个词在别处要译得不一样，在后面加 `##说明` 区分，简体显示时去掉。
//!
//! 译文里 `{}` 按顺序填，`{0}` 指定第几个，`{0|song|songs}` 按第几个是不是 1 选单复数。
use std::{
    collections::HashMap,
    fmt::Display,
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering::Relaxed},
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(u8)]
pub enum Tongue {
    #[default]
    Hans,
    Hant,
    En,
    Ja,
}
use Tongue::*;

/// 设置里能选的：记下的名字、显示的名字。显示用它自己的语言，看不懂现在的界面也找得到
pub const ALL: [(Tongue, &str, &str); 4] = [(Hans, "zh-CN", "简体中文"), (Hant, "zh-TW", "繁體中文"), (En, "en", "English"), (Ja, "ja", "日本語")];

static NOW: AtomicU8 = AtomicU8::new(0);

pub fn now() -> Tongue {
    [Hans, Hant, En, Ja][NOW.load(Relaxed) as usize]
}
pub fn speak(l: Tongue) {
    NOW.store(l as u8, Relaxed)
}
/// 按设置定语言；没选过就跟随系统
pub fn settle(want: &str) {
    speak(ALL.iter().find(|a| a.1 == want).map_or_else(|| pick(system().iter().map(String::as_str)), |a| a.0))
}
/// 系统语言按喜好排好了，取第一个我们有的，都没有就用英文
pub fn pick<'a>(tags: impl Iterator<Item = &'a str>) -> Tongue {
    for tag in tags {
        let tag = tag.split(['.', '@']).next().unwrap_or_default().replace('_', "-").to_lowercase();
        let mut parts = tag.split('-');
        match parts.next() {
            Some("zh") => {
                let rest: Vec<_> = parts.collect();
                let hant = rest.contains(&"hant") || !rest.contains(&"hans") && rest.iter().any(|p| ["tw", "hk", "mo"].contains(p));
                return if hant { Hant } else { Hans };
            }
            Some("ja") => return Ja,
            Some("en") => return En,
            _ => {}
        }
    }
    En
}
/// 界面字体。日文和繁体各有写法不同的字，用自己的字体才对
pub fn face() -> &'static str {
    if cfg!(windows) {
        match now() {
            Hans | En => "Microsoft YaHei UI",
            Hant => "Microsoft JhengHei UI",
            Ja => "Yu Gothic UI",
        }
    } else {
        match now() {
            Hans | En => "Noto Sans CJK SC",
            Hant => "Noto Sans CJK TC",
            Ja => "Noto Sans CJK JP",
        }
    }
}
#[cfg(windows)]
fn system() -> Vec<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserPreferredUILanguages(flags: u32, count: *mut u32, buf: *mut u16, size: *mut u32) -> i32;
    }
    const NAMES: u32 = 8;
    let (mut n, mut size, mut buf) = (0, 1024, vec![0u16; 1024]);
    if unsafe { GetUserPreferredUILanguages(NAMES, &mut n, buf.as_mut_ptr(), &mut size) } == 0 {
        return vec![];
    }
    String::from_utf16_lossy(&buf[..size as usize]).split('\0').filter(|s| !s.is_empty()).map(Into::into).collect()
}
#[cfg(not(windows))]
fn system() -> Vec<String> {
    let var = |k| std::env::var(k).ok().filter(|v| !v.is_empty());
    // 和 gettext 一样：LANGUAGE 排在最前，可以写好几个
    let main = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|&k| var(k));
    var("LANGUAGE").iter().flat_map(|l| l.split(':')).map(Into::into).chain(main).collect()
}

fn book() -> &'static HashMap<&'static str, [&'static str; 3]> {
    static BOOK: OnceLock<HashMap<&'static str, [&'static str; 3]>> = OnceLock::new();
    BOOK.get_or_init(|| {
        include_str!("words.tsv")
            .lines()
            .filter_map(|l| {
                // 有换行的极少，写成 \\n，读的时候换回来
                let mut p = l.split('\t').map(|w| if w.contains("\\n") { &*w.replace("\\n", "\n").leak() } else { w });
                Some((p.next()?, [p.next()?, p.next()?, p.next()?]))
            })
            .collect()
    })
}
/// 这句话在现在的语言里怎么说。没有译文的照原样
pub fn tr(key: &'static str) -> &'static str {
    let i = match now() {
        Hans => return key.split("##").next().unwrap_or(key),
        En => 0,
        Ja => 1,
        Hant => 2,
    };
    book().get(key).map_or(key, |l| l[i])
}
/// 同上，用在存下来再显示的话上：认得就译，不认得（例如网易云回的话）照原样
pub fn known(s: &str) -> &str {
    book().get_key_value(s).map_or(s, |(k, _)| tr(k))
}
pub fn fill(key: &'static str, with: &[&dyn Display]) -> String {
    put(tr(key), with)
}
fn put(form: &str, with: &[&dyn Display]) -> String {
    let (mut out, mut rest, mut n) = (String::with_capacity(form.len() + 16), form, 0);
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find('}') else { break };
        let mut p = rest[i + 1..i + j].split('|');
        let at = p.next().and_then(|s| s.parse().ok()).unwrap_or_else(|| {
            n += 1;
            n - 1
        });
        if let Some(v) = with.get(at).map(|v| v.to_string()) {
            match (p.next(), p.next()) {
                (Some(one), Some(many)) => out.push_str(if v == "1" { one } else { many }),
                _ => out.push_str(&v),
            }
        }
        rest = &rest[i + j + 1..]
    }
    out + rest
}
/// 带空位的一句话：`tf!("还有 {} 首", n)`
#[macro_export]
macro_rules! tf {
    ($key:literal $(, $v:expr)* $(,)?) => { $crate::core::tongue::fill($key, &[$(&$v as &dyn std::fmt::Display),*]) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_system() {
        let p = |l: &[&str]| pick(l.iter().copied());
        assert_eq!((p(&["zh-CN"]), p(&["zh-Hans-HK"]), p(&["zh"])), (Hans, Hans, Hans));
        assert_eq!((p(&["zh-TW"]), p(&["zh_HK.UTF-8"]), p(&["zh-Hant-CN"])), (Hant, Hant, Hant));
        // 不认得的跳过，看后面还喜欢什么
        assert_eq!((p(&["fr-FR", "ja_JP.UTF-8@x"]), p(&["en_US.UTF-8", "ja"]), p(&["C", "ko"]), p(&[])), (Ja, En, En, En));
    }
    #[test]
    fn fills_the_blanks() {
        assert_eq!(put("{} {0|song|songs}", &[&1]), "1 song");
        assert_eq!(put("{} {0|song|songs}, {}", &[&2, &"x"]), "2 songs, x");
        assert_eq!(put("{1}「{2}」を{0}", &[&"a", &"b", &"{}"]), "b「{}」をa");
        assert_eq!(put("没有空位", &[]), "没有空位");
    }

    /// 源码里每一句界面文字都要有三种译文，空位一个不多一个不少
    #[test]
    fn every_word_is_translated() {
        let cjk = |s: &str| s.chars().any(|c| matches!(c, '\u{3000}'..='\u{303f}' | '\u{4e00}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}' | '“' | '”' | '…'));
        let slots = |s: &str| {
            let (mut plain, mut seen) = (0, std::collections::BTreeSet::new());
            for p in s.split('{').skip(1) {
                let k = p.split('}').next().unwrap();
                if k.is_empty() { plain += 1 } else if let Ok(n) = k.split('|').next().unwrap().parse::<usize>() { seen.insert((n, k.contains('|'))); }
            }
            // 选单复数的不算占一格
            plain + seen.iter().filter(|s| !s.1).count()
        };
        let mut lacking = vec![];
        for dir in ["src/ui", "src/core"] {
            for f in std::fs::read_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(dir)).unwrap() {
                let path = f.unwrap().path();
                let s = std::fs::read_to_string(&path).unwrap_or_default();
                let s = s.split("mod tests").next().unwrap();
                for mark in ["tr(\"", "tf!(\""] {
                    for p in s.split(mark).skip(1) {
                        let k = p.split('"').next().unwrap();
                        if cjk(k) && !book().contains_key(k.replace("\\n", "\n").as_str()) { lacking.push(format!("{}: {k}", path.display())) }
                    }
                }
            }
        }
        assert!(lacking.is_empty(), "words.tsv 里没有：{lacking:#?}");
        for (k, l) in book() {
            for w in l {
                assert!(!w.is_empty() && slots(w) == slots(k), "空位对不上：{k} / {w}");
            }
        }
    }
}
