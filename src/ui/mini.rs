//! 小窗模式：主窗口藏起来，换成一张置顶、不进任务栏的小卡；点封面或双击切回去。内容都取自主界面，这里只管怎么摆。
use crate::core::tongue::tr;
use crate::tf;
use super::widgets::px;
use super::{ease::sung, look, shell::*, widgets::*};
use crate::core::{api::Op, desk, lyric::Line};
use gpui_kit::component::slider::Slider;
use gpui_kit::{prelude::*, *};
use std::time::{Duration, Instant};

/// 小窗的大小，随界面缩放
const W: f32 = 372.;
const H: f32 = 108.;
/// 封面边长；右边一栏和它同高
const ART: f32 = 84.;
/// 右边一栏的宽
const TEXT: f32 = W - 12. - ART - 14. - 14.;
/// 展开的列表：每行多高，一共多高
const ROW: f32 = 36.;
const LIST: f32 = ROW * 8. + 14.;

pub struct Mini {
    shell: Entity<Shell>,
    zoom: u32,
}
/// 主界面手里的小窗
#[derive(Default)]
pub struct Held {
    /// 正在用小窗；窗口可能还在建
    pub on: bool,
    /// 小卡左上角在桌面上的位置，展开列表也只算小卡
    pub at: Option<[i32; 2]>,
    /// 窗口句柄，和上次画的时候鼠标在不在上面
    seen: Option<(isize, bool)>,
    /// 演示截图时当作鼠标停在上面
    pub over: bool,
    /// 音量滑块放出来了；鼠标离开一会儿才收，拖出去一点不会断
    vol: bool,
    pub hold: Option<Instant>,
    /// 列表展开着；下面放不下就往上展开
    list: bool,
    up: bool,
    rows: UniformListScrollHandle,
    busy: bool,
    win: Option<(AnyWindowHandle, Entity<Mini>)>,
}

impl Held {
    pub fn new(at: Option<[i32; 2]>) -> Self {
        Self { at, ..Default::default() }
    }
    /// 拖着音量滑块时别收
    pub fn keep(&mut self) {
        if self.vol { self.hold = Some(Instant::now()) }
    }
    fn held(&self) -> bool {
        self.vol && self.hold.is_some_and(|t| t.elapsed() < Duration::from_millis(1500))
    }
}

fn full(zoom: u32) -> (f32, f32) {
    (W * zoom as f32 / 100., H * zoom as f32 / 100.)
}

/// 小卡在 `y`、屏幕底边在 `bottom` 时，列表是不是该往上展开
fn upward(y: f32, h: f32, list: f32, top: f32, bottom: f32) -> bool {
    y + h + list > bottom && y - list >= top
}

/// 摆在哪里：记住的位置还在某块屏幕上就用它，露出去的部分拉回来；否则放主屏右下角。
/// 屏幕是 `(左, 上, 宽, 高)`，第一块是主屏。返回位置和第几块屏幕
fn place(at: Option<[i32; 2]>, (w, h): (f32, f32), screens: &[(f32, f32, f32, f32)]) -> ((f32, f32), usize) {
    let keep = at.map(|p| (p[0] as f32, p[1] as f32)).and_then(|(x, y)| {
        let (cx, cy) = (x + w / 2., y + h / 2.);
        let i = screens.iter().position(|s| cx >= s.0 && cx < s.0 + s.2 && cy >= s.1 && cy < s.1 + s.3)?;
        let s = screens[i];
        Some(((x.min(s.0 + s.2 - w).max(s.0), y.min(s.1 + s.3 - h).max(s.1)), i))
    });
    keep.unwrap_or_else(|| {
        let s = screens.first().copied().unwrap_or((0., 0., 1280., 720.));
        ((s.0 + s.2 - w - 24., s.1 + s.3 - h - 24.), 0)
    })
}

/// 一句歌词用多大的字、排几行。放得下就一行大字，放不下排两行小字
fn sized(text: &str) -> (f32, bool) {
    let w: f32 = text.chars().map(|c| if c.is_ascii() { 0.58 } else { 1. }).sum();
    if w * 17. <= TEXT { (17., false) } else if w * 14.5 <= TEXT * 1.85 { (14.5, true) } else { (13., true) }
}

/// 小窗里的图标按钮：不带提示气泡，会盖住歌词
fn quiet(id: &'static str, name: &str, label: &'static str, color: Hsla) -> Stateful<Div> {
    div().id(id).occlude().role(Role::Button).aria_label(label).relative().flex().flex_none().items_center().justify_center().size(px(40.)).rounded_full().cursor_pointer().when(!name.is_empty(), |d| d.child(icon(name, 20., color)))
}

/// 定下窗口的样式、位置和大小。`at` 是小卡的位置，`list` 是展开的列表和是否朝上。会触发窗口消息，等手头的事做完再改
fn settle(at: [f32; 2], zoom: u32, list: Option<bool>, window: &Window, cx: &mut App) {
    let Some(win) = hwnd(window) else { return };
    let (k, (w, tall)) = (window.scale_factor(), full(zoom));
    let more = if list.is_some() { LIST * zoom as f32 / 100. } else { 0. };
    let whole = [at[0], at[1] - if list == Some(true) { more } else { 0. }, w, tall + more].map(|v| (v * k).round() as i32);
    cx.spawn(async move |_| desk::bare(win, whole.into())).detach()
}

/// 最外层默认刷一层白，去掉它，圆角外面和空白处才是透的
pub(super) fn see_through(win: &AnyWindowHandle, cx: &mut App) {
    if let Some(root) = win.downcast::<base::Root>() {
        cx.defer(move |cx| {
            let _ = root.update(cx, |r, _, cx| {
                r.style().background = Some(transparent_black().into());
                cx.notify()
            });
        })
    }
}

impl Mini {
    fn new(shell: Entity<Shell>, zoom: u32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        cx.observe_window_bounds(window, |t, w, cx| {
            let p = w.bounds().origin;
            t.shell.update(cx, |s, _| {
                let more = if s.mini.list && s.mini.up { LIST * s.zoom as f32 / 100. } else { 0. };
                s.mini.at = Some([f32::from(p.x).round() as i32, (f32::from(p.y) + more).round() as i32])
            })
        })
        .detach();
        let s = shell.downgrade();
        // Alt F4 和点关闭一样；窗口由主界面去关
        window.on_window_should_close(cx, move |_, cx| s.update(cx, |t, cx| t.close_mini(cx)).is_err());
        Self { shell, zoom }
    }
}
impl Render for Mini {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let zoom = self.shell.read(cx).zoom;
        look::zoom_to(zoom as f32 / 100., window);
        if self.zoom != zoom {
            self.zoom = zoom;
            let m = &self.shell.read(cx).mini;
            if let Some(at) = m.at { settle(at.map(|v| v as f32), zoom, m.list.then_some(m.up), window, cx) }
        }
        let win = hwnd(window);
        let over = win.is_some_and(|h| desk::pointer(h, false).is_some());
        self.shell.update(cx, |t, cx| {
            t.mini.seen = win.map(|h| (h, over));
            t.mini_card(over, cx)
        })
    }
}

impl Shell {
    /// 小窗出来之后才藏主窗口；没打开就留在主窗口
    pub(super) fn open_mini(&mut self, cx: &mut Context<Self>) {
        self.mini.on = true;
        cx.notify();
        if self.mini.busy || self.mini.win.is_some() {
            return;
        }
        self.mini.busy = true;
        (self.mini.list, self.mini.vol) = (false, false);
        let mut shown = cx.displays();
        if let Some(main) = cx.primary_display() {
            shown.sort_by_key(|d| d.id() != main.id())
        }
        let screens: Vec<_> = shown.iter().map(|d| d.visible_bounds()).map(|b| (b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into())).collect();
        let (zoom, whole) = (self.zoom, full(self.zoom));
        let ((x, y), i) = place(self.mini.at, whole, &screens);
        let (at, whole) = (point(gpui_kit::px(x), gpui_kit::px(y)), size(gpui_kit::px(whole.0), gpui_kit::px(whole.1)));
        let me = cx.entity();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds { origin: at, size: whole })),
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
            w.set_window_title(tr("一起听"));
            settle([x, y], zoom, None, w, cx);
            cx.new(|cx| Mini::new(me, zoom, w, cx))
        });
        cx.spawn(async move |this, cx| {
            let got = opened.await;
            let _ = this.update(cx, |t, cx| {
                t.mini.busy = false;
                match got {
                    Ok(win) => {
                        see_through(&win.0, cx);
                        t.mini.win = Some(win);
                        // 还没建好就又切回去了
                        if t.mini.on { t.step_aside(cx) } else { t.shut_mini(cx) }
                    }
                    Err(_) => {
                        t.mini.on = false;
                        t.tell(tr("小窗没有打开，请再试一次"), cx)
                    }
                }
            });
        })
        .detach()
    }
    pub(super) fn shut_mini(&mut self, cx: &mut Context<Self>) {
        self.mini.on = false;
        cx.notify();
        if let Some((w, _)) = self.mini.win.take() {
            // 可能正是从小窗里点的，等这次点击处理完再关
            cx.defer(move |cx| {
                let _ = w.update(cx, |_, w, _| w.remove_window());
            })
        }
    }
    /// 有字正在唱时只重画小窗，主界面不用跟着动
    pub(super) fn stir_mini(&self, cx: &mut Context<Self>) {
        if let Some((_, m)) = &self.mini.win {
            let turned = self.mini.seen.is_some_and(|(h, was)| desk::pointer(h, false).is_some() != was);
            // 音量滑块到时候该收了，也要重画
            if turned || self.moving() || self.mini.vol && !self.mini.held() { m.update(cx, |_, cx| cx.notify()) }
        }
    }

    fn mini_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let p = window.bounds().origin;
        let (k, open) = (self.zoom as f32 / 100., !self.mini.list);
        let at = self.mini.at.map_or([f32::from(p.x), f32::from(p.y)], |a| a.map(|v| v as f32));
        if open {
            self.mini.up = window.display(cx).map(|d| d.visible_bounds()).is_some_and(|b| upward(at[1], H * k, LIST * k, f32::from(b.top()), f32::from(b.bottom())));
            if self.mode == Mode::Solo && !self.cutting_in() { self.mini.rows.scroll_to_item(self.idx, ScrollStrategy::Center) }
        }
        self.mini.list = open;
        settle(at, self.zoom, open.then_some(self.mini.up), window, cx);
        cx.notify()
    }
    /// 自己听是整个队列，点一下就放那首；一起听（包括试听时）是接下来要放的，可以顶
    fn mini_rows(&self, cx: &mut Context<Self>) -> Div {
        let solo = self.mode == Mode::Solo && !self.cutting_in();
        let n = if solo { self.queue.len() } else { self.room.as_ref().map_or(0, |r| r.upcoming().count()) };
        let out = div().flex_none().occlude().h(px(LIST)).w_full().px(px(6.)).py(px(7.));
        if n == 0 {
            return out.child(div().h_full().flex().items_center().justify_center().text_size(px(12.)).text_color(c(SUB)).child(if solo { tr("队列里还没有歌") } else { tr("后面还没有歌") }));
        }
        out.child(
            uniform_list("mini-rows", n, cx.processor(move |t: &mut Self, see: std::ops::Range<usize>, _, cx| {
                see.filter_map(|i| {
                    let (name, by) = if solo { t.queue.get(i).map(|s| (s.name.clone(), s.artist.clone())) } else { t.room.as_ref().and_then(|r| r.upcoming().nth(i)).map(|p| (p.title.clone(), p.artist.clone())) }?;
                    let pick = (!solo).then(|| t.room.as_ref().and_then(|r| r.upcoming().nth(i)).cloned()).flatten();
                    let on = solo && i == t.idx;
                    let r = div()
                        .id(("mini-row", i))
                        .h(px(ROW))
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .pl(px(12.))
                        // 顶歌按钮的圆和小卡上的列表按钮对齐
                        .pr(px(if solo { 12. } else { 9. }))
                        .rounded(px(12.))
                        .text_size(px(13.))
                        .when(on, |d| d.bg(ca(RIVER, 0.14)).font_weight(FontWeight::BOLD))
                        .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                        .child(div().flex_none().max_w(px(if solo { 120. } else { 96. })).truncate().text_size(px(12.)).font_weight(FontWeight::NORMAL).text_color(c(SUB)).child(by))
                        .children(pick.map(|p| {
                            let b = num(("mini-up", i), "top", p.ups, 36., tf!("顶《{}》，已有 {} 次", p.title, p.ups), c(if p.upped { 0x8A4A12 } else { INK }));
                            let b = tint(b).on_click(cx.listener(move |t, _, _, cx| if p.upped { t.tell(tr("已经顶过这首了"), cx) } else { t.on_pick(Op::Up, &p, cx) }));
                            // 有没有数字都占一样宽，歌手那一列才对得齐
                            div().flex().flex_none().justify_end().min_w(px(52.)).child(b)
                        }));
                    Some(if solo { r.role(Role::Button).aria_label(name).cursor_pointer().hover(|s| s.bg(ca(RIVER, 0.2))).on_click(cx.listener(move |t, _, _, cx| t.play_at(i, cx))) } else { r })
                })
                .collect()
            }))
            .size_full()
            .track_scroll(&self.mini.rows),
        )
    }

    /// 封面在左；右边从上到下是歌名、这一句、译文或下一句、进度。
    /// 鼠标移上来时，下面两样换成按钮，歌名和这一句的位置不动
    fn mini_card(&mut self, over: bool, cx: &mut Context<Self>) -> AnyElement {
        let near = over || self.mini.over;
        if near { self.mini.keep() }
        let over = near || self.mini.held();
        self.mini.vol &= over;
        let song = self.now().cloned();
        let (solo, night) = (self.mode == Mode::Solo, look::dark());
        let art = match &song {
            Some(s) => self.cov(&s.cover, &s.name, ART, if solo { 20. } else { ART / 2. }, cx),
            None => div().size(px(ART)).rounded(px(20.)).bg(ca(INK, 0.08)).flex().items_center().justify_center().child(icon("disc", 28., c(SUB))).into_any_element(),
        };
        let art = div().id("mini-art").occlude().role(Role::Button).aria_label(tr("回到主窗口")).flex_none().size(px(ART)).cursor_pointer().child(art).on_click(cx.listener(|t, _, _, cx| t.come_back(cx)));

        let at = self.line();
        let line: Option<Line> = at.map(|i| self.lines[i].clone()).filter(|l| !l.text.trim().is_empty());
        let next = self.lines.iter().skip(at.map_or(0, |i| i + 1)).find(|l| !l.text.trim().is_empty()).map(|l| l.text.clone());
        let (name, by) = song.as_ref().map_or((if self.room.is_some() { tr("房间里还没有歌") } else { tr("还没有在放的歌") }.to_string(), String::new()), |s| (s.name.clone(), s.artist.clone()));
        // 没有可唱的句子时，歌名就是主角
        let (head, main, low) = match &line {
            Some(l) => (if by.is_empty() { name } else { format!("{name} · {by}") }, l.text.clone(), if self.translate && !l.tr.is_empty() { l.tr.clone() } else if self.romaji && !l.ro.is_empty() { l.ro.clone() } else { next.unwrap_or_default() }),
            None => (by, name, next.unwrap_or_else(|| if song.is_some() { tr("还没有取到歌词").into() } else { String::new() })),
        };
        let (big, two) = sized(&main);
        // 放着按钮时只有一行的位置
        let two = two && !over;
        let ink = c(INK);
        let dim = raw(if night { 0x66818D } else { 0x8AA2AD });
        let text = match &line {
            Some(l) if !l.words.is_empty() => div().text_color(dim).child(sung(l, self.heard_at(), ink)),
            _ => div().text_color(ink).child(main),
        };
        let text = text.w_full().text_size(px(big)).font_weight(FontWeight::BOLD).map(|d| if two { d.h(px(46.)).line_height(px(21.)).line_clamp(2).overflow_hidden() } else { d.h(px(26.)).line_height(px(26.)).truncate() });
        let small = |s: String| div().flex_none().w_full().h(px(18.)).text_size(px(12.)).line_height(px(18.)).text_color(c(SUB)).truncate().child(s);
        // 提示平时在主窗口里，这里借歌名那一行显示
        let note = self.toast.as_ref().map(|t| t.0.clone());
        let mut side = div().flex_none().w(px(TEXT)).h(px(ART)).flex().flex_col().child(note.map_or_else(|| small(head).when(over, |d| d.pr(px(24.))), |m| small(m).text_color(ink).font_weight(FontWeight::BOLD))).child(text);
        if over {
            let key = |id: &'static str, name: &str, label: &'static str| tint(quiet(id, name, label, ink));
            // 左边一组占的宽度固定，换成音量滑块时右边几个不动
            let mut keys = div().flex().flex_none().items_center().w(px(120.)).h(px(40.));
            if self.mini.vol {
                keys = keys.occlude().on_scroll(Self::vol_wheel(false, cx)).pl(px(4.)).pr(px(12.)).child(div().flex_1().child(Slider::new(&self.vol).accessibility_label(tr("我的音量"))))
            } else if song.is_some() {
                if solo && !self.cutting_in() { keys = keys.child(key("mini-prev", "prev", tr("上一首")).on_click(cx.listener(|t, _, _, cx| t.step(-1, cx)))) }
                let (mark, say) = self.main_key();
                keys = keys.child(key("mini-play", mark, say).on_click(cx.listener(|t, _, _, cx| t.toggle(cx))));
                keys = match song.clone().filter(|_| self.cutting_in()) {
                    Some(s) => {
                        let (mark, say) = self.push_mark(s.id);
                        keys.child(key("mini-push", mark, say).on_click(cx.listener(move |t, _, _, cx| t.push(&s, cx))))
                    }
                    None => keys.child(key("mini-next", "next", self.onward_label()).on_click(cx.listener(|t, _, _, cx| t.onward(cx)))),
                };
                // 房间里才有的点赞。和坞里那个是同一个：点过赞的图标是实心暖色，角标是一共几个
                if let Some(n) = self.room.as_ref().and_then(|r| r.now.as_ref()).filter(|_| !solo) {
                    let (lit, mine) = (n.lit, self.lit.contains(&n.biz_id));
                    let (mark, say) = if mine { (c(0x8A4A12), tr("你给这首歌点过赞")) } else { (c(INK), tr("给这首歌点赞")) };
                    let thumb = tint(quiet("mini-thumb", if mine { "thumb-on*" } else { "thumb" }, say, mark));
                    keys = keys.child(
                        thumb.when(lit > 0, |d| d.child(div().absolute().right(px(1.)).top(px(1.)).min_w(px(16.)).px(px(4.)).rounded(px(8.)).bg(ink).text_color(c(PAPER)).text_size(px(11.)).line_height(px(16.)).font_weight(FontWeight::BOLD).text_center().child(short(lit))))
                            .on_click(cx.listener(|t, _, _, cx| t.on_current(Op::Light, cx))),
                    )
                }
            }
            // 打开着的用暖色标出来，和播放页的译文按钮一样
            let mark = |on: bool| c(if on { 0x8A4A12 } else { INK });
            let mut more = div().flex().flex_none();
            if let Some(s) = song.clone() {
                let on = self.likes.contains(&s.id);
                more = more.child(tint(quiet("mini-like", if on { "heart*" } else { "heart" }, if on { tr("取消喜欢") } else { tr("喜欢") }, c(if on { LOVE } else { INK }))).on_click(cx.listener(move |t, _, _, cx| t.like(&s, cx))))
            }
            more = more
                .child(tint(quiet("mini-vol", "vol", if self.mini.vol { tr("收起音量") } else { tr("音量") }, mark(self.mini.vol))).on_click(cx.listener(|t, _, _, cx| {
                    t.mini.vol = !t.mini.vol;
                    cx.notify()
                })))
                .child(tint(quiet("mini-list", "list", if self.mini.list { tr("收起列表") } else { tr("展开列表") }, mark(self.mini.list))).on_click(cx.listener(|t, _, w, cx| t.mini_list(w, cx))));
            side = side.child(div().flex().w_full().justify_between().child(keys).child(more))
        } else {
            let total = song.as_ref().map_or(0, |s| s.ms);
            let part = if total > 0 { (self.position() as f32 / total as f32).clamp(0., 1.) } else { 0. };
            side = side
                .when(!two, |d| d.child(small(low)))
                .child(div().flex_1())
                .when(total > 0, |d| d.child(div().flex_none().w_full().h(px(3.)).rounded_full().bg(ca(INK, 0.12)).child(div().h_full().w(relative(part)).rounded_full().bg(c(RIVER)))))
        }
        let shut = over.then(|| {
            let b = quiet("mini-shut", "", tr("关闭"), ink).absolute().top(px(8.)).right(px(8.)).size(px(24.)).child(icon("x", 14., ink));
            tint(b).on_click(cx.listener(|t, _, _, cx| t.close_mini(cx)))
        });
        let card = div()
            .id("mini")
            .relative()
            .flex_none()
            .w_full()
            // 去掉上下各一像素的边
            .h(px(H - 2.))
            .flex()
            .items_center()
            .gap(px(14.))
            .pl(px(12.))
            // 空白处和文字都能拖着走
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, cx.listener(|t, e: &MouseDownEvent, _, cx| {
                if e.click_count == 2 {
                    cx.stop_propagation();
                    t.come_back(cx)
                }
            }))
            .child(art)
            .child(side)
            .children(shut);
        let rows = self.mini.list.then(|| self.mini_rows(cx));
        let up = self.mini.up;
        div()
            .size_full()
            .flex()
            .flex_col()
            // 往上展开时小卡贴着底边，窗口变大变小的那一下它不跳
            .when(up, |d| d.justify_end())
            .rounded(px(26.))
            .overflow_hidden()
            .bg(c(PAPER))
            .border_1()
            .border_color(ca(INK, 0.12))
            .font_family(crate::core::tongue::face())
            .text_color(ink)
            .map(|d| if up { d.children(rows).child(card) } else { d.child(card).children(rows) })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{TEXT, place, sized, upward};
    const TWO: [(f32, f32, f32, f32); 2] = [(0., 0., 1920., 1040.), (-1280., 0., 1280., 1024.)];
    #[test]
    fn stays_where_it_was_or_comes_back() {
        let s = (372., 108.);
        assert_eq!(place(None, s, &TWO), ((1524., 908.), 0));
        assert_eq!(place(Some([100, 200]), s, &TWO), ((100., 200.), 0));
        assert_eq!(place(Some([-900, 50]), s, &TWO), ((-900., 50.), 1));
        // 露出屏幕一点，拉回来
        assert_eq!(place(Some([1700, 980]), s, &TWO), ((1548., 932.), 0));
        // 那块屏幕拔掉了
        assert_eq!(place(Some([-900, 50]), s, &TWO[..1]), ((1524., 908.), 0));
    }
    #[test]
    fn list_opens_where_there_is_room() {
        assert!(!upward(100., 108., 300., 0., 1040.));
        assert!(upward(900., 108., 300., 0., 1040.));
        // 上下都放不下，还是往下
        assert!(!upward(200., 108., 300., 0., 500.));
    }
    #[test]
    fn long_lines_take_two_rows() {
        assert_eq!(sized("短短的一句"), (17., false));
        assert_eq!(sized(&"字".repeat((TEXT / 17.) as usize + 1)), (14.5, true));
        assert_eq!(sized(&"字".repeat(40)), (13., true));
    }
}
