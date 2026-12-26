//! The download queue, and downloaded chapters of online series. The queue is a table with positions (Suwayomi keeps
//! an unordered set in a prefs file and loses the order on a restart): oldest chapters first within a series, and
//! the owner can move a chapter or a whole series to the top or the bottom. What is downloading right now and how
//! far it got lives in the server's memory; after a restart those chapters are simply queued again.
//!
//! A downloaded chapter is a CBZ in its series' folder (`series.dir` + `chapters.file`), as for the library
//! folder's own series, so reading it never asks the source. [`Store::sync_downloaded`] rebuilds all of it from the
//! folders' `series.json`.

use crate::{Store, StoreError};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use std::collections::BTreeMap;
use tankobon_files::ScannedSeries;

#[derive(Debug, Serialize)]
pub struct QueueItem {
    pub chapter_id: i64,
    pub series_id: i64,
    pub series_title: String,
    pub chapter_name: String,
    #[serde(serialize_with = "crate::extensions::as_string")]
    pub source: i64,
    pub position: i64,
    /// queued or error (what is downloading at the moment the server knows).
    pub state: String,
    pub error: Option<String>,
    pub attempts: i64,
}

/// Everything a download needs to know about one chapter and its series.
#[derive(Clone, Debug)]
pub struct DownloadJob {
    pub chapter_id: i64,
    pub series_id: i64,
    pub source: i64,
    pub source_name: String,
    pub lang: String,
    pub series_url: String,
    pub series_title: String,
    pub author: Option<String>,
    pub artist: Option<String>,
    pub description: Option<String>,
    pub genres: String,
    pub status: String,
    /// The series' folder, once a chapter of it was downloaded.
    pub dir: Option<String>,
    pub chapter_url: String,
    pub chapter_name: String,
    pub number: Option<f64>,
    pub volume: Option<f64>,
    pub scanlator: Option<String>,
    pub uploaded_at: Option<i64>,
}

/// A downloaded chapter's file, to delete.
#[derive(Debug)]
pub struct DownloadedFile {
    pub chapter_id: i64,
    pub series_id: i64,
    pub dir: String,
    pub file: String,
}

/// Which chapters of a series to queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    All,
    Unread,
}

const QUEUE: &str = "SELECT d.chapter_id, s.id, s.title, c.name, s.source, d.position, d.state, d.error, d.attempts
     FROM downloads d JOIN chapters c ON c.id = d.chapter_id JOIN series s ON s.id = c.series_id";

impl Store {
    /// Queues chapters of online series that are not downloaded yet (others are skipped), oldest first within each
    /// series, after what is queued already. A chapter that failed is queued again at its place. Answers how many
    /// were queued.
    pub fn enqueue(&mut self, chapters: &[i64], now: i64) -> Result<usize, StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute("CREATE TEMP TABLE IF NOT EXISTS wanted (id INTEGER PRIMARY KEY)", [])?;
        tx.execute("DELETE FROM temp.wanted", [])?;
        for id in chapters {
            tx.execute("INSERT OR IGNORE INTO temp.wanted (id) VALUES (?1)", [id])?;
        }
        let retried = tx.execute(
            "UPDATE downloads SET state = 'queued', error = NULL, attempts = 0 WHERE state = 'error' AND chapter_id IN (SELECT id FROM temp.wanted)",
            [],
        )?;
        let added = tx.execute(
            "INSERT INTO downloads (chapter_id, position, added_at)
             SELECT c.id,
                    (SELECT COALESCE(MAX(position), 0) FROM downloads) + ROW_NUMBER() OVER (ORDER BY s.id, c.source_order, c.id),
                    ?1
             FROM chapters c JOIN series s ON s.id = c.series_id
             WHERE c.id IN (SELECT id FROM temp.wanted) AND s.source != 0 AND c.file IS NULL
               AND c.id NOT IN (SELECT chapter_id FROM downloads)",
            [now],
        )?;
        tx.execute("DELETE FROM temp.wanted", [])?;
        tx.commit()?;
        Ok(retried + added)
    }

    /// Queues a series' chapters (all, or the unread ones) that are not downloaded.
    pub fn enqueue_series(&mut self, series_id: i64, which: Which, now: i64) -> Result<usize, StoreError> {
        let ids: Vec<i64> = {
            let mut st = self.conn.prepare("SELECT id FROM chapters WHERE series_id = ?1 AND file IS NULL AND (?2 OR read = 0)")?;
            st.query_map(params![series_id, which == Which::All], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        self.enqueue(&ids, now)
    }

    pub fn queue(&self) -> Result<Vec<QueueItem>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("{QUEUE} ORDER BY d.position"))?;
        let rows = st.query_map([], |r| {
            Ok(QueueItem {
                chapter_id: r.get(0)?,
                series_id: r.get(1)?,
                series_title: r.get(2)?,
                chapter_name: r.get(3)?,
                source: r.get(4)?,
                position: r.get(5)?,
                state: r.get(6)?,
                error: r.get(7)?,
                attempts: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The first queued chapter of every source (chapters of one source download one after another; sources run side
    /// by side), in queue order.
    pub fn queue_heads(&self) -> Result<Vec<(i64, i64)>, StoreError> {
        let mut st = self.conn.prepare_cached(
            "SELECT chapter_id, source FROM (
                 SELECT d.chapter_id, s.source, d.position,
                        ROW_NUMBER() OVER (PARTITION BY s.source ORDER BY d.position) AS k
                 FROM downloads d JOIN chapters c ON c.id = d.chapter_id JOIN series s ON s.id = c.series_id
                 WHERE d.state = 'queued')
             WHERE k = 1 ORDER BY position",
        )?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn download_job(&self, chapter_id: i64) -> Result<Option<DownloadJob>, StoreError> {
        Ok(self
            .conn
            .query_row(
                "SELECT c.id, s.id, s.source, COALESCE(src.name, ''), COALESCE(src.lang, ''), s.url, s.title, s.author, s.artist,
                        s.description, s.genres, s.status, s.dir, c.url, c.name, c.number, c.volume, c.scanlator, c.uploaded_at
                 FROM chapters c JOIN series s ON s.id = c.series_id LEFT JOIN sources src ON src.id = s.source
                 WHERE c.id = ?1 AND s.source != 0",
                [chapter_id],
                |r| {
                    Ok(DownloadJob {
                        chapter_id: r.get(0)?,
                        series_id: r.get(1)?,
                        source: r.get(2)?,
                        source_name: r.get(3)?,
                        lang: r.get(4)?,
                        series_url: r.get(5)?,
                        series_title: r.get(6)?,
                        author: r.get(7)?,
                        artist: r.get(8)?,
                        description: r.get(9)?,
                        genres: r.get(10)?,
                        status: r.get(11)?,
                        dir: r.get(12)?,
                        chapter_url: r.get(13)?,
                        chapter_name: r.get(14)?,
                        number: r.get(15)?,
                        volume: r.get(16)?,
                        scanlator: r.get(17)?,
                        uploaded_at: r.get(18)?,
                    })
                },
            )
            .optional()?)
    }

    /// A download failed for good (after its retries): it stays in the queue, marked, until retried or removed.
    pub fn download_failed(&self, chapter_id: i64, error: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE downloads SET state = 'error', error = ?2, attempts = attempts + 1 WHERE chapter_id = ?1",
            params![chapter_id, error],
        )?;
        Ok(())
    }

    /// A chapter is in its series' folder now: the series has that folder, the chapter its file, and it leaves the
    /// queue.
    pub fn download_done(&mut self, chapter_id: i64, dir: &str, file: &str, pages: usize) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE series SET dir = ?2 WHERE id = (SELECT series_id FROM chapters WHERE id = ?1)", params![chapter_id, dir])?;
        tx.execute("UPDATE chapters SET file = ?2, page_count = ?3 WHERE id = ?1", params![chapter_id, file, pages as i64])?;
        tx.execute("DELETE FROM downloads WHERE chapter_id = ?1", [chapter_id])?;
        tx.commit()?;
        Ok(())
    }

    /// Takes chapters out of the queue (none: every chapter that failed). Answers how many.
    pub fn dequeue(&self, chapters: Option<&[i64]>) -> Result<usize, StoreError> {
        Ok(match chapters {
            Some(ids) => {
                let mut n = 0;
                for id in ids {
                    n += self.conn.execute("DELETE FROM downloads WHERE chapter_id = ?1", [id])?;
                }
                n
            }
            None => self.conn.execute("DELETE FROM downloads WHERE state = 'error'", [])?,
        })
    }

    /// Moves a queued chapter, or every queued chapter of its series (keeping their order), to the top or the
    /// bottom of the queue.
    pub fn move_download(&mut self, chapter_id: i64, whole_series: bool, top: bool) -> Result<bool, StoreError> {
        let tx = self.conn.transaction()?;
        let series: Option<i64> = tx
            .query_row(
                "SELECT c.series_id FROM downloads d JOIN chapters c ON c.id = d.chapter_id WHERE d.chapter_id = ?1",
                [chapter_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(series) = series else { return Ok(false) };
        let (lo, hi): (i64, i64) =
            tx.query_row("SELECT COALESCE(MIN(position), 0), COALESCE(MAX(position), 0) FROM downloads", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        let ids: Vec<i64> = {
            let mut st = tx.prepare(
                "SELECT d.chapter_id FROM downloads d JOIN chapters c ON c.id = d.chapter_id
                 WHERE (?2 AND c.series_id = ?3) OR d.chapter_id = ?1 ORDER BY d.position",
            )?;
            st.query_map(params![chapter_id, whole_series, series], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        let n = ids.len() as i64;
        let start = if top { lo - n } else { hi + 1 };
        for (i, id) in ids.iter().enumerate() {
            tx.execute("UPDATE downloads SET position = ?2 WHERE chapter_id = ?1", params![id, start + i as i64])?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// Moves a queued chapter to a place in the queue, counted from 0 (past the end is the end).
    pub fn place_download(&mut self, chapter_id: i64, to: usize) -> Result<bool, StoreError> {
        let tx = self.conn.transaction()?;
        let mut ids: Vec<i64> = {
            let mut st = tx.prepare("SELECT chapter_id FROM downloads ORDER BY position")?;
            st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        let Some(from) = ids.iter().position(|&i| i == chapter_id) else { return Ok(false) };
        ids.remove(from);
        ids.insert(to.min(ids.len()), chapter_id);
        for (i, id) in ids.iter().enumerate() {
            tx.execute("UPDATE downloads SET position = ?2 WHERE chapter_id = ?1", params![id, i as i64 + 1])?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// The files of downloaded chapters of online series among `chapters` (the library folder's own are not deleted
    /// from here).
    pub fn downloaded_files(&self, chapters: &[i64]) -> Result<Vec<DownloadedFile>, StoreError> {
        let mut st = self.conn.prepare_cached(
            "SELECT c.id, s.id, s.dir, c.file FROM chapters c JOIN series s ON s.id = c.series_id
             WHERE c.id = ?1 AND s.source != 0 AND s.dir IS NOT NULL AND c.file IS NOT NULL",
        )?;
        let mut out = Vec::new();
        for id in chapters {
            if let Some(f) = st
                .query_row([id], |r| Ok(DownloadedFile { chapter_id: r.get(0)?, series_id: r.get(1)?, dir: r.get(2)?, file: r.get(3)? }))
                .optional()?
            {
                out.push(f);
            }
        }
        Ok(out)
    }

    /// The chapters' files were deleted: they are online chapters again.
    pub fn forget_files(&self, chapters: &[i64]) -> Result<(), StoreError> {
        for id in chapters {
            self.conn.execute(
                "UPDATE chapters SET file = NULL WHERE id = ?1 AND series_id IN (SELECT id FROM series WHERE source != 0)",
                [id],
            )?;
        }
        Ok(())
    }

    /// File name → chapter address for a series' downloaded chapters (its `series.json` keeps this).
    pub fn downloaded_map(&self, series_id: i64) -> Result<BTreeMap<String, String>, StoreError> {
        let mut st = self.conn.prepare_cached("SELECT file, url FROM chapters WHERE series_id = ?1 AND file IS NOT NULL")?;
        let rows = st.query_map([series_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Brings downloaded chapters in line with the folders of online series in a scan of the library (those whose
    /// `series.json` names a source). A series the index does not know (a rebuild) is added to the library with the
    /// chapters its folder holds; it gets the rest of its chapters on its next refresh. Files that went away are
    /// online chapters again. Answers how many chapter files were found that the index did not have.
    pub fn sync_downloaded(&mut self, scan: &[ScannedSeries], now: i64) -> Result<usize, StoreError> {
        let tx = self.conn.transaction()?;
        let mut found = 0;
        for s in scan {
            let Some((source, url)) = s.meta.remote() else { continue };
            let existing: Option<i64> =
                tx.query_row("SELECT id FROM series WHERE source = ?1 AND url = ?2", params![source, url], |r| r.get(0)).optional()?;
            let id = match existing {
                Some(id) => {
                    tx.execute("UPDATE series SET dir = ?2 WHERE id = ?1", params![id, s.dir])?;
                    id
                }
                None => {
                    let m = &s.meta;
                    tx.execute(
                        "INSERT INTO series (source, url, title, author, artist, description, genres, status, in_library, added_at, dir)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9, ?10)",
                        params![
                            source,
                            url,
                            s.title(),
                            m.author,
                            m.artist,
                            m.description,
                            m.genres.join(", "),
                            m.status.as_deref().unwrap_or("unknown"),
                            now,
                            s.dir
                        ],
                    )?;
                    tx.last_insert_rowid()
                }
            };
            tx.execute("UPDATE chapters SET file = NULL WHERE series_id = ?1", [id])?;
            let total = s.chapters.len() as i64;
            for (i, c) in s.chapters.iter().enumerate() {
                let Some(curl) = s.meta.chapters.get(&c.file) else { continue };
                let n = tx.execute("UPDATE chapters SET file = ?3 WHERE series_id = ?1 AND url = ?2", params![id, curl, c.file])?;
                if n == 0 {
                    let name = c.name.rsplit_once('_').filter(|(_, h)| h.len() == 6).map_or(c.name.as_str(), |(n, _)| n);
                    tx.execute(
                        "INSERT INTO chapters (series_id, url, name, number, volume, number_label, fetched_at, source_order, file)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                        params![id, curl, name, c.number, c.volume, c.label, c.modified.min(now), total - 1 - i as i64, c.file],
                    )?;
                }
                if existing.is_none() || n == 0 {
                    found += 1;
                }
            }
        }
        tx.commit()?;
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RemoteChapterIn, RemoteSeriesIn};

    fn series(s: &mut Store, url: &str, n: usize) -> i64 {
        let ch: Vec<RemoteChapterIn> = (0..n)
            .rev()
            .map(|i| RemoteChapterIn {
                url: format!("{url}/c{i}"),
                name: format!("Chapter {i}"),
                number: Some(i as f64),
                ..Default::default()
            })
            .collect();
        let si = RemoteSeriesIn { url: url.into(), title: url.into(), status: "ongoing".into(), ..Default::default() };
        s.sync_remote(7, &si, &ch, true, 100).expect("sync").series_id
    }

    fn chapter(s: &Store, series: i64, i: usize) -> i64 {
        s.conn
            .query_row("SELECT id FROM chapters WHERE series_id = ?1 AND url LIKE '%/c' || ?2", params![series, i as i64], |r| r.get(0))
            .expect("chapter")
    }

    fn order(s: &Store) -> Vec<String> {
        s.queue().expect("queue").into_iter().map(|q| format!("{}:{}", q.series_title, q.chapter_name)).collect()
    }

    #[test]
    fn queues_oldest_first_and_moves() {
        let mut s = Store::memory().expect("store");
        let a = series(&mut s, "a", 3);
        let b = series(&mut s, "b", 2);
        assert_eq!(s.enqueue_series(a, Which::All, 200).expect("queue a"), 3);
        assert_eq!(s.enqueue_series(b, Which::All, 200).expect("queue b"), 2);
        assert_eq!(s.enqueue_series(a, Which::All, 200).expect("again"), 0);
        assert_eq!(order(&s), ["a:Chapter 0", "a:Chapter 1", "a:Chapter 2", "b:Chapter 0", "b:Chapter 1"]);
        // One source: one head.
        assert_eq!(s.queue_heads().expect("heads"), [(chapter(&s, a, 0), 7)]);
        assert!(s.move_download(chapter(&s, b, 1), true, true).expect("move"));
        assert_eq!(order(&s), ["b:Chapter 0", "b:Chapter 1", "a:Chapter 0", "a:Chapter 1", "a:Chapter 2"]);
        assert!(s.move_download(chapter(&s, b, 0), false, false).expect("move"));
        assert_eq!(order(&s)[4], "b:Chapter 0");

        let c0 = chapter(&s, b, 1);
        s.download_failed(c0, "timed out").expect("fail");
        assert_eq!(s.queue_heads().expect("heads")[0].0, chapter(&s, a, 0));
        assert_eq!(s.enqueue(&[c0], 300).expect("retry"), 1);
        assert_eq!(s.queue().expect("queue")[0].state, "queued");
        s.download_failed(c0, "again").expect("fail");
        assert_eq!(s.dequeue(None).expect("clear errors"), 1);
        assert_eq!(s.queue().expect("queue").len(), 4);
    }

    #[test]
    fn done_sets_the_file_and_rebuild_finds_it() {
        let mut s = Store::memory().expect("store");
        let a = series(&mut s, "a", 3);
        let c1 = chapter(&s, a, 1);
        s.conn.execute("UPDATE chapters SET read = 1 WHERE id = ?1", [chapter(&s, a, 0)]).expect("read");
        assert_eq!(s.enqueue_series(a, Which::Unread, 200).expect("unread"), 2);
        s.download_done(c1, "A", "Chapter 1_abcdef.cbz", 20).expect("done");
        assert_eq!(s.queue().expect("queue").len(), 1);
        assert_eq!(s.chapter_file(c1).expect("file").map(|f| (f.dir, f.file)), Some(("A".into(), "Chapter 1_abcdef.cbz".into())));
        assert_eq!(s.enqueue(&[c1], 300).expect("again"), 0, "a downloaded chapter is not queued");
        assert_eq!(s.downloaded_map(a).expect("map").get("Chapter 1_abcdef.cbz").map(String::as_str), Some("a/c1"));
        assert_eq!(s.downloaded_files(&[c1, chapter(&s, a, 2)]).expect("files").len(), 1);
        s.forget_files(&[c1]).expect("forget");
        assert!(s.chapter_file(c1).expect("file").is_none());

        // A rebuild from the folder alone: the series and its downloaded chapter come back.
        let mut fresh = Store::memory().expect("store");
        let mut meta =
            tankobon_files::SeriesMeta { title: Some("A".into()), source: Some("7".into()), url: Some("a".into()), ..Default::default() };
        meta.chapters.insert("Chapter 1_abcdef.cbz".into(), "a/c1".into());
        let scanned = ScannedSeries {
            dir: "A".into(),
            meta,
            cover: None,
            chapters: vec![tankobon_files::ScannedChapter {
                file: "Chapter 1_abcdef.cbz".into(),
                name: "Chapter 1_abcdef".into(),
                number: Some(1.0),
                volume: None,
                label: Some("1".into()),
                modified: 50,
            }],
        };
        assert_eq!(fresh.sync_downloaded(std::slice::from_ref(&scanned), 400).expect("sync"), 1);
        let lib = fresh.library(400).expect("library");
        assert_eq!((lib.len(), lib[0].downloaded, lib[0].source), (1, 1, 7));
        let id = lib[0].id;
        let ch = fresh.chapters(id).expect("chapters");
        assert_eq!((ch[0].name.as_str(), ch[0].url.as_str(), ch[0].downloaded), ("Chapter 1", "a/c1", true));
        // The local scan leaves it alone.
        fresh.sync_local(&[scanned], 500).expect("local");
        assert_eq!(fresh.library(500).expect("library").len(), 1);
    }
}
