//! 房间的待播、听过和聊天往前翻：先有最近 40 条，翻到头再接着取。
use crate::core::tongue::tr;
use crate::tf;
use super::widgets::px;
use super::{ease::End, roam::{afloat, down_btn, high, up_btn, window_of, ROW}, look::zoom, shell::*, widgets::*};
use crate::core::{api::{BATCH, Res}, room::{Pick, Talk}};
use gpui_kit::{prelude::*, *};
use std::ops::Range;

/// 聊天的高度不一，翻出来的每条都要画，多了会变慢
pub(super) const MOST: usize = 400;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Book {
    Queue,
    Played,
    Talks,
}

#[derive(Default)]
struct Leaf {
    /// 下一页的位置，没有就是到头了
    at: Option<String>,
    busy: bool,
    bad: bool,
}

#[derive(Default)]
pub struct Past {
    leaves: [Leaf; 3],
    queue: ScrollHandle,
    played: ScrollHandle,
    /// 往前接上更早的消息时，眼前这条不能动：它是第几条，露在可见范围上边以下多少
    hold: (usize, f32),
    /// 往前翻着的时候下面来了新消息
    pub(super) unseen: bool,
}

/// 刚取到的最近一批接上以前翻出来的，都是新的在前。
/// 两边一条也对不上，说明中间缺了一段，只留新的，返回 false
pub(super) fn join<T: Clone>(fresh: Vec<T>, old: &[T], same: impl Fn(&T, &T) -> bool) -> (Vec<T>, bool) {
    let Some(last) = old.iter().rposition(|o| fresh.iter().any(|f| same(f, o))) else { return (fresh, false) };
    let mut out = fresh;
    out.extend_from_slice(&old[last + 1..]);
    (out, true)
}
/// 下面还有多少没露出来
pub(super) fn below(s: &ScrollHandle) -> f32 {
    f32::from(s.max_offset().y + s.offset().y)
}
fn same_talk(a: &Talk, b: &Talk) -> bool {
    a.time == b.time && a.uid == b.uid && a.text == b.text
}

impl Shell {
    pub(super) fn forget_past(&mut self) {
        self.past = Past::default();
        self.talks.clear()
    }
    /// 刷新待播时要一次取够的首数
    pub(super) fn queue_want(&self) -> usize {
        self.room.as_ref().map_or(0, |r| r.queue.len()).max(BATCH)
    }
    pub(super) fn set_queue(&mut self, got: Res<(Vec<Pick>, Option<String>)>) {
        if let (Ok((l, at)), Some(r)) = (got, &mut self.room) {
            r.queue = l;
            // 正在往后取的那一页作废
            self.past.leaves[Book::Queue as usize] = Leaf { at, ..Default::default() }
        }
    }
    pub(super) fn set_played(&mut self, got: Res<(Vec<Pick>, Option<String>)>) {
        if let (Ok((l, at)), Some(r)) = (got, &mut self.room) {
            let (all, joined) = join(l, &r.played, |a, b| a.biz_id == b.biz_id);
            r.played = all;
            if !joined {
                self.past.leaves[Book::Played as usize] = Leaf { at, ..Default::default() }
            }
        }
    }
    pub(super) fn keep_talks(&mut self, mut l: Vec<Talk>, at: Option<String>) {
        l.reverse();
        let old: Vec<_> = self.talks.iter().rev().cloned().collect();
        let (mut all, joined) = join(l, &old, same_talk);
        all.reverse();
        self.talks = all;
        if !joined {
            self.past.leaves[Book::Talks as usize] = Leaf { at, ..Default::default() };
            self.past.hold = (0, 0.)
        }
    }

    fn older(&mut self, book: Book, cx: &mut Context<Self>) {
        let Some(id) = self.room.as_ref().map(|r| r.id.clone()) else { return };
        let leaf = &mut self.past.leaves[book as usize];
        let Some(at) = leaf.at.clone().filter(|_| !leaf.busy) else { return };
        (leaf.busy, leaf.bad) = (true, false);
        let (a, epoch) = (self.api.clone(), self.epoch);
        let from = at.clone();
        // 期间刷新过就不再采用
        let mine = move |t: &Self| t.epoch == epoch && t.past.leaves[book as usize].busy && t.past.leaves[book as usize].at.as_deref() == Some(&from);
        if book == Book::Talks {
            self.run(cx, async move { a.talks(&id, &at).await }, move |t, r, cx| if mine(t) {
                let next = r.map(|(l, n)| (t.put_before(l), n));
                t.turned(book, next, cx)
            })
        } else {
            self.run(cx, async move { a.more_picks(book == Book::Played, &id, &at).await }, move |t, r, cx| if mine(t) {
                let next = r.map(|(l, n)| {
                    let Some(room) = &mut t.room else { return (0, n) };
                    let list = if book == Book::Played { &mut room.played } else { &mut room.queue };
                    let had = list.len();
                    let l: Vec<_> = l.into_iter().filter(|p| !list.iter().any(|o| o.biz_id == p.biz_id)).collect();
                    list.extend(l);
                    (list.len() - had, n)
                });
                t.turned(book, next, cx)
            })
        }
        cx.notify()
    }
    fn turned(&mut self, book: Book, got: Res<(usize, Option<String>)>, cx: &mut Context<Self>) {
        let leaf = &mut self.past.leaves[book as usize];
        leaf.busy = false;
        match got {
            // 一条新的都没有就当到头了
            Ok((n, next)) => leaf.at = next.filter(|_| n > 0),
            Err(_) => leaf.bad = true,
        }
        cx.notify()
    }
    /// 更早的消息放到前面，眼前这条留在原处
    fn put_before(&mut self, l: Vec<Talk>) -> usize {
        let mut l: Vec<_> = l.into_iter().filter(|t| !self.talks.iter().any(|o| same_talk(o, t))).collect();
        let n = l.len();
        if n == 0 {
            return 0;
        }
        let s = &self.chat_scroll;
        let (top, off, mark) = (s.bounds().top(), s.offset().y, self.past.hold.0);
        let eye = (0..self.talks.len()).find_map(|i| {
            let b = s.bounds_for_item(Self::talk_at(i, mark))?;
            (b.bottom() + off > top).then(|| (i, f32::from(b.top() + off - top)))
        });
        let (i, d) = eye.unwrap_or((0, 0.));
        self.past.hold = (i + n, d);
        self.chat_scroll.scroll_to_top_of_item(1 + i + n);
        l.append(&mut self.talks);
        self.talks = l;
        n
    }
    /// 第几条消息是列表里的第几个：最前面是“更早的”，记号插在第 `mark` 条前面
    fn talk_at(i: usize, mark: usize) -> usize {
        1 + i + (i >= mark) as usize
    }
    /// 往前翻了一段，或者下面来了新消息，就给一个回到最新的按钮
    pub(super) fn to_latest(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        if self.at_chat_end() {
            self.past.unseen = false;
            return None;
        }
        let far = below(&self.chat_scroll) > 240. * zoom();
        (far || self.past.unseen).then(|| afloat(down_btn(self.chat_scroll.clone(), self.past.unseen, cx)))
    }
    pub(super) fn picks_top(&self, book: Book, cx: &mut Context<Self>) -> Option<Div> {
        let s = self.pick_scroll(book);
        (f32::from(s.offset().y) < -480. * zoom()).then(|| afloat(up_btn(s, cx)))
    }
    /// 看着聊天末尾；往前翻着的时候，来了新消息也不拉走
    pub(super) fn at_chat_end(&self) -> bool {
        self.tab != Tab::Chat || below(&self.chat_scroll) < 90. * zoom()
    }

    fn leaf_end(&self, book: Book) -> End {
        let l = &self.past.leaves[book as usize];
        End::of(l.busy, l.bad, l.at.is_some() && (book != Book::Talks || self.talks.len() < MOST))
    }
    /// 聊天最前面：快翻到时自己取更早的。总在，高度可以是 0
    pub(super) fn talks_head(&self, cx: &mut Context<Self>) -> Div {
        self.older_line("talks-more", self.leaf_end(Book::Talks), 12., self.talks.len(), self.past.leaves[Book::Talks as usize].at.is_some(), |t, cx| t.older(Book::Talks, cx), cx)
    }
    /// 一共 `n` 条，`cut` 是前面还有、但不再往前取。没几条时不说到头了，抵掉下面 `gap` 的间距
    pub(super) fn older_line(&self, id: &'static str, end: End, gap: f32, n: usize, cut: bool, go: fn(&mut Self, &mut Context<Self>), cx: &mut Context<Self>) -> Div {
        let line = div().relative().flex().flex_none().items_center().justify_center();
        match end {
            End::Done if n < 20 => line.mb(px(-gap)),
            End::Done => line.h(px(32.)).child(tiny(if cut { tf!("只显示最近 {} 条", MOST) } else { tr("没有更早的了").into() })),
            End::Busy => line.h(px(32.)).child(tiny(tr("正在取更早的…"))),
            End::Bad => line.h(px(32.)).child(txt(id, tr("没有取到，再试一次")).h(px(32.)).text_size(px(12.)).on_click(cx.listener(move |t, _, _, cx| go(t, cx)))),
            End::More => {
                let me = cx.weak_entity();
                let watch = canvas(
                    move |b, w, _| {
                        if b.bottom() > w.content_mask().bounds.top() - gpui_kit::px(300.) {
                            w.on_next_frame(move |_, cx| {
                                me.update(cx, |t, cx| go(t, cx)).ok();
                            })
                        }
                    },
                    |_, _, _, _| {},
                );
                line.h(px(32.)).child(watch.absolute().top_0().left_0().w_full().h(px(1.))).child(tiny(tr("正在取更早的…")))
            }
        }
    }
    /// 记号：不占地方，接上更早的之后滚到它，眼前那条就还在原处
    pub(super) fn talk_mark(&self, i: usize) -> Option<Div> {
        let (at, d) = self.past.hold;
        (i == at).then(|| div().relative().flex_none().w_full().h(gpui_kit::px(0.)).top(gpui_kit::px(-d)).mb(px(-12.)))
    }

    /// 待播和听过只画看得见的行
    pub(super) fn pick_scroll(&self, book: Book) -> ScrollHandle {
        if book == Book::Queue { self.past.queue.clone() } else { self.past.played.clone() }
    }
    pub(super) fn pick_rows(&self, book: Book, n: usize) -> Range<usize> {
        let s = self.pick_scroll(book);
        window_of(f32::from(s.offset().y), high(&s), 8. * zoom(), ROW * zoom(), n)
    }
    /// 待播是播放队列，取完了不用说“没有更多”
    pub(super) fn picks_end(&self, book: Book, cx: &mut Context<Self>) -> Option<Div> {
        let go: fn(&mut Self, &mut Context<Self>) = if book == Book::Queue { |t, cx| t.older(Book::Queue, cx) } else { |t, cx| t.older(Book::Played, cx) };
        self.end(if book == Book::Queue { "queue-more" } else { "played-more" }, self.leaf_end(book), Some(book == Book::Played && super::ease::rolls(&self.pick_scroll(book)) == Some(true)), go, cx)
            .map(|d| d.when(self.leaf_end(book) == End::Done, super::ease::clear_up))
    }
}

#[cfg(test)]
mod tests {
    use super::join;

    #[test]
    fn older_ones_stay_after_a_refresh() {
        let eq = |a: &i32, b: &i32| a == b;
        // 来了新的，以前翻出来的还在
        assert_eq!(join(vec![9, 8, 7], &[8, 7, 6, 5], eq), (vec![9, 8, 7, 6, 5], true));
        assert_eq!(join(vec![3, 2, 1], &[3, 2, 1], eq), (vec![3, 2, 1], true));
        // 中间断了一段
        assert_eq!(join(vec![99, 98], &[8, 7], eq), (vec![99, 98], false));
        assert_eq!(join(vec![2, 1], &[], eq), (vec![2, 1], false));
        assert_eq!(join(vec![], &[2, 1], eq), (vec![], false));
    }
}
