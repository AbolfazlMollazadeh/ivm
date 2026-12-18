//! Operator settings stored in the database (JSON values). Secrets never
//! go here; they live in the sealed secret store.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::domain::UnixMillis;

pub fn get<T: DeserializeOwned>(c: &Connection, key: &str) -> rusqlite::Result<Option<T>> {
    let v: Option<String> = c
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(v.and_then(|s| serde_json::from_str(&s).ok()))
}

pub fn put<T: Serialize>(c: &Connection, key: &str, v: &T) -> rusqlite::Result<()> {
    let s = serde_json::to_string(v).unwrap_or_else(|_| "null".into());
    c.execute(
        "INSERT INTO settings(key, value, updated_ms) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_ms = excluded.updated_ms",
        params![key, s, UnixMillis::now().0],
    )?;
    Ok(())
}

pub fn delete(c: &Connection, key: &str) -> rusqlite::Result<()> {
    c.execute("DELETE FROM settings WHERE key = ?1", [key])?;
    Ok(())
}
