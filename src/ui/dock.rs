//! 悬浮坞：全程序唯一的“玻璃”。左边导航，右边正在播放。
use crate::core::tongue::tr;
use crate::tf;
use super::{handy::Origin, shell::*, widgets::*};
use super::widgets::px;
use crate::core::{api::Op, model::clock};
use gpui_kit::component::slider::Slider;
use gpui_kit::{prelude::*, *};

impl Shell {
    pub fn dock(&mut self, fit: Fit, dark: bool, cx: &mut Context<Self>) -> Div {
        let fg = if dark { wt(1.) } else { c(INK) };
        let blue = if dark { c(0xD3E4EB) } else { c(RIVER) };
        let over = if dark { wt(0.14) } else { wt(0.7) };
        let unread: u64 = self.chats.iter().filter(|c| c.official.is_none()).map(|c| c.unread).sum();
        let items = [(Page::Room, "room", tr("围坐")), (Page::Home, "home", tr("发现")), (Page::Search, "search", tr("搜索")), (Page::Library, "user", tr("我的")), (Page::Messages, "talk", tr("私信")), (Page::Settings, "gear", tr("设置与账号"))];
        let here = match self.page {
            Page::Lyrics if self.mode == Mode::Room => Page::Room,
            Page::Player | Page::Lyrics => Page::Library,
            Page::Square => Page::Home,
            Page::List | Page::User => self.trail.iter().rev().copied().find(|p| items.iter().any(|i| i.0 == *p)).unwrap_or(Page::Home),
            p => p,
        };
        let mut nav = div().flex().items_center().gap(px(2.)).when(fit.phone(), |d| d.w_full().justify_between());
        for (page, name, label) in items {
            let on = page == here;
            let mut b = ic(name, name, label, blue).size(px(46.)).hover(move |s| s.bg(over));
            if on {
                b = b.bg(if dark { wt(0.18) } else { ca(RIVER, 0.16) });
            }
            if page == Page::Messages && unread > 0 && !on {
                b = b.child(div().absolute().right(px(1.)).top(px(1.)).min_w(px(18.)).px(px(4.)).rounded(px(9.)).bg(c(LAMP)).text_color(c(LAMP_INK)).text_size(px(12.)).line_height(px(18.)).text_center().child(if unread > 99 { "99+".into() } else { unread.to_string() }));
            }
            nav = nav.child(b.on_click(cx.listener(move |t, _, _, cx| if page == Page::Room { t.see_room(cx) } else { t.go(page, cx) })));
        }

        let solo = self.mode == Mode::Solo;
        let song = self.now().cloned();
        let (pos, total) = (self.position(), song.as_ref().map_or(0, |s| s.ms));
        let title = song.as_ref().map_or(if self.room.is_some() { tr("房间里还没有歌") } else { tr("还没有在放的歌") }.to_string(), |s| s.name.clone());
        let note = match &song {
            None => tr("挑一首，或开一间房").to_string(),
            Some(_) if self.loading => tr("正在取歌…").into(),
            Some(s) if solo => format!("{} / {}", clock(pos), clock(s.ms)),
            Some(_) if !self.playing => tr("静音中，房间还在继续").into(),
            Some(_) => tf!("{} / {}，已同步", clock(pos), clock(total)),
        };
        let mut play = div().flex().items_center().gap(px(10.)).min_w_0();
        if solo && fit.w >= 800. {
            play = play.child(ic("prev", "prev", tr("上一首"), fg).size(px(46.)).hover(move |s| s.bg(over)).on_click(cx.listener(|t, _, _, cx| t.step(-1, cx))));
        }
        let say = match (solo, self.playing) {
            (true, true) => tr("暂停"),
            (true, false) => tr("播放"),
            (false, true) => tr("只暂停我的声音"),
            (false, false) => tr("听房间的声音"),
        };
        // 有歌时封面垫在底下，盖一层暗色，图标在浅色封面上也看得清
        let art = song.as_ref().map(|s| self.cov(&s.cover, &s.name, 46., 23., cx));
        let (ink, base, lift) = if art.is_some() { (wt(1.), hsla(0., 0., 0., 0.45), hsla(0., 0., 0., 0.58)) } else if dark { (raw(INK), wt(1.), wt(0.9)) } else { (wt(1.), solid(), solid_over()) };
        let main = ic("play", if self.playing && song.is_some() { "pause" } else { "play" }, say, ink).size(px(46.)).bg(base).hover(move |s| s.bg(lift));
        let mut disc = div().relative().flex_none().size(px(46.)).children(art.map(|a| div().absolute().inset_0().child(a)));
        if dark && total > 0 {
            disc = disc.child(div().absolute().inset(px(-4.)).child(ring(pos as f32 / total as f32, 3., wt(0.3), c(LAMP))));
        }
        play = play.child(disc.child(main.on_click(cx.listener(|t, _, _, cx| t.toggle(cx)))));
        if solo || song.is_some() {
            play = play.child(ic("next", "next", self.onward_label(), fg).size(px(46.)).hover(move |s| s.bg(over)).on_click(cx.listener(|t, _, _, cx| t.onward(cx))));
        }
        let name = div()
                .id("now")
                .role(Role::Button)
                .aria_label(tr("正在播放"))
                .when_else(fit.phone(), |d| d.flex_1(), |d| d.w(px((fit.w - if solo { 525. } else { 581. }).clamp(60., 156.))))
                .min_w_0()
                .cursor_pointer()
                .text_color(fg)
                .on_click(cx.listener(|t, _, _, cx| if t.mode == Mode::Solo { t.go(Page::Player, cx) } else { t.go(Page::Room, cx) }))
                .child(div().font_weight(FontWeight::BOLD).truncate().child(title))
                .child(div().text_size(px(12.)).text_color(if dark { c(0xD3E1E7) } else { c(SUB) }).truncate().child(note));
        // 正在放的歌也能点右键
        play = play.child(match &song {
            Some(s) => self.with_menu(name, s.clone(), Origin::One, cx),
            None => name,
        });
        if solo {
            if self.room.is_some() {
                let b = if !fit.phone() && fit.w < 720. { ic("live", "room", tr("回到现场"), c(LAMP_INK)).size(px(46.)).bg(c(LAMP)).hover(|s| s.bg(c(0xF4B880))) } else { btn("live", tr("回到现场"), Tone::Lamp) };
                play = play.child(b.on_click(cx.listener(|t, _, _, cx| t.to_room(cx))));
            }
        } else if let Some(s) = &song {
            let one = s.clone();
            let on = self.likes.contains(&s.id);
            let love = if dark { c(0xF2917A) } else { c(LOVE) };
            play = play.child(ic("like", if on { "heart*" } else { "heart" }, if on { tr("取消喜欢") } else { tr("喜欢") }, if on { love } else { fg }).size(px(46.)).hover(move |s| s.bg(over)).on_click(cx.listener(move |t, _, _, cx| t.like(&one, cx))));
            let (lit, mine) = self.room.as_ref().and_then(|r| r.now.as_ref()).map_or((0, false), |n| (n.lit, self.lit.contains(&n.biz_id)));
            // 和红心一样没有底，点过赞的图标是实心暖色
            let mark = if !mine { fg } else if dark { c(LAMP) } else { raw(0x8A4A12) };
            play = play.child(
                ic("thumb", if mine { "thumb-on*" } else { "thumb" }, if mine { tf!("你点过赞，共 {} 个", lit) } else { tf!("给这首歌点赞，已有 {} 个", lit) }, mark)
                    .size(px(46.))
                    .hover(move |s| s.bg(over))
                    .when(lit > 0, |d| d.child(div().absolute().right(px(1.)).top(px(1.)).min_w(px(18.)).px(px(4.)).rounded(px(9.)).bg(if dark { wt(1.) } else { c(INK) }).text_color(if dark { raw(INK) } else { wt(1.) }).text_size(px(12.)).line_height(px(18.)).font_weight(FontWeight::BOLD).text_center().child(short(lit))))
                    .on_click(cx.listener(|t, _, _, cx| t.on_current(Op::Light, cx))),
            );
        }
        if fit.full() {
            play = play.child(div().flex().items_center().gap(px(8.)).h(px(46.)).pr(px(8.)).on_scroll(Self::vol_wheel(false, cx)).child(icon("vol", 20., blue)).child(div().w(px(76.)).child(Slider::new(&self.vol).accessibility_label(tr("我的音量")).when(dark, |s| s.bg(c(LAMP))))));
        } else if fit.w >= 860. {
            // 放不下滑块时收成按钮，点开调音量
            let open = self.vol_open;
            let pop = open.then(|| div().absolute().right(px(0.)).bottom(px(66.)).occlude().on_scroll(Self::vol_wheel(true, cx)).px(px(20.)).h(px(46.)).flex().items_center().rounded_full().bg(c(0xF7FBFC)).shadow(shadow(10., 28., 0.28)).child(div().w(px(140.)).child(Slider::new(&self.vol).accessibility_label(tr("我的音量")).when(dark, |s| s.bg(c(LAMP))))));
            play = play.child(
                div()
                    .id("vol-box")
                    .on_scroll(Self::vol_wheel(true, cx))
                    .relative()
                    .flex_none()
                    .when(open, |d| d.on_mouse_down_out(cx.listener(|t, _, _, cx| {
                        t.vol_open = false;
                        cx.notify()
                    })))
                    .child(ic("vol", "vol", tr("音量"), blue).size(px(46.)).hover(move |s| s.bg(over)).on_click(cx.listener(|t, _, _, cx| {
                        t.vol_open = !t.vol_open;
                        cx.notify()
                    })))
                    .children(pop),
            );
        }

        let glass = div()
            .occlude()
            .flex()
            .p(px(10.))
            .bg(if dark { ca(0x16394A, 0.92) } else { ca(0xF3F8FA, 0.95) })
            .border_1()
            .border_color(if dark { wt(0.2) } else { wt(0.9) })
            .shadow(shadow(18., 44., if dark { 0.4 } else { 0.2 }));
        if fit.phone() {
            div().absolute().left(px(10.)).right(px(10.)).bottom(px(10.)).child(glass.flex_col().gap(px(6.)).rounded(px(34.)).child(play).child(nav))
        } else {
            let line = div().w(px(1.)).h(px(28.)).flex_none().bg(if dark { wt(0.22) } else { ca(INK, 0.18) });
            div().absolute().left_0().right_0().bottom(px(22.)).flex().justify_center().child(glass.items_center().gap(px(14.)).rounded_full().child(nav).child(line).child(play))
        }
    }
}
