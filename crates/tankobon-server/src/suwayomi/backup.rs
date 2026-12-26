//! Backups in Mihon's format, and the images kept aside.

use super::{Gql, LongString, inputs, payloads, refused, state};
use crate::AppState;
use crate::api::{ApiError, ApiResult, now, with_store};
use crate::sources::internal;
use async_graphql::{Context, Enum, InputObject, Object, SimpleObject, Upload};
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use tankobon_import::Backup;
use tankobon_store::{ImportReport, LOCAL};

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
enum BackupRestoreState {
    Idle,
    Success,
    Failure,
    RestoringCategories,
    RestoringManga,
    RestoringMeta,
    RestoringSettings,
}

#[derive(SimpleObject)]
struct BackupRestoreStatus {
    state: BackupRestoreState,
    total_manga: i64,
    manga_progress: i64,
}

/// A restore is over when it is answered, so its id says how it went: `done-<series>`.
fn restored(id: &str) -> Option<BackupRestoreStatus> {
    let n = id.strip_prefix("done-")?.parse().ok()?;
    Some(BackupRestoreStatus { state: BackupRestoreState::Success, total_manga: n, manga_progress: n })
}

#[derive(SimpleObject)]
struct ValidateBackupSource {
    id: LongString,
    name: String,
}

#[derive(SimpleObject)]
struct ValidateBackupTracker {
    name: String,
}

#[derive(SimpleObject)]
struct ValidateBackupResult {
    missing_sources: Vec<ValidateBackupSource>,
    missing_trackers: Vec<ValidateBackupTracker>,
}

#[derive(InputObject)]
struct ValidateBackupInput {
    backup: Upload,
}

#[derive(InputObject, Default)]
struct PartialBackupFlagsInput {
    include_manga: Option<bool>,
    include_categories: Option<bool>,
    include_chapters: Option<bool>,
    include_history: Option<bool>,
    include_tracking: Option<bool>,
    include_client_data: Option<bool>,
    include_server_settings: Option<bool>,
}

inputs! {
    #[derive(Default)]
    CreateBackupInput {
        flags: Option<PartialBackupFlagsInput>,
        include_categories: Option<bool>,
        include_chapters: Option<bool>,
        include_history: Option<bool>,
        include_tracking: Option<bool>,
        include_client_data: Option<bool>,
        include_server_settings: Option<bool>,
    }
    RestoreBackupInput { backup: Upload, flags: Option<PartialBackupFlagsInput> }
    ClearCachedImagesInput { cached_pages: Option<bool>, cached_thumbnails: Option<bool>, downloaded_thumbnails: Option<bool> }
}

payloads! {
    CreateBackupPayload { url: String }
    RestoreBackupPayload { id: String, status: Option<BackupRestoreStatus> }
    ClearCachedImagesPayload { cached_pages: Option<bool>, cached_thumbnails: Option<bool>, downloaded_thumbnails: Option<bool> }
}

/// What goes into a backup besides the series.
#[derive(Clone, Copy, Deserialize)]
pub(super) struct Parts {
    #[serde(default = "yes")]
    categories: bool,
    #[serde(default = "yes")]
    chapters: bool,
    #[serde(default = "yes")]
    history: bool,
}

fn yes() -> bool {
    true
}

impl Parts {
    fn leave_out(self, b: &mut Backup) {
        if !self.categories {
            b.categories.clear();
        }
        for s in &mut b.series {
            if !self.categories {
                s.categories.clear();
            }
            if !self.chapters {
                s.chapters.clear();
            }
            if !self.history {
                for c in &mut s.chapters {
                    (c.last_read_at, c.read_seconds) = (None, 0);
                }
            }
        }
    }
}

/// `GET /api/v1/backup/export/file`: the library as a `.tachibk`, made as it is asked for.
pub(super) async fn export(State(st): State<AppState>, Query(parts): Query<Parts>) -> ApiResult<Response> {
    let (categories, series, sources) = with_store(&st, |s| {
        let (categories, series) = s.export()?;
        Ok((categories, series, s.sources()?))
    })
    .await?;
    let mut b = Backup { categories, series, sources: sources.into_iter().map(|s| (s.id, s.name)).collect() };
    b.sources.insert(LOCAL, "Local source".into());
    parts.leave_out(&mut b);
    let bytes = tokio::task::spawn_blocking(move || tankobon_import::write(&b)).await.map_err(internal)?.map_err(internal)?;
    let name = format!("attachment; filename=\"tankobon-{}.tachibk\"", now());
    Ok(([(header::CONTENT_TYPE, "application/octet-stream".to_owned()), (header::CONTENT_DISPOSITION, name)], bytes).into_response())
}

/// Brings a backup in; everything is merged and nothing taken away.
async fn restore(st: &AppState, bytes: Vec<u8>, parts: Parts) -> ApiResult<ImportReport> {
    let mut b = read(bytes).await?;
    parts.leave_out(&mut b);
    with_store(st, move |s| s.import(&b.categories, &b.series, now(), false)).await
}

async fn read(bytes: Vec<u8>) -> ApiResult<Backup> {
    let read = tokio::task::spawn_blocking(move || tankobon_import::read(&bytes)).await.map_err(internal)?;
    read.map_err(|e| ApiError(StatusCode::UNPROCESSABLE_ENTITY, e.to_string()))
}

#[derive(Default)]
pub(super) struct BackupQuery;

#[Object]
impl BackupQuery {
    async fn restore_status(&self, id: String) -> Option<BackupRestoreStatus> {
        restored(&id)
    }

    async fn validate_backup(&self, ctx: &Context<'_>, input: ValidateBackupInput) -> Gql<ValidateBackupResult> {
        let b = read(input.backup.value(ctx)?.content.to_vec()).await?;
        let have = with_store(state(ctx)?, |s| s.sources()).await?;
        let used: std::collections::BTreeSet<i64> = b.series.iter().map(|s| s.source).filter(|&s| s != LOCAL).collect();
        let missing = used.into_iter().filter(|id| !have.iter().any(|s| s.id == *id));
        let named =
            |id: i64| ValidateBackupSource { id: LongString(id), name: b.sources.get(&id).cloned().unwrap_or_else(|| id.to_string()) };
        Ok(ValidateBackupResult { missing_sources: missing.map(named).collect(), missing_trackers: Vec::new() })
    }
}

#[derive(Default)]
pub(super) struct BackupMutation;

#[Object]
impl BackupMutation {
    /// The address to download the backup from.
    async fn create_backup(&self, input: Option<CreateBackupInput>) -> CreateBackupPayload {
        let i = input.unwrap_or_default();
        let f = i.flags.unwrap_or_default();
        let on = |new: Option<bool>, old: Option<bool>| new.or(old).unwrap_or(true);
        CreateBackupPayload {
            client_mutation_id: i.client_mutation_id,
            url: format!(
                "/api/v1/backup/export/file?categories={}&chapters={}&history={}",
                on(f.include_categories, i.include_categories),
                on(f.include_chapters, i.include_chapters),
                on(f.include_history, i.include_history)
            ),
        }
    }

    async fn restore_backup(&self, ctx: &Context<'_>, input: RestoreBackupInput) -> Gql<RestoreBackupPayload> {
        let f = input.flags.unwrap_or_default();
        if f.include_manga == Some(false) {
            return Err(refused("Only series can be restored here, with their chapters and categories."));
        }
        let parts = Parts {
            categories: f.include_categories.unwrap_or(true),
            chapters: f.include_chapters.unwrap_or(true),
            history: f.include_history.unwrap_or(true),
        };
        let bytes = input.backup.value(ctx)?.content.to_vec();
        let rep = restore(state(ctx)?, bytes, parts).await?;
        let id = format!("done-{}", rep.series);
        Ok(RestoreBackupPayload { client_mutation_id: input.client_mutation_id, status: restored(&id), id })
    }

    async fn clear_cached_images(&self, ctx: &Context<'_>, input: ClearCachedImagesInput) -> Gql<ClearCachedImagesPayload> {
        let st = state(ctx)?.app.clone();
        let (pages, thumbs) = (input.cached_pages == Some(true), input.cached_thumbnails == Some(true));
        let clear = move || {
            if pages {
                st.decoded.clear();
                st.online.clear();
            }
            if thumbs {
                st.covers.clear();
                st.thumbs.clear();
            }
        };
        tokio::task::spawn_blocking(clear).await?;
        Ok(ClearCachedImagesPayload {
            client_mutation_id: input.client_mutation_id,
            cached_pages: input.cached_pages,
            cached_thumbnails: input.cached_thumbnails,
            // A cover in a series' folder is part of the library.
            downloaded_thumbnails: input.downloaded_thumbnails.map(|_| false),
        })
    }
}
