//! Visit history, suggestions and top sites.

use crate::schema::{escape_like, fts_match_query};
use crate::{HistoryEntry, Storage, StorageError};
use rusqlite::params;

impl Storage {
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

    /// Most visited http(s) pages, for the new-tab page. Ties go to the most
    /// recent visit.
    pub fn top_sites(&self, limit: usize) -> Result<Vec<HistoryEntry>, StorageError> {
        let mut statement = self.conn.prepare(
            r#"
            SELECT url, title, visited_at FROM history
            WHERE url LIKE 'http%'
            ORDER BY visit_count DESC, visited_at DESC, id DESC
            LIMIT ?1
            "#,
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
