//! Guest links, `/s/<token>`: one series, read online and (when allowed) downloaded, by anyone holding the link.
//! The reverse proxy lets `/s/` through without signing in, so everything here is anonymous and nothing can be
//! changed (fileparty's rule): guests read; the owner manages shares through `/api/shares`.
//!
//! - **What a guest sees:** the series' title, description and the chapters **on disk** (downloaded, or in the
//!   library folder). Chapters only online are left out: a guest never makes tankobon ask a source (or start the
//!   extension helper).
//! - **Password:** argon2id, checked once; the browser then holds an unlock cookie scoped to `/s/<token>/`
//!   (`v1.<issued>.<HMAC>` over the token, the stored hash and the time; a changed password ends every unlock). The
//!   HMAC key lives in the data folder, so unlocks survive a restart. Wrong passwords are limited per link and in
//!   total before any hashing happens.
//! - **Expired or deleted:** 404, the same as a link that never existed.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;
use tankobon_store::{NewShare, Share, SharePatch};

use crate::AppState;
use crate::api::{ApiError, ApiResult, Width, not_found, now, with_store};

/// How long an unlock lasts (capped at the link's expiry).
const UNLOCK_TTL: i64 = 7 * 86_400;
const MAX_PASSWORD: usize = 256;
/// Wrong passwords allowed per link, and over all links, in one window.
const FAILS_PER_LINK: u32 = 10;
const FAILS_IN_ALL: u32 = 100;
const FAIL_WINDOW: Duration = Duration::from_secs(15 * 60);
const COOKIE: &str = "tk_share";

/// The share's secrets and limits, made on first use.
pub struct Guard {
    key_file: PathBuf,
    key: OnceLock<[u8; 32]>,
    fails: Mutex<HashMap<String, (Instant, u32)>>,
    /// One argon2 at a time: each takes ~19 MiB, and RAM is the point.
    hashing: tokio::sync::Semaphore,
}

impl Guard {
    pub fn new(key_file: PathBuf) -> Self {
        Guard { key_file, key: OnceLock::new(), fails: Mutex::default(), hashing: tokio::sync::Semaphore::new(1) }
    }

    fn key(&self) -> &[u8; 32] {
        self.key.get_or_init(|| match read_or_create(&self.key_file) {
            Ok(k) => k,
            Err(e) => {
                eprintln!("shares: cannot use {}: {e}; unlocks last until the next restart", self.key_file.display());
                random()
            }
        })
    }

    fn mac(&self, token: &str, pw_hash: &str, issued: i64) -> Hmac<Sha256> {
        let mut m = <Hmac<Sha256> as Mac>::new_from_slice(self.key()).expect("any key length");
        m.update(b"tankobon-share-unlock\0");
        for part in [token.as_bytes(), pw_hash.as_bytes()] {
            m.update(&(part.len() as u64).to_le_bytes());
            m.update(part);
        }
        m.update(&issued.to_le_bytes());
        m
    }

    fn issue(&self, token: &str, pw_hash: &str, now: i64) -> String {
        let tag = self.mac(token, pw_hash, now).finalize().into_bytes();
        format!("v1.{now}.{}", hex(&tag))
    }

    fn verify(&self, token: &str, pw_hash: &str, value: &str, now: i64) -> bool {
        let mut it = value.splitn(3, '.');
        let (Some("v1"), Some(t), Some(tag)) = (it.next(), it.next(), it.next()) else { return false };
        let Ok(issued) = t.parse::<i64>() else { return false };
        if issued > now + 60 || now.saturating_sub(issued) > UNLOCK_TTL {
            return false;
        }
        let Some(tag) = unhex(tag) else { return false };
        self.mac(token, pw_hash, issued).verify_slice(&tag).is_ok()
    }

    /// Some(wait) while this link, or all links together, used up their wrong passwords.
    fn throttled(&self, token: &str, at: Instant) -> Option<Duration> {
        let m = self.fails.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let full = |k: &str, max: u32| {
            m.get(k).filter(|(start, n)| *n >= max && at < *start + FAIL_WINDOW).map(|(start, _)| *start + FAIL_WINDOW - at)
        };
        full(token, FAILS_PER_LINK).into_iter().chain(full("", FAILS_IN_ALL)).max()
    }

    fn failed(&self, token: &str, at: Instant) {
        let mut m = self.fails.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if m.len() > 1024 {
            m.retain(|_, (start, _)| at < *start + FAIL_WINDOW);
        }
        for k in [token, ""] {
            let w = m.entry(k.to_owned()).or_insert((at, 0));
            if at >= w.0 + FAIL_WINDOW {
                *w = (at, 0);
            }
            w.1 = w.1.saturating_add(1);
        }
    }
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).expect("the system's random source");
    b
}

/// A new link's token: 16 characters, about 95 bits (fileparty's alphabet, without look-alikes).
fn new_token() -> String {
    const ALPHABET: &[u8] = b"abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    random::<16>().iter().map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() != 64 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

fn read_or_create(path: &std::path::Path) -> std::io::Result<[u8; 32]> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    match std::fs::read(path) {
        Ok(b) => return b.try_into().map_err(|_| std::io::Error::other("not 32 bytes (delete it to make a new one)")),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        Err(_) => {}
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let k = random::<32>();
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
    f.write_all(&k)?;
    f.sync_all()?;
    Ok(k)
}

async fn hash_password(st: &AppState, pw: String) -> ApiResult<String> {
    if pw.len() > MAX_PASSWORD {
        return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, format!("a password is at most {MAX_PASSWORD} bytes")));
    }
    let _slot = st.shares.hashing.acquire().await.map_err(|e| ApiError(StatusCode::SERVICE_UNAVAILABLE, e.to_string()))?;
    tokio::task::spawn_blocking(move || {
        let salt = SaltString::encode_b64(&random::<16>()).map_err(|e| e.to_string())?;
        argon2::Argon2::default().hash_password(pw.as_bytes(), &salt).map(|h| h.to_string()).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn password_ok(st: &AppState, pw: String, hash: String) -> ApiResult<bool> {
    let _slot = st.shares.hashing.acquire().await.map_err(|e| ApiError(StatusCode::SERVICE_UNAVAILABLE, e.to_string()))?;
    tokio::task::spawn_blocking(move || {
        PasswordHash::new(&hash).is_ok_and(|h| argon2::Argon2::default().verify_password(pw.as_bytes(), &h).is_ok())
    })
    .await
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

// ---- the owner's side: /api/shares ----

#[derive(Deserialize)]
pub struct ListQuery {
    series: Option<i64>,
}

pub async fn list(State(st): State<AppState>, Query(q): Query<ListQuery>) -> ApiResult<Json<Value>> {
    let shares = with_store(&st, move |s| s.shares(q.series)).await?;
    Ok(Json(json!({ "shares": shares, "now": now() })))
}

/// `expires_in`: seconds from now; null or absent never expires.
#[derive(Deserialize)]
pub struct CreateBody {
    #[serde(default)]
    password: Option<String>,
    #[serde(default = "yes")]
    download: bool,
    #[serde(default)]
    expires_in: Option<i64>,
}

fn yes() -> bool {
    true
}

fn expiry(secs: Option<i64>) -> ApiResult<Option<i64>> {
    match secs {
        None => Ok(None),
        Some(s) if (60..=10 * 365 * 86_400).contains(&s) => Ok(Some(now() + s)),
        Some(_) => Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, "an expiry is between a minute and ten years away".into())),
    }
}

pub async fn create(State(st): State<AppState>, Path(id): Path<i64>, Json(b): Json<CreateBody>) -> ApiResult<(StatusCode, Json<Share>)> {
    let expires_at = expiry(b.expires_in)?;
    let password = match b.password.filter(|p| !p.is_empty()) {
        Some(p) => Some(hash_password(&st, p).await?),
        None => None,
    };
    let new = NewShare { token: new_token(), series_id: id, password, download: b.download, expires_at };
    let share = with_store(&st, move |s| s.create_share(&new, now())).await?;
    Ok((StatusCode::CREATED, Json(share)))
}

/// Each field present changes; `password: ""` or null removes it; `expires_in: null` never expires.
#[derive(Deserialize)]
pub struct PatchBody {
    #[serde(default, deserialize_with = "present")]
    password: Option<Option<String>>,
    download: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    expires_in: Option<Option<i64>>,
}

/// Tells "absent" (None) from "null" (Some(None)).
fn present<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

pub async fn update(State(st): State<AppState>, Path(token): Path<String>, Json(b): Json<PatchBody>) -> ApiResult<Json<Share>> {
    let password = match b.password {
        None => None,
        Some(None) => Some(None),
        Some(Some(p)) if p.is_empty() => Some(None),
        Some(Some(p)) => Some(Some(hash_password(&st, p).await?)),
    };
    let expires_at = match b.expires_in {
        None => None,
        Some(s) => Some(expiry(s)?),
    };
    let patch = SharePatch { password, download: b.download, expires_at };
    let t = token.clone();
    let share = with_store(&st, move |s| if s.update_share(&t, &patch)? { s.share(&t) } else { Ok(None) }).await?;
    share.map(Json).ok_or_else(|| not_found("share"))
}

pub async fn delete(State(st): State<AppState>, Path(token): Path<String>) -> ApiResult<StatusCode> {
    if with_store(&st, move |s| s.delete_share(&token)).await? { Ok(StatusCode::NO_CONTENT) } else { Err(not_found("share")) }
}

// ---- the guest's side: /s/<token>/api ----

fn gone() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "this link has expired or was removed".into())
}

fn locked() -> ApiError {
    ApiError(StatusCode::UNAUTHORIZED, "this link needs its password".into())
}

fn cookie(headers: &HeaderMap) -> impl Iterator<Item = &str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|c| c.trim().strip_prefix(COOKIE)?.strip_prefix('='))
}

/// The live share behind `token`, if the guest may use it (unlocked when it has a password).
async fn open(st: &AppState, token: &str, headers: &HeaderMap) -> ApiResult<Share> {
    let share = guest_share(st, token).await?;
    if let Some(hash) = &share.password
        && !cookie(headers).any(|v| st.shares.verify(&share.token, hash, v, now()))
    {
        return Err(locked());
    }
    Ok(share)
}

async fn guest_share(st: &AppState, token: &str) -> ApiResult<Share> {
    // A token is ours only if it looks like one: no store call for junk.
    if token.len() > 64 || !token.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(gone());
    }
    let t = token.to_owned();
    match with_store(st, move |s| s.share(&t)).await? {
        Some(sh) if !sh.expired(now()) => Ok(sh),
        _ => Err(gone()),
    }
}

/// What the link is: its title once open, else only that it is locked. Counts a visit.
pub async fn info(State(st): State<AppState>, Path(token): Path<String>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let share = match open(&st, &token, &headers).await {
        Ok(s) => s,
        Err(e) if e.0 == StatusCode::UNAUTHORIZED => return Ok(Json(json!({ "locked": true }))),
        Err(e) => return Err(e),
    };
    let t = share.token.clone();
    with_store(&st, move |s| s.share_visited(&t, now())).await?;
    Ok(Json(json!({
        "locked": false,
        "series_id": share.series_id,
        "title": share.series_title,
        "download": share.download,
        "expires_at": share.expires_at,
    })))
}

#[derive(Deserialize)]
pub struct UnlockBody {
    password: String,
}

pub async fn unlock(
    State(st): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
    Json(b): Json<UnlockBody>,
) -> ApiResult<Response> {
    let share = guest_share(&st, &token).await?;
    let Some(hash) = share.password.clone() else { return Ok(StatusCode::NO_CONTENT.into_response()) };
    if let Some(wait) = st.shares.throttled(&share.token, Instant::now()) {
        let mut r = ApiError(StatusCode::TOO_MANY_REQUESTS, "too many wrong passwords: try again later".into()).into_response();
        r.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from(wait.as_secs() + 1));
        return Ok(r);
    }
    if b.password.len() > MAX_PASSWORD || !password_ok(&st, b.password, hash.clone()).await? {
        st.shares.failed(&share.token, Instant::now());
        return Err(ApiError(StatusCode::FORBIDDEN, "wrong password".into()));
    }
    let t = now();
    let max_age = share.expires_at.map_or(UNLOCK_TTL, |e| (e - t).clamp(0, UNLOCK_TTL));
    // Secure, except over plain HTTP to this machine (trying it out before a proxy is in front).
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("");
    let local = ["localhost", "127.0.0.1", "[::1]"].iter().any(|h| host == *h || host.starts_with(&format!("{h}:")));
    let secure = if local { "" } else { "; Secure" };
    let value = st.shares.issue(&share.token, &hash, t);
    let c = format!("{COOKIE}={value}; Path=/s/{}/; Max-Age={max_age}; HttpOnly; SameSite=Lax{secure}", share.token);
    let mut r = StatusCode::NO_CONTENT.into_response();
    r.headers_mut()
        .insert(header::SET_COOKIE, HeaderValue::from_str(&c).map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?);
    Ok(r)
}

/// The series as the reader and the guest page need it: no addresses, categories or other private choices; only
/// chapters on disk; nothing read yet (a guest's progress stays in their browser).
pub async fn series(State(st): State<AppState>, Path((token, id)): Path<(String, i64)>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let share = open(&st, &token, &headers).await?;
    if id != share.series_id {
        return Err(not_found("series"));
    }
    let (series, chapters) = with_store(&st, move |s| Ok((s.series(id)?, s.chapters(id)?))).await?;
    let s = series.ok_or_else(|| not_found("series"))?;
    let chapters: Vec<Value> = chapters
        .into_iter()
        .filter(|c| c.downloaded)
        .map(|c| {
            json!({
                "id": c.id, "url": "", "name": c.name, "number": c.number, "number_label": c.number_label, "volume": c.volume,
                "scanlator": c.scanlator, "uploaded_at": c.uploaded_at, "fetched_at": c.fetched_at, "downloaded": true,
                "page_count": c.page_count, "read": false, "bookmarked": false, "last_page": 0, "last_read_at": null,
            })
        })
        .collect();
    Ok(Json(json!({
        "series": {
            "id": s.id, "source": "0", "url": "", "title": s.title, "author": s.author, "artist": s.artist,
            "description": s.description, "genres": s.genres, "status": s.status, "in_library": false,
            "reader_options": s.reader_options, "chapter_view": null, "categories": [],
            "fetch_interval": 0, "interval_set": false, "next_update": null, "auto_download": null,
        },
        "chapters": chapters,
        "source": null,
        "share": { "download": share.download, "expires_at": share.expires_at },
    })))
}

/// The cover from the series' folder: `cover.*` (downloads save one), else the first page of the first chapter on
/// disk. Never through the source: a guest does not make tankobon ask one.
pub async fn cover(
    State(st): State<AppState>,
    Path((token, id)): Path<(String, i64)>,
    Query(q): Query<Width>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let share = open(&st, &token, &headers).await?;
    if id != share.series_id {
        return Err(not_found("cover"));
    }
    let src = match with_store(&st, move |s| s.cover_source(id)).await? {
        Some(src) => src,
        None => {
            let (dir, first) = with_store(&st, move |s| s.disk_cover(id)).await?.ok_or_else(|| not_found("cover"))?;
            let folder = st.library.join(&dir);
            let file = tokio::task::spawn_blocking(move || {
                std::fs::read_dir(folder)
                    .ok()?
                    .filter_map(Result::ok)
                    .filter_map(|e| e.file_name().into_string().ok())
                    .find(|n| n.to_ascii_lowercase().starts_with("cover.") && tankobon_files::PageKind::from_name(n).is_some())
            })
            .await
            .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
            match (file, first) {
                (Some(f), _) => (dir, tankobon_store::CoverSource::File(f)),
                (None, Some(c)) => (dir, tankobon_store::CoverSource::FirstPage(c)),
                (None, None) => return Err(not_found("cover")),
            }
        }
    };
    crate::api::send_cover(&st, src, q.width().unwrap_or(480).clamp(64, 1200)).await
}

/// The chapter's file, if it is on disk and belongs to the shared series.
async fn guest_chapter(st: &AppState, token: &str, id: i64, headers: &HeaderMap) -> ApiResult<(Share, tankobon_store::ChapterFile)> {
    let share = open(st, token, headers).await?;
    match with_store(st, move |s| s.chapter_file(id)).await? {
        Some(f) if f.series_id == share.series_id => Ok((share, f)),
        _ => Err(not_found("chapter")),
    }
}

pub async fn pages(State(st): State<AppState>, Path((token, id)): Path<(String, i64)>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    guest_chapter(&st, &token, id, &headers).await?;
    crate::api::pages(State(st), Path(id)).await
}

pub async fn page(
    State(st): State<AppState>,
    Path((token, id, n)): Path<(String, i64, usize)>,
    q: Query<Width>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    guest_chapter(&st, &token, id, &headers).await?;
    crate::api::page(State(st), Path((id, n)), q, headers).await
}

/// One chapter's file (a folder chapter goes out zipped, as a CBZ).
pub async fn chapter_file(State(st): State<AppState>, Path((token, id)): Path<(String, i64)>, headers: HeaderMap) -> ApiResult<Response> {
    let (share, f) = guest_chapter(&st, &token, id, &headers).await?;
    if !share.download {
        return Err(ApiError(StatusCode::FORBIDDEN, "this link is for reading only".into()));
    }
    send_chapter(&st, f).await
}

/// The owner's download of one chapter on disk.
pub async fn owner_chapter_file(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Response> {
    let f = with_store(&st, move |s| s.chapter_file(id)).await?.ok_or_else(|| not_found("chapter on disk"))?;
    send_chapter(&st, f).await
}

async fn send_chapter(st: &AppState, f: tankobon_store::ChapterFile) -> ApiResult<Response> {
    let path = st.library.join(&f.dir).join(&f.file);
    let is_dir = std::fs::metadata(&path).map_err(|_| not_found("chapter file"))?.is_dir();
    let name = if is_dir { format!("{}.cbz", f.file) } else { f.file.clone() };
    let entries = tokio::task::spawn_blocking(move || tankobon_files::chapter_entries(&path, ""))
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if !is_dir {
        // The file as it is.
        let file = entries.into_iter().next().ok_or_else(|| not_found("chapter file"))?.path;
        let len = std::fs::metadata(&file).map_err(|_| not_found("chapter file"))?.len();
        let body = stream_blocking(move |w| std::io::copy(&mut std::fs::File::open(&file)?, w).map(|_| ()));
        let mut r = attachment(body, &name, "application/vnd.comicbook+zip");
        r.headers_mut().insert(header::CONTENT_LENGTH, HeaderValue::from(len));
        return Ok(r);
    }
    Ok(attachment(stream_blocking(move |w| tankobon_files::write_zip(entries, w)), &name, "application/vnd.comicbook+zip"))
}

/// Every chapter on disk, as `<Series>.zip` holding `<Series>/<chapter file>`.
pub async fn series_zip(State(st): State<AppState>, Path(token): Path<String>, headers: HeaderMap) -> ApiResult<Response> {
    let share = open(&st, &token, &headers).await?;
    if !share.download {
        return Err(ApiError(StatusCode::FORBIDDEN, "this link is for reading only".into()));
    }
    let id = share.series_id;
    let files = with_store(&st, move |s| {
        let chapters = s.chapters(id)?;
        let mut out = Vec::new();
        for c in chapters.iter().filter(|c| c.downloaded) {
            if let Some(f) = s.chapter_file(c.id)? {
                out.push(f);
            }
        }
        Ok(out)
    })
    .await?;
    if files.is_empty() {
        return Err(not_found("chapter on disk"));
    }
    let folder = tankobon_files::safe_name(&share.series_title, 120);
    let root = st.library.clone();
    let prefix = format!("{folder}/");
    let body = stream_blocking(move |w| {
        let mut entries = Vec::new();
        for f in files {
            entries.extend(tankobon_files::chapter_entries(&root.join(&f.dir).join(&f.file), &prefix)?);
        }
        tankobon_files::write_zip(entries, w)
    });
    Ok(attachment(body, &format!("{folder}.zip"), "application/zip"))
}

fn attachment(body: Body, name: &str, mime: &'static str) -> Response {
    let ascii: String = name.chars().map(|c| if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' { c } else { '_' }).collect();
    let utf8: String = name
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    let disposition = format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{utf8}");
    let mut r = Response::new(body);
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    if let Ok(v) = HeaderValue::from_str(&disposition) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    r
}

/// A response body written by blocking code: `f` writes into a pipe the response reads from, 64 KiB at a time, so a
/// download of any size holds only a few buffers. A write error ends the response early (the client sees it cut).
fn stream_blocking(f: impl FnOnce(&mut dyn std::io::Write) -> std::io::Result<()> + Send + 'static) -> Body {
    let (tx, rx) = tokio::sync::mpsc::channel::<std::io::Result<Bytes>>(4);
    tokio::task::spawn_blocking(move || {
        let mut w = Pipe { tx: tx.clone(), buf: Vec::with_capacity(64 << 10) };
        let done = f(&mut w).and_then(|()| std::io::Write::flush(&mut w));
        if let Err(e) = done {
            eprintln!("download: {e}");
            let _ = tx.blocking_send(Err(e));
        }
    });
    Body::from_stream(futures_util::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|x| (x, rx)) }))
}

struct Pipe {
    tx: tokio::sync::mpsc::Sender<std::io::Result<Bytes>>,
    buf: Vec<u8>,
}

impl std::io::Write for Pipe {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.buf.extend_from_slice(b);
        if self.buf.len() >= 64 << 10 {
            self.flush()?;
        }
        Ok(b.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        let chunk = Bytes::from(std::mem::replace(&mut self.buf, Vec::with_capacity(64 << 10)));
        // The client went away: stop reading files for nobody.
        self.tx.blocking_send(Ok(chunk)).map_err(|_| std::io::Error::new(std::io::ErrorKind::BrokenPipe, "the download was cancelled"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unlock_cookie_is_bound_to_link_password_and_time() {
        let d = tempfile::tempdir().expect("tempdir");
        let g = Guard::new(d.path().join("k"));
        let t = 1_800_000_000;
        let v = g.issue("aaaa", "$argon2id$1", t);
        assert!(g.verify("aaaa", "$argon2id$1", &v, t + 10));
        assert!(!g.verify("bbbb", "$argon2id$1", &v, t), "another link");
        assert!(!g.verify("aaaa", "$argon2id$2", &v, t), "password changed");
        assert!(!g.verify("aaaa", "$argon2id$1", &v, t + UNLOCK_TTL + 1), "too old");
        assert!(!g.verify("aaaa", "$argon2id$1", &v, t - 3600), "from the future");
        for junk in ["", "v1", "v1.x.y", &v[..v.len() - 2]] {
            assert!(!g.verify("aaaa", "$argon2id$1", junk, t), "{junk:?}");
        }
        // The key survives a restart.
        assert!(Guard::new(d.path().join("k")).verify("aaaa", "$argon2id$1", &v, t + 10));
    }

    #[test]
    fn wrong_passwords_are_limited_per_link_and_in_all() {
        let d = tempfile::tempdir().expect("tempdir");
        let g = Guard::new(d.path().join("k"));
        let t = Instant::now();
        for _ in 0..FAILS_PER_LINK {
            assert!(g.throttled("a", t).is_none());
            g.failed("a", t);
        }
        assert!(g.throttled("a", t).is_some());
        assert!(g.throttled("b", t).is_none(), "another link is not blocked");
        assert!(g.throttled("a", t + FAIL_WINDOW).is_none(), "the window ends");
    }

    #[test]
    fn tokens_are_long_and_plain() {
        let a = new_token();
        assert_eq!(a.len(), 16);
        assert!(a.bytes().all(|b| b.is_ascii_alphanumeric()));
        assert_ne!(a, new_token());
    }
}
