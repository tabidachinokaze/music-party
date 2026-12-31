//! Windows 的系统通知，可以直接在上面回复。
//! 程序没有打成商店那种包，要先在注册表里登记一个名字，系统才肯显示。
use super::{Act, Note, Reply, TELL, plain, put_reply};
use crate::core::outside::{drop_tree, read, write};
use crate::core::tongue::tr;
use std::path::Path;
use tokio::sync::mpsc::UnboundedSender;
use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::{IPropertyValue, TypedEventHandler},
    UI::Notifications::*,
    core::{HSTRING, IInspectable, Interface, Result},
};

const ICON: &[u8] = include_bytes!("../../assets/icon.png");
const GROUP: &str = "music-party";
const SAY: &str = "say";

/// 指定账号启动的窗口各算各的，免得互相收走通知
fn name() -> String {
    format!("tabidachinokaze.MusicParty{}", std::env::var("MP_ACCOUNT").map(|a| format!(".{a}")).unwrap_or_default())
}
fn key(name: &str) -> String {
    format!("Software\\Classes\\AppUserModelId\\{name}")
}
/// 登记显示的名字和图标。只写当前用户的，和原来一样就不动
fn enroll(name: &str) {
    let pic = crate::core::account::data_dir().join("icon.png");
    if std::fs::metadata(&pic).map_or(0, |m| m.len()) != ICON.len() as u64 {
        let _ = std::fs::write(&pic, ICON);
    }
    let k = key(name);
    for (what, v) in [("DisplayName", tr("一起听").to_string()), ("IconUri", pic.to_string_lossy().into_owned())] {
        if read(crate::core::outside::USER, &k, what).is_none_or(|old| old.0 != v) {
            write(&k, what, &v, 1);
        }
    }
}
/// 卸载时用
pub fn forget() {
    let name = name();
    let _ = ToastNotificationManager::History().and_then(|h| h.ClearWithId(&HSTRING::from(&name)));
    drop_tree(&key(&name));
}

fn file_url(p: &Path) -> String {
    let mut out = String::from("file:///");
    for b in p.to_string_lossy().replace('\\', "/").bytes() {
        if b.is_ascii_alphanumeric() || b"/:.-_~".contains(&b) { out.push(b as char) } else { out += &format!("%{b:02X}") }
    }
    out
}
fn paper(n: &Note) -> String {
    let face = n.face.as_deref().map(|p| format!(r#"<image placement="appLogoOverride" hint-crop="circle" src="{}"/>"#, plain(&file_url(p)))).unwrap_or_default();
    let reply = if n.reply {
        format!(r#"<actions><input id="{SAY}" type="text" placeHolderContent="{}"/><action content="{}" arguments="reply" hint-inputId="{SAY}"/></actions>"#, plain(tr("回复")), plain(tr("发送")))
    } else {
        String::new()
    };
    format!(r#"<toast launch="open"><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text>{face}</binding></visual>{reply}</toast>"#, plain(&n.title), plain(&n.text))
}

pub(super) struct Toasts {
    name: HSTRING,
    from: ToastNotifier,
    /// 是谁的、第几条。放掉以后点了就没有回音，所以留着
    up: Vec<(u64, u32, ToastNotification)>,
    count: u32,
}
impl Toasts {
    pub fn new() -> Result<Self> {
        let name = name();
        enroll(&name);
        let name = HSTRING::from(name);
        let from = ToastNotificationManager::CreateToastNotifierWithId(&name)?;
        // 上次没来得及收走的，点了也没有人应
        let _ = ToastNotificationManager::History().and_then(|h| h.ClearWithId(&name));
        Ok(Self { name, from, up: vec![], count: 0 })
    }
    /// 同一个人的新消息盖掉旧的。编号不能沿用：旧的还弹着时，系统会把它收起来，新的却不再弹
    pub fn show(&mut self, n: Note, main: isize, to: UnboundedSender<Act>) -> Result<()> {
        let x = XmlDocument::new()?;
        x.LoadXml(&HSTRING::from(paper(&n)))?;
        let t = ToastNotification::CreateToastNotification(&x)?;
        self.count += 1;
        t.SetTag(&HSTRING::from(self.count.to_string()))?;
        t.SetGroup(&HSTRING::from(GROUP))?;
        let (key, me) = (n.key, n.me);
        t.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, a| {
            let Some(a) = a.as_ref().and_then(|a| a.cast::<ToastActivatedEventArgs>().ok()) else { return Ok(()) };
            if a.Arguments().is_ok_and(|s| s == "reply") {
                let said = a.UserInput()?.Lookup(&HSTRING::from(SAY))?.cast::<IPropertyValue>()?.GetString()?;
                put_reply(Reply { me, to: key, text: said.to_string() }, &to);
            } else {
                let _ = to.send(Act::Home);
                super::bring_back(main);
                if key != TELL { let _ = to.send(Act::Open(key)); }
            }
            Ok(())
        }))?;
        self.drop_one(key);
        self.from.Show(&t)?;
        self.up.push((key, self.count, t));
        Ok(())
    }
    pub fn drop_one(&mut self, key: u64) {
        for (_, n, t) in self.up.extract_if(.., |u| u.0 == key) {
            let _ = self.from.Hide(&t);
            let _ = ToastNotificationManager::History().and_then(|h| h.RemoveGroupedTagWithId(&HSTRING::from(n.to_string()), &HSTRING::from(GROUP), &self.name));
        }
    }
    pub fn drop_all(&mut self) {
        for (_, _, t) in self.up.drain(..) {
            let _ = self.from.Hide(&t);
        }
        let _ = ToastNotificationManager::History().and_then(|h| h.ClearWithId(&self.name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_words_still_make_a_valid_note() {
        let n = |title: &str, text: &str, reply| Note { key: 7, me: 1, title: title.into(), text: text.into(), face: Some("C:\\用户 a&b\\图#1".into()), reply };
        let x = XmlDocument::new().unwrap();
        for reply in [true, false] {
            let p = paper(&n("<南桥> & \"北岸\"", "一\u{1}二]]>\n🎵 '三'", reply));
            x.LoadXml(&HSTRING::from(&p)).unwrap();
            assert_eq!(p.contains("hint-inputId"), reply);
            assert!(x.InnerText().unwrap().to_string().starts_with("<南桥> & \"北岸\"一二]]>"));
        }
        assert_eq!(file_url(Path::new("C:\\a b\\c#")), "file:///C:/a%20b/c%23");
    }
}
