//! 设置最底下的“关于”：仓库、作者、许可证
use super::pages::hd;
use super::shell::*;
use super::widgets::{px, *};
use crate::core::tongue::tr;
use gpui_kit::{prelude::*, *};
use std::path::PathBuf;

const OWNER: &str = "tabidachinokaze";
const REPO: &str = "tabidachinokaze/music-party";

/// 随程序装好的文件：Windows 在程序旁边，Linux 在 share/doc 里
fn beside(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let at = if cfg!(windows) { dir.join(name) } else { dir.join("../share/doc/music-party").join(name) };
    at.is_file().then_some(at)
}
/// 有随程序带的就打开那份，没有就看仓库里的
fn read(name: &str, online: &str, cx: &App) {
    match beside(name) {
        Some(path) => cx.open_with_system(&path),
        None => cx.open_url(&format!("https://github.com/{REPO}/blob/main/{online}")),
    }
}

impl Shell {
    pub(super) fn about_links(&self) -> Div {
        let line = |name: &'static str, link: Stateful<Div>| div().flex().items_center().gap(px(16.)).child(sub(name).flex_none().w(px(88.))).child(link.h(px(34.)));
        div()
            .child(hd(tr("关于")))
            .child(line(tr("项目仓库"), txt("about-repo", REPO).on_click(|_, _, cx| cx.open_url(&format!("https://github.com/{REPO}")))))
            .child(line(tr("作者"), txt("about-owner", OWNER).on_click(|_, _, cx| cx.open_url(&format!("https://github.com/{OWNER}")))))
            .child(line(tr("许可证"), txt("about-licence", "AGPL-3.0").on_click(|_, _, cx| read("LICENSE.txt", "LICENSE", cx))))
            .child(line(tr("第三方组件"), txt("about-parts", tr("开源许可")).on_click(|_, _, cx| read("THIRD_PARTY_NOTICES.txt", "THIRD_PARTY_NOTICES.md", cx))).mb(px(8.)))
    }
}
