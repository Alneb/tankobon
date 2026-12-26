//! Installed extensions and their sources: the one list of what the sidecar may load (it keeps none of its own).
//! Also the small key/value settings table.

use crate::{Store, StoreError};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

/// An extension as installed.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InstalledExtension {
    pub pkg: String,
    pub name: String,
    pub version_code: i64,
    pub version_name: String,
    pub lib: f64,
    pub nsfw: bool,
    /// The jar in the sidecar's extensions folder, and the class to load from it.
    pub jar: String,
    pub class: String,
    /// The repository index it came from (None: installed from a file).
    pub repo: Option<String>,
    pub icon_url: Option<String>,
    pub installed_at: i64,
}

/// A source, with where to load it from.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SourceRow {
    /// Tachiyomi's id (stable across installs; atlas keys notes on it). Sent as a string: it is a full 64-bit
    /// number, past what JavaScript holds exactly.
    #[serde(serialize_with = "as_string")]
    pub id: i64,
    pub pkg: String,
    pub name: String,
    pub lang: String,
    pub base_url: Option<String>,
    pub supports_latest: bool,
    pub configurable: bool,
    pub pinned: bool,
    pub last_used_at: Option<i64>,
    pub nsfw: bool,
    /// The extension's icon (an address on the repository's site).
    pub icon_url: Option<String>,
    #[serde(skip)]
    pub jar: String,
    #[serde(skip)]
    pub class: String,
}

/// A source as the sidecar lists it, for `save_extension`.
pub struct NewSource<'a> {
    pub id: i64,
    pub name: &'a str,
    pub lang: &'a str,
    pub base_url: Option<&'a str>,
    pub supports_latest: bool,
    pub configurable: bool,
}

pub(crate) fn as_string<S: serde::Serializer>(v: &i64, s: S) -> Result<S::Ok, S::Error> {
    s.collect_str(v)
}

const SOURCE_COLS: &str = "s.id, s.pkg, s.name, s.lang, s.base_url, s.supports_latest, s.configurable, s.pinned,
    s.last_used_at, e.nsfw, e.jar, e.class, e.icon_url";

fn source_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SourceRow> {
    Ok(SourceRow {
        id: r.get(0)?,
        pkg: r.get(1)?,
        name: r.get(2)?,
        lang: r.get(3)?,
        base_url: r.get(4)?,
        supports_latest: r.get(5)?,
        configurable: r.get(6)?,
        pinned: r.get(7)?,
        last_used_at: r.get(8)?,
        nsfw: r.get(9)?,
        jar: r.get(10)?,
        class: r.get(11)?,
        icon_url: r.get(12)?,
    })
}

impl Store {
    /// Records an install or an update: the extension row is replaced, its sources are made to match the new list
    /// (a source an update drops goes; pins and last use of the others stay).
    pub fn save_extension(&mut self, e: &InstalledExtension, sources: &[NewSource<'_>]) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO extensions (pkg, name, version_code, version_name, lib, nsfw, jar, class, repo, icon_url, installed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(pkg) DO UPDATE SET name = ?2, version_code = ?3, version_name = ?4, lib = ?5, nsfw = ?6,
                jar = ?7, class = ?8, repo = COALESCE(?9, repo), icon_url = COALESCE(?10, icon_url), installed_at = ?11",
            params![e.pkg, e.name, e.version_code, e.version_name, e.lib, e.nsfw, e.jar, e.class, e.repo, e.icon_url, e.installed_at],
        )?;
        let keep: Vec<i64> = sources.iter().map(|s| s.id).collect();
        {
            let mut old = tx.prepare("SELECT id FROM sources WHERE pkg = ?1")?;
            let gone: Vec<i64> = old
                .query_map([&e.pkg], |r| r.get::<_, i64>(0))?
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .filter(|id| !keep.contains(id))
                .collect();
            for id in gone {
                tx.execute("DELETE FROM sources WHERE id = ?1", [id])?;
            }
        }
        for s in sources {
            tx.execute(
                "INSERT INTO sources (id, pkg, name, lang, base_url, supports_latest, configurable) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(id) DO UPDATE SET pkg = ?2, name = ?3, lang = ?4, base_url = ?5, supports_latest = ?6, configurable = ?7",
                params![s.id, e.pkg, s.name, s.lang, s.base_url, s.supports_latest, s.configurable],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn extensions(&self) -> Result<Vec<InstalledExtension>, StoreError> {
        let mut st = self.conn.prepare_cached(
            "SELECT pkg, name, version_code, version_name, lib, nsfw, jar, class, repo, icon_url, installed_at
             FROM extensions ORDER BY name COLLATE NOCASE",
        )?;
        let rows = st.query_map([], |r| {
            Ok(InstalledExtension {
                pkg: r.get(0)?,
                name: r.get(1)?,
                version_code: r.get(2)?,
                version_name: r.get(3)?,
                lib: r.get(4)?,
                nsfw: r.get(5)?,
                jar: r.get(6)?,
                class: r.get(7)?,
                repo: r.get(8)?,
                icon_url: r.get(9)?,
                installed_at: r.get(10)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn extension(&self, pkg: &str) -> Result<Option<InstalledExtension>, StoreError> {
        Ok(self.extensions()?.into_iter().find(|e| e.pkg == pkg))
    }

    /// Forgets an extension and its sources. Returns its jar, for the caller to delete.
    pub fn delete_extension(&self, pkg: &str) -> Result<Option<String>, StoreError> {
        let jar: Option<String> = self.conn.query_row("SELECT jar FROM extensions WHERE pkg = ?1", [pkg], |r| r.get(0)).optional()?;
        self.conn.execute("DELETE FROM extensions WHERE pkg = ?1", [pkg])?;
        Ok(jar)
    }

    /// Every installed source: pinned first, then by language and name.
    pub fn sources(&self) -> Result<Vec<SourceRow>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT {SOURCE_COLS} FROM sources s JOIN extensions e ON e.pkg = s.pkg
             ORDER BY s.pinned DESC, s.lang, s.name COLLATE NOCASE"
        ))?;
        Ok(st.query_map([], source_row)?.collect::<Result<_, _>>()?)
    }

    pub fn source(&self, id: i64) -> Result<Option<SourceRow>, StoreError> {
        let mut st =
            self.conn.prepare_cached(&format!("SELECT {SOURCE_COLS} FROM sources s JOIN extensions e ON e.pkg = s.pkg WHERE s.id = ?1"))?;
        Ok(st.query_row([id], source_row).optional()?)
    }

    pub fn touch_source(&self, id: i64, now: i64) -> Result<(), StoreError> {
        self.conn.execute("UPDATE sources SET last_used_at = ?2 WHERE id = ?1", params![id, now])?;
        Ok(())
    }

    pub fn pin_source(&self, id: i64, on: bool) -> Result<bool, StoreError> {
        Ok(self.conn.execute("UPDATE sources SET pinned = ?2 WHERE id = ?1", params![id, on])? > 0)
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>, StoreError> {
        Ok(self.conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    /// Every setting whose key starts with `prefix`: the rest of its key and its value.
    pub fn settings_under(&self, prefix: &str) -> Result<Vec<(String, String)>, StoreError> {
        let mut st = self
            .conn
            .prepare_cached("SELECT substr(key, length(?1) + 1), value FROM settings WHERE substr(key, 1, length(?1)) = ?1 ORDER BY key")?;
        let rows = st.query_map([prefix], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn delete_setting(&self, key: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute("DELETE FROM settings WHERE key = ?1", [key])? > 0)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), StoreError> {
        self.conn
            .execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", params![key, value])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ext(version: i64) -> InstalledExtension {
        InstalledExtension {
            pkg: "eu.kanade.tachiyomi.extension.all.mangadex".into(),
            name: "MangaDex".into(),
            version_code: version,
            version_name: format!("1.6.{version}"),
            lib: 1.6,
            nsfw: false,
            jar: format!("mangadex-v1.6.{version}.jar"),
            class: "eu.kanade.tachiyomi.extension.all.mangadex.MangaDexFactory".into(),
            repo: Some("https://repo/index.pb".into()),
            icon_url: None,
            installed_at: 1,
        }
    }

    fn src(id: i64, lang: &str) -> NewSource<'_> {
        NewSource { id, name: "MangaDex", lang, base_url: Some("https://mangadex.org"), supports_latest: true, configurable: true }
    }

    #[test]
    fn install_update_pin_and_remove() {
        let mut s = Store::memory().expect("store");
        s.save_extension(&ext(7), &[src(1, "en"), src(2, "ja"), src(-3, "fr")]).expect("install");
        assert_eq!(s.sources().expect("sources").len(), 3);
        assert!(s.pin_source(2, true).expect("pin"));
        s.touch_source(1, 99).expect("touch");
        // An update drops the French source and keeps the pin and the last use of the others.
        s.save_extension(&ext(8), &[src(1, "en"), src(2, "ja")]).expect("update");
        let all = s.sources().expect("sources");
        assert_eq!(all.iter().map(|x| x.id).collect::<Vec<_>>(), vec![2, 1], "pinned first");
        assert_eq!(s.source(1).expect("q").expect("en").last_used_at, Some(99));
        assert_eq!(s.source(1).expect("q").expect("en").jar, "mangadex-v1.6.8.jar");
        assert_eq!(s.extensions().expect("exts")[0].version_code, 8);
        assert_eq!(s.delete_extension("eu.kanade.tachiyomi.extension.all.mangadex").expect("rm").as_deref(), Some("mangadex-v1.6.8.jar"));
        assert!(s.sources().expect("sources").is_empty(), "sources go with their extension");
        s.set_setting("repos", "[]").expect("set");
        assert_eq!(s.setting("repos").expect("get").as_deref(), Some("[]"));
    }
}
