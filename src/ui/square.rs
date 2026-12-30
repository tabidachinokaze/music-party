//! 歌单分类：按场景、心情、风格这些找歌单。
use crate::core::tongue::tr;
use super::widgets::px;
use super::{ease::End, pages::{body, top}, shell::*, widgets::*};
use crate::core::model::{Card, Kind};
use gpui_kit::{prelude::*, *};
use std::collections::HashSet;

/// 和接口里的编号同序；先看场景
const GROUPS: [(&str, &str); 5] = [("g-lang", "语种"), ("g-style", "风格"), ("g-scene", "场景"), ("g-mood", "情感"), ("g-theme", "主题")];

pub struct Square {
    /// 名字和所属的组
    cats: Vec<(String, usize)>,
    cats_busy: bool,
    group: usize,
    cat: String,
    list: Vec<Card>,
    next: usize,
    more: bool,
    ready: bool,
    busy: bool,
    bad: bool,
    scroll: ScrollHandle,
}
impl Default for Square {
    fn default() -> Self {
        Self { cats: vec![], cats_busy: false, group: 2, cat: String::new(), list: vec![], next: 0, more: false, ready: false, busy: false, bad: false, scroll: ScrollHandle::new() }
    }
}

impl Shell {
    pub(super) fn open_square(&mut self, cx: &mut Context<Self>) {
        self.go(Page::Square, cx);
        self.square.scroll = ScrollHandle::new();
        self.need_cats(cx)
    }
    fn need_cats(&mut self, cx: &mut Context<Self>) {
        if self.square.cats_busy || !self.square.cats.is_empty() {
            return;
        }
        self.square.cats_busy = true;
        let a = self.api.clone();
        self.run(cx, async move { a.list_cats().await }, |t, r, cx| {
            t.square.cats_busy = false;
            match r {
                Ok(l) => {
                    t.square.cats = l;
                    t.see_group(t.square.group, cx)
                }
                Err(e) => t.fail(e, cx),
            }
        })
    }
    fn see_group(&mut self, i: usize, cx: &mut Context<Self>) {
        self.square.group = i;
        let first = self.square.cats.iter().find(|c| c.1 == i).map(|c| c.0.clone());
        if let Some(c) = first { self.see_cat(c, cx) }
    }
    fn see_cat(&mut self, cat: String, cx: &mut Context<Self>) {
        let q = &mut self.square;
        if q.cat == cat && q.ready {
            return cx.notify();
        }
        (q.cat, q.list, q.next, q.more, q.ready, q.busy) = (cat, vec![], 0, false, false, false);
        self.more_square(cx)
    }
    fn more_square(&mut self, cx: &mut Context<Self>) {
        let q = &mut self.square;
        if q.busy || q.cat.is_empty() || (q.ready && !q.more) {
            return;
        }
        (q.busy, q.bad) = (true, false);
        let (a, cat, from) = (self.api.clone(), q.cat.clone(), q.next);
        let ask = cat.clone();
        self.run(cx, async move { a.cat_lists(&ask, from).await }, move |t, r, cx| {
            let q = &mut t.square;
            // 等的时候换了别的分类
            if q.cat != cat || q.next != from || !q.busy {
                return;
            }
            q.busy = false;
            match r {
                Ok((l, more)) => {
                    let have: HashSet<_> = q.list.iter().map(|c| c.id).collect();
                    let old = q.list.len();
                    q.next += crate::core::api::LISTS;
                    q.list.extend(l.into_iter().filter(|c| !have.contains(&c.id)));
                    (q.ready, q.more) = (true, more && q.list.len() > old)
                }
                Err(e) => {
                    q.bad = true;
                    t.fail(e, cx)
                }
            }
        });
        cx.notify()
    }
    pub(super) fn square_page(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let back = self.back_link(cx);
        let page = body("square", fit, 12.).track_scroll(&self.square.scroll).child(back).child(top().child(h1(tr("歌单分类"))));
        let q = &self.square;
        if q.cats.is_empty() {
            let wait = q.cats_busy;
            return page.child(if wait { sub(tr("正在取…")) } else { div().flex().child(txt("cats-retry", tr("没有取到，再试一次")).on_click(cx.listener(|t, _, _, cx| t.need_cats(cx)))) }).into_any_element();
        }
        let (at, cat, list, busy, end) = (q.group, q.cat.clone(), q.list.clone(), q.busy, End::of(q.busy, q.bad, q.more));
        let mut groups = div().flex().gap(px(22.));
        for (i, (id, name)) in GROUPS.map(|(id, name)| (id, tr(name))).into_iter().enumerate() {
            groups = groups.child(tab(id, name, i == at, 16.).on_click(cx.listener(move |t, _, _, cx| t.see_group(i, cx))))
        }
        let mut cats = div().flex().flex_wrap().gap_x(px(18.));
        for (name, _) in q.cats.iter().filter(|c| c.1 == at) {
            let one = name.clone();
            cats = cats.child(tab(SharedString::from(format!("cat-{name}")), name.clone(), *name == cat, 14.).on_click(cx.listener(move |t, _, _, cx| t.see_cat(one.clone(), cx))))
        }
        let head = div().flex_none().child(groups).child(cats);
        let page = page.child(head);
        if list.is_empty() {
            return page.child(if busy { sub(tr("正在取…")).into_any_element() } else if end == End::Done { sub(tr("这一类还没有歌单")).into_any_element() } else { div().children(self.end("square-more", end, None, |t, cx| t.more_square(cx), cx)).into_any_element() }).into_any_element();
        }
        let grid = self.grid("sq", &list, fit, Kind::List, cx);
        page.child(div().flex_none().child(grid).children(self.end("square-more", end, super::ease::rolls(&self.square.scroll), |t, cx| t.more_square(cx), cx))).into_any_element()
    }
}
