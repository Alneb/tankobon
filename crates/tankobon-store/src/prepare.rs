//! Prepare's queue (docs/PREPARE.md) and the chapter titles it has learnt. What is running right now (progress) lives in
//! the server's memory.

use crate::{Store, StoreError};
use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PrepareState {
    Queued,
    Running,
    /// Stopped with its finished work kept.
    Paused,
    Done,
    Failed,
}

impl PrepareState {
    fn as_str(self) -> &'static str {
        match self {
            PrepareState::Queued => "queued",
            PrepareState::Running => "running",
            PrepareState::Paused => "paused",
            PrepareState::Done => "done",
            PrepareState::Failed => "failed",
        }
    }

    fn read(r: &Row<'_>, i: usize) -> rusqlite::Result<Self> {
        Ok(match r.get_ref(i)?.as_str()? {
            "queued" => PrepareState::Queued,
            "running" => PrepareState::Running,
            "paused" => PrepareState::Paused,
            "done" => PrepareState::Done,
            _ => PrepareState::Failed,
        })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct PrepareJob {
    pub id: i64,
    /// Under the raw folder.
    pub path: String,
    pub series: String,
    /// JSON, as the crate that runs jobs wrote it.
    #[serde(skip)]
    pub options: String,
    pub state: PrepareState,
    /// Chapters already in the library are made again.
    pub again: bool,
    /// What it did (JSON) when done, why it stopped when failed.
    pub result: Option<String>,
    pub created_at: i64,
}

const COLUMNS: &str = "id, path, series, options, state, again, result, created_at";

fn job(r: &Row<'_>) -> rusqlite::Result<PrepareJob> {
    Ok(PrepareJob {
        id: r.get(0)?,
        path: r.get(1)?,
        series: r.get(2)?,
        options: r.get(3)?,
        state: PrepareState::read(r, 4)?,
        again: r.get(5)?,
        result: r.get(6)?,
        created_at: r.get(7)?,
    })
}

/// A series' name as titles are remembered by: letters and digits only.
fn series_key(series: &str) -> String {
    series.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

impl Store {
    /// Newest first.
    pub fn prepare_jobs(&self) -> Result<Vec<PrepareJob>, StoreError> {
        let mut q = self.conn.prepare_cached(&format!("SELECT {COLUMNS} FROM prepare_jobs ORDER BY id DESC"))?;
        Ok(q.query_map([], job)?.collect::<Result<_, _>>()?)
    }

    pub fn prepare_job(&self, id: i64) -> Result<Option<PrepareJob>, StoreError> {
        Ok(self.conn.query_row(&format!("SELECT {COLUMNS} FROM prepare_jobs WHERE id = ?1"), [id], job).optional()?)
    }

    pub fn add_prepare_job(&self, path: &str, series: &str, options: &str, now: i64) -> Result<i64, StoreError> {
        let waiting = "SELECT 1 FROM prepare_jobs WHERE path = ?1 AND state IN ('queued', 'running')";
        if self.conn.query_row(waiting, [path], |_| Ok(())).optional()?.is_some() {
            return Err(StoreError::Invalid("this folder is already in the queue".into()));
        }
        self.conn.execute(
            "INSERT INTO prepare_jobs (path, series, options, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![path, series, options, now],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Takes the oldest waiting job and marks it running.
    pub fn next_prepare_job(&self) -> Result<Option<PrepareJob>, StoreError> {
        let take = format!(
            "UPDATE prepare_jobs SET state = 'running', result = NULL
             WHERE id = (SELECT id FROM prepare_jobs WHERE state = 'queued' ORDER BY id LIMIT 1) RETURNING {COLUMNS}"
        );
        Ok(self.conn.query_row(&take, [], job).optional()?)
    }

    pub fn end_prepare_job(&self, id: i64, state: PrepareState, result: Option<&str>) -> Result<(), StoreError> {
        self.conn.execute("UPDATE prepare_jobs SET state = ?2, result = ?3 WHERE id = ?1", params![id, state.as_str(), result])?;
        Ok(())
    }

    /// Puts a stopped job back in the queue (`again`: from scratch). `false` when it is not there or already waiting.
    pub fn requeue_prepare_job(&self, id: i64, again: bool) -> Result<bool, StoreError> {
        // Resuming a job that was started from scratch goes on from scratch.
        let sql = "UPDATE prepare_jobs SET state = 'queued', again = ?2 OR (again AND state <> 'done'), result = NULL
                   WHERE id = ?1 AND state IN ('paused', 'done', 'failed')";
        Ok(self.conn.execute(sql, params![id, again])? > 0)
    }

    /// Keeps a waiting job from starting. `false` when it was not waiting.
    pub fn hold_prepare_job(&self, id: i64) -> Result<bool, StoreError> {
        Ok(self.conn.execute("UPDATE prepare_jobs SET state = 'paused' WHERE id = ?1 AND state = 'queued'", [id])? > 0)
    }

    pub fn delete_prepare_job(&self, id: i64) -> Result<bool, StoreError> {
        Ok(self.conn.execute("DELETE FROM prepare_jobs WHERE id = ?1", [id])? > 0)
    }

    /// At start-up: what was running when the server went down waits for its owner.
    pub fn pause_interrupted_prepare_jobs(&self) -> Result<usize, StoreError> {
        Ok(self.conn.execute("UPDATE prepare_jobs SET state = 'paused' WHERE state = 'running'", [])?)
    }

    pub fn chapter_titles(&self, series: &str) -> Result<BTreeMap<String, String>, StoreError> {
        let mut q = self.conn.prepare_cached("SELECT num, title FROM chapter_titles WHERE series = ?1")?;
        Ok(q.query_map([series_key(series)], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?)
    }

    /// Remembers titles; a new one replaces the old.
    pub fn remember_titles(&mut self, series: &str, titles: &BTreeMap<String, String>) -> Result<(), StoreError> {
        let key = series_key(series);
        if key.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        for (num, title) in titles {
            tx.prepare_cached("INSERT INTO chapter_titles (series, num, title) VALUES (?1, ?2, ?3) ON CONFLICT DO UPDATE SET title = ?3")?
                .execute([&key, num, title])?;
        }
        Ok(tx.commit()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jobs_run_in_order_and_can_be_stopped_and_resumed() {
        let s = Store::memory().expect("store");
        let a = s.add_prepare_job("Rain", "Rain", "{}", 1).expect("a");
        let b = s.add_prepare_job("Snow", "Snow", "{}", 2).expect("b");
        assert!(matches!(s.add_prepare_job("Rain", "Rain", "{}", 3), Err(StoreError::Invalid(_))));
        assert_eq!(s.next_prepare_job().expect("next").expect("job").id, a);
        assert!(!s.hold_prepare_job(a).expect("a running job is stopped by the server"));
        assert!(s.hold_prepare_job(b).expect("hold"));
        assert!(s.next_prepare_job().expect("next").is_none());
        assert_eq!(s.pause_interrupted_prepare_jobs().expect("boot"), 1);
        assert!(s.requeue_prepare_job(a, true).expect("restart"));
        assert!(!s.requeue_prepare_job(a, false).expect("it already waits"));
        // Paused while starting over, then resumed: still from scratch. Resumed after it was done: not.
        s.next_prepare_job().expect("next");
        s.end_prepare_job(a, PrepareState::Paused, None).expect("pause");
        s.requeue_prepare_job(a, false).expect("resume");
        assert!(s.next_prepare_job().expect("next").expect("job").again);
        s.end_prepare_job(a, PrepareState::Done, Some("{}")).expect("done");
        s.requeue_prepare_job(a, false).expect("resume");
        assert!(!s.prepare_job(a).expect("read").expect("job").again);
        assert!(s.delete_prepare_job(a).expect("delete"));
        assert_eq!(s.prepare_jobs().expect("list").len(), 1);
    }

    #[test]
    fn titles_are_remembered_by_series_name() {
        let mut s = Store::memory().expect("store");
        let t = |v: &str| BTreeMap::from([("1".to_owned(), v.to_owned())]);
        s.remember_titles("20th Century Boys", &t("Friend")).expect("remember");
        s.remember_titles("20th century-boys", &t("Friends")).expect("remember");
        assert_eq!(s.chapter_titles("20TH Century Boys").expect("read"), t("Friends"));
        assert!(s.chapter_titles("Other").expect("read").is_empty());
    }
}
