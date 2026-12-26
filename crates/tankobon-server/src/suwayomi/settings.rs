//! Suwayomi's settings. The few tankobon has too (library updates, automatic downloads, repositories) are read from and
//! written to its own; the others answer that they are off, and changing one is refused rather than forgotten.

use super::{Gql, Here, SortOrder, inputs, payloads, refused, state};
use crate::api::with_store;
use crate::{sources as own, updates};
use async_graphql::{Context, Enum, InputObject, InputValueError, InputValueResult, Object, Scalar, ScalarType, SimpleObject, Value};
use axum::Json;
use axum::extract::State;

/// A length of time as ISO 8601 writes it ("PT5M").
#[derive(Clone, Debug, PartialEq, Eq)]
struct Duration(String);

#[Scalar(name = "Duration")]
impl ScalarType for Duration {
    fn parse(value: Value) -> InputValueResult<Self> {
        match value {
            Value::String(s) => Ok(Duration(s)),
            v => Err(InputValueError::expected_type(v)),
        }
    }

    fn to_value(&self) -> Value {
        Value::String(self.0.clone())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Enum)]
pub(super) enum AuthMode {
    None,
    BasicAuth,
    SimpleLogin,
    UiLogin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Enum)]
pub(super) enum DatabaseType {
    H2,
    Postgresql,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Enum)]
pub(super) enum CbzMediaType {
    Modern,
    Legacy,
    Compatible,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Enum)]
pub(super) enum KoreaderSyncChecksumMethod {
    Binary,
    Filename,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Enum)]
pub(super) enum KoreaderSyncConflictStrategy {
    Prompt,
    KeepLocal,
    KeepRemote,
    Disabled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Enum)]
pub(super) enum KoreaderSyncLegacyStrategy {
    Prompt,
    Silent,
    Send,
    Receive,
    Disabled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Enum)]
#[graphql(name = "WebUIChannel")]
pub(super) enum WebUiChannel {
    Bundled,
    Stable,
    Preview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Enum)]
#[graphql(name = "WebUIFlavor")]
pub(super) enum WebUiFlavor {
    Webui,
    Vui,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Enum)]
#[graphql(name = "WebUIInterface")]
pub(super) enum WebUiInterface {
    Browser,
    Electron,
}

/// A header sent to a conversion service.
#[derive(Clone, Debug, PartialEq, SimpleObject)]
struct SettingsDownloadConversionHeaderType {
    name: String,
    value: String,
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
struct SettingsDownloadConversionType {
    mime_type: String,
    target: String,
    compression_level: Option<f64>,
    call_timeout: Option<Duration>,
    connect_timeout: Option<Duration>,
    headers: Option<Vec<SettingsDownloadConversionHeaderType>>,
}

#[derive(InputObject)]
struct SettingsDownloadConversionHeaderTypeInput {
    name: String,
    value: String,
}

#[derive(InputObject)]
struct SettingsDownloadConversionTypeInput {
    mime_type: String,
    target: String,
    compression_level: Option<f64>,
    call_timeout: Option<Duration>,
    connect_timeout: Option<Duration>,
    headers: Option<Vec<SettingsDownloadConversionHeaderTypeInput>>,
}

#[derive(SimpleObject)]
struct SettingsType {
    auth_mode: AuthMode,
    auth_password: String,
    auth_username: String,
    auto_backup_include_categories: bool,
    auto_backup_include_chapters: bool,
    auto_backup_include_client_data: bool,
    auto_backup_include_history: bool,
    auto_backup_include_manga: bool,
    auto_backup_include_server_settings: bool,
    auto_backup_include_tracking: bool,
    auto_download_ahead_limit: i64,
    auto_download_ignore_re_uploads: bool,
    auto_download_new_chapters: bool,
    auto_download_new_chapters_limit: i64,
    backup_interval: i64,
    backup_path: String,
    #[graphql(name = "backupTTL")]
    backup_ttl: i64,
    backup_time: String,
    basic_auth_enabled: bool,
    basic_auth_password: String,
    basic_auth_username: String,
    database_password: String,
    database_type: DatabaseType,
    database_url: String,
    database_username: String,
    debug_logs_enabled: bool,
    download_as_cbz: bool,
    download_conversions: Vec<SettingsDownloadConversionType>,
    downloads_path: String,
    electron_path: String,
    exclude_completed: bool,
    exclude_entry_with_unread_chapters: bool,
    exclude_not_started: bool,
    exclude_unread_chapters: bool,
    extension_repos: Vec<String>,
    flare_solverr_as_response_fallback: bool,
    flare_solverr_enabled: bool,
    flare_solverr_session_name: String,
    flare_solverr_session_ttl: i64,
    flare_solverr_timeout: i64,
    flare_solverr_url: String,
    global_update_interval: f64,
    gql_debug_logs_enabled: bool,
    initial_open_in_browser_enabled: bool,
    ip: String,
    jwt_audience: String,
    jwt_refresh_expiry: Duration,
    jwt_token_expiry: Duration,
    kcef_enabled: bool,
    koreader_sync_checksum_method: KoreaderSyncChecksumMethod,
    koreader_sync_device_id: String,
    koreader_sync_percentage_tolerance: f64,
    koreader_sync_server_url: String,
    koreader_sync_strategy: KoreaderSyncLegacyStrategy,
    koreader_sync_strategy_backward: KoreaderSyncConflictStrategy,
    koreader_sync_strategy_forward: KoreaderSyncConflictStrategy,
    koreader_sync_userkey: String,
    koreader_sync_username: String,
    local_source_path: String,
    max_log_file_size: String,
    max_log_files: i64,
    max_log_folder_size: String,
    max_sources_in_parallel: i64,
    opds_cbz_mimetype: CbzMediaType,
    opds_chapter_sort_order: SortOrder,
    opds_enable_page_read_progress: bool,
    opds_items_per_page: i64,
    opds_mark_as_read_on_download: bool,
    opds_show_only_downloaded_chapters: bool,
    opds_show_only_unread_chapters: bool,
    opds_skip_chapter_metadata_feed: bool,
    opds_use_binary_file_sizes: bool,
    port: i64,
    serve_conversions: Vec<SettingsDownloadConversionType>,
    socks_proxy_enabled: bool,
    socks_proxy_host: String,
    socks_proxy_password: String,
    socks_proxy_port: String,
    socks_proxy_username: String,
    socks_proxy_version: i64,
    sync_data_categories: bool,
    sync_data_chapters: bool,
    sync_data_history: bool,
    sync_data_manga: bool,
    sync_data_tracking: bool,
    sync_interval: Duration,
    sync_yomi_api_key: String,
    sync_yomi_enabled: bool,
    sync_yomi_host: String,
    system_tray_enabled: bool,
    update_mangas: bool,
    use_hikari_connection_pool: bool,
    #[graphql(name = "webUIChannel")]
    web_ui_channel: WebUiChannel,
    #[graphql(name = "webUIFlavor")]
    web_ui_flavor: WebUiFlavor,
    #[graphql(name = "webUIInterface")]
    web_ui_interface: WebUiInterface,
    #[graphql(name = "webUIUpdateCheckInterval")]
    web_ui_update_check_interval: f64,
}

#[derive(InputObject)]
struct PartialSettingsTypeInput {
    auth_mode: Option<AuthMode>,
    auth_password: Option<String>,
    auth_username: Option<String>,
    auto_backup_include_categories: Option<bool>,
    auto_backup_include_chapters: Option<bool>,
    auto_backup_include_client_data: Option<bool>,
    auto_backup_include_history: Option<bool>,
    auto_backup_include_manga: Option<bool>,
    auto_backup_include_server_settings: Option<bool>,
    auto_backup_include_tracking: Option<bool>,
    auto_download_ahead_limit: Option<i64>,
    auto_download_ignore_re_uploads: Option<bool>,
    auto_download_new_chapters: Option<bool>,
    auto_download_new_chapters_limit: Option<i64>,
    backup_interval: Option<i64>,
    backup_path: Option<String>,
    #[graphql(name = "backupTTL")]
    backup_ttl: Option<i64>,
    backup_time: Option<String>,
    basic_auth_enabled: Option<bool>,
    basic_auth_password: Option<String>,
    basic_auth_username: Option<String>,
    database_password: Option<String>,
    database_type: Option<DatabaseType>,
    database_url: Option<String>,
    database_username: Option<String>,
    debug_logs_enabled: Option<bool>,
    download_as_cbz: Option<bool>,
    download_conversions: Option<Vec<SettingsDownloadConversionTypeInput>>,
    downloads_path: Option<String>,
    electron_path: Option<String>,
    exclude_completed: Option<bool>,
    exclude_entry_with_unread_chapters: Option<bool>,
    exclude_not_started: Option<bool>,
    exclude_unread_chapters: Option<bool>,
    extension_repos: Option<Vec<String>>,
    flare_solverr_as_response_fallback: Option<bool>,
    flare_solverr_enabled: Option<bool>,
    flare_solverr_session_name: Option<String>,
    flare_solverr_session_ttl: Option<i64>,
    flare_solverr_timeout: Option<i64>,
    flare_solverr_url: Option<String>,
    global_update_interval: Option<f64>,
    gql_debug_logs_enabled: Option<bool>,
    initial_open_in_browser_enabled: Option<bool>,
    ip: Option<String>,
    jwt_audience: Option<String>,
    jwt_refresh_expiry: Option<Duration>,
    jwt_token_expiry: Option<Duration>,
    kcef_enabled: Option<bool>,
    koreader_sync_checksum_method: Option<KoreaderSyncChecksumMethod>,
    koreader_sync_device_id: Option<String>,
    koreader_sync_percentage_tolerance: Option<f64>,
    koreader_sync_server_url: Option<String>,
    koreader_sync_strategy: Option<KoreaderSyncLegacyStrategy>,
    koreader_sync_strategy_backward: Option<KoreaderSyncConflictStrategy>,
    koreader_sync_strategy_forward: Option<KoreaderSyncConflictStrategy>,
    koreader_sync_userkey: Option<String>,
    koreader_sync_username: Option<String>,
    local_source_path: Option<String>,
    max_log_file_size: Option<String>,
    max_log_files: Option<i64>,
    max_log_folder_size: Option<String>,
    max_sources_in_parallel: Option<i64>,
    opds_cbz_mimetype: Option<CbzMediaType>,
    opds_chapter_sort_order: Option<SortOrder>,
    opds_enable_page_read_progress: Option<bool>,
    opds_items_per_page: Option<i64>,
    opds_mark_as_read_on_download: Option<bool>,
    opds_show_only_downloaded_chapters: Option<bool>,
    opds_show_only_unread_chapters: Option<bool>,
    opds_skip_chapter_metadata_feed: Option<bool>,
    opds_use_binary_file_sizes: Option<bool>,
    port: Option<i64>,
    serve_conversions: Option<Vec<SettingsDownloadConversionTypeInput>>,
    socks_proxy_enabled: Option<bool>,
    socks_proxy_host: Option<String>,
    socks_proxy_password: Option<String>,
    socks_proxy_port: Option<String>,
    socks_proxy_username: Option<String>,
    socks_proxy_version: Option<i64>,
    sync_data_categories: Option<bool>,
    sync_data_chapters: Option<bool>,
    sync_data_history: Option<bool>,
    sync_data_manga: Option<bool>,
    sync_data_tracking: Option<bool>,
    sync_interval: Option<Duration>,
    sync_yomi_api_key: Option<String>,
    sync_yomi_enabled: Option<bool>,
    sync_yomi_host: Option<String>,
    system_tray_enabled: Option<bool>,
    update_mangas: Option<bool>,
    use_hikari_connection_pool: Option<bool>,
    #[graphql(name = "webUIChannel")]
    web_ui_channel: Option<WebUiChannel>,
    #[graphql(name = "webUIFlavor")]
    web_ui_flavor: Option<WebUiFlavor>,
    #[graphql(name = "webUIInterface")]
    web_ui_interface: Option<WebUiInterface>,
    #[graphql(name = "webUIUpdateCheckInterval")]
    web_ui_update_check_interval: Option<f64>,
}

async fn settings(st: &Here) -> Gql<SettingsType> {
    let (rules, extension_repos) = (updates::settings(st).await?, own::repo_urls(st).await?);
    Ok(SettingsType {
        auth_mode: AuthMode::None,
        auth_password: String::new(),
        auth_username: String::new(),
        auto_backup_include_categories: false,
        auto_backup_include_chapters: false,
        auto_backup_include_client_data: false,
        auto_backup_include_history: false,
        auto_backup_include_manga: false,
        auto_backup_include_server_settings: false,
        auto_backup_include_tracking: false,
        auto_download_ahead_limit: i64::from(rules.download_ahead as u32),
        auto_download_ignore_re_uploads: true,
        auto_download_new_chapters: rules.auto_download,
        auto_download_new_chapters_limit: i64::from(rules.download_limit as u32),
        backup_interval: 0,
        backup_path: String::new(),
        backup_ttl: 0,
        backup_time: String::new(),
        basic_auth_enabled: false,
        basic_auth_password: String::new(),
        basic_auth_username: String::new(),
        database_password: String::new(),
        database_type: DatabaseType::H2,
        database_url: String::new(),
        database_username: String::new(),
        debug_logs_enabled: false,
        download_as_cbz: true,
        download_conversions: Vec::new(),
        downloads_path: String::new(),
        electron_path: String::new(),
        exclude_completed: rules.skip_completed,
        exclude_entry_with_unread_chapters: rules.download_if_caught_up,
        exclude_not_started: rules.skip_not_started,
        exclude_unread_chapters: rules.skip_unread,
        extension_repos,
        flare_solverr_as_response_fallback: false,
        flare_solverr_enabled: false,
        flare_solverr_session_name: String::new(),
        flare_solverr_session_ttl: 0,
        flare_solverr_timeout: 0,
        flare_solverr_url: String::new(),
        global_update_interval: f64::from(rules.interval_hours),
        gql_debug_logs_enabled: false,
        initial_open_in_browser_enabled: false,
        ip: String::new(),
        jwt_audience: String::new(),
        jwt_refresh_expiry: Duration("PT0S".into()),
        jwt_token_expiry: Duration("PT0S".into()),
        kcef_enabled: false,
        koreader_sync_checksum_method: KoreaderSyncChecksumMethod::Binary,
        koreader_sync_device_id: String::new(),
        koreader_sync_percentage_tolerance: 0.0,
        koreader_sync_server_url: String::new(),
        koreader_sync_strategy: KoreaderSyncLegacyStrategy::Prompt,
        koreader_sync_strategy_backward: KoreaderSyncConflictStrategy::Prompt,
        koreader_sync_strategy_forward: KoreaderSyncConflictStrategy::Prompt,
        koreader_sync_userkey: String::new(),
        koreader_sync_username: String::new(),
        local_source_path: String::new(),
        max_log_file_size: String::new(),
        max_log_files: 0,
        max_log_folder_size: String::new(),
        max_sources_in_parallel: crate::updates::SOURCES_AT_ONCE as i64,
        opds_cbz_mimetype: CbzMediaType::Modern,
        opds_chapter_sort_order: SortOrder::Asc,
        opds_enable_page_read_progress: false,
        opds_items_per_page: 0,
        opds_mark_as_read_on_download: false,
        opds_show_only_downloaded_chapters: false,
        opds_show_only_unread_chapters: false,
        opds_skip_chapter_metadata_feed: false,
        opds_use_binary_file_sizes: false,
        port: 4567,
        serve_conversions: Vec::new(),
        socks_proxy_enabled: false,
        socks_proxy_host: String::new(),
        socks_proxy_password: String::new(),
        socks_proxy_port: String::new(),
        socks_proxy_username: String::new(),
        socks_proxy_version: 0,
        sync_data_categories: false,
        sync_data_chapters: false,
        sync_data_history: false,
        sync_data_manga: false,
        sync_data_tracking: false,
        sync_interval: Duration("PT0S".into()),
        sync_yomi_api_key: String::new(),
        sync_yomi_enabled: false,
        sync_yomi_host: String::new(),
        system_tray_enabled: false,
        update_mangas: false,
        use_hikari_connection_pool: false,
        web_ui_channel: WebUiChannel::Bundled,
        web_ui_flavor: WebUiFlavor::Webui,
        web_ui_interface: WebUiInterface::Browser,
        web_ui_update_check_interval: 0.0,
    })
}

/// The settings tankobon has no counterpart for that `p` would change.
fn unknown(p: &PartialSettingsTypeInput, now: &SettingsType) -> Vec<&'static str> {
    let mut out = Vec::new();
    if p.auth_mode.as_ref().is_some_and(|v| *v != now.auth_mode) {
        out.push("authMode");
    }
    if p.auth_password.as_ref().is_some_and(|v| *v != now.auth_password) {
        out.push("authPassword");
    }
    if p.auth_username.as_ref().is_some_and(|v| *v != now.auth_username) {
        out.push("authUsername");
    }
    if p.auto_backup_include_categories.as_ref().is_some_and(|v| *v != now.auto_backup_include_categories) {
        out.push("autoBackupIncludeCategories");
    }
    if p.auto_backup_include_chapters.as_ref().is_some_and(|v| *v != now.auto_backup_include_chapters) {
        out.push("autoBackupIncludeChapters");
    }
    if p.auto_backup_include_client_data.as_ref().is_some_and(|v| *v != now.auto_backup_include_client_data) {
        out.push("autoBackupIncludeClientData");
    }
    if p.auto_backup_include_history.as_ref().is_some_and(|v| *v != now.auto_backup_include_history) {
        out.push("autoBackupIncludeHistory");
    }
    if p.auto_backup_include_manga.as_ref().is_some_and(|v| *v != now.auto_backup_include_manga) {
        out.push("autoBackupIncludeManga");
    }
    if p.auto_backup_include_server_settings.as_ref().is_some_and(|v| *v != now.auto_backup_include_server_settings) {
        out.push("autoBackupIncludeServerSettings");
    }
    if p.auto_backup_include_tracking.as_ref().is_some_and(|v| *v != now.auto_backup_include_tracking) {
        out.push("autoBackupIncludeTracking");
    }
    if p.auto_download_ignore_re_uploads.as_ref().is_some_and(|v| *v != now.auto_download_ignore_re_uploads) {
        out.push("autoDownloadIgnoreReUploads");
    }
    if p.backup_interval.as_ref().is_some_and(|v| *v != now.backup_interval) {
        out.push("backupInterval");
    }
    if p.backup_path.as_ref().is_some_and(|v| *v != now.backup_path) {
        out.push("backupPath");
    }
    if p.backup_ttl.as_ref().is_some_and(|v| *v != now.backup_ttl) {
        out.push("backupTTL");
    }
    if p.backup_time.as_ref().is_some_and(|v| *v != now.backup_time) {
        out.push("backupTime");
    }
    if p.basic_auth_enabled.as_ref().is_some_and(|v| *v != now.basic_auth_enabled) {
        out.push("basicAuthEnabled");
    }
    if p.basic_auth_password.as_ref().is_some_and(|v| *v != now.basic_auth_password) {
        out.push("basicAuthPassword");
    }
    if p.basic_auth_username.as_ref().is_some_and(|v| *v != now.basic_auth_username) {
        out.push("basicAuthUsername");
    }
    if p.database_password.as_ref().is_some_and(|v| *v != now.database_password) {
        out.push("databasePassword");
    }
    if p.database_type.as_ref().is_some_and(|v| *v != now.database_type) {
        out.push("databaseType");
    }
    if p.database_url.as_ref().is_some_and(|v| *v != now.database_url) {
        out.push("databaseUrl");
    }
    if p.database_username.as_ref().is_some_and(|v| *v != now.database_username) {
        out.push("databaseUsername");
    }
    if p.debug_logs_enabled.as_ref().is_some_and(|v| *v != now.debug_logs_enabled) {
        out.push("debugLogsEnabled");
    }
    if p.download_as_cbz.as_ref().is_some_and(|v| *v != now.download_as_cbz) {
        out.push("downloadAsCbz");
    }
    if p.download_conversions.as_ref().is_some_and(|v| !v.is_empty()) {
        out.push("downloadConversions");
    }
    if p.downloads_path.as_ref().is_some_and(|v| *v != now.downloads_path) {
        out.push("downloadsPath");
    }
    if p.electron_path.as_ref().is_some_and(|v| *v != now.electron_path) {
        out.push("electronPath");
    }
    if p.flare_solverr_as_response_fallback.as_ref().is_some_and(|v| *v != now.flare_solverr_as_response_fallback) {
        out.push("flareSolverrAsResponseFallback");
    }
    if p.flare_solverr_enabled.as_ref().is_some_and(|v| *v != now.flare_solverr_enabled) {
        out.push("flareSolverrEnabled");
    }
    if p.flare_solverr_session_name.as_ref().is_some_and(|v| *v != now.flare_solverr_session_name) {
        out.push("flareSolverrSessionName");
    }
    if p.flare_solverr_session_ttl.as_ref().is_some_and(|v| *v != now.flare_solverr_session_ttl) {
        out.push("flareSolverrSessionTtl");
    }
    if p.flare_solverr_timeout.as_ref().is_some_and(|v| *v != now.flare_solverr_timeout) {
        out.push("flareSolverrTimeout");
    }
    if p.flare_solverr_url.as_ref().is_some_and(|v| *v != now.flare_solverr_url) {
        out.push("flareSolverrUrl");
    }
    if p.gql_debug_logs_enabled.as_ref().is_some_and(|v| *v != now.gql_debug_logs_enabled) {
        out.push("gqlDebugLogsEnabled");
    }
    if p.initial_open_in_browser_enabled.as_ref().is_some_and(|v| *v != now.initial_open_in_browser_enabled) {
        out.push("initialOpenInBrowserEnabled");
    }
    if p.ip.as_ref().is_some_and(|v| *v != now.ip) {
        out.push("ip");
    }
    if p.jwt_audience.as_ref().is_some_and(|v| *v != now.jwt_audience) {
        out.push("jwtAudience");
    }
    if p.jwt_refresh_expiry.as_ref().is_some_and(|v| *v != now.jwt_refresh_expiry) {
        out.push("jwtRefreshExpiry");
    }
    if p.jwt_token_expiry.as_ref().is_some_and(|v| *v != now.jwt_token_expiry) {
        out.push("jwtTokenExpiry");
    }
    if p.kcef_enabled.as_ref().is_some_and(|v| *v != now.kcef_enabled) {
        out.push("kcefEnabled");
    }
    if p.koreader_sync_checksum_method.as_ref().is_some_and(|v| *v != now.koreader_sync_checksum_method) {
        out.push("koreaderSyncChecksumMethod");
    }
    if p.koreader_sync_device_id.as_ref().is_some_and(|v| *v != now.koreader_sync_device_id) {
        out.push("koreaderSyncDeviceId");
    }
    if p.koreader_sync_percentage_tolerance.as_ref().is_some_and(|v| *v != now.koreader_sync_percentage_tolerance) {
        out.push("koreaderSyncPercentageTolerance");
    }
    if p.koreader_sync_server_url.as_ref().is_some_and(|v| *v != now.koreader_sync_server_url) {
        out.push("koreaderSyncServerUrl");
    }
    if p.koreader_sync_strategy.as_ref().is_some_and(|v| *v != now.koreader_sync_strategy) {
        out.push("koreaderSyncStrategy");
    }
    if p.koreader_sync_strategy_backward.as_ref().is_some_and(|v| *v != now.koreader_sync_strategy_backward) {
        out.push("koreaderSyncStrategyBackward");
    }
    if p.koreader_sync_strategy_forward.as_ref().is_some_and(|v| *v != now.koreader_sync_strategy_forward) {
        out.push("koreaderSyncStrategyForward");
    }
    if p.koreader_sync_userkey.as_ref().is_some_and(|v| *v != now.koreader_sync_userkey) {
        out.push("koreaderSyncUserkey");
    }
    if p.koreader_sync_username.as_ref().is_some_and(|v| *v != now.koreader_sync_username) {
        out.push("koreaderSyncUsername");
    }
    if p.local_source_path.as_ref().is_some_and(|v| *v != now.local_source_path) {
        out.push("localSourcePath");
    }
    if p.max_log_file_size.as_ref().is_some_and(|v| *v != now.max_log_file_size) {
        out.push("maxLogFileSize");
    }
    if p.max_log_files.as_ref().is_some_and(|v| *v != now.max_log_files) {
        out.push("maxLogFiles");
    }
    if p.max_log_folder_size.as_ref().is_some_and(|v| *v != now.max_log_folder_size) {
        out.push("maxLogFolderSize");
    }
    if p.max_sources_in_parallel.as_ref().is_some_and(|v| *v != now.max_sources_in_parallel) {
        out.push("maxSourcesInParallel");
    }
    if p.opds_cbz_mimetype.as_ref().is_some_and(|v| *v != now.opds_cbz_mimetype) {
        out.push("opdsCbzMimetype");
    }
    if p.opds_chapter_sort_order.as_ref().is_some_and(|v| *v != now.opds_chapter_sort_order) {
        out.push("opdsChapterSortOrder");
    }
    if p.opds_enable_page_read_progress.as_ref().is_some_and(|v| *v != now.opds_enable_page_read_progress) {
        out.push("opdsEnablePageReadProgress");
    }
    if p.opds_items_per_page.as_ref().is_some_and(|v| *v != now.opds_items_per_page) {
        out.push("opdsItemsPerPage");
    }
    if p.opds_mark_as_read_on_download.as_ref().is_some_and(|v| *v != now.opds_mark_as_read_on_download) {
        out.push("opdsMarkAsReadOnDownload");
    }
    if p.opds_show_only_downloaded_chapters.as_ref().is_some_and(|v| *v != now.opds_show_only_downloaded_chapters) {
        out.push("opdsShowOnlyDownloadedChapters");
    }
    if p.opds_show_only_unread_chapters.as_ref().is_some_and(|v| *v != now.opds_show_only_unread_chapters) {
        out.push("opdsShowOnlyUnreadChapters");
    }
    if p.opds_skip_chapter_metadata_feed.as_ref().is_some_and(|v| *v != now.opds_skip_chapter_metadata_feed) {
        out.push("opdsSkipChapterMetadataFeed");
    }
    if p.opds_use_binary_file_sizes.as_ref().is_some_and(|v| *v != now.opds_use_binary_file_sizes) {
        out.push("opdsUseBinaryFileSizes");
    }
    if p.port.as_ref().is_some_and(|v| *v != now.port) {
        out.push("port");
    }
    if p.serve_conversions.as_ref().is_some_and(|v| !v.is_empty()) {
        out.push("serveConversions");
    }
    if p.socks_proxy_enabled.as_ref().is_some_and(|v| *v != now.socks_proxy_enabled) {
        out.push("socksProxyEnabled");
    }
    if p.socks_proxy_host.as_ref().is_some_and(|v| *v != now.socks_proxy_host) {
        out.push("socksProxyHost");
    }
    if p.socks_proxy_password.as_ref().is_some_and(|v| *v != now.socks_proxy_password) {
        out.push("socksProxyPassword");
    }
    if p.socks_proxy_port.as_ref().is_some_and(|v| *v != now.socks_proxy_port) {
        out.push("socksProxyPort");
    }
    if p.socks_proxy_username.as_ref().is_some_and(|v| *v != now.socks_proxy_username) {
        out.push("socksProxyUsername");
    }
    if p.socks_proxy_version.as_ref().is_some_and(|v| *v != now.socks_proxy_version) {
        out.push("socksProxyVersion");
    }
    if p.sync_data_categories.as_ref().is_some_and(|v| *v != now.sync_data_categories) {
        out.push("syncDataCategories");
    }
    if p.sync_data_chapters.as_ref().is_some_and(|v| *v != now.sync_data_chapters) {
        out.push("syncDataChapters");
    }
    if p.sync_data_history.as_ref().is_some_and(|v| *v != now.sync_data_history) {
        out.push("syncDataHistory");
    }
    if p.sync_data_manga.as_ref().is_some_and(|v| *v != now.sync_data_manga) {
        out.push("syncDataManga");
    }
    if p.sync_data_tracking.as_ref().is_some_and(|v| *v != now.sync_data_tracking) {
        out.push("syncDataTracking");
    }
    if p.sync_interval.as_ref().is_some_and(|v| *v != now.sync_interval) {
        out.push("syncInterval");
    }
    if p.sync_yomi_api_key.as_ref().is_some_and(|v| *v != now.sync_yomi_api_key) {
        out.push("syncYomiApiKey");
    }
    if p.sync_yomi_enabled.as_ref().is_some_and(|v| *v != now.sync_yomi_enabled) {
        out.push("syncYomiEnabled");
    }
    if p.sync_yomi_host.as_ref().is_some_and(|v| *v != now.sync_yomi_host) {
        out.push("syncYomiHost");
    }
    if p.system_tray_enabled.as_ref().is_some_and(|v| *v != now.system_tray_enabled) {
        out.push("systemTrayEnabled");
    }
    if p.update_mangas.as_ref().is_some_and(|v| *v != now.update_mangas) {
        out.push("updateMangas");
    }
    if p.use_hikari_connection_pool.as_ref().is_some_and(|v| *v != now.use_hikari_connection_pool) {
        out.push("useHikariConnectionPool");
    }
    if p.web_ui_channel.as_ref().is_some_and(|v| *v != now.web_ui_channel) {
        out.push("webUIChannel");
    }
    if p.web_ui_flavor.as_ref().is_some_and(|v| *v != now.web_ui_flavor) {
        out.push("webUIFlavor");
    }
    if p.web_ui_interface.as_ref().is_some_and(|v| *v != now.web_ui_interface) {
        out.push("webUIInterface");
    }
    if p.web_ui_update_check_interval.as_ref().is_some_and(|v| *v != now.web_ui_update_check_interval) {
        out.push("webUIUpdateCheckInterval");
    }
    out
}

async fn change(st: &Here, p: PartialSettingsTypeInput) -> Gql<()> {
    let no = unknown(&p, &settings(st).await?);
    if !no.is_empty() {
        return Err(refused(&format!("tankobon has no such setting: {}", no.join(", "))));
    }
    let mut rules = updates::settings(st).await?;
    if let Some(on) = p.exclude_completed {
        rules.skip_completed = on;
    }
    if let Some(on) = p.exclude_not_started {
        rules.skip_not_started = on;
    }
    if let Some(on) = p.exclude_unread_chapters {
        rules.skip_unread = on;
    }
    if let Some(on) = p.auto_download_new_chapters {
        rules.auto_download = on;
    }
    if let Some(on) = p.exclude_entry_with_unread_chapters {
        rules.download_if_caught_up = on;
    }
    if let Some(n) = p.auto_download_new_chapters_limit {
        rules.download_limit = n.clamp(0, 1000) as _;
    }
    if let Some(n) = p.auto_download_ahead_limit {
        rules.download_ahead = n.clamp(0, 20) as _;
    }
    if let Some(h) = p.global_update_interval {
        rules.interval_hours = h.clamp(0.0, 720.0).ceil() as u32;
    }
    let app = State(st.app.clone());
    let _ = updates::set_settings(app.clone(), Json(rules)).await?;
    if let Some(urls) = p.extension_repos {
        own::set_repos(app, Json(own::Repos { urls })).await?;
    }
    Ok(())
}

inputs! {
    SetSettingsInput { settings: PartialSettingsTypeInput }
    ResetSettingsInput {}
}

payloads! {
    SetSettingsPayload { settings: SettingsType }
    ResetSettingsPayload { settings: SettingsType }
}

#[derive(Default)]
pub(super) struct SettingsQuery;

#[Object]
impl SettingsQuery {
    async fn settings(&self, ctx: &Context<'_>) -> Gql<SettingsType> {
        settings(state(ctx)?).await
    }
}

#[derive(Default)]
pub(super) struct SettingsMutation;

#[Object]
impl SettingsMutation {
    async fn set_settings(&self, ctx: &Context<'_>, input: SetSettingsInput) -> Gql<SetSettingsPayload> {
        let st = state(ctx)?;
        change(st, input.settings).await?;
        Ok(SetSettingsPayload { client_mutation_id: input.client_mutation_id, settings: settings(st).await? })
    }

    /// Library updates and automatic downloads as they were at first; the repositories stay.
    async fn reset_settings(&self, ctx: &Context<'_>, input: ResetSettingsInput) -> Gql<ResetSettingsPayload> {
        let st = state(ctx)?;
        with_store(st, |s| s.delete_setting(tankobon_store::UpdateSettings::KEY)).await?;
        Ok(ResetSettingsPayload { client_mutation_id: input.client_mutation_id, settings: settings(st).await? })
    }
}
