//! 全局快捷键：窗口不在前面也能用。默认关，注册在托盘那个线程上。
use super::widgets::px;
use super::{shell::*, widgets::*};
use crate::core::desk::{self, Act};
use gpui_kit::{prelude::*, *};

impl Shell {
    pub(super) fn set_keys(&mut self, on: bool, cx: &mut Context<Self>) {
        (self.keys, self.keys_bad) = (on, 0);
        if let Some(d) = &self.desk {
            d.keys(on)
        } else if on {
            self.keys = false;
            self.tell("托盘没有启动，全局快捷键用不了", cx)
        }
        cx.notify()
    }
    /// 从别的窗口按的，主窗口可能看不见，用系统提醒说一声
    pub(super) fn love_key(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.now().cloned().filter(|_| self.acc.is_some()) else { return };
        // 只加不减：看不见的时候不替用户取消
        let done = self.likes.contains(&s.id);
        if !done {
            self.set_like(s.clone(), cx)
        } else if let Some(d) = &self.desk {
            d.tell(&format!("《{}》已经在喜欢里了", s.name))
        }
    }
    pub(super) fn keys_setting(&mut self, cx: &mut Context<Self>) -> Div {
        let label = "全局快捷键";
        let bad: Vec<_> = desk::KEYS.iter().enumerate().filter(|(i, _)| self.keys_bad & (1 << i) != 0).map(|(_, k)| k.2).collect();
        let note = "窗口不在前面也能用，都要按住 Ctrl 和 Alt：P 播放或暂停，左右方向键上一首、下一首，上下方向键调音量，L 喜欢，M 小窗。在一起听里不能切歌。";
        div()
            .child(
                div()
                    .id("set-keys")
                    .role(Role::CheckBox)
                    .aria_label(label)
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(44.))
                    .cursor_pointer()
                    .child(check(self.keys))
                    .child(label)
                    .on_click(cx.listener(|t, _, _, cx| t.set_keys(!t.keys, cx))),
            )
            .child(sub(note).max_w(px(320.)))
            .when(self.keys && !bad.is_empty(), |d| d.child(sub(format!("被别的程序占用，用不了：{}", bad.join("、"))).max_w(px(320.)).text_color(c(0x8A4A12))))
    }
    pub(super) fn key_act(&mut self, a: Act, window: &mut Window, cx: &mut Context<Self>) {
        match a {
            Act::Louder | Act::Softer => {
                let v = self.vol.read(cx).value().start() + if a == Act::Louder { 5. } else { -5. };
                self.set_volume(v, window, cx);
            }
            Act::Love => self.love_key(cx),
            Act::Keys(bad) => {
                self.keys_bad = bad;
                if self.keys && bad != 0 {
                    self.tell("有的快捷键被别的程序占用了，设置里能看到是哪几个", cx)
                }
                cx.notify()
            }
            _ => {}
        }
    }
}
