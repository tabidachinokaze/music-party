//! 接口自检。`flow` 用本机的慢速服务试边下边放，音量为 0，不登录也不上网；`gain` 看音源地址里的响度数据（一次接口请求）；`stream` 取一首歌的真实音源（一次接口请求），看能不能跳着下；`cloud-write` 会改动 b 号的云盘，要先经用户同意：传一首自己生成的测试音，核对后删掉；`push-gap` 用 b 号开一间公开房推三首歌，约两分钟后退房，也要先经用户同意；`singer` 只读，看歌手的全部歌曲和专辑翻页、排序、相似歌手、粉丝数和介绍；`star-write` 会改动 b 号的收藏，要先经用户同意：歌手、专辑、歌单各收藏一个没收藏过的，核对后取消；`shelves` 只读，b 看听歌排行、收藏的歌手、各类收藏状态，以及和 a 都喜欢几首；`people` 只读，b 看 a 的主页、关注和粉丝翻页、搜用户；`cut` 从 b 号歌单移除 `add` 加的那首；`make` 给 b 号新建一个仅自己可见的歌单（会留下）；`notes` 只读，看评论翻页；`private` 只读，看 `make` 建的歌单是否仅自己可见；`recent` 只读 b 号的最近播放；`add` 往 b 号歌最少的自建歌单真加一首歌（会改动歌单，不会移除）；`find` 只读检查搜索翻页、专辑和加歌单前的核对；`hello` 让 a 给 b 发一句，`unread` 看 b 的未读，配合界面测提醒；`dm` 让 b 接收私信通知、a 发一句，量多久收到，再清未读；`talk` 用 b 号私密房测表情、@ 和成员推歌记录，测完退房；`keep` 用 b 号私密房放几首歌，退房后存进一张新建的私密歌单（会留下），要先经用户同意；`kept` 测离开私密房时转成自己的队列，以及 a 给 b 发一句后 b 清未读；`live` 用 b 号私密房看推歌、聊天、切歌时的实时推送，测完退房；`listen [skip]` 用 b 号接上它所在的房间跟听 60 秒，每秒打印播放位置，可开多个进程对比；`open` 用 b 号开私密房并打印邀请链接、不退房，`close` 让 b 号退房；`room` 只用 b 号建私密房，测推歌、切歌和进度跟随后退房；`change` 同样建房，按界面的节奏测切歌和自然放完两次换歌的延迟（约 4 分钟）；`url` 只取一首歌的音源（一次接口请求）；默认只读跑全部；`write` 只用没有房间的账号建一间私密房，测完立刻退出。
use music_party::core::{account, api::*, audio::Audio, flow::Track, live::{Live, feed, watch}, model::Playlist, notice, room::{Invite, Pace, Room, Timeline}, wait::{End, Waiting, too_soon}};
use std::time::{Duration, Instant};

#[path = "check/entry.rs"]
mod entry;
#[cfg(feature = "shot")]
#[path = "check/flow.rs"]
mod flow;
#[path = "check/crash.rs"]
mod crash;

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

/// 两人同听测试用：开房后留着，或退出 b 号所在的房间
async fn hold(b: &Api, open: bool) {
    let now = match b.room().await {
        Ok(r) => r,
        Err(e) => return println!("STOP {e}"),
    };
    match (open, now) {
        (true, None) => {
            let made = b.create_room(442682, true).await;
            say("开房", &made, |r| format!("私密 {}，邀请链接 {}", r.private, r.invite_url(b.me)));
            if let Ok(r) = &made {
                let i = Invite::find(&r.invite_url(b.me)).expect("自己的邀请链接应能识别");
                say("邀请预览", &b.peek(&i).await, |p| format!("可加入 {}，有邀请人 {}，歌曲《{}》，类型 {}", p.open, !p.who.is_empty(), p.song, r.kind_name()));
            }
        }
        (true, Some(r)) => println!("b 已在房间，私密 {}，在线 {}，邀请链接 {}", r.private, r.online, r.invite_url(b.me)),
        (false, None) => println!("b 不在任何房间"),
        (false, Some(r)) => {
            say("退房", &b.leave_room(&r.id).await, |_| "成功".into());
            nap(800).await;
            say("已离开", &b.room().await, |r| r.is_none().to_string());
        }
    }
}

async fn kept(a: &Api, b: &Api) {
    let unread = async || b.chats(0).await.map(|(c, _)| c.iter().find(|c| c.uid == a.me).map_or(0, |c| c.unread));
    say("清未读前", &unread().await, |n| n.to_string());
    if !say("a 发给 b", &a.send_private(b.me, "晚上好").await, |_| "成功".into()) {
        return;
    }
    nap(1500).await;
    say("b 的未读", &unread().await, |n| n.to_string());
    say("b 清未读", &b.read_chat(a.me).await, |_| "成功".into());
    nap(800).await;
    say("清未读后", &unread().await, |n| n.to_string());

    if !matches!(b.room().await, Ok(None)) {
        return println!("STOP b 已在房间或查不到状态");
    }
    let Ok(r) = b.create_room(442682, true).await else { return println!("FAIL 开房") };
    say("推歌", &b.operate(&r.id, Op::Push, 442760, 0).await, |m| m.clone());
    nap(800).await;
    let now = r.now.as_ref().map(|n| (n.song_id, n.biz_id)).unwrap_or_default();
    say("切歌", &b.operate(&r.id, Op::Skip, now.0, now.1).await, |m| m.clone());
    nap(1500).await;
    let now = b.room().await.ok().flatten().and_then(|r| r.now).map(|n| (n.song_id, n.biz_id));
    println!("正在放 {:?}", now.map(|n| n.0));
    say("离开并转队列", &b.leave_with_songs(&r.id, now).await, |s| s.as_ref().map_or("没有列表".into(), |(s, i)| format!("第 {} 首正在放，共 {}：{}", i + 1, s.len(), s.iter().map(|s| s.id.to_string()).collect::<Vec<_>>().join(" "))));
    nap(800).await;
    say("已离开", &b.room().await, |r| r.is_none().to_string());
}

/// 会给 b 号留下一张私密歌单：开私密房放几首歌，退房后把听过的存进新歌单，核对顺序，再加一次应全部认出已有
async fn keep(b: &Api) {
    if !matches!(b.room().await, Ok(None)) {
        return println!("STOP b 已在房间或查不到状态");
    }
    let songs: Vec<_> = match b.daily().await {
        Ok(l) => l.into_iter().filter(|s| !s.dead && !s.trial && s.id != 442682).take(4).map(|s| s.id).collect(),
        Err(e) => return println!("STOP {e}"),
    };
    let r = match b.create_room(442682, true).await {
        Ok(r) => r,
        Err(e) => return println!("STOP 开房 {e}"),
    };
    println!("PASS 开房 私密 {}", r.private);
    let mut fine = r.private;
    for id in &songs {
        if !fine { break }
        nap(1500).await;
        fine = say("推歌", &b.operate(&r.id, Op::Push, *id, 0).await, |m| m.clone());
    }
    for _ in 0..songs.len() {
        if !fine { break }
        nap(2500).await;
        fine = match b.room().await {
            Ok(Some(Room { now: Some(n), .. })) => say("切歌", &b.operate(&r.id, Op::Skip, n.song_id, n.biz_id).await, |m| m.clone()),
            _ => false,
        };
    }
    nap(2500).await;
    let heard = b.all_played(&r.id).await;
    say("听过", &heard, |l| format!("{} 首", l.len()));
    say("退房", &b.leave_room(&r.id).await, |_| "成功".into());
    nap(800).await;
    say("已离开", &b.room().await, |r| r.is_none().to_string());
    // 先听的在前，同一首只留最近一次
    let mut ids: Vec<u64> = vec![];
    for p in heard.iter().flatten().filter(|p| p.song_id != 0) {
        if !ids.contains(&p.song_id) { ids.push(p.song_id) }
    }
    ids.reverse();
    if !fine || ids.len() < 2 {
        return println!("STOP 听过的歌不够，没有建歌单");
    }
    let known = match b.my_playlists().await {
        Ok(l) => l.0.iter().map(|c| c.id).collect::<Vec<_>>(),
        Err(e) => return println!("STOP {e}"),
    };
    let list = match b.create_list("一起听 测试", true, &known).await {
        Ok(c) => c.id,
        Err(e) => return println!("STOP 建歌单 {e}"),
    };
    nap(1500).await;
    if !say("一次加进去", &b.add_to_list(list, &ids).await, |n| format!("新加入 {n}，提交 {}", ids.len())) {
        return;
    }
    nap(1500).await;
    let place = |p: &Playlist| p.songs.iter().map(|s| ids.iter().position(|i| *i == s.id).map_or("?".into(), |i| (i + 1).to_string())).collect::<Vec<_>>().join(" ");
    say("重新读歌单", &b.playlist(list).await, |p| format!("{} 首，歌单里从上到下是第几首听的：{}", p.total, place(p)));
    nap(1000).await;
    say("再加一次", &b.add_to_list(list, &ids).await, |n| format!("新加入 {n}"));
}

/// 会改动歌单：往 b 号歌最少的自建歌单加一首，重新读出来核对，再加一次应认出已有
async fn add_one(b: &Api) {
    let own = match b.my_playlists().await {
        Ok(l) => l.0,
        Err(e) => return println!("STOP {e}"),
    };
    let count = |n: &str| n.split(' ').next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(u64::MAX);
    let Some(list) = own.iter().skip(1).min_by_key(|c| count(&c.note)) else { return println!("SKIP 没有自建歌单") };
    const SONG: u64 = 442682;
    let before = match b.playlist(list.id).await {
        Ok(p) => p,
        Err(e) => return println!("STOP {e}"),
    };
    if before.songs.iter().any(|s| s.id == SONG) || before.rest.contains(&SONG) {
        return println!("SKIP 《{}》里已经有这首歌", list.name);
    }
    println!("加之前《{}》{} 首", list.name, before.total);
    if !say("加一首", &b.add_to_list(list.id, &[SONG]).await, |new| format!("新加入 {new}")) {
        return;
    }
    nap(1500).await;
    let after = b.playlist(list.id).await;
    say("重新读歌单", &after, |p| format!("{} 首，《{}》在第 {:?} 位", p.total, p.songs.iter().find(|s| s.id == SONG).map_or("没找到", |s| &s.name), p.songs.iter().position(|s| s.id == SONG).map(|i| i + 1)));
    say("再加一次", &b.add_to_list(list.id, &[SONG]).await, |new| format!("新加入 {new}"));
    say("最后", &b.playlist(list.id).await, |p| format!("{} 首", p.total));
}

/// 只读：b 看 a 的主页，再搜用户。只打印数量
async fn people(b: &Api, a: u64) {
    use std::collections::HashSet;
    for (label, uid) in [("自己", b.me), ("a 号", a)] {
        say(&format!("{label}的资料"), &b.profile(uid).await, |p| format!("等级 {}，听过 {}，关注 {}，粉丝 {}，关系“{}”", p.level, p.heard, p.follows, p.fans, p.who.bond()));
        nap(500).await;
        say(&format!("{label}的歌单"), &b.shelf(uid).await, |s| format!("有喜欢 {}，自建 {}，收藏 {}", s.love.is_some(), s.own.len(), s.saved.len()));
        nap(500).await;
    }
    // 先取全 b 关注的人，用来核对“已关注”说的是不是我
    let (mut mine, mut at) = (HashSet::new(), 0);
    for _ in 0..10 {
        let r = b.crowd(b.me, false, at).await;
        say("自己的关注", &r, |(l, next)| format!("{} 人，标着已关注 {}，互关 {}，还有 {}", l.len(), l.iter().filter(|f| f.followed).count(), l.iter().filter(|f| f.followed && f.fan).count(), next.is_some()));
        let Ok((l, next)) = r else { return };
        mine.extend(l.iter().map(|f| f.uid));
        let Some(n) = next else { break };
        at = n;
        nap(500).await;
    }
    for fans in [false, true] {
        let (seen, mut at) = (std::cell::RefCell::new(HashSet::new()), 0);
        for _ in 0..5 {
            let r = b.crowd(a, fans, at).await;
            say(if fans { "a 的粉丝" } else { "a 的关注" }, &r, |(l, next)| {
                let new = l.iter().filter(|f| seen.borrow_mut().insert(f.uid)).count();
                let right = l.iter().filter(|f| f.followed == mine.contains(&f.uid)).count();
                format!("{} 人，没重复的 {new}，“已关注”与我的名单相符 {right}，累计 {}，还有 {}", l.len(), seen.borrow().len(), next.is_some())
            });
            nap(500).await;
            let Some(n) = r.ok().and_then(|r| r.1) else { break };
            at = n;
        }
    }
    let seen = std::cell::RefCell::new(HashSet::new());
    for from in [0, PER_PAGE[4]] {
        say("搜用户", &b.search("钢琴", 4, from).await, |h| format!("{} 人，没重复的 {}，共 {}", h.people.len(), h.people.iter().filter(|f| seen.borrow_mut().insert(f.uid)).count(), h.total));
        nap(500).await;
    }
}

/// 只读：歌手页用到的接口
async fn singer(b: &Api) {
    use music_party::core::model::Kind;
    use std::collections::{HashMap, HashSet};
    for id in [990177, 37609983] {
        say("歌手", &b.open(Kind::Artist, id).await, |l| format!("{}，{}，热门 {} 首，共 {}，有账号 {}，已收藏 {:?}", l.card.name, l.card.note, l.songs.len(), l.total, l.owner_id > 0, l.fav));
        nap(500).await;
        // 专辑翻完，记下发行年份，用来核对“最新”的顺序
        let (mut years, mut from) = (HashMap::new(), 0);
        for _ in 0..4 {
            let r = b.artist_albums(id, from).await;
            say("专辑", &r, |h| format!("{} 张，没重复的 {}，还有 {}，第一张 {}", h.cards.len(), h.cards.iter().filter(|c| !years.contains_key(&c.id)).count(), h.total > from + ALBUMS, h.cards.first().map_or("", |c| &c.note)));
            let Ok(h) = r else { return };
            let more = h.total > from + ALBUMS;
            years.extend(h.cards.into_iter().map(|c| (c.id, c.note.chars().take(4).collect::<String>())));
            nap(500).await;
            if !more { break }
            from += ALBUMS;
        }
        for new in [false, true] {
            let (mut seen, mut from, mut order) = (HashSet::new(), 0, vec![]);
            let ok = loop {
                let r = b.artist_songs(id, new, from).await;
                nap(500).await;
                let Ok((l, more)) = r else { say("歌曲", &r, |_| String::new()); break false };
                order.extend(l.iter().filter_map(|s| years.get(&s.album_id).cloned()));
                seen.extend(l.iter().map(|s| s.id));
                from += SONGS;
                if !more || from >= 1000 { break true }
            };
            if !ok { return }
            println!("PASS 歌曲（{}） 不重复的 {} 首，能对上专辑年份的 {}，新旧颠倒的 {} 处，开头 {:?}", if new { "最新" } else { "热门" }, seen.len(), order.len(), order.windows(2).filter(|w| w[0] < w[1]).count(), order.iter().take(8).collect::<Vec<_>>());
        }
        say("相似歌手", &b.similar_artists(id).await, |l| format!("{} 位", l.len()));
        nap(500).await;
        say("粉丝", &b.artist_fans(id).await, |f| format!("{}，{:?}", f.0, f.1));
        nap(500).await;
        say("介绍", &b.artist_story(id).await, |s| format!("{} 字", s.chars().count()));
        nap(500).await;
    }
    let Some(c) = b.my_artists().await.ok().and_then(|l| l.into_iter().next()) else { return };
    say(&format!("收藏的 {}", c.name), &b.artist_fans(c.id).await, |f| f.1.clone());
}

/// 只读：听歌排行、收藏状态、和 a 都喜欢几首
async fn shelves(b: &Api, a: u64) {
    use music_party::core::model::Kind;
    for (label, uid) in [("自己", b.me), ("a 号", a)] {
        for week in [true, false] {
            let name = format!("{label}的排行（{}）", if week { "一周" } else { "全部" });
            say(&name, &b.rank(uid, week).await, |l| format!("{} 首，有次数的 {}，从多到少 {}", l.len(), l.iter().filter(|x| x.1 > 0).count(), l.windows(2).all(|w| w[0].1 >= w[1].1)));
            nap(500).await;
        }
        say(&format!("{label}的排行可见"), &b.profile(uid).await, |p| p.open_rank.to_string());
        nap(500).await;
    }
    // 已收藏的应当都是 true，推荐歌单通常是 false
    let (artists, albums, lists) = (b.my_artists().await, b.my_albums().await, b.my_playlists().await);
    say("收藏的歌手", &artists, |l| format!("{} 位", l.len()));
    say("收藏的专辑", &albums, |l| format!("{} 张", l.len()));
    let pick = [(Kind::Artist, artists.ok()), (Kind::Album, albums.ok()), (Kind::List, lists.ok().map(|l| l.1))];
    for (kind, l) in pick {
        let Some(c) = l.and_then(|l| l.into_iter().next()) else { println!("跳过 {kind:?}，没有收藏过"); continue };
        nap(500).await;
        say(&format!("已收藏的 {kind:?}"), &b.is_fav(kind, c.id).await, |on| on.to_string());
    }
    nap(500).await;
    for (kind, id) in [(Kind::Artist, 3701), (Kind::Album, 34720827)] {
        say(&format!("没收藏的 {kind:?}"), &b.is_fav(kind, id).await, |on| on.to_string());
        nap(500).await;
    }
    let (likes, shelf) = (b.likes().await, b.shelf(a).await);
    let (Ok(likes), Ok(Some(love))) = (likes, shelf.map(|s| s.love)) else { return println!("FAIL 没有取到两边喜欢的音乐") };
    nap(500).await;
    say("a 喜欢的音乐", &b.playlist(love.id).await, |l| {
        let all: Vec<u64> = l.songs.iter().map(|s| s.id).chain(l.rest.iter().copied()).collect();
        format!("共 {}，编号 {}，我喜欢 {} 首，都喜欢 {}", l.total, all.len(), likes.len(), all.iter().filter(|i| likes.contains(i)).count())
    });
}

/// 会改动账号，要先经用户同意：只挑没收藏过的，收藏后一定取消，并核对收藏列表和原来一模一样。
/// 遇到风险提示就停，任何一步都不重试
async fn write_star(b: &Api) {
    use music_party::core::model::Kind;
    async fn ids(b: &Api, kind: Kind) -> Res<Vec<u64>> {
        let l = match kind {
            Kind::Artist => b.my_artists().await?,
            Kind::Album => b.my_albums().await?,
            Kind::List => b.my_playlists().await?.1,
        };
        Ok(l.iter().map(|c| c.id).collect())
    }
    for (kind, tab) in [(Kind::Artist, 1), (Kind::Album, 2), (Kind::List, 3)] {
        let before = ids(b, kind).await;
        if !say(&format!("{kind:?} 原来收藏"), &before, |l| format!("{} 个", l.len())) { return }
        let before = before.unwrap();
        nap(1500).await;
        let hit = b.search("钢琴", tab, 0).await;
        if !say("找一个", &hit, |h| format!("{} 个结果", h.cards.len())) { return }
        let Some(c) = hit.unwrap().cards.into_iter().find(|c| !before.contains(&c.id)) else { return println!("FAIL 没有合适的") };
        nap(1500).await;
        let was = b.is_fav(kind, c.id).await;
        say(&format!("选中 {} {}", c.id, c.name), &was, |on| format!("已收藏 {on}"));
        if was != Ok(false) { return println!("停：不是明确的没收藏过") }
        nap(1500).await;
        let done = b.set_fav(kind, c.id, true).await;
        say("收藏", &done, |_| "成功".into());
        nap(2500).await;
        let now = b.is_fav(kind, c.id).await;
        say("收藏后的状态", &now, |on| on.to_string());
        // 状态不明也去取消，不把它留在账号里；明确没收藏上就不用
        if done.is_ok() || now != Ok(false) {
            say("收藏列表", &ids(b, kind).await, |l| format!("{} 个，有它 {}", l.len(), l.contains(&c.id)));
            nap(1500).await;
            let undo = b.set_fav(kind, c.id, false).await;
            say("取消收藏", &undo, |_| "成功".into());
            nap(2500).await;
            say("取消后的状态", &b.is_fav(kind, c.id).await, |on| on.to_string());
            say("和原来一样", &ids(b, kind).await, |l| (*l == before).to_string());
            if undo.is_err() { return println!("停：取消没有成功") }
        }
        if matches!(done, Err(Error::Risk(_) | Error::Login)) { return println!("停：遇到风险提示或登录失效") }
        nap(2500).await;
    }
}

/// 只读：两处的表情分组，以及最近的私信里认出多少图片和语音（不打开对话，不打印内容）
async fn media(b: &Api) {
    use music_party::core::model::Media;
    for room in [true, false] {
        let g = b.sticker_groups(room).await;
        say(if room { "房间表情分组" } else { "私信表情分组" }, &g, |g| format!("{} 个，能改的 {}", g.len(), g.iter().filter(|g| g.1).count()));
        for (id, own) in g.into_iter().flatten().take(3) {
            nap(600).await;
            say("分组内容", &b.stickers(&id, "").await, |(l, more)| format!("{} 个，自己的 {own}，带编号 {}，还有更多 {}", l.len(), l.iter().filter(|s| s.id != "0").count(), more.is_some()));
        }
        nap(600).await;
    }
    let chats = b.chats(0).await.map(|c| c.0);
    say("私信", &chats, |c| format!("{} 个对话", c.len()));
    for c in chats.into_iter().flatten().take(6) {
        nap(700).await;
        say("记录", &b.history(c.uid, 0).await, |(h, _)| {
            let n = |f: fn(&Media) -> bool| h.iter().filter_map(|m| m.media.as_ref()).filter(|m| f(m)).count();
            format!("{} 条，图片 {}，语音 {}，认不出 {}", h.len(), n(|m| matches!(m, Media::Pic(_))), n(|m| matches!(m, Media::Voice { .. })), h.iter().filter(|m| m.text.starts_with("[暂不支持")).count())
        });
    }
}

/// 只读：两号之间的语音能不能取到并解码；动图表情解开后有几帧、占多大。不出声
async fn moving(a: &Api, b: &Api) {
    use music_party::core::{api::{photo, voice}, media::{Pic, motion}, model::Media};
    for m in b.history(a.me, 0).await.into_iter().flat_map(|h| h.0) {
        if let Some(Media::Voice { url, secs }) = m.media {
            let ok = voice(url).await.map(|p| std::fs::File::open(p).ok().and_then(|f| rodio::Decoder::try_from(f).ok()).map(|d| d.count()));
            say("语音", &ok, |n| format!("标着 {secs} 秒，解出 {n:?} 个采样"));
        }
    }
    let mut n = 0;
    for (id, own) in a.sticker_groups(true).await.into_iter().flatten() {
        if !own { continue }
        let mut at = String::new();
        for _ in 0..4 {
            nap(500).await;
            let Ok((l, more)) = a.stickers(&id, &at).await else { break };
            for s in l.into_iter().filter(|s| s.format.contains("gif")) {
                if n == 6 { return }
                n += 1;
                let Ok(p) = photo(s.url.clone(), 0, 0).await else { continue };
                let t = std::time::Instant::now();
                let f = Pic::read(&p).ok().and_then(|p| motion(&p, 240, 24 << 20));
                println!("PASS 动图 {:?} 帧，{} KB，解了 {:?}", f.as_ref().map(|f| f.len()), f.iter().flatten().map(|f| f.buffer().len()).sum::<usize>() / 1024, t.elapsed());
            }
            let Some(m) = more else { break };
            at = m
        }
    }
}

/// 会改动账号，要先经用户同意：建一个仅自己可见的歌单，改名、写简介、清空简介，最后删掉。
/// 只动自己刚建的那个；哪步失败都不重试，但一定尝试删除
async fn edit_list(b: &Api) {
    let before = b.my_playlists().await;
    if !say("现有歌单", &before, |l| format!("自己建的 {} 个", l.0.len())) { return }
    let known: Vec<u64> = before.unwrap().0.iter().map(|c| c.id).collect();
    nap(1500).await;
    let made = b.create_list("临时测试", true, &known).await;
    say("新建", &made, |c| format!("编号 {}", c.id));
    let Ok(card) = made else { return };
    if known.contains(&card.id) { return println!("停：拿到的是已有的歌单") }
    nap(2000).await;
    say("仅自己可见", &b.is_private(card.id).await, |p| p.to_string());
    let about = "第一行，带“引号”和 \"双引号\"\n第二行";
    let mut last = Ok(());
    for step in ["改名", "写简介", "清空简介"] {
        nap(2000).await;
        last = match step {
            "改名" => b.rename_list(card.id, "临时测试（改过名）").await,
            "写简介" => b.describe_list(card.id, about).await,
            _ => b.describe_list(card.id, "").await,
        };
        say(step, &last, |_| "已接受".into());
        if last.is_err() { break }
        nap(2000).await;
        let r = b.open(music_party::core::model::Kind::List, card.id).await;
        say("读回", &r, |l| format!("名字对 {}，简介 {} 字，和写的一样 {}", l.card.name == "临时测试（改过名）", l.about.chars().count(), l.about.trim() == if step == "写简介" { about } else { "" }));
    }
    if matches!(last, Err(Error::Risk(_) | Error::Login)) { println!("遇到风险提示或登录失效，只再试一次删除") }
    nap(2000).await;
    say("删除", &b.drop_list(card.id).await, |_| "已接受".into());
    nap(2500).await;
    say("删除后", &b.my_playlists().await, |l| format!("临时歌单还在 {}，原有的都在 {}，自己建的 {} 个", l.0.iter().any(|c| c.id == card.id), known.iter().all(|k| l.0.iter().any(|c| c.id == *k)), l.0.len()));
}

/// 会改动账号，所有人可见，要先经用户同意：发一条评论，给它点赞再取消，然后删掉。任何一步失败都不重试，发出去了就一定尝试删除
async fn write_note(b: &Api) {
    const SONG: u64 = 442682;
    let r = b.post_comment(SONG, "旋律很好听").await;
    say("发评论", &r, |m| format!("编号 {}，是自己的 {}", m.id, m.uid == b.me));
    let Ok(m) = r else { return };
    nap(2500).await;
    let look = |l: &(Vec<music_party::core::model::Comment>, u64, Option<String>)| l.0.iter().find(|x| x.id == m.id).map_or("最新里没有这条".to_string(), |x| format!("最新里有这条，赞 {}，我赞过 {}", x.likes, x.liked));
    say("发出后", &b.comments(SONG, false, 1, "").await, look);
    for on in [true, false] {
        nap(1500).await;
        let r = b.like_comment(SONG, m.id, on).await;
        say(if on { "点赞" } else { "取消点赞" }, &r, |_| "成功".into());
        if r.is_err() {
            break;
        }
        nap(1500).await;
        say("核对", &b.comments(SONG, false, 1, "").await, look);
    }
    nap(1500).await;
    say("删评论", &b.cut_comment(SONG, m.id).await, |_| "成功".into());
    nap(2500).await;
    say("删除后", &b.comments(SONG, false, 1, "").await, look);
}

/// `cut`：把 `add` 留下的那首从歌单移除；`make`：新建一个仅自己可见的歌单，会留在账号里
async fn change_list(b: &Api, make: bool) {
    const SONG: u64 = 442682;
    let own = match b.my_playlists().await {
        Ok(l) => l.0,
        Err(e) => return println!("STOP {e}"),
    };
    if make {
        let known: Vec<_> = own.iter().map(|c| c.id).collect();
        say("新建歌单", &b.create_list("试建歌单", true, &known).await, |c| format!("《{}》，编号是新的 {}", c.name, !known.contains(&c.id)));
        nap(1500).await;
        say("重新读", &b.my_playlists().await, |l| format!("自建 {} → {}", own.len(), l.0.len()));
        return;
    }
    for list in own.iter().skip(1) {
        nap(600).await;
        let before = match b.playlist(list.id).await {
            Ok(p) => p,
            Err(e) => return println!("STOP {e}"),
        };
        if !before.songs.iter().any(|s| s.id == SONG) {
            continue;
        }
        println!("移除之前《{}》{} 首", list.name, before.total);
        if say("移除", &b.cut_from_list(list.id, SONG).await, |d| format!("移除了 {d}")) {
            nap(1500).await;
            say("重新读歌单", &b.playlist(list.id).await, |p| format!("{} 首，还在里面 {}", p.total, p.songs.iter().any(|s| s.id == SONG)));
        }
        return;
    }
    println!("SKIP 没有歌单里有这首歌")
}

/// 只读：搜索两页、专辑、收藏的专辑；加歌单只试“原来就有”，不会改动歌单
async fn find_all(b: &Api) {
    let mut album = 0;
    for (tab, name) in ["单曲", "歌手", "专辑", "歌单"].into_iter().enumerate() {
        let (one, two) = (b.search("久石譲", tab, 0).await, b.search("久石譲", tab, PER_PAGE[tab]).await);
        let ids = |h: &music_party::core::model::Hit| h.songs.iter().map(|s| s.id).chain(h.cards.iter().map(|c| c.id)).collect::<Vec<_>>();
        say(&format!("搜{name}第一页"), &one, |h| format!("{} 个，共 {}", ids(h).len(), h.total));
        say(&format!("搜{name}第二页"), &two, |h| format!("{} 个，与第一页重复 {}", ids(h).len(), one.as_ref().map_or(0, |o| ids(o).iter().filter(|i| ids(h).contains(i)).count())));
        if let (0, Ok(h)) = (tab, &one) {
            album = h.songs.first().map_or(0, |s| s.album_id)
        }
    }
    say("专辑", &b.album(album).await, |p| format!("《{}》{}，{}，取到 {} 首", p.card.name, p.owner, p.card.note, p.songs.len()));
    say("收藏的专辑", &b.my_albums().await, |l| l.len().to_string());
    let own = b.my_playlists().await;
    say("自己建的歌单", &own, |l| l.0.len().saturating_sub(1).to_string());
    for c in own.map(|l| l.0).unwrap_or_default().iter().skip(1).take(5) {
        if let Some(s) = b.playlist(c.id).await.ok().and_then(|p| p.songs.first().map(|s| s.id)) {
            say("加已有的歌", &b.add_to_list(c.id, &[s]).await, |new| if *new > 0 { "竟然写入了".into() } else { "认出已在里面，没有写入".into() });
            return;
        }
    }
    println!("SKIP 加已有的歌：没有非空的自建歌单");
}

async fn unread(a: &Api, b: &Api) {
    say("b 对 a 的未读", &b.chats(0).await, |(c, _)| c.iter().find(|c| c.uid == a.me).map_or(0, |c| c.unread).to_string());
}

async fn dm(a: &Api, b: &Api) {
    let start = Instant::now();
    let mut f = notice::feed(b.clone());
    let until = |s: u64| tokio::time::Instant::now() + Duration::from_secs(s);
    let (end, mut sent) = (until(30), None);
    loop {
        match tokio::time::timeout_at(end, f.rx.recv()).await {
            Ok(Some(notice::Notice::On)) => {
                println!("PASS 通知已接上 {} 毫秒", start.elapsed().as_millis());
                nap(1000).await;
                sent = Some(Instant::now());
                if !say("a 发给 b", &a.send_private(b.me, "测试一下提醒").await, |_| "成功".into()) {
                    return;
                }
            }
            Ok(Some(notice::Notice::News(who))) if sent.is_some() => {
                println!("PASS 收到通知，来自 a {}，发出后 {} 毫秒", who == a.me, sent.unwrap().elapsed().as_millis());
                break;
            }
            Ok(Some(n)) => println!("{n:?}"),
            _ => {
                println!("FAIL 30 秒内没有收到通知");
                break;
            }
        }
    }
    say("b 的未读", &b.chats(0).await, |(c, _)| c.iter().find(|c| c.uid == a.me).map_or(0, |c| c.unread).to_string());
    say("b 清未读", &b.read_chat(a.me).await, |_| "成功".into());
}

async fn talk(b: &Api) {
    let groups = b.sticker_groups(true).await.map(|g| g.into_iter().map(|g| g.0).collect::<Vec<_>>());
    say("表情分组", &groups, |g| g.len().to_string());
    let mut first = None;
    for g in groups.iter().flatten().take(4) {
        let l = b.stickers(g, "").await;
        say("分组内容", &l, |(l, more)| format!("{} 个，还有更多 {}", l.len(), more.is_some()));
        first = first.or(l.ok().and_then(|(l, _)| l.into_iter().next()));
    }
    if !matches!(b.room().await, Ok(None)) {
        return println!("STOP b 已在房间或查不到状态");
    }
    let Ok(r) = b.create_room(442682, true).await else { return println!("FAIL 开房") };
    say("推歌", &b.operate(&r.id, Op::Push, 442760, 0).await, |m| m.clone());
    say("发 Unicode 表情", &b.say(&r.id, &r.chat_id, "晚上好 🎵", None).await, |_| "成功".into());
    nap(1200).await;
    if let Some(s) = &first {
        say("发图片表情", &b.say(&r.id, &r.chat_id, &format!("[{}]", s.name), Some(s)).await, |_| "成功".into());
    }
    nap(1500).await;
    say("聊天记录", &b.talks(&r.id, "").await.map(|t| t.0), |t| format!("{} 条，带图 {}，表情文字完整 {}", t.len(), t.iter().filter(|t| t.sticker.is_some()).count(), t.iter().any(|t| t.text == "晚上好 🎵")));
    say("成员推歌", &b.picks_by(&r.id, b.me, "").await, |(l, more)| format!("{} 首，待播 {}，还有更多 {}", l.len(), l.iter().filter(|p| p.1).count(), more.is_some()));
    say("退房", &b.leave_room(&r.id).await, |_| "成功".into());
}

/// 公开房推歌的间隔：开一间公开房，推一首，马上再推一首看怎么拒绝，然后按程序里的规则等着推完三首，最后退房
async fn push_gap(b: &mut Api) {
    b.verbose = true;
    let b = &*b;
    if !matches!(b.room().await, Ok(None)) {
        return println!("STOP b 已在房间或查不到状态");
    }
    let songs: Vec<_> = match b.daily().await {
        Ok(l) => l.into_iter().filter(|s| !s.dead && !s.trial).take(3).collect(),
        Err(e) => return println!("STOP {e}"),
    };
    if songs.len() < 3 { return println!("STOP 能推的歌不够") }
    let r = match b.create_room(442682, false).await {
        Ok(r) => r,
        Err(e) => return println!("STOP 开房 {e}"),
    };
    let start = Instant::now();
    let at = |s: &str| println!("{:>7.1} 秒 {s}", start.elapsed().as_secs_f32());
    at(&format!("开房成功，类型 {}，私密 {}", r.kind, r.private));
    let mut w = Waiting::default();
    w.enter(&r.id);
    let ids: Vec<_> = songs.iter().map(|s| s.id).collect();
    songs.into_iter().for_each(|s| _ = w.add(s));
    let (mut sent, mut early, mut beat) = (0, false, Instant::now());
    while !w.items.is_empty() && !w.stuck() && sent < 6 && start.elapsed() < Duration::from_secs(240) {
        if let Some(s) = w.take(Instant::now()) {
            let no = ids.iter().position(|i| *i == s.id).unwrap_or(0) + 1;
            at(&format!("推第 {no} 首"));
            let got = b.operate(&r.id, Op::Push, s.id, 0).await;
            sent += 1;
            say(&format!("推第 {no} 首"), &got, |m| m.clone());
            let end = match got {
                Ok(_) => End::Pushed,
                Err(Error::Denied(m)) if too_soon(&m) => End::TooSoon(m),
                Err(Error::Denied(m)) => End::Refused(m),
                Err(e) => End::Lost(e.to_string()),
            };
            w.done(s.id, Instant::now(), true, end);
            at("收到结果");
            if !early && !w.stuck() {
                early = true;
                at("故意马上再推第 2 首");
                let got = b.operate(&r.id, Op::Push, ids[1], 0).await;
                sent += 1;
                match got {
                    Ok(_) => { println!("注意 没有被拒绝"); w.remove(ids[1]) }
                    Err(Error::Denied(m)) => println!("被拒绝，程序认得出是太快：{}", too_soon(&m)),
                    Err(e) => { println!("STOP {e}"); break }
                }
            }
        }
        if beat.elapsed() > Duration::from_secs(25) {
            beat = Instant::now();
            if !say("心跳", &b.heartbeat(&r.id).await, |h| if h.is_some() { "房间还在".into() } else { "房间没了".into() }) { break }
        }
        nap(200).await
    }
    println!("{} 还剩 {} 首没推，停住 {}", if w.items.is_empty() { "PASS" } else { "FAIL" }, w.items.len(), w.stuck());
    say("退房", &b.leave_room(&r.id).await, |_| "成功".into());
    nap(800).await;
    say("已离开", &b.room().await, |r| r.is_none().to_string());
}

/// 只列字段名与数字，不显示文字内容
fn shape(v: &serde_json::Value, deep: u8) -> String {
    use serde_json::Value as V;
    match v {
        V::Object(m) if deep > 0 => format!("{{{}}}", m.iter().map(|(k, v)| format!("{k}:{}", shape(v, deep - 1))).collect::<Vec<_>>().join(" ")),
        V::Array(a) => format!("[{}]", a.len()),
        V::Number(n) => n.to_string(),
        V::Object(_) => "{}".into(),
        V::Null => "-".into(),
        V::Bool(b) => b.to_string(),
        V::String(_) => "字".into(),
    }
}

async fn live(b: &Api) {
    match b.room().await {
        Ok(None) => {}
        Ok(Some(_)) => return println!("STOP b 已在房间"),
        Err(e) => return println!("STOP {e}"),
    }
    let room = match b.create_room(442682, true).await {
        Ok(r) => r,
        Err(e) => return println!("STOP 开房 {e}"),
    };
    println!("开房成功，私密 {}", room.private);
    let start = Instant::now();
    let steps = async {
        let at = |s: &str| println!("{:>6} 毫秒 —— {s}", start.elapsed().as_millis());
        nap(5000).await;
        at("推歌");
        say("推歌", &b.operate(&room.id, Op::Push, 442760, 0).await, |m| m.clone());
        nap(3000).await;
        at("聊天");
        say("聊天", &b.say(&room.id, &room.chat_id, "晚上好", None).await.map(|_| ()), |_| "成功".into());
        nap(3000).await;
        at("切歌");
        let biz = room.now.as_ref().map_or((0, 0), |t| (t.song_id, t.biz_id));
        say("切歌", &b.operate(&room.id, Op::Skip, biz.0, biz.1).await, |m| m.clone());
        at("切歌已返回");
        nap(35_000).await;
    };
    let seen = watch(b, &room.chat_id, |l| {
            let what = match l {
                Live::Push(k, v) => format!("推送 {k} {}", shape(&v, 3)),
                l => format!("{l:?}"),
            };
            println!("{:>6} 毫秒 {what}", start.elapsed().as_millis());
            true
    });
    futures_util::future::select(std::pin::pin!(steps), std::pin::pin!(seen)).await;
    say("退房", &b.leave_room(&room.id).await, |_| "成功".into());
    nap(800).await;
    say("已离开", &b.room().await, |r| r.is_none().to_string());
}

fn unix_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())
}

/// 按界面的规则跟听（音量 0）：相差超过 1.5 秒才纠正。`skip` 时第 25 秒切歌。
async fn listen(b: &Api, skip: bool) -> Res<()> {
    let Some(room) = b.room().await? else { return Err(Error::Denied("b 不在房间".into())) };
    let mut cur = room.now.ok_or(Error::Unknown("没有时间线".into()))?;
    let audio = Audio::new(false);
    audio.volume(0.);
    let (start, mut pace, mut skipped) = (Instant::now(), Pace::default(), false);
    let (mut beat_at, mut print_at) = (start + Duration::from_secs(4), start);
    audio.load(b.fetch(cur.song_id, "standard").await?, cur.position(Instant::now()), true, true);
    // 切歌的一方只用定时查询，跟听的一方接实时消息，互不影响
    let mut feed = (!skip).then(|| feed(b.clone(), room.chat_id.clone()));
    while start.elapsed() < Duration::from_secs(60) {
        nap(20).await;
        while let Some(l) = feed.as_mut().and_then(|f| f.rx.try_recv().ok()) {
            match l {
                Live::Push(30000, v) => {
                    let Some(tl) = Timeline::parse(&v, Instant::now()).filter(|t| t.version >= cur.version) else { continue };
                    if tl.biz_id != cur.biz_id {
                        println!("NEW {} {} 来自推送", unix_ms(), tl.biz_id);
                        audio.stop();
                        audio.load(b.fetch(tl.song_id, "standard").await?, tl.position(Instant::now()), true, true);
                    }
                    cur = tl
                }
                Live::On | Live::Off(_) => println!("LIVE {} {l:?}", unix_ms()),
                _ => {}
            }
        }
        let now = Instant::now();
        if now >= print_at {
            print_at = now + Duration::from_secs(1);
            println!("AT {} {} {}", unix_ms(), cur.biz_id, audio.position());
            if audio.position().abs_diff(cur.position(now)) > 1500 {
                audio.follow(cur.position(now))
            }
        }
        if skip && !skipped && start.elapsed() > Duration::from_secs(25) {
            skipped = true;
            println!("SKIP {} {}", unix_ms(), b.operate(&room.id, Op::Skip, cur.song_id, cur.biz_id).await?);
            pace.skipped();
            beat_at = Instant::now() + Pace::AFTER_SKIP
        }
        if Instant::now() >= beat_at {
            let Some((tl, every)) = b.heartbeat(&room.id).await? else { return Err(Error::Unknown("房间已结束".into())) };
            let Some(tl) = tl else { continue };
            let changed = tl.biz_id != cur.biz_id;
            if changed {
                println!("NEW {} {}", unix_ms(), tl.biz_id);
                audio.stop();
                audio.load(b.fetch(tl.song_id, "standard").await?, tl.position(Instant::now()), true, true)
            }
            cur = tl;
            beat_at = Instant::now() + pace.next(every, Some(&cur), changed, Instant::now())
        }
    }
    Ok(())
}

async fn nap(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await
}

/// b 号建私密房 → 测试 → 退房。中途出错也会退房；风险提示会让程序停发一切请求，此时如实报告。
async fn sync(b: &Api, change: bool) {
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
    let done = if change { changes(b, &room.id, room.now).await } else { steps(b, &room.id, &room.chat_id, room.now).await };
    if let Err(e) = done {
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
    audio.load(Track::whole(file), t.position(Instant::now()), true, true);
    println!("     取音源 {got} 毫秒，到开始放共 {} 毫秒", from.elapsed().as_millis());
    let mut diffs = vec![];
    for _ in 0..8 {
        nap(1000).await;
        diffs.push(audio.position() as i64 - t.position(Instant::now()) as i64);
    }
    println!("{} 出声与房间的差（毫秒）{diffs:?}", if !audio.failed() && diffs.iter().all(|d| d.abs() < 1000) { "PASS" } else { "FAIL" });
    Ok(())
}

/// 与界面相同的查看节奏：先切歌，再等这首自然放完
async fn changes(b: &Api, id: &str, now: Option<Timeline>) -> Res<()> {
    let mut cur = now.ok_or(Error::Unknown("没有时间线".into()))?;
    say("推歌", &b.operate(id, Op::Push, 1971144922, 0).await, |m| m.clone());
    // 与界面相同：提前取待播第一首；快放完时再核对一次
    let ahead = async |cur: &Timeline| -> Res<u64> {
        let q = b.queue(id, 0).await?.0;
        let Some(p) = q.iter().find(|p| p.biz_id != cur.biz_id) else { return Ok(0) };
        let from = Instant::now();
        if let Ok(t) = b.fetch(p.song_id, "standard").await {
            let _ = t.finish().await;
        }
        println!("     预加载待播第一首用了 {} 毫秒", from.elapsed().as_millis());
        Ok(p.song_id)
    };
    let mut guess = ahead(&cur).await?;
    let mut checked = false;
    if !say("切歌", &b.operate(id, Op::Skip, cur.song_id, cur.biz_id).await, |m| m.clone()) {
        return Ok(());
    }
    let (mut pace, mut wait, mut beats) = (Pace::default(), Pace::AFTER_SKIP, 0);
    pace.skipped();
    let (mut name, mut from) = ("切歌", Instant::now());
    while from.elapsed() < Duration::from_secs(420) {
        tokio::time::sleep(wait).await;
        let Some((tl, every)) = b.heartbeat(id).await? else { return Err(Error::Unknown("房间已结束".into())) };
        beats += 1;
        let Some(tl) = tl else { continue };
        let (at, changed) = (Instant::now(), tl.biz_id != cur.biz_id);
        if changed {
            println!("PASS {name}后读到新歌：查了 {beats} 次，新歌此时已放 {} 毫秒，服务端间隔 {} 秒，新歌长 {} 秒", tl.position(at), every.as_secs(), tl.total_ms / 1000);
            let t0 = Instant::now();
            let got = match b.fetch(tl.song_id, "standard").await {
                Ok(t) => t.finish().await,
                Err(e) => Err(e),
            };
            println!("{} 预加载{}，读到新歌后取文件用了 {} 毫秒", if got.is_ok() && guess == tl.song_id { "PASS" } else { "FAIL" }, if guess == tl.song_id { "猜对" } else { "没猜对" }, t0.elapsed().as_millis());
            if name == "自然放完" {
                return Ok(());
            }
            (name, from, beats) = ("自然放完", at, 0);
        }
        cur = tl;
        if changed || (!checked && cur.total_ms > 0 && cur.position(at) + 35_000 > cur.total_ms) {
            checked = !changed;
            guess = ahead(&cur).await?
        }
        wait = pace.next(every, Some(&cur), changed, Instant::now());
    }
    println!("FAIL {name}：7 分钟内没有换歌");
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
    let q = b.queue(id, 0).await?.0;
    println!("{} 待播里有推的歌，共 {} 首", if q.iter().any(|p| p.song_id == 442760) { "PASS" } else { "FAIL" }, q.len());
    say("聊天", &b.say(id, chat, "测试", None).await, |_| "已发送".into());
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

/// 第三批用到的读取：心动模式、按歌词搜、分类歌单、云盘、足迹。只看数量，不看歌名和歌词
async fn third(n: &str, a: &Api) {
    println!("== {n}");
    let love = a.my_playlists().await.map(|l| l.0.first().map_or(0, |c| c.id)).unwrap_or(0);
    let song = a.likes().await.ok().and_then(|l| l.first().copied()).unwrap_or(0);
    nap(500).await;
    say("心动模式", &a.heart(song, love).await, |l| format!("{} 首，能放 {}，有封面 {}", l.len(), l.iter().filter(|s| !s.dead).count(), l.iter().filter(|s| !s.cover.is_empty()).count()));
    nap(500).await;
    say("云盘", &a.cloud(0).await, |c| format!("{} / {} 首，各首相加 {} MB、合计 {} MB、没写大小的 {}，上限 {} GB，两个编号不同的 {}，没名字 {}，没歌手 {}", c.songs.len(), c.count, c.files.values().map(|f| f.1).sum::<u64>() >> 20, c.size >> 20, c.files.values().filter(|f| f.1 == 0).count(), c.max >> 30, c.files.iter().filter(|f| *f.0 != f.1.0).count(), c.songs.iter().filter(|s| s.name.is_empty()).count(), c.songs.iter().filter(|s| s.artist.is_empty()).count()));
    nap(500).await;
    say("足迹", &a.steps().await, |s| {
        let sum = |x: &music_party::core::model::Stretch| x.each.iter().map(|d| d.1).sum::<u64>() == x.mins;
        format!("累计 {} 小时，这周 {} 天从 {}，这个月 {} 天从 {}，合计对得上 {} {}，{} 年", s.total / 3600, s.week.each.len(), s.week.each.first().map_or("", |d| &d.0), s.month.each.len(), s.month.each.first().map_or("", |d| &d.0), sum(&s.week), sum(&s.month), s.years.len())
    });
    if n != "b" {
        return;
    }
    for from in [0, 20] {
        nap(600).await;
        say("按歌词搜", &a.search("后来的我们", 5, from).await, |h| format!("{} 首，配到句子 {}，句子里有这个词 {}，总数 {}", h.songs.len(), h.words.len(), h.words.values().filter(|w| w.replace(' ', "").contains("后来的我们")).count(), h.total));
    }
    nap(600).await;
    let cats = a.list_cats().await;
    say("分类", &cats, |l| format!("{} 个，各组 {:?}", l.len(), (0..5).map(|g| l.iter().filter(|c| c.1 == g).count()).collect::<Vec<_>>()));
    for from in [0, 30] {
        nap(600).await;
        say("分类歌单", &a.cat_lists("学习", from).await, |l| format!("{} 个，后面还有 {}", l.0.len(), l.1));
    }
}

/// 往云盘传一首自己生成的，核对后删掉。只删这次多出来的那一首
async fn write_cloud(b: &Api) {
    use music_party::core::locker::{Flow, Tune};
    let old = match b.cloud(0).await {
        Ok(p) if !p.more => p,
        Ok(_) => return println!("STOP 云盘里的歌太多，看不全"),
        Err(e) => return println!("STOP {e}"),
    };
    println!("原来 {} 首", old.count);
    // 50 秒单声道，四兆多，要分三段传；音高随机，免得服务器上已经有
    let (rate, hz) = (44_100u32, 300. + rand::random::<f32>() * 300.);
    let pcm: Vec<u8> = (0..rate * 50).flat_map(|i| (((i as f32 * hz * std::f32::consts::TAU / rate as f32).sin() * 3000.) as i16).to_le_bytes()).collect();
    let n = pcm.len() as u32;
    let mut wav = b"RIFF".to_vec();
    wav.extend((n + 36).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * 2).to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend(n.to_le_bytes());
    wav.extend(pcm);
    let path = std::env::temp_dir().join("music-party - 测试音.wav");
    std::fs::write(&path, wav).expect("写不了临时文件");
    let tune = Tune::read(&path).expect("读不了刚写的文件");
    println!("歌名 {}，歌手 {}，{} 字节", tune.name, tune.artist, tune.size);
    let (flow, from) = (std::sync::Arc::new(Flow::default()), Instant::now());
    let put = async {
        let r = b.cloud_put(&tune, &flow).await;
        flow.stop();
        r
    };
    let look = async {
        let mut seen = vec![];
        while !flow.stopped() {
            if seen.last() != Some(&flow.sent()) { seen.push(flow.sent()) }
            nap(50).await
        }
        seen
    };
    let (made, seen) = futures_util::future::join(put, look).await;
    std::fs::remove_file(&path).ok();
    println!("进度 {seen:?}，用了 {} 毫秒", from.elapsed().as_millis());
    say("上传", &made, |id| format!("编号 {id}"));
    if matches!(made, Err(Error::Login | Error::Risk(_))) {
        return;
    }
    nap(1500).await;
    let now = b.cloud(0).await;
    say("云盘", &now, |p| format!("{} 首，占用 {} 字节", p.count, p.size));
    let Ok(now) = now else { return };
    let new: Vec<_> = now.files.iter().filter(|f| !old.files.contains_key(f.0)).map(|f| (*f.0, *f.1)).collect();
    println!("多出来 {new:?}");
    let [(song, (key, size))] = new[..] else { return println!("STOP 不是正好多一首，不删") };
    let ours = now.songs.iter().find(|s| s.id == song).is_some_and(|s| s.name == tune.name) && size == tune.size;
    println!("{} 名字和大小对得上，编号一致 {}", if ours { "PASS" } else { "FAIL" }, made.as_ref() == Ok(&key));
    if !ours {
        return println!("STOP 认不准，不删");
    }
    nap(800).await;
    source(b, song).await;
    nap(800).await;
    say("删除", &b.cloud_drop(key).await, |_| "成功".into());
    nap(1500).await;
    say("删后", &b.cloud(0).await, |p| format!("{} 首，还在 {}", p.count, p.files.contains_key(&song)));
}

fn main() {
    // `crash thread|main|memory`：不登录，看出错时有没有记下来
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "crash") {
        return crash::run(args.get(i + 1).map_or("", |s| s));
    }
    let write = std::env::args().any(|a| a == "write");
    runtime().block_on(async {
        let gap = || tokio::time::sleep(Duration::from_millis(900));
        let accounts = account::list();
        println!("账号 {} 个", accounts.len());
        let has = |w: &str| std::env::args().any(|a| a == w);
        if has("join-pair") || has("match-once") {
            let find = |k: &str| accounts.iter().find(|a| a.0 == k).map(|(_, a)| Api::new(Some(a)));
            let Some(b) = find("b") else { return println!("没有 b 号") };
            if has("join-pair") {
                let Some(a) = find("a") else { return println!("没有 a 号") };
                return entry::pair(&a, &b).await;
            }
            return entry::once(&b).await;
        }
        if has("open") || has("close") {
            let Some((_, b)) = accounts.iter().find(|a| a.0 == "b") else { return println!("没有 b 号") };
            return hold(&Api::new(Some(b)), has("open")).await;
        }
        if has("hello") {
            let find = |k: &str| accounts.iter().find(|a| a.0 == k).map(|(_, a)| Api::new(Some(a)));
            let (Some(a), Some(b)) = (find("a"), find("b")) else { return println!("需要两个账号") };
            say("a 发给 b", &a.send_private(b.me, "测试一下提醒").await, |_| "成功".into());
            return unread(&a, &b).await;
        }
        // 把一张图放进剪贴板。只在远程会话里跑，不要在桌面会话里跑，会冲掉用户复制的东西
        if has("clip") {
            let p = music_party::core::media::Pic::read(std::path::Path::new(&std::env::args().next_back().unwrap()));
            return println!("放进剪贴板：{:?}", p.and_then(|p| music_party::core::clip::picture(&p)));
        }
        // 只读：a、b 互相看在不在线
        if has("presence") {
            let find = |k: &str| accounts.iter().find(|a| a.0 == k).map(|(_, a)| Api::new(Some(a)));
            let (Some(a), Some(b)) = (find("a"), find("b")) else { return println!("需要两个账号") };
            for (n, from, to) in [("b 看 a", &b, &a), ("a 看 b", &a, &b)] {
                println!("—— {n} ——");
                if let Err(e) = music_party::core::shape::presence(from, to.me).await { return println!("STOP {e}") }
            }
            return;
        }
        // 只读：私信的字段结构，不打印任何文字、名字、编号
        if has("dm-shape") {
            for (n, acc) in &accounts {
                println!("—— {n} ——");
                if let Err(e) = music_party::core::shape::dms(&Api::new(Some(acc)), 8).await { return println!("STOP {e}") }
            }
            return;
        }
        // 只读：卡片链接的样子（只留路径和参数名）、往前翻记录、用界面同样的解析走一遍
        if has("dm-links") {
            for (n, acc) in &accounts {
                println!("—— {n} ——");
                if let Err(e) = music_party::core::shape::dm_links(&Api::new(Some(acc)), 7).await { return println!("STOP {e}") }
            }
            return;
        }
        // 只读：多人一起听邀请卡片的结构
        if has("dm-invites") {
            for (n, acc) in &accounts {
                println!("—— {n} ——");
                if let Err(e) = music_party::core::shape::dm_invites(&Api::new(Some(acc)), 8).await { return println!("STOP {e}") }
            }
            return;
        }
        // 只叫出 QQ 的选人窗口，内容是测试文字；要在桌面会话里跑
        if has("qq-share") {
            return println!("交给 QQ：{}", music_party::core::share::to_qq("测试文字，不用发送，关掉就行 🎧\n第二行 a&b=1"));
        }
        if has("follows") {
            for (n, acc) in &accounts {
                println!("—— {n} ——");
                if let Err(e) = music_party::core::shape::follows(&Api::new(Some(acc))).await { return println!("STOP {e}") }
            }
            return;
        }
        // 会真发一张卡片，要先经用户同意
        if has("invite-once") {
            let find = |k: &str| accounts.iter().find(|a| a.0 == k).map(|(_, a)| Api::new(Some(a)));
            let (Some(a), Some(b)) = (find("a"), find("b")) else { return println!("需要两个账号") };
            return music_party::core::shape::invite_once(&b, a.me).await;
        }
        if has("dm-kinds") {
            for (n, acc) in &accounts {
                println!("—— {n} ——");
                if let Err(e) = music_party::core::shape::dm_kinds(&Api::new(Some(acc)), 8).await { return println!("STOP {e}") }
            }
            return;
        }
        if has("third") {
            for (n, acc) in &accounts {
                let a = Api::new(Some(acc));
                third(n, &a).await
            }
            return;
        }
        if has("keep") {
            let Some((_, acc)) = accounts.iter().find(|a| a.0 == "b") else { return println!("没有 b 号") };
            return keep(&Api::new(Some(acc))).await;
        }
        if has("push-gap") {
            let Some((_, acc)) = accounts.iter().find(|a| a.0 == "b") else { return println!("没有 b 号") };
            return push_gap(&mut Api::new(Some(acc))).await;
        }
        if has("people") {
            let find = |k: &str| accounts.iter().find(|a| a.0 == k).map(|(_, a)| Api::new(Some(a)));
            let (Some(a), Some(b)) = (find("a"), find("b")) else { return println!("需要两个账号") };
            return people(&b, a.me).await;
        }
        if has("singer") {
            let Some((_, b)) = accounts.iter().find(|a| a.0 == "b") else { return println!("没有 b 号") };
            return singer(&Api::new(Some(b))).await;
        }
        if has("listened") {
            // 只读：上报前后各跑一次，对比有没有计入
            let Some((_, b)) = accounts.iter().find(|a| a.0 == "b") else { return println!("没有 b 号") };
            let b = Api::new(Some(b));
            let me = b.me;
            let line = |s: &music_party::core::model::Song| format!("{} {}", s.id, s.name);
            say("最近播放", &b.recent().await, |l| format!("{} 首；{}", l.len(), l.iter().take(4).map(|h| format!("{} @{}", line(&h.song), h.at / 1000)).collect::<Vec<_>>().join(" | ")));
            nap(600).await;
            for week in [true, false] {
                say(if week { "本周排行" } else { "全部排行" }, &b.rank(me, week).await, |l| format!("{} 首，共 {} 次；{}", l.len(), l.iter().map(|x| x.1).sum::<u64>(), l.iter().take(12).map(|(s, n)| format!("{} ×{n}", line(s))).collect::<Vec<_>>().join(" | ")));
                nap(600).await
            }
            say("累计首数", &b.profile(me).await, |p| p.heard.to_string());
            nap(600).await;
            say("足迹累计", &b.listened().await, |v| v.to_string().chars().take(500).collect());
            return;
        }
        if has("roam") {
            // 只读：漫游取三次看有没有重复，再看这些歌的逐字歌词；不显示歌词内容
            let Some((_, b)) = accounts.iter().find(|a| a.0 == "b") else { return println!("没有 b 号") };
            let b = Api::new(Some(b));
            let (ids, mut all) = (std::cell::RefCell::new(std::collections::HashSet::new()), vec![]);
            for _ in 0..3 {
                let r = b.roam().await;
                if !say("漫游", &r, |l| format!("{} 首，没重复的 {}，有封面 {}，有时长 {}，可放 {}", l.len(), l.iter().filter(|s| ids.borrow_mut().insert(s.id)).count(), l.iter().filter(|s| !s.cover.is_empty()).count(), l.iter().filter(|s| s.ms > 0).count(), l.iter().filter(|s| !s.dead).count())) {
                    return;
                }
                all.extend(r.unwrap_or_default());
                nap(700).await
            }
            for id in all.iter().map(|s| s.id).take(6).chain([442682]) {
                say("歌词", &b.lyric(id).await, |l| {
                    let w: Vec<_> = l.iter().filter(|l| !l.words.is_empty()).collect();
                    let odd = w.iter().filter(|l| l.words.windows(2).any(|p| p[0].at > p[1].at) || l.words[0].at.abs_diff(l.at) > 50).count();
                    format!("{} 句，逐字 {}，译文 {}，时间不顺的 {odd}", l.len(), w.len(), l.iter().filter(|l| !l.tr.is_empty()).count())
                });
                nap(500).await
            }
            return;
        }
        if has("shelves") {
            let find = |k: &str| accounts.iter().find(|a| a.0 == k).map(|(_, a)| Api::new(Some(a)));
            let (Some(a), Some(b)) = (find("a"), find("b")) else { return println!("需要两个账号") };
            return shelves(&b, a.me).await;
        }
        if has("add") {
            let Some((_, b)) = accounts.iter().find(|a| a.0 == "b") else { return println!("没有 b 号") };
            return add_one(&Api::new(Some(b))).await;
        }
        if has("cut") || has("make") || has("recent") || has("private") || has("notes") || has("floor") || has("edit-list") || has("media") || has("moving") || has("note-write") || has("star-write") || has("cloud-write") {
            let Some((_, b)) = accounts.iter().find(|a| a.0 == "b") else { return println!("没有 b 号") };
            let b = Api::new(Some(b));
            if has("recent") {
                say("最近播放", &b.recent().await, |l| format!("{} 首，有时间 {}，新的在前 {}", l.len(), l.iter().all(|h| h.at > 0), l.windows(2).all(|w| w[0].at >= w[1].at)));
                return;
            }
            if has("cloud-write") {
                return write_cloud(&b).await;
            }
            if has("star-write") {
                return write_star(&b).await;
            }
            if has("moving") {
                let Some((_, a)) = accounts.iter().find(|a| a.0 == "a") else { return println!("没有 a 号") };
                return moving(&Api::new(Some(a)), &b).await;
            }
            if has("media") {
                return media(&b).await;
            }
            if has("edit-list") {
                return edit_list(&b).await;
            }
            if has("note-write") {
                return write_note(&b).await;
            }
            if has("floor") {
                // 只读：楼中楼、搜索建议，以及“最新”是不是真按时间
                let hot = b.comments(442682, true, 1, "").await;
                let top = hot.as_ref().ok().and_then(|h| h.0.iter().max_by_key(|m| m.replies)).cloned().unwrap_or_default();
                println!("     回复最多的一条有 {} 条", top.replies);
                nap(700).await;
                let mut from = -1;
                for _ in 0..2 {
                    let r = b.replies(442682, top.id, from).await;
                    say("回复", &r, |(l, next)| format!("{} 条，时间 {}，回复这层的 {}，下一页 {}", l.len(), l.iter().map(|m| m.when.clone()).take(4).collect::<Vec<_>>().join(" / "), l.iter().filter(|m| m.quote_id == top.id).count(), next.is_some()));
                    nap(700).await;
                    let Some(n) = r.ok().and_then(|r| r.1) else { break };
                    from = n
                }
                say("最新", &b.comments(442682, false, 1, "").await, |l| l.0.iter().map(|m| m.when.clone()).take(5).collect::<Vec<_>>().join(" / "));
                nap(700).await;
                for w in ["初星", "zhou"] {
                    say("建议", &b.suggest(w).await, |l| format!("{} 个", l.len()));
                    nap(700).await
                }
                return;
            }
            if has("notes") {
                // 只读：热门和最新各两页
                for hot in [true, false] {
                    let ids = std::cell::RefCell::new(std::collections::HashSet::new());
                    let mut from = String::new();
                    for page in [1, 2] {
                        let r = b.comments(442682, hot, page, &from).await;
                        from = r.as_ref().ok().and_then(|r| r.2.clone()).unwrap_or_default();
                        say(if hot { "热门评论" } else { "最新评论" }, &r, |(l, n, more)| {
                            let new = l.iter().filter(|m| ids.borrow_mut().insert(m.id)).count();
                            let has = |f: fn(&music_party::core::model::Comment) -> bool| l.iter().filter(|m| f(m)).count();
                            format!("取到 {}，没重复的 {new}，共 {n}，还有 {}；有头像 {}，有时间 {}，有引用 {}", l.len(), more.is_some(), has(|m| !m.avatar.is_empty()), has(|m| !m.when.is_empty()), has(|m| m.quote.is_some()))
                        });
                        nap(600).await;
                    }
                }
                return;
            }
            if has("private") {
                let own = b.my_playlists().await.map(|l| l.0).unwrap_or_default();
                for c in own.iter().filter(|c| c.name == "试建歌单") {
                    say("仅自己可见", &b.is_private(c.id).await, |p| p.to_string());
                }
                return;
            }
            return change_list(&b, has("make")).await;
        }
        if has("find") {
            let Some((_, b)) = accounts.iter().find(|a| a.0 == "b") else { return println!("没有 b 号") };
            return find_all(&Api::new(Some(b))).await;
        }
        if has("unread") {
            let find = |k: &str| accounts.iter().find(|a| a.0 == k).map(|(_, a)| Api::new(Some(a)));
            let (Some(a), Some(b)) = (find("a"), find("b")) else { return println!("需要两个账号") };
            return unread(&a, &b).await;
        }
        if has("dm") {
            let find = |k: &str| accounts.iter().find(|a| a.0 == k).map(|(_, a)| Api::new(Some(a)));
            let (Some(a), Some(b)) = (find("a"), find("b")) else { return println!("需要两个账号") };
            return dm(&a, &b).await;
        }
        #[cfg(feature = "shot")]
        if has("flow") {
            // 里面自己等网络线程，不能在它上面跑
            let _ = std::thread::spawn(flow::run).join();
            return;
        }
        #[cfg(windows)]
        if has("note") {
            return show_note().await;
        }
        if has("talk") {
            let Some((_, b)) = accounts.iter().find(|a| a.0 == "b") else { return println!("没有 b 号") };
            return talk(&Api::new(Some(b))).await;
        }
        if has("kept") {
            let find = |k: &str| accounts.iter().find(|a| a.0 == k).map(|(_, a)| Api::new(Some(a)));
            let (Some(a), Some(b)) = (find("a"), find("b")) else { return println!("需要两个账号") };
            return kept(&a, &b).await;
        }
        if has("live") {
            let Some((_, b)) = accounts.iter().find(|a| a.0 == "b") else { return println!("没有 b 号") };
            return live(&Api::new(Some(b))).await;
        }
        if has("listen") {
            let Some((_, b)) = accounts.iter().find(|a| a.0 == "b") else { return println!("没有 b 号") };
            if let Err(e) = listen(&Api::new(Some(b)), has("skip")).await {
                println!("STOP {e}")
            }
            return;
        }
        if has("room") || has("change") {
            let Some((_, b)) = accounts.iter().find(|a| a.0 == "b") else { return println!("没有 b 号") };
            return sync(&Api::new(Some(b)), has("change")).await;
        }
        let Some((_, first)) = accounts.first() else { return };
        let a = Api::new(Some(first));
        if std::env::args().any(|a| a == "url") {
            return source(&a, 442682).await;
        }
        if std::env::args().any(|a| a == "gain") {
            return music_party::core::shape::gains(&a, &[1971144922, 442682, 442760, 2150216919, 1901371647, 27808044], "exhigh").await;
        }
        #[cfg(feature = "shot")]
        if std::env::args().any(|a| a == "stream") {
            return flow::live(&a, 1971144922).await;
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
        say("搜歌手", &a.search("久石譲", 1, 0).await, |h| h.cards.len().to_string());
        say("热搜", &a.hot_words().await, |s| s.len().to_string());
        gap().await;
        say("喜欢", &a.likes().await, |s| s.len().to_string());
        say("私信", &a.chats(0).await, |(s, _)| s.len().to_string());
        say("歌手", &a.artist(3701).await, |p| format!("{} {} 首", !p.card.name.is_empty(), p.songs.len()));
        gap().await;
        let id = 442682;
        say("歌词", &a.lyric(1971144922).await, |l| format!("{} 行，有译文 {}", l.len(), l.iter().filter(|l| !l.tr.is_empty()).count()));
        say("评论", &a.comments(id, true, 1, "").await, |c| c.0.len().to_string());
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
            let q = api.queue(&room.id, 0).await.map(|q| q.0);
            say("待播", &q, |q| q.len().to_string());
            if let Some(p) = q.ok().and_then(|q| q.into_iter().find(|p| p.song_id == 442760)) {
                say("撤回", &api.operate(&room.id, Op::Remove, p.song_id, p.biz_id).await, |_| "成功".into());
            }
            gap().await;
            say("成员", &api.members(&room.id).await, |m| m.len().to_string());
            say("聊天记录", &api.talks(&room.id, "").await.map(|t| t.0), |t| t.len().to_string());
            say("退房", &api.leave_room(&room.id).await, |_| "成功".into());
            gap().await;
            say("已离开", &api.room().await, |r| r.is_none().to_string());
            break;
        }
    });
}

/// 弹一条演示通知，把点了什么、回复了什么打印出来。不登录，也不发给任何人
#[cfg(windows)]
async fn show_note() {
    use music_party::core::desk::{Desk, Note, forget, replies};
    let (to, mut acts) = tokio::sync::mpsc::unbounded_channel();
    let Some(d) = Desk::start(0, to) else { return println!("没有托盘") };
    let n = |key, text: &str| Note { key, me: 1, title: "南桥".into(), text: text.into(), face: std::env::current_dir().ok().map(|d| d.join("assets/icon.png")), reply: true };
    d.note(n(1102, "旧的一条，会被盖掉"));
    nap(1500).await;
    d.note(n(1102, "到桥边了吗？<b>&"));
    let end = Instant::now() + Duration::from_secs(20);
    while let Ok(Some(a)) = tokio::time::timeout(end.saturating_duration_since(Instant::now()), acts.recv()).await {
        println!("{a:?} {:?}", replies())
    }
    drop(d);
    nap(800).await;
    forget()
}
