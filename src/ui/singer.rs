//! 歌手页：歌曲、专辑、相似歌手三个标签，以及左栏的粉丝数和介绍。
//! 歌曲始终放在 `Shell::list` 里，长列表、定位、挑歌和歌单页共用。
use crate::core::tongue::tr;
use crate::tf;
use super::widgets::px;
use super::{ease::End, browse::Hits, profile::small, shell::*, widgets::*};
use crate::core::{
    api::{ALBUMS, SONGS},
    model::{Card, Kind, Playlist},
};
use gpui_kit::{prelude::*, *};
use std::{collections::HashSet, sync::Arc};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Part {
    #[default]
    Songs,
    Albums,
    Alike,
}

/// 正在看的歌手，歌曲以外的部分
#[derive(Default)]
pub struct Singer {
    pub id: u64,
    pub part: Part,
    /// 歌曲按最新排，不是按热门
    new: bool,
    /// 两种排法下一页各从哪里取；没有就是到底了
    next: [Option<usize>; 2],
    /// 没在看的那种排法，已经取到的歌
    other: Option<Playlist>,
    albums: Hits,
    alike: Option<Vec<Card>>,
    alike_busy: bool,
    /// 粉丝数，以及我关注了多久
    fans: Option<(u64, String)>,
    story: String,
}

/// 队列后面还要接着取的歌手歌曲：歌手、是否按最新、从哪里取
pub type Tail = (u64, bool, usize);

/// 接上一页，已经有的不要
fn join(l: &mut Playlist, page: Vec<crate::core::model::Song>) {
    let had: HashSet<_> = l.songs.iter().map(|s| s.id).collect();
    Arc::make_mut(&mut l.songs).extend(page.into_iter().filter(|s| !had.contains(&s.id)))
}

impl Shell {
    pub(super) fn is_singer(&self) -> bool {
        self.page == Page::List && self.open.0 == Kind::Artist
    }
    fn each_singer(&mut self, id: u64, mut f: impl FnMut(&mut Singer)) {
        std::iter::once(&mut self.singer).chain(self.seen.iter_mut().map(|s| &mut s.singer)).filter(|s| s.id == id && id > 0).for_each(&mut f)
    }
    /// 歌手刚打开：歌曲已经有热门的一段，再取粉丝数和长介绍。这两样取不到不影响听歌，不打扰
    pub(super) fn start_singer(&mut self, cx: &mut Context<Self>) {
        let id = self.open.1;
        if self.open.0 != Kind::Artist || self.singer.id == id {
            return;
        }
        // 歌不多时，打开就已经全了
        let all = self.list.as_ref().is_some_and(|l| l.songs.len() >= l.total);
        self.singer = Singer { id, next: [(!all).then_some(0), Some(0)], ..Default::default() };
        let a = self.api.clone();
        self.run(cx, async move { a.artist_fans(id).await }, move |t, r, _| if let Ok(f) = r { t.each_singer(id, |s| s.fans = Some(f.clone())) });
        let a = self.api.clone();
        self.run(cx, async move { a.artist_story(id).await }, move |t, r, _| if let Ok(w) = r { t.each_singer(id, |s| s.story = w.clone()) })
    }
    /// 我关注了多久；没关注或不知道时为空
    pub(super) fn since(&self) -> String {
        let on = self.list.as_ref().is_some_and(|l| l.fav == Some(true));
        self.singer.fans.as_ref().filter(|_| on && self.is_singer()).map(|f| f.1.clone()).unwrap_or_default()
    }
    /// 收藏变了：人数跟着变，天数重新算
    pub(super) fn singer_starred(&mut self, id: u64, on: bool) {
        self.each_singer(id, |s| if let Some(f) = &mut s.fans { *f = (if on { f.0 + 1 } else { f.0.saturating_sub(1) }, String::new()) })
    }
    pub(super) fn story(&self, brief: &str) -> String {
        if self.singer.story.is_empty() { brief.into() } else { self.singer.story.clone() }
    }
    pub(super) fn fans_line(&self) -> Option<String> {
        self.singer.fans.as_ref().map(|f| tf!("粉丝 {}", short(f.0)))
    }

    // —— 歌曲 ——

    /// 歌手的歌还没取完时，下一页从哪里取
    pub(super) fn next_songs(&self) -> Option<usize> {
        self.singer.next[self.singer.new as usize].filter(|_| self.is_singer() && self.singer.id == self.open.1)
    }
    pub(super) fn more_singer(&mut self, cx: &mut Context<Self>) {
        let Some(from) = self.next_songs().filter(|_| self.list.is_some()) else { return };
        if !self.busy.insert("more".into()) {
            return;
        }
        self.more_off = false;
        let (a, id, new) = (self.api.clone(), self.open.1, self.singer.new);
        self.run(cx, async move { a.artist_songs(id, new, from).await }, move |t, r, cx| {
            t.busy.remove("more");
            // 期间换了排法或去了别处，这一页不要，回来时再取
            if t.next_songs() != Some(from) || t.open.1 != id || t.singer.new != new {
                return cx.notify();
            }
            match r {
                Ok((page, more)) => {
                    let Some(l) = &mut t.list else { return };
                    join(l, page);
                    t.singer.next[new as usize] = more.then_some(from + SONGS)
                }
                Err(e) => {
                    t.more_off = true;
                    t.fail(e, cx)
                }
            }
        })
    }
    fn see_new(&mut self, new: bool, cx: &mut Context<Self>) {
        if self.singer.new == new {
            return;
        }
        let Some(l) = self.list.take() else { return };
        let mut to = self.singer.other.take().unwrap_or_else(|| Playlist { songs: Default::default(), ..l.clone() });
        to.fav = l.fav;
        (self.singer.other, self.list, self.singer.new) = (Some(l), Some(to), new);
        self.restart(cx)
    }
    /// 正从这位歌手的列表开始放时，记下后面还有哪些没取
    pub(super) fn tail_of(&self, first: Option<u64>, n: usize) -> Option<Tail> {
        let l = self.list.as_ref()?;
        let from = self.next_songs().filter(|_| self.on_songs() && l.songs.len() == n && l.songs.first().map(|s| s.id) == first)?;
        Some((self.open.1, self.singer.new, from))
    }
    /// 没取到的歌在后台补进队列，最多补到第 1000 首
    pub(super) fn follow_tail(&mut self, cx: &mut Context<Self>) {
        let Some(tail) = self.tail else { return };
        let (id, new, from) = tail;
        let a = self.api.clone();
        self.run(cx, async move { a.artist_songs(id, new, from).await }, move |t, r, _| {
            t.busy.remove("follow");
            // 期间换了列表就不要了
            if t.tail != Some(tail) {
                return;
            }
            // 取不到就算了，不反复重试
            let Ok((page, more)) = r else { return t.tail = None };
            let had: HashSet<_> = t.queue.iter().map(|s| s.id).collect();
            t.queue.extend(page.into_iter().filter(|s| !s.dead && !had.contains(&s.id)));
            t.tail = (more && from + SONGS < 1000).then_some((id, new, from + SONGS))
        })
    }

    // —— 专辑、相似歌手 ——

    fn see_part(&mut self, p: Part, cx: &mut Context<Self>) {
        if self.singer.part == p {
            return;
        }
        self.singer.part = p;
        self.restart(cx);
        match p {
            Part::Albums if !self.singer.albums.ready => self.more_albums(cx),
            Part::Alike => self.load_alike(cx),
            _ => {}
        }
    }
    fn more_albums(&mut self, cx: &mut Context<Self>) {
        let (id, h) = (self.singer.id, &mut self.singer.albums);
        if h.busy || (h.ready && !h.more()) {
            return;
        }
        (h.busy, h.bad) = (true, false);
        let (a, from) = (self.api.clone(), h.next);
        self.run(cx, async move { a.artist_albums(id, from).await }, move |t, r, cx| {
            t.each_singer(id, |s| {
                let h = &mut s.albums;
                if !h.busy || h.next != from {
                    return;
                }
                match &r {
                    Ok(p) => h.add(p.clone(), ALBUMS),
                    Err(_) => (h.busy, h.bad) = (false, true),
                }
            });
            if let Err(e) = r { t.fail(e, cx) }
        });
        cx.notify()
    }
    fn load_alike(&mut self, cx: &mut Context<Self>) {
        if self.singer.alike.is_some() || self.singer.alike_busy {
            return;
        }
        self.singer.alike_busy = true;
        let (a, id) = (self.api.clone(), self.singer.id);
        self.run(cx, async move { a.similar_artists(id).await }, move |t, r, cx| {
            t.each_singer(id, |s| {
                s.alike_busy = false;
                if let Ok(l) = &r { s.alike = Some(l.clone()) }
            });
            if let Err(e) = r { t.fail(e, cx) }
        });
        cx.notify()
    }

    pub(super) fn singer_tabs(&mut self, fit: Fit, cx: &mut Context<Self>) -> Div {
        let tight = !fit.phone() && fit.w < 1080.;
        let mut tabs = div().flex().flex_none().items_center().gap(px(if tight { 14. } else { 22. })).h(px(44.));
        for (p, id, label) in [(Part::Songs, "sg-songs", tr("歌曲")), (Part::Albums, "sg-albums", tr("专辑")), (Part::Alike, "sg-alike", tr("相似歌手"))] {
            tabs = tabs.child(tab(id, label, self.singer.part == p, if fit.phone() { 15. } else if tight { 14. } else { 16. }).on_click(cx.listener(move |t, _, _, cx| t.see_part(p, cx))))
        }
        tabs
    }
    /// `fit` 为整个窗口，`side` 为右栏
    pub(super) fn singer_body(&mut self, l: &Playlist, fit: Fit, side: Fit, cx: &mut Context<Self>) -> Div {
        let out = div().flex_1().min_w_0().when(fit.phone(), |d| d.w_full());
        match self.singer.part {
            Part::Songs => {
                let new = self.singer.new;
                let sorts = small(vec![("sg-hot", tr("热门").into(), !new), ("sg-new", tr("最新").into(), new)], |i, t: &mut Self, cx| t.see_new(i == 1, cx), cx);
                out.child(self.sort_bar(sorts, fit, cx)).child(self.song_rows(l, fit, cx))
            }
            Part::Albums => {
                let h = &self.singer.albums;
                let (cards, ready) = (h.got.cards.clone(), h.ready);
                let end = End::of(h.busy, h.bad || !ready, h.more());
                if ready && cards.is_empty() {
                    return out.child(sub(tr("还没有专辑")));
                }
                let grid = self.grid("sg-al", &cards, side, Kind::Album, cx);
                out.pt(px(8.)).when(ready, |d| d.child(grid)).children(self.end("sg-more", end, if cards.is_empty() { None } else { super::ease::rolls(&self.list_scroll) }, |t, cx| t.more_albums(cx), cx))
            }
            Part::Alike => match self.singer.alike.clone() {
                Some(l) if l.is_empty() => out.child(sub(tr("没有找到相似的歌手"))),
                Some(l) => out.pt(px(8.)).child(self.grid("sg-ar", &l, side, Kind::Artist, cx)),
                None if self.singer.alike_busy => out.child(sub(tr("正在取…"))),
                None => out.child(div().flex().child(txt("sg-retry", tr("没有取到，再试一次")).on_click(cx.listener(|t, _, _, cx| t.load_alike(cx))))),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Playlist, join};
    use crate::core::model::Song;

    #[test]
    fn pages_join_without_repeats() {
        let songs = |l: &[u64]| l.iter().map(|&id| Song { id, ..Default::default() }).collect::<Vec<_>>();
        let mut l = Playlist { songs: songs(&[1, 2, 3]).into(), ..Default::default() };
        join(&mut l, songs(&[3, 1, 4, 5]));
        assert_eq!(l.songs.iter().map(|s| s.id).collect::<Vec<_>>(), [1, 2, 3, 4, 5]);
    }
}
