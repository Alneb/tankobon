//! AUTO conversion: decide the JXL recipe PAGE BY PAGE from what the file actually is, instead of
//! one recipe for a whole run. Everything here reads file HEADERS only, so the same decision backs
//! the instant preview and the run.
//!
//! The rules come from a measurement (docs/PREPARE.md): no single recipe wins.
//! Clean line art in PNG is 10× smaller lossless than VarDCT; a low-quality JPEG GROWS under every
//! pixel re-encode; lossy WebP usually grows too. So a lossless source stays lossless, a tight JPEG
//! only ever gets the reversible transcode, and the undecidable cases are TRIED: each candidate is
//! encoded at a low effort, the winner is encoded for real, and the never-bigger guard stays last.

use serde::Serialize;

/// Bytes of a page that are read to classify it. JPEG tables sit before the scan data; a long EXIF
/// block can push them past this, which only degrades to "quality unknown".
pub const HEAD_BYTES: usize = 64 * 1024;

/// At or below this estimated quality a JPEG's artifacts are its content: re-encoding the pixels
/// grew or barely shrank it in every measurement, so only the reversible transcode is used.
const TIGHT_JPEG_QUALITY: u8 = 80;

/// An exact candidate beats a smaller lossy one unless that one saves more than this share.
const EXACT_MARGIN: f64 = 0.05;

/// What a page IS, from its header. The exhaustive match in [`candidates`] is the decision table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PageSource {
    /// JPEG at or below [`TIGHT_JPEG_QUALITY`].
    JpegTight,
    /// JPEG with room to shrink, or whose quality could not be read.
    JpegNormal,
    /// PNG or lossless WebP: nothing has been thrown away yet.
    LosslessImage,
    WebpLossy,
    /// Animated WebP: `dwebp` cannot decode it and a still would lose the animation.
    Animated,
    /// JXL or AVIF: never re-encoded.
    Modern,
    /// Not recognised by content (or not read yet, in a RAR): judged by extension at run time.
    Unknown,
}

/// One way of encoding a page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Recipe {
    /// `--lossless_jpeg=1`: the original JPEG stays bit-exact recoverable.
    Transcode,
    /// A pixel encode. `distance == 0` is mathematically lossless.
    Encode { distance: f32, modular: bool },
}

impl Recipe {
    /// Exact = nothing is lost, so it may be slightly larger and still win.
    pub fn exact(self) -> bool {
        match self {
            Recipe::Transcode => true,
            Recipe::Encode { distance, .. } => distance == 0.0,
        }
    }
    /// The label a run's tally and the job log show.
    pub fn label(self) -> String {
        match self {
            Recipe::Transcode => "JPEG transcode (reversible)".into(),
            r if r.exact() => "lossless".into(),
            Recipe::Encode { distance, modular: true } => format!("modular d{distance}"),
            Recipe::Encode { distance, modular: false } => format!("VarDCT d{distance}"),
        }
    }
}

/// Classify a page from its name and the first [`HEAD_BYTES`] of its content.
pub fn classify(name: &str, head: &[u8]) -> PageSource {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    if ext == "jxl" || ext == "avif" {
        return PageSource::Modern;
    }
    if head.starts_with(&[0xFF, 0xD8]) {
        return match jpeg_quality(head) {
            Some(q) if q <= TIGHT_JPEG_QUALITY => PageSource::JpegTight,
            _ => PageSource::JpegNormal,
        };
    }
    if head.starts_with(&[0x89, b'P', b'N', b'G']) {
        return PageSource::LosslessImage;
    }
    if head.len() >= 16 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        return webp_kind(head);
    }
    PageSource::Unknown
}

/// WebP's first chunk says which codec it holds; VP8X is the extended container whose flags carry
/// the animation bit and whose following chunks carry the real codec.
fn webp_kind(head: &[u8]) -> PageSource {
    let mut at = 12;
    while at + 8 <= head.len() {
        let id = &head[at..at + 4];
        let len = u32::from_le_bytes([head[at + 4], head[at + 5], head[at + 6], head[at + 7]]) as usize;
        match id {
            b"VP8 " => return PageSource::WebpLossy,
            b"VP8L" => return PageSource::LosslessImage,
            b"VP8X" if head.get(at + 8).is_some_and(|f| f & 0x02 != 0) => return PageSource::Animated,
            _ => {}
        }
        at = at.saturating_add(8).saturating_add(len + (len & 1)); // chunks are padded to even sizes
    }
    PageSource::Unknown
}

/// The IJG quality a JPEG was saved at, estimated from its luminance table (id 0): how far that
/// table is scaled from the standard one. Other encoders use other tables; for them this is a fair
/// estimate of "how hard was it compressed", which is all the decision needs.
pub fn jpeg_quality(b: &[u8]) -> Option<u8> {
    // JPEG Annex K luminance table, in the zig-zag order DQT stores it.
    const STD: [u16; 64] = [
        16, 11, 12, 14, 12, 10, 16, 14, 13, 14, 18, 17, 16, 19, 24, 40, 26, 24, 22, 22, 24, 49, 35, 37, 29, 40, 58, 51, 61, 60, 57, 51, 56,
        55, 64, 72, 92, 78, 64, 68, 87, 69, 55, 56, 80, 109, 81, 87, 95, 98, 103, 104, 103, 62, 77, 113, 121, 112, 100, 120, 92, 101, 103,
        99,
    ];
    let mut at = 2;
    while at + 4 <= b.len() {
        if b[at] != 0xFF {
            return None;
        }
        let marker = b[at + 1];
        if marker == 0xFF {
            at += 1;
            continue;
        } // fill byte
        if marker == 0xDA {
            return None;
        } // scan data: no table was found before it
        let len = u16::from_be_bytes([b[at + 2], b[at + 3]]) as usize;
        if marker == 0xDB {
            let seg = b.get(at + 4..at + 2 + len)?;
            let mut p = 0;
            while p < seg.len() {
                let (precision, id) = (seg[p] >> 4, seg[p] & 0x0F);
                let size = if precision == 0 { 64 } else { 128 };
                let table = seg.get(p + 1..p + 1 + size)?;
                if id == 0 {
                    let entry = |i: usize| {
                        if precision == 0 { table[i] as u32 } else { u16::from_be_bytes([table[2 * i], table[2 * i + 1]]) as u32 }
                    };
                    let scale = (0..64).map(|i| entry(i) as f64 * 100.0 / STD[i] as f64).sum::<f64>() / 64.0;
                    let q = if scale >= 100.0 { 5000.0 / scale } else { (200.0 - scale) / 2.0 };
                    return Some(q.round().clamp(1.0, 100.0) as u8);
                }
                p += 1 + size;
            }
        }
        at += 2 + len;
    }
    None
}

/// The decision table: what may be tried for a page, in preference order. Empty = keep the file.
/// `distance` is the user's visual target; it is the only quality knob auto mode keeps.
pub fn candidates(source: PageSource, ext: &str, distance: f32) -> Vec<Recipe> {
    let modular = Recipe::Encode { distance, modular: true };
    let vardct = Recipe::Encode { distance, modular: false };
    let lossless = Recipe::Encode { distance: 0.0, modular: false };
    match source {
        PageSource::Modern | PageSource::Animated => vec![],
        PageSource::LosslessImage => vec![lossless],
        PageSource::JpegTight => vec![Recipe::Transcode],
        PageSource::JpegNormal => vec![Recipe::Transcode, modular, vardct],
        // Decoded lossy WebP compressed losslessly can still beat the file on line art; on anything
        // else every candidate loses and the guard keeps the original, which is the right answer.
        PageSource::WebpLossy => vec![lossless, modular],
        // A file that lied about its type or could not be read: judge by name, keep it reversible.
        PageSource::Unknown => match ext {
            "jpg" | "jpeg" => vec![Recipe::Transcode],
            _ => vec![lossless],
        },
    }
}

/// Which candidate wins given (recipe, encoded size): the smallest, except that an exact recipe
/// within [`EXACT_MARGIN`] of it is preferred, since it loses nothing.
pub fn pick(trials: &[(Recipe, u64)]) -> Option<Recipe> {
    let smallest = trials.iter().map(|t| t.1).min()?;
    let limit = (smallest as f64 * (1.0 + EXACT_MARGIN)) as u64;
    trials.iter().filter(|(r, s)| r.exact() && *s <= limit).min_by_key(|t| t.1).or_else(|| trials.iter().min_by_key(|t| t.1)).map(|t| t.0)
}

/// The preview's wording for a kind of page: `(what happens, why)`.
pub fn describe(source: PageSource) -> (&'static str, &'static str) {
    match source {
        PageSource::JpegTight => {
            ("reversible JPEG transcode", "low-quality JPEG: re-encoding its pixels would grow it, the transcode is exact and smaller")
        }
        PageSource::JpegNormal => (
            "try transcode, modular and VarDCT; keep the smallest",
            "which one wins depends on the page, so each is tried quickly and the winner is encoded for real",
        ),
        PageSource::LosslessImage => ("lossless", "PNG or lossless WebP: nothing has been thrown away, and none is"),
        PageSource::WebpLossy => (
            "try lossless and modular; keep the original if neither shrinks it",
            "lossy WebP is already tight: most pages keep the original, line art can still shrink",
        ),
        PageSource::Animated => ("kept as it is", "animated WebP: a still would lose the animation"),
        PageSource::Modern => ("kept as it is", "already JXL or AVIF"),
        PageSource::Unknown => ("decided when extracted", "inside a RAR, or an unrecognised file: judged by its name at run time"),
    }
}

/// One kind of page in a volume, and exactly which pages (0-based, in the marker's order).
#[derive(Debug, Clone, Serialize)]
pub struct PlanGroup {
    pub source: PageSource,
    pub action: String,
    pub why: String,
    pub pages: Vec<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VolumePlan {
    pub name: String,
    pub pages: u32,
    pub groups: Vec<PlanGroup>,
}

/// Group a volume's classified pages for the preview.
pub fn plan_volume(name: String, sources: &[PageSource]) -> VolumePlan {
    let mut by: std::collections::BTreeMap<PageSource, Vec<u32>> = Default::default();
    for (i, s) in sources.iter().enumerate() {
        by.entry(*s).or_default().push(i as u32);
    }
    let groups = by
        .into_iter()
        .map(|(source, pages)| {
            let (action, why) = describe(source);
            PlanGroup { source, action: action.into(), why: why.into(), pages }
        })
        .collect();
    VolumePlan { name, pages: sources.len() as u32, groups }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A JPEG header with the standard table scaled the way libjpeg scales it for quality `q`.
    fn jpeg(q: u32) -> Vec<u8> {
        const STD: [u32; 64] = [
            16, 11, 12, 14, 12, 10, 16, 14, 13, 14, 18, 17, 16, 19, 24, 40, 26, 24, 22, 22, 24, 49, 35, 37, 29, 40, 58, 51, 61, 60, 57, 51,
            56, 55, 64, 72, 92, 78, 64, 68, 87, 69, 55, 56, 80, 109, 81, 87, 95, 98, 103, 104, 103, 62, 77, 113, 121, 112, 100, 120, 92,
            101, 103, 99,
        ];
        let scale = if q < 50 { 5000 / q } else { 200 - 2 * q };
        // An EXIF-like segment first: the table must be found by walking lengths, not by offset.
        let mut b = vec![0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x04, 1, 2, 0xFF, 0xDB, 0x00, 67, 0x00];
        b.extend(STD.iter().map(|s| ((s * scale + 50) / 100).clamp(1, 255) as u8));
        b.extend([0xFF, 0xDA, 0x00, 0x02]);
        b
    }

    fn webp(chunk: &[u8; 4], first: u8) -> Vec<u8> {
        let mut b = b"RIFF\0\0\0\0WEBP".to_vec();
        b.extend(chunk);
        b.extend([4, 0, 0, 0, first, 0, 0, 0]);
        b
    }

    #[test]
    fn the_jpeg_quality_is_read_back_from_its_table() {
        for q in [40, 60, 75, 80, 85, 90, 95] {
            let got = jpeg_quality(&jpeg(q)).expect("table found") as i32;
            assert!((got - q as i32).abs() <= 1, "saved at {q}, read {got}");
        }
    }

    #[test]
    fn a_page_is_classified_by_its_content_not_its_name() {
        assert_eq!(classify("a.jpg", &jpeg(60)), PageSource::JpegTight);
        assert_eq!(classify("a.jpg", &jpeg(92)), PageSource::JpegNormal);
        // A misnamed file: the content wins.
        assert_eq!(classify("a.png", &jpeg(92)), PageSource::JpegNormal);
        assert_eq!(classify("a.jpg", &[0x89, b'P', b'N', b'G', 13, 10]), PageSource::LosslessImage);
        assert_eq!(classify("a.webp", &webp(b"VP8 ", 0)), PageSource::WebpLossy);
        assert_eq!(classify("a.webp", &webp(b"VP8L", 0)), PageSource::LosslessImage);
        assert_eq!(classify("a.webp", &webp(b"VP8X", 0x02)), PageSource::Animated);
        assert_eq!(classify("a.jxl", b"anything"), PageSource::Modern);
        assert_eq!(classify("a.png", b""), PageSource::Unknown);
    }

    #[test]
    fn an_extended_webp_is_judged_by_the_codec_chunk_inside_it() {
        let mut b = webp(b"VP8X", 0);
        b.extend(b"VP8L");
        b.extend([0, 0, 0, 0]);
        assert_eq!(classify("a.webp", &b), PageSource::LosslessImage);
    }

    #[test]
    fn a_lossless_source_is_never_given_a_lossy_candidate() {
        assert!(candidates(PageSource::LosslessImage, "png", 1.0).iter().all(|r| r.exact()));
        assert!(candidates(PageSource::JpegTight, "jpg", 1.0).iter().all(|r| r.exact()));
        assert!(candidates(PageSource::Animated, "webp", 1.0).is_empty());
        assert!(candidates(PageSource::Modern, "jxl", 1.0).is_empty());
    }

    #[test]
    fn the_smallest_wins_unless_an_exact_recipe_is_nearly_as_small() {
        let (t, m, v) =
            (Recipe::Transcode, Recipe::Encode { distance: 1.0, modular: true }, Recipe::Encode { distance: 1.0, modular: false });
        assert_eq!(pick(&[(t, 1000), (m, 500), (v, 700)]), Some(m));
        assert_eq!(pick(&[(t, 1040), (m, 1000), (v, 1100)]), Some(t), "exact within 5% wins");
        assert_eq!(pick(&[(t, 1060), (m, 1000)]), Some(m), "exact beyond 5% loses");
        assert_eq!(pick(&[]), None);
    }

    #[test]
    fn the_plan_groups_pages_by_kind_and_keeps_their_positions() {
        let p = plan_volume("v".into(), &[PageSource::JpegNormal, PageSource::LosslessImage, PageSource::JpegNormal]);
        assert_eq!(p.pages, 3);
        let j = p.groups.iter().find(|g| g.source == PageSource::JpegNormal).expect("jpeg group");
        assert_eq!(j.pages, vec![0, 2]);
    }
}
