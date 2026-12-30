//! 快捷键：能做哪些事、默认是哪几个键、怎么写成文字和系统的键码。注册在 desk 里，界面在 ui/keys。
use crate::core::tongue::tr;
use crate::tf;
use super::desk::Act;
use std::collections::BTreeMap;

/// 一组按键。`key` 用界面库的叫法：p、space、left、f5
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: String,
}
impl Chord {
    pub fn parse(s: &str) -> Option<Self> {
        let mut out = Self { ctrl: false, alt: false, shift: false, win: false, key: String::new() };
        let mut all: Vec<_> = s.split(' ').filter(|x| !x.is_empty()).collect();
        out.key = all.pop()?.to_string();
        for m in all {
            match m {
                "ctrl" => out.ctrl = true,
                "alt" => out.alt = true,
                "shift" => out.shift = true,
                "win" => out.win = true,
                _ => return None,
            }
        }
        out.vk().map(|_| out)
    }
    fn words(&self) -> Vec<&str> {
        [(self.ctrl, "ctrl"), (self.alt, "alt"), (self.shift, "shift"), (self.win, "win"), (true, self.key.as_str())].into_iter().filter(|x| x.0).map(|x| x.1).collect()
    }
    /// 存进偏好里的写法
    pub fn save(&self) -> String {
        self.words().join(" ")
    }
    /// 给人看的写法
    pub fn show(&self) -> String {
        let name = |w: &str| match w {
            "ctrl" => "Ctrl".into(),
            "alt" => "Alt".into(),
            "shift" => "Shift".into(),
            "win" => "Win".into(),
            "space" => tr("空格").into(),
            "left" => "←".into(),
            "right" => "→".into(),
            "up" => "↑".into(),
            "down" => "↓".into(),
            "home" => "Home".into(),
            "end" => "End".into(),
            "insert" => "Insert".into(),
            "pageup" => "PageUp".into(),
            "pagedown" => "PageDown".into(),
            k => k.to_uppercase(),
        };
        self.words().into_iter().map(name).collect::<Vec<String>>().join(" ")
    }
    pub fn bare(&self) -> bool {
        !(self.ctrl || self.alt || self.win)
    }
    fn is_f(&self) -> bool {
        self.key.len() > 1 && self.key.starts_with('f')
    }
    /// 系统键码；不认识的键不能用
    pub fn vk(&self) -> Option<u32> {
        let k = self.key.as_str();
        Some(match k {
            "space" => 0x20,
            "pageup" => 0x21,
            "pagedown" => 0x22,
            "end" => 0x23,
            "home" => 0x24,
            "left" => 0x25,
            "up" => 0x26,
            "right" => 0x27,
            "down" => 0x28,
            "insert" => 0x2D,
            ";" => 0xBA,
            "=" => 0xBB,
            "," => 0xBC,
            "-" => 0xBD,
            "." => 0xBE,
            "/" => 0xBF,
            "`" => 0xC0,
            "[" => 0xDB,
            "\\" => 0xDC,
            "]" => 0xDD,
            "'" => 0xDE,
            _ if self.is_f() => 0x6F + k[1..].parse::<u32>().ok().filter(|n| (1..=24).contains(n))?,
            _ => match k.as_bytes() {
                [b @ (b'a'..=b'z' | b'0'..=b'9')] => b.to_ascii_uppercase() as u32,
                _ => return None,
            },
        })
    }
    /// RegisterHotKey 的修饰键
    pub fn mods(&self) -> u32 {
        self.alt as u32 | (self.ctrl as u32) << 1 | (self.shift as u32) << 2 | (self.win as u32) << 3
    }
}

/// 一件可以设快捷键的事。`here` 窗口里的默认键，`all` 全局的默认键；`all` 为 None 表示没有全局的
pub struct Job {
    pub id: &'static str,
    pub name: &'static str,
    pub act: Act,
    here: &'static str,
    all: Option<&'static str>,
}
const fn job(id: &'static str, name: &'static str, act: Act, here: &'static str, all: Option<&'static str>) -> Job {
    Job { id, name, act, here, all }
}
pub const JOBS: [Job; 11] = [
    job("toggle", "播放或暂停", Act::Toggle, "space", Some("ctrl alt p")),
    job("prev", "上一首", Act::Prev, "", Some("ctrl alt left")),
    job("next", "下一首", Act::Next, "", Some("ctrl alt right")),
    job("back", "后退 5 秒", Act::Back, "left", Some("")),
    job("ahead", "快进 5 秒", Act::Ahead, "right", Some("")),
    job("louder", "调大音量", Act::Louder, "up", Some("ctrl alt up")),
    job("softer", "调小音量", Act::Softer, "down", Some("ctrl alt down")),
    job("love", "喜欢", Act::Love, "", Some("ctrl alt l")),
    job("mini", "小窗模式", Act::Mini, "", Some("ctrl alt m")),
    job("words", "桌面歌词", Act::Words, "", Some("ctrl alt d")),
    job("find", "搜索", Act::Find, "ctrl f", None),
];

/// 改过的键，没改过的用默认的。键是 `here.toggle`、`all.toggle` 这样，空的表示不设
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Binds(pub BTreeMap<String, String>);
impl Binds {
    fn slot(i: usize, all: bool) -> String {
        format!("{}.{}", if all { "all" } else { "here" }, JOBS[i].id)
    }
    pub fn get(&self, i: usize, all: bool) -> Option<Chord> {
        let own = self.0.get(&Self::slot(i, all)).map(String::as_str);
        let first = if all { JOBS[i].all.unwrap_or("") } else { JOBS[i].here };
        // 存坏了的当作没改过
        match own {
            Some("") => None,
            Some(s) => Chord::parse(s).or_else(|| Chord::parse(first)),
            None => Chord::parse(first),
        }
    }
    /// 这件事能不能设全局的
    pub fn can(i: usize) -> bool {
        JOBS[i].all.is_some()
    }
    /// 设成 `k`，None 为不设。不合适时说明原因，什么都不改
    pub fn set(&mut self, i: usize, all: bool, k: Option<Chord>) -> Result<(), String> {
        if let Some(k) = &k {
            if k.vk().is_none() {
                return Err(tr("这个键不能用作快捷键").into());
            }
            if all && k.bare() && !k.is_f() {
                return Err(tr("全局快捷键要带上 Ctrl、Alt 或 Win，或者用 F1 到 F12，不然会影响别的程序打字").into());
            }
            if k.ctrl && !k.alt && !k.win && matches!(k.key.as_str(), "a" | "c" | "v" | "x" | "z" | "y" | "=" | "-" | "0") {
                return Err(tf!("{} 已经用来编辑文字或缩放了", k.show()));
            }
            if let Some(j) = (0..JOBS.len()).find(|j| *j != i && (self.get(*j, true).as_ref() == Some(k) || self.get(*j, false).as_ref() == Some(k))) {
                return Err(tf!("{} 已经用在“{}”上了", k.show(), tr(JOBS[j].name)));
            }
        }
        self.0.insert(Self::slot(i, all), k.map_or(String::new(), |k| k.save()));
        Ok(())
    }
    /// 窗口里按下 `k` 该做什么
    pub fn find(&self, k: &Chord) -> Option<Act> {
        (0..JOBS.len()).find(|i| self.get(*i, false).as_ref() == Some(k)).map(|i| JOBS[i].act)
    }
    /// 要注册的全局快捷键：第几件事、键
    pub fn global(&self) -> Vec<(usize, Chord)> {
        (0..JOBS.len()).filter(|i| JOBS[*i].all.is_some()).filter_map(|i| Some((i, self.get(i, true)?))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_round_trip() {
        for (s, show, vk, mods) in [("ctrl alt p", "Ctrl Alt P", 0x50, 3), ("space", "空格", 0x20, 0), ("shift win f12", "Shift Win F12", 0x7B, 12), ("alt left", "Alt ←", 0x25, 1), ("ctrl -", "Ctrl -", 0xBD, 2)] {
            let c = Chord::parse(s).unwrap();
            assert_eq!((c.save().as_str(), c.show().as_str(), c.vk().unwrap(), c.mods()), (s, show, vk, mods));
        }
        for bad in ["", "ctrl", "ctrl alt", "hyper p", "f25", "enter", "字"] {
            assert!(Chord::parse(bad).is_none(), "{bad}")
        }
        // 默认的都认得，也没有重复
        let b = Binds::default();
        let all: Vec<_> = (0..JOBS.len()).flat_map(|i| [b.get(i, true), b.get(i, false)]).flatten().map(|c| c.save()).collect();
        assert_eq!(all.iter().collect::<std::collections::HashSet<_>>().len(), all.len());
        assert_eq!((b.global().len(), all.len()), (8, 14));
    }
    #[test]
    fn rebinding_refuses_clashes() {
        let mut b = Binds::default();
        let k = |s| Chord::parse(s);
        assert!(b.set(1, false, k("space")).unwrap_err().contains("播放或暂停"));
        assert!(b.set(1, true, k("j")).is_err() && b.set(1, true, k("shift j")).is_err());
        assert!(b.set(1, false, k("ctrl c")).is_err() && b.set(1, false, k("ctrl =")).is_err());
        assert!(b.0.is_empty());
        b.set(1, false, k("j")).unwrap();
        b.set(1, true, k("f9")).unwrap();
        assert_eq!(b.find(&k("j").unwrap()), Some(Act::Prev));
        // 原来的键空出来，可以给别的用
        b.set(0, false, None).unwrap();
        assert_eq!(b.find(&k("space").unwrap()), None);
        b.set(2, false, k("space")).unwrap();
        assert_eq!(b.find(&k("space").unwrap()), Some(Act::Next));
        // 设成和自己一样的没关系
        b.set(2, false, k("space")).unwrap();
        b.0.insert("here.back".into(), "乱 写".into());
        assert_eq!(b.get(3, false), k("left"));
    }
}
