//! 聊天输入：表情面板、@ 候选，房间聊天与私信共用；以及某个人推过的歌。
use crate::core::tongue::tr;
use crate::tf;
use super::{ease::End, room_view::bubble, shell::*, widgets::*};
use super::widgets::px;
use crate::core::{
    api::Op,
    room::{Member, Pick, Sticker, Talk, asking, mentions},
};
use gpui_kit::component::input::{Escape, InputState, MoveDown, MoveUp};
use gpui_kit::{prelude::*, *};
use std::ops::Range;

const FACES: &str = "😀 😄 😁 😂 🥹 😊 😍 🥰 😘 😎 🥳 🤩 🤔 🫡 🥲 😭 😮 😴 🙃 🤗 👍 👏 🙌 🤝 🫶 ❤️ 💙 💖 💔 🔥 ✨ 🎵 🎶 🎧 🎤 🎸 🎹 🥁 🌙 ☀️ 🌈 🌸 🍀 ☕ 🍻 🎉 💯 ✅";

/// 网易云的图片表情，第一次打开时才取
#[derive(Default)]
pub struct Stickers {
    pub list: Vec<Sticker>,
    /// 还没取的分组与页
    todo: Vec<(String, String)>,
    pub busy: bool,
    asked: bool,
    bad: bool,
    /// 取的是房间的还是私信的
    room: bool,
    seq: u64,
    /// 自己的分组，里面的可以删
    own: Vec<String>,
}
impl Stickers {
    pub(super) fn mine(&self, s: &Sticker) -> bool {
        s.id != "0" && self.own.contains(&s.group)
    }
    /// 自己已经收了这一个。各人的自定义分组编号都一样，只能按表情编号认
    pub(super) fn has(&self, s: &Sticker) -> bool {
        self.list.iter().any(|x| x.id == s.id && self.mine(x))
    }
}

/// 正在看谁推的歌
pub struct Person {
    pub uid: u64,
    pub picks: Vec<(Pick, bool)>,
    pub more: Option<String>,
    pub busy: bool,
    pub bad: bool,
    /// 读取时这个人的推歌数，变了就重读
    pub pushed: u64,
}

impl Shell {
    // —— 表情 ——

    fn insert(input: &Entity<InputState>, at: Option<Range<usize>>, text: String, window: &mut Window, cx: &mut Context<Self>) {
        input.update(cx, |s, cx| {
            if let Some(r) = at {
                s.set_selected_range(r, cx)
            }
            s.replace(text, window, cx);
            s.focus(window, cx)
        })
    }

    /// 打开图片表情时取；房间和私信的分组不通用，换了地方重取
    pub(super) fn need_stickers(&mut self, room: bool, cx: &mut Context<Self>) {
        if self.stickers.asked && self.stickers.room == room {
            return;
        }
        self.stickers = Stickers { room, seq: self.stickers.seq + 1, ..Default::default() };
        self.stop_tidying();
        self.more_stickers(cx)
    }
    /// 增删之后从头取一遍
    pub(super) fn renew_stickers(&mut self, cx: &mut Context<Self>) {
        if self.stickers.asked {
            self.stickers.asked = false;
            let room = self.stickers.room;
            self.need_stickers(room, cx)
        }
    }
    fn more_stickers(&mut self, cx: &mut Context<Self>) {
        if self.stickers.busy {
            return;
        }
        let (a, seq, room) = (self.api.clone(), self.stickers.seq, self.stickers.room);
        if !self.stickers.asked {
            (self.stickers.asked, self.stickers.busy) = (true, true);
            return self.run(cx, async move { a.sticker_groups(room).await }, move |t, r, cx| {
                if t.stickers.seq != seq {
                    return;
                }
                t.stickers.busy = false;
                match r {
                    Ok(g) => {
                        t.stickers.own = g.iter().filter(|g| g.1).map(|g| g.0.clone()).collect();
                        t.stickers.todo = g.into_iter().rev().map(|g| (g.0, String::new())).collect();
                        t.more_stickers(cx)
                    }
                    Err(e) => {
                        t.stickers.asked = false;
                        t.fail(e, cx)
                    }
                }
            });
        }
        let Some((group, cursor)) = self.stickers.todo.pop() else { return };
        (self.stickers.busy, self.stickers.bad) = (true, false);
        self.run(cx, async move { (a.stickers(&group, &cursor).await, group, cursor) }, move |t, (r, group, cursor), cx| {
            if t.stickers.seq != seq {
                return;
            }
            t.stickers.busy = false;
            match r {
                Ok((l, more)) => {
                    let had = t.stickers.list.len();
                    // 有的条目不带分组，用所在的组补上
                    t.stickers.list.extend(l.into_iter().map(|s| if s.group == "0" { Sticker { group: group.clone(), ..s } } else { s }));
                    t.stickers.todo.extend(more.map(|c| (group, c)));
                    // 空分组接着取下一组；至少凑满一屏
                    if t.stickers.list.len() == had || t.stickers.list.len() < 20 {
                        t.more_stickers(cx)
                    }
                }
                Err(e) => {
                    t.stickers.bad = true;
                    t.stickers.todo.push((group, cursor));
                    t.fail(e, cx)
                }
            }
        })
    }

    /// 表情按钮，放在输入框左边
    pub fn smile(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.smiling;
        tint(ic("smile", "smile", if on { tr("收起表情") } else { tr("表情") }, c(if on { RIVER } else { INK }))).when(on, |d| d.bg(ca(RIVER, 0.16))).on_click(cx.listener(|t, _, _, cx| {
            t.smiling = !t.smiling;
            t.stop_tidying();
            if t.smiling && t.sticky {
                let room = t.page == Page::Room;
                t.need_stickers(room, cx)
            }
            // 面板占了位置，仍要看得到最新一条
            if t.at_chat_end() {
                t.chat_scroll.scroll_to_bottom()
            }
            t.dm_scroll.scroll_to_bottom();
            cx.notify()
        }))
    }

    /// 表情面板，占用输入框上方的位置。房间和私信都能发图片表情。
    pub fn faces(&mut self, room: bool, cx: &mut Context<Self>) -> Div {
        let mine = self.sticky;
        let tidy = self.tidying();
        let mut body = div().id("faces").flex_1().min_h_0().overflow_y_scroll().when(mine, |d| d.track_scroll(&self.media.grid));
        if mine {
            let mut g = div().grid().grid_cols(4).gap(px(6.)).when(!tidy, |g| g.child(self.add_sticker_tile(cx)));
            for (i, s) in self.stickers.list.clone().into_iter().enumerate() {
                let live = self.row_in_sight((i + !tidy as usize) / 4);
                let art = self.sticker_img(&s, 60., live, cx);
                let (on, own) = (self.picked(&s), self.stickers.mine(&s));
                g = g.child(div().id(("sticker", i)).role(Role::Button).aria_label(if tidy { tf!("选中{}", s.name) } else { tf!("发送{}", s.name) }).relative().h(px(68.)).flex().items_center().justify_center().rounded(px(12.)).cursor_pointer().hover(|s| s.bg(ca(RIVER, 0.11))).when(tidy && !own, |d| d.opacity(0.35)).child(div().relative().size(px(60.)).flex().items_center().justify_center().child(art).when(tidy && own, |d| d.child(div().absolute().top(px(4.)).right(px(4.)).child(check(on))))).on_click(cx.listener(move |t, _, _, cx| if t.tidying() { t.pick_sticker(&s, cx) } else { t.send_sticker(s.clone(), room, cx) })));
            }
            body = body.child(g);
            let end = End::of(self.stickers.busy, self.stickers.bad, !self.stickers.todo.is_empty());
            body = body.children(self.end("sticker-more", end, super::ease::rolls(&self.media.grid), |t, cx| t.more_stickers(cx), cx));
        } else {
            let mut g = div().grid().grid_cols(8);
            for (i, f) in FACES.split(' ').enumerate() {
                g = g.child(div().id(("face", i)).role(Role::Button).aria_label(f).h(px(36.)).flex().items_center().justify_center().rounded(px(10.)).text_size(px(21.)).cursor_pointer().hover(|s| s.bg(ca(RIVER, 0.11))).child(f).on_click(cx.listener(move |t, _, w, cx| {
                    let input = if room { t.say.clone() } else { t.dm.clone() };
                    Self::insert(&input, None, f.into(), w, cx)
                })));
            }
            body = body.child(g);
        }
        let mut out = div().flex().flex_none().flex_col().w_full().h(px(200.)).px(px(12.)).pb(px(8.)).rounded(px(18.)).bg(sf(0.6));
        {
            let mut bar = div().flex().flex_none().items_center().gap(px(24.)).px(px(6.));
            for (label, k) in [(tr("表情"), false), (tr("图片表情"), true)] {
                bar = bar.child(tab(label, label, mine == k, 13.).on_click(cx.listener(move |t, _, _, cx| {
                    t.sticky = k;
                    t.stop_tidying();
                    if k {
                        t.need_stickers(room, cx)
                    }
                    cx.notify()
                })));
            }
            out = out.child(bar.when(mine, |b| b.child(self.tidy_bar(cx))));
        }
        out.child(body)
    }

    /// 图片表情，按原比例放进边长 `side` 的框里
    pub(super) fn sticker_img(&mut self, s: &Sticker, side: f32, live: bool, cx: &mut Context<Self>) -> AnyElement {
        self.photo(s, (side, side), true, live, cx)
    }

    fn send_sticker(&mut self, s: Sticker, room: bool, cx: &mut Context<Self>) {
        let place = self.room.as_ref().filter(|_| room).map(|r| (r.id.clone(), r.chat_id.clone()));
        let peer = self.peer.as_ref().filter(|_| !room).map(|p| p.uid);
        if place.is_none() && peer.is_none() {
            return;
        }
        // 连点只发一次
        if !self.busy.insert("sticker".into()) {
            return;
        }
        self.smiling = false;
        let a = self.api.clone();
        self.run(cx, async move {
            match (place, peer) {
                (Some((id, chat)), _) => a.say(&id, &chat, &format!("[{}]", s.name), Some(&s)).await,
                (None, Some(uid)) => a.send_sticker(uid, &s).await,
                _ => Ok(()),
            }
        }, move |t, r, cx| {
            t.busy.remove("sticker");
            if let Err(e) = r {
                t.fail(e, cx)
            }
            if room { t.refresh_room(cx) } else { t.load_history(cx) }
        });
        cx.notify()
    }

    // —— @ ——

    /// 正在输入的 @ 与可选的人
    fn asked(&self, cx: &App) -> Option<(Range<usize>, Vec<Member>)> {
        if self.at_off {
            return None;
        }
        let s = self.say.read(cx);
        let (text, cur) = (s.value(), s.cursor());
        let (at, word) = asking(&text, cur)?;
        let word = word.to_lowercase();
        let who: Vec<_> = self.room.as_ref()?.members.iter().filter(|m| !m.left && m.uid != self.api.me && m.name.to_lowercase().contains(&word)).take(4).cloned().collect();
        (!who.is_empty()).then_some((at..cur, who))
    }
    /// 选中候选；没有候选时返回 false
    pub fn take_at(&mut self, i: Option<usize>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((range, who)) = self.asked(cx) else { return false };
        let m = &who[i.unwrap_or(self.at_pick).min(who.len() - 1)];
        Self::insert(&self.say.clone(), Some(range), format!("@{} ", m.name.trim()), window, cx);
        true
    }
    pub fn at_changed(&mut self, cx: &mut Context<Self>) {
        (self.at_pick, self.at_off) = (0, false);
        if self.asked(cx).is_some() {
            self.chat_scroll.scroll_to_bottom()
        }
        cx.notify()
    }
    fn at_list(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let (_, who) = self.asked(cx)?;
        let mut out = div().flex().flex_none().flex_col().p(px(6.)).rounded(px(18.)).bg(sf(0.6));
        let on = self.at_pick.min(who.len() - 1);
        for (i, m) in who.into_iter().enumerate() {
            let face = self.face(&m.avatar, &m.name, 28., cx);
            out = out.child(div().id(("at", i)).role(Role::Button).aria_label(tf!("提到{}", m.name)).flex().items_center().gap(px(10.)).h(px(40.)).px(px(8.)).rounded(px(12.)).cursor_pointer().when(i == on, |d| d.bg(ca(RIVER, 0.12))).hover(|s| s.bg(ca(RIVER, 0.12))).child(face).child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(m.name.clone())).on_click(cx.listener(move |t, _, w, cx| {
                t.take_at(Some(i), w, cx);
            })));
        }
        Some(out)
    }
    pub fn my_name(&self) -> &str {
        self.acc.as_ref().map_or("", |a| a.nickname.as_str())
    }

    // —— 房间聊天 ——

    pub fn chat_tab(&mut self, cx: &mut Context<Self>) -> Div {
        let (me, name) = (self.api.me, self.my_name().to_string());
        let mut list = div().id("chat").size_full().overflow_y_scroll().track_scroll(&self.chat_scroll).flex().flex_col().gap(px(12.)).pt(px(8.));
        if self.talks.is_empty() {
            list = list.child(sub(tr("还没有人说话，来打个招呼")));
        }
        list = list.child(self.talks_head(cx));
        let mut at = 1 + self.talks.is_empty() as usize;
        for (i, t) in self.talks.clone().into_iter().enumerate() {
            let mark = self.talk_mark(i);
            at += mark.is_some() as usize;
            let live = Self::in_sight(&self.chat_scroll, at);
            at += 1;
            list = list.children(mark);
            let item = div().flex().flex_none().flex_col().gap(px(3.));
            let mine = t.uid == me;
            if t.event {
                list = list.child(item.items_center().child(tag(t.text).max_w_full().rounded(px(9.)).text_center()));
                continue;
            }
            let said = match &t.sticker {
                Some(s) => div().child(self.chat_pic(("talk-pic", i), s, live, cx)),
                None if !mine && mentions(&t.text, &name) => bubble(t.text.clone(), false).bg(c(LAMP)).text_color(c(LAMP_INK)),
                None => bubble(t.text.clone(), mine),
            };
            let words = if t.sticker.is_none() { t.text.clone() } else { String::new() };
            let said = self.with_copy(said, move |_| super::copy::said(&words), cx);
            list = list.child(if mine {
                item.items_end().child(said)
            } else {
                let who = t.who.clone();
                let name = div().id(("say-at", i)).role(Role::Button).aria_label(tf!("提到{}", who)).max_w_full().cursor_pointer().hover(|s| s.underline()).child(tiny(who.clone()));
                item.items_start()
                    .child(name.on_click(cx.listener(move |t, _, w, cx| Self::insert(&t.say.clone(), None, format!("@{} ", who.trim()), w, cx))))
                    .child(said)
            });
        }
        let latest = self.to_latest(cx);
        let at = self.at_list(cx);
        let faces = if self.smiling && at.is_none() { Some(self.faces(true, cx)) } else { None };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(10.))
            .capture_action(cx.listener(|t, _: &MoveUp, _, cx| t.at_move(-1, cx)))
            .capture_action(cx.listener(|t, _: &MoveDown, _, cx| t.at_move(1, cx)))
            .capture_action(cx.listener(|t, _: &Escape, _, cx| {
                if t.smiling || t.asked(cx).is_some() {
                    (t.smiling, t.at_off) = (false, true);
                    cx.stop_propagation();
                    cx.notify()
                }
            }))
            .child(self.pic_drop(div().relative().flex_1().min_h_0().child(list).children(latest), true, cx))
            .children(at)
            .children(faces)
            .children(self.draft_bar(true, cx))
            .child(
                div().flex().flex_none().items_center().gap(px(8.)).child(div().flex().flex_none().child(self.smile(cx)).child(self.pic_btn(true, cx))).child(self.say_field(&self.say, tr("聊天内容"), true, cx)).child(ic("send", "push", tr("发送"), wt(1.)).bg(solid()).hover(|s| s.bg(solid_over())).on_click(cx.listener(|t, _, w, cx| t.send_room(w, cx)))),
            )
    }
    fn at_move(&mut self, by: isize, cx: &mut Context<Self>) {
        if let Some((_, who)) = self.asked(cx) {
            self.at_pick = (self.at_pick.min(who.len() - 1) as isize + by).rem_euclid(who.len() as isize) as usize;
            cx.stop_propagation();
            cx.notify()
        }
    }
    /// 一句话的简短样子，用在提醒和面板外
    pub fn brief(t: &Talk) -> String {
        t.text.chars().take(60).collect()
    }

    // —— 某个人推的歌 ——

    pub fn open_person(&mut self, uid: u64, cx: &mut Context<Self>) {
        let pushed = self.room.as_ref().and_then(|r| r.members.iter().find(|m| m.uid == uid)).map_or(0, |m| m.pushed);
        self.tab = Tab::People;
        self.person = Some(Person { uid, picks: vec![], more: None, busy: false, bad: false, pushed });
        self.load_person(None, cx);
        cx.notify()
    }
    /// 有人推了新歌时，正在看的那个人重新读一次
    pub fn check_person(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &mut self.person else { return };
        let Some(n) = self.room.as_ref().and_then(|r| r.members.iter().find(|m| m.uid == p.uid)).map(|m| m.pushed) else { return };
        if n != p.pushed && !p.busy {
            p.pushed = n;
            self.load_person(None, cx)
        }
    }
    fn load_person(&mut self, cursor: Option<String>, cx: &mut Context<Self>) {
        let (Some(p), Some(room)) = (&mut self.person, &self.room) else { return };
        if p.busy {
            return;
        }
        (p.busy, p.bad) = (true, false);
        let (a, id, uid) = (self.api.clone(), room.id.clone(), p.uid);
        let at = cursor.clone().unwrap_or_default();
        self.run(cx, async move { a.picks_by(&id, uid, &at).await }, move |t, r, cx| {
            let Some(p) = t.person.as_mut().filter(|p| p.uid == uid) else { return };
            p.busy = false;
            match r {
                Ok((l, more)) => {
                    if cursor.is_none() {
                        p.picks.clear()
                    }
                    let old = p.picks.len();
                    l.into_iter().for_each(|x| if !p.picks.iter().any(|y| y.0.biz_id == x.0.biz_id) { p.picks.push(x) });
                    p.more = more.filter(|_| p.picks.len() > old)
                }
                Err(e) => {
                    p.bad = true;
                    t.fail(e, cx)
                }
            }
        })
    }

    pub fn person_view(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.person.as_ref()?;
        let (uid, picks, more, _) = (p.uid, p.picks.clone(), End::of(p.busy, p.bad, p.more.is_some()), p.busy);
        let room = self.room.as_ref()?;
        let m = room.members.iter().find(|m| m.uid == uid)?.clone();
        let (owner, playing) = (room.owner, room.now.as_ref().map_or(0, |n| n.biz_id));
        // 头像、名字与下面的封面、歌名对齐
        let face = self.face(&m.avatar, &m.name, 44., cx);
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .min_h(px(52.))
            .mt(px(8.))
            .child(face)
            // 右边有三个按钮，说明放不下时换行，不截断
            .child(div().flex_1().min_w_0().child(div().font_weight(FontWeight::MEDIUM).truncate().child(m.name.clone())).child(div().text_size(px(12.)).line_height(px(17.)).text_color(c(SUB)).line_clamp(2).child(Self::about(&m, owner))))
            .child(div().flex().flex_none().gap(px(8.)).child({
                let (name, avatar) = (m.name.clone(), m.avatar.clone());
                tint(ic("person-home", "user", tf!("打开{}的主页", name), c(INK))).on_click(cx.listener(move |t, _, _, cx| t.open_user(uid, &name, &avatar, cx)))
            }).children(self.dm_btn("person-dm", &m, cx)).child(tint(ic("person-back", "x", tr("返回成员"), c(INK))).on_click(cx.listener(|t, _, _, cx| {
                t.person = None;
                cx.notify()
            }))));
        let mut rows = div().id("person").flex_1().min_h_0().overflow_y_scroll().mx(px(-6.)).px(px(6.));
        for (wait, label) in [(true, tr("还在排队")), (false, tr("放过的"))] {
            let part: Vec<_> = picks.iter().filter(|x| x.1 == wait).map(|x| x.0.clone()).collect();
            if part.is_empty() {
                continue;
            }
            rows = rows.child(div().pt(px(8.)).child(sub(label)));
            for p in part {
                let art = self.cov(&p.cover, &p.title, 44., 12., cx);
                let note = if p.biz_id == playing { tf!("{}，正在放", p.artist) } else { p.artist.clone() };
                let (key, title, whole) = (p.biz_id, p.title.clone(), p.clone());
                // 放过的和正在放的右边不放按钮，只写点赞数；再推一次从右键菜单走
                let act = (wait && playing != key).then(|| {
                    let q = p.clone();
                    hint(tint(num(("who-up", key), "top", p.ups, 40., tf!("顶《{}》，已有 {} 次", p.title, p.ups), c(if p.upped { 0x8A4A12 } else { INK }))), tf!("顶《{}》，已有 {} 次", p.title, p.ups)).on_click(cx.listener(move |t, _, _, cx| if q.upped { t.tell(tr("已经顶过这首了"), cx) } else { t.on_pick(Op::Up, &q, cx) }))
                });
                // 正在放的还在变，以房间里的为准
                let now = self.room.as_ref().and_then(|r| r.now.as_ref()).filter(|n| n.biz_id == key).map(|n| n.lit);
                let lit = (!wait || playing == key).then(|| self.lit_mark(("who-lit", key), &Pick { lit: now.unwrap_or(p.lit).max(p.lit), ..p.clone() }));
                let r = row(("who", key)).child(art).child(pair(title, note)).children(act).children(lit);
                rows = rows.child(self.with_pick_menu(r, &whole, cx));
            }
        }
        if picks.is_empty() && more == End::Done {
            rows = rows.child(div().pt(px(8.)).child(sub(tr("在这间房还没推过歌"))));
        }
        // 正在重读第一页时，已有的照常显示
        rows = rows.children(self.end("who-more", more, (!picks.is_empty()).then_some(picks.len() > 12), |t, cx| t.load_person(t.person.as_ref().and_then(|p| p.more.clone()), cx), cx));
        Some(div().flex().flex_col().flex_1().min_h_0().child(head).child(rows))
    }
    pub fn about(m: &Member, owner: u64) -> String {
        let mut note = vec![];
        if m.left { note.push(tr("已离开").to_string()) }
        if m.uid == owner { note.push(tr("房主").into()) }
        note.push(if m.pushed > 0 { tf!("推了 {} 首", m.pushed) } else { tr("还没推歌").into() });
        if m.likes > 0 { note.push(tf!("{} 个赞", m.likes)) }
        note.join(tr("，"))
    }
    pub fn dm_btn(&self, id: impl Into<ElementId>, m: &Member, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let chat = crate::core::model::Chat { uid: m.uid, who: m.name.clone(), avatar: m.avatar.clone(), ..Default::default() };
        (m.uid != self.api.me).then(|| {
            tint(ic(id, "talk", tf!("给{}发私信", m.name), c(INK))).on_click(cx.listener(move |t, _, _, cx| {
                cx.stop_propagation();
                t.go(Page::Messages, cx);
                t.open_chat(chat.clone(), cx)
            }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Sticker, Stickers};

    #[test]
    fn other_peoples_stickers_are_not_mine() {
        let one = |id: &str| Sticker { id: id.into(), group: "-1".into(), name: String::new(), url: String::new(), w: 1, h: 1, format: String::new() };
        let l = Stickers { own: vec!["-1".into()], list: vec![one("5")], ..Default::default() };
        // 别人的自定义表情分组编号和我的一样
        assert!(l.has(&one("5")) && !l.has(&one("6")));
        assert!(!Stickers::default().has(&one("5")));
    }
}
