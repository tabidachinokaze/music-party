//! 手工联调，两个子命令均会写入真实账号。只退出本次测试的房间，不发消息、不播放。
use music_party::core::{
    api::{Api, Error, Res},
    matching::{Entry, Outcome, Permit, Phase},
    notice::{self, Notice},
    room::Invite,
};
use std::time::{Duration, Instant};
use tokio::time::{timeout, timeout_at};

const SONG: u64 = 442682;

async fn idle(a: &Api) -> Res<()> {
    if a.account().await?.0 != a.me {
        return Err(Error::Login);
    }
    if a.room().await?.is_some() {
        return Err(Error::Denied("账号已在房间中，保持原样".into()));
    }
    Ok(())
}

async fn finish(a: &Api, slot: &str, id: &str) {
    match a.room().await {
        Ok(None) => return println!("PASS {slot} 已不在房间"),
        Ok(Some(r)) if r.id != id => return println!("STOP {slot} 已在其他房间，不退出"),
        Err(e) => println!("WARN {slot} 查询失败（{e}），只对测试房间退出一次"),
        _ => {}
    }
    if let Err(e) = a.leave_room(id).await {
        println!("WARN {slot} 退房回执 {e}");
    }
    match a.room().await {
        Ok(None) => println!("PASS {slot} 已退房，复查为空"),
        Ok(Some(r)) if r.id != id => println!("STOP {slot} 在其他房间，保持原样"),
        Ok(_) => println!("FAIL {slot} 仍在测试房间"),
        Err(e) => println!("FAIL {slot} 未能复核退出结果 {e}"),
    }
}

async fn invited(a: &Api, b: &Api, link: &str) -> Res<()> {
    let invite = Invite::find(link).map_err(|m| Error::Denied(m.into()))?;
    if !b.peek(&invite).await?.open || b.room().await?.is_some() {
        return Err(Error::Denied("邀请不可用或 b 号已在房间".into()));
    }
    println!("PASS 预览可加入");
    let room = b.join_room(&invite.room, Some(&invite.from), Permit::default()).await?;
    println!("PASS 邀请确认成功，目标房间一致，类型 {}", room.kind_name());
    let host = a.room().await?.filter(|r| r.id == room.id).ok_or(Error::Unknown("房主状态有变".into()))?;
    let guest = b.room().await?.filter(|r| r.id == room.id).ok_or(Error::Unknown("加入状态未确认".into()))?;
    println!("PASS 双方在同一房间，在线 {} / {}，均有时间线 {}", host.online, guest.online, host.now.is_some() && guest.now.is_some());
    Ok(())
}

pub(super) async fn pair(a: &Api, b: &Api) {
    if a.me == b.me {
        return println!("STOP 需要两个不同账号");
    }
    if let Err(e) = idle(b).await {
        return println!("STOP b {e}");
    }
    if let Err(e) = idle(a).await {
        return println!("STOP a {e}");
    }
    let room = match a.create_room(SONG, true).await {
        Ok(r) => r,
        Err(e) => {
            println!("FAIL 建私密房 {e}");
            if matches!(e, Error::Unknown(_))
                && let Ok(Some(r)) = a.room().await
                && r.private
                && r.owner == a.me
                && r.now.is_some_and(|s| s.song_id == SONG)
            {
                finish(a, "a", &r.id).await
            }
            return;
        }
    };
    if room.private && room.owner == a.me {
        println!("PASS a 私密房已创建，b 尝试加入一次");
        if let Err(e) = invited(a, b, &room.invite_url(a.me)).await {
            println!("FAIL 邀请联调 {e}");
        }
        finish(b, "b", &room.id).await;
    } else {
        println!("STOP 创建结果与预期不符");
    }
    finish(a, "a", &room.id).await;
}

async fn matched(b: &Api, id: &str) -> Res<()> {
    if let Some(r) = b.room().await? {
        if r.id != id {
            return Err(Error::Denied("账号已在其他房间".into()));
        }
    } else {
        b.join_room(id, None, Permit::default()).await?;
        println!("PASS 匹配确认回执和快照一致");
    }
    let room = b.room().await?.filter(|r| r.id == id).ok_or(Error::Unknown("未确认匹配房间".into()))?;
    println!("PASS 匹配后状态复查，{}，在线 {}，有时间线 {}", room.kind_name(), room.online, room.now.is_some());
    Ok(())
}

pub(super) async fn once(b: &Api) {
    if let Err(e) = idle(b).await {
        return println!("STOP b {e}");
    }
    let mut feed = notice::feed(b.clone());
    match timeout(Duration::from_secs(18), feed.rx.recv()).await {
        Ok(Some(Notice::On)) => println!("PASS b 通知已连接"),
        Ok(Some(Notice::Off(e))) => return println!("STOP 通知未连上 {e}"),
        _ => return println!("STOP 通知未就绪"),
    }
    if !matches!(b.room().await, Ok(None)) {
        return println!("STOP 未确认 b 空闲");
    }
    let mut entry = Entry::default();
    entry.next(Phase::Submitting(vec![]));
    let window = match b.start_match(SONG, entry.permit.clone()).await {
        Ok(w) => w,
        Err(e) => {
            println!("FAIL 匹配提交 {e}，已发送 {}", entry.permit.sent().is_some());
            if matches!(e, Error::Unknown(_)) && entry.permit.sent().is_some() {
                println!("取消等待 {:?}", b.cancel_match().await);
            }
            return println!("复查 b 空闲 {}", matches!(b.room().await, Ok(None)));
        }
    };
    println!("PASS 提交一次，最长等待 {:?}，有开始时间 {}", window.deadline - window.sent, window.start_ms.is_some());
    entry.submitted(window);
    let mut cancel = true;
    loop {
        match timeout_at(window.deadline.into(), feed.rx.recv()).await {
            Ok(Some(Notice::Match(signal))) if Instant::now() < window.deadline => {
                println!("收到匹配事件，有开始时间 {}，有发送时间 {}", signal.start_ms.is_some(), signal.sent_ms.is_some());
                match entry.receive(signal) {
                    Some(Outcome::Ready(id)) => {
                        println!("PASS 等到待确认通知，用时 {:.2} 秒", window.sent.elapsed().as_secs_f32());
                        if let Err(e) = matched(b, &id).await {
                            println!("FAIL 确认匹配 {e}");
                        }
                        finish(b, "b", &id).await;
                        return;
                    }
                    Some(Outcome::Failed(why)) => {
                        println!("未匹配到同好 {why}");
                        cancel = false;
                        break;
                    }
                    None => println!("忽略不属于本次匹配的通知"),
                }
            }
            Ok(Some(Notice::News(_) | Notice::On)) => continue,
            Ok(Some(Notice::Off(e))) => {
                println!("通知断开 {e}");
                break;
            }
            _ => {
                println!("等待结束，未收到有效待确认通知");
                break;
            }
        }
    }
    if cancel {
        println!("取消等待 {:?}", b.cancel_match().await);
    }
    println!("复查 b 空闲 {}", matches!(b.room().await, Ok(None)));
}
