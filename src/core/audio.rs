//! 播放：独立线程持有声卡。没有声卡时照常运行，只是没有声音。
use rodio::{Decoder, DeviceSinkBuilder, Player};
use std::{
    fs::File,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::Duration,
};

enum Cmd {
    Load(PathBuf, u64, bool),
    Pause(bool),
    Seek(u64),
    Volume(f32),
    Stop,
}

#[derive(Default)]
struct Shared {
    pos: AtomicU64,
    /// 自然播完的次数，界面据此切下一首
    ended: AtomicU64,
    failed: AtomicBool,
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
}

fn run(rx: Receiver<Cmd>, s: Arc<Shared>, silent: bool) {
    let mut out = None;
    let mut player: Option<Player> = None;
    let mut vol = 0.7f32;
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Cmd::Load(file, at, playing)) => {
                player = None;
                if silent {
                    continue;
                }
                if out.is_none() {
                    out = DeviceSinkBuilder::open_default_sink().ok();
                }
                let made = out.as_ref().and_then(|o| {
                    let p = Player::connect_new(o.mixer());
                    p.pause();
                    p.set_volume(vol);
                    p.append(Decoder::try_from(File::open(&file).ok()?).ok()?);
                    if at > 0 {
                        let _ = p.try_seek(Duration::from_millis(at));
                    }
                    if playing {
                        p.play();
                    }
                    Some(p)
                });
                s.failed.store(made.is_none(), Relaxed);
                player = made;
            }
            Ok(Cmd::Pause(yes)) => {
                if let Some(p) = &player {
                    if yes { p.pause() } else { p.play() }
                }
            }
            Ok(Cmd::Seek(ms)) => {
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
            Ok(Cmd::Stop) => player = None,
        }
        if let Some(p) = &player {
            if p.empty() {
                player = None;
                s.ended.fetch_add(1, Relaxed);
            } else {
                s.pos.store(p.get_pos().as_millis() as u64, Relaxed);
            }
        }
    }
}
