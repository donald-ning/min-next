//! SQLite storage for Min-Next.
//!
//! Schema v1 keeps a deduplicated visit history keyed by URL. Full-text search
//! (FTS5) and bookmarks/settings land in later migrations; the suggestion query
//! here is a LIKE-based prefix/contains match that mirrors what the search panel
//! needs today.

use rusqlite::{Connection, OptionalExtension, params};
use schema::{bookmark_entry, escape_like, fts_match_query, migrate, now_epoch};
use std::path::Path;
use thiserror::Error;
mod schema;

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

#[cfg(test)]
mod tests;
