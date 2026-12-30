//! 主窗口上次在哪、多大、是不是最大化
use super::{look, shell::Shell, widgets::check};
use crate::core::{memo::{self, Frame}, tongue::tr};
use gpui_kit::{prelude::*, *};
use std::time::{Duration, Instant};

pub const LEAST: (f32, f32) = (360., 600. + look::TOP);
const USUAL: (f32, f32) = (1360., 860.);

/// 摆在哪里：中间还在某块屏幕上就原样放回；没记过，或那块屏幕拔掉了，就在主屏居中。
/// 比屏幕大时缩到放得下。屏幕是 `(左, 上, 宽, 高)`，第一块是主屏。返回左、上、宽、高和第几块屏幕
fn place(last: Option<[f32; 4]>, screens: &[(f32, f32, f32, f32)]) -> ([f32; 4], usize) {
    let first = screens.first().copied().unwrap_or((0., 0., 1360., 860.));
    let fit = |w: f32, h: f32, s: (f32, f32, f32, f32)| (w.min(s.2).max(LEAST.0), h.min(s.3).max(LEAST.1));
    if let Some([x, y, w, h]) = last {
        let (cx, cy) = (x + w / 2., y + h / 2.);
        if let Some(i) = screens.iter().position(|s| cx >= s.0 && cx < s.0 + s.2 && cy >= s.1 && cy < s.1 + s.3) {
            let s = screens[i];
            let (fw, fh) = fit(w, h, s);
            return ([if fw < w { s.0 } else { x }, if fh < h { s.1 } else { y }, fw, fh], i);
        }
    }
    let (w, h) = last.map_or(USUAL, |l| (l[2], l[3]));
    let (w, h) = fit(w, h, first);
    ([first.0 + (first.2 - w) / 2., first.1 + (first.3 - h) / 2., w, h], 0)
}

/// 演示时不读也不写，除非另外指定了存放的地方
fn real() -> bool {
    std::env::var_os("MP_DEMO").is_none() || std::env::var_os("MP_STATE").is_some()
}
/// 设置里打开了才有上次的
fn kept() -> Option<Frame> {
    (real() && memo::prefs().place).then(memo::frame)
}

/// 主窗口这次该怎么开，在哪块屏幕上
pub fn last(cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let f = kept().unwrap_or_default();
    let mut shown = cx.displays();
    if let Some(main) = cx.primary_display() {
        shown.sort_by_key(|d| d.id() != main.id())
    }
    let screens: Vec<_> = shown.iter().map(|d| d.visible_bounds()).map(|b| (b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into())).collect();
    let ([x, y, w, h], i) = place(f.at, &screens);
    let b = Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) };
    // X11 上界面库最大化得太早，窗口管理器还不认识这个窗口，由 `desk::stay` 去说
    let full = f.full && !(cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_none());
    (if full { WindowBounds::Maximized(b) } else { WindowBounds::Windowed(b) }, shown.get(i).map(|d| d.id()))
}

/// 一个位置留了这么久才算停稳
const STILL: Duration = Duration::from_millis(400);
/// 正在用的窗口，和已经写下的
pub struct Held {
    /// 设置里的开关
    pub on: bool,
    now: Frame,
    /// 上一个停稳过的位置，和换成现在这个的时间
    still: Option<[f32; 4]>,
    since: Instant,
    saved: Frame,
}
impl Held {
    pub fn new() -> Self {
        let last = kept();
        let (on, f) = (last.is_some(), last.unwrap_or_default());
        Self { on, now: f.clone(), still: f.at, since: Instant::now(), saved: f }
    }
    fn moved(&mut self, at: [f32; 4], full: bool, now: Instant) {
        if full {
            // 有的系统先去掉边框、改完大小，才说已经最大化，那几下不算
            if !self.now.full && self.still.is_some() && now.duration_since(self.since) < STILL { self.now.at = self.still }
            self.now.full = true;
        } else {
            if self.now.at != Some(at) {
                let old = self.now.at.replace(at);
                if now.duration_since(self.since) >= STILL { self.still = old }
                self.since = now
            }
            self.now.full = false
        }
    }
}

impl Shell {
    pub(super) fn watch_frame(&self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(target_os = "linux")]
        if let (Some(_), Some(win)) = (self.frame.now.at, super::shell::hwnd(window)) {
            let (b, k) = (window.window_bounds().get_bounds().origin, window.scale_factor());
            let at = [b.x, b.y].map(|v| (f32::from(v) * k).round() as i32);
            crate::core::desk::stay(win, at.into(), self.frame.now.full)
        }
        cx.observe_window_bounds(window, |t, w, _| {
            // 最小化时系统把窗口放到很远的地方，也看不出之前是不是最大化
            if f32::from(w.bounds().origin.x) < -30000. { return }
            // 要用专供保存的这个位置：`bounds()` 和打开时的算法差半个边框，每开一次就会挪一点
            let b = w.window_bounds().get_bounds();
            #[allow(unused_mut)]
            let mut at = [b.origin.x, b.origin.y, b.size.width, b.size.height].map(f32::from);
            #[cfg(target_os = "linux")]
            if let Some((l, t)) = super::shell::hwnd(w).and_then(crate::core::desk::spot) {
                (at[0], at[1]) = (l as f32 / w.scale_factor(), t as f32 / w.scale_factor())
            }
            t.frame.moved(at, w.is_maximized(), Instant::now())
        })
        .detach()
    }
    pub(super) fn frame_setting(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let label = tr("记住窗口的位置和大小");
        div()
            .id("set-place")
            .role(Role::CheckBox)
            .aria_label(label)
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(44.))
            .cursor_pointer()
            .child(check(self.frame.on))
            .child(label)
            .on_click(cx.listener(|t, _, _, cx| {
                t.frame.on = !t.frame.on;
                // 关着的时候没有写过，打开就把现在的写下
                t.frame.saved = Frame::default();
                t.save(cx);
                cx.notify()
            }))
    }
    /// 有变化才写
    pub(super) fn keep_frame(&mut self) {
        if self.frame.on && self.frame.now != self.frame.saved && real() {
            memo::save_frame(&self.frame.now);
            self.frame.saved = self.frame.now.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, Frame, Held, Instant, place};
    const TWO: [(f32, f32, f32, f32); 2] = [(0., 0., 1920., 1040.), (-1280., 0., 1280., 1024.)];

    #[test]
    fn opens_where_it_was() {
        assert_eq!(place(None, &TWO), ([280., 90., 1360., 860.], 0));
        assert_eq!(place(Some([100., 60., 900., 700.]), &TWO), ([100., 60., 900., 700.], 0));
        assert_eq!(place(Some([-1200., 60., 900., 700.]), &TWO), ([-1200., 60., 900., 700.], 1));
        // 自己挪出去一截的，照原样
        assert_eq!(place(Some([1300., 60., 900., 700.]), &TWO), ([1300., 60., 900., 700.], 0));
        // 那块屏幕拔掉了：大小不变，回主屏中间
        assert_eq!(place(Some([-1200., 60., 900., 700.]), &TWO[..1]), ([510., 170., 900., 700.], 0));
        // 换了小屏幕
        assert_eq!(place(Some([0., 0., 1800., 1000.]), &[(0., 0., 1280., 720.)]).0[2..], [1280., 720.]);
    }

    #[test]
    fn remembers_the_size_before_maximizing() {
        let (t, ms) = (Instant::now(), Duration::from_millis);
        let mut h = Held { on: true, now: Frame::default(), still: None, since: t, saved: Frame::default() };
        let (first, a, big) = ([268., 69., 900., 700.], [100., 60., 900., 700.], [0., 0., 1920., 1040.]);
        let max = Frame { at: Some(a), full: true };
        h.moved(first, false, t);
        h.moved(a, false, t + ms(10));
        // 先说最大化，再改大小
        h.moved(a, true, t + ms(2000));
        h.moved(big, true, t + ms(2010));
        assert_eq!(h.now, max);
        // 先去掉边框、改大小，再说最大化
        h.moved(a, false, t + ms(4000));
        h.moved([99., 59., 900., 700.], false, t + ms(5990));
        h.moved(big, false, t + ms(6000));
        h.moved(big, true, t + ms(6010));
        assert_eq!(h.now, max);
        // 拖到屏幕顶上去最大化：还原到拖之前
        h.moved(a, false, t + ms(8000));
        h.moved(first, false, t + ms(9000));
        h.moved(big, true, t + ms(9010));
        assert_eq!(h.now, max);
    }
}
