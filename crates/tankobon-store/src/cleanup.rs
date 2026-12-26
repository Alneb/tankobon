//! Delete after read (Mihon's `deleteChapterIfNeeded`, `docs/private/IDEAS.md`): which downloaded chapters reading
//! has made deletable. The rules:
//! - Finishing a chapter makes the chapter `behind` places before it in reading order deletable (0 is the chapter just
//!   finished).
//! - Only downloads of online series are deleted: the library folder's own chapters are never touched.
//! - A chapter that is bookmarked or not read, or whose series is in a category that is never cleaned, is kept.

use crate::updates::categories_of;
use crate::{Store, StoreError};
use rusqlite::OptionalExtension;

impl Store {
    /// The chapter that finishing `chapter_id` makes deletable, with its series: `behind` places before it in reading
    /// order. None when there is no such chapter or it must be kept.
    pub fn delete_after_read_target(&self, chapter_id: i64, behind: u32, exclude: &[i64]) -> Result<Option<(i64, i64)>, StoreError> {
        let target = self
            .conn
            .query_row(
                "SELECT t.id, t.series_id FROM chapters c JOIN chapters t ON t.series_id = c.series_id
                 WHERE c.id = ?1 AND (t.source_order, t.id) <= (c.source_order, c.id)
                 ORDER BY t.source_order DESC, t.id DESC LIMIT 1 OFFSET ?2",
                rusqlite::params![chapter_id, behind],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()?;
        Ok(match target {
            Some((id, series)) if self.deletable(&[id], exclude)?.contains(&id) => Some((series, id)),
            _ => None,
        })
    }

    /// The series a chapter belongs to.
    pub fn chapter_series(&self, chapter_id: i64) -> Result<Option<i64>, StoreError> {
        Ok(self.conn.query_row("SELECT series_id FROM chapters WHERE id = ?1", [chapter_id], |r| r.get(0)).optional()?)
    }

    /// The chapters among `chapters` that may be deleted after reading: downloaded chapters of online series, read,
    /// not bookmarked, and not in a category of `exclude` (0 is "no category").
    pub fn deletable(&self, chapters: &[i64], exclude: &[i64]) -> Result<Vec<i64>, StoreError> {
        let mut st = self.conn.prepare_cached(
            "SELECT (SELECT group_concat(category_id) FROM series_categories WHERE series_id = s.id)
             FROM chapters c JOIN series s ON s.id = c.series_id
             WHERE c.id = ?1 AND s.source != 0 AND c.file IS NOT NULL AND c.read = 1 AND c.bookmarked = 0",
        )?;
        let mut out = Vec::new();
        for &id in chapters {
            let Some(cats) = st.query_row([id], |r| r.get::<_, Option<String>>(0)).optional()? else { continue };
            if !categories_of(cats).iter().any(|c| exclude.contains(c)) {
                out.push(id);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Progress, RemoteChapterIn, RemoteSeriesIn, Store};

    fn ch(url: &str, n: f64) -> RemoteChapterIn {
        RemoteChapterIn { url: url.into(), name: format!("Chapter {n}"), number: Some(n), ..Default::default() }
    }

    fn read(s: &Store, id: i64) {
        s.set_progress(id, Progress { page: 9, finished: true, now: 1, seconds: 0, incognito: false }).expect("progress");
    }

    #[test]
    fn finishing_a_chapter_frees_the_one_behind() {
        let mut s = Store::memory().expect("store");
        let series = RemoteSeriesIn { url: "/a".into(), title: "A".into(), ..Default::default() };
        // The source lists newest first.
        let id = s.sync_remote(7, &series, &[ch("/c3", 3.0), ch("/c2", 2.0), ch("/c1", 1.0)], true, 10).expect("sync").series_id;
        let chapters: Vec<i64> = s.chapters(id).expect("chapters").iter().map(|c| c.id).collect();
        let [c1, c2, c3] = chapters[..] else { panic!("three chapters: {chapters:?}") };
        for (c, f) in [(c1, "1.cbz"), (c2, "2.cbz"), (c3, "3.cbz")] {
            s.download_done(c, "A", f, 9).expect("done");
        }
        read(&s, c1);
        read(&s, c2);
        // One behind c2 is c1; zero behind is c2 itself.
        assert_eq!(s.delete_after_read_target(c2, 1, &[]).expect("t"), Some((id, c1)));
        assert_eq!(s.delete_after_read_target(c2, 0, &[]).expect("t"), Some((id, c2)));
        // Nothing that far back; an unread chapter is kept.
        assert_eq!(s.delete_after_read_target(c2, 2, &[]).expect("t"), None);
        assert_eq!(s.delete_after_read_target(c3, 0, &[]).expect("t"), None);
        // Bookmarked: kept. In a category that is never cleaned ("no category" is 0): kept.
        s.set_bookmarked(c1, true).expect("bookmark");
        assert_eq!(s.delete_after_read_target(c2, 1, &[]).expect("t"), None);
        assert_eq!(s.deletable(&[c1, c2], &[]).expect("d"), vec![c2]);
        assert_eq!(s.deletable(&[c2], &[0]).expect("d"), Vec::<i64>::new());
        // Not downloaded: nothing to delete.
        s.forget_files(&[c2]).expect("forget");
        assert_eq!(s.deletable(&[c2], &[]).expect("d"), Vec::<i64>::new());
    }
}
