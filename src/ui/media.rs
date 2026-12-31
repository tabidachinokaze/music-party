//! 聊天里的图片和语音：选图、粘贴、拖入、看大图、录音、收听；以及自定义表情的增删。
use crate::core::tongue::tr;
use crate::tf;
use super::{look, shell::*, widgets::*};
use super::widgets::px;
use crate::core::{
    api::{self, Error},
    audio::Audio,
    flow::Track,
    media::{Kept, LONGEST, Pic, Take, bars, loudness, motion},
    room::Sticker,
};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::{prelude::*, *};
use std::{collections::HashMap, path::PathBuf, sync::Arc, time::{Duration, Instant}};

/// 选好、还没发的图片
pub struct Draft {
    pic: Arc<Pic>,
    art: Arc<Image>,
    /// 发给谁，空表示房间
    to: Option<u64>,
}
/// 解好的动图；`art` 为空表示还在取，或者并不会动
struct Gif {
    art: Option<Reel>,
    size: usize,
    used: Instant,
}
/// 一帧一张，自己按时间换。界面库自带的逐帧播放在系统关了动画效果、或窗口不在前台时会停住
struct Reel {
    frames: Vec<Arc<RenderImage>>,
    /// 每帧放完的时刻，从头算起
    ends: Vec<Duration>,
    start: Instant,
}
impl Reel {
    fn new(frames: Vec<image::Frame>) -> Self {
        let mut at = Duration::ZERO;
        let ends = frames
            .iter()
            .map(|f| {
                at += Duration::from(f.delay());
                at
            })
            .collect();
        Self { frames: frames.into_iter().map(|f| Arc::new(RenderImage::new(vec![f]))).collect(), ends, start: Instant::now() }
    }
}
/// 过了 `at` 该放第几帧，还要多久换下一帧
fn frame_at(ends: &[Duration], at: Duration) -> (usize, Duration) {
    let all = ends.last().map_or(1, |d| d.as_millis().max(1));
    let at = Duration::from_millis((at.as_millis() % all) as u64);
    let i = ends.partition_point(|e| *e <= at).min(ends.len().saturating_sub(1));
    (i, ends.get(i).map_or(Duration::ZERO, |e| e.saturating_sub(at)))
}
/// 试听自己刚录的那段时，代替消息编号
const MINE: u64 = 0;

#[derive(Default)]
pub struct Kit {
    /// 录好还没发的，和要发给谁
    kept: Option<(Kept, u64)>,
    gifs: HashMap<(String, u32), Gif>,
    /// 最近一次要换帧的时刻
    turn: Option<Instant>,
    /// 听到或看到过的语音，按地址记波形；空表示还在取
    waves: HashMap<String, Option<Arc<Vec<f32>>>>,
    /// 表情面板的滚动位置
    pub grid: ScrollHandle,
    draft: Option<Draft>,
    take: Option<(Take, u64)>,
    pub(super) voice: Option<Audio>,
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
                    self.with_pic(move || Pic::new(data, tr("截图")), cx, move |t, p, cx| t.set_draft(p, to, cx));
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
        tint(ic("pic", "photo", tr("发图片"), c(INK))).on_click(cx.listener(move |t, _, _, cx| {
            let to = t.talk_to(room);
            t.choose_pic(tr("选这张"), cx, move |t, p, cx| t.set_draft(p, to, cx))
        }))
    }
    /// 输入框上方待发的图片
    pub(super) fn draft_bar(&self, room: bool, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.media.draft.as_ref().filter(|d| d.to == self.talk_to(room))?;
        let busy = self.busy.contains("pic");
        let kb = d.pic.data.len().div_ceil(1024);
        let size = if kb < 1024 { format!("{kb} KB") } else { format!("{:.1} MB", kb as f32 / 1024.) };
        let note = if busy { tr("正在发…").into() } else { tf!("{}×{}，{}", d.pic.w, d.pic.h, size) };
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
                    b.child(tint(ic("draft-x", "x", tr("不发这张"), c(INK))).on_click(cx.listener(|t, _, _, cx| {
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
                _ => Err(Error::Denied(tr("已经不在房间里了").into())),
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

    /// 网上的图片，按比例放进 `w`×`h`。`grow` 允许放大；`live` 时动图会动
    pub(super) fn photo(&mut self, s: &Sticker, (w, h): (f32, f32), grow: bool, live: bool, cx: &mut Context<Self>) -> AnyElement {
        let k = (w / s.w.max(1) as f32).min(h / s.h.max(1) as f32);
        let k = if grow { k } else { k.min(1.) };
        // 特别扁或特别长的也留出能点的大小
        let (dw, dh) = ((s.w as f32 * k).max(24.), (s.h as f32 * k).max(24.));
        // 只取几档大小，避免同一张反复下载
        let want = [240., 480., 1000., 1600.].into_iter().find(|n| *n >= dw.max(dh) * 1.5).unwrap_or(1600.);
        let radius = px(if dw.max(dh) > 120. { 16. } else { 10. });
        if let Some(m) = if live { self.gif_of(s, want as u32, cx) } else { None } {
            // 比例写明，图本身和声明的不一致时也不会撑开画框
            return img(m).w(px(dw)).h(px(dh)).aspect_ratio(dw / dh).flex_none().rounded(radius).object_fit(ObjectFit::Contain).into_any_element();
        }
        let z = want / s.w.max(s.h).max(1) as f32;
        let (pw, ph) = if z < 1. { ((s.w as f32 * z).ceil() as u32, (s.h as f32 * z).ceil() as u32) } else { (0, 0) };
        match self.picture(&s.url, pw, ph, cx) {
            Some(p) => img(p).w(px(dw)).h(px(dh)).aspect_ratio(dw / dh).flex_none().rounded(radius).object_fit(ObjectFit::Contain).into_any_element(),
            None => div().w(px(dw)).h(px(dh)).flex_none().rounded(radius).bg(ca(RIVER, 0.08)).into_any_element(),
        }
    }
    /// 解好的动图。没解好或不是动图时为空，先看静止的
    fn gif_of(&mut self, s: &Sticker, side: u32, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        let kind = s.format.to_lowercase();
        if !kind.contains("gif") && !kind.contains("webp") {
            return None;
        }
        let key = (s.url.clone(), side);
        if let Some(g) = self.media.gifs.get_mut(&key) {
            g.used = Instant::now();
            let r = g.art.as_ref()?;
            let (i, wait) = frame_at(&r.ends, r.start.elapsed());
            let art = r.frames.get(i).cloned();
            self.turn_at(Instant::now() + wait, cx);
            return art;
        }
        self.media.gifs.insert(key.clone(), Gif { art: None, size: 0, used: Instant::now() });
        let (url, back) = (s.url.clone(), cx.background_executor().clone());
        let fut = async move {
            let path = api::photo(url, 0, 0).await.ok()?;
            back.spawn(async move { motion(&Pic::read(&path).ok()?, side, 24 << 20) }).await
        };
        self.run(cx, fut, move |t, r, cx| {
            let Some(frames) = r else { return };
            if let Some(g) = t.media.gifs.get_mut(&key) {
                g.size = frames.iter().map(|f| f.buffer().len()).sum();
                g.art = Some(Reel::new(frames))
            }
            t.trim_gifs(200 << 20, cx)
        });
        None
    }
    /// 到时候重画一次。没有动图露面就不会再排
    fn turn_at(&mut self, at: Instant, cx: &mut Context<Self>) {
        // 几张动图凑在一起换，最快每秒 30 次
        let at = at.max(Instant::now() + Duration::from_millis(33));
        if self.media.turn.is_some_and(|t| t <= at) {
            return;
        }
        self.media.turn = Some(at);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(at.saturating_duration_since(Instant::now())).await;
            this.update(cx, |t, cx| {
                if t.media.turn == Some(at) {
                    t.media.turn = None;
                    cx.notify()
                }
            })
            .ok();
        })
        .detach();
    }
    /// 动图占得太多时，放掉最久没露面的
    fn trim_gifs(&mut self, room: usize, cx: &mut Context<Self>) {
        let mut total: usize = self.media.gifs.values().map(|g| g.size).sum();
        while total > room {
            let old = self.media.gifs.iter().filter(|(_, g)| g.art.is_some() && (room == 0 || g.used.elapsed().as_secs() > 1)).min_by_key(|(_, g)| g.used).map(|(k, _)| k.clone());
            let Some(g) = old.and_then(|k| self.media.gifs.remove(&k)) else { break };
            total -= g.size;
            for a in g.art.into_iter().flat_map(|r| r.frames) {
                cx.drop_image(a, None)
            }
        }
    }
    /// 换账号时全部放下
    pub(super) fn drop_media(&mut self, cx: &mut Context<Self>) {
        self.hush_voice(cx);
        self.drop_take(cx);
        self.trim_gifs(0, cx);
        self.media = Kit::default()
    }
    /// 滚动区里的第几个子元素看得见吗；还没量过的当看得见
    pub(super) fn in_sight(scroll: &ScrollHandle, i: usize) -> bool {
        let (v, y) = (scroll.bounds(), scroll.offset().y);
        scroll.bounds_for_item(i).is_none_or(|b| b.bottom() + y > v.top() && b.top() + y < v.bottom())
    }
    /// 表情面板第几行看得见吗
    pub(super) fn row_in_sight(&self, row: usize) -> bool {
        let (y, h, one) = (f32::from(self.media.grid.offset().y), f32::from(self.media.grid.bounds().size.height), 74. * look::zoom());
        let top = row as f32 * one + y;
        h <= 0. && row < 4 || top < h && top + one > 0.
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
    pub(super) fn chat_pic(&mut self, id: (&'static str, usize), s: &Sticker, live: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let art = if s.id == "0" { self.photo(s, (220., 240.), false, live, cx) } else { self.sticker_img(s, 110., live, cx) };
        let (s, one) = (s.clone(), s.clone());
        div().id(id).role(Role::Button).on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            t.menu = Some(super::handy::Menu::pic(e.position, one.clone()));
            cx.notify()
        })).aria_label(tf!("看大图：{}", s.name)).cursor_pointer().hover(|s| s.opacity(0.9)).child(art).on_click(cx.listener(move |t, _, _, cx| {
            t.media.view = Some(s.clone());
            t.dialog = Some(Dialog::Pic);
            cx.notify()
        }))
    }
    pub(super) fn pic_body(&mut self, box_: Div, fit: Fit, cx: &mut Context<Self>) -> Div {
        let Some(s) = self.media.view.clone() else { return box_ };
        let (w, h) = ((fit.w - if fit.phone() { 36. } else { 160. }).min(960.), fit.h - 230.);
        let art = if s.id == "0" { self.photo(&s, (w, h), false, true, cx) } else { self.sticker_img(&s, 240f32.min(w), true, cx) };
        let busy = self.busy.contains("keep-sticker");
        let keep = btn("keep", if busy { tr("正在存…") } else { tr("收藏表情") }, Tone::Soft).when(busy, |d| d.opacity(0.5)).on_click(cx.listener(|t, _, _, cx| t.keep_view(cx)));
        box_.when(!fit.phone(), |d| d.w_auto().min_w(px(320.)))
            .child(div().flex().justify_center().child(art))
            .child(div().flex().items_center().gap(px(12.)).child(keep).child(div().flex_1()).child(tint(ic("pic-x", "x", tr("关闭"), c(INK))).on_click(cx.listener(|t, _, _, cx| {
                t.dialog = None;
                cx.notify()
            }))))
    }

    // —— 自定义表情 ——

    fn keep_view(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.media.view.clone() {
            self.keep_pic(s, cx)
        }
    }
    /// 原图放进剪贴板，动图也会动
    pub(super) fn copy_pic(&mut self, s: Sticker, cx: &mut Context<Self>) {
        let (back, demo) = (cx.background_executor().clone(), self.api.offline);
        let fut = async move {
            // 演示数据不动用户的剪贴板
            if demo {
                return Ok(());
            }
            let path = api::photo(s.url.clone(), 0, 0).await.map_err(|_| tr("没有取到这张图片，再试一次").to_string())?;
            back.spawn(async move {
                let mut p = Pic::read(&path)?;
                p.name = s.name.rsplit_once('.').map_or(s.name.as_str(), |x| x.0).to_string();
                if p.name.trim().is_empty() { p.name = tr("表情").into() }
                crate::core::clip::picture(&p)
            }).await
        };
        self.run(cx, fut, |t, r, cx| t.tell(r.map_or_else(|e| e, |_| tr("已复制").into()), cx))
    }
    pub(super) fn keep_pic(&mut self, s: Sticker, cx: &mut Context<Self>) {
        if !self.busy.insert("keep-sticker".into()) {
            return self.tell(tr("上一个还没存好，等一下再试"), cx);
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
                self.tell(tr("已存到我的表情"), cx)
            }
            Err(e) => self.fail(e, cx),
        }
    }
    /// 表情面板第一格：从文件添加
    pub(super) fn add_sticker_tile(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let busy = self.busy.contains("keep-sticker");
        let label = if busy { tr("正在存…") } else { tr("添加表情") };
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
                t.choose_pic(tr("加成表情"), cx, |t, p, cx| {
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
                d.child(small(txt("sticker-tidy", tr("整理"))).on_click(cx.listener(|t, _, _, cx| {
                    t.media.tidy = Some(vec![]);
                    cx.notify()
                })))
            });
        };
        let busy = self.busy.contains("drop-stickers");
        out.when(!l.is_empty(), |d| d.child(small(txt("sticker-drop", if busy { tr("正在删…").to_string() } else { tf!("删除 {} 个", l.len()) })).text_color(c(LOVE)).on_click(cx.listener(|t, _, _, cx| t.drop_picked(cx)))))
            .child(small(txt("sticker-done", tr("完成"))).on_click(cx.listener(|t, _, _, cx| {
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
                    t.tell(tf!("删掉了 {} 个表情", l.len()), cx)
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
    pub(super) fn revolume(&self, cx: &App) {
        self.audio.volume(self.loudness(self.vol.read(cx).value().start()))
    }
    pub(super) fn mic_btn(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        tint(ic("mic", "mic", tr("录语音"), c(INK))).size(px(46.)).on_click(cx.listener(|t, _, _, cx| {
            let Some(uid) = t.talk_to(false) else { return };
            t.hush_voice(cx);
            t.smiling = false;
            t.media.kept = None;
            t.media.take = Some((Take::start(t.api.offline), uid));
            t.revolume(cx);
            cx.notify()
        }))
    }
    /// 录音和试听时代替整个输入行
    pub(super) fn take_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let pill = div().flex().flex_1().min_w_0().items_center().gap(px(10.)).h(px(46.)).rounded_full().bg(sf(0.75));
        let row = div().flex().flex_none().items_center().gap(px(8.));
        let main = |b: Stateful<Div>| b.size(px(46.)).bg(solid()).hover(|s| s.bg(solid_over()));
        if let Some((take, _)) = &self.media.take {
            let ms = take.ms().min(LONGEST);
            let pill = pill
                .px(px(18.))
                .child(div().size(px(10.)).flex_none().rounded_full().bg(c(LOVE)).when(ms / 500 % 2 == 1, |d| d.opacity(0.35)))
                .child(div().flex_none().child(crate::core::model::clock(ms)))
                .child(wide_wave(take.loud(400), None, c(RIVER)));
            return Some(
                row.child(tint(ic("take-x", "x", tr("不要了"), c(INK))).size(px(46.)).on_click(cx.listener(|t, _, _, cx| t.drop_take(cx))))
                    .child(pill)
                    .child(main(ic("take-stop", "stop", tr("录好了，先听听"), wt(1.))).on_click(cx.listener(|t, _, _, cx| t.stop_take(cx)))),
            );
        }
        let (kept, _) = self.media.kept.as_ref().filter(|k| Some(k.1) == self.talk_to(false))?;
        let busy = self.busy.contains("clip");
        let on = self.media.on.as_ref().is_some_and(|o| o.0 == MINE);
        let ms = if on { self.media.voice.as_ref().map_or(0, |v| v.position()).min(kept.clip.ms) } else { 0 };
        let done = if on { ms as f32 / kept.clip.ms.max(1) as f32 } else { 1. };
        let note = if busy { tr("正在发…").to_string() } else { crate::core::model::clock(if on { ms } else { kept.clip.ms }) };
        let pill = pill
            .pl(px(3.))
            .pr(px(18.))
            .child(tint(ic("take-play", if on { "pause" } else { "play" }, if on { tr("停下") } else { tr("试听") }, c(INK))).on_click(cx.listener(|t, _, _, cx| t.try_take(cx))))
            .child(wide_wave(kept.loud.clone(), Some(done), c(RIVER)))
            .child(div().flex_none().min_w(px(34.)).text_right().child(note));
        Some(
            row.child(tint(ic("take-x", "x", tr("不要了"), c(INK))).size(px(46.)).when(busy, |b| b.opacity(0.4)).on_click(cx.listener(|t, _, _, cx| t.drop_kept(cx))))
                .child(pill)
                .child(main(ic("take-send", "push", tr("发送语音"), wt(1.))).when(busy, |b| b.opacity(0.5)).on_click(cx.listener(|t, _, _, cx| t.send_take(cx)))),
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
    /// 录完了，留下来等试听
    fn stop_take(&mut self, cx: &mut Context<Self>) {
        let Some((take, uid)) = self.media.take.take() else { return };
        self.revolume(cx);
        cx.notify();
        if take.ms() < 800 {
            return self.tell(tr("说得太短了"), cx);
        }
        let loud = take.loud(usize::MAX);
        let fut = async move { Kept::new(take.finish().await?, loud).map_err(|_| tr("录音存不下来").to_string()) };
        self.run(cx, fut, move |t, r, cx| match r {
            Ok(k) if t.media.take.is_none() => t.media.kept = Some((k, uid)),
            Ok(_) => {}
            Err(e) => t.tell(e, cx),
        })
    }
    fn try_take(&mut self, cx: &mut Context<Self>) {
        let on = self.media.on.as_ref().is_some_and(|o| o.0 == MINE);
        self.hush_voice(cx);
        let Some(file) = self.media.kept.as_ref().map(|k| k.0.file.clone()).filter(|_| !on) else { return };
        self.media.on = Some((MINE, String::new(), false));
        self.revolume(cx);
        self.play_voice(file, cx);
        cx.notify()
    }
    fn drop_kept(&mut self, cx: &mut Context<Self>) {
        if self.busy.contains("clip") {
            return;
        }
        self.hush_voice(cx);
        self.media.kept = None;
        cx.notify()
    }
    fn send_take(&mut self, cx: &mut Context<Self>) {
        let Some((clip, uid)) = self.media.kept.as_ref().map(|k| (k.0.clip.clone(), k.1)) else { return };
        if !self.busy.insert("clip".into()) {
            return;
        }
        self.hush_voice(cx);
        let a = self.api.clone();
        self.run(cx, async move { a.send_clip(uid, &clip).await }, |t, r, cx| {
            t.busy.remove("clip");
            match r {
                Ok(()) => t.media.kept = None,
                // 没发成的留着，不用重录
                Err(e) => t.fail(e, cx),
            }
            t.load_history(cx)
        });
        cx.notify()
    }
    pub(super) fn voice_bubble(&mut self, i: usize, id: u64, url: &str, secs: u64, mine: bool, seen: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let wave = self.wave_of(url, seen, cx);
        let on = self.media.on.as_ref().filter(|o| o.0 == id);
        let ms = on.filter(|o| o.2).and(self.media.voice.as_ref()).map(|v| v.position());
        let at = ms.unwrap_or(0) / 1000;
        // 越长的语音波形越长
        let n = 14 + secs.min(60) as usize * 2 / 5;
        let levels = wave.map_or(vec![0.; n], |w| bars(&w, n));
        // 没在听时整条都亮；在听时，放过的亮，没放的淡
        let done = ms.map_or(1., |ms| ms as f32 / (secs.max(1) * 1000) as f32);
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
            .aria_label(if on.is_some() { tr("停下语音").to_string() } else { tf!("听语音，{} 秒", secs) })
            .flex()
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            .hover(|s| s.opacity(0.9))
            .child(icon(if on.is_some() { "pause" } else { "play" }, 18., ink))
            .child(wave_bars(levels, done, ink))
            .child(div().min_w(px(22.)).text_right().child(left))
            .on_click(cx.listener(move |t, _, _, cx| t.hear(id, url.clone(), cx)))
    }
    /// 波形要有声音文件才算得出来，看得见的才去取
    fn wave_of(&mut self, url: &str, seen: bool, cx: &mut Context<Self>) -> Option<Arc<Vec<f32>>> {
        if let Some(w) = self.media.waves.get(url) {
            return w.clone();
        }
        if !seen {
            return None;
        }
        self.media.waves.insert(url.into(), None);
        let (url, back) = (url.to_string(), cx.background_executor().clone());
        let key = url.clone();
        let fut = async move {
            let path = api::voice(url).await.ok()?;
            back.spawn(async move { loudness(&path) }).await
        };
        self.run(cx, fut, move |t, r, _| {
            if let Some(l) = r {
                t.media.waves.insert(key, Some(Arc::new(l)));
            }
        });
        None
    }
    /// 正在录或正在听，波形要走得匀
    pub(super) fn sounding(&self) -> bool {
        self.media.take.is_some() || self.media.on.as_ref().is_some_and(|o| o.2)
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
                Ok(file) => t.play_voice(file, cx),
                Err(e) => {
                    t.hush_voice(cx);
                    t.fail(e, cx)
                }
            }
        });
        cx.notify()
    }
    fn play_voice(&mut self, file: PathBuf, cx: &App) {
        let v = self.media.voice.get_or_insert_with(|| Audio::new(self.api.offline));
        v.output(self.sound.out.as_ref().map(|o| o[0].clone()));
        self.media.ended = v.ended();
        v.volume((self.vol.read(cx).value().start() / 100.).max(0.3));
        v.load(Track::whole(file), 0, false, true);
        if let Some(o) = &mut self.media.on {
            o.2 = true
        }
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
            if take.ms() >= LONGEST {
                self.tell(tr("录满一分钟了，听听再发"), cx);
                return self.stop_take(cx);
            }
            cx.notify()
        }
        let Some((id, _, started)) = self.media.on.clone() else { return };
        let gone = if id == MINE { !self.media.kept.as_ref().is_some_and(|k| Some(k.1) == here) } else { here.is_none() || !self.history.iter().any(|m| m.id == id) };
        let (ended, failed) = self.media.voice.as_ref().filter(|_| started).map_or((false, false), |v| (v.ended() != self.media.ended, v.failed()));
        if gone || ended || failed {
            self.hush_voice(cx);
            if failed {
                self.tell(tr("这条语音放不出来"), cx)
            }
        }
        cx.notify()
    }

    /// 拖文件到聊天里时，整块亮一下
    pub(super) fn pic_drop(&self, d: Div, room: bool, cx: &mut Context<Self>) -> Div {
        d.drag_over::<ExternalPaths>(|s, _, _, _| s.bg(ca(RIVER, 0.1)).rounded(gpui_kit::px(18.))).on_drop(cx.listener(move |t, f: &ExternalPaths, _, cx| t.drop_pic(f, room, cx)))
    }
}

/// 一根波形：宽 3，间隔 2，最矮是个圆点
fn wave_bars(levels: Vec<f32>, done: f32, ink: Hsla) -> Div {
    let n = levels.len() as f32;
    let mut out = div().flex().flex_none().items_center().gap(px(2.)).h(px(22.));
    for (i, v) in levels.into_iter().enumerate() {
        out = out.child(div().flex_none().w(px(3.)).h(px(3. + 19. * v)).rounded_full().bg(if i as f32 / n < done { ink } else { ink.opacity(0.35) }))
    }
    out
}
/// 占满一行的波形。录音时（`done` 为空）新的从右边进来；录完后整段铺满，放过的亮、没放的淡
fn wide_wave(levels: Vec<f32>, done: Option<f32>, ink: Hsla) -> Div {
    let paint = canvas(|_, _, _| {}, move |b, _, w, _| {
        let (bar, step) = (px(3.), px(5.));
        let n = (b.size.width / step) as usize;
        let levels = if done.is_some() { bars(&levels, n) } else { levels };
        for (i, v) in levels.iter().rev().take(n).enumerate() {
            // 说话的声音多在 0.05 到 0.5，抬一抬才看得清
            let h = px(3. + 21. * if done.is_some() { *v } else { (v * 1.6).powf(0.7).min(1.) });
            let ink = if done.is_some_and(|d| (n - 1 - i) as f32 / n as f32 >= d) { ink.opacity(0.35) } else { ink };
            let at = point(b.right() - step * (i as f32 + 1.), b.center().y - h / 2.);
            w.paint_quad(fill(Bounds::new(at, size(bar, h)), ink).corner_radii(bar / 2.))
        }
    });
    div().flex_1().min_w_0().h(px(26.)).child(paint.size_full())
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
            self.covers.insert(format!("0x0|{base}s{i}.png"), Some(draw(&format!("s{i}.png"), 160, [160, 90, 160, 220, 160][i as usize], i)));
        }
        // 第三个是动图：一块颜色从左走到右
        let frames: Vec<_> = (0..8u32).map(|i| image::Frame::from_parts(image::RgbaImage::from_fn(160, 160, |x, _| image::Rgba(if x / 20 == i { [60, 60, 230, 255] } else { [220, 200, 190, 255] })), 0, 0, image::Delay::from_numer_denom_ms(150, 1))).collect();
        self.media.gifs.insert((format!("{base}s2.png"), 240), Gif { art: Some(Reel::new(frames)), size: 0, used: Instant::now() });
        for (name, n, k) in [("v", 140, 0.31), ("v2", 460, 0.17)] {
            self.media.waves.insert(format!("https://ymusic.nos-hz.163yun.com/demo/{name}.wav"), Some(Arc::new((0..n).map(|i| (i as f32 * k).sin().abs() * (i as f32 * 0.045).cos().abs() * 0.5).collect())));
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

#[cfg(test)]
mod tests {
    use super::frame_at;
    use std::time::Duration;

    #[test]
    fn frames_turn_on_time() {
        let ms = Duration::from_millis;
        let ends = [ms(100), ms(150), ms(300)];
        for (at, want) in [(0, (0, ms(100))), (99, (0, ms(1))), (100, (1, ms(50))), (299, (2, ms(1))), (300, (0, ms(100))), (3130, (1, ms(20)))] {
            assert_eq!(frame_at(&ends, ms(at)), want, "{at}");
        }
        assert_eq!(frame_at(&[], ms(5)).0, 0);
    }
}
