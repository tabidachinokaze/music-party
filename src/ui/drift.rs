//! 私人漫游：不用选歌，按口味一直放下去。后面快没歌时自己再取几首；放别的列表就算退出。
use super::widgets::px;
use super::{shell::*, widgets::*};
use crate::core::{api::Res, model::Song};
use gpui_kit::{prelude::*, *};
use std::time::{Duration, Instant};

/// 放过的最多留这么多，往回翻够用
const PAST: usize = 60;

#[derive(Default)]
pub struct Drift {
    pub on: bool,
    pub busy: bool,
    /// 后面没歌了，取到就接着放
    waiting: bool,
    retry_at: Option<Instant>,
    /// 换了列表后，之前那次取到的不再要
    turn: u64,
}
impl Drift {
    pub fn reset(&mut self, on: bool) {
        *self = Self { on, turn: self.turn + 1, ..Default::default() }
    }
}

/// 接在队列后面，跳过已有的和放不了的；前面放过太多就去掉一些。返回加了几首
fn join(q: &mut Vec<Song>, idx: &mut usize, new: Vec<Song>) -> usize {
    let had = q.len();
    for s in new {
        if !s.dead && q.iter().all(|x| x.id != s.id) {
            q.push(s)
        }
    }
    let added = q.len() - had;
    let old = idx.saturating_sub(PAST);
    q.drain(..old);
    *idx -= old;
    added
}

impl Shell {
    pub(super) fn drifting(&self) -> bool {
        self.drift.on && self.mode == Mode::Solo
    }

    pub(super) fn start_drift(&mut self, cx: &mut Context<Self>) {
        if self.drifting() && self.now().is_some() {
            if !self.playing {
                self.toggle(cx)
            }
            return self.go(Page::Player, cx);
        }
        // 漫游和一起听只能选一个：先退房
        if self.room.is_some() {
            self.dialog = Some(Dialog::LeaveToDrift);
            return cx.notify();
        }
        if self.entry.busy() || self.busy.contains("create") {
            return self.tell("正在进房间，取消后才能漫游", cx);
        }
        if self.drift.busy {
            return;
        }
        self.drift.busy = true;
        let (a, turn, seq) = (self.api.clone(), self.drift.turn, self.seq);
        self.run(cx, async move { a.roam().await }, move |t, r, cx| {
            if t.drift.turn != turn {
                return;
            }
            t.drift.busy = false;
            // 等的时候自己点了别的歌，或进了房间，以后来的为准
            if t.seq != seq || t.room.is_some() || t.entry.busy() || t.busy.contains("create") {
                return;
            }
            let songs: Vec<_> = match r {
                Ok(l) => l.into_iter().filter(|s| !s.dead).collect(),
                Err(e) => return t.fail(e, cx),
            };
            if songs.is_empty() {
                return t.tell("这次没有取到歌，稍后再试", cx);
            }
            t.play_list(songs, 0, cx);
            t.drift.on = true
        });
        cx.notify()
    }

    /// 进了房间，漫游就结束；已放过和待放的留在自己的队列里
    pub(super) fn end_drift(&mut self) {
        if self.drift.waiting {
            (self.playing, self.loading) = (false, false)
        }
        self.drift.reset(false)
    }

    /// 后面不到两首时再取几首
    pub(super) fn more_drift(&mut self, cx: &mut Context<Self>) {
        let d = &self.drift;
        if !self.drifting() || !self.playing || d.busy || self.queue.len() > self.idx + 2 || d.retry_at.is_some_and(|t| Instant::now() < t) {
            return;
        }
        let (a, turn) = (self.api.clone(), d.turn);
        self.drift.busy = true;
        self.run(cx, async move { a.roam().await }, move |t, r, cx| {
            if t.drift.turn == turn {
                t.drift.busy = false;
                t.drifted(r, cx)
            }
        })
    }
    fn drifted(&mut self, r: Res<Vec<Song>>, cx: &mut Context<Self>) {
        let bad = match r.map(|l| join(&mut self.queue, &mut self.idx, l)) {
            Ok(1..) => None,
            Ok(0) => Some("没有取到新的歌，稍后再试".to_string()),
            Err(e) => Some(e.to_string()),
        };
        self.drift.retry_at = bad.is_some().then(|| Instant::now() + Duration::from_secs(30));
        let waiting = std::mem::take(&mut self.drift.waiting);
        if !waiting || self.mode != Mode::Solo {
            return;
        }
        self.loading = false;
        match bad {
            // 等的时候按了暂停，就不自己放起来
            None if self.playing => self.play_at(self.idx + 1, cx),
            None => {}
            Some(why) => {
                self.playing = false;
                self.tell(why, cx)
            }
        }
    }

    pub(super) fn drift_step(&mut self, by: isize, cx: &mut Context<Self>) {
        if by < 0 {
            return if self.idx > 0 { self.play_at(self.idx - 1, cx) } else { self.jump(0, cx) };
        }
        if self.idx + 1 < self.queue.len() {
            return self.play_at(self.idx + 1, cx);
        }
        // 放完了还没取到：先停住这首，取到就接上
        self.seq += 1;
        self.hush();
        self.resume_at = 0;
        (self.playing, self.loading) = (true, true);
        (self.drift.waiting, self.drift.retry_at) = (true, None);
        self.more_drift(cx);
        cx.notify()
    }

    /// 不喜欢：马上换下一首，并告诉网易云以后少推荐
    pub(super) fn dislike(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.now().cloned().filter(|_| self.drifting()) else { return };
        let (a, id, at, i) = (self.api.clone(), s.id, self.position() / 1000, self.idx);
        let more = i + 1 < self.queue.len();
        self.drift_step(1, cx);
        if more {
            self.queue.remove(i);
            self.idx -= 1
        }
        self.run(cx, async move { a.roam_dislike(id, at).await }, |t, r, cx| match r {
            Ok(()) => t.tell("好，以后少放这首", cx),
            Err(e) => t.fail(e, cx),
        })
    }

    /// 后面的都不要，换几首
    pub(super) fn redrift(&mut self, cx: &mut Context<Self>) {
        self.queue.truncate(self.idx + 1);
        (self.ups, self.wiped, self.drift.retry_at) = (0, None, None);
        self.more_drift(cx);
        cx.notify()
    }

    /// 发现页上的入口，和旁边的房间同一个样子。`led` 为房间那边第一行是头像，这里也留一行
    pub(super) fn drift_hero(&mut self, size: f32, led: bool, cx: &mut Context<Self>) -> (AnyElement, Div) {
        let song = self.now().cloned().filter(|_| self.drifting());
        let r = size * 0.18;
        let art = match &song {
            Some(s) => self.cov(&s.cover, &s.name, size, r, cx),
            None => {
                let bg = self.cov("", "漫游", size, r, cx);
                div().relative().size(px(size)).child(bg).child(div().absolute().inset_0().flex().items_center().justify_center().child(icon("drift", size * 0.4, wt(0.95)))).into_any_element()
            }
        };
        let (title, note) = match &song {
            Some(s) => (s.name.clone(), format!("私人漫游，{}", s.artist)),
            None if led => ("一直放下去".into(), "不用选歌，按你的口味推荐。".into()),
            None => ("私人漫游".into(), "不用选歌，按你的口味一直放下去。".into()),
        };
        let label = if song.is_some() { "打开播放页" } else if self.drift.busy { "正在取歌…" } else { "开始漫游" };
        let text = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(10.))
            .when(led, |d| d.child(div().h(px(34.)).flex().items_center().child(sub("私人漫游"))))
            .child(div().w_full().text_size(px(22.)).font_weight(FontWeight::BOLD).truncate().child(title))
            .child(sub(note).w_full().truncate())
            .child(btn("drift", label, Tone::Plain).on_click(cx.listener(|t, _, _, cx| t.start_drift(cx))));
        (art, text)
    }
}

#[cfg(test)]
mod tests {
    use super::{PAST, join};
    use crate::core::model::Song;

    fn song(id: u64) -> Song {
        Song { id, ..Default::default() }
    }

    #[test]
    fn joins_only_new_songs() {
        let (mut q, mut i) = (vec![song(1), song(2)], 1);
        let gone = Song { dead: true, ..song(9) };
        assert_eq!(join(&mut q, &mut i, vec![song(2), song(3), song(3), gone]), 1);
        assert_eq!((q.iter().map(|s| s.id).collect::<Vec<_>>(), i), (vec![1, 2, 3], 1));
        assert_eq!(join(&mut q, &mut i, vec![song(1)]), 0);
    }

    #[test]
    fn forgets_the_far_past() {
        let (mut q, mut i) = ((0..100).map(song).collect::<Vec<_>>(), 98);
        join(&mut q, &mut i, vec![song(100)]);
        assert_eq!((i, q[i].id, q.len()), (PAST, 98, PAST + 3));
    }
}
