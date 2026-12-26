//! Library updates: which online series to ask their source about, when each is next worth asking, and which new
//! chapters download on their own. The rules are Mihon's and Suwayomi's (`docs/private/IDEAS.md`, Library update and
//! Auto-download):
//! - Categories decide what updates and what downloads (exclude wins; an empty include list means every category;
//!   category 0 is "no category").
//! - Optional skips (completed, has unread chapters, not started, not expected yet) each say why.
//! - A series' release interval is the median gap between its last 10 release days (1 to 28 days); it is next worth
//!   asking about one interval after its last release (and until half an interval after that, in case it is late),
//!   and the interval doubles after every 4 missed releases.
//! - New chapters never download on a series' first fetch, only when they arrive in a series already in the library.

use crate::{Store, StoreError};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

const DAY: i64 = 86_400;
/// The longest a release interval grows, in days.
pub const MAX_INTERVAL: i64 = 28;
/// Interval used until a series has two release days to measure.
const DEFAULT_INTERVAL: i64 = 7;
/// A series is checked when its next release is expected within this long.
const WINDOW: i64 = DAY;

/// The owner's update and auto-download settings (kept as JSON in `settings`, key [`UpdateSettings::KEY`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// How often the library updates on its own, in hours; 0 is never. At least [`UpdateSettings::MIN_HOURS`].
    pub interval_hours: u32,
    /// Categories that update (empty: all). 0 is "no category".
    pub include: Vec<i64>,
    /// Categories that never update; wins over `include`.
    pub exclude: Vec<i64>,
    pub skip_completed: bool,
    pub skip_unread: bool,
    pub skip_not_started: bool,
    /// Skip series whose next release is not expected yet (their release interval says so).
    pub smart: bool,
    /// New chapters download on their own.
    pub auto_download: bool,
    pub download_include: Vec<i64>,
    pub download_exclude: Vec<i64>,
    /// Not a chapter whose number you already read (under another group or upload).
    pub download_new_only: bool,
    /// Only for series with nothing else left to read.
    pub download_if_caught_up: bool,
    /// At most this many per series per update; 0 is no limit.
    pub download_limit: u32,
    /// Reading a downloaded chapter keeps this many unread chapters after it downloaded; 0 is off.
    pub download_ahead: u32,
    /// Delete a downloaded chapter once read: the one this many places before the chapter just finished (0: that
    /// chapter itself). None: never.
    pub delete_after_read: Option<u32>,
    /// Marking chapters read by hand deletes their downloads too (with the same rules).
    pub delete_on_mark_read: bool,
    /// Categories whose series are never cleaned (0 is "no category").
    pub delete_exclude: Vec<i64>,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        UpdateSettings {
            interval_hours: 24,
            include: Vec::new(),
            exclude: Vec::new(),
            skip_completed: true,
            skip_unread: false,
            skip_not_started: false,
            smart: true,
            auto_download: false,
            download_include: Vec::new(),
            download_exclude: Vec::new(),
            download_new_only: true,
            download_if_caught_up: false,
            download_limit: 0,
            download_ahead: 0,
            delete_after_read: None,
            delete_on_mark_read: false,
            delete_exclude: Vec::new(),
        }
    }
}

impl UpdateSettings {
    pub const KEY: &str = "library_update";
    pub const MIN_HOURS: u32 = 6;

    /// The same settings with numbers brought into range.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        if self.interval_hours != 0 {
            self.interval_hours = self.interval_hours.clamp(Self::MIN_HOURS, 24 * 30);
        }
        self.download_limit = self.download_limit.min(1000);
        self.download_ahead = self.download_ahead.min(20);
        self.delete_after_read = self.delete_after_read.map(|n| n.min(5));
        for v in [&mut self.include, &mut self.exclude, &mut self.download_include, &mut self.download_exclude, &mut self.delete_exclude] {
            v.sort_unstable();
            v.dedup();
            v.truncate(500);
        }
        self
    }
}

/// Categories `cats` pass `include`/`exclude` (exclude wins; empty include is all).
fn passes(cats: &[i64], include: &[i64], exclude: &[i64]) -> bool {
    !cats.iter().any(|c| exclude.contains(c)) && (include.is_empty() || cats.iter().any(|c| include.contains(c)))
}

/// A series to ask its source about.
#[derive(Clone, Debug, Serialize)]
pub struct Candidate {
    pub id: i64,
    #[serde(serialize_with = "crate::extensions::as_string")]
    pub source: i64,
    pub url: String,
    pub title: String,
    pub memo: Option<String>,
    pub thumbnail_url: Option<String>,
}

/// A series an update left alone, and why: `completed`, `unread`, `not_started` or `not_expected` (then `until` is
/// when its next release is expected).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Skipped {
    pub series_id: i64,
    pub title: String,
    pub reason: String,
    pub until: Option<i64>,
}

/// From a series' release times (seconds, any order) and an interval set by hand (days), its release interval in
/// days and when it is next worth asking about (None: no release known, always ask).
pub fn next_check(releases: &[i64], set_interval: Option<i64>, now: i64) -> (i64, Option<i64>) {
    let mut days: Vec<i64> = releases.iter().filter(|&&t| t > 0).map(|t| t.min(&now) / DAY).collect();
    days.sort_unstable_by(|a, b| b.cmp(a));
    days.dedup();
    days.truncate(10);
    let interval = set_interval
        .unwrap_or_else(|| {
            let mut gaps: Vec<i64> = days.windows(2).map(|w| w[0] - w[1]).collect();
            gaps.sort_unstable();
            gaps.get(gaps.len() / 2).copied().unwrap_or(DEFAULT_INTERVAL)
        })
        .clamp(1, MAX_INTERVAL);
    let Some(&last) = days.first() else { return (interval, None) };
    // Step from the last release one interval at a time. A release is awaited until half an interval after it was
    // due (it may be late); every 4 releases that did not come, the interval doubles.
    let (mut t, mut step, mut missed) = (last * DAY, interval, 0u32);
    while t + step * DAY + step * DAY / 2 <= now {
        t += step * DAY;
        missed += 1;
        if missed.is_multiple_of(4) {
            step = (step * 2).min(MAX_INTERVAL);
        }
    }
    (interval, Some(t + step * DAY))
}

/// Works out series `id`'s release interval and next check from its chapters (inside the sync's transaction).
pub(crate) fn schedule(conn: &Connection, id: i64, now: i64) -> Result<(), StoreError> {
    let set: i64 = conn.query_row("SELECT fetch_interval FROM series WHERE id = ?1", [id], |r| r.get(0))?;
    let releases: Vec<i64> = {
        let mut st = conn
            .prepare_cached("SELECT COALESCE(uploaded_at, fetched_at) AS t FROM chapters WHERE series_id = ?1 ORDER BY t DESC LIMIT 100")?;
        st.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?
    };
    let (interval, next) = next_check(&releases, (set < 0).then_some(-set), now);
    conn.execute(
        "UPDATE series SET fetch_interval = CASE WHEN fetch_interval < 0 THEN fetch_interval ELSE ?2 END, next_update = ?3 WHERE id = ?1",
        params![id, interval, next],
    )?;
    Ok(())
}

pub(crate) fn categories_of(text: Option<String>) -> Vec<i64> {
    let v: Vec<i64> = text.as_deref().unwrap_or("").split(',').filter_map(|c| c.parse().ok()).collect();
    if v.is_empty() { vec![0] } else { v }
}

impl Store {
    /// The online series of the library an update asks about, and the ones it skips with their reasons. With
    /// `category` only that category's series, and the category lists of the settings do not apply (Mihon's
    /// "update this category").
    pub fn update_candidates(
        &self,
        rules: &UpdateSettings,
        category: Option<i64>,
        now: i64,
    ) -> Result<(Vec<Candidate>, Vec<Skipped>), StoreError> {
        let mut st = self.conn.prepare(
            "SELECT s.id, s.source, s.url, s.title, s.memo, s.thumbnail_url, s.status, s.next_update,
                    (SELECT group_concat(category_id) FROM series_categories WHERE series_id = s.id),
                    (SELECT COUNT(*) FROM chapters WHERE series_id = s.id AND read = 0),
                    (SELECT COUNT(*) FROM chapters WHERE series_id = s.id AND (read = 1 OR last_page > 0))
             FROM series s WHERE s.in_library = 1 AND s.source != 0 ORDER BY s.title COLLATE NOCASE",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                Candidate { id: r.get(0)?, source: r.get(1)?, url: r.get(2)?, title: r.get(3)?, memo: r.get(4)?, thumbnail_url: r.get(5)? },
                r.get::<_, String>(6)?,
                r.get::<_, Option<i64>>(7)?,
                categories_of(r.get(8)?),
                r.get::<_, i64>(9)?,
                r.get::<_, i64>(10)?,
            ))
        })?;
        let (mut take, mut skip) = (Vec::new(), Vec::new());
        for row in rows {
            let (c, status, next, cats, unread, started) = row?;
            let wanted = match category {
                Some(k) => cats.contains(&k),
                None => passes(&cats, &rules.include, &rules.exclude),
            };
            if !wanted {
                continue;
            }
            let reason = if rules.skip_completed && status == "completed" {
                Some(("completed", None))
            } else if rules.skip_unread && unread > 0 {
                Some(("unread", None))
            } else if rules.skip_not_started && started == 0 {
                Some(("not_started", None))
            } else if rules.smart && next.is_some_and(|t| t > now + WINDOW) {
                Some(("not_expected", next))
            } else {
                None
            };
            match reason {
                Some((why, until)) => skip.push(Skipped { series_id: c.id, title: c.title, reason: why.into(), until }),
                None => take.push(c),
            }
        }
        Ok((take, skip))
    }

    /// Which of a series' new chapters (`new`, ids) download on their own, oldest first: by the series' own choice,
    /// else by the settings and its categories.
    pub fn auto_download_pick(&self, series_id: i64, new: &[i64], rules: &UpdateSettings) -> Result<Vec<i64>, StoreError> {
        if new.is_empty() {
            return Ok(Vec::new());
        }
        let Some((own, cats)) = self
            .conn
            .query_row(
                "SELECT auto_download, (SELECT group_concat(category_id) FROM series_categories WHERE series_id = s.id)
                 FROM series s WHERE id = ?1 AND source != 0",
                [series_id],
                |r| Ok((r.get::<_, Option<bool>>(0)?, categories_of(r.get(1)?))),
            )
            .optional()?
        else {
            return Ok(Vec::new());
        };
        let on = own.unwrap_or_else(|| rules.auto_download && passes(&cats, &rules.download_include, &rules.download_exclude));
        if !on {
            return Ok(Vec::new());
        }
        let mut st = self
            .conn
            .prepare_cached("SELECT id, number, read, file IS NOT NULL FROM chapters WHERE series_id = ?1 ORDER BY source_order, id")?;
        let all: Vec<(i64, Option<f64>, bool, bool)> =
            st.query_map([series_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
        if rules.download_if_caught_up && all.iter().any(|c| !c.2 && !new.contains(&c.0)) {
            return Ok(Vec::new());
        }
        let read_numbers: Vec<f64> = all.iter().filter(|c| c.2).filter_map(|c| c.1).collect();
        let limit = if rules.download_limit == 0 { usize::MAX } else { rules.download_limit as usize };
        Ok(all
            .iter()
            .filter(|c| new.contains(&c.0) && !c.2 && !c.3)
            .filter(|c| !rules.download_new_only || c.1.is_none_or(|n| !read_numbers.contains(&n)))
            .map(|c| c.0)
            .take(limit)
            .collect())
    }

    /// A series' own auto-download choice: None follows its categories.
    pub fn set_auto_download(&self, series_id: i64, on: Option<bool>) -> Result<bool, StoreError> {
        Ok(self.conn.execute("UPDATE series SET auto_download = ?2 WHERE id = ?1 AND source != 0", params![series_id, on])? > 0)
    }

    /// Sets a series' release interval by hand (days), or gives it back to the measured one (None).
    pub fn set_fetch_interval(&mut self, series_id: i64, days: Option<i64>, now: i64) -> Result<bool, StoreError> {
        let tx = self.conn.transaction()?;
        let n = tx.execute(
            "UPDATE series SET fetch_interval = ?2 WHERE id = ?1 AND source != 0",
            params![series_id, days.map_or(0, |d| -d.clamp(1, MAX_INTERVAL))],
        )?;
        if n > 0 {
            schedule(&tx, series_id, now)?;
        }
        tx.commit()?;
        Ok(n > 0)
    }

    /// Unread chapters in Updates that arrived after `since`: the badge on Updates.
    pub fn unseen_updates(&self, since: i64) -> Result<i64, StoreError> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM chapters c JOIN series s ON s.id = c.series_id
             WHERE s.in_library = 1 AND (s.source != 0 OR c.file IS NOT NULL) AND c.fetched_at > COALESCE(s.added_at, 0)
               AND c.fetched_at > ?1 AND c.read = 0",
            [since],
            |r| r.get(0),
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RemoteChapterIn, RemoteSeriesIn};

    const D: i64 = DAY;

    #[test]
    fn interval_is_the_median_gap_and_backs_off() {
        // Weekly releases, last one 2 days ago: next one in 5 days.
        let now = 100 * D;
        let weekly: Vec<i64> = (0..6).map(|k| (98 - 7 * k) * D + 3600).collect();
        assert_eq!(next_check(&weekly, None, now), (7, Some(105 * D)));
        // Same releases, 30 days later: 4 missed weeks, so the step doubled after the 4th.
        let (iv, next) = next_check(&weekly, None, 130 * D);
        assert_eq!((iv, next), (7, Some((98 + 28 + 14) * D)));
        // Several chapters on one day count once; one release day: the default interval.
        assert_eq!(next_check(&[50 * D, 50 * D + 60], None, 51 * D), (7, Some(57 * D)));
        // Nothing known: always ask. Set by hand: that interval.
        assert_eq!(next_check(&[], None, now).1, None);
        assert_eq!(next_check(&weekly, Some(2), now), (2, Some(100 * D)));
        // A long hiatus never makes the step longer than 28 days.
        let (_, far) = next_check(&[D], Some(1), 4000 * D);
        assert!(far.is_some_and(|t| t > 3986 * D && t <= 4028 * D));
        // A release a day late is still awaited (checked), not put off a whole interval.
        assert_eq!(next_check(&weekly, None, 106 * D).1, Some(105 * D));
    }

    fn ch(url: &str, n: f64, day: i64) -> RemoteChapterIn {
        RemoteChapterIn { url: url.into(), name: format!("Chapter {n}"), number: Some(n), uploaded_at: Some(day * D), ..Default::default() }
    }

    fn series(url: &str, status: &str) -> RemoteSeriesIn {
        RemoteSeriesIn { url: url.into(), title: url.trim_start_matches('/').into(), status: status.into(), ..Default::default() }
    }

    #[test]
    fn candidates_skip_with_reasons() {
        let mut s = Store::memory().expect("store");
        let now = 100 * D;
        let weekly = [ch("/c3", 3.0, 99), ch("/c2", 2.0, 92), ch("/c1", 1.0, 85)];
        let a = s.sync_remote(7, &series("/a", "ongoing"), &weekly, true, now).expect("a").series_id;
        let done = s.sync_remote(7, &series("/b", "completed"), &weekly, true, now).expect("b").series_id;
        let late = s.sync_remote(7, &series("/c", "ongoing"), &[ch("/x2", 2.0, 93), ch("/x1", 1.0, 86)], true, now).expect("c");
        // Not in the library: never asked.
        s.sync_remote(7, &series("/d", "ongoing"), &weekly, false, now).expect("d");
        let rules = UpdateSettings::default();
        let (take, skip) = s.update_candidates(&rules, None, now).expect("candidates");
        assert_eq!(take.iter().map(|c| c.id).collect::<Vec<_>>(), [late.series_id]);
        let reasons: Vec<(i64, &str)> = skip.iter().map(|k| (k.series_id, k.reason.as_str())).collect();
        assert_eq!(reasons, [(a, "not_expected"), (done, "completed")]);
        assert_eq!(skip[0].until, Some(106 * D));

        // Category rules: exclude wins; a category run takes only that category and ignores the lists.
        let cat = s.create_category("Weekly").expect("category");
        s.set_series_categories(&[a], &[cat], &[]).expect("put");
        let rules = UpdateSettings { smart: false, skip_completed: false, exclude: vec![cat], ..UpdateSettings::default() };
        let ids = |v: Vec<Candidate>| v.into_iter().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(ids(s.update_candidates(&rules, None, now).expect("c").0), [done, late.series_id]);
        assert_eq!(ids(s.update_candidates(&rules, Some(cat), now).expect("c").0), [a]);
        let only = UpdateSettings { include: vec![0], ..rules };
        assert_eq!(ids(s.update_candidates(&only, None, now).expect("c").0), [done, late.series_id]);
    }

    #[test]
    fn auto_download_follows_rules() {
        let mut s = Store::memory().expect("store");
        let first = [ch("/c2", 2.0, 10), ch("/c1", 1.0, 3)];
        let r = s.sync_remote(7, &series("/a", "ongoing"), &first, true, 20 * D).expect("add");
        // The first fetch is the back catalogue, never news.
        assert!(!r.was_in_library);
        let id = r.series_id;
        let list = s.chapters(id).expect("chapters");
        s.set_progress(list[0].id, crate::Progress { page: 1, finished: true, now: 21 * D, ..Default::default() }).expect("read");
        // Chapter 3 arrives, plus a re-scan of chapter 1 by another group.
        let next = [ch("/c3", 3.0, 24), ch("/c1b", 1.0, 24), ch("/c2", 2.0, 10), ch("/c1", 1.0, 3)];
        let r = s.sync_remote(7, &series("/a", "ongoing"), &next, false, 25 * D).expect("update");
        assert!(r.was_in_library);
        assert_eq!(r.new_ids.len(), 2);
        let off = UpdateSettings::default();
        assert!(s.auto_download_pick(id, &r.new_ids, &off).expect("pick").is_empty());
        let on = UpdateSettings { auto_download: true, ..UpdateSettings::default() };
        let picked = s.auto_download_pick(id, &r.new_ids, &on).expect("pick");
        let names: Vec<String> =
            picked.iter().map(|c| s.chapters(id).expect("c").into_iter().find(|x| x.id == *c).expect("x").name).collect();
        assert_eq!(names, ["Chapter 3"]);
        // Chapter 2 is unread: "only when caught up" downloads nothing.
        let caught_up = UpdateSettings { download_if_caught_up: true, ..on.clone() };
        assert!(s.auto_download_pick(id, &r.new_ids, &caught_up).expect("pick").is_empty());
        // The series' own choice wins either way.
        s.set_auto_download(id, Some(false)).expect("never");
        assert!(s.auto_download_pick(id, &r.new_ids, &on).expect("pick").is_empty());
        s.set_auto_download(id, Some(true)).expect("always");
        assert_eq!(s.auto_download_pick(id, &r.new_ids, &off).expect("pick").len(), 1);
        let all = UpdateSettings { download_new_only: false, download_limit: 5, ..off };
        assert_eq!(s.auto_download_pick(id, &r.new_ids, &all).expect("pick").len(), 2);
        // The unseen badge counts unread chapters that arrived after the last look.
        assert_eq!(s.unseen_updates(24 * D).expect("unseen"), 2);
        assert_eq!(s.unseen_updates(25 * D).expect("unseen"), 0);
    }
}
