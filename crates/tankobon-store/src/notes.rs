//! What was written on pages with a pen (the Android app). A page's strokes are the app's own JSON, kept as they come.
//! Each device says when it wrote a page, and the newest page stays: a wiped one is kept as an empty list, so that a
//! device that still has the old one learns of it.

use rusqlite::params;
use serde::Serialize;
use serde_json::Value;

use crate::{Store, StoreError};

#[derive(Debug, Serialize)]
pub struct PageNotes {
    /// Goes up with every change; a device asks for what came after the last it saw.
    pub seq: i64,
    pub chapter_id: i64,
    pub page: i64,
    /// When it was written, in milliseconds since 1970, by the device's clock.
    pub at: i64,
    pub strokes: Value,
    pub chapter: String,
    pub series_id: i64,
    pub series: String,
}

impl Store {
    /// Keeps a page, unless what is here is newer. `None`: there is no such chapter.
    pub fn set_page_notes(&self, chapter: i64, page: i64, at: i64, strokes: &[Value]) -> Result<Option<bool>, StoreError> {
        let there: bool = self.conn.query_row("SELECT EXISTS(SELECT 1 FROM chapters WHERE id = ?1)", [chapter], |r| r.get(0))?;
        if !there {
            return Ok(None);
        }
        // Replaced, not updated: the row gets a new `seq`.
        let n = self.conn.execute(
            "INSERT OR REPLACE INTO page_notes (chapter_id, page, at, strokes)
             SELECT ?1, ?2, ?3, ?4 WHERE NOT EXISTS (SELECT 1 FROM page_notes WHERE chapter_id = ?1 AND page = ?2 AND at >= ?3)",
            params![chapter, page, at, Value::from(strokes).to_string()],
        )?;
        Ok(Some(n == 1))
    }

    /// The pages changed after `since`, oldest change first, and the newest `seq` there is.
    pub fn page_notes(&self, since: i64, limit: usize) -> Result<(Vec<PageNotes>, i64), StoreError> {
        let mut st = self.conn.prepare(
            "SELECT n.seq, n.chapter_id, n.page, n.at, n.strokes, c.name, s.id, s.title
             FROM page_notes n JOIN chapters c ON c.id = n.chapter_id JOIN series s ON s.id = c.series_id
             WHERE n.seq > ?1 ORDER BY n.seq LIMIT ?2",
        )?;
        let rows = st.query_map(params![since, i64::try_from(limit).unwrap_or(i64::MAX)], |r| {
            let strokes: String = r.get(4)?;
            Ok(PageNotes {
                seq: r.get(0)?,
                chapter_id: r.get(1)?,
                page: r.get(2)?,
                at: r.get(3)?,
                strokes: serde_json::from_str(&strokes)
                    .map_err(|e| rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e)))?,
                chapter: r.get(5)?,
                series_id: r.get(6)?,
                series: r.get(7)?,
            })
        })?;
        let latest = self.conn.query_row("SELECT COALESCE(MAX(seq), 0) FROM page_notes", [], |r| r.get(0))?;
        Ok((rows.collect::<Result<_, _>>()?, latest))
    }
}
