//! 往音乐云盘上传和从里面删除。
//! 上传分五步：查重、领凭据、传文件、登记、发布。发布之前云盘里没有任何变化。
use crate::core::tongue::tr;
use super::{
    api::{Api, Error, Res, runtime},
    media::{Load, grant, hex, put},
    model::{num, text},
};
use md5::{Digest, Md5};
use ncm_api_rs::CryptoType;
use serde_json::json;
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
};
use symphonia::core::{
    formats::FormatOptions,
    io::MediaSourceStream,
    meta::{MetadataOptions, StandardTagKey, Tag},
    probe::Hint,
};

/// 官方客户端单个文件的上限
const MAX: u64 = 500 << 20;
const BUCKET: &str = "jd-musicrep-privatecloud-audio-public";
/// 这个桶所在机房的上传地址。官方的查询接口给的也是它，只是写成了不加密的
const HOST: &str = "nosup-jd1.127.net";
const KINDS: [&str; 9] = ["mp3", "flac", "wav", "m4a", "aac", "ogg", "ape", "wma", "aiff"];
/// 各家下载下来的加密文件，换了播放器就放不了
const LOCKED: [&str; 8] = ["ncm", "qmc0", "qmc3", "qmcflac", "mflac", "mgg", "kgm", "kwm"];

/// 准备上传的一首歌
#[derive(Clone, Debug, PartialEq)]
pub struct Tune {
    pub path: PathBuf,
    /// 带扩展名的文件名
    pub file: String,
    pub ext: String,
    pub name: String,
    pub artist: String,
    pub album: String,
    pub size: u64,
}

/// 传到哪里了。界面和网络线程共用
#[derive(Default)]
pub struct Flow {
    sent: AtomicU64,
    stop: AtomicBool,
    sealed: AtomicBool,
}
impl Flow {
    pub fn sent(&self) -> u64 {
        self.sent.load(Relaxed)
    }
    #[cfg(feature = "shot")]
    pub fn reach(&self, n: u64) {
        self.sent.store(n, Relaxed)
    }
    pub fn stop(&self) {
        self.stop.store(true, Relaxed)
    }
    pub fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }
    /// 文件已经传完、正在登记，这时停不下来了
    pub fn sealed(&self) -> bool {
        self.sealed.load(Relaxed)
    }
}

/// 老歌的标签常用 GBK 写，却被当成西文读出来；看着像就转回去
fn mend(s: &str) -> String {
    let s = s.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    let raw: Option<Vec<u8>> = s.chars().map(|c| u8::try_from(c as u32).ok()).collect();
    let Some(raw) = raw.filter(|r| r.iter().any(|b| *b >= 0x80)) else { return s.into() };
    // 两个字节都在常用汉字区才算，免得把 Björk 认错
    let mut i = 0;
    while i < raw.len() {
        if raw[i] < 0x80 {
            i += 1
        } else if raw[i] >= 0xA1 && raw.get(i + 1).is_some_and(|b| *b >= 0xA1) {
            i += 2
        } else {
            return s.into();
        }
    }
    let (out, _, bad) = encoding_rs::GBK.decode(&raw);
    if bad { s.into() } else { out.into_owned() }
}

/// 歌名、歌手、专辑，没写的为空
fn tags(path: &Path, ext: &str) -> [String; 3] {
    let mut out = [const { String::new() }; 3];
    let Ok(f) = File::open(path) else { return out };
    let mut hint = Hint::new();
    hint.with_extension(ext);
    let from = MediaSourceStream::new(Box::new(f), Default::default());
    let Ok(mut p) = symphonia::default::get_probe().format(&hint, from, &FormatOptions::default(), &MetadataOptions::default()) else { return out };
    let mut take = |all: &[Tag]| {
        for t in all {
            let i = match t.std_key {
                Some(StandardTagKey::TrackTitle) => 0,
                Some(StandardTagKey::Artist) => 1,
                Some(StandardTagKey::Album) => 2,
                _ => continue,
            };
            if out[i].is_empty() {
                out[i] = mend(&t.value.to_string())
            }
        }
    };
    if let Some(m) = p.format.metadata().skip_to_latest() {
        take(m.tags())
    }
    if let Some(m) = p.metadata.get().as_mut().and_then(|m| m.skip_to_latest()) {
        take(m.tags())
    }
    out
}

impl Tune {
    pub fn read(path: &Path) -> Result<Self, String> {
        let info = std::fs::metadata(path).map_err(|_| tr("读不到这个文件"))?;
        if !info.is_file() {
            return Err(tr("这是文件夹，请选里面的歌").into());
        }
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if LOCKED.contains(&ext.as_str()) {
            return Err(tr("这是加密的下载文件，传上去也放不了").into());
        }
        if !KINDS.contains(&ext.as_str()) {
            return Err(tr("不是能上传的音乐文件").into());
        }
        if info.len() == 0 {
            return Err(tr("这个文件是空的").into());
        }
        if info.len() > MAX {
            return Err(tr("单个文件不能超过 500 MB").into());
        }
        let part = |s: Option<&std::ffi::OsStr>| s.map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let stem = part(path.file_stem());
        let [mut name, mut artist, album] = tags(path, &ext);
        if name.is_empty() {
            // 下载的歌大多叫“歌手 - 歌名”
            match stem.split_once(" - ").filter(|(a, b)| !a.trim().is_empty() && !b.trim().is_empty()) {
                Some((a, b)) => {
                    name = b.trim().into();
                    if artist.is_empty() { artist = a.trim().into() }
                }
                None => name = stem,
            }
        }
        Ok(Self { path: path.into(), file: part(path.file_name()), ext, name, artist, album, size: info.len() })
    }
}

fn md5_of(path: &Path, flow: &Flow) -> Res<String> {
    let bad = |_| Error::Denied(tr("读不到这个文件").into());
    let (mut f, mut h, mut buf) = (File::open(path).map_err(bad)?, Md5::new(), vec![0; 1 << 20]);
    loop {
        let n = f.read(&mut buf).map_err(bad)?;
        if n == 0 {
            return Ok(hex(&h.finalize()));
        }
        if flow.stopped() {
            return Err(Error::Denied(tr("已停下").into()));
        }
        h.update(&buf[..n])
    }
}

impl Api {
    /// 上传一首，返回它在云盘里的编号
    pub async fn cloud_put(&self, t: &Tune, flow: &Arc<Flow>) -> Res<u64> {
        let halt = || if flow.stopped() { Err(Error::Denied(tr("已停下").into())) } else { Ok(()) };
        let md5 = if self.offline {
            "0".repeat(32)
        } else {
            let (path, flow) = (t.path.clone(), flow.clone());
            runtime().spawn_blocking(move || md5_of(&path, &flow)).await.map_err(|_| Error::Denied(tr("读不到这个文件").into()))??
        };
        const RATE: &str = "999000";
        let seen = self.call("/api/cloud/upload/check", json!({"bitrate": RATE, "ext": "", "length": t.size, "md5": md5, "songId": "0", "version": 1})).await?;
        halt()?;
        let stem = t.file.strip_suffix(&format!(".{}", t.file.rsplit('.').next().unwrap_or(""))).unwrap_or(&t.file);
        let plain: String = stem.chars().filter(|c| !c.is_whitespace()).map(|c| if c == '.' { '_' } else { c }).collect();
        let ask = json!({"bucket": BUCKET, "ext": t.ext, "filename": plain, "local": false, "nos_product": 3, "type": "audio", "md5": md5});
        let pass = self.call_by(CryptoType::Weapi, "/api/nos/token/alloc", ask).await?;
        let (bucket, key, res, token) = grant(&pass["result"], BUCKET)?;
        // 别人传过同一个文件时不用再传一遍
        if seen["needUpload"] == true && !self.offline {
            let f = File::open(&t.path).map_err(|_| Error::Denied(tr("读不到这个文件").into()))?;
            let (n, look) = (t.size, flow.clone());
            let step = move |at: usize| {
                look.sent.store(at as u64, Relaxed);
                !look.stopped()
            };
            let done = runtime().spawn(put(HOST, bucket, key, token, "audio/mpeg".into(), Load::File(f, n), step)).await;
            halt()?;
            if !matches!(done, Ok(Ok(()))) {
                return Err(Error::Denied(tr("没有传完，云盘里没有变化").into()));
            }
        }
        halt()?;
        flow.sent.store(t.size, Relaxed);
        flow.sealed.store(true, Relaxed);
        let or = |s: &str, d: &str| if s.is_empty() { d.to_string() } else { s.to_string() };
        let info = json!({
            "md5": md5, "songid": text(&seen["songId"]), "filename": t.file, "song": t.name,
            "album": or(&t.album, tr("未知专辑")), "artist": or(&t.artist, tr("未知艺术家")), "bitrate": RATE, "resourceId": res
        });
        // 只登记、没发布的歌不会出现在云盘里
        let id = match self.call("/api/upload/cloud/info/v2", info).await {
            Ok(v) => num(&v["songId"]),
            Err(Error::Unknown(_)) => 0,
            Err(e) => return Err(e),
        };
        if id == 0 {
            return Err(Error::Denied(tr("文件传完了，但没有登记上，云盘里没有变化").into()));
        }
        match self.call("/api/cloud/pub/v2", json!({"songid": id.to_string()})).await {
            Ok(_) => Ok(id),
            Err(e @ (Error::Login | Error::Risk(_))) => Err(e),
            // 不重发，看看云盘里到底有没有
            Err(e) => if self.in_cloud(id).await? { Ok(id) } else { Err(e) },
        }
    }
    /// 从云盘里删掉，文件也就没了
    pub async fn cloud_drop(&self, key: u64) -> Res<()> {
        match self.call_by(CryptoType::Weapi, "/api/cloud/del", json!({"songIds": [key.to_string()]})).await {
            Ok(v) if v["failIds"].as_array().is_some_and(|l| l.iter().any(|x| num(x) == key)) => Err(Error::Denied(tr("网易云没有删掉这首").into())),
            Ok(_) => Ok(()),
            Err(e @ Error::Unknown(_)) => if self.in_cloud(key).await? { Err(e) } else { Ok(()) },
            Err(e) => Err(e),
        }
    }
    async fn in_cloud(&self, key: u64) -> Res<bool> {
        let mut from = 0;
        loop {
            let p = self.cloud(from).await?;
            if p.files.values().any(|f| f.0 == key) {
                return Ok(true);
            }
            from += p.songs.len();
            if p.songs.is_empty() || !p.more || from as u64 >= p.count {
                return Ok(false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(name: &str, data: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mp-locker-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, data).unwrap();
        p
    }
    /// 带 ID3v2.3 标签的开头，`enc` 为 0 是西文，1 是 UTF-16
    fn id3(all: &[(&str, u8, &[u8])]) -> Vec<u8> {
        let mut body = vec![];
        for (k, enc, v) in all {
            body.extend(k.as_bytes());
            body.extend((v.len() as u32 + 1).to_be_bytes());
            body.extend([0, 0, *enc]);
            body.extend(*v)
        }
        let n = body.len();
        let mut out = b"ID3\x03\0\0".to_vec();
        out.extend([(n >> 21) as u8 & 127, (n >> 14) as u8 & 127, (n >> 7) as u8 & 127, n as u8 & 127]);
        out.extend(body);
        // 几帧静音：MPEG1 Layer3 128k 44.1k
        for _ in 0..8 {
            let mut f = vec![0; 417];
            f[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0]);
            out.extend(f)
        }
        out
    }

    #[test]
    fn mends_old_tags() {
        let gbk: String = encoding_rs::GBK.encode("月亮 1").0.iter().map(|b| *b as char).collect();
        assert_eq!(mend(&gbk), "月亮 1");
        for s in ["Björk", "Beyoncé", "Sigur Rós", "月亮", "plain", ""] {
            assert_eq!(mend(s), s)
        }
        assert_eq!(mend(" a\0"), "a");
    }
    #[test]
    fn reads_files() {
        let gbk = encoding_rs::GBK.encode("月亮").0.into_owned();
        let t = Tune::read(&at("x.y.MP3", &id3(&[("TIT2", 0, &gbk), ("TPE1", 0, b"Band"), ("TALB", 0, b"One")]))).unwrap();
        assert_eq!((t.name.as_str(), t.artist.as_str(), t.album.as_str(), t.ext.as_str(), t.file.as_str()), ("月亮", "Band", "One", "mp3", "x.y.MP3"));
        // 没有标签时看文件名
        let t = Tune::read(&at("某人 - 某歌.flac", b"junk")).unwrap();
        assert_eq!((t.name.as_str(), t.artist.as_str(), t.size), ("某歌", "某人", 4));
        assert_eq!(Tune::read(&at("只有名字.ape", b"junk")).unwrap().name, "只有名字");
        for (f, d, why) in [("a.ncm", &b"x"[..], "加密"), ("a.txt", b"x", "不是"), ("a.mp3", b"", "空的")] {
            assert!(Tune::read(&at(f, d)).unwrap_err().contains(why))
        }
        assert!(Tune::read(&std::env::temp_dir()).unwrap_err().contains("文件夹"));
    }
    #[test]
    fn puts_and_drops() {
        let (a, t) = (Api::demo(), Tune::read(&at("某人 - 新歌.mp3", b"junk")).unwrap());
        runtime().block_on(async {
            let flow = Arc::new(Flow::default());
            assert_eq!(a.cloud_put(&t, &flow).await, Ok(4190));
            assert!(flow.sealed() && flow.sent() == 4);
            let flow = Arc::new(Flow::default());
            flow.stop();
            assert_eq!(a.cloud_put(&t, &flow).await, Err(Error::Denied("已停下".into())));
            assert!(!flow.sealed());
            assert_eq!(a.cloud_drop(4101).await, Ok(()));
            assert!(a.in_cloud(4101).await.unwrap() && !a.in_cloud(1).await.unwrap());
        });
        assert_eq!(md5_of(&t.path, &Flow::default()).unwrap(), hex(&Md5::digest(b"junk")));
    }
}
