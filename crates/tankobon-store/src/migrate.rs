//! Moving a series to another source (Mihon's migration). The target is already in the index (just asked of its
//! source); this carries over what you did with the old one:
//! - every target chapter numbered up to the highest chapter you read becomes read;
//! - bookmarks, where you were in a chapter and reading time carry over by chapter number;
//! - categories, the reader and chapter-list choices and the auto-download choice carry over;
//! - chapters you already had do not show up in Updates as new: they take the old chapter's fetch time, and target
//!   chapters below the old series' last number count as back catalogue;
//! - **move** takes the old series out of the library and the new one keeps its date added; **copy** keeps both and
//!   the new one is added now. A series from the library folder can only be copied (its folder keeps it).

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::{LOCAL, Store, StoreError};

/// What carries over.
#[derive(Clone, Copy, Debug)]
pub struct MigrateOptions {
    /// Read state, bookmarks and where you were.
    pub chapters: bool,
    pub categories: bool,
    /// Keep the old series in the library too.
    pub copy: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct Migrated {
    pub series_id: i64,
    /// Target chapters now read.
    pub read: usize,
    pub bookmarked: usize,
    /// The old series stayed in the library (a copy, or a series from the library folder).
    pub kept_old: bool,
    /// The old series' downloaded chapters (for deleting their files when asked).
    #[serde(skip)]
    pub old_downloads: Vec<i64>,
}

struct Old {
    number: Option<f64>,
    read: bool,
    bookmarked: bool,
    last_page: i64,
    last_read_at: Option<i64>,
    read_seconds: i64,
    fetched_at: i64,
}

impl Store {
    pub fn migrate_series(&mut self, from: i64, to: i64, o: MigrateOptions, now: i64) -> Result<Migrated, StoreError> {
        if from == to {
            return Err(StoreError::Invalid("That is the same series.".into()));
        }
        let tx = self.conn.transaction()?;
        let old: Option<(i64, Option<i64>, bool)> = tx
            .query_row("SELECT source, added_at, in_library FROM series WHERE id = ?1", [from], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        let Some((old_source, old_added, _)) = old else { return Err(StoreError::Invalid("no such series".into())) };
        let target: Option<i64> = tx.query_row("SELECT source FROM series WHERE id = ?1", [to], |r| r.get(0)).optional()?;
        match target {
            None => return Err(StoreError::Invalid("no such series".into())),
            Some(LOCAL) => return Err(StoreError::Invalid("A series can only move to an online source.".into())),
            Some(_) => {}
        }
        let copy = o.copy || old_source == LOCAL;
        let added = if copy { now } else { old_added.unwrap_or(now) };

        let olds: Vec<Old> = {
            let mut st = tx.prepare(
                "SELECT number, read, bookmarked, last_page, last_read_at, read_seconds, fetched_at FROM chapters WHERE series_id = ?1",
            )?;
            st.query_map([from], |r| {
                Ok(Old {
                    number: r.get(0)?,
                    read: r.get(1)?,
                    bookmarked: r.get(2)?,
                    last_page: r.get(3)?,
                    last_read_at: r.get(4)?,
                    read_seconds: r.get(5)?,
                    fetched_at: r.get(6)?,
                })
            })?
            .collect::<Result<_, _>>()?
        };
        let known = |n: &Option<f64>| n.filter(|n| *n >= 0.0);
        let max_read = olds.iter().filter(|c| c.read).filter_map(|c| known(&c.number)).fold(f64::NEG_INFINITY, f64::max);
        let max_old = olds.iter().filter_map(|c| known(&c.number)).fold(f64::NEG_INFINITY, f64::max);

        let targets: Vec<(i64, Option<f64>, bool, bool)> = {
            let mut st = tx.prepare("SELECT id, number, read, bookmarked FROM chapters WHERE series_id = ?1")?;
            st.query_map([to], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?
        };
        let mut out = Migrated { series_id: to, kept_old: copy, ..Migrated::default() };
        for (id, number, was_read, was_bookmarked) in targets {
            let n = known(&number);
            // The old chapter with this number; with several (scanlators), the one you read most recently.
            let m = n.and_then(|n| {
                olds.iter().filter(|c| c.number == Some(n)).max_by_key(|c| (c.read, c.last_read_at.unwrap_or(0), c.last_page))
            });
            let fetched = match (m, n) {
                (Some(m), _) => Some(m.fetched_at),
                (None, Some(n)) if n <= max_old => Some(added),
                _ => None,
            };
            if let Some(f) = fetched {
                tx.execute("UPDATE chapters SET fetched_at = MIN(fetched_at, ?2) WHERE id = ?1", params![id, f])?;
            }
            if !o.chapters {
                continue;
            }
            let read = was_read || n.is_some_and(|n| n <= max_read) || m.is_some_and(|m| m.read);
            let bookmarked = was_bookmarked || m.is_some_and(|m| m.bookmarked);
            out.read += usize::from(read && !was_read);
            out.bookmarked += usize::from(bookmarked && !was_bookmarked);
            tx.execute("UPDATE chapters SET read = ?2, bookmarked = ?3 WHERE id = ?1", params![id, read, bookmarked])?;
            if let Some(m) = m {
                tx.execute(
                    "UPDATE chapters SET last_page = CASE WHEN read THEN last_page ELSE MAX(last_page, ?2) END,
                       last_read_at = MAX(COALESCE(last_read_at, 0), COALESCE(?3, 0)), read_seconds = read_seconds + ?4
                     WHERE id = ?1",
                    params![id, m.last_page, m.last_read_at, m.read_seconds],
                )?;
                tx.execute("UPDATE chapters SET last_read_at = NULL WHERE id = ?1 AND last_read_at = 0", [id])?;
            }
        }

        if o.categories {
            tx.execute(
                "INSERT OR IGNORE INTO series_categories (series_id, category_id) SELECT ?2, category_id FROM series_categories WHERE series_id = ?1",
                params![from, to],
            )?;
        }
        tx.execute(
            "UPDATE series SET in_library = 1, added_at = ?3,
               reader_options = COALESCE(reader_options, (SELECT reader_options FROM series WHERE id = ?1)),
               chapter_view = COALESCE(chapter_view, (SELECT chapter_view FROM series WHERE id = ?1)),
               auto_download = COALESCE(auto_download, (SELECT auto_download FROM series WHERE id = ?1))
             WHERE id = ?2",
            params![from, to, added],
        )?;
        out.old_downloads = {
            let mut st = tx.prepare("SELECT id FROM chapters WHERE series_id = ?1 AND file IS NOT NULL")?;
            st.query_map([from], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        if !copy {
            // Moved: the old one leaves the library, its queued downloads and its History entries (now the new one's).
            tx.execute("UPDATE series SET in_library = 0 WHERE id = ?1", [from])?;
            tx.execute("DELETE FROM series_categories WHERE series_id = ?1", [from])?;
            tx.execute("DELETE FROM downloads WHERE chapter_id IN (SELECT id FROM chapters WHERE series_id = ?1)", [from])?;
            if o.chapters {
                tx.execute("UPDATE chapters SET last_read_at = NULL WHERE series_id = ?1", [from])?;
            }
        }
        tx.commit()?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RemoteChapterIn, RemoteSeriesIn};

    fn series(title: &str) -> RemoteSeriesIn {
        RemoteSeriesIn { url: format!("/{title}"), title: title.into(), ..RemoteSeriesIn::default() }
    }
    fn chapters(nums: &[f64]) -> Vec<RemoteChapterIn> {
        nums.iter()
            .map(|n| RemoteChapterIn {
                url: format!("/c{n}"),
                name: format!("Chapter {n}"),
                number: Some(*n),
                ..RemoteChapterIn::default()
            })
            .collect()
    }

    #[test]
    fn moves_read_state_categories_and_keeps_updates_quiet() {
        let mut s = Store::memory().expect("store");
        let old = s.sync_remote(11, &series("old"), &chapters(&[1.0, 2.0, 3.0, 4.0]), true, 100).expect("old").series_id;
        let cat = s.create_category("Reading").expect("category");
        s.set_series_categories(&[old], &[cat], &[]).expect("categories");
        let ids: Vec<(i64, f64)> = s
            .conn
            .prepare("SELECT id, number FROM chapters WHERE series_id = ?1")
            .expect("prep")
            .query_map([old], |r| Ok((r.get(0)?, r.get(1)?)))
            .expect("q")
            .collect::<Result<_, _>>()
            .expect("rows");
        for (id, n) in &ids {
            if *n <= 2.0 {
                s.conn.execute("UPDATE chapters SET read = 1, last_read_at = 150 WHERE id = ?1", [id]).expect("read");
            }
            if *n == 3.0 {
                s.conn.execute("UPDATE chapters SET bookmarked = 1, last_page = 7, last_read_at = 160 WHERE id = ?1", [id]).expect("mark");
            }
        }
        // The new source has the back catalogue (0.5) and one chapter past the old series (5).
        let new = s.sync_remote(22, &series("new"), &chapters(&[0.5, 1.0, 2.0, 3.0, 4.0, 5.0]), false, 200).expect("new").series_id;
        let m = s.migrate_series(old, new, MigrateOptions { chapters: true, categories: true, copy: false }, 300).expect("migrate");
        assert_eq!((m.read, m.bookmarked, m.kept_old), (3, 1, false));

        let rows: Vec<(f64, bool, bool, i64, i64)> = s
            .conn
            .prepare("SELECT number, read, bookmarked, last_page, fetched_at FROM chapters WHERE series_id = ?1 ORDER BY number")
            .expect("prep")
            .query_map([new], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .expect("q")
            .collect::<Result<_, _>>()
            .expect("rows");
        assert_eq!(
            rows,
            vec![
                (0.5, true, false, 0, 100), // below the highest read: read; back catalogue: not news
                (1.0, true, false, 0, 100),
                (2.0, true, false, 0, 100),
                (3.0, false, true, 7, 100),
                (4.0, false, false, 0, 100),
                (5.0, false, false, 0, 200), // new to you: stays news
            ]
        );
        let (in_lib, added): (bool, i64) = s
            .conn
            .query_row("SELECT in_library, added_at FROM series WHERE id = ?1", [new], |r| Ok((r.get(0)?, r.get(1)?)))
            .expect("new row");
        assert_eq!((in_lib, added), (true, 100));
        let old_in: bool = s.conn.query_row("SELECT in_library FROM series WHERE id = ?1", [old], |r| r.get(0)).expect("old row");
        assert!(!old_in);
        let cats: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM series_categories WHERE series_id = ?1 AND category_id = ?2", [new, cat], |r| r.get(0))
            .expect("cats");
        assert_eq!(cats, 1);
        assert!(s.migrate_series(new, new, MigrateOptions { chapters: true, categories: true, copy: true }, 300).is_err());
    }

    #[test]
    fn copy_keeps_both_and_adds_now() {
        let mut s = Store::memory().expect("store");
        let old = s.sync_remote(11, &series("old"), &chapters(&[1.0]), true, 100).expect("old").series_id;
        let new = s.sync_remote(22, &series("new"), &chapters(&[1.0, 2.0]), false, 200).expect("new").series_id;
        let m = s.migrate_series(old, new, MigrateOptions { chapters: false, categories: false, copy: true }, 300).expect("copy");
        assert!(m.kept_old);
        let both: i64 = s.conn.query_row("SELECT COUNT(*) FROM series WHERE in_library = 1", [], |r| r.get(0)).expect("count");
        assert_eq!(both, 2);
        let added: i64 = s.conn.query_row("SELECT added_at FROM series WHERE id = ?1", [new], |r| r.get(0)).expect("added");
        assert_eq!(added, 300);
    }
}
