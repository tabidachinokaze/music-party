#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use gpui_kit::{prelude::*, *};
use music_party::core::{desk, outside};
use music_party::ui::{MatchCancellations, shell::Shell};

fn main() {
    // 已经开着（可能收在托盘里）就把它叫出来，不再开第二个
    let test = std::env::var_os("MP_SILENT").is_some() || std::env::var_os("MP_DEMO").is_some();
    let asked = outside::given(std::env::args().skip(1));
    if (!test || asked.is_some()) && desk::wake_running(asked.as_deref()) {
        return;
    }
    if let Some(url) = asked {
        outside::leave(url)
    }
    let cancellations = MatchCancellations::default();
    let pending = cancellations.clone();
    gpui_kit::application().run(move |cx: &mut App| {
        gpui_kit::init(cx);
        music_party::ui::look::paint_kit(false, cx);
        let bounds = Bounds::centered(None, size(px(1360.), px(860.)), cx);
        let opened = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(360.), px(600. + music_party::ui::look::TOP))),
                titlebar: Some(TitlebarOptions { title: Some("一起听".into()), appears_transparent: true, ..Default::default() }),
                ..Default::default()
            },
            cx,
            move |window, cx| cx.new(|cx| Shell::new(window, cx, pending)),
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
    cancellations.finish(std::time::Duration::from_secs(3));
}
