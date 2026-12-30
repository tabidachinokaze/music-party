//! 主页：自己的和别人的共用一套版面。左边是人，右边是听的东西。
use crate::core::tongue::tr;
use crate::tf;
use super::widgets::px;
use super::{ease::End, pages::{body, room_below}, shell::*, singer::Part, widgets::*};
use crate::core::model::{Card, Chat, Friend, Kind, Playlist, Profile, Shelf, Song};
use gpui_kit::{prelude::*, *};
use std::{
    collections::{BTreeSet, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum View {
    #[default]
    Love,
    Made,
    Saved,
    Albums,
    /// 收藏的歌手
    Stars,
    /// 音乐云盘
    Cloud,
    Rank,
    Heard,
    Follows,
    Fans,
}
impl View {
    fn crowd(self) -> Option<usize> {
        match self {
            View::Follows => Some(0),
            View::Fans => Some(1),
            _ => None,
        }
    }
    /// 收藏分歌单、专辑、歌手三小类，算一个标签
    fn tab(self) -> Self {
        if matches!(self, View::Albums | View::Stars) { View::Saved } else { self }
    }
}

/// 听歌排行：最近一周，或全部
#[derive(Default)]
pub struct Rank {
    songs: Arc<Vec<Song>>,
    plays: Arc<Vec<u64>>,
    ready: bool,
    busy: bool,
}

/// 关注的人或粉丝，一页一页取
#[derive(Default)]
pub struct Crowd {
    list: Vec<Friend>,
    busy: bool,
    ready: bool,
    bad: bool,
    /// 下一页从哪里取；没有就是到底了
    next: Option<u64>,
}

/// 正在看的主页。自己的歌单在 `Shell::own` 里，这里不重复放
#[derive(Default)]
pub struct Who {
    pub uid: u64,
    /// 资料取到之前先显示这两样
    pub name: String,
    avatar: String,
    info: Option<Profile>,
    shelf: Option<Shelf>,
    busy: bool,
    pub view: View,
    crowd: [Crowd; 2],
    rank: [Rank; 2],
    /// 正在看的是全部，不是最近一周
    ever: bool,
    /// 排行旁边的听歌足迹
    steps: bool,
    /// 只看我也喜欢的
    both: bool,
    /// 右边换成别的歌时，完整的“喜欢的音乐”先放在这里
    pub(super) full: Option<Playlist>,
}

/// 自己喜欢的音乐留一份，几分钟内再打开不用重新取
pub type Kept = Option<(Playlist, Instant)>;

/// 从完整的列表里挑出我也喜欢的，顺序不变；没取到详情的仍留着编号
fn shared_of(l: &Playlist, likes: &HashSet<u64>) -> Playlist {
    let songs: Vec<_> = l.songs.iter().filter(|s| likes.contains(&s.id)).cloned().collect();
    let rest: Vec<_> = l.rest.iter().filter(|i| likes.contains(i)).copied().collect();
    Playlist { total: songs.len() + rest.len(), songs: Arc::new(songs), rest, ..l.clone() }
}
/// 标签下面的小分类
pub(super) fn small(all: Vec<(&'static str, String, bool)>, go: impl Fn(usize, &mut Shell, &mut Context<Shell>) + Copy + 'static, cx: &mut Context<Shell>) -> Div {
    div().flex().items_center().gap(px(18.)).children(all.into_iter().enumerate().map(|(i, (id, label, on))| tab(id, label, on, 13.).on_click(cx.listener(move |t, _, _, cx| go(i, t, cx)))).collect::<Vec<_>>())
}

impl Shell {
    /// 这一页带着歌曲列表或主页内容，离开时要留下来
    pub(super) fn holds(p: Page) -> bool {
        matches!(p, Page::List | Page::Library | Page::User)
    }
    /// 正显示着 `list` 里的歌
    pub(super) fn on_songs(&self) -> bool {
        (self.page == Page::List && (self.open.0 != Kind::Artist || self.singer.part == Part::Songs)) || (self.page != Page::List && Self::holds(self.page) && (self.who.view == View::Love || (self.who.view == View::Rank && !self.who.steps)))
    }
    fn love_id(&self) -> Option<u64> {
        if self.page == Page::Library { self.own.first().map(|c| c.id) } else { self.who.shelf.as_ref()?.love.as_ref().map(|c| c.id) }
    }

    pub fn open_user(&mut self, uid: u64, name: &str, avatar: &str, cx: &mut Context<Self>) {
        if uid == 0 || (self.page == Page::User && self.who.uid == uid) {
            return;
        }
        if uid == self.api.me {
            return self.go(Page::Library, cx);
        }
        if self.page == Page::User {
            self.leave_page()
        }
        self.go(Page::User, cx);
        self.who = Who { uid, name: name.into(), avatar: avatar.into(), ..Default::default() };
        self.fresh_songs();
        self.load_who(cx)
    }
    /// 打开自己的主页
    pub(super) fn start_me(&mut self, cx: &mut Context<Self>) {
        let info = self.me_info.clone();
        self.who = Who { uid: self.api.me, info, ..Default::default() };
        self.fresh_songs();
        // 刚启动时已经在取了
        if self.own.is_empty() && self.booted {
            self.load_own(cx)
        }
        self.need_love(cx);
        self.load_info(cx)
    }
    fn fresh_songs(&mut self) {
        (self.open, self.list, self.list_scroll, self.anchor) = (Default::default(), None, ScrollHandle::new(), None);
        (self.finding, self.more_off, self.about_open, self.list_busy) = (false, false, false, false);
    }
    /// 正在看的，和留在返回路上的，凡是这个人的主页都改
    fn each_who(&mut self, uid: u64, mut f: impl FnMut(&mut Who)) {
        std::iter::once(&mut self.who).chain(self.seen.iter_mut().map(|s| &mut s.who)).filter(|w| w.uid == uid).for_each(&mut f)
    }
    fn load_info(&mut self, cx: &mut Context<Self>) {
        let (a, uid) = (self.api.clone(), self.who.uid);
        self.run(cx, async move { a.profile(uid).await }, move |t, r, _| {
            // 资料取不到不影响看歌单，不打扰
            if let Ok(p) = r {
                if uid == t.api.me {
                    t.me_info = Some(p.clone())
                }
                t.each_who(uid, |w| w.info = Some(p.clone()))
            }
        })
    }
    fn load_who(&mut self, cx: &mut Context<Self>) {
        if self.who.busy {
            return;
        }
        self.who.busy = true;
        self.load_info(cx);
        let (a, uid) = (self.api.clone(), self.who.uid);
        self.run(cx, async move { a.shelf(uid).await }, move |t, r, cx| {
            let here = t.page == Page::User && t.who.uid == uid;
            match r {
                Ok(s) => t.each_who(uid, |w| {
                    // 没公开喜欢的音乐，先看有内容的那一栏
                    if s.love.is_none() && w.view == View::Love {
                        w.view = if s.own.is_empty() && !s.saved.is_empty() { View::Saved } else { View::Made }
                    }
                    (w.shelf, w.busy) = (Some(s.clone()), false)
                }),
                Err(e) => {
                    t.each_who(uid, |w| w.busy = false);
                    if here { t.fail(e, cx) }
                }
            }
            if here { t.need_love(cx) }
        })
    }
    /// 启动时没取到自己的歌单，这里补一次
    pub(super) fn load_own(&mut self, cx: &mut Context<Self>) {
        if !self.busy.insert("own".into()) {
            return;
        }
        let a = self.api.clone();
        self.run(cx, async move { a.my_playlists().await }, |t, r, cx| {
            t.busy.remove("own");
            match r {
                Ok(l) => (t.own, t.saved) = l,
                Err(e) => t.fail(e, cx),
            }
            t.need_love(cx)
        })
    }
    /// 看着“喜欢的音乐”而还没有歌时去取
    pub(super) fn need_love(&mut self, cx: &mut Context<Self>) {
        if self.page == Page::List || !Self::holds(self.page) || self.who.view != View::Love || self.list.is_some() || self.list_busy {
            return;
        }
        let Some(id) = self.love_id() else { return };
        self.open = (Kind::List, id);
        if let Some((l, at)) = &self.love {
            if l.card.id == id && at.elapsed() < Duration::from_secs(300) {
                self.list = Some(l.clone());
                return cx.notify();
            }
        }
        self.fetch_list(cx)
    }
    /// 离开自己的主页或取到歌时留一份；只在新取到时重新计时
    pub(super) fn keep_love(&mut self, new: bool) {
        let mine = self.own.first().map(|c| c.id);
        let Some(l) = self.list.as_ref().filter(|l| Some(l.card.id) == mine && self.open == (Kind::List, l.card.id)) else { return };
        let at = self.love.as_ref().filter(|_| !new).map_or_else(Instant::now, |k| k.1);
        self.love = Some((l.clone(), at))
    }
    /// 点了红心之后，各处留着的“喜欢的音乐”跟着变
    pub(super) fn love_changed(&mut self, song: &Song, on: bool) {
        let Some(id) = self.own.first().map(|c| c.id) else { return };
        let shown = self.list.as_mut().filter(|_| self.open == (Kind::List, id));
        let mut back = vec![];
        for s in &mut self.seen {
            if s.is(id) { back.extend(s.list.as_mut()) }
            back.extend(s.who.full.as_mut().filter(|l| l.card.id == id))
        }
        let put_by = self.who.full.as_mut().filter(|l| l.card.id == id);
        for l in shown.into_iter().chain(put_by).chain(back).chain(self.love.as_mut().map(|k| &mut k.0)) {
            let songs = Arc::make_mut(&mut l.songs);
            let n = songs.len() + l.rest.len();
            songs.retain(|s| s.id != song.id);
            l.rest.retain(|i| *i != song.id);
            if on {
                songs.insert(0, song.clone())
            }
            let now = songs.len() + l.rest.len();
            l.total = (l.total + now).saturating_sub(n);
            l.card.note = super::browse::bump(&l.card.note, now as i64 - n as i64)
        }
    }

    fn see(&mut self, v: View, cx: &mut Context<Self>) {
        if self.who.view == v && !matches!(v, View::Albums | View::Stars) {
            return;
        }
        self.full_back();
        self.keep_love(false);
        self.who.view = v;
        (self.sel, self.shown, self.finding, self.anchor) = (None, 60, false, None);
        self.list_scroll = ScrollHandle::new();
        match v {
            View::Love => self.need_love(cx),
            View::Albums => self.load_albums(cx),
            View::Stars => self.load_stars(cx),
            View::Cloud => {
                self.cloud.tidy = false;
                self.load_cloud(true, cx)
            }
            View::Rank => self.show_rank(cx),
            View::Heard => self.load_heard(cx),
            View::Follows | View::Fans => self.need_crowd(cx),
            _ => {}
        }
        cx.notify()
    }

    // —— 都喜欢的、听歌排行。右边的歌始终放在 `list` 里，长列表、定位、挑歌都能照用 ——

    /// 右边换回完整的“喜欢的音乐”
    fn full_back(&mut self) {
        // 排行没有歌单编号
        if self.who.both || self.open.1 == 0 {
            (self.list, self.who.both) = (self.who.full.take(), false);
            (self.open, self.list_busy) = ((Kind::List, self.list.as_ref().map_or(0, |l| l.card.id)), false)
        }
    }
    /// 我也喜欢的有几首
    fn shared(&self) -> usize {
        let Some(l) = (if self.who.both { self.who.full.as_ref() } else { self.list.as_ref() }) else { return 0 };
        l.songs.iter().map(|s| s.id).chain(l.rest.iter().copied()).filter(|i| self.likes.contains(i)).count()
    }
    fn see_both(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.who.both == on {
            return;
        }
        self.full_back();
        if on {
            let Some(l) = self.list.take() else { return };
            self.list = Some(shared_of(&l, &self.likes));
            (self.who.full, self.who.both) = (Some(l), true)
        }
        self.restart(cx)
    }
    pub(super) fn restart(&mut self, cx: &mut Context<Self>) {
        (self.sel, self.finding, self.more_off) = (None, false, false);
        self.list_scroll = ScrollHandle::new();
        cx.notify()
    }
    pub(super) fn see_rank(&mut self, i: usize, cx: &mut Context<Self>) {
        self.who.steps = i == 2;
        self.restart(cx);
        if self.who.steps {
            return self.load_steps(cx);
        }
        self.who.ever = i == 1;
        self.show_rank(cx)
    }
    /// 把排行放到右边；没取过就先取
    pub(super) fn show_rank(&mut self, cx: &mut Context<Self>) {
        if !Self::holds(self.page) || self.who.view != View::Rank {
            return;
        }
        if self.open.1 != 0 {
            self.who.full = self.list.take();
            (self.open, self.list_busy) = (Default::default(), false)
        }
        let i = self.who.ever as usize;
        let k = &mut self.who.rank[i];
        self.list = k.ready.then(|| Playlist { total: k.songs.len(), songs: k.songs.clone(), ..Default::default() });
        if k.ready || k.busy {
            return cx.notify();
        }
        k.busy = true;
        let (a, uid) = (self.api.clone(), self.who.uid);
        self.run(cx, async move { a.rank(uid, i == 0).await }, move |t, r, cx| {
            let r = r.map(|l| l.into_iter().unzip::<_, _, Vec<_>, Vec<_>>()).map(|(s, n)| (Arc::new(s), Arc::new(n)));
            t.each_who(uid, |w| {
                w.rank[i].busy = false;
                if let Ok((s, n)) = &r {
                    w.rank[i] = Rank { songs: s.clone(), plays: n.clone(), ready: true, busy: false }
                }
            });
            match r {
                Ok(_) => t.show_rank(cx),
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }
    /// 正在看排行时，各听了几次
    pub(super) fn plays(&self) -> Option<Arc<Vec<u64>>> {
        (Self::holds(self.page) && self.page != Page::List && self.who.view == View::Rank).then(|| self.who.rank[self.who.ever as usize].plays.clone())
    }
    /// 前面加名次；知道次数的写在最后
    pub(super) fn ranked(&mut self, songs: &Arc<Vec<Song>>, plays: &[u64], rows: std::ops::Range<usize>, fit: Fit, cx: &mut Context<Self>) -> Div {
        let mut out = div().flex().flex_col();
        for i in rows.start..rows.end.min(songs.len()) {
            let n = plays.get(i).copied().unwrap_or(0);
            let line = self.track("song", songs, i, false, fit, cx).when(n > 0, |d| d.child(sub(tf!("{} 次", short(n))).w(px(56.)).flex_none().text_right()));
            out = out.child(div().flex().flex_none().items_center().gap(px(8.)).child(div().w(px(30.)).flex_none().whitespace_nowrap().text_size(px(15.)).font_weight(FontWeight::BOLD).text_color(c(if i < 3 { 0x8A4A12 } else { SUB })).child((i + 1).to_string())).child(line.flex_1().min_w_0()));
        }
        out
    }

    // —— 关注 ——

    pub(super) fn need_crowd(&mut self, cx: &mut Context<Self>) {
        if self.who.view.crowd().is_some_and(|i| !self.who.crowd[i].ready) {
            self.more_crowd(cx)
        }
    }
    fn more_crowd(&mut self, cx: &mut Context<Self>) {
        let Some(i) = self.who.view.crowd() else { return };
        let k = &mut self.who.crowd[i];
        if k.busy || (k.ready && k.next.is_none()) {
            return;
        }
        (k.busy, k.bad) = (true, false);
        let (a, uid, from) = (self.api.clone(), self.who.uid, k.next.unwrap_or(0));
        self.run(cx, async move { a.crowd(uid, i == 1, from).await }, move |t, r, _| {
            t.each_who(uid, |w| {
                let k = &mut w.crowd[i];
                if !k.busy || k.next.unwrap_or(0) != from {
                    return;
                }
                k.busy = false;
                match &r {
                    Ok((l, next)) => {
                        let have: BTreeSet<_> = k.list.iter().map(|f| f.uid).collect();
                        let old = k.list.len();
                        k.list.extend(l.iter().filter(|f| !have.contains(&f.uid)).cloned());
                        // 一个新的都没有就当作到底，免得原地打转
                        (k.ready, k.next) = (true, next.filter(|_| k.list.len() > old))
                    }
                    Err(_) => k.bad = true,
                }
            })
        });
        cx.notify()
    }
    pub(super) fn set_follow(&mut self, uid: u64, on: bool, cx: &mut Context<Self>) {
        if !self.busy.insert("follow-user".into()) {
            return;
        }
        let a = self.api.clone();
        self.run(cx, async move { a.follow(uid, on).await }, move |t, r, cx| {
            t.busy.remove("follow-user");
            if let Err(e) = r {
                return t.fail(e, cx);
            }
            let by = |n: u64| n.saturating_add_signed(if on { 1 } else { -1 });
            let me = t.api.me;
            t.each_who(uid, |w| if let Some(p) = &mut w.info { (p.who.followed, p.fans) = (on, by(p.fans)) });
            if let Some(p) = &mut t.me_info { p.follows = by(p.follows) }
            t.each_who(me, |w| if let Some(p) = &mut w.info { p.follows = by(p.follows) });
            // 各处名单里的这个人也跟着变
            let all = std::iter::once(&mut t.who).chain(t.seen.iter_mut().map(|s| &mut s.who)).flat_map(|w| w.crowd.iter_mut()).flat_map(|k| k.list.iter_mut()).chain(t.found.hits[4].got.people.iter_mut());
            all.filter(|f| f.uid == uid).for_each(|f| f.followed = on);
            t.tell(if on { tr("已关注") } else { tr("已取消关注") }, cx)
        });
        cx.notify()
    }
    pub(super) fn unfollow_body(&mut self, box_: Div, title: impl Fn(&str) -> Div, cx: &mut Context<Self>) -> Div {
        let (uid, name) = self.unfollow.clone().unwrap_or_default();
        box_.child(title(tr("取消关注？"))).child(sub(tf!("不再关注“{}”后，关注天数会清零，再关注也要从头算起。", name))).child(
            div()
                .flex()
                .gap(px(12.))
                .child(btn("unfollow-no", tr("留着"), Tone::Soft).flex_1().on_click(cx.listener(|t, _, _, cx| {
                    t.dialog = None;
                    cx.notify()
                })))
                .child(btn("unfollow-yes", tr("取消关注"), Tone::Primary).flex_1().on_click(cx.listener(move |t, _, _, cx| {
                    (t.dialog, t.unfollow) = (None, None);
                    t.set_follow(uid, false, cx)
                }))),
        )
    }

    /// 一行一个人，点开看主页
    pub(super) fn people(&mut self, key: &'static str, list: &[Friend], cx: &mut Context<Self>) -> Div {
        let mut out = div().flex().flex_col();
        for (i, f) in list.iter().enumerate() {
            let face = self.face(&f.avatar, &f.name, 44., cx);
            // 没有签名时名字居中，不留一行空白
            let words = if f.sign.is_empty() { div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(f.name.clone()) } else { pair(f.name.clone(), f.sign.clone()) };
            let one = f.clone();
            out = out.child(row((key, i)).role(Role::Button).aria_label(tf!("打开{}的主页", f.name)).cursor_pointer().child(face).child(words).child(tiny(f.bond()).flex_none()).on_click(cx.listener(move |t, _, _, cx| t.open_user(one.uid, &one.name, &one.avatar, cx))));
        }
        out
    }

    // —— 版面 ——

    fn who_card(&mut self, fit: Fit, cx: &mut Context<Self>) -> Div {
        let mine = self.page == Page::Library;
        let info = self.who.info.clone();
        let (mut name, mut avatar) = if mine { (self.acc.as_ref().map(|a| a.nickname.clone()).unwrap_or_default(), self.avatar.clone()) } else { (self.who.name.clone(), self.who.avatar.clone()) };
        if let Some(p) = info.as_ref().filter(|_| !mine) {
            (name, avatar) = (p.who.name.clone(), p.who.avatar.clone())
        }
        let phone = fit.phone();
        let size = if phone { 84. } else { 132. };
        let art = div().flex_none().rounded_full().shadow(shadow(14., 34., 0.2)).child(self.face(&avatar, &name, size, cx));
        let mut lines = div().min_w_0().flex_1().child(div().text_size(px(24.)).line_height(relative(1.35)).font_weight(FontWeight::BOLD).line_clamp(2).child(name.clone()));
        if let Some(p) = &info {
            lines = lines.child(sub(tf!("等级 {}，听过 {} 首", p.level, p.heard)));
            if !mine && !p.who.bond().is_empty() {
                lines = lines.child(sub(p.who.bond()))
            }
        }
        let mut nums = div().flex().flex_none().gap(px(24.));
        if let Some(p) = &info {
            for (id, label, n, v) in [("follows", tr("关注"), p.follows, View::Follows), ("fans", tr("粉丝"), p.fans, View::Fans)] {
                let on = self.who.view == v;
                nums = nums.child(
                    div()
                        .id(id)
                        .role(Role::Tab)
                        .aria_label(format!("{label} {n}"))
                        .aria_selected(on)
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .h(px(44.))
                        .cursor_pointer()
                        .child(div().text_size(px(18.)).font_weight(FontWeight::BOLD).child(short(n)))
                        .child(div().text_size(px(13.)).text_color(c(if on { INK } else { SUB })).child(label))
                        .when(on, |d| d.child(div().absolute().left_0().right_0().bottom(px(4.)).h(px(3.)).rounded_full().bg(c(LAMP))))
                        .on_click(cx.listener(move |t, _, _, cx| t.see(v, cx))),
                );
            }
        }
        // 图标固定在圆心，圆底悬停才显示；左右两个一样大
        let mut acts = div().flex().flex_none().gap(px(8.));
        if !mine {
            if let Some(p) = &info {
                let (uid, on, who) = (p.who.uid, p.who.followed, name.clone());
                let wait = self.busy.contains("follow-user");
                acts = acts.child(tint(ic("follow", if on { "followed" } else { "follow" }, if on { tr("取消关注") } else { tr("关注") }, c(if on { LOVE } else { INK }))).when(wait, |d| d.opacity(0.45)).on_click(cx.listener(move |t, _, _, cx| {
                    if on {
                        (t.unfollow, t.dialog) = (Some((uid, who.clone())), Some(Dialog::Unfollow));
                        cx.notify()
                    } else {
                        t.set_follow(uid, true, cx)
                    }
                })))
            }
            let chat = Chat { uid: self.who.uid, who: name.clone(), avatar, ..Default::default() };
            acts = acts.child(tint(ic("who-dm", "talk", tr("发私信"), c(INK))).on_click(cx.listener(move |t, _, _, cx| {
                t.go(Page::Messages, cx);
                t.open_chat(chat.clone(), cx)
            })))
        }
        let sign = info.map(|p| p.who.sign).filter(|s| !s.is_empty()).map(|s| div().flex_none().line_clamp(if phone { 2 } else { 4 }).child(s));
        if phone {
            // 数字和图标一行，省出高度
            return div().flex().flex_none().flex_col().gap(px(10.)).child(div().flex().items_center().gap(px(16.)).child(art).child(lines)).children(sign).child(div().flex().items_center().child(nums).child(div().flex_1()).child(acts));
        }
        div().flex().flex_col().items_start().gap(px(14.)).child(art).child(lines.w_full().flex_none()).children(sign.map(|s| s.w_full())).child(nums).when(!mine, |d| d.child(acts))
    }

    fn who_tabs(&mut self, fit: Fit, cx: &mut Context<Self>) -> Option<Div> {
        let mine = self.page == Page::Library;
        let phone = fit.phone();
        // 中等宽度也放不下全名
        let brief = phone || fit.w < 820.;
        let mut all = vec![];
        let shelf = self.who.shelf.as_ref();
        if mine || shelf?.love.is_some() {
            all.push((View::Love, if brief { tr("喜欢") } else { tr("喜欢的音乐") }))
        }
        if mine || !shelf?.own.is_empty() || (shelf?.love.is_none() && shelf?.saved.is_empty()) {
            all.push((View::Made, if brief { tr("创建") } else { tr("创建的歌单") }))
        }
        if mine || !shelf?.saved.is_empty() {
            all.push((View::Saved, if brief { tr("收藏") } else if mine { tr("我的收藏") } else { tr("收藏的歌单") }))
        }
        if mine {
            all.push((View::Cloud, tr("云盘")))
        }
        if mine || self.who.info.as_ref().is_some_and(|p| p.open_rank) {
            all.push((View::Rank, if brief { tr("排行") } else { tr("听歌排行") }))
        }
        if mine {
            all.push((View::Heard, if brief { tr("最近") } else { tr("最近播放") }))
        }
        let tight = !phone && fit.w < 1080.;
        let mut tabs = div().flex().flex_none().items_center().gap(px(if tight { 14. } else { 22. })).h(px(44.));
        for (v, label) in all {
            tabs = tabs.child(tab(label, label, self.who.view.tab() == v, if phone { 15. } else if tight { 14. } else { 16. }).on_click(cx.listener(move |t, _, _, cx| t.see(v, cx))))
        }
        Some(tabs)
    }

    /// 歌曲上面一行：多少首，播放全部，挑几首
    fn song_bar(&mut self, l: &Playlist, left: Div, fit: Fit, cx: &mut Context<Self>) -> Div {
        // 排行带次数时，最后还多一列
        let more = if self.plays().is_some_and(|n| n.iter().any(|n| *n > 0)) { 68. } else { 0. };
        let (songs, rest) = (l.songs.clone(), l.rest.clone());
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(44.))
            // 右边让出时长那一列，和下面各行的图标对齐
            .pr(px(if fit.phone() { more } else { 52. + more }))
            .child(left)
            .child(div().flex_1())
            .when(self.page == Page::Library && self.who.view == View::Love && !l.songs.is_empty(), |d| d.child(tint(ic("heart-mode", "pulse", tr("心动模式：从喜欢的歌出发，夹着相近的歌一直放"), c(INK))).on_click(cx.listener(|t, _, _, cx| t.start_heart(cx)))))
            .when(!l.songs.is_empty() && self.room.is_none(), |d| d.child(tint(ic("play-all", "play", tr("播放全部"), c(INK))).on_click(cx.listener(move |t, _, _, cx| t.want_all((*songs).clone(), 0, rest.clone(), cx)))))
            .children(self.pick_btn(cx))
    }
    pub(super) fn flip_pick(&mut self, cx: &mut Context<Self>) {
        self.sel = if self.sel.is_some() { None } else { Some(BTreeSet::new()) };
        self.tidy = None;
        cx.notify()
    }
    /// 挑几首推到房间；不在房间里就没有
    pub(super) fn pick_btn(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let on = self.sel.is_some();
        self.room.is_some().then(|| {
            tint(ic("choose", if on { "x" } else { "picks" }, if on { tr("取消挑选") } else { tr("挑几首推到房间") }, c(INK))).on_click(cx.listener(|t, _, _, cx| t.flip_pick(cx)))
        })
    }
    /// 歌手的歌上面一行：排序，右边挑几首，和下面各行的图标对齐
    pub(super) fn sort_bar(&self, left: Div, fit: Fit, cx: &mut Context<Self>) -> Div {
        div().flex().flex_none().items_center().h(px(44.)).pr(px(if fit.phone() { 0. } else { 52. })).child(left).child(div().flex_1()).children(self.pick_btn(cx))
    }

    fn who_body(&mut self, fit: Fit, cx: &mut Context<Self>) -> Div {
        let mine = self.page == Page::Library;
        let out = div().flex_1().min_w_0().when(fit.phone(), |d| d.w_full());
        if let Some(i) = self.who.view.crowd() {
            let k = &self.who.crowd[i];
            let (list, end) = (k.list.clone(), End::of(k.busy, k.bad, k.next.is_some()));
            let none = list.is_empty() && end == End::Done;
            let rows = self.people("friend", &list, cx);
            return out.child(rows).when(none, |d| d.child(sub(if i == 0 { tr("还没有关注的人") } else { tr("还没有粉丝") }))).children(self.end("crowd-more", end, if list.is_empty() { None } else { super::ease::rolls(&self.list_scroll) }, |t, cx| t.more_crowd(cx), cx));
        }
        let retry = |label: &'static str| div().flex().child(txt("who-retry", label).on_click(cx.listener(|t, _, _, cx| if t.page == Page::Library { t.load_own(cx) } else { t.load_who(cx) })));
        // 歌单还没取到
        let (missing, busy) = if mine { (self.own.is_empty(), self.busy.contains("own") || !self.booted) } else { (self.who.shelf.is_none(), self.who.busy) };
        if missing && !matches!(self.who.view, View::Albums | View::Stars | View::Cloud | View::Rank | View::Heard) {
            return if busy { out.child(sub(tr("正在取…"))) } else { out.child(retry(tr("没有取到，再试一次"))) };
        }
        match self.who.view {
            View::Love => {
                let Some(l) = self.list.clone() else {
                    return if self.list_busy { out.child(sub(tr("正在取…"))) } else { out.child(div().flex().child(txt("love-retry", tr("没有取到，再试一次")).on_click(cx.listener(|t, _, _, cx| t.need_love(cx))))) };
                };
                let n = if self.page == Page::User { self.shared() } else { 0 };
                let left = if n == 0 && !self.who.both {
                    sub(tf!("{} 首", l.total))
                } else {
                    let (both, all) = (self.who.both, self.who.full.as_ref().filter(|_| self.who.both).map_or(l.total, |f| f.total));
                    small(vec![("love-all", tf!("全部 {}", all), !both), ("love-both", tf!("你们都喜欢 {}", n), both)], |i, t: &mut Self, cx| t.see_both(i == 1, cx), cx)
                };
                let bar = self.song_bar(&l, left, fit, cx);
                out.child(bar).child(self.song_rows(&l, fit, cx))
            }
            View::Cloud => self.cloud_body(out, fit, cx),
            View::Rank => {
                let (ever, busy) = (self.who.ever, self.who.rank[self.who.ever as usize].busy);
                let l = self.list.clone();
                let steps = mine && self.who.steps;
                let mut kinds = vec![("rank-week", tr("最近一周").into(), !ever && !steps), ("rank-ever", tr("全部").into(), ever && !steps)];
                if mine { kinds.push(("rank-steps", tr("听歌足迹").into(), steps)) }
                let left = small(kinds, |i, t: &mut Self, cx| t.see_rank(i, cx), cx);
                if steps {
                    return self.steps_body(out.child(div().flex().items_center().h(px(44.)).child(left)), cx);
                }
                let bar = self.song_bar(&l.clone().unwrap_or_default(), left, fit, cx);
                let out = out.child(bar);
                match l {
                    None if busy => out.child(sub(tr("正在取…"))),
                    None => out.child(div().flex().child(txt("rank-retry", tr("没有取到，再试一次")).on_click(cx.listener(|t, _, _, cx| t.show_rank(cx))))),
                    Some(l) if l.songs.is_empty() => out.child(sub(if ever { tr("还没有记录") } else { tr("最近一周没有记录") })),
                    Some(l) => out.child(self.song_rows(&l, fit, cx)),
                }
            }
            View::Heard => {
                let (n, rows) = (self.heard.len(), self.heard_rows(fit, cx));
                out.child(rows).children(self.end("heard-more", End::of(false, false, self.shown < n), super::ease::rolls(&self.list_scroll).filter(|_| n > 0), |t, cx| t.show_more(cx), cx))
            }
            v => {
                let shelf = self.who.shelf.clone().unwrap_or_default();
                let cards: Vec<Card> = match v {
                    View::Albums => self.albums.clone().unwrap_or_default(),
                    View::Stars => self.stars.clone().unwrap_or_default(),
                    View::Made if mine => self.own.iter().skip(1).cloned().collect(),
                    View::Made => shelf.own,
                    _ if mine => self.saved.clone(),
                    _ => shelf.saved,
                };
                let (kind, none) = match v {
                    View::Albums if self.busy.contains("albums") => (Kind::Album, tr("正在取…")),
                    View::Albums if self.albums.is_none() => (Kind::Album, tr("没有取到，点一下标签再试")),
                    View::Albums => (Kind::Album, tr("还没有收藏专辑")),
                    View::Stars if self.busy.contains("stars") => (Kind::Artist, tr("正在取…")),
                    View::Stars if self.stars.is_none() => (Kind::Artist, tr("没有取到，点一下标签再试")),
                    View::Stars => (Kind::Artist, tr("还没有收藏歌手")),
                    _ if mine => (Kind::List, tr("这里还没有歌单")),
                    _ => (Kind::List, tr("没有公开的歌单")),
                };
                let out = if mine && v != View::Made {
                    let kinds = [View::Saved, View::Albums, View::Stars];
                    let tabs = kinds.into_iter().zip([("sv-list", tr("歌单")), ("sv-album", tr("专辑")), ("sv-star", tr("歌手"))]).map(|(k, (id, name))| (id, name.to_string(), k == v)).collect();
                    out.child(div().flex().items_center().h(px(44.)).child(small(tabs, move |i, t: &mut Self, cx| t.see(kinds[i], cx), cx)))
                } else if mine {
                    // 和“喜欢的音乐”上面那一行一样：左边数目，右边按钮
                    out.child(div().flex().items_center().h(px(44.)).child(sub(tf!("{} 个", cards.len()))).child(div().flex_1()).child(tint(ic("make", "plus", tr("新建歌单"), c(INK))).on_click(cx.listener(|t, _, w, cx| t.start_making(String::new(), false, w, cx)))))
                } else {
                    out
                };
                if cards.is_empty() {
                    return out.child(sub(none));
                }
                let n = self.shown.min(cards.len());
                let grid = self.grid("mine", &cards[..n], fit, kind, cx);
                out.child(grid).children(self.end("cards-more", End::of(false, false, n < cards.len()), super::ease::rolls(&self.list_scroll), |t, cx| t.show_more(cx), cx))
            }
        }
    }
    pub(super) fn who_page(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let back = (self.page == Page::User).then(|| self.back_link(cx));
        let card = self.who_card(fit, cx);
        let tabs = self.who_tabs(fit, cx);
        if fit.phone() {
            let main = self.who_body(fit, cx);
            return body("who", fit, 12.).pb(px(room_below(fit))).track_scroll(&self.list_scroll).children(back).child(card).children(tabs).child(div().flex().flex_none().items_start().child(main)).into_any_element();
        }
        // 和歌单页同样的左栏宽度与间距，来回切换时位置不跳
        let w = if fit.full() { 260. } else if fit.two() { 200. } else { 236. };
        let space = if fit.full() { 56. } else if fit.two() { 36. } else { 44. };
        let main = self.who_body(fit.beside(fit.inner - w - space), cx);
        let left = div().id("who-info").w(px(w + 56.)).h_full().flex_none().when(fit.h < 590., |d| d.overflow_y_scroll()).ml(px(-28.)).px(px(28.)).pt(px(16.)).pb(px(132.)).child(card);
        // 标签留在上面，只有内容滚动
        let list = div().id("who").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.list_scroll).mx(px(-8.)).px(px(8.)).pt(px(4.)).pb(px(room_below(fit))).flex().items_start().child(main);
        let right = div().flex_1().min_w_0().h_full().ml(px(space - 28.)).pt(px(12.)).flex().flex_col().gap(px(4.)).children(tabs).child(list);
        div().size_full().px(px(fit.pad)).pt(px(28.)).flex().flex_col().children(back).child(div().flex_1().min_h_0().flex().child(left).child(right)).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Playlist, Song, shared_of};

    #[test]
    fn songs_we_both_like() {
        let l = Playlist { songs: vec![1, 2, 3].into_iter().map(|id| Song { id, ..Default::default() }).collect::<Vec<_>>().into(), rest: vec![4, 5, 6], total: 6, ..Default::default() };
        let s = shared_of(&l, &[9, 6, 3, 1].into_iter().collect());
        assert_eq!((s.songs.iter().map(|s| s.id).collect::<Vec<_>>(), s.rest, s.total), (vec![1, 3], vec![6], 3));
        assert_eq!(shared_of(&l, &Default::default()).total, 0);
    }
}
