//! The web UI, embedded at build time (`build.rs`). Hashed files under `/assets/` are cached for a year; every
//! other path that is not the API gets `index.html` (the UI routes in the browser), never cached, so an upgrade
//! shows at the next load.
//!
//! Guest links live under `/s/`, the one path the reverse proxy lets through without signing in, so the app is served
//! there too: `/s/assets/*` are the same files, and the page under `/s/` points at them. (Fonts are referenced from
//! the stylesheet relatively, so they follow.)

use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};

include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));

const PLACEHOLDER: &str = "<!doctype html><meta charset=utf-8><title>tankobon</title>\
<p>The web UI was not built into this binary. Run <code>npm ci &amp;&amp; npm run build</code> in <code>web/</code>, then \
<code>cargo build</code> again. The API works without it: <a href=/api/about>/api/about</a>.";

fn asset(path: &str) -> Option<&'static [u8]> {
    ASSETS.iter().find(|(p, _)| *p == path).map(|(_, b)| *b)
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "webmanifest" => "application/manifest+json",
        "json" => "application/json",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// The router's fallback: a file of the build, else the app page; unknown API paths stay JSON 404s.
pub async fn serve(uri: Uri) -> Response {
    let full = uri.path();
    let guest = full.starts_with("/s/");
    let path = if guest { &full[2..] } else { full };
    if path.starts_with("/api/") || (guest && path.contains("/api/")) {
        return (StatusCode::NOT_FOUND, [(header::CONTENT_TYPE, "application/json")], r#"{"error":"no such route"}"#).into_response();
    }
    if let Some(bytes) = (path != "/").then(|| asset(path)).flatten() {
        let cache = if path.starts_with("/assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
        return ([(header::CONTENT_TYPE, content_type(path)), (header::CACHE_CONTROL, cache)], bytes).into_response();
    }
    if path.starts_with("/assets/") {
        return (StatusCode::NOT_FOUND, "no such asset (an older page after an upgrade? reload)").into_response();
    }
    let mut r = match asset("/index.html") {
        Some(b) if guest => String::from_utf8_lossy(b).replace("\"/assets/", "\"/s/assets/").into_response(),
        Some(b) => b.into_response(),
        None => PLACEHOLDER.into_response(),
    };
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    r
}
