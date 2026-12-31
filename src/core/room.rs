//! 多人房间的状态与时间线。以服务端为准：较旧的版本不覆盖较新的。
use crate::core::tongue::tr;
use super::model::{num, text};
use serde_json::Value;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Member {
    pub uid: u64,
    pub name: String,
    pub avatar: String,
    pub pushed: u64,
    pub likes: u64,
    pub left: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pick {
    pub song_id: u64,
    pub biz_id: u64,
    pub title: String,
    pub artist: String,
    pub cover: String,
    pub by: String,
    pub by_uid: u64,
    pub ups: u64,
    pub upped: bool,
    pub lit: u64,
}

#[derive(Clone, Debug)]
pub struct Timeline {
    pub song_id: u64,
    pub biz_id: u64,
    pub by_uid: u64,
    pub version: u64,
    pub total_ms: u64,
    pub lit: u64,
    played: u64,
    sampled: Instant,
}

impl Timeline {
    pub fn parse(v: &Value, sampled: Instant) -> Option<Self> {
        let p = &v["playSong"];
        let song_id = num(&p["songId"]);
        (song_id != 0).then(|| Self {
            song_id,
            biz_id: num(&p["songBizId"]),
            by_uid: num(&p["songRcmdUid"]),
            version: num(&v["version"]),
            total_ms: num(&v["songDuration"]),
            lit: num(&v["playingSongZanCnt"]),
            played: num(&v["playedTime"]),
            sampled,
        })
    }
    /// 房间此刻的播放位置
    pub fn position(&self, now: Instant) -> u64 {
        let ms = self.played + now.saturating_duration_since(self.sampled).as_millis() as u64;
        if self.total_ms > 0 { ms.min(self.total_ms) } else { ms }
    }
}

#[derive(Clone, Debug)]
pub struct Room {
    pub id: String,
    pub chat_id: String,
    pub owner: u64,
    pub private: bool,
    /// 1 私密好友房，2 公开好友房，3 匹配房
    pub kind: u64,
    pub tags: Vec<String>,
    pub online: u64,
    pub members: Vec<Member>,
    pub now: Option<Timeline>,
    pub queue: Vec<Pick>,
    pub played: Vec<Pick>,
}

/// 一条推送带来的变化
#[derive(Debug, Default, PartialEq)]
pub struct Pushed {
    pub song: bool,
    pub queue: bool,
    pub people: bool,
}

impl Room {
    pub fn parse(snap: &Value, sampled: Instant) -> Option<Self> {
        let id = text(&snap["roomId"]);
        let (info, agg) = (&snap["multiRoomInfoDTO"], &snap["multiLtRoomUserAgg"]);
        (!id.is_empty()).then(|| Self {
            id,
            chat_id: text(&info["chatRoomId"]),
            owner: num(&info["creatorId"]),
            private: num(&info["roomBizType"]) == 1,
            kind: num(&info["roomBizType"]),
            tags: snap["roomTagList"].as_array().map(|t| t.iter().map(text).collect()).unwrap_or_default(),
            online: num(&agg["onlineNums"]),
            members: agg["onlineUserInfos"].as_array().map(|m| m.iter().map(|u| Member { uid: num(&u["uid"]), name: text(&u["nickname"]), avatar: text(&u["avatar"]), ..Default::default() }).collect()).unwrap_or_default(),
            now: Timeline::parse(&snap["roomPlaySongInfo"], sampled),
            queue: vec![],
            played: vec![],
        })
    }

    /// 处理实时推送。进度直接采用；待播、人数只判断有没有变，内容另查。
    pub fn push(&mut self, kind: i64, v: &Value, now: Instant) -> Pushed {
        let mut out = Pushed::default();
        let from = text(&v["roomId"]);
        if !from.is_empty() && from != self.id {
            return out;
        }
        match kind {
            30000 => {
                let Some(mut t) = Timeline::parse(v, now) else { return out };
                let old = self.now.as_ref();
                // 推送里没有点赞数，同一首沿用原来的
                if let Some(o) = old.filter(|o| o.biz_id == t.biz_id) {
                    t.lit = o.lit
                }
                out.queue = old.is_none_or(|o| t.version > o.version);
                out.song = self.apply(t);
            }
            30005 => {
                if let Some(n) = v["onlineNums"].as_u64() {
                    out.people = n != self.online;
                    self.online = n
                }
            }
            _ => {}
        }
        out
    }

    /// 返回是否换歌。版本较旧的结果丢弃；同版本取采样较新的。
    pub fn apply(&mut self, t: Timeline) -> bool {
        if let Some(old) = &self.now {
            if t.version < old.version || (t.version == old.version && t.sampled < old.sampled) {
                return false;
            }
        }
        let changed = self.now.as_ref().map(|o| o.biz_id) != Some(t.biz_id);
        self.now = Some(t);
        changed
    }

    /// 待播：服务端首批可能含正在播放的那条，按推荐 ID 去掉
    pub fn upcoming(&self) -> impl Iterator<Item = &Pick> {
        let cur = self.now.as_ref().map(|n| n.biz_id);
        self.queue.iter().filter(move |p| Some(p.biz_id) != cur)
    }

    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            1 => tr("私密好友房"),
            2 => tr("公开好友房"),
            3 => tr("匹配房"),
            _ => tr("多人房间"),
        }
    }

    /// 实际匹配也可能把用户送进开放的好友房。手动建房或通过邀请进入的好友房不展示换房。
    pub fn can_rematch(&self, matched_here: bool) -> bool {
        self.kind == 3 || (self.kind == 2 && matched_here)
    }
    pub fn invite_url(&self, me: u64) -> String {
        format!("https://st.music.163.com/listen-together/multishare/index.html?roomId={}&inviterUid={me}&isFLT=false", self.id)
    }
}

/// 离开房间时转成自己的队列：听过的、正在放的、待播的。听过的传入时最新在前。
pub fn handoff(played: &[Pick], waiting: &[Pick], now: (u64, u64)) -> (Vec<u64>, usize) {
    let (song, biz) = now;
    let ahead: Vec<_> = waiting.iter().filter(|p| p.biz_id != biz).collect();
    let mut ids: Vec<u64> = played.iter().rev().filter(|p| p.biz_id != biz && !ahead.iter().any(|a| a.biz_id == p.biz_id)).map(|p| p.song_id).collect();
    let at = ids.len();
    ids.push(song);
    ids.extend(ahead.iter().map(|p| p.song_id));
    (ids, at)
}

/// 朋友发来的多人邀请
#[derive(Debug, Clone, PartialEq)]
pub struct Invite {
    pub room: String,
    pub from: String,
}
impl Invite {
    /// 从粘贴的文字里找官方邀请链接；只认官方地址
    pub fn find(text: &str) -> Result<Self, &'static str> {
        Self::cut(text).map(|(i, _)| i)
    }
    /// 找到的邀请，和去掉链接以后剩下的话
    pub fn cut(text: &str) -> Result<(Self, String), &'static str> {
        const NO: &str = "没有找到一起听的邀请链接";
        let text = text.replace("\\&", "&").replace("&amp;", "&");
        let at = text.find("https://").ok_or(tr(NO))?;
        let rest = &text[at + 8..];
        let url = rest.split(|c: char| c.is_whitespace() || "<>\"“”)）]，。".contains(c)).next().unwrap_or_default();
        let (path, query) = url.split_once('?').ok_or(tr(NO))?;
        match path.trim_end_matches('/') {
            "st.music.163.com/listen-together/multishare/index.html" => {}
            "st.music.163.com/listen-together/share" => return Err(tr("这是双人一起听的链接，请让朋友发多人房间的邀请")),
            _ => return Err(tr(NO)),
        }
        let get = |k: &str| {
            let mut all = query.split('&').filter_map(|p| p.split_once('=')).filter(|(n, _)| *n == k).map(|(_, v)| v);
            all.next().filter(|_| all.next().is_none())
        };
        if query.split('&').any(|p| p.split_once('=').is_some_and(|(k, v)| k == "isFLT" && !v.eq_ignore_ascii_case("false"))) {
            return Err(tr("这是跟听邀请，请让朋友发多人房间的邀请"));
        }
        let (room, from) = get("roomId").zip(get("inviterUid")).ok_or(tr("邀请链接不完整"))?;
        let good = valid_room_id(room) && from.len() <= 24 && from.chars().all(|c| c.is_ascii_digit()) && from.chars().any(|c| c != '0');
        if !good { return Err(tr("邀请链接不完整")) }
        // 包着链接的括号、引号和引出它的冒号一起去掉
        let a = text[..at].trim_end().trim_end_matches(['(', '（', '[', '<', '"', '“', '：', ':']).trim_end();
        let b = rest[url.len()..].trim_start_matches([')', '）', ']', '>', '"', '”', '，', '。']).trim_start();
        let words = if a.is_empty() || b.is_empty() { format!("{a}{b}") } else { format!("{a} {b}") };
        Ok((Self { room: room.into(), from: from.into() }, words))
    }
    pub fn url(&self) -> String {
        format!("https://st.music.163.com/listen-together/multishare/index.html?roomId={}&inviterUid={}&isFLT=false", self.room, self.from)
    }
}

pub(super) fn valid_room_id(room: &str) -> bool {
    !room.is_empty() && room.len() <= 128 && room.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
}

/// 邀请对应的房间概况
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Peek {
    pub open: bool,
    pub who: String,
    pub song: String,
}

pub fn picks(v: &Value) -> Vec<Pick> {
    v.as_array()
        .map(|l| {
            l.iter()
                .map(|x| {
                    let s = &x["songInfo"];
                    Pick {
                        song_id: num(&s["resourceId"]),
                        biz_id: num(&s["bizId"]),
                        title: text(&s["title"]),
                        artist: s["artistName"].as_array().map(|a| a.iter().map(text).collect::<Vec<_>>().join(" / ")).unwrap_or_default(),
                        cover: text(&s["coverUrl"]),
                        by: text(&x["nickname"]),
                        by_uid: num(&x["rcmdUid"]),
                        ups: num(&s["upCnt"]),
                        upped: s["uped"].as_bool().or(x["uped"].as_bool()).unwrap_or(false),
                        lit: num(&s["zanCnt"]),
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn members(v: &Value) -> Vec<Member> {
    v.as_array()
        .map(|l| {
            l.iter()
                .map(|u| Member { uid: num(&u["userId"]), name: text(&u["nickname"]), avatar: text(&u["avatarUrl"]), pushed: num(&u["rcmdSongCount"]), likes: num(&u["likeCount"]), left: u["leave"].as_bool().unwrap_or(false) })
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Talk {
    pub uid: u64,
    pub who: String,
    pub text: String,
    pub time: u64,
    /// 推歌、互动、通告等系统类记录
    pub event: bool,
    /// 附带的表情图片
    pub sticker: Option<Sticker>,
}

/// 网易云的图片表情；编号可能很长，按文字保存
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sticker {
    pub id: String,
    pub group: String,
    pub name: String,
    pub url: String,
    pub w: u64,
    pub h: u64,
    pub format: String,
}
impl Sticker {
    /// 只接受网易云图片服务器上的图
    pub fn parse(v: &Value) -> Option<Self> {
        let inner = v.as_str().and_then(|s| serde_json::from_str::<Value>(s).ok());
        let v = inner.as_ref().unwrap_or(v);
        let url = text(&v["emojiImgUrl"]).replacen("http://", "https://", 1);
        let host = url.strip_prefix("https://")?.split(['/', '?']).next()?;
        if ![".music.126.net", ".127.net"].iter().any(|d| host.ends_with(d)) {
            return None;
        }
        let some = |k: &str, or: &str| Some(text(&v[k])).filter(|s| !s.is_empty()).unwrap_or(or.into());
        let side = |k: &str| match num(&v[k]) { 0 => 160, n => n.min(4096) };
        Some(Self { id: some("emojiId", "0"), group: some("emojiGroupId", "0"), name: some("emojiName", tr("表情")), url, w: side("width"), h: side("height"), format: text(&v["format"]) })
    }
    pub fn json(&self) -> Value {
        serde_json::json!({"emojiId": self.id, "emojiGroupId": self.group, "emojiName": self.name, "emojiImgUrl": self.url, "width": self.w, "height": self.h, "format": self.format})
    }
}

/// 光标前正在输入的“@名字”：开始位置与已输入的部分。邮箱地址和写完的不算
pub fn asking(text: &str, cursor: usize) -> Option<(usize, &str)> {
    let head = text.get(..cursor)?;
    let at = head.rfind('@')?;
    let word = &head[at + 1..];
    let glued = head[..at].chars().next_back().is_some_and(|c| c.is_ascii_alphanumeric() || "._%+-".contains(c));
    (!glued && !word.contains(char::is_whitespace)).then_some((at, word))
}
/// 这句话有没有 @ 到这个名字
pub fn mentions(text: &str, name: &str) -> bool {
    !name.is_empty() && text.match_indices(&format!("@{name}")).any(|(i, m)| text[i + m.len()..].chars().next().is_none_or(char::is_whitespace))
}

/// 官方发表情时，正文只写一句“（升级App到最新版本即可查看该消息）”，真正的图在 `emoji` 里
fn filler(t: &str) -> bool {
    t.trim_matches(['（', '）', '(', ')', ' ']).starts_with("升级App到最新版本")
}
/// 房间聊天记录，旧的在前
pub fn talks(v: &Value, me: u64) -> Vec<Talk> {
    let mut out: Vec<_> = v
        .as_array()
        .map(|l| {
            l.iter()
                .filter(|r| r["onlyCanSeeUserIds"].as_array().is_none_or(|a| a.is_empty() || a.iter().any(|u| num(u) == me)))
                .filter_map(|r| {
                    let b = &r["imChatRoomMsgBody"];
                    let sticker = Sticker::parse(&r["emoji"]).or_else(|| Sticker::parse(&b["emoji"]));
                    // 切歌成功时，短句里该写歌名的地方被服务端写成了用户名，完整的那句才对
                    let (full, song) = (text(&b["text"]), text(&r["resourceInfo"]["title"]));
                    // 点赞的完整句每次说法不同，比千篇一律的短句有意思，照原样显示
                    let praise = num(&r["msgType"]) == 1 && num(&r["interactType"]) == 3 && !full.is_empty();
                    let short = Some(text(&b["mainStateText"])).filter(|s| !praise && (song.is_empty() || s.contains(&song) || !full.contains(&song)));
                    let t = [text(&b["msg"]), short.unwrap_or_default(), full].into_iter().find(|s| !s.is_empty());
                    let t = match t {
                        Some(t) if !filler(&t) => t,
                        t => sticker.as_ref().map(|s| format!("[{}]", s.name)).or(t.map(|_| tr("[暂不支持显示的消息]").into()))?,
                    };
                    Some(Talk { uid: num(&r["sendUid"]), who: text(&r["nickname"]), text: t, time: num(&r["sendTime"]), event: num(&r["msgType"]) != 0, sticker })
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|t| t.time);
    out
}

/// 歌曲操作是否成功（文档“规则 A”与切歌、推歌的确认条件）
pub fn accepted(data: &Value) -> bool {
    data["result"].as_bool() != Some(false) && (data["failedCode"].as_i64() == Some(0) || data["result"].as_bool() == Some(true))
}

pub fn heartbeat_every(v: &Value) -> Duration {
    Duration::from_secs(num(&v["heartBeatDuration"]).clamp(3, 30))
}

/// 决定下次何时查看房间：平时用服务端给的间隔；快放完时约在放完后；换歌没读到时短暂多查几次。
#[derive(Default)]
pub struct Pace {
    hurry: u8,
    ended: u64,
}
impl Pace {
    /// 切歌成功后的首次查看
    pub const AFTER_SKIP: Duration = Duration::from_millis(500);
    const AGAIN: Duration = Duration::from_millis(800);

    pub fn skipped(&mut self) {
        self.hurry = 4
    }
    pub fn next(&mut self, every: Duration, tl: Option<&Timeline>, changed: bool, now: Instant) -> Duration {
        if changed {
            self.hurry = 0
        }
        let left = tl.filter(|t| t.total_ms > 0).map(|t| t.total_ms - t.position(now));
        if let (Some(0), Some(t)) = (left, tl) {
            // 每首歌只加急一轮，房间真停住时不会一直多查
            if self.ended != t.biz_id {
                self.ended = t.biz_id;
                self.hurry = 5
            }
        }
        if self.hurry > 0 {
            self.hurry -= 1;
            return every.min(Self::AGAIN);
        }
        match left {
            Some(ms) if ms > 0 => every.min(Duration::from_millis(ms + 600)),
            _ => every,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn t(version: u64, biz: u64, played: u64, at: Instant) -> Timeline {
        Timeline::parse(&json!({"playSong": {"songId": 1, "songBizId": biz}, "version": version, "playedTime": played, "songDuration": 10_000}), at).unwrap()
    }

    #[test]
    fn a_skipped_song_keeps_its_title() {
        let said = |full: &str, short: &str, song: &str| {
            let l = talks(&json!([{"sendUid": 1, "msgType": 1, "nickname": "北岸", "imChatRoomMsgBody": {"text": full, "mainStateText": short}, "resourceInfo": {"title": song}}]), 2);
            l[0].text.clone()
        };
        assert_eq!(said("已有足够人想切歌，《海盐与旧信》被切掉了", "已有足够人想切歌，《北岸》被切掉了", "海盐与旧信"), "已有足够人想切歌，《海盐与旧信》被切掉了");
        assert_eq!(said("北岸推荐了歌曲：《海盐与旧信 - 岛屿来信》", "北岸推荐了歌曲：《海盐与旧信》", "海盐与旧信"), "北岸推荐了歌曲：《海盐与旧信》");
        assert_eq!(said("北岸离开了", "北岸走了", ""), "北岸走了");
    }
    #[test]
    fn praise_keeps_its_own_words() {
        let said = |full: &str| {
            let v = json!([{"sendUid": 1, "msgType": 1, "interactType": 3, "nickname": "北岸", "imChatRoomMsgBody": {"text": full, "mainStateText": "北岸点赞了歌曲《海盐与旧信》"}, "resourceInfo": {"title": "海盐与旧信"}}]);
            talks(&v, 2)[0].text.clone()
        };
        assert_eq!(said("北岸 被《海盐与旧信》击中心巴"), "北岸 被《海盐与旧信》击中心巴");
        assert_eq!(said(""), "北岸点赞了歌曲《海盐与旧信》");
    }
    #[test]
    fn stickers_do_not_ask_to_upgrade() {
        let say = |emoji: Value, words: &str| json!({"sendUid": 1, "msgType": 0, "emoji": emoji, "imChatRoomMsgBody": {"text": words}});
        let pic = json!({"emojiId": 9, "emojiName": "", "emojiImgUrl": "http://p1.music.126.net/a.png"});
        let filler = "（升级App到最新版本即可查看该消息）";
        let l = talks(&json!([say(pic.clone(), filler), say(Value::Null, filler), say(pic, "看这个"), say(Value::Null, "升级App到底有什么用")]), 2);
        let words: Vec<_> = l.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(words, ["[表情]", "[暂不支持显示的消息]", "看这个", "升级App到底有什么用"]);
        assert!(l[0].sticker.is_some() && l[1].sticker.is_none());
    }

    #[test]
    fn stale_timeline_is_ignored() {
        let now = Instant::now();
        let mut r = Room::parse(&json!({"roomId": "r", "roomPlaySongInfo": {}}), now).unwrap();
        assert!(r.apply(t(5, 50, 1000, now)));
        assert!(!r.apply(t(4, 40, 0, now + Duration::from_secs(9))));
        assert_eq!(r.now.as_ref().unwrap().biz_id, 50);
        assert!(!r.apply(t(5, 50, 3000, now + Duration::from_secs(2))));
        assert!(r.apply(t(6, 60, 0, now)));
    }

    #[test]
    fn position_stops_at_end() {
        let now = Instant::now();
        let x = t(1, 1, 9_000, now);
        assert_eq!(x.position(now + Duration::from_millis(400)), 9_400);
        assert_eq!(x.position(now + Duration::from_secs(60)), 10_000);
    }

    #[test]
    fn upcoming_drops_only_current_pick() {
        let now = Instant::now();
        let mut r = Room::parse(&json!({"roomId": "r"}), now).unwrap();
        r.queue = picks(&json!([{"songInfo": {"resourceId": 1, "bizId": 7101}}, {"songInfo": {"resourceId": "1", "bizId": "7102"}}]));
        r.apply(t(1, 7101, 0, now));
        assert_eq!(r.upcoming().map(|p| p.biz_id).collect::<Vec<_>>(), [7102]);
    }

    #[test]
    fn mentioning() {
        assert_eq!(asking("听 @小", "听 @小".len()), Some((4, "小")));
        assert_eq!(asking("@", 1), Some((0, "")));
        assert_eq!(asking("@小满 好", "@小满 好".len()), None);
        assert_eq!(asking("a@b", 3), None);
        assert_eq!(asking("@小满", 0), None);
        assert!(mentions("@小满 来", "小满") && mentions("好 @小满", "小满"));
        assert!(!mentions("@小满满 来", "小满") && !mentions("小满", "小满") && !mentions("@", ""));
    }

    #[test]
    fn stickers() {
        let v = json!({"emojiId": "9223372036854775801", "emojiGroupId": "-1", "emojiName": "灯", "emojiImgUrl": "http://p1.music.126.net/a.png", "width": 0});
        let s = Sticker::parse(&v).unwrap();
        assert_eq!((s.id.as_str(), s.url.as_str(), s.w), ("9223372036854775801", "https://p1.music.126.net/a.png", 160));
        assert_eq!(Sticker::parse(&s.json()), Some(s));
        assert_eq!(Sticker::parse(&json!({"emojiImgUrl": "https://music.126.net.evil.com/a"})), None);
        assert_eq!(Sticker::parse(&Value::Null), None);
    }

    #[test]
    fn handoff_keeps_order_and_repeats() {
        let p = |biz: u64, song: u64| Pick { biz_id: biz, song_id: song, ..Default::default() };
        // 听过的里混进了当前和待播；同一首歌推两次要保留
        let played = [p(3, 30), p(2, 10), p(1, 10), p(4, 40)];
        let waiting = [p(3, 30), p(4, 40), p(5, 10)];
        assert_eq!(handoff(&played, &waiting, (30, 3)), (vec![10, 10, 30, 40, 10], 2));
        assert_eq!(handoff(&[], &[], (30, 3)), (vec![30], 0));
    }

    #[test]
    fn finds_invites() {
        let url = "https://st.music.163.com/listen-together/multishare/index.html?roomId=ab_12&inviterUid=77&isFLT=false";
        let want = Invite { room: "ab_12".into(), from: "77".into() };
        assert_eq!(want.url(), url);
        assert_eq!(Invite::find(&format!("来听歌：{url} 快来")).as_ref(), Ok(&want));
        assert_eq!(Invite::find(&url.replace('&', "&amp;")).as_ref(), Ok(&want));
        assert!(Invite::find(&url.replace("st.music.163.com", "st.music.163.com.evil.cn")).is_err());
        assert!(Invite::find(&format!("{url}&roomId=other")).is_err());
        assert!(Invite::find(&url.replace("isFLT=false", "isFLT=true")).is_err());
        assert!(Invite::find(&url.replace("=77", "=0")).is_err());
        assert!(Invite::find("https://st.music.163.com/listen-together/share?x=1").unwrap_err().contains("双人"));
        assert!(Invite::find("你好").is_err());
        let left = |s: &str| Invite::cut(s).unwrap().1;
        assert_eq!(left(&url), "");
        assert_eq!(left(&format!("来听歌：{url} 快来")), "来听歌 快来");
        assert_eq!(left(&format!("第一行\n第二行\n{}", url.replace('&', "&amp;"))), "第一行\n第二行");
        assert_eq!(left(&format!("进来（{url}）")), "进来");
    }

    #[test]
    fn pushes_update_room() {
        let now = Instant::now();
        let song = |biz: u64, ver: u64| json!({"roomId": "r", "playedTime": 78, "songDuration": 9000, "version": ver, "playSong": {"songId": biz + 1, "songBizId": biz}});
        let snap = json!({"roomId": "r", "multiLtRoomUserAgg": {"onlineNums": 1}, "roomPlaySongInfo": {"playedTime": 5, "songDuration": 9000, "version": 4, "playingSongZanCnt": 3, "playSong": {"songId": 11, "songBizId": 10}}});
        let mut r = Room::parse(&snap, now).unwrap();
        // 定时重发：没有变化，点赞数保留
        assert_eq!(r.push(30000, &song(10, 4), now), Pushed::default());
        assert_eq!(r.now.as_ref().unwrap().lit, 3);
        // 有人推歌：版本变了，歌没换
        assert_eq!(r.push(30000, &song(10, 5), now), Pushed { queue: true, ..Default::default() });
        // 切歌
        assert_eq!(r.push(30000, &song(20, 6), now), Pushed { queue: true, song: true, ..Default::default() });
        assert_eq!(r.now.as_ref().unwrap().position(now), 78);
        // 迟到的旧推送与别的房间
        assert_eq!(r.push(30000, &song(10, 5), now), Pushed::default());
        assert_eq!(r.now.as_ref().unwrap().biz_id, 20);
        assert_eq!(r.push(30005, &json!({"roomId": "x", "onlineNums": 9}), now), Pushed::default());
        assert_eq!(r.push(30005, &json!({"roomId": "r", "onlineNums": 2}), now), Pushed { people: true, ..Default::default() });
        assert_eq!(r.online, 2);
    }

    #[test]
    fn pace_hurries_only_around_changes() {
        let (now, every, soon) = (Instant::now(), Duration::from_secs(10), Duration::from_millis(800));
        let mut p = Pace::default();
        // 没有时间线、还早：按服务端间隔
        assert_eq!(p.next(every, None, false, now), every);
        // 还剩 4 秒：放完后 0.6 秒查
        assert_eq!(p.next(every, Some(&t(1, 1, 6_000, now)), false, now), Duration::from_millis(4_600));
        // 放完没换：加急 5 次后恢复
        let end = t(1, 1, 10_000, now);
        let w: Vec<_> = (0..7).map(|_| p.next(every, Some(&end), false, now)).collect();
        assert_eq!(w, [soon, soon, soon, soon, soon, every, every]);
        // 切歌后加急，读到新歌就停
        p.skipped();
        assert_eq!(p.next(every, Some(&t(2, 2, 0, now)), false, now), soon);
        assert_eq!(p.next(every, Some(&t(3, 3, 0, now)), true, now), every);
        // 服务端间隔更短时用它的
        p.skipped();
        assert_eq!(p.next(Duration::from_millis(500), None, false, now), Duration::from_millis(500));
    }

    #[test]
    fn write_results() {
        assert!(accepted(&json!({"failedCode": 0})));
        assert!(accepted(&json!({"result": true, "failedCode": 0})));
        assert!(!accepted(&json!({"result": false, "failedCode": 0})));
        assert!(!accepted(&json!({"failedCode": 3})));
        assert!(!accepted(&json!({})));
    }
}
