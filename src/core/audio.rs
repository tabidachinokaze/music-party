//! 播放：独立线程持有声卡。没有声卡时照常运行，只是没有声音。
//! 换耳机、拔音箱时跟着系统的默认设备走，从断开的地方接着放。
use super::flow::{Reader, Seat, Track};
use rodio::{CpalError, CpalErrorKind, Decoder, Device, DeviceSinkBuilder, DeviceTrait, MixerDeviceSink, Player, Source, cpal::{self, traits::HostTrait}};
use std::{
    io::{Read, Seek, SeekFrom},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

enum Cmd {
    /// 位置；这个位置是什么时候的，之后一直在走（房间）；要不要出声
    Load(Arc<Track>, u64, Option<Instant>, bool),
    Pause(bool),
    Seek(u64, Option<Instant>),
    Volume(f32),
    /// 输出设备的编号，空的跟随系统
    Out(String),
    Stop,
    /// 假装声音设备断开了
    #[cfg(test)]
    Cut,
}

#[derive(Default)]
struct Shared {
    pos: AtomicU64,
    /// 自然播完的次数，界面据此切下一首
    ended: AtomicU64,
    failed: AtomicBool,
    /// 网断了太久，后面的没下到
    broke: AtomicBool,
    /// 还没下到，正等着
    wait: AtomicBool,
    /// 放着放着设备没了，正等着接上
    deaf: AtomicBool,
}

pub struct Audio {
    tx: Sender<Cmd>,
    s: Arc<Shared>,
}

impl Audio {
    /// silent：不打开声卡（自动检查时使用，避免在用户电脑上出声）
    pub fn new(silent: bool) -> Self {
        let (tx, rx) = channel();
        let s = Arc::new(Shared::default());
        let sh = s.clone();
        thread::Builder::new().name("audio".into()).spawn(move || run(rx, sh, silent)).expect("无法启动播放线程");
        Self { tx, s }
    }
    /// 没下完也能放。`live` 为房间里的歌：等下载时房间还在走，出声时对准那时的进度
    pub fn load(&self, t: Arc<Track>, at_ms: u64, live: bool, playing: bool) {
        self.s.pos.store(at_ms, Relaxed);
        self.s.failed.store(false, Relaxed);
        self.s.broke.store(false, Relaxed);
        self.s.wait.store(true, Relaxed);
        let _ = self.tx.send(Cmd::Load(t, at_ms, live.then(Instant::now), playing));
    }
    pub fn pause(&self, yes: bool) {
        let _ = self.tx.send(Cmd::Pause(yes));
    }
    pub fn seek(&self, ms: u64) {
        self.s.pos.store(ms, Relaxed);
        let _ = self.tx.send(Cmd::Seek(ms, None));
    }
    /// 对准房间的进度，它一直在走
    pub fn follow(&self, ms: u64) {
        self.s.pos.store(ms, Relaxed);
        let _ = self.tx.send(Cmd::Seek(ms, Some(Instant::now())));
    }
    pub fn volume(&self, v: f32) {
        let _ = self.tx.send(Cmd::Volume(v.clamp(0., 1.)));
    }
    /// 换输出设备，正放着的从原处接着放
    pub fn output(&self, id: Option<String>) {
        let _ = self.tx.send(Cmd::Out(id.unwrap_or_default()));
    }
    pub fn stop(&self) {
        self.s.pos.store(0, Relaxed);
        let _ = self.tx.send(Cmd::Stop);
    }
    pub fn position(&self) -> u64 {
        self.s.pos.load(Relaxed)
    }
    pub fn ended(&self) -> u64 {
        self.s.ended.load(Relaxed)
    }
    pub fn failed(&self) -> bool {
        self.s.failed.load(Relaxed)
    }
    /// 网断了太久，停在 `position` 那里
    pub fn broke(&self) -> bool {
        self.s.broke.load(Relaxed)
    }
    /// 后面的还没下到，暂时没有声音
    pub fn waiting(&self) -> bool {
        self.s.wait.load(Relaxed)
    }
    /// 没有可用的声音设备，接上后会自己接着放
    pub fn deaf(&self) -> bool {
        self.s.deaf.load(Relaxed)
    }
}

/// 打开的声音设备，`gone` 表示它断开了或者系统换了默认设备
struct Out {
    sink: MixerDeviceSink,
    gone: Arc<AtomicBool>,
    /// 选定的设备没接上，先用系统的
    stray: bool,
}

/// 现在接着的输出设备：编号和名字
pub fn outputs() -> Vec<[String; 2]> {
    let l = cpal::default_host().output_devices();
    let mut l: Vec<_> = l.into_iter().flatten().filter_map(|d| Some([d.id().ok()?.to_string(), d.description().ok()?.name().to_string()])).collect();
    l.sort_by(|a, b| a[1].cmp(&b[1]));
    l
}
fn find(id: &str) -> Option<Device> {
    cpal::default_host().device_by_id(&id.parse().ok()?)
}

fn open(want: &str) -> Option<Out> {
    let device = if want.is_empty() { None } else { find(want) };
    let own = device.and_then(|d| connect(DeviceSinkBuilder::from_device(d).ok()?));
    let stray = own.is_none() && !want.is_empty();
    let (sink, gone) = own.or_else(|| connect(DeviceSinkBuilder::from_default_device().ok()?))?;
    Some(Out { sink, gone, stray })
}

fn connect(b: DeviceSinkBuilder) -> Option<(MixerDeviceSink, Arc<AtomicBool>)> {
    let gone = Arc::new(AtomicBool::new(false));
    let g = gone.clone();
    let heard = move |e: CpalError| {
        // 偶尔卡一下、没拿到高优先级，声音都还在
        if !matches!(e.kind(), CpalErrorKind::Xrun | CpalErrorKind::RealtimeDenied | CpalErrorKind::DeviceChanged) {
            g.store(true, Relaxed)
        }
    };
    let mut sink = b.with_error_callback(heard).open_sink_or_fallback().ok()?;
    sink.log_on_drop(false);
    Some((sink, gone))
}

type Song = Decoder<Reader>;

/// 每秒的声音大约占多少字节
fn rate(t: &Track, d: &Song) -> u64 {
    d.total_duration().filter(|d| !d.is_zero()).map_or(40_000, |d| (t.len() as f64 / d.as_secs_f64()) as u64)
}
/// 剩下不到这么多就先停住。解码在声卡的线程里，等到读空了再等，整个声音设备都会卡住
fn low(rate: u64) -> u64 {
    (rate / 2).max(16 << 10)
}

/// 打开、跳到位置、攒够开头一小段。可能要等下载，所以不在播放线程里做。
/// `since` 有值时，`at` 是那一刻的进度，之后一直在走（房间）
fn ready(t: &Arc<Track>, seat: &Arc<Seat>, at: u64, since: Option<Instant>) -> Option<(Song, u64)> {
    let aim = || at + since.map_or(0, |s| s.elapsed().as_millis() as u64);
    let mut r = Reader::new(t.clone(), seat.clone()).ok()?;
    // MP3 要准确地跳，得从头一路数过去，前面的都要先下完。每秒字节数固定的可以直接算出来
    let quick = !t.done() && aim() > 0 && steady(&mut r, aim());
    r.rewind().ok()?;
    let mut d = Decoder::builder().with_data(r).with_byte_len(t.len()).with_coarse_seek(quick).build().ok()?;
    let (mut to, rate) = (aim(), rate(t, &d));
    if to > 0 {
        let _ = d.try_seek(Duration::from_millis(to));
    }
    // 等的时候房间又往前走了，差得多就再跟一下
    for _ in 0..4 {
        t.wait(seat, low(rate) + rate);
        if aim() - to < 150 || seat.left() {
            break;
        }
        to = aim();
        let _ = d.try_seek(Duration::from_millis(to));
    }
    Some((d, to))
}

/// 一帧 MP3 的码率（kbps）和字节数，只认 Layer III
fn frame(h: &[u8]) -> Option<(u32, usize)> {
    const V1: [u32; 15] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
    const V2: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    if h.len() < 4 || h[0] != 0xff || h[1] & 0xe6 != 0xe2 {
        return None;
    }
    let ver = h[1] >> 3 & 3;
    let kbps = *if ver == 3 { &V1 } else { &V2 }.get((h[2] >> 4) as usize).filter(|k| **k > 0)?;
    let hz = [44100, 48000, 32000].get((h[2] >> 2 & 3) as usize)? / match ver { 3 => 1, 2 => 2, 0 => 4, _ => return None };
    Some((kbps, (if ver == 3 { 144_000 } else { 72_000 } * kbps / hz + (h[2] >> 1 & 1) as u32) as usize))
}
/// 从 `b` 开头起连着的几帧都是这个码率
fn chain(mut b: &[u8], kbps: u32, n: usize) -> bool {
    (0..n).all(|_| match frame(b) {
        Some((k, len)) if k == kbps && len < b.len() => {
            b = &b[len..];
            true
        }
        _ => false,
    })
}
/// 是不是从头到尾码率不变的 MP3。看开头的标记；没有标记的，开头和要跳去的地方码率要一样
fn steady(r: &mut Reader, at: u64) -> bool {
    let mut look = |at: u64, n: usize| {
        let mut b = vec![];
        r.seek(SeekFrom::Start(at)).ok()?;
        r.take(n as u64).read_to_end(&mut b).ok()?;
        Some(b)
    };
    let Some(h) = look(0, 10) else { return false };
    // 前面可能有封面和歌名
    let from = if h.starts_with(b"ID3") && h.len() == 10 { 10 + h[6..].iter().fold(0, |n, b| n << 7 | (*b & 0x7f) as u64) } else { 0 };
    let Some(b) = look(from, 16 << 10) else { return false };
    let Some((kbps, len)) = frame(&b) else { return false };
    let first = &b[..len.min(b.len())];
    let has = |w: &[u8]| first.windows(4).any(|x| x == w);
    if has(b"Info") || has(b"Xing") || has(b"VBRI") {
        return has(b"Info");
    }
    let Some(there) = look(from + at * kbps as u64 / 8, 16 << 10) else { return false };
    chain(&b, kbps, 8) && (0..there.len().min(4 << 10)).any(|i| chain(&there[i..], kbps, 6))
}

fn start(o: &Out, d: Song, playing: bool, vol: f32) -> Player {
    let p = Player::connect_new(o.sink.mixer());
    p.pause();
    p.set_volume(vol);
    p.append(d);
    if playing {
        p.play();
    }
    p
}

/// 断开后等一下再开：拔插那一刻系统会连着变几次
const SETTLE: Duration = Duration::from_millis(400);
const RETRY: Duration = Duration::from_secs(2);
/// 选定的设备没接上时，隔这么久看一眼它回来没有
const LOOK: Duration = Duration::from_secs(3);

/// 正在放的歌，设备换了以后照着接上
struct Now {
    t: Arc<Track>,
    playing: bool,
    seat: Arc<Seat>,
    player: Option<Player>,
    /// 播放器从 0 数起，加上它才是歌里的位置
    base: u64,
    rate: u64,
    /// 没下到，先停住等
    held: bool,
}
impl Drop for Now {
    fn drop(&mut self) {
        self.seat.leave()
    }
}

fn run(rx: Receiver<Cmd>, s: Arc<Shared>, silent: bool) {
    let mut out: Option<Out> = None;
    let mut now: Option<Now> = None;
    let mut again: Option<Instant> = None;
    // 现在的音量和要调到的音量，慢一点点过去，听不出跳
    let (mut vol, mut goal) = (0.7f32, 0.7f32);
    let (mut want, mut looked) = (String::new(), Instant::now());
    // 准备好的歌从这里回来，用座位认是不是还要的那一次
    let (made, got) = channel::<(Arc<Seat>, Option<(Song, u64)>)>();
    let begin = |t: Arc<Track>, at: u64, since: Option<Instant>, playing: bool| {
        let seat = Arc::new(Seat::default());
        let (tx, a, b) = (made.clone(), t.clone(), seat.clone());
        let ok = thread::Builder::new().name("audio-open".into()).spawn(move || {
            let r = ready(&a, &b, at, since);
            drop(a);
            let _ = tx.send((b, r));
        });
        if ok.is_err() {
            let _ = made.send((seat.clone(), None));
        }
        Now { t, playing, seat, player: None, base: 0, rate: 0, held: false }
    };
    loop {
        // 放着歌时进度记得细一些，逐字歌词才走得匀
        let every = if now.as_ref().is_some_and(|n| n.playing || n.player.is_none()) { 20 } else { 100 };
        match rx.recv_timeout(Duration::from_millis(every)) {
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Cmd::Load(t, at, since, playing)) => {
                (now, again) = (None, None);
                s.deaf.store(false, Relaxed);
                s.failed.store(false, Relaxed);
                s.broke.store(false, Relaxed);
                if silent {
                    s.wait.store(false, Relaxed);
                    continue;
                }
                vol = goal;
                if out.as_ref().is_none_or(|o| o.stray || o.gone.load(Relaxed)) {
                    // 先放掉旧的再开新的
                    drop(out.take());
                    out = open(&want)
                }
                if out.is_some() { now = Some(begin(t, at, since, playing)) } else { s.failed.store(true, Relaxed) }
            }
            Ok(Cmd::Pause(yes)) => if let Some(n) = &mut now {
                n.playing = !yes;
                if let Some(p) = &n.player {
                    if yes { p.pause() } else if !n.held { p.play() }
                }
            },
            Ok(Cmd::Seek(ms, since)) => {
                s.pos.store(ms, Relaxed);
                match &mut now {
                    Some(Now { player: Some(p), t, base, .. }) if t.done() => {
                        let _ = p.try_seek(Duration::from_millis(ms));
                        *base = 0
                    }
                    // 没有设备时等接上再从这里放
                    Some(n) if again.is_none() => {
                        let (t, playing) = (n.t.clone(), n.playing);
                        now = Some(begin(t, ms, since, playing))
                    }
                    _ => {}
                }
            }
            Ok(Cmd::Volume(v)) => {
                goal = v;
                if now.as_ref().is_none_or(|n| !n.playing) {
                    vol = v
                }
            }
            Ok(Cmd::Out(id)) => if id != want {
                want = id;
                if let Some(o) = &out {
                    o.gone.store(true, Relaxed)
                }
            },
            Ok(Cmd::Stop) => {
                (now, again) = (None, None);
                s.deaf.store(false, Relaxed);
                s.failed.store(false, Relaxed);
                s.broke.store(false, Relaxed);
                s.pos.store(0, Relaxed)
            }
            #[cfg(test)]
            Ok(Cmd::Cut) => if let Some(o) = &out {
                o.gone.store(true, Relaxed)
            },
        }
        if let Some(p) = now.as_ref().and_then(|n| n.player.as_ref()) && (vol != goal || p.volume() != vol) {
            vol += (goal - vol).clamp(-0.05, 0.05);
            p.set_volume(vol)
        }
        if now.is_some() && looked.elapsed() > LOOK && let Some(o) = out.as_ref().filter(|o| o.stray) {
            looked = Instant::now();
            if find(&want).is_some() {
                o.gone.store(true, Relaxed)
            }
        }
        while let Ok((seat, r)) = got.try_recv() {
            let Some(n) = now.as_mut().filter(|n| Arc::ptr_eq(&n.seat, &seat)) else { continue };
            match (r, &out) {
                (Some((d, at)), Some(o)) if !n.t.bad() || n.t.ahead(&seat) == u64::MAX => {
                    (n.rate, n.base) = (rate(&n.t, &d), at);
                    s.pos.store(at, Relaxed);
                    n.player = Some(start(o, d, n.playing, vol))
                }
                _ => {
                    if n.t.bad() { &s.broke } else { &s.failed }.store(true, Relaxed);
                    now = None
                }
            }
        }
        if let Some(n) = &mut now && let Some(p) = &n.player {
            let ahead = if n.t.done() { u64::MAX } else { n.t.ahead(&n.seat) };
            let broke = n.t.bad() && ahead < low(n.rate);
            if !p.empty() && !broke {
                s.pos.store(n.base + p.get_pos().as_millis() as u64, Relaxed);
                if n.held && ahead >= low(n.rate) + n.rate * 4 {
                    n.held = false;
                    if n.playing { p.play() }
                } else if !n.held && ahead < low(n.rate) {
                    n.held = true;
                    p.pause()
                }
            } else {
                // 没下到就断了的不算放完
                if broke { s.broke.store(true, Relaxed) } else { s.ended.fetch_add(1, Relaxed); }
                now = None
            }
        }
        if out.as_ref().is_some_and(|o| o.gone.load(Relaxed)) {
            // 进度留在 pos 里
            if let Some(n) = &mut now {
                n.seat.leave();
                (n.seat, n.player) = (Arc::default(), None)
            }
            out = None;
            again = now.is_some().then(|| Instant::now() + SETTLE)
        }
        if again.is_some_and(|t| Instant::now() >= t) {
            again = None;
            out = open(&want);
            match (&out, &now) {
                (Some(_), Some(n)) => {
                    let (t, playing) = (n.t.clone(), n.playing);
                    now = Some(begin(t, s.pos.load(Relaxed), None, playing))
                }
                (None, Some(_)) => again = Some(Instant::now() + RETRY),
                _ => {}
            }
            s.deaf.store(again.is_some(), Relaxed)
        }
        s.wait.store(again.is_none() && now.as_ref().is_some_and(|n| n.player.is_none() || n.held), Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_steady_mp3_skips_ahead() {
        // 44.1kHz 的 128k 每帧 417 字节，320k 每帧 1044 字节
        assert_eq!(frame(&[0xff, 0xfb, 0x90, 0]), Some((128, 417)));
        assert_eq!(frame(&[0xff, 0xfb, 0xe2, 0]), Some((320, 1045)));
        assert_eq!((frame(b"fLaC"), frame(&[0xff, 0xf1, 0x50, 0x80])), (None, None));
        let make = |b: u8, n: usize, tag: &[u8]| {
            let mut f = vec![0; frame(&[0xff, 0xfb, b, 0]).unwrap().1];
            f[..3].copy_from_slice(&[0xff, 0xfb, b]);
            f[36..36 + tag.len()].copy_from_slice(tag);
            f.repeat(n)
        };
        let cover = [b"ID3\x03\0\0\0\0\x02\x05".to_vec(), vec![7; 261]].concat();
        let same = [cover.clone(), make(0x90, 400, b"")].concat();
        let mixed = [make(0x90, 100, b""), make(0xe0, 200, b"")].concat();
        for (i, (data, want)) in [(same, true), (mixed, false), ([make(0x90, 1, b"Info"), make(0x90, 9, b"")].concat(), true), ([cover, make(0x90, 1, b"Xing"), make(0x90, 400, b"")].concat(), false), (vec![0; 9000], false)].into_iter().enumerate() {
            let file = std::env::temp_dir().join(format!("music-party-steady-{}-{i}", std::process::id()));
            std::fs::write(&file, data).unwrap();
            let mut r = Reader::new(Track::whole(file.clone()), Arc::default()).unwrap();
            assert_eq!(steady(&mut r, 5000), want, "第 {i} 个");
            drop(r);
            let _ = std::fs::remove_file(file);
        }
    }

    /// 真实声卡上走一遍：静音播放 3 秒测试音，核对进度、暂停、跳转和播完
    #[test]
    #[ignore = "需要声卡"]
    fn plays_to_the_end() {
        let wait = |ms| thread::sleep(Duration::from_millis(ms));
        let a = Audio::new(false);
        a.volume(0.);
        // 3 秒 440Hz 单声道 WAV
        let pcm: Vec<u8> = (0..44100 * 3).flat_map(|i| ((((i as f32) * 440. * std::f32::consts::TAU / 44100.).sin() * 9000.) as i16).to_le_bytes()).collect();
        let n = pcm.len() as u32;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + n).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend(44100u32.to_le_bytes());
        wav.extend(88200u32.to_le_bytes());
        wav.extend(b"\x02\0\x10\0data");
        wav.extend(n.to_le_bytes());
        wav.extend(pcm);
        let file = std::env::temp_dir().join("music-party-tone.wav");
        std::fs::write(&file, wav).unwrap();
        a.load(Track::whole(file.clone()), 0, false, true);
        wait(1000);
        assert!(!a.failed(), "没有打开声卡或解码失败");
        let p = a.position();
        assert!((500..1200).contains(&p), "进度 {p}");
        a.pause(true);
        wait(250);
        let p = a.position();
        wait(400);
        assert_eq!(a.position(), p, "暂停后仍在走");
        // 设备断开后重新打开，停在原处；放着的接着放
        a.tx.send(Cmd::Cut).unwrap();
        wait(1200);
        assert!(!a.failed() && !a.deaf(), "没有重新打开设备");
        assert!(a.position().abs_diff(p) < 80, "接上后进度变了：{p} → {}", a.position());
        a.pause(false);
        wait(400);
        a.tx.send(Cmd::Cut).unwrap();
        wait(150);
        let p = a.position();
        wait(1200);
        assert!((p + 200..p + 1200).contains(&a.position()), "没有接着放：{p} → {}", a.position());
        assert_eq!(a.ended(), 0);
        a.seek(2500);
        wait(1300);
        assert_eq!(a.ended(), 1, "没有播完，停在 {}", a.position());
        let _ = std::fs::remove_file(file);
        a.load(Track::whole("not-a-file".into()), 0, false, true);
        wait(300);
        assert!(a.failed());
    }
}
