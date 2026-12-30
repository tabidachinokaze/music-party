//! 从接口 JSON 取出界面需要的字段。缺字段时给空值，不猜测。
use crate::core::tongue::tr;
use crate::tf;
use serde_json::Value;
use std::sync::Arc;

pub fn num(v: &Value) -> u64 {
    v.as_u64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0)
}
pub fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Song {
    pub id: u64,
    pub name: String,
    pub artist: String,
    pub artist_id: u64,
    /// 每位歌手的名字和编号；旧版本存下的记录里没有
    pub artists: Vec<(String, u64)>,
    pub album: String,
    pub album_id: u64,
    pub cover: String,
    pub ms: u64,
    /// 无音源（下架或地区限制）
    pub dead: bool,
    /// 当前账号只能试听
    pub trial: bool,
}

/// 歌手们，去掉没有名字的
pub fn artists(v: &Value) -> Vec<(String, u64)> {
    list(v).iter().map(|a| (text(&a["name"]), num(&a["id"]))).filter(|a| !a.0.is_empty()).collect()
}

impl Song {
    /// 可以逐个点开的歌手
    pub fn singers(&self) -> Vec<(String, u64)> {
        if self.artists.is_empty() && !self.artist.is_empty() { vec![(self.artist.clone(), self.artist_id)] } else { self.artists.clone() }
    }
    pub fn parse(v: &Value, privilege: Option<&Value>) -> Self {
        let ar = if v["ar"].is_array() { &v["ar"] } else { &v["artists"] };
        let al = if v["al"].is_object() { &v["al"] } else { &v["album"] };
        let p = privilege.or_else(|| v.get("privilege")).filter(|p| p.is_object());
        let st = p.map_or(0, |p| p["st"].as_i64().unwrap_or(0));
        let pl = p.map_or(1, |p| num(&p["pl"]));
        Self {
            id: num(&v["id"]),
            name: text(&v["name"]),
            artist: list(ar).iter().map(|a| text(&a["name"])).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" / "),
            artist_id: list(ar).first().map_or(0, |a| num(&a["id"])),
            artists: artists(ar),
            album: text(&al["name"]),
            album_id: num(&al["id"]),
            cover: text(&al["picUrl"]),
            ms: num(if v["dt"].is_null() { &v["duration"] } else { &v["dt"] }),
            dead: st < 0,
            trial: st >= 0 && pl == 0,
        }
    }
    pub fn many(songs: &Value, privileges: &Value) -> Vec<Self> {
        list(songs)
            .iter()
            .map(|s| Self::parse(s, list(privileges).iter().find(|p| p["id"] == s["id"])))
            .filter(|s| s.id != 0)
            .collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub id: u64,
    pub name: String,
    pub note: String,
    pub cover: String,
}

impl Card {
    pub fn many(v: &Value, note: impl Fn(&Value) -> String) -> Vec<Self> {
        list(v)
            .iter()
            .map(|c| Self {
                id: num(&c["id"]),
                name: text(&c["name"]),
                note: note(c),
                cover: ["coverImgUrl", "picUrl", "img1v1Url"].iter().map(|k| text(&c[*k])).find(|s| !s.is_empty()).unwrap_or_default(),
            })
            .filter(|c| c.id != 0)
            .collect()
    }
}

/// 列表页能打开的三种东西
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    List,
    Artist,
    Album,
}

/// 搜索结果的一页
#[derive(Clone, Debug, Default)]
pub struct Hit {
    pub songs: Vec<Song>,
    pub cards: Vec<Card>,
    pub people: Vec<Friend>,
    /// 按歌词搜时，对上的那一句
    pub words: std::collections::HashMap<u64, String>,
    pub total: usize,
}

/// 音乐云盘的一页
#[derive(Clone, Debug, Default)]
pub struct CloudPage {
    pub songs: Vec<Song>,
    /// 歌曲编号对应的云盘编号和文件大小。对上曲库后两个编号可能不同，删除要用云盘那个
    pub files: std::collections::HashMap<u64, (u64, u64)>,
    pub count: u64,
    pub size: u64,
    /// 一共能放多少
    pub max: u64,
    pub more: bool,
}
impl CloudPage {
    pub fn parse(v: &Value) -> Self {
        let mut files = std::collections::HashMap::new();
        let songs = list(&v["data"]).iter().map(|x| {
            let mut s = Song::parse(&x["simpleSong"], None);
            // 没对上曲库的歌，名字和歌手在外面那层
            if s.id == 0 { s.id = num(&x["songId"]) }
            if s.name.is_empty() { s.name = text(&x["songName"]) }
            if s.artist.is_empty() { s.artist = text(&x["artist"]) }
            if s.album.is_empty() { s.album = text(&x["album"]) }
            files.insert(s.id, (Some(num(&x["songId"])).filter(|n| *n > 0).unwrap_or(s.id), num(&x["fileSize"])));
            s
        }).filter(|s| s.id != 0).collect();
        Self { songs, files, count: num(&v["count"]), size: num(&v["size"]), max: num(&v["maxSize"]), more: v["hasMore"] == true }
    }
}

/// 听歌足迹。接口里累计和每年是秒，每天和一段的合计是分钟
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Steps {
    pub total: u64,
    pub week: Stretch,
    pub month: Stretch,
    /// 从早到晚
    pub years: Vec<Year>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stretch {
    pub mins: u64,
    pub days: u64,
    /// 日期和分钟
    pub each: Vec<(String, u64)>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Year {
    pub year: u64,
    pub plays: u64,
    pub secs: u64,
}
impl Stretch {
    pub fn parse(v: &Value) -> Self {
        let b = &v["data"]["listenTimeDistributionBlock"];
        Self { mins: num(&b["playDuration"]), days: num(&b["listenDays"]), each: list(&b["durationDetails"]).iter().map(|d| (text(&d["period"]), num(&d["duration"]))).collect() }
    }
}
impl Year {
    pub fn many(v: &Value) -> Vec<Self> {
        let mut l: Vec<_> = list(&v["data"]["yearItems"]).iter().map(|y| Self { year: num(&y["year"]), plays: num(&y["playNum"]), secs: num(&y["playDuration"]) }).collect();
        l.sort_by_key(|y| y.year);
        l
    }
}
/// 对上的几句里，挑真的有这个词的那一句；没有就用第一句
pub fn line_with(lines: &str, word: &str) -> String {
    let plain = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
    let want = plain(word);
    let mut all = lines.lines().map(str::trim).filter(|l| !l.is_empty());
    all.clone().find(|l| plain(l).contains(&want)).or_else(|| all.next()).unwrap_or_default().into()
}

/// 名单里的一个人，以及我和这个人的关系
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Friend {
    pub uid: u64,
    pub name: String,
    pub avatar: String,
    pub sign: String,
    /// 我关注了这个人
    pub followed: bool,
    /// 这个人关注了我
    pub fan: bool,
    /// 没互相关注的认证号，多半是歌手和官方
    pub official: bool,
}
impl Friend {
    pub fn parse(v: &Value) -> Self {
        let yes = |k: &str| v[k].as_bool() == Some(true);
        Self {
            uid: num(&v["userId"]),
            name: text(&v["nickname"]),
            avatar: text(&v["avatarUrl"]),
            sign: text(&v["signature"]).split_whitespace().collect::<Vec<_>>().join(" "),
            followed: yes("followed"),
            fan: yes("followMe") || yes("mutual"),
            official: !yes("mutual") && num(&v["authStatus"]) != 0,
        }
    }
    pub fn many(v: &Value) -> Vec<Self> {
        list(v).iter().map(Self::parse).filter(|f| f.uid != 0).collect()
    }
    pub fn bond(&self) -> &'static str {
        match (self.followed, self.fan) {
            (true, true) => tr("互相关注"),
            (true, false) => tr("已关注"),
            (false, true) => tr("关注了你"),
            _ => "",
        }
    }
}

/// 主页上的资料。生日、地区、绑定等与听歌无关的不取
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    pub who: Friend,
    pub level: u64,
    /// 累计听过几首
    pub heard: u64,
    pub follows: u64,
    pub fans: u64,
    /// 听歌排行能不能看
    pub open_rank: bool,
}

/// 一个人公开的歌单
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shelf {
    /// 喜欢的音乐；对方没有公开时没有
    pub love: Option<Card>,
    pub own: Vec<Card>,
    pub saved: Vec<Card>,
}
impl Shelf {
    pub fn parse(v: &Value, uid: u64) -> Self {
        let mut out = Self::default();
        for p in list(v) {
            let Some(card) = Card::many(&Value::Array(vec![p.clone()]), |c| tf!("{} 首", num(&c["trackCount"]))).pop() else { continue };
            if num(&p["userId"]) != uid {
                out.saved.push(card)
            } else if num(&p["specialType"]) == 5 {
                out.love = Some(card)
            } else {
                out.own.push(card)
            }
        }
        out
    }
}

#[derive(Clone, Debug, Default)]
pub struct Playlist {
    pub card: Card,
    pub owner: String,
    /// 建歌单的人，或歌手自己的账号，可以打开主页；没有就是 0
    pub owner_id: u64,
    /// 专辑的歌手们，可以点开
    pub by: Vec<(String, u64)>,
    pub about: String,
    /// 尚未取详情的歌曲
    pub rest: Vec<u64>,
    pub total: usize,
    pub songs: Arc<Vec<Song>>,
    /// 我收藏了没有；不知道或不能收藏时没有
    pub fav: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Comment {
    pub id: u64,
    pub uid: u64,
    pub who: String,
    pub avatar: String,
    /// 时间和地区
    pub when: String,
    /// 被回复的那条：谁、说了什么
    pub quote: Option<(String, String)>,
    pub quote_id: u64,
    pub text: String,
    pub likes: u64,
    pub liked: bool,
    /// 下面有几条回复
    pub replies: u64,
}

impl Comment {
    pub fn many(v: &Value) -> Vec<Self> {
        list(v).iter().map(Self::parse).collect()
    }
    pub fn parse(c: &Value) -> Self {
        let q = &c["beReplied"][0];
        Self {
            id: num(&c["commentId"]),
            uid: num(&c["user"]["userId"]),
            who: text(&c["user"]["nickname"]),
            avatar: text(&c["user"]["avatarUrl"]),
            when: [text(&c["timeStr"]), text(&c["ipLocation"]["location"])].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(tr("，")),
            quote: Some((text(&q["user"]["nickname"]), text(&q["content"]))).filter(|q| !q.1.is_empty()),
            quote_id: num(&q["beRepliedCommentId"]),
            text: text(&c["content"]),
            likes: num(&c["likedCount"]),
            liked: c["liked"].as_bool().unwrap_or(false),
            replies: num(&c["showFloorComment"]["replyCount"]).max(num(&c["replyCount"])),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chat {
    pub uid: u64,
    /// 显示的名字：有备注名用备注名
    pub who: String,
    pub nick: String,
    pub avatar: String,
    pub last: String,
    pub time: u64,
    pub unread: u64,
    /// 没互相关注的认证号，是哪种；朋友为空
    pub official: Option<&'static str>,
}
impl Chat {
    pub fn parse(m: &Value, me: u64) -> Self {
        let p = if num(&m["fromUser"]["userId"]) == me { &m["toUser"] } else { &m["fromUser"] };
        let (nick, remark) = (text(&p["nickname"]), text(&p["remarkName"]).trim().to_string());
        // 接口里的“已关注”总是假的，只有“互相关注”可信
        let known = p["mutual"].as_bool() == Some(true) || num(&p["authStatus"]) == 0;
        let official = (!known).then(|| if text(&p["artistName"]).is_empty() { tr("官方账号") } else { tr("歌手") });
        Self { uid: num(&p["userId"]), who: if remark.is_empty() { nick.clone() } else { remark }, nick, avatar: text(&p["avatarUrl"]), last: super::letter::brief(&m["lastMsg"]), time: num(&m["lastMsgTime"]), unread: num(&m["newMsgCount"]), official }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Message {
    pub id: u64,
    pub mine: bool,
    pub text: String,
    pub time: u64,
    /// 分享的歌曲、歌单、专辑、歌手
    pub shared: Option<Shared>,
    pub media: Option<Media>,
    /// 官方、歌手发的卡片
    pub slip: Option<super::letter::Slip>,
    /// 官方号代别人发的，这里是那个人
    pub by: String,
}
impl Message {
    pub fn parse(m: &Value, me: u64) -> Self {
        let raw = &m["msg"];
        let (shared, slip, media, text_) = if let Some((s, t)) = Shared::parse(raw) {
            (Some(s), None, None, t)
        } else if let Some((s, t)) = super::letter::Slip::parse(raw) {
            (None, Some(s), None, t)
        } else {
            let media = Media::parse(raw);
            // 有图有声时，不再写“[图片]”
            let t = if media.is_some() { said(raw) } else { message_text(raw) };
            (None, None, media, t)
        };
        Self { id: num(&m["id"]), mine: num(&m["fromUser"]["userId"]) == me, text: text_, time: num(&m["time"]), shared, media, slip, by: text(&m["realFromUser"]["nickname"]) }
    }
}

/// 私信里的图片或语音
#[derive(Clone, Debug, PartialEq)]
pub enum Media {
    Pic(super::room::Sticker),
    Voice { url: String, secs: u64 },
}
/// 内层可能又包成了一段 JSON 文字
pub(super) fn inner(v: &Value) -> Value {
    match v {
        Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
        v => v.clone(),
    }
}
/// 随消息写的话，没有就是空的
pub fn said(raw: &Value) -> String {
    let v = inner(raw);
    Some(text(&v["msg"])).filter(|s| !s.is_empty()).unwrap_or_else(|| text(&v["text"]["textBody"]))
}
/// 只接受网易云自己的图片、音频服务器
pub fn asset(url: &str) -> Option<String> {
    let url = url.replacen("http://", "https://", 1);
    let host = url.strip_prefix("https://")?.split(['/', '?', '#']).next()?;
    [".music.126.net", ".127.net", ".163yun.com", ".music.163.com"].iter().any(|d| host.ends_with(d)).then_some(url)
}
impl Media {
    /// 新旧两种消息的字段放在不同地方，逐个找
    pub fn parse(raw: &Value) -> Option<Self> {
        let env = inner(raw);
        let nested = inner(&env["msgBody"]);
        let root = if env["msgType"].is_null() && !nested["msgType"].is_null() { nested } else { env };
        let body = inner(if root["body"].is_null() { &root["msgBody"] } else { &root["body"] });
        let kind = num(&root["msgType"]);
        let get = |k: &str| inner(if body[k].is_null() { &root[k] } else { &body[k] });
        if let Some(s) = super::room::Sticker::parse(&get("emoji")) {
            return Some(Self::Pic(s));
        }
        let first = |v: &Value, keys: &[&str]| keys.iter().find_map(|k| asset(&text(&v[*k])));
        let sound = |v: &Value| {
            let url = first(v, &["voiceUrl", "url"]).or_else(|| first(&v["playUrlInfo"], &["url"]))?;
            // 语音按秒记，个别地方是毫秒
            let secs = match num(&v["duration"]) { n if n > 600 => n.div_ceil(1000), n => n };
            Some(Self::Voice { url, secs })
        };
        let picture = |v: &Value| {
            let mut v = if v.is_string() { serde_json::json!({"url": v}) } else { v.clone() };
            let url = first(&v, &["url", "originUrl", "originalUrl", "picUrl", "imgUrl", "emojiImgUrl"])?;
            if !v.is_object() { return None }
            v["emojiImgUrl"] = url.into();
            if v["emojiName"].is_null() { v["emojiName"] = v["name"].clone() }
            super::room::Sticker::parse(&v).map(Self::Pic)
        };
        for k in ["voice", "audio"] {
            if let Some(m) = sound(&get(k)) { return Some(m) }
        }
        // 旧记录接口里的语音只给存储位置：桶/对象
        let old = get("msgVoiceInfo");
        if let Some((bucket, key)) = old["nosKey"].as_str().and_then(|k| k.split_once('/')).filter(|(b, k)| b.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') && !k.is_empty() && !k.contains(['?', '#', '@']) && !k.contains("..")) {
            return sound(&serde_json::json!({"voiceUrl": format!("https://{bucket}.nos-hz.163yun.com/{key}"), "duration": old["duration"]}));
        }
        if body["voiceUrl"].is_string() || kind == 4 { return sound(&body) }
        for k in ["pics", "pictures", "images"] {
            if let Some(m) = picture(&get(k)[0]) { return Some(m) }
        }
        for k in ["picInfo", "picture", "image"] {
            let v = if root[k].is_string() { root[k].clone() } else { get(k) };
            if let Some(m) = picture(&v) { return Some(m) }
        }
        if kind == 1 { picture(&body) } else { None }
    }
}

/// 私信里分享的东西，可以点开；`kind` 为空表示一首歌
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shared {
    pub kind: Option<Kind>,
    pub card: Card,
}
impl Shared {
    /// 返回卡片和随卡片写的话
    pub fn parse(raw: &Value) -> Option<(Self, String)> {
        let parsed;
        let v = match raw {
            Value::String(s) => {
                parsed = serde_json::from_str::<Value>(s).ok()?;
                &parsed
            }
            v => v,
        };
        for (key, kind) in [("song", None), ("album", Some(Kind::Album)), ("playlist", Some(Kind::List)), ("artist", Some(Kind::Artist))] {
            let x = &v[key];
            let (id, name) = (num(&x["id"]), text(&x["name"]));
            if id == 0 || name.is_empty() {
                continue;
            }
            let card = if kind.is_none() {
                let s = Song::parse(x, None);
                Card { id, name, note: s.artist, cover: s.cover }
            } else {
                let note = if kind == Some(Kind::Album) { text(&x["artist"]["name"]) } else { text(&x["creator"]["nickname"]) };
                Card { id, name, note, cover: ["coverImgUrl", "picUrl", "img1v1Url"].iter().map(|k| text(&x[*k])).find(|s| !s.is_empty()).unwrap_or_default() }
            };
            return Some((Self { kind, card }, text(&v["msg"])));
        }
        None
    }
}

/// 私信内容：文字直接显示；资源类只给出可确认的名称
pub fn message_text(raw: &Value) -> String {
    let parsed;
    let v = match raw {
        Value::String(s) => {
            parsed = serde_json::from_str::<Value>(s).unwrap_or_else(|_| Value::String(s.clone()));
            &parsed
        }
        v => v,
    };
    let t = text(&v["msg"]);
    for (key, label) in [("song", tr("歌曲")), ("album", tr("专辑")), ("playlist", tr("歌单")), ("artist", tr("歌手"))] {
        let name = text(&v[key]["name"]);
        if !name.is_empty() {
            return format!("[{label}] {name}");
        }
    }
    if t.is_empty() {
        match Media::parse(raw) {
            Some(Media::Pic(_)) => return tr("[图片]").into(),
            Some(Media::Voice { .. }) => return tr("[语音]").into(),
            None => {
                // 活动、邀请之类的卡片，至少说清是什么
                let title = ["title", "noticeMsg"].iter().map(|k| text(&v["generalMsg"][*k])).find(|s| !s.is_empty());
                if let Some(t) = title { return tf!("[卡片] {}", t) }
            }
        }
    }
    if !t.is_empty() { t } else if let Value::String(s) = v { s.clone() } else { tr("[暂不支持显示的消息]").into() }
}

pub fn clock(ms: u64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pictures_and_voices() {
        let wrap = |kind: u8, body: Value| json!({"msgType": kind, "body": body.to_string(), "text": {"textBody": ""}}).to_string();
        let pic = json!(wrap(1, json!({"url": "http://p1.music.126.net/a.png", "width": 800, "height": 400, "name": "桥.png", "emojiId": 0, "emojiGroupId": "0"})));
        let Some(Media::Pic(s)) = Media::parse(&pic) else { panic!() };
        assert_eq!((s.id.as_str(), s.name.as_str(), s.url.as_str(), s.w, s.h), ("0", "桥.png", "https://p1.music.126.net/a.png", 800, 400));
        assert_eq!((message_text(&pic).as_str(), said(&pic).as_str()), ("[图片]", ""));
        let v = json!({"msgBody": {"msgType": 4, "body": {"voiceUrl": "https://ymusic.nos-hz.163yun.com/v.wav", "duration": 7}}});
        assert_eq!(Media::parse(&v), Some(Media::Voice { url: "https://ymusic.nos-hz.163yun.com/v.wav".into(), secs: 7 }));
        assert_eq!(message_text(&v), "[语音]");
        let old = json!({"msg": "", "type": 1018, "msgVoiceInfo": {"duration": 18, "voiceKey": "62014101234", "nosKey": "ymusic/a/b/v.wav"}});
        assert_eq!(Media::parse(&json!(old.to_string())), Some(Media::Voice { url: "https://ymusic.nos-hz.163yun.com/a/b/v.wav".into(), secs: 18 }));
        assert_eq!(message_text(&old), "[语音]");
        assert_eq!(Media::parse(&json!({"msgVoiceInfo": {"nosKey": "evil.com#/v.wav"}})), None);
        assert_eq!(message_text(&json!({"msg": "", "type": 23, "generalMsg": {"title": "加入一起听"}})), "[卡片] 加入一起听");
        // 旧消息里的图片带着文字；别处的地址不取
        let old = json!({"msg": "看", "picInfo": {"picUrl": "https://p2.music.126.net/b.jpg"}});
        assert!(matches!(Media::parse(&old), Some(Media::Pic(_))));
        assert_eq!(said(&old), "看");
        assert_eq!(Media::parse(&json!({"msgType": 1, "body": {"url": "https://example.com/a.png"}})), None);
        assert_eq!(Media::parse(&json!({"msg": "你好", "type": 6})), None);
        assert_eq!(asset("https://evil.com/.127.net"), None);
    }

    #[test]
    fn song_flags() {
        let v = json!({"id": "9007199254740993", "name": "n", "ar": [{"id": 1, "name": "a"}, {"name": "b"}], "al": {"name": "x", "picUrl": "u"}, "dt": 61000});
        let s = Song::parse(&v, Some(&json!({"st": -200, "pl": 0})));
        assert_eq!((s.id, s.artist.as_str(), s.dead, s.trial), (9007199254740993, "a / b", true, false));
        assert!(Song::parse(&v, Some(&json!({"st": 0, "pl": 0}))).trial);
        assert!(!Song::parse(&v, None).trial);
        assert_eq!(clock(s.ms), "1:01");
    }

    #[test]
    fn people_and_shelves() {
        let f = Friend::parse(&json!({"userId": 7, "nickname": "甲", "signature": "一\n 二", "followed": true, "mutual": true}));
        assert_eq!((f.sign.as_str(), f.bond()), ("一 二", "互相关注"));
        assert_eq!(Friend::parse(&json!({"userId": 7, "followMe": true})).bond(), "关注了你");
        let l = json!([{"id": 1, "userId": 7, "specialType": 5}, {"id": 2, "userId": 7}, {"id": 3, "userId": 8, "specialType": 5}]);
        let s = Shelf::parse(&l, 7);
        assert_eq!((s.love.map(|c| c.id), s.own[0].id, s.saved[0].id), (Some(1), 2, 3));
        // 没公开喜欢的音乐
        assert!(Shelf::parse(&json!([{"id": 2, "userId": 7}]), 7).love.is_none());
    }

    #[test]
    fn messages() {
        assert_eq!(message_text(&json!("{\"msg\":\"你好\"}")), "你好");
        assert_eq!(message_text(&json!({"album": {"name": "沿河散步"}})), "[专辑] 沿河散步");
        assert_eq!(message_text(&json!("纯文字")), "纯文字");
        let (s, words) = Shared::parse(&json!("{\"msg\":\"听听\",\"song\":{\"id\":7,\"name\":\"歌\",\"artists\":[{\"name\":\"人\"}],\"album\":{\"picUrl\":\"u\"}}}")).unwrap();
        assert_eq!((s.kind, s.card, words.as_str()), (None, Card { id: 7, name: "歌".into(), note: "人".into(), cover: "u".into() }, "听听"));
        assert_eq!(Shared::parse(&json!({"playlist": {"id": 9, "name": "单"}})).unwrap().0.kind, Some(Kind::List));
        // 没有编号就不能点开，仍按文字显示
        assert!(Shared::parse(&json!({"album": {"name": "沿河散步"}})).is_none() && Shared::parse(&json!("纯文字")).is_none());
        assert_eq!(message_text(&json!({"type": 9})), "[暂不支持显示的消息]");
    }
}
