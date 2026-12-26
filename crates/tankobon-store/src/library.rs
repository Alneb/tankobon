//! The library as the web UI and the reader see it, and `sync_local`: the local source's rows made to match a
//! scan of the library folder.

use crate::{Store, StoreError};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use tankobon_files::ScannedSeries;

/// The local source: the library folder itself.
pub const LOCAL: i64 = 0;

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct SyncReport {
    pub series: usize,
    pub new_series: usize,
    pub new_chapters: usize,
    /// Chapters whose file went away. Their rows stay (with where you were), so a drive that comes back loses nothing.
    pub missing_chapters: usize,
}

#[derive(Debug, Serialize)]
pub struct LibraryItem {
    pub id: i64,
    pub title: String,
    /// The source's id, as a string (a full 64-bit number); "0" is the library folder.
    #[serde(serialize_with = "crate::extensions::as_string")]
    pub source: i64,
    pub chapters: i64,
    pub unread: i64,
    /// Chapters that arrived since you last opened the series' Updates (step 2); for now, unread ones newer than a day.
    pub new: i64,
    pub last_read_at: Option<i64>,
    pub latest_at: Option<i64>,
    pub added_at: Option<i64>,
    /// Chapters on disk (for a local series, all of them).
    pub downloaded: i64,
    pub bookmarks: i64,
    /// Any chapter read or begun.
    pub started: bool,
    pub status: String,
    /// Category ids; empty means the default (uncategorised) shelf.
    pub categories: Vec<i64>,
    /// The chapter "continue reading" opens, as on the series page: the one begun, else the first unread after the
    /// last one read, else the first unread. None when everything is read.
    pub next_chapter: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct SeriesDetail {
    pub id: i64,
    /// The source's id, as a string (a full 64-bit number); "0" is the library folder.
    #[serde(serialize_with = "crate::extensions::as_string")]
    pub source: i64,
    pub url: String,
    pub title: String,
    pub author: Option<String>,
    pub artist: Option<String>,
    pub description: Option<String>,
    pub genres: Vec<String>,
    pub status: String,
    pub in_library: bool,
    pub reader_options: Option<String>,
    /// The chapter list's filters and sort, as the web UI saved them.
    pub chapter_view: Option<String>,
    pub categories: Vec<i64>,
    /// Days between releases, as measured (or set by hand when `interval_set`).
    pub fetch_interval: i64,
    pub interval_set: bool,
    /// When a library update next asks its source (None: every update).
    pub next_update: Option<i64>,
    /// The series' own auto-download choice (None: as its categories say).
    pub auto_download: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct ChapterRow {
    pub id: i64,
    /// The source's address for it (for the library folder, the file name).
    pub url: String,
    pub name: String,
    /// 12.5 as sources write it; none when the name has no number.
    pub number: Option<f64>,
    /// The number as people write it: "2a", "10.5". Shown instead of `number` when there is one.
    pub number_label: Option<String>,
    pub volume: Option<f64>,
    pub scanlator: Option<String>,
    pub uploaded_at: Option<i64>,
    pub fetched_at: i64,
    pub downloaded: bool,
    pub page_count: Option<i64>,
    pub read: bool,
    pub bookmarked: bool,
    pub last_page: i64,
    pub last_read_at: Option<i64>,
}

/// The chapter "continue reading" opens in series `s`: the one begun, else the first unread after the last one read,
/// else the first unread (as the series page's Continue).
///
/// Three small lookups rather than one ORDER BY over all of it: that one looked for the last chapter read again for every
/// unread chapter, which took over a second for a library of 9000 chapters.
const NEXT_CHAPTER: &str = "COALESCE(
      (SELECT n.id FROM chapters n
       WHERE n.series_id = s.id AND n.read = 0 AND (s.source != 0 OR n.file IS NOT NULL) AND n.last_page > 0
       ORDER BY n.source_order > COALESCE((SELECT MAX(r.source_order) FROM chapters r
                                           WHERE r.series_id = s.id AND r.read = 1), -1) DESC,
                n.source_order, n.id
       LIMIT 1),
      (SELECT n.id FROM chapters n
       WHERE n.series_id = s.id AND n.read = 0 AND (s.source != 0 OR n.file IS NOT NULL)
         AND n.source_order > COALESCE((SELECT MAX(r.source_order) FROM chapters r
                                        WHERE r.series_id = s.id AND r.read = 1), -1)
       ORDER BY n.source_order, n.id LIMIT 1),
      (SELECT n.id FROM chapters n
       WHERE n.series_id = s.id AND n.read = 0 AND (s.source != 0 OR n.file IS NOT NULL)
       ORDER BY n.source_order, n.id LIMIT 1))";

/// Whose first page stands in for a missing cover: chapter 1, or the first whole-numbered one. A prologue or a side story
/// (0.5) often comes first and has a cover of its own.
const COVER_CHAPTER: &str = "ORDER BY COALESCE(c.number >= 1 AND c.number = CAST(c.number AS INTEGER), 0) DESC, c.source_order LIMIT 1";

/// One save of where you are in a chapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct Progress {
    pub page: i64,
    pub finished: bool,
    pub now: i64,
    /// Reading time since the last save.
    pub seconds: i64,
    pub incognito: bool,
}

/// A chapter with its series, for the Updates and History lists.
#[derive(Debug, Serialize)]
pub struct ChapterEvent {
    pub chapter_id: i64,
    pub chapter: String,
    pub number: Option<f64>,
    pub number_label: Option<String>,
    pub series_id: i64,
    pub series: String,
    /// When it arrived (Updates) or when you last read it (History).
    pub at: i64,
    pub read: bool,
    pub last_page: i64,
    pub page_count: Option<i64>,
    /// History: time spent reading the series, in seconds. Updates: the chapter's.
    pub read_seconds: i64,
    /// History: what tapping the entry resumes — this chapter if it is not finished, else the series' next unread one
    /// (Mihon's rule). Updates: the chapter itself.
    pub resume: Option<i64>,
}

/// Where a series' cover comes from, inside its folder.
#[derive(Debug, PartialEq)]
pub enum CoverSource {
    /// `cover.*` in the folder.
    File(String),
    /// No cover file: the first page of this chapter.
    FirstPage(String),
}

/// Where a chapter's pages are on disk: `<library>/<dir>/<file>`.
#[derive(Debug, PartialEq)]
pub struct ChapterFile {
    pub series_id: i64,
    pub dir: String,
    pub file: String,
}

/// "3,1,2" (from group_concat) as ids.
pub(crate) fn id_list(s: Option<&str>) -> Vec<i64> {
    let mut v: Vec<i64> = s.unwrap_or("").split(',').filter_map(|x| x.trim().parse().ok()).collect();
    v.sort_unstable();
    v
}

fn nonempty(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

impl Store {
    /// Makes the local source's rows match a scan of the library folder. Run at start, on demand and after a
    /// download or Prepare finishes. `now` is seconds since 1970.
    pub fn sync_local(&mut self, scan: &[ScannedSeries], now: i64) -> Result<SyncReport, StoreError> {
        let tx = self.conn.transaction()?;
        let mut rep = SyncReport::default();
        tx.execute("UPDATE series SET in_library = 0 WHERE source = ?1", [LOCAL])?;
        // Folders of series downloaded from a source are theirs (`sync_downloaded`), not the library folder's.
        for s in scan.iter().filter(|s| s.meta.remote().is_none()) {
            rep.series += 1;
            let existing: Option<i64> =
                tx.query_row("SELECT id FROM series WHERE source = ?1 AND url = ?2", params![LOCAL, s.dir], |r| r.get(0)).optional()?;
            let m = &s.meta;
            let genres = m.genres.join(", ");
            let status = nonempty(&m.status).unwrap_or("unknown");
            let id = match existing {
                Some(id) => {
                    tx.execute(
                        "UPDATE series SET title = ?2, author = ?3, artist = ?4, description = ?5, genres = ?6, status = ?7,
                         thumbnail_url = ?8, dir = ?9, in_library = 1 WHERE id = ?1",
                        params![
                            id,
                            s.title(),
                            nonempty(&m.author),
                            nonempty(&m.artist),
                            nonempty(&m.description),
                            genres,
                            status,
                            s.cover,
                            s.dir
                        ],
                    )?;
                    id
                }
                None => {
                    rep.new_series += 1;
                    tx.execute(
                        "INSERT INTO series (source, url, title, author, artist, description, genres, status, thumbnail_url, in_library, added_at, dir)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10, ?2)",
                        params![LOCAL, s.dir, s.title(), nonempty(&m.author), nonempty(&m.artist), nonempty(&m.description), genres, status, s.cover, now],
                    )?;
                    tx.last_insert_rowid()
                }
            };
            // Every chapter is off the disk until the scan finds it again.
            tx.execute("UPDATE chapters SET source_order = -1 WHERE series_id = ?1", [id])?;
            for (order, c) in s.chapters.iter().enumerate() {
                let (number, volume, label) = (c.number, c.volume, c.label.as_deref());
                let n = tx.execute(
                    "UPDATE chapters SET name = ?3, number = ?4, volume = ?6, number_label = ?7, file = ?2, source_order = ?5, page_count = CASE WHEN file IS ?2 THEN page_count END
                     WHERE series_id = ?1 AND url = ?2",
                    params![id, c.file, c.name, number, order as i64, volume, label],
                )?;
                if n == 0 {
                    rep.new_chapters += 1;
                    tx.execute(
                        "INSERT INTO chapters (series_id, url, name, number, volume, number_label, fetched_at, source_order, file) VALUES (?1, ?2, ?3, ?4, ?7, ?8, ?5, ?6, ?2)",
                        // A chapter that turns up in a series we already had arrived now (it belongs in Updates); a new
                        // series' chapters keep their file dates, which are not after the series was added (Updates
                        // only lists chapters that came after that, so adding a series does not flood it).
                        params![id, c.file, c.name, number, if existing.is_some() { now } else { c.modified.min(now) }, order as i64, volume, label],
                    )?;
                }
            }
            rep.missing_chapters += tx.execute(
                "UPDATE chapters SET file = NULL, page_count = NULL WHERE series_id = ?1 AND source_order = -1 AND file IS NOT NULL",
                [id],
            )?;
        }
        tx.commit()?;
        Ok(rep)
    }

    /// The library shelf: every series in it, with chapter and unread counts. Local chapters whose file went away
    /// are not counted.
    pub fn library(&self, now: i64) -> Result<Vec<LibraryItem>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT s.id, s.title, s.source,
                    COUNT(c.id),
                    COALESCE(SUM(c.read = 0), 0),
                    COALESCE(SUM(c.read = 0 AND c.fetched_at > MAX(?1, COALESCE(s.added_at, 0))), 0),
                    MAX(c.last_read_at), MAX(c.fetched_at), s.added_at,
                    COALESCE(SUM(c.file IS NOT NULL), 0), COALESCE(SUM(c.bookmarked), 0),
                    COALESCE(MAX(c.read OR c.last_page > 0), 0), s.status,
                    (SELECT group_concat(sc.category_id) FROM series_categories sc WHERE sc.series_id = s.id),
                    {NEXT_CHAPTER}
             FROM series s LEFT JOIN chapters c ON c.series_id = s.id AND (s.source != 0 OR c.file IS NOT NULL)
             WHERE s.in_library = 1
             GROUP BY s.id
             ORDER BY s.title COLLATE NOCASE"
        ))?;
        let rows = st.query_map([now - 86_400], |r| {
            Ok(LibraryItem {
                id: r.get(0)?,
                title: r.get(1)?,
                source: r.get(2)?,
                chapters: r.get(3)?,
                unread: r.get(4)?,
                new: r.get(5)?,
                last_read_at: r.get(6)?,
                latest_at: r.get(7)?,
                added_at: r.get(8)?,
                downloaded: r.get(9)?,
                bookmarks: r.get(10)?,
                started: r.get(11)?,
                status: r.get(12)?,
                categories: id_list(r.get::<_, Option<String>>(13)?.as_deref()),
                next_chapter: r.get(14)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn series(&self, id: i64) -> Result<Option<SeriesDetail>, StoreError> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, source, url, title, author, artist, description, genres, status, in_library, reader_options, chapter_view,
                        (SELECT group_concat(category_id) FROM series_categories WHERE series_id = series.id),
                        fetch_interval, next_update, auto_download
                 FROM series WHERE id = ?1",
                [id],
                |r| {
                    let genres: String = r.get(7)?;
                    Ok(SeriesDetail {
                        id: r.get(0)?,
                        source: r.get(1)?,
                        url: r.get(2)?,
                        title: r.get(3)?,
                        author: r.get(4)?,
                        artist: r.get(5)?,
                        description: r.get(6)?,
                        genres: genres.split(',').map(str::trim).filter(|g| !g.is_empty()).map(str::to_owned).collect(),
                        status: r.get(8)?,
                        in_library: r.get(9)?,
                        reader_options: r.get(10)?,
                        chapter_view: r.get(11)?,
                        categories: id_list(r.get::<_, Option<String>>(12)?.as_deref()),
                        fetch_interval: r.get::<_, i64>(13)?.abs(),
                        interval_set: r.get::<_, i64>(13)? < 0,
                        next_update: r.get(14)?,
                        auto_download: r.get(15)?,
                    })
                },
            )
            .optional()?)
    }

    /// A series' chapters in reading order (first chapter first).
    pub fn chapters(&self, series_id: i64) -> Result<Vec<ChapterRow>, StoreError> {
        let mut st = self.conn.prepare_cached(
            "SELECT c.id, c.name, c.number, c.scanlator, c.uploaded_at, c.fetched_at, c.file IS NOT NULL, c.page_count,
                    c.read, c.bookmarked, c.last_page, c.last_read_at, c.volume, c.number_label, c.url
             FROM chapters c JOIN series s ON s.id = c.series_id
             WHERE c.series_id = ?1 AND (s.source != 0 OR c.file IS NOT NULL)
             ORDER BY c.source_order, c.id",
        )?;
        let rows = st.query_map([series_id], |r| {
            Ok(ChapterRow {
                id: r.get(0)?,
                url: r.get(14)?,
                name: r.get(1)?,
                number: r.get::<_, Option<f64>>(2)?,
                volume: r.get(12)?,
                number_label: r.get(13)?,
                scanlator: r.get(3)?,
                uploaded_at: r.get(4)?,
                fetched_at: r.get(5)?,
                downloaded: r.get(6)?,
                page_count: r.get(7)?,
                read: r.get(8)?,
                bookmarked: r.get(9)?,
                last_page: r.get(10)?,
                last_read_at: r.get(11)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Where a chapter's pages are, if it is on disk.
    pub fn chapter_file(&self, chapter_id: i64) -> Result<Option<ChapterFile>, StoreError> {
        Ok(self
            .conn
            .query_row(
                "SELECT s.id, s.dir, c.file FROM chapters c JOIN series s ON s.id = c.series_id
                 WHERE c.id = ?1 AND s.dir IS NOT NULL AND c.file IS NOT NULL",
                [chapter_id],
                |r| Ok(ChapterFile { series_id: r.get(0)?, dir: r.get(1)?, file: r.get(2)? }),
            )
            .optional()?)
    }

    /// The series folder and its `cover.*` file, if it has one; else the first chapter on disk, for its first page.
    pub fn cover_source(&self, series_id: i64) -> Result<Option<(String, CoverSource)>, StoreError> {
        let row: Option<(Option<String>, Option<String>)> = self
            .conn
            .query_row("SELECT dir, thumbnail_url FROM series WHERE id = ?1 AND source = 0", [series_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((Some(dir), cover)) = row else { return Ok(None) };
        if let Some(c) = cover {
            return Ok(Some((dir, CoverSource::File(c))));
        }
        let first: Option<String> = self
            .conn
            .query_row(
                &format!("SELECT c.file FROM chapters c WHERE c.series_id = ?1 AND c.file IS NOT NULL {COVER_CHAPTER}"),
                [series_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(first.map(|f| (dir, CoverSource::FirstPage(f))))
    }

    /// Where an online series' cover is now.
    pub fn set_thumbnail(&self, series_id: i64, url: &str) -> Result<(), StoreError> {
        self.conn.execute("UPDATE series SET thumbnail_url = ?2 WHERE id = ?1 AND source != 0", params![series_id, url])?;
        Ok(())
    }

    /// Any series' folder and its first chapter on disk, for a cover found on disk (an online series' downloads).
    pub fn disk_cover(&self, series_id: i64) -> Result<Option<(String, Option<String>)>, StoreError> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT s.dir, (SELECT c.file FROM chapters c WHERE c.series_id = s.id AND c.file IS NOT NULL {COVER_CHAPTER})
                     FROM series s WHERE s.id = ?1 AND s.dir IS NOT NULL"
                ),
                [series_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    /// Chapters as they arrived, newest first: the Updates feed. Only series in the library.
    pub fn updates(&self, limit: i64) -> Result<Vec<ChapterEvent>, StoreError> {
        self.events(
            "SELECT c.id, c.name, c.number, s.id, s.title, c.fetched_at, c.read, c.last_page, c.page_count, c.number_label,
                    c.read_seconds, c.id
             FROM chapters c JOIN series s ON s.id = c.series_id
             WHERE s.in_library = 1 AND (s.source != 0 OR c.file IS NOT NULL) AND c.fetched_at > COALESCE(s.added_at, 0)
             ORDER BY c.fetched_at DESC, c.source_order DESC LIMIT ?1",
            limit,
        )
    }

    /// What you read, newest first, one line per series (its last chapter): History.
    pub fn history(&self, limit: i64) -> Result<Vec<ChapterEvent>, StoreError> {
        self.events(
            &format!(
                "SELECT c.id, c.name, c.number, s.id, s.title, c.last_read_at, c.read, c.last_page, c.page_count, c.number_label,
                    (SELECT SUM(t.read_seconds) FROM chapters t WHERE t.series_id = s.id),
                    CASE WHEN c.read = 0 THEN c.id ELSE {NEXT_CHAPTER} END
             FROM series s JOIN chapters c
               ON c.id = (SELECT c2.id FROM chapters c2 WHERE c2.series_id = s.id AND c2.last_read_at IS NOT NULL
                          ORDER BY c2.last_read_at DESC, c2.source_order DESC LIMIT 1)
             ORDER BY c.last_read_at DESC LIMIT ?1"
            ),
            limit,
        )
    }

    fn events(&self, sql: &str, limit: i64) -> Result<Vec<ChapterEvent>, StoreError> {
        let mut st = self.conn.prepare_cached(sql)?;
        let rows = st.query_map([limit.clamp(1, 1000)], |r| {
            Ok(ChapterEvent {
                chapter_id: r.get(0)?,
                chapter: r.get(1)?,
                number: r.get::<_, Option<f64>>(2)?,
                series_id: r.get(3)?,
                series: r.get(4)?,
                at: r.get(5)?,
                read: r.get(6)?,
                last_page: r.get(7)?,
                page_count: r.get(8)?,
                number_label: r.get(9)?,
                read_seconds: r.get::<_, Option<i64>>(10)?.unwrap_or(0),
                resume: r.get(11)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn set_page_count(&self, chapter_id: i64, pages: usize) -> Result<(), StoreError> {
        self.conn.execute("UPDATE chapters SET page_count = ?2 WHERE id = ?1", params![chapter_id, pages as i64])?;
        Ok(())
    }

    /// Where you are in a chapter. Reaching the last page marks it read; going back never un-reads it.
    /// Where you are in a chapter. `seconds` is reading time since the last save (capped: a tab left open is not
    /// reading). Incognito keeps the page and the read mark but leaves History alone: no time, no "last read".
    pub fn set_progress(&self, chapter_id: i64, p: Progress) -> Result<bool, StoreError> {
        let n = if p.incognito {
            self.conn.execute(
                "UPDATE chapters SET last_page = ?2, read = read OR ?3 WHERE id = ?1",
                params![chapter_id, p.page.max(0), p.finished],
            )?
        } else {
            self.conn.execute(
                "UPDATE chapters SET last_page = ?2, read = read OR ?3, last_read_at = ?4, read_seconds = read_seconds + ?5
                 WHERE id = ?1",
                params![chapter_id, p.page.max(0), p.finished, p.now, p.seconds.clamp(0, 600)],
            )?
        };
        Ok(n == 1)
    }

    /// Takes a series out of History (Mihon's remove); `None` clears History. Reading time and read marks stay.
    pub fn forget_history(&self, series_id: Option<i64>) -> Result<usize, StoreError> {
        Ok(match series_id {
            Some(id) => self.conn.execute("UPDATE chapters SET last_read_at = NULL WHERE series_id = ?1", [id])?,
            None => self.conn.execute("UPDATE chapters SET last_read_at = NULL WHERE last_read_at IS NOT NULL", [])?,
        })
    }

    /// Marks chapters read or unread (the series page's selection actions). Unread also forgets the page.
    pub fn set_read(&mut self, chapter_ids: &[i64], read: bool) -> Result<usize, StoreError> {
        let tx = self.conn.transaction()?;
        let mut n = 0;
        for id in chapter_ids {
            n += if read {
                tx.execute("UPDATE chapters SET read = 1 WHERE id = ?1", [id])?
            } else {
                tx.execute("UPDATE chapters SET read = 0, last_page = 0 WHERE id = ?1", [id])?
            };
        }
        tx.commit()?;
        Ok(n)
    }

    pub fn set_bookmarked(&self, chapter_id: i64, on: bool) -> Result<bool, StoreError> {
        Ok(self.conn.execute("UPDATE chapters SET bookmarked = ?2 WHERE id = ?1", params![chapter_id, on])? == 1)
    }

    /// The reader's per-series options (direction, fit, …) as the web UI writes them: opaque JSON here.
    /// Marks every chapter of these series read or unread (the library's selection actions).
    pub fn set_series_read(&mut self, series_ids: &[i64], read: bool) -> Result<usize, StoreError> {
        let tx = self.conn.transaction()?;
        let mut n = 0;
        for id in series_ids {
            n += if read {
                tx.execute("UPDATE chapters SET read = 1 WHERE series_id = ?1 AND read = 0", [id])?
            } else {
                tx.execute("UPDATE chapters SET read = 0, last_page = 0 WHERE series_id = ?1 AND (read = 1 OR last_page > 0)", [id])?
            };
        }
        tx.commit()?;
        Ok(n)
    }

    pub fn set_reader_options(&self, series_id: i64, json: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute("UPDATE series SET reader_options = ?2 WHERE id = ?1", params![series_id, json])? == 1)
    }

    pub fn set_chapter_view(&self, series_id: i64, json: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute("UPDATE series SET chapter_view = ?2 WHERE id = ?1", params![series_id, json])? == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tankobon_core::chapter::ChapterNumber;
    use tankobon_files::{ScannedChapter, SeriesMeta};

    fn series(dir: &str, files: &[&str]) -> ScannedSeries {
        ScannedSeries {
            dir: dir.into(),
            meta: SeriesMeta::default(),
            cover: None,
            chapters: files
                .iter()
                .map(|f| ScannedChapter {
                    file: (*f).into(),
                    name: (*f).into(),
                    number: ChapterNumber::parse(f).map(ChapterNumber::as_f64),
                    volume: None,
                    label: None,
                    modified: 100,
                })
                .collect(),
        }
    }

    #[test]
    fn sync_keeps_progress_across_a_missing_drive() {
        let mut s = Store::memory().expect("store");
        let rep = s.sync_local(&[series("Alpha", &["c1.cbz", "c2.cbz"])], 1000).expect("sync");
        assert_eq!((rep.new_series, rep.new_chapters), (1, 2));
        let lib = s.library(1000).expect("library");
        assert_eq!((lib.len(), lib[0].chapters, lib[0].unread), (1, 2, 2));
        let id = lib[0].id;
        let ch = s.chapters(id).expect("chapters");
        assert_eq!(ch[0].number, Some(1.0));
        assert!(s.set_progress(ch[0].id, Progress { page: 7, finished: true, now: 1001, ..Progress::default() }).expect("progress"));

        // The drive is gone: the series leaves the shelf, nothing is deleted.
        s.sync_local(&[], 1002).expect("sync");
        assert!(s.library(1002).expect("library").is_empty());
        // Back, minus one chapter: the read state is still there; the missing chapter is hidden.
        let rep = s.sync_local(&[series("Alpha", &["c1.cbz"])], 1003).expect("sync");
        assert_eq!((rep.new_series, rep.new_chapters, rep.missing_chapters), (0, 0, 1));
        let ch = s.chapters(id).expect("chapters");
        assert_eq!(ch.len(), 1);
        assert!(ch[0].read && ch[0].last_page == 7);
        assert_eq!(s.library(1003).expect("library")[0].unread, 0);
        assert_eq!(
            s.chapter_file(ch[0].id).expect("file"),
            Some(ChapterFile { series_id: id, dir: "Alpha".into(), file: "c1.cbz".into() })
        );
    }

    #[test]
    fn updates_and_history() {
        let mut s = Store::memory().expect("store");
        s.sync_local(&[series("Alpha", &["c1.cbz"]), series("Beta", &["c1.cbz"])], 1000).expect("sync");
        // A series' back catalogue is not news.
        assert!(s.updates(10).expect("updates").is_empty());
        let mut a = series("Alpha", &["c1.cbz", "c2.cbz"]);
        a.chapters[1].modified = 200; // an old file date: it still arrived now
        s.sync_local(&[a, series("Beta", &["c1.cbz"])], 1500).expect("sync");
        let up = s.updates(10).expect("updates");
        assert_eq!((up.len(), up[0].series.as_str(), up[0].chapter.as_str(), up[0].at), (1, "Alpha", "c2.cbz", 1500));
        assert!(s.history(10).expect("history").is_empty());
        let alpha = s.library(1000).expect("library")[0].id;
        let ch = s.chapters(alpha).expect("chapters");
        s.set_progress(ch[0].id, Progress { page: 1, finished: true, now: 2000, ..Progress::default() }).expect("progress");
        s.set_progress(ch[1].id, Progress { page: 4, finished: false, now: 2001, ..Progress::default() }).expect("progress");
        let h = s.history(10).expect("history");
        assert_eq!((h.len(), h[0].chapter.as_str(), h[0].last_page, h[0].resume), (1, "c2.cbz", 4, Some(ch[1].id)));
    }

    #[test]
    fn history_time_resume_incognito_and_forgetting() {
        let mut s = Store::memory().expect("store");
        s.sync_local(&[series("Alpha", &["c1.cbz", "c2.cbz", "c3.cbz"])], 1000).expect("sync");
        let id = s.library(1000).expect("library")[0].id;
        let ch = s.chapters(id).expect("chapters");
        let at = |page, finished, now, seconds, incognito| Progress { page, finished, now, seconds, incognito };
        s.set_progress(ch[0].id, at(9, true, 2000, 300, false)).expect("progress");
        s.set_progress(ch[1].id, at(2, false, 2100, 5000, false)).expect("progress"); // capped at 600
        let h = s.history(10).expect("history");
        assert_eq!((h[0].chapter_id, h[0].read_seconds, h[0].resume), (ch[1].id, 900, Some(ch[1].id)));
        // Finishing chapter 2 makes History resume at chapter 3 (Mihon's rule).
        s.set_progress(ch[1].id, at(5, true, 2200, 60, false)).expect("progress");
        assert_eq!(s.history(10).expect("history")[0].resume, Some(ch[2].id));
        // Incognito: the page is kept, History is not touched.
        s.set_progress(ch[2].id, at(4, false, 2300, 60, true)).expect("progress");
        let h = s.history(10).expect("history");
        assert_eq!((h[0].chapter_id, h[0].read_seconds), (ch[1].id, 960));
        assert_eq!(s.chapters(id).expect("chapters")[2].last_page, 4);
        assert_eq!(s.library(3000).expect("library")[0].next_chapter, Some(ch[2].id));
        assert!(s.forget_history(Some(id)).expect("forget") > 0);
        assert!(s.history(10).expect("history").is_empty());
        assert!(s.chapters(id).expect("chapters")[0].read, "forgetting History keeps read marks");
    }

    #[test]
    fn a_side_story_first_does_not_lend_its_cover() {
        let mut s = Store::memory().expect("store");
        s.sync_local(&[series("Alpha", &["Chapter 000x5 - Memories.cbz", "Chapter 001 - Start.cbz", "Chapter 002.cbz"])], 1000)
            .expect("sync");
        s.sync_local(&[series("Beta", &["Extra.cbz", "Other.cbz"])], 1000).expect("sync");
        let first = |t: &str| {
            let id = s.conn.query_row("SELECT id FROM series WHERE title = ?1", [t], |r| r.get(0)).expect("id");
            match s.cover_source(id).expect("cover") {
                Some((_, CoverSource::FirstPage(f))) => f,
                _ => String::new(),
            }
        };
        assert_eq!(first("Alpha"), "Chapter 001 - Start.cbz");
        assert_eq!(first("Beta"), "Extra.cbz", "no numbers: the first there is");
    }

    #[test]
    fn unread_forgets_the_page_and_covers_fall_back_to_the_first_chapter() {
        let mut s = Store::memory().expect("store");
        s.sync_local(&[series("Alpha", &["c1.cbz", "c2.cbz"])], 1000).expect("sync");
        let id = s.library(1000).expect("library")[0].id;
        let ch = s.chapters(id).expect("chapters");
        s.set_progress(ch[1].id, Progress { page: 3, finished: false, now: 1001, ..Progress::default() }).expect("progress");
        assert_eq!(s.set_read(&[ch[0].id, ch[1].id], true).expect("read"), 2);
        s.set_read(&[ch[1].id], false).expect("unread");
        let ch = s.chapters(id).expect("chapters");
        assert!(ch[0].read && !ch[1].read && ch[1].last_page == 0);
        assert_eq!(s.cover_source(id).expect("cover"), Some(("Alpha".into(), CoverSource::FirstPage("c1.cbz".into()))));
    }
}
