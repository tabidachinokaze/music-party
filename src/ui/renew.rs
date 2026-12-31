//! 检查更新：设置里的一栏，和有新版本时的弹窗
use super::pages::hd;
use super::shell::*;
use super::widgets::{px, *};
use crate::core::update::{self, Release};
use crate::core::{api, tongue::{self, Tongue, tr}};
use crate::tf;
use gpui_kit::{prelude::*, *};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

#[derive(Default)]
pub(super) enum Renew {
    #[default]
    Idle,
    Looking,
    Latest,
    Found(Release),
    Loading(Release, Arc<AtomicU64>),
    Ready(Release, PathBuf),
    Failed(String, Option<Release>),
}

impl Shell {
    /// 打开一会儿后看一次，一直开着就每半天看一次。有新的弹窗说明，不自己下载
    pub(super) fn watch_updates(&self, cx: &mut Context<Self>) {
        // 上次下载的已经装好，用不着了
        std::thread::spawn(update::tidy);
        cx.spawn(async move |this, cx| {
            let mut wait = 15;
            loop {
                cx.background_executor().timer(Duration::from_secs(wait)).await;
                wait = 12 * 3600;
                if this.update(cx, |t, cx| if t.renew_auto && matches!(t.renew, Renew::Idle | Renew::Latest | Renew::Found(_) | Renew::Failed(_, None)) { t.look_up(false, cx) }).is_err() { break }
            }
        })
        .detach()
    }
    /// `asked`：用户自己点的，没有新的也要回一句
    pub(super) fn look_up(&mut self, asked: bool, cx: &mut Context<Self>) {
        if asked { self.renew = Renew::Looking }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = api::runtime().spawn(update::look()).await.unwrap_or_else(|e| Err(e.to_string()));
            this.update(cx, |t, cx| {
                // 等的时候已经开始下载了
                if matches!(t.renew, Renew::Loading(..) | Renew::Ready(..)) { return }
                let had = if let Renew::Found(r) = &t.renew { Some(r.version.clone()) } else { None };
                t.renew = match r {
                    Ok(Some(r)) => {
                        // 自己看到的，同一个版本这次打开期间只弹一次
                        t.renew_due |= asked || had.as_ref() != Some(&r.version) && t.renew_skip != r.version;
                        Renew::Found(r)
                    }
                    Ok(None) => Renew::Latest,
                    Err(e) if asked => Renew::Failed(e, None),
                    // 之前看到的还算数
                    Err(_) if had.is_some() => return,
                    Err(_) => Renew::Idle,
                };
                cx.notify()
            })
            .ok();
        })
        .detach()
    }
    fn download(&mut self, r: Release, cx: &mut Context<Self>) {
        if !update::able() { return cx.open_url(&r.page()) }
        let done = Arc::new(AtomicU64::new(0));
        self.renew = Renew::Loading(r.clone(), done.clone());
        cx.notify();
        let (want, seen) = (r.clone(), done.clone());
        let job = api::runtime().spawn(async move { update::fetch(want, &seen).await });
        cx.spawn(async move |this, cx| {
            // 进度每四分之一秒看一眼
            while !job.is_finished() {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() { return }
            }
            let got = job.await.unwrap_or_else(|e| Err(e.to_string()));
            this.update(cx, |t, cx| {
                t.renew = match got {
                    Ok(path) => Renew::Ready(r, path),
                    Err(e) => Renew::Failed(e, Some(r)),
                };
                // 收起来下载的，好了或断了都再说一声
                t.renew_due = true;
                cx.notify()
            })
            .ok();
        })
        .detach()
    }
    fn renew_now(&mut self, r: Release, path: PathBuf, cx: &mut Context<Self>) {
        match update::install(&path) {
            Ok(()) => self.quit(cx),
            Err(e) => {
                self.renew = Renew::Failed(e, Some(r));
                cx.notify()
            }
        }
    }
    /// 不打断别的弹窗，也不盖住全屏歌词；开着小窗时等主窗口回来
    pub(super) fn show_renew(&mut self, cx: &mut Context<Self>) {
        if self.dialog == Some(Dialog::Renew) {
            self.renew_due = false
        }
        if self.renew_due && self.dialog.is_none() && self.page != Page::Lyrics && !self.mini.on {
            self.open_renew(cx)
        }
    }
    fn open_renew(&mut self, cx: &mut Context<Self>) {
        self.renew_due = false;
        self.renew_scroll.set_offset(Default::default());
        self.dialog = Some(Dialog::Renew);
        cx.notify()
    }
    pub(super) fn renew_body(&mut self, box_: Div, title: impl Fn(&str) -> Div, fit: Fit, cx: &mut Context<Self>) -> Div {
        let r = match &self.renew {
            Renew::Found(r) | Renew::Loading(r, _) | Renew::Ready(r, _) | Renew::Failed(_, Some(r)) => r.clone(),
            _ => return box_.child(title(tr("更新"))).child(btn("renew-off", tr("关闭"), Tone::Soft).on_click(cx.listener(Self::close_dialog))),
        };
        let able = update::able();
        let size = format!("{} MB", r.size().div_ceil(1 << 20));
        let from = if able { tf!("现在是 {}，安装包 {}", update::HERE, size) } else { tf!("现在是 {}", update::HERE) };
        let notes = parse(section(&r.notes.replace("\r\n", "\n"), matches!(tongue::now(), Tongue::Hans | Tongue::Hant)));
        let mut list = div().id("renew-notes").max_h(px((fit.h - 300.).clamp(110., 360.))).overflow_y_scroll().track_scroll(&self.renew_scroll).flex().flex_col().gap(px(8.)).line_height(px(22.));
        if notes.is_empty() {
            let page = r.page();
            list = list.child(sub(tr("没有取到更新内容。"))).child(div().flex().child(txt("renew-page", tr("到发布页看")).h(px(32.)).on_click(cx.listener(move |_, _, _, cx| cx.open_url(&page)))))
        }
        for (i, l) in notes.into_iter().enumerate() {
            let bold = HighlightStyle { font_weight: Some(FontWeight::BOLD), ..Default::default() };
            let words = StyledText::new(l.text).with_highlights(l.bold.into_iter().map(|r| (r, bold)));
            list = list.child(match l.kind {
                Kind::Head => div().flex_none().when(i > 0, |d| d.mt(px(6.))).text_size(px(15.)).font_weight(FontWeight::BOLD).child(words),
                Kind::Item => div().flex_none().flex().gap(px(10.)).child(div().flex_none().size(px(5.)).mt(px(8.5)).rounded_full().bg(ca(RIVER, 0.5))).child(div().flex_1().min_w_0().child(words)),
                Kind::Text => div().flex_none().child(words),
            })
        }
        // 下面还有就淡出去，看得出能往下翻
        let more = -self.renew_scroll.offset().y + px(2.) < self.renew_scroll.max_offset().y;
        let line = || div().flex().items_center().min_h(px(32.));
        let two = || div().flex().gap(px(12.));
        let later = |cx: &mut Context<Self>| btn("renew-later", tr("以后再说"), Tone::Soft).flex_1().on_click(cx.listener(Self::close_dialog));
        let (state, foot) = match &self.renew {
            Renew::Loading(_, n) => {
                let part = n.load(Relaxed) as f32 / r.size() as f32;
                let bar = div().flex_1().h(px(6.)).rounded_full().bg(ca(RIVER, 0.16)).child(div().h_full().w(relative(part.clamp(0., 1.))).rounded_full().bg(solid()));
                (line().gap(px(14.)).child(bar).child(sub(format!("{}%", (part * 100.) as u32)).flex_none().w(px(36.)).text_right()), two().child(btn("renew-hide", tr("后台下载"), Tone::Soft).flex_1().on_click(cx.listener(Self::close_dialog))))
            }
            Renew::Ready(r, path) => {
                let (r, p) = (r.clone(), path.clone());
                let note = if self.room.is_some() { tr("下载好了。换的时候会先退出，也会离开现在的房间。") } else { tr("下载好了。换的时候会先退出，几秒后自己打开。") };
                (line().child(sub(note)), two().child(later(cx)).child(btn("renew-go", tr("重新打开并更新"), Tone::Primary).flex_1().on_click(cx.listener(move |t, _, _, cx| t.renew_now(r.clone(), p.clone(), cx)))))
            }
            Renew::Failed(e, _) => (line().child(sub(e.clone())), two().child(later(cx)).child(btn("renew-go", tr("再试一次"), Tone::Primary).flex_1().on_click(cx.listener(move |t, _, _, cx| t.download(r.clone(), cx))))),
            _ => {
                let v = r.version.clone();
                let on = self.renew_skip == v;
                let tick = div().id("renew-skip").role(Role::CheckBox).aria_label(tr("这个版本不再提醒")).flex().items_center().gap(px(10.)).h(px(32.)).cursor_pointer().child(check(on)).child(tr("这个版本不再提醒")).on_click(cx.listener(move |t, _, _, cx| {
                    t.renew_skip = if on { String::new() } else { v.clone() };
                    t.save(cx);
                    cx.notify()
                }));
                (line().child(tick), two().child(later(cx)).child(btn("renew-go", if able { tr("下载更新") } else { tr("去发布页下载") }, Tone::Primary).flex_1().on_click(cx.listener(move |t, _, _, cx| {
                    if !able { t.dialog = None }
                    t.download(r.clone(), cx)
                }))))
            }
        };
        let name = match &self.renew { Renew::Found(r) | Renew::Loading(r, _) | Renew::Ready(r, _) | Renew::Failed(_, Some(r)) => r.version.clone(), _ => String::new() };
        box_.child(div().child(title(&tf!("有新版本 {}", name))).child(sub(from).mt(px(2.)))).child(div().relative().child(list).when(more, |d| {
            let bg = c(0xF7FBFC);
            d.child(div().absolute().left_0().right_0().bottom_0().h(px(28.)).bg(linear_gradient(0., linear_color_stop(bg, 0.), linear_color_stop(bg.opacity(0.), 1.))))
        })).child(state).child(foot)
    }
    pub(super) fn renew_setting(&mut self, cx: &mut Context<Self>) -> Div {
        let note = |s: String| sub(s).max_w(px(320.));
        let again = |label: &'static str, cx: &mut Context<Self>| div().flex().child(txt("renew", label).on_click(cx.listener(|t, _, _, cx| t.look_up(true, cx))));
        // 细节都在弹窗里
        let see = |label: String, cx: &mut Context<Self>| div().flex().child(txt("renew", label).on_click(cx.listener(|t, _, _, cx| t.open_renew(cx))));
        let mut d = div().child(hd(tr("更新"))).child(div().text_size(px(14.)).child(if let Renew::Latest = self.renew { tf!("现在是 {}，已经是最新的了", update::HERE) } else { tf!("现在是 {}", update::HERE) }));
        d = match &self.renew {
            Renew::Idle => d.child(again(tr("检查更新"), cx)),
            Renew::Looking => d.child(note(tr("正在检查…").into()).h(px(44.)).flex().items_center()),
            Renew::Latest => d.child(again(tr("再检查一次"), cx)),
            Renew::Found(r) => d.child(see(tf!("有新版本 {}，看看更新了什么", r.version), cx)),
            Renew::Loading(r, n) => d.child(see(tf!("正在下载 {}，{}%", r.version, n.load(Relaxed) * 100 / r.size()), cx)),
            Renew::Ready(r, _) => d.child(see(tf!("重新打开，换成 {}", r.version), cx)),
            Renew::Failed(e, r) => {
                let r = r.clone();
                d.child(note(e.clone())).child(div().flex().child(txt("renew", tr("再试一次")).on_click(cx.listener(move |t, _, _, cx| match r.clone() {
                    Some(r) => t.download(r, cx),
                    None => t.look_up(true, cx),
                }))))
            }
        };
        d.child(switch("set-renew", tr("自动检查更新"), Some(tr("有新版本时弹窗告诉你改了什么，要不要更新由你定。").into()), self.renew_auto).on_click(cx.listener(|t, _, _, cx| {
            t.renew_auto = !t.renew_auto;
            t.save(cx);
            cx.notify()
        })))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Head,
    Item,
    Text,
}
#[derive(Debug, PartialEq)]
struct Para {
    kind: Kind,
    text: String,
    bold: Vec<Range<usize>>,
}
/// 发布说明前半是中文，分隔线后面是英文
fn section(all: &str, chinese: bool) -> &str {
    match all.split_once("\n---\n") {
        Some((zh, en)) => if chinese { zh } else { en },
        None => all,
    }
}
/// 发布说明只用到标题、列表、加粗和链接，不为它带一个 Markdown 库
fn parse(text: &str) -> Vec<Para> {
    let mut out: Vec<Para> = vec![];
    // 上面隔了空行，另起一段
    let mut fresh = true;
    for l in text.lines() {
        let l = l.trim();
        if l.is_empty() {
            fresh = true;
            continue;
        }
        // 大标题就是版本号，弹窗上已经有了
        if l.starts_with("# ") { continue }
        let whole = l.strip_prefix("**").and_then(|l| l.strip_suffix("**")).filter(|l| !l.contains("**"));
        let (kind, words) = if let Some(h) = l.strip_prefix("##") {
            (Kind::Head, h.trim_start_matches('#').trim())
        } else if let Some(h) = whole {
            (Kind::Head, h)
        } else if let Some(i) = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")) {
            (Kind::Item, i.trim())
        } else {
            (Kind::Text, l)
        };
        let (words, bold) = plain(words);
        match out.last_mut().filter(|p| kind == Kind::Text && !fresh && p.kind != Kind::Head) {
            // 同一段折了行
            Some(p) => {
                p.text.push(' ');
                let at = p.text.len();
                p.text.push_str(&words);
                p.bold.extend(bold.into_iter().map(|r| r.start + at..r.end + at))
            }
            None => out.push(Para { kind, text: words, bold }),
        }
        fresh = false
    }
    out
}
/// 去掉记号，记下哪几段要加粗；链接只留文字
fn plain(s: &str) -> (String, Vec<Range<usize>>) {
    let (mut out, mut bold, mut open) = (String::new(), vec![], None);
    let mut rest = s;
    while let Some(ch) = rest.chars().next() {
        if let Some(r) = rest.strip_prefix("**") {
            match open.take() {
                Some(a) => {
                    bold.push(a..out.len());
                    // 中文标点自己带着空，后面不用再空一格
                    rest = if out.ends_with(['。', '，', '：', '；', '！', '？']) { r.trim_start() } else { r };
                    continue;
                }
                None => open = Some(out.len()),
            }
            rest = r;
            continue;
        }
        if let Some((word, r)) = rest.strip_prefix('[').and_then(|r| r.split_once("](")).filter(|(w, _)| !w.contains(['[', ']'])).and_then(|(w, r)| Some((w, r.split_once(')')?.1))) {
            out.push_str(word);
            rest = r;
            continue;
        }
        if ch != '`' { out.push(ch) }
        rest = &rest[ch.len_utf8()..]
    }
    bold.retain(|r: &Range<usize>| !r.is_empty());
    (out, bold)
}

#[cfg(test)]
mod tests {
    use super::{Kind, parse, plain, section};

    #[test]
    fn reads_release_notes() {
        let l = parse("# Music Party 9.9.9\n\n开头一句\n接着说\n\n**界面**\n\n- **弹窗。** 看`更新`\n- 见[说明](https://x.y/z)\n  第二行\n\n## 其他\n末尾");
        let got: Vec<_> = l.iter().map(|p| (p.kind, p.text.as_str())).collect();
        assert_eq!(got, [(Kind::Text, "开头一句 接着说"), (Kind::Head, "界面"), (Kind::Item, "弹窗。看更新"), (Kind::Item, "见说明 第二行"), (Kind::Head, "其他"), (Kind::Text, "末尾")]);
        assert_eq!(&l[2].text[l[2].bold[0].clone()], "弹窗。");
        // 没写完的记号不出错
        assert_eq!(plain("a **b [c](d"), ("a b [c](d".into(), vec![]));
        assert!(parse("").is_empty());
    }
    /// 随这一版发布的说明，中英文都要能显示
    #[test]
    fn shows_our_own_notes_in_both_languages() {
        let all = include_str!("../../docs/RELEASE-NOTES.md").replace("\r\n", "\n");
        for zh in [true, false] {
            let l = parse(section(&all, zh));
            assert!(l.iter().any(|p| p.kind == Kind::Item) && l.iter().all(|p| !p.text.contains("**") && !p.text.starts_with("---")));
            assert_eq!(l.iter().any(|p| p.text.contains('，')), zh);
        }
    }
}
