//! Where chapters begin, from names: the marks the owner set, else `c012` in the page names, else one folder per
//! chapter, else page numbers that start over.

use crate::pages::Page;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;
pub use tankobon_files::natural_cmp;

pub(crate) fn re(p: &str) -> Regex {
    #[allow(clippy::expect_used)]
    Regex::new(p).expect("a pattern written here")
}

/// A chapter's number: `13`, or `12.5` for what sits between 12 and 13. Read from "12.5" or "12x5".
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChapterKey {
    pub num: u32,
    pub sub: u32,
}

impl std::fmt::Display for ChapterKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.sub > 0 { write!(f, "{}.{}", self.num, self.sub) } else { write!(f, "{}", self.num) }
    }
}

impl std::str::FromStr for ChapterKey {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        let part = |s: &str| s.trim().parse::<u32>().map_err(|_| ());
        Ok(match s.trim().split_once(['x', 'X', '.']) {
            Some((a, b)) => ChapterKey { num: part(a)?, sub: part(b)? },
            None => ChapterKey { num: part(s)?, sub: 0 },
        })
    }
}

/// Chapter starts set by hand for one volume; they win over every name.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Breaks {
    /// Pages that begin a chapter, counted from 0 in the volume's order.
    pub starts: Vec<usize>,
    /// The first chapter's number; the others count on from it.
    #[serde(default)]
    pub first: Option<u32>,
    /// A number for each start ("13", "12.5"); an empty one counts on.
    #[serde(default)]
    pub nums: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Group {
    pub key: ChapterKey,
    /// Whether the number was found, rather than counted.
    pub known: bool,
    pub pages: Vec<Page>,
}

/// How a volume's chapters were found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Marked,
    PageNames,
    Folders,
    /// One folder per chapter, but not every folder has a number.
    FoldersInOrder,
    PageNumbers,
    /// One chapter: nothing says where another would begin.
    Whole,
}

pub struct Detected {
    pub method: Method,
    pub groups: Vec<Group>,
}

pub fn detect(pages: &[Page], breaks: Option<&Breaks>, volume_name: &str) -> Detected {
    match breaks {
        Some(b) if !pages.is_empty() => Detected { method: Method::Marked, groups: marked(pages, b) },
        _ => by_names(pages, volume_name),
    }
}

fn marked(pages: &[Page], b: &Breaks) -> Vec<Group> {
    // Each start keeps its own number while starts past the end are dropped and the rest sorted.
    let mut starts: Vec<(usize, Option<ChapterKey>)> = b
        .starts
        .iter()
        .enumerate()
        .map(|(k, &i)| (i, b.nums.get(k).and_then(|s| s.parse().ok())))
        .filter(|(i, _)| *i < pages.len())
        .collect();
    starts.sort_by_key(|p| p.0);
    starts.dedup_by_key(|p| p.0);
    if starts.is_empty() {
        starts.push((0, None));
    }
    let first = b.first.unwrap_or(1);
    let mut groups = Vec::new();
    // Pages before the first start (cover, contents, colour pages) are a chapter of their own just below it.
    if starts[0].0 != 0 {
        let base = starts[0].1.map_or(first, |k| k.num);
        groups.push(Group { key: ChapterKey { num: base.saturating_sub(1), sub: 5 }, known: true, pages: pages[..starts[0].0].to_vec() });
    }
    let mut next = first;
    for (k, &(at, label)) in starts.iter().enumerate() {
        let end = starts.get(k + 1).map_or(pages.len(), |p| p.0);
        let key = label.unwrap_or(ChapterKey { num: next, sub: 0 });
        next = key.num.saturating_add(1);
        groups.push(Group { key, known: true, pages: pages[at..end].to_vec() });
    }
    groups
}

fn by_names(pages: &[Page], volume_name: &str) -> Detected {
    static MARKER: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\bc(\d{1,4})(?:[x.](\d))?\b"));
    let keys: Vec<Option<ChapterKey>> = pages.iter().map(|p| MARKER.captures(&p.name).map(|c| key_of(&c))).collect();
    let hits = keys.iter().flatten().count();
    // Credits and covers may go without; nearly all pages must have one.
    if hits > 0 && hits >= pages.len() * 9 / 10 {
        // One without stays with the page before it (the first ones: with the first chapter), so none is lost.
        let mut at = keys.iter().flatten().next().copied();
        let mut by: BTreeMap<ChapterKey, Vec<Page>> = BTreeMap::new();
        for (p, k) in pages.iter().zip(&keys) {
            at = k.or(at);
            if let Some(key) = at {
                by.entry(key).or_default().push(p.clone());
            }
        }
        let groups = by.into_iter().map(|(key, pages)| Group { key, known: true, pages }).collect();
        return Detected { method: Method::PageNames, groups };
    }

    let mut folders: BTreeMap<String, Vec<Page>> = BTreeMap::new();
    for p in pages {
        let dir = Path::new(&p.id).parent().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
        folders.entry(dir).or_default().push(p.clone());
    }
    if folders.len() > 1 {
        let mut folders: Vec<_> = folders.into_iter().collect();
        folders.sort_by(|(a, _), (b, _)| natural_cmp(a, b));
        let mut method = Method::Folders;
        let mut groups: Vec<Group> = Vec::new();
        for (i, (dir, pages)) in folders.into_iter().enumerate() {
            let leaf = Path::new(&dir).file_name().map_or_else(|| dir.clone(), |x| x.to_string_lossy().into_owned());
            let found = number_in(&leaf);
            if found.is_none() {
                method = Method::FoldersInOrder;
            }
            let key = found.unwrap_or(ChapterKey { num: u32::try_from(i + 1).unwrap_or(u32::MAX), sub: 0 });
            groups.push(Group { key, known: found.is_some(), pages });
        }
        groups.sort_by_key(|g| g.key);
        return Detected { method, groups };
    }

    let mut groups: Vec<Group> = Vec::new();
    let mut last = None;
    for p in pages {
        if last.is_none_or(|l| p.number < l) {
            let num = u32::try_from(groups.len() + 1).unwrap_or(u32::MAX);
            groups.push(Group { key: ChapterKey { num, sub: 0 }, known: false, pages: Vec::new() });
        }
        last = Some(p.number);
        if let Some(g) = groups.last_mut() {
            g.pages.push(p.clone());
        }
    }
    if groups.len() > 1 {
        return Detected { method: Method::PageNumbers, groups };
    }
    // A loose chapter has its number in the file's name ("Hunter X Hunter 396 (TCB)").
    if let (Some(key), Some(g)) = (number_in(volume_name), groups.first_mut()) {
        (g.key, g.known) = (key, true);
    }
    Detected { method: Method::Whole, groups }
}

fn key_of(c: &regex::Captures<'_>) -> ChapterKey {
    let n = |i: usize| c.get(i).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
    ChapterKey { num: n(1), sub: n(2) }
}

/// The chapter number in a folder or file name. A marker ("Ch.80", "#80", "c080") wins over the last number, so
/// "Vol.10 Ch.80 - The Ghost of 511" is 80; the volume's own digits never count.
pub fn number_in(name: &str) -> Option<ChapterKey> {
    static VOLUME: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\b(?:vol(?:ume)?\.?\s*|v)\d{1,4}\b"));
    static CHAPTER: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\b(?:ch(?:apter)?\b\.?\s*|#)\s*0*(\d{1,4})(?:[x.](\d{1,2}))?"));
    static SCENE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\bc0*(\d{2,4})(?:[x.](\d{1,2}))?\b"));
    static LAST: LazyLock<Regex> = LazyLock::new(|| re(r"0*(\d{1,4})(?:[x.](\d{1,2}))?\D*$"));
    let name = VOLUME.replace_all(name, " ");
    [&*CHAPTER, &*SCENE, &*LAST].iter().find_map(|r| r.captures(&name)).map(|c| key_of(&c))
}

/// The volume in a name: "One Piece v105" is 105.
pub fn volume_in(name: &str) -> Option<u32> {
    static VOLUME: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\bv(?:ol(?:ume)?)?\.?\s*(\d{1,3})\b"));
    VOLUME.captures(name)?.get(1)?.as_str().parse().ok()
}

/// The series in a volume's name: "One Piece v105 (Digital) (PZG)" is "One Piece".
pub fn series_in(stem: &str) -> String {
    static EXTRA: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i)\s*[(\[][^)\]]*[)\]]|\s+(?:v|vol(?:ume)?\.?\s*)\d{1,3}\b.*$|\s+c\d{1,4}\b.*$"));
    let s = EXTRA.replace_all(stem, "").trim().trim_end_matches(['-', '_', ' ']).trim().to_owned();
    if s.is_empty() { stem.to_owned() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(names: impl IntoIterator<Item = String>) -> Vec<Page> {
        names.into_iter().map(|n| Page::named(&n)).collect()
    }
    fn keys(d: &Detected) -> Vec<String> {
        d.groups.iter().map(|g| g.key.to_string()).collect()
    }

    #[test]
    fn a_page_without_a_mark_stays_with_its_neighbours() {
        let mut names: Vec<String> = (0..12).map(|i| format!("Rain - c00{} - p{i:03}.png", 1 + i / 6)).collect();
        names.push("Rain - zz credits.png".into());
        let pages: Vec<Page> = names.iter().map(|n| Page::named(n)).collect();
        let d = detect(&pages, None, "Rain v01");
        assert_eq!(d.groups.iter().map(|g| g.pages.len()).collect::<Vec<_>>(), [6, 7]);
    }

    #[test]
    fn a_loose_chapter_takes_its_number_from_the_file_name() {
        let p = pages((0..20).map(|i| format!("{i:03}.jpg")));
        let d = detect(&p, None, "Hunter X Hunter 396 (TCB)");
        assert_eq!((d.method, keys(&d)), (Method::Whole, vec!["396".to_owned()]));
        assert_eq!(keys(&detect(&p, None, "Oneshot")), ["1"]);
    }

    #[test]
    fn marks_win_and_pages_before_them_are_an_extra() {
        let p = pages((0..10).map(|i| format!("p{i:03}.jxl")));
        let d = detect(&p, Some(&Breaks { starts: vec![4, 7], first: Some(13), nums: vec![] }), "vol");
        assert_eq!(keys(&d), ["12.5", "13", "14"]);
        assert_eq!(d.groups.iter().map(|g| g.pages.len()).collect::<Vec<_>>(), [4, 3, 3]);
        let d = detect(&p, Some(&Breaks { starts: vec![5, 0, 99], first: None, nums: vec!["12x5".into(), "12".into()] }), "vol");
        assert_eq!(keys(&d), ["12", "12.5"], "each number stays with its page");
    }

    #[test]
    fn four_digit_chapters_in_page_names() {
        let p = pages((0..4).map(|i| format!("One Piece - c{} (v105) - p00{} [PZG].webp", 1056 + i / 2, i % 2 + 1)));
        let d = detect(&p, None, "One Piece v105");
        assert_eq!((d.method, keys(&d)), (Method::PageNames, vec!["1056".to_owned(), "1057".to_owned()]));
    }

    #[test]
    fn folders_and_page_numbers() {
        let d = detect(&pages(["Ch.10/1.png", "Ch.9/1.png", "Ch.9/2.png"].map(String::from)), None, "Vol.2");
        assert_eq!((d.method, keys(&d)), (Method::Folders, vec!["9".to_owned(), "10".to_owned()]));
        let d = detect(&pages(["Intro/1.png", "Rain/1.png"].map(String::from)), None, "Vol.2");
        assert_eq!((d.method, keys(&d)), (Method::FoldersInOrder, vec!["1".to_owned(), "2".to_owned()]));
        let d = detect(&pages(["a1.png", "a2.png", "b1.png"].map(String::from)), None, "x");
        assert_eq!((d.method, d.groups[0].pages.len()), (Method::PageNumbers, 2));
        assert!(detect(&[], None, "x").groups.is_empty());
    }

    #[test]
    fn a_marker_wins_over_the_last_number() {
        let n = |s: &str| number_in(s).map(|k| k.to_string());
        for (name, want) in [
            ("Vol.10 Ch.80 - The Ghost of 511", "80"),
            ("Chapter 5.1 - Extra", "5.1"),
            ("c080 (v10) - The Ghost of 511", "80"),
            ("080", "80"),
            ("The Ghost of 511", "511"),
        ] {
            assert_eq!(n(name).as_deref(), Some(want), "{name}");
        }
        assert_eq!(n("Vol.10"), None);
    }

    #[test]
    fn series_and_volume() {
        for s in ["One Piece v105 (Colored) (Digital) (PZG)", "One Piece Vol. 105", "One Piece - Volume 105 [x]"] {
            assert_eq!((series_in(s).as_str(), volume_in(s)), ("One Piece", Some(105)), "{s}");
        }
        assert_eq!((series_in("Vinland Saga"), volume_in("Vinland Saga")), ("Vinland Saga".to_owned(), None));
    }
}
