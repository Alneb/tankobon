//! Online sources: extension repositories, installing and removing extensions, and browsing a source (popular,
//! latest, search with filters, a series' details and chapters, covers). Everything a source does runs in the
//! sidecar (`tankobon-bridge`); the repository index is read here so listing what can be installed never starts it.

use crate::api::{ApiError, ApiResult, not_found, now, with_store};
use crate::{AppState, answers};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;
use tankobon_bridge::repo::{RepoExtension, Store as RepoStore};
use tankobon_bridge::{BridgeError, ExtRef, ExtensionInfo, MangaPage, RemoteManga};
use tankobon_store::{InstalledExtension, NewSource, SourceRow};

/// How long a fetched repository index is used before it is fetched again.
const REPO_FRESH: Duration = Duration::from_secs(6 * 3600);
const MAX_INDEX: u64 = 16 << 20;
const MAX_EXTENSION: u64 = 64 << 20;

impl From<BridgeError> for ApiError {
    fn from(e: BridgeError) -> Self {
        let status = match &e {
            BridgeError::NotConfigured => StatusCode::SERVICE_UNAVAILABLE,
            BridgeError::Timeout => StatusCode::GATEWAY_TIMEOUT,
            BridgeError::Remote { kind, .. } if kind == "unsupported" => StatusCode::NOT_IMPLEMENTED,
            _ => StatusCode::BAD_GATEWAY,
        };
        let msg = match &e {
            BridgeError::NotConfigured => "Online sources are not set up on this server.".to_owned(),
            _ => e.to_string(),
        };
        ApiError(status, msg)
    }
}

pub(crate) fn internal(e: impl std::fmt::Display) -> ApiError {
    ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

fn bad_gateway(e: impl std::fmt::Display) -> ApiError {
    ApiError(StatusCode::BAD_GATEWAY, e.to_string())
}

// Repositories ------------------------------------------------------------------------------------------------------

const REPOS_KEY: &str = "extension_repos";

/// The repositories in use: the list saved from the Repositories sheet, or, until one is saved, the defaults the
/// installation gives (`TANKOBON_EXTENSION_REPOS`). tankobon itself names no repository.
pub(crate) async fn repo_urls(st: &AppState) -> ApiResult<Vec<String>> {
    let raw = with_store(st, |s| s.setting(REPOS_KEY)).await?;
    Ok(raw.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or_else(|| st.default_repos.as_ref().clone()))
}

#[derive(Deserialize)]
pub struct Repos {
    pub(crate) urls: Vec<String>,
}

/// Sets the repository list. A URL must be an `index.pb` over https.
pub async fn set_repos(State(st): State<AppState>, Json(r): Json<Repos>) -> ApiResult<StatusCode> {
    let mut urls = Vec::new();
    for u in r.urls {
        let u = u.trim().to_owned();
        if u.is_empty() {
            continue;
        }
        if !u.starts_with("https://") || u.len() > 500 {
            return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, format!("Not an https address: {u}")));
        }
        if !urls.contains(&u) {
            urls.push(u);
        }
    }
    let json = serde_json::to_string(&urls).map_err(internal)?;
    with_store(&st, move |s| s.set_setting(REPOS_KEY, &json)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// GET a URL into memory, refusing more than `max` bytes.
pub(crate) fn fetch(url: &str, max: u64) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .user_agent(concat!("tankobon/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let res = agent.get(url).call().map_err(|e| format!("{url}: {e}"))?;
    let mut out = Vec::new();
    res.into_body().into_reader().take(max + 1).read_to_end(&mut out).map_err(|e| format!("{url}: {e}"))?;
    if out.len() as u64 > max {
        return Err(format!("{url}: too large"));
    }
    Ok(out)
}

fn cache_name(url: &str) -> String {
    // FNV-1a: a stable file name for a URL.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in url.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}.pb")
}

/// A repository's index: from the cache while fresh (or when the network fails), else fetched.
fn load_repo(cache: &std::path::Path, url: &str, refresh: bool) -> Result<RepoStore, String> {
    let _ = std::fs::create_dir_all(cache);
    let file = cache.join(cache_name(url));
    let fresh = std::fs::metadata(&file).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|a| a < REPO_FRESH));
    let bytes = if fresh && !refresh {
        std::fs::read(&file).map_err(|e| e.to_string())?
    } else {
        match fetch(url, MAX_INDEX) {
            Ok(b) => {
                let tmp = file.with_extension("part");
                if std::fs::write(&tmp, &b).is_ok() {
                    let _ = std::fs::rename(&tmp, &file);
                }
                b
            }
            // Offline: last known index rather than nothing.
            Err(e) => std::fs::read(&file).map_err(|_| e)?,
        }
    };
    let mut store = tankobon_bridge::repo::parse_index(&bytes).map_err(|e| format!("{url}: {e}"))?;
    if store.extensions.is_empty()
        && let Some(list) = store.extension_list_url.clone()
    {
        let lb = load_raw(cache, &list, refresh)?;
        store.extensions = tankobon_bridge::repo::parse_list(&lb).map_err(|e| format!("{list}: {e}"))?;
    }
    Ok(store)
}

fn load_raw(cache: &std::path::Path, url: &str, refresh: bool) -> Result<Vec<u8>, String> {
    let file = cache.join(cache_name(url));
    let fresh = std::fs::metadata(&file).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|a| a < REPO_FRESH));
    if fresh
        && !refresh
        && let Ok(b) = std::fs::read(&file)
    {
        return Ok(b);
    }
    let b = fetch(url, MAX_INDEX)?;
    let _ = std::fs::write(&file, &b);
    Ok(b)
}

#[derive(Clone, Serialize)]
pub(crate) struct RepoSummary {
    pub(crate) url: String,
    pub(crate) name: Option<String>,
    pub(crate) error: Option<String>,
    /// What the repository says about itself (its extensions are in [`Catalog::available`]).
    #[serde(skip)]
    pub(crate) about: tankobon_bridge::repo::Store,
}

pub(crate) struct Catalog {
    pub(crate) repos: Vec<RepoSummary>,
    /// (repo url, extension)
    pub(crate) available: Vec<(String, RepoExtension)>,
}

pub(crate) async fn catalog(st: &AppState, refresh: bool) -> ApiResult<Catalog> {
    let urls = repo_urls(st).await?;
    let cache = st.repo_cache.clone();
    tokio::task::spawn_blocking(move || {
        let mut c = Catalog { repos: Vec::new(), available: Vec::new() };
        for url in urls {
            match load_repo(&cache, &url, refresh) {
                Ok(mut s) => {
                    let extensions = std::mem::take(&mut s.extensions);
                    c.repos.push(RepoSummary { url: url.clone(), name: Some(s.name.clone()), error: None, about: s });
                    c.available.extend(extensions.into_iter().map(|e| (url.clone(), e)));
                }
                Err(e) => c.repos.push(RepoSummary { url, name: None, error: Some(e), about: Default::default() }),
            }
        }
        c
    })
    .await
    .map_err(internal)
}

#[derive(Deserialize)]
pub struct Refresh {
    #[serde(default)]
    refresh: bool,
}

/// Installed extensions (with the update each has, if any), what the repositories offer, and the repositories.
pub async fn extensions(State(st): State<AppState>, Query(q): Query<Refresh>) -> ApiResult<Json<Value>> {
    let installed = with_store(&st, |s| s.extensions()).await?;
    let c = catalog(&st, q.refresh).await?;
    let installed: Vec<Value> = installed
        .into_iter()
        .map(|e| {
            let update =
                c.available.iter().find(|(_, a)| a.pkg == e.pkg && a.version_code > e.version_code).map(|(_, a)| a.version_name.clone());
            json!({ "extension": e, "update": update })
        })
        .collect();
    let have: Vec<&str> = installed.iter().filter_map(|v| v["extension"]["pkg"].as_str()).collect();
    let available: Vec<Value> = c
        .available
        .iter()
        .filter(|(_, a)| !have.contains(&a.pkg.as_str()))
        .map(|(repo, a)| {
            let langs: std::collections::BTreeSet<&str> = a.sources.iter().map(|s| s.lang.as_str()).collect();
            json!({
                "pkg": a.pkg, "name": a.name, "version_name": a.version_name, "lib": a.lib_version, "nsfw": a.nsfw(),
                "icon_url": a.icon_url, "langs": langs, "sources": a.sources.len(), "repo": repo,
            })
        })
        .collect();
    Ok(Json(json!({ "bridge": st.bridge.available(), "repos": c.repos, "installed": installed, "available": available })))
}

/// Installs (or updates) an extension from its repository: the prebuilt jar when the repository has one, else the
/// APK. The sidecar checks it, converts it if need be and lists its sources.
pub async fn install(State(st): State<AppState>, Path(pkg): Path<String>) -> ApiResult<Json<Value>> {
    if !st.bridge.available() {
        return Err(BridgeError::NotConfigured.into());
    }
    let c = catalog(&st, false).await?;
    let (repo, ext) = c.available.into_iter().find(|(_, e)| e.pkg == pkg).ok_or_else(|| not_found("extension in the repositories"))?;
    let (url, kind) = match &ext.jar_url {
        Some(j) => (j.clone(), "jar"),
        None => (ext.apk_url.clone(), "apk"),
    };
    if !url.starts_with("https://") {
        return Err(bad_gateway(format!("the repository gives no https address for {pkg}")));
    }
    let tmp = st.bridge_data.join("tmp");
    let file = tmp.join(format!("{}.{kind}", pkg.replace(['/', '\\'], "_")));
    let f2 = file.clone();
    tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let b = fetch(&url, MAX_EXTENSION)?;
        std::fs::write(&f2, b).map_err(|e| e.to_string())
    })
    .await
    .map_err(internal)?
    .map_err(bad_gateway)?;
    let info = install_file(&st, &file, Some((repo, &ext))).await?;
    Ok(Json(json!({ "extension": info.pkg, "version": info.version_name, "sources": info.sources.len() })))
}

/// Installs a downloaded (or sent) extension file and deletes it. `from`: the repository's word for what it is.
pub(crate) async fn install_file(
    st: &AppState,
    file: &std::path::Path,
    from: Option<(String, &RepoExtension)>,
) -> ApiResult<ExtensionInfo> {
    let info: Result<ExtensionInfo, _> = st.bridge.call("install", json!({ "file": file.display().to_string() })).await;
    let _ = std::fs::remove_file(file);
    let info = info?;
    if let Some((_, ext)) = &from
        && info.pkg != ext.pkg
    {
        return Err(bad_gateway(format!("the repository's {} is really {}", ext.pkg, info.pkg)));
    }
    let (repo, ext) = from.unzip();
    let pkg = info.pkg.clone();
    let row = InstalledExtension {
        pkg: info.pkg.clone(),
        name: info.name.clone(),
        version_code: info.version_code,
        version_name: info.version_name.clone(),
        lib: info.lib_version,
        nsfw: info.nsfw || ext.is_some_and(RepoExtension::nsfw),
        jar: info.jar.clone(),
        class: info.class.clone(),
        repo,
        icon_url: ext.map(|e| e.icon_url.clone()),
        installed_at: now(),
    };
    let old = with_store(st, move |s| Ok(s.extension(&pkg)?.map(|e| e.jar))).await?;
    let sources = info.sources.clone();
    with_store(st, move |s| {
        let list: Vec<NewSource<'_>> = sources
            .iter()
            .map(|x| NewSource {
                id: x.id,
                name: &x.name,
                lang: &x.lang,
                base_url: x.base_url.as_deref(),
                supports_latest: x.supports_latest,
                configurable: x.configurable,
            })
            .collect();
        s.save_extension(&row, &list)
    })
    .await?;
    st.answers.clear();
    // An update leaves the old version's jar behind; it is no longer named anywhere.
    if let Some(old) = old.filter(|o| *o != info.jar) {
        let _ = std::fs::remove_file(st.bridge_data.join("extensions").join(old));
    }
    Ok(info)
}

pub async fn uninstall(State(st): State<AppState>, Path(pkg): Path<String>) -> ApiResult<StatusCode> {
    let jar = with_store(&st, move |s| s.delete_extension(&pkg)).await?.ok_or_else(|| not_found("extension"))?;
    st.answers.clear();
    // The file only; a running sidecar that has it loaded lets it go when it next stops.
    let _ = std::fs::remove_file(st.bridge_data.join("extensions").join(std::path::Path::new(&jar).file_name().unwrap_or_default()));
    Ok(StatusCode::NO_CONTENT)
}

/// An extension's icon, fetched by the server from the repository's address and cached, so the browser never calls
/// the repository's CDN itself. Only addresses the installed list or a repository names are fetched.
pub async fn icon(State(st): State<AppState>, Path(pkg): Path<String>) -> ApiResult<Response> {
    let p2 = pkg.clone();
    let mut url = with_store(&st, move |s| Ok(s.extension(&p2)?.and_then(|e| e.icon_url))).await?;
    if url.is_none() {
        url = catalog(&st, false).await?.available.into_iter().find(|(_, e)| e.pkg == pkg).map(|(_, e)| e.icon_url);
    }
    let url = url.filter(|u| u.starts_with("https://")).ok_or_else(|| not_found("icon"))?;
    let path = st.thumbs.path_for_key(&format!("icon\0{url}"));
    let bytes = match st.thumbs.get(&path) {
        Some(b) => b,
        None => {
            let thumbs = st.thumbs.clone();
            tokio::task::spawn_blocking(move || {
                let b = fetch(&url, 512 << 10)?;
                thumbs.put(&path, &b);
                Ok::<_, String>(b)
            })
            .await
            .map_err(internal)?
            .map_err(bad_gateway)?
        }
    };
    let mime = tankobon_files::PageKind::sniff(&bytes).map_or("application/octet-stream", |k| k.mime());
    Ok(([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=604800")], bytes).into_response())
}

pub async fn set_repos_get(State(st): State<AppState>) -> ApiResult<Json<Value>> {
    Ok(Json(json!({ "urls": repo_urls(&st).await? })))
}

// Sources -----------------------------------------------------------------------------------------------------------

pub async fn sources(State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let list = with_store(&st, |s| s.sources()).await?;
    Ok(Json(json!({ "bridge": st.bridge.available(), "sources": list })))
}

#[derive(Deserialize)]
pub struct Pin {
    on: bool,
}

pub async fn pin(State(st): State<AppState>, Path(id): Path<i64>, Json(p): Json<Pin>) -> ApiResult<StatusCode> {
    if with_store(&st, move |s| s.pin_source(id, p.on)).await? { Ok(StatusCode::NO_CONTENT) } else { Err(not_found("source")) }
}

pub(crate) async fn source(st: &AppState, id: i64) -> ApiResult<(SourceRow, ExtRef)> {
    let s = with_store(st, move |s| s.source(id)).await?.ok_or_else(|| not_found("source"))?;
    let r = ExtRef { jar: s.jar.clone(), class: s.class.clone() };
    Ok((s, r))
}

#[derive(Deserialize)]
pub struct Browse {
    #[serde(default = "first")]
    page: u32,
    /// `popular` (default) or `latest`.
    #[serde(default)]
    kind: Option<String>,
}

fn first() -> u32 {
    1
}

/// What to ask a source for.
pub(crate) enum Listing {
    Popular,
    Latest,
    Search { query: String, filters: Option<Value> },
}

/// One page of what a source lists (from memory when it was asked a moment ago).
pub(crate) async fn listing(st: &AppState, id: i64, kind: Listing, page: u32) -> ApiResult<MangaPage> {
    let (s, r) = source(st, id).await?;
    let mut params = json!({ "ext": r, "source": id, "page": page.max(1) });
    let method = match kind {
        Listing::Popular => "popular",
        Listing::Latest if s.supports_latest => "latest",
        Listing::Latest => return Err(ApiError(StatusCode::NOT_IMPLEMENTED, format!("{} has no latest list", s.name))),
        Listing::Search { query, .. } if query.len() > 500 => {
            return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, "The search is too long.".into()));
        }
        Listing::Search { query, filters } => {
            params["query"] = json!(query);
            params["filters"] = json!(filters);
            "search"
        }
    };
    let page = remembered(st, method, params, answers::LISTS, false).await?;
    serde_json::from_value(page).map_err(internal)
}

pub async fn browse(State(st): State<AppState>, Path(id): Path<i64>, Query(q): Query<Browse>) -> ApiResult<Json<Value>> {
    let kind = if q.kind.as_deref() == Some("latest") { Listing::Latest } else { Listing::Popular };
    let page = listing(&st, id, kind, q.page).await?;
    with_store(&st, move |st| st.touch_source(id, now())).await?;
    marked(&st, id, page).await
}

/// A page of results with `library`: url → series id for the ones already in the library.
async fn marked(st: &AppState, id: i64, page: MangaPage) -> ApiResult<Json<Value>> {
    let urls: Vec<String> = page.mangas.iter().map(|m| m.url.clone()).collect();
    let library = with_store(st, move |s| s.library_urls(id, &urls.iter().map(String::as_str).collect::<Vec<_>>())).await?;
    Ok(Json(json!({ "mangas": page.mangas, "has_next_page": page.has_next_page, "library": library })))
}

#[derive(Deserialize)]
pub struct Search {
    #[serde(default = "first")]
    page: u32,
    #[serde(default)]
    query: String,
    /// Filter changes by position (docs/BRIDGE.md).
    #[serde(default)]
    filters: Option<Value>,
    /// Part of a search across sources: does not make the source "last used".
    #[serde(default)]
    global: bool,
}

pub async fn search(State(st): State<AppState>, Path(id): Path<i64>, Json(q): Json<Search>) -> ApiResult<Json<Value>> {
    let page = listing(&st, id, Listing::Search { query: q.query, filters: q.filters }, q.page).await?;
    if !q.global {
        with_store(&st, move |st| st.touch_source(id, now())).await?;
    }
    marked(&st, id, page).await
}

pub async fn filters(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let (_, r) = source(&st, id).await?;
    Ok(Json(remembered(&st, "filters", json!({ "ext": r, "source": id }), answers::FILTERS, false).await?))
}

#[derive(Deserialize)]
pub struct RemoteSeries {
    manga: RemoteManga,
    /// Ask the source even if a recent answer is remembered (the page's refresh button).
    #[serde(default)]
    fresh: bool,
}

/// A series as its source has it now: details and chapters, in one call (lib 1.6 sources refuse two at once),
/// and whether the library has it.
pub async fn remote_series(State(st): State<AppState>, Path(id): Path<i64>, Json(b): Json<RemoteSeries>) -> ApiResult<Json<Value>> {
    let (s, _) = source(&st, id).await?;
    let up = crate::online::ask_series(&st, id, &b.manga, b.fresh).await?;
    let url = b.manga.url.clone();
    let known = with_store(&st, move |s| s.find_series(id, &url)).await?;
    let library = known.filter(|k| k.1).map(|k| k.0);
    Ok(Json(json!({ "source": s, "manga": up.manga, "chapters": up.chapters, "library": library })))
}

/// One sidecar call, answered from memory when the same call was answered within `fresh_for`.
async fn remembered(st: &AppState, method: &str, params: Value, fresh_for: Duration, fresh: bool) -> ApiResult<Value> {
    let key = format!("{method}\0{params}");
    if !fresh && let Some(v) = st.answers.get(&key, fresh_for) {
        return Ok(v);
    }
    let v = st.bridge.call_value(method, params).await?;
    st.answers.put(key, v.clone());
    Ok(v)
}

#[derive(Deserialize)]
pub struct Thumb {
    url: String,
    #[serde(default)]
    w: Option<u32>,
}

/// A cover seen while browsing, fetched through the source (its headers, its referer) and kept small on disk.
pub async fn thumb(State(st): State<AppState>, Path(id): Path<i64>, Query(q): Query<Thumb>) -> ApiResult<Response> {
    if q.url.len() > 2000 || !(q.url.starts_with("https://") || q.url.starts_with("http://")) {
        return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, "not a cover address".into()));
    }
    let width = q.w.unwrap_or(240).clamp(64, 800);
    let (mime, bytes) = source_cover(&st, id, q.url, width).await?;
    Ok(([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=86400".to_owned())], bytes).into_response())
}

/// A cover at `url`, through source `id`, as a JPEG `width` wide (cached on disk). Shared by browsing and the
/// library, so a series added from Browse already has its cover.
pub(crate) async fn source_cover(st: &AppState, id: i64, url: String, width: u32) -> ApiResult<(String, Vec<u8>)> {
    let key = format!("{id}\0{url}\0{width}");
    let path = st.thumbs.path_for_key(&key);
    if let Some(b) = st.thumbs.get(&path) {
        return Ok(("image/jpeg".to_owned(), b));
    }
    let (_, r) = source(st, id).await?;
    let img: tankobon_bridge::FetchedImage = st.bridge.call("thumbnail", json!({ "ext": r, "source": id, "url": url })).await?;
    let file = PathBuf::from(&img.path);
    let thumbs = st.thumbs.clone();
    let permit = st.decode_slots.clone().acquire_owned().await.map_err(internal)?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let bytes = std::fs::read(&file);
        let _ = std::fs::remove_file(&file);
        let bytes = bytes.map_err(|e| e.to_string())?;
        let kind = tankobon_files::PageKind::sniff(&bytes);
        match kind.map(|k| tankobon_files::thumbnail(k, &bytes, width)) {
            Some(Ok(Some(small))) => {
                thumbs.put(&path, &small);
                Ok(("image/jpeg".to_owned(), small))
            }
            _ => Ok::<_, String>((kind.map_or("application/octet-stream", |k| k.mime()).to_owned(), bytes)),
        }
    })
    .await
    .map_err(internal)?
    .map_err(internal)
}
