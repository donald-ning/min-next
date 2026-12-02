//! Schema definitions and migrations.

use crate::{BookmarkEntry, SCHEMA_VERSION, StorageError};
use rusqlite::Connection;
use tracing::debug;

pub(crate) const SCHEMA_V10: &str = r#"
ALTER TABLE tabs ADD COLUMN last_activity INTEGER NOT NULL DEFAULT 0;
"#;

pub(crate) const SCHEMA_V9: &str = r#"
CREATE TABLE IF NOT EXISTS passwords (
    id INTEGER PRIMARY KEY,
    origin TEXT NOT NULL,
    username TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(origin, username)
);
CREATE INDEX IF NOT EXISTS idx_passwords_origin ON passwords(origin);
"#;

pub(crate) const SCHEMA_V8: &str = r#"
ALTER TABLE bookmarks ADD COLUMN tags TEXT NOT NULL DEFAULT '[]';
"#;

pub(crate) const SCHEMA_V7: &str = r#"
CREATE TABLE IF NOT EXISTS closed_tabs (
    id INTEGER PRIMARY KEY,
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    url TEXT NOT NULL,
    title TEXT NOT NULL DEFAULT '',
    position INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_closed_tabs_task ON closed_tabs(task_id, position);
"#;

pub(crate) const SCHEMA_V6: &str = r#"
ALTER TABLE tabs ADD COLUMN private INTEGER NOT NULL DEFAULT 0;
"#;

pub(crate) const SCHEMA_V5: &str = r#"
CREATE TABLE IF NOT EXISTS bookmarks (
    id INTEGER PRIMARY KEY,
    url TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_bookmarks_created ON bookmarks(created_at DESC);
"#;

pub(crate) const SCHEMA_V4: &str = r#"
ALTER TABLE tasks ADD COLUMN collapsed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tasks ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;
"#;

pub(crate) const SCHEMA_V3: &str = r#"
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

pub(crate) const SCHEMA_V2: &str = r#"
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

pub(crate) const SCHEMA_V1: &str = r#"
CREATE TABLE IF NOT EXISTS history (
    id INTEGER PRIMARY KEY,
    url TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL DEFAULT '',
    visited_at INTEGER NOT NULL,
    visit_count INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX IF NOT EXISTS idx_history_visited_at ON history(visited_at DESC);
"#;

pub(crate) fn migrate(conn: &mut Connection) -> Result<(), StorageError> {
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
    if current < 8 {
        let transaction = conn.transaction()?;
        transaction.execute_batch(SCHEMA_V8)?;
        transaction.pragma_update(None, "user_version", 8)?;
        transaction.commit()?;
        current = 8;
        debug!("storage: migrated schema to v8 (bookmark tags)");
    }
    if current < 9 {
        let transaction = conn.transaction()?;
        transaction.execute_batch(SCHEMA_V9)?;
        transaction.pragma_update(None, "user_version", 9)?;
        transaction.commit()?;
        current = 9;
        debug!("storage: migrated schema to v9 (saved passwords)");
    }
    if current < 10 {
        let transaction = conn.transaction()?;
        transaction.execute_batch(SCHEMA_V10)?;
        transaction.pragma_update(None, "user_version", 10)?;
        transaction.commit()?;
        current = 10;
        debug!("storage: migrated schema to v10 (tab activity)");
    }
    let _ = current;
    Ok(())
}

/// Builds `"tok"* "tok2"*` from user input. Quoting keeps FTS5 operators
/// (`-`, `(`, `*`, `:`) from being interpreted; tokens are reduced to
/// alphanumeric runs so punctuation in URLs does not produce empty tokens.
pub(crate) fn fts_match_query(input: &str) -> Option<String> {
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

pub(crate) fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}

pub(crate) fn bookmark_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<BookmarkEntry> {
    let raw: String = row.get(3)?;
    Ok(BookmarkEntry {
        url: row.get(0)?,
        title: row.get(1)?,
        created_at: row.get(2)?,
        tags: decode_tags(&raw),
    })
}

pub(crate) fn encode_tags(tags: &[String]) -> String {
    serde_json::to_string(tags).unwrap_or_else(|_| "[]".to_string())
}

pub(crate) fn decode_tags(raw: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(raw).unwrap_or_default()
}

pub(crate) fn escape_like(input: &str) -> String {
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

/// Registers the SQL helpers the bookmark queries rely on.
pub(crate) fn install_functions(conn: &Connection) -> rusqlite::Result<()> {
    // Filtering tags in SQL keeps the result complete: the old Rust-side pass
    // only saw a fixed window of recent rows. SQLite's own `lower()` folds
    // ASCII only, so this helper keeps the Unicode-aware prefix rule.
    conn.create_scalar_function(
        "tag_has_prefix",
        2,
        rusqlite::functions::FunctionFlags::SQLITE_UTF8
            | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let raw: String = ctx.get(0)?;
            let filter: String = ctx.get(1)?;
            let needle = filter.to_lowercase();
            let matched = decode_tags(&raw)
                .iter()
                .any(|tag| tag.to_lowercase().starts_with(&needle));
            Ok(i64::from(matched))
        },
    )
}
