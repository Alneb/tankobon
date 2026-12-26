//! Writing downloaded chapters into the library: safe file names, the CBZ (streamed page by page from a folder of
//! fetched pages, never built in memory), `series.json` for a series that came from a source, free space.
//!
//! Everything is written beside its final name with a leading dot (which the scanner skips) and renamed into place,
//! so a crash or a full disk never leaves half a chapter that looks whole.

use crate::pages::PageKind;
use crate::scan::SeriesMeta;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

/// The longest file name written: 255 bytes (every common file system) less room for a `.tmp` sibling.
const MAX_NAME: usize = 240;

/// A name that every file system takes (FAT and SMB shares too): no `/\:*?"<>|` or control characters, no leading or
/// trailing dots and spaces, at most `max` bytes (cut at a character boundary). Never empty.
pub fn safe_name(s: &str, max: usize) -> String {
    let mut o: String = s.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    o = o.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_owned();
    if o.len() > max {
        let mut cut = max;
        while !o.is_char_boundary(cut) {
            cut -= 1;
        }
        o.truncate(cut);
        o = o.trim_end_matches(|c: char| c == '.' || c.is_whitespace()).to_owned();
    }
    if o.is_empty() { "_".to_owned() } else { o }
}

/// Six hex characters from a source address (64-bit FNV-1a), to tell apart chapters with the same name.
pub fn short_hash(s: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:06x}", h >> 40)
}

/// The CBZ a downloaded chapter is kept in: `<scanlator>_<name>_<hash>.cbz`, as Mihon names them (so two uploads of
/// "Chapter 5" by different groups do not collide). The hash ties the file back to its chapter on a rebuild.
pub fn chapter_file_name(name: &str, scanlator: Option<&str>, url: &str) -> String {
    let base = match scanlator.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => format!("{s}_{name}"),
        None => name.to_owned(),
    };
    format!("{}_{}.cbz", safe_name(&base, MAX_NAME - 11), short_hash(url))
}

/// The hash part of a name [`chapter_file_name`] wrote, if it is one.
pub fn hash_of_file_name(file: &str) -> Option<&str> {
    let stem = file.strip_suffix(".cbz")?;
    let (_, h) = stem.rsplit_once('_')?;
    (h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).then_some(h)
}

/// Whose a series folder is: the `source` and `url` in its `series.json`, if it has them.
fn owner(dir: &Path) -> Option<(String, String)> {
    let meta: SeriesMeta = serde_json::from_slice(&std::fs::read(dir.join("series.json")).ok()?).ok()?;
    Some((meta.source?, meta.url?))
}

/// Whether a folder holds a series downloaded from a source (its files are the downloader's).
pub fn belongs_to_a_source(dir: &Path) -> bool {
    owner(dir).is_some()
}

/// A folder in the library for a series from source `source`: its title, or (when a folder of that name belongs to
/// something else, such as a series from the library folder) the title with the source's name, then with a hash.
pub fn pick_series_dir(root: &Path, title: &str, source: i64, url: &str, source_name: &str) -> String {
    let me = (source.to_string(), url.to_owned());
    let title = safe_name(title, 200);
    let candidates = [title.clone(), safe_name(&format!("{title} ({source_name})"), 230), format!("{title} [{}]", short_hash(url))];
    for c in &candidates {
        let p = root.join(c);
        if !p.exists() || owner(&p).as_ref() == Some(&me) {
            return c.clone();
        }
    }
    candidates[2].clone()
}

/// Writes `bytes` to `path` through a dotted sibling and a rename.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = dotted(path, ".tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// `dir/.name<suffix>` for `dir/name`.
pub fn dotted(path: &Path, suffix: &str) -> PathBuf {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("x");
    path.with_file_name(format!(".{name}{suffix}"))
}

/// Writes `series.json` for a series from a source (its address, so a rebuild finds it again, and which file is
/// which chapter).
pub fn write_series_json(dir: &Path, meta: &SeriesMeta) -> io::Result<()> {
    let b = serde_json::to_vec_pretty(meta).map_err(io::Error::other)?;
    write_atomic(&dir.join("series.json"), &b)
}

/// Packs the fetched pages (in order) and `ComicInfo.xml` into `dir/file`. Pages are stored, not compressed (they
/// are compressed images already), as `001.jpg`, `002.png`…; each is copied from its file, so a chapter of any size
/// needs a few kilobytes of memory.
pub fn write_cbz(dir: &Path, file: &str, pages: &[PathBuf], comic_info: &str) -> io::Result<()> {
    use zip::write::SimpleFileOptions;
    let dest = dir.join(file);
    let tmp = dotted(&dest, ".tmp");
    let digits = pages.len().to_string().len().max(3);
    {
        let mut z = zip::ZipWriter::new(BufWriter::new(File::create(&tmp)?));
        let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (i, p) in pages.iter().enumerate() {
            let mut f = File::open(p)?;
            let mut head = [0u8; 16];
            let n = io::Read::read(&mut f, &mut head)?;
            let ext = PageKind::sniff(&head[..n]).map_or("jpg", PageKind::ext);
            z.start_file(format!("{:0digits$}.{ext}", i + 1), stored).map_err(io::Error::other)?;
            z.write_all(&head[..n])?;
            io::copy(&mut f, &mut z)?;
        }
        z.start_file("ComicInfo.xml", SimpleFileOptions::default()).map_err(io::Error::other)?;
        z.write_all(comic_info.as_bytes())?;
        z.finish().map_err(io::Error::other)?.into_inner().map_err(io::IntoInnerError::into_error)?.sync_all()?;
    }
    std::fs::rename(&tmp, &dest)
}

/// Bytes free for an unprivileged writer on the file system holding `path`.
pub fn free_bytes(path: &Path) -> Option<u64> {
    let s = rustix::fs::statvfs(path).ok()?;
    Some(s.f_bavail.saturating_mul(s.f_frsize))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_everywhere() {
        assert_eq!(safe_name(" ..Re:Zero / Ch. 5?.. ", 100), "Re_Zero _ Ch. 5_");
        assert_eq!(safe_name("...", 100), "_");
        assert_eq!(safe_name("ééé", 3), "é");
        let f = chapter_file_name("Ch. 5", Some(" Group "), "/c/5");
        assert!(f.starts_with("Group_Ch. 5_") && f.ends_with(".cbz"), "{f}");
        assert_eq!(hash_of_file_name(&f), Some(short_hash("/c/5").as_str()));
        assert_eq!(hash_of_file_name("Chapter 5.cbz"), None);
        assert_ne!(short_hash("/c/5"), short_hash("/c/6"));
        assert!(chapter_file_name(&"x".repeat(400), None, "u").len() <= 255);
    }

    #[test]
    fn a_folder_of_someone_else_is_not_taken() {
        let d = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(d.path().join("Blue Box")).expect("mkdir");
        assert_eq!(pick_series_dir(d.path(), "Blue Box", 7, "/m/1", "MangaDex"), "Blue Box (MangaDex)");
        let mine = d.path().join("Blue Box (MangaDex)");
        std::fs::create_dir(&mine).expect("mkdir");
        let meta = SeriesMeta { source: Some("7".into()), url: Some("/m/1".into()), ..SeriesMeta::default() };
        write_series_json(&mine, &meta).expect("series.json");
        assert_eq!(pick_series_dir(d.path(), "Blue Box", 7, "/m/1", "MangaDex"), "Blue Box (MangaDex)");
        assert!(pick_series_dir(d.path(), "Blue Box", 7, "/m/2", "MangaDex").starts_with("Blue Box ["));
    }

    #[test]
    fn a_cbz_is_written_whole_and_reads_back() {
        let d = tempfile::tempdir().expect("tempdir");
        let png: &[u8] = b"\x89PNG\r\n\x1a\nnot really an image";
        let pages: Vec<PathBuf> = (0..3)
            .map(|i| {
                let p = d.path().join(format!("p{i}"));
                std::fs::write(&p, png).expect("page");
                p
            })
            .collect();
        write_cbz(d.path(), "c.cbz", &pages, "<ComicInfo/>").expect("cbz");
        assert!(!dotted(&d.path().join("c.cbz"), ".tmp").exists());
        let names = crate::list_pages(&d.path().join("c.cbz")).expect("pages");
        assert_eq!(names, ["001.png", "002.png", "003.png"]);
        assert_eq!(crate::read_page(&d.path().join("c.cbz"), 2).expect("page").bytes, png);
        assert!(free_bytes(d.path()).is_some_and(|b| b > 0));
    }
}
