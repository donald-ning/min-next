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
pub const SCHEMA_VERSION: i32 = 2;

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

const SCHEMA_V2: &str = r#"
CREATE VIRTUAL TABLE IF NOT EXISTS history_fts USING fts5(
    url,
    title,
    content = 'history',
    content_rowid = 'id',
    tokenize = 'unicode61'
);
CREATE TRIGGER IF NOT EXISTS history_fts_ai AFTER INSERT ON history BEGIN
    INSERT INTO history_fts (rowid, url, title) VALUES (new.id, new.url, new.title);
END;
CREATE TRIGGER IF NOT EXISTS history_fts_ad AFTER DELETE ON history BEGIN
    INSERT INTO history_fts (history_fts, rowid, url, title)
    VALUES ('delete', old.id, old.url, old.title);
END;
CREATE TRIGGER IF NOT EXISTS history_fts_au AFTER UPDATE ON history BEGIN
    INSERT INTO history_fts (history_fts, rowid, url, title)
    VALUES ('delete', old.id, old.url, old.title);
    INSERT INTO history_fts (rowid, url, title) VALUES (new.id, new.url, new.title);
END;
INSERT INTO history_fts (history_fts) VALUES ('rebuild');
"#;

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
    /// most recently visited pages (Min's top sites). Non-empty queries run an
    /// FTS5 prefix query first (token prefixes, bm25 ranked) and fall back to a
    /// LIKE substring scan when FTS finds nothing.
    pub fn suggest(&self, query: &str, limit: usize) -> Result<Vec<HistoryEntry>, StorageError> {
        let query = query.trim();
        if query.is_empty() {
            return self.recent(limit);
        }
        let escaped = escape_like(query);
        let prefix = format!("{escaped}%");

        if let Some(match_query) = fts_match_query(query) {
            let mut statement = self.conn.prepare(
                r#"
                SELECT h.url, h.title
                FROM history_fts JOIN history h ON h.id = history_fts.rowid
                WHERE history_fts MATCH ?1
                ORDER BY (h.url LIKE ?2 ESCAPE '\') DESC, bm25(history_fts), h.visit_count DESC, h.id DESC
                LIMIT ?3
                "#,
            )?;
            let rows = statement.query_map(params![match_query, prefix, limit as i64], |row| {
                Ok(HistoryEntry {
                    url: row.get(0)?,
                    title: row.get(1)?,
                })
            })?;
            let matches = rows.collect::<Result<Vec<_>, _>>()?;
            if !matches.is_empty() {
                return Ok(matches);
            }
        }

        let contains = format!("%{escaped}%");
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
    let mut current = version;
    if current < 1 {
        let transaction = conn.transaction()?;
        transaction.execute_batch(SCHEMA_V1)?;
        transaction.pragma_update(None, "user_version", 1)?;
        transaction.commit()?;
        current = 1;
        debug!("storage: migrated schema to v1");
    }
    if current < 2 {
        let transaction = conn.transaction()?;
        transaction.execute_batch(SCHEMA_V2)?;
        transaction.pragma_update(None, "user_version", 2)?;
        transaction.commit()?;
        current = 2;
        debug!("storage: migrated schema to v2 (FTS5)");
    }
    let _ = current;
    Ok(())
}

/// Builds `"tok"* "tok2"*` from user input. Quoting keeps FTS5 operators
/// (`-`, `(`, `*`, `:`) from being interpreted; tokens are reduced to
/// alphanumeric runs so punctuation in URLs does not produce empty tokens.
fn fts_match_query(input: &str) -> Option<String> {
    let tokens: Vec<String> = input
        .split_whitespace()
        .map(|token| {
            token
                .chars()
                .filter(|ch| ch.is_alphanumeric())
                .collect::<String>()
        })
        .filter(|token| !token.is_empty())
        .map(|token| format!("\"{}\"*", token.replace('"', "\"\"")))
        .collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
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

        // The update trigger must keep the FTS index in sync with new titles.
        let by_title = storage.suggest("domain", 5).unwrap();
        assert_eq!(by_title.len(), 1);
        assert_eq!(by_title[0].title, "Example Domain");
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
    fn fts_matches_token_prefixes() {
        let storage = Storage::open_in_memory().unwrap();
        storage
            .record_visit("https://niagarafallstourism.com/", "Niagara Falls Canada")
            .unwrap();
        storage
            .record_visit("https://example.com/", "Example Domain")
            .unwrap();

        let matches = storage.suggest("niagarafall", 5).unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].url, "https://niagarafallstourism.com/");

        // Punctuation-only input must not produce an FTS syntax error.
        assert!(storage.suggest("\"(", 5).is_ok());
    }

    #[test]
    fn migrates_v1_database_and_rebuilds_fts() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("min-next-storage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{stamp}.db"));
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(SCHEMA_V1).unwrap();
            conn.execute(
                "INSERT INTO history (url, title, visited_at, visit_count) VALUES ('https://niagara.example/', 'Old', 1, 1)",
                [],
            )
            .unwrap();
            conn.pragma_update(None, "user_version", 1).unwrap();
        }

        let storage = Storage::open(&path).unwrap();
        let version: i32 = storage
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let matches = storage.suggest("niagara", 5).unwrap();
        assert_eq!(matches.len(), 1);
        drop(storage);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&dir);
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
