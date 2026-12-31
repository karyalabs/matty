//! Posts written but not yet acknowledged by the server (PLAN §6.5).
//!
//! Each send has a row here and an optimistic row in `posts` whose id is
//! its `pending_post_id`. The server echoes that id, so whichever of the
//! REST response or the WebSocket `posted` event arrives first replaces the
//! optimistic row and the other changes nothing.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension as _, Row, params};
use serde_json::Value;

use crate::Result;

/// A queued send.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outgoing {
    /// The client's id for the post, `{user_id}:{millis}` by convention.
    pub pending_post_id: String,
    /// Channel.
    pub channel_id: String,
    /// Thread root for a reply, or empty.
    pub root_id: String,
    /// Message text.
    pub message: String,
    /// Uploaded file ids.
    pub file_ids: Vec<String>,
    /// Files attached while offline, by local path: they upload before the
    /// post goes, each joining `file_ids` once it is up ([`file_up`]).
    pub local_files: Vec<String>,
    /// Post properties.
    pub props: HashMap<String, Value>,
    /// When it was written, on the local clock (ms).
    pub created_at: i64,
    /// Sends tried so far.
    pub attempts: i64,
    /// Why the last attempt failed; `None` while it is pending.
    pub last_error: Option<String>,
    /// Message priority, sent as `metadata.priority` (#220).
    pub priority: Option<matty_api::models::PostPriority>,
    /// The post's type, such as `burn_on_read`; empty for a regular one.
    pub kind: String,
    /// The thread a reply answers is not in the cache: its root was deleted,
    /// or a channel that started over didn't bring it back. Read from the
    /// cache, never stored.
    pub root_gone: bool,
}

const COLUMNS: &str = "pending_post_id, channel_id, root_id, message, file_ids, props, created_at,
    attempts, last_error, local_files, priority, kind";

/// [`Outgoing::root_gone`], read after [`COLUMNS`].
const ROOT_GONE: &str = "root_id != '' AND NOT EXISTS
    (SELECT 1 FROM posts WHERE posts.id = outbox.root_id AND posts.delete_at = 0)";

fn from_row(row: &Row<'_>) -> rusqlite::Result<Outgoing> {
    let file_ids: String = row.get(4)?;
    let props: String = row.get(5)?;
    Ok(Outgoing {
        pending_post_id: row.get(0)?,
        channel_id: row.get(1)?,
        root_id: row.get(2)?,
        message: row.get(3)?,
        file_ids: serde_json::from_str(&file_ids).unwrap_or_default(),
        props: serde_json::from_str(&props).unwrap_or_default(),
        created_at: row.get(6)?,
        attempts: row.get(7)?,
        last_error: row.get(8)?,
        local_files: serde_json::from_str(&row.get::<_, String>(9)?).unwrap_or_default(),
        priority: serde_json::from_str(&row.get::<_, String>(10)?).ok(),
        kind: row.get(11)?,
        root_gone: row.get(12)?,
    })
}

/// Where the app keeps its own copies of files attached while offline, such
/// as pasted images, for the account whose database is `database`: each in
/// a folder of its own. They go once uploaded or when their send does.
pub fn copies_dir(database: &Path) -> PathBuf {
    database.with_extension("outbox")
}

/// Deletes `path` if it is one of [`copies_dir`]'s; a file of the user's own
/// stays.
fn drop_copy(conn: &Connection, path: &str) {
    let Some(database) = conn.path().filter(|path| !path.is_empty()) else {
        return;
    };
    let folder = Path::new(path).parent();
    // By name: SQLite resolves links in the database's path.
    let copies = folder.and_then(Path::parent).and_then(Path::file_name);
    if copies.is_some()
        && copies == copies_dir(Path::new(database)).file_name()
        && let Some(folder) = folder
    {
        // At worst it stays until sign out.
        std::fs::remove_dir_all(folder).ok();
    }
}

/// How old a copy no send needs is before it goes.
pub(crate) const STRAY_AFTER: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Deletes the copies in [`copies_dir`] older than `age` that no queued send
/// carries: Matty quit while their message was still being written.
pub(crate) fn drop_stray_copies(conn: &Connection, database: &Path, age: Duration) -> Result<()> {
    let Ok(folders) = std::fs::read_dir(copies_dir(database)) else {
        return Ok(());
    };
    let mut needed = HashSet::new();
    for files in conn
        .prepare("SELECT local_files FROM outbox")?
        .query_map([], |row| row.get::<_, String>(0))?
    {
        let files: Vec<PathBuf> = serde_json::from_str(&files?).unwrap_or_default();
        needed.extend(
            files
                .iter()
                .filter_map(|file| Some(file.parent()?.file_name()?.to_owned())),
        );
    }
    for folder in folders.flatten() {
        let old = (folder.metadata().and_then(|folder| folder.modified()).ok())
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|since| since >= age);
        if old && !needed.contains(&folder.file_name()) {
            std::fs::remove_dir_all(folder.path()).ok();
        }
    }
    Ok(())
}

/// Queues a send. Queuing the same id again changes nothing.
pub fn push(conn: &Connection, outgoing: &Outgoing) -> Result<()> {
    conn.prepare_cached(&format!(
        "INSERT INTO outbox ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
         ON CONFLICT (pending_post_id) DO NOTHING"
    ))?
    .execute(params![
        outgoing.pending_post_id,
        outgoing.channel_id,
        outgoing.root_id,
        outgoing.message,
        serde_json::to_string(&outgoing.file_ids).unwrap_or_else(|_| "[]".into()),
        serde_json::to_string(&outgoing.props).unwrap_or_else(|_| "{}".into()),
        outgoing.created_at,
        outgoing.attempts,
        outgoing.last_error,
        serde_json::to_string(&outgoing.local_files).unwrap_or_else(|_| "[]".into()),
        outgoing
            .priority
            .as_ref()
            .and_then(|priority| serde_json::to_string(priority).ok())
            .unwrap_or_default(),
        outgoing.kind,
    ])?;
    Ok(())
}

/// A queued send, if still queued.
pub fn get(conn: &Connection, pending_post_id: &str) -> Result<Option<Outgoing>> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT {COLUMNS}, {ROOT_GONE} FROM outbox WHERE pending_post_id = ?1"
        ))?
        .query_row([pending_post_id], from_row)
        .optional()?)
}

/// A channel's queued sends, oldest first.
pub fn for_channel(conn: &Connection, channel_id: &str) -> Result<Vec<Outgoing>> {
    let mut statement = conn.prepare_cached(&format!(
        "SELECT {COLUMNS}, {ROOT_GONE} FROM outbox WHERE channel_id = ?1 ORDER BY seq"
    ))?;
    let rows = statement
        .query_map([channel_id], from_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// The channel's next send: its oldest one that has not failed. Failed
/// sends wait for Retry and do not hold up the ones after them.
pub fn next(conn: &Connection, channel_id: &str) -> Result<Option<Outgoing>> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT {COLUMNS}, {ROOT_GONE} FROM outbox WHERE channel_id = ?1 AND last_error IS NULL
             ORDER BY seq LIMIT 1"
        ))?
        .query_row([channel_id], from_row)
        .optional()?)
}

/// Changes an unsent post's text in place (#195): the queued send and its
/// optimistic row both take it, and its place in the queue stays. `false`
/// when it is not queued.
pub fn edit(conn: &Connection, pending_post_id: &str, message: &str) -> Result<bool> {
    let changed = conn
        .prepare_cached("UPDATE outbox SET message = ?2 WHERE pending_post_id = ?1")?
        .execute(params![pending_post_id, message])?;
    if changed > 0 {
        conn.prepare_cached("UPDATE posts SET message = ?2 WHERE id = ?1")?
            .execute(params![pending_post_id, message])?;
    }
    Ok(changed > 0)
}

/// One of a send's offline files is on the server: its id joins the
/// send's file ids and its path leaves `local_files`, so a later attempt
/// does not upload it again. `false` when the send is gone or the file was
/// not waiting.
pub fn file_up(
    conn: &Connection,
    pending_post_id: &str,
    path: &str,
    file_id: &str,
) -> Result<bool> {
    let Some(mut outgoing) = get(conn, pending_post_id)? else {
        return Ok(false);
    };
    let Some(at) = outgoing.local_files.iter().position(|local| local == path) else {
        return Ok(false);
    };
    outgoing.local_files.remove(at);
    outgoing.file_ids.push(file_id.to_owned());
    conn.prepare_cached(
        "UPDATE outbox SET file_ids = ?2, local_files = ?3 WHERE pending_post_id = ?1",
    )?
    .execute(params![
        pending_post_id,
        serde_json::to_string(&outgoing.file_ids).unwrap_or_else(|_| "[]".into()),
        serde_json::to_string(&outgoing.local_files).unwrap_or_else(|_| "[]".into())
    ])?;
    drop_copy(conn, path);
    Ok(true)
}

/// Records an attempt starting: one more try, no error.
pub fn attempt(conn: &Connection, pending_post_id: &str) -> Result<()> {
    conn.prepare_cached(
        "UPDATE outbox SET attempts = attempts + 1, last_error = NULL WHERE pending_post_id = ?1",
    )?
    .execute([pending_post_id])?;
    Ok(())
}

/// Records why an attempt failed. The send stays queued for a retry.
pub fn fail(conn: &Connection, pending_post_id: &str, error: &str) -> Result<()> {
    conn.prepare_cached("UPDATE outbox SET last_error = ?2 WHERE pending_post_id = ?1")?
        .execute(params![pending_post_id, error])?;
    Ok(())
}

/// Clears a failure so the send queues again, for Retry, with short waits
/// first. It still counts as tried: the server may have it.
pub fn unfail(conn: &Connection, pending_post_id: &str) -> Result<()> {
    conn.prepare_cached(
        "UPDATE outbox SET last_error = NULL, attempts = MIN(attempts, 1) WHERE pending_post_id = ?1",
    )?
    .execute([pending_post_id])?;
    Ok(())
}

/// Every channel with a queued send.
pub fn channels(conn: &Connection) -> Result<Vec<String>> {
    let mut statement =
        conn.prepare_cached("SELECT DISTINCT channel_id FROM outbox ORDER BY channel_id")?;
    let rows = statement
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// Removes a send: the server has it, or the user discarded it.
pub fn remove(conn: &Connection, pending_post_id: &str) -> Result<bool> {
    let files = get(conn, pending_post_id)?.map(|outgoing| outgoing.local_files);
    let removed = conn
        .prepare_cached("DELETE FROM outbox WHERE pending_post_id = ?1")?
        .execute([pending_post_id])?;
    for path in files.iter().flatten() {
        drop_copy(conn, path);
    }
    Ok(removed > 0)
}

/// Drops every queued send with its optimistic post and files, and says
/// how many there were. Sign out calls it so nothing written in this
/// session goes out under the next one (#194).
pub fn clear(conn: &Connection) -> Result<usize> {
    let ids: Vec<String> = conn
        .prepare_cached("SELECT pending_post_id FROM outbox")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in &ids {
        crate::posts::remove_post(conn, id)?;
    }
    conn.prepare_cached("DELETE FROM outbox")?.execute([])?;
    Ok(ids.len())
}

/// Where a held delete is kept: a cursor key per post, so it survives a
/// quit without a schema change (#1542).
pub(crate) const DELETE_PREFIX: &str = "pending_delete:";

/// Holds `post_id`'s delete until `due_ms` (Unix milliseconds); kept on
/// disk so a quit or crash still deletes it on the next start.
pub fn hold_delete(conn: &Connection, post_id: &str, due_ms: i64) -> Result<()> {
    crate::posts::set_cursor(
        conn,
        &format!("{DELETE_PREFIX}{post_id}"),
        &due_ms.to_string(),
    )
}

/// Drops a held delete: undone, or done. Returns whether one was held.
pub fn release_delete(conn: &Connection, post_id: &str) -> Result<bool> {
    let removed = conn
        .prepare_cached("DELETE FROM sync_cursors WHERE key = ?1")?
        .execute([format!("{DELETE_PREFIX}{post_id}")])?;
    Ok(removed > 0)
}

/// Every held delete, as (post id, due time in Unix milliseconds).
pub fn held_deletes(conn: &Connection) -> Result<Vec<(String, i64)>> {
    let mut statement = conn.prepare_cached(
        "SELECT substr(key, length(?1) + 1), value FROM sync_cursors
         WHERE substr(key, 1, length(?1)) = ?1 ORDER BY key",
    )?;
    let rows = statement.query_map([DELETE_PREFIX], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut held = Vec::new();
    for row in rows {
        let (post_id, due) = row?;
        held.push((post_id, due.parse().unwrap_or(0)));
    }
    Ok(held)
}

#[cfg(test)]
mod held_delete_tests {
    use super::*;
    use crate::Store;

    #[test]
    fn held_deletes_survive_and_release() -> Result<()> {
        let store = Store::open_in_memory()?;
        let conn = store.conn();
        hold_delete(conn, "b", 20)?;
        hold_delete(conn, "a", 10)?;
        crate::posts::set_cursor(conn, "posts_since:x", "5")?;
        assert_eq!(
            held_deletes(conn)?,
            vec![("a".to_string(), 10), ("b".to_string(), 20)]
        );
        assert!(release_delete(conn, "a")?);
        assert!(!release_delete(conn, "a")?);
        assert_eq!(held_deletes(conn)?, vec![("b".to_string(), 20)]);
        Ok(())
    }
}

#[cfg(test)]
mod copies_tests {
    use super::*;
    use crate::Store;

    #[test]
    fn old_copies_no_send_needs_go() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let database = dir.path().join("account.sqlite");
        let store = Store::open(&database)?;
        let copy = |id: &str| -> Result<PathBuf> {
            let folder = copies_dir(&database).join(id);
            std::fs::create_dir_all(&folder)?;
            std::fs::write(folder.join("shot.png"), b"png")?;
            Ok(folder.join("shot.png"))
        };
        let (queued, stray) = (copy("tray-1")?, copy("tray-2")?);
        push(
            store.conn(),
            &Outgoing {
                pending_post_id: "me:1".into(),
                local_files: vec![queued.display().to_string()],
                ..Outgoing::default()
            },
        )?;
        drop_stray_copies(store.conn(), &database, STRAY_AFTER)?;
        assert!(stray.exists(), "its message may still be sent");
        drop_stray_copies(store.conn(), &database, Duration::ZERO)?;
        assert!(!stray.exists());
        assert!(queued.exists(), "its send still needs it");
        Ok(())
    }
}
