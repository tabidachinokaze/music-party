//! 把真正听了多久报给网易云。默认不报，每个账号在设置里自己打开；只算声音真的在走的时间。
use crate::core::tongue::tr;
use crate::tf;
use super::widgets::px;
use super::{shell::*, widgets::*};
use gpui_kit::{prelude::*, *};
use std::time::{Duration, Instant};

/// 听够这么久才报，和本机的最近播放一致
const ENOUGH: Duration = Duration::from_secs(10);

/// 这一次播放听了多久
#[derive(Default)]
pub struct Tally {
    song: u64,
    name: String,
    total: u64,
    heard: Duration,
    /// 上次看时放到哪里
    last: Option<(u64, Instant)>,
    at: u64,
    begun: bool,
}
impl Tally {
    /// 进度往前走了多少就算多少，但不超过实际过去的时间：拖动跳过的、暂停的都不算
    fn hear(&mut self, pos: u64, now: Instant) {
        if let Some((at, then)) = self.last {
            self.heard += Duration::from_millis(pos.saturating_sub(at)).min(now.saturating_duration_since(then))
        }
        (self.last, self.at) = (Some((pos, now)), pos)
    }
    fn done(&self) -> bool {
        self.total > 0 && self.at + 2000 >= self.total
    }
}

impl Shell {
    pub(super) fn reporting(&self) -> bool {
        self.acc.is_some() && self.api.me != 0 && self.report.contains(&self.api.me)
    }

    pub(super) fn count_time(&mut self, cx: &mut Context<Self>) {
        if !self.reporting() {
            return;
        }
        if !self.playing || !self.ready || self.loading {
            self.tally.last = None;
            return;
        }
        let Some((song, total)) = self.now().map(|s| (s.id, s.ms)) else { return };
        if self.tally.song != song {
            self.end_count(cx);
            (self.tally.song, self.tally.total) = (song, total);
            self.tally.name = self.now().map(|s| s.name.clone()).unwrap_or_default()
        }
        self.tally.hear(self.audio.position(), Instant::now());
        if self.tally.heard >= ENOUGH && !self.tally.begun {
            self.tally.begun = true;
            let a = self.api.clone();
            self.run(cx, async move { a.report_start(song).await }, |t, r, _| t.report_bad = r.err().map(|e| e.to_string()))
        }
    }

    /// 这一次播放结束：换歌、重放、换账号。失败不重发，免得重复计数
    pub(super) fn end_count(&mut self, cx: &mut Context<Self>) {
        let one = std::mem::take(&mut self.tally);
        if !one.begun || !self.reporting() {
            return;
        }
        let (a, id, secs, done) = (self.api.clone(), one.song, one.heard.as_secs(), one.done());
        self.run(cx, async move { a.report_play(id, secs, done).await }, move |t, r, _| match r {
            Ok(()) => (t.report_bad, t.report_ok) = (None, Some((one.name, secs))),
            Err(e) => t.report_bad = Some(e.to_string()),
        })
    }

    pub(super) fn report_setting(&mut self, cx: &mut Context<Self>) -> Div {
        let on = self.reporting();
        let note = match &self.report_bad {
            Some(why) if on => tf!("最近一次没有报上去：{}", why),
            _ => tr("只对当前账号有效，听满 10 秒才报。听过的歌会进网易云的最近播放和听歌排行，也会影响推荐。").into(),
        };
        let last = self.report_ok.as_ref().filter(|_| on).map(|(name, secs)| sub(tf!("最近一次报了 {} 秒：《{}》", secs, name)).max_w(px(320.)).truncate());
        let label = tr("把听歌时长报给网易云");
        div()
            .child(
                div()
                    .id("set-report")
                    .role(Role::CheckBox)
                    .aria_label(label)
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(44.))
                    .cursor_pointer()
                    .child(check(on))
                    .child(label)
                    .on_click(cx.listener(|t, _, _, cx| {
                        let me = t.api.me;
                        if t.reporting() { t.report.retain(|u| *u != me) } else { t.report.push(me) }
                        // 从打开那一刻起才算；关掉时没报的就不报了
                        (t.tally, t.report_bad, t.report_ok) = Default::default();
                        cx.notify()
                    })),
            )
            .child(sub(note).max_w(px(320.)))
            .children(last)
    }
}

#[cfg(test)]
mod tests {
    use super::Tally;
    use std::time::{Duration, Instant};

    #[test]
    fn counts_only_what_was_heard() {
        let (t0, mut t) = (Instant::now(), Tally { total: 200_000, ..Default::default() });
        let at = |ms| t0 + Duration::from_millis(ms);
        t.hear(60_000, at(0)); // 从中间开始放
        t.hear(60_250, at(250));
        t.hear(150_000, at(500)); // 往后拖
        t.hear(20_000, at(750)); // 往回拖
        t.hear(20_250, at(1000));
        assert_eq!(t.heard.as_millis(), 750);
        t.last = None; // 暂停很久
        t.hear(20_250, at(90_000));
        t.hear(20_500, at(90_250));
        t.hear(20_500, at(95_000)); // 卡住不动
        assert_eq!(t.heard.as_millis(), 1000);
        assert!(!t.done());
        t.hear(198_500, at(95_250));
        assert!(t.done());
    }
}
