//! 入房写请求在发送前仍可取消。匹配通知与请求回包可能乱序，只采用本次匹配的结果。
use std::{
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

const DEFAULT_WAIT: Duration = Duration::from_secs(30);

/// 排队期间取消、退出登录或切换账号时撤销发送资格。每个写请求只能领取一次。
#[derive(Clone, Default)]
pub struct Permit(Arc<OnceLock<Option<Instant>>>);

impl Permit {
    pub(super) fn send(&self) -> bool {
        self.0.set(Some(Instant::now())).is_ok()
    }

    pub(super) fn open(&self) -> bool {
        self.0.get().is_none()
    }

    pub fn revoke(&self) {
        let _ = self.0.set(None);
    }

    pub fn sent(&self) -> Option<Instant> {
        self.0.get().copied().flatten()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Ready(String),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    pub outcome: Outcome,
    /// 服务端时间（毫秒）。部分通知只有房间编号。
    pub start_ms: Option<u64>,
    pub sent_ms: Option<u64>,
    pub received: Instant,
}

#[derive(Debug, Clone, Copy)]
pub struct Window {
    pub start_ms: Option<u64>,
    pub sent: Instant,
    pub deadline: Instant,
}

impl Window {
    pub fn new(sent: Instant, start_ms: Option<u64>, wait_ms: Option<u64>) -> Option<Self> {
        // 缺少时长时沿用样例中的 30 秒。用单调时钟计时，包含等提交回包的时间。
        let deadline = sent.checked_add(wait_ms.map(Duration::from_millis).unwrap_or(DEFAULT_WAIT))?;
        Some(Self { start_ms, sent, deadline })
    }

    fn accepts(&self, event: &Signal, previous_until: Option<Instant>) -> bool {
        if event.received < self.sent || event.received >= self.deadline {
            return false;
        }
        if let Some(start) = self.start_ms {
            if let Some(at) = event.start_ms {
                return at == start;
            }
            if let Some(at) = event.sent_ms {
                return at >= start && at - start < (self.deadline - self.sent).as_millis() as u64;
            }
        }
        // 上一轮取消后立刻再试，若服务端未标注时间，就不能把迟到通知当作新结果。
        previous_until.is_none_or(|end| event.received >= end)
    }
}

#[derive(Default)]
pub enum Phase {
    #[default]
    Idle,
    Checking,
    Changing,
    Submitting(Vec<Signal>),
    Waiting(Window),
    Joining,
    Stopping,
    Verifying,
}

#[derive(Default)]
pub struct Entry {
    pub phase: Phase,
    pub permit: Permit,
    pub seq: u64,
    previous_until: Option<Instant>,
}

impl Entry {
    pub fn busy(&self) -> bool {
        !matches!(self.phase, Phase::Idle)
    }

    pub fn next(&mut self, phase: Phase) -> u64 {
        self.permit.revoke();
        self.seq += 1;
        self.permit = Permit::default();
        self.phase = phase;
        self.seq
    }

    /// 先撤销尚未发送的请求。若有匹配需要取消，返回它的原始发送时间。
    pub fn interrupt(&mut self) -> Option<Instant> {
        self.permit.revoke();
        let sent = self.permit.sent();
        let until = match self.phase {
            Phase::Waiting(w) => Some(w.deadline),
            // 提交在途时点取消也会进入 Stopping。真正开始取消后已换发新许可。
            Phase::Submitting(_) | Phase::Stopping => sent.map(|at| at + DEFAULT_WAIT),
            _ => None,
        };
        self.previous_until = self.previous_until.max(until);
        self.next(Phase::Idle);
        until.and(sent)
    }

    /// 服务端已确认取消，并且复查没有进房，下一次匹配无需等待旧窗口结束。
    pub fn cancelled(&mut self) {
        self.previous_until = None;
    }

    pub fn remaining(&self, now: Instant) -> u64 {
        self.previous_until.map_or(0, |end| {
            let left = end.saturating_duration_since(now);
            left.as_secs() + u64::from(left.subsec_nanos() != 0)
        })
    }

    pub fn countdown(&mut self, now: Instant) -> bool {
        let active = self.previous_until.is_some();
        self.previous_until.take_if(|t| *t <= now);
        active
    }

    pub fn submitted(&mut self, window: Window) -> Option<Outcome> {
        let Phase::Submitting(early) = &mut self.phase else { return None };
        let found = early.drain(..).find(|e| window.accepts(e, self.previous_until));
        self.phase = Phase::Waiting(window);
        found.map(|e| e.outcome)
    }

    pub fn receive(&mut self, signal: Signal) -> Option<Outcome> {
        match &mut self.phase {
            Phase::Submitting(buffer) if self.permit.sent().is_some_and(|at| signal.received >= at) => {
                if buffer.len() < 16 {
                    buffer.push(signal);
                }
                None
            }
            Phase::Waiting(w) if w.accepts(&signal, self.previous_until) => Some(signal.outcome),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(received: Instant, start_ms: Option<u64>) -> Signal {
        Signal { outcome: Outcome::Ready("room".into()), start_ms, sent_ms: None, received }
    }

    #[test]
    fn before_response_and_duplicate() {
        let mut entry = Entry::default();
        entry.next(Phase::Submitting(vec![]));
        assert_eq!(entry.receive(notice(Instant::now(), Some(1))), None);
        assert!(entry.permit.send());
        let sent = entry.permit.sent().unwrap();
        let event = notice(sent, Some(1000));
        assert_eq!(entry.receive(notice(sent, Some(900))), None);
        assert_eq!(entry.receive(event.clone()), None);
        let window = Window::new(sent, Some(1000), Some(5000)).unwrap();
        assert_eq!(entry.submitted(window), Some(event.outcome.clone()));
        entry.next(Phase::Joining);
        assert_eq!(entry.receive(event), None);
    }

    #[test]
    fn cancellation_and_replacement() {
        let mut entry = Entry::default();
        let seq = entry.next(Phase::Submitting(vec![]));
        let queued = entry.permit.clone();
        entry.interrupt();
        assert!(!queued.send());
        assert_ne!(seq, entry.seq);
        let at = Instant::now();
        let event = notice(at, None);
        entry.next(Phase::Waiting(Window::new(at, Some(10), Some(5000)).unwrap()));
        assert_eq!(entry.receive(event.clone()), Some(event.outcome.clone()));
        entry.interrupt();
        assert_eq!(entry.receive(event.clone()), None);
        assert_eq!(entry.remaining(at), 5);
        let next = at + Duration::from_millis(200);
        entry.next(Phase::Waiting(Window::new(next, Some(210), None).unwrap()));
        assert_eq!(entry.receive(event), None);
        assert_eq!(entry.receive(notice(next, Some(10))), None);
        assert_eq!(entry.receive(notice(next, None)), None);
        let fresh = notice(next, Some(210));
        assert_eq!(entry.receive(fresh.clone()), Some(fresh.outcome));
    }

    #[test]
    fn stopping_before_submit_timeout_preserves_the_original_deadline() {
        let mut entry = Entry::default();
        entry.next(Phase::Submitting(vec![]));
        assert!(entry.permit.send());
        let sent = entry.permit.sent().unwrap();
        entry.permit.revoke();
        entry.phase = Phase::Stopping;
        // 提交超时，随后取消失败，复查账号不在房间里。
        assert_eq!(entry.interrupt(), Some(sent));
        entry.phase = Phase::Stopping;
        entry.next(Phase::Idle);
        let retry = sent + Duration::from_secs(14);
        assert_eq!(entry.remaining(retry), 16);
        entry.next(Phase::Waiting(Window::new(retry, Some(200), None).unwrap()));
        assert_eq!(entry.receive(notice(retry, None)), None);
        let end = sent + Duration::from_secs(30);
        assert_eq!(entry.remaining(end - Duration::from_nanos(1)), 1);
        assert_eq!(entry.remaining(end), 0);
        assert!(entry.receive(notice(end, None)).is_some());
    }

    #[test]
    fn interrupt_only_cancels_an_outstanding_match_once() {
        let mut entry = Entry::default();
        entry.next(Phase::Submitting(vec![]));
        let queued = entry.permit.clone();
        assert_eq!(entry.interrupt(), None);
        assert!(!queued.send());
        assert_eq!(entry.remaining(Instant::now()), 0);

        entry.next(Phase::Submitting(vec![]));
        assert!(entry.permit.send());
        let sent = entry.permit.sent().unwrap();
        entry.submitted(Window::new(sent, None, Some(8000)).unwrap());
        assert_eq!(entry.interrupt(), Some(sent));
        entry.phase = Phase::Stopping;
        assert_eq!(entry.interrupt(), None);
        assert_eq!(entry.remaining(sent), 8);
        entry.next(Phase::Joining);
        assert!(entry.permit.send());
        assert_eq!(entry.interrupt(), None);
    }

    #[test]
    fn retry_after_confirmed_cancel_accepts_untimed_new_notifications() {
        let sent = Instant::now();
        let mut entry = Entry::default();
        entry.next(Phase::Waiting(Window::new(sent, Some(100), None).unwrap()));
        entry.interrupt();
        entry.cancelled();
        let next = sent + Duration::from_secs(2);
        assert_eq!(entry.remaining(next), 0);
        entry.next(Phase::Waiting(Window::new(next, Some(2100), None).unwrap()));
        assert!(entry.receive(notice(sent, None)).is_none());
        assert!(entry.receive(notice(next, Some(100))).is_none());
        assert!(entry.receive(notice(next, None)).is_some());
    }

    #[test]
    fn server_clock_and_deadline() {
        let sent = Instant::now();
        let window = Window::new(sent, Some(100), Some(3000)).unwrap();
        assert_eq!(window.deadline - sent, Duration::from_secs(3));
        assert!(!window.accepts(&notice(window.deadline, Some(100)), None));
        let mut event = notice(sent, None);
        event.sent_ms = Some(99);
        assert!(!window.accepts(&event, None));
        event.sent_ms = Some(101);
        assert!(window.accepts(&event, None));
        event.sent_ms = Some(3100);
        assert!(!window.accepts(&event, None));
        assert_eq!(Window::new(sent, None, None).unwrap().deadline - sent, Duration::from_secs(30));
    }
}
