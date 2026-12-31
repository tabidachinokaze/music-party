//! 顺手操作：下一首播放、队列排序与移除、歌曲右键菜单、播放快捷键。
use crate::core::tongue::tr;
use crate::tf;
use super::{motion::{QUICK, rise}, shell::*, widgets::*};
use super::widgets::px;
use crate::core::{
    model::{Kind, Song, clock},
    room::{Pick, Sticker},
};
use gpui_kit::component::input::InputState;
use gpui_kit::{prelude::*, *};
use std::sync::Arc;

// —— 队列。`idx` 是正在放的位置，`ups` 是紧跟其后、指定要先放的几首 ——

fn take(q: &mut Vec<Song>, idx: &mut usize, ups: &mut usize, i: usize) {
    if i == *idx || i >= q.len() {
        return;
    }
    q.remove(i);
    if i < *idx {
        *idx -= 1
    } else if i <= *idx + *ups {
        *ups -= 1
    }
}
/// 放到下一首，或放到末尾；队列里原来就有的挪过来。正在放的这首不动，返回 false
fn put(q: &mut Vec<Song>, idx: &mut usize, ups: &mut usize, song: Song, next: bool) -> bool {
    if q.get(*idx).is_some_and(|s| s.id == song.id) {
        return false;
    }
    while let Some(i) = q.iter().position(|s| s.id == song.id) {
        take(q, idx, ups, i)
    }
    if next {
        q.insert(*idx + 1, song);
        *ups += 1
    } else {
        q.push(song)
    }
    true
}
/// 把后面的一首挪到另一首的位置
fn shift(q: &mut Vec<Song>, idx: usize, ups: &mut usize, from: usize, to: usize) {
    if from.min(to) <= idx || from.max(to) >= q.len() || from == to {
        return;
    }
    let s = q.remove(from);
    q.insert(to, s);
    match (from <= idx + *ups, to <= idx + *ups) {
        (true, false) => *ups -= 1,
        (false, true) => *ups += 1,
        _ => {}
    }
}

/// 右键菜单是从哪里点开的
#[derive(Clone)]
pub enum Origin {
    /// 列表、第几首、同一个歌单里还没取到的
    List(Arc<Vec<Song>>, usize, Vec<u64>),
    Queue(usize),
    One,
}
pub struct Menu {
    pub song: Song,
    at: Point<Pixels>,
    from: Origin,
    /// 有几位歌手时，正在选看哪一位
    who: bool,
    /// 只列可以复制的几样
    bits: Vec<super::copy::Bit>,
    /// 在聊天里的这张图上点的
    pic: Option<Sticker>,
}
impl Menu {
    pub(super) fn copy(at: Point<Pixels>, bits: Vec<super::copy::Bit>) -> Self {
        Self { song: Song::default(), at, from: Origin::One, who: false, bits, pic: None }
    }
    pub(super) fn pic(at: Point<Pixels>, s: Sticker) -> Self {
        Self { pic: Some(s), ..Self::copy(at, vec![]) }
    }
}
#[derive(Clone, Copy)]
enum Do {
    Play,
    Next,
    Last,
    Drop,
    Push,
    Like,
    Add,
    Notes,
    Artist,
    /// 第几位歌手
    One(usize),
    Album,
    /// 从云盘删除
    Shred,
    /// 选复制歌名还是链接
    Copy,
    /// 复制第几样
    Bit(usize),
    /// 复制、收藏聊天里的图
    CopyPic,
    KeepPic,
}

/// 正在拖的歌
pub struct Dragged {
    i: usize,
    id: u64,
}
struct Ghost {
    name: String,
    at: Point<Pixels>,
}
impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().pl(self.at.x + px(12.)).pt(self.at.y).child(div().max_w(px(240.)).px(px(14.)).py(px(7.)).rounded_full().bg(c(0xF7FBFC)).text_color(c(INK)).text_size(px(14.)).font_weight(FontWeight::MEDIUM).shadow(shadow(8., 24., 0.3)).truncate().child(self.name.clone()))
    }
}

impl Shell {
    pub(super) fn enqueue(&mut self, song: Song, next: bool, cx: &mut Context<Self>) {
        if song.dead {
            return self.tell(tr("这首歌暂时没有音源"), cx);
        }
        if self.queue.is_empty() {
            return self.want(vec![song], 0, cx);
        }
        let name = song.name.clone();
        self.wiped = None;
        let done = put(&mut self.queue, &mut self.idx, &mut self.ups, song, next);
        self.tell(if !done { tr("正在放这首").into() } else if next { tf!("下一首就放《{}》", name) } else { tf!("《{}》排到队列末尾了", name) }, cx)
    }
    /// 从卡片或链接点开的一首：插到正在放的后面马上放，队列留着。人在房间时只试听
    pub(super) fn play_now(&mut self, song: Song, cx: &mut Context<Self>) {
        if song.dead {
            return self.tell(tr("这首歌暂时没有音源"), cx);
        }
        if self.room.is_some() || self.queue.is_empty() {
            return self.want(vec![song], 0, cx);
        }
        self.wiped = None;
        // 漫游正等着下一批歌时，先放这首
        let waited = std::mem::take(&mut self.drift.waiting);
        if put(&mut self.queue, &mut self.idx, &mut self.ups, song, true) {
            self.play_at(self.idx + 1, cx)
        } else if waited {
            self.play_at(self.idx, cx)
        } else if self.playing {
            self.tell(tr("正在放这首"), cx)
        } else {
            self.toggle(cx)
        }
    }
    fn dequeue(&mut self, i: usize, id: u64, cx: &mut Context<Self>) {
        // 点下去之前队列可能刚变过
        if self.queue.get(i).is_some_and(|s| s.id == id) {
            self.wiped = None;
            take(&mut self.queue, &mut self.idx, &mut self.ups, i);
            cx.notify()
        }
    }
    /// “接下来”里的一行：点了就放，可以拖动排序、单独移除
    pub(super) fn queue_row(&mut self, i: usize, s: &Song, drawer: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let art = self.cov(&s.cover, &s.name, 44., 12., cx);
        let (id, name) = (s.id, s.name.clone());
        let x = ic(("as-x", i), "x", tf!("从队列移除《{}》", s.name), c(INK)).on_click(cx.listener(move |t, _, _, cx| {
            cx.stop_propagation();
            t.dequeue(i, id, cx)
        }));
        // 平时显示时长，悬停时原地换成移除；抽屉里没有悬停，直接显示移除
        let end = if drawer {
            div().flex_none().child(tint(x))
        } else {
            div().relative().flex_none().size(px(40.)).flex().items_center().justify_end().child(sub(clock(s.ms)).group_hover("row", |s| s.opacity(0.))).child(div().absolute().inset_0().child(hidden(x, false)))
        };
        let r = row(("as", i))
            .cursor_pointer()
            .child(art)
            .child(self.song_pair(format!("as-ar{i}"), s, cx))
            .child(end)
            .on_click(cx.listener(move |t, _, _, cx| t.play_at(i, cx)))
            .on_drag(Dragged { i, id }, move |_, at, _, cx| cx.new(|_| Ghost { name: name.clone(), at }))
            .drag_over::<Dragged>(|s, _, _, _| s.bg(ca(RIVER, 0.18)))
            .on_drop(cx.listener(move |t, d: &Dragged, _, cx| {
                if t.queue.get(d.i).is_some_and(|s| s.id == d.id) {
                    t.wiped = None;
                    shift(&mut t.queue, t.idx, &mut t.ups, d.i, i);
                    cx.notify()
                }
            }));
        self.with_menu(r, s.clone(), Origin::Queue(i), cx)
    }

    // —— 右键菜单 ——

    pub(super) fn with_menu(&self, r: Stateful<Div>, song: Song, from: Origin, cx: &mut Context<Self>) -> Stateful<Div> {
        r.on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            t.menu = Some(Menu { song: song.clone(), at: e.position, from: from.clone(), who: false, bits: vec![], pic: None });
            cx.notify()
        }))
    }
    /// 房间里的歌只有名字和封面，打开菜单时再取歌手、专辑
    pub(super) fn with_pick_menu(&self, r: Stateful<Div>, p: &Pick, cx: &mut Context<Self>) -> Stateful<Div> {
        let song = Song { id: p.song_id, name: p.title.clone(), artist: p.artist.clone(), cover: p.cover.clone(), ..Default::default() };
        r.on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            let id = song.id;
            t.menu = Some(Menu { song: song.clone(), at: e.position, from: Origin::One, who: false, bits: vec![], pic: None });
            let a = t.api.clone();
            t.run(cx, async move { a.songs(&[id]).await }, move |t, r, _| {
                if let (Some(m), Ok(Some(s))) = (t.menu.as_mut().filter(|m| m.song.id == id), r.map(|l| l.into_iter().next())) {
                    m.song = s
                }
            });
            cx.notify()
        }))
    }
    pub(super) fn menu_view(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let m = self.menu.as_ref()?;
        let (s, at) = (&m.song, m.at);
        let here = self.mode == Mode::Solo && self.now().is_some_and(|n| n.id == s.id);
        let mut all: Vec<(&str, String, Do)> = vec![];
        if m.who {
            all = s.singers().into_iter().enumerate().filter(|a| a.1.1 > 0).map(|(i, a)| ("people", a.0, Do::One(i))).collect()
        }
        let sub = m.who || !m.bits.is_empty() || m.pic.is_some();
        if let Some(p) = &m.pic {
            all.push(("copy", tr("复制").into(), Do::CopyPic));
            // 已经收过的不用再收
            if !self.stickers.has(p) {
                all.push(("star", tr("收藏表情").into(), Do::KeepPic))
            }
        }
        all.extend(m.bits.iter().enumerate().map(|(i, b)| (b.0, b.1.to_string(), Do::Bit(i))));
        if !s.dead && !sub {
            if !here {
                all.push(("play", tr("播放").into(), Do::Play));
                // 人在房间里时，放完一首就回房间，自己的队列轮不到，只给“推到房间”
                if self.room.is_none() {
                    all.push(("next", tr("下一首播放").into(), Do::Next));
                    if !matches!(m.from, Origin::Queue(_)) {
                        all.push(("list", tr("加到队列末尾").into(), Do::Last))
                    }
                }
            }
            if self.room.is_some() && !self.in_queue(s.id) && !self.wait.has(s.id) {
                all.push(("push", tr("推到房间").into(), Do::Push))
            }
        }
        let liked = self.likes.contains(&s.id);
        if !sub {
        all.push((if liked { "heart*" } else { "heart" }, if liked { tr("取消喜欢") } else { tr("喜欢") }.into(), Do::Like));
        all.push(("add", tr("加到歌单").into(), Do::Add));
        all.push(("note", tr("查看评论").into(), Do::Notes));
        if s.artist_id > 0 {
            all.push(("people", tr("看歌手").into(), Do::Artist))
        }
        if s.album_id > 0 {
            all.push(("disc", tr("看专辑").into(), Do::Album))
        }
        all.push(("copy", tr("复制").into(), Do::Copy));
        if matches!(m.from, Origin::Queue(_)) {
            all.push(("x", tr("从队列移除").into(), Do::Drop))
        }
        if self.in_locker(s.id) && matches!(m.from, Origin::List(..)) {
            all.push(("trash", tr("从云盘删除").into(), Do::Shred))
        }
        }
        let mut list = div().occlude().w(px(196.)).p(px(6.)).rounded(px(20.)).bg(c(0xF7FBFC)).text_color(c(INK)).shadow(shadow(14., 40., 0.3)).flex().flex_col();
        for (i, (mark, label, act)) in all.into_iter().enumerate() {
            let color = c(if mark == "heart*" { LOVE } else { INK });
            list = list.child(
                div().id(("menu", i)).role(Role::Button).aria_label(label.clone()).flex().items_center().gap(px(12.)).h(px(38.)).px(px(12.)).rounded(px(14.)).cursor_pointer().hover(|s| s.bg(ca(RIVER, 0.11))).child(icon(mark, 18., color)).child(div().flex_1().min_w_0().truncate().child(label)).on_click(cx.listener(move |t, _, w, cx| t.pick_menu(act, w, cx))),
            );
        }
        let close = |t: &mut Self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
            t.menu = None;
            cx.notify()
        };
        let veil = div().absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(close)).on_mouse_down(MouseButton::Right, cx.listener(close));
        // 靠近边缘时自动往里收
        Some(div().absolute().inset_0().child(veil).child(anchored().position(at).snap_to_window_with_margin(px(10.)).child(rise(list, "menu-in", QUICK, -6.))))
    }
    fn pick_menu(&mut self, act: Do, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.menu.take() else { return };
        cx.notify();
        let who = m.song.singers();
        // 不止一位歌手时，先选看谁
        if matches!(act, Do::Artist) && who.iter().filter(|a| a.1 > 0).count() > 1 {
            return self.menu = Some(Menu { who: true, ..m });
        }
        if matches!(act, Do::Copy) {
            return self.menu = Some(Menu { bits: super::copy::song(&m.song), ..m });
        }
        let Menu { song, from, mut bits, pic, .. } = m;
        match act {
            Do::Play => match from {
                Origin::List(l, i, rest) => self.want_all((*l).clone(), i, rest, cx),
                Origin::Queue(i) if self.queue.get(i).is_some_and(|s| s.id == song.id) => self.play_at(i, cx),
                _ => self.want(vec![song], 0, cx),
            },
            Do::Next => self.enqueue(song, true, cx),
            Do::Last => self.enqueue(song, false, cx),
            Do::Drop => if let Origin::Queue(i) = from { self.dequeue(i, song.id, cx) },
            Do::Push => self.push(&song, cx),
            Do::Like => self.like(&song, cx),
            Do::Add => self.start_add(song, window, cx),
            Do::Notes => self.open_notes(song, cx),
            Do::Artist => self.open_list(who.iter().find(|a| a.1 > 0).map_or(0, |a| a.1), Kind::Artist, cx),
            Do::One(i) => self.open_list(who.get(i).map_or(0, |a| a.1), Kind::Artist, cx),
            Do::Album => self.open_list(song.album_id, Kind::Album, cx),
            Do::Copy => {}
            Do::CopyPic => if let Some(p) = pic { self.copy_pic(p, cx) },
            Do::KeepPic => if let Some(p) = pic { self.keep_pic(p, cx) },
            Do::Bit(i) => if i < bits.len() { self.copy(bits.swap_remove(i).2, cx) },
            Do::Shred => self.ask_shred(song.id, cx),
        }
    }

    // —— 快捷键 ——

    pub(super) fn typing(&self, window: &Window, cx: &App) -> bool {
        let all: [&Entity<InputState>; 10] = [&self.guests.find, &self.note_in, &self.kw, &self.say, &self.dm, &self.pick, &self.link, &self.seed_in, &self.add_in, &self.name_in];
        all.iter().any(|i| i.read(cx).focus_handle(cx).is_focused(window)) || self.about_in.read(cx).focus_handle(cx).is_focused(window)
    }
    /// 点了输入框以外的地方就算打完字了，之后空格是暂停
    pub(super) fn on_press(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.typing(window, cx) {
            window.blur(cx)
        }
    }
    /// 用鼠标拖过音量或进度后，方向键不该继续归它管
    pub(super) fn on_release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.focused(cx).is_some() && !self.typing(window, cx) {
            window.blur(cx)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Song, put, shift, take};

    fn q(ids: &[u64]) -> Vec<Song> {
        ids.iter().map(|id| Song { id: *id, ..Default::default() }).collect()
    }
    fn ids(q: &[Song]) -> Vec<u64> {
        q.iter().map(|s| s.id).collect()
    }
    #[test]
    fn play_next_and_last() {
        let (mut l, mut i, mut up) = (q(&[1, 2, 3, 4]), 1, 0);
        let one = |id| Song { id, ..Default::default() };
        assert!(put(&mut l, &mut i, &mut up, one(9), true));
        assert_eq!((ids(&l), i, up), (vec![1, 2, 9, 3, 4], 1, 1));
        // 前面放过的挪过来，正在放的位置跟着变
        put(&mut l, &mut i, &mut up, one(1), true);
        assert_eq!((ids(&l), i, up), (vec![2, 1, 9, 3, 4], 0, 2));
        // 指定过的改排到末尾
        put(&mut l, &mut i, &mut up, one(1), false);
        assert_eq!((ids(&l), i, up), (vec![2, 9, 3, 4, 1], 0, 1));
        assert!(!put(&mut l, &mut i, &mut up, one(2), true));
    }
    #[test]
    fn remove_and_reorder() {
        let (mut l, mut i, mut up) = (q(&[1, 2, 3, 4, 5]), 1, 1);
        shift(&mut l, i, &mut up, 4, 2);
        assert_eq!((ids(&l), up), (vec![1, 2, 5, 3, 4], 2));
        shift(&mut l, i, &mut up, 2, 4);
        assert_eq!((ids(&l), up), (vec![1, 2, 3, 4, 5], 1));
        // 不能挪到正在放的前面
        shift(&mut l, i, &mut up, 3, 0);
        assert_eq!(ids(&l), [1, 2, 3, 4, 5]);
        take(&mut l, &mut i, &mut up, 0);
        take(&mut l, &mut i, &mut up, 1);
        take(&mut l, &mut i, &mut up, 0);
        assert_eq!((ids(&l), i, up), (vec![2, 4, 5], 0, 0));
    }
}
