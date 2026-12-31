//! 边下边放：从本机缓存里挑一首无损和一首 MP3，用本机的慢速服务当网易云，音量为 0 地真放。
//! 不登录，也不访问外网。
use music_party::core::{
    audio::{Audio, outputs},
    flow::{Reader, Track, trial::{open, site}},
};
use rodio::{Decoder, Source};
use std::{fs, path::PathBuf, sync::Arc, thread::sleep, time::{Duration, Instant}};

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
fn show(ok: bool, name: &str, what: String) {
    println!("{} {name} {what}", if ok { "PASS" } else { "FAIL" })
}
/// 等到出声，返回用了多久
fn sound(a: &Audio, from: Instant) -> Option<u64> {
    sleep(ms(40));
    while a.waiting() {
        if from.elapsed() > ms(15_000) {
            return None;
        }
        sleep(ms(5))
    }
    (!a.failed() && !a.broke()).then(|| from.elapsed().as_millis() as u64)
}
fn song(t: Arc<Track>) -> Decoder<Reader> {
    let n = t.len();
    Decoder::builder().with_data(Reader::new(t, Arc::default()).unwrap()).with_byte_len(n).build().unwrap()
}

pub fn run() {
    let dir = music_party::core::account::data_dir().join("cache/audio");
    let mut all: Vec<(u64, PathBuf)> = fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| Some((e.metadata().ok()?.len(), e.path()))).collect();
    all.sort();
    let pick = |head: fn(&[u8]) -> bool, least: u64| all.iter().find(|(n, p)| *n > least && fs::read(p).is_ok_and(|b| head(&b))).map(|x| x.1.clone());
    let songs = [("无损", pick(|b| b.starts_with(b"fLaC"), 20_000_000)), ("MP3", pick(|b| b.starts_with(b"ID3") || b.starts_with(&[0xff, 0xfb]), 9_000_000))];
    if let Some(p) = songs[1].1.clone().or(songs[0].1.clone()) {
        devices(p)
    }
    std::thread::scope(|s| {
        for (kind, file) in songs {
            let Some(file) = file else { println!("SKIP 缓存里没有合适的{kind}"); continue };
            s.spawn(move || one(kind, file));
        }
    })
}

fn one(kind: &str, file: PathBuf) {
    let data = fs::read(&file).unwrap();
    let whole = Track::whole(file);
    let long = song(whole.clone()).total_duration().unwrap();
    let rate = (data.len() as f64 / long.as_secs_f64()) as usize;
    println!("     {kind} {:.1} MB，{} 秒，每秒 {} KB", data.len() as f64 / 1e6, long.as_secs(), rate / 1000);
    let tmp = std::env::temp_dir().join(format!("mp-flow-{}-{}", std::process::id(), data.len()));
    fs::create_dir_all(&tmp).unwrap();
    let a = Audio::new(false);
    a.volume(0.);

    // 五倍于播放的网速：从头放
    let s = site(data.clone(), rate * 5, usize::MAX, true);
    let (from, t) = (Instant::now(), open(&s, &tmp.join("1")));
    a.load(t.clone(), 0, false, true);
    let got = sound(&a, from);
    show(got.is_some_and(|g| g < 1500), kind, format!("从头放 {got:?} 毫秒出声，整首要下 {} 毫秒", long.as_millis() / 5));
    // 往后跳，再跳回来
    for at in [long.as_millis() as u64 * 6 / 10, 3000] {
        let from = Instant::now();
        a.seek(at);
        let got = sound(&a, from);
        sleep(ms(600));
        let off = a.position() as i64 - at as i64 - from.elapsed().as_millis() as i64 + got.unwrap_or(0) as i64;
        show(got.is_some() && off.abs() < 250, kind, format!("跳到 {} 秒，{got:?} 毫秒出声，进度差 {off} 毫秒，已下完 {}", at / 1000, t.done()));
    }
    a.stop();
    drop(t);

    // 房间里：放到一半时进来，出声时要对准房间那时的进度
    let s = site(data.clone(), rate * 5, usize::MAX, true);
    let (from, at) = (Instant::now(), long.as_millis() as u64 / 2);
    let t = open(&s, &tmp.join("2"));
    a.load(t.clone(), at + from.elapsed().as_millis() as u64, true, true);
    let got = sound(&a, from);
    sleep(ms(800));
    let off = a.position() as i64 - at as i64 - from.elapsed().as_millis() as i64;
    show(got.is_some() && off.abs() < 400, kind, format!("房间放到一半进来 {got:?} 毫秒出声，和房间差 {off} 毫秒，请求 {:?}", s.hits.lock().unwrap().len()));
    a.stop();
    drop(t);

    // 跳着下的和整首的，同一处的声音要一模一样
    let s = site(data.clone(), rate * 20, usize::MAX, true);
    let (mut x, mut y) = (song(open(&s, &tmp.join("3"))), song(whole.clone()));
    let mut same = true;
    for part in [0.7, 0.2, 0.9] {
        let at = long.mul_f64(part);
        same &= x.try_seek(at).is_ok() && y.try_seek(at).is_ok() && x.by_ref().take(40_000).eq(y.by_ref().take(40_000))
    }
    show(same, kind, "跳三处，声音和整首下完的一样".into());
    drop(x);

    // 固定码率的 MP3 直接算位置，和一帧帧数过去的比，差多少毫秒
    if kind == "MP3" {
        let n = whole.len();
        let mut q = Decoder::builder().with_data(Reader::new(whole.clone(), Arc::default()).unwrap()).with_byte_len(n).with_coarse_seek(true).build().unwrap();
        let (hz, ch) = (q.sample_rate().get() as usize, q.channels().get() as usize);
        let worst = [0.3, 0.6, 0.85].map(|part| {
            let at = long.mul_f64(part);
            y.try_seek(at - ms(200)).unwrap();
            let wide: Vec<f32> = y.by_ref().take(hz * ch / 2).step_by(ch).collect();
            q.try_seek(at).unwrap();
            let bit: Vec<f32> = q.by_ref().take(3000 * ch).step_by(ch).skip(2000).collect();
            let miss = |i: usize| wide[i..].iter().zip(&bit).map(|(a, b)| (a - b).powi(2)).sum::<f32>();
            let i = (0..wide.len() - bit.len()).min_by(|a, b| miss(*a).total_cmp(&miss(*b))).unwrap();
            (i as i64 - 2000) * 1000 / hz as i64 - 200
        });
        show(worst.iter().all(|d| d.abs() < 80), kind, format!("直接算出的位置，和准确位置差 {worst:?} 毫秒"));
    }

    // 放着放着地址失效：把下好的放完再停，不当成放完
    let s = site(data.clone(), rate * 4, usize::MAX, true);
    let t = open(&s, &tmp.join("5"));
    a.load(t.clone(), 0, false, true);
    sleep(ms(1200));
    s.dead.store(true, std::sync::atomic::Ordering::Relaxed);
    let (from, early) = (Instant::now(), a.broke());
    while !a.broke() && from.elapsed() < ms(8000) {
        sleep(ms(20))
    }
    let pos = a.position();
    show(!early && a.broke() && a.ended() == 0 && pos > 2000, kind, format!("地址失效后又放了 {} 毫秒，停在 {pos} 毫秒", from.elapsed().as_millis()));
    a.stop();
    drop(t);

    // 网速只有播放的六成：断断续续地等，但不丢、不当成放完
    let s = site(data, rate * 6 / 10, usize::MAX, true);
    let (from, t) = (Instant::now(), open(&s, &tmp.join("4")));
    a.load(t.clone(), 0, false, true);
    let (mut held, mut last, mut back) = (0, false, false);
    let mut pos = 0;
    while from.elapsed() < ms(16_000) {
        let w = a.waiting();
        held += (w && !last) as u32;
        last = w;
        back |= a.position() < pos;
        pos = a.position();
        sleep(ms(10))
    }
    show(held >= 2 && !back && a.ended() == 0 && !a.broke() && (4000..12_000).contains(&pos), kind, format!("网很慢时 16 秒放了 {pos} 毫秒，停下来等了 {held} 次，进度没有倒退 {}", !back));
    // 等的时候换歌要马上换
    let from = Instant::now();
    a.load(whole, 1000, false, true);
    let got = sound(&a, from);
    show(got.is_some_and(|g| g < 500), kind, format!("等着时换一首，{got:?} 毫秒出声"));
    a.stop();
    drop((a, t));
    sleep(ms(700));
    show(fs::read_dir(&tmp).unwrap().flatten().all(|e| e.path().extension().is_none()), kind, "没下完的都删掉了".into());
    let _ = fs::remove_dir_all(tmp);
}

/// 用真实的下载地址试一次：能不能跳着下，跳到的内容对不对。只取一首歌
pub async fn live(a: &music_party::core::api::Api, id: u64) {
    let from = Instant::now();
    let t = match a.fetch(id, "higher").await {
        Ok(t) => t,
        Err(e) => return println!("FAIL 取歌 {e}"),
    };
    let (asked, fresh) = (from.elapsed().as_millis(), !t.done());
    let u = t.clone();
    let (took, jumped, d) = std::thread::spawn(move || {
        let from = Instant::now();
        let n = u.len();
        let mut d = Decoder::builder().with_data(Reader::new(u.clone(), Arc::default()).unwrap()).with_byte_len(n).with_coarse_seek(true).build().unwrap();
        let long = d.total_duration().unwrap();
        d.try_seek(long.mul_f64(0.8)).unwrap();
        let some = d.by_ref().take(20_000).count();
        (from.elapsed().as_millis(), !u.done(), some)
    }).join().unwrap();
    show(d == 20_000, "真实地址", format!("{:.1} MB，本来没有缓存 {fresh}，拿到地址并连上 {asked} 毫秒，跳到八成处解出声音 {took} 毫秒，当时还没下完 {jumped}", t.len() as f64 / 1e6));
    let ok = t.finish().await.is_ok_and(|p| fs::metadata(p).is_ok_and(|m| m.len() == t.len()));
    show(ok, "真实地址", format!("整首下完 {} 毫秒", from.elapsed().as_millis()))
}

/// 换到每个接着的输出设备再换回来，进度要接得上。选一个不存在的时用系统的
fn devices(song: PathBuf) {
    let l = outputs();
    println!("     输出设备 {} 个：{}", l.len(), l.iter().map(|d| d[1].as_str()).collect::<Vec<_>>().join("、"));
    let a = Audio::new(false);
    a.volume(0.);
    a.load(Track::whole(song), 5000, false, true);
    sleep(ms(500));
    for (name, id) in l.iter().map(|d| (d[1].clone(), Some(d[0].clone()))).chain([("不存在的".into(), Some("wasapi:{没有}".into())), ("跟随系统".into(), None)]) {
        let (from, at) = (Instant::now(), a.position());
        a.output(id);
        sleep(ms(1500));
        let (gone, went) = (from.elapsed().as_millis() as u64, a.position() - at.min(a.position()));
        show(!a.failed() && !a.deaf() && went > 300 && went < gone, "换到", format!("{name}：{gone} 毫秒里放了 {went} 毫秒"))
    }
}
