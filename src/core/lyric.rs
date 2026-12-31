//! 歌词：有逐字歌词就用它，没有时用普通 LRC；译文按最近时间对应。
use std::ops::Range;

/// 一个字或一个词：在这句里的位置（字节），以及唱的起止时间
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Word {
    pub part: Range<usize>,
    pub at: u64,
    pub end: u64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub at: u64,
    pub text: String,
    pub tr: String,
    /// 罗马音
    pub ro: String,
    /// 逐字时间；普通歌词没有
    pub words: Vec<Word>,
}
impl Line {
    /// 唱到哪里：前面已唱完的字节数，和正在唱的那个字及其进度（0–1）
    pub fn sung(&self, ms: u64) -> (usize, Option<(Range<usize>, f32)>) {
        let Some(i) = self.words.partition_point(|w| w.at <= ms).checked_sub(1) else { return (0, None) };
        let w = &self.words[i];
        if ms >= w.end {
            return (w.part.end, None);
        }
        // 一个词里再按字母分，英文长词才不会一下子整个变色
        let text = &self.text[w.part.clone()];
        let n = text.chars().count().max(1) as f32;
        let done = (ms - w.at) as f32 / (w.end - w.at) as f32 * n;
        let mut at = w.part.start;
        for (k, ch) in text.chars().enumerate() {
            let next = at + ch.len_utf8();
            if done < (k + 1) as f32 {
                return (at, Some((at..next, done - k as f32)));
            }
            at = next
        }
        (w.part.end, None)
    }
    /// 这句还有字没唱完，画面需要跟着动
    pub fn moving(&self, ms: u64) -> bool {
        self.words.last().is_some_and(|w| ms < w.end)
    }
}

fn stamp(s: &str) -> Option<u64> {
    let (m, rest) = s.split_once(':')?;
    let (sec, frac) = rest.split_once(['.', ':']).unwrap_or((rest, "0"));
    let ms = format!("{frac:0<3}").get(..3)?.parse::<u64>().ok()?;
    Some(m.parse::<u64>().ok()? * 60_000 + sec.parse::<u64>().ok()? * 1000 + ms)
}

pub fn parse_lrc(src: &str) -> Vec<Line> {
    let mut out = vec![];
    for raw in src.lines() {
        let (mut rest, mut at) = (raw.trim(), vec![]);
        while let Some((tag, tail)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            match stamp(tag) {
                Some(t) => at.push(t),
                None => break,
            }
            rest = tail.trim_start();
        }
        let text = rest.trim();
        if !text.is_empty() && !text.starts_with('{') {
            out.extend(at.into_iter().map(|at| Line { at, text: text.into(), ..Default::default() }));
        }
    }
    out.sort_by_key(|l| l.at);
    out
}

/// 写回普通 LRC，给别的程序读
pub fn to_lrc(lines: &[Line]) -> String {
    lines.iter().map(|l| format!("[{:02}:{:02}.{:02}]{}\n", l.at / 60_000, l.at / 1000 % 60, l.at / 10 % 100, l.text)).collect()
}

/// `16210,3460` 或 `16210,670,0`
fn span(s: &str) -> Option<(u64, u64)> {
    let mut n = s.split(',').map(|x| x.trim().parse::<u64>());
    let (at, long) = (n.next()?.ok()?, n.next()?.ok()?);
    n.all(|x| x.is_ok()).then_some((at, long))
}
/// 逐字歌词的一句：`[16210,3460](16210,670,0)字(16880,410,0)字`。歌词本身可能带括号，只认时间标记
fn parse_words(raw: &str) -> Option<Line> {
    let (head, mut rest) = raw.trim().strip_prefix('[')?.split_once(']')?;
    let (at, _) = span(head)?;
    let mut line = Line { at, ..Default::default() };
    let tag = |s: &str| s.strip_prefix('(').and_then(|r| r.split_once(')')).and_then(|(t, tail)| (t.split(',').count() == 3).then(|| span(t))?.map(|t| (t, tail.len())));
    while let Some(((at, long), left)) = tag(rest) {
        rest = &rest[rest.len() - left..];
        let end = rest.char_indices().find(|(i, ch)| *ch == '(' && tag(&rest[*i..]).is_some()).map_or(rest.len(), |x| x.0);
        let from = line.text.len();
        line.text.push_str(&rest[..end]);
        line.words.push(Word { part: from..line.text.len(), at, end: at + long });
        rest = &rest[end..]
    }
    // 去掉首尾空白，位置跟着移
    let (lead, len) = (line.text.len() - line.text.trim_start().len(), line.text.trim().len());
    line.text = line.text.trim().to_string();
    for w in &mut line.words {
        w.part = w.part.start.saturating_sub(lead).min(len)..w.part.end.saturating_sub(lead).min(len)
    }
    line.words.retain(|w| !w.part.is_empty());
    (!line.words.is_empty()).then_some(line)
}
/// 逐字歌词。开头的作词、作曲是单独的 JSON 行，照样留下
pub fn parse_yrc(src: &str) -> Vec<Line> {
    let mut out: Vec<_> = src
        .lines()
        .filter_map(|raw| {
            if !raw.trim_start().starts_with('{') {
                return parse_words(raw);
            }
            let v: serde_json::Value = serde_json::from_str(raw.trim()).ok()?;
            let text: String = v["c"].as_array()?.iter().filter_map(|c| c["tx"].as_str()).collect();
            (!text.trim().is_empty()).then(|| Line { at: v["t"].as_u64().unwrap_or(0), text: text.trim().into(), ..Default::default() })
        })
        .collect();
    out.sort_by_key(|l| l.at);
    // 一句都没有逐字时间，不如用普通歌词
    if out.iter().any(|l| !l.words.is_empty()) { out } else { vec![] }
}

/// 按最近的时间配到各句上
fn pair(lines: &mut [Line], other: Vec<Line>, put: impl Fn(&mut Line, String)) {
    for t in other {
        if let Some(l) = lines.iter_mut().min_by_key(|l| l.at.abs_diff(t.at)).filter(|l| l.at.abs_diff(t.at) < 400) {
            put(l, t.text)
        }
    }
}
fn translate(lines: &mut [Line], tr: &str) {
    pair(lines, parse_lrc(tr), |l, s| l.tr = s)
}
/// 配上罗马音。`yro` 是按逐字歌词的时间给的，没有时用普通的；本来就是英文的句子不重复写一遍
pub fn romaji(lines: &mut [Line], yro: &str, ro: &str) {
    let mut all = parse_lrc(yro);
    if all.is_empty() { all = parse_yrc(yro) }
    if all.is_empty() { all = parse_lrc(ro) }
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    pair(lines, all, |l, s| l.ro = if plain(&s) == plain(&l.text) { String::new() } else { s.split_whitespace().collect::<Vec<_>>().join(" ") })
}

pub fn merge(lrc: &str, tr: &str) -> Vec<Line> {
    let mut lines = parse_lrc(lrc);
    translate(&mut lines, tr);
    lines
}
/// `ytr` 是按逐字歌词的时间给的译文，没有时用普通译文
pub fn merge_words(yrc: &str, ytr: &str, lrc: &str, tr: &str) -> Vec<Line> {
    let mut lines = parse_yrc(yrc);
    if lines.is_empty() {
        return merge(lrc, tr);
    }
    translate(&mut lines, if parse_lrc(ytr).is_empty() { tr } else { ytr });
    lines
}

/// 一个字大约占几拍。日文里的汉字多半读两拍，拗音不单独占拍，字母几个合一拍，空格和标点不唱
fn beats(ch: char, kana: bool) -> f32 {
    match ch {
        'ゃ' | 'ゅ' | 'ょ' | 'ャ' | 'ュ' | 'ョ' | 'ぁ' | 'ァ' | 'ィ' | 'ゥ' | 'ェ' | 'ォ' => 0.4,
        '\u{4e00}'..='\u{9fff}' if kana => 1.8,
        c if c.is_ascii_alphanumeric() => 0.35,
        c if c.is_alphanumeric() => 1.,
        _ => 0.,
    }
}
/// 没有逐字时间的歌，按句子长短估算每个字什么时候唱。和 `lines` 一一对应，不适合估的是空的。
/// 是猜的，拖长音和停顿对不上
pub fn guess(lines: &[Line]) -> Vec<Vec<Word>> {
    // 本来就有的不猜；作词、作曲这些也不猜
    if lines.iter().any(|l| !l.words.is_empty()) { return vec![vec![]; lines.len()] }
    let load: Vec<f32> = lines.iter().map(|l| {
        let kana = l.text.chars().any(|c| ('\u{3040}'..='\u{30ff}').contains(&c));
        if l.text.contains([':', '：']) { 0. } else { l.text.chars().map(|c| beats(c, kana)).sum() }
    }).collect();
    let gap = |i: usize| lines[i + 1..].iter().map(|l| l.at).find(|at| *at > lines[i].at).map(|at| (at - lines[i].at) as f32);
    // 这首歌平常唱多快：一拍几毫秒，取中间那个
    let mut pace: Vec<f32> = (0..lines.len()).filter(|i| load[*i] > 0.).filter_map(|i| Some(gap(i)? / load[i])).collect();
    pace.sort_by(f32::total_cmp);
    let pace = pace.get(pace.len() / 2).copied().unwrap_or(300.).clamp(100., 700.);
    (0..lines.len()).map(|i| {
        if load[i] <= 0. { return vec![] }
        // 句尾留一点喘气；后面是间奏的，不跟着拖长
        let long = (gap(i).unwrap_or(f32::MAX) * 0.94).min(load[i] * pace * 1.3);
        let (l, mut out, mut done) = (&lines[i], Vec::<Word>::new(), 0.);
        let kana = l.text.chars().any(|c| ('\u{3040}'..='\u{30ff}').contains(&c));
        let when = |b: f32| l.at + (b / load[i] * long) as u64;
        for (k, ch) in l.text.char_indices() {
            let (n, end) = (beats(ch, kana), k + ch.len_utf8());
            // 不唱的跟着前一个字走
            match out.last_mut().filter(|_| n == 0.) {
                Some(w) => w.part.end = end,
                None => out.push(Word { part: k..end, at: when(done), end: when(done + n) }),
            }
            done += n
        }
        out
    }).collect()
}

/// 当前行；还没唱到第一句时为 None
pub fn current(lines: &[Line], ms: u64) -> Option<usize> {
    lines.partition_point(|l| l.at <= ms).checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lrc() {
        let l = merge("[by:x]\n[00:01.5]甲\n[00:03.250][00:09.00]乙\n[00:05.00]\n{\"t\":0}", "[00:01.500]A\n[00:03.3]B");
        assert_eq!(l.iter().map(|l| (l.at, l.text.as_str(), l.tr.as_str())).collect::<Vec<_>>(), [(1500, "甲", "A"), (3250, "乙", "B"), (9000, "乙", "")]);
        assert_eq!((current(&l, 0), current(&l, 1500), current(&l, 99999)), (None, Some(0), Some(2)));
        assert_eq!(current(&[], 5), None);
        let far = [Line { at: 3_723_450, text: "丙".into(), ..Default::default() }];
        assert_eq!((to_lrc(&l[..2]).as_str(), to_lrc(&far).as_str()), ("[00:01.50]甲\n[00:03.25]乙\n", "[62:03.45]丙\n"));
        assert_eq!(parse_lrc(&to_lrc(&far)), far);
    }

    const YRC: &str = "{\"t\":0,\"c\":[{\"tx\":\"作词: \"},{\"tx\":\"某人\"}]}\n[1000,2000](1000,500,0)河(1500,500,0)岸 (2500,500,0)(夜)\n[4000,1000](4000,1000,0)light \n坏行\n[5000,x](1,2,3)坏";

    #[test]
    fn words_keep_their_place() {
        let l = merge_words(YRC, "", "[00:01]普通", "[00:01.2]bank");
        assert_eq!(l.iter().map(|l| (l.at, l.text.as_str(), l.words.len())).collect::<Vec<_>>(), [(0, "作词: 某人", 0), (1000, "河岸 (夜)", 3), (4000, "light", 1)]);
        assert_eq!(l[1].tr, "bank");
        let parts: Vec<_> = l[1].words.iter().map(|w| &l[1].text[w.part.clone()]).collect();
        assert_eq!(parts, ["河", "岸 ", "(夜)"]);
        // 只有制作信息时退回普通歌词；译文优先用配套的
        assert_eq!(merge_words("{\"t\":0,\"c\":[{\"tx\":\"x\"}]}", "", "[00:01]普通", "")[0].text, "普通");
        assert_eq!(merge_words(YRC, "[00:01.0]A", "", "[00:01.0]B")[1].tr, "A");
    }

    #[test]
    fn romaji_goes_with_its_line() {
        let mut l = merge("[00:01]君が好き\n[00:03]Love You", "");
        romaji(&mut l, "", "[00:01.1]ki mi  ga su ki \n[00:03]love you");
        assert_eq!((l[0].ro.as_str(), l[1].ro.as_str()), ("ki mi ga su ki", ""));
        romaji(&mut l, "[1000,500](1000,200,0)a(1200,300,0)b", "[00:01]x");
        assert_eq!(l[0].ro, "ab");
    }
    #[test]
    fn guesses_only_when_there_is_nothing_better() {
        let l = merge("[00:00]作词：某人\n[00:01]一二三四\n[00:02]五六七八\n[00:03]九 十!\n[00:30]light\n[00:31]終わる\n[00:33]一二三四\n[00:34]一二三四\n[00:35]完", "");
        let g = guess(&l);
        assert_eq!(g.len(), l.len());
        assert!(g[0].is_empty());
        // 平常一拍 250 毫秒，四个字占满一句，句尾留一点
        assert_eq!((g[1].len(), g[1][0].at, g[1][3].end), (4, 1000, 1940));
        // 后面隔了 27 秒，不跟着拖长；空格和标点跟着前一个字
        assert_eq!(g[3].iter().map(|w| w.part.clone()).collect::<Vec<_>>(), [0..4, 4..8]);
        assert!(g[3][1].end < 4000);
        // 汉字比假名久，接得上、不倒退
        let w = &g[5];
        assert!(w[0].end - w[0].at > w[1].end - w[1].at);
        assert!(g.iter().flatten().all(|w| w.at <= w.end) && g.iter().all(|l| l.windows(2).all(|w| w[0].end == w[1].at)));
        assert!(guess(&merge_words(YRC, "", "", "")).iter().all(Vec::is_empty));
        assert!(guess(&[]).is_empty());
    }
    #[test]
    fn sung_moves_through_a_line() {
        let l = merge_words(YRC, "", "", "");
        assert_eq!(l[1].sung(900), (0, None));
        assert_eq!(l[1].sung(1250), (0, Some((0..3, 0.5))));
        assert_eq!(l[1].sung(2200), (7, None)); // 两个字之间停住
        assert_eq!(l[1].sung(9000), (l[1].text.len(), None));
        // 长词按字母走
        assert_eq!(l[2].sung(4500), (2, Some((2..3, 0.5))));
        assert!(l[2].moving(4500) && !l[2].moving(5000) && !l[0].moving(0));
    }
}
