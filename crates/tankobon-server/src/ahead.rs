//! Download ahead (server side): once a quarter of a downloaded chapter is read, the next few unread chapters of its
//! series are queued (`Store::download_ahead_pick` has the rules). It happens once per chapter opened, so a download
//! the owner takes out of the queue is not put back by the next page turn.

use crate::api::{ApiResult, now, with_store};
use crate::{AppState, updates};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

/// Series → the chapter whose reading last queued downloads.
#[derive(Default)]
pub struct Ahead(Mutex<HashMap<i64, i64>>);

impl Ahead {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<i64, i64>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The reader saved progress in `chapter`. Answers how many chapters were queued.
pub(crate) async fn on_progress(st: &AppState, chapter: i64, page: i64, finished: bool) -> ApiResult<usize> {
    let count = updates::settings(st).await?.download_ahead as usize;
    if count == 0 {
        return Ok(0);
    }
    let Some(series) = with_store(st, move |s| s.chapter_series(chapter)).await? else { return Ok(0) };
    if st.ahead.lock().get(&series) == Some(&chapter) {
        return Ok(0);
    }
    let queued = with_store(st, move |s| {
        let Some(pick) = s.download_ahead_pick(chapter, page, finished, count)? else { return Ok(None) };
        s.enqueue(&pick, now()).map(Some)
    })
    .await?;
    let Some(n) = queued else { return Ok(0) };
    st.ahead.lock().insert(series, chapter);
    if n > 0 {
        st.downloads.changed();
    }
    Ok(n)
}
