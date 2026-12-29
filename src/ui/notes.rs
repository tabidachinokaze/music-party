//! 歌曲评论：看、写、点赞、删自己的。
use super::widgets::px;
use super::{roam::up_btn, shell::*, widgets::*};
use crate::core::{api::Error, model::Comment};
use gpui_kit::{prelude::*, *};

/// 网易云限制的字数
const LONGEST: usize = 140;

#[derive(Default)]
pub struct Notes {
    /// 哪首歌的
    pub song: u64,
    pub newest: bool,
    pub list: Vec<Comment>,
    pub total: u64,
    pub more: bool,
    pub busy: bool,
    pub bad: bool,
    next: usize,
    /// 每次重新开始取就加一，旧结果据此丢掉
    seq: u64,
    /// 点了删除、等确认的那条
    asked: u64,
}

impl Shell {
    pub(super) fn load_notes(&mut self, song: u64, newest: bool, cx: &mut Context<Self>) {
        self.notes = Notes { song, newest, seq: self.notes.seq + 1, ..Default::default() };
        self.aside_scroll = ScrollHandle::new();
        self.more_notes(cx)
    }
    fn more_notes(&mut self, cx: &mut Context<Self>) {
        if self.notes.busy {
            return;
        }
        (self.notes.busy, self.notes.bad) = (true, false);
        let (song, hot, from, seq) = (self.notes.song, !self.notes.newest, self.notes.next, self.notes.seq);
        let a = self.api.clone();
        self.run(cx, async move { a.comments(song, hot, from).await }, move |t, r, _| {
            let n = &mut t.notes;
            if n.seq != seq {
                return;
            }
            n.busy = false;
            match r {
                Ok((l, total, more)) => {
                    n.next += 20;
                    n.more = more && !l.is_empty();
                    n.total = n.total.max(total);
                    let have: std::collections::HashSet<_> = n.list.iter().map(|m| m.id).collect();
                    n.list.extend(l.into_iter().filter(|m| !have.contains(&m.id)))
                }
                Err(_) => n.bad = true,
            }
        });
        cx.notify()
    }

    pub(super) fn send_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let song = self.notes.song;
        self.note_in.update(cx, |s, cx| s.focus(window, cx));
        if song == 0 || self.busy.contains("note") {
            return;
        }
        let Some(words) = Self::take(&self.note_in, window, cx, LONGEST) else { return self.tell(format!("评论要在 1 到 {LONGEST} 字之间"), cx) };
        self.busy.insert("note".into());
        let (a, back, win) = (self.api.clone(), words.clone(), window.window_handle());
        self.run(cx, async move { a.post_comment(song, &words).await }, move |t, r, cx| {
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
                        t.notes.list.insert(0, m);
                        t.aside_scroll.set_offset(Default::default())
                    }
                    t.tell("评论发出去了", cx)
                }
                Err(e) => {
                    Self::give_back(&t.note_in, back, win, cx);
                    match e {
                        Error::Denied(m) => t.tell(format!("评论没有发出去：{m}"), cx),
                        e => t.fail(e, cx),
                    }
                }
            }
        });
        cx.notify()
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
                Ok(()) => if let Some(m) = t.notes.list.iter_mut().find(|m| m.id == id) {
                    m.liked = on;
                    m.likes = m.likes.saturating_add_signed(if on { 1 } else { -1 })
                },
                Err(e) => t.fail(e, cx),
            }
        })
    }
    fn cut_note(&mut self, id: u64, cx: &mut Context<Self>) {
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
                        t.notes.list.retain(|m| m.id != id);
                        t.notes.total = t.notes.total.saturating_sub(1)
                    }
                    t.tell("评论已删除", cx)
                }
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }

    fn note_row(&mut self, i: usize, m: &Comment, cx: &mut Context<Self>) -> Div {
        let (id, liked) = (m.id, m.liked);
        let face = self.face(&m.avatar, &m.who, 32., cx);
        // 头像和名字都能打开主页
        let who = |id: &'static str| {
            let one = (m.uid, m.who.clone(), m.avatar.clone());
            div().id((id, i)).role(Role::Button).aria_label(format!("打开{}的主页", m.who)).cursor_pointer().on_click(cx.listener(move |t, _, _, cx| t.open_user(one.0, &one.1, &one.2, cx)))
        };
        let (face, name) = (who("note-face").flex_none().pt(px(2.)).child(face), who("note-who").min_w_0().hover(|s| s.underline()).child(tiny(m.who.clone()).font_weight(FontWeight::MEDIUM)));
        let love = c(if liked { LOVE } else { SUB });
        let heart = div()
            .id(("note-like", i))
            .role(Role::Button)
            .aria_label(if liked { "取消点赞".to_string() } else { format!("点赞，已有 {} 个", m.likes) })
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
        if m.uid == self.api.me && self.api.me != 0 {
            let asked = self.notes.asked == id;
            let label = if !asked { "删除" } else if self.busy.contains("cut-note") { "正在删除…" } else { "确认删除" };
            foot = foot.child(txt(("note-cut", i), label).h(px(24.)).text_size(px(12.)).text_color(c(if asked { LOVE } else { LINK })).on_click(cx.listener(move |t, _, _, cx| {
                if t.notes.asked == id {
                    t.cut_note(id, cx)
                } else {
                    t.notes.asked = id;
                    cx.notify()
                }
            })))
        }
        let quote = m.quote.clone().map(|(who, said)| div().mt(px(4.)).pl(px(10.)).border_l_2().border_color(ca(RIVER, 0.3)).text_size(px(13.)).text_color(c(SUB)).line_clamp(3).child(format!("{who}：{said}")));
        div().flex().flex_none().items_start().gap(px(12.)).child(face).child(
            div().flex_1().min_w_0().child(div().flex().child(name)).child(div().mt(px(1.)).child(m.text.clone())).children(quote).child(foot.child(div().flex_1()).child(heart)),
        )
    }

    /// 评论栏：热门与最新，下面写评论
    pub(super) fn notes_body(&mut self, cx: &mut Context<Self>) -> Div {
        let (newest, busy, bad, more, total) = (self.notes.newest, self.notes.busy, self.notes.bad, self.notes.more, self.notes.total);
        let mut head = div().flex().flex_none().items_center().gap(px(18.)).h(px(36.));
        for (label, v) in [("热门", false), ("最新", true)] {
            head = head.child(tab(label, label, newest == v, 13.).h(px(36.)).on_click(cx.listener(move |t, _, _, cx| t.load_notes(t.notes.song, v, cx))));
        }
        head = head.child(div().flex_1()).when(total > 0, |d| d.child(tiny(format!("{} 条", short(total)))));
        let mut list = div().id("notes").size_full().overflow_y_scroll().track_scroll(&self.aside_scroll).flex().flex_col().gap(px(14.)).px(px(8.)).py(px(8.));
        for (i, m) in self.notes.list.clone().iter().enumerate() {
            list = list.child(self.note_row(i, m, cx))
        }
        let end = if busy { Some("正在取…") } else if bad { Some("没有取到，再试一次") } else if more { Some("继续显示") } else { None };
        if let Some(words) = end {
            list = list.child(div().flex().flex_none().child(txt("notes-more", words).on_click(cx.listener(|t, _, _, cx| t.more_notes(cx)))))
        } else if self.notes.list.is_empty() {
            list = list.child(sub("还没有评论，来写第一条吧"))
        }
        let sending = self.busy.contains("note");
        let far = f32::from(self.aside_scroll.offset().y) < -480.;
        let write = div().flex().flex_none().items_center().gap(px(8.)).child(field(&self.note_in.clone(), "写评论").when(!super::look::dark(), |d| d.bg(ca(RIVER, 0.08)))).child(
            ic("note-send", "push", "发出评论", wt(1.)).size(px(46.)).bg(solid()).hover(|s| s.bg(solid_over())).when(sending, |d| d.opacity(0.45)).on_click(cx.listener(|t, _, w, cx| t.send_note(w, cx))),
        );
        let up = far.then(|| div().absolute().right(px(6.)).bottom(px(6.)).child(up_btn(self.aside_scroll.clone(), cx)));
        div().flex_1().min_h_0().flex().flex_col().gap(px(6.)).child(head).child(div().relative().flex_1().min_h_0().mx(px(-8.)).child(list).children(up)).child(write)
    }
}
