//! Series and chapters as flat rows with everything counted, for the Suwayomi API: its clients ask for any mix of
//! fields, by any of a few conditions. Also the series a source's listing named, which that API must give an id.

use crate::library::id_list;
use crate::{ChapterRow, RemoteSeriesIn, Store, StoreError};
use rusqlite::params;

/// Which series to list; every condition that is set must hold.
#[derive(Clone, Copy, Debug, Default)]
pub struct SeriesWant {
    pub id: Option<i64>,
    pub in_library: Option<bool>,
    pub source: Option<i64>,
    /// 0 is "no category".
    pub category: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct SeriesRow {
    pub id: i64,
    pub source: i64,
    pub url: String,
    pub title: String,
    pub author: Option<String>,
    pub artist: Option<String>,
    pub description: Option<String>,
    pub genres: Vec<String>,
    pub status: String,
    pub in_library: bool,
    pub added_at: Option<i64>,
    /// When its source was last asked about it (None: only a listing named it, or it is a local series).
    pub checked_at: Option<i64>,
    pub chapters: i64,
    pub unread: i64,
    pub downloaded: i64,
    pub bookmarked: i64,
    pub categories: Vec<i64>,
}

/// Which chapters to list; every condition that is set must hold.
#[derive(Clone, Copy, Debug, Default)]
pub struct ChapterWant {
    pub id: Option<i64>,
    pub series: Option<i64>,
    pub read: Option<bool>,
    pub downloaded: Option<bool>,
    pub bookmarked: Option<bool>,
    pub in_library: Option<bool>,
}

#[derive(Debug)]
pub struct ListedChapter {
    pub series_id: i64,
    /// Its series' source.
    pub source: i64,
    /// Its place in its series' reading order, from 1 (Suwayomi's `sourceOrder`).
    pub place: i64,
    pub row: ChapterRow,
}

/// Chapters the index shows: a local chapter whose file is gone is kept for its progress, but hidden.
const SHOWN: &str = "(s.source != 0 OR c.file IS NOT NULL)";

impl Store {
    pub fn series_rows(&self, want: &SeriesWant) -> Result<Vec<SeriesRow>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT s.id, s.source, s.url, s.title, s.author, s.artist, s.description, s.genres, s.status, s.in_library,
                    s.added_at, s.checked_at,
                    COUNT(c.id), COALESCE(SUM(c.read = 0), 0), COALESCE(SUM(c.file IS NOT NULL), 0), COALESCE(SUM(c.bookmarked), 0),
                    (SELECT group_concat(category_id) FROM series_categories WHERE series_id = s.id)
             FROM series s LEFT JOIN chapters c ON c.series_id = s.id AND {SHOWN}
             WHERE (?1 IS NULL OR s.id = ?1) AND (?2 IS NULL OR s.in_library = ?2) AND (?3 IS NULL OR s.source = ?3)
               AND (?4 IS NULL
                    OR (?4 = 0 AND NOT EXISTS (SELECT 1 FROM series_categories WHERE series_id = s.id))
                    OR EXISTS (SELECT 1 FROM series_categories WHERE series_id = s.id AND category_id = ?4))
             GROUP BY s.id ORDER BY s.id"
        ))?;
        let rows = st.query_map(params![want.id, want.in_library, want.source, want.category], |r| {
            Ok(SeriesRow {
                id: r.get(0)?,
                source: r.get(1)?,
                url: r.get(2)?,
                title: r.get(3)?,
                author: r.get(4)?,
                artist: r.get(5)?,
                description: r.get(6)?,
                genres: r.get::<_, String>(7)?.split(',').map(str::trim).filter(|g| !g.is_empty()).map(str::to_owned).collect(),
                status: r.get(8)?,
                in_library: r.get(9)?,
                added_at: r.get(10)?,
                checked_at: r.get(11)?,
                chapters: r.get(12)?,
                unread: r.get(13)?,
                downloaded: r.get(14)?,
                bookmarked: r.get(15)?,
                categories: id_list(r.get::<_, Option<String>>(16)?.as_deref()),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Chapters, by series and then in reading order.
    pub fn chapter_rows(&self, want: &ChapterWant) -> Result<Vec<ListedChapter>, StoreError> {
        // Places are counted within whole series, before the conditions leave chapters out.
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT id, url, name, number, number_label, volume, scanlator, uploaded_at, fetched_at, downloaded, page_count,
                    read, bookmarked, last_page, last_read_at, series_id, place, source
             FROM (SELECT c.*, c.file IS NOT NULL AS downloaded, s.in_library AS in_library, s.source AS source,
                          ROW_NUMBER() OVER (PARTITION BY c.series_id ORDER BY c.source_order, c.id) AS place
                   FROM chapters c JOIN series s ON s.id = c.series_id
                   WHERE {SHOWN} AND (?1 IS NULL OR c.series_id = ?1)
                     AND (?2 IS NULL OR c.series_id = (SELECT series_id FROM chapters WHERE id = ?2)))
             WHERE (?2 IS NULL OR id = ?2) AND (?3 IS NULL OR read = ?3) AND (?4 IS NULL OR downloaded = ?4)
               AND (?5 IS NULL OR bookmarked = ?5) AND (?6 IS NULL OR in_library = ?6)
             ORDER BY series_id, place"
        ))?;
        let rows = st.query_map(params![want.series, want.id, want.read, want.downloaded, want.bookmarked, want.in_library], |r| {
            Ok(ListedChapter {
                series_id: r.get(15)?,
                source: r.get(17)?,
                place: r.get(16)?,
                row: ChapterRow {
                    id: r.get(0)?,
                    url: r.get(1)?,
                    name: r.get(2)?,
                    number: r.get(3)?,
                    number_label: r.get(4)?,
                    volume: r.get(5)?,
                    scanlator: r.get(6)?,
                    uploaded_at: r.get(7)?,
                    fetched_at: r.get(8)?,
                    downloaded: r.get(9)?,
                    page_count: r.get(10)?,
                    read: r.get(11)?,
                    bookmarked: r.get(12)?,
                    last_page: r.get(13)?,
                    last_read_at: r.get(14)?,
                },
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Gives every series a source's listing named an id, in the listing's order. New ones are kept out of the library
    /// and count as never asked about; what is known of the others is not overwritten by a listing's few words.
    pub fn remember_listed(&mut self, source: i64, listed: &[RemoteSeriesIn]) -> Result<Vec<i64>, StoreError> {
        if source == crate::LOCAL {
            return Err(StoreError::Invalid("the library folder is not an online source".into()));
        }
        let tx = self.conn.transaction()?;
        let mut ids = Vec::with_capacity(listed.len());
        for s in listed {
            let title = if s.title.trim().is_empty() { s.url.as_str() } else { s.title.trim() };
            ids.push(tx.query_row(
                "INSERT INTO series (source, url, title, thumbnail_url, memo) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (source, url) DO UPDATE SET thumbnail_url = COALESCE(series.thumbnail_url, excluded.thumbnail_url)
                 RETURNING id",
                params![source, s.url, title, s.thumbnail_url, s.memo],
                |r| r.get(0),
            )?);
        }
        tx.commit()?;
        Ok(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RemoteChapterIn;

    fn named(url: &str, title: &str) -> RemoteSeriesIn {
        RemoteSeriesIn { url: url.into(), title: title.into(), ..Default::default() }
    }

    #[test]
    fn a_listing_gives_ids_and_overwrites_nothing() {
        let mut s = Store::memory().expect("store");
        let ch = [RemoteChapterIn { url: "/c1".into(), name: "Chapter 1".into(), ..Default::default() }];
        let known = s.sync_remote(7, &named("/a", "Alpha"), &ch, true, 10).expect("sync").series_id;
        let ids = s.remember_listed(7, &[named("/b", "Beta"), named("/a", "ALPHA!")]).expect("listed");
        assert_eq!(ids[1], known);
        assert_eq!(s.remember_listed(7, &[named("/b", "Beta")]).expect("again"), vec![ids[0]]);
        let rows = s.series_rows(&SeriesWant::default()).expect("rows");
        assert_eq!(
            rows.iter().map(|r| (r.title.as_str(), r.in_library, r.checked_at.is_some())).collect::<Vec<_>>(),
            [("Alpha", true, true), ("Beta", false, false)]
        );
        assert!(s.remember_listed(crate::LOCAL, &[]).is_err());
    }

    #[test]
    fn rows_by_condition_with_places_from_the_whole_series() {
        let mut s = Store::memory().expect("store");
        let ch: Vec<_> = [3, 2, 1]
            .iter()
            .map(|n| RemoteChapterIn { url: format!("/c{n}"), name: format!("Chapter {n}"), ..Default::default() })
            .collect();
        let a = s.sync_remote(7, &named("/a", "A"), &ch, true, 10).expect("sync").series_id;
        s.sync_remote(7, &named("/b", "B"), &ch, false, 10).expect("sync");
        let ids: Vec<i64> = s.chapters(a).expect("c").iter().map(|c| c.id).collect();
        s.set_read(&ids[..1], true).expect("read");
        s.download_done(ids[1], "A", "2.cbz", 9).expect("done");
        let cat = s.create_category("Weekly").expect("category");

        let row = |w: SeriesWant| s.series_rows(&w).expect("rows");
        let all = row(SeriesWant { in_library: Some(true), ..Default::default() });
        assert_eq!((all.len(), all[0].chapters, all[0].unread, all[0].downloaded), (1, 3, 2, 1));
        assert_eq!(row(SeriesWant { category: Some(cat), ..Default::default() }).len(), 0);
        assert_eq!(row(SeriesWant { category: Some(0), ..Default::default() }).len(), 2);

        let unread = s.chapter_rows(&ChapterWant { series: Some(a), read: Some(false), ..Default::default() }).expect("rows");
        assert_eq!(unread.iter().map(|c| (c.row.id, c.place)).collect::<Vec<_>>(), [(ids[1], 2), (ids[2], 3)]);
        let one = s.chapter_rows(&ChapterWant { id: Some(ids[2]), ..Default::default() }).expect("rows");
        assert_eq!((one.len(), one[0].place), (1, 3));
        assert_eq!(s.chapter_rows(&ChapterWant { in_library: Some(true), ..Default::default() }).expect("rows").len(), 3);
        assert_eq!(s.chapter_rows(&ChapterWant { downloaded: Some(true), ..Default::default() }).expect("rows").len(), 1);
    }
}
