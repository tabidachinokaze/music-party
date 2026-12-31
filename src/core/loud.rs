//! 音量均衡：按网易云给的响度数据调每首歌的音量，听起来差不多响。
//! 数据跟着音源地址一起来，写在缓存的歌旁边，下次放不用再问。
use serde_json::Value;
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Loud {
    /// 还没问过
    #[default]
    Unknown,
    /// 问过，这首没有
    Nothing,
    /// 要调多少分贝，和最响处有多满（1 为满）
    Is { gain: f32, peak: f32 },
}

/// 网易云的数据是按较轻的标准算的，照搬会让所有歌都小一截，统一抬高一点
const LIFT: f32 = 4.;
/// 不知道多响时，当成常见的流行歌
const USUAL: f32 = -8.;

impl Loud {
    pub fn parse(d: &Value) -> Self {
        let n = |k: &str| d[k].as_f64().map(|v| v as f32).filter(|v| v.is_finite());
        match (n("gain"), n("peak")) {
            (Some(gain), Some(peak)) if peak > 0. && gain.abs() < 40. => Self::Is { gain, peak },
            _ => Self::Nothing,
        }
    }
    /// 音量乘以多少
    pub fn factor(self) -> f32 {
        let (gain, peak) = if let Self::Is { gain, peak } = self { (gain, peak) } else { (USUAL, 1.) };
        // 抬高也不能超过满格，否则会破音
        10f32.powf((gain + LIFT) / 20.).min(1. / peak.max(0.1)).clamp(0.1, 3.)
    }
    pub(super) fn read(song: &Path) -> Self {
        let Ok(s) = std::fs::read_to_string(song.with_extension("gain")) else { return Self::Unknown };
        match s.split_once(' ').and_then(|(g, p)| Some((g.parse().ok()?, p.parse().ok()?))) {
            Some((gain, peak)) => Self::Is { gain, peak },
            None => Self::Nothing,
        }
    }
    pub(super) fn save(self, song: &Path) {
        let s = match self {
            Self::Unknown => return,
            Self::Nothing => String::new(),
            Self::Is { gain, peak } => format!("{gain} {peak}"),
        };
        let _ = std::fs::write(song.with_extension("gain"), s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn songs_come_out_equally_loud() {
        let db = |g: f64, p: f64| 20. * Loud::parse(&json!({"gain": g, "peak": p})).factor().log10();
        // 响的歌压低，轻的歌抬高，但不超过满格
        assert!((db(-9., 1.) + 5.).abs() < 0.01);
        assert!((db(-2., 0.5) - 2.).abs() < 0.01);
        assert!((db(-0.8, 0.76) - 2.38).abs() < 0.01);
        assert!(db(5., 1.).abs() < 0.01);
        for bad in [json!({}), json!({"gain": 0, "peak": 0}), json!({"gain": null, "peak": 1})] {
            assert_eq!(Loud::parse(&bad), Loud::Nothing)
        }
        assert_eq!(Loud::Nothing.factor(), Loud::Unknown.factor());
    }
    #[test]
    fn remembered_beside_the_song() {
        let song = std::env::temp_dir().join(format!("music-party-loud-{}", std::process::id()));
        assert_eq!(Loud::read(&song), Loud::Unknown);
        for l in [Loud::Nothing, Loud::Is { gain: -7.25, peak: 0.5 }] {
            l.save(&song);
            assert_eq!(Loud::read(&song), l)
        }
        let _ = std::fs::remove_file(song.with_extension("gain"));
    }
}
