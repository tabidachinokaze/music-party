//! 定时关闭：到点停掉自己这边的声音，也可以等正在放的这首放完。不离开房间，不退出程序。
use crate::core::tongue::tr;
use crate::tf;
use super::widgets::px;
use super::{shell::*, widgets::*};
use gpui_kit::{prelude::*, *};
use std::time::{Duration, Instant};

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum Sleep {
    #[default]
    Off,
    At(Instant),
    /// 放完这首就停
    Last(u64),
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Now {
    Wait,
    /// 时间到了，但那时没在放
    Drop,
    /// 换成等这首放完
    Hold(u64),
    Stop,
}
impl Sleep {
    /// `song` 为正在放的歌，没在放就没有；`ended` 为刚好放完一首
    fn step(self, now: Instant, song: Option<u64>, ended: bool, whole: bool, room: bool) -> Now {
        match (self, song) {
            (Sleep::Off, _) => Now::Wait,
            (Sleep::At(t), _) if now < t => Now::Wait,
            (Sleep::At(_), None) => Now::Drop,
            (Sleep::At(_), Some(s)) if whole && !ended => Now::Hold(s),
            (Sleep::At(_), _) => Now::Stop,
            (Sleep::Last(_), None) => Now::Wait,
            (Sleep::Last(_), _) if ended => Now::Stop,
            (Sleep::Last(id), Some(s)) if id == s => Now::Wait,
            // 房间换了歌就是上一首完了；自己听时是用户点了别的，改等新的这首
            (Sleep::Last(_), Some(s)) => if room { Now::Stop } else { Now::Hold(s) },
        }
    }
}

impl Shell {
    /// 返回“刚放完的这首之后不要再接着放”
    pub(super) fn sleep_tick(&mut self, ended: bool, cx: &mut Context<Self>) -> bool {
        let song = self.now().filter(|_| self.playing).map(|s| s.id);
        let room = self.mode == Mode::Room;
        match self.sleep.step(Instant::now(), song, ended, self.sleep_whole, room) {
            Now::Wait => return false,
            Now::Drop => self.sleep = Sleep::Off,
            Now::Hold(id) => self.sleep = Sleep::Last(id),
            Now::Stop => {
                self.sleep = Sleep::Off;
                if self.cutting_in() {
                    // 停的是声音，不能换成房间的歌接着响
                    let at = if ended { 0 } else { self.position() };
                    self.rejoin(at, false, cx)
                } else if ended && !room {
                    // 已经放到头：停在这首，下次从头放
                    self.seq += 1;
                    self.hush();
                    (self.playing, self.loading, self.resume_at) = (false, false, 0)
                } else {
                    self.toggle(cx)
                }
                self.tell(if room { tr("定时到了，已停掉你这边的声音") } else { tr("定时到了，已经停下") }, cx);
                return ended && !room;
            }
        }
        false
    }
    /// 图标提示和弹窗里都用这一句
    pub(super) fn sleep_left(&self) -> Option<String> {
        match self.sleep {
            Sleep::Off => None,
            Sleep::At(t) => Some(tf!("还剩 {} 分钟", t.saturating_duration_since(Instant::now()).as_secs().div_ceil(60).max(1))),
            Sleep::Last(_) => Some(tr("放完这首就停").into()),
        }
    }
    pub(super) fn sleep_btn(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let left = self.sleep_left();
        let color = c(if left.is_some() { 0x8A4A12 } else { INK });
        tint(ic(id, "timer", left.map_or(tr("定时关闭").into(), |l| tf!("定时关闭：{}", l)), color)).on_click(cx.listener(|t, _, _, cx| {
            t.dialog = Some(Dialog::Sleep);
            cx.notify()
        }))
    }
    pub(super) fn sleep_body(&mut self, box_: Div, title: impl Fn(&str) -> Div, cx: &mut Context<Self>) -> Div {
        let left = self.sleep_left();
        let note = match (&left, self.mode) {
            (Some(l), _) => l.clone(),
            (None, Mode::Room) => tr("到点只停你这边的声音，不离开房间，其他人照常听。").into(),
            (None, Mode::Solo) => tr("到点自动暂停，程序不会退出。").into(),
        };
        let mut rows = div().flex().flex_col().gap(px(10.));
        for line in [[15u64, 30, 45], [60, 90, 0]] {
            rows = rows.child(div().flex().gap(px(10.)).children(line.map(|m| {
                let on = if m == 0 { matches!(self.sleep, Sleep::Last(_)) } else { matches!(self.sleep, Sleep::At(_)) && self.sleep_min == m };
                let label = if m == 0 { tr("放完这首").to_string() } else { tf!("{} 分钟", m) };
                btn(("sleep", m), label, if on { Tone::Primary } else { Tone::Soft }).flex_1().on_click(cx.listener(move |t, _, _, cx| {
                    if m > 0 {
                        (t.sleep, t.sleep_min) = (Sleep::At(Instant::now() + Duration::from_secs(m * 60)), m)
                    } else if let Some(s) = t.now().filter(|_| t.playing).map(|s| s.id) {
                        t.sleep = Sleep::Last(s)
                    } else {
                        return t.tell(tr("现在没有在放的歌"), cx);
                    }
                    t.dialog = None;
                    t.tell(if m == 0 { tr("放完这首就停").to_string() } else { tf!("{} 分钟后停", m) }, cx)
                }))
            })))
        }
        let label = tr("到点后先把正在放的那首放完");
        let whole = div()
            .id("sleep-whole")
            .role(Role::CheckBox)
            .aria_label(label)
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(44.))
            .cursor_pointer()
            .child(check(self.sleep_whole))
            .child(label)
            .on_click(cx.listener(|t, _, _, cx| {
                t.sleep_whole = !t.sleep_whole;
                cx.notify()
            }));
        let close = tint(ic("sleep-x", "x", tr("关闭"), c(INK))).on_click(cx.listener(|t, _, _, cx| {
            t.dialog = None;
            cx.notify()
        }));
        box_.child(div().flex().items_center().child(title(tr("定时关闭"))).child(close)).child(sub(note)).child(rows).child(
            div().flex().items_center().child(whole).child(div().flex_1()).when(left.is_some(), |d| {
                d.child(txt("sleep-off", tr("取消定时")).on_click(cx.listener(|t, _, _, cx| {
                    (t.sleep, t.dialog) = (Sleep::Off, None);
                    t.tell(tr("定时已取消"), cx)
                })))
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Now, Sleep};
    use std::time::{Duration, Instant};

    #[test]
    fn stops_on_time() {
        let now = Instant::now();
        let (late, soon) = (Sleep::At(now), Sleep::At(now + Duration::from_secs(1)));
        assert_eq!(soon.step(now, Some(1), true, false, false), Now::Wait);
        assert_eq!(late.step(now, Some(1), false, false, false), Now::Stop);
        assert_eq!(late.step(now, None, false, false, false), Now::Drop);
        assert_eq!(late.step(now, Some(1), false, true, false), Now::Hold(1));
        // 到点时刚好放完，不再多放一首
        assert_eq!(late.step(now, Some(1), true, true, false), Now::Stop);
    }
    #[test]
    fn waits_for_the_song() {
        let (now, last) = (Instant::now(), Sleep::Last(1));
        assert_eq!(last.step(now, Some(1), false, false, false), Now::Wait);
        assert_eq!(last.step(now, None, false, false, false), Now::Wait);
        assert_eq!(last.step(now, Some(1), true, false, false), Now::Stop);
        assert_eq!(last.step(now, Some(2), false, false, false), Now::Hold(2));
        assert_eq!(last.step(now, Some(2), false, false, true), Now::Stop);
    }
}
