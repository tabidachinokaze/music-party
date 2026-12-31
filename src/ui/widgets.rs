//! 颜色、尺寸与通用小组件。
use crate::core::tongue::{Tongue, now};
use crate::tf;
use super::{icons, look::{dark, zoom}, motion::{SOFT, ease}, shell::Shell};
use crate::core::model::{Card, Kind};
use gpui_kit::component::{
    input::{Input, InputState},
    tooltip::Tooltip,
};
use gpui_kit::{prelude::*, *};
use std::{f32::consts::TAU, sync::Arc};

pub const INK: u32 = 0x17303B;
pub const RIVER: u32 = 0x1B5E78;
pub const LINK: u32 = 0x174F66;
pub const LAMP: u32 = 0xF0A868;
pub const LAMP_INK: u32 = 0x3A220E;
pub const SUB: u32 = 0x354B55;
pub const LOVE: u32 = 0xA5452E;
pub const PAPER: u32 = 0xDCE8EC;
/// 深色主题的底色
pub const NIGHT: u32 = 0x12252F;

/// 尺寸：按缩放倍数放大。遮住界面库的同名函数，各文件要显式引入
pub fn px(v: f32) -> Pixels {
    gpui_kit::px(v * zoom())
}

/// 不随主题变的颜色
pub fn raw(hex: u32) -> Hsla {
    rgb(hex).into()
}
/// 随主题变的颜色：这里列出的是文字、图标、线条和浮面，深色时换成对应的浅字或深面
pub fn c(hex: u32) -> Hsla {
    raw(if !dark() {
        hex
    } else {
        match hex {
            INK => 0xE6F0F4,
            SUB => 0xAFC2CB,
            RIVER => 0x8CC6DC,
            LINK => 0x9DD2E6,
            LOVE => 0xF2917A,
            0x8A4A12 => LAMP,
            PAPER => NIGHT,
            // 头像外圈、面板、弹窗、提示
            0xFFFFFF => 0x46626F,
            0xE6EFF2 => 0x1C3642,
            0xF1F7F9 => 0x1A3441,
            0xF7FBFC => 0x1E3B49,
            0x12303F => 0x34596B,
            h => h,
        }
    })
}
/// 实心按钮的底色，上面放白字
pub fn solid() -> Hsla {
    raw(if dark() { 0x2A7796 } else { RIVER })
}
pub fn solid_over() -> Hsla {
    raw(if dark() { 0x3488A9 } else { LINK })
}
/// 半透明浮面：输入框、气泡、悬停底色。深色时白得少一些
pub fn sf(a: f32) -> Hsla {
    wt(if dark() { a * 0.16 } else { a })
}
pub fn ca(hex: u32, a: f32) -> Hsla {
    c(hex).opacity(a)
}
pub fn wt(a: f32) -> Hsla {
    raw(0xFFFFFF).opacity(a)
}

/// 当前窗口的版面：左右两条边线和三个断点
#[derive(Clone, Copy)]
pub struct Fit {
    pub w: f32,
    /// 页面能用的高度，已经去掉标题栏多占的
    pub h: f32,
    pub pad: f32,
    pub inner: f32,
    /// 只占右边一栏
    side: bool,
}
impl Fit {
    pub fn new(w: &Window) -> Self {
        let s = super::look::room(w);
        let (w, h) = (f32::from(s.width) / zoom(), f32::from(s.height) / zoom() - super::look::TOP);
        let g = if w < 640. { 18. } else if w < 960. { 32. } else { 48. };
        let pad = ((w - 1320.) / 2.).max(g);
        Self { w, h, pad, inner: w - pad * 2., side: false }
    }
    /// 旁边有左栏时，右边那一栏的版面
    pub fn beside(self, inner: f32) -> Self {
        Self { inner, side: true, ..self }
    }
    pub fn phone(&self) -> bool {
        self.w < 640.
    }
    pub fn two(&self) -> bool {
        self.w < 960.
    }
    pub fn full(&self) -> bool {
        self.w >= 1240.
    }
    /// 封面网格：列数、每格宽、间距
    pub fn grid(&self) -> (usize, f32, f32) {
        let (n, gap) = if self.side { (((self.inner + 24.) / 174.).floor().max(2.) as usize, 24.) } else if self.phone() { (2, 14.) } else if self.w < 740. { (3, 14.) } else if self.two() { (4, 24.) } else { (6, 24.) };
        (n, (self.inner - gap * (n as f32 - 1.)) / n as f32 - 0.01, gap)
    }
}

pub fn shadow(y: f32, blur: f32, a: f32) -> Vec<BoxShadow> {
    vec![BoxShadow { color: if dark() { raw(0).opacity((a * 1.4).min(0.6)) } else { raw(0x17394B).opacity(a) }, offset: point(px(0.), px(y)), blur_radius: px(blur), spread_radius: px(0.), inset: false }]
}

/// 图标；名字以 `*` 结尾表示填充
pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    let (key, fill) = match name.strip_suffix('*') {
        Some(k) => (k, true),
        None => (name, matches!(name, "play" | "pause")),
    };
    let d = icons::path(key).unwrap_or_default();
    let paint = if fill { "fill=\"#000\" stroke=\"none\"" } else { "fill=\"none\" stroke=\"#000\"" };
    let xml = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" {paint} stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="{d}"/></svg>"##);
    svg().data(xml.as_bytes()).size(px(size)).flex_none().text_color(color)
}

/// 图标按钮：图标固定在圆心；圆底由调用方决定是否常显
pub fn ic(id: impl Into<ElementId>, name: &str, label: impl Into<SharedString>, color: Hsla) -> Stateful<Div> {
    ic_of(id, name, 20., label, color)
}
/// 指定图标大小
pub fn ic_of(id: impl Into<ElementId>, name: &str, size: f32, label: impl Into<SharedString>, color: Hsla) -> Stateful<Div> {
    let label = label.into();
    let tip = label.clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(40.))
        .rounded_full()
        .cursor_pointer()
        .child(icon(name, size, color))
        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
}
/// 圆底只在悬停（自己或所在行）时出现
pub fn tint(b: Stateful<Div>) -> Stateful<Div> {
    b.group_hover("row", |s| s.bg(ca(RIVER, 0.11))).hover(|s| s.bg(ca(RIVER, 0.2)))
}
/// 平时完全隐藏，悬停所在行才出现（抽屉与窄屏常显）
pub fn hidden(b: Stateful<Div>, always: bool) -> Stateful<Div> {
    if always { tint(b) } else { b.opacity(0.).group_hover("row", |s| s.opacity(1.).bg(ca(RIVER, 0.11))).hover(|s| s.bg(ca(RIVER, 0.2))) }
}
/// 列表里的“数字＋图标”按钮：图标固定在右端那个圆里，各行对得齐，数字往左长；0 不写
pub fn num(id: impl Into<ElementId>, name: &str, n: u64, h: f32, label: impl Into<SharedString>, color: Hsla) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex()
        .flex_none()
        .items_center()
        .h(px(h))
        .min_w(px(h))
        .rounded_full()
        .cursor_pointer()
        .when(n > 0, |d| d.child(div().pl(px(12.)).mr(px(-4.)).text_size(px(13.)).text_color(color).child(short(n))))
        .child(div().flex().flex_none().items_center().justify_center().size(px(h)).child(icon(name, h / 2., color)))
}
/// 鼠标停一会儿出现的说明
pub fn hint(b: Stateful<Div>, tip: impl Into<SharedString>) -> Stateful<Div> {
    let tip = tip.into();
    b.tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
}
pub fn short(n: u64) -> String {
    if n >= 10_000 && now() == Tongue::En {
        // 英文按千和百万数
        return if n >= 1_000_000 { format!("{:.1}M", n as f64 / 1e6) } else { format!("{:.1}K", n as f64 / 1e3) };
    }
    if n >= 10_000 { tf!("{}万", format!("{:.1}", n as f64 / 10_000.)) } else { n.to_string() }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Plain,
    Primary,
    Soft,
    /// 深色页面
    Night,
}
pub fn btn(id: impl Into<ElementId>, label: impl Into<SharedString>, tone: Tone) -> Stateful<Div> {
    let label = label.into();
    let (bg, over, fg, bold) = match tone {
        Tone::Plain => (sf(0.75), sf(1.), c(INK), false),
        Tone::Primary => (solid(), solid_over(), wt(1.), true),
        Tone::Soft => (ca(RIVER, 0.12), ca(RIVER, 0.2), c(INK), false),
        Tone::Night => (wt(0.16), wt(0.26), wt(1.), false),
    };
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .h(px(46.))
        .px(px(18.))
        .rounded_full()
        .bg(bg)
        .text_color(fg)
        .font_weight(if bold { FontWeight::BOLD } else { FontWeight::MEDIUM })
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(move |s| s.bg(over))
        .child(label)
}
/// 勾选框
pub fn check(on: bool) -> Div {
    div().size(px(22.)).flex_none().rounded(px(7.)).flex().items_center().justify_center().when_else(on, |d| d.bg(solid()).child(icon("ok", 16., wt(1.))), |d| d.border_2().border_color(ca(RIVER, 0.5)).bg(sf(0.6)))
}
/// 设置里的一行：左边名字和说明，右边是 `side`
fn setting(id: impl Into<ElementId>, label: SharedString, note: Option<SharedString>, side: impl IntoElement) -> Stateful<Div> {
    div().id(id).flex().flex_none().items_start().gap(px(16.)).max_w(px(420.)).py(px(10.)).cursor_pointer()
        .child(div().flex_1().min_w_0().child(div().line_height(px(24.)).child(label)).children(note.map(|n| sub(n).mt(px(2.)))))
        .child(div().flex().flex_none().items_center().h(px(24.)).child(side))
}
/// 开或关的设置，整行都能点
pub fn switch(id: impl Into<ElementId>, label: impl Into<SharedString>, note: Option<SharedString>, on: bool) -> Stateful<Div> {
    let label = label.into();
    let knob = div().size(px(16.)).rounded_full().bg(if on { wt(1.) } else { c(SUB) });
    let track = div().w(px(38.)).h(px(22.)).px(px(3.)).flex().items_center().rounded_full().when_else(on, |d| d.justify_end().bg(solid()), |d| d.bg(ca(RIVER, 0.16))).child(knob);
    setting(id, label.clone(), note, track).role(Role::Switch).aria_label(label)
}
/// 点了会打开别的东西的设置，右边写现在是什么或要做什么
pub fn opener(id: impl Into<ElementId>, label: impl Into<SharedString>, value: impl Into<SharedString>) -> Stateful<Div> {
    opener_of(id, label.into(), None, value.into())
}
/// 名字下面再加一句说明
pub fn opener_with(id: impl Into<ElementId>, label: impl Into<SharedString>, note: impl Into<SharedString>, value: impl Into<SharedString>) -> Stateful<Div> {
    opener_of(id, label.into(), Some(note.into()), value.into())
}
fn opener_of(id: impl Into<ElementId>, label: SharedString, note: Option<SharedString>, value: SharedString) -> Stateful<Div> {
    setting(id, label.clone(), note, div().max_w(px(230.)).truncate().text_color(c(LINK)).font_weight(FontWeight::MEDIUM).child(value.clone())).role(Role::Button).aria_label(format!("{label}: {value}"))
}
pub fn txt(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    let label = label.into();
    div().id(id).role(Role::Button).aria_label(label.clone()).flex().flex_none().items_center().gap(px(4.)).h(px(44.)).text_color(c(LINK)).font_weight(FontWeight::MEDIUM).whitespace_nowrap().cursor_pointer().hover(|s| s.underline()).child(label)
}
pub fn tab(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool, size: f32) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Tab)
        .aria_label(label.clone())
        .aria_selected(on)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(px(44.))
        .text_size(px(size))
        .cursor_pointer()
        .text_color(c(if on { INK } else { SUB }))
        .font_weight(if on { FontWeight::BOLD } else { FontWeight::MEDIUM })
        .child(label)
        .when(on, |d| {
            // 下划线从中间展开
            let line = div().absolute().left_0().right_0().bottom(px(4.)).h(px(3.)).rounded_full().bg(c(LAMP));
            d.child(line.with_animation("line-in", ease(SOFT), |d, t| d.left(relative(0.4 * (1. - t))).right(relative(0.4 * (1. - t)))))
        })
}
pub fn h1(s: impl Into<SharedString>) -> Div {
    div().text_size(px(28.)).line_height(relative(1.35)).font_weight(FontWeight::BOLD).truncate().child(s.into())
}
pub fn h2(s: impl Into<SharedString>) -> Div {
    div().text_size(px(18.)).line_height(relative(1.4)).font_weight(FontWeight::BOLD).truncate().child(s.into())
}
pub fn sub(s: impl Into<SharedString>) -> Div {
    div().text_size(px(13.)).text_color(c(SUB)).child(s.into())
}
pub fn tiny(s: impl Into<SharedString>) -> Div {
    div().text_size(px(12.)).text_color(c(SUB)).truncate().child(s.into())
}
pub fn tag(s: impl Into<SharedString>) -> Div {
    div().flex_none().text_size(px(12.)).line_height(px(18.)).px(px(8.)).rounded_full().bg(sf(0.75)).child(s.into())
}
/// 标题一行，说明一行
pub fn pair(title: impl Into<SharedString>, note: impl Into<SharedString>) -> Div {
    div().flex_1().min_w_0().child(div().font_weight(FontWeight::MEDIUM).truncate().child(title.into())).child(tiny(note))
}
/// 行：内容落在边线上，悬停底色向外扩 6px
pub fn row(id: impl Into<ElementId>) -> Stateful<Div> {
    div().id(id).group("row").flex().flex_none().items_center().gap(px(12.)).min_h(px(52.)).py(px(4.)).px(px(6.)).mx(px(-6.)).rounded(px(14.)).hover(|s| s.bg(sf(0.4)))
}
/// 白底二维码；内容为空时只留白底
pub fn qr(text: &str, side: f32) -> Div {
    let cells = Some(text).filter(|t| !t.is_empty()).and_then(|u| qrcode::QrCode::new(u.as_bytes()).ok()).map(|q| (q.width(), q.to_colors()));
    div().flex_none().relative().size(px(side)).p(px(18.)).rounded(px(32.)).bg(wt(1.)).children(cells.map(|(n, cells)| {
        canvas(|_, _, _| {}, move |b, _, w, _| {
            let s = b.size.width / n as f32;
            for (i, _) in cells.iter().enumerate().filter(|(_, k)| **k == qrcode::Color::Dark) {
                let at = point(b.origin.x + s * (i % n) as f32, b.origin.y + s * (i / n) as f32);
                w.paint_quad(fill(Bounds::new(at, size(s + px(0.3), s + px(0.3))), raw(0x10252E)));
            }
        })
        .size_full()
    }))
}
pub fn field(state: &Entity<InputState>, label: &'static str) -> Div {
    div().flex().flex_1().min_w_0().items_center().h(px(46.)).px(px(8.)).rounded_full().bg(sf(0.75)).child(Input::new(state).appearance(false).aria_label(label))
}

fn hash(s: &str) -> u32 {
    s.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619))
}
const TINTS: [(u32, u32); 6] = [(0x3E7F99, 0xE9B27C), (0x5E8C7C, 0xD9E3C4), (0xC98A63, 0xF3D9B6), (0x4C7F93, 0xB9D8DC), (0x7A7FA3, 0xD8CFE0), (0x8FA36B, 0xE8E3BE)];

impl Shell {
    /// 封面；图片未到或没有图片时用按名字固定的渐变
    pub fn cov(&mut self, url: &str, seed: &str, size: f32, radius: f32, cx: &mut Context<Self>) -> AnyElement {
        // 只取三档尺寸，避免同一张图反复下载
        let want = if size <= 60. { 120 } else if size <= 230. { 360 } else { 800 };
        match self.cover(url, want, cx) {
            Some(path) => img(path).size(px(size)).flex_none().rounded(px(radius)).object_fit(ObjectFit::Cover).into_any_element(),
            None => {
                let (a, b) = TINTS[hash(seed) as usize % TINTS.len()];
                div().size(px(size)).flex_none().rounded(px(radius)).bg(linear_gradient(155., linear_color_stop(raw(a), 0.), linear_color_stop(raw(b), 1.))).into_any_element()
            }
        }
    }
    pub fn face(&mut self, url: &str, name: &str, size: f32, cx: &mut Context<Self>) -> AnyElement {
        const DYE: [u32; 6] = [0x1B5E78, 0xA9542F, 0x3F6F5B, 0x6A5A8C, 0x7D6420, 0x8A4B6B];
        match self.cover(url, 120, cx) {
            Some(p) => img(p).size(px(size)).flex_none().rounded_full().object_fit(ObjectFit::Cover).into_any_element(),
            None => div()
                .size(px(size))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(raw(DYE[hash(name) as usize % DYE.len()]))
                .text_color(wt(1.))
                .text_size(px((size * 0.36).max(12.)))
                .font_weight(FontWeight::BOLD)
                .child(name.chars().next().map(String::from).unwrap_or_default())
                .into_any_element(),
        }
    }
    /// 封面网格
    pub fn grid(&mut self, key: &'static str, cards: &[Card], fit: Fit, kind: Kind, cx: &mut Context<Self>) -> Div {
        let (n, w, gap) = fit.grid();
        // 一行一行排：宽度取整后加起来可能超出一点，自动换行会少排一列
        let w = w.floor();
        let mut line = vec![];
        for (i, card) in cards.iter().enumerate() {
            let id = card.id;
            let art = self.cov(&card.cover, &card.name, w, if kind == Kind::Artist { w / 2. } else { 18. }, cx);
            line.push(
                div()
                    .id((key, i))
                    .role(Role::Button)
                    .aria_label(card.name.clone())
                    .w(px(w))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.86))
                    .on_click(cx.listener(move |t, _, _, cx| t.open_list(id, kind, cx)))
                    .child(art)
                    .child(div().child(div().font_weight(FontWeight::MEDIUM).truncate().child(card.name.clone())).child(tiny(card.note.clone()))),
            );
        }
        let mut out = div().flex().flex_col().gap(px(if gap < 20. { 16. } else { 20. }));
        let mut left = line.into_iter().peekable();
        while left.peek().is_some() {
            let mut one: Vec<_> = left.by_ref().take(n).map(|c| c.flex_none().into_any_element()).collect();
            // 末行补齐空位，和上面对齐
            one.resize_with(n, || div().w(px(w)).flex_none().into_any_element());
            out = out.child(div().flex().justify_between().children(one));
        }
        out
    }
    /// 三团柔和的光斑；GPUI 没有大范围模糊，这里直接算成小图再放大
    pub fn paper(&mut self, base: u32, mut tints: [u32; 3]) -> Div {
        // 深色时光斑只留一点颜色
        if base == NIGHT {
            tints = tints.map(|t| [0, 8, 16].iter().fold(0, |n, s| n | ((((base >> s & 255) * 3 + (t >> s & 255)) / 4) << s)));
        }
        let pic = self.paper.entry(tints).or_insert_with(|| {
            const W: u32 = 272;
            const H: u32 = 172;
            let ch = |v: u32| [(v & 255) as f32, (v >> 8 & 255) as f32, (v >> 16 & 255) as f32];
            let spots = [(0.33, 0.19, 0.27), (0.6, 0.58, 0.22), (0.85, 0.82, 0.27)];
            let buf = image::RgbaImage::from_fn(W, H, |x, y| {
                let (u, v) = (x as f32 / W as f32, y as f32 / H as f32 * 0.632);
                let mut p = ch(base);
                for ((cx, cy, r), t) in spots.iter().zip(tints) {
                    let d = ((u - cx).powi(2) + (v - cy * 0.632).powi(2)).sqrt() / r;
                    let k = (-d * d * 2.2).exp();
                    for (p, t) in p.iter_mut().zip(ch(t)) {
                        *p += (t - *p) * k;
                    }
                }
                // 有序抖动，避免放大后出现色带
                let n = ((x * 7 + y * 13) % 16) as f32 / 16.;
                image::Rgba([(p[0] + n) as u8, (p[1] + n) as u8, (p[2] + n) as u8, 255])
            });
            Arc::new(RenderImage::new(vec![image::Frame::new(buf)]))
        });
        // 小图拉大后，最外半格会混进图集里的空白，成一道暗边；往窗口外多铺一点
        div().absolute().inset(gpui_kit::px(-12.)).child(img(pic.clone()).size_full().object_fit(ObjectFit::Fill))
    }
}

/// 圆环进度，填满所在容器
pub fn ring(ratio: f32, width: f32, track: Hsla, color: Hsla) -> impl IntoElement {
    let width = width * zoom();
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let r = (f32::from(b.size.width) - width) / 2.;
            let mid = b.center();
            let mut arc = |part: f32, color: Hsla| {
                let n = (96. * part).ceil() as usize;
                if n == 0 {
                    return;
                }
                let mut p = PathBuilder::stroke(gpui_kit::px(width));
                for i in 0..=n {
                    let a = TAU * part * i as f32 / n as f32 - TAU / 4.;
                    let at = point(mid.x + gpui_kit::px(r * a.cos()), mid.y + gpui_kit::px(r * a.sin()));
                    if i == 0 { p.move_to(at) } else { p.line_to(at) }
                }
                if let Ok(p) = p.build() {
                    window.paint_path(p, color)
                }
            };
            arc(1., track);
            arc(ratio.clamp(0., 1.), color);
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}
