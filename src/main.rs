#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use gpui_kit::{prelude::*, *};
use music_party::ui::shell::Shell;

fn main() {
    // 已经开着（可能收在托盘里）就把它叫出来，不再开第二个
    let test = std::env::var_os("MP_SILENT").is_some() || std::env::var_os("MP_DEMO").is_some();
    if !test && music_party::core::desk::wake_running() {
        return;
    }
    gpui_kit::application().run(|cx: &mut App| {
        gpui_kit::init(cx);
        let river: Hsla = rgb(0x1B5E78).into();
        let theme = gpui_kit::component::Theme::global_mut(cx);
        theme.primary = river;
        theme.ring = river;
        theme.slider_bar = river;
        theme.tokens.slider_bar = river.into();
        theme.caret = river;
        theme.muted_foreground = rgb(0x4A6672).into();
        theme.foreground = rgb(0x17303B).into();
        theme.font_family = "Microsoft YaHei UI".into();
        let bounds = Bounds::centered(None, size(px(1360.), px(860.)), cx);
        let opened = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(360.), px(600.))),
                titlebar: Some(TitlebarOptions { title: Some("一起听".into()), ..Default::default() }),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| Shell::new(window, cx)),
        );
        cx.spawn(async move |cx| {
            if let Err(e) = opened.await {
                eprintln!("窗口没有打开：{e:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        cx.activate(true);
    });
}
