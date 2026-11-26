//! SQLite storage for Min-Next.
//!
//! Schema v1 keeps a deduplicated visit history keyed by URL. Full-text search
//! (FTS5) and bookmarks/settings land in later migrations; the suggestion query
//! here is a LIKE-based prefix/contains match that mirrors what the search panel
//! needs today.

use rusqlite::{Connection, params};
use std::path::Path;
use thiserror::Error;
use tracing::debug;

/// Current schema version, stored in `PRAGMA user_version`.
pub const SCHEMA_VERSION: i32 = 1;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database schema v{found} is newer than supported v{supported}")]
    SchemaTooNew { found: i32, supported: i32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
}

const SCHEMA_V1: &str = r#"
CREATE TABLE IF NOT EXISTS history (
    id INTEGER PRIMARY KEY,
    url TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL DEFAULT '',
    visited_at INTEGER NOT NULL,
    visit_count INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX IF NOT EXISTS idx_history_visited_at ON history(visited_at DESC);
"#;

pub struct Storage {
    conn: Connection,
}

impl Storage {
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut conn = Connection::open(path)?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        migrate(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> Result<Self, StorageError> {
        let mut conn = Connection::open_in_memory()?;
        migrate(&mut conn)?;
        Ok(Self { conn })
    }

    /// Records a visit. Non-http(s) URLs and blank pages are ignored; repeated
    /// visits to the same URL bump `visit_count` and refresh title/time.
    pub fn record_visit(&self, url: &str, title: &str) -> Result<(), StorageError> {
        let url = url.trim();
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Ok(());
        }
        let visited_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or_default();
        self.conn.execute(
            r#"
            INSERT INTO history (url, title, visited_at, visit_count)
            VALUES (?1, ?2, ?3, 1)
            ON CONFLICT(url) DO UPDATE SET
                title = excluded.title,
                visited_at = excluded.visited_at,
                visit_count = visit_count + 1
            "#,
            params![url, title, visited_at],
        )?;
        Ok(())
    }

    /// URL/title suggestions for the search panel. An empty query returns the
    /// most recently visited pages (Min's top sites).
    pub fn suggest(&self, query: &str, limit: usize) -> Result<Vec<HistoryEntry>, StorageError> {
        let query = query.trim();
        if query.is_empty() {
            return self.recent(limit);
        }
        let escaped = escape_like(query);
        let contains = format!("%{escaped}%");
        let prefix = format!("{escaped}%");
        let mut statement = self.conn.prepare(
            r#"
            SELECT url, title FROM history
            WHERE url LIKE ?1 ESCAPE '\' OR title LIKE ?1 ESCAPE '\'
            ORDER BY
                CASE
                    WHEN url LIKE ?2 ESCAPE '\' THEN 0
                    WHEN title LIKE ?2 ESCAPE '\' THEN 1
                    ELSE 2
                END,
                visit_count DESC,
                visited_at DESC,
                id DESC
            LIMIT ?3
            "#,
        )?;
        let rows = statement.query_map(params![contains, prefix, limit as i64], |row| {
            Ok(HistoryEntry {
                url: row.get(0)?,
                title: row.get(1)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn recent(&self, limit: usize) -> Result<Vec<HistoryEntry>, StorageError> {
        let mut statement = self
            .conn
            .prepare("SELECT url, title FROM history ORDER BY visited_at DESC, id DESC LIMIT ?1")?;
        let rows = statement.query_map(params![limit as i64], |row| {
            Ok(HistoryEntry {
                url: row.get(0)?,
                title: row.get(1)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn visit_count(&self) -> Result<i64, StorageError> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM history", [], |row| row.get(0))?)
    }
}

fn migrate(conn: &mut Connection) -> Result<(), StorageError> {
    let version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(StorageError::SchemaTooNew {
            found: version,
            supported: SCHEMA_VERSION,
        });
    }
    if version < 1 {
        let transaction = conn.transaction()?;
        transaction.execute_batch(SCHEMA_V1)?;
        transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        transaction.commit()?;
        debug!("storage: migrated schema to v{SCHEMA_VERSION}");
    }
    Ok(())
}

fn escape_like(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            _ => escaped.push(ch),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_upserts_visits() {
        let storage = Storage::open_in_memory().unwrap();
        storage
            .record_visit("https://example.com/", "Example")
            .unwrap();
        storage
            .record_visit("https://example.com/", "Example Domain")
            .unwrap();
        storage.record_visit("about:blank", "").unwrap();

        assert_eq!(storage.visit_count().unwrap(), 1);
        let recent = storage.recent(5).unwrap();
        assert_eq!(recent[0].title, "Example Domain");
    }

    #[test]
    fn suggests_prefix_before_contains() {
        let storage = Storage::open_in_memory().unwrap();
        storage
            .record_visit(
                "https://niagarafallsstatepark.com/",
                "Niagara Falls State Park",
            )
            .unwrap();
        storage
            .record_visit("https://niagarafallstourism.com/", "Niagara Falls Canada")
            .unwrap();
        storage
            .record_visit("https://example.com/niagara", "Example")
            .unwrap();

        let matches = storage.suggest("niagara", 10).unwrap();
        assert_eq!(matches.len(), 3);
        assert!(matches[0].url.starts_with("https://niagara"));
        assert!(matches[1].url.starts_with("https://niagara"));
        assert_eq!(matches[2].url, "https://example.com/niagara");
    }

    #[test]
    fn empty_query_returns_recent_pages() {
        let storage = Storage::open_in_memory().unwrap();
        storage.record_visit("https://a.example/", "A").unwrap();
        storage.record_visit("https://b.example/", "B").unwrap();

        let recent = storage.suggest("  ", 1).unwrap();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].url, "https://b.example/");
    }

    #[test]
    fn like_wildcards_are_escaped() {
        let storage = Storage::open_in_memory().unwrap();
        storage
            .record_visit("https://example.com/100%", "Percent")
            .unwrap();
        storage
            .record_visit("https://example.com/plain", "Plain")
            .unwrap();

        let matches = storage.suggest("100%", 10).unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].url, "https://example.com/100%");
    }
}
