//! 边下边放：一首歌先下开头一小段就能出声，剩下的接着下。
//! 要的位置还没下到时，从那里重新接着下，前面空着的回头再补；补齐后才进缓存。
//! 没有人再用这首歌时停止下载，没下完的文件一起删掉。
use super::{
    api::{Error, Res, runtime},
    loud::Loud,
    tongue::tr,
};
use reqwest::{Client, Response, StatusCode, header};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio::time::timeout;

/// 差得不远就等它自己下到，不重新连
const NEAR: u64 = 256 << 10;
/// 这么久一点都没收到就重新连
const STALL: Duration = Duration::from_secs(10);
/// 断网这么久还没恢复就不再等
const GIVE_UP: Duration = Duration::from_secs(90);

struct State {
    file: PathBuf,
    /// 已经下好的区间，从小到大，互不相接
    have: Vec<(u64, u64)>,
    /// 有人正等着的位置
    want: Option<u64>,
    done: bool,
    bad: bool,
}
impl State {
    /// 从 `at` 起连续下好到哪里；`at` 还没下就是它自己
    fn end_of(&self, at: u64) -> u64 {
        self.have.iter().find(|h| h.0 <= at && at < h.1).map_or(at, |h| h.1)
    }
    /// 记下新下好的一段，返回是不是真的多了
    fn add(&mut self, from: u64, to: u64) -> bool {
        let more = self.end_of(from) < to;
        let (mut a, mut b) = (from, to);
        self.have.retain(|h| {
            let apart = h.1 < a || b < h.0;
            if !apart {
                (a, b) = (a.min(h.0), b.max(h.1))
            }
            apart
        });
        let i = self.have.partition_point(|h| h.0 < a);
        self.have.insert(i, (a, b));
        self.want = self.want.filter(|w| self.end_of(*w) == *w);
        more
    }
}

/// 一首歌的文件，可能还没下完
pub struct Track {
    len: u64,
    s: Mutex<State>,
    grew: Condvar,
    /// 放到文件的哪里，空着的先补它后面的
    near: AtomicU64,
    loud: Mutex<Loud>,
}

/// 一次播放读到哪里、还要不要读
#[derive(Default)]
pub struct Seat {
    pos: AtomicU64,
    quit: AtomicBool,
}
impl Seat {
    /// 不再读了；正等着的也马上返回
    pub fn leave(&self) {
        self.quit.store(true, Relaxed)
    }
    pub fn left(&self) -> bool {
        self.quit.load(Relaxed)
    }
}

impl Track {
    /// 已经在本机的文件
    pub fn whole(file: PathBuf) -> Arc<Self> {
        let len = fs::metadata(&file).map_or(0, |m| m.len());
        Arc::new(Self { len, s: Mutex::new(State { file, have: vec![(0, len)], want: None, done: true, bad: false }), grew: Condvar::new(), near: AtomicU64::new(0), loud: Mutex::default() })
    }

    /// 开始下载，收到回应就返回。`None` 是服务器没说有多大，只能整首下完再放
    pub(super) async fn open(url: String, to: PathBuf) -> Res<Option<Arc<Self>>> {
        runtime()
            .spawn(async move {
                let bad = || Error::Unknown(tr("下载失败").into());
                let first = ask(&url, 0).await.map_err(|_| bad())?;
                let Some(len) = first.content_length().filter(|n| *n > 0) else { return Ok(None) };
                let io = |_| Error::Unknown(tr("写入缓存失败").into());
                fs::create_dir_all(to.parent().unwrap()).map_err(io)?;
                let part = to.with_extension(format!("{:08x}.part", rand::random::<u32>()));
                let file = File::create(&part).map_err(io)?;
                let t = Arc::new(Self {
                    len,
                    s: Mutex::new(State { file: part, have: vec![], want: None, done: false, bad: false }),
                    grew: Condvar::new(),
                    near: AtomicU64::new(0),
                    loud: Mutex::default(),
                });
                runtime().spawn(pull(Arc::downgrade(&t), url, first, file, to));
                Ok(Some(t))
            })
            .await
            .map_err(|e| Error::Unknown(e.to_string()))?
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.s.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn loud(&self) -> Loud {
        *self.loud.lock().unwrap()
    }
    pub(super) fn set_loud(&self, l: Loud) {
        *self.loud.lock().unwrap() = l
    }
    /// 现在的文件，下完前是半截的那个
    pub fn file(&self) -> PathBuf {
        self.lock().file.clone()
    }
    pub fn len(&self) -> u64 {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// 整首都在本机了
    pub fn done(&self) -> bool {
        self.lock().done
    }
    /// 下不下去了
    pub fn bad(&self) -> bool {
        self.lock().bad
    }
    /// 读到的位置往后还有多少可以放，直到结尾都有时为最大值
    pub fn ahead(&self, seat: &Seat) -> u64 {
        let at = seat.pos.load(Relaxed);
        let end = self.lock().end_of(at);
        if end >= self.len { u64::MAX } else { end - at }
    }
    /// 等到后面至少有这么多。没等到就返回 false
    pub fn wait(&self, seat: &Seat, need: u64) -> bool {
        let at = seat.pos.load(Relaxed);
        let mut s = self.lock();
        loop {
            let end = s.end_of(at);
            if end >= self.len || end - at >= need {
                return true;
            }
            if s.bad || seat.left() {
                return false;
            }
            s.want = Some(end);
            s = self.grew.wait_timeout(s, Duration::from_millis(100)).unwrap_or_else(|e| e.into_inner()).0
        }
    }
    /// 等整首下完
    pub async fn finish(&self) -> Res<PathBuf> {
        loop {
            {
                let s = self.lock();
                if s.done {
                    return Ok(s.file.clone());
                }
                if s.bad {
                    return Err(Error::Unknown(tr("下载失败").into()));
                }
            }
            tokio::time::sleep(Duration::from_millis(30)).await
        }
    }

    /// 接下来从哪里下，全都有了为 None。`at` 是现在下到的位置，`flowing` 为连接还在
    fn next(&self, at: u64, flowing: bool, jumps: bool) -> Option<u64> {
        let s = self.lock();
        let first = s.end_of(0);
        if first >= self.len {
            return None;
        }
        let going = flowing && at < self.len;
        if !jumps {
            return Some(if going { at } else { 0 });
        }
        let going = going && s.end_of(at) == at;
        if let Some(w) = s.want.filter(|w| *w < self.len) {
            return Some(if going && w >= at && w - at <= NEAR { at } else { w });
        }
        if going {
            return Some(at);
        }
        let near = s.end_of(self.near.load(Relaxed));
        Some(if near < self.len { near } else { first })
    }
    fn fail(&self) {
        self.lock().bad = true;
        self.grew.notify_all()
    }
    /// 下完了，放进缓存。改名不成也照样能放，只是下次还得再下
    fn seal(&self, to: &Path) {
        let mut s = self.lock();
        if fs::rename(&s.file, to).is_ok() {
            s.file = to.to_owned()
        }
        s.done = true;
        self.grew.notify_all()
    }
}
impl Drop for Track {
    fn drop(&mut self) {
        let s = self.s.get_mut().unwrap_or_else(|e| e.into_inner());
        if s.file.extension().is_some_and(|e| e == "part") {
            let _ = fs::remove_file(&s.file);
        }
    }
}

enum Bad {
    /// 地址不能用了，再试也没用
    Gone,
    Again,
}

async fn ask(url: &str, from: u64) -> Result<Response, Bad> {
    static HTTP: OnceLock<Client> = OnceLock::new();
    // 大文件慢慢下可能要好几分钟，只限制连不上和半天没有动静
    let http = HTTP.get_or_init(|| Client::builder().connect_timeout(Duration::from_secs(10)).build().expect("网络初始化失败"));
    let mut q = http.get(url);
    if from > 0 {
        q = q.header(header::RANGE, format!("bytes={from}-"))
    }
    let r = timeout(Duration::from_secs(15), q.send()).await.map_err(|_| Bad::Again)?.map_err(|_| Bad::Again)?;
    match r.status() {
        StatusCode::OK | StatusCode::PARTIAL_CONTENT => Ok(r),
        s if s.is_client_error() && s != StatusCode::TOO_MANY_REQUESTS && s != StatusCode::REQUEST_TIMEOUT => Err(Bad::Gone),
        _ => Err(Bad::Again),
    }
}

/// `Content-Range: bytes 起-止/总长` 里的起点和总长
fn span(r: &Response) -> Option<(u64, u64)> {
    let v = r.headers().get(header::CONTENT_RANGE)?.to_str().ok()?.strip_prefix("bytes ")?;
    let (range, total) = v.split_once('/')?;
    Some((range.split_once('-')?.0.trim().parse().ok()?, total.trim().parse().ok()?))
}

async fn pull(w: Weak<Track>, url: String, first: Response, mut file: File, to: PathBuf) {
    let mut body = Some(first);
    let (mut at, mut jumps, mut tries) = (0u64, true, 0u32);
    // 上次有动静，和上次真的多下到一点
    let (mut seen, mut fed) = (Instant::now(), Instant::now());
    loop {
        // 只在用到时拿一下，免得自己把它一直留着
        let Some(t) = w.upgrade() else { return };
        let Some(next) = t.next(at, body.is_some(), jumps) else { return t.seal(&to) };
        if body.is_none() && fed.elapsed() > GIVE_UP {
            return t.fail();
        }
        let len = t.len;
        drop(t);
        if next != at || body.is_none() {
            body = None;
            if tries > 0 {
                tokio::time::sleep(Duration::from_millis(250 << tries.min(5))).await
            }
            tries += 1;
            seen = Instant::now();
            match ask(&url, next).await {
                Ok(r) if next == 0 && r.status() == StatusCode::OK && r.content_length() == Some(len) => (at, body) = (0, Some(r)),
                Ok(r) if r.status() == StatusCode::PARTIAL_CONTENT && span(&r) == Some((next, len)) => (at, body) = (next, Some(r)),
                // 不能从中间开始下，只好从头来
                Ok(r) if r.status() == StatusCode::OK && r.content_length() == Some(len) => (at, body, jumps) = (0, Some(r), false),
                Ok(_) | Err(Bad::Gone) => return w.upgrade().iter().for_each(|t| t.fail()),
                Err(Bad::Again) => {}
            }
            continue;
        }
        let Some(r) = &mut body else { continue };
        match timeout(Duration::from_millis(250), r.chunk()).await {
            Err(_) => if seen.elapsed() > STALL {
                body = None
            },
            Ok(Ok(Some(b))) => {
                let b = &b[..b.len().min((len - at) as usize)];
                let Some(t) = w.upgrade() else { return };
                if file.seek(SeekFrom::Start(at)).and_then(|_| file.write_all(b)).is_err() {
                    return t.fail();
                }
                let end = at + b.len() as u64;
                (at, seen) = (end, Instant::now());
                // 从头来过时重下的不算，免得一直断一直重来
                if t.lock().add(end - b.len() as u64, end) {
                    (tries, fed) = (0, seen);
                    t.grew.notify_all()
                }
            }
            Ok(Ok(None) | Err(_)) => body = None,
        }
    }
}

/// 给解码用的文件。读到还没下好的地方就等
pub struct Reader {
    t: Arc<Track>,
    file: File,
    seat: Arc<Seat>,
    at: u64,
}
impl Reader {
    pub fn new(t: Arc<Track>, seat: Arc<Seat>) -> io::Result<Self> {
        // 下完时会改名，拿着锁打开才不会扑空
        let file = File::open(&t.lock().file)?;
        Ok(Self { t, file, seat, at: 0 })
    }
    fn go(&mut self, at: u64) {
        self.at = at;
        self.seat.pos.store(at, Relaxed);
        self.t.near.store(at, Relaxed)
    }
}
impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.t.len || buf.is_empty() {
            return Ok(0);
        }
        if !self.t.wait(&self.seat, 1) {
            return Err(io::Error::other("这一段没有下到"));
        }
        let most = (self.t.lock().end_of(self.at) - self.at).min(buf.len() as u64) as usize;
        self.file.seek(SeekFrom::Start(self.at))?;
        let n = self.file.read(&mut buf[..most])?;
        self.go(self.at + n as u64);
        Ok(n)
    }
}
impl Seek for Reader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(d) => self.t.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.at.checked_add_signed(d),
        };
        self.go(at.ok_or(io::ErrorKind::InvalidInput)?);
        Ok(self.at)
    }
}

/// 上次没来得及删的半截文件。另一个账号可能正开着，只删放了一天以上的
pub(super) fn sweep(dir: &Path) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d > Duration::from_secs(86400));
        if old && e.path().extension().is_some_and(|x| x == "part") {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// 试验用：本机的慢速下载服务，单测和 mp-check 共用
#[cfg(any(test, feature = "shot"))]
pub mod trial {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::{TcpListener, TcpStream},
        sync::atomic::AtomicUsize,
    };

    /// 本机的下载服务。`speed` 为每秒字节数，`cut` 为每个连接最多给多少就断开
    pub struct Site {
        pub url: String,
        /// 每次请求从哪里开始
        pub hits: Arc<Mutex<Vec<u64>>>,
        pub open: Arc<AtomicUsize>,
        /// 断开，地址也不再能用
        pub dead: Arc<AtomicBool>,
    }
    pub fn site(data: Vec<u8>, speed: usize, cut: usize, ranges: bool) -> Site {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/song", l.local_addr().unwrap());
        let (hits, open) = (Arc::new(Mutex::new(vec![])), Arc::new(AtomicUsize::new(0)));
        let dead = Arc::new(AtomicBool::new(false));
        let (h, o, d, data) = (hits.clone(), open.clone(), dead.clone(), Arc::new(data));
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let (h, o, d, data) = (h.clone(), o.clone(), d.clone(), data.clone());
                std::thread::spawn(move || {
                    o.fetch_add(1, Relaxed);
                    let _ = serve(c, &data, (&h, &d), speed, cut, ranges);
                    o.fetch_sub(1, Relaxed)
                });
            }
        });
        Site { url, hits, open, dead }
    }
    fn serve(mut c: TcpStream, data: &[u8], (hits, dead): (&Mutex<Vec<u64>>, &AtomicBool), speed: usize, cut: usize, ranges: bool) -> io::Result<()> {
        let mut from = 0;
        for line in BufReader::new(c.try_clone()?).lines() {
            let line = line?.to_lowercase();
            if line.is_empty() {
                break;
            }
            if let Some(n) = line.strip_prefix("range: bytes=").filter(|_| ranges) {
                from = n.trim_end_matches('-').parse().unwrap()
            }
        }
        hits.lock().unwrap().push(from as u64);
        if dead.load(Relaxed) {
            return c.write_all(b"HTTP/1.1 403 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        let (all, rest) = (data.len(), &data[from..]);
        let code = if from > 0 { format!("206 Partial Content\r\nContent-Range: bytes {from}-{}/{all}", all - 1) } else { "200 OK".into() };
        c.write_all(format!("HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", rest.len()).as_bytes())?;
        for b in rest[..rest.len().min(cut)].chunks((speed / 50).max(1)) {
            if dead.load(Relaxed) {
                break;
            }
            c.write_all(b)?;
            std::thread::sleep(Duration::from_millis(20))
        }
        Ok(())
    }
    pub fn open(s: &Site, to: &Path) -> Arc<Track> {
        runtime().block_on(Track::open(s.url.clone(), to.to_owned())).unwrap().unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::{trial::*, *};
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };

    fn bytes(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 31 + i / 251) as u8).collect()
    }
    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("music-party-flow-{name}-{:08x}", rand::random::<u32>()));
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn read(r: &mut Reader, at: u64, n: usize) -> Vec<u8> {
        let mut b = vec![0; n];
        r.seek(SeekFrom::Start(at)).unwrap();
        r.read_exact(&mut b).unwrap();
        b
    }

    #[test]
    fn pieces_join_up() {
        let mut s = State { file: PathBuf::new(), have: vec![], want: Some(25), done: false, bad: false };
        for (a, b) in [(10, 20), (30, 40), (0, 5), (50, 60)] {
            assert!(s.add(a, b))
        }
        assert_eq!(s.have, [(0, 5), (10, 20), (30, 40), (50, 60)]);
        assert_eq!((s.end_of(12), s.end_of(20), s.want), (20, 20, Some(25)));
        assert!(s.add(18, 32) && !s.add(12, 35));
        assert_eq!((s.have.clone(), s.want), (vec![(0, 5), (10, 40), (50, 60)], None));
        s.add(5, 10);
        s.add(40, 50);
        assert_eq!(s.have, [(0, 60)]);
    }

    /// 开头马上能读，后面的位置跳过去下，最后补齐进缓存
    #[test]
    fn reads_before_it_is_complete() {
        let (d, data) = (dir("jump"), bytes(3_000_000));
        let s = site(data.clone(), 1_500_000, usize::MAX, true);
        let t = open(&s, &d.join("a"));
        let from = Instant::now();
        let mut r = Reader::new(t.clone(), Arc::default()).unwrap();
        assert!(read(&mut r, 0, 50_000) == data[..50_000]);
        assert!(read(&mut r, 2_500_000, 50_000) == data[2_500_000..2_550_000]);
        assert!(from.elapsed() < Duration::from_millis(1200) && !t.done(), "跳过去读用了 {:?}", from.elapsed());
        assert!(s.hits.lock().unwrap().contains(&2_500_000));
        assert_eq!(runtime().block_on(t.finish()).unwrap(), d.join("a"));
        assert!(fs::read(d.join("a")).unwrap() == data, "补齐后内容不对");
        // 改名后，原来打开的和新打开的都能接着读
        assert!(read(&mut r, 1_000_000, 9000) == data[1_000_000..1_009_000]);
        assert!(read(&mut Reader::new(t.clone(), Arc::default()).unwrap(), 7, 9) == data[7..16]);
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
        let _ = fs::remove_dir_all(d);
    }

    /// 中途断开从断的地方接着下；不支持从中间下的服务器也能下完
    #[test]
    fn picks_up_after_a_drop() {
        for ranges in [true, false] {
            let (d, data) = (dir("drop"), bytes(900_000));
            let s = site(data.clone(), 20_000_000, if ranges { 400_000 } else { usize::MAX }, ranges);
            let t = open(&s, &d.join("a"));
            let mut r = Reader::new(t.clone(), Arc::default()).unwrap();
            assert!(read(&mut r, 800_000, 1000) == data[800_000..801_000]);
            runtime().block_on(t.finish()).unwrap();
            assert!(fs::read(d.join("a")).unwrap() == data);
            drop((r, t));
            let _ = fs::remove_dir_all(d);
        }
    }

    /// 没有人用了就断开，半截文件也删掉；正等着的读取马上返回
    #[test]
    fn stops_when_nobody_needs_it() {
        let d = dir("stop");
        let s = site(bytes(2_000_000), 200_000, usize::MAX, false);
        let (t, seat) = (open(&s, &d.join("a")), Arc::<Seat>::default());
        let mut r = Reader::new(t.clone(), seat.clone()).unwrap();
        let far = std::thread::spawn(move || {
            r.seek(SeekFrom::Start(1_900_000)).unwrap();
            let from = Instant::now();
            (r.read(&mut [0; 9]).is_err(), from.elapsed())
        });
        std::thread::sleep(Duration::from_millis(300));
        seat.leave();
        let (gone, took) = far.join().unwrap();
        assert!(gone && took < Duration::from_millis(700), "{took:?}");
        drop(t);
        std::thread::sleep(Duration::from_millis(900));
        assert_eq!((fs::read_dir(&d).unwrap().count(), s.open.load(Relaxed)), (0, 0));
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn a_dead_address_gives_up_at_once() {
        let d = dir("gone");
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for (i, mut c) in l.incoming().flatten().enumerate() {
                let _ = BufReader::new(c.try_clone().unwrap()).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).count();
                let _ = if i == 0 { c.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\n12345") } else { c.write_all(b"HTTP/1.1 403 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n") };
            }
        });
        let t = runtime().block_on(Track::open(url, d.join("a"))).unwrap().unwrap();
        assert!(runtime().block_on(t.finish()).is_err() && t.bad());
        let mut r = Reader::new(t, Arc::default()).unwrap();
        assert!(read(&mut r, 0, 5) == b"12345" && r.read(&mut [0; 4]).is_err());
        drop(r);
        assert_eq!(fs::read_dir(&d).unwrap().count(), 0);
        let _ = fs::remove_dir_all(d);
    }
}
