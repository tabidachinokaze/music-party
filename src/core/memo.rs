//! 记住上次的状态：偏好一份，自己的队列每个账号一份。只存在本机，不含登录信息。
use super::{account::data_dir, model::Song};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// 0–100
    pub volume: f32,
    /// 0 顺序，1 单曲，2 随机
    pub repeat: u8,
    pub level: String,
    /// 音量均衡，默认开
    pub even: bool,
    /// 选定的输出设备：编号和名字，没有就是跟随系统
    pub out: Option<[String; 2]>,
    pub translate: bool,
    /// 歌词下面显示罗马音
    pub romaji: bool,
    /// 关窗后留在托盘
    pub tray: bool,
    /// 记住主窗口的位置和大小，默认不记
    pub place: bool,
    /// 点网页上的邀请时用本程序打开
    pub links: bool,
    /// 已经提示过“还在托盘里”
    pub told: bool,
    /// 有新私信或被 @ 时提醒
    pub notify: bool,
    /// 哪些账号打开了“把听歌时长报给网易云”，默认都不报
    pub report: Vec<u64>,
    /// 全局快捷键，默认关
    pub keys: bool,
    /// 改过的快捷键
    pub binds: std::collections::BTreeMap<String, String>,
    /// 桌面歌词
    pub band: Band,
    /// 小窗的左上角在哪
    pub mini_at: Option<[i32; 2]>,
    /// 0 浅色，1 深色，2 跟随系统
    pub theme: u8,
    /// 自动检查更新
    pub renew: bool,
    /// 不再提醒的那个新版本
    pub skip: String,
    /// 界面语言，空的就是跟随系统
    pub lang: String,
    /// 界面缩放，百分比
    pub zoom: u32,
    /// 背景图的模糊与淡化程度，各三档
    pub blur: u8,
    pub veil: u8,
    pub recent: Vec<String>,
    /// 上次使用的账号
    pub uid: String,
}
impl Default for Prefs {
    fn default() -> Self {
        Self { volume: 70., repeat: 0, level: "exhigh".into(), even: true, out: None, translate: false, romaji: false, tray: true, place: false, links: false, told: false, notify: true, report: vec![], keys: false, binds: Default::default(), band: Band::default(), mini_at: None, theme: 0, renew: true, skip: String::new(), lang: String::new(), zoom: 100, blur: 1, veil: 1, recent: vec![], uid: String::new() }
    }
}

/// 桌面歌词的样子：开没开、锁没锁、左上角在哪、第几档字号、第几种颜色
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Band {
    pub on: bool,
    pub lock: bool,
    pub at: Option<[i32; 2]>,
    pub size: u8,
    pub tint: u8,
    /// 没有逐字时间的歌按句子长短估算
    pub guess: bool,
}
impl Default for Band {
    fn default() -> Self {
        Self { on: false, lock: false, at: None, size: 2, tint: 0, guess: true }
    }
}

/// 主窗口：没有最大化时的左、上、宽、高，以及是不是最大化
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Frame {
    pub at: Option<[f32; 4]>,
    pub full: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub songs: Vec<Song>,
    pub idx: usize,
    /// 这份队列是私人漫游或心动模式
    pub drift: bool,
    /// 是心动模式时，依据的歌单
    pub heart: u64,
}

/// MP_STATE 供自检使用，避免改动用户平时的状态
pub(super) fn dir() -> PathBuf {
    std::env::var_os("MP_STATE").map(PathBuf::from).unwrap_or_else(data_dir)
}
/// 没有或损坏时用默认值
fn read<T: DeserializeOwned + Default>(name: &str) -> T {
    std::fs::read(dir().join(name)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
fn write<T: Serialize>(name: &str, v: &T) -> std::io::Result<()> {
    std::fs::create_dir_all(dir())?;
    let (path, tmp) = (dir().join(name), dir().join(format!("{name}.tmp")));
    std::fs::write(&tmp, serde_json::to_vec(v)?)?;
    std::fs::rename(tmp, path)
}

pub fn prefs() -> Prefs {
    let mut p: Prefs = read("prefs.json");
    p.volume = p.volume.clamp(0., 100.);
    p.zoom = p.zoom.clamp(80, 150);
    (p.theme, p.blur, p.veil) = (p.theme.min(2), p.blur.min(2), p.veil.min(2));
    p
}
pub fn save_prefs(p: &Prefs) {
    let _ = write("prefs.json", p);
}
pub fn frame() -> Frame {
    read("window.json")
}
pub fn save_frame(f: &Frame) {
    let _ = write("window.json", f);
}
pub fn queue(uid: u64) -> Kept {
    let mut k: Kept = read(&format!("queue-{uid}.json"));
    k.idx = k.idx.min(k.songs.len().saturating_sub(1));
    k
}
pub fn save_queue(uid: u64, songs: &[Song], idx: usize, drift: bool, heart: u64) {
    let _ = write(&format!("queue-{uid}.json"), &Kept { songs: songs.to_vec(), idx, drift, heart });
}

/// 听过的一首歌和时间（毫秒）
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Heard {
    pub song: Song,
    pub at: u64,
}
/// 合并两份记录：同一首只留最近一次，新的在前，最多 300 首
pub fn merge(a: Vec<Heard>, b: Vec<Heard>) -> Vec<Heard> {
    let mut all: Vec<_> = a.into_iter().chain(b).collect();
    all.sort_by_key(|h| std::cmp::Reverse(h.at));
    // 旧版本的记录里没有分开的歌手，另一份有就补上
    let who: std::collections::HashMap<_, _> = all.iter().filter(|h| !h.song.artists.is_empty()).map(|h| (h.song.id, h.song.artists.clone())).collect();
    let mut seen = std::collections::HashSet::new();
    all.retain(|h| seen.insert(h.song.id));
    for h in all.iter_mut().filter(|h| h.song.artists.is_empty()) {
        h.song.artists = who.get(&h.song.id).cloned().unwrap_or_default()
    }
    all.truncate(300);
    all
}
pub fn heard(uid: u64) -> Vec<Heard> {
    read(&format!("heard-{uid}.json"))
}
pub fn save_heard(uid: u64, l: &[Heard]) {
    let _ = write(&format!("heard-{uid}.json"), &l);
}
/// 退出登录时删掉这个账号留在本机的记录
pub fn forget(uid: u64) {
    for name in ["queue", "heard"] {
        let _ = std::fs::remove_file(dir().join(format!("{name}-{uid}.json")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heard_keeps_the_latest() {
        let h = |id, at| Heard { song: Song { id, ..Default::default() }, at };
        let l = merge(vec![h(1, 50), h(2, 40)], vec![h(2, 60), h(3, 10), h(1, 20)]);
        assert_eq!(l.iter().map(|h| (h.song.id, h.at)).collect::<Vec<_>>(), [(2, 60), (1, 50), (3, 10)]);
        assert_eq!(merge((0..400).map(|i| h(i, i)).collect(), vec![]).len(), 300);
    }

    #[test]
    fn old_or_partial_files_still_load() {
        let p: Prefs = serde_json::from_str(r#"{"volume": 30, "unknown": 1}"#).unwrap();
        assert_eq!((p.volume, p.tray, p.level.as_str()), (30., true, "exhigh"));
        assert!(p.report.is_empty() && !p.keys, "这两样要自己打开");
        let song = Song { id: 7, name: "歌".into(), ms: 9, ..Default::default() };
        let k = Kept { songs: vec![song], idx: 0, drift: true, heart: 9 };
        assert_eq!(serde_json::from_slice::<Kept>(&serde_json::to_vec(&k).unwrap()).unwrap(), k);
    }
}
