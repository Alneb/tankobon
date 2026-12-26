//! Who may do what (docs/AUTH.md). tankobon has no accounts of its own: a reverse proxy signs people in and says
//! who they are and which groups they are in (`Remote-User`, `Remote-Groups`), and the groups decide:
//!
//! - `tankobon`, by default: [`Access::Full`], everything.
//! - `tankobon-guest`, by default: [`Access::Read`], look through the library and read. Nothing here can be changed, and the owner's own reading is not
//!   shown ([`may_read`] is the whole list; anything not on it is refused).
//!
//! The headers are believed only from the proxy's own addresses. Guest links (`/s/`) and `/health` need no one signed in.
//! The address checks come from tubekeep (`tubekeep-server/src/auth.rs`, same author and licence).

use crate::AppState;
use crate::api::ApiError;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use std::net::{IpAddr, SocketAddr};
use std::str::FromStr;

/// What a request may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Full,
    Read,
}

/// How tankobon learns who is asking, chosen at start.
#[derive(Clone, Debug, Default)]
pub enum Auth {
    /// Everyone who reaches the port may do everything: for one computer, or behind a proxy that lets in only the owner.
    #[default]
    Open,
    Proxy(Proxy),
}

#[derive(Clone, Debug)]
pub struct Proxy {
    /// The addresses the proxy connects from; its headers from anywhere else are refused.
    pub trusted: Vec<Cidr>,
    pub full: Vec<String>,
    pub read: Vec<String>,
}

/// An address range, `10.88.0.0/16` or one address (`127.0.0.1`, `::1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cidr {
    net: IpAddr,
    bits: u8,
}

impl Cidr {
    /// An IPv4 address seen as IPv6 (`::ffff:10.0.0.1`, a dual-stack listener) counts as IPv4.
    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self.net, ip.to_canonical()) {
            (IpAddr::V4(n), IpAddr::V4(a)) => same(u128::from(n.to_bits()), u128::from(a.to_bits()), self.bits, 32),
            (IpAddr::V6(n), IpAddr::V6(a)) => same(n.to_bits(), a.to_bits(), self.bits, 128),
            _ => false,
        }
    }
}

/// Whether two `width`-bit addresses share their first `bits`.
fn same(a: u128, b: u128, bits: u8, width: u8) -> bool {
    bits == 0 || a >> (width - bits) == b >> (width - bits)
}

impl FromStr for Cidr {
    type Err = String;

    fn from_str(s: &str) -> Result<Cidr, String> {
        let bad = || format!("{s:?} is not an address or a range (10.88.0.0/16, 127.0.0.1, fd00::/8)");
        let (ip, bits) = s.trim().split_once('/').map_or((s.trim(), None), |(a, b)| (a, Some(b)));
        let net = ip.parse::<IpAddr>().map_err(|_| bad())?.to_canonical();
        let width = if net.is_ipv4() { 32 } else { 128 };
        let bits = match bits {
            Some(b) => b.parse::<u8>().ok().filter(|b| *b <= width).ok_or_else(bad)?,
            None => width,
        };
        Ok(Cidr { net, bits })
    }
}

impl std::fmt::Display for Cidr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.net, self.bits)
    }
}

impl Auth {
    /// One line for the startup log, so a wrong setup is visible at once.
    pub fn describe(&self) -> String {
        match self {
            Auth::Open => "none: whoever reaches this address may do everything (docs/AUTH.md)".into(),
            Auth::Proxy(p) => {
                let from: Vec<String> = p.trusted.iter().map(Cidr::to_string).collect();
                format!("a proxy at {} · full access: {} · reading only: {}", from.join(", "), p.full.join(", "), p.read.join(", "))
            }
        }
    }

    /// What this request may do, or why it may do nothing.
    fn access(&self, headers: &HeaderMap, peer: Option<IpAddr>) -> Result<Access, ApiError> {
        let Auth::Proxy(p) = self else { return Ok(Access::Full) };
        let signed_out = |why: &str| ApiError(StatusCode::UNAUTHORIZED, why.to_owned());
        let user = headers.get("remote-user").is_some_and(|v| !v.is_empty());
        if !user {
            return Err(signed_out("not signed in"));
        }
        if !peer.is_some_and(|ip| p.trusted.iter().any(|c| c.contains(ip))) {
            return Err(signed_out("not signed in: the sign-in headers did not come from a --trusted-proxy"));
        }
        let said = headers.get_all("remote-groups").iter().filter_map(|v| v.to_str().ok());
        let groups: Vec<&str> = said.flat_map(|v| v.split(',')).map(str::trim).collect();
        let any = |of: &[String]| of.iter().any(|g| groups.contains(&g.as_str()));
        if any(&p.full) {
            Ok(Access::Full)
        } else if any(&p.read) {
            Ok(Access::Read)
        } else {
            Err(ApiError(StatusCode::FORBIDDEN, "your account is not in a group that may use tankobon".into()))
        }
    }
}

/// What reading only may ask of the API. Everything else there is refused, so a new route starts out closed.
fn may_read(method: &Method, path: &str) -> bool {
    if !matches!(*method, Method::GET | Method::HEAD) {
        // Suwayomi's API asks everything by POST; what a guest may ask there: `suwayomi::MAY_ASK`.
        return *method == Method::POST && path == "/api/graphql";
    }
    let Some(api) = path.strip_prefix("/api/") else {
        // The web app itself.
        return true;
    };
    matches!(
        api.split('/').collect::<Vec<_>>()[..],
        ["me" | "about" | "library" | "updates" | "categories"]
            | ["series", _]
            | ["series", _, "cover"]
            | ["chapters", _, "pages" | "file"]
            | ["chapters", _, "pages", _]
            | ["v1", "settings", "about"]
            | ["v1", "manga", _, "thumbnail"]
            | ["v1", "manga", _, "chapter", _, "page", _]
            | ["v1", "chapter", _, "download"]
    )
}

/// In front of every route: finds out what the request may do and leaves it as an extension for the handlers.
pub(crate) async fn check(State(st): State<AppState>, mut req: Request, next: Next) -> Response {
    // Another site's page must not act here with a signed-in browser. Programs send no such header.
    let cross = req.headers().get("sec-fetch-site").is_some_and(|v| v == "cross-site");
    if cross && !matches!(*req.method(), Method::GET | Method::HEAD) {
        return ApiError(StatusCode::FORBIDDEN, "refused: another site asked for this".into()).into_response();
    }
    let path = req.uri().path();
    if path == "/health" || path.starts_with("/s/") {
        return next.run(req).await;
    }
    let peer = req.extensions().get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip());
    match st.auth.access(req.headers(), peer) {
        Err(e) => e.into_response(),
        Ok(Access::Read) if !may_read(req.method(), path) => {
            ApiError(StatusCode::FORBIDDEN, "your account can read here, not change things".into()).into_response()
        }
        Ok(access) => {
            req.extensions_mut().insert(access);
            next.run(req).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{fixture, jb};
    use axum::body::Body;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn proxy() -> Auth {
        Auth::Proxy(Proxy {
            trusted: vec!["10.89.2.1/32".parse().expect("cidr")],
            full: vec!["tankobon".into(), "admin".into()],
            read: vec!["tankobon-guest".into()],
        })
    }

    async fn ask(st: &AppState, method: &str, path: &str, peer: &str, headers: &[(&str, &str)]) -> (StatusCode, Vec<u8>) {
        let peer: SocketAddr = format!("{peer}:5000").parse().expect("peer");
        let mut b = Request::builder().method(method).uri(path).header("content-type", "application/json").extension(ConnectInfo(peer));
        for (k, v) in headers {
            b = b.header(*k, *v);
        }
        let r = crate::router(st.clone()).oneshot(b.body(Body::from("{}")).expect("request")).await.expect("response");
        (r.status(), r.into_body().collect().await.expect("body").to_bytes().to_vec())
    }

    const PROXY: &str = "10.89.2.1";

    #[test]
    fn address_ranges() {
        let c = |s: &str| s.parse::<Cidr>().expect(s);
        let ip = |s: &str| s.parse().expect(s);
        assert!(c("10.88.0.0/16").contains(ip("::ffff:10.88.3.4")) && !c("10.88.0.0/16").contains(ip("10.89.0.1")));
        assert!(c("0.0.0.0/0").contains(ip("192.0.2.1")) && !c("0.0.0.0/0").contains(ip("::1")));
        assert!(c("fd00::/8").contains(ip("fd12::1")) && !c("127.0.0.1").contains(ip("127.0.0.2")));
        for bad in ["10.0.0.0/33", "nope", "10.0.0/8", "::/129", ""] {
            assert!(bad.parse::<Cidr>().is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn groups_decide_and_only_the_proxy_is_believed() {
        let mut f = fixture().await;
        f.state.auth = proxy().into();
        let st = &f.state;
        let me = async |peer: &str, h: &[(&str, &str)]| {
            let (s, b) = ask(st, "GET", "/api/me", peer, h).await;
            (s.as_u16(), jb(&b)["access"].as_str().map(str::to_owned))
        };
        let full = (200, Some("full".to_owned()));
        let read = (200, Some("read".to_owned()));
        assert_eq!(me(PROXY, &[("remote-user", "ana"), ("remote-groups", "news, tankobon")]).await, full);
        assert_eq!(me(PROXY, &[("remote-user", "admin"), ("remote-groups", "admin")]).await, full);
        assert_eq!(me(PROXY, &[("remote-user", "bo"), ("remote-groups", "tankobon-guest")]).await, read);
        assert_eq!(me(PROXY, &[("remote-user", "ana"), ("remote-groups", "tankobon-guest,tankobon")]).await, full);
        assert_eq!(me(PROXY, &[("remote-user", "eve"), ("remote-groups", "news")]).await, (403, None));
        assert_eq!(me(PROXY, &[("remote-user", "eve")]).await, (403, None));
        // Nobody signed in: nginx sends both headers empty.
        assert_eq!(me(PROXY, &[("remote-user", ""), ("remote-groups", "")]).await, (401, None));
        assert_eq!(me(PROXY, &[("remote-groups", "tankobon")]).await, (401, None));
        // Said by anyone else.
        assert_eq!(me("10.89.2.7", &[("remote-user", "ana"), ("remote-groups", "tankobon")]).await, (401, None));
        // The app itself is closed too; the health check and guest links are not.
        assert_eq!(ask(st, "GET", "/library", PROXY, &[]).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(ask(st, "GET", "/health", "10.89.2.7", &[]).await.0, StatusCode::OK);
        assert_eq!(ask(st, "GET", "/s/nope/api/share", PROXY, &[]).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn reading_only_reads_and_does_not_see_the_owners_reading() {
        let mut f = fixture().await;
        let (series, chapter) = {
            let mut s = f.state.store.lock().expect("s");
            let id = s.library(0).expect("library")[0].id;
            let c = s.chapters(id).expect("chapters")[0].id;
            s.set_read(&[c], true).expect("read");
            s.set_bookmarked(c, true).expect("bookmark");
            (id, c)
        };
        f.state.auth = proxy().into();
        let bo = [("remote-user", "bo"), ("remote-groups", "tankobon-guest")];
        let st = &f.state;
        let get = async |path: String| ask(st, "GET", &path, PROXY, &bo).await;

        assert_eq!(get("/library".into()).await.0, StatusCode::OK);
        let lib = jb(&get("/api/library".into()).await.1);
        assert_eq!((&lib["series"][0]["started"], &lib["series"][0]["bookmarks"]), (&false.into(), &0.into()));
        let s = jb(&get(format!("/api/series/{series}")).await.1);
        assert_eq!((&s["chapters"][0]["read"], &s["chapters"][0]["bookmarked"]), (&false.into(), &false.into()));
        assert_eq!(get(format!("/api/chapters/{chapter}/pages/0")).await.0, StatusCode::OK);
        assert_eq!(get("/api/updates".into()).await.0, StatusCode::OK);

        for (method, path) in [
            ("GET", "/api/shares".to_owned()),
            ("GET", "/api/history".into()),
            ("GET", "/api/notes".into()),
            ("PUT", format!("/api/chapters/{chapter}/notes/0")),
            ("GET", "/api/extensions".into()),
            ("GET", "/api/events".into()),
            // The live part of Suwayomi's API, and its backups.
            ("GET", "/api/graphql".into()),
            ("GET", "/api/v1/backup/export/file".into()),
            ("POST", "/api/library/scan".into()),
            ("POST", format!("/api/series/{series}/shares")),
            ("PUT", format!("/api/chapters/{chapter}/progress")),
            ("PUT", format!("/api/series/{series}/reader")),
            ("DELETE", "/api/downloads/files".into()),
        ] {
            assert_eq!(ask(st, method, &path, PROXY, &bo).await.0, StatusCode::FORBIDDEN, "{method} {path}");
        }
        // The owner still sees their own.
        let s =
            jb(&ask(st, "GET", &format!("/api/series/{series}"), PROXY, &[("remote-user", "a"), ("remote-groups", "tankobon")]).await.1);
        assert_eq!(s["chapters"][0]["read"], true);
    }

    #[tokio::test]
    async fn another_sites_page_cannot_act() {
        let f = fixture().await;
        let scan = async |site: &'static str| ask(&f.state, "POST", "/api/library/scan", PROXY, &[("sec-fetch-site", site)]).await.0;
        assert_eq!(scan("cross-site").await, StatusCode::FORBIDDEN);
        assert_eq!(scan("same-origin").await, StatusCode::OK);
    }
}
