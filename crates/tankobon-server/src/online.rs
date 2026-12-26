//! Online series in the library: adding one from Browse, taking it out, asking its source again (refresh), its
//! cover, and reading its chapters online. Everything the source does runs in the sidecar; the server keeps the
//! answers (the chapter list in the index, page lists for a while, fetched pages in a disk cache), so reading a
//! chapter twice or going back a page does not ask the source again.

use crate::api::{ApiError, ApiResult, not_found, now, with_store};
use crate::sources::internal;
use crate::{AppState, answers};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use tankobon_bridge::{FetchedImage, RemoteChapter, RemoteManga, RemotePage, SeriesUpdate};
use tankobon_core::recognition::{self, Listed};
use tankobon_files::{Page, PageKind};
use tankobon_store::{RemoteChapterIn, RemoteSeriesIn, RemoteSync};

/// The extension that serves source `id`, or words saying it is gone (the series stays, its chapters too).
async fn source(st: &AppState, id: i64) -> ApiResult<(tankobon_store::SourceRow, tankobon_bridge::ExtRef)> {
    crate::sources::source(st, id).await.map_err(|e| {
        if e.0 == StatusCode::NOT_FOUND {
            ApiError(StatusCode::NOT_FOUND, "This series' source is not installed: install its extension again to read it online.".into())
        } else {
            e
        }
    })
}

/// Tachiyomi's status numbers, as the words the library uses.
const STATUS: [&str; 7] = ["unknown", "ongoing", "completed", "licensed", "publishing finished", "cancelled", "on hiatus"];

fn nonempty(s: &Option<String>) -> Option<String> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

/// A source's answer as index rows, with chapter numbers recognised from the whole list (Mihon's rules).
pub(crate) fn into_store(m: &RemoteManga, chapters: &[RemoteChapter]) -> (RemoteSeriesIn, Vec<RemoteChapterIn>) {
    let series = RemoteSeriesIn {
        url: m.url.clone(),
        title: m.title.trim().to_owned(),
        author: nonempty(&m.author),
        artist: nonempty(&m.artist),
        description: nonempty(&m.description),
        genres: m.genre.as_deref().unwrap_or("").split(',').map(str::trim).filter(|g| !g.is_empty()).collect::<Vec<_>>().join(", "),
        status: STATUS.get(usize::try_from(m.status).unwrap_or(0)).copied().unwrap_or("unknown").to_owned(),
        thumbnail_url: nonempty(&m.thumbnail_url),
        memo: m.memo.as_ref().map(Value::to_string),
    };
    // Tachiyomi's -1 is "no number"; -2 is kept, some sources mean it.
    let listed: Vec<Listed<'_>> = chapters
        .iter()
        .map(|c| Listed { name: &c.name, number: (c.chapter_number != -1.0).then_some(c.chapter_number), volume: None })
        .collect();
    let found = recognition::recognize(&series.title, &listed);
    let rows = chapters
        .iter()
        .zip(found)
        .map(|(c, n)| RemoteChapterIn {
            url: c.url.clone(),
            name: c.name.trim().to_owned(),
            uploaded_at: (c.date_upload > 0).then_some(c.date_upload / 1000),
            number: n.chapter_f64(),
            volume: n.volume_f64(),
            label: n.chapter,
            scanlator: nonempty(&c.scanlator),
            memo: c.memo.as_ref().map(Value::to_string),
        })
        .collect();
    (series, rows)
}

/// Asks source `id` about series `manga` (details and chapters in one call), or answers from memory when it was
/// asked within [`answers::SERIES`] and `fresh` is not set. Shared with the Browse series page.
pub(crate) async fn ask_series(st: &AppState, id: i64, manga: &RemoteManga, fresh: bool) -> ApiResult<SeriesUpdate> {
    let (_, r) = source(st, id).await?;
    let key = format!("update\0{id}\0{}", manga.url);
    let v = match st.answers.get(&key, answers::SERIES).filter(|_| !fresh) {
        Some(v) => v,
        None => {
            let v = st.bridge.call_value("update", json!({ "ext": r, "source": id, "manga": manga })).await?;
            st.answers.put(key, v.clone());
            v
        }
    };
    serde_json::from_value(v).map_err(internal)
}

pub(crate) async fn save(st: &AppState, id: i64, up: &SeriesUpdate, add: bool) -> ApiResult<RemoteSync> {
    let (series, chapters) = into_store(&up.manga, &up.chapters);
    with_store(st, move |s| s.sync_remote(id, &series, &chapters, add, now())).await
}

#[derive(Deserialize)]
pub struct AddBody {
    manga: RemoteManga,
    /// False: keep it in the index only (to read a chapter without adding the series), as Mihon does.
    #[serde(default = "yes")]
    add: bool,
}

fn yes() -> bool {
    true
}

/// Adds a series seen in Browse to the library: asks its source (or uses the answer the series page just got) and
/// keeps it with its chapters. Answers the series' id in the index. With `add: false` the series is kept but not put
/// in the library (reading a chapter from Browse).
pub async fn add(State(st): State<AppState>, Path(id): Path<i64>, Json(b): Json<AddBody>) -> ApiResult<Json<RemoteSync>> {
    if b.manga.url.is_empty() || b.manga.url.len() > 2000 {
        return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, "not a series of this source".into()));
    }
    let up = ask_series(&st, id, &b.manga, false).await?;
    Ok(Json(save(&st, id, &up, b.add).await?))
}

#[derive(Deserialize)]
pub struct InLibrary {
    on: bool,
}

/// Puts an online series back in the library or takes it out (its chapters and where you were are kept).
pub async fn set_in_library(State(st): State<AppState>, Path(id): Path<i64>, Json(b): Json<InLibrary>) -> ApiResult<StatusCode> {
    let ok = with_store(&st, move |s| s.set_in_library(id, b.on, now())).await?;
    if ok { Ok(StatusCode::NO_CONTENT) } else { Err(not_found("series")) }
}

/// Asks a series' source again for its details and chapters: new chapters arrive (in Updates when the series is in
/// the library) and download when the update settings say so. A series from the library folder is brought up to date by scanning the folder instead.
pub async fn refresh(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let Some(r) = with_store(&st, move |s| s.remote_series(id)).await? else {
        with_store(&st, move |s| s.series(id)).await?.ok_or_else(|| not_found("series"))?;
        let rep = crate::scan_library(&st).await.map_err(internal)?;
        return Ok(Json(json!({ "series_id": id, "new_chapters": rep.new_chapters })));
    };
    let c =
        tankobon_store::Candidate { id: r.id, source: r.source, url: r.url, title: r.title, memo: r.memo, thumbnail_url: r.thumbnail_url };
    let (sync, queued) = crate::updates::refresh_series(&st, &c).await?;
    let mut v = serde_json::to_value(sync).map_err(internal)?;
    v["queued"] = json!(queued);
    Ok(Json(v))
}

/// An online series' cover, through its source (and the same cache as Browse), when the index has an address for it.
/// Some sources' addresses stop working after a while (signed ones), so when one does, the source is asked for the series
/// again, at most as often as its answers are remembered.
pub(crate) async fn cover(st: &AppState, id: i64, width: u32) -> ApiResult<(String, Vec<u8>)> {
    let r = with_store(st, move |s| s.remote_series(id)).await?.ok_or_else(|| not_found("cover"))?;
    let url = r.thumbnail_url.ok_or_else(|| not_found("cover"))?;
    // The browse grid asks for widths up to 800; the same key means a cover seen there is not fetched again.
    let width = width.min(800);
    let failed = match crate::sources::source_cover(st, r.source, url.clone(), width).await {
        Ok(cover) => return Ok(cover),
        Err(e) => e,
    };
    let manga = RemoteManga {
        url: r.url,
        title: r.title,
        memo: r.memo.as_deref().and_then(|m| serde_json::from_str(m).ok()),
        thumbnail_url: Some(url.clone()),
        initialized: true,
        ..RemoteManga::default()
    };
    let Ok(up) = ask_series(st, r.source, &manga, false).await else { return Err(failed) };
    let Some(new) = nonempty(&up.manga.thumbnail_url).filter(|n| *n != url) else { return Err(failed) };
    let keep = new.clone();
    with_store(st, move |s| s.set_thumbnail(id, &keep)).await?;
    crate::sources::source_cover(st, r.source, new, width).await
}

/// The pages of an online chapter as its source lists them, remembered for [`answers::PAGES`] (image addresses can
/// expire, so not for good).
pub(crate) async fn page_list(st: &AppState, chapter: i64, fresh: bool) -> ApiResult<(i64, i64, Vec<RemotePage>)> {
    let c = with_store(st, move |s| s.remote_chapter(chapter)).await?.ok_or_else(|| not_found("chapter"))?;
    let (_, r) = source(st, c.source).await?;
    let key = format!("pages\0{chapter}");
    let v = match st.answers.get(&key, answers::PAGES).filter(|_| !fresh) {
        Some(v) => v,
        None => {
            let ch = RemoteChapter {
                url: c.url,
                name: c.name,
                chapter_number: -1.0,
                memo: c.memo.as_deref().and_then(|m| serde_json::from_str(m).ok()),
                ..RemoteChapter::default()
            };
            let v = st.bridge.call_value("pages", json!({ "ext": r, "source": c.source, "chapter": ch })).await?;
            st.answers.put(key, v.clone());
            v
        }
    };
    let pages: Vec<RemotePage> = serde_json::from_value(v).map_err(internal)?;
    if pages.is_empty() {
        return Err(ApiError(StatusCode::BAD_GATEWAY, "The source listed no pages for this chapter.".into()));
    }
    Ok((c.series_id, c.source, pages))
}

/// The online page cache's key for page `n` of a chapter (shared with downloads, which reuse what was read).
pub(crate) fn page_key(chapter: i64, n: usize, p: &RemotePage) -> String {
    format!("{chapter}\0{n}\0{}\0{}", p.url, p.image_url.as_deref().unwrap_or(""))
}

/// The extension serving source `id`, for calls the sidecar makes on its behalf.
pub(crate) async fn source_ext(st: &AppState, id: i64) -> ApiResult<(tankobon_store::SourceRow, tankobon_bridge::ExtRef)> {
    source(st, id).await
}

/// `GET /api/chapters/{id}/pages` for a chapter that is not on disk.
pub(crate) async fn pages(st: &AppState, chapter: i64) -> ApiResult<Json<Value>> {
    let (series, _, pages) = page_list(st, chapter, false).await?;
    let count = pages.len();
    with_store(st, move |s| s.set_page_count(chapter, count)).await?;
    Ok(Json(json!({ "series": series, "count": count, "online": true })))
}

/// Page `n` of an online chapter: from the disk cache, else fetched through the source. Answers the cached file
/// (whose path keys the decode cache, as a chapter file's does) and the page.
pub(crate) async fn page(st: &AppState, chapter: i64, n: usize) -> ApiResult<(PathBuf, Page)> {
    let (_, source_id, pages) = page_list(st, chapter, false).await?;
    let p = pages.get(n).cloned().ok_or_else(|| not_found("page"))?;
    let key = page_key(chapter, n, &p);
    let cached = st.online.path_for_key(&key);
    if let Some(bytes) = st.online.get(&cached)
        && let Some(kind) = PageKind::sniff(&bytes)
    {
        return Ok((cached, Page { kind, bytes }));
    }
    let (_, r) = source(st, source_id).await?;
    let img: FetchedImage = match st.bridge.call("image", json!({ "ext": r, "source": source_id, "page": p })).await {
        Ok(i) => i,
        // An expired image address: list the pages again once and retry.
        Err(_) => {
            let (_, _, fresh) = page_list(st, chapter, true).await?;
            let p = fresh.get(n).cloned().ok_or_else(|| not_found("page"))?;
            st.bridge.call("image", json!({ "ext": r, "source": source_id, "page": p })).await?
        }
    };
    let online = st.online.clone();
    let file = PathBuf::from(&img.path);
    tokio::task::spawn_blocking(move || {
        let bytes = std::fs::read(&file);
        let _ = std::fs::remove_file(&file);
        let bytes = bytes.map_err(internal)?;
        let kind = PageKind::sniff(&bytes)
            .ok_or_else(|| ApiError(StatusCode::BAD_GATEWAY, "The source sent something that is not an image.".into()))?;
        online.put(&cached, &bytes);
        Ok((cached, Page { kind, bytes }))
    })
    .await
    .map_err(internal)?
}

#[derive(Deserialize)]
pub struct MigrateBody {
    /// The target: a series on another source, as Browse or a search showed it.
    #[serde(deserialize_with = "id_from_string")]
    source: i64,
    manga: RemoteManga,
    #[serde(default = "yes")]
    chapters: bool,
    #[serde(default = "yes")]
    categories: bool,
    /// Keep the old series in the library too.
    #[serde(default)]
    copy: bool,
    /// Delete the old series' downloaded chapters (a move only).
    #[serde(default)]
    remove_downloads: bool,
}

/// `POST /api/series/{id}/migrate`: moves (or copies) a library series to another source. The target is asked of its
/// source first, so its chapters are current; then read state, bookmarks and categories carry over (store/migrate.rs).
pub async fn migrate(State(st): State<AppState>, Path(id): Path<i64>, Json(b): Json<MigrateBody>) -> ApiResult<Json<Value>> {
    if b.manga.url.is_empty() || b.manga.url.len() > 2000 {
        return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, "not a series of that source".into()));
    }
    with_store(&st, move |s| s.series(id)).await?.ok_or_else(|| not_found("series"))?;
    let up = ask_series(&st, b.source, &b.manga, true).await?;
    if up.chapters.is_empty() {
        return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, "The new source lists no chapters for this series.".into()));
    }
    let to = save(&st, b.source, &up, false).await?.series_id;
    let opts = tankobon_store::MigrateOptions { chapters: b.chapters, categories: b.categories, copy: b.copy };
    let done = with_store(&st, move |s| s.migrate_series(id, to, opts, now())).await?;
    let mut deleted = 0;
    if b.remove_downloads && !done.kept_old && !done.old_downloads.is_empty() {
        deleted = crate::downloads::remove_files(&st, done.old_downloads.clone()).await?;
    }
    st.events.send("update", &json!({}));
    Ok(Json(
        json!({ "series_id": done.series_id, "read": done.read, "bookmarked": done.bookmarked, "kept_old": done.kept_old, "deleted": deleted }),
    ))
}

/// A source id as the web sends it: a string (a full 64-bit number does not fit a JavaScript number), or a number.
fn id_from_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Id {
        S(String),
        N(i64),
    }
    match Id::deserialize(d)? {
        Id::S(s) => s.parse().map_err(serde::de::Error::custom),
        Id::N(n) => Ok(n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_answers_become_rows() {
        let m = RemoteManga {
            url: "/m/1".into(),
            title: " Blue Box ".into(),
            genre: Some("Romance, Sports,,".into()),
            status: 6,
            author: Some("  ".into()),
            ..RemoteManga::default()
        };
        let chapters = vec![
            RemoteChapter {
                url: "/c/2".into(),
                name: "Blue Box Ch. 2.5".into(),
                chapter_number: -1.0,
                date_upload: 1_700_000_000_000,
                ..Default::default()
            },
            RemoteChapter { url: "/c/1".into(), name: "Vol.1 Chapter 1".into(), chapter_number: 1.0, ..Default::default() },
        ];
        let (s, c) = into_store(&m, &chapters);
        assert_eq!((s.title.as_str(), s.genres.as_str(), s.status.as_str(), s.author), ("Blue Box", "Romance, Sports", "on hiatus", None));
        assert_eq!(c[0].number, Some(2.5));
        assert_eq!(c[0].uploaded_at, Some(1_700_000_000));
        assert_eq!((c[1].number, c[1].volume, c[1].uploaded_at), (Some(1.0), Some(1.0), None));
    }
}
