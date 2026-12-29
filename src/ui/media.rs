//! 聊天里的图片和语音：选图、粘贴、拖入、看大图、录音、收听；以及自定义表情的增删。
use super::{shell::*, widgets::*};
use super::widgets::px;
use crate::core::{
    api::{self, Error},
    audio::Audio,
    media::{LONGEST, Pic, Take},
    room::Sticker,
};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::{prelude::*, *};
use std::{path::PathBuf, sync::Arc};

/// 选好、还没发的图片
pub struct Draft {
    pic: Arc<Pic>,
    art: Arc<Image>,
    /// 发给谁，空表示房间
    to: Option<u64>,
}
#[derive(Default)]
pub struct Kit {
    draft: Option<Draft>,
    take: Option<(Take, u64)>,
    voice: Option<Audio>,
    /// 正在听的那条：消息编号、地址、是否已经响了
    on: Option<(u64, String, bool)>,
    ended: u64,
    pub view: Option<Sticker>,
    /// 整理表情时选中的
    tidy: Option<Vec<String>>,
}

impl Shell {
    // —— 图片 ——

    fn talk_to(&self, room: bool) -> Option<u64> {
        if room { None } else { self.peer.as_ref().map(|p| p.uid) }
    }
    fn image_of(p: &Pic) -> Arc<Image> {
        let f = match p.kind { "png" => ImageFormat::Png, "gif" => ImageFormat::Gif, "webp" => ImageFormat::Webp, _ => ImageFormat::Jpeg };
        Arc::new(Image::from_bytes(f, p.data.clone()))
    }
    fn with_pic(&mut self, get: impl FnOnce() -> Result<Pic, String> + Send + 'static, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Pic, &mut Context<Self>) + 'static) {
        let work = cx.background_executor().spawn(async move { get() });
        self.run(cx, work, |t, r, cx| match r {
            Ok(p) => then(t, p, cx),
            Err(e) => t.tell(e, cx),
        })
    }
    fn set_draft(&mut self, p: Pic, to: Option<u64>, cx: &mut Context<Self>) {
        // 选图时换了人，不放到别人那里
        if self.busy.contains("pic") || to.is_some() && to != self.talk_to(false) {
            return;
        }
        self.media.draft = Some(Draft { art: Self::image_of(&p), pic: Arc::new(p), to });
        self.smiling = false;
        // 占了位置，仍要看得到最新一条
        if to.is_some() { self.dm_scroll.scroll_to_bottom() } else if self.at_chat_end() { self.chat_scroll.scroll_to_bottom() }
        cx.notify()
    }
    fn choose_pic(&mut self, label: &'static str, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Pic, &mut Context<Self>) + 'static) {
        let ask = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(label.into()) });
        self.run(cx, async move { ask.await.ok()?.ok()??.into_iter().next() }, |t, p: Option<PathBuf>, cx| {
            if let Some(p) = p {
                t.with_pic(move || Pic::read(&p), cx, then)
            }
        })
    }
    /// 拖进来或粘贴的文件，只取第一个
    pub(super) fn drop_pic(&mut self, files: &ExternalPaths, room: bool, cx: &mut Context<Self>) {
        let (Some(p), to) = (files.paths().first().cloned(), self.talk_to(room)) else { return };
        self.with_pic(move || Pic::read(&p), cx, move |t, p, cx| t.set_draft(p, to, cx))
    }
    /// 剪贴板里是图片就收下，是文字就照常粘贴
    fn paste(&mut self, item: &ClipboardItem, room: bool, cx: &mut Context<Self>) -> bool {
        let to = self.talk_to(room);
        for e in item.entries() {
            match e {
                ClipboardEntry::Image(i) => {
                    let data = i.bytes.clone();
                    self.with_pic(move || Pic::new(data, "截图"), cx, move |t, p, cx| t.set_draft(p, to, cx));
                    return true;
                }
                ClipboardEntry::ExternalPaths(f) => {
                    self.drop_pic(f, room, cx);
                    return true;
                }
                // 从网页复制的图常常两样都有，文字优先
                ClipboardEntry::String(s) if !s.text().trim().is_empty() => return false,
                _ => {}
            }
        }
        false
    }
    /// 聊天输入框，可以粘贴图片
    pub(super) fn say_field(&self, state: &Entity<InputState>, label: &'static str, room: bool, cx: &mut Context<Self>) -> Div {
        let me = cx.weak_entity();
        div().flex().flex_1().min_w_0().items_center().h(px(46.)).px(px(8.)).rounded_full().bg(sf(0.75)).child(Input::new(state).appearance(false).aria_label(label).on_paste(move |item, _, cx| me.update(cx, |t, cx| t.paste(item, room, cx)).unwrap_or(false)))
    }
    pub(super) fn pic_btn(&self, room: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        tint(ic("pic", "photo", "发图片", c(INK))).on_click(cx.listener(move |t, _, _, cx| {
            let to = t.talk_to(room);
            t.choose_pic("选这张", cx, move |t, p, cx| t.set_draft(p, to, cx))
        }))
    }
    /// 输入框上方待发的图片
    pub(super) fn draft_bar(&self, room: bool, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.media.draft.as_ref().filter(|d| d.to == self.talk_to(room))?;
        let busy = self.busy.contains("pic");
        let kb = d.pic.data.len().div_ceil(1024);
        let size = if kb < 1024 { format!("{kb} KB") } else { format!("{:.1} MB", kb as f32 / 1024.) };
        let note = if busy { "正在发…".into() } else { format!("{}×{}，{size}", d.pic.w, d.pic.h) };
        Some(
            div()
                .flex()
                .flex_none()
                .self_start()
                .w(px(300.))
                .max_w_full()
                .items_center()
                .gap(px(12.))
                .p(px(8.))
                .rounded(px(18.))
                .bg(sf(0.6))
                .child(img(d.art.clone()).size(px(52.)).flex_none().rounded(px(12.)).object_fit(ObjectFit::Cover))
                .child(pair(d.pic.name.clone(), note))
                .when(!busy, |b| {
                    b.child(tint(ic("draft-x", "x", "不发这张", c(INK))).on_click(cx.listener(|t, _, _, cx| {
                        t.media.draft = None;
                        cx.notify()
                    })))
                }),
        )
    }
    pub(super) fn has_draft(&self, room: bool) -> bool {
        self.media.draft.as_ref().is_some_and(|d| d.to == self.talk_to(room))
    }
    pub(super) fn send_draft(&mut self, room: bool, cx: &mut Context<Self>) {
        let Some(d) = self.media.draft.as_ref().filter(|d| d.to == self.talk_to(room)) else { return };
        let (a, pic, to) = (self.api.clone(), d.pic.clone(), d.to);
        let place = self.room.as_ref().map(|r| (r.id.clone(), r.chat_id.clone()));
        if to.is_none() && place.is_none() || !self.busy.insert("pic".into()) {
            return;
        }
        let fut = async move {
            match (to, place) {
                (Some(uid), _) => a.send_pic(uid, &pic).await,
                (None, Some((id, chat))) => a.say_pic(&id, &chat, &pic).await,
                _ => Err(Error::Denied("已经不在房间里了".into())),
            }
        };
        self.run(cx, fut, move |t, r, cx| {
            t.busy.remove("pic");
            match r {
                Ok(()) => t.media.draft = None,
                Err(e) => t.fail(e, cx),
            }
            if to.is_some() { t.load_history(cx) } else if t.room.is_some() { t.refresh_room(cx) }
        });
        cx.notify()
    }

    /// 网上的图片，按比例缩到边长 `side` 以内，不放大
    pub(super) fn photo(&mut self, s: &Sticker, w: f32, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let k = (w / s.w.max(1) as f32).min(h / s.h.max(1) as f32).min(1.);
        // 特别扁或特别长的也留出能点的大小
        let (dw, dh) = ((s.w as f32 * k).max(24.), (s.h as f32 * k).max(24.));
        // 只取几档大小，避免同一张反复下载
        let want = [480., 1000., 1600.].into_iter().find(|n| *n >= dw.max(dh) * 1.5).unwrap_or(1600.);
        let z = (want / s.w.max(s.h).max(1) as f32).min(1.);
        let (pw, ph) = if z < 1. { ((s.w as f32 * z).ceil() as u32, (s.h as f32 * z).ceil() as u32) } else { (0, 0) };
        match self.picture(&s.url, pw, ph, cx) {
            Some(p) => img(p).w(px(dw)).h(px(dh)).flex_none().rounded(px(16.)).object_fit(ObjectFit::Contain).into_any_element(),
            None => div().w(px(dw)).h(px(dh)).flex_none().rounded(px(16.)).bg(ca(RIVER, 0.08)).into_any_element(),
        }
    }
    fn picture(&mut self, url: &str, w: u32, h: u32, cx: &mut Context<Self>) -> Option<PathBuf> {
        let key = format!("{w}x{h}|{url}");
        if let Some(p) = self.covers.get(&key) {
            return p.clone();
        }
        self.covers.insert(key.clone(), None);
        self.run(cx, api::photo(url.to_owned(), w, h), move |t, r, _| {
            if let Ok(p) = r {
                t.covers.insert(key, Some(p));
            }
        });
        None
    }
    /// 聊天里的图片，点开看大图
    pub(super) fn chat_pic(&mut self, id: (&'static str, usize), s: &Sticker, cx: &mut Context<Self>) -> Stateful<Div> {
        let art = if s.id == "0" { self.photo(s, 220., 240., cx) } else { self.sticker_img(s, 110., cx) };
        let s = s.clone();
        div().id(id).role(Role::Button).aria_label(format!("看大图：{}", s.name)).cursor_pointer().hover(|s| s.opacity(0.9)).child(art).on_click(cx.listener(move |t, _, _, cx| {
            t.media.view = Some(s.clone());
            t.dialog = Some(Dialog::Pic);
            cx.notify()
        }))
    }
    pub(super) fn pic_body(&mut self, box_: Div, fit: Fit, cx: &mut Context<Self>) -> Div {
        let Some(s) = self.media.view.clone() else { return box_ };
        let (w, h) = ((fit.w - if fit.phone() { 36. } else { 160. }).min(960.), fit.h - 230.);
        let art = if s.id == "0" { self.photo(&s, w, h, cx) } else { self.sticker_img(&s, 240f32.min(w), cx) };
        let busy = self.busy.contains("keep-sticker");
        let keep = btn("keep", if busy { "正在存…" } else { "存为表情" }, Tone::Soft).when(busy, |d| d.opacity(0.5)).on_click(cx.listener(|t, _, _, cx| t.keep_view(cx)));
        box_.when(!fit.phone(), |d| d.w_auto().min_w(px(320.)))
            .child(div().flex().justify_center().child(art))
            .child(div().flex().items_center().gap(px(12.)).child(keep).child(div().flex_1()).child(tint(ic("pic-x", "x", "关闭", c(INK))).on_click(cx.listener(|t, _, _, cx| {
                t.dialog = None;
                cx.notify()
            }))))
    }

    // —— 自定义表情 ——

    fn keep_view(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.media.view.clone() else { return };
        if !self.busy.insert("keep-sticker".into()) {
            return;
        }
        let a = self.api.clone();
        let fut = async move {
            if s.id != "0" {
                return a.keep_sticker(&s).await;
            }
            // 普通图片没有表情编号，要取原图重新传一次
            let path = api::photo(s.url.clone(), 0, 0).await?;
            let name = s.name.rsplit_once('.').map_or(s.name.as_str(), |x| x.0).to_string();
            let mut p = Pic::read(&path).map_err(Error::Denied)?;
            p.name = name;
            a.add_sticker(&p).await
        };
        self.run(cx, fut, |t, r, cx| t.sticker_kept(r, cx));
        cx.notify()
    }
    fn sticker_kept(&mut self, r: api::Res<()>, cx: &mut Context<Self>) {
        self.busy.remove("keep-sticker");
        match r {
            Ok(()) => {
                if self.dialog == Some(Dialog::Pic) {
                    self.dialog = None
                }
                self.renew_stickers(cx);
                self.tell("已存到我的表情", cx)
            }
            Err(e) => self.fail(e, cx),
        }
    }
    /// 表情面板第一格：从文件添加
    pub(super) fn add_sticker_tile(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let busy = self.busy.contains("keep-sticker");
        let label = if busy { "正在存…" } else { "添加表情" };
        div()
            .id("sticker-add")
            .role(Role::Button)
            .aria_label(label)
            .h(px(68.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(2.))
            .rounded(px(12.))
            .cursor_pointer()
            .hover(|s| s.bg(ca(RIVER, 0.11)))
            .when(busy, |d| d.opacity(0.5))
            .child(icon("plus", 20., c(RIVER)))
            .child(tiny(label))
            .on_click(cx.listener(|t, _, _, cx| {
                if t.busy.contains("keep-sticker") {
                    return;
                }
                t.choose_pic("加成表情", cx, |t, p, cx| {
                    if t.busy.insert("keep-sticker".into()) {
                        let a = t.api.clone();
                        t.run(cx, async move { a.add_sticker(&p).await }, |t, r, cx| t.sticker_kept(r, cx));
                        cx.notify()
                    }
                })
            }))
    }
    pub(super) fn tidying(&self) -> bool {
        self.media.tidy.is_some()
    }
    pub(super) fn stop_tidying(&mut self) {
        self.media.tidy = None
    }
    pub(super) fn picked(&self, s: &Sticker) -> bool {
        self.media.tidy.as_ref().is_some_and(|l| l.contains(&s.id))
    }
    pub(super) fn pick_sticker(&mut self, s: &Sticker, cx: &mut Context<Self>) {
        if let Some(l) = self.media.tidy.as_mut().filter(|_| self.stickers.mine(s)) {
            match l.iter().position(|i| *i == s.id) {
                Some(i) => drop(l.remove(i)),
                None if l.len() < 100 => l.push(s.id.clone()),
                None => {}
            }
            cx.notify()
        }
    }
    /// 图片表情那一栏右边的“整理”
    pub(super) fn tidy_bar(&self, cx: &mut Context<Self>) -> Div {
        let small = |b: Stateful<Div>| b.h(px(36.)).text_size(px(13.));
        let out = div().flex().flex_1().justify_end().gap(px(16.));
        let Some(l) = &self.media.tidy else {
            let any = self.stickers.list.iter().any(|s| self.stickers.mine(s));
            return out.when(any, |d| {
                d.child(small(txt("sticker-tidy", "整理")).on_click(cx.listener(|t, _, _, cx| {
                    t.media.tidy = Some(vec![]);
                    cx.notify()
                })))
            });
        };
        let busy = self.busy.contains("drop-stickers");
        out.when(!l.is_empty(), |d| d.child(small(txt("sticker-drop", if busy { "正在删…".to_string() } else { format!("删除 {} 个", l.len()) })).text_color(c(LOVE)).on_click(cx.listener(|t, _, _, cx| t.drop_picked(cx)))))
            .child(small(txt("sticker-done", "完成")).on_click(cx.listener(|t, _, _, cx| {
                t.stop_tidying();
                cx.notify()
            })))
    }
    fn drop_picked(&mut self, cx: &mut Context<Self>) {
        let Some(l) = self.media.tidy.clone().filter(|l| !l.is_empty()) else { return };
        if !self.busy.insert("drop-stickers".into()) {
            return;
        }
        let a = self.api.clone();
        self.run(cx, async move { (a.drop_stickers(&l).await, l) }, |t, (r, l), cx| {
            t.busy.remove("drop-stickers");
            match r {
                Ok(()) => {
                    t.stickers.list.retain(|s| !l.contains(&s.id));
                    t.stop_tidying();
                    t.tell(format!("删掉了 {} 个表情", l.len()), cx)
                }
                Err(e) => {
                    t.fail(e, cx);
                    t.renew_stickers(cx)
                }
            }
        });
        cx.notify()
    }

    // —— 语音 ——

    /// 音乐该有的音量：录音时静音，听语音时压低
    pub(super) fn soften(&self) -> f32 {
        if self.media.take.is_some() { 0. } else if self.media.on.is_some() { 0.15 } else { 1. }
    }
    fn revolume(&self, cx: &App) {
        self.audio.volume(self.vol.read(cx).value().start() / 100. * self.soften())
    }
    pub(super) fn mic_btn(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        tint(ic("mic", "mic", "录语音", c(INK))).size(px(46.)).on_click(cx.listener(|t, _, _, cx| {
            let Some(uid) = t.talk_to(false) else { return };
            t.hush_voice(cx);
            t.smiling = false;
            t.media.take = Some((Take::start(t.api.offline), uid));
            t.revolume(cx);
            cx.notify()
        }))
    }
    /// 录音时代替整个输入行
    pub(super) fn take_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (take, _) = self.media.take.as_ref()?;
        let ms = take.ms().min(LONGEST);
        let full = ms >= LONGEST;
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .child(tint(ic("take-x", "x", "不要了", c(INK))).size(px(46.)).on_click(cx.listener(|t, _, _, cx| t.drop_take(cx))))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(px(10.))
                        .h(px(46.))
                        .px(px(18.))
                        .rounded_full()
                        .bg(sf(0.75))
                        .child(div().size(px(10.)).flex_none().rounded_full().bg(c(LOVE)).when(full || ms / 500 % 2 == 1, |d| d.opacity(0.35)))
                        .child(div().flex_none().child(crate::core::model::clock(ms)))
                        .child(div().flex_1().min_w_0().truncate().child(sub(if full { "录满一分钟了" } else { "正在录音，音乐先静音" }))),
                )
                .child(ic("take-send", "push", "发送语音", wt(1.)).size(px(46.)).bg(solid()).hover(|s| s.bg(solid_over())).on_click(cx.listener(|t, _, _, cx| t.send_take(cx)))),
        )
    }
    pub(super) fn recording(&self) -> bool {
        self.media.take.is_some()
    }
    pub(super) fn drop_take(&mut self, cx: &mut Context<Self>) {
        if self.media.take.take().is_some() {
            self.revolume(cx);
            cx.notify()
        }
    }
    fn send_take(&mut self, cx: &mut Context<Self>) {
        let Some((take, uid)) = self.media.take.take() else { return };
        self.revolume(cx);
        cx.notify();
        if take.ms() < 800 {
            return self.tell("说得太短了", cx);
        }
        let a = self.api.clone();
        self.tell("正在发语音…", cx);
        self.run(cx, async move { a.send_clip(uid, &take.finish().await.map_err(Error::Denied)?).await }, |t, r, cx| {
            match r {
                Ok(()) => t.toast = None,
                Err(e) => t.fail(e, cx),
            }
            t.load_history(cx)
        })
    }
    pub(super) fn voice_bubble(&self, i: usize, id: u64, url: &str, secs: u64, mine: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.media.on.as_ref().filter(|o| o.0 == id);
        let at = on.filter(|o| o.2).and(self.media.voice.as_ref()).map_or(0, |v| v.position() / 1000);
        let ink = if mine { wt(1.) } else { c(INK) };
        let url = url.to_string();
        let left = if secs == 0 { String::new() } else { format!("{}″", secs.saturating_sub(at)) };
        div()
            .h(px(37.))
            .px(px(14.))
            .rounded(px(18.))
            .bg(if mine { solid() } else { sf(0.84) })
            .text_color(ink)
            .id(("voice", i))
            .role(Role::Button)
            .aria_label(if on.is_some() { "停下语音".to_string() } else { format!("听语音，{secs} 秒") })
            .flex()
            .items_center()
            .gap(px(10.))
            // 越长的气泡越宽
            .w(px(92. + secs.min(60) as f32 * 2.))
            .cursor_pointer()
            .hover(|s| s.opacity(0.9))
            .child(icon(if on.is_some() { "pause" } else { "play" }, 18., ink))
            .child(div().flex_1())
            .child(left)
            .on_click(cx.listener(move |t, _, _, cx| t.hear(id, url.clone(), cx)))
    }
    fn hear(&mut self, id: u64, url: String, cx: &mut Context<Self>) {
        let same = self.media.on.as_ref().is_some_and(|o| o.0 == id);
        self.hush_voice(cx);
        if same || self.media.take.is_some() {
            return;
        }
        self.media.on = Some((id, url.clone(), false));
        self.revolume(cx);
        self.run(cx, api::voice(url), move |t, r, cx| {
            if !t.media.on.as_ref().is_some_and(|o| o.0 == id && !o.2) {
                return;
            }
            match r {
                Ok(file) => {
                    let v = t.media.voice.get_or_insert_with(|| Audio::new(t.api.offline));
                    t.media.ended = v.ended();
                    v.volume((t.vol.read(cx).value().start() / 100.).max(0.3));
                    v.load(file, 0, true);
                    if let Some(o) = &mut t.media.on {
                        o.2 = true
                    }
                }
                Err(e) => {
                    t.hush_voice(cx);
                    t.fail(e, cx)
                }
            }
        });
        cx.notify()
    }
    pub(super) fn hush_voice(&mut self, cx: &mut Context<Self>) {
        if self.media.on.take().is_some() {
            if let Some(v) = &self.media.voice {
                v.stop()
            }
            self.revolume(cx);
            cx.notify()
        }
    }
    /// 每四分之一秒看一次：听完了没有，人还在不在这个对话里
    pub(super) fn voice_tick(&mut self, cx: &mut Context<Self>) {
        let here = self.talk_to(false).filter(|_| self.page == Page::Messages);
        if let Some((take, uid)) = &mut self.media.take {
            if here != Some(*uid) {
                return self.drop_take(cx);
            }
            if let Some(e) = take.broken() {
                self.drop_take(cx);
                return self.tell(e, cx);
            }
            cx.notify()
        }
        let Some((id, _, started)) = self.media.on.clone() else { return };
        let gone = here.is_none() || !self.history.iter().any(|m| m.id == id);
        let (ended, failed) = self.media.voice.as_ref().filter(|_| started).map_or((false, false), |v| (v.ended() != self.media.ended, v.failed()));
        if gone || ended || failed {
            self.hush_voice(cx);
            if failed {
                self.tell("这条语音放不出来", cx)
            }
        }
        cx.notify()
    }

    /// 拖文件到聊天里时，整块亮一下
    pub(super) fn pic_drop(&self, d: Div, room: bool, cx: &mut Context<Self>) -> Div {
        d.drag_over::<ExternalPaths>(|s, _, _, _| s.bg(ca(RIVER, 0.1)).rounded(gpui_kit::px(18.))).on_drop(cx.listener(move |t, f: &ExternalPaths, _, cx| t.drop_pic(f, room, cx)))
    }
}

#[cfg(feature = "shot")]
impl Shell {
    /// 演示：不联网，用画出来的图当图片和表情
    pub(super) fn demo_pics(&mut self, draft: bool, cx: &mut Context<Self>) {
        let dir = std::env::temp_dir().join("mp-demo-pics");
        let _ = std::fs::create_dir_all(&dir);
        let draw = |name: &str, w: u32, h: u32, k: u32| {
            let p = dir.join(name);
            let _ = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(60 + k * 37 + x * 120 / w) as u8, (110 + y * 90 / h) as u8, (150 + k * 20 - x * 60 / w) as u8])).save(&p);
            p
        };
        let base = "https://p1.music.126.net/demo/";
        for i in 0..5 {
            self.covers.insert(format!("240|{base}s{i}.png"), Some(draw(&format!("s{i}.png"), 160, 160, i)));
        }
        let photo = draw("photo.png", 1200, 800, 1);
        for k in ["480x320", "1000x667", "0x0"] {
            self.covers.insert(format!("{k}|{base}photo.png"), Some(photo.clone()));
        }
        if draft {
            let to = self.talk_to(self.page == Page::Room);
            self.with_pic(move || Pic::read(&photo), cx, move |t, p, cx| t.set_draft(p, to, cx))
        }
    }
}
