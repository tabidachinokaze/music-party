#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use gpui_kit::{prelude::*, *};
use music_party::core::{crash, desk, memo, outside, startup, tongue};
use music_party::ui::{MatchCancellations, frame, shell::Shell};

/// 藏起窗口、小窗置顶、歌词不挡鼠标，这些 Wayland 都不给普通程序做，所以有 X11（含 XWayland）就用它
#[cfg(target_os = "linux")]
fn prefer_x11() {
    if std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty()) && std::env::var_os("MP_WAYLAND").is_none() {
        // 刚启动，还没有别的线程
        unsafe { std::env::remove_var("WAYLAND_DISPLAY") }
    }
}

/// 查画面问题用：界面库的提示写到标准错误。正式版没有
#[cfg(any(debug_assertions, feature = "shot"))]
fn log_gpui() {
    struct Out;
    impl log::Log for Out {
        fn enabled(&self, m: &log::Metadata) -> bool {
            ["gpui", "wgpu"].iter().any(|n| m.target().starts_with(n))
        }
        fn log(&self, r: &log::Record) {
            if self.enabled(r.metadata()) {
                eprintln!("{} {}: {}", r.level(), r.target(), r.args())
            }
        }
        fn flush(&self) {}
    }
    if std::env::var_os("MP_LOG").is_some() && log::set_logger(&Out).is_ok() {
        log::set_max_level(log::LevelFilter::Info)
    }
}

fn main() {
    #[cfg(any(debug_assertions, feature = "shot"))]
    log_gpui();
    #[cfg(target_os = "linux")]
    prefer_x11();
    // 卸载程序来叫的：撤掉自启和邀请链接的登记
    if std::env::args().any(|a| a == "--forget") {
        startup::forget();
        #[cfg(windows)]
        desk::forget();
        return outside::forget();
    }
    crash::watch();
    // 开机时自己启动的不弹窗口；已经开着就不用管
    let tray = startup::in_tray();
    if tray && desk::running() {
        return;
    }
    // 已经开着（可能收在托盘里）就把它叫出来，不再开第二个
    let test = std::env::var_os("MP_SILENT").is_some() || std::env::var_os("MP_DEMO").is_some();
    let asked = outside::given(std::env::args().skip(1));
    if (!test || asked.is_some()) && desk::wake_running(asked.as_deref()) {
        return;
    }
    if let Some(url) = asked {
        outside::leave(url)
    }
    if std::env::var_os("MP_DEMO").is_none() { tongue::settle(&memo::prefs().lang) }
    let cancellations = MatchCancellations::default();
    let pending = cancellations.clone();
    gpui_kit::application().run(move |cx: &mut App| {
        gpui_kit::init(cx);
        music_party::ui::look::paint_kit(false, cx);
        let (bounds, display_id) = frame::last(cx);
        let opened = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(bounds),
                display_id,
                window_min_size: Some(size(px(frame::LEAST.0), px(frame::LEAST.1))),
                app_id: Some("music-party".into()),
                icon: desk::window_icon(),
                window_decorations: cfg!(target_os = "linux").then_some(WindowDecorations::Client),
                show: !tray,
                focus: !tray,
                titlebar: Some(TitlebarOptions { title: Some(tongue::tr("一起听").into()), appears_transparent: true, ..Default::default() }),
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
        if !tray { cx.activate(true) }
    });
    cancellations.finish(std::time::Duration::from_secs(3));
}
