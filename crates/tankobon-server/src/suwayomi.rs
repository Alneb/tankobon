//! Suwayomi's API, as far as its clients here use it (docs/API.md): GraphQL at `/api/graphql` and the few
//! `/api/v1` addresses. It is a translation only: every change goes through the handlers of tankobon's own API, so
//! download-ahead, delete-after-read and the rest behave the same whoever is reading.
//!
//! What clients rely on: every Kotlin Long travels as text (`LongString`), a source is known by Tachiyomi's id (0 is
//! the library folder), category 0 is "Default", and `sourceOrder` counts a series' chapters from 1.

use crate::api::{self, ApiError, ApiResult, not_found, now, with_store};
use crate::sources::{self, Listing};
use crate::{AppState, downloads, online, shares, updates};
use async_graphql::{
    Context, EmptySubscription, Enum, InputObject, InputValueError, InputValueResult, Object, OutputType, Scalar, ScalarType, Schema,
    SimpleObject, Value,
};
use axum::extract::{Path, Query as UrlQuery, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use std::sync::{Arc, LazyLock};
use tankobon_store::{Category as CategoryRow, ChapterWant, LOCAL, ListedChapter, SeriesRow, SeriesWant, SourceRow, StoreError};

type Gql<T> = async_graphql::Result<T>;

static SCHEMA: LazyLock<Schema<Query, Mutation, EmptySubscription>> =
    LazyLock::new(|| Schema::build(Query, Mutation, EmptySubscription).limit_depth(16).limit_complexity(1000).finish());

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/graphql", post(graphql))
        .route("/api/v1/settings/about", get(|| async { Json(AboutServer::default()) }))
        .route("/api/v1/manga/{id}/thumbnail", get(api::cover))
        .route("/api/v1/manga/{id}/chapter/{place}/page/{n}", get(page))
        .route("/api/v1/chapter/{id}/download", get(shares::owner_chapter_file))
}

async fn graphql(State(st): State<AppState>, Json(req): Json<async_graphql::Request>) -> Json<async_graphql::Response> {
    Json(SCHEMA.execute(req.data(st)).await)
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

impl From<ApiError> for async_graphql::Error {
    fn from(e: ApiError) -> Self {
        async_graphql::Error::new(e.1)
    }
}

fn state<'a>(ctx: &Context<'a>) -> Gql<&'a AppState> {
    ctx.data::<AppState>()
}

// ---- Scalars, enums, inputs

/// A 64-bit number as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LongString(i64);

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

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
enum FetchSourceMangaType {
    Search,
    Popular,
    Latest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Enum)]
enum MangaStatus {
    Unknown,
    Ongoing,
    Completed,
    Licensed,
    PublishingFinished,
    Cancelled,
    OnHiatus,
}

impl MangaStatus {
    /// From the words the library uses (`online::STATUS`).
    fn of(word: &str) -> Self {
        match word {
            "ongoing" => Self::Ongoing,
            "completed" => Self::Completed,
            "licensed" => Self::Licensed,
            "publishing finished" => Self::PublishingFinished,
            "cancelled" => Self::Cancelled,
            "on hiatus" => Self::OnHiatus,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
enum SortOrder {
    Asc,
    Desc,
}

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
enum ChapterOrderBy {
    SourceOrder,
    Name,
    UploadDate,
    ChapterNumber,
    LastReadAt,
    FetchedAt,
}

#[derive(InputObject)]
struct ChapterOrderInput {
    by: ChapterOrderBy,
    by_type: Option<SortOrder>,
}

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
enum MangaOrderBy {
    Id,
    Title,
    InLibraryAt,
    LastFetchedAt,
}

#[derive(InputObject)]
struct MangaOrderInput {
    by: MangaOrderBy,
    by_type: Option<SortOrder>,
}

#[derive(InputObject, Default)]
struct MangaConditionInput {
    id: Option<i64>,
    in_library: Option<bool>,
    source_id: Option<LongString>,
}

#[derive(InputObject, Default)]
struct ChapterConditionInput {
    id: Option<i64>,
    manga_id: Option<i64>,
    is_read: Option<bool>,
    is_downloaded: Option<bool>,
    is_bookmarked: Option<bool>,
}

#[derive(InputObject, Default)]
struct BooleanFilterInput {
    equal_to: Option<bool>,
}

#[derive(InputObject, Default)]
struct ChapterFilterInput {
    in_library: Option<BooleanFilterInput>,
}

#[derive(InputObject)]
struct FetchSourceMangaInput {
    client_mutation_id: Option<String>,
    source: LongString,
    #[graphql(name = "type")]
    kind: FetchSourceMangaType,
    page: u32,
    query: Option<String>,
}

#[derive(InputObject)]
struct FetchMangaAndChaptersInput {
    client_mutation_id: Option<String>,
    id: i64,
    #[graphql(default = true)]
    fetch_manga: bool,
    #[graphql(default = true)]
    fetch_chapters: bool,
}

#[derive(InputObject)]
struct UpdateMangaPatchInput {
    in_library: Option<bool>,
}

#[derive(InputObject)]
struct UpdateMangaInput {
    client_mutation_id: Option<String>,
    id: i64,
    patch: UpdateMangaPatchInput,
}

#[derive(InputObject)]
struct UpdateMangaCategoriesPatchInput {
    add_to_categories: Option<Vec<i64>>,
    remove_from_categories: Option<Vec<i64>>,
    clear_categories: Option<bool>,
}

#[derive(InputObject)]
struct UpdateMangaCategoriesInput {
    client_mutation_id: Option<String>,
    id: i64,
    patch: UpdateMangaCategoriesPatchInput,
}

#[derive(InputObject, Clone, Copy)]
struct UpdateChapterPatchInput {
    is_read: Option<bool>,
    is_bookmarked: Option<bool>,
    last_page_read: Option<i64>,
}

#[derive(InputObject)]
struct UpdateChapterInput {
    client_mutation_id: Option<String>,
    id: i64,
    patch: UpdateChapterPatchInput,
}

#[derive(InputObject)]
struct UpdateChaptersInput {
    client_mutation_id: Option<String>,
    ids: Vec<i64>,
    patch: UpdateChapterPatchInput,
}

#[derive(InputObject)]
struct FetchChapterPagesInput {
    client_mutation_id: Option<String>,
    chapter_id: i64,
}

#[derive(InputObject)]
struct ChapterDownloadsInput {
    client_mutation_id: Option<String>,
    ids: Vec<i64>,
}

#[derive(InputObject)]
struct ChapterDownloadInput {
    client_mutation_id: Option<String>,
    id: i64,
}

/// An input with nothing in it but the client's own mark.
#[derive(InputObject, Default)]
struct BareInput {
    client_mutation_id: Option<String>,
}

// ---- Types

#[derive(SimpleObject)]
struct PageInfo {
    has_next_page: bool,
    has_previous_page: bool,
}

/// A Suwayomi connection. `edges` is left out: Suwayomi itself fills in only the first and last.
#[derive(SimpleObject)]
#[graphql(concrete(name = "MangaNodeList", params(Manga)))]
#[graphql(concrete(name = "ChapterNodeList", params(Chapter)))]
#[graphql(concrete(name = "CategoryNodeList", params(Category)))]
#[graphql(concrete(name = "SourceNodeList", params(Source)))]
struct NodeList<T: OutputType> {
    nodes: Vec<T>,
    page_info: PageInfo,
    /// All that fit the conditions, not only the ones on this page.
    total_count: usize,
}

impl<T: OutputType> NodeList<T> {
    fn cut(all: Vec<T>, offset: Option<usize>, first: Option<usize>) -> Self {
        let (total, from) = (all.len(), offset.unwrap_or(0));
        let nodes: Vec<T> = all.into_iter().skip(from).take(first.unwrap_or(usize::MAX)).collect();
        let page_info = PageInfo { has_next_page: from.saturating_add(nodes.len()) < total, has_previous_page: from > 0 && total > 0 };
        NodeList { nodes, page_info, total_count: total }
    }

    fn all(nodes: Vec<T>) -> Self {
        Self::cut(nodes, None, None)
    }
}

#[derive(Clone)]
struct Category {
    id: i64,
    name: String,
    order: i64,
}

impl Category {
    /// Suwayomi's shelf for series in no category, always there and always first.
    fn none() -> Self {
        Category { id: 0, name: "Default".into(), order: 0 }
    }

    fn list(rows: Vec<CategoryRow>) -> Vec<Self> {
        let own = rows.into_iter().zip(1..).map(|(c, order)| Category { id: c.id, name: c.name, order });
        std::iter::once(Self::none()).chain(own).collect()
    }
}

#[Object(name = "CategoryType")]
impl Category {
    async fn id(&self) -> i64 {
        self.id
    }
    async fn name(&self) -> &str {
        &self.name
    }
    async fn order(&self) -> i64 {
        self.order
    }
    async fn default(&self) -> bool {
        self.id == 0
    }
    async fn mangas(&self, ctx: &Context<'_>) -> Gql<NodeList<Manga>> {
        let want = SeriesWant { in_library: Some(true), category: Some(self.id), ..Default::default() };
        Ok(NodeList::all(mangas(state(ctx)?, want).await?))
    }
}

struct Source {
    id: i64,
    /// None: the library folder, or a source whose extension is gone.
    row: Option<SourceRow>,
}

impl Source {
    fn label(&self) -> String {
        match &self.row {
            Some(r) if r.lang.is_empty() || r.lang == "all" => r.name.clone(),
            Some(r) => format!("{} ({})", r.name, r.lang.to_uppercase()),
            None if self.id == LOCAL => "Local source".into(),
            None => self.id.to_string(),
        }
    }
}

#[Object(name = "SourceType")]
impl Source {
    async fn id(&self) -> LongString {
        LongString(self.id)
    }
    async fn name(&self) -> String {
        self.row.as_ref().map_or_else(|| self.label(), |r| r.name.clone())
    }
    async fn lang(&self) -> &str {
        self.row.as_ref().map_or("localsourcelang", |r| &r.lang)
    }
    async fn display_name(&self) -> String {
        self.label()
    }
    async fn icon_url(&self) -> String {
        self.row.as_ref().map(|r| format!("/api/extensions/{}/icon", r.pkg)).unwrap_or_default()
    }
    async fn is_nsfw(&self) -> bool {
        self.row.as_ref().is_some_and(|r| r.nsfw)
    }
    async fn is_configurable(&self) -> bool {
        self.row.as_ref().is_some_and(|r| r.configurable)
    }
    async fn supports_latest(&self) -> bool {
        self.row.as_ref().is_some_and(|r| r.supports_latest)
    }
}

struct Manga {
    row: SeriesRow,
    /// Every category, asked for once for a whole list.
    categories: Arc<Vec<Category>>,
}

#[derive(SimpleObject)]
#[graphql(name = "MangaUserType")]
struct MangaUser {
    in_library: bool,
    unread_count: i64,
    download_count: i64,
    bookmark_count: i64,
}

#[Object(name = "MangaType")]
impl Manga {
    async fn id(&self) -> i64 {
        self.row.id
    }
    async fn source_id(&self) -> LongString {
        LongString(self.row.source)
    }
    async fn url(&self) -> &str {
        &self.row.url
    }
    async fn title(&self) -> &str {
        &self.row.title
    }
    async fn thumbnail_url(&self) -> String {
        format!("/api/v1/manga/{}/thumbnail", self.row.id)
    }
    async fn artist(&self) -> Option<&str> {
        self.row.artist.as_deref()
    }
    async fn author(&self) -> Option<&str> {
        self.row.author.as_deref()
    }
    async fn description(&self) -> Option<&str> {
        self.row.description.as_deref()
    }
    async fn genre(&self) -> &[String] {
        &self.row.genres
    }
    async fn status(&self) -> MangaStatus {
        MangaStatus::of(&self.row.status)
    }
    /// Whether its details are known, or only a listing named it.
    async fn initialized(&self) -> bool {
        self.row.source == LOCAL || self.row.checked_at.is_some()
    }
    async fn in_library(&self) -> bool {
        self.row.in_library
    }
    async fn in_library_at(&self) -> LongString {
        LongString(self.row.added_at.unwrap_or(0))
    }
    async fn unread_count(&self) -> i64 {
        self.row.unread
    }
    async fn download_count(&self) -> i64 {
        self.row.downloaded
    }
    async fn bookmark_count(&self) -> i64 {
        self.row.bookmarked
    }
    async fn user(&self) -> MangaUser {
        MangaUser {
            in_library: self.row.in_library,
            unread_count: self.row.unread,
            download_count: self.row.downloaded,
            bookmark_count: self.row.bookmarked,
        }
    }
    async fn categories(&self) -> NodeList<Category> {
        let ids: &[i64] = if self.row.categories.is_empty() { &[0] } else { &self.row.categories };
        NodeList::all(self.categories.iter().filter(|c| ids.contains(&c.id)).cloned().collect())
    }
    async fn source(&self, ctx: &Context<'_>) -> Gql<Source> {
        let id = self.row.source;
        Ok(Source { id, row: with_store(state(ctx)?, move |s| s.source(id)).await? })
    }
    async fn chapters(&self, ctx: &Context<'_>) -> Gql<NodeList<Chapter>> {
        Ok(NodeList::all(chapters(state(ctx)?, ChapterWant { series: Some(self.row.id), ..Default::default() }).await?))
    }
}

struct Chapter(ListedChapter);

#[derive(SimpleObject)]
#[graphql(name = "ChapterUserType")]
struct ChapterUser {
    is_read: bool,
    is_bookmarked: bool,
    is_downloaded: bool,
    last_page_read: i64,
    last_read_at: LongString,
}

#[Object(name = "ChapterType")]
impl Chapter {
    async fn id(&self) -> i64 {
        self.0.row.id
    }
    async fn url(&self) -> &str {
        &self.0.row.url
    }
    async fn name(&self) -> &str {
        &self.0.row.name
    }
    /// In milliseconds, as sources give it.
    async fn upload_date(&self) -> LongString {
        LongString(self.0.row.uploaded_at.unwrap_or(0).saturating_mul(1000))
    }
    async fn fetched_at(&self) -> LongString {
        LongString(self.0.row.fetched_at)
    }
    async fn chapter_number(&self) -> f64 {
        self.0.row.number.unwrap_or(-1.0)
    }
    async fn scanlator(&self) -> Option<&str> {
        self.0.row.scanlator.as_deref()
    }
    async fn source_order(&self) -> i64 {
        self.0.place
    }
    async fn manga_id(&self) -> i64 {
        self.0.series_id
    }
    async fn page_count(&self) -> i64 {
        self.0.row.page_count.unwrap_or(-1)
    }
    async fn is_read(&self) -> bool {
        self.0.row.read
    }
    async fn is_bookmarked(&self) -> bool {
        self.0.row.bookmarked
    }
    async fn is_downloaded(&self) -> bool {
        self.0.row.downloaded
    }
    async fn last_page_read(&self) -> i64 {
        self.0.row.last_page
    }
    async fn last_read_at(&self) -> LongString {
        LongString(self.0.row.last_read_at.unwrap_or(0))
    }
    async fn user(&self) -> ChapterUser {
        let c = &self.0.row;
        ChapterUser {
            is_read: c.read,
            is_bookmarked: c.bookmarked,
            is_downloaded: c.downloaded,
            last_page_read: c.last_page,
            last_read_at: LongString(c.last_read_at.unwrap_or(0)),
        }
    }
    async fn manga(&self, ctx: &Context<'_>) -> Gql<Manga> {
        manga(state(ctx)?, self.0.series_id).await
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
enum DownloaderState {
    Started,
    Stopped,
}

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
enum DownloadState {
    Queued,
    Downloading,
    Finished,
    Error,
}

struct Download {
    chapter: i64,
    series: i64,
    position: i64,
    tries: i64,
    state: DownloadState,
    /// From 0 to 1.
    progress: f64,
}

#[Object(name = "DownloadType")]
impl Download {
    async fn progress(&self) -> f64 {
        self.progress
    }
    async fn state(&self) -> DownloadState {
        self.state
    }
    async fn tries(&self) -> i64 {
        self.tries
    }
    async fn position(&self) -> i64 {
        self.position
    }
    async fn chapter(&self, ctx: &Context<'_>) -> Gql<Chapter> {
        chapter(state(ctx)?, self.chapter).await
    }
    async fn manga(&self, ctx: &Context<'_>) -> Gql<Manga> {
        manga(state(ctx)?, self.series).await
    }
}

#[derive(SimpleObject)]
struct DownloadStatus {
    state: DownloaderState,
    queue: Vec<Download>,
}

#[derive(SimpleObject, serde::Serialize)]
#[graphql(name = "AboutServerPayload")]
#[serde(rename_all = "camelCase")]
struct AboutServer {
    name: &'static str,
    version: &'static str,
    build_type: &'static str,
}

impl Default for AboutServer {
    fn default() -> Self {
        AboutServer { name: "tankobon", version: env!("CARGO_PKG_VERSION"), build_type: "Stable" }
    }
}

// ---- Reading the store

async fn mangas(st: &AppState, want: SeriesWant) -> Gql<Vec<Manga>> {
    let (rows, categories) = with_store(st, move |s| Ok((s.series_rows(&want)?, s.categories()?))).await?;
    let categories = Arc::new(Category::list(categories));
    Ok(rows.into_iter().map(|row| Manga { row, categories: categories.clone() }).collect())
}

async fn manga(st: &AppState, id: i64) -> Gql<Manga> {
    mangas(st, SeriesWant { id: Some(id), ..Default::default() }).await?.pop().ok_or_else(|| not_found("series").into())
}

async fn chapters(st: &AppState, want: ChapterWant) -> Gql<Vec<Chapter>> {
    Ok(with_store(st, move |s| s.chapter_rows(&want)).await?.into_iter().map(Chapter).collect())
}

async fn chapter(st: &AppState, id: i64) -> Gql<Chapter> {
    chapters(st, ChapterWant { id: Some(id), ..Default::default() }).await?.pop().ok_or_else(|| not_found("chapter").into())
}

/// Sorts by the first key, ties by the next, and so on: the last key is sorted by first, and the sort keeps ties.
fn sort_chapters(list: &mut [Chapter], order: &[ChapterOrderInput]) {
    for o in order.iter().rev() {
        list.sort_by(|a, b| {
            let (x, y) = (&a.0.row, &b.0.row);
            let by = match o.by {
                ChapterOrderBy::SourceOrder => a.0.place.cmp(&b.0.place),
                ChapterOrderBy::Name => x.name.cmp(&y.name),
                ChapterOrderBy::UploadDate => x.uploaded_at.cmp(&y.uploaded_at),
                ChapterOrderBy::ChapterNumber => x.number.unwrap_or(-1.0).total_cmp(&y.number.unwrap_or(-1.0)),
                ChapterOrderBy::LastReadAt => x.last_read_at.cmp(&y.last_read_at),
                ChapterOrderBy::FetchedAt => x.fetched_at.cmp(&y.fetched_at),
            };
            if o.by_type == Some(SortOrder::Desc) { by.reverse() } else { by }
        });
    }
}

fn sort_mangas(list: &mut [Manga], order: &[MangaOrderInput]) {
    for o in order.iter().rev() {
        list.sort_by(|a, b| {
            let (x, y) = (&a.row, &b.row);
            let by = match o.by {
                MangaOrderBy::Id => x.id.cmp(&y.id),
                MangaOrderBy::Title => x.title.to_lowercase().cmp(&y.title.to_lowercase()),
                MangaOrderBy::InLibraryAt => x.added_at.cmp(&y.added_at),
                MangaOrderBy::LastFetchedAt => x.checked_at.cmp(&y.checked_at),
            };
            if o.by_type == Some(SortOrder::Desc) { by.reverse() } else { by }
        });
    }
}

async fn download_status(st: &AppState) -> Gql<DownloadStatus> {
    let queue: Vec<Download> = downloads::items(st)
        .await?
        .into_iter()
        .map(|i| Download {
            chapter: i.item.chapter_id,
            series: i.item.series_id,
            position: i.item.position,
            tries: i.item.attempts,
            state: match i.item.state.as_str() {
                "downloading" => DownloadState::Downloading,
                "error" => DownloadState::Error,
                _ => DownloadState::Queued,
            },
            progress: match (i.done, i.total) {
                (Some(done), Some(total)) if total > 0 => done as f64 / total as f64,
                _ => 0.0,
            },
        })
        .collect();
    let running = !st.downloads.is_paused() && queue.iter().any(|d| d.state != DownloadState::Error);
    Ok(DownloadStatus { state: if running { DownloaderState::Started } else { DownloaderState::Stopped }, queue })
}

// ---- Queries

struct Query;

#[Object]
impl Query {
    async fn about_server(&self) -> AboutServer {
        AboutServer::default()
    }

    async fn categories(&self, ctx: &Context<'_>) -> Gql<NodeList<Category>> {
        Ok(NodeList::all(Category::list(with_store(state(ctx)?, |s| s.categories()).await?)))
    }

    async fn category(&self, ctx: &Context<'_>, id: i64) -> Gql<Category> {
        let all = Category::list(with_store(state(ctx)?, |s| s.categories()).await?);
        all.into_iter().find(|c| c.id == id).ok_or_else(|| not_found("category").into())
    }

    async fn sources(&self, ctx: &Context<'_>) -> Gql<NodeList<Source>> {
        let rows = with_store(state(ctx)?, |s| s.sources()).await?;
        let online = rows.into_iter().map(|r| Source { id: r.id, row: Some(r) });
        Ok(NodeList::all(std::iter::once(Source { id: LOCAL, row: None }).chain(online).collect()))
    }

    async fn source(&self, ctx: &Context<'_>, id: LongString) -> Gql<Source> {
        let row = with_store(state(ctx)?, move |s| s.source(id.0)).await?;
        if row.is_none() && id.0 != LOCAL {
            return Err(not_installed(id.0));
        }
        Ok(Source { id: id.0, row })
    }

    async fn manga(&self, ctx: &Context<'_>, id: i64) -> Gql<Manga> {
        manga(state(ctx)?, id).await
    }

    async fn mangas(
        &self,
        ctx: &Context<'_>,
        condition: Option<MangaConditionInput>,
        order: Option<Vec<MangaOrderInput>>,
        first: Option<usize>,
        offset: Option<usize>,
    ) -> Gql<NodeList<Manga>> {
        let c = condition.unwrap_or_default();
        let want = SeriesWant { id: c.id, in_library: c.in_library, source: c.source_id.map(|s| s.0), category: None };
        let mut list = mangas(state(ctx)?, want).await?;
        sort_mangas(&mut list, &order.unwrap_or_default());
        Ok(NodeList::cut(list, offset, first))
    }

    async fn chapter(&self, ctx: &Context<'_>, id: i64) -> Gql<Chapter> {
        chapter(state(ctx)?, id).await
    }

    async fn chapters(
        &self,
        ctx: &Context<'_>,
        condition: Option<ChapterConditionInput>,
        filter: Option<ChapterFilterInput>,
        order: Option<Vec<ChapterOrderInput>>,
        first: Option<usize>,
        offset: Option<usize>,
    ) -> Gql<NodeList<Chapter>> {
        let c = condition.unwrap_or_default();
        let want = ChapterWant {
            id: c.id,
            series: c.manga_id,
            read: c.is_read,
            downloaded: c.is_downloaded,
            bookmarked: c.is_bookmarked,
            in_library: filter.and_then(|f| f.in_library).and_then(|f| f.equal_to),
        };
        let mut list = chapters(state(ctx)?, want).await?;
        sort_chapters(&mut list, &order.unwrap_or_default());
        Ok(NodeList::cut(list, offset, first))
    }

    async fn download_status(&self, ctx: &Context<'_>) -> Gql<DownloadStatus> {
        download_status(state(ctx)?).await
    }
}

// ---- Mutations

#[derive(SimpleObject)]
struct FetchSourceMangaPayload {
    client_mutation_id: Option<String>,
    mangas: Vec<Manga>,
    has_next_page: bool,
}

#[derive(SimpleObject)]
struct MangaPayload {
    client_mutation_id: Option<String>,
    manga: Manga,
}

#[derive(SimpleObject)]
struct FetchMangaAndChaptersPayload {
    client_mutation_id: Option<String>,
    manga: Manga,
    chapters: Vec<Chapter>,
}

#[derive(SimpleObject)]
struct UpdateChapterPayload {
    client_mutation_id: Option<String>,
    chapter: Chapter,
}

#[derive(SimpleObject)]
struct UpdateChaptersPayload {
    client_mutation_id: Option<String>,
    chapters: Vec<Chapter>,
}

#[derive(SimpleObject)]
struct FetchChapterPagesPayload {
    client_mutation_id: Option<String>,
    pages: Vec<String>,
    chapter: Chapter,
}

#[derive(SimpleObject)]
struct DownloadsPayload {
    client_mutation_id: Option<String>,
    download_status: DownloadStatus,
}

#[derive(SimpleObject)]
struct BarePayload {
    client_mutation_id: Option<String>,
}

/// In Suwayomi's words, which its clients recognise.
fn not_installed(source: i64) -> async_graphql::Error {
    async_graphql::Error::new(format!("Source not installed: {source}"))
}

/// Asks a series' source for its details and chapters (or scans the library folder for a local one).
async fn refresh(st: &AppState, id: i64) -> Gql<()> {
    let source = manga(st, id).await?.row.source;
    if source != LOCAL && with_store(st, move |s| s.source(source)).await?.is_none() {
        return Err(not_installed(source));
    }
    let _ = online::refresh(State(st.clone()), Path(id)).await?;
    Ok(())
}

async fn patch_chapter(st: &AppState, id: i64, p: UpdateChapterPatchInput) -> Gql<()> {
    let was = chapter(st, id).await?;
    // Reading a read chapter again: unread first (which forgets the page), then where you are.
    if p.is_read == Some(false) && was.0.row.read {
        with_store(st, move |s| s.set_read(&[id], false)).await?;
    }
    match (p.last_page_read, p.is_read) {
        (Some(page), read) => {
            let body = api::ProgressBody { page, finished: read == Some(true), seconds: 0, incognito: false };
            api::progress(State(st.clone()), Path(id), Json(body)).await?;
        }
        (None, Some(true)) => {
            let _ = api::mark_read(State(st.clone()), Json(api::MarkRead { ids: vec![id], read: true })).await?;
        }
        (None, _) => {}
    }
    if let Some(on) = p.is_bookmarked {
        with_store(st, move |s| s.set_bookmarked(id, on)).await?;
    }
    Ok(())
}

async fn enqueue(st: &AppState, ids: Vec<i64>, client_mutation_id: Option<String>) -> Gql<DownloadsPayload> {
    with_store(st, move |s| s.enqueue(&ids, now())).await?;
    st.downloads.changed();
    Ok(DownloadsPayload { client_mutation_id, download_status: download_status(st).await? })
}

async fn dequeue(st: &AppState, ids: Vec<i64>, client_mutation_id: Option<String>) -> Gql<DownloadsPayload> {
    let _ = downloads::dequeue(State(st.clone()), Json(downloads::Dequeue { chapters: Some(ids) })).await?;
    Ok(DownloadsPayload { client_mutation_id, download_status: download_status(st).await? })
}

async fn pause(st: &AppState, paused: bool, input: Option<BareInput>) -> Gql<DownloadsPayload> {
    downloads::pause(State(st.clone()), Json(downloads::Pause { paused })).await;
    let client_mutation_id = input.unwrap_or_default().client_mutation_id;
    Ok(DownloadsPayload { client_mutation_id, download_status: download_status(st).await? })
}

struct Mutation;

#[Object]
impl Mutation {
    /// One page of what a source lists. Every series gets an id, so that the client can open it.
    async fn fetch_source_manga(&self, ctx: &Context<'_>, input: FetchSourceMangaInput) -> Gql<FetchSourceMangaPayload> {
        let st = state(ctx)?;
        let client_mutation_id = input.client_mutation_id;
        let (source, query) = (input.source.0, input.query.unwrap_or_default());
        if source == LOCAL {
            let query = if input.kind == FetchSourceMangaType::Search { query.trim().to_lowercase() } else { String::new() };
            let mut all = mangas(st, SeriesWant { in_library: Some(true), source: Some(LOCAL), ..Default::default() }).await?;
            all.retain(|m| input.page <= 1 && m.row.title.to_lowercase().contains(&query));
            return Ok(FetchSourceMangaPayload { client_mutation_id, mangas: all, has_next_page: false });
        }
        if with_store(st, move |s| s.source(source)).await?.is_none() {
            return Err(not_installed(source));
        }
        let kind = match input.kind {
            FetchSourceMangaType::Popular => Listing::Popular,
            FetchSourceMangaType::Latest => Listing::Latest,
            FetchSourceMangaType::Search => Listing::Search { query, filters: None },
        };
        let page = sources::listing(st, source, kind, input.page).await?;
        let listed: Vec<_> = page.mangas.iter().map(|m| online::into_store(m, &[]).0).collect();
        let rows = with_store(st, move |s| {
            let mut rows = Vec::with_capacity(listed.len());
            for id in s.remember_listed(source, &listed)? {
                rows.extend(s.series_rows(&SeriesWant { id: Some(id), ..Default::default() })?);
            }
            Ok::<_, StoreError>((rows, s.categories()?))
        })
        .await?;
        let categories = Arc::new(Category::list(rows.1));
        let mangas = rows.0.into_iter().map(|row| Manga { row, categories: categories.clone() }).collect();
        Ok(FetchSourceMangaPayload { client_mutation_id, mangas, has_next_page: page.has_next_page })
    }

    async fn fetch_manga_and_chapters(&self, ctx: &Context<'_>, input: FetchMangaAndChaptersInput) -> Gql<FetchMangaAndChaptersPayload> {
        let st = state(ctx)?;
        // Sources answer both in one call, so either asks for both.
        if input.fetch_manga || input.fetch_chapters {
            refresh(st, input.id).await?;
        }
        let list = chapters(st, ChapterWant { series: Some(input.id), ..Default::default() }).await?;
        Ok(FetchMangaAndChaptersPayload { client_mutation_id: input.client_mutation_id, manga: manga(st, input.id).await?, chapters: list })
    }

    async fn update_manga(&self, ctx: &Context<'_>, input: UpdateMangaInput) -> Gql<MangaPayload> {
        let (st, id) = (state(ctx)?, input.id);
        let was = manga(st, id).await?.row;
        if let Some(on) = input.patch.in_library.filter(|&on| on != was.in_library) {
            // Its chapters first: arriving after it joined the library they would all be news, and download.
            if on && was.source != LOCAL && was.checked_at.is_none() {
                refresh(st, id).await?;
            }
            with_store(st, move |s| s.set_in_library(id, on, now())).await?;
        }
        Ok(MangaPayload { client_mutation_id: input.client_mutation_id, manga: manga(st, id).await? })
    }

    async fn update_manga_categories(&self, ctx: &Context<'_>, input: UpdateMangaCategoriesInput) -> Gql<MangaPayload> {
        let (st, id) = (state(ctx)?, input.id);
        let was = manga(st, id).await?.row;
        // Category 0 is having none: not something to add or remove.
        let own = |ids: Option<Vec<i64>>| ids.unwrap_or_default().into_iter().filter(|&c| c != 0).collect::<Vec<i64>>();
        let add = own(input.patch.add_to_categories);
        let mut remove = own(input.patch.remove_from_categories);
        if input.patch.clear_categories == Some(true) {
            remove = was.categories.into_iter().filter(|c| !add.contains(c)).collect();
        }
        with_store(st, move |s| s.set_series_categories(&[id], &add, &remove)).await?;
        Ok(MangaPayload { client_mutation_id: input.client_mutation_id, manga: manga(st, id).await? })
    }

    async fn update_chapter(&self, ctx: &Context<'_>, input: UpdateChapterInput) -> Gql<UpdateChapterPayload> {
        let st = state(ctx)?;
        patch_chapter(st, input.id, input.patch).await?;
        Ok(UpdateChapterPayload { client_mutation_id: input.client_mutation_id, chapter: chapter(st, input.id).await? })
    }

    async fn update_chapters(&self, ctx: &Context<'_>, input: UpdateChaptersInput) -> Gql<UpdateChaptersPayload> {
        let st = state(ctx)?;
        let mut done = Vec::with_capacity(input.ids.len());
        for id in input.ids {
            patch_chapter(st, id, input.patch).await?;
            done.push(chapter(st, id).await?);
        }
        Ok(UpdateChaptersPayload { client_mutation_id: input.client_mutation_id, chapters: done })
    }

    /// The addresses of a chapter's pages: by the chapter's id, which stays when the series gains chapters (clients
    /// keep these).
    async fn fetch_chapter_pages(&self, ctx: &Context<'_>, input: FetchChapterPagesInput) -> Gql<FetchChapterPagesPayload> {
        let (st, id) = (state(ctx)?, input.chapter_id);
        let Json(list) = api::pages(State(st.clone()), Path(id)).await?;
        let count = list["count"].as_u64().unwrap_or(0);
        Ok(FetchChapterPagesPayload {
            client_mutation_id: input.client_mutation_id,
            pages: (0..count).map(|n| format!("/api/chapters/{id}/pages/{n}")).collect(),
            chapter: chapter(st, id).await?,
        })
    }

    async fn enqueue_chapter_downloads(&self, ctx: &Context<'_>, input: ChapterDownloadsInput) -> Gql<DownloadsPayload> {
        enqueue(state(ctx)?, input.ids, input.client_mutation_id).await
    }

    async fn enqueue_chapter_download(&self, ctx: &Context<'_>, input: ChapterDownloadInput) -> Gql<DownloadsPayload> {
        enqueue(state(ctx)?, vec![input.id], input.client_mutation_id).await
    }

    async fn dequeue_chapter_downloads(&self, ctx: &Context<'_>, input: ChapterDownloadsInput) -> Gql<DownloadsPayload> {
        dequeue(state(ctx)?, input.ids, input.client_mutation_id).await
    }

    async fn dequeue_chapter_download(&self, ctx: &Context<'_>, input: ChapterDownloadInput) -> Gql<DownloadsPayload> {
        dequeue(state(ctx)?, vec![input.id], input.client_mutation_id).await
    }

    async fn start_downloader(&self, ctx: &Context<'_>, input: Option<BareInput>) -> Gql<DownloadsPayload> {
        pause(state(ctx)?, false, input).await
    }

    async fn stop_downloader(&self, ctx: &Context<'_>, input: Option<BareInput>) -> Gql<DownloadsPayload> {
        pause(state(ctx)?, true, input).await
    }

    /// Starts a library update; one that is running already is as good.
    async fn update_library(&self, ctx: &Context<'_>, input: Option<BareInput>) -> Gql<BarePayload> {
        let st = state(ctx)?;
        if !st.updates.is_running() {
            let _ = updates::run(State(st.clone()), None).await?;
        }
        Ok(BarePayload { client_mutation_id: input.unwrap_or_default().client_mutation_id })
    }
}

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
}
