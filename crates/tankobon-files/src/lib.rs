//! The library on disk. The files are the truth: a series is a folder, a chapter is a CBZ (or a folder of
//! images) inside it, and `series.json` / `cover.*` say what the folder name cannot.
//!
//! ```text
//! <library>/<Series>/series.json      optional: title, author, artist, description, genres, status
//! <library>/<Series>/cover.jpg        optional; otherwise the first page of the first chapter
//! <library>/<Series>/Chapter 012.cbz  each chapter; a folder of images works too
//! ```
//!
//! A series downloaded from a source has the same shape; its `series.json` also names the source, the series'
//! address there and which file is which chapter (`chapters`), so the index can be rebuilt from the folder:
//!
//! ```text
//! <library>/<Series>/Group_Ch. 5_1a2b3c.cbz   downloaded chapters: scanlator, name, a hash of the address
//! ```
//!
//! Pages are read one at a time, straight from the archive; a chapter is never held in memory whole.

mod decode;
mod download;
mod pages;
mod scan;
mod zipout;

pub use decode::{DecodeCache, avif_to_jpeg, crop_borders, for_reading, greys, jxl_to_grey_png, jxl_to_jpeg, thumbnail, to_jpeg, to_png};
pub use download::{
    belongs_to_a_source, chapter_file_name, dotted, free_bytes, hash_of_file_name, pick_series_dir, safe_name, short_hash, write_atomic,
    write_cbz, write_series_json,
};
pub use pages::{Page, PageKind, list_pages, read_page};
pub use scan::{ScannedChapter, ScannedSeries, SeriesMeta, scan_library, scan_series};
pub use zipout::{ZipEntry, chapter_entries, write_zip};

#[derive(Debug, thiserror::Error)]
pub enum FilesError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("page {0} does not exist")]
    NoPage(usize),
    #[error("decode: {0}")]
    Decode(String),
    #[error("not a chapter: {0}")]
    NotAChapter(String),
}

/// Natural order: `2.jpg` before `10.jpg`, case ignored, as every reader and file manager sorts pages.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    loop {
        match (a.first(), b.first()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let da = a.iter().take_while(|c| c.is_ascii_digit()).count();
                let db = b.iter().take_while(|c| c.is_ascii_digit()).count();
                let (na, nb) = (trim_zeros(&a[..da]), trim_zeros(&b[..db]));
                let o = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb)).then_with(|| da.cmp(&db));
                if o != Ordering::Equal {
                    return o;
                }
                a = &a[da..];
                b = &b[db..];
            }
            (Some(x), Some(y)) => {
                let o = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                a = &a[1..];
                b = &b[1..];
            }
        }
    }
}

fn trim_zeros(d: &[u8]) -> &[u8] {
    let n = d.iter().take_while(|&&c| c == b'0').count();
    &d[n.min(d.len().saturating_sub(1))..]
}

#[cfg(test)]
mod tests {
    use super::natural_cmp;

    #[test]
    fn natural_order() {
        let mut v = vec!["10.jpg", "2.jpg", "1.jpg", "002b.jpg", "A.jpg", "a10.jpg", "a9.jpg"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["1.jpg", "2.jpg", "002b.jpg", "10.jpg", "A.jpg", "a9.jpg", "a10.jpg"]);
    }
}
