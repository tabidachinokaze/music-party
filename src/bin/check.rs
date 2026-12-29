//! 接口自检。`url` 只取一首歌的音源（一次接口请求）；默认只读跑全部；`write` 只用没有房间的账号建一间私密房，测完立刻退出。
use music_party::core::{account, api::*};
use std::time::Duration;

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

fn main() {
    let write = std::env::args().any(|a| a == "write");
    runtime().block_on(async {
        let gap = || tokio::time::sleep(Duration::from_millis(900));
        let accounts = account::list();
        println!("账号 {} 个", accounts.len());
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
