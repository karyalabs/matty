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
    let kept = with_prefix(conn, what.prefix())?;
    Ok(kept
        .into_iter()
        .filter_map(|(id, seen)| Some((id, seen.parse().ok()?)))
        .collect())
}

/// The prefix of a draft's key: its channel and root post follow, with a
/// colon between them. The value is [`KeptDraft::at`] and, once one is known,
/// [`KeptDraft::over`].
const DRAFT: &str = "unsent_draft:";

/// A change to a draft that the server does not have yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptDraft {
    /// The channel it is written in.
    pub channel_id: String,
    /// Empty for the channel's own draft.
    pub root_id: String,
    /// When it was made, by this computer's clock.
    pub at: i64,
    /// The server's time of an older change from here that it got since: its
    /// copy from then is no newer than this one.
    pub over: i64,
}

/// Keeps that the draft of a channel (`root_id` empty) or thread was changed
/// or cleared here at `at`.
pub fn keep_draft(conn: &Connection, channel_id: &str, root_id: &str, at: i64) -> Result<()> {
    let over = kept_draft(conn, channel_id, root_id)?.map_or(0, |kept| kept.over);
    set_draft(conn, channel_id, root_id, at, over)
}

/// The server got an older change to a draft than the one kept, at `over` by
/// its clock.
pub fn draft_is_over(conn: &Connection, channel_id: &str, root_id: &str, over: i64) -> Result<()> {
    match kept_draft(conn, channel_id, root_id)? {
        Some(kept) => set_draft(conn, channel_id, root_id, kept.at, over.max(kept.over)),
        None => Ok(()),
    }
}

/// Forgets a kept draft change: the server has it, or knows better.
pub fn forget_draft(conn: &Connection, channel_id: &str, root_id: &str) -> Result<()> {
    conn.prepare_cached("DELETE FROM sync_cursors WHERE key = ?1")?
        .execute([format!("{DRAFT}{channel_id}:{root_id}")])?;
    Ok(())
}

/// The kept change to one draft.
pub fn kept_draft(conn: &Connection, channel_id: &str, root_id: &str) -> Result<Option<KeptDraft>> {
    let key = format!("{channel_id}:{root_id}");
    let value = crate::posts::cursor(conn, &format!("{DRAFT}{key}"))?;
    Ok(value.and_then(|value| parse_draft(&key, &value)))
}

/// Every kept draft change.
pub fn kept_drafts(conn: &Connection) -> Result<Vec<KeptDraft>> {
    let kept = with_prefix(conn, DRAFT)?;
    Ok(kept
        .iter()
        .filter_map(|(key, value)| parse_draft(key, value))
        .collect())
}

fn set_draft(conn: &Connection, channel_id: &str, root_id: &str, at: i64, over: i64) -> Result<()> {
    let key = format!("{DRAFT}{channel_id}:{root_id}");
    crate::posts::set_cursor(conn, &key, &format!("{at} {over}"))
}

fn parse_draft(key: &str, value: &str) -> Option<KeptDraft> {
    let (channel_id, root_id) = key.split_once(':')?;
    let (at, over) = value.split_once(' ')?;
    Some(KeptDraft {
        channel_id: channel_id.to_owned(),
        root_id: root_id.to_owned(),
        at: at.parse().ok()?,
        over: over.parse().ok()?,
    })
}

/// Every cursor whose key starts with `prefix`, as (the rest of it, value).
fn with_prefix(conn: &Connection, prefix: &str) -> Result<Vec<(String, String)>> {
    // `;` follows `:`, so this is every key with the prefix, off the index.
    let end = prefix.replace(':', ";");
    let mut statement = conn.prepare_cached(
        "SELECT substr(key, length(?1) + 1), value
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
    fn a_kept_draft_knows_what_it_replaces() -> Result<()> {
        let store = Store::open_in_memory()?;
        let conn = store.conn();
        let kept_as = |root_id: &str, at, over| KeptDraft {
            channel_id: "c1".into(),
            root_id: root_id.into(),
            at,
            over,
        };
        draft_is_over(conn, "c1", "", 3)?;
        assert_eq!(kept_drafts(conn)?, []);
        keep_draft(conn, "c1", "", 5)?;
        keep_draft(conn, "c1", "r1", 6)?;
        draft_is_over(conn, "c1", "", 9)?;
        draft_is_over(conn, "c1", "", 8)?;
        keep_draft(conn, "c1", "", 7)?;
        assert_eq!(kept_drafts(conn)?, [kept_as("", 7, 9), kept_as("r1", 6, 0)]);
        forget_draft(conn, "c1", "")?;
        assert_eq!(kept_draft(conn, "c1", "")?, None);
        assert_eq!(kept_drafts(conn)?, [kept_as("r1", 6, 0)]);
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
