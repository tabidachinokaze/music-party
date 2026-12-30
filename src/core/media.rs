//! 聊天里的图片和语音：认图片、录音、上传、发送，以及自定义表情。
//! 上传、登记、发送是三步，前一步成功不代表发出去了。
use crate::core::tongue::tr;
use crate::tf;
use super::{
    api::{Api, Error, MULTI, Res, runtime},
    letter::To,
    model::{Media, asset, num, text},
    room::{Room, Sticker},
};
use md5::{Digest, Md5};
use rodio::{Source, microphone::MicrophoneBuilder};
use serde_json::{Value, json};
use std::{
    io::Cursor,
    path::Path,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

const MAX_PIC: usize = 20 << 20;
const PART: usize = 2 << 20;

// —— 图片 ——

/// 准备发出去的图片，原样上传，不重新压缩；只有 BMP（系统截图）转成 PNG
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
        let len = std::fs::metadata(path).map_err(|_| tr("读不到这个文件"))?.len();
        // BMP 没压缩，放宽一些
        let bmp = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bmp"));
        if len > MAX_PIC as u64 * if bmp { 8 } else { 1 } {
            return Err(tr("图片不能超过 20 MB").into());
        }
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        Self::new(std::fs::read(path).map_err(|_| tr("读不到这个文件"))?, &name)
    }
    /// 按内容认格式，不看扩展名
    pub fn new(mut data: Vec<u8>, name: &str) -> Result<Self, String> {
        // Windows 截图放在剪贴板里的是 BMP，没压缩，先转再看大小。它的透明度常常全是 0，去掉
        if data.starts_with(b"BM") {
            let img = image::load_from_memory_with_format(&data, image::ImageFormat::Bmp).map_err(|_| tr("这张图片打不开"))?;
            let mut png = Cursor::new(vec![]);
            img.to_rgb8().write_to(&mut png, image::ImageFormat::Png).map_err(|_| tr("这张图片打不开"))?;
            data = png.into_inner()
        }
        if data.len() > MAX_PIC {
            return Err(tr("图片不能超过 20 MB").into());
        }
        let bad = || tr("只能发 PNG、JPEG、GIF、WebP、BMP 图片").to_string();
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
            let (w, h) = r.into_dimensions().map_err(|_| tr("这张图片打不开"))?;
            (kind, w, h)
        };
        if w == 0 || h == 0 {
            return Err(tr("这张图片打不开").into());
        }
        let name: String = name.chars().filter(|c| !c.is_control() && !"[]".contains(*c)).take(40).collect();
        Ok(Self { name: if name.trim().is_empty() { tr("图片").into() } else { name.trim().into() }, data, w: w as u64, h: h as u64, kind })
    }
    fn ext(&self) -> &'static str {
        if self.kind == "jpeg" { "jpg" } else { self.kind }
    }
    fn file(&self) -> String {
        format!("{}.{}", self.name, self.ext())
    }
}

/// 解开动图，每帧缩到边长 `side` 以内，合计不超过 `room` 字节。静图返回空。
/// 直接按原尺寸放，一张常见的动图就要占二十来 MB
pub fn motion(p: &Pic, side: u32, room: usize) -> Option<Vec<image::Frame>> {
    use image::{AnimationDecoder, Delay, Frame, codecs, imageops};
    let data = Cursor::new(&p.data);
    // 帧数先估一个：动图每帧前都有控制块
    let mark: &[u8] = if p.kind == "gif" { &[0x21, 0xF9, 4] } else { b"ANMF" };
    let n = p.data.windows(mark.len()).filter(|w| *w == mark).count();
    if n < 2 {
        return None;
    }
    let frames = match p.kind {
        "gif" => codecs::gif::GifDecoder::new(data).ok()?.into_frames(),
        "webp" => codecs::webp::WebPDecoder::new(data).ok()?.into_frames(),
        _ => return None,
    };
    let (w, h) = (p.w as f32, p.h as f32);
    let k = (side as f32 / w.max(h)).min((room as f32 / 4. / n as f32 / (w * h)).sqrt()).min(1.);
    let (w, h) = (((w * k) as u32).max(1), ((h * k) as u32).max(1));
    let out: Vec<_> = frames
        .map_while(Result::ok)
        .take(n)
        .map(|f| {
            // 没写间隔或写得过短的，浏览器都按 0.1 秒放
            let wait = Duration::from(f.delay());
            let wait = if wait < Duration::from_millis(20) { Duration::from_millis(100) } else { wait };
            let mut img = f.into_buffer();
            if img.dimensions() != (w, h) {
                img = imageops::thumbnail(&img, w, h)
            }
            img.pixels_mut().for_each(|p| p.0.swap(0, 2));
            Frame::from_parts(img, 0, 0, Delay::from_saturating_duration(wait))
        })
        .collect();
    (out.len() > 1).then_some(out)
}

// —— 录音 ——

/// 录好的一段，16 位单声道 WAV
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub wav: Vec<u8>,
    pub ms: u64,
}
pub const LONGEST: u64 = 60_000;

/// 录好、还没发的一段。试听要有文件，放在临时目录，丢掉时一起删
pub struct Kept {
    pub clip: Arc<Clip>,
    pub loud: Vec<f32>,
    pub file: std::path::PathBuf,
}
impl Kept {
    pub fn new(clip: Clip, loud: Vec<f32>) -> std::io::Result<Self> {
        const HEAD: &str = "music-party-take-";
        let dir = std::env::temp_dir();
        // 上次没来得及删的，过一天清掉
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let old = e.file_name().to_string_lossy().starts_with(HEAD) && e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|t| t.as_secs() > 86_400));
            if old {
                let _ = std::fs::remove_file(e.path());
            }
        }
        let file = dir.join(format!("{HEAD}{:016x}.wav", rand::random::<u64>()));
        std::fs::write(&file, &clip.wav)?;
        Ok(Self { clip: Arc::new(clip), loud, file })
    }
}
impl Drop for Kept {
    fn drop(&mut self) {
        // 可能还在试听，等播放器放开文件
        let file = std::mem::take(&mut self.file);
        thread::spawn(move || {
            for _ in 0..20 {
                if std::fs::remove_file(&file).is_ok() || !file.exists() {
                    return;
                }
                thread::sleep(Duration::from_millis(150));
            }
        });
    }
}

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

/// 每段的响度占多少毫秒
pub const BEAT: usize = 50;

/// 一段声音每 50 毫秒最响有多响（0 到 1），用来画波形
pub fn loudness(path: &Path) -> Option<Vec<f32>> {
    let d = rodio::Decoder::try_from(std::fs::File::open(path).ok()?).ok()?;
    let step = d.sample_rate().get() as usize * d.channels().get() as usize * BEAT / 1000;
    let mut out = vec![];
    let (mut top, mut n) = (0f32, 0);
    // 最多看五分钟，坏文件不至于没完没了
    for s in d.take(step * 6000) {
        (top, n) = (top.max(s.abs()), n + 1);
        if n == step.max(1) {
            out.push(top.min(1.));
            (top, n) = (0., 0)
        }
    }
    if n > 0 { out.push(top.min(1.)) }
    (!out.is_empty()).then_some(out)
}
/// 并成 `n` 根，按最响的一根撑满；几乎没声音的就保持扁平
pub fn bars(l: &[f32], n: usize) -> Vec<f32> {
    if l.is_empty() || n == 0 {
        return vec![0.; n];
    }
    let mut out: Vec<f32> = (0..n)
        .map(|i| {
            let a = i * l.len() / n;
            let b = ((i + 1) * l.len() / n).clamp(a + 1, l.len().max(a + 1));
            l[a.min(l.len() - 1)..b.min(l.len())].iter().sum::<f32>() / (b - a) as f32
        })
        .collect();
    let top = out.iter().copied().fold(0.02, f32::max);
    out.iter_mut().for_each(|v| *v = (*v / top).powf(0.8));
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
    /// 到现在为止每 50 毫秒的响度
    loud: Mutex<Vec<f32>>,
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
    /// 最近 `n` 段的响度，旧的在前
    pub fn loud(&self, n: usize) -> Vec<f32> {
        let l = self.reel.loud.lock().unwrap();
        l[l.len().saturating_sub(n)..].to_vec()
    }
    /// 停下来取录好的内容
    pub fn finish(mut self) -> impl Future<Output = Result<Clip, String>> {
        let rx = self.done.take();
        drop(self);
        async move { rx.unwrap().await.unwrap_or(Err(tr("录音中断了").into())) }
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
        r.ms.store(t.elapsed().as_millis() as u64, Relaxed);
        let mut l = r.loud.lock().unwrap();
        while l.len() * BEAT < r.ms.load(Relaxed) as usize {
            let i = l.len() as f32;
            l.push((i * 0.5).sin().abs() * (i * 0.11).cos().abs() * 0.6)
        }
    }
    let ms = r.ms.load(Relaxed);
    Ok(Clip { wav: wav(&vec![0; ms as usize * 16], 16_000), ms })
}

fn record(r: &Reel) -> Result<Clip, String> {
    let no = tr("没能打开麦克风，请检查设备和系统的麦克风权限");
    let mut mic = MicrophoneBuilder::new().default_device().and_then(|b| b.default_config()).map_err(|_| no)?.open_stream().map_err(|_| no)?;
    let (ch, mut thin) = (mic.channels().get() as usize, Thin::new(mic.sample_rate().get()));
    let mut pcm: Vec<i16> = vec![];
    let mic_beat = (thin.from as usize * BEAT / 1000).max(1);
    let (mut top, mut n) = (0f32, 0);
    let mut heard = Instant::now();
    while !r.stop.load(Relaxed) && r.ms.load(Relaxed) < LONGEST {
        // 没有数据时 next() 会一直等，停不下来，所以先看有没有
        let ready = mic.size_hint().0 / ch;
        if ready == 0 {
            if heard.elapsed() > Duration::from_secs(2) {
                return Err(tr("麦克风没有声音传来，可能断开了").into());
            }
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        heard = Instant::now();
        for _ in 0..ready {
            let s = mic.by_ref().take(ch).sum::<f32>() / ch as f32;
            (top, n) = (top.max(s.abs()), n + 1);
            if n == mic_beat {
                r.loud.lock().unwrap().push(top.min(1.));
                (top, n) = (0., 0)
            }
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
/// 地址最后一段，同一个文件换了服务器也认得
fn tail(url: &str) -> &str {
    url.split('?').next().unwrap_or(url).rsplit('/').next().unwrap_or(url)
}
/// 计时器只能在网络线程里创建，在界面线程上创建会直接崩溃
async fn tokio_sleep(ms: u64) {
    let _ = runtime().spawn(async move { tokio::time::sleep(Duration::from_millis(ms)).await }).await;
}
pub(super) fn hex(b: &[u8]) -> String {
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
pub(super) fn grant(t: &Value, bucket: &str) -> Res<(String, String, String, String)> {
    let or = |a: &str, b: &str| Some(text(&t[a])).filter(|s| !s.is_empty()).unwrap_or_else(|| text(&t[b]));
    if !matches!(num(&t["channel"]), 0 | 1) {
        return Err(Error::Denied(tr("这个账号现在用的上传方式还不支持").into()));
    }
    let bucket = Some(text(&t["bucket"])).filter(|s| !s.is_empty()).unwrap_or(bucket.into());
    let (key, id, token) = (or("objectKey", "key"), or("resourceId", "docId"), text(&t["token"]));
    let safe = bucket.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') && !key.contains("..");
    if !safe || key.is_empty() || token.is_empty() || !digits(&id) {
        return Err(Error::Denied(tr("没有拿到上传凭据，请再试一次").into()));
    }
    Ok((bucket, key, id, token))
}

/// 要传的内容：聊天里的整份在内存里，云盘的歌边读边传
pub(super) enum Load {
    All(Vec<u8>),
    File(std::fs::File, u64),
}
impl Load {
    fn len(&self) -> usize {
        match self { Load::All(d) => d.len(), Load::File(_, n) => *n as usize }
    }
    fn part(&mut self, at: usize, end: usize) -> std::io::Result<Vec<u8>> {
        use std::io::{Read, Seek, SeekFrom};
        match self {
            Load::All(d) => Ok(d[at..end].to_vec()),
            Load::File(f, _) => {
                let mut d = vec![0; end - at];
                f.seek(SeekFrom::Start(at as u64))?;
                f.read_exact(&mut d)?;
                Ok(d)
            }
        }
    }
}

/// `step` 在每传完一段后知道传到哪里，返回 false 就停下
pub(super) async fn put(host: &str, bucket: String, key: String, token: String, mime: String, mut data: Load, step: impl Fn(usize) -> bool) -> Res<()> {
    static HTTP: OnceLock<reqwest::Client> = OnceLock::new();
    let http = HTTP.get_or_init(|| reqwest::Client::builder().timeout(Duration::from_secs(60)).redirect(reqwest::redirect::Policy::none()).build().expect("网络初始化失败"));
    let bad = || Error::Denied(tr("上传没有成功，还没有发出去").into());
    let (mut at, mut context) = (0, String::new());
    while at < data.len() {
        let end = (at + PART).min(data.len());
        let mut url = format!("https://{host}/{bucket}/{}?offset={at}&complete={}&version=1.0", escape(&key), end == data.len());
        if !context.is_empty() {
            url += &format!("&context={}", escape(&context))
        }
        let r = http.post(url).header("x-nos-token", &token).header("Content-Type", &mime).body(data.part(at, end).map_err(|_| bad())?).send().await.map_err(|_| bad())?;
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
        at = end;
        if !step(at) {
            return Err(Error::Denied(tr("已停下").into()));
        }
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
            runtime().spawn(put("nosup-hz1.127.net", bucket.clone(), key.clone(), token, mime, Load::All(data), |_| true)).await.map_err(|_| Error::Denied(tr("上传中断，还没有发出去").into()))??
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
        let (to, since) = (peer.to_string(), now_ms());
        // 记录里的语音只留存储键，图片只留地址
        let sent: Vec<_> = ["nosKey", "voiceUrl", "url"].iter().map(|k| text(&body[*k])).filter(|s| !s.is_empty()).collect();
        let msg = json!({
            "scene": 1, "receiverUserIds": to, "channelId": to, "symphonyId": "", "refMsgBody": {},
            "msgBody": {
                "msgType": kind, "body": body.to_string(), "unikey": once(), "msgTime": now_ms(), "status": 1, "sendStatus": 0,
                "sender": {"user": {"userId": self.me.to_string()}}, "text": {"textBody": "", "atBody": []}
            }
        });
        let v = match self.call("/api/communication/send/msg", json!({"sendMsgBody": msg.to_string()})).await {
            Err(Error::Denied(m)) => return Err(Error::Denied(tf!("网易云没有收下这条消息：{}", m))),
            // 没等到回应也可能已经发出去了
            Err(Error::Unknown(_)) => Value::Null,
            r => r?,
        };
        let m = &v["data"]["msgBody"];
        if matches!(m["status"].as_i64(), Some(-2 | -1)) || v["data"].as_bool() == Some(false) || v["data"]["success"].as_bool() == Some(false) {
            return Err(Error::Denied(tr("网易云没有收下这条消息").into()));
        }
        // 语音常常没有回执，到记录里找
        if !text(&m["msgId"]).is_empty() || self.landed(peer, since, &sent).await { Ok(()) } else { Err(Error::Denied(tr("没有收到回执，不确定有没有发出去，先看看聊天记录").into())) }
    }
    /// 刚发的这条在不在记录里
    async fn landed(&self, peer: u64, since: u64, sent: &[String]) -> bool {
        for wait in [600, 1500] {
            tokio_sleep(wait).await;
            let Ok((l, _)) = self.history(peer, 0).await else { continue };
            // 两边的钟可能差一点
            if l.iter().any(|m| m.mine && m.time + 60_000 > since && m.media.as_ref().is_some_and(|x| {
                let got = tail(match x { Media::Pic(s) => &s.url, Media::Voice { url, .. } => url });
                sent.iter().any(|s| tail(s) == got)
            })) {
                return true;
            }
        }
        false
    }

    /// 请一个人来房间：网易云代发官方卡片，手机上点开就能进。明确不让发时改发链接。返回发的是不是卡片
    pub async fn invite(&self, room: &Room, peer: u64) -> Res<bool> {
        let (since, url) = (now_ms(), room.invite_url(self.me));
        match self.call(&format!("{MULTI}invite"), json!({"roomId": room.id, "groupIds": "[]", "inviteUids": format!("[{peer}]")})).await {
            Ok(v) if v["data"]["result"].as_bool() == Some(true) => return Ok(true),
            Ok(_) | Err(Error::Denied(_)) => return self.send_private(peer, &url).await.map(|_| false),
            // 没等到回应也可能已经发出去了，先到记录里找，不重发
            Err(Error::Unknown(_)) => {}
            Err(e) => return Err(e),
        }
        for wait in [600, 1500] {
            tokio_sleep(wait).await;
            let Ok((l, _)) = self.history(peer, 0).await else { continue };
            if l.iter().any(|m| m.mine && m.time + 60_000 > since && m.slip.as_ref().is_some_and(|s| s.to == Some(To::Room(url.clone())))) {
                return Ok(true);
            }
        }
        Err(Error::Denied(tr("没有收到回执，不确定邀请有没有发出去，先看看聊天记录").into()))
    }

    // —— 自定义表情 ——

    /// 能用的分组，以及是不是自己的（可以增删）。房间和私信的分组不通用
    pub async fn sticker_groups(&self, room: bool) -> Res<Vec<(String, bool)>> {
        let v = self.call("/api/social/emoji/groups", json!({"resourceType": if room { 3 } else { 2 }})).await?;
        Ok(v["data"]["emojiGroups"].as_array().map(|l| l.iter().map(|g| (text(&g["id"]), g["edit"].as_bool() == Some(true))).filter(|g| !g.0.is_empty()).collect()).unwrap_or_default())
    }
    pub async fn keep_sticker(&self, s: &Sticker) -> Res<()> {
        let v = self.call("/api/social/emoji/collect", json!({"emojiId": s.id, "emojiGroupId": s.group})).await?;
        Self::agreed(&v, tr("没能存下这个表情"))
    }
    /// 把图片加成自己的表情
    pub async fn add_sticker(&self, p: &Pic) -> Res<()> {
        let up = self.upload_pic(p).await?;
        let v = self.call("/api/social/emoji/upload", json!({"imgs": json!([{"picId": up.id, "width": p.w, "height": p.h, "format": p.ext()}]).to_string()})).await?;
        match v["data"]["emojiMap"].as_array() {
            Some(l) if !l.is_empty() => Ok(()),
            _ => Err(Error::Denied(Some(text(&v["data"]["toast"])).filter(|s| !s.is_empty()).unwrap_or(tr("没能存下这个表情").into()))),
        }
    }
    pub async fn drop_stickers(&self, ids: &[String]) -> Res<()> {
        if ids.is_empty() || ids.len() > 100 || !ids.iter().all(|i| digits(i) && i != "0") {
            return Err(Error::Denied(tr("一次最多删 100 个表情").into()));
        }
        // 编号可能超出浮点数能表示的范围，直接拼成数字
        let v = self.call("/api/social/emoji/cancel", json!({"emojiIds": format!("[{}]", ids.join(","))})).await?;
        Self::agreed(&v, tr("没能删掉表情"))
    }
    fn agreed(v: &Value, or: &str) -> Res<()> {
        if v["data"]["result"].as_bool() == Some(true) { Ok(()) } else { Err(Error::Denied(or.into())) }
    }
    /// 红心同步成房间动态。失败不影响已经点上的红心
    pub async fn tell_heart(&self, id: &str, song: u64, biz: u64) -> Res<()> {
        let v = self.call(&format!("{MULTI}match/song/operate"), json!({"roomId": id, "songId": song.to_string(), "bizId": biz.to_string(), "operate": 5})).await?;
        if num(&v["data"]["failedCode"]) == 0 && v["data"]["result"].as_bool() != Some(false) { Ok(()) } else { Err(Error::Denied(tr("没有同步到房间").into())) }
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
        // 截图：32 位 BMP，透明度全是 0，要变成看得见的 PNG
        let mut bmp = b"BM".to_vec();
        bmp.extend(62u32.to_le_bytes());
        bmp.extend([0; 4]);
        bmp.extend(54u32.to_le_bytes());
        bmp.extend(40u32.to_le_bytes());
        bmp.extend(2i32.to_le_bytes());
        bmp.extend(1i32.to_le_bytes());
        bmp.extend(b"\x01\0\x20\0");
        bmp.extend([0; 24]);
        bmp.extend([10, 20, 30, 0, 40, 50, 60, 0]);
        let p = Pic::new(bmp, "截图").unwrap();
        assert_eq!((p.kind, p.w, p.h), ("png", 2, 1));
        assert_eq!(image::load_from_memory(&p.data).unwrap().to_rgba8().get_pixel(0, 0).0, [30, 20, 10, 255]);
        assert!(Pic::new(b"not a picture".to_vec(), "x.png").is_err());
        assert!(Pic::new(b"GIF89a\0\0\0\0\0".to_vec(), "x").is_err());
    }

    #[test]
    fn gifs_move_and_stay_small() {
        let mut gif = vec![];
        {
            let mut e = image::codecs::gif::GifEncoder::new(&mut gif);
            e.encode_frames((0..5u8).map(|i| image::Frame::from_parts(image::RgbaImage::from_pixel(300, 200, image::Rgba([i * 40, 0, 200, 255])), 0, 0, image::Delay::from_numer_denom_ms(if i == 0 { 0 } else { 50 }, 1)))).unwrap();
        }
        let p = Pic::new(gif, "x").unwrap();
        let f = motion(&p, 120, 1 << 20).unwrap();
        assert_eq!((f.len(), f[0].buffer().dimensions()), (5, (120, 80)));
        assert_eq!((Duration::from(f[0].delay()).as_millis(), Duration::from(f[1].delay()).as_millis()), (100, 50));
        // 红蓝换过来给界面用
        assert!(f[0].buffer().get_pixel(5, 5).0[0] > 150);
        // 放不下就再缩小
        let f = motion(&p, 300, 40_000).unwrap();
        assert!(f.iter().map(|f| f.buffer().len()).sum::<usize>() <= 40_000);
        let mut png = Cursor::new(vec![]);
        image::RgbImage::new(3, 5).write_to(&mut png, image::ImageFormat::Png).unwrap();
        assert!(motion(&Pic::new(png.into_inner(), "x").unwrap(), 120, 1 << 20).is_none());
        assert_eq!(tail("https://a.com/b/c.wav?x=1"), "c.wav");
    }

    #[test]
    fn a_kept_take_can_be_heard_and_leaves_no_file() {
        let k = Kept::new(Clip { wav: wav(&[9000; 16_000], 16_000), ms: 1000 }, vec![0.3; 20]).unwrap();
        let file = k.file.clone();
        assert_eq!(loudness(&file).unwrap().len(), 20);
        drop(k);
        let t = Instant::now();
        while file.exists() && t.elapsed().as_secs() < 3 {
            thread::sleep(Duration::from_millis(20))
        }
        assert!(!file.exists());
    }

    /// 界面在自己的线程上等结果，不在网络线程里；`wait` 会把两者混在一起，测不出来
    #[test]
    fn checks_the_log_from_the_ui_thread() {
        use std::{pin::pin, task::{Context, Poll, Waker}};
        fn outside<T>(f: impl Future<Output = T>) -> T {
            assert!(tokio::runtime::Handle::try_current().is_err());
            let (mut f, mut cx) = (pin!(f), Context::from_waker(Waker::noop()));
            loop {
                if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                    return v;
                }
                thread::sleep(Duration::from_millis(5))
            }
        }
        let a = Api::demo();
        let l = outside(a.history(1102, 0)).unwrap().0;
        let (mine, url) = l.iter().find_map(|m| match &m.media { Some(Media::Voice { url, .. }) if m.mine => Some((m.time, url.clone())), _ => None }).unwrap();
        assert!(outside(a.landed(1102, mine, &["ymusic/other/key.wav".into(), url.clone()])));
        assert!(!outside(a.landed(1102, mine, &["https://x.com/other.wav".into()])));
        assert!(!outside(a.landed(1102, mine + 120_000, &[url])));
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
        // 前半秒没声音，后半秒有
        let file = std::env::temp_dir().join("mp-loud.wav");
        let pcm: Vec<i16> = (0..16_000).map(|i| if i < 8000 { 0 } else if i % 2 == 0 { 16_384 } else { -16_384 }).collect();
        std::fs::write(&file, wav(&pcm, 16_000)).unwrap();
        let l = loudness(&file).unwrap();
        assert_eq!((l.len(), l[9], (l[10] * 10.).round()), (20, 0., 5.));
        assert_eq!(bars(&l, 4).iter().map(|v| (v * 10.).round()).collect::<Vec<_>>(), [0., 0., 10., 10.]);
        assert_eq!((bars(&l, 40).len(), bars(&[], 3), bars(&[0.001; 9], 3)[0] < 0.15), (40, vec![0.; 3], true));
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
