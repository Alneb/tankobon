//! Delete after read (server side). Finishing a chapter in the reader picks the downloaded chapter that is now deletable
//! (`Store::delete_after_read_target`), but it is deleted only once its series has been left alone for
//! [`QUIET`]: the reader may still show it (its last page, the page between chapters) or go back to it. Reading the
//! chapter again keeps it. Marking chapters read by hand deletes at once when the settings say so.

use crate::api::{ApiResult, now, with_store};
use crate::{AppState, downloads, updates};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// How long a series must go unread before its finished chapters are deleted ("the reader is closed").
pub const QUIET: i64 = 300;

/// Chapters waiting to be deleted: chapter → its series.
#[derive(Default)]
pub struct Cleanup {
    pending: Mutex<HashMap<i64, i64>>,
    /// Series → when it was last read.
    active: Mutex<HashMap<i64, i64>>,
}

impl Cleanup {
    fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The pending chapters whose series has been quiet since `now - QUIET`; they leave the list.
    fn due(&self, now: i64) -> Vec<i64> {
        let active = Self::lock(&self.active);
        let mut pending = Self::lock(&self.pending);
        let due: Vec<i64> = pending.iter().filter(|(_, s)| active.get(s).is_none_or(|&t| now - t >= QUIET)).map(|(&c, _)| c).collect();
        for c in &due {
            pending.remove(c);
        }
        due
    }
}

/// The reader saved progress in `chapter`. `finished`: it reached the last page.
pub(crate) async fn on_progress(st: &AppState, chapter: i64, finished: bool) -> ApiResult<()> {
    let at = now();
    // Reading a chapter again keeps it.
    let waiting = {
        let mut pending = Cleanup::lock(&st.cleanup.pending);
        pending.remove(&chapter);
        !pending.is_empty()
    };
    let rules = updates::settings(st).await?;
    let behind = rules.delete_after_read.filter(|_| finished);
    if !waiting && behind.is_none() {
        return Ok(());
    }
    // Any reading in a series keeps its finished chapters waiting.
    if let Some(series) = with_store(st, move |s| s.chapter_series(chapter)).await? {
        Cleanup::lock(&st.cleanup.active).insert(series, at);
    }
    let Some(behind) = behind else { return Ok(()) };
    let exclude = rules.delete_exclude;
    if let Some((series, id)) = with_store(st, move |s| s.delete_after_read_target(chapter, behind, &exclude)).await? {
        Cleanup::lock(&st.cleanup.active).insert(series, at);
        Cleanup::lock(&st.cleanup.pending).insert(id, series);
    }
    Ok(())
}

/// Chapters were marked read by hand: deletes their downloads when the settings say so. Answers how many.
pub(crate) async fn on_marked_read(st: &AppState, chapters: Vec<i64>) -> ApiResult<usize> {
    let rules = updates::settings(st).await?;
    if !rules.delete_on_mark_read || rules.delete_after_read.is_none() {
        return Ok(0);
    }
    let exclude = rules.delete_exclude;
    let ids = with_store(st, move |s| s.deletable(&chapters, &exclude)).await?;
    if ids.is_empty() {
        return Ok(0);
    }
    downloads::remove_files(st, ids).await
}

/// Deletes pending chapters once their series is quiet, for as long as the server runs.
pub fn start(st: AppState) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            if let Err(e) = sweep(&st, now()).await {
                eprintln!("delete after read: {}", e.1);
            }
        }
    });
}

/// Deletes what is due at `now`, checking the rules again (the chapter may have been bookmarked meanwhile).
pub(crate) async fn sweep(st: &AppState, now: i64) -> ApiResult<usize> {
    let due = st.cleanup.due(now);
    if due.is_empty() {
        return Ok(0);
    }
    let rules = updates::settings(st).await?;
    if rules.delete_after_read.is_none() {
        return Ok(0);
    }
    let exclude = rules.delete_exclude;
    let ids = with_store(st, move |s| s.deletable(&due, &exclude)).await?;
    if ids.is_empty() {
        return Ok(0);
    }
    downloads::remove_files(st, ids).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_the_series_to_go_quiet() {
        let c = Cleanup::default();
        Cleanup::lock(&c.pending).insert(10, 1);
        Cleanup::lock(&c.pending).insert(20, 2);
        Cleanup::lock(&c.active).insert(1, 1000);
        Cleanup::lock(&c.active).insert(2, 1200);
        assert!(c.due(1000 + QUIET - 1).is_empty());
        assert_eq!(c.due(1000 + QUIET), vec![10]);
        assert!(c.due(1000 + QUIET).is_empty());
        assert_eq!(c.due(1200 + QUIET), vec![20]);
    }
}
