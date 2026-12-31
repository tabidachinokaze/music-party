//! Windows 的托盘、媒体键和窗口操作。自己的线程、自己的隐藏窗口，界面主线程不参与，避免重入。
use crate::core::tongue::tr;
use super::{Act, Look, Note, TELL, inside, telling, toast::Toasts};
use crate::core::keys::{Chord, JOBS};
use std::{
    cell::RefCell,
    sync::{atomic::{AtomicU64, Ordering::Relaxed}, mpsc::{Receiver, Sender, channel}},
    time::Duration,
};
use tokio::sync::mpsc::UnboundedSender;
use windows::{
    Foundation::{TimeSpan, TypedEventHandler, Uri},
    Media::*,
    Storage::Streams::RandomAccessStreamReference,
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, WinRT::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, PCWSTR, w},
};

enum Cmd {
    /// 样子，和放到哪里
    Look(Look, u64),
    At(u64),
    Note(Note),
    /// 收走这个人的通知，没写就是全部
    Unnote(Option<u64>),
    Keys(Vec<(usize, Chord)>),
    Hide,
    Close,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterHotKey(hwnd: HWND, id: i32, mods: u32, key: u32) -> i32;
    fn UnregisterHotKey(hwnd: HWND, id: i32) -> i32;
}
/// 换成这一组全局快捷键，空的就是都不要
fn set_keys(hwnd: HWND, keys: Vec<(usize, Chord)>) {
    const ONCE: u32 = 0x4000;
    let mut bad = 0u16;
    // 先都去掉，重复打开不会算成被占用，两个键对调也不会撞上
    for i in 0..JOBS.len() {
        unsafe {
            UnregisterHotKey(hwnd, i as i32);
        }
    }
    for (i, k) in keys {
        // 音量和进度可以按住连着调，其余按一次算一次
        let once = if matches!(JOBS[i].act, Act::Louder | Act::Softer | Act::Back | Act::Ahead) { 0 } else { ONCE };
        if k.vk().is_none_or(|vk| unsafe { RegisterHotKey(hwnd, i as i32, k.mods() | once, vk) == 0 }) {
            bad |= 1 << i
        }
    }
    with(|s| s.to.send(Act::Keys(bad)).ok());
}

/// 能不能注册全局快捷键
pub const HOTKEYS: bool = true;

const CLICK: u32 = WM_APP + 1;
const SHOW: u32 = WM_APP + 2;
const WAKE: u32 = WM_APP + 3;
const AGAIN: usize = 1;

pub struct Desk {
    tx: Sender<Cmd>,
    hwnd: isize,
}
impl Desk {
    /// main：主窗口句柄。建不成托盘时返回 None，关窗就照常退出。
    pub fn start(main: isize, to: UnboundedSender<Act>) -> Option<Self> {
        let (tx, rx) = channel();
        let (up, ready) = channel();
        std::thread::Builder::new().name("desk".into()).spawn(move || run(main, to, rx, up)).ok()?;
        let hwnd = ready.recv_timeout(Duration::from_secs(3)).ok()?;
        Some(Self { tx, hwnd })
    }
    fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
        unsafe {
            let _ = PostMessageW(Some(HWND(self.hwnd as _)), WAKE, WPARAM(0), LPARAM(0));
        }
    }
    /// 有没有托盘可以收进去
    pub fn tray(&self) -> bool {
        true
    }
    pub fn look(&self, l: Look, at: u64) {
        self.send(Cmd::Look(l, at))
    }
    /// 放到哪里了，毫秒
    pub fn at(&self, at: u64) {
        self.send(Cmd::At(at))
    }
    pub fn tell(&self, s: &str) {
        self.note(telling(s))
    }
    pub fn note(&self, n: Note) {
        self.send(Cmd::Note(n))
    }
    /// 收走这个人的通知，没写就是全部
    pub fn unnote(&self, key: Option<u64>) {
        self.send(Cmd::Unnote(key))
    }
    /// 换一组全局快捷键，空的就是关掉；结果由 `Act::Keys` 送回
    pub fn keys(&self, keys: Vec<(usize, Chord)>) {
        self.send(Cmd::Keys(keys))
    }
    pub fn hide_main(&self) {
        self.send(Cmd::Hide)
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        self.send(Cmd::Close)
    }
}

/// 指定账号启动的窗口各算各的
fn class() -> HSTRING {
    HSTRING::from(format!("music-party-tray{}", std::env::var("MP_ACCOUNT").map(|a| format!("-{a}")).unwrap_or_default()))
}

/// 藏起主窗口
pub fn put_away(hwnd: isize) {
    unsafe {
        let _ = ShowWindowAsync(HWND(hwnd as _), SW_HIDE);
    }
}
/// 把主窗口叫到前面，藏着或最小化都行
pub fn bring_back(hwnd: isize) {
    let h = HWND(hwnd as _);
    unsafe {
        let _ = ShowWindowAsync(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(h);
    }
}

/// 小窗去掉系统边框，放到指定的地方。不抢焦点。单位是屏幕像素
pub fn bare(hwnd: isize, (x, y, w, h): (i32, i32, i32, i32)) {
    let win = HWND(hwnd as _);
    unsafe {
        let style = GetWindowLongPtrW(win, GWL_STYLE) as u32;
        SetWindowLongPtrW(win, GWL_STYLE, ((style & !(WS_CAPTION.0 | WS_THICKFRAME.0)) | WS_POPUP.0) as i32 as isize);
        let _ = SetWindowPos(win, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

/// 桌面歌词锁上以后，鼠标直接点到它下面的东西
pub fn ghost(hwnd: isize, on: bool) {
    let win = HWND(hwnd as _);
    unsafe {
        let (old, bits) = (GetWindowLongPtrW(win, GWL_EXSTYLE), (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0) as isize);
        SetWindowLongPtrW(win, GWL_EXSTYLE, if on { old | bits } else { old & !bits });
    }
}

/// 锁着的歌词上，鼠标停在解锁按钮上时才接得住点击，移开又点到下面
pub fn pass(hwnd: isize, on: bool) {
    let win = HWND(hwnd as _);
    unsafe {
        let old = GetWindowLongPtrW(win, GWL_EXSTYLE);
        let bit = WS_EX_TRANSPARENT.0 as isize;
        SetWindowLongPtrW(win, GWL_EXSTYLE, if on { old | bit } else { old & !bit });
    }
}

/// 鼠标在窗口里的位置，按宽和高的比例。`through` 是不管上面有没有盖着别的窗口。
/// 能拖动的空白在系统看来不算窗口里面，从按钮移过去会先收到一次“离开”，照着画就会闪，所以直接看位置
pub fn pointer(hwnd: isize, through: bool) -> Option<(f32, f32)> {
    let win = HWND(hwnd as _);
    let (mut at, mut r) = (POINT::default(), RECT::default());
    unsafe {
        GetCursorPos(&mut at).ok()?;
        GetWindowRect(win, &mut r).ok()?;
        if !through && GetAncestor(WindowFromPoint(at), GA_ROOT) != win { return None }
    }
    inside((at.x, at.y), (r.left, r.top, r.right, r.bottom))
}

/// 两个程序之间递一段文字。系统规定的样子
#[repr(C)]
struct Parcel {
    mark: usize,
    size: u32,
    data: *const u8,
}
const INVITE: usize = 0x4d50_4c4b;

pub fn running() -> bool {
    unsafe { FindWindowW(&class(), PCWSTR::null()).is_ok() }
}
/// 已经开着一个时，把它叫到前面，有邀请就一起交给它
pub fn wake_running(asked: Option<&str>) -> bool {
    unsafe {
        let Ok(h) = FindWindowW(&class(), PCWSTR::null()) else { return false };
        let _ = AllowSetForegroundWindow(u32::MAX);
        if let Some(url) = asked {
            let p = Parcel { mark: INVITE, size: url.len() as u32, data: url.as_ptr() };
            SendMessageTimeoutW(h, WM_COPYDATA, WPARAM(0), LPARAM(&p as *const _ as isize), SMTO_ABORTIFHUNG, 3000, None);
        }
        PostMessageW(Some(h), SHOW, WPARAM(0), LPARAM(0)).is_ok()
    }
}

struct State {
    main: HWND,
    to: UnboundedSender<Act>,
    rx: Receiver<Cmd>,
    look: Look,
    icon: HICON,
    media: Option<SystemMediaTransportControls>,
    restarted: u32,
    toasts: Option<Toasts>,
    /// 气泡提示是谁的
    bubble: u64,
}
thread_local!(static STATE: RefCell<Option<State>> = const { RefCell::new(None) });

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

fn run(main: isize, to: UnboundedSender<Act>, rx: Receiver<Cmd>, up: Sender<isize>) {
    unsafe {
        let _ = RoInitialize(RO_INIT_SINGLETHREADED);
        let Ok(me) = GetModuleHandleW(None) else { return };
        let name = class();
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me.into(), lpszClassName: PCWSTR(name.as_ptr()), ..Default::default() };
        RegisterClassW(&wc);
        let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), &name, w!("一起听"), WS_OVERLAPPED, 0, 0, 0, 0, None, None, Some(me.into()), None) else { return };
        let Some(icon) = tray_icon(me.into()) else { return };
        let restarted = RegisterWindowMessageW(w!("TaskbarCreated"));
        let media = media(hwnd, to.clone()).ok();
        STATE.with(|s| *s.borrow_mut() = Some(State { main: HWND(main as _), to, rx, look: Look::default(), icon, media, restarted, toasts: None, bubble: TELL }));
        // 刚登录系统时任务栏可能还没好，过一会儿再放
        if put_icon(hwnd, NIM_ADD, None) {
        } else if crate::core::startup::in_tray() {
            SetTimer(Some(hwnd), AGAIN, 2000, None);
        } else {
            let _ = DestroyWindow(hwnd);
            return;
        }
        let _ = up.send(hwnd.0 as isize);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

/// 现在能拖的是哪首歌，0 是不能拖。拖动的消息从别的线程来
static SEEK: AtomicU64 = AtomicU64::new(0);

fn media(hwnd: HWND, to: UnboundedSender<Act>) -> windows::core::Result<SystemMediaTransportControls> {
    let make: ISystemMediaTransportControlsInterop = windows::core::factory::<SystemMediaTransportControls, _>()?;
    let c: SystemMediaTransportControls = unsafe { make.GetForWindow(hwnd)? };
    c.SetIsPlayEnabled(true)?;
    c.SetIsPauseEnabled(true)?;
    let on = to.clone();
    c.PlaybackPositionChangeRequested(&TypedEventHandler::<SystemMediaTransportControls, PlaybackPositionChangeRequestedEventArgs>::new(move |_, a| {
        let id = SEEK.load(Relaxed);
        if let (Some(a), true) = (a.as_ref(), id > 0) {
            let at = a.RequestedPlaybackPosition()?.Duration.max(0) as u64 / 10_000;
            let _ = on.send(Act::Seek { id, at });
        }
        Ok(())
    }))?;
    c.ButtonPressed(&TypedEventHandler::<SystemMediaTransportControls, SystemMediaTransportControlsButtonPressedEventArgs>::new(move |_, a| {
        if let Some(a) = a.as_ref() {
            let act = match a.Button()? {
                SystemMediaTransportControlsButton::Play => Act::Play,
                SystemMediaTransportControlsButton::Pause => Act::Pause,
                SystemMediaTransportControlsButton::Next => Act::Next,
                SystemMediaTransportControlsButton::Previous => Act::Prev,
                _ => return Ok(()),
            };
            let _ = to.send(act);
        }
        Ok(())
    }))?;
    Ok(c)
}

fn show_media(c: &SystemMediaTransportControls, l: &Look, fresh: bool) -> windows::core::Result<()> {
    if l.title.is_empty() {
        c.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
        return c.SetIsEnabled(false);
    }
    c.SetIsEnabled(true)?;
    // 房间里换歌要大家同意，不让媒体键误触
    c.SetIsNextEnabled(!l.in_room && !l.aside)?;
    c.SetIsPreviousEnabled(!l.in_room && !l.aside)?;
    if fresh {
        let d = c.DisplayUpdater()?;
        d.ClearAll()?;
        d.SetType(MediaPlaybackType::Music)?;
        let m = d.MusicProperties()?;
        m.SetTitle(&HSTRING::from(&l.title))?;
        m.SetArtist(&HSTRING::from(&l.artist))?;
        m.SetAlbumTitle(&HSTRING::from(&l.album))?;
        // 系统没有放编号的地方，歌词程序约定从流派里找
        if l.id > 0 { m.Genres()?.Append(&HSTRING::from(format!("NCM-{}", l.id)))? }
        if !l.cover.is_empty() {
            if let Ok(u) = Uri::CreateUri(&HSTRING::from(&l.cover)) {
                d.SetThumbnail(&RandomAccessStreamReference::CreateFromUri(&u)?)?
            }
        }
        d.Update()?;
    }
    c.SetPlaybackStatus(if l.playing { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused })
}

/// 报进度，和能拖到的范围；不能拖时范围就是现在这一点
fn show_at(c: &SystemMediaTransportControls, l: &Look, at: u64) -> windows::core::Result<()> {
    if l.title.is_empty() { return Ok(()) }
    let t = SystemMediaTransportControlsTimelineProperties::new()?;
    let span = |ms: u64| TimeSpan { Duration: ms as i64 * 10_000 };
    let at = if l.ms > 0 { at.min(l.ms) } else { at };
    t.SetStartTime(span(0))?;
    t.SetEndTime(span(l.ms.max(at)))?;
    t.SetPosition(span(at))?;
    let (from, to) = if l.can_seek() { (0, l.ms) } else { (at, at) };
    t.SetMinSeekTime(span(from))?;
    t.SetMaxSeekTime(span(to))?;
    c.UpdateTimelineProperties(&t)
}

fn put(to: &mut [u16], s: &str) {
    let mut n = 0;
    for ch in s.chars() {
        let mut b = [0; 2];
        let e = ch.encode_utf16(&mut b);
        if n + e.len() >= to.len() {
            break;
        }
        to[n..n + e.len()].copy_from_slice(e);
        n += e.len()
    }
}

fn put_icon(hwnd: HWND, how: NOTIFY_ICON_MESSAGE, tell: Option<(&str, &str)>) -> bool {
    let Some((icon, tip)) = with(|s| (s.icon, if s.look.title.is_empty() { tr("一起听").to_string() } else { format!("{}\n{}", s.look.title, s.look.artist) })) else { return false };
    let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP, uCallbackMessage: CLICK, hIcon: icon, ..Default::default() };
    put(&mut d.szTip, &tip);
    if let Some((who, t)) = tell {
        d.uFlags |= NIF_INFO;
        put(&mut d.szInfoTitle, who);
        put(&mut d.szInfo, t)
    }
    unsafe { Shell_NotifyIconW(how, &d).as_bool() }
}

/// 系统通知用不了时，退回托盘的气泡提示
fn show_note(hwnd: HWND, n: Note) {
    let done = with(|s| {
        if s.toasts.is_none() { s.toasts = Toasts::new().ok() }
        let (main, to) = (s.main.0 as isize, s.to.clone());
        s.toasts.as_mut().is_some_and(|t| t.show(n.clone(), main, to).is_ok())
    });
    if done == Some(false) {
        with(|s| s.bubble = n.key);
        put_icon(hwnd, NIM_MODIFY, Some((&n.title, &n.text)));
    }
}

fn show_main() {
    let main = with(|s| {
        let _ = s.to.send(Act::Home);
        s.main
    });
    if let Some(h) = main {
        bring_back(h.0 as isize)
    }
}

const ITEMS: [(usize, Act); 8] = [(7, Act::Words), (8, Act::Lock), (6, Act::Mini), (1, Act::Toggle), (2, Act::Prev), (3, Act::Next), (4, Act::Skip), (5, Act::Quit)];
const OPEN: usize = 9;

fn menu(hwnd: HWND) {
    let Some(l) = with(|s| s.look.clone()) else { return };
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let add = |id: usize, s: &str| {
            let _ = AppendMenuW(m, MF_STRING, id, &HSTRING::from(s));
        };
        let line = || {
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        };
        if !l.title.is_empty() {
            let name: String = l.title.chars().take(24).collect();
            let _ = AppendMenuW(m, MF_STRING | MF_GRAYED, 0, &HSTRING::from(name.replace('&', "&&")));
            add(1, match (l.playing, l.in_room) {
                _ if l.aside => tr("停止，回到房间的歌"),
                (true, true) => tr("暂停我的声音"),
                (false, true) => tr("听房间的声音"),
                (true, false) => tr("暂停"),
                (false, false) => tr("播放"),
            });
            if l.in_room {
                add(4, tr("请求切歌"))
            } else if !l.aside {
                add(2, tr("上一首"));
                add(3, tr("下一首"))
            }
            line()
        }
        let tick = |on: bool, id: usize, s: &str| {
            let _ = AppendMenuW(m, MF_STRING | if on { MF_CHECKED } else { MF_UNCHECKED }, id, &HSTRING::from(s));
        };
        tick(l.mini, 6, tr("小窗模式"));
        tick(l.words, 7, tr("桌面歌词"));
        // 锁上以后鼠标点不到歌词，要从这里解锁
        if l.words { tick(l.lock, 8, tr("锁定歌词，不挡鼠标")) }
        add(OPEN, tr("打开窗口"));
        add(5, tr("退出"));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // 不先置前，点别处时菜单不会消失
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(m, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, at.x, at.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
    }
}

fn drain(hwnd: HWND) {
    while let Some(Some(c)) = with(|s| s.rx.try_recv().ok()) {
        match c {
            Cmd::Look(l, at) => {
                with(|s| {
                    let fresh = !s.look.same_song(&l);
                    SEEK.store(if l.can_seek() { l.id } else { 0 }, Relaxed);
                    if let Some(m) = &s.media {
                        let _ = show_media(m, &l, fresh);
                        let _ = show_at(m, &l, at);
                    }
                    s.look = l
                });
                put_icon(hwnd, NIM_MODIFY, None);
            }
            Cmd::At(at) => {
                with(|s| s.media.as_ref().map(|m| show_at(m, &s.look, at)));
            }
            Cmd::Note(n) => show_note(hwnd, n),
            Cmd::Unnote(k) => {
                with(|s| match (&mut s.toasts, k) {
                    (Some(t), Some(k)) => t.drop_one(k),
                    (Some(t), None) => t.drop_all(),
                    _ => {}
                });
            }
            Cmd::Keys(k) => set_keys(hwnd, k),
            Cmd::Hide => {
                if let Some(h) = with(|s| s.main) {
                    unsafe {
                        let _ = ShowWindowAsync(h, SW_HIDE);
                    }
                }
            }
            Cmd::Close => unsafe {
                let _ = DestroyWindow(hwnd);
                return;
            },
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        CLICK => match lp.0 as u32 {
            WM_LBUTTONUP => show_main(),
            WM_RBUTTONUP => menu(hwnd),
            NIN_BALLOONUSERCLICK => {
                show_main();
                with(|s| (s.bubble != TELL).then(|| s.to.send(Act::Open(s.bubble))));
            }
            _ => {}
        },
        SHOW => show_main(),
        // 谁都能递，所以只当成一段文字，认得出邀请才用
        WM_COPYDATA => {
            let p = unsafe { (lp.0 as *const Parcel).as_ref() }.filter(|p| p.mark == INVITE && !p.data.is_null() && p.size as usize <= crate::core::outside::LONGEST);
            let Some(p) = p else { return LRESULT(0) };
            let url = String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(p.data, p.size as usize) }).to_string();
            crate::core::outside::leave(url);
            with(|s| s.to.send(Act::Asked).ok());
            return LRESULT(1);
        }
        WAKE => drain(hwnd),
        WM_TIMER if wp.0 == AGAIN => {
            if put_icon(hwnd, NIM_ADD, None) || put_icon(hwnd, NIM_MODIFY, None) {
                unsafe {
                    let _ = KillTimer(Some(hwnd), AGAIN);
                }
            }
        }
        WM_HOTKEY => {
            if let Some(k) = JOBS.get(wp.0) {
                with(|s| s.to.send(k.act).ok());
            }
        }
        WM_COMMAND => {
            let id = wp.0 & 0xffff;
            if id == OPEN {
                show_main()
            } else if let Some((_, a)) = ITEMS.iter().find(|(i, _)| *i == id) {
                with(|s| s.to.send(*a).ok());
            }
        }
        WM_DESTROY => unsafe {
            with(|s| s.toasts.as_mut().map(Toasts::drop_all));
            let d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() };
            let _ = Shell_NotifyIconW(NIM_DELETE, &d);
            PostQuitMessage(0)
        },
        // 资源管理器重启后托盘会清空，重新放上去
        m if with(|s| s.restarted) == Some(m) => {
            put_icon(hwnd, NIM_ADD, None);
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

/// 程序图标，按托盘要的大小取
fn tray_icon(me: HINSTANCE) -> Option<HICON> {
    unsafe {
        let n = GetSystemMetrics(SM_CXSMICON);
        LoadImageW(Some(me), PCWSTR(1 as _), IMAGE_ICON, n, n, LR_SHARED).ok().map(|h| HICON(h.0))
    }
}
