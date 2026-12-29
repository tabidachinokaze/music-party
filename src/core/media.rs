//! 聊天里的图片和语音：认图片、录音、上传、发送，以及自定义表情。
//! 上传、登记、发送是三步，前一步成功不代表发出去了。
use super::{
    api::{Api, Error, MULTI, Res, runtime},
    model::{asset, num, text},
    room::Sticker,
};
use md5::{Digest, Md5};
use rodio::{Source, microphone::MicrophoneBuilder};
use serde_json::{Value, json};
use std::{
    io::Cursor,
    path::Path,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

const MAX_PIC: usize = 20 << 20;
const PART: usize = 2 << 20;

// —— 图片 ——

/// 准备发出去的图片，原样上传，不重新压缩
#[derive(Clone, Debug, PartialEq)]
pub struct Pic {
    pub name: String,
    pub data: Vec<u8>,
    pub w: u64,
    pub h: u64,
    /// png、jpeg、gif、webp
    pub kind: &'static str,
}
impl Pic {
    pub fn read(path: &Path) -> Result<Self, String> {
        let len = std::fs::metadata(path).map_err(|_| "读不到这个文件")?.len();
        if len > MAX_PIC as u64 {
            return Err("图片不能超过 20 MB".into());
        }
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        Self::new(std::fs::read(path).map_err(|_| "读不到这个文件")?, &name)
    }
    /// 按内容认格式，不看扩展名
    pub fn new(data: Vec<u8>, name: &str) -> Result<Self, String> {
        if data.len() > MAX_PIC {
            return Err("图片不能超过 20 MB".into());
        }
        let bad = || "只能发 PNG、JPEG、GIF、WebP 图片".to_string();
        let (kind, w, h) = if data.len() > 10 && (data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a")) {
            let n = |i: usize| u16::from_le_bytes([data[i], data[i + 1]]) as u32;
            ("gif", n(6), n(8))
        } else {
            let r = image::ImageReader::new(Cursor::new(&data)).with_guessed_format().map_err(|_| bad())?;
            let kind = match r.format() {
                Some(image::ImageFormat::Png) => "png",
                Some(image::ImageFormat::Jpeg) => "jpeg",
                Some(image::ImageFormat::WebP) => "webp",
                _ => return Err(bad()),
            };
            let (w, h) = r.into_dimensions().map_err(|_| "这张图片打不开")?;
            (kind, w, h)
        };
        if w == 0 || h == 0 {
            return Err("这张图片打不开".into());
        }
        let name: String = name.chars().filter(|c| !c.is_control() && !"[]".contains(*c)).take(40).collect();
        Ok(Self { name: if name.trim().is_empty() { "图片".into() } else { name.trim().into() }, data, w: w as u64, h: h as u64, kind })
    }
    fn ext(&self) -> &'static str {
        if self.kind == "jpeg" { "jpg" } else { self.kind }
    }
    fn file(&self) -> String {
        format!("{}.{}", self.name, self.ext())
    }
}

// —— 录音 ——

/// 录好的一段，16 位单声道 WAV
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub wav: Vec<u8>,
    pub ms: u64,
}
pub const LONGEST: u64 = 60_000;

fn wav(pcm: &[i16], rate: u32) -> Vec<u8> {
    let n = pcm.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + n as usize);
    out.extend(b"RIFF");
    out.extend((36 + n).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend(b"\x02\0\x10\0data");
    out.extend(n.to_le_bytes());
    pcm.iter().for_each(|s| out.extend(s.to_le_bytes()));
    out
}

/// 多声道混成一声道，再降到 16 kHz 以下：每段取平均
struct Thin {
    from: u32,
    to: u32,
    phase: u32,
    sum: f32,
    n: u32,
}
impl Thin {
    fn new(from: u32) -> Self {
        Self { from, to: from.min(16_000), phase: 0, sum: 0., n: 0 }
    }
    fn push(&mut self, s: f32) -> Option<i16> {
        (self.sum, self.n, self.phase) = (self.sum + s, self.n + 1, self.phase + self.to);
        if self.phase < self.from {
            return None;
        }
        self.phase -= self.from;
        let v = std::mem::take(&mut self.sum) / std::mem::take(&mut self.n) as f32;
        Some((v.clamp(-1., 1.) * 32767.) as i16)
    }
}

#[derive(Default)]
struct Reel {
    stop: AtomicBool,
    ms: AtomicU64,
}
/// 正在录的一段。丢掉它就停下，麦克风随即关掉
pub struct Take {
    reel: Arc<Reel>,
    done: Option<oneshot::Receiver<Result<Clip, String>>>,
}
impl Take {
    /// silent：不打开麦克风，只计时（自动检查时使用）
    pub fn start(silent: bool) -> Self {
        let reel = Arc::new(Reel::default());
        let (tx, rx) = oneshot::channel();
        let r = reel.clone();
        thread::spawn(move || drop(tx.send(if silent { pretend(&r) } else { record(&r) })));
        Self { reel, done: Some(rx) }
    }
    pub fn ms(&self) -> u64 {
        self.reel.ms.load(Relaxed)
    }
    /// 停下来取录好的内容
    pub fn finish(mut self) -> impl Future<Output = Result<Clip, String>> {
        let rx = self.done.take();
        drop(self);
        async move { rx.unwrap().await.unwrap_or(Err("录音中断了".into())) }
    }
    /// 没等说完就出错了，例如没有麦克风
    pub fn broken(&mut self) -> Option<String> {
        match self.done.as_mut()?.try_recv() {
            Ok(Err(e)) => Some(e),
            Ok(ok) => {
                // 录满了：放回去等着发
                let (tx, rx) = oneshot::channel();
                let _ = tx.send(ok);
                self.done = Some(rx);
                None
            }
            Err(_) => None,
        }
    }
}
impl Drop for Take {
    fn drop(&mut self) {
        self.reel.stop.store(true, Relaxed)
    }
}

fn pretend(r: &Reel) -> Result<Clip, String> {
    let t = Instant::now();
    while !r.stop.load(Relaxed) && r.ms.load(Relaxed) < LONGEST {
        thread::sleep(Duration::from_millis(20));
        r.ms.store(t.elapsed().as_millis() as u64, Relaxed)
    }
    let ms = r.ms.load(Relaxed);
    Ok(Clip { wav: wav(&vec![0; ms as usize * 16], 16_000), ms })
}

fn record(r: &Reel) -> Result<Clip, String> {
    let no = "没能打开麦克风，请检查设备和系统的麦克风权限";
    let mut mic = MicrophoneBuilder::new().default_device().and_then(|b| b.default_config()).map_err(|_| no)?.open_stream().map_err(|_| no)?;
    let (ch, mut thin) = (mic.channels().get() as usize, Thin::new(mic.sample_rate().get()));
    let mut pcm: Vec<i16> = vec![];
    let mut heard = Instant::now();
    while !r.stop.load(Relaxed) && r.ms.load(Relaxed) < LONGEST {
        // 没有数据时 next() 会一直等，停不下来，所以先看有没有
        let ready = mic.size_hint().0 / ch;
        if ready == 0 {
            if heard.elapsed() > Duration::from_secs(2) {
                return Err("麦克风没有声音传来，可能断开了".into());
            }
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        heard = Instant::now();
        for _ in 0..ready {
            let s = mic.by_ref().take(ch).sum::<f32>() / ch as f32;
            pcm.extend(thin.push(s))
        }
        r.ms.store(pcm.len() as u64 * 1000 / thin.to as u64, Relaxed)
    }
    Ok(Clip { wav: wav(&pcm, thin.to), ms: r.ms.load(Relaxed) })
}

// —— 上传 ——

struct Up {
    url: String,
    id: String,
    /// 存储桶/对象
    nos: String,
    md5: String,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}
/// 路径和查询里的值，只留最安全的字符
fn escape(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
fn once() -> String {
    let mut b: [u8; 16] = rand::random();
    (b[6], b[8]) = (b[6] & 15 | 64, b[8] & 63 | 128);
    let h = hex(&b);
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}
fn digits(s: &str) -> bool {
    !s.is_empty() && s.len() < 25 && s.bytes().all(|b| b.is_ascii_digit())
}

/// 上传凭据里的桶、对象、资源编号、令牌
fn grant(t: &Value, bucket: &str) -> Res<(String, String, String, String)> {
    let or = |a: &str, b: &str| Some(text(&t[a])).filter(|s| !s.is_empty()).unwrap_or_else(|| text(&t[b]));
    if !matches!(num(&t["channel"]), 0 | 1) {
        return Err(Error::Denied("这个账号现在用的上传方式还不支持".into()));
    }
    let bucket = Some(text(&t["bucket"])).filter(|s| !s.is_empty()).unwrap_or(bucket.into());
    let (key, id, token) = (or("objectKey", "key"), or("resourceId", "docId"), text(&t["token"]));
    let safe = bucket.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') && !key.contains("..");
    if !safe || key.is_empty() || token.is_empty() || !digits(&id) {
        return Err(Error::Denied("没有拿到上传凭据，请再试一次".into()));
    }
    Ok((bucket, key, id, token))
}

async fn put(bucket: String, key: String, token: String, mime: String, data: Vec<u8>) -> Res<()> {
    static HTTP: OnceLock<reqwest::Client> = OnceLock::new();
    let http = HTTP.get_or_init(|| reqwest::Client::builder().timeout(Duration::from_secs(60)).redirect(reqwest::redirect::Policy::none()).build().expect("网络初始化失败"));
    let bad = || Error::Denied("上传没有成功，还没有发出去".into());
    let (mut at, mut context) = (0, String::new());
    while at < data.len() {
        let end = (at + PART).min(data.len());
        let mut url = format!("https://nosup-hz1.127.net/{bucket}/{}?offset={at}&complete={}&version=1.0", escape(&key), end == data.len());
        if !context.is_empty() {
            url += &format!("&context={}", escape(&context))
        }
        let r = http.post(url).header("x-nos-token", &token).header("Content-Type", &mime).body(data[at..end].to_vec()).send().await.map_err(|_| bad())?;
        if !r.status().is_success() {
            return Err(bad());
        }
        let v: Value = serde_json::from_slice(&r.bytes().await.map_err(|_| bad())?).map_err(|_| bad())?;
        let fine = v["errCode"].is_null() && (v["code"].is_null() || num(&v["code"]) == 200) && (v["offset"].is_null() || num(&v["offset"]) == end as u64);
        if !fine {
            return Err(bad());
        }
        if let Some(c) = v["context"].as_str() {
            context = c.into()
        }
        at = end
    }
    Ok(())
}

impl Api {
    async fn upload_pic(&self, p: &Pic) -> Res<Up> {
        let md5 = hex(&Md5::digest(&p.data));
        let ask = json!({"filename": p.file(), "type": "other", "bucket": "yyimgs", "nos_product": 0, "ext": p.ext(), "local": false, "md5": md5, "fileSize": p.data.len()});
        let v = self.call("/api/nos/token/alloc", ask).await?;
        self.store(&v["result"], "yyimgs", format!("image/{}", p.kind), p.data.clone(), md5).await
    }
    async fn upload_clip(&self, c: &Clip) -> Res<Up> {
        let md5 = hex(&Md5::digest(&c.wav));
        let ask = json!({"filename": "voice.wav", "type": "audio", "bucket": "ymusic", "bizKey": "519abfd2", "contentType": "audio/wav", "md5": md5, "fileSize": c.wav.len()});
        let v = self.call("/api/nos/token/whalealloc", ask).await?;
        self.store(&v["data"], "ymusic", "audio/wav".into(), c.wav.clone(), md5).await
    }
    async fn store(&self, t: &Value, bucket: &str, mime: String, data: Vec<u8>, md5: String) -> Res<Up> {
        let (bucket, key, id, token) = grant(t, bucket)?;
        if !self.offline {
            runtime().spawn(put(bucket.clone(), key.clone(), token, mime, data)).await.map_err(|_| Error::Denied("上传中断，还没有发出去".into()))??
        }
        let url = ["outerUrl", "downloadUrl"].iter().find_map(|k| asset(&text(&t[*k]))).unwrap_or_else(|| if bucket == "yyimgs" { format!("https://p1.music.126.net/{key}") } else { format!("https://{bucket}.nos-hz.163yun.com/{key}") });
        Ok(Up { url, id, nos: format!("{bucket}/{key}"), md5 })
    }

    // —— 发送 ——

    /// 往房间发图片。普通图片的表情编号都是 0
    pub async fn say_pic(&self, id: &str, chat_id: &str, p: &Pic) -> Res<()> {
        let up = self.upload_pic(p).await?;
        let s = Sticker { id: "0".into(), group: "0".into(), name: p.file(), url: up.url, w: p.w, h: p.h, format: p.kind.into() };
        self.say(id, chat_id, &format!("[{}]", s.name), Some(&s)).await
    }
    pub async fn send_pic(&self, peer: u64, p: &Pic) -> Res<()> {
        let up = self.upload_pic(p).await?;
        self.send_rich(peer, 1, json!({"url": up.url, "width": p.w, "height": p.h, "name": p.file(), "size": p.data.len(), "md5": up.md5, "format": p.kind, "emojiId": 0, "emojiGroupId": "0"})).await
    }
    pub async fn send_sticker(&self, peer: u64, s: &Sticker) -> Res<()> {
        self.send_rich(peer, 1, json!({"url": s.url, "emojiId": s.id, "emojiGroupId": s.group, "width": s.w, "height": s.h, "format": s.format, "name": s.name})).await
    }
    pub async fn send_clip(&self, peer: u64, c: &Clip) -> Res<()> {
        let up = self.upload_clip(c).await?;
        self.send_rich(peer, 4, json!({"voiceKey": up.id, "nosKey": up.nos, "voiceUrl": up.url, "duration": (c.ms + 500) / 1000, "localFile": false})).await
    }
    /// 官方客户端在这里带 checkToken，这里不带；被拒绝就把原因告诉用户
    async fn send_rich(&self, peer: u64, kind: u8, body: Value) -> Res<()> {
        let to = peer.to_string();
        let msg = json!({
            "scene": 1, "receiverUserIds": to, "channelId": to, "symphonyId": "", "refMsgBody": {},
            "msgBody": {
                "msgType": kind, "body": body.to_string(), "unikey": once(), "msgTime": now_ms(), "status": 1, "sendStatus": 0,
                "sender": {"user": {"userId": self.me.to_string()}}, "text": {"textBody": "", "atBody": []}
            }
        });
        let v = match self.call("/api/communication/send/msg", json!({"sendMsgBody": msg.to_string()})).await {
            Err(Error::Denied(m)) => return Err(Error::Denied(format!("网易云没有收下这条消息：{m}"))),
            r => r?,
        };
        let m = &v["data"]["msgBody"];
        if matches!(m["status"].as_i64(), Some(-2 | -1)) || v["data"].as_bool() == Some(false) || v["data"]["success"].as_bool() == Some(false) {
            return Err(Error::Denied("网易云没有收下这条消息".into()));
        }
        if text(&m["msgId"]).is_empty() { Err(Error::Unknown("不确定有没有发出去，先看看聊天记录".into())) } else { Ok(()) }
    }

    // —— 自定义表情 ——

    /// 能用的分组，以及是不是自己的（可以增删）。房间和私信的分组不通用
    pub async fn sticker_groups(&self, room: bool) -> Res<Vec<(String, bool)>> {
        let v = self.call("/api/social/emoji/groups", json!({"resourceType": if room { 3 } else { 2 }})).await?;
        Ok(v["data"]["emojiGroups"].as_array().map(|l| l.iter().map(|g| (text(&g["id"]), g["edit"].as_bool() == Some(true))).filter(|g| !g.0.is_empty()).collect()).unwrap_or_default())
    }
    pub async fn keep_sticker(&self, s: &Sticker) -> Res<()> {
        let v = self.call("/api/social/emoji/collect", json!({"emojiId": s.id, "emojiGroupId": s.group})).await?;
        Self::agreed(&v, "没能存下这个表情")
    }
    /// 把图片加成自己的表情
    pub async fn add_sticker(&self, p: &Pic) -> Res<()> {
        let up = self.upload_pic(p).await?;
        let v = self.call("/api/social/emoji/upload", json!({"imgs": json!([{"picId": up.id, "width": p.w, "height": p.h, "format": p.ext()}]).to_string()})).await?;
        match v["data"]["emojiMap"].as_array() {
            Some(l) if !l.is_empty() => Ok(()),
            _ => Err(Error::Denied(Some(text(&v["data"]["toast"])).filter(|s| !s.is_empty()).unwrap_or("没能存下这个表情".into()))),
        }
    }
    pub async fn drop_stickers(&self, ids: &[String]) -> Res<()> {
        if ids.is_empty() || ids.len() > 100 || !ids.iter().all(|i| digits(i) && i != "0") {
            return Err(Error::Denied("一次最多删 100 个表情".into()));
        }
        // 编号可能超出浮点数能表示的范围，直接拼成数字
        let v = self.call("/api/social/emoji/cancel", json!({"emojiIds": format!("[{}]", ids.join(","))})).await?;
        Self::agreed(&v, "没能删掉表情")
    }
    fn agreed(v: &Value, or: &str) -> Res<()> {
        if v["data"]["result"].as_bool() == Some(true) { Ok(()) } else { Err(Error::Denied(or.into())) }
    }
    /// 红心同步成房间动态。失败不影响已经点上的红心
    pub async fn tell_heart(&self, id: &str, song: u64, biz: u64) -> Res<()> {
        let v = self.call(&format!("{MULTI}match/song/operate"), json!({"roomId": id, "songId": song.to_string(), "bizId": biz.to_string(), "operate": 5})).await?;
        if num(&v["data"]["failedCode"]) == 0 && v["data"]["result"].as_bool() != Some(false) { Ok(()) } else { Err(Error::Denied("没有同步到房间".into())) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait<T>(f: impl Future<Output = T>) -> T {
        runtime().block_on(f)
    }

    #[test]
    fn knows_pictures_by_content() {
        let mut gif = b"GIF89a".to_vec();
        gif.extend([0x40, 1, 0xF0, 0, 0, 0, 0]);
        let p = Pic::new(gif, "跳[舞]\n").unwrap();
        assert_eq!((p.kind, p.w, p.h, p.file().as_str()), ("gif", 320, 240, "跳舞.gif"));
        let mut png = Cursor::new(vec![]);
        image::RgbImage::new(3, 5).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let p = Pic::new(png.into_inner(), "").unwrap();
        assert_eq!((p.kind, p.w, p.h, p.name.as_str()), ("png", 3, 5, "图片"));
        let mut jpg = Cursor::new(vec![]);
        image::RgbImage::new(8, 4).write_to(&mut jpg, image::ImageFormat::Jpeg).unwrap();
        assert_eq!(Pic::new(jpg.into_inner(), "a").unwrap().file(), "a.jpg");
        assert!(Pic::new(b"not a picture".to_vec(), "x.png").is_err());
        assert!(Pic::new(b"GIF89a\0\0\0\0\0".to_vec(), "x").is_err());
    }

    #[test]
    fn thins_sound_to_16k() {
        for (from, to) in [(48_000, 16_000), (44_100, 16_000), (8_000, 8_000)] {
            let mut t = Thin::new(from);
            let out: Vec<_> = (0..from).filter_map(|_| t.push(0.5)).collect();
            assert_eq!((t.to, out.len()), (to, to as usize), "{from}");
            assert!(out.iter().all(|s| (16382..16385).contains(s)));
        }
        let w = wav(&[1, -1], 16_000);
        assert_eq!((w.len(), &w[40..44], &w[44..]), (48, &4u32.to_le_bytes()[..], &[1, 0, 255, 255][..]));
        // 自己的播放器要能放
        assert!(rodio::Decoder::try_from(std::io::Cursor::new(wav(&[0; 1600], 16_000))).is_ok());
    }

    #[test]
    fn upload_grants() {
        let ok = json!({"bucket": "yyimgs", "objectKey": "a/b.png", "docId": "9100000000000000123", "token": "t", "channel": 1});
        assert_eq!(grant(&ok, "x").unwrap().2, "9100000000000000123");
        for (k, v) in [("channel", json!(2)), ("token", json!("")), ("docId", json!("")), ("objectKey", json!("../b")), ("bucket", json!("a/b"))] {
            let mut t = ok.clone();
            t[k] = v;
            assert!(grant(&t, "x").is_err(), "{k}");
        }
        assert_eq!(escape("a/b 桥.png"), "a%2Fb%20%E6%A1%A5.png");
        let id = once();
        assert_eq!((id.len(), &id[14..15]), (36, "4"));
    }

    #[test]
    fn sends_offline() {
        let a = Api::demo();
        let mut png = Cursor::new(vec![]);
        image::RgbImage::new(3, 5).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let p = Pic::new(png.into_inner(), "桥").unwrap();
        wait(a.say_pic("room_demo", "8101", &p)).unwrap();
        wait(a.send_pic(1102, &p)).unwrap();
        wait(a.send_clip(1102, &Clip { wav: wav(&[0; 1600], 16_000), ms: 100 })).unwrap();
        wait(a.add_sticker(&p)).unwrap();
        wait(a.tell_heart("room_demo", 4101, 7101)).unwrap();
        let g = wait(a.sticker_groups(false)).unwrap();
        assert_eq!(g[0], ("-1".into(), true));
        let (l, _) = wait(a.stickers(&g[0].0, "")).unwrap();
        wait(a.keep_sticker(&l[0])).unwrap();
        wait(a.drop_stickers(&[l[0].id.clone()])).unwrap();
        assert!(wait(a.drop_stickers(&["0".into()])).is_err() && wait(a.drop_stickers(&["1.5".into()])).is_err());
    }

    #[test]
    fn a_full_take_can_still_be_sent() {
        let mut t = Take::start(true);
        t.reel.ms.store(LONGEST, Relaxed);
        thread::sleep(Duration::from_millis(80));
        assert!(t.broken().is_none() && t.broken().is_none());
        assert!(wait(t.finish()).is_ok());
    }
}
