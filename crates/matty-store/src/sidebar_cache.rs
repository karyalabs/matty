//! The sidebars and the team rail kept in memory, so a post or a read in one
//! channel reads that channel's rows again and not every channel's.
//!
//! Nothing has to say what changed: SQLite reports every row written through
//! the connection, whoever writes it, and each read first catches up with
//! those rows. A channel's own row, its membership and the other person in a
//! direct message are read again one by one. Any other write that can move a
//! sidebar (a category, a conversation shown or hidden, a deleted row, many
//! rows at once, another connection's) forgets everything, and the next read
//! is a whole one.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use matty_model::sidebar::{TeamWithUnreads, UnreadMode};
use rusqlite::hooks::{Action, AuthAction, AuthContext, Authorization};
use rusqlite::{Connection, OptionalExtension as _};

use crate::Result;
use crate::sidebar::{self, MutedMentions, SidebarAndClosed, TeamCount};

/// Rows written since the last read beyond which reading everything again
/// is about as cheap as reading them one by one.
const MAX_ROWS: usize = 64;

/// The tables a kept answer comes from; `teams` and `threads` are read every
/// time.
const WATCHED: [&str; 6] = [
    "categories",
    "category_channels",
    "channel_members",
    "channels",
    "preferences",
    "users",
];

/// The rows written since the last read, by rowid.
#[derive(Debug, Default)]
struct Written {
    channels: BTreeSet<i64>,
    members: BTreeSet<i64>,
    users: BTreeSet<i64>,
    preferences: BTreeSet<i64>,
    /// Too many rows, or one whose effect is not a single channel's.
    everything: bool,
}

impl Written {
    fn note(&mut self, action: Action, table: &str, row: i64) {
        let rows = match table {
            "channels" => &mut self.channels,
            "channel_members" => &mut self.members,
            "users" => &mut self.users,
            "preferences" => &mut self.preferences,
            "categories" | "category_channels" => {
                self.everything = true;
                return;
            }
            _ => return,
        };
        // A deleted row can no longer say which channel it was about.
        if !self.everything {
            rows.insert(row);
            self.everything = action == Action::SQLITE_DELETE || rows.len() > MAX_ROWS;
        }
    }
}

/// What was read, as the database has it once [`Written`] is caught up with.
#[derive(Debug)]
struct Read {
    user_id: String,
    mode: UnreadMode,
    /// SQLite's `data_version`, which another connection's writes move.
    /// `None` inside a transaction: what is read there may be rolled back,
    /// which SQLite does not report, so it answers one call only.
    version: Option<i64>,
    /// By team id.
    sidebars: HashMap<String, SidebarAndClosed>,
    /// By channel id.
    counts: Option<HashMap<String, TeamCount>>,
    /// By channel id.
    muted: Option<BTreeMap<String, MutedMentions>>,
}

/// Answers as the queries of the same names in [`sidebar`] do, from memory
/// where it can.
#[derive(Debug)]
pub(crate) struct SidebarCache {
    written: Arc<Mutex<Written>>,
    read: Option<Read>,
}

impl SidebarCache {
    /// Watches the writes made through `conn`, which every later call must
    /// be given again.
    ///
    /// SQLite does not report the row an `INSERT OR REPLACE` pushes out, but
    /// it does report the one put in, which has the same key.
    pub(crate) fn new(conn: &mut Connection) -> Result<Self> {
        let written = Arc::new(Mutex::new(Written::default()));
        let notes = Arc::clone(&written);
        conn.update_hook(Some(move |action, _: &str, table: &str, row| {
            let mut written = notes.lock().unwrap_or_else(PoisonError::into_inner);
            written.note(action, table, row);
        }))?;
        // A `DELETE` with no `WHERE` empties a table without a report.
        // `Ignore` makes SQLite delete, and report, row by row instead.
        conn.authorizer(Some(|context: AuthContext<'_>| match context.action {
            AuthAction::Delete { table_name } if WATCHED.contains(&table_name) => {
                Authorization::Ignore
            }
            _ => Authorization::Allow,
        }))?;
        Ok(Self {
            written,
            read: None,
        })
    }

    pub(crate) fn sidebar_and_closed(
        &mut self,
        conn: &Connection,
        team_id: &str,
        user_id: &str,
        mode: UnreadMode,
    ) -> Result<SidebarAndClosed> {
        let read = self.catch_up(conn, user_id, mode)?;
        if let Some(sidebar) = read.sidebars.get(team_id) {
            return Ok(sidebar.clone());
        }
        let sidebar = sidebar::sidebar_and_closed(conn, team_id, user_id, mode)?;
        read.sidebars.insert(team_id.to_owned(), sidebar.clone());
        Ok(sidebar)
    }

    pub(crate) fn teams_with_unreads(
        &mut self,
        conn: &Connection,
        user_id: &str,
        mode: UnreadMode,
    ) -> Result<Vec<TeamWithUnreads>> {
        let read = self.catch_up(conn, user_id, mode)?;
        let counts = match &mut read.counts {
            Some(counts) => counts,
            none => none.insert(sidebar::team_counts(conn, user_id, mode, None)?),
        };
        sidebar::teams_with_counts(conn, user_id, mode, counts.values())
    }

    pub(crate) fn muted_mentions(
        &mut self,
        conn: &Connection,
        user_id: &str,
        mode: UnreadMode,
    ) -> Result<Vec<MutedMentions>> {
        let read = self.catch_up(conn, user_id, mode)?;
        let muted = match &mut read.muted {
            Some(muted) => muted,
            none => none.insert(
                sidebar::muted_mentions(conn, user_id, mode, None)?
                    .into_iter()
                    .map(|channel| (channel.channel_id.clone(), channel))
                    .collect(),
            ),
        };
        Ok(muted.values().cloned().collect())
    }

    /// What was read, brought up to date with every write since. Nothing is
    /// kept when that fails, so the next read is a whole one.
    fn catch_up(
        &mut self,
        conn: &Connection,
        user_id: &str,
        mode: UnreadMode,
    ) -> Result<&mut Read> {
        let written =
            std::mem::take(&mut *self.written.lock().unwrap_or_else(PoisonError::into_inner));
        let kept = self.read.take();
        let version = match conn.is_autocommit() {
            true => conn
                .prepare_cached("PRAGMA data_version")?
                .query_row([], |row| row.get(0))?,
            false => None,
        };
        let mut read = kept.filter(|read| {
            !written.everything
                && read.user_id == user_id
                && read.mode == mode
                && version.is_some()
                && read.version == version
        });
        if let Some(old) = &mut read
            && !old.apply(conn, &written)?
        {
            read = None;
        }
        Ok(self.read.insert(read.unwrap_or_else(|| Read {
            user_id: user_id.to_owned(),
            mode,
            version,
            sidebars: HashMap::new(),
            counts: None,
            muted: None,
        })))
    }
}

impl Read {
    /// Reads again the channels `written` touched. `false` when the change
    /// is not one of single channels.
    fn apply(&mut self, conn: &Connection, written: &Written) -> Result<bool> {
        let mut channels = BTreeSet::new();
        for row in &written.channels {
            let id: Option<String> = conn
                .prepare_cached("SELECT id FROM channels WHERE rowid = ?1")?
                .query_row([row], |row| row.get(0))
                .optional()?;
            // Written and then rolled back.
            let Some(id) = id else { return Ok(false) };
            channels.insert(id);
        }
        for row in &written.members {
            let member: Option<(String, String)> = conn
                .prepare_cached("SELECT channel_id, user_id FROM channel_members WHERE rowid = ?1")?
                .query_row([row], |row| Ok((row.get(0)?, row.get(1)?)))
                .optional()?;
            let Some((channel_id, user_id)) = member else {
                return Ok(false);
            };
            if user_id == self.user_id {
                channels.insert(channel_id);
            }
        }
        for row in &written.preferences {
            let category: Option<String> = conn
                .prepare_cached("SELECT category FROM preferences WHERE rowid = ?1")?
                .query_row([row], |row| row.get(0))
                .optional()?;
            if category.is_none_or(|category| sidebar::shows_conversation(&category)) {
                return Ok(false);
            }
        }
        let mut people = BTreeSet::new();
        for row in &written.users {
            let id: Option<String> = conn
                .prepare_cached("SELECT id FROM users WHERE rowid = ?1")?
                .query_row([row], |row| row.get(0))
                .optional()?;
            let Some(id) = id else { return Ok(false) };
            people.insert(id);
        }
        if !people.is_empty() {
            let direct = self.sidebars.values().flat_map(|(sections, closed)| {
                let shown = sections.iter().flat_map(|section| &section.channels);
                shown.chain(closed)
            });
            channels.extend(
                direct
                    .filter(|channel| {
                        let person = channel.dm_user_id.as_ref();
                        person.is_some_and(|id| people.contains(id))
                    })
                    .map(|channel| channel.id.clone()),
            );
        }
        for channel_id in channels {
            self.reread(conn, &channel_id)?;
        }
        Ok(true)
    }

    /// Puts what the database now says about one channel in place of what
    /// was read. A sidebar it entered or left, or one that leaves it out as
    /// closed, is forgotten.
    fn reread(&mut self, conn: &Connection, channel_id: &str) -> Result<()> {
        let mut rows = sidebar::channel_rows(conn, channel_id, &self.user_id, self.mode)?;
        self.sidebars.retain(|_, (sections, closed)| {
            let was_closed = closed.iter().any(|c| c.id == channel_id);
            !was_closed
                && sections.iter_mut().all(|section| {
                    let shown = section.channels.iter_mut().find(|c| c.id == channel_id);
                    match (shown, rows.remove(&section.id)) {
                        (Some(shown), Some((row, false))) => *shown = row,
                        (None, None) => {}
                        _ => return false,
                    }
                    true
                })
        });
        if let Some(counts) = &mut self.counts {
            counts.remove(channel_id);
            let count = sidebar::team_counts(conn, &self.user_id, self.mode, Some(channel_id))?;
            counts.extend(count);
        }
        if let Some(muted) = &mut self.muted {
            muted.remove(channel_id);
            let mentions =
                sidebar::muted_mentions(conn, &self.user_id, self.mode, Some(channel_id))?;
            muted.extend(mentions.into_iter().map(|m| (m.channel_id.clone(), m)));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
