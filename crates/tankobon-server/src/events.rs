//! Server-sent events for the web UI (`GET /api/events`): one stream for everything that changes on its own.
//! - `queue`: the download list changed (fetch it again); `progress`: pages of downloading chapters arrived.
//! - `update`: a library update's progress; `update-done`: it ended (its report is at `/api/library/update`).
//! - `prepare`: the running Prepare job's progress; `prepare-jobs`: its queue changed (fetch it again).
//!
//! A client that falls behind gets `queue` and `update`, and fetches both again.

use crate::AppState;
use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use serde_json::Value;
use std::time::Duration;
use tokio::sync::broadcast;

pub struct Events(broadcast::Sender<String>);

impl Default for Events {
    fn default() -> Self {
        Events(broadcast::channel(64).0)
    }
}

impl Events {
    pub(crate) fn listen(&self) -> broadcast::Receiver<String> {
        self.0.subscribe()
    }

    /// Tells every open stream; nobody listening is fine.
    pub fn send(&self, kind: &str, body: &Value) {
        let _ = self.0.send(format!("{kind}\n{body}"));
    }
}

pub async fn stream(State(st): State<AppState>) -> Sse<impl futures_util::Stream<Item = Result<Event, std::convert::Infallible>>> {
    let rx = st.events.listen();
    let stream = futures_util::stream::unfold((rx, Vec::<Event>::new()), |(mut rx, mut pending)| async move {
        if let Some(ev) = pending.pop() {
            return Some((Ok(ev), (rx, pending)));
        }
        let ev = match rx.recv().await {
            Ok(msg) => {
                let (kind, data) = msg.split_once('\n').unwrap_or(("queue", "{}"));
                Event::default().event(kind).data(data)
            }
            Err(broadcast::error::RecvError::Lagged(_)) => {
                pending.push(Event::default().event("update").data("{}"));
                Event::default().event("queue").data("{}")
            }
            Err(broadcast::error::RecvError::Closed) => return None,
        };
        Some((Ok(ev), (rx, pending)))
    });
    Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(20)))
}
