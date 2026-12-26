//! Downloading chapters of online series into the library (`docs/private/IDEAS.md`, Downloads; Mihon's rules):
//! - The queue is in the index ([`tankobon_store::Store::enqueue`]); this keeps what is downloading right now.
//! - Up to [`SOURCES_AT_ONCE`] sources at once, one chapter at a time per source (sources are polite to their sites).
//! - A page is tried [`RETRIES`] more times, 2, 4 then 8 s apart; the first failure lists the pages again (image
//!   addresses expire). A chapter whose page fails for good is marked failed and frees its place.
//! - Pages land in a dotted `.<file>_tmp/` folder (kept on pause or failure, so the next try resumes), then are
//!   streamed into the CBZ, which is renamed into place. A page already fetched for reading online is not fetched
//!   again.
//! - Nothing starts below [`MIN_FREE`] of free space.
//!
//! Progress goes to the web UI as server-sent events (`GET /api/events`, [`crate::events`]).

use crate::api::{ApiError, ApiResult, not_found, now, with_store};
use crate::sources::internal;
use crate::{AppState, online};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tankobon_bridge::FetchedImage;
use tankobon_core::{ChapterNumber, ComicInfo, comicinfo::date_of};
use tankobon_files::{PageKind, SeriesMeta};
use tankobon_store::{DownloadJob, Which};
use tokio::sync::Notify;

pub const SOURCES_AT_ONCE: usize = 5;
const RETRIES: u32 = 3;
const MIN_FREE: u64 = 200 << 20;

/// One chapter being downloaded.
struct Running {
    source: i64,
    done: AtomicUsize,
    total: AtomicUsize,
    /// Set when it is taken out of the queue (its pages are thrown away) or the queue is paused (they are kept).
    stop: AtomicBool,
}

/// The downloader's live state, shared by the task that runs the queue and the handlers.
#[derive(Default)]
pub struct Downloads {
    wake: Notify,
    paused: AtomicBool,
    running: Mutex<HashMap<i64, Arc<Running>>>,
    events: Arc<crate::events::Events>,
}

#[derive(Serialize)]
struct Progress {
    chapter_id: i64,
    done: usize,
    total: usize,
}

impl Downloads {
    pub fn new(events: Arc<crate::events::Events>) -> Self {
        Downloads { events, ..Downloads::default() }
    }

    pub(crate) fn wake(&self) {
        self.changed();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<i64, Arc<Running>>> {
        self.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn progress(&self) -> Vec<Progress> {
        let mut v: Vec<Progress> = self
            .lock()
            .iter()
            .map(|(id, r)| Progress { chapter_id: *id, done: r.done.load(Ordering::Relaxed), total: r.total.load(Ordering::Relaxed) })
            .collect();
        v.sort_by_key(|p| p.chapter_id);
        v
    }

    /// Tells the web UI: `queue` (the list changed: fetch it again) or `progress` (pages done).
    fn send(&self, kind: &str) {
        let body = if kind == "progress" {
            json!({ "running": self.progress() })
        } else {
            json!({ "paused": self.paused.load(Ordering::Relaxed) })
        };
        self.events.send(kind, &body);
    }

    pub(crate) fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub(crate) fn changed(&self) {
        self.send("queue");
        self.wake.notify_one();
    }
}

/// Runs the queue for as long as the server runs.
pub fn start(st: AppState) {
    tokio::spawn(async move {
        loop {
            if !st.downloads.paused.load(Ordering::Relaxed) {
                fill(&st).await;
            }
            // Woken when the queue changes or a chapter ends; the timeout picks up anything missed.
            let _ = tokio::time::timeout(Duration::from_secs(60), st.downloads.wake.notified()).await;
        }
    });
}

/// Starts the first queued chapter of each source that is not busy, up to [`SOURCES_AT_ONCE`].
async fn fill(st: &AppState) {
    let Ok(heads) = with_store(st, |s| s.queue_heads()).await else { return };
    for (chapter, source) in heads {
        let r = {
            let mut running = st.downloads.lock();
            if running.len() >= SOURCES_AT_ONCE || running.values().any(|r| r.source == source) {
                continue;
            }
            let r = Arc::new(Running { source, done: AtomicUsize::new(0), total: AtomicUsize::new(0), stop: AtomicBool::new(false) });
            running.insert(chapter, r.clone());
            r
        };
        let st = st.clone();
        tokio::spawn(async move {
            st.downloads.send("queue");
            let out = download(&st, chapter, &r).await;
            st.downloads.lock().remove(&chapter);
            if !r.stop.load(Ordering::Relaxed) {
                let res = match out {
                    Ok(()) => Ok(()),
                    Err(e) => {
                        let msg = e.1;
                        with_store(&st, move |s| s.download_failed(chapter, &msg)).await
                    }
                };
                if let Err(e) = res {
                    eprintln!("download {chapter}: {}", e.1);
                }
            }
            st.downloads.changed();
        });
    }
}

/// Where a series' downloads go: its folder (made, and claimed with a `series.json`, on its first download).
async fn series_dir(st: &AppState, job: &DownloadJob) -> ApiResult<String> {
    if let Some(d) = &job.dir
        && st.library.join(d).is_dir()
    {
        return Ok(d.clone());
    }
    let root = st.library.clone();
    let job2 = job.clone();
    let dir = tokio::task::spawn_blocking(move || {
        tankobon_files::pick_series_dir(&root, &job2.series_title, job2.source, &job2.series_url, &job2.source_name)
    })
    .await
    .map_err(internal)?;
    std::fs::create_dir_all(st.library.join(&dir)).map_err(internal)?;
    write_series_json(st, job.series_id, &dir).await?;
    Ok(dir)
}

#[cfg(test)]
pub(crate) async fn rewrite_series_json(st: &AppState, series_id: i64, dir: &str) -> ApiResult<()> {
    write_series_json(st, series_id, dir).await
}

/// Writes a downloaded series' `series.json`: what its source said, where it is, which file is which chapter.
async fn write_series_json(st: &AppState, series_id: i64, dir: &str) -> ApiResult<()> {
    let (detail, map) = with_store(st, move |s| Ok((s.series(series_id)?, s.downloaded_map(series_id)?))).await?;
    let d = detail.ok_or_else(|| not_found("series"))?;
    let meta = SeriesMeta {
        title: Some(d.title),
        author: d.author,
        artist: d.artist,
        description: d.description,
        genres: d.genres,
        status: Some(d.status),
        source: Some(d.source.to_string()),
        url: Some(d.url),
        chapters: map,
    };
    let path = st.library.join(dir);
    tokio::task::spawn_blocking(move || tankobon_files::write_series_json(&path, &meta)).await.map_err(internal)?.map_err(internal)
}

fn comic_info(job: &DownloadJob, pages: usize) -> String {
    ComicInfo {
        series: job.series_title.clone(),
        title: Some(job.chapter_name.clone()),
        number: job.number.and_then(ChapterNumber::from_f64),
        volume: job.volume.filter(|v| *v >= 0.0 && v.fract() == 0.0).map(|v| v as u32),
        page_count: Some(pages as u32),
        writer: job.author.clone(),
        penciller: job.artist.clone(),
        translator: job.scanlator.clone(),
        summary: job.description.clone(),
        genre: job.genres.split(',').map(str::trim).filter(|g| !g.is_empty()).map(str::to_owned).collect(),
        language_iso: Some(job.lang.clone()).filter(|l| !l.is_empty() && l != "all"),
        date: job.uploaded_at.map(date_of),
        right_to_left: false,
        web: None,
    }
    .to_xml()
}

/// Moves the sidecar's temp file to `to` (a copy when they are on different file systems).
fn take(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to)?;
    let _ = std::fs::remove_file(from);
    Ok(())
}

/// Downloads one chapter into its series' folder.
async fn download(st: &AppState, chapter: i64, r: &Running) -> ApiResult<()> {
    let job = with_store(st, move |s| s.download_job(chapter)).await?.ok_or_else(|| not_found("chapter"))?;
    if tankobon_files::free_bytes(&st.library).is_some_and(|b| b < MIN_FREE) {
        return Err(ApiError(StatusCode::INSUFFICIENT_STORAGE, "Less than 200 MB free in the library: downloads wait.".into()));
    }
    let (_, source, mut pages) = online::page_list(st, chapter, false).await?;
    r.total.store(pages.len(), Ordering::Relaxed);
    let dir = series_dir(st, &job).await?;
    let file = tankobon_files::chapter_file_name(&job.chapter_name, job.scanlator.as_deref(), &job.chapter_url);
    let tmp = tankobon_files::dotted(&st.library.join(&dir).join(&file), "_tmp");
    std::fs::create_dir_all(&tmp).map_err(internal)?;
    let (_, ext) = online::source_ext(st, source).await?;
    let mut listed_again = false;
    let mut files: Vec<PathBuf> = Vec::with_capacity(pages.len());
    for n in 0..pages.len() {
        if r.stop.load(Ordering::Relaxed) {
            if !st.downloads.paused.load(Ordering::Relaxed) {
                let _ = std::fs::remove_dir_all(&tmp);
            }
            return Ok(());
        }
        let dest = tmp.join(format!("{n:04}"));
        let have = std::fs::metadata(&dest).is_ok_and(|m| m.len() > 0);
        if !have {
            // Read online already: the page is in the cache.
            let cached = st.online.path_for_key(&online::page_key(chapter, n, &pages[n]));
            match st.online.get(&cached).filter(|b| PageKind::sniff(b).is_some()) {
                Some(bytes) => tankobon_files::write_atomic(&dest, &bytes).map_err(internal)?,
                None => {
                    let mut tries = 0;
                    loop {
                        let res: Result<FetchedImage, _> =
                            st.bridge.call("image", json!({ "ext": ext, "source": source, "page": pages[n] })).await;
                        let err = match res {
                            Ok(img) => {
                                let src = PathBuf::from(&img.path);
                                let ok = std::fs::File::open(&src)
                                    .and_then(|mut f| {
                                        let mut head = [0u8; 16];
                                        let k = std::io::Read::read(&mut f, &mut head)?;
                                        Ok(PageKind::sniff(&head[..k]).is_some())
                                    })
                                    .unwrap_or(false);
                                if ok {
                                    take(&src, &dest).map_err(internal)?;
                                    break;
                                }
                                let _ = std::fs::remove_file(&src);
                                "the source sent something that is not an image".to_owned()
                            }
                            Err(e) => e.to_string(),
                        };
                        if tries == RETRIES {
                            return Err(ApiError(StatusCode::BAD_GATEWAY, format!("Page {}: {err}", n + 1)));
                        }
                        if !listed_again {
                            listed_again = true;
                            if let Ok((_, _, fresh)) = online::page_list(st, chapter, true).await
                                && fresh.len() == pages.len()
                            {
                                pages = fresh;
                            }
                        }
                        tokio::time::sleep(Duration::from_secs(2 << tries)).await;
                        tries += 1;
                    }
                }
            }
        }
        files.push(dest);
        r.done.store(n + 1, Ordering::Relaxed);
        st.downloads.send("progress");
    }
    let info = comic_info(&job, files.len());
    let (folder, f2, t2) = (st.library.join(&dir), file.clone(), tmp.clone());
    tokio::task::spawn_blocking(move || {
        tankobon_files::write_cbz(&folder, &f2, &files, &info)?;
        std::fs::remove_dir_all(&t2)
    })
    .await
    .map_err(internal)?
    .map_err(internal)?;
    let (d2, f3, count) = (dir.clone(), file, r.total.load(Ordering::Relaxed));
    with_store(st, move |s| s.download_done(chapter, &d2, &f3, count)).await?;
    write_series_json(st, job.series_id, &dir).await?;
    save_cover(st, job.series_id, &dir).await;
    Ok(())
}

/// Keeps the series' cover in its folder (once), so the folder stands on its own.
async fn save_cover(st: &AppState, series_id: i64, dir: &str) {
    let folder = st.library.join(dir);
    let has = std::fs::read_dir(&folder)
        .map(|it| it.filter_map(Result::ok).any(|e| e.file_name().to_str().is_some_and(|n| n.to_ascii_lowercase().starts_with("cover."))))
        .unwrap_or(true);
    if has {
        return;
    }
    if let Ok((_, bytes)) = online::cover(st, series_id, 800).await
        && let Some(kind) = PageKind::sniff(&bytes)
    {
        let _ = tankobon_files::write_atomic(&folder.join(format!("cover.{}", kind.ext())), &bytes);
    }
}

// ---- Handlers ---------------------------------------------------------------------------------------------------

#[derive(Serialize)]
pub(crate) struct Item {
    #[serde(flatten)]
    pub(crate) item: tankobon_store::QueueItem,
    /// Pages done and in all, while it downloads.
    pub(crate) done: Option<usize>,
    pub(crate) total: Option<usize>,
}

/// The queue in order, what is downloading marked as such.
pub(crate) async fn items(st: &AppState) -> ApiResult<Vec<Item>> {
    let items = with_store(st, |s| s.queue()).await?;
    let running: HashMap<i64, (usize, usize)> = st.downloads.progress().into_iter().map(|p| (p.chapter_id, (p.done, p.total))).collect();
    Ok(items
        .into_iter()
        .map(|mut item| {
            let p = running.get(&item.chapter_id).copied();
            if p.is_some() {
                item.state = "downloading".into();
            }
            Item { item, done: p.map(|p| p.0), total: p.map(|p| p.1) }
        })
        .collect())
}

/// `GET /api/downloads`.
pub async fn list(State(st): State<AppState>) -> ApiResult<Json<Value>> {
    Ok(Json(json!({ "paused": st.downloads.is_paused(), "items": items(&st).await? })))
}

#[derive(Deserialize)]
pub struct Enqueue {
    #[serde(default)]
    chapters: Vec<i64>,
    series: Option<i64>,
    /// With `series`: "all" or "unread" (the default).
    which: Option<String>,
}

/// `POST /api/downloads`: queues chapters, or a series' (unread) chapters.
pub async fn enqueue(State(st): State<AppState>, Json(b): Json<Enqueue>) -> ApiResult<Json<Value>> {
    if b.chapters.len() > 10_000 {
        return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, "too many chapters at once".into()));
    }
    let which = if b.which.as_deref() == Some("all") { Which::All } else { Which::Unread };
    let n = with_store(&st, move |s| {
        let mut n = s.enqueue(&b.chapters, now())?;
        if let Some(id) = b.series {
            n += s.enqueue_series(id, which, now())?;
        }
        Ok(n)
    })
    .await?;
    st.downloads.changed();
    Ok(Json(json!({ "queued": n })))
}

#[derive(Deserialize)]
pub struct Dequeue {
    /// None: every chapter that failed.
    pub(crate) chapters: Option<Vec<i64>>,
}

/// `DELETE /api/downloads`: takes chapters out of the queue (stopping them if they are downloading).
pub async fn dequeue(State(st): State<AppState>, Json(b): Json<Dequeue>) -> ApiResult<Json<Value>> {
    if let Some(ids) = &b.chapters {
        let running = st.downloads.lock();
        for id in ids {
            if let Some(r) = running.get(id) {
                r.stop.store(true, Ordering::Relaxed);
            }
        }
    }
    let n = with_store(&st, move |s| s.dequeue(b.chapters.as_deref())).await?;
    st.downloads.changed();
    Ok(Json(json!({ "removed": n })))
}

#[derive(Deserialize)]
pub struct Move {
    chapter: i64,
    #[serde(default)]
    series: bool,
    top: bool,
}

/// `POST /api/downloads/move`: a chapter, or its whole series, to the top or the bottom.
pub async fn move_item(State(st): State<AppState>, Json(b): Json<Move>) -> ApiResult<StatusCode> {
    let ok = with_store(&st, move |s| s.move_download(b.chapter, b.series, b.top)).await?;
    if !ok {
        return Err(not_found("download"));
    }
    st.downloads.changed();
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Pause {
    pub(crate) paused: bool,
}

/// `POST /api/downloads/pause`: pausing stops what is downloading at once (its pages are kept for later).
pub async fn pause(State(st): State<AppState>, Json(b): Json<Pause>) -> StatusCode {
    st.downloads.paused.store(b.paused, Ordering::Relaxed);
    if b.paused {
        for r in st.downloads.lock().values() {
            r.stop.store(true, Ordering::Relaxed);
        }
    }
    st.downloads.changed();
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
pub struct Files {
    pub(crate) chapters: Vec<i64>,
}

/// `DELETE /api/downloads/files`: deletes downloaded chapters' files (they can still be read online).
pub async fn delete_files(State(st): State<AppState>, Json(b): Json<Files>) -> ApiResult<Json<Value>> {
    let deleted = remove_files(&st, b.chapters).await?;
    Ok(Json(json!({ "deleted": deleted })))
}

/// Deletes downloaded chapters' files; they become online chapters again. Answers how many.
pub(crate) async fn remove_files(st: &AppState, chapters: Vec<i64>) -> ApiResult<usize> {
    let files = with_store(st, move |s| s.downloaded_files(&chapters)).await?;
    let root = st.library.clone();
    let mut gone = Vec::new();
    let mut series = Vec::new();
    for f in &files {
        let p = root.join(&f.dir).join(&f.file);
        match std::fs::remove_file(&p) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(internal(e)),
        }
        gone.push(f.chapter_id);
        if !series.iter().any(|(id, _): &(i64, String)| *id == f.series_id) {
            series.push((f.series_id, f.dir.clone()));
        }
    }
    let n = gone.len();
    with_store(st, move |s| s.forget_files(&gone)).await?;
    for (id, dir) in series {
        write_series_json(st, id, &dir).await?;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comic_info_of_a_job() {
        let job = DownloadJob {
            chapter_id: 1,
            series_id: 1,
            source: 7,
            source_name: "MangaDex".into(),
            lang: "en".into(),
            series_url: "/m".into(),
            series_title: "Blue Box".into(),
            author: Some("Miura".into()),
            artist: None,
            description: None,
            genres: "Romance, Sports".into(),
            status: "ongoing".into(),
            dir: None,
            chapter_url: "/c".into(),
            chapter_name: "Ch. 12.5".into(),
            number: Some(12.5),
            volume: Some(2.0),
            scanlator: Some("G".into()),
            uploaded_at: Some(1_700_000_000),
        };
        let x = comic_info(&job, 20);
        for want in [
            "<Number>12.5</Number>",
            "<Volume>2</Volume>",
            "<Genre>Romance, Sports</Genre>",
            "<LanguageISO>en</LanguageISO>",
            "<Translator>G</Translator>",
            "<Year>2023</Year>",
            "<PageCount>20</PageCount>",
        ] {
            assert!(x.contains(want), "{want} in {x}");
        }
    }
}
