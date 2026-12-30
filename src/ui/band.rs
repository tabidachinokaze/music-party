//! 桌面歌词：没有底的两行字，浮在别的窗口上面。鼠标移上来才出现按钮；锁上以后鼠标直接点到下面的东西。
use crate::core::tongue::{self, tr};
use super::widgets::px;
use super::{ease::sung, look, shell::*, widgets::*};
use crate::core::{desk, lyric::{self, Line, Word}, memo};
use gpui_kit::{prelude::*, *};
use std::time::{Duration, Instant};

/// 窗口宽；字号的几档；上面一排按钮的高度
const W: f32 = 900.;
const SIZES: [f32; 6] = [22., 26., 30., 36., 42., 50.];
const KEYS: f32 = 44.;
/// 一行字能占的宽；字体
const ROOM: f32 = W - 40.;
/// 按钮和底淡入淡出用多久；解锁按钮的大小
const FADE: Duration = Duration::from_millis(140);
const OPEN: f32 = 36.;
/// 唱过的颜色、没唱到的颜色、叫法
const TINTS: [(u32, u32, &str); 5] = [(0xFFC27A, 0xFFFFFF, "灯色"), (0x7FD4F2, 0xFFFFFF, "河色"), (0xA6E3B4, 0xFFFFFF, "叶色"), (0xFFABC0, 0xFFFFFF, "粉色"), (0xFFFFFF, 0xAFC0C9, "白色")];
/// 字的深色边，什么底上都看得清
const EDGE: u32 = 0x0C1C25;

pub struct Band {
    shell: Entity<Shell>,
}
/// 慢慢出现、慢慢消失。中途反悔就从当时的样子接着走
#[derive(Default)]
struct Fade {
    on: bool,
    from: f32,
    since: Option<Instant>,
}
impl Fade {
    fn level(&self, now: Instant) -> f32 {
        let to = if self.on { 1. } else { 0. };
        let Some(t) = self.since else { return to };
        let done = (now.saturating_duration_since(t).as_secs_f32() / FADE.as_secs_f32()).min(1.);
        self.from + (to - self.from) * done
    }
    /// 真的变了才返回 true
    fn turn(&mut self, on: bool, now: Instant) -> bool {
        if self.on == on { return false }
        *self = Self { from: self.level(now), on, since: Some(now) };
        true
    }
    fn busy(&self, now: Instant) -> bool {
        self.since.is_some_and(|t| now.saturating_duration_since(t) < FADE)
    }
}
/// 播放位置隔一会儿才报一次，照着画会一顿一顿。中间按时间往前走，再慢慢往报来的位置靠
#[derive(Default)]
struct Glide(Option<Going>);
struct Going {
    /// 画到 `base` 再加 `more` 毫秒。分开记，免得小数不够用
    base: u64,
    more: f32,
    then: Instant,
    /// 上次报来的位置，和它什么时候变的
    told: u64,
    since: Instant,
}
impl Glide {
    fn at(&mut self, told: u64, moving: bool, now: Instant) -> u64 {
        let fresh = Going { base: told, more: 0., then: now, told, since: now };
        let g = match self.0.take().filter(|_| moving) {
            Some(mut g) => {
                if g.told != told { (g.told, g.since) = (told, now) }
                // 报来的位置停住了，多半在缓冲，画面也停住
                if now.saturating_duration_since(g.since) < Duration::from_millis(100) {
                    let here = g.more + now.saturating_duration_since(g.then).as_secs_f32() * 1000.;
                    let off = told as f32 - g.base as f32 - here;
                    // 差得多是跳转或换歌
                    if off.abs() > 150. { g = fresh } else { g.more = (here + off * 0.08).max(g.more) }
                } else if told.abs_diff(g.base + g.more as u64) > 150 {
                    g = fresh
                }
                g.then = now;
                // 走久了重新起算
                if g.more > 10_000. { (g.base, g.more) = (g.base + g.more as u64, g.more.fract()) }
                g
            }
            None => fresh,
        };
        let at = g.base + g.more as u64;
        self.0 = Some(g);
        at
    }
}
/// 一行字怎么上色：整行一个颜色；扫到第几像素，左边右边各一个颜色；放不下时逐字变色
enum Face {
    Plain(Hsla),
    Swept(f32, Hsla, Hsla),
    Styled(StyledText, Hsla),
}
#[derive(Default)]
pub struct Held {
    pub set: memo::Band,
    glide: Glide,
    /// 估算的逐字时间，和是哪首歌、几句的
    guess: ((u64, usize), Vec<Vec<Word>>),
    hwnd: Option<isize>,
    fade: Fade,
    /// 锁着，鼠标正停在解锁按钮上
    key: bool,
    /// 演示截图时当作鼠标停在上面
    pub over: bool,
    busy: bool,
    win: Option<(AnyWindowHandle, Entity<Band>)>,
}
impl Held {
    pub fn new(set: memo::Band) -> Self {
        Self { set, ..Default::default() }
    }
    /// 演示时改了歌词，重新估
    pub fn forget(&mut self) {
        self.guess = Default::default()
    }
    fn size(&self) -> f32 {
        SIZES[(self.set.size as usize).min(SIZES.len() - 1)]
    }
}

/// 第二行的字号
fn small(big: f32) -> f32 {
    (big * 0.58).round()
}
fn tall(big: f32) -> f32 {
    KEYS + (big * 1.4).round() + (small(big) * 1.5).round() + 20.
}
/// 一行放不下就收小，最多收到六成
fn fitted(text: &str, big: f32) -> f32 {
    let w: f32 = text.chars().map(|c| if c.is_ascii() { 0.58 } else { 1. }).sum::<f32>() * big;
    big * ((W - 48.) / w.max(1.)).clamp(0.6, 1.)
}
/// 锁着时解锁按钮占的地方，在按钮那一排的正中
fn on_open(x: f32, y: f32) -> bool {
    let (l, t) = ((W - OPEN) / 2., 4. + (KEYS - OPEN) / 2.);
    x >= l && x < l + OPEN && y >= t && y < t + OPEN
}
/// 摆在哪里：记住的地方还看得见就用它，否则放主屏下边正中。屏幕是 `(左, 上, 宽, 高)`，第一块是主屏
fn place(at: Option<[i32; 2]>, h: f32, screens: &[(f32, f32, f32, f32)]) -> ((f32, f32), usize) {
    let mid = |x: f32, y: f32| screens.iter().position(|s| x + W / 2. >= s.0 && x + W / 2. < s.0 + s.2 && y + h / 2. >= s.1 && y + h / 2. < s.1 + s.3);
    if let Some((p, i)) = at.map(|p| (p[0] as f32, p[1] as f32)).and_then(|p| Some((p, mid(p.0, p.1)?))) {
        return (p, i);
    }
    let s = screens.first().copied().unwrap_or((0., 0., 1280., 720.));
    ((s.0 + (s.2 - W) / 2., s.1 + s.3 - h - 24.), 0)
}

/// 定下窗口的样式、位置和大小，以及挡不挡鼠标。会触发窗口消息，等手头的事做完再改
fn settle(at: [f32; 2], h: f32, lock: bool, window: &Window, cx: &mut App) {
    let Some(win) = hwnd(window) else { return };
    let k = window.scale_factor();
    let r = [at[0], at[1], W, h].map(|v| (v * k).round() as i32);
    cx.spawn(async move |_| {
        desk::bare(win, r.into());
        desk::ghost(win, lock)
    })
    .detach()
}

/// 带深色边的一行字。界面库没有描边，在八个方向各垫一份
fn edged(size: f32, h: f32, face: Face, text: &str) -> Div {
    let line = || div().w_full().h(px(h)).line_height(px(h)).text_size(px(size)).font_weight(FontWeight::BOLD).text_center().truncate();
    let far = (size / 18.).clamp(1., 2.4);
    let mut out = div().relative().w_full().h(px(h));
    for (x, y) in [(-1., 0.), (1., 0.), (0., -1.), (0., 1.), (-0.7, -0.7), (0.7, -0.7), (-0.7, 0.7), (0.7, 0.7), (0., 1.9)] {
        out = out.child(line().absolute().left(px(x * far)).top(px(y * far)).text_color(raw(EDGE).opacity(0.5)).child(text.to_string()))
    }
    match face {
        Face::Plain(ink) => out.child(line().absolute().left_0().top_0().text_color(ink).child(text.to_string())),
        Face::Styled(t, rest) => out.child(line().absolute().left_0().top_0().text_color(rest).child(t)),
        // 同一行字叠着画两遍，各露一边，位置分毫不差
        Face::Swept(cut, sang, rest) => {
            let half = |from: f32, wide: f32, ink: Hsla| {
                let text = line().absolute().top_0().left(px(-from)).w(px(ROOM)).text_color(ink).child(text.to_string());
                div().absolute().top_0().left(px(from)).w(px(wide)).h(px(h)).overflow_hidden().child(text)
            };
            out.child(half(0., cut, sang)).child(half(cut, ROOM - cut, rest))
        }
    }
}
/// 唱到这一行的第几像素。放不下、要省略的行量不准，返回 None
fn swept(l: &Line, ms: u64, size: f32, window: &Window) -> Option<f32> {
    let run = TextRun { len: l.text.len(), font: font(tongue::face()).bold(), color: raw(0), background_color: None, underline: None, strikethrough: None };
    let row = window.text_system().shape_line(l.text.clone().into(), gpui_kit::px(size), &[run], None);
    let (wide, x) = (f32::from(row.width), |i: usize| f32::from(row.x_for_index(i)));
    if wide > ROOM { return None }
    let (done, part) = l.sung(ms);
    let at = part.map_or_else(|| x(done), |(r, k)| x(r.start) + (x(r.end) - x(r.start)) * k);
    let cut = if at <= 0. { 0. } else { (ROOM - wide) / 2. + at };
    // 对齐到屏幕像素，字才不会跟着抖
    let k = window.scale_factor();
    Some((cut * k).round() / k)
}

impl Band {
    fn new(shell: Entity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        cx.observe_window_bounds(window, |t, w, cx| {
            let p = w.bounds().origin;
            t.shell.update(cx, |s, _| s.band.set.at = Some([f32::from(p.x).round() as i32, f32::from(p.y).round() as i32]))
        })
        .detach();
        let s = shell.downgrade();
        window.on_window_should_close(cx, move |_, cx| s.update(cx, |t, cx| t.shut_band(true, cx)).is_err());
        Self { shell }
    }
}
impl Render for Band {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 有自己的字号，不跟着界面缩放
        look::zoom_to(1., window);
        let (win, now) = (hwnd(window), Instant::now());
        self.shell.update(cx, |t, cx| {
            t.band.hwnd = win;
            t.guess_words();
            let singing = t.band_moving();
            if singing || t.band.fade.busy(now) { window.request_animation_frame() }
            let told = t.heard_at();
            let ms = t.band.glide.at(told, singing, now);
            t.band_view(t.band.fade.level(now), ms, window, cx)
        })
    }
}

impl Shell {
    pub(super) fn flip_band(&mut self, cx: &mut Context<Self>) {
        if self.band.set.on { self.shut_band(true, cx) } else { self.open_band(cx) }
    }
    pub(super) fn open_band(&mut self, cx: &mut Context<Self>) {
        self.band.set.on = true;
        cx.notify();
        if self.band.busy || self.band.win.is_some() {
            return;
        }
        self.band.busy = true;
        let mut shown = cx.displays();
        if let Some(main) = cx.primary_display() {
            shown.sort_by_key(|d| d.id() != main.id())
        }
        let screens: Vec<_> = shown.iter().map(|d| d.visible_bounds()).map(|b| (b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into())).collect();
        let h = tall(self.band.size());
        let ((x, y), i) = place(self.band.set.at, h, &screens);
        let (me, lock) = (cx.entity(), self.band.set.lock);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds { origin: point(gpui_kit::px(x), gpui_kit::px(y)), size: size(gpui_kit::px(W), gpui_kit::px(h)) })),
            titlebar: None,
            focus: false,
            app_id: Some("music-party".into()),
            kind: WindowKind::PopUp,
            is_resizable: false,
            is_minimizable: false,
            display_id: shown.get(i).map(|d| d.id()),
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let opened = gpui_kit::open_window(options, cx, move |w, cx| {
            w.set_window_title(tr("桌面歌词"));
            settle([x, y], h, lock, w, cx);
            cx.new(|cx| Band::new(me, w, cx))
        });
        cx.spawn(async move |this, cx| {
            let got = opened.await;
            let _ = this.update(cx, |t, cx| {
                t.band.busy = false;
                match got {
                    Ok(win) => {
                        super::mini::see_through(&win.0, cx);
                        t.band.win = Some(win);
                        // 还没建好就又关掉了
                        if !t.band.set.on { t.shut_band(true, cx) }
                    }
                    Err(_) => {
                        t.band.set.on = false;
                        t.tell(tr("桌面歌词没有打开，请再试一次"), cx)
                    }
                }
            });
        })
        .detach()
    }
    /// `off` 是用户关掉的；退出程序时不算，下次打开还在
    pub(super) fn shut_band(&mut self, off: bool, cx: &mut Context<Self>) {
        self.band.set.on &= !off;
        (self.band.hwnd, self.band.fade, self.band.key) = (None, Fade::default(), false);
        cx.notify();
        if let Some((w, _)) = self.band.win.take() {
            // 可能正是从它上面点的，等这次点击处理完再关
            cx.defer(move |cx| {
                let _ = w.update(cx, |_, w, _| w.remove_window());
            })
        }
    }
    /// 改了字号或锁定：重新摆一次。字号变了，歌词的中线不动
    fn rest_band(&mut self, was: f32, cx: &mut Context<Self>) {
        let h = tall(self.band.size());
        self.band.key = false;
        if let (Some((w, _)), Some(at)) = (&self.band.win, self.band.set.at) {
            let (w, lock, at) = (*w, self.band.set.lock, [at[0] as f32, (at[1] as f32 + (was - h) / 2.).round()]);
            cx.defer(move |cx| {
                let _ = w.update(cx, |_, w, cx| settle(at, h, lock, w, cx));
            })
        }
        cx.notify()
    }
    pub(super) fn lock_band(&mut self, cx: &mut Context<Self>) {
        self.band.set.lock = !self.band.set.lock;
        let h = tall(self.band.size());
        self.rest_band(h, cx);
        if self.band.set.lock {
            // 在歌词上点的，主窗口多半看不见
            let say = tr("桌面歌词锁上了，鼠标可以点到下面。要解锁，把鼠标移到歌词上，点上面的锁。");
            match &self.desk {
                Some(d) if !self.active => d.tell(say),
                _ => self.tell(say, cx),
            }
        }
    }
    fn band_size(&mut self, by: i8, cx: &mut Context<Self>) {
        let was = tall(self.band.size());
        self.band.set.size = (self.band.set.size as i8 + by).clamp(0, SIZES.len() as i8 - 1) as u8;
        self.rest_band(was, cx)
    }
    fn band_tint(&mut self, cx: &mut Context<Self>) {
        self.band.set.tint = (self.band.set.tint + 1) % TINTS.len() as u8;
        cx.notify()
    }
    /// 有字正在唱时只重画歌词，主界面不用跟着动
    pub(super) fn stir_band(&self, cx: &mut Context<Self>) {
        if let Some((_, b)) = self.band.win.as_ref().filter(|_| self.band_moving()) {
            b.update(cx, |_, cx| cx.notify())
        }
    }

    /// 换了歌词才重新估
    fn guess_words(&mut self) {
        let key = (self.lines_for, self.lines.len());
        if self.band.guess.0 != key { self.band.guess = (key, lyric::guess(&self.lines)) }
    }
    /// 桌面歌词眼前这句，没有逐字时间的补上估算的
    fn band_line(&self, i: usize) -> Line {
        let mut l = self.lines[i].clone();
        if self.band.set.guess && l.words.is_empty() && self.band.guess.0 == (self.lines_for, self.lines.len()) {
            l.words = self.band.guess.1.get(i).cloned().unwrap_or_default()
        }
        l
    }
    fn band_moving(&self) -> bool {
        (self.playing || self.mode == Mode::Room) && self.line().is_some_and(|i| self.band_line(i).moving(self.heard_at()))
    }

    /// 看鼠标在不在歌词上，锁着时还要看是不是停在解锁按钮上
    pub(super) fn feel_band(&mut self, cx: &mut Context<Self>) {
        let (Some(win), Some((_, b))) = (self.band.hwnd, &self.band.win) else { return };
        let (b, lock) = (b.clone(), self.band.set.lock);
        let at = desk::pointer(win, lock);
        let key = lock && at.is_some_and(|(x, y)| on_open(x * W, y * tall(self.band.size())));
        if key != self.band.key {
            self.band.key = key;
            // 会触发窗口消息，等手头的事做完再改
            cx.spawn(async move |_, _| desk::pass(win, !key)).detach()
        }
        if self.band.fade.turn(at.is_some() || self.band.over, Instant::now()) { b.update(cx, |_, cx| cx.notify()) }
    }

    /// `see` 是按钮和底露出来多少，0 到 1；`ms` 是唱到哪里
    fn band_view(&mut self, see: f32, ms: u64, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let set = self.band.set.clone();
        let over = see > 0. && !set.lock;
        let big = self.band.size();
        let (sang, rest, _) = TINTS[set.tint as usize % TINTS.len()];
        let at = self.line();
        let line = at.map(|i| self.band_line(i)).filter(|l| !l.text.trim().is_empty());
        let next = self.lines.iter().skip(at.map_or(0, |i| i + 1)).find(|l| !l.text.trim().is_empty()).map(|l| l.text.clone());
        let (main, low) = match (&line, self.now()) {
            (Some(l), _) => (l.text.clone(), if self.translate && !l.tr.is_empty() { l.tr.clone() } else if self.romaji && !l.ro.is_empty() { l.ro.clone() } else { next.unwrap_or_default() }),
            (None, Some(s)) => (format!("{} - {}", s.name, s.artist), next.unwrap_or_default()),
            (None, None) => (tr("一起听").to_string(), tr("还没有在放的歌").into()),
        };
        let (h1, h2) = ((big * 1.4).round(), (small(big) * 1.5).round());
        let size = fitted(&main, big);
        let face = match &line {
            Some(l) if !l.words.is_empty() => swept(l, ms, size, window).map_or_else(|| Face::Styled(sung(l, ms, raw(sang)), raw(rest)), |x| Face::Swept(x, raw(sang), raw(rest))),
            _ => Face::Plain(raw(sang)),
        };
        let words = div().w_full().px(px(20.)).child(edged(size, h1, face, &main)).child(edged(fitted(&low, small(big)), h2, Face::Plain(raw(0xFFFFFF)), &low));
        let keys = over.then(|| {
            let ink = wt(0.95);
            let key = |id: &'static str, name: &str, label: &'static str| ic(id, name, label, ink).occlude().size(px(36.)).hover(|s| s.bg(wt(0.18)));
            let solo = self.mode == Mode::Solo;
            let on = self.now().is_some_and(|s| self.likes.contains(&s.id));
            let (least, most) = (set.size == 0, set.size as usize + 1 >= SIZES.len());
            let mut row = div().flex().items_center().justify_center().gap(px(4.)).h(px(KEYS));
            if solo && !self.cutting_in() { row = row.child(key("band-prev", "prev", tr("上一首")).on_click(cx.listener(|t, _, _, cx| t.step(-1, cx)))) }
            let (mark, say) = self.main_key();
            row = row.child(key("band-play", mark, say).on_click(cx.listener(|t, _, _, cx| t.toggle(cx))));
            if let Some(s) = self.now().cloned().filter(|_| self.cutting_in()) {
                let (mark, say) = self.push_mark(s.id);
                row = row.child(key("band-push", mark, say).on_click(cx.listener(move |t, _, _, cx| t.push(&s, cx))))
            } else {
                row = row.child(key("band-next", "next", self.onward_label()).on_click(cx.listener(|t, _, _, cx| t.onward(cx))))
            }
            row.child(
                ic("band-like", if on { "heart*" } else { "heart" }, if on { tr("取消喜欢") } else { tr("喜欢") }, if on { raw(0xFF9C86) } else { ink })
                    .occlude()
                    .size(px(36.))
                    .hover(|s| s.bg(wt(0.18)))
                    .on_click(cx.listener(|t, _, _, cx| if let Some(s) = t.now().cloned() { t.like(&s, cx) })),
            )
            .child(div().w(px(1.)).h(px(18.)).mx(px(6.)).bg(wt(0.25)))
            .child(key("band-less", "smaller", tr("字小一点")).when(least, |d| d.opacity(0.4)).on_click(cx.listener(|t, _, _, cx| t.band_size(-1, cx))))
            .child(key("band-more", "bigger", tr("字大一点")).when(most, |d| d.opacity(0.4)).on_click(cx.listener(|t, _, _, cx| t.band_size(1, cx))))
            .child(ic("band-tint", "drop*", tr("换个颜色"), raw(sang)).occlude().size(px(36.)).hover(|s| s.bg(wt(0.18))).on_click(cx.listener(|t, _, _, cx| t.band_tint(cx))))
            .child(key("band-lock", "lock", tr("锁定，不挡鼠标")).on_click(cx.listener(|t, _, _, cx| t.lock_band(cx))))
            .child(key("band-x", "x", tr("关闭桌面歌词")).on_click(cx.listener(|t, _, _, cx| t.shut_band(true, cx))))
        });
        // 锁着时只露一个解锁按钮，没有底，图标和字一样带深色边
        let open = (see > 0. && set.lock).then(|| {
            let mut key = ic("band-open", "unlock", tr("解锁桌面歌词"), wt(1.)).occlude().size(px(OPEN)).hover(|s| s.bg(raw(EDGE).opacity(0.7)));
            let mut edge = div().absolute().inset_0();
            for (x, y) in [(-1.2, 0.), (1.2, 0.), (0., -1.2), (0., 1.2), (-0.9, -0.9), (0.9, -0.9), (-0.9, 0.9), (0.9, 0.9)] {
                let at = (OPEN - 20.) / 2.;
                edge = edge.child(icon("unlock", 20., raw(EDGE).opacity(0.5)).absolute().left(px(at + x)).top(px(at + y)))
            }
            key = key.child(edge).child(icon("unlock", 20., wt(1.)).absolute().left(px((OPEN - 20.) / 2.)).top(px((OPEN - 20.) / 2.)));
            div().flex().items_center().justify_center().h(px(KEYS)).child(key.on_click(cx.listener(|t, _, _, cx| t.lock_band(cx))))
        });
        div()
            .id("band")
            .size_full()
            .flex()
            .flex_col()
            .font_family(tongue::face())
            .rounded(px(22.))
            .when(over, |d| d.bg(raw(0x12303F).opacity(0.62 * see)))
            .when(!set.lock, |d| d.window_control_area(WindowControlArea::Drag))
            // 按钮出来时歌词不动
            .child(div().flex_none().h(px(KEYS + 4.)).pt(px(4.)).opacity(see).children(keys).children(open))
            .child(words)
            .into_any_element()
    }

    /// 设置里的“桌面歌词”
    pub(super) fn band_setting(&self, cx: &mut Context<Self>) -> Div {
        let set = &self.band.set;
        div()
            .child(switch("set-band", tr("桌面歌词"), None, set.on).on_click(cx.listener(|t, _, _, cx| t.flip_band(cx))))
            .when(set.on, |d| {
                d.child(switch("set-band-lock", tr("锁定桌面歌词"), None, set.lock).on_click(cx.listener(|t, _, _, cx| t.lock_band(cx))))
                    .child(switch("set-band-guess", tr("没有逐字歌词时估算"), Some(tr("按句子长短估算，关掉就整句变色。").into()), set.guess).on_click(cx.listener(|t, _, _, cx| {
                        t.band.set.guess = !t.band.set.guess;
                        cx.notify()
                    })))
            })
    }
    pub(super) fn band_btn(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.band.set.on;
        tint(ic(id, "words", if on { tr("关闭桌面歌词") } else { tr("打开桌面歌词") }, c(if on { 0x8A4A12 } else { INK }))).on_click(cx.listener(|t, _, _, cx| t.flip_band(cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::{FADE, Fade, Glide, KEYS, W, fitted, on_open, place};
    use std::time::{Duration, Instant};
    #[test]
    fn progress_glides_between_reports() {
        let (mut g, t) = (Glide::default(), Instant::now());
        let mut last = g.at(5000, true, t);
        assert_eq!(last, 5000);
        // 位置 20 毫秒报一次，画面 7 毫秒一帧
        for i in 1..3000u64 {
            let ms = i * 7;
            let now = g.at(5000 + ms / 20 * 20, true, t + Duration::from_millis(ms));
            assert!(now >= last && now - last <= 9, "{last} -> {now}");
            assert!(now.abs_diff(5000 + ms) <= 25);
            last = now
        }
        // 缓冲时报来的位置不动，画面停住，不来回抖
        let (told, from) = (5000 + 2999 * 7 / 20 * 20, 2999 * 7);
        let still: Vec<_> = (1..200u64).map(|i| g.at(told, true, t + Duration::from_millis(from + i * 7))).collect();
        assert!(still.windows(2).all(|w| w[1] >= w[0]) && still[20..].iter().all(|v| *v == still[20]));
        // 跳转马上跟过去，停下来就用报来的
        let t = t + Duration::from_secs(30);
        assert_eq!((g.at(90_000, true, t), g.at(1000, true, t), g.at(990, false, t)), (90_000, 1000, 990));
    }
    #[test]
    fn fades_from_where_it_was() {
        let (mut f, t) = (Fade::default(), Instant::now());
        assert_eq!(f.level(t), 0.);
        assert!(f.turn(true, t) && !f.turn(true, t));
        assert_eq!((f.level(t), f.level(t + FADE)), (0., 1.));
        let half = t + FADE / 2;
        assert!(f.turn(false, half));
        assert!((f.level(half) - 0.5).abs() < 0.01 && f.busy(half));
        assert!(f.level(half + FADE) == 0. && !f.busy(half + FADE));
    }
    #[test]
    fn only_the_unlock_button_takes_the_mouse() {
        assert!(on_open(W / 2., 4. + KEYS / 2.));
        assert!(!on_open(W / 2. + 20., 4. + KEYS / 2.) && !on_open(W / 2., KEYS + 10.));
    }
    #[test]
    fn long_lines_shrink_but_not_too_far() {
        assert_eq!(fitted("短句", 30.), 30.);
        let l = fitted(&"字".repeat(35), 30.);
        assert!(l < 30. && l * 35. <= W - 47.);
        assert_eq!(fitted(&"字".repeat(200), 30.), 18.);
    }
    #[test]
    fn comes_back_when_the_screen_is_gone() {
        let two = [(0., 0., 1920., 1040.), (-1280., 0., 1280., 1024.)];
        assert_eq!(place(None, 120., &two), ((510., 896.), 0));
        assert_eq!(place(Some([-1100, 40]), 120., &two), ((-1100., 40.), 1));
        assert_eq!(place(Some([-1100, 40]), 120., &two[..1]), ((510., 896.), 0));
    }
}
