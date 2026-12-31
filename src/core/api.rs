//! 网易云接口。加密与传输用 ncm-api-rs；多人一起听接口是它没有的，这里按本项目文档补上。
//! checkToken：建房和房内操作实测不需要；加入房间需要，按需携带。
use crate::core::tongue::{known, tr};
use crate::tf;
use super::{
    account::Account,
    flow::Track,
    loud::Loud,
    matching::{Permit, Window as MatchWindow},
    memo::Heard,
    model::*,
    room::{self, Member, Pick, Room, Sticker, Talk, Timeline},
};
use ncm_api_rs::{util::cookie, ApiClient, CryptoType, RequestOption};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

pub(super) const MULTI: &str = "/api/listen/together/multi/";

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// 登录失效
    Login,
    /// 服务端明确拒绝
    Denied(String),
    /// 网易云提示风险。参数为暂停的剩余分钟；用户已同意继续时不暂停，为 0
    Risk(u64),
    /// 没有得到明确结果：写操作不能直接重发
    Unknown(String),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Login => write!(f, "{}", tr("登录已失效，请重新扫码")),
            Error::Denied(m) => write!(f, "{}", known(m)),
            Error::Risk(0) => write!(f, "{}", tr("网易云仍提示网络环境有风险，这次没有成功")),
            Error::Risk(n) => write!(f, "{}", tf!("网易云提示网络环境有风险，已暂停请求，约 {} 分钟后再试", n)),
            Error::Unknown(m) => write!(f, "{}", tf!("网络没有回应：{}", m)),
        }
    }
}
pub type Res<T> = Result<T, Error>;

pub fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
        tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build().expect("无法启动网络线程")
    })
}

// —— 限速与风控暂停：全程序共用，重启后仍有效 ——

const GAP: Duration = Duration::from_millis(350);
pub(crate) const REQUEST_TIMEOUT_MS: u64 = 12_000;
const PAUSE_SECS: u64 = 30 * 60;

fn unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
fn paused_until() -> &'static AtomicU64 {
    static UNTIL: OnceLock<AtomicU64> = OnceLock::new();
    UNTIL.get_or_init(|| AtomicU64::new(std::fs::read_to_string(super::account::data_dir().join("paused")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)))
}
fn risky(code: i64, msg: &str) -> bool {
    matches!(code, -460 | -462 | -447) || msg.contains("风险") || msg.contains("安全验证")
}
/// 用户同意在风险提示下继续。选了“不再提示”时由界面启动时恢复；自检程序不恢复，仍会停下
static AGREED: AtomicBool = AtomicBool::new(false);
/// 有请求因风险提示被拦下，等界面询问
static BLOCKED: AtomicBool = AtomicBool::new(false);

/// 是否有新的风险提示需要询问（读后清除）
pub fn take_risk() -> bool {
    BLOCKED.swap(false, Relaxed)
}
fn risk_file() -> PathBuf {
    super::account::data_dir().join("risk-ok")
}
/// 启动时恢复“不再提示”，返回是否记住过
pub fn restore_agreed() -> bool {
    let on = risk_file().exists();
    if on {
        agree_risk(false)
    }
    on
}
/// 恢复提示：撤销同意，下次遇到风险再问
pub fn forget_agreed() -> std::io::Result<()> {
    std::fs::remove_file(risk_file())?;
    AGREED.store(false, Relaxed);
    Ok(())
}
/// 用户知情并同意：解除暂停，不再因风险提示暂停；`always` 时以后打开也不问
pub fn agree_risk(always: bool) {
    if always {
        let _ = std::fs::write(risk_file(), "");
    }
    AGREED.store(true, Relaxed);
    BLOCKED.store(false, Relaxed);
    paused_until().store(0, Relaxed);
    let _ = std::fs::remove_file(super::account::data_dir().join("paused"));
}
fn pause_all() -> Error {
    if AGREED.load(Relaxed) {
        return Error::Risk(0);
    }
    BLOCKED.store(true, Relaxed);
    let t = unix() + PAUSE_SECS;
    paused_until().store(t, Relaxed);
    let _ = std::fs::write(super::account::data_dir().join("paused"), t.to_string());
    Error::Risk(PAUSE_SECS / 60)
}
/// 排队取得发送机会：两次请求至少间隔 GAP
async fn turn() -> Res<()> {
    static NEXT: tokio::sync::Mutex<Option<Instant>> = tokio::sync::Mutex::const_new(None);
    let mut next = NEXT.lock().await;
    if let Some(t) = *next {
        tokio::time::sleep_until(t.into()).await;
    }
    // 等队列时，先发出的请求也可能刚好触发了暂停。
    let left = paused_until().load(Relaxed).saturating_sub(unix());
    if left > 0 {
        BLOCKED.store(true, Relaxed);
        return Err(Error::Risk(left.div_ceil(60)));
    }
    *next = Some(Instant::now() + GAP);
    Ok(())
}

/// 演示数据：只在检查用的构建里存在，不联网
#[cfg(any(test, feature = "shot"))]
fn demo(uri: &str) -> Value {
    static D: OnceLock<Value> = OnceLock::new();
    let d = D.get_or_init(|| serde_json::from_str(include_str!("../../fixtures/demo.json")).expect("演示数据损坏"));
    d.get(uri).cloned().or_else(|| d.as_object()?.iter().find(|(k, _)| k.ends_with('/') && uri.starts_with(k.as_str())).map(|(_, v)| v.clone())).unwrap_or(json!({"code": 404}))
}
/// 演示房间里凑到多少人
#[cfg(feature = "shot")]
pub static GUESTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// 房间列表换成好几页的，看往前翻
#[cfg(any(test, feature = "shot"))]
pub static LONG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(any(test, feature = "shot"))]
fn long(uri: &str, ask: &Value) -> Value {
    let mut v = demo(uri);
    let page: Value = serde_json::from_str(ask["page"].as_str().unwrap_or("{}")).unwrap_or_default();
    let (n, from) = (num(&page["size"]) as usize, text(&page["cursor"]).parse().unwrap_or(0usize));
    let d = &mut v["data"];
    let key = if d["records"].is_array() { "records" } else { "songLists" };
    let one = d[key].as_array().cloned().unwrap_or_default();
    let make = |i: usize| {
        let mut x = one[i % one.len()].clone();
        if key == "records" {
            x["sendTime"] = json!(1_700_000_900_000u64 - i as u64 * 60_000);
            if x["msgType"] == 0 { x["imChatRoomMsgBody"]["msg"] = json!(format!("倒数第 {} 条{}", i + 1, "，说得长一点会换行".repeat(i % 4))) }
        } else {
            x["songInfo"]["bizId"] = json!(7101 + i);
            // 每 20 首里后 4 首和前面重复
            x["songInfo"]["resourceId"] = json!(num(&x["songInfo"]["resourceId"]) + (i % 20 % 16 / one.len() + i / 20 * 10) as u64 * 1000);
            x["songInfo"]["title"] = json!(format!("{} {}", i + 1, text(&x["songInfo"]["title"])))
        }
        x
    };
    d[key] = (from..(from + n).min(130)).map(make).collect();
    d["page"] = json!({"more": from + n < 130, "cursor": (from + n).to_string()});
    v
}
/// 私信的时间挪到现在附近；`LONG` 时有好几页
#[cfg(any(test, feature = "shot"))]
fn demo_dms(uri: &str, ask: &Value) -> Value {
    let own = format!("{uri}#{}", num(&ask["userId"]));
    let mut v = demo(&own);
    if v["msgs"].is_null() { v = demo(uri) }
    let long = LONG.load(std::sync::atomic::Ordering::Relaxed);
    let list = uri.ends_with("users");
    let key = if list { "lastMsgTime" } else { "time" };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    let mut l = v["msgs"].as_array().cloned().unwrap_or_default();
    for m in &mut l { m[key] = json!(now - (1_700_000_300_000 - num(&m[key]))) }
    if long && list {
        let n = l.len();
        l = (0..70).map(|i| {
            let mut m = l[i % n].clone();
            m["fromUser"]["userId"] = json!(num(&m["fromUser"]["userId"]) + (i / n * 100) as u64);
            m["fromUser"]["nickname"] = json!(format!("{} {}", i + 1, text(&m["fromUser"]["nickname"])));
            m[key] = json!(now - i as u64 * 7_200_000);
            m
        }).skip(num(&ask["offset"]) as usize).take(30).collect();
        v["more"] = json!(num(&ask["offset"]) + 30 < 70)
    } else if long {
        let before = num(&ask["time"]);
        let all = (0..130u64).map(|i| {
            let mut m = l[i as usize % 3].clone();
            (m["id"], m["time"]) = (json!(1000 - i), json!(now / 60_000 * 60_000 - i * 240_000));
            m["msg"] = json!(json!({"msg": format!("倒数第 {} 条{}", i + 1, "，说得长一点会换行".repeat(i as usize % 5))}).to_string());
            m
        }).filter(|m| before == 0 || num(&m["time"]) < before).collect::<Vec<_>>();
        v["more"] = json!(all.len() > 40);
        l = all.into_iter().take(40).collect()
    }
    v["msgs"] = json!(l);
    v
}
#[cfg(not(any(test, feature = "shot")))]
fn demo(_: &str) -> Value {
    json!({"code": 404})
}

#[derive(Clone)]
pub struct Api {
    pub offline: bool,
    /// 自检时打印歌曲操作的结果码
    pub verbose: bool,
    client: Arc<ApiClient>,
    /// 上报听歌专用的登录信息，和 ncm-api-rs 的 scrobble 一样用 Mac 标识
    log_cookie: Option<String>,
    /// 读私信记录专用：网易云按客户端版本决定给不给语音，默认的电脑版标识会整条漏掉
    chat_cookie: Option<String>,
    pub me: u64,
    #[cfg(any(test, feature = "shot"))]
    demo_room: Arc<std::sync::Mutex<Value>>,
}

/// 取音源失败后能否再试旧接口
fn falls_back(e: &Error) -> bool {
    !matches!(e, Error::Login | Error::Risk(1..))
}

/// 搜索每页几个：单曲、歌手、专辑、歌单、用户、歌词
pub const PER_PAGE: [usize; 6] = [40, 24, 24, 24, 30, 20];
/// 分类里的歌单每页几个
pub const LISTS: usize = 30;
/// 歌手的歌曲、专辑每页几个
pub const SONGS: usize = 100;
pub const ALBUMS: usize = 30;
/// 关注和粉丝每页几个
const CROWD: u64 = 30;

/// 专辑卡片下的小字：歌手
fn album_card(a: &Value) -> String {
    let names = |v: &Value| v.as_array().map(|l| l.iter().map(|x| text(&x["name"])).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" / ")).unwrap_or_default();
    Some(names(&a["artists"])).filter(|s| !s.is_empty()).unwrap_or_else(|| text(&a["artist"]["name"]))
}
/// 专辑的歌手，可能不止一位
fn album_by(a: &Value) -> Vec<(String, u64)> {
    let all = artists(&a["artists"]);
    if all.is_empty() { artists(&json!([a["artist"]])) } else { all }
}
/// 专辑页的小字：发行年份和首数。发行时间按北京时间算
fn album_note(a: &Value, n: usize) -> String {
    match year(num(&a["publishTime"]) + 8 * 3_600_000) {
        0..=1970 => tf!("{} 首", n),
        y => tf!("{} 年，{} 首", y, n),
    }
}
/// 歌手页里专辑下的小字：年份和类型
fn work_note(a: &Value) -> String {
    let kind = match (text(&a["type"]).as_str(), text(&a["subType"]).as_str()) {
        (_, "现场版") => tr("现场"),
        ("Single", _) => tr("单曲"),
        ("EP", _) | ("EP/Single", _) => "EP",
        ("精选集", _) => tr("精选"),
        _ => tr("专辑"),
    };
    match year(num(&a["publishTime"]) + 8 * 3_600_000) {
        0..=1970 => kind.into(),
        y => tf!("{} 年，{}", y, kind),
    }
}
fn year(ms: u64) -> u64 {
    let (mut days, mut y) = (ms / 86_400_000, 1970);
    loop {
        let len = if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) { 366 } else { 365 };
        if days < len {
            return y;
        }
        (days, y) = (days - len, y + 1);
    }
}

/// 房间列表一次取几条
pub const BATCH: usize = 40;
fn page(size: usize, cursor: &str) -> String {
    json!({"size": size, "cursor": cursor}).to_string()
}
/// 下一页的位置；没有更多，或者位置没变时为空
fn onward(p: &Value, now: &str) -> Option<String> {
    let next = text(&p["cursor"]);
    (p["more"].as_bool() == Some(true) && !next.is_empty() && next != now).then_some(next)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Push = 1,
    Up = 2,
    Light = 3,
    Skip = 4,
    Remove = 7,
}

/// `want` 里还没有的，每首一次，顺序不变
fn missing(have: &[u64], want: &[u64]) -> Vec<u64> {
    let mut seen: std::collections::HashSet<_> = have.iter().copied().collect();
    want.iter().copied().filter(|i| seen.insert(*i)).collect()
}
impl Api {
    /// 不联网的演示账号
    pub fn demo() -> Self {
        Self {
            offline: true,
            verbose: false,
            me: 1101,
            #[cfg(any(test, feature = "shot"))]
            demo_room: Arc::new(std::sync::Mutex::new(demo(&format!("{MULTI}match/status/get"))["data"]["multiLtRoomSnapshot"].take())),
            ..Self::new(None)
        }
    }
    pub fn new(acc: Option<&Account>) -> Self {
        runtime();
        Self {
            offline: false,
            verbose: false,
            client: Arc::new(ApiClient::new(acc.map(Account::cookie_header))),
            log_cookie: acc.map(|a| {
                let mut c = cookie::cookie_to_json(&a.cookie_header());
                c.insert("os".into(), "osx".into());
                cookie::cookie_obj_to_string(&c)
            }),
            chat_cookie: acc.map(|a| {
                let mut c = cookie::cookie_to_json(&a.cookie_header());
                c.insert("os".into(), "android".into());
                c.insert("appver".into(), "9.1.80.240820200000".into());
                cookie::cookie_obj_to_string(&c)
            }),
            me: acc.map_or(0, Account::uid_num),
            #[cfg(any(test, feature = "shot"))]
            demo_room: Default::default(),
        }
    }

    /// 检查版与真实客户端都要先查房间。演示账号的加入、退出也要反映在下次查询中。
    #[cfg(any(test, feature = "shot"))]
    pub fn clear_demo_room(&self) {
        *self.demo_room.lock().unwrap() = Value::Null;
    }

    fn offline_call(&self, uri: &str, _data: &Value) -> Value {
        #[cfg(any(test, feature = "shot"))]
        if let Some(path) = uri.strip_prefix(MULTI) {
            let mut room = self.demo_room.lock().unwrap();
            match path {
                "match/status/get" => return json!({"code":200, "data": {
                    "status": if room.is_null() { "IDLE" } else { "RECONNECT_SUCCESS" }, "multiLtRoomSnapshot": *room
                }}),
                "room/create" | "match/ack" => {
                    let mut made = demo(&format!("{MULTI}room/create"));
                    let snap = &mut made["data"]["multiLtRoomSnapshot"];
                    if path == "match/ack" {
                        snap["roomId"] = _data["roomId"].clone();
                        snap["multiRoomInfoDTO"]["creatorId"] = json!(1102);
                        snap["multiRoomInfoDTO"]["roomBizType"] = json!(if _data["inviterUid"] == "0" { 2 } else { 1 });
                    } else {
                        snap["multiRoomInfoDTO"]["roomBizType"] = _data["type"].clone();
                    }
                    *room = snap.clone();
                    return made;
                }
                "match/exit" => *room = Value::Null,
                "match/wait/song/list" | "match/played/song/list" | "match/msg/history" if LONG.load(Relaxed) => return long(uri, _data),
                _ => {}
            }
        }
        #[cfg(any(test, feature = "shot"))]
        if matches!(uri, "/api/msg/private/users" | "/api/msg/private/history") {
            return demo_dms(uri, _data);
        }
        #[cfg(any(test, feature = "shot"))]
        if uri == "/api/communication/msg/setting/get" {
            // 小满查不到；其余双数在线
            let uid = num(&_data["userId"]);
            return json!({"code": 200, "data": if uid % 100 == 5 { json!({}) } else { json!({"online": uid % 2 == 0}) }});
        }
        if uri == "/api/v2/resource/comments" && _data["sortType"] == 3 {
            return demo("/api/v2/resource/comments#3");
        }
        demo(uri)
    }

    pub(super) async fn call(&self, uri: &str, data: Value) -> Res<Value> {
        self.call_by(CryptoType::Eapi, uri, data).await
    }
    pub(super) async fn call_by(&self, crypto: CryptoType, uri: &str, data: Value) -> Res<Value> {
        self.request(crypto, uri, data, None).await
    }
    async fn request(&self, crypto: CryptoType, uri: &str, data: Value, permit: Option<Permit>) -> Res<Value> {
        self.request_with(RequestOption { crypto, ..Default::default() }, uri, data, permit).await
    }
    async fn request_with(&self, opt: RequestOption, uri: &str, data: Value, permit: Option<Permit>) -> Res<Value> {
        let dispatch = move || {
            if permit.is_none_or(|p| p.send()) { Ok(()) } else { Err(Error::Denied(tr("操作已取消").into())) }
        };
        if self.offline {
            dispatch()?;
            return Self::judge(self.offline_call(uri, &data));
        }
        let opt = RequestOption { timeout: Some(REQUEST_TIMEOUT_MS), ..opt };
        let (client, uri) = (self.client.clone(), uri.to_owned());
        let r = runtime()
            .spawn(async move {
                turn().await?;
                dispatch()?;
                Ok(client.request(&uri, data, opt).await)
            })
            .await
            .map_err(|e| Error::Unknown(e.to_string()))??;
        use ncm_api_rs::NcmError as N;
        let body = match r {
            Ok(r) => r.body,
            Err(N::Response { response, .. }) => response.body,
            Err(N::AuthRequired(_)) => return Err(Error::Login),
            Err(N::RateLimited(_)) => return Err(pause_all()),
            Err(N::Api { code, msg }) => return Err(if risky(code, &msg) { pause_all() } else { Error::Denied(msg) }),
            // 去掉地址等细节，只留类别
            Err(N::Http(e)) => return Err(Error::Unknown(if e.is_timeout() { tr("超时").into() } else { tr("连接失败").into() })),
            Err(_) => return Err(Error::Unknown(tr("返回内容无法识别").into())),
        };
        #[cfg(feature = "shot")]
        let body = {
            let mut body = body;
            super::mask::json(&mut body);
            body
        };
        Self::judge(body)
    }

    fn judge(body: Value) -> Res<Value> {
        match body["code"].as_i64() {
            Some(200) => Ok(body),
            Some(301 | 302) => Err(Error::Login),
            Some(c) => {
                let m = ["message", "msg"].iter().map(|k| text(&body[*k])).find(|s| !s.is_empty()).unwrap_or_default();
                if risky(c, &m) {
                    return Err(pause_all());
                }
                Err(Error::Denied(if m.is_empty() { tf!("网易云拒绝了请求（{}）", c) } else { m }))
            }
            None => Err(Error::Unknown(tr("返回内容无法识别").into())),
        }
    }

    // —— 账号 ——
    pub async fn account(&self) -> Res<(u64, String, String)> {
        let p = &self.call("/api/w/nuser/account/get", json!({})).await?["profile"];
        let uid = num(&p["userId"]);
        if uid == 0 { Err(Error::Login) } else { Ok((uid, text(&p["nickname"]), text(&p["avatarUrl"]))) }
    }

    // —— 曲库 ——
    pub async fn daily(&self) -> Res<Vec<Song>> {
        let d = &self.call("/api/v3/discovery/recommend/songs", json!({})).await?["data"];
        Ok(Song::many(&d["dailySongs"], &Value::Null))
    }
    pub async fn recommended(&self) -> Res<Vec<Card>> {
        let v = self.call("/api/personalized/playlist", json!({"limit": 12, "total": true, "n": 1000})).await?;
        Ok(Card::many(&v["result"], |c| tf!("{} 首", num(&c["trackCount"]))))
    }
    pub async fn toplists(&self) -> Res<Vec<Card>> {
        let v = self.call("/api/toplist", json!({})).await?;
        Ok(Card::many(&v["list"], |c| text(&c["updateFrequency"])))
    }
    pub async fn my_playlists(&self) -> Res<(Vec<Card>, Vec<Card>)> {
        let v = self.call("/api/user/playlist", json!({"uid": self.me, "limit": 200, "offset": 0, "includeVideo": true})).await?;
        let note = |c: &Value| tf!("{} 首", num(&c["trackCount"]));
        let (own, saved): (Vec<_>, Vec<_>) = v["playlist"].as_array().cloned().unwrap_or_default().into_iter().partition(|p| num(&p["userId"]) == self.me);
        Ok((Card::many(&Value::Array(own), note), Card::many(&Value::Array(saved), note)))
    }
    pub async fn songs(&self, ids: &[u64]) -> Res<Vec<Song>> {
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let c = Value::Array(ids.iter().map(|id| json!({"id": id})).collect()).to_string();
        let v = self.call("/api/v3/song/detail", json!({"c": c})).await?;
        let mut songs = Song::many(&v["songs"], &v["privileges"]);
        songs.retain(|s| ids.contains(&s.id));
        songs.sort_by_key(|s| ids.iter().position(|i| *i == s.id));
        Ok(songs)
    }
    pub async fn playlist(&self, id: u64) -> Res<Playlist> {
        let v = self.call("/api/v6/playlist/detail", json!({"id": id, "n": 100000, "s": 8})).await?;
        let p = &v["playlist"];
        let ids: Vec<u64> = p["trackIds"].as_array().map(|t| t.iter().map(|x| num(&x["id"])).collect()).unwrap_or_default();
        // 首屏只取前 300 首，避免超大歌单一次请求过多
        let songs = self.songs(&ids[..ids.len().min(300)]).await?;
        let card = Card { id, name: text(&p["name"]), note: tf!("{} 首", ids.len()), cover: text(&p["coverImgUrl"]) };
        Ok(Playlist { card, owner: text(&p["creator"]["nickname"]), owner_id: num(&p["creator"]["userId"]), about: text(&p["description"]), rest: ids.iter().skip(300).copied().collect(), total: ids.len(), songs: songs.into(), fav: p["subscribed"].as_bool().filter(|_| num(&p["creator"]["userId"]) != self.me), ..Default::default() })
    }
    pub async fn artist(&self, id: u64) -> Res<Playlist> {
        let v = self.call(&format!("/api/v1/artist/{id}"), json!({})).await?;
        let a = &v["artist"];
        let songs = Song::many(&v["hotSongs"], &Value::Null);
        let card = Card { id, name: text(&a["name"]), note: tf!("{} 首歌，{} 张专辑", num(&a["musicSize"]), num(&a["albumSize"])), cover: text(&a["picUrl"]) };
        Ok(Playlist { card, owner: tr("歌手").into(), owner_id: num(&a["accountId"]), about: text(&a["briefDesc"]), total: songs.len().max(num(&a["musicSize"]) as usize), songs: songs.into(), fav: a["followed"].as_bool(), ..Default::default() })
    }
    /// 歌手的全部歌曲，一页 100 首；`new` 为最新的在前，否则热门在前。后一项为还有没有下一页
    pub async fn artist_songs(&self, id: u64, new: bool, from: usize) -> Res<(Vec<Song>, bool)> {
        let v = self.call("/api/v1/artist/songs", json!({"id": id, "private_cloud": "true", "work_type": 1, "order": if new { "time" } else { "hot" }, "offset": from, "limit": SONGS})).await?;
        let l = Song::many(&v["songs"], &Value::Null);
        let more = !l.is_empty() && v["more"].as_bool() == Some(true);
        Ok((l, more))
    }
    /// 歌手的专辑，新的在前，一页 30 张
    pub async fn artist_albums(&self, id: u64, from: usize) -> Res<Hit> {
        let v = self.call_by(CryptoType::Weapi, &format!("/api/artist/albums/{id}"), json!({"limit": ALBUMS, "offset": from, "total": true})).await?;
        let cards = Card::many(&v["hotAlbums"], work_note);
        // 接口只说还有没有，不可靠的总数不用
        let total = from + if v["more"].as_bool() == Some(true) { ALBUMS + 1 } else { cards.len() };
        Ok(Hit { total, cards, ..Default::default() })
    }
    pub async fn similar_artists(&self, id: u64) -> Res<Vec<Card>> {
        let v = self.call_by(CryptoType::Weapi, "/api/discovery/simiArtist", json!({"artistid": id})).await?;
        Ok(Card::many(&v["artists"], |_| tr("歌手").into()))
    }
    /// 歌手的粉丝数，以及我关注了多久（没关注时为空）
    pub async fn artist_fans(&self, id: u64) -> Res<(u64, String)> {
        let v = self.call_by(CryptoType::Weapi, "/api/artist/follow/count/get", json!({"id": id})).await?;
        let d = &v["data"];
        let since = if d["isFollow"].as_bool() == Some(true) && num(&d["followDayCnt"]) > 0 { text(&d["followDay"]) } else { String::new() };
        Ok((num(&d["fansCnt"]), since))
    }
    /// 歌手的长介绍，分段带小标题；没有就是空的
    pub async fn artist_story(&self, id: u64) -> Res<String> {
        let v = self.call_by(CryptoType::Weapi, "/api/artist/introduction", json!({"id": id})).await?;
        let parts = v["introduction"].as_array().cloned().unwrap_or_default();
        let parts = parts.iter().map(|x| (text(&x["ti"]), text(&x["txt"]))).filter(|x| !x.1.trim().is_empty());
        let all = parts.map(|(t, s)| if t.trim().is_empty() { s.trim().to_string() } else { format!("{}\n{}", t.trim(), s.trim()) });
        Ok(std::iter::once(text(&v["briefDesc"]).trim().to_string()).filter(|s| !s.is_empty()).chain(all).collect::<Vec<_>>().join("\n\n"))
    }
    pub async fn album(&self, id: u64) -> Res<Playlist> {
        let v = self.call(&format!("/api/v1/album/{id}"), json!({})).await?;
        let a = &v["album"];
        let songs = Song::many(&v["songs"], &Value::Null);
        let card = Card { id, name: text(&a["name"]), note: album_note(a, songs.len()), cover: text(&a["picUrl"]) };
        Ok(Playlist { card, owner: text(&a["artist"]["name"]), by: album_by(a), about: text(&a["description"]), total: songs.len(), songs: songs.into(), ..Default::default() })
    }
    /// 收藏的专辑，最多取 10 页
    pub async fn my_albums(&self) -> Res<Vec<Card>> {
        let mut out = vec![];
        for i in 0..10 {
            let v = self.call("/api/album/sublist", json!({"limit": 100, "offset": i * 100, "total": true})).await?;
            let l = Card::many(&v["data"], album_card);
            let more = ["hasMore", "more"].iter().any(|k| v[*k].as_bool() == Some(true));
            let end = l.is_empty() || !more;
            out.extend(l);
            if end {
                break;
            }
        }
        Ok(out)
    }
    /// 加到自己建的歌单，返回新加了几首；原来就有的不算。`songs` 是想在歌单里看到的从上到下的顺序。没得到明确结果时查一次歌单，不重发。
    pub async fn add_to_list(&self, list: u64, songs: &[u64]) -> Res<usize> {
        let new = missing(&self.list_ids(list).await?, songs);
        if new.is_empty() {
            return Ok(0);
        }
        // 网易云把一批里最后一首放在最上面，所以倒着交
        let ids: Vec<_> = new.iter().rev().collect();
        let data = json!({"op": "add", "pid": list, "trackIds": json!(ids).to_string(), "imme": "true"});
        let e = match self.call_by(CryptoType::Weapi, "/api/playlist/manipulate/tracks", data).await {
            Ok(v) if v["data"] == false || v["data"]["result"] == false => Error::Denied(tr("网易云没有确认加入，歌单没有变化").into()),
            Ok(_) => return Ok(new.len()),
            Err(Error::Denied(m)) if new.len() == 1 && m.contains("重复") => return Ok(0),
            Err(e @ Error::Unknown(_)) => e,
            // 一批里有的能加有的不能，也可能只进去了一部分
            Err(e @ Error::Denied(_)) if new.len() > 1 => e,
            Err(e) => return Err(e),
        };
        let left = missing(&self.list_ids(list).await?, &new).len();
        if left < new.len() { Ok(new.len() - left) } else { Err(e) }
    }
    /// 从自己建的歌单移除。返回 false 表示本来就没有。没得到明确结果时查一次歌单，不重发。
    pub async fn cut_from_list(&self, list: u64, song: u64) -> Res<bool> {
        if !self.list_has(list, song).await? {
            return Ok(false);
        }
        let data = json!({"op": "del", "pid": list, "trackIds": json!([song]).to_string(), "imme": "true"});
        match self.call_by(CryptoType::Weapi, "/api/playlist/manipulate/tracks", data).await {
            Ok(v) if v["data"] == false || v["data"]["result"] == false => Err(Error::Denied(tr("网易云没有确认移除，歌单没有变化").into())),
            Ok(_) => Ok(true),
            Err(e @ Error::Unknown(_)) => if self.list_has(list, song).await? { Err(e) } else { Ok(true) },
            Err(e) => Err(e),
        }
    }
    /// 新建歌单。`known` 是已有的歌单；没得到明确结果时看看有没有多出同名的，不重发。
    pub async fn create_list(&self, name: &str, private: bool, known: &[u64]) -> Res<Card> {
        let data = json!({"name": name, "privacy": if private { "10" } else { "0" }, "type": "NORMAL"});
        match self.call_by(CryptoType::Weapi, "/api/playlist/create", data).await {
            Ok(v) => {
                let id = [&v["id"], &v["playlist"]["id"]].into_iter().map(num).find(|i| *i != 0).ok_or(Error::Unknown(tr("没有拿到新歌单").into()))?;
                Ok(Card { id, name: Some(text(&v["playlist"]["name"])).filter(|s| !s.is_empty()).unwrap_or(name.into()), note: tr("0 首").into(), cover: text(&v["playlist"]["coverImgUrl"]) })
            }
            Err(e @ Error::Unknown(_)) => self.my_playlists().await?.0.into_iter().find(|c| c.name == name && !known.contains(&c.id)).ok_or(e),
            Err(e) => Err(e),
        }
    }
    /// 给自己建的歌单改名。没得到明确结果时看看名字变了没有，不重发
    pub async fn rename_list(&self, list: u64, name: &str) -> Res<()> {
        self.own_list(list).await?;
        match self.call("/api/playlist/update/name", json!({"id": list, "name": name})).await {
            Ok(_) => Ok(()),
            Err(e @ Error::Unknown(_)) => if text(&self.own_list(list).await?["name"]) == name { Ok(()) } else { Err(e) },
            Err(e) => Err(e),
        }
    }
    /// 改自己歌单的简介，留空就是清掉。没得到明确结果时看看变了没有，不重发
    pub async fn describe_list(&self, list: u64, about: &str) -> Res<()> {
        self.own_list(list).await?;
        match self.call("/api/playlist/desc/update", json!({"id": list, "desc": about})).await {
            Ok(_) => Ok(()),
            Err(e @ Error::Unknown(_)) => if text(&self.own_list(list).await?["description"]).trim() == about { Ok(()) } else { Err(e) },
            Err(e) => Err(e),
        }
    }
    /// 删掉自己建的歌单，删了找不回来
    pub async fn drop_list(&self, list: u64) -> Res<()> {
        self.own_list(list).await?;
        match self.call_by(CryptoType::Weapi, "/api/playlist/remove", json!({"ids": format!("[{list}]")})).await {
            Ok(_) => Ok(()),
            Err(e @ Error::Unknown(_)) => if self.my_playlists().await?.0.iter().any(|c| c.id == list) { Err(e) } else { Ok(()) },
            Err(e) => Err(e),
        }
    }
    /// 歌单是否仅自己可见，自检用
    pub async fn is_private(&self, list: u64) -> Res<bool> {
        let v = self.call("/api/v6/playlist/detail", json!({"id": list, "n": 0, "s": 0})).await?;
        v["playlist"]["privacy"].as_u64().map(|p| p == 10).ok_or(Error::Unknown(tr("没有取到可见范围").into()))
    }
    /// 网易云记下的最近播放，只含官方客户端放过的
    pub async fn recent(&self) -> Res<Vec<Heard>> {
        let v = self.call_by(CryptoType::Weapi, "/api/play-record/song/list", json!({"limit": 100})).await?;
        Ok(v["data"]["list"].as_array().map(|l| l.iter().map(|x| Heard { song: Song::parse(&x["data"], None), at: num(&x["playTime"]) }).filter(|h| h.song.id != 0).collect()).unwrap_or_default())
    }
    /// 让网易云作废这次登录
    pub async fn logout(&self) -> Res<()> {
        self.call("/api/logout", json!({})).await.map(drop)
    }
    /// 核对是自己建的普通歌单，返回它的资料
    async fn own_list(&self, list: u64) -> Res<Value> {
        let p = self.call("/api/v6/playlist/detail", json!({"id": list, "n": 0, "s": 0})).await?["playlist"].take();
        if self.me == 0 || num(&p["creator"]["userId"]) != self.me {
            return Err(Error::Denied(tr("只能改自己建的歌单").into()));
        }
        if num(&p["specialType"]) == 5 {
            return Err(Error::Denied(tr("“我喜欢的”请用红心来改").into()));
        }
        Ok(p)
    }
    async fn list_has(&self, list: u64, song: u64) -> Res<bool> {
        Ok(self.list_ids(list).await?.contains(&song))
    }
    async fn list_ids(&self, list: u64) -> Res<Vec<u64>> {
        let p = &self.own_list(list).await?;
        let ids = p["trackIds"].as_array().ok_or(Error::Unknown(tr("没有取到歌单里的歌").into()))?;
        Ok(ids.iter().map(|t| num(&t["id"])).collect())
    }
    pub async fn open(&self, kind: Kind, id: u64) -> Res<Playlist> {
        match kind {
            Kind::List => self.playlist(id).await,
            Kind::Artist => self.artist(id).await,
            Kind::Album => self.album(id).await,
        }
    }
    pub async fn search_songs(&self, kw: &str) -> Res<Vec<Song>> {
        self.search(kw, 0, 0).await.map(|h| h.songs)
    }

    // —— 用户 ——
    pub async fn profile(&self, uid: u64) -> Res<Profile> {
        let v = self.call_by(CryptoType::Weapi, &format!("/api/v1/user/detail/{uid}"), json!({})).await?;
        let p = &v["profile"];
        let who = Friend::parse(p);
        if who.uid == 0 {
            return Err(Error::Denied(tr("没有找到这个用户").into()));
        }
        Ok(Profile { who, level: num(&v["level"]), heard: num(&v["listenSongs"]), follows: num(&p["follows"]), fans: num(&p["followeds"]), open_rank: uid == self.me || v["peopleCanSeeMyPlayRecord"].as_bool() == Some(true) })
    }
    /// 别人公开的歌单，最多取 5 页
    pub async fn shelf(&self, uid: u64) -> Res<Shelf> {
        let uri = if self.offline { "/api/user/playlist/other" } else { "/api/user/playlist" };
        let mut all = vec![];
        for i in 0..5 {
            let v = self.call(uri, json!({"uid": uid, "limit": 200, "offset": i * 200, "includeVideo": true})).await?;
            let l = v["playlist"].as_array().cloned().unwrap_or_default();
            let end = l.is_empty() || v["more"].as_bool() != Some(true);
            // 翻页时可能重复
            all.extend(l.into_iter().filter(|p| !all.iter().any(|q: &Value| q["id"] == p["id"])).collect::<Vec<_>>());
            if end {
                break;
            }
        }
        Ok(Shelf::parse(&Value::Array(all), uid))
    }
    /// 听歌排行，最多 100 首，以及各听了几次。看别人的时网易云不给次数，都是 0
    pub async fn rank(&self, uid: u64, week: bool) -> Res<Vec<(Song, u64)>> {
        let (kind, key) = if week { (1, "weekData") } else { (0, "allData") };
        let v = self.call_by(CryptoType::Weapi, "/api/v1/play/record", json!({"uid": uid, "type": kind})).await?;
        Ok(v[key].as_array().map(|l| l.iter().map(|x| (Song::parse(&x["song"], None), num(&x["playCount"]))).filter(|x| x.0.id != 0).collect()).unwrap_or_default())
    }
    /// 收藏的歌手，最多取 10 页
    pub async fn my_artists(&self) -> Res<Vec<Card>> {
        let mut out = vec![];
        for i in 0..10 {
            let v = self.call_by(CryptoType::Weapi, "/api/artist/sublist", json!({"limit": 100, "offset": i * 100, "total": true})).await?;
            let l = Card::many(&v["data"], |_| tr("歌手").into());
            let end = l.is_empty() || v["hasMore"].as_bool() != Some(true);
            out.extend(l);
            if end {
                break;
            }
        }
        Ok(out)
    }
    /// 我收藏了没有
    pub async fn is_fav(&self, kind: Kind, id: u64) -> Res<bool> {
        let yes = match kind {
            Kind::List => self.call("/api/v6/playlist/detail", json!({"id": id, "n": 0, "s": 0})).await?["playlist"]["subscribed"].as_bool(),
            Kind::Artist => self.call(&format!("/api/v1/artist/{id}"), json!({})).await?["artist"]["followed"].as_bool(),
            Kind::Album => self.call("/api/album/detail/dynamic", json!({"id": id})).await?["isSub"].as_bool(),
        };
        yes.ok_or(Error::Unknown(tr("没有取到收藏状态").into()))
    }
    /// 收藏或取消收藏。收藏歌单时官方客户端会带 checkToken，被拒绝就如实说明。
    /// 没得到明确结果时查一次，不重发
    pub async fn set_fav(&self, kind: Kind, id: u64, on: bool) -> Res<()> {
        let r = match kind {
            Kind::List => self.call(if on { "/api/playlist/subscribe" } else { "/api/playlist/unsubscribe" }, json!({"id": id})).await,
            Kind::Artist => self.call_by(CryptoType::Weapi, if on { "/api/artist/sub" } else { "/api/artist/unsub" }, json!({"artistId": id, "artistIds": format!("[{id}]")})).await,
            Kind::Album => self.call_by(CryptoType::Weapi, if on { "/api/album/sub" } else { "/api/album/unsub" }, json!({"id": id})).await,
        };
        match r {
            Err(e @ Error::Unknown(_)) => if self.is_fav(kind, id).await? == on { Ok(()) } else { Err(e) },
            r => r.map(drop),
        }
    }
    /// 关注的人或粉丝的一页，以及下一页从哪里取。关注按个数翻页；粉丝不认个数，要在 lasttime 里给上一页最后一位的关注时间
    pub async fn crowd(&self, uid: u64, fans: bool, at: u64) -> Res<(Vec<Friend>, Option<u64>)> {
        let (v, key) = if fans {
            (self.call(&format!("/api/user/getfolloweds/{uid}"), json!({"userId": uid, "time": at, "lasttime": at, "limit": CROWD, "offset": 0})).await?, "followeds")
        } else {
            (self.call_by(CryptoType::Weapi, &format!("/api/user/getfollows/{uid}"), json!({"offset": at, "limit": CROWD, "order": true})).await?, "follow")
        };
        let next = if fans { v[key].as_array().and_then(|l| l.last()).map_or(0, |f| num(&f["time"])) } else { at + CROWD };
        Ok((Friend::many(&v[key]), Some(next).filter(|n| *n > 0 && v["more"].as_bool() == Some(true))))
    }
    /// 关注或取消关注。没得到明确结果时查一次，不重发
    pub async fn follow(&self, uid: u64, on: bool) -> Res<()> {
        let path = if on { "follow" } else { "delfollow" };
        match self.call_by(CryptoType::Weapi, &format!("/api/user/{path}/{uid}"), json!({})).await {
            Err(e @ Error::Unknown(_)) => if self.profile(uid).await?.who.followed == on { Ok(()) } else { Err(e) },
            r => r.map(drop),
        }
    }
    /// 按一句歌词找歌
    async fn by_words(&self, kw: &str, offset: usize) -> Res<Hit> {
        let size = PER_PAGE[5];
        let v = self.call_by(CryptoType::Weapi, "/api/search/resource/lyric", json!({"keyword": kw, "limit": size.to_string(), "offset": offset.to_string()})).await?;
        let (d, mut hit) = (&v["data"], Hit::default());
        for x in d["resources"].as_array().into_iter().flatten() {
            let s = Song::parse(&x["song"], None);
            if s.id != 0 {
                hit.words.insert(s.id, line_with(&text(&x["matchedLyric"]), kw));
                hit.songs.push(s)
            }
        }
        // 返回里的 more 一直是 false，后面有没有只能看总数
        hit.total = num(&d["totalCount"]) as usize;
        Ok(hit)
    }
    /// 歌单的全部分类和所属的组：0 语种、1 风格、2 场景、3 情感、4 主题
    pub async fn list_cats(&self) -> Res<Vec<(String, usize)>> {
        let v = self.call("/api/playlist/catalogue", json!({})).await?;
        Ok(v["sub"].as_array().into_iter().flatten().map(|c| (text(&c["name"]), num(&c["category"]) as usize)).filter(|c| !c.0.is_empty()).collect())
    }
    /// 一个分类里的热门歌单，和后面还有没有
    pub async fn cat_lists(&self, cat: &str, offset: usize) -> Res<(Vec<Card>, bool)> {
        let v = self.call_by(CryptoType::Weapi, "/api/playlist/list", json!({"cat": cat, "order": "hot", "limit": LISTS, "offset": offset, "total": true})).await?;
        Ok((Card::many(&v["playlists"], |c| tf!("{} 首", num(&c["trackCount"]))), v["more"] == true))
    }
    pub async fn cloud(&self, offset: usize) -> Res<CloudPage> {
        Ok(CloudPage::parse(&self.call_by(CryptoType::Weapi, "/api/v1/cloud/get", json!({"limit": 200, "offset": offset})).await?))
    }
    /// 听歌足迹：累计、这周、这个月、每年
    pub async fn steps(&self) -> Res<Steps> {
        const AT: &str = "/api/content/activity/listen/data";
        let part = |kind: &'static str| async move { self.call(&format!("{AT}/realtime/report"), json!({"type": kind})).await };
        #[cfg_attr(not(any(test, feature = "shot")), allow(unused_mut))]
        let mut week = Stretch::parse(&part("week").await?);
        // 演示数据只有一个月的，取最后几天当作这周
        #[cfg(any(test, feature = "shot"))]
        if self.offline {
            week.each.drain(..week.each.len().saturating_sub(4));
            (week.mins, week.days) = (week.each.iter().map(|d| d.1).sum(), 4)
        }
        Ok(Steps {
            total: num(&self.listened().await?["totalDuration"]),
            week,
            month: Stretch::parse(&part("month").await?),
            years: Year::many(&self.call(&format!("{AT}/year/report"), json!({})).await?),
        })
    }
    /// 搜索的一页。`tab`：0 单曲、1 歌手、2 专辑、3 歌单、4 用户、5 歌词
    pub async fn search(&self, kw: &str, tab: usize, offset: usize) -> Res<Hit> {
        if tab == 5 {
            return self.by_words(kw, offset).await;
        }
        let (kind, list, count) = [(1, "songs", "songCount"), (100, "artists", "artistCount"), (10, "albums", "albumCount"), (1000, "playlists", "playlistCount"), (1002, "userprofiles", "userprofileCount")][tab];
        let v = self.call("/api/cloudsearch/pc", json!({"s": kw, "type": kind, "limit": PER_PAGE[tab], "offset": offset, "total": true})).await?;
        let (r, mut hit) = (&v["result"], Hit::default());
        match tab {
            0 => hit.songs = Song::many(&r[list], &Value::Null),
            1 => hit.cards = Card::many(&r[list], |_| tr("歌手").into()),
            2 => hit.cards = Card::many(&r[list], album_card),
            4 => hit.people = Friend::many(&r[list]),
            _ => hit.cards = Card::many(&r[list], |c| tf!("{} 首", num(&c["trackCount"]))),
        }
        hit.total = num(&r[count]) as usize;
        Ok(hit)
    }
    pub async fn hot_words(&self) -> Res<Vec<String>> {
        let v = self.call("/api/hotsearchlist/get", json!({})).await?;
        Ok(v["data"].as_array().map(|l| l.iter().map(|x| text(&x["searchWord"])).filter(|s| !s.is_empty()).take(10).collect()).unwrap_or_default())
    }
    /// 输入到一半时给的搜索建议
    pub async fn suggest(&self, word: &str) -> Res<Vec<String>> {
        let v = self.call("/api/search/suggest/keyword/get", json!({"keyword": word})).await?;
        let mut out: Vec<String> = vec![];
        for w in v["data"]["suggests"].as_array().into_iter().flatten().map(|x| text(&x["keyword"])).filter(|s| !s.is_empty()) {
            if !out.contains(&w) {
                out.push(w)
            }
        }
        out.truncate(8);
        Ok(out)
    }
    pub async fn likes(&self) -> Res<Vec<u64>> {
        let v = self.call("/api/song/like/get", json!({"uid": self.me})).await?;
        Ok(v["ids"].as_array().map(|l| l.iter().map(num).collect()).unwrap_or_default())
    }
    pub async fn like(&self, id: u64, on: bool) -> Res<()> {
        self.call("/api/radio/like", json!({"trackId": id, "like": on, "alg": "itembased", "time": "3"})).await.map(drop)
    }
    /// 先取带逐字时间的新接口，不成再用旧接口
    pub async fn lyric(&self, id: u64) -> Res<Vec<super::lyric::Line>> {
        // 真实歌词有版权，不放进公开的截图
        #[cfg(feature = "shot")]
        if super::mask::on() && !self.offline {
            return Ok(vec![]);
        }
        let ask = json!({"id": id, "cp": false, "tv": 0, "lv": 0, "rv": 0, "kv": 0, "yv": 0, "ytv": 0, "yrv": 0});
        match self.call("/api/song/lyric/v1", ask).await {
            Ok(v) => {
                let t = |k: &str| text(&v[k]["lyric"]);
                let mut out = super::lyric::merge_words(&t("yrc"), &t("ytlrc"), &t("lrc"), &t("tlyric"));
                super::lyric::romaji(&mut out, &t("yromalrc"), &t("romalrc"));
                return Ok(out);
            }
            Err(e) if !falls_back(&e) => return Err(e),
            Err(_) => {}
        }
        let v = self.call("/api/song/lyric", json!({"id": id, "lv": -1, "tv": -1, "rv": -1, "kv": -1})).await?;
        let mut out = super::lyric::merge(&text(&v["lrc"]["lyric"]), &text(&v["tlyric"]["lyric"]));
        super::lyric::romaji(&mut out, "", &text(&v["romalrc"]["lyric"]));
        Ok(out)
    }
    /// 音源地址。顺序与用户的 Electron 版一致：先用 SDK 的默认方式取新接口，报错再退到旧接口。
    /// 没有权限时返回说明，不找第三方音源。遇到风险提示且用户没有同意继续时，不再试旧接口。
    pub async fn song_url(&self, id: u64, level: &str) -> Res<String> {
        self.source(id, level).await.map(|s| s.0)
    }
    /// 音源地址和这首歌的响度
    async fn source(&self, id: u64, level: &str) -> Res<(String, Loud)> {
        let first = self.call_by(CryptoType::Xeapi, "/api/song/enhance/player/url/v1", json!({"ids": format!("[{id}]"), "level": level, "encodeType": "flac"})).await;
        let v = match first {
            Ok(v) => v,
            Err(e) if !falls_back(&e) => return Err(e),
            Err(_) => self.call("/api/song/enhance/player/url", json!({"ids": format!("[\"{id}\"]"), "br": 320000})).await?,
        };
        let d = &v["data"][0];
        let url = text(&d["url"]);
        if url.is_empty() { Err(Error::Denied(tr("这首歌当前账号没有可用音源").into())) } else { Ok((url, Loud::parse(d))) }
    }
    /// 取一首歌，开始下载就返回，边下边放。已有缓存时不联网；同一首同时只下载一次，后来的接着用。
    /// 返回的东西都丢掉后停止下载。
    pub async fn fetch(&self, id: u64, level: &str) -> Res<Arc<Track>> {
        static LIVE: std::sync::Mutex<BTreeMap<PathBuf, std::sync::Weak<Track>>> = std::sync::Mutex::new(BTreeMap::new());
        type Locks = std::sync::Mutex<BTreeMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>;
        static LOCKS: OnceLock<Locks> = OnceLock::new();
        let path = cache_path("audio", &audio_key(id, level));
        let one = LOCKS.get_or_init(Default::default).lock().unwrap().entry(path.clone()).or_default().clone();
        let _hold = one.lock().await;
        if let Some(t) = LIVE.lock().unwrap().get(&path).and_then(|t| t.upgrade()).filter(|t| !t.bad()) {
            return Ok(t);
        }
        if path.exists() {
            touch(&path);
            let t = Track::whole(path.clone());
            t.set_loud(Loud::read(&path));
            return Ok(t);
        }
        let (url, loud) = self.source(id, level).await?;
        let t = match Track::open(url.clone(), path.clone()).await? {
            Some(t) => t,
            None => Track::whole(audio(id, level, url).await?),
        };
        loud.save(&path);
        t.set_loud(loud);
        let mut live = LIVE.lock().unwrap();
        live.retain(|_, t| t.strong_count() > 0);
        live.insert(path, Arc::downgrade(&t));
        Ok(t)
    }
    /// 以前缓存的歌没有响度数据，补问一次记下来
    pub async fn learn(&self, t: &Track, id: u64, level: &str) -> Res<()> {
        let loud = self.source(id, level).await?.1;
        loud.save(&cache_path("audio", &audio_key(id, level)));
        t.set_loud(loud);
        Ok(())
    }
    /// 一页评论、总数、下一页的位置。`hot` 为热门，否则按时间从新到旧；`from` 为空取第一页
    pub async fn comments(&self, id: u64, hot: bool, page: usize, from: &str) -> Res<(Vec<Comment>, u64, Option<String>)> {
        let cursor = if !from.is_empty() { from } else if hot { "normalHot#0" } else { "0" };
        let v = self.call("/api/v2/resource/comments", json!({"rid": id, "threadId": format!("R_SO_4_{id}"), "pageNo": page, "showInner": true, "pageSize": 20, "cursor": cursor, "sortType": if hot { 2 } else { 3 }})).await?;
        let d = &v["data"];
        let next = text(&d["cursor"]);
        Ok((Comment::many(&d["comments"]), num(&d["totalCount"]), (d["hasMore"].as_bool() == Some(true) && !next.is_empty() && next != cursor).then_some(next)))
    }
    /// 一条评论下面的回复，旧的在前；第二项是下一页的位置
    pub async fn replies(&self, id: u64, comment: u64, from: i64) -> Res<(Vec<Comment>, Option<i64>)> {
        let v = self.call_by(CryptoType::Weapi, "/api/resource/comment/floor/get", json!({"parentCommentId": comment, "threadId": format!("R_SO_4_{id}"), "time": from, "limit": 20})).await?;
        let d = &v["data"];
        let next = d["time"].as_i64().filter(|t| *t > 0 && *t != from && d["hasMore"].as_bool() == Some(true));
        Ok((Comment::many(&d["comments"]), next))
    }
    /// 回复一条评论，所有人可见。和发评论一样，没得到明确结果时去看有没有，不重发
    pub async fn reply_comment(&self, id: u64, to: u64, words: &str) -> Res<Comment> {
        match self.call("/api/v1/resource/comments/reply", json!({"threadId": format!("R_SO_4_{id}"), "commentId": to.to_string(), "content": words})).await {
            Ok(v) => self.sent(&v["comment"], words),
            // 楼中楼旧的在前，新回复可能在很后面；这个旧接口把回复也按时间排在一起
            Err(e @ Error::Unknown(_)) => Comment::many(&self.call(&format!("/api/v1/resource/comments/R_SO_4_{id}"), json!({"rid": id, "limit": 40, "offset": 0, "beforeTime": 0})).await?["comments"]).into_iter().find(|m| m.uid == self.me && m.text == words).ok_or(e),
            Err(e) => Err(e),
        }
    }
    fn sent(&self, v: &Value, words: &str) -> Res<Comment> {
        let mut m = Comment::parse(v);
        if m.id == 0 {
            return Err(Error::Unknown(tr("网易云没有确认评论已发出").into()));
        }
        (m.text, m.uid) = (words.into(), self.me);
        Ok(m)
    }
    /// 发评论，所有人可见。官方客户端会带 checkToken，被拒绝就如实说明。
    /// 没得到明确结果时看看最新评论里有没有，不重发。
    pub async fn post_comment(&self, id: u64, words: &str) -> Res<Comment> {
        match self.call("/api/resource/comments/add", json!({"threadId": format!("R_SO_4_{id}"), "content": words})).await {
            Ok(v) => self.sent(&v["comment"], words),
            Err(e @ Error::Unknown(_)) => self.comments(id, false, 1, "").await?.0.into_iter().find(|m| m.uid == self.me && m.text == words).ok_or(e),
            Err(e) => Err(e),
        }
    }
    pub async fn cut_comment(&self, id: u64, comment: u64) -> Res<()> {
        self.call("/api/resource/comments/delete", json!({"threadId": format!("R_SO_4_{id}"), "commentId": comment.to_string()})).await.map(drop)
    }
    pub async fn like_comment(&self, id: u64, comment: u64, on: bool) -> Res<()> {
        let path = if on { "like" } else { "unlike" };
        self.call_by(CryptoType::Weapi, &format!("/api/v1/comment/{path}"), json!({"threadId": format!("R_SO_4_{id}"), "commentId": comment.to_string()})).await.map(drop)
    }
    pub async fn similar(&self, id: u64) -> Res<Vec<Song>> {
        let v = self.call("/api/v1/discovery/simiSong", json!({"songid": id, "limit": 20, "offset": 0})).await?;
        Ok(Song::many(&v["songs"], &Value::Null))
    }

    // —— 私人漫游 ——

    /// 按口味推荐的几首，每次不同
    pub async fn roam(&self) -> Res<Vec<Song>> {
        let v = self.call_by(CryptoType::Weapi, "/api/v1/radio/get", json!({})).await?;
        #[cfg_attr(not(any(test, feature = "shot")), allow(unused_mut))]
        let mut songs = Song::many(&v["data"], &Value::Null);
        // 演示数据只有一份，换个编号当作新的歌
        #[cfg(any(test, feature = "shot"))]
        if self.offline {
            static N: AtomicU64 = AtomicU64::new(0);
            let n = N.fetch_add(1, Relaxed) * 100;
            songs.iter_mut().for_each(|s| s.id += n)
        }
        Ok(songs)
    }
    /// 心动模式：从喜欢的一首出发，夹着喜欢的和相近的歌，一次给一百多首
    pub async fn heart(&self, song: u64, list: u64) -> Res<Vec<Song>> {
        let v = self.call("/api/playmode/intelligence/list", json!({"songId": song, "type": "fromPlayOne", "playlistId": list, "startMusicId": song, "count": 1})).await?;
        Ok(v["data"].as_array().into_iter().flatten().map(|x| Song::parse(&x["songInfo"], None)).filter(|s| s.id != 0).collect())
    }
    /// 告诉网易云不喜欢这首，以后少推荐。`at` 为听到第几秒
    pub async fn roam_dislike(&self, id: u64, at: u64) -> Res<()> {
        self.call_by(CryptoType::Weapi, "/api/radio/trash/add", json!({"songId": id, "alg": "RT", "time": at})).await.map(drop)
    }

    // —— 上报听歌 ——

    /// 听歌足迹的累计，原样返回，用来核对上报
    pub async fn listened(&self) -> Res<Value> {
        Ok(self.call("/api/content/activity/listen/data/total", json!({})).await?["data"].clone())
    }

    async fn log(&self, one: Value) -> Res<()> {
        let logs = json!({"logs": json!([one]).to_string()});
        let opt = RequestOption { crypto: CryptoType::Eapi, domain: Some("https://clientlog.music.163.com".into()), cookie: self.log_cookie.clone(), ..Default::default() };
        self.request_with(opt, "/api/feedback/weblog", logs, None).await.map(drop)
    }
    /// 开始听一首歌，进网易云的最近播放
    pub async fn report_start(&self, id: u64) -> Res<()> {
        self.log(json!({"action": "startplay", "json": {"id": id.to_string(), "type": "song", "mainsite": "1", "mainsiteWeb": "1", "content": "id="}})).await
    }
    /// 听完或中途换掉，`secs` 为真正听了几秒
    pub async fn report_play(&self, id: u64, secs: u64, done: bool) -> Res<()> {
        self.log(play_log(id, secs, done)).await
    }

    // —— 私信 ——
    /// 从第几个开始的一页对话，以及下一页从哪里开始
    pub async fn chats(&self, from: usize) -> Res<(Vec<Chat>, Option<usize>)> {
        let v = self.call("/api/msg/private/users", json!({"offset": from, "limit": 30, "total": "true"})).await?;
        // 每页不一定正好 30 个，下一页仍按 30 数
        let l: Vec<_> = v["msgs"].as_array().into_iter().flatten().map(|m| Chat::parse(m, self.me)).filter(|c| c.uid > 0).collect();
        Ok((l, (v["more"].as_bool() == Some(true)).then_some(from + 30)))
    }
    pub(super) async fn raw_presence(&self, peer: u64) -> Res<Value> {
        self.call("/api/communication/msg/setting/get", json!({"userId": peer, "scene": 1})).await
    }
    /// 这个人现在在不在线；没有明说就是不知道
    pub async fn online(&self, peer: u64) -> Res<Option<bool>> {
        Ok(self.raw_presence(peer).await?["data"]["online"].as_bool())
    }
    pub(super) async fn raw_history(&self, peer: u64, before: u64) -> Res<Value> {
        let opt = RequestOption { crypto: CryptoType::Eapi, cookie: self.chat_cookie.clone(), ..Default::default() };
        self.request_with(opt, "/api/msg/private/history", json!({"userId": peer, "time": before, "limit": 40, "total": "true"}), None).await
    }
    /// `before` 之前的一页记录，旧的在前；0 为最新的。以及前面还有没有
    pub async fn history(&self, peer: u64, before: u64) -> Res<(Vec<Message>, bool)> {
        let v = self.raw_history(peer, before).await?;
        let mut out: Vec<_> = v["msgs"].as_array().into_iter().flatten().map(|m| Message::parse(m, self.me)).collect();
        out.sort_by_key(|m| (m.time, m.id));
        Ok((out, v["more"].as_bool() == Some(true)))
    }
    /// 清除与一个人的未读
    pub async fn read_chat(&self, peer: u64) -> Res<()> {
        let v = self.call("/api/communication/msg/unread/count/clean", json!({"userId": peer})).await?;
        if v["data"].as_bool() == Some(false) { Err(Error::Denied(tr("没能清除未读").into())) } else { Ok(()) }
    }
    pub async fn send_private(&self, peer: u64, msg: &str) -> Res<()> {
        self.call("/api/msg/private/send", json!({"type": "text", "msg": msg, "userIds": format!("[{peer}]")})).await.map(drop)
    }

    // —— 多人一起听 ——
    pub async fn room(&self) -> Res<Option<Room>> {
        let v = self.call(&format!("{MULTI}match/status/get"), json!({})).await?;
        let d = &v["data"];
        let snap = &d["multiLtRoomSnapshot"];
        let room = Room::parse(snap, Instant::now());
        if !d.is_object() || (room.is_none() && (!snap.is_null() || d["status"] == "RECONNECT_SUCCESS"))
            || (room.is_some() && !d["status"].is_null() && d["status"] != "RECONNECT_SUCCESS")
        {
            return Err(Error::Unknown(tr("无法确认当前房间").into()));
        }
        Ok(room)
    }

    /// 只在发起匹配或确认加入时向 SDK 请求本次校验。SDK 失败时也可能返回 code=200。
    async fn checked_write(&self, path: &str, mut data: Value, permit: Permit) -> Res<Value> {
        if self.me == 0 {
            return Err(Error::Login);
        }
        if !self.offline {
            let client = self.client.clone();
            let pending = permit.clone();
            let token = runtime().spawn(async move {
                turn().await?;
                if !pending.open() { return Err(Error::Denied("操作已取消".into())); }
                let query = ncm_api_rs::Query::default();
                let reply = tokio::time::timeout(Duration::from_secs(12), client.register_checktoken_v3(&query))
                    .await.map_err(|_| Error::Denied("安全校验超时，尚未提交".into()))?
                    .map_err(|_| Error::Denied("未能完成安全校验，尚未提交".into()))?;
                Self::check_token(reply.body)
            }).await.map_err(|_| Error::Denied("安全校验未完成".into()))??;
            data["checkToken"] = Value::String(token);
        }
        self.request(CryptoType::Eapi, &format!("{MULTI}{path}"), data, Some(permit)).await
    }
    fn check_token(mut body: Value) -> Res<String> {
        if body["code"] == 200 && body["registered"] == true &&
            let Value::String(token) = body["token"].take() && !token.trim().is_empty()
        {
            return Ok(token);
        }
        Err(Error::Denied("网易云未完成安全校验，尚未提交".into()))
    }
    fn require_success(d: &Value, fallback: &str) -> Res<()> {
        match d["success"].as_bool() {
            Some(true) => Ok(()),
            Some(false) => {
                let msg = ["failedMessage", "failedMsg", "failedType", "message"].iter().map(|k| text(&d[*k])).find(|s| !s.is_empty());
                Err(Error::Denied(msg.unwrap_or_else(|| fallback.into())))
            }
            None => Err(Error::Unknown(tr("缺少操作回执").into())),
        }
    }
    /// 好友邀请使用链接里的邀请人。匹配通知确认固定用 0。
    pub async fn join_room(&self, id: &str, inviter: Option<&str>, permit: Permit) -> Res<Room> {
        if !room::valid_room_id(id) || inviter.is_some_and(|s| s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) || s.bytes().all(|c| c == b'0')) {
            return Err(Error::Denied(tr("房间或邀请人信息有误").into()));
        }
        let v = self.checked_write("match/ack", json!({"roomId":id, "inviterUid":inviter.unwrap_or("0"), "agree":true}), permit).await?;
        Self::joined(&v["data"], id)
    }
    fn joined(d: &Value, id: &str) -> Res<Room> {
        Self::require_success(d, tr("未能加入房间"))?;
        Room::parse(&d["multiLtRoomSnapshot"], Instant::now())
            .filter(|r| r.id == id)
            .ok_or(Error::Unknown(tr("没有收到目标房间的快照").into()))
    }
    pub async fn start_match(&self, song: u64, permit: Permit) -> Res<MatchWindow> {
        if song == 0 {
            return Err(Error::Denied(tr("先选一首歌").into()));
        }
        let v = self.checked_write("match", json!({"songId":song.to_string()}), permit.clone()).await?;
        let d = &v["data"];
        Self::require_success(d, tr("这次没能开始匹配"))?;
        let start = num(&d["startMatchTimeMills"]);
        let wait = &d["maxWaitTimeMills"];
        let sent = permit.sent().ok_or(Error::Unknown(tr("缺少匹配提交时间").into()))?;
        MatchWindow::new(sent, (start > 0).then_some(start), (!wait.is_null()).then(|| num(wait)))
            .ok_or(Error::Unknown(tr("匹配时长无效").into()))
    }
    pub async fn cancel_match(&self) -> Res<()> {
        let v = self.call(&format!("{MULTI}match/cancel"), json!({})).await?;
        let d = &v["data"];
        if d == false || (!d["success"].is_null() && d["success"] != true) {
            return Err(Error::Denied(tr("网易云没有确认取消匹配").into()));
        }
        Ok(())
    }
    pub async fn create_room(&self, song: u64, private: bool) -> Res<Room> {
        let v = self.call(&format!("{MULTI}room/create"), json!({"type": if private { 1 } else { 2 }, "songId": song.to_string(), "groupIds": "[]", "inviteUids": "[]"})).await?;
        let d = &v["data"];
        if d["success"].as_bool() != Some(true) {
            let m = text(&d["failedMessage"]);
            return Err(Error::Denied(if m.is_empty() { tr("没能开房，换一首歌再试").into() } else { m }));
        }
        Room::parse(&d["multiLtRoomSnapshot"], Instant::now()).ok_or(Error::Unknown(tr("没有收到房间信息").into()))
    }
    /// 邀请预览，只读，不会加入
    pub async fn peek(&self, i: &room::Invite) -> Res<room::Peek> {
        let v = self.call(&format!("{MULTI}landing/info/get"), json!({"roomId": i.room, "inviterUid": i.from})).await?;
        let d = &v["data"];
        let name = |k: &str| text(&d[k]["nickname"]);
        let who = Some(name("inviter")).filter(|n| !n.is_empty()).unwrap_or_else(|| name("roomCreator"));
        Ok(room::Peek { open: d["roomStatus"] == "AVAILABLE", who, song: text(&d["songData"]["name"]) })
    }
    pub async fn leave_room(&self, id: &str) -> Res<()> {
        self.exit_room(id, "NORMAL_END", None).await
    }
    pub async fn change_room(&self, id: &str, permit: Permit) -> Res<()> {
        self.exit_room(id, "CHANGE_ROOM", Some(permit)).await
    }
    async fn exit_room(&self, id: &str, how: &str, permit: Option<Permit>) -> Res<()> {
        let v = self.request(CryptoType::Eapi, &format!("{MULTI}match/exit"), json!({"roomId": id, "exitType": how}), permit).await?;
        Self::require_success(&v["data"], tr("没能退出房间"))
    }
    /// 返回时间线与下次心跳间隔；None 表示房间已失效
    pub async fn heartbeat(&self, id: &str) -> Res<Option<(Option<Timeline>, Duration)>> {
        match self.call(&format!("{MULTI}match/heartbeat"), json!({"roomId": id})).await {
            Ok(v) => Ok(Some((Timeline::parse(&v["data"]["roomPlaySongInfo"], Instant::now()), room::heartbeat_every(&v["data"])))),
            Err(Error::Denied(m)) if m.contains("488") => Ok(None),
            Err(e) => Err(e),
        }
    }
    /// 聊天室的账号与凭据，只用于连接，不保存也不显示
    pub(super) async fn live_token(&self, chat_id: &str) -> Res<(String, String)> {
        let v = self.call("/api/middle/im/token-and-chatroom-addr/get", json!({"bizName": "music_listenTogether", "roomId": chat_id, "appType": "6"})).await?;
        let get = |k: &str| v["data"][k].as_str().filter(|s| !s.is_empty()).map(String::from);
        get("accId").zip(get("token")).ok_or(Error::Unknown(tr("没有取得聊天室凭据").into()))
    }
    /// 私信和匹配共用通知通道，凭据只用于连接
    pub(super) async fn notice_token(&self) -> Res<(String, String)> {
        let v = self.call("/api/middle/im/token/get", json!({"bizTag": "platform"})).await?;
        let get = |k: &str| v["data"][k].as_str().filter(|s| !s.is_empty()).map(String::from);
        get("accId").zip(get("token")).ok_or(Error::Unknown(tr("没有取得通知凭据").into()))
    }
    /// 一个人在这间房推的歌，新的在前；第二项表示还在排队。返回下一页的位置
    pub async fn picks_by(&self, id: &str, uid: u64, cursor: &str) -> Res<(Vec<(Pick, bool)>, Option<String>)> {
        let v = self.call(&format!("{MULTI}match/room/user/info"), json!({"roomId": id, "userId": uid.to_string(), "page": json!({"size": 50, "cursor": cursor}).to_string()})).await?;
        let s = &v["data"]["songInfoVo"];
        let waits = s["songLists"].as_array().map(|l| l.iter().map(|x| x["status"].as_i64() == Some(0)).collect::<Vec<_>>()).unwrap_or_default();
        let next = text(&s["page"]["cursor"]);
        let more = s["page"]["more"].as_bool() == Some(true) && !next.is_empty() && next != cursor;
        Ok((room::picks(&s["songLists"]).into_iter().zip(waits).collect(), more.then_some(next)))
    }
    /// 能在房间里发的表情分组
    pub async fn stickers(&self, group: &str, cursor: &str) -> Res<(Vec<Sticker>, Option<String>)> {
        let v = self.call("/api/social/emoji/groups/detail/page", json!({"emojiGroupId": group, "cursor": cursor, "size": 10})).await?;
        let d = &v["data"];
        let list = d["emojis"].as_array().map(|l| l.iter().filter(|e| e["enable"].as_bool() != Some(false) && e["disabled"].as_bool() != Some(true)).filter_map(Sticker::parse).collect()).unwrap_or_default();
        let next = text(&d["page"]["cursor"]);
        let more = d["page"]["more"].as_bool() == Some(true) && !next.is_empty() && next != cursor;
        Ok((list, more.then_some(next)))
    }
    async fn some_picks(&self, played: bool, id: &str, size: usize, cursor: &str) -> Res<(Vec<Pick>, Option<String>)> {
        let mut ask = json!({"roomId": id, "page": page(size, cursor)});
        if played {
            ask["sort"] = json!(2)
        }
        let v = self.call(&format!("{MULTI}match/{}/song/list", if played { "played" } else { "wait" }), ask).await?;
        Ok((room::picks(&v["data"]["songLists"]), onward(&v["data"]["page"], cursor)))
    }
    /// 接着往后取待播或已播
    pub async fn more_picks(&self, played: bool, id: &str, cursor: &str) -> Res<(Vec<Pick>, Option<String>)> {
        self.some_picks(played, id, BATCH, cursor).await
    }
    /// 从头取待播。界面已经翻出 `want` 首时一次补齐，免得刷新后变短
    pub async fn queue(&self, id: &str, want: usize) -> Res<(Vec<Pick>, Option<String>)> {
        let (mut out, mut next) = self.some_picks(false, id, BATCH, "").await?;
        while let Some(cursor) = next.clone().filter(|_| out.len() < want) {
            let (l, n) = self.some_picks(false, id, BATCH, &cursor).await?;
            if l.is_empty() {
                next = None;
                break;
            }
            out.extend(l);
            next = n
        }
        Ok((out, next))
    }
    pub async fn played(&self, id: &str) -> Res<(Vec<Pick>, Option<String>)> {
        self.some_picks(true, id, BATCH, "").await
    }
    /// 完整的已播或待播，最多 4 页共 200 首
    async fn all_picks(&self, played: bool, id: &str) -> Res<Vec<Pick>> {
        let (mut out, mut cursor) = (vec![], String::new());
        for _ in 0..4 {
            let (l, next) = self.some_picks(played, id, 50, &cursor).await?;
            out.extend(l);
            let Some(n) = next else { break };
            cursor = n
        }
        Ok(out)
    }
    /// 听过的，最近 200 首
    pub async fn all_played(&self, id: &str) -> Res<Vec<Pick>> {
        self.all_picks(true, id).await
    }
    /// 离开房间，并把房间的歌转成自己的队列。取不到列表不影响离开。
    pub async fn leave_with_songs(&self, id: &str, now: Option<(u64, u64)>) -> Res<Option<(Vec<Song>, usize)>> {
        let lists = match now {
            Some(n) => self.all_picks(true, id).await.ok().zip(self.all_picks(false, id).await.ok()).map(|(p, w)| room::handoff(&p, &w, n)),
            None => None,
        };
        match self.leave_room(id).await {
            // 没回应时以账号当前状态为准
            Err(Error::Unknown(m)) if !matches!(self.room().await, Ok(None)) => return Err(Error::Unknown(m)),
            Err(e @ (Error::Login | Error::Denied(_) | Error::Risk(_))) => return Err(e),
            _ => {}
        }
        let Some((ids, at)) = lists else { return Ok(None) };
        let mut got = std::collections::HashMap::new();
        let mut uniq = ids.clone();
        uniq.sort();
        uniq.dedup();
        for part in uniq.chunks(200) {
            let Ok(s) = self.songs(part).await else { return Ok(None) };
            got.extend(s.into_iter().map(|s| (s.id, s)));
        }
        let at = ids[..at].iter().filter(|i| got.contains_key(i)).count();
        let songs: Vec<_> = ids.iter().filter_map(|i| got.get(i).cloned()).collect();
        Ok((!songs.is_empty()).then(|| (songs, at)))
    }
    /// 我给这次推荐点过赞没有，以及它一共有几个赞
    pub async fn my_light(&self, id: &str, biz: u64) -> Res<(bool, u64)> {
        let v = self.call(&format!("{MULTI}played/song/info"), json!({"roomId": id, "songBizId": biz.to_string()})).await?;
        Ok((v["data"]["liked"].as_bool().unwrap_or(false), num(&v["data"]["songInfo"]["zanCnt"])))
    }
    pub async fn members(&self, id: &str) -> Res<Vec<Member>> {
        let v = self.call(&format!("{MULTI}match/room/user/list"), json!({"roomId": id})).await?;
        #[allow(unused_mut)]
        let mut l = room::members(&v["data"]["multiLtRoomUserDTOList"]);
        #[cfg(feature = "shot")]
        if self.offline {
            let n = GUESTS.load(std::sync::atomic::Ordering::Relaxed);
            l.extend((l.len()..=n).map(|i| Member { uid: 2000 + i as u64, name: format!("听众 {i}"), ..Default::default() }))
        }
        Ok(l)
    }
    pub async fn operate(&self, id: &str, op: Op, song: u64, biz: u64) -> Res<String> {
        let v = self.call(&format!("{MULTI}match/song/operate"), json!({"roomId": id, "songId": song.to_string(), "bizId": biz.to_string(), "operate": op as u8})).await?;
        let d = &v["data"];
        let msg = text(&d["failedMsg"]);
        if self.verbose { println!("     结果码 {} result {} 说明“{msg}”", d["failedCode"], d["result"]) }
        if room::accepted(d) { Ok(msg) } else { Err(Error::Denied(if msg.is_empty() { tr("操作没有成功").into() } else { msg })) }
    }
    /// 房间聊天，时间早的在前。`cursor` 为空取最近的，否则接着往前取
    pub async fn talks(&self, id: &str, cursor: &str) -> Res<(Vec<Talk>, Option<String>)> {
        let page = if cursor.is_empty() { json!({"size": BATCH}).to_string() } else { page(BATCH, cursor) };
        let v = self.call(&format!("{MULTI}match/msg/history"), json!({"roomId": id, "direction": 0, "page": page})).await?;
        #[cfg_attr(not(feature = "shot"), allow(unused_mut))]
        let mut said = room::talks(&v["data"]["records"], self.me);
        #[cfg(feature = "shot")]
        super::mask::talks(&mut said);
        Ok((said, onward(&v["data"]["page"], cursor)))
    }
    pub async fn say(&self, id: &str, chat_id: &str, msg: &str, sticker: Option<&Sticker>) -> Res<()> {
        let mut ext = json!({"bizType": "listenTogether", "ltType": "MULTI_MATCH_SONG", "roomId": id});
        if let Some(s) = sticker {
            ext["emoji"] = s.json()
        }
        let ext = ext.to_string();
        let v = self.call("/api/middle/im/chatroom/send", json!({"chatroomId": chat_id, "msgType": 0, "clientExt": ext, "msgBody": json!({"msg": msg, "msgType": 0}).to_string()})).await?;
        if v["data"]["result"].as_bool() == Some(false) { Err(Error::Denied(tr("这条消息没有发出去").into())) } else { Ok(()) }
    }
}

// —— 下载：封面与音频，按地址缓存在本机 ——

/// 取一小段文本，不带登录信息
pub(super) async fn http_text(url: &str) -> Res<String> {
    let data = tokio::time::timeout(Duration::from_secs(10), get(url)).await.map_err(|_| Error::Unknown(tr("超时").into()))??;
    String::from_utf8(data).map_err(|_| Error::Unknown(tr("返回内容无法识别").into()))
}

async fn get(url: &str) -> Res<Vec<u8>> {
    static HTTP: OnceLock<reqwest::Client> = OnceLock::new();
    let bad = |_| Error::Unknown(tr("下载失败").into());
    let http = HTTP.get_or_init(|| reqwest::Client::builder().timeout(Duration::from_secs(60)).build().expect("网络初始化失败"));
    let r = http.get(url).send().await.map_err(bad)?.error_for_status().map_err(bad)?;
    Ok(r.bytes().await.map_err(bad)?.to_vec())
}

fn cache_path(kind: &str, key: &str) -> PathBuf {
    let h = key.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    cache_dir(kind).join(format!("{h:016x}"))
}

/// 记下这个文件刚用过，清理时留得久一些。一小时内记过就不再写
fn touch(path: &Path) {
    let now = std::time::SystemTime::now();
    let old = path.metadata().and_then(|m| m.modified()).is_ok_and(|t| now.duration_since(t).is_ok_and(|d| d.as_secs() > 3600));
    if old && let Ok(f) = std::fs::File::options().write(true).open(path) {
        let _ = f.set_modified(now);
    }
}
fn cache_dir(kind: &str) -> PathBuf {
    super::account::data_dir().join("cache").join(kind)
}
/// 缓存里的文件：最后用到的时间、大小、路径。正在下的和歌旁边的响度数据不算
fn cached_files(dir: &Path) -> Vec<(std::time::SystemTime, u64, PathBuf)> {
    let l = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| (e.metadata(), e.path()));
    l.filter(|(_, p)| !p.extension().is_some_and(|e| e == "part" || e == "gain")).filter_map(|(m, p)| m.ok().map(|m| (m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len(), p))).collect()
}
fn discard(path: &Path) -> bool {
    let gone = std::fs::remove_file(path).is_ok();
    if gone {
        let _ = std::fs::remove_file(path.with_extension("gain"));
    }
    gone
}
fn trim(dir: &Path, limit: u64) {
    let mut files = cached_files(dir);
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, len, path) in files {
        if total <= limit {
            break;
        }
        if discard(&path) {
            total -= len
        }
    }
}
/// 清理缓存：超出上限时从最久没用到的开始删
pub fn trim_cache() {
    super::flow::sweep(&cache_dir("audio"));
    for (kind, limit) in [("audio", 1u64 << 30), ("cover", 200 << 20), ("voice", 50 << 20)] {
        trim(&cache_dir(kind), limit)
    }
}
/// 缓存的歌一共多大
pub fn songs_size() -> u64 {
    cached_files(&cache_dir("audio")).iter().map(|f| f.1).sum()
}
/// 清空缓存的歌，`keep` 是正在用的。返回清出多少字节
pub fn clear_songs(keep: &[PathBuf]) -> u64 {
    clear(&cache_dir("audio"), keep)
}
fn clear(dir: &Path, keep: &[PathBuf]) -> u64 {
    cached_files(dir).into_iter().filter(|f| !keep.contains(&f.2) && discard(&f.2)).map(|f| f.1).sum()
}

/// 不超过 `w`×`h` 的图片，保持比例；为 0 取原图
pub async fn photo(url: String, w: u32, h: u32) -> Res<PathBuf> {
    let u = url.split('?').next().unwrap_or(&url);
    let u = if w == 0 { u.to_owned() } else { format!("{u}?param={w}y{h}") };
    cached("cover", u.clone(), u).await
}
/// 私信里的语音
pub async fn voice(url: String) -> Res<PathBuf> {
    cached("voice", url.clone(), url).await
}

async fn cached(kind: &'static str, key: String, url: String) -> Res<PathBuf> {
    runtime()
        .spawn(async move {
            let path = cache_path(kind, &key);
            if path.exists() {
                touch(&path);
                return Ok(path);
            }
            let data = get(&url).await?;
            let io = |_| Error::Unknown(tr("写入缓存失败").into());
            std::fs::create_dir_all(path.parent().unwrap()).map_err(io)?;
            let tmp = path.with_extension(format!("{:08x}", rand::random::<u32>()));
            std::fs::write(&tmp, data).map_err(io)?;
            std::fs::rename(&tmp, &path).map_err(io)?;
            Ok(path)
        })
        .await
        .map_err(|e| Error::Unknown(e.to_string()))?
}

/// 封面缩略图，px 为边长
pub async fn cover(url: String, px: u32) -> Res<PathBuf> {
    let u = format!("{}?param={px}y{px}", url.split('?').next().unwrap_or(&url));
    cached("cover", u.clone(), u).await
}

pub async fn audio(id: u64, level: &str, url: String) -> Res<PathBuf> {
    cached("audio", audio_key(id, level), url).await
}
fn audio_key(id: u64, level: &str) -> String {
    format!("{id}-{level}")
}

// —— 扫码登录 ——

pub struct Qr {
    pub url: String,
    key: String,
    cookies: BTreeMap<String, String>,
}
pub enum QrState {
    Waiting,
    Scanned,
    Expired,
    Done(Account),
}

fn absorb(cookies: &mut BTreeMap<String, String>, set: &[String]) {
    for line in set {
        if let Some((k, v)) = line.split(';').next().and_then(|p| p.split_once('=')) {
            if !v.is_empty() {
                cookies.insert(k.trim().into(), v.trim().into());
            }
        }
    }
}

async fn raw(cookies: &BTreeMap<String, String>, uri: &'static str, data: Value) -> Res<(Value, Vec<String>)> {
    let c = ApiClient::new(Some(Account::new(String::new(), String::new(), cookies.clone()).cookie_header()));
    let opt = RequestOption { timeout: Some(12_000), ..Default::default() };
    let r = runtime()
        .spawn(async move {
            turn().await?;
            Ok(c.request(uri, data, opt).await)
        })
        .await
        .map_err(|e| Error::Unknown(e.to_string()))??;
    let r = r.map_err(|_| Error::Unknown(tr("登录服务没有回应").into()))?;
    Ok((r.body, r.cookie))
}

pub async fn qr_new() -> Res<Qr> {
    let hex = |n: usize| (0..n).map(|_| format!("{:X}", rand::random::<u8>() % 16)).collect::<String>();
    let mut cookies: BTreeMap<_, _> = [("os", "pc"), ("appver", "3.1.17.204416"), ("osver", "Microsoft-Windows-10-Professional-build-19045-64bit"), ("channel", "netease"), ("__remember_me", "true"), ("WEVNSM", "1.0.0")]
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .into();
    cookies.insert("deviceId".into(), hex(52));
    cookies.insert("_ntes_nuid".into(), hex(32).to_lowercase());
    let (b, set) = raw(&cookies, "/api/login/qrcode/unikey", json!({"type": 3})).await?;
    absorb(&mut cookies, &set);
    let key = text(&b["unikey"]);
    if key.is_empty() {
        return Err(Error::Denied(tr("没有拿到二维码").into()));
    }
    Ok(Qr { url: format!("https://music.163.com/login?codekey={key}"), key, cookies })
}

impl Qr {
    pub async fn poll(&mut self) -> Res<QrState> {
        let (b, set) = raw(&self.cookies, "/api/login/qrcode/client/login", json!({"key": self.key, "type": 3})).await?;
        match b["code"].as_i64() {
            Some(801) => Ok(QrState::Waiting),
            Some(802) => Ok(QrState::Scanned),
            Some(800) => Ok(QrState::Expired),
            Some(803) => {
                absorb(&mut self.cookies, &set);
                let probe = Account::new(String::new(), String::new(), self.cookies.clone());
                let (uid, name, _) = Api::new(Some(&probe)).account().await?;
                Ok(QrState::Done(Account::new(uid.to_string(), name, self.cookies.clone())))
            }
            _ => Err(Error::Denied(Some(text(&b["message"])).filter(|m| !m.is_empty()).unwrap_or(tr("网易云拒绝了登录").into()))),
        }
    }
}

fn play_log(id: u64, secs: u64, done: bool) -> Value {
    json!({"action": "play", "json": {
        "id": id.to_string(), "type": "song", "time": secs, "end": if done { "playend" } else { "interrupt" },
        "download": 0, "wifi": 0, "source": "list", "sourceId": "", "mainsite": "1", "mainsiteWeb": "1", "content": "id="
    }})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_what_was_not_played_for_longest() {
        let d = std::env::temp_dir().join(format!("music-party-trim-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let put = |name: &str, days: u64| {
            std::fs::write(d.join(name), [0; 100]).unwrap();
            let f = std::fs::File::options().write(true).open(d.join(name)).unwrap();
            f.set_modified(std::time::SystemTime::now() - Duration::from_secs(days * 86400)).unwrap()
        };
        for (n, days) in [("a", 9), ("b", 8), ("c", 7), ("a.gain", 9), ("b.gain", 8), ("x.1.part", 30)] {
            put(n, days)
        }
        // 最早下的那首刚又听过
        touch(&d.join("a"));
        trim(&d, 250);
        let left = || {
            let mut l: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
            l.sort();
            l
        };
        assert_eq!(left(), ["a", "a.gain", "c", "x.1.part"]);
        // 清空时留下正在放的和正在下的
        assert_eq!(clear(&d, &[d.join("c")]), 100);
        assert_eq!(left(), ["c", "x.1.part"]);
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn third_batch_reads() {
        let a = Api::demo();
        runtime().block_on(async {
            assert!(a.heart(1, 2).await.unwrap().len() > 5);
            let h = a.search("纸 飞机", 5, 0).await.unwrap();
            assert!(!h.songs.is_empty() && h.songs.iter().all(|s| h.words[&s.id].contains("纸飞机")));
            let c = a.cloud(0).await.unwrap();
            let last = c.songs.last().unwrap();
            assert_eq!((c.songs.len(), last.name.as_str(), last.artist.as_str(), last.dead), (6, "河边录音 03", "未知歌手", false));
            let t = a.steps().await.unwrap();
            assert_eq!((t.week.each.len(), t.month.days, t.years[0].year, t.years.last().unwrap().year), (4, 27, 2022, 2026));
            assert!(a.list_cats().await.unwrap().iter().any(|c| c == &("学习".to_string(), 2)));
            assert!(!a.cat_lists("学习", 0).await.unwrap().0.is_empty());
        })
    }
    #[test]
    fn picks_the_matching_line() {
        assert_eq!(line_with("one\n Hello World \ntwo", "hello world"), "Hello World");
        assert_eq!(line_with("\n一句\n二句", "没有"), "一句");
        assert_eq!(line_with("", "x"), "");
    }

    #[test]
    fn play_log_tells_the_truth() {
        let (cut, full) = (play_log(4101, 37, false), play_log(4101, 193, true));
        assert_eq!((&cut["json"]["time"], &cut["json"]["end"]), (&json!(37), &json!("interrupt")));
        assert_eq!((&full["json"]["id"], &full["json"]["end"]), (&json!("4101"), &json!("playend")));
    }

    #[test]
    fn join_requires_correct_snapshot_and_token() {
        let examples: Value = serde_json::from_str(include_str!("../../docs/api/examples.json")).unwrap();
        let d = &examples["requests"]["join"]["response"]["data"];
        assert_eq!(Api::joined(d, "room_demo").unwrap().kind, 1);
        let matched = &examples["requests"]["match-ack"]["response"]["data"];
        assert!(Api::joined(matched, "room_demo").unwrap().can_rematch(false));
        assert!(matches!(Api::joined(d, "elsewhere"), Err(Error::Unknown(_))));
        assert!(matches!(Api::joined(&json!({"success":true}), "room_demo"), Err(Error::Unknown(_))));
        assert!(matches!(Api::joined(&json!({}), "room_demo"), Err(Error::Unknown(_))));
        assert!(matches!(Api::joined(&json!({"success":false}), "room_demo"), Err(Error::Denied(_))));
        for body in [json!({"code":200}), json!({"code":200,"registered":false,"token":"invalid"}), json!({"code":200,"registered":true,"token":""})] {
            assert!(Api::check_token(body).is_err());
        }
    }

    #[test]
    fn invite_match_cancel_and_change_offline() {
        let a = Api::demo();
        a.clear_demo_room();
        runtime().block_on(async {
            assert!(a.room().await.unwrap().is_none());
            let r = a.join_room("room_1", Some("1102"), Permit::default()).await.unwrap();
            assert!(r.private);
            assert_eq!(a.room().await.unwrap().unwrap().id, "room_1");
            a.leave_room(&r.id).await.unwrap();
            let permit = Permit::default();
            permit.revoke();
            assert!(a.start_match(4101, permit).await.is_err());
            assert!(a.start_match(0, Permit::default()).await.is_err());
            let w = a.start_match(4101, Permit::default()).await.unwrap();
            assert_eq!(w.deadline - w.sent, Duration::from_secs(30));
            assert!(a.room().await.unwrap().is_none());
            a.cancel_match().await.unwrap();
            let once = Permit::default();
            let other = a.join_room("room_2", None, once.clone()).await.unwrap();
            assert_eq!(other.kind, 2);
            assert!(other.can_rematch(true) && !other.can_rematch(false));
            assert!(!r.can_rematch(true));
            assert!(a.join_room("room_3", None, once).await.is_err());
            assert_eq!(a.room().await.unwrap().unwrap().id, "room_2");
            a.change_room(&other.id, Permit::default()).await.unwrap();
            assert!(a.room().await.unwrap().is_none());
        });
    }

    /// 所有读取接口都能解析演示数据，且字段落到位
    #[test]
    fn demo_reads() {
        let a = Api::demo();
        runtime().block_on(async {
            assert_eq!(a.account().await.unwrap().1, "北岸");
            assert_eq!(a.daily().await.unwrap().len(), 10);
            assert_eq!(a.my_playlists().await.map(|(x, y)| (x.len(), y.len())).unwrap(), (8, 2));
            assert_eq!(a.songs(&[4103, 4101]).await.unwrap().iter().map(|s| s.id).collect::<Vec<_>>(), [4103, 4101]);
            let r = a.room().await.unwrap().unwrap();
            assert_eq!((r.online, r.owner, r.private, r.now.unwrap().biz_id), (5, 1101, true, 7101));
            assert_eq!(a.queue("room_demo", 0).await.unwrap().0[1].ups, 3);
            assert_eq!(a.members("room_demo").await.unwrap().len(), 6);
            assert_eq!(a.talks("room_demo", "").await.unwrap().0.len(), 8);
            let (l, more) = a.picks_by("room_demo", 1102, "").await.unwrap();
            assert_eq!((l.len(), l[0].1, l[1].1, more.as_deref()), (4, true, false, Some("x")));
            assert_eq!(a.history(1102, 0).await.unwrap().0.iter().filter(|m| m.mine).count(), 2);
            assert_eq!(a.invite(&a.room().await.unwrap().unwrap(), 1102).await, Ok(true));
            let (l, next) = a.chats(0).await.unwrap();
            assert_eq!((l.len(), next, l[0].who.as_str(), l[0].nick.as_str(), l[0].last.as_str()), (7, None, "南桥", "nanqiao_", "[语音] 23 秒"));
            assert_eq!(l.iter().map(|c| c.official).collect::<Vec<_>>(), [None, Some("官方账号"), None, Some("歌手"), None, Some("官方账号"), None]);
            let (h, _) = a.history(2001, 0).await.unwrap();
            assert_eq!((h.len(), h.iter().filter(|m| m.slip.is_some()).count(), h[1].by.as_str(), h[3].text.as_str()), (4, 4, "纸飞机", "本周为你更新了 30 首"));
            assert_eq!(a.operate("room_demo", Op::Push, 1, 0).await, Ok(String::new()));
            assert!(matches!(a.song_url(1, "exhigh").await, Err(Error::Denied(_))));
        });
    }

    #[test]
    fn lists_and_pages() {
        let a = Api::demo();
        runtime().block_on(async {
            // 已有的歌不写入；别人的歌单、喜欢歌单不让写，由 list_has 判断
            assert_eq!(a.add_to_list(9011, &[4101]).await, Ok(0));
            assert_eq!(a.add_to_list(9011, &[4999]).await, Ok(1));
            // 一批里已有的和重复的不算
            assert_eq!(a.add_to_list(9011, &[4999, 4101, 4998, 4999]).await, Ok(2));
            assert_eq!(super::missing(&[1, 2], &[3, 2, 4, 3]), [3, 4]);
            let other = Api { me: 1102, ..Api::demo() };
            assert!(matches!(other.add_to_list(9011, &[4999]).await, Err(Error::Denied(_))));
            assert_eq!(a.cut_from_list(9011, 4101).await, Ok(true));
            assert_eq!(a.cut_from_list(9011, 4999).await, Ok(false));
            assert!(matches!(other.cut_from_list(9011, 4101).await, Err(Error::Denied(_))));
            assert_eq!(a.create_list("新的", false, &[]).await.unwrap().id, 9099);
            assert_eq!(a.recent().await.unwrap()[0].at, 1_700_000_000_000);
            assert_eq!(a.history(1102, 0).await.unwrap().0.iter().filter(|m| m.shared.is_some()).count(), 2);
            let l = a.open(Kind::Album, 1).await.unwrap();
            assert_eq!((l.card.name.as_str(), l.card.note.as_str(), l.by[0].1, l.songs[0].album_id), ("末班站台", "2019 年，5 首", 5101, 1));
            let (hot, total, more) = a.comments(4101, true, 1, "").await.unwrap();
            assert_eq!((hot.len(), total, more, hot[0].when.as_str()), (3, 12834, None, "2021-06-18，上海"));
            assert_eq!(a.comments(4101, false, 1, "").await.unwrap().0[0].quote.as_ref().unwrap().0, "十七");
            assert_eq!(a.post_comment(4101, "好听").await.map(|m| (m.id, m.uid, m.text)), Ok((9001, 1101, "好听".into())));
            // 楼中楼：回复的是谁，发出后认得是自己的
            assert_eq!(hot[0].replies, 3);
            let (l, next) = a.replies(4101, 8001, -1).await.unwrap();
            assert_eq!((l.len(), l[0].quote_id, l[1].quote_id, next), (3, 8102, 8001, None));
            assert_eq!(a.reply_comment(4101, 8102, "会").await.map(|m| (m.id, m.uid, m.text)), Ok((9002, 1101, "会".into())));
            // 只能改和删自己建的普通歌单
            assert_eq!(a.rename_list(9011, "新名字").await, Ok(()));
            assert_eq!(a.describe_list(9011, "").await, Ok(()));
            assert_eq!(a.drop_list(9011).await, Ok(()));
            for r in [other.rename_list(9011, "新名字").await, other.describe_list(9011, "x").await, other.drop_list(9011).await] {
                assert!(matches!(r, Err(Error::Denied(_))))
            }
            assert_eq!(a.suggest("纸").await.unwrap().len(), 6);
            assert_eq!(a.my_albums().await.unwrap()[0].note, "纸飞机");
            let h = a.search("纸飞机", 0, 0).await.unwrap();
            assert!(h.total > h.songs.len());
            assert!(!a.search("纸飞机", 2, 0).await.unwrap().cards.is_empty());
        });
    }
    #[test]
    fn people() {
        let a = Api::demo();
        runtime().block_on(async {
            let p = a.profile(1102).await.unwrap();
            assert_eq!((p.who.name.as_str(), p.level, p.who.bond()), ("南桥", 8, "互相关注"));
            assert_eq!(a.profile(1101).await.unwrap().who.name, "北岸");
            let s = a.shelf(1102).await.unwrap();
            assert_eq!((s.love.unwrap().id, s.own.len(), s.saved.len()), (9301, 4, 2));
            assert_eq!(a.crowd(1102, false, 0).await.map(|c| (c.0.len(), c.1)).unwrap(), (4, None));
            assert_eq!(a.crowd(1102, true, 0).await.map(|c| (c.0.len(), c.1)).unwrap(), (3, Some(1_700_000_000_000)));
            assert_eq!(a.follow(1102, false).await, Ok(()));
            let l = a.open(Kind::Artist, 5101).await.unwrap();
            assert_eq!((l.card.note.as_str(), l.total, l.owner_id), ("13 首歌，3 张专辑", 13, 1102));
            let (s, more) = a.artist_songs(5101, true, 0).await.unwrap();
            assert_eq!((s.len(), more), (13, false));
            let h = a.artist_albums(5101, 0).await.unwrap();
            assert_eq!(h.cards.iter().map(|c| c.note.as_str()).collect::<Vec<_>>(), ["2024 年，单曲", "2021 年，现场", "2019 年，专辑"]);
            assert_eq!((h.total, a.similar_artists(5101).await.unwrap().len()), (3, 5));
            assert_eq!(a.artist_fans(5101).await, Ok((204_687, "已关注1年20天".into())));
            assert!(a.artist_story(5101).await.unwrap().contains("\n\n早年\n"));
            assert!(p.open_rank && !a.profile(1104).await.unwrap().open_rank && a.profile(1101).await.unwrap().open_rank);
            assert_eq!(a.rank(1101, true).await.unwrap().iter().map(|r| (r.0.id, r.1)).take(2).collect::<Vec<_>>(), [(4104, 37), (4101, 21)]);
            assert_eq!(a.my_artists().await.unwrap().len(), 2);
            assert_eq!(a.is_fav(Kind::Album, 1).await, Ok(false));
            for k in [Kind::List, Kind::Artist, Kind::Album] {
                assert_eq!(a.set_fav(k, 1, true).await, Ok(()));
                assert_eq!(a.set_fav(k, 1, false).await, Ok(()));
            }
            // 自己建的歌单不能收藏；别人的能看到收藏状态
            assert_eq!(a.playlist(9001).await.unwrap().fav, None);
            assert_eq!(Api { me: 7, ..Api::demo() }.playlist(9001).await.unwrap().fav, Some(false));
            assert_eq!(a.search("南", 4, 0).await.unwrap().people.len(), 3);
            assert_eq!(a.playlist(9001).await.unwrap().owner_id, 1101);
        });
    }
    #[test]
    fn years() {
        assert_eq!((year(0), year(1_577_836_799_000), year(1_577_836_800_000), year(951_782_400_000)), (1970, 2019, 2020, 2000));
    }

    #[test]
    fn risk_words() {
        assert!(risky(400, "检测到您的网络环境存在风险，请稍后再试"));
        assert!(risky(-462, ""));
        assert!(!risky(400, "操作频繁"));
    }
    #[test]
    fn fallback_rules() {
        assert!(falls_back(&Error::Unknown(String::new())) && falls_back(&Error::Denied(String::new())));
        assert!(!falls_back(&Error::Risk(30)) && !falls_back(&Error::Login));
        // 用户同意继续后的风险提示：参数为 0
        assert!(falls_back(&Error::Risk(0)));
    }
}
