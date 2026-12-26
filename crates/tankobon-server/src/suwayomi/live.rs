//! Suwayomi's subscriptions: what changes on its own, over a WebSocket.

use super::absent::{SyncStatus, WebUiUpdateStatus, web_ui_status};
use super::library::{
    CategoryUpdate, Download, DownloadState, DownloadStatus, DownloaderState, JobsInfo, LibraryUpdateStatus, MangaUpdate, UpdateStatus,
    chapter, download_status, update_status,
};
use super::{Gql, Here, SCHEMA, state};
use async_graphql::http::{ALL_WEBSOCKET_PROTOCOLS, WebSocket as GqlSocket, WebSocketProtocols, WsMessage};
use async_graphql::{Context, Data, Enum, InputObject, SimpleObject, Subscription};
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use futures_util::{SinkExt, Stream, StreamExt, stream};
use tokio::sync::broadcast::{Receiver, error::RecvError};

/// Speaks GraphQL on an open socket until either side closes it.
pub(super) async fn serve(socket: WebSocket, here: Here, protocol: WebSocketProtocols) {
    let (mut out, inp) = socket.split();
    let inp = inp.take_while(|m| std::future::ready(m.is_ok())).filter_map(|m| {
        std::future::ready(match m {
            Ok(Message::Text(t)) => Some(t.as_bytes().to_vec()),
            Ok(Message::Binary(b)) => Some(b.to_vec()),
            _ => None,
        })
    });
    let mut data = Data::default();
    data.insert(here);
    let answers = GqlSocket::new(SCHEMA.clone(), inp, protocol).connection_data(data);
    let mut answers = std::pin::pin!(answers);
    while let Some(m) = answers.next().await {
        let m = match m {
            WsMessage::Text(t) => Message::Text(t.into()),
            WsMessage::Close(code, reason) => Message::Close(Some(CloseFrame { code, reason: reason.into() })),
        };
        if out.send(m).await.is_err() {
            return;
        }
    }
}

pub(super) fn protocol(asked: Option<&str>) -> WebSocketProtocols {
    asked.and_then(|p| p.parse().ok()).unwrap_or(WebSocketProtocols::GraphQLWS)
}

pub(super) const PROTOCOLS: [&str; 2] = ALL_WEBSOCKET_PROTOCOLS;

/// Waits for one of these events (docs/API.md, `/api/events`). False: there will be no more.
async fn heard(rx: &mut Receiver<String>, kinds: &[&str]) -> bool {
    loop {
        match rx.recv().await {
            Ok(m) if kinds.contains(&m.split('\n').next().unwrap_or_default()) => return true,
            Ok(_) => {}
            Err(RecvError::Lagged(_)) => return true,
            Err(RecvError::Closed) => return false,
        }
    }
}

/// Something now, and again whenever one of these events comes.
fn follow<T, F, Fut>(here: Here, kinds: &'static [&'static str], ask: F) -> impl Stream<Item = Gql<T>>
where
    F: Fn(Here) -> Fut + Clone,
    Fut: Future<Output = Gql<T>>,
{
    let rx = here.events.listen();
    stream::unfold((rx, here, ask, true), move |(mut rx, here, ask, first)| async move {
        if !first && !heard(&mut rx, kinds).await {
            return None;
        }
        let v = ask(here.clone()).await;
        Some((v, (rx, here, ask, false)))
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Enum)]
enum DownloadUpdateType {
    Queued,
    Dequeued,
    Paused,
    Stopped,
    Progress,
    Finished,
    Error,
    Position,
}

#[derive(SimpleObject)]
struct DownloadUpdate {
    #[graphql(name = "type")]
    kind: DownloadUpdateType,
    download: Download,
}

/// What changed in the queue since the last one of these; the whole queue in the first.
#[derive(SimpleObject)]
struct DownloadUpdates {
    initial: Option<Vec<Download>>,
    omitted_updates: bool,
    state: DownloaderState,
    updates: Vec<DownloadUpdate>,
}

#[derive(InputObject)]
struct DownloadChangedInput {
    max_updates: Option<i32>,
}

#[derive(InputObject)]
struct LibraryUpdateStatusChangedInput {
    max_updates: Option<i32>,
}

#[derive(SimpleObject)]
struct UpdaterUpdates {
    initial: Option<LibraryUpdateStatus>,
    omitted_updates: bool,
    jobs_info: JobsInfo,
    category_updates: Vec<CategoryUpdate>,
    manga_updates: Vec<MangaUpdate>,
}

/// Cuts a list to what the client takes at once, and says whether something was left out.
fn at_most<T>(list: &mut Vec<T>, max: Option<i32>) -> bool {
    let max = max.and_then(|n| usize::try_from(n).ok()).unwrap_or(usize::MAX);
    let over = list.len() > max;
    list.truncate(max);
    over
}

async fn changes(here: &Here, was: &[Download], now: &[Download]) -> Vec<DownloadUpdate> {
    let mut out = Vec::new();
    for d in now {
        let kind = match was.iter().find(|w| w.chapter == d.chapter) {
            None => DownloadUpdateType::Queued,
            Some(w) if w.state != d.state && d.state == DownloadState::Error => DownloadUpdateType::Error,
            Some(w) if w.state != d.state && d.state == DownloadState::Queued => DownloadUpdateType::Stopped,
            Some(w) if w.state != d.state || w.progress != d.progress => DownloadUpdateType::Progress,
            Some(w) if w.position != d.position => DownloadUpdateType::Position,
            Some(_) => continue,
        };
        out.push(DownloadUpdate { kind, download: d.clone() });
    }
    for w in was.iter().filter(|w| !now.iter().any(|d| d.chapter == w.chapter)) {
        let done = chapter(here, w.chapter).await.is_ok_and(|c| c.row.downloaded);
        let mut download = w.clone();
        if done {
            (download.state, download.progress) = (DownloadState::Finished, 1.0);
        }
        out.push(DownloadUpdate { kind: if done { DownloadUpdateType::Finished } else { DownloadUpdateType::Dequeued }, download });
    }
    out
}

const QUEUE: &[&str] = &["queue", "progress"];
const UPDATE: &[&str] = &["update", "update-done"];

pub(super) struct Subscription;

#[Subscription]
impl Subscription {
    async fn download_changed(&self, ctx: &Context<'_>) -> async_graphql::Result<impl Stream<Item = Gql<DownloadStatus>>> {
        Ok(follow(state(ctx)?.clone(), QUEUE, |here| async move { download_status(&here).await }))
    }

    async fn download_status_changed(
        &self,
        ctx: &Context<'_>,
        input: DownloadChangedInput,
    ) -> async_graphql::Result<impl Stream<Item = Gql<DownloadUpdates>>> {
        let (here, max) = (state(ctx)?.clone(), input.max_updates);
        let rx = here.events.listen();
        Ok(stream::unfold((rx, here, None::<Vec<Download>>), move |(mut rx, here, was)| async move {
            if was.is_some() && !heard(&mut rx, QUEUE).await {
                return None;
            }
            let now = match download_status(&here).await {
                Ok(now) => now,
                Err(e) => return Some((Err(e), (rx, here, was))),
            };
            let mut updates = match &was {
                Some(was) => changes(&here, was, &now.queue).await,
                None => Vec::new(),
            };
            let omitted_updates = at_most(&mut updates, max);
            let initial = was.is_none().then(|| now.queue.clone());
            Some((Ok(DownloadUpdates { initial, omitted_updates, state: now.state, updates }), (rx, here, Some(now.queue))))
        }))
    }

    async fn update_status_changed(&self, ctx: &Context<'_>) -> async_graphql::Result<impl Stream<Item = Gql<UpdateStatus>>> {
        Ok(follow(state(ctx)?.clone(), UPDATE, |here| async move { Ok(UpdateStatus(update_status(&here).await?)) }))
    }

    async fn library_update_status_changed(
        &self,
        ctx: &Context<'_>,
        input: LibraryUpdateStatusChangedInput,
    ) -> async_graphql::Result<impl Stream<Item = Gql<UpdaterUpdates>>> {
        let (here, max) = (state(ctx)?.clone(), input.max_updates);
        let rx = here.events.listen();
        Ok(stream::unfold((rx, here, true), move |(mut rx, here, first)| async move {
            if !first && !heard(&mut rx, UPDATE).await {
                return None;
            }
            let one = update_status(&here).await.map(|now| {
                let mut manga_updates = now.manga_updates.clone();
                UpdaterUpdates {
                    initial: first.then(|| now.clone()),
                    omitted_updates: at_most(&mut manga_updates, max),
                    jobs_info: now.jobs_info,
                    category_updates: now.category_updates,
                    manga_updates,
                }
            });
            Some((one, (rx, here, false)))
        }))
    }

    #[graphql(name = "webUIUpdateStatusChange")]
    async fn web_ui_update_status_change(&self) -> impl Stream<Item = WebUiUpdateStatus> {
        stream::once(async { web_ui_status() }).chain(stream::pending())
    }

    /// Never says anything: there is no sync.
    async fn sync_status_changed(&self) -> impl Stream<Item = SyncStatus> {
        stream::pending()
    }
}
