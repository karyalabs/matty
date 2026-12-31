//! What the user read, and the drafts they changed, that the server does not
//! have yet. Each is a sync cursor, so it survives a quit without a schema
//! change, and goes to the server with the next load.

use std::hash::{DefaultHasher, Hash, Hasher};

use matty_api::models::Draft;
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
    let kept = with_prefix(conn, what.prefix())?;
    Ok(kept
        .into_iter()
        .filter_map(|(id, seen)| Some((id, seen.parse().ok()?)))
        .collect())
}

/// The prefix of a draft's key: its channel and root post follow, with a
/// colon between them. The value is the rest of [`KeptDraft`], with spaces.
const DRAFT: &str = "unsent_draft:";

/// How many saves [`KeptDraft::sent`] knows at most.
const SENT: usize = 32;

/// A change to a draft that the server does not have yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeptDraft {
    /// The channel it is written in.
    pub channel_id: String,
    /// Empty for the channel's own draft.
    pub root_id: String,
    /// When it was made, by this computer's clock.
    pub at: i64,
    /// The server's time of the copy it was made on, or of a later save from
    /// here; 0 for none.
    base: i64,
    /// What was saved from here since `base`. The server may have any of it,
    /// with a time of its own, when its answer never came.
    sent: Vec<String>,
}

impl KeptDraft {
    /// The change `draft` made here, on top of `before` or else the `stored`
    /// copy.
    pub fn new(draft: &Draft, before: Option<Self>, stored: Option<&Draft>) -> Self {
        let mut kept = before.unwrap_or_else(|| Self {
            channel_id: draft.channel_id.clone(),
            root_id: draft.root_id.clone(),
            base: stored.map_or(0, |stored| stored.update_at),
            ..Self::default()
        });
        kept.at = draft.update_at;
        kept.sent.push(content(draft));
        // The server has one of the oldest if it was slow, or else one of the
        // latest: those in between go.
        if kept.sent.len() > SENT {
            kept.sent.remove(SENT / 2);
        }
        kept
    }

    /// Whether the server's copy is from another device and newer than this,
    /// rather than an older one that came from here or was changed here.
    pub fn is_older_than(&self, theirs: &Draft) -> bool {
        theirs.update_at > self.at
            && theirs.update_at != self.base
            && !self.sent.contains(&content(theirs))
    }

    /// Whether the server's copy says what the draft says here.
    pub fn is(&self, theirs: &Draft) -> bool {
        self.sent.last() == Some(&content(theirs))
    }

    /// The time a draft saved at `saved_at` by the server's clock has from
    /// then on: newer than the copy it was made on, whose echo may still
    /// come, should that clock step back.
    pub fn saved_as(&self, saved_at: i64) -> i64 {
        if saved_at > 0 {
            saved_at.max(self.base + 1)
        } else {
            self.at
        }
    }

    /// The server saved what was sent before this, at `saved_at` by its clock.
    #[must_use]
    pub fn based_on(mut self, saved_at: i64) -> Self {
        self.base = self.base.max(saved_at);
        self
    }
}

/// What a draft says, short. One Rust version may give another answer than
/// the next, which only leaves the clocks to tell.
fn content(draft: &Draft) -> String {
    let mut hasher = DefaultHasher::new();
    (&draft.message, &draft.file_ids).hash(&mut hasher);
    format!("{:x}", hasher.finish())
}

/// Keeps a draft's change until the server has it.
pub fn keep_draft(conn: &Connection, kept: &KeptDraft) -> Result<()> {
    let key = format!("{DRAFT}{}:{}", kept.channel_id, kept.root_id);
    let value = format!("{} {} {}", kept.at, kept.base, kept.sent.join(" "));
    crate::posts::set_cursor(conn, &key, &value)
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

fn parse_draft(key: &str, value: &str) -> Option<KeptDraft> {
    let (channel_id, root_id) = key.split_once(':')?;
    let mut parts = value.split(' ');
    Some(KeptDraft {
        channel_id: channel_id.to_owned(),
        root_id: root_id.to_owned(),
        at: parts.next()?.parse().ok()?,
        base: parts.next()?.parse().ok()?,
        sent: parts.map(ToOwned::to_owned).collect(),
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
    fn a_kept_draft_knows_what_came_from_here() -> Result<()> {
        let store = Store::open_in_memory()?;
        let conn = store.conn();
        let draft = |message: &str, update_at| Draft {
            channel_id: "c1".into(),
            message: message.into(),
            update_at,
            ..Draft::default()
        };
        let first = KeptDraft::new(&draft("hel", 5), None, Some(&draft("h", 90)));
        keep_draft(conn, &first)?;
        let second = KeptDraft::new(&draft("", 7), kept_draft(conn, "c1", "")?, None);
        keep_draft(conn, &second)?;
        assert_eq!(kept_drafts(conn)?, std::slice::from_ref(&second));
        // The copy it was made on, an older save, and another device's text.
        assert!(!second.is_older_than(&draft("h", 90)));
        assert!(!second.is_older_than(&draft("hel", 95)));
        assert!(!second.is_older_than(&draft("theirs", 6)));
        assert!(second.is_older_than(&draft("theirs", 95)));
        assert!(
            !second
                .clone()
                .based_on(95)
                .is_older_than(&draft("theirs", 95))
        );
        assert!(second.is(&draft("", 95)) && !second.is(&draft("hel", 95)));
        // Its time from then on, also when the server's clock stepped back.
        let third = KeptDraft::new(&draft("a", 99), None, Some(&draft("", 90)));
        assert_eq!(third.saved_as(95), 95);
        assert_eq!(third.saved_as(80), 91);
        assert_eq!(third.saved_as(0), 99);
        // However much is typed on, a slow first save is still known.
        let mut last = second;
        for n in 0..100 {
            last = KeptDraft::new(&draft(&n.to_string(), 8), Some(last), None);
        }
        assert!(!last.is_older_than(&draft("hel", 95)));
        assert!(!last.is_older_than(&draft("99", 95)));
        assert_eq!(last.sent.len(), SENT);
        forget_draft(conn, "c1", "")?;
        assert_eq!(kept_draft(conn, "c1", "")?, None);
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
