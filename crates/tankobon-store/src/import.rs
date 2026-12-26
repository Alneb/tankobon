//! Bringing in what another manga server knew: series, chapters, where you were, categories. Everything is merged and
//! nothing is taken away, so importing twice changes nothing the second time:
//! - A series is known by its source and address, a chapter by its address in the series.
//! - Read and bookmarked stay once either side says so; the later page and the later time win.
//! - A series of the library folder may come before its folder does: the scan that finds the folder shows it, with
//!   where you were (`sync_local` matches the same addresses).

use crate::{LOCAL, RemoteSeriesIn, Store, StoreError};
use rusqlite::{OptionalExtension, Transaction, params};
use serde::Serialize;

#[derive(Clone, Debug, Default)]
pub struct ImportSeries {
    pub source: i64,
    pub details: RemoteSeriesIn,
    pub added_at: Option<i64>,
    /// Names, as in [`Store::import`]'s list.
    pub categories: Vec<String>,
    /// In reading order, first chapter first.
    pub chapters: Vec<ImportChapter>,
}

#[derive(Clone, Debug, Default)]
pub struct ImportChapter {
    pub url: String,
    pub name: String,
    pub scanlator: Option<String>,
    pub number: Option<f64>,
    pub volume: Option<f64>,
    pub label: Option<String>,
    pub uploaded_at: Option<i64>,
    pub fetched_at: Option<i64>,
    pub read: bool,
    pub bookmarked: bool,
    pub last_page: i64,
    pub last_read_at: Option<i64>,
    pub read_seconds: i64,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct ImportReport {
    pub series: usize,
    pub new_series: usize,
    pub chapters: usize,
    pub new_chapters: usize,
    /// Chapters that became read here, or bookmarked.
    pub newly_read: usize,
    pub newly_bookmarked: usize,
    pub new_categories: usize,
}

impl Store {
    /// The library as [`Store::import`] takes it: the categories in order, and every series with its chapters.
    pub fn export(&self) -> Result<(Vec<String>, Vec<ImportSeries>), StoreError> {
        let categories: Vec<_> = self.categories()?;
        let mut of = self.conn.prepare("SELECT thumbnail_url FROM series WHERE id = ?1")?;
        let mut chapters = self.conn.prepare(
            "SELECT url, name, scanlator, number, volume, number_label, uploaded_at, fetched_at, read, bookmarked, last_page, last_read_at,
                    read_seconds
             FROM chapters WHERE series_id = ?1 ORDER BY source_order, id",
        )?;
        let want = crate::SeriesWant { in_library: Some(true), ..Default::default() };
        let mut out = Vec::new();
        for s in self.series_rows(&want)? {
            let rows = chapters.query_map([s.id], |r| {
                Ok(ImportChapter {
                    url: r.get(0)?,
                    name: r.get(1)?,
                    scanlator: r.get(2)?,
                    number: r.get(3)?,
                    volume: r.get(4)?,
                    label: r.get(5)?,
                    uploaded_at: r.get(6)?,
                    fetched_at: r.get(7)?,
                    read: r.get(8)?,
                    bookmarked: r.get(9)?,
                    last_page: r.get(10)?,
                    last_read_at: r.get(11)?,
                    read_seconds: r.get(12)?,
                })
            })?;
            out.push(ImportSeries {
                source: s.source,
                added_at: s.added_at,
                categories: categories.iter().filter(|c| s.categories.contains(&c.id)).map(|c| c.name.clone()).collect(),
                chapters: rows.collect::<Result<_, _>>()?,
                details: RemoteSeriesIn {
                    url: s.url,
                    title: s.title,
                    author: s.author,
                    artist: s.artist,
                    description: s.description,
                    genres: s.genres.join(", "),
                    status: s.status,
                    thumbnail_url: of.query_row([s.id], |r| r.get(0))?,
                    ..Default::default()
                },
            });
        }
        Ok((categories.into_iter().map(|c| c.name).collect(), out))
    }

    /// Imports `series`, creating `categories` (in this order) where they are missing. With `dry_run` everything is
    /// worked out and nothing kept.
    pub fn import(&mut self, categories: &[String], series: &[ImportSeries], now: i64, dry_run: bool) -> Result<ImportReport, StoreError> {
        let tx = self.conn.transaction()?;
        let mut rep = ImportReport::default();
        for name in categories {
            if category(&tx, name)?.is_none() {
                tx.execute(
                    "INSERT INTO categories (name, position) VALUES (?1, (SELECT COALESCE(MAX(position), -1) + 1 FROM categories))",
                    [name],
                )?;
                rep.new_categories += 1;
            }
        }
        for s in series {
            let id = one_series(&tx, s, now, &mut rep)?;
            for name in &s.categories {
                if let Some(c) = category(&tx, name)? {
                    tx.execute("INSERT OR IGNORE INTO series_categories (series_id, category_id) VALUES (?1, ?2)", [id, c])?;
                }
            }
            for (order, c) in s.chapters.iter().enumerate() {
                one_chapter(&tx, id, order as i64, c, now, &mut rep)?;
            }
            if s.source != LOCAL {
                crate::updates::schedule(&tx, id, now)?;
            }
        }
        // Dropped without a commit, the transaction leaves no trace.
        if !dry_run {
            tx.commit()?;
        }
        Ok(rep)
    }
}

fn category(tx: &Transaction<'_>, name: &str) -> Result<Option<i64>, StoreError> {
    Ok(tx.query_row("SELECT id FROM categories WHERE name = ?1 COLLATE NOCASE", [name], |r| r.get(0)).optional()?)
}

fn one_series(tx: &Transaction<'_>, s: &ImportSeries, now: i64, rep: &mut ImportReport) -> Result<i64, StoreError> {
    rep.series += 1;
    let d = &s.details;
    let known: Option<i64> =
        tx.query_row("SELECT id FROM series WHERE source = ?1 AND url = ?2", params![s.source, d.url], |r| r.get(0)).optional()?;
    let added = s.added_at.unwrap_or(now);
    if let Some(id) = known {
        // Added when it first was, on either side.
        tx.execute("UPDATE series SET in_library = 1, added_at = MIN(COALESCE(added_at, ?2), ?2) WHERE id = ?1", [id, added])?;
        return Ok(id);
    }
    rep.new_series += 1;
    let title = if d.title.trim().is_empty() { d.url.as_str() } else { d.title.trim() };
    tx.execute(
        "INSERT INTO series (source, url, title, author, artist, description, genres, status, thumbnail_url, in_library, added_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10)",
        params![s.source, d.url, title, d.author, d.artist, d.description, d.genres, d.status, d.thumbnail_url, added],
    )?;
    Ok(tx.last_insert_rowid())
}

fn one_chapter(
    tx: &Transaction<'_>,
    series: i64,
    order: i64,
    c: &ImportChapter,
    now: i64,
    rep: &mut ImportReport,
) -> Result<(), StoreError> {
    rep.chapters += 1;
    let known: Option<(i64, bool, bool)> = tx
        .query_row("SELECT id, read, bookmarked FROM chapters WHERE series_id = ?1 AND url = ?2", params![series, c.url], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let (read, bookmarked) = known.map_or((false, false), |k| (k.1, k.2));
    rep.newly_read += usize::from(c.read && !read);
    rep.newly_bookmarked += usize::from(c.bookmarked && !bookmarked);
    if let Some((id, ..)) = known {
        tx.execute(
            "UPDATE chapters SET read = read OR ?2, bookmarked = bookmarked OR ?3, last_page = MAX(last_page, ?4),
                    last_read_at = NULLIF(MAX(COALESCE(last_read_at, 0), COALESCE(?5, 0)), 0), read_seconds = MAX(read_seconds, ?6)
             WHERE id = ?1",
            params![id, c.read, c.bookmarked, c.last_page, c.last_read_at, c.read_seconds],
        )?;
        return Ok(());
    }
    rep.new_chapters += 1;
    tx.execute(
        "INSERT INTO chapters (series_id, url, name, scanlator, number, volume, number_label, uploaded_at, fetched_at, source_order,
                               read, bookmarked, last_page, last_read_at, read_seconds)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            series,
            c.url,
            c.name,
            c.scanlator,
            c.number,
            c.volume,
            c.label,
            c.uploaded_at.filter(|&t| t <= now),
            c.fetched_at.unwrap_or(now).min(now),
            order,
            c.read,
            c.bookmarked,
            c.last_page,
            c.last_read_at,
            c.read_seconds
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some() -> ImportSeries {
        let ch = |n: i64, read: bool| ImportChapter {
            url: format!("Chapter {n}.cbz"),
            name: format!("Chapter {n}"),
            fetched_at: Some(50),
            read,
            last_page: n,
            last_read_at: read.then_some(60),
            ..Default::default()
        };
        ImportSeries {
            source: LOCAL,
            details: RemoteSeriesIn { url: "Alpha".into(), title: "Alpha".into(), status: "unknown".into(), ..Default::default() },
            added_at: Some(40),
            categories: vec!["Weekly".into()],
            chapters: vec![ch(1, true), ch(2, false)],
        }
    }

    #[test]
    fn twice_is_once_and_a_dry_run_is_nothing() {
        let mut s = Store::memory().expect("store");
        let cats = ["Weekly".to_owned(), "Read".to_owned()];
        let dry = s.import(&cats, &[some()], 100, true).expect("dry");
        assert_eq!((dry.new_series, dry.new_chapters, dry.newly_read, dry.new_categories), (1, 2, 1, 2));
        assert_eq!((s.library(0).expect("lib").len(), s.categories().expect("cats").len()), (0, 0));

        assert_eq!(s.import(&cats, &[some()], 100, false).expect("import"), dry);
        let again = s.import(&cats, &[some()], 200, false).expect("again");
        let nothing_new = ImportReport { series: 1, chapters: 2, ..Default::default() };
        assert_eq!(again, nothing_new);
    }

    #[test]
    fn what_is_here_already_is_kept() {
        let mut s = Store::memory().expect("store");
        s.import(&[], &[some()], 100, false).expect("import");
        let rows = |s: &Store| s.chapter_rows(&crate::ChapterWant::default());
        // Local chapters without their file are hidden, not lost.
        assert_eq!(rows(&s).expect("rows").len(), 0);
        let ids: Vec<i64> = s
            .conn
            .prepare("SELECT id FROM chapters ORDER BY id")
            .expect("sql")
            .query_map([], |r| r.get(0))
            .expect("q")
            .map(|r| r.expect("id"))
            .collect();
        s.set_progress(ids[1], crate::Progress { page: 9, finished: true, now: 90, ..Default::default() }).expect("progress");
        s.import(&[], &[some()], 100, false).expect("again");
        let (read, page, at): (bool, i64, i64) = s
            .conn
            .query_row("SELECT read, last_page, last_read_at FROM chapters WHERE id = ?1", [ids[1]], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .expect("row");
        assert_eq!((read, page, at), (true, 9, 90));
    }
}
