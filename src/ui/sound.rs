//! 设置里和声音、本机文件有关的几项：音量均衡、输出设备、歌曲缓存、崩溃记录
use super::pages::hd;
use super::widgets::px;
use super::{shell::*, widgets::*};
use crate::core::{api, audio, crash, tongue::tr};
use crate::tf;
use gpui_kit::{prelude::*, *};
use std::path::PathBuf;

#[derive(Default)]
pub struct Sound {
    /// 音量均衡
    pub even: bool,
    /// 选定的输出设备：编号和名字。None 为跟随系统
    pub out: Option<[String; 2]>,
    /// 现在接着的设备，打开选择时查
    pub list: Option<Vec<[String; 2]>>,
    /// 歌曲缓存占多少字节
    pub size: Option<u64>,
    pub crashes: Vec<PathBuf>,
}

fn space(n: u64) -> String {
    let mb = n as f64 / (1 << 20) as f64;
    if mb >= 1024. { format!("{:.1} GB", mb / 1024.) } else { format!("{} MB", mb.ceil()) }
}

impl Shell {
    /// 滑块在 `v` 时，真正放出来的音量
    pub(super) fn loudness(&self, v: f32) -> f32 {
        let even = if self.sound.even { self.track.as_ref().map_or_else(Default::default, |t| t.1.loud()).factor() } else { 1. };
        v / 100. * self.soften() * even
    }
    /// 以前缓存的歌没有响度数据，补问一次
    pub(super) fn learn_loud(&mut self, cx: &mut Context<Self>) {
        let Some((id, t)) = self.track.clone().filter(|t| self.sound.even && !self.api.offline && t.1.loud() == Default::default()) else { return };
        let (a, level) = (self.api.clone(), self.level);
        self.run(cx, async move { a.learn(&t, id, level).await }, |t, _, cx| t.revolume(cx))
    }
    /// 进设置页时，和开着时隔一会儿看一次
    pub(super) fn weigh(&mut self, cx: &mut Context<Self>) {
        self.sound.crashes = crash::all();
        let look = cx.background_executor().spawn(async { api::songs_size() });
        self.run(cx, look, |t, n, _| t.sound.size = Some(n))
    }

    pub(super) fn even_setting(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        switch("set-even", tr("音量均衡"), Some(tr("让每首歌差不多响，换歌时不会忽大忽小。").into()), self.sound.even).on_click(cx.listener(|t, _, _, cx| {
            t.sound.even = !t.sound.even;
            t.revolume(cx);
            t.learn_loud(cx);
            cx.notify()
        }))
    }
    /// Linux 上由系统的声音设置给每个程序选设备，那里列出来的才是用户认得的
    pub(super) fn out_setting(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let now = self.sound.out.as_ref().map_or(tr("跟随系统##设备").to_string(), |o| o[1].clone());
        cfg!(windows).then(|| opener("set-out", tr("输出设备"), now).on_click(cx.listener(|t, _, _, cx| {
            t.dialog = Some(Dialog::Output);
            t.sound.list = None;
            let look = cx.background_executor().spawn(async { audio::outputs() });
            t.run(cx, look, |t, l, _| t.sound.list = Some(l));
            cx.notify()
        })))
    }
    pub(super) fn files_setting(&self, cx: &mut Context<Self>) -> Div {
        let size = self.sound.size.map_or(tr("正在算…").into(), space);
        let n = self.sound.crashes.len();
        div()
            .child(hd(tr("本机文件")))
            .child(opener_with("set-cache", tr("歌曲缓存"), tr("最多留 1 GB，满了先删最久没听的。点一下可以清空。"), size).on_click(cx.listener(|t, _, _, cx| {
                t.dialog = Some(Dialog::Cache);
                cx.notify()
            })))
            .when(n > 0, |d| {
                d.child(opener_with("set-crash", tr("崩溃记录"), tr("程序出错时记下的版本和出错位置，只存在这台电脑上。反馈问题时可以附上。"), tf!("{} 份", n)).on_click(cx.listener(|t, _, _, cx| {
                    if let Some(p) = t.sound.crashes.last() { cx.reveal_path(p) }
                })))
            })
    }

    pub(super) fn cache_body(&mut self, box_: Div, title: Div, cx: &mut Context<Self>) -> Div {
        box_.child(title)
            .child(sub(tr("听过的歌下次要重新下载。正在放的这首会留着，歌单和登录不受影响。")))
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(btn("cache-no", tr("取消"), Tone::Soft).flex_1().on_click(cx.listener(|t, _, _, cx| {
                        t.dialog = None;
                        cx.notify()
                    })))
                    .child(btn("cache-yes", tr("清空"), Tone::Primary).flex_1().on_click(cx.listener(|t, _, _, cx| {
                        t.dialog = None;
                        let keep: Vec<PathBuf> = t.track.iter().map(|t| &t.1).chain(&t.ahead_track).map(|t| t.file()).collect();
                        let work = cx.background_executor().spawn(async move { api::clear_songs(&keep) });
                        t.run(cx, work, |t, freed, cx| {
                            t.weigh(cx);
                            t.tell(tf!("清出了 {}", space(freed)), cx)
                        });
                        cx.notify()
                    }))),
            )
    }

    pub(super) fn output_body(&mut self, box_: Div, title: Div, cx: &mut Context<Self>) -> Div {
        let pick = self.sound.out.clone();
        let line = |i: usize, name: String, note: Option<&'static str>, to: Option<[String; 2]>, cx: &mut Context<Self>| {
            let on = to.as_ref().map(|t| &t[0]) == pick.as_ref().map(|p| &p[0]);
            row(("out", i)).role(Role::RadioButton).aria_label(name.clone()).aria_selected(on).cursor_pointer()
                .child(div().flex_1().min_w_0().child(div().truncate().when(on, |d| d.font_weight(FontWeight::BOLD)).child(name)).children(note.map(tiny)))
                .child(div().flex().flex_none().items_center().justify_center().size(px(44.)).when(on, |d| d.child(icon("ok", 20., c(RIVER)))))
                .on_click(cx.listener(move |t, _, _, cx| {
                    t.dialog = None;
                    t.sound.out = to.clone();
                    t.send_out();
                    cx.notify()
                }))
        };
        let mut rows = div().flex().flex_col().child(line(0, tr("跟随系统##设备").into(), Some(tr("系统换到哪个设备，声音就跟到哪个")), None, cx));
        match self.sound.list.clone() {
            None => rows = rows.child(sub(tr("正在取…"))),
            Some(l) => {
                // 选过的那个拔掉了也列着
                let gone = pick.clone().filter(|p| !l.iter().any(|x| x[0] == p[0]));
                for (i, x) in l.into_iter().enumerate() {
                    rows = rows.child(line(i + 1, x[1].clone(), None, Some(x), cx))
                }
                if let Some(p) = gone {
                    rows = rows.child(line(999, p[1].clone(), Some(tr("没有接上，先用系统的，接上后自动换回来")), Some(p), cx))
                }
            }
        }
        let close = tint(ic("out-x", "x", tr("关闭"), c(INK))).on_click(cx.listener(|t, _, _, cx| {
            t.dialog = None;
            cx.notify()
        }));
        box_.child(div().flex().items_center().child(title).child(close)).child(div().id("outs").max_h(px(320.)).overflow_y_scroll().mx(px(-6.)).px(px(6.)).child(rows))
    }
    pub(super) fn send_out(&self) {
        let id = self.sound.out.as_ref().map(|o| o[0].clone());
        self.audio.output(id.clone());
        if let Some(v) = &self.media.voice { v.output(id) }
    }
}
