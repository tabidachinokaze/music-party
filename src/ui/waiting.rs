//! 把歌推到房间，和还没轮到的“待推送”。
use super::shell::Shell;
use super::widgets::*;
use super::widgets::px;
use crate::core::{api::{Error, Op}, model::Song, wait::{End, too_soon}};
use crate::{core::tongue::tr, tf};
use gpui_kit::{prelude::*, *};
use std::time::Instant;

impl Shell {
    pub fn push(&mut self, song: &Song, cx: &mut Context<Self>) {
        // 试听的就是这首：听够了，换回房间的歌
        if self.cutting_in() && self.now().is_some_and(|n| n.id == song.id) {
            self.rejoin(self.position(), true, cx)
        }
        self.push_all(vec![song.clone()], cx)
    }
    pub fn push_all(&mut self, songs: Vec<Song>, cx: &mut Context<Self>) {
        let Some((id, slow)) = self.room.as_ref().map(|r| (r.id.clone(), !r.private)) else { return self.tell(tr("先开一间房，再把歌推给大家"), cx) };
        if songs.iter().all(|s| s.dead) {
            return self.tell(tr("这首歌暂时没有音源"), cx);
        }
        self.wait.enter(&id);
        let new: Vec<_> = songs.into_iter().filter(|s| !s.dead && !self.in_queue(s.id)).collect();
        if new.is_empty() {
            return self.tell(tr("已经在队列里了"), cx);
        }
        if new.into_iter().filter(|s| self.wait.add(s.clone())).count() == 0 {
            return self.tell(tr("已经在待推送里了"), cx);
        }
        self.push_next(cx);
        // 刚发出去的那首不算在等
        if slow && self.wait.items.iter().any(|i| i.why.is_none() && Some(i.song.id) != self.wait.sending()) {
            self.tell(tr("放进待推送了，每分钟自动推一首"), cx)
        }
        cx.notify()
    }
    /// 到时间就推下一首。结果不明时先核对，不自动重发
    pub(super) fn push_next(&mut self, cx: &mut Context<Self>) {
        let (id, slow) = self.room.as_ref().map_or((String::new(), false), |r| (r.id.clone(), !r.private));
        self.wait.enter(&id);
        let song = loop {
            let Some(s) = self.wait.take(Instant::now()) else { return };
            if !self.in_queue(s.id) { break s }
            self.wait.skip(s.id)
        };
        let (a, me, want, room, sid) = (self.api.clone(), self.api.me, self.queue_want(), id.clone(), song.id);
        let fut = async move {
            match a.operate(&room, Op::Push, sid, 0).await {
                Err(Error::Unknown(m)) => match a.queue(&room, want).await {
                    Ok((q, _)) if q.iter().any(|p| p.song_id == sid && p.by_uid == me) => Ok(()),
                    _ => Err(Error::Unknown(m)),
                },
                r => r.map(|_| ()),
            }
        };
        self.run(cx, fut, move |t, r, cx| {
            let here = t.wait.is_in(&id);
            let end = match &r {
                Ok(()) => End::Pushed,
                Err(Error::Denied(m)) if too_soon(m) => End::TooSoon(m.clone()),
                Err(e @ Error::Denied(_)) => End::Refused(e.to_string()),
                Err(e) => End::Lost(e.to_string()),
            };
            let soon = matches!(end, End::TooSoon(_));
            t.wait.done(sid, Instant::now(), slow, end);
            if !here {
                return;
            }
            match r {
                Ok(()) => t.tell(tf!("《{}》已推进房间", song.name), cx),
                Err(_) if soon && !t.wait.stuck() => t.tell(tr("推得太快了，一分钟后自动再推"), cx),
                Err(e) => t.fail(e, cx),
            }
            t.refresh_room(cx);
            t.push_next(cx)
        });
        cx.notify()
    }
    /// 推歌按钮的图标和提示
    pub(super) fn push_mark(&self, id: u64) -> (&'static str, &'static str) {
        if self.in_queue(id) { ("ok", tr("已在队列")) } else if self.wait.has(id) { ("timer", tr("在等着推到房间")) } else { ("push", tr("推到房间")) }
    }
    /// 离开房间前说一声还有几首没推出去
    pub(super) fn wait_line(&self) -> String {
        match self.wait.items.len() {
            0 => String::new(),
            n => tf!("待推送的 {} 首不会再推。", n),
        }
    }
    /// “接下来”下面的待推送
    pub(super) fn wait_box(&mut self, drawer: bool, cx: &mut Context<Self>) -> Option<Div> {
        let all: Vec<_> = self.wait.items.iter().map(|i| (i.song.clone(), i.why.clone())).collect();
        if all.is_empty() {
            return None;
        }
        let (sending, left) = (self.wait.sending(), self.wait.left(Instant::now()));
        let state = if sending.is_some() {
            sub(tr("正在推…")).into_any_element()
        } else if self.wait.stuck() {
            txt("wait-go", tr("再试一次")).on_click(cx.listener(|t, _, _, cx| {
                t.wait.retry();
                t.push_next(cx);
                cx.notify()
            })).into_any_element()
        } else {
            sub(tf!("{} 秒后推下一首", left.map_or(0, |d| d.as_secs_f32().ceil() as u64))).into_any_element()
        };
        let mut rows = div().id("waits").max_h(px(164.)).overflow_y_scroll().mx(px(-6.)).px(px(6.));
        for (i, (s, why)) in all.into_iter().enumerate() {
            let art = self.cov(&s.cover, &s.name, 44., 12., cx);
            let (id, busy) = (s.id, sending == Some(s.id));
            let x = hidden(ic(("wait-x", i), "x", tf!("不推《{}》了", s.name), c(INK)), drawer).on_click(cx.listener(move |t, _, _, cx| {
                t.wait.remove(id);
                cx.notify()
            }));
            rows = rows.child(row(("wait", i)).child(art).child(pair(s.name.clone(), why.unwrap_or_else(|| s.artist.clone()))).when(!busy, |d| d.child(x)))
        }
        let head = div().flex().items_center().justify_between().h(px(32.)).child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child(tf!("待推送 {} 首", self.wait.items.len()))).child(state);
        Some(div().flex_none().child(head).child(rows))
    }
}
