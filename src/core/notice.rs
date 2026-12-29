//! 私信实时通知：连网易云的通知服务，只收不发。通知只当作“该查一下私信了”的信号，内容以私信接口为准。
//! 凭据来自当前登录，只在内存里用。帧格式参照用户的 Electron 版。
use std::{io::Read, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};
use num_bigint::BigUint;
use serde_json::Value;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::mpsc::unbounded_channel,
    time::{Instant, sleep, timeout, timeout_at},
};

use super::{
    api::{Api, Error, runtime},
    live::{End, Feed},
    model::num,
};

const HOST: &str = "link-music-main.netease.im:8080";
/// 官方客户端公开的应用标识与服务公钥
const APP_KEY: &str = "688ebe2a6a7da3d1125936d9ee8b0966";
const PUBLIC: &str = "MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQCBxLuL8+xpQSddSnSvPkvNOHdcr5Euqw+kkOSzO/buDMheCfFILRC/v5+nv8BsL7/YZWVpDA8sIBTxfNRqSCu0uLjlbJqT/sMnPT1xxdQrkb1HSnuSyTbZbqaInQ13tBE2SfcAhsQZJJ1hKQSE2QyKOMxQPhP583qcsIhDbdExvwIDAQAB";
const BIZ: &str = "music_communication_realtime_msg_notice";
const LIMIT: usize = 1 << 20;
const WAIT: Duration = Duration::from_secs(12);
const BEAT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    /// 已接上
    On,
    /// 断开；期间靠定时查询
    Off(String),
    /// 与这个人的私信有变化
    News(u64),
}

pub fn feed(api: Api) -> Feed<Notice> {
    let (tx, rx) = unbounded_channel();
    let job = runtime().spawn(async move {
        let mut wait = 5;
        loop {
            let mut on = false;
            let end = once(&api, &mut |n| {
                on |= n == Notice::On;
                tx.send(n).is_ok()
            })
            .await;
            let (why, stop) = match end {
                Ok(()) => return,
                Err(End::Stop(w)) => (w, true),
                Err(End::Lost(w)) => (w, false),
            };
            if tx.send(Notice::Off(why)).is_err() || stop {
                return;
            }
            if on {
                wait = 5
            }
            sleep(Duration::from_secs(wait)).await;
            wait = (wait * 2).min(300)
        }
    });
    Feed { rx, job }
}

fn lost(s: &str) -> End {
    End::Lost(s.into())
}

async fn once(api: &Api, each: &mut impl FnMut(Notice) -> bool) -> Result<(), End> {
    let (account, token) = api.notice_token().await.map_err(|e| match e {
        e @ (Error::Login | Error::Denied(_)) => End::Stop(e.to_string()),
        e => End::Lost(e.to_string()),
    })?;
    let mut tcp = timeout(WAIT, TcpStream::connect(HOST)).await.map_err(|_| lost("连接超时"))?.map_err(|_| lost("连接失败"))?;
    let key: [u8; 16] = rand::random();
    let (mut seal, mut open) = (Rc4::new(&key), Rc4::new(&key));
    let session = format!("{:032x}", rand::random::<u128>());
    let login = frame(2, 2, 2, &props(&[(3, b"64"), (6, b"6"), (8, b"0"), (9, b"1"), (18, APP_KEY.as_bytes()), (19, account.to_lowercase().as_bytes()), (25, b"music-party"), (26, session.as_bytes()), (1000, token.as_bytes())]));
    let mut hello = props(&[(0, b"6"), (1, b"0"), (2, b"0"), (3, b"1"), (4, b"1"), (7, b"0"), (8, APP_KEY.as_bytes())]);
    let secret = [props(&[(0, &key)]), login.clone()].concat();
    secret.chunks(117).for_each(|c| hello.extend(rsa(c)));
    let gone = |_| lost("连接断开");
    tcp.write_all(&frame(1, 5, 1, &hello)).await.map_err(gone)?;

    let mut login = Some(login);
    let (mut on, mut serial) = (false, 2u16);
    let (start, mut heard, mut beat) = (Instant::now(), Instant::now(), Instant::now() + BEAT);
    let (mut buf, mut part) = (Vec::new(), vec![0u8; 16 << 10]);
    loop {
        let n = match timeout_at(beat, tcp.read(&mut part)).await {
            Ok(Ok(0) | Err(_)) => return Err(lost("连接断开")),
            Ok(Ok(n)) => n,
            Err(_) => {
                beat += BEAT;
                if (!on && start.elapsed() > WAIT) || heard.elapsed() > BEAT * 9 / 2 {
                    return Err(lost("没有回应"));
                }
                if on {
                    serial = serial % 998 + 1;
                    let mut f = frame(1, 2, serial, &[]);
                    seal.apply(&mut f);
                    tcp.write_all(&f).await.map_err(gone)?;
                }
                continue;
            }
        };
        heard = Instant::now();
        open.apply(&mut part[..n]);
        buf.extend_from_slice(&part[..n]);
        while let Some(f) = take_frame(&mut buf).ok_or(lost("通知内容无法识别"))? {
            let mut p = Packet::read(&f).ok_or(lost("通知内容无法识别"))?;
            // 投递信封：需要的先回执，再看里面
            for _ in 0..3 {
                if !(on && p.svc == 4 && matches!(p.cmd, 1 | 2 | 10 | 11)) {
                    break;
                }
                let Some((ack, inner)) = envelope(&p) else { break };
                if let Some(ack) = ack {
                    serial = serial % 998 + 1;
                    let mut f = frame(4, 3, serial, &ack);
                    seal.apply(&mut f);
                    tcp.write_all(&f).await.map_err(gone)?;
                }
                p = inner
            }
            let news = match (p.svc, p.cmd) {
                (1, 5) => {
                    let Some(mut l) = login.take().filter(|_| p.status == 200) else { return Err(End::Lost(format!("握手失败（{}）", p.status))) };
                    seal.apply(&mut l);
                    tcp.write_all(&l).await.map_err(gone)?;
                    continue;
                }
                (2, 2) if p.status == 200 => {
                    on = true;
                    Notice::On
                }
                (2, 2) => return Err(End::Stop(format!("通知服务拒绝登录（{}）", p.status))),
                (2, 5) => return Err(End::Stop("同一账号在别处接收通知".into())),
                (7, 3) => match read_props(&p.body).and_then(|f| f.into_iter().find(|f| f.0 == 5)).and_then(|f| private(&f.1, api.me)) {
                    Some(peer) => Notice::News(peer),
                    None => continue,
                },
                _ => continue,
            };
            if !each(news) {
                return Ok(());
            }
        }
    }
}

/// 只认私信通知，返回对方的 uid；别的业务和看不懂的一律忽略
fn private(text: &[u8], me: u64) -> Option<u64> {
    let parse = |v: &Value| v.as_str().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_else(|| v.clone());
    let v: Value = serde_json::from_slice(text).ok()?;
    if !matches!(num(&v["msgType"]), 132 | 133) || v["bizType"] != BIZ {
        return None;
    }
    let packed = STANDARD.decode(parse(&v["serverExt"])["data"].as_str()?.split_whitespace().collect::<String>()).ok()?;
    let mut raw = Vec::new();
    flate2::read::GzDecoder::new(&packed[..]).take(LIMIT as u64).read_to_end(&mut raw).ok()?;
    let d: Value = serde_json::from_slice(&raw).ok()?;
    let aimed = parse(&d["targetUserList"]).as_array().is_none_or(|l| l.is_empty() || l.iter().any(|u| num(u) == me));
    let peer = num(&d["channelId"]);
    (d["scene"] == 1 && aimed && peer != 0 && peer != me).then_some(peer)
}

// —— 帧格式 ——

fn varint(mut n: usize) -> Vec<u8> {
    let mut out = vec![];
    loop {
        let b = (n & 127) as u8;
        n >>= 7;
        out.push(if n > 0 { b | 128 } else { b });
        if n == 0 {
            return out;
        }
    }
}
/// 读出数值和之后的位置
fn read_varint(b: &[u8], at: usize) -> Option<(usize, usize)> {
    let mut n = 0;
    for i in 0..4 {
        let x = *b.get(at + i)? as usize;
        n |= (x & 127) << (7 * i);
        if x & 128 == 0 {
            return Some((n, at + i + 1));
        }
    }
    None
}
fn props(f: &[(usize, &[u8])]) -> Vec<u8> {
    let mut out = varint(f.len());
    for (k, v) in f {
        out.extend(varint(*k));
        out.extend(varint(v.len()));
        out.extend_from_slice(v)
    }
    out
}
fn read_props(b: &[u8]) -> Option<Vec<(usize, Vec<u8>)>> {
    let (n, mut at) = read_varint(b, 0)?;
    let mut out = vec![];
    for _ in 0..n.min(256) {
        let (k, i) = read_varint(b, at)?;
        let (len, i) = read_varint(b, i)?;
        out.push((k, b.get(i..i + len)?.to_vec()));
        at = i + len
    }
    Some(out)
}
fn frame(svc: u8, cmd: u8, serial: u16, body: &[u8]) -> Vec<u8> {
    let mut out = varint(5 + body.len());
    out.extend([svc, cmd, serial as u8, (serial >> 8) as u8, 0]);
    out.extend_from_slice(body);
    out
}
/// 取出一个完整的帧。外层 None 表示内容坏了，内层 None 表示还没收全
fn take_frame(buf: &mut Vec<u8>) -> Option<Option<Vec<u8>>> {
    let Some((size, at)) = read_varint(buf, 0) else { return (buf.len() < 4).then_some(None) };
    if !(5..=LIMIT).contains(&size) {
        return None;
    }
    if buf.len() < at + size {
        return Some(None);
    }
    let rest = buf.split_off(at + size);
    let f = std::mem::replace(buf, rest);
    Some(Some(f[at..].to_vec()))
}
struct Packet {
    svc: u8,
    cmd: u8,
    status: u16,
    body: Vec<u8>,
}
impl Packet {
    fn read(b: &[u8]) -> Option<Self> {
        let flags = *b.get(4)?;
        let (status, at) = if flags & 2 > 0 { (u16::from_le_bytes([*b.get(5)?, *b.get(6)?]), 7) } else { (200, 5) };
        let mut body = b.get(at..)?.to_vec();
        if flags & 1 > 0 {
            let mut raw = Vec::new();
            flate2::read::ZlibDecoder::new(body.get(4..)?).take(LIMIT as u64).read_to_end(&mut raw).ok()?;
            body = raw
        }
        Some(Self { svc: b[0], cmd: b[1], status, body })
    }
}
/// 信封：8 字节投递编号，后面是里层的帧。只有正数编号需要回执。
fn envelope(p: &Packet) -> Option<(Option<Vec<u8>>, Packet)> {
    let b = &p.body;
    let id = i64::from_le_bytes(b.get(..8)?.try_into().ok()?);
    let (_, at) = read_varint(b, 8)?;
    let inner = Packet::read(b.get(at..)?)?;
    let head = at + if b[at + 4] & 2 > 0 { 7 } else { 5 };
    let ack = (id > 0 && (inner.svc, inner.cmd) == (7, 3)).then(|| {
        let mut a = b[..head].to_vec();
        a[at + 2] = if p.cmd == 2 { 0 } else { 1 };
        a[at + 3] = 0;
        a
    });
    Some((ack, inner))
}

/// 这项服务规定的流加密
struct Rc4 {
    s: [u8; 256],
    i: u8,
    j: u8,
}
impl Rc4 {
    fn new(key: &[u8]) -> Self {
        let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
        let mut j = 0u8;
        for i in 0..256 {
            j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
            s.swap(i, j as usize)
        }
        Self { s, i: 0, j: 0 }
    }
    fn apply(&mut self, data: &mut [u8]) {
        for b in data {
            self.i = self.i.wrapping_add(1);
            self.j = self.j.wrapping_add(self.s[self.i as usize]);
            self.s.swap(self.i as usize, self.j as usize);
            *b ^= self.s[self.s[self.i as usize].wrapping_add(self.s[self.j as usize]) as usize]
        }
    }
}
/// 用服务公钥加密一段（PKCS#1 v1.5），最多 117 字节
fn rsa(m: &[u8]) -> Vec<u8> {
    let der = STANDARD.decode(PUBLIC).expect("公钥是固定的");
    let n = BigUint::from_bytes_be(&der[der.len() - 133..der.len() - 5]);
    let mut b = vec![0, 2];
    b.extend((0..125 - m.len()).map(|_| rand::random::<u8>() % 255 + 1));
    b.push(0);
    b.extend_from_slice(m);
    let out = BigUint::from_bytes_be(&b).modpow(&BigUint::from(65537u32), &n).to_bytes_be();
    [vec![0; 128 - out.len()], out].concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    #[test]
    fn frames_round_trip() {
        let body = props(&[(0, b"x"), (1000, &[7; 300])]);
        let mut buf = frame(7, 3, 513, &body);
        let whole = buf.clone();
        let tail = buf.split_off(40);
        assert_eq!(take_frame(&mut buf), Some(None));
        buf.extend(tail);
        buf.extend(&whole[..3]);
        let f = take_frame(&mut buf).unwrap().unwrap();
        assert_eq!(buf, whole[..3]);
        let p = Packet::read(&f).unwrap();
        assert_eq!((p.svc, p.cmd, p.status), (7, 3, 200));
        assert_eq!(read_props(&p.body).unwrap()[1], (1000, vec![7; 300]));
        assert_eq!(take_frame(&mut vec![1, 0, 0]), None);
        assert_eq!(read_props(&[2, 0, 9, 1]), None);
    }

    #[test]
    fn envelopes_and_acks() {
        let inner = frame(7, 3, 9, &props(&[(5, b"{}")]));
        let wrap = |id: i64, cmd| Packet { svc: 4, cmd, status: 200, body: [id.to_le_bytes().to_vec(), inner.clone()].concat() };
        let (ack, p) = envelope(&wrap(5, 1)).unwrap();
        assert_eq!((p.svc, p.cmd), (7, 3));
        let ack = ack.unwrap();
        assert_eq!((ack.len(), &ack[9..14]), (14, &[7, 3, 1, 0, 0][..]));
        assert_eq!(envelope(&wrap(5, 2)).unwrap().0.unwrap()[11], 0);
        assert!(envelope(&wrap(0, 1)).unwrap().0.is_none());
    }

    #[test]
    fn known_cipher() {
        let mut b = *b"Plaintext";
        Rc4::new(b"Key").apply(&mut b);
        assert_eq!(b, [0xBB, 0xF3, 0x16, 0xE8, 0xD9, 0x40, 0xAF, 0x0A, 0xD3]);
        assert_eq!(rsa(&[1; 117]).len(), 128);
    }

    #[test]
    fn only_private_notices() {
        let make = |biz: &str, inner: Value| {
            let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
            z.write_all(inner.to_string().as_bytes()).unwrap();
            json!({"msgType": 133, "bizType": biz, "serverExt": json!({"data": STANDARD.encode(z.finish().unwrap())}).to_string()}).to_string().into_bytes()
        };
        let d = |to: &str| json!({"scene": 1, "channelId": "1102", "targetUserList": to});
        assert_eq!(private(&make(BIZ, d("[\"1101\"]")), 1101), Some(1102));
        assert_eq!(private(&make(BIZ, d("")), 1101), Some(1102));
        assert_eq!(private(&make(BIZ, d("[\"9\"]")), 1101), None);
        assert_eq!(private(&make("other", d("")), 1101), None);
        assert_eq!(private(b"x", 1101), None);
    }
}
