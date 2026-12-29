//! 围坐：左边圆桌，中间只放歌词，右边互动。没有房间时显示开房页。
use super::{look, shell::*, widgets::*};
use super::widgets::px;
use crate::core::{api::Op, model::clock, room::Pick};
use gpui_kit::component::input::Input;
use gpui_kit::{prelude::*, *};

impl Shell {
    fn by(&self, p: &Pick) -> String {
        match p.by_uid {
            0 => "系统推荐".into(),
            u if u == self.api.me => "我推的".into(),
            _ if p.by.is_empty() => "房友推的".into(),
            _ => format!("{}推的", p.by),
        }
    }

    pub fn room_page(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let Some(room) = self.room.clone() else { return self.lobby(fit, cx) };
        let owner = room.members.iter().find(|m| m.uid == room.owner).map(|m| m.name.clone()).filter(|n| !n.is_empty());
        let title = if room.owner == self.api.me { "我的房间".to_string() } else { owner.map_or("一起听房间".into(), |n| format!("{n}的房间")) };
        let kind = room.kind_name();
        let tags = if room.tags.is_empty() || fit.phone() { String::new() } else { format!("，{}", room.tags.join("、")) };
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .min_h(px(48.))
            .child(div().flex_1().min_w_0().child(h1(title)).child(sub(format!("{kind}，{} 人在线{tags}", room.online.max(1))).truncate()))
            .child(btn("invite", if fit.phone() { "邀请" } else { "邀请好友" }, Tone::Plain).on_click(cx.listener(|t, _, _, cx| {
                t.dialog = Some(Dialog::Invite);
                cx.notify()
            })))
            .child(btn("leave", "离开", Tone::Soft).on_click(cx.listener(|t, _, _, cx| {
                t.dialog = Some(Dialog::Leave);
                cx.notify()
            })));

        let (stage_w, side_w, gap) = if fit.phone() {
            ((fit.w * 0.8).min(fit.h * 0.38), 0., 18.)
        } else if fit.two() {
            ((fit.inner - 36.) / 2., 0., 36.)
        } else if fit.w < 1080. {
            (300., 270., 28.)
        } else if !fit.full() {
            (330., 290., 36.)
        } else {
            (400., 320., 52.)
        };
        let stage = self.stage(stage_w.min(fit.h * 0.56), fit, cx);
        // 自己在听别的：歌词换成一句说明，房间照常显示
        let away = self.mode == Mode::Solo;
        let words = if away {
            let mine = self.now().map_or("你现在没有在听房间的声音，点“回到现场”就跟上。".to_string(), |s| format!("你正在自己听《{}》，房间里还在继续放。点“回到现场”就跟上。", s.name));
            div().when(fit.phone(), |d| d.text_center()).child(sub(mine))
        } else {
            self.words(if fit.phone() { 3 } else { 5 }, fit.phone(), cx)
        };
        let song = self.room_song.clone();
        let by = room.now.as_ref().map(|n| {
            let who = room.members.iter().find(|m| m.uid == n.by_uid).map(|m| m.name.clone()).unwrap_or_default();
            self.by(&Pick { by_uid: n.by_uid, by: who, ..Default::default() })
        });
        let who = song.as_ref().map(|s| self.singers("room-ar".into(), &s.singers(), &format!("，{}", by.unwrap_or_default()), 13., cx));
        let mut mid = div().flex_1().min_w_0().flex().flex_col().gap(px(22.));
        if !fit.phone() {
            mid = mid.child(
                div()
                    .child(div().text_size(px(22.)).line_height(relative(1.35)).font_weight(FontWeight::BOLD).truncate().child(song.as_ref().map_or("正在等第一首歌".into(), |s| s.name.clone())))
                    .child(div().flex().children(who)),
            );
        }
        mid = mid.child(words);
        if !fit.phone() {
            mid = mid.child(div().flex().gap(px(8.)).when(!away, |d| d.child(tint(ic("full", "full", "全屏看歌词", c(INK))).on_click(cx.listener(|t, _, _, cx| t.go(Page::Lyrics, cx))))).children(song.map(|s| tint(ic("room-add", "add", "加到歌单", c(INK))).on_click(cx.listener(move |t, _, w, cx| t.start_add(s.clone(), w, cx))))));
        }
        let mut tri = div().flex().flex_none().items_center().gap(px(gap)).when(fit.phone(), |d| d.flex_col());
        tri = tri.child(stage).child(if fit.phone() { mid.flex_none().w_full() } else { mid });
        if !fit.two() {
            tri = tri.child(div().flex_none().w(px(side_w)).h(px(420.)).child(self.panel(false, cx)));
        }
        let mut page = div().size_full().px(px(fit.pad)).pt(px(if fit.phone() { 16. } else { 28. })).pb(px(if fit.phone() { 144. } else { 120. })).flex().flex_col().child(head).child(div().flex_1()).child(tri).child(div().flex_1());
        if fit.two() {
            page = page.child(self.strip(fit, cx));
        }
        page.into_any_element()
    }

    fn stage(&mut self, w: f32, fit: Fit, cx: &mut Context<Self>) -> Div {
        let room = self.room.clone().unwrap();
        let song = self.room_song.clone().unwrap_or_default();
        let at = room.now.as_ref().map_or(0, |n| n.position(std::time::Instant::now()));
        let ratio = if song.ms > 0 { at as f32 / song.ms as f32 } else { 0. };
        let disc = w * 0.64;
        let (av, seat) = if fit.phone() { (20., 40.) } else { (24., 48.) };
        let art = self.cov(&song.cover, &song.name, disc, disc / 2., cx);
        let mut st = div().relative().size(px(w)).flex_none().when(fit.phone(), |d| d.mx_auto());
        st = st.child(div().absolute().left(px(w * 0.18)).top(px(w * 0.18)).rounded_full().shadow(shadow(18., 44., 0.22)).child(art));
        let ring_w = w * 0.7 + 6.;
        st = st.child(div().absolute().left(px((w - ring_w) / 2.)).top(px((w - ring_w) / 2.)).size(px(ring_w)).child(ring(ratio, 6., sf(0.6), c(if self.playing && self.mode == Mode::Room { LAMP } else { 0x6F8791 }))));
        let r = w / 2. - av;
        let at = |deg: f32| (w / 2. + r * deg.to_radians().cos(), w / 2. + r * deg.to_radians().sin());
        let by = room.now.as_ref().map_or(0, |n| n.by_uid);
        for (i, m) in room.members.iter().filter(|m| !m.left).take(5).enumerate() {
            let (x, y) = at(-60. + 60. * i as f32);
            let uid = m.uid;
            let face = self.face(&m.avatar, &m.name, seat - 6., cx);
            st = st.child(
                div()
                    .id(("seat", i))
                    .role(Role::Button)
                    .aria_label(format!("查看{}", m.name))
                    .absolute()
                    .left(px(x - 44.))
                    .top(px(y - seat / 2.))
                    .w(px(88.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |t, _, _, cx| {
                        t.open_person(uid, cx);
                        t.drawer = true
                    }))
                    .child(div().size(px(seat)).p(px(3.)).rounded_full().bg(c(if m.uid == by { LAMP } else { 0xFFFFFF })).shadow(shadow(6., 18., 0.22)).child(face))
                    .child(div().max_w_full().text_size(px(12.)).line_height(px(16.)).px(px(7.)).rounded_full().bg(if look::dark() { ca(0xF7FBFC, 0.94) } else { wt(0.86) }).font_weight(FontWeight::MEDIUM).truncate().child(m.name.clone())),
            );
        }
        let (x, y) = at(240.);
        st.child(
            div()
                .id("seat-add")
                .role(Role::Button)
                .aria_label("邀请好友入座")
                .absolute()
                .left(px(x - 23.))
                .top(px(y - 23.))
                .size(px(46.))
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
                .on_click(cx.listener(|t, _, _, cx| {
                    t.dialog = Some(Dialog::Invite);
                    cx.notify()
                }))
                .child(icon("plus", 20., c(RIVER))),
        )
    }

    /// 歌词窗口：当前句的前一句到后三句。滚轮翻看；自己听时双击一句就从那里放
    pub fn words(&self, n: usize, center: bool, cx: &mut Context<Self>) -> Div {
        let mut out = div().flex().flex_col().gap(px(if center { 6. } else { 14. })).when(center, |d| d.items_center().text_center());
        if self.lines.is_empty() {
            return out.child(div().text_size(px(20.)).text_color(c(SUB)).font_weight(FontWeight::MEDIUM).child(if self.now().is_some() { "还没有取到歌词" } else { "" }));
        }
        let (cur, solo) = (self.line(), self.mode == Mode::Solo);
        out = out.on_scroll(Self::roll(n, cx));
        for (i, l) in self.lines.iter().enumerate().skip(self.first_line(n)).take(n) {
            let (on, at) = (Some(i) == cur, l.at);
            out = out.child(
                div()
                    .id(("line", i))
                    .when(solo, |d| d.role(Role::Button).aria_label(format!("双击从“{}”开始", l.text)).hover(|s| s.text_color(c(LINK))).on_click(cx.listener(move |t, e: &ClickEvent, _, cx| if e.click_count() == 2 { t.jump(at, cx) })))
                    .text_size(px(if on { 23. } else { 17. }))
                    .line_height(relative(1.4))
                    .font_weight(if on { FontWeight::BOLD } else { FontWeight::NORMAL })
                    .text_color(c(if on { INK } else { SUB }))
                    .child(l.text.clone())
                    .when(self.translate && !l.tr.is_empty(), |d| d.child(div().text_size(px(13.)).font_weight(FontWeight::NORMAL).text_color(c(SUB)).child(l.tr.clone()))),
            );
        }
        out
    }

    /// 中窄与窄屏：面板收成一行，点开从边上出来
    fn strip(&mut self, fit: Fit, cx: &mut Context<Self>) -> Div {
        let next: Vec<_> = self.room.as_ref().unwrap().upcoming().cloned().collect();
        let open = |tab: Tab| {
            cx.listener(move |t: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                t.tab = tab;
                t.drawer = true;
                cx.notify()
            })
        };
        let (q, talk) = (open(Tab::Queue), open(Tab::Chat));
        let mut a = div().id("peek").group("row").role(Role::Button).aria_label("展开队列").flex().flex_1().min_w_0().items_center().gap(px(8.)).min_h(px(48.)).cursor_pointer().on_click(q).child(sub("接下来"));
        for p in next.iter().take(3) {
            a = a.child(self.cov(&p.cover, &p.title, 40., 11., cx));
        }
        let rest = match next.len() {
            0 => "还没有歌".to_string(),
            n if n > 3 => format!("还有 {} 首", n - 3),
            _ => String::new(),
        };
        a = a.child(div().flex_1().min_w_0().truncate().text_color(c(LINK)).font_weight(FontWeight::MEDIUM).child(rest)).child(tint(ic("peek-up", "up", "展开", c(INK))));
        let mut b = div().id("last").role(Role::Button).aria_label("打开聊天").flex().flex_1().min_w_0().items_center().gap(px(8.)).min_h(px(44.)).cursor_pointer().on_click(talk);
        match self.talks.iter().rev().find(|t| !t.event).cloned() {
            Some(t) => {
                let url = self.avatar_of(t.uid);
                b = b.child(self.face(&url, &t.who, 32., cx)).child(bubble(t.text, false).truncate())
            }
            None => b = b.child(sub("还没有人说话，来打个招呼")),
        }
        div().flex().flex_none().gap(px(if fit.phone() { 8. } else { 36. })).when(fit.phone(), |d| d.flex_col()).child(a.when(fit.phone(), |d| d.flex_none())).child(b.when(fit.phone(), |d| d.flex_none()))
    }

    fn avatar_of(&self, uid: u64) -> String {
        self.room.as_ref().and_then(|r| r.members.iter().find(|m| m.uid == uid)).map(|m| m.avatar.clone()).unwrap_or_default()
    }

    /// 抽屉：中窄从右侧，窄屏从底部
    pub fn drawer(&mut self, fit: Fit, body: AnyElement, cx: &mut Context<Self>) -> Stateful<Div> {
        let sheet = div().absolute().occlude().bg(c(0xF1F7F9)).shadow(shadow(24., 60., 0.28)).child(body);
        // 有自己的编号，里面的按钮才不会和下面页面上的同名按钮混淆
        div()
            .id("drawer")
            .absolute()
            .inset_0()
            .child(div().id("scrim").absolute().inset_0().occlude().bg(ca(0x123243, 0.28)).on_click(cx.listener(|t, _, _, cx| {
                t.drawer = false;
                cx.notify()
            })))
            .child(if fit.phone() { sheet.left_0().right_0().bottom_0().top(px(fit.h * 0.26)).rounded_t(px(32.)).px(px(18.)).pt(px(12.)).pb(px(18.)) } else { sheet.right(px(14.)).top(px(14.)).bottom(px(14.)).w(px(360.)).rounded(px(32.)).px(px(20.)).pt(px(14.)).pb(px(20.)) })
    }
    pub fn close_btn(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        tint(ic("panel-x", "x", "收起面板", c(INK))).on_click(cx.listener(|t, _, _, cx| {
            t.drawer = false;
            cx.notify()
        }))
    }

    pub fn panel(&mut self, drawer: bool, cx: &mut Context<Self>) -> AnyElement {
        let tabs = [(Tab::Queue, "接下来"), (Tab::Played, "听过"), (Tab::Chat, "聊天"), (Tab::People, "成员")];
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
            head = head.child(ic("pick", if on { "x" } else { "plus" }, if on { "收起" } else { "推一首歌" }, wt(1.)).bg(solid()).hover(|s| s.bg(solid_over())).on_click(cx.listener(|t, _, _, cx| {
                t.picking = !t.picking;
                cx.notify()
            })));
        }
        if drawer {
            head = head.child(self.close_btn(cx));
        }
        let body = match self.tab {
            Tab::Queue => self.queue_tab(drawer, cx),
            Tab::Played => self.played_tab(drawer, cx),
            Tab::Chat => self.chat_tab(cx),
            Tab::People => self.people_tab(drawer, cx),
        };
        div().size_full().flex().flex_col().gap(px(6.)).child(head).child(body).into_any_element()
    }

    fn queue_tab(&mut self, drawer: bool, cx: &mut Context<Self>) -> Div {
        let mut out = div().flex().flex_col().flex_1().min_h_0().gap(px(6.));
        if self.picking {
            out = out.child(field(&self.pick.clone(), "搜索要推的歌").flex_none().w_full());
            let mut list = div().id("picks").flex_1().min_h_0().overflow_y_scroll().mx(px(-6.)).px(px(6.)).pt(px(8.));
            if self.picks.is_empty() {
                list = list.child(sub(if self.pick_busy { "正在找…" } else { "输入歌名或歌手，按回车" }));
            }
            for (i, s) in self.picks.clone().into_iter().enumerate() {
                let art = self.cov(&s.cover, &s.name, 44., 12., cx);
                let mine = self.in_queue(s.id);
                list = list.child(row(("pick", i)).cursor_pointer().child(art).child(pair(s.name.clone(), s.artist.clone())).child(div().text_color(c(RIVER)).font_weight(FontWeight::BOLD).child(if mine { "已推" } else { "推" })).on_click(cx.listener(move |t, _, _, cx| t.push(&s, cx))));
            }
            return out.child(list);
        }
        let list: Vec<_> = self.room.as_ref().map(|r| r.upcoming().cloned().collect()).unwrap_or_default();
        let brief = !drawer && !self.queue_all;
        let show = if brief { 4 } else { list.len() };
        let mut rows = div().id("queue").flex_1().min_h_0().overflow_y_scroll().mx(px(-6.)).px(px(6.)).pt(px(8.));
        for (i, p) in list.iter().take(show).enumerate() {
            let art = self.cov(&p.cover, &p.title, 44., 12., cx);
            let (p1, p2) = (p.clone(), p.clone());
            let mut r = row(("q", i)).child(art).child(pair(p.title.clone(), format!("{}，{}", p.artist, self.by(p))));
            let mut acts = div().flex().flex_none().gap(px(8.));
            if p.by_uid == self.api.me {
                let b = hidden(ic(("undo", i), "x", format!("撤回《{}》", p.title), c(INK)), drawer);
                acts = acts.child(b.on_click(cx.listener(move |t, _, _, cx| t.on_pick(Op::Remove, &p1, cx))));
            }
            acts = acts.child(tint(ic(("up", i), "top", format!("顶《{}》，已有 {} 次", p.title, p.ups), c(if p.upped { 0x8A4A12 } else { INK }))).children(count(p.ups, RIVER, drawer)).on_click(cx.listener(move |t, _, _, cx| if p2.upped { t.tell("已经顶过这首了", cx) } else { t.on_pick(Op::Up, &p2, cx) })));
            r = r.child(acts);
            rows = rows.child(self.with_pick_menu(r, p, cx));
        }
        if list.is_empty() {
            rows = rows.child(div().py(px(20.)).child(div().font_weight(FontWeight::BOLD).child("队列空了")).child(sub("推一首，别让房间安静下来")));
        }
        out = out.child(rows);
        if !drawer && list.len() > 4 {
            out = out.child(div().flex().flex_none().child(txt("more", if self.queue_all { "收起".to_string() } else { format!("还有 {} 首", list.len() - 4) }).on_click(cx.listener(|t, _, _, cx| {
                t.queue_all = !t.queue_all;
                cx.notify()
            }))));
        }
        if brief {
            let me = self.api.me;
            let last: Vec<_> = self.talks.iter().filter(|t| !t.event && t.uid != me).rev().take(2).cloned().collect();
            for (i, t) in last.into_iter().rev().enumerate() {
                let url = self.avatar_of(t.uid);
                let face = self.face(&url, &t.who, 32., cx);
                out = out.child(div().id(("brief", i)).role(Role::Button).aria_label("打开聊天").flex().flex_none().items_center().gap(px(8.)).h(px(44.)).cursor_pointer().child(face).child(bubble(t.text, false).truncate()).on_click(cx.listener(|t, _, _, cx| {
                    t.tab = Tab::Chat;
                    cx.notify()
                })));
            }
        }
        out
    }

    fn played_tab(&mut self, drawer: bool, cx: &mut Context<Self>) -> Div {
        let list = self.room.as_ref().map(|r| r.played.clone()).unwrap_or_default();
        let mut rows = div().id("played").size_full().overflow_y_scroll().px(px(6.)).pt(px(8.));
        if list.is_empty() {
            rows = rows.child(sub("放过的歌会留在这里"));
        }
        for (i, p) in list.iter().enumerate() {
            let art = self.cov(&p.cover, &p.title, 44., 12., cx);
            let r = row(("pl", i)).child(art).child(pair(p.title.clone(), format!("{}，{}", p.artist, self.by(p)))).child(tint(ic(("lit", i), "lamp", format!("点亮 {} 次", p.lit), c(INK))).cursor_default().children(count(p.lit, RIVER, drawer)));
            rows = rows.child(self.with_pick_menu(r, p, cx));
        }
        div().flex_1().min_h_0().mx(px(-6.)).child(rows)
    }

    fn people_tab(&mut self, drawer: bool, cx: &mut Context<Self>) -> Div {
        if let Some(d) = self.person_view(drawer, cx) {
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

    fn lobby(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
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
            picks = picks.child(sub(if self.seed_busy { "正在找…" } else if searched { "没有找到，换个词试试" } else { "正在取今天的推荐…" }));
        }
        for (i, s) in songs.into_iter().enumerate() {
            let on = chosen.as_ref().is_some_and(|c| c.id == s.id);
            let art = self.cov(&s.cover, &s.name, w, 20., cx);
            let (name, artist) = (s.name.clone(), if s.id == playing { "正在放的".into() } else { s.artist.clone() });
            picks = picks.child(
                div()
                    .id(("seed", i))
                    .role(Role::Button)
                    .aria_label(format!("第一首放《{name}》"))
                    .w(px(w))
                    .flex_none()
                    .cursor_pointer()
                    .child(div().relative().child(art).when(on, |d| d.child(div().absolute().inset_0().rounded(px(20.)).border_4().border_color(c(RIVER)))))
                    .child(div().mt(px(8.)).text_size(px(13.)).font_weight(FontWeight::MEDIUM).truncate().child(name))
                    .child(tiny(artist))
                    .on_click(cx.listener(move |t, _, _, cx| {
                        t.seed = Some(s.clone());
                        cx.notify()
                    })),
            );
        }
        let busy = self.busy.contains("create");
        let joining = self.joining;
        let mut bar = div().flex().gap(px(24.));
        for (label, k) in [("开一间", false), ("进朋友的房间", true)] {
            bar = bar.child(tab(label, label, joining == k, 15.).on_click(cx.listener(move |t, _, _, cx| {
                t.joining = k;
                cx.notify()
            })));
        }
        let ready = match &self.invite_in {
            Some(Ok((i, _))) if joining => Some(i.url()),
            _ => None,
        };
        // 两栏内容一样高，切换时标题不会上下跳
        let mut body = div().flex().flex_col().items_start().gap(px(20.)).min_h(px(w + 230.));
        if joining {
            let note = match &self.invite_in {
                None => div().child(sub("粘贴后会先看看是谁的房间、在放什么，不会直接加入。")),
                Some(Err(e)) => div().child(sub(e.clone())),
                Some(Ok((_, p))) => {
                    let who = if p.who.is_empty() { "朋友" } else { &p.who };
                    let song = if p.song.is_empty() { "房间还开着".to_string() } else { format!("正在放《{}》", p.song) };
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(16.))
                        .child(div().child(h2(format!("{who}邀请你一起听"))).child(sub(song)))
                        .when(fit.phone(), |d| d.child(qr(ready.as_deref().unwrap_or_default(), 200.)))
                        .child(sub("用手机上的网易云音乐扫这个码，登录同一个账号后点加入，这里会自动接上。"))
                        .child(sub("加入房间需要官方客户端的安全校验，这里不能代替。"))
                }
            };
            body = body.child(div().flex().w_full().max_w(px(560.)).child(field(&self.link.clone(), "邀请链接"))).child(note.max_w(px(560.)));
        } else {
            let open = self.open_room;
            let allow = div()
                .id("open-room")
                .role(Role::CheckBox)
                .aria_label("允许陌生人匹配进来")
                .flex()
                .items_center()
                .gap(px(10.))
                .h(px(44.))
                .cursor_pointer()
                .child(check(open))
                .child("允许陌生人匹配进来")
                .on_click(cx.listener(|t, _, _, cx| {
                    t.open_room = !t.open_room;
                    cx.notify()
                }));
            let find = div()
                .flex()
                .w_full()
                .items_center()
                .gap(px(16.))
                .child(field(&self.seed_in.clone(), "搜第一首歌").max_w(px(420.)))
                .when(total > 5, |d| {
                    d.child(txt("seed-next", "换一批").on_click(cx.listener(move |t, _, _, cx| {
                        t.seed_at = if t.seed_at + 5 < total { t.seed_at + 5 } else { 0 };
                        cx.notify()
                    })))
                });
            body = body
                .child(find)
                .child(picks)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(20.))
                        .gap_y(px(8.))
                        .child(btn("create", if busy { "正在开房…" } else if open { "开一间公开房" } else { "开一间私密房" }, Tone::Primary).when(busy || !self.room_checked, |d| d.opacity(0.45)).on_click(cx.listener(|t, _, _, cx| if t.room_checked { t.create_room(cx) })))
                        .child(allow),
                )
                .child(sub(if open { "好友可以用邀请进来，喜欢同类歌的陌生人也可能被匹配进来。" } else { "只有拿到邀请的好友能进来。" }));
        }
        let hint = if joining { "把朋友发来的多人一起听邀请贴在这里。" } else if playing > 0 { "就用正在放的歌开场，也可以换一首或搜一首。开好之前，你的歌会接着放。" } else { "先挑一首歌，它会是房间里的第一首。没有合适的就搜一首。" };
        let col = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().child(h1(if self.room_checked { "想和谁一起听？" } else { "正在看你在不在房间里" })).child(sub(hint)))
            .child(bar)
            .child(body)
            .child(
                div().flex().flex_wrap().items_center().gap_x(px(16.)).child(sub("在官方客户端里加入或匹配到的房间，会自动接上。")).child(txt("recheck", "现在接上").on_click(cx.listener(|t, _, _, cx| {
                    t.find_room(cx);
                    t.tell("正在查看", cx)
                }))),
            );
        let mut line = div().flex().items_center().gap(px(gap));
        if !fit.phone() {
            let s = chosen.unwrap_or_default();
            line = line.child(match &ready {
                Some(url) => div().flex_none().rounded(px(32.)).shadow(shadow(18., 40., 0.22)).child(qr(url, art_w)),
                None => div().flex_none().rounded_full().shadow(shadow(18., 40., 0.22)).child(self.cov(&s.cover, &s.name, art_w, art_w / 2., cx)),
            });
        }
        div().size_full().px(px(fit.pad)).pt(px(28.)).pb(px(if fit.phone() { 144. } else { 120. })).flex().flex_col().justify_center().child(line.child(col)).into_any_element()
    }

    /// 全屏歌词
    pub fn lyrics_page(&mut self, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let (cur, solo) = (self.line(), self.mode == Mode::Solo);
        let n = 5;
        let big = (fit.w * 0.034).clamp(30., 46.);
        let mut words = div().flex().flex_col().gap(px(22.)).max_w(px(720.)).on_scroll(Self::roll(n, cx));
        if self.lines.is_empty() {
            words = words.child(div().text_size(px(26.)).text_color(wt(0.8)).child("还没有取到歌词"));
        }
        for (i, l) in self.lines.iter().enumerate().skip(self.first_line(n)).take(n) {
            let (on, at) = (Some(i) == cur, l.at);
            words = words.child(
                div()
                    .id(("line", i))
                    .when(solo, |d| d.role(Role::Button).aria_label(format!("双击从“{}”开始", l.text)).hover(|s| s.text_color(wt(1.))).on_click(cx.listener(move |t, e: &ClickEvent, _, cx| if e.click_count() == 2 { t.jump(at, cx) })))
                    .text_size(px(if on { big } else { 24. }))
                    .line_height(relative(1.35))
                    .font_weight(if on { FontWeight::BOLD } else { FontWeight::NORMAL })
                    .text_color(if on { c(0xFFE6BF) } else { wt(0.76) })
                    .child(l.text.clone())
                    .when(self.translate && !l.tr.is_empty(), |d| d.child(div().text_size(px(16.)).font_weight(FontWeight::NORMAL).text_color(wt(0.72)).child(l.tr.clone()))),
            );
        }
        let (name, artist) = self.now().map(|s| (s.name.clone(), s.artist.clone())).unwrap_or_default();
        div()
            .size_full()
            .px(px(fit.pad))
            .pt(px(28.))
            .pb(px(if fit.phone() { 144. } else { 120. }))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(16.))
                    .child(btn("back", if self.mode == Mode::Room { "回到房间" } else { "返回" }, Tone::Night).on_click(cx.listener(|t, _, _, cx| t.back(cx))))
                    .child(div().flex_1())
                    .child(div().min_w_0().text_right().child(div().font_weight(FontWeight::BOLD).truncate().child(name)).child(div().text_size(px(12.)).text_color(wt(0.76)).truncate().child(artist))),
            )
            .child(div().flex_1())
            .child(words)
            .child(div().flex_1())
            .into_any_element()
    }

    fn close_dialog(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        cx.notify()
    }

    pub fn dialog(&mut self, kind: Dialog, fit: Fit, cx: &mut Context<Self>) -> Stateful<Div> {
        let title = |s: &str| div().flex_1().text_size(px(20.)).font_weight(FontWeight::BOLD).child(s.to_string());
        let mut box_ = div().occlude().flex().flex_col().gap(px(14.)).bg(c(0xF7FBFC)).shadow(shadow(30., 80., 0.35));
        box_ = if fit.phone() { box_.w_full().px(px(18.)).py(px(22.)).rounded_t(px(32.)) } else { box_.w(px(440.)).p(px(26.)).rounded(px(32.)) };
        let box_ = match kind {
            Dialog::Invite => {
                let mut list = div().id("friends").max_h(px(300.)).overflow_y_scroll().flex().flex_col().gap(px(10.));
                let chats: Vec<_> = self.chats.iter().take(20).cloned().collect();
                if chats.is_empty() {
                    list = list.child(sub("最近没有私信往来，可以复制链接发给朋友。"));
                }
                for (i, f) in chats.into_iter().enumerate() {
                    let face = self.face(&f.avatar, &f.who, 40., cx);
                    let sent = self.busy.contains(&format!("inv{}", f.uid));
                    list = list.child(div().flex().flex_none().items_center().gap(px(12.)).child(face).child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(f.who.clone())).child(btn(("inv", i), if sent { "已发送" } else { "邀请" }, Tone::Soft).when(sent, |d| d.opacity(0.5)).on_click(cx.listener(move |t, _, _, cx| t.invite(&f, cx)))));
                }
                box_.child(div().flex().items_center().child(title("邀请好友")).child(tint(ic("dlg-x", "x", "关闭", c(INK))).on_click(cx.listener(Self::close_dialog)))).child(list).child(btn("copy", "复制邀请链接", Tone::Primary).on_click(cx.listener(|t, _, _, cx| {
                    if let Some(u) = t.room.as_ref().map(|r| r.invite_url(t.api.me)) {
                        cx.write_to_clipboard(ClipboardItem::new_string(u));
                        t.tell("链接已复制", cx)
                    }
                })))
            }
            Dialog::Risk => box_
                .child(title("网易云提示网络环境有风险"))
                .child(sub("继续使用可能让账号被进一步限制，例如要求验证或暂时不能放歌。这次打开程序期间不会再问。"))
                .child(sub("选“先暂停”会停止所有请求 30 分钟。"))
                .child(
                    div().flex().child(
                        div()
                            .id("risk-tick")
                            .role(Role::CheckBox)
                            .aria_label("以后不再提示")
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .h(px(32.))
                            .cursor_pointer()
                            .child(check(self.risk_tick))
                            .child("以后不再提示，直接继续")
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
                        .child(btn("risk-no", "先暂停", Tone::Soft).flex_1().on_click(cx.listener(Self::close_dialog)))
                        .child(btn("risk-yes", "同意并继续", Tone::Primary).flex_1().on_click(cx.listener(|t, _, _, cx| t.agree_risk(cx)))),
                ),
            Dialog::Add => self.add_body(box_, title("加到歌单"), cx),
            Dialog::NewList => self.making_body(box_, title("新建歌单"), cx),
            Dialog::Unlike => {
                let name = self.unlike.as_ref().map(|s| s.name.clone()).unwrap_or_default();
                box_.child(title("取消喜欢？")).child(sub(format!("《{name}》会从“我喜欢的”里移除。"))).child(
                    div().flex().gap(px(12.)).child(btn("unlike-no", "留着", Tone::Soft).flex_1().on_click(cx.listener(Self::close_dialog))).child(btn("unlike-yes", "取消喜欢", Tone::Primary).flex_1().on_click(cx.listener(|t, _, _, cx| {
                        t.dialog = None;
                        if let Some(s) = t.unlike.take() {
                            t.set_like(s, cx)
                        }
                        cx.notify()
                    }))),
                )
            }
            Dialog::Unstar => self.unstar_body(box_, title, cx),
            Dialog::Unfollow => self.unfollow_body(box_, title, cx),
            Dialog::Logout => {
                let who = format!("退出“{}”？", self.my_name());
                self.logout_body(box_, title(&who), cx)
            }
            Dialog::Leave => {
                let mine = self.room.as_ref().map_or(0, |r| r.upcoming().filter(|p| p.by_uid == self.api.me).count());
                let away = self.mode == Mode::Solo;
                let line = if mine > 0 { format!("你推的 {mine} 首歌还在排队。") } else { String::new() };
                let note = if away { format!("{line}离开后，你现在听的不受影响。") } else { format!("也可以先收起来，边逛边听。{line}离开后，房间里的歌会转成你自己的队列接着放。") };
                box_.child(title("要离开这间房吗？"))
                    .child(sub(note))
                    .child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .child(btn("stay", if away { "先留着" } else { "收起，继续听" }, Tone::Primary).flex_1().on_click(cx.listener(move |t, _, _, cx| {
                                t.dialog = None;
                                cx.notify();
                                if !away {
                                    t.go(Page::Home, cx)
                                }
                            })))
                            .child(btn("quit", if self.busy.contains("leave") { "正在离开…" } else { "离开房间" }, Tone::Soft).flex_1().on_click(cx.listener(|t, _, _, cx| t.leave_room(cx)))),
                    )
                    .when(!away, |d| d.child(btn("cancel", "取消", Tone::Plain).on_click(cx.listener(Self::close_dialog))))
            }
        };
        let veil = div().id("dialog").absolute().inset_0().occlude().bg(ca(0x123243, 0.34)).flex().justify_center();
        if fit.phone() { veil.items_end().child(box_) } else { veil.items_center().p(px(16.)).child(box_) }
    }

    /// 搜索框：左边线对齐，头像在右
    pub fn search_box(&mut self, fit: Fit, cx: &mut Context<Self>) -> Div {
        let w = if fit.phone() { fit.inner - 68. } else { 400f32.min(fit.w * 0.44) };
        let full = !self.kw.read(cx).value().is_empty();
        div()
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
            .child(div().flex_1().min_w_0().text_size(px(16.)).child(Input::new(&self.kw).appearance(false).text_size(px(16.)).aria_label("搜索")))
            .when(full, |d| {
                d.child(tint(ic("wipe", "x", "清空搜索词", c(INK))).on_click(cx.listener(|t, _, w, cx| {
                    t.kw.update(cx, |s, cx| {
                        s.set_value("", w, cx);
                        s.focus(w, cx)
                    });
                    t.search(String::new(), cx)
                })))
            })
    }
    pub fn time_left(&self) -> (String, String) {
        (clock(self.position()), clock(self.now().map_or(0, |s| s.ms)))
    }
}

pub fn bubble(text: impl Into<SharedString>, mine: bool) -> Div {
    div().max_w(relative(0.84)).min_w_0().px(px(14.)).py(px(8.)).rounded(px(18.)).bg(if mine { solid() } else { sf(0.84) }).text_color(if mine { wt(1.) } else { c(INK) }).child(text.into())
}
