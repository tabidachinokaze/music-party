//! 过渡：全程序共用几个时长和一条先快后慢的曲线。只在东西出现或换掉时动一下，停下后不再要新的一帧。
//! 系统关了“动画效果”时，界面库直接给出最后的样子。
use super::widgets::px;
use super::shell::*;
use crate::core::model::Song;
use gpui_kit::{prelude::*, *};
use std::time::{Duration, Instant};

/// 菜单、标签这些小东西
pub const QUICK: u64 = 140;
/// 弹窗、面板、换页
pub const SOFT: u64 = 220;
/// 歌词往上走一句
pub const ROLL: u64 = 360;
/// 换歌时封面叠着换
const SWAP: u64 = 420;

pub fn ease(ms: u64) -> Animation {
    Animation::new(Duration::from_millis(ms)).with_easing(|t| 1. - (1. - t.min(1.)).powi(3))
}
/// 显形比移动快，字不会和背后的叠在一起太久
pub fn show(t: f32) -> f32 {
    (t * 1.7).min(1.)
}
/// 淡入，同时从下面 `from` 的地方升到原位。用在排在版面里的东西上，占的位置不变
pub fn rise<E: Styled + IntoElement + 'static>(e: E, id: impl Into<ElementId>, ms: u64, from: f32) -> AnimationElement<E> {
    e.with_animation(id, ease(ms), move |e, t| e.relative().top(px(from * (1. - t))).opacity(show(t)))
}
pub fn fade<E: Styled + IntoElement + 'static>(e: E, id: impl Into<ElementId>, ms: u64) -> AnimationElement<E> {
    e.with_animation(id, ease(ms), |e, t| e.opacity(t))
}

/// 大封面现在是哪张、刚才是哪张
#[derive(Clone, Default)]
pub struct Swap {
    page: Option<Page>,
    now: Song,
    was: Option<(Song, Instant)>,
}
impl Swap {
    fn turn(&mut self, page: Page, s: &Song, at: Instant) {
        if self.page != Some(page) || self.now.id == 0 {
            // 刚翻到这一页，跟着页面一起出来就好
            *self = Self { page: Some(page), now: s.clone(), was: None }
        } else if self.now.id != s.id {
            self.was = Some((std::mem::replace(&mut self.now, s.clone()), at))
        }
        self.was.take_if(|w| at.saturating_duration_since(w.1) > Duration::from_millis(SWAP + 80));
    }
}

/// 歌词窗口的首句，和它是从哪一句滚过来的
#[derive(Clone, Copy)]
pub struct Roll {
    song: u64,
    first: usize,
    from: usize,
    at: Instant,
}
impl Roll {
    /// 现在该从哪一句画起。只有顺着唱往下走一两句才滚，跳到别处直接换
    pub fn turn(was: Option<Roll>, song: u64, first: usize, still: bool, now: Instant) -> Roll {
        match was {
            Some(r) if r.song == song && !still => {
                if r.first == first {
                    let over = now.saturating_duration_since(r.at) > Duration::from_millis(ROLL + 80);
                    return Roll { from: if over { first } else { r.from }, ..r };
                }
                let near = first > r.first && first - r.first <= 3;
                Roll { song, first, from: if near { r.first } else { first }, at: now }
            }
            _ => Roll { song, first, from: first, at: now },
        }
    }
    pub fn from(&self) -> usize {
        self.from
    }
}

impl Shell {
    /// 大封面。换歌时新的一张叠在旧的上面慢慢显出来
    pub(super) fn big_cov(&mut self, s: &Song, size: f32, radius: f32, cx: &mut Context<Self>) -> AnyElement {
        self.swap.turn(self.page, s, Instant::now());
        let new = self.cov(&s.cover, &s.name, size, radius, cx);
        let Some((was, _)) = self.swap.was.clone() else { return new };
        let old = self.cov(&was.cover, &was.name, size, radius, cx);
        div().relative().size(px(size)).child(old).child(fade(div().absolute().inset_0().child(new), ("art", s.id), SWAP)).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, Instant, Page, ROLL, Roll, Song, Swap};

    #[test]
    fn lyrics_roll_only_when_sung_on() {
        let t = Instant::now();
        let go = |r, first, ms| Roll::turn(Some(r), 1, first, false, t + Duration::from_millis(ms));
        let r = Roll::turn(None, 1, 5, false, t);
        assert_eq!(r.from, 5);
        let r = go(r, 6, 1000);
        // 滚的时候旧的那句还画着，滚完就不画了
        assert_eq!((r.from, go(r, 6, 1100).from, go(r, 6, 1100 + ROLL).from), (5, 5, 6));
        // 往回、跳远、翻看、换歌都直接换
        assert_eq!((go(r, 2, 1500).from, go(r, 20, 1500).from), (2, 20));
        assert_eq!((Roll::turn(Some(r), 1, 7, true, t).from, Roll::turn(Some(r), 2, 7, false, t).from), (7, 7));
    }
    #[test]
    fn covers_cross_only_on_the_same_page() {
        let (t, s) = (Instant::now(), |id| Song { id, ..Default::default() });
        let mut w = Swap::default();
        w.turn(Page::Room, &s(1), t);
        assert!(w.was.is_none());
        w.turn(Page::Room, &s(2), t);
        assert_eq!(w.was.as_ref().map(|w| w.0.id), Some(1));
        w.turn(Page::Room, &s(2), t + Duration::from_secs(1));
        assert!(w.was.is_none());
        w.turn(Page::Player, &s(3), t);
        assert!(w.was.is_none());
    }
}
