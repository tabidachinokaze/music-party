//! 待推送的歌。公开房里一个人每分钟只能推一首，多的先排着，到时间再推。
//! 时间从收到上一首的结果算起：服务端记下的时刻只会更早，所以不管网络快慢，两次之间都够一分钟。
use super::model::Song;
use std::time::{Duration, Instant};

/// 多留一秒，服务端按整秒比较也不会差一点
pub const GAP: Duration = Duration::from_secs(61);
/// 一直说太快就不再试，免得没完没了
const TRIES: u8 = 3;

pub struct Item {
    pub song: Song,
    /// 没推成的原因；有原因的先跳过，等用户再试
    pub why: Option<String>,
    tries: u8,
}
pub enum End {
    Pushed,
    /// 还没到时间，比如刚在手机上推过
    TooSoon(String),
    /// 这首推不了，后面的照常
    Refused(String),
    /// 没有明确结果，或者暂时推不了：全部停住
    Lost(String),
}
#[derive(Default)]
pub struct Waiting {
    room: String,
    pub items: Vec<Item>,
    next: Option<Instant>,
    sending: Option<u64>,
    held: bool,
}
impl Waiting {
    /// 换了房间，原来排的就不算数；间隔照旧，不因为换房缩短
    pub fn enter(&mut self, room: &str) {
        if self.room != room {
            *self = Self { room: room.into(), next: self.next, ..Default::default() }
        }
    }
    pub fn is_in(&self, room: &str) -> bool {
        self.room == room
    }
    pub fn has(&self, id: u64) -> bool {
        self.items.iter().any(|i| i.song.id == id)
    }
    /// 已经排着的不重复排；用户又推了新的，停住的也接着走
    pub fn add(&mut self, song: Song) -> bool {
        self.held = false;
        if let Some(i) = self.items.iter_mut().find(|i| i.song.id == song.id) {
            return i.why.take().is_some();
        }
        self.items.push(Item { song, why: None, tries: 0 });
        true
    }
    /// 正在推的那首已经发出去了，收不回来
    pub fn remove(&mut self, id: u64) {
        if self.sending != Some(id) {
            self.items.retain(|i| i.song.id != id)
        }
    }
    pub fn sending(&self) -> Option<u64> {
        self.sending
    }
    /// 有没推成的，或者停住了
    pub fn stuck(&self) -> bool {
        self.held || self.items.iter().any(|i| i.why.is_some())
    }
    pub fn retry(&mut self) {
        self.held = false;
        self.items.iter_mut().for_each(|i| (i.why, i.tries) = (None, 0))
    }
    /// 离下一首还有多久；没有要推的就没有
    pub fn left(&self, now: Instant) -> Option<Duration> {
        (!self.held && self.items.iter().any(|i| i.why.is_none())).then(|| self.next.map_or(Duration::ZERO, |n| n.saturating_duration_since(now)))
    }
    /// 到时间就取出下一首去推，一次只推一首
    pub fn take(&mut self, now: Instant) -> Option<Song> {
        if self.sending.is_some() || self.left(now)? > Duration::ZERO {
            return None;
        }
        let song = self.items.iter().find(|i| i.why.is_none())?.song.clone();
        self.sending = Some(song.id);
        Some(song)
    }
    /// 轮到时发现已经在房间里了
    pub fn skip(&mut self, id: u64) {
        self.sending = None;
        self.remove(id)
    }
    /// `now` 是收到结果的时刻，`slow` 为有间隔的房间
    pub fn done(&mut self, id: u64, now: Instant, slow: bool, end: End) {
        if slow || matches!(end, End::TooSoon(_)) {
            self.next = Some(now + GAP)
        }
        if self.sending != Some(id) {
            return;
        }
        self.sending = None;
        if matches!(end, End::Pushed) {
            return self.remove(id);
        }
        self.held = matches!(end, End::Lost(_));
        let Some(i) = self.items.iter_mut().find(|i| i.song.id == id) else { return };
        match end {
            End::TooSoon(m) => {
                i.tries += 1;
                if i.tries >= TRIES { i.why = Some(m) }
            }
            End::Refused(m) | End::Lost(m) => i.why = Some(m),
            End::Pushed => {}
        }
    }
    /// 演示和测试用：再过多久可以推
    #[cfg(any(test, feature = "shot"))]
    pub fn due_in(&mut self, d: Duration) {
        self.next = Some(Instant::now() + d)
    }
}

/// 服务端是不是在说推得太快。实测结果码是 10000，但不清楚别的拒绝是不是也用它，所以看文字
pub fn too_soon(m: &str) -> bool {
    ["频繁", "太快", "过快", "分钟", "稍后", "秒后", "间隔"].iter().any(|w| m.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(id: u64) -> Song {
        Song { id, ..Default::default() }
    }
    fn full(ids: &[u64]) -> Waiting {
        let mut w = Waiting::default();
        w.enter("r");
        ids.iter().for_each(|i| assert!(w.add(s(*i))));
        w
    }
    const S: Duration = Duration::from_secs(1);

    #[test]
    fn a_minute_counts_from_the_answer() {
        let (mut w, t) = (full(&[1, 2]), Instant::now());
        assert_eq!(w.take(t).unwrap().id, 1);
        // 还没有结果时不推第二首，哪怕已经过了很久
        assert!(w.take(t + 90 * S).is_none());
        // 过了 8 秒才收到结果：服务端可能到第 8 秒才记下
        w.done(1, t + 8 * S, true, End::Pushed);
        assert!(w.take(t + 61 * S).is_none());
        assert!(w.take(t + 68 * S).is_none());
        assert_eq!(w.left(t + 68 * S), Some(S));
        assert_eq!(w.take(t + 69 * S).unwrap().id, 2);
    }
    #[test]
    fn private_rooms_do_not_wait() {
        let (mut w, t) = (full(&[1, 2]), Instant::now());
        w.take(t);
        w.done(1, t, false, End::Pushed);
        assert_eq!(w.take(t).unwrap().id, 2);
    }
    #[test]
    fn too_soon_waits_a_whole_minute_then_gives_up() {
        let (mut w, mut t) = (full(&[1]), Instant::now());
        for _ in 0..3 {
            assert!(!w.stuck());
            assert_eq!(w.take(t).unwrap().id, 1);
            w.done(1, t, false, End::TooSoon("x".into()));
            assert!(w.take(t + 60 * S).is_none());
            t += GAP;
        }
        assert!(w.stuck() && w.take(t).is_none());
    }
    #[test]
    fn refused_is_skipped_and_lost_holds_the_rest() {
        let (mut w, t) = (full(&[1, 2, 3]), Instant::now());
        w.take(t);
        w.done(1, t, false, End::Refused("x".into()));
        assert_eq!(w.take(t).unwrap().id, 2);
        w.done(2, t, false, End::Lost("x".into()));
        // 停住后不自动重发
        assert!(w.take(t + 600 * S).is_none() && w.left(t).is_none());
        w.retry();
        assert_eq!(w.take(t).unwrap().id, 1);
    }
    #[test]
    fn another_room_drops_the_list_but_keeps_the_gap() {
        let (mut w, t) = (full(&[1, 2]), Instant::now());
        w.take(t);
        w.enter("q");
        assert!(w.items.is_empty() && w.sending().is_none());
        // 上一间房里发出去的那首这时才有结果
        w.done(1, t, true, End::Pushed);
        w.add(s(1));
        assert!(w.has(1) && w.take(t + 60 * S).is_none());
        assert!(w.take(t + GAP).is_some());
    }
    #[test]
    fn no_duplicates_and_no_taking_back_what_was_sent() {
        let (mut w, t) = (full(&[1, 2]), Instant::now());
        assert!(!w.add(s(2)));
        w.take(t);
        w.remove(1);
        w.remove(2);
        assert!(w.has(1) && !w.has(2));
    }
    #[test]
    fn knows_the_too_soon_words() {
        // 第一句是 2026-12-31 在公开好友房实测的原文，结果码 10000
        assert!(too_soon("1分钟后可以将这首歌推到播放列表哦") && too_soon("推歌太频繁啦") && too_soon("1分钟内只能推荐一首") && !too_soon("歌曲暂无版权"));
    }
}
