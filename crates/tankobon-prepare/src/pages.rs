//! The source: volumes and image folders, and the pages in them. Read only; links are not followed, so an archive or
//! a folder cannot point at files outside itself.

use crate::detect::{natural_cmp, re};
use crate::{PrepareError, invalid};
use regex::Regex;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use tankobon_files::PageKind;

/// Larger than any page; stops a hostile archive from filling the memory.
const MAX_PAGE: u64 = 200 << 20;

#[derive(Clone, Debug)]
pub struct Page {
    /// Where its image is, once it is on disk.
    pub file: PathBuf,
    /// Its file name, kept inside the chapter.
    pub name: String,
    /// Its path inside the volume: what it is asked for by, and what pages sort by.
    pub id: String,
    /// The number at the end of its name.
    pub number: u32,
}

impl Page {
    pub fn named(id: &str) -> Page {
        let name = Path::new(id).file_name().unwrap_or_default().to_string_lossy().into_owned();
        Page { file: PathBuf::new(), number: page_number(&name), name, id: id.to_owned() }
    }
}

/// "… p012 ….webp" and "012.png" are 12; a spread ("p002-003") is its first page.
fn page_number(name: &str) -> u32 {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)p?(\d{1,4})[a-z]?(?:-\d+)?\s*(?:\[[^\]]*\]\s*)*\.[a-z]+$"));
    NUMBER.captures(name).and_then(|c| c.get(1)).and_then(|m| m.as_str().parse().ok()).unwrap_or(0)
}

pub fn kind_of(name: &str) -> Option<PageKind> {
    PageKind::from_name(name).filter(|k| *k != PageKind::Gif)
}

/// A page's name and its first bytes.
pub type Head = (String, Vec<u8>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VolumeKind {
    Zip,
    Rar,
    Folder,
}

#[derive(Clone, Debug)]
pub struct Volume {
    pub path: PathBuf,
    pub kind: VolumeKind,
}

fn archive_kind(name: &str) -> Option<VolumeKind> {
    match Path::new(name).extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "cbz" | "zip" => Some(VolumeKind::Zip),
        "cbr" | "rar" => Some(VolumeKind::Rar),
        _ => None,
    }
}

/// Whether a file or folder of this name could be a volume, for the folder list.
pub fn is_archive(name: &str) -> bool {
    archive_kind(name).is_some()
}

impl Volume {
    pub fn open(path: &Path) -> Result<Volume, PrepareError> {
        if path.is_dir() {
            return Ok(Volume { path: path.to_owned(), kind: VolumeKind::Folder });
        }
        match path.file_name().and_then(|n| n.to_str()).and_then(archive_kind) {
            Some(kind) if path.is_file() => Ok(Volume { path: path.to_owned(), kind }),
            _ => invalid(format!("not a CBZ, ZIP, CBR, RAR or folder: {}", path.display())),
        }
    }

    /// Its name without the extension (a folder's dots are part of its name).
    pub fn name(&self) -> String {
        let n = if self.kind == VolumeKind::Folder { self.path.file_name() } else { self.path.file_stem() };
        n.unwrap_or_default().to_string_lossy().into_owned()
    }

    /// Its pages in reading order, from names alone.
    pub fn pages(&self) -> Result<Vec<Page>, PrepareError> {
        let mut pages: Vec<Page> = match self.kind {
            VolumeKind::Folder => folder_pages(&self.path),
            VolumeKind::Zip => {
                let z = zip::ZipArchive::new(std::fs::File::open(&self.path)?)?;
                z.file_names().filter(|n| is_page(n)).map(Page::named).collect()
            }
            VolumeKind::Rar => {
                let out = bsdtar().arg("-tf").arg(&self.path).output().map_err(no_bsdtar)?;
                if !out.status.success() {
                    return invalid(format!("{} cannot be read as a RAR archive", self.name()));
                }
                String::from_utf8_lossy(&out.stdout).lines().filter(|n| is_page(n)).map(Page::named).collect()
            }
        };
        pages.sort_by(|a, b| natural_cmp(&a.id, &b.id));
        Ok(pages)
    }

    /// One page's bytes. `id` must be one of [`Volume::pages`].
    pub fn read(&self, id: &str) -> Result<Vec<u8>, PrepareError> {
        let gone = || PrepareError::Invalid("no such page".into());
        match self.kind {
            VolumeKind::Folder => {
                let page = std::fs::canonicalize(self.path.join(id)).map_err(|_| gone())?;
                if !page.starts_with(std::fs::canonicalize(&self.path)?) {
                    return Err(gone());
                }
                limited(std::fs::File::open(page)?)
            }
            VolumeKind::Zip => {
                let mut z = zip::ZipArchive::new(std::fs::File::open(&self.path)?)?;
                let e = z.by_name(id).map_err(|_| gone())?;
                limited(e)
            }
            VolumeKind::Rar => {
                // bsdtar takes names as patterns.
                let literal: String = id.chars().flat_map(|c| if "\\*?[]".contains(c) { vec!['\\', c] } else { vec![c] }).collect();
                let mut child =
                    bsdtar().arg("-xOf").arg(&self.path).args(["--", &literal]).stdout(Stdio::piped()).spawn().map_err(no_bsdtar)?;
                let got = child.stdout.take().map_or(Ok(Vec::new()), limited);
                let _ = child.kill();
                let _ = child.wait();
                got.and_then(|b| if b.is_empty() { Err(gone()) } else { Ok(b) })
            }
        }
    }

    /// The first bytes of every page, to tell what it is. A RAR would have to be unpacked for that: `None`.
    pub fn heads(&self, bytes: usize) -> Result<Option<Vec<Head>>, PrepareError> {
        let head = |r: &mut dyn Read| {
            let mut b = Vec::new();
            let _ = r.take(bytes as u64).read_to_end(&mut b);
            b
        };
        let pages = self.pages()?;
        Ok(match self.kind {
            VolumeKind::Rar => None,
            VolumeKind::Folder => {
                let of = |p: &Page| std::fs::File::open(&p.file).map(|mut f| head(&mut f)).unwrap_or_default();
                Some(pages.iter().map(|p| (p.name.clone(), of(p))).collect())
            }
            VolumeKind::Zip => {
                let mut z = zip::ZipArchive::new(std::fs::File::open(&self.path)?)?;
                let mut out = Vec::with_capacity(pages.len());
                for p in &pages {
                    out.push((p.name.clone(), z.by_name(&p.id).map(|mut e| head(&mut e)).unwrap_or_default()));
                }
                Some(out)
            }
        })
    }

    /// Puts the pages in `dir` as `00012_<name>`, written over what is there, so conversion can leave its results
    /// beside them. A folder's pages become links: nothing is copied, and nothing is written to the source.
    pub fn unpack(&self, dir: &Path) -> Result<Vec<Page>, PrepareError> {
        std::fs::create_dir_all(dir)?;
        let mut pages = self.pages()?;
        let place = |i: usize, p: &Page| dir.join(format!("{i:05}_{}", tankobon_files::safe_name(&p.name, 200)));
        match self.kind {
            VolumeKind::Folder => link_all(&mut pages, place)?,
            VolumeKind::Zip => {
                let mut z = zip::ZipArchive::new(std::fs::File::open(&self.path)?)?;
                for (i, p) in pages.iter_mut().enumerate() {
                    p.file = place(i, p);
                    std::fs::write(&p.file, limited(z.by_name(&p.id)?)?)?;
                }
            }
            VolumeKind::Rar => {
                let raw = dir.join("rar");
                std::fs::create_dir_all(&raw)?;
                let st = bsdtar().arg("-xf").arg(&self.path).arg("-C").arg(&raw).status().map_err(no_bsdtar)?;
                if !st.success() {
                    return Err(PrepareError::Tool(format!("bsdtar could not unpack {}", self.name())));
                }
                pages = folder_pages(&raw);
                pages.sort_by(|a, b| natural_cmp(&a.id, &b.id));
                link_all(&mut pages, place)?;
            }
        }
        Ok(pages)
    }
}

fn link_all(pages: &mut [Page], place: impl Fn(usize, &Page) -> PathBuf) -> Result<(), PrepareError> {
    for (i, p) in pages.iter_mut().enumerate() {
        let link = place(i, p);
        if std::fs::symlink_metadata(&link).is_ok() {
            std::fs::remove_file(&link)?;
        }
        std::os::unix::fs::symlink(std::fs::canonicalize(&p.file)?, &link)?;
        p.file = link;
    }
    Ok(())
}

fn bsdtar() -> Command {
    let mut c = Command::new("bsdtar");
    c.stdin(Stdio::null()).stderr(Stdio::null());
    c
}

fn no_bsdtar(_: std::io::Error) -> PrepareError {
    PrepareError::Tool("reading RAR archives needs bsdtar, which is not installed".into())
}

fn limited(r: impl Read) -> Result<Vec<u8>, PrepareError> {
    let mut out = Vec::new();
    r.take(MAX_PAGE + 1).read_to_end(&mut out)?;
    if out.len() as u64 > MAX_PAGE { invalid("a page is too large") } else { Ok(out) }
}

fn is_page(id: &str) -> bool {
    // macOS leaves "__MACOSX/._001.jpg" beside every file.
    let name = id.rsplit('/').next().unwrap_or(id);
    kind_of(name).is_some() && !name.starts_with("._")
}

fn folder_pages(dir: &Path) -> Vec<Page> {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file() && is_page(&e.file_name().to_string_lossy()) && !is_leftover(e.path()))
        .map(|e| {
            let id = e.path().strip_prefix(dir).unwrap_or(e.path()).to_string_lossy().into_owned();
            Page { file: e.path().to_owned(), ..Page::named(&id) }
        })
        .collect()
}

/// A `.jxl` beside the image it was made from is some converter's output, not another page.
fn is_leftover(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("jxl"))
        && ["jpg", "jpeg", "png", "webp", "JPG", "JPEG", "PNG", "WEBP"].iter().any(|e| p.with_extension(e).is_file())
}

/// The volumes under `src`: the archives up to two folders deep, or else its image folders, or the folder itself.
pub fn volumes(src: &Path) -> Result<Vec<Volume>, PrepareError> {
    if src.is_file() {
        return Ok(vec![Volume::open(src)?]);
    }
    if !src.is_dir() {
        return invalid(format!("not found: {}", src.display()));
    }
    let mut found: Vec<Volume> = walkdir::WalkDir::new(src)
        .max_depth(2)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file() && !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| Some(Volume { kind: archive_kind(&e.file_name().to_string_lossy())?, path: e.path().to_owned() }))
        .collect();
    if found.is_empty() {
        let has_pages = |d: &Path| {
            let near = walkdir::WalkDir::new(d).max_depth(3).into_iter().filter_map(Result::ok);
            near.into_iter().any(|e| e.file_type().is_file() && is_page(&e.file_name().to_string_lossy()))
        };
        for e in std::fs::read_dir(src)?.filter_map(Result::ok) {
            if e.file_type().is_ok_and(|t| t.is_dir()) && has_pages(&e.path()) {
                found.push(Volume { path: e.path(), kind: VolumeKind::Folder });
            }
        }
        if found.is_empty() && has_pages(src) {
            found.push(Volume { path: src.to_owned(), kind: VolumeKind::Folder });
        }
    }
    if found.is_empty() {
        return invalid("there are no CBZ, ZIP, CBR or RAR volumes here, and no image folders");
    }
    let name = |v: &Volume| v.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    found.sort_by(|a, b| natural_cmp(&name(a), &name(b)));
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn page_numbers_letters_and_spreads() {
        assert_eq!(page_number("One Piece - c1056 (v105) - p000A [Digital CC] [PZG].webp"), 0);
        assert_eq!(page_number("One Piece - c1056 (v105) - p002-003 [Digital CC] [PZG].webp"), 2);
        assert_eq!(page_number("012.png"), 12);
    }

    #[test]
    fn a_folder_is_linked_never_written_to_and_its_leftovers_are_not_pages() {
        let (src, work) = (tempfile::tempdir().expect("src"), tempfile::tempdir().expect("work"));
        for f in ["010.png", "9.png", "9.jxl", "11.jxl", "._9.png", "notes.txt"] {
            std::fs::write(src.path().join(f), f).expect("write");
        }
        std::os::unix::fs::symlink("/etc/hostname", src.path().join("evil.png")).expect("link");
        let v = Volume::open(src.path()).expect("volume");
        for _ in 0..2 {
            let p = v.unpack(work.path()).expect("unpack");
            assert_eq!(p.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["9.png", "010.png", "11.jxl"]);
            assert!(p[0].file.starts_with(work.path()) && std::fs::read(&p[0].file).expect("read") == b"9.png");
        }
        assert_eq!(std::fs::read_dir(src.path()).expect("dir").count(), 7);
        assert!(v.read("../../etc/hostname").is_err() && v.read("9.png").is_ok());
    }

    #[test]
    fn volumes_of_a_folder_and_a_zips_pages() {
        let d = tempfile::tempdir().expect("dir");
        assert!(volumes(d.path()).is_err());
        for n in ["Vol.10.cbz", "Vol.9.cbz"] {
            let mut z = zip::ZipWriter::new(std::fs::File::create(d.path().join(n)).expect("create"));
            for p in ["a/2.png", "a/10.png", "../../up.png", "__MACOSX/._2.png", "ComicInfo.xml"] {
                z.start_file(p, zip::write::SimpleFileOptions::default()).expect("start");
                z.write_all(p.as_bytes()).expect("write");
            }
            z.finish().expect("finish");
        }
        let v = volumes(d.path()).expect("volumes");
        assert_eq!(v.iter().map(Volume::name).collect::<Vec<_>>(), ["Vol.9", "Vol.10"]);
        let work = d.path().join("work");
        let p = v[0].unpack(&work).expect("unpack");
        assert_eq!(p.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["../../up.png", "a/2.png", "a/10.png"]);
        assert!(p.iter().all(|p| p.file.parent() == Some(&work)), "a name cannot leave the folder");
        assert_eq!(v[0].read("a/2.png").expect("read"), b"a/2.png");
    }
}
