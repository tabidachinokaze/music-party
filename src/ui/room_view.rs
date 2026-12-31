//! 围坐：左边圆桌，中间只放歌词，右边互动。没有房间时显示开房页。
use crate::core::tongue::tr;
use crate::tf;
use super::{ease::{LYRIC, Type}, look, motion::{QUICK, SOFT, ease, fade, rise, show}, past::Book, roam::gap, shell::*, widgets::*};
use super::widgets::px;
use crate::core::{api::Op, matching::Phase, model::{Song, clock}, room::{Pick, Talk}};
use std::time::Instant;
use gpui_kit::component::input::Input;
use gpui_kit::{prelude::*, *};

impl Shell {
    pub(super) fn by(&self, p: &Pick) -> String {
        match p.by_uid {
            0 => tr("系统推荐").into(),
            u if u == self.api.me => tr("我推的").into(),
            _ if p.by.is_empty() => tr("房友推的").into(),
            _ => tf!("{}推的", p.by),
        }
    }

    pub fn room_page(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let Some(room) = self.room.clone() else { return self.lobby(fit, cx) };
        let owner = room.members.iter().find(|m| m.uid == room.owner).map(|m| m.name.clone()).filter(|n| !n.is_empty());
        let title = if room.owner == self.api.me { tr("我的房间").to_string() } else { owner.map_or(tr("一起听房间").into(), |n| tf!("{}的房间", n)) };
        let kind = room.kind_name();
        let change = room.can_rematch(self.matched_with.is_some());
        let tags = if room.tags.is_empty() || fit.phone() { String::new() } else { tf!("，{}", room.tags.join(tr("、"))) };
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .min_h(px(48.))
            .child(div().flex_1().min_w_0().child(h1(title)).child(sub(tf!("{}，{} 人在线{}", kind, room.online.max(1), tags)).truncate()))
            .when(change, |d| d.child(btn("change-room", tr("换一间"), Tone::Soft)
                .when(fit.phone(), |d| d.px(px(10.)))
                .on_click(cx.listener(|t, _, w, cx| t.ask_change(w, cx)))))
            .child(btn("invite", if fit.phone() { tr("邀请") } else { tr("邀请好友") }, Tone::Plain).on_click(cx.listener(|t, _, w, cx| t.ask_guests(w, cx))).when(fit.phone() && change, |d| d.px(px(10.))))
            .child(btn("leave", tr("离开"), Tone::Soft).on_click(cx.listener(|t, _, _, cx| {
                t.dialog = Some(Dialog::Leave);
                cx.notify()
            })).when(fit.phone() && change, |d| d.px(px(10.))));

        let phone = fit.phone();
        // 窄屏放不下两行时，只留“接下来”，聊天在抽屉里
        let short = phone && fit.h < 720.;
        let strip = if !fit.two() { 0. } else if phone && !short { 100. } else { 48. };
        // 标题与悬浮坞之间的高度都给这一块，太高时居中
        let top = if phone { 16. } else { 28. };
        let foot = if phone { 144. } else { 120. };
        let tall = (fit.h - top - 58. - foot - if fit.two() { strip + 24. } else { 36. }).clamp(220., 820.);
        // 自己在听别的：歌词换成一句说明，房间照常显示
        let away = self.mode == Mode::Solo;
        let song = self.room_song.clone();
        let by = room.now.as_ref().map(|n| {
            let who = room.members.iter().find(|m| m.uid == n.by_uid).map(|m| m.name.clone()).unwrap_or_default();
            self.by(&Pick { by_uid: n.by_uid, by: who, ..Default::default() })
        });
        let who = song.as_ref().map(|s| self.singers("room-ar".into(), &s.singers(), &tf!("，{}", by.unwrap_or_default()), 13., cx));
        let name = div().text_size(px(if phone { 19. } else { 22. })).line_height(relative(1.35)).font_weight(FontWeight::BOLD).truncate().child(song.as_ref().map_or(tr("正在等第一首歌").into(), |s| s.name.clone()));
        let name = div().min_w_0().child(name).child(div().flex().children(who));
        let mut tools = div().flex().flex_none().gap(px(8.)).when(!away, |d| d.child(tint(ic("full", "full", tr("全屏看歌词"), c(INK))).on_click(cx.listener(|t, _, _, cx| t.go(Page::Lyrics, cx)))))
            // 窄屏这一行还要放歌名，从托盘和设置里开
            .when(!phone, |d| d.child(tint(ic("room-mini", "mini", tr("小窗模式"), c(INK))).on_click(cx.listener(|t, _, _, cx| t.open_mini(cx)))).when(!away && !fit.two(), |d| d.child(self.band_btn("room-band", cx))).when(!away, |d| d.child(self.trans_btn("room-trans", cx))).child(self.sleep_btn("room-sleep", cx)));
        if let Some(s) = song {
            let one = s.clone();
            tools = tools
                .child(tint(ic("room-notes", "note", tr("查看评论"), c(INK))).on_click(cx.listener(move |t, _, _, cx| t.open_notes(one.clone(), cx))))
                .child(tint(ic("room-add", "add", tr("加到歌单"), c(INK))).on_click(cx.listener(move |t, _, w, cx| t.start_add(s.clone(), w, cx))));
        }
        let mine = self.now().filter(|_| away).map(|s| tf!("你正在试听《{}》，放完自动回到房间的歌。合适的话，可以推到房间。", s.name));
        let page = div().size_full().px(px(fit.pad)).pt(px(top)).pb(px(foot)).flex().flex_col().child(head).child(div().flex_1());
        if phone {
            // 上面一块翻面，下面歌名和按钮不动
            let side = tall - 50. - 18. - if away { 44. } else { 0. };
            let stage = self.stage((fit.w * 0.86).min(side), fit, cx).into_any_element();
            let face = match mine {
                Some(m) => div().flex().flex_col().gap(px(4.)).child(stage).child(div().h(px(40.)).text_center().child(sub(m))),
                None => self.sides(fit.inner, side, stage, cx),
            };
            let line = div().flex().flex_none().items_center().gap(px(8.)).h(px(50.)).child(name.flex_1()).child(tools);
            return page.child(face).child(line).child(div().flex_1()).child(self.strip(fit, short, cx)).into_any_element();
        }
        let (stage_w, side_w, gap) = if fit.two() {
            ((fit.inner - 36.) / 2., 0., 36.)
        } else if fit.w < 1080. {
            (300., 270., 28.)
        } else if !fit.full() {
            (330., 290., 36.)
        } else {
            (400., 320., 52.)
        };
        let stage_w = stage_w.min(tall);
        let stage = self.stage(stage_w, fit, cx);
        let mid_w = fit.inner - stage_w - gap - if fit.two() { 0. } else { side_w + gap };
        // 歌名对着右栏的标签，按钮对着右栏的输入框
        let words = match mine {
            Some(m) => div().flex_1().child(sub(m)),
            None => self.words(mid_w, tall - 50. - 46. - 40. - 7., LYRIC, cx),
        };
        let mid = div().flex_1().min_w_0().h_full().pt(px(7.)).flex().flex_col().gap(px(20.)).child(name.flex_none()).child(words).child(tools.h(px(46.)).items_center());
        let mut tri = div().flex().flex_none().items_center().h(px(tall)).gap(px(gap)).child(stage).child(mid);
        if !fit.two() {
            tri = tri.child(div().flex_none().w(px(side_w)).h_full().child(self.panel(false, cx)));
        }
        let page = page.child(tri).child(div().flex_1());
        if fit.two() { page.child(self.strip(fit, false, cx)) } else { page }.into_any_element()
    }

    fn stage(&mut self, w: f32, fit: Fit, cx: &mut Context<Self>) -> Div {
        let room = self.room.clone().unwrap();
        let song = self.room_song.clone().unwrap_or_default();
        let at = room.now.as_ref().map_or(0, |n| n.position(std::time::Instant::now()));
        let ratio = if song.ms > 0 { at as f32 / song.ms as f32 } else { 0. };
        let disc = w * 0.64;
        let here: Vec<_> = room.members.iter().filter(|m| !m.left).cloned().collect();
        let table = Table::of(here.len(), w, if fit.phone() { 40. } else { 48. });
        let seat = table.size;
        let art = self.big_cov(&song, disc, disc / 2., cx);
        let mut st = div().relative().size(px(w)).flex_none().when(fit.phone(), |d| d.mx_auto());
        st = st.child(div().absolute().left(px(w * 0.18)).top(px(w * 0.18)).rounded_full().shadow(shadow(18., 44., 0.22)).child(art));
        let ring_w = w * 0.7 + 6.;
        st = st.child(div().absolute().left(px((w - ring_w) / 2.)).top(px((w - ring_w) / 2.)).size(px(ring_w)).child(ring(ratio, 6., sf(0.6), c(if self.playing && self.mode == Mode::Room { LAMP } else { 0x6F8791 }))));
        let by = room.now.as_ref().map_or(0, |n| n.by_uid);
        // 名字放得下才写在下面，不然悬停时显示
        let wide = if table.names { 88. } else { seat };
        let rim = if seat < 36. { 2. } else { 3. };
        for (i, m) in here.into_iter().enumerate() {
            let (x, y) = table.at[i + 1];
            let uid = m.uid;
            let face = self.face(&m.avatar, &m.name, seat - rim * 2., cx);
            let one = div()
                .id(("seat", i))
                .role(Role::Button)
                .aria_label(tf!("查看{}", m.name))
                .absolute()
                .left(px(x - wide / 2.))
                .top(px(y - seat / 2.))
                .w(px(wide))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .cursor_pointer()
                .on_click(cx.listener(move |t, _, _, cx| {
                    // 窄屏整块点了会翻面，座位除外
                    cx.stop_propagation();
                    t.open_person(uid, cx);
                    t.drawer = true
                }))
                .child(div().size(px(seat)).p(px(rim)).rounded_full().bg(c(if m.uid == by { LAMP } else { 0xFFFFFF })).shadow(shadow(6., 18., 0.22)).child(face))
                .when(table.names, |d| d.child(div().max_w_full().text_size(px(12.)).line_height(px(16.)).px(px(7.)).rounded_full().bg(if look::dark() { ca(0xF7FBFC, 0.94) } else { wt(0.86) }).font_weight(FontWeight::MEDIUM).truncate().child(m.name.clone())));
            st = st.child(if table.names { one } else { hint(one, m.name) });
        }
        let ((x, y), plus) = (table.at[0], seat - 2.);
        st.child(
            div()
                .id("seat-add")
                .role(Role::Button)
                .aria_label(tr("邀请好友入座"))
                .absolute()
                .left(px(x - plus / 2.))
                .top(px(y - plus / 2.))
                .size(px(plus))
                .rounded_full()
                .border_2()
                .border_dashed()
                .border_color(c(RIVER))
                .bg(sf(0.55))
                .hover(|s| s.bg(sf(0.9)))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(cx.listener(|t, _, w, cx| {
                    cx.stop_propagation();
                    t.ask_guests(w, cx)
                }))
                .child(icon("plus", (plus * 0.44).min(20.), c(RIVER))),
        )
    }

    /// 中窄与窄屏：面板收成一行，点开从边上出来
    fn strip(&mut self, fit: Fit, short: bool, cx: &mut Context<Self>) -> Div {
        let next: Vec<_> = self.room.as_ref().unwrap().upcoming().cloned().collect();
        let open = |tab: Tab| {
            cx.listener(move |t: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                t.tab = tab;
                t.drawer = true;
                cx.notify()
            })
        };
        let (q, talk) = (open(Tab::Queue), open(Tab::Chat));
        let mut a = div().id("peek").group("row").role(Role::Button).aria_label(tr("展开队列")).flex().flex_1().min_w_0().items_center().gap(px(8.)).min_h(px(48.)).cursor_pointer().on_click(q).child(sub(tr("接下来")));
        for p in next.iter().take(3) {
            a = a.child(self.cov(&p.cover, &p.title, 40., 11., cx));
        }
        let rest = match next.len() {
            0 => tr("还没有歌").to_string(),
            n if n > 3 => tf!("还有 {} 首", n - 3),
            _ => String::new(),
        };
        a = a.child(div().flex_1().min_w_0().truncate().text_color(c(LINK)).font_weight(FontWeight::MEDIUM).child(rest)).child(tint(ic("peek-up", "up", tr("展开"), c(INK))));
        let mut b = div().id("last").role(Role::Button).aria_label(tr("打开聊天")).flex().flex_1().min_w_0().items_center().gap(px(8.)).min_h(px(44.)).cursor_pointer().on_click(talk);
        match self.talks.iter().rev().find(|t| !t.event).cloned() {
            Some(t) => {
                let url = self.avatar_of(t.uid);
                b = b.child(self.face(&url, &t.who, 32., cx)).child(self.glimpse(&t, cx))
            }
            None => b = b.child(sub(tr("还没有人说话，来打个招呼"))),
        }
        div().flex().flex_none().gap(px(if fit.phone() { 8. } else { 36. })).when(fit.phone(), |d| d.flex_col()).child(a.when(fit.phone(), |d| d.flex_none())).when(!short, |d| d.child(b.when(fit.phone(), |d| d.flex_none())))
    }

    /// 最近一句话的预览：表情和图片直接放小图
    fn glimpse(&mut self, t: &Talk, cx: &mut Context<Self>) -> AnyElement {
        match &t.sticker {
            Some(s) => self.sticker_img(s, 40., true, cx),
            None => bubble(t.text.clone(), false).truncate().into_any_element(),
        }
    }
    fn avatar_of(&self, uid: u64) -> String {
        self.room.as_ref().and_then(|r| r.members.iter().find(|m| m.uid == uid)).map(|m| m.avatar.clone()).unwrap_or_default()
    }

    /// 抽屉：中窄从右侧，窄屏从底部
    pub fn drawer(&mut self, fit: Fit, body: AnyElement, cx: &mut Context<Self>) -> Stateful<Div> {
        let phone = fit.phone();
        let sheet = div().absolute().occlude().bg(c(0xF1F7F9)).shadow(shadow(24., 60., 0.28)).child(body);
        // 有自己的编号，里面的按钮才不会和下面页面上的同名按钮混淆
        div()
            .id("drawer")
            .absolute()
            .inset_0()
            .child(fade(div().id("scrim").absolute().inset_0().occlude().bg(ca(0x123243, 0.28)).on_click(cx.listener(|t, _, _, cx| {
                if t.note_of.is_some() {
                    return t.close_notes(cx);
                }
                t.drawer = false;
                cx.notify()
            })), "scrim-in", SOFT))
            .child(if phone { sheet.left_0().right_0().bottom_0().top(px(fit.h * 0.26 + look::TOP)).rounded_t(px(32.)).px(px(18.)).pt(px(12.)).pb(px(18.)) } else { sheet.right(px(14.)).top(px(look::BAR + 4.)).bottom(px(14.)).w(px(360.)).rounded(px(32.)).px(px(20.)).pt(px(14.)).pb(px(20.)) }.with_animation("sheet-in", ease(SOFT), move |d, t| {
                // 从它靠着的那一边进来
                let off = 1. - t;
                let d = d.opacity(show(t));
                if phone { d.top(px(fit.h * 0.26 + look::TOP + 48. * off)).bottom(px(-48. * off)) } else { d.right(px(14. - 36. * off)) }
            }))
    }
    pub fn close_btn(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        tint(ic("panel-x", "x", tr("收起面板"), c(INK))).on_click(cx.listener(|t, _, _, cx| {
            t.drawer = false;
            cx.notify()
        }))
    }

    pub fn panel(&mut self, drawer: bool, cx: &mut Context<Self>) -> AnyElement {
        let tabs = [(Tab::Queue, tr("接下来")), (Tab::Played, tr("听过")), (Tab::Chat, tr("聊天")), (Tab::People, tr("成员"))];
        let mut bar = div().flex().flex_1().gap(px(24.));
        for (k, label) in tabs {
            bar = bar.child(tab(label, label, self.tab == k, 14.).on_click(cx.listener(move |t, _, _, cx| {
                t.tab = k;
                // 再点一次“成员”回到名单
                t.person = None;
                cx.notify()
            })));
        }
        let mut head = div().flex().flex_none().items_center().gap(px(8.)).h(px(44.)).child(bar);
        if self.tab == Tab::Queue {
            let on = self.picking;
            head = head.child(ic("pick", if on { "x" } else { "plus" }, if on { tr("收起") } else { tr("推一首歌") }, wt(1.)).bg(solid()).hover(|s| s.bg(solid_over())).on_click(cx.listener(|t, _, _, cx| {
                t.picking = !t.picking;
                cx.notify()
            })));
        }
        if self.tab == Tab::Played && self.room.as_ref().is_some_and(|r| !r.played.is_empty()) {
            head = head.child(tint(ic("keep-open", "add", tr("存成歌单"), c(INK))).on_click(cx.listener(|t, _, _, cx| t.start_keep(cx))))
        }
        if drawer {
            head = head.child(self.close_btn(cx));
        }
        let body = match self.tab {
            Tab::Queue => self.queue_tab(drawer, cx),
            Tab::Played => self.played_tab(cx),
            Tab::Chat => self.chat_tab(cx),
            Tab::People => self.people_tab(cx),
        };
        div().size_full().flex().flex_col().gap(px(6.)).child(head).child(rise(body, ("tab-in", self.tab as usize), QUICK, 4.)).into_any_element()
    }

    fn queue_tab(&mut self, drawer: bool, cx: &mut Context<Self>) -> Div {
        let mut out = div().flex().flex_col().flex_1().min_h_0().gap(px(6.));
        if self.picking {
            out = out.child(field(&self.pick.clone(), tr("搜索要推的歌")).flex_none().w_full());
            let mut list = div().id("picks").flex_1().min_h_0().overflow_y_scroll().mx(px(-6.)).px(px(6.)).pt(px(8.));
            if self.picks.is_empty() {
                list = list.child(sub(if self.pick_busy { tr("正在找…") } else { tr("输入歌名或歌手，按回车") }));
            }
            for (i, s) in self.picks.clone().into_iter().enumerate() {
                let art = self.cov(&s.cover, &s.name, 44., 12., cx);
                let mark = if self.in_queue(s.id) { tr("已推") } else if self.wait.has(s.id) { tr("待推") } else { tr("推") };
                list = list.child(row(("pick", i)).cursor_pointer().child(art).child(pair(s.name.clone(), s.artist.clone())).child(div().text_color(c(RIVER)).font_weight(FontWeight::BOLD).child(mark)).on_click(cx.listener(move |t, _, _, cx| t.push(&s, cx))));
            }
            return out.child(list).children(self.wait_box(drawer, cx));
        }
        let list: Vec<_> = self.room.as_ref().map(|r| r.upcoming().cloned().collect()).unwrap_or_default();
        let mut rows = div().id("queue").size_full().overflow_y_scroll().track_scroll(&self.pick_scroll(Book::Queue)).px(px(6.)).pt(px(8.));
        let see = self.pick_rows(Book::Queue, list.len());
        rows = rows.child(gap(see.start));
        for (i, p) in list.iter().enumerate().take(see.end).skip(see.start) {
            let art = self.cov(&p.cover, &p.title, 44., 12., cx);
            let (p1, p2) = (p.clone(), p.clone());
            let mut r = row(("q", i)).child(art).child(pair(p.title.clone(), tf!("{}，{}", p.artist, self.by(p))));
            let mut acts = div().flex().flex_none().gap(px(8.));
            if p.by_uid == self.api.me {
                let b = hidden(ic(("undo", i), "x", tf!("撤回《{}》", p.title), c(INK)), drawer);
                acts = acts.child(b.on_click(cx.listener(move |t, _, _, cx| t.on_pick(Op::Remove, &p1, cx))));
            }
            let b = hint(tint(num(("up", i), "top", p.ups, 40., tf!("顶《{}》，已有 {} 次", p.title, p.ups), c(if p.upped { 0x8A4A12 } else { INK }))), tf!("顶《{}》，已有 {} 次", p.title, p.ups)).on_click(cx.listener(move |t, _, _, cx| if p2.upped { t.tell(tr("已经顶过这首了"), cx) } else { t.on_pick(Op::Up, &p2, cx) }));
            acts = acts.child(b);
            r = r.child(acts);
            rows = rows.child(self.with_pick_menu(r, p, cx));
        }
        rows = rows.child(gap(list.len() - see.end)).children(self.picks_end(Book::Queue, cx));
        if list.is_empty() {
            rows = rows.child(div().py(px(20.)).child(div().font_weight(FontWeight::BOLD).child(tr("队列空了"))).child(sub(tr("推一首，别让房间安静下来"))));
        }
        out = out.child(div().relative().flex_1().min_h_0().mx(px(-6.)).child(rows).children(self.picks_top(Book::Queue, cx))).children(self.wait_box(drawer, cx));
        if !drawer {
            let me = self.api.me;
            let last: Vec<_> = self.talks.iter().filter(|t| !t.event && t.uid != me).rev().take(2).cloned().collect();
            for (i, t) in last.into_iter().rev().enumerate() {
                let url = self.avatar_of(t.uid);
                let face = self.face(&url, &t.who, 32., cx);
                out = out.child(div().id(("brief", i)).role(Role::Button).aria_label(tr("打开聊天")).flex().flex_none().items_center().gap(px(8.)).h(px(44.)).cursor_pointer().child(face).child(self.glimpse(&t, cx)).on_click(cx.listener(|t, _, _, cx| {
                    t.tab = Tab::Chat;
                    cx.notify()
                })));
            }
        }
        out
    }

    fn played_tab(&mut self, cx: &mut Context<Self>) -> Div {
        let list = self.room.as_ref().map(|r| r.played.clone()).unwrap_or_default();
        let mut rows = div().id("played").size_full().overflow_y_scroll().track_scroll(&self.pick_scroll(Book::Played)).px(px(6.)).pt(px(8.));
        if list.is_empty() {
            rows = rows.child(sub(tr("放过的歌会留在这里")));
        }
        let see = self.pick_rows(Book::Played, list.len());
        rows = rows.child(gap(see.start));
        for (i, p) in list.iter().enumerate().take(see.end).skip(see.start) {
            let art = self.cov(&p.cover, &p.title, 44., 12., cx);
            let lit = self.lit_mark(("lit", i), p);
            let r = row(("pl", i)).child(art).child(pair(p.title.clone(), tf!("{}，{}", p.artist, self.by(p)))).child(lit);
            rows = rows.child(self.with_pick_menu(r, p, cx));
        }
        rows = rows.child(gap(list.len() - see.end)).children(self.picks_end(Book::Played, cx));
        div().relative().flex_1().min_h_0().mx(px(-6.)).child(rows).children(self.picks_top(Book::Played, cx))
    }

    /// 放过的歌有几个赞。不能再点赞，只看，所以悬停也没有底色。
    /// 放过以后接口总说“我点过赞”，不能信，只认这次在房间里记下的
    pub(super) fn lit_mark(&self, id: impl Into<ElementId>, p: &Pick) -> Stateful<Div> {
        let mine = self.lit.contains(&p.biz_id);
        let say = tf!("{} 个赞{}", p.lit, if mine { tr("，你也点过赞") } else { "" });
        hint(num(id, if mine { "thumb-on*" } else { "thumb" }, p.lit, 40., say.clone(), c(if mine { 0x8A4A12 } else { INK })).cursor_default(), say)
    }

    fn people_tab(&mut self, cx: &mut Context<Self>) -> Div {
        if let Some(d) = self.person_view(cx) {
            return d;
        }
        let (list, owner) = self.room.as_ref().map(|r| (r.members.clone(), r.owner)).unwrap_or_default();
        let mut rows = div().id("people").size_full().overflow_y_scroll().px(px(6.)).pt(px(8.));
        for (i, m) in list.into_iter().enumerate() {
            let face = self.face(&m.avatar, &m.name, 40., cx);
            let uid = m.uid;
            let r = row(("m", i)).cursor_pointer().when(m.left, |d| d.opacity(0.7)).child(face).child(pair(m.name.clone(), Self::about(&m, owner))).children(self.dm_btn(("dm", i), &m, cx)).on_click(cx.listener(move |t, _, _, cx| t.open_person(uid, cx)));
            rows = rows.child(r);
        }
        div().flex_1().min_h_0().mx(px(-6.)).child(rows)
    }

    /// 一排能选的歌，封面下面是歌名和一句说明
    #[allow(clippy::too_many_arguments)]
    fn seed_tiles(&mut self, songs: Vec<(Song, String)>, on: u64, w: f32, r: f32, what: &str, pick: fn(&mut Self, Song, &mut Context<Self>), cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        songs.into_iter().enumerate().map(|(i, (s, note))| {
            let art = self.cov(&s.cover, &s.name, w, r, cx);
            let name = s.name.clone();
            div()
                .id(("seed", i))
                .role(Role::Button)
                .aria_label(tf!("{}《{}》", what, name))
                .w(px(w))
                .flex_none()
                .cursor_pointer()
                .child(div().relative().child(art).when(on == s.id, |d| d.child(div().absolute().inset_0().rounded(px(r)).border_4().border_color(c(RIVER)))))
                .child(div().mt(px(8.)).text_size(px(13.)).font_weight(FontWeight::MEDIUM).truncate().child(name))
                .child(tiny(note))
                .on_click(cx.listener(move |t, _, _, cx| {
                    if t.entry.busy() { return; }
                    pick(t, s.clone(), cx);
                    cx.notify()
                }))
        }).collect()
    }
    /// 换房的弹窗：先选好匹配用的歌。每次打开都从头选，默认还用原来那首
    pub(super) fn ask_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.entry.busy() || self.busy.contains("leave") {
            return;
        }
        (self.rematch, self.seeds, self.seed_at, self.seed_busy) = (None, None, 0, false);
        self.seed_in.update(cx, |s, cx| s.set_value("", window, cx));
        self.dialog = Some(Dialog::ChangeRoom);
        cx.notify()
    }
    fn change_body(&mut self, box_: Div, title: Div, fit: Fit, cx: &mut Context<Self>) -> Div {
        let busy = self.entry.busy();
        let chosen = self.rematch_song();
        let line = match &chosen {
            Some(s) => tf!("离开后用《{}》重新匹配，成功后自动加入新房间。如果没匹配到，也不会回到当前房间。", s.name),
            None => tr("先选一首歌，离开后用它重新匹配。如果没匹配到，也不会回到当前房间。").into(),
        };
        // 没搜的时候：上次匹配用的、房间里正在放的、自己正在放的，后面是今天的推荐
        let mut all: Vec<(Song, String)> = vec![];
        let mut add = |s: &Song, note: &str| {
            if s.id > 0 && !s.dead && !all.iter().any(|x| x.0.id == s.id) {
                all.push((s.clone(), if note.is_empty() { s.artist.clone() } else { note.into() }))
            }
        };
        match &self.seeds {
            Some(l) => l.iter().for_each(|s| add(s, "")),
            None => {
                self.matched_with.iter().for_each(|s| add(s, tr("上次用的")));
                self.room_song.iter().for_each(|s| add(s, tr("房间在放")));
                self.now().iter().for_each(|s| add(s, tr("正在放的")));
                self.daily.iter().for_each(|s| add(s, ""))
            }
        }
        let total = all.len();
        // 封面取整数宽，余下的分给间距，右边才和按钮对齐
        let inner = if fit.phone() { fit.w - 36. } else { 388. };
        let w = ((inner - 40.) / 5.).floor();
        let gap = (inner - w * 5.) / 4.;
        let empty = if self.seed_busy { tr("正在找…") } else if self.seeds.is_some() { tr("没有找到，换个词试试") } else { tr("正在取今天的推荐…") };
        let songs: Vec<_> = all.into_iter().skip(self.seed_at).take(5).collect();
        let mut picks = div().flex().gap(px(gap)).min_h(px(w + 48.)).when(songs.is_empty(), |d| d.child(sub(empty)));
        picks = picks.children(self.seed_tiles(songs, chosen.as_ref().map_or(0, |s| s.id), w, 14., tr("匹配用"), |t, s, _| t.rematch = Some(s), cx)).when(busy, |d| d.opacity(0.5));
        let find = div().flex().items_center().gap(px(16.)).child(field(&self.seed_in, tr("换一首歌来匹配")).bg(ca(RIVER, 0.08))).when(total > 5 && !busy, |d| {
            d.child(txt("seed-next", tr("换一批")).on_click(cx.listener(move |t, _, _, cx| {
                t.seed_at = if t.seed_at + 5 < total { t.seed_at + 5 } else { 0 };
                cx.notify()
            })))
        });
        let ready = !busy && chosen.is_some();
        box_.child(title).child(sub(line)).child(find).child(picks).child(
            div()
                .flex()
                .gap(px(12.))
                .child(btn("change-no", tr("留在这里"), Tone::Soft).flex_1().when(!busy, |d| d.on_click(cx.listener(Self::close_dialog))))
                .child(btn("change-yes", if busy { tr("正在换房…") } else { tr("离开并匹配") }, Tone::Primary).flex_1().when(!ready, |d| d.opacity(0.5)).when(ready, |d| d.on_click(cx.listener(|t, _, _, cx| t.change_room(cx))))),
        )
    }

    fn lobby(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let joining = self.lobby == Lobby::Invite;
        let matching = self.lobby == Lobby::Match;
        let busy = self.busy.contains("create") || self.entry.busy();
        // 没搜的时候，正在放的歌排第一
        let now = self.now().filter(|s| !s.dead && self.seeds.is_none()).cloned();
        let playing = now.as_ref().map_or(0, |s| s.id);
        let rest = self.seeds.as_ref().unwrap_or(&self.daily).iter().filter(|s| !s.dead && s.id != playing).cloned();
        let all: Vec<_> = now.into_iter().chain(rest).collect();
        let chosen = self.opening();
        let (total, searched) = (all.len(), self.seeds.is_some());
        let songs: Vec<_> = all.into_iter().skip(self.seed_at).take(5).collect();
        let art_w = if fit.two() { 200. } else if fit.full() { 260. } else { 236. };
        let gap = if fit.full() { 56. } else if fit.two() { 36. } else { 44. };
        let right = if fit.phone() { fit.inner } else { fit.inner - art_w - gap };
        let cell = if fit.phone() { 8. } else { 24. };
        let w = ((right - cell * 4.) / 5. - 0.01).min(190.);
        let mut picks = div().flex().gap(px(cell)).min_h(px(w + 48.));
        if songs.is_empty() {
            picks = picks.child(sub(if self.seed_busy { tr("正在找…") } else if searched { tr("没有找到，换个词试试") } else { tr("正在取今天的推荐…") }));
        }
        let songs = songs.into_iter().map(|s| { let note = if s.id == playing { tr("正在放的").into() } else { s.artist.clone() }; (s, note) }).collect();
        picks = picks.children(self.seed_tiles(songs, chosen.as_ref().map_or(0, |s| s.id), w, 20., if matching { tr("匹配用") } else { tr("第一首放") }, |t, s, _| {
            t.seed = Some(s);
            t.entry_note.clear()
        }, cx));
        let mut bar = div().flex().gap(px(if fit.phone() { 18. } else { 24. }));
        for (label, k) in [(tr("开一间"), Lobby::Create), (tr("进朋友的房间"), Lobby::Invite), (tr("匹配同好"), Lobby::Match)] {
            bar = bar.child(tab(label, label, self.lobby == k, 15.)
                .when(busy && self.lobby != k, |d| d.opacity(0.45).cursor_default())
                .when(!busy, |d| d.on_click(cx.listener(move |t, _, _, cx| {
                    if t.entry.busy() || t.busy.contains("create") { return; }
                    t.lobby = k;
                    t.entry_note.clear();
                    cx.notify()
                }))));
        }
        let ready = match &self.invite_in {
            Some(Ok((i, _))) if joining => Some(i.url()),
            _ => None,
        };
        // 两栏内容一样高，切换时标题不会上下跳
        let mut body = div().flex().flex_col().items_start().gap(px(if fit.phone() { 12. } else { 20. }))
            .when(!fit.phone(), |d| d.min_h(px(w + 230.)));
        if joining {
            let note = match &self.invite_in {
                None => div().child(sub(tr("粘贴后会先看看是谁的房间、在放什么，不会直接加入。"))),
                Some(Err(e)) => div().child(sub(e.clone())),
                Some(Ok((_, p))) => {
                    let who = if p.who.is_empty() { tr("朋友") } else { &p.who };
                    let song = if p.song.is_empty() { tr("房间还开着").to_string() } else { tf!("正在放《{}》", p.song) };
                    let label = match self.entry.phase {
                        Phase::Checking => tr("正在查看房间…"),
                        Phase::Verifying => tr("正在核对结果…"),
                        Phase::Joining => tr("正在加入…"),
                        _ => tr("加入房间"),
                    };
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(14.))
                        .child(div().w_full().child(h2(tf!("{}邀请你一起听", who))).child(sub(song).truncate()))
                        .child(div().flex().items_center().gap(px(18.))
                            .child(btn("join-room", label, Tone::Primary)
                                .when(busy, |d| d.opacity(0.55).cursor_default())
                                .when(!busy, |d| d.on_click(cx.listener(|t, _, _, cx| t.join_invite(cx)))))
                            .when(fit.phone() && !busy, |d| d.child(txt("scan-link", tr("手机扫码")).on_click(cx.listener(|t, _, _, cx| {
                                t.dialog = Some(Dialog::ScanInvite);
                                cx.notify()
                            })))))
                        .when(!self.entry_note.is_empty(), |d| d.child(sub(self.entry_note.clone())))
                        .when(!fit.phone(), |d| d.child(sub(tr("也可以用手机网易云音乐扫码，同一账号加入后这里会自动接上。"))))
                }
            };
            body = body.when(!busy, |d| d.child(div().flex().w_full().max_w(px(560.)).child(field(&self.link.clone(), tr("邀请链接")))))
                .child(note.w_full().max_w(px(560.)));
        } else if matching && busy {
            body = body.child(self.match_progress(cx));
        } else {
            let open = self.open_room;
            let allow = div()
                .id("open-room")
                .role(Role::CheckBox)
                .aria_label(tr("允许陌生人匹配进来"))
                .flex()
                .items_center()
                .gap(px(10.))
                .h(px(44.))
                .cursor_pointer()
                .child(check(open))
                .child(tr("允许陌生人匹配进来"))
                .on_click(cx.listener(|t, _, _, cx| {
                    t.open_room = !t.open_room;
                    cx.notify()
                }));
            let find = div()
                .flex()
                .w_full()
                .items_center()
                .gap(px(16.))
                .child(field(&self.seed_in.clone(), if matching { tr("搜一首歌来匹配") } else { tr("搜第一首歌") }).max_w(px(420.)))
                .when(total > 5, |d| {
                    d.child(txt("seed-next", tr("换一批")).on_click(cx.listener(move |t, _, _, cx| {
                        t.seed_at = if t.seed_at + 5 < total { t.seed_at + 5 } else { 0 };
                        cx.notify()
                    })))
                });
            body = body.child(find).child(picks);
            if matching {
                let remaining = self.entry.remaining(Instant::now());
                let can_start = self.room_checked && self.notice_on && chosen.is_some() && remaining == 0;
                let label = chosen.as_ref().map(|s| tf!("用《{}》匹配", s.name)).unwrap_or_else(|| tr("请先选一首歌").into());
                body = body.child(div().flex().w_full().items_center().gap(px(16.))
                    .child(btn("start-match", tr("开始匹配"), Tone::Primary)
                        .when(!can_start, |d| d.opacity(0.5).cursor_default())
                        .when(can_start, |d| d.on_click(cx.listener(|t, _, _, cx| t.match_song(cx)))))
                    .child(div().flex_1().min_w_0().child(sub(label).truncate())))
                    .child(sub(if remaining > 0 {
                        tf!("尚未确认上一轮已取消，{} 秒后可以重新匹配。", remaining)
                    } else if !self.notice_on {
                        tr("尚未连上通知服务，连接后才能匹配。").into()
                    } else { tr("等待时可以继续自己听，匹配成功后会自动加入房间。").into() }))
                    .when(!self.entry_note.is_empty(), |d| d.child(sub(self.entry_note.clone())));
            } else {
                body = body.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(20.))
                        .gap_y(px(8.))
                        .child(btn("create", if busy { tr("正在开房…") } else if open { tr("开一间公开房") } else { tr("开一间私密房") }, Tone::Primary).when(busy || !self.room_checked, |d| d.opacity(0.45)).on_click(cx.listener(|t, _, _, cx| if t.room_checked { t.create_room(cx) })))
                        .child(allow),
                )
                .child(sub(if open { tr("好友可以用邀请进来，喜欢同类歌的陌生人也可能被匹配进来。") } else { tr("只有拿到邀请的好友能进来。") }));
            }
        }
        let hint = if joining { tr("把朋友发来的多人一起听邀请贴在这里。") } else if matching { tr("选一首喜欢的歌，和口味相近的人一起听。") } else if playing > 0 { tr("就用正在放的歌开场，也可以换一首或搜一首。开好之前，你的歌会接着放。") } else { tr("先挑一首歌，它会是房间里的第一首。没有合适的就搜一首。") };
        let col = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().child(h1(if self.room_checked { tr("想和谁一起听？") } else { tr("正在看你在不在房间里") })).child(sub(hint)))
            .child(bar)
            .child(body)
            .when(!busy, |d| d.child(
                div().flex().flex_wrap().items_center().gap_x(px(16.)).child(sub(tr("已在其他设备加入房间？"))).child(txt("recheck", tr("现在接上")).on_click(cx.listener(|t, _, _, cx| {
                    t.find_room(cx);
                    t.tell(tr("正在查看"), cx)
                }))),
            ));
        let mut line = div().flex().items_center().gap(px(gap));
        if !fit.phone() {
            let s = chosen.unwrap_or_default();
            line = line.child(match &ready {
                Some(url) => div().flex_none().rounded(px(32.)).shadow(shadow(18., 40., 0.22)).child(qr(url, art_w)),
                None => div().flex_none().rounded_full().shadow(shadow(18., 40., 0.22)).child(self.cov(&s.cover, &s.name, art_w, art_w / 2., cx)),
            });
        }
        let foot = if fit.phone() { 144. } else { 120. };
        let content = div().min_h(px(fit.h - foot)).pt(px(if fit.phone() { 12. } else { 28. }))
            .flex().flex_col().justify_center().child(line.flex_none().child(col));
        div().id("lobby").size_full().overflow_y_scroll().px(px(fit.pad)).pb(px(foot)).child(content).into_any_element()
    }

    fn match_progress(&self, cx: &mut Context<Self>) -> Div {
        let label = match self.entry.phase {
            Phase::Checking => tr("正在查看房间状态…"),
            Phase::Submitting(_) => tr("正在提交匹配…"),
            Phase::Waiting(_) => tr("正在寻找同好…"),
            Phase::Joining => tr("匹配成功，正在加入…"),
            Phase::Stopping => tr("正在取消匹配…"),
            _ => tr("正在核对房间状态…"),
        };
        let mut card = div().w_full().max_w(px(440.)).flex().flex_col().items_start().gap(px(16.)).pt(px(12.))
            .child(h2(label));
        if let Some(s) = &self.seed {
            card = card.child(sub(tf!("《{}》 · {}", s.name, s.artist)).w_full().truncate())
        }
        if let Phase::Waiting(w) = self.entry.phase {
            let now = Instant::now();
            let elapsed = now.saturating_duration_since(w.sent);
            let left = w.deadline.saturating_duration_since(now).as_millis().div_ceil(1000);
            let ratio = (elapsed.as_secs_f32() / (w.deadline - w.sent).as_secs_f32().max(0.001)).clamp(0., 1.);
            card = card.child(div().w_full().rounded_full().h(px(5.)).bg(ca(RIVER, 0.15))
                .child(div().w(relative(ratio)).h_full().rounded_full().bg(solid())))
                .child(sub(tf!("已等待 {} 秒，剩余 {} 秒", elapsed.as_secs(), left)));
        }
        if matches!(self.entry.phase, Phase::Checking | Phase::Submitting(_) | Phase::Waiting(_)) {
            card = card.child(btn("cancel-match", tr("取消匹配"), Tone::Soft).on_click(cx.listener(|t, _, _, cx| t.stop_match(tr("已取消匹配"), cx))));
        }
        card
    }

    /// 全屏歌词
    pub fn lyrics_page(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let big = (fit.w * 0.034).clamp(30., 46.);
        let foot = if fit.phone() { 144. } else { 120. };
        let (w, h) = (fit.inner.min(720.), (fit.h - 28. - 46. - foot - 40.).clamp(160., 900.));
        let words = self.words(w, h, Type { big, small: 24., tr: 16., gap: 22., center: false, night: true }, cx).max_w(px(720.));
        let (name, artist) = self.now().map(|s| (s.name.clone(), s.artist.clone())).unwrap_or_default();
        div()
            .size_full()
            .px(px(fit.pad))
            .pt(px(28.))
            .pb(px(foot))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(16.))
                    .child(btn("back", if self.mode == Mode::Room { tr("回到房间") } else { tr("返回") }, Tone::Night).on_click(cx.listener(|t, _, _, cx| t.back(cx))))
                    .child(div().flex_1())
                    .child(div().min_w_0().text_right().child(div().font_weight(FontWeight::BOLD).truncate().child(name)).child(div().text_size(px(12.)).text_color(wt(0.76)).truncate().child(artist))),
            )
            .child(div().flex_1())
            .child(words)
            .child(div().flex_1())
            .into_any_element()
    }

    pub(super) fn close_dialog(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        cx.notify()
    }

    pub fn dialog(&mut self, kind: Dialog, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let title = |s: &str| div().flex_1().text_size(px(20.)).font_weight(FontWeight::BOLD).child(s.to_string());
        let mut box_ = div().occlude().flex().flex_col().gap(px(14.)).bg(c(0xF7FBFC)).shadow(shadow(30., 80., 0.35));
        box_ = if fit.phone() { box_.w_full().px(px(18.)).py(px(22.)).rounded_t(px(32.)) } else { box_.w(px(440.)).p(px(26.)).rounded(px(32.)) };
        let box_ = match kind {
            Dialog::ScanInvite => {
                let url = self.invite_in.as_ref().and_then(|r| r.as_ref().ok()).map(|(i, _)| i.url()).unwrap_or_default();
                box_.child(div().flex().items_center().child(title(tr("手机扫码加入")))
                    .child(tint(ic("scan-close", "x", tr("关闭"), c(INK))).on_click(cx.listener(Self::close_dialog))))
                    .child(div().flex().justify_center().child(qr(&url, 220.)))
                    .child(sub(tr("用手机网易云音乐扫码。同一账号加入房间后，这里会自动接上。")))
            }
            Dialog::Invite => self.guests_body(box_, title(tr("邀请好友")), fit, cx),
            Dialog::Risk => box_
                .child(title(tr("网易云提示网络环境有风险")))
                .child(sub(tr("继续使用可能让账号被进一步限制，例如要求验证或暂时不能放歌。这次打开程序期间不会再问。")))
                .child(sub(tr("选“先暂停”会停止所有请求 30 分钟。")))
                .child(
                    div().flex().child(
                        div()
                            .id("risk-tick")
                            .role(Role::CheckBox)
                            .aria_label(tr("以后不再提示"))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .h(px(32.))
                            .cursor_pointer()
                            .child(check(self.risk_tick))
                            .child(tr("以后不再提示，直接继续"))
                            .on_click(cx.listener(|t, _, _, cx| {
                                t.risk_tick = !t.risk_tick;
                                cx.notify()
                            })),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(12.))
                        .child(btn("risk-no", tr("先暂停"), Tone::Soft).flex_1().on_click(cx.listener(Self::close_dialog)))
                        .child(btn("risk-yes", tr("同意并继续"), Tone::Primary).flex_1().on_click(cx.listener(|t, _, _, cx| t.agree_risk(cx)))),
                ),
            Dialog::Add => self.add_body(box_, title(tr("加到歌单")), cx),
            Dialog::Keep => self.keep_body(box_, title(tr("存下听过的歌")), cx),
            Dialog::NewList => self.making_body(box_, title(tr("新建歌单")), cx),
            Dialog::EditList => self.editing_body(box_, title(tr("改歌单")), cx),
            Dialog::DropList => self.dropping_body(box_, title(tr("删除这个歌单？")), cx),
            Dialog::Pic => self.pic_body(box_, fit, cx),
            Dialog::Unlike => {
                let name = self.unlike.as_ref().map(|s| s.name.clone()).unwrap_or_default();
                box_.child(title(tr("取消喜欢？"))).child(sub(tf!("《{}》会从“我喜欢的”里移除。", name))).child(
                    div().flex().gap(px(12.)).child(btn("unlike-no", tr("留着"), Tone::Soft).flex_1().on_click(cx.listener(Self::close_dialog))).child(btn("unlike-yes", tr("取消喜欢"), Tone::Primary).flex_1().on_click(cx.listener(|t, _, _, cx| {
                        t.dialog = None;
                        if let Some(s) = t.unlike.take() {
                            t.set_like(s, cx)
                        }
                        cx.notify()
                    }))),
                )
            }
            Dialog::DropCloud => self.shred_body(box_, title, cx),
            Dialog::Sleep => self.sleep_body(box_, title, cx),
            Dialog::Output => self.output_body(box_, title(tr("输出设备")), cx),
            Dialog::Cache => self.cache_body(box_, title(tr("清空歌曲缓存？")), cx),
            Dialog::Renew => self.renew_body(box_, title, fit, cx),
            Dialog::Unstar => self.unstar_body(box_, title, cx),
            Dialog::Unfollow => self.unfollow_body(box_, title, cx),
            Dialog::Logout => {
                let who = tf!("退出“{}”？", self.my_name());
                self.logout_body(box_, title(&who), cx)
            }
            Dialog::ChangeRoom => self.change_body(box_, title(tr("换一间房？")), fit, cx),
            Dialog::Switch => {
                let busy = self.entry.busy();
                match self.switching.as_ref().and_then(|s| s.1.clone()) {
                    Some(Err(e)) => box_.child(title(tr("去不了这间房"))).child(sub(tf!("{}。你还在现在的房间里。", e)))
                        .child(btn("switch-ok", tr("知道了"), Tone::Primary).on_click(cx.listener(Self::close_dialog))),
                    seen => {
                        let ready = seen.is_some() && !busy;
                        let mine = self.room.as_ref().map_or(0, |r| r.upcoming().filter(|p| p.by_uid == self.api.me).count());
                        let line = if mine > 0 { tf!("你推的 {} 首歌还在排队。", mine) } else { String::new() } + &self.wait_line();
                        let p = seen.and_then(|s| s.ok());
                        let there = match &p {
                            None => tr("正在看那边的房间…").into(),
                            Some(p) if p.song.is_empty() => tr("那边的房间还开着。").to_string(),
                            Some(p) => tf!("那边正在放《{}》。", p.song),
                        };
                        let name = p.map(|p| p.who).filter(|w| !w.is_empty()).map_or(tr("切换到这间房？").into(), |w| tf!("切换到{}的房间？", w));
                        box_.child(title(&name))
                            .child(sub(there))
                            .child(sub(tf!("{}会先离开现在的房间；如果没能加入，也不会自动回来。", line)))
                            .child(div().flex().gap(px(12.))
                                .child(btn("switch-no", tr("留在这里"), Tone::Soft).flex_1().when(busy, |d| d.opacity(0.5)).when(!busy, |d| d.on_click(cx.listener(Self::close_dialog))))
                                .child(btn("switch-yes", if busy { tr("正在切换…") } else { tr("离开并加入") }, Tone::Primary).flex_1().when(!ready, |d| d.opacity(0.5))
                                    .when(ready, |d| d.on_click(cx.listener(|t, _, w, cx| t.switch_room(w, cx))))))
                    }
                }
            }
            Dialog::LeaveToDrift => {
                let busy = self.busy.contains("leave");
                let mine = self.room.as_ref().map_or(0, |r| r.upcoming().filter(|p| p.by_uid == self.api.me).count());
                let line = if mine > 0 { tf!("你推的 {} 首歌还在排队。", mine) } else { String::new() } + &self.wait_line();
                let what = if self.drift.asked { tr("心动模式") } else { tr("漫游") };
                box_.child(title(&tf!("退出一起听，开始{}？", what)))
                    .child(sub(tf!("{}是一个人听的，不能和一起听同时开着。{}退出后，房间里的其他人照常听。", what, line)))
                    .child(div().flex().gap(px(12.))
                        .child(btn("drift-no", tr("留在房间"), Tone::Soft).flex_1().when(!busy, |d| d.on_click(cx.listener(Self::close_dialog))))
                        .child(btn("drift-yes", if busy { tr("正在退出…") } else { if self.drift.asked { tr("退出并开始") } else { tr("退出并漫游") } }, Tone::Primary).flex_1()
                            .when(!busy, |d| d.on_click(cx.listener(|t, _, _, cx| t.leave_room(cx))))))
            }
            Dialog::Leave => {
                let mine = self.room.as_ref().map_or(0, |r| r.upcoming().filter(|p| p.by_uid == self.api.me).count());
                let away = self.mode == Mode::Solo;
                let line = if mine > 0 { tf!("你推的 {} 首歌还在排队。", mine) } else { String::new() } + &self.wait_line();
                let note = if away { tf!("{}离开后，你现在听的不受影响。", line) } else { tf!("也可以先收起来，边逛边听。{}离开后，房间里的歌会转成你自己的队列接着放。", line) };
                box_.child(title(tr("要离开这间房吗？")))
                    .child(sub(note))
                    .child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .child(btn("stay", if away { tr("先留着") } else { tr("收起，继续听") }, Tone::Primary).flex_1().on_click(cx.listener(move |t, _, _, cx| {
                                t.dialog = None;
                                cx.notify();
                                if !away {
                                    t.go(Page::Home, cx)
                                }
                            })))
                            .child(btn("quit", if self.busy.contains("leave") { tr("正在离开…") } else { tr("离开房间") }, Tone::Soft).flex_1().on_click(cx.listener(|t, _, _, cx| t.leave_room(cx)))),
                    )
                    .when(!away, |d| d.child(btn("cancel", tr("取消"), Tone::Plain).on_click(cx.listener(Self::close_dialog))))
            }
        };
        let veil = div().id("dialog").absolute().inset_0().occlude().bg(ca(0x123243, 0.34)).flex().justify_center();
        // 一个弹窗换成另一个时，遮罩不动，只换里面的
        let box_ = rise(box_, ("dialog-in", kind as usize), SOFT, if fit.phone() { 48. } else { 12. });
        let veil = if fit.phone() { veil.items_end().child(box_) } else { veil.items_center().p(px(16.)).child(box_) };
        fade(veil, "veil-in", QUICK).into_any_element()
    }

    /// 搜索框：左边线对齐，头像在右
    pub fn search_box(&mut self, fit: Fit, window: &Window, cx: &mut Context<Self>) -> Div {
        let w = if fit.phone() { fit.inner - 68. } else { 400f32.min(fit.w * 0.44) };
        let full = !self.kw.read(cx).value().is_empty();
        let hints = self.hint_list(w, window, cx);
        div()
            .relative()
            .capture_action(cx.listener(|t, _: &gpui_kit::component::input::MoveUp, _, cx| t.hint_move(-1, cx)))
            .capture_action(cx.listener(|t, _: &gpui_kit::component::input::MoveDown, _, cx| t.hint_move(1, cx)))
            .capture_action(cx.listener(|t, _: &gpui_kit::component::input::Escape, _, cx| {
                if t.hints.shown(t.kw.read(cx).value().trim()) {
                    t.hints.off = true;
                    cx.stop_propagation();
                    cx.notify()
                }
            }))
            .flex()
            .flex_none()
            .items_center()
            .w(px(w))
            .h(px(44.))
            .pl(px(16.))
            .pr(px(2.))
            .rounded(px(22.))
            .bg(sf(0.5))
            .hover(|s| s.bg(sf(0.76)))
            .child(icon("search", 20., c(SUB)))
            .child(div().flex_1().min_w_0().text_size(px(16.)).child(Input::new(&self.kw).appearance(false).text_size(px(16.)).aria_label(tr("搜索"))))
            .when(full, |d| {
                d.child(tint(ic("wipe", "x", tr("清空搜索词"), c(INK))).on_click(cx.listener(|t, _, w, cx| {
                    t.kw.update(cx, |s, cx| {
                        s.set_value("", w, cx);
                        s.focus(w, cx)
                    });
                    t.search(String::new(), cx)
                })))
            })
            .children(hints)
    }
    pub fn time_left(&self) -> (String, String) {
        (clock(self.position()), clock(self.now().map_or(0, |s| s.ms)))
    }
}

pub fn bubble(text: impl Into<SharedString>, mine: bool) -> Div {
    div().max_w(relative(0.84)).min_w_0().px(px(14.)).py(px(8.)).rounded(px(18.)).bg(if mine { solid() } else { sf(0.84) }).text_color(if mine { wt(1.) } else { c(INK) }).child(text.into())
}

/// 封面周围一圈座位：第一个留给邀请，其余按人数排，左右对称
struct Table {
    at: Vec<(f32, f32)>,
    size: f32,
    names: bool,
}
impl Table {
    /// `w` 是整块的边长，`seat` 是人少时头像的大小
    fn of(people: usize, w: f32, seat: f32) -> Self {
        // 人少时按六个座位排，来了新人不会挪动别人
        let n = (people + 1).max(6);
        let step = std::f32::consts::TAU / n as f32;
        // 相邻两个座位中心的距离
        let apart = |r: f32, step: f32| 2. * r * (step / 2.).sin();
        let room = apart((w - seat) / 2., step);
        let names = n == 6 || room >= 84.;
        let one = if names { seat } else { seat.min(room - 4.) };
        // 一圈排下来头像太小，就里外错开排两圈
        const SMALL: f32 = 22.;
        let two = one < SMALL;
        // 里外交替，凑成双数，首尾才不会挤在同一圈
        let step = if two { std::f32::consts::TAU / n.next_multiple_of(2) as f32 } else { step };
        let size = if two { SMALL.min(apart(w / 2. - SMALL * 1.5 - 2., step * 2.) - 2.).max(4.) } else { one };
        let at = (0..=people)
            .map(|i| {
                let r = (w - size) / 2. - if two && i % 2 == 1 { size + 2. } else { 0. };
                let a = step * (i as f32 - 0.5) - std::f32::consts::FRAC_PI_2;
                (w / 2. + r * a.cos(), w / 2. + r * a.sin())
            })
            .collect();
        Self { at, size, names }
    }
}

#[cfg(test)]
mod tests {
    use super::Table;

    #[test]
    fn everyone_gets_a_seat() {
        for w in [220., 300., 330., 400., 520.] {
            for people in 0..=120 {
                let t = Table::of(people, w, 48.);
                assert_eq!(t.at.len(), people + 1);
                for (i, a) in t.at.iter().enumerate() {
                    let edge = t.size / 2. - 0.01;
                    assert!(a.0 >= edge && a.1 >= edge && a.0 <= w - edge && a.1 <= w - edge, "{people} 人 {w} 出界");
                    for b in &t.at[..i] {
                        assert!((a.0 - b.0).hypot(a.1 - b.1) >= t.size, "{people} 人 {w} 重叠");
                    }
                }
            }
        }
        // 五个人以内和一直以来的位置一样：右上第一个，正左最后一个
        let t = Table::of(5, 330., 48.);
        assert!(t.names && t.size == 48. && (t.at[5].0 - 24.).abs() < 0.01 && (t.at[5].1 - 165.).abs() < 0.01);
        assert!((t.at[1].0 - 235.5).abs() < 0.01);
    }
}
