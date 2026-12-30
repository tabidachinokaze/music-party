//! 快捷键：窗口里的和全局的，都能自己改。全局的默认关，注册在托盘那个线程上，窗口不在前面也能用。
use crate::core::tongue::tr;
use crate::tf;
use super::widgets::px;
use super::{shell::*, widgets::*};
use crate::core::{
    desk::{Act, HOTKEYS},
    keys::{Binds, Chord, JOBS},
};
use gpui_kit::{prelude::*, *};
use std::time::Duration;

/// 这个键现在还按着吗
#[cfg(windows)]
fn held(vk: u32) -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetAsyncKeyState(key: i32) -> i16;
    }
    // 最高位表示现在按着
    unsafe { GetAsyncKeyState(vk as i32) < 0 }
}
#[cfg(not(windows))]
fn held(_: u32) -> bool {
    false
}

fn chord(k: &Keystroke) -> Chord {
    let m = k.modifiers;
    Chord { ctrl: m.control, alt: m.alt, shift: m.shift, win: m.platform, key: k.key.clone() }
}

impl Shell {
    pub(super) fn set_keys(&mut self, on: bool, cx: &mut Context<Self>) {
        (self.keys, self.keys_bad) = (on, 0);
        self.send_keys();
        if on && self.desk.is_none() {
            self.keys = false;
            self.tell(tr("托盘没有启动，全局快捷键用不了"), cx)
        }
        cx.notify()
    }
    /// 把现在的全局快捷键交给系统。正在改键时先都收回来，不然按下去就被系统拿走了
    pub(super) fn send_keys(&self) {
        if let Some(d) = &self.desk {
            d.keys(if self.keys && self.catching.is_none() { self.binds.global() } else { vec![] })
        }
    }

    // —— 改键 ——

    fn catch(&mut self, at: Option<(usize, bool)>, cx: &mut Context<Self>) {
        if self.catching != at {
            self.catching = at;
            self.send_keys();
            cx.notify()
        }
    }
    /// 离开设置页或切到别的程序，就不等了
    pub(super) fn catch_tick(&mut self, cx: &mut Context<Self>) {
        if self.catching.is_some() && (self.page != Page::Settings || !self.active && !super::shell::quiet()) {
            self.catch(None, cx)
        }
    }
    fn caught(&mut self, k: Chord, cx: &mut Context<Self>) {
        let Some((i, all)) = self.catching else { return };
        let plain = k.bare() && !k.shift;
        let to = match k.key.as_str() {
            "escape" if plain => return self.catch(None, cx),
            "backspace" | "delete" if plain => None,
            _ => Some(k),
        };
        // 不合适就说明原因，接着等下一次
        match self.binds.set(i, all, to) {
            Ok(()) => {
                self.toast = None;
                self.catch(None, cx);
                self.save(cx)
            }
            Err(e) => self.tell(e, cx),
        }
    }
    fn wipe_key(&mut self, i: usize, all: bool, cx: &mut Context<Self>) {
        // 清空不会和别的键冲突
        _ = self.binds.set(i, all, None);
        self.catching = None;
        self.send_keys();
        self.save(cx);
        cx.notify()
    }
    fn reset_keys(&mut self, cx: &mut Context<Self>) {
        self.binds = Binds::default();
        self.catching = None;
        self.send_keys();
        self.save(cx);
        self.tell(tr("快捷键都恢复成默认的了"), cx)
    }

    fn key_cell(&self, i: usize, all: bool, w: f32, cx: &mut Context<Self>) -> AnyElement {
        let job = &JOBS[i];
        let cell = div().flex_none().w(px(w)).h(px(34.));
        if all && !Binds::can(i) {
            return cell.into_any_element();
        }
        let (k, wait) = (self.binds.get(i, all), self.catching == Some((i, all)));
        let bad = all && self.keys && k.is_some() && self.keys_bad & (1 << i) != 0;
        let label = if wait { tr("按下新的组合键").to_string() } else { k.as_ref().map_or(tr("未设置").into(), |k| k.show()) };
        let place = if all { tr("全局") } else { tr("窗口里") };
        cell.id((if all { "key-all" } else { "key-here" }, i))
            .group("key")
            .relative()
            .role(Role::Button)
            .aria_label(tf!("{}，{}：{}{}", tr(job.name), place, label, if bad { tr("，被别的程序占用") } else { "" }))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .cursor_pointer()
            .text_size(px(13.))
            .truncate()
            .map(|d| if wait { d.border_color(c(LAMP)).bg(ca(LAMP, 0.2)) } else { d.border_color(transparent_black()).bg(sf(0.6)).hover(|s| s.bg(sf(0.95))) })
            .text_color(if bad { c(LOVE) } else if k.is_some() || wait { c(INK) } else { c(SUB) })
            // 全局的没打开时淡一些，仍然可以先改好
            .when(all && !self.keys && !wait, |d| d.opacity(0.6))
            .child(label)
            // 清空：指着这一格或正在改的时候才出现
            .when(k.is_some(), |d| {
                d.child(
                    ic_of(if all { ("wipe-all", i) } else { ("wipe-here", i) }, "x", 12., tr("清空"), c(SUB))
                        .absolute()
                        .right(px(5.))
                        .top(px(4.))
                        .size(px(24.))
                        .when(!wait, |d| d.invisible().group_hover("key", |s| s.visible()))
                        .hover(|s| s.bg(ca(RIVER, 0.16)))
                        .on_click(cx.listener(move |t, _, _, cx| {
                            cx.stop_propagation();
                            t.wipe_key(i, all, cx)
                        })),
                )
            })
            .on_click(cx.listener(move |t, _, _, cx| t.catch(if wait { None } else { Some((i, all)) }, cx)))
            .when(wait, |d| {
                d.on_mouse_down_out(cx.listener(move |t, _, _, cx| {
                    // 点的是另一格时，那一格自己会接过去
                    if t.catching == Some((i, all)) { t.catch(None, cx) }
                }))
            })
            .into_any_element()
    }

    /// 设置页的“快捷键”一整块
    pub(super) fn keys_setting(&mut self, fit: Fit, cx: &mut Context<Self>) -> Div {
        let wide = fit.inner >= 1000.;
        let gap = if fit.phone() { 8. } else { 12. };
        let one = if wide { (fit.inner - 72.) / 2. } else { fit.inner.min(560.) };
        let name = if fit.phone() { 84. } else { 120. };
        let cell = ((one - name - gap * 2.) / 2.).min(168.);
        let head = || div().flex().items_center().gap(px(gap)).h(px(32.)).child(sub("").w(px(name)).flex_none()).child(sub(tr("窗口里")).w(px(cell)).flex_none().text_center()).when(HOTKEYS, |d| d.child(sub(tr("全局")).w(px(cell)).flex_none().text_center()));
        // 左边是播放和进度，右边是其余的
        let half = if wide { 5 } else { JOBS.len() };
        let mut cols = div().flex().gap(px(72.));
        for rows in [0..half, half..JOBS.len()] {
            if rows.is_empty() {
                continue;
            }
            let mut col = div().w(px(one)).flex_none().child(head());
            for i in rows {
                col = col.child(div().flex().items_center().gap(px(gap)).h(px(42.)).child(div().w(px(name)).flex_none().child(tr(JOBS[i].name))).child(self.key_cell(i, false, cell, cx)).when(HOTKEYS, |d| d.child(self.key_cell(i, true, cell, cx))));
            }
            cols = cols.child(col)
        }
        let bad: Vec<_> = self.binds.global().into_iter().filter(|(i, _)| self.keys_bad & (1 << i) != 0).map(|(_, k)| k.show()).collect();
        let label = tr("打开全局快捷键，窗口不在前面也能用");
        div()
            .flex_none()
            .child(div().flex().items_center().min_h(px(44.)).child(h2(tr("快捷键"))))
            .child(sub(tr("点一下格子，再按新的组合键，按 Esc 不改。不想要的，点格子右边的 × 清空，也可以按 Backspace。")).max_w(px(720.)))
            .when(HOTKEYS, |d| d.child(switch("set-keys", label, None, self.keys).on_click(cx.listener(|t, _, _, cx| t.set_keys(!t.keys, cx)))))
            .when(self.keys && !bad.is_empty(), |d| d.child(sub(tf!("被别的程序占用，用不了：{}。换一个键就行。", bad.join(tr("、")))).max_w(px(720.)).text_color(c(LOVE))))
            .child(cols)
            .when(!self.binds.0.is_empty(), |d| d.child(div().flex().child(txt("keys-reset", tr("都恢复成默认的")).on_click(cx.listener(|t, _, _, cx| t.reset_keys(cx))))))
    }

    // —— 按下以后 ——

    /// 从别的窗口按的，主窗口可能看不见，用系统提醒说一声
    fn love_key(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.now().cloned().filter(|_| self.acc.is_some()) else { return };
        // 只加不减：看不见的时候不替用户取消
        let done = self.likes.contains(&s.id);
        if !done {
            self.set_like(s.clone(), cx)
        } else if let Some(d) = &self.desk {
            d.tell(&tf!("《{}》已经在喜欢里了", s.name))
        }
    }
    /// 前后跳 5 秒
    fn hop(&mut self, ahead: bool, cx: &mut Context<Self>) {
        if self.now().is_none() {
            return;
        }
        if self.mode == Mode::Room {
            return self.tell(tr("房间的进度大家共用，不能快进或后退"), cx);
        }
        let at = self.position();
        let end = self.now().map_or(0, |s| s.ms).saturating_sub(1000);
        self.jump(if ahead { (at + 5000).min(end).max(at) } else { at.saturating_sub(5000) }, cx)
    }
    /// 全局快捷键和托盘那边送来的
    pub(super) fn key_act(&mut self, a: Act, window: &mut Window, cx: &mut Context<Self>) {
        match a {
            Act::Louder | Act::Softer => {
                let v = self.vol.read(cx).value().start() + if a == Act::Louder { 5. } else { -5. };
                self.set_volume(v, window, cx);
            }
            Act::Back | Act::Ahead => self.hop(a == Act::Ahead, cx),
            Act::Love => self.love_key(cx),
            Act::Keys(bad) => {
                let fresh = bad & !self.keys_bad != 0;
                self.keys_bad = bad;
                if self.keys && fresh {
                    self.tell(tr("有的快捷键被别的程序占用了，设置里标红的就是"), cx)
                }
                cx.notify()
            }
            _ => {}
        }
    }
    /// 窗口里按下了键
    pub(super) fn play_key(&mut self, e: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = chord(&e.keystroke);
        if self.page == Page::Login {
            return;
        }
        if self.catching.is_some() {
            return self.caught(k, cx);
        }
        let typing = self.typing(window, cx);
        if k.key == "escape" && k.bare() && !k.shift && e.action.is_none() && !typing && (self.menu.is_some() || self.drawer || self.note_of.is_some() || self.dialog.is_some()) {
            return self.side_back(window, cx);
        }
        let Some(act) = self.binds.find(&k) else { return };
        if act == Act::Find {
            // 正打着字，单个字母还是打字
            if self.dialog.is_none() && !(typing && k.bare()) {
                self.menu = None;
                self.go(Page::Search, cx);
                self.kw.update(cx, |s, cx| s.focus(window, cx));
            }
            return;
        }
        // 输入框自己要用的键不抢
        if e.action.is_some() || typing && k.bare() || self.menu.is_some() || self.dialog.is_some() {
            return;
        }
        match act {
            Act::Louder | Act::Softer => {
                self.key_act(act, window, cx);
                let v = self.vol.read(cx).value().start();
                return self.tell(tf!("音量 {}%", format!("{:.0}", v)), cx);
            }
            Act::Back | Act::Ahead => return self.hop(act == Act::Ahead, cx),
            _ => {}
        }
        // 按住不放会连续触发，松开之前只认第一下
        if self.key_held {
            return;
        }
        if let Some(vk) = k.vk() {
            self.key_held = true;
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(30)).await;
                    if !held(vk) {
                        return this.update(cx, |t, _| t.key_held = false).ok();
                    }
                }
            })
            .detach();
        }
        match act {
            Act::Love => if let Some(s) = self.now().cloned() { self.like(&s, cx) },
            Act::Prev | Act::Next if self.mode == Mode::Room => self.tell(tr("在一起听里不能直接切歌，可以请求切歌"), cx),
            _ => self.on_act(act, window, cx),
        }
    }
}
