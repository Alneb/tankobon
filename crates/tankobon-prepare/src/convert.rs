//! Pages to JPEG XL with `cjxl`, never larger than they were. Results land beside the page in the work folder
//! (`00012_p.png` → `00012_p.jxl`), so a job that was stopped finds what it finished.

use crate::pages::{Page, kind_of};
use crate::recipe::{HEAD_BYTES, PageSource, Recipe, candidates, classify, pick};
use crate::run::Report;
use crate::{PrepareError, invalid};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::Duration;
use tankobon_files::PageKind;

/// What JPEG pages become when one recipe is used for every page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JpegMode {
    /// Their pixels again, in the mode that suits line art.
    #[default]
    Modular,
    /// Their pixels again, in the mode that suits photographs.
    Vardct,
    /// The JPEG itself, packed tighter; it can be restored bit for bit.
    Lossless,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Conversion {
    /// Decide page by page (docs/PREPARE.md); `jpeg` and `png_distance` are then not used.
    pub auto: bool,
    /// 1 is visually lossless, higher is smaller.
    pub distance: f32,
    /// 1 (fast) to 9 (small).
    pub effort: u8,
    pub jpeg: JpegMode,
    /// `None` keeps PNG and WebP pages lossless.
    pub png_distance: Option<f32>,
    /// With loss, but in the mode that suits line art.
    pub png_modular: bool,
    pub progressive: bool,
    /// 0 to 4: larger files that weak readers open faster.
    pub faster_decoding: u8,
    /// Pages converted side by side, one processor each.
    pub workers: u8,
}

impl Default for Conversion {
    fn default() -> Self {
        Conversion {
            auto: true,
            distance: 1.0,
            effort: 9,
            jpeg: JpegMode::Modular,
            png_distance: None,
            png_modular: false,
            progressive: false,
            faster_decoding: 0,
            workers: 1,
        }
    }
}

impl Conversion {
    pub fn check(&self) -> Result<(), PrepareError> {
        let distance = |d: f32| (0.0..=15.0).contains(&d);
        if !distance(self.distance) || self.png_distance.is_some_and(|d| !distance(d)) {
            return invalid("the distance is between 0 and 15");
        }
        if !(1..=9).contains(&self.effort) || self.faster_decoding > 4 || !(1..=32).contains(&self.workers) {
            return invalid("effort is 1 to 9, faster decoding 0 to 4, pages at once 1 to 32");
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct Converted {
    pub bytes_before: u64,
    pub bytes_after: u64,
    /// What was done → to how many pages.
    pub recipes: BTreeMap<String, u32>,
    pub failed: usize,
}

struct Done {
    before: u64,
    after: u64,
    recipe: String,
}

/// Lossy WebP pages tried in a volume before the rest are left alone.
const SAMPLE: usize = 12;

/// Whether lossy WebP pages are worth trying in this volume. They seldom are (none of 150 in a real one), and each costs
/// three encodes, so a sample from all over the volume goes first, and the rest are tried only if one of it shrank.
struct Webps {
    sample: HashSet<PathBuf>,
    tried: AtomicUsize,
    shrank: AtomicBool,
}

impl Webps {
    /// The pages in the order to convert them, the sample first.
    fn plan<'a>(pages: &[&'a Page], c: &Conversion) -> (Vec<&'a Page>, Self) {
        let lossy: Vec<&Page> = if c.auto { pages.iter().copied().filter(|p| is_lossy_webp(&p.file)).collect() } else { Vec::new() };
        let sample: HashSet<PathBuf> = if lossy.len() > SAMPLE {
            // The middle of each twelfth: the first pages are covers and colour, unlike the rest.
            (0..SAMPLE).map(|i| lossy[(2 * i + 1) * lossy.len() / (2 * SAMPLE)].file.clone()).collect()
        } else {
            HashSet::new()
        };
        let mut order = pages.to_vec();
        order.sort_by_key(|p| !sample.contains(&p.file));
        (order, Self { sample, tried: AtomicUsize::new(0), shrank: AtomicBool::new(false) })
    }

    fn not_worth_it(&self, page: &Path) -> bool {
        !self.sample.is_empty()
            && !self.sample.contains(page)
            && self.tried.load(Relaxed) >= self.sample.len()
            && !self.shrank.load(Relaxed)
    }

    fn note(&self, page: &Path, d: &Done) {
        if self.sample.contains(page) {
            self.shrank.fetch_or(d.after < d.before, Relaxed);
            self.tried.fetch_add(1, Relaxed);
        }
    }
}

fn is_lossy_webp(file: &Path) -> bool {
    let mut head = Vec::new();
    let read = std::fs::File::open(file).and_then(|f| f.take(HEAD_BYTES as u64).read_to_end(&mut head));
    read.is_ok() && classify("page", &head) == PageSource::WebpLossy
}

/// Converts `pages`, `workers` at a time. A page that cannot be converted keeps its original and is counted.
pub fn convert(pages: &[&Page], c: &Conversion, report: &dyn Report, progress: &(dyn Fn(usize) + Sync)) -> Result<Converted, PrepareError> {
    let (next, done, before, after) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicU64::new(0), AtomicU64::new(0));
    let failed = AtomicUsize::new(0);
    let (pages, webps) = Webps::plan(pages, c);
    let recipes: Mutex<BTreeMap<String, u32>> = Mutex::default();
    std::thread::scope(|scope| {
        for _ in 0..usize::from(c.workers).min(pages.len()) {
            scope.spawn(|| {
                while !report.stopped() {
                    let Some(p) = pages.get(next.fetch_add(1, Relaxed)) else { break };
                    let result = if webps.not_worth_it(&p.file) { leave(&p.file) } else { one(&p.file, c, report) };
                    match result {
                        Ok(d) => {
                            webps.note(&p.file, &d);
                            before.fetch_add(d.before, Relaxed);
                            after.fetch_add(d.after, Relaxed);
                            *recipes.lock().unwrap_or_else(std::sync::PoisonError::into_inner).entry(d.recipe).or_insert(0) += 1;
                        }
                        Err(PrepareError::Stopped) => break,
                        Err(e) => {
                            failed.fetch_add(1, Relaxed);
                            report.log(&format!("{}: {e}. It keeps its original.", p.name));
                        }
                    }
                    progress(done.fetch_add(1, Relaxed) + 1);
                }
            });
        }
    });
    if report.stopped() {
        return Err(PrepareError::Stopped);
    }
    Ok(Converted {
        bytes_before: before.into_inner(),
        bytes_after: after.into_inner(),
        recipes: recipes.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner),
        failed: failed.into_inner(),
    })
}

/// The file that goes into the chapter for a page: the converted one, or the page itself.
pub fn result_of(p: &Page) -> PathBuf {
    let jxl = p.file.with_extension("jxl");
    if jxl.is_file() { jxl } else { p.file.clone() }
}

/// A page like those that did not shrink.
fn leave(src: &Path) -> Result<Done, PrepareError> {
    let before = std::fs::metadata(src)?.len();
    let after = std::fs::metadata(src.with_extension("jxl")).map_or(before, |m| m.len());
    Ok(Done { before, after, recipe: "original kept, pages like it did not get smaller".into() })
}

fn one(src: &Path, c: &Conversion, report: &dyn Report) -> Result<Done, PrepareError> {
    let size = std::fs::metadata(src)?.len();
    let kept = |why: &str| Done { before: size, after: size, recipe: why.to_owned() };
    let name = src.file_name().unwrap_or_default().to_string_lossy();
    let kind = kind_of(&name);
    if matches!(kind, Some(PageKind::Jxl | PageKind::Avif) | None) {
        return Ok(kept("already JPEG XL or AVIF"));
    }
    let out = src.with_extension("jxl");
    if let Ok(m) = std::fs::metadata(&out) {
        // Only whole results have this name (see below).
        return Ok(Done { before: size, after: m.len(), recipe: "finished earlier".into() });
    }
    let mut head = Vec::new();
    std::fs::File::open(src)?.take(HEAD_BYTES as u64).read_to_end(&mut head)?;
    // By content: a JPEG named .png is a JPEG.
    let is_jpeg = head.starts_with(&[0xFF, 0xD8]);
    let is_webp = head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP");
    let recipes = if c.auto {
        candidates(classify(&name, &head), if is_jpeg { "jpg" } else { "png" }, c.distance)
    } else if is_jpeg {
        vec![match c.jpeg {
            JpegMode::Modular => Recipe::Encode { distance: c.distance, modular: true },
            JpegMode::Vardct => Recipe::Encode { distance: c.distance, modular: false },
            JpegMode::Lossless => Recipe::Transcode,
        }]
    } else {
        vec![Recipe::Encode { distance: c.png_distance.unwrap_or(0.0), modular: c.png_modular && c.png_distance.is_some() }]
    };
    if recipes.is_empty() {
        return Ok(kept("kept as it is"));
    }
    // cjxl is often built without WebP.
    let as_png = src.with_extension("topng");
    let input = if is_webp {
        let png = tankobon_files::to_png(PageKind::Webp, &std::fs::read(src)?)?.unwrap_or_default();
        std::fs::write(&as_png, png)?;
        as_png.as_path()
    } else {
        src
    };
    // Not a page's name, so a crash cannot leave half a page that looks whole.
    let part = src.with_extension("part");
    let r = best(input, &part, &recipes, is_jpeg, size, c, report);
    let _ = std::fs::remove_file(&as_png);
    match r {
        Ok(Some((recipe, after))) => {
            std::fs::rename(&part, &out)?;
            Ok(Done { before: size, after, recipe: recipe.label() })
        }
        Ok(None) => {
            let _ = std::fs::remove_file(&part);
            Ok(kept("original kept, nothing made it smaller"))
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

/// Effort of the quick tries that choose a recipe: their order matters, not their size.
const TRY_EFFORT: u8 = 3;

/// Encodes with the best of `recipes` into `out`; `None` when nothing is smaller than `size`.
fn best(
    input: &Path,
    out: &Path,
    recipes: &[Recipe],
    is_jpeg: bool,
    size: u64,
    c: &Conversion,
    report: &dyn Report,
) -> Result<Option<(Recipe, u64)>, PrepareError> {
    let encode = |r: Recipe, effort: u8| cjxl(input, out, r, is_jpeg, effort, c, report);
    let mut chosen = match recipes {
        [only] => *only,
        many => {
            let mut sizes = Vec::new();
            for r in many {
                // A recipe cjxl refuses (a CMYK JPEG cannot be repacked) drops out.
                match encode(*r, c.effort.min(TRY_EFFORT)) {
                    Ok(n) => sizes.push((*r, n)),
                    Err(PrepareError::Stopped) => return Err(PrepareError::Stopped),
                    Err(_) => {}
                }
            }
            pick(&sizes).ok_or_else(|| PrepareError::Tool("cjxl could not encode it".into()))?
        }
    };
    let mut after = encode(chosen, c.effort)?;
    if after >= size && is_jpeg && chosen != Recipe::Transcode {
        match encode(Recipe::Transcode, c.effort) {
            Ok(n) => (chosen, after) = (Recipe::Transcode, n),
            Err(PrepareError::Stopped) => return Err(PrepareError::Stopped),
            Err(_) => return Ok(None),
        }
    }
    Ok((after < size).then_some((chosen, after)))
}

/// One run of cjxl; answers the size of what it wrote.
fn cjxl(input: &Path, out: &Path, r: Recipe, is_jpeg: bool, effort: u8, c: &Conversion, report: &dyn Report) -> Result<u64, PrepareError> {
    let mut cmd = Command::new("cjxl");
    cmd.arg(input).arg(out);
    match r {
        Recipe::Transcode => {
            cmd.arg("--lossless_jpeg=1");
        }
        Recipe::Encode { distance, modular } => {
            if is_jpeg {
                cmd.arg("--lossless_jpeg=0");
            }
            cmd.arg(format!("--distance={distance}"));
            if modular {
                cmd.arg("--modular=1");
            }
            if c.progressive {
                cmd.arg("-p");
            }
            if c.faster_decoding > 0 {
                cmd.arg(format!("--faster_decoding={}", c.faster_decoding));
            }
        }
    }
    cmd.arg(format!("--effort={effort}")).args(["--num_threads=0", "--quiet"]);
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| PrepareError::Tool("converting pages needs cjxl, which is not installed".into()))?;
    let mut nap = Duration::from_millis(1);
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if report.stopped() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(PrepareError::Stopped);
        }
        std::thread::sleep(nap);
        nap = (nap * 2).min(Duration::from_millis(50));
    };
    let n = std::fs::metadata(out).map_or(0, |m| m.len());
    if status.success() && n > 0 { Ok(n) } else { Err(PrepareError::Tool("cjxl could not encode it".into())) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `n` pages that say they are lossy WebP, after one PNG.
    fn volume(dir: &Path, n: usize) -> Vec<Page> {
        let mut webp = b"RIFF\0\0\0\0WEBPVP8 ".to_vec();
        webp.resize(64, 0);
        (0..=n)
            .map(|i| {
                let file = dir.join(format!("{i:03}.img"));
                std::fs::write(&file, if i == 0 { b"\x89PNG\r\n\x1a\n".to_vec() } else { webp.clone() }).expect("write");
                Page { name: format!("{i:03}.webp"), id: String::new(), number: 0, file }
            })
            .collect()
    }

    fn done(after: u64) -> Done {
        Done { before: 10, after, recipe: String::new() }
    }

    #[test]
    fn webp_pages_are_left_alone_once_a_sample_did_not_shrink() {
        let dir = tempfile::tempdir().expect("dir");
        let pages = volume(dir.path(), 100);
        let all: Vec<&Page> = pages.iter().collect();
        let auto = Conversion::default();
        let (order, w) = Webps::plan(&all, &auto);
        assert_eq!((order.len(), w.sample.len()), (101, SAMPLE));
        assert!(order[..SAMPLE].iter().all(|p| w.sample.contains(&p.file)));
        assert!(!w.sample.contains(&pages[0].file), "only lossy WebP is sampled");
        let rest = &order[SAMPLE + 5].file;
        for p in &order[..SAMPLE - 1] {
            w.note(&p.file, &done(10));
        }
        assert!(!w.not_worth_it(rest), "not before the whole sample is in");
        w.note(&order[SAMPLE - 1].file, &done(10));
        assert!(w.not_worth_it(rest));

        let (order, w) = Webps::plan(&all, &auto);
        for (i, p) in order[..SAMPLE].iter().enumerate() {
            w.note(&p.file, &done(if i == 4 { 9 } else { 10 }));
        }
        assert!(!w.not_worth_it(rest), "one that shrank keeps all being tried");
        // A chosen method is used on every page, and few pages are all tried.
        assert!(Webps::plan(&all, &Conversion { auto: false, ..auto }).1.sample.is_empty());
        assert!(Webps::plan(&all[..SAMPLE], &auto).1.sample.is_empty());
    }
}
