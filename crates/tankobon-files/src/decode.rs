//! JXL pages for clients that cannot show JXL: decoded in Rust (jxl-oxide, no `djxl` needed), scaled to the width
//! asked for, encoded as JPEG and kept in a disk cache so a page is decoded once. AVIF pages are never decoded: every
//! browser and the atlas apps show them. AVIF covers are, by `avifdec` when it is installed: a grid of them at full size is heavy.

use crate::FilesError;
use crate::pages::PageKind;
use image::DynamicImage;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Bigger than any real page (a 10k × 20k webtoon strip is 200 M); stops a hostile file from eating the RAM.
const MAX_PIXELS: u64 = 200_000_000;
const JPEG_QUALITY: u8 = 88;
/// Covers are small and many; this keeps a grid of them light.
const COVER_QUALITY: u8 = 82;

/// JXL bytes → JPEG bytes, no wider than `max_width` (if given).
pub fn jxl_to_jpeg(jxl: &[u8], max_width: Option<u32>) -> Result<Vec<u8>, FilesError> {
    let dec = jxl_oxide::integration::JxlDecoder::new(Cursor::new(jxl)).map_err(|e| err(&e))?;
    let img = decode_checked(dec)?;
    let img = match max_width {
        Some(mw) if mw > 0 && mw < img.width() => {
            let nh = (u64::from(img.height()) * u64::from(mw) / u64::from(img.width())).max(1);
            img.resize_exact(mw, u32::try_from(nh).unwrap_or(img.height()), image::imageops::FilterType::Triangle)
        }
        _ => img,
    };
    jpeg(img, JPEG_QUALITY)
}

/// JXL bytes → a PNG in greys, no wider than `max_width`: exact, and the quickest to open on an e-ink reader, whose
/// screen has nothing but greys.
pub fn jxl_to_grey_png(jxl: &[u8], max_width: Option<u32>) -> Result<Vec<u8>, FilesError> {
    let dec = jxl_oxide::integration::JxlDecoder::new(Cursor::new(jxl)).map_err(|e| err(&e))?;
    let mut g = decode_checked(dec)?.into_luma8();
    if let Some(mw) = max_width.filter(|w| *w > 0 && *w < g.width()) {
        let nh = (u64::from(g.height()) * u64::from(mw) / u64::from(g.width())).max(1);
        g = image::imageops::resize(&g, mw, u32::try_from(nh).unwrap_or(g.height()), image::imageops::FilterType::CatmullRom);
    }
    png(&DynamicImage::ImageLuma8(g))
}

/// A cover-sized JPEG of a page: `None` when the page is already small enough to send as it is, or is a format
/// not decoded here (AVIF, GIF: browsers show those, and they are rarely covers).
pub fn thumbnail(kind: PageKind, bytes: &[u8], width: u32) -> Result<Option<Vec<u8>>, FilesError> {
    let img = match kind {
        PageKind::Jxl => decode_checked(jxl_oxide::integration::JxlDecoder::new(Cursor::new(bytes)).map_err(|e| err(&e))?)?,
        PageKind::Jpeg | PageKind::Png | PageKind::Webp => {
            let format = match kind {
                PageKind::Jpeg => image::ImageFormat::Jpeg,
                PageKind::Png => image::ImageFormat::Png,
                _ => image::ImageFormat::WebP,
            };
            let mut r = image::ImageReader::with_format(Cursor::new(bytes), format);
            r.limits(image::Limits::default());
            let (w, h) = r.into_dimensions().map_err(|e| err(&e))?;
            // A small JPEG goes out as it is; a small PNG or WebP too (browsers show both).
            if w <= width {
                return Ok(None);
            }
            check_size(w, h)?;
            image::load_from_memory_with_format(bytes, format).map_err(|e| err(&e))?
        }
        PageKind::Gif | PageKind::Avif => return Ok(None),
    };
    if img.width() <= width && kind != PageKind::Jxl {
        return Ok(None);
    }
    // `thumbnail` is the fast box-filter downscale: a cover is shrunk 5–10 times, where it looks as good.
    let h = (u64::from(img.height()) * u64::from(width) / u64::from(img.width().max(1))).max(1);
    let small = if img.width() > width { img.thumbnail(width, u32::try_from(h).unwrap_or(u32::MAX)) } else { img };
    Ok(Some(jpeg(small, COVER_QUALITY)?))
}

/// An AVIF as a JPEG at its own size, by `avifdec`. `None` when that is not installed or cannot read it.
pub fn avif_to_jpeg(avif: &[u8]) -> Option<Vec<u8>> {
    let dir = tempfile::tempdir().ok()?;
    let (from, to) = (dir.path().join("in.avif"), dir.path().join("out.jpg"));
    std::fs::write(&from, avif).ok()?;
    let ok = std::process::Command::new("avifdec")
        .args(["--jobs", "2", "--quality", "92"])
        .arg(&from)
        .arg(&to)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    ok.then(|| std::fs::read(&to).ok()).flatten()
}

/// A page with its plain margins cut off (Mihon's "crop borders"), as a JPEG no wider than `max_width`. `None` when
/// there is nothing worth cutting (under 2% a side) or the page is a format not decoded here: send it as it is.
pub fn crop_borders(kind: PageKind, bytes: &[u8], max_width: Option<u32>) -> Result<Option<Vec<u8>>, FilesError> {
    let Some(img) = decode(kind, bytes)? else { return Ok(None) };
    let Some((x, y, w, h)) = content_box(&img.to_luma8()) else { return Ok(None) };
    let img = img.crop_imm(x, y, w, h);
    let img = match max_width {
        Some(mw) if mw > 0 && mw < img.width() => {
            let nh = (u64::from(img.height()) * u64::from(mw) / u64::from(img.width())).max(1);
            img.resize_exact(mw, u32::try_from(nh).unwrap_or(img.height()), image::imageops::FilterType::Triangle)
        }
        _ => img,
    };
    Ok(Some(jpeg(img, JPEG_QUALITY)?))
}

/// A page as pixels; `None` for the formats not decoded here (AVIF, GIF).
fn decode(kind: PageKind, bytes: &[u8]) -> Result<Option<DynamicImage>, FilesError> {
    let format = match kind {
        PageKind::Jxl => {
            return Ok(Some(decode_checked(jxl_oxide::integration::JxlDecoder::new(Cursor::new(bytes)).map_err(|e| err(&e))?)?));
        }
        PageKind::Jpeg => image::ImageFormat::Jpeg,
        PageKind::Png => image::ImageFormat::Png,
        PageKind::Webp => image::ImageFormat::WebP,
        PageKind::Gif | PageKind::Avif => return Ok(None),
    };
    let (w, h) = image::ImageReader::with_format(Cursor::new(bytes), format).into_dimensions().map_err(|e| err(&e))?;
    check_size(w, h)?;
    Ok(Some(image::load_from_memory_with_format(bytes, format).map_err(|e| err(&e))?))
}

fn png(img: &DynamicImage) -> Result<Vec<u8>, FilesError> {
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).map_err(|e| err(&e))?;
    Ok(out)
}

/// A page as a PNG with every pixel kept, for tools that cannot read its own format.
pub fn to_png(kind: PageKind, bytes: &[u8]) -> Result<Option<Vec<u8>>, FilesError> {
    decode(kind, bytes)?.map(|img| png(&img)).transpose()
}

/// A page as a JPEG at its own size: a cover.
pub fn to_jpeg(kind: PageKind, bytes: &[u8]) -> Result<Option<Vec<u8>>, FilesError> {
    if kind == PageKind::Jpeg {
        return Ok(Some(bytes.to_vec()));
    }
    decode(kind, bytes)?.map(|img| jpeg(img, JPEG_QUALITY)).transpose()
}

/// A page shrunk to `w` × `h` greys, for telling a blank page from a full one.
pub fn greys(kind: PageKind, bytes: &[u8], w: u32, h: u32) -> Result<Option<Vec<u8>>, FilesError> {
    Ok(decode(kind, bytes)?.map(|img| img.thumbnail_exact(w, h).into_luma8().into_raw()))
}

/// A page made easy to read for a text recogniser: grey, large, more contrast. A PNG.
pub fn for_reading(kind: PageKind, bytes: &[u8]) -> Result<Option<Vec<u8>>, FilesError> {
    let Some(img) = decode(kind, bytes)? else { return Ok(None) };
    let grey = DynamicImage::ImageLuma8(img.into_luma8());
    let w = (grey.width() * 2).min(2200);
    let h = (u64::from(grey.height()) * u64::from(w) / u64::from(grey.width().max(1))).max(1);
    let big = grey.resize_exact(w, u32::try_from(h).unwrap_or(u32::MAX), image::imageops::FilterType::CatmullRom);
    png(&big.adjust_contrast(25.0)).map(Some)
}

/// The box holding the page's content: rows and columns are trimmed from each edge while they stay the colour of
/// the corners (white or black paper, give or take scan noise). `None` when there is little to trim, the corners
/// disagree (art runs to the edge), or the "content" would be a sliver (a blank page).
fn content_box(g: &image::GrayImage) -> Option<(u32, u32, u32, u32)> {
    let (w, h) = g.dimensions();
    if w < 64 || h < 64 {
        return None;
    }
    let corners = [g.get_pixel(1, 1)[0], g.get_pixel(w - 2, 1)[0], g.get_pixel(1, h - 2)[0], g.get_pixel(w - 2, h - 2)[0]];
    let paper = corners.iter().map(|&c| u32::from(c)).sum::<u32>() / 4;
    if corners.iter().any(|&c| u32::from(c).abs_diff(paper) > 24) {
        return None;
    }
    const TOLERANCE: u32 = 40;
    let off = |x: u32, y: u32| u32::from(g.get_pixel(x, y)[0]).abs_diff(paper) > TOLERANCE;
    // A line is content when more than 0.5% of it (at least 2 pixels) is off the paper colour: dust stays border.
    let row = |y: u32| (0..w).filter(|&x| off(x, y)).count() as u32 > (w / 200).max(2);
    let col = |x: u32, y0: u32, y1: u32| (y0..y1).filter(|&y| off(x, y)).count() as u32 > ((y1 - y0) / 200).max(2);
    let top = (0..h).find(|&y| row(y))?;
    let bottom = (top..h).rev().find(|&y| row(y))? + 1;
    let left = (0..w).find(|&x| col(x, top, bottom))?;
    let right = (left..w).rev().find(|&x| col(x, top, bottom))? + 1;
    // Keep a hair of margin so lines are not cut flush.
    let pad = (w.min(h) / 100).max(2);
    let (x0, y0) = (left.saturating_sub(pad), top.saturating_sub(pad));
    let (x1, y1) = ((right + pad).min(w), (bottom + pad).min(h));
    let (cw, ch) = (x1 - x0, y1 - y0);
    let worth = x0 > w / 50 || y0 > h / 50 || w - x1 > w / 50 || h - y1 > h / 50;
    if !worth || cw < w / 4 || ch < h / 4 {
        return None;
    }
    Some((x0, y0, cw, ch))
}

fn err(e: &dyn std::fmt::Display) -> FilesError {
    FilesError::Decode(e.to_string())
}

fn check_size(w: u32, h: u32) -> Result<(), FilesError> {
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(FilesError::Decode(format!("{w}×{h} is too large")));
    }
    Ok(())
}

fn decode_checked(dec: impl image::ImageDecoder) -> Result<DynamicImage, FilesError> {
    let (w, h) = dec.dimensions();
    check_size(w, h)?;
    DynamicImage::from_decoder(dec).map_err(|e| err(&e))
}

fn jpeg(img: DynamicImage, quality: u8) -> Result<Vec<u8>, FilesError> {
    // JPEG has no alpha and at most 8 bits a channel.
    let rgb = img.into_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&rgb).map_err(|e| err(&e))?;
    Ok(out)
}

/// Decoded pages on disk, named by a hash of what they came from. Disposable: deleting it costs only time.
pub struct DecodeCache {
    dir: PathBuf,
    max_bytes: u64,
    writes: AtomicU32,
}

impl DecodeCache {
    pub fn new(dir: PathBuf, max_bytes: u64) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        let c = DecodeCache { dir, max_bytes, writes: AtomicU32::new(0) };
        c.prune();
        c
    }

    /// The cache file for a page: the chapter's path, its size and mtime (so a replaced chapter misses), the page
    /// and the width.
    pub fn path_for(&self, chapter: &Path, page: usize, width: Option<u32>) -> PathBuf {
        self.path_for_variant(chapter, page, width, "")
    }

    /// As `path_for`, for another rendering of the same page (`"crop"`).
    pub fn path_for_variant(&self, chapter: &Path, page: usize, width: Option<u32>, variant: &str) -> PathBuf {
        let (size, mtime) = std::fs::metadata(chapter)
            .map(|m| (m.len(), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())))
            .unwrap_or((0, 0));
        let key = format!("{}\0{size}\0{mtime}\0{page}\0{}\0{variant}", chapter.display(), width.unwrap_or(0));
        self.dir.join(format!("{:016x}.jpg", fnv1a(key.as_bytes())))
    }

    /// The cache file for anything named by a key (a cover URL and its source).
    pub fn path_for_key(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{:016x}.jpg", fnv1a(key.as_bytes())))
    }

    pub fn get(&self, path: &Path) -> Option<Vec<u8>> {
        std::fs::read(path).ok()
    }

    /// Notes at `note` that `made` (a file of this cache) is the current one of its kind.
    pub fn note(&self, note: &Path, made: &Path) {
        if let Some(name) = made.file_name().and_then(|n| n.to_str()) {
            self.put(note, name.as_bytes());
        }
    }

    /// What a note points at, and when it was written (Unix seconds).
    pub fn follow(&self, note: &Path) -> Option<(Vec<u8>, i64)> {
        let name = String::from_utf8(self.get(note)?).ok()?;
        let at = std::fs::metadata(note).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        // Only a plain file name of this folder.
        let made = Path::new(&name).file_name().filter(|n| *n == name.as_str())?;
        Some((self.get(&self.dir.join(made))?, i64::try_from(at).ok()?))
    }

    /// Forgets everything kept.
    pub fn clear(&self) {
        for e in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let _ = std::fs::remove_file(e.path());
        }
    }

    /// Stores atomically (write, then rename), and now and then trims the cache back under its size.
    pub fn put(&self, path: &Path, bytes: &[u8]) {
        let tmp = path.with_extension("part");
        if std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        if self.writes.fetch_add(1, Ordering::Relaxed) % 64 == 63 {
            self.prune();
        }
    }

    /// Removes the oldest files until the cache fits.
    pub fn prune(&self) {
        let Ok(rd) = std::fs::read_dir(&self.dir) else { return };
        let mut files: Vec<_> = rd
            .filter_map(Result::ok)
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                Some((m.modified().ok()?, m.len(), e.path()))
            })
            .collect();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        if total <= self.max_bytes {
            return;
        }
        files.sort_by_key(|f| f.0);
        for (_, len, p) in files {
            if total <= self.max_bytes * 9 / 10 {
                break;
            }
            if std::fs::remove_file(&p).is_ok() {
                total = total.saturating_sub(len);
            }
        }
    }
}

/// A stable 64-bit hash (std's hasher may change between Rust releases, and these names live on disk).
fn fnv1a(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &c| (h ^ u64::from(c)).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_shrink_to_jpeg_and_small_ones_stay() {
        let big = image::RgbImage::from_fn(900, 1350, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 90]));
        let mut png = Vec::new();
        DynamicImage::ImageRgb8(big).write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).expect("png");
        let small = thumbnail(PageKind::Png, &png, 300).expect("decode").expect("shrunk");
        let img = image::load_from_memory_with_format(&small, image::ImageFormat::Jpeg).expect("jpeg");
        assert_eq!((img.width(), img.height()), (300, 450));
        assert!(thumbnail(PageKind::Png, &png, 1200).expect("decode").is_none(), "already small enough");
        assert!(thumbnail(PageKind::Avif, b"whatever", 300).expect("not decoded").is_none());
        let jxl = include_bytes!("../tests/data/page.jxl");
        assert!(thumbnail(PageKind::Jxl, jxl, 300).expect("decode").is_some(), "JXL always becomes JPEG");
    }

    #[test]
    fn white_margins_are_cut_and_full_bleed_pages_are_left() {
        // 400×600 white page, black art in 100..300 × 150..450.
        let mut g = image::GrayImage::from_pixel(400, 600, image::Luma([250]));
        for y in 150..450 {
            for x in 100..300 {
                g.put_pixel(x, y, image::Luma([(x + y) as u8 % 120]));
            }
        }
        let (x, y, w, h) = content_box(&g).expect("margins found");
        assert!((94..=100).contains(&x) && (144..=150).contains(&y), "{x},{y}");
        assert!((200..=212).contains(&w) && (300..=312).contains(&h), "{w}×{h}");
        // Specks of dust in the margin do not count as content.
        g.put_pixel(20, 20, image::Luma([0]));
        assert_eq!(content_box(&g).map(|b| b.0), Some(x));
        // Art to the very edge (corners disagree): nothing to crop.
        let mut full = image::GrayImage::from_pixel(400, 600, image::Luma([250]));
        for y in 0..600 {
            for x in 0..200 {
                full.put_pixel(x, y, image::Luma([10]));
            }
        }
        assert_eq!(content_box(&full), None);
        // A blank page: nothing to crop either.
        assert_eq!(content_box(&image::GrayImage::from_pixel(400, 600, image::Luma([255]))), None);
        // Through the public call: a PNG comes back as a smaller JPEG.
        let mut png = Vec::new();
        DynamicImage::ImageLuma8(g).write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).expect("png");
        let out = crop_borders(PageKind::Png, &png, None).expect("crop").expect("cropped");
        let back = image::load_from_memory(&out).expect("jpeg");
        assert!(back.width() < 250 && back.height() < 350);
    }

    #[test]
    fn garbage_is_an_error_not_a_panic() {
        assert!(matches!(jxl_to_jpeg(b"not a jxl", None), Err(FilesError::Decode(_))));
        assert!(matches!(jxl_to_grey_png(b"not a jxl", None), Err(FilesError::Decode(_))));
    }

    #[test]
    fn a_real_jxl_becomes_a_png_in_greys() {
        let jxl = include_bytes!("../tests/data/page.jxl");
        let read = |b: &[u8]| image::load_from_memory_with_format(b, image::ImageFormat::Png).expect("png");
        let full = read(&jxl_to_grey_png(jxl, None).expect("decode"));
        let small = read(&jxl_to_grey_png(jxl, Some(32)).expect("decode"));
        assert_eq!((full.color(), small.width()), (image::ColorType::L8, 32));
        assert_eq!(read(&jxl_to_grey_png(jxl, Some(9000)).expect("decode")).width(), full.width(), "never larger");
    }

    #[test]
    fn a_real_jxl_becomes_a_scaled_jpeg() {
        let jxl = include_bytes!("../tests/data/page.jxl");
        let full = jxl_to_jpeg(jxl, None).expect("decode");
        assert_eq!(&full[..3], &[0xFF, 0xD8, 0xFF], "a JPEG");
        let img = image::load_from_memory_with_format(&full, image::ImageFormat::Jpeg).expect("jpeg");
        assert_eq!((img.width(), img.height()), (64, 96));
        let small =
            image::load_from_memory_with_format(&jxl_to_jpeg(jxl, Some(32)).expect("decode"), image::ImageFormat::Jpeg).expect("jpeg");
        assert_eq!((small.width(), small.height()), (32, 48));
        // Never upscaled.
        let same =
            image::load_from_memory_with_format(&jxl_to_jpeg(jxl, Some(500)).expect("decode"), image::ImageFormat::Jpeg).expect("jpeg");
        assert_eq!(same.width(), 64);
    }

    #[test]
    fn cache_round_trip_and_prune() {
        let d = tempfile::tempdir().expect("tempdir");
        let c = DecodeCache::new(d.path().join("c"), 10);
        let chapter = d.path().join("ch.cbz");
        std::fs::write(&chapter, b"x").expect("write");
        let p = c.path_for(&chapter, 3, Some(800));
        assert_ne!(p, c.path_for(&chapter, 3, None));
        c.put(&p, b"0123456789abc");
        assert_eq!(c.get(&p).as_deref(), Some(b"0123456789abc".as_slice()));
        c.prune();
        assert!(c.get(&p).is_none());
    }
}
