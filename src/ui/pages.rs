//! 其余页面与总渲染。
use super::{browse::TABS, ease::{End, LYRIC}, handy::Origin, look, roam::gap, room_view::bubble, shell::*, widgets::*};
use super::widgets::px;
use crate::core::model::{Kind, Media, Playlist, Song, clock};
use gpui_kit::component::slider::Slider;
use gpui_kit::{prelude::*, *};
use std::{collections::BTreeSet, sync::Arc};

const BLUE: [u32; 3] = [0xA9D0DE, 0xF6DDC2, 0xB4D6D8];
const MINT: [u32; 3] = [0xC3DDD5, 0xF6DDC2, 0xA9D0DE];
const SAND: [u32; 3] = [0xF4CFAE, 0xF9E8D0, 0xB7D3C9];
const LEAF: [u32; 3] = [0xB5D3BF, 0xE3EBD9, 0xA9CDC4];

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.rescale(window);
        let fit = Fit::new(window);
        let deep = self.page == Page::Lyrics;
        let night = look::dark();
        let tints = match self.page {
            Page::Room | Page::Search | Page::Messages => BLUE,
            Page::Player | Page::Library | Page::User => SAND,
            Page::List => LEAF,
            _ => MINT,
        };
        let page = match self.page {
            Page::Room => self.room_page(fit, cx),
            Page::Lyrics => self.lyrics_page(fit, cx),
            Page::Home => self.home(fit, cx),
            Page::Search => self.search_page(fit, window, cx),
            Page::Library | Page::User => self.who_page(fit, cx),
            Page::List => self.list_page(fit, cx),
            Page::Square => self.square_page(fit, cx),
            Page::Player => self.player(fit, cx),
            Page::Messages => self.messages(fit, cx),
            Page::Settings => self.settings(fit, cx),
            Page::Login => self.login_page(fit, cx),
        };
        let base = if deep { raw(0x123243) } else { c(PAPER) };
        let mut root = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(base)
            .text_color(if deep { wt(1.) } else { c(INK) })
            .font_family("Microsoft YaHei UI")
            .text_size(px(14.))
            .line_height(relative(1.5));
        root = match self.wall_layer(base).filter(|_| self.page != Page::Login) {
            Some(w) => root.child(w),
            None => root.child(if deep { self.paper(0x123243, [0x235468, 0x173D50, 0x7A6450]) } else { self.paper(if night { NIGHT } else { PAPER }, tints) }),
        };
        root = root.child(self.side_keys(cx)).child(
            // 滚动的内容到标题栏下边为止，不会钻到窗口按钮底下
            div().id("page").absolute().left_0().right_0().bottom_0().top(px(look::BAR)).overflow_hidden().child(div().absolute().left_0().right_0().bottom_0().top(px(look::TOP - look::BAR)).child(page)),
        ).children(self.floats(fit, cx));
        if self.page != Page::Login {
            root = root.child(match (&self.ask, self.sel.is_some() && self.on_songs()) {
                (Some((songs, at, _)), _) => self.ask_bar(songs.get(*at).map_or(String::new(), |s| s.name.clone()), fit, cx),
                (None, true) => self.push_bar(fit, cx),
                _ => self.dock(fit, deep || night, cx),
            });
        }
        if let Some(s) = self.note_of.clone() {
            let body = self.notes_sheet(&s, cx);
            root = root.child(self.drawer(fit, body, cx))
        } else if self.drawer && fit.two() {
            let body = match self.page {
                Page::Room if self.room.is_some() => Some(self.panel(true, cx)),
                Page::Player => Some(self.aside(true, cx)),
                _ => None,
            };
            if let Some(b) = body {
                root = root.child(self.drawer(fit, b, cx))
            }
        }
        if let Some(m) = self.menu_view(cx) {
            root = root.child(m)
        }
        if let Some(d) = self.dialog {
            root = root.child(self.dialog(d, fit, cx))
        }
        // 遮罩盖着时窗口也要能拖、能关
        root = root.child(look::bar(deep, window));
        if let Some((msg, _)) = &self.toast {
            root = root.child(
                div().absolute().left_0().right_0().bottom(px(if fit.phone() { 140. } else { 104. })).flex().justify_center().px(px(18.)).child(
                    div().id("toast").role(Role::Status).aria_label(msg.clone()).px(px(18.)).py(px(10.)).rounded_full().bg(ca(0x12303F, 0.94)).text_color(wt(1.)).shadow(shadow(10., 30., 0.28)).child(msg.clone()),
                ),
            )
        }
        root
    }
}

/// 长列表末尾的留白：右下角的按钮叠在内容上时多留一些，最后几行才点得到
pub(super) fn room_below(fit: Fit) -> f32 {
    if fit.phone() { 256. } else if fit.w < 960. { 210. } else { 132. }
}
/// 可滚动页面：内容落在左右边线上
pub(super) fn body(id: &'static str, fit: Fit, gap: f32) -> Stateful<Div> {
    div().id(id).size_full().overflow_y_scroll().px(px(fit.pad)).pt(px(if fit.phone() { 16. } else { 28. })).pb(px(if fit.phone() { 160. } else { 132. })).flex().flex_col().gap(px(gap))
}
pub(super) fn top() -> Div {
    div().flex().flex_none().items_center().gap(px(12.)).min_h(px(48.))
}
fn hd(title: impl Into<SharedString>) -> Div {
    div().flex().flex_none().items_center().gap(px(16.)).min_h(px(44.)).child(h2(title))
}

impl Shell {
    fn me_btn(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let (url, name) = (self.avatar.clone(), self.acc.as_ref().map(|a| a.nickname.clone()).unwrap_or_default());
        let f = self.face(&url, &name, 44., cx);
        div().id("me").role(Role::Button).aria_label("我的主页").flex_none().rounded_full().cursor_pointer().hover(|s| s.opacity(0.85)).on_click(cx.listener(|t, _, _, cx| t.go(Page::Library, cx))).child(f)
    }

    /// 一首歌。`songs` 为所在列表，点封面从这里开始放。
    pub(super) fn track(&mut self, key: &'static str, songs: &Arc<Vec<Song>>, i: usize, compact: bool, fit: Fit, cx: &mut Context<Self>) -> Stateful<Div> {
        let s = songs[i].clone();
        let on = self.mode == Mode::Solo && self.now().is_some_and(|n| n.id == s.id);
        let art = self.cov(&s.cover, &s.name, 44., 12., cx);
        let list = songs.clone();
        // 从歌单页开始放时，没取到的歌稍后补进队列
        let rest = || self.list.as_ref().filter(|_| key == "song").map_or(vec![], |l| l.rest.clone());
        let (from, after) = (Origin::List(list.clone(), i, rest()), rest());
        let dead = s.dead;
        let play = div()
            .id((key, i * 8))
            .role(Role::Button)
            .aria_label(format!("播放《{}》", s.name))
            .relative()
            .flex_none()
            .cursor_pointer()
            .child(art)
            .child(div().absolute().inset_0().rounded(px(12.)).bg(ca(0x123243, 0.46)).flex().items_center().justify_center().opacity(if on { 1. } else { 0. }).group_hover("row", |s| s.opacity(1.)).child(icon(if on && self.playing { "pause" } else { "play" }, 20., wt(1.))))
            .on_click(cx.listener(move |t, _, _, cx| {
                if dead {
                    t.tell("这首歌暂时没有音源", cx)
                } else if on {
                    t.toggle(cx)
                } else {
                    t.want_all((*list).clone(), i, after.clone(), cx)
                }
            }));
        let label = if dead { Some("暂无音源") } else if s.trial { Some("仅试听") } else { None };
        // 按歌词搜到的，多一行对上的那句
        let line = (key == "lyric").then(|| self.found.hits[5].got.words.get(&s.id)).flatten().filter(|l| !l.is_empty()).map(|l| sub(l.clone()).truncate());
        let anchor = self.anchor.clone().filter(|_| key == "heard" && self.now().is_some_and(|n| n.id == s.id));
        // 房间正在放的也标出来
        let here = self.now().is_some_and(|n| n.id == s.id);
        let mut out = row((key, i * 8 + 1)).anchor_scroll(anchor).when(here, |d| d.bg(sf(0.4))).when(dead, |d| d.opacity(0.55)).child(play).child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().flex().items_center().gap(px(8.)).child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(s.name.clone())).children(label.map(tag)))
                .child(div().flex().child(self.singers(format!("{key}-ar{i}"), &s.singers(), "", 12., cx)))
                .children(line),
        );
        if !compact && !fit.two() {
            let id = s.album_id;
            let name = div().id((key, i * 8 + 4)).max_w_full().when(id > 0, |d| d.role(Role::Button).aria_label(format!("打开专辑《{}》", s.album)).cursor_pointer().hover(|s| s.underline()).on_click(cx.listener(move |t, _, _, cx| t.open_list(id, Kind::Album, cx)))).child(sub(s.album.clone()).truncate());
            out = out.child(div().w(relative(0.3)).flex_none().flex().child(name));
        }
        let liked = self.likes.contains(&s.id);
        let mut acts = div().flex().flex_none().gap(px(8.));
        if !fit.phone() {
            let one = s.clone();
            acts = acts.child(tint(ic((key, i * 8 + 2), if liked { "heart*" } else { "heart" }, if liked { "取消喜欢" } else { "喜欢" }, c(if liked { LOVE } else { INK }))).on_click(cx.listener(move |t, _, _, cx| t.like(&one, cx))));
        }
        // 首页两列时放不下第三个按钮
        if !fit.phone() && (!compact || fit.w >= 1080. || fit.w < 740.) {
            let one = s.clone();
            acts = acts.child(tint(ic((key, i * 8 + 5), "add", "加到歌单", c(INK))).on_click(cx.listener(move |t, _, w, cx| t.start_add(one.clone(), w, cx))));
        }
        let (queued, one) = (self.in_queue(s.id), s.clone());
        acts = acts.child(tint(ic((key, i * 8 + 3), if queued { "ok" } else { "push" }, if queued { "已在队列" } else { "推到房间" }, c(INK))).on_click(cx.listener(move |t, _, _, cx| {
            if dead { t.tell("这首歌暂时没有音源", cx) } else if queued { t.tell("已经在队列里了", cx) } else { t.push(&one, cx) }
        })));
        out = out.child(acts);
        if !fit.phone() {
            out = out.child(sub(clock(songs[i].ms)).w(px(40.)).flex_none().text_right());
        }
        self.with_menu(out, s, from, cx)
    }
    fn tracks(&mut self, key: &'static str, songs: &Arc<Vec<Song>>, rows: std::ops::Range<usize>, compact: bool, fit: Fit, cx: &mut Context<Self>) -> Div {
        let mut out = div().flex().flex_col();
        for i in rows.start..rows.end.min(songs.len()) {
            out = out.child(self.track(key, songs, i, compact, fit, cx));
        }
        out
    }

    fn home(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let mut page = body("home", fit, 28.).track_scroll(&self.home_scroll).child(top().child(div().flex_1().child(h1("发现"))).child(self.me_btn(cx)));
        // 房间
        let size = (fit.w * 0.15).clamp(108., 180.);
        let hero = match self.room.clone() {
            Some(r) => {
                let s = self.room_song.clone().unwrap_or_default();
                let art = self.cov(&s.cover, &s.name, size, size / 2., cx);
                let mut faces = div().flex();
                for (i, m) in r.members.iter().filter(|m| !m.left).take(5).enumerate() {
                    let f = self.face(&m.avatar, &m.name, 30., cx);
                    faces = faces.child(div().size(px(34.)).p(px(2.)).rounded_full().bg(c(0xE6EFF2)).when(i > 0, |d| d.ml(px(-9.))).child(f));
                }
                let title = if s.name.is_empty() { "房间正开着".to_string() } else { format!("房间里在放《{}》", s.name) };
                (art, div().flex_1().min_w_0().flex().flex_col().items_start().gap(px(10.)).child(faces).child(div().w_full().text_size(px(22.)).font_weight(FontWeight::BOLD).truncate().child(title)).child(sub(format!("{} 人在听", r.online.max(1))).w_full().truncate()).child(btn("goroom", "回到房间", Tone::Primary).on_click(cx.listener(|t, _, _, cx| t.see_room(cx)))))
            }
            None => {
                let s = self.daily.first().cloned().unwrap_or_default();
                let art = self.cov(&s.cover, &s.name, size, size / 2., cx);
                (art, div().flex_1().min_w_0().flex().flex_col().items_start().gap(px(10.)).child(div().text_size(px(22.)).font_weight(FontWeight::BOLD).child("今天想和谁一起听？")).child(sub("开一间房，朋友进来就能听到同一句。").w_full().truncate()).child(btn("goroom", "去开房", Tone::Primary).on_click(cx.listener(|t, _, _, cx| t.see_room(cx)))))
            }
        };
        // 右边是私人漫游，左边线和每日推荐的第二列对齐；窄时排在下面
        let drift = self.drift_hero(size, self.room.is_some(), cx);
        let one = fit.w < 740.;
        let half = if one { fit.inner } else { ((fit.inner - 24.) / 2.).floor() };
        let side = |art: AnyElement, r: f32, text: Div| div().w(px(half)).flex().flex_none().items_center().gap(px((fit.w * 0.03).clamp(16., 36.))).child(div().flex_none().rounded(px(r)).shadow(shadow(18., 40., 0.22)).child(art)).child(text);
        page = page.child(div().flex().flex_none().when(one, |d| d.flex_col()).gap(px(24.)).child(side(hero.0, size / 2., hero.1)).child(side(drift.0, size * 0.18, drift.1)));
        // 每日推荐
        let daily = Arc::new(self.daily.clone());
        if !daily.is_empty() {
            let mut grid = div().flex().flex_wrap().gap_x(px(24.));
            let one = fit.w < 740.;
            let w = if one { fit.inner } else { ((fit.inner - 24.) / 2.).floor() };
            for i in 0..daily.len().min(6) {
                grid = grid.child(div().w(px(w)).child(self.track("daily", &daily, i, true, fit, cx)));
            }
            page = page.child(div().flex_none().child(hd("每日推荐").child(div().flex_1()).child(txt("daily-all", format!("播放全部 {} 首", daily.len())).on_click(cx.listener(|t, _, _, cx| t.want(t.daily.clone(), 0, cx))))).child(grid));
        }
        let recs: Vec<_> = self.recs.iter().take(if fit.two() { 8 } else { 12 }).cloned().collect();
        if !recs.is_empty() {
            page = page.child(div().flex_none().child(hd("推荐歌单").mb(px(6.)).child(div().flex_1()).child(txt("square", "按场景和心情找").on_click(cx.listener(|t, _, _, cx| t.open_square(cx))))).child(self.grid("rec", &recs, fit, Kind::List, cx)));
        }
        let tops: Vec<_> = self.tops.iter().take(6).cloned().collect();
        if !tops.is_empty() {
            page = page.child(div().flex_none().child(hd("榜单").mb(px(6.))).child(self.grid("top", &tops, fit, Kind::List, cx)));
        }
        page.into_any_element()
    }

    fn search_page(&mut self, fit: Fit, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        // 搜索框和标签留在上面，只有结果滚动
        let head = top().child(self.search_box(fit, window, cx)).child(div().flex_1()).child(self.me_btn(cx));
        let outer = div().size_full().px(px(fit.pad)).pt(px(if fit.phone() { 16. } else { 28. })).flex().flex_col().gap(px(if self.found.word.is_empty() { 18. } else { 8. })).child(head);
        let mut page = div().id("search").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.search_scroll).mx(px(-8.)).px(px(8.)).pb(px(room_below(fit))).flex().flex_col().gap(px(24.));
        if self.found.word.is_empty() {
            let mut words = div().flex().flex_wrap().gap(px(8.));
            if self.recent.is_empty() {
                words = words.child(sub("搜过的词会出现在这里"));
            }
            for (i, w) in self.recent.clone().into_iter().enumerate() {
                let gone = w.clone();
                words = words.child(
                    div()
                        .id(("rw", i))
                        .role(Role::Button)
                        .aria_label(format!("搜索{w}"))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(2.))
                        .max_w(px(260.))
                        .h(px(36.))
                        .pl(px(16.))
                        .pr(px(5.))
                        .rounded_full()
                        .bg(sf(0.5))
                        .hover(|s| s.bg(sf(0.9)))
                        .cursor_pointer()
                        .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(w.clone()))
                        .child(ic_of(("rw-x", i), "x", 13., format!("删除“{w}”"), c(SUB)).size(px(26.)).hover(|s| s.bg(ca(RIVER, 0.16))).on_click(cx.listener(move |t, _, _, cx| {
                            cx.stop_propagation();
                            t.recent.retain(|x| *x != gone);
                            cx.notify()
                        })))
                        .on_click(cx.listener(move |t, _, win, cx| t.search_for(w.clone(), win, cx))),
                );
            }
            page = page.child(
                div().flex_none().child(hd("最近搜过").gap(px(8.)).when(!self.recent.is_empty(), |d| {
                    d.child(tint(ic("clear", "trash", "清空最近搜过", c(INK))).on_click(cx.listener(|t, _, _, cx| {
                        t.recent.clear();
                        cx.notify()
                    })))
                })).child(words),
            );
            if !self.hot.is_empty() {
                let one = fit.w < 740.;
                let w = if one { fit.inner } else { ((fit.inner - 24.) / 2.).floor() };
                let mut grid = div().flex().flex_wrap().gap_x(px(24.));
                for (i, h) in self.hot.clone().into_iter().enumerate() {
                    let word = h.clone();
                    grid = grid.child(div().w(px(w)).child(
                        row(("hot", i)).min_h(px(48.)).cursor_pointer().child(div().w(px(20.)).flex_none().text_size(px(16.)).font_weight(FontWeight::BOLD).text_color(c(if i < 3 { 0x8A4A12 } else { SUB })).child((i + 1).to_string())).child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(h)).on_click(cx.listener(move |t, _, win, cx| t.search_for(word.clone(), win, cx))),
                    ));
                }
                page = page.child(div().flex_none().child(hd("大家在搜")).child(grid));
            }
            return outer.child(page).into_any_element();
        }
        let mut tabs = div().flex().flex_none().gap(px(24.));
        for (i, label) in TABS.into_iter().enumerate() {
            tabs = tabs.child(tab(label, label, self.found.tab == i, 14.).on_click(cx.listener(move |t, _, _, cx| {
                t.found.tab = i;
                t.search_scroll = ScrollHandle::new();
                if !t.found.hits[i].ready { t.more_hits(cx) }
                cx.notify()
            })));
        }
        let outer = outer.child(tabs);
        let tab = self.found.tab;
        let h = &self.found.hits[tab];
        let (busy, ready, end, got) = (h.busy, h.ready, End::of(h.busy, h.bad, h.more()), h.got.clone());
        let retry = |label: String| txt("more-hits", label).on_click(cx.listener(|t, _, _, cx| t.more_hits(cx)));
        if !ready {
            return outer.child(page.child(if busy { sub("正在找…") } else { div().flex().child(retry("没有取到，再试一次".into())) })).into_any_element();
        }
        if got.songs.is_empty() && got.cards.is_empty() && got.people.is_empty() {
            return outer.child(page.child(div().child(div().text_size(px(17.)).font_weight(FontWeight::BOLD).child(format!("没有找到“{}”", self.found.word))).child(sub(if tab == 4 { "检查一下昵称有没有写错。" } else if tab == 5 { "换一句，或只写其中几个字试试。" } else { "检查一下错别字，或换成歌手名试试。" })))).into_any_element();
        }
        let next = self.end("more-hits", end, |t, cx| t.more_hits(cx), cx);
        let hits = match tab {
            0 => self.tracks("hit", &Arc::new(got.songs.clone()), 0..got.songs.len(), false, fit, cx),
            1 => self.grid("ar", &got.cards, fit, Kind::Artist, cx),
            2 => self.grid("al", &got.cards, fit, Kind::Album, cx),
            4 => self.people("us", &got.people, cx),
            5 => {
                let (songs, mut rows) = (Arc::new(got.songs.clone()), div().flex().flex_col());
                for i in 0..songs.len() {
                    rows = rows.child(self.track("lyric", &songs, i, false, fit, cx))
                }
                rows
            }
            _ => self.grid("pl", &got.cards, fit, Kind::List, cx),
        };
        outer.child(page.child(div().flex_none().child(hits).children(next))).into_any_element()
    }

    pub(super) fn back_link(&self, cx: &mut Context<Self>) -> Div {
        let from = self.back_to();
        div().flex().flex_none().h(px(28.)).items_center().child(div().id("back").role(Role::Button).aria_label(format!("返回{from}")).ml(px(-4.)).flex().items_center().gap(px(3.)).cursor_pointer().text_color(c(LINK)).font_weight(FontWeight::MEDIUM).hover(|s| s.underline()).child(icon("back", 18., c(LINK))).child(div().max_w(px(260.)).truncate().child(from)).on_click(cx.listener(|t, _, _, cx| {
            t.back(cx)
        })))
    }
    /// 打开的列表里的歌：平时、挑选中、整理中三种样子
    pub(super) fn song_rows(&mut self, l: &Playlist, fit: Fit, cx: &mut Context<Self>) -> Div {
        // 只画看得见的行，前后用空白占住
        let picking = self.sel.is_some();
        let picks: Vec<_> = if picking { l.songs.iter().filter(|s| !s.dead).cloned().collect() } else { vec![] };
        let n = if picking { picks.len() } else { l.songs.len() };
        let see = self.seen_rows(n);
        let (before, after) = (see.start, n - see.end);
        let mut rows = div().flex_1().min_w_0().when(fit.phone(), |d| d.w_full()).child(self.mark_top(cx)).child(gap(before));
        if let Some(sel) = self.sel.clone() {
            for i in see.clone() {
                let s = &picks[i];
                let on = sel.contains(&s.id);
                let id = s.id;
                let art = self.cov(&s.cover, &s.name, 44., 12., cx);
                rows = rows.child(
                    row(("sel", i)).role(Role::CheckBox).aria_label(s.name.clone()).cursor_pointer().child(art).child(pair(s.name.clone(), s.artist.clone())).child(check(on)).on_click(cx.listener(move |t, _, _, cx| t.choose(id, cx))),
                );
            }
        } else if self.tidy.is_some() {
            for i in see.clone() {
                rows = rows.child(self.tidy_row(i, &l.songs[i], cx))
            }
        } else {
            rows = match self.plays() {
                Some(n) => rows.child(self.ranked(&l.songs, &n, see.clone(), fit, cx)),
                None => rows.child(self.tracks("song", &l.songs, see.clone(), self.open.0 == Kind::Album, fit, cx)),
            };
        }
        rows = rows.child(gap(after));
        if !l.rest.is_empty() || self.next_songs().is_some() {
            // 快到底时自己往后取；失败了才要点一下
            if see.end + 30 >= n && !self.more_off {
                self.more_songs(cx)
            }
            rows = rows.child(div().flex().h(px(44.)).items_center().child(if self.more_off { txt("more-songs", format!("没有取到，再试一次，共 {} 首", l.total)).on_click(cx.listener(|t, _, _, cx| t.more_songs(cx))).into_any_element() } else { sub(format!("正在取后面的，共 {} 首", l.total)).into_any_element() }));
        } else if l.songs.is_empty() {
            rows = rows.child(sub("这里还没有歌"))
        }
        rows
    }

    fn list_page(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let back = self.back_link(cx);
        let Some(l) = self.list.clone() else {
            return body("list", fit, 16.).child(back).child(sub(if self.list_busy { "正在打开…" } else { "没有打开成功，返回再试一次" })).into_any_element();
        };
        let w = if fit.phone() { 116. } else if fit.full() { 260. } else if fit.two() { 200. } else { 236. };
        let r = if self.open.0 == Kind::Artist { w / 2. } else { (fit.w * 0.03).clamp(22., 34.) };
        let art = div().flex_none().rounded(px(r)).shadow(shadow(18., 40., 0.22)).child(self.cov(&l.card.cover, &l.card.name, w, r, cx));
        let act = self.is_singer();
        let by = if act {
            div().id("owner").child(sub(l.card.note.clone()))
        } else if l.by.is_empty() {
            let (uid, name) = (l.owner_id, l.owner.clone());
            let who = div().id("owner").min_w_0().max_w_full().child(sub(l.owner.clone()).truncate());
            if uid > 0 { who.role(Role::Button).aria_label(format!("打开{name}的主页")).cursor_pointer().hover(|s| s.underline()).on_click(cx.listener(move |t, _, _, cx| t.open_user(uid, &name, "", cx))) } else { who }
        } else {
            self.singers("by".into(), &l.by, "", 13., cx)
        };
        let words = div().min_w_0().flex_1().child(div().text_size(px(if fit.phone() { 24. } else { 28. })).line_height(relative(1.35)).font_weight(FontWeight::BOLD).line_clamp(3).child(l.card.name.clone())).child(div().flex().child(by));
        let words = if act {
            words.children(self.fans_line().map(sub)).children(Some(self.since()).filter(|s| !s.is_empty()).map(sub))
        } else {
            words.child(sub(l.card.note.clone()))
        };
        // 歌手的长介绍晚一点才到，先用短的
        let story = if act { self.story(&l.about) } else { l.about.clone() };
        let space = if fit.full() { 56. } else if fit.two() { 36. } else { 44. };
        let rows = if act { self.singer_body(&l, fit, if fit.phone() { fit } else { fit.beside(fit.inner - w - space) }, cx) } else { self.song_rows(&l, fit, cx) };
        let tabs = act.then(|| self.singer_tabs(fit, cx));
        let pick = if act { None } else { self.pick_btn(cx) };
        let (songs, rest) = (l.songs.clone(), l.rest.clone());
        let acts = div().flex().items_center().gap(px(8.)).child(btn("play-all", "播放全部", Tone::Primary).flex_1().on_click(cx.listener(move |t, _, _, cx| t.want_all((*songs).clone(), 0, rest.clone(), cx)))).children(l.fav.map(|on| {
            tint(ic("star", if on { "star*" } else { "star" }, if on { "取消收藏" } else { "收藏" }, c(if on { 0x8A4A12 } else { INK }))).when(self.busy.contains("star"), |d| d.opacity(0.45)).on_click(cx.listener(|t, _, _, cx| t.star(cx)))
        })).when(act && l.owner_id > 0, |d| {
            let (uid, name, face) = (l.owner_id, l.card.name.clone(), l.card.cover.clone());
            d.child(tint(ic("act-home", "user", "歌手的个人主页", c(INK))).on_click(cx.listener(move |t, _, _, cx| t.open_user(uid, &name, &face, cx))))
        }).children(pick).when(self.can_tidy(), |d| {
            d.child(tint(ic("edit-list", "pen", "改歌单", c(INK))).on_click(cx.listener(|t, _, w, cx| t.start_editing(w, cx))))
        }).when(self.can_tidy() && !l.songs.is_empty(), |d| {
            let on = self.tidy.is_some();
            d.child(tint(ic("tidy", if on { "ok" } else { "trash" }, if on { "整理好了" } else { "移除歌曲" }, c(INK))).on_click(cx.listener(|t, _, _, cx| {
                t.tidy = if t.tidy.is_some() { None } else { Some(Default::default()) };
                t.sel = None;
                cx.notify()
            })))
        });
        // 简介默认收成几行，点一下看全文；收起时去掉换行，行数限制才准
        let open = self.about_open;
        let brief = if l.about.is_empty() { &story } else { &l.about }.split_whitespace().collect::<Vec<_>>().join(" ");
        let long = story.trim().chars().count() > l.about.trim().chars().count() || brief.chars().count() as f32 * 14. > if fit.phone() { fit.inner * 2.7 } else { w * 4.6 };
        let lines = if fit.phone() { 3 } else { 5 };
        let brief_len = brief.chars().count() as f32;
        let about_el = (!story.is_empty()).then(|| {
            div()
                .id("about")
                .when(!open, |d| d.line_clamp(lines).text_ellipsis())
                .when(long, |d| {
                    d.role(Role::Button).aria_label(if open { "收起简介" } else { "展开简介" }).cursor_pointer().hover(|s| s.text_color(c(LINK))).on_click(cx.listener(|t, _, _, cx| {
                        t.about_open = !t.about_open;
                        cx.notify()
                    }))
                })
                .child(if open { story.clone() } else { brief })
        });
        if fit.phone() {
            return body("list", fit, 16.).pb(px(room_below(fit))).track_scroll(&self.list_scroll).child(back).child(
                div().flex().flex_none().items_start().flex_col().gap(px(20.)).child(div().w_full().flex().items_center().gap(px(16.)).child(art).child(words)).children(about_el.map(|d| d.w_full())).child(acts.w_full()).children(tabs).child(rows),
            ).into_any_element();
        }
        // 左栏不动，只滚右边；窗口太矮时左栏自己也能滚
        let about = if story.is_empty() { 0. } else { (brief_len * 14. / w).ceil().min(5.) * 22. + 16. };
        let tall = w + 380. + about + if act { 40. } else { 0. };
        let left = div().id("list-info").w(px(w + 56.)).h_full().flex_none().when(open || fit.h < tall, |d| d.overflow_y_scroll()).ml(px(-28.)).px(px(28.)).pt(px(16.)).pb(px(132.)).child(
            div().flex().flex_col().gap(px(16.)).child(art).child(words.flex_none()).children(about_el).child(acts),
        );
        if let Some(tabs) = tabs {
            // 标签留在上面，只有内容滚动
            let list = div().id("list").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.list_scroll).mx(px(-8.)).px(px(8.)).pt(px(4.)).pb(px(room_below(fit))).flex().items_start().child(rows);
            let right = div().flex_1().min_w_0().h_full().ml(px(space - 28.)).pt(px(12.)).flex().flex_col().gap(px(4.)).child(tabs).child(list);
            return div().size_full().px(px(fit.pad)).pt(px(28.)).flex().flex_col().child(back).child(div().flex_1().min_h_0().flex().child(left).child(right)).into_any_element();
        }
        let right = div().id("list").flex_1().min_w_0().h_full().overflow_y_scroll().track_scroll(&self.list_scroll).ml(px(space - 28. - 8.)).mr(px(-8.)).px(px(8.)).pt(px(12.)).pb(px(room_below(fit))).flex().items_start().child(rows);
        div().size_full().px(px(fit.pad)).pt(px(28.)).flex().flex_col().child(back).child(div().flex_1().min_h_0().flex().child(left).child(right)).into_any_element()
    }

    fn bar(&self, fit: Fit) -> Div {
        div().occlude().flex().items_center().gap(px(12.)).p(px(12.)).pl(px(24.)).rounded(px(34.)).bg(c(0xF7FBFC)).shadow(shadow(18., 44., 0.26)).w(px(640f32.min(fit.w - 20.)))
    }
    fn ask_bar(&self, name: String, fit: Fit, cx: &mut Context<Self>) -> Div {
        div().absolute().left_0().right_0().bottom(px(if fit.phone() { 10. } else { 22. })).flex().justify_center().child(
            self.bar(fit)
                .when(fit.phone(), |d| d.flex_wrap().px(px(18.)))
                .child(div().when_else(fit.phone(), |d| d.w_full(), |d| d.flex_1().min_w_0()).child(div().font_weight(FontWeight::BOLD).truncate().child(format!("自己听《{name}》？"))).child(sub("你会留在房间里，只是暂时听不到大家的歌。")))
                .child(btn("ask-no", "留在现场", Tone::Soft).when(fit.phone(), |b| b.flex_1()).on_click(cx.listener(|t, _, _, cx| {
                    t.ask = None;
                    cx.notify()
                })))
                .child(btn("ask-yes", "自己听", Tone::Primary).when(fit.phone(), |b| b.flex_1()).on_click(cx.listener(|t, _, _, cx| {
                    if let Some((s, i, rest)) = t.ask.take() {
                        t.play_list(s, i, cx);
                        (t.follow, t.tail) = (rest, t.ask_tail.take())
                    }
                }))),
        )
    }
    fn push_bar(&self, fit: Fit, cx: &mut Context<Self>) -> Div {
        let n = self.sel.as_ref().map_or(0, BTreeSet::len);
        let busy = self.busy.contains("many");
        div().absolute().left_0().right_0().bottom(px(if fit.phone() { 10. } else { 22. })).flex().justify_center().child(self.bar(fit).child(div().flex_1().min_w_0().child(div().font_weight(FontWeight::BOLD).child(format!("选了 {n} 首"))).child(sub("一次最多 5 首，给别人留点位置").truncate())).child(btn("push-many", if busy { "确认中…" } else { "推到房间" }, Tone::Primary).when(busy || n == 0, |d| d.opacity(0.45)).on_click(cx.listener(|t, _, _, cx| t.push_many(cx)))))
    }

    fn player(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let Some(s) = self.now().cloned() else {
            let label = if self.drift.busy { "正在取歌…" } else { "开始漫游" };
            return body("player", fit, 16.).child(h1("自己听")).child(sub("还没有在放的歌。去发现页挑一首，或者不挑，按你的口味一直放下去。")).child(div().flex().child(btn("drift", label, Tone::Plain).on_click(cx.listener(|t, _, _, cx| t.start_drift(cx))))).into_any_element();
        };
        let w = if fit.phone() { fit.inner.min(fit.w * 0.86) } else if fit.two() { (fit.inner - 36.) / 2. } else if fit.full() { 400. } else if fit.w >= 1080. { 330. } else { 300. };
        // 矮窗口或放大后，封面让出标题、按钮和悬浮坞的高度
        let room = fit.h - if fit.phone() { 415. } else if fit.two() { 440. } else { 390. };
        let w = if fit.phone() { w } else { w.min(fit.h * if fit.two() { 0.42 } else { 0.48 }) }.min(room.max(120.));
        // 标题与悬浮坞之间的高度都给歌词和右栏，太高时居中
        let tall = (fit.h - 28. - 58. - 120. - 36.).clamp(w + 184., (w + 184.).max(820.));
        let (side, gap) = if fit.full() { (320., 52.) } else if fit.w >= 1080. { (290., 36.) } else { (270., 28.) };
        let (cur, total) = self.time_left();
        let (album, liked, queued) = (s.album_id, self.likes.contains(&s.id), self.in_queue(s.id));
        let art = self.cov(&s.cover, &s.name, w, if fit.phone() { 28. } else { 36. }, cx);
        let (mark, mode) = match self.repeat {
            Repeat::All => ("repeat", "顺序播放，点一下换成单曲循环"),
            Repeat::One => ("once", "单曲循环，点一下换成随机播放"),
            Repeat::Shuffle => ("shuffle", "随机播放，点一下换成顺序播放"),
        };
        let (push, one, fav) = (s.clone(), s.clone(), s.clone());
        // 封面缩得再小，也要放得下那一行图标
        let least = w.max(if fit.two() { 320. } else { 240. });
        // 播放方式、全屏歌词、译文；右栏收起来时，它的三个入口也排在这一行
        let mut tools = div()
            .flex()
            .mt(px(-6.))
            .when_else(fit.two(), |d| d.justify_between(), |d| d.gap(px(8.)))
            .child(if self.hearting() { tint(ic("heart-off", "pulse", "正在心动模式，点一下退出", c(0x8A4A12))).on_click(cx.listener(|t, _, _, cx| t.stop_heart(cx))) } else if self.drifting() { tint(ic("dislike", "dislike", "不喜欢，换一首", c(INK))).on_click(cx.listener(|t, _, _, cx| t.dislike(cx))) } else { tint(ic("mode", mark, mode, c(INK))).on_click(cx.listener(|t, _, _, cx| {
                t.repeat = match t.repeat {
                    Repeat::All => Repeat::One,
                    Repeat::One => Repeat::Shuffle,
                    Repeat::Shuffle => Repeat::All,
                };
                let now = match t.repeat {
                    Repeat::All => "顺序播放",
                    Repeat::One => "单曲循环",
                    Repeat::Shuffle => "随机播放",
                };
                t.tell(now, cx)
            })) })
            .child(tint(ic("p-full", "full", "全屏歌词", c(INK))).on_click(cx.listener(|t, _, _, cx| t.go(Page::Lyrics, cx))))
            .child(tint(ic("p-mini", "mini", "小窗模式", c(INK))).on_click(cx.listener(|t, _, _, cx| t.open_mini(cx))))
            // 中等宽度这一排还有“接下来”那三个，放不下第八个
            .when(!fit.two(), |d| d.child(self.band_btn("p-band", cx)))
            .child(self.trans_btn("trans", cx))
            .child(self.sleep_btn("p-sleep", cx));
        if fit.two() {
            for (k, mark, label) in [(Side::Next, "list", "接下来"), (Side::Comments, "note", "评论"), (Side::Similar, "alike", "相似歌曲")] {
                tools = tools.child(tint(ic(("side", k as usize), mark, label, c(INK))).on_click(cx.listener(move |t, _, _, cx| {
                    t.see_side(k);
                    t.drawer = true;
                    cx.notify()
                })))
            }
        }
        let left = div()
            .flex_none()
            // 和封面同宽；封面收得很小时，仍放得下一排七个按钮
            .when_else(fit.phone(), |d| d.w_full(), |d| d.w(px(least)))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(if fit.phone() { self.sides(fit.inner, w, div().rounded(px(28.)).shadow(shadow(18., 40., 0.24)).child(art).into_any_element(), cx) } else { div().w(px(w)).child(div().rounded(px(36.)).shadow(shadow(26., 60., 0.26)).child(art)) })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .mt(px(6.))
                    .child(div().flex_1().min_w_0().child(div().text_size(px(22.)).line_height(relative(1.35)).font_weight(FontWeight::BOLD).truncate().child(s.name.clone())).child(
                        div()
                            .flex()
                            // 这一栏窄时，歌手和专辑各占一行
                            .when(w < 320., |d| d.flex_col().items_start())
                            .gap_x(px(2.))
                            .child(self.singers("p-ar".into(), &s.singers(), "", 13., cx))
                            .when(album > 0, |d| d.child(div().id("album").min_w_0().max_w_full().cursor_pointer().hover(|s| s.underline()).child(sub(format!("《{}》", s.album)).truncate()).on_click(cx.listener(move |t, _, _, cx| t.open_list(album, Kind::Album, cx))))),
                    ))
                    .child(tint(ic("p-like", if liked { "heart*" } else { "heart" }, if liked { "取消喜欢" } else { "喜欢" }, c(if liked { LOVE } else { INK }))).on_click(cx.listener(move |t, _, _, cx| t.like(&fav, cx))))
                    .child(tint(ic("p-add", "add", "加到歌单", c(INK))).on_click(cx.listener(move |t, _, w, cx| t.start_add(one.clone(), w, cx))))
                    .child(tint(ic("p-push", if queued { "ok" } else { "push" }, if queued { "已在队列" } else { "推到房间" }, c(INK))).on_click(cx.listener(move |t, _, _, cx| if queued { t.tell("已经在队列里了", cx) } else { t.push(&push, cx) }))),
            )
            .child(div().child(div().h(px(24.)).flex().items_center().child(div().w_full().child(Slider::new(&self.seek).accessibility_label("播放进度")))).child(div().flex().justify_between().child(tiny(cur)).child(tiny(total))))
            .child(tools);
        let tri = if fit.phone() {
            left
        } else {
            let gap = if fit.two() { 36. } else { gap };
            let words_w = fit.inner - least - gap - if fit.two() { 0. } else { side + gap };
            // 封面在正中，两边的歌词和右栏上下一样高
            let words = self.words(words_w, tall - 16., LYRIC, cx);
            let tri = div().flex().flex_none().items_center().h(px(tall)).gap(px(gap)).child(left).child(div().flex_1().min_w_0().h_full().pt(px(8.)).child(words));
            if fit.two() { tri } else { tri.child(div().flex_none().w(px(side)).h_full().child(self.aside(false, cx))) }
        };
        let mut page = div().size_full().px(px(fit.pad)).pt(px(if fit.phone() { 16. } else { 28. })).pb(px(if fit.phone() { 144. } else { 120. })).flex().flex_col();
        if !fit.phone() {
            page = page.child(top().child(if self.hearting() { div().child(h1("心动模式")).child(sub("从你喜欢的歌出发，夹着相近的歌")) } else if self.drifting() { div().child(h1("私人漫游")).child(sub("按你的口味一直放下去")) } else { div().child(h1("自己听")).child(sub(format!("列表里有 {} 首", self.queue.len()))) }));
        }
        page = page.child(div().flex_1()).child(tri).child(div().flex_1());
        page.into_any_element()
    }

    fn see_side(&mut self, k: Side) {
        if self.side != k {
            self.side = k;
            (self.aside_n, self.aside_scroll) = (60, ScrollHandle::new())
        }
    }
    fn aside(&mut self, drawer: bool, cx: &mut Context<Self>) -> AnyElement {
        let mut bar = div().flex().flex_1().gap(px(24.));
        for (k, label) in [(Side::Next, "接下来"), (Side::Comments, "评论"), (Side::Similar, "相似")] {
            bar = bar.child(tab(label, label, self.side == k, 14.).on_click(cx.listener(move |t, _, _, cx| {
                t.see_side(k);
                cx.notify()
            })));
        }
        let head = div().flex().flex_none().items_center().h(px(44.)).child(bar).when(self.side == Side::Next && self.drifting(), |d| d.child(tint(ic("redrift", "again", "后面的换一批", c(INK))).on_click(cx.listener(|t, _, _, cx| t.redrift(cx))))).when(self.side == Side::Next && self.queue.len() > 1 && !self.drifting(), |d| d.child(tint(ic("wipe-queue", "wipe", "清空队列，只留正在放的", c(INK))).on_click(cx.listener(|t, _, _, cx| t.wipe_queue(cx))))).when(drawer, |d| d.child(self.close_btn(cx)));
        let mut list = div().id("aside").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.aside_scroll).mx(px(-6.)).px(px(6.)).pt(px(8.));
        match self.side {
            Side::Comments if self.note_of.is_some() => return div().size_full().child(head).into_any_element(),
            Side::Comments => return div().size_full().flex().flex_col().gap(px(2.)).child(head).child(self.notes_body(cx)).into_any_element(),
            k => {
                let next = k == Side::Next;
                let all = if next { &self.queue } else { &self.similar };
                let (total, start) = (all.len(), if next { self.idx + 1 } else { 0 });
                let songs: Vec<_> = all.iter().cloned().enumerate().skip(start).take(self.aside_n).collect();
                let left = total.saturating_sub(start + songs.len());
                if next && self.wiped.is_some() && total == 1 {
                    list = list.child(sub("队列清空了，只留下正在放的这首")).child(div().flex().child(txt("unwipe", "撤销").on_click(cx.listener(|t, _, _, cx| t.unwipe(cx)))));
                } else if songs.is_empty() {
                    list = list.child(sub(if next && self.drifting() { "正在取后面的歌" } else if next { "后面没有了，会从头开始" } else { "还没有取到相似歌曲" }));
                }
                for (i, s) in songs {
                    if next {
                        list = list.child(self.queue_row(i, &s, drawer, cx));
                        continue;
                    }
                    let art = self.cov(&s.cover, &s.name, 44., 12., cx);
                    let one = s.clone();
                    let r = row(("sim", i)).cursor_pointer().child(art).child(self.song_pair(format!("sim-ar{i}"), &s, cx)).child(sub(clock(s.ms))).on_click(cx.listener(move |t, _, _, cx| t.play_list(vec![one.clone()], 0, cx)));
                    list = list.child(self.with_menu(r, s.clone(), Origin::One, cx));
                }
                list = list.children(self.end("aside-more", End::of(false, false, left > 0), |t, cx| {
                    t.aside_n += 60;
                    cx.notify()
                }, cx))
            }
        }
        div().size_full().flex().flex_col().gap(px(6.)).child(head).child(list).into_any_element()
    }

    fn messages(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let phone = fit.phone();
        let w = if phone { fit.inner } else if fit.full() { 280. } else if fit.two() { 220. } else { 250. };
        let mut out = div().size_full().px(px(fit.pad)).pt(px(if phone { 16. } else { 28. })).pb(px(if phone { 144. } else { 120. })).flex().gap(px(if fit.full() { 56. } else { 44. }));
        if !phone || self.peer.is_none() {
            let mut list = div().id("chats").flex_1().min_h_0().overflow_y_scroll().px(px(10.)).mx(px(-10.));
            if self.chats.is_empty() {
                list = list.child(sub("还没有私信"));
            }
            for (i, m) in self.chats.clone().into_iter().enumerate() {
                let on = self.peer.as_ref().is_some_and(|p| p.uid == m.uid);
                let face = self.face(&m.avatar, &m.who, 40., cx);
                let mut r = row(("chat", i)).min_h(px(60.)).px(px(10.)).mx(px(-10.)).rounded(px(18.)).cursor_pointer().when(on, |d| d.bg(sf(0.6))).child(face).child(pair(m.who.clone(), m.last.clone()));
                if m.unread > 0 && !on {
                    r = r.child(div().flex_none().min_w(px(20.)).px(px(6.)).rounded_full().bg(c(LAMP)).text_color(c(LAMP_INK)).text_size(px(12.)).line_height(px(18.)).text_center().child(m.unread.to_string()));
                }
                list = list.child(r.on_click(cx.listener(move |t, _, _, cx| t.open_chat(m.clone(), cx))));
            }
            out = out.child(div().w(px(w)).flex_none().h_full().flex().flex_col().gap(px(10.)).child(top().child(h1("私信"))).child(list));
        }
        if let Some(p) = self.peer.clone() {
            let mut list = div().id("thread").size_full().overflow_y_scroll().track_scroll(&self.dm_scroll).flex().flex_col().gap(px(10.)).child(div().flex_1());
            for (i, m) in self.history.clone().into_iter().enumerate() {
                let item = div().flex().flex_none().flex_col().gap(px(4.)).map(|d| if m.mine { d.items_end() } else { d.items_start() });
                let card = m.shared.as_ref().map(|s| self.shared_card(i, s, cx));
                let room = if m.mine { None } else { self.invite_line(i, &m.text, cx) };
                let media = match &m.media {
                    Some(Media::Pic(s)) => Some(self.chat_pic(("dm-pic", i), s, Self::in_sight(&self.dm_scroll, i + 1), cx)),
                    Some(Media::Voice { url, secs }) => Some(self.voice_bubble(i, m.id, url, *secs, m.mine, Self::in_sight(&self.dm_scroll, i + 1), cx)),
                    None => None,
                };
                list = list.child(item.children(card).children(media).when(!m.text.is_empty(), |d| d.child(bubble(m.text.clone(), m.mine))).children(room));
            }
            let latest = (super::past::below(&self.dm_scroll) > 240. * look::zoom()).then(|| super::roam::afloat(super::roam::down_btn(self.dm_scroll.clone(), false, cx)));
            let faces = if self.smiling { Some(self.faces(false, cx).when(!phone, |d| d.max_w(px(380.)))) } else { None };
            let mut head = top();
            if phone {
                head = head.child(tint(ic("dm-back", "back", "返回私信列表", c(INK))).on_click(cx.listener(|t, _, _, cx| {
                    t.peer = None;
                    cx.notify()
                })));
            }
            let face = self.face(&p.avatar, &p.who, 36., cx);
            let q = p.clone();
            head = head.child(div().flex_1().min_w_0().flex().child(
                div().id("dm-who").role(Role::Button).aria_label(format!("打开{}的主页", p.who)).min_w_0().flex().items_center().gap(px(12.)).cursor_pointer().hover(|s| s.opacity(0.8)).child(face).child(h2(p.who.clone())).on_click(cx.listener(move |t, _, _, cx| t.open_user(q.uid, &q.who, &q.avatar, cx))),
            ));
            if self.room.is_some() {
                let sent = self.busy.contains(&format!("inv{}", p.uid));
                let q = p.clone();
                head = head.child(btn("dm-inv", if sent { "已邀请" } else { "邀请来听" }, Tone::Plain).when(sent, |d| d.opacity(0.5)).on_click(cx.listener(move |t, _, _, cx| t.invite(&q, cx))));
            }
            out = out.child(
                div().flex_1().min_w_0().h_full().flex().flex_col().gap(px(10.)).child(head).child(self.pic_drop(div().relative().flex_1().min_h_0().child(list).children(latest), false, cx)).children(faces).children(self.draft_bar(false, cx)).child(if let Some(bar) = self.take_bar(cx) { bar } else {
                    div().flex().flex_none().items_center().gap(px(8.)).child(div().flex().flex_none().child(self.smile(cx).size(px(46.))).child(self.pic_btn(false, cx).size(px(46.)))).child(self.say_field(&self.dm, "私信内容", false, cx)).child(self.mic_btn(cx)).child(ic("dm-send", "push", "发送", wt(1.)).size(px(46.)).bg(solid()).hover(|s| s.bg(solid_over())).on_click(cx.listener(|t, _, w, cx| t.send_dm(w, cx))))
                }),
            );
        } else if !phone {
            out = out.child(div().flex_1().h_full().flex().items_center().justify_center().child(sub("选一个人，看看聊了什么")));
        }
        out.into_any_element()
    }

    fn settings(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let mut acc = div().flex_1().min_w(px(280.)).child(hd("账号"));
        let me = self.acc.as_ref().map(|a| a.uid.clone());
        for (i, (slot, a)) in self.accounts.clone().into_iter().enumerate() {
            let on = Some(&a.uid) == me.as_ref();
            let url = if on { self.avatar.clone() } else { String::new() };
            let face = self.face(&url, &a.nickname, 44., cx);
            let mut r = div().flex().items_center().gap(px(12.)).min_h(px(56.)).child(face).child(pair(a.nickname.clone(), if on { "正在使用" } else { "已保存登录" }));
            if on {
                r = r.child(txt("logout", "退出登录").on_click(cx.listener(|t, _, _, cx| {
                    t.dialog = Some(Dialog::Logout);
                    cx.notify()
                })));
            } else {
                r = r.child(txt(("use", i), "切换到这个账号").on_click(cx.listener(move |t, _, _, cx| t.switch(&slot, cx))));
            }
            acc = acc.child(r);
        }
        acc = acc.child(div().flex().child(txt("add", "扫码添加账号").on_click(cx.listener(|t, _, _, cx| {
            t.go(Page::Login, cx);
            t.start_login(cx)
        }))));
        let mut q = div().flex().gap(px(24.));
        for (k, label) in [("standard", "标准"), ("exhigh", "极高"), ("lossless", "无损")] {
            q = q.child(tab(label, label, self.level == k, 14.).on_click(cx.listener(move |t, _, _, cx| {
                t.level = k;
                t.tell("音质从下一首开始生效", cx)
            })));
        }
        // 窄窗口的悬浮坞放不下音量
        let vol = (fit.w < 860.).then(|| div().mt(px(16.)).child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child("音量")).child(div().flex().items_center().gap(px(12.)).h(px(44.)).max_w(px(280.)).on_scroll(Self::vol_wheel(false, cx)).child(icon("vol", 20., c(RIVER))).child(div().flex_1().child(Slider::new(&self.vol).accessibility_label("我的音量")))));
        let play = div().flex_1().min_w(px(280.)).child(hd("播放")).child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child("音质")).child(q).child(sub("高音质需要账号有相应权限。")).children(vol).child(div().mt(px(16.)).flex().child(txt("set-tr", if self.translate { "歌词译文：显示" } else { "歌词译文：不显示" }).on_click(cx.listener(|t, _, _, cx| {
            t.translate = !t.translate;
            cx.notify()
        })))).child(div().flex().child(txt("set-ro", if self.romaji { "歌词罗马音：显示" } else { "歌词罗马音：不显示" }).on_click(cx.listener(|t, _, _, cx| {
            t.romaji = !t.romaji;
            cx.notify()
        })))).child(div().flex().child(txt("set-mini", "切换到小窗模式").on_click(cx.listener(|t, _, _, cx| t.open_mini(cx))))).child(self.band_setting(cx)).child(div().flex().child(txt("set-sleep", self.sleep_left().map_or("定时关闭".into(), |l| format!("定时关闭：{l}"))).on_click(cx.listener(|t, _, _, cx| {
            t.dialog = Some(Dialog::Sleep);
            cx.notify()
        })))).child(
            div()
                .id("set-tray")
                .role(Role::CheckBox)
                .aria_label("关窗后留在托盘继续放")
                .flex()
                .items_center()
                .gap(px(10.))
                .h(px(44.))
                .cursor_pointer()
                .child(check(self.tray))
                .child("关窗后留在托盘继续放")
                .on_click(cx.listener(|t, _, _, cx| {
                    t.tray = !t.tray;
                    cx.notify()
                })),
        ).child(
            div()
                .id("set-notify")
                .role(Role::CheckBox)
                .aria_label("有新私信或有人 @ 我时提醒")
                .flex()
                .items_center()
                .gap(px(10.))
                .h(px(44.))
                .cursor_pointer()
                .child(check(self.notify))
                .child("有新私信或有人 @ 我时提醒")
                .on_click(cx.listener(|t, _, _, cx| {
                    t.notify = !t.notify;
                    cx.notify()
                })),
        ).child(self.report_setting(cx));
        let look = self.look_settings(cx);
        let keys = self.keys_setting(fit, cx);
        body("settings", fit, 20.)
            .child(self.back_link(cx))
            .child(top().child(h1("设置")))
            .child(div().flex().flex_none().flex_wrap().gap_x(px(72.)).gap_y(px(28.)).child(acc).child(play).child(look))
            .child(keys)
            .child(div().flex_none().child(hd("鼠标操作")).child(sub("在音量条上滚滚轮：调音量。自己听时双击一句歌词，从那里开始放。窄窗口点封面看歌词，再点一下翻回来。").max_w(px(720.))).child(sub("歌曲上点右键：下一首播放、加到队列、加到歌单、查看评论等。“接下来”里的歌可以拖动排序。").max_w(px(720.))))
            .child(div().flex_none().child(hd("说明")).child(sub("这是第三方播放器，和网易云音乐官方无关。登录信息只保存在这台电脑上。网易云提示网络有风险时，程序会先问你是否继续，每次打开只问一次；不继续就暂停所有请求 30 分钟。").max_w(px(720.))).when(self.risk_never, |d| {
                d.child(div().mt(px(8.)).child(sub("你选过不再提示，现在遇到风险会直接继续。"))).child(div().flex().child(txt("risk-back", "恢复风险提示").on_click(cx.listener(|t, _, _, cx| t.restore_risk(cx)))))
            }))
            .into_any_element()
    }

    fn login_page(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let words = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(12.))
            .max_w(px(400f32.min(fit.inner)))
            .child(img(look::mark()).size(px(56.)).ml(px(-1.7)))
            .child(div().text_size(px(30.)).line_height(relative(1.35)).font_weight(FontWeight::BOLD).child("进来坐，歌已经开始了"))
            .child(div().text_color(c(SUB)).child("用网易云音乐 App 扫码，就能带着你的歌单和好友一起过来。"))
            .child(div().text_size(px(12.)).text_color(c(SUB)).child(div().child("这是第三方播放器，和网易云音乐官方无关。")).child(div().child("登录信息只保存在这台电脑上。")))
            .when(self.acc.is_some(), |d| d.child(txt("login-back", "先不添加，返回").on_click(cx.listener(|t, _, _, cx| {
                t.login.seq += 1;
                t.back(cx)
            }))));
        let ready = self.login.qr.is_some();
        let code = qr(self.login.qr.as_deref().unwrap_or_default(), 236.).when(self.login.note.starts_with("已扫码"), |d| d.opacity(0.4));
        let right = div().flex().flex_none().flex_col().items_center().gap(px(14.)).child(code).child(div().text_center().child(div().font_weight(FontWeight::BOLD).child(self.login.note.clone())).when(ready, |d| d.child(sub("二维码几分钟后会失效，会自动换新")))).child(txt("renew", "换一个二维码").on_click(cx.listener(|t, _, _, cx| t.start_login(cx))));
        div().size_full().px(px(fit.pad)).flex().items_center().justify_center().child(div().flex().items_center().gap(px(56.)).when(fit.w < 740., |d| d.flex_col().gap(px(32.))).child(words).child(right)).into_any_element()
    }
}
