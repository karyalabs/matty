//! What the user read, and the drafts they changed, that the server does not
//! have yet. Each is a sync cursor, so it survives a quit without a schema
//! change, and goes to the server with the next load.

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
    fn prefix(self) -> &'static str {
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
    with_prefix(conn, what.prefix())
}

/// The prefix of a draft's key: its channel and root post follow, with a
/// colon between them.
const DRAFT: &str = "unsent_draft:";

/// Keeps that the draft of a channel (`root_id` empty) or thread was changed
/// or cleared here at `at`.
pub fn keep_draft(conn: &Connection, channel_id: &str, root_id: &str, at: i64) -> Result<()> {
    let key = format!("{DRAFT}{channel_id}:{root_id}");
    crate::posts::set_cursor(conn, &key, &at.to_string())
}

/// Forgets the change made to a draft at `at`: the server has it. One made
/// since stays.
pub fn forget_draft(conn: &Connection, channel_id: &str, root_id: &str, at: i64) -> Result<()> {
    conn.prepare_cached("DELETE FROM sync_cursors WHERE key = ?1 AND value = ?2")?
        .execute([format!("{DRAFT}{channel_id}:{root_id}"), at.to_string()])?;
    Ok(())
}

/// Every kept draft change, as (channel, root post, changed at).
pub fn kept_drafts(conn: &Connection) -> Result<Vec<(String, String, i64)>> {
    Ok(with_prefix(conn, DRAFT)?
        .into_iter()
        .filter_map(|(key, at)| {
            let (channel_id, root_id) = key.split_once(':')?;
            Some((channel_id.to_owned(), root_id.to_owned(), at))
        })
        .collect())
}

/// Every cursor whose key starts with `prefix`, as (the rest of it, value).
fn with_prefix(conn: &Connection, prefix: &str) -> Result<Vec<(String, i64)>> {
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
    fn a_draft_changed_again_stays_kept_until_that_is_told() -> Result<()> {
        let store = Store::open_in_memory()?;
        let conn = store.conn();
        keep_draft(conn, "c1", "", 5)?;
        keep_draft(conn, "c1", "r1", 6)?;
        keep_draft(conn, "c1", "", 7)?;
        forget_draft(conn, "c1", "", 5)?;
        forget_draft(conn, "c1", "r1", 6)?;
        assert_eq!(kept_drafts(conn)?, [("c1".to_owned(), String::new(), 7)]);
        assert_eq!(kept(conn, Read::Channel)?, []);
        Ok(())
    }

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
