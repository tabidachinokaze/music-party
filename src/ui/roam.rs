//! 长列表里走动：只画看得见的行、回到顶部、定位正在放的歌；以及能逐个点开的歌手名。
use crate::core::tongue::tr;
use super::widgets::px;
use super::{look::zoom, profile::View, shell::*, widgets::*};
use crate::core::model::{Kind, Song};
use gpui_kit::{prelude::*, *};
use std::{cell::Cell, ops::Range, rc::Rc};

/// 歌曲行的高度
pub const ROW: f32 = 52.;

/// 该画第几行到第几行。长度都是屏幕像素；`top` 为列表开头在滚动内容里的位置
pub(super) fn window_of(offset: f32, view: f32, top: f32, row: f32, n: usize) -> Range<usize> {
    let from = -offset - top;
    let a = ((from / row).floor() - 8.).max(0.) as usize;
    let b = ((from + view) / row).ceil().max(0.) as usize + 8;
    a.min(n)..b.min(n)
}
pub(super) fn high(s: &ScrollHandle) -> f32 {
    let h = f32::from(s.bounds().size.height);
    // 第一次画时还不知道有多高
    if h > 0. { h } else { 1200. * zoom() }
}
/// 占住没画出来的行
pub fn gap(n: usize) -> Div {
    div().flex_none().h(px(ROW * n as f32))
}

impl Shell {
    pub(super) fn seen_rows(&self, n: usize) -> Range<usize> {
        window_of(f32::from(self.list_scroll.offset().y), high(&self.list_scroll), self.list_top.get(), ROW * zoom(), n)
    }
    /// 放在列表开头，记下它在滚动内容里的位置
    pub(super) fn mark_top(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (top, scroll, me): (Rc<Cell<f32>>, _, _) = (self.list_top.clone(), self.list_scroll.clone(), cx.weak_entity());
        canvas(
            move |b, w, _| {
                let y = f32::from(b.origin.y - scroll.bounds().origin.y - scroll.offset().y);
                if (y - top.get()).abs() > 1. {
                    top.set(y);
                    w.on_next_frame(move |_, cx| {
                        me.update(cx, |_, cx| cx.notify()).ok();
                    })
                }
            },
            |_, _, _, _| {},
        )
        .w_full()
        .h(px(0.))
    }

    // —— 定位正在放的歌 ——

    /// 打开的列表里，正在放的是第几首
    fn here(&self) -> Option<usize> {
        let id = self.now()?.id;
        self.list.as_ref()?.songs.iter().position(|s| s.id == id)
    }
    /// 当前页面里能不能找到正在放的歌
    fn findable(&self) -> bool {
        let Some(id) = self.now().map(|s| s.id) else { return false };
        match self.page {
            _ if self.on_songs() => self.sel.is_none() && self.tidy.is_none() && (self.here().is_some() || self.list.as_ref().is_some_and(|l| l.rest.contains(&id))),
            Page::Search => self.found.tab == 0 && self.found.hits[0].got.songs.iter().any(|s| s.id == id),
            Page::Library => self.who.view == View::Heard && self.heard.iter().any(|h| h.song.id == id),
            _ => false,
        }
    }
    /// 正在放的那行就在眼前，不用再定位
    fn in_view(&self) -> bool {
        let row = ROW * zoom();
        let see = |s: &ScrollHandle, y: f32| {
            let at = y + f32::from(s.offset().y);
            at >= 0. && at + row < high(s) - 150. * zoom()
        };
        match self.page {
            _ if self.on_songs() => self.here().is_some_and(|i| see(&self.list_scroll, self.list_top.get() + row * i as f32)),
            Page::Search => self.now().and_then(|n| self.found.hits[0].got.songs.iter().position(|s| s.id == n.id)).is_some_and(|i| see(&self.search_scroll, row * i as f32)),
            _ => false,
        }
    }
    /// 滚到正在放的那首，停在窗口偏上的位置
    pub(super) fn locate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.now().map(|s| s.id) else { return };
        let row = ROW * zoom();
        let to = |s: &ScrollHandle, y: f32| s.set_offset(point(s.offset().x, gpui_kit::px((high(s) * 0.3 - y).min(0.))));
        match self.page {
            _ if self.on_songs() => match self.here() {
                Some(i) => to(&self.list_scroll, self.list_top.get() + row * i as f32),
                // 还没取到那一段，先取
                None => {
                    self.finding = true;
                    self.more_songs(cx);
                    self.tell(tr("正在取后面的歌"), cx)
                }
            },
            Page::Search => if let Some(i) = self.found.hits[0].got.songs.iter().position(|s| s.id == id) { to(&self.search_scroll, row * i as f32) },
            Page::Library => {
                let Some(i) = self.heard.iter().position(|h| h.song.id == id) else { return };
                self.shown = self.shown.max(i + 20);
                let (scroll, anchor) = (self.list_scroll.clone(), ScrollAnchor::for_handle(self.list_scroll.clone()));
                self.anchor = Some(anchor.clone());
                let me = cx.weak_entity();
                // 这里有日期分隔，先画一遍，知道那一行在哪里，再滚过去
                window.on_next_frame(move |w, cx| {
                    anchor.scroll_to(w, cx);
                    w.on_next_frame(move |_, cx| {
                        let at = scroll.offset();
                        scroll.set_offset(point(at.x, (at.y + scroll.bounds().size.height * 0.3).min(gpui_kit::px(0.))));
                        me.update(cx, |_, cx| cx.notify()).ok();
                    })
                })
            }
            _ => {}
        }
        cx.notify()
    }
    /// 取歌单里还没取的歌。平时一次 200 首；要定位时直接取到那一首
    pub(super) fn more_songs(&mut self, cx: &mut Context<Self>) {
        if self.next_songs().is_some() {
            return self.more_singer(cx);
        }
        let now = self.now().map(|s| s.id).filter(|_| self.finding);
        let Some(l) = self.list.as_ref().filter(|l| !l.rest.is_empty()) else { return self.finding = false };
        let far = now.and_then(|id| l.rest.iter().position(|i| *i == id)).map_or(200, |i| (i + 20).clamp(200, 500));
        let ids: Vec<_> = l.rest.iter().take(far).copied().collect();
        if !self.busy.insert("more".into()) {
            return;
        }
        self.more_off = false;
        // 期间可能换成了只看都喜欢的，靠还没取的那一段来认
        let (a, open, n) = (self.api.clone(), self.open, ids.len());
        let ask = ids.clone();
        self.run(cx, async move { a.songs(&ask).await }, move |t, r, cx| {
            t.busy.remove("more");
            match r {
                Ok(s) => {
                    let Some(l) = t.list.as_mut().filter(|l| l.card.id == open.1 && t.open == open && l.rest.starts_with(&ids)) else { return t.finding = false };
                    std::sync::Arc::make_mut(&mut l.songs).extend(s);
                    l.rest.drain(..n.min(l.rest.len()));
                    if t.finding {
                        if let Some(i) = t.here() {
                            t.finding = false;
                            let y = t.list_top.get() + ROW * zoom() * i as f32;
                            let s = t.list_scroll.clone();
                            // 等新的行撑开高度再滚
                            cx.spawn(async move |this, cx| {
                                cx.background_executor().timer(std::time::Duration::from_millis(60)).await;
                                s.set_offset(point(s.offset().x, gpui_kit::px((high(&s) * 0.3 - y).min(0.))));
                                this.update(cx, |_, cx| cx.notify()).ok();
                            })
                            .detach()
                        } else {
                            t.more_songs(cx)
                        }
                    }
                }
                Err(e) => {
                    (t.finding, t.more_off) = (false, true);
                    t.fail(e, cx)
                }
            }
        })
    }

    /// 从打开的歌单开始放时，没取到的歌在后台补进队列
    pub(super) fn follow_on(&mut self, cx: &mut Context<Self>) {
        if (self.follow.is_empty() && self.tail.is_none()) || self.mode != Mode::Solo || !self.playing || !self.busy.insert("follow".into()) {
            return;
        }
        if self.follow.is_empty() {
            return self.follow_tail(cx);
        }
        let ids: Vec<_> = self.follow.iter().take(300).copied().collect();
        let (a, ask) = (self.api.clone(), ids.clone());
        self.run(cx, async move { a.songs(&ask).await }, move |t, r, _| {
            t.busy.remove("follow");
            // 期间换了列表就不要了
            if !t.follow.starts_with(&ids) {
                return;
            }
            match r {
                Ok(s) => {
                    t.follow.drain(..ids.len());
                    t.queue.extend(s.into_iter().filter(|s| !s.dead))
                }
                // 不反复重试
                Err(_) => t.follow.clear(),
            }
        })
    }

    // —— 右下角：定位、回到顶部 ——

    pub(super) fn floats(&mut self, fit: Fit, cx: &mut Context<Self>) -> Option<Div> {
        let scroll = match self.page {
            Page::List | Page::Library | Page::User => &self.list_scroll,
            Page::Search => &self.search_scroll,
            Page::Home => &self.home_scroll,
            _ => return None,
        }
        .clone();
        let (find, far) = (self.findable() && !self.in_view(), f32::from(scroll.offset().y) < -480. * zoom());
        if !find && !far {
            return None;
        }
        // 宽窗口放在内容右边的空白里，不挡住每行末尾
        let right = if fit.w >= 960. { fit.pad - 44. } else { 12. };
        Some(
            div()
                .absolute()
                .right(px(right))
                .bottom(px(if fit.phone() { 154. } else { 108. }))
                .flex()
                .flex_col()
                .gap(px(8.))
                .when(find, |d| d.child(float("locate", "aim", tr("找到正在放的歌")).on_click(cx.listener(|t, _, w, cx| t.locate(w, cx)))))
                .when(far, |d| d.child(up_btn(scroll, cx))),
        )
    }

    // —— 歌手 ——

    /// 歌手名，每位都能点开；`tail` 接在后面，不能点
    pub(super) fn singers(&self, key: String, all: &[(String, u64)], tail: &str, size: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let key = SharedString::from(key);
        let (mut text, mut spots, mut ids) = (String::new(), vec![], vec![]);
        for (i, (name, id)) in all.iter().enumerate() {
            if i > 0 {
                text += " / "
            }
            let from = text.len();
            text += name;
            if *id > 0 {
                spots.push(from..text.len());
                ids.push(*id)
            }
        }
        text += tail;
        let lit = self.over.as_ref().filter(|o| o.0 == key).and_then(|o| spots.get(o.1)).cloned();
        let line = HighlightStyle { underline: Some(UnderlineStyle { thickness: px(1.), color: Some(c(SUB)), wavy: false }), ..Default::default() };
        let words = StyledText::new(text).with_highlights(lit.map(|r| (r, line)));
        let (me, me2, k, ranges) = (cx.weak_entity(), cx.weak_entity(), key.clone(), spots.clone());
        let link = InteractiveText::new(key.clone(), words)
            .on_click(spots, move |i, _, cx| {
                // 所在的行可能也能点，别一起触发
                cx.stop_propagation();
                me.update(cx, |t, cx| {
                    t.over = None;
                    t.open_list(ids[i], Kind::Artist, cx)
                })
                .ok();
            })
            .on_hover(move |at, _, _, cx| {
                let hit = at.and_then(|x| ranges.iter().position(|r| r.contains(&x))).map(|i| (k.clone(), i));
                me2.update(cx, |t, cx| {
                    if t.over != hit {
                        t.over = hit;
                        cx.notify()
                    }
                })
                .ok();
            });
        div().id(SharedString::from(format!("{key}-box"))).min_w_0().max_w_full().truncate().text_size(px(size)).text_color(c(SUB)).child(link).on_hover(cx.listener(move |t, on: &bool, _, cx| {
            if !on && t.over.as_ref().is_some_and(|o| o.0 == key) {
                t.over = None;
                cx.notify()
            }
        }))
    }
    /// 歌名一行，能点的歌手一行
    pub(super) fn song_pair(&self, key: String, s: &Song, cx: &mut Context<Self>) -> Div {
        div().flex_1().min_w_0().child(div().font_weight(FontWeight::MEDIUM).truncate().child(s.name.clone())).child(div().flex().child(self.singers(key, &s.singers(), "", 12., cx)))
    }
}

fn float(id: &'static str, mark: &str, label: &'static str) -> Stateful<Div> {
    ic(id, mark, label, c(INK)).occlude().bg(c(0xF7FBFC)).shadow(shadow(8., 22., 0.24)).hover(|s| s.bg(c(0xE6EFF2)))
}
/// 回到顶部
pub fn up_btn(scroll: ScrollHandle, cx: &mut Context<Shell>) -> Stateful<Div> {
    float("to-top", "up", tr("回到顶部")).on_click(cx.listener(move |_, _, _, cx| {
        scroll.set_offset(point(gpui_kit::px(0.), gpui_kit::px(0.)));
        cx.notify()
    }))
}
/// 回到最新一条，用在新的在下面的聊天里；`dot` 表示下面有还没看到的
pub fn down_btn(scroll: ScrollHandle, dot: bool, cx: &mut Context<Shell>) -> Stateful<Div> {
    float("to-end", "down", if dot { tr("有新消息，回到最新") } else { tr("回到最新") }).relative().when(dot, |d| d.child(div().absolute().top(px(1.)).right(px(1.)).size(px(10.)).rounded_full().bg(c(LAMP)))).on_click(cx.listener(move |_, _, _, cx| {
        scroll.scroll_to_bottom();
        cx.notify()
    }))
}
/// 浮在列表下边正中，不挡每行右边的按钮
pub fn afloat(b: Stateful<Div>) -> Div {
    div().absolute().left_0().right_0().bottom(px(8.)).flex().justify_center().child(b)
}

#[cfg(test)]
mod tests {
    use super::window_of;

    #[test]
    fn only_rows_near_the_view() {
        assert_eq!(window_of(0., 520., 0., 52., 1000), 0..18);
        assert_eq!(window_of(-5200., 520., 0., 52., 1000), 92..118);
        // 前面还有别的内容；到底时不越界
        assert_eq!(window_of(-5200., 520., 520., 52., 1000), 82..108);
        assert_eq!(window_of(-52000., 520., 0., 52., 1000), 992..1000);
        assert_eq!(window_of(0., 520., 9000., 52., 1000), 0..8);
        assert_eq!(window_of(0., 520., 0., 52., 3), 0..3);
    }
}
