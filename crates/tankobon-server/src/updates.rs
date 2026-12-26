//! Library updates: asking the sources of the library's online series for new chapters, on a schedule or when asked
//! (`docs/private/IDEAS.md`, Library update; Mihon's and Suwayomi's rules):
//! - Which series, and which are skipped and why: [`tankobon_store::Store::update_candidates`].
//! - Series are grouped by source, biggest groups first; up to [`SOURCES_AT_ONCE`] sources at once, one series at a
//!   time within a source. A series taken out of the library meanwhile is not asked about.
//! - New chapters may download on their own ([`tankobon_store::Store::auto_download_pick`]); the queue starts when
//!   they are queued.
//! - The schedule counts from the last full update (kept in the index), so restarts do not move it. One update runs
//!   at a time: a scheduled one that falls due during another waits for the next turn.
//! - The library folder is scanned first (its new chapters are updates too).
//!
//! The last update's report (new chapters, skips with reasons, errors) is kept in the index and shown in Updates.

use crate::api::{ApiError, ApiResult, not_found, now, with_store};
use crate::sources::internal;
use crate::{AppState, online};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tankobon_bridge::RemoteManga;
use tankobon_store::{Candidate, RemoteSync, Skipped, UpdateSettings};
use tokio::sync::Notify;

pub const SOURCES_AT_ONCE: usize = 5;
const LAST_RUN: &str = "library_update_last";
const REPORT: &str = "library_update_report";
const SEEN: &str = "updates_seen_at";

/// A series that got new chapters.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Found {
    pub series_id: i64,
    pub title: String,
    pub new_chapters: usize,
    pub queued: usize,
}

/// A series whose source failed to answer.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Failed {
    pub series_id: i64,
    pub title: String,
    pub source: String,
    pub source_name: String,
    pub error: String,
}

/// What an update did.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Report {
    /// `manual`, `schedule` or `category`.
    pub trigger: String,
    pub category: Option<i64>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    /// Series asked about, of `total`.
    pub checked: usize,
    pub total: usize,
    pub new_chapters: usize,
    /// Chapters queued to download on their own.
    pub queued: usize,
    pub cancelled: bool,
    pub found: Vec<Found>,
    pub skipped: Vec<Skipped>,
    pub errors: Vec<Failed>,
}

/// The update that is running.
struct Run {
    report: Mutex<Report>,
    /// Titles being asked about right now.
    current: Mutex<Vec<String>>,
    done: AtomicUsize,
    cancel: AtomicBool,
}

impl Run {
    fn report(&self) -> std::sync::MutexGuard<'_, Report> {
        self.report.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn progress(&self) -> Value {
        let r = self.report();
        let current = self.current.lock().unwrap_or_else(PoisonError::into_inner).clone();
        json!({
            "trigger": r.trigger,
            "category": r.category,
            "started_at": r.started_at,
            "total": r.total,
            "done": self.done.load(Ordering::Relaxed),
            "new_chapters": r.new_chapters,
            "errors": r.errors.len(),
            "current": current,
            "cancelling": self.cancel.load(Ordering::Relaxed),
        })
    }
}

#[derive(Default)]
pub struct Updater {
    wake: Notify,
    running: Mutex<Option<Arc<Run>>>,
}

impl Updater {
    pub(crate) fn is_running(&self) -> bool {
        self.current().is_some()
    }

    fn current(&self) -> Option<Arc<Run>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

pub(crate) fn settings_of(text: Option<String>) -> UpdateSettings {
    text.and_then(|t| serde_json::from_str::<UpdateSettings>(&t).ok()).unwrap_or_default().normalized()
}

pub(crate) async fn settings(st: &AppState) -> ApiResult<UpdateSettings> {
    Ok(settings_of(with_store(st, |s| s.setting(UpdateSettings::KEY)).await?))
}

/// When the next scheduled update is due (None: updates are off).
fn due(rules: &UpdateSettings, last: i64) -> Option<i64> {
    (rules.interval_hours > 0).then(|| last + i64::from(rules.interval_hours) * 3600)
}

/// How far the running update is, or what the last one did.
pub(crate) struct Standing {
    pub(crate) running: bool,
    pub(crate) done: usize,
    pub(crate) report: Report,
}

pub(crate) async fn standing(st: &AppState) -> ApiResult<Standing> {
    if let Some(run) = st.updates.current() {
        let report = run.report().clone();
        return Ok(Standing { running: true, done: run.done.load(Ordering::Relaxed), report });
    }
    let last = with_store(st, |s| s.setting(REPORT)).await?;
    let report: Report = last.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    Ok(Standing { running: false, done: report.checked, report })
}

pub(crate) async fn last_run(st: &AppState) -> ApiResult<Option<i64>> {
    Ok(with_store(st, |s| s.setting(LAST_RUN)).await?.and_then(|t| t.parse().ok()))
}

/// Runs scheduled updates for as long as the server runs.
pub fn start(st: AppState) {
    tokio::spawn(async move {
        loop {
            let wait = match tick(&st).await {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("library update schedule: {}", e.1);
                    3600
                }
            };
            // Woken when the settings change or an update ends.
            let _ = tokio::time::timeout(Duration::from_secs(wait), st.updates.wake.notified()).await;
        }
    });
}

/// Starts the scheduled update when it is due; answers how long to wait before looking again (seconds).
async fn tick(st: &AppState) -> ApiResult<u64> {
    let rules = settings(st).await?;
    let now = now();
    let last = match last_run(st).await? {
        Some(t) => t,
        None => {
            // A new index: the first scheduled update is one interval from now, not at once.
            with_store(st, move |s| s.set_setting(LAST_RUN, &now.to_string())).await?;
            now
        }
    };
    let Some(at) = due(&rules, last) else { return Ok(3600) };
    if now >= at && st.updates.current().is_none() {
        begin(st, "schedule", None).await?;
        return Ok(3600);
    }
    Ok(u64::try_from((at - now).clamp(60, 3600)).unwrap_or(3600))
}

/// Starts an update unless one is running. `category`: only that category's series.
pub(crate) async fn begin(st: &AppState, trigger: &str, category: Option<i64>) -> ApiResult<()> {
    let run = {
        let mut running = st.updates.running.lock().unwrap_or_else(PoisonError::into_inner);
        if running.is_some() {
            return Err(ApiError(StatusCode::CONFLICT, "The library is already updating.".into()));
        }
        let run = Arc::new(Run {
            report: Mutex::new(Report { trigger: trigger.into(), category, started_at: now(), ..Report::default() }),
            current: Mutex::default(),
            done: AtomicUsize::new(0),
            cancel: AtomicBool::new(false),
        });
        *running = Some(run.clone());
        run
    };
    st.events.send("update", &run.progress());
    let st = st.clone();
    tokio::spawn(async move {
        if let Err(e) = update(&st, &run, category).await {
            eprintln!("library update: {}", e.1);
            run.report().errors.push(Failed {
                series_id: 0,
                title: String::new(),
                source: String::new(),
                source_name: String::new(),
                error: e.1,
            });
        }
        let report = {
            let mut r = run.report();
            r.finished_at = Some(now());
            r.checked = run.done.load(Ordering::Relaxed);
            r.cancelled = run.cancel.load(Ordering::Relaxed);
            r.clone()
        };
        let (text, started, full) = (serde_json::to_string(&report).unwrap_or_default(), report.started_at, category.is_none());
        let saved = with_store(&st, move |s| {
            s.set_setting(REPORT, &text)?;
            if full {
                s.set_setting(LAST_RUN, &started.to_string())?;
            }
            Ok(())
        })
        .await;
        if let Err(e) = saved {
            eprintln!("library update report: {}", e.1);
        }
        *st.updates.running.lock().unwrap_or_else(PoisonError::into_inner) = None;
        st.events.send("update-done", &json!({ "new_chapters": report.new_chapters, "queued": report.queued }));
        st.updates.wake.notify_one();
    });
    Ok(())
}

async fn update(st: &AppState, run: &Arc<Run>, category: Option<i64>) -> ApiResult<()> {
    let rules = settings(st).await?;
    if category.is_none() {
        let rep = crate::scan_library(st).await.map_err(internal)?;
        run.report().new_chapters += rep.new_chapters;
    }
    let r2 = rules.clone();
    let (take, skipped) = with_store(st, move |s| s.update_candidates(&r2, category, now())).await?;
    let names: HashMap<i64, String> =
        with_store(st, |s| s.sources()).await?.into_iter().map(|s| (s.id, format!("{} ({})", s.name, s.lang))).collect();
    {
        let mut r = run.report();
        r.total = take.len();
        r.skipped = skipped;
    }
    st.events.send("update", &run.progress());

    // Biggest sources first, so the longest queue starts at once.
    let mut groups: HashMap<i64, Vec<Candidate>> = HashMap::new();
    for c in take {
        groups.entry(c.source).or_default().push(c);
    }
    let mut groups: Vec<Vec<Candidate>> = groups.into_values().collect();
    groups.sort_by_key(|g| std::cmp::Reverse(g.len()));
    let slots = Arc::new(tokio::sync::Semaphore::new(SOURCES_AT_ONCE));
    let rules = Arc::new(rules);
    let names = Arc::new(names);
    let mut tasks = tokio::task::JoinSet::new();
    for group in groups {
        let (st, run, slots, rules, names) = (st.clone(), run.clone(), slots.clone(), rules.clone(), names.clone());
        tasks.spawn(async move {
            let Ok(_slot) = slots.acquire_owned().await else { return };
            for c in group {
                if run.cancel.load(Ordering::Relaxed) {
                    break;
                }
                one(&st, &run, &rules, &names, c).await;
                st.events.send("update", &run.progress());
            }
        });
    }
    while tasks.join_next().await.is_some() {}
    if run.report().queued > 0 {
        st.downloads.wake();
    }
    Ok(())
}

/// Asks about one series and records what came of it.
async fn one(st: &AppState, run: &Run, rules: &UpdateSettings, names: &HashMap<i64, String>, c: Candidate) {
    let id = c.id;
    // Taken out of the library while waiting its turn: left alone.
    let still = with_store(st, move |s| s.remote_series(id)).await.ok().flatten().is_some_and(|r| r.in_library);
    if !still {
        run.done.fetch_add(1, Ordering::Relaxed);
        return;
    }
    run.current.lock().unwrap_or_else(PoisonError::into_inner).push(c.title.clone());
    let out = refresh(st, &c, rules).await;
    run.current.lock().unwrap_or_else(PoisonError::into_inner).retain(|t| t != &c.title);
    run.done.fetch_add(1, Ordering::Relaxed);
    let mut r = run.report();
    match out {
        Ok((sync, _)) if sync.no_chapters => {
            r.errors.push(failed(&c, names, "The source listed no chapters (the ones kept were left alone)."))
        }
        Ok((sync, queued)) => {
            if sync.was_in_library && sync.new_chapters > 0 {
                r.new_chapters += sync.new_chapters;
                r.queued += queued;
                r.found.push(Found { series_id: c.id, title: c.title, new_chapters: sync.new_chapters, queued });
            }
        }
        Err(e) => r.errors.push(failed(&c, names, &e.1)),
    }
}

fn failed(c: &Candidate, names: &HashMap<i64, String>, error: &str) -> Failed {
    Failed {
        series_id: c.id,
        title: c.title.clone(),
        source: c.source.to_string(),
        source_name: names.get(&c.source).cloned().unwrap_or_else(|| "A source that is not installed".into()),
        error: error.chars().take(500).collect(),
    }
}

/// Asks a series' source again and keeps the answer; new chapters download when the rules say so. Answers the sync
/// and how many chapters were queued. Shared with the series page's refresh.
pub(crate) async fn refresh(st: &AppState, c: &Candidate, rules: &UpdateSettings) -> ApiResult<(RemoteSync, usize)> {
    let manga = RemoteManga {
        url: c.url.clone(),
        title: c.title.clone(),
        thumbnail_url: c.thumbnail_url.clone(),
        initialized: true,
        memo: c.memo.as_deref().and_then(|m| serde_json::from_str(m).ok()),
        ..RemoteManga::default()
    };
    let up = online::ask_series(st, c.source, &manga, true).await?;
    let sync = online::save(st, c.source, &up, false).await?;
    let queued = auto_download(st, &sync, rules).await?;
    Ok((sync, queued))
}

/// Queues a sync's new chapters that download on their own; answers how many.
async fn auto_download(st: &AppState, sync: &RemoteSync, rules: &UpdateSettings) -> ApiResult<usize> {
    if !sync.was_in_library || sync.new_ids.is_empty() {
        return Ok(0);
    }
    let (id, new, rules) = (sync.series_id, sync.new_ids.clone(), rules.clone());
    let n = with_store(st, move |s| {
        let pick = s.auto_download_pick(id, &new, &rules)?;
        s.enqueue(&pick, now())
    })
    .await?;
    if n > 0 {
        st.downloads.wake();
    }
    Ok(n)
}

/// The series page's refresh of an online series: [`refresh`] with the owner's settings.
pub(crate) async fn refresh_series(st: &AppState, c: &Candidate) -> ApiResult<(RemoteSync, usize)> {
    let rules = settings(st).await?;
    refresh(st, c, &rules).await
}

/// `GET /api/library/update`: the running update's progress, the last report, the settings and the next scheduled run.
pub async fn status(State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let rules = settings(&st).await?;
    let (last, report, seen) = with_store(&st, |s| Ok((s.setting(LAST_RUN)?, s.setting(REPORT)?, s.setting(SEEN)?))).await?;
    let last: Option<i64> = last.and_then(|t| t.parse().ok());
    let report: Option<Report> = report.and_then(|t| serde_json::from_str(&t).ok());
    Ok(Json(json!({
        "running": st.updates.current().map(|r| r.progress()),
        "last": report,
        "settings": rules,
        "next_run": last.and_then(|l| due(&rules, l)),
        "seen_at": seen.and_then(|t| t.parse::<i64>().ok()),
    })))
}

#[derive(Deserialize, Default)]
pub struct Start {
    category: Option<i64>,
}

/// `POST /api/library/update`: updates the library now (or one category).
pub async fn run(State(st): State<AppState>, body: Option<Json<Start>>) -> ApiResult<(StatusCode, Json<Value>)> {
    let category = body.map(|b| b.0).unwrap_or_default().category;
    begin(&st, if category.is_some() { "category" } else { "manual" }, category).await?;
    let running = st.updates.current().map(|r| r.progress());
    Ok((StatusCode::ACCEPTED, Json(json!({ "running": running }))))
}

/// `DELETE /api/library/update`: stops the running update after the series being asked about.
pub async fn cancel(State(st): State<AppState>) -> ApiResult<StatusCode> {
    let run = st.updates.current().ok_or_else(|| not_found("running update"))?;
    run.cancel.store(true, Ordering::Relaxed);
    st.events.send("update", &run.progress());
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /api/library/update/settings`.
pub async fn set_settings(State(st): State<AppState>, Json(b): Json<UpdateSettings>) -> ApiResult<Json<UpdateSettings>> {
    let b = b.normalized();
    let text = serde_json::to_string(&b).map_err(internal)?;
    with_store(&st, move |s| s.set_setting(UpdateSettings::KEY, &text)).await?;
    st.updates.wake.notify_one();
    Ok(Json(b))
}

/// `POST /api/updates/seen`: Updates was looked at (the badge counts from here).
pub async fn seen(State(st): State<AppState>) -> ApiResult<StatusCode> {
    let t = now();
    with_store(&st, move |s| s.set_setting(SEEN, &t.to_string())).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Unread chapters that arrived since Updates was last looked at.
pub(crate) async fn unseen(st: &AppState) -> ApiResult<i64> {
    with_store(st, |s| {
        let since = s.setting(SEEN)?.and_then(|t| t.parse().ok()).unwrap_or(0);
        s.unseen_updates(since)
    })
    .await
}

#[derive(Deserialize)]
pub struct AutoDownload {
    /// None: as its categories say.
    on: Option<bool>,
}

/// `PUT /api/series/{id}/auto-download`.
pub async fn set_auto_download(State(st): State<AppState>, Path(id): Path<i64>, Json(b): Json<AutoDownload>) -> ApiResult<StatusCode> {
    let ok = with_store(&st, move |s| s.set_auto_download(id, b.on)).await?;
    if ok { Ok(StatusCode::NO_CONTENT) } else { Err(not_found("online series")) }
}

#[derive(Deserialize)]
pub struct Interval {
    /// Days between checks; None: measured from its releases.
    days: Option<i64>,
}

/// `PUT /api/series/{id}/interval`.
pub async fn set_interval(State(st): State<AppState>, Path(id): Path<i64>, Json(b): Json<Interval>) -> ApiResult<StatusCode> {
    let ok = with_store(&st, move |s| s.set_fetch_interval(id, b.days, now())).await?;
    if ok { Ok(StatusCode::NO_CONTENT) } else { Err(not_found("online series")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_fall_back_and_clamp() {
        assert_eq!(settings_of(None), UpdateSettings::default());
        assert_eq!(settings_of(Some("not json".into())), UpdateSettings::default());
        let s = settings_of(Some(r#"{"interval_hours": 1, "auto_download": true}"#.into()));
        assert_eq!((s.interval_hours, s.auto_download, s.skip_completed), (6, true, true));
        assert_eq!(due(&s, 1000), Some(1000 + 6 * 3600));
        assert_eq!(due(&UpdateSettings { interval_hours: 0, ..s }, 1000), None);
    }
}
