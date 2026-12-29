//! 其余页面与总渲染。
use super::{browse::TABS, handy::Origin, look, room_view::bubble, shell::*, widgets::*};
use super::widgets::px;
use crate::core::model::{Kind, Song, clock};
use gpui_kit::component::slider::Slider;
use gpui_kit::{prelude::*, *};
use std::{collections::BTreeSet, rc::Rc};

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
            Page::Player | Page::Library => SAND,
            Page::List => LEAF,
            _ => MINT,
        };
        let page = match self.page {
            Page::Room => self.room_page(fit, cx),
            Page::Lyrics => self.lyrics_page(fit, cx),
            Page::Home => self.home(fit, cx),
            Page::Search => self.search_page(fit, cx),
            Page::Library => self.library(fit, cx),
            Page::List => self.list_page(fit, cx),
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
        root = root.child(self.side_keys(cx)).child(div().absolute().inset_0().child(page));
        if self.page != Page::Login {
            root = root.child(match (&self.ask, self.sel.is_some() && self.page == Page::List) {
                (Some((songs, at)), _) => self.ask_bar(songs.get(*at).map_or(String::new(), |s| s.name.clone()), fit, cx),
                (None, true) => self.push_bar(fit, cx),
                _ => self.dock(fit, deep || night, cx),
            });
        }
        if self.drawer && fit.two() {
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

/// 可滚动页面：内容落在左右边线上
fn body(id: &'static str, fit: Fit, gap: f32) -> Stateful<Div> {
    div().id(id).size_full().overflow_y_scroll().px(px(fit.pad)).pt(px(if fit.phone() { 16. } else { 28. })).pb(px(if fit.phone() { 160. } else { 132. })).flex().flex_col().gap(px(gap))
}
fn top() -> Div {
    div().flex().flex_none().items_center().gap(px(12.)).min_h(px(48.))
}
fn hd(title: impl Into<SharedString>) -> Div {
    div().flex().flex_none().items_center().gap(px(16.)).min_h(px(44.)).child(h2(title))
}

impl Shell {
    fn me_btn(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let (url, name) = (self.avatar.clone(), self.acc.as_ref().map(|a| a.nickname.clone()).unwrap_or_default());
        let f = self.face(&url, &name, 44., cx);
        div().id("me").role(Role::Button).aria_label("设置与账号").flex_none().rounded_full().cursor_pointer().hover(|s| s.opacity(0.85)).on_click(cx.listener(|t, _, _, cx| t.go(Page::Settings, cx))).child(f)
    }

    /// 一首歌。`songs` 为所在列表，点封面从这里开始放。
    pub(super) fn track(&mut self, key: &'static str, songs: &[Song], i: usize, compact: bool, fit: Fit, cx: &mut Context<Self>) -> Stateful<Div> {
        let s = songs[i].clone();
        let on = self.mode == Mode::Solo && self.now().is_some_and(|n| n.id == s.id);
        let art = self.cov(&s.cover, &s.name, 44., 12., cx);
        let list = Rc::new(songs.to_vec());
        let from = Origin::List(list.clone(), i);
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
                    t.want((*list).clone(), i, cx)
                }
            }));
        let label = if dead { Some("暂无音源") } else if s.trial { Some("仅试听") } else { None };
        let anchor = self.anchor.clone().filter(|_| key == "song" && self.now().is_some_and(|n| n.id == s.id));
        let mut out = row((key, i * 8 + 1)).anchor_scroll(anchor).when(on, |d| d.bg(sf(0.4))).when(dead, |d| d.opacity(0.55)).child(play).child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().flex().items_center().gap(px(8.)).child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(s.name.clone())).children(label.map(tag)))
                .child(tiny(s.artist.clone())),
        );
        if !compact && !fit.two() {
            let id = s.album_id;
            let name = div().id((key, i * 8 + 4)).max_w_full().when(id > 0, |d| d.role(Role::Button).aria_label(format!("打开专辑《{}》", s.album)).cursor_pointer().hover(|s| s.underline()).on_click(cx.listener(move |t, _, _, cx| t.open_list(id, Kind::Album, cx)))).child(sub(s.album.clone()).truncate());
            out = out.child(div().w(relative(0.3)).flex_none().flex().child(name));
        }
        let liked = self.likes.contains(&s.id);
        let id = s.id;
        let mut acts = div().flex().flex_none().gap(px(8.));
        if !fit.phone() {
            acts = acts.child(tint(ic((key, i * 8 + 2), if liked { "heart*" } else { "heart" }, if liked { "取消喜欢" } else { "喜欢" }, c(if liked { LOVE } else { INK }))).on_click(cx.listener(move |t, _, _, cx| t.like(id, cx))));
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
    fn tracks(&mut self, key: &'static str, songs: &[Song], n: usize, compact: bool, fit: Fit, cx: &mut Context<Self>) -> Div {
        let mut out = div().flex().flex_col();
        for i in 0..n.min(songs.len()) {
            out = out.child(self.track(key, songs, i, compact, fit, cx));
        }
        out
    }

    fn home(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let mut page = body("home", fit, 28.).child(top().child(div().flex_1().child(h1("发现"))).child(self.me_btn(cx)));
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
                (art, div().flex_1().min_w_0().flex().flex_col().items_start().gap(px(10.)).child(faces).child(div().w_full().text_size(px(22.)).font_weight(FontWeight::BOLD).truncate().child(title)).child(sub(format!("{} 人在听", r.online.max(1)))).child(btn("goroom", "回到房间", Tone::Primary).on_click(cx.listener(|t, _, _, cx| t.to_room(cx)))))
            }
            None => {
                let s = self.daily.first().cloned().unwrap_or_default();
                let art = self.cov(&s.cover, &s.name, size, size / 2., cx);
                (art, div().flex_1().min_w_0().flex().flex_col().items_start().gap(px(10.)).child(div().text_size(px(22.)).font_weight(FontWeight::BOLD).child("今天想和谁一起听？")).child(sub("开一间房，朋友进来就能听到同一句。")).child(btn("goroom", "去开房", Tone::Primary).on_click(cx.listener(|t, _, _, cx| t.to_room(cx)))))
            }
        };
        page = page.child(div().flex().flex_none().items_center().gap(px((fit.w * 0.03).clamp(16., 36.))).child(div().flex_none().rounded_full().shadow(shadow(18., 40., 0.22)).child(hero.0)).child(hero.1));
        // 每日推荐
        let daily = self.daily.clone();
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
            page = page.child(div().flex_none().child(hd("推荐歌单").mb(px(6.))).child(self.grid("rec", &recs, fit, Kind::List, cx)));
        }
        let tops: Vec<_> = self.tops.iter().take(6).cloned().collect();
        if !tops.is_empty() {
            page = page.child(div().flex_none().child(hd("榜单").mb(px(6.))).child(self.grid("top", &tops, fit, Kind::List, cx)));
        }
        page.into_any_element()
    }

    fn search_page(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let mut page = body("search", fit, 24.).track_scroll(&self.search_scroll).child(top().child(self.search_box(fit, cx)).child(div().flex_1()).child(self.me_btn(cx)));
        if self.found.word.is_empty() {
            let mut words = div().flex().flex_wrap().gap_x(px(24.));
            if self.recent.is_empty() {
                words = words.child(sub("搜过的词会出现在这里"));
            }
            for (i, w) in self.recent.clone().into_iter().enumerate() {
                words = words.child(txt(("rw", i), w.clone()).on_click(cx.listener(move |t, _, win, cx| t.search_for(w.clone(), win, cx))));
            }
            page = page.child(
                div().flex_none().child(hd("最近搜过").when(!self.recent.is_empty(), |d| {
                    d.child(txt("clear", "清空").on_click(cx.listener(|t, _, _, cx| {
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
            return page.into_any_element();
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
        page = page.child(tabs);
        let tab = self.found.tab;
        let h = &self.found.hits[tab];
        let (busy, ready, more, got) = (h.busy, h.ready, h.more(), h.got.clone());
        let retry = |label: String| txt("more-hits", label).on_click(cx.listener(|t, _, _, cx| t.more_hits(cx)));
        if !ready {
            return page.child(if busy { sub("正在找…") } else { div().flex().child(retry("没有取到，再试一次".into())) }).into_any_element();
        }
        if got.songs.is_empty() && got.cards.is_empty() {
            return page.child(div().child(div().text_size(px(17.)).font_weight(FontWeight::BOLD).child(format!("没有找到“{}”", self.found.word))).child(sub("检查一下错别字，或换成歌手名试试。"))).into_any_element();
        }
        let next = more.then(|| div().flex().child(retry(if busy { "正在取…".into() } else { format!("继续显示，共 {} {}", got.total, ["首", "位", "张", "个"][tab]) })));
        let hits = match tab {
            0 => self.tracks("hit", &got.songs, got.songs.len(), false, fit, cx),
            1 => self.grid("ar", &got.cards, fit, Kind::Artist, cx),
            2 => self.grid("al", &got.cards, fit, Kind::Album, cx),
            _ => self.grid("pl", &got.cards, fit, Kind::List, cx),
        };
        page.child(div().flex_none().child(hits).children(next.map(|n| n.mt(px(8.))))).into_any_element()
    }

    fn library(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let mut page = body("library", fit, 28.).child(top().child(div().flex_1().child(h1("我的音乐"))).child(self.me_btn(cx)));
        if let Some(love) = self.own.first().cloned() {
            let id = love.id;
            let songs = self.loved.clone();
            let w = if fit.full() { 260. } else if fit.two() { 200. } else { 236. };
            let list = div().flex_1().min_w_0().child(hd("我喜欢的").child(div().flex_1()).child(txt("love-all", format!("查看全部 {}", love.note)).on_click(cx.listener(move |t, _, _, cx| t.open_list(id, Kind::List, cx))))).child(self.tracks("love", &songs, 4, false, fit, cx));
            let mut line = div().flex().flex_none().items_start().gap(px(if fit.full() { 56. } else { 36. }));
            if !fit.phone() {
                let art = self.cov(&love.cover, &love.name, w, 34., cx);
                line = line.child(
                    div().id("love").role(Role::Button).aria_label("打开我喜欢的音乐").relative().flex_none().rounded(px(34.)).shadow(shadow(18., 40., 0.22)).cursor_pointer().child(art).child(div().absolute().inset_0().rounded(px(34.)).bg(linear_gradient(180., linear_color_stop(ca(0x0E2836, 0.), 0.45), linear_color_stop(ca(0x0E2836, 0.82), 1.)))).child(div().absolute().left(px(22.)).bottom(px(18.)).text_color(wt(1.)).child(div().text_size(px(20.)).font_weight(FontWeight::BOLD).child("我喜欢的")).child(div().text_size(px(13.)).child(love.note.clone()))).on_click(cx.listener(move |t, _, _, cx| t.open_list(id, Kind::List, cx))),
                );
            }
            page = page.child(line.child(list));
        }
        let mut tabs = div().flex().items_center().gap(px(24.)).mb(px(10.));
        let names = if fit.phone() { ["我建的", "收藏的", "专辑", "最近播放"] } else { ["我建的歌单", "收藏的歌单", "收藏的专辑", "最近播放"] };
        for (v, label) in names.into_iter().enumerate() {
            tabs = tabs.child(tab(label, label, self.lib_tab == v, if fit.phone() { 16. } else { 18. }).on_click(cx.listener(move |t, _, _, cx| {
                t.lib_tab = v;
                t.shown = 60;
                match v {
                    2 => t.load_albums(cx),
                    3 => t.load_heard(cx),
                    _ => {}
                }
                cx.notify()
            })));
        }
        if self.lib_tab == 0 && !fit.phone() {
            tabs = tabs.child(div().flex_1()).child(self.make_btn(cx))
        }
        let cards: Vec<_> = match self.lib_tab {
            0 => self.own.iter().skip(1).cloned().collect(),
            1 => self.saved.clone(),
            _ => self.albums.clone().unwrap_or_default(),
        };
        let (kind, none) = match self.lib_tab {
            2 if self.busy.contains("albums") => (Kind::Album, "正在取…"),
            2 if self.albums.is_none() => (Kind::Album, "没有取到，点一下标签再试"),
            2 => (Kind::Album, "还没有收藏专辑"),
            _ => (Kind::List, "这里还没有歌单"),
        };
        if self.lib_tab == 3 {
            let (n, rows) = (self.heard.len(), self.heard_rows(fit, cx));
            let more = (self.shown < n).then(|| {
                div().flex().child(txt("heard-more", "继续显示").on_click(cx.listener(|t, _, _, cx| {
                    t.shown += 60;
                    cx.notify()
                })))
            });
            return page.child(div().flex_none().child(tabs).child(rows).children(more)).into_any_element();
        }
        let n = self.shown.min(cards.len());
        let mut sec = div().flex_none().child(tabs).when(self.lib_tab == 0 && fit.phone(), |d| d.child(div().flex().mt(px(-10.)).child(self.make_btn(cx)))).child(if cards.is_empty() { sub(none) } else { self.grid("mine", &cards[..n], fit, kind, cx) });
        if n < cards.len() {
            sec = sec.child(div().flex().child(txt("lib-more", format!("再看 {} 个", (cards.len() - n).min(60))).on_click(cx.listener(|t, _, _, cx| {
                t.shown += 60;
                cx.notify()
            }))));
        }
        page.child(sec).into_any_element()
    }

    fn list_page(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let from = self.back_to();
        let back = div().flex().flex_none().h(px(28.)).items_center().child(div().id("back").role(Role::Button).aria_label(format!("返回{from}")).ml(px(-4.)).flex().items_center().gap(px(3.)).cursor_pointer().text_color(c(LINK)).font_weight(FontWeight::MEDIUM).hover(|s| s.underline()).child(icon("back", 18., c(LINK))).child(div().max_w(px(260.)).truncate().child(from)).on_click(cx.listener(|t, _, _, cx| {
            t.back(cx)
        })));
        let mut page = body("list", fit, 16.).track_scroll(&self.list_scroll).child(back);
        let Some(l) = self.list.clone() else {
            return page.child(sub(if self.list_busy { "正在打开…" } else { "没有打开成功，返回再试一次" })).into_any_element();
        };
        let w = if fit.phone() { 116. } else if fit.full() { 260. } else if fit.two() { 200. } else { 236. };
        let r = if self.open.0 == Kind::Artist { w / 2. } else { (fit.w * 0.03).clamp(22., 34.) };
        let art = div().flex_none().rounded(px(r)).shadow(shadow(18., 40., 0.22)).child(self.cov(&l.card.cover, &l.card.name, w, r, cx));
        let words = div().min_w_0().flex_1().child(div().text_size(px(if fit.phone() { 24. } else { 28. })).line_height(relative(1.35)).font_weight(FontWeight::BOLD).line_clamp(3).child(l.card.name.clone())).when_else(
            l.by > 0,
            |d| {
                let by = l.by;
                d.child(div().flex().child(div().id("by").max_w_full().role(Role::Button).aria_label(format!("打开歌手{}", l.owner)).cursor_pointer().hover(|s| s.underline()).child(sub(l.owner.clone()).truncate()).on_click(cx.listener(move |t, _, _, cx| t.open_list(by, Kind::Artist, cx))))).child(sub(l.card.note.clone()))
            },
            |d| d.child(sub(format!("{}，{}", l.owner, l.card.note))),
        );
        let picking = self.sel.is_some();
        let songs = l.songs.clone();
        let acts = div().flex().flex_col().gap(px(4.)).child(btn("play-all", "播放全部", Tone::Primary).on_click(cx.listener(move |t, _, _, cx| t.want(songs.clone(), 0, cx)))).when(self.room.is_some(), |d| {
            d.child(txt("choose", if picking { "取消挑选" } else { "挑几首推到房间" }).on_click(cx.listener(|t, _, _, cx| {
                t.sel = if t.sel.is_some() { None } else { Some(BTreeSet::new()) };
                t.tidy = None;
                cx.notify()
            })))
        }).when(self.can_tidy() && !l.songs.is_empty(), |d| {
            d.child(txt("tidy", if self.tidy.is_some() { "整理好了" } else { "移除歌曲" }).on_click(cx.listener(|t, _, _, cx| {
                t.tidy = if t.tidy.is_some() { None } else { Some(Default::default()) };
                t.sel = None;
                cx.notify()
            })))
        }).when(self.here().is_some() && self.sel.is_none() && self.tidy.is_none(), |d| d.child(txt("locate", "找到正在放的歌").on_click(cx.listener(|t, _, w, cx| t.locate(w, cx)))));
        let n = self.shown.min(l.songs.len());
        let mut rows = div().flex_1().min_w_0().when(fit.phone(), |d| d.w_full());
        if let Some(sel) = self.sel.clone() {
            for (i, s) in l.songs.iter().take(n).enumerate().filter(|(_, s)| !s.dead) {
                let on = sel.contains(&s.id);
                let id = s.id;
                let art = self.cov(&s.cover, &s.name, 44., 12., cx);
                rows = rows.child(
                    row(("sel", i)).role(Role::CheckBox).aria_label(s.name.clone()).cursor_pointer().child(art).child(pair(s.name.clone(), s.artist.clone())).child(check(on)).on_click(cx.listener(move |t, _, _, cx| t.choose(id, cx))),
                );
            }
        } else if self.tidy.is_some() {
            for (i, s) in l.songs.iter().take(n).enumerate() {
                rows = rows.child(self.tidy_row(i, s, cx))
            }
        } else {
            rows = rows.child(self.tracks("song", &l.songs, n, self.open.0 == Kind::Album, fit, cx));
        }
        if n < l.songs.len() || !l.rest.is_empty() {
            rows = rows.child(div().flex().child(txt("more-songs", format!("继续显示，共 {} 首", l.total)).on_click(cx.listener(|t, _, _, cx| t.more_songs(cx)))));
        }
        let split = div().flex().flex_none().items_start();
        page = page.child(if fit.phone() {
            split.flex_col().gap(px(20.)).child(div().w_full().flex().items_center().gap(px(16.)).child(art).child(words)).child(acts.w_full()).child(rows)
        } else {
            split.gap(px(if fit.full() { 56. } else if fit.two() { 36. } else { 44. })).child(div().w(px(w)).flex_none().flex().flex_col().gap(px(16.)).child(art).child(words.flex_none()).when(!l.about.is_empty(), |d| d.child(div().line_clamp(5).child(l.about.clone()))).child(acts)).child(rows)
        });
        page.into_any_element()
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
                    if let Some((s, i)) = t.ask.take() {
                        t.play_list(s, i, cx)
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
            return body("player", fit, 16.).child(h1("自己听")).child(sub("还没有在放的歌，去发现页挑一首吧。")).into_any_element();
        };
        let w = if fit.phone() { (fit.w * 0.76).min(fit.h * 0.33) } else if fit.two() { (fit.inner - 36.) / 2. } else if fit.full() { 400. } else if fit.w >= 1080. { 330. } else { 300. };
        // 矮窗口或放大后，封面让出标题、按钮和悬浮坞的高度
        let room = fit.h - if fit.phone() { 500. } else if fit.two() { 440. } else { 390. };
        let w = w.min(fit.h * if fit.two() { 0.42 } else { 0.48 }).min(room.max(120.));
        let (side, gap) = if fit.full() { (320., 52.) } else if fit.w >= 1080. { (290., 36.) } else { (270., 28.) };
        let (cur, total) = self.time_left();
        let (id, artist, album, liked, queued) = (s.id, s.artist_id, s.album_id, self.likes.contains(&s.id), self.in_queue(s.id));
        let art = self.cov(&s.cover, &s.name, w, if fit.phone() { 28. } else { 36. }, cx);
        let mode = match self.repeat {
            Repeat::All => "顺序播放",
            Repeat::One => "单曲循环",
            Repeat::Shuffle => "随机播放",
        };
        let (push, one) = (s.clone(), s.clone());
        let left = div()
            .flex_none()
            // 封面收得很小时，这一栏仍留够歌名的宽度
            .when_else(fit.phone(), |d| d.w_full(), |d| d.w(px(w.max(280.))))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().w(px(w)).when(fit.phone(), |d| d.mx_auto()).child(div().rounded(px(36.)).shadow(shadow(26., 60., 0.26)).child(art)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .mt(px(6.))
                    .child(div().flex_1().min_w_0().child(div().text_size(px(22.)).line_height(relative(1.35)).font_weight(FontWeight::BOLD).truncate().child(s.name.clone())).child(
                        div()
                            .flex()
                            .gap(px(2.))
                            .child(div().id("artist").min_w_0().cursor_pointer().hover(|s| s.underline()).child(sub(s.artist.clone()).truncate()).on_click(cx.listener(move |t, _, _, cx| t.open_list(artist, Kind::Artist, cx))))
                            .when(album > 0, |d| d.child(div().id("album").min_w_0().cursor_pointer().hover(|s| s.underline()).child(sub(format!("《{}》", s.album)).truncate()).on_click(cx.listener(move |t, _, _, cx| t.open_list(album, Kind::Album, cx))))),
                    ))
                    .child(tint(ic("p-like", if liked { "heart*" } else { "heart" }, if liked { "取消喜欢" } else { "喜欢" }, c(if liked { LOVE } else { INK }))).on_click(cx.listener(move |t, _, _, cx| t.like(id, cx))))
                    .child(tint(ic("p-add", "add", "加到歌单", c(INK))).on_click(cx.listener(move |t, _, w, cx| t.start_add(one.clone(), w, cx))))
                    .child(tint(ic("p-push", if queued { "ok" } else { "push" }, if queued { "已在队列" } else { "推到房间" }, c(INK))).on_click(cx.listener(move |t, _, _, cx| if queued { t.tell("已经在队列里了", cx) } else { t.push(&push, cx) }))),
            )
            .child(div().child(div().h(px(24.)).flex().items_center().child(div().w_full().child(Slider::new(&self.seek).accessibility_label("播放进度")))).child(div().flex().justify_between().child(tiny(cur)).child(tiny(total))))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .mt(px(-8.))
                    .child(txt("mode", mode).on_click(cx.listener(|t, _, _, cx| {
                        t.repeat = match t.repeat {
                            Repeat::All => Repeat::One,
                            Repeat::One => Repeat::Shuffle,
                            Repeat::Shuffle => Repeat::All,
                        };
                        cx.notify()
                    })))
                    .child(txt("p-full", "全屏歌词").on_click(cx.listener(|t, _, _, cx| t.go(Page::Lyrics, cx))))
                    .child(txt("trans", if self.translate { "隐藏译文" } else { "显示译文" }).on_click(cx.listener(|t, _, _, cx| {
                        t.translate = !t.translate;
                        cx.notify()
                    }))),
            );
        let words = self.words(if fit.phone() { 3 } else { 5 }, fit.phone(), cx);
        let mut tri = div().flex().flex_none().items_start().gap(px(if fit.phone() { 14. } else if fit.two() { 36. } else { gap })).when(fit.phone(), |d| d.flex_col());
        tri = tri.child(left).child(if fit.phone() { div().w_full().child(words) } else { div().flex_1().min_w_0().h(px(w)).flex().flex_col().justify_center().child(words) });
        if !fit.two() {
            // 右栏首行文字与封面顶边齐平
            tri = tri.child(div().flex_none().w(px(side)).h(px(w + 150.)).mt(px(-11.)).child(self.aside(false, cx)));
        }
        let mut page = div().size_full().px(px(fit.pad)).pt(px(if fit.phone() { 16. } else { 28. })).pb(px(if fit.phone() { 144. } else { 120. })).flex().flex_col();
        if !fit.phone() {
            page = page.child(top().child(div().child(h1("自己听")).child(sub(format!("列表里有 {} 首", self.queue.len())))));
        }
        page = page.child(div().flex_1().when(!fit.phone(), |d| d.min_h(px(18.)))).child(tri).child(div().flex_1());
        if fit.two() {
            let mut q = div().flex().flex_none().justify_between();
            for (k, label) in [(Side::Next, "接下来"), (Side::Comments, "评论"), (Side::Similar, "相似")] {
                q = q.child(txt(label, label).on_click(cx.listener(move |t, _, _, cx| {
                    t.side = k;
                    t.drawer = true;
                    cx.notify()
                })));
            }
            page = page.child(q);
        }
        page.into_any_element()
    }

    fn aside(&mut self, drawer: bool, cx: &mut Context<Self>) -> AnyElement {
        let mut bar = div().flex().flex_1().gap(px(24.));
        for (k, label) in [(Side::Next, "接下来"), (Side::Comments, "评论"), (Side::Similar, "相似")] {
            bar = bar.child(tab(label, label, self.side == k, 14.).on_click(cx.listener(move |t, _, _, cx| {
                t.side = k;
                cx.notify()
            })));
        }
        let head = div().flex().flex_none().items_center().h(px(44.)).child(bar).when(self.side == Side::Next && self.queue.len() > 1, |d| d.child(tint(ic("wipe-queue", "wipe", "清空队列，只留正在放的", c(INK))).on_click(cx.listener(|t, _, _, cx| t.wipe_queue(cx))))).when(drawer, |d| d.child(self.close_btn(cx)));
        let mut list = div().id("aside").flex_1().min_h_0().overflow_y_scroll().mx(px(-6.)).px(px(6.)).pt(px(8.));
        match self.side {
            Side::Comments => {
                if self.comments.is_empty() {
                    list = list.child(sub("还没有取到评论"));
                }
                for m in &self.comments {
                    // 点赞接口没有核对过，这里只展示次数
                    list = list.child(div().group("row").mb(px(12.)).child(div().flex().items_center().gap(px(8.)).child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(m.who.clone())).children((m.likes > 0).then(|| tiny(format!("{} 赞", short(m.likes)))))).child(div().child(m.text.clone())));
                }
            }
            k => {
                let next = k == Side::Next;
                let songs: Vec<_> = if next { self.queue.clone() } else { self.similar.clone() };
                let start = if next { self.idx + 1 } else { 0 };
                if next && self.wiped.is_some() && songs.len() == 1 {
                    list = list.child(sub("队列清空了，只留下正在放的这首")).child(div().flex().child(txt("unwipe", "撤销").on_click(cx.listener(|t, _, _, cx| t.unwipe(cx)))));
                } else if songs.len() <= start {
                    list = list.child(sub(if next { "后面没有了，会从头开始" } else { "还没有取到相似歌曲" }));
                }
                for (i, s) in songs.iter().enumerate().skip(start).take(60) {
                    if next {
                        list = list.child(self.queue_row(i, s, drawer, cx));
                        continue;
                    }
                    let art = self.cov(&s.cover, &s.name, 44., 12., cx);
                    let one = s.clone();
                    let r = row(("sim", i)).cursor_pointer().child(art).child(pair(s.name.clone(), s.artist.clone())).child(sub(clock(s.ms))).on_click(cx.listener(move |t, _, _, cx| t.play_list(vec![one.clone()], 0, cx)));
                    list = list.child(self.with_menu(r, s.clone(), Origin::One, cx));
                }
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
            let mut list = div().id("thread").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.dm_scroll).flex().flex_col().gap(px(10.)).child(div().flex_1());
            for (i, m) in self.history.clone().into_iter().enumerate() {
                let item = div().flex().flex_none().flex_col().gap(px(4.)).map(|d| if m.mine { d.items_end() } else { d.items_start() });
                let card = m.shared.as_ref().map(|s| self.shared_card(i, s, cx));
                let room = if m.mine { None } else { self.invite_line(i, &m.text, cx) };
                list = list.child(item.children(card).when(!m.text.is_empty(), |d| d.child(bubble(m.text.clone(), m.mine))).children(room));
            }
            let faces = if self.smiling { Some(self.faces(false, cx).when(!phone, |d| d.max_w(px(380.)))) } else { None };
            let mut head = top();
            if phone {
                head = head.child(tint(ic("dm-back", "back", "返回私信列表", c(INK))).on_click(cx.listener(|t, _, _, cx| {
                    t.peer = None;
                    cx.notify()
                })));
            }
            head = head.child(div().flex_1().min_w_0().child(h2(p.who.clone())));
            if self.room.is_some() {
                let sent = self.busy.contains(&format!("inv{}", p.uid));
                let q = p.clone();
                head = head.child(btn("dm-inv", if sent { "已邀请" } else { "邀请来听" }, Tone::Plain).when(sent, |d| d.opacity(0.5)).on_click(cx.listener(move |t, _, _, cx| t.invite(&q, cx))));
            }
            out = out.child(
                div().flex_1().min_w_0().h_full().flex().flex_col().gap(px(10.)).child(head).child(list).children(faces).child(
                    div().flex().flex_none().items_center().gap(px(8.)).child(self.smile(cx).size(px(46.))).child(field(&self.dm.clone(), "私信内容")).child(ic("dm-send", "push", "发送", wt(1.)).size(px(46.)).bg(solid()).hover(|s| s.bg(solid_over())).on_click(cx.listener(|t, _, w, cx| t.send_dm(w, cx)))),
                ),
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
        let play = div().flex_1().min_w(px(280.)).child(hd("播放")).child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child("音质")).child(q).child(sub("高音质需要账号有相应权限。")).child(div().mt(px(16.)).flex().child(txt("set-tr", if self.translate { "歌词译文：显示" } else { "歌词译文：不显示" }).on_click(cx.listener(|t, _, _, cx| {
            t.translate = !t.translate;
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
        );
        let look = self.look_settings(cx);
        body("settings", fit, 20.)
            .child(top().child(h1("设置")))
            .child(div().flex().flex_none().flex_wrap().gap_x(px(72.)).gap_y(px(28.)).child(acc).child(play).child(look))
            .child(div().flex_none().child(hd("快捷操作")).child(sub("空格：播放或暂停。左右方向键：后退、快进 5 秒。上下方向键：调音量。Ctrl F：搜索。").max_w(px(720.))).child(sub("歌曲上点右键：下一首播放、加到队列、加到歌单等。“接下来”里的歌可以拖动排序。").max_w(px(720.))))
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
            .child(div().relative().size(px(52.)).child(ring(0.74, 5., ca(RIVER, 0.), c(RIVER))).child(div().absolute().left(px(17.)).top(px(17.)).size(px(18.)).rounded_full().bg(c(LAMP))))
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
