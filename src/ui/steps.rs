//! “我的”里的听歌足迹。
use crate::core::tongue::tr;
use crate::tf;
use super::widgets::px;
use super::{profile::small, shell::*, widgets::*};
use crate::core::model::Steps;
use gpui_kit::{prelude::*, *};

/// 足迹这一栏的样子
#[derive(Default)]
pub struct Trace {
    got: Option<Steps>,
    busy: bool,
    /// 看这个月，不是这周
    month: bool,
    /// 鼠标停在哪张图的第几根上
    over: Option<(&'static str, usize)>,
}

/// 分钟数写成话；上百小时就不写零头
fn span(mins: u64) -> String {
    match (mins / 60, mins % 60) {
        (0, m) => tf!("{} 分钟", m),
        (h @ 100.., _) => tf!("{} 小时", h),
        (h, 0) => tf!("{} 小时", h),
        (h, m) => tf!("{} 小时 {} 分", h, m),
    }
}
/// “2026-12-29”的月和日
fn date(s: &str) -> (u32, u32) {
    let mut p = s.split('-').skip(1).map(|x| x.parse().unwrap_or(0));
    (p.next().unwrap_or(0), p.next().unwrap_or(0))
}

/// 一根柱子：下面的字、停上去的说明、多少
struct Bar {
    foot: String,
    tip: String,
    n: u64,
}

impl Shell {
    pub(super) fn load_steps(&mut self, cx: &mut Context<Self>) {
        if self.trace.busy {
            return;
        }
        self.trace.busy = true;
        let a = self.api.clone();
        self.run(cx, async move { a.steps().await }, |t, r, cx| {
            t.trace.busy = false;
            match r {
                Ok(s) => t.trace.got = Some(s),
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }
    /// 一排柱子。最后一根是眼下这一天或这一年，用灯色
    fn bars(&self, key: &'static str, all: Vec<Bar>, every: usize, cx: &mut Context<Self>) -> Div {
        const TALL: f32 = 120.;
        let top = all.iter().map(|b| b.n).max().unwrap_or(0).max(1) as f32;
        let last = all.len().saturating_sub(1);
        let tight = all.len() > 12;
        let mut out = div().flex().w_full().max_w(px(if tight { 620. } else { 64. * all.len() as f32 }));
        for (i, b) in all.into_iter().enumerate() {
            let on = self.trace.over == Some((key, i));
            let color = if i == last { c(LAMP) } else { ca(RIVER, if on { 0.75 } else { 0.42 }) };
            let h = if b.n == 0 { 2. } else { (b.n as f32 / top * TALL).max(4.) };
            out = out.child(
                div()
                    .id((key, i))
                    .aria_label(b.tip)
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    // 柱子和字都靠左，和上面的文字对齐
                    .items_start()
                    .gap(px(6.))
                    .on_hover(cx.listener(move |t, on: &bool, _, cx| {
                        if *on {
                            t.trace.over = Some((key, i))
                        } else if t.trace.over == Some((key, i)) {
                            t.trace.over = None
                        }
                        cx.notify()
                    }))
                    .child(div().h(px(TALL)).w_full().flex().items_end().child(div().w(relative(if tight { 0.64 } else { 0.42 })).h(px(h)).rounded(px(if tight { 3. } else { 6. })).bg(color)))
                    // 柱子密时隔几根写一个
                    .child(div().h(px(18.)).flex().whitespace_nowrap().text_size(px(12.)).text_color(c(SUB)).child(if i % every == 0 { b.foot } else { String::new() })),
            )
        }
        out
    }
    pub(super) fn steps_body(&mut self, out: Div, cx: &mut Context<Self>) -> Div {
        let Some(s) = self.trace.got.clone() else {
            return if self.trace.busy { out.child(sub(tr("正在取…"))) } else { out.child(div().flex().child(txt("steps-retry", tr("没有取到，再试一次")).on_click(cx.listener(|t, _, _, cx| t.load_steps(cx))))) };
        };
        let month = self.trace.month;
        let one = if month { &s.month } else { &s.week };
        let days: Vec<_> = one.each.iter().map(|(d, n)| {
            let (m, d) = date(d);
            Bar { foot: if month { d.to_string() } else { format!("{m}/{d}") }, tip: tf!("{} 月 {} 日，{}", m, d, span(*n)), n: *n }
        }).collect();
        let years: Vec<_> = s.years.iter().map(|y| Bar { foot: y.year.to_string(), tip: tf!("{} 年，{}，放了 {} 次", y.year, span(y.secs / 60), y.plays), n: y.secs / 60 }).collect();
        let over = |key: &str, all: &[Bar]| self.trace.over.filter(|o| o.0 == key).and_then(|o| all.get(o.1)).map(|b| b.tip.clone());
        // 停在柱子上时，同一行换成那一天的
        let day_line = over("st-day", &days).unwrap_or_else(|| if one.mins == 0 { tr("还没有记录").into() } else { tf!("一共 {}，听了 {} 天", span(one.mins), one.days) });
        let year_line = over("st-year", &years).unwrap_or_else(|| tf!("累计 {}", span(s.total / 60)));
        let head = |t: &str| div().text_size(px(16.)).font_weight(FontWeight::BOLD).child(t.to_string());
        let pick = small(vec![("st-week", tr("这周").into(), !month), ("st-month", tr("这个月").into(), month)], |i, t: &mut Self, cx| {
            (t.trace.month, t.trace.over) = (i == 1, None);
            cx.notify()
        }, cx);
        let day_bars = self.bars("st-day", days, if month { 5 } else { 1 }, cx);
        let year_bars = (!years.is_empty()).then(|| self.bars("st-year", years, 1, cx));
        out.child(
            div()
                .flex()
                .flex_col()
                .gap(px(28.))
                .pt(px(8.))
                .child(div().child(div().flex().items_center().gap(px(22.)).child(head(tr("每天"))).child(pick)).child(sub(day_line).mb(px(12.))).child(day_bars))
                .children(year_bars.map(|b| div().child(head(tr("每年"))).child(sub(year_line).mt(px(6.)).mb(px(12.))).child(b)))
                .child(sub(tr("数据来自网易云，包含你在所有设备上听的。"))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{date, span};

    #[test]
    fn words() {
        assert_eq!((span(0), span(59), span(60), span(436), span(6042)), ("0 分钟".into(), "59 分钟".into(), "1 小时".into(), "7 小时 16 分".into(), "100 小时".into()));
        assert_eq!((date("2026-12-09"), date("")), ((12, 9), (0, 0)));
    }
}
