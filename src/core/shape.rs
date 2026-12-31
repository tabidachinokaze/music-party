//! 只看接口返回的字段结构：路径、类型、出现次数。文字只记长短，网址只记域名，编号只记是数字。
use super::api::{Api, Res};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// 这些字段是种类、状态，不含私人内容，可以看取值
const KINDS: [&str; 22] = ["type", "msgType", "newMsgCount", "code", "userType", "accountStatus", "authStatus", "vipType", "authenticationTypes", "avatarDetail", "bizType", "resType", "size", "more", "followed", "mutual", "gender", "blacklist", "noticeAccountFlag", "subType", "priority", "status"];

#[derive(Default)]
pub struct Shape(BTreeMap<String, (u32, BTreeSet<String>)>);
impl Shape {
    fn put(&mut self, path: &str, what: String) {
        let e = self.0.entry(path.into()).or_default();
        e.0 += 1;
        if e.1.len() < 12 { e.1.insert(what); }
    }
    pub fn add(&mut self, path: &str, v: &Value) {
        let key = path.rsplit('.').next().unwrap_or("");
        match v {
            Value::Null => self.put(path, "空".into()),
            Value::Bool(b) => self.put(path, b.to_string()),
            Value::Number(n) if KINDS.contains(&key) => self.put(path, format!("={n}")),
            Value::Number(n) => {
                let ms = n.as_u64().is_some_and(|n| (1_300_000_000_000..2_000_000_000_000).contains(&n));
                self.put(path, if ms { "毫秒时间" } else if n.as_u64() == Some(0) { "0" } else { "数字" }.into())
            }
            Value::String(s) => match serde_json::from_str::<Value>(s) {
                Ok(v @ (Value::Object(_) | Value::Array(_))) => { self.put(path, "JSON文字".into()); self.add(&format!("{path}<json>"), &v) }
                _ => {
                    let host = s.split_once("://").map(|(p, r)| format!("{p}://{}", r.split(['/', '?']).next().unwrap_or("")));
                    self.put(path, match (host, s.chars().count()) { (Some(h), _) if !h.contains(char::is_whitespace) && h.len() < 60 => h, (_, 0) => "空文字".into(), (_, 1..=20) => "短文字".into(), (_, 21..=100) => "中文字".into(), _ => "长文字".into() })
                }
            },
            Value::Array(l) => {
                self.put(path, if l.is_empty() { "空列表" } else { "列表" }.into());
                for x in l { self.add(&format!("{path}[]"), x) }
            }
            Value::Object(o) => {
                self.put(path, "对象".into());
                for (k, x) in o {
                    // 用编号当键的不照抄
                    let k = if k.chars().all(|c| c.is_ascii_digit()) { "<编号>" } else { k };
                    self.add(&format!("{path}.{k}"), x)
                }
            }
        }
    }
    pub fn print(&self) {
        for (p, (n, t)) in &self.0 { println!("  {p}  ×{n}  {}", t.iter().cloned().collect::<Vec<_>>().join(" | ")) }
    }
}

/// 对方在不在线，只看结构
pub async fn presence(a: &Api, peer: u64) -> Res<()> {
    let mut s = Shape::default();
    s.add("在线", &a.raw_presence(peer).await?);
    s.print();
    Ok(())
}

/// 对话列表一页，再看几个没有未读的对话（有未读的不打开）
pub async fn dms(a: &Api, open: usize) -> Res<()> {
    let v = a.call("/api/msg/private/users", json!({"offset": 0, "limit": 30, "total": "true"})).await?;
    let mut s = Shape::default();
    s.add("列表", &v);
    s.print();
    let me = a.me;
    let mut read = Shape::default();
    let mut count = vec![];
    let list = v["msgs"].as_array().cloned().unwrap_or_default();
    for m in list.iter().filter(|m| m["newMsgCount"].as_u64() == Some(0)).take(open) {
        let peer = [&m["fromUser"], &m["toUser"]].into_iter().filter_map(|u| u["userId"].as_u64()).find(|u| *u != me);
        let Some(peer) = peer else { continue };
        tokio::time::sleep(std::time::Duration::from_millis(900)).await;
        let h = a.raw_history(peer, 0).await?;
        count.push(h["msgs"].as_array().map_or(0, |l| l.len()));
        read.add("记录", &h);
    }
    println!("  打开了 {} 个对话，条数 {count:?}", count.len());
    read.print();
    Ok(())
}

/// 每个对话是哪种人、最后一条是哪种消息；每种消息带哪些字段、几处文字是否相同。只有种类和数量
pub async fn dm_kinds(a: &Api, open: usize) -> Res<()> {
    let mut rows: BTreeMap<String, u32> = BTreeMap::new();
    let mut kinds: BTreeMap<String, u32> = BTreeMap::new();
    let mut quiet = vec![];
    let mut order = true;
    let mut last = u64::MAX;
    let part = |v: &Value| v.as_str().and_then(|s| serde_json::from_str::<Value>(s).ok()).unwrap_or_else(|| v.clone());
    let note = |m: &Value, mine: bool, kinds: &mut BTreeMap<String, u32>| {
        const KEYS: [&str; 15] = ["song", "album", "playlist", "artist", "program", "mv", "video", "generalMsg", "promotionUrl", "picInfo", "msgVoiceInfo", "voiceVO", "event", "file", "msgRichText"];
        let has: Vec<_> = KEYS.iter().filter(|k| !m[**k].is_null()).copied().collect();
        let g = &m["generalMsg"];
        let s = |v: &Value| v.as_str().unwrap_or("").trim().to_string();
        let msg = s(&m["msg"]);
        let same: Vec<_> = [("title", &g["title"]), ("sub", &g["subTitle"]), ("brief", &g["inboxBriefContent"]), ("notice", &g["noticeMsg"]), ("push", &m["pushMsg"]), ("mtitle", &m["title"])].into_iter().filter(|(_, v)| !s(v).is_empty()).map(|(k, v)| format!("{k}{}", if s(v) == msg { "=" } else if msg.contains(&s(v)) || s(v).contains(&msg) && !msg.is_empty() { "~" } else { "≠" })).collect();
        let len = match msg.chars().count() { 0 => "无字", 1..=60 => "短", 61..=200 => "中", _ => "长" };
        *kinds.entry(format!("type={} {} 我发={mine} 字={len} 换行={} 带链接={} {}", m["type"], has.join("+"), msg.contains('\n'), msg.contains("://"), same.join(" "))).or_default() += 1;
    };
    for page in 0..2 {
        let v = a.call("/api/msg/private/users", json!({"offset": page * 30, "limit": 30, "total": "true"})).await?;
        let l = v["msgs"].as_array().cloned().unwrap_or_default();
        println!("  第 {} 页 {} 个，还有 {}", page + 1, l.len(), v["more"]);
        for m in &l {
            let (from, to) = (&m["fromUser"], &m["toUser"]);
            let mine = from["userId"].as_u64() == Some(a.me);
            let u = if mine { to } else { from };
            let b = part(&m["lastMsg"]);
            let t = m["lastMsgTime"].as_u64().unwrap_or(0);
            order &= t <= last;
            last = t;
            let days = t.abs_diff(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)) / 86_400_000;
            let age = match days { 0 => "今天", 1..=6 => "一周内", 7..=364 => "一年内", _ => "更早" };
            *rows.entry(format!("人类型={} 认证={} 互关={} 关注={} 艺人名={} 备注={} 发送方={} 群发={} 从我发={mine} 时间={age} 未读={}", u["userType"], u["authStatus"], u["mutual"], u["followed"], u["artistName"].is_string(), u["remarkName"].is_string(), m["msgSenderType"], b["nonFansMessage"], m["newMsgCount"].as_u64() > Some(0))).or_default() += 1;
            note(&b, mine, &mut kinds);
            if m["newMsgCount"].as_u64() == Some(0) { quiet.extend(u["userId"].as_u64()) }
        }
        if v["more"].as_bool() != Some(true) { break }
        tokio::time::sleep(std::time::Duration::from_millis(900)).await;
    }
    println!("  按时间从新到旧 {order}");
    for (k, n) in &rows { println!("  {n} 个 {k}") }
    println!("  —— 列表里最后一条");
    for (k, n) in &kinds { println!("  {n} 条 {k}") }
    kinds.clear();
    for peer in quiet.into_iter().take(open) {
        tokio::time::sleep(std::time::Duration::from_millis(900)).await;
        for m in a.raw_history(peer, 0).await?["msgs"].as_array().into_iter().flatten() { note(&part(&m["msg"]), m["fromUser"]["userId"].as_u64() == Some(a.me), &mut kinds) }
    }
    println!("  —— 聊天记录");
    for (k, n) in &kinds { println!("  {n} 条 {k}") }
    Ok(())
}

/// 链接只留协议、域名、路径单词和参数名
fn route(u: &str) -> String {
    let (head, query) = u.split_once('?').unwrap_or((u, ""));
    let head: Vec<_> = head.split('/').map(|s| if s.chars().any(|c| c.is_ascii_digit()) && !s.contains('.') { "<n>" } else { s }).collect();
    let keys: Vec<_> = query.split('&').filter_map(|p| p.split_once('=')).map(|p| p.0).collect();
    format!("{}?{}", head.join("/"), keys.join("&"))
}
pub async fn dm_links(a: &Api, open: usize) -> Res<()> {
    use super::letter::{Slip, To, unwrap_links};
    let (l, next) = a.chats(0).await?;
    let count = |f: &dyn Fn(&super::model::Chat) -> bool| l.iter().filter(|c| f(c)).count();
    println!("  对话 {}，朋友 {}，歌手 {}，官方 {}，有备注 {}，没时间 {}，没摘要 {}，摘要带换行 {}，下一页 {next:?}", l.len(), count(&|c| c.official.is_none()), count(&|c| c.official == Some("歌手")), count(&|c| c.official == Some("官方账号")), count(&|c| c.who != c.nick), count(&|c| c.time == 0), count(&|c| c.last.is_empty() || c.last.starts_with("[暂不")), count(&|c| c.last.contains('\n')));
    let mut ways: BTreeMap<String, u32> = BTreeMap::new();
    let mut turned = false;
    for c in l.iter().filter(|c| c.unread == 0).take(open) {
        tokio::time::sleep(std::time::Duration::from_millis(900)).await;
        let v = a.raw_history(c.uid, 0).await?;
        let ms: Vec<_> = v["msgs"].as_array().into_iter().flatten().map(|m| super::model::Message::parse(m, a.me)).collect();
        println!("  {} 条：分享 {}，卡片 {}，图声 {}，代发 {}，认不出 {}", ms.len(), ms.iter().filter(|m| m.shared.is_some()).count(), ms.iter().filter(|m| m.slip.is_some()).count(), ms.iter().filter(|m| m.media.is_some()).count(), ms.iter().filter(|m| !m.by.is_empty()).count(), ms.iter().filter(|m| m.text.starts_with("[暂不")).count());
        for m in v["msgs"].as_array().into_iter().flatten() {
            let Some((s, _)) = Slip::parse(&m["msg"]) else { continue };
            let body = super::model::inner(&m["msg"]);
            let (g, p) = (&body["generalMsg"], &body["promotionUrl"]);
            let links: Vec<_> = [&g["nativeUrl"], &g["webUrl"], &p["url"]].into_iter().filter_map(|u| u.as_str()).filter(|u| !u.is_empty()).flat_map(unwrap_links).map(|u| route(&u)).collect();
            let to = match s.to { None => "点不开", Some(To::Item(..)) => "程序里", Some(To::Room(_)) => "房间", Some(To::Web(_)) => "浏览器" };
            *ways.entry(format!("{to} 封面={} 说明={} {}", !s.cover.is_empty(), !s.note.is_empty(), links.join("  >  "))).or_default() += 1;
        }
        if !turned && v["more"].as_bool() == Some(true) {
            turned = true;
            let first = ms.iter().map(|m| m.time).min().unwrap_or(0);
            tokio::time::sleep(std::time::Duration::from_millis(900)).await;
            let (old, more) = a.history(c.uid, first).await?;
            println!("  往前翻：{} 条，都更早 {}，和前一页重复 {}，还有 {more}", old.len(), old.iter().all(|m| m.time <= first), old.iter().filter(|o| ms.iter().any(|m| m.id == o.id)).count());
        }
    }
    for (k, n) in ways { println!("  {n} 条 {k}") }
    Ok(())
}
/// 只读：关注名单能不能翻完，认证号认不认得出。只报个数
pub async fn follows(a: &Api) -> Res<()> {
    let (mut at, mut all, mut pages) = (Some(0), vec![], 0);
    while let Some(from) = at.filter(|_| pages < 8) {
        let (l, next) = a.crowd(a.me, false, from).await?;
        pages += 1;
        println!("  第 {pages} 页 {} 人", l.len());
        all.extend(l);
        at = next;
        tokio::time::sleep(std::time::Duration::from_millis(900)).await
    }
    let one: BTreeSet<_> = all.iter().map(|f| f.uid).collect();
    println!("共 {} 人，不重复 {}，互相关注 {}，歌手和官方 {}，还有下一页 {}", all.len(), one.len(), all.iter().filter(|f| f.fan).count(), all.iter().filter(|f| f.official).count(), at.is_some());
    Ok(())
}
/// 多人一起听的邀请卡片长什么样：固定的话照写，编号、名字、头像都遮掉
pub async fn dm_invites(a: &Api, open: usize) -> Res<()> {
    use super::letter::{Slip, To, unwrap_links};
    // 同一处文字每张都一样，才当作模板写出来
    let mut words: BTreeMap<String, BTreeMap<String, u32>> = BTreeMap::new();
    let (mut n, mut mine) = (0, 0);
    let mut shape = Shape::default();
    let mut links = BTreeSet::new();
    let (l, _) = a.chats(0).await?;
    for c in l.iter().filter(|c| c.unread == 0 && c.official.is_none()).take(open) {
        tokio::time::sleep(std::time::Duration::from_millis(900)).await;
        for m in a.raw_history(c.uid, 0).await?["msgs"].as_array().into_iter().flatten() {
            if !matches!(Slip::parse(&m["msg"]), Some((Slip { to: Some(To::Room(_)), .. }, _))) { continue }
            let body = super::model::inner(&m["msg"]);
            n += 1;
            mine += (m["fromUser"]["userId"].as_u64() == Some(a.me)) as u32;
            shape.add("卡片", &body);
            for (at, v) in [("msg", &body["msg"]), ("pushMsg", &body["pushMsg"]), ("title", &body["generalMsg"]["title"]), ("subTitle", &body["generalMsg"]["subTitle"]), ("noticeMsg", &body["generalMsg"]["noticeMsg"]), ("inboxBriefContent", &body["generalMsg"]["inboxBriefContent"]), ("bizChannel", &body["bizChannel"]), ("appName", &body["invokeOperationMap"]["appName"]), ("functionName", &body["invokeOperationMap"]["functionName"]), ("invokeOperation", &body["invokeOperationMap"]["invokeOperation"])] {
                if let Some(s) = v.as_str() { *words.entry(at.into()).or_default().entry(s.into()).or_default() += 1 }
            }
            for u in body["generalMsg"]["nativeUrl"].as_str().into_iter().flat_map(unwrap_links) { links.insert(route(&u)); }
        }
    }
    println!("  邀请卡片 {n} 张，自己发的 {mine}");
    shape.print();
    for (k, v) in words {
        match v.iter().next() {
            Some((s, _)) if v.len() == 1 && n >= 3 => println!("  {k} 每张都是：{s}"),
            _ => println!("  {k} 有 {} 种写法，不列出", v.len()),
        }
    }
    for l in links { println!("  链接 {l}") }
    Ok(())
}

/// 会真发一张邀请卡片，要先经用户同意。b 建私密房邀请 a，只发一次，从 b 自己的记录里核对，最后退房
pub async fn invite_once(b: &Api, to: u64) {
    let nap = |ms| tokio::time::sleep(std::time::Duration::from_millis(ms));
    match b.room().await {
        Ok(None) => {}
        Ok(Some(_)) => return println!("STOP b 已经在房间里"),
        Err(e) => return println!("STOP {e}"),
    }
    let seen = |v: &Value| v["msgs"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_u64()).collect::<BTreeSet<_>>();
    let before = match b.raw_history(to, 0).await { Ok(v) => seen(&v), Err(e) => return println!("STOP {e}") };
    nap(800).await;
    let room = match b.create_room(442682, true).await { Ok(r) => r, Err(e) => return println!("STOP 建房 {e}") };
    println!("已建房，私密 {}", room.private);
    nap(1200).await;
    let sent = b.call("/api/listen/together/multi/invite", json!({"roomId": room.id, "groupIds": "[]", "inviteUids": format!("[{to}]")})).await;
    match &sent {
        Ok(v) => { let mut s = Shape::default(); s.add("返回", v); s.print() }
        Err(e) => println!("发送失败 {e:?}"),
    }
    for _ in 0..3 {
        nap(1500).await;
        let Ok(v) = b.raw_history(to, 0).await else { println!("记录没取到"); break };
        let new: Vec<_> = v["msgs"].as_array().into_iter().flatten().filter(|m| m["id"].as_u64().is_some_and(|i| !before.contains(&i))).collect();
        for m in &new {
            let slip = super::letter::Slip::parse(&m["msg"]).map(|s| s.0);
            let same = matches!(slip.as_ref().and_then(|s| s.to.as_ref()), Some(super::letter::To::Room(u)) if *u == room.invite_url(b.me));
            println!("新消息：b 发的 {}，卡片标题 {:?}，指向这间房且邀请人是 b {same}", m["fromUser"]["userId"].as_u64() == Some(b.me), slip.map(|s| s.title));
        }
        if !new.is_empty() { break }
        println!("还没看到");
    }
    println!("退房 {:?}", b.leave_room(&room.id).await.map(drop));
    nap(800).await;
    println!("已不在房间 {:?}", b.room().await.map(|r| r.is_none()));
}

/// 音源地址里带的响度数据，一次请求问几首
pub async fn gains(a: &Api, ids: &[u64], level: &str) {
    let v = a.call_by(ncm_api_rs::CryptoType::Xeapi, "/api/song/enhance/player/url/v1", serde_json::json!({"ids": format!("{ids:?}"), "level": level, "encodeType": "flac"})).await;
    match v {
        Ok(v) => for d in v["data"].as_array().into_iter().flatten() {
            println!("  {} {} gain {} peak {} closedGain {} closedPeak {} br {} 有地址 {}", d["id"], d["level"], d["gain"], d["peak"], d["closedGain"], d["closedPeak"], d["br"], d["url"].is_string())
        },
        Err(e) => println!("FAIL {e}"),
    }
}
