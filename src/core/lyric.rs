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
/// 丢掉的多是简体字库里没有的日文字形。一行一个字：字、读音、前面要是什么、后面要是什么、译文里要有哪个字。
/// 空的不作要求；最后一项为空，是单看前后就够确定的
type Clue = (char, &'static str, &'static [&'static str], &'static [&'static str], &'static str);
#[rustfmt::skip]
const CLUES: &[Clue] = &[
    ('顔', "ga o", &["笑"], &[], ""), ('顔', "ga o", &["横", "素"], &[], ""), ('顔', "ka o", &[], &[], "脸颜"),
    ('戻', "mo do", &["取り"], &["さ", "し", "す", "せ", "そ"], ""), ('戻', "mo do", &[], &["さ", "し", "す", "せ", "ら", "り", "る", "れ", "ろ", "っ"], "回返"),
    ('処', "", &["何"], &["か", "へ", "に", "で", "ま", "も", "だ"], ""),
    ('変', "ka", &["さに"], &["わ"], ""), ('変', "ka", &[], &["わ", "え"], "变改"),
    ('伝', "tsu ta", &[], &["わ", "え"], "传"), ('涙', "na mi da", &[], &[], "泪"), ('桜', "sa ku ra", &[], &[], "樱"), ('黒', "ku ro", &[], &[], "黑"),
    ('続', "tsu zu", &[], &["か", "き", "く", "け", "い"], "继续持"), ('歩', "a ru", &[], &["か", "き", "く", "け", "こ", "い"], "走步"),
    ('覚', "o bo", &[], &["え"], "记"), ('覚', "sa", &[], &["め"], "醒"), ('壊', "ko wa", &[], &["さ", "し", "す", "せ", "れ"], "坏毁"),
    ('焼', "ya", &[], &["か", "き", "く", "け", "い"], "烧灼"), ('咲', "sa", &[], &["か", "き", "く", "け", "い"], "绽盛"), ('砕', "ku da", &[], &["か", "き", "く", "け", "い"], "碎"),
    ('繋', "tsu na", &[], &["が", "ぎ", "ぐ", "げ", "い"], "连系牵"), ('揺', "yu", &[], &["ら", "り", "る", "れ"], "摇"), ('渇', "ka wa", &[], &["か", "き", "く", "い"], "渴"),
    ('帰', "ka e", &[], &["ら", "り", "る", "れ", "ろ", "っ"], "归回"), ('満', "mi", &[], &["た", "ち", "つ"], "满"), ('呪', "no ro", &[], &["い", "わ", "う"], "咒"),
];
/// 存坏的歌词里常混进来的简体字，日文都不用左边这种写法
#[rustfmt::skip]
const PLAIN: &[(char, char)] = &[('记', '記'), ('嗫', '囁'), ('访', '訪'), ('还', '還'), ('侧', '側'), ('场', '場'), ('优', '優'), ('爱', '愛'), ('见', '見'), ('时', '時'), ('间', '間'), ('风', '風'), ('谁', '誰'), ('远', '遠'), ('离', '離'), ('飞', '飛'), ('伤', '傷'), ('颜', '顔'), ('怀', '懐'), ('过', '過'), ('话', '話'), ('语', '語'), ('诗', '詩'), ('认', '認'), ('爷', '爺'), ('绊', '絆'), ('约', '約'), ('终', '終'), ('结', '結'), ('红', '紅'), ('绿', '緑'), ('开', '開'), ('闭', '閉'), ('闻', '聞'), ('门', '門'), ('东', '東'), ('车', '車'), ('鸟', '鳥'), ('馆', '館'), ('岁', '歳'), ('忆', '憶'), ('应', '応')];
/// 按前后的假名和译文推断坏字，只有一个字说得通才补，罗马音跟着补。只管有假名的句子
pub fn guess(lines: &mut [Line]) {
    if !broken(lines) {
        return;
    }
    for l in lines.iter_mut().filter(|l| l.text.chars().any(|c| matches!(c, '\u{3041}'..='\u{30FF}'))) {
        l.text = l.text.chars().map(|c| PLAIN.iter().find(|p| p.0 == c).map_or(c, |p| p.1)).collect();
        if !l.text.contains(LOST) {
            continue;
        }
        let (mut out, mut says) = (String::new(), vec![]);
        for (i, c) in l.text.char_indices() {
            if c != LOST {
                out.push(c);
                continue;
            }
            let after = &l.text[i + c.len_utf8()..];
            let fits = |x: &&Clue| (x.2.is_empty() || x.2.iter().any(|b| out.ends_with(b))) && (x.3.is_empty() || x.3.iter().any(|a| after.starts_with(a)));
            let sure = CLUES.iter().filter(fits).find(|x| x.4.is_empty());
            // 连着丢了两个字的，前后都靠不住
            let hinted: Vec<_> = CLUES.iter().filter(fits).filter(|x| !x.4.is_empty() && x.4.chars().any(|h| l.tr.contains(h))).collect();
            let one = sure.or_else(|| hinted.first().copied().filter(|a| hinted.iter().all(|b| b.0 == a.0))).filter(|_| !after.starts_with(LOST) && !out.ends_with(LOST));
            out.push(one.map_or(LOST, |x| x.0));
            says.push(one.map_or("", |x| x.1))
        }
        l.text = out;
        // 罗马音里也丢了同样多的，一个对一个
        if l.ro.matches(LOST).count() == says.len() {
            let mut says = says.into_iter();
            let mut ro = String::new();
            for c in l.ro.chars() {
                match (c == LOST).then(|| says.next().unwrap_or("")) {
                    None => ro.push(c),
                    Some("") => ro.push(c),
                    Some(s) => ro.push_str(&format!(" {s} ")),
                }
            }
            l.ro = ro.split_whitespace().collect::<Vec<_>>().join(" ")
        }
    }
}
/// 还补不上的写成空格子，看得出缺一个字
pub fn blank(lines: &mut [Line]) {
    for l in lines {
        for s in [&mut l.text, &mut l.tr, &mut l.ro] {
            if s.contains(LOST) { *s = s.replace(LOST, "□") }
        }
    }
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

/// 网易云自己存坏了的字，存成了这个，原来是什么已经没有了
const LOST: char = '\u{FFFD}';
pub fn broken(lines: &[Line]) -> bool {
    lines.iter().any(|l| l.text.contains(LOST))
}
/// 用同一首歌别的版本补坏字：整句的假名、字母、标点都一样，汉字只差一点，才照着换
pub fn mend(lines: &mut [Line], other: &[Line]) {
    let han = |c: char| matches!(c, '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}');
    let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<Vec<_>>();
    let near = |a: &[char], b: &[char]| {
        let (mut same, mut off) = (0, 0);
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| {
            if *x == LOST { return *y != LOST }
            if x == y { same += 1; return true }
            // 同时丢了字形的常常还有几个换成了简体
            off += 1;
            han(*x) && han(*y)
        }) && same >= 2 && off * 3 <= same
    };
    for l in lines.iter_mut().filter(|l| l.text.contains(LOST)) {
        let a = bare(&l.text);
        let Some(b) = other.iter().map(|o| bare(&o.text)).find(|b| near(&a, b)) else { continue };
        // 只换字，空格和逐字的位置不动；都是三个字节，长度不变
        let mut b = b.into_iter();
        let new: String = l.text.chars().map(|c| if c.is_whitespace() { c } else { b.next().unwrap_or(c) }).collect();
        if new.len() == l.text.len() { l.text = new }
    }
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
    fn mends_lost_characters_only_from_the_same_line() {
        let good = merge("[00:09]空が変わるよ 優しい\n[00:11]海が変わるよ 優しい", "");
        let mut l = merge("[00:01]空が\u{FFFD}わるよ  优しい\n[00:02]山は\u{FFFD}わる", "");
        assert!(broken(&l));
        mend(&mut l, &good);
        assert_eq!((l[0].text.as_str(), l[1].text.as_str()), ("空が変わるよ  優しい", "山は\u{FFFD}わる"));
        // 逐字的位置还对得上
        let mut w = merge_words("[1000,900](1000,300,0)空が(1300,300,0)\u{FFFD}わる(1600,300,0)よ", "", "", "");
        mend(&mut w, &merge("[00:05]空が変わるよ", ""));
        assert_eq!(&w[0].text[w[0].words[1].part.clone()], "変わる");
        // 旧版本自己也坏的不用
        mend(&mut l, &merge("[00:02]山は\u{FFFD}わる", ""));
        assert!(broken(&l));
    }

    #[test]
    fn guesses_only_when_one_character_fits() {
        let mut l = merge("[00:01]キミが\u{FFFD}を忘れるなら\n[00:02]想いが\u{FFFD}わるなら\n[00:03]キミの笑\u{FFFD}が取り\u{FFFD}せる\n[00:04]\u{FFFD}る\n[00:05]眼\u{FFFD}", "[00:01]忘了眼泪\n[00:02]还会相遇\n[00:04]回去\n[00:05]泪");
        romaji(&mut l, "", "[00:01]ki mi ga \u{FFFD} wo\n[00:03]e \u{FFFD} ga to ri \u{FFFD}se ru");
        guess(&mut l);
        // 说不准是变还是传、是归还是返的不补；没有假名的不管
        assert_eq!(l.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["キミが涙を忘れるなら", "想いが\u{FFFD}わるなら", "キミの笑顔が取り戻せる", "\u{FFFD}る", "眼\u{FFFD}"]);
        assert_eq!((l[0].ro.as_str(), l[2].ro.as_str()), ("ki mi ga na mi da wo", "e ga o ga to ri mo do se ru"));
        let mut m = merge("[00:01]优しい\u{FFFD}\n[00:02]优しい\n[00:03]优", "");
        guess(&mut m);
        assert_eq!((m[1].text.as_str(), m[2].text.as_str()), ("優しい", "优"));
        blank(&mut l);
        assert!(!broken(&l) && l[1].text.contains('□'));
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
