//! What the user read, and the drafts and preferences they changed, that the
//! server does not have yet. Each is a sync cursor, so it survives a quit without a schema
//! change, and goes to the server with the next load.

use std::hash::{DefaultHasher, Hash, Hasher};

use matty_api::models::{Draft, Preference};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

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

/// The prefix of a preference's key: its category and name follow, with a line
/// break between them.
const PREFERENCE: &str = "unsent_preference:";

/// A change to a preference that the server may not have yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptPreference {
    /// What it was set to, or what was removed.
    pub preference: Preference,
    /// Whether it was removed.
    pub removed: bool,
    /// What the server may still have of it: what it was before, then each
    /// change made here since, this one last.
    known: Vec<String>,
}

impl KeptPreference {
    fn is(&self, preference: &Preference, removed: bool) -> bool {
        self.preference == *preference && self.removed == removed
    }

    /// Whether `theirs`, the server's value, is what this was made on or came
    /// from here, rather than from another device since.
    pub fn is_newer_than(&self, theirs: Option<&str>) -> bool {
        self.known.contains(&value_hash(theirs))
    }
}

/// A preference's value, short; none is a removed one. As with [`content`],
/// another Rust version may give another answer: the server's value then wins.
fn value_hash(value: Option<&str>) -> String {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    format!("{:x}", hasher.finish())
}

fn preference_key(preference: &Preference) -> String {
    format!("{PREFERENCE}{}\n{}", preference.category, preference.name)
}

/// The kept change to one preference.
fn kept_preference(conn: &Connection, preference: &Preference) -> Result<Option<KeptPreference>> {
    let value = crate::posts::cursor(conn, &preference_key(preference))?;
    Ok(value.and_then(|value| serde_json::from_str(&value).ok()))
}

fn store_preference(conn: &Connection, kept: &KeptPreference) -> Result<()> {
    let value = serde_json::json!(kept).to_string();
    crate::posts::set_cursor(conn, &preference_key(&kept.preference), &value)
}

/// Keeps a change to a preference until the server has it. It must run before
/// the change is stored: the value there is what it was made on.
pub fn keep_preference(conn: &Connection, preference: &Preference, removed: bool) -> Result<()> {
    let mut known = match kept_preference(conn, preference)? {
        Some(before) => before.known,
        None => {
            let stored = crate::sidebar::preference(conn, &preference.category, &preference.name)?;
            vec![value_hash(stored.as_deref())]
        }
    };
    known.push(value_hash((!removed).then_some(preference.value.as_str())));
    // As in [`KeptDraft::new`].
    if known.len() > SENT {
        known.remove(SENT / 2);
    }
    let kept = KeptPreference {
        preference: preference.clone(),
        removed,
        known,
    };
    store_preference(conn, &kept)
}

/// Forgets a kept change that will not be sent again, unless the preference
/// changed here once more.
pub fn forget_preference(conn: &Connection, preference: &Preference, removed: bool) -> Result<()> {
    if kept_preference(conn, preference)?.is_some_and(|kept| kept.is(preference, removed)) {
        conn.prepare_cached("DELETE FROM sync_cursors WHERE key = ?1")?
            .execute([preference_key(preference)])?;
    }
    Ok(())
}

/// The server took a change. One made here since stays kept, on top of it.
pub fn preference_sent(conn: &Connection, preference: &Preference, removed: bool) -> Result<()> {
    forget_preference(conn, preference, removed)?;
    if let Some(mut kept) = kept_preference(conn, preference)? {
        let sent = value_hash((!removed).then_some(preference.value.as_str()));
        if let Some(at) = kept.known.iter().position(|known| *known == sent) {
            kept.known.drain(..at);
            store_preference(conn, &kept)?;
        }
    }
    Ok(())
}

/// Every kept preference change.
pub fn kept_preferences(conn: &Connection) -> Result<Vec<KeptPreference>> {
    let kept = with_prefix(conn, PREFERENCE)?;
    Ok(kept
        .iter()
        .filter_map(|(_, value)| serde_json::from_str(value).ok())
        .collect())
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
    fn a_kept_preference_knows_what_came_from_here() -> Result<()> {
        let store = Store::open_in_memory()?;
        let conn = store.conn();
        let note = |value: &str| Preference {
            user_id: "me".into(),
            category: "matty_notes".into(),
            name: "ada, the first".into(),
            value: value.into(),
        };
        let change = |value: &str| -> Result<()> {
            keep_preference(conn, &note(value), false)?;
            crate::sidebar::upsert_preferences(conn, &[note(value)])
        };
        let only = || -> Result<KeptPreference> { Ok(kept_preferences(conn)?.remove(0)) };
        crate::sidebar::upsert_preferences(conn, &[note("old")])?;
        change("one")?;
        change("two")?;
        let kept = only()?;
        assert_eq!(kept.preference, note("two"));
        assert!(kept.is_newer_than(Some("old")) && kept.is_newer_than(Some("one")));
        assert!(!kept.is_newer_than(Some("theirs")) && !kept.is_newer_than(None));
        // The first one arrived; what came before it can't come back.
        preference_sent(conn, &note("one"), false)?;
        assert!(!only()?.is_newer_than(Some("old")) && only()?.is_newer_than(Some("one")));
        forget_preference(conn, &note("one"), false)?;
        assert_eq!(kept_preferences(conn)?.len(), 1);
        // Removed, and a new one after it.
        keep_preference(conn, &note("two"), true)?;
        crate::sidebar::delete_preferences(conn, &[note("two")])?;
        preference_sent(conn, &note("two"), false)?;
        assert!(only()?.removed && only()?.is_newer_than(None));
        for n in 0..100 {
            change(&n.to_string())?;
        }
        assert_eq!(only()?.known.len(), SENT);
        assert!(only()?.is_newer_than(Some("two")) && only()?.is_newer_than(Some("99")));
        preference_sent(conn, &note("99"), false)?;
        assert_eq!(kept_preferences(conn)?, []);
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
