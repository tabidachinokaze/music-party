//! 设置里的检查更新
use super::pages::hd;
use super::shell::*;
use super::widgets::{px, *};
use crate::core::update::{self, Release};
use crate::core::{api, tongue::tr};
use crate::tf;
use gpui_kit::{prelude::*, *};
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
    /// 打开一会儿后看一次，一直开着就每半天看一次。有新的只说一声，不自己下载
    pub(super) fn watch_updates(&self, cx: &mut Context<Self>) {
        // 上次下载的已经装好，用不着了
        std::thread::spawn(update::tidy);
        cx.spawn(async move |this, cx| {
            let mut wait = 15;
            loop {
                cx.background_executor().timer(Duration::from_secs(wait)).await;
                wait = 12 * 3600;
                if this.update(cx, |t, cx| if t.renew_auto && matches!(t.renew, Renew::Idle | Renew::Latest | Renew::Failed(_, None)) { t.look_up(false, cx) }).is_err() { break }
            }
        })
        .detach()
    }
    /// `asked`：用户自己点的，没有新的也要回一句
    fn look_up(&mut self, asked: bool, cx: &mut Context<Self>) {
        if asked { self.renew = Renew::Looking }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = api::runtime().spawn(update::look()).await.unwrap_or_else(|e| Err(e.to_string()));
            this.update(cx, |t, cx| {
                // 等的时候已经开始下载了
                if matches!(t.renew, Renew::Loading(..) | Renew::Ready(..)) { return }
                t.renew = match r {
                    Ok(Some(r)) => {
                        if !asked { t.tell(tf!("有新版本 {}，在设置里更新", r.version), cx) }
                        Renew::Found(r)
                    }
                    Ok(None) => Renew::Latest,
                    Err(e) if asked => Renew::Failed(e, None),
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
    pub(super) fn renew_setting(&mut self, cx: &mut Context<Self>) -> Div {
        let note = |s: String| sub(s).max_w(px(320.));
        let again = |label: &'static str, cx: &mut Context<Self>| div().flex().child(txt("renew", label).on_click(cx.listener(|t, _, _, cx| t.look_up(true, cx))));
        let mut d = div().child(hd(tr("更新"))).child(div().text_size(px(14.)).child(if let Renew::Latest = self.renew { tf!("现在是 {}，已经是最新的了", update::HERE) } else { tf!("现在是 {}", update::HERE) }));
        d = match &self.renew {
            Renew::Idle => d.child(again(tr("检查更新"), cx)),
            Renew::Looking => d.child(note(tr("正在检查…").into()).h(px(44.)).flex().items_center()),
            Renew::Latest => d.child(again(tr("再检查一次"), cx)),
            Renew::Found(r) => {
                let (r2, page) = (r.clone(), r.page());
                let label = if update::able() { tf!("下载 {}", r.version) } else { tf!("去发布页下载 {}", r.version) };
                d.child(div().flex().gap(px(20.)).child(txt("renew", label).on_click(cx.listener(move |t, _, _, cx| t.download(r2.clone(), cx)))).when(update::able(), |d| d.child(txt("renew-page", tr("看看改了什么")).on_click(cx.listener(move |_, _, _, cx| cx.open_url(&page))))))
            }
            Renew::Loading(r, n) => d.child(note(tf!("正在下载 {}，{}%", r.version, n.load(Relaxed) * 100 / r.size())).h(px(44.)).flex().items_center()),
            Renew::Ready(r, path) => {
                let (r2, p) = (r.clone(), path.clone());
                d.child(div().flex().child(txt("renew", tf!("重新打开，换成 {}", r.version)).on_click(cx.listener(move |t, _, _, cx| t.renew_now(r2.clone(), p.clone(), cx)))))
                    .child(note(if self.room.is_some() { tr("下载好了。换的时候会先退出，也会离开现在的房间。") } else { tr("下载好了。换的时候会先退出，几秒后自己打开。") }.into()).mb(px(8.)))
            }
            Renew::Failed(e, r) => {
                let r = r.clone();
                d.child(note(e.clone())).child(div().flex().child(txt("renew", tr("再试一次")).on_click(cx.listener(move |t, _, _, cx| match r.clone() {
                    Some(r) => t.download(r, cx),
                    None => t.look_up(true, cx),
                }))))
            }
        };
        let label = tr("自动检查更新");
        d.child(div().id("set-renew").role(Role::CheckBox).aria_label(label).flex().items_center().gap(px(10.)).h(px(44.)).cursor_pointer().child(check(self.renew_auto)).child(label).on_click(cx.listener(|t, _, _, cx| {
            t.renew_auto = !t.renew_auto;
            t.save(cx);
            cx.notify()
        })))
        .child(note(tr("只在有新版本时说一声，要不要更新由你定。").into()))
    }
}
