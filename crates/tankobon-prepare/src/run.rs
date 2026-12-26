//! A job: the reviewed plan, carried out. Volume by volume, pages are put in the work folder, converted, and packed
//! into the series' folder in the library. Stopping loses nothing: a chapter already packed is kept, and a page
//! already converted is found again.

use crate::convert::{Conversion, convert, result_of};
use crate::detect::{ChapterKey, Group};
use crate::scan::{ScanOptions, Unit, already, file_name};
use crate::{PrepareError, invalid};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tankobon_core::{ChapterNumber, ComicInfo};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct JobOptions {
    #[serde(flatten)]
    pub scan: ScanOptions,
    pub conversion: Conversion,
    /// Chapter number → title, as reviewed.
    pub titles: BTreeMap<String, String>,
    /// Volume → the chapters left out.
    pub exclude: BTreeMap<String, Vec<String>>,
}

/// How a job tells what it is doing, and learns that it should stop.
pub trait Report: Sync {
    fn log(&self, line: &str);
    fn progress(&self, percent: u8, phase: &str);
    fn stopped(&self) -> bool;
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Outcome {
    pub series: String,
    pub chapters: usize,
    /// Of those, already there and kept.
    pub kept: usize,
    pub bytes_before: u64,
    pub bytes_after: u64,
    pub recipes: BTreeMap<String, u32>,
    /// Pages that could not be converted and are in their chapter as they were.
    pub failed: usize,
}

type Slot = (ChapterKey, Option<u32>);

impl JobOptions {
    fn left_out(&self, volume: &str, key: ChapterKey) -> bool {
        self.exclude.get(volume).is_some_and(|l| l.iter().any(|k| k.parse() == Ok(key)))
    }

    fn title(&self, key: ChapterKey) -> Option<&str> {
        self.titles.iter().find(|(k, _)| k.parse() == Ok(key)).map(|(_, t)| t.as_str())
    }

    fn groups(&self, u: &Unit, pages: &[crate::pages::Page]) -> Vec<Group> {
        self.scan.chapters(u, pages).groups.into_iter().filter(|g| !self.left_out(&u.name, g.key)).collect()
    }

    /// The folder a job writes to, or why it cannot run.
    pub fn check(&self, src: &Path, library: &Path) -> Result<PathBuf, PrepareError> {
        self.conversion.check()?;
        let units = self.scan.units(src)?;
        let series = self.scan.series(&units);
        if series.trim().is_empty() {
            return invalid("the series needs a name");
        }
        let out = library.join(tankobon_files::safe_name(&series, 200));
        // Chapters written into the source would be volumes the next time.
        let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_owned());
        if src.is_dir() && real(library).join(out.file_name().unwrap_or_default()).starts_with(real(src)) {
            return invalid(format!("the chapters would land in the source itself ({}): give the series another name", series));
        }
        if tankobon_files::belongs_to_a_source(&out) {
            return invalid(format!("“{series}” in the library is downloaded from a source: give this one another name"));
        }
        let mut seen: BTreeMap<Slot, &str> = BTreeMap::new();
        for u in &units {
            for g in self.groups(u, &u.volume.pages()?) {
                if let Some(other) = seen.insert((g.key, u.number), &u.name) {
                    return invalid(format!(
                        "two chapters would be chapter {}: one in “{other}”, one in “{}”. Renumber one or leave it out.",
                        g.key, u.name
                    ));
                }
            }
        }
        if seen.is_empty() {
            return invalid("every chapter is left out");
        }
        Ok(out)
    }
}

/// Runs a job. `work` is its own folder. With `again`, chapters already there are made again and replaced.
pub fn run(src: &Path, library: &Path, work: &Path, o: &JobOptions, again: bool, report: &dyn Report) -> Result<Outcome, PrepareError> {
    let out = o.check(src, library)?;
    let units = o.scan.units(src)?;
    let series = o.scan.series(&units);
    std::fs::create_dir_all(&out)?;
    let mut total = Outcome { series: series.clone(), ..Outcome::default() };
    report.log(&format!("{series}: {} volume(s)", units.len()));
    if let Some(u) = units.first() {
        match cover(u, &out) {
            Ok(true) => report.log("cover.jpg is the first page"),
            Ok(false) => {}
            Err(e) => report.log(&format!("no cover: {e}")),
        }
    }
    let there = already(&out);
    for (i, u) in units.iter().enumerate() {
        let at = |part: usize, of: usize| u8::try_from((i * 100 + part * 100 / of.max(1)) / units.len()).unwrap_or(100).min(99);
        let place = format!("volume {} of {}", i + 1, units.len());
        let is_there = |g: &Group| there.contains_key(&(g.key, u.number));
        let groups = o.groups(u, &u.volume.pages()?);
        total.chapters += groups.len();
        let missing = groups.iter().filter(|g| again || !is_there(g)).count();
        total.kept += groups.len() - missing;
        if missing < groups.len() {
            report.log(&format!("{}: {} chapter(s) already there, kept", u.name, groups.len() - missing));
        }
        if missing == 0 {
            continue;
        }
        if report.stopped() {
            return Err(PrepareError::Stopped);
        }
        report.progress(at(0, 1), &format!("{place}: unpacking"));
        let dir = work.join(format!("v{i:03}"));
        let todo: Vec<Group> = o.groups(u, &u.volume.unpack(&dir)?).into_iter().filter(|g| again || !is_there(g)).collect();
        let pages: Vec<_> = todo.iter().flat_map(|g| &g.pages).collect();
        report.log(&format!("{}: {} chapter(s), {} pages", u.name, todo.len(), pages.len()));
        let began = std::time::Instant::now();
        let step = |n: usize| {
            let left = began.elapsed().as_secs_f64() / n as f64 * (pages.len() - n) as f64;
            report.progress(at(n, pages.len()), &format!("{place}: page {n} of {}, about {} left in it", pages.len(), duration(left)));
        };
        let c = convert(&pages, &o.conversion, report, &step)?;
        report.log(&format!("{}: {}", u.name, c.recipes.iter().map(|(r, n)| format!("{n} {r}")).collect::<Vec<_>>().join(", ")));
        total.bytes_before += c.bytes_before;
        total.bytes_after += c.bytes_after;
        total.failed += c.failed;
        for (r, n) in c.recipes {
            *total.recipes.entry(r).or_insert(0) += n;
        }
        for g in &todo {
            if report.stopped() {
                return Err(PrepareError::Stopped);
            }
            let title = o.title(g.key);
            let file = file_name(g.key, u.number, title);
            let info = ComicInfo {
                series: series.clone(),
                title: title.map(str::to_owned),
                number: format!("{}", g.key).parse::<f64>().ok().and_then(ChapterNumber::from_f64),
                volume: u.number,
                page_count: u32::try_from(g.pages.len()).ok(),
                ..ComicInfo::default()
            };
            let files: Vec<PathBuf> = g.pages.iter().map(result_of).collect();
            tankobon_files::write_cbz(&out, &file, &files, &info.to_xml())?;
            // Made again under another title: the file it replaces goes, now that the new one is whole.
            if let Some(old) = there.get(&(g.key, u.number)).filter(|old| **old != file) {
                std::fs::remove_file(out.join(old))?;
            }
            report.log(&format!("{file} ({} pages)", g.pages.len()));
        }
        std::fs::remove_dir_all(&dir)?;
    }
    Ok(total)
}

/// Writes the first page as `cover.jpg` unless there is a cover.
fn cover(u: &Unit, out: &Path) -> Result<bool, PrepareError> {
    let file = out.join("cover.jpg");
    if file.exists() {
        return Ok(false);
    }
    let pages = u.volume.pages()?;
    let Some(p) = pages.first() else { return invalid("the first volume has no pages") };
    let Some(kind) = crate::pages::kind_of(&p.name) else { return Ok(false) };
    match tankobon_files::to_jpeg(kind, &u.volume.read(&p.id)?)? {
        Some(b) => {
            tankobon_files::write_atomic(&file, &b)?;
            Ok(true)
        }
        None => invalid("the first page is an AVIF"),
    }
}

fn duration(secs: f64) -> String {
    let s = secs as u64;
    match s {
        0..60 => format!("{s} s"),
        60..3600 => format!("{} min", s / 60),
        _ => format!("{} h {} min", s / 3600, s % 3600 / 60),
    }
}
