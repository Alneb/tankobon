//! Download ahead: while a downloaded chapter is being read, which of the next chapters should download so that the
//! reader never runs into one that has not. Mihon also asks that the next chapter be downloaded already; here reading
//! from a download is enough, so that one fast reader does not end it for good.

use crate::{Store, StoreError};
use rusqlite::OptionalExtension;

/// A chapter after the one being read.
struct Next {
    id: i64,
    number: Option<f64>,
    scanlator: String,
    read: bool,
    downloaded: bool,
    /// In the queue, waiting or failed: never queued again from here (a failed one waits for the owner).
    queued: bool,
}

impl Store {
    /// The chapters to queue so the next `count` unread ones are downloaded, given that page `page` (from 0) of
    /// `chapter_id` is being read. None while it is too early to tell: less than a quarter of the chapter read.
    /// Empty when nothing is to be done, which includes chapters that are not read from a download.
    pub fn download_ahead_pick(&self, chapter_id: i64, page: i64, finished: bool, count: usize) -> Result<Option<Vec<i64>>, StoreError> {
        let current = self
            .conn
            .query_row(
                "SELECT c.series_id, c.source_order, c.page_count, COALESCE(c.scanlator, ''), s.chapter_view
                 FROM chapters c JOIN series s ON s.id = c.series_id
                 WHERE c.id = ?1 AND s.source != 0 AND c.file IS NOT NULL",
                [chapter_id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<String>>(4)?,
                    ))
                },
            )
            .optional()?;
        let Some((series, order, pages, scanlator, view)) = current else { return Ok(Some(Vec::new())) };
        let quarter = pages > 0 && page.saturating_add(1).saturating_mul(4) >= pages;
        if !finished && !quarter {
            return Ok(None);
        }
        let mut st = self.conn.prepare_cached(
            "SELECT id, number, COALESCE(scanlator, ''), read, file IS NOT NULL, id IN (SELECT chapter_id FROM downloads)
             FROM chapters WHERE series_id = ?1 AND (source_order, id) > (?2, ?3) ORDER BY source_order, id",
        )?;
        let next: Vec<Next> = st
            .query_map([series, order, chapter_id], |r| {
                Ok(Next {
                    id: r.get(0)?,
                    number: r.get(1)?,
                    scanlator: r.get(2)?,
                    read: r.get(3)?,
                    downloaded: r.get(4)?,
                    queued: r.get(5)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(Some(pick(&next, &scanlator, &excluded_scanlators(view.as_deref()), count)))
    }
}

/// The scanlators a series hides (`excluded` in its chapter view, which the web UI writes).
fn excluded_scanlators(view: Option<&str>) -> Vec<String> {
    let view: serde_json::Value = view.and_then(|v| serde_json::from_str(v).ok()).unwrap_or_default();
    view["excluded"].as_array().into_iter().flatten().filter_map(|s| s.as_str()).map(|s| s.trim().to_owned()).collect()
}

/// Walks `next` in reading order until `count` unread chapters are covered. Uploads of one number are one chapter: it
/// is covered when any of them is downloaded or queued, and otherwise the current scanlator's is taken, else the first.
fn pick(next: &[Next], scanlator: &str, excluded: &[String], count: usize) -> Vec<i64> {
    let shown: Vec<&Next> = next.iter().filter(|c| !excluded.iter().any(|e| e == c.scanlator.trim())).collect();
    let mut seen: Vec<f64> = Vec::new();
    let mut covered = 0;
    let mut out = Vec::new();
    for c in &shown {
        if covered == count {
            break;
        }
        let uploads: Vec<&Next> = match c.number {
            Some(n) if seen.contains(&n) => continue,
            Some(n) => {
                seen.push(n);
                shown.iter().copied().filter(|o| o.number == Some(n)).collect()
            }
            None => vec![c],
        };
        if uploads.iter().any(|o| o.read) {
            continue;
        }
        covered += 1;
        if !uploads.iter().any(|o| o.downloaded || o.queued) {
            out.push(uploads.iter().find(|o| o.scanlator == scanlator).unwrap_or(&uploads[0]).id);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::{RemoteChapterIn, RemoteSeriesIn, Store};

    fn ch(url: &str, n: f64, group: &str) -> RemoteChapterIn {
        RemoteChapterIn {
            url: url.into(),
            name: format!("Chapter {n}"),
            number: Some(n),
            scanlator: Some(group.into()),
            ..Default::default()
        }
    }

    /// Chapters 1, 2 (groups A and B), 3, 4, 5 in reading order; chapter 1 is downloaded, with 20 pages.
    fn store() -> (Store, i64, Vec<i64>) {
        let mut s = Store::memory().expect("store");
        let series = RemoteSeriesIn { url: "/a".into(), title: "A".into(), ..Default::default() };
        let list =
            [ch("/5", 5.0, "A"), ch("/4", 4.0, "A"), ch("/3", 3.0, "A"), ch("/2a", 2.0, "A"), ch("/2b", 2.0, "B"), ch("/1", 1.0, "A")];
        let id = s.sync_remote(7, &series, &list, true, 10).expect("sync").series_id;
        let ids: Vec<i64> = s.chapters(id).expect("chapters").iter().map(|c| c.id).collect();
        s.download_done(ids[0], "A", "1.cbz", 20).expect("done");
        (s, id, ids)
    }

    #[test]
    fn waits_for_a_quarter_of_the_chapter() {
        let (s, _, c) = store();
        assert_eq!(s.download_ahead_pick(c[0], 3, false, 1).expect("p"), None);
        assert_eq!(s.download_ahead_pick(c[0], 4, false, 1).expect("p").map(|v| v.len()), Some(1));
        assert_eq!(s.download_ahead_pick(c[0], 0, true, 1).expect("p").map(|v| v.len()), Some(1));
    }

    #[test]
    fn one_upload_per_number_and_only_what_is_missing() {
        let (mut s, _, c) = store();
        // c[1] is 2 by B, c[2] is 2 by A: the scanlator being read wins.
        assert_eq!(s.download_ahead_pick(c[0], 9, false, 2).expect("p"), Some(vec![c[2], c[3]]));
        // Downloaded, queued: covered. The other upload of 2 is not fetched too.
        s.download_done(c[1], "A", "2.cbz", 20).expect("done");
        s.enqueue(&[c[3]], 1).expect("queue");
        assert_eq!(s.download_ahead_pick(c[0], 9, false, 3).expect("p"), Some(vec![c[4]]));
        // Read chapters do not count towards the number kept ahead.
        s.set_read(&[c[3]], true).expect("read");
        assert_eq!(s.download_ahead_pick(c[0], 9, false, 3).expect("p"), Some(vec![c[4], c[5]]));
    }

    #[test]
    fn leaves_hidden_scanlators_and_online_reading_alone() {
        let (s, id, c) = store();
        s.set_chapter_view(id, r#"{"excluded":["A"]}"#).expect("view");
        assert_eq!(s.download_ahead_pick(c[0], 9, false, 5).expect("p"), Some(vec![c[1]]));
        // Read online, not from a download: nothing.
        assert_eq!(s.download_ahead_pick(c[1], 9, true, 5).expect("p"), Some(vec![]));
    }
}
