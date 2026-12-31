//! 私信：左边分成朋友、歌手和官方两组，右边是聊天。都是翻到头再接着取。
use crate::core::tongue::tr;
use crate::tf;
use super::widgets::px;
use super::{ease::{End, rolls}, look, pages::top, past::{MOST, below, join}, roam::{afloat, down_btn, up_btn}, room_view::bubble, shell::*, widgets::*};
use crate::core::{letter::{Slip, To, linked, moment, pause}, model::{Card, Chat, Kind, Media, Message, Shared}};
use gpui_kit::{prelude::*, *};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Default)]
pub struct Dms {
    /// 正看着歌手和官方那一组
    pub official: bool,
    list: ScrollHandle,
    /// 下一页对话从第几个开始，没有就是到头了
    next: Option<usize>,
    busy: bool,
    bad: bool,
    /// 这个人还有更早的记录
    more: bool,
    old_busy: bool,
    old_bad: bool,
    /// 接上更早的消息时，眼前这条是第几条、露在可见范围上边以下多少
    hold: (usize, f32),
    /// 往前翻着的时候下面来了新消息
    unseen: bool,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
fn same(a: &Message, b: &Message) -> bool {
    a.id == b.id && a.time == b.time
}
/// 第一页刷新后，后面翻出来的接着留着
fn merge(mut fresh: Vec<Chat>, old: Vec<Chat>) -> Vec<Chat> {
    let more: Vec<_> = old.into_iter().filter(|o| !fresh.iter().any(|f| f.uid == o.uid)).collect();
    fresh.extend(more);
    fresh
}

impl Shell {
    pub fn load_chats(&mut self, cx: &mut Context<Self>) {
        let (a, me) = (self.api.clone(), self.api.me);
        self.run(cx, async move { a.chats(0).await }, move |t, r, cx| {
            if t.api.me != me {
                return;
            }
            if let Ok((l, next)) = r {
                let old = std::mem::take(&mut t.chats);
                let had = |uid| old.iter().find(|o| o.uid == uid).map_or(0, |o| o.unread);
                let new: Vec<_> = l.iter().filter(|c| c.official.is_none() && c.unread > had(c.uid)).cloned().collect();
                // 在手机上看过的，通知也收走
                l.iter().filter(|c| c.unread == 0 && had(c.uid) > 0).for_each(|c| t.unpost(c.uid));
                t.chats = merge(l, old);
                if std::mem::replace(&mut t.chats_known, true) {
                    // 程序里的提示一次只放得下一条
                    let most = if t.active { 1 } else { 5 };
                    for c in new.into_iter().take(most) {
                        let long = if t.active { 60 } else { 200 };
                        t.alert(&c.who, &c.avatar, c.last.chars().take(long).collect(), Go::Chat(c.uid), cx)
                    }
                } else {
                    t.dms.next = next
                }
            }
            // 正开着的这个人又来了消息
            if t.active && t.page == Page::Messages && t.peer.as_ref().is_some_and(|p| t.chats.iter().any(|c| c.uid == p.uid && c.unread > 0)) {
                t.load_history(cx)
            }
        })
    }
    pub(super) fn chats_end(&self) -> End {
        End::of(self.dms.busy, self.dms.bad, self.dms.next.is_some())
    }
    pub(super) fn more_chats(&mut self, cx: &mut Context<Self>) {
        let Some(from) = self.dms.next.filter(|_| !self.dms.busy) else { return };
        (self.dms.busy, self.dms.bad) = (true, false);
        let (a, me) = (self.api.clone(), self.api.me);
        self.run(cx, async move { a.chats(from).await }, move |t, r, cx| {
            if t.api.me != me {
                return;
            }
            t.dms.busy = false;
            match r {
                Ok((l, next)) => {
                    let had = t.chats.len();
                    t.chats = merge(std::mem::take(&mut t.chats), l);
                    // 一个新的都没有就当到头了，免得原地打转
                    t.dms.next = next.filter(|_| t.chats.len() > had)
                }
                Err(_) => t.dms.bad = true,
            }
            cx.notify()
        });
        cx.notify()
    }

    pub fn open_chat(&mut self, c: Chat, cx: &mut Context<Self>) {
        // 从别处点进来的只有名字，列表里有的话用列表里的
        let c = self.chats.iter().find(|o| o.uid == c.uid).cloned().unwrap_or(c);
        self.dms.official = c.official.is_some();
        (self.dms.more, self.dms.old_busy, self.dms.old_bad, self.dms.hold, self.dms.unseen) = Default::default();
        self.history.clear();
        self.peer = Some(c);
        self.load_history(cx);
        cx.notify()
    }
    pub(super) fn load_history(&mut self, cx: &mut Context<Self>) {
        let Some(uid) = self.peer.as_ref().map(|p| p.uid) else { return };
        let a = self.api.clone();
        self.load(cx, async move { a.history(uid, 0).await }, move |t, (mut fresh, more), cx| {
            if t.peer.as_ref().is_none_or(|p| p.uid != uid) {
                return;
            }
            let last = |l: &[Message]| l.last().map(|m| (m.id, m.mine));
            let (was, first) = (last(&t.history), t.history.is_empty());
            fresh.reverse();
            let old: Vec<_> = t.history.iter().rev().cloned().collect();
            let (mut all, joined) = join(fresh, &old, same);
            all.reverse();
            t.history = all;
            if !joined {
                (t.dms.more, t.dms.old_busy, t.dms.old_bad, t.dms.hold) = (more, false, false, (0, 0.))
            }
            let now = last(&t.history);
            let new = now != was;
            // 往前翻着的时候，别人来了新消息不拉走；自己发的要看得到
            if first || !joined || t.at_dm_end() || (new && now.is_some_and(|n| n.1)) {
                t.dm_scroll.scroll_to_bottom()
            } else if new {
                t.dms.unseen = true
            }
            t.mark_read(uid, cx)
        })
    }
    fn at_dm_end(&self) -> bool {
        below(&self.dm_scroll) < 90. * look::zoom()
    }
    fn older_dms(&mut self, cx: &mut Context<Self>) {
        let (Some(uid), Some(first)) = (self.peer.as_ref().map(|p| p.uid), self.history.first().map(|m| m.time)) else { return };
        if !self.dms.more || self.dms.old_busy {
            return;
        }
        (self.dms.old_busy, self.dms.old_bad) = (true, false);
        let a = self.api.clone();
        self.run(cx, async move { a.history(uid, first).await }, move |t, r, cx| {
            // 期间换了人，或者重新取过，就不再采用
            if !t.dms.old_busy || t.peer.as_ref().is_none_or(|p| p.uid != uid) || t.history.first().map(|m| m.time) != Some(first) {
                return;
            }
            t.dms.old_busy = false;
            match r {
                Ok((l, more)) => t.dms.more = t.put_dms_before(l) > 0 && more,
                Err(_) => t.dms.old_bad = true,
            }
            cx.notify()
        });
        cx.notify()
    }
    /// 更早的放到前面，眼前这条留在原处
    fn put_dms_before(&mut self, l: Vec<Message>) -> usize {
        let mut l: Vec<_> = l.into_iter().filter(|m| !self.history.iter().any(|o| same(o, m))).collect();
        let n = l.len();
        if n == 0 {
            return 0;
        }
        let s = &self.dm_scroll;
        let (top, off) = (s.bounds().top(), s.offset().y);
        let eye = (0..self.history.len()).find_map(|i| {
            let b = s.bounds_for_item(self.dm_at(i))?;
            (b.bottom() + off > top).then(|| (i, f32::from(b.top() + off - top)))
        });
        let (i, d) = eye.unwrap_or((0, 0.));
        self.dms.hold = (i + n, d);
        self.dm_scroll.scroll_to_top_of_item(1 + i + n);
        l.append(&mut self.history);
        self.history = l;
        n
    }
    /// 第几条消息是滚动区里的第几个：最前面是“更早的”，记号插在眼前那条前面
    fn dm_at(&self, i: usize) -> usize {
        1 + i + (i >= self.dms.hold.0) as usize
    }

    // —— 画面 ——

    pub(super) fn messages(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let phone = fit.phone();
        self.online.seen.clear();
        let w = if phone { fit.inner } else if fit.full() { 300. } else if fit.two() { 230. } else { 270. };
        let mut out = div().size_full().px(px(fit.pad)).pt(px(if phone { 16. } else { 28. })).pb(px(if phone { 144. } else { 120. })).flex().gap(px(if fit.full() { 56. } else { 44. }));
        if !phone || self.peer.is_none() {
            out = out.child(self.chat_list(w, cx))
        }
        if let Some(p) = self.peer.clone() {
            out = out.child(self.thread(&p, phone, cx))
        } else if !phone {
            out = out.child(div().flex_1().h_full().flex().items_center().justify_center().child(sub(tr("选一个人，看看聊了什么"))))
        }
        out.into_any_element()
    }

    fn chat_list(&mut self, w: f32, cx: &mut Context<Self>) -> Div {
        let (now, official) = (now_ms(), self.dms.official);
        let mut tabs = div().flex().flex_none().gap(px(24.));
        for (off, name) in [(false, tr("朋友")), (true, tr("歌手和官方"))] {
            let n: u64 = self.chats.iter().filter(|c| c.official.is_some() == off).map(|c| c.unread).sum();
            let label = if n > 0 { format!("{name} {}", if n > 99 { "99+".into() } else { n.to_string() }) } else { name.into() };
            tabs = tabs.child(tab(name, label, official == off, 14.).on_click(cx.listener(move |t, _, _, cx| {
                if t.dms.official != off {
                    t.dms.official = off;
                    t.dms.list.set_offset(point(gpui_kit::px(0.), gpui_kit::px(0.)))
                }
                cx.notify()
            })));
        }
        let mut list = div().id("chats").size_full().overflow_y_scroll().track_scroll(&self.dms.list).px(px(10.));
        let rows: Vec<_> = self.chats.iter().filter(|c| c.official.is_some() == official).cloned().collect();
        let end = self.chats_end();
        if rows.is_empty() && end == End::Done {
            list = list.child(sub(if !self.chats_known { tr("正在取…") } else if official { tr("没有歌手和官方发来的私信") } else { tr("还没有和朋友的私信") }))
        }
        for (i, m) in rows.into_iter().enumerate() {
            if !official && Self::in_sight(&self.dms.list, i) {
                self.online.seen.push(m.uid)
            }
            let on = self.peer.as_ref().is_some_and(|p| p.uid == m.uid);
            let face = if official { div().flex_none().child(self.face(&m.avatar, &m.who, 40., cx)) } else { self.live_face(m.uid, PAPER, &m.avatar, &m.who, 40., cx) };
            // 时间对着名字那行，未读对着下面那行
            let side = div()
                .flex()
                .flex_none()
                .flex_col()
                .items_end()
                .child(div().h(px(21.)).flex().items_center().text_size(px(12.)).text_color(c(SUB)).child(moment(m.time, now, false)))
                .child(div().h(px(18.)).when(m.unread > 0 && !on, |d| d.child(div().min_w(px(18.)).px(px(5.)).rounded_full().bg(c(LAMP)).text_color(c(LAMP_INK)).text_size(px(12.)).line_height(px(18.)).text_center().child(if m.unread > 99 { "99+".into() } else { m.unread.to_string() }))));
            list = list.child(row(("chat", m.uid)).min_h(px(60.)).px(px(10.)).mx(px(-10.)).rounded(px(18.)).cursor_pointer().when(on, |d| d.bg(sf(0.6))).child(face).child(pair(m.who.clone(), m.last.clone())).child(side).on_click(cx.listener(move |t, _, _, cx| t.open_chat(m.clone(), cx))));
        }
        list = list.children(self.end("chats-more", end, rolls(&self.dms.list), |t, cx| t.more_chats(cx), cx).map(|d| d.when(end == End::Done, super::ease::clear_up)));
        let up = (f32::from(self.dms.list.offset().y) < -480. * look::zoom()).then(|| afloat(up_btn(self.dms.list.clone(), cx)));
        div().w(px(w)).flex_none().h_full().flex().flex_col().gap(px(6.)).child(top().child(h1(tr("私信")))).child(tabs).child(div().relative().flex_1().min_h_0().mx(px(-10.)).child(list).children(up))
    }

    fn slip_card(&mut self, i: usize, s: &Slip, words: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        // 直接发来的邀请链接没有封面
        let art = if s.cover.is_empty() && matches!(s.to, Some(To::Room(_))) {
            div().flex().flex_none().items_center().justify_center().size(px(44.)).rounded(px(12.)).bg(solid()).child(icon("room", 22., wt(1.))).into_any_element()
        } else {
            self.cov(&s.cover, &s.title, 44., 12., cx)
        };
        let hint = match &s.to {
            None => tr("只能在手机上打开"),
            Some(To::Item(None, _)) => tr("点一下播放"),
            Some(To::Item(Some(Kind::Artist), _)) => tr("打开歌手主页"),
            Some(To::Item(..)) => tr("点一下打开"),
            Some(To::Room(_)) => tr("看看这间房"),
            Some(To::Web(_)) => tr("在浏览器里打开"),
        };
        let note = if s.note.is_empty() { hint.to_string() } else { s.note.clone() };
        let (said, url) = (words.to_string(), super::copy::slip_url(s));
        let card = self.with_copy(Self::tile(("slip", i), art, s.title.clone(), note, words), move |_| super::copy::card(&said, url.clone()), cx);
        let Some(to) = s.to.clone() else { return card };
        let s = s.clone();
        card.role(Role::Button).aria_label(tf!("{}，{}", s.title, hint)).cursor_pointer().hover(|d| d.bg(sf(1.))).on_click(cx.listener(move |t, _, w, cx| match &to {
            To::Item(kind, id) => t.open_shared(&Shared { kind: *kind, card: Card { id: *id, name: s.title.clone(), note: s.note.clone(), cover: s.cover.clone() } }, cx),
            To::Room(url) => t.see_invite(url.clone(), w, cx),
            To::Web(url) => cx.open_url(url),
        }))
    }

    fn thread(&mut self, p: &Chat, phone: bool, cx: &mut Context<Self>) -> Div {
        let now = now_ms();
        let end = End::of(self.dms.old_busy, self.dms.old_bad, self.dms.more && self.history.len() < MOST);
        // 消息少的时候靠下放
        let first = div().flex_1().flex().flex_col().justify_end().child(self.older_line("dms-more", end, 0., self.history.len(), self.dms.more, |t, cx| t.older_dms(cx), cx));
        let mut list = div().id("thread").size_full().overflow_y_scroll().track_scroll(&self.dm_scroll).flex().flex_col().gap(px(10.)).child(first);
        let mut before: Option<(u64, u64)> = None;
        for (i, m) in self.history.clone().into_iter().enumerate() {
            let (hold, d) = self.dms.hold;
            if i == hold {
                // 记号：不占地方，接上更早的之后滚到它，眼前那条就还在原处
                list = list.child(div().relative().flex_none().w_full().h(gpui_kit::px(0.)).top(gpui_kit::px(-d)).mb(px(-10.)))
            }
            let seen = Self::in_sight(&self.dm_scroll, self.dm_at(i));
            let stop = pause(before, m.time);
            let time = stop.then(|| div().flex().justify_center().pt(px(6.)).child(tiny(moment(m.time, now, true))));
            before = Some((m.time, if stop { m.time } else { before.map_or(0, |b| b.1) }));
            let card = m.shared.as_ref().map(|s| self.shared_card(i, s, &m.text, cx));
            let link = if m.shared.is_none() && m.slip.is_none() { linked(&m.text) } else { None };
            let slip = m.slip.as_ref().map(|s| (s, &m.text)).or(link.as_ref().map(|(s, t)| (s, t))).map(|(s, t)| self.slip_card(i, s, t, cx));
            // 随卡片写的话已经在卡片里了
            let alone = card.is_none() && slip.is_none();
            // 卡片本身就能点进那间房，不用再放一个
            let there = link.is_some() || m.slip.as_ref().is_some_and(|s| matches!(s.to, Some(To::Room(_))));
            let room = if m.mine || there { None } else { self.invite_line(i, &m.text, cx) };
            let media = match &m.media {
                Some(Media::Pic(s)) => Some(self.chat_pic(("dm-pic", i), s, seen, cx)),
                Some(Media::Voice { url, secs }) => Some(self.voice_bubble(i, m.id, url, *secs, m.mine, seen, cx)),
                None => None,
            };
            let by = (!m.by.is_empty()).then(|| tiny(tf!("来自 {}", m.by)));
            let item = div().flex().flex_col().gap(px(4.)).map(|d| if m.mine { d.items_end() } else { d.items_start() }).children(by).children(card).children(slip).children(media).when(alone && !m.text.is_empty(), |d| d.child({
                let words = m.text.clone();
                self.with_copy(bubble(m.text.clone(), m.mine), move |_| super::copy::said(&words), cx)
            })).children(room);
            list = list.child(div().flex().flex_none().flex_col().gap(px(10.)).children(time).child(item));
        }
        if self.at_dm_end() {
            self.dms.unseen = false
        }
        let latest = (self.dms.unseen || below(&self.dm_scroll) > 240. * look::zoom()).then(|| afloat(down_btn(self.dm_scroll.clone(), self.dms.unseen, cx)));
        let faces = if self.smiling { Some(self.faces(false, cx).when(!phone, |d| d.max_w(px(380.)))) } else { None };
        let mut head = top();
        if phone {
            head = head.child(tint(ic("dm-back", "back", tr("返回私信列表"), c(INK))).on_click(cx.listener(|t, _, _, cx| {
                t.peer = None;
                cx.notify()
            })));
        }
        let face = if p.official.is_some() { div().flex_none().child(self.face(&p.avatar, &p.who, 36., cx)) } else { self.live_face(p.uid, PAPER, &p.avatar, &p.who, 36., cx) };
        let nick = if p.nick.is_empty() { p.who.clone() } else { p.nick.clone() };
        // 认证号写是哪种，朋友写在不在线，有备注名时再写原来的昵称
        let state = p.official.or_else(|| self.is_online(p.uid).map(|on| if on { tr("在线") } else { tr("不在线") })).map(String::from);
        let real = (nick != p.who).then(|| tf!("昵称：{}", nick));
        let note = match (state, real) {
            (Some(a), Some(b)) => Some(tf!("{}，{}", a, b)),
            (a, b) => a.or(b),
        };
        let (uid, avatar) = (p.uid, p.avatar.clone());
        let name = div().min_w_0().flex().flex_col().child(h2(p.who.clone()).when(note.is_some(), |d| d.line_height(px(24.)))).children(note.map(tiny));
        head = head.child(div().flex_1().min_w_0().flex().child(
            div().id("dm-who").role(Role::Button).aria_label(tf!("打开{}的主页", p.who)).min_w_0().flex().items_center().gap(px(12.)).cursor_pointer().hover(|s| s.opacity(0.8)).child(face).child(name).on_click(cx.listener(move |t, _, _, cx| t.open_user(uid, &nick, &avatar, cx))),
        ));
        if self.room.is_some() && p.official.is_none() {
            let sent = self.busy.contains(&format!("inv{}", p.uid));
            let q = p.clone();
            head = head.child(btn("dm-inv", if sent { tr("已邀请") } else { tr("邀请来听") }, Tone::Plain).when(sent, |d| d.opacity(0.5)).on_click(cx.listener(move |t, _, _, cx| t.invite(&q, cx))));
        }
        div().flex_1().min_w_0().h_full().flex().flex_col().gap(px(10.)).child(head).child(self.pic_drop(div().relative().flex_1().min_h_0().child(list).children(latest), false, cx)).children(faces).children(self.draft_bar(false, cx)).child(if let Some(bar) = self.take_bar(cx) { bar } else {
            div().flex().flex_none().items_center().gap(px(8.)).child(div().flex().flex_none().child(self.smile(cx).size(px(46.))).child(self.pic_btn(false, cx).size(px(46.)))).child(self.say_field(&self.dm, tr("私信内容"), false, cx)).child(self.mic_btn(cx)).child(ic("dm-send", "push", tr("发送"), wt(1.)).size(px(46.)).bg(solid()).hover(|s| s.bg(solid_over())).on_click(cx.listener(|t, _, w, cx| t.send_dm(w, cx))))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Chat, merge};

    #[test]
    fn refresh_keeps_what_was_paged_in() {
        let c = |uid, unread| Chat { uid, unread, ..Default::default() };
        let l = merge(vec![c(3, 1), c(1, 0)], vec![c(1, 0), c(2, 0), c(3, 0), c(4, 0)]);
        assert_eq!(l.iter().map(|c| (c.uid, c.unread)).collect::<Vec<_>>(), [(3, 1), (1, 0), (2, 0), (4, 0)]);
    }
}
