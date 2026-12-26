//! Chapter starts suggested from the pages themselves, for volumes whose names say nothing. Nothing is applied: the
//! owner sees each suggestion with its reason, on the real pages.
//!
//! 1. A contents page near the front, read with tesseract: chapter, title, printed page. One offset maps printed pages
//!    to files, chosen so that the most entries land on a visual sign.
//! 2. The page after a blank one: chapters often end on a filler.
//! 3. A nearly empty page with its ink in a narrow band: a title page.

use crate::pages::{Volume, kind_of};
use crate::{PrepareError, invalid};
use serde::{Deserialize, Serialize};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// Pages are judged this small: enough for how much is white and which rows have ink.
const W: usize = 64;
const H: usize = 88;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Suggestion {
    pub index: usize,
    pub score: f32,
    pub reason: String,
}

/// One line of a contents page.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub num: Option<u32>,
    pub title: String,
    /// The page number printed in the book.
    pub printed: Option<u32>,
    /// The page it is, counted from 0; `None` outside the volume.
    pub index: Option<usize>,
    /// Whether that page also looks like a start.
    pub snapped: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Contents {
    /// The page it was read from.
    pub page: usize,
    /// Printed page − 1 + this = page index.
    pub offset: i64,
    pub entries: Vec<Entry>,
    /// Lines that looked like entries but made no sense, so a wrongly dropped chapter can be added by hand.
    pub rejected: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Analysis {
    pub suggestions: Vec<Suggestion>,
    pub blank: Vec<usize>,
    pub contents: Option<Contents>,
    /// Why there is no contents page.
    pub note: Option<String>,
}

/// Chapter, title, printed page.
type Line = (Option<u32>, String, u32);

/// Looks at every page of a volume: about half a second a page on a small machine.
pub fn analyse(v: &Volume, workers: usize) -> Result<Analysis, PrepareError> {
    let ids: Vec<String> = v.pages()?.into_iter().map(|p| p.id).collect();
    if ids.is_empty() {
        return invalid("this volume has no pages");
    }
    let classes = classes(v, &ids, workers);
    let mut found = visual_candidates(&classes);
    let (mut contents, mut note) = (None, None);
    if !crate::Tools::find().tesseract {
        note = Some("Contents pages cannot be read: tesseract is not installed.".to_owned());
    } else if let Some(c) = find_contents(v, &ids, &classes) {
        for i in c.entries.iter().filter_map(|e| e.index).filter(|i| *i > 0) {
            upsert_candidate(&mut found, i, 1.0, "listed in the contents");
        }
        contents = Some(c);
    } else {
        note = Some("No contents page was recognised among the first pages.".to_owned());
    }
    found.sort_by_key(|c| c.index);
    let suggestions = found.into_iter().map(|c| Suggestion { index: c.index, score: c.score, reason: c.reason }).collect();
    Ok(Analysis { suggestions, blank: (0..classes.len()).filter(|&i| classes[i].near_blank).collect(), contents, note })
}

/// Reads the page the owner says is the contents, and the next one (a list may go on there). `signs` are pages that
/// look like starts, from [`analyse`].
pub fn read_contents(v: &Volume, id: &str, signs: &[usize]) -> Result<Contents, PrepareError> {
    let ids: Vec<String> = v.pages()?.into_iter().map(|p| p.id).collect();
    let Some(page) = ids.iter().position(|x| x == id) else { return invalid("no such page") };
    let (mut lines, mut rejected) = parse_toc_lines_full(&read_text(v, id)?);
    if let Some((more, no)) = ids.get(page + 1).and_then(|next| read_text(v, next).ok()).map(|t| parse_toc_lines_full(&t)) {
        lines.extend(more);
        rejected.extend(no);
    }
    if lines.len() < 2 {
        return Ok(Contents { page, rejected, ..Contents::default() });
    }
    let (entries, offset, _) = map_toc_entries(lines, ids.len(), &|i| signs.contains(&i));
    Ok(Contents { page, offset, entries, rejected })
}

fn classes(v: &Volume, ids: &[String], workers: usize) -> Vec<PageClass> {
    let next = AtomicUsize::new(0);
    let out = Mutex::new(vec![PageClass::default(); ids.len()]);
    std::thread::scope(|s| {
        for _ in 0..workers.clamp(1, 8) {
            s.spawn(|| {
                while let Some((i, id)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|i| Some((i, ids.get(i)?))) {
                    // A page that cannot be read says nothing either way.
                    let greys = kind_of(id).and_then(|k| tankobon_files::greys(k, &v.read(id).ok()?, W as u32, H as u32).ok()?);
                    let c = classify(greys.map(|g| stats_from_gray(&g)).as_ref());
                    out.lock().unwrap_or_else(std::sync::PoisonError::into_inner)[i] = c;
                }
            });
        }
    });
    out.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Tries the emptier of the first pages, then the rest of them, until one reads as a list of chapters.
fn find_contents(v: &Volume, ids: &[String], classes: &[PageClass]) -> Option<Contents> {
    let mut order: Vec<usize> = (0..ids.len().min(10)).filter(|&i| classes[i].sparse).collect();
    order.extend((0..ids.len().min(8)).filter(|&i| !classes[i].sparse));
    for page in order {
        let Ok(text) = read_text(v, &ids[page]) else { continue };
        let (mut lines, mut rejected) = parse_toc_lines_full(&text);
        if lines.len() < 3 {
            continue;
        }
        if let Some((more, no)) = ids.get(page + 1).and_then(|n| read_text(v, n).ok()).map(|t| parse_toc_lines_full(&t))
            && more.len() >= 2
        {
            lines.extend(more);
            rejected.extend(no);
        }
        let sign = |i: usize| i < classes.len() && (classes[i].sparse || (i > 0 && classes[i - 1].near_blank && !classes[i].near_blank));
        let (entries, offset, _) = map_toc_entries(lines, ids.len(), &sign);
        return Some(Contents { page, offset, entries, rejected });
    }
    None
}

/// A page's text. Two layouts are tried and the one that reads as more entries is kept: a column of lines of different
/// sizes, and one even block.
fn read_text(v: &Volume, id: &str) -> Result<String, PrepareError> {
    let Some(kind) = kind_of(id) else { return invalid("not a page") };
    let Some(png) = tankobon_files::for_reading(kind, &v.read(id)?)? else { return invalid("this page's format cannot be read") };
    let read = |layout: &str| tesseract(&png, layout);
    let (a, b) = (read("6"), read("4"));
    match (a, b) {
        (Ok(a), Ok(b)) => Ok(if parse_toc_lines_full(&b).0.len() > parse_toc_lines_full(&a).0.len() { b } else { a }),
        (Ok(t), _) | (_, Ok(t)) => Ok(t),
        (Err(e), _) => Err(e),
    }
}

fn tesseract(png: &[u8], layout: &str) -> Result<String, PrepareError> {
    use std::io::{Read, Write};
    let no = |_| PrepareError::Tool("reading a contents page needs tesseract, which is not installed".into());
    let mut child = Command::new("tesseract")
        .args(["stdin", "stdout", "-l", "eng", "--psm", layout, "-c", "preserve_interword_spaces=1"])
        .env("OMP_THREAD_LIMIT", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(no)?;
    let (mut input, output) = (child.stdin.take(), child.stdout.take());
    let reader = std::thread::spawn(move || {
        let mut text = Vec::new();
        output.map(|mut o| o.read_to_end(&mut text));
        text
    });
    if let Some(mut i) = input.take() {
        // A tesseract that gave up closes its end; its exit says so.
        let _ = i.write_all(png);
    }
    let end = std::time::Instant::now() + Duration::from_secs(40);
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if std::time::Instant::now() > end {
            let _ = child.kill();
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let text = reader.join().unwrap_or_default();
    if status.success() {
        Ok(String::from_utf8_lossy(&text).into_owned())
    } else {
        Err(PrepareError::Tool("tesseract could not read the page".into()))
    }
}

struct PageStats {
    /// Fraction of near-white pixels (≥ 235).
    pub white: f32,
    /// Fraction of near-black pixels (≤ 20).
    pub black: f32,
    /// Fraction of rows that contain meaningful ink (> 6% non-white pixels).
    pub ink_rows: f32,
}

#[derive(Clone, Copy, Default)]
struct PageClass {
    /// ~Entirely white or ~entirely black: a filler/divider page.
    pub near_blank: bool,
    /// Mostly empty with the ink concentrated in a narrow band: title/ToC-style page.
    pub sparse: bool,
}

fn stats_from_gray(buf: &[u8]) -> PageStats {
    let (w, h) = (W, H);
    let n = (w * h).min(buf.len());
    if n == 0 || w == 0 {
        return PageStats { white: 1.0, black: 0.0, ink_rows: 0.0 };
    }
    let (mut white, mut black) = (0usize, 0usize);
    let rows = n / w;
    let mut ink_rows = 0usize;
    for r in 0..rows {
        let row = &buf[r * w..(r + 1) * w];
        let ink = row.iter().filter(|&&p| p < 235).count();
        if ink * 100 > w * 6 {
            ink_rows += 1;
        }
        white += row.iter().filter(|&&p| p >= 235).count();
        black += row.iter().filter(|&&p| p <= 20).count();
    }
    PageStats {
        white: white as f32 / n as f32,
        black: black as f32 / n as f32,
        ink_rows: if rows > 0 { ink_rows as f32 / rows as f32 } else { 0.0 },
    }
}

fn classify(s: Option<&PageStats>) -> PageClass {
    let Some(s) = s else { return PageClass::default() };
    // A title of a few words covers less than a page number's worth of the page, but fills some rows of it.
    let near_blank = s.black >= 0.985 || (s.white >= 0.985 && s.ink_rows < 0.015);
    // Title-style: mostly white, ink confined to ≤ 35% of the rows — but NOT effectively blank.
    let sparse = !near_blank && s.white >= 0.80 && s.ink_rows <= 0.35 && s.ink_rows > 0.0;
    PageClass { near_blank, sparse }
}

struct Candidate {
    pub index: usize,
    pub score: f32,
    pub reason: String,
}

fn visual_candidates(classes: &[PageClass]) -> Vec<Candidate> {
    let mut cands: Vec<Candidate> = Vec::new();
    for i in 1..classes.len() {
        let mut score = 0.0f32;
        let mut why: Vec<&str> = Vec::new();
        if classes[i - 1].near_blank && !classes[i].near_blank {
            score += 0.75;
            why.push("after a blank page");
        }
        if classes[i].sparse && !classes[i - 1].sparse {
            score += 0.6;
            why.push("looks like a title page");
        }
        if score > 0.0 {
            cands.push(Candidate { index: i, score: score.min(0.95), reason: why.join(", ") });
        }
    }
    // Two candidates closer than a plausible minimum chapter (4 pages): keep the stronger.
    let mut filtered: Vec<Candidate> = Vec::new();
    for c in cands {
        match filtered.last_mut() {
            Some(last) if c.index - last.index < 4 => {
                if c.score > last.score {
                    *last = c;
                }
            }
            _ => filtered.push(c),
        }
    }
    filtered
}

fn upsert_candidate(cands: &mut Vec<Candidate>, index: usize, score: f32, reason: &str) {
    // A ToC hit within one page of a visual candidate refines it to the ToC's exact index.
    if let Some(c) = cands.iter_mut().find(|c| c.index.abs_diff(index) <= 1) {
        c.index = index;
        c.score = c.score.max(score);
        if !c.reason.contains(reason) {
            c.reason = format!("{}, {}", c.reason, reason);
        }
    } else {
        cands.push(Candidate { index, score, reason: reason.to_string() });
    }
}

/// Fit ONE constant offset mapping a ToC's printed page numbers → file indices, choosing the
/// offset that lands the most entries on a visual signal (a sparse title-style page, or the
/// page right after a blank divider). Returns the mapped entries, the chosen offset, and how
/// many landed on a signal. Shared by the contents page found here ([`find_contents`]) and one the
/// owner pointed at ([`read_contents`]), so both map alike.
fn map_toc_entries(mut entries: Vec<Line>, n_pages: usize, is_signal: &dyn Fn(usize) -> bool) -> (Vec<Entry>, i64, usize) {
    entries.sort_by_key(|e| e.2);
    entries.dedup_by_key(|e| e.2);
    let (mut best_off, mut best_hits, mut best_inb) = (0i64, 0usize, 0usize);
    for off in 0..=12i64 {
        let (mut hits, mut inb) = (0usize, 0usize);
        for e in &entries {
            let idx = e.2 as i64 - 1 + off;
            if idx >= 0 && (idx as usize) < n_pages {
                inb += 1;
                // A page early still counts (a spread, a blank before the title), but never as much as exactly there.
                hits += if is_signal(idx as usize) { 2 } else { usize::from(is_signal((idx + 1) as usize)) };
            }
        }
        if hits > best_hits || (hits == best_hits && inb > best_inb) {
            (best_off, best_hits, best_inb) = (off, hits, inb);
        }
    }
    let mapped = entries
        .into_iter()
        .map(|(num, title, printed)| {
            let idx = printed as i64 - 1 + best_off;
            let index = (idx >= 0 && (idx as usize) < n_pages).then_some(idx as usize);
            let snapped = index.map(|i| is_signal(i) || is_signal(i + 1)).unwrap_or(false);
            Entry { num, title, printed: Some(printed), index, snapped }
        })
        .collect();
    (mapped, best_off, best_hits)
}

/// Parse ToC-shaped lines: `[Chapter|Ch.|Case|File|Episode|Story|Act|Part|#] [N] Title …… P`
/// (dot/underscore leaders tolerated; the trailing number is the printed page).
#[cfg(test)]
fn parse_toc_lines(text: &str) -> Vec<Line> {
    parse_toc_lines_full(text).0
}

/// [`parse_toc_lines`] plus the DROPPED page-numbered lines (shrapnel, out-of-order) — shown
/// in the UI so an OCR mishap can be corrected by hand instead of disappearing.
fn parse_toc_lines_full(text: &str) -> (Vec<Line>, Vec<String>) {
    let mut out = Vec::new();
    let mut rejected: Vec<String> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.len() < 4 || line.len() > 120 {
            continue;
        }
        // Trailing printed page number (allow OCR'd leaders/junk between title and number).
        let stripped = line.trim_end_matches(|c: char| !c.is_ascii_digit());
        let digits: String = stripped.chars().rev().take_while(|c| c.is_ascii_digit()).collect();
        let digits: String = digits.chars().rev().collect();
        if digits.is_empty() || digits.len() > 3 {
            continue;
        }
        let Ok(printed) = digits.parse::<u32>() else { continue };
        if printed == 0 || printed > 900 {
            continue;
        }
        let mut left = stripped[..stripped.len() - digits.len()].trim_end_matches(['.', '·', '•', '_', '-', '—', '–', ' ', '\t']).trim();
        // Strip leading OCR shrapnel BEFORE the real entry — cover-art bleed and dot leaders
        // read as "· , , ,", "< ", "|" etc. in front of "Kapitel 127". Keep letters, digits and
        // '#' (a legit chapter marker); drop everything else off the front.
        left = left.trim_start_matches(|c: char| !c.is_alphanumeric() && c != '#').trim();
        // Leading chapter marker + number (both optional — some ToCs list bare titles). The
        // keyword is matched NEAR the start (not only at index 0) so a stray noise word the OCR
        // hallucinated in front of it ("un Kapitel 124", "a Chapter 5") is skipped.
        let mut num = None;
        let lower = left.to_lowercase();
        let kws = [
            "chapter",
            "chapitre",
            "chap.",
            "chap",
            "ch.",
            "kapitel",
            "kap.",
            "capítulo",
            "capitulo",
            "capitolo",
            "episodio",
            "episode",
            "ep.",
            "story",
            "file",
            "case",
            "act",
            "part",
            "no.",
            "№",
        ];
        // Pick the keyword match nearest the start; on a tie prefer the LONGEST ("chapter"
        // over "chap") so we don't leave "ter" behind.
        let mut best: Option<(usize, usize)> = None; // (start pos, end pos)
        for kw in kws {
            if let Some(pos) = lower.find(kw) {
                let before_ok = pos == 0 || !lower.as_bytes()[pos - 1].is_ascii_alphanumeric();
                if pos <= 8 && before_ok {
                    let end = pos + kw.len();
                    if best.map(|(bp, be)| pos < bp || (pos == bp && end > be)).unwrap_or(true) {
                        best = Some((pos, end));
                    }
                }
            }
        }
        if let Some((_, end)) = best {
            left = left[end..].trim_start_matches(['.', ':', ' ']).trim();
        }
        // "Creative" chapter words the list can't enumerate (scanlators localize/invent them):
        // ONE leading alphabetic word directly followed by a number reads as <word> <num>.
        if !left.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            let wlen: usize = left.chars().take_while(|c| c.is_alphabetic()).map(|c| c.len_utf8()).sum();
            if wlen >= 2 {
                let rest = left[wlen..].trim_start_matches(['.', ':', ' ']);
                if rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                    left = rest;
                }
            }
        }
        let nd: String = left.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !nd.is_empty() && nd.len() <= 4 {
            num = nd.parse::<u32>().ok();
            left = left[nd.len()..].trim_start_matches(['.', ':', '-', '—', '–', ' ']).trim();
        }
        let title = left.trim().to_string();
        // A usable line names a chapter somehow: a number, or a real title.
        if num.is_none() && title.chars().filter(|c| c.is_alphabetic()).count() < 3 {
            continue;
        }
        // Numberless lines full of OCR shrapnel ("S YX £ | Kapitel" read off cover art) are
        // noise, not an unnumbered Epilogue/Afterword entry.
        if num.is_none() {
            let nonws = title.chars().filter(|c| !c.is_whitespace()).count();
            let alpha = title.chars().filter(|c| c.is_alphabetic()).count();
            let shrapnel = title.chars().any(|c| "|£$€¥§~^<>{}[]".contains(c));
            if shrapnel || (alpha as f32) < (nonws as f32) * 0.7 {
                rejected.push(line.to_string());
                continue;
            }
        }
        out.push((num, title, printed));
    }
    // A real ToC has increasing printed pages; drop out-of-order OCR noise.
    let mut last = 0u32;
    out.retain(|e: &Line| {
        let ok = e.2 > last;
        if ok {
            last = e.2;
        } else {
            rejected.push(format!("{} …… {}", e.1, e.2));
        }
        ok
    });
    (out, rejected)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray(fill: u8) -> Vec<u8> {
        vec![fill; W * H]
    }

    /// Every chapter opens on a title page after a blank one: the title page is the start, not the blank.
    #[test]
    fn the_offset_that_hits_exactly_beats_the_one_a_page_early() {
        let lines = (0..4).map(|i| (Some(i + 1), "T".to_owned(), 1 + i * 9)).collect();
        let (entries, offset, _) = map_toc_entries(lines, 39, &|i| i >= 3 && (i - 3) % 9 == 0);
        assert_eq!((offset, entries[1].index), (3, Some(12)));
    }

    #[test]
    fn blank_and_sparse_classification() {
        let white = stats_from_gray(&gray(255));
        assert!(classify(Some(&white)).near_blank);
        let black = stats_from_gray(&gray(0));
        assert!(classify(Some(&black)).near_blank);
        // Dense body page: half the pixels are ink spread over every row.
        let mut body = gray(255);
        for r in 0..H {
            for c in 0..W / 2 {
                body[r * W + c] = 40;
            }
        }
        let s = stats_from_gray(&body);
        let c = classify(Some(&s));
        assert!(!c.near_blank && !c.sparse);
        // Title-style: ink only in a 12-row band around the middle.
        let mut title = gray(255);
        for r in 40..52 {
            for c in 10..54 {
                title[r * W + c] = 30;
            }
        }
        let s = stats_from_gray(&title);
        let c = classify(Some(&s));
        assert!(!c.near_blank && c.sparse, "white={} ink_rows={}", s.white, s.ink_rows);
    }

    #[test]
    fn a_page_with_only_a_short_title_is_a_start_and_not_a_blank_page() {
        let mut title = gray(255);
        let mid = (H / 2) * W;
        for row in 0..H.div_ceil(30) {
            title[mid + row * W + W / 3..mid + row * W + W / 3 + W / 8].fill(0);
        }
        let class = |b: &[u8]| classify(Some(&stats_from_gray(b)));
        assert!(!class(&title).near_blank && class(&title).sparse);
        let full = gray(120);
        let found = visual_candidates(&[class(&full), class(&gray(255)), class(&title), class(&full), class(&full)]);
        assert_eq!(found.iter().map(|c| c.index).collect::<Vec<_>>(), [2]);
        // A page number alone is still a blank page.
        let mut number = gray(255);
        number[mid + W / 2..mid + W / 2 + 3].fill(0);
        assert!(class(&number).near_blank);
    }

    #[test]
    fn candidates_after_blank_and_title() {
        let body = PageClass { near_blank: false, sparse: false };
        let blank = PageClass { near_blank: true, sparse: false };
        let title = PageClass { near_blank: false, sparse: true };
        // pages: body body blank title body … body title body
        let classes = vec![body, body, blank, title, body, body, body, body, body, title, body];
        let c = visual_candidates(&classes);
        assert_eq!(c.iter().map(|x| x.index).collect::<Vec<_>>(), vec![3, 9]);
        assert!(c[0].reason.contains("blank page") && c[0].reason.contains("title page"));
        assert!(c[0].score > c[1].score);
    }

    #[test]
    fn close_candidates_keep_strongest() {
        let body = PageClass { near_blank: false, sparse: false };
        let blank = PageClass { near_blank: true, sparse: false };
        let title = PageClass { near_blank: false, sparse: true };
        // blank→page at 2 (0.75) then a bare title at 4 (0.6): 2 pages apart → keep index 2.
        let classes = vec![body, blank, body, body, title, body];
        let c = visual_candidates(&classes);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].index, 2);
    }

    #[test]
    fn toc_parsing_shapes() {
        let text = "\
CONTENTS\n\
Chapter 1: Herr Dr. Tenma ................. 5\n\
Chapter 2 Kill ............................ 29\n\
CASE 3 MURDER ............................. 55\n\
The Nameless Hero ______________________ 81\n\
banana\n\
17\n";
        let p = parse_toc_lines(text);
        assert_eq!(p.len(), 4);
        assert_eq!(p[0], (Some(1), "Herr Dr. Tenma".to_string(), 5));
        assert_eq!(p[1], (Some(2), "Kill".to_string(), 29));
        assert_eq!(p[2], (Some(3), "MURDER".to_string(), 55));
        assert_eq!(p[3], (None, "The Nameless Hero".to_string(), 81));
    }

    #[test]
    fn toc_noise_rejected() {
        // Decreasing / junk page numbers are OCR noise, not a contents list.
        let p = parse_toc_lines("Chapter 9 Foo .... 90\nChapter 2 Bar .... 30\nx\n");
        assert_eq!(p.len(), 1); // the out-of-order second line is dropped
        assert!(parse_toc_lines("no numbers here at all\n").is_empty());
    }

    #[test]
    fn toc_localized_and_creative_keywords() {
        // German "Kapitel" (in the list) and an invented word (generic word+number rule) both
        // yield the NUMBER + the clean title; cover-art shrapnel is dropped.
        let text = "\
S YX £ | Kapitel ..... 1\n\
Kapitel 1. Herr Dr. Tenma .......... 3\n\
Kapitel 2. Kill .................... 33\n\
Mordfall 6 The BKA Man ............. 137\n";
        let p = parse_toc_lines(text);
        assert_eq!(p.len(), 3);
        assert_eq!(p[0], (Some(1), "Herr Dr. Tenma".to_string(), 3));
        assert_eq!(p[1], (Some(2), "Kill".to_string(), 33));
        assert_eq!(p[2], (Some(6), "The BKA Man".to_string(), 137));
    }

    #[test]
    fn toc_leading_ocr_noise_before_keyword() {
        // Cover-art bleed / dot leaders in front of the real entry, and a hallucinated word
        // before the chapter keyword — both must still yield (number, clean title, page).
        let text = "\
· , , , Kapitel 127. Sad Reunion ....... 98\n\
un Kapitel 128. The Man Who Saw a Devil . 125\n\
< Chapter 129 Reading Group Memories .... 142\n";
        let p = parse_toc_lines(text);
        assert_eq!(p.len(), 3, "{p:?}");
        assert_eq!(p[0], (Some(127), "Sad Reunion".to_string(), 98));
        assert_eq!(p[1], (Some(128), "The Man Who Saw a Devil".to_string(), 125));
        assert_eq!(p[2], (Some(129), "Reading Group Memories".to_string(), 142));
    }
}
