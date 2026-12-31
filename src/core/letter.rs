//! 私信里的卡片、列表摘要和时间写法。
use crate::core::tongue::tr;
use crate::tf;
use super::{model::*, room::Invite};
use serde_json::Value;

/// 点开卡片去哪里
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// 在程序里打开的歌曲、歌单、专辑、歌手；`None` 是一首歌
    Item(Option<Kind>, u64),
    /// 多人一起听的邀请链接
    Room(String),
    /// 网易云自己的网页，用浏览器打开
    Web(String),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slip {
    pub title: String,
    pub note: String,
    pub cover: String,
    pub to: Option<To>,
}

fn unpercent(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match (b[i], b.get(i + 1).and_then(|c| hex(*c)), b.get(i + 2).and_then(|c| hex(*c))) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3
            }
            (c, ..) => {
                out.push(c);
                i += 1
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
/// 卡片的链接常常套着别的链接：外层在前，里面的依次在后
pub fn unwrap_links(url: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![url.trim().replace("&amp;", "&")];
    let mut i = 0;
    while i < out.len() && out.len() < 12 {
        let url = out[i].clone();
        i += 1;
        let Some((_, query)) = url.split_once('?') else { continue };
        for (_, v) in query.split('&').filter_map(|p| p.split_once('=')).filter(|(k, _)| matches!(*k, "url" | "url1" | "url2")) {
            let mut v = unpercent(v);
            if v.starts_with("https%3A") || v.starts_with("orpheus%3A") || v.starts_with("http%3A") { v = unpercent(&v) }
            if v.contains("://") && !out.contains(&v) { out.push(v) }
        }
    }
    out
}
/// 官方地址拆成域名、去掉 `#` 的路径、参数
fn split(url: &str) -> Option<(&str, String, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (host, path) = path.split_once('/').unwrap_or((path, ""));
    let path = path.replace('#', "");
    match scheme {
        "orpheus" => Some(("", format!("{host}/{path}"), query)),
        "https" | "http" if !host.contains(['@', ':']) => Some((host, path, query)),
        _ => None,
    }
}
fn ours(host: &str) -> bool {
    [".163.com", ".netease.com"].iter().any(|d| host.ends_with(d))
}
fn item(url: &str) -> Option<To> {
    let (host, path, query) = split(url)?;
    if !["", "music.163.com", "y.music.163.com"].contains(&host) { return None }
    let mut seg = path.split('/').filter(|s| !s.is_empty()).skip_while(|s| *s == "m");
    let kind = match seg.next()? {
        "song" => None,
        "playlist" => Some(Kind::List),
        "album" => Some(Kind::Album),
        "artist" => Some(Kind::Artist),
        _ => return None,
    };
    let id = seg.next().or_else(|| query.split('&').find_map(|p| p.strip_prefix("id=")))?;
    // 后面还有别的路径，就不是这首歌、这张歌单本身
    if seg.next().is_some() { return None }
    id.parse().ok().filter(|n| *n > 0).map(|n| To::Item(kind, n))
}
fn arg<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query.split('&').filter_map(|p| p.split_once('=')).find(|p| p.0 == key).map(|p| p.1)
}
/// 手机上的邀请卡片用的是本地协议，换成通用的邀请链接
fn invited(url: &str) -> Option<To> {
    if let Ok(i) = Invite::find(url) { return Some(To::Room(i.url())) }
    let (.., query) = split(url).filter(|s| s.0.is_empty() && s.1.trim_end_matches('/') == "nm/multiListenTogether/joinRoom")?;
    let link = format!("https://st.music.163.com/listen-together/multishare/index.html?roomId={}&inviterUid={}&isFLT=false", arg(query, "roomId")?, arg(query, "inviterId")?);
    Invite::find(&link).ok().map(|i| To::Room(i.url()))
}
/// 从外面点进来的链接去哪里：一间房，或者歌曲、歌单、专辑、歌手。
/// 电脑上的网页把要做的事写成一段编码：`orpheus://` 加 Base64 的 JSON
pub fn outside(url: &str) -> Option<To> {
    use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
    let url = url.trim();
    let room = |l: &str| unwrap_links(l).iter().find_map(|u| invited(u));
    if let Some(t) = room(url) { return Some(t) }
    let rest = url.get(10..).filter(|_| url[..10].eq_ignore_ascii_case("orpheus://"))?;
    if let Some(t) = unwrap_links(&format!("orpheus://{rest}")).iter().find_map(|u| item(u)) { return Some(t) }
    let code = unpercent(rest);
    // 有的浏览器会在最后补一个斜杠
    let v: Value = [code.as_str(), code.trim_end_matches('/')].iter().find_map(|c| serde_json::from_slice(&STANDARD_NO_PAD.decode(c.trim_end_matches('=')).ok()?).ok())?;
    let word = |k: &str| v[k].as_str().map(String::from).or_else(|| v[k].as_u64().map(|n| n.to_string()));
    // 歌曲页的“打开客户端”，还有网页上放不了时转过来的歌单、专辑
    if v["cmd"] == "play" { return item(&format!("orpheus://{}/{}", v["type"].as_str()?, word("id")?)) }
    if v["cmd"] != "listentogether" { return None }
    let i = Invite { room: word("roomId")?, from: word("inviterId")? };
    // 混进别的参数的，拼回去就不是原来那个了
    Invite::find(&i.url()).ok().filter(|f| *f == i).map(|i| To::Room(i.url()))
}
/// 手机上的动态、歌手活动页，换成这里能打开的
fn moved(url: &str) -> Option<To> {
    let (_, path, query) = split(url).filter(|s| s.0.is_empty())?;
    let n = |k: &str| arg(query, k).and_then(|v| v.parse::<u64>().ok()).filter(|n| *n > 0);
    match path.trim_end_matches('/') {
        "event" => Some(To::Web(format!("https://music.163.com/#/event?id={}&uid={}", n("id")?, n("uid").or_else(|| n("userId"))?))),
        "rnpage" => Some(To::Item(Some(Kind::Artist), n("artistId")?)),
        _ => None,
    }
}
fn way(urls: &[&Value]) -> Option<To> {
    let all: Vec<_> = urls.iter().filter_map(|u| u.as_str()).filter(|u| !u.trim().is_empty()).flat_map(unwrap_links).collect();
    all.iter().find_map(|u| item(u))
        .or_else(|| all.iter().find_map(|u| invited(u)))
        .or_else(|| all.iter().find_map(|u| {
            let (host, ..) = split(u)?;
            // “请升级手机 App”的页面在这里没用
            (ours(host) && !u.contains(char::is_whitespace) && !u.contains("/app-upgrade/")).then(|| To::Web(u.replacen("http://", "https://", 1)))
        }))
        .or_else(|| all.iter().find_map(|u| moved(u)))
}

impl Slip {
    /// 官方、歌手发的卡片。返回卡片和随卡片写的话
    pub fn parse(raw: &Value) -> Option<(Self, String)> {
        let v = inner(raw);
        let (g, p) = (&v["generalMsg"], &v["promotionUrl"]);
        let some = |l: &[&Value]| l.iter().map(|v| flat(&text(v))).find(|s| !s.is_empty()).unwrap_or_default();
        let (title, note, cover, to) = if g.is_object() {
            (some(&[&g["title"], &g["noticeMsg"]]), some(&[&g["subTitle"], &g["subTag"], &g["tag"]]), &g["cover"], way(&[&g["nativeUrl"], &g["webUrl"], &g["nativeUrl0"], &g["nativeUrl1"]]))
        } else if p.is_object() {
            (some(&[&p["title"], &p["text"]]), some(&[&p["text"]]), &p["coverUrl"], way(&[&p["url"]]))
        } else {
            return None;
        };
        if title.is_empty() { return None }
        let note = if note == title { String::new() } else { note };
        let words = text(&v["msg"]).trim().to_string();
        // 卡片上已经写了的不再重复一遍
        let words = if [&title, &note].iter().any(|s| **s == flat(&words)) { String::new() } else { words };
        Some((Self { title, note, cover: asset(&text(cover)).unwrap_or_default(), to }, words))
    }
}

/// 朋友直接发来的邀请链接，收成一张卡片；另外是去掉链接后剩下的话。
/// 只用来显示：核对私信发没发出去要用原文，所以不改 `Message`
pub fn linked(words: &str) -> Option<(Slip, String)> {
    let (i, rest) = Invite::cut(words).ok()?;
    Some((Slip { title: tr("加入多人一起听").into(), note: String::new(), cover: String::new(), to: Some(To::Room(i.url())) }, rest))
}

/// 几行并成一行
fn flat(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// 对话列表里的最后一条，写成一行
pub fn brief(raw: &Value) -> String {
    let v = inner(raw);
    let own = flat(&text(&v["generalMsg"]["inboxBriefContent"]));
    if !own.is_empty() { return own }
    if let Some(Media::Voice { secs, .. }) = Media::parse(raw) && said(raw).is_empty() { return tf!("[语音] {} 秒", secs) }
    if let (Some((s, _)), true) = (Slip::parse(raw), text(&v["msg"]).trim().is_empty()) { return tf!("[卡片] {}", s.title) }
    let words = message_text(raw);
    linked(&words).map_or_else(|| flat(&words), |(_, rest)| tf!("[一起听邀请] {}", flat(&rest)).trim_end().into())
}

/// 1970 年起的第几天换成年月日
pub(super) fn ymd(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as u64, m, doy - (153 * mp + 2) / 5 + 1)
}
const HOUR: u64 = 3_600_000;
fn day(ms: u64) -> u64 {
    (ms + 8 * HOUR) / (24 * HOUR)
}
/// 按北京时间写。列表里只写一样，聊天里日期后面还带几点几分
pub fn moment(at: u64, now: u64, full: bool) -> String {
    if at == 0 { return String::new() }
    let s = (at + 8 * HOUR) / 60_000 % 1440;
    let hm = format!("{:02}:{:02}", s / 60, s % 60);
    let (d, today) = (day(at), day(now));
    let ((y, m, n), this) = (ymd(d), ymd(today).0);
    let date = match today.saturating_sub(d) {
        0 => return hm,
        1 => tr("昨天").into(),
        2..=6 => [tr("周四"), tr("周五"), tr("周六"), tr("周日"), tr("周一"), tr("周二"), tr("周三")][(d % 7) as usize].into(),
        _ if y == this => tf!("{}月{}日", m, n),
        _ if full => tf!("{}年{}月{}日", y, m, n),
        _ => format!("{y}/{m}/{n}"),
    };
    if full { format!("{date} {hm}") } else { date }
}
/// 隔了十分钟以上、换了一天，或者上次写时间已经是半小时前，就再写一次。`before` 是上一条和上次写的时间
pub fn pause(before: Option<(u64, u64)>, at: u64) -> bool {
    at > 0 && before.is_none_or(|(b, shown)| at.saturating_sub(b) > 600_000 || day(at) != day(b) || at.saturating_sub(shown) >= 1_800_000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cards_and_where_they_go() {
        let open = |native: &str, web: &str| Slip::parse(&json!({"msg": "新的 一周", "generalMsg": {"title": "每周歌单", "subTitle": "30 首", "cover": "http://p1.music.126.net/a.jpg", "nativeUrl": native, "webUrl": web}})).unwrap();
        let (s, words) = open("orpheus://open?url1=orpheus%3A%2F%2Fplaylist%2F12&url2=https%3A%2F%2Fy.music.163.com%2Fm%2Fplaylist%3Fid%3D12", "");
        assert_eq!((s.title.as_str(), s.note.as_str(), s.cover.as_str(), words.as_str()), ("每周歌单", "30 首", "https://p1.music.126.net/a.jpg", "新的 一周"));
        assert_eq!(s.to, Some(To::Item(Some(Kind::List), 12)));
        assert_eq!(open("", "http://music.163.com/#/song?id=7&x=1").0.to, Some(To::Item(None, 7)));
        assert_eq!(open("orpheus://nm/me", "http://st.music.163.com/a?b=1").0.to, Some(To::Web("https://st.music.163.com/a?b=1".into())));
        // 别处的网址、打不开的本地协议都不给点
        for bad in ["https://evil.com/song?id=7", "https://evil.com/.163.com", "https://a@music.163.com/song?id=7", "file:///c:/x", "orpheus://nm/me", "https://x163.com/"] {
            assert_eq!(open(bad, "").0.to, None, "{bad}")
        }
        let room = "https://st.music.163.com/listen-together/multishare/index.html?roomId=r1&inviterUid=5&isFLT=false";
        assert!(matches!(open(&format!("orpheus://open?url2={}", room.replace("&", "%26").replace("?", "%3F")), "").0.to, Some(To::Room(_))));
        // 手机上发的房间邀请：外面套两层，网页那一份只会让人升级
        let up = "https%3A%2F%2Fst.music.163.com%2Fapp-upgrade%2Findex%2Findex.html%3Ftype%3D1";
        let join = |q: &str| open(&format!("orpheus://open?url1=orpheus%3A%2F%2Fnm%2FmultiListenTogether%2FjoinRoom%3F{q}&url2={up}"), "").0.to;
        assert_eq!(join("roomId%3Dr1%26inviterId%3D5"), Some(To::Room(room.into())));
        assert_eq!(join("roomId%3Dr1"), None);
        assert_eq!(open("orpheus://event?id=3&userId=4&x=1", "").0.to, Some(To::Web("https://music.163.com/#/event?id=3&uid=4".into())));
        assert_eq!(open("orpheus://rnpage?component=a&artistId=9", "").0.to, Some(To::Item(Some(Kind::Artist), 9)));
        let (s, words) = Slip::parse(&json!({"msg": "看看", "promotionUrl": {"title": "活动", "text": "活动", "url": "https://music.163.com/x", "coverUrl": ""}})).unwrap();
        assert_eq!((s.note.as_str(), words.as_str()), ("", "看看"));
        assert!(Slip::parse(&json!({"msg": "你好"})).is_none());
    }

    #[test]
    fn links_from_outside() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let code = |v: Value| format!("orpheus://{}", STANDARD.encode(v.to_string()));
        let link = Invite { room: "ab_12".into(), from: "77".into() }.url();
        let want = Some(To::Room(link.clone()));
        let page = code(json!({"cmd": "listentogether", "refer": "inbox_invite", "roomId": "ab_12", "inviterId": "77"}));
        for l in [page.clone(), format!("{page}/"), page.replace('=', "%3D"), page.replacen("orpheus", "ORPHEUS", 1),
            code(json!({"cmd": "listentogether", "roomId": "ab_12", "inviterId": 77})),
            "orpheus://nm/multiListenTogether/joinRoom?roomId=ab_12&inviterId=77&listenTogetherRefer=third_party_invite".into(),
            link] {
            assert_eq!(outside(&l), want, "{l}")
        }
        // 歌曲页上“点击打开客户端”给的就是第一种
        for (l, to) in [(code(json!({"type": "song", "id": "28864011", "cmd": "play"})), To::Item(None, 28864011)),
            (format!("{}/", code(json!({"type": "song", "id": 7, "cmd": "play", "channel": "webset"}))), To::Item(None, 7)),
            (code(json!({"type": "playlist", "id": 12, "cmd": "play"})), To::Item(Some(Kind::List), 12)),
            (code(json!({"type": "album", "id": "9", "cmd": "play"})), To::Item(Some(Kind::Album), 9)),
            ("Orpheus://song/7".into(), To::Item(None, 7)), ("orpheus://artist?id=5".into(), To::Item(Some(Kind::Artist), 5)),
            ("orpheus://open?url1=orpheus%3A%2F%2Fplaylist%2F12".into(), To::Item(Some(Kind::List), 12))] {
            assert_eq!(outside(&l), Some(to), "{l}")
        }
        // 别的命令、改过房间号的、乱写的都不认
        for l in [code(json!({"cmd": "download", "type": "song", "id": "1"})), code(json!({"cmd": "play", "type": "program", "id": "1"})), code(json!({"cmd": "play", "type": "song", "id": "0"})),
            code(json!({"cmd": "play", "type": "song", "id": "1/2"})), code(json!({"cmd": "play", "id": "1"})), "https://music.163.com/song?id=7".into(), code(json!({"cmd": "listentogether", "roomId": "a&b=1", "inviterId": "77"})),
            code(json!({"cmd": "listentogether", "roomId": "ab"})), "orpheus://".into(), "orpheus://!!!".into(), "一二三四五六七".into(), "https://evil.com/?roomId=ab_12&inviterUid=77".into()] {
            assert_eq!(outside(&l), None, "{l}")
        }
    }

    #[test]
    fn one_line_each() {
        assert_eq!(brief(&json!({"msg": "长的\n全文", "generalMsg": {"title": "题", "inboxBriefContent": "摘要\n一行"}})), "摘要 一行");
        assert_eq!(brief(&json!({"msg": "", "msgVoiceInfo": {"duration": 12, "nosKey": "ymusic/v.wav"}})), "[语音] 12 秒");
        assert_eq!(brief(&json!({"msg": "", "promotionUrl": {"title": "活动"}})), "[卡片] 活动");
        assert_eq!(brief(&json!("{\"msg\":\"一\\n二\"}")), "一 二");
        let url = "https://st.music.163.com/listen-together/multishare/index.html?roomId=r1&inviterUid=5&isFLT=false";
        assert_eq!(brief(&json!({"msg": format!("来听歌\n{url}")})), "[一起听邀请] 来听歌");
        assert_eq!(brief(&json!({"msg": url})), "[一起听邀请]");
        assert_eq!(linked(url).unwrap().0.to, Some(To::Room(url.into())));
        assert!(linked("https://music.163.com/song?id=1").is_none());
    }

    #[test]
    fn times() {
        // 2026-12-30 周三 14:20（北京）
        let now = 1_798_611_600_000;
        let ago = |h: u64| now - h * HOUR;
        let list: Vec<_> = [1, 15, 48, 240, 9000].map(|h| moment(ago(h), now, false)).into();
        assert_eq!(list, ["13:20", "昨天", "周一", "12月20日", "2025/12/20"]);
        assert_eq!(moment(ago(15), now, true), "昨天 23:20");
        assert_eq!(moment(ago(9000), now, true), "2025年12月20日 14:20");
        assert_eq!(moment(0, now, true), "");
        assert_eq!(ymd(11_016), (2000, 2, 29));
        let at = |prev: u64, shown: u64| pause(Some((now - prev * 60_000, now - shown * 60_000)), now);
        assert!(pause(None, now) && !at(1, 20) && at(12, 12) && at(1, 30) && !pause(Some((1, 1)), 0));
    }
}
