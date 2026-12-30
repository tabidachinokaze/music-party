//! 顺手操作：下一首播放、队列排序与移除、歌曲右键菜单、播放快捷键。
use super::{shell::*, widgets::*};
use super::widgets::px;
use crate::core::{
    model::{Kind, Song, clock},
    room::Pick,
};
use gpui_kit::component::input::InputState;
use gpui_kit::{prelude::*, *};
use std::{sync::Arc, time::Duration};

#[cfg(windows)]
fn space_down() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetAsyncKeyState(key: i32) -> i16;
    }
    // 最高位表示现在按着；0x20 是空格
    unsafe { GetAsyncKeyState(0x20) < 0 }
}
#[cfg(not(windows))]
fn space_down() -> bool {
    false
}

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
            return self.tell("这首歌暂时没有音源", cx);
        }
        if self.queue.is_empty() {
            return self.want(vec![song], 0, cx);
        }
        let name = song.name.clone();
        self.wiped = None;
        let done = put(&mut self.queue, &mut self.idx, &mut self.ups, song, next);
        self.tell(if !done { "正在放这首".into() } else if next { format!("下一首就放《{name}》") } else { format!("《{name}》排到队列末尾了") }, cx)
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
        let x = ic(("as-x", i), "x", format!("从队列移除《{}》", s.name), c(INK)).on_click(cx.listener(move |t, _, _, cx| {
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
            t.menu = Some(Menu { song: song.clone(), at: e.position, from: from.clone(), who: false });
            cx.notify()
        }))
    }
    /// 房间里的歌只有名字和封面，打开菜单时再取歌手、专辑
    pub(super) fn with_pick_menu(&self, r: Stateful<Div>, p: &Pick, cx: &mut Context<Self>) -> Stateful<Div> {
        let song = Song { id: p.song_id, name: p.title.clone(), artist: p.artist.clone(), cover: p.cover.clone(), ..Default::default() };
        r.on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            let id = song.id;
            t.menu = Some(Menu { song: song.clone(), at: e.position, from: Origin::One, who: false });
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
        if !s.dead && !m.who {
            if !here {
                all.push(("play", "播放".into(), Do::Play));
                // 人在房间里时，自己的队列听不到，只给“推到房间”
                if self.mode == Mode::Solo {
                    all.push(("next", "下一首播放".into(), Do::Next));
                    if !matches!(m.from, Origin::Queue(_)) {
                        all.push(("list", "加到队列末尾".into(), Do::Last))
                    }
                }
            }
            if self.room.is_some() && !self.in_queue(s.id) {
                all.push(("push", "推到房间".into(), Do::Push))
            }
        }
        let liked = self.likes.contains(&s.id);
        if !m.who {
        all.push((if liked { "heart*" } else { "heart" }, if liked { "取消喜欢" } else { "喜欢" }.into(), Do::Like));
        all.push(("add", "加到歌单".into(), Do::Add));
        all.push(("note", "查看评论".into(), Do::Notes));
        if s.artist_id > 0 {
            all.push(("people", "看歌手".into(), Do::Artist))
        }
        if s.album_id > 0 {
            all.push(("disc", "看专辑".into(), Do::Album))
        }
        if matches!(m.from, Origin::Queue(_)) {
            all.push(("x", "从队列移除".into(), Do::Drop))
        }
        if self.in_locker(s.id) && matches!(m.from, Origin::List(..)) {
            all.push(("trash", "从云盘删除".into(), Do::Shred))
        }
        }
        let mut list = div().occlude().w(px(196.)).p(px(6.)).rounded(px(20.)).bg(c(0xF7FBFC)).shadow(shadow(14., 40., 0.3)).flex().flex_col();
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
        Some(div().absolute().inset_0().child(veil).child(anchored().position(at).snap_to_window_with_margin(px(10.)).child(list)))
    }
    fn pick_menu(&mut self, act: Do, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.menu.take() else { return };
        cx.notify();
        let who = m.song.singers();
        // 不止一位歌手时，先选看谁
        if matches!(act, Do::Artist) && who.iter().filter(|a| a.1 > 0).count() > 1 {
            return self.menu = Some(Menu { who: true, ..m });
        }
        let Menu { song, from, .. } = m;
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
            Do::Shred => self.ask_shred(song.id, cx),
        }
    }

    // —— 快捷键 ——

    fn typing(&self, window: &Window, cx: &App) -> bool {
        let all: [&Entity<InputState>; 9] = [&self.note_in, &self.kw, &self.say, &self.dm, &self.pick, &self.link, &self.seed_in, &self.add_in, &self.name_in];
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
    pub(super) fn play_key(&mut self, e: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let key = k.key.as_str();
        let m = k.modifiers;
        if self.page == Page::Login {
            return;
        }
        if m.control && !m.alt && !m.shift && key == "f" && self.dialog.is_none() {
            self.menu = None;
            self.go(Page::Search, cx);
            return self.kw.update(cx, |s, cx| s.focus(window, cx));
        }
        if m.control || m.alt || m.shift || m.platform || e.action.is_some() || self.typing(window, cx) {
            return;
        }
        if key == "escape" && (self.menu.is_some() || self.drawer || self.note_of.is_some() || self.dialog.is_some()) {
            return self.side_back(window, cx);
        }
        if self.menu.is_some() || self.dialog.is_some() {
            return;
        }
        match key {
            // 按住不放会连续触发，松开之前只认第一下
            "space" if self.space_held => {}
            "space" => {
                self.space_held = true;
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(Duration::from_millis(30)).await;
                        if !space_down() {
                            return this.update(cx, |t, _| t.space_held = false).ok();
                        }
                    }
                })
                .detach();
                self.toggle(cx)
            }
            "left" | "right" if self.now().is_none() => {}
            "left" | "right" if self.mode == Mode::Room => self.tell("房间的进度大家共用，不能快进或后退", cx),
            "left" => self.jump(self.position().saturating_sub(5000), cx),
            "right" => {
                let end = self.now().map_or(0, |s| s.ms).saturating_sub(1000);
                let at = self.position();
                self.jump((at + 5000).min(end).max(at), cx)
            }
            "up" | "down" => {
                let v = self.vol.read(cx).value().start() + if key == "up" { 5. } else { -5. };
                let v = self.set_volume(v, window, cx);
                self.tell(format!("音量 {v:.0}%"), cx)
            }
            _ => {}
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
