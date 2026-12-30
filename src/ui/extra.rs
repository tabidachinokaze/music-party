//! 小功能：清空队列、定位正在放的歌、侧键返回、新建歌单、移除歌曲、最近播放、私信卡片、退出登录。
use crate::core::tongue::tr;
use crate::tf;
use super::{shell::*, widgets::*};
use super::widgets::px;
use crate::core::{
    account,
    api::{Api, Error},
    letter::outside as outside_invite,
    memo::{self, Heard},
    model::{Kind, Shared, Song},
    outside::{self, Owner},
    startup::{self, Auto},
    room::Invite,
};
use gpui_kit::component::input::Textarea;
use gpui_kit::{prelude::*, *};

/// 正在整理歌单：点过一次“移除”、等着确认的那首
#[derive(Default)]
pub struct Tidy {
    pub asked: u64,
}

/// 新建歌单弹窗
#[derive(Default)]
pub struct Making {
    pub private: bool,
    /// 建好后把正要加的歌放进去
    pub then_add: bool,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
/// 按北京时间分成今天、昨天、更早
fn day(at: u64, now: u64) -> &'static str {
    let d = |ms: u64| (ms + 8 * 3_600_000) / 86_400_000;
    match d(now).saturating_sub(d(at)) {
        0 => tr("今天"),
        1 => tr("昨天"),
        _ => tr("更早"),
    }
}

/// 歌单简介的字数上限
const ABOUT: usize = 1000;

impl Shell {
    // —— 队列 ——

    /// 只留下正在放的这首；清掉的先记着，可以撤销
    pub(super) fn wipe_queue(&mut self, cx: &mut Context<Self>) {
        let Some(cur) = self.queue.get(self.idx).cloned().filter(|_| self.queue.len() > 1) else { return };
        self.wiped = Some((std::mem::replace(&mut self.queue, vec![cur]), self.idx));
        (self.idx, self.ups) = (0, 0);
        self.follow.clear();
        self.tail = None;
        cx.notify()
    }
    pub(super) fn unwipe(&mut self, cx: &mut Context<Self>) {
        if let Some((old, i)) = self.wiped.take() {
            (self.queue, self.idx) = (old, i);
            cx.notify()
        }
    }

    // —— 鼠标侧键 ——

    /// 不管点在哪里都要收到，所以挂在窗口上
    pub(super) fn side_keys(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let me = cx.weak_entity();
        canvas(|_, _, _| {}, move |_, _, w, _| {
            let up = me.clone();
            w.on_mouse_event(move |e: &MouseUpEvent, phase, w, cx| {
                if phase.bubble() && e.button == MouseButton::Left {
                    up.update(cx, |t, cx| t.on_release(w, cx)).ok();
                }
            });
            w.on_mouse_event(move |e: &MouseDownEvent, phase, w, cx| {
                if phase.capture() && e.button == MouseButton::Left {
                    me.update(cx, |t, cx| t.on_press(w, cx)).ok();
                }
                if phase.capture() && e.button == MouseButton::Navigate(NavigationDirection::Back) {
                    cx.stop_propagation();
                    me.update(cx, |t, cx| t.side_back(w, cx)).ok();
                }
            })
        })
        .absolute()
        .size_0()
    }
    /// 先收起盖在上面的东西，再退回上一页
    pub fn side_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            return cx.notify();
        }
        match self.dialog {
            // 风险提示要明确选一个
            Some(Dialog::Risk) => return,
            Some(Dialog::NewList) => return self.close_making(cx),
            Some(_) => self.dialog = None,
            None if self.vol_open => self.vol_open = false,
            None if self.ask.is_some() => self.ask = None,
            None if self.notes.to.is_some() => self.notes.to = None,
            None if self.note_of.is_some() => return self.close_notes(cx),
            None if self.drawer => self.drawer = false,
            None if self.recording() => return self.drop_take(cx),
            None if self.tidying() => self.stop_tidying(),
            None if self.smiling => self.smiling = false,
            None if self.on_songs() && self.sel.is_some() => self.sel = None,
            None if self.page == Page::List && self.tidy.is_some() => self.tidy = None,
            None if self.page == Page::Messages && self.peer.is_some() && Fit::new(window).phone() => self.peer = None,
            None if self.page == Page::Login && self.acc.is_none() => return,
            None if self.trail.is_empty() => return,
            None => {
                if self.page == Page::Login {
                    self.login.seq += 1
                }
                return self.back(cx);
            }
        }
        cx.notify()
    }

    // —— 新建歌单 ——

    pub(super) fn start_making(&mut self, name: String, then_add: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.name_in.update(cx, |s, cx| {
            s.set_value(name, window, cx);
            s.focus(window, cx)
        });
        self.making = Making { then_add, private: false };
        self.dialog = Some(Dialog::NewList);
        cx.notify()
    }
    fn close_making(&mut self, cx: &mut Context<Self>) {
        self.dialog = self.making.then_add.then_some(Dialog::Add);
        cx.notify()
    }
    pub(super) fn make_list(&mut self, cx: &mut Context<Self>) {
        let name = self.name_in.read(cx).value().trim().to_string();
        if !(1..=40).contains(&name.chars().count()) {
            return self.tell(tr("歌单名要在 1 到 40 字之间"), cx);
        }
        if !self.busy.insert("make".into()) {
            return;
        }
        let (a, private, known) = (self.api.clone(), self.making.private, self.own.iter().map(|c| c.id).collect::<Vec<_>>());
        self.run(cx, async move { a.create_list(&name, private, &known).await }, |t, r, cx| {
            t.busy.remove("make");
            match r {
                Ok(card) => {
                    // 第一个是“我喜欢的”
                    t.own.insert(t.own.len().min(1), card.clone());
                    let open = t.dialog == Some(Dialog::NewList);
                    if open && t.making.then_add {
                        t.dialog = Some(Dialog::Add);
                        return t.add_to(card, cx);
                    }
                    if open {
                        t.dialog = None
                    }
                    t.tell(tf!("建好了《{}》", card.name), cx)
                }
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }
    pub(super) fn making_body(&mut self, box_: Div, title: Div, cx: &mut Context<Self>) -> Div {
        let (busy, add) = (self.busy.contains("make"), self.making.then_add);
        let label = if busy { tr("正在建…") } else if add { tr("建好并加进去") } else { tr("建歌单") };
        box_.child(title)
            .child(div().flex().child(field(&self.name_in, tr("歌单名")).bg(ca(RIVER, 0.08))))
            .child(
                div().flex().child(
                    div().id("make-private").role(Role::CheckBox).aria_label(tr("只有自己能看到")).flex().items_center().gap(px(10.)).h(px(32.)).cursor_pointer().child(check(self.making.private)).child(tr("只有自己能看到")).on_click(cx.listener(|t, _, _, cx| {
                        t.making.private = !t.making.private;
                        cx.notify()
                    })),
                ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(btn("make-no", tr("取消"), Tone::Soft).flex_1().on_click(cx.listener(|t, _, _, cx| t.close_making(cx))))
                    .child(btn("make-yes", label, Tone::Primary).flex_1().when(busy, |d| d.opacity(0.5)).on_click(cx.listener(|t, _, _, cx| t.make_list(cx)))),
            )
    }

    // —— 改名和删除歌单 ——

    fn opened_name(&self) -> String {
        self.list.as_ref().map(|l| l.card.name.clone()).unwrap_or_default()
    }
    pub(super) fn start_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.opened_name();
        self.name_in.update(cx, |s, cx| {
            s.set_value(name, window, cx);
            s.focus(window, cx)
        });
        let about = self.list.as_ref().map(|l| l.about.clone()).unwrap_or_default();
        self.about_in.update(cx, |s, cx| s.set_value(about, window, cx));
        self.dialog = Some(Dialog::EditList);
        cx.notify()
    }
    /// 歌单名输入框里按回车
    pub(super) fn name_entered(&mut self, cx: &mut Context<Self>) {
        match self.dialog {
            Some(Dialog::NewList) => self.make_list(cx),
            Some(Dialog::EditList) => self.save_list(cx),
            _ => {}
        }
    }
    /// 名字和简介哪个改了就提交哪个；一个成了另一个没成，成了的先生效
    fn save_list(&mut self, cx: &mut Context<Self>) {
        let name = self.name_in.read(cx).value().trim().to_string();
        let about = self.about_in.read(cx).value().trim().replace("\r\n", "\n");
        if !(1..=40).contains(&name.chars().count()) {
            return self.tell(tr("歌单名要在 1 到 40 字之间"), cx);
        }
        if about.chars().count() > ABOUT {
            return self.tell(tf!("简介最多 {} 字，现在有 {} 字", ABOUT, about.chars().count()), cx);
        }
        let old = self.list.as_ref().map(|l| l.about.trim().replace("\r\n", "\n")).unwrap_or_default();
        let (name, about) = (Some(name).filter(|n| *n != self.opened_name()), Some(about).filter(|x| *x != old));
        if name.is_none() && about.is_none() {
            self.dialog = None;
            return cx.notify();
        }
        let id = self.open.1;
        if !self.can_tidy() || !self.busy.insert("edit-list".into()) {
            return;
        }
        let (a, n, d) = (self.api.clone(), name.clone(), about.clone());
        let fut = async move {
            let named = match n {
                Some(n) => a.rename_list(id, &n).await,
                None => Ok(()),
            };
            let told = match (d, &named) {
                (Some(d), Ok(())) => a.describe_list(id, &d).await,
                _ => Ok(()),
            };
            (named, told)
        };
        self.run(cx, fut, move |t, (named, told), cx| {
            t.busy.remove("edit-list");
            let done = named.is_ok();
            if let Some(n) = name.filter(|_| done) {
                t.own.iter_mut().filter(|c| c.id == id).for_each(|c| c.name = n.clone());
                t.each_list(Kind::List, id, |l| l.card.name = n.clone())
            }
            if let Some(d) = about.filter(|_| done && told.is_ok()) {
                t.each_list(Kind::List, id, |l| l.about = d.clone())
            }
            match named.and(told) {
                Ok(()) => {
                    if t.dialog == Some(Dialog::EditList) && t.open == (Kind::List, id) {
                        t.dialog = None
                    }
                    t.tell(tr("歌单改好了"), cx)
                }
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }
    fn drop_list(&mut self, cx: &mut Context<Self>) {
        let (id, name) = (self.open.1, self.opened_name());
        if !self.can_tidy() || !self.busy.insert("drop-list".into()) {
            return;
        }
        let a = self.api.clone();
        self.run(cx, async move { a.drop_list(id).await }, move |t, r, cx| {
            t.busy.remove("drop-list");
            match r {
                Ok(()) => {
                    t.own.retain(|c| c.id != id);
                    if t.page == Page::List && t.open == (Kind::List, id) {
                        t.dialog = None;
                        t.back(cx)
                    }
                    t.tell(tf!("删掉了《{}》", name), cx)
                }
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }
    pub(super) fn editing_body(&mut self, box_: Div, title: Div, cx: &mut Context<Self>) -> Div {
        let busy = self.busy.contains("edit-list");
        let cut = tint(ic("drop-list", "trash", tr("删除这个歌单"), c(LOVE))).on_click(cx.listener(|t, _, _, cx| {
            t.dialog = Some(Dialog::DropList);
            cx.notify()
        }));
        box_.child(div().flex().items_center().child(title).child(cut))
            .child(div().flex().child(field(&self.name_in, tr("歌单名")).bg(ca(RIVER, 0.08))))
            .child(div().rounded(px(23.)).px(px(8.)).py(px(6.)).bg(ca(RIVER, 0.08)).child(Textarea::new(&self.about_in).appearance(false).aria_label(tr("歌单简介"))))
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(btn("edit-no", tr("取消"), Tone::Soft).flex_1().on_click(cx.listener(|t, _, _, cx| {
                        t.dialog = None;
                        cx.notify()
                    })))
                    .child(btn("edit-yes", if busy { tr("正在保存…") } else { tr("保存") }, Tone::Primary).flex_1().when(busy, |d| d.opacity(0.5)).on_click(cx.listener(|t, _, _, cx| t.save_list(cx)))),
            )
    }
    pub(super) fn dropping_body(&mut self, box_: Div, title: Div, cx: &mut Context<Self>) -> Div {
        let busy = self.busy.contains("drop-list");
        let n = self.list.as_ref().map_or(0, |l| l.total);
        let what = if n > 0 { tf!("里面有 {} 首歌，", n) } else { String::new() };
        box_.child(title).child(sub(tf!("《{}》{}删掉后找不回来。歌曲本身不受影响。", self.opened_name(), what))).child(
            div()
                .flex()
                .gap(px(12.))
                .child(btn("drop-no", tr("留着"), Tone::Soft).flex_1().on_click(cx.listener(|t, _, _, cx| {
                    t.dialog = None;
                    cx.notify()
                })))
                .child(btn("drop-yes", if busy { tr("正在删…") } else { tr("删除") }, Tone::Primary).flex_1().when(busy, |d| d.opacity(0.5)).on_click(cx.listener(|t, _, _, cx| t.drop_list(cx)))),
        )
    }

    // —— 从歌单移除 ——

    /// 打开的是自己建的普通歌单，才能移除歌曲
    pub(super) fn can_tidy(&self) -> bool {
        self.open.0 == Kind::List && self.own.iter().skip(1).any(|c| c.id == self.open.1)
    }
    fn cut_song(&mut self, song: u64, cx: &mut Context<Self>) {
        let list = self.open.1;
        if !self.busy.insert("cut".into()) {
            return;
        }
        let a = self.api.clone();
        self.run(cx, async move { a.cut_from_list(list, song).await }, move |t, r, cx| {
            t.busy.remove("cut");
            if let Some(x) = t.tidy.as_mut().filter(|x| x.asked == song) {
                x.asked = 0
            }
            match r {
                Ok(done) => {
                    if let Some(l) = t.list.as_mut().filter(|_| t.open == (Kind::List, list)) {
                        let n = l.songs.len();
                        std::sync::Arc::make_mut(&mut l.songs).retain(|s| s.id != song);
                        if l.songs.len() < n {
                            l.total = l.total.saturating_sub(1);
                            l.card.note = super::browse::bump(&l.card.note, -1)
                        }
                    }
                    if let Some(c) = t.own.iter_mut().find(|c| c.id == list).filter(|_| done) {
                        c.note = super::browse::bump(&c.note, -1)
                    }
                    t.tell(if done { tr("已从歌单移除") } else { tr("歌单里已经没有这首歌了") }, cx)
                }
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }
    pub(super) fn tidy_row(&mut self, i: usize, s: &Song, cx: &mut Context<Self>) -> Stateful<Div> {
        let art = self.cov(&s.cover, &s.name, 44., 12., cx);
        let id = s.id;
        let asked = self.tidy.as_ref().is_some_and(|t| t.asked == id);
        let act = if asked {
            txt(("cut-yes", i), if self.busy.contains("cut") { tr("正在移除…") } else { tr("确认移除") }).text_color(c(LOVE)).on_click(cx.listener(move |t, _, _, cx| t.cut_song(id, cx)))
        } else {
            tint(ic(("cut", i), "x", tf!("移除《{}》", s.name), c(INK))).on_click(cx.listener(move |t, _, _, cx| {
                if !t.busy.contains("cut") {
                    t.tidy = Some(Tidy { asked: id });
                    cx.notify()
                }
            }))
        };
        row(("tidy", i)).child(art).child(pair(s.name.clone(), s.artist.clone())).child(act)
    }

    // —— 最近播放 ——

    /// 放够 10 秒才算听过
    pub(super) fn note_heard(&mut self) {
        if self.api.offline || self.acc.is_none() || !self.playing || !self.ready || self.heard_for == self.seq || self.position() < 10_000 {
            return;
        }
        let Some(song) = self.now().cloned() else { return };
        self.heard_for = self.seq;
        let mine = memo::merge(vec![Heard { song, at: now_ms() }], memo::heard(self.api.me));
        memo::save_heard(self.api.me, &mine);
        if !self.heard.is_empty() {
            self.heard = memo::merge(mine, std::mem::take(&mut self.heard))
        }
    }
    /// 本机记的先显示，再并入网易云的记录
    pub(super) fn load_heard(&mut self, cx: &mut Context<Self>) {
        if !self.api.offline {
            self.heard = memo::merge(memo::heard(self.api.me), std::mem::take(&mut self.heard))
        }
        if !self.busy.insert("heard".into()) {
            return;
        }
        let a = self.api.clone();
        self.run(cx, async move { a.recent().await }, |t, r, cx| {
            t.busy.remove("heard");
            match r {
                Ok(l) => t.heard = memo::merge(std::mem::take(&mut t.heard), l),
                Err(e) => t.fail(e, cx),
            }
        })
    }
    pub(super) fn heard_rows(&mut self, fit: Fit, cx: &mut Context<Self>) -> Div {
        if self.heard.is_empty() {
            return sub(if self.busy.contains("heard") { tr("正在取…") } else { tr("还没有听过的歌") });
        }
        let songs = std::sync::Arc::new(self.heard.iter().map(|h| h.song.clone()).collect::<Vec<_>>());
        let (now, n) = (now_ms(), self.shown.min(songs.len()));
        let days: Vec<_> = self.heard.iter().take(n).map(|h| day(h.at, now)).collect();
        let mut out = div().flex().flex_col();
        for i in 0..n {
            if i == 0 || days[i] != days[i - 1] {
                out = out.child(sub(days[i]).when(i > 0, |d| d.mt(px(16.))).mb(px(4.)))
            }
            out = out.child(self.track("heard", &songs, i, false, fit, cx))
        }
        out
    }

    // —— 私信里的卡片和邀请 ——

    pub(super) fn open_shared(&mut self, s: &Shared, cx: &mut Context<Self>) {
        let id = s.card.id;
        let Some(kind) = s.kind else {
            if !self.busy.insert("shared".into()) {
                return;
            }
            let a = self.api.clone();
            return self.run(cx, async move { a.songs(&[id]).await }, |t, r, cx| {
                t.busy.remove("shared");
                match r {
                    Ok(l) if l.is_empty() => t.tell(tr("没有找到这首歌"), cx),
                    Ok(l) => t.want(l, 0, cx),
                    Err(e) => t.fail(e, cx),
                }
            });
        };
        self.open_list(id, kind, cx)
    }
    pub(super) fn shared_card(&mut self, key: usize, s: &Shared, words: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let r = if s.kind == Some(Kind::Artist) { 22. } else { 12. };
        let art = self.cov(&s.card.cover, &s.card.name, 44., r, cx);
        let what = match s.kind {
            None => tr("歌曲"),
            Some(Kind::List) => tr("歌单"),
            Some(Kind::Artist) => tr("歌手"),
            Some(Kind::Album) => tr("专辑"),
        };
        let note = if s.card.note.is_empty() { what.into() } else { tf!("{}，{}", what, s.card.note) };
        let hint = tf!("{}{}《{}》", if s.kind.is_none() { tr("播放") } else { tr("打开") }, what, s.card.name);
        let s = s.clone();
        let (said, url) = (words.to_string(), super::copy::page_url(s.kind, s.card.id));
        self.with_copy(Self::tile(("shared", key), art, s.card.name.clone(), note, words), move |_| super::copy::card(&said, Some(url.clone())), cx).role(Role::Button).aria_label(hint).cursor_pointer().hover(|d| d.bg(sf(1.))).on_click(cx.listener(move |t, _, _, cx| t.open_shared(&s, cx)))
    }
    /// 消息里的一张小卡：封面、标题、说明，下面接着随卡片写的话。话的左边对着封面
    pub(super) fn tile(id: impl Into<ElementId>, art: AnyElement, title: String, note: String, words: &str) -> Stateful<Div> {
        let head = div().flex().items_center().gap(px(12.)).child(art).child(pair(title, note));
        let words = (!words.is_empty()).then(|| div().w_full().min_w_0().pb(px(2.)).text_color(c(INK)).child(words.to_string()));
        div().id(id).flex().flex_none().flex_col().gap(px(8.)).w(px(300.)).max_w_full().p(px(10.)).rounded(px(18.)).bg(sf(0.84)).child(head).children(words)
    }
    /// 带多人一起听邀请的消息，可以直接去看看
    pub(super) fn invite_line(&self, key: usize, text: &str, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let url = Invite::find(text).ok()?.url();
        Some(txt(("dm-room", key), tr("看看这间房")).h(px(30.)).on_click(cx.listener(move |t, _, w, cx| t.see_invite(url.clone(), w, cx))))
    }
    pub(super) fn see_invite(&mut self, url: String, w: &mut Window, cx: &mut Context<Self>) {
        let here = self.room.as_ref().map(|r| r.id.clone());
        if here.is_some() && Invite::find(&url).ok().map(|i| i.room) == here {
            return self.see_room(cx);
        }
        if self.entry.busy() || self.busy.contains("create") || self.busy.contains("leave") {
            self.go(Page::Room, cx);
            return self.tell(tr("请先完成当前的房间操作"), cx);
        }
        if here.is_some() {
            return self.ask_switch(&url, cx);
        }
        self.go(Page::Room, cx);
        self.lobby = Lobby::Invite;
        self.link.update(cx, |s, cx| s.set_value(url.clone(), w, cx));
        self.read_invite(url, cx)
    }

    // —— 从外面点进来的邀请 ——

    /// 登录好、也知道自己在不在房间里了，才打开；没好就先放着
    pub(super) fn answer(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.acc.is_none() || !self.room_checked || self.dialog == Some(Dialog::Risk) {
            return;
        }
        let Some(url) = outside::take() else { return };
        self.dialog = None;
        match outside_invite(&url) {
            Some(i) => self.see_invite(i.url(), w, cx),
            None => self.tell(tr("这个链接不是多人一起听的邀请，这里打不开"), cx),
        }
    }
    /// 上次开着的：程序换了位置就重新登记；被别的程序拿走的，不抢回来
    pub(super) fn check_links(&mut self) {
        if self.api.offline || quiet() || std::env::var_os("MP_ACCOUNT").is_some() {
            return;
        }
        startup::follow();
        self.auto = startup::state();
        self.links = outside::owner();
        if self.prefs.links && matches!(self.links, Owner::Moved | Owner::Nobody) {
            outside::claim();
            self.links = outside::owner()
        }
    }
    fn flip_links(&mut self, cx: &mut Context<Self>) {
        let on = self.links != Owner::Us;
        if self.api.offline {
            self.links = if on { Owner::Us } else { Owner::Nobody };
            return cx.notify();
        }
        let done = if on { outside::claim() } else { outside::release() };
        self.links = outside::owner();
        let ok = done && (self.links == Owner::Us) == on;
        if ok {
            self.prefs.links = on;
            memo::save_prefs(&self.prefs)
        } else {
            self.tell(if on { tr("没能登记，系统没有允许") } else { tr("没能撤销，请再试一次") }, cx)
        }
        cx.notify()
    }
    fn flip_auto(&mut self, cx: &mut Context<Self>) {
        let on = self.auto != Auto::On;
        if self.api.offline {
            self.auto = if on { Auto::On } else { Auto::Off };
            return cx.notify();
        }
        let done = startup::set(on);
        self.auto = startup::state();
        if !done || (self.auto == Auto::On) != on {
            self.tell(if on { tr("没能打开，系统没有允许") } else { tr("没能关掉，请再试一次") }, cx)
        }
        cx.notify()
    }
    pub(super) fn auto_setting(&mut self, cx: &mut Context<Self>) -> Div {
        let label = tr("开机自动启动");
        let note = match self.auto {
            Auto::Elsewhere => tr("现在启动的是另一个位置的本程序，勾上就换成这个。"),
            Auto::Blocked => tr("在系统的“启动应用”里被关掉了，勾上会重新打开。"),
            _ => tr("登录系统后直接收在托盘，不弹出窗口。"),
        };
        div()
            .child(
                div()
                    .id("set-auto")
                    .role(Role::CheckBox)
                    .aria_label(label)
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(44.))
                    .cursor_pointer()
                    .child(check(self.auto == Auto::On))
                    .child(label)
                    .on_click(cx.listener(|t, _, _, cx| t.flip_auto(cx))),
            )
            .child(sub(note).max_w(px(320.)))
    }
    pub(super) fn links_setting(&mut self, cx: &mut Context<Self>) -> Div {
        let label = tr("用本程序打开一起听邀请");
        let note = if self.links == Owner::Other { tr("现在由别的程序打开。换成本程序后，在这里关掉就会还给它。") } else { tr("在浏览器里打开朋友的邀请链接，点加入就会到这里。会先给你看是谁的房间，不会直接加入。") };
        div()
            .child(
                div()
                    .id("set-links")
                    .role(Role::CheckBox)
                    .aria_label(label)
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(44.))
                    .cursor_pointer()
                    .child(check(self.links == Owner::Us))
                    .child(label)
                    .on_click(cx.listener(|t, _, _, cx| t.flip_links(cx))),
            )
            .child(sub(note).max_w(px(320.)))
    }

    // —— 退出登录 ——

    pub(super) fn logout_body(&mut self, box_: Div, title: Div, cx: &mut Context<Self>) -> Div {
        let busy = self.busy.contains("logout");
        let more = if self.room.is_some() { tr("你会先离开现在的房间。") } else { "" };
        box_.child(title)
            .child(sub(tf!("{}这台电脑上保存的登录、这个账号的播放队列和最近播放都会删掉，下次要重新扫码。歌单和喜欢的歌不受影响。", more)))
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(btn("out-no", tr("取消"), Tone::Soft).flex_1().on_click(cx.listener(|t, _, _, cx| {
                        t.dialog = None;
                        cx.notify()
                    })))
                    .child(btn("out-yes", if busy { tr("正在退出…") } else { tr("退出登录") }, Tone::Primary).flex_1().when(busy, |d| d.opacity(0.5)).on_click(cx.listener(|t, _, _, cx| t.logout(cx)))),
            )
    }
    fn logout(&mut self, cx: &mut Context<Self>) {
        let Some(uid) = self.acc.as_ref().map(|a| a.uid.clone()) else { return };
        if !self.busy.insert("logout".into()) {
            return;
        }
        self.abandon_entry();
        let (a, room) = (self.api.clone(), self.room.as_ref().map(|r| r.id.clone()));
        let ask = async move {
            if let Some(id) = room {
                let _ = a.leave_room(&id).await;
            }
            a.logout().await
        };
        self.run(cx, ask, move |t, r, cx| {
            t.busy.remove("logout");
            if t.api.offline {
                t.accounts.retain(|(_, a)| a.uid != uid)
            } else {
                if account::remove(&uid).is_err() {
                    return t.tell(tr("没能删掉保存的登录，请再试一次"), cx);
                }
                memo::forget(t.api.me);
                t.accounts = account::list()
            }
            // 先放下账号，免得换号时又把队列写回去
            t.acc = None;
            match t.accounts.first().map(|(s, _)| s.clone()) {
                Some(next) => t.switch(&next, cx),
                None => {
                    t.clear_account(cx);
                    (t.api, t.notice, t.notice_on) = (if t.api.offline { Api::demo() } else { Api::new(None) }, None, false);
                    t.page = Page::Login;
                    t.start_login(cx)
                }
            }
            // 登录已经失效也算退出了
            let sure = matches!(r, Ok(()) | Err(Error::Login));
            t.tell(if sure { tr("已退出登录") } else { tr("已删掉这台电脑上的登录，但网易云没有确认退出") }, cx)
        });
        cx.notify()
    }

    /// 我的音乐里的“新建歌单”
    #[cfg(feature = "shot")]
    pub(super) fn fake_heard(&mut self) {
        let now = now_ms();
        self.heard = self.daily.iter().enumerate().map(|(i, s)| Heard { song: s.clone(), at: now - i as u64 / 3 * 86_400_000 }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::day;

    #[test]
    fn days_in_beijing() {
        // 北京时间 2023-11-15 06:13
        let now = 1_700_000_000_000;
        assert_eq!((day(now, now), day(now - 6 * 3_600_000, now), day(now - 7 * 3_600_000, now), day(now - 31 * 3_600_000, now)), ("今天", "今天", "昨天", "更早"));
    }
}
