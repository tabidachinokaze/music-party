//! Linux 的托盘（StatusNotifierItem）、媒体控制（MPRIS）、提醒，和对 X11 窗口的操作。
//! 只有一个实例靠一个本机套接字：能连上就是已经开着，顺便把邀请递过去。
use super::{Act, Look, Note, Reply, Spot, TELL, inside, plain, put_reply, telling};
use crate::core::keys::Chord;
use crate::core::tongue::tr;
use ksni::blocking::TrayMethods;
use ksni::menu::{CheckmarkItem, StandardItem};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;
use x11rb::connection::Connection;
use x11rb::properties::{WmSizeHints, WmSizeHintsSpecification};
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use zbus::blocking::Connection as Bus;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, Value};

pub(in crate::core) const ICON: &[u8] = include_bytes!("../../assets/icon.png");
/// 系统没有给普通程序的统一办法，媒体键走 MPRIS
pub const HOTKEYS: bool = false;

enum Cmd {
    /// 样子，和放到哪里
    Look(Look, u64),
    At(u64),
    Note(Note),
    /// 收走这个人的通知，没写就是全部
    Unnote(Option<u64>),
    Hide,
    Close,
}

pub struct Desk {
    tx: Sender<Cmd>,
    tray: bool,
}
impl Desk {
    /// main：主窗口。没有托盘可用时也会开，媒体控制和单实例照样能用
    pub fn start(main: isize, to: UnboundedSender<Act>) -> Option<Self> {
        let (tx, rx) = channel();
        let (up, ready) = channel();
        listen(main, to.clone());
        std::thread::Builder::new().name("desk".into()).spawn(move || run(main, to, rx, up)).ok()?;
        // 桌面没有响应时不能一直等，界面还没出来
        let tray = ready.recv_timeout(Duration::from_secs(2)).unwrap_or(false);
        Some(Self { tx, tray })
    }
    /// 有没有托盘可以收进去。藏不住窗口的（纯 Wayland）也不收
    pub fn tray(&self) -> bool {
        self.tray
    }
    pub fn look(&self, l: Look, at: u64) {
        let _ = self.tx.send(Cmd::Look(l, at));
    }
    /// 放到哪里了，毫秒
    pub fn at(&self, at: u64) {
        let _ = self.tx.send(Cmd::At(at));
    }
    pub fn tell(&self, s: &str) {
        self.note(telling(s))
    }
    pub fn note(&self, n: Note) {
        let _ = self.tx.send(Cmd::Note(n));
    }
    /// 收走这个人的通知，没写就是全部
    pub fn unnote(&self, key: Option<u64>) {
        let _ = self.tx.send(Cmd::Unnote(key));
    }
    pub fn keys(&self, _: Vec<(usize, Chord)>) {}
    pub fn hide_main(&self) {
        let _ = self.tx.send(Cmd::Hide);
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Close);
        let _ = std::fs::remove_file(socket());
    }
}

// —— 只开一个 ——

/// 指定账号启动的窗口各算各的
fn socket() -> PathBuf {
    let tail = std::env::var("MP_ACCOUNT").map(|a| format!("-{a}")).unwrap_or_default();
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(crate::core::account::data_dir).join(format!("music-party{tail}.sock"))
}
fn listen(main: isize, to: UnboundedSender<Act>) {
    let at = socket();
    if let Some(d) = at.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    // 上次没退干净留下的，连不上才算没人用
    if UnixStream::connect(&at).is_ok() { return }
    let _ = std::fs::remove_file(&at);
    let Ok(l) = UnixListener::bind(&at) else { return };
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut text = String::new();
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let most = crate::core::outside::LONGEST as u64;
            if s.take(most + 8).read_to_string(&mut text).is_err() { continue }
            match text.strip_prefix("open ") {
                Some(url) if url.len() as u64 <= most => {
                    crate::core::outside::leave(url.into());
                    show(main, &to);
                    let _ = to.send(Act::Asked);
                }
                _ if text == "show" => show(main, &to),
                // 只是来看看开没开着
                _ => {}
            }
        }
    });
}
pub fn running() -> bool {
    UnixStream::connect(socket()).is_ok()
}
/// 已经开着一个时，把它叫到前面，有邀请就一起交给它
pub fn wake_running(asked: Option<&str>) -> bool {
    let Ok(mut s) = UnixStream::connect(socket()) else { return false };
    s.write_all(asked.map_or("show".into(), |u| format!("open {u}")).as_bytes()).is_ok()
}
fn show(main: isize, to: &UnboundedSender<Act>) {
    let _ = to.send(Act::Home);
    bring_back(main)
}

// —— 托盘 ——

struct Tray {
    main: isize,
    to: UnboundedSender<Act>,
    look: Look,
    icon: Vec<ksni::Icon>,
}
fn pixels(side: u32) -> Vec<ksni::Icon> {
    let Ok(img) = image::load_from_memory(ICON) else { return vec![] };
    let img = img.resize_exact(side, side, image::imageops::FilterType::Lanczos3).to_rgba8();
    let data = img.pixels().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
    vec![ksni::Icon { width: side as i32, height: side as i32, data }]
}
impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "music-party".into()
    }
    fn title(&self) -> String {
        tr("一起听").into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icon.clone()
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        let (title, description) = if self.look.title.is_empty() { (tr("一起听").into(), String::new()) } else { (self.look.title.clone(), self.look.artist.clone()) };
        ksni::ToolTip { title, description, ..Default::default() }
    }
    fn activate(&mut self, _: i32, _: i32) {
        show(self.main, &self.to)
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let l = &self.look;
        let item = |label: &str, act: Act| StandardItem { label: label.replace('_', "__"), activate: Box::new(move |t: &mut Self| { _ = t.to.send(act) }), ..Default::default() }.into();
        let tick = |label: &str, checked: bool, act: Act| CheckmarkItem { label: label.into(), checked, activate: Box::new(move |t: &mut Self| { _ = t.to.send(act) }), ..Default::default() }.into();
        let mut m = vec![];
        if !l.title.is_empty() {
            m.push(StandardItem { label: l.title.chars().take(24).collect::<String>().replace('_', "__"), enabled: false, ..Default::default() }.into());
            m.push(item(
                match (l.playing, l.in_room) {
                    _ if l.aside => tr("停止，回到房间的歌"),
                    (true, true) => tr("暂停我的声音"),
                    (false, true) => tr("听房间的声音"),
                    (true, false) => tr("暂停"),
                    (false, false) => tr("播放"),
                },
                Act::Toggle,
            ));
            if l.in_room {
                m.push(item(tr("请求切歌"), Act::Skip))
            } else if !l.aside {
                m.push(item(tr("上一首"), Act::Prev));
                m.push(item(tr("下一首"), Act::Next))
            }
            m.push(ksni::MenuItem::Separator)
        }
        m.push(tick(tr("小窗模式"), l.mini, Act::Mini));
        m.push(tick(tr("桌面歌词"), l.words, Act::Words));
        if l.words { m.push(tick(tr("锁定歌词，不挡鼠标"), l.lock, Act::Lock)) }
        m.push(StandardItem { label: tr("打开窗口").into(), activate: Box::new(|t: &mut Self| show(t.main, &t.to)), ..Default::default() }.into());
        m.push(item(tr("退出"), Act::Quit));
        m
    }
}

// —— 媒体控制 ——

const AT: &str = "/org/mpris/MediaPlayer2";

struct App {
    main: isize,
    to: UnboundedSender<Act>,
}
#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl App {
    fn raise(&self) {
        show(self.main, &self.to)
    }
    fn quit(&self) {
        let _ = self.to.send(Act::Quit);
    }
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn identity(&self) -> &str {
        tr("一起听")
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        "music-party"
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec![]
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        vec![]
    }
}

struct Player {
    to: UnboundedSender<Act>,
    look: Look,
    spot: Spot,
    /// 换一首就加一，用来编曲目号
    n: u32,
}
impl Player {
    fn send(&self, a: Act) {
        let _ = self.to.send(a);
    }
    fn track(&self) -> String {
        format!("/org/musicparty/track/{}", self.n)
    }
    fn seek_to(&self, at: u64) {
        if self.look.can_seek() { self.send(Act::Seek { id: self.look.id, at }) }
    }
}
#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn next(&self) {
        self.send(Act::Next)
    }
    fn previous(&self) {
        self.send(Act::Prev)
    }
    fn pause(&self) {
        self.send(Act::Pause)
    }
    fn stop(&self) {
        self.send(Act::Pause)
    }
    fn play(&self) {
        self.send(Act::Play)
    }
    fn play_pause(&self) {
        self.send(Act::Toggle)
    }
    fn seek(&self, by: i64) {
        let at = self.position().saturating_add(by).max(0) as u64 / 1000;
        // 规范说拖过头等于下一首
        if at > self.look.ms && self.can_seek() && self.can_go_next() { self.send(Act::Next) } else { self.seek_to(at) }
    }
    /// 按规范，曲目不对或超出范围就不理
    fn set_position(&self, track: ObjectPath<'_>, at: i64) {
        if track.as_str() == self.track() && (0..=self.look.ms as i64 * 1000).contains(&at) { self.seek_to(at as u64 / 1000) }
    }
    fn open_uri(&self, _uri: String) {}

    #[zbus(property)]
    fn playback_status(&self) -> &str {
        match (self.look.title.is_empty(), self.look.playing) {
            (true, _) => "Stopped",
            (_, true) => "Playing",
            _ => "Paused",
        }
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, Value<'_>> {
        let mut m = HashMap::new();
        if self.look.title.is_empty() { return m }
        let track = ObjectPath::try_from(self.track()).unwrap();
        m.insert("mpris:trackid".into(), Value::from(track));
        m.insert("xesam:title".into(), Value::from(self.look.title.as_str()));
        m.insert("xesam:artist".into(), Value::from(vec![self.look.artist.as_str()]));
        if self.look.ms > 0 { m.insert("mpris:length".into(), Value::from(self.look.ms as i64 * 1000)); }
        if !self.look.album.is_empty() { m.insert("xesam:album".into(), Value::from(self.look.album.as_str())); }
        if self.look.id > 0 { m.insert("xesam:url".into(), Value::from(format!("https://music.163.com/song?id={}", self.look.id))); }
        // 规范没说格式，能读它的程序都按 LRC 读
        if !self.look.lrc.is_empty() { m.insert("xesam:asText".into(), Value::from(self.look.lrc.as_str())); }
        if !self.look.cover.is_empty() { m.insert("mpris:artUrl".into(), Value::from(self.look.cover.as_str())); }
        m
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        1.
    }
    /// 按规范它变了不发通知，跳了才发 `Seeked`
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        let at = self.spot.now(Instant::now());
        (if self.look.ms > 0 { at.min(self.look.ms) } else { at }) as i64 * 1000
    }
    #[zbus(signal)]
    async fn seeked(e: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;
    // 房间里换歌要大家同意，不让媒体键误触
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        !self.look.in_room && !self.look.aside
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        !self.look.in_room && !self.look.aside
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        !self.look.title.is_empty()
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        !self.look.title.is_empty()
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.look.can_seek()
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}
fn media(bus: &Bus, main: isize, to: &UnboundedSender<Act>) -> zbus::Result<()> {
    bus.object_server().at(AT, App { main, to: to.clone() })?;
    bus.object_server().at(AT, Player { to: to.clone(), look: Look::default(), spot: Spot::new(0, false), n: 0 })?;
    let name = "org.mpris.MediaPlayer2.music_party";
    // 开着两个时，后来的换个名字
    bus.request_name_with_flags(name, zbus::fdo::RequestNameFlags::DoNotQueue.into()).map(drop).or_else(|_| bus.request_name(format!("{name}.instance{}", std::process::id())))
}
fn show_media(bus: &Bus, l: &Look, at_ms: u64) -> zbus::Result<()> {
    let at = bus.object_server().interface::<_, Player>(AT)?;
    let mut p = at.get_mut();
    let (song, room, has) = (!p.look.same_song(l), p.look.in_room != l.in_room, p.look.title.is_empty() != l.title.is_empty());
    if song { p.n += 1 }
    // 歌词比歌来得晚，到了再说一次；曲目号不变
    let words = p.look.lrc != l.lrc;
    let seek = p.look.can_seek() != l.can_seek();
    let jumped = !song && p.spot.jumped(at_ms, Instant::now());
    p.look = l.clone();
    p.spot = Spot::new(at_ms, l.playing);
    let e = at.signal_emitter();
    zbus::block_on(async {
        if song || words { p.metadata_changed(e).await? }
        if jumped { Player::seeked(e, at_ms as i64 * 1000).await? }
        if room {
            p.can_go_next_changed(e).await?;
            p.can_go_previous_changed(e).await?
        }
        if seek { p.can_seek_changed(e).await? }
        if has {
            p.can_play_changed(e).await?;
            p.can_pause_changed(e).await?
        }
        p.playback_status_changed(e).await
    })
}

fn show_at(bus: &Bus, at_ms: u64) -> zbus::Result<()> {
    let at = bus.object_server().interface::<_, Player>(AT)?;
    let mut p = at.get_mut();
    let jumped = p.spot.jumped(at_ms, Instant::now());
    p.spot = Spot::new(at_ms, p.look.playing);
    if jumped { zbus::block_on(Player::seeked(at.signal_emitter(), at_ms as i64 * 1000))? }
    Ok(())
}

// —— 提醒 ——

const NOTE: (&str, &str) = ("org.freedesktop.Notifications", "/org/freedesktop/Notifications");
/// 正显示着的：通知编号、是谁的、发给哪个账号的
type Shown = Arc<Mutex<Vec<(u32, u64, u64)>>>;
/// 桌面支持时可以就地回复（KDE），否则给一个“回复”按钮，点了打开对话
fn notify(bus: &Bus, n: &Note, shown: &Shown, here: bool) -> zbus::Result<()> {
    let mut hints: HashMap<&str, Value> = HashMap::from([("desktop-entry", Value::from("music-party"))]);
    if let Some(p) = &n.face {
        hints.insert("image-path", Value::from(p.to_string_lossy().into_owned()));
    }
    let mut acts = vec!["default", tr("打开")];
    if n.reply {
        acts.extend([if here { "inline-reply" } else { "reply" }, tr("回复")]);
        hints.insert("category", Value::from("im.received"));
        if here {
            hints.insert("x-kde-reply-placeholder-text", Value::from(tr("回复")));
            hints.insert("x-kde-reply-submit-button-text", Value::from(tr("发送")));
        }
    }
    let mut l = shown.lock().unwrap();
    // 同一个人的新消息盖掉旧的
    let last = l.iter().find(|s| s.1 == n.key).map_or(0, |s| s.0);
    // 标题是纯文字，正文按标记语言读
    let r = bus.call_method(Some(NOTE.0), NOTE.1, Some(NOTE.0), "Notify", &(tr("一起听"), last, "music-party", &n.title, plain(&n.text), acts, hints, -1i32))?;
    let id: u32 = r.body().deserialize()?;
    l.retain(|s| s.1 != n.key);
    l.push((id, n.key, n.me));
    Ok(())
}
fn unnotify(bus: &Bus, key: Option<u64>, shown: &Shown) {
    let mut gone = vec![];
    shown.lock().unwrap().retain(|s| {
        let go = key.is_none_or(|k| k == s.1);
        if go { gone.push(s.0) }
        !go
    });
    for id in gone {
        let _ = bus.call_method(Some(NOTE.0), NOTE.1, Some(NOTE.0), "CloseNotification", &id);
    }
}
/// 点了通知就打开窗口，写了回复就交出去。这条线程一直等着，随程序一起结束
fn hear_clicks(bus: &Bus, main: isize, to: UnboundedSender<Act>, shown: Shown) {
    let bus = bus.clone();
    std::thread::spawn(move || {
        let Ok(p) = zbus::blocking::Proxy::new(&bus, NOTE.0, NOTE.1, NOTE.0) else { return };
        let Ok(all) = p.receive_all_signals() else { return };
        for m in all {
            let kind = m.header().member().map(|m| m.to_string()).unwrap_or_default();
            // 别的程序的通知也会听到，只认自己的
            let ours = |id: u32| shown.lock().unwrap().iter().find(|s| s.0 == id).map(|s| (s.1, s.2));
            match kind.as_str() {
                "ActionInvoked" => {
                    let Some((key, _)) = m.body().deserialize::<(u32, String)>().ok().and_then(|a| ours(a.0)) else { continue };
                    show(main, &to);
                    if key != TELL { let _ = to.send(Act::Open(key)); }
                }
                "NotificationReplied" => {
                    let Ok((id, text)) = m.body().deserialize::<(u32, String)>() else { continue };
                    if let Some((key, me)) = ours(id) { put_reply(Reply { me, to: key, text }, &to) }
                }
                _ => {}
            }
        }
    });
}

fn run(main: isize, to: UnboundedSender<Act>, rx: Receiver<Cmd>, up: Sender<bool>) {
    // 刚登录系统时面板可能还没好，等它出来；平时没有托盘就算了，免得窗口收进去找不回来
    let late = crate::core::startup::in_tray();
    let tray = (main != 0).then(|| Tray { main, to: to.clone(), look: Look::default(), icon: pixels(48) }).and_then(|t| t.assume_sni_available(late).spawn().ok());
    let _ = up.send(tray.is_some());
    let bus = Bus::session().ok();
    let shown = Shown::default();
    let mut here = None;
    if let Some(b) = &bus {
        let _ = media(b, main, &to);
        hear_clicks(b, main, to, shown.clone());
    }
    for c in rx {
        match c {
            Cmd::Look(l, at) => {
                if let Some(b) = &bus {
                    let _ = show_media(b, &l, at);
                }
                if let Some(t) = &tray {
                    t.update(|t| t.look = l);
                }
            }
            Cmd::At(at) => {
                if let Some(b) = &bus { let _ = show_at(b, at); }
            }
            Cmd::Note(n) => {
                if let Some(b) = &bus {
                    let can = || b.call_method(Some(NOTE.0), NOTE.1, Some(NOTE.0), "GetCapabilities", &()).ok()?.body().deserialize::<Vec<String>>().ok();
                    let here = *here.get_or_insert_with(|| can().is_some_and(|l| l.iter().any(|c| c == "inline-reply")));
                    let _ = notify(b, &n, &shown, here);
                }
            }
            Cmd::Unnote(k) => {
                if let Some(b) = &bus { unnotify(b, k, &shown) }
            }
            Cmd::Hide => put_away(main),
            Cmd::Close => break,
        }
    }
    // 程序退出后点了也没有人应
    if let Some(b) = &bus { unnotify(b, None, &shown) }
    if let Some(t) = tray {
        t.shutdown().wait()
    }
}

// —— X11 窗口 ——

struct X {
    c: RustConnection,
    root: Window,
    active: Atom,
    /// 藏起来以前在哪里，叫回来时放回原处
    was: Mutex<HashMap<Window, (i32, i32)>>,
}
fn x() -> Option<&'static X> {
    static ONE: OnceLock<Option<X>> = OnceLock::new();
    ONE.get_or_init(|| {
        let (c, n) = x11rb::connect(None).ok()?;
        let root = c.setup().roots[n].root;
        let active = c.intern_atom(false, b"_NET_ACTIVE_WINDOW").ok()?.reply().ok()?.atom;
        Some(X { c, root, active, was: Mutex::default() })
    })
    .as_ref()
}
/// 对一个窗口做点事，出错就当没做。0 是没有窗口（Wayland）
fn on(win: isize, f: impl FnOnce(&X, Window) -> Result<(), Box<dyn std::error::Error>>) {
    if let (Some(x), true) = (x(), win != 0) {
        let _ = f(x, win as Window);
        let _ = x.c.flush();
    }
}

/// 藏起主窗口
pub fn put_away(win: isize) {
    on(win, |x, w| {
        let at = x.c.translate_coordinates(w, x.root, 0, 0)?.reply()?;
        x.was.lock().unwrap().insert(w, (at.dst_x.into(), at.dst_y.into()));
        x.c.unmap_window(w)?;
        // 规矩是还要告诉窗口管理器一声，不然最小化着的藏不掉
        let e = UnmapNotifyEvent { response_type: UNMAP_NOTIFY_EVENT, sequence: 0, event: x.root, window: w, from_configure: false };
        x.c.send_event(false, x.root, EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT, e)?;
        Ok(())
    })
}
/// 把主窗口叫到前面，藏着或最小化都行
pub fn bring_back(win: isize) {
    on(win, |x, w| {
        x.c.map_window(w)?;
        if let Some((l, t)) = x.was.lock().unwrap().remove(&w) {
            x.c.configure_window(w, &ConfigureWindowAux::new().x(l).y(t))?;
        }
        // 2：用户自己要的，不当成抢焦点
        let e = ClientMessageEvent::new(32, w, x.active, [2, 0, 0, 0, 0]);
        x.c.send_event(false, x.root, EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT, e)?;
        Ok(())
    })
}
/// 窗口里面的左上角在屏幕上的哪里。界面库报的有时是相对边框的，不能用
pub fn spot(win: isize) -> Option<(i32, i32)> {
    let mut at = None;
    on(win, |x, w| {
        let p = x.c.translate_coordinates(w, x.root, 0, 0)?.reply()?;
        at = Some((p.dst_x.into(), p.dst_y.into()));
        Ok(())
    });
    at
}
/// 主窗口就要在这个地方，单位是屏幕像素。不说明的话，窗口管理器会自己找地方摆。
/// 按窗口里面算位置，窗口管理器给它加不加边框都一样。最大化要在窗口显示之前写明，已经显示了的再说一声
pub fn stay(win: isize, (l, t): (i32, i32), full: bool) {
    on(win, |x, w| {
        let mut h = WmSizeHints::get_normal_hints(&x.c, w)?.reply()?.unwrap_or_default();
        h.position = Some((WmSizeHintsSpecification::UserSpecified, l, t));
        h.win_gravity = Some(Gravity::STATIC);
        h.set_normal_hints(&x.c, w)?;
        // 最大化以前也要先摆好，还原时才回得来
        x.c.configure_window(w, &ConfigureWindowAux::new().x(l).y(t))?;
        if !full { return Ok(()) }
        let atom = |n: &[u8]| -> Result<Atom, Box<dyn std::error::Error>> { Ok(x.c.intern_atom(false, n)?.reply()?.atom) };
        let (state, tall, wide) = (atom(b"_NET_WM_STATE")?, atom(b"_NET_WM_STATE_MAXIMIZED_VERT")?, atom(b"_NET_WM_STATE_MAXIMIZED_HORZ")?);
        x.c.change_property32(PropMode::APPEND, w, state, AtomEnum::ATOM, &[tall, wide])?;
        // 1：加上；最后的 1：普通程序
        let e = ClientMessageEvent::new(32, w, state, [1, tall, wide, 1, 0]);
        x.c.send_event(false, x.root, EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT, e)?;
        Ok(())
    })
}
/// 小窗放到指定的地方，不抢焦点。单位是屏幕像素。这种窗口本来就没有边框
pub fn bare(win: isize, (l, t, w, h): (i32, i32, i32, i32)) {
    on(win, |x, id| {
        x.c.configure_window(id, &ConfigureWindowAux::new().x(l).y(t).width(w.max(1) as u32).height(h.max(1) as u32).stack_mode(StackMode::ABOVE))?;
        Ok(())
    })
}
/// 桌面歌词锁上以后，鼠标直接点到它下面的东西
pub fn ghost(win: isize, through: bool) {
    on(win, |x, w| {
        if through {
            x.c.shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, w, 0, 0, &[])?;
        } else {
            x.c.shape_mask(SO::SET, SK::INPUT, w, 0, 0, x11rb::NONE)?;
        }
        Ok(())
    })
}
/// 锁着的歌词上，鼠标停在解锁按钮上时才接得住点击，移开又点到下面
pub fn pass(win: isize, through: bool) {
    ghost(win, through)
}
/// 鼠标在窗口里的位置，按宽和高的比例。`through` 是不管上面有没有盖着别的窗口
pub fn pointer(win: isize, through: bool) -> Option<(f32, f32)> {
    let (x, w) = (x()?, (win != 0).then_some(win as Window)?);
    let (at, size) = (x.c.query_pointer(w).ok()?, x.c.get_geometry(w).ok()?);
    let (at, size) = (at.reply().ok()?, size.reply().ok()?);
    if !through && x.c.query_pointer(x.root).ok()?.reply().ok()?.child != w { return None }
    inside((at.win_x.into(), at.win_y.into()), (0, 0, size.width.into(), size.height.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icon_is_argb() {
        let i = pixels(16);
        assert_eq!((i.len(), i[0].width, i[0].data.len()), (1, 16, 1024));
        // 中间不透明，角上透明
        assert_eq!((i[0].data[0], i[0].data[(8 * 16 + 8) * 4]), (0, 255));
    }
}
