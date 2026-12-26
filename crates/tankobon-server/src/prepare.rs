//! Prepare: volumes as they were obtained, made into the library's chapters (docs/PREPARE.md). The work itself is
//! `tankobon-prepare`; here are its requests, its queue (one job at a time) and what it looks up online.
//!
//! Every path a request names is under the raw folder (`--raw`), which is only read.

use crate::AppState;
use crate::api::{ApiError, ApiResult, not_found, now, with_store};
use crate::sources::internal;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::{Component, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tankobon_files::{DecodeCache, PageKind};
use tankobon_prepare::analysis::{Analysis, analyse, read_contents};
use tankobon_prepare::pages::{Volume, is_archive, kind_of};
use tankobon_prepare::titles::{Found, from_text, lookup};
use tankobon_prepare::{ChapterKey, JobOptions, PrepareError, Report, ScanOptions, Tools};
use tankobon_store::{PrepareJob, PrepareState};

pub struct Prepare {
    raw: Option<PathBuf>,
    /// Half-done work, a log per job.
    work: PathBuf,
    /// Pages as small pictures.
    pages: Arc<DecodeCache>,
    running: Mutex<Option<Running>>,
    wake: tokio::sync::Notify,
    /// By volume: `None` while it is being looked at.
    analyses: Mutex<HashMap<String, Option<Result<Analysis, String>>>>,
    /// One volume is looked at at a time: it takes every page's pixels.
    analysing: Arc<tokio::sync::Semaphore>,
    lookups: crate::lookups::Lookups,
}

struct Running {
    id: i64,
    percent: u8,
    phase: String,
    stop: Arc<AtomicBool>,
}

impl Prepare {
    pub fn new(raw: Option<PathBuf>, work: PathBuf) -> Self {
        Prepare {
            raw: raw.map(|r| std::fs::canonicalize(&r).unwrap_or(r)),
            pages: Arc::new(DecodeCache::new(work.join("pages"), 128 << 20)),
            work,
            running: Mutex::default(),
            wake: tokio::sync::Notify::new(),
            analyses: Mutex::default(),
            analysing: Arc::new(tokio::sync::Semaphore::new(1)),
            lookups: Default::default(),
        }
    }

    fn root(&self) -> ApiResult<&PathBuf> {
        self.raw.as_ref().ok_or_else(|| ApiError(StatusCode::SERVICE_UNAVAILABLE, "Prepare is not set up on this server (--raw).".into()))
    }

    /// A path under the raw folder, never outside it, not even through a link.
    fn path(&self, rel: &str) -> ApiResult<PathBuf> {
        let root = self.root()?;
        let rel = std::path::Path::new(rel);
        if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
            return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, "not a path under the raw folder".into()));
        }
        let p = std::fs::canonicalize(root.join(rel)).map_err(|_| not_found("folder or file"))?;
        if p.starts_with(root) { Ok(p) } else { Err(not_found("folder or file")) }
    }

    fn now_running(&self) -> MutexGuard<'_, Option<Running>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Asks job `id` to stop, if it is the one running.
    fn stop(&self, id: i64) -> bool {
        match &*self.now_running() {
            Some(r) if r.id == id => {
                r.stop.store(true, Relaxed);
                true
            }
            _ => false,
        }
    }

    fn job_dir(&self, id: i64) -> PathBuf {
        self.work.join(format!("job-{id}"))
    }

    fn job_log(&self, id: i64) -> PathBuf {
        self.work.join(format!("job-{id}.log"))
    }
}

impl From<PrepareError> for ApiError {
    fn from(e: PrepareError) -> Self {
        let status = match &e {
            PrepareError::Invalid(_) | PrepareError::Tool(_) | PrepareError::Zip(_) => StatusCode::UNPROCESSABLE_ENTITY,
            PrepareError::Io(_) | PrepareError::Files(_) | PrepareError::Stopped => StatusCode::INTERNAL_SERVER_ERROR,
        };
        ApiError(status, e.to_string())
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> ApiResult<T> + Send + 'static) -> ApiResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(internal)?
}

// The queue --------------------------------------------------------------------------------------------------------

/// `GET /api/prepare`: whether it is set up, which outside programs are here, and the queue.
pub async fn overview(State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let jobs = with_store(&st, |s| s.prepare_jobs()).await?;
    let running = st.prepare.now_running();
    let jobs: Vec<Value> = jobs
        .iter()
        .map(|j| {
            let mut v = json!(j);
            // The result is JSON when it went well.
            if let Some(o) = j.result.as_deref().and_then(|r| serde_json::from_str::<Value>(r).ok()).filter(Value::is_object) {
                v["result"] = Value::Null;
                v["outcome"] = o;
            }
            if let Some(r) = running.as_ref().filter(|r| r.id == j.id) {
                (v["percent"], v["phase"], v["stopping"]) = (json!(r.percent), json!(r.phase), json!(r.stop.load(Relaxed)));
            }
            v
        })
        .collect();
    let cpus = std::thread::available_parallelism().map_or(1, usize::from);
    Ok(Json(json!({ "ready": st.prepare.raw.is_some(), "tools": Tools::find(), "cpus": cpus, "jobs": jobs })))
}

#[derive(Deserialize)]
pub struct NewJob {
    path: String,
    options: JobOptions,
}

/// `POST /api/prepare/jobs`: queues what was reviewed.
pub async fn add(State(st): State<AppState>, Json(r): Json<NewJob>) -> ApiResult<Response> {
    if !Tools::find().cjxl {
        return Err(ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Converting pages needs cjxl, which is not installed on this server.".into(),
        ));
    }
    let src = st.prepare.path(&r.path)?;
    let library = st.library.clone();
    let NewJob { path, mut options } = r;
    let options = blocking(move || {
        options.check(&src, &library)?;
        // What the review showed is what runs, whatever the name is read as later.
        options.scan.series = Some(tankobon_prepare::scan(&src, &options.scan)?.series);
        Ok(options)
    })
    .await?;
    let series = options.scan.series.clone().unwrap_or_default();
    let json = serde_json::to_string(&options).map_err(internal)?;
    let id = with_store(&st, move |s| {
        let id = s.add_prepare_job(&path, &series, &json, now())?;
        s.remember_titles(&series, &options.titles)?;
        Ok(id)
    })
    .await?;
    changed(&st);
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

/// `GET /api/prepare/jobs/{id}/options`: what a job was asked, to change it and queue it again.
pub async fn options(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let j = with_store(&st, move |s| s.prepare_job(id)).await?.ok_or_else(|| not_found("job"))?;
    Ok(Json(json!({ "path": j.path, "options": serde_json::from_str::<Value>(&j.options).map_err(internal)? })))
}

/// Tells the queue and the open screens.
fn changed(st: &AppState) {
    st.events.send("prepare-jobs", &json!({}));
    st.prepare.wake.notify_one();
}

pub async fn pause(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    // Waiting first: a job that starts in between is then found running.
    if !with_store(&st, move |s| s.hold_prepare_job(id)).await? && !st.prepare.stop(id) {
        return Err(ApiError(StatusCode::CONFLICT, "it is not running or waiting".into()));
    }
    changed(&st);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn resume(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    requeue(&st, id, false).await
}

/// From scratch: finished pages are thrown away and chapters already in the library are made again.
pub async fn restart(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    requeue(&st, id, true).await
}

async fn requeue(st: &AppState, id: i64, again: bool) -> ApiResult<StatusCode> {
    let dir = st.prepare.job_dir(id);
    let ok = with_store(st, move |s| {
        // Within the store's lock, so the job cannot start on a folder that is being emptied.
        let ok = s.requeue_prepare_job(id, again)?;
        if ok && again {
            let _ = std::fs::remove_dir_all(dir);
        }
        Ok(ok)
    })
    .await?;
    if !ok {
        return Err(ApiError(StatusCode::CONFLICT, "it is running or waiting already".into()));
    }
    changed(st);
    Ok(StatusCode::NO_CONTENT)
}

/// Takes a job off the list. A running one stops first; chapters it finished stay in the library.
pub async fn remove(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    if !with_store(&st, move |s| s.delete_prepare_job(id)).await? {
        return Err(not_found("job"));
    }
    // A running job's folder goes when it has stopped (`work`).
    if !st.prepare.stop(id) {
        clean(&st.prepare, id);
    }
    changed(&st);
    Ok(StatusCode::NO_CONTENT)
}

fn clean(p: &Prepare, id: i64) {
    let _ = std::fs::remove_dir_all(p.job_dir(id));
    let _ = std::fs::remove_file(p.job_log(id));
}

/// The end of a job's log.
pub async fn log(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    const SHOWN: usize = 64 << 10;
    let b = std::fs::read(st.prepare.job_log(id)).unwrap_or_default();
    Ok(Json(json!({ "log": String::from_utf8_lossy(&b[b.len().saturating_sub(SHOWN)..]) })))
}

/// How a running job is followed: a line in its log, its progress to the open screens.
struct Follow {
    st: AppState,
    id: i64,
    stop: Arc<AtomicBool>,
    log: Mutex<std::fs::File>,
    told: Mutex<Instant>,
}

impl Report for Follow {
    fn log(&self, line: &str) {
        let mut f = self.log.lock().unwrap_or_else(PoisonError::into_inner);
        // A log that cannot be written must not end hours of work.
        let _ = writeln!(f, "{line}");
    }

    fn progress(&self, percent: u8, phase: &str) {
        if let Some(r) = self.st.prepare.now_running().as_mut().filter(|r| r.id == self.id) {
            (r.percent, r.phase) = (percent, phase.to_owned());
        }
        let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
        if told.elapsed() >= Duration::from_millis(500) {
            *told = Instant::now();
            self.st.events.send("prepare", &json!({ "id": self.id, "percent": percent, "phase": phase }));
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }
}

/// Runs the queue for as long as the server runs.
pub fn start(st: AppState) {
    if st.prepare.raw.is_none() {
        return;
    }
    tokio::spawn(async move {
        if let Err(e) = with_store(&st, |s| s.pause_interrupted_prepare_jobs()).await {
            eprintln!("prepare: {}", e.1);
        }
        loop {
            match with_store(&st, |s| s.next_prepare_job()).await {
                Ok(Some(job)) => work(&st, job).await,
                Ok(None) => st.prepare.wake.notified().await,
                Err(e) => {
                    eprintln!("prepare: {}", e.1);
                    tokio::time::sleep(Duration::from_secs(60)).await;
                }
            }
        }
    });
}

async fn work(st: &AppState, job: PrepareJob) {
    let id = job.id;
    let stop = Arc::new(AtomicBool::new(false));
    *st.prepare.now_running() = Some(Running { id, percent: 0, phase: "starting".into(), stop: stop.clone() });
    // Deleted between being taken and being known as running.
    let there = with_store(st, move |s| s.prepare_job(id)).await.is_ok_and(|j| j.is_some());
    let end = if there {
        st.events.send("prepare-jobs", &json!({}));
        let (tx, rx) = tokio::sync::oneshot::channel();
        let st2 = st.clone();
        // A thread of its own: the server can stop without waiting for it.
        std::thread::spawn(move || {
            let _ = tx.send(run(&st2, &job, stop));
        });
        rx.await.unwrap_or_else(|_| Err(PrepareError::Tool("it ended unexpectedly: see the server's own log".into())))
    } else {
        Err(PrepareError::Stopped)
    };
    let (state, result) = match &end {
        Ok(o) => (PrepareState::Done, serde_json::to_string(o).ok()),
        Err(PrepareError::Stopped) => (PrepareState::Paused, None),
        Err(e) => (PrepareState::Failed, Some(e.to_string())),
    };
    if end.is_ok() {
        let _ = std::fs::remove_dir_all(st.prepare.job_dir(id));
    }
    // Chapters finished before it stopped are in the library too.
    if there && let Err(e) = crate::scan_library(st).await {
        eprintln!("prepare: scanning the library: {e}");
    }
    let ended = with_store(st, move |s| {
        s.end_prepare_job(id, state, result.as_deref())?;
        s.prepare_job(id)
    })
    .await;
    *st.prepare.now_running() = None;
    match ended {
        Ok(None) => clean(&st.prepare, id),
        Ok(Some(_)) => {}
        Err(e) => eprintln!("prepare: {}", e.1),
    }
    st.events.send("prepare-jobs", &json!({}));
}

fn run(st: &AppState, job: &PrepareJob, stop: Arc<AtomicBool>) -> Result<tankobon_prepare::Outcome, PrepareError> {
    std::fs::create_dir_all(&st.prepare.work)?;
    let log = std::fs::OpenOptions::new().create(true).append(true).open(st.prepare.job_log(job.id))?;
    let follow = Follow { st: st.clone(), id: job.id, stop, log: Mutex::new(log), told: Mutex::new(Instant::now()) };
    let go = || {
        let options: JobOptions = serde_json::from_str(&job.options).map_err(|e| PrepareError::Invalid(format!("its options: {e}")))?;
        let src = st.prepare.path(&job.path).map_err(|e| PrepareError::Invalid(e.1))?;
        tankobon_prepare::run(&src, &st.library, &st.prepare.job_dir(job.id), &options, job.again, &follow)
    };
    let end = go();
    match &end {
        Ok(o) => follow.log(&format!("done: {} chapter(s), {} of them already there", o.chapters, o.kept)),
        Err(PrepareError::Stopped) => follow.log("stopped; finished work is kept"),
        Err(e) => follow.log(&format!("failed: {e}")),
    }
    end
}

// Looking at the raw folder ------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct At {
    #[serde(default)]
    path: String,
}

/// `GET /api/prepare/folder?path=`: what is in a folder that can be prepared or opened.
pub async fn folder(State(st): State<AppState>, Query(q): Query<At>) -> ApiResult<Json<Value>> {
    let dir = st.prepare.path(&q.path)?;
    blocking(move || {
        let (mut folders, mut archives, mut pages) = (Vec::new(), Vec::new(), 0);
        for e in std::fs::read_dir(&dir).map_err(|e| internal(format!("{}: {e}", q.path)))?.filter_map(Result::ok) {
            let name = e.file_name().to_string_lossy().into_owned();
            // Follows links: a raw folder is often made of them.
            let Ok(meta) = std::fs::metadata(e.path()) else { continue };
            if name.starts_with('.') {
                continue;
            } else if meta.is_dir() {
                folders.push(name);
            } else if is_archive(&name) {
                archives.push((name, meta.len()));
            } else if kind_of(&name).is_some() {
                pages += 1;
            }
        }
        folders.sort_by(|a, b| tankobon_files::natural_cmp(a, b));
        archives.sort_by(|a, b| tankobon_files::natural_cmp(&a.0, &b.0));
        let archives: Vec<Value> = archives.into_iter().map(|(name, bytes)| json!({ "name": name, "bytes": bytes })).collect();
        Ok(Json(json!({ "path": q.path, "folders": folders, "archives": archives, "pages": pages })))
    })
    .await
}

#[derive(Deserialize)]
pub struct Look {
    path: String,
    #[serde(default)]
    options: ScanOptions,
}

/// `POST /api/prepare/scan`: the volumes and the chapters found in them, with the titles known for them.
pub async fn scan(State(st): State<AppState>, Json(r): Json<Look>) -> ApiResult<Json<Value>> {
    let src = st.prepare.path(&r.path)?;
    let library = st.library.clone();
    let (scan, there) = blocking(move || {
        let s = tankobon_prepare::scan(&src, &r.options)?;
        let there = tankobon_prepare::scan::already(&library.join(tankobon_files::safe_name(&s.series, 200)));
        Ok((s, there))
    })
    .await?;
    let series = scan.series.clone();
    let titles = with_store(&st, move |s| s.chapter_titles(&series)).await?;
    let there: Vec<Value> = there.keys().map(|(k, v)| json!({ "key": k.to_string(), "volume": v })).collect();
    Ok(Json(json!({ "scan": scan, "titles": titles, "there": there })))
}

/// `POST /api/prepare/plan`: what automatic conversion will do with each kind of page.
pub async fn plan(State(st): State<AppState>, Json(r): Json<Look>) -> ApiResult<Json<Value>> {
    let src = st.prepare.path(&r.path)?;
    blocking(move || Ok(Json(json!({ "volumes": tankobon_prepare::scan::plan(&src, &r.options)? })))).await
}

#[derive(Deserialize)]
pub struct WantTitles {
    series: String,
    /// Chapters that need one.
    keys: Vec<String>,
    /// Ask every source, to choose between them.
    #[serde(default)]
    every: bool,
}

/// `POST /api/prepare/titles`: looks chapter titles up online.
pub async fn titles(State(st): State<AppState>, Json(r): Json<WantTitles>) -> ApiResult<Json<Value>> {
    let wanted: BTreeSet<String> = r.keys.iter().filter_map(|k| k.parse::<ChapterKey>().ok()).map(|k| k.to_string()).collect();
    let series = r.series.clone();
    let prepare = st.prepare.clone();
    let (found, unanswered) = blocking(move || {
        let asking = prepare.lookups.start();
        let found = lookup(&series, &wanted, r.every, &|url| asking.get(url)).into_iter().map(plain_keys).collect::<Vec<_>>();
        Ok((found, asking.silent()))
    })
    .await?;
    let mut merged = BTreeMap::new();
    for f in found.iter().rev() {
        merged.extend(f.titles.clone());
    }
    if r.every {
        // To choose between: a namesake's titles are among them. What is chosen is remembered with the job.
        return Ok(Json(json!({ "found": found, "titles": merged, "unanswered": unanswered })));
    }
    let (series, all) = (r.series, merged.clone());
    with_store(&st, move |s| {
        // The owner's own words for a chapter stay.
        let known = s.chapter_titles(&series)?;
        s.remember_titles(&series, &all.into_iter().filter(|(k, _)| !known.contains_key(k)).collect())
    })
    .await?;
    Ok(Json(json!({ "found": found, "titles": merged, "unanswered": unanswered })))
}

/// Chapter numbers as they are written here (`012` and `12.0` are 12).
fn plain_keys(f: Found) -> Found {
    let titles = f.titles.into_iter().filter_map(|(k, t)| Some((k.parse::<ChapterKey>().ok()?.to_string(), t))).collect();
    Found { titles, ..f }
}

#[derive(Deserialize)]
pub struct Text {
    text: String,
}

/// `POST /api/prepare/titles/read`: titles out of a pasted list or web page.
pub async fn read_titles(Json(r): Json<Text>) -> Json<Value> {
    let f = plain_keys(Found { source: String::new(), titles: from_text(&r.text) });
    Json(json!({ "titles": f.titles }))
}

#[derive(Deserialize)]
pub struct Analyse {
    /// The volume.
    path: String,
    #[serde(default)]
    refresh: bool,
}

/// `POST /api/prepare/analysis`: where chapters may start in a volume, from its pages. The first request starts the work
/// and answers `pending`; ask again until it is there.
pub async fn analysis(State(st): State<AppState>, Json(r): Json<Analyse>) -> ApiResult<Json<Value>> {
    let v = Volume::open(&st.prepare.path(&r.path)?)?;
    {
        let mut all = st.prepare.analyses.lock().unwrap_or_else(PoisonError::into_inner);
        match all.get(&r.path) {
            Some(None) => return Ok(Json(json!({ "pending": true }))),
            Some(Some(Ok(a))) if !r.refresh => return Ok(Json(json!({ "analysis": a }))),
            // A failure is told once; asking again tries again.
            Some(Some(Err(e))) if !r.refresh => {
                let e = ApiError(StatusCode::UNPROCESSABLE_ENTITY, e.clone());
                all.remove(&r.path);
                return Err(e);
            }
            _ => {}
        }
        if all.len() >= 200 {
            all.retain(|_, a| a.is_none());
        }
        all.insert(r.path.clone(), None);
    }
    let prepare = st.prepare.clone();
    tokio::spawn(async move {
        let _turn = prepare.analysing.clone().acquire_owned().await;
        let a = tokio::task::spawn_blocking(move || analyse(&v, 2).map_err(|e| e.to_string())).await;
        let a = a.unwrap_or_else(|e| Err(e.to_string()));
        prepare.analyses.lock().unwrap_or_else(PoisonError::into_inner).insert(r.path, Some(a));
    });
    Ok(Json(json!({ "pending": true })))
}

#[derive(Deserialize)]
pub struct ReadContents {
    path: String,
    id: String,
    /// Pages that look like the start of a chapter.
    #[serde(default)]
    signs: Vec<usize>,
}

/// `POST /api/prepare/contents`: reads the page the owner says is the contents.
pub async fn contents(State(st): State<AppState>, Json(r): Json<ReadContents>) -> ApiResult<Json<Value>> {
    let v = Volume::open(&st.prepare.path(&r.path)?)?;
    let _turn = st.prepare.analysing.clone().acquire_owned().await.map_err(internal)?;
    blocking(move || Ok(Json(json!(read_contents(&v, &r.id, &r.signs)?)))).await
}

#[derive(Deserialize)]
pub struct PageOf {
    path: String,
    id: String,
    w: u32,
}

/// At this width and up a page is shown large: as it is, when a browser can show it. Shrinking one takes a second or
/// more on a small server, and sending it a tenth of that.
const LARGE: u32 = 1000;
const SEND_WHOLE: usize = 6 << 20;

/// `GET /api/prepare/page?path=&id=&w=`: a page of a volume, no wider than `w`.
pub async fn page(State(st): State<AppState>, Query(q): Query<PageOf>) -> ApiResult<Response> {
    let path = st.prepare.path(&q.path)?;
    let kind = kind_of(&q.id).ok_or_else(|| not_found("page"))?;
    let w = q.w.clamp(64, 2400);
    let permit = st.decode_slots.clone().acquire_owned().await.map_err(internal)?;
    blocking(move || {
        let _permit = permit;
        let when = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let cached = st.prepare.pages.path_for_key(&format!("{}\n{}\n{w}\n{when:?}", path.display(), q.id));
        let (mime, bytes) = match st.prepare.pages.get(&cached) {
            Some(b) => (PageKind::sniff(&b).unwrap_or(PageKind::Jpeg).mime(), b),
            None => {
                let full = Volume::open(&path)?.read(&q.id)?;
                // By content: a name can lie.
                let kind = PageKind::sniff(&full).unwrap_or(kind);
                if w >= LARGE && full.len() <= SEND_WHOLE && matches!(kind, PageKind::Jpeg | PageKind::Png | PageKind::Webp) {
                    return Ok(picture(kind.mime(), full));
                }
                let (kind, b) = tankobon_files::thumbnail(kind, &full, w)?.map_or((kind, full), |b| (PageKind::Jpeg, b));
                st.prepare.pages.put(&cached, &b);
                (kind.mime(), b)
            }
        };
        Ok(picture(mime, bytes))
    })
    .await
}

fn picture(mime: &'static str, bytes: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=86400")], bytes).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{Fixture, call, fixture, get, jb, send};

    fn page_png(n: u8) -> Vec<u8> {
        let img = image::GrayImage::from_fn(200, 280, |x, y| image::Luma([if (x + y * u32::from(n)) % 41 < 6 { 0 } else { 255 }]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).expect("png");
        out.into_inner()
    }

    async fn with_raw() -> (Fixture, tempfile::TempDir) {
        let mut f = fixture().await;
        let d = tempfile::tempdir().expect("dir");
        let raw = d.path().join("raw");
        std::fs::create_dir_all(raw.join("Rain")).expect("raw");
        std::fs::write(d.path().join("secret.png"), page_png(1)).expect("secret");
        std::os::unix::fs::symlink(d.path(), raw.join("out")).expect("link");
        for v in ["Rain v01.cbz", "Rain v02.cbz"] {
            let mut z = zip::ZipWriter::new(std::fs::File::create(raw.join("Rain").join(v)).expect("create"));
            for n in 1..=3 {
                z.start_file(format!("{n}.png"), zip::write::SimpleFileOptions::default()).expect("start");
                z.write_all(&page_png(n)).expect("write");
            }
            z.finish().expect("finish");
        }
        f.state = f.state.clone().with_raw(Some(raw), d.path().join("work"));
        (f, d)
    }

    #[tokio::test]
    async fn only_the_raw_folder_can_be_looked_at() {
        let f = fixture().await;
        assert_eq!(get(&f.state, "/api/prepare/folder").await.0, StatusCode::SERVICE_UNAVAILABLE);
        let (f, _d) = with_raw().await;
        let (s, b) = get(&f.state, "/api/prepare/folder?path=Rain").await;
        assert_eq!(s, StatusCode::OK);
        assert!(b.contains("Rain v01.cbz"));
        for bad in ["..", "/etc", "Rain/../..", "./Rain", "out"] {
            let s = get(&f.state, &format!("/api/prepare/folder?path={bad}")).await.0;
            assert!(s.is_client_error(), "{bad}: {s}");
        }
        assert_eq!(get(&f.state, "/api/prepare/page?path=Rain/Rain%20v01.cbz&id=2.png&w=100").await.0, StatusCode::OK);
        assert!(get(&f.state, "/api/prepare/page?path=Rain/Rain%20v01.cbz&id=9.png&w=100").await.0.is_client_error());
        // Shown large, it is the page itself.
        assert_eq!(
            get(&f.state, "/api/prepare/page?path=Rain/Rain%20v01.cbz&id=2.png&w=1400").await.1,
            String::from_utf8_lossy(&page_png(2))
        );
        assert!(get(&f.state, "/api/prepare/page?path=Rain&id=../../secret.png&w=100").await.0.is_client_error());
    }

    #[tokio::test]
    async fn a_queued_job_ends_in_the_library() {
        if !Tools::find().cjxl {
            eprintln!("SKIPPED: no cjxl");
            return;
        }
        let (f, _d) = with_raw().await;
        let st = &f.state;
        let (s, b) = call(st, send("POST", "/api/prepare/scan", r#"{"path":"Rain"}"#)).await;
        assert_eq!((s, jb(&b)["scan"]["volumes"].as_array().map(Vec::len)), (StatusCode::OK, Some(2)));
        let job = r#"{"path":"Rain","options":{"titles":{"1":"First"},"conversion":{"effort":1}}}"#;
        let (s, b) = call(st, send("POST", "/api/prepare/jobs", job)).await;
        assert_eq!(s, StatusCode::CREATED, "{}", String::from_utf8_lossy(&b));
        let id = jb(&b)["id"].as_i64().expect("id");
        assert_eq!(call(st, send("POST", "/api/prepare/jobs", job)).await.0, StatusCode::UNPROCESSABLE_ENTITY, "twice in the queue");
        assert_eq!(call(st, send("POST", &format!("/api/prepare/jobs/{id}/pause"), "")).await.0, StatusCode::NO_CONTENT);
        start(st.clone());
        assert_eq!(call(st, send("POST", &format!("/api/prepare/jobs/{id}/resume"), "")).await.0, StatusCode::NO_CONTENT);
        let mut job = Value::Null;
        for _ in 0..600 {
            job = jb(get(st, "/api/prepare").await.1.as_bytes())["jobs"][0].clone();
            if job["state"] == "done" || job["state"] == "failed" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!((&job["state"], &job["outcome"]["chapters"]), (&json!("done"), &json!(2)), "{job}");
        assert!(get(st, "/api/library").await.1.contains("\"Rain\""));
        assert!(get(st, &format!("/api/prepare/jobs/{id}/log")).await.1.contains("done: 2"));
        // The title is known the next time, and so are the chapters.
        let again = jb(&call(st, send("POST", "/api/prepare/scan", r#"{"path":"Rain"}"#)).await.1);
        assert_eq!((&again["titles"]["1"], again["there"].as_array().map(Vec::len)), (&json!("First"), Some(2)));
        assert_eq!(call(st, send("DELETE", &format!("/api/prepare/jobs/{id}"), "")).await.0, StatusCode::NO_CONTENT);
        assert!(!st.prepare.job_log(id).exists());
    }

    #[tokio::test]
    async fn a_volume_is_analysed_in_the_background() {
        let (f, _d) = with_raw().await;
        let body = r#"{"path":"Rain/Rain v01.cbz"}"#;
        assert_eq!(jb(&call(&f.state, send("POST", "/api/prepare/analysis", body)).await.1)["pending"], true);
        for _ in 0..400 {
            let v = jb(&call(&f.state, send("POST", "/api/prepare/analysis", body)).await.1);
            if v["analysis"].is_object() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("no analysis");
    }
}
