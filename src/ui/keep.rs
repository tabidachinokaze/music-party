//! 把房间里听过的歌挑出来，存成新歌单或加到已有的歌单。
use super::widgets::px;
use super::{past::join, roam::{ROW, gap, high, window_of}, look::zoom, shell::*, widgets::*};
use crate::core::{letter::ymd, model::Song, room::Pick, tongue::tr};
use crate::tf;
use gpui_kit::{prelude::*, *};
use std::collections::HashSet;

/// 一次最多取这么多，再早的不要了
const MOST: usize = 200;

#[derive(Default)]
pub struct Keep {
    /// 哪间房的
    room: String,
    /// 新的在前，同一首只留最近一次
    list: Vec<Pick>,
    /// 不要的。默认都要，后来取到的更早的也算上
    off: HashSet<u64>,
    busy: bool,
    bad: bool,
    /// 前面还有，没有取
    cut: bool,
    scroll: ScrollHandle,
}

fn once(l: Vec<Pick>) -> Vec<Pick> {
    let mut seen = HashSet::new();
    l.into_iter().filter(|p| p.song_id != 0 && seen.insert(p.song_id)).collect()
}
impl Keep {
    /// 选中的，先听的在前
    fn chosen(&self) -> Vec<Song> {
        self.list.iter().rev().filter(|p| !self.off.contains(&p.song_id)).map(|p| Song { id: p.song_id, name: p.title.clone(), artist: p.artist.clone(), cover: p.cover.clone(), ..Default::default() }).collect()
    }
}
/// 按北京时间写今天
fn today() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (y, m, d) = ymd((now + 8 * 3600) / 86_400);
    format!("{y}-{m:02}-{d:02}")
}

impl Shell {
    pub(super) fn start_keep(&mut self, cx: &mut Context<Self>) {
        let Some((room, list)) = self.room.as_ref().map(|r| (r.id.clone(), once(r.played.clone()))) else { return };
        self.keep = Keep { room, list, ..Default::default() };
        self.dialog = Some(Dialog::Keep);
        // 启动时没取到歌单，这里补一次
        if self.own.is_empty() {
            self.load_own(cx)
        }
        self.fill_keep(cx)
    }
    /// 列表里可能只翻出了一部分，这里取全
    fn fill_keep(&mut self, cx: &mut Context<Self>) {
        if self.keep.busy {
            return;
        }
        (self.keep.busy, self.keep.bad) = (true, false);
        let (a, id) = (self.api.clone(), self.keep.room.clone());
        let from = id.clone();
        self.run(cx, async move { a.all_played(&id).await }, move |t, r, cx| {
            if t.keep.room != from {
                return;
            }
            t.keep.busy = false;
            match r {
                Ok(l) => {
                    t.keep.cut = l.len() >= MOST;
                    let old = t.room.as_ref().filter(|r| r.id == from).map(|r| r.played.clone()).unwrap_or_default();
                    t.keep.list = once(join(l, &old, |a, b| a.biz_id == b.biz_id).0)
                }
                Err(_) => t.keep.bad = true,
            }
            cx.notify()
        });
        cx.notify()
    }
    pub(super) fn keep_body(&mut self, box_: Div, title: Div, cx: &mut Context<Self>) -> Div {
        let (list, off, n) = (self.keep.list.clone(), self.keep.off.clone(), self.keep.list.len());
        let on = list.iter().filter(|p| !off.contains(&p.song_id)).count();
        let head = div().flex().items_center().gap(px(12.)).child(div().flex_1().min_w_0().child(title)).child(tint(ic("keep-x", "x", tr("关闭"), c(INK))).on_click(cx.listener(|t, _, _, cx| {
            t.dialog = None;
            cx.notify()
        })));
        let note = if self.keep.busy { tr("正在取更早的…").to_string() } else { tf!("选了 {} 首，共 {} 首", on, n) + if self.keep.cut { tr("，更早的没有列出") } else { "" } };
        let mut line = div().flex().items_center().gap(px(12.)).h(px(32.)).child(sub(note).flex_1().min_w_0().truncate());
        if self.keep.bad {
            line = line.child(txt("keep-again", tr("更早的没有取到，再试一次")).h(px(32.)).on_click(cx.listener(|t, _, _, cx| t.fill_keep(cx))))
        } else if n > 0 {
            let all = on == n;
            line = line.child(txt("keep-all", if all { tr("全不选") } else { tr("全选") }).h(px(32.)).on_click(cx.listener(move |t, _, _, cx| {
                t.keep.off = if all { t.keep.list.iter().map(|p| p.song_id).collect() } else { HashSet::new() };
                cx.notify()
            })))
        }
        let s = self.keep.scroll.clone();
        let see = window_of(f32::from(s.offset().y), high(&s).min(ROW * 7. * zoom()), 0., ROW * zoom(), n);
        let mut rows = div().id("keep-list").max_h(px(ROW * 6.5)).overflow_y_scroll().track_scroll(&s).mx(px(-6.)).px(px(6.)).flex().flex_col().child(gap(see.start));
        for p in &list[see.clone()] {
            let id = p.song_id;
            let art = self.cov(&p.cover, &p.title, 44., 12., cx);
            let yes = !off.contains(&id);
            rows = rows.child(row(("keep", id)).role(Role::CheckBox).aria_label(tf!("{}，{}", p.title, p.artist)).cursor_pointer().child(art).child(pair(p.title.clone(), tf!("{}，{}", p.artist, self.by(p)))).child(check(yes)).on_click(cx.listener(move |t, _, _, cx| {
                if !t.keep.off.remove(&id) { t.keep.off.insert(id); }
                cx.notify()
            })));
        }
        rows = rows.child(gap(n - see.end));
        let ready = on > 0 && !self.keep.busy;
        box_.child(head).child(line).child(rows).child(
            div().flex().gap(px(12.))
                .child(btn("keep-old", tr("加到已有歌单"), Tone::Soft).flex_1().when(!ready, |d| d.opacity(0.5)).when(ready, |d| d.on_click(cx.listener(|t, _, w, cx| {
                    let l = t.keep.chosen();
                    t.start_adding(l, w, cx)
                }))))
                .child(btn("keep-new", tr("存成新歌单"), Tone::Primary).flex_1().when(!ready, |d| d.opacity(0.5)).when(ready, |d| d.on_click(cx.listener(|t, _, w, cx| {
                    let l = t.keep.chosen();
                    t.ask_add(l, cx);
                    t.start_making(tf!("一起听 {}", today()), Some(Dialog::Keep), w, cx)
                })))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Keep, once};
    use crate::core::room::Pick;

    #[test]
    fn keeps_each_song_once_in_the_order_heard() {
        let p = |song_id, biz_id| Pick { song_id, biz_id, ..Default::default() };
        // 新的在前；1 放过两次，0 是认不出的
        let mut k = Keep { list: once(vec![p(1, 9), p(3, 8), p(0, 7), p(2, 6), p(1, 5)]), ..Default::default() };
        let ids = |k: &Keep| k.chosen().iter().map(|s| s.id).collect::<Vec<_>>();
        assert_eq!(ids(&k), [2, 3, 1]);
        k.off.insert(3);
        assert_eq!(ids(&k), [2, 1]);
    }
}
