//! SQLite storage for Min-Next.
//!
//! Schema v1 keeps a deduplicated visit history keyed by URL. Full-text search
//! (FTS5) and bookmarks/settings land in later migrations; the suggestion query
//! here is a LIKE-based prefix/contains match that mirrors what the search panel
//! needs today.

use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use thiserror::Error;
use tracing::debug;

/// Current schema version, stored in `PRAGMA user_version`.
pub const SCHEMA_VERSION: i32 = 7;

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
    /// Unix timestamp (seconds) of the most recent visit.
    pub visited_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkEntry {
    pub url: String,
    pub title: String,
    /// Unix timestamp (seconds) of creation.
    pub created_at: i64,
}

/// A tab as persisted in the task workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceTab {
    pub id: u64,
    pub url: String,
    pub title: String,
    /// Private tabs never enter history or suggestions.
    pub private: bool,
}

/// Min-style task group: named tabs with a selected tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedTab {
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceTask {
    pub id: u64,
    pub name: String,
    pub tabs: Vec<WorkspaceTab>,
    pub active_tab_id: Option<u64>,
    pub collapsed: bool,
    /// Unix timestamp (seconds) of task creation; 0 when unknown.
    pub created_at: i64,
    /// Closed-tab restore stack, oldest first.
    pub closed: Vec<ClosedTab>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Workspace {
    pub tasks: Vec<WorkspaceTask>,
    pub selected_task_id: Option<u64>,
}

const SCHEMA_V7: &str = r#"
CREATE TABLE IF NOT EXISTS closed_tabs (
    id INTEGER PRIMARY KEY,
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    url TEXT NOT NULL,
    title TEXT NOT NULL DEFAULT '',
    position INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_closed_tabs_task ON closed_tabs(task_id, position);
"#;

const SCHEMA_V6: &str = r#"
ALTER TABLE tabs ADD COLUMN private INTEGER NOT NULL DEFAULT 0;
"#;

const SCHEMA_V5: &str = r#"
CREATE TABLE IF NOT EXISTS bookmarks (
    id INTEGER PRIMARY KEY,
    url TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_bookmarks_created ON bookmarks(created_at DESC);
"#;

const SCHEMA_V4: &str = r#"
ALTER TABLE tasks ADD COLUMN collapsed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tasks ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;
"#;

const SCHEMA_V3: &str = r#"
CREATE TABLE IF NOT EXISTS tasks (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    position INTEGER NOT NULL,
    active_tab_id INTEGER
);
CREATE TABLE IF NOT EXISTS tabs (
    id INTEGER PRIMARY KEY,
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    url TEXT NOT NULL DEFAULT '',
    title TEXT NOT NULL DEFAULT '',
    position INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_tabs_task ON tabs(task_id, position);
CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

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
        conn.pragma_update(None, "foreign_keys", "ON")?;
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
                SELECT h.url, h.title, h.visited_at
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
                    visited_at: row.get(2)?,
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
            SELECT url, title, visited_at FROM history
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
                visited_at: row.get(2)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn recent(&self, limit: usize) -> Result<Vec<HistoryEntry>, StorageError> {
        let mut statement = self.conn.prepare(
            "SELECT url, title, visited_at FROM history ORDER BY visited_at DESC, id DESC LIMIT ?1",
        )?;
        let rows = statement.query_map(params![limit as i64], |row| {
            Ok(HistoryEntry {
                url: row.get(0)?,
                title: row.get(1)?,
                visited_at: row.get(2)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Min's `!history` view: recent history, optionally filtered by a URL/title
    /// substring. Newest visit first.
    pub fn list_history(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<HistoryEntry>, StorageError> {
        let query = query.trim();
        if query.is_empty() {
            return self.recent(limit);
        }
        let contains = format!("%{}%", escape_like(query));
        let mut statement = self.conn.prepare(
            r#"
            SELECT url, title, visited_at FROM history
            WHERE url LIKE ?1 ESCAPE '\' OR title LIKE ?1 ESCAPE '\'
            ORDER BY visited_at DESC, id DESC
            LIMIT ?2
            "#,
        )?;
        let rows = statement.query_map(params![contains, limit as i64], |row| {
            Ok(HistoryEntry {
                url: row.get(0)?,
                title: row.get(1)?,
                visited_at: row.get(2)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Deletes one history row; FTS triggers keep the index in sync.
    pub fn remove_history(&self, url: &str) -> Result<bool, StorageError> {
        let changed = self
            .conn
            .execute("DELETE FROM history WHERE url = ?1", params![url.trim()])?;
        Ok(changed > 0)
    }

    /// Replaces the persisted task workspace (tasks, ordered tabs, selection).
    pub fn save_workspace(&mut self, workspace: &Workspace) -> Result<(), StorageError> {
        let transaction = self.conn.transaction()?;
        transaction.execute("DELETE FROM closed_tabs", [])?;
        transaction.execute("DELETE FROM tabs", [])?;
        transaction.execute("DELETE FROM tasks", [])?;
        for (position, task) in workspace.tasks.iter().enumerate() {
            transaction.execute(
                "INSERT INTO tasks (id, name, position, active_tab_id, collapsed, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    task.id as i64,
                    task.name,
                    position as i64,
                    task.active_tab_id.map(|id| id as i64),
                    task.collapsed as i64,
                    task.created_at
                ],
            )?;
            for (tab_position, tab) in task.tabs.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO tabs (id, task_id, url, title, position, private) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        tab.id as i64,
                        task.id as i64,
                        tab.url,
                        tab.title,
                        tab_position as i64,
                        tab.private as i64
                    ],
                )?;
            }
            for (position, closed) in task.closed.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO closed_tabs (task_id, url, title, position) VALUES (?1, ?2, ?3, ?4)",
                    params![task.id as i64, closed.url, closed.title, position as i64],
                )?;
            }
        }
        match workspace.selected_task_id {
            Some(selected) => {
                transaction.execute(
                    "INSERT INTO meta (key, value) VALUES ('selected_task', ?1)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![selected.to_string()],
                )?;
            }
            None => {
                transaction.execute("DELETE FROM meta WHERE key = 'selected_task'", [])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn load_workspace(&self) -> Result<Option<Workspace>, StorageError> {
        let mut task_statement = self.conn.prepare(
            "SELECT id, name, active_tab_id, collapsed, created_at FROM tasks ORDER BY position ASC",
        )?;
        let task_rows: Vec<(i64, String, Option<i64>, bool, i64)> = task_statement
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get::<_, i64>(3)? != 0,
                    row.get(4)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        if task_rows.is_empty() {
            return Ok(None);
        }

        let mut tab_statement = self.conn.prepare(
            "SELECT id, url, title, private FROM tabs WHERE task_id = ?1 ORDER BY position ASC",
        )?;
        let mut tasks = Vec::with_capacity(task_rows.len());
        for (id, name, active_tab_id, collapsed, created_at) in task_rows {
            let tabs: Vec<WorkspaceTab> = tab_statement
                .query_map(params![id], |row| {
                    Ok(WorkspaceTab {
                        id: row.get::<_, i64>(0)? as u64,
                        url: row.get(1)?,
                        title: row.get(2)?,
                        private: row.get::<_, i64>(3)? != 0,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            tasks.push(WorkspaceTask {
                id: id as u64,
                name,
                tabs,
                active_tab_id: active_tab_id.map(|value| value as u64),
                collapsed,
                created_at,
                closed: Vec::new(),
            });
        }

        let mut closed_statement = self.conn.prepare(
            "SELECT task_id, url, title FROM closed_tabs ORDER BY task_id ASC, position ASC",
        )?;
        let closed_rows: Vec<(i64, String, String)> = closed_statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        for (task_id, url, title) in closed_rows {
            if let Some(task) = tasks.iter_mut().find(|task| task.id as i64 == task_id) {
                task.closed.push(ClosedTab { url, title });
            }
        }

        let selected_task_id = self
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'selected_task'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .and_then(|value| value.parse::<u64>().ok());

        Ok(Some(Workspace {
            tasks,
            selected_task_id,
        }))
    }

    pub fn add_bookmark(&self, url: &str, title: &str) -> Result<(), StorageError> {
        let url = url.trim();
        if url.is_empty() {
            return Ok(());
        }
        self.conn.execute(
            r#"
            INSERT INTO bookmarks (url, title, created_at) VALUES (?1, ?2, ?3)
            ON CONFLICT(url) DO UPDATE SET
                title = excluded.title,
                created_at = excluded.created_at
            "#,
            params![url, title, now_epoch()],
        )?;
        Ok(())
    }

    pub fn remove_bookmark(&self, url: &str) -> Result<bool, StorageError> {
        let changed = self
            .conn
            .execute("DELETE FROM bookmarks WHERE url = ?1", params![url.trim()])?;
        Ok(changed > 0)
    }

    pub fn is_bookmarked(&self, url: &str) -> Result<bool, StorageError> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM bookmarks WHERE url = ?1",
            params![url.trim()],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    /// Bookmark suggestions; an empty query returns the most recent bookmarks.
    pub fn suggest_bookmarks(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<BookmarkEntry>, StorageError> {
        let query = query.trim();
        let mut statement = if query.is_empty() {
            self.conn.prepare(
                "SELECT url, title, created_at FROM bookmarks ORDER BY created_at DESC, id DESC LIMIT ?1",
            )?
        } else {
            let escaped = escape_like(query);
            let contains = format!("%{escaped}%");
            let prefix = format!("{escaped}%");
            let mut statement = self.conn.prepare(
                r#"
                SELECT url, title, created_at FROM bookmarks
                WHERE url LIKE ?1 ESCAPE '\' OR title LIKE ?1 ESCAPE '\'
                ORDER BY
                    CASE
                        WHEN url LIKE ?2 ESCAPE '\' THEN 0
                        WHEN title LIKE ?2 ESCAPE '\' THEN 1
                        ELSE 2
                    END,
                    created_at DESC,
                    id DESC
                LIMIT ?3
                "#,
            )?;
            return statement
                .query_map(params![contains, prefix, limit as i64], |row| {
                    Ok(BookmarkEntry {
                        url: row.get(0)?,
                        title: row.get(1)?,
                        created_at: row.get(2)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()
                .map_err(Into::into);
        };
        statement
            .query_map(params![limit as i64], |row| {
                Ok(BookmarkEntry {
                    url: row.get(0)?,
                    title: row.get(1)?,
                    created_at: row.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    /// Min's `!bookmarks` view: bookmarks newest first, optionally filtered.
    pub fn list_bookmarks(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<BookmarkEntry>, StorageError> {
        let query = query.trim();
        let mut statement = if query.is_empty() {
            self.conn.prepare(
                "SELECT url, title, created_at FROM bookmarks ORDER BY created_at DESC, id DESC LIMIT ?1",
            )?
        } else {
            self.conn.prepare(
                r#"
                SELECT url, title, created_at FROM bookmarks
                WHERE url LIKE ?1 ESCAPE '\' OR title LIKE ?1 ESCAPE '\'
                ORDER BY created_at DESC, id DESC
                LIMIT ?2
                "#,
            )?
        };
        let rows = if query.is_empty() {
            statement
                .query_map(params![limit as i64], |row| bookmark_entry(row))?
                .collect::<Result<Vec<_>, _>>()?
        } else {
            let contains = format!("%{}%", escape_like(query));
            statement
                .query_map(params![contains, limit as i64], |row| bookmark_entry(row))?
                .collect::<Result<Vec<_>, _>>()?
        };
        Ok(rows)
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, StorageError> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Deletes every history row (FTS triggers keep the index in sync).
    pub fn clear_history(&self) -> Result<usize, StorageError> {
        Ok(self.conn.execute("DELETE FROM history", [])?)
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
    if current < 3 {
        let transaction = conn.transaction()?;
        transaction.execute_batch(SCHEMA_V3)?;
        transaction.pragma_update(None, "user_version", 3)?;
        transaction.commit()?;
        current = 3;
        debug!("storage: migrated schema to v3 (task workspace)");
    }
    if current < 4 {
        let transaction = conn.transaction()?;
        transaction.execute_batch(SCHEMA_V4)?;
        transaction.pragma_update(None, "user_version", 4)?;
        transaction.commit()?;
        current = 4;
        debug!("storage: migrated schema to v4 (task metadata)");
    }
    if current < 5 {
        let transaction = conn.transaction()?;
        transaction.execute_batch(SCHEMA_V5)?;
        transaction.pragma_update(None, "user_version", 5)?;
        transaction.commit()?;
        current = 5;
        debug!("storage: migrated schema to v5 (bookmarks)");
    }
    if current < 6 {
        let transaction = conn.transaction()?;
        transaction.execute_batch(SCHEMA_V6)?;
        transaction.pragma_update(None, "user_version", 6)?;
        transaction.commit()?;
        current = 6;
        debug!("storage: migrated schema to v6 (private tabs)");
    }
    if current < 7 {
        let transaction = conn.transaction()?;
        transaction.execute_batch(SCHEMA_V7)?;
        transaction.pragma_update(None, "user_version", 7)?;
        transaction.commit()?;
        current = 7;
        debug!("storage: migrated schema to v7 (closed-tab stacks)");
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

fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}

fn bookmark_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<BookmarkEntry> {
    Ok(BookmarkEntry {
        url: row.get(0)?,
        title: row.get(1)?,
        created_at: row.get(2)?,
    })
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
    fn workspace_roundtrips() {
        let mut storage = Storage::open_in_memory().unwrap();
        let workspace = Workspace {
            tasks: vec![
                WorkspaceTask {
                    id: 1,
                    name: "Task 1".into(),
                    tabs: vec![
                        WorkspaceTab {
                            id: 1,
                            url: "https://example.com/".into(),
                            title: "Example Domain".into(),
                            private: false,
                        },
                        WorkspaceTab {
                            id: 2,
                            url: "https://niagara.example/".into(),
                            title: "Niagara".into(),
                            private: true,
                        },
                    ],
                    active_tab_id: Some(2),
                    collapsed: false,
                    created_at: 1_700_000_000,
                    closed: vec![ClosedTab {
                        url: "https://closed.example/".into(),
                        title: "Closed".into(),
                    }],
                },
                WorkspaceTask {
                    id: 2,
                    name: "Task 2".into(),
                    tabs: vec![WorkspaceTab {
                        id: 3,
                        url: String::new(),
                        title: "New Tab".into(),
                        private: false,
                    }],
                    active_tab_id: None,
                    collapsed: true,
                    created_at: 1_700_000_100,
                    closed: Vec::new(),
                },
            ],
            selected_task_id: Some(2),
        };
        storage.save_workspace(&workspace).unwrap();

        let loaded = storage.load_workspace().unwrap().unwrap();
        assert_eq!(loaded, workspace);
    }

    #[test]
    fn workspace_save_replaces_previous() {
        let mut storage = Storage::open_in_memory().unwrap();
        let mut workspace = Workspace::default();
        workspace.tasks.push(WorkspaceTask {
            id: 1,
            name: "One".into(),
            tabs: vec![WorkspaceTab {
                id: 1,
                url: "https://a.example/".into(),
                title: "A".into(),
                private: false,
            }],
            active_tab_id: Some(1),
            collapsed: false,
            created_at: 0,
            closed: Vec::new(),
        });
        workspace.selected_task_id = Some(1);
        storage.save_workspace(&workspace).unwrap();

        workspace.tasks[0].tabs.push(WorkspaceTab {
            id: 2,
            url: "https://b.example/".into(),
            title: "B".into(),
            private: false,
        });
        storage.save_workspace(&workspace).unwrap();

        let loaded = storage.load_workspace().unwrap().unwrap();
        assert_eq!(loaded.tasks.len(), 1);
        assert_eq!(loaded.tasks[0].tabs.len(), 2);
        assert_eq!(loaded.selected_task_id, Some(1));
    }

    #[test]
    fn settings_and_history_clearing() {
        let storage = Storage::open_in_memory().unwrap();
        assert_eq!(storage.get_setting("record_history").unwrap(), None);
        storage.set_setting("record_history", "false").unwrap();
        assert_eq!(
            storage.get_setting("record_history").unwrap().as_deref(),
            Some("false")
        );

        storage
            .record_visit("https://example.com/", "Example")
            .unwrap();
        assert_eq!(storage.visit_count().unwrap(), 1);
        let cleared = storage.clear_history().unwrap();
        assert_eq!(cleared, 1);
        assert_eq!(storage.visit_count().unwrap(), 0);
        assert!(storage.suggest("example", 5).unwrap().is_empty());
    }

    #[test]
    fn bookmarks_add_remove_and_suggest() {
        let storage = Storage::open_in_memory().unwrap();
        storage
            .add_bookmark("https://niagarafallstourism.com/", "Niagara Falls Canada")
            .unwrap();
        storage
            .add_bookmark("https://example.com/", "Example Domain")
            .unwrap();
        storage
            .add_bookmark(
                "https://niagarafallstourism.com/",
                "Niagara Falls (updated)",
            )
            .unwrap();

        assert!(
            storage
                .is_bookmarked("https://niagarafallstourism.com/")
                .unwrap()
        );
        assert!(!storage.is_bookmarked("https://missing.example/").unwrap());

        let matches = storage.suggest_bookmarks("niagara", 5).unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].title, "Niagara Falls (updated)");

        let recent = storage.suggest_bookmarks("", 1).unwrap();
        assert_eq!(recent.len(), 1);

        assert!(storage.remove_bookmark("https://example.com/").unwrap());
        assert!(!storage.remove_bookmark("https://example.com/").unwrap());
    }

    #[test]
    fn history_view_lists_newest_and_removes() {
        let storage = Storage::open_in_memory().unwrap();
        storage.record_visit("https://a.example/", "Alpha").unwrap();
        storage.record_visit("https://b.example/", "Beta").unwrap();

        let all = storage.list_history("", 10).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].url, "https://b.example/");
        assert!(all[0].visited_at > 0);

        let filtered = storage.list_history("alp", 10).unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].title, "Alpha");

        assert!(storage.remove_history("https://b.example/").unwrap());
        assert!(!storage.remove_history("https://b.example/").unwrap());
        assert_eq!(storage.list_history("", 10).unwrap().len(), 1);
        // The delete trigger keeps FTS in sync.
        assert!(storage.suggest("beta", 5).unwrap().is_empty());
    }

    #[test]
    fn bookmark_view_lists_newest_first() {
        let storage = Storage::open_in_memory().unwrap();
        storage.add_bookmark("https://a.example/", "Alpha").unwrap();
        storage.add_bookmark("https://b.example/", "Beta").unwrap();

        let all = storage.list_bookmarks("", 10).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].url, "https://b.example/");
        assert!(all[0].created_at > 0);

        let filtered = storage.list_bookmarks("alpha", 10).unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].url, "https://a.example/");
    }

    #[test]
    fn empty_workspace_loads_as_none() {
        let storage = Storage::open_in_memory().unwrap();
        assert_eq!(storage.load_workspace().unwrap(), None);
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
