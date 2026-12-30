//! tankobon's HTTP server: its own API for the web UI (docs/API.md), page streaming, the embedded web UI.

use axum::extract::State;
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tankobon_files::DecodeCache;
use tankobon_store::{Store, SyncReport};

mod ahead;
mod answers;
mod api;
pub mod auth;
pub mod cleanup;
pub mod downloads;
pub mod events;
mod lookups;
mod online;
pub mod prepare;
pub mod shares;
mod sources;
pub mod suwayomi;
pub mod updates;
mod web;

/// What every handler shares. The store is one connection behind a mutex: SQLite serialises writes anyway and
/// the library's requests are small; page bytes never pass through it.
#[derive(Clone)]
pub struct AppState {
    pub store: Arc<Mutex<Store>>,
    /// The library folder tankobon owns (series folders of CBZs).
    pub library: PathBuf,
    /// JXL pages decoded for clients that cannot show JXL.
    pub decoded: Arc<DecodeCache>,
    /// At most this many pages decode at once: decoding is the only thing here that needs real memory.
    pub decode_slots: Arc<tokio::sync::Semaphore>,
    /// Folders in the library that are not series.
    pub ignore: Arc<Vec<String>>,
    /// The extension sidecar (online sources), started on demand.
    pub bridge: Arc<tankobon_bridge::Bridge>,
    /// The sidecar's own folder (its `extensions/` jars, temp files).
    pub bridge_data: PathBuf,
    /// Repository indexes as last fetched.
    pub repo_cache: PathBuf,
    /// Pages of online chapters as fetched, so reading one again does not ask the source.
    pub online: Arc<DecodeCache>,
    /// Covers of series seen while browsing, fetched through their source.
    /// Covers of the library folder, apart from pages so that reading does not push them out.
    pub covers: Arc<DecodeCache>,
    /// When the library folder was last scanned (Unix seconds): covers kept from before are checked again.
    pub scanned_at: Arc<std::sync::atomic::AtomicI64>,
    pub thumbs: Arc<DecodeCache>,
    /// Source answers remembered for a while (so going back does not start the sidecar again).
    pub answers: Arc<answers::Answers>,
    /// The download queue's live state (what is downloading, progress, pause).
    pub downloads: Arc<downloads::Downloads>,
    /// Library updates: the one running (if any), its schedule.
    pub updates: Arc<updates::Updater>,
    /// What the web UI hears about on its own (`/api/events`).
    pub events: Arc<events::Events>,
    /// Extension repositories used until the owner saves a list (from the installation, not from tankobon).
    pub default_repos: Arc<Vec<String>>,
    /// Guest links' unlock key and wrong-password limits.
    pub shares: Arc<shares::Guard>,
    /// Chapters to delete after reading, once their series is no longer being read.
    pub cleanup: Arc<cleanup::Cleanup>,
    /// Which chapters already queued the ones after them.
    pub ahead: Arc<ahead::Ahead>,
    /// Raw volumes made into library chapters: its folder, the job running, page analyses.
    pub prepare: Arc<prepare::Prepare>,
    /// How it is known who is asking.
    pub auth: Arc<auth::Auth>,
}

impl AppState {
    pub fn new(store: Store, library: PathBuf, cache_dir: PathBuf) -> Self {
        // Siblings of the page cache (which prunes everything in its own folder).
        let side = cache_dir.parent().map_or_else(|| cache_dir.clone(), std::path::Path::to_path_buf);
        let events: Arc<events::Events> = Arc::default();
        AppState {
            store: Arc::new(Mutex::new(store)),
            library,
            decoded: Arc::new(DecodeCache::new(cache_dir, 512 << 20)),
            decode_slots: Arc::new(tokio::sync::Semaphore::new(2)),
            ignore: Arc::default(),
            bridge: tankobon_bridge::Bridge::new(None),
            bridge_data: side.join("bridge"),
            repo_cache: side.join("repos"),
            covers: Arc::new(DecodeCache::new(side.join("covers"), 128 << 20)),
            scanned_at: Arc::default(),
            thumbs: Arc::new(DecodeCache::new(side.join("thumbs"), 128 << 20)),
            online: Arc::new(DecodeCache::new(side.join("online"), 512 << 20)),
            answers: Arc::default(),
            downloads: Arc::new(downloads::Downloads::new(events.clone())),
            updates: Arc::default(),
            shares: Arc::new(shares::Guard::new(side.join("share-unlock.key"))),
            cleanup: Arc::default(),
            ahead: Arc::default(),
            prepare: Arc::new(prepare::Prepare::new(None, side.join("prepare"))),
            auth: Arc::default(),
            events,
            default_repos: Arc::default(),
        }
    }

    /// With online sources: the sidecar (or None when it is not installed) and its data folder.
    /// Repositories offered until the owner saves a list; only `https://` addresses are kept.
    pub fn with_default_repos(mut self, urls: Vec<String>) -> Self {
        self.default_repos = Arc::new(urls.into_iter().filter(|u| u.starts_with("https://") && u.len() <= 500).collect());
        self
    }

    /// With folders in the library that are left alone: raw volumes kept beside the series, say.
    pub fn with_ignored(mut self, folders: Vec<String>) -> Self {
        self.ignore = Arc::new(folders);
        self
    }

    /// With a folder of raw volumes for Prepare to read. Its pages, half-done work and logs go under `work`.
    pub fn with_raw(mut self, raw: Option<PathBuf>, work: PathBuf) -> Self {
        self.prepare = Arc::new(prepare::Prepare::new(raw, work));
        self
    }

    pub fn with_auth(mut self, auth: auth::Auth) -> Self {
        self.auth = Arc::new(auth);
        self
    }

    pub fn with_bridge(mut self, cfg: Option<tankobon_bridge::BridgeConfig>, bridge_data: PathBuf, repo_cache: PathBuf) -> Self {
        self.bridge = tankobon_bridge::Bridge::new(cfg);
        self.bridge_data = bridge_data;
        self.repo_cache = repo_cache;
        self
    }
}

/// Scans the library folder and brings the index in line with it.
pub async fn scan_library(st: &AppState) -> Result<SyncReport, String> {
    let (root, ignore) = (st.library.clone(), st.ignore.clone());
    let store = st.store.clone();
    let scanned_at = st.scanned_at.clone();
    tokio::task::spawn_blocking(move || {
        let scan = tankobon_files::scan_library(&root, &ignore).map_err(|e| format!("{}: {e}", root.display()))?;
        scanned_at.store(api::now(), std::sync::atomic::Ordering::Relaxed);
        let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.sync_downloaded(&scan, api::now()).map_err(|e| e.to_string())?;
        s.sync_local(&scan, api::now()).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Text only, and not the smallest answers. Pages, covers, fonts and chapter files are compressed already, and the event
/// stream must not wait for a buffer to fill.
fn worth_compressing(_: axum::http::StatusCode, _: axum::http::Version, h: &axum::http::HeaderMap, _: &axum::http::Extensions) -> bool {
    let text = |t: &str| ["application/json", "text/javascript", "text/css", "text/html", "image/svg+xml"].iter().any(|k| t.starts_with(k));
    let small = h.get(axum::http::header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse::<u64>().ok()).is_some_and(|n| n < 1024);
    !small && h.get(axum::http::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(text)
}

#[derive(Serialize)]
struct About {
    name: &'static str,
    version: &'static str,
    schema: usize,
    library: u64,
}

async fn about(State(st): State<AppState>) -> Json<serde_json::Value> {
    let st = st.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let body = About {
        name: "tankobon",
        version: env!("CARGO_PKG_VERSION"),
        schema: st.schema_version().unwrap_or(0),
        library: st.library_count().unwrap_or(0),
    };
    Json(serde_json::to_value(body).unwrap_or_default())
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/api/about", get(about))
        .route("/api/me", get(api::me))
        .route("/api/library", get(api::library))
        .route("/api/library/scan", post(api::scan))
        .route("/api/updates", get(api::updates))
        .route("/api/updates/seen", post(updates::seen))
        .route("/api/library/update", get(updates::status).post(updates::run).delete(updates::cancel))
        .route("/api/library/update/settings", put(updates::set_settings))
        .route("/api/downloads", get(downloads::list).post(downloads::enqueue).delete(downloads::dequeue))
        .route("/api/downloads/move", post(downloads::move_item))
        .route("/api/downloads/pause", post(downloads::pause))
        .route("/api/downloads/files", delete(downloads::delete_files))
        .route("/api/events", get(events::stream))
        .route("/api/history", get(api::history).delete(api::clear_history))
        .route("/api/history/{id}", delete(api::forget_history))
        .route("/api/categories", get(api::categories).post(api::create_category))
        .route("/api/categories/order", put(api::reorder_categories))
        .route("/api/categories/{id}", patch(api::update_category).delete(api::delete_category))
        .route("/api/series/categories", post(api::set_series_categories))
        .route("/api/series/read", post(api::mark_series_read))
        .route("/api/series/{id}", get(api::series))
        .route("/api/series/{id}/library", put(online::set_in_library))
        .route("/api/series/{id}/refresh", post(online::refresh))
        .route("/api/series/{id}/migrate", post(online::migrate))
        .route("/api/series/{id}/auto-download", put(updates::set_auto_download))
        .route("/api/series/{id}/interval", put(updates::set_interval))
        .route("/api/series/{id}/cover", get(api::cover))
        .route("/api/series/{id}/reader", put(api::set_reader_options))
        .route("/api/series/{id}/chapter-view", put(api::set_chapter_view))
        .route("/api/chapters/read", post(api::mark_read))
        .route("/api/chapters/{id}/pages", get(api::pages))
        .route("/api/chapters/{id}/pages/{n}", get(api::page))
        .route("/api/chapters/{id}/progress", put(api::progress))
        .route("/api/chapters/{id}/bookmark", put(api::bookmark))
        .route("/api/chapters/{id}/notes/{page}", put(api::write_notes))
        .route("/api/notes", get(api::notes))
        .route("/api/shares", get(shares::list))
        .route("/api/shares/{token}", patch(shares::update).delete(shares::delete))
        .route("/api/series/{id}/shares", post(shares::create))
        .route("/api/chapters/{id}/file", get(shares::owner_chapter_file))
        .route("/s/{token}/api/share", get(shares::info))
        .route("/s/{token}/api/unlock", post(shares::unlock))
        .route("/s/{token}/api/download", get(shares::series_zip))
        .route("/s/{token}/api/series/{id}", get(shares::series))
        .route("/s/{token}/api/series/{id}/cover", get(shares::cover))
        .route("/s/{token}/api/chapters/{id}/pages", get(shares::pages))
        .route("/s/{token}/api/chapters/{id}/pages/{n}", get(shares::page))
        .route("/s/{token}/api/chapters/{id}/file", get(shares::chapter_file))
        .route("/api/extensions", get(sources::extensions))
        .route("/api/extensions/repos", get(sources::set_repos_get).put(sources::set_repos))
        .route("/api/extensions/{pkg}", post(sources::install).delete(sources::uninstall))
        .route("/api/extensions/{pkg}/icon", get(sources::icon))
        .route("/api/sources", get(sources::sources))
        .route("/api/sources/{id}/pin", put(sources::pin))
        .route("/api/sources/{id}/browse", get(sources::browse))
        .route("/api/sources/{id}/search", post(sources::search))
        .route("/api/sources/{id}/filters", get(sources::filters))
        .route("/api/sources/{id}/series", post(sources::remote_series))
        .route("/api/sources/{id}/library", post(online::add))
        .route("/api/sources/{id}/thumb", get(sources::thumb))
        .route("/api/prepare", get(prepare::overview))
        .route("/api/prepare/folder", get(prepare::folder))
        .route("/api/prepare/scan", post(prepare::scan))
        .route("/api/prepare/plan", post(prepare::plan))
        .route("/api/prepare/titles", post(prepare::titles))
        .route("/api/prepare/titles/read", post(prepare::read_titles))
        .route("/api/prepare/analysis", post(prepare::analysis))
        .route("/api/prepare/contents", post(prepare::contents))
        .route("/api/prepare/page", get(prepare::page))
        .route("/api/prepare/jobs", post(prepare::add))
        .route("/api/prepare/jobs/{id}", delete(prepare::remove))
        .route("/api/prepare/jobs/{id}/log", get(prepare::log))
        .route("/api/prepare/jobs/{id}/options", get(prepare::options))
        .route("/api/prepare/jobs/{id}/pause", post(prepare::pause))
        .route("/api/prepare/jobs/{id}/resume", post(prepare::resume))
        .route("/api/prepare/jobs/{id}/restart", post(prepare::restart))
        .merge(suwayomi::routes())
        .fallback(web::serve)
        .layer(axum::middleware::from_fn_with_state(state.clone(), auth::check))
        .layer(tower_http::compression::CompressionLayer::new().compress_when(worth_compressing))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use http_body_util::BodyExt;
    use std::io::Write;
    use tower::ServiceExt;

    pub(crate) struct Fixture {
        _dir: tempfile::TempDir,
        pub(crate) state: AppState,
    }

    /// A `cover.jpg` that is really an AVIF goes out as what it is, and one a browser kept is shown while it asks again.
    #[tokio::test]
    async fn a_cover_is_what_its_bytes_say() {
        let f = fixture().await;
        let avif = b"\0\0\0\x1cftypavif\0\0\0\0";
        std::fs::write(f.state.library.join("Alpha/cover.jpg"), avif).expect("write");
        scan_library(&f.state).await.expect("scan");
        let id = f.state.store.lock().expect("lock").library(0).expect("library")[0].id;
        let req = Request::get(format!("/api/series/{id}/cover?w=200")).body(Body::empty()).expect("request");
        let r = router(f.state.clone()).oneshot(req).await.expect("answer");
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers()[header::CONTENT_TYPE], "image/avif");
        assert!(r.headers()[header::CACHE_CONTROL].to_str().expect("text").contains("stale-while-revalidate"));
        assert_eq!(r.into_body().collect().await.expect("body").to_bytes().as_ref(), avif);
    }

    /// A cover seen before is answered without the library (its disk may sleep); after a scan a new one takes its place.
    #[tokio::test]
    async fn a_cover_is_kept_until_a_scan_finds_another() {
        let f = fixture().await;
        let file = f.state.library.join("Alpha/cover.png");
        let png = |shade: u8| {
            let mut out = std::io::Cursor::new(Vec::new());
            image::RgbImage::from_pixel(8, 12, image::Rgb([shade; 3])).write_to(&mut out, image::ImageFormat::Png).expect("png");
            out.into_inner()
        };
        let (old, new) = (png(10), png(200));
        std::fs::write(&file, &old).expect("write");
        scan_library(&f.state).await.expect("scan");
        let id = f.state.store.lock().expect("lock").library(0).expect("library")[0].id;
        let ask = || async {
            let req = Request::get(format!("/api/series/{id}/cover?w=200")).body(Body::empty()).expect("request");
            let r = router(f.state.clone()).oneshot(req).await.expect("answer");
            r.into_body().collect().await.expect("body").to_bytes().to_vec()
        };
        assert_eq!(ask().await, old);
        std::fs::remove_file(&file).expect("remove");
        assert_eq!(ask().await, old, "not read from the library again");
        std::fs::write(&file, [new.as_slice(), b"longer"].concat()).expect("write");
        f.state.scanned_at.store(i64::MAX, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(ask().await, old, "the one it has first");
        for _ in 0..100 {
            if ask().await != old {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("the new cover never came");
    }

    #[tokio::test]
    async fn text_is_compressed_and_pictures_are_not() {
        let f = fixture().await;
        let page = "x".repeat(4000);
        let app = Router::new()
            .route("/json", axum::routing::get(move || async move { ([(header::CONTENT_TYPE, "application/json")], page) }))
            .route("/jpeg", axum::routing::get(|| async { ([(header::CONTENT_TYPE, "image/jpeg")], vec![0u8; 4000]) }))
            .route("/events", axum::routing::get(|| async { ([(header::CONTENT_TYPE, "text/event-stream")], "data: 1\n\n".repeat(500)) }))
            .layer(tower_http::compression::CompressionLayer::new().compress_when(worth_compressing))
            .with_state(f.state.clone());
        for (path, packed) in [("/json", true), ("/jpeg", false), ("/events", false)] {
            let req = Request::get(path).header(header::ACCEPT_ENCODING, "gzip").body(Body::empty()).expect("request");
            let r = app.clone().oneshot(req).await.expect("answer");
            assert_eq!(r.headers().contains_key(header::CONTENT_ENCODING), packed, "{path}");
        }
    }

    /// A library with one series of two CBZ chapters.
    pub(crate) async fn fixture() -> Fixture {
        let dir = tempfile::tempdir().expect("tempdir");
        let lib = dir.path().join("library");
        std::fs::create_dir_all(lib.join("Alpha")).expect("mkdir");
        for (c, pages) in [("Chapter 1.cbz", ["1.jpg", "2.jpg"]), ("Chapter 2.cbz", ["1.jpg", "2.jpg"])] {
            let mut z = zip::ZipWriter::new(std::fs::File::create(lib.join("Alpha").join(c)).expect("create"));
            for p in pages {
                z.start_file(p, zip::write::SimpleFileOptions::default()).expect("start");
                z.write_all(format!("{c}/{p}").as_bytes()).expect("write");
            }
            z.finish().expect("finish");
        }
        let state = AppState::new(Store::memory().expect("store"), lib, dir.path().join("cache"));
        scan_library(&state).await.expect("scan");
        Fixture { _dir: dir, state }
    }

    pub(crate) async fn call(st: &AppState, req: Request<Body>) -> (StatusCode, Vec<u8>) {
        let r = router(st.clone()).oneshot(req).await.expect("response");
        let status = r.status();
        (status, r.into_body().collect().await.expect("body").to_bytes().to_vec())
    }

    pub(crate) async fn get(st: &AppState, path: &str) -> (StatusCode, String) {
        let (s, b) = call(st, Request::get(path).body(Body::empty()).expect("request")).await;
        (s, String::from_utf8_lossy(&b).into_owned())
    }

    fn json(b: &str) -> serde_json::Value {
        serde_json::from_str(b).expect("json")
    }

    pub(crate) fn jb(b: &[u8]) -> serde_json::Value {
        serde_json::from_slice(b).expect("json")
    }

    #[tokio::test]
    async fn health_about_and_unknown_api_paths() {
        let f = fixture().await;
        assert_eq!(get(&f.state, "/health").await, (StatusCode::OK, "ok".into()));
        let (s, b) = get(&f.state, "/api/about").await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(json(&b)["library"], 1);
        let (s, b) = get(&f.state, "/api/nope").await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        assert!(b.starts_with('{'), "{b}");
        // Any other path is the app (it routes in the browser).
        assert_eq!(get(&f.state, "/library").await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn notes_on_pages_the_newest_stays() {
        let f = fixture().await;
        let lib = json(&get(&f.state, "/api/library").await.1);
        let s = json(&get(&f.state, &format!("/api/series/{}", lib["series"][0]["id"])).await.1);
        let ch = s["chapters"][1]["id"].as_i64().expect("chapter id");
        let write = async |ch: i64, page: i64, body: &str| {
            let req = Request::put(format!("/api/chapters/{ch}/notes/{page}")).header(header::CONTENT_TYPE, "application/json");
            call(&f.state, req.body(Body::from(body.to_owned())).expect("request")).await
        };
        let kept = |a: (StatusCode, Vec<u8>)| (a.0, jb(&a.1)["kept"].clone());
        assert_eq!(kept(write(ch, 1, r#"{"at":20,"strokes":[{"width":4}]}"#).await), (StatusCode::OK, true.into()));
        assert_eq!(kept(write(ch, 0, r#"{"at":5,"strokes":[{"width":1}]}"#).await), (StatusCode::OK, true.into()));
        assert_eq!(kept(write(ch, 1, r#"{"at":10,"strokes":[]}"#).await), (StatusCode::OK, false.into()));
        assert_eq!(write(ch + 100, 1, r#"{"at":10,"strokes":[]}"#).await.0, StatusCode::NOT_FOUND);
        assert_eq!(write(ch, 1, r#"{"at":30,"strokes":{}}"#).await.0, StatusCode::UNPROCESSABLE_ENTITY);

        let all = json(&get(&f.state, "/api/notes").await.1);
        assert_eq!(all["pages"].as_array().expect("pages").len(), 2);
        assert_eq!((&all["pages"][0]["page"], &all["pages"][0]["strokes"][0]["width"]), (&1.into(), &4.into()));
        assert_eq!((&all["pages"][0]["series"], &all["pages"][0]["chapter"]), (&"Alpha".into(), &"Chapter 2".into()));

        // Wiped later: told again, as an empty page.
        assert_eq!(kept(write(ch, 1, r#"{"at":30,"strokes":[]}"#).await), (StatusCode::OK, true.into()));
        let new = json(&get(&f.state, &format!("/api/notes?since={}", all["latest"])).await.1);
        assert_eq!(new["pages"].as_array().expect("pages").len(), 1);
        assert_eq!((&new["pages"][0]["page"], &new["pages"][0]["strokes"]), (&1.into(), &serde_json::json!([])));
        assert_eq!(new["pages"][0]["seq"], new["latest"]);
    }

    #[tokio::test]
    async fn library_series_pages_and_progress() {
        let f = fixture().await;
        let lib = json(&get(&f.state, "/api/library").await.1);
        assert_eq!(lib["series"][0]["title"], "Alpha");
        assert_eq!(lib["series"][0]["unread"], 2);
        let id = lib["series"][0]["id"].as_i64().expect("id");

        let s = json(&get(&f.state, &format!("/api/series/{id}")).await.1);
        let ch = s["chapters"][1]["id"].as_i64().expect("chapter id");
        assert_eq!(s["chapters"][1]["name"], "Chapter 2");

        let p = json(&get(&f.state, &format!("/api/chapters/{ch}/pages")).await.1);
        assert_eq!(p["count"], 2);
        let (st, body) = get(&f.state, &format!("/api/chapters/{ch}/pages/1")).await;
        assert_eq!((st, body.as_str()), (StatusCode::OK, "Chapter 2.cbz/2.jpg"));
        assert_eq!(get(&f.state, &format!("/api/chapters/{ch}/pages/9")).await.0, StatusCode::NOT_FOUND);

        let (cs, cover) = get(&f.state, &format!("/api/series/{id}/cover")).await;
        assert_eq!((cs, cover.as_str()), (StatusCode::OK, "Chapter 1.cbz/1.jpg"));

        let put = Request::put(format!("/api/chapters/{ch}/progress"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"page":1,"finished":true}"#))
            .expect("request");
        assert_eq!(call(&f.state, put).await.0, StatusCode::NO_CONTENT);
        let lib = json(&get(&f.state, "/api/library").await.1);
        assert_eq!(lib["series"][0]["unread"], 1);
        assert_eq!(get(&f.state, "/api/series/999").await.0, StatusCode::NOT_FOUND);
    }

    pub(crate) fn send(method: &str, path: &str, body: &str) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(path)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .expect("request")
    }

    #[tokio::test]
    async fn categories_and_shelves() {
        let f = fixture().await;
        let (s, b) = call(&f.state, send("POST", "/api/categories", r#"{"name":"Reading"}"#)).await;
        assert_eq!(s, StatusCode::CREATED);
        let cat = json(&String::from_utf8_lossy(&b))["id"].as_i64().expect("id");
        let (s, b) = call(&f.state, send("POST", "/api/categories", r#"{"name":"reading"}"#)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(String::from_utf8_lossy(&b).contains("already"));
        let id = json(&get(&f.state, "/api/library").await.1)["series"][0]["id"].as_i64().expect("id");
        let body = format!(r#"{{"series":[{id}],"add":[{cat}]}}"#);
        assert_eq!(call(&f.state, send("POST", "/api/series/categories", &body)).await.0, StatusCode::OK);
        assert_eq!(json(&get(&f.state, "/api/library").await.1)["series"][0]["categories"][0], cat);
        let patch = send("PATCH", &format!("/api/categories/{cat}"), r#"{"sort":"unread:desc"}"#);
        assert_eq!(call(&f.state, patch).await.0, StatusCode::NO_CONTENT);
        let c = json(&get(&f.state, "/api/categories").await.1);
        assert_eq!((c["categories"][0]["count"].as_i64(), c["categories"][0]["sort"].as_str()), (Some(1), Some("unread:desc")));
        let del = Request::delete(format!("/api/categories/{cat}")).body(Body::empty()).expect("request");
        assert_eq!(call(&f.state, del).await.0, StatusCode::NO_CONTENT);
        assert_eq!(call(&f.state, send("PATCH", &format!("/api/categories/{cat}"), r#"{"name":"x"}"#)).await.0, StatusCode::NOT_FOUND);
        let (s, b) = call(&f.state, send("POST", "/api/series/read", &format!(r#"{{"series":[{id}],"read":true}}"#))).await;
        assert_eq!((s, json(&String::from_utf8_lossy(&b))["changed"].as_i64()), (StatusCode::OK, Some(2)));
        assert_eq!(json(&get(&f.state, "/api/library").await.1)["series"][0]["unread"], 0);
    }

    #[tokio::test]
    async fn jxl_pages_go_as_they_are_when_accepted_and_as_jpeg_otherwise() {
        let f = fixture().await;
        let jxl = include_bytes!("../../tankobon-files/tests/data/page.jxl");
        let mut z = zip::ZipWriter::new(std::fs::File::create(f.state.library.join("Alpha/Chapter 3.cbz")).expect("create"));
        z.start_file("001.jxl", zip::write::SimpleFileOptions::default()).expect("start");
        z.write_all(jxl).expect("write");
        z.finish().expect("finish");
        scan_library(&f.state).await.expect("scan");
        let id = json(&get(&f.state, "/api/library").await.1)["series"][0]["id"].as_i64().expect("id");
        let ch = json(&get(&f.state, &format!("/api/series/{id}")).await.1)["chapters"][2]["id"].as_i64().expect("chapter");
        let url = format!("/api/chapters/{ch}/pages/0?w=32");

        let r = router(f.state.clone())
            .oneshot(Request::get(&url).header(header::ACCEPT, "image/jxl,image/avif,image/*").body(Body::empty()).expect("request"))
            .await
            .expect("response");
        assert_eq!(r.headers()[header::CONTENT_TYPE], "image/jxl");
        assert_eq!(r.into_body().collect().await.expect("body").to_bytes().as_ref(), jxl.as_slice());

        for _ in 0..2 {
            // The second time comes from the decode cache.
            let r = router(f.state.clone())
                .oneshot(Request::get(&url).header(header::ACCEPT, "image/avif,image/webp,*/*").body(Body::empty()).expect("request"))
                .await
                .expect("response");
            assert_eq!(r.headers()[header::CONTENT_TYPE], "image/jpeg");
            assert_eq!(r.headers()[header::VARY], "Accept");
            let b = r.into_body().collect().await.expect("body").to_bytes();
            assert_eq!(&b[..2], &[0xFF, 0xD8]);
        }
        // For an e-ink reader; it does not get the JPEG from the cache.
        let r = router(f.state.clone())
            .oneshot(Request::get(format!("{url}&as=grey")).body(Body::empty()).expect("request"))
            .await
            .expect("response");
        assert_eq!(r.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(&r.into_body().collect().await.expect("body").to_bytes()[1..4], b"PNG");
    }

    #[tokio::test]
    async fn an_online_series_without_its_extension() {
        let f = fixture().await;
        let big: i64 = 2_499_283_573_021_220_255;
        let id = {
            let mut s = f.state.store.lock().expect("store");
            let series =
                tankobon_store::RemoteSeriesIn { url: "/m/1".into(), title: "Blue".into(), status: "ongoing".into(), ..Default::default() };
            let ch =
                tankobon_store::RemoteChapterIn { url: "/c/1".into(), name: "Chapter 1".into(), number: Some(1.0), ..Default::default() };
            s.sync_remote(big, &series, &[ch], true, 1000).expect("sync").series_id
        };
        let b = json(&get(&f.state, &format!("/api/series/{id}")).await.1);
        // 64-bit source ids travel as strings; the extension is not installed, so there is no source.
        assert_eq!(b["series"]["source"], big.to_string());
        assert!(b["source"].is_null());
        let ch = b["chapters"][0]["id"].as_i64().expect("chapter");
        assert_eq!(b["chapters"][0]["url"], "/c/1");
        let (s, body) = get(&f.state, &format!("/api/chapters/{ch}/pages")).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        assert!(body.contains("not installed"), "{body}");
        assert_eq!(get(&f.state, &format!("/api/series/{id}/cover")).await.0, StatusCode::NOT_FOUND);
        let lib = json(&get(&f.state, "/api/library").await.1);
        assert_eq!(lib["series"].as_array().expect("series").len(), 2);
        let off = send("PUT", &format!("/api/series/{id}/library"), r#"{"on":false}"#);
        assert_eq!(call(&f.state, off).await.0, StatusCode::NO_CONTENT);
        assert_eq!(json(&get(&f.state, "/api/library").await.1)["series"].as_array().expect("series").len(), 1);
        let local = json(&get(&f.state, "/api/library").await.1)["series"][0]["id"].as_i64().expect("id");
        let refuse = send("PUT", &format!("/api/series/{local}/library"), r#"{"on":false}"#);
        assert_eq!(call(&f.state, refuse).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        let refresh = send("POST", &format!("/api/series/{id}/refresh"), "{}");
        assert_eq!(call(&f.state, refresh).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn the_download_queue_and_downloaded_files() {
        let f = fixture().await;
        let id = {
            let mut s = f.state.store.lock().expect("store");
            let series =
                tankobon_store::RemoteSeriesIn { url: "/m/1".into(), title: "Blue".into(), status: "ongoing".into(), ..Default::default() };
            let ch: Vec<_> = (1..=3)
                .rev()
                .map(|i| tankobon_store::RemoteChapterIn {
                    url: format!("/c/{i}"),
                    name: format!("Chapter {i}"),
                    number: Some(f64::from(i)),
                    ..Default::default()
                })
                .collect();
            s.sync_remote(7, &series, &ch, true, 1000).expect("sync").series_id
        };
        let q = send("POST", "/api/downloads", &format!(r#"{{"series":{id},"which":"all"}}"#));
        assert_eq!(jb(&call(&f.state, q).await.1)["queued"], 3);
        let list = json(&get(&f.state, "/api/downloads").await.1);
        let items = list["items"].as_array().expect("items");
        assert_eq!(
            items.iter().map(|i| i["chapter_name"].as_str().unwrap_or("")).collect::<Vec<_>>(),
            ["Chapter 1", "Chapter 2", "Chapter 3"]
        );
        assert_eq!(
            (items[0]["source"].as_str(), items[0]["state"].as_str(), list["paused"].as_bool()),
            (Some("7"), Some("queued"), Some(false))
        );
        let last = items[2]["chapter_id"].as_i64().expect("id");
        let mv = send("POST", "/api/downloads/move", &format!(r#"{{"chapter":{last},"top":true}}"#));
        assert_eq!(call(&f.state, mv).await.0, StatusCode::NO_CONTENT);
        assert_eq!(json(&get(&f.state, "/api/downloads").await.1)["items"][0]["chapter_id"], last);
        let rm = send("DELETE", "/api/downloads", &format!(r#"{{"chapters":[{last}]}}"#));
        assert_eq!(jb(&call(&f.state, rm).await.1)["removed"], 1);
        let pause = send("POST", "/api/downloads/pause", r#"{"paused":true}"#);
        assert_eq!(call(&f.state, pause).await.0, StatusCode::NO_CONTENT);
        assert_eq!(json(&get(&f.state, "/api/downloads").await.1)["paused"], true);

        // A chapter as a finished download leaves it: a file in the series' folder, named in its series.json.
        let first = items[0]["chapter_id"].as_i64().expect("id");
        let dir = f.state.library.join("Blue");
        std::fs::create_dir_all(&dir).expect("dir");
        tankobon_files::write_cbz(&dir, "Chapter 1_aaaaaa.cbz", &[], "<ComicInfo/>").expect("cbz");
        f.state.store.lock().expect("store").download_done(first, "Blue", "Chapter 1_aaaaaa.cbz", 0).expect("done");
        downloads_json(&f.state, id).await;
        // A scan keeps it an online series with that chapter downloaded (not a second, library-folder series).
        crate::scan_library(&f.state).await.expect("scan");
        let lib = json(&get(&f.state, "/api/library").await.1);
        let lib = lib["series"].as_array().expect("series");
        assert_eq!(lib.len(), 2);
        assert!(lib.iter().any(|s| s["id"] == id && s["downloaded"] == 1), "{lib:?}");
        let del = send("DELETE", "/api/downloads/files", &format!(r#"{{"chapters":[{first}]}}"#));
        assert_eq!(jb(&call(&f.state, del).await.1)["deleted"], 1);
        assert!(!dir.join("Chapter 1_aaaaaa.cbz").exists());
        let meta: tankobon_files::SeriesMeta =
            serde_json::from_slice(&std::fs::read(dir.join("series.json")).expect("json")).expect("meta");
        assert!(meta.chapters.is_empty() && meta.remote() == Some((7, "/m/1")));
    }

    #[tokio::test]
    async fn delete_after_read_waits_for_the_reader_to_close() {
        let f = fixture().await;
        let chapters = {
            let mut s = f.state.store.lock().expect("store");
            let series = tankobon_store::RemoteSeriesIn { url: "/m/9".into(), title: "Red".into(), ..Default::default() };
            let ch: Vec<_> = (1..=4)
                .rev()
                .map(|i| tankobon_store::RemoteChapterIn { url: format!("/c/{i}"), name: format!("Chapter {i}"), ..Default::default() })
                .collect();
            let id = s.sync_remote(7, &series, &ch, true, 1000).expect("sync").series_id;
            s.chapters(id).expect("chapters").iter().map(|c| c.id).collect::<Vec<i64>>()
        };
        let dir = f.state.library.join("Red");
        std::fs::create_dir_all(&dir).expect("dir");
        for (k, c) in chapters.iter().enumerate() {
            let name = format!("Chapter {}.cbz", k + 1);
            tankobon_files::write_cbz(&dir, &name, &[], "<ComicInfo/>").expect("cbz");
            f.state.store.lock().expect("store").download_done(*c, "Red", &name, 0).expect("done");
        }
        let finish = |c: i64| send("PUT", &format!("/api/chapters/{c}/progress"), r#"{"page":0,"finished":true}"#);
        let files = || chapters.iter().filter(|c| f.state.store.lock().expect("s").downloaded_files(&[**c]).expect("f").len() == 1).count();

        // Off by default: finishing chapters deletes nothing.
        assert_eq!(call(&f.state, finish(chapters[0])).await.0, StatusCode::NO_CONTENT);
        assert_eq!(crate::cleanup::sweep(&f.state, i64::MAX).await.expect("sweep"), 0);

        // One behind: finishing chapter 2 frees chapter 1, but only once the series has gone quiet.
        let put = send("PUT", "/api/library/update/settings", r#"{"delete_after_read":1,"delete_on_mark_read":true}"#);
        assert_eq!(call(&f.state, put).await.0, StatusCode::OK);
        assert_eq!(call(&f.state, finish(chapters[1])).await.0, StatusCode::NO_CONTENT);
        assert_eq!(crate::cleanup::sweep(&f.state, crate::api::now()).await.expect("sweep"), 0);
        assert_eq!(crate::cleanup::sweep(&f.state, crate::api::now() + crate::cleanup::QUIET).await.expect("sweep"), 1);
        assert_eq!(files(), 3);
        assert!(!dir.join("Chapter 1.cbz").exists());

        // Going back to the chapter that was to be deleted keeps it.
        assert_eq!(call(&f.state, finish(chapters[2])).await.0, StatusCode::NO_CONTENT);
        let back = send("PUT", &format!("/api/chapters/{}/progress", chapters[1]), r#"{"page":3}"#);
        assert_eq!(call(&f.state, back).await.0, StatusCode::NO_CONTENT);
        assert_eq!(crate::cleanup::sweep(&f.state, i64::MAX).await.expect("sweep"), 0);

        // Marked read by hand: deleted at once, except a bookmarked chapter.
        let bm = send("PUT", &format!("/api/chapters/{}/bookmark", chapters[3]), r#"{"on":true}"#);
        assert_eq!(call(&f.state, bm).await.0, StatusCode::NO_CONTENT);
        let mark = send("POST", "/api/chapters/read", &format!(r#"{{"ids":[{},{}],"read":true}}"#, chapters[2], chapters[3]));
        assert_eq!(jb(&call(&f.state, mark).await.1)["deleted"], 1);
        assert_eq!(files(), 2);
        assert!(dir.join("Chapter 4.cbz").exists() && dir.join("series.json").exists());
    }

    #[tokio::test]
    async fn reading_a_download_queues_the_next_chapters_once() {
        let f = fixture().await;
        let chapters = {
            let mut s = f.state.store.lock().expect("store");
            let series = tankobon_store::RemoteSeriesIn { url: "/m/8".into(), title: "Green".into(), ..Default::default() };
            let ch: Vec<_> = (1..=4)
                .rev()
                .map(|i| tankobon_store::RemoteChapterIn { url: format!("/c/{i}"), name: format!("Chapter {i}"), ..Default::default() })
                .collect();
            let id = s.sync_remote(7, &series, &ch, true, 1000).expect("sync").series_id;
            let ids = s.chapters(id).expect("chapters").iter().map(|c| c.id).collect::<Vec<i64>>();
            s.download_done(ids[0], "Green", "1.cbz", 20).expect("done");
            ids
        };
        let turn = |page: i64| send("PUT", &format!("/api/chapters/{}/progress", chapters[0]), &format!(r#"{{"page":{page}}}"#));
        let queue = || f.state.store.lock().expect("s").queue().expect("q").iter().map(|q| q.chapter_id).collect::<Vec<i64>>();

        // Off by default.
        assert_eq!(call(&f.state, turn(10)).await.0, StatusCode::NO_CONTENT);
        assert!(queue().is_empty());
        // On: nothing in the first quarter, then the next two.
        let put = send("PUT", "/api/library/update/settings", r#"{"download_ahead":2}"#);
        assert_eq!(call(&f.state, put).await.0, StatusCode::OK);
        assert_eq!(call(&f.state, turn(2)).await.0, StatusCode::NO_CONTENT);
        assert!(queue().is_empty());
        assert_eq!(call(&f.state, turn(5)).await.0, StatusCode::NO_CONTENT);
        assert_eq!(queue(), chapters[1..3]);
        // Taken out of the queue by hand: the next page does not bring it back.
        f.state.store.lock().expect("s").dequeue(Some(&chapters[1..2])).expect("dequeue");
        assert_eq!(call(&f.state, turn(6)).await.0, StatusCode::NO_CONTENT);
        assert_eq!(queue(), chapters[2..3]);
    }

    #[tokio::test]
    async fn library_update_settings_run_and_report() {
        let f = fixture().await;
        let id = {
            let mut s = f.state.store.lock().expect("store");
            let series =
                tankobon_store::RemoteSeriesIn { url: "/m/1".into(), title: "Blue".into(), status: "ongoing".into(), ..Default::default() };
            let ch = [tankobon_store::RemoteChapterIn { url: "/c/1".into(), name: "Chapter 1".into(), ..Default::default() }];
            s.sync_remote(7, &series, &ch, true, 1000).expect("sync").series_id
        };
        let st = json(&get(&f.state, "/api/library/update").await.1);
        assert_eq!((st["settings"]["interval_hours"].as_u64(), st["running"].is_null()), (Some(24), true));
        // Settings are brought into range.
        let put = send("PUT", "/api/library/update/settings", r#"{"interval_hours":1,"auto_download":true,"smart":false}"#);
        let saved = jb(&call(&f.state, put).await.1);
        assert_eq!((saved["interval_hours"].as_u64(), saved["auto_download"].as_bool()), (Some(6), Some(true)));
        // A series' own choices show on its page.
        let put = send("PUT", &format!("/api/series/{id}/auto-download"), r#"{"on":false}"#);
        assert_eq!(call(&f.state, put).await.0, StatusCode::NO_CONTENT);
        let put = send("PUT", &format!("/api/series/{id}/interval"), r#"{"days":3}"#);
        assert_eq!(call(&f.state, put).await.0, StatusCode::NO_CONTENT);
        let detail = json(&get(&f.state, &format!("/api/series/{id}")).await.1)["series"].clone();
        assert_eq!(
            (detail["auto_download"].as_bool(), detail["fetch_interval"].as_i64(), detail["interval_set"].as_bool()),
            (Some(false), Some(3), Some(true))
        );

        // Its source is not installed: the update reports it as an error and goes on.
        assert_eq!(call(&f.state, send("POST", "/api/library/update", "{}")).await.0, StatusCode::ACCEPTED);
        let mut report = serde_json::Value::Null;
        for _ in 0..100 {
            let st = json(&get(&f.state, "/api/library/update").await.1);
            if st["running"].is_null() && !st["last"].is_null() {
                report = st;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        let last = &report["last"];
        assert_eq!((last["trigger"].as_str(), last["total"].as_u64(), last["checked"].as_u64()), (Some("manual"), Some(1), Some(1)));
        assert_eq!(last["errors"][0]["title"], "Blue");
        assert!(last["errors"][0]["error"].as_str().is_some_and(|e| e.contains("not installed")), "{last}");
        assert!(report["next_run"].as_i64().is_some());
        // Nothing to cancel now; the badge counts from when Updates was looked at.
        assert_eq!(call(&f.state, send("DELETE", "/api/library/update", "")).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&f.state, send("POST", "/api/updates/seen", "")).await.0, StatusCode::NO_CONTENT);
        assert_eq!(json(&get(&f.state, "/api/updates").await.1)["unseen"], 0);
    }

    async fn downloads_json(st: &AppState, id: i64) {
        assert!(crate::downloads::rewrite_series_json(st, id, "Blue").await.is_ok());
    }

    /// A guest request: the share's unlock cookie, if any.
    fn guest(path: &str, cookie: Option<&str>) -> Request<Body> {
        let mut b = Request::get(path);
        if let Some(c) = cookie {
            b = b.header(header::COOKIE, c);
        }
        b.body(Body::empty()).expect("request")
    }

    #[tokio::test]
    async fn guest_links_password_scope_download_and_expiry() {
        let f = fixture().await;
        let lib = json(&get(&f.state, "/api/library").await.1);
        let id = lib["series"][0]["id"].as_i64().expect("id");
        let s = json(&get(&f.state, &format!("/api/series/{id}")).await.1);
        let ch = s["chapters"][0]["id"].as_i64().expect("chapter");

        let (st, b) = call(
            &f.state,
            send("POST", &format!("/api/series/{id}/shares"), r#"{"password":"hunter2","download":false,"expires_in":3600}"#),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let share = jb(&b);
        let token = share["token"].as_str().expect("token").to_owned();
        assert_eq!((share["has_password"].as_bool(), share["download"].as_bool()), (Some(true), Some(false)));
        assert!(share.get("password").is_none(), "the hash stays on the server");
        let base = format!("/s/{token}/api");

        // Locked: only that it is locked; nothing else answers.
        let (st, b) = call(&f.state, guest(&format!("{base}/share"), None)).await;
        assert_eq!((st, jb(&b)["locked"].as_bool()), (StatusCode::OK, Some(true)));
        assert!(jb(&b).get("title").is_none());
        assert_eq!(call(&f.state, guest(&format!("{base}/series/{id}"), None)).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(call(&f.state, guest(&format!("{base}/chapters/{ch}/pages/0"), None)).await.0, StatusCode::UNAUTHORIZED);

        // A wrong password, then the right one: a cookie for this link's path only.
        assert_eq!(call(&f.state, send("POST", &format!("{base}/unlock"), r#"{"password":"nope"}"#)).await.0, StatusCode::FORBIDDEN);
        let r =
            router(f.state.clone()).oneshot(send("POST", &format!("{base}/unlock"), r#"{"password":"hunter2"}"#)).await.expect("response");
        assert_eq!(r.status(), StatusCode::NO_CONTENT);
        let set = r.headers()[header::SET_COOKIE].to_str().expect("cookie").to_owned();
        assert!(set.contains(&format!("Path=/s/{token}/")) && set.contains("HttpOnly"), "{set}");
        let cookie = set.split(';').next().expect("pair").to_owned();
        let c = Some(cookie.as_str());

        let (st, b) = call(&f.state, guest(&format!("{base}/share"), c)).await;
        assert_eq!((st, jb(&b)["title"].as_str()), (StatusCode::OK, Some("Alpha")));
        let (st, b) = call(&f.state, guest(&format!("{base}/series/{id}"), c)).await;
        assert_eq!(st, StatusCode::OK);
        let detail = jb(&b);
        assert_eq!(detail["chapters"].as_array().map(Vec::len), Some(2));
        assert_eq!(detail["series"]["categories"], serde_json::json!([]));
        let (st, b) = call(&f.state, guest(&format!("{base}/chapters/{ch}/pages/1"), c)).await;
        assert_eq!((st, String::from_utf8_lossy(&b).into_owned()), (StatusCode::OK, "Chapter 1.cbz/2.jpg".to_owned()));
        assert_eq!(call(&f.state, guest(&format!("{base}/series/{}", id + 1), c)).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&f.state, guest(&format!("{base}/chapters/{}/pages/0", ch + 100), c)).await.0, StatusCode::NOT_FOUND);
        // A cookie does not open another link, and a forged one opens nothing.
        assert_eq!(call(&f.state, guest(&format!("{base}/series/{id}"), Some("tk_share=v1.1.00"))).await.0, StatusCode::UNAUTHORIZED);

        // Reading only: no downloads, until the owner allows them.
        assert_eq!(call(&f.state, guest(&format!("{base}/chapters/{ch}/file"), c)).await.0, StatusCode::FORBIDDEN);
        assert_eq!(call(&f.state, guest(&format!("{base}/download"), c)).await.0, StatusCode::FORBIDDEN);
        assert_eq!(call(&f.state, send("PATCH", &format!("/api/shares/{token}"), r#"{"download":true}"#)).await.0, StatusCode::OK);
        let (st, b) = call(&f.state, guest(&format!("{base}/chapters/{ch}/file"), c)).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(zip::ZipArchive::new(std::io::Cursor::new(b)).expect("the CBZ as it is").len(), 2);
        let (st, b) = call(&f.state, guest(&format!("{base}/download"), c)).await;
        assert_eq!(st, StatusCode::OK);
        let z = zip::ZipArchive::new(std::io::Cursor::new(b)).expect("a valid zip");
        assert_eq!(z.file_names().filter(|n| n.starts_with("Alpha/")).count(), 2);

        // A new password ends every unlock; removing it opens the link to anyone holding it.
        assert_eq!(call(&f.state, send("PATCH", &format!("/api/shares/{token}"), r#"{"password":"other"}"#)).await.0, StatusCode::OK);
        assert_eq!(call(&f.state, guest(&format!("{base}/series/{id}"), c)).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(call(&f.state, send("PATCH", &format!("/api/shares/{token}"), r#"{"password":null}"#)).await.0, StatusCode::OK);
        assert_eq!(call(&f.state, guest(&format!("{base}/series/{id}"), None)).await.0, StatusCode::OK);

        // The owner's list counts visits; an expired or deleted link is gone.
        let list = json(&get(&f.state, &format!("/api/shares?series={id}")).await.1);
        assert!(list["shares"][0]["visits"].as_i64().is_some_and(|v| v >= 1));
        f.state
            .store
            .lock()
            .expect("store")
            .update_share(&token, &tankobon_store::SharePatch { expires_at: Some(Some(1)), ..Default::default() })
            .expect("expire");
        assert_eq!(call(&f.state, guest(&format!("{base}/share"), None)).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&f.state, send("DELETE", &format!("/api/shares/{token}"), "")).await.0, StatusCode::NO_CONTENT);
        assert_eq!(call(&f.state, guest("/s/zzzz/api/share", None)).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&f.state, guest("/s/zzzz/api/nope", None)).await.0, StatusCode::NOT_FOUND);
        // The app itself is served under /s/ too.
        let (st, html) = get(&f.state, &format!("/s/{token}/")).await;
        assert_eq!(st, StatusCode::OK);
        assert!(!html.contains("\"/assets/"), "assets come from /s/assets/: {html}");
    }
}
