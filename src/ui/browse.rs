//! 找歌：打开歌单、歌手、专辑并逐级返回，搜索翻页，加到歌单，翻看歌词。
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
    time::{Duration, Instant},
};

/// 搜索的五类结果
pub const TABS: [&str; 5] = ["单曲", "歌手", "专辑", "歌单", "用户"];

#[derive(Default)]
pub struct Found {
    pub word: String,
    pub tab: usize,
    pub hits: [Hits; 5],
}
#[derive(Default)]
pub struct Hits {
    pub busy: bool,
    /// 至少取到过一页
    pub ready: bool,
    pub(super) next: usize,
    pub got: Hit,
}
impl Hits {
    pub fn more(&self) -> bool {
        self.next < self.got.total
    }
    /// 接上一页。空页表示到底；翻页期间排名会变，重复的不要
    pub(super) fn add(&mut self, page: Hit, size: usize) {
        let empty = page.songs.is_empty() && page.cards.is_empty() && page.people.is_empty();
        let (s, c): (HashSet<_>, HashSet<_>) = (self.got.songs.iter().map(|s| s.id).collect(), self.got.cards.iter().map(|c| c.id).collect());
        self.got.songs.extend(page.songs.into_iter().filter(|x| !s.contains(&x.id)));
        self.got.cards.extend(page.cards.into_iter().filter(|x| !c.contains(&x.id)));
        let p: HashSet<_> = self.got.people.iter().map(|f| f.uid).collect();
        self.got.people.extend(page.people.into_iter().filter(|x| !p.contains(&x.uid)));
        self.next += size;
        self.got.total = if empty { 0 } else { page.total };
        (self.busy, self.ready) = (false, true);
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
    pub song: Song,
    pub has: HashSet<u64>,
}

impl Shell {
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
            Some(Page::Library) => "我的".into(),
            Some(Page::Messages) => "私信".into(),
            Some(Page::Settings) => "设置".into(),
            Some(Page::User) => self.seen.last().map(|s| s.who.name.clone()).filter(|n| !n.is_empty()).unwrap_or("返回".into()),
            Some(Page::Search) => "搜索".into(),
            Some(Page::Home) => "发现".into(),
            Some(Page::Room) => "房间".into(),
            Some(Page::Player) => "自己听".into(),
            Some(Page::List) => self.seen.last().and_then(|s| s.list.as_ref()).map_or("返回".into(), |l| l.card.name.clone()),
            _ => "返回".into(),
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
        h.busy = true;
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
                    h.busy = false;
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
    fn each_list(&mut self, kind: Kind, id: u64, mut f: impl FnMut(&mut Playlist)) {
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
            Kind::Artist => "歌手".into(),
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
            t.tell(if on { "已收藏" } else { "已取消收藏" }, cx)
        });
        cx.notify()
    }
    pub(super) fn unstar_body(&mut self, box_: Div, title: impl Fn(&str) -> Div, cx: &mut Context<Self>) -> Div {
        let Some((kind, card)) = self.unstar.clone() else { return box_ };
        let what = match kind {
            Kind::List => "歌单",
            Kind::Album => "专辑",
            Kind::Artist => "歌手",
        };
        let since = self.since();
        let loss = match kind {
            Kind::Artist if since.is_empty() => "关注天数可能会清零。".into(),
            Kind::Artist => format!("你{since}，取消后天数可能会清零。"),
            _ => String::new(),
        };
        box_.child(title("取消收藏？")).child(sub(format!("“{}”会从你收藏的{what}里移除。{loss}", card.name))).child(
            div()
                .flex()
                .gap(px(12.))
                .child(btn("unstar-no", "留着", Tone::Soft).flex_1().on_click(cx.listener(|t, _, _, cx| {
                    t.dialog = None;
                    cx.notify()
                })))
                .child(btn("unstar-yes", "取消收藏", Tone::Primary).flex_1().on_click(cx.listener(move |t, _, _, cx| {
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
        self.add_in.update(cx, |s, cx| s.set_value("", window, cx));
        self.ask_add(song, cx)
    }
    pub fn ask_add(&mut self, song: Song, cx: &mut Context<Self>) {
        self.adding = Some(Adding { song, has: HashSet::new() });
        self.dialog = Some(Dialog::Add);
        // 启动时没取到歌单，这里补一次
        if self.own.is_empty() {
            self.load_own(cx)
        }
        cx.notify()
    }
    pub(super) fn add_to(&mut self, card: Card, cx: &mut Context<Self>) {
        let Some(song) = self.adding.as_ref().map(|a| a.song.clone()) else { return };
        // 一次只加一个歌单
        if !self.busy.insert("add".into()) {
            return;
        }
        self.add_at = card.id;
        let (a, id) = (self.api.clone(), song.id);
        self.run(cx, async move { a.add_to_list(card.id, id).await }, move |t, r, cx| {
            t.busy.remove("add");
            let same = t.adding.as_ref().is_some_and(|a| a.song.id == id);
            match r {
                Ok(true) => {
                    if let Some(c) = t.own.iter_mut().find(|c| c.id == card.id) {
                        c.note = bump(&c.note, 1)
                    }
                    if let Some(l) = t.list.as_mut().filter(|_| t.open == (Kind::List, card.id)) {
                        Arc::make_mut(&mut l.songs).insert(0, song);
                        l.total += 1;
                        l.card.note = bump(&l.card.note, 1)
                    }
                    if same && t.dialog == Some(Dialog::Add) {
                        t.dialog = None
                    }
                    t.tell(format!("已加到《{}》", card.name), cx)
                }
                Ok(false) => {
                    if let Some(a) = t.adding.as_mut().filter(|_| same) {
                        a.has.insert(card.id);
                    }
                    t.tell(format!("《{}》里已经有这首歌了", card.name), cx)
                }
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }
    /// 弹窗内容：要加的歌，和自己建的歌单
    pub(super) fn add_body(&mut self, box_: Div, title: Div, cx: &mut Context<Self>) -> Div {
        let Some((song, has)) = self.adding.as_ref().map(|a| (a.song.clone(), a.has.clone())) else { return box_ };
        let all: Vec<_> = self.own.iter().skip(1).cloned().collect();
        let word = self.add_in.read(cx).value().trim().to_lowercase();
        let some: Vec<_> = all.iter().filter(|c| c.name.to_lowercase().contains(&word)).cloned().collect();
        let head = div().flex().items_center().gap(px(12.)).child(div().flex_1().min_w_0().child(title).child(sub(format!("{}，{}", song.name, song.artist)).truncate())).child(tint(ic("dlg-x", "x", "关闭", c(INK))).on_click(cx.listener(|t, _, _, cx| {
            t.dialog = None;
            cx.notify()
        })));
        let mut list = div().id("add-lists").max_h(px(320.)).overflow_y_scroll().mx(px(-6.)).px(px(6.)).flex().flex_col();
        if some.is_empty() {
            list = list.child(sub(if self.busy.contains("own") {
                "正在取歌单…"
            } else if all.is_empty() {
                "还没有自己建的歌单，先建一个吧。"
            } else {
                "没有叫这个名字的歌单"
            }));
        }
        for card in some {
            let art = self.cov(&card.cover, &card.name, 44., 12., cx);
            let (had, now) = (has.contains(&card.id), self.busy.contains("add") && self.add_at == card.id);
            let mark = if had { "已在里面" } else if now { "正在加…" } else { "" };
            list = list.child(
                row(("add", card.id)).role(Role::Button).aria_label(format!("加到《{}》", card.name)).child(art).child(pair(card.name.clone(), card.note.clone())).when(!mark.is_empty(), |d| d.child(sub(mark).flex_none())).when(!had, |d| d.cursor_pointer().on_click(cx.listener(move |t, _, _, cx| t.add_to(card.clone(), cx)))),
            );
        }
        box_.child(head).when(all.len() > 6, |d| d.child(div().flex().child(field(&self.add_in, "找歌单").bg(ca(RIVER, 0.08))))).child(list).child(div().flex().child(txt("add-make", "新建歌单").on_click(cx.listener(|t, _, w, cx| {
            // 没找到的名字直接拿来用
            let name = t.add_in.read(cx).value().trim().to_string();
            t.start_making(name, true, w, cx)
        }))))
    }

    // —— 翻看歌词 ——

    /// 从第几句开始显示：平时跟着当前句，滚过滚轮就停在那里
    pub(super) fn first_line(&self, n: usize) -> usize {
        let end = self.lines.len().saturating_sub(n);
        match self.peek {
            Some((at, _)) => (at.round().max(0.) as usize).min(end),
            None => self.line().unwrap_or(0).saturating_sub(1).min(end),
        }
    }
    pub(super) fn roll(n: usize, cx: &mut Context<Self>) -> impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |t: &mut Self, e: &ScrollEvent, _, cx| {
            let end = t.lines.len().saturating_sub(n) as f32;
            let by = f32::from(e.delta.pixel_delta(gpui_kit::px(20.)).y) / 40.;
            let at = t.peek.map_or(t.first_line(n) as f32, |p| p.0);
            t.peek = (end > 0.).then(|| ((at - by).clamp(0., end), Instant::now()));
            cx.notify()
        })
    }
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
    note.strip_suffix(" 首").and_then(|n| n.parse::<u64>().ok()).map_or(note.into(), |n| format!("{} 首", n.saturating_add_signed(by)))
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
