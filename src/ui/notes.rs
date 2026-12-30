//! 歌曲评论：看、写、点赞、删自己的。
use crate::core::tongue::tr;
use crate::tf;
use super::widgets::px;
use super::{ease::End, roam::up_btn, shell::*, widgets::*};
use crate::core::{api::Error, model::Comment};
use gpui_kit::{prelude::*, *};
use std::collections::HashMap;

/// 网易云限制的字数
const LONGEST: usize = 140;

#[derive(Default)]
pub struct Notes {
    /// 哪首歌的
    pub song: u64,
    pub newest: bool,
    pub list: Vec<Comment>,
    pub total: u64,
    pub busy: bool,
    pub bad: bool,
    /// 下一页是第几页、从哪里取；没有就是到底了
    pub(super) next: Option<(usize, String)>,
    /// 展开过回复的评论
    pub(super) floors: HashMap<u64, Floor>,
    /// 正在回复：哪条评论下面的、回复哪条、是谁
    pub(super) to: Option<(u64, u64, String)>,
    /// 每次重新开始取就加一，旧结果据此丢掉
    pub(super) seq: u64,
    /// 点了删除、等确认的那条
    pub(super) asked: u64,
}

/// 一条评论下面的回复
#[derive(Default)]
pub(super) struct Floor {
    list: Vec<Comment>,
    open: bool,
    busy: bool,
    bad: bool,
    next: Option<i64>,
}

impl Notes {
    fn find(&mut self, id: u64) -> Option<&mut Comment> {
        self.list.iter_mut().chain(self.floors.values_mut().flat_map(|f| f.list.iter_mut())).find(|m| m.id == id)
    }
    /// 删掉一条，连同它下面的回复；`floor` 为 0 表示它自己就是一层
    fn cut(&mut self, floor: u64, id: u64) {
        if floor == 0 {
            let under = self.list.iter().find(|m| m.id == id).map_or(0, |m| m.replies);
            self.list.retain(|m| m.id != id);
            self.floors.remove(&id);
            self.total = self.total.saturating_sub(1 + under)
        } else {
            if let Some(f) = self.floors.get_mut(&floor) {
                f.list.retain(|m| m.id != id)
            }
            if let Some(m) = self.list.iter_mut().find(|m| m.id == floor) {
                m.replies = m.replies.saturating_sub(1)
            }
            self.total = self.total.saturating_sub(1)
        }
        // 正要回复的那条没了
        self.to.take_if(|t| t.1 == id || t.0 == id);
    }
}

impl Shell {
    pub(super) fn load_notes(&mut self, song: u64, newest: bool, cx: &mut Context<Self>) {
        self.notes = Notes { song, newest, next: Some((1, String::new())), seq: self.notes.seq + 1, ..Default::default() };
        self.aside_scroll = ScrollHandle::new();
        self.more_notes(cx)
    }
    fn more_notes(&mut self, cx: &mut Context<Self>) {
        let Some((page, from)) = self.notes.next.clone().filter(|_| !self.notes.busy) else { return };
        (self.notes.busy, self.notes.bad) = (true, false);
        let (song, hot, seq) = (self.notes.song, !self.notes.newest, self.notes.seq);
        let a = self.api.clone();
        self.run(cx, async move { a.comments(song, hot, page, &from).await }, move |t, r, _| {
            let n = &mut t.notes;
            if n.seq != seq {
                return;
            }
            n.busy = false;
            match r {
                Ok((l, total, next)) => {
                    n.total = n.total.max(total);
                    let have: std::collections::HashSet<_> = n.list.iter().map(|m| m.id).collect();
                    let old = n.list.len();
                    n.list.extend(l.into_iter().filter(|m| !have.contains(&m.id)));
                    // 一条新的都没有就当到底了
                    n.next = next.filter(|_| n.list.len() > old).map(|c| (page + 1, c))
                }
                Err(_) => n.bad = true,
            }
        });
        cx.notify()
    }

    // —— 楼中楼 ——

    fn toggle_floor(&mut self, id: u64, cx: &mut Context<Self>) {
        let f = self.notes.floors.entry(id).or_default();
        f.open = !f.open;
        if f.open && f.list.is_empty() {
            self.more_replies(id, cx)
        }
        cx.notify()
    }
    fn more_replies(&mut self, id: u64, cx: &mut Context<Self>) {
        let (song, seq, a) = (self.notes.song, self.notes.seq, self.api.clone());
        let f = self.notes.floors.entry(id).or_default();
        if f.busy {
            return;
        }
        (f.busy, f.bad) = (true, false);
        let from = f.next.unwrap_or(-1);
        self.run(cx, async move { a.replies(song, id, from).await }, move |t, r, _| {
            let Some(f) = t.notes.floors.get_mut(&id).filter(|_| t.notes.seq == seq) else { return };
            f.busy = false;
            match r {
                Ok((l, next)) => {
                    let old = f.list.len();
                    let l: Vec<_> = l.into_iter().filter(|m| !f.list.iter().any(|o| o.id == m.id)).collect();
                    f.list.extend(l);
                    f.next = next.filter(|_| f.list.len() > old)
                }
                Err(_) => f.bad = true,
            }
        });
        cx.notify()
    }
    fn reply_to(&mut self, floor: u64, id: u64, who: String, window: &mut Window, cx: &mut Context<Self>) {
        self.notes.to = Some((floor, id, who));
        self.note_in.update(cx, |s, cx| s.focus(window, cx));
        cx.notify()
    }

    pub(super) fn send_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let song = self.notes.song;
        self.note_in.update(cx, |s, cx| s.focus(window, cx));
        if song == 0 || self.busy.contains("note") {
            return;
        }
        let Some(words) = Self::take(&self.note_in, window, cx, LONGEST) else { return self.tell(tf!("评论要在 1 到 {} 字之间", LONGEST), cx) };
        self.busy.insert("note".into());
        let (a, back, win, to) = (self.api.clone(), words.clone(), window.window_handle(), self.notes.to.clone());
        let ask = to.clone();
        let fut = async move {
            match ask {
                Some((_, id, _)) => a.reply_comment(song, id, &words).await,
                None => a.post_comment(song, &words).await,
            }
        };
        self.run(cx, fut, move |t, r, cx| {
            t.busy.remove("note");
            match r {
                Ok(mut m) => {
                    if m.avatar.is_empty() {
                        m.avatar = t.avatar.clone()
                    }
                    if m.who.is_empty() {
                        m.who = t.my_name().to_string()
                    }
                    if t.notes.song == song {
                        t.notes.total += 1;
                        if let Some((floor, id, _)) = &to {
                            t.put_reply(*floor, *id, m, cx);
                            t.notes.to.take_if(|x| x.1 == *id);
                        } else {
                            t.notes.list.insert(0, m);
                            t.aside_scroll.set_offset(Default::default())
                        }
                    }
                    t.tell(if to.is_some() { tr("回复发出去了") } else { tr("评论发出去了") }, cx)
                }
                Err(e) => {
                    Self::give_back(&t.note_in, back, win, cx);
                    match e {
                        Error::Denied(m) => t.tell(tf!("{}没有发出去：{}", if to.is_some() { tr("回复") } else { tr("评论") }, m), cx),
                        e => t.fail(e, cx),
                    }
                }
            }
        });
        cx.notify()
    }
    /// 刚发出的回复放进那一层；没展开过就展开，整层取一遍
    fn put_reply(&mut self, floor: u64, to: u64, mut m: Comment, cx: &mut Context<Self>) {
        m.quote = self.notes.find(to).map(|o| (o.who.clone(), o.text.clone()));
        m.quote_id = to;
        if let Some(o) = self.notes.list.iter_mut().find(|o| o.id == floor) {
            o.replies += 1
        }
        let f = self.notes.floors.entry(floor).or_default();
        f.open = true;
        let known = !f.list.is_empty();
        f.list.insert(0, m);
        if !known {
            self.more_replies(floor, cx)
        }
    }
    fn like_note(&mut self, id: u64, on: bool, cx: &mut Context<Self>) {
        let (key, song) = (format!("note{id}"), self.notes.song);
        if !self.busy.insert(key.clone()) {
            return;
        }
        let a = self.api.clone();
        self.run(cx, async move { a.like_comment(song, id, on).await }, move |t, r, cx| {
            t.busy.remove(&key);
            match r {
                Ok(()) => if let Some(m) = t.notes.find(id) {
                    m.liked = on;
                    m.likes = m.likes.saturating_add_signed(if on { 1 } else { -1 })
                },
                Err(e) => t.fail(e, cx),
            }
        })
    }
    fn cut_note(&mut self, floor: u64, id: u64, cx: &mut Context<Self>) {
        let song = self.notes.song;
        if !self.busy.insert("cut-note".into()) {
            return;
        }
        let a = self.api.clone();
        self.run(cx, async move { a.cut_comment(song, id).await }, move |t, r, cx| {
            t.busy.remove("cut-note");
            match r {
                Ok(()) => {
                    if t.notes.song == song {
                        t.notes.cut(floor, id)
                    }
                    t.tell(tr("评论已删除"), cx)
                }
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }

    /// `floor` 为 0 是评论，否则是那条评论下面的回复
    fn note_row(&mut self, floor: u64, m: &Comment, cx: &mut Context<Self>) -> Div {
        let (id, liked, i) = (m.id, m.liked, m.id as usize);
        let face = self.face(&m.avatar, &m.who, if floor == 0 { 32. } else { 24. }, cx);
        // 头像和名字都能打开主页
        let who = |id: &'static str| {
            let one = (m.uid, m.who.clone(), m.avatar.clone());
            div().id((id, i)).role(Role::Button).aria_label(tf!("打开{}的主页", m.who)).cursor_pointer().on_click(cx.listener(move |t, _, _, cx| t.open_user(one.0, &one.1, &one.2, cx)))
        };
        let (face, name) = (who("note-face").flex_none().pt(px(2.)).child(face), who("note-who").min_w_0().hover(|s| s.underline()).child(tiny(m.who.clone()).font_weight(FontWeight::MEDIUM)));
        let love = c(if liked { LOVE } else { SUB });
        let heart = div()
            .id(("note-like", i))
            .role(Role::Button)
            .aria_label(if liked { tr("取消点赞").to_string() } else { tf!("点赞，已有 {} 个", m.likes) })
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .h(px(24.))
            .px(px(7.))
            .mr(px(-7.))
            .rounded_full()
            .cursor_pointer()
            .hover(|s| s.bg(ca(RIVER, 0.14)))
            .text_size(px(12.))
            .text_color(love)
            .when(m.likes > 0, |d| d.child(short(m.likes)))
            .child(icon(if liked { "heart*" } else { "heart" }, 15., love))
            .on_click(cx.listener(move |t, _, _, cx| t.like_note(id, !liked, cx)));
        let mut foot = div().flex().items_center().gap(px(10.)).h(px(24.)).child(tiny(m.when.clone()));
        let who = m.who.clone();
        let top = if floor == 0 { id } else { floor };
        foot = foot.child(txt(("note-reply", i), tr("回复")).aria_label(tf!("回复{}", who)).h(px(24.)).text_size(px(12.)).on_click(cx.listener(move |t, _, w, cx| t.reply_to(top, id, who.clone(), w, cx))));
        if m.uid == self.api.me && self.api.me != 0 {
            let asked = self.notes.asked == id;
            let label = if !asked { tr("删除") } else if self.busy.contains("cut-note") { tr("正在删除…") } else { tr("确认删除") };
            foot = foot.child(txt(("note-cut", i), label).h(px(24.)).text_size(px(12.)).text_color(c(if asked { LOVE } else { LINK })).on_click(cx.listener(move |t, _, _, cx| {
                if t.notes.asked == id {
                    t.cut_note(floor, id, cx)
                } else {
                    t.notes.asked = id;
                    cx.notify()
                }
            })))
        }
        // 直接回复这一层的，不必再引一遍
        let quote = m.quote.clone().filter(|_| floor == 0 || m.quote_id != floor).map(|(who, said)| div().mt(px(4.)).pl(px(10.)).border_l_2().border_color(ca(RIVER, 0.3)).text_size(px(13.)).text_color(c(SUB)).line_clamp(3).text_ellipsis().child(tf!("{}：{}", who, said)));
        let words = m.text.clone();
        let row = div().flex().flex_none().items_start().gap(px(12.)).child(face).child(
            div().flex_1().min_w_0().child(div().flex().child(name)).child(div().mt(px(1.)).child(m.text.clone())).children(quote).child(foot.child(div().flex_1()).child(heart)).when(floor == 0, |d| d.children(self.floor(m, cx))),
        );
        self.with_copy(row, move |_| super::copy::said(&words), cx)
    }

    /// 展开回复的按钮和展开后的回复
    fn floor(&mut self, m: &Comment, cx: &mut Context<Self>) -> Option<Div> {
        let (id, i) = (m.id, m.id as usize);
        let f = self.notes.floors.get(&id);
        if m.replies == 0 && f.is_none_or(|f| f.list.is_empty()) {
            return None;
        }
        let small = |key: &'static str, label: String| txt((key, i), label).h(px(28.)).text_size(px(12.));
        let open = f.is_some_and(|f| f.open);
        let head = small("floor", if open { tr("收起回复").into() } else { tf!("展开 {} 条回复", short(m.replies)) }).on_click(cx.listener(move |t, _, _, cx| t.toggle_floor(id, cx)));
        let mut out = div().flex().flex_col().child(div().flex().child(head));
        if let Some(f) = f.filter(|f| f.open) {
            let (list, end) = (f.list.clone(), End::of(f.busy, f.bad, f.next.is_some()));
            let mut rows = div().flex().flex_col().gap(px(10.)).pt(px(4.));
            for r in &list {
                rows = rows.child(self.note_row(id, r, cx))
            }
            out = out.child(rows).children(match end {
                End::Done => None,
                End::Busy => Some(div().h(px(28.)).flex().items_center().child(tiny(tr("正在取…")))),
                End::More | End::Bad => Some(div().flex().child(small("floor-more", if end == End::Bad { tr("没有取到，再试一次").into() } else { tr("更多回复").into() }).on_click(cx.listener(move |t, _, _, cx| t.more_replies(id, cx))))),
            })
        }
        Some(out)
    }

    /// 评论栏：热门与最新，下面写评论
    pub(super) fn notes_body(&mut self, cx: &mut Context<Self>) -> Div {
        let (newest, busy, bad, more, total) = (self.notes.newest, self.notes.busy, self.notes.bad, self.notes.next.is_some(), self.notes.total);
        let mut head = div().flex().flex_none().items_center().gap(px(18.)).h(px(36.));
        for (label, v) in [(tr("热门"), false), (tr("最新"), true)] {
            head = head.child(tab(label, label, newest == v, 13.).h(px(36.)).on_click(cx.listener(move |t, _, _, cx| t.load_notes(t.notes.song, v, cx))));
        }
        head = head.child(div().flex_1()).when(total > 0, |d| d.child(tiny(tf!("{} 条", short(total)))));
        let mut list = div().id("notes").size_full().overflow_y_scroll().track_scroll(&self.aside_scroll).flex().flex_col().gap(px(14.)).px(px(8.)).py(px(8.));
        for m in self.notes.list.clone().iter() {
            list = list.child(self.note_row(0, m, cx))
        }
        let end = End::of(busy, bad, more);
        list = list.children(self.end("notes-more", end, if self.notes.list.is_empty() { None } else { super::ease::rolls(&self.aside_scroll) }, |t, cx| t.more_notes(cx), cx));
        if end == End::Done && self.notes.list.is_empty() {
            list = list.child(sub(tr("还没有评论，来写第一条吧")))
        }
        let sending = self.busy.contains("note");
        let far = f32::from(self.aside_scroll.offset().y) < -480.;
        let write = div().flex().flex_none().items_center().gap(px(8.)).child(field(&self.note_in.clone(), tr("写评论")).when(!super::look::dark(), |d| d.bg(ca(RIVER, 0.08)))).child(
            ic("note-send", "push", tr("发出评论"), wt(1.)).size(px(46.)).bg(solid()).hover(|s| s.bg(solid_over())).when(sending, |d| d.opacity(0.45)).on_click(cx.listener(|t, _, w, cx| t.send_note(w, cx))),
        );
        let to = self.notes.to.as_ref().map(|(_, _, who)| {
            div().flex().flex_none().items_center().gap(px(4.)).h(px(32.)).pl(px(18.)).child(div().min_w_0().truncate().child(sub(tf!("回复 {}", who)))).child(tint(ic_of("note-to-x", "x", 14., tr("不回复了"), c(INK)).size(px(28.))).on_click(cx.listener(|t, _, _, cx| {
                t.notes.to = None;
                cx.notify()
            })))
        });
        let up = far.then(|| div().absolute().right(px(6.)).bottom(px(6.)).child(up_btn(self.aside_scroll.clone(), cx)));
        div().flex_1().min_h_0().flex().flex_col().gap(px(6.)).child(head).child(div().relative().flex_1().min_h_0().mx(px(-8.)).child(list).children(up)).children(to).child(write)
    }
}
