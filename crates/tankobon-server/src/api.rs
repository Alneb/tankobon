//! tankobon's own API, for its web UI (docs/API.md). Store calls and file reads run on the blocking pool; page
//! bytes go from the archive to the response without passing through the store.

use crate::AppState;
use crate::auth::Access;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use serde::de::Deserializer;
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};
use tankobon_files::{FilesError, Page, PageKind};
use tankobon_store::{CoverSource, Store, StoreError};

pub(crate) fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

/// An API error: a status and words for a person.
#[derive(Debug)]
pub struct ApiError(pub(crate) StatusCode, pub(crate) String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<StoreError> for ApiError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::Invalid(m) => ApiError(StatusCode::UNPROCESSABLE_ENTITY, m),
            e => ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        }
    }
}

impl From<FilesError> for ApiError {
    fn from(e: FilesError) -> Self {
        match e {
            FilesError::NoPage(_) => ApiError(StatusCode::NOT_FOUND, e.to_string()),
            FilesError::Io(ref io) if io.kind() == std::io::ErrorKind::NotFound => {
                ApiError(StatusCode::NOT_FOUND, "the file is gone from the library: scan it again".into())
            }
            _ => ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        }
    }
}

pub(crate) fn not_found(what: &str) -> ApiError {
    ApiError(StatusCode::NOT_FOUND, format!("no such {what}"))
}

pub(crate) type ApiResult<T> = Result<T, ApiError>;

/// Runs `f` with the store on the blocking pool.
pub(crate) async fn with_store<T: Send + 'static>(
    st: &AppState,
    f: impl FnOnce(&mut Store) -> Result<T, StoreError> + Send + 'static,
) -> ApiResult<T> {
    let store = st.store.clone();
    tokio::task::spawn_blocking(move || {
        let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&mut s)
    })
    .await
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(ApiError::from)
}

/// `GET /api/me`: what whoever is asking may do.
pub async fn me(Extension(access): Extension<Access>) -> Json<Value> {
    Json(json!({ "access": match access { Access::Full => "full", Access::Read => "read" } }))
}

pub async fn library(State(st): State<AppState>, Extension(access): Extension<Access>) -> ApiResult<Json<Value>> {
    let mut items = with_store(&st, |s| s.library(now())).await?;
    if access == Access::Read {
        // How far the owner is, is the owner's.
        for i in &mut items {
            (i.unread, i.new, i.bookmarks, i.started) = (0, 0, 0, false);
            (i.last_read_at, i.next_chapter) = (None, None);
        }
    }
    Ok(Json(json!({ "series": items })))
}

/// Scans the library folder again and brings the index in line with it.
pub async fn scan(State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let rep = crate::scan_library(&st).await.map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(serde_json::to_value(rep).unwrap_or_default()))
}

pub async fn series(State(st): State<AppState>, Extension(access): Extension<Access>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let (series, mut chapters, src) = with_store(&st, move |s| {
        let series = s.series(id)?;
        // An online series' source, if its extension is still installed.
        let src = match &series {
            Some(x) if x.source != tankobon_store::LOCAL => s.source(x.source)?,
            _ => None,
        };
        Ok((series, s.chapters(id)?, src))
    })
    .await?;
    let mut series = series.ok_or_else(|| not_found("series"))?;
    if access == Access::Read {
        series.chapter_view = None;
        for c in &mut chapters {
            (c.read, c.bookmarked, c.last_page, c.last_read_at) = (false, false, 0, None);
        }
    }
    let source = src.map(|r| json!({ "name": r.name, "lang": r.lang, "base_url": r.base_url }));
    Ok(Json(json!({ "series": series, "chapters": chapters, "source": source })))
}

#[derive(Deserialize)]
pub struct Limit {
    limit: Option<i64>,
}

pub async fn updates(State(st): State<AppState>, Extension(access): Extension<Access>, Query(q): Query<Limit>) -> ApiResult<Json<Value>> {
    let mut items = with_store(&st, move |s| s.updates(q.limit.unwrap_or(200))).await?;
    if access == Access::Read {
        for i in &mut items {
            (i.read, i.last_page, i.read_seconds) = (false, 0, 0);
        }
        return Ok(Json(json!({ "chapters": items, "unseen": 0 })));
    }
    let unseen = crate::updates::unseen(&st).await?;
    Ok(Json(json!({ "chapters": items, "unseen": unseen })))
}

pub async fn history(State(st): State<AppState>, Query(q): Query<Limit>) -> ApiResult<Json<Value>> {
    let items = with_store(&st, move |s| s.history(q.limit.unwrap_or(200))).await?;
    Ok(Json(json!({ "chapters": items })))
}

pub async fn set_reader_options(State(st): State<AppState>, Path(id): Path<i64>, Json(v): Json<Value>) -> ApiResult<StatusCode> {
    let text = small_json(&v)?;
    let ok = with_store(&st, move |s| s.set_reader_options(id, &text)).await?;
    if ok { Ok(StatusCode::NO_CONTENT) } else { Err(not_found("series")) }
}

pub async fn set_chapter_view(State(st): State<AppState>, Path(id): Path<i64>, Json(v): Json<Value>) -> ApiResult<StatusCode> {
    let text = small_json(&v)?;
    let ok = with_store(&st, move |s| s.set_chapter_view(id, &text)).await?;
    if ok { Ok(StatusCode::NO_CONTENT) } else { Err(not_found("series")) }
}

/// Options the web UI keeps per series: an object, and small.
fn small_json(v: &Value) -> ApiResult<String> {
    if !v.is_object() {
        return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, "options are a JSON object".into()));
    }
    let text = v.to_string();
    if text.len() > 4096 {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "options are small".into()));
    }
    Ok(text)
}

#[derive(Deserialize)]
pub struct Width {
    /// The widest the page will be shown, in pixels; only used when a page must be decoded.
    w: Option<u32>,
    /// `crop=1`: cut the page's plain margins (decoded on the server, cached as JPEG).
    #[serde(default)]
    crop: u8,
    /// `as=grey`: a JXL page as a PNG in greys, for e-ink readers.
    #[serde(default, rename = "as")]
    form: Option<String>,
}

impl Width {
    pub(crate) fn width(&self) -> Option<u32> {
        self.w
    }
}

/// The cover: `cover.*` in the series folder, else the first page of the first chapter. Sent as a JPEG thumbnail
/// at the width asked for (cached on disk), so a library grid never pulls whole scans.
pub async fn cover(State(st): State<AppState>, Path(id): Path<i64>, Query(q): Query<Width>) -> ApiResult<Response> {
    let width = q.w.unwrap_or(480).clamp(64, 1200);
    let Some(src) = with_store(&st, move |s| s.cover_source(id)).await? else {
        // An online series without a folder of its own: its cover comes through its source.
        let (mime, bytes) = crate::online::cover(&st, id, width).await?;
        return Ok(([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=86400".to_owned())], bytes).into_response());
    };
    send_cover(&st, src, width).await
}

fn internal(e: impl std::fmt::Display) -> ApiError {
    ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

/// A cover from the library folder, as a JPEG thumbnail `width` wide.
///
/// The library may sit on a hard disk that sleeps, so a cover shown before is answered from the cache without looking at
/// the library at all. After a scan (the disk is awake then) each is checked once, behind the answer.
pub(crate) async fn send_cover(st: &AppState, src: (String, CoverSource), width: u32) -> ApiResult<Response> {
    let (dir, which) = src;
    let file = match &which {
        CoverSource::File(f) | CoverSource::FirstPage(f) => f,
    };
    let path = st.library.join(&dir).join(file);
    // A note naming the thumbnail made last for this file.
    let note = st.covers.path_for_key(&format!("cover\0{}\0{width}", path.display()));
    let covers = st.covers.clone();
    let n2 = note.clone();
    let had = tokio::task::spawn_blocking(move || covers.follow(&n2)).await.map_err(internal)?;
    let bytes = match had {
        Some((bytes, at)) => {
            if at < st.scanned_at.load(std::sync::atomic::Ordering::Relaxed) {
                let st = st.clone();
                tokio::spawn(async move { make_cover(&st, path, which, width, note).await });
            }
            bytes
        }
        None => make_cover(st, path, which, width, note).await?,
    };
    let mime = PageKind::sniff(&bytes).map_or("application/octet-stream", PageKind::mime);
    // The browser shows the one it has and asks again behind it.
    Ok(([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=600, stale-while-revalidate=2592000")], bytes)
        .into_response())
}

/// Makes a cover's thumbnail unless the one kept is of this very file, and notes which it is.
async fn make_cover(
    st: &AppState,
    path: std::path::PathBuf,
    which: CoverSource,
    width: u32,
    note: std::path::PathBuf,
) -> ApiResult<Vec<u8>> {
    let cache = st.covers.clone();
    let permit = st.decode_slots.clone().acquire_owned().await.map_err(|e| ApiError(StatusCode::SERVICE_UNAVAILABLE, e.to_string()))?;
    let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, FilesError> {
        let _permit = permit;
        let made = cache.path_for(&path, usize::MAX, Some(width));
        let bytes = match cache.get(&made) {
            Some(b) => b,
            None => {
                let page = match which {
                    CoverSource::File(file) => {
                        let bytes = std::fs::read(&path)?;
                        // By content first: a `cover.jpg` is often an AVIF or WebP under the wrong name.
                        let kind = PageKind::sniff(&bytes).or_else(|| PageKind::from_name(&file)).ok_or(FilesError::NoPage(0))?;
                        Page { kind, bytes }
                    }
                    CoverSource::FirstPage(_) => tankobon_files::read_page(&path, 0)?,
                };
                let page = match (page.kind == PageKind::Avif).then(|| tankobon_files::avif_to_jpeg(&page.bytes)).flatten() {
                    Some(bytes) => Page { kind: PageKind::Jpeg, bytes },
                    None => page,
                };
                // A page this cannot shrink (or decode) still goes out as it is: the browser may manage.
                let b = tankobon_files::thumbnail(page.kind, &page.bytes, width).ok().flatten().unwrap_or(page.bytes);
                cache.put(&made, &b);
                b
            }
        };
        cache.note(&note, &made);
        Ok(bytes)
    })
    .await
    .map_err(internal)??;
    Ok(bytes)
}

pub async fn pages(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let Some(f) = with_store(&st, move |s| s.chapter_file(id)).await? else { return crate::online::pages(&st, id).await };
    let path = st.library.join(&f.dir).join(&f.file);
    let names = tokio::task::spawn_blocking(move || tankobon_files::list_pages(&path))
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))??;
    let count = names.len();
    with_store(&st, move |s| s.set_page_count(id, count)).await?;
    Ok(Json(json!({ "series": f.series_id, "count": count, "pages": names })))
}

pub async fn page(
    State(st): State<AppState>,
    Path((id, n)): Path<(i64, usize)>,
    Query(q): Query<Width>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let (path, page) = match with_store(&st, move |s| s.chapter_file(id)).await? {
        Some(f) => {
            let path = st.library.join(&f.dir).join(&f.file);
            let p2 = path.clone();
            let page = tokio::task::spawn_blocking(move || tankobon_files::read_page(&p2, n))
                .await
                .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))??;
            (path, page)
        }
        // Not on disk: read online, through the source.
        None => crate::online::page(&st, id, n).await?,
    };
    if q.crop == 1 {
        return send_cropped(&st, page, &path, n, q.w, &headers).await;
    }
    if q.form.as_deref() == Some("grey") && page.kind == PageKind::Jxl {
        return send_decoded(&st, page, &path, n, q.w, Decoded::Grey).await;
    }
    send_page(&st, page, &path, n, q.w, &headers).await
}

/// A page with its margins cut. The cache keeps an empty file for a page with nothing to cut, so it is looked at once.
async fn send_cropped(
    st: &AppState,
    page: Page,
    chapter: &std::path::Path,
    n: usize,
    width: Option<u32>,
    headers: &HeaderMap,
) -> ApiResult<Response> {
    let width = width.map(|w| w.clamp(64, 4096));
    let cache_path = st.decoded.path_for_variant(chapter, n, width, "crop");
    let decoded = st.decoded.clone();
    let permit = st.decode_slots.clone().acquire_owned().await.map_err(|e| ApiError(StatusCode::SERVICE_UNAVAILABLE, e.to_string()))?;
    let (page, cropped) = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        if let Some(b) = decoded.get(&cache_path) {
            return (page, (!b.is_empty()).then_some(b));
        }
        // An undecodable page is not an error here: it goes out as it is.
        let out = tankobon_files::crop_borders(page.kind, &page.bytes, width).ok().flatten();
        decoded.put(&cache_path, out.as_deref().unwrap_or_default());
        (page, out)
    })
    .await
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    match cropped {
        Some(jpeg) => {
            Ok(([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "private, max-age=86400"), (header::VARY, "Accept")], jpeg)
                .into_response())
        }
        None => send_page(st, page, chapter, n, width, headers).await,
    }
}

/// Sends a page as it is when the client takes its format; a JXL page for a client that does not is decoded
/// (once, then from the disk cache) to JPEG.
async fn send_page(
    st: &AppState,
    page: Page,
    chapter: &std::path::Path,
    n: usize,
    width: Option<u32>,
    headers: &HeaderMap,
) -> ApiResult<Response> {
    let cache = "private, max-age=86400";
    let accepts_jxl = headers.get(header::ACCEPT).and_then(|v| v.to_str().ok()).is_some_and(|a| a.contains("image/jxl"));
    if page.kind != PageKind::Jxl || accepts_jxl {
        return Ok(([(header::CONTENT_TYPE, page.kind.mime()), (header::CACHE_CONTROL, cache), (header::VARY, "Accept")], page.bytes)
            .into_response());
    }
    send_decoded(st, page, chapter, n, width, Decoded::Jpeg).await
}

/// What a JXL page is decoded to.
#[derive(Clone, Copy, PartialEq)]
enum Decoded {
    Jpeg,
    Grey,
}

/// A JXL page in another format; decoded once, then from the disk cache.
async fn send_decoded(
    st: &AppState,
    page: Page,
    chapter: &std::path::Path,
    n: usize,
    width: Option<u32>,
    to: Decoded,
) -> ApiResult<Response> {
    let (mime, variant) = match to {
        Decoded::Jpeg => ("image/jpeg", ""),
        Decoded::Grey => ("image/png", "grey"),
    };
    let width = width.map(|w| w.clamp(64, 4096));
    let cache_path = st.decoded.path_for_variant(chapter, n, width, variant);
    let decoded = st.decoded.clone();
    let permit = st.decode_slots.clone().acquire_owned().await.map_err(|e| ApiError(StatusCode::SERVICE_UNAVAILABLE, e.to_string()))?;
    let bytes = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        if let Some(b) = decoded.get(&cache_path) {
            return Ok(b);
        }
        let b = match to {
            Decoded::Jpeg => tankobon_files::jxl_to_jpeg(&page.bytes, width)?,
            Decoded::Grey => tankobon_files::jxl_to_grey_png(&page.bytes, width)?,
        };
        decoded.put(&cache_path, &b);
        Ok::<_, FilesError>(b)
    })
    .await
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))??;
    Ok(([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=86400"), (header::VARY, "Accept")], bytes).into_response())
}

#[derive(Deserialize)]
pub struct ProgressBody {
    pub(crate) page: i64,
    #[serde(default)]
    pub(crate) finished: bool,
    /// Reading time since the last save.
    #[serde(default)]
    pub(crate) seconds: i64,
    /// Keep the page, leave History alone.
    #[serde(default)]
    pub(crate) incognito: bool,
}

pub async fn progress(State(st): State<AppState>, Path(id): Path<i64>, Json(p): Json<ProgressBody>) -> ApiResult<StatusCode> {
    let save = tankobon_store::Progress { page: p.page, finished: p.finished, now: now(), seconds: p.seconds, incognito: p.incognito };
    let (page, finished) = (p.page, p.finished);
    let ok = with_store(&st, move |s| s.set_progress(id, save)).await?;
    if !ok {
        return Err(not_found("chapter"));
    }
    // Neither delete after read nor download ahead may cost the reader its progress save.
    if let Err(e) = crate::cleanup::on_progress(&st, id, finished).await {
        eprintln!("delete after read: {}", e.1);
    }
    if let Err(e) = crate::ahead::on_progress(&st, id, page, finished).await {
        eprintln!("download ahead: {}", e.1);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Takes one series out of History.
pub async fn forget_history(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    with_store(&st, move |s| s.forget_history(Some(id))).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Clears History.
pub async fn clear_history(State(st): State<AppState>) -> ApiResult<StatusCode> {
    with_store(&st, move |s| s.forget_history(None)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct MarkRead {
    pub(crate) ids: Vec<i64>,
    pub(crate) read: bool,
}

pub async fn mark_read(State(st): State<AppState>, Json(m): Json<MarkRead>) -> ApiResult<Json<Value>> {
    if m.ids.len() > 10_000 {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "too many chapters at once".into()));
    }
    let ids = m.ids.clone();
    let n = with_store(&st, move |s| s.set_read(&m.ids, m.read)).await?;
    let deleted = if m.read { crate::cleanup::on_marked_read(&st, ids).await? } else { 0 };
    Ok(Json(json!({ "changed": n, "deleted": deleted })))
}

#[derive(Deserialize)]
pub struct Bookmark {
    on: bool,
}

pub async fn bookmark(State(st): State<AppState>, Path(id): Path<i64>, Json(b): Json<Bookmark>) -> ApiResult<StatusCode> {
    let ok = with_store(&st, move |s| s.set_bookmarked(id, b.on)).await?;
    if ok { Ok(StatusCode::NO_CONTENT) } else { Err(not_found("chapter")) }
}

// Notes on pages --------------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct WrittenPage {
    at: i64,
    strokes: Vec<Value>,
}

/// `PUT /api/chapters/{id}/notes/{page}`: what is written on a page now, by a device that wrote it `at` then.
pub async fn write_notes(
    State(st): State<AppState>,
    Path((id, page)): Path<(i64, i64)>,
    Json(w): Json<WrittenPage>,
) -> ApiResult<Json<Value>> {
    if !(0..100_000).contains(&page) {
        return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, "no such page".into()));
    }
    match with_store(&st, move |s| s.set_page_notes(id, page, w.at, &w.strokes)).await? {
        Some(kept) => Ok(Json(json!({ "kept": kept }))),
        None => Err(not_found("chapter")),
    }
}

#[derive(Deserialize)]
pub struct Since {
    #[serde(default)]
    since: i64,
}

/// `GET /api/notes?since=`: the pages written on since, some at a time.
pub async fn notes(State(st): State<AppState>, Query(q): Query<Since>) -> ApiResult<Json<Value>> {
    let (pages, latest) = with_store(&st, move |s| s.page_notes(q.since, 50)).await?;
    Ok(Json(json!({ "pages": pages, "latest": latest })))
}

// Categories ------------------------------------------------------------------------------------------------------

pub async fn categories(State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let c = with_store(&st, |s| s.categories()).await?;
    Ok(Json(json!({ "categories": c })))
}

#[derive(Deserialize)]
pub struct NewCategory {
    name: String,
}

pub async fn create_category(State(st): State<AppState>, Json(n): Json<NewCategory>) -> ApiResult<(StatusCode, Json<Value>)> {
    let id = with_store(&st, move |s| s.create_category(&n.name)).await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

#[derive(Deserialize)]
pub struct CategoryPatch {
    name: Option<String>,
    /// Absent: unchanged; null: forget the tab's own sort.
    #[serde(default, deserialize_with = "some_or_null")]
    sort: Option<Option<String>>,
}

fn some_or_null<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

pub async fn update_category(State(st): State<AppState>, Path(id): Path<i64>, Json(p): Json<CategoryPatch>) -> ApiResult<StatusCode> {
    let ok = with_store(&st, move |s| s.update_category(id, p.name.as_deref(), p.sort.as_ref().map(|o| o.as_deref()))).await?;
    if ok { Ok(StatusCode::NO_CONTENT) } else { Err(not_found("category")) }
}

pub async fn delete_category(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    let ok = with_store(&st, move |s| s.delete_category(id)).await?;
    if ok { Ok(StatusCode::NO_CONTENT) } else { Err(not_found("category")) }
}

#[derive(Deserialize)]
pub struct Order {
    ids: Vec<i64>,
}

pub async fn reorder_categories(State(st): State<AppState>, Json(o): Json<Order>) -> ApiResult<StatusCode> {
    if o.ids.len() > 1000 {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "too many categories".into()));
    }
    with_store(&st, move |s| s.reorder_categories(&o.ids)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct SeriesCategories {
    series: Vec<i64>,
    #[serde(default)]
    add: Vec<i64>,
    #[serde(default)]
    remove: Vec<i64>,
}

pub async fn set_series_categories(State(st): State<AppState>, Json(b): Json<SeriesCategories>) -> ApiResult<Json<Value>> {
    if b.series.len() > 10_000 || b.add.len() + b.remove.len() > 1000 {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "too many at once".into()));
    }
    let n = with_store(&st, move |s| s.set_series_categories(&b.series, &b.add, &b.remove)).await?;
    Ok(Json(json!({ "series": n })))
}

#[derive(Deserialize)]
pub struct SeriesRead {
    series: Vec<i64>,
    read: bool,
}

pub async fn mark_series_read(State(st): State<AppState>, Json(m): Json<SeriesRead>) -> ApiResult<Json<Value>> {
    if m.series.len() > 10_000 {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "too many series at once".into()));
    }
    let n = with_store(&st, move |s| s.set_series_read(&m.series, m.read)).await?;
    Ok(Json(json!({ "changed": n })))
}
