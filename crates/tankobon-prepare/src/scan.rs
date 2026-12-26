//! The plan of a job, for review: every volume and the chapters found in it. Names only, nothing is unpacked.

use crate::detect::{Breaks, ChapterKey, Detected, Group, Method, detect, series_in, volume_in};
use crate::pages::{Page, Volume, volumes};
use crate::recipe::{HEAD_BYTES, PageSource, VolumePlan, classify, plan_volume};
use crate::{PrepareError, invalid};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

/// What decides which chapters are found: the same for the review and the job.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ScanOptions {
    pub series: Option<String>,
    /// Text taken out of volume names before they are read, and what goes in its place. Files keep their names.
    pub find: String,
    pub replace: String,
    /// Chapter starts set by hand, by volume name.
    pub breaks: BTreeMap<String, Breaks>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Scan {
    pub series: String,
    pub volumes: Vec<ScanVolume>,
    /// Page formats (`webp` → pages).
    pub formats: BTreeMap<String, usize>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ScanVolume {
    /// Its name as read; what `breaks` and `exclude` know it by.
    pub name: String,
    /// Its path under the source (empty for the source itself).
    pub path: String,
    pub number: Option<u32>,
    pub method: Method,
    pub chapters: Vec<ScanChapter>,
    /// Page ids, in order.
    pub pages: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ScanChapter {
    pub key: String,
    pub known: bool,
    /// Its first page, counted from 0 in the volume.
    pub start: usize,
    pub pages: usize,
}

/// A volume ready to work on.
pub(crate) struct Unit {
    pub volume: Volume,
    pub name: String,
    pub number: Option<u32>,
}

impl ScanOptions {
    fn name(&self, raw: &str) -> String {
        if self.find.is_empty() {
            return raw.to_owned();
        }
        raw.replace(&self.find, &self.replace).split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub(crate) fn units(&self, src: &Path) -> Result<Vec<Unit>, PrepareError> {
        Ok(volumes(src)?
            .into_iter()
            .map(|volume| {
                let name = self.name(&volume.name());
                Unit { number: volume_in(&name), name, volume }
            })
            .collect())
    }

    pub(crate) fn chapters(&self, u: &Unit, pages: &[Page]) -> Detected {
        detect(pages, self.breaks.get(&u.name), &u.name)
    }

    pub(crate) fn series(&self, units: &[Unit]) -> String {
        let given = self.series.as_deref().map(str::trim).filter(|s| !s.is_empty());
        given.map_or_else(|| units.first().map(|u| series_in(&u.name)).unwrap_or_default(), str::to_owned)
    }
}

pub fn scan(src: &Path, o: &ScanOptions) -> Result<Scan, PrepareError> {
    let units = o.units(src)?;
    let mut formats = BTreeMap::new();
    let mut out = Vec::with_capacity(units.len());
    for u in &units {
        let pages = u.volume.pages()?;
        for p in &pages {
            let ext = p.name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
            *formats.entry(ext).or_insert(0) += 1;
        }
        let found = o.chapters(u, &pages);
        let place: HashMap<&str, usize> = pages.iter().enumerate().map(|(i, p)| (p.id.as_str(), i)).collect();
        let start = |g: &Group| g.pages.first().and_then(|p| place.get(p.id.as_str())).copied().unwrap_or(0);
        let chapters = found
            .groups
            .iter()
            .map(|g| ScanChapter { key: g.key.to_string(), known: g.known, start: start(g), pages: g.pages.len() })
            .collect();
        out.push(ScanVolume {
            name: u.name.clone(),
            path: u.volume.path.strip_prefix(src).unwrap_or(Path::new("")).to_string_lossy().into_owned(),
            number: u.number,
            method: found.method,
            chapters,
            pages: pages.into_iter().map(|p| p.id).collect(),
        });
    }
    let mut names = HashSet::new();
    if let Some(v) = out.iter().find(|v| !names.insert(v.name.as_str())) {
        return invalid(format!("two volumes are called “{}”: rename one, or prepare them one at a time", v.name));
    }
    Ok(Scan { series: o.series(&units), volumes: out, formats })
}

/// What page-by-page conversion will do, from the first bytes of every page.
pub fn plan(src: &Path, o: &ScanOptions) -> Result<Vec<VolumePlan>, PrepareError> {
    o.units(src)?
        .iter()
        .map(|u| {
            let sources = match u.volume.heads(HEAD_BYTES)? {
                Some(heads) => heads.iter().map(|(name, head)| classify(name, head)).collect(),
                None => vec![PageSource::Unknown; u.volume.pages()?.len()],
            };
            Ok(plan_volume(u.name.clone(), &sources))
        })
        .collect()
}

/// `Chapter 012.5 (V03) - Title.cbz`.
pub fn file_name(key: ChapterKey, volume: Option<u32>, title: Option<&str>) -> String {
    let mut n = format!("Chapter {:03}", key.num);
    if key.sub > 0 {
        n.push_str(&format!(".{}", key.sub));
    }
    if let Some(v) = volume {
        n.push_str(&format!(" (V{v:02})"));
    }
    if let Some(t) = title.map(str::trim).filter(|t| !t.is_empty()) {
        n.push_str(&format!(" - {t}"));
    }
    format!("{}.cbz", tankobon_files::safe_name(&n, 236))
}

/// Which chapter a file named as [`file_name`] does is, whatever its title (coldstore wrote `012x5`).
pub fn chapter_of(file: &str) -> Option<(ChapterKey, Option<u32>)> {
    static NAME: LazyLock<regex::Regex> =
        LazyLock::new(|| crate::detect::re(r"^Chapter (\d+(?:[x.]\d+)?)(?: \(V(\d+)\))?(?: - .*)?\.cbz$"));
    let c = NAME.captures(file)?;
    Some((c[1].parse().ok()?, c.get(2).and_then(|v| v.as_str().parse().ok())))
}

/// The chapters already in the series' folder, and the file each is in.
pub fn already(dir: &Path) -> BTreeMap<(ChapterKey, Option<u32>), String> {
    let files = std::fs::read_dir(dir).into_iter().flatten().filter_map(Result::ok);
    files.map(|e| e.file_name().to_string_lossy().into_owned()).filter_map(|f| Some((chapter_of(&f)?, f))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_go_both_ways() {
        let k = |s: &str| s.parse::<ChapterKey>().expect(s);
        let name = file_name(k("12x5"), Some(3), Some("What: is? "));
        assert_eq!(name, "Chapter 012.5 (V03) - What_ is_.cbz");
        assert_eq!(chapter_of(&name), Some((k("12.5"), Some(3))));
        assert_eq!(chapter_of("Chapter 012x5 (V03) - Extras.cbz"), Some((k("12.5"), Some(3))));
        assert_eq!(file_name(k("1056"), None, None), "Chapter 1056.cbz");
        assert_eq!(chapter_of("Chapter 1056.cbz"), Some((k("1056"), None)));
        assert_eq!(chapter_of("Ch. 95 - x.cbz"), None);
    }

    /// The library reads chapters from these names.
    #[test]
    fn the_library_recognises_them() {
        use tankobon_core::recognition::{Listed, recognize};
        let n = |name: &str| {
            let r = recognize("Blame", &[Listed { name, number: None, volume: None }]).remove(0);
            (r.volume, r.chapter)
        };
        let s = |v: &str| Some(v.to_owned());
        assert_eq!(n("Chapter 065 (V10) - The 3rd City"), (s("10"), s("65")));
        assert_eq!(n("Chapter 012.5 (V03) - Extras"), (s("3"), s("12.5")));
    }
}
