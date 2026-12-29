//! 小功能：清空队列、定位正在放的歌、侧键返回、新建歌单、移除歌曲、最近播放、私信卡片、退出登录。
use super::{shell::*, widgets::*};
use super::widgets::px;
use crate::core::{
    account,
    api::{Api, Error},
    memo::{self, Heard},
    model::{Kind, Shared, Song},
    room::Invite,
};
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
        0 => "今天",
        1 => "昨天",
        _ => "更早",
    }
}

impl Shell {
    // —— 队列 ——

    /// 只留下正在放的这首；清掉的先记着，可以撤销
    pub(super) fn wipe_queue(&mut self, cx: &mut Context<Self>) {
        let Some(cur) = self.queue.get(self.idx).cloned().filter(|_| self.queue.len() > 1) else { return };
        self.wiped = Some((std::mem::replace(&mut self.queue, vec![cur]), self.idx));
        (self.idx, self.ups) = (0, 0);
        cx.notify()
    }
    pub(super) fn unwipe(&mut self, cx: &mut Context<Self>) {
        if let Some((old, i)) = self.wiped.take() {
            (self.queue, self.idx) = (old, i);
            cx.notify()
        }
    }

    /// 打开的列表里，正在放的是第几首
    pub(super) fn here(&self) -> Option<usize> {
        let id = self.now()?.id;
        self.list.as_ref()?.songs.iter().position(|s| s.id == id)
    }
    /// 滚到正在放的那首，停在窗口偏上的位置
    pub(super) fn locate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.here() else { return };
        self.shown = self.shown.max(i + 20);
        let (scroll, anchor) = (self.list_scroll.clone(), ScrollAnchor::for_handle(self.list_scroll.clone()));
        self.anchor = Some(anchor.clone());
        cx.notify();
        let me = cx.weak_entity();
        // 先画一遍，知道那一行在哪里，再滚过去
        window.on_next_frame(move |w, cx| {
            anchor.scroll_to(w, cx);
            w.on_next_frame(move |_, cx| {
                let at = scroll.offset();
                let y = (at.y + scroll.bounds().size.height * 0.3).min(gpui_kit::px(0.));
                scroll.set_offset(point(at.x, y));
                me.update(cx, |_, cx| cx.notify()).ok();
            })
        })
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
            None if self.ask.is_some() => self.ask = None,
            None if self.drawer => self.drawer = false,
            None if self.smiling => self.smiling = false,
            None if self.page == Page::List && self.sel.is_some() => self.sel = None,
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
            return self.tell("歌单名要在 1 到 40 字之间", cx);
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
                    t.tell(format!("建好了《{}》", card.name), cx)
                }
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }
    pub(super) fn making_body(&mut self, box_: Div, title: Div, cx: &mut Context<Self>) -> Div {
        let (busy, add) = (self.busy.contains("make"), self.making.then_add);
        let label = if busy { "正在建…" } else if add { "建好并加进去" } else { "建歌单" };
        box_.child(title)
            .child(div().flex().child(field(&self.name_in, "歌单名").bg(ca(RIVER, 0.08))))
            .child(
                div().flex().child(
                    div().id("make-private").role(Role::CheckBox).aria_label("只有自己能看到").flex().items_center().gap(px(10.)).h(px(32.)).cursor_pointer().child(check(self.making.private)).child("只有自己能看到").on_click(cx.listener(|t, _, _, cx| {
                        t.making.private = !t.making.private;
                        cx.notify()
                    })),
                ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(btn("make-no", "取消", Tone::Soft).flex_1().on_click(cx.listener(|t, _, _, cx| t.close_making(cx))))
                    .child(btn("make-yes", label, Tone::Primary).flex_1().when(busy, |d| d.opacity(0.5)).on_click(cx.listener(|t, _, _, cx| t.make_list(cx)))),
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
                        l.songs.retain(|s| s.id != song);
                        if l.songs.len() < n {
                            l.total = l.total.saturating_sub(1);
                            l.card.note = super::browse::bump(&l.card.note, -1)
                        }
                    }
                    if let Some(c) = t.own.iter_mut().find(|c| c.id == list).filter(|_| done) {
                        c.note = super::browse::bump(&c.note, -1)
                    }
                    t.tell(if done { "已从歌单移除" } else { "歌单里已经没有这首歌了" }, cx)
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
            txt(("cut-yes", i), if self.busy.contains("cut") { "正在移除…" } else { "确认移除" }).text_color(c(LOVE)).on_click(cx.listener(move |t, _, _, cx| t.cut_song(id, cx)))
        } else {
            tint(ic(("cut", i), "x", format!("移除《{}》", s.name), c(INK))).on_click(cx.listener(move |t, _, _, cx| {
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
            return sub(if self.busy.contains("heard") { "正在取…" } else { "还没有听过的歌" });
        }
        let songs: Vec<_> = self.heard.iter().map(|h| h.song.clone()).collect();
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

    fn open_shared(&mut self, s: &Shared, cx: &mut Context<Self>) {
        let id = s.card.id;
        let Some(kind) = s.kind else {
            if !self.busy.insert("shared".into()) {
                return;
            }
            let a = self.api.clone();
            return self.run(cx, async move { a.songs(&[id]).await }, |t, r, cx| {
                t.busy.remove("shared");
                match r {
                    Ok(l) if l.is_empty() => t.tell("没有找到这首歌", cx),
                    Ok(l) => t.want(l, 0, cx),
                    Err(e) => t.fail(e, cx),
                }
            });
        };
        self.open_list(id, kind, cx)
    }
    pub(super) fn shared_card(&mut self, key: usize, s: &Shared, cx: &mut Context<Self>) -> Stateful<Div> {
        let r = if s.kind == Some(Kind::Artist) { 22. } else { 12. };
        let art = self.cov(&s.card.cover, &s.card.name, 44., r, cx);
        let what = match s.kind {
            None => "歌曲",
            Some(Kind::List) => "歌单",
            Some(Kind::Artist) => "歌手",
            Some(Kind::Album) => "专辑",
        };
        let note = if s.card.note.is_empty() { what.into() } else { format!("{what}，{}", s.card.note) };
        let hint = format!("{}{what}《{}》", if s.kind.is_none() { "播放" } else { "打开" }, s.card.name);
        let s = s.clone();
        div()
            .id(("shared", key))
            .role(Role::Button)
            .aria_label(hint)
            .flex()
            .items_center()
            .gap(px(12.))
            .w(px(260.))
            .max_w_full()
            .p(px(8.))
            .rounded(px(18.))
            .bg(sf(0.84))
            .cursor_pointer()
            .hover(|d| d.bg(sf(1.)))
            .child(art)
            .child(pair(s.card.name.clone(), note))
            .on_click(cx.listener(move |t, _, _, cx| t.open_shared(&s, cx)))
    }
    /// 带多人一起听邀请的消息，可以直接去看看
    pub(super) fn invite_line(&self, key: usize, text: &str, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let url = Invite::find(text).ok()?.url();
        Some(txt(("dm-room", key), "看看这间房").h(px(30.)).on_click(cx.listener(move |t, _, w, cx| {
            if t.room.is_some() {
                return t.tell("你已经在一间房里了，先离开才能去别的房间", cx);
            }
            t.go(Page::Room, cx);
            t.joining = true;
            t.link.update(cx, |s, cx| s.set_value(url.clone(), w, cx));
            t.read_invite(url.clone(), cx)
        })))
    }

    // —— 退出登录 ——

    pub(super) fn logout_body(&mut self, box_: Div, title: Div, cx: &mut Context<Self>) -> Div {
        let busy = self.busy.contains("logout");
        let more = if self.room.is_some() { "你会先离开现在的房间。" } else { "" };
        box_.child(title)
            .child(sub(format!("{more}这台电脑上保存的登录、这个账号的播放队列和最近播放都会删掉，下次要重新扫码。歌单和喜欢的歌不受影响。")))
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(btn("out-no", "取消", Tone::Soft).flex_1().on_click(cx.listener(|t, _, _, cx| {
                        t.dialog = None;
                        cx.notify()
                    })))
                    .child(btn("out-yes", if busy { "正在退出…" } else { "退出登录" }, Tone::Primary).flex_1().when(busy, |d| d.opacity(0.5)).on_click(cx.listener(|t, _, _, cx| t.logout(cx)))),
            )
    }
    fn logout(&mut self, cx: &mut Context<Self>) {
        let Some(uid) = self.acc.as_ref().map(|a| a.uid.clone()) else { return };
        if !self.busy.insert("logout".into()) {
            return;
        }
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
                    return t.tell("没能删掉保存的登录，请再试一次", cx);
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
            t.tell(if sure { "已退出登录" } else { "已删掉这台电脑上的登录，但网易云没有确认退出" }, cx)
        });
        cx.notify()
    }

    /// 我的音乐里的“新建歌单”
    pub(super) fn make_btn(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        txt("lib-make", "新建歌单").on_click(cx.listener(|t, _, w, cx| t.start_making(String::new(), false, w, cx)))
    }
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
