//! Bookmark rows, tags and suggestions.

use crate::schema::{bookmark_entry, escape_like, now_epoch};
use crate::{BookmarkEntry, Storage, StorageError};
use rusqlite::{OptionalExtension, params, params_from_iter, types::Value};

impl Storage {
    /// Adds or refreshes a bookmark; tags are merged with existing ones so a
    /// second `!addbookmark tag` never drops the first.
    pub fn add_bookmark(
        &self,
        url: &str,
        title: &str,
        tags: &[String],
    ) -> Result<(), StorageError> {
        let url = url.trim();
        if url.is_empty() {
            return Ok(());
        }
        // Read-merge-write in one transaction: without it two writers can
        // drop each other's tags (the bug was invisible on one connection).
        let tx = self.conn.unchecked_transaction()?;
        let existing: Option<String> = tx
            .query_row(
                "SELECT tags FROM bookmarks WHERE url = ?1",
                params![url],
                |row| row.get(0),
            )
            .optional()?;
        let mut merged = existing
            .as_deref()
            .map(crate::schema::decode_tags)
            .unwrap_or_default();
        for tag in tags {
            let tag = tag.trim();
            if !tag.is_empty()
                && !merged
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(tag))
            {
                merged.push(tag.to_string());
            }
        }
        tx.execute(
            r#"
            INSERT INTO bookmarks (url, title, created_at, tags) VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT(url) DO UPDATE SET
                title = excluded.title,
                created_at = excluded.created_at,
                tags = excluded.tags
            "#,
            params![url, title, now_epoch(), crate::schema::encode_tags(&merged)],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn bookmark(&self, url: &str) -> Result<Option<BookmarkEntry>, StorageError> {
        Ok(self
            .conn
            .query_row(
                "SELECT url, title, created_at, tags FROM bookmarks WHERE url = ?1",
                params![url.trim()],
                crate::schema::bookmark_entry,
            )
            .optional()?)
    }

    /// Replaces a bookmark's tags (`!bookmarks` editor).
    pub fn set_bookmark_tags(&self, url: &str, tags: &[String]) -> Result<(), StorageError> {
        let mut unique: Vec<String> = Vec::with_capacity(tags.len());
        for tag in tags {
            let tag = tag.trim();
            if !tag.is_empty()
                && !unique
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(tag))
            {
                unique.push(tag.to_string());
            }
        }
        self.conn.execute(
            "UPDATE bookmarks SET tags = ?2 WHERE url = ?1",
            params![url.trim(), crate::schema::encode_tags(&unique)],
        )?;
        Ok(())
    }

    /// Deletes a tag from every bookmark (the whole tag group). Returns the
    /// number of bookmarks that changed.
    pub fn delete_tag(&self, tag: &str) -> Result<usize, StorageError> {
        self.retag(tag, None)
    }

    /// Renames a tag on every bookmark; an existing target keeps one copy.
    pub fn rename_tag(&self, from: &str, to: &str) -> Result<usize, StorageError> {
        let to = to.trim();
        if to.is_empty() {
            return Ok(0);
        }
        self.retag(from, Some(to))
    }

    fn retag(&self, from: &str, to: Option<&str>) -> Result<usize, StorageError> {
        let from = from.trim().trim_start_matches('#').trim();
        if from.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.unchecked_transaction()?;
        let rows: Vec<(String, String)> = {
            let mut statement = tx.prepare("SELECT url, tags FROM bookmarks")?;
            statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<_, _>>()?
        };
        let mut changed = 0;
        for (url, raw) in rows {
            let mut next: Vec<String> = Vec::with_capacity(4);
            let mut touched = false;
            for tag in crate::schema::decode_tags(&raw) {
                if tag.eq_ignore_ascii_case(from) {
                    touched = true;
                    if let Some(to) = to
                        && !next
                            .iter()
                            .any(|existing| existing.eq_ignore_ascii_case(to))
                    {
                        next.push(to.to_string());
                    }
                } else {
                    next.push(tag);
                }
            }
            if !touched {
                continue;
            }
            tx.execute(
                "UPDATE bookmarks SET tags = ?2 WHERE url = ?1",
                params![url, crate::schema::encode_tags(&next)],
            )?;
            changed += 1;
        }
        tx.commit()?;
        Ok(changed)
    }

    /// Distinct tags ranked by bookmark count (Min's tag suggestions).
    pub fn all_tags(&self) -> Result<Vec<(String, i64)>, StorageError> {
        let mut statement = self
            .conn
            .prepare("SELECT url, title, created_at, tags FROM bookmarks")?;
        let bookmarks = statement
            .query_map([], crate::schema::bookmark_entry)?
            .collect::<Result<Vec<_>, _>>()?;
        let mut ranked: Vec<(String, i64)> = Vec::new();
        for bookmark in bookmarks {
            for tag in bookmark.tags {
                if let Some(entry) = ranked
                    .iter_mut()
                    .find(|(name, _)| name.eq_ignore_ascii_case(&tag))
                {
                    entry.1 += 1;
                } else {
                    ranked.push((tag, 1));
                }
            }
        }
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        Ok(ranked)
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
                "SELECT url, title, created_at, tags FROM bookmarks ORDER BY created_at DESC, id DESC LIMIT ?1",
            )?
        } else {
            let escaped = escape_like(query);
            let contains = format!("%{escaped}%");
            let prefix = format!("{escaped}%");
            let mut statement = self.conn.prepare(
                r#"
                SELECT url, title, created_at, tags FROM bookmarks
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
                    crate::schema::bookmark_entry(row)
                })?
                .collect::<Result<Vec<_>, _>>()
                .map_err(Into::into);
        };
        statement
            .query_map(params![limit as i64], |row| {
                crate::schema::bookmark_entry(row)
            })?
            .collect::<Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    /// Min's `!bookmarks` view: newest first, filtered by text and `#tag`
    /// prefixes (every tag must match one of the bookmark's tags, and the
    /// limit applies after filtering).
    pub fn list_bookmarks(
        &self,
        query: &str,
        tags: &[String],
        limit: usize,
    ) -> Result<Vec<BookmarkEntry>, StorageError> {
        let query = query.trim();
        let limit = limit.max(1);
        let mut conditions: Vec<String> = Vec::new();
        let mut values: Vec<Value> = Vec::new();
        if !query.is_empty() {
            values.push(Value::Text(format!("%{}%", escape_like(query))));
            let index = values.len();
            conditions.push(format!(
                "(url LIKE ?{index} ESCAPE '\\' OR title LIKE ?{index} ESCAPE '\\')"
            ));
        }
        for tag in tags {
            values.push(Value::Text(tag.clone()));
            conditions.push(format!("tag_has_prefix(tags, ?{})", values.len()));
        }
        let mut sql = String::from("SELECT url, title, created_at, tags FROM bookmarks");
        if !conditions.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&conditions.join(" AND "));
        }
        values.push(Value::Integer(limit as i64));
        sql.push_str(&format!(
            " ORDER BY created_at DESC, id DESC LIMIT ?{}",
            values.len()
        ));

        let mut statement = self.conn.prepare(&sql)?;
        let rows = statement
            .query_map(params_from_iter(values), bookmark_entry)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}
