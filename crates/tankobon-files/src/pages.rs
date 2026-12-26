//! A chapter's pages: the images inside a CBZ, or inside a folder, in natural order.

use crate::{FilesError, natural_cmp};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageKind {
    Jpeg,
    Png,
    Webp,
    Gif,
    Avif,
    Jxl,
}

impl PageKind {
    pub fn from_name(name: &str) -> Option<Self> {
        let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
        Some(match ext.as_str() {
            "jpg" | "jpeg" => Self::Jpeg,
            "png" => Self::Png,
            "webp" => Self::Webp,
            "gif" => Self::Gif,
            "avif" => Self::Avif,
            "jxl" => Self::Jxl,
            _ => return None,
        })
    }

    /// What the bytes are, by their magic numbers (downloads name nothing reliably).
    pub fn sniff(b: &[u8]) -> Option<Self> {
        Some(match b {
            [0xff, 0xd8, 0xff, ..] => Self::Jpeg,
            [0x89, b'P', b'N', b'G', ..] => Self::Png,
            [b'G', b'I', b'F', b'8', ..] => Self::Gif,
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Self::Webp,
            [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', b'f' | b's', ..] => Self::Avif,
            [0xff, 0x0a, ..] | [0, 0, 0, 0x0c, b'J', b'X', b'L', b' ', ..] => Self::Jxl,
            _ => return None,
        })
    }

    /// The usual file extension.
    pub fn ext(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Webp => "webp",
            Self::Gif => "gif",
            Self::Avif => "avif",
            Self::Jxl => "jxl",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Webp => "image/webp",
            Self::Gif => "image/gif",
            Self::Avif => "image/avif",
            Self::Jxl => "image/jxl",
        }
    }
}

/// One page's bytes and what they are.
pub struct Page {
    pub kind: PageKind,
    pub bytes: Vec<u8>,
}

/// Biggest single page we read (a 100 MB "page" is not a page).
const MAX_PAGE: u64 = 64 << 20;

fn is_page(name: &str) -> bool {
    // macOS's resource forks and hidden files ride along in many archives.
    let base = name.rsplit('/').next().unwrap_or(name);
    !name.starts_with("__MACOSX/") && !base.starts_with('.') && PageKind::from_name(base).is_some()
}

/// The page names of a chapter, in reading order.
pub fn list_pages(chapter: &Path) -> Result<Vec<String>, FilesError> {
    let mut names: Vec<String> = if chapter.is_dir() {
        std::fs::read_dir(chapter)?
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| is_page(n))
            .collect()
    } else if is_archive(chapter) {
        let zip = zip::ZipArchive::new(BufReader::new(File::open(chapter)?))?;
        zip.file_names().filter(|n| !n.ends_with('/') && is_page(n)).map(str::to_owned).collect()
    } else {
        return Err(FilesError::NotAChapter(chapter.display().to_string()));
    };
    names.sort_by(|a, b| natural_cmp(a, b));
    Ok(names)
}

pub(crate) fn is_archive(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("cbz") || e.eq_ignore_ascii_case("zip"))
}

/// Page `index` (0-based) of a chapter.
pub fn read_page(chapter: &Path, index: usize) -> Result<Page, FilesError> {
    let names = list_pages(chapter)?;
    let name = names.get(index).ok_or(FilesError::NoPage(index))?;
    let kind = PageKind::from_name(name).ok_or(FilesError::NoPage(index))?;
    let mut bytes = Vec::new();
    if chapter.is_dir() {
        File::open(chapter.join(name))?.take(MAX_PAGE).read_to_end(&mut bytes)?;
    } else {
        let mut zip = zip::ZipArchive::new(BufReader::new(File::open(chapter)?))?;
        let entry = zip.by_name(name)?;
        bytes.reserve(usize::try_from(entry.size().min(MAX_PAGE)).unwrap_or(0));
        entry.take(MAX_PAGE).read_to_end(&mut bytes)?;
    }
    Ok(Page { kind, bytes })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    pub(crate) fn write_cbz(path: &Path, names: &[&str]) {
        let mut z = zip::ZipWriter::new(File::create(path).expect("create"));
        for n in names {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).expect("start");
            z.write_all(n.as_bytes()).expect("write");
        }
        z.finish().expect("finish");
    }

    #[test]
    fn pages_from_a_cbz_in_natural_order_without_junk() {
        let d = tempfile::tempdir().expect("tempdir");
        let p = d.path().join("c.cbz");
        write_cbz(&p, &["10.jpg", "2.JXL", "1.avif", "ComicInfo.xml", "__MACOSX/._1.jpg", ".hidden.png"]);
        assert_eq!(list_pages(&p).expect("list"), ["1.avif", "2.JXL", "10.jpg"]);
        let pg = read_page(&p, 1).expect("page");
        assert_eq!((pg.kind, pg.bytes.as_slice()), (PageKind::Jxl, b"2.JXL".as_slice()));
        assert!(matches!(read_page(&p, 3), Err(FilesError::NoPage(3))));
    }

    #[test]
    fn pages_from_a_folder() {
        let d = tempfile::tempdir().expect("tempdir");
        for n in ["b.png", "a.webp", "notes.txt"] {
            std::fs::write(d.path().join(n), n).expect("write");
        }
        assert_eq!(list_pages(d.path()).expect("list"), ["a.webp", "b.png"]);
        assert_eq!(read_page(d.path(), 0).expect("page").kind, PageKind::Webp);
    }
}
