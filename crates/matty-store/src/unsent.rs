//! What the user read while the server could not be reached. Each is a sync
//! cursor, so it survives a quit without a schema change, and goes to the
//! server with the next load.

use rusqlite::{Connection, params};

use crate::Result;

/// What was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    /// A channel, by its id.
    Channel,
    /// A followed thread, by its root post's id.
    Thread,
}

impl Read {
    pub(crate) fn prefix(self) -> &'static str {
        match self {
            Self::Channel => "unsent_read:",
            Self::Thread => "unsent_thread_read:",
        }
    }
}

/// Keeps that `id` was read up to `seen`, the server's time of the newest
/// message then. The last word counts: a thread can be marked unread again.
pub fn keep(conn: &Connection, what: Read, id: &str, seen: i64) -> Result<()> {
    let key = format!("{}{id}", what.prefix());
    crate::posts::set_cursor(conn, &key, &seen.to_string())
}

/// Forgets a kept read: the server has it, or knows better.
pub fn forget(conn: &Connection, what: Read, id: &str) -> Result<()> {
    conn.prepare_cached("DELETE FROM sync_cursors WHERE key = ?1")?
        .execute([format!("{}{id}", what.prefix())])?;
    Ok(())
}

/// Every kept read of a kind, as (id, read up to).
pub fn kept(conn: &Connection, what: Read) -> Result<Vec<(String, i64)>> {
    let prefix = what.prefix();
    // `;` follows `:`, so this is every key with the prefix, off the index.
    let end = prefix.replace(':', ";");
    let mut statement = conn.prepare_cached(
        "SELECT substr(key, length(?1) + 1), CAST(value AS INTEGER)
         FROM sync_cursors WHERE key >= ?1 AND key < ?2 ORDER BY key",
    )?;
    let kept = statement
        .query_map(params![prefix, end], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;

    #[test]
    fn a_kept_read_holds_its_last_word_until_forgotten() -> Result<()> {
        let store = Store::open_in_memory()?;
        let conn = store.conn();
        keep(conn, Read::Channel, "c2", 5)?;
        keep(conn, Read::Channel, "c1", 9)?;
        keep(conn, Read::Channel, "c1", 7)?;
        keep(conn, Read::Thread, "c1", 1)?;
        assert_eq!(
            kept(conn, Read::Channel)?,
            [("c1".to_owned(), 7), ("c2".to_owned(), 5)]
        );
        forget(conn, Read::Channel, "c1")?;
        assert_eq!(kept(conn, Read::Channel)?, [("c2".to_owned(), 5)]);
        assert_eq!(kept(conn, Read::Thread)?, [("c1".to_owned(), 1)]);
        Ok(())
    }
}
