//! 小窗模式：主窗口藏起来，换成一张置顶、不进任务栏的小卡；点封面或双击切回去。内容都取自主界面，这里只管怎么摆。
use super::widgets::px;
use super::{ease::sung, look, shell::*, widgets::*};
use crate::core::{api::Op, desk, lyric::Line};
use gpui_kit::{prelude::*, *};

/// 小窗的大小，随界面缩放
const W: f32 = 372.;
const H: f32 = 108.;
/// 封面边长；右边一栏和它同高
const ART: f32 = 84.;
/// 右边一栏的宽
const TEXT: f32 = W - 12. - ART - 14. - 14.;

pub struct Mini {
    shell: Entity<Shell>,
    zoom: u32,
}
/// 主界面手里的小窗
#[derive(Default)]
pub struct Held {
    /// 正在用小窗；窗口可能还在建
    pub on: bool,
    /// 左上角在桌面上的位置
    pub at: Option<[i32; 2]>,
    /// 演示截图时当作鼠标停在上面
    pub over: bool,
    busy: bool,
    win: Option<(AnyWindowHandle, Entity<Mini>)>,
}

impl Held {
    pub fn new(at: Option<[i32; 2]>) -> Self {
        Self { at, ..Default::default() }
    }
}

fn full(zoom: u32) -> (f32, f32) {
    (W * zoom as f32 / 100., H * zoom as f32 / 100.)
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
    div().id(id).occlude().role(Role::Button).aria_label(label).relative().flex().flex_none().items_center().justify_center().size(px(40.)).rounded_full().cursor_pointer().child(icon(name, 20., color))
}

/// 定下窗口的样式、位置和大小。会触发窗口消息，等手头的事做完再改
fn settle(at: Point<Pixels>, zoom: u32, window: &Window, cx: &mut App) {
    let Some(win) = hwnd(window) else { return };
    let (k, (w, tall)) = (window.scale_factor(), full(zoom));
    let whole = [f32::from(at.x), f32::from(at.y), w, tall].map(|v| (v * k).round() as i32);
    cx.spawn(async move |_| desk::bare(win, whole.into())).detach()
}

impl Mini {
    fn new(shell: Entity<Shell>, zoom: u32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        cx.observe_window_bounds(window, |t, w, cx| {
            let p = w.bounds().origin;
            let at = Some([f32::from(p.x).round() as i32, f32::from(p.y).round() as i32]);
            t.shell.update(cx, |s, _| s.mini.at = at)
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
            settle(window.bounds().origin, zoom, window, cx)
        }
        let over = window.is_window_hovered();
        self.shell.update(cx, |t, cx| t.mini_card(over, cx))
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
            kind: WindowKind::PopUp,
            is_resizable: false,
            is_minimizable: false,
            display_id: shown.get(i).map(|d| d.id()),
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let opened = gpui_kit::open_window(options, cx, move |w, cx| {
            w.set_window_title("一起听");
            settle(at, zoom, w, cx);
            cx.new(|cx| Mini::new(me, zoom, w, cx))
        });
        cx.spawn(async move |this, cx| {
            let got = opened.await;
            let _ = this.update(cx, |t, cx| {
                t.mini.busy = false;
                match got {
                    Ok(win) => {
                        // 最外层默认刷一层白，圆角外面会露出来
                        if let Some(root) = win.0.downcast::<base::Root>() {
                            cx.defer(move |cx| {
                                let _ = root.update(cx, |r, _, cx| {
                                    r.style().background = Some(transparent_black().into());
                                    cx.notify()
                                });
                            })
                        }
                        t.mini.win = Some(win);
                        // 还没建好就又切回去了
                        if t.mini.on { t.step_aside(cx) } else { t.shut_mini(cx) }
                    }
                    Err(_) => {
                        t.mini.on = false;
                        t.tell("小窗没有打开，请再试一次", cx)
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
            if self.moving() { m.update(cx, |_, cx| cx.notify()) }
        }
    }

    /// 封面在左；右边从上到下是歌名、这一句、译文或下一句、进度。
    /// 鼠标移上来时，下面两样换成按钮，歌名和这一句的位置不动
    fn mini_card(&mut self, over: bool, cx: &mut Context<Self>) -> AnyElement {
        let over = over || self.mini.over;
        let song = self.now().cloned();
        let (solo, night) = (self.mode == Mode::Solo, look::dark());
        let art = match &song {
            Some(s) => self.cov(&s.cover, &s.name, ART, if solo { 20. } else { ART / 2. }, cx),
            None => div().size(px(ART)).rounded(px(20.)).bg(ca(INK, 0.08)).flex().items_center().justify_center().child(icon("disc", 28., c(SUB))).into_any_element(),
        };
        let art = div().id("mini-art").occlude().role(Role::Button).aria_label("回到主窗口").flex_none().size(px(ART)).cursor_pointer().child(art).on_click(cx.listener(|t, _, _, cx| t.come_back(cx)));

        let at = self.line();
        let line: Option<Line> = at.map(|i| self.lines[i].clone()).filter(|l| !l.text.trim().is_empty());
        let next = self.lines.iter().skip(at.map_or(0, |i| i + 1)).find(|l| !l.text.trim().is_empty()).map(|l| l.text.clone());
        let (name, by) = song.as_ref().map_or((if self.room.is_some() { "房间里还没有歌" } else { "还没有在放的歌" }.to_string(), String::new()), |s| (s.name.clone(), s.artist.clone()));
        // 没有可唱的句子时，歌名就是主角
        let (head, main, low) = match &line {
            Some(l) => (if by.is_empty() { name } else { format!("{name} · {by}") }, l.text.clone(), if self.translate && !l.tr.is_empty() { l.tr.clone() } else { next.unwrap_or_default() }),
            None => (by, name, next.unwrap_or_else(|| if song.is_some() { "还没有取到歌词".into() } else { String::new() })),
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
        let mut side = div().flex_none().w(px(TEXT)).h(px(ART)).flex().flex_col().child(note.map_or_else(|| small(head), |m| small(m).text_color(ink).font_weight(FontWeight::BOLD))).child(text);
        if over {
            let key = |id: &'static str, name: &str, label: &'static str| tint(quiet(id, name, label, ink));
            let mut keys = div().flex().items_center().w_full().h(px(40.));
            if solo && song.is_some() { keys = keys.child(key("mini-prev", "prev", "上一首").on_click(cx.listener(|t, _, _, cx| t.step(-1, cx)))) }
            if song.is_some() {
                let say = match (solo, self.playing) {
                    (true, true) => "暂停",
                    (true, false) => "播放",
                    (false, true) => "只暂停我的声音",
                    (false, false) => "听房间的声音",
                };
                keys = keys.child(key("mini-play", if self.playing { "pause" } else { "play" }, say).on_click(cx.listener(|t, _, _, cx| t.toggle(cx))))
            }
            if solo && song.is_some() { keys = keys.child(key("mini-next", "next", "下一首").on_click(cx.listener(|t, _, _, cx| t.step(1, cx)))) }
            // 房间里才有的点亮。和坞里那盏是同一个：点亮过是实心暖色，角标是一共几次
            if let Some(n) = self.room.as_ref().and_then(|r| r.now.as_ref()).filter(|_| !solo) {
                let (lit, mine) = (n.lit, self.lit.contains(&n.biz_id));
                let (mark, say) = if mine { (c(LAMP_INK), "你点亮过这首歌") } else { (if night { c(LAMP) } else { raw(0x8A4A12) }, "点亮这首歌") };
                let lamp = quiet("mini-lamp", "lamp", say, mark);
                let lamp = if mine { lamp.bg(c(LAMP)).hover(|s| s.bg(c(0xF4B880))) } else { tint(lamp) };
                keys = keys.gap(px(4.)).child(
                    lamp.when(lit > 0, |d| d.child(div().absolute().right(px(-4.)).top(px(0.)).min_w(px(16.)).px(px(4.)).rounded(px(8.)).bg(ink).text_color(c(PAPER)).text_size(px(11.)).line_height(px(16.)).font_weight(FontWeight::BOLD).text_center().child(short(lit))))
                        .on_click(cx.listener(|t, _, _, cx| t.on_current(Op::Light, cx))),
                )
            }
            side = side.child(keys.child(div().flex_1()).child(key("mini-shut", "x", "关闭").on_click(cx.listener(|t, _, _, cx| t.close_mini(cx)))))
        } else {
            let total = song.as_ref().map_or(0, |s| s.ms);
            let part = if total > 0 { (self.position() as f32 / total as f32).clamp(0., 1.) } else { 0. };
            side = side
                .when(!two, |d| d.child(small(low)))
                .child(div().flex_1())
                .when(total > 0, |d| d.child(div().flex_none().w_full().h(px(3.)).rounded_full().bg(ca(INK, 0.12)).child(div().h_full().w(relative(part)).rounded_full().bg(c(RIVER)))))
        }
        div()
            .id("mini")
            .size_full()
            .flex()
            .items_center()
            .gap(px(14.))
            .pl(px(12.))
            .rounded(px(26.))
            .overflow_hidden()
            .bg(c(PAPER))
            .border_1()
            .border_color(ca(INK, 0.12))
            .font_family("Microsoft YaHei UI")
            .text_color(ink)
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
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{TEXT, place, sized};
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
    fn long_lines_take_two_rows() {
        assert_eq!(sized("短短的一句"), (17., false));
        assert_eq!(sized(&"字".repeat((TEXT / 17.) as usize + 1)), (14.5, true));
        assert_eq!(sized(&"字".repeat(40)), (13., true));
    }
}
