//! 右键复制：聊天、歌词、歌曲、评论、简介。用和歌曲右键菜单同一个菜单。
use crate::core::tongue::tr;
use super::{handy::Menu, shell::*};
use crate::core::{letter::{Slip, To}, model::{Kind, Song}};
use gpui_kit::{prelude::*, *};

/// 菜单里的一项：图标、写什么、复制什么
pub type Bit = (&'static str, &'static str, String);

/// 网易云网页版的地址，`None` 是歌曲
pub fn page_url(kind: Option<Kind>, id: u64) -> String {
    let what = match kind {
        None => "song",
        Some(Kind::List) => "playlist",
        Some(Kind::Artist) => "artist",
        Some(Kind::Album) => "album",
    };
    format!("https://music.163.com/{what}?id={id}")
}
/// 一段话里的第一个网址；网址后面紧跟着汉字也认得出头尾
fn url_in(text: &str) -> Option<&str> {
    let from = [text.find("https://"), text.find("http://")].into_iter().flatten().min()?;
    let rest = &text[from..];
    let end = rest.find(|c: char| !c.is_ascii_graphic() || "\"<>".contains(c)).unwrap_or(rest.len());
    let url = rest[..end].trim_end_matches(['.', ',', ';', '!', '?', ')', ']', '\'', ':']);
    (!url.ends_with("//")).then_some(url)
}
/// 一段话；里面夹着网址时可以只复制网址
pub fn said(text: &str) -> Vec<Bit> {
    let text = text.trim();
    let mut out = vec![];
    if !text.is_empty() {
        out.push(("copy", tr("复制"), text.to_string()))
    }
    if let Some(u) = url_in(text).filter(|u| *u != text) {
        out.push(("link", tr("只复制网址"), u.to_string()))
    }
    out
}
/// 卡片：随卡片写的话和链接
pub fn card(words: &str, url: Option<String>) -> Vec<Bit> {
    let mut out = said(words);
    if let Some(b) = out.first_mut() { b.1 = tr("复制文字") }
    out.extend(url.map(|u| ("link", tr("复制卡片链接"), u)));
    out
}
pub fn slip_url(s: &Slip) -> Option<String> {
    s.to.as_ref().map(|to| match to {
        To::Item(kind, id) => page_url(*kind, *id),
        To::Room(u) | To::Web(u) => u.clone(),
    })
}
pub fn song(s: &Song) -> Vec<Bit> {
    let name = if s.artist.is_empty() { s.name.clone() } else { format!("{} - {}", s.name, s.artist) };
    let mut out = vec![("copy", tr("歌名和歌手"), name)];
    if s.id > 0 {
        out.push(("link", tr("歌曲链接"), page_url(None, s.id)))
    }
    out
}

impl Shell {
    /// 右键弹出复制菜单；`bits` 在点的时候才算，没有可复制的就不弹
    pub(super) fn with_copy<E: InteractiveElement>(&self, e: E, bits: impl Fn(&Self) -> Vec<Bit> + 'static, cx: &mut Context<Self>) -> E {
        e.on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, _, cx| {
            let bits = bits(t);
            if !bits.is_empty() {
                cx.stop_propagation();
                t.menu = Some(Menu::copy(e.position, bits));
                cx.notify()
            }
        }))
    }
    pub(super) fn copy(&mut self, text: String, cx: &mut Context<Self>) {
        // 演示数据截图时不动用户的剪贴板，写到文件里核对
        #[cfg(feature = "shot")]
        if self.api.offline {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("mp-copy.txt")) {
                writeln!(f, "[{text}]").ok();
            }
            return self.tell(tr("已复制"), cx);
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.tell(tr("已复制"), cx)
    }
    /// 第几句歌词：这一句，或整首。正显示着译文、罗马音时一起带上
    pub(super) fn line_bits(&self, i: usize) -> Vec<Bit> {
        let whole = |i: usize| self.lines.get(i).map(|l| std::iter::once(l.text.as_str()).chain(self.under(l)).filter(|x| !x.trim().is_empty()).collect::<Vec<_>>().join("\n")).unwrap_or_default();
        let one = whole(i);
        let all = (0..self.lines.len()).map(whole).filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n");
        [("copy", tr("复制这句"), one), ("words", tr("复制整首歌词"), all)].into_iter().filter(|b| !b.2.is_empty()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{card, said, song, url_in};
    use crate::core::model::Song;

    #[test]
    fn finds_the_url_in_a_message() {
        assert_eq!(url_in("看这个https://a.com/x?b=1&c=2，不错"), Some("https://a.com/x?b=1&c=2"));
        assert_eq!(url_in("see http://a.com/x. ok https://b.com"), Some("http://a.com/x"));
        assert_eq!((url_in("没有网址"), url_in("https://")), (None, None));
        // 整条就是网址时不用两项
        assert_eq!(said(" https://a.com/x ").len(), 1);
        assert_eq!(said("看 https://a.com/x").len(), 2);
        assert!(said("  ").is_empty() && card("", None).is_empty());
    }
    #[test]
    fn song_words() {
        let s = Song { id: 7, name: "甲".into(), artist: "乙 / 丙".into(), ..Default::default() };
        let l: Vec<_> = song(&s).into_iter().map(|b| b.2).collect();
        assert_eq!(l, ["甲 - 乙 / 丙", "https://music.163.com/song?id=7"]);
        assert_eq!(song(&Song { name: "甲".into(), ..Default::default() }).len(), 1);
    }
}
