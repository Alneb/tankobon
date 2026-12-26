//! Chapter numbers: read from names the way sources and scanlators write them, and written back the way the
//! library names its files (`Chapter 012.5 - Title.cbz`).

use serde::{Deserialize, Serialize};
use std::fmt;

/// A chapter number in tenths, so `12.5` sorts and compares exactly. Negative never happens in names;
/// a chapter without a number has none (`Option<ChapterNumber>`), as Mihon's `-1` means.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChapterNumber(u32);

impl ChapterNumber {
    pub fn from_tenths(t: u32) -> Self {
        ChapterNumber(t)
    }

    pub fn tenths(self) -> u32 {
        self.0
    }

    /// From a float as sources send it (`12.5`). Anything below zero or not finite is no number.
    pub fn from_f64(v: f64) -> Option<Self> {
        (v.is_finite() && v >= 0.0 && v < (u32::MAX / 10) as f64).then(|| ChapterNumber((v * 10.0).round() as u32))
    }

    pub fn as_f64(self) -> f64 {
        f64::from(self.0) / 10.0
    }

    /// The number in a chapter's name: after `Chapter`, `Ch.`, `Chap`, `c`, `#` or `Episode`, else the
    /// first number that is not a volume's (`Vol. 3`, `v03`). `None` when the name has none.
    pub fn parse(name: &str) -> Option<Self> {
        let lower = name.to_lowercase();
        let b = lower.as_bytes();
        // Marked numbers win over bare ones.
        for marker in ["chapter", "chap", "ch.", "ch ", "episode", "ep.", "#"] {
            let mut from = 0;
            while let Some(i) = lower[from..].find(marker) {
                let at = from + i + marker.len();
                if let Some(n) = number_at(b, skip_spaces(b, at)) {
                    return Some(n);
                }
                from = at;
            }
        }
        // `c012` (a `c` not inside a word).
        for (i, w) in b.windows(2).enumerate() {
            if w[0] == b'c' && w[1].is_ascii_digit() && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) {
                return number_at(b, i + 1);
            }
        }
        // The first bare number that is not a volume's.
        let mut i = 0;
        while i < b.len() {
            if b[i].is_ascii_digit() && (i == 0 || !b[i - 1].is_ascii_digit()) {
                if !is_volume_number(b, i) {
                    return number_at(b, i);
                }
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                    i += 1;
                }
                continue;
            }
            i += 1;
        }
        None
    }
}

fn skip_spaces(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && matches!(b[i], b' ' | b'_' | b'-' | b':') {
        i += 1;
    }
    i
}

/// Digits at `i`, with an optional `.d` decimal (one place kept, rounded) or a letter suffix ignored.
fn number_at(b: &[u8], i: usize) -> Option<ChapterNumber> {
    let mut j = i;
    while j < b.len() && b[j].is_ascii_digit() {
        j += 1;
    }
    if j == i {
        return None;
    }
    let whole: u32 = std::str::from_utf8(&b[i..j]).ok()?.parse().ok()?;
    let mut tenths = whole.checked_mul(10)?;
    if j + 1 < b.len() && b[j] == b'.' && b[j + 1].is_ascii_digit() {
        let mut k = j + 1;
        while k < b.len() && b[k].is_ascii_digit() {
            k += 1;
        }
        let frac: f64 = format!("0.{}", std::str::from_utf8(&b[j + 1..k]).ok()?).parse().ok()?;
        tenths += (frac * 10.0).round() as u32;
    }
    Some(ChapterNumber(tenths))
}

/// Whether the number at `i` follows `vol`, `vol.`, `volume` or a lone `v`.
fn is_volume_number(b: &[u8], i: usize) -> bool {
    let before = std::str::from_utf8(&b[..i]).unwrap_or("").trim_end_matches([' ', '.', '_', '-']);
    before.ends_with("vol") || before.ends_with("volume") || {
        before.ends_with('v') && before.len().checked_sub(2).is_none_or(|k| !before.as_bytes()[k].is_ascii_alphanumeric())
    }
}

impl fmt::Display for ChapterNumber {
    /// `012` or `012.5`: three digits so file names sort, a decimal only when there is one.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (whole, tenth) = (self.0 / 10, self.0 % 10);
        if tenth == 0 { write!(f, "{whole:03}") } else { write!(f, "{whole:03}.{tenth}") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Option<f64> {
        ChapterNumber::parse(s).map(ChapterNumber::as_f64)
    }

    #[test]
    fn reads_the_ways_names_are_written() {
        assert_eq!(p("Chapter 12"), Some(12.0));
        assert_eq!(p("Ch. 12.5: The Return"), Some(12.5));
        assert_eq!(p("Vol.3 Ch.25"), Some(25.0));
        assert_eq!(p("Vol. 03 Chapter 007 - Title"), Some(7.0));
        assert_eq!(p("v03 c012 (TCB)"), Some(12.0));
        assert_eq!(p("Berserk 364"), Some(364.0));
        assert_eq!(p("Episode 4"), Some(4.0));
        assert_eq!(p("#105"), Some(105.0));
        assert_eq!(p("Oneshot"), None);
        assert_eq!(p("Volume 2"), None);
    }

    #[test]
    fn a_word_ending_in_c_is_not_a_marker() {
        // "Epic 5" is chapter 5 by the bare-number rule, not by a `c` marker on "Epic".
        assert_eq!(p("Epic 5"), Some(5.0));
    }

    #[test]
    fn prints_for_sortable_file_names() {
        assert_eq!(ChapterNumber::from_tenths(120).to_string(), "012");
        assert_eq!(ChapterNumber::from_tenths(125).to_string(), "012.5");
        assert_eq!(ChapterNumber::from_tenths(11000).to_string(), "1100");
        assert!(ChapterNumber::from_tenths(125) < ChapterNumber::from_tenths(130));
    }

    #[test]
    fn floats_from_sources() {
        assert_eq!(ChapterNumber::from_f64(12.5).map(ChapterNumber::tenths), Some(125));
        assert_eq!(ChapterNumber::from_f64(-1.0), None);
        assert_eq!(ChapterNumber::from_f64(f64::NAN), None);
    }
}
