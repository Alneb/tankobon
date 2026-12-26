//! The index: SQLite in WAL mode. The library's files are the truth: everything here about a series and its
//! downloaded chapters can be made again from the files. What the files cannot hold (where you are in a chapter,
//! categories, what a source last answered) lives only here and is what a backup must keep.
//!
//! Schema changes go through [`MIGRATIONS`] (one entry per `user_version`), never through ad-hoc ALTERs.

mod ahead;
mod categories;
mod cleanup;
mod downloads;
mod extensions;
mod import;
mod library;
mod listing;
mod migrate;
mod notes;
mod prepare;
mod remote;
mod shares;
mod updates;

pub use categories::Category;
pub use downloads::{DownloadJob, DownloadedFile, QueueItem, Which};
pub use extensions::{InstalledExtension, NewSource, SourceRow};
pub use import::{ImportChapter, ImportReport, ImportSeries};
pub use library::{ChapterEvent, ChapterFile, ChapterRow, CoverSource, LOCAL, LibraryItem, Progress, SeriesDetail, SyncReport};
pub use listing::{ChapterWant, ListedChapter, SeriesRow, SeriesWant};
pub use migrate::{MigrateOptions, Migrated};
pub use notes::PageNotes;
pub use prepare::{PrepareJob, PrepareState};
pub use remote::{RemoteChapterIn, RemoteChapterRef, RemoteSeriesIn, RemoteSeriesRef, RemoteSync};
use rusqlite::Connection;
pub use shares::{NewShare, Share, SharePatch};
use std::path::Path;
pub use updates::{Candidate, Skipped, UpdateSettings, next_check};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("the database is newer than this tankobon (schema {found}, this build knows {known}): upgrade tankobon")]
    TooNew { found: usize, known: usize },
    /// The request cannot be done as asked (an empty name, a name already used); the text is for people.
    #[error("{0}")]
    Invalid(String),
}

/// Ordered schema steps; the database's `user_version` says how many have run.
const MIGRATIONS: &[&str] = &[
    // 1: series, chapters, where you are, categories, settings.
    "CREATE TABLE series (
        id INTEGER PRIMARY KEY,
        source INTEGER NOT NULL,
        url TEXT NOT NULL,
        title TEXT NOT NULL,
        author TEXT,
        artist TEXT,
        description TEXT,
        genres TEXT NOT NULL DEFAULT '',
        status TEXT NOT NULL DEFAULT 'unknown',
        thumbnail_url TEXT,
        in_library INTEGER NOT NULL DEFAULT 0,
        added_at INTEGER,
        dir TEXT,
        reader_options TEXT,
        UNIQUE (source, url)
    ) STRICT;
    CREATE TABLE chapters (
        id INTEGER PRIMARY KEY,
        series_id INTEGER NOT NULL REFERENCES series(id) ON DELETE CASCADE,
        url TEXT NOT NULL,
        name TEXT NOT NULL,
        number_tenths INTEGER,
        scanlator TEXT,
        uploaded_at INTEGER,
        fetched_at INTEGER NOT NULL,
        source_order INTEGER NOT NULL,
        file TEXT,
        page_count INTEGER,
        read INTEGER NOT NULL DEFAULT 0,
        bookmarked INTEGER NOT NULL DEFAULT 0,
        last_page INTEGER NOT NULL DEFAULT 0,
        last_read_at INTEGER,
        UNIQUE (series_id, url)
    ) STRICT;
    CREATE INDEX chapters_by_series ON chapters(series_id, source_order);
    CREATE INDEX chapters_recent ON chapters(fetched_at);
    CREATE TABLE categories (
        id INTEGER PRIMARY KEY,
        name TEXT NOT NULL UNIQUE,
        position INTEGER NOT NULL
    ) STRICT;
    CREATE TABLE series_categories (
        series_id INTEGER NOT NULL REFERENCES series(id) ON DELETE CASCADE,
        category_id INTEGER NOT NULL REFERENCES categories(id) ON DELETE CASCADE,
        PRIMARY KEY (series_id, category_id)
    ) STRICT;
    CREATE TABLE settings (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
    ) STRICT;",
    // 2: a category remembers its own library sort; chapters add up how long you spent reading them.
    "ALTER TABLE categories ADD COLUMN sort TEXT;
    ALTER TABLE chapters ADD COLUMN read_seconds INTEGER NOT NULL DEFAULT 0;",
    // 3: chapter numbers as recognised from the whole list (Mihon's rules): exact decimals like 24.005 and 2.95,
    // and the volume.
    "ALTER TABLE chapters ADD COLUMN number REAL;
    ALTER TABLE chapters ADD COLUMN volume REAL;
    UPDATE chapters SET number = number_tenths / 10.0;
    ALTER TABLE chapters DROP COLUMN number_tenths;",
    // 4: how a series' chapter list is filtered and sorted (JSON the web UI owns, like reader_options).
    "ALTER TABLE series ADD COLUMN chapter_view TEXT;",
    // 5: the chapter number as recognised, for people: "2a" for Part 1 of chapter 2 (`number` is 2.1, for sorting).
    "ALTER TABLE chapters ADD COLUMN number_label TEXT;",
    // 6: installed extensions (run by the sidecar) and the sources they provide.
    "CREATE TABLE extensions (
        pkg TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        version_code INTEGER NOT NULL,
        version_name TEXT NOT NULL,
        lib REAL NOT NULL,
        nsfw INTEGER NOT NULL DEFAULT 0,
        jar TEXT NOT NULL,
        class TEXT NOT NULL,
        repo TEXT,
        icon_url TEXT,
        installed_at INTEGER NOT NULL
    ) STRICT;
    CREATE TABLE sources (
        id INTEGER PRIMARY KEY,
        pkg TEXT NOT NULL REFERENCES extensions(pkg) ON DELETE CASCADE,
        name TEXT NOT NULL,
        lang TEXT NOT NULL,
        base_url TEXT,
        supports_latest INTEGER NOT NULL DEFAULT 0,
        configurable INTEGER NOT NULL DEFAULT 0,
        pinned INTEGER NOT NULL DEFAULT 0,
        last_used_at INTEGER
    ) STRICT;
    CREATE INDEX sources_pkg ON sources(pkg);",
    // 7: online series in the library: the source's scratch object (lib 1.6 `memo`, sent back untouched) for series
    // and chapters, and when the source was last asked about a series.
    "ALTER TABLE series ADD COLUMN memo TEXT;
    ALTER TABLE series ADD COLUMN checked_at INTEGER;
    ALTER TABLE chapters ADD COLUMN memo TEXT;",
    // 8: the download queue, in order (what is downloading right now lives in the server's memory).
    "CREATE TABLE downloads (
        chapter_id INTEGER PRIMARY KEY REFERENCES chapters(id) ON DELETE CASCADE,
        position INTEGER NOT NULL,
        state TEXT NOT NULL DEFAULT 'queued' CHECK (state IN ('queued', 'error')),
        error TEXT,
        attempts INTEGER NOT NULL DEFAULT 0,
        added_at INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX downloads_order ON downloads(position);",
    // 9: library updates: how often a series releases (days; negative when set by hand), when it is next worth
    // asking its source, and whether its new chapters download (NULL: as its categories say, 0 never, 1 always).
    "ALTER TABLE series ADD COLUMN fetch_interval INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE series ADD COLUMN next_update INTEGER;
    ALTER TABLE series ADD COLUMN auto_download INTEGER;",
    // 10: guest links to one series (`/s/<token>`): an optional password (argon2 PHC), an expiry, whether its
    // chapters can be downloaded, and how often it was opened.
    "CREATE TABLE shares (
        token TEXT PRIMARY KEY,
        series_id INTEGER NOT NULL REFERENCES series(id) ON DELETE CASCADE,
        password TEXT,
        download INTEGER NOT NULL DEFAULT 1,
        expires_at INTEGER,
        created_at INTEGER NOT NULL,
        visits INTEGER NOT NULL DEFAULT 0,
        last_visit INTEGER
    ) STRICT;
    CREATE INDEX shares_series ON shares(series_id);",
    // 11: Prepare (docs/PREPARE.md): its queue, and the chapter titles it has learnt.
    "CREATE TABLE prepare_jobs (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        path TEXT NOT NULL,
        series TEXT NOT NULL,
        options TEXT NOT NULL,
        state TEXT NOT NULL DEFAULT 'queued' CHECK (state IN ('queued', 'running', 'paused', 'done', 'failed')),
        again INTEGER NOT NULL DEFAULT 0,
        result TEXT,
        created_at INTEGER NOT NULL
    ) STRICT;
    CREATE TABLE chapter_titles (
        series TEXT NOT NULL,
        num TEXT NOT NULL,
        title TEXT NOT NULL,
        PRIMARY KEY (series, num)
    ) STRICT;",
    // 12: what was written on pages with a pen. `seq` never comes twice, so a device can ask for what is new to it.
    "CREATE TABLE page_notes (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        chapter_id INTEGER NOT NULL REFERENCES chapters(id) ON DELETE CASCADE,
        page INTEGER NOT NULL,
        at INTEGER NOT NULL,
        strokes TEXT NOT NULL,
        UNIQUE (chapter_id, page)
    ) STRICT;",
];

pub struct Store {
    conn: Connection,
}

impl Store {
    /// Opens (creating if needed) and brings the schema up to date.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        Self::setup(Connection::open(path)?)
    }

    /// An in-memory index, for tests.
    pub fn memory() -> Result<Self, StoreError> {
        Self::setup(Connection::open_in_memory()?)
    }

    fn setup(conn: Connection) -> Result<Self, StoreError> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        // A small page cache: the index is tiny next to the library, and RAM is the point (docs/PERF.md).
        conn.pragma_update(None, "cache_size", -2048)?;
        let mut store = Store { conn };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&mut self) -> Result<(), StoreError> {
        let have: usize = self.conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))?.try_into().unwrap_or(0);
        if have > MIGRATIONS.len() {
            return Err(StoreError::TooNew { found: have, known: MIGRATIONS.len() });
        }
        for (i, step) in MIGRATIONS.iter().enumerate().skip(have) {
            let tx = self.conn.transaction()?;
            tx.execute_batch(step)?;
            tx.pragma_update(None, "user_version", i as i64 + 1)?;
            tx.commit()?;
        }
        Ok(())
    }

    pub fn schema_version(&self) -> Result<usize, StoreError> {
        let v: i64 = self.conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        Ok(usize::try_from(v).unwrap_or(0))
    }

    /// How many series are in the library (not only known from browsing).
    pub fn library_count(&self) -> Result<u64, StoreError> {
        let n: i64 = self.conn.query_row("SELECT COUNT(*) FROM series WHERE in_library = 1", [], |r| r.get(0))?;
        Ok(u64::try_from(n).unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_fresh_and_reopens() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("tankobon.db");
        {
            let s = Store::open(&path).expect("open");
            assert_eq!(s.schema_version().expect("version"), MIGRATIONS.len());
            assert_eq!(s.library_count().expect("count"), 0);
        }
        let s = Store::open(&path).expect("reopen");
        assert_eq!(s.schema_version().expect("version"), MIGRATIONS.len());
    }

    #[test]
    fn refuses_a_newer_database() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("tankobon.db");
        Connection::open(&path).and_then(|c| c.pragma_update(None, "user_version", 999)).expect("seed");
        assert!(matches!(Store::open(&path), Err(StoreError::TooNew { found: 999, .. })));
    }

    #[test]
    fn a_series_is_unique_per_source_and_url() {
        let s = Store::memory().expect("store");
        let ins = "INSERT INTO series (source, url, title) VALUES (0, 'Berserk', 'Berserk')";
        s.conn.execute(ins, []).expect("first");
        assert!(s.conn.execute(ins, []).is_err());
    }
}
