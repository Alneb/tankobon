//! A whole job with the real `cjxl`. Skipped, saying so, where it is not installed (tools/check.sh reports that too).

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use tankobon_files::PageKind;
use tankobon_prepare::{Breaks, Conversion, JobOptions, PrepareError, Report, ScanOptions, Tools, run, scan};

#[derive(Default)]
struct Watch {
    lines: Mutex<Vec<String>>,
    steps: AtomicUsize,
    stop_after: Option<usize>,
}

impl Report for Watch {
    fn log(&self, line: &str) {
        self.lines.lock().expect("lines").push(line.to_owned());
    }
    fn progress(&self, _: u8, _: &str) {
        self.steps.fetch_add(1, Relaxed);
    }
    fn stopped(&self) -> bool {
        self.stop_after.is_some_and(|n| self.steps.load(Relaxed) >= n)
    }
}

/// A page of line art: different for every `n`, large enough that JPEG XL beats PNG.
fn png(n: u32) -> Vec<u8> {
    let img = image::GrayImage::from_fn(300, 420, |x, y| {
        image::Luma([if (x * x + y * (n + 3)) % 97 < 9 || (x + n).is_multiple_of(50) { 0 } else { 255 }])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).expect("png");
    out.into_inner()
}

fn volume(path: &Path, pages: u32) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).expect("create"));
    for i in 0..pages {
        z.start_file(format!("p{i:03}.png"), zip::write::SimpleFileOptions::default()).expect("start");
        z.write_all(&png(i)).expect("write");
    }
    z.finish().expect("finish");
}

fn names(dir: &Path) -> Vec<String> {
    let mut n: Vec<String> =
        std::fs::read_dir(dir).expect("dir").map(|e| e.expect("entry").file_name().to_string_lossy().into_owned()).collect();
    n.sort();
    n
}

#[test]
fn a_job_is_what_was_reviewed_and_picks_up_where_it_stopped() {
    if !Tools::find().cjxl {
        eprintln!("SKIPPED: no cjxl");
        return;
    }
    let d = tempfile::tempdir().expect("dir");
    let (src, library, work) = (d.path().join("raw/Rain"), d.path().join("library"), d.path().join("work"));
    std::fs::create_dir_all(&src).expect("src");
    std::fs::create_dir_all(&library).expect("library");
    volume(&src.join("Rain v01.cbz"), 6);
    volume(&src.join("Rain v02.cbz"), 3);
    let s = scan(&src, &ScanOptions::default()).expect("scan");
    assert_eq!((s.series.as_str(), s.volumes.len(), s.formats["png"]), ("Rain", 2, 9));

    let mut o = JobOptions {
        conversion: Conversion { effort: 3, ..Conversion::default() },
        titles: BTreeMap::from([("2".into(), "Two / 2".into()), ("0.5".into(), "Extras".into())]),
        ..JobOptions::default()
    };
    // The second volume's only chapter would be a second "1" only if volumes did not tell them apart.
    o.scan.breaks.insert("Rain v01".into(), Breaks { starts: vec![1, 3], first: Some(1), nums: vec![] });
    let first = Watch { stop_after: Some(5), ..Watch::default() };
    assert!(matches!(run(&src, &library, &work, &o, false, &first), Err(PrepareError::Stopped)));

    let w = Watch::default();
    let r = run(&src, &library, &work, &o, false, &w).expect("run");
    assert_eq!((r.chapters, r.kept, r.failed), (4, 0, 0));
    assert!(r.recipes["finished earlier"] >= 1, "{:?}", r.recipes);
    assert!(r.bytes_after < r.bytes_before);
    let out = library.join("Rain");
    let made = [
        "Chapter 000.5 (V01) - Extras.cbz",
        "Chapter 001 (V01).cbz",
        "Chapter 001 (V02).cbz",
        "Chapter 002 (V01) - Two _ 2.cbz",
        "cover.jpg",
    ];
    assert_eq!(names(&out), made);
    assert_eq!(names(&src), ["Rain v01.cbz", "Rain v02.cbz"], "the source is as it was");
    assert!(names(&work).is_empty(), "{:?}", names(&work));

    // Every page is there, in order, and pixel for pixel what it was.
    let mut z = zip::ZipArchive::new(std::fs::File::open(out.join(made[3])).expect("open")).expect("zip");
    assert_eq!(z.file_names().collect::<Vec<_>>(), ["001.jxl", "002.jxl", "003.jxl", "ComicInfo.xml"]);
    let mut page = Vec::new();
    std::io::copy(&mut z.by_name("001.jxl").expect("page"), &mut page).expect("read");
    let back = tankobon_files::to_png(PageKind::Jxl, &page).expect("decode").expect("png");
    let grey = |b: &[u8]| image::load_from_memory(b).expect("image").into_luma8();
    assert!(grey(&back) == grey(&png(3)));
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut z.by_name("ComicInfo.xml").expect("info"), &mut xml).expect("xml");
    assert!(xml.contains("<Number>2</Number>") && xml.contains("<Title>Two / 2</Title>") && xml.contains("<Volume>1</Volume>"), "{xml}");

    // Again: all kept. Again from scratch under another title: made anew, the old file gone.
    assert_eq!(run(&src, &library, &work, &o, false, &w).expect("again").kept, 4);
    o.titles.insert("2".into(), "Second".into());
    assert_eq!(run(&src, &library, &work, &o, true, &w).expect("from scratch").kept, 0);
    assert!(names(&out).contains(&"Chapter 002 (V01) - Second.cbz".to_owned()) && names(&out).len() == 5, "{:?}", names(&out));
}

#[test]
fn jobs_that_would_lose_or_mix_up_chapters_are_refused() {
    let d = tempfile::tempdir().expect("dir");
    let (src, library) = (d.path().join("raw"), d.path().join("library"));
    std::fs::create_dir_all(&src).expect("src");
    for n in ["Rain a.cbz", "Rain b.cbz"] {
        volume(&src.join(n), 2);
    }
    let why = |o: &JobOptions, library: &Path| o.check(&src, library).expect_err("refused").to_string();
    let mut o = JobOptions { scan: ScanOptions { series: Some("Rain".into()), ..ScanOptions::default() }, ..JobOptions::default() };
    assert!(why(&o, &library).contains("two chapters would be chapter 1"), "{}", why(&o, &library));
    o.exclude.insert("Rain a".into(), vec!["1".into()]);
    assert_eq!(o.check(&src, &library).expect("one left"), library.join("Rain"));
    assert!(why(&o, &src).contains("in the source"));
    o.exclude.insert("Rain b".into(), vec!["1".into()]);
    assert!(why(&o, &library).contains("left out"));
    std::fs::create_dir_all(library.join("Rain")).expect("series");
    std::fs::write(library.join("Rain/series.json"), r#"{"title":"Rain","source":"5","url":"/rain"}"#).expect("json");
    o.exclude.clear();
    assert!(why(&o, &library).contains("downloaded from a source"));
}
