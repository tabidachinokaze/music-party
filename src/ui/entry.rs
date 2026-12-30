//! 主动入房。预览与检查不改变播放，只有目标房间确认成功才切到现场。
use crate::core::tongue::tr;
use crate::tf;
use super::shell::{Dialog, Lobby, Page, Shell};
use crate::core::{
    api::{self, Error, Res},
    matching::{Outcome, Phase, Signal, Window},
    model::Song,
    room::{Invite, Room},
};
use futures_util::{
    FutureExt,
    future::{BoxFuture, Shared, join_all},
};
use gpui_kit::{Context, Window as Frame};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};
use tokio::{sync::oneshot, task::JoinHandle, time::timeout_at};

pub(super) type Submission = Shared<BoxFuture<'static, Res<Window>>>;

struct Cancellation {
    submit_deadline: Instant,
    job: JoinHandle<()>,
}

/// 窗口销毁后仍由 main 持有。只等已安排的取消，不等后续查房或其他界面任务。
#[derive(Clone, Default)]
pub struct MatchCancellations(Rc<RefCell<Vec<Cancellation>>>);

impl MatchCancellations {
    fn start(
        &self,
        submission: Option<(Submission, Instant)>,
        request: impl Future<Output = Res<()>> + Send + 'static,
    ) -> oneshot::Receiver<Res<()>> {
        let (tx, rx) = oneshot::channel();
        // 退出时界面可能不再处理提交回包。后台接着等同一次提交，超时也要尝试取消。
        let submit_deadline = submission.as_ref().map_or_else(Instant::now, |(_, sent)| *sent + Duration::from_millis(api::REQUEST_TIMEOUT_MS));
        let job = api::runtime().spawn(async move {
            if let Some((submit, _)) = submission
                && let Ok(result) = timeout_at(submit_deadline.into(), submit).await
                && !needs_cancel(&result)
            {
                let _ = tx.send(Ok(()));
                return;
            }
            let _ = tx.send(request.await);
        });
        let mut jobs = self.0.borrow_mut();
        jobs.retain(|c| !c.job.is_finished());
        jobs.push(Cancellation { submit_deadline, job });
        rx
    }

    /// GPUI 的退出回调最多等 200 毫秒，短于 API 请求间隔。窗口关闭后再限时收尾。
    pub fn finish(self, grace: Duration) {
        let mut jobs = self.0.take();
        jobs.retain(|c| !c.job.is_finished());
        let Some(last_submit) = jobs.iter().map(|c| c.submit_deadline).max() else { return };
        let deadline = last_submit.max(Instant::now()) + grace;
        api::runtime().block_on(async {
            let _ = timeout_at(deadline.into(), join_all(jobs.into_iter().map(|c| c.job))).await;
        });
    }
}

fn needs_cancel(result: &Res<Window>) -> bool {
    matches!(result, Ok(_) | Err(Error::Unknown(_)))
}

pub(super) const GONE: &str = "这个邀请已经失效了，请朋友重新发一个";

impl Shell {
    pub(super) fn join_invite(&mut self, cx: &mut Context<Self>) {
        let Some(Ok((i, p))) = &self.invite_in else { return };
        if !p.open || self.lobby != Lobby::Invite {
            return;
        }
        self.check_entry(Some(i.clone()), cx)
    }

    pub(super) fn match_song(&mut self, cx: &mut Context<Self>) {
        if self.lobby != Lobby::Match || self.entry.busy() || self.room.is_some() {
            return;
        }
        if self.entry.remaining(Instant::now()) > 0 {
            return;
        }
        if !self.notice_on {
            return self.tell(tr("匹配需要通知连接，请连接后再试"), cx);
        }
        let Some(song) = self.opening().filter(|s| s.id != 0 && !s.dead) else { return self.tell(tr("先选一首歌"), cx) };
        self.seed = Some(song);
        self.check_entry(None, cx)
    }

    fn check_entry(&mut self, invite: Option<Invite>, cx: &mut Context<Self>) {
        if self.room.is_some() || self.entry.busy() || self.busy.contains("create") || self.busy.contains("logout") {
            return;
        }
        let seq = self.entry.next(Phase::Checking);
        self.entry_note.clear();
        let a = self.api.clone();
        self.run(cx, async move { a.room().await }, move |t, result, cx| {
            if t.entry.seq != seq {
                return;
            }
            match result {
                Ok(Some(r)) => t.existing(r, invite.as_ref().map(|i| i.room.as_str()), cx),
                Ok(None) => match invite {
                    Some(i) => t.confirm_entry(i.room, Some(i.from), cx),
                    None => t.submit_match(cx),
                },
                Err(e) => t.entry_error(e, cx),
            }
        });
        cx.notify()
    }

    fn existing(&mut self, room: Room, target: Option<&str>, cx: &mut Context<Self>) {
        if target == Some(&room.id) {
            self.joined(room, cx)
        } else {
            self.enter(room, cx);
            self.tell(tr("你已经在另一间房里，已接上。离开后才能加入新房间"), cx)
        }
    }

    fn joined(&mut self, room: Room, cx: &mut Context<Self>) {
        let matched_with = if self.lobby == Lobby::Match { self.seed.take() } else { None };
        self.open_room = false;
        self.listen_in(room, cx);
        self.matched_with = matched_with;
        self.tell(tr("已加入房间"), cx)
    }

    fn entry_error(&mut self, error: Error, cx: &mut Context<Self>) {
        self.entry.next(Phase::Idle);
        self.entry_note = error.to_string();
        self.fail(error, cx)
    }

    fn confirm_entry(&mut self, id: String, inviter: Option<String>, cx: &mut Context<Self>) {
        let seq = self.entry.next(Phase::Joining);
        let (a, permit, target) = (self.api.clone(), self.entry.permit.clone(), id.clone());
        let join = async move {
            // 等匹配的这段时间，用户可能在另一台设备进房了。
            if inviter.is_none()
                && let Some(r) = a.room().await?
            {
                return Ok(r);
            }
            a.join_room(&id, inviter.as_deref(), permit).await
        };
        self.run(cx, join, move |t, result, cx| {
            if t.entry.seq != seq {
                return;
            }
            match result {
                Ok(r) => t.existing(r, Some(&target), cx),
                Err(Error::Unknown(_)) if t.entry.permit.sent().is_some() => {
                    t.reconcile(Some(target), false, tr("未能确认加入，请查看房间状态").into(), cx)
                }
                Err(e) => t.entry_error(e, cx),
            }
        });
        cx.notify()
    }

    fn submit_match(&mut self, cx: &mut Context<Self>) {
        if !self.notice_on {
            return self.entry_error(Error::Denied(tr("通知连接已断开，请稍后再试").into()), cx);
        }
        let Some(song) = self.seed.as_ref().map(|s| s.id) else {
            return self.entry_error(Error::Denied(tr("请重新选一首歌").into()), cx);
        };
        let seq = self.entry.next(Phase::Submitting(vec![]));
        let (a, permit) = (self.api.clone(), self.entry.permit.clone());
        let submit = async move { a.start_match(song, permit).await }.boxed().shared();
        self.submission = Some(submit.clone());
        self.run(cx, submit, move |t, result, cx| {
            if t.entry.seq != seq {
                return;
            }
            t.submission = None;
            if matches!(t.entry.phase, Phase::Stopping) {
                // 提交已经在途，先收回包再取消，不能让取消先于提交到达。
                let cancel = needs_cancel(&result);
                if let Ok(w) = result {
                    t.entry.phase = Phase::Waiting(w)
                }
                return t.reconcile(None, cancel, t.entry_note.clone(), cx);
            }
            match result {
                Ok(w) => {
                    let early = t.entry.submitted(w);
                    if Instant::now() >= w.deadline {
                        t.stop_match(tr("匹配超时，可以换首歌再试"), cx)
                    } else if let Some(outcome) = early {
                        t.match_outcome(outcome, cx)
                    }
                }
                Err(Error::Unknown(_)) if t.entry.permit.sent().is_some() => t.reconcile(None, true, tr("没有收到匹配回执，已停止等待").into(), cx),
                Err(e) => t.entry_error(e, cx),
            }
        });
    }

    pub(super) fn match_signal(&mut self, signal: Signal, cx: &mut Context<Self>) {
        if let Phase::Waiting(w) = self.entry.phase
            && Instant::now() >= w.deadline
        {
            return self.stop_match(tr("匹配超时，可以换首歌再试"), cx);
        }
        if let Some(outcome) = self.entry.receive(signal) {
            self.match_outcome(outcome, cx)
        }
    }

    fn match_outcome(&mut self, outcome: Outcome, cx: &mut Context<Self>) {
        match outcome {
            Outcome::Ready(id) => self.confirm_entry(id, None, cx),
            Outcome::Failed(why) => {
                let mut msg = tr("这次没匹配到同好，换首歌试试").to_string();
                if !why.is_empty() {
                    msg.push_str(&tf!("（{}）", why))
                }
                self.entry_error(Error::Denied(msg), cx)
            }
        }
    }

    pub(super) fn match_tick(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        if self.entry.countdown(now) && self.lobby == Lobby::Match && self.page == Page::Room {
            cx.notify()
        }
        let Phase::Waiting(w) = self.entry.phase else { return };
        if now >= w.deadline {
            self.stop_match(tr("匹配超时，可以换首歌再试"), cx)
        } else if self.api.offline && now.duration_since(w.sent) >= Duration::from_secs(4) {
            self.match_signal(Signal { outcome: Outcome::Ready("room_demo".into()), received: now, start_ms: None, sent_ms: None }, cx)
        } else if self.page == Page::Room {
            cx.notify()
        }
    }

    pub(super) fn stop_match(&mut self, why: &str, cx: &mut Context<Self>) {
        if self.lobby != Lobby::Match {
            return;
        }
        match self.entry.phase {
            Phase::Checking | Phase::Submitting(_) => {
                self.entry.permit.revoke();
                self.entry_note = why.into();
                if self.entry.permit.sent().is_some() {
                    self.entry.phase = Phase::Stopping;
                } else {
                    self.submission = None;
                    self.entry.interrupt();
                }
                cx.notify()
            }
            Phase::Waiting(_) => self.reconcile(None, true, why.into(), cx),
            _ => {}
        }
    }

    /// 未知结果只核对一次，不重复提交。取消接口没有尝试编号，等它返回才能开始下一轮。
    fn reconcile(&mut self, target: Option<String>, cancel: bool, message: String, cx: &mut Context<Self>) {
        let cancellation = if cancel {
            self.entry.interrupt();
            self.entry.phase = Phase::Stopping;
            let a = self.api.clone();
            Some(self.cancellations.start(None, async move { a.cancel_match().await }))
        } else {
            // 提交已明确被拒绝，或仅需核对加入结果，没有旧匹配要等。
            self.entry.next(Phase::Verifying);
            None
        };
        let (seq, a) = (self.entry.seq, self.api.clone());
        let check = async move {
            let cancelled = match cancellation {
                Some(rx) => rx.await.unwrap_or_else(|_| Err(Error::Unknown(tr("未收到取消回执").into()))),
                None => Ok(()),
            };
            (cancelled, a.room().await)
        };
        self.run(cx, check, move |t, (cancelled, status), cx| {
            if t.entry.seq != seq {
                return;
            }
            t.entry.next(Phase::Idle);
            match status {
                Ok(Some(room)) => t.existing(room, target.as_deref(), cx),
                Err(e) => t.entry_error(e, cx),
                Ok(None) => {
                    if let Err(e) = cancelled {
                        t.entry_note = tf!("已停止等待，未确认服务端取消。{}", e);
                        t.fail(e, cx)
                    } else {
                        if cancel {
                            t.entry.cancelled();
                        }
                        t.entry_note = message;
                        if t.page != Page::Room {
                            t.tell(t.entry_note.clone(), cx)
                        }
                    }
                }
            }
        });
        cx.notify()
    }

    /// 已经在一间房里，又点了别的房间的邀请：先看看那边还开着没有，再问要不要换过去
    pub(super) fn ask_switch(&mut self, url: &str, cx: &mut Context<Self>) {
        let Ok(i) = Invite::find(url) else { return };
        self.switching = Some((i.clone(), None));
        self.dialog = Some(Dialog::Switch);
        let (a, ask) = (self.api.clone(), i.clone());
        self.run(cx, async move { a.peek(&ask).await }, move |t, r, cx| {
            if let Some((_, seen)) = t.switching.as_mut().filter(|s| s.0 == i) {
                *seen = Some(match r {
                    Ok(p) if p.open => Ok(p),
                    Ok(_) => Err(tr(GONE).into()),
                    Err(e) => Err(e.to_string()),
                });
                cx.notify()
            }
        });
        cx.notify()
    }
    /// 用户确认后才退出现在的房间，接着加入另一间
    pub(super) fn switch_room(&mut self, window: &mut Frame, cx: &mut Context<Self>) {
        if self.entry.busy() || self.busy.contains("leave") {
            return;
        }
        let Some((i, Some(Ok(_)))) = self.switching.clone() else { return };
        let Some(id) = self.room.as_ref().map(|r| r.id.clone()) else { return };
        let seq = self.entry.next(Phase::Changing);
        // 没能加入时，邀请还留在“进朋友的房间”里，可以再试
        self.link.update(cx, |s, cx| s.set_value(i.url(), window, cx));
        let (a, ask) = (self.api.clone(), i.clone());
        let change = async move {
            // 弹窗可能开了一会儿，退出前再看一次，免得两头落空
            let p = a.peek(&ask).await?;
            if !p.open {
                return Err(Error::Denied(tr(GONE).into()));
            }
            match a.room().await? {
                Some(r) if r.id == id => {}
                other => return Ok((p, other)),
            }
            match a.leave_room(&id).await {
                Ok(()) => Ok((p, None)),
                Err(Error::Unknown(_)) => Ok((p, a.room().await?)),
                Err(e) => Err(e),
            }
        };
        self.run(cx, change, move |t, result, cx| {
            if t.entry.seq != seq {
                return;
            }
            (t.dialog, t.switching) = (None, None);
            t.entry.next(Phase::Idle);
            match result {
                Ok((p, None)) => {
                    t.drop_room(cx);
                    t.lobby = Lobby::Invite;
                    t.invite_in = Some(Ok((i.clone(), p)));
                    if t.page != Page::Room {
                        t.go(Page::Room, cx)
                    }
                    t.confirm_entry(i.room, Some(i.from), cx)
                }
                Ok((_, Some(r))) if r.id == i.room => {
                    t.joined(r, cx);
                    t.see_room(cx)
                }
                Ok((_, Some(r))) => {
                    if t.room.as_ref().is_none_or(|now| now.id != r.id) {
                        t.enter(r, cx)
                    }
                    t.tell(tr("账号还在原来的房间里，没有切换"), cx)
                }
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }

    /// 换房时匹配用的歌：弹窗里选的，不然是上次匹配用的，再不然是房间正在放的
    pub(super) fn rematch_song(&self) -> Option<Song> {
        [&self.rematch, &self.matched_with, &self.room_song].into_iter().flatten().find(|s| s.id > 0 && !s.dead).cloned()
    }

    /// 只在用户确认后换房。无论退房回执如何，下一步都要核对账号是否空闲。
    pub(super) fn change_room(&mut self, cx: &mut Context<Self>) {
        if self.entry.busy() || self.busy.contains("leave") {
            return;
        }
        if self.entry.remaining(Instant::now()) > 0 {
            return self.tell(tr("上一轮还没确认取消，稍后再试"), cx);
        }
        if !self.notice_on {
            return self.tell(tr("通知连接已断开，暂时无法换房"), cx);
        }
        let matched = self.matched_with.is_some();
        let Some(id) = self.room.as_ref().filter(|r| r.can_rematch(matched)).map(|r| r.id.clone()) else { return };
        let Some(song) = self.rematch_song() else {
            return self.tell(tr("先选一首歌"), cx);
        };
        let seq = self.entry.next(Phase::Changing);
        let (a, permit) = (self.api.clone(), self.entry.permit.clone());
        let change = async move {
            match a.room().await? {
                Some(r) if r.id == id && r.can_rematch(matched) => {}
                other => return Ok(other),
            }
            match a.change_room(&id, permit).await {
                Ok(()) => Ok(None),
                Err(Error::Unknown(_)) => a.room().await,
                Err(e) => Err(e),
            }
        };
        self.run(cx, change, move |t, result, cx| {
            if t.entry.seq != seq {
                return;
            }
            t.dialog = None;
            t.entry.next(Phase::Idle);
            match result {
                Ok(None) => {
                    t.drop_room(cx);
                    t.seed = Some(song);
                    t.lobby = Lobby::Match;
                    t.match_song(cx)
                }
                Ok(Some(r)) => {
                    if t.room.as_ref().is_none_or(|current| current.id != r.id) {
                        t.enter(r, cx)
                    }
                    t.tell(tr("账号仍在房间里，没有重新匹配"), cx)
                }
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }

    pub(super) fn abandon_entry(&mut self) {
        let submission = self.submission.take();
        if let Some(sent) = self.entry.interrupt() {
            let a = self.api.clone();
            drop(self.cancellations.start(submission.map(|s| (s, sent)), async move { a.cancel_match().await }));
        }
        self.entry_note.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::{pending, ready};

    #[test]
    fn quit_waits_for_queued_cancel_even_after_window_is_gone() {
        let main = MatchCancellations::default();
        let window = main.clone();
        let (sent, mut received) = oneshot::channel();
        drop(window.start(None, async move {
            // 模拟刚有其他请求发出，取消还在限速队列中。
            tokio::time::sleep(Duration::from_millis(350)).await;
            let _ = sent.send(());
            Ok(())
        }));
        drop(window);
        main.finish(Duration::from_secs(3));
        assert_eq!(received.try_recv(), Ok(()));
    }

    #[test]
    fn quit_has_a_deadline_if_cancel_gets_no_reply() {
        let main = MatchCancellations::default();
        let (send, receive) = oneshot::channel();
        let mut reply = main.start(None, async move {
            let _ = tokio::time::timeout(Duration::from_secs(5), receive).await;
            Ok(())
        });
        main.finish(Duration::from_millis(30));
        assert_eq!(reply.try_recv(), Err(oneshot::error::TryRecvError::Empty));
        send.send(()).unwrap();
        assert_eq!(reply.blocking_recv(), Ok(Ok(())));
    }

    #[test]
    fn quit_finishes_the_same_submission_before_cancelling() {
        let main = MatchCancellations::default();
        let (submitted, mut received) = oneshot::channel();
        let submit = async move {
            let _ = submitted.send(());
            Err(Error::Unknown("超时".into()))
        }.boxed().shared();
        let mut reply = main.start(Some((submit.clone(), Instant::now())), async move {
            assert_eq!(received.try_recv(), Ok(()));
            Err(Error::Unknown("取消失败".into()))
        });
        drop(submit);
        main.finish(Duration::from_secs(3));
        assert_eq!(reply.try_recv(), Ok(Err(Error::Unknown("取消失败".into()))));
    }

    #[test]
    fn quit_skips_rejected_submissions_but_cancels_when_the_reply_never_arrives() {
        let main = MatchCancellations::default();
        let rejected = ready(Err(Error::Denied("未开始".into()))).boxed().shared();
        let mut skipped = main.start(Some((rejected, Instant::now())), async { panic!("不应发送取消") });
        let sent = Instant::now() - Duration::from_millis(api::REQUEST_TIMEOUT_MS);
        let mut cancelled = main.start(Some((pending().boxed().shared(), sent)), ready(Ok(())));
        main.finish(Duration::from_secs(3));
        assert_eq!(skipped.try_recv(), Ok(Ok(())));
        assert_eq!(cancelled.try_recv(), Ok(Ok(())));
    }
}
