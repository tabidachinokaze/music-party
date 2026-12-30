//! 房间实时消息：连云信聊天室，只收不发。推送只当作“该查一下了”的信号，状态仍以业务接口为准。

use crate::core::tongue::tr;
use crate::tf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::time::{Instant, sleep, timeout, timeout_at};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio_tungstenite::{connect_async, tungstenite::Message};

use super::api::{Api, Error, http_text, runtime};

/// 官方客户端聊天室所用的公开应用标识
const APP_KEY: &str = "3a6a3e48f6854dfa4e4464f3bdaec3b4";
const FALLBACK: &str = "chatwl01.yunxinfw.com:443";
const WAIT: Duration = Duration::from_secs(10);
const BEAT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq)]
pub enum Live {
    /// 已接上，此后的变化会推送
    On,
    /// 断开，正在重连；期间靠定时查询
    Off(String),
    /// 业务推送：类型与内容
    Push(i64, Value),
    /// 普通聊天消息
    Talk,
}

/// 在后台接收，结果从通道取；丢掉返回值就断开。
pub struct Feed<T> {
    pub rx: UnboundedReceiver<T>,
    pub(super) job: tokio::task::JoinHandle<()>,
}
impl<T> Drop for Feed<T> {
    fn drop(&mut self) {
        self.job.abort()
    }
}
pub fn feed(api: Api, chat_id: String) -> Feed<Live> {
    let (tx, rx) = unbounded_channel();
    Feed { rx, job: runtime().spawn(async move { watch(&api, &chat_id, |l| tx.send(l).is_ok()).await }) }
}

pub(super) enum End {
    /// 可以重连
    Lost(String),
    /// 被服务器拒绝或顶下线，不再重连，以免互相顶
    Stop(String),
}

/// 一直接收，直到 `each` 返回 false，或服务器不让连。
pub async fn watch(api: &Api, chat_id: &str, mut each: impl FnMut(Live) -> bool) {
    let mut wait = 2;
    loop {
        let mut on = false;
        let end = once(api, chat_id, &mut |l| {
            on |= l == Live::On;
            each(l)
        })
        .await;
        let why = match end {
            Ok(()) => return,
            Err(End::Stop(why)) => {
                each(Live::Off(why));
                return;
            }
            Err(End::Lost(why)) => why,
        };
        if !each(Live::Off(why)) {
            return;
        }
        if on {
            wait = 2
        }
        sleep(Duration::from_secs(wait)).await;
        wait = (wait * 2).min(60)
    }
}

async fn once(api: &Api, chat_id: &str, each: &mut impl FnMut(Live) -> bool) -> Result<(), End> {
    let lost = |s: &str| End::Lost(s.into());
    let (account, token) = api.live_token(chat_id).await.map_err(|e| match e {
        // 登录失效或被明确拒绝才停；暂停请求期间只是等着，不会真的发请求
        e @ (Error::Login | Error::Denied(_)) => End::Stop(e.to_string()),
        e => End::Lost(e.to_string()),
    })?;
    let host = http_text(&format!("https://lbs.netease.im/lbs/webconf.jsp?appkey={APP_KEY}")).await.ok().and_then(|t| address(&t)).unwrap_or(FALLBACK.into());
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let hello = http_text(&format!("https://{host}/socket.io/1/?t={ms}")).await.map_err(|e| End::Lost(tf!("握手失败：{}", e)))?;
    let id = hello.split(':').next().filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))).ok_or(lost(tr("握手内容无法识别")))?;
    let (mut ws, _) = timeout(WAIT, connect_async(format!("wss://{host}/socket.io/1/websocket/{id}"))).await.map_err(|_| lost(tr("连接超时")))?.map_err(|_| lost(tr("连接失败")))?;

    let mut on = false;
    let mut beat = Instant::now() + BEAT;
    let mut heard = Instant::now();
    loop {
        let text = match timeout_at(beat, ws.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => t,
            Ok(Some(Ok(Message::Close(_)) | Err(_)) | None) => return Err(lost(tr("连接断开"))),
            Ok(Some(Ok(_))) => continue,
            Err(_) => {
                beat += BEAT;
                if !on || heard.elapsed() > BEAT * 5 / 2 {
                    return Err(lost(tr("没有回应")));
                }
                ws.send(Message::text(format!("3:::{}", json!({"SID": 1, "CID": 2, "SER": 0})))).await.map_err(|_| lost(tr("连接断开")))?;
                continue;
            }
        };
        heard = Instant::now();
        match text.split(':').next() {
            Some("1") => ws.send(Message::text(format!("3:::{}", login(&account, &token, chat_id)))).await.map_err(|_| lost(tr("连接断开")))?,
            Some("2") => ws.send(Message::text("2::")).await.map_err(|_| lost(tr("连接断开")))?,
            Some("0" | "7") => return Err(lost(tr("连接断开"))),
            Some("3") => {
                let Some(v) = text.splitn(4, ':').nth(3).and_then(|t| serde_json::from_str::<Value>(t).ok()).map(unwrap) else { continue };
                let live = match (v["sid"].as_i64(), v["cid"].as_i64()) {
                    (Some(13), Some(2)) if v["code"] == 200 => {
                        on = true;
                        Live::On
                    }
                    (Some(13), Some(2)) => return Err(End::Stop(tf!("聊天室拒绝连接（{}）", v["code"]))),
                    (Some(13), Some(3)) => return Err(End::Stop(tf!("聊天室连接已被移出（{}）", v["r"][0]))),
                    (Some(13), Some(7)) => push(&v["r"][0]),
                    _ => continue,
                };
                if !each(live) {
                    let _ = ws.close(None).await;
                    return Ok(());
                }
            }
            _ => {}
        }
    }
}

fn address(text: &str) -> Option<String> {
    let v: Value = serde_json::from_str(text).ok()?;
    let good = |s: &&str| s.starts_with("chatwl") && s.split(':').next().is_some_and(|h| h.ends_with(".com") && h.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)));
    v["common"]["link"].as_array()?.iter().filter_map(Value::as_str).find(good).map(Into::into)
}

/// 字段编号取自官方网页 SDK
fn login(account: &str, token: &str, chat_id: &str) -> Value {
    let session = format!("{:032x}", rand::random::<u128>());
    let device = format!("{:032x}", rand::random::<u128>());
    let room = json!({"1": APP_KEY, "2": account, "3": device, "5": chat_id, "8": 0, "20": "music-party", "21": " ", "26": session});
    let im = json!({"3": 16, "4": "Windows", "6": "92119", "8": 1, "9": 1, "13": device, "18": APP_KEY, "19": account, "24": "music-party", "26": session, "38": "", "41": 0, "42": "", "44": "NodeJs", "112": 0, "1000": token});
    json!({"SID": 13, "CID": 2, "SER": 1, "Q": [{"t": "Byte", "v": 1}, {"t": "Property", "v": room}, {"t": "Property", "v": im}]})
}

/// 服务器主动通知（sid 4）外面多一层，里面才是真正的编号与内容
fn unwrap(v: Value) -> Value {
    let (head, body) = (&v["r"][1]["headerPacket"], &v["r"][1]["body"]);
    if v["sid"] == 4 && head.is_object() { json!({"sid": head["sid"], "cid": head["cid"], "code": v["code"], "r": body}) } else { v }
}

/// 对象可能又包了一层 JSON 字符串
fn open(v: &Value) -> Value {
    v.as_str().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_else(|| v.clone())
}

fn push(msg: &Value) -> Live {
    let custom = open(&msg["4"]);
    let ext = match open(&custom["serverExt"]) {
        Value::Null => open(&open(&custom["remoteExtension"])["serverExt"]),
        v => v,
    };
    match ext["type"].as_i64().or_else(|| ext["type"].as_str()?.parse().ok()) {
        Some(kind) => {
            #[cfg_attr(not(feature = "shot"), allow(unused_mut))]
            let mut v = open(&ext["content"]);
            #[cfg(feature = "shot")]
            super::mask::json(&mut v);
            Live::Push(kind, v)
        }
        None => Live::Talk,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pushes() {
        let want = Live::Push(30005, json!({"onlineNums": 2}));
        assert_eq!(push(&json!({"4": r#"{"serverExt":{"type":30005,"content":{"onlineNums":2}}}"#})), want);
        assert_eq!(push(&json!({"4": {"remoteExtension": r#"{"serverExt":"{\"type\":\"30005\",\"content\":\"{\\\"onlineNums\\\":2}\"}"}"#}})), want);
        assert_eq!(push(&json!({"3": "你好"})), Live::Talk);
        assert_eq!(push(&json!({"4": "不是 JSON"})), Live::Talk);
    }

    #[test]
    fn unwraps_notices() {
        let v = unwrap(json!({"sid": 4, "cid": 10, "code": 200, "r": [1, {"headerPacket": {"sid": 13, "cid": 7}, "body": [{"4": "x"}]}]}));
        assert_eq!((&v["sid"], &v["cid"], &v["r"][0]["4"]), (&json!(13), &json!(7), &json!("x")));
        let plain = json!({"sid": 13, "cid": 2, "code": 200, "r": []});
        assert_eq!(unwrap(plain.clone()), plain);
    }

    #[test]
    fn picks_only_chat_addresses() {
        assert_eq!(address(r#"{"common":{"link":["weblink01.netease.im:443","chatwl01.yunxinfw.com:443"]}}"#).as_deref(), Some("chatwl01.yunxinfw.com:443"));
        assert_eq!(address(r#"{"common":{"link":["chatwl.x/evil.com"]}}"#), None);
        assert_eq!(address("x"), None);
    }
}
