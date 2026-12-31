//! 应用状态与动作。界面渲染在同目录其他文件。
use crate::core::tongue::tr;
use crate::tf;
use crate::core::{
    account::{self, Account},
    desk::{self, Act, Desk, Look, Note, Reply, Spot},
    memo::{self, Prefs},
    notice::{self, Notice},
    live::{self, Live},
    api::{self, Api, Error, Op, QrState, Res},
    audio::Audio,
    flow::Track,
    lyric::{self, Line},
    matching::{Entry, Phase},
    model::*,
    room::{Invite, Pace, Peek, Pick, Room, Talk, Timeline, mentions},
    startup, crash,
};
use super::{
    browse::{Adding, Found, Seen},
    entry::{MatchCancellations, Submission},
    extra::{Making, Tidy},
    handy::Menu,
    notes::Notes,
    profile::{Kept, View, Who},
    singer::{Singer, Tail},
    look::Wall,
    talk::{Person, Stickers},
};
use gpui_kit::component::{
    input::{InputEvent, InputState, TextareaState},
    slider::{SliderEvent, SliderState},
};
use gpui_kit::{prelude::*, *};
use std::{
    cell::Cell,
    collections::{BTreeSet, HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Room,
    Home,
    Search,
    /// 自己的主页
    Library,
    /// 别人的主页
    User,
    List,
    /// 按分类找歌单
    Square,
    Player,
    Lyrics,
    Messages,
    Settings,
    Login,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Room,
    Solo,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Queue,
    Played,
    Chat,
    People,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Next,
    Comments,
    Similar,
}
/// 自己的队列和放到哪儿
struct Stash {
    queue: Vec<Song>,
    idx: usize,
    at: u64,
    ups: usize,
    follow: Vec<u64>,
    tail: Option<Tail>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dialog {
    Invite,
    ScanInvite,
    Leave,
    /// 漫游前先退出一起听
    LeaveToDrift,
    ChangeRoom,
    /// 在房间里点了别的房间的邀请
    Switch,
    Risk,
    Add,
    /// 把房间听过的歌存成歌单
    Keep,
    NewList,
    EditList,
    DropList,
    /// 从云盘删除一首
    DropCloud,
    Logout,
    Unlike,
    Unfollow,
    Unstar,
    Sleep,
    /// 选输出设备
    Output,
    /// 清空歌曲缓存
    Cache,
    /// 有新版本：更新内容、下载、安装
    Renew,
    /// 聊天里的大图
    Pic,
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Lobby {
    #[default]
    Create,
    Invite,
    Match,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Repeat {
    All,
    One,
    Shuffle,
}
#[derive(Default)]
pub struct Login {
    pub qr: Option<String>,
    pub note: String,
    pub seq: u64,
}

/// 点提醒后去哪里
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Go {
    Chat(u64),
    Room,
}

pub struct Shell {
    pub api: Api,
    pub acc: Option<Account>,
    pub accounts: Vec<(String, Account)>,
    pub avatar: String,
    pub page: Page,
    pub trail: Vec<Page>,
    pub daily: Vec<Song>,
    pub recs: Vec<Card>,
    pub tops: Vec<Card>,
    pub own: Vec<Card>,
    pub saved: Vec<Card>,
    /// 正在看的主页
    pub who: Who,
    pub me_info: Option<Profile>,
    pub love: Kept,
    /// 启动时的歌单已经有结果
    pub booted: bool,
    /// 等确认取消关注的人
    pub unfollow: Option<(u64, String)>,
    pub albums: Option<Vec<Card>>,
    /// 收藏的歌手
    pub stars: Option<Vec<Card>>,
    /// 等确认取消收藏的
    pub unstar: Option<(Kind, Card)>,
    pub likes: HashSet<u64>,
    pub hot: Vec<String>,
    pub recent: Vec<String>,
    pub found: Found,
    pub list: Option<Playlist>,
    pub list_busy: bool,
    /// 列表页打开的是什么
    pub open: (Kind, u64),
    pub list_scroll: ScrollHandle,
    pub search_scroll: ScrollHandle,
    pub home_scroll: ScrollHandle,
    pub aside_scroll: ScrollHandle,
    /// 歌曲列表开头在滚动内容里的位置
    pub list_top: Rc<Cell<f32>>,
    /// 正在往后取，直到找到正在放的歌
    pub finding: bool,
    /// 往后取失败过，等用户点了再试
    pub more_off: bool,
    /// 从歌单开始放时还没取到的歌，后台补进队列
    pub follow: Vec<u64>,
    /// 同上，来自歌手的歌曲列表
    pub tail: Option<Tail>,
    pub singer: Singer,
    /// 鼠标停在哪一处的第几位歌手上
    pub over: Option<(SharedString, usize)>,
    /// 等确认取消喜欢的歌
    pub unlike: Option<Song>,
    pub notes: Notes,
    pub hints: super::browse::Hints,
    pub note_in: Entity<InputState>,
    /// 正在单独看哪首歌的评论；播放页原来的先放在 `notes_kept`
    pub note_of: Option<Song>,
    pub notes_kept: Notes,
    /// 窄屏翻到了歌词那一面
    pub flipped: bool,
    pub flip_seq: u64,
    /// 我点过赞的推荐
    pub lit: HashSet<u64>,
    /// “接下来”显示几首
    pub aside_n: usize,
    pub(super) drift: super::drift::Drift,
    pub(super) sleep: super::sleep::Sleep,
    /// 选的是几分钟
    pub(super) sleep_min: u64,
    pub(super) sleep_whole: bool,
    pub(super) sound: super::sound::Sound,
    /// 全局快捷键开着；哪几个没注册上
    pub(super) keys: bool,
    pub(super) keys_bad: u16,
    pub(super) binds: crate::core::keys::Binds,
    /// 正在等新的组合键：第几件事、是不是全局的
    pub(super) catching: Option<(usize, bool)>,
    pub(super) square: super::square::Square,
    pub(super) cloud: super::locker::Cloud,
    pub(super) trace: super::steps::Trace,
    /// 最近一次画歌词的时刻；看不见歌词时不必跟着逐字刷新
    pub(super) words_at: std::cell::Cell<Option<Instant>>,
    pub(super) roll: std::cell::Cell<Option<super::motion::Roll>>,
    pub(super) swap: super::motion::Swap,
    pub vol_open: bool,
    /// 展开了专辑或歌单的简介
    pub about_open: bool,
    /// 返回时要接上的列表，与 trail 里的列表页一一对应
    pub seen: Vec<Seen>,
    pub adding: Option<Adding>,
    pub(super) keep: super::keep::Keep,
    pub add_at: u64,
    pub add_in: Entity<InputState>,
    pub(super) guests: super::guests::Guests,
    pub name_in: Entity<InputState>,
    pub about_in: Entity<TextareaState>,
    pub making: Making,
    /// 正在整理打开的歌单
    pub tidy: Option<Tidy>,
    /// 列表里正在放的那一行，用来滚过去
    pub anchor: Option<ScrollAnchor>,
    /// 刚清掉的队列和当时的位置
    pub wiped: Option<(Vec<Song>, usize)>,
    /// 正在放的后面，有几首是指定要先放的
    pub ups: usize,
    pub menu: Option<Menu>,
    /// 空格还没松开
    pub key_held: bool,
    pub heard: Vec<memo::Heard>,
    /// 已记进最近播放的那一次播放
    pub heard_for: u64,
    /// 正在翻看歌词：首句位置和最后一次滚动的时刻
    pub peek: Option<(f32, Instant)>,
    pub chats: Vec<Chat>,
    pub peer: Option<Chat>,
    pub history: Vec<Message>,
    pub room: Option<Room>,
    pub room_checked: bool,
    pub room_song: Option<Song>,
    pub talks: Vec<Talk>,
    pub past: super::past::Past,
    pub dms: super::dms::Dms,
    pub(super) online: super::online::Online,
    pub tab: Tab,
    pub side: Side,
    pub drawer: bool,
    pub seed: Option<Song>,
    /// 开房页搜到的歌；没搜时用今天的推荐
    pub seeds: Option<Vec<Song>>,
    pub seed_at: usize,
    pub seed_busy: bool,
    pub seed_in: Entity<InputState>,
    /// 表情面板开着；正在看图片表情
    pub smiling: bool,
    pub sticky: bool,
    pub stickers: Stickers,
    /// 待发的图片、录音、正在听的语音
    pub media: super::media::Kit,
    /// @ 候选选中第几个；按 Esc 收起后，改了内容才再出现
    pub at_pick: usize,
    pub at_off: bool,
    pub person: Option<Person>,
    pub notify: bool,
    /// 打开了上报听歌时长的账号
    pub(super) report: Vec<u64>,
    pub(super) report_bad: Option<String>,
    /// 最近报上去的歌名和秒数
    pub(super) report_ok: Option<(String, u64)>,
    pub(super) tally: super::tally::Tally,
    pub theme: u8,
    pub(super) renew: super::renew::Renew,
    pub(super) renew_auto: bool,
    /// 更新弹窗该出来了，等手头的弹窗关掉
    pub(super) renew_due: bool,
    pub(super) renew_skip: String,
    pub(super) renew_scroll: ScrollHandle,
    /// 正按着标题栏，还没移动
    pub(super) grab: bool,
    pub lang: String,
    pub zoom: u32,
    pub wall: Wall,
    pub wall_blur: u8,
    pub wall_veil: u8,
    /// 窗口在前台
    pub(super) active: bool,
    /// 在通知上写了、没能发出去的回复，打开那个人时放回输入框
    unsent: Vec<(u64, String)>,
    /// 私信通知；在不在线决定定时查询的快慢
    pub(super) notice: Option<Task<()>>,
    pub(super) notice_on: bool,
    news_at: Option<Instant>,
    /// 读过一次私信列表后，新增的未读才提醒
    pub(super) chats_known: bool,
    /// 已看过的聊天时间，之后的 @ 才提醒
    talked: Option<u64>,
    /// 开房时允许陌生人匹配进来；每次开房后恢复为不允许
    pub open_room: bool,
    pub lobby: Lobby,
    pub entry: Entry,
    pub(super) submission: Option<Submission>,
    pub(super) cancellations: MatchCancellations,
    pub entry_note: String,
    pub matched_with: Option<Song>,
    /// 换房弹窗里新选的匹配用的歌
    pub rematch: Option<Song>,
    pub link: Entity<InputState>,
    pub invite_in: Option<Result<(Invite, Peek), String>>,
    /// 想换过去的房间，以及那边的情况
    pub(super) switching: Option<(Invite, Option<Result<Peek, String>>)>,
    /// 看过有效邀请后，这段时间内查得勤一些
    join_until: Instant,
    pub picking: bool,
    pub pick_busy: bool,
    /// 还没轮到推进房间的歌
    pub(super) wait: crate::core::wait::Waiting,
    /// 试听时收起来的自己的队列
    stash: Option<Stash>,
    pub picks: Vec<Song>,
    pub pick: Entity<InputState>,
    /// 歌单里挑歌推送时选中的歌
    pub sel: Option<BTreeSet<u64>>,
    pub shown: usize,
    pub chat_scroll: ScrollHandle,
    pub dm_scroll: ScrollHandle,
    pub(super) epoch: u64,
    /// 下次查看房间的时间
    beat_at: Instant,
    /// 上次定时查询的时刻与服务器给的间隔
    beaten: Instant,
    every: Duration,
    /// 实时消息；离开房间就断开
    live: Option<Task<()>>,
    /// 推送说有变化，到点去查：时刻、是否整体刷新
    look: Option<(Instant, bool)>,
    looked: Instant,
    pace: Pace,
    pub mode: Mode,
    pub playing: bool,
    /// 已经同步过红心的那次播放
    hearted: u64,
    pub loading: bool,
    pub queue: Vec<Song>,
    pub idx: usize,
    pub repeat: Repeat,
    /// 随机播放的下一首由它决定，换歌时重掷；先定好才能预加载
    dice: u32,
    /// 已经提前取过的歌与音质，失败也不重取
    ahead: Option<(u64, &'static str)>,
    /// 提前取的那首，留着才会继续下
    pub(super) ahead_track: Option<Arc<Track>>,
    /// 正在放的那首，暂停时也留着，好把它下完
    pub(super) track: Option<(u64, Arc<Track>)>,
    /// 提前取好的房间下一首资料
    ahead_song: Option<Song>,
    /// 这条推荐快放完时已核对过待播
    checked_for: u64,
    pub lines: Vec<Line>,
    pub(super) lines_for: u64,
    pub similar: Vec<Song>,
    pub(super) extra_for: u64,
    pub translate: bool,
    pub romaji: bool,
    pub level: &'static str,
    /// 当前歌已交给播放线程；没有时从 resume_at 开始放
    pub(super) ready: bool,
    pub(super) resume_at: u64,
    /// 关窗后留在托盘继续放
    pub tray: bool,
    /// 点网页上的邀请会打开谁
    pub(super) links: crate::core::outside::Owner,
    pub(super) auto: startup::Auto,
    /// 开机时直接收在托盘，窗口还没露过面
    unseen: bool,
    pub(super) mini: super::mini::Held,
    pub(super) frame: super::frame::Held,
    pub(super) band: super::band::Held,
    /// 主窗口句柄
    home: isize,
    pub(super) desk: Option<Desk>,
    pub(super) shown_look: Look,
    /// 跟系统说过的进度
    told: Spot,
    /// 上次写入的偏好与队列特征，变了才写
    pub(super) prefs: Prefs,
    kept: u64,
    pub(super) audio: Audio,
    ended: u64,
    deaf: bool,
    pub(super) seq: u64,
    pub covers: HashMap<String, Option<PathBuf>>,
    pub busy: HashSet<String>,
    pub toast: Option<(String, u64)>,
    pub dialog: Option<Dialog>,
    /// 本次运行已经问过风险提示
    risk_asked: bool,
    /// 弹窗里勾了“不再提示”
    pub risk_tick: bool,
    /// 已记住“不再提示”
    pub risk_never: bool,
    /// 有歌因风险提示没放出来，同意后接着放
    risk_song: bool,
    pub login: Login,
    pub kw: Entity<InputState>,
    pub say: Entity<InputState>,
    pub dm: Entity<InputState>,
    pub vol: Entity<SliderState>,
    pub seek: Entity<SliderState>,
    pub seeking: bool,
    pub paper: HashMap<[u32; 3], Arc<RenderImage>>,
    _subs: Vec<Subscription>,
}

pub const LEVELS: [&str; 3] = ["standard", "exhigh", "lossless"];

/// 截图核对或自动检查时不出声、不写入
pub(super) fn quiet() -> bool {
    std::env::var_os("MP_SILENT").is_some()
}

/// 系统的窗口句柄
pub(super) fn hwnd(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        // 0 是没有编号可用（Wayland），托盘和媒体控制照样能开
        RawWindowHandle::Xcb(h) => Some(h.window.get() as isize),
        RawWindowHandle::Xlib(h) => Some(h.window as isize),
        RawWindowHandle::Wayland(_) => Some(0),
        _ => None,
    }
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, cancellations: MatchCancellations) -> Self {
        let demo = cfg!(feature = "shot") && std::env::var_os("MP_DEMO").is_some();
        let accounts = if demo { vec![("a".into(), Account::new("1101".into(), "北岸".into(), Default::default())), ("b".into(), Account::new("1102".into(), "南桥".into(), Default::default()))] } else { account::list() };
        #[cfg(feature = "shot")]
        let accounts: Vec<_> = accounts.into_iter().map(|(s, mut a)| {
            if !demo { a.nickname = crate::core::mask::name(&a.nickname) }
            (s, a)
        }).collect();
        let want = std::env::var("MP_ACCOUNT").ok();
        let mut prefs = if demo { Prefs::default() } else { memo::prefs() };
        // 界面核对可以指定语言，平时的在打开窗口前就定好了
        if let Some(l) = std::env::var("MP_PAGE").ok().filter(|_| demo).and_then(|p| p.split_whitespace().find(|w| crate::core::tongue::ALL.iter().any(|l| l.1 == *w)).map(String::from)) {
            crate::core::tongue::settle(&l);
            prefs.lang = l
        }
        let acc = accounts.iter().find(|(s, a)| want.as_ref().map_or(a.uid == prefs.uid, |w| s == w)).or(accounts.first()).map(|(_, a)| a.clone());
        let input = |hint: &'static str, window: &mut Window, cx: &mut Context<Self>| cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let (kw, say, dm, pick) = (input(tr("歌名、歌手，或一句歌词"), window, cx), input(tr("说点什么"), window, cx), input(tr("写点什么"), window, cx), input(tr("搜歌名或歌手"), window, cx));
        let link = input(tr("粘贴朋友发来的邀请链接"), window, cx);
        let seed_in = input(tr("搜歌名或歌手"), window, cx);
        let add_in = input(tr("找歌单"), window, cx);
        let guest_in = input(tr("找朋友"), window, cx);
        let name_in = input(tr("给歌单起个名字"), window, cx);
        let about_in = cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, 8).placeholder(tr("写几句简介，可以留空")));
        let note_in = input(tr("写评论，大家都能看到"), window, cx);
        let vol = cx.new(|_| SliderState::new().min(0.).max(100.).step(1.).default_value(prefs.volume));
        let seek = cx.new(|_| SliderState::new().min(0.).max(1000.).step(1.).default_value(0.));
        let subs = vec![
            // 直接退出应用时可能没有先触发关窗。
            cx.on_app_quit(|t, _| {
                if t.entry.busy() {
                    t.abandon_entry();
                }
                async {}
            }),
            cx.subscribe_in(&kw, window, |t, _, e: &InputEvent, w, cx| {
                match e {
                    InputEvent::PressEnter { .. } => t.search_typed(w, cx),
                    InputEvent::Change => t.typed(cx),
                    _ => {}
                }
            }),
            cx.subscribe_in(&pick, window, |t, s, e: &InputEvent, _, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    let w = s.read(cx).value().trim().to_string();
                    t.find_picks(w, cx)
                }
            }),
            cx.subscribe(&name_in, |t, _, e: &InputEvent, cx| if let InputEvent::PressEnter { .. } = e { t.name_entered(cx) }),
            cx.subscribe(&guest_in, |_, _, e: &InputEvent, cx| if let InputEvent::Change = e { cx.notify() }),
            cx.subscribe(&add_in, |_, _, e: &InputEvent, cx| if let InputEvent::Change = e { cx.notify() }),
            cx.subscribe(&link, |t, s, e: &InputEvent, cx| {
                if let InputEvent::Change = e {
                    let w = s.read(cx).value().trim().to_string();
                    t.read_invite(w, cx)
                }
            }),
            cx.subscribe_in(&seed_in, window, |t, s, e: &InputEvent, _, cx| {
                let w = s.read(cx).value().trim().to_string();
                match e {
                    InputEvent::PressEnter { .. } => t.find_seeds(w, cx),
                    // 清空就回到今天的推荐
                    InputEvent::Change if w.is_empty() => t.find_seeds(w, cx),
                    _ => {}
                }
            }),
            cx.subscribe_in(&say, window, |t, _, e: &InputEvent, w, cx| match e {
                // 正在选 @ 谁时，回车是选中
                InputEvent::PressEnter { .. } => if !t.take_at(None, w, cx) { t.send_room(w, cx) },
                InputEvent::Change => t.at_changed(cx),
                _ => {}
            }),
            cx.subscribe_in(&dm, window, |t, _, e: &InputEvent, w, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    t.send_dm(w, cx)
                }
            }),
            cx.subscribe_in(&note_in, window, |t, _, e: &InputEvent, w, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    t.send_note(w, cx)
                }
            }),
            cx.subscribe(&vol, |t, _, e: &SliderEvent, _| {
                if let SliderEvent::Change(v) = e {
                    t.audio.volume(t.loudness(v.start()));
                    t.mini.keep()
                }
            }),
            cx.subscribe(&seek, |t, _, e: &SliderEvent, cx| match e {
                SliderEvent::Change(_) => t.seeking = true,
                SliderEvent::Release(v) => {
                    t.seeking = false;
                    if let Some(s) = t.now() {
                        t.jump((s.ms as f32 * v.start() / 1000.) as u64, cx)
                    }
                }
            }),
            cx.observe_window_appearance(window, |t, w, cx| if t.theme == 2 { t.recolor(w, cx) }),
            cx.observe_keystrokes(|t, e, w, cx| {
                t.zoom_key(&e.keystroke, cx);
                t.play_key(e, w, cx)
            }),
        ];
        let mut t = Self {
            api: if demo { Api::demo() } else { Api::new(acc.as_ref()) },
            page: if acc.is_some() { Page::Room } else { Page::Login },
            acc,
            accounts,
            avatar: String::new(),
            trail: vec![],
            daily: vec![],
            recs: vec![],
            tops: vec![],
            own: vec![],
            saved: vec![],
            who: Who::default(),
            me_info: None,
            love: None,
            booted: false,
            unfollow: None,
            albums: None,
            stars: None,
            unstar: None,
            likes: HashSet::new(),
            hot: vec![],
            recent: prefs.recent.clone(),
            found: Found::default(),
            list: None,
            list_busy: false,
            open: Default::default(),
            list_scroll: ScrollHandle::new(),
            search_scroll: ScrollHandle::new(),
            home_scroll: ScrollHandle::new(),
            aside_scroll: ScrollHandle::new(),
            list_top: Default::default(),
            finding: false,
            more_off: false,
            follow: vec![],
            tail: None,
            singer: Singer::default(),
            over: None,
            unlike: None,
            notes: Notes::default(),
            hints: Default::default(),
            note_in,
            note_of: None,
            notes_kept: Notes::default(),
            flipped: false,
            flip_seq: 0,
            lit: HashSet::new(),
            aside_n: 60,
            drift: Default::default(),
            sleep: Default::default(),
            sleep_min: 0,
            sleep_whole: false,
            sound: super::sound::Sound { even: prefs.even, out: prefs.out.clone(), ..Default::default() },
            keys: prefs.keys,
            keys_bad: 0,
            binds: crate::core::keys::Binds(prefs.binds.clone()),
            catching: None,
            square: Default::default(),
            cloud: Default::default(),
            trace: Default::default(),
            words_at: Default::default(),
            roll: Default::default(),
            swap: Default::default(),
            vol_open: false,
            about_open: false,
            seen: vec![],
            adding: None,
            keep: Default::default(),
            add_at: 0,
            add_in,
            guests: super::guests::Guests::new(guest_in),
            name_in,
            about_in,
            making: Making::default(),
            tidy: None,
            anchor: None,
            wiped: None,
            ups: 0,
            menu: None,
            key_held: false,
            heard: vec![],
            heard_for: 0,
            peek: None,
            chats: vec![],
            peer: None,
            history: vec![],
            room: None,
            room_checked: false,
            room_song: None,
            talks: vec![],
            past: Default::default(),
            dms: Default::default(),
            online: Default::default(),
            tab: Tab::Queue,
            side: Side::Next,
            drawer: false,
            seed: None,
            seeds: None,
            seed_at: 0,
            seed_busy: false,
            seed_in,
            smiling: false,
            sticky: false,
            media: Default::default(),
            stickers: Stickers::default(),
            at_pick: 0,
            at_off: false,
            person: None,
            notify: prefs.notify,
            report: prefs.report.clone(),
            report_bad: None,
            report_ok: None,
            tally: Default::default(),
            theme: prefs.theme,
            renew: Default::default(),
            renew_auto: prefs.renew,
            renew_due: false,
            renew_skip: prefs.skip.clone(),
            renew_scroll: Default::default(),
            grab: false,
            lang: prefs.lang.clone(),
            zoom: prefs.zoom,
            wall: Wall::default(),
            wall_blur: prefs.blur,
            wall_veil: prefs.veil,
            active: true,
            unsent: vec![],
            notice: None,
            notice_on: false,
            news_at: None,
            chats_known: false,
            talked: None,
            open_room: false,
            lobby: Lobby::Create,
            entry: Entry::default(),
            submission: None,
            cancellations,
            entry_note: String::new(),
            matched_with: None,
            rematch: None,
            link,
            invite_in: None,
            switching: None,
            join_until: Instant::now(),
            picking: false,
            pick_busy: false,
            wait: Default::default(),
            stash: None,
            picks: vec![],
            pick,
            sel: None,
            shown: 60,
            chat_scroll: ScrollHandle::new(),
            dm_scroll: ScrollHandle::new(),
            epoch: 0,
            beat_at: Instant::now(),
            beaten: Instant::now(),
            every: Duration::from_secs(30),
            live: None,
            look: None,
            looked: Instant::now(),
            pace: Pace::default(),
            mode: Mode::Room,
            playing: false,
            hearted: 0,
            loading: false,
            queue: vec![],
            idx: 0,
            repeat: [Repeat::All, Repeat::One, Repeat::Shuffle].into_iter().nth(prefs.repeat as usize).unwrap_or(Repeat::All),
            dice: rand::random(),
            ahead: None,
            ahead_track: None,
            track: None,
            ahead_song: None,
            checked_for: 0,
            lines: vec![],
            lines_for: 0,
            similar: vec![],
            extra_for: 0,
            translate: prefs.translate,
            romaji: prefs.romaji,
            level: LEVELS.into_iter().find(|l| *l == prefs.level).unwrap_or("exhigh"),
            ready: false,
            resume_at: 0,
            tray: prefs.tray,
            links: Default::default(),
            auto: Default::default(),
            unseen: startup::in_tray(),
            mini: super::mini::Held::new(prefs.mini_at),
            frame: super::frame::Held::new(),
            band: super::band::Held::new(prefs.band.clone()),
            home: hwnd(window).unwrap_or(0),
            desk: None,
            shown_look: Look::default(),
            told: Spot::new(0, false),
            kept: 0,
            audio: Audio::new(quiet()),
            ended: 0,
            deaf: false,
            seq: 0,
            covers: HashMap::new(),
            busy: HashSet::new(),
            toast: None,
            dialog: None,
            risk_asked: false,
            risk_tick: false,
            risk_never: !demo && api::restore_agreed(),
            risk_song: false,
            login: Login::default(),
            kw,
            say,
            dm,
            vol,
            seek,
            seeking: false,
            paper: HashMap::new(),
            _subs: subs,
            prefs,
        };
        t.audio.volume(t.loudness(t.prefs.volume));
        t.send_out();
        if crash::fresh() { t.tell(tr("上次意外退出了，记录留在本机，设置里可以查看"), cx) }
        t.restore_queue(cx);
        t.recolor(window, cx);
        if !demo {
            t.load_wall(cx)
        }
        // 自检时静音，但仍要能检查托盘
        let var = |k| std::env::var_os(k).is_some();
        if !demo && !quiet() || var("MP_STATE") && (!demo || var("MP_ACCOUNT")) {
            t.open_desk(window, cx)
        }
        t.check_links();
        // 托盘没建成就没有别的入口，照常打开窗口
        if t.unseen && !t.desk.as_ref().is_some_and(|d| d.tray()) {
            t.unseen = false;
            window.activate_window()
        }
        let me = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| me.update(cx, |t, cx| t.closing(cx)).unwrap_or(true));
        if !demo {
            std::thread::spawn(api::trim_cache);
        }
        match (t.acc.is_some(), t.unseen) {
            (true, false) => t.boot(cx),
            (true, true) => t.boot_later(cx),
            (false, false) => t.start_login(cx),
            // 没人看着时不去取二维码，打开窗口再取
            (false, true) => {}
        }
        t.watch_frame(window, cx);
        t.ticker(window, cx);
        if !demo { t.watch_updates(cx) }
        if t.band.set.on { t.open_band(cx) }
        if demo {
            t.preview(window, cx)
        }
        t
    }

    /// 界面核对：按 MP_PAGE 直接打开某页（页名，可加 drawer、ask、invite、leave、pick、empty）
    fn preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let want = std::env::var("MP_PAGE").unwrap_or_default();
        let window = window.window_handle();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(900)).await;
            this.update(cx, |t, cx| {
                for w in want.split_whitespace() {
                    match w {
                        "home" => t.go(Page::Home, cx),
                        "mini" => t.open_mini(cx),
                        // 当作窗口不在前台，两个人各来了一条私信
                        "note" => {
                            let was = std::mem::take(&mut t.active);
                            for c in t.chats.iter().filter(|c| c.official.is_none()).take(2).cloned().collect::<Vec<_>>() { t.alert(&c.who, "", "到桥边了吗？<b>&".into(), Go::Chat(c.uid), cx) }
                            t.active = was
                        }
                        // 换成两行才放得下的句子
                        "mini-long" => cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(Duration::from_millis(1800)).await;
                            let _ = this.update(cx, |t, cx| {
                                for l in &mut t.lines {
                                    l.text = "一盏一盏的灯沿着河岸亮起来 等最后一班船慢慢靠到桥边".into();
                                    let half = l.text.char_indices().nth(16).map_or(0, |c| c.0);
                                    l.words = vec![lyric::Word { part: 0..half, at: 0, end: 1 }, lyric::Word { part: half..l.text.len(), at: u64::MAX - 1, end: u64::MAX }]
                                }
                                cx.notify()
                            });
                        })
                        .detach(),
                        // 去掉逐字时间，看估算的
                        "no-words" => cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(Duration::from_millis(600)).await;
                            let _ = this.update(cx, |t, _| {
                                t.lines.iter_mut().for_each(|l| l.words.clear());
                                t.lines.retain(|l| !l.text.is_empty());
                                t.band.forget()
                            });
                        })
                        .detach(),
                        "mini-over" => t.mini.over = true,
                        "search" => t.go(Page::Search, cx),
                        "hit" => {
                            t.go(Page::Search, cx);
                            t.search("纸飞机".into(), cx)
                        }
                        "library" => t.go(Page::Library, cx),
                        "user" => t.open_user(1102, "南桥", "", cx),
                        "hidden" => t.open_user(1104, "十七", "", cx),
                        "artist" => t.open_list(5101, Kind::Artist, cx),
                        "made" => t.who.view = View::Made,
                        "hit-user" => {
                            t.found.tab = 4;
                            t.more_hits(cx)
                        }
                        "list" => t.open_list(9001, Kind::List, cx),
                        "album" => t.open_list(1, Kind::Album, cx),
                        "albums" => {
                            t.who.view = View::Albums;
                            t.load_albums(cx)
                        }
                        "hit-album" => {
                            t.found.tab = 2;
                            t.more_hits(cx)
                        }
                        "add" => t.ask_add(vec![t.daily[1].clone()], cx),
                        "keep" => t.start_keep(cx),
                        "player" => {
                            t.play_list(t.daily.clone(), 2, cx);
                            t.go(Page::Player, cx)
                        }
                        "drift" => t.start_drift(cx),
                        "heart" => t.start_heart(cx),
                        "leave-heart" => (t.drift.asked, t.dialog) = (true, Some(Dialog::LeaveToDrift)),
                        "sleep" => t.dialog = Some(Dialog::Sleep),
                        "slept" => (t.sleep, t.sleep_min) = (super::sleep::Sleep::At(Instant::now() + Duration::from_secs(1500)), 30),
                        "soon" => (t.sleep, t.sleep_min) = (super::sleep::Sleep::At(Instant::now() + Duration::from_secs(3)), 15),
                        "keys" => (t.keys, t.keys_bad) = (true, 0b1001),
                        "catch" => t.catching = Some((1, true)),
                        "band" => t.open_band(cx),
                        "band-over" => t.band.over = true,
                        "band-lock" => t.band.set.lock = true,
                        "square" => t.open_square(cx),
                        "cloud" => {
                            t.who.view = View::Cloud;
                            t.load_cloud(true, cx)
                        }
                        "cloud-tidy" => t.cloud.tidy = true,
                        #[cfg(feature = "shot")]
                        "cloud-up" => t.demo_jobs(cx),
                        "cloud-shred" => t.ask_shred(88001, cx),
                        "cloud-none" => (t.who.view, t.cloud) = (View::Cloud, Default::default()),
                        #[cfg(feature = "shot")]
                        "cloud-add" => t.demo_add(cx),
                        "steps" => {
                            t.who.view = View::Rank;
                            t.see_rank(2, cx)
                        }
                        "hit-words" => {
                            t.found.tab = 5;
                            t.more_hits(cx)
                        }
                        "lyrics" => t.go(Page::Lyrics, cx),
                        "messages" => t.go(Page::Messages, cx),
                        "thread" => {
                            t.go(Page::Messages, cx);
                            if let Some(c) = t.chats.first().cloned() { t.open_chat(c, cx) }
                        }
                        "officials" => {
                            t.go(Page::Messages, cx);
                            t.dms.official = true
                        }
                        "official" => {
                            t.go(Page::Messages, cx);
                            if let Some(c) = t.chats.iter().find(|c| c.official.is_some()).cloned() { t.open_chat(c, cx) }
                        }
                        "settings" => t.go(Page::Settings, cx),
                        "login" => {
                            t.go(Page::Login, cx);
                            t.login.qr = Some("https://music.163.com/login?codekey=demo".into());
                            t.login.note = tr("等待扫码").into()
                        }
                        "public" => if let Some(r) = &mut t.room { (r.kind, r.private) = (2, false) },
                        #[cfg(feature = "shot")]
                        "waits" => {
                            t.wait.due_in(Duration::from_secs(5));
                            t.push_all(t.daily.iter().skip(1).take(5).cloned().collect(), cx)
                        }
                        "aside" => t.want(t.daily.clone(), 2, cx),
                        // 当作刚放完一首
                        "over" => t.ended = t.ended.wrapping_add(1),
                        "leave-drift" => t.dialog = Some(Dialog::LeaveToDrift),
                        "leave" => t.dialog = Some(Dialog::Leave),
                        "risk" => t.dialog = Some(Dialog::Risk),
                        "update" => t.look_up(false, cx),
                        "norisk" => t.risk_never = true,
                        "chat" => t.tab = Tab::Chat,
                        "people" => t.tab = Tab::People,
                        "person" => t.open_person(1102, cx),
                        "smile" => t.smiling = true,
                        "dark" => t.theme = 1,
                        #[cfg(feature = "shot")]
                        w if w.starts_with("crowd") => {
                            crate::core::api::GUESTS.store(w[5..].parse().unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
                            t.refresh_room(cx)
                        }
                        "z80" => t.zoom = 80,
                        "z125" => t.zoom = 125,
                        "z150" => t.zoom = 150,
                        "wall" => t.use_wall(std::env::var_os("MP_WALL").unwrap_or_default().into(), false, cx),
                        "blur0" => t.wall_blur = 0,
                        "veil0" => t.wall_veil = 0,
                        "sticky" => {
                            (t.smiling, t.sticky) = (true, true);
                            let room = t.page == Page::Room;
                            t.need_stickers(room, cx)
                        }
                        #[cfg(feature = "shot")]
                        "pics" => t.demo_pics(false, cx),
                        #[cfg(feature = "shot")]
                        "draft" => t.demo_pics(true, cx),
                        "seeds" => {
                            t.seeds = Some(t.daily.iter().rev().cloned().collect());
                            t.seed = t.daily.last().cloned()
                        }
                        "comments" => t.side = Side::Comments,
                        "notes" => t.open_notes(t.daily[1].clone(), cx),
                        "flip" => t.flipped = true,
                        "mine" => t.open_list(9011, Kind::List, cx),
                        "tidy" => t.tidy = Some(Tidy { asked: 4103 }),
                        "newlist" => t.dialog = Some(Dialog::NewList),
                        "newadd" => {
                            t.making.from = Some(Dialog::Add);
                            t.dialog = Some(Dialog::NewList)
                        }
                        "drop" => t.dialog = Some(Dialog::DropList),
                        #[cfg(feature = "shot")]
                        "long-dms" => {
                            crate::core::api::LONG.store(true, std::sync::atomic::Ordering::Relaxed);
                            t.go(Page::Messages, cx);
                            (t.chats, t.chats_known, t.dms) = Default::default();
                            t.load_chats(cx);
                            t.open_chat(Chat { uid: 1103, who: "阿禾".into(), ..Default::default() }, cx)
                        }
                        #[cfg(feature = "shot")]
                        "long-room" => {
                            crate::core::api::LONG.store(true, std::sync::atomic::Ordering::Relaxed);
                            t.forget_past();
                            if let Some(r) = &mut t.room { r.played.clear() }
                            t.refresh_room(cx)
                        }
                        "logout" => t.dialog = Some(Dialog::Logout),
                        "unlike" => t.like(&t.daily[0].clone(), cx),
                        "newest" => t.load_notes(t.notes.song, true, cx),
                        "words" => t.recent = ["初星学园", "初星学院", "年度报告", "Hyper Bass (feat. Yunomi)", "天空の城ラピュタ"].map(String::from).to_vec(),
                        // 歌单取到之后再加长，看长列表
                        "long" => cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(Duration::from_millis(900)).await;
                            this.update(cx, |t, cx| {
                                let Some(l) = &mut t.list else { return };
                                let one = l.songs.clone();
                                let make = |i: usize| {
                                    let s = &one[i % one.len()];
                                    Song { id: if i == 0 { 900_000 } else if i == 200 { one[0].id } else { 900_000 + i as u64 }, name: format!("{} {}", i + 1, s.name), dead: false, ..s.clone() }
                                };
                                l.songs = Arc::new((0..300).map(make).collect());
                                l.total = 300;
                                cx.notify()
                            })
                            .ok();
                        })
                        .detach(),
                        "heard" => {
                            t.who.view = View::Heard;
                            #[cfg(feature = "shot")]
                            t.fake_heard()
                        }
                        "wiped" => t.wipe_queue(cx),
                        "pick" => t.sel = Some(t.daily.iter().take(2).map(|s| s.id).collect()),
                        "empty" => {
                            #[cfg(feature = "shot")]
                            t.api.clear_demo_room();
                            t.drop_room(cx)
                        }
                        "open" => t.open_room = true,
                        "join" => t.lobby = Lobby::Invite,
                        "match" => t.lobby = Lobby::Match,
                        "tr" => t.translate = true,
                        "ro" => t.romaji = true,
                        "matched" => {
                            if let Some(r) = &mut t.room { r.kind = 3 }
                            t.matched_with = t.daily.get(3).cloned()
                        }
                        "badlink" => t.read_invite("https://example.com".into(), cx),
                        _ => {}
                    }
                }
                t.drawer = want.contains("drawer");
                cx.notify()
            })
            .ok();
            window.update(cx, |_, w, cx| this.update(cx, |t, cx| {
                if want.split_whitespace().any(|k| k == "link") {
                    let url = Invite { room: "room_demo".into(), from: "1102".into() }.url();
                    t.link.update(cx, |s, cx| s.set_value(url.clone(), w, cx));
                    t.read_invite(url, cx)
                }
                if want.split_whitespace().any(|k| k == "invite") {
                    t.ask_guests(w, cx)
                }
                if want.split_whitespace().any(|k| k == "switch") {
                    t.see_invite(Invite { room: "room_other".into(), from: "1102".into() }.url(), w, cx)
                }
                t.recolor(w, cx)
            }).ok()).ok();
        })
        .detach()
    }

    // —— 基础 ——

    /// 等结果，再回到界面线程更新。账号切换后的旧结果由 epoch 丢弃。
    pub(super) fn run<T: 'static>(&self, cx: &mut Context<Self>, fut: impl Future<Output = T> + 'static, done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static) {
        let uid = self.api.me;
        cx.spawn(async move |this, cx| {
            let v = fut.await;
            this.update(cx, |t, cx| {
                if t.api.me == uid {
                    done(t, v, cx);
                    cx.notify()
                }
            })
            .ok();
        })
        .detach();
    }

    /// 只读加载：失败时提示一次
    pub(super) fn load<T: 'static>(&self, cx: &mut Context<Self>, fut: impl Future<Output = Res<T>> + 'static, done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static) {
        self.run(cx, fut, |t, r, cx| match r {
            Ok(v) => done(t, v, cx),
            Err(e) => t.fail(e, cx),
        })
    }

    pub(super) fn fail(&mut self, e: Error, cx: &mut Context<Self>) {
        if e == Error::Login && self.page != Page::Login {
            self.page = Page::Login;
            self.start_login(cx);
        }
        // 还没问过时由弹窗说明，不再另外提示
        if matches!(e, Error::Risk(1..)) && !self.risk_asked {
            return;
        }
        self.tell(e.to_string(), cx)
    }

    /// 用户同意在风险提示下继续：补上被拦下的读取，接着放刚才那首。写操作不重发。
    pub fn agree_risk(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        self.risk_never = self.risk_tick;
        if self.api.offline {
            return cx.notify();
        }
        api::agree_risk(self.risk_tick);
        if self.acc.is_some() {
            if self.daily.is_empty() { self.boot(cx) } else if self.room.is_none() { self.find_room(cx) }
        }
        if std::mem::take(&mut self.risk_song) {
            if let Some(song) = self.now().cloned() {
                self.playing = true;
                self.seq += 1;
                self.fetch_audio(song, cx)
            }
        }
        cx.notify()
    }

    /// 设置里恢复风险提示，立即生效
    pub fn restore_risk(&mut self, cx: &mut Context<Self>) {
        if !self.api.offline && api::forget_agreed().is_err() {
            return self.tell(tr("没能恢复提示，请再试一次"), cx);
        }
        (self.risk_never, self.risk_tick, self.risk_asked) = (false, false, false);
        self.tell(tr("已恢复，遇到风险会先问你"), cx)
    }

    pub fn tell(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        let n = self.toast.as_ref().map_or(0, |t| t.1) + 1;
        self.toast = Some((msg.into(), n));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(3200)).await;
            this.update(cx, |t, cx| {
                if t.toast.as_ref().is_some_and(|t| t.1 == n) {
                    t.toast = None;
                    cx.notify()
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn go(&mut self, p: Page, cx: &mut Context<Self>) {
        if p != self.page {
            self.leave_page();
            self.page = p;
            // 从导航进来的从头看；返回时才接着原来的位置
            match p {
                Page::Library => self.start_me(cx),
                Page::Home => self.home_scroll = ScrollHandle::new(),
                _ => {}
            }
        }
        self.drop_notes();
        self.drawer = false;
        self.smiling = false;
        self.shown = 60;
        (self.sel, self.tidy, self.cloud.tidy) = (None, None, false);
        match p {
            Page::Messages => self.load_chats(cx),
            Page::Settings => self.weigh(cx),
            Page::Room if self.room.is_none() => self.find_room(cx),
            Page::Player => self.load_extra(cx),
            _ => {}
        }
        cx.notify()
    }
    /// 封面：已下载则返回本地路径，否则开始下载
    pub fn cover(&mut self, url: &str, px: u32, cx: &mut Context<Self>) -> Option<PathBuf> {
        if url.is_empty() {
            return None;
        }
        let key = format!("{px}|{url}");
        if let Some(p) = self.covers.get(&key) {
            return p.clone();
        }
        self.covers.insert(key.clone(), None);
        self.run(cx, api::cover(url.to_owned(), px), move |t, r, _| {
            if let Ok(p) = r {
                t.covers.insert(key, Some(p));
            }
        });
        None
    }

    /// 刚开机网络常常还没好：先隔几秒试一次，通了再读其余的，不弹错误
    fn boot_later(&mut self, cx: &mut Context<Self>) {
        let a = self.api.clone();
        let wait = async move {
            for n in 0u64.. {
                if !matches!(a.account().await, Err(Error::Unknown(_))) { break }
                let _ = api::runtime().spawn(async move { tokio::time::sleep(Duration::from_secs((3 << n.min(4)).min(30))).await }).await;
            }
        };
        self.run(cx, wait, |t, _, cx| t.boot(cx))
    }
    /// 收在托盘启动的，窗口第一次露面
    fn appear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.unseen) {
            window.activate_window();
            if self.acc.is_none() { self.start_login(cx) }
        }
    }

    pub(super) fn boot(&mut self, cx: &mut Context<Self>) {
        let a = self.api.clone();
        self.load(cx, async move { a.account().await }, |t, (_, name, avatar), _| {
            t.avatar = avatar;
            if let Some(acc) = &mut t.acc {
                acc.nickname = name
            }
        });
        let a = self.api.clone();
        self.run(cx, async move { a.daily().await }, |t, r, _| t.daily = r.unwrap_or_default());
        let a = self.api.clone();
        self.run(cx, async move { (a.recommended().await, a.toplists().await, a.hot_words().await) }, |t, (r, tops, hot), _| {
            t.recs = r.unwrap_or_default();
            t.tops = tops.unwrap_or_default();
            t.hot = hot.unwrap_or_default();
        });
        let a = self.api.clone();
        self.run(cx, async move { (a.my_playlists().await, a.likes().await) }, |t, (p, l), cx| {
            (t.own, t.saved) = p.unwrap_or_default();
            let l = l.unwrap_or_default();
            t.likes = l.iter().copied().collect();
            t.booted = true;
            t.need_love(cx)
        });
        self.find_room(cx);
        self.load_chats(cx);
        self.open_notice(cx);
    }

    fn open_notice(&mut self, cx: &mut Context<Self>) {
        (self.notice, self.notice_on, self.news_at) = (None, false, None);
        if self.api.offline {
            self.notice_on = true;
            return;
        }
        let uid = self.api.me;
        let mut feed = notice::feed(self.api.clone());
        self.notice = Some(cx.spawn(async move |this, cx| {
            while let Some(n) = feed.rx.recv().await {
                let ok = this.update(cx, |t, cx| {
                    if uid != t.api.me { return; }
                    match n {
                        Notice::On => {
                            t.notice_on = true;
                            t.load_chats(cx);
                            cx.notify()
                        }
                        Notice::Off(_) => {
                            t.notice_on = false;
                            t.stop_match(tr("通知连接已断开，匹配已停止"), cx);
                            cx.notify()
                        }
                        Notice::Match(event) => t.match_signal(event, cx),
                        // 只合并私信刷新，不能让匹配结果跟着等。
                        Notice::News(_) => {
                            t.news_at.get_or_insert_with(|| Instant::now() + Duration::from_millis(500));
                        }
                    }
                });
                if ok.is_err() {
                    return;
                }
            }
        }))
    }

    /// 提醒：窗口在前台时在程序里说一句，否则用系统通知
    pub(super) fn alert(&mut self, who: &str, face: &str, words: String, to: Go, cx: &mut Context<Self>) {
        if !self.notify {
            return;
        }
        let seen = match to {
            Go::Chat(_) => self.page == Page::Messages,
            Go::Room => self.page == Page::Room && self.tab == Tab::Chat,
        };
        if self.active {
            if !seen { self.tell(tf!("{}：{}", who, words), cx) }
            return;
        }
        let key = match to { Go::Chat(uid) => uid, Go::Room => 0 };
        let note = Note { key, me: self.api.me, title: who.into(), text: words, face: None, reply: key > 0 };
        if face.is_empty() || self.api.offline {
            return self.post(note);
        }
        // 头像取得慢就不等了
        let (pic, wait) = (api::cover(face.into(), 96), cx.background_executor().timer(Duration::from_secs(2)));
        let pic = async move {
            futures_util::pin_mut!(pic, wait);
            match futures_util::future::select(pic, wait).await {
                futures_util::future::Either::Left((r, _)) => r.ok(),
                _ => None,
            }
        };
        self.run(cx, pic, move |t, face, _| {
            // 等头像的时候已经看过了
            let read = key > 0 && t.chats.iter().any(|c| c.uid == key && c.unread == 0);
            if !t.active && !read { t.post(Note { face, ..note }) }
        })
    }
    fn post(&self, n: Note) {
        if let Some(d) = &self.desk { d.note(n) }
    }
    pub(super) fn unpost(&self, uid: u64) {
        if let Some(d) = &self.desk { d.unnote(Some(uid)) }
    }
    /// 点了通知
    fn open_note(&mut self, key: u64, window: &mut Window, cx: &mut Context<Self>) {
        if key == 0 {
            if self.room.is_some() {
                self.go(Page::Room, cx);
                self.tab = Tab::Chat;
                self.drawer = true
            }
            return;
        }
        let Some(c) = self.chats.iter().find(|c| c.uid == key).cloned() else { return };
        self.unpost(key);
        self.go(Page::Messages, cx);
        // 正开着的就是这个人时不重开，写了一半的也还在
        if self.peer.as_ref().is_none_or(|p| p.uid != key) { self.open_chat(c, cx) } else { self.load_history(cx) }
        self.dm.update(cx, |s, cx| s.focus(window, cx));
        if let Some(i) = self.unsent.iter().position(|u| u.0 == key) {
            Self::give_back(&self.dm, self.unsent.remove(i).1, window.window_handle(), cx)
        }
    }
    /// 在通知上写的回复。发出去了就算看过那个人的消息，没发出去要说一声，字也留着
    fn send_reply(&mut self, r: Reply, cx: &mut Context<Self>) {
        // 通知还在时换了账号，不能用现在的账号发
        if r.me != self.api.me { return }
        let (uid, text) = (r.to, r.text.trim().to_string());
        self.unpost(uid);
        let long = text.encode_utf16().count() > 500;
        let (a, msg) = (self.api.clone(), text.clone());
        let sending = async move {
            if long { return Err(Error::Denied(tr("消息要在 1 到 500 字之间").into())) }
            a.send_private(uid, &msg).await?;
            Ok(a.read_chat(uid).await.is_ok())
        };
        self.run(cx, sending, move |t, r, cx| match r {
            Ok(read) => {
                if let Some(c) = t.chats.iter_mut().find(|c| c.uid == uid).filter(|_| read) { c.unread = 0 }
                if t.peer.as_ref().is_some_and(|p| p.uid == uid) { t.load_history(cx) }
                t.load_chats(cx)
            }
            Err(e) => {
                let who = t.chats.iter().find(|c| c.uid == uid).map(|c| c.who.clone()).unwrap_or_default();
                t.unsent.retain(|u| u.0 != uid);
                t.unsent.push((uid, text.clone()));
                t.post(Note { key: uid, me: t.api.me, title: tf!("没能发给{}", who), text: format!("{e}\n{text}"), face: None, reply: false });
                t.fail(e, cx)
            }
        })
    }

    // —— 记住状态、托盘与媒体键 ——

    pub(super) fn hush(&mut self) {
        self.ready = false;
        self.audio.stop()
    }

    fn restore_queue(&mut self, cx: &mut Context<Self>) {
        if self.api.offline || self.acc.is_none() {
            return;
        }
        let k = memo::queue(self.api.me);
        if !k.songs.is_empty() {
            (self.queue, self.idx, self.mode, self.resume_at) = (k.songs, k.idx, Mode::Solo, 0);
            self.drift.reset(k.drift);
            self.drift.heart = k.heart;
            self.sync_song(cx)
        }
        // 旧版本存下的队列没有分开的歌手，补一次
        let old: Vec<_> = self.queue.iter().filter(|s| s.artists.is_empty()).map(|s| s.id).take(300).collect();
        if !old.is_empty() {
            let a = self.api.clone();
            self.run(cx, async move { a.songs(&old).await }, |t, r, _| {
                for new in r.unwrap_or_default() {
                    t.queue.iter_mut().filter(|s| s.id == new.id).for_each(|s| s.artists = new.artists.clone())
                }
            })
        }
        self.kept = self.queue_mark()
    }
    fn queue_mark(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        (self.api.me, self.idx, self.drift.on, self.drift.heart).hash(&mut h);
        self.queue.iter().for_each(|s| s.id.hash(&mut h));
        h.finish()
    }
    /// 有变化才写
    pub fn save(&mut self, cx: &mut Context<Self>) {
        self.keep_frame();
        if self.api.offline {
            return;
        }
        let uid = match &self.acc {
            // 用环境变量指定账号打开时，不改变平时默认的账号
            Some(a) if std::env::var_os("MP_ACCOUNT").is_none() => a.uid.clone(),
            _ => self.prefs.uid.clone(),
        };
        let p = Prefs { volume: self.vol.read(cx).value().start(), repeat: self.repeat as u8, level: self.level.into(), even: self.sound.even, out: self.sound.out.clone(), translate: self.translate, romaji: self.romaji, tray: self.tray, place: self.frame.on, links: self.prefs.links, told: self.prefs.told, notify: self.notify, report: self.report.clone(), keys: self.keys, binds: self.binds.0.clone(), band: self.band.set.clone(), mini_at: self.mini.at, theme: self.theme, renew: self.renew_auto, skip: self.renew_skip.clone(), lang: self.lang.clone(), zoom: self.zoom, blur: self.wall_blur, veil: self.wall_veil, recent: self.recent.iter().take(20).cloned().collect(), uid };
        if p != self.prefs {
            memo::save_prefs(&p);
            self.prefs = p
        }
        let mark = self.queue_mark();
        // 试听时放着的不是自己的队列
        if self.acc.is_some() && self.stash.is_none() && mark != self.kept {
            self.kept = mark;
            memo::save_queue(self.api.me, &self.queue, self.idx, self.drift.on, self.drift.heart)
        }
    }

    fn open_desk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(main) = hwnd(window) else { return };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        self.desk = Desk::start(main, tx);
        if self.keys { self.send_keys() }
        cx.spawn_in(window, async move |this, cx| {
            while let Some(a) = rx.recv().await {
                if this.update_in(cx, |t, w, cx| t.on_act(a, w, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
    }
    /// 从小窗切回主窗口，页面还是离开时那一页
    pub(super) fn come_back(&mut self, cx: &mut Context<Self>) {
        let main = self.home;
        // 会触发窗口消息，等手头的事做完再叫
        cx.spawn(async move |_, _| desk::bring_back(main)).detach();
        self.shut_mini(cx)
    }
    /// 小窗已经出来了，藏起主窗口
    pub(super) fn step_aside(&mut self, cx: &mut Context<Self>) {
        let main = self.home;
        cx.spawn(async move |_, _| desk::put_away(main)).detach();
        self.save(cx)
    }
    /// 小窗上的关闭，和关主窗口一样：留在托盘，或者退出
    pub(super) fn close_mini(&mut self, cx: &mut Context<Self>) {
        if self.closing(cx) {
            self.desk = None;
            cx.quit()
        }
    }
    /// 自己画的关闭按钮
    pub(super) fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing(cx) { window.remove_window() }
    }
    /// 返回是否真的关闭
    fn closing(&mut self, cx: &mut Context<Self>) -> bool {
        let stay = self.tray && self.desk.as_ref().is_some_and(|d| d.tray());
        if !stay {
            self.abandon_entry()
        }
        self.shut_mini(cx);
        if !stay { self.shut_band(false, cx) }
        if let (true, Some(d)) = (stay, &self.desk) {
            d.hide_main();
            if !self.prefs.told {
                d.tell(tr("还在这里继续放歌。点图标打开窗口，右键可以退出。"));
                self.prefs.told = true;
                memo::save_prefs(&self.prefs)
            }
        }
        self.save(cx);
        !stay
    }
    pub(super) fn on_act(&mut self, a: Act, window: &mut Window, cx: &mut Context<Self>) {
        match a {
            Act::Louder | Act::Softer | Act::Back | Act::Ahead | Act::Love | Act::Keys(_) => self.key_act(a, window, cx),
            Act::Toggle => self.toggle(cx),
            Act::Play if !self.playing => self.toggle(cx),
            // 系统要求安静时不能换成房间的歌接着响
            Act::Pause if self.cutting_in() => self.rejoin(self.position(), false, cx),
            Act::Pause if self.playing => self.toggle(cx),
            Act::Next if self.mode == Mode::Solo && !self.cutting_in() => self.step(1, cx),
            Act::Prev if self.mode == Mode::Solo && !self.cutting_in() => self.step(-1, cx),
            // 递来时可能刚好换了歌，不是那首就不动
            Act::Seek { id, at } => if let Some(ms) = self.now().filter(|s| s.id == id).map(|s| s.ms) {
                self.jump(at.min(ms.saturating_sub(1000)), cx)
            },
            Act::Skip if self.mode == Mode::Room => self.on_current(Op::Skip, cx),
            Act::Open(key) => self.open_note(key, window, cx),
            Act::Reply => desk::replies().into_iter().for_each(|r| self.send_reply(r, cx)),
            Act::Mini if self.mini.on => self.come_back(cx),
            Act::Mini => self.open_mini(cx),
            Act::Words => self.flip_band(cx),
            Act::Lock => self.lock_band(cx),
            Act::Home => {
                self.appear(window, cx);
                self.shut_mini(cx)
            }
            Act::Asked => self.answer(window, cx),
            Act::Quit => self.quit(cx),
            _ => {}
        }
    }
    pub(super) fn quit(&mut self, cx: &mut Context<Self>) {
        self.abandon_entry();
        self.save(cx);
        self.desk = None;
        cx.quit()
    }
    fn show_look(&mut self) {
        let Some(d) = &self.desk else { return };
        let (s, at) = (self.now().cloned().unwrap_or_default(), self.heard_at());
        let lrc = if cfg!(windows) { String::new() } else { lyric::to_lrc(&self.lines) };
        let l = Look { id: s.id, title: s.name, artist: s.artist, album: s.album, ms: s.ms, lrc, cover: s.cover, playing: self.playing, in_room: self.mode == Mode::Room, aside: self.cutting_in(), mini: self.mini.on, words: self.band.set.on, lock: self.band.set.lock };
        if l != self.shown_look {
            d.look(l.clone(), at);
            self.told = Spot::new(at, l.playing);
            self.shown_look = l
        // 在房间里只停了自己的声音，房间还在走：对外算暂停，接着听时再报准
        } else if !l.title.is_empty() && (l.playing || !l.in_room) && self.told.stale(at, Instant::now()) {
            d.at(at);
            self.told = Spot::new(at, l.playing)
        }
    }

    fn ticker(&self, window: &mut Window, cx: &mut Context<Self>) {
        // 逐字歌词要走得匀，只在有字正在唱时才刷新得勤
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                if this.update(cx, |t, cx| {
                    t.feel_band(cx);
                    if t.singing() || t.sounding() { cx.notify() } else { t.stir_mini(cx); t.stir_band(cx) }
                }).is_err() {
                    return;
                }
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let mut n = 0u32;
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                n = n.wrapping_add(1);
                if this.update_in(cx, |t, w, cx| t.tick(n, w, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn tick(&mut self, n: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.match_tick(cx);
        self.answer(window, cx);
        if self.news_at.take_if(|t| Instant::now() >= *t).is_some() {
            self.load_chats(cx)
        }
        // 每次打开程序只问一次；有别的弹窗时等它关掉
        if !self.risk_asked && self.dialog.is_none() && api::take_risk() {
            self.risk_asked = true;
            self.dialog = Some(Dialog::Risk);
            // 弹窗在主窗口里，小窗上看不到
            if self.mini.on { self.come_back(cx) }
            cx.notify()
        }
        self.show_renew(cx);
        self.show_look();
        let active = window.is_window_active();
        if active { self.appear(window, cx) }
        if active && !self.active && self.page == Page::Messages {
            // 回到窗口前，补看这期间的私信
            self.load_chats(cx)
        }
        self.active = active;
        self.catch_tick(cx);
        if n % 4 == 0 {
            self.look_online(cx)
        }
        // 通知断开时每分钟查一次私信，接着时只兜底
        if n % (if self.notice_on { 2400 } else { 240 }) == 0 && self.acc.is_some() && !self.api.offline {
            self.load_chats(cx)
        }
        if n % 20 == 0 {
            self.save(cx);
            if active && self.page == Page::Settings { self.weigh(cx) }
        }
        // 一直开着不关的也要清理，10 分钟一次
        if n % 2400 == 0 && !self.api.offline {
            cx.background_executor().spawn(async { api::trim_cache() }).detach()
        }
        self.settle(cx);
        self.count_time(cx);
        self.voice_tick(cx);
        let ended = self.audio.ended();
        let over = ended != self.ended;
        self.ended = ended;
        let halt = self.sleep_tick(over, cx);
        if over {
            if self.cutting_in() && !halt {
                self.rejoin(0, true, cx)
            } else if self.mode == Mode::Solo && !halt {
                if self.repeat == Repeat::One && self.ups == 0 && !self.drift.on { self.play_at(self.idx, cx) } else { self.step(1, cx) }
            }
        }
        if self.audio.broke() && self.playing {
            let at = self.position();
            self.hush();
            self.track = None;
            if self.cutting_in() {
                self.rejoin(0, true, cx)
            } else if self.mode == Mode::Solo {
                // 停在断开的地方，再点播放从这里接着放
                (self.playing, self.resume_at) = (false, at)
            }
            self.tell(tr("网络断开太久，这首歌没有取完"), cx);
        }
        if self.audio.failed() && self.playing {
            self.playing = false;
            self.hush();
            if self.cutting_in() { self.rejoin(0, false, cx) }
            self.tell(tr("没能播放这首歌，请检查声音设备"), cx);
        }
        let deaf = self.audio.deaf();
        if deaf != self.deaf {
            self.deaf = deaf;
            self.tell(if deaf { tr("声音设备断开了，接上后会接着放") } else { tr("声音设备接上了") }, cx)
        }
        // 与房间差得明显才纠正，避免频繁跳动
        if self.mode == Mode::Room && self.playing && !self.fetching() && n % 8 == 0 && !quiet() {
            let at = self.position();
            if self.audio.position().abs_diff(at) > 1500 && self.room_song.as_ref().is_some_and(|s| at + 2000 < s.ms) {
                self.audio.follow(at)
            }
        }
        if n % 4 == 0 {
            self.push_next(cx);
            self.preload(cx);
            self.follow_on(cx);
            self.more_drift(cx);
            self.note_heard()
        }
        // 没有房间时低频查看：在官方客户端加入后自动接管
        let often = if self.lobby == Lobby::Invite && Instant::now() < self.join_until { 20 } else { 60 };
        if n % often == 0 && self.page == Page::Room && self.room.is_none() && self.acc.is_some() {
            self.find_room(cx)
        }
        if self.mode == Mode::Solo && !self.seeking {
            if let Some(total) = self.now().map(|s| s.ms).filter(|m| *m > 0) {
                let v = self.position() as f32 / total as f32 * 1000.;
                self.seek.update(cx, |s, cx| s.set_value(v, window, cx))
            }
        }
        if self.playing || self.room.is_some() {
            cx.notify()
        }
    }

    // —— 播放 ——

    pub fn now(&self) -> Option<&Song> {
        match self.mode {
            Mode::Room => self.room_song.as_ref(),
            Mode::Solo => self.queue.get(self.idx),
        }
    }
    /// 想听却还没有声音：正在取，或者后面的还没下到
    pub(super) fn fetching(&self) -> bool {
        self.loading || self.playing && self.ready && self.audio.waiting()
    }
    pub fn position(&self) -> u64 {
        match self.mode {
            Mode::Room => self.room.as_ref().and_then(|r| r.now.as_ref()).map_or(0, |n| n.position(Instant::now())),
            Mode::Solo if self.ready => self.audio.position(),
            Mode::Solo => self.resume_at,
        }
    }
    pub fn line(&self) -> Option<usize> {
        lyric::current(&self.lines, self.heard_at() + 150)
    }
    /// 耳朵听到哪里。在房间里，自己的声音和房间的进度允许差一点，歌词跟着声音走
    pub(super) fn heard_at(&self) -> u64 {
        let at = self.position();
        let mine = self.audio.position();
        if self.mode == Mode::Room && self.ready && self.playing && mine.abs_diff(at) <= 1500 { mine } else { at }
    }
    /// 眼前这句有逐字时间并且还没唱完
    fn singing(&self) -> bool {
        self.words_at.get().is_some_and(|t| t.elapsed() < Duration::from_millis(600)) && self.moving()
    }
    /// 这一句有逐字时间，正唱着
    pub(super) fn moving(&self) -> bool {
        (self.playing || self.mode == Mode::Room)
            && self.line().is_some_and(|i| self.lines[i].moving(self.heard_at()))
    }

    /// 换歌后调用：取歌词；需要出声时取音源
    fn sync_song(&mut self, cx: &mut Context<Self>) {
        self.end_count(cx);
        self.seq += 1;
        self.hush();
        // 不再要的别接着下，占着网速
        let id = self.now().map(|s| s.id);
        self.track.take_if(|t| Some(t.0) != id);
        if self.ahead.is_some_and(|a| Some(a.0) != id) {
            (self.ahead, self.ahead_track) = (None, None)
        }
        let Some(song) = self.now().cloned() else {
            self.lines.clear();
            self.lines_for = 0;
            return;
        };
        if self.lines_for != song.id {
            self.lines_for = song.id;
            self.lines.clear();
            self.peek = None;
            let (a, id) = (self.api.clone(), song.id);
            self.run(cx, async move { a.lyric(id).await }, move |t, r, _| {
                if t.lines_for == id {
                    t.lines = r.unwrap_or_default()
                }
            });
        }
        if self.page == Page::Player {
            self.load_extra(cx)
        }
        if self.playing {
            self.fetch_audio(song, cx)
        }
    }

    fn fetch_audio(&mut self, song: Song, cx: &mut Context<Self>) {
        if self.api.offline {
            return self.resume_at = 44_000;
        }
        self.loading = true;
        let (a, seq, level) = (self.api.clone(), self.seq, self.level);
        self.run(cx, async move { a.fetch(song.id, level).await }, move |t, r, cx| {
            if t.seq != seq {
                return;
            }
            t.loading = false;
            match r {
                Ok(track) => {
                    let at = if t.mode == Mode::Room { t.position() } else { std::mem::take(&mut t.resume_at) };
                    t.ready = true;
                    t.track = Some((song.id, track.clone()));
                    t.revolume(cx);
                    t.audio.load(track, at, t.mode == Mode::Room, t.playing);
                    t.learn_loud(cx)
                }
                Err(e) => {
                    t.risk_song = matches!(e, Error::Risk(1..));
                    if t.mode == Mode::Solo {
                        t.playing = false
                    }
                    // 取不到就回房间；等用户答复风险提示时先留着，同意后还要接着放
                    if t.cutting_in() && !t.risk_song { t.rejoin(0, true, cx) }
                    t.fail(e, cx)
                }
            }
        });
    }

    fn next_idx(&self) -> Option<usize> {
        let n = self.queue.len();
        match self.repeat {
            _ if n == 0 => None,
            _ if self.drift.on => (self.idx + 1 < n).then_some(self.idx + 1),
            _ if self.ups > 0 && self.idx + 1 < n => Some(self.idx + 1),
            Repeat::Shuffle if n > 1 => Some((self.idx + 1 + self.dice as usize % (n - 1)) % n),
            _ => Some((self.idx + 1) % n),
        }
    }

    /// 当前这首放稳后，提前取好下一首。只取一首；待播变化时换成新的第一首。
    fn preload(&mut self, cx: &mut Context<Self>) {
        // 这一首下完了再取下一首，不和它抢网速
        if self.api.offline || !self.playing || self.fetching() || self.position() < 5000 || self.track.as_ref().is_some_and(|t| !t.1.done()) {
            return;
        }
        let in_room = self.mode == Mode::Room;
        // 快放完时核对一次待播，别人可能刚推歌或顶歌
        if let Some((id, biz)) = self.room.as_ref().filter(|_| in_room).and_then(|r| {
            let t = r.now.as_ref()?;
            (t.total_ms > 0 && t.position(Instant::now()) + 15_000 > t.total_ms && t.biz_id != self.checked_for).then(|| (r.id.clone(), t.biz_id))
        }) {
            self.checked_for = biz;
            let (a, epoch, want) = (self.api.clone(), self.epoch, self.queue_want());
            self.run(cx, async move { a.queue(&id, want).await }, move |t, q, _| {
                if t.epoch == epoch {
                    t.set_queue(q)
                }
            });
        }
        let next = if in_room {
            self.room.as_ref().and_then(|r| r.upcoming().next()).map(|p| p.song_id)
        } else if self.cutting_in() {
            // 放完要接房间的歌，快结束时才取，免得白取中途换掉的
            let near = self.now().is_some_and(|s| self.position() + 20_000 > s.ms);
            self.room_song.as_ref().filter(|_| near).map(|s| s.id)
        } else if self.repeat == Repeat::One && self.ups == 0 && !self.drift.on {
            None
        } else {
            self.next_idx().and_then(|i| self.queue.get(i)).map(|s| s.id)
        };
        let Some(id) = next.filter(|i| self.ahead != Some((*i, self.level)) && self.now().map(|s| s.id) != Some(*i)) else { return };
        let want = Some((id, self.level));
        (self.ahead, self.ahead_track) = (want, None);
        let (a, level) = (self.api.clone(), self.level);
        let fut = async move {
            let song = if in_room { a.songs(&[id]).await.ok().and_then(|s| s.into_iter().next()) } else { None };
            // 失败不提示，真正放到时再取
            (song, a.fetch(id, level).await.ok())
        };
        self.run(cx, fut, move |t, (s, track), _| {
            if t.ahead == want {
                t.ahead_track = track
            }
            if s.is_some() {
                t.ahead_song = s
            }
        });
    }

    /// 人在房间，正插着放一首自己挑的歌：没有暂停，只有停止，放完也回房间
    pub(super) fn cutting_in(&self) -> bool {
        self.mode == Mode::Solo && self.room.is_some()
    }
    /// 播放键的图标和提示，坞、小窗、桌面歌词共用
    pub(super) fn main_key(&self) -> (&'static str, &'static str) {
        if self.cutting_in() {
            return ("stop*", tr("停止，回到房间的歌"));
        }
        let icon = if self.playing && self.now().is_some() { "pause" } else { "play" };
        (icon, match (self.mode == Mode::Solo, self.playing) {
            (true, true) => tr("暂停"),
            (true, false) => tr("播放"),
            (false, true) => tr("只暂停我的声音"),
            (false, false) => tr("听房间的声音"),
        })
    }
    /// 不再放自己挑的歌，换回房间的。`at` 是自己听到哪儿，离开房间后还能接上；`hear` 为要不要出声
    pub(super) fn rejoin(&mut self, at: u64, hear: bool, cx: &mut Context<Self>) {
        self.resume_at = at;
        self.unstash();
        self.mode = Mode::Room;
        (self.playing, self.loading) = (hear, false);
        self.sync_song(cx);
        // 自己听的那一页没有歌可看了
        if self.page == Page::Player { self.go(Page::Room, cx) }
        cx.notify()
    }

    /// 把试听前自己的队列放回来
    fn unstash(&mut self) {
        if let Some(k) = self.stash.take() {
            (self.queue, self.idx, self.resume_at, self.ups, self.follow, self.tail) = (k.queue, k.idx, k.at, k.ups, k.follow, k.tail)
        }
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.cutting_in() {
            return self.rejoin(self.position(), true, cx);
        }
        let Some(song) = self.now().cloned() else { return self.tell(tr("先选一首歌"), cx) };
        self.playing = !self.playing;
        if self.mode == Mode::Room {
            // 房间一直在走，恢复时重新对准进度
            self.hush();
            self.seq += 1;
            self.loading = false;
            if self.playing {
                self.fetch_audio(song, cx)
            }
        } else if self.playing && !self.ready {
            // 正在取的那次作废，避免同时放两遍
            self.seq += 1;
            self.fetch_audio(song, cx)
        } else {
            self.audio.pause(!self.playing)
        }
        cx.notify()
    }

    /// 放用户挑的歌。人在房间时也直接放，见 `cutting_in`
    pub fn want(&mut self, songs: Vec<Song>, at: usize, cx: &mut Context<Self>) {
        self.want_all(songs, at, vec![], cx)
    }
    /// `rest` 为同一个歌单里还没取到的歌，放起来后在后台补上
    pub fn want_all(&mut self, songs: Vec<Song>, at: usize, rest: Vec<u64>, cx: &mut Context<Self>) {
        let tail = self.tail_of(songs.first().map(|s| s.id), songs.len());
        if self.room.is_some() {
            // 在房间里只试听这一首；自己的队列先收着，停下时还原
            let Some(song) = songs.into_iter().nth(at) else { return };
            if song.dead {
                return self.tell(tr("这首歌暂时没有音源"), cx);
            }
            if self.stash.is_none() {
                let at = if self.mode == Mode::Solo { self.position() } else { self.resume_at };
                self.stash = Some(Stash { queue: std::mem::take(&mut self.queue), idx: self.idx, at, ups: self.ups, follow: std::mem::take(&mut self.follow), tail: self.tail.take() })
            }
            return self.play_list(vec![song], 0, cx);
        }
        self.play_list(songs, at, cx);
        (self.follow, self.tail) = (rest, tail)
    }
    pub fn play_list(&mut self, songs: Vec<Song>, at: usize, cx: &mut Context<Self>) {
        let want = songs.get(at).map(|s| s.id);
        (self.wiped, self.ups, self.aside_n) = (None, 0, 60);
        self.follow.clear();
        self.tail = None;
        self.drift.reset(false);
        self.queue = songs.into_iter().filter(|s| !s.dead).collect();
        let Some(i) = self.queue.iter().position(|s| Some(s.id) == want).or((!self.queue.is_empty()).then_some(0)) else {
            return self.tell(tr("这些歌暂时没有音源"), cx);
        };
        self.play_at(i, cx)
    }
    pub fn play_at(&mut self, i: usize, cx: &mut Context<Self>) {
        self.mode = Mode::Solo;
        // 轮到指定的那首就少一首；跳到别处则不再算数
        self.ups = if i == self.idx { self.ups } else if i == self.idx + 1 { self.ups.saturating_sub(1) } else { 0 };
        self.idx = i;
        self.resume_at = 0;
        self.dice = rand::random();
        self.playing = true;
        self.sync_song(cx);
        cx.notify()
    }
    /// 自己听时跳到某处；房间的进度大家共用，不能跳
    pub fn jump(&mut self, at: u64, cx: &mut Context<Self>) {
        if self.mode == Mode::Solo {
            if self.ready { self.audio.seek(at) } else { self.resume_at = at }
            self.peek = None;
            cx.notify()
        }
    }
    pub fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        if by < 0 {
            self.ups = 0
        }
        if self.drifting() {
            return self.drift_step(by, cx);
        }
        let Some(next) = self.next_idx() else { return };
        let i = if by > 0 || self.repeat == Repeat::Shuffle { next } else { (self.idx + self.queue.len() - 1) % self.queue.len() };
        self.play_at(i, cx)
    }
    /// 下一首按钮：自己听时换歌，房间里是请求切歌
    pub(super) fn onward(&mut self, cx: &mut Context<Self>) {
        if self.mode == Mode::Solo { self.step(1, cx) } else { self.on_current(Op::Skip, cx) }
    }
    pub(super) fn onward_label(&self) -> &'static str {
        if self.mode == Mode::Solo { tr("下一首") } else { tr("请求切歌") }
    }
    pub fn to_room(&mut self, cx: &mut Context<Self>) {
        if self.mode == Mode::Solo {
            self.rejoin(self.position(), self.playing, cx)
        }
        self.go(Page::Room, cx)
    }
    /// 去一起听页。自己正在放歌时只是看看，不打断
    pub fn see_room(&mut self, cx: &mut Context<Self>) {
        if self.room.is_some() && !(self.mode == Mode::Solo && self.playing) { self.to_room(cx) } else { self.go(Page::Room, cx) }
    }
    /// 开房时的第一首：选过的，或正在放的，或今天的第一首推荐
    pub fn opening(&self) -> Option<Song> {
        self.seed.clone().or_else(|| self.now().filter(|s| !s.dead).cloned()).or_else(|| self.daily.iter().find(|s| !s.dead).cloned())
    }

    pub(super) fn load_extra(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.now().map(|s| s.id).filter(|i| *i != self.extra_for) else { return };
        self.extra_for = id;
        self.similar.clear();
        // 正单独看着别的歌的评论，收起时再取
        if self.note_of.is_some() { self.notes_kept = Notes::default() } else { self.load_notes(id, false, cx) }
        let a = self.api.clone();
        self.run(cx, async move { a.similar(id).await }, move |t, s, _| {
            if t.extra_for == id {
                t.similar = s.unwrap_or_default()
            }
        });
    }

    /// 点红心。取消喜欢容易误点，先问一句
    pub fn like(&mut self, song: &Song, cx: &mut Context<Self>) {
        if self.likes.contains(&song.id) {
            self.unlike = Some(song.clone());
            self.dialog = Some(Dialog::Unlike);
            return cx.notify();
        }
        self.set_like(song.clone(), cx)
    }
    /// 给房间正在放的歌点了红心，同步成房间动态。不成也不打扰，红心已经点上了
    fn heart_in_room(&mut self, song: u64, cx: &mut Context<Self>) {
        let now = self.room.as_ref().filter(|_| self.mode == Mode::Room).and_then(|r| r.now.as_ref().filter(|n| n.song_id == song).map(|n| (r.id.clone(), n.biz_id)));
        // 同一次播放只说一遍，反复点不刷屏
        let Some((id, biz)) = now.filter(|n| self.hearted != n.1) else { return };
        self.hearted = biz;
        let a = self.api.clone();
        self.run(cx, async move { a.tell_heart(&id, song, biz).await }, |t, r, cx| if r.is_ok() && t.room.is_some() { t.refresh_talk(cx) })
    }
    pub(super) fn set_like(&mut self, song: Song, cx: &mut Context<Self>) {
        let id = song.id;
        let key = format!("like{id}");
        if !self.busy.insert(key.clone()) {
            return;
        }
        let on = !self.likes.contains(&id);
        let a = self.api.clone();
        self.run(cx, async move { a.like(id, on).await }, move |t, r, cx| {
            t.busy.remove(&key);
            match r {
                Ok(()) => {
                    // 主页里的歌和首数跟着变
                    t.love_changed(&song, on);
                    if on {
                        t.heart_in_room(id, cx);
                        t.likes.insert(id);
                    } else {
                        t.likes.remove(&id);
                    }
                    if let Some(c) = t.own.first_mut() {
                        c.note = super::browse::bump(&c.note, if on { 1 } else { -1 })
                    }
                    t.tell(if on { tr("已加入喜欢") } else { tr("已取消喜欢") }, cx)
                }
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }

    // —— 房间 ——

    pub fn find_room(&mut self, cx: &mut Context<Self>) {
        if self.entry.busy() || self.busy.contains("create") || self.busy.contains("leave") { return; }
        let (epoch, seq) = (self.epoch, self.entry.seq);
        let a = self.api.clone();
        let quietly = self.room_checked;
        self.run(cx, async move { a.room().await }, move |t, r, cx| {
            if epoch != t.epoch || seq != t.entry.seq || t.entry.busy() || t.busy.contains("create") { return; }
            t.room_checked = true;
            match r {
                Ok(Some(r)) if t.room.as_ref().map(|x| &x.id) != Some(&r.id) => t.enter(r, cx),
                Ok(_) => {}
                // 暂停请求期间会反复来看，不重复提示
                Err(Error::Risk(_)) if t.toast.is_some() || quietly => {}
                Err(e) => t.fail(e, cx),
            }
        });
    }

    /// 用户主动开房或加入成功，才从自己听切到现场。
    pub(super) fn listen_in(&mut self, room: Room, cx: &mut Context<Self>) {
        if self.mode == Mode::Solo {
            self.resume_at = self.position();
            self.unstash()
        }
        self.seq += 1;
        self.hush();
        self.loading = false;
        self.mode = Mode::Room;
        self.playing = !quiet();
        self.enter(room, cx)
    }
    /// 接管房间。默认不出声，由用户点播放。
    pub(super) fn enter(&mut self, r: Room, cx: &mut Context<Self>) {
        self.entry.next(Phase::Idle);
        self.matched_with = None;
        self.entry_note.clear();
        if self.dialog == Some(Dialog::ScanInvite) { self.dialog = None; }
        self.epoch += 1;
        self.forget_past();
        self.lit.clear();
        (self.talked, self.person) = (None, None);
        self.end_drift();
        // 自己没在放歌就转到房间
        if self.mode == Mode::Solo && !self.playing {
            self.resume_at = self.position();
            self.unstash();
            self.mode = Mode::Room;
            self.seq += 1;
            self.hush()
        }
        let tl = r.now.clone();
        self.room = Some(r);
        self.room_song = None;
        self.pull_song(tl, cx);
        self.refresh_room(cx);
        self.pace = Pace::default();
        self.beat_at = Instant::now() + Duration::from_secs(4);
        let (a, epoch, uid) = (self.api.clone(), self.epoch, self.api.me);
        let id = self.room.as_ref().unwrap().id.clone();
        (self.look, self.beaten, self.live) = (None, Instant::now(), None);
        let chat_id = self.room.as_ref().unwrap().chat_id.clone();
        if !self.api.offline && !chat_id.is_empty() {
            let mut feed = live::feed(self.api.clone(), chat_id);
            self.live = Some(cx.spawn(async move |this, cx| {
                while let Some(l) = feed.rx.recv().await {
                    if this.update(cx, |t, cx| t.on_live(l, cx)).is_err() {
                        return;
                    }
                }
            }));
        }
        cx.spawn(async move |this, cx| {
            let mut n = 0u32;
            loop {
                cx.background_executor().timer(Duration::from_millis(200)).await;
                match this.update(cx, |t, cx| {
                    (t.epoch == epoch && t.api.me == uid).then(|| {
                        t.look_now(cx);
                        Instant::now() >= t.beat_at
                    })
                }) {
                    Ok(Some(true)) => {}
                    Ok(Some(false)) => continue,
                    _ => return,
                }
                let r = a.heartbeat(&id).await;
                n += 1;
                let go_on = this.update(cx, |t, cx| {
                    if t.epoch != epoch || t.api.me != uid {
                        return false;
                    }
                    match r {
                        Ok(Some((tl, every))) => {
                            let mut fresh = false;
                            if let (Some(tl), Some(room)) = (tl, &mut t.room) {
                                let changed = room.apply(tl.clone());
                                fresh = changed;
                                if changed {
                                    t.pull_song(Some(tl), cx);
                                }
                                if changed || n % 6 == 0 {
                                    t.refresh_room(cx)
                                } else if n % 2 == 0 {
                                    t.refresh_talk(cx)
                                }
                            }
                            let now = Instant::now();
                            (t.beaten, t.every) = (now, every);
                            t.beat_at = now + t.pace.next(every, t.room.as_ref().and_then(|r| r.now.as_ref()), fresh, now);
                            true
                        }
                        Ok(None) => {
                            t.drop_room(cx);
                            t.tell(tr("这间房已经结束了"), cx);
                            false
                        }
                        // 断网时保留画面，放慢重试
                        Err(e) => {
                            t.beat_at = Instant::now() + Duration::from_secs(12);
                            if e == Error::Login { t.fail(e, cx); false } else { true }
                        }
                    }
                });
                if !matches!(go_on, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    fn on_live(&mut self, l: Live, cx: &mut Context<Self>) {
        let now = Instant::now();
        match l {
            // 刚接上：补查一次，以免漏掉连接前的变化
            Live::On => self.beat_at = now,
            // 断开期间靠定时查询
            Live::Off(_) => {}
            Live::Talk => self.look_soon(false),
            Live::Push(kind, v) => {
                let Some(room) = &mut self.room else { return };
                let got = room.push(kind, &v, now);
                let tl = room.now.clone();
                if got.song {
                    // 已经知道换了歌，不必再加急查询；定时查询仍按原间隔，保持在线
                    let next = self.pace.next(self.every, tl.as_ref(), true, now);
                    self.beat_at = (now + next).min(self.beaten + self.every);
                    self.pull_song(tl, cx);
                }
                if got.song || got.people || got.queue {
                    self.look_soon(got.song || got.people)
                }
                cx.notify()
            }
        }
    }

    /// 稍等一下再查，把连着来的几条合并；聊天热闹时最多每 4 秒查一次。
    fn look_soon(&mut self, whole: bool) {
        let at = (Instant::now() + Duration::from_millis(400)).max(self.looked + Duration::from_secs(4));
        self.look = Some(self.look.map_or((at, whole), |(t, w)| (t.min(at), w || whole)))
    }
    fn look_now(&mut self, cx: &mut Context<Self>) {
        if let Some((_, whole)) = self.look.take_if(|(t, _)| Instant::now() >= *t) {
            self.looked = Instant::now();
            if whole { self.refresh_room(cx) } else { self.refresh_talk(cx) }
        }
    }

    pub(super) fn drop_room(&mut self, cx: &mut Context<Self>) {
        self.epoch += 1;
        self.matched_with = None;
        self.toast.take_if(|(s, _)| s == tr("已加入房间"));
        (self.live, self.look) = (None, None);
        self.room = None;
        self.room_song = None;
        // 换了房间可以再请同一个人
        self.busy.retain(|k| !k.starts_with("inv"));
        self.forget_past();
        self.lit.clear();
        (self.talked, self.person, self.smiling) = (None, None, false);
        self.dialog = None;
        self.drawer = false;
        if let Some(k) = self.stash.take() {
            // 正在试听的接着放，插进自己原来的队列里
            let song = self.queue.get(self.idx).cloned();
            (self.queue, self.idx, self.ups, self.follow, self.tail) = (k.queue, k.idx, 0, k.follow, k.tail);
            if let Some(s) = song {
                self.idx = (k.idx + 1).min(self.queue.len());
                self.queue.insert(self.idx, s)
            }
        }
        if self.mode == Mode::Room {
            self.playing = false;
            if !self.queue.is_empty() {
                self.mode = Mode::Solo
            }
            self.sync_song(cx)
        }
        cx.notify()
    }

    /// 换了推荐时查一次我点过赞没有；查不到就当没有
    fn ask_lit(&self, biz: u64, cx: &mut Context<Self>) {
        let Some(id) = self.room.as_ref().map(|r| r.id.clone()).filter(|_| !self.lit.contains(&biz)) else { return };
        let (a, epoch) = (self.api.clone(), self.epoch);
        self.run(cx, async move { a.my_light(&id, biz).await }, move |t, r, _| {
            let (Ok((mine, n)), true) = (r, t.epoch == epoch) else { return };
            if mine {
                t.lit.insert(biz);
            }
            // 推送来的新歌不带点赞数
            if let Some(now) = t.room.as_mut().and_then(|r| r.now.as_mut()).filter(|now| now.biz_id == biz) {
                now.lit = now.lit.max(n)
            }
        })
    }
    fn pull_song(&mut self, tl: Option<Timeline>, cx: &mut Context<Self>) {
        let Some(tl) = tl else { return };
        self.ask_lit(tl.biz_id, cx);
        // 已提前取好资料：直接换歌
        if let Some(s) = self.ahead_song.take_if(|s| s.id == tl.song_id) {
            self.room_song = Some(s);
            if self.mode == Mode::Room {
                self.sync_song(cx)
            }
            return;
        }
        let (a, epoch) = (self.api.clone(), self.epoch);
        self.run(cx, async move { a.songs(&[tl.song_id]).await }, move |t, r, cx| {
            let still = t.epoch == epoch && t.room.as_ref().and_then(|r| r.now.as_ref()).is_some_and(|n| n.biz_id == tl.biz_id);
            if let (true, Some(s)) = (still, r.ok().and_then(|s| s.into_iter().next())) {
                t.room_song = Some(s);
                if t.mode == Mode::Room {
                    t.sync_song(cx)
                }
            }
        });
    }

    pub fn refresh_room(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.room.as_ref().map(|r| r.id.clone()) else { return };
        let (a, epoch, want) = (self.api.clone(), self.epoch, self.queue_want());
        let fut = async move { (a.queue(&id, want).await, a.members(&id).await, a.talks(&id, "").await, a.played(&id).await, a.room().await) };
        self.run(cx, fut, move |t, (q, m, c, p, snap), cx| {
            if t.epoch != epoch {
                return;
            }
            t.set_queue(q);
            t.set_played(p);
            let Some(room) = &mut t.room else { return };
            if let Ok(m) = m {
                room.members = m;
            }
            if let Ok(Some(s)) = snap {
                if s.id == room.id {
                    room.online = s.online;
                    room.tags = s.tags;
                }
            }
            t.set_talks(c, cx);
            t.check_person(cx)
        });
    }

    /// 只看队列和聊天，比整体刷新少三次请求
    fn refresh_talk(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.room.as_ref().map(|r| r.id.clone()) else { return };
        let (a, epoch, want) = (self.api.clone(), self.epoch, self.queue_want());
        self.run(cx, async move { (a.queue(&id, want).await, a.talks(&id, "").await) }, move |t, (q, c), cx| {
            if t.epoch == epoch {
                t.set_queue(q);
                t.set_talks(c, cx)
            }
        });
    }
    /// 有新消息时滚到底；正往前翻着就不动，除非是自己发的
    fn set_talks(&mut self, c: Res<(Vec<Talk>, Option<String>)>, cx: &mut Context<Self>) {
        let Ok((c, at)) = c else { return };
        // 进房时已有的不提醒
        let (last, me) = (c.last().map_or(0, |t| t.time), self.api.me);
        if let Some(from) = self.talked.replace(last) {
            if let Some(t) = c.iter().rev().find(|t| t.time > from && !t.event && t.uid != me && mentions(&t.text, self.my_name())) {
                let (who, words) = (t.who.clone(), Self::brief(t));
                let face = self.room.as_ref().and_then(|r| r.members.iter().find(|m| m.uid == t.uid)).map(|m| m.avatar.clone()).unwrap_or_default();
                self.alert(&who, &face, words, Go::Room, cx)
            }
        }
        if c.last() != self.talks.last() {
            if self.at_chat_end() || c.last().is_some_and(|t| t.uid == me) {
                self.chat_scroll.scroll_to_bottom()
            } else {
                self.past.unseen = true
            }
        }
        self.keep_talks(c, at)
    }

    pub(super) fn read_invite(&mut self, words: String, cx: &mut Context<Self>) {
        if self.entry.busy() { return; }
        self.entry_note.clear();
        self.invite_in = None;
        cx.notify();
        if words.is_empty() {
            return;
        }
        let i = match Invite::find(&words) {
            Ok(i) => i,
            Err(e) => return self.invite_in = Some(Err(e.into())),
        };
        let (a, link, seq) = (self.api.clone(), self.link.clone(), self.entry.seq);
        let ask = i.clone();
        self.run(cx, async move { a.peek(&ask).await }, move |t, r, cx| {
            // 期间改了内容就不再采用
            if t.entry.seq != seq || Invite::find(&link.read(cx).value()).as_ref() != Ok(&i) {
                return;
            }
            t.invite_in = Some(match r {
                Ok(p) if p.open => {
                    t.join_until = Instant::now() + Duration::from_secs(180);
                    Ok((i, p))
                }
                Ok(_) => Err(tr(super::entry::GONE).into()),
                Err(e) => Err(e.to_string()),
            })
        });
    }

    pub fn create_room(&mut self, cx: &mut Context<Self>) {
        if self.entry.busy() || self.room.is_some() { return; }
        let Some(song) = self.opening() else { return self.tell(tr("先选第一首歌"), cx) };
        if !self.busy.insert("create".into()) {
            return;
        }
        let (a, private) = (self.api.clone(), !self.open_room);
        // 先核对：账号可能已在别处进了房间，不能把它带离
        let fut = async move {
            match a.room().await? {
                Some(r) => Ok((r, true)),
                None => a.create_room(song.id, private).await.map(|r| (r, false)),
            }
        };
        self.run(cx, fut, |t, r, cx| {
            t.busy.remove("create");
            match r {
                Ok((r, old)) => {
                    t.open_room = false;
                    t.seed = None;
                    // 已经在别的房间里时只是接上，不打断自己放的歌
                    if old { t.enter(r, cx) } else { t.listen_in(r, cx) }
                    t.tell(if old { tr("你已经在一间房里，已为你接上") } else { tr("房间开好了，邀请朋友来听吧") }, cx)
                }
                Err(e @ Error::Unknown(_)) => {
                    t.tell(tf!("{}，正在核对是否已开房", e), cx);
                    t.find_room(cx)
                }
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }

    pub fn leave_room(&mut self, cx: &mut Context<Self>) {
        if self.entry.busy() { return; }
        let Some(id) = self.room.as_ref().map(|r| r.id.clone()) else { return };
        if !self.busy.insert("leave".into()) {
            return;
        }
        // 正在听房间才转成自己的队列；自己在听别的就不动
        let hear = self.mode == Mode::Room;
        let then_drift = self.dialog == Some(Dialog::LeaveToDrift);
        let now = self.room.as_ref().and_then(|r| r.now.as_ref()).filter(|_| hear).map(|n| (n.song_id, n.biz_id));
        let a = self.api.clone();
        self.run(cx, async move { a.leave_with_songs(&id, now).await }, move |t, r, cx| {
            t.busy.remove("leave");
            match r {
                Ok(songs) => {
                    let mut kept = false;
                    if let (Mode::Room, Some((songs, at)), Some(cur)) = (t.mode, songs, t.room_song.clone()) {
                        t.resume_at = t.position();
                        t.queue = songs;
                        t.ups = 0;
                        t.follow.clear();
                        t.tail = None;
                        t.drift.reset(false);
                        // 离开途中可能刚好换了歌，以正在放的为准
                        t.idx = if t.queue.get(at).is_some_and(|s| s.id == cur.id) { at } else { t.queue.iter().rposition(|s| s.id == cur.id).unwrap_or_else(|| { t.queue.insert(at, cur); at }) };
                        t.mode = Mode::Solo;
                        kept = true
                    }
                    t.drop_room(cx);
                    if then_drift {
                        t.tell(tr("已离开房间，正在取歌"), cx);
                        return if t.drift.asked { t.start_heart(cx) } else { t.start_drift(cx) };
                    }
                    t.tell(if kept { tr("已离开房间，接着放你自己的队列") } else { tr("已离开房间") }, cx)
                }
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }

    /// 房内歌曲操作，推歌走 `push`。结果不明时重新读取再告诉用户，不自动重发。
    pub fn operate(&mut self, op: Op, song: u64, biz: u64, cx: &mut Context<Self>) {
        let Some(id) = self.room.as_ref().map(|r| r.id.clone()) else { return self.tell(tr("先开一间房，再把歌推给大家"), cx) };
        let key = format!("op{}-{song}-{biz}", op as u8);
        if !self.busy.insert(key.clone()) {
            return;
        }
        let a = self.api.clone();
        let fut = async move { a.operate(&id, op, song, biz).await };
        self.run(cx, fut, move |t, r, cx| {
            t.busy.remove(&key);
            match r {
                Ok(m) => {
                    let m = match op {
                        Op::Push => tr("已推进房间"),
                        Op::Up => tr("顶了一下"),
                        Op::Light => tr("已给这首歌点赞"),
                        Op::Remove => tr("已撤回"),
                        Op::Skip if m.is_empty() => tr("已请求切歌"),
                        Op::Skip => &m,
                    };
                    if op == Op::Light {
                        t.lit.insert(biz);
                        if let Some(n) = t.room.as_mut().and_then(|r| r.now.as_mut()).filter(|n| n.biz_id == biz) {
                            n.lit += 1
                        }
                    }
                    t.tell(m.to_string(), cx);
                    if op == Op::Skip {
                        // 先查进度；读到新歌后会刷新列表，不让列表请求排在前面
                        t.pace.skipped();
                        t.beat_at = Instant::now() + Pace::AFTER_SKIP
                    } else {
                        t.refresh_room(cx)
                    }
                }
                Err(e) => {
                    t.fail(e, cx);
                    t.refresh_room(cx)
                }
            }
        });
        cx.notify()
    }
    pub fn in_queue(&self, song: u64) -> bool {
        self.room.as_ref().is_some_and(|r| r.upcoming().any(|p| p.song_id == song && p.by_uid == self.api.me))
    }
    fn find_picks(&mut self, word: String, cx: &mut Context<Self>) {
        self.picks.clear();
        if word.is_empty() {
            return cx.notify();
        }
        self.pick_busy = true;
        let a = self.api.clone();
        self.run(cx, async move { a.search_songs(&word).await }, |t, r, cx| {
            t.pick_busy = false;
            match r {
                Ok(s) => t.picks = s.into_iter().filter(|s| !s.dead).take(12).collect(),
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }
    /// 开房页搜第一首歌；空词回到今天的推荐
    fn find_seeds(&mut self, word: String, cx: &mut Context<Self>) {
        self.seed_at = 0;
        cx.notify();
        if word.is_empty() {
            (self.seeds, self.seed_busy) = (None, false);
            return;
        }
        (self.seeds, self.seed_busy) = (Some(vec![]), true);
        let (a, ask) = (self.api.clone(), word.clone());
        self.run(cx, async move { a.search_songs(&ask).await }, move |t, r, cx| {
            // 期间改过内容就不再采用
            if t.seed_in.read(cx).value().trim() != word {
                return;
            }
            t.seed_busy = false;
            match r {
                Ok(s) => t.seeds = Some(s.into_iter().filter(|s| !s.dead).collect()),
                Err(e) => {
                    t.seeds = None;
                    t.fail(e, cx)
                }
            }
        })
    }
    pub fn choose(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(sel) = &mut self.sel else { return };
        if !sel.remove(&id) {
            if sel.len() >= 5 {
                return self.tell(tr("一次最多推 5 首"), cx);
            }
            sel.insert(id);
        }
        cx.notify()
    }
    /// 选好的几首一起交给待推送
    pub fn push_many(&mut self, cx: &mut Context<Self>) {
        let Some(sel) = self.sel.take_if(|s| !s.is_empty()) else { return };
        let songs = self.list.as_ref().map_or(vec![], |l| l.songs.iter().filter(|s| sel.contains(&s.id)).cloned().collect());
        self.push_all(songs, cx)
    }
    /// 对正在播放的推荐操作
    pub fn on_current(&mut self, op: Op, cx: &mut Context<Self>) {
        match self.room.as_ref().and_then(|r| r.now.as_ref()).map(|n| (n.song_id, n.biz_id)) {
            Some((s, b)) => self.operate(op, s, b, cx),
            None => self.tell(tr("房间里还没有歌在放"), cx),
        }
    }
    pub fn on_pick(&mut self, op: Op, p: &Pick, cx: &mut Context<Self>) {
        self.operate(op, p.song_id, p.biz_id, cx)
    }

    pub(super) fn take(input: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>, max: usize) -> Option<String> {
        let v = input.read(cx).value().trim().to_string();
        if v.is_empty() || v.encode_utf16().count() > max {
            return None;
        }
        input.update(cx, |s, cx| s.set_value("", window, cx));
        Some(v)
    }
    pub(super) fn give_back(input: &Entity<InputState>, text: String, window: AnyWindowHandle, cx: &mut Context<Self>) {
        let input = input.clone();
        cx.defer(move |cx| {
            window.update(cx, |_, w, cx| input.update(cx, |s, cx| if s.value().is_empty() { s.set_value(text, w, cx) })).ok();
        });
    }

    pub fn send_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, chat)) = self.room.as_ref().map(|r| (r.id.clone(), r.chat_id.clone())) else { return };
        self.say.update(cx, |s, cx| s.focus(window, cx));
        if self.has_draft(true) {
            self.send_draft(true, cx);
            if self.say.read(cx).value().trim().is_empty() { return }
        }
        let Some(msg) = Self::take(&self.say, window, cx, 100) else { return self.tell(tr("消息要在 1 到 100 字之间"), cx) };
        let (a, back, win) = (self.api.clone(), msg.clone(), window.window_handle());
        self.run(cx, async move { a.say(&id, &chat, &msg, None).await }, move |t, r, cx| {
            if let Err(e) = r {
                Self::give_back(&t.say, back, win, cx);
                t.fail(e, cx)
            }
            t.refresh_room(cx)
        })
    }

    // —— 私信 ——

    pub fn send_dm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(uid) = self.peer.as_ref().map(|p| p.uid) else { return };
        self.dm.update(cx, |s, cx| s.focus(window, cx));
        if self.has_draft(false) {
            self.send_draft(false, cx);
            if self.dm.read(cx).value().trim().is_empty() { return }
        }
        let Some(msg) = Self::take(&self.dm, window, cx, 500) else { return self.tell(tr("消息要在 1 到 500 字之间"), cx) };
        let (a, back, win) = (self.api.clone(), msg.clone(), window.window_handle());
        self.run(cx, async move { a.send_private(uid, &msg).await }, move |t, r, cx| {
            if let Err(e) = r {
                Self::give_back(&t.dm, back, win, cx);
                t.fail(e, cx)
            }
            t.load_history(cx)
        })
    }
    pub fn invite(&mut self, c: &Chat, cx: &mut Context<Self>) {
        let Some(room) = self.room.clone() else { return };
        let key = format!("inv{}", c.uid);
        if !self.busy.insert(key.clone()) {
            return;
        }
        let (a, uid, who) = (self.api.clone(), c.uid, c.who.clone());
        self.run(cx, async move { a.invite(&room, uid).await }, move |t, r, cx| {
            match r {
                Ok(true) => t.tell(tf!("邀请已发给{}", who), cx),
                Ok(false) => t.tell(tf!("邀请卡片没能发出，已把链接发给{}", who), cx),
                Err(e) => {
                    t.busy.remove(&key);
                    t.fail(e, cx)
                }
            }
            if t.peer.as_ref().is_some_and(|p| p.uid == uid) { t.load_history(cx) }
        });
        cx.notify()
    }

    // —— 浏览 ——

    pub fn search_for(&mut self, word: String, window: &mut Window, cx: &mut Context<Self>) {
        self.kw.update(cx, |s, cx| s.set_value(word.clone(), window, cx));
        self.search(word, cx)
    }
    /// 歌单继续往下：先显示已取到的，不够再取 200 首
    // —— 账号 ——

    /// 内容真的显示出来后才清未读
    pub(super) fn mark_read(&mut self, uid: u64, cx: &mut Context<Self>) {
        if !self.active || !self.chats.iter().any(|c| c.uid == uid && c.unread > 0) || !self.busy.insert(format!("read{uid}")) {
            return;
        }
        let a = self.api.clone();
        self.run(cx, async move { a.read_chat(uid).await }, move |t, r, _| {
            t.busy.remove(&format!("read{uid}"));
            if let (Ok(()), Some(c)) = (r, t.chats.iter_mut().find(|c| c.uid == uid)) {
                c.unread = 0;
                t.unpost(uid)
            }
        })
    }

    pub fn switch(&mut self, slot: &str, cx: &mut Context<Self>) {
        let Some(acc) = self.accounts.iter().find(|(s, _)| s == slot).map(|(_, a)| a.clone()) else { return };
        if self.acc.as_ref().is_some_and(|a| a.uid == acc.uid) {
            return self.go(Page::Room, cx);
        }
        self.save(cx);
        self.clear_account(cx);
        self.api = if self.api.offline { Api::demo() } else { Api::new(Some(&acc)) };
        self.acc = Some(acc);
        self.page = Page::Room;
        self.restore_queue(cx);
        self.boot(cx);
        cx.notify()
    }
    /// 放下当前账号的一切：停声音、出房间、清掉显示的内容
    pub(super) fn clear_account(&mut self, cx: &mut Context<Self>) {
        self.end_count(cx);
        (self.report_bad, self.report_ok) = Default::default();
        self.abandon_entry();
        self.entry.cancelled();
        (self.notice, self.notice_on, self.news_at) = (None, false, None);
        // 上一个账号的通知不能留着，回复会发错人
        if let Some(d) = &self.desk { d.unnote(None) }
        self.queue.clear();
        self.drop_room(cx);
        self.playing = false;
        self.seq += 1;
        self.hush();
        (self.queue, self.idx, self.mode, self.room_checked) = (vec![], 0, Mode::Room, false);
        (self.daily, self.recs, self.tops, self.own, self.saved, self.chats) = Default::default();
        (self.history, self.peer, self.list, self.seed) = Default::default();
        (self.open_room, self.lobby, self.invite_in, self.switching) = Default::default();
        self.join_until = Instant::now();
        (self.seeds, self.seed_at, self.seed_busy, self.stickers) = Default::default();
        self.rematch = None;
        self.guests.reset();
        self.drop_media(cx);
        self.online = Default::default();
        (self.chats_known, self.unsent, self.dms) = (false, vec![], Default::default());
        self.likes.clear();
        (self.who, self.me_info, self.love, self.unfollow, self.booted) = Default::default();
        (self.picks, self.sel, self.stash, self.wait) = Default::default();
        self.busy.clear();
        self.avatar.clear();
        self.trail.clear();
        self.seen.clear();
        (self.albums, self.adding, self.dialog, self.stars, self.unstar) = Default::default();
        (self.tidy, self.anchor, self.wiped, self.heard) = Default::default();
        self.drift.reset(false);
        self.stop_cloud();
        (self.sleep, self.square, self.cloud, self.trace) = Default::default();
        (self.ups, self.menu) = (0, None);
        (self.follow, self.unlike, self.notes, self.extra_for) = Default::default();
        (self.note_of, self.notes_kept) = Default::default();
        self.lit.clear();
        (self.tail, self.singer) = Default::default();
        cx.notify()
    }

    pub fn start_login(&mut self, cx: &mut Context<Self>) {
        self.abandon_entry();
        self.login.seq += 1;
        let seq = self.login.seq;
        self.login.qr = None;
        self.login.note = tr("正在取二维码").into();
        cx.spawn(async move |this, cx| {
            let alive = |t: &Self| t.login.seq == seq && t.page == Page::Login;
            loop {
                let mut qr = match api::qr_new().await {
                    Ok(q) => q,
                    Err(e) => {
                        this.update(cx, |t, cx| { t.login.note = e.to_string(); cx.notify() }).ok();
                        return;
                    }
                };
                let ok = this.update(cx, |t, cx| {
                    t.login.qr = Some(qr.url.clone());
                    t.login.note = tr("等待扫码").into();
                    cx.notify();
                    alive(t)
                });
                if !matches!(ok, Ok(true)) {
                    return;
                }
                loop {
                    cx.background_executor().timer(Duration::from_millis(2500)).await;
                    if !matches!(this.update(cx, |t, _| alive(t)), Ok(true)) {
                        return;
                    }
                    let note = match qr.poll().await {
                        Ok(QrState::Waiting) | Err(Error::Unknown(_)) => tr("等待扫码").to_string(),
                        Ok(QrState::Scanned) => tr("已扫码，请在手机上确认").to_string(),
                        Ok(QrState::Expired) => break,
                        Ok(QrState::Done(acc)) => {
                            this.update(cx, |t, cx| match account::save(&acc) {
                                Ok(slot) => {
                                    t.accounts = account::list();
                                    t.acc = None;
                                    t.switch(&slot, cx)
                                }
                                Err(e) => { t.login.note = tf!("登录成功，但没能保存：{}", e); cx.notify() }
                            })
                            .ok();
                            return;
                        }
                        Err(e) => {
                            this.update(cx, |t, cx| { t.login.qr = None; t.login.note = e.to_string(); cx.notify() }).ok();
                            return;
                        }
                    };
                    this.update(cx, |t, cx| { t.login.note = note; cx.notify() }).ok();
                }
            }
        })
        .detach();
    }
}
