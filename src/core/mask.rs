//! 拍文档截图时去敏：设了 MP_MASK 才生效，只有带 shot 的核对版本里有，发布版不含。
//! 歌词不显示，房间聊天换成演示的。在收到网易云的回应时就把用户名换掉、头像和签名去掉，界面照常画，不必事后涂抹图片。
use super::room::Talk;
use serde_json::Value;
use std::{collections::BTreeSet, sync::{LazyLock, Mutex}};

static ON: LazyLock<bool> = LazyLock::new(|| std::env::var_os("MP_MASK").is_some());
/// 见过的用户名，用来换掉写在别处的，比如“某某喜欢的音乐”、聊天里的 @
static SEEN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

const NAMES: [&str; 4] = ["nickname", "nickName", "remarkName", "userName"];
const DROP: [&str; 9] = ["avatarUrl", "avatar", "avatarImgUrl", "backgroundUrl", "signature", "avatarDetail", "userAvatar", "headUrl", "avatarImg"];

pub fn on() -> bool {
    *ON
}
/// 房间里说的话是别人的，换成演示的句子，表情也去掉
pub fn talks(l: &mut [Talk]) {
    if *ON { reword(l) }
}
fn reword(l: &mut [Talk]) {
    const SAY: [&str; 4] = ["这首好听", "下一首我来推", "刚回来，放到哪了？", "晚上好"];
    l.iter_mut().filter(|t| !t.event).for_each(|t| {
        t.text = SAY[(t.time / 1000 % 4) as usize].into();
        t.sticker = None
    })
}
/// 只留第一个字
pub fn name(s: &str) -> String {
    if !*ON { return s.into() }
    if s.trim().chars().count() > 1 { SEEN.lock().unwrap().insert(s.trim().into()); }
    hide(s)
}
pub fn json(v: &mut Value) {
    if *ON {
        let mut seen = SEEN.lock().unwrap();
        gather(v, &mut seen);
        cover(v, &seen)
    }
}
fn hide(s: &str) -> String {
    s.trim().chars().next().map_or(String::new(), |c| format!("{c}***"))
}
fn gather(v: &Value, seen: &mut BTreeSet<String>) {
    match v {
        Value::Object(m) => m.iter().for_each(|(k, v)| match v {
            // 一个字的名字到处都可能碰上，只在它自己的位置换
            Value::String(s) if NAMES.contains(&k.as_str()) => if s.trim().chars().count() > 1 && !s.ends_with("***") { seen.insert(s.trim().into()); },
            v => gather(v, seen),
        }),
        Value::Array(a) => a.iter().for_each(|v| gather(v, seen)),
        // 里面可能又包了一层 JSON
        Value::String(s) if s.starts_with(['{', '[']) => if let Ok(v) = serde_json::from_str::<Value>(s) { gather(&v, seen) },
        _ => {}
    }
}
fn cover(v: &mut Value, seen: &BTreeSet<String>) {
    match v {
        Value::Object(m) => m.iter_mut().for_each(|(k, v)| match v {
            Value::String(s) if NAMES.contains(&k.as_str()) => if !s.ends_with("***") { *s = hide(s) },
            Value::String(s) if DROP.contains(&k.as_str()) => s.clear(),
            v => cover(v, seen),
        }),
        Value::Array(a) => a.iter_mut().for_each(|v| cover(v, seen)),
        Value::String(s) if s.starts_with(['{', '[']) && let Ok(mut inner) = serde_json::from_str::<Value>(s) => {
            cover(&mut inner, seen);
            *s = inner.to_string()
        }
        // 长的先换，免得只换掉名字里的一段
        Value::String(s) => {
            let mut hit: Vec<_> = seen.iter().filter(|n| s.contains(n.as_str())).collect();
            hit.sort_by_key(|n| std::cmp::Reverse(n.len()));
            hit.into_iter().for_each(|n| *s = s.replace(n.as_str(), &hide(n)))
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_others_said_is_reworded() {
        let mut l = [
            Talk { text: "真实的话".into(), time: 5000, sticker: Some(Default::default()), ..Default::default() },
            Talk { text: "推了一首歌".into(), event: true, ..Default::default() },
        ];
        reword(&mut l);
        assert_eq!((l[0].text.as_str(), &l[0].sticker, l[1].text.as_str()), ("下一首我来推", &None, "推了一首歌"));
    }
    #[test]
    fn nothing_personal_is_left() {
        let mut v = json!({
            "creator": {"nickname": "南桥以北", "avatarUrl": "http://x/1.jpg", "signature": "电话 1"},
            "name": "南桥以北喜欢的音乐",
            "msg": "@南桥以北 你好",
            "ext": "{\"nickname\":\"阿禾\",\"avatar\":\"u\",\"t\":\"阿禾来了\"}",
            "song": {"name": "海盐与旧信", "picUrl": "http://x/2.jpg"},
        });
        let mut seen = BTreeSet::new();
        gather(&v, &mut seen);
        cover(&mut v, &seen);
        let s = v.to_string();
        assert!(!s.contains("南桥以北") && !s.contains("阿禾") && !s.contains("1.jpg") && !s.contains("电话"), "{s}");
        assert_eq!((v["name"].as_str(), v["creator"]["nickname"].as_str()), (Some("南***喜欢的音乐"), Some("南***")));
        assert_eq!(v["song"], json!({"name": "海盐与旧信", "picUrl": "http://x/2.jpg"}));
    }
}
