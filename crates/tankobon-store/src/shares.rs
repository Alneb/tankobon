//! Guest links (`/s/<token>`): one series each, read online and (when allowed) downloaded, with an optional
//! password and an expiry. The token is the link's only secret; the server makes it. Passwords arrive here already
//! hashed: the store never sees one in the clear.

use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;

use crate::{Store, StoreError};

#[derive(Clone, Debug, Serialize)]
pub struct Share {
    pub token: String,
    pub series_id: i64,
    pub series_title: String,
    /// The password's PHC hash; never sent to anyone (`has_password` says whether there is one).
    #[serde(skip)]
    pub password: Option<String>,
    pub has_password: bool,
    pub download: bool,
    pub expires_at: Option<i64>,
    pub created_at: i64,
    pub visits: i64,
    pub last_visit: Option<i64>,
}

impl Share {
    /// Gone for guests: past its expiry.
    pub fn expired(&self, now: i64) -> bool {
        self.expires_at.is_some_and(|e| e <= now)
    }
}

pub struct NewShare {
    pub token: String,
    pub series_id: i64,
    pub password: Option<String>,
    pub download: bool,
    pub expires_at: Option<i64>,
}

/// A change to a share; `None` leaves that part as it is.
#[derive(Default)]
pub struct SharePatch {
    /// `Some(None)` removes the password.
    pub password: Option<Option<String>>,
    pub download: Option<bool>,
    /// `Some(None)`: never expires.
    pub expires_at: Option<Option<i64>>,
}

const COLS: &str = "sh.token, sh.series_id, s.title, sh.password, sh.download, sh.expires_at, sh.created_at, sh.visits, sh.last_visit";

fn row(r: &Row) -> rusqlite::Result<Share> {
    let password: Option<String> = r.get(3)?;
    Ok(Share {
        token: r.get(0)?,
        series_id: r.get(1)?,
        series_title: r.get(2)?,
        has_password: password.is_some(),
        password,
        download: r.get(4)?,
        expires_at: r.get(5)?,
        created_at: r.get(6)?,
        visits: r.get(7)?,
        last_visit: r.get(8)?,
    })
}

impl Store {
    pub fn create_share(&self, new: &NewShare, now: i64) -> Result<Share, StoreError> {
        let exists: bool = self.conn.query_row("SELECT EXISTS(SELECT 1 FROM series WHERE id = ?1)", [new.series_id], |r| r.get(0))?;
        if !exists {
            return Err(StoreError::Invalid("no such series".into()));
        }
        self.conn.execute(
            "INSERT INTO shares (token, series_id, password, download, expires_at, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![new.token, new.series_id, new.password, new.download, new.expires_at, now],
        )?;
        self.share(&new.token)?.ok_or_else(|| StoreError::Invalid("share vanished".into()))
    }

    /// One share, expired or not (the caller decides what an expired one means).
    pub fn share(&self, token: &str) -> Result<Option<Share>, StoreError> {
        Ok(self
            .conn
            .query_row(&format!("SELECT {COLS} FROM shares sh JOIN series s ON s.id = sh.series_id WHERE sh.token = ?1"), [token], row)
            .optional()?)
    }

    /// Every share, or one series' shares; newest first.
    pub fn shares(&self, series: Option<i64>) -> Result<Vec<Share>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT {COLS} FROM shares sh JOIN series s ON s.id = sh.series_id
             WHERE ?1 IS NULL OR sh.series_id = ?1 ORDER BY sh.created_at DESC, sh.token"
        ))?;
        Ok(st.query_map([series], row)?.collect::<Result<_, _>>()?)
    }

    /// Changes a share; false when there is no such share.
    pub fn update_share(&self, token: &str, p: &SharePatch) -> Result<bool, StoreError> {
        let Some(old) = self.share(token)? else { return Ok(false) };
        let password = p.password.clone().unwrap_or(old.password);
        let download = p.download.unwrap_or(old.download);
        let expires = p.expires_at.unwrap_or(old.expires_at);
        self.conn.execute(
            "UPDATE shares SET password = ?2, download = ?3, expires_at = ?4 WHERE token = ?1",
            params![token, password, download, expires],
        )?;
        Ok(true)
    }

    pub fn delete_share(&self, token: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute("DELETE FROM shares WHERE token = ?1", [token])? > 0)
    }

    /// A guest opened the link (counted once per page load, not per image).
    pub fn share_visited(&self, token: &str, now: i64) -> Result<(), StoreError> {
        self.conn.execute("UPDATE shares SET visits = visits + 1, last_visit = ?2 WHERE token = ?1", params![token, now])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store_with_series() -> (Store, i64) {
        let s = Store::memory().expect("store");
        s.conn.execute("INSERT INTO series (source, url, title, added_at) VALUES (0, 'Alpha', 'Alpha', 1)", []).expect("series");
        let id = s.conn.last_insert_rowid();
        (s, id)
    }

    #[test]
    fn create_list_change_expire_delete() {
        let (s, id) = store_with_series();
        let new =
            NewShare { token: "tok1".into(), series_id: id, password: Some("$argon2id$x".into()), download: false, expires_at: Some(100) };
        let sh = s.create_share(&new, 10).expect("create");
        assert_eq!((sh.series_title.as_str(), sh.has_password, sh.download, sh.visits), ("Alpha", true, false, 0));
        assert!(!sh.expired(99) && sh.expired(100));
        let json = serde_json::to_string(&sh).expect("json");
        assert!(!json.contains("argon2"), "the hash never leaves the server: {json}");

        assert!(matches!(s.create_share(&NewShare { series_id: 999, token: "t2".into(), ..new }, 10), Err(StoreError::Invalid(_))));

        assert!(
            s.update_share("tok1", &SharePatch { password: Some(None), expires_at: Some(None), ..Default::default() }).expect("update")
        );
        let sh = s.share("tok1").expect("get").expect("there");
        assert!(!sh.has_password && sh.expires_at.is_none() && !sh.download, "only what was asked changed");
        assert!(!s.update_share("nope", &SharePatch::default()).expect("update"));

        s.share_visited("tok1", 50).expect("visit");
        let all = s.shares(Some(id)).expect("list");
        assert_eq!((all.len(), all[0].visits, all[0].last_visit), (1, 1, Some(50)));
        assert!(s.delete_share("tok1").expect("delete"));
        assert!(s.shares(None).expect("list").is_empty());
    }

    #[test]
    fn deleting_the_series_deletes_its_shares() {
        let (s, id) = store_with_series();
        let new = NewShare { token: "tok".into(), series_id: id, password: None, download: true, expires_at: None };
        s.create_share(&new, 1).expect("create");
        s.conn.execute("DELETE FROM series WHERE id = ?1", [id]).expect("delete");
        assert!(s.share("tok").expect("get").is_none());
    }
}
