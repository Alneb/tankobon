//! Series, chapters, categories, the download queue and library updates.

use super::filter::{
    CategoryConditionInput, CategoryFilterInput, CategoryOrderBy, CategoryOrderInput, ChapterConditionInput, ChapterFilterInput,
    ChapterOrderBy, ChapterOrderInput, MangaConditionInput, MangaFilterInput, MangaOrderBy, MangaOrderInput,
};
use super::meta::{CategoryMeta, ChapterMeta, MangaMeta, metas};
use super::sources::{Source, not_installed};
use super::{Cursor, Gql, Here, LongString, NodeList, Paging, SortOrder, inputs, payloads, refused, state};
use crate::api::{self, not_found, now, with_store};
use crate::sources::Listing;
use crate::{AppState, downloads, online, sources as own, updates};
use async_graphql::{Context, Enum, InputObject, Object, SimpleObject};
use axum::Json;
use axum::extract::{Path, State};
use std::collections::HashMap;
use std::sync::Arc;
use tankobon_store::{ChapterRow, ChapterWant, LOCAL, SeriesRow, SeriesWant, Store, StoreError, UpdateSettings};
use tokio::sync::OnceCell;

// ---- Categories

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
pub(super) enum IncludeOrExclude {
    Exclude,
    Include,
    Unset,
}

impl IncludeOrExclude {
    fn of(id: i64, include: &[i64], exclude: &[i64]) -> Self {
        match (exclude.contains(&id), include.contains(&id)) {
            (true, _) => Self::Exclude,
            (_, true) => Self::Include,
            _ => Self::Unset,
        }
    }

    fn put(self, id: i64, include: &mut Vec<i64>, exclude: &mut Vec<i64>) {
        include.retain(|&c| c != id);
        exclude.retain(|&c| c != id);
        match self {
            Self::Include => include.push(id),
            Self::Exclude => exclude.push(id),
            Self::Unset => {}
        }
    }
}

#[derive(Clone)]
pub(super) struct Category {
    pub(super) id: i64,
    pub(super) name: String,
    pub(super) order: i64,
    in_update: IncludeOrExclude,
    in_download: IncludeOrExclude,
}

/// Every category. The first is Suwayomi's shelf for series in no category, which is always there.
fn shelves(s: &Store) -> Result<Vec<Category>, StoreError> {
    let rules = updates::settings_of(s.setting(UpdateSettings::KEY)?);
    let one = |id, name, order| Category {
        id,
        name,
        order,
        in_update: IncludeOrExclude::of(id, &rules.include, &rules.exclude),
        in_download: IncludeOrExclude::of(id, &rules.download_include, &rules.download_exclude),
    };
    let own = s.categories()?.into_iter().zip(1..).map(|(c, order)| one(c.id, c.name, order));
    Ok(std::iter::once(one(0, "Default".into(), 0)).chain(own).collect())
}

pub(super) async fn category(st: &Here, id: i64) -> Gql<Category> {
    with_store(st, shelves_mut).await?.into_iter().find(|c| c.id == id).ok_or_else(|| not_found("category").into())
}

fn shelves_mut(s: &mut Store) -> Result<Vec<Category>, StoreError> {
    shelves(s)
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
    async fn include_in_update(&self) -> IncludeOrExclude {
        self.in_update
    }
    async fn include_in_download(&self) -> IncludeOrExclude {
        self.in_download
    }
    async fn mangas(&self, ctx: &Context<'_>) -> Gql<NodeList<Manga>> {
        let want = SeriesWant { in_library: Some(true), category: Some(self.id), ..Default::default() };
        Ok(NodeList::all(mangas(state(ctx)?, want).await?))
    }
    async fn meta(&self, ctx: &Context<'_>) -> Gql<Vec<CategoryMeta>> {
        metas(state(ctx)?, self.id).await
    }
}

// ---- Series

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Enum)]
pub(super) enum MangaStatus {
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
    pub(super) fn of(word: &str) -> Self {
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
enum UpdateStrategy {
    AlwaysUpdate,
    OnlyFetchOnce,
}

#[derive(Clone)]
pub(super) struct Manga {
    pub(super) row: Arc<SeriesRow>,
    /// Its page on the source's site.
    pub(super) real: Option<String>,
    /// Every category, asked for once for a whole list.
    shelves: Arc<Vec<Category>>,
    /// Its chapters, asked for once however many fields are about them.
    chapters: Arc<OnceCell<Vec<Chapter>>>,
}

#[derive(SimpleObject)]
#[graphql(name = "MangaUserType")]
struct MangaUser {
    in_library: bool,
    unread_count: i64,
    download_count: i64,
    bookmark_count: i64,
}

/// An address on a source's site from the part a source keeps of it.
fn on_site(base: Option<&String>, url: &str) -> Option<String> {
    if url.starts_with("http://") || url.starts_with("https://") {
        return Some(url.to_owned());
    }
    base.map(|b| format!("{}/{}", b.trim_end_matches('/'), url.trim_start_matches('/')))
}

impl Manga {
    pub(super) fn thumbnail(&self) -> String {
        format!("/api/v1/manga/{}/thumbnail", self.row.id)
    }

    /// Whether its details are known, or only a listing named it.
    pub(super) fn known(&self) -> bool {
        self.row.source == LOCAL || self.row.checked_at.is_some()
    }

    pub(super) fn category_ids(&self) -> &[i64] {
        if self.row.categories.is_empty() { &[0] } else { &self.row.categories }
    }

    async fn all_chapters(&self, st: &Here) -> Gql<&Vec<Chapter>> {
        self.chapters.get_or_try_init(|| chapters(st, ChapterWant { series: Some(self.row.id), ..Default::default() })).await
    }

    /// The chapter with the most of something, among those that have it.
    async fn most<K: PartialOrd>(&self, ctx: &Context<'_>, of: impl Fn(&Chapter) -> Option<K>) -> Gql<Option<Chapter>> {
        let mut best: Option<(K, &Chapter)> = None;
        for c in self.all_chapters(state(ctx)?).await? {
            if let Some(k) = of(c)
                && best.as_ref().is_none_or(|(b, _)| k > *b)
            {
                best = Some((k, c));
            }
        }
        Ok(best.map(|(_, c)| c.clone()))
    }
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
    async fn real_url(&self) -> Option<&str> {
        self.real.as_deref()
    }
    async fn title(&self) -> &str {
        &self.row.title
    }
    async fn thumbnail_url(&self) -> Option<String> {
        Some(self.thumbnail())
    }
    async fn thumbnail_url_last_fetched(&self) -> Option<LongString> {
        Some(LongString(self.row.checked_at.unwrap_or(0)))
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
    async fn initialized(&self) -> bool {
        self.known()
    }
    async fn update_strategy(&self) -> UpdateStrategy {
        UpdateStrategy::AlwaysUpdate
    }
    async fn in_library(&self) -> bool {
        self.row.in_library
    }
    async fn in_library_at(&self) -> LongString {
        LongString(self.row.added_at.unwrap_or(0))
    }
    async fn last_fetched_at(&self) -> Option<LongString> {
        self.row.checked_at.map(LongString)
    }
    async fn chapters_last_fetched_at(&self) -> Option<LongString> {
        self.row.checked_at.map(LongString)
    }
    /// Seconds since its source was last asked.
    async fn age(&self) -> Option<LongString> {
        self.row.checked_at.map(|t| LongString(now() - t))
    }
    async fn chapters_age(&self) -> Option<LongString> {
        self.row.checked_at.map(|t| LongString(now() - t))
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
        let ids = self.category_ids();
        NodeList::all(self.shelves.iter().filter(|c| ids.contains(&c.id)).cloned().collect())
    }
    async fn source(&self, ctx: &Context<'_>) -> Gql<Option<Source>> {
        Ok(Some(Source::find(state(ctx)?, self.row.source).await?))
    }
    async fn chapters(&self, ctx: &Context<'_>) -> Gql<NodeList<Chapter>> {
        Ok(NodeList::all(self.all_chapters(state(ctx)?).await?.clone()))
    }
    async fn first_unread_chapter(&self, ctx: &Context<'_>) -> Gql<Option<Chapter>> {
        self.most(ctx, |c| (!c.row.read).then_some(-c.place)).await
    }
    /// The furthest one read.
    async fn last_read_chapter(&self, ctx: &Context<'_>) -> Gql<Option<Chapter>> {
        self.most(ctx, |c| c.row.read.then_some(c.place)).await
    }
    /// The one read last.
    async fn latest_read_chapter(&self, ctx: &Context<'_>) -> Gql<Option<Chapter>> {
        self.most(ctx, |c| c.row.read.then_some((c.row.last_read_at, c.place))).await
    }
    async fn latest_fetched_chapter(&self, ctx: &Context<'_>) -> Gql<Option<Chapter>> {
        self.most(ctx, |c| Some((c.row.fetched_at, c.place))).await
    }
    async fn latest_uploaded_chapter(&self, ctx: &Context<'_>) -> Gql<Option<Chapter>> {
        self.most(ctx, |c| Some((c.row.uploaded_at, c.place))).await
    }
    async fn highest_numbered_chapter(&self, ctx: &Context<'_>) -> Gql<Option<Chapter>> {
        self.most(ctx, |c| Some((c.number(), c.place))).await
    }
    async fn has_duplicate_chapters(&self, ctx: &Context<'_>) -> Gql<bool> {
        let mut seen = std::collections::HashSet::new();
        Ok(!self.all_chapters(state(ctx)?).await?.iter().filter_map(|c| c.row.number).all(|n| seen.insert(n.to_bits())))
    }
    async fn meta(&self, ctx: &Context<'_>) -> Gql<Vec<MangaMeta>> {
        metas(state(ctx)?, self.row.id).await
    }
    async fn track_records(&self) -> NodeList<super::absent::TrackRecord> {
        NodeList::all(Vec::new())
    }
}

/// Series as whoever asks may see them: a guest is not shown how far the owner is, and only what is in the library.
pub(super) async fn mangas(st: &Here, mut want: SeriesWant) -> Gql<Vec<Manga>> {
    let guest = st.guest();
    if guest {
        if want.in_library == Some(false) {
            return Ok(Vec::new());
        }
        want.in_library = Some(true);
    }
    let (rows, shelves, bases) = with_store(st, move |s| Ok((s.series_rows(&want)?, shelves(s)?, bases(s)?))).await?;
    let shelves = Arc::new(shelves);
    let one = |mut row: SeriesRow| {
        if guest {
            (row.unread, row.bookmarked) = (0, 0);
        }
        Manga {
            real: on_site(bases.get(&row.source), &row.url).filter(|_| row.source != LOCAL),
            row: Arc::new(row),
            shelves: shelves.clone(),
            chapters: Arc::default(),
        }
    };
    Ok(rows.into_iter().map(one).collect())
}

/// The sites of the installed sources.
fn bases(s: &Store) -> Result<HashMap<i64, String>, StoreError> {
    Ok(s.sources()?.into_iter().filter_map(|r| Some((r.id, r.base_url?))).collect())
}

pub(super) async fn manga(st: &Here, id: i64) -> Gql<Manga> {
    mangas(st, SeriesWant { id: Some(id), ..Default::default() }).await?.pop().ok_or_else(|| not_found("series").into())
}

// ---- Chapters

#[derive(Clone)]
pub(super) struct Chapter {
    pub(super) row: Arc<ChapterRow>,
    pub(super) series: i64,
    pub(super) place: i64,
    pub(super) in_library: bool,
    pub(super) real: Option<String>,
}

#[derive(SimpleObject)]
#[graphql(name = "ChapterUserType")]
struct ChapterUser {
    is_read: bool,
    is_bookmarked: bool,
    is_downloaded: bool,
    last_page_read: i64,
    last_read_at: LongString,
}

impl Chapter {
    pub(super) fn number(&self) -> f64 {
        self.row.number.unwrap_or(-1.0)
    }

    /// In milliseconds, as sources give it.
    pub(super) fn uploaded(&self) -> LongString {
        LongString(self.row.uploaded_at.unwrap_or(0).saturating_mul(1000))
    }
}

#[Object(name = "ChapterType")]
impl Chapter {
    async fn id(&self) -> i64 {
        self.row.id
    }
    async fn url(&self) -> &str {
        &self.row.url
    }
    async fn real_url(&self) -> Option<&str> {
        self.real.as_deref()
    }
    async fn name(&self) -> &str {
        &self.row.name
    }
    async fn upload_date(&self) -> LongString {
        self.uploaded()
    }
    async fn fetched_at(&self) -> LongString {
        LongString(self.row.fetched_at)
    }
    async fn chapter_number(&self) -> f64 {
        self.number()
    }
    async fn scanlator(&self) -> Option<&str> {
        self.row.scanlator.as_deref()
    }
    async fn source_order(&self) -> i64 {
        self.place
    }
    async fn manga_id(&self) -> i64 {
        self.series
    }
    async fn page_count(&self) -> i64 {
        self.row.page_count.unwrap_or(-1)
    }
    async fn is_read(&self) -> bool {
        self.row.read
    }
    async fn is_bookmarked(&self) -> bool {
        self.row.bookmarked
    }
    async fn is_downloaded(&self) -> bool {
        self.row.downloaded
    }
    async fn last_page_read(&self) -> i64 {
        self.row.last_page
    }
    async fn last_read_at(&self) -> LongString {
        LongString(self.row.last_read_at.unwrap_or(0))
    }
    async fn user(&self) -> ChapterUser {
        let c = &self.row;
        ChapterUser {
            is_read: c.read,
            is_bookmarked: c.bookmarked,
            is_downloaded: c.downloaded,
            last_page_read: c.last_page,
            last_read_at: LongString(c.last_read_at.unwrap_or(0)),
        }
    }
    async fn manga(&self, ctx: &Context<'_>) -> Gql<Manga> {
        manga(state(ctx)?, self.series).await
    }
    async fn meta(&self, ctx: &Context<'_>) -> Gql<Vec<ChapterMeta>> {
        metas(state(ctx)?, self.row.id).await
    }
}

/// Chapters as whoever asks may see them. For a guest none is read or bookmarked, whatever they ask for: conditions
/// about it must not tell them which are.
pub(super) async fn chapters(st: &Here, want: ChapterWant) -> Gql<Vec<Chapter>> {
    let (guest, mut ask) = (st.guest(), want);
    if guest {
        if want.in_library == Some(false) || want.read == Some(true) || want.bookmarked == Some(true) {
            return Ok(Vec::new());
        }
        (ask.read, ask.bookmarked, ask.in_library) = (None, None, Some(true));
    }
    let (rows, bases, library) = with_store(st, move |s| {
        let library: std::collections::HashSet<i64> = match ask.in_library {
            Some(_) => Default::default(),
            None => {
                s.series_rows(&SeriesWant { id: ask.series, in_library: Some(true), ..Default::default() })?.iter().map(|r| r.id).collect()
            }
        };
        Ok((s.chapter_rows(&ask)?, bases(s)?, library))
    })
    .await?;
    let one = |c: tankobon_store::ListedChapter| {
        let mut row = c.row;
        if guest {
            (row.read, row.bookmarked, row.last_page, row.last_read_at) = (false, false, 0, None);
        }
        Chapter {
            real: on_site(bases.get(&c.source), &row.url).filter(|_| c.source != LOCAL),
            in_library: ask.in_library.unwrap_or_else(|| library.contains(&c.series_id)),
            row: Arc::new(row),
            series: c.series_id,
            place: c.place,
        }
    };
    Ok(rows.into_iter().map(one).collect())
}

pub(super) async fn chapter(st: &Here, id: i64) -> Gql<Chapter> {
    chapters(st, ChapterWant { id: Some(id), ..Default::default() }).await?.pop().ok_or_else(|| not_found("chapter").into())
}

// ---- Downloads

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
pub(super) enum DownloaderState {
    Started,
    Stopped,
}

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
pub(super) enum DownloadState {
    Queued,
    Downloading,
    Finished,
    Error,
}

#[derive(Clone, PartialEq)]
pub(super) struct Download {
    pub(super) chapter: i64,
    pub(super) series: i64,
    pub(super) position: i64,
    pub(super) tries: i64,
    pub(super) state: DownloadState,
    /// From 0 to 1.
    pub(super) progress: f64,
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
pub(super) struct DownloadStatus {
    pub(super) state: DownloaderState,
    pub(super) queue: Vec<Download>,
}

pub(super) async fn download_status(st: &Here) -> Gql<DownloadStatus> {
    if st.guest() {
        return Ok(DownloadStatus { state: DownloaderState::Stopped, queue: Vec::new() });
    }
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

// ---- Library updates

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
enum MangaJobStatus {
    Pending,
    Running,
    Complete,
    Failed,
    Skipped,
}

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
enum CategoryJobStatus {
    Updating,
    Skipped,
}

#[derive(SimpleObject, Clone)]
#[graphql(name = "MangaUpdateType")]
pub(super) struct MangaUpdate {
    status: MangaJobStatus,
    manga: Manga,
}

#[derive(SimpleObject, Clone)]
#[graphql(name = "CategoryUpdateType")]
pub(super) struct CategoryUpdate {
    status: CategoryJobStatus,
    category: Category,
}

#[derive(SimpleObject, Clone)]
#[graphql(name = "UpdaterJobsInfoType")]
pub(super) struct JobsInfo {
    finished_jobs: i64,
    pub(super) is_running: bool,
    skipped_categories_count: i64,
    skipped_mangas_count: i64,
    total_jobs: i64,
}

/// The running update, or what the last one did: series with new chapters, those skipped, those whose source failed.
#[derive(SimpleObject, Clone)]
pub(super) struct LibraryUpdateStatus {
    pub(super) jobs_info: JobsInfo,
    pub(super) category_updates: Vec<CategoryUpdate>,
    pub(super) manga_updates: Vec<MangaUpdate>,
}

pub(super) async fn update_status(st: &Here) -> Gql<LibraryUpdateStatus> {
    let u = if st.guest() {
        updates::Standing { running: false, done: 0, report: updates::Report::default() }
    } else {
        updates::standing(st).await?
    };
    let r = &u.report;
    let mut of: HashMap<i64, MangaJobStatus> = r.found.iter().map(|f| (f.series_id, MangaJobStatus::Complete)).collect();
    of.extend(r.skipped.iter().map(|s| (s.series_id, MangaJobStatus::Skipped)));
    of.extend(r.errors.iter().map(|e| (e.series_id, MangaJobStatus::Failed)));
    let all = if of.is_empty() { Vec::new() } else { mangas(st, SeriesWant { in_library: Some(true), ..Default::default() }).await? };
    let shelves = with_store(st, shelves_mut).await?;
    let updating = |c: &Category| r.category.map_or(c.in_update != IncludeOrExclude::Exclude, |only| only == c.id);
    let category_updates: Vec<CategoryUpdate> = if r.started_at == 0 {
        Vec::new()
    } else {
        let status = |c: &Category| if updating(c) { CategoryJobStatus::Updating } else { CategoryJobStatus::Skipped };
        shelves.into_iter().map(|category| CategoryUpdate { status: status(&category), category }).collect()
    };
    Ok(LibraryUpdateStatus {
        jobs_info: JobsInfo {
            finished_jobs: u.done as i64,
            is_running: u.running,
            skipped_categories_count: category_updates.iter().filter(|c| c.status == CategoryJobStatus::Skipped).count() as i64,
            skipped_mangas_count: r.skipped.len() as i64,
            total_jobs: r.total as i64,
        },
        category_updates,
        manga_updates: all.into_iter().filter_map(|m| Some(MangaUpdate { status: *of.get(&m.row.id)?, manga: m })).collect(),
    })
}

/// The same in the older shape.
pub(super) struct UpdateStatus(pub(super) LibraryUpdateStatus);

#[derive(SimpleObject)]
#[graphql(name = "UpdateStatusType")]
struct JobList {
    mangas: NodeList<Manga>,
}

#[derive(SimpleObject)]
#[graphql(name = "UpdateStatusCategoryType")]
struct CategoryJobList {
    categories: NodeList<Category>,
}

impl UpdateStatus {
    fn with(&self, s: MangaJobStatus) -> JobList {
        JobList { mangas: NodeList::all(self.0.manga_updates.iter().filter(|m| m.status == s).map(|m| m.manga.clone()).collect()) }
    }

    fn categories(&self, s: CategoryJobStatus) -> CategoryJobList {
        let of = self.0.category_updates.iter().filter(|c| c.status == s).map(|c| c.category.clone());
        CategoryJobList { categories: NodeList::all(of.collect()) }
    }
}

#[Object(name = "UpdateStatus")]
impl UpdateStatus {
    async fn is_running(&self) -> bool {
        self.0.jobs_info.is_running
    }
    async fn complete_jobs(&self) -> JobList {
        self.with(MangaJobStatus::Complete)
    }
    async fn failed_jobs(&self) -> JobList {
        self.with(MangaJobStatus::Failed)
    }
    async fn pending_jobs(&self) -> JobList {
        self.with(MangaJobStatus::Pending)
    }
    async fn running_jobs(&self) -> JobList {
        self.with(MangaJobStatus::Running)
    }
    async fn skipped_jobs(&self) -> JobList {
        self.with(MangaJobStatus::Skipped)
    }
    async fn updating_categories(&self) -> CategoryJobList {
        self.categories(CategoryJobStatus::Updating)
    }
    async fn skipped_categories(&self) -> CategoryJobList {
        self.categories(CategoryJobStatus::Skipped)
    }
}

/// Starts an update of the library, or of some categories one after the other; one that is running already is as good.
async fn start_update(st: &Here, categories: Option<Vec<i64>>) -> Gql<()> {
    if st.updates.is_running() {
        return Ok(());
    }
    let Some(&first) = categories.as_ref().and_then(|c| c.first()) else { return Ok(updates::begin(st, "manual", None).await?) };
    updates::begin(st, "category", Some(first)).await?;
    let (app, rest) = (st.app.clone(), categories.unwrap_or_default().split_off(1));
    tokio::spawn(async move {
        for c in rest {
            while app.updates.is_running() {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
            if updates::standing(&app).await.is_ok_and(|s| s.report.cancelled) || updates::begin(&app, "category", Some(c)).await.is_err() {
                return;
            }
        }
    });
    Ok(())
}

#[derive(SimpleObject)]
struct LastUpdateTimestampPayload {
    timestamp: LongString,
}

// ---- Queries

#[derive(Default)]
pub(super) struct LibraryQuery;

#[Object]
impl LibraryQuery {
    #[allow(clippy::too_many_arguments)]
    async fn categories(
        &self,
        ctx: &Context<'_>,
        condition: Option<CategoryConditionInput>,
        filter: Option<CategoryFilterInput>,
        order_by: Option<CategoryOrderBy>,
        order_by_type: Option<SortOrder>,
        order: Option<Vec<CategoryOrderInput>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Gql<NodeList<Category>> {
        let mut list = with_store(state(ctx)?, shelves_mut).await?;
        list.retain(|c| condition.as_ref().is_none_or(|x| x.ok(c)) && filter.as_ref().is_none_or(|f| f.ok(c)));
        CategoryOrderBy::sort(&mut list, order, order_by, order_by_type);
        Ok(NodeList::cut(list, Paging { before, after, first, last, offset }))
    }

    async fn category(&self, ctx: &Context<'_>, id: i64) -> Gql<Category> {
        category(state(ctx)?, id).await
    }

    async fn manga(&self, ctx: &Context<'_>, id: i64) -> Gql<Manga> {
        manga(state(ctx)?, id).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn mangas(
        &self,
        ctx: &Context<'_>,
        condition: Option<MangaConditionInput>,
        filter: Option<MangaFilterInput>,
        order_by: Option<MangaOrderBy>,
        order_by_type: Option<SortOrder>,
        order: Option<Vec<MangaOrderInput>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Gql<NodeList<Manga>> {
        let c = condition.unwrap_or_default();
        let want = SeriesWant { id: c.id, in_library: c.in_library, source: c.source_id.map(|s| s.0), category: None };
        let mut list = mangas(state(ctx)?, want).await?;
        list.retain(|m| c.ok(m) && filter.as_ref().is_none_or(|f| f.ok(m)));
        MangaOrderBy::sort(&mut list, order, order_by, order_by_type);
        Ok(NodeList::cut(list, Paging { before, after, first, last, offset }))
    }

    async fn chapter(&self, ctx: &Context<'_>, id: i64) -> Gql<Chapter> {
        chapter(state(ctx)?, id).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn chapters(
        &self,
        ctx: &Context<'_>,
        condition: Option<ChapterConditionInput>,
        filter: Option<ChapterFilterInput>,
        order_by: Option<ChapterOrderBy>,
        order_by_type: Option<SortOrder>,
        order: Option<Vec<ChapterOrderInput>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Gql<NodeList<Chapter>> {
        let c = condition.unwrap_or_default();
        let want = ChapterWant {
            id: c.id,
            series: c.manga_id,
            read: c.is_read,
            downloaded: c.is_downloaded,
            bookmarked: c.is_bookmarked,
            in_library: None,
        };
        let mut list = chapters(state(ctx)?, want).await?;
        list.retain(|x| c.ok(x) && filter.as_ref().is_none_or(|f| f.ok(x)));
        ChapterOrderBy::sort(&mut list, order, order_by, order_by_type);
        Ok(NodeList::cut(list, Paging { before, after, first, last, offset }))
    }

    async fn download_status(&self, ctx: &Context<'_>) -> Gql<DownloadStatus> {
        download_status(state(ctx)?).await
    }

    async fn library_update_status(&self, ctx: &Context<'_>) -> Gql<LibraryUpdateStatus> {
        update_status(state(ctx)?).await
    }

    async fn update_status(&self, ctx: &Context<'_>) -> Gql<UpdateStatus> {
        Ok(UpdateStatus(update_status(state(ctx)?).await?))
    }

    /// In milliseconds.
    async fn last_update_timestamp(&self, ctx: &Context<'_>) -> Gql<LastUpdateTimestampPayload> {
        let at = updates::last_run(state(ctx)?).await?.unwrap_or(0);
        Ok(LastUpdateTimestampPayload { timestamp: LongString(at * 1000) })
    }
}

// ---- Mutations

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
enum FetchSourceMangaType {
    Search,
    Popular,
    Latest,
}

#[derive(InputObject)]
struct UpdateMangaPatchInput {
    in_library: Option<bool>,
}

#[derive(InputObject, Clone)]
struct UpdateMangaCategoriesPatchInput {
    add_to_categories: Option<Vec<i64>>,
    remove_from_categories: Option<Vec<i64>>,
    clear_categories: Option<bool>,
}

#[derive(InputObject, Clone, Copy)]
struct UpdateChapterPatchInput {
    is_read: Option<bool>,
    is_bookmarked: Option<bool>,
    last_page_read: Option<i64>,
}

#[derive(InputObject, Clone)]
struct UpdateCategoryPatchInput {
    name: Option<String>,
    default: Option<bool>,
    include_in_update: Option<IncludeOrExclude>,
    include_in_download: Option<IncludeOrExclude>,
}

#[derive(SimpleObject)]
#[graphql(name = "SyncConflictInfoType")]
pub(super) struct SyncConflict {
    device_name: String,
    remote_page: i64,
}

inputs! {
    FetchSourceMangaInput {
        source: LongString,
        #[graphql(name = "type")]
        kind: FetchSourceMangaType,
        page: i32,
        query: Option<String>,
        filters: Option<Vec<super::sources::FilterChangeInput>>,
    }
    FetchMangaAndChaptersInput {
        id: i64,
        #[graphql(default = true)]
        fetch_manga: bool,
        #[graphql(default = true)]
        fetch_chapters: bool,
    }
    FetchMangaInput { id: i64 }
    FetchChaptersInput { manga_id: i64 }
    UpdateMangaInput { id: i64, patch: UpdateMangaPatchInput }
    UpdateMangasInput { ids: Vec<i64>, patch: UpdateMangaPatchInput }
    UpdateMangaCategoriesInput { id: i64, patch: UpdateMangaCategoriesPatchInput }
    UpdateMangasCategoriesInput { ids: Vec<i64>, patch: UpdateMangaCategoriesPatchInput }
    UpdateChapterInput { id: i64, patch: UpdateChapterPatchInput }
    UpdateChaptersInput { ids: Vec<i64>, patch: UpdateChapterPatchInput }
    FetchChapterPagesInput { chapter_id: i64, format: Option<String> }
    CreateCategoryInput {
        name: String,
        order: Option<i64>,
        default: Option<bool>,
        include_in_update: Option<IncludeOrExclude>,
        include_in_download: Option<IncludeOrExclude>,
    }
    DeleteCategoryInput { category_id: i64 }
    UpdateCategoryInput { id: i64, patch: UpdateCategoryPatchInput }
    UpdateCategoriesInput { ids: Vec<i64>, patch: UpdateCategoryPatchInput }
    UpdateCategoryOrderInput { id: i64, position: i64 }
    EnqueueChapterDownloadsInput { ids: Vec<i64> }
    EnqueueChapterDownloadInput { id: i64 }
    DequeueChapterDownloadsInput { ids: Vec<i64> }
    DequeueChapterDownloadInput { id: i64 }
    ReorderChapterDownloadInput { chapter_id: i64, to: i64 }
    DeleteDownloadedChapterInput { id: i64 }
    DeleteDownloadedChaptersInput { ids: Vec<i64> }
    StartDownloaderInput {}
    StopDownloaderInput {}
    ClearDownloaderInput {}
    UpdateLibraryInput { categories: Option<Vec<i64>> }
    UpdateLibraryMangaInput {}
    UpdateCategoryMangaInput { categories: Vec<i64> }
    UpdateStopInput {}
}

payloads! {
    FetchSourceMangaPayload { mangas: Vec<Manga>, has_next_page: bool }
    FetchMangaAndChaptersPayload { manga: Manga, chapters: Vec<Chapter> }
    FetchMangaPayload { manga: Manga }
    FetchChaptersPayload { chapters: Vec<Chapter> }
    UpdateMangaPayload { manga: Manga }
    UpdateMangasPayload { mangas: Vec<Manga> }
    UpdateMangaCategoriesPayload { manga: Manga }
    UpdateMangasCategoriesPayload { mangas: Vec<Manga> }
    UpdateChapterPayload { chapter: Chapter }
    UpdateChaptersPayload { chapters: Vec<Chapter> }
    FetchChapterPagesPayload { pages: Vec<String>, chapter: Chapter, sync_conflict: Option<SyncConflict> }
    CreateCategoryPayload { category: Category }
    DeleteCategoryPayload { category: Option<Category>, mangas: Vec<Manga> }
    UpdateCategoryPayload { category: Category }
    UpdateCategoriesPayload { categories: Vec<Category> }
    UpdateCategoryOrderPayload { categories: Vec<Category> }
    EnqueueChapterDownloadsPayload { download_status: DownloadStatus }
    EnqueueChapterDownloadPayload { download_status: DownloadStatus }
    DequeueChapterDownloadsPayload { download_status: DownloadStatus }
    DequeueChapterDownloadPayload { download_status: DownloadStatus }
    ReorderChapterDownloadPayload { download_status: DownloadStatus }
    DeleteDownloadedChapterPayload { chapters: Chapter }
    DeleteDownloadedChaptersPayload { chapters: Vec<Chapter> }
    StartDownloaderPayload { download_status: DownloadStatus }
    StopDownloaderPayload { download_status: DownloadStatus }
    ClearDownloaderPayload { download_status: DownloadStatus }
    UpdateLibraryPayload { update_status: LibraryUpdateStatus }
    UpdateLibraryMangaPayload { update_status: UpdateStatus }
    UpdateCategoryMangaPayload { update_status: UpdateStatus }
    UpdateStopPayload {}
}

fn app(st: &Here) -> State<AppState> {
    State(st.app.clone())
}

/// Asks a series' source for its details and chapters (or scans the library folder for a local one). A guest gets what
/// is known already.
async fn refresh(st: &Here, id: i64) -> Gql<()> {
    let source = manga(st, id).await?.row.source;
    if st.guest() {
        return Ok(());
    }
    if source != LOCAL && with_store(st, move |s| s.source(source)).await?.is_none() {
        return Err(not_installed(source));
    }
    let _ = online::refresh(app(st), Path(id)).await?;
    Ok(())
}

async fn patch_manga(st: &Here, id: i64, patch: &UpdateMangaPatchInput) -> Gql<Manga> {
    let was = manga(st, id).await?.row;
    if let Some(on) = patch.in_library.filter(|&on| on != was.in_library) {
        // Its chapters first: arriving after it joined the library they would all be news, and download.
        if on && was.source != LOCAL && was.checked_at.is_none() {
            refresh(st, id).await?;
        }
        with_store(st, move |s| s.set_in_library(id, on, now())).await?;
    }
    manga(st, id).await
}

async fn patch_shelves(st: &Here, id: i64, patch: UpdateMangaCategoriesPatchInput) -> Gql<Manga> {
    let was = manga(st, id).await?.row;
    // Category 0 is having none: not something to add or remove.
    let own = |ids: Option<Vec<i64>>| ids.unwrap_or_default().into_iter().filter(|&c| c != 0).collect::<Vec<i64>>();
    let add = own(patch.add_to_categories);
    let mut remove = own(patch.remove_from_categories);
    if patch.clear_categories == Some(true) {
        remove = was.categories.iter().copied().filter(|c| !add.contains(c)).collect();
    }
    with_store(st, move |s| s.set_series_categories(&[id], &add, &remove)).await?;
    manga(st, id).await
}

async fn patch_chapter(st: &Here, id: i64, p: UpdateChapterPatchInput) -> Gql<()> {
    let was = chapter(st, id).await?;
    // Reading a read chapter again: unread first (which forgets the page), then where you are.
    if p.is_read == Some(false) && was.row.read {
        with_store(st, move |s| s.set_read(&[id], false)).await?;
    }
    match (p.last_page_read, p.is_read) {
        (Some(page), read) => {
            let body = api::ProgressBody { page, finished: read == Some(true), seconds: 0, incognito: false };
            api::progress(app(st), Path(id), Json(body)).await?;
        }
        (None, Some(true)) => {
            let _ = api::mark_read(app(st), Json(api::MarkRead { ids: vec![id], read: true })).await?;
        }
        (None, _) => {}
    }
    if let Some(on) = p.is_bookmarked {
        with_store(st, move |s| s.set_bookmarked(id, on)).await?;
    }
    Ok(())
}

async fn patch_category(st: &Here, id: i64, p: UpdateCategoryPatchInput) -> Gql<Category> {
    category(st, id).await?;
    if p.default == Some(true) && id != 0 {
        return Err(refused("New series go to no category here; that cannot be changed."));
    }
    if let Some(name) = p.name {
        if id == 0 {
            return Err(refused("The Default category cannot be renamed."));
        }
        with_store(st, move |s| s.update_category(id, Some(&name), None)).await?;
    }
    if p.include_in_update.is_some() || p.include_in_download.is_some() {
        let mut rules = updates::settings(st).await?;
        if let Some(i) = p.include_in_update {
            i.put(id, &mut rules.include, &mut rules.exclude);
        }
        if let Some(i) = p.include_in_download {
            i.put(id, &mut rules.download_include, &mut rules.download_exclude);
        }
        let _ = updates::set_settings(app(st), Json(rules)).await?;
    }
    category(st, id).await
}

/// Puts a category at a place among the others, counted from 1 ("Default" is always 0).
async fn place_category(st: &Here, id: i64, position: i64) -> Gql<Vec<Category>> {
    category(st, id).await?;
    with_store(st, move |s| {
        let mut ids: Vec<i64> = s.categories()?.iter().map(|c| c.id).filter(|&c| c != id).collect();
        let at = usize::try_from(position - 1).unwrap_or(0).min(ids.len());
        ids.insert(at, id);
        s.reorder_categories(&ids)
    })
    .await?;
    Ok(with_store(st, shelves_mut).await?)
}

async fn enqueue(st: &Here, ids: Vec<i64>) -> Gql<DownloadStatus> {
    with_store(st, move |s| s.enqueue(&ids, now())).await?;
    st.downloads.changed();
    download_status(st).await
}

async fn dequeue(st: &Here, ids: Vec<i64>) -> Gql<DownloadStatus> {
    let _ = downloads::dequeue(app(st), Json(downloads::Dequeue { chapters: Some(ids) })).await?;
    download_status(st).await
}

async fn pause(st: &Here, paused: bool) -> Gql<DownloadStatus> {
    downloads::pause(app(st), Json(downloads::Pause { paused })).await;
    download_status(st).await
}

async fn chapters_by_id(st: &Here, ids: &[i64]) -> Gql<Vec<Chapter>> {
    let mut out = Vec::with_capacity(ids.len());
    for &id in ids {
        out.push(chapter(st, id).await?);
    }
    Ok(out)
}

/// One page of what a source lists. Every series gets an id, so that the client can open it.
async fn list_source(st: &Here, i: FetchSourceMangaInput) -> Gql<(Vec<Manga>, bool)> {
    let (source, query) = (i.source.0, i.query.unwrap_or_default());
    if source == LOCAL {
        let query = if i.kind == FetchSourceMangaType::Search { query.trim().to_lowercase() } else { String::new() };
        let mut all = mangas(st, SeriesWant { in_library: Some(true), source: Some(LOCAL), ..Default::default() }).await?;
        all.retain(|m| i.page <= 1 && m.row.title.to_lowercase().contains(&query));
        return Ok((all, false));
    }
    if with_store(st, move |s| s.source(source)).await?.is_none() {
        return Err(not_installed(source));
    }
    let kind = match i.kind {
        FetchSourceMangaType::Popular => Listing::Popular,
        FetchSourceMangaType::Latest => Listing::Latest,
        FetchSourceMangaType::Search => {
            let filters = i.filters.filter(|f| !f.is_empty());
            Listing::Search { query, filters: filters.map(|f| f.iter().map(super::sources::FilterChangeInput::change).collect()) }
        }
    };
    let page = own::listing(st, source, kind, u32::try_from(i.page).unwrap_or(1)).await?;
    let listed: Vec<_> = page.mangas.iter().map(|m| online::into_store(m, &[]).0).collect();
    let ids = with_store(st, move |s| s.remember_listed(source, &listed)).await?;
    let mut by_id: HashMap<i64, Manga> =
        mangas(st, SeriesWant { source: Some(source), ..Default::default() }).await?.into_iter().map(|m| (m.row.id, m)).collect();
    Ok((ids.iter().filter_map(|id| by_id.remove(id)).collect(), page.has_next_page))
}

#[derive(Default)]
pub(super) struct LibraryMutation;

#[Object]
impl LibraryMutation {
    async fn fetch_source_manga(&self, ctx: &Context<'_>, input: FetchSourceMangaInput) -> Gql<FetchSourceMangaPayload> {
        let client_mutation_id = input.client_mutation_id.clone();
        let (mangas, has_next_page) = list_source(state(ctx)?, input).await?;
        Ok(FetchSourceMangaPayload { client_mutation_id, mangas, has_next_page })
    }

    async fn fetch_manga_and_chapters(&self, ctx: &Context<'_>, input: FetchMangaAndChaptersInput) -> Gql<FetchMangaAndChaptersPayload> {
        let st = state(ctx)?;
        // Sources answer both in one call, so either asks for both.
        if input.fetch_manga || input.fetch_chapters {
            refresh(st, input.id).await?;
        }
        let chapters = chapters(st, ChapterWant { series: Some(input.id), ..Default::default() }).await?;
        Ok(FetchMangaAndChaptersPayload { client_mutation_id: input.client_mutation_id, manga: manga(st, input.id).await?, chapters })
    }

    async fn fetch_manga(&self, ctx: &Context<'_>, input: FetchMangaInput) -> Gql<FetchMangaPayload> {
        let st = state(ctx)?;
        refresh(st, input.id).await?;
        Ok(FetchMangaPayload { client_mutation_id: input.client_mutation_id, manga: manga(st, input.id).await? })
    }

    async fn fetch_chapters(&self, ctx: &Context<'_>, input: FetchChaptersInput) -> Gql<FetchChaptersPayload> {
        let st = state(ctx)?;
        refresh(st, input.manga_id).await?;
        let chapters = chapters(st, ChapterWant { series: Some(input.manga_id), ..Default::default() }).await?;
        Ok(FetchChaptersPayload { client_mutation_id: input.client_mutation_id, chapters })
    }

    async fn update_manga(&self, ctx: &Context<'_>, input: UpdateMangaInput) -> Gql<UpdateMangaPayload> {
        let manga = patch_manga(state(ctx)?, input.id, &input.patch).await?;
        Ok(UpdateMangaPayload { client_mutation_id: input.client_mutation_id, manga })
    }

    async fn update_mangas(&self, ctx: &Context<'_>, input: UpdateMangasInput) -> Gql<UpdateMangasPayload> {
        let mut mangas = Vec::with_capacity(input.ids.len());
        for id in input.ids {
            mangas.push(patch_manga(state(ctx)?, id, &input.patch).await?);
        }
        Ok(UpdateMangasPayload { client_mutation_id: input.client_mutation_id, mangas })
    }

    async fn update_manga_categories(&self, ctx: &Context<'_>, input: UpdateMangaCategoriesInput) -> Gql<UpdateMangaCategoriesPayload> {
        let manga = patch_shelves(state(ctx)?, input.id, input.patch).await?;
        Ok(UpdateMangaCategoriesPayload { client_mutation_id: input.client_mutation_id, manga })
    }

    async fn update_mangas_categories(&self, ctx: &Context<'_>, input: UpdateMangasCategoriesInput) -> Gql<UpdateMangasCategoriesPayload> {
        let mut mangas = Vec::with_capacity(input.ids.len());
        for id in input.ids {
            mangas.push(patch_shelves(state(ctx)?, id, input.patch.clone()).await?);
        }
        Ok(UpdateMangasCategoriesPayload { client_mutation_id: input.client_mutation_id, mangas })
    }

    async fn update_chapter(&self, ctx: &Context<'_>, input: UpdateChapterInput) -> Gql<UpdateChapterPayload> {
        let st = state(ctx)?;
        patch_chapter(st, input.id, input.patch).await?;
        Ok(UpdateChapterPayload { client_mutation_id: input.client_mutation_id, chapter: chapter(st, input.id).await? })
    }

    async fn update_chapters(&self, ctx: &Context<'_>, input: UpdateChaptersInput) -> Gql<UpdateChaptersPayload> {
        let st = state(ctx)?;
        for &id in &input.ids {
            patch_chapter(st, id, input.patch).await?;
        }
        Ok(UpdateChaptersPayload { client_mutation_id: input.client_mutation_id, chapters: chapters_by_id(st, &input.ids).await? })
    }

    /// The addresses of a chapter's pages: by the chapter's id, which stays when the series gains chapters (clients
    /// keep these).
    async fn fetch_chapter_pages(&self, ctx: &Context<'_>, input: FetchChapterPagesInput) -> Gql<FetchChapterPagesPayload> {
        let (st, id) = (state(ctx)?, input.chapter_id);
        let chapter = chapter(st, id).await?;
        let Json(list) = api::pages(app(st), Path(id)).await?;
        let count = list["count"].as_u64().unwrap_or(0);
        Ok(FetchChapterPagesPayload {
            client_mutation_id: input.client_mutation_id,
            pages: (0..count).map(|n| format!("/api/chapters/{id}/pages/{n}")).collect(),
            chapter,
            sync_conflict: None,
        })
    }

    async fn create_category(&self, ctx: &Context<'_>, input: CreateCategoryInput) -> Gql<Option<CreateCategoryPayload>> {
        let st = state(ctx)?;
        if input.default == Some(true) {
            return Err(refused("New series go to no category here; that cannot be changed."));
        }
        let id = with_store(st, move |s| s.create_category(&input.name)).await?;
        if let Some(at) = input.order {
            place_category(st, id, at).await?;
        }
        let (include_in_update, include_in_download) = (input.include_in_update, input.include_in_download);
        let rest = UpdateCategoryPatchInput { name: None, default: None, include_in_update, include_in_download };
        let category = patch_category(st, id, rest).await?;
        Ok(Some(CreateCategoryPayload { client_mutation_id: input.client_mutation_id, category }))
    }

    async fn delete_category(&self, ctx: &Context<'_>, input: DeleteCategoryInput) -> Gql<DeleteCategoryPayload> {
        let (st, id) = (state(ctx)?, input.category_id);
        if id == 0 {
            return Err(refused("The Default category cannot be deleted."));
        }
        let was = with_store(st, shelves_mut).await?.into_iter().find(|c| c.id == id);
        let held = mangas(st, SeriesWant { category: Some(id), ..Default::default() }).await?;
        with_store(st, move |s| s.delete_category(id)).await?;
        let mut left = Vec::with_capacity(held.len());
        for m in held {
            left.push(manga(st, m.row.id).await?);
        }
        Ok(DeleteCategoryPayload { client_mutation_id: input.client_mutation_id, category: was, mangas: left })
    }

    async fn update_category(&self, ctx: &Context<'_>, input: UpdateCategoryInput) -> Gql<UpdateCategoryPayload> {
        let category = patch_category(state(ctx)?, input.id, input.patch).await?;
        Ok(UpdateCategoryPayload { client_mutation_id: input.client_mutation_id, category })
    }

    async fn update_categories(&self, ctx: &Context<'_>, input: UpdateCategoriesInput) -> Gql<UpdateCategoriesPayload> {
        let mut categories = Vec::with_capacity(input.ids.len());
        for id in input.ids {
            categories.push(patch_category(state(ctx)?, id, input.patch.clone()).await?);
        }
        Ok(UpdateCategoriesPayload { client_mutation_id: input.client_mutation_id, categories })
    }

    async fn update_category_order(&self, ctx: &Context<'_>, input: UpdateCategoryOrderInput) -> Gql<UpdateCategoryOrderPayload> {
        if input.id == 0 {
            return Err(refused("The Default category is always the first."));
        }
        let categories = place_category(state(ctx)?, input.id, input.position).await?;
        Ok(UpdateCategoryOrderPayload { client_mutation_id: input.client_mutation_id, categories })
    }

    async fn enqueue_chapter_downloads(
        &self,
        ctx: &Context<'_>,
        input: EnqueueChapterDownloadsInput,
    ) -> Gql<EnqueueChapterDownloadsPayload> {
        let download_status = enqueue(state(ctx)?, input.ids).await?;
        Ok(EnqueueChapterDownloadsPayload { client_mutation_id: input.client_mutation_id, download_status })
    }

    async fn enqueue_chapter_download(&self, ctx: &Context<'_>, input: EnqueueChapterDownloadInput) -> Gql<EnqueueChapterDownloadPayload> {
        let download_status = enqueue(state(ctx)?, vec![input.id]).await?;
        Ok(EnqueueChapterDownloadPayload { client_mutation_id: input.client_mutation_id, download_status })
    }

    async fn dequeue_chapter_downloads(
        &self,
        ctx: &Context<'_>,
        input: DequeueChapterDownloadsInput,
    ) -> Gql<DequeueChapterDownloadsPayload> {
        let download_status = dequeue(state(ctx)?, input.ids).await?;
        Ok(DequeueChapterDownloadsPayload { client_mutation_id: input.client_mutation_id, download_status })
    }

    async fn dequeue_chapter_download(&self, ctx: &Context<'_>, input: DequeueChapterDownloadInput) -> Gql<DequeueChapterDownloadPayload> {
        let download_status = dequeue(state(ctx)?, vec![input.id]).await?;
        Ok(DequeueChapterDownloadPayload { client_mutation_id: input.client_mutation_id, download_status })
    }

    async fn reorder_chapter_download(&self, ctx: &Context<'_>, input: ReorderChapterDownloadInput) -> Gql<ReorderChapterDownloadPayload> {
        let st = state(ctx)?;
        let to = usize::try_from(input.to).unwrap_or(0);
        if !with_store(st, move |s| s.place_download(input.chapter_id, to)).await? {
            return Err(not_found("download").into());
        }
        st.downloads.changed();
        Ok(ReorderChapterDownloadPayload { client_mutation_id: input.client_mutation_id, download_status: download_status(st).await? })
    }

    async fn clear_downloader(&self, ctx: &Context<'_>, input: ClearDownloaderInput) -> Gql<ClearDownloaderPayload> {
        let st = state(ctx)?;
        let all = with_store(st, |s| s.queue()).await?.iter().map(|q| q.chapter_id).collect();
        Ok(ClearDownloaderPayload { client_mutation_id: input.client_mutation_id, download_status: dequeue(st, all).await? })
    }

    async fn delete_downloaded_chapter(
        &self,
        ctx: &Context<'_>,
        input: DeleteDownloadedChapterInput,
    ) -> Gql<DeleteDownloadedChapterPayload> {
        let st = state(ctx)?;
        downloads::remove_files(st, vec![input.id]).await?;
        Ok(DeleteDownloadedChapterPayload { client_mutation_id: input.client_mutation_id, chapters: chapter(st, input.id).await? })
    }

    /// What tankobon downloaded; the library folder's own files are not deleted from here.
    async fn delete_downloaded_chapters(
        &self,
        ctx: &Context<'_>,
        input: DeleteDownloadedChaptersInput,
    ) -> Gql<DeleteDownloadedChaptersPayload> {
        let st = state(ctx)?;
        downloads::remove_files(st, input.ids.clone()).await?;
        Ok(DeleteDownloadedChaptersPayload {
            client_mutation_id: input.client_mutation_id,
            chapters: chapters_by_id(st, &input.ids).await?,
        })
    }

    async fn start_downloader(&self, ctx: &Context<'_>, input: Option<StartDownloaderInput>) -> Gql<StartDownloaderPayload> {
        let client_mutation_id = input.and_then(|i| i.client_mutation_id);
        Ok(StartDownloaderPayload { client_mutation_id, download_status: pause(state(ctx)?, false).await? })
    }

    async fn stop_downloader(&self, ctx: &Context<'_>, input: Option<StopDownloaderInput>) -> Gql<StopDownloaderPayload> {
        let client_mutation_id = input.and_then(|i| i.client_mutation_id);
        Ok(StopDownloaderPayload { client_mutation_id, download_status: pause(state(ctx)?, true).await? })
    }

    async fn update_library(&self, ctx: &Context<'_>, input: Option<UpdateLibraryInput>) -> Gql<UpdateLibraryPayload> {
        let st = state(ctx)?;
        let (client_mutation_id, categories) = input.map_or((None, None), |i| (i.client_mutation_id, i.categories));
        start_update(st, categories).await?;
        Ok(UpdateLibraryPayload { client_mutation_id, update_status: update_status(st).await? })
    }

    async fn update_library_manga(&self, ctx: &Context<'_>, input: UpdateLibraryMangaInput) -> Gql<UpdateLibraryMangaPayload> {
        let st = state(ctx)?;
        start_update(st, None).await?;
        let update_status = UpdateStatus(update_status(st).await?);
        Ok(UpdateLibraryMangaPayload { client_mutation_id: input.client_mutation_id, update_status })
    }

    async fn update_category_manga(&self, ctx: &Context<'_>, input: UpdateCategoryMangaInput) -> Gql<UpdateCategoryMangaPayload> {
        let st = state(ctx)?;
        start_update(st, Some(input.categories)).await?;
        let update_status = UpdateStatus(update_status(st).await?);
        Ok(UpdateCategoryMangaPayload { client_mutation_id: input.client_mutation_id, update_status })
    }

    async fn update_stop(&self, ctx: &Context<'_>, input: UpdateStopInput) -> Gql<UpdateStopPayload> {
        let st = state(ctx)?;
        if st.updates.is_running() {
            updates::cancel(app(st)).await?;
        }
        Ok(UpdateStopPayload { client_mutation_id: input.client_mutation_id })
    }
}
