//! Chapter numbers recognised from a whole chapter list, not one name at a time.
//!
//! A port of Mihon's `ChapterRecognition` (Apache-2.0, <https://github.com/mihonapp/mihon>), tests included. Each
//! name is read on its own first: the volume or season is taken out, a part becomes the letter of a sub-chapter, and
//! the chapter number is the number after `ch.` or else the first one left. The whole list then fills in what single
//! names don't tell: numbers every similar name shares are not the chapter number ("Group 2 Chapter 386"), and
//! chapters without a number are numbered after the chapters around them ("Chapter 10", "Bonus", "Chapter 11" gives
//! the bonus 10.5).

use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

/// A number with optional decimals and a trailing word or letter, e.g. 12, 12.5, 12a, 12.extra.
const NUMBER: &str = r"([0-9]+)(\.[0-9]+)?(\.?[a-z]+)?";

fn re(s: &str) -> Regex {
    Regex::new(s).expect("a valid built-in pattern")
}

/// `Vol.1 Ch. 4` gives 4. (Mihon uses a look-behind; the number is the capture here.)
static BASIC: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"ch\. *{NUMBER}")));
static NUMBER_RE: LazyLock<Regex> = LazyLock::new(|| re(NUMBER));
/// `Punch Ver002 028` gives `Punch  028`.
static UNWANTED: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:ver|version)[^a-z]?[0-9]+"));
/// `Chapter 083 (V09) - September 2nd: Part 5`, as files are named here: what follows is a title, and says no number.
static OWN_NAME: LazyLock<Regex> = LazyLock::new(|| re(r"(\bchapter [0-9]{3,}(?:\.[0-9]+)? \(v[0-9]+\)) - .*$"));
/// `016x5` and `018#1` give `016.5` and `018.1`: extras in files made by coldstore. Three digits, so that `2x4` in a
/// title stays as it is.
static EXTRA_OF: LazyLock<Regex> = LazyLock::new(|| re(r"\b([0-9]{3,})[x#]([0-9])\b"));
/// `12 special` gives `12special`.
static UNWANTED_SPACE: LazyLock<Regex> = LazyLock::new(|| re(r"\s(extra|special|omake)"));
/// A volume or season; the short forms only right before the number, since `s` also ends words.
static VOLUME: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:(?:vol(?:ume)?|season)[^a-z0-9]? *|[vs]\.?)([0-9]+(?:\.[0-9]+)?)\b"));
/// `Chapter 1.5 Part II` gives the letter b.
static PART: LazyLock<Regex> = LazyLock::new(|| re(r"\bpart\.? *([0-9]+|i{1,3}|iv|vi{0,3}|ix|x)\b"));
static ANY_NUMBER: LazyLock<Regex> = LazyLock::new(|| re(r"[0-9]+(?:\.[0-9]+)?"));
/// A number after this is the chapter number, even when every similar name has the same one.
static CHAPTER_PREFIX: LazyLock<Regex> = LazyLock::new(|| re(r"(?:\b(?:ch|chap|chapter|ep|episode)\.? *|#)$"));
static BONUS: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:extra|bonus|omake|special|side ?story|afterword|interlude)"));
static PROLOGUE: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:prologue|one.?shot|pilot)\b"));

/// `NOiSE - Chapter 001`: a folder that holds several works names each chapter after its work.
static WORK: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^(.*?)\s+-\s+(?:chapter|ch\.?|episode|ep\.?)\s*[0-9]"));

/// The work a chapter belongs to inside a series folder: `"noise"` for "NOiSE - Chapter 001", empty for the main
/// work. The web UI uses the same rule (`web/src/lib/chapters.js`).
pub fn work_of(name: &str) -> String {
    WORK.captures(name).and_then(|c| c.get(1)).map(|m| m.as_str().to_lowercase()).unwrap_or_default()
}

const ROMAN: [&str; 10] = ["i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x"];

/// One chapter as a source lists it. A number or volume the source gave wins over the name's.
#[derive(Clone, Debug, Default)]
pub struct Listed<'a> {
    pub name: &'a str,
    /// The source's number; `None` when it gave none (Tachiyomi's `-1`). `-2` is kept: some sources mean it.
    pub number: Option<f64>,
    pub volume: Option<f64>,
}

/// What was recognised: `"10.5"`, `"19a"`; `None` when nothing could be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Numbering {
    pub volume: Option<String>,
    pub chapter: Option<String>,
}

impl Numbering {
    /// The chapter number to sort and compare by: a letter counts as tenths (19a is 19.1), see [`to_f64`].
    pub fn chapter_f64(&self) -> Option<f64> {
        self.chapter.as_deref().and_then(to_f64)
    }

    pub fn volume_f64(&self) -> Option<f64> {
        self.volume.as_deref().and_then(|v| v.parse().ok())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Recognized {
    value: f64,
    letter: Option<char>,
}

impl Recognized {
    fn plain(value: f64) -> Self {
        Recognized { value, letter: None }
    }

    fn text(self) -> String {
        let mut s = format_number(self.value);
        if let Some(l) = self.letter {
            s.push(l);
        }
        s
    }
}

/// `#.###`: no trailing zeros, at most three decimals.
fn format_number(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// A recognised number as a float. A letter counts only without decimals, from .1 for a up to .9 for i:
/// 19a is 19.1, 1.5a is 1.5.
pub fn to_f64(number: &str) -> Option<f64> {
    let letter = number.chars().last().filter(char::is_ascii_alphabetic);
    let digits = if letter.is_some() { &number[..number.len() - 1] } else { number };
    let value: f64 = digits.parse().ok()?;
    match letter {
        Some(l) if !number.contains('.') && ('a'..='i').contains(&l) => Some(value + f64::from(l as u8 - b'a' + 1) / 10.0),
        _ => Some(value),
    }
}

/// Recognises the numbers of `chapters`, listed **from the most to the least recent** (as sources list them).
/// `title` is the series' title, taken out of each name first.
pub fn recognize(title: &str, chapters: &[Listed<'_>]) -> Vec<Numbering> {
    let names: Vec<String> = chapters.iter().map(|c| clean_name(title, c.name)).collect();
    let known: Vec<bool> = chapters.iter().map(|c| c.number.is_some()).collect();
    let shared = shared_numbers(&names, &known);
    let mut numbers: Vec<Option<Recognized>> = chapters
        .iter()
        .enumerate()
        .map(|(i, c)| match c.number {
            Some(n) => Some(Recognized::plain(n)),
            None => parse_name(&remove_ranges(&names[i], &shared[i])),
        })
        .collect();
    let mut volumes: Vec<Option<f64>> = chapters
        .iter()
        .zip(&names)
        .map(|(c, n)| c.volume.or_else(|| VOLUME.captures(n).and_then(|m| m.get(1)).and_then(|m| m.as_str().parse().ok())))
        .collect();
    fill(&names, &mut numbers, &mut volumes);
    numbers.into_iter().zip(volumes).map(|(n, v)| Numbering { volume: v.map(format_number), chapter: n.map(Recognized::text) }).collect()
}

fn clean_name(title: &str, name: &str) -> String {
    let lower = name.to_lowercase();
    let t = title.trim().to_lowercase();
    let rest = if t.is_empty() { lower } else { lower.replace(&t, "") };
    OWN_NAME.replace(&EXTRA_OF.replace_all(&rest, "$1.$2"), "$1").into_owned()
}

/// Replaces each range with a space, from the last so the earlier ones stay where they are.
fn remove_ranges(name: &str, ranges: &[Range<usize>]) -> String {
    let mut out = name.to_string();
    let mut sorted = ranges.to_vec();
    sorted.sort_by_key(|r| std::cmp::Reverse(r.start));
    for r in sorted {
        out.replace_range(r, " ");
    }
    out
}

/// The numbers that are the same in every name of a group of at least three names that differ only in their
/// numbers, e.g. the 2 in "Group 2 Chapter 385". Chapters numbered by the source are left out.
fn shared_numbers(names: &[String], known: &[bool]) -> Vec<Vec<Range<usize>>> {
    let matches: Vec<Vec<(Range<usize>, &str)>> =
        names.iter().map(|n| ANY_NUMBER.find_iter(n).map(|m| (m.range(), m.as_str())).collect()).collect();
    let mut shared = vec![Vec::new(); names.len()];
    // Grouped by all but their numbers, so the nth number of each name means the same thing. Kept in first-seen
    // order so results never depend on hashing.
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for i in (0..names.len()).filter(|&i| !known[i]) {
        let key = ANY_NUMBER.replace_all(&names[i], "#").into_owned();
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, g)) => g.push(i),
            None => groups.push((key, vec![i])),
        }
    }
    for (_, group) in groups.into_iter().filter(|(_, g)| g.len() >= 3) {
        let first = &matches[group[0]];
        let (same, other): (Vec<usize>, Vec<usize>) =
            (0..first.len()).partition(|&slot| group.iter().all(|&i| matches[i][slot].1 == first[slot].1));
        // Something has to be left to tell the chapters apart.
        if other.is_empty() {
            continue;
        }
        // Parts of a chapter share its number: the 5 of "Chapter 5 Part 1" and "Chapter 5 Part 2".
        let removable: Vec<usize> =
            same.into_iter().filter(|&slot| !CHAPTER_PREFIX.is_match(&names[group[0]][..first[slot].0.start])).collect();
        for &i in &group {
            shared[i] = removable.iter().map(|&slot| matches[i][slot].0.clone()).collect();
        }
    }
    shared
}

/// Numbers runs of chapters without a number after the chapters around them, only within a volume, since chapter
/// numbers may start over in the next one:
/// - between two chapters, the missing whole numbers when they fit (2, ?, 4 gives 3), else 10, ?, 11 gives 10.5;
/// - after the newest chapter, only bonus chapters (100, Afterword gives 100.5);
/// - before the oldest chapter, only a prologue, which gets 0 (and volume 0 when the chapter after it has a volume).
fn fill(names: &[String], numbers: &mut [Option<Recognized>], volumes: &mut [Option<f64>]) {
    for run in null_runs(numbers) {
        // A -2 from the source says nothing about where a chapter is.
        let newer = run.start.checked_sub(1).and_then(|i| numbers[i]).filter(|n| n.value >= 0.0);
        let older = numbers.get(run.end).copied().flatten().filter(|n| n.value >= 0.0);
        let older_volume = volumes.get(run.end).copied().flatten();
        let bonuses = run.clone().filter(|&i| BONUS.is_match(&names[i])).count();
        let count = run.len();
        match (newer, older) {
            (Some(newer), Some(older)) => {
                let same_volume = volumes[run.start - 1] == older_volume && within_volume(volumes, &run, older_volume);
                // Out-of-order chapters tell nothing about the ones between them.
                if newer.value <= older.value || !same_volume {
                    continue;
                }
                let whole = [newer, older].iter().all(|n| n.letter.is_none() && n.value % 1.0 == 0.0);
                // Bonus chapters aren't missing chapters even when they would fit: 2, Bonus, 4 gives 2.5.
                if bonuses == 0 && whole && newer.value - older.value - 1.0 == count as f64 {
                    for i in run.clone() {
                        numbers[i] = Some(Recognized::plain(older.value + (run.end - i) as f64));
                    }
                } else {
                    // Never past the next whole number, which may still be a chapter to come.
                    fill_between(numbers, &run, older.value, newer.value.min(older.value.floor() + 1.0));
                }
            }
            (None, Some(older)) => {
                // Newer chapters without a number may as well be announcements.
                if bonuses < count || !within_volume(volumes, &run, older_volume) {
                    continue;
                }
                fill_between(numbers, &run, older.value, older.value.floor() + 1.0);
            }
            // When the first chapter is already 0, that's the prologue.
            (Some(newer), None) if newer.value > 0.0 => {
                for i in run.clone().filter(|&i| PROLOGUE.is_match(&names[i])) {
                    numbers[i] = Some(Recognized::plain(0.0));
                    if volumes[i].is_none() && volumes[run.start - 1].is_some() {
                        volumes[i] = Some(0.0);
                    }
                }
            }
            _ => {}
        }
    }
}

fn null_runs(numbers: &[Option<Recognized>]) -> Vec<Range<usize>> {
    let mut runs = Vec::new();
    let mut start = 0;
    while start < numbers.len() {
        if numbers[start].is_some() {
            start += 1;
            continue;
        }
        let end = (start..numbers.len()).find(|&i| numbers[i].is_some()).unwrap_or(numbers.len());
        runs.push(start..end);
        start = end;
    }
    runs
}

/// Whether the chapters of `run` are in no volume or in `volume`.
fn within_volume(volumes: &[Option<f64>], run: &Range<usize>, volume: Option<f64>) -> bool {
    run.clone().all(|i| volumes[i].is_none() || volumes[i] == volume)
}

/// Numbers `run` between `lower` and `upper`, the least recent getting the lowest: .5, .6 and so on after the whole
/// number (10, ?, ?, 11 gives 10.5, 10.6), or evenly spread when those don't fit.
fn fill_between(numbers: &mut [Option<Recognized>], run: &Range<usize>, lower: f64, upper: f64) {
    let tenths: Vec<f64> = (5..=9).map(|t| lower.floor() + f64::from(t) / 10.0).filter(|&t| t > lower && t < upper).collect();
    if tenths.len() >= run.len() {
        for (k, i) in run.clone().rev().enumerate() {
            numbers[i] = Some(Recognized::plain((tenths[k] * 10.0).round() / 10.0));
        }
        return;
    }
    let step = (upper - lower) / (run.len() + 1) as f64;
    for i in run.clone() {
        numbers[i] = Some(Recognized::plain(((lower + step * (run.end - i) as f64) * 1000.0).round() / 1000.0));
    }
}

/// The chapter number in a name with the title taken out. A part after the number becomes its letter:
/// "Chapter 1.5 Part I" gives 1.5a.
fn parse_name(name: &str) -> Option<Recognized> {
    // The volume can't also be the chapter number.
    let without_volume = VOLUME.replace_all(name, " ").into_owned();
    if let Some(m) = PART.captures(&without_volume) {
        let whole = m.get(0).expect("the whole match");
        let letter = parse_part(&m[1]).filter(|p| (1..=26).contains(p)).map(|p| (b'a' + (p - 1) as u8) as char);
        if let Some(letter) = letter {
            let mut rest = without_volume.clone();
            rest.replace_range(whole.range(), "");
            if let Some(n) = parse_number(&rest) {
                // A letter written in the number is what the source numbers the chapter by.
                return Some(if n.letter.is_none() { Recognized { letter: Some(letter), ..n } } else { n });
            }
        }
    }
    // Without another number ("Part 3"), the part is the chapter number.
    parse_number(&without_volume)
}

fn parse_part(part: &str) -> Option<u32> {
    part.parse().ok().or_else(|| ROMAN.iter().position(|r| *r == part).map(|i| i as u32 + 1))
}

/// The number after `ch.` or else the first one, leaving out version tags when there are several.
fn parse_number(name: &str) -> Option<Recognized> {
    // Some sources write decimals and letters with these: 300,a and 122-a.
    let clean = name.trim().replace([',', '-'], ".");
    let clean = UNWANTED_SPACE.replace_all(&clean, "$1").into_owned();
    let all: Vec<_> = NUMBER_RE.captures_iter(&clean).collect();
    if all.len() > 1 {
        let without_tags = UNWANTED.replace_all(&clean, "").into_owned();
        if let Some(c) = BASIC.captures(&without_tags).or_else(|| NUMBER_RE.captures(&without_tags)) {
            return Some(from_captures(&c));
        }
    }
    all.first().map(from_captures)
}

/// 12.5 is 12.5, 12.extra is 12.99, 12.a is 12a.
fn from_captures(c: &regex::Captures<'_>) -> Recognized {
    let whole: f64 = c[1].parse().unwrap_or(0.0);
    let decimal = c.get(2).map(|m| m.as_str());
    let alpha = c.get(3).map_or("", |m| m.as_str());
    let value = whole + decimal.and_then(|d| format!("0{d}").parse::<f64>().ok()).unwrap_or(0.0);
    if decimal.is_none() {
        for (word, plus) in [("extra", 0.99), ("omake", 0.98), ("special", 0.97)] {
            if alpha.contains(word) {
                return Recognized::plain(value + plus);
            }
        }
    }
    // Only up to i, like the decimals they used to stand for; others are rather words, like 5v2.
    let trimmed = alpha.trim_start_matches('.');
    let letter = (trimmed.len() == 1).then(|| trimmed.chars().next()).flatten().filter(|l| ('a'..='i').contains(l));
    Recognized { value, letter }
}

#[cfg(test)]
mod tests {
    //! Mihon's `ChapterRecognitionTest`, case for case.
    use super::*;

    fn n(volume: Option<&str>, chapter: Option<&str>) -> Numbering {
        Numbering { volume: volume.map(Into::into), chapter: chapter.map(Into::into) }
    }

    /// Names listed from the most to the least recent, each with what it should be recognised as.
    fn check(title: &str, expected: &[(&str, Option<&str>, Option<&str>)]) {
        let listed: Vec<Listed<'_>> = expected.iter().map(|(name, ..)| Listed { name, ..Listed::default() }).collect();
        let want: Vec<Numbering> = expected.iter().map(|(_, v, c)| n(*v, *c)).collect();
        assert_eq!(recognize(title, &listed), want, "names: {:?}", expected.iter().map(|e| e.0).collect::<Vec<_>>());
    }

    fn one(title: &str, name: &str, volume: Option<&str>, chapter: Option<&str>) {
        check(title, &[(name, volume, chapter)]);
    }

    #[test]
    fn basic_ch_prefix() {
        one("Mokushiroku Alice", "Mokushiroku Alice Vol.1 Ch.4: Misrepresentation", Some("1"), Some("4"));
        one("Mokushiroku Alice", "Mokushiroku Alice Vol. 1 Ch. 4: Misrepresentation", Some("1"), Some("4"));
        one("Mokushiroku Alice", "Mokushiroku Alice Vol.1 Ch.4.1: Misrepresentation", Some("1"), Some("4.1"));
        one("Mokushiroku Alice", "Mokushiroku Alice Vol.1 Ch.4.4: Misrepresentation", Some("1"), Some("4.4"));
        one("Mokushiroku Alice", "Mokushiroku Alice Vol.1 Ch.4.a: Misrepresentation", Some("1"), Some("4a"));
        one("Mokushiroku Alice", "Mokushiroku Alice Vol.1 Ch.4.b: Misrepresentation", Some("1"), Some("4b"));
        one("Mokushiroku Alice", "Mokushiroku Alice Vol.1 Ch.4.extra: Misrepresentation", Some("1"), Some("4.99"));
        one("Mokushiroku Alice", "Mokushiroku Alice Vol.1 Ch. 4: Misrepresentation", Some("1"), Some("4"));
    }

    #[test]
    fn a_bare_number() {
        one("Bleach", "Bleach 567 Down With Snowwhite", None, Some("567"));
        one("Bleach", "Bleach 567.1 Down With Snowwhite", None, Some("567.1"));
        one("Bleach", "Bleach 567.4 Down With Snowwhite", None, Some("567.4"));
        one("Bleach", "Bleach 567.a Down With Snowwhite", None, Some("567a"));
        one("Bleach", "Bleach 567.b Down With Snowwhite", None, Some("567b"));
        one("Bleach", "Bleach 567.extra Down With Snowwhite", None, Some("567.99"));
        one("Solanin", "Solanin 028 Vol. 2", Some("2"), Some("28"));
        one("Solanin", "Solanin 028.1 Vol. 2", Some("2"), Some("28.1"));
        one("Solanin", "Solanin 028.4 Vol. 2", Some("2"), Some("28.4"));
        one("Solanin", "Solanin 028.a Vol. 2", Some("2"), Some("28a"));
        one("Solanin", "Solanin 028.b Vol. 2", Some("2"), Some("28b"));
        one("Solanin", "Solanin 028.extra Vol. 2", Some("2"), Some("28.99"));
    }

    #[test]
    fn extras_as_coldstore_names_them() {
        one("Monster", "Chapter 016x5 (V02) - Extras", Some("2"), Some("16.5"));
        one("Land of the Lustrous", "Land of the Lustrous - V06 - 044x1", Some("6"), Some("44.1"));
        one("Dr. STONE", "Chapter 232#4 (V27)", Some("27"), Some("232.4"));
        one("Hunter × Hunter", "Chapter 083 (V09) - September 2nd_ Part 5", Some("9"), Some("83"));
        one("Some Series", "Chapter 12 - 2x4", None, Some("12"));
        one("Some Series", "Chapter 12 1920x1080", None, Some("12"));
    }

    #[test]
    fn versions_are_not_numbers() {
        one("Onepunch-Man", "Onepunch-Man Punch Ver002 028", None, Some("28"));
        one("Onepunch-Man", "Onepunch-Man Punch Ver002 028.1", None, Some("28.1"));
        one("Onepunch-Man", "Onepunch-Man Punch Ver002 028.4", None, Some("28.4"));
        one("Onepunch-Man", "Onepunch-Man Punch Ver002 028.a", None, Some("28a"));
        one("Onepunch-Man", "Onepunch-Man Punch Ver002 028.b", None, Some("28b"));
        one("Onepunch-Man", "Onepunch-Man Punch Ver002 028.extra", None, Some("28.99"));
        one("random", "Vol.1 Ch.5v.2: Alones", Some("1"), Some("5"));
        one("Onepunch-Man", "Onepunch-Man Punch Ver002 086 : Creeping Darkness [3]", None, Some("86"));
        one("Ansatsu Kyoushitsu", "Ansatsu Kyoushitsu 011v002: Assembly Time", None, Some("11"));
        one("One-punch Man", "Mag Version 195.5", None, Some("195.5"));
    }

    #[test]
    fn titles_and_odd_names() {
        one("Ayame 14", "Ayame 14 1 - The summer of 14", None, Some("1"));
        one("Ayame 14", "Vol.1 Ch.1: March 25 (First Day Cohabiting)", Some("1"), Some("1"));
        one("random", "Vol.001 Ch.003: Kaguya Doesn't Know Much", Some("1"), Some("3"));
        one("Tokyo ESP", "Tokyo ESP 027: Part 002: Chapter 001", None, Some("27b"));
        one("random", "Foo", None, None);
        one("random", "Fairy Tail 404: 00:00", None, Some("404"));
        one("random", "Asu No Yoichi 19a", None, Some("19a"));
    }

    #[test]
    fn extras() {
        one("Fairy Tail", "Fairy Tail 404.extravol002", None, Some("404.99"));
        one("Fairy Tail", "Fairy Tail 404 extravol002", None, Some("404.99"));
        one("Fairy Tail", "Fairy Tail 404.omakevol002", None, Some("404.98"));
        one("Fairy Tail", "Fairy Tail 404 omakevol002", None, Some("404.98"));
        one("Fairy Tail", "Fairy Tail 404.specialvol002", None, Some("404.97"));
        one("Fairy Tail", "Fairy Tail 404 specialvol002", None, Some("404.97"));
    }

    #[test]
    fn commas_and_hyphens() {
        one("One Piece", "One Piece 300,a", None, Some("300a"));
        one("One Piece", "One Piece Ch,123,extra", None, Some("123.99"));
        one("One Piece", "One Piece the sunny, goes swimming 024,005", None, Some("24.005"));
        one("Solo Leveling", "ch 122-a", None, Some("122a"));
        one("Solo Leveling", "Solo Leveling Ch.123-extra", None, Some("123.99"));
        one("Solo Leveling", "Solo Leveling, 024-005", None, Some("24.005"));
        one("Solo Leveling", "Ch.191-200 Read Online", None, Some("191.2"));
    }

    #[test]
    fn seasons_and_ordinals() {
        one("D.I.C.E", "D.I.C.E[Season 001] Ep. 007", Some("1"), Some("7"));
        one("The Gamer", "S3 - Chapter 20", Some("3"), Some("20"));
        one("One Outs", "One Outs 001", None, Some("1"));
        let t = "The Sister of the Woods with a Thousand Young";
        one(t, "The 1st Night", None, Some("1"));
        one(t, "The 2nd Night", None, Some("2"));
        one(t, "The 3rd Night", None, Some("3"));
        one(t, "The 4th Night", None, Some("4"));
        one("", "Vol-3 Chapter 2", Some("3"), Some("2"));
        one("", "Mob's 100", None, Some("100"));
    }

    #[test]
    fn parts_are_letters() {
        one("", "Chapter 1.5 Part I", None, Some("1.5a"));
        one("", "Chapter 1.5 Part II", None, Some("1.5b"));
        one("", "Chapter 12 Part 3", None, Some("12c"));
        one("", "Vol.2 Chapter 7 - Part IV", Some("2"), Some("7d"));
        one("", "Part 3", None, Some("3"));
    }

    #[test]
    fn numbers_as_floats() {
        assert_eq!(to_f64("12"), Some(12.0));
        assert_eq!(to_f64("10.5"), Some(10.5));
        assert_eq!(to_f64("19a"), Some(19.1));
        assert_eq!(to_f64("19i"), Some(19.9));
        assert_eq!(to_f64("1.5a"), Some(1.5));
        assert_eq!(to_f64("-2"), Some(-2.0));
    }

    #[test]
    fn volumes() {
        one("Mokushiroku Alice", "Mokushiroku Alice Vol.3", Some("3"), None);
        one("Mokushiroku Alice", "Vol.3 12", Some("3"), Some("12"));
        check("", &[("Vol.2 Ch.5", Some("2"), Some("5")), ("Ch.4", None, Some("4")), ("Vol.2 Ch.3", Some("2"), Some("3"))]);
    }

    #[test]
    fn shared_numbers_are_ignored() {
        check(
            "",
            &[
                ("Group 2 Chapter 387", None, Some("387")),
                ("Group 2 Chapter 386", None, Some("386")),
                ("Group 2 Chapter 385", None, Some("385")),
            ],
        );
        check(
            "",
            &[("Chapter 5 Part 3", None, Some("5c")), ("Chapter 5 Part 2", None, Some("5b")), ("Chapter 5 Part 1", None, Some("5a"))],
        );
    }

    #[test]
    fn unnumbered_chapters_fill_gaps() {
        check("", &[("Chapter 4", None, Some("4")), ("The Return", None, Some("3")), ("Chapter 2", None, Some("2"))]);
        check("", &[("Chapter 5", None, Some("5")), ("Rain", None, Some("4")), ("Snow", None, Some("3")), ("Chapter 2", None, Some("2"))]);
        check("", &[("Chapter 11", None, Some("11")), ("Bonus: Beach Episode", None, Some("10.5")), ("Chapter 10", None, Some("10"))]);
        check("", &[("Chapter 13", None, Some("13")), ("Intermission", None, Some("10.5")), ("Chapter 10", None, Some("10"))]);
        check(
            "",
            &[
                ("Chapter 11", None, Some("11")),
                ("Rain", None, Some("10.6")),
                ("Snow", None, Some("10.5")),
                ("Chapter 10", None, Some("10")),
            ],
        );
        check("", &[("Chapter 4", None, Some("4")), ("Side Story", None, Some("2.5")), ("Chapter 2", None, Some("2"))]);
        check("", &[("Chapter 3", None, Some("3")), ("Extra", None, Some("2.6")), ("Chapter 2.5", None, Some("2.5"))]);
        check("", &[("Chapter 3", None, Some("3")), ("Extra", None, Some("2.95")), ("Chapter 2.9", None, Some("2.9"))]);
    }

    #[test]
    fn unnumbered_chapters_at_the_ends() {
        check("", &[("Afterword", None, Some("100.5")), ("Chapter 100", None, Some("100"))]);
        check("", &[("Hiatus Announcement", None, None), ("Chapter 100", None, Some("100"))]);
        check("", &[("Chapter 1", None, Some("1")), ("Prologue", None, Some("0"))]);
        check("", &[("Chapter 1", None, Some("1")), ("Character Profiles", None, None)]);
        check("", &[("Vol.1 Ch.1", Some("1"), Some("1")), ("Prologue", Some("0"), Some("0"))]);
        check("", &[("Vol.1 Ch.1", Some("1"), Some("1")), ("Vol.2 Prologue", Some("2"), Some("0"))]);
    }

    #[test]
    fn unnumbered_chapters_stay_within_a_volume() {
        check("", &[("Vol.1 Ch.3", Some("1"), Some("3")), ("Rain", None, Some("2")), ("Vol.1 Ch.1", Some("1"), Some("1"))]);
        check("", &[("Vol.2 Ch.3", Some("2"), Some("3")), ("Rain", None, None), ("Vol.1 Ch.1", Some("1"), Some("1"))]);
        check("", &[("Vol.2 Ch.3", Some("2"), Some("3")), ("Vol.2 Rain", Some("2"), None), ("Ch.1", None, Some("1"))]);
        check("", &[("Vol.2 Ch.3", Some("2"), Some("3")), ("Vol.1 Rain", Some("1"), None), ("Vol.2 Ch.1", Some("2"), Some("1"))]);
        check("", &[("Extra", None, Some("10.5")), ("Vol.2 Ch.10", Some("2"), Some("10"))]);
        check("", &[("Vol.2 Extra", Some("2"), Some("10.5")), ("Vol.2 Ch.10", Some("2"), Some("10"))]);
        check("", &[("Vol.3 Extra", Some("3"), None), ("Vol.2 Ch.10", Some("2"), Some("10"))]);
    }

    #[test]
    fn works_inside_one_folder() {
        assert_eq!(work_of("NOiSE - Chapter 001 - Prologue"), "noise");
        assert_eq!(work_of("Academy and So On - Ch. 2"), "academy and so on");
        assert_eq!(work_of("Chapter 001 (V01) - Net Sphere"), "");
        assert_eq!(work_of("Side Story"), "");
    }

    #[test]
    fn source_numbers_are_kept() {
        let listed =
            [Listed { name: "Vol.1 Chapter 3", number: Some(7.0), volume: None }, Listed { name: "Chapter 2", number: None, volume: None }];
        assert_eq!(recognize("", &listed), vec![n(Some("1"), Some("7")), n(None, Some("2"))]);
    }
}
