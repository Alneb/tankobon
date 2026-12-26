//! What Suwayomi has and tankobon does not: trackers, KOReader and SyncYomi syncing, accounts of its own, a web UI that is
//! updated apart from the server. A client that asks hears that there is none; one that wants to use it hears why not.

use super::filter::{condition, filters, order};
use super::library::{Chapter, Manga, SyncConflict};
use super::settings::WebUiChannel;
use super::{Cursor, Gql, LongString, NodeList, Paging, SortOrder, inputs, payloads, refused};
use async_graphql::{Context, Enum, InputObject, Object, SimpleObject};
use std::cmp::Ordering;

const NO_TRACKERS: &str = "tankobon has no trackers. Track in the app instead.";

// ---- Trackers

/// Never made: the lists of these are always empty.
#[derive(Clone, SimpleObject)]
#[graphql(name = "TrackerType")]
#[allow(dead_code)]
pub(super) struct Tracker {
    id: i64,
    name: String,
    icon: String,
    auth_url: Option<String>,
    is_logged_in: bool,
    is_token_expired: bool,
    supports_private_tracking: bool,
    supports_reading_dates: bool,
    supports_track_deletion: bool,
    scores: Vec<String>,
    statuses: Vec<TrackStatusType>,
    track_records: Box<NodeList<TrackRecord>>,
}

#[derive(Clone, SimpleObject)]
#[allow(dead_code)]
struct TrackStatusType {
    name: String,
    value: i64,
}

#[derive(Clone)]
#[allow(dead_code)]
pub(super) struct TrackRecord {
    pub(super) id: i64,
    manga: Manga,
    tracker: Tracker,
    title: String,
    last_chapter_read: f64,
    score: f64,
}

#[Object(name = "TrackRecordType")]
impl TrackRecord {
    async fn id(&self) -> i64 {
        self.id
    }
    async fn manga_id(&self) -> i64 {
        self.manga.row.id
    }
    async fn tracker_id(&self) -> i64 {
        self.tracker.id
    }
    async fn remote_id(&self) -> LongString {
        LongString(0)
    }
    async fn library_id(&self) -> Option<LongString> {
        None
    }
    async fn title(&self) -> &str {
        &self.title
    }
    async fn last_chapter_read(&self) -> f64 {
        self.last_chapter_read
    }
    async fn total_chapters(&self) -> i64 {
        0
    }
    async fn status(&self) -> i64 {
        0
    }
    async fn score(&self) -> f64 {
        self.score
    }
    async fn display_score(&self) -> String {
        self.score.to_string()
    }
    async fn remote_url(&self) -> &str {
        ""
    }
    async fn start_date(&self) -> LongString {
        LongString(0)
    }
    async fn finish_date(&self) -> LongString {
        LongString(0)
    }
    async fn private(&self) -> bool {
        false
    }
    async fn manga(&self) -> &Manga {
        &self.manga
    }
    async fn tracker(&self) -> &Tracker {
        &self.tracker
    }
}

#[derive(Clone, SimpleObject)]
#[graphql(name = "TrackSearchType")]
#[allow(dead_code)]
struct TrackSearch {
    id: i64,
    tracker_id: i64,
    remote_id: LongString,
    library_id: Option<LongString>,
    title: String,
    last_chapter_read: f64,
    total_chapters: i64,
    tracking_url: String,
    cover_url: String,
    summary: String,
    publishing_status: String,
    publishing_type: String,
    start_date: String,
    status: i64,
    score: f64,
    display_score: String,
    started_reading_date: LongString,
    finished_reading_date: LongString,
    private: bool,
    tracker: Tracker,
}

#[derive(SimpleObject)]
struct SearchTrackerPayload {
    track_searches: Vec<TrackSearch>,
}

#[derive(InputObject)]
struct SearchTrackerInput {
    tracker_id: i64,
    query: String,
}

condition!(TrackerConditionInput for Tracker {
    id: i64 => |x, t| *x == t.id;
    name: String => |x, t| *x == t.name;
    icon: String => |x, t| *x == t.icon;
    is_logged_in: bool => |x, t| *x == t.is_logged_in;
});

order!(TrackerOrderBy, TrackerOrderInput for Tracker {
    Id => |a, b| a.id.cmp(&b.id);
    Name => |a, b| a.name.cmp(&b.name);
    IsLoggedIn => |a, b| a.is_logged_in.cmp(&b.is_logged_in);
});

condition!(TrackRecordConditionInput for TrackRecord {
    id: i64 => |x, r| *x == r.id;
    manga_id: i64 => |x, r| *x == r.manga.row.id;
    tracker_id: i64 => |x, r| *x == r.tracker.id;
    remote_id: LongString => |x, _| x.0 == 0;
    library_id: LongString => |x, _| x.0 == 0;
    title: String => |x, r| *x == r.title;
    last_chapter_read: f64 => |x, r| *x == r.last_chapter_read;
    total_chapters: i64 => |x, _| *x == 0;
    status: i64 => |x, _| *x == 0;
    score: f64 => |x, r| *x == r.score;
    remote_url: String => |x, _| x.is_empty();
    start_date: LongString => |x, _| x.0 == 0;
    finish_date: LongString => |x, _| x.0 == 0;
    private: bool => |x, _| !*x;
});

filters!(TrackRecordFilterInput for TrackRecord {
    id: super::filter::IntFilterInput => |f, r| f.ok(Some(r.id));
    manga_id: super::filter::IntFilterInput => |f, r| f.ok(Some(r.manga.row.id));
    tracker_id: super::filter::IntFilterInput => |f, r| f.ok(Some(r.tracker.id));
    remote_id: super::filter::LongFilterInput => |f, _| f.ok(None);
    library_id: super::filter::LongFilterInput => |f, _| f.ok(None);
    title: super::filter::StringFilterInput => |f, r| f.ok(Some(&r.title));
    last_chapter_read: super::filter::DoubleFilterInput => |f, r| f.ok(Some(r.last_chapter_read));
    total_chapters: super::filter::IntFilterInput => |f, _| f.ok(None);
    status: super::filter::IntFilterInput => |f, _| f.ok(None);
    score: super::filter::DoubleFilterInput => |f, r| f.ok(Some(r.score));
    remote_url: super::filter::StringFilterInput => |f, _| f.ok(None);
    start_date: super::filter::LongFilterInput => |f, _| f.ok(None);
    finish_date: super::filter::LongFilterInput => |f, _| f.ok(None);
    private: super::filter::BooleanFilterInput => |f, _| f.ok(None);
});

order!(TrackRecordOrderBy, TrackRecordOrderInput for TrackRecord {
    Id => |a, b| a.id.cmp(&b.id);
    MangaId => |a, b| a.manga.row.id.cmp(&b.manga.row.id);
    TrackerId => |a, b| a.tracker.id.cmp(&b.tracker.id);
    RemoteId => |_, _| Ordering::Equal;
    Title => |a, b| a.title.cmp(&b.title);
    LastChapterRead => |a, b| a.last_chapter_read.total_cmp(&b.last_chapter_read);
    TotalChapters => |_, _| Ordering::Equal;
    Score => |a, b| a.score.total_cmp(&b.score);
    StartDate => |_, _| Ordering::Equal;
    FinishDate => |_, _| Ordering::Equal;
    Private => |_, _| Ordering::Equal;
});

// ---- Syncing

#[derive(SimpleObject)]
struct KoSyncStatusPayload {
    is_logged_in: bool,
    server_address: Option<String>,
    username: Option<String>,
}

const NO_KOSYNC: KoSyncStatusPayload = KoSyncStatusPayload { is_logged_in: false, server_address: None, username: None };

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
enum SyncState {
    Started,
    CreatingBackup,
    Downloading,
    Merging,
    Uploading,
    Restoring,
    Success,
    Error,
}

#[derive(SimpleObject)]
#[allow(dead_code)]
pub(super) struct SyncStatus {
    state: SyncState,
    start_date: LongString,
    end_date: Option<LongString>,
    backup_restore_id: Option<String>,
    error_message: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
enum StartSyncResult {
    Success,
    SyncInProgress,
    SyncDisabled,
}

// ---- The web UI, which is part of the program

#[derive(SimpleObject)]
#[graphql(name = "AboutWebUI")]
struct AboutWebUi {
    channel: WebUiChannel,
    tag: String,
    update_timestamp: LongString,
}

#[derive(SimpleObject)]
#[graphql(name = "WebUIUpdateCheck")]
struct WebUiUpdateCheck {
    channel: WebUiChannel,
    tag: String,
    update_available: bool,
}

#[derive(SimpleObject)]
#[graphql(name = "WebUIUpdateInfo")]
struct WebUiUpdateInfo {
    channel: WebUiChannel,
    tag: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
enum UpdateState {
    Idle,
    Downloading,
    Finished,
    Error,
}

#[derive(SimpleObject)]
#[graphql(name = "WebUIUpdateStatus")]
pub(super) struct WebUiUpdateStatus {
    info: WebUiUpdateInfo,
    progress: i64,
    state: UpdateState,
}

fn tag() -> String {
    format!("v{}", env!("CARGO_PKG_VERSION"))
}

pub(super) fn web_ui_status() -> WebUiUpdateStatus {
    WebUiUpdateStatus { info: WebUiUpdateInfo { channel: WebUiChannel::Bundled, tag: tag() }, progress: 0, state: UpdateState::Idle }
}

#[derive(SimpleObject)]
struct CheckForServerUpdatesPayload {
    channel: String,
    tag: String,
    url: String,
}

// ---- Queries and mutations

#[derive(Default)]
pub(super) struct AbsentQuery;

#[Object]
impl AbsentQuery {
    #[allow(clippy::too_many_arguments)]
    async fn trackers(
        &self,
        condition: Option<TrackerConditionInput>,
        order_by: Option<TrackerOrderBy>,
        order_by_type: Option<SortOrder>,
        order: Option<Vec<TrackerOrderInput>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> NodeList<Tracker> {
        let mut list: Vec<Tracker> = Vec::new();
        list.retain(|t| condition.as_ref().is_none_or(|c| c.ok(t)));
        TrackerOrderBy::sort(&mut list, order, order_by, order_by_type);
        NodeList::cut(list, Paging { before, after, first, last, offset })
    }

    async fn tracker(&self, _id: i64) -> Gql<Tracker> {
        Err(refused(NO_TRACKERS))
    }

    #[allow(clippy::too_many_arguments)]
    async fn track_records(
        &self,
        condition: Option<TrackRecordConditionInput>,
        filter: Option<TrackRecordFilterInput>,
        order_by: Option<TrackRecordOrderBy>,
        order_by_type: Option<SortOrder>,
        order: Option<Vec<TrackRecordOrderInput>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> NodeList<TrackRecord> {
        let mut list: Vec<TrackRecord> = Vec::new();
        list.retain(|r| condition.as_ref().is_none_or(|c| c.ok(r)) && filter.as_ref().is_none_or(|f| f.ok(r)));
        TrackRecordOrderBy::sort(&mut list, order, order_by, order_by_type);
        NodeList::cut(list, Paging { before, after, first, last, offset })
    }

    async fn track_record(&self, _id: i64) -> Gql<TrackRecord> {
        Err(refused(NO_TRACKERS))
    }

    async fn search_tracker(&self, _input: SearchTrackerInput) -> Gql<SearchTrackerPayload> {
        Err(refused(NO_TRACKERS))
    }

    async fn ko_sync_status(&self) -> KoSyncStatusPayload {
        NO_KOSYNC
    }

    async fn last_sync_status(&self) -> Option<SyncStatus> {
        None
    }

    #[graphql(name = "aboutWebUI")]
    async fn about_web_ui(&self) -> AboutWebUi {
        AboutWebUi { channel: WebUiChannel::Bundled, tag: tag(), update_timestamp: LongString(0) }
    }

    #[graphql(name = "checkForWebUIUpdate")]
    async fn check_for_web_ui_update(&self) -> WebUiUpdateCheck {
        WebUiUpdateCheck { channel: WebUiChannel::Bundled, tag: tag(), update_available: false }
    }

    #[graphql(name = "getWebUIUpdateStatus")]
    async fn get_web_ui_update_status(&self) -> WebUiUpdateStatus {
        web_ui_status()
    }

    /// Whoever installed tankobon updates it.
    async fn check_for_server_updates(&self) -> Vec<CheckForServerUpdatesPayload> {
        Vec::new()
    }
}

inputs! {
    BindTrackInput { manga_id: i64, tracker_id: i64, remote_id: LongString, private: Option<bool> }
    BindTrackRecordInput { manga_id: i64, track_record_id: i64 }
    FetchTrackInput { record_id: i64 }
    UnbindTrackInput { record_id: i64, delete_remote_track: Option<bool> }
    UpdateTrackInput {
        record_id: i64,
        status: Option<i64>,
        last_chapter_read: Option<f64>,
        score_string: Option<String>,
        start_date: Option<LongString>,
        finish_date: Option<LongString>,
        private: Option<bool>,
        unbind: Option<bool>,
    }
    TrackProgressInput { manga_id: i64 }
    LoginTrackerCredentialsInput { tracker_id: i64, username: String, password: String }
    #[allow(clippy::upper_case_acronyms)]
    LoginTrackerOAuthInput { tracker_id: i64, callback_url: String }
    LogoutTrackerInput { tracker_id: i64 }
    ConnectKoSyncAccountInput { server_address: String, username: String, password: String }
    LogoutKoSyncAccountInput {}
    PullKoSyncProgressInput { chapter_id: i64 }
    PushKoSyncProgressInput { chapter_id: i64 }
    StartSyncInput {}
    WebUIUpdateInput {}
    LoginInput { username: String, password: String }
    RefreshTokenInput { refresh_token: String }
}

payloads! {
    BindTrackPayload { track_record: TrackRecord }
    BindTrackRecordPayload { track_record: TrackRecord }
    FetchTrackPayload { track_record: TrackRecord }
    UnbindTrackPayload { track_record: Option<TrackRecord> }
    UpdateTrackPayload { track_record: Option<TrackRecord> }
    TrackProgressPayload { track_records: Vec<TrackRecord> }
    LoginTrackerCredentialsPayload { is_logged_in: bool, tracker: Tracker }
    LoginTrackerOAuthPayload { is_logged_in: bool, tracker: Tracker }
    LogoutTrackerPayload { is_logged_in: bool, tracker: Tracker }
    KoSyncConnectPayload { message: Option<String>, status: KoSyncStatusPayload }
    LogoutKoSyncAccountPayload { status: KoSyncStatusPayload }
    PullKoSyncProgressPayload { chapter: Option<Chapter>, sync_conflict: Option<SyncConflict> }
    PushKoSyncProgressPayload { chapter: Option<Chapter>, success: bool }
    StartSyncPayload { result: StartSyncResult }
    WebUIUpdatePayload { update_status: WebUiUpdateStatus }
    LoginPayload { access_token: String, refresh_token: String }
    RefreshTokenPayload { access_token: String }
}

#[derive(Default)]
pub(super) struct AbsentMutation;

#[Object]
impl AbsentMutation {
    async fn bind_track(&self, _input: BindTrackInput) -> Gql<BindTrackPayload> {
        Err(refused(NO_TRACKERS))
    }
    async fn bind_track_record(&self, _input: BindTrackRecordInput) -> Gql<BindTrackRecordPayload> {
        Err(refused(NO_TRACKERS))
    }
    async fn fetch_track(&self, _input: FetchTrackInput) -> Gql<FetchTrackPayload> {
        Err(refused(NO_TRACKERS))
    }
    async fn unbind_track(&self, _input: UnbindTrackInput) -> Gql<UnbindTrackPayload> {
        Err(refused(NO_TRACKERS))
    }
    async fn update_track(&self, _input: UpdateTrackInput) -> Gql<UpdateTrackPayload> {
        Err(refused(NO_TRACKERS))
    }
    /// Mihon's own tracker for Suwayomi sends this after marking chapters read: with no trackers there is nothing to
    /// pass on, which is not an error.
    async fn track_progress(&self, input: TrackProgressInput) -> TrackProgressPayload {
        TrackProgressPayload { client_mutation_id: input.client_mutation_id, track_records: Vec::new() }
    }
    async fn login_tracker_credentials(&self, _input: LoginTrackerCredentialsInput) -> Gql<LoginTrackerCredentialsPayload> {
        Err(refused(NO_TRACKERS))
    }
    #[graphql(name = "loginTrackerOAuth")]
    async fn login_tracker_oauth(&self, _input: LoginTrackerOAuthInput) -> Gql<LoginTrackerOAuthPayload> {
        Err(refused(NO_TRACKERS))
    }
    async fn logout_tracker(&self, _input: LogoutTrackerInput) -> Gql<LogoutTrackerPayload> {
        Err(refused(NO_TRACKERS))
    }
    async fn connect_ko_sync_account(&self, input: ConnectKoSyncAccountInput) -> KoSyncConnectPayload {
        let message = Some("tankobon does not sync with KOReader.".to_owned());
        KoSyncConnectPayload { client_mutation_id: input.client_mutation_id, message, status: NO_KOSYNC }
    }
    async fn logout_ko_sync_account(&self, input: LogoutKoSyncAccountInput) -> LogoutKoSyncAccountPayload {
        LogoutKoSyncAccountPayload { client_mutation_id: input.client_mutation_id, status: NO_KOSYNC }
    }
    async fn pull_ko_sync_progress(&self, ctx: &Context<'_>, input: PullKoSyncProgressInput) -> Gql<PullKoSyncProgressPayload> {
        let chapter = Some(super::library::chapter(super::state(ctx)?, input.chapter_id).await?);
        Ok(PullKoSyncProgressPayload { client_mutation_id: input.client_mutation_id, chapter, sync_conflict: None })
    }
    async fn push_ko_sync_progress(&self, ctx: &Context<'_>, input: PushKoSyncProgressInput) -> Gql<PushKoSyncProgressPayload> {
        let chapter = Some(super::library::chapter(super::state(ctx)?, input.chapter_id).await?);
        Ok(PushKoSyncProgressPayload { client_mutation_id: input.client_mutation_id, chapter, success: false })
    }
    async fn start_sync(&self, input: StartSyncInput) -> StartSyncPayload {
        StartSyncPayload { client_mutation_id: input.client_mutation_id, result: StartSyncResult::SyncDisabled }
    }
    #[graphql(name = "updateWebUI")]
    async fn update_web_ui(&self, input: WebUIUpdateInput) -> WebUIUpdatePayload {
        WebUIUpdatePayload { client_mutation_id: input.client_mutation_id, update_status: web_ui_status() }
    }
    #[graphql(name = "resetWebUIUpdateStatus")]
    async fn reset_web_ui_update_status(&self) -> Option<WebUiUpdateStatus> {
        Some(web_ui_status())
    }
    async fn login(&self, _input: LoginInput) -> Gql<LoginPayload> {
        Err(refused("tankobon has no accounts: the proxy in front of it signs people in (Basic authentication in the app)."))
    }
    async fn refresh_token(&self, _input: RefreshTokenInput) -> Gql<RefreshTokenPayload> {
        Err(refused("tankobon has no accounts: the proxy in front of it signs people in (Basic authentication in the app)."))
    }
}
