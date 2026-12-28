//! 歌词：优先逐字歌词的行时间，缺失时用普通 LRC；译文按最近时间对应。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub at: u64,
    pub text: String,
    pub tr: String,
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
            out.extend(at.into_iter().map(|at| Line { at, text: text.into(), tr: String::new() }));
        }
    }
    out.sort_by_key(|l| l.at);
    out
}

pub fn merge(lrc: &str, tr: &str) -> Vec<Line> {
    let mut lines = parse_lrc(lrc);
    for t in parse_lrc(tr) {
        if let Some(l) = lines.iter_mut().min_by_key(|l| l.at.abs_diff(t.at)).filter(|l| l.at.abs_diff(t.at) < 400) {
            l.tr = t.text;
        }
    }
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
}
