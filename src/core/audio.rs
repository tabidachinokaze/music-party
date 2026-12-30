//! 播放：独立线程持有声卡。没有声卡时照常运行，只是没有声音。
//! 换耳机、拔音箱时跟着系统的默认设备走，从断开的地方接着放。
use rodio::{CpalError, CpalErrorKind, Decoder, DeviceSinkBuilder, MixerDeviceSink, Player};
use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

enum Cmd {
    Load(PathBuf, u64, bool),
    Pause(bool),
    Seek(u64),
    Volume(f32),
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
    pub fn load(&self, file: PathBuf, at_ms: u64, playing: bool) {
        self.s.pos.store(at_ms, Relaxed);
        self.s.failed.store(false, Relaxed);
        let _ = self.tx.send(Cmd::Load(file, at_ms, playing));
    }
    pub fn pause(&self, yes: bool) {
        let _ = self.tx.send(Cmd::Pause(yes));
    }
    pub fn seek(&self, ms: u64) {
        self.s.pos.store(ms, Relaxed);
        let _ = self.tx.send(Cmd::Seek(ms));
    }
    pub fn volume(&self, v: f32) {
        let _ = self.tx.send(Cmd::Volume(v.clamp(0., 1.)));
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
    /// 没有可用的声音设备，接上后会自己接着放
    pub fn deaf(&self) -> bool {
        self.s.deaf.load(Relaxed)
    }
}

/// 打开的声音设备，`gone` 表示它断开了或者系统换了默认设备
struct Out {
    sink: MixerDeviceSink,
    gone: Arc<AtomicBool>,
}

fn open() -> Option<Out> {
    let gone = Arc::new(AtomicBool::new(false));
    let g = gone.clone();
    let heard = move |e: CpalError| {
        // 偶尔卡一下、没拿到高优先级，声音都还在
        if !matches!(e.kind(), CpalErrorKind::Xrun | CpalErrorKind::RealtimeDenied | CpalErrorKind::DeviceChanged) {
            g.store(true, Relaxed)
        }
    };
    let mut sink = DeviceSinkBuilder::from_default_device().and_then(|b| b.with_error_callback(heard).open_sink_or_fallback()).ok()?;
    sink.log_on_drop(false);
    Some(Out { sink, gone })
}

fn start(o: &Out, file: &Path, at: u64, playing: bool, vol: f32) -> Option<Player> {
    let p = Player::connect_new(o.sink.mixer());
    p.pause();
    p.set_volume(vol);
    p.append(Decoder::try_from(File::open(file).ok()?).ok()?);
    if at > 0 {
        let _ = p.try_seek(Duration::from_millis(at));
    }
    if playing {
        p.play();
    }
    Some(p)
}

/// 断开后等一下再开：拔插那一刻系统会连着变几次
const SETTLE: Duration = Duration::from_millis(400);
const RETRY: Duration = Duration::from_secs(2);

fn run(rx: Receiver<Cmd>, s: Arc<Shared>, silent: bool) {
    let mut out: Option<Out> = None;
    let mut player: Option<Player> = None;
    // 正在放的文件和放没放着，设备换了以后照着接上
    let mut song: Option<(PathBuf, bool)> = None;
    let mut again: Option<Instant> = None;
    let mut vol = 0.7f32;
    loop {
        // 放着歌时进度记得细一些，逐字歌词才走得匀
        let every = if player.as_ref().is_some_and(|p| !p.is_paused()) { 20 } else { 100 };
        match rx.recv_timeout(Duration::from_millis(every)) {
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Cmd::Load(file, at, playing)) => {
                (player, song, again) = (None, None, None);
                s.deaf.store(false, Relaxed);
                if silent {
                    continue;
                }
                if out.as_ref().is_none_or(|o| o.gone.load(Relaxed)) {
                    // 先放掉旧的再开新的
                    drop(out.take());
                    out = open()
                }
                player = out.as_ref().and_then(|o| start(o, &file, at, playing, vol));
                s.failed.store(player.is_none(), Relaxed);
                song = player.is_some().then_some((file, playing))
            }
            Ok(Cmd::Pause(yes)) => {
                if let Some(x) = &mut song {
                    x.1 = !yes
                }
                if let Some(p) = &player {
                    if yes { p.pause() } else { p.play() }
                }
            }
            Ok(Cmd::Seek(ms)) => {
                s.pos.store(ms, Relaxed);
                if let Some(p) = &player {
                    let _ = p.try_seek(Duration::from_millis(ms));
                }
            }
            Ok(Cmd::Volume(v)) => {
                vol = v;
                if let Some(p) = &player {
                    p.set_volume(v);
                }
            }
            Ok(Cmd::Stop) => {
                (player, song, again) = (None, None, None);
                s.deaf.store(false, Relaxed);
                s.pos.store(0, Relaxed)
            }
            #[cfg(test)]
            Ok(Cmd::Cut) => if let Some(o) = &out {
                o.gone.store(true, Relaxed)
            },
        }
        if let Some(p) = &player {
            if p.empty() {
                (player, song) = (None, None);
                s.ended.fetch_add(1, Relaxed);
            } else {
                s.pos.store(p.get_pos().as_millis() as u64, Relaxed);
            }
        }
        if out.as_ref().is_some_and(|o| o.gone.load(Relaxed)) {
            // 进度留在 pos 里
            player = None;
            out = None;
            again = song.is_some().then(|| Instant::now() + SETTLE)
        }
        if again.is_some_and(|t| Instant::now() >= t) {
            again = None;
            out = open();
            match (&out, &song) {
                (Some(o), Some((file, playing))) => {
                    player = start(o, file, s.pos.load(Relaxed), *playing, vol);
                    s.failed.store(player.is_none(), Relaxed)
                }
                (None, Some(_)) => again = Some(Instant::now() + RETRY),
                _ => {}
            }
            s.deaf.store(again.is_some(), Relaxed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        a.load(file.clone(), 0, true);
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
        a.load("not-a-file".into(), 0, true);
        wait(300);
        assert!(a.failed());
    }
}
