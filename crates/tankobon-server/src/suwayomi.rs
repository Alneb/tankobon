//! Suwayomi's API (docs/API.md): the whole of its GraphQL at `/api/graphql`, and the `/api/v1` addresses its clients use.
//! It is a translation only: every change goes through the handlers of tankobon's own API, so download-ahead,
//! delete-after-read and the rest behave the same whoever is reading.
//!
//! What clients rely on: every Kotlin Long travels as text (`LongString`), a source is known by Tachiyomi's id (0 is
//! the library folder), category 0 is "Default", and `sourceOrder` counts a series' chapters from 1.
//!
//! `tests/suwayomi.graphqls` is Suwayomi's own schema; a test holds this one against it, so that whatever a client was
//! built to ask is understood here. What tankobon has none of is in `absent.rs`.

mod absent;
mod backup;
mod filter;
mod library;
mod live;
mod meta;
mod settings;
mod sources;

use crate::api::{self, ApiError, ApiResult, not_found, with_store};
use crate::auth::Access;
use crate::{AppState, shares};
use async_graphql::extensions::{Extension as Hook, ExtensionContext, ExtensionFactory, NextPrepareRequest, NextResolve, ResolveInfo};
use async_graphql::http::MultipartOptions;
use async_graphql::{
    Context, Enum, InputValueError, InputValueResult, MergedObject, Object, OutputType, Scalar, ScalarType, Schema, ServerResult,
    SimpleObject, Value,
};
use axum::body::Body;
use axum::extract::{Extension, Path, Query as UrlQuery, State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use std::sync::{Arc, LazyLock};
use tankobon_store::ChapterWant;

type Gql<T> = async_graphql::Result<T>;

static SCHEMA: LazyLock<Schema<Query, Mutation, live::Subscription>> = LazyLock::new(|| {
    Schema::build(Query::default(), Mutation::default(), live::Subscription)
        .register_output_type::<meta::MetaType>()
        .extension(Gate)
        .limit_depth(16)
        .limit_complexity(2000)
        .finish()
});

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/graphql", post(graphql).get(live))
        .route("/api/v1/settings/about", get(|| async { Json(AboutServer::default()) }))
        .route("/api/v1/backup/export/file", get(backup::export))
        .route("/api/v1/manga/{id}/thumbnail", get(api::cover))
        .route("/api/v1/manga/{id}/chapter/{place}/page/{n}", get(page))
        .route("/api/v1/chapter/{id}/download", get(shares::owner_chapter_file))
}

// ---- Who is asking

/// The server, and what whoever asks may do with it.
#[derive(Clone)]
pub(super) struct Here {
    app: AppState,
    access: Access,
}

impl std::ops::Deref for Here {
    type Target = AppState;
    fn deref(&self) -> &AppState {
        &self.app
    }
}

impl Here {
    /// May look through the library and read. Whatever is answered leaves out how far the owner is.
    fn guest(&self) -> bool {
        self.access == Access::Read
    }
}

fn state<'a>(ctx: &Context<'a>) -> Gql<&'a Here> {
    ctx.data::<Here>()
}

/// All a guest may ask for at the top; everything else is refused, so what is added later starts out closed. The two
/// `fetch`es a reader sends before it opens a series change nothing for a guest: they get what is known.
const MAY_ASK: &[&str] = &[
    "aboutServer",
    "categories",
    "category",
    "chapter",
    "chapters",
    "downloadStatus",
    "lastUpdateTimestamp",
    "libraryUpdateStatus",
    "manga",
    "mangas",
    "metas",
    "source",
    "sources",
    "trackRecords",
    "trackers",
    "fetchChapterPages",
    "fetchChapters",
    "fetchManga",
    "fetchMangaAndChapters",
];

/// What is the owner's further down: a source's settings can hold a password.
const OWNERS: &[&str] = &["preferences", "filters", "extension"];

struct Gate;

impl ExtensionFactory for Gate {
    fn create(&self) -> Arc<dyn Hook> {
        Arc::new(Gate)
    }
}

#[async_trait::async_trait]
impl Hook for Gate {
    /// Reading a query goes one call deeper for each bracket in it, so one that nests without end would run out of stack
    /// and take the server down. No client nests half as deep as this.
    async fn prepare_request(
        &self,
        ctx: &ExtensionContext<'_>,
        request: async_graphql::Request,
        next: NextPrepareRequest<'_>,
    ) -> ServerResult<async_graphql::Request> {
        if nesting(&request.query) > MAX_NESTING || request.variables.values().any(|v| nested(v) > MAX_NESTING) {
            return Err(async_graphql::ServerError::new("The question is nested too deep.", None));
        }
        next.run(ctx, request).await
    }

    async fn resolve(&self, ctx: &ExtensionContext<'_>, info: ResolveInfo<'_>, next: NextResolve<'_>) -> ServerResult<Option<Value>> {
        // Without a word on who asks, nobody may.
        let guest = ctx.data::<Here>().map_or(true, Here::guest);
        let top = info.path_node.parent.is_none();
        let allowed = if top { info.name.starts_with("__") || MAY_ASK.contains(&info.name) } else { !OWNERS.contains(&info.name) };
        if guest && !allowed {
            return Err(async_graphql::ServerError::new("Your account can read here, not change things.", None));
        }
        next.run(ctx, info).await
    }
}

const MAX_NESTING: usize = 24;

/// How deep the brackets of a query go, texts and comments aside.
fn nesting(query: &str) -> usize {
    let (mut depth, mut most, mut rest) = (0_usize, 0, query);
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        rest = match c {
            '#' => after.find(['\n', '\r']).map_or("", |i| &after[i..]),
            '"' if after.starts_with("\"\"") => past(&after[2..], "\"\"\"", "\\\"\"\""),
            '"' => past(after, "\"", "\\"),
            '{' | '[' | '(' => {
                depth += 1;
                most = most.max(depth);
                after
            }
            '}' | ']' | ')' => {
                depth = depth.saturating_sub(1);
                after
            }
            _ => after,
        };
    }
    most
}

/// What comes after the end of a text; `escape` (with the character behind a lone backslash) does not end it.
fn past<'a>(mut s: &'a str, end: &str, escape: &str) -> &'a str {
    loop {
        if let Some(after) = s.strip_prefix(escape) {
            s = if escape == "\\" { after.get(after.chars().next().map_or(0, char::len_utf8)..).unwrap_or("") } else { after };
        } else if let Some(after) = s.strip_prefix(end) {
            return after;
        } else if let Some(c) = s.chars().next() {
            s = &s[c.len_utf8()..];
        } else {
            return s;
        }
    }
}

fn nested(v: &Value) -> usize {
    match v {
        Value::List(l) => 1 + l.iter().map(nested).max().unwrap_or(0),
        Value::Object(o) => 1 + o.values().map(nested).max().unwrap_or(0),
        _ => 0,
    }
}

/// An answer in words the client shows.
fn refused(why: &str) -> async_graphql::Error {
    async_graphql::Error::new(why)
}

impl From<ApiError> for async_graphql::Error {
    fn from(e: ApiError) -> Self {
        async_graphql::Error::new(e.1)
    }
}

// ---- In and out

const MAX_ASKED: usize = 2 << 20;
/// With a file: a backup or an extension.
const MAX_SENT: usize = 64 << 20;

async fn graphql(State(app): State<AppState>, Extension(access): Extension<Access>, headers: HeaderMap, body: Body) -> ApiResult<Response> {
    let kind = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default();
    let files = kind.starts_with("multipart/form-data") && access == Access::Full;
    if !files && !kind.starts_with("application/json") {
        return Err(ApiError(StatusCode::UNSUPPORTED_MEDIA_TYPE, "ask in JSON".into()));
    }
    let max = if files { MAX_SENT } else { MAX_ASKED };
    let body = axum::body::to_bytes(body, max).await.map_err(|e| ApiError(StatusCode::PAYLOAD_TOO_LARGE, e.to_string()))?;
    let opts = MultipartOptions::default().max_file_size(MAX_SENT).max_num_files(1);
    let asked = async_graphql::http::receive_body(Some(kind), &body[..], opts).await;
    let asked = asked.map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(SCHEMA.execute(asked.data(Here { app, access })).await).into_response())
}

/// The subscriptions' WebSocket. A page of another site can open one with a signed-in browser, and changes can be asked
/// for on it too, so only this site's own pages and programs (which send no `Origin`) may.
async fn live(
    State(app): State<AppState>,
    Extension(access): Extension<Access>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> ApiResult<Response> {
    let text = |h| headers.get(h).and_then(|v: &header::HeaderValue| v.to_str().ok());
    let own = |origin: &str| origin.split_once("://").map(|(_, host)| host) == text(header::HOST);
    if text(header::ORIGIN).is_some_and(|o| !own(o)) || headers.get("sec-fetch-site").is_some_and(|v| v == "cross-site") {
        return Err(ApiError(StatusCode::FORBIDDEN, "refused: another site asked for this".into()));
    }
    let ws = ws.protocols(live::PROTOCOLS).max_message_size(MAX_ASKED);
    let protocol = live::protocol(ws.selected_protocol().and_then(|p| p.to_str().ok()));
    Ok(ws.on_upgrade(move |socket| live::serve(socket, Here { app, access }, protocol)))
}

/// A page by its chapter's place in the series, which is how Suwayomi's own page addresses are made.
async fn page(
    State(st): State<AppState>,
    Path((id, place, n)): Path<(i64, i64, usize)>,
    q: UrlQuery<api::Width>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let rows = with_store(&st, move |s| s.chapter_rows(&ChapterWant { series: Some(id), ..Default::default() })).await?;
    let chapter = rows.iter().find(|c| c.place == place).ok_or_else(|| not_found("chapter"))?.row.id;
    api::page(State(st), Path((chapter, n)), q, headers).await
}

// ---- Shared types

/// A 64-bit number as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(into = "String")]
struct LongString(i64);

impl std::fmt::Display for LongString {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl From<LongString> for String {
    fn from(n: LongString) -> String {
        n.0.to_string()
    }
}

#[Scalar(name = "LongString")]
impl ScalarType for LongString {
    fn parse(value: Value) -> InputValueResult<Self> {
        let n = match &value {
            Value::String(s) => s.trim().parse().ok(),
            Value::Number(n) => n.as_i64(),
            _ => None,
        };
        n.map(LongString).ok_or_else(|| InputValueError::expected_type(value))
    }

    fn to_value(&self) -> Value {
        Value::String(self.0.to_string())
    }
}

/// A place in a list: how many came before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cursor(usize);

#[Scalar(name = "Cursor")]
impl ScalarType for Cursor {
    fn parse(value: Value) -> InputValueResult<Self> {
        let n = match &value {
            Value::String(s) => s.parse().ok(),
            Value::Number(n) => n.as_u64().and_then(|n| n.try_into().ok()),
            _ => None,
        };
        n.map(Cursor).ok_or_else(|| InputValueError::expected_type(value))
    }

    fn to_value(&self) -> Value {
        Value::String(self.0.to_string())
    }
}

/// What is not known counts as the lowest either way, so the `NULLS` ones sort like their plain ones.
#[derive(Clone, Copy, PartialEq, Eq, Enum)]
enum SortOrder {
    Asc,
    Desc,
    AscNullsFirst,
    DescNullsFirst,
    AscNullsLast,
    DescNullsLast,
}

impl SortOrder {
    fn down(self) -> bool {
        matches!(self, Self::Desc | Self::DescNullsFirst | Self::DescNullsLast)
    }
}

#[derive(SimpleObject, Clone)]
struct PageInfo {
    has_next_page: bool,
    has_previous_page: bool,
    start_cursor: Option<Cursor>,
    end_cursor: Option<Cursor>,
}

#[derive(SimpleObject, Clone)]
#[graphql(concrete(name = "MangaEdge", params(library::Manga)))]
#[graphql(concrete(name = "ChapterEdge", params(library::Chapter)))]
#[graphql(concrete(name = "CategoryEdge", params(library::Category)))]
#[graphql(concrete(name = "SourceEdge", params(sources::Source)))]
#[graphql(concrete(name = "ExtensionEdge", params(sources::Extension)))]
#[graphql(concrete(name = "ExtensionStoreEdge", params(sources::ExtensionStore)))]
#[graphql(concrete(name = "MetaEdge", params(meta::GlobalMeta)))]
#[graphql(concrete(name = "TrackerEdge", params(absent::Tracker)))]
#[graphql(concrete(name = "TrackRecordEdge", params(absent::TrackRecord)))]
struct Edge<T: OutputType> {
    cursor: Cursor,
    node: T,
}

/// A Suwayomi connection.
#[derive(SimpleObject, Clone)]
#[graphql(concrete(name = "MangaNodeList", params(library::Manga)))]
#[graphql(concrete(name = "ChapterNodeList", params(library::Chapter)))]
#[graphql(concrete(name = "CategoryNodeList", params(library::Category)))]
#[graphql(concrete(name = "SourceNodeList", params(sources::Source)))]
#[graphql(concrete(name = "ExtensionNodeList", params(sources::Extension)))]
#[graphql(concrete(name = "ExtensionStoreNodeList", params(sources::ExtensionStore)))]
#[graphql(concrete(name = "GlobalMetaNodeList", params(meta::GlobalMeta)))]
#[graphql(concrete(name = "TrackerNodeList", params(absent::Tracker)))]
#[graphql(concrete(name = "TrackRecordNodeList", params(absent::TrackRecord)))]
struct NodeList<T: OutputType>
where
    Edge<T>: OutputType,
{
    nodes: Vec<T>,
    /// The first and the last, as Suwayomi itself fills it in.
    edges: Vec<Edge<T>>,
    page_info: PageInfo,
    /// All that fit the conditions, not only the ones on this page.
    total_count: usize,
}

#[derive(Default)]
struct Paging {
    before: Option<Cursor>,
    after: Option<Cursor>,
    first: Option<i32>,
    last: Option<i32>,
    offset: Option<i32>,
}

impl<T: OutputType + Clone> NodeList<T>
where
    Edge<T>: OutputType,
{
    fn cut(all: Vec<T>, p: Paging) -> Self {
        let size = |n: Option<i32>| n.map(|n| usize::try_from(n).unwrap_or(0));
        let total = all.len();
        let mut end = p.before.map_or(total, |c| c.0.min(total));
        let mut from = p.after.map_or(0, |c| c.0.saturating_add(1)).saturating_add(size(p.offset).unwrap_or(0)).min(end);
        if let Some(n) = size(p.first) {
            end = end.min(from.saturating_add(n));
        }
        if let Some(n) = size(p.last) {
            from = from.max(end.saturating_sub(n));
        }
        let nodes: Vec<T> = all.into_iter().skip(from).take(end - from).collect();
        let edge = |i: usize| Edge { cursor: Cursor(from + i), node: nodes[i].clone() };
        let edges = match nodes.len() {
            0 => Vec::new(),
            1 => vec![edge(0)],
            n => vec![edge(0), edge(n - 1)],
        };
        let page_info = PageInfo {
            has_next_page: end < total,
            has_previous_page: from > 0,
            start_cursor: edges.first().map(|e| e.cursor),
            end_cursor: edges.last().map(|e| e.cursor),
        };
        NodeList { nodes, edges, page_info, total_count: total }
    }

    fn all(nodes: Vec<T>) -> Self {
        Self::cut(nodes, Paging::default())
    }
}

/// The inputs of mutations: each has the client's own mark, which is sent back.
macro_rules! inputs {
    ($($(#[$a:meta])* $name:ident { $($(#[$m:meta])* $f:ident: $t:ty),* $(,)? })*) => {$(
        $(#[$a])*
        #[derive(async_graphql::InputObject)]
        #[allow(dead_code)]
        struct $name {
            client_mutation_id: Option<String>,
            $($(#[$m])* $f: $t,)*
        }
    )*};
}

macro_rules! payloads {
    ($($name:ident { $($f:ident: $t:ty),* $(,)? })*) => {$(
        #[derive(async_graphql::SimpleObject)]
        struct $name {
            client_mutation_id: Option<String>,
            $($f: $t,)*
        }
    )*};
}
use {inputs, payloads};

// ---- The roots

#[derive(SimpleObject, serde::Serialize)]
#[graphql(name = "AboutServerPayload")]
#[serde(rename_all = "camelCase")]
struct AboutServer {
    name: &'static str,
    version: &'static str,
    revision: &'static str,
    build_type: &'static str,
    build_time: LongString,
    github: &'static str,
    discord: &'static str,
}

impl Default for AboutServer {
    fn default() -> Self {
        AboutServer {
            name: "tankobon",
            version: env!("CARGO_PKG_VERSION"),
            revision: "",
            build_type: "Stable",
            build_time: LongString(0),
            github: env!("CARGO_PKG_REPOSITORY"),
            discord: "",
        }
    }
}

#[derive(Default)]
struct AboutQuery;

#[Object]
impl AboutQuery {
    async fn about_server(&self) -> AboutServer {
        AboutServer::default()
    }
}

#[derive(MergedObject, Default)]
struct Query(
    AboutQuery,
    library::LibraryQuery,
    sources::SourceQuery,
    meta::MetaQuery,
    settings::SettingsQuery,
    backup::BackupQuery,
    absent::AbsentQuery,
);

#[derive(MergedObject, Default)]
struct Mutation(
    library::LibraryMutation,
    sources::SourceMutation,
    meta::GlobalMetaMutation,
    meta::CategoryMetaMutation,
    meta::ChapterMetaMutation,
    meta::MangaMetaMutation,
    meta::SourceMetaMutation,
    settings::SettingsMutation,
    backup::BackupMutation,
    absent::AbsentMutation,
);

#[cfg(test)]
mod tests {
    //! The queries are atlas's own, word for word (its manga plugin's `suwayomi.js`, `Suwayomi.java`, `Browse.java`):
    //! that plugin working unchanged is what this module is for.
    use crate::AppState;
    use crate::tests::{call, fixture, get, jb, send};
    use axum::http::StatusCode;
    use serde_json::{Value, json};

    const LIBRARY: &str = "{ mangas(condition: {inLibrary: true}) { nodes { id title thumbnailUrl downloadCount user { unreadCount } categories { nodes { name default } } } } categories { nodes { id name order default } } }";
    const CHAPTERS: &str = "query($id: Int!) { chapters(condition: {mangaId: $id}, order: [{by: CHAPTER_NUMBER}, {by: SOURCE_ORDER}]) { nodes { id name isDownloaded user { isRead lastPageRead lastReadAt } } } }";
    const THING: &str = "query($id: Int!) { manga(id: $id) { title sourceId url author description } }";
    const DETAILS: &str = "query($id: Int!) { manga(id: $id) { id title thumbnailUrl author artist description genre status initialized source { displayName } user { inLibrary } categories { nodes { id name default } } chapters { totalCount } } }";
    const FILL: &str = "mutation($id: Int!, $manga: Boolean!, $chapters: Boolean!) { fetchMangaAndChapters(input: {id: $id, fetchManga: $manga, fetchChapters: $chapters}) { manga { id chapters { totalCount } } } }";
    const FETCH: &str = "mutation($source: LongString!, $type: FetchSourceMangaType!, $page: Int!, $query: String) { fetchSourceManga(input: {source: $source, type: $type, page: $page, query: $query}) { hasNextPage mangas { id title thumbnailUrl user { inLibrary } } } }";
    const MARK: &str = "mutation($id: Int!, $page: Int!, $read: Boolean!) { updateChapter(input: {id: $id, patch: {lastPageRead: $page, isRead: $read}}) { chapter { id } } }";
    const IN_LIBRARY: &str =
        "mutation($id: Int!, $inLibrary: Boolean!) { updateManga(input: {id: $id, patch: {inLibrary: $inLibrary}}) { clientMutationId } }";
    const SET_CATEGORIES: &str = "mutation($id: Int!, $add: [Int!], $remove: [Int!]) { updateMangaCategories(input: {id: $id, patch: {addToCategories: $add, removeFromCategories: $remove}}) { clientMutationId } }";
    const PAGES: &str = "mutation($id: Int!) { fetchChapterPages(input: {chapterId: $id}) { pages } }";
    const ENQUEUE: &str = "mutation($ids: [Int!]!) { enqueueChapterDownloads(input: {ids: $ids}) { clientMutationId } }";
    const QUEUE: &str = "query { downloadStatus { state queue { progress state chapter { id name mangaId } } } }";
    const SOURCES: &str = "{ sources { nodes { id name lang displayName iconUrl isNsfw supportsLatest } } }";

    async fn raw(st: &AppState, query: &str, variables: Value) -> Value {
        let (s, b) = call(st, send("POST", "/api/graphql", &json!({ "query": query, "variables": variables }).to_string())).await;
        assert_eq!(s, StatusCode::OK, "{query}");
        jb(&b)
    }

    async fn ask(st: &AppState, query: &str, variables: Value) -> Value {
        let mut v = raw(st, query, variables).await;
        assert!(v.get("errors").is_none(), "{query}: {v}");
        v["data"].take()
    }

    /// An online series in the library with three chapters: its id and theirs, in reading order.
    fn online(st: &AppState) -> (i64, Vec<i64>) {
        let mut s = st.store.lock().expect("store");
        let series =
            tankobon_store::RemoteSeriesIn { url: "/m/1".into(), title: "Blue".into(), status: "on hiatus".into(), ..Default::default() };
        let ch: Vec<_> = (1..=3)
            .rev()
            .map(|i| tankobon_store::RemoteChapterIn {
                url: format!("/c/{i}"),
                name: format!("Chapter {i}"),
                number: Some(f64::from(i)),
                ..Default::default()
            })
            .collect();
        let id = s.sync_remote(9_007_199_254_740_993, &series, &ch, true, 1000).expect("sync").series_id;
        (id, s.chapters(id).expect("chapters").iter().map(|c| c.id).collect())
    }

    #[tokio::test]
    async fn atlas_reads_the_library_and_a_chapter() {
        let f = fixture().await;
        let lib = ask(&f.state, LIBRARY, json!({})).await;
        let alpha = &lib["mangas"]["nodes"][0];
        assert_eq!((&alpha["title"], &alpha["downloadCount"], &alpha["user"]["unreadCount"]), (&json!("Alpha"), &json!(2), &json!(2)));
        assert_eq!(alpha["categories"]["nodes"], json!([{ "name": "Default", "default": true }]));
        assert_eq!(lib["categories"]["nodes"], json!([{ "id": 0, "name": "Default", "order": 0, "default": true }]));
        let id = alpha["id"].as_i64().expect("id");
        assert_eq!(alpha["thumbnailUrl"], format!("/api/v1/manga/{id}/thumbnail"));

        let ch = ask(&f.state, CHAPTERS, json!({ "id": id })).await;
        let first = &ch["chapters"]["nodes"][0];
        assert_eq!((&first["name"], &first["isDownloaded"]), (&json!("Chapter 1"), &json!(true)));
        assert_eq!(first["user"], json!({ "isRead": false, "lastPageRead": 0, "lastReadAt": "0" }));

        // The pages: at the addresses answered, and at the ones Suwayomi would make.
        let c = first["id"].as_i64().expect("id");
        let pages = ask(&f.state, PAGES, json!({ "id": c })).await["fetchChapterPages"]["pages"].take();
        assert_eq!(pages.as_array().map(Vec::len), Some(2));
        assert_eq!(get(&f.state, pages[1].as_str().expect("url")).await, (StatusCode::OK, "Chapter 1.cbz/2.jpg".into()));
        let made = format!("/api/v1/manga/{id}/chapter/2/page/0");
        assert_eq!(get(&f.state, &made).await, (StatusCode::OK, "Chapter 2.cbz/1.jpg".into()));
        assert_eq!(get(&f.state, &format!("/api/v1/manga/{id}/chapter/3/page/0")).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn atlas_writes_back_where_you_are() {
        let f = fixture().await;
        let (id, c) = online(&f.state);
        let user = async |n: usize| ask(&f.state, CHAPTERS, json!({ "id": id })).await["chapters"]["nodes"][n]["user"].take();
        ask(&f.state, MARK, json!({ "id": c[0], "page": 4, "read": false })).await;
        let u = user(0).await;
        assert_eq!((&u["isRead"], &u["lastPageRead"]), (&json!(false), &json!(4)));
        assert_ne!(u["lastReadAt"], "0");
        ask(&f.state, MARK, json!({ "id": c[0], "page": 9, "read": true })).await;
        assert_eq!(user(0).await["isRead"], true);
        // Read again from the start: no longer read, as Suwayomi does.
        ask(&f.state, MARK, json!({ "id": c[0], "page": 1, "read": false })).await;
        let u = user(0).await;
        assert_eq!((&u["isRead"], &u["lastPageRead"]), (&json!(false), &json!(1)));
    }

    #[tokio::test]
    async fn atlas_manages_series_categories_and_downloads() {
        let f = fixture().await;
        let (id, c) = online(&f.state);
        let thing = ask(&f.state, THING, json!({ "id": id })).await;
        // Past what a JavaScript number holds: text, or atlas's notes would lose their series.
        assert_eq!((&thing["manga"]["sourceId"], &thing["manga"]["url"]), (&json!("9007199254740993"), &json!("/m/1")));

        let weekly = f.state.store.lock().expect("s").create_category("Weekly").expect("category");
        ask(&f.state, SET_CATEGORIES, json!({ "id": id, "add": [weekly], "remove": [] })).await;
        let d = ask(&f.state, DETAILS, json!({ "id": id })).await["manga"].take();
        assert_eq!(d["categories"]["nodes"], json!([{ "id": weekly, "name": "Weekly", "default": false }]));
        assert_eq!((&d["status"], &d["initialized"], &d["chapters"]["totalCount"]), (&json!("ON_HIATUS"), &json!(true), &json!(3)));
        ask(&f.state, SET_CATEGORIES, json!({ "id": id, "add": [], "remove": [weekly] })).await;

        ask(&f.state, ENQUEUE, json!({ "ids": [c[1]] })).await;
        let q = ask(&f.state, QUEUE, json!({})).await["downloadStatus"].take();
        assert_eq!(q["state"], "STARTED");
        assert_eq!(
            q["queue"],
            json!([{ "progress": 0.0, "state": "QUEUED", "chapter": { "id": c[1], "name": "Chapter 2", "mangaId": id } }])
        );

        ask(&f.state, IN_LIBRARY, json!({ "id": id, "inLibrary": false })).await;
        assert_eq!(ask(&f.state, DETAILS, json!({ "id": id })).await["manga"]["user"]["inLibrary"], false);
    }

    #[tokio::test]
    async fn atlas_browses_and_hears_what_is_wrong() {
        let f = fixture().await;
        let (id, _) = online(&f.state);
        let sources = ask(&f.state, SOURCES, json!({})).await;
        assert_eq!(
            (&sources["sources"]["nodes"][0]["id"], &sources["sources"]["nodes"][0]["displayName"]),
            (&json!("0"), &json!("Local source"))
        );
        let search = |q: &str| json!({ "source": "0", "type": "SEARCH", "page": 1, "query": q });
        let hits = async |q: &str| ask(&f.state, FETCH, search(q)).await["fetchSourceManga"]["mangas"].as_array().map(Vec::len);
        assert_eq!((hits("alp").await, hits("zzz").await), (Some(1), Some(0)));
        // atlas looks for these words to say that the extension is gone.
        let gone = raw(&f.state, FILL, json!({ "id": id, "manga": false, "chapters": true })).await;
        assert_eq!(gone["errors"][0]["message"], "Source not installed: 9007199254740993");
        let gone = raw(&f.state, FETCH, json!({ "source": "5", "type": "POPULAR", "page": 1 })).await;
        assert_eq!(gone["errors"][0]["message"], "Source not installed: 5");
    }

    // ---- Mihon, and the rest of what Suwayomi has

    const EXTENSION: &str = include_str!("../tests/suwayomi/extension.graphql");
    const MIHON: &str = include_str!("../tests/suwayomi/mihon.graphql");

    /// One operation of a client's own document, asked as whoever `headers` say.
    async fn operation(st: &AppState, document: &str, name: &str, variables: Value, headers: &[(&str, &str)]) -> Value {
        // Clients send only the operation and its fragments; so does this.
        let doc = async_graphql::parser::parse_query(document).expect("document");
        assert!(doc.operations.iter().any(|(n, _)| n.is_some_and(|n| n == name)), "{name} is not in the document");
        let mut parts = Vec::new();
        let starts: Vec<usize> = ["query ", "mutation ", "fragment "]
            .iter()
            .flat_map(|k| document.match_indices(k).map(|(i, _)| i))
            .filter(|&i| i == 0 || document.as_bytes()[i - 1] == b'\n')
            .collect();
        for &s in &starts {
            let end = starts.iter().copied().filter(|&e| e > s).min().unwrap_or(document.len());
            parts.push(&document[s..end]);
        }
        let named = |p: &str, n: &str| p.split(|c: char| !c.is_alphanumeric()).nth(1) == Some(n);
        let mut text = (*parts.iter().find(|p| named(p, name)).expect("operation")).to_owned();
        while let Some(f) = parts.iter().find(|p| {
            p.starts_with("fragment ") && !text.contains(**p) && {
                let n = p.split_whitespace().nth(1).expect("name");
                text.contains(&format!("...{n}"))
            }
        }) {
            text.push_str(f);
        }
        let mut r = send("POST", "/api/graphql", &json!({ "query": text, "variables": variables }).to_string());
        for (k, v) in headers {
            r.headers_mut().insert(axum::http::HeaderName::try_from(*k).expect("name"), v.parse().expect("value"));
        }
        r.extensions_mut().insert(axum::extract::ConnectInfo(std::net::SocketAddr::from(([10, 89, 2, 1], 5000))));
        let (s, b) = call(st, r).await;
        assert_eq!(s, StatusCode::OK, "{name}");
        jb(&b)
    }

    /// Every type, field, argument and enum value of Suwayomi's schema is here, spelled and typed the same.
    #[test]
    fn everything_suwayomi_has_is_here() {
        use async_graphql::parser::types::{TypeKind, TypeSystemDefinition};
        use std::collections::BTreeMap;
        let read = |text: &str| -> BTreeMap<String, BTreeMap<String, String>> {
            let doc = async_graphql::parser::parse_schema(text).expect("schema");
            let mut out: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
            for d in doc.definitions {
                let TypeSystemDefinition::Type(t) = d else { continue };
                let (name, mut has) = (t.node.name.node.to_string(), BTreeMap::new());
                match t.node.kind {
                    TypeKind::Object(o) => {
                        for f in o.fields {
                            for a in &f.node.arguments {
                                has.insert(format!("{}({})", f.node.name.node, a.node.name.node), a.node.ty.node.to_string());
                            }
                            has.insert(f.node.name.node.to_string(), f.node.ty.node.to_string());
                        }
                    }
                    TypeKind::InputObject(o) => {
                        has.extend(o.fields.into_iter().map(|f| (f.node.name.node.to_string(), f.node.ty.node.to_string())));
                    }
                    TypeKind::Enum(e) => has.extend(e.values.into_iter().map(|v| (v.node.value.node.to_string(), String::new()))),
                    TypeKind::Union(u) => has.extend(u.members.into_iter().map(|m| (m.node.to_string(), String::new()))),
                    TypeKind::Scalar => {}
                    // Relay's plumbing, which every list has without being asked by that name.
                    TypeKind::Interface(_) => continue,
                }
                out.insert(name, has);
            }
            out
        };
        let (theirs, ours) = (read(include_str!("../tests/suwayomi/schema.graphqls")), read(&super::SCHEMA.sdl()));
        let mut missing = Vec::new();
        for (name, has) in &theirs {
            if name.starts_with("__") || name == "Node" || ["Int", "Float", "String", "Boolean"].contains(&name.as_str()) {
                continue;
            }
            let Some(mine) = ours.get(name) else {
                // Named in the schema, but no question leads to them.
                if !["DownloadEdge", "DownloadNodeList", "PartialSettingsType"].contains(&name.as_str()) {
                    missing.push(format!("type {name}"));
                }
                continue;
            };
            for (field, ty) in has {
                match mine.get(field) {
                    None => missing.push(format!("{name}.{field}: {ty}")),
                    // An input may ask less, an answer may promise more.
                    Some(t) if t.trim_end_matches('!') != ty.trim_end_matches('!') => {
                        missing.push(format!("{name}.{field}: {ty}, not {t}"))
                    }
                    Some(_) => {}
                }
            }
        }
        assert!(missing.is_empty(), "{} missing:\n{}", missing.len(), missing.join("\n"));
        assert!(theirs.len() > 300, "the whole schema was read");
    }

    #[tokio::test]
    async fn mihons_extension_finds_opens_and_reads() {
        let f = fixture().await;
        let st = &f.state;
        let ask = async |name: &str, v: Value| {
            let mut r = operation(st, EXTENSION, name, v, &[]).await;
            assert!(r.get("errors").is_none(), "{name}: {r}");
            r["data"].take()
        };
        assert_eq!(ask("GetCategories", json!({})).await["categories"]["nodes"][0], json!({ "id": 0, "name": "Default" }));
        let title = |t: &str| json!({ "filter": [{ "or": [{ "title": { "likeInsensitive": format!("%{t}%") } }] }] });
        let hits = ask("SearchManga", title("ALPH")).await["mangas"]["nodes"].take();
        assert_eq!(
            (hits.as_array().map(Vec::len), &hits[0]["title"], &hits[0]["chapters"]["totalCount"]),
            (Some(1), &json!("Alpha"), &json!(2))
        );
        assert_eq!(ask("SearchManga", title("nothing")).await["mangas"]["nodes"], json!([]));
        let id = hits[0]["id"].clone();
        let v = json!({ "mangaId": id, "getManga": true, "getChapters": true });
        let d = ask("GetMangaAndChaptersData", v).await;
        // Newest first, as an app lists them.
        assert_eq!((&d["manga"]["title"], &d["chapters"]["nodes"][0]["sourceOrder"]), (&json!("Alpha"), &json!(2)));
        let c = ask("GetChapterId", json!({ "mangaId": id, "chapterSourceorder": 2 })).await["chapters"]["nodes"].take();
        assert_eq!(c, json!([{ "id": d["chapters"]["nodes"][0]["id"] }]));
        let pages = ask("GetPages", json!({ "chapterId": c[0]["id"] })).await["fetchChapterPages"]["pages"].take();
        assert_eq!(get(st, pages[0].as_str().expect("page")).await, (StatusCode::OK, "Chapter 2.cbz/1.jpg".into()));
        let d = ask("FetchMangaAndChapters", json!({ "mangaId": id, "fetchManga": true, "fetchChapters": true })).await;
        assert_eq!(d["fetchMangaAndChapters"]["chapters"].as_array().map(Vec::len), Some(2));
    }

    #[tokio::test]
    async fn mihons_tracker_brings_progress_back() {
        let f = fixture().await;
        let (id, c) = online(&f.state);
        let ask = async |name: &str, v: Value| {
            let mut r = operation(&f.state, MIHON, name, v, &[]).await;
            assert!(r.get("errors").is_none(), "{name}: {r}");
            r["data"].take()
        };
        assert_eq!(ask("SuwayomiGetManga", json!({ "mangaId": id })).await["manga"]["latestReadChapter"], Value::Null);
        let up_to = ask("SuwayomiGetMangaUnreadChapters", json!({ "mangaId": id, "chapterNumber": 2.0 })).await;
        assert_eq!(up_to["chapters"]["nodes"], json!([{ "id": c[0], "chapterNumber": 1.0 }, { "id": c[1], "chapterNumber": 2.0 }]));
        ask("SuwayomiMarkChaptersRead", json!({ "chapters": [c[0]] })).await;
        ask("SuwayomiMarkAndDeleteChapters", json!({ "chapters": [c[1]] })).await;
        ask("SuwayomiUpdateMangaProgress", json!({ "mangaId": id })).await;
        let m = ask("SuwayomiGetManga", json!({ "mangaId": id })).await["manga"].take();
        assert_eq!((&m["latestReadChapter"]["chapterNumber"], &m["unreadCount"]), (&json!(2.0), &json!(1)));
    }

    #[tokio::test]
    async fn a_guest_reads_in_mihon_and_nothing_more() {
        let mut f = fixture().await;
        let (id, c) = {
            let mut s = f.state.store.lock().expect("s");
            let id = s.library(0).expect("library")[0].id;
            let c: Vec<i64> = s.chapters(id).expect("chapters").iter().map(|c| c.id).collect();
            s.set_read(&[c[0]], true).expect("read");
            s.set_bookmarked(c[0], true).expect("bookmark");
            s.set_setting("meta/manga/1/app", "the owner's").expect("meta");
            (id, c)
        };
        let proxy = crate::auth::Proxy {
            trusted: vec!["10.89.2.1".parse().expect("address")],
            full: vec!["tankobon".into()],
            read: vec!["tankobon-guest".into()],
        };
        f.state.auth = crate::auth::Auth::Proxy(proxy).into();
        let bo = [("remote-user", "bo"), ("remote-groups", "tankobon-guest")];
        let ask = async |doc: &str, name: &str, v: Value| operation(&f.state, doc, name, v, &bo).await;

        let r = ask(EXTENSION, "GetMangaAndChaptersData", json!({ "mangaId": id, "getManga": true, "getChapters": true })).await;
        assert_eq!(
            (r.get("errors"), &r["data"]["manga"]["latestReadChapter"], &r["data"]["manga"]["unreadCount"]),
            (None, &Value::Null, &json!(0))
        );
        for (name, v) in [
            ("GetCategories", json!({})),
            ("SearchManga", json!({ "filter": [] })),
            ("FetchMangaAndChapters", json!({ "mangaId": id, "fetchManga": true, "fetchChapters": true })),
            ("GetChapterId", json!({ "mangaId": id, "chapterSourceorder": 1 })),
            ("GetPages", json!({ "chapterId": c[0] })),
        ] {
            let r = ask(EXTENSION, name, v).await;
            assert!(r.get("errors").is_none(), "{name}: {r}");
        }
        // Not which chapters the owner read, however it is asked.
        for q in [
            "chapters(condition: {isRead: true}) { nodes { id } }",
            "chapters(filter: {isBookmarked: {equalTo: true}}) { nodes { id } }",
            "chapters(filter: {or: [{lastReadAt: {greaterThan: \"0\"}}, {lastPageRead: {greaterThan: 0}}]}) { nodes { id } }",
        ] {
            let r = ask(&format!("query Q {{ {q} }}"), "Q", json!({})).await;
            assert_eq!(r["data"]["chapters"]["nodes"], json!([]), "{q}: {r}");
        }
        let r = ask(
            "query Q { mangas { nodes { user { unreadCount bookmarkCount } meta { key } chapters { nodes { isRead lastReadAt } } } } }",
            "Q",
            json!({}),
        )
        .await;
        let m = &r["data"]["mangas"]["nodes"][0];
        assert_eq!((&m["user"], &m["meta"]), (&json!({ "unreadCount": 0, "bookmarkCount": 0 }), &json!([])));
        assert!(m["chapters"]["nodes"].as_array().expect("chapters").iter().all(|c| c["isRead"] == false && c["lastReadAt"] == "0"));

        // Changes, by whatever name they are asked for.
        let r = ask(MIHON, "SuwayomiMarkChaptersRead", json!({ "chapters": [c[1]] })).await;
        assert_eq!(r["errors"][0]["message"], "Your account can read here, not change things.");
        let r =
            ask("mutation M { fetchManga: updateChapter(input: {id: 1, patch: {isRead: true}}) { chapter { id } } }", "M", json!({})).await;
        assert!(r["errors"][0]["message"].as_str().is_some_and(|m| m.starts_with("Your account")), "{r}");
        let r = ask("query Q { sources { nodes { preferences { __typename } } } }", "Q", json!({})).await;
        assert!(r.get("errors").is_some());
        assert!(!f.state.store.lock().expect("s").chapters(id).expect("chapters")[1].read);
    }

    /// Everything at the top that is not on the list, refused to a guest: what is added later too.
    #[tokio::test]
    async fn a_guest_is_refused_all_that_is_not_listed() {
        use async_graphql::parser::types::{TypeKind, TypeSystemDefinition};
        let f = fixture().await;
        let here = super::Here { app: f.state.clone(), access: crate::auth::Access::Read };
        let doc = async_graphql::parser::parse_schema(super::SCHEMA.sdl()).expect("schema");
        let mut n = 0;
        for d in doc.definitions {
            let TypeSystemDefinition::Type(t) = d else { continue };
            let TypeKind::Object(o) = t.node.kind else { continue };
            let root = t.node.name.node.as_str();
            if root != "Query" && root != "Mutation" {
                continue;
            }
            for field in o.fields {
                let name = field.node.name.node.as_str();
                let args: Vec<&async_graphql::parser::types::InputValueDefinition> = field.node.arguments.iter().map(|a| &a.node).collect();
                // Those that need nothing given can be asked for as they are; the others are looked up on the list only.
                if super::MAY_ASK.contains(&name) || args.iter().any(|a| !a.ty.node.nullable) {
                    continue;
                }
                let q = format!("{} {{ {name} {{ __typename }} }}", root.to_lowercase());
                let r = super::SCHEMA.execute(async_graphql::Request::new(&q).data(here.clone())).await;
                assert!(r.errors.iter().any(|e| e.message.starts_with("Your account")), "{q}: {r:?}");
                n += 1;
            }
        }
        assert!(n >= 15, "{n}");
        let r = super::SCHEMA.execute("{ mangas { totalCount } }").await;
        assert!(r.is_err(), "nobody said who is asking");
    }

    /// What would run out of stack is refused before it is read, and the deepest that is let through is answered.
    #[tokio::test]
    async fn nesting_has_an_end() {
        let f = fixture().await;
        let filter = |n: usize| (0..n).fold(json!({ "title": { "includes": "Alph" } }), |f, _| json!({ "or": [f] }));
        let q = "query($f: MangaFilterInput) { mangas(filter: $f) { totalCount } }";
        assert_eq!(ask(&f.state, q, json!({ "f": filter(11) })).await["mangas"]["totalCount"], 1);
        assert_eq!(raw(&f.state, q, json!({ "f": filter(40) })).await["errors"][0]["message"], "The question is nested too deep.");
        for open in ["[", "{a:", "{a(b:[", "\"\\\"\" ["] {
            let r = raw(&f.state, &format!("{{ mangas(filter: {}", open.repeat(20_000)), json!({})).await;
            assert_eq!(r["errors"][0]["message"], "The question is nested too deep.", "{open}");
        }
        assert_eq!(super::nesting("{ a(b: \"[[[\", c: \"\"\"{{ \\\"\"\" {{\"\"\") # ((((\n { d } }"), 2);
    }

    #[tokio::test]
    async fn categories_and_kept_texts() {
        let f = fixture().await;
        let st = &f.state;
        let (id, _) = online(st);
        let make = "mutation($n: String!) { createCategory(input: {name: $n, order: 1, includeInUpdate: EXCLUDE}) { category { id order includeInUpdate } } }";
        let a = ask(st, make, json!({ "n": "A" })).await["createCategory"]["category"]["id"].clone();
        let b = ask(st, make, json!({ "n": "B" })).await["createCategory"]["category"].take();
        assert_eq!((&b["order"], &b["includeInUpdate"]), (&json!(1), &json!("EXCLUDE")));
        let order = "mutation($id: Int!) { updateCategoryOrder(input: {id: $id, position: 1}) { categories { name } } }";
        let names = ask(st, order, json!({ "id": a })).await["updateCategoryOrder"]["categories"].take();
        assert_eq!(names, json!([{ "name": "Default" }, { "name": "A" }, { "name": "B" }]));
        ask(st, "mutation($id: Int!, $c: Int!) { updateMangasCategories(input: {ids: [$id], patch: {addToCategories: [$c]}}) { mangas { id } } }", json!({ "id": id, "c": a })).await;
        let find = "query($c: Int!) { mangas(filter: {categoryId: {equalTo: $c}}) { totalCount edges { cursor node { id } } } }";
        assert_eq!(
            ask(st, find, json!({ "c": a })).await["mangas"],
            json!({ "totalCount": 1, "edges": [{ "cursor": "0", "node": { "id": id } }] })
        );
        let gone = ask(
            st,
            "mutation($c: Int!) { deleteCategory(input: {categoryId: $c}) { category { name } mangas { id } } }",
            json!({ "c": a }),
        )
        .await;
        assert_eq!(gone["deleteCategory"], json!({ "category": { "name": "A" }, "mangas": [{ "id": id }] }));

        let set = "mutation($id: Int!, $k: String!) { setMangaMeta(input: {meta: {mangaId: $id, key: $k, value: \"x\"}}) { meta { key manga { id } } } }";
        for k in ["app/a", "app/b", "other_%"] {
            ask(st, set, json!({ "id": id, "k": k })).await;
        }
        let drop = "mutation($id: Int!) { deleteMangaMetas(input: {items: [{mangaIds: [$id], prefixes: [\"app/\"]}]}) { metas { key } mangas { meta { key value } } } }";
        let r = ask(st, drop, json!({ "id": id })).await["deleteMangaMetas"].take();
        assert_eq!(
            r,
            json!({ "metas": [{ "key": "app/a" }, { "key": "app/b" }], "mangas": [{ "meta": [{ "key": "other_%", "value": "x" }] }] })
        );
        ask(st, "mutation { setGlobalMeta(input: {meta: {key: \"g\", value: \"1\"}}) { meta { key } } }", json!({})).await;
        assert_eq!(ask(st, "{ metas { nodes { key value } } }", json!({})).await["metas"]["nodes"], json!([{ "key": "g", "value": "1" }]));
        assert!(raw(st, set, json!({ "id": 999, "k": "k" })).await.get("errors").is_some());
    }

    #[tokio::test]
    async fn settings_that_are_here_change_and_others_say_so() {
        let f = fixture().await;
        let set = "mutation($s: PartialSettingsTypeInput!) { setSettings(input: {settings: $s}) { settings { globalUpdateInterval excludeCompleted } } }";
        let r = ask(&f.state, set, json!({ "s": { "globalUpdateInterval": 12.0, "excludeCompleted": false, "socksProxyEnabled": false } }))
            .await;
        assert_eq!(r["setSettings"]["settings"], json!({ "globalUpdateInterval": 12.0, "excludeCompleted": false }));
        let r = raw(&f.state, set, json!({ "s": { "excludeCompleted": true, "socksProxyEnabled": true } })).await;
        assert_eq!(r["errors"][0]["message"], "tankobon has no such setting: socksProxyEnabled");
        let r =
            ask(&f.state, "mutation { resetSettings(input: {}) { settings { excludeCompleted globalUpdateInterval } } }", json!({})).await;
        assert_eq!(r["resetSettings"]["settings"], json!({ "excludeCompleted": true, "globalUpdateInterval": 24.0 }));
    }

    #[tokio::test]
    async fn a_backup_goes_out_and_comes_back() {
        let f = fixture().await;
        let (id, c) = online(&f.state);
        ask(&f.state, MARK, json!({ "id": c[0], "page": 9, "read": true })).await;
        let url = ask(&f.state, "mutation { createBackup { url } }", json!({})).await["createBackup"]["url"].take();
        let file = call(&f.state, send("GET", url.as_str().expect("url"), "")).await;
        assert_eq!(file.0, StatusCode::OK);

        let other = fixture().await;
        let mut body = Vec::new();
        let q = json!({ "query": "mutation($b: Upload!) { restoreBackup(input: {backup: $b}) { id status { state totalManga } } }", "variables": { "b": null } });
        for (name, value) in [("operations", q.to_string()), ("map", json!({ "0": ["variables.b"] }).to_string())] {
            body.extend(format!("--X\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").bytes());
        }
        body.extend(
            b"--X\r\nContent-Disposition: form-data; name=\"0\"; filename=\"b.tachibk\"\r\nContent-Type: application/octet-stream\r\n\r\n",
        );
        body.extend(&file.1);
        body.extend(b"\r\n--X--\r\n");
        let r = axum::http::Request::post("/api/graphql").header("content-type", "multipart/form-data; boundary=X");
        let (s, b) = call(&other.state, r.body(axum::body::Body::from(body)).expect("request")).await;
        assert_eq!(s, StatusCode::OK);
        let r = jb(&b);
        assert_eq!(r["data"]["restoreBackup"]["status"], json!({ "state": "SUCCESS", "totalManga": 2 }), "{r}");
        let blue = "{ mangas(condition: {title: \"Blue\"}) { nodes { unreadCount lastReadChapter { name lastPageRead } } } }";
        assert_eq!(
            ask(&other.state, blue, json!({})).await["mangas"]["nodes"],
            json!([{ "unreadCount": 2, "lastReadChapter": { "name": "Chapter 1", "lastPageRead": 9 } }])
        );
        let _ = id;
    }

    #[tokio::test]
    async fn the_queue_is_followed_as_it_changes() {
        use futures_util::StreamExt;
        let f = fixture().await;
        let (_, c) = online(&f.state);
        let here = super::Here { app: f.state.clone(), access: crate::auth::Access::Full };
        let q = "subscription { downloadStatusChanged(input: {maxUpdates: 1}) { initial { position } omittedUpdates updates { type download { chapter { id } } } } }";
        let mut s = std::pin::pin!(super::SCHEMA.execute_stream(async_graphql::Request::new(q).data(here)));
        let mut next = async || {
            let r = tokio::time::timeout(std::time::Duration::from_secs(5), s.next()).await.expect("in time").expect("an answer");
            assert!(r.errors.is_empty(), "{:?}", r.errors);
            r.data.into_json().expect("json")["downloadStatusChanged"].take()
        };
        assert_eq!(next().await, json!({ "initial": [], "omittedUpdates": false, "updates": [] }));
        ask(&f.state, ENQUEUE, json!({ "ids": [c[0], c[1]] })).await;
        let u = next().await;
        assert_eq!((&u["initial"], &u["omittedUpdates"], &u["updates"][0]["type"]), (&Value::Null, &json!(true), &json!("QUEUED")));
        let to = "mutation($id: Int!) { reorderChapterDownload(input: {chapterId: $id, to: 0}) { downloadStatus { queue { chapter { id } } } } }";
        let q = ask(&f.state, to, json!({ "id": c[1] })).await["reorderChapterDownload"]["downloadStatus"]["queue"].take();
        assert_eq!(q, json!([{ "chapter": { "id": c[1] } }, { "chapter": { "id": c[0] } }]));
        assert_eq!(next().await["updates"][0]["type"], "POSITION");
        ask(&f.state, "mutation { clearDownloader(input: {}) { clientMutationId } }", json!({})).await;
        assert_eq!(next().await["updates"][0]["type"], "DEQUEUED");
    }
}
