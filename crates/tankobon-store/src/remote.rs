//! Series from online sources: kept in the index when added to the library, and their chapter lists brought in
//! line with what the source answers. The rules are Mihon's (`docs/private/IDEAS.md`, chapter sync):
//! - a chapter is the same chapter when its URL is; its name, number and date follow the source;
//! - a chapter that went away and came back under a new URL with the same number (a re-upload) keeps where you were;
//! - an upload date of 0 or in the future is not believed;
//! - an empty list is never "every chapter was removed": the details are kept and the chapters left alone
//!   (`RemoteSync::no_chapters`), so a source that fails quietly loses nothing.

use crate::{Store, StoreError};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

/// A series as its source describes it.
#[derive(Clone, Debug, Default)]
pub struct RemoteSeriesIn {
    pub url: String,
    pub title: String,
    pub author: Option<String>,
    pub artist: Option<String>,
    pub description: Option<String>,
    /// Comma separated.
    pub genres: String,
    pub status: String,
    pub thumbnail_url: Option<String>,
    /// Extension-lib 1.6's scratch object, as JSON: sent back to the source untouched.
    pub memo: Option<String>,
}

/// One chapter as its source lists it, numbers already recognised from the whole list.
#[derive(Clone, Debug, Default)]
pub struct RemoteChapterIn {
    pub url: String,
    pub name: String,
    /// Seconds since 1970; None when the source gave none.
    pub uploaded_at: Option<i64>,
    pub number: Option<f64>,
    pub label: Option<String>,
    pub volume: Option<f64>,
    pub scanlator: Option<String>,
    pub memo: Option<String>,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct RemoteSync {
    pub series_id: i64,
    pub new_chapters: usize,
    /// Gone from the source and not downloaded, so removed.
    pub removed_chapters: usize,
    /// New URLs that took over a removed chapter's place (and its read state).
    pub reuploads: usize,
    /// The source listed no chapters: the ones the index had (if any) were kept.
    pub no_chapters: bool,
    /// The chapters that are new (not re-uploads), for auto-download.
    #[serde(skip)]
    pub new_ids: Vec<i64>,
    /// The series was in the library before this answer (so its new chapters are news, not its back catalogue).
    #[serde(skip)]
    pub was_in_library: bool,
}

/// What a source needs to answer about one series of ours.
#[derive(Debug, Serialize)]
pub struct RemoteSeriesRef {
    pub id: i64,
    #[serde(serialize_with = "crate::extensions::as_string")]
    pub source: i64,
    pub url: String,
    pub title: String,
    pub memo: Option<String>,
    pub thumbnail_url: Option<String>,
    pub in_library: bool,
}

/// What a source needs to list one chapter's pages.
#[derive(Debug)]
pub struct RemoteChapterRef {
    pub series_id: i64,
    pub source: i64,
    pub url: String,
    pub name: String,
    pub memo: Option<String>,
}

impl Store {
    /// Brings series `s` of `source` and its chapters (listed newest first, as sources list them) into the index.
    /// `add` puts it in the library (dated now if it was not there). Chapters arriving in a series already in the
    /// library are dated `now` (they belong in Updates); the others keep their upload date, which is not after
    /// the series was added, so adding a series does not flood Updates.
    pub fn sync_remote(
        &mut self,
        source: i64,
        s: &RemoteSeriesIn,
        chapters: &[RemoteChapterIn],
        add: bool,
        now: i64,
    ) -> Result<RemoteSync, StoreError> {
        if source == crate::LOCAL {
            return Err(StoreError::Invalid("the library folder is not an online source".into()));
        }
        let tx = self.conn.transaction()?;
        let existing: Option<(i64, bool)> = tx
            .query_row("SELECT id, in_library FROM series WHERE source = ?1 AND url = ?2", params![source, s.url], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        let was_in_library = existing.is_some_and(|e| e.1);
        let title = if s.title.trim().is_empty() { s.url.as_str() } else { s.title.trim() };
        let id = match existing {
            Some((id, _)) => {
                tx.execute(
                    "UPDATE series SET title = ?2, author = ?3, artist = ?4, description = ?5, genres = ?6, status = ?7,
                     thumbnail_url = COALESCE(?8, thumbnail_url), memo = ?9, checked_at = ?10,
                     in_library = in_library OR ?11, added_at = CASE WHEN in_library = 0 AND ?11 THEN ?10 ELSE added_at END
                     WHERE id = ?1",
                    params![id, title, s.author, s.artist, s.description, s.genres, s.status, s.thumbnail_url, s.memo, now, add],
                )?;
                id
            }
            None => {
                tx.execute(
                    "INSERT INTO series (source, url, title, author, artist, description, genres, status, thumbnail_url, memo,
                                         checked_at, in_library, added_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, CASE WHEN ?12 THEN ?11 END)",
                    params![source, s.url, title, s.author, s.artist, s.description, s.genres, s.status, s.thumbnail_url, s.memo, now, add],
                )?;
                tx.last_insert_rowid()
            }
        };
        let mut rep = RemoteSync { series_id: id, no_chapters: chapters.is_empty(), was_in_library, ..RemoteSync::default() };
        if chapters.is_empty() {
            crate::updates::schedule(&tx, id, now)?;
            tx.commit()?;
            return Ok(rep);
        }

        // Chapters that are no longer listed: removed, unless downloaded (the file is still yours). Their read state
        // is kept here for a re-upload to take over.
        let urls: std::collections::HashSet<&str> = chapters.iter().map(|c| c.url.as_str()).collect();
        let mut gone: Vec<Gone> = Vec::new();
        {
            let mut st = tx.prepare("SELECT id, url, number, read, bookmarked, last_page, last_read_at, read_seconds, fetched_at, file IS NOT NULL FROM chapters WHERE series_id = ?1")?;
            let rows = st.query_map([id], |r| {
                Ok((
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(9)?,
                    Gone {
                        id: r.get(0)?,
                        number: r.get(2)?,
                        read: r.get(3)?,
                        bookmarked: r.get(4)?,
                        last_page: r.get(5)?,
                        last_read_at: r.get(6)?,
                        read_seconds: r.get(7)?,
                        fetched_at: r.get(8)?,
                    },
                ))
            })?;
            for row in rows {
                let (url, downloaded, g) = row?;
                if !urls.contains(url.as_str()) && !downloaded {
                    gone.push(g);
                }
            }
        }
        for g in &gone {
            tx.execute("DELETE FROM chapters WHERE id = ?1", [g.id])?;
        }
        rep.removed_chapters = gone.len();

        let total = chapters.len() as i64;
        for (i, c) in chapters.iter().enumerate() {
            // Reading order: the source's last-listed (oldest) chapter first.
            let order = total - 1 - i as i64;
            let uploaded = c.uploaded_at.filter(|&t| t > 0).map(|t| t.min(now));
            let n = tx.execute(
                "UPDATE chapters SET name = ?3, number = ?4, number_label = ?5, volume = ?6, scanlator = ?7,
                        uploaded_at = COALESCE(?8, uploaded_at), source_order = ?9, memo = ?10
                 WHERE series_id = ?1 AND url = ?2",
                params![id, c.url, c.name, c.number, c.label, c.volume, c.scanlator, uploaded, order, c.memo],
            )?;
            if n > 0 {
                continue;
            }
            let fetched = if was_in_library { now } else { uploaded.unwrap_or(now) };
            let reup = c.number.and_then(|num| gone.iter().position(|g| g.number == Some(num)));
            match reup {
                Some(k) => {
                    let g = gone.remove(k);
                    rep.reuploads += 1;
                    tx.execute(
                        "INSERT INTO chapters (series_id, url, name, number, number_label, volume, scanlator, uploaded_at, fetched_at,
                                               source_order, memo, read, bookmarked, last_page, last_read_at, read_seconds)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                        params![
                            id,
                            c.url,
                            c.name,
                            c.number,
                            c.label,
                            c.volume,
                            c.scanlator,
                            uploaded,
                            g.fetched_at,
                            order,
                            c.memo,
                            g.read,
                            g.bookmarked,
                            g.last_page,
                            g.last_read_at,
                            g.read_seconds
                        ],
                    )?;
                }
                None => {
                    rep.new_chapters += 1;
                    tx.execute(
                        "INSERT INTO chapters (series_id, url, name, number, number_label, volume, scanlator, uploaded_at, fetched_at, source_order, memo)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                        params![id, c.url, c.name, c.number, c.label, c.volume, c.scanlator, uploaded, fetched, order, c.memo],
                    )?;
                    rep.new_ids.push(tx.last_insert_rowid());
                }
            }
        }
        crate::updates::schedule(&tx, id, now)?;
        tx.commit()?;
        Ok(rep)
    }

    /// The series of `source` at `url`, if the index knows it.
    /// Which of `urls` (series on `source`) are in the library, as url → series id. For marking browse results.
    pub fn library_urls(&self, source: i64, urls: &[&str]) -> Result<std::collections::HashMap<String, i64>, StoreError> {
        let mut st = self.conn.prepare_cached("SELECT id FROM series WHERE source = ?1 AND url = ?2 AND in_library = 1")?;
        let mut out = std::collections::HashMap::new();
        for u in urls {
            if let Some(id) = st.query_row(params![source, u], |r| r.get::<_, i64>(0)).optional()? {
                out.insert((*u).to_owned(), id);
            }
        }
        Ok(out)
    }

    pub fn find_series(&self, source: i64, url: &str) -> Result<Option<(i64, bool)>, StoreError> {
        Ok(self
            .conn
            .query_row("SELECT id, in_library FROM series WHERE source = ?1 AND url = ?2", params![source, url], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?)
    }

    pub fn remote_series(&self, id: i64) -> Result<Option<RemoteSeriesRef>, StoreError> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, source, url, title, memo, thumbnail_url, in_library FROM series WHERE id = ?1 AND source != 0",
                [id],
                |r| {
                    Ok(RemoteSeriesRef {
                        id: r.get(0)?,
                        source: r.get(1)?,
                        url: r.get(2)?,
                        title: r.get(3)?,
                        memo: r.get(4)?,
                        thumbnail_url: r.get(5)?,
                        in_library: r.get(6)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn remote_chapter(&self, chapter_id: i64) -> Result<Option<RemoteChapterRef>, StoreError> {
        Ok(self
            .conn
            .query_row(
                "SELECT s.id, s.source, c.url, c.name, c.memo FROM chapters c JOIN series s ON s.id = c.series_id
                 WHERE c.id = ?1 AND s.source != 0",
                [chapter_id],
                |r| Ok(RemoteChapterRef { series_id: r.get(0)?, source: r.get(1)?, url: r.get(2)?, name: r.get(3)?, memo: r.get(4)? }),
            )
            .optional()?)
    }

    /// Puts an online series in the library or takes it out. Its chapters and where you were stay in the index, so
    /// adding it back loses nothing. The library folder's own series cannot be taken out (delete the folder).
    pub fn set_in_library(&mut self, series_id: i64, on: bool, now: i64) -> Result<bool, StoreError> {
        let source: Option<i64> = self.conn.query_row("SELECT source FROM series WHERE id = ?1", [series_id], |r| r.get(0)).optional()?;
        match source {
            None => Ok(false),
            Some(crate::LOCAL) => Err(StoreError::Invalid("A series from the library folder stays while its folder does.".into())),
            Some(_) => {
                self.conn.execute(
                    "UPDATE series SET added_at = CASE WHEN ?2 AND in_library = 0 THEN ?3 ELSE added_at END, in_library = ?2 WHERE id = ?1",
                    params![series_id, on, now],
                )?;
                if !on {
                    self.conn.execute("DELETE FROM series_categories WHERE series_id = ?1", [series_id])?;
                }
                Ok(true)
            }
        }
    }
}

struct Gone {
    id: i64,
    number: Option<f64>,
    read: bool,
    bookmarked: bool,
    last_page: i64,
    last_read_at: Option<i64>,
    read_seconds: i64,
    fetched_at: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(url: &str, n: f64) -> RemoteChapterIn {
        RemoteChapterIn {
            url: url.into(),
            name: format!("Chapter {n}"),
            number: Some(n),
            uploaded_at: Some(1000 + n as i64),
            ..Default::default()
        }
    }

    fn series() -> RemoteSeriesIn {
        RemoteSeriesIn { url: "/m/1".into(), title: "Blue".into(), status: "ongoing".into(), ..Default::default() }
    }

    #[test]
    fn adding_keeps_upload_dates_and_order() {
        let mut s = Store::memory().expect("store");
        let r = s.sync_remote(7, &series(), &[ch("/c/3", 3.0), ch("/c/2", 2.0), ch("/c/1", 1.0)], true, 5000).expect("sync");
        assert_eq!(r.new_chapters, 3);
        let list = s.chapters(r.series_id).expect("chapters");
        assert_eq!(list.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Chapter 1", "Chapter 2", "Chapter 3"]);
        assert_eq!(list[0].fetched_at, 1001);
        // Nothing of a newly added series is an update.
        assert!(s.updates(10).expect("updates").is_empty());
        assert_eq!(s.library(5000).expect("library")[0].chapters, 3);
    }

    #[test]
    fn new_chapters_later_are_updates_and_reuploads_keep_read_state() {
        let mut s = Store::memory().expect("store");
        let id = s.sync_remote(7, &series(), &[ch("/c/2", 2.0), ch("/c/1", 1.0)], true, 5000).expect("sync").series_id;
        let first = s.chapters(id).expect("chapters")[0].id;
        s.set_read(&[first], true).expect("read");
        // Chapter 1 re-uploaded under a new URL; chapter 3 is new.
        let r = s.sync_remote(7, &series(), &[ch("/c/3", 3.0), ch("/c/2", 2.0), ch("/c/1b", 1.0)], false, 9000).expect("sync");
        assert_eq!((r.new_chapters, r.removed_chapters, r.reuploads), (1, 1, 1));
        let list = s.chapters(id).expect("chapters");
        assert!(list[0].read, "the re-upload keeps the read mark");
        assert_eq!(list[2].fetched_at, 9000);
        let up = s.updates(10).expect("updates");
        assert_eq!(up.len(), 1);
        assert_eq!(up[0].chapter, "Chapter 3");
    }

    #[test]
    fn an_empty_list_keeps_the_chapters_and_local_is_refused() {
        let mut s = Store::memory().expect("store");
        let id = s.sync_remote(7, &series(), &[ch("/c/1", 1.0)], true, 5000).expect("sync").series_id;
        let r = s.sync_remote(7, &series(), &[], false, 6000).expect("empty");
        assert!(r.no_chapters);
        assert_eq!(s.chapters(id).expect("chapters").len(), 1);
        // A series can be added with no chapters yet (a licensed one, a language with none).
        let mut other = series();
        other.url = "/m/2".into();
        assert!(s.sync_remote(7, &other, &[], true, 6000).expect("add").no_chapters);
        assert!(s.sync_remote(crate::LOCAL, &series(), &[ch("/c/1", 1.0)], true, 1).is_err());
    }

    #[test]
    fn future_dates_are_not_believed_and_removal_keeps_progress() {
        let mut s = Store::memory().expect("store");
        let mut c = ch("/c/1", 1.0);
        c.uploaded_at = Some(99_999);
        let id = s.sync_remote(7, &series(), &[c], true, 5000).expect("sync").series_id;
        assert_eq!(s.chapters(id).expect("chapters")[0].uploaded_at, Some(5000));
        let cid = s.chapters(id).expect("chapters")[0].id;
        s.set_read(&[cid], true).expect("read");
        assert!(s.set_in_library(id, false, 6000).expect("remove"));
        assert!(s.library(6000).expect("library").is_empty());
        assert_eq!(s.find_series(7, "/m/1").expect("find"), Some((id, false)));
        s.set_in_library(id, true, 7000).expect("add");
        assert!(s.chapters(id).expect("chapters")[0].read);
        assert_eq!(s.remote_chapter(cid).expect("ref").map(|r| r.url), Some("/c/1".to_owned()));
    }
}
