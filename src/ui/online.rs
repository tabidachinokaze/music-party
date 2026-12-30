//! 私信和邀请列表里朋友在不在线。接口一次只能查一个人，所以只查看得见的，一个查完再查下一个。
use super::widgets::px;
use super::{shell::*, widgets::*};
use gpui_kit::{prelude::*, *};
use std::{collections::HashMap, time::{Duration, Instant}};

/// 同一个人多久查一次
const AGAIN: Duration = Duration::from_secs(60);
/// 查到的结果过了这么久就不算数
const STALE: Duration = Duration::from_secs(180);

#[derive(Default)]
pub struct Online {
    known: HashMap<u64, (Option<bool>, Instant)>,
    busy: bool,
    /// 列表里正看得见的朋友，画的时候记下
    pub(super) seen: Vec<u64>,
}
impl Online {
    /// 没查到、没明说、太久没查，都算不知道
    fn at(&self, uid: u64, now: Instant) -> Option<bool> {
        self.known.get(&uid).filter(|(_, t)| now.duration_since(*t) < STALE).and_then(|(on, _)| *on)
    }
    /// 接下来该查谁：正聊着的先查，再从上往下
    fn due(&self, peer: Option<u64>, now: Instant) -> Option<u64> {
        let old = |uid: &u64| self.known.get(uid).is_none_or(|(_, t)| now.duration_since(*t) >= AGAIN);
        peer.into_iter().chain(self.seen.iter().copied()).find(old)
    }
}

impl Shell {
    pub(super) fn is_online(&self, uid: u64) -> Option<bool> {
        self.online.at(uid, Instant::now())
    }
    /// 开着私信或邀请列表、窗口在前台时才查
    pub(super) fn look_online(&mut self, cx: &mut Context<Self>) {
        // 演示数据不联网，截图的窗口又常在后台，不管前后台
        if self.online.busy || !(self.active || self.api.offline) {
            return;
        }
        let inviting = self.dialog == Some(Dialog::Invite);
        if !inviting && self.page != Page::Messages {
            return;
        }
        let peer = self.peer.as_ref().filter(|p| !inviting && p.official.is_none()).map(|p| p.uid);
        let Some(uid) = self.online.due(peer, Instant::now()) else { return };
        self.online.busy = true;
        let a = self.api.clone();
        self.run(cx, async move { a.online(uid).await }, move |t, r, cx| {
            t.online.busy = false;
            t.online.known.insert(uid, (r.ok().flatten(), Instant::now()));
            t.look_online(cx)
        })
    }
    /// 头像，在线的右下角有个绿点
    pub(super) fn live_face(&mut self, uid: u64, url: &str, name: &str, size: f32, cx: &mut Context<Self>) -> Div {
        let on = self.is_online(uid) == Some(true);
        self.dotted(on, PAPER, url, name, size, cx)
    }
    /// `rim` 是头像后面的底色，绿点外面留一圈
    pub(super) fn dotted(&mut self, on: bool, rim: u32, url: &str, name: &str, size: f32, cx: &mut Context<Self>) -> Div {
        let face = self.face(url, name, size, cx);
        div().relative().flex_none().size(px(size)).child(face).when(on, |d| d.child(div().absolute().right(px(-1.)).bottom(px(-1.)).size(px(13.)).rounded_full().border_2().border_color(c(rim)).bg(raw(0x3FA76F))))
    }
}

#[cfg(test)]
mod tests {
    use super::{AGAIN, Online, STALE};
    use std::time::{Duration, Instant};

    #[test]
    fn asks_who_is_talking_first_and_not_too_often() {
        let t = Instant::now();
        let mut o = Online { seen: vec![1, 2, 3], ..Default::default() };
        assert_eq!(o.due(Some(9), t), Some(9));
        o.known.insert(9, (Some(true), t));
        o.known.insert(1, (None, t));
        // 查过没结果的也要等，不连着查
        assert_eq!(o.due(Some(9), t), Some(2));
        o.known.insert(2, (Some(false), t));
        o.known.insert(3, (Some(true), t));
        assert_eq!(o.due(Some(9), t + Duration::from_secs(5)), None);
        assert_eq!(o.due(Some(9), t + AGAIN), Some(9));
        assert_eq!(o.due(None, t + AGAIN), Some(1));
    }
    #[test]
    fn old_answers_do_not_count() {
        let t = Instant::now();
        let mut o = Online::default();
        assert_eq!(o.at(1, t), None);
        o.known.insert(1, (Some(true), t));
        o.known.insert(2, (Some(false), t));
        assert_eq!((o.at(1, t), o.at(2, t)), (Some(true), Some(false)));
        assert_eq!(o.at(1, t + STALE), None);
    }
}
