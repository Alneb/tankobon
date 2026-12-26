//! Categories: named shelves, shown as Library tabs in their own order. A series can sit on several; one on none is
//! on the default shelf (Mihon's category 0, which is never stored).

use crate::{Store, StoreError};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

#[derive(Debug, PartialEq, Serialize)]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub position: i64,
    /// The library sort this tab keeps (the web UI's own string), when it has one.
    pub sort: Option<String>,
    /// Series in the library on this shelf.
    pub count: i64,
}

const MAX_NAME: usize = 64;

fn clean_name(name: &str) -> Result<String, StoreError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(StoreError::Invalid("A category needs a name.".into()));
    }
    if name.chars().count() > MAX_NAME {
        return Err(StoreError::Invalid(format!("A category name can be at most {MAX_NAME} characters.")));
    }
    Ok(name.to_owned())
}

impl Store {
    pub fn categories(&self) -> Result<Vec<Category>, StoreError> {
        let mut st = self.conn.prepare_cached(
            "SELECT c.id, c.name, c.position, c.sort,
                    (SELECT COUNT(*) FROM series_categories sc JOIN series s ON s.id = sc.series_id
                     WHERE sc.category_id = c.id AND s.in_library = 1)
             FROM categories c ORDER BY c.position, c.id",
        )?;
        let rows =
            st.query_map([], |r| Ok(Category { id: r.get(0)?, name: r.get(1)?, position: r.get(2)?, sort: r.get(3)?, count: r.get(4)? }))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn name_taken(&self, name: &str, except: i64) -> Result<bool, StoreError> {
        Ok(self
            .conn
            .query_row("SELECT 1 FROM categories WHERE name = ?1 COLLATE NOCASE AND id != ?2", params![name, except], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// Adds a category at the end. Names are unique, case ignored.
    pub fn create_category(&self, name: &str) -> Result<i64, StoreError> {
        let name = clean_name(name)?;
        if self.name_taken(&name, 0)? {
            return Err(StoreError::Invalid(format!("There is already a category called “{name}”.")));
        }
        self.conn.execute(
            "INSERT INTO categories (name, position) VALUES (?1, (SELECT COALESCE(MAX(position), -1) + 1 FROM categories))",
            [&name],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Renames it, sets its sort, or both. False when there is no such category.
    pub fn update_category(&self, id: i64, name: Option<&str>, sort: Option<Option<&str>>) -> Result<bool, StoreError> {
        if let Some(name) = name {
            let name = clean_name(name)?;
            if self.name_taken(&name, id)? {
                return Err(StoreError::Invalid(format!("There is already a category called “{name}”.")));
            }
            if self.conn.execute("UPDATE categories SET name = ?2 WHERE id = ?1", params![id, name])? == 0 {
                return Ok(false);
            }
        }
        if let Some(sort) = sort {
            if sort.is_some_and(|s| s.len() > 64) {
                return Err(StoreError::Invalid("That sort is too long.".into()));
            }
            if self.conn.execute("UPDATE categories SET sort = ?2 WHERE id = ?1", params![id, sort])? == 0 {
                return Ok(false);
            }
        }
        Ok(self.conn.query_row("SELECT 1 FROM categories WHERE id = ?1", [id], |_| Ok(())).optional()?.is_some())
    }

    /// Deletes it; its series stay in the library (on their other shelves, or the default one).
    pub fn delete_category(&self, id: i64) -> Result<bool, StoreError> {
        Ok(self.conn.execute("DELETE FROM categories WHERE id = ?1", [id])? > 0)
    }

    /// Puts the categories in this order. Ids not listed keep their place after the listed ones.
    pub fn reorder_categories(&mut self, ids: &[i64]) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        let mut all: Vec<i64> = {
            let mut st = tx.prepare("SELECT id FROM categories ORDER BY position, id")?;
            st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        let rest: Vec<i64> = all.iter().copied().filter(|i| !ids.contains(i)).collect();
        all = ids.iter().copied().filter(|i| all.contains(i)).collect();
        all.extend(rest);
        for (pos, id) in all.iter().enumerate() {
            tx.execute("UPDATE categories SET position = ?2 WHERE id = ?1", params![id, pos as i64])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Changes the shelves of several series at once: each gains `add` and loses `remove` (Mihon's three-state
    /// category dialog). Unknown category ids are ignored. Returns how many series exist among `series`.
    pub fn set_series_categories(&mut self, series: &[i64], add: &[i64], remove: &[i64]) -> Result<usize, StoreError> {
        let tx = self.conn.transaction()?;
        let mut found = 0;
        for &s in series {
            if tx.query_row("SELECT 1 FROM series WHERE id = ?1", [s], |_| Ok(())).optional()?.is_none() {
                continue;
            }
            found += 1;
            for &c in remove {
                tx.execute("DELETE FROM series_categories WHERE series_id = ?1 AND category_id = ?2", params![s, c])?;
            }
            for &c in add {
                tx.execute(
                    "INSERT OR IGNORE INTO series_categories (series_id, category_id) SELECT ?1, id FROM categories WHERE id = ?2",
                    params![s, c],
                )?;
            }
        }
        tx.commit()?;
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_rename_reorder_delete() {
        let mut s = Store::memory().expect("store");
        let a = s.create_category(" Reading ").expect("a");
        let b = s.create_category("Done").expect("b");
        assert!(matches!(s.create_category("reading"), Err(StoreError::Invalid(_))));
        assert!(matches!(s.create_category("  "), Err(StoreError::Invalid(_))));
        assert!(s.update_category(b, Some("Finished"), Some(Some("unread:desc"))).expect("rename"));
        assert!(!s.update_category(999, Some("x"), None).expect("missing"));
        s.reorder_categories(&[b]).expect("order");
        let cats = s.categories().expect("list");
        assert_eq!(cats.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Finished", "Reading"]);
        assert_eq!(cats[0].sort.as_deref(), Some("unread:desc"));
        assert!(s.delete_category(a).expect("delete"));
        assert_eq!(s.categories().expect("list").len(), 1);
    }

    #[test]
    fn series_gain_and_lose_shelves() {
        let mut s = Store::memory().expect("store");
        s.conn.execute("INSERT INTO series (source, url, title, in_library) VALUES (0, 'a', 'A', 1), (0, 'b', 'B', 1)", []).expect("seed");
        let c1 = s.create_category("One").expect("c1");
        let c2 = s.create_category("Two").expect("c2");
        assert_eq!(s.set_series_categories(&[1, 2, 99], &[c1, c2, 77], &[]).expect("add"), 2);
        s.set_series_categories(&[2], &[], &[c1]).expect("remove");
        let lib = s.library(0).expect("library");
        assert_eq!(lib[0].categories, vec![c1, c2]);
        assert_eq!(lib[1].categories, vec![c2]);
        assert_eq!(s.categories().expect("cats").iter().map(|c| c.count).collect::<Vec<_>>(), [1, 2]);
        s.delete_category(c2).expect("delete");
        assert_eq!(s.series(2).expect("series").expect("some").categories, Vec::<i64>::new());
    }
}
