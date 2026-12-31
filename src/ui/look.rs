//! 外观：浅色与深色、缩放、自定义背景。颜色和尺寸函数读这里的全局值。
use crate::core::tongue::{self, tr};
use crate::tf;
use super::{shell::*, widgets::*};
use super::widgets::px;
use crate::core::wall;
use gpui_kit::{prelude::*, *};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
};

static DARK: AtomicBool = AtomicBool::new(false);
static ZOOM: AtomicU32 = AtomicU32::new(1000);

pub fn dark() -> bool {
    DARK.load(Relaxed)
}
pub fn zoom() -> f32 {
    ZOOM.load(Relaxed) as f32 / 1000.
}
pub const ZOOMS: [u32; 6] = [80, 90, 100, 110, 125, 150];

/// 标题栏多高。它没有自己的底，页面背景一直铺到窗口顶上
pub const BAR: f32 = 36.;
/// 页面顶上本来就有留白，和标题栏叠掉一截；页面实际往下让了这么多
pub const TOP: f32 = 20.;

/// 实际倍数：窗口放不下最小版面（360×600，另加标题栏）时自动收小
fn fits(want: u32, w: f32, h: f32) -> f32 {
    (want as f32 / 100.).min(w / 360.).min(h / (600. + TOP)).max(0.5)
}

/// 两个窗口各用各的倍数，都在自己画之前定
pub(super) fn zoom_to(z: f32, window: &mut Window) {
    ZOOM.store((z * 1000.).round() as u32, Relaxed);
    window.set_rem_size(gpui_kit::px(16. * z))
}

/// 程序图标
pub fn mark() -> Arc<Image> {
    static PIC: std::sync::LazyLock<Arc<Image>> = std::sync::LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("../../assets/icon.png").to_vec())));
    PIC.clone()
}

/// 自定义背景
#[derive(Default)]
pub struct Wall {
    raw: Option<Arc<image::RgbImage>>,
    pic: Option<Arc<RenderImage>>,
    pub busy: bool,
    seq: u64,
}
impl Wall {
    pub fn on(&self) -> bool {
        self.raw.is_some()
    }
}

/// 窗口边框跟着变色；界面库只看系统设置
#[cfg(not(windows))]
fn title_bar(_: &Window, _: bool) {}
#[cfg(windows)]
fn title_bar(window: &Window, dark: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(hwnd: isize, attr: u32, value: *const i32, size: u32) -> i32;
    }
    if let Ok(RawWindowHandle::Win32(h)) = HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        let on = dark as i32;
        // 20 = DWMWA_USE_IMMERSIVE_DARK_MODE；旧系统不认识时返回错误，不影响使用
        unsafe { DwmSetWindowAttribute(h.hwnd.get(), 20, &on, 4) };
    }
}

/// 输入框、滑块、提示这些现成组件的颜色
pub fn paint_kit(dark: bool, cx: &mut App) {
    use gpui_kit::component::{Theme, ThemeMode};
    DARK.store(dark, Relaxed);
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    Theme::update(cx, |t| {
        let main = c(RIVER);
        (t.primary, t.ring, t.slider_bar, t.caret) = (main, main, main, main);
        t.tokens.slider_bar = main.into();
        t.muted_foreground = c(if dark { SUB } else { 0x4A6672 });
        t.foreground = c(INK);
        t.font_family = crate::core::tongue::face().into();
        if dark {
            t.popover_foreground = c(INK);
            t.slider_thumb = c(INK);
            t.tokens.slider_thumb = c(INK).into();
            t.popover = c(0xF7FBFC);
            t.tokens.popover = c(0xF7FBFC).into();
        }
    });
}

/// 窗口里能画东西的大小。Linux 自绘边框时，窗口四周有一圈是阴影，界面库已经把内容往里收了
pub fn room(window: &Window) -> Size<Pixels> {
    let s = window.viewport_size();
    let Decorations::Client { tiling: t } = window.window_decorations() else { return s };
    if cfg!(windows) { return s }
    let side = window.client_inset().unwrap_or(gpui_kit::px(20.)) + gpui_kit::px(1.);
    let lost = |a: bool, b: bool| side * (!a as u8 + !b as u8) as f32;
    size(s.width - lost(t.left, t.right), s.height - lost(t.top, t.bottom))
}

/// 除了 Windows，标题栏上的拖动和按钮系统不管，自己来
const BY_HAND: bool = cfg!(not(windows));
/// 标题栏：空白处拖动窗口、双击最大化；右边三个按钮交给系统处理，悬停最大化时能出贴靠布局
pub(super) fn bar(deep: bool, window: &Window, cx: &mut Context<Shell>) -> Div {
    let ink = if deep { wt(0.92) } else { c(INK) };
    let key = |id: &'static str, name: &str, label: &'static str, area: WindowControlArea| {
        let shut = area == WindowControlArea::Close;
        // 能点的地方连成一片，关闭一直到窗口最角上；圆底只在悬停时出现
        div().id(id).group(id).role(Role::Button).aria_label(label).occlude().flex().flex_none().items_center().justify_center().w(px(if shut { 48. } else { 42. })).when(shut, |d| d.pr(px(6.))).h(px(BAR)).window_control_area(area).on_mouse_down(MouseButton::Left, |_, w, cx| {
            w.prevent_default();
            // Windows 的按钮由系统处理，这里拦下来系统就收不到按下了
            if BY_HAND { cx.stop_propagation() }
        }).when(BY_HAND, |d| d.on_click(cx.listener(move |t, _, w, cx| match area {
            WindowControlArea::Min => w.minimize_window(),
            WindowControlArea::Max => w.zoom_window(),
            _ => t.close_window(w, cx),
        }))).child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(30.))
                .rounded_full()
                .group_hover(id, move |s| if shut { s.bg(raw(0xC24A38)) } else if deep { s.bg(wt(0.16)) } else { s.bg(ca(RIVER, 0.16)) })
                .child(icon(name, 16., ink)),
        )
    };
    let big = window.is_maximized();
    // 没有合成器的 X11 桌面会给窗口配上系统标题栏，按钮就不重复放了
    let own = !BY_HAND || matches!(window.window_decorations(), Decorations::Client { .. });
    let keys = [
        key("win-min", "win-min", tr("最小化"), WindowControlArea::Min),
        key("win-max", if big { "win-back" } else { "win-max" }, if big { tr("还原") } else { tr("最大化") }, WindowControlArea::Max),
        key("win-x", "win-x", tr("关闭"), WindowControlArea::Close),
    ];
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(BAR))
        .flex()
        .justify_end()
        .window_control_area(WindowControlArea::Drag)
        .when(BY_HAND && own, |d| {
            // 按住移动了才算拖。一按下就交出去的话，双击的第二下会被窗口管理器收走
            d.on_mouse_down(MouseButton::Left, cx.listener(|t, e: &MouseDownEvent, w, _| {
                t.grab = e.click_count == 1;
                if e.click_count == 2 { w.zoom_window() }
            }))
            .on_mouse_move(cx.listener(|t, e: &MouseMoveEvent, w, _| {
                if std::mem::take(&mut t.grab) && e.pressed_button == Some(MouseButton::Left) { w.start_window_move() }
            }))
            .on_mouse_down(MouseButton::Right, |e, w, _| w.show_window_menu(e.position))
        })
        .when(own, |d| d.children(keys))
}

impl Shell {
    /// 按选择重新上色。0 浅色，1 深色，2 跟随系统
    pub fn recolor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on = match self.theme {
            0 => false,
            1 => true,
            _ => matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark),
        };
        paint_kit(on, cx);
        title_bar(window, on);
        cx.notify()
    }
    /// 每次渲染前定下倍数
    pub(super) fn rescale(&self, window: &mut Window) {
        let s = room(window);
        let z = fits(self.zoom, f32::from(s.width), f32::from(s.height));
        zoom_to(z, window)
    }
    pub(super) fn set_zoom(&mut self, z: u32, cx: &mut Context<Self>) {
        if self.zoom != z {
            self.zoom = z;
            self.tell(tf!("缩放 {}%", z), cx)
        }
    }
    /// Ctrl 加减号逐档缩放，Ctrl 0 还原
    pub(super) fn zoom_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) {
        if !k.modifiers.control || k.modifiers.alt {
            return;
        }
        let i = ZOOMS.iter().position(|z| *z >= self.zoom).unwrap_or(2);
        match k.key.as_str() {
            "=" | "+" => self.set_zoom(ZOOMS[(i + 1).min(ZOOMS.len() - 1)], cx),
            "-" => self.set_zoom(ZOOMS[i.saturating_sub(1)], cx),
            "0" => self.set_zoom(100, cx),
            _ => {}
        }
    }

    // —— 背景图片 ——

    pub fn pick_wall(&mut self, cx: &mut Context<Self>) {
        let ask = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(tr("用作背景").into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(p))) = ask.await {
                if let Some(p) = p.into_iter().next() {
                    this.update(cx, |t, cx| t.use_wall(p, true, cx)).ok();
                }
            }
        })
        .detach()
    }
    pub(super) fn use_wall(&mut self, path: std::path::PathBuf, keep: bool, cx: &mut Context<Self>) {
        self.make_wall(
            move || {
                let img = wall::read(&path)?;
                if keep {
                    wall::keep(&img)?
                }
                Ok(Some(Arc::new(img)))
            },
            cx,
        )
    }
    /// 启动时接上次的背景
    pub(super) fn load_wall(&mut self, cx: &mut Context<Self>) {
        self.make_wall(|| Ok(wall::kept().map(Arc::new)), cx)
    }
    /// 换了模糊程度，重做一遍
    pub(super) fn reblur(&mut self, cx: &mut Context<Self>) {
        let raw = self.wall.raw.clone();
        self.make_wall(move || Ok(raw), cx)
    }
    fn make_wall(&mut self, get: impl FnOnce() -> Result<Option<Arc<image::RgbImage>>, String> + Send + 'static, cx: &mut Context<Self>) {
        self.wall.seq += 1;
        self.wall.busy = true;
        let (seq, blur) = (self.wall.seq, self.wall_blur);
        let work = cx.background_executor().spawn(async move { get().map(|r| r.map(|r| (wall::soften(&r, blur), r))) });
        cx.spawn(async move |this, cx| {
            let made = work.await;
            this.update(cx, |t, cx| {
                if t.wall.seq != seq {
                    return;
                }
                t.wall.busy = false;
                match made {
                    Ok(Some((pic, raw))) => {
                        t.drop_wall(cx);
                        t.wall.raw = Some(raw);
                        t.wall.pic = Some(Arc::new(RenderImage::new(vec![image::Frame::new(pic)])))
                    }
                    Ok(None) => {}
                    Err(e) => t.tell(e, cx),
                }
                cx.notify()
            })
            .ok();
        })
        .detach();
        cx.notify()
    }
    fn drop_wall(&mut self, cx: &mut Context<Self>) {
        self.wall.raw = None;
        if let Some(old) = self.wall.pic.take() {
            cx.drop_image(old, None)
        }
    }
    fn clear_wall(&mut self, cx: &mut Context<Self>) {
        self.wall.seq += 1;
        self.wall.busy = false;
        self.drop_wall(cx);
        if !self.api.offline {
            wall::forget()
        }
        cx.notify()
    }
    /// 背景图和压在上面的底色；底色保证文字看得清
    pub(super) fn wall_layer(&self, base: Hsla) -> Option<Div> {
        let pic = self.wall.pic.clone()?;
        let veil = [0.62, 0.75, 0.87][self.wall_veil.min(2) as usize];
        Some(div().absolute().inset_0().child(img(pic).absolute().inset_0().size_full().object_fit(ObjectFit::Cover)).child(div().absolute().inset_0().bg(base.opacity(veil))))
    }

    pub(super) fn speak(&mut self, want: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.lang = want.into();
        let old = tongue::now();
        tongue::settle(want);
        self.save(cx);
        if tongue::now() != old {
            self.retitle(w, cx);
            // 有些说明是取回来时就写好的，重新取一遍
            if self.acc.is_some() { self.boot(cx) }
        }
        cx.notify()
    }
    /// 换了语言：字体、窗口标题和输入框里的提示不会自己变
    pub(super) fn retitle(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.recolor(w, cx);
        w.set_window_title(tr("一起听"));
        for (i, hint) in [
            (&self.kw, tr("歌名、歌手，或一句歌词")),
            (&self.say, tr("说点什么")),
            (&self.dm, tr("写点什么")),
            (&self.pick, tr("搜歌名或歌手")),
            (&self.link, tr("粘贴朋友发来的邀请链接")),
            (&self.seed_in, tr("搜歌名或歌手")),
            (&self.add_in, tr("找歌单")),
            (&self.guests.find, tr("找朋友")),
            (&self.name_in, tr("给歌单起个名字")),
            (&self.note_in, tr("写评论，大家都能看到")),
        ] {
            i.update(cx, |i, cx| i.set_placeholder(hint, w, cx))
        }
        self.about_in.update(cx, |i, cx| i.set_placeholder(tr("写几句简介，可以留空"), w, cx));
        if let Some(d) = &self.desk { d.look(self.shown_look.clone(), self.heard_at()) }
    }

    /// 设置页的“外观”
    pub(super) fn look_settings(&mut self, cx: &mut Context<Self>) -> Div {
        let name = |s: &'static str| div().mt(px(8.)).font_weight(FontWeight::MEDIUM).child(s);
        let line = || div().flex().flex_wrap().gap_x(px(24.));
        let mut theme = line();
        for (i, label) in [tr("浅色"), tr("深色"), tr("跟随系统")].into_iter().enumerate() {
            theme = theme.child(tab(label, label, self.theme == i as u8, 14.).on_click(cx.listener(move |t, _, w, cx| {
                t.theme = i as u8;
                t.recolor(w, cx)
            })));
        }
        let mut tongues = line().child(tab("lang-auto", tr("跟随系统"), self.lang.is_empty(), 14.).on_click(cx.listener(|t, _, w, cx| t.speak("", w, cx))));
        for (_, id, label) in tongue::ALL {
            tongues = tongues.child(tab(id, label, self.lang == id, 14.).on_click(cx.listener(move |t, _, w, cx| t.speak(id, w, cx))));
        }
        let mut zoom = line();
        for (z, label) in ZOOMS.into_iter().zip(["80%", "90%", "100%", "110%", "125%", "150%"]) {
            zoom = zoom.child(tab(label, label, self.zoom == z, 14.).on_click(cx.listener(move |t, _, _, cx| t.set_zoom(z, cx))));
        }
        let on = self.wall.on();
        let pick = if self.wall.busy { tr("正在处理…") } else if on { tr("换一张图片") } else { tr("选一张图片") };
        let mut back = line().child(txt("wall-pick", pick).on_click(cx.listener(|t, _, _, cx| if !t.wall.busy { t.pick_wall(cx) })));
        if on {
            back = back.child(txt("wall-off", tr("恢复默认背景")).on_click(cx.listener(|t, _, _, cx| t.clear_wall(cx))))
        }
        let out = div().flex_1().min_w(px(280.)).child(div().flex().items_center().min_h(px(44.)).child(h2(tr("外观")))).child(div().font_weight(FontWeight::MEDIUM).child(tr("主题"))).child(theme).child(name("语言 / Language")).child(tongues).child(name(tr("缩放"))).child(zoom).child(sub(tr("也可以按 Ctrl 加减号，Ctrl 0 还原。"))).child(name(tr("背景图片")).mt(px(16.))).child(back);
        if !on {
            return out.child(sub(tr("PNG、JPEG 或 WebP，20 MB 以内。")));
        }
        let (mut blur, mut veil) = (line(), line());
        for (i, label) in [tr("不模糊"), tr("轻微模糊"), tr("明显模糊")].into_iter().enumerate() {
            blur = blur.child(tab(label, label, self.wall_blur == i as u8, 14.).on_click(cx.listener(move |t, _, _, cx| {
                t.wall_blur = i as u8;
                t.reblur(cx)
            })));
        }
        for (i, label) in [tr("图片明显"), tr("适中"), tr("图片淡")].into_iter().enumerate() {
            veil = veil.child(tab(label, label, self.wall_veil == i as u8, 14.).on_click(cx.listener(move |t, _, _, cx| {
                t.wall_veil = i as u8;
                cx.notify()
            })));
        }
        out.child(blur).child(veil)
    }
}

#[cfg(test)]
mod tests {
    use super::fits;

    #[test]
    fn zoom_never_breaks_the_smallest_layout() {
        assert_eq!(fits(150, 1360., 860.), 860. / 620.);
        assert_eq!(fits(150, 1360., 1000.), 1.5);
        assert_eq!(fits(150, 360., 620.), 1.);
        assert_eq!(fits(80, 1360., 860.), 0.8);
    }
}
