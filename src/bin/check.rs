//! 接口自检。`room` 只用 b 号建私密房，测推歌、切歌和进度跟随后退房；`url` 只取一首歌的音源（一次接口请求）；默认只读跑全部；`write` 只用没有房间的账号建一间私密房，测完立刻退出。
use music_party::core::{account, api::*, audio::Audio, room::Timeline};
use std::time::{Duration, Instant};

fn say<T>(name: &str, r: &Res<T>, f: impl Fn(&T) -> String) -> bool {
    match r {
        Ok(v) => println!("PASS {name} {}", f(v)),
        Err(e) => println!("FAIL {name} {e}"),
    }
    r.is_ok()
}

/// 取音源、下载、解码一首歌
async fn source(a: &Api, id: u64) {
    let url = a.song_url(id, "standard").await;
    if !say("音源", &url, |_| "有".into()) {
        return;
    }
    let f = audio(id, "standard", url.unwrap()).await;
    say("音频下载", &f, |p| format!("{} 字节", std::fs::metadata(p).map_or(0, |m| m.len())));
    if let Ok(p) = f {
        let ok = std::fs::File::open(p).ok().and_then(|f| rodio::Decoder::try_from(f).ok()).map(|d| d.take(44100).count());
        println!("{} 音频解码 {ok:?}", if ok == Some(44100) { "PASS" } else { "FAIL" });
    }
}

async fn nap(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await
}

/// b 号建私密房 → 测试 → 退房。中途出错也会退房；风险提示会让程序停发一切请求，此时如实报告。
async fn sync(b: &Api) {
    match b.room().await {
        Ok(None) => println!("PASS b 不在任何房间"),
        Ok(Some(_)) => return println!("STOP b 已在房间里，不动它"),
        Err(e) => return println!("STOP {e}"),
    }
    let made = b.create_room(442682, true).await;
    if !say("建房", &made, |r| format!("私密 {}，在线 {}，有时间线 {}", r.private, r.online, r.now.is_some())) {
        return;
    }
    let room = made.unwrap();
    if let Err(e) = steps(b, &room.id, &room.chat_id, room.now).await {
        println!("STOP {e}");
    }
    nap(500).await;
    say("退房", &b.leave_room(&room.id).await, |_| "成功".into());
    nap(800).await;
    say("已离开", &b.room().await, |r| r.is_none().to_string());
}

/// 照界面的做法出声（音量为 0），返回开始播放所需毫秒数并打印与房间的差
async fn follow(b: &Api, audio: &Audio, t: &Timeline) -> Res<()> {
    let from = Instant::now();
    let url = b.song_url(t.song_id, "standard").await?;
    let got = from.elapsed().as_millis();
    let file = music_party::core::api::audio(t.song_id, "standard", url).await?;
    audio.load(file, t.position(Instant::now()), true);
    println!("     取音源 {got} 毫秒，到开始放共 {} 毫秒", from.elapsed().as_millis());
    let mut diffs = vec![];
    for _ in 0..8 {
        nap(1000).await;
        diffs.push(audio.position() as i64 - t.position(Instant::now()) as i64);
    }
    println!("{} 出声与房间的差（毫秒）{diffs:?}", if !audio.failed() && diffs.iter().all(|d| d.abs() < 1000) { "PASS" } else { "FAIL" });
    Ok(())
}

async fn steps(b: &Api, id: &str, chat: &str, now: Option<Timeline>) -> Res<()> {
    let audio = Audio::new(false);
    audio.volume(0.);
    let beat = async || b.heartbeat(id).await?.and_then(|h| h.0).ok_or(Error::Unknown("心跳里没有时间线".into()));
    let one = match now { Some(t) => t, None => beat().await? };
    println!("     第一首 {} 位置 {} / {}", one.song_id, one.position(Instant::now()), one.total_ms);
    follow(b, &audio, &one).await?;
    let again = beat().await?;
    let t = Instant::now();
    println!("     房间时间线再次读取，与推算相差 {} 毫秒，同一首 {}", again.position(t) as i64 - one.position(t) as i64, again.biz_id == one.biz_id);
    say("推歌", &b.operate(id, Op::Push, 442760, 0).await, |m| m.clone());
    nap(800).await;
    let q = b.queue(id).await?;
    println!("{} 待播里有推的歌，共 {} 首", if q.iter().any(|p| p.song_id == 442760) { "PASS" } else { "FAIL" }, q.len());
    say("聊天", &b.say(id, chat, "测试").await, |_| "已发送".into());
    let from = Instant::now();
    if !say("切歌", &b.operate(id, Op::Skip, one.song_id, again.biz_id).await, |m| m.clone()) {
        return Ok(());
    }
    for _ in 0..6 {
        nap(1500).await;
        let t = beat().await?;
        if t.biz_id != one.biz_id {
            println!("PASS 切到 {}，{} 毫秒后读到，版本变大 {}", t.song_id, from.elapsed().as_millis(), t.version > one.version);
            return follow(b, &audio, &t).await;
        }
    }
    println!("FAIL 9 秒内没有换歌");
    Ok(())
}

fn main() {
    let write = std::env::args().any(|a| a == "write");
    runtime().block_on(async {
        let gap = || tokio::time::sleep(Duration::from_millis(900));
        let accounts = account::list();
        println!("账号 {} 个", accounts.len());
        if std::env::args().any(|a| a == "room") {
            let Some((_, b)) = accounts.iter().find(|a| a.0 == "b") else { return println!("没有 b 号") };
            return sync(&Api::new(Some(b))).await;
        }
        let Some((_, first)) = accounts.first() else { return };
        let a = Api::new(Some(first));
        if std::env::args().any(|a| a == "url") {
            return source(&a, 442682).await;
        }
        say("账号", &a.account().await, |x| format!("uid 一致 {}", x.0 == a.me));
        gap().await;
        let daily = a.daily().await;
        say("每日推荐", &daily, |s| format!("{} 首，可播 {}", s.len(), s.iter().filter(|s| !s.dead).count()));
        gap().await;
        say("推荐歌单", &a.recommended().await, |s| s.len().to_string());
        say("榜单", &a.toplists().await, |s| s.len().to_string());
        gap().await;
        let mine = a.my_playlists().await;
        say("我的歌单", &mine, |(x, y)| format!("自建 {} 收藏 {}", x.len(), y.len()));
        if let Some(p) = mine.ok().and_then(|m| m.0.first().cloned()) {
            say("歌单详情", &a.playlist(p.id).await, |p| format!("共 {} 首，取到 {}", p.total, p.songs.len()));
        }
        gap().await;
        say("搜歌", &a.search_songs("久石譲").await, |s| s.len().to_string());
        say("搜歌手", &a.search_cards("久石譲", true).await, |s| s.len().to_string());
        say("热搜", &a.hot_words().await, |s| s.len().to_string());
        gap().await;
        say("喜欢", &a.likes().await, |s| s.len().to_string());
        say("私信", &a.chats().await, |s| s.len().to_string());
        say("歌手", &a.artist(3701).await, |p| format!("{} {} 首", !p.card.name.is_empty(), p.songs.len()));
        gap().await;
        let id = 442682;
        say("歌词", &a.lyric(1971144922).await, |l| format!("{} 行，有译文 {}", l.len(), l.iter().filter(|l| !l.tr.is_empty()).count()));
        say("评论", &a.comments(id).await, |c| c.len().to_string());
        say("相似", &a.similar(id).await, |c| c.len().to_string());
        gap().await;
        source(&a, id).await;
        for (slot, acc) in &accounts {
            gap().await;
            let api = Api::new(Some(acc));
            let r = api.room().await;
            say(&format!("房间 {slot}"), &r, |r| r.as_ref().map_or("不在房间".into(), |r| format!("在线 {}，有时间线 {}", r.online, r.now.is_some())));
            if !(write && matches!(r, Ok(None))) {
                continue;
            }
            let made = api.create_room(id, true).await;
            if !say("建房", &made, |_| "成功".into()) {
                continue;
            }
            let room = made.unwrap();
            gap().await;
            say("心跳", &api.heartbeat(&room.id).await, |h| format!("{:?}", h.as_ref().map(|h| h.1)));
            say("推歌", &api.operate(&room.id, Op::Push, 442760, 0).await, |m| m.clone());
            gap().await;
            let q = api.queue(&room.id).await;
            say("待播", &q, |q| q.len().to_string());
            if let Some(p) = q.ok().and_then(|q| q.into_iter().find(|p| p.song_id == 442760)) {
                say("撤回", &api.operate(&room.id, Op::Remove, p.song_id, p.biz_id).await, |_| "成功".into());
            }
            gap().await;
            say("成员", &api.members(&room.id).await, |m| m.len().to_string());
            say("聊天记录", &api.talks(&room.id).await, |t| t.len().to_string());
            say("退房", &api.leave_room(&room.id).await, |_| "成功".into());
            gap().await;
            say("已离开", &api.room().await, |r| r.is_none().to_string());
            break;
        }
    });
}
