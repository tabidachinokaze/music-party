//! 让版面跟着窗口走的几样东西：歌词按高度排、窄屏翻面、滚到底自己取、滚轮调音量、任意一首歌的评论。
use crate::core::tongue::tr;
use crate::tf;
use super::widgets::px;
use super::{look, motion::{ROLL, Roll, ease}, notes::Notes, shell::*, widgets::*};
use crate::core::{lyric::Line, model::Song};
use gpui_kit::{prelude::*, *};
use std::{
    ops::Range,
    time::{Duration, Instant},
};

/// 歌词的字号与间距
#[derive(Clone, Copy)]
pub struct Type {
    pub big: f32,
    pub small: f32,
    pub tr: f32,
    pub gap: f32,
    pub center: bool,
    /// 全屏歌词的深色底
    pub night: bool,
}
pub const LYRIC: Type = Type { big: 23., small: 17., tr: 13., gap: 14., center: false, night: false };
const LEAD: f32 = 1.4;

/// 一段文字折行后大约多高
fn tall(text: &str, size: f32, width: f32) -> f32 {
    let w: f32 = text.chars().map(|c| if c.is_ascii() { 0.58 } else { 1. }).sum::<f32>() * size;
    (w / width.max(1.)).ceil().max(1.) * size * LEAD
}
/// 在 `room` 的高度里放得下哪几句。跟唱时 `at` 是当前句，上面留大约三分之一；翻看时 `at` 是首句
fn span(tall: &[f32], gap: f32, room: f32, at: usize, follow: bool) -> Range<usize> {
    if tall.is_empty() {
        return 0..0;
    }
    let at = at.min(tall.len() - 1);
    let (mut from, mut to, mut used) = (at, at + 1, tall[at]);
    let mut above = 0.;
    while follow && from > 0 && above + tall[from - 1] + gap <= room * 0.36 && used + tall[from - 1] + gap <= room {
        from -= 1;
        above += tall[from] + gap;
        used += tall[from] + gap
    }
    while to < tall.len() && used + tall[to] + gap <= room {
        used += tall[to] + gap;
        to += 1
    }
    // 到结尾了，下面空出来的给前面的句子
    while to == tall.len() && from > 0 && used + tall[from - 1] + gap <= room {
        from -= 1;
        used += tall[from] + gap
    }
    from..to
}

/// 当前句：唱过的字亮，没唱到的字淡，正在唱的那个慢慢变亮。字的大小位置都不动。
/// 淡色由外层给，而且不能半透明：叠色时透明度取的是底下那层
pub(super) fn sung(l: &Line, ms: u64, ink: Hsla) -> StyledText {
    let (done, part) = l.sung(ms);
    let paint = |color: Hsla| HighlightStyle { color: Some(color), ..Default::default() };
    let past = (done > 0).then(|| (0..done, paint(ink)));
    StyledText::new(l.text.clone()).with_highlights(past.into_iter().chain(part.map(|(r, k)| (r, paint(ink.opacity(k))))))
}

/// 列表取完了
pub(super) const NO_MORE: &str = "没有更多了";
/// 内容比看得见的地方长，能滚动
pub(super) fn rolls(s: &ScrollHandle) -> Option<bool> {
    Some(f32::from(s.max_offset().y) > 0.)
}
/// 回到顶部的按钮浮在列表下边正中时，留出它的位置，不压住末尾的字
pub(super) fn clear_up(d: Div) -> Div {
    d.h(px(96.)).pb(px(52.))
}
/// 列表末尾现在的样子
#[derive(Clone, Copy, PartialEq)]
pub enum End {
    Done,
    Busy,
    More,
    Bad,
}
impl End {
    pub fn of(busy: bool, bad: bool, more: bool) -> Self {
        if busy { End::Busy } else if bad { End::Bad } else if more { End::More } else { End::Done }
    }
}

impl Shell {
    // —— 歌词 ——

    /// 一句下面跟着的小字：罗马音，再是译文
    pub(super) fn under<'a>(&self, l: &'a Line) -> impl Iterator<Item = &'a str> {
        [(self.romaji, &l.ro), (self.translate, &l.tr)].into_iter().filter(|x| x.0 && !x.1.is_empty()).map(|x| x.1.as_str())
    }
    /// 译文按钮：没有罗马音的歌点一下开或关，有的依次是译文、罗马音、都显示、都不显示
    pub(super) fn trans_btn(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let has = self.lines.iter().any(|l| !l.ro.is_empty());
        let on = self.translate || (self.romaji && has);
        let label = match (self.translate, self.romaji && has) {
            (false, false) => tr("显示译文"),
            (true, false) if has => tr("正在显示译文，点一下换成罗马音"),
            (true, false) => tr("隐藏译文"),
            (false, true) => tr("正在显示罗马音，点一下加上译文"),
            (true, true) => tr("正在显示罗马音和译文，点一下都隐藏"),
        };
        tint(ic(id, "trans", label, c(if on { 0x8A4A12 } else { INK }))).on_click(cx.listener(move |t, _, _, cx| {
            if !has {
                t.translate = !t.translate;
                return cx.notify();
            }
            (t.translate, t.romaji) = match (t.translate, t.romaji) {
                (false, false) => (true, false),
                (true, false) => (false, true),
                (false, true) => (true, true),
                (true, true) => (false, false),
            };
            let now = match (t.translate, t.romaji) {
                (true, true) => tr("显示罗马音和译文"),
                (true, false) => tr("显示译文"),
                (false, true) => tr("显示罗马音"),
                (false, false) => tr("只显示原文"),
            };
            t.tell(now, cx)
        }))
    }

    /// 歌词窗口：高度里放得下几句就放几句。滚轮翻看；自己听时双击一句就从那里放
    pub(super) fn words(&self, w: f32, h: f32, t: Type, cx: &mut Context<Self>) -> Div {
        let (ink, soft) = if t.night { (c(0xFFE6BF), wt(0.76)) } else { (c(INK), c(SUB)) };
        // 还没唱到的字
        let dim = raw(if t.night { 0x7F9AA6 } else if look::dark() { 0x66818D } else { 0x8AA2AD });
        let out = div().flex().flex_col().w_full().h(px(h)).overflow_hidden().gap(px(t.gap)).when(t.center, |d| d.items_center().justify_center().text_center());
        if self.lines.is_empty() {
            // 截图时有意不取歌词，不要写成没取到
            #[cfg(feature = "shot")]
            if crate::core::mask::on() { return out }
            return out.child(div().text_size(px(t.small + 3.)).text_color(soft).font_weight(FontWeight::MEDIUM).child(if self.now().is_some() { tr("还没有取到歌词") } else { "" }));
        }
        self.words_at.set(Some(Instant::now()));
        let (cur, solo, now) = (self.line(), self.mode == Mode::Solo, self.heard_at());
        let high: Vec<_> = self
            .lines
            .iter()
            .enumerate()
            .map(|(i, l)| tall(&l.text, if Some(i) == cur { t.big * 1.04 } else { t.small }, w) + self.under(l).map(|x| tall(x, t.tr, w)).sum::<f32>())
            .collect();
        let last = span(&high, t.gap, h, high.len() - 1, false).start;
        let see = match self.peek {
            Some((at, _)) => span(&high, t.gap, h, (at.round().max(0.) as usize).min(last), false),
            None => span(&high, t.gap, h, cur.unwrap_or(0), true),
        };
        let first = see.start;
        // 唱到下一句时整块往上滚：滚过去的那句先留着，从它的位置接着走。居中排的没有固定的顶，不滚
        let roll = Roll::turn(self.roll.get(), self.lines_for, first, t.center || self.peek.is_some(), Instant::now());
        self.roll.set(Some(roll));
        let from = roll.from();
        let up = high[from..first].iter().sum::<f32>() + t.gap * (first - from) as f32;
        // 上一句缩小让出的高度，正好给这一句变大用，上下几句都从原来的位置接着走
        let gap = t.gap;
        let mut out = out.on_scroll(cx.listener(move |t: &mut Self, e: &ScrollEvent, _, cx| {
            let by = f32::from(e.delta.pixel_delta(gpui_kit::px(20.)).y) / 40.;
            let at = t.peek.map_or(first as f32, |p| p.0);
            t.peek = (last > 0).then(|| ((at - by).clamp(0., last as f32), Instant::now()));
            cx.notify()
        }));
        if from < first {
            out = out.child(div().flex_none().h(px(0.)).with_animation(("roll", first), ease(ROLL), move |d, t| d.mt(px(-up * t)).mb(px(-gap))))
        }
        for (i, l) in self.lines.iter().enumerate().take(see.end).skip(from) {
            let (on, at) = (Some(i) == cur, l.at);
            let over = if t.night { wt(1.) } else { c(LINK) };
            let one = self.with_copy(
                div()
                    .id(("line", i))
                    .flex_none()
                    .max_w_full()
                    .when(solo, |d| d.role(Role::Button).aria_label(tf!("双击从“{}”开始", l.text)).hover(move |s| s.text_color(over)).on_click(cx.listener(move |t, e: &ClickEvent, _, cx| if e.click_count() == 2 { t.jump(at, cx) })))
                    .text_size(px(if on { t.big } else { t.small }))
                    .line_height(relative(LEAD))
                    .font_weight(if on { FontWeight::BOLD } else { FontWeight::NORMAL })
                    .text_color(if on && !l.words.is_empty() { dim } else if on { ink } else { soft })
                    .child(if on && !l.words.is_empty() { sung(l, now, ink).into_any_element() } else { l.text.clone().into_any_element() })
                    .children(self.under(l).map(|x| div().text_size(px(t.tr)).font_weight(FontWeight::NORMAL).text_color(soft).child(x.to_string()))),
                move |t| t.line_bits(i),
                cx,
            );
            out = out.child(one);
        }
        out
    }

    // —— 窄屏：封面与歌词是同一块地方的两面 ——

    /// 点一下翻面。`front` 为封面那一面；两面一样大，翻的时候别的东西不动
    pub(super) fn sides(&mut self, w: f32, h: f32, front: AnyElement, cx: &mut Context<Self>) -> Div {
        let back = self.flipped;
        let face = if back { self.words(w, h, Type { center: true, gap: 12., ..LYRIC }, cx).into_any_element() } else { front };
        let face = div().size_full().flex().items_center().justify_center().child(face).with_animation(("side-in", back as usize), Animation::new(Duration::from_millis(220)), |d, t| d.opacity(t));
        let dot = |on: bool| div().size(px(6.)).rounded_full().bg(if on { c(LAMP) } else { ca(INK, 0.28) });
        div()
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .w_full()
            .child(
                div()
                    .id("sides")
                    .role(Role::Button)
                    .aria_label(if back { tr("翻回封面") } else { tr("翻到歌词") })
                    .w_full()
                    .h(px(h))
                    .cursor_pointer()
                    .on_click(cx.listener(|t, e: &ClickEvent, _, cx| t.flip(e.click_count(), cx)))
                    .child(face),
            )
            .child(div().flex().items_center().justify_center().gap(px(7.)).h(px(18.)).child(dot(!back)).child(dot(back)))
    }
    fn flip(&mut self, clicks: usize, cx: &mut Context<Self>) {
        self.flip_seq += 1;
        if clicks > 1 {
            return;
        }
        // 自己听时歌词能双击跳转，等一下，确定不是双击再翻
        if !self.flipped || self.mode == Mode::Room {
            self.flipped = !self.flipped;
            return cx.notify();
        }
        let n = self.flip_seq;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(320)).await;
            this.update(cx, |t, cx| {
                if t.flip_seq == n {
                    t.flipped = false;
                    cx.notify()
                }
            })
            .ok();
        })
        .detach()
    }

    // —— 滚到底自己取 ——

    /// 放在列表末尾：快滚到时调用 `go`；失败了才要点一下。
    /// `long` 是列表长到能滚动，取完了要说一声；列表还空着时给 `None`，和别的说明一样靠左
    pub(super) fn end(&self, id: &'static str, end: End, long: Option<bool>, go: fn(&mut Self, &mut Context<Self>), cx: &mut Context<Self>) -> Option<Div> {
        let line = div().relative().flex().flex_none().items_center().h(px(44.)).when(long.is_some(), |d| d.justify_center());
        match end {
            End::Done => (long == Some(true)).then(|| line.child(tiny(tr(NO_MORE)))),
            End::Busy => Some(line.child(sub(tr("正在取…")))),
            End::Bad => Some(line.child(txt(id, tr("没有取到，再试一次")).on_click(cx.listener(move |t, _, _, cx| go(t, cx))))),
            End::More => {
                let me = cx.weak_entity();
                let watch = canvas(
                    move |b, w, _| {
                        // 离看得见的下边还有一段就开始取，滚过去时已经有了
                        if b.origin.y < w.content_mask().bounds.bottom() + px(500.) {
                            w.on_next_frame(move |_, cx| {
                                me.update(cx, |t, cx| go(t, cx)).ok();
                            })
                        }
                    },
                    |_, _, _, _| {},
                );
                Some(line.child(watch.absolute().top_0().left_0().w_full().h(px(1.))).child(sub(tr("正在取…"))))
            }
        }
    }
    pub(super) fn show_more(&mut self, cx: &mut Context<Self>) {
        self.shown += 60;
        cx.notify()
    }

    // —— 音量 ——

    pub(super) fn set_volume(&mut self, v: f32, window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let v = v.clamp(0., 100.);
        self.vol.update(cx, |s, cx| s.set_value(v, window, cx));
        self.audio.volume(self.loudness(v));
        cx.notify();
        v
    }
    /// 滚轮一格 5%；`open` 为收起的音量按钮，滚的时候把滑块亮出来
    pub(super) fn vol_wheel(open: bool, cx: &mut Context<Self>) -> impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |t: &mut Self, e: &ScrollEvent, w, cx| {
            cx.stop_propagation();
            let by = match e.delta {
                ScrollDelta::Lines(d) => d.y.clamp(-1., 1.) * 5.,
                ScrollDelta::Pixels(d) => f32::from(d.y) / 8.,
            };
            t.vol_open |= open;
            let v = t.vol.read(cx).value().start() + by;
            t.set_volume(v, w, cx);
        })
    }

    // —— 任意一首歌的评论 ——

    pub(super) fn open_notes(&mut self, song: Song, cx: &mut Context<Self>) {
        // 正在放的那首，右栏就有
        if self.page == Page::Player && self.now().is_some_and(|n| n.id == song.id) && self.note_of.is_none() {
            self.side = Side::Comments;
            self.drawer = true;
            return cx.notify();
        }
        if self.note_of.is_none() {
            let seq = self.notes.seq;
            self.notes_kept = std::mem::replace(&mut self.notes, Notes { seq, ..Default::default() })
        }
        self.load_notes(song.id, false, cx);
        self.note_of = Some(song);
        cx.notify()
    }
    /// 收起评论，换回正在放的那首的
    pub(super) fn drop_notes(&mut self) {
        if self.note_of.take().is_none() {
            return;
        }
        let seq = self.notes.seq + 1;
        self.notes = Notes { seq, ..std::mem::take(&mut self.notes_kept) };
        self.aside_scroll = ScrollHandle::new();
        // 没取完，或期间换了歌：下次进播放页重新取
        if self.notes.busy || self.notes.song != self.extra_for {
            self.extra_for = 0
        }
    }
    pub(super) fn close_notes(&mut self, cx: &mut Context<Self>) {
        self.drop_notes();
        if self.page == Page::Player {
            self.load_extra(cx)
        }
        cx.notify()
    }
    pub(super) fn notes_sheet(&mut self, s: &Song, cx: &mut Context<Self>) -> AnyElement {
        let art = self.cov(&s.cover, &s.name, 44., 12., cx);
        let shut = tint(ic("notes-x", "x", tr("收起评论"), c(INK))).on_click(cx.listener(|t, _, _, cx| t.close_notes(cx)));
        let head = div().flex().flex_none().items_center().gap(px(12.)).h(px(52.)).child(art).child(self.song_pair("notes-ar".into(), s, cx)).child(shut);
        div().size_full().flex().flex_col().gap(px(4.)).child(head).child(self.notes_body(cx)).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{span, tall};

    #[test]
    fn lines_fill_the_height() {
        let l = [40.; 20];
        // 每句连间距 50：上面放得下 3 句，一共 9 句
        assert_eq!(span(&l, 10., 450., 10, true), 7..16);
        // 开头和结尾也填满
        assert_eq!(span(&l, 10., 450., 0, true), 0..9);
        assert_eq!(span(&l, 10., 450., 19, true), 11..20);
        // 翻看时从指定那句开始
        assert_eq!(span(&l, 10., 450., 5, false), 5..14);
        // 再矮也留着当前句
        assert_eq!(span(&l, 10., 10., 5, true), 5..6);
        assert_eq!(span(&[], 10., 450., 0, true), 0..0);
    }
    #[test]
    fn long_lines_wrap() {
        assert_eq!(tall("一二三四五", 10., 50.), 14.);
        assert_eq!(tall("一二三四五六", 10., 50.), 28.);
    }
}
