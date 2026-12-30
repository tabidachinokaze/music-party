//! 邀请好友：先列最近私信过的，再列关注的人。翻到底接着取，搜索时一直取到搜得到或者没有了。
use crate::core::tongue::tr;
use super::widgets::px;
use super::{ease::{End, rolls}, shell::*, widgets::*};
use crate::core::{
    model::{Chat, Friend},
    share,
};
use gpui_kit::{component::input::InputState, prelude::*, *};
use std::collections::BTreeSet;

pub struct Guests {
    pub(super) find: Entity<InputState>,
    list: ScrollHandle,
    follows: Vec<Friend>,
    /// 关注的人下一页从第几个取，没有就是到头了
    next: Option<u64>,
    busy: bool,
    bad: bool,
    /// 每次打开重新取，上次没回来的不再采用
    seq: u64,
}
impl Guests {
    pub(super) fn new(find: Entity<InputState>) -> Self {
        Self { find, list: Default::default(), follows: vec![], next: None, busy: false, bad: false, seq: 0 }
    }
    /// 换了账号
    pub(super) fn reset(&mut self) {
        *self = Self { seq: self.seq + 1, ..Self::new(self.find.clone()) }
    }
}

/// 名单和名字下面的小字。一个人只列一次，歌手和官方账号不列；备注名、昵称都能搜
fn guests(chats: &[Chat], follows: &[Friend], word: &str) -> Vec<(Chat, &'static str)> {
    let word = word.trim().to_lowercase();
    let mut seen: BTreeSet<u64> = chats.iter().map(|c| c.uid).collect();
    let mut out: Vec<_> = chats.iter().filter(|c| c.official.is_none()).map(|c| (c.clone(), tr("最近私信"))).collect();
    for f in follows {
        if seen.insert(f.uid) && !f.official {
            out.push((Chat { uid: f.uid, who: f.name.clone(), nick: f.name.clone(), avatar: f.avatar.clone(), ..Default::default() }, if f.fan { tr("互相关注") } else { tr("已关注") }))
        }
    }
    out.retain(|(c, _)| word.is_empty() || c.who.to_lowercase().contains(&word) || c.nick.to_lowercase().contains(&word));
    out
}

impl Shell {
    pub(super) fn ask_guests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.guests.reset();
        self.guests.next = Some(0);
        self.guests.find.update(cx, |s, cx| s.set_value("", window, cx));
        self.dialog = Some(Dialog::Invite);
        cx.notify()
    }
    fn more_guests(&mut self, cx: &mut Context<Self>) {
        let g = &mut self.guests;
        // 关注的人取完了，再往前翻私信里的
        let Some(from) = g.next else { return self.more_chats(cx) };
        if g.busy {
            return;
        }
        (g.busy, g.bad) = (true, false);
        let (a, me, seq) = (self.api.clone(), self.api.me, g.seq);
        self.run(cx, async move { a.crowd(me, false, from).await }, move |t, r, cx| {
            let g = &mut t.guests;
            if g.seq != seq {
                return;
            }
            g.busy = false;
            match r {
                Ok((l, next)) => {
                    let (had, have): (_, BTreeSet<_>) = (g.follows.len(), g.follows.iter().map(|f| f.uid).collect());
                    g.follows.extend(l.into_iter().filter(|f| !have.contains(&f.uid)));
                    // 一个新的都没有就当到头了，免得原地打转
                    g.next = next.filter(|_| g.follows.len() > had)
                }
                Err(_) => g.bad = true,
            }
            cx.notify()
        });
        cx.notify()
    }

    pub(super) fn guests_body(&mut self, box_: Div, title: Div, fit: Fit, cx: &mut Context<Self>) -> Div {
        let find = self.guests.find.clone();
        let word = find.read(cx).value().to_string();
        let all = guests(&self.chats, &self.guests.follows, &word);
        let here: BTreeSet<u64> = self.room.iter().flat_map(|r| &r.members).filter(|m| !m.left).map(|m| m.uid).collect();
        let end = if self.guests.next.is_some() { End::of(self.guests.busy, self.guests.bad, true) } else { self.chats_end() };
        // 高度固定，搜的时候弹窗不会忽高忽低
        let tall = (fit.h - 290.).clamp(150., 432.);
        let mut list = div().id("friends").size_full().overflow_y_scroll().track_scroll(&self.guests.list).px(px(8.));
        if all.is_empty() && end == End::Done {
            list = list.child(sub(if word.trim().is_empty() { tr("还没有可以邀请的朋友，可以复制链接发给他们。") } else { tr("没有找到这个人") }))
        }
        self.online.seen.clear();
        for (i, (f, note)) in all.into_iter().enumerate() {
            let (sent, inside) = (self.busy.contains(&format!("inv{}", f.uid)), here.contains(&f.uid));
            // 已经在房间里的不用查，肯定在线
            if !inside && Self::in_sight(&self.guests.list, i) {
                self.online.seen.push(f.uid)
            }
            let on = inside || self.is_online(f.uid) == Some(true);
            let face = self.dotted(on, 0xF7FBFC, &f.avatar, &f.who, 40., cx);
            let side = if inside {
                tiny(tr("已在房间")).flex_none().into_any_element()
            } else {
                let to = f.clone();
                btn(("inv", f.uid), if sent { tr("已发送") } else { tr("邀请") }, Tone::Soft).when(sent, |d| d.opacity(0.5).cursor_default()).when(!sent, |d| d.on_click(cx.listener(move |t, _, _, cx| t.invite(&to, cx)))).into_any_element()
            };
            list = list.child(div().flex().flex_none().items_center().gap(px(12.)).h(px(56.)).child(face).child(pair(f.who.clone(), note)).child(side));
        }
        list = list.children(self.end("guests-more", end, rolls(&self.guests.list), |t, cx| t.more_guests(cx), cx));
        box_.child(div().flex().items_center().child(title).child(tint(ic("dlg-x", "x", tr("关闭"), c(INK))).on_click(cx.listener(|t, _, _, cx| {
            t.dialog = None;
            cx.notify()
        }))))
        .child(div().flex().child(field(&find, tr("找朋友")).bg(ca(RIVER, 0.08))))
        .child(div().h(px(tall)).mx(px(-8.)).child(list))
        .child(
            div()
                .flex()
                .gap(px(10.))
                .child(btn("copy", tr("复制邀请链接"), Tone::Soft).flex_1().on_click(cx.listener(|t, _, _, cx| {
                    let Some(u) = t.invite_link(cx) else { return };
                    cx.write_to_clipboard(ClipboardItem::new_string(u));
                    t.tell(tr("链接已复制"), cx)
                })))
                .when(share::QQ, |d| d.child(btn("qq", tr("分享到 QQ"), Tone::Primary).flex_1().on_click(cx.listener(|t, _, _, cx| t.share_qq(cx))))),
        )
    }
    fn invite_link(&mut self, cx: &mut Context<Self>) -> Option<String> {
        let u = self.room.as_ref().map(|r| r.invite_url(self.api.me));
        if u.is_none() {
            self.tell(tr("当前不在房间中"), cx)
        }
        u
    }
    /// 只负责叫出 QQ 的选人窗口。发没发出去这边不知道，所以成功了不提示，弹窗也留着
    fn share_qq(&mut self, cx: &mut Context<Self>) {
        const KEY: &str = "qq";
        let Some(u) = self.invite_link(cx) else { return };
        if self.api.offline {
            return self.tell(tr("演示数据不会打开 QQ"), cx);
        }
        // 连点只叫一次
        if !self.busy.insert(KEY.into()) {
            return;
        }
        let nick = self.me_info.as_ref().map(|p| p.who.name.clone()).filter(|n| !n.trim().is_empty()).or_else(|| self.acc.as_ref().map(|a| a.nickname.clone())).unwrap_or_default();
        let text = share::words(&nick, &u);
        let job = cx.background_executor().spawn(async move { share::to_qq(&text) });
        self.run(cx, job, |t, ok, cx| {
            t.busy.remove(KEY);
            if !ok {
                t.tell(tr("无法打开 QQ，请复制邀请链接"), cx)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Chat, Friend, guests};

    #[test]
    fn everyone_once_and_found_by_either_name() {
        let chat = |uid, who: &str, nick: &str, official| Chat { uid, who: who.into(), nick: nick.into(), official, ..Default::default() };
        let pal = |uid, name: &str, fan, official| Friend { uid, name: name.into(), fan, official, ..Default::default() };
        let chats = [chat(1, "老王", "Wang_01", None), chat(2, "某歌手", "某歌手", Some("歌手"))];
        let follows = [pal(1, "Wang_01", true, false), pal(2, "某歌手", false, false), pal(3, "小满", true, false), pal(4, "官方号", false, true), pal(5, "阿禾", false, false)];
        let see = |w: &str| guests(&chats, &follows, w).into_iter().map(|(c, n)| (c.uid, n)).collect::<Vec<_>>();
        assert_eq!(see(""), [(1, "最近私信"), (3, "互相关注"), (5, "已关注")]);
        assert_eq!(see(" wANG "), [(1, "最近私信")]);
        assert_eq!(see("老"), [(1, "最近私信")]);
        assert!(see("没有").is_empty());
    }
}
