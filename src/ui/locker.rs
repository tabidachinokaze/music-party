//! “我的”里的云盘：看、放、上传、删除。一次只传一首，其余排队。
use crate::core::tongue::tr;
use crate::tf;
use super::widgets::px;
use super::{ease::End, profile::View, shell::*, widgets::*};
use crate::core::{
    api::{Error, Res},
    locker::{Flow, Tune},
    model::{Song, clock},
};
use gpui_kit::{prelude::*, *};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

#[derive(Default)]
pub struct Cloud {
    songs: Arc<Vec<Song>>,
    /// 歌曲编号对应的云盘编号和大小
    files: HashMap<u64, (u64, u64)>,
    count: u64,
    size: u64,
    max: u64,
    more: bool,
    ready: bool,
    busy: bool,
    bad: bool,
    /// 正在取的时候又有变化，取完再取一次
    stale: bool,
    /// 刚删掉的，晚到的旧列表里还有也不显示
    gone: HashSet<u64>,
    /// 每行显示删除
    pub(super) tidy: bool,
    /// 等着确认删除的那首
    shred: Option<Song>,
    jobs: Vec<Job>,
    /// 正在传的那首
    flow: Option<Arc<Flow>>,
    seq: usize,
    /// 这一轮传好了几首
    done: usize,
}

struct Job {
    id: usize,
    name: String,
    /// 文件本身有问题的没有它，也就不能再试
    tune: Option<Arc<Tune>>,
    state: Step,
}
#[derive(PartialEq)]
enum Step {
    Wait,
    Going,
    Bad(String),
}

fn bytes(n: u64) -> String {
    let mb = n as f64 / 1_048_576.;
    match mb {
        x if x >= 1_048_576. => format!("{:.1} TB", x / 1_048_576.).replace(".0 ", " "),
        x if x >= 1024. => format!("{:.1} GB", x / 1024.).replace(".0 ", " "),
        x => format!("{:.0} MB", x.max(1.)),
    }
}
/// 传了百分之几。没传完时最多写到 99
fn part(sent: u64, all: u64) -> u64 {
    if sent >= all { 100 } else { (sent * 100 / all.max(1)).min(99) }
}

impl Shell {
    /// `fresh` 为从头取：每次打开标签都看一眼有没有变
    pub(super) fn load_cloud(&mut self, fresh: bool, cx: &mut Context<Self>) {
        let k = &mut self.cloud;
        if k.busy {
            k.stale |= fresh;
            return;
        }
        if !fresh && k.ready && !k.more {
            return;
        }
        (k.busy, k.bad, k.stale) = (true, false, false);
        // 删过的不在列表里了，云盘那边的位置也跟着前移
        let (a, from) = (self.api.clone(), if fresh { 0 } else { k.songs.len() });
        self.run(cx, async move { a.cloud(from).await }, move |t, r, cx| {
            let k = &mut t.cloud;
            k.busy = false;
            if std::mem::take(&mut k.stale) {
                return t.load_cloud(true, cx);
            }
            match r {
                Ok(mut p) => {
                    if fresh { k.files.clear() }
                    k.files.extend(p.files);
                    p.songs.retain(|s| !k.gone.contains(&s.id));
                    if !fresh {
                        // 中途有变化时前后两页会重
                        p.songs.retain(|s| !k.songs.iter().any(|o| o.id == s.id));
                    }
                    // 这一页没有新的就到底了，不然会一直取同一页
                    let new = p.songs.len();
                    if fresh { k.songs = Arc::new(p.songs) } else { Arc::make_mut(&mut k.songs).extend(p.songs) }
                    // 有时一共几首都给齐了，还说后面有
                    (k.count, k.size, k.max, k.ready) = (p.count, p.size, p.max, true);
                    k.more = p.more && new > 0 && (k.songs.len() as u64) < p.count
                }
                Err(e) => {
                    k.bad = true;
                    t.fail(e, cx)
                }
            }
        });
        cx.notify()
    }

    // —— 上传 ——

    fn choose_tunes(&mut self, cx: &mut Context<Self>) {
        let ask = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(tr("传到云盘").into()) });
        self.run(cx, async move { ask.await.ok()?.ok()? }, |t, l: Option<Vec<PathBuf>>, cx| t.add_tunes(l.unwrap_or_default(), cx))
    }
    fn add_tunes(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let work = cx.background_executor().spawn(async move { paths.into_iter().map(|p| (Tune::read(&p), p)).collect::<Vec<_>>() });
        self.run(cx, work, |t, all, cx| {
            let k = &mut t.cloud;
            for (r, path) in all {
                // 已经排着的不再排一次；上次没传成的换成这次的
                if k.jobs.iter().any(|j| !matches!(j.state, Step::Bad(_)) && j.tune.as_ref().is_some_and(|x| x.path == path)) {
                    continue;
                }
                k.jobs.retain(|j| j.tune.as_ref().is_none_or(|x| x.path != path));
                k.seq += 1;
                let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                k.jobs.push(match r {
                    Ok(x) => Job { id: k.seq, name: x.name.clone(), tune: Some(Arc::new(x)), state: Step::Wait },
                    Err(e) => Job { id: k.seq, name: file, tune: None, state: Step::Bad(e) },
                })
            }
            t.pump(cx)
        })
    }
    /// 没有在传的就传下一首；都传完了刷新列表
    fn pump(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let k = &mut self.cloud;
        if k.flow.is_some() {
            return;
        }
        let Some((id, tune)) = k.jobs.iter_mut().find(|j| j.state == Step::Wait).and_then(|j| {
            j.state = Step::Going;
            Some((j.id, j.tune.clone()?))
        }) else {
            let n = std::mem::take(&mut k.done);
            if n > 0 {
                self.tell(tf!("传好了 {} 首", n), cx);
                self.load_cloud(true, cx)
            }
            return;
        };
        let flow = Arc::new(Flow::default());
        k.flow = Some(flow.clone());
        let (a, f) = (self.api.clone(), flow.clone());
        self.run(cx, async move { a.cloud_put(&tune, &f).await }, move |t, r, cx| t.put_done(id, r, cx));
        // 进度在网络线程里变，这里定时看一眼
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(300)).await;
                let on = this.update(cx, |t, cx| {
                    let on = t.cloud.flow.as_ref().is_some_and(|f| Arc::ptr_eq(f, &flow));
                    if on && t.in_cloud_page() { cx.notify() }
                    on
                });
                if !on.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach()
    }
    fn put_done(&mut self, id: usize, r: Res<u64>, cx: &mut Context<Self>) {
        let k = &mut self.cloud;
        // 退出登录又登回来时，旧的那次不算
        let Some(i) = k.jobs.iter().position(|j| j.id == id && j.state == Step::Going) else { return };
        let stopped = k.flow.take().is_some_and(|f| f.stopped() && !f.sealed());
        match r {
            Ok(key) => {
                let job = k.jobs.remove(i);
                let old = k.files.iter().find(|f| f.1.0 == key).map(|f| *f.0);
                k.gone.remove(&old.unwrap_or(key));
                if old.is_some_and(|s| k.songs.iter().any(|x| x.id == s)) {
                    self.tell(tf!("云盘里已经有《{}》了", job.name), cx)
                } else {
                    k.done += 1
                }
            }
            Err(_) if stopped => {
                k.jobs.remove(i);
            }
            Err(e) => {
                k.jobs[i].state = Step::Bad(e.to_string());
                // 登录失效或遇到风险提示时，后面的也不接着传
                if matches!(e, Error::Login | Error::Risk(_)) {
                    for j in k.jobs.iter_mut().filter(|j| j.state == Step::Wait) {
                        j.state = Step::Bad(tr("还没有传").into())
                    }
                    self.fail(e, cx)
                }
            }
        }
        self.pump(cx)
    }
    /// 不传了：正在传的停下，排队的和没传成的直接拿掉
    fn drop_job(&mut self, id: usize, cx: &mut Context<Self>) {
        let k = &mut self.cloud;
        if k.jobs.iter().any(|j| j.id == id && j.state == Step::Going) {
            if let Some(f) = &k.flow { f.stop() }
        } else {
            k.jobs.retain(|j| j.id != id)
        }
        cx.notify()
    }
    fn retry_job(&mut self, id: usize, cx: &mut Context<Self>) {
        if let Some(j) = self.cloud.jobs.iter_mut().find(|j| j.id == id && j.tune.is_some()) {
            j.state = Step::Wait
        }
        self.pump(cx)
    }
    pub(super) fn stop_cloud(&mut self) {
        if let Some(f) = &self.cloud.flow { f.stop() }
    }
    fn job_rows(&self, fit: Fit, cx: &mut Context<Self>) -> Option<Div> {
        const SHOW: usize = 4;
        let k = &self.cloud;
        if k.jobs.is_empty() {
            return None;
        }
        let mut out = div().flex().flex_col().mb(px(12.));
        // 没传成的都列出来，排队的只列前几首
        let wait = k.jobs.iter().filter(|j| j.state == Step::Wait).count();
        let mut left = SHOW;
        for j in &k.jobs {
            let id = j.id;
            let size = j.tune.as_ref().map_or(0, |t| t.size);
            let (note, stop, again) = match &j.state {
                Step::Going => {
                    let f = k.flow.as_ref();
                    let (sent, sealed, halt) = f.map_or((0, false, false), |f| (f.sent(), f.sealed(), f.stopped()));
                    let note = if halt && !sealed { tr("正在停下…").into() } else if sealed { tr("正在登记…").into() } else if sent == 0 { tf!("正在上传，共 {}", bytes(size)) } else { tf!("正在上传 {}%，共 {}", part(sent, size), bytes(size)) };
                    (note, !sealed && !halt, false)
                }
                Step::Wait => {
                    if left == 0 {
                        continue;
                    }
                    left -= 1;
                    (tf!("排队中，{}", bytes(size)), true, false)
                }
                Step::Bad(e) => (e.clone(), true, j.tune.is_some()),
            };
            let bad = matches!(j.state, Step::Bad(_));
            let mark = div().size(px(44.)).flex_none().rounded(px(12.)).bg(ca(if bad { LOVE } else { RIVER }, 0.12)).flex().items_center().justify_center().child(icon("upload", 20., c(if bad { LOVE } else { RIVER })));
            out = out.child(
                row(("job", id))
                    .child(mark)
                    .child(pair(j.name.clone(), note))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(px(8.))
                            // 和下面各行的图标对齐，右边那一列是时长
                            .when(!fit.phone(), |d| d.pr(px(52.)))
                            .when(again, |d| d.child(tint(ic(("job-again", id), "again", tf!("再传一次《{}》", j.name), c(INK))).on_click(cx.listener(move |t, _, _, cx| t.retry_job(id, cx)))))
                            .when(stop, |d| d.child(tint(ic(("job-x", id), "x", if bad { tr("知道了").to_string() } else { tf!("不传《{}》", j.name) }, c(INK))).on_click(cx.listener(move |t, _, _, cx| t.drop_job(id, cx))))),
                    ),
            )
        }
        Some(out.when(wait > SHOW, |d| d.child(sub(tf!("还有 {} 首在排队", wait - SHOW)).mt(px(6.)))))
    }

    // —— 删除 ——

    fn in_cloud_page(&self) -> bool {
        self.page == Page::Library && self.who.view == View::Cloud
    }
    /// 正看着云盘，而且这首在里面
    pub(super) fn in_locker(&self, song: u64) -> bool {
        self.in_cloud_page() && self.cloud.files.contains_key(&song)
    }
    pub(super) fn ask_shred(&mut self, song: u64, cx: &mut Context<Self>) {
        if self.busy.contains("shred") {
            return;
        }
        if let Some(s) = self.cloud.songs.iter().find(|s| s.id == song) {
            (self.cloud.shred, self.dialog) = (Some(s.clone()), Some(Dialog::DropCloud));
            cx.notify()
        }
    }
    fn shred(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.cloud.shred.clone() else { return };
        let Some((key, _)) = self.cloud.files.get(&s.id).copied() else { return };
        if !self.busy.insert("shred".into()) {
            return;
        }
        let a = self.api.clone();
        self.run(cx, async move { a.cloud_drop(key).await }, move |t, r, cx| {
            t.busy.remove("shred");
            if t.dialog == Some(Dialog::DropCloud) {
                t.dialog = None
            }
            match r {
                Ok(()) => {
                    let k = &mut t.cloud;
                    k.gone.insert(s.id);
                    k.files.remove(&s.id);
                    Arc::make_mut(&mut k.songs).retain(|x| x.id != s.id);
                    k.count = k.count.saturating_sub(1);
                    k.tidy &= !k.songs.is_empty();
                    t.tell(tf!("从云盘删掉了《{}》", s.name), cx);
                    // 网易云给的占用不等于各首相加，自己减不准，再问一次
                    let a = t.api.clone();
                    t.run(cx, async move { a.cloud(0).await }, |t, r, _| if let Ok(p) = r { t.cloud.size = p.size })
                }
                Err(e) => t.fail(e, cx),
            }
        });
        cx.notify()
    }
    pub(super) fn shred_body(&mut self, box_: Div, title: impl Fn(&str) -> Div, cx: &mut Context<Self>) -> Div {
        let busy = self.busy.contains("shred");
        let name = self.cloud.shred.as_ref().map(|s| s.name.clone()).unwrap_or_default();
        box_.child(title(tr("从云盘删除？"))).child(sub(tf!("《{}》的文件会从云盘里删掉，找不回来。电脑上的原文件不受影响。", name))).child(
            div()
                .flex()
                .gap(px(12.))
                .child(btn("shred-no", tr("留着"), Tone::Soft).flex_1().on_click(cx.listener(|t, _, _, cx| {
                    t.dialog = None;
                    cx.notify()
                })))
                .child(btn("shred-yes", if busy { tr("正在删…") } else { tr("删除") }, Tone::Primary).flex_1().when(busy, |d| d.opacity(0.5)).on_click(cx.listener(|t, _, _, cx| t.shred(cx)))),
        )
    }
    fn shred_row(&mut self, i: usize, s: &Song, fit: Fit, cx: &mut Context<Self>) -> Stateful<Div> {
        let art = self.cov(&s.cover, &s.name, 44., 12., cx);
        let id = s.id;
        let size = self.cloud.files.get(&id).map_or(0, |f| f.1);
        let note = [s.artist.clone(), if size > 0 { bytes(size) } else { String::new() }].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(tr("，"));
        row(("shred", i)).child(art).child(pair(s.name.clone(), note)).child(tint(ic(("shred-x", i), "trash", tf!("从云盘删除《{}》", s.name), c(LOVE))).on_click(cx.listener(move |t, _, _, cx| t.ask_shred(id, cx)))).when(!fit.phone(), |d| d.child(sub(clock(s.ms)).w(px(40.)).flex_none().text_right()))
    }

    // —— 版面 ——

    pub(super) fn cloud_body(&mut self, out: Div, fit: Fit, cx: &mut Context<Self>) -> Div {
        // 整块都能接住拖进来的歌；内容少时也留出一片
        let out = out.min_h(px(320.)).drag_over::<ExternalPaths>(|s, _, _, _| s.bg(ca(RIVER, 0.1)).rounded(gpui_kit::px(18.))).on_drop(cx.listener(|t, f: &ExternalPaths, _, cx| t.add_tunes(f.paths().to_vec(), cx)));
        let jobs = self.job_rows(fit, cx);
        let k = &self.cloud;
        let (songs, end, tidy) = (k.songs.clone(), End::of(k.busy, k.bad, k.more), k.tidy);
        if songs.is_empty() {
            let up = div().flex().mt(px(12.)).child(btn("cloud-first", tr("选几首上传"), Tone::Primary).on_click(cx.listener(|t, _, _, cx| t.choose_tunes(cx))));
            return match end {
                End::Busy => out.children(jobs).child(sub(tr("正在取…"))),
                End::Done => out.children(jobs).child(sub(tr("云盘里还没有歌。可以把电脑上的歌传上来，也可以直接拖到这里。"))).child(up),
                _ => out.children(jobs).children(self.end("cloud-more", End::Bad, None, |t, cx| t.load_cloud(true, cx), cx)),
            };
        }
        let (all, more) = (songs.clone(), k.more);
        let room = if k.max > 0 { tf!("，共 {}", bytes(k.max)) } else { String::new() };
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(44.))
            .pr(px(if fit.phone() { 0. } else { 52. }))
            .child(sub(tf!("{} 首，占用 {}{}", k.count, bytes(k.size), room)).flex_1().min_w_0().truncate())
            .when(!tidy, |d| {
                d.child(tint(ic("cloud-up", "upload", tr("上传歌曲"), c(INK))).on_click(cx.listener(|t, _, _, cx| t.choose_tunes(cx))))
                    .child(tint(ic("play-all", "play", if more { tr("播放已列出的") } else { tr("播放全部") }, c(INK))).on_click(cx.listener(move |t, _, _, cx| t.want((*all).clone(), 0, cx))))
            })
            .child(tint(ic("cloud-tidy", if tidy { "ok" } else { "trash" }, if tidy { tr("整理好了") } else { tr("删除歌曲") }, c(INK))).on_click(cx.listener(|t, _, _, cx| {
                t.cloud.tidy ^= true;
                cx.notify()
            })));
        let n = self.shown.min(songs.len());
        let mut rows = div().flex().flex_col();
        for i in 0..n {
            rows = rows.child(if tidy { self.shred_row(i, &songs[i], fit, cx) } else { self.track("cloud", &songs, i, false, fit, cx) })
        }
        // 先把取到的铺完，再去取下一批
        let next = if n < songs.len() { self.end("cloud-show", End::of(false, false, true), Some(false), |t, cx| t.show_more(cx), cx) } else { self.end("cloud-more", end, super::ease::rolls(&self.list_scroll), |t, cx| t.load_cloud(false, cx), cx) };
        out.child(bar).children(jobs).child(rows).children(next)
    }

    /// 截图用：真的走一遍选文件、排队、传完
    #[cfg(feature = "shot")]
    pub(super) fn demo_add(&mut self, cx: &mut Context<Self>) {
        let dir = std::env::temp_dir();
        let all = ["mp-demo - 一.mp3", "mp-demo - 二.flac", "mp-demo.ncm"].map(|n| dir.join(n));
        for p in &all {
            std::fs::write(p, b"demo").ok();
        }
        self.add_tunes(all.to_vec(), cx)
    }
    /// 截图用：各种样子的几首
    #[cfg(feature = "shot")]
    pub(super) fn demo_jobs(&mut self, cx: &mut Context<Self>) {
        let tune = |n: &str, size| Some(Arc::new(Tune { path: n.into(), file: format!("{n}.mp3"), ext: "mp3".into(), name: n.into(), artist: String::new(), album: String::new(), size }));
        let k = &mut self.cloud;
        let flow = Arc::new(Flow::default());
        flow.reach(5_100_000);
        k.flow = Some(flow);
        k.jobs = vec![
            Job { id: 1, name: "河边录音 04".into(), tune: tune("河边录音 04", 11_900_000), state: Step::Going },
            Job { id: 2, name: "夜航.ncm".into(), tune: None, state: Step::Bad(tr("这是加密的下载文件，传上去也放不了").into()) },
            Job { id: 3, name: "夏天的尾巴".into(), tune: tune("夏天的尾巴", 9_000_000), state: Step::Bad(tr("没有传完，云盘里没有变化").into()) },
        ];
        k.jobs.extend((4..11).map(|i| Job { id: i, name: format!("旧磁带 {i:02}"), tune: tune("旧磁带", 8_000_000), state: Step::Wait }));
        cx.notify()
    }
}

#[cfg(test)]
mod tests {
    use super::{bytes, part};

    #[test]
    fn words() {
        assert_eq!((bytes(100_116_456), bytes(3_221_225_472), bytes(6 << 40)), ("95 MB".into(), "3 GB".into(), "6 TB".into()));
        assert_eq!((part(0, 10), part(999, 1000), part(1000, 1000), part(0, 0)), (0, 99, 100, 100));
    }
}
