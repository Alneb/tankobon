//! Reads a `.tachibk` backup (Mihon's format, which Suwayomi writes too): a protobuf, usually gzip'd. Field numbers are
//! Mihon's `BackupManga` and friends.
//!
//! Two things to know about it: a chapter's `sourceOrder` counts from the newest, and a series' categories are the
//! categories' *order* numbers, not their ids. Order 0 is the "Default" shelf, which here is having no category.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use tankobon_core::proto::{Fields, ProtoError, Value, text};
use tankobon_core::recognition::{Listed, recognize};
use tankobon_store::{ImportChapter, ImportSeries, LOCAL, RemoteSeriesIn};

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("not a backup that can be read: {0}")]
    Format(#[from] ProtoError),
    #[error("could not unpack the backup: {0}")]
    Gzip(std::io::Error),
    #[error("the backup is larger than {} MB unpacked", MAX >> 20)]
    TooLarge,
    #[error("there are no series in this backup")]
    Empty,
}

const MAX: u64 = 512 << 20;

#[derive(Debug, Default)]
pub struct Backup {
    /// In order, "Default" left out.
    pub categories: Vec<String>,
    pub series: Vec<ImportSeries>,
    /// The sources' names, as far as the backup has them.
    pub sources: HashMap<i64, String>,
}

/// Tachiyomi's status numbers in the words the library uses (as `tankobon-server`'s `online::STATUS`).
const STATUS: [&str; 7] = ["unknown", "ongoing", "completed", "licensed", "publishing finished", "cancelled", "on hiatus"];

pub fn read(bytes: &[u8]) -> Result<Backup, ImportError> {
    let unpacked;
    let raw = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(bytes).take(MAX + 1).read_to_end(&mut out).map_err(ImportError::Gzip)?;
        if out.len() as u64 > MAX {
            return Err(ImportError::TooLarge);
        }
        unpacked = out;
        &unpacked[..]
    } else {
        bytes
    };
    let mut out = Backup::default();
    // The categories come after the series that name them.
    let mut shelves: BTreeMap<u64, String> = BTreeMap::new();
    let mut series = Vec::new();
    for f in Fields::new(raw) {
        match f? {
            (1, Value::Bytes(b)) => series.push(one_series(b)?),
            (2, Value::Bytes(b)) => {
                let (name, order) = one_category(b)?;
                shelves.insert(order, name);
            }
            (101, Value::Bytes(b)) => {
                let (id, name) = one_source(b)?;
                out.sources.insert(id, name);
            }
            _ => {}
        }
    }
    if series.is_empty() {
        return Err(ImportError::Empty);
    }
    shelves.remove(&0);
    out.series = series
        .into_iter()
        .map(|(mut s, orders)| {
            s.categories = orders.iter().filter_map(|o| shelves.get(o).cloned()).collect();
            s
        })
        .collect();
    out.categories = shelves.into_values().filter(|n| !n.is_empty()).collect();
    Ok(out)
}

fn one_category(b: &[u8]) -> Result<(String, u64), ProtoError> {
    let (mut name, mut order) = (String::new(), 0);
    for f in Fields::new(b) {
        match f? {
            (1, Value::Bytes(x)) => name = text(x),
            (2, Value::Varint(v)) => order = v,
            _ => {}
        }
    }
    Ok((name, order))
}

fn one_source(b: &[u8]) -> Result<(i64, String), ProtoError> {
    let (mut id, mut name) = (0, String::new());
    for f in Fields::new(b) {
        match f? {
            (1, Value::Bytes(x)) => name = text(x),
            (2, Value::Varint(v)) => id = v as i64,
            _ => {}
        }
    }
    Ok((id, name))
}

/// Milliseconds as seconds; 0 and before is "not known".
fn seconds(ms: u64) -> Option<i64> {
    Some(ms as i64 / 1000).filter(|&t| t > 0)
}

/// Exactly the text: an address is compared, never shown, so nothing is trimmed off it.
fn address(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// A chapter with its `sourceOrder`.
fn one_chapter(b: &[u8]) -> Result<(u64, ImportChapter), ProtoError> {
    let (mut order, mut c) = (0, ImportChapter::default());
    for f in Fields::new(b) {
        match f? {
            (1, Value::Bytes(x)) => c.url = address(x),
            (2, Value::Bytes(x)) => c.name = text(x),
            (3, Value::Bytes(x)) => c.scanlator = Some(text(x)).filter(|s| !s.is_empty()),
            (4, Value::Varint(v)) => c.read = v != 0,
            (5, Value::Varint(v)) => c.bookmarked = v != 0,
            (6, Value::Varint(v)) => c.last_page = (v as i64).max(0),
            (7, Value::Varint(v)) => c.fetched_at = seconds(v),
            (8, Value::Varint(v)) => c.uploaded_at = seconds(v),
            // Through its shortest text: 10.1 as a 32-bit number is not 10.1 as a 64-bit one.
            (9, Value::Fixed32(v)) => c.number = f32::from_bits(v).to_string().parse().ok().filter(|n: &f64| n.is_finite() && *n >= 0.0),
            (10, Value::Varint(v)) => order = v,
            _ => {}
        }
    }
    Ok((order, c))
}

/// Chapter address, when it was last read, for how long.
fn one_history(b: &[u8]) -> Result<(String, Option<i64>, i64), ProtoError> {
    let mut h = (String::new(), None, 0);
    for f in Fields::new(b) {
        match f? {
            (1, Value::Bytes(x)) => h.0 = address(x),
            (2, Value::Varint(v)) => h.1 = seconds(v),
            (3, Value::Varint(v)) => h.2 = seconds(v).unwrap_or(0),
            _ => {}
        }
    }
    Ok(h)
}

/// A series, with its categories' order numbers.
fn one_series(b: &[u8]) -> Result<(ImportSeries, Vec<u64>), ProtoError> {
    let mut s = ImportSeries::default();
    let mut d = RemoteSeriesIn { status: STATUS[0].into(), ..Default::default() };
    let (mut orders, mut genres, mut chapters, mut history) = (Vec::new(), Vec::new(), Vec::new(), HashMap::new());
    let words = |x: &[u8]| Some(text(x)).filter(|t| !t.is_empty());
    for f in Fields::new(b) {
        match f? {
            (1, Value::Varint(v)) => s.source = v as i64,
            (2, Value::Bytes(x)) => d.url = address(x),
            (3, Value::Bytes(x)) => d.title = text(x),
            (4, Value::Bytes(x)) => d.artist = words(x),
            (5, Value::Bytes(x)) => d.author = words(x),
            (6, Value::Bytes(x)) => d.description = words(x),
            (7, Value::Bytes(x)) => genres.extend(words(x)),
            (8, Value::Varint(v)) => d.status = usize::try_from(v).ok().and_then(|i| STATUS.get(i)).unwrap_or(&STATUS[0]).to_string(),
            (9, Value::Bytes(x)) => d.thumbnail_url = words(x),
            (13, Value::Varint(v)) => s.added_at = seconds(v),
            (16, Value::Bytes(x)) => chapters.push(one_chapter(x)?),
            (17, Value::Varint(v)) => orders.push(v),
            (104, Value::Bytes(x)) => {
                let (url, at, secs) = one_history(x)?;
                history.insert(url, (at, secs));
            }
            _ => {}
        }
    }
    d.genres = genres.join(", ");
    if s.source == LOCAL {
        // Its address in Suwayomi; here the scan finds the cover.
        d.thumbnail_url = None;
    }
    // Newest first, as numbers are recognised; then turned into reading order.
    chapters.sort_by_key(|(order, _)| *order);
    let mut chapters: Vec<ImportChapter> = chapters.into_iter().map(|(_, c)| c).collect();
    let found = {
        let listed: Vec<Listed<'_>> = chapters.iter().map(|c| Listed { name: &c.name, number: c.number, volume: None }).collect();
        recognize(&d.title, &listed)
    };
    for (c, n) in chapters.iter_mut().zip(found) {
        if let Some((at, secs)) = history.get(&c.url) {
            (c.last_read_at, c.read_seconds) = (*at, *secs);
        }
        (c.number, c.volume) = (n.chapter_f64(), n.volume_f64());
        c.label = n.chapter;
        if s.source == LOCAL {
            // Suwayomi says "<folder>/<file>"; here a chapter is known by its file.
            if let Some(file) = c.url.strip_prefix(&d.url).and_then(|r| r.strip_prefix('/')) {
                c.url = file.to_owned();
            }
        }
    }
    chapters.reverse();
    (s.details, s.chapters) = (d, chapters);
    Ok((s, orders))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tankobon_core::proto::write::{bytes, float, num};
    use tankobon_store::Store;

    fn chapter(url: &str, name: &str, order: u64, read: bool, number: f32) -> Vec<u8> {
        let mut c = Vec::new();
        bytes(1, url.as_bytes(), &mut c);
        bytes(2, name.as_bytes(), &mut c);
        if read {
            num(4, 1, &mut c);
        }
        num(6, 3, &mut c);
        num(7, 50_000, &mut c);
        num(8, 40_000, &mut c);
        float(9, number, &mut c);
        num(10, order, &mut c);
        c
    }

    fn backup() -> Vec<u8> {
        let mut m = Vec::new();
        num(1, 0, &mut m);
        bytes(2, b"Alpha", &mut m);
        bytes(3, b"Alpha", &mut m);
        num(8, 2, &mut m);
        num(13, 45_000, &mut m);
        bytes(16, &chapter("Alpha/Alpha - Ch 2.cbz", "Ch 2", 0, false, 2.0), &mut m);
        bytes(16, &chapter("Alpha/Alpha - Ch 1.1.cbz", "Ch 1.1", 1, true, 1.1), &mut m);
        num(17, 0, &mut m);
        num(17, 7, &mut m);
        let mut h = Vec::new();
        bytes(1, b"Alpha/Alpha - Ch 1.1.cbz", &mut h);
        num(2, 60_000, &mut h);
        bytes(104, &h, &mut m);
        let mut b = Vec::new();
        bytes(1, &m, &mut b);
        for (name, order) in [("Default", 0), ("Weekly", 7), ("Unused", 3)] {
            let mut c = Vec::new();
            bytes(1, name.as_bytes(), &mut c);
            num(2, order, &mut c);
            bytes(2, &c, &mut b);
        }
        b
    }

    #[test]
    fn a_backup_as_the_library_has_it() {
        let b = read(&backup()).expect("backup");
        assert_eq!(b.categories, ["Unused", "Weekly"]);
        let s = &b.series[0];
        assert_eq!((s.details.status.as_str(), s.added_at, &s.categories[..]), ("completed", Some(45), &["Weekly".to_owned()][..]));
        // Reading order, files without their folder, the number as written.
        let c: Vec<_> = s.chapters.iter().map(|c| (c.url.as_str(), c.number, c.read, c.last_read_at)).collect();
        assert_eq!(c, [("Alpha - Ch 1.1.cbz", Some(1.1), true, Some(60)), ("Alpha - Ch 2.cbz", Some(2.0), false, None)]);
        assert!(read(b"").is_err() && read(b"\x0a\xff").is_err() && read(b"\x1f\x8bnope").is_err());
    }

    /// The owner's own backup, when `TANKOBON_TEST_BACKUP` names one: whatever it says is read must be read here.
    #[test]
    fn a_real_backup_when_given() {
        let Some(p) = std::env::var_os("TANKOBON_TEST_BACKUP") else { return };
        let b = read(&std::fs::read(p).expect("read")).expect("backup");
        let mut s = Store::memory().expect("store");
        let rep = s.import(&b.categories, &b.series, 2_000_000_000, false).expect("import");
        let read = b.series.iter().flat_map(|s| &s.chapters).filter(|c| c.read).count();
        assert_eq!((rep.new_series, rep.newly_read, rep.new_categories), (b.series.len(), read, b.categories.len()));
        assert_eq!(s.import(&b.categories, &b.series, 2_000_000_000, false).expect("again").new_chapters, 0);
        assert!(b.series.iter().flat_map(|s| &s.chapters).all(|c| !c.url.is_empty() && !c.name.is_empty()));
    }
}
