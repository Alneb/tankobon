//! Reading the library folder into series and chapters. Nothing here touches the index; `tankobon-store` turns a
//! scan into rows (`rebuild`).

use crate::FilesError;
use crate::pages::{PageKind, is_archive};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::UNIX_EPOCH;
use tankobon_core::recognition::{self, Listed};

/// What `series.json` says. Every field is optional; the folder name is the title when it has none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeriesMeta {
    pub title: Option<String>,
    pub author: Option<String>,
    pub artist: Option<String>,
    pub description: Option<String>,
    pub genres: Vec<String>,
    /// ongoing, completed, hiatus, cancelled or unknown.
    pub status: Option<String>,
    /// For a series downloaded from a source: the source's id (as a string: a full 64-bit number) and the series'
    /// address there. A folder without them is a series of the library folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Downloaded chapters: file name → the chapter's address at the source.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub chapters: std::collections::BTreeMap<String, String>,
}

impl SeriesMeta {
    /// The source this folder was downloaded from, when it was (not the library folder's own "0").
    pub fn remote(&self) -> Option<(i64, &str)> {
        let id: i64 = self.source.as_deref()?.parse().ok()?;
        (id != 0).then_some((id, self.url.as_deref()?))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScannedChapter {
    /// File or folder name inside the series folder; the chapter's identity in the local source.
    pub file: String,
    /// What a person reads: the file name without its extension.
    pub name: String,
    /// As recognised from the whole folder ([`recognition`]): 12.5, 19a as 19.1, 2.95.
    pub number: Option<f64>,
    pub volume: Option<f64>,
    /// The number as recognised, for people: "2a", "10.5".
    pub label: Option<String>,
    /// Last change, seconds since 1970: when a chapter "arrived".
    pub modified: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScannedSeries {
    /// The folder name inside the library; the series' identity in the local source.
    pub dir: String,
    pub meta: SeriesMeta,
    /// `cover.*` in the folder, if there is one.
    pub cover: Option<String>,
    /// In reading order: by chapter number, then by name.
    pub chapters: Vec<ScannedChapter>,
}

impl ScannedSeries {
    pub fn title(&self) -> &str {
        self.meta.title.as_deref().filter(|t| !t.trim().is_empty()).unwrap_or(&self.dir)
    }
}

fn hidden(name: &str) -> bool {
    name.starts_with('.') || name.starts_with('@') || name == "#recycle"
}

/// Every series folder in the library but those named in `ignore`. Folders with no chapters and no `series.json` are
/// skipped.
pub fn scan_library(root: &Path, ignore: &[String]) -> Result<Vec<ScannedSeries>, FilesError> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(root)?.filter_map(Result::ok) {
        let Ok(name) = e.file_name().into_string() else { continue };
        if hidden(&name) || ignore.contains(&name) || !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let s = scan_series(root, &name)?;
        if !s.chapters.is_empty() || s.meta != SeriesMeta::default() {
            out.push(s);
        }
    }
    out.sort_by(|a, b| crate::natural_cmp(a.title(), b.title()));
    Ok(out)
}

/// One series folder.
pub fn scan_series(root: &Path, dir: &str) -> Result<ScannedSeries, FilesError> {
    let path = root.join(dir);
    let meta = match std::fs::read(path.join("series.json")) {
        Ok(b) => serde_json::from_slice(&b).unwrap_or_default(),
        Err(_) => SeriesMeta::default(),
    };
    let mut cover = None;
    let mut chapters = Vec::new();
    for e in std::fs::read_dir(&path)?.filter_map(Result::ok) {
        let Ok(name) = e.file_name().into_string() else { continue };
        if hidden(&name) {
            continue;
        }
        let p = e.path();
        let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
        let stem = Path::new(&name).file_stem().and_then(|s| s.to_str()).unwrap_or(&name).to_string();
        if !is_dir && stem.eq_ignore_ascii_case("cover") && PageKind::from_name(&name).is_some() {
            cover = Some(name);
            continue;
        }
        if !(is_archive(&p) || is_dir) {
            continue;
        }
        let modified = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
        let name_for_humans = if is_dir { name.clone() } else { stem };
        chapters.push(ScannedChapter { number: None, volume: None, label: None, name: name_for_humans, file: name, modified });
    }
    let title = meta.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| dir.to_string());
    number_chapters(&title, &mut chapters);
    chapters.sort_by(|a, b| match (a.number, b.number) {
        (Some(x), Some(y)) if x != y => x.total_cmp(&y),
        _ => crate::natural_cmp(&a.name, &b.name),
    });
    Ok(ScannedSeries { dir: dir.to_string(), meta, cover, chapters })
}

/// Numbers a folder's chapters from the whole list, one work at a time (a folder can hold a series and its spin-offs),
/// each work in name order, newest first as recognition wants it.
fn number_chapters(title: &str, chapters: &mut [ScannedChapter]) {
    let mut works: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, c) in chapters.iter().enumerate() {
        let w = recognition::work_of(&c.name);
        match works.iter_mut().find(|(k, _)| *k == w) {
            Some((_, v)) => v.push(i),
            None => works.push((w, vec![i])),
        }
    }
    for (_, mut idx) in works {
        idx.sort_by(|&a, &b| crate::natural_cmp(&chapters[b].name, &chapters[a].name));
        let listed: Vec<Listed<'_>> = idx.iter().map(|&i| Listed { name: &chapters[i].name, ..Listed::default() }).collect();
        let found = recognition::recognize(title, &listed);
        for (&i, n) in idx.iter().zip(found) {
            chapters[i].number = n.chapter_f64();
            chapters[i].volume = n.volume_f64();
            chapters[i].label = n.chapter;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::tests::write_cbz;

    #[test]
    fn a_library_of_cbz_and_folders() {
        let d = tempfile::tempdir().expect("tempdir");
        let root = d.path();
        let a = root.join("Alpha");
        std::fs::create_dir_all(a.join("Chapter 2.5")).expect("mkdir");
        std::fs::write(a.join("Chapter 2.5/1.jpg"), b"x").expect("write");
        write_cbz(&a.join("Chapter 10.cbz"), &["1.jpg"]);
        write_cbz(&a.join("Chapter 2.cbz"), &["1.jpg"]);
        std::fs::write(a.join("cover.webp"), b"x").expect("write");
        std::fs::write(a.join("notes.txt"), b"x").expect("write");
        std::fs::write(a.join("series.json"), br#"{"title":"The Alpha","genres":["Drama"]}"#).expect("write");
        std::fs::create_dir_all(root.join("Empty")).expect("mkdir");
        std::fs::create_dir_all(root.join(".trash/Thing")).expect("mkdir");

        let lib = scan_library(root, &[]).expect("scan");
        let without = scan_library(root, &["a".to_owned(), lib[0].dir.clone()]).expect("scan");
        assert_eq!(without.len(), lib.len() - 1);
        assert!(without.iter().all(|s| s.dir != lib[0].dir));
        assert_eq!(lib.len(), 1);
        let s = &lib[0];
        assert_eq!((s.dir.as_str(), s.title(), s.cover.as_deref()), ("Alpha", "The Alpha", Some("cover.webp")));
        assert_eq!(s.meta.genres, ["Drama"]);
        let files: Vec<_> = s.chapters.iter().map(|c| c.file.as_str()).collect();
        assert_eq!(files, ["Chapter 2.cbz", "Chapter 2.5", "Chapter 10.cbz"]);
        assert_eq!(s.chapters[0].name, "Chapter 2");
        assert_eq!(s.chapters[1].number, Some(2.5));
    }
}
