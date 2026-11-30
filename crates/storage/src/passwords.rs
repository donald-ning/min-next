//! Saved-login metadata (secrets live in the Keychain).

use crate::schema::now_epoch;
use crate::{PasswordEntry, Storage, StorageError};
use rusqlite::params;

impl Storage {
    pub fn save_password(&self, origin: &str, username: &str) -> Result<(), StorageError> {
        self.conn.execute(
            r#"
            INSERT INTO passwords (origin, username, created_at) VALUES (?1, ?2, ?3)
            ON CONFLICT(origin, username) DO UPDATE SET created_at = excluded.created_at
            "#,
            params![origin.trim(), username.trim(), now_epoch()],
        )?;
        Ok(())
    }

    pub fn list_passwords(&self) -> Result<Vec<PasswordEntry>, StorageError> {
        let mut statement = self.conn.prepare(
            "SELECT origin, username, created_at FROM passwords ORDER BY created_at DESC, id DESC",
        )?;
        let rows = statement
            .query_map([], |row| {
                Ok(PasswordEntry {
                    origin: row.get(0)?,
                    username: row.get(1)?,
                    created_at: row.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn password_usernames(&self, origin: &str) -> Result<Vec<String>, StorageError> {
        let mut statement = self.conn.prepare(
            "SELECT username FROM passwords WHERE origin = ?1 ORDER BY created_at DESC, id DESC",
        )?;
        let rows = statement
            .query_map(params![origin.trim()], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn remove_password(&self, origin: &str, username: &str) -> Result<bool, StorageError> {
        let changed = self.conn.execute(
            "DELETE FROM passwords WHERE origin = ?1 AND username = ?2",
            params![origin.trim(), username.trim()],
        )?;
        Ok(changed > 0)
    }
}
