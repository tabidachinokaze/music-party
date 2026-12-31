//! 找歌：打开歌单、歌手、专辑并逐级返回，搜索翻页，加到歌单，翻看歌词。
use crate::core::tongue::tr;
use crate::tf;
use super::{profile::Who, shell::*, singer::Singer, widgets::*};
use super::widgets::px;
use crate::core::{
    api::PER_PAGE,
    model::{Card, Hit, Kind, Playlist, Song},
};
use gpui_kit::{prelude::*, *};
use std::{
    collections::HashSet,
    sync::Arc,
    time::Duration,
};

/// 搜索的几类结果
pub const TABS: [&str; 6] = ["单曲", "歌手", "专辑", "歌单", "用户", "歌词"];

#[derive(Default)]
pub struct Found {
    pub word: String,
    pub tab: usize,
    pub hits: [Hits; 6],
}
#[derive(Default)]
pub struct Hits {
    pub busy: bool,
    /// 至少取到过一页
    pub ready: bool,
    /// 上一次没取到，等用户点了再试
    pub bad: bool,
    pub(super) next: usize,
    pub got: Hit,
}
impl Hits {
    pub fn more(&self) -> bool {
        self.next < self.got.total
    }
    fn count(&self) -> usize {
        self.got.songs.len() + self.got.cards.len() + self.got.people.len()
    }
    /// 接上一页。没有新内容表示到底；翻页期间排名会变，重复的不要
    pub(super) fn add(&mut self, page: Hit, size: usize) {
        let old = self.count();
        let (s, c): (HashSet<_>, HashSet<_>) = (self.got.songs.iter().map(|s| s.id).collect(), self.got.cards.iter().map(|c| c.id).collect());
        self.got.songs.extend(page.songs.into_iter().filter(|x| !s.contains(&x.id)));
        self.got.words.extend(page.words);
        self.got.cards.extend(page.cards.into_iter().filter(|x| !c.contains(&x.id)));
        let p: HashSet<_> = self.got.people.iter().map(|f| f.uid).collect();
        self.got.people.extend(page.people.into_iter().filter(|x| !p.contains(&x.uid)));
        self.next += size;
        self.got.total = if self.count() == old { 0 } else { page.total };
        (self.busy, self.ready, self.bad) = (false, true, false);
    }
}

/// 离开列表页或主页时留下的样子，返回时照原样接上
pub struct Seen {
    open: (Kind, u64),
    pub(super) list: Option<Playlist>,
    shown: usize,
    scroll: ScrollHandle,
    pub(super) who: Who,
    pub(super) singer: Singer,
}
impl Seen {
    pub(super) fn is(&self, id: u64) -> bool {
        self.open == (Kind::List, id)
    }
}

/// 正要加到歌单的歌，以及已知有它的歌单
pub struct Adding {
    pub songs: Vec<Song>,
    pub has: HashSet<u64>,
}

/// 输入时的搜索建议
#[derive(Default)]
pub struct Hints {
    /// 给哪个词的建议
    word: String,
    list: Vec<String>,
    /// 用上下键选中的
    on: Option<usize>,
    /// 收起来了，再输入才出现
    pub(super) off: bool,
    seq: u64,
}
impl Hints {
    pub(super) fn shown(&self, typed: &str) -> bool {
        !self.off && !self.list.is_empty() && !typed.is_empty() && typed == self.word
    }
}

impl Shell {
    // —— 搜索建议 ——

    /// 停下来一会儿才去取，不必每个字都问一次
    pub(super) fn typed(&mut self, cx: &mut Context<Self>) {
        let word = self.kw.read(cx).value().trim().to_string();
        let h = &mut self.hints;
        h.seq += 1;
        (h.on, h.off) = (None, word.is_empty() || word == self.found.word);
        cx.notify();
        if h.off || h.word == word {
            return;
        }
        let (seq, a) = (h.seq, self.api.clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(280)).await;
            this.update(cx, |t, cx| {
                if t.hints.seq != seq {
                    return;
                }
                let ask = word.clone();
                // 取不到就没有建议，不打扰
                t.run(cx, async move { a.suggest(&ask).await }, move |t, r, cx| {
                    if let (true, Ok(list)) = (t.hints.seq == seq, r) {
                        (t.hints.word, t.hints.list) = (word, list);
                        cx.notify()
                    }
                })
            })
            .ok();
        })
        .detach()
    }
    pub(super) fn hint_move(&mut self, by: isize, cx: &mut Context<Self>) {
        if !self.hints.shown(self.kw.read(cx).value().trim()) {
            return;
        }
        let n = self.hints.list.len() as isize;
        let at = self.hints.on.map_or(if by > 0 { 0 } else { n - 1 }, |i| (i as isize + by).rem_euclid(n));
        self.hints.on = Some(at as usize);
        cx.stop_propagation();
        cx.notify()
    }
    /// 回车：选中了建议就搜它，否则搜输入的
    pub(super) fn search_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.kw.read(cx).value().to_string();
        match self.hints.on.filter(|_| self.hints.shown(typed.trim())).and_then(|i| self.hints.list.get(i).cloned()) {
            Some(w) => self.search_for(w, window, cx),
            None => self.search(typed, cx),
        }
    }
    /// 搜索框下面的建议，盖在内容上，和搜索框一样宽
    pub(super) fn hint_list(&mut self, w: f32, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let typed = self.kw.read(cx).value().trim().to_string();
        if !self.hints.shown(&typed) || !self.kw.read(cx).focus_handle(cx).is_focused(window) {
            return None;
        }
        let mut out = div().occlude().w(px(w)).p(px(6.)).rounded(px(22.)).bg(c(0xF7FBFC)).shadow(shadow(14., 40., 0.26)).flex().flex_col();
        for (i, h) in self.hints.list.clone().into_iter().enumerate() {
            let word = h.clone();
            out = out.child(
                div()
                    .id(("hint", i))
                    .role(Role::Button)
                    .aria_label(tf!("搜索{}", h))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.))
                    .h(px(40.))
                    .px(px(10.))
                    .rounded(px(16.))
                    .cursor_pointer()
                    .when(self.hints.on == Some(i), |d| d.bg(ca(RIVER, 0.12)))
                    .hover(|s| s.bg(ca(RIVER, 0.12)))
                    // 和搜索框里的图标、文字上下对齐
                    .child(div().flex().flex_none().w(px(20.)).justify_center().child(icon("search", 16., c(SUB))))
                    .child(div().flex_1().min_w_0().truncate().child(h))
                    // 按下时就算，免得输入框先失去焦点、建议没了
                    .on_mouse_down(MouseButton::Left, cx.listener(move |t, _, win, cx| {
                        cx.stop_propagation();
                        t.search_for(word.clone(), win, cx)
                    })),
            )
        }
        Some(div().absolute().top(px(50.)).left_0().child(deferred(out).with_priority(1)))
    }

    /// 记下当前页，供返回
    pub(super) fn leave_page(&mut self) {
        self.trail.push(self.page);
        if Self::holds(self.page) {
            self.keep_love(false);
            self.seen.push(Seen { open: self.open, list: self.list.take(), shown: self.shown, scroll: std::mem::take(&mut self.list_scroll), who: std::mem::take(&mut self.who), singer: std::mem::take(&mut self.singer) })
        }
        if self.trail.len() > 30 && Self::holds(self.trail.remove(0)) {
            self.seen.remove(0);
        }
    }
    pub fn back(&mut self, cx: &mut Context<Self>) {
        // 已登录时不退回登录页
        while self.acc.is_some() && self.trail.last() == Some(&Page::Login) {
            self.trail.pop();
        }
        self.drop_notes();
        self.page = self.trail.pop().unwrap_or(Page::Home);
        (self.sel, self.tidy, self.drawer, self.smiling) = (None, None, false, false);
        if self.page == Page::Player {
            self.load_extra(cx)
        }
        self.shown = 60;
        if let Some(s) = Self::holds(self.page).then(|| self.seen.pop()).flatten() {
            (self.open, self.list, self.shown, self.list_scroll, self.who, self.singer) = (s.open, s.list, s.shown, s.scroll, s.who, s.singer);
            (self.list_busy, self.finding, self.more_off) = (false, false, false);
            if self.page != Page::List {
                self.need_love(cx);
                self.need_crowd(cx);
                self.show_rank(cx)
            } else if self.list.is_none() {
                self.fetch_list(cx)
            } else {
                // 没等打开就离开过的，补上粉丝数和介绍
                self.start_singer(cx)
            }
        }
        cx.notify()
    }
    /// 返回按钮上写的去处
    pub fn back_to(&self) -> String {
        match self.trail.last() {
            Some(Page::Library) => tr("我的").into(),
            Some(Page::Messages) => tr("私信").into(),
            Some(Page::Settings) => tr("设置").into(),
            Some(Page::User) => self.seen.last().map(|s| s.who.name.clone()).filter(|n| !n.is_empty()).unwrap_or(tr("返回").into()),
            Some(Page::Search) => tr("搜索").into(),
            Some(Page::Home) => tr("发现").into(),
            Some(Page::Square) => tr("歌单分类").into(),
            Some(Page::Room) => tr("房间").into(),
            Some(Page::Player) => tr("自己听").into(),
            Some(Page::List) => self.seen.last().and_then(|s| s.list.as_ref()).map_or(tr("返回").into(), |l| l.card.name.clone()),
            _ => tr("返回").into(),
        }
    }

    pub fn open_list(&mut self, id: u64, kind: Kind, cx: &mut Context<Self>) {
        if id == 0 || (self.page == Page::List && self.open == (kind, id)) {
            return;
        }
        if self.page == Page::List {
            self.leave_page()
        }
        self.go(Page::List, cx);
        (self.open, self.list, self.list_scroll, self.anchor) = ((kind, id), None, ScrollHandle::new(), None);
        (self.finding, self.more_off, self.about_open, self.singer) = (false, false, false, Singer::default());
        self.fetch_list(cx)
    }
    pub(super) fn fetch_list(&mut self, cx: &mut Context<Self>) {
        self.list_busy = true;
        let (a, open) = (self.api.clone(), self.open);
        self.run(cx, async move { a.open(open.0, open.1).await }, move |t, r, cx| {
            let here = t.on_songs() && t.open == open;
            match r {
                Ok(p) if here => {
                    (t.list, t.list_busy) = (Some(p), false);
                    t.keep_love(true);
                    t.ask_fav(cx);
                    t.start_singer(cx)
                }
                // 还在主页，只是换了标签
                Ok(p) if Self::holds(t.page) && t.open == open => (t.list, t.list_busy) = (Some(p), false),
                // 没等打开就去了别处：放进留下的那一份
                Ok(p) => if let Some(s) = t.seen.iter_mut().rev().find(|s| s.open == open && s.list.is_none()) { s.list = Some(p) },
                Err(e) if here => {
                    t.list_busy = false;
                    t.fail(e, cx)
                }
                Err(_) => if t.open == open { t.list_busy = false },
            }
        })
    }

    pub fn search(&mut self, word: String, cx: &mut Context<Self>) {
        let word = word.trim().to_string();
        self.hints.off = true;
        self.hints.seq += 1;
        self.found = Found { word: word.clone(), tab: self.found.tab, ..Default::default() };
        self.search_scroll = ScrollHandle::new();
        cx.notify();
        if word.is_empty() {
            return;
        }
        self.recent.retain(|w| *w != word);
        self.recent.insert(0, word);
        self.recent.truncate(8);
        self.more_hits(cx)
    }
    /// 取当前标签的下一页；没看过的标签不去取
    pub fn more_hits(&mut self, cx: &mut Context<Self>) {
        let (word, tab) = (self.found.word.clone(), self.found.tab);
        let h = &mut self.found.hits[tab];
        if h.busy || (h.ready && !h.more()) {
            return;
        }
        (h.busy, h.bad) = (true, false);
        let (a, w, from) = (self.api.clone(), word.clone(), h.next);
        self.run(cx, async move { a.search(&w, tab, from).await }, move |t, r, cx| {
            let same = t.found.word == word;
            let h = &mut t.found.hits[tab];
            if !same || !h.busy || h.next != from {
                return;
            }
            match r {
                Ok(p) => h.add(p, PER_PAGE[tab]),
                Err(e) => {
                    (h.busy, h.bad) = (false, true);
                    t.fail(e, cx)
                }
            }
        });
        cx.notify()
    }

    /// 专辑的收藏状态要另外查一次；查不到就不显示收藏按钮
    fn ask_fav(&mut self, cx: &mut Context<Self>) {
        let (kind, id) = self.open;
        if kind != Kind::Album {
            return;
        }
        let a = self.api.clone();
        self.run(cx, async move { a.is_fav(kind, id).await }, move |t, r, _| if let Ok(on) = r { t.each_list(kind, id, |l| l.fav = Some(on)) })
    }
    /// 打开着的和留在返回路上的同一个歌单、专辑、歌手
    pub(super) fn each_list(&mut self, kind: Kind, id: u64, mut f: impl FnMut(&mut Playlist)) {
        let open = (kind, id);
        let here = self.list.as_mut().filter(|_| self.open == open);
        here.into_iter().chain(self.seen.iter_mut().filter(|s| s.open == open).filter_map(|s| s.list.as_mut())).for_each(&mut f)
    }
    /// 收藏直接生效，取消先确认
    pub(super) fn star(&mut self, cx: &mut Context<Self>) {
        let Some((card, on, by)) = self.list.as_ref().and_then(|l| Some((l.card.clone(), l.fav?, l.by.iter().map(|b| b.0.clone()).collect::<Vec<_>>().join(" / ")))) else { return };
        let kind = self.open.0;
        // 收藏列表里的小字：歌单写首数，专辑写歌手
        let note = match kind {
            Kind::List => card.note.clone(),
            Kind::Album => by,
            Kind::Artist => tr("歌手").into(),
        };
        let card = Card { note, ..card };
        if on {
            (self.unstar, self.dialog) = (Some((kind, card)), Some(Dialog::Unstar));
            return cx.notify();
        }
        self.set_star(kind, card, true, cx)
    }
    pub(super) fn set_star(&mut self, kind: Kind, card: Card, on: bool, cx: &mut Context<Self>) {
        if !self.busy.insert("star".into()) {
            return;
        }
        let (a, id) = (self.api.clone(), card.id);
        self.run(cx, async move { a.set_fav(kind, id, on).await }, move |t, r, cx| {
            t.busy.remove("star");
            if let Err(e) = r {
                return t.fail(e, cx);
            }
            t.each_list(kind, id, |l| l.fav = Some(on));
            if kind == Kind::Artist { t.singer_starred(id, on) }
            // 没看过的那一类还没取，到时自然是新的
            let shelf = match kind {
                Kind::List => Some(&mut t.saved),
                Kind::Album => t.albums.as_mut(),
                Kind::Artist => t.stars.as_mut(),
            };
            if let Some(l) = shelf {
                l.retain(|c| c.id != id);
                if on { l.insert(0, card) }
            }
            t.tell(if on { tr("已收藏") } else { tr("已取消收藏") }, cx)
        });
        cx.notify()
    }
    pub(super) fn unstar_body(&mut self, box_: Div, title: impl Fn(&str) -> Div, cx: &mut Context<Self>) -> Div {
        let Some((kind, card)) = self.unstar.clone() else { return box_ };
        let what = match kind {
            Kind::List => tr("歌单"),
            Kind::Album => tr("专辑"),
            Kind::Artist => tr("歌手"),
        };
        let since = self.since();
        let loss = match kind {
            Kind::Artist if since.is_empty() => tr("关注天数可能会清零。").into(),
            Kind::Artist => tf!("你{}，取消后天数可能会清零。", since),
            _ => String::new(),
        };
        box_.child(title(tr("取消收藏？"))).child(sub(tf!("“{}”会从你收藏的{}里移除。{}", card.name, what, loss))).child(
            div()
                .flex()
                .gap(px(12.))
                .child(btn("unstar-no", tr("留着"), Tone::Soft).flex_1().on_click(cx.listener(|t, _, _, cx| {
                    t.dialog = None;
                    cx.notify()
                })))
                .child(btn("unstar-yes", tr("取消收藏"), Tone::Primary).flex_1().on_click(cx.listener(move |t, _, _, cx| {
                    (t.dialog, t.unstar) = (None, None);
                    t.set_star(kind, card.clone(), false, cx)
                }))),
        )
    }

    /// 收藏的歌手，第一次看时才取
    pub fn load_stars(&mut self, cx: &mut Context<Self>) {
        if self.stars.is_some() || !self.busy.insert("stars".into()) {
            return;
        }
        let a = self.api.clone();
        self.run(cx, async move { a.my_artists().await }, |t, r, cx| {
            t.busy.remove("stars");
            match r {
                Ok(l) => t.stars = Some(l),
                Err(e) => t.fail(e, cx),
            }
        })
    }
    /// 收藏的专辑，第一次看时才取
    pub fn load_albums(&mut self, cx: &mut Context<Self>) {
        if self.albums.is_some() || !self.busy.insert("albums".into()) {
            return;
        }
        let a = self.api.clone();
        self.run(cx, async move { a.my_albums().await }, |t, r, cx| {
            t.busy.remove("albums");
            match r {
                Ok(l) => t.albums = Some(l),
                Err(e) => t.fail(e, cx),
            }
        })
    }

    // —— 加到歌单 ——

    pub fn start_add(&mut self, song: Song, window: &mut Window, cx: &mut Context<Self>) {
        self.start_adding(vec![song], window, cx)
    }
    pub(super) fn start_adding(&mut self, songs: Vec<Song>, window: &mut Window, cx: &mut Context<Self>) {
        self.add_in.update(cx, |s, cx| s.set_value("", window, cx));
        self.ask_add(songs, cx)
    }
    pub fn ask_add(&mut self, songs: Vec<Song>, cx: &mut Context<Self>) {
        self.adding = Some(Adding { songs, has: HashSet::new() });
        self.dialog = Some(Dialog::Add);
        // 启动时没取到歌单，这里补一次
        if self.own.is_empty() {
            self.load_own(cx)
        }
        cx.notify()
    }
    pub(super) fn add_to(&mut self, card: Card, cx: &mut Context<Self>) {
        let Some(songs) = self.adding.as_ref().map(|a| a.songs.clone()) else { return };
        // 一次只加一个歌单
        if !self.busy.insert("add".into()) {
            return;
        }
        self.add_at = card.id;
        let (a, ids) = (self.api.clone(), songs.iter().map(|s| s.id).collect::<Vec<_>>());
        let what = ids.clone();
        self.run(cx, async move { a.add_to_list(card.id, &ids).await }, move |t, r, cx| {
            t.busy.remove("add");
            let same = t.adding.as_ref().is_some_and(|a| a.songs.iter().map(|s| s.id).eq(what.iter().copied()));
            match r {
                Ok(n) if n > 0 => {
                    if let Some(c) = t.own.iter_mut().find(|c| c.id == card.id) {
                        c.note = bump(&c.note, n as i64)
                    }
                    let all = songs.len();
                    if let Some(l) = t.list.as_mut().filter(|_| t.open == (Kind::List, card.id)) {
                        if let [song] = &songs[..] {
                            Arc::make_mut(&mut l.songs).insert(0, song.clone());
                            l.total += 1;
                            l.card.note = bump(&l.card.note, 1)
                        } else {
                            t.fetch_list(cx)
                        }
                    }
                    if same && t.dialog == Some(Dialog::Add) {
                        t.dialog = None
                    }
                    t.tell(match all {
                        1 => tf!("已加到《{}》", card.name),
                        _ if n == all => tf!("{} 首歌已加到《{}》", n, card.name),
                        _ => tf!("加了 {} 首到《{}》，另外 {} 首已经在里面或没能加上", n, card.name, all - n),
                    }, cx)
                }
                Ok(_) => {
                    if let Some(a) = t.adding.as_mut().filter(|_| same) {
                        a.has.insert(card.id);
                    }
                    t.tell(if songs.len() == 1 { tf!("《{}》里已经有这首歌了", card.name) } else { tf!("《{}》里已经有这些歌了", card.name) }, cx)
                }
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }
    /// 弹窗内容：要加的歌，和自己建的歌单
    pub(super) fn add_body(&mut self, box_: Div, title: Div, cx: &mut Context<Self>) -> Div {
        let Some((what, has)) = self.adding.as_ref().map(|a| (match &a.songs[..] {
            [s] => tf!("{}，{}", s.name, s.artist),
            l => tf!("{} 首歌", l.len()),
        }, a.has.clone())) else { return box_ };
        let all: Vec<_> = self.own.iter().skip(1).cloned().collect();
        let word = self.add_in.read(cx).value().trim().to_lowercase();
        let some: Vec<_> = all.iter().filter(|c| c.name.to_lowercase().contains(&word)).cloned().collect();
        let head = div().flex().items_center().gap(px(12.)).child(div().flex_1().min_w_0().child(title).child(sub(what).truncate())).child(tint(ic("dlg-x", "x", tr("关闭"), c(INK))).on_click(cx.listener(|t, _, _, cx| {
            t.dialog = None;
            cx.notify()
        })));
        let mut list = div().id("add-lists").max_h(px(320.)).overflow_y_scroll().mx(px(-6.)).px(px(6.)).flex().flex_col();
        if some.is_empty() {
            list = list.child(sub(if self.busy.contains("own") {
                tr("正在取歌单…")
            } else if all.is_empty() {
                tr("还没有自己建的歌单，先建一个吧。")
            } else {
                tr("没有叫这个名字的歌单")
            }));
        }
        for card in some {
            let art = self.cov(&card.cover, &card.name, 44., 12., cx);
            let (had, now) = (has.contains(&card.id), self.busy.contains("add") && self.add_at == card.id);
            let mark = if had { tr("已在里面") } else if now { tr("正在加…") } else { "" };
            list = list.child(
                row(("add", card.id)).role(Role::Button).aria_label(tf!("加到《{}》", card.name)).child(art).child(pair(card.name.clone(), card.note.clone())).when(!mark.is_empty(), |d| d.child(sub(mark).flex_none())).when(!had, |d| d.cursor_pointer().on_click(cx.listener(move |t, _, _, cx| t.add_to(card.clone(), cx)))),
            );
        }
        box_.child(head).when(all.len() > 6, |d| d.child(div().flex().child(field(&self.add_in, tr("找歌单")).bg(ca(RIVER, 0.08))))).child(list).child(div().flex().child(txt("add-make", tr("新建歌单")).on_click(cx.listener(|t, _, w, cx| {
            // 没找到的名字直接拿来用
            let name = t.add_in.read(cx).value().trim().to_string();
            t.start_making(name, Some(Dialog::Add), w, cx)
        }))))
    }

    // —— 翻看歌词 ——

    /// 滚过之后 4 秒没再动，回到当前句
    pub(super) fn settle(&mut self, cx: &mut Context<Self>) {
        if self.peek.is_some_and(|p| p.1.elapsed() > Duration::from_secs(4)) {
            self.peek = None;
            cx.notify()
        }
    }
}

/// “12 首”变“13 首”；看不懂就不动
pub(super) fn bump(note: &str, by: i64) -> String {
    note[..note.find(|c: char| !c.is_ascii_digit()).unwrap_or(note.len())].parse::<u64>().ok().filter(|n| tf!("{} 首", n) == note).map_or(note.into(), |n| tf!("{} 首", n.saturating_add_signed(by)))
}

#[cfg(test)]
mod tests {
    use super::{Hit, Hits, Song, bump};

    fn page(ids: std::ops::Range<u64>, total: usize) -> Hit {
        Hit { songs: ids.map(|id| Song { id, ..Default::default() }).collect(), total, ..Default::default() }
    }
    #[test]
    fn paging() {
        let mut h = Hits::default();
        h.add(page(1..41, 90), 40);
        assert!(h.more());
        // 有两首和上一页重复
        h.add(page(39..79, 90), 40);
        assert_eq!((h.got.songs.len(), h.more()), (78, true));
        h.add(page(79..89, 90), 40);
        assert!(!h.more());
        // 总数虚高、实际取空时也停
        let mut h = Hits::default();
        h.add(page(1..41, 600), 40);
        h.add(page(0..0, 600), 40);
        assert!(!h.more() && h.got.songs.len() == 40);
    }
    #[test]
    fn counts() {
        assert_eq!((bump("97 首", 1), bump("97 首", -1), bump("0 首", -1), bump("2019 年，5 首", 1)), ("98 首".into(), "96 首".into(), "0 首".into(), "2019 年，5 首".into()));
    }
}
