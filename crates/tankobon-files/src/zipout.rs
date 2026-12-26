//! Zips streamed out as they are written: a chapter folder as a CBZ, a whole series as one download. Stored (pages
//! and CBZs are compressed already), UTF-8 names, CRCs in data descriptors, zip64 past 4 GiB. Adapted from
//! fileparty's writer (`fp-archive/src/zipw.rs`, same author, AGPL).
//!
//! Sizes are taken when a file is opened; a file that changes meanwhile is cut or zero-padded to that size, so the
//! archive stays well formed.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX32: u64 = 0xFFFF_FFFF;

/// One file to put in: its name inside the zip and where it is.
#[derive(Clone, Debug)]
pub struct ZipEntry {
    pub name: String,
    pub path: PathBuf,
}

/// What goes in for one chapter: the CBZ (or other archive) itself as `<prefix><file name>`, or a folder's images
/// as `<prefix><folder>/<image>`; with an empty prefix and a folder, the images at the top (the zip is the CBZ).
pub fn chapter_entries(path: &Path, prefix: &str) -> io::Result<Vec<ZipEntry>> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if !path.is_dir() {
        return Ok(vec![ZipEntry { name: format!("{prefix}{name}"), path: path.to_path_buf() }]);
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(path)?.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_file()).collect();
    files.sort_by(|a, b| crate::natural_cmp(&a.to_string_lossy(), &b.to_string_lossy()));
    let inner = if prefix.is_empty() { String::new() } else { format!("{prefix}{name}/") };
    Ok(files
        .into_iter()
        .map(|p| ZipEntry { name: format!("{inner}{}", p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()), path: p })
        .collect())
}

/// One entry as the central directory needs it.
struct Central {
    name: Vec<u8>,
    flags: u16,
    time: u16,
    date: u16,
    crc: u32,
    size: u64,
    offset: u64,
    zip64: bool,
}

/// Counts what went through, for the offsets.
struct Counting<W> {
    inner: W,
    pos: u64,
}

impl<W: Write> Write for Counting<W> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(b)?;
        self.pos += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// MS-DOS date and time (UTC); before 1980 it is 1980-01-01.
fn dos_time(t: SystemTime) -> (u16, u16) {
    let secs = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let rem = secs % 86_400;
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    if !(1980..=2107).contains(&year) {
        return (0, (1 << 5) | 1);
    }
    let time = (((rem / 3600) << 11) | (((rem % 3600) / 60) << 5) | ((rem % 60) / 2)) as u16;
    let date = (((year - 1980) << 9) | (month << 5) | day) as u16;
    (time, date)
}

/// Writes `entries` as a zip to `w`. A file that cannot be opened is left out (and said so on stderr).
pub fn write_zip<W: Write>(entries: impl IntoIterator<Item = ZipEntry>, w: W) -> io::Result<()> {
    let mut w = Counting { inner: w, pos: 0 };
    let mut cd: Vec<Central> = Vec::new();
    let mut buf = vec![0u8; 256 << 10];
    for it in entries {
        let f = match File::open(&it.path) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("zip: {} left out: {e}", it.path.display());
                continue;
            }
        };
        let meta = f.metadata()?;
        let len = meta.len();
        let (time, date) = dos_time(meta.modified().unwrap_or(UNIX_EPOCH));
        let utf8 = !it.name.is_ascii();
        let mut e = Central {
            name: it.name.into_bytes(),
            flags: if utf8 { 0x800 } else { 0 } | 0x08,
            time,
            date,
            crc: 0,
            size: len,
            offset: w.pos,
            zip64: len >= MAX32,
        };
        local_header(&mut w, &e)?;
        let mut h = crc32fast::Hasher::new();
        let mut r = f.take(len);
        let mut left = len;
        while left > 0 {
            let want = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
            let mut n = r.read(&mut buf[..want])?;
            if n == 0 {
                // Shrank since it was opened: pad to the promised size.
                buf[..want].fill(0);
                n = want;
            }
            h.update(&buf[..n]);
            w.write_all(&buf[..n])?;
            left -= n as u64;
        }
        e.crc = h.finalize();
        w.write_all(&0x0807_4b50u32.to_le_bytes())?;
        w.write_all(&e.crc.to_le_bytes())?;
        if e.zip64 {
            w.write_all(&len.to_le_bytes())?;
            w.write_all(&len.to_le_bytes())?;
        } else {
            w.write_all(&(len as u32).to_le_bytes())?;
            w.write_all(&(len as u32).to_le_bytes())?;
        }
        cd.push(e);
    }
    central_directory(&mut w, &cd)?;
    w.flush()
}

/// The local header, with CRC and sizes left at 0 (they follow in the data descriptor, bit 3).
fn local_header<W: Write>(w: &mut Counting<W>, e: &Central) -> io::Result<()> {
    let mut h = Vec::with_capacity(30 + e.name.len() + 20);
    h.extend(0x0403_4b50u32.to_le_bytes());
    h.extend(if e.zip64 { 45u16 } else { 20 }.to_le_bytes());
    h.extend(e.flags.to_le_bytes());
    h.extend(0u16.to_le_bytes()); // stored
    h.extend(e.time.to_le_bytes());
    h.extend(e.date.to_le_bytes());
    h.extend(0u32.to_le_bytes());
    let sz32 = if e.zip64 { MAX32 as u32 } else { 0 };
    h.extend(sz32.to_le_bytes());
    h.extend(sz32.to_le_bytes());
    h.extend((e.name.len() as u16).to_le_bytes());
    h.extend(if e.zip64 { 20u16 } else { 0 }.to_le_bytes());
    h.extend(&e.name);
    if e.zip64 {
        h.extend(1u16.to_le_bytes());
        h.extend(16u16.to_le_bytes());
        h.extend(0u64.to_le_bytes());
        h.extend(0u64.to_le_bytes());
    }
    w.write_all(&h)
}

fn central_directory<W: Write>(w: &mut Counting<W>, cd: &[Central]) -> io::Result<()> {
    let start = w.pos;
    for e in cd {
        let big_size = e.zip64;
        let big_ofs = e.offset >= MAX32;
        let mut extra = Vec::new();
        if big_size || big_ofs {
            let mut f = Vec::new();
            if big_size {
                f.extend(e.size.to_le_bytes());
                f.extend(e.size.to_le_bytes());
            }
            if big_ofs {
                f.extend(e.offset.to_le_bytes());
            }
            extra.extend(1u16.to_le_bytes());
            extra.extend((f.len() as u16).to_le_bytes());
            extra.extend(f);
        }
        let mut h = Vec::with_capacity(46 + e.name.len() + extra.len());
        h.extend(0x0201_4b50u32.to_le_bytes());
        h.extend(0x031Eu16.to_le_bytes()); // made by: unix, spec 3.0
        h.extend(if big_size || big_ofs { 45u16 } else { 20 }.to_le_bytes());
        h.extend(e.flags.to_le_bytes());
        h.extend(0u16.to_le_bytes());
        h.extend(e.time.to_le_bytes());
        h.extend(e.date.to_le_bytes());
        h.extend(e.crc.to_le_bytes());
        let sz32 = if big_size { MAX32 as u32 } else { e.size as u32 };
        h.extend(sz32.to_le_bytes());
        h.extend(sz32.to_le_bytes());
        h.extend((e.name.len() as u16).to_le_bytes());
        h.extend((extra.len() as u16).to_le_bytes());
        h.extend(0u16.to_le_bytes()); // comment
        h.extend(0u16.to_le_bytes()); // disk
        h.extend(0u16.to_le_bytes()); // internal attributes
        h.extend((0o100_644u32 << 16).to_le_bytes());
        h.extend((if big_ofs { MAX32 } else { e.offset } as u32).to_le_bytes());
        h.extend(&e.name);
        h.extend(extra);
        w.write_all(&h)?;
    }
    let (size, n) = (w.pos - start, cd.len() as u64);
    let z64 = n >= 0xFFFF || size >= MAX32 || start >= MAX32;
    if z64 {
        let rec = w.pos;
        let mut h = Vec::with_capacity(76);
        h.extend(0x0606_4b50u32.to_le_bytes());
        h.extend(44u64.to_le_bytes());
        h.extend(0x031Eu16.to_le_bytes());
        h.extend(45u16.to_le_bytes());
        h.extend(0u32.to_le_bytes());
        h.extend(0u32.to_le_bytes());
        h.extend(n.to_le_bytes());
        h.extend(n.to_le_bytes());
        h.extend(size.to_le_bytes());
        h.extend(start.to_le_bytes());
        // locator
        h.extend(0x0706_4b50u32.to_le_bytes());
        h.extend(0u32.to_le_bytes());
        h.extend(rec.to_le_bytes());
        h.extend(1u32.to_le_bytes());
        w.write_all(&h)?;
    }
    let n16 = if z64 { 0xFFFF } else { n as u16 };
    let mut h = Vec::with_capacity(22);
    h.extend(0x0605_4b50u32.to_le_bytes());
    h.extend(0u16.to_le_bytes());
    h.extend(0u16.to_le_bytes());
    h.extend(n16.to_le_bytes());
    h.extend(n16.to_le_bytes());
    h.extend((if z64 { MAX32 } else { size } as u32).to_le_bytes());
    h.extend((if z64 { MAX32 } else { start } as u32).to_le_bytes());
    h.extend(0u16.to_le_bytes());
    w.write_all(&h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read};

    #[test]
    fn a_folder_and_a_cbz_read_back_with_the_zip_crate() {
        let dir = tempfile::tempdir().expect("tempdir");
        let folder = dir.path().join("Chapter 2");
        std::fs::create_dir(&folder).expect("mkdir");
        for (n, body) in [("10.jpg", "ten"), ("2.jpg", "two"), ("ñ.png", "")] {
            std::fs::write(folder.join(n), body).expect("write");
        }
        let cbz = dir.path().join("Chapter 1.cbz");
        std::fs::write(&cbz, b"PKfake").expect("write");

        // A whole series: the CBZ as it is, the folder's images under its name.
        let mut entries = chapter_entries(&cbz, "Alpha/").expect("cbz");
        entries.extend(chapter_entries(&folder, "Alpha/").expect("folder"));
        let mut out = Vec::new();
        write_zip(entries, &mut out).expect("zip");
        let mut z = zip::ZipArchive::new(Cursor::new(out)).expect("valid zip");
        let names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).expect("entry").name().to_owned()).collect();
        assert_eq!(names, ["Alpha/Chapter 1.cbz", "Alpha/Chapter 2/2.jpg", "Alpha/Chapter 2/10.jpg", "Alpha/Chapter 2/ñ.png"]);
        let mut s = String::new();
        z.by_name("Alpha/Chapter 2/10.jpg").expect("entry").read_to_string(&mut s).expect("read (CRC checked)");
        assert_eq!(s, "ten");

        // One folder chapter alone: its images at the top (the zip is the CBZ).
        let mut out = Vec::new();
        write_zip(chapter_entries(&folder, "").expect("folder"), &mut out).expect("zip");
        let z = zip::ZipArchive::new(Cursor::new(out)).expect("valid zip");
        assert_eq!(z.file_names().count(), 3);
    }

    #[test]
    fn dos_dates() {
        assert_eq!(dos_time(UNIX_EPOCH), (0, (1 << 5) | 1));
        // 2026-12-25 13:45:30 UTC
        let t = UNIX_EPOCH + std::time::Duration::from_secs(1_798_206_330);
        let (time, date) = dos_time(t);
        assert_eq!((date >> 9, (date >> 5) & 15, date & 31), (46, 12, 25));
        assert_eq!((time >> 11, (time >> 5) & 63, (time & 31) * 2), (13, 45, 30));
    }
}
